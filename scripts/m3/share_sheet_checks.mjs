#!/usr/bin/env node
// 分享弹层的 CSS 声明判据（M3e-T5；M3g-T4 改了判据①；M3g-T7 加了判据④⑤）。
// 只判决，不测量、不改 CSS。
// 读的是**源码** glass.css（作者的声明），不是 dist——dist 里这几条会被 lightningcss 重写，
// 判据跟着重写后的形状走，就会随构建器版本漂。
// M3g-T6 真机复量新增的两条各钉一头：
//   ④ 弹层按整盒封顶——content-box 下判据①那条 max-width 封的是内容盒，可见盒还要加左右 padding/border
//      （真机 336px 的内容盒量出 370px 的可见盒，360 视口两侧各切 5px）。
//   ⑤ 子项间距那条 margin 要盖得住子项自己——同特异度的单子类 `margin: 0` 会按顺序把它归零
//      （真机 `.share-summary` 声明 10px、computed 0px）。
import { readFile } from 'node:fs/promises'
import { basename, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const SCHEMA = 1

const stripComments = (text) => String(text ?? '').replace(/\/\*[\s\S]*?\*\//g, ' ')

// 「选择器 { 声明 }」的**顶层**块。花括号配平扫描，深度 >0 的内容整块跳过：
// @media/@supports 里的嵌套本判据不看——这四条都是无条件的布局声明，将来真要按媒体查询分档，
// 判据得连这条一起改，不能让它悄悄只查外层。
// 扫不到配平的右括号（截断/损坏的 CSS）就停，剩下字节不产块 ⇒ 对应判据落回「这块不存在」= 红，不空过。
const parseBlocks = (text) => {
  const src = stripComments(text)
  const out = []
  let i = 0
  let chunkStart = 0
  while (i < src.length) {
    if (src[i] !== '{') { i++; continue }
    const sel = src.slice(chunkStart, i).trim()
    let depth = 1
    let j = i + 1
    while (j < src.length && depth > 0) {
      if (src[j] === '{') depth++
      else if (src[j] === '}') depth--
      j++
    }
    if (depth !== 0) break
    if (sel && !sel.startsWith('@')) {
      out.push({ sel, decls: parseDecls(src.slice(i + 1, j - 1)) })
    }
    i = j
    chunkStart = j
  }
  return out
}

// 一条声明 = 「属性: 值」。CSS 用分号分隔声明，值里不会有分号；calc()/min() 里只有逗号和空格，
// 所以按分号切不会把值劈开。属性名与值统一小写：CSS 这两者本就 ASCII 大小写不敏感，判据不该因大小写漂红绿。
// `!important` 是**声明级**的后缀，剥在这里：留给每个判据各自剥，就会漏掉下一个用值的判据
// （上一版只剥了尺寸那两条，`overflow-y:auto !important` 这种合规值被判红）。
const stripImportant = (v) => String(v ?? '').replace(/\s*!\s*important\s*$/, '').trim()
const parseDecls = (body) => {
  const m = new Map()
  for (const raw of body.split(';')) {
    const d = raw.trim()
    if (!d) continue
    const k = d.indexOf(':')
    if (k <= 0) continue // 没冒号（或空属性名）不是声明：丢掉，不猜它是什么
    m.set(d.slice(0, k).trim().toLowerCase(), stripImportant(d.slice(k + 1).trim().toLowerCase()))
  }
  return m
}

// 选择器命中按**选择器列表里的整条**判，不吃裸子串：子串会把 `.share-sheet` 判到 `.share-sheet-inner`
// 那种别的东西上，`.share-sheet header` 会被读成弹层本体（那条 379px 的读数就来自把它当本体）。
const parts = (sel) => sel.split(',').map((p) => p.trim()).filter(Boolean)
const isSelf = (cls, b) => parts(b.sel).some((p) => p === '.' + cls)
const isDesc = (cls, b) =>
  parts(b.sel).some((p) => p !== '.' + cls && new RegExp('^\\.' + cls + '(?=[\\s>+~])').test(p))
// 特异度按 (id, 类/伪类/属性, 元素/伪元素) 三段算，只取**选择器列表里最高的那一段**：
// 这条判据问的是「这条容器间距规则会不会被子项自己的规则盖住」，最低那一段盖不住不等于最高那段也盖不住。
// 计数用词法扫：`#id`→a，`.类`/`:伪类`/`[属性]`→b，元素名→c（`*` 与组合符不计数）。
// `:not(:last-child)` 只数到外层那个伪类（参数的特异度按 CSS 规格取最高一条，这里参数就是 `:last-child`
// ⇒ 同一档），`:where(…)` 恒 0 但本文件没用。认不出来的形状一律往**高**算，宁可漏判形状不误判安全。
const SPEC_TOKEN = /(\[[^\]]*\])|(#[\w-]+)|(\.[\w-]+)|(:[\w-]+(?:\([^()]*\))?)|([*])|([\w-]+)/g
const specificity = (sel) => {
  let best = [0, 0, 0]
  for (const part of parts(sel)) {
    let a = 0, b = 0, c = 0
    for (const m of part.matchAll(SPEC_TOKEN)) {
      const t = m[0]
      if (t.startsWith('#')) a++
      else if (t.startsWith('.') || t.startsWith(':') || t.startsWith('[')) b++
      else if (t !== '*' && /^[a-z]/i.test(t)) c++
    }
    if (a > best[0] || (a === best[0] && (b > best[1] || (b === best[1] && c > best[2])))) best = [a, b, c]
  }
  return best
}
// 「弹层的子项间距规则」= 某一段选择器里点到 `.share-sheet`、结尾是子项组合符
// （`> * + *` / `> *` / `> :not(:last-child)`——三种写法同一件事：给挨着的子项一条缝）。
const SPACING_TAIL = /(?:^|[\s>+])\*\s*\+\s*\*$|(?:^|[\s>+])\*$|:not\(:last-child\)$/
const sheetSpacingParts = (sel) => parts(sel).filter((p) => p.includes('.share-sheet') && SPACING_TAIL.test(p.trim()))
// 值判据一律**整值锚定**，不吃子串。最早那版是 /100vw/ 和 /\d(\.\d+)?(vh|px|%)/ 这种子串正则，
// 实测被四种值骗绿：foo-100vw-bar、calc(1100vw/10)（那是 110vw，比视口还宽的上界=没有上界）、
// -20px（负长度）、1e3px（CSS 长度没有科学计数法）。子串正则的失效方式是**静默放行**，
// 而这条判据守的正是「上界真的存在」，所以宁可严：认不出的 token 一律算野 ⇒ 红。
// 拆 token 时**运算符要留在流里**（`calc(100vw*1.1)` 的 `*` 可以贴着操作数写，所以先给它垫空格再切）：
// 上一版把 `*` `/` 当分隔符吃掉，乘出来的 110vw 就从另一头混进来了（窄复评 F1）。
// 逗号**保留**成 token：它把 min(a, b) 的两个操作数隔开，去掉就会出现「两个操作数贴在一起」的假野值。
const OPS = new Set(['+', '-', '*', '/'])
const valueTokens = (v) => String(v ?? '')
  .replace(/[-*/+,]/g, (m) => ` ${m} `)
  .replace(/[()]/g, ' ')
  .split(/\s+/)
  .filter(Boolean)
// NUM 必须整段包进非捕获组再拼：`^` + `0|1…` 直拼出来的正则是 `^0` 或 `…$` 两半，
// 前半把后半的起始锚吃掉了——于是 `-20px`、`1e3px` 这类带前缀的值照样匹配（这条是踩过的现场，
// 靠上面那两条红测试抓出来的）。小数那一支要写成 `\d+(\.\d+)?|\.\d+`：上一版的 `0|[1-9]\d*(…)?`
// 让 `0` 那一支丢了小数部分，`0.5vh`/`.5vh` 这些**合法**值被误判红、`calc(100vh*1.5)` 反倒绿（窄复评 F2）。
// 科学计数法仍然算野：CSS 长度里没有 `1e3px` 这种写法。
const NUM = '\\d+(?:\\.\\d+)?|\\.\\d+'
const isNum = (t) => new RegExp('^(?:' + NUM + ')$').test(t)
const isLength = (t, units) => new RegExp('^(?:' + NUM + ')(?:' + units.join('|') + ')$').test(t)
// 算术函数名。var()/env()/CSS 关键字（auto|none|min-content…）都不在这里——它们要么无上界，要么判不了，
// 落进「野 token」⇒ 红。
const FUNCS = new Set(['calc', 'min', 'max', 'clamp'])
// 单位白名单。**两个判据共用同一份**（上一版尺寸用 vh/px/%、viewport 用全表，同族的判据两套词汇，
// `calc(100vh - 0.5rem)` 这种合法有界值被自己的词汇差判红）。
// dvh/svh/lvh 与 dvw/sw/lw 这一族**故意不进**：它们在下限机（Chrome/78）上整条丢弃，
// 判据给它开绿等于把「这条 CSS 在低端机上不存在」判成成立。要带它们进来，得连 es_floor 那条门一起改。
const ALL_UNITS = ['px', '%', 'em', 'rem', 'vh', 'vw', 'vmin', 'vmax', 'ch', 'pt', 'cm', 'mm', 'in']
// 括号被丢掉 ⇒ 这条流是**平铺**的：判据只问「操作数与运算符是否交替」，不问嵌套。
// 平铺会不会让更宽的写法混进来？viewport 那条不吃 `+ * /`、也不吃 max()/clamp()，
// 嵌套想变宽必须用这几个之一，所以嵌套本身不构成绕过面（窄复评里问过这一点，答案在这句）。
const alternates = (toks, units) => {
  let lengths = 0
  let slot = 'operand' // 开头、函数名后、逗号后、运算符后都要一个操作数
  for (const t of toks) {
    if (FUNCS.has(t)) {
      if (slot !== 'operand') return false
      continue // 函数名占住「操作数」这一格，它里面还要再来一个操作数
    }
    if (t === ',' || OPS.has(t)) {
      if (slot !== 'op') return false
      slot = 'operand'
      continue
    }
    if (slot !== 'operand') return false // 两个操作数贴在一起 = 少了运算符
    if (isLength(t, units)) { lengths++; slot = 'op'; continue }
    if (isNum(t)) { slot = 'op'; continue }
    return false // 认不出的 token：野 ⇒ 红
  }
  return slot === 'op' && lengths > 0
}
const cleanExpr = (v, units) => alternates(valueTokens(v), units)
// 有界 = 整值合法（只由这几个算术函数、运算符、纯数字和白名单单位的长度组成）**且**里面至少有一条长度。
const boundedSize = (v) => cleanExpr(v, ALL_UNITS)
// viewport 相对上界要同时满足三件：整值合法、里面**确有一条 100vw 那一档的长度**（110vw/50vw 都不算钉住视口）、
// 并且这条值只可能往**窄**里收。往宽里走的写法一律算「没有上界」：`+`（视口外）、`*`（1.1 倍视口）、
// `max()`/`clamp()`（只会取更大）都归这一类。
// 「算不出方向」按红处理：这条判据守的就是上界存在，判不了不算过。
// M3g：`min()` 从这一族**退场**——它确实往窄里收，但下限机（Chrome/78）会整条丢掉它，
// 于是「方向对」不再是充分条件。判据①在问方向之前先按「设备上存不存在」把 min/max/clamp 拦掉（hasFloorFn），
// 这里的白名单只剩 calc。
const SHRINK_FUNCS = new Set(['calc'])
const viewportBound = (v) => {
  const toks = valueTokens(v)
  if (!alternates(toks, ALL_UNITS)) return false
  const vw = toks.filter((t) => t.endsWith('vw'))
  return vw.length > 0 && vw.every((t) => t === '100vw') &&
    !toks.some((t) => t === '+' || t === '*' || t === '/') &&
    toks.every((t) => !FUNCS.has(t) || SHRINK_FUNCS.has(t))
}
// 下限机会整条丢掉的算术函数。**按 token 认，不吃子串**：`calc(100vw - 24px)` 里的 calc 合法，
// 而 `foo-min(x)` 那种语法非法的值本来就落在「野 token ⇒ 红」那一头，不该由这条来认。
const FLOOR_FNS = new Set(['min', 'max', 'clamp'])
const hasFloorFn = (v) => valueTokens(v).some((t) => FLOOR_FNS.has(t))

/// 纯判决。reading = { schema, css: [{name, text}] }
export function judgeShareSheet(reading) {
  const fails = []
  const passes = []
  const bail = (msg) => ({ fails: [...fails, msg], passes })

  if (!reading || reading.schema !== SCHEMA) {
    return { fails: [`判不了：读数格式不是 v${SCHEMA}（schema=${reading && reading.schema}）`], passes }
  }
  if (!Array.isArray(reading.css) || reading.css.length === 0) {
    return bail('判不了：一份 CSS 都没交进来（空读数不算过）')
  }
  const files = []
  for (const f of reading.css) {
    if (!f || typeof f.name !== 'string' || typeof f.text !== 'string') {
      return bail('判不了：css 读数里有条目缺 name 或 text')
    }
    files.push({ name: f.name, blocks: parseBlocks(f.text) })
  }
  const where = files.map((f) => f.name).join('、')
  const find = (cls, desc) =>
    files.flatMap((f) => f.blocks.filter((b) => (desc ? isDesc(cls, b) : isSelf(cls, b))).map((b) => ({ ...b, file: f.name })))

  // ① 弹层本体必须有**设备认得的**收口上界：max-width 系在 100vw 上，且 width/max-width 两条值都不含
  //    下限机会整条丢掉的算术函数。
  //    M3g 为什么改这一条：旧半截要求 width 也 viewport 相对，作者只好写 `min(520px, calc(100vw - 24px))`
  //    去满足它——而 M3f 真机轮量到 `min()` 在下限机（CDY-AN00 = Chrome/78.0.3904.108）上**整条声明不进 CSSOM**
  //    ⇒ 那条门一直在把写法往设备上不存在的东西上推。现在 width 只要有界就行：最终盒宽由 max-width 封顶，
  //    固定 px 在 360 CSS 视口上本来就不溢出（§7 尾巴那条 379px 的根因是**没有上界**，不是上界太宽）。
  const sheet = find('share-sheet', false)
  if (sheet.length === 0) fails.push(`${where} 里没有 .share-sheet 这一块——判不了就是红，不算过`)
  for (const b of sheet) {
    const w = b.decls.get('width')
    const mw = b.decls.get('max-width')
    const bad = []
    if (w === undefined) bad.push('width 未写（弹层没有理想宽）')
    else if (hasFloorFn(w)) bad.push(`width:${w} 里的 min()/max()/clamp() 要 Chrome 79+，下限机（Chrome/78）实测整条声明不进 CSSOM ⇒ 设备上这条 width 不存在`)
    else if (!boundedSize(w)) bad.push(`width:${w} 不是有界值（认不出的单位/函数一律算野）`)
    if (mw === undefined) bad.push('缺 max-width——没有系在 100vw 上的收口上界，内容一宽就自溢出')
    else if (hasFloorFn(mw)) bad.push(`max-width:${mw} 里的 min()/max()/clamp() 要 Chrome 79+，下限机整条丢 ⇒ 上界等于没有`)
    else if (!viewportBound(mw)) bad.push(`max-width:${mw} 没系在 100vw 上`)
    if (bad.length) fails.push(`${b.file} 的 ${b.sel}：${bad.join('；')}`)
    else passes.push(`${b.file} 的 ${b.sel} width=${w} + max-width=${mw}（上界系在 100vw，两条都不含下限机丢得起的算术函数）`)
  }

  // ② 目标列表：有界 + 自己滚 + 钉住可滚那一轴的 overscroll（与窄屏门判据二逐轴口径同一）。
  const targets = find('share-targets', false)
  if (targets.length === 0) fails.push(`${where} 里没有 .share-targets 这一块——判不了就是红，不算过`)
  for (const b of targets) {
    const mh = b.decls.get('max-height')
    const oy = b.decls.get('overflow-y')
    const ob = b.decls.get('overscroll-behavior')
    const bad = []
    // 值也要判，不是只判在场：max-height:none/auto 恰恰是「有界」的反面。
    if (mh === undefined) bad.push('缺 max-height（圈内设备一多，这张 fixed 弹层就往下长出界）')
    else if (!boundedSize(mh)) bad.push(`max-height:${mh} 不是有界值（vh/px/% 才算）`)
    if (oy !== 'auto' && oy !== 'scroll') bad.push(`overflow-y:${oy ?? '未写'} 不是 auto|scroll——有界了却滚等于砍内容`)
    if (ob !== 'none') bad.push(`overscroll-behavior:${ob ?? '未写'} 没钉住 none——滚到边界会带着整页走`)
    if (bad.length) fails.push(`${b.file} 的 ${b.sel}：${bad.join('；')}`)
    else passes.push(`${b.file} 的 ${b.sel} max-height=${mh} overflow-y=${oy} overscroll-behavior=${ob}`)
  }

  // ③ chip 必须**截得下来**：四条在同一条规则里才算。flex 子项默认 min-width:auto，
  //    缺 min-width:0 时 overflow:hidden 根本不生效——分两条规则「各自成立」不等于合起来管用。
  const CHIP = [['min-width', '0'], ['overflow', 'hidden'], ['text-overflow', 'ellipsis'], ['white-space', 'nowrap']]
  const chips = find('share-targets', true)
  if (chips.length === 0) {
    fails.push(`${where} 里没有命中 .share-targets 后代的规则——chip 的截断四条款判不了就是红`)
  } else {
    const scored = chips.map((b) => ({ b, missing: CHIP.filter(([k, v]) => b.decls.get(k) !== v) }))
    const good = scored.find((s) => s.missing.length === 0)
    if (good) {
      passes.push(`${good.b.file} 的 ${good.b.sel} 截断四条款齐（${CHIP.map(([k]) => k).join(' / ')}）`)
    } else {
      const best = scored.sort((x, y) => x.missing.length - y.missing.length)[0]
      fails.push(
        `${best.b.file} 的 ${best.b.sel} 缺 ${best.missing.map(([k, v]) => `${k}:${v}`).join(' / ')}` +
          '——长 displayName 会把这一排撑破',
      )
    }
  }

  // ④ 弹层必须按**整盒**封顶（M3g-T6 真机复量）。判据①钉的是「有一条系在 100vw 上的上界」，
  //    但盒模型默认 content-box：max-width 封的是**内容盒**，可见盒还要再加左右 padding 与左右 border。
  //    真机读数（CDY-AN00，360 CSS 视口，padding:14px 16px 16px + .panel 的 1px 描边）：
  //    computed width 336px = 设计值，可 getBoundingClientRect().width = **370px**、
  //    rect.left = -5、rect.right = 365 ⇒ 左右各被视口切掉 5px（圆角和描边出界）。
  //    两条路：这一条里写 box-sizing:border-box（本判据钉这条），或把 padding/border 那 34px 从 max-width 里减掉
  //    （那条要跨规则做算术，padding 一改判据就跟着漂，所以不选）。
  for (const b of sheet) {
    const bs = b.decls.get('box-sizing')
    if (bs !== 'border-box') {
      fails.push(
        `${b.file} 的 ${b.sel}：box-sizing:${bs ?? '未写（= content-box）'} —— 判据①那条 max-width 封的是内容盒，` +
        '可见盒还要加左右 padding 与左右 border；真机实测 computed width=336px 而 rect.width=370px，' +
        '在 360 视口上左右各被切掉 5px ⇒ 这一条必须写 box-sizing:border-box',
      )
    } else {
      passes.push(`${b.file} 的 ${b.sel} box-sizing=border-box（max-width 封的是可见整盒）`)
    }
  }

  // ⑤ 子项间距那条 margin 要**盖得住子项自己**（M3g-T6 真机复量）。M3g 把 flex gap 换成
  //    `> * + * { margin-top: G }` 之后，同文件后面那条 `.share-summary{margin:0}`（同为 0,1,0）
  //    按书写顺序赢，把这条缝静默归零——真机读数：`.share-summary` 的 margin-top 声明 10px、
  //    computed **0px**，header 与文案之间实测 0px。
  //    口径：容器类写两遍（`.share-sheet.share-sheet > * + *`）把 b 提到 ≥2，单子类的组件规则就盖不动它。
  //    特异度比书写顺序可靠——顺序会被下一次搬动悄悄改掉，而这条门读的是源码、看不见 computed 值。
  const MARGIN_PROPS = ['margin-top', 'margin-right', 'margin-bottom', 'margin-left']
  const spacing = files.flatMap((f) => f.blocks
    .filter((b) => sheetSpacingParts(b.sel).length > 0 && MARGIN_PROPS.some((k) => b.decls.has(k)))
    .map((b) => ({ ...b, file: f.name })))
  if (spacing.length === 0) {
    fails.push(`${where} 里没有点到 .share-sheet 的子项间距规则（\`> * + *\` / \`> *\` / \`> :not(:last-child)\` 三种写法之一）` +
      '——gap 在这一族的设备上本来就是坏的，缝必须由一条盖得住子项的 margin 给出')
  }
  for (const b of spacing) {
    // 只对**真正带子项组合符的那几段**算特异度：列表里另一段（比如同一条规则顺带写的本体选择器）不算这条的武器。
    const spec = specificity(parts(b.sel).filter((p) => SPACING_TAIL.test(p.trim())).join(', '))
    const props = MARGIN_PROPS.filter((k) => b.decls.has(k))
    if (spec[1] < 2) {
      fails.push(
        `${b.file} 的 ${b.sel}：子项间距的特异度 (${spec[0]},${spec[1]},${spec[2]}) 低于 (0,2,0) —— ` +
        '子项规则里任何一条 `.share-summary{margin:0}` 式单子类归零都会在同特异度下按顺序吃掉它' +
        `（真机实测 .share-summary 声明 10px、computed 0px）⇒ 容器类写两遍，${props.join(' / ')} 那条才留得住`,
      )
    } else {
      passes.push(`${b.file} 的 ${b.sel} 子项间距特异度 (${spec[0]},${spec[1]},${spec[2]}) ≥ (0,2,0)（${props.join(' / ')}）`)
    }
  }
  return { fails, passes }
}

const main = async () => {
  const paths = process.argv.slice(2)
  if (paths.length === 0) {
    process.stderr.write('用法：node scripts/m3/share_sheet_checks.mjs <glass.css> [更多 .css …]\n')
    process.exit(2)
  }
  const css = []
  for (const p of paths) {
    const abs = resolve(p)
    css.push({ name: basename(abs), text: await readFile(abs, 'utf8') })
  }
  const { fails, passes } = judgeShareSheet({ schema: SCHEMA, css })
  if (fails.length) {
    for (const f of fails) process.stderr.write(`FAIL ${f}\n`)
    process.exit(1)
  }
  for (const p of passes) process.stdout.write(`${p}\n`)
  process.stdout.write('SHARE SHEET GATE PASS\n')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main()
}
