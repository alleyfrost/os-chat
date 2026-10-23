// M4g（桌面常驻面）+ M4h（macOS 分享接入面）的离线静态判据。spec §8.1 第 3 条把「通知两个平面一处都不能漏」钉成字节判据——
// 这条纪律的由来是 M4e：那次只改了一个平面，另一个平面安静地没有通知，肉眼门很难抓。
//
// 用法：node scripts/m4/desktop_residency_checks.mjs <lib.rs> <platform.rs> <supervisor.rs> <commands.rs> <desktop.rs> <Cargo.toml> <tauri.conf.json> <default.json> <Info.plist> <ipc.js>
// 全绿才打 stdout（一行一条读数），失败只走 stderr、stdout 保持 0 字节——口径同 manifest_checks.mjs：
// 门里那句「stdout 非空 ⇔ 判据全过」的不变量得留着，否则第二个调用方拿到的就是假绿。
//
// 判据各自钉的是哪一件（都只认代码形状，不认注释里的话）：
// ① lib.rs 桌面 builder 链注册了 single-instance / notification / autostart 三条桌面独占插件，
//    且 **android 那条链里没有**——通知两边都注册等于同一条收件发两次（Android 走 Kotlin 渠道，桌面走
//    notify_rust），而 single-instance 与 autostart 那两个 crate 在 android 依赖图上根本不存在（Cargo.toml 的 target 段）。
// ② platform.rs 的 **macOS** `notify_new_message` 不再是空 stub：正文必须来自 `desktop::notify_copy`
//    那张文案表（发射点自己拼文案就是第二张表），投递必须走 `show_async`，且这一发里不许出现插件的
//    `notification(`（M4i §37.5：插件在 desktop.rs:437 自己 spawn，投递于是阻塞跑在 worker 线程上，
//    被 `block_on_current` 那枚「主线程此刻在不在泵」的跨线程瞬时读判掉，16 发里 12 发死在这）。
//    另外三条 cfg 腿都要在场（android / macOS / 其余桌面少一条就是某平台没有发射面），
//    且任何桌面腿里都不许出现 `run_mobile_plugin`（桌面没有 Kotlin）。
// ③ supervisor.rs 的 `spawn_pumps`（圈子面）与 `spawn_lan_pump`（LAN 面）**各自**至少一处发射。
//    只数总次数不够：两处都写在同一个泵里，总数照样是 2，而另一个平面就是 M4e 那种漏法。
// ④ platform.rs 的桌面 `autostart_enabled` / `autostart_apply` 必须各自调 `is_enabled(`——
//    登记动作不报错不等于 plist 落盘了，回 `Ok(enabled)` 那是回声（spec §6「读回真值而不是回声」）。
//    `autostart_apply` 的成败还必须走 `desktop::autostart_outcome` 那张表（又是文案单源）。
// ⑤ commands.rs 里 `autostart_state` / `autostart_set` 两条 `#[tauri::command]` 都在，
//    且都出现在 lib.rs 的 `generate_handler!` 名单里——写了命令却没登记，前端调不到、界面永远灰着。
//    命令体内出现字符串字面量即红：人话只许在 desktop.rs 那一张表上。
// ⑥ lib.rs 桌面链的第四件事（托盘）：`fn build_tray` 必须在桌面 cfg 下、体内必须有 `TrayIconBuilder`
//    与本托盘的 `TRAY_ID`（右键菜单与左键的分发只认这个 id），且它的**调用点**也在桌面 cfg 下——
//    调用点裸写在那里就是让 android 链去编一套不在它依赖图上的 API。
// ⑦ Cargo.toml 的三个独占 crate 必须在 `[target.'cfg(not(any(target_os = "android", target_os = "ios")))'.dependencies]`
//    段里；出现在 `[dependencies]` 段就是让 Android 也编它，红在编译期（spec §8.1 第一条）。
// ⑧ tauri.conf.json 的 bundle 五项（spec §8.1 第二条点名判红的五条）+ 签名那一段（M4i §26.9）：
//    active=true、targets 含 app、category 非空、shortDescription 非空、icon 含 icons/icon.icns，
//    外加 bundle.macOS.signingIdentity 非空——空着 bundler 一步 codesign 都不跑，产物停在 linker
//    那枚 `<crate>-<hash>` adhoc 戳上，而 usernotificationsd 按签名标识符认通知归属。
// ⑨ capabilities/default.json 的 permissions 与 M2 定版**逐字相同**：多一条是放宽权限面
//    （spec §8.1 第四条防的「顺手加个 plugin:default」），少一条是把那三条既有能力删了。
//
// —— 以下是 M4h（分享接入面）的九条，spec §5.2 + §3.1 的拒绝面 ——
// ⑩ lib.rs 的 `RunEvent::Opened` 分支：**每一处**都要在 `#[cfg(target_os = "macos")]` 下
//    （这个变体在 Linux/Windows 上不存在，裸写就是那两个平台编不过），且紧邻的几行里要同时把
//    urls 交给 `desktop::intake_from_urls` 并交给 `platform::deliver_intake`——分支在而没接线，
//    深链进来了没人交付，症状与整块缺席一样（分享静默不上屏），所以两处都得判。
//    spec §3.2 原话是「Opened 分支体内同时有写槽与发事件两发调用」；本仓的分层纪律把判据放在
//    判据层（desktop.rs）、动作放在接线层，那一发被拆成 ⑩（分支→交付门）+ ⑪（交付门→两发动作）。
// ⑪ platform.rs 的桌面 `deliver_intake` 体内**两发动作都在**：`stash_desktop_share(`（冷启动靠槽，
//    那一刻前端还没有订阅者）与 `emit_event(` + `EV_SHARE`（热启动靠事件，槽是给下一次取用的）。
//    少一发就是少一个平面——与 M4e 同一种漏法。写槽与发事件的**先后**判不了（要读两条语句的顺序），
//    spec §3.2 把顺序钉在注释里；这一条只保证两发都存在。
// ⑫ platform.rs 的桌面 `take_pending_share` 必须真读那个槽（体内要有 `take_desktop_share(`）：
//    这一发原来是个恒回 `None` 的 stub，stub 留着的话槽写了没人取，冷启动那发永远上不了屏。
// ⑬ desktop.rs 的 `tray_menu_items()` 表里必须正好三项（打开 / 发送剪贴板文本 / 退出）。
//    数的是体内引用的 `TRAY_*_ID`，不是数组字面量的逗号：菜单文案与 id 都从这一张表出，项数就是接入面本身。
// ⑭ Info.plist 的 `CFBundleURLSchemes` 里要有 `desktop::INTAKE_SCHEME` 那个 scheme，**按字节比**
//    （不是「含 oschat」：声明面写 oschat、判据面写 oschat-x 也能过「含」），且 `LSHandlerRank` 是
//    `Alternate`（`Owner` 会让 LaunchServices 把 oschat 报成这类文件的默认编辑器）。
//    这一条读的是 plist 原文：XML 里没有 Rust 的注释与字符串规则，拿代码扫描器扫它是假读数。
// ⑮ `EV_SHARE` 的事件名在 supervisor.rs 与 ui/src/ipc.js 两边**逐字同**：错一个字符不报错、
//    不红日志，只是前端永远收不到——这是本仓最难肉眼抓到的一类漏法（同 manifest_checks 的单源判据）。
// ⑯ 桌面 `deliver_intake` 的 `Intake::Ignore` 那一支要有一条 `tracing::warn!`，且文案取自
//    `desktop::INTAKE_IGNORED`（现拼字符串就是第二张表，与 notify_copy 同一条纪律）。
//    为什么这一发值得单独判：交付门对 URL 内容一个字都不打（§3.1 第一条纪律——文本可能就是用户
//    刚复制的密码），所以 Ignore 那条 warn 是接入面在日志里**唯一**能留下的痕迹。U117 判的
//    「界面无变化 + 日志里只有固定事件名」，后半个从句要有载体，前半个从句才有旁证；
//    静默 return 的话，「拒绝面」与「深链根本没进来」在日志里长得一模一样。
// ⑰ lib.rs 桌面 subscriber 的 **writer 是 stderr**（M4h §5.5 实测读实的）：
//    `tracing_subscriber::fmt()` 默认写 stdout，而 GUI 启动路径（Finder 双击 / `open` / 自启）
//    下这个进程的 fd1 就是 /dev/null——⑯ 那一发、以及 CLIPBOARD_EMPTY 那句人话，
//    用户与探针都永远读不到。U117 后半句「日志里只有固定事件名」的载体在这一格里。
//    判形状不判 filter：日志级别是用户可覆盖的面（RUST_LOG），writer 不是。
//    同一格还判 ANSI 关掉：`with_ansi` 的默认只看 feature 与 NO_COLOR、不看 writer 是不是终端
//    （tracing-subscriber 0.3.23 源码 `impl Default for Layer` 里 `make_writer: io::stdout` + `is_ansi: cfg!(...)`），
//    于是这一档的载体——文件——里 344/356 行裹着转义码，探针与人读的都是噪音。
//    只认桌面那一支：Android 那一支的 writer 是 logcat，两条链混了就没有桌面日志。
// ⑱ platform.rs 桌面 `deliver_intake` 的 **Payload 那一支**要唤窗（体内要有 `reveal_main_window(`）。
//    这是 M4i 读码读出来的一格：M4g-T2 把「关窗」做成「隐藏」之后，桌面常驻的常态是「进程在、窗看不见」，
//    一条深链这时交付成功（写槽与发事件都在）却落在看不见的窗里——用户点完什么都没发生，日志一个字不红。
//    必须只认 Payload 一支的体内：`Reveal` 一支本来就唤窗，拿整个函数体判 includes 会永远绿。
//
// 离线回归：crates/app/ui/test/desktop-residency-checks.test.js。
//
// 扫描器已知边界（照着 android_io_checks.mjs 的口径写清，不假装普适）：
// 注释里的 `//` 会被当注释、字符串里的 `//` 不会（先跳过串再判注释）；字符字面量不处理，
// 所以源码里出现 `'"'` 这种「单引号里套双引号」会让串的边界判错——三个被扫的文件里没有这种写法。
// Cargo.toml 只抹**整行 `#`** 的注释，行内 `#`（值里带 #）不管——本仓没有那种写法。
import fs from 'node:fs';

export const SCHEMA = 3;

const DESKTOP_CFG = '#[cfg(not(target_os = "android"))]';
const ANDROID_CFG = '#[cfg(target_os = "android")]';
// 深链事件这一条要的是**精确**平台 cfg：RunEvent::Opened 只在 macOS 上有这个变体，
// 用 ① 那条的 `not(android)` 包住就等于让 Linux/Windows 编一个不存在的变体（M4h spec §3.2）。
const MACOS_CFG = '#[cfg(target_os = "macos")]';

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

// 语句（不是函数声明）上方的属性：attrsAbove 是「从上一行往上吞整行属性」，所以必须从**行首**往上数——
// 直接给调用点的偏移会把 `if let Err(e) = build_tray(app.handle())` 这半截当一行读到就停住。
function attrsAboveStmt(src, off) {
  return attrsAbove(src, src.lastIndexOf('\n', off - 1) + 1);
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

// 一个 `fn 名字(…)`（`pub` 可选——`build_tray` 是私有的，判据照样要能扫它）的**每个声明**：
// 偏移、紧邻属性、以及体的两份文本。
// 体区间在 noStrings 上配平（格式串里的 `{}` 不参与），取内容时按同区间切 noComments（保留字符串）。
// 属性要按**行首**往上数：`pub async fn` 的正则命中点是 `fn`（`pub\s+fn` 中间隔了 async，匹配不 starting），
// 直接从命中点往上就会把同一行的 `    pub async ` 当成上一行读到，属性永远为空——
// take_pending_share 就是这条形状（桌面那条 `pub async fn` 在 cfg(not(android)) 下）。
function decls(file, name) {
  const re = new RegExp(`\\b(?:pub\\s+)?fn\\s+${name}\\s*\\(`, 'g');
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
      attrs: attrsAbove(file.noComments, file.noComments.lastIndexOf('\n', m.index) + 1),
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

// Cargo.toml 的段：一条 `[header]` 行到下一条 `[header]` 行为止。整行 `#` 注释先按字符抹成空格
// （长度不变，所以偏移与行号映射不漂移）——crate 名写在注释里不算依赖，这条与「只认代码形状」同源。
function tomlSections(text) {
  const lines = text.split('\n');
  const clean = [];
  const marks = [];
  let off = 0;
  for (const line of lines) {
    const t = line.trim();
    if (t.startsWith('[') && t.endsWith(']')) marks.push({ header: t, start: off });
    clean.push(t.startsWith('#') ? line.replace(/\S/g, ' ') : line);
    off += line.length + 1;
  }
  const body = clean.join('\n');
  return marks.map((m, i) => ({
    header: m.header,
    text: body.slice(m.start, i + 1 < marks.length ? marks[i + 1].start : body.length),
  }));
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
      fails.push(`少了要扫的文件 ${name}——十份文件各有一条判据（lib.rs / platform.rs / supervisor.rs / commands.rs / desktop.rs / Cargo.toml / tauri.conf.json / default.json / Info.plist / ipc.js），缺一个就是判据没跑全`);
      return null;
    }
    const text = files.get(name).text;
    return { ...scan(text), raw: text };
  };

  // —— ① lib.rs：桌面独占插件只挂桌面链 ——
  const DESKTOP_ONLY_PLUGINS = [
    ['single_instance', '关窗后第二次启动会起第二个进程，各持一份状态与端口', '手机侧的「再起一个」由 Activity 的 launchMode 挡，不靠这个 crate', '那个 crate 不在 android 依赖图上，挂上去也不会生效'],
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

    // —— ⑥ lib.rs：托盘（桌面常驻面的第四个注册）——声明与调用点都要在桌面 cfg 下 ——
    // 只看声明不够：调用点裸写在 setup 里，android 那条链就会去编一套不在它依赖图上的 tray API。
    const trays = decls(lib, 'build_tray');
    if (trays.length === 0) {
      fails.push('lib.rs 里没有 fn build_tray：托盘没建，左键唤窗与右键菜单都缺席');
    } else {
      const d = trays[0];
      const line = lineOf(lib.raw, d.offset);
      const want = [];
      if (!d.attrs.includes(DESKTOP_CFG)) want.push('声明上方没有 #[cfg(not(target_os = "android"))]');
      if (!d.bodyWithStrings.includes('TrayIconBuilder')) want.push('体内没有 TrayIconBuilder');
      if (!d.bodyWithStrings.includes('TRAY_ID')) want.push('体内没有 desktop::TRAY_ID（菜单与左键分发只认这个 id）');
      if (want.length) {
        fails.push(`lib.rs:${line} 的 build_tray 不对——${want.join('、')}`);
      } else {
        // 调用点：所有 `build_tray(` 里排除 `fn build_tray(` 那一处
        const calls = [];
        const re = /\bbuild_tray\s*\(/g;
        let m;
        while ((m = re.exec(lib.noStrings))) {
          if (/\bfn\s*$/.test(lib.noStrings.slice(Math.max(0, m.index - 8), m.index))) continue;
          calls.push(m.index);
        }
        // 每个调用点都要在桌面 cfg 下：漏一处裸写的，android 链就编那一处
        const bare = calls.find((off) => !attrsAboveStmt(lib.noComments, off).includes(DESKTOP_CFG));
        if (calls.length === 0) {
          fails.push('lib.rs 里 build_tray 只有声明没有调用点：托盘建不出来（setup 里那一发漏了）');
        } else if (bare !== undefined) {
          fails.push(
            `lib.rs:${lineOf(lib.raw, bare)} 的 build_tray 调用点没被 #[cfg(not(target_os = "android"))] 包住——android 链会编它`,
          );
        } else {
          readings.push(`lib.rs:${line} build_tray 在桌面 cfg 下，调用点也在桌面 cfg 下（${calls.length} 处）`);
        }
      }
    }
  }

  // —— ② platform.rs：macOS 那发 notify_new_message 是真发射、且**不经插件那发阻塞 spawn ——
  const plat = need('platform.rs');
  if (plat) {
    const declsOf = decls(plat, 'notify_new_message');
    // 三条 cfg 腿：android 走 Kotlin、macOS 走 notify_rust 的 async 投递、其余桌面走插件
    // （notify-rust 只在 macos 目标段里，Cargo.toml 那条纪律由 ⑦ 与 notify_backend.rs 钉）。
    // 少一条就是某个平台的收件从此没有发射面——而三条腿各自只被自己那条编译链编到，漏了不报错。
    if (declsOf.length < 3) {
      fails.push(`platform.rs 里 notify_new_message 只有 ${declsOf.length} 个声明：期望 android / macOS / 其余桌面各一条（三条 cfg 腿）`);
    }
    const desktop = declsOf.find((x) => x.attrs.includes(MACOS_CFG));
    const android = declsOf.find((x) => x.attrs.includes(ANDROID_CFG));
    if (!desktop) {
      fails.push('platform.rs 里没有带 `#[cfg(target_os = "macos")]` 的 notify_new_message——macOS 发射点不存在（本仓唯一的桌面产物就是它）');
    } else {
      const line = lineOf(plat.raw, desktop.offset);
      if (!desktop.body.trim()) {
        fails.push(`platform.rs:${line} macOS notify_new_message 还是空 stub：收件发不出通知`);
      } else {
        const missing = [];
        if (!desktop.body.includes('notify_copy')) missing.push('`desktop::notify_copy`（文案单源）');
        if (!desktop.body.includes('show_async')) missing.push('`show_async`（不阻塞的投递）');
        if (desktop.body.includes('notification(')) missing.push('macOS 这一发不许叫插件的 `notification()`（它在 desktop.rs:437 自己 spawn，投递于是阻塞跑在 worker 线程上，见 M4i §37.5）');
        if (missing.length) fails.push(`platform.rs:${line} macOS notify_new_message 缺：${missing.join('、')}`);
        else readings.push(`platform.rs:${line} macOS notify_new_message 走 notify_copy + show_async（不经插件）`);
      }
    }
    // Kotlin 只存在于 android 那条链上：任何一条桌面腿里出现 run_mobile_plugin 都是「永远不回来」那一发
    const mobile = declsOf.filter((x) => !x.attrs.includes(ANDROID_CFG) && x.body.includes('run_mobile_plugin'));
    if (mobile.length) {
      fails.push(`platform.rs:${mobile.map((x) => lineOf(plat.raw, x.offset)).join('、')} 的桌面实现里出现 run_mobile_plugin——桌面没有 Kotlin，这一发永远不回来`);
    }
    if (!android) {
      fails.push('platform.rs 里没有带 `#[cfg(target_os = "android")]` 的 notify_new_message：Android 那条通知路被改没了？');
    } else if (!android.bodyWithStrings.includes('notifyMessage')) {
      fails.push(`platform.rs:${lineOf(plat.raw, android.offset)} Android 实现不再走 notifyMessage 通道——那一侧的通知会静默消失`);
    } else {
      readings.push(`platform.rs:${lineOf(plat.raw, android.offset)} Android 实现仍走 Kotlin notifyMessage（本档不动它）`);
    }
  }

  // —— ④ platform.rs：自启的桌面实现必须「登记后读回真值」，不是回声 ——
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

  // —— ⑤ commands.rs：两条自启命令得真是命令、且不在命令里现拼文案 ——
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

  // —— ⑦ Cargo.toml：三个桌面独占 crate 的段归属 ——
  const CARGO_DESKTOP_HEADER = `[target.'cfg(not(any(target_os = "android", target_os = "ios")))'.dependencies]`;
  const DESKTOP_ONLY_CRATES = ['tauri-plugin-single-instance', 'tauri-plugin-notification', 'tauri-plugin-autostart'];
  const cargo = need('Cargo.toml');
  if (cargo) {
    const secs = tomlSections(cargo.raw);
    const desk = secs.find((s) => s.header === CARGO_DESKTOP_HEADER);
    if (!desk) {
      fails.push(`Cargo.toml 里找不到桌面专属依赖段 ${CARGO_DESKTOP_HEADER}——段归属判不了就是判据没跑`);
    } else {
      const base = secs.find((s) => s.header === '[dependencies]');
      const inLine = (text, crate) =>
        text.split('\n').some((l) => {
          const t = l.trim();
          return t.startsWith(crate) && t.slice(crate.length).trimStart().startsWith('=');
        });
      const missing = [];
      for (const crate of DESKTOP_ONLY_CRATES) {
        if (!inLine(desk.text, crate)) missing.push(crate);
        if (base && inLine(base.text, crate)) {
          fails.push(`Cargo.toml 的 ${crate} 写在 [dependencies] 段——Android 也编它，那个 crate 不在手机的依赖图上，红在编译期`);
        }
      }
      if (missing.length) {
        fails.push(`Cargo.toml 的桌面专属段里没有 ${missing.join('、')}——lib.rs 桌面链要 .plugin() 它，链接期就找不到`);
      } else {
        readings.push(`Cargo.toml 桌面专属段含 ${DESKTOP_ONLY_CRATES.join(' / ')}（[dependencies] 段里没有它们）`);
      }
    }
  }

  // —— ⑧ tauri.conf.json：bundle 五项（spec §8.1 点名判红的五条）——
  const conf = need('tauri.conf.json');
  if (conf) {
    let doc = null;
    try {
      doc = JSON.parse(conf.raw);
    } catch (e) {
      fails.push(`tauri.conf.json 不是合法 JSON：${e.message}`);
    }
    if (doc) {
      const b = doc.bundle ?? {};
      const targets = Array.isArray(b.targets) ? b.targets : [];
      const icons = Array.isArray(b.icon) ? b.icon : [];
      const before = fails.length;
      if (b.active !== true) {
        fails.push(`tauri.conf.json 的 bundle.active 不是 true（当下 ${JSON.stringify(b.active)}）——cargo tauri build 直接跳过打包，没有 .app 产物`);
      }
      if (!targets.includes('app')) {
        fails.push(`tauri.conf.json 的 bundle.targets 不含 "app"（当下 ${JSON.stringify(b.targets)}）——这一档的产物就是 .app`);
      }
      for (const key of ['category', 'shortDescription']) {
        const v = b[key];
        if (typeof v !== 'string' || v.trim() === '') {
          fails.push(`tauri.conf.json 的 bundle.${key} 是空的（当下 ${JSON.stringify(v)}）——Info.plist 要有可抄的读数`);
        }
      }
      if (!icons.includes('icons/icon.icns')) {
        fails.push(`tauri.conf.json 的 bundle.icon 不含 icons/icon.icns（当下 ${JSON.stringify(b.icon)}）——macOS 的 CFBundleIconFile 就指它`);
      }
      // ⑧ 的签名半截（M4i §26.9）：这一段没配，bundler 的 sign::keychain() 直接回 None
      // （tauri-bundler-2.10.2/src/bundle/macos/sign.rs:37-43），整个 app.rs:115-151 那段 codesign 一步都不跑，
      // 产物上留在的只有链接器给的那枚 adhoc 戳——它的标识符是 `<crate>-<hash>` 而不是 bundle id。
      // usernotificationsd 按**签名标识符**认通知归属，于是 requestAuthorization 被当成「替别的 bundle 申请」，
      // 以缺私有 entitlement 拒掉（台账 §26.9 有 daemon 原文）。这里判的是配没配；
      // 标识符最终等不等于 bundle id 由构建门在产物上量（scripts/m4/desktop_bundle.sh）。
      const mac = b.macOS ?? {};
      const ident = mac.signingIdentity;
      if (typeof ident !== 'string' || ident.trim() === '') {
        fails.push(`tauri.conf.json 的 bundle.macOS.signingIdentity 是空的（当下 ${JSON.stringify(mac.signingIdentity)}）——bundler 一个 codesign 都不跑，产物停在 linker 那枚 <crate>-<hash> adhoc 戳上，usernotificationsd 不认这个身份`);
      }
      // 读数只多加这一段，不另起一条：真代码那扇门数的是读数条数（27），多一条它就红得莫名其妙。
      if (fails.length === before) {
        readings.push(`tauri.conf.json bundle：targets=${JSON.stringify(targets)}、category=${b.category}、icon ${icons.length} 条、signingIdentity=${JSON.stringify(ident)}、hardenedRuntime=${JSON.stringify(mac.hardenedRuntime)}`);
      }
    }
  }

  // —— ⑨ capabilities/default.json：权限面一字不许动（M2 定版逐字相同）——
  const CAPABILITY_BASELINE = ['core:default', 'core:window:allow-start-dragging', 'dialog:default'];
  const caps = need('default.json');
  if (caps) {
    let doc = null;
    try {
      doc = JSON.parse(caps.raw);
    } catch (e) {
      fails.push(`capabilities/default.json 不是合法 JSON：${e.message}`);
    }
    if (doc) {
      const have = Array.isArray(doc.permissions) ? doc.permissions : [];
      const extra = have.filter((p) => !CAPABILITY_BASELINE.includes(p));
      const lost = CAPABILITY_BASELINE.filter((p) => !have.includes(p));
      if (extra.length || lost.length) {
        const parts = [];
        if (extra.length) parts.push(`多出：${extra.join('、')}`);
        if (lost.length) parts.push(`少了：${lost.join('、')}`);
        fails.push(`capabilities/default.json 的 permissions 与 M2 定版不符（${parts.join('；')}）——桌面这一档不放宽权限面`);
      } else {
        readings.push(`capabilities/default.json permissions 与 M2 定版逐字相同（${have.join('、')}）`);
      }
    }
  }

  // —— ⑩ lib.rs：外部接入的交付门（M4h §3.2）——每一处 Opened 都要在 macos cfg 下且真的接了线 ——
  // 窗口口径同 builderChains 的 400 字符回看：接线就写在紧邻的几行里，超出这一格算「分支在、没接线」。
  // 这一条判的是「有没有交给那两道门」，不判交付门内部（那是 ⑪）——分层判据各管一段，注释里写清了为什么。
  const INTAKE_WINDOW = 400;
  if (lib) {
    const beforeIntake = fails.length;
    const opens = [];
    for (let at = lib.noStrings.indexOf('RunEvent::Opened'); at !== -1; at = lib.noStrings.indexOf('RunEvent::Opened', at + 1)) {
      opens.push(at);
    }
    if (opens.length === 0) {
      fails.push('lib.rs 里没有 tauri::RunEvent::Opened 分支：深链与 Finder「打开方式」都到不了判据层，分享会静默不上屏');
    } else {
      for (const off of opens) {
        const line = lineOf(lib.raw, off);
        if (!attrsAboveStmt(lib.noComments, off).includes(MACOS_CFG)) {
          fails.push(`lib.rs:${line} 的 RunEvent::Opened 没被 ${MACOS_CFG} 包住——这个变体在 Linux/Windows 上不存在，那两条链编不过`);
        }
        const win = lib.noStrings.slice(off, off + INTAKE_WINDOW);
        if (!win.includes('intake_from_urls(')) {
          fails.push(`lib.rs:${line} 的 Opened 分支没把 urls 交给 desktop::intake_from_urls：判据层被绕过，语法与隐私门（§3.1）就没人执行`);
        }
        if (!win.includes('deliver_intake(')) {
          fails.push(`lib.rs:${line} 的 Opened 分支没调 platform::deliver_intake：URL 进来了没人交付（症状与整块缺席一样）`);
        }
      }
      if (fails.length === beforeIntake) {
        readings.push(`lib.rs:${lineOf(lib.raw, opens[0])} Opened 分支在 macos cfg 下，交付走 intake_from_urls + deliver_intake（${opens.length} 处）`);
      }
    }
  }

  // —— ⑰ 桌面日志的载体（M4h §5.5 实测时读实的）——
  // 这一档是 U117 的**后半句**能不能判的先决条件：判据要读「日志里只有固定事件名」，
  // 而 `open`/Finder 双击起来的 GUI 进程 stdout 是 /dev/null——`tracing_subscriber::fmt()` 的默认
  // writer 恰是 stdout，于是 ⑯ 打出来的那一发、以及 CLIPBOARD_EMPTY 那句人话，用户与探针都永远读不到。
  // 判形状不判 filter：日志级别是用户可覆盖的面（RUST_LOG），writer 不是。
  // 同一格里还判 ANSI：with_ansi 的默认不看 writer，落进文件的日志会每一行都裹转义码（实测 344/356 行）。
  if (lib) {
    const FMT = 'tracing_subscriber::fmt()';
    const at = lib.noStrings.indexOf(FMT);
    if (at === -1) {
      fails.push(`lib.rs 里没有 ${FMT} 初始化：桌面一条日志都不打，⑯ 那个固定事件名没有出口（Android 走 logcat，不读这一格）`);
    } else if (!attrsAboveStmt(lib.noComments, at).includes(DESKTOP_CFG)) {
      fails.push(`lib.rs:${lineOf(lib.raw, at)} 桌面 subscriber 不在 ${DESKTOP_CFG} 下——Android 那一支的 writer 是 logcat，两条链混了就没有桌面日志`);
    } else {
      const semi = lib.noStrings.indexOf(';', at);
      const stmt = lib.noStrings.slice(at, semi === -1 ? lib.noStrings.length : semi + 1);
      if (!stmt.includes('with_writer(') || !stmt.includes('stderr')) {
        fails.push(`lib.rs:${lineOf(lib.raw, at)} 桌面 tracing 的 writer 不是 stderr：GUI 启动路径下 stdout 进 /dev/null，` +
          '固定事件名与那句「剪贴板是空的」谁都读不到（§3.1 的纪律需要一个看得见的落点）');
      } else if (!stmt.includes('with_ansi(false)')) {
        fails.push(`lib.rs:${lineOf(lib.raw, at)} 桌面 tracing 没显式 with_ansi(false)：ANSI 的默认只看 feature 与 NO_COLOR、` +
          '不看 writer 是不是终端（tracing-subscriber 0.3.23 的 `impl Default for Layer`），于是落进文件的每一行都裹着转义码——这一档的载体就是给人读的文件');
      } else {
        readings.push(`lib.rs:${lineOf(lib.raw, at)} 桌面 tracing writer 是 stderr 且不写 ANSI 转义（GUI 启动路径下 stdout 会进 /dev/null）`);
      }
    }
  }

  // —— ⑪⑫ platform.rs：交付门的两发动作 + 挂起槽真的有人取 ——
  const SHARE_INTAKE_TOKENS = [
    ['stash_desktop_share(', '冷启动那一发会丢：RunEvent::Opened 可以早于 setup，那一刻前端还没有订阅者（spec §3.2）'],
    ['emit_event(', '热启动那一发没人推给前端，只能等下一次 start() 从槽里取'],
    ['EV_SHARE', '事件名必须取自 supervisor::EV_SHARE，在发射点现拼字符串就是第二张表（漂移了不报错，只是收不到）'],
  ];
  if (plat) {
    const deliver = decls(plat, 'deliver_intake').find((x) => x.attrs.includes(DESKTOP_CFG));
    if (!deliver) {
      fails.push('platform.rs 里没有带桌面 cfg 的 deliver_intake：深链 / 打开方式 / 拖 Dock 三个入口没有共同的交付门');
    } else if (!deliver.body.trim()) {
      fails.push(`platform.rs:${lineOf(plat.raw, deliver.offset)} 桌面 deliver_intake 是空 stub：接入的分享不会上屏`);
    } else {
      const missing = SHARE_INTAKE_TOKENS.filter(([t]) => !deliver.body.includes(t));
      if (missing.length) {
        fails.push(
          `platform.rs:${lineOf(plat.raw, deliver.offset)} 桌面 deliver_intake 缺 ${missing.map(([t, why]) => `${t}（${why}）`).join('、')}`,
        );
      } else {
        readings.push(`platform.rs:${lineOf(plat.raw, deliver.offset)} deliver_intake 两发都在：写槽 stash_desktop_share + 发事件 EV_SHARE`);
      }
    }

    // —— ⑯ Ignore 那一支的固定事件名 ——
    // arm 体 = 从 `Intake::Ignore =>` 到下一发 `=>`（同一层 match 的下一个分支）之间的那段。
    // 只在交付门不是空 stub 时判：那种时候上面已经红过一条，这里再报「没有 Ignore 支」是同一件事报两遍。
    if (deliver && deliver.body.trim()) {
      const IGNORE_ARM = 'Intake::Ignore =>';
      const ignoreAt = deliver.body.indexOf(IGNORE_ARM);
      if (ignoreAt === -1) {
        fails.push(
          `platform.rs:${lineOf(plat.raw, deliver.offset)} 桌面 deliver_intake 没有 ${IGNORE_ARM} 那一支：不认识的形状要静默 return，拒绝面与「深链根本没进来」在日志里就长得一模一样（U117 判不了）`,
        );
      } else {
        const nextArm = deliver.body.indexOf('=>', ignoreAt + IGNORE_ARM.length);
        const arm = deliver.body.slice(ignoreAt, nextArm === -1 ? undefined : nextArm);
        if (!arm.includes('tracing::warn!') || !arm.includes('INTAKE_IGNORED')) {
          fails.push(
            `platform.rs:${lineOf(plat.raw, deliver.offset)} deliver_intake 的 Ignore 一支没有固定事件名（体内要有 tracing::warn! 与 desktop::INTAKE_IGNORED）——文案单源在判据层，现拼一份就是第二张表；不打就是 U117 那句「日志里只有固定事件名」没有载体`,
          );
        } else {
          readings.push(`platform.rs:${lineOf(plat.raw, deliver.offset)} deliver_intake 的 Ignore 一支打 desktop::INTAKE_IGNORED（固定事件名，不含 URL 任何片段）`);
        }
      }
    }

    // —— ⑱ Payload 那一支还要唤窗：交付 ≠ 看得见（M4i 读码读出来的缺陷）——
    // M4g-T2 把「关窗」做成「隐藏」，于是桌面常驻的常态是「进程在、窗看不见」。一条深链在这时走完
    // ⑪ 的两发动作，弹层落在看不见的窗里：用户点完什么都没发生，而日志里写槽与发事件都在、一个字都不红。
    // 三发里最容易被省的就是这一发——它不影响「有没有交付」，只影响「交付了看得见吗」。
    // 区间口径与 ⑯ 同源（同层 match 的下一分支起点就是尾界）：从 Payload 分支的 `=>` 起，
    // 到下一发 `Intake::` 为止；Payload 是 match 的最后一支，尾界取不到就是体的末尾。
    // 只认 Payload 一支体内的那一发：`Reveal` 一支本来就有 reveal_main_window，拿整体内 includes 判
    // 会永远绿——那正是这一格要的判据形状（省掉唤窗的那份代码照样过）。
    if (deliver && deliver.body.trim()) {
      const PAYLOAD_ARM = 'Intake::Payload';
      const payloadAt = deliver.body.indexOf(PAYLOAD_ARM);
      if (payloadAt === -1) {
        fails.push(
          `platform.rs:${lineOf(plat.raw, deliver.offset)} 桌面 deliver_intake 没有 ${PAYLOAD_ARM} 那一支：有内容的那一发没有交付面，三发判据无从落笔`,
        );
      } else {
        const arrowAt = deliver.body.indexOf('=>', payloadAt + PAYLOAD_ARM.length);
        const nextArm = deliver.body.indexOf('Intake::', arrowAt + 2);
        const arm = deliver.body.slice(arrowAt, nextArm === -1 ? undefined : nextArm);
        if (!arm.includes('reveal_main_window(')) {
          fails.push(
            `platform.rs:${lineOf(plat.raw, deliver.offset)} deliver_intake 的 Payload 一支没唤窗（体内缺 reveal_main_window(）——关窗即隐藏之后常态就是「进程在、窗看不见」，弹层落在看不见的窗里，用户点完什么都没发生而日志一个字都不红`,
          );
        } else {
          readings.push(`platform.rs:${lineOf(plat.raw, deliver.offset)} deliver_intake 的 Payload 一支唤窗（reveal_main_window）：关窗态下交付的弹层看得见`);
        }
      }
    }

    const pend = decls(plat, 'take_pending_share').find((x) => x.attrs.includes(DESKTOP_CFG));
    if (!pend) {
      fails.push('platform.rs 里没有带桌面 cfg 的 take_pending_share：commands.rs 那条 pending_share 命令在桌面没有实现');
    } else if (!pend.body.includes('take_desktop_share(')) {
      fails.push(
        `platform.rs:${lineOf(plat.raw, pend.offset)} 桌面 take_pending_share 没读 DESKTOP_SHARE 槽（体内缺 take_desktop_share(）——恒回 None 的 stub 留着，槽写了没人取`,
      );
    } else {
      readings.push(`platform.rs:${lineOf(plat.raw, pend.offset)} take_pending_share 取的就是桌面那个 DESKTOP_SHARE 槽（取即清）`);
    }
  }

  // —— ⑬ desktop.rs：托盘菜单三项（M4h §3.4 加的那一项要在）——
  const TRAY_ITEMS = 3;
  const desk = need('desktop.rs');
  if (desk) {
    const table = decls(desk, 'tray_menu_items')[0];
    if (!table) {
      fails.push(`desktop.rs 里没有 fn tray_menu_items：托盘菜单没有单源表，接线层现拼文案与 id 就是第二张表`);
    } else {
      // 数的是体内引用的 TRAY_*_ID（id 单源），不是逗号：加一项少一项都会体现在这一行上
      const n = (table.body.match(/\bTRAY_[A-Z]+_ID\b/g) ?? []).length;
      if (n !== TRAY_ITEMS) {
        fails.push(`desktop.rs:${lineOf(desk.raw, table.offset)} 的托盘菜单表 tray_menu_items 是 ${n} 项，应为 ${TRAY_ITEMS} 项（打开 / 发送剪贴板文本到 oschat / 退出）`);
      } else {
        readings.push(`desktop.rs:${lineOf(desk.raw, table.offset)} 托盘 tray_menu_items ${n} 项，id 取自 desktop::TRAY_*_ID`);
      }
    }
  }

  // —— ⑭ Info.plist：scheme 与 desktop::INTAKE_SCHEME 逐字同，rank 是 Alternate ——
  // 两份都要（缺哪份由 need() 各报一条，这一档就不重复报）：基准在判据层，声明在 plist。
  const plist = need('Info.plist');
  if (desk && plist) {
    const schemeAt = desk.noComments.match(/pub const INTAKE_SCHEME\s*:\s*&str\s*=\s*"([^"]*)"/);
    if (!schemeAt) {
      fails.push('desktop.rs 里找不到 pub const INTAKE_SCHEME: &str = "…"：声明面没有可比的基准，scheme 判不了');
    } else {
      const scheme = schemeAt[1];
      const at = plist.raw.indexOf('<key>CFBundleURLSchemes</key>');
      const found =
        at === -1 ? [] : [...plist.raw.slice(at, at + INTAKE_WINDOW).matchAll(/<string>([^<]*)<\/string>/g)].map((m) => m[1]);
      if (!found.includes(scheme)) {
        fails.push(`Info.plist 的 CFBundleURLSchemes 里没有 desktop::INTAKE_SCHEME 那个 scheme（plist=[${found.join(',')}] vs INTAKE_SCHEME="${scheme}"）——LaunchServices 不会把 oschat:// 投给这个 .app`);
      }
      const rank = (plist.raw.match(/<key>LSHandlerRank<\/key>\s*<string>([^<]*)<\/string>/) ?? [])[1];
      if (rank !== 'Alternate') {
        fails.push(`Info.plist 的 LSHandlerRank 是 ${JSON.stringify(rank)}，要的是 Alternate——Owner 会让 LaunchServices 把 oschat 报成这类文件的默认编辑器`);
      }
      if (found.includes(scheme) && rank === 'Alternate') {
        readings.push(`Info.plist：scheme="${scheme}"（与 desktop::INTAKE_SCHEME 逐字同）、LSHandlerRank=${rank}`);
      }
    }
  }

  // —— ⑮ 事件名两端逐字同：supervisor.rs 的 const 与 ui/src/ipc.js 的 export ——
  // 这是本仓最难肉眼抓到的一类漏法：不报错、不红日志，只是前端永远收不到那一发。
  const supEv = sup ? (sup.noComments.match(/pub const EV_SHARE\s*:\s*&str\s*=\s*"([^"]*)"/) ?? [])[1] : undefined;
  const ipc = need('ipc.js');
  const feEv = ipc ? (ipc.noComments.match(/export const EV_SHARE\s*=\s*'([^']*)'/) ?? [])[1] : undefined;
  // 两份文件都在才比（缺文件已经由 need() 各报一条，这里不再重复报「找不到 const」——
  // 一条缺档配一条判据红，读数才对得上「十份文件各有一条判据」）
  if (sup && ipc) {
    if (!supEv) {
      fails.push('supervisor.rs 里找不到 pub const EV_SHARE: &str = "…"：后端没有那个通道级事件名（发射点现拼就是第二张表）');
    } else if (!feEv) {
      fails.push('ui/src/ipc.js 里找不到 export const EV_SHARE = \'…\'：前端没订阅分享入向，深链那一发到了 Rust 就断');
    } else if (supEv !== feEv) {
      fails.push(`EV_SHARE 两端不逐字同（supervisor.rs="${supEv}" vs ipc.js='${feEv}'）——错一个字符不报错，只是分享静默丢失`);
    } else {
      readings.push(`EV_SHARE 两端逐字同（supervisor.rs 与 ipc.js 都是 "${supEv}"）`);
    }
  }

  return { fails, readings };
}

if (process.argv[1] && process.argv[1].endsWith('desktop_residency_checks.mjs')) {
  const paths = process.argv.slice(2);
  if (paths.length === 0) {
    console.error(
      '用法：node scripts/m4/desktop_residency_checks.mjs <lib.rs> <platform.rs> <supervisor.rs> <commands.rs> <desktop.rs> <Cargo.toml> <tauri.conf.json> <default.json> <Info.plist> <ipc.js>',
    );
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
