// M4f 的回归护栏：Android 壳里**搬字节的调用**必须排在 IO 队列后面，不许留在主线程。
// 用法：node scripts/m3/android_io_checks.mjs <Kotlin 源文件> [<更多源文件>]
// 全绿才打 stdout（一行一个站点），失败只走 stderr、stdout 保持 0 字节——口径同 manifest_checks.mjs：
// 门里那句「stdout 非空 ⇔ 判据全过」的不变量得留着，否则第二个调用方拿到的就是假绿。
//
// 判红的是这两处形状，因为它们就是 M4f 真机量到的那一种：一发 400 MB 的 `copyTo` 压在 UI 线程上，
// logcat 里 `command: stageForSend` 的 tid 等于 pid，同段 Choreographer「Skipped 49 frames!」。
// 名单只认 `copyTo(` 与 `readText(`：`openInputStream(` 那种取句柄的动作是 binder 一跳，长的是后面那次拷贝。
// 要加新词得先有真机证据，不靠推理扩名单。
//
// 「安全」不等于词法上待在 `IoQueue.shared.run {` 的花括号里——真实代码三处站点都在被队列调用的 helper 里
// （writeViaMediaStore / writeViaAppDir / stage），所以判据按调用图算：
// 一个函数只有当它的**每一处**调用点都在队列里、或都在另一个已算进队列的函数里，才算排进队列；
// 队列外哪怕只有一处调用它，它里面的站点一律判红（宁可假红，不可漏红）。
// 离线回归：crates/app/ui/test/android-io-checks.test.js。
import fs from 'node:fs';

export const SCHEMA = 1;
const BYTE_TOKENS = ['copyTo(', 'readText('];
// 队列那一句的判据：开括号前面紧挨着的就是它。窗口取 64 个字符，够装下这句加上中间的空行与缩进。
const QUEUE_RE = /IoQueue\.shared\.run\s*$/;
const WINDOW = 64;

// 把注释与字符串**等长**地抹成空格：抹掉内容、留下换行，这样偏移↔行号的映射不漂移，
// 而花括号与站点的搜索只看真代码。 Kotlin 的四种形状都在这儿收口：// 、/* */ 、"…"（含转义）、"""…""" 、'c'。
function blank(src) {
  const out = src.split('');
  const blankFrom = (a, b) => {
    for (let i = a; i < b && i < out.length; i++) if (out[i] !== '\n') out[i] = ' ';
  };
  let i = 0;
  while (i < src.length) {
    const two = src.substr(i, 2);
    if (two === '//') {
      const nl = src.indexOf('\n', i);
      const end = nl === -1 ? src.length : nl;
      blankFrom(i, end);
      i = end;
      continue;
    }
    if (two === '/*') {
      const close = src.indexOf('*/', i + 2);
      const end = close === -1 ? src.length : close + 2;
      blankFrom(i, end);
      i = end;
      continue;
    }
    if (src.startsWith('"""', i)) {
      const close = src.indexOf('"""', i + 3);
      const end = close === -1 ? src.length : close + 3;
      blankFrom(i, end);
      i = end;
      continue;
    }
    if (out[i] === '"' || out[i] === "'") {
      const q = out[i];
      let j = i + 1;
      while (j < src.length) {
        if (src[j] === '\\') {
          blankFrom(j, j + 2);
          j += 2;
          continue;
        }
        if (src[j] === q || src[j] === '\n') break; // 换行处截断：Kotlin 的单引号串不跨行，宁可少抹不可多抹
        j++;
      }
      blankFrom(i, Math.min(j + 1, src.length));
      i = j + 1;
      continue;
    }
    i++;
  }
  return out.join('');
}

// 一次走完花括号栈，同时收两样东西：① 每个 `IoQueue.shared.run {` 的**体内区间**，
// ② 每个 `fun` 的**体区间**（签名后面第一个花括号到它的配对闭合）。
function walk(code) {
  const runRanges = [];
  const funRanges = []; // { name, start, end } —— 声明那一行的偏移记在 start 之前，供 innermost 查询
  const stack = []; // 每个花括号：{ run, open }；fun 的括号也进栈，配对靠同一条栈保证
  const pendingFun = []; // 等它的开括号的 fun：{ name, sigEnd }
  for (let i = 0; i < code.length; i++) {
    const c = code[i];
    if (c === '{') {
      const run = QUEUE_RE.test(code.slice(Math.max(0, i - WINDOW), i));
      stack.push({ run, open: i });
      const pf = pendingFun[pendingFun.length - 1];
      if (pf && pf.brace === stack.length) {
        pf.start = i;
        funRanges.push(pf);
      }
      continue;
    }
    if (c === '}') {
      const top = stack.pop();
      if (!top) continue;
      if (top.run) runRanges.push([top.open + 1, i]);
      for (const f of funRanges) if (f.start === top.open && f.end === undefined) f.end = i;
      continue;
    }
    if (c === 'f' && code.startsWith('fun ', i) && (i === 0 || !/[\w.]/.test(code[i - 1]))) {
      const m = /^\s*fun\s+([A-Za-z_]\w*)\s*\(/.exec(code.slice(i));
      if (m) {
        // 跳过参数表：进到第一个花括号之前的那段里，圆括号配平即签名结束
        let j = i + m[0].length - 1; // 指向 '('
        let depth = 0;
        for (; j < code.length; j++) {
          if (code[j] === '(') depth++;
          else if (code[j] === ')') {
            depth--;
            if (depth === 0) break;
          }
        }
        pendingFun.push({ name: m[1], brace: stack.length + 1 });
        // 签名里若嵌了花括号（默认参数里的 lambda），把这条记录按当前栈深挂住即可：
        // 我们的壳工程没有这种写法，真出现了就退化成「等第一个花括号」，最坏是少认一个函数、多判一条红。
        continue;
      }
    }
  }
  return { runRanges, funRanges: funRanges.filter((f) => f.end !== undefined) };
}

const inRanges = (ranges, off) => ranges.some(([a, b]) => off >= a && off < b);

function innermostFun(funRanges, off) {
  let best = null;
  for (const f of funRanges) {
    if (off >= f.start && off < f.end) {
      if (!best || f.end - f.start < best.end - best.start) best = f;
    }
  }
  return best;
}

function lineOf(src, off) {
  let n = 1;
  for (let i = 0; i < off; i++) if (src[i] === '\n') n++;
  return n;
}

export function judgeAndroidIo(input) {
  const fails = [];
  const sites = [];
  if (!input || input.schema !== SCHEMA) {
    return { fails: [`判据契约对不上：期望 schema ${SCHEMA}，拿到 ${input && input.schema}`], sites: [], readings: [] };
  }
  for (const file of input.files) {
    const code = blank(file.text);
    const { runRanges, funRanges } = walk(code);
    // ① 站点：抹过注释与字符串之后按字面找，找到就算一处搬字节的动作。
    //    前界只挡字母/数字/下划线（`mycopyTo(` 那种），**不挡点**——`staged.readText()` 的点就是方法接收者，
    //    挡了点等于把真实代码里那一发长读整个漏掉（M4f-G 第一版踩的坑：只数到 4 处，SharePlugin 的 readText 没了）。
    const fileSites = [];
    for (const token of BYTE_TOKENS) {
      let at = code.indexOf(token);
      while (at !== -1) {
        if (at === 0 || !/\w/.test(code[at - 1])) {
          const covered = inRanges(runRanges, at);
          const fun = innermostFun(funRanges, at);
          fileSites.push({ name: file.name, line: lineOf(file.text, at), token: token.replace('(', ''), offset: at, covered, fun: fun ? fun.name : null });
        }
        at = code.indexOf(token, at + 1);
      }
    }
    // 同一文件内按行号排：站点是按 token 分组收的，不排的话读数顺序跟着名单顺序漂，钉死读数的用例就没法比。
    fileSites.sort((a, b) => a.line - b.line);
    sites.push(...fileSites);
    // ② 调用图：每个函数的每一处调用点（`名字(`，去掉声明自己那一处）落在哪
    const callsites = new Map();
    for (const f of funRanges) {
      const re = new RegExp(`\\b${f.name}\\s*\\(`, 'g');
      const hits = [];
      let m;
      while ((m = re.exec(code))) {
        const off = m.index;
        if (off >= f.start && off < f.end && innermostFun(funRanges, off)?.name === f.name) {
          // 自己调自己：递归，不构成「这一发被排进队列」的证据，也不算反例
          continue;
        }
        if (off < f.start && !inRanges(runRanges, off) && !innermostFun(funRanges, off)) continue; // 声明本身
        hits.push(off);
      }
      callsites.set(f.name, hits);
    }
    // ③ 不动点：全部调用点都在队列里（词法）或都在已进队列的函数里 ⇒ 这个函数算排进了队列
    const queued = new Set();
    const coveredCall = (off) =>
      inRanges(runRanges, off) || (innermostFun(funRanges, off) && queued.has(innermostFun(funRanges, off).name));
    for (let round = 0; round < funRanges.length + 1; round++) {
      let grew = false;
      for (const f of funRanges) {
        if (queued.has(f.name)) continue;
        const hits = callsites.get(f.name) || [];
        if (hits.length > 0 && hits.every(coveredCall)) {
          queued.add(f.name);
          grew = true;
        }
      }
      if (!grew) break;
    }
    for (const s of sites.filter((s) => s.name === file.name)) {
      if (s.covered || (s.fun && queued.has(s.fun))) continue;
      fails.push(
        `${file.name}:${s.line} 这一处 ${s.token} 排在主线程上（所在函数=${s.fun ?? '顶层'}）——` +
          `把它放进 IoQueue.shared.run { }，或让调用它的那一路整体进队列`,
      );
    }
  }
  const readings = sites.map(
    (s) => `${s.name}:${s.line} ${s.token} in ${s.fun ?? '顶层'} ⇒ ${s.covered ? '队列体内' : '经调用图认定已排进队列'}`,
  );
  return { fails, sites, readings };
}

if (process.argv[1] && process.argv[1].endsWith('android_io_checks.mjs')) {
  const paths = process.argv.slice(2);
  if (paths.length === 0) {
    console.error('用法：node scripts/m3/android_io_checks.mjs <Kotlin 源文件> […]');
    process.exit(2);
  }
  const r = judgeAndroidIo({
    schema: SCHEMA,
    files: paths.map((p) => ({ name: p.split('/').pop(), text: fs.readFileSync(p, 'utf8') })),
  });
  if (r.fails.length) {
    for (const f of r.fails) console.error(f);
    process.exit(1);
  }
  console.log(r.readings.join('\n'));
}
