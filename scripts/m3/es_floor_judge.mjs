#!/usr/bin/env node
// 前端构建下限门（M3e-T1）：只判决，不测量也不改产物。
//
// 为什么存在：调试机是 Chrome/78，`es2022` 产物在它眼里连解析都过不去（CDP 当场量到 `?.` / `??` / `??=` 全
// SyntaxError）⇒ 前端不挂载、整屏白。用户裁定把 vite 的 build.target 降到 es2018，这条门钉住降完之后的下限，
// 免得下次有人在源码里写回新语法、白屏静默回来。
//
// 为什么不是「parser 报错就红」：`@babel/parser` 传 `ecmaVersion: 2018` **照样接受** `?.` / `??` / `??=` /
// class 字段（六个探针样本全 PARSE OK，2026-10-17 实测）——它按插件集解析，版本号不设语法门。用它当判据会**空过**。
// 所以这里解析成 AST 之后按**节点类型**扫：ES2018 之后引入的每一形各自有一条判据。
//
// 两条口径严格分开：
// ① 语法按构建下限（es2018）判红。这条界比 Chrome 78 的真实支持面**更严**（比如公开类字段 78 其实支持），
//    所以红话只说「比下限新」，绝不说「这台设备不支持」——替设备下结论要 CDP 实测。
// ② CSS 写法与运行时 API 的 Chrome 下限**只点名不判红**：静态扫描给的是暴露面，生效与否归设备实测。
import { createRequire } from 'node:module'
import { readdir, readFile } from 'node:fs/promises'
import { dirname, extname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const SCHEMA = 1
export const FLOOR_TARGET = 'es2018'

const HERE = dirname(fileURLToPath(import.meta.url))
const REPO_ROOT = resolve(HERE, '..', '..')
// @babel/parser 住在 ui 包里（构建产物的那份依赖），判据脚本在仓根之外解析裸包名会失败 ⇒ 从包的位置要。
const requireFromUi = createRequire(join(REPO_ROOT, 'crates/app/ui/package.json'))
const { parse } = requireFromUi('@babel/parser')

// 点名用的下限表。CSS 与 API 那两个是**公开口径**（MDN / Chrome Platform），只用来告诉读门的人
// 「这一形在老引擎上要留意」，真正的设备结论来自 CDP 实测，而 supports() 单独不算实测：Chrome 78 那一发
// 量到 `CSS.supports("gap","10px")` = true、声明也在 CSSOM 里，**布局却不认**（实测间距 0）；
// 反过来 `inset` supports 回 false 却**生效**——lightningcss 按 target 把它降级成了四个长写，dist 里根本没有简写。
// 所以设备结论要 CSSOM 在不在 + 几何对不对两头一起读（Element.getAnimations 那一条是 undefined，WAAPI 真缺）。
//
// 每条是「显示名 + 匹配式 + 下限」。匹配式必须是**属性/API 本身**的形状而不是裸子串：按裸子串数
// `inset` 在真实 dist 上量到 ×16，而本仓真正用 `inset` 属性只有 5 处——其余全是 `box-shadow: inset …`
// 的关键字和 `--inset: 84px` 的自定义属性名。点名的数错了，读门的人就照错数字决策。
const CSS_FLOORS = [
  ['inset', '(?<![-\\w])inset\\s*:', 'Chrome 87+'],
  [':has()', ':has\\(', 'Chrome 105+'],
  [':is()', ':is\\(', 'Chrome 88+'],
  [':where()', ':where\\(', 'Chrome 88+'],
  ['aspect-ratio', '(?<![-\\w])aspect-ratio\\s*:', 'Chrome 88+'],
  ['content-visibility', '(?<![-\\w])content-visibility\\s*:', 'Chrome 85+'],
  ['@container', '@container', 'Chrome 105+'],
  ['@layer', '@layer', 'Chrome 99+'],
  ['gap', '(?<![-\\w])gap\\s*:', 'flex 子项间距需 Chrome 84+（grid 57+；row-gap/column-gap 另算）'],
  // CSS 数学函数不在 lightningcss 的降级范围内：target 降了它们照样留在产物里，旧引擎直接丢整条声明。
  // min-width/max-width 这类媒体特性带连字符，靠「紧跟左括号」的形状区分，不吃它们。
  ['min()', '(?<![-\\w])min\\(', 'Chrome 79+'],
  ['max()', '(?<![-\\w])max\\(', 'Chrome 79+'],
  ['clamp()', '(?<![-\\w])clamp\\(', 'Chrome 79+'],
]

const API_FLOORS = [
  ['getAnimations', '\\bgetAnimations\\b', 'Chrome 84+（窄屏门 v3 的定相靠它）'],
  ['structuredClone', '\\bstructuredClone\\b', 'Chrome 98+'],
  ['Object.hasOwn', 'Object\\.hasOwn\\b', 'Chrome 93+'],
  ['.at()', '\\.at\\(', 'Array/String.prototype.at Chrome 92+'],
  ['replaceAll', '\\breplaceAll\\b', 'Chrome 85+'],
  ['AbortSignal.timeout', 'AbortSignal\\.timeout\\b', 'Chrome 103+'],
  ['Intl.Segmenter', 'Intl\\.Segmenter\\b', 'Chrome 87+'],
  ['scheduler.postTask', 'scheduler\\.postTask\\b', 'Chrome 94+'],
  ['requestIdleCallback', '\\brequestIdleCallback\\b', '非 Chromium 全平台可用'],
]

const compile = (rows) => rows.map(([name, source, floor]) => [name, new RegExp(source, 'g'), floor])
const CSS_RE = compile(CSS_FLOORS)
const API_RE = compile(API_FLOORS)

// 跨文件加总：同一形散在几个产物文件里也只点一次名。
const tallyExposure = (files, textOf, table) => {
  const sum = new Map()
  for (const f of files) {
    const text = textOf(f)
    if (typeof text !== 'string') continue
    for (const [name, re, floor] of table) {
      const n = text.match(re)?.length ?? 0
      if (n > 0) sum.set(name, (sum.get(name) ?? 0) + n)
    }
  }
  return table
    .filter(([name]) => sum.has(name))
    .map(([name, , floor]) => `${name} ×${sum.get(name)}（${floor}）`)
    .join('、')
}

// —— 判据一：AST 扫 ES2018 之后的语法节点 ——

// 每个 finding 都是「哪一形、在哪个文件、出现几次」。红话刻意只说「比下限 es2018 新」。
const SYNTAX_HITS = () => new Map()

const ASYNC_FN_TYPES = new Set([
  'FunctionDeclaration', 'FunctionExpression', 'ArrowFunctionExpression',
  'ObjectMethod', 'ClassMethod',
])

const bump = (map, key) => map.set(key, (map.get(key) ?? 0) + 1)

function walk(node, hits, asyncDepth) {
  if (!node || typeof node !== 'object') return
  if (Array.isArray(node)) {
    for (const item of node) walk(item, hits, asyncDepth)
    return
  }
  if (typeof node.type !== 'string') return

  switch (node.type) {
    case 'MemberExpression':
    case 'OptionalMemberExpression':
      if (node.optional === true) bump(hits, '可选链 `?.`（ES2020）')
      break
    case 'CallExpression':
    case 'OptionalCallExpression':
      if (node.optional === true) bump(hits, '可选链 `?.`（ES2020）')
      break
    case 'LogicalExpression':
      if (node.operator === '??') bump(hits, '空值合并 `??`（ES2020）')
      break
    case 'AssignmentExpression':
      if (['??=', '||=', '&&='].includes(node.operator)) bump(hits, `逻辑赋值 \`${node.operator}\`（ES2021）`)
      break
    case 'ClassPrivateProperty':
    case 'ClassPrivateMethod':
    case 'PrivateName':
      if (node.type !== 'PrivateName') bump(hits, '私有字段/方法 `#`（ES2022）')
      break
    case 'ClassProperty':
    case 'PropertyDefinition':
      bump(hits, '类字段（ES2022）')
      break
    case 'StaticBlock':
      bump(hits, '类静态块 `static {}`（ES2022）')
      break
    case 'BigIntLiteral':
      bump(hits, 'BigInt 字面量（ES2020）')
      break
    case 'VariableDeclaration':
      if (node.kind === 'using' || node.kind === 'await using') {
        bump(hits, `${node.kind}（显式资源管理，提案语法，es2018 下限里没有）`)
      }
      break
    case 'ImportExpression':
      bump(hits, '动态 `import()`（ES2020）')
      break
    case 'MetaProperty':
      // 只认 import.meta（ES2020）。new.target 是 ES2015、同一个节点类型，把它判红就是拿假红当白屏元凶。
      if (node.meta?.name === 'import') bump(hits, '`import.meta`（ES2020）')
      break
    case 'RegExpLiteral':
    case 'Literal':
      // 正则的新标志藏在 flags 字符串里，节点类型抓不到：d=ES2022 hasIndices、v=ES2024（u/s 都在下限内）。
      if (typeof node.pattern === 'string' && typeof node.flags === 'string' && /[dv]/.test(node.flags)) {
        bump(hits, `正则标志 \`/${node.flags}/\`（d=ES2022、v=ES2024）`)
      }
      break
    case 'ExportAllDeclaration':
      if (node.exported) bump(hits, '`export * as ns`（ES2020）')
      break
    case 'CatchClause':
      if (node.param === null) bump(hits, '可选 catch 绑定（ES2019）')
      break
    case 'AwaitExpression':
      if (asyncDepth === 0) bump(hits, '顶层 `await`（ES2022）')
      break
    default:
      break
  }

  // 五种能带 async 的函数节点一个都不能少：漏一种，别人家合法的方法内 await 会被读成「顶层 await」。
  // （2026-10-17 实测：只漏 ClassMethod 就在真实 es2018 产物上假红 15 条，全是 @tauri-apps/api 的
  //   `async close()` / `static async getByLabel()`。）
  const deeper = (node.async === true && ASYNC_FN_TYPES.has(node.type)) ? asyncDepth + 1 : asyncDepth

  for (const key of Object.keys(node)) {
    if (key === 'type' || key === 'loc' || key === 'start' || key === 'end') continue
    walk(node[key], hits, deeper)
  }
}

const scanJsFile = (name, code) => {
  const ast = parse(code, { sourceType: 'module', errorRecovery: false, allowAwaitOutsideFunction: true })
  const hits = SYNTAX_HITS()
  walk(ast, hits, 0)
  return hits
}

/// 纯判决。reading = { schema, target, js: [{name, code}], css: [{name, text}] }
export function judgeEsFloor(reading) {
  const fails = []
  const passes = []
  const bail = (msg) => ({ fails: [...fails, msg], passes })

  if (!reading || reading.schema !== SCHEMA) {
    return { fails: [`判不了：读数格式不是 v${SCHEMA}（schema=${reading && reading.schema}）`], passes }
  }
  // 门与构建配置必须说同一句话：读数没交 target、或交的不是钉住的那一个，都不许当绿。
  if (typeof reading.target !== 'string') {
    return bail('判不了：读数没声明构建 target（门不知道自己在判哪一版下限）')
  }
  if (reading.target !== FLOOR_TARGET) {
    return bail(`判不了：读数声明 target=${reading.target}，门钉的是 ${FLOOR_TARGET} ⇒ 判据与构建不一致`)
  }
  if (!Array.isArray(reading.js)) return bail('判不了：js 清单不是数组')
  if (reading.js.length === 0) {
    return bail('判不了：一个 JS 文件都没扫到（空目录/路径错都会走到这儿，不许读成「没有新语法」）')
  }

  const byFile = []
  for (const f of reading.js) {
    if (!f || typeof f.name !== 'string' || !f.name) return bail('判不了：js 条目缺 name')
    if (typeof f.code !== 'string') {
      return bail(`判不了：${f.name} 没交来代码文本（code=${typeof f.code}）——不许把缺字段读成没有新语法`)
    }
    let hits
    try {
      hits = scanJsFile(f.name, f.code)
    } catch (e) {
      fails.push(`${f.name} 解析不过：${String(e.message).split('\n')[0]}`)
      continue
    }
    if (hits.size) byFile.push([f.name, hits])
  }
  if (fails.length) return { fails, passes }

  const total = byFile.reduce((n, [, h]) => n + [...h.values()].reduce((a, b) => a + b, 0), 0)
  if (total > 0) {
    const lines = byFile.map(([name, hits]) =>
      `${name}：${[...hits].map(([k, v]) => `${k} ×${v}`).join('、')}`)
    fails.push(`产物里有比下限 ${FLOOR_TARGET} 新的语法（这台设备可能支持其中一部分，但构建承诺的是 ${FLOOR_TARGET}）：\n  ${lines.join('\n  ')}`)
    return { fails, passes }
  }
  passes.push(`PASS 判据一 语法下限 ${FLOOR_TARGET}：${reading.js.length} 个 JS 文件按 AST 扫完，没有 ES2018 之后的语法节点`)

  // —— 判据二：暴露面只点名 ——
  const apiSeen = tallyExposure(reading.js, (f) => f.code, API_RE)
  const cssSeen = tallyExposure(reading.css ?? [], (c) => c?.text, CSS_RE)
  passes.push(`点名 CSS 暴露面（不判红，生效与否归设备实测）：${cssSeen || '无'}`)
  passes.push(`点名 API 暴露面（不判红，同上）：${apiSeen || '无'}`)
  return { fails, passes }
}

// —— CLI：吃一个 dist 目录，自己读文件（测量半截），判决仍走上面那份纯函数 ——

const walkDir = async (dir, base = dir) => {
  const out = []
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name)
    if (entry.isDirectory()) out.push(...await walkDir(p, base))
    else if (['.js', '.mjs', '.css'].includes(extname(entry.name))) {
      out.push({ path: p, rel: relative(base, p), ext: extname(entry.name) })
    }
  }
  return out
}

const main = async () => {
  const distDir = process.argv[2]
  if (!distDir) {
    process.stderr.write('用法：node scripts/m3/es_floor_judge.mjs <dist 目录>\n')
    process.exit(2)
  }
  const files = await walkDir(resolve(distDir))
  const js = []
  const css = []
  for (const f of files) {
    const text = await readFile(f.path, 'utf8')
    const bucket = f.ext === '.css' ? css : js
    bucket.push(f.ext === '.css' ? { name: f.rel, text } : { name: f.rel, code: text })
  }
  const { fails, passes } = judgeEsFloor({ schema: SCHEMA, target: FLOOR_TARGET, js, css })
  if (fails.length) {
    for (const f of fails) process.stderr.write(`FAIL ${f}\n`)
    process.exit(1)
  }
  for (const p of passes) process.stdout.write(`${p}\n`)
  process.stdout.write('ES FLOOR GATE PASS\n')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main()
}
