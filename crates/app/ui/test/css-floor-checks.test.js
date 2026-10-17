// CSS 写法下限门的判据回归测试（M3g-T1）。
// 为什么从「点名」升级成「判红」：M3f 那一次真机轮（Chrome/78，CDY-AN00）把三族 CSS 写法**量成了坏的**——
// `min()` 整条声明被丢（分享弹层设计 336px、实测 121.995px）、flex `gap` 声明在 CSSOM 里但布局不认（声明 10px、实测间距 0）、
// `:has()` 整条规则不进 CSSOM（抽屉开着时底栏不隐藏）。读数在 `docs/superpowers/capture/m3f-es2018-2026-10-17/` 第 5 节。
// 判据继续只点名，就等于把已知的设备缺陷留给下一次肉眼门——所以这三族现在是红。
//
// 两条口径仍然分开，不许混：
// ① 只有**真机量过的三族**判红（外加同族的 `max()` / `clamp()`——同一函数族、同一 Chrome 79 界、同一种丢声明的形状）。
// ② 其余写法仍只点名：静态扫描给不出「CSSOM 在不在 + 几何对不对」两头读数。`inset` 就是活例——
//    `CSS.supports("inset","0")` 在这台上回 false，那条声明却**生效**（lightningcss 按 target 把简写降级成四边长写）。
//    把没证过的写法判红，就是把推理当读数。
//
// gap 那一族要按**容器的 display** 分家：grid `gap` 从 Chrome 57 就有（真机生效），flex `gap` 要 84+（真机不生效）。
// display 可能写在另一条规则里（媒体查询里只补 `row-gap`），所以判据先把「同一个选择器的 display」建索引再判。
// 索引不到 display 时**判红**（fail closed）：静态扫描认不出这套版式，就该由人来看一眼，不该静默放过。
import test from 'node:test'
import assert from 'node:assert/strict'
import { judgeCssFloor, SCHEMA } from '../../../../scripts/m3/css_floor_checks.mjs'

const reading = (css) => ({ schema: SCHEMA, css })
const sheet = (name, text) => ({ name, text })
const failsText = (r) => r.fails.join('\n')

// —— 红名单：真机量过的三族 ——

test('flex 容器的 gap 判红（真机：声明在 CSSOM 里、布局不认，实测间距 0）', () => {
  const r = judgeCssFloor(reading([sheet('a.css', '.meta { display: flex; align-items: center; gap: 10px; }')]))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /a\.css/)
  assert.match(r.fails[0], /\.meta/)
  assert.match(r.fails[0], /gap:10px|gap: 10px/)
  assert.match(r.fails[0], /flex/)
})

test('row-gap / column-gap 落在 flex 容器上同样判红', () => {
  const r = judgeCssFloor(reading([sheet(
    'b.css',
    '.toolbar { display: flex; }\n@media (max-width: 520px) { .toolbar { flex-wrap: wrap; row-gap: 6px; column-gap: 4px; } }',
  )]))
  assert.equal(r.fails.length, 2, failsText(r))
  assert.match(failsText(r), /row-gap/)
  assert.match(failsText(r), /column-gap/)
})

test('display 写在另一条规则里也要抓到（媒体查询只补 gap 的那种形状）', () => {
  const r = judgeCssFloor(reading([sheet(
    'c.css',
    '.x { display: flex; }\n.x .y { gap: 8px; }\n@media (max-width: 520px) { .x { row-gap: 6px; } }',
  )]))
  // `.x .y` 自己没有任何 display 线索，`.x` 才是 flex 容器——这一处按「认不出就不放过」判红，
  // `.x` 的 row-gap 按另一条规则里的 display:flex 判红。两红，且红话要能指回容器。
  assert.equal(r.fails.length, 2, failsText(r))
})

test('grid 容器的 gap 不判红（真机：grid gap 自 Chrome 57 生效）', () => {
  const r = judgeCssFloor(reading([sheet('d.css', '.filecard { display: grid; gap: 6px 10px; align-items: center; }')]))
  assert.equal(r.fails.length, 0, failsText(r))
})

test('inline-grid 也算 grid 家；inline-flex 算 flex 家', () => {
  const grid = judgeCssFloor(reading([sheet('e.css', '.a { display: inline-grid; gap: 4px; }')]))
  assert.equal(grid.fails.length, 0, failsText(grid))
  const flex = judgeCssFloor(reading([sheet('f.css', '.b { display: inline-flex; gap: 4px; }')]))
  assert.equal(flex.fails.length, 1, failsText(flex))
})

test('认不出 display 的 gap 判红，不许静默放过（fail closed）', () => {
  const r = judgeCssFloor(reading([sheet('g.css', '.unknown { gap: 8px; }')]))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /认不出|没有 display/)
})

test('多选择器共用一条规则时，只要有一员是 flex 就判红', () => {
  const r = judgeCssFloor(reading([sheet(
    'h.css',
    '.grid-one { display: grid; }\n.flex-one { display: flex; }\n.grid-one, .flex-one { gap: 5px; }',
  )]))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /\.flex-one/)
  assert.match(r.fails[0], /flex/)
})

test('多选择器全是 grid 员时判绿', () => {
  const r = judgeCssFloor(reading([sheet(
    'h2.css',
    '.g1 { display: grid; }\n.g2 { display: inline-grid; }\n.g1, .g2 { gap: 5px; }',
  )]))
  assert.equal(r.fails.length, 0, failsText(r))
})

test('min() / max() / clamp() 在声明值里判红（真机：整条声明被丢，width 直接不存在）', () => {
  const r = judgeCssFloor(reading([sheet(
    'i.css',
    '.share-sheet { width: min(520px, calc(100vw - 24px)); } .a { max-width: max(120px, 30vw); } .b { font-size: clamp(12px, 2vw, 15px); }',
  )]))
  assert.equal(r.fails.length, 3, failsText(r))
  assert.match(failsText(r), /min\(/)
})

test('媒体特性 min-width / max-width 与自定义属性名不吃 min() 那条判据', () => {
  const r = judgeCssFloor(reading([sheet(
    'j.css',
    '.dot { min-width: 18px; max-width: 100%; } .x { --pad-min: 4px; } .y { padding: calc(100vw - 24px); }',
  )]))
  assert.equal(r.fails.length, 0, failsText(r))
})

test(':has() 在选择器里判红（真机：整条规则不进 CSSOM）；注释里提到它不算', () => {
  const r = judgeCssFloor(reading([sheet(
    'k.css',
    '/* 旧写法：.stage:has(.dev-node:hover) .orbit { animation-play-state: paused; } */\n.shell { display: block; }',
  )]))
  assert.equal(r.fails.length, 0, failsText(r))
  const r2 = judgeCssFloor(reading([sheet('l.css', '.shell:has(.panel-drawer) .toolbar { display: none; }')]))
  assert.equal(r2.fails.length, 1, failsText(r2))
  assert.match(failsText(r2), /:has\(/)
})

test('边距模拟的写法判绿（M3g 的落码形状：容器不留 gap，子项挨着加 margin）', () => {
  const r = judgeCssFloor(reading([sheet(
    'm.css',
    '.meta { display: flex; align-items: center; }\n.meta > * + * { margin-left: 10px; }\n.share-sheet { width: 520px; max-width: calc(100vw - 24px); }\n.stage.node-hover .orbit { animation-play-state: paused; }',
  )]))
  assert.equal(r.fails.length, 0, failsText(r))
})

// —— 点名名单（不判红）——

test('未证的写法仍然只点名：inset 这种「supports=false 却生效」的不许判红', () => {
  const r = judgeCssFloor(reading([sheet('n.css', '.ring { inset: 0; position: absolute; aspect-ratio: 1; }')]))
  assert.equal(r.fails.length, 0, failsText(r))
  const named = r.passes.join('\n')
  assert.match(named, /inset ×1/)
  assert.match(named, /aspect-ratio ×1/)
})

test('@container / @layer / :is() / :where() 仍然只点名', () => {
  const r = judgeCssFloor(reading([sheet(
    'o.css',
    '.a:is(.b, .c) { color: red; } .d:where(.e) { color: blue; } @layer base { .f { color: green; } } @container (min-width: 200px) { .g { color: pink; } }',
  )]))
  assert.equal(r.fails.length, 0, failsText(r))
  const named = r.passes.join('\n')
  for (const label of [':is()', ':where()', '@container', '@layer']) assert.match(named, new RegExp(label.replace('(', '\\(').replace(')', '\\)')))
})

// —— bail：读数不全就不许读成「没有超标写法」——

test('读数缺一项就 bail：schema 不对、css 不是数组、一条都没扫到、条目缺字段', () => {
  assert.match(failsText(judgeCssFloor({ schema: 99, css: [] })), /读数格式不是 v/)
  assert.match(failsText(judgeCssFloor({ schema: SCHEMA, css: 'nope' })), /不是数组/)
  assert.match(failsText(judgeCssFloor(reading([]))), /一个 CSS 文件都没扫到/)
  assert.match(failsText(judgeCssFloor(reading([{ name: 'a.css' }]))), /没交来 CSS 文本/)
  assert.match(failsText(judgeCssFloor(reading([{ text: '.a{gap:1px}' }]))), /缺 name/)
})

test('空文件不判红也不点名（判绿），但一份 CSS 都没有要 bail', () => {
  const r = judgeCssFloor(reading([sheet('empty.css', '')]))
  assert.equal(r.fails.length, 0, failsText(r))
  assert.match(failsText(judgeCssFloor(reading([{ name: 'x.css', text: undefined }]))), /没交来 CSS 文本/)
})
