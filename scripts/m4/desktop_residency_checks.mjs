// M4g（桌面常驻面）的离线静态判据。spec §8.1 第 3 条把「通知两个平面一处都不能漏」钉成字节判据——
// 这条纪律的由来是 M4e：那次只改了一个平面，另一个平面安静地没有通知，肉眼门很难抓。
//
// 用法：node scripts/m4/desktop_residency_checks.mjs <lib.rs> <platform.rs> <supervisor.rs>
// 全绿才打 stdout（一行一条读数），失败只走 stderr、stdout 保持 0 字节——口径同 manifest_checks.mjs：
// 门里那句「stdout 非空 ⇔ 判据全过」的不变量得留着，否则第二个调用方拿到的就是假绿。
//
// 三档判据各自钉的是哪一件（都只认代码形状，不认注释里的话）：
// ① lib.rs 桌面 builder 链注册了 notification 插件，且 **android 那条链里没有**——
//    两边都注册等于同一个收件发两条通知（Android 走 Kotlin 渠道，桌面走 notify_rust）。
// ② platform.rs 的桌面 `notify_new_message` 不再是空 stub，正文必须来自 `desktop::notify_copy`
//    那张文案表（发射点自己拼文案就是第二张表），且不许出现 `run_mobile_plugin`（桌面没有 Kotlin）。
// ③ supervisor.rs 的 `spawn_pumps`（圈子面）与 `spawn_lan_pump`（LAN 面）**各自**至少一处发射。
//    只数总次数不够：两处都写在同一个泵里，总数照样是 2，而另一个平面就是 M4e 那种漏法。
//
// 离线回归：crates/app/ui/test/desktop-residency-checks.test.js。
//
// 扫描器已知边界（照着 android_io_checks.mjs 的口径写清，不假装普适）：
// 注释里的 `//` 会被当注释、字符串里的 `//` 不会（先跳过串再判注释）；字符字面量不处理，
// 所以源码里出现 `'"'` 这种「单引号里套双引号」会让串的边界判错——三个被扫的文件里没有这种写法。
import fs from 'node:fs';

export const SCHEMA = 1;

const DESKTOP_CFG = '#[cfg(not(target_os = "android"))]';
const ANDROID_CFG = '#[cfg(target_os = "android")]';

// 一次扫描产出两份**等长**文本（长度与换行位置都不动，偏移↔行号映射不漂移）：
// - noComments：注释抹成空格、字符串**原样保留**。找 token、读 #[cfg] 属性看这份。
// - noStrings：注释 + 字符串内容都抹成空格。花括号配平看这份——
//   `tracing::warn!("id={}", n.id)` 的格式串里就有 `{`，让它参与配平会把函数体算短一截。
function scan(src) {
  const nc = src.split('');
  const ns = src.split('');
  const blankBoth = (a, b) => {
    for (let i = a; i < b && i < src.length; i++) if (src[i] !== '\n') nc[i] = ' ';
  };
  const blankStrings = (a, b) => {
    for (let i = a; i < b && i < src.length; i++) if (src[i] !== '\n') ns[i] = ' ';
  };
  let i = 0;
  while (i < src.length) {
    const c = src[i];
    if (c === '/' && src[i + 1] === '/') {
      const nl = src.indexOf('\n', i);
      const end = nl === -1 ? src.length : nl;
      blankBoth(i, end);
      blankStrings(i, end);
      i = end;
      continue;
    }
    if (c === '/' && src[i + 1] === '*') {
      // Rust 的块注释可嵌套，深度为 0 时遇到的 `*/` 才是它的终点
      let depth = 0;
      let j = i;
      while (j < src.length) {
        if (src[j] === '/' && src[j + 1] === '*') {
          depth++;
          j += 2;
          continue;
        }
        if (src[j] === '*' && src[j + 1] === '/') {
          depth--;
          j += 2;
          if (depth === 0) break;
          continue;
        }
        j++;
      }
      blankBoth(i, j);
      blankStrings(i, j);
      i = j;
      continue;
    }
    // 原始串：(b)?r#*"，终点是 `"` + 同数量 `#`。b"…"（无 r）是普通字节串，走下面普通串的分支。
    if ((c === 'r' || c === 'b') && (i === 0 || !/\w/.test(src[i - 1]))) {
      let j = c === 'b' ? i + 1 : i;
      if (src[j] === 'r') {
        let k = j + 1;
        let hashes = 0;
        while (src[k] === '#') {
          hashes++;
          k++;
        }
        if (src[k] === '"') {
          const closer = '"' + '#'.repeat(hashes);
          const end = src.indexOf(closer, k + 1);
          const stop = end === -1 ? src.length : end + closer.length;
          if (hashes > 0 || c === 'r') {
            blankStrings(k + 1, stop);
            i = stop;
            continue;
          }
        }
      }
    }
    if (c === '"') {
      let j = i + 1;
      while (j < src.length) {
        if (src[j] === '\\') {
          blankStrings(j, j + 2);
          j += 2;
          continue;
        }
        if (src[j] === '"') break;
        j++;
      }
      blankStrings(i + 1, Math.min(j, src.length));
      i = j + 1;
      continue;
    }
    i++;
  }
  return { noComments: nc.join(''), noStrings: ns.join('') };
}

// `fn <name>(…)…{ 体 }`：先配平参数表拿到 `)`，再往后找第一个 `{`，然后在 noStrings 上配平花括号。
// 返回体的**内部**区间 [start, end)。返回类型里带花括号的写法（`-> impl Fn() { … }` 这种）本仓库没有；
// 真出现了就是往后多找一个大括号，最坏是函数体算宽一点，不会算窄。
function fnRange(noStrings, name) {
  const re = new RegExp(`\\bfn\\s+${name}\\s*\\(`, 'g');
  const m = re.exec(noStrings);
  if (!m) return null;
  let i = m.index + m[0].length - 1; // 指向 '('
  let depth = 0;
  for (; i < noStrings.length; i++) {
    if (noStrings[i] === '(') depth++;
    else if (noStrings[i] === ')') {
      depth--;
      if (depth === 0) break;
    }
  }
  const open = noStrings.indexOf('{', i + 1);
  if (open === -1) return null; // trait 里的无体声明——本判据扫的三个文件全是自由函数，不该走到这里
  let d = 0;
  for (let j = open; j < noStrings.length; j++) {
    if (noStrings[j] === '{') d++;
    else if (noStrings[j] === '}') {
      d--;
      if (d === 0) return { start: open + 1, end: j };
    }
  }
  return null;
}

// 声明上方紧邻的属性文本（往上吞空行与整行 `#[…]`，遇到别的就停）。
function attrsAbove(src, fnOffset) {
  const lines = src.slice(0, fnOffset).split('\n');
  const out = [];
  for (let i = lines.length - 1; i >= 0; i--) {
    const t = lines[i].trim();
    if (t === '') continue;
    if (t.startsWith('#[')) {
      out.unshift(t);
      continue;
    }
    break;
  }
  return out.join(' ');
}

function countOccurrences(text, needle) {
  let n = 0;
  let at = text.indexOf(needle);
  while (at !== -1) {
    // 前界只挡字母/数字/下划线：`crate::platform::notify_new_message(` 的点正是路径分隔，不能挡
    if (at === 0 || !/\w/.test(text[at - 1])) n++;
    at = text.indexOf(needle, at + 1);
  }
  return n;
}

function lineOf(src, off) {
  let n = 1;
  for (let i = 0; i < off; i++) if (src[i] === '\n') n++;
  return n;
}

// 桌面链 / android 链：各自是 `let builder = tauri::Builder::default()` 前面**最近**的那条 #[cfg] 决定的。
function builderChains(text) {
  const anchor = 'let builder = tauri::Builder::default()';
  const chains = [];
  let at = text.indexOf(anchor);
  while (at !== -1) {
    const back = text.slice(Math.max(0, at - 400), at);
    const d = back.lastIndexOf(DESKTOP_CFG);
    const a = back.lastIndexOf(ANDROID_CFG);
    chains.push({ offset: at, cfg: d > a ? 'desktop' : a > d ? 'android' : 'none' });
    at = text.indexOf(anchor, at + anchor.length);
  }
  // 段的终点是「另一条链的起点」——两条链谁在前都算得对；没有另一条就退化成文本尾。
  // 只回偏移，不回切片：调用方要用**同一区间的两份文本**（noComments 读属性、noStrings 数 token），
  // 在抹过注释的文本里反查原始文本的偏移是假读数（`raw.indexOf` 找不到就静默少一截）。
  const seg = (c, other) =>
    c ? { start: c.offset, end: other && other.offset > c.offset ? other.offset : text.length } : null;
  const desktop = chains.find((x) => x.cfg === 'desktop');
  const android = chains.find((x) => x.cfg === 'android');
  return { desktop: seg(desktop, android), android: seg(android, desktop) };
}

export function judgeDesktopResidency(input) {
  const fails = [];
  const readings = [];
  if (!input || input.schema !== SCHEMA) {
    return { fails: [`判据契约对不上：期望 schema ${SCHEMA}，拿到 ${input && input.schema}`], readings: [] };
  }
  const files = new Map(input.files.map((f) => [f.name, f]));
  const need = (name) => {
    if (!files.has(name)) {
      fails.push(`少了要扫的文件 ${name}——三条判据分别读 lib.rs / platform.rs / supervisor.rs，缺一个就是判据没跑全`);
      return null;
    }
    const text = files.get(name).text;
    return { ...scan(text), raw: text };
  };

  // —— ① lib.rs：桌面链注册 notification 插件，android 链不注册 ——
  const lib = need('lib.rs');
  if (lib) {
    const chains = builderChains(lib.noComments);
    if (!chains.desktop) {
      fails.push('lib.rs 里找不到桌面 builder 链（`#[cfg(not(target_os = "android"))] let builder = …`）——判据无从下手');
    } else {
      const call = '.plugin(tauri_plugin_notification::init())';
      const seg = lib.noStrings.slice(chains.desktop.start, chains.desktop.end);
      const at = seg.indexOf(call);
      if (at === -1) {
        fails.push('桌面 builder 链没注册 notification 插件：桌面通知这条路根本不存在');
      } else {
        readings.push(`lib.rs:${lineOf(lib.raw, chains.desktop.start + at)} 桌面链已注册 notification 插件`);
      }
      if (chains.android) {
        const aSeg = lib.noStrings.slice(chains.android.start, chains.android.end);
        if (aSeg.includes('tauri_plugin_notification')) {
          fails.push('android builder 链里也注册了 notification——同一条收件会发两次通知（Android 已有 Kotlin 渠道）');
        } else {
          readings.push('lib.rs android 链未注册 notification（Android 侧继续走 Kotlin 渠道，一条不多）');
        }
      }
    }
  }

  // —— ② platform.rs：桌面 notify_new_message 是真发射，不是空 stub ——
  const plat = need('platform.rs');
  if (plat) {
    const re = /\bpub\s+fn\s+notify_new_message\s*\(/g;
    const decls = [];
    let m;
    while ((m = re.exec(plat.noStrings))) {
      // 逐个声明取「它自己那一次」的函数体：从声明的 `fn` 往后找第一对配平花括号（在 noStrings 上配平）
      const open = plat.noStrings.indexOf('{', m.index);
      let end = -1;
      if (open !== -1) {
        let d = 0;
        for (let j = open; j < plat.noStrings.length; j++) {
          if (plat.noStrings[j] === '{') d++;
          else if (plat.noStrings[j] === '}') {
            d--;
            if (d === 0) {
              end = j;
              break;
            }
          }
        }
      }
      decls.push({
        offset: m.index,
        attrs: attrsAbove(plat.noComments, m.index),
        body: end === -1 ? '' : plat.noStrings.slice(open + 1, end),
        bodyWithStrings: end === -1 ? '' : plat.noComments.slice(open + 1, end),
      });
    }
    if (decls.length < 2) {
      fails.push(`platform.rs 里 notify_new_message 只有 ${decls.length} 个声明：期望 android 与桌面各一条（cfg 两分支）`);
    }
    const desktop = decls.find((x) => x.attrs.includes(DESKTOP_CFG));
    const android = decls.find((x) => x.attrs.includes(ANDROID_CFG));
    if (!desktop) {
      fails.push('platform.rs 里没有带 `#[cfg(not(target_os = "android"))]` 的 notify_new_message——桌面发射点不存在');
    } else {
      const line = lineOf(plat.raw, desktop.offset);
      if (!desktop.body.trim()) {
        fails.push(`platform.rs:${line} 桌面 notify_new_message 还是空 stub：收件发不出通知`);
      } else {
        const missing = [];
        if (!desktop.body.includes('notify_copy')) missing.push('`desktop::notify_copy`（文案单源）');
        if (!desktop.body.includes('notification()')) missing.push('`notification()`（插件 API）');
        if (!desktop.body.includes('.show()')) missing.push('`.show()`');
        if (desktop.body.includes('run_mobile_plugin')) {
          fails.push(`platform.rs:${line} 桌面实现里出现 run_mobile_plugin——桌面没有 Kotlin，这一发永远不回来`);
        }
        if (missing.length) fails.push(`platform.rs:${line} 桌面 notify_new_message 缺：${missing.join('、')}`);
        else readings.push(`platform.rs:${line} 桌面 notify_new_message 走 notify_copy + notification().show()`);
      }
    }
    if (!android) {
      fails.push('platform.rs 里没有带 `#[cfg(target_os = "android")]` 的 notify_new_message：Android 那条通知路被改没了？');
    } else if (!android.bodyWithStrings.includes('notifyMessage')) {
      fails.push(`platform.rs:${lineOf(plat.raw, android.offset)} Android 实现不再走 notifyMessage 通道——那一侧的通知会静默消失`);
    } else {
      readings.push(`platform.rs:${lineOf(plat.raw, android.offset)} Android 实现仍走 Kotlin notifyMessage（本档不动它）`);
    }
  }

  // —— ③ supervisor.rs：两个平面各自发射 ——
  const sup = need('supervisor.rs');
  if (sup) {
    const planes = [
      ['spawn_pumps', '圈子面'],
      ['spawn_lan_pump', 'LAN 面'],
    ];
    let total = 0;
    for (const [fn, plane] of planes) {
      const range = fnRange(sup.noStrings, fn);
      if (!range) {
        fails.push(`supervisor.rs 里找不到 ${fn}：${plane}的发射点判不了（判据不猜「函数改名了也没关系」）`);
        continue;
      }
      // 数 token 看 noStrings：注释与字符串里的 `notify_new_message(` 都不算发射点
      // （本仓库的注释爱写函数名，只抹注释不抹字符串的话，一句「这里不调 notify_new_message(」就能把判据骗绿）。
      const body = sup.noStrings.slice(range.start, range.end);
      const n = countOccurrences(body, 'notify_new_message(');
      total += n;
      if (n === 0) {
        fails.push(`supervisor.rs ${fn}（${plane}）里没有 notify_new_message 发射——这一平面的收件不会有桌面通知（M4e 漏平面的形状）`);
      } else {
        readings.push(`supervisor.rs ${fn}（${plane}）：${n} 处发射（起于 ${lineOf(sup.raw, range.start)}）`);
      }
    }
    if (total < 2) fails.push(`两个平面的发射点总数 ${total} < 2：spec §8.1 要求圈子面与 LAN 面各一次`);
  }

  return { fails, readings };
}

if (process.argv[1] && process.argv[1].endsWith('desktop_residency_checks.mjs')) {
  const paths = process.argv.slice(2);
  if (paths.length === 0) {
    console.error('用法：node scripts/m4/desktop_residency_checks.mjs <lib.rs> <platform.rs> <supervisor.rs>');
    process.exit(2);
  }
  const r = judgeDesktopResidency({
    schema: SCHEMA,
    files: paths.map((p) => ({ name: p.split('/').pop(), text: fs.readFileSync(p, 'utf8') })),
  });
  if (r.fails.length) {
    for (const f of r.fails) console.error(f);
    process.exit(1);
  }
  console.log(r.readings.join('\n'));
}
