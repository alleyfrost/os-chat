import test from 'node:test'
import assert from 'node:assert/strict'
import { judgeShareSheet } from '../../../../scripts/m3/share_sheet_checks.mjs'

const SHEET = '.share-sheet{position:fixed;left:50%;width:min(520px, calc(100vw - 24px));max-width:calc(100vw - 24px)}'
const TARGETS = '.share-targets{display:flex;flex-wrap:wrap;gap:8px;max-height:32vh;overflow-y:auto;overscroll-behavior:none}'
const CHIP = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}'
const ok = [{ name: 'glass.css', text: [SHEET, TARGETS, CHIP].join('\n') }]
const judge = (css) => judgeShareSheet({ schema: 1, css })

test('合规样张全绿', () => {
  const r = judge(ok)
  assert.deepEqual(r.fails, [], r.fails.join('\n'))
  assert.equal(r.passes.length >= 3, true)
})

test('空 css 列表 = 判不了，必须是红（一条 CSS 都没交进来不许当绿）', () => {
  const r = judge([])
  assert.equal(r.fails.length >= 1, true, JSON.stringify(r))
  assert.match(r.fails.join('\n'), /判不了/)
})

test('没有 .share-sheet 块 = 判不了，必须是红', () => {
  const r = judge([{ name: 'glass.css', text: '.other{color:red}' }])
  assert.equal(r.fails.length >= 1, true, JSON.stringify(r))
})

test('.share-targets 缺 max-height 要红', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{display:flex;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('max-height: none 要红——值也得有界，不是只判在场', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:none;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('可滚那一轴没钉 overscroll 要红（与窄屏门逐轴口径同一）', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:32vh;overflow-y:auto}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /overscroll/)
})

test('chip 少了 text-overflow 要红（长 displayName 撑破盒子那条洞）', () => {
  const bad = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;white-space:nowrap}'
  const r = judge([{ name: 'g.css', text: SHEET + '\n' + TARGETS + '\n' + bad }])
  assert.match(r.fails.join('\n'), /text-overflow/)
})

test('.share-sheet 只写死 width、没有 viewport 上界要红', () => {
  const bad = '.share-sheet{position:fixed;width:520px}'
  const r = judge([{ name: 'g.css', text: bad + '\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-width/)
})

test('读数不是 v1 = 判不了，必须是红（哪怕 CSS 全合规）', () => {
  const r = judgeShareSheet({ schema: 2, css: ok })
  assert.equal(r.passes.length, 0, JSON.stringify(r.passes))
  assert.match(r.fails.join('\n'), /读数格式不是 v1/)
})

test('css 条目缺 text = 判不了，必须是红（不是当成没有 CSS 而放行）', () => {
  const r = judgeShareSheet({ schema: 1, css: [{ name: 'glass.css' }] })
  assert.equal(r.passes.length, 0, JSON.stringify(r.passes))
  assert.match(r.fails.join('\n'), /缺 name 或 text/)
})

// 终评 Important-2：值判据原本是**不锚定的子串正则**（/100vw/、/\d…(vh|px|%)/），
// 于是非法 CSS 里只要藏着那段字符串就骗得过它。下面四条就是当时被骗绿的样张：
// 每一条要么语法非法、要么语义正好是判据的反面（比视口还宽 / 负长度），一条都不该绿。
test('max-width:foo-100vw-bar 要红——100vw 出现在子串里不等于这一条系在 100vw 上', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:calc(100vw - 24px);max-width:foo-100vw-bar}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-width/)
})

test('width 与 max-width 都写 calc(1100vw/10) 要红——那是 110vw，比视口还宽的上界等于没有上界', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:calc(1100vw/10);max-width:calc(1100vw/10)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /没系在 100vw 上/)
})

test('max-height:-20px 要红——负长度不是「有界」，子串里的 20px 不算', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:-20px;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('max-height:1e3px 要红——CSS 长度没有科学计数法，子串里的 3px 不算', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:1e3px;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

// 收紧不能收过头：判据把「合法的 calc 组合」判红，就等于把将来正常的 CSS 改动也挡在门外，
// 那种红会被人在门上捅个口子。这两条钉住合法形状必须继续绿。
test('max-height:calc(100vh - 80px) 要继续绿——合法 dimension 组成的 calc 仍是有界', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:calc(100vh - 80px);overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.deepEqual(r.fails, [], r.fails.join('\n'))
})

test('!important 先剥掉再判值：合规值带 !important 绿，非法值带 !important 照样红', () => {
  const green = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:32vh !important;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.deepEqual(green.fails, [], green.fails.join('\n'))
  const red = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:foo-32vh-bar !important;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(red.fails.join('\n'), /max-height/)
})

// 窄复评 F1：上一轮只钉住**那四条样张**，没钉住那一**类**——「上界比视口还宽」。
// 「含一条 100vw 的长度」不等于「系在 100vw 上」：`100vw` 还能被乘、被加、被 max() 顶高。
// 这三条都是从另一头进来的同类值（`calc(1100vw/10)` 那条是同一类的另一种写法）。
test('width/max-width 都写 calc(100vw*1.1) 要红——乘出来的上界是 110vw，比视口还宽等于没有上界', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:calc(100vw*1.1);max-width:calc(100vw*1.1)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /没系在 100vw 上/)
})

test('calc(100vw + 1px) 要红——加号把上界推到视口之外，子串里确有 100vw 也不算', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:calc(100vw + 1px);max-width:calc(100vw + 1px)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /没系在 100vw 上/)
})

test('max(100vw, 3000px) 要红——max 只会往宽里走，min 才是往窄里收', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:max(100vw, 3000px);max-width:max(100vw, 3000px)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /没系在 100vw 上/)
})

test('calc(100vw - -24px) 要红——相邻两个运算符是一元负号，减掉负数等于加宽', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:calc(100vw - -24px);max-width:calc(100vw - -24px)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /没系在 100vw 上/)
})

// 窄复评 F2：上一版的 NUM 把 `0` 那一支的小数部分丢了 ⇒ `0.5vh`、`.5vh`、`calc(100vh - 0.5rem)`
// 这些**合法**值被误判红，而 `calc(100vh*1.5)` 反倒绿。判据把正常写法挡在门外，人就往门上捅口子。
test('小数长度要继续绿——0.5vh、.5vh、calc(100vh - 0.5rem)、calc(100vh*0.5) 都是合法的有界值', () => {
  for (const v of ['0.5vh', '.5vh', 'calc(100vh - 0.5rem)', 'calc(100vh*0.5)', 'calc(100vh / 2)']) {
    const r = judge([{ name: 'g.css', text: SHEET + `\n.share-targets{max-height:${v};overflow-y:auto;overscroll-behavior:none}\n` + CHIP }])
    assert.deepEqual(r.fails, [], `${v} ⇒ ${r.fails.join('；')}`)
  }
})

// 窄复评 F4：`!important` 只在**尺寸**判据前剥了，`overflow-y:auto !important` 这种合规值被判红。
// 剥的位置应该在「读进值」那一步，不是在每个判据前——否则下一个用值的判据会再漏一次。
test('overflow-y:auto !important 与 overscroll-behavior:none !important 要继续绿', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:32vh;overflow-y:auto !important;overscroll-behavior:none !important}\n' + CHIP }])
  assert.deepEqual(r.fails, [], r.fails.join('\n'))
})

// 收紧之后合规写法还是得绿：玻璃那份用的 min(…, calc(100vw - …)) 与裸 100vw、min(100vw, 520px) 三种形状。
test('系在 100vw 上的三种合规形状都要绿（min 里减、裸 100vw、min(100vw, 520px)）', () => {
  for (const w of ['min(520px, calc(100vw - 24px))', '100vw', 'min(100vw, 520px)', 'calc(100vw - 24px)']) {
    const r = judge([{ name: 'g.css', text: `.share-sheet{width:${w};max-width:calc(100vw - 24px)}\n` + TARGETS + '\n' + CHIP }])
    assert.deepEqual(r.fails, [], `${w} ⇒ ${r.fails.join('；')}`)
  }
})
