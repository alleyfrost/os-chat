// 分享弹层 CSS 判据的离线回归（M3e-T5，M3g-T4 改了判据①，M3g-T7 加判据④⑤）。
//
// M3g 那一改的来龙去脉：判据①旧半截要求 **width 也必须 viewport 相对**，而真实玻璃层用
// `width: min(520px, calc(100vw - 24px))` 去满足它。M3f 真机轮量到 `min()` 在下限机
// （CDY-AN00 = Chrome/78.0.3904.108）上**整条声明不进 CSSOM** ——那条门一直在把作者往一个
// 设备上会整条丢掉的写法上推。现在的口径是「收口上界存在且设备认」：
// width 写什么都行（有界即可，真值最终由 max-width 封顶），max-width 必须系在 100vw 上、
// 且两条值都不许含 min()/max()/clamp()。330px 固定宽在 360 视口上本来就不溢出，
// 旧断言把它判红是过强断言。
//
// M3g-T6 真机复量又量到两头判据①看不见的：可见盒比内容盒宽出 34px（⇒ 判据④），
// 以及子项自己那条 `margin: 0` 把容器间距按书写顺序吃掉（⇒ 判据⑤）。
import test from 'node:test'
import assert from 'node:assert/strict'
import { judgeShareSheet } from '../../../../scripts/m3/share_sheet_checks.mjs'

const SPACING = '.share-sheet.share-sheet > * + *{margin-top:10px}'
const SHEET = '.share-sheet{position:fixed;left:50%;box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)}\n' + SPACING
const TARGETS = '.share-targets{display:flex;flex-wrap:wrap;gap:8px;max-height:32vh;overflow-y:auto;overscroll-behavior:none}'
const CHIP = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}'
const ok = [{ name: 'glass.css', text: [SHEET, TARGETS, CHIP].join('\n') }]
const judge = (css) => judgeShareSheet({ schema: 1, css })

test('合规样张全绿', () => {
  const r = judge(ok)
  assert.deepEqual(r.fails, [], r.fails.join('\n'))
  assert.equal(r.passes.length >= 5, true)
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

test('.share-sheet 只写 width、没有收口上界要红（写死 px 不再算罪，缺上界才是）', () => {
  const bad = '.share-sheet{position:fixed;box-sizing:border-box;width:520px}'
  const r = judge([{ name: 'g.css', text: bad + '\n' + SPACING + '\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-width/)
})

test('width 用 min() 要红——下限机（Chrome/78）实测整条声明不进 CSSOM，写了等于没写', () => {
  // 这一条正是旧判据**放行**的形状：它把 width 也要求成 viewport 相对，作者只好用 min() 去满足，
  // 而 min() 在设备上会被整条丢掉。旧门在这里是绿的，所以它是这条测试的 RED。
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:min(520px, calc(100vw - 24px));max-width:calc(100vw - 24px)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /width.*min\(\)|min\(\).*width/)
})

test('max-width 用 min() 也要红——上界整条丢 ⇒ 等于没有上界，比 width 丢更糟', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:520px;max-width:min(100vw - 24px, 520px)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-width.*min\(\)|min\(\)/)
})

test('width/max-width 里的 max() 与 clamp() 同样要红——同一族下限机整条丢', () => {
  for (const [prop, v] of [['width', 'max(520px, 10vw)'], ['width', 'clamp(300px, 50vw, 520px)'],
    ['max-width', 'clamp(200px, 100vw - 24px, 520px)'], ['max-width', 'max(100vw, 3000px)']]) {
    const sheet = prop === 'width'
      ? `.share-sheet{box-sizing:border-box;width:${v};max-width:calc(100vw - 24px)}`
      : `.share-sheet{box-sizing:border-box;width:520px;max-width:${v}}`
    const r = judge([{ name: 'g.css', text: sheet + '\n' + TARGETS + '\n' + CHIP }])
    assert.match(r.fails.join('\n'), /Chrome 78|下限机|整条/, `${prop}:${v} 该按设备下限判红`)
  }
})

test('width 是认不出的值（auto / var(…) / 百分比以外的野值）要红——有界性判不了不算过', () => {
  for (const v of ['auto', 'var(--w)', 'min-content']) {
    const r = judge([{ name: 'g.css', text: `.share-sheet{width:${v};max-width:calc(100vw - 24px)}\n` + TARGETS + '\n' + CHIP }])
    assert.match(r.fails.join('\n'), /width/, `width:${v} 该红`)
  }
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

test('max(100vw, 3000px) 要红——它既往宽里走、又是下限机整条丢的那族（拦在方向判据之前）', () => {
  const r = judge([{ name: 'g.css', text: '.share-sheet{width:max(100vw, 3000px);max-width:max(100vw, 3000px)}\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /Chrome 79/)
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

// 收紧之后合规写法还是得绿：设备认的下界写法——固定 px、calc 里的 vw、裸 100vw 三种都配 viewport 相对的 max-width。
test('收口上界系在 100vw 上 + width 有界不含算术函数 ⇒ 绿（三种 width 写法一律）', () => {
  for (const w of ['520px', 'calc(480px + 2vmin)', '84%', '30rem', '100vw']) {
    const r = judge([{ name: 'g.css', text: `.share-sheet{box-sizing:border-box;width:${w};max-width:calc(100vw - 24px)}\n` + SPACING + '\n' + TARGETS + '\n' + CHIP }])
    assert.deepEqual(r.fails, [], `${w} ⇒ ${r.fails.join('；')}`)
  }
})

// —— M3g-T7 判据④⑤：两头都由 M3g-T6 的真机读数引出，静态门原本都看不见 ——
const sheetBlock = (decls, spacing = SPACING) => `.share-sheet{${decls}}\n${spacing}\n${TARGETS}\n${CHIP}`
const onlySheet = (r) => r.fails.filter((f) => !/share-targets/.test(f))

test('判据④：同一条规则里 width/max-width 齐了但不写 box-sizing 要红——可见盒比内容盒宽出 padding+border', () => {
  // 这一条正是上一版判据**放行**的形状：判据①只问「有没有一条系在 100vw 上的上界」，
  // 不问那条上界封的是哪个盒。真机（360 视口）读到的却是 336 的内容盒 + 370 的可见盒。
  const r = judge([{ name: 'g.css', text: sheetBlock('width:520px;max-width:calc(100vw - 24px)') }])
  assert.equal(onlySheet(r).length, 1, JSON.stringify(r.fails))
  assert.match(onlySheet(r)[0], /box-sizing/)
  assert.match(onlySheet(r)[0], /370px/)
})

test('判据④：padding 与 border 写在另一条规则里（.panel）也要红——判的是这一条声明，不是差值', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('width:520px;max-width:calc(100vw - 24px);padding:14px 16px 16px') }])
  assert.match(onlySheet(r).join('\n'), /box-sizing/)
})

test('判据④：content-box 显式写出来同样要红（写没写死都是内容盒封顶）', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:content-box;width:520px;max-width:calc(100vw - 24px)') }])
  assert.match(onlySheet(r).join('\n'), /box-sizing:content-box/)
})

test('判据④：box-sizing:border-box 绿——同一条规则里 width 与 max-width 都齐', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)') }])
  assert.deepEqual(onlySheet(r), [], JSON.stringify(r.fails))
})

test('判据⑤：容器类只写一遍要红——子项那条单子类 margin:0 在同特异度下按顺序吃掉它', () => {
  // 真机读数：`.share-summary` 的 margin-top 声明 10px、computed 0px（被同文件后面的 `.share-summary{margin:0}` 吃掉）。
  const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)', '.share-sheet > * + *{margin-top:10px}') }])
  assert.match(onlySheet(r).join('\n'), /特异度 \(0,1,0\)/)
})

test('判据⑤：`.share-sheet header > * + *` 那种 (0,1,1) 同样要红——元素段不补 b 那一档', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)', '.share-sheet header > * + *{margin-left:10px}') }])
  assert.match(onlySheet(r).join('\n'), /特异度 \(0,1,1\)/)
})

test('判据⑤：容器类写两遍绿；`:not(:last-child)`、`> *` 两种写法走同一条尺子', () => {
  for (const sp of [
    '.share-sheet.share-sheet > * + *{margin-top:10px}',
    '.share-sheet.share-sheet > :not(:last-child){margin-bottom:10px}',
    '.share-sheet.share-sheet > *{margin-top:8px}',
    '.share-sheet.share-sheet .x > * + *{margin-left:8px}',
  ]) {
    const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)', sp) }])
    assert.deepEqual(onlySheet(r), [], `${sp} ⇒ ${r.fails.join('；')}`)
  }
})

test('判据⑤：一条子项间距规则都没有要红——判不了不算过', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)', '') }])
  assert.match(onlySheet(r).join('\n'), /没有点到 \.share-sheet 的子项间距规则/)
})

test('判据⑤：一条规则都盖不住子项的野选择器不算间距规则（`* + *` 前面没点容器名 ⇒ 落回「没有间距规则」）', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('box-sizing:border-box;width:520px;max-width:calc(100vw - 24px)', '* + *{margin-top:10px}') }])
  assert.match(onlySheet(r).join('\n'), /没有点到 \.share-sheet 的子项间距规则/)
})

test('判据④⑤一起上：两头都缺就是两条红（各管一头，不合并成一条）', () => {
  const r = judge([{ name: 'g.css', text: sheetBlock('width:520px;max-width:calc(100vw - 24px)', '.share-sheet > * + *{margin-top:10px}') }])
  assert.equal(onlySheet(r).length, 2, JSON.stringify(r.fails))
})
