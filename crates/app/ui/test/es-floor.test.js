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
// 两条口径分开写死，不许混：
// ① 语法判据按**构建下限 es2018** 判红（比 Chrome 78 的真实支持面更严，是保守界）。
//    红话只能说「比下限新」，不能说「这台设备不支持」——class 字段这类 Chrome 78 其实支持。
// ② CSS 写法与运行时 API 的 Chrome 下限**只点名不判红**：产物里有没有生效是设备上量出来的
//    （这台机当场量到 `CSS.supports("inset","0")===false`、`:has()` false、`Element.getAnimations` undefined），
//    静态扫描只能给出暴露面，不能替设备说话。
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

const reading = (js, css = []) => ({ schema: 1, target: 'es2018', js, css })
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
  const noTarget = judgeEsFloor({ schema: 1, js: [mod('assets/a.js', 'const a = 1')] })
  assert.equal(noTarget.fails.length, 1, failsText(noTarget))
  const other = judgeEsFloor({ schema: 1, target: 'es2022', js: [mod('assets/a.js', 'const a = 1')] })
  assert.equal(other.fails.length, 1, failsText(other))
})

// —— 判据二：CSS 与运行时 API 的下限暴露面，只点名不判红 ——

test('CSS 里的 inset / :has() / flex gap 只进 PASS 点名，绝不进 fails', () => {
  const css = [{ name: 'assets/index-x.css',
    text: '.a{position:absolute;inset:0} .b:has(.c){color:red} .d{display:flex;gap:10px}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.deepEqual(res.fails, [], failsText(res))
  const pass = res.passes.join('\n')
  assert.match(pass, /inset/, 'PASS 行要点名 inset')
  assert.match(pass, /:has/)
  assert.match(pass, /gap/)
})

test('CSS 点名数的是**属性本身**：box-shadow 的 inset 关键字、--inset 变量名、row-gap 都不算这一形', () => {
  // 2026-10-17 在真实 dist 上实测到的假暴露面：按子串数 `inset` 量到 ×16（本文件真正用 inset 属性只有 5 处），
  // 其余全是 `box-shadow: inset …` 的关键字和 `--inset: 84px` 的变量名；`gap:` 同理会把 row-gap/column-gap 数进来。
  // 点名的东西数错了，读门的人就照错数字决策。
  const css = [{ name: 'assets/index-x.css', text: '.a{box-shadow: inset 0 1px 0 #fff; left: var(--inset)}'
    + ' .b{--inset: 84px} .c{padding: var(--inset)} .d{inset: 0} .e{row-gap: 4px; column-gap: 6px} .f{gap: 8px}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  const pass = res.passes.join('\n')
  assert.match(pass, /inset ×1（/, '只有 .d 那一条 inset 属性该被数到：' + pass)
  assert.match(pass, /gap ×1（/, '只有 .f 的简写 gap 该被数到：' + pass)
})

test('CSS 数学函数 min()/max()/clamp() 要点名（Chrome 79+，es2018 也降不掉它）', () => {
  // 真实 dist 实测：把 target 降到 es2018 后 lightningcss 确实替我们把 `inset: 0` 摊成了四边，
  // 但 `min(520px, 100vw - 24px)` 这类函数它降不掉——旧引擎直接丢弃整条声明。@media (min-width: …) 不算。
  const css = [{ name: 'assets/index-x.css',
    text: '@media (min-width:374px){.a{width:1px}} .b{width:min(520px,100vw - 24px)} .c{height:max(20px,3vh)} .d{font-size:clamp(12px,2vw,16px)}' }]
  const res = judgeEsFloor(reading([mod('assets/a.js', 'const a = 1')], css))
  assert.deepEqual(res.fails, [], failsText(res))
  const pass = res.passes.join('\n')
  assert.match(pass, /min\(\) ×1（/, '@media (min-width) 不许算，只有 .b 该被数到：' + pass)
  assert.match(pass, /max\(\) ×1（/)
  assert.match(pass, /clamp\(\) ×1（/)
})

test('同一形散在多个文件里只点一次名，计数是跨文件加总', () => {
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

// —— 单源：构建配置与门必须说同一句话 ——

test('vite.config.js 的 build.target 必须逐字是 es2018（门与配置不能各说一套）', async () => {
  const src = await readFile(VITE_CONFIG, 'utf8')
  assert.match(src, /target:\s*'es2018'/,
    'build.target 不是 es2018 ⇒ 这条门钉的下限与真实构建不一致')
})

// —— CLI 契约：红只走 stderr（与窄屏门同一口径）——

test('CLI：干净 dist 绿在 stdout；含 ?? 的 dist 红只走 stderr 且 exit 1', async () => {
  const root = await mkdtemp(join(tmpdir(), 'm3e-es-'))
  // 两个各自独立的 assets 目录：同一目录里混干净与脏会整体红，测不出「绿那一发确实是绿」
  const goodDir = join(root, 'good', 'assets')
  const badDir = join(root, 'bad', 'assets')
  await mkdir(goodDir, { recursive: true })
  await mkdir(badDir, { recursive: true })
  await writeFile(join(goodDir, 'index-clean.js'), 'const a = (x) => [...x]; export { a }')
  await writeFile(join(goodDir, 'index-clean.css'), '.a{display:flex;gap:8px}')
  await writeFile(join(badDir, 'index-bad.js'), 'const a = (o) => o ?? 1')

  const good = await execFileP('node', [JUDGE, join(root, 'good')])
  assert.match(good.stdout, /PASS/, '绿要在 stdout 上给人话')
  assert.equal(good.stderr.trim(), '')

  let threw = null
  try { await execFileP('node', [JUDGE, join(root, 'bad')]) } catch (e) { threw = e }
  assert.ok(threw, '红必须非 0 退出')
  assert.equal(threw.code, 1)
  assert.equal(threw.stdout, '', '红一个字节都不许往 stdout 吐')
  assert.match(threw.stderr, /\?\?/)
})
