// M4f 的回归护栏（离线静态判据）：**收 `path: String` 的 IPC 命令必须过 content:// 那道门**。
// 用法：node scripts/m3/content_uri_checks.mjs <Rust 源文件> [<更多源文件>]
// 全绿才打 stdout（一行一个站点），失败只走 stderr、stdout 保持 0 字节——口径同 android_io_checks.mjs：
// 门里那句「stdout 非空 ⇔ 判据全过」的不变量得留着，否则第二个调用方拿到的就是假绿。
//
// 判红的是这一种形状：命令的参数表里有 `path: String`，体内却少了 `is_content_uri(` 或 `stage_content_uri(`。
// M4e 把圈子面（`send_file`）修好了，**局域网面（`lan_send_file`）漏了**——同一个缺陷在两个平面上各活了一次，
// 而补它的那一发在离线环境里根本测不到（要一条真 URI + 一条 Kotlin 通道 + 一个同 L2 的对端）。
// 测不到的机制就用判据钉住：新加的收路径命令少这道门就判红，不靠人记得「另一个平面也要改」。
//
// 两条口径写死：
// ① 两半都要在——只查 `is_content_uri(` 不行：判了形状却不暂存，等于把 `content://` 原样递给 `File::open`。
// ② 名单只认参数表里出现 `path: String` 的函数（那是「路径由系统面板给」的形状）。
//    `retry` 那种收 row id 的不算：它重发的是已经落过盘的那一发，再暂存一次反而是错的。
//    参数改了名（`src_path: String`）判据就看不见——扩名单得先有实例，与 android_io_checks 的 token 名单同一个口径。
// 离线回归：crates/app/ui/test/content-uri-checks.test.js。
import fs from 'node:fs';

export const SCHEMA = 1;
const GATE = ['is_content_uri(', 'stage_content_uri('];
// 前界只认「参数的开头或分隔符」：`file_path: String` 里的 path 前面是下划线，不算这条形状。
const PATH_PARAM_RE = /(?:^|[,(\s])path\s*:\s*String(?![\w])/;

// 把注释与字符串**等长**地抹成空格（保留换行，偏移↔行号不漂移），花括号与 token 的搜索只看真代码。
// Rust 的这几类都在这儿收口：// 、/* */（可嵌套）、"…"（含转义）、r"…" 与 r#"…"# 、'c'。
// 单引号只认成真字符字面量（'a' / '\n' / '\''），认不出来就当生命周期原样留着——
// `State<'_, AppState>` 里那个 `'_` 要是被当字符串起点抹掉，泛型里的逗号就没了。
function blank(src) {
  const out = src.split('');
  const blankFrom = (a, b) => {
    for (let i = a; i < b && i < out.length; i++) if (out[i] !== '\n') out[i] = ' ';
  };
  let i = 0;
  while (i < src.length) {
    const two = src.slice(i, i + 2);
    if (two === '//') {
      const nl = src.indexOf('\n', i);
      const end = nl === -1 ? src.length : nl;
      blankFrom(i, end);
      i = end;
      continue;
    }
    if (two === '/*') {
      // Rust 的块注释可嵌套：按层数找配对，够不着就把尾部整段抹掉（宁可多抹，不可少抹）。
      let depth = 0;
      let j = i;
      for (; j < src.length; j++) {
        if (src.startsWith('/*', j)) {
          depth++;
          j++;
        } else if (src.startsWith('*/', j)) {
          depth--;
          j++;
          if (depth === 0) break;
        }
      }
      blankFrom(i, Math.min(j + 2, src.length));
      i = j + 2;
      continue;
    }
    // r"…" / r#"…"# / br"…"：只有真配上开引号才算原始串，单看一个 r 会把整份代码当串抹掉。
    const raw = /^(?:b?)r(#*)"/.exec(src.slice(i));
    if (raw) {
      const close = raw[1] ? '"' + raw[1] : '"';
      const at = src.indexOf(close, i + raw[0].length);
      const end = at === -1 ? src.length : at + close.length;
      blankFrom(i, end);
      i = end;
      continue;
    }
    if (src[i] === '"') {
      let j = i + 1;
      while (j < src.length) {
        if (src[j] === '\\') {
          blankFrom(j, j + 2);
          j += 2;
          continue;
        }
        if (src[j] === '"') break;
        if (src[j] === '\n') break; // 未闭合就截断：正常 Rust 串不跨行（跨行的是 r"…"），宁可少抹
        j++;
      }
      blankFrom(i, Math.min(j + 1, src.length));
      i = j + 1;
      continue;
    }
    const ch = /^'(?:\\.|[^'\\])'/.exec(src.slice(i));
    if (ch) {
      blankFrom(i, i + ch[0].length);
      i += ch[0].length;
      continue;
    }
    i++;
  }
  return out.join('');
}

// 从 index 处的 '(' 配平到 ')'，回右括号下标；找不到回 -1。
function matchParen(code, open) {
  let depth = 0;
  for (let i = open; i < code.length; i++) {
    if (code[i] === '(') depth++;
    else if (code[i] === ')') {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

// 从 index 处的 '{' 配平到 '}'，回右括号下标；找不到回 -1。
function matchBrace(code, open) {
  let depth = 0;
  for (let i = open; i < code.length; i++) {
    if (code[i] === '{') depth++;
    else if (code[i] === '}') {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

// 收所有**有函数体**的 fn：{ name, declOff（fn 关键字）, bodyStart, bodyEnd }。
// 只有签名没有体的（trait 里的 fn 声明、函数指针类型）不收——判据说的是「这条命令做没做」，声明本身不算做过。
function functions(code) {
  const fns = [];
  const re = /(^|[^\w.])fn\s+([A-Za-z_]\w*)\s*\(/g;
  let m;
  while ((m = re.exec(code))) {
    const name = m[2];
    const declOff = m.index + m[1].length;
    const open = m.index + m[0].length - 1;
    const close = matchParen(code, open);
    if (close === -1) continue;
    const params = code.slice(open + 1, close);
    // 参数表之后到函数体之间只允许出现返回类型与 where 子句：先撞上 ';' 就是纯声明，撞上 '[' 是属性，都跳过。
    const next = code.slice(close + 1).search(/[{;[]/);
    if (next === -1) continue;
    const at = close + 1 + next;
    if (code[at] !== '{') {
      re.lastIndex = at;
      continue;
    }
    const end = matchBrace(code, at);
    if (end === -1) continue;
    fns.push({ name, declOff, params, body: code.slice(at + 1, end) });
    re.lastIndex = at + 1; // 体首的 '{' 已消费，从它后面接着找（体里的嵌套 fn 由下一轮收）
  }
  return fns;
}

function lineOf(src, off) {
  let n = 1;
  for (let i = 0; i < off; i++) if (src[i] === '\n') n++;
  return n;
}

export function judgeContentUri(input) {
  const fails = [];
  const sites = [];
  const readings = [];
  if (!input || input.schema !== SCHEMA) {
    return { fails: [`判据契约对不上：期望 schema ${SCHEMA}，拿到 ${input && input.schema}`], sites: [], readings: [] };
  }
  for (const file of input.files) {
    const code = blank(file.text);
    for (const f of functions(code)) {
      if (!PATH_PARAM_RE.test(f.params)) continue;
      sites.push({ name: file.name, line: lineOf(file.text, f.declOff), fn: f.name });
      const missing = GATE.filter((t) => !f.body.includes(t));
      if (missing.length === 0) {
        readings.push(`${file.name}:${lineOf(file.text, f.declOff)} ${f.name} 收 path: String ⇒ 门两半都在（${GATE.join(' + ')}）`);
        continue;
      }
      fails.push(
        `${file.name}:${lineOf(file.text, f.declOff)} ${f.name} 收 path: String，体内却缺 ${missing.join(' 与 ')}——` +
          `Android 的选择器交回的是 content:// 串，这条命令要把 ${GATE.join(' 与 ')} 两半都写上：先判形状、再落暂存，` +
          `否则它会在 File::open 上失败并报出一句假话`,
      );
    }
  }
  // 站点与读数按「文件 + 行号」定序：不排的话顺序跟着 fn 声明的扫描顺序漂，钉死读数的用例没法比。
  const byPos = (a, b) => (a.name === b.name ? a.line - b.line : a.name < b.name ? -1 : 1);
  sites.sort(byPos);
  readings.sort(byPos);
  return { fails, sites, readings };
}

if (process.argv[1] && process.argv[1].endsWith('content_uri_checks.mjs')) {
  const paths = process.argv.slice(2);
  if (paths.length === 0) {
    console.error('用法：node scripts/m3/content_uri_checks.mjs <Rust 源文件> […]');
    process.exit(2);
  }
  const r = judgeContentUri({
    schema: SCHEMA,
    files: paths.map((p) => ({ name: p.split('/').pop(), text: fs.readFileSync(p, 'utf8') })),
  });
  if (r.fails.length) {
    for (const f of r.fails) console.error(f);
    process.exit(1);
  }
  console.log(r.readings.join('\n'));
}
