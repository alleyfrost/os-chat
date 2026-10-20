// 打包态 CSP 判据（M4m，单源）。
// 用法：node scripts/m4/csp_checks.mjs crates/app/tauri.conf.json
//
// 这份门回答一句话：**这份 CSP 是否既真收紧、又不掐死界面自己的两条腿**。两侧都判，缺一侧就是假绿——
// 只判「非 null」能把 unsafe-eval 放过去；只判「够严」会把 macOS 的 invoke fetch 或那个 svg data-URI 掐死。
//
// 为什么这一档才动它（三条源码事实，都是读了定版源码取的，不是印象）：
// ① 头只随 HTML 那一个资源下发（tauri 2.12.3 manager/mod.rs:422-450 → protocol/tauri.rs:182），
//    文档级策略，管不到 assets/*.js 与 assets/*.css 自身。
// ② codegen 只在这份 HTML **有**内联脚本/样式时，才往 script-src / style-src 追加 hash / nonce
//    （manager/mod.rs:48-105）。dist/index.html 实测=1 条外链 module script + 1 条外链 stylesheet、零内联
//    ⇒ 我们写的字符串原样生效，「不许出现 unsafe-inline」这类判据才有意义。
// ③ 登记在案的理由「dev 下 Vite 内联样式 + HMR 会白屏，所以 CSP 只能留 null」是**假的**：
//    manager/mod.rs:361-370 的 `fn csp()` 只在 `!is_dev()` 时读 `security.csp`，dev 读 `security.dev_csp`（未设）；
//    tauri-build 2.7.2 src/lib.rs:593-611 把 is_dev() 定成「**没开** custom-protocol 特性」（:715 cfg_alias）。
//    两条 build 脚本都带 --features custom-protocol（android_apk.sh:63、android_apk_release.sh:48）
//    ⇒ 手机 APK 与桌面 .app 吃同一份头；dev 那条腿本来就没有 CSP，白屏这句担心的是不存在的路径。
//
// 「不掐死自己」那两条腿是**量**出来的（Chrome 实测，读数见 m4m 台账）：
// - style：`style-src 'self'`（不带 unsafe-inline）下，`.orbit` 的 `:style` 绑定照样生效（computed
//   animationDuration=150s）——Vue 走 CSSOM 写；同一次探针里 `setAttribute('style',…)` 被拦并打出 violation，
//   证明策略在场、而 Vue 那条路不经过被拦的那条门。⇒ unsafe-inline 是不必要的放权，判红它。
// - IPC：core.js 的 convertFileSrc(cmd,'ipc') 在 macOS/Linux 生成 `ipc://localhost/{cmd}`，由 fetch() 发出
//   （ipc-protocol.js，canUseCustomProtocol = osName !== 'android'）⇒ 归 connect-src 管。被拦只是 console.warn
//   后退到 postMessage（不是砖），但那是功能退化，所以 connect-src 必须留 `ipc:`。
//
// 出话时机沿用本仓纪律：**全绿才打 stdout**，失败只走 stderr、exit 1；参数缺失 exit 2。
import fs from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'

export const SCHEMA = 1

// 必须显式在场的那几条。img-src **不在**这张表里：它的真实风险是「data: 被继承掉」，
// 那条由 judgeImgData 直接判有效源——把「显式写 img-src」也判红就是同时报两句话，反而说不清缺的是哪个能力。
const REQUIRED = [
  'default-src',
  'script-src',
  'style-src',
  'connect-src',
  'object-src',
  'frame-src',
  'base-uri',
  'form-action',
  'frame-ancestors',
]
// 会被 default-src 继承、且我们只用本机资源 ⇒ 通配与远端在这一族里判红。
// object-src / frame-src / form-action 不进这张表：它们各自的「必须是 'none'」判据严格更强，
// 两处都判会让一个错处报两句话，门的话就该只说一句最准的。
const FETCHISH = ['default-src', 'script-src', 'style-src', 'img-src', 'connect-src']
// 每类指令里不许出现的关键字。default-src 单列：它会漏进 script 与 style 两处，等于把上面两条判据白判。
const FORBIDDEN = {
  'default-src': ["'unsafe-inline'", "'unsafe-eval'"],
  'script-src': ["'unsafe-inline'", "'unsafe-eval'"],
  'style-src': ["'unsafe-inline'"],
}
// 必须显式含 'self' 的那两条：缺了就变成 'none'，界面自己的 module script / stylesheet 直接加载不出来。
const NEED_SELF = ['script-src', 'style-src']
// 除 default-src 外不继承的三条（CSP 里 form-action / base-uri / frame-ancestors 不吃 default-src），
// 所以「必须显式在场且恰好是这一个值」，写成表是为了让失败话说清是谁缺了。
const MUST_BE_NONE = ['object-src', 'frame-src', 'form-action']
// 唯一被认下来的远端形状：windows/android 上 Tauri 自己生成的 invoke 主机（core.js convertFileSrc 那三行）。
const LOCAL_HOSTS = new Set(['ipc.localhost'])
// 被认下来的裸 scheme：data: 是 glass.css 那一格，ipc: 是 macOS invoke 那一格，blob: 没在用但它是 fetch 类
// 策略里最常见的合法形状，放行它不会让任何一条判据变松（远端主机仍然要过 LOCAL_HOSTS）。
const LOCAL_SCHEMES = new Set(['data:', 'blob:', 'ipc:'])

const parse = (policy) => {
  const map = new Map()
  const dupes = []
  const unknown = []
  for (const chunk of policy.split(';')) {
    const parts = chunk.trim().split(/\s+/).filter(Boolean)
    if (parts.length === 0) continue
    const [name, ...sources] = parts
    const key = name.toLowerCase() // CSP 的 directive name 由解析器小写归一，写法大小写不该换结论
    if (!knownDirective(key)) {
      unknown.push(name)
      continue
    }
    if (map.has(key)) dupes.push(key)
    else map.set(key, sources)
  }
  return { map, dupes, unknown }
}

// 门认得的指令名。child-src 故意不在名单里：它是 frame-src 的别名，写进来会让「帧被封了」这条判据
// 看着绿、实际被另一条形同 config 的东西绕开——只认规范名，别名交由人来看。
const knownDirective = (name) =>
  REQUIRED.includes(name) ||
  ['img-src', 'font-src', 'media-src', 'worker-src', 'manifest-src', 'sandbox', 'upgrade-insecure-requests'].includes(name)

export function judgeCsp(input) {
  const fails = []
  const readings = []
  if (!input || input.schema !== SCHEMA) {
    return { fails: [`schema 不符：期望 ${SCHEMA}，实际 ${input && input.schema}——回归测试与 CLI 必须走同一版判据`], readings }
  }
  let conf
  try {
    conf = JSON.parse(input.conf)
  } catch (e) {
    return { fails: [`tauri.conf.json 读不成 JSON（${e.message}）——判不了就当红，不许静默放过`], readings }
  }
  const csp = conf?.app?.security?.csp
  if (csp === undefined || csp === null) {
    return { fails: ["app.security.csp 是 null：webview 对脚本源零限制，而界面渲染的是对端发来的文本与文件名"], readings }
  }
  if (csp === '') {
    return { fails: ['app.security.csp 是空串：等于没写策略，还多一层「以为有」的错觉'], readings }
  }
  if (typeof csp !== 'string') {
    return { fails: [`app.security.csp 是 ${Array.isArray(csp) ? '数组' : typeof csp}：本门只认一条全局字符串（每窗口映射形态没人读得懂）`], readings }
  }

  const { map, dupes, unknown } = parse(csp)
  // 重复 directive 判红是因为后果不成比例：CSP 规范要求整份策略作废，于是「写错一处」表现为「全程无 CSP」——
  // 界面照常亮、门若只查 null 就照样绿，这是最响的静默失败。
  if (dupes.length) {
    return { fails: [`CSP 里指令重复：${[...new Set(dupes)].join(', ')}——重复 directive 会让**整份**策略被丢弃，等于没有 CSP`], readings }
  }
  if (unknown.length) {
    return { fails: [`CSP 里有本门认不出的指令名：${unknown.join(', ')}——门判定不了它的意图，浏览器对陌生 directive 的处理也不一致，交由人来看`], readings }
  }

  // 只有**没被点名要求显式在场**的指令才回落到 default-src 去判（当下只剩 img-src 一条）。
  // 被点名的那几条缺了已经报「缺 X」，再借 default-src 补判一次，会把一处错说成两句。
  const eff = (name) => map.get(name) ?? (REQUIRED.includes(name) ? null : map.get('default-src') ?? null)
  const show = (sources) => (sources.length ? sources.join(' ') : '（无源列表，等价于 none）')

  for (const name of REQUIRED) {
    if (!map.has(name)) fails.push(`CSP 里缺 ${name}：这一条是显式口径，缺了就是没人决定过它该允许什么`)
  }
  for (const [name, banned] of Object.entries(FORBIDDEN)) {
    const sources = map.get(name)
    if (!sources) continue
    for (const k of banned) {
      if (sources.includes(k)) {
        const why = name === 'style-src'
          ? 'Chrome 实测：Vue 的 :style 走 CSSOM 写，style-src 只给 \'self\' 时绑定照样生效（同一次探针里 setAttribute 那条被拦并打出 violation）⇒ unsafe-inline 是不必要的放权'
          : 'dist/index.html 零内联脚本、bundle 里 new Function / eval( 各 0 处 ⇒ 这一条放开就是白放'
        fails.push(`${name} 里有 ${k}：${why}`)
      }
    }
  }
  for (const name of NEED_SELF) {
    const sources = eff(name)
    if (sources && !sources.includes("'self'")) {
      fails.push(`${name} 里没有 'self'：界面自己的 module script 与 stylesheet 就加载不出来（白屏）`)
    }
  }
  for (const name of FETCHISH) {
    const sources = map.get(name)
    if (!sources) continue
    for (const s of sources) {
      if (s === '*') {
        fails.push(`${name} 里有通配 *：产物里没有任何远端资源，放开通配就是把源限制整个撤掉`)
        continue
      }
      const scheme = s.match(/^([a-zA-Z][a-zA-Z0-9+.-]*):\/\/(.*)$/)
      if (!scheme) {
        // 带引号的关键字（'self' / 'none' / 'report-sample'…）由上面几条判据管，这里不重复表态；
        // 裸 scheme 只放行名单里那三种本机形态，其余（含 `https:` 这种「整个 scheme 都放开」的写法）判红。
        if (s.startsWith("'")) continue
        if (LOCAL_SCHEMES.has(s)) continue
        fails.push(`${name} 里的源 ${s} 不是本门认得的形状（'self' / 'none' / ${[...LOCAL_SCHEMES].join(' / ')} / scheme://host）`)
        continue
      }
      const host = scheme[2].split('/')[0].split('?')[0].split('#')[0]
      if (!LOCAL_HOSTS.has(host)) {
        fails.push(`${name} 指向远端主机 ${host}：这产品不引任何第三方资源（数据只落在本机与对端本机），出现远端源就是有人放宽了口径`)
      }
    }
  }
  // 图标这一格：glass.css 有 1 处 url("data:image/svg+xml,…")，CSS 里引的图归 img-src 管。
  {
    const sources = eff('img-src')
    if (sources && !sources.includes('data:')) {
      fails.push("img-src 的有效源没有 data:：glass.css 那 1 处 url(\"data:image/svg+xml,…\") 会被拦成空白图标")
    }
  }
  // macOS 的 invoke 就是 fetch('ipc://localhost/{cmd}')——归 connect-src 管，缺 ipc: 是功能退化不是安全收益。
  {
    const sources = eff('connect-src')
    if (sources && !sources.includes('ipc:')) {
      fails.push("connect-src 里没有 ipc:：macOS/Linux 的 invoke 走 fetch('ipc://localhost/{cmd}')，缺它 IPC 退到 postMessage 那条慢路")
    }
  }
  for (const name of MUST_BE_NONE) {
    const sources = eff(name)
    if (sources && !(sources.length === 1 && sources[0] === "'none'")) {
      fails.push(`${name} 应为 'none'（当下 ${show(sources)}）：界面不用插件、不用帧、不提交表单，放开这一格只多攻击面不多功能`)
    }
  }
  {
    const base = map.get('base-uri')
    if (base && !(base.length === 1 && base[0] === "'self'")) {
      fails.push(`base-uri 应为 'self'（当下 ${show(base)}）：base 能被改走，相对 URL 与上面每条 'self' 就都不再指本机`)
    }
    const ancestors = map.get('frame-ancestors')
    if (ancestors && !(ancestors.length === 1 && ancestors[0] === "'none'")) {
      fails.push(`frame-ancestors 应为 'none'（当下 ${show(ancestors)}）：不钉住就是本窗可被别页嵌进套点击劫持`)
    }
  }

  if (fails.length === 0) {
    for (const [name, sources] of map) readings.push(`${name} ${show(sources)}`)
  }
  return { fails, readings }
}

const main = () => {
  const file = process.argv[2]
  if (!file) {
    process.stderr.write('用法：node scripts/m4/csp_checks.mjs <tauri.conf.json>\n')
    process.exit(2)
  }
  const { fails, readings } = judgeCsp({ schema: SCHEMA, conf: fs.readFileSync(resolve(file), 'utf8') })
  if (fails.length) {
    for (const f of fails) process.stderr.write(`FAIL ${f}\n`)
    process.exit(1)
  }
  for (const r of readings) process.stdout.write(`${r}\n`)
  process.stdout.write('CSP GATE PASS\n')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main()
}
