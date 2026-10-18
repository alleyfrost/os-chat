// CSS 写法下限判据（M3g-T1，单源）。
//
// 这份判据回答两句话：
//   A. **产物里的这一形，在调试机（CDY-AN00 = Chrome/78.0.3904.108）上是不是已被量到坏掉。**
//   B. **产物里有没有违反 glass.css 文件头「不做 backdrop-filter」的项目口径。**
// M3f 真机轮的答案在 `docs/superpowers/capture/m3f-es2018-2026-10-17/device-round-readouts.txt` 第 5 节，三族坏了：
//   ① `min()` —— 整条声明不进 CSSOM，`width: min(520px, …)` 直接消失 ⇒ 分享弹层设计 336px、实测 121.995px。
//   ② flex `gap` —— 声明**在** CSSOM 里、`CSS.supports("gap","10px")` 也回 true，**布局却不认** ⇒ 声明 10px、实测子项间距 0。
//   ③ `:has()` —— 整条规则不进 CSSOM ⇒ 抽屉开着时底栏不隐藏、悬停不暂停轨道。
// 所以这三族从 M3e 的「只点名」升级成「判红」。
//
// 红名单只放**真机量过的形状**，其余继续只点名，这条界要守住：
// 静态扫描给不出设备结论需要的两头读数——「CSSOM 里那条声明在不在」+「几何量出来对不对」。
// `inset` 是活的反例：`CSS.supports("inset","0")` 在这台上回 **false**，那条声明却**生效**——
// lightningcss 按 `build.target` 把简写降级成了四边长写，dist 里根本没有 `inset:` 简写（实测 0 次，`.ring` 的 computed top 对得上）。
// 把没证过的写法判红就是替设备下结论；把证过的写法继续只点名就是把已知缺陷留给肉眼门。两头都不能要。
//
// **B 类口径红**与设备下限无关：glass.css 文件头钉死「不做 backdrop-filter」，原因是 webview 本体透明、
// 它身后没有 DOM 可糊，加 backdrop-filter 只会白烧 GPU（硬指标：性能）。这条不问设备、不问浏览器版本——
// 任何 backdrop-filter 写法都判红。M3i 之后的 PC 优化轮把 `.ctx-menu` 这一处漏网补上（2026-10-18）。
//
// gap 一族按容器的 display 分家：grid `gap` 自 Chrome 57 生效（真机 `.filecard` 在用），flex `gap` 要 84+（真机不生效）。
// display 常常写在另一条规则里（窄屏 @media 只补 `row-gap`），所以先把「同一选择器的 display」建索引再判；
// 索引里查不到 display ⇒ **判红**（fail closed）：静态扫描认不出这套版式时该由人看一眼，不该静默读成「没有超下限的写法」。
import { readdir, readFile } from 'node:fs/promises'
import { dirname, extname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const SCHEMA = 1
export const DEVICE_FLOOR = 'Chrome 78'

const HERE = dirname(fileURLToPath(import.meta.url))
const REPO_ROOT = resolve(HERE, '..', '..')

// —— 红名单：真机已证坏的三族 ——
const RED_FN_RE = /(?:^|[^\w-])(min|max|clamp)\s*\(/
const HAS_RE = /:has\s*\(/
const GAP_PROPS = new Set(['gap', 'row-gap', 'column-gap'])
const FLEXISH = /(?:^|\s)inline-flex$|(?:^|\s)flex$/
const GRIDISH = /(?:^|\s)inline-grid$|(?:^|\s)grid$/

// —— B 类口径红：违反 glass.css 文件头「不做 backdrop-filter」项目口径 ——
// 不问设备、不问版本，任何 backdrop-filter 写法都判红（见文件头注释那条）。含 -webkit- 前缀。
// 注意 prop 这里已经是去掉尾冒号的属性名（parseRules 切好的），所以正则不带头部边界也不带冒号。
const BACKDROP_RE = /^(-webkit-)?backdrop-filter$/i

// —— 点名名单：公开口径比设备下限新、但本档没在真机上量过生效性的写法 ——
// 每条带一句**为什么只点名**，读门的人照这句话决定要不要开设备轮，而不是照数字猜。
const NAME_ONLY = [
  ['inset', /(?<![-\w])inset\s*:/g, 'Chrome 87+；真机已证**不坏**——lightningcss 按 target 降级成四边长写'],
  [':is()', /:is\s*\(/g, 'Chrome 88+；本档没在真机上量过，静态扫描给不出 CSSOM+几何两头读数'],
  [':where()', /:where\s*\(/g, 'Chrome 88+；同上'],
  ['aspect-ratio', /(?<![-\w])aspect-ratio\s*:/g, 'Chrome 88+；同上'],
  ['content-visibility', /(?<![-\w])content-visibility\s*:/g, 'Chrome 85+；同上'],
  ['@container', /@container/g, 'Chrome 105+；同上'],
  ['@layer', /@layer/g, 'Chrome 99+；同上'],
]

const stripComments = (css) => css.replace(/\/\*[\s\S]*?\*\//g, '')

// 按分号切声明，但分号在引号内或括号内（url(...) / data: URI）时不算分隔。
const splitParts = (text, sep) => {
  const out = []
  let cur = '', depth = 0, quote = null
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (quote) {
      cur += c
      if (c === quote && text[i - 1] !== '\\') quote = null
      continue
    }
    if (c === '"' || c === "'") { quote = c; cur += c; continue }
    if (c === '(') depth++
    else if (c === ')') depth = Math.max(0, depth - 1)
    if (c === sep && depth === 0) { out.push(cur); cur = ''; continue }
    cur += c
  }
  if (cur.trim()) out.push(cur)
  return out.map((s) => s.trim()).filter(Boolean)
}

const findTopLevel = (text, ch) => {
  let depth = 0, quote = null
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (quote) { if (c === quote && text[i - 1] !== '\\') quote = null; continue }
    if (c === '"' || c === "'") { quote = c; continue }
    if (c === '(') depth++
    else if (c === ')') depth--
    else if (c === '{') depth++
    else if (c === '}') depth--
    else if (c === ch && depth === 0) return i
  }
  return -1
}

const matchBrace = (text, open) => {
  let depth = 0, quote = null
  for (let i = open; i < text.length; i++) {
    const c = text[i]
    if (quote) { if (c === quote && text[i - 1] !== '\\') quote = null; continue }
    if (c === '"' || c === "'") { quote = c; continue }
    if (c === '{') depth++
    else if (c === '}') { depth--; if (depth === 0) return i }
  }
  return text.length - 1
}

const norm = (s) => s.replace(/\s+/g, ' ').trim()

/// 把一份 CSS 文本解析成规则清单：`{ sel, decls: [[prop, value]], inKeyframes }`。
/// 嵌套的 @media/@supports 里的规则会带内层选择器展开出来；@keyframes 里的百分号块标记 inKeyframes
/// （那里的声明值仍然要扫函数族，但「容器的 display」无从谈起，不参与 gap 判定）。
export function parseRules(css) {
  const text = stripComments(css)
  const rules = []

  const scan = (chunk, inKeyframes) => {
    let pos = 0
    while (pos < chunk.length) {
      const open = chunk.indexOf('{', pos)
      if (open < 0) {
        const loose = norm(chunk.slice(pos))
        if (loose && !inKeyframes) {
          for (const d of splitParts(loose, ';')) {
            const c = findTopLevel(d, ':')
            if (c > 0) rules.push({ sel: '', decls: [[d.slice(0, c).trim(), d.slice(c + 1).trim()]], inKeyframes })
          }
        }
        pos = chunk.length
        break
      }
      const close = matchBrace(chunk, open)
      const prelude = norm(chunk.slice(pos, open))
      const body = chunk.slice(open + 1, close)
      if (/^@(media|supports|layer|container|scope)\b/i.test(prelude)) {
        scan(body, inKeyframes)
      } else if (/^@keyframes\b/i.test(prelude)) {
        scan(body, true)
      } else if (/^@/.test(prelude)) {
        scan(body, inKeyframes) // @font-face / @page 等：内层是声明，不是规则
      } else {
        for (const sel of splitParts(prelude, ',')) {
          const decls = []
          for (const d of splitParts(body, ';')) {
            const c = findTopLevel(d, ':')
            if (c > 0) decls.push([d.slice(0, c).trim(), d.slice(c + 1).trim()])
          }
          rules.push({ sel, decls, inKeyframes })
        }
      }
      pos = close + 1
    }
  }

  scan(text, false)
  return rules
}

// 同一个选择器在所有规则里声明过的 display 值（媒体查询里只补 gap 的那种形状靠这一步认出来）。
const displayIndex = (rules) => {
  const idx = new Map()
  for (const r of rules) {
    if (r.inKeyframes || !r.sel) continue
    for (const [prop, value] of r.decls) {
      if (prop.toLowerCase() === 'display') {
        const list = idx.get(norm(r.sel)) ?? []
        list.push(norm(value).toLowerCase())
        idx.set(norm(r.sel), list)
      }
    }
  }
  return idx
}

/// 纯判决。reading = { schema, css: [{name, text}] }
export function judgeCssFloor(reading) {
  const fails = []
  const passes = []
  const bail = (msg) => ({ fails: [...fails, msg], passes })

  if (!reading || reading.schema !== SCHEMA) {
    return bail(`判不了：读数格式不是 v${SCHEMA}（schema=${reading && reading.schema}）`)
  }
  if (!Array.isArray(reading.css)) return bail('判不了：css 清单不是数组')
  if (reading.css.length === 0) {
    return bail('判不了：一个 CSS 文件都没扫到（空目录/路径错都会走到这儿，不许读成「没有超下限的写法」）')
  }
  for (const c of reading.css) {
    if (!c || typeof c.name !== 'string' || !c.name) return bail('判不了：css 条目缺 name')
    if (typeof c.text !== 'string') return bail(`判不了：${c.name} 没交来 CSS 文本（text=${typeof c.text}）`)
  }

  const allRules = reading.css.map((c) => ({ name: c.name, rules: parseRules(c.text) }))
  let reds = 0
  let ruleCount = 0

  for (const { name, rules } of allRules) {
    ruleCount += rules.length
    const disp = displayIndex(rules)

    // 红①：声明值里的 CSS 数学函数。target 降了它们照样留在产物里（lightningcss 不降级函数），旧引擎整条丢。
    for (const r of rules) {
      for (const [prop, value] of r.decls) {
        const m = value.match(RED_FN_RE)
        if (m) {
          reds++
          fails.push(
            `${name} 的 ${r.sel || '@-rule'}：${prop}: ${value} —— ${m[1]}() 要 Chrome 79+，` +
            `${DEVICE_FLOOR} 上实测**整条声明不进 CSSOM**（写成 width:A; max-width:B 这类等价拆分，或用 calc()）`,
          )
        }
      }
    }

    // 红②：选择器里的 :has()。旧引擎把整条规则丢掉，不是「降级生效」。
    for (const r of rules) {
      if (r.inKeyframes) continue
      if (HAS_RE.test(r.sel)) {
        reds++
        fails.push(
          `${name} 的选择器 ${r.sel}：:has() 要 Chrome 105+，${DEVICE_FLOOR} 上实测**整条规则不进 CSSOM**` +
          '（行为类改写：状态本来就在 Vue 手里，绑一个类上去）',
        )
      }
    }

    // 红③：flex 容器上的 gap。grid 家的 gap 在设备上生效，放行。
    for (const r of rules) {
      if (r.inKeyframes) continue
      for (const [prop, value] of r.decls) {
        if (!GAP_PROPS.has(prop.toLowerCase())) continue
        const known = norm(r.sel)
        const values = (disp.get(known) ?? []).flatMap((v) => v.split(/\s+/))
        const flexish = values.some((v) => FLEXISH.test(v))
        const gridish = values.length > 0 && values.every((v) => GRIDISH.test(v))
        if (gridish && !flexish) continue
        reds++
        if (flexish) {
          fails.push(
            `${name} 的 ${known}：${prop}: ${value} —— flex gap 要 Chrome 84+，${DEVICE_FLOOR} 上实测` +
            '**声明在 CSSOM 里、布局不认**（子项间距量到 0）。改成挨着的子项加 margin（`> * + *`），折行的容器再加对称的交叉轴 margin',
          )
        } else {
          fails.push(
            `${name} 的 ${known}：${prop}: ${value} —— 认不出这个容器的 display（同一选择器里没有 display 声明），` +
            `flex gap 在 ${DEVICE_FLOOR} 是坏的 ⇒ 判不了就当红，人工确认它不是 flex 再放行`,
          )
        }
      }
    }

    // 红④（B 类口径红）：backdrop-filter——违反 glass.css 文件头「不做 backdrop-filter」的项目口径。
    // 不问设备版本（Chrome 76+ 支持），这条不卡兼容、只卡项目设计一致性：
    // webview 本体透明，身后没有 DOM 可糊，加它只会白烧 GPU。
    for (const r of rules) {
      for (const [prop, value] of r.decls) {
        if (BACKDROP_RE.test(prop)) {
          reds++
          fails.push(
            `${name} 的 ${r.sel || '@-rule'}：${prop}: ${value} —— 违反 glass.css 文件头口径 1「不做 backdrop-filter」` +
            '（webview 身后没有 DOM 可糊、白烧 GPU）。改成 var(--panel-solid) + box-shadow',
          )
        }
      }
    }

    // 红⑤（B 类口径红）：.dev-node 在 :focus / :focus-visible 上必须显式 outline: none。
    // 长按 = contextmenu + 焦点态同发，浏览器原生 :focus 画出来的默认 outline 是 92px 整列方框，
    // 与圆球形状契约不配（用户实拍：长按终端选中轮廓不规则）。仅 .focused 的 box-shadow 不够——
    // :focus/:focus-visible 两条都要显式覆盖，Chrome 78 WebView 长按走 :focus 不走 :focus-visible。
    // 这条不问设备版本——是项目设计口径：焦点环由 .focused 的 box-shadow 画，不走默认 outline。
    // 但只在**本文件真的含 .dev-node** 时才问：CSS 按 bundle 分片，不含径向场景样式的分片
    // （以及测试 fixture）不该被这条口径误判红。「.dev-node 一定在产物里」由窄屏门在真 DOM 上计数保证，
    // 不在这里替整包下结论。
    const hasDevNode = rules.some(
      (r) => !r.inKeyframes && /(^|[^\w-])\.dev-node(?![\w-])/.test(norm(r.sel)),
    )
    const devNodeFocusSel = /^\.dev-node(?::focus|:focus-visible)?$/
    const devNodeFocusRules = rules.filter(
      (r) => !r.inKeyframes && devNodeFocusSel.test(norm(r.sel)),
    )
    // 至少要有一条 `.dev-node:focus, .dev-node:focus-visible` 规则（合并选择器）
    // 或两条分开的规则，都声明 outline: none。
    const focusCovers = new Set()
    for (const r of devNodeFocusRules) {
      for (const [prop, value] of r.decls) {
        if (prop.toLowerCase() === 'outline' && norm(value).toLowerCase() === 'none') {
          // 选择器合并写法 `:focus, :focus-visible` 经 splitParts 会拆成两条；
          // 也可能合并写在一条规则里（sel 未拆）。按命中覆盖。
          const s = norm(r.sel)
          if (s === '.dev-node' || s === '.dev-node:focus' || s === '.dev-node:focus-visible') {
            focusCovers.add(s)
          }
        }
      }
    }
    // 接受三种覆盖：①三条都有 ②只有 `.dev-node:focus` + `.dev-node:focus-visible`（.dev-node 本体未显式）
    // ③只有 `.dev-node` 本体显式 outline:none（隐式覆盖 :focus 与 :focus-visible）
    const hasAll = focusCovers.size >= 3 ||
      (focusCovers.has('.dev-node:focus') && focusCovers.has('.dev-node:focus-visible')) ||
      focusCovers.has('.dev-node')
    if (hasDevNode && !hasAll) {
      reds++
      fails.push(
        `${name}：.dev-node 在 :focus / :focus-visible 上缺显式 outline: none（当前命中：${[...focusCovers].join(', ') || '无'}）。` +
        '长按 = contextmenu + 焦点态，浏览器默认 outline 画 92px 方框与圆球不配（用户实拍「轮廓不规则」）。' +
        '在 .dev-node 本体 + :focus + :focus-visible 三条都显式 outline: none，焦点环改由 .focused 的 box-shadow 画',
      )
    }
  }

  if (reds > 0) return { fails, passes }

  passes.push(
    `PASS 判据 CSS 写法下限（红名单四族：min()/max()/clamp()、flex gap、:has()、backdrop-filter 项目口径）：` +
    `${reading.css.length} 个 CSS 文件、${ruleCount} 条规则扫完，零命中`,
  )
  const named = []
  for (const [label, re, why] of NAME_ONLY) {
    const n = reading.css.reduce((sum, c) => sum + (c.text.match(re)?.length ?? 0), 0)
    if (n > 0) named.push(`${label} ×${n}（${why}）`)
  }
  passes.push(`点名（不判红，静态扫描给不出 CSSOM+几何两头读数）：${named.join('、') || '无'}${named.length ? ' ⇒ ' + DEVICE_FLOOR + ' 生效与否待设备轮' : ''}`)
  return { fails, passes }
}

// —— CLI：吃一个目录（dist），自己读文件（测量半截），判决仍走上面那份纯函数 ——

const walkDir = async (dir, base = dir) => {
  const out = []
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name)
    if (entry.isDirectory()) out.push(...await walkDir(p, base))
    else if (extname(entry.name) === '.css') out.push({ path: p, rel: relative(base, p) })
  }
  return out
}

const main = async () => {
  const dir = process.argv[2]
  if (!dir) {
    process.stderr.write('用法：node scripts/m3/css_floor_checks.mjs <dist 目录>\n')
    process.exit(2)
  }
  const files = await walkDir(resolve(REPO_ROOT, dir))
  const css = []
  for (const f of files) css.push({ name: f.rel, text: await readFile(f.path, 'utf8') })
  const { fails, passes } = judgeCssFloor({ schema: SCHEMA, css })
  if (fails.length) {
    for (const f of fails) process.stderr.write(`FAIL ${f}\n`)
    process.exit(1)
  }
  for (const p of passes) process.stdout.write(`${p}\n`)
  process.stdout.write('CSS FLOOR GATE PASS\n')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main()
}
