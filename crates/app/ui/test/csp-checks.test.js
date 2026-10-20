// CSP 判据回归（M4m）。这份门回答的是一句话：**打包态那份 CSP 是否既真收紧、又不掐死界面自己的两条腿**。
//
// 为什么现在能收紧（三条源码/实测事实，不是印象）：
// ① CSP 只随 HTML 那一个资源以响应头下发（tauri 2.12.3 manager/mod.rs:422-450 → protocol/tauri.rs:182），
//    所以它是「文档级」的策略，不作用于 assets/*.js / *.css 自身——写什么就是什么，没有第二处能覆盖它。
// ② codegen 只在这份 HTML **有**内联脚本/样式时才往 script-src / style-src 追加 hash / nonce
//    （manager/mod.rs:48-105）；dist/index.html 实测只有 1 条外链 module script + 1 条外链 stylesheet，
//    零内联 ⇒ 我们写的字符串原样生效。于是「不许出现 unsafe-inline」这条判据有了意义。
// ③ 「dev 下会白屏所以 CSP 只能留 null」这句登记在案的理由是**假的**：
//    manager/mod.rs:361-370 的 `fn csp()` 只在 `!is_dev()` 时读 `security.csp`，dev 读的是 `security.dev_csp`
//    （我们没设）；而 tauri-build 2.7.2 src/lib.rs:593-611 把 `is_dev()` 定成「**没开** custom-protocol 特性」。
//    两条 build 脚本（android_apk.sh:63、android_apk_release.sh:48）都带 `--features custom-protocol`
//    ⇒ 手机 APK 也吃这份头，不是只影响桌面。
//
// 两条腿是被**量**出来的，不是推理出来的（Chrome 实测，见 m4m 台账）：
// - style：`style-src 'self'`（**不带** unsafe-inline）下，`.orbit` 的 `:style` 绑定照样生效
//   （computed animationDuration=150s），因为 Vue 走 CSSOM 写；同一次探针里 `setAttribute('style',…)` 被拦并
//   打出 violation——策略确实在场，只是 Vue 那条路不经过被拦的那条门。⇒ unsafe-inline 是不必要的放权。
// - IPC：core.js 的 `convertFileSrc(cmd,'ipc')` 在 macOS/Linux 生成 `ipc://localhost/{cmd}`，
//   由 `fetch()` 发出（ipc-protocol.js，`canUseCustomProtocol = osName !== 'android'`）⇒ 归 connect-src 管。
//   被拦只是 console.warn 后退到 postMessage（不是砖），但那是功能退化，所以 connect-src 必须留 `ipc:`。
import test from 'node:test'
import assert from 'node:assert/strict'
import { judgeCsp, SCHEMA } from '../../../../scripts/m4/csp_checks.mjs'

// 定稿串：门绿的那一侧照抄进 crates/app/tauri.conf.json，两处必须逐字一致。
const POLICY =
  "default-src 'self'; script-src 'self'; style-src 'self';" +
  " img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost;" +
  " object-src 'none'; frame-src 'none'; base-uri 'self'; form-action 'none'; frame-ancestors 'none'"

const confWith = (csp) => JSON.stringify({ app: { security: { csp } } })
const reading = (csp) => ({ schema: SCHEMA, conf: confWith(csp) })
const failsText = (r) => r.fails.join('\n')

// —— ① 未落地 = 红 ——

test('csp 为 null 判红：这就是 M4m 之前的现场，界面渲染对端文本却零脚本源限制', () => {
  const r = judgeCsp(reading(null))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /null|未落地/)
})

test('security 整段缺失与 csp 为空串同样判红（不静默读成「没有策略也没关系」）', () => {
  const noSecurity = { schema: SCHEMA, conf: JSON.stringify({ app: {} }) }
  assert.equal(judgeCsp(noSecurity).fails.length, 1)
  assert.equal(judgeCsp(reading('')).fails.length, 1)
})

test('conf 不是合法 JSON 时判红，不抛异常——门要能说清是哪一行读不了', () => {
  const r = judgeCsp({ schema: SCHEMA, conf: '{ app: ' })
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /JSON/)
})

// —— ② script / style：放权关键字一律红 ——

test("script-src 里 'unsafe-eval' 与 'unsafe-inline' 判红：dist 零内联脚本、bundle 里 new Function / eval( 各 0 处", () => {
  for (const k of ["'unsafe-eval'", "'unsafe-inline'"]) {
    const r = judgeCsp(reading(POLICY.replace("script-src 'self'", `script-src 'self' ${k}`)))
    assert.equal(r.fails.length, 1, `${k} → ${failsText(r)}`)
    assert.match(r.fails[0], /script-src/)
  }
})

test("style-src 里 'unsafe-inline' 判红：Chrome 实测 Vue 的 :style 走 CSSOM，在 'self' 下照样生效", () => {
  const r = judgeCsp(reading(POLICY.replace("style-src 'self'", "style-src 'self' 'unsafe-inline'")))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /style-src/)
})

test("default-src 里放 'unsafe-inline' 判红：它会同时漏进 script 与 style，等于两处都白判", () => {
  const r = judgeCsp(reading(POLICY.replace("default-src 'self'", "default-src 'self' 'unsafe-inline'")))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /default-src/)
})

// —— ③ 通配与远端：产物里一个远端引用都没有，出现即红 ——

test("任何指令里的 * 与裸 scheme（https:）判红", () => {
  for (const bad of ['*', 'https:', 'https://cdn.example.com']) {
    const r = judgeCsp(reading(POLICY.replace("script-src 'self'", `script-src 'self' ${bad}`)))
    assert.equal(r.fails.length, 1, `${bad} → ${failsText(r)}`)
    assert.match(r.fails[0], /script-src/)
  }
})

test('connect-src 里的远端主机判红：只有 Tauri 自己会用的 ipc.localhost 是本机例外', () => {
  const r = judgeCsp(reading(POLICY.replace('http://ipc.localhost', 'https://intro.example.com')))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /connect-src/)
})

// —— ④ 两条腿缺一条就是功能退化 ——

test("img-src 少了 data: 判红：glass.css 有 1 处 url(\"data:image/svg+xml,…\")，红掉它等于把那个图标画没", () => {
  const r = judgeCsp(reading(POLICY.replace("img-src 'self' data:", "img-src 'self'")))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /img-src/)
  // 整条 img-src 删掉也红：那时它回落到 default-src 'self'，data: 照样被拦。
  assert.equal(judgeCsp(reading(POLICY.replace("img-src 'self' data:;", ''))).fails.length, 1)
})

test("connect-src 少了 ipc: 判红：macOS 的 invoke 就是 fetch('ipc://localhost/{cmd}')", () => {
  const r = judgeCsp(reading(POLICY.replace('ipc: ', '')))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /connect-src/)
})

// —— ⑤ 嵌入面：不用帧、不用插件、不提交表单 ——

test("object-src / frame-src 不是 'none' 判红；缺 frame-ancestors、base-uri 非 'self'、form-action 非 'none' 同样红", () => {
  const cases = [
    POLICY.replace("object-src 'none'", 'object-src *'),
    POLICY.replace("frame-src 'none'", "frame-src 'self'"),
    POLICY.replace('; frame-ancestors \'none\'', ''),
    POLICY.replace("base-uri 'self'", "base-uri *"),
    POLICY.replace("form-action 'none'", "form-action 'self'"),
  ]
  for (const p of cases) {
    const r = judgeCsp(reading(p))
    assert.equal(r.fails.length, 1, `${p} → ${failsText(r)}`)
  }
})

// —— ⑥ 形状错了整份策略会被丢 ——

test('同一指令写两遍判红：CSP 规范下重复 directive 会让**整份**策略作废，这是最响的静默失败', () => {
  const r = judgeCsp(reading(`${POLICY}; script-src 'none'`))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /重复/)
})

test('schema 不符判红：回归测试与 CLI 必须走同一个判据版本', () => {
  const r = judgeCsp({ schema: SCHEMA + 1, conf: confWith(POLICY) })
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /schema/)
})

// —— ⑦ 绿的那一侧：定稿串过门，读数逐指令可抄 ——

test('定稿串过门：零 fail，readings 每指令一行、行数与指令数相等', () => {
  const r = judgeCsp(reading(POLICY))
  assert.deepEqual(r.fails, [])
  const n = POLICY.split(';').filter((s) => s.trim()).length
  assert.equal(r.readings.length, n, r.readings.join('\n'))
  assert.match(r.readings[0], /default-src 'self'/)
  assert.match(r.readings.at(-1), /frame-ancestors 'none'/)
})

test('判据认空白与指令名大小写：同一份策略换个写法不该换个结论', () => {
  // 只把**指令名**大写——CSP 的 directive name 由解析器小写归一，keyword source 的大小写不该由门替浏览器裁定。
  const odd = POLICY
    .split(';')
    .map((d) => {
      const [name, ...rest] = d.trim().split(/\s+/)
      return [name.toUpperCase(), ...rest].join('  ')
    })
    .join('  ;  ')
  const r = judgeCsp(reading(odd))
  assert.deepEqual(r.fails, [], failsText(r))
  assert.equal(r.readings.length, POLICY.split(';').filter((s) => s.trim()).length)
})
