// 前端**构建下限**门的判据回归测试（M3e-T1）。
// 为什么需要它：调试机换成 Chrome/78 后，`es2022` 产物连解析都过不去（当场 CDP 量到 `?.` / `??` / `??=` 全
// SyntaxError），整个 bundle 不执行 ⇒ 页面白屏。用户裁定把 target 降到 es2018。降了以后要有一条门能回答
// 「产物里到底还有没有比 es2018 新的语法」，否则下一次谁在源码里写回 `?.`，白屏会静默回来。
//
// 一条**实测到的坑**（2026-10-17，写这份测试之前先量的）：`@babel/parser` 传 `ecmaVersion: 2018` 并不会拒绝
// `?.` / `??` / `??=` / class field——六个探针样本全 PARSE OK。它按插件集解析，不按版本号设限。
// ⇒ 判据不能写成「parser 报错就红」（那是假绿），必须解析成 AST 之后**扫 ES2018 之后的节点类型**。
// 下面每条用例钉的就是「这一形必须被节点扫描抓到」。
//
// 三条口径分开写死，不许混：
// ① 语法判据按**构建下限 es2018** 判红（比 Chrome 78 的真实支持面更严，是保守界）。
//    红话只能说「比下限新」，不能说「这台设备不支持」——class 字段这类 Chrome 78 其实支持。
// ② CSS 写法**判红**，但判红名单只有 M3f 真机轮量过的三族（`min()/max()/clamp()`、flex `gap`、`:has()`），
//    判据单源在 `scripts/m3/css_floor_checks.mjs`。三族之外继续只点名——`inset` 是「supports 回 false 却生效」
//    的活例（lightningcss 按 target 降级成长写），静态扫描替设备下结论就是假红。
// ③ 运行时 API 的 Chrome 下限**只点名不判红**：静态扫描给的是暴露面，生效与否归设备实测。
//    这台机当场量到 `CSS.supports("inset","0")===false`、`:has()` false、`Element.getAnimations` undefined——
//    三个读数各指向不同结论，单看哪一个都会读错。
import test from 'node:test'
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { mkdtemp, mkdir, writeFile, readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { judgeEsFloor } from '../../../../scripts/m3/es_floor_judge.mjs'

const execFileP = promisify(execFile)
const JUDGE = fileURLToPath(new URL('../../../../scripts/m3/es_floor_judge.mjs', import.meta.url))
const VITE_CONFIG = fileURLToPath(new URL('../vite.config.js', import.meta.url))

const OK_CSS = [{ name: 'assets/index-ok.css', text: '.a{color:red}' }]
const reading = (js, css = OK_CSS) => ({ schema: 2, target: 'es2018', js, css })
const mod = (name, code) => ({ name, code })
const failsText = (r) => r.fails.join('\n')

// —— 判据一：语法下限 ——

test('es2018 干净的产物判绿：async / 展开 / 解构 / 模板串都不算超下限', () => {
  const code = `const f = async (a) => { const r = await Promise.all([a]); return { ...r, t: \`${'x'}\` }; }
    const { a = 1, ...rest } = f; const [b] = rest; export { f };`
  const res = judgeEsFloor(reading([mod('assets/index-clean.js', code)]))
  assert.deepEqual(res.fails, [], failsText(res))
})

test('可选链 ?. 必须红，且红话点名是哪个文件', () => {
  const res = judgeEsFloor(reading([mod('assets/index-Abc.js', 'const g = (o) => o?.b')]))
  assert.equal(res.fails.length, 1, failsText(res))
  assert.match(res.fails[0], /index-Abc\.js/, '要点名文件')
  assert.match(res.fails[0], /\?\./)
})

test('空值合并 ?? 必须红（计算值里用它也一样被抓）', () => {
  const res = judgeEsFloor(reading([mod('assets/i.js', 'const h = (a, b) => a ?? b')]))
  assert.equal(res.fails.length, 1, failsText(res))
  assert.match(res.fails[0], /\?\?/)
})

test('逻辑赋值 ??= / ||= / &&= 三形都必须红（同一族 ES2021 语法）', () => {
  for (const op of ['??=', '||=', '&&=']) {
    const res = judgeEsFloor(reading([mod('assets/i.js', `let v; const k = (x) => { v ${op} x; return v }`)]))
    assert.equal(res.fails.length, 1, `${op} 没被判红：${failsText(res)}`)
    assert.match(res.fails[0], new RegExp(op.replace(/[=?|&]/g, '\\$&')))
  }
})

test('私有字段 #x 与静态块 static {} 必须红，红话只说「比下限新」不许说「设备不支持」', () => {
  const priv = judgeEsFloor(reading([mod('assets/i.js', 'class A { #x = 1; get v() { return this.#x } }')]))
  assert.equal(priv.fails.length >= 1, true, failsText(priv))
  const stat = judgeEsFloor(reading([mod('assets/i.js', 'class B { static { globalThis.z = 1 } }')]))
  assert.equal(stat.fails.length >= 1, true, failsText(stat))
  for (const r of [priv, stat]) {
    assert.doesNotMatch(failsText(r), /不支持|跑不了/,
      '语法判据按构建下限判，不能替设备下结论：' + failsText(r))
  }
})

test('一条语法形只数一次：static {} 曾因「遍历 class 体」与「递归到节点」两条路各加一遍而 ×2', () => {
  // 2026-10-17 实测：`class B { static { x = 1 } }` 报的是 ×2。判红没错，但读门的人看到的数字是假的。
  const res = judgeEsFloor(reading([mod('assets/i.js', 'class B { static { x = 1 } }')]))
  const text = failsText(res)
  const m = text.match(/`static \{\}`（ES2022） ×(\d+)/)
  assert.ok(m, '红话里该有这一形的计数：' + text)
  assert.equal(m[1], '1', '一条 static {} 只能数一次：' + text)
})

test('BigInt 字面量与顶层 await 必须红', () => {
  const big = judgeEsFloor(reading([mod('assets/i.js', 'const n = 10n')]))
  assert.equal(big.fails.length, 1, failsText(big))
  const tla = judgeEsFloor(reading([mod('assets/i.js', 'const v = await fetch("x")')]))
  assert.equal(tla.fails.length, 1, failsText(tla))
})

test('async 类方法 / 对象方法里的 await 不是顶层 await（真 bundle 的假红正出在这儿）', () => {
  // 2026-10-17 实测：es2018 产物里 15 条「顶层 await」全是 @tauri-apps/api 的 `async close()` /
  // `static async getByLabel()`——扫描少认一种函数节点，就把别人家的合法 await 读成白屏元凶。
  const code = 'class W { static async get() { return await f() } async close() { await g() } }\n'
    + 'const o = { async p() { return await h() } }\n'
    + 'const a = async () => await i()\n'
    + 'export { W, o, a }'
  const res = judgeEsFloor(reading([mod('assets/i.js', code)]))
  assert.deepEqual(res.fails, [], failsText(res))
})

test('using / await using 声明必须红（显式资源管理，比 es2018 下限新两代）', () => {
  for (const code of ['{ using x = f(); }', '{ await using x = f(); }']) {
    const res = judgeEsFloor(reading([mod('assets/i.js', code)]))
    assert.equal(res.fails.length >= 1, true, `${code} 没被抓：${failsText(res)}`)
    assert.match(failsText(res), /using/)
  }
})

test('accessor 类访问器字段：当前由 parser 直接拒（实测原因），红话必须点名文件', () => {
  // @babel/parser 7.x 不开 decoratorAutoAccessors 插件时，`class A { accessor x = 1 }` 连解析都过不去
  // ⇒ 这条门靠「解析不过」抓住它（2026-10-17 实测）。若哪天依赖升级后 parser 认了这个语法，这里会红给看：
  // 那时必须给它补一条**节点类型**判据，而不是让它静默变绿。
  const res = judgeEsFloor(reading([mod('assets/i.js', 'class A { accessor x = 1 }')]))
  assert.equal(res.fails.length >= 1, true, failsText(res))
  assert.match(failsText(res), /i\.js.*解析不过|解析不过：.*\(1:19/s, failsText(res))
})

test('正则的 d / v 标志必须红（ES2022 hasIndices / ES2024 v-flag——都在 flags 字符串里，节点类型抓不到）', () => {
  for (const src of ['const r = /a/d', 'const r = /[\\q{ab}]/v']) {
    const res = judgeEsFloor(reading([mod('assets/i.js', src)]))
    assert.equal(res.fails.length >= 1, true, `${src} 没被抓：${failsText(res)}`)
  }
  // 下限内的标志不许连带判红：u 是 ES2015、i/m/s 里 s 是 ES2018
  const ok = judgeEsFloor(reading([mod('assets/i.js', 'const r = /a/gimsuy')]))
  assert.deepEqual(ok.fails, [], failsText(ok))
})

test('new.target 是 ES2015，不许被当成 import.meta 判红（同一个 MetaProperty 节点）', () => {
  const res = judgeEsFloor(reading([mod('assets/i.js', 'function f() { return new.target }')]))
  assert.deepEqual(res.fails, [], failsText(res))
  const meta = judgeEsFloor(reading([mod('assets/i.js', 'export const m = import.meta.url')]))
  assert.equal(meta.fails.length >= 1, true, 'import.meta 仍须红：' + failsText(meta))
})

// —— 假绿的那一类：扫不到东西不等于通过 ——

test('一个 JS 都没扫到 = 判不了，必须红（旧形状会在空目录上绿）', () => {
  const res = judgeEsFloor(reading([]))
  assert.equal(res.fails.length, 1, failsText(res))
  assert.match(failsText(res), /没扫到|判不了/)
})

test('条目缺 code / code 不是字符串 = 交账不可信，红', () => {
  const missing = judgeEsFloor(reading([{ name: 'assets/a.js' }]))
  assert.equal(missing.fails.length, 1, failsText(missing))
  const notStr = judgeEsFloor(reading([mod('assets/a.js', 42)]))
  assert.equal(notStr.fails.length, 1, failsText(notStr))
})

test('parser 直接报错的文件要红，并把文件名带进红话', () => {
  const res = judgeEsFloor(reading([mod('assets/broken-Bxy.js', 'const = 1;')]))
  assert.equal(res.fails.length, 1, failsText(res))
  assert.match(res.fails[0], /broken-Bxy\.js/)
})

test('读数没声明 target、或 target 与门钉的下限不一致 = 判不了，红', () => {
  const noTarget = judgeEsFloor({ schema: 2, js: [mod('assets/a.js', 'const a = 1')], css: OK_CSS })
  assert.equal(noTarget.fails.length, 1, failsText(noTarget))
  const other = judgeEsFloor({ schema: 2, target: 'es2022', js: [mod('assets/a.js', 'const a = 1')], css: OK_CSS })
  assert.equal(other.fails.length, 1, failsText(other))
})

test('v1 读数（没有 CSS 那一份的旧合同）在这儿判不成绿，红话说明要 v2', () => {
  const res = judgeEsFloor({ schema: 1, target: 'es2018', js: [mod('assets/a.js', 'const a = 1')], css: OK_CSS })
  assert.equal(res.fails.length, 1, failsText(res))
  assert.match(failsText(res), /v2/, '红话要说出门当前吃的 schema：' + failsText(res))
})

// —— 判据二：CSS 写法下限——红名单三族判红，三族之外只点名 ——

test('红名单三族各自判红，红话带上下限与设备实测口径', () => {
  const cases = [
    ['.b{width:min(520px,100vw - 24px)}', /min\(\)/],
    ['.d{display:flex;gap:10px}', /flex gap/],
    ['.e:has(.f){color:red}', /:has\(\)/],
  ]
  for (const [text, shape] of cases) {
    const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], [{ name: 'assets/x.css', text }]))
    assert.equal(res.fails.length >= 1, true, `${text} 该判红：${failsText(res)}`)
    assert.match(failsText(res), shape, `${text} 的红话该点出这一族：${failsText(res)}`)
    assert.match(failsText(res), /Chrome 78|整条|布局/)
    assert.ok(!res.passes.some((p) => /CSS 写法下限/.test(p)),
      `${text} 判红时不许同时打印 CSS 那一节的绿话：${res.passes.join('\n')}`)
  }
})

test('grid gap 不判红（真机 .filecard 量到生效），flex gap 判红——分家靠容器的 display', () => {
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')],
    [{ name: 'assets/x.css', text: '.g{display:grid;gap:6px 10px}' }]))
  assert.deepEqual(res.fails, [], failsText(res))
  assert.match(res.passes.join('\n'), /PASS 判据/)
})

test('CSS 读数缺失 = 判不了，绝不读成「没有超下限的写法」', () => {
  const empty = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], []))
  assert.equal(empty.fails.length, 1, failsText(empty))
  assert.match(failsText(empty), /一个 CSS 文件都没扫到/)
  const notArr = judgeEsFloor({ schema: 2, target: 'es2018', js: [mod('assets/a.js', 'const a = 1')], css: '.a{color:red}' })
  assert.equal(notArr.fails.length, 1, failsText(notArr))
  assert.match(failsText(notArr), /css 清单不是数组/)
  const noText = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], [{ name: 'assets/x.css' }]))
  assert.equal(noText.fails.length, 1, failsText(noText))
  assert.match(failsText(noText), /没交来 CSS 文本/)
})

test('红名单之外仍只点名：inset 进 PASS 绝不进 fails（supports 回 false 却生效的活例）', () => {
  const css = [{ name: 'assets/index-x.css',
    text: '.a{position:absolute;inset:0} .b{aspect-ratio:1} .c{color:color-mix(in srgb,red,blue)}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.deepEqual(res.fails, [], failsText(res))
  const pass = res.passes.join('\n')
  assert.match(pass, /inset/, 'PASS 行要点名 inset：' + pass)
  assert.match(pass, /×1/, '属性本身计数：' + pass)
  assert.match(pass, /不判红/)
})

test('点名计数只认属性本身：box-shadow 的 inset 关键字与 --inset 变量名都不算', () => {
  // 2026-10-17 在真实 dist 上实测到的假暴露面：按子串数 `inset` 量到 ×16（本仓真正用 inset 属性只有 5 处）。
  const css = [{ name: 'assets/index-x.css', text: '.a{box-shadow: inset 0 1px 0 #fff; left: var(--inset)}'
    + ' .b{--inset: 84px} .d{inset: 0}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.match(res.passes.join('\n'), /inset ×1（/, '只有 .d 那一条 inset 属性该被数到：' + res.passes.join('\n'))
})

test('同一形散在多个 CSS 文件里只点一次名，计数是跨文件加总', () => {
  const css = [{ name: 'assets/a.css', text: '.a{inset:0}' }, { name: 'assets/b.css', text: '.b{inset:0} .c{inset:0}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  const pass = res.passes.join('\n')
  const named = pass.match(/inset[^\n]*?×(\d+)/)
  assert.ok(named, 'inset 该被点名：' + pass)
  assert.equal(named[1], '3', '跨文件加总应是 3：' + pass)
  assert.equal((pass.match(/inset[^\n]*?×/g) ?? []).length, 1,
    '同一形只点一次名，不许每个文件各冒一条：' + pass)
})

test('运行时 API 暴露面（getAnimations / structuredClone / Object.hasOwn…）只点名不判红', () => {
  const code = 'const a = () => document.getAnimations(); const b = (x) => structuredClone(x);'
    + ' const c = (o, k) => Object.hasOwn(o, k);'
  const res = judgeEsFloor(reading([mod('assets/a.js', code)]))
  assert.deepEqual(res.fails, [], failsText(res))
  const pass = res.passes.join('\n')
  assert.match(pass, /getAnimations/)
  assert.match(pass, /structuredClone/)
  assert.match(pass, /hasOwn/)
})

// —— 判据三：.dev-node 焦点环口径（M4d 手机长按选中轮廓，见 css_floor_checks.mjs 红⑤）——

test('.dev-node 在场却缺 outline: none 必须判红（焦点环走 .focused 的 box-shadow，不用默认 outline）', () => {
  // 这条钉住红⑤的正向能力：含 .dev-node 却没声明 outline:none 的文件必须被抓。
  const css = [{ name: 'assets/index-x.css', text: '.dev-node{border-radius:50%} .dev-node:focus{color:red}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.equal(res.fails.length >= 1, true, `缺 outline 的 .dev-node 该判红：${failsText(res)}`)
  assert.match(failsText(res), /dev-node/)
})

test('.dev-node 三条都显式 outline: none 判绿（真 dist 的合法形状）', () => {
  const css = [{ name: 'assets/index-x.css',
    text: '.dev-node{outline:none} .dev-node:focus{outline:none} .dev-node:focus-visible{outline:none}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.deepEqual(res.fails, [], failsText(res))
})

test('红⑤ 只约束含 .dev-node 的文件：不含 .dev-node 的 CSS 不许被这条口径判红（假红回归）', () => {
  // css_floor_checks.mjs 红⑤ 的越界缺陷回归：它原本对每个 CSS 文件无条件跑，于是任何不含
  // .dev-node 的样式（别的 bundle 分片、测试 fixture、甚至 .a:focus{outline:2px}）都被误判红。
  const css = [{ name: 'assets/other.css', text: '.a{color:red} .b:focus{outline:2px solid}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.deepEqual(res.fails, [], failsText(res))
})

// —— 单源：构建配置与门必须说同一句话 ——

test('vite.config.js 的 build.target 必须逐字是 es2018（门与配置不能各说一套）', async () => {
  const src = await readFile(VITE_CONFIG, 'utf8')
  assert.match(src, /target:\s*'es2018'/,
    'build.target 不是 es2018 ⇒ 这条门钉的下限与真实构建不一致')
})

// —— CLI 契约：红只走 stderr（与窄屏门同一口径）——

test('CLI：干净 dist 绿在 stdout；含 ?? 的 JS 与含 flex gap 的 CSS 都红在 stderr 且 exit 1', async () => {
  const root = await mkdtemp(join(tmpdir(), 'm3e-es-'))
  // 三个各自独立的 assets 目录：同一目录里混干净与脏会整体红，测不出「绿那一发确实是绿」
  const goodDir = join(root, 'good', 'assets')
  const badJsDir = join(root, 'bad-js', 'assets')
  const badCssDir = join(root, 'bad-css', 'assets')
  await mkdir(goodDir, { recursive: true })
  await mkdir(badJsDir, { recursive: true })
  await mkdir(badCssDir, { recursive: true })
  await writeFile(join(goodDir, 'index-clean.js'), 'const a = (x) => [...x]; export { a }')
  await writeFile(join(goodDir, 'index-clean.css'), '.a{display:flex}\n.a > * + *{margin-left:8px}\n.g{display:grid;gap:8px}')
  await writeFile(join(badJsDir, 'index-bad.js'), 'const a = (o) => o ?? 1')
  await writeFile(join(badJsDir, 'index-bad.css'), '.a{color:red}')
  await writeFile(join(badCssDir, 'index-ok.js'), 'const a = 1')
  await writeFile(join(badCssDir, 'index-bad.css'), '.a{display:flex;gap:8px}')

  const good = await execFileP('node', [JUDGE, join(root, 'good')])
  assert.match(good.stdout, /PASS/, '绿要在 stdout 上给人话')
  assert.equal(good.stderr.trim(), '')

  for (const dir of [join(root, 'bad-js'), join(root, 'bad-css')]) {
    let threw = null
    try { await execFileP('node', [JUDGE, dir]) } catch (e) { threw = e }
    assert.ok(threw, `${dir} 红必须非 0 退出`)
    assert.equal(threw.code, 1)
    assert.equal(threw.stdout, '', '红一个字节都不许往 stdout 吐')
  }
  let jsThrow = null
  try { await execFileP('node', [JUDGE, join(root, 'bad-js')]) } catch (e) { jsThrow = e }
  assert.match(jsThrow.stderr, /\?\?/)
  let cssThrow = null
  try { await execFileP('node', [JUDGE, join(root, 'bad-css')]) } catch (e) { cssThrow = e }
  assert.match(cssThrow.stderr, /flex gap/)
})
