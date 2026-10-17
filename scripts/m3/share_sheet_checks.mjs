#!/usr/bin/env node
// 分享弹层的 CSS 声明判据（M3e-T5）：只判决，不测量、不改 CSS。
// 读的是**源码** glass.css（作者的声明），不是 dist——dist 里这几条会被 lightningcss 重写，
// 判据跟着重写后的形状走，就会随构建器版本漂。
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
const parseDecls = (body) => {
  const m = new Map()
  for (const raw of body.split(';')) {
    const d = raw.trim()
    if (!d) continue
    const k = d.indexOf(':')
    if (k <= 0) continue // 没冒号（或空属性名）不是声明：丢掉，不猜它是什么
    m.set(d.slice(0, k).trim().toLowerCase(), d.slice(k + 1).trim().toLowerCase())
  }
  return m
}

// 选择器命中按**选择器列表里的整条**判，不吃裸子串：子串会把 `.share-sheet` 判到 `.share-sheet-inner`
// 那种别的东西上，`.share-sheet header` 会被读成弹层本体（那条 379px 的读数就来自把它当本体）。
const parts = (sel) => sel.split(',').map((p) => p.trim()).filter(Boolean)
const isSelf = (cls, b) => parts(b.sel).some((p) => p === '.' + cls)
const isDesc = (cls, b) =>
  parts(b.sel).some((p) => p !== '.' + cls && new RegExp('^\\.' + cls + '(?=[\\s>+~])').test(p))
// 值判据一律**整值锚定**，不吃子串。上一版是 /100vw/ 和 /\d(\.\d+)?(vh|px|%)/ 这种子串正则，
// 实测被四种值骗绿：foo-100vw-bar、calc(1100vw/10)（那是 110vw，比视口还宽的上界=没有上界）、
// -20px（负长度）、1e3px（CSS 长度没有科学计数法）。子串正则的失效方式是**静默放行**，
// 而这条判据守的正是「上界真的存在」，所以宁可严：认不出的 token 一律算野 ⇒ 红。
const stripImportant = (v) => String(v ?? '').replace(/\s*!\s*important\s*$/, '').trim()
// 分隔符里**不放** `-` 和 `+`：它们既出现在标识符和负号里，也出现在 calc 的运算符位上，
// 拆进去就退回子串匹配那个坑——foo-100vw-bar 必须整体是一个野 token 才判得出红。
const valueTokens = (v) => stripImportant(v).replace(/[(),]/g, ' ').split(/[\s*/]+/).filter(Boolean)
const NUM = '0|[1-9]\\d*(?:\\.\\d+)?'
// NUM 必须整段包进非捕获组再拼：`^` + `0|1…` 直拼出来的正则是 `^0` 或 `…$` 两半，
// 前半把后半的起始锚吃掉了——于是 `-20px`、`1e3px` 这类带前缀的值照样匹配（这条是踩过的现场，
// 靠上面那两条红测试抓出来的）。
const isNum = (t) => new RegExp('^(?:' + NUM + ')$').test(t)
const isLength = (t, units) => new RegExp('^(?:' + NUM + ')(?:' + units.join('|') + ')$').test(t)
// 允许的 token 只有四类：这几个算术函数名、独立运算符、纯数字（乘除的系数）、白名单单位的长度。
// var()/env()/CSS 关键字（auto|none|min-content…）都落进「野 token」——它们要么无上界，要么判不了。
const FUNCS = new Set(['calc', 'min', 'max', 'clamp'])
const ALL_UNITS = ['px', '%', 'em', 'rem', 'vh', 'vw', 'vmin', 'vmax', 'ch', 'pt', 'cm', 'mm', 'in']
const cleanExpr = (v, units) => {
  const toks = valueTokens(v)
  let lengths = 0
  for (const t of toks) {
    if (FUNCS.has(t) || t === '+' || t === '-' || isNum(t)) continue
    if (!isLength(t, units)) return false
    lengths++
  }
  return lengths > 0
}
const boundedSize = (v) => cleanExpr(v, ['vh', 'px', '%'])
// viewport 相对上界：整值合法 **且** 里面确有一条 `100vw` 那一档的长度（110vw / 50vw 都不算钉住视口）。
const viewportBound = (v) => cleanExpr(v, ALL_UNITS) && valueTokens(v).includes('100vw')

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

  // ① 弹层本体的宽度必须系在 viewport 上，且同块得有 max-width 那条保险。
  //    width 里的 min() 是 Chrome 79+；下限机（CDY-AN00 = Chrome/78）会整条丢掉它，
  //    那时只剩 max-width:calc(100vw …) 撑得住——§7 尾巴第 6 条那条 379px 就是这么来的。
  const sheet = find('share-sheet', false)
  if (sheet.length === 0) fails.push(`${where} 里没有 .share-sheet 这一块——判不了就是红，不算过`)
  for (const b of sheet) {
    const w = b.decls.get('width')
    const mw = b.decls.get('max-width')
    const bad = []
    if (w === undefined) bad.push('width 未写')
    else if (!viewportBound(w)) bad.push(`width:${w} 不是 viewport 相对上界（写死 px 会自溢出）`)
    if (mw === undefined) bad.push('缺 max-width:calc(100vw …)——min() 要 Chrome 79+，下限机丢掉 width 时这条是唯一的保险')
    else if (!viewportBound(mw)) bad.push(`max-width:${mw} 没系在 100vw 上`)
    if (bad.length) fails.push(`${b.file} 的 ${b.sel}：${bad.join('；')}`)
    else passes.push(`${b.file} 的 ${b.sel} width=${w} max-width=${mw}（两条都系在 100vw 上）`)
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
