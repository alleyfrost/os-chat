// M4g（桌面常驻面）的离线静态判据。spec §8.1 第 3 条把「通知两个平面一处都不能漏」钉成字节判据——
// 这条纪律的由来是 M4e：那次只改了一个平面，另一个平面安静地没有通知，肉眼门很难抓。
//
// 用法：node scripts/m4/desktop_residency_checks.mjs <lib.rs> <platform.rs> <supervisor.rs> <commands.rs>
// 全绿才打 stdout（一行一条读数），失败只走 stderr、stdout 保持 0 字节——口径同 manifest_checks.mjs：
// 门里那句「stdout 非空 ⇔ 判据全过」的不变量得留着，否则第二个调用方拿到的就是假绿。
//
// 判据各自钉的是哪一件（都只认代码形状，不认注释里的话）：
// ① lib.rs 桌面 builder 链注册了 notification 与 autostart 两条桌面独占插件，且 **android 那条链里没有**——
//    两边都注册等于同一个收件发两条通知（Android 走 Kotlin 渠道，桌面走 notify_rust），
//    而 autostart 那个 crate 在 android 依赖图上根本不存在（Cargo.toml 的 target 段）。
// ② platform.rs 的桌面 `notify_new_message` 不再是空 stub，正文必须来自 `desktop::notify_copy`
//    那张文案表（发射点自己拼文案就是第二张表），且不许出现 `run_mobile_plugin`（桌面没有 Kotlin）。
// ③ supervisor.rs 的 `spawn_pumps`（圈子面）与 `spawn_lan_pump`（LAN 面）**各自**至少一处发射。
//    只数总次数不够：两处都写在同一个泵里，总数照样是 2，而另一个平面就是 M4e 那种漏法。
// ④ platform.rs 的桌面 `autostart_enabled` / `autostart_apply` 必须各自调 `is_enabled(`——
//    登记动作不报错不等于 plist 落盘了，回 `Ok(enabled)` 那是回声（spec §6「读回真值而不是回声」）。
//    `autostart_apply` 的成败还必须走 `desktop::autostart_outcome` 那张表（又是文案单源）。
// ⑤ commands.rs 里 `autostart_state` / `autostart_set` 两条 `#[tauri::command]` 都在，
//    且都出现在 lib.rs 的 `generate_handler!` 名单里——写了命令却没登记，前端调不到、界面永远灰着。
//    命令体内出现字符串字面量即红：人话只许在 desktop.rs 那一张表上。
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

// 一个 `pub fn 名字(…)` 的**每个声明**（cfg 两分支各一条）：偏移、紧邻属性、以及体的两份文本。
// 体区间在 noStrings 上配平（格式串里的 `{}` 不参与），取内容时按同区间切 noComments（保留字符串）。
function decls(file, name) {
  const re = new RegExp(`\\bpub\\s+fn\\s+${name}\\s*\\(`, 'g');
  const out = [];
  let m;
  while ((m = re.exec(file.noStrings))) {
    const open = file.noStrings.indexOf('{', m.index);
    let end = -1;
    if (open !== -1) {
      let d = 0;
      for (let j = open; j < file.noStrings.length; j++) {
        if (file.noStrings[j] === '{') d++;
        else if (file.noStrings[j] === '}') {
          d--;
          if (d === 0) {
            end = j;
            break;
          }
        }
      }
    }
    out.push({
      offset: m.index,
      attrs: attrsAbove(file.noComments, m.index),
      body: end === -1 ? '' : file.noStrings.slice(open + 1, end),
      bodyWithStrings: end === -1 ? '' : file.noComments.slice(open + 1, end),
    });
  }
  return out;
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
      fails.push(`少了要扫的文件 ${name}——判据分别读 lib.rs / platform.rs / supervisor.rs / commands.rs，缺一个就是判据没跑全`);
      return null;
    }
    const text = files.get(name).text;
    return { ...scan(text), raw: text };
  };

  // —— ① lib.rs：桌面独占插件只挂桌面链 ——
  const DESKTOP_ONLY_PLUGINS = [
    ['notification', '桌面通知这条路根本不存在', 'Android 侧继续走 Kotlin 渠道，一条不多', '同一条收件会发两次通知（Android 已有 Kotlin 渠道）'],
    ['autostart', '开机自启登记无从发起（autolaunch() 要的是插件 state）', '那个 crate 不在 android 依赖图上，这条链不编它', '那个 crate 不在 android 依赖图上，挂上去也不会生效'],
  ];
  const lib = need('lib.rs');
  if (lib) {
    const chains = builderChains(lib.noComments);
    if (!chains.desktop) {
      fails.push('lib.rs 里找不到桌面 builder 链（`#[cfg(not(target_os = "android"))] let builder = …`）——判据无从下手');
    } else {
      for (const [label, missingWhy, androidWhy, bothWhy] of DESKTOP_ONLY_PLUGINS) {
        const call = `.plugin(tauri_plugin_${label}::init(`;
        const seg = lib.noStrings.slice(chains.desktop.start, chains.desktop.end);
        const at = seg.indexOf(call);
        if (at === -1) {
          fails.push(`桌面 builder 链没注册 ${label} 插件：${missingWhy}`);
        } else {
          readings.push(`lib.rs:${lineOf(lib.raw, chains.desktop.start + at)} 桌面链已注册 ${label} 插件`);
        }
        if (chains.android) {
          const aSeg = lib.noStrings.slice(chains.android.start, chains.android.end);
          if (aSeg.includes(`tauri_plugin_${label}`)) {
            fails.push(`android builder 链里也注册了 ${label}——${bothWhy}`);
          } else {
            readings.push(`lib.rs android 链未注册 ${label}（${androidWhy}）`);
          }
        }
      }
      const listed = [];
      for (const name of ['autostart_state', 'autostart_set']) {
        if (!lib.noStrings.includes(`app::commands::${name}`)) {
          fails.push(`lib.rs 的 generate_handler! 名单里没有 app::commands::${name}——命令写了但前端调不到`);
        } else {
          listed.push(name);
        }
      }
      if (listed.length === 2) {
        readings.push(`lib.rs generate_handler! 名单含 autostart_state + autostart_set（前端两条都调得到）`);
      }
    }
  }

  // —— ② platform.rs：桌面 notify_new_message 是真发射，不是空 stub ——
  const plat = need('platform.rs');
  if (plat) {
    const declsOf = decls(plat, 'notify_new_message');
    if (declsOf.length < 2) {
      fails.push(`platform.rs 里 notify_new_message 只有 ${declsOf.length} 个声明：期望 android 与桌面各一条（cfg 两分支）`);
    }
    const desktop = declsOf.find((x) => x.attrs.includes(DESKTOP_CFG));
    const android = declsOf.find((x) => x.attrs.includes(ANDROID_CFG));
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

  // —— ⑤ platform.rs：自启的桌面实现必须「登记后读回真值」，不是回声 ——
  // enable() 不报错 ≠ plist 落盘（权限、磁盘、用户自己删了那个 plist 都会让它「命令成功、系统没变」）。
  // 所以 `is_enabled(` 与那张成败文案表 `autostart_outcome` 都得在实现里出现，缺一个就是假绿。
  const AUTOSTART_IMPLS = [
    ['autostart_enabled', ['autolaunch(', 'is_enabled('], '读回 is_enabled'],
    ['autostart_apply', ['autolaunch(', 'is_enabled(', 'autostart_outcome'], '登记后读回真值，成败走 desktop::autostart_outcome 那张表'],
  ];
  if (plat) {
    for (const [name, tokens, reading] of AUTOSTART_IMPLS) {
      const found = decls(plat, name);
      if (found.length < 2) {
        fails.push(`platform.rs 里 ${name} 只有 ${found.length} 个声明：期望 android 与桌面各一条（invoke_handler 那份名单两条平台链共用）`);
      }
      const d = found.find((x) => x.attrs.includes(DESKTOP_CFG));
      const a = found.find((x) => x.attrs.includes(ANDROID_CFG));
      if (a && a.body.includes('autolaunch(')) {
        fails.push(`platform.rs:${lineOf(plat.raw, a.offset)} 的 Android ${name} 里出现 autolaunch——那个 crate 不在 android 依赖图上`);
      }
      if (!d) {
        fails.push(`platform.rs 里没有带 \`#[cfg(not(target_os = "android"))]\` 的 ${name}：桌面自启这条路不存在`);
      } else if (!d.body.trim()) {
        fails.push(`platform.rs:${lineOf(plat.raw, d.offset)} 桌面 ${name} 是空 stub：这一条命令永远回不了真值`);
      } else {
        const missing = tokens.filter((t) => !d.body.includes(t));
        if (missing.length) {
          fails.push(`platform.rs:${lineOf(plat.raw, d.offset)} 桌面 ${name} 缺：${missing.join('、')}——登记不读回就是回声`);
        } else {
          readings.push(`platform.rs:${lineOf(plat.raw, d.offset)} 桌面 ${name} ${reading}`);
        }
      }
    }
  }

  // —— ⑥ commands.rs：两条自启命令得真是命令、且不在命令里现拼文案 ——
  const cmd = need('commands.rs');
  if (cmd) {
    const lines = [];
    for (const name of ['autostart_state', 'autostart_set']) {
      const d = decls(cmd, name)[0];
      if (!d) {
        fails.push(`commands.rs 里没有 pub fn ${name}：这一条命令不存在`);
        continue;
      }
      const line = lineOf(cmd.raw, d.offset);
      if (!d.attrs.includes('#[tauri::command]')) {
        fails.push(`commands.rs:${line} 的 ${name} 上面没有 #[tauri::command]——它不是一个 IPC 命令，前端调不到`);
        continue;
      }
      if (d.bodyWithStrings.includes('"')) {
        fails.push(`commands.rs:${line} 的 ${name} 实现里出现了字符串字面量：自启的人话必须单源在 desktop.rs 那张表（文案单源）`);
        continue;
      }
      lines.push(line);
    }
    if (lines.length === 2) {
      readings.push(`commands.rs:${lines.join('/')} autostart_state + autostart_set 是登记的命令，文案取自判据层`);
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
    console.error('用法：node scripts/m4/desktop_residency_checks.mjs <lib.rs> <platform.rs> <supervisor.rs> <commands.rs>');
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
