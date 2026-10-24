// 桌面通知走哪一具后端——§22.4 第 ④ 条的漂移门。
//
// 为什么这条耦合需要一门：`tauri-plugin-notification` 在 macOS 上把活交给 notify-rust，
// 而 notify-rust 有两具后端。默认的 NS 那具（mac-notification-sys）其 delegate **没实现**
// `shouldPresent:`，系统默认值是「本进程在自己前景时不弹横幅」——于是开着 oschat 收消息永远不出横幅，
// 不报错、不写日志、界面上什么痕迹都没有。换 `preview-macos-un` 那具（UNUserNotificationCenter，
// delegate 的 `willPresentNotification` 回 `Banner | Sound`）才修得好，靠的是 cargo 的 feature 合并：
// 本 crate 对 macos 目标直接依赖同一个 notify-rust 并开这条 feature。
//
// 这条耦合「不改代码也能漂」的两个方向都静默：
// 1) 那行 feature 被删 ⇒ 编译照过、锁里 `mac-usernotifications` 消失，症状回到「前景不弹」；
// 2) notify-rust 在锁里解析成两份 ⇒ feature 开在我这一份上，插件用的还是 NS 那一具，
//    看着修了其实没修。所以两条都由文件文本判，不由运行时判。
// 换完后端还多出第三漂：UN 这具要先有系统授权才投递，而这条链上没人替你要
// ——它由 `someone_actually_asks_macos_for_authorization` 判，判的仍是文件文本。
//
// 判红口径与本仓其他静态门一致（同源写法见 `crates/osnet/tests/dep_pin.rs`）：
// **锚点找不到就判红，不当跳过**——文件改名或写法变了，这条门就该立刻停止作证。

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("定位不到仓库根")
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {rel}（{path:?}）：{e}"))
}

/// 锁文件里某个包名的 `[[package]]` 段落若干。
fn lock_packages(lock: &str, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for block in lock.split("[[package]]") {
        let Some(rest) = block.split(&format!("name = \"{name}\"")).nth(1) else {
            continue;
        };
        let version = rest
            .split_once("version = ")
            .and_then(|s| s.1.split('"').nth(1))
            .unwrap_or("<无 version 行>");
        out.push(version.to_string());
    }
    out
}

/// 清单里真正**声明** notify-rust 的那些行（注释不算——注释里出现 crate 名是常态，
/// 拿它当锚点会让这条门在第一行就判错东西）。
fn notify_rust_decls(manifest: &str) -> Vec<(String, String)> {
    let mut section = String::new();
    let mut out = Vec::new();
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            section = t.to_string();
        }
        if t.starts_with('#') || !t.contains("notify-rust") {
            continue;
        }
        out.push((section.clone(), t.to_string()));
    }
    out
}

#[test]
fn app_manifest_opens_the_un_backend_for_macos() {
    let text = read("crates/app/Cargo.toml");
    let decls = notify_rust_decls(&text);
    assert_eq!(decls.len(), 1, "crates/app/Cargo.toml 里声明 notify-rust 的行应当只有一行：{decls:?}");
    let line = &decls[0].1;
    assert!(
        line.contains("preview-macos-un"),
        "notify-rust 那行没开 preview-macos-un：换回 NS 后端就等于「本 app 在自己前景时永远不弹横幅」"
    );
}

#[test]
fn the_un_backend_is_actually_resolved_in_the_lock() {
    let lock = read("Cargo.lock");
    assert!(
        lock_packages(&lock, "mac-usernotifications").len() == 1,
        "锁里没有唯一一份 mac-usernotifications（读到 {} 份）——feature 没生效或依赖漂了，UN 后端不在产物里",
        lock_packages(&lock, "mac-usernotifications").len()
    );
}

#[test]
fn the_plugin_and_the_app_share_one_notify_rust() {
    // feature 合并只对「同一份」notify-rust 成立：解析出两份就是各用一具后端，
    // 本 app 开了 UN、插件仍走 NS——症状与没修一模一样，但编译与测试都是绿的。
    let lock = read("Cargo.lock");
    let versions = lock_packages(&lock, "notify-rust");
    assert!(!versions.is_empty(), "锁里根本没有 notify-rust——插件的通知面换人了，这条门该重写而不是恒绿");
    assert_eq!(versions.len(), 1, "锁里解析出多份 notify-rust：{:?}——feature 开在哪一份上没人知道", versions);

    let plugin = read("crates/app/Cargo.toml");
    assert!(
        plugin.contains("tauri-plugin-notification"),
        "crates/app/Cargo.toml 里找不到 tauri-plugin-notification——桌面通知的发射面不在这了"
    );
}

#[test]
fn someone_actually_asks_macos_for_authorization() {
    // UN 后端比 NS 后端多一道门：**没记过授权的 app，add() 一律不投递**（NotDetermined）。
    // 而这一发不会自己冒出来——插件的 `request_permission` 在桌面上恒回 `Granted`、从不问
    // （tauri-plugin-notification-2.7.0/src/desktop.rs:195-200 那句 doc 就是它自己写的），
    // notify-rust 只把 `request_auth` 原样转出去、`show()` 里不会代你要。
    // 所以「开了 preview-macos-un 却没处要授权」是这条链上第三个静默漂移：编译绿、测试绿、
    // 横幅从「后台会弹」退化成「什么时候都不弹」。判红口径同前两测：锚点找不到就判红。
    let platform = read("crates/app/src/platform.rs");
    let hits: Vec<&str> = platform
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .filter(|l| l.contains("request_auth"))
        .collect();
    assert!(
        !hits.is_empty(),
        "crates/app/src/platform.rs 里没有任何 request_auth 调用点——UN 后端在 NotDetermined 下不投递，桌面横幅一具都不出"
    );
    assert!(
        hits.iter().any(|l| l.contains("notify_rust::request_auth")),
        "要授权的那一发不是 notify_rust::request_auth（当下 {hits:?}）——插件那套 API 在桌面上恒回 Granted，问不到真授权"
    );

    let lib = read("crates/app/src/lib.rs");
    let wired: Vec<&str> = lib
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .filter(|l| l.contains("request_notify_auth"))
        .collect();
    assert!(
        !wired.is_empty(),
        "crates/app/src/lib.rs 的装配里没有 request_notify_auth——函数写好了但没人调，授权请求永远不发"
    );
}

#[test]
fn the_macos_gate_does_not_leak_into_android() {
    // 这条 feature 只准长在 macos 目标的段里：挪到 [dependencies] 会把 objc/UN 的依赖树
    // 带上 Android 交叉编译，症状是 android_apk.sh 编不过，而这里判的是文本。
    let text = read("crates/app/Cargo.toml");
    let decls = notify_rust_decls(&text);
    assert!(!decls.is_empty(), "crates/app/Cargo.toml 里找不到 notify-rust 的声明行——锚点没了");
    for (section, line) in &decls {
        assert!(
            section.contains("target.") && section.contains("macos"),
            "notify-rust 声明在 `{section}` 段里（{line}）——它必须只在 macos 目标段，否则 Android 交叉编译会带上 objc/UN 依赖树"
        );
    }
}

#[test]
fn the_deny_line_does_not_blame_a_user_who_never_clicked() {
    // 载体上现读到的那一发（台账 §26.8）：`authorization completed (granted=false, err.is_null=false)`。
    // mac-usernotifications-0.3.1/src/auth.rs 的 completion block 只把 `granted.as_bool()` 发回来，
    // **那块里带进来的 NSError 一个字都没往上送**——所以 `Ok(false)` 只等于「系统这一发答了个 false」，
    // 不等于「有人点了否」。而载体那一发是**带着 NSError 回来的**（err 非 nil），
    // warn 那句却把责任派给了一个从没点过任何东西的人。
    // 判据钉三件事：不指责任人、说得出「分不出」、构建门 grep 的是同一枚锚点。
    let platform = read("crates/app/src/platform.rs");
    let lines: Vec<&str> = platform.lines().map(str::trim).collect();
    let at = lines
        .iter()
        .position(|l| *l == "Ok(false) => {")
        .expect("`request_notify_auth` 里没有 `Ok(false) => {` 那一支——授权分支被人改了，这条门该重写而不是恒绿");
    let warn = lines[at..at + 4]
        .iter()
        .find(|l| l.contains("tracing::warn!"))
        .unwrap_or_else(|| panic!("`Ok(false)` 之后三行里没有 warn，当下 {:?}", &lines[at..at + 4]));
    assert!(
        !warn.contains("被用户拒了"),
        "那一行又把 `Ok(false)` 说成是用户的决定（{warn}）——crate 把 NSError 丢了，这个分支没资格指责任人"
    );
    assert!(
        warn.contains("通知授权没拿到"),
        "那一行的锚点换了（{warn}）——scripts/m4/desktop_bundle.sh 的产物文案门 grep 的是同一枚字符串，两处必须一起改"
    );
    assert!(
        warn.contains("分不出"),
        "那一行没承认自己分不清成因（{warn}）——crate 只往上送 granted，NSError 一个字没送，这一支不知道自己是哪一种"
    );

    let gate = read("scripts/m4/desktop_bundle.sh");
    let hits: Vec<&str> = gate
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("AUTH_HITS="))
        .collect();
    assert!(
        hits.iter().any(|l| l.contains("通知授权没拿到")),
        "构建门 AUTH_HITS 那行没跟着换锚点（当下 {hits:?}）——它会数到 0，然后把假话钉成\"绿\""
    );
}

#[test]
fn the_desktop_comment_names_both_comparison_faces() {
    // 台账 §31.8 第 1 条：那段 doc 说「桌面没有 logcat 那样的对照面 ⇒ 判成只能读横幅本身」——
    // §31 把它证伪了：统一日志里 UN 客户端那具的投递行 + 自家 `inbox` 表合起来就是每发一行的对照面，
    // 而且零重编可得。留着这句，下一个读它的人会以为成功侧无从取证，于是去动机制。
    // 判红口径同本档其他静态门：锚点找不到就判红，不当跳过。
    let platform = read("crates/app/src/platform.rs");
    let (text, _body) = desktop_notify(&platform, MACOS_CFG);
    assert!(!text.is_empty(), "macOS 那发 `notify_new_message` 上方没有 doc 注释了——这条门失去判据对象");
    assert!(
        !text.contains("没有 logcat 那样的对照面") && !text.contains("只能读横幅本身"),
        "那段 doc 还在说桌面没有对照面（现读：{text}）——§31 已经用 UN 投递行 + `inbox` 表反证，零重编可得"
    );
    assert!(
        text.contains("inbox") && text.contains("31"),
        "那段 doc 没把两枚对照面与出处写出来（现读：{text}）——更正要能被下一个人查到是哪一节证的"
    );
}

#[test]
fn the_auth_comment_scopes_the_nserror_claim_to_the_crate() {
    // 台账 §31.8 第 2 条：「NSError 一个字都没往上送」只在 **crate 那一层**成立；
    // framework 侧 `Requested authorization [ didGrant: … hasError: … ]` 能读出「这一发带没带错」
    // （§31.2a 三组 `hasError: 1`），只是读不出内容 ⇒ 「分不出成因」仍旧成立。
    // 这句不收窄，下一个人会以为这一发在系统日志里也没面可找，从而白跑取证腿。
    let platform = read("crates/app/src/platform.rs");
    let lines: Vec<&str> = platform.lines().map(str::trim).collect();
    let at = lines
        .iter()
        .position(|l| *l == "Ok(false) => {")
        .expect("`request_notify_auth` 里没有 `Ok(false) => {` 那一支——授权分支被人改了，这条门该重写而不是恒绿");
    let mut comments: Vec<&str> = Vec::new();
    let mut i = at;
    while i > 0 {
        i -= 1;
        let l = lines[i];
        if l.starts_with("//") {
            comments.push(l);
        } else if l.is_empty() || l.starts_with("#[") {
            continue;
        } else {
            break;
        }
    }
    assert!(!comments.is_empty(), "`Ok(false)` 上方没有注释了——这条门失去判据对象");
    comments.reverse();
    let text = comments.join("\n");
    assert!(
        !text.contains("NSError 一个字都没往上送"),
        "那句又写成了不限定范围的「一个字都没往上送」（现读：{text}）——framework 侧的 hasError 那一格是读得到的"
    );
    assert!(
        text.contains("crate") && text.contains("hasError"),
        "那句没写清「只在 crate 这一层」与 framework 侧那枚 `hasError`（现读：{text}）——成因范围要说准"
    );
}

#[test]
fn the_gate_reads_the_signing_identifier_off_the_product() {
    // 台账 §26.9：usernotificationsd 按**签名标识符**认通知归属，而那一枚当下是 linker 自动
    // 打上的 `<crate>-<hash>`（crates/app/Cargo.toml 的包名叫 app，所以戳是 app-<hash>）。
    // daemon 因此把 requestAuthorization 当成「替别的 bundle 申请」，直接以缺私有 entitlement 拒掉——
    // 授权请求根本没走到「用户同意与否」那一层，H1（系统记成 Denied）与 H3（Setup 没激活）都不是成因。
    // 配置那一半（bundle.macOS.signingIdentity）由 desktop_residency_checks.mjs ⑧ 判；
    // 这一条判的是构建门**有没有在产物上量回来**——配了身份不等于标识符就落对了，只有 codesign 的读数算。
    let gate = read("scripts/m4/desktop_bundle.sh");
    let lines: Vec<&str> = gate.lines().map(str::trim).collect();
    let want = |needle: &str, why: &str| {
        assert!(
            lines.iter().any(|l| l.contains(needle)),
            "构建门里没有「{needle}」这一行——{why}"
        );
    };
    want("codesign -dvvv \"$BIN\"", "签名标识符不在这份 Mach-O 上读，就永远不知道 daemon 认的是谁");
    want("\"$CS_ID\" = \"$BID\"", "读回来的签名标识符没跟 Info.plist 的 bundle id 比——比不了就等于没判");
    want("*linker-signed*", "只有链接器那枚戳时标识符必然不是 bundle id，这一发必须单独指出来（换一个错法好认）");
    want("签名标识符", "全绿那行没把标识符报出来——归档里没有这一读，下一档只能重编一次才能看");
}

#[test]
fn the_macos_delivery_requests_a_sound() {
    // 台账 §44.4：macOS 那一支从**第一跳**就没请求声音——发射面只有 summary/body，
    // notify-rust 的 UN 后端于是走 `maybe_sound(None)`（notify-rust-4.18.2/src/macos/unusernotifications.rs:231），
    // 而 `maybe_sound` 对 `None` **一个字都不设**（mac-usernotifications-0.3.1/src/notification.rs:125-130）
    // ⇒ `content.sound` 保持 nil ⇒ 载体上 `Not playing sound … hasSound: false` 23/23 是代码面的必然后果。
    // Android 那一支相反：消息渠道 `IMPORTANCE_DEFAULT` 且从不 `setSound`（PlatformPlugin.kt:71-72）
    // ⇒ 系统默认提示音。两臂口径不一致是**漏**，不是选择题。
    //
    // 这一条只判**发射面请没请求声音**（听得见的部分要载体上的耳朵，`hasSound` 要重编后的载体）。
    // 判红口径同本档其他静态门：锚点找不到就判红，不当跳过。
    let platform = read("crates/app/src/platform.rs");
    let (_doc, body) = desktop_notify(&platform, MACOS_CFG);
    assert!(!body.is_empty(), "桌面那发 `notify_new_message` 函数体是空的——这条门失去判据对象");
    let code: Vec<&str> = body
        .iter()
        .map(String::as_str)
        .filter(|l| !l.starts_with("//"))
        .collect();

    let sound: Vec<&&str> = code.iter().filter(|l| l.contains("sound_name(")).collect();
    assert!(
        !sound.is_empty(),
        "macOS 发射臂没请求声音（现读：{code:?}）——notify-rust 只把 `sound_name` 转成 `maybe_sound(Some(..))`，\
         不调它 `content.sound` 恒 nil，横幅永远无声"
    );
    assert_eq!(
        sound.len(),
        1,
        "macOS 发射臂有 {} 处 sound_name（{sound:?}）——每发一条横幅只该带一个声音",
        sound.len()
    );
    assert!(
        sound[0].contains("NOTIFY_SOUND"),
        "声音名是写死在调用点里的字面量（{sound:?}）——它必须取自 `NOTIFY_SOUND` 单源，\
         否则 `the_requested_sound_exists_on_this_machine` 那条判不了同一个名字"
    );
}

#[test]
fn the_requested_sound_exists_on_this_machine() {
    // `soundNamed:` 在客户端**只把字符串原样存进 `_toneFileName`**，不做任何解析——本机实测：
    // `UNNotificationSound.default` 的 `_toneFileName` 是 **nil**，而 `soundNamed(@"default")` /
    // `soundNamed(@"Glass")` / `soundNamed(@"")` 存的就是各自那个字面量、`_toneFileURL` 全为 nil。
    // ⇒ 「这个名字响不响」完全由 `usernoted` 侧解析，而它按同名 `.aiff` 找系统音。
    // 所以这一条判的是**这个名字在这台机器上真有对应的音文件**——名字换了就重新判，
    // 拿一个不存在的名字去换一次重编，是 §44.4 那格欠的正是这一发。
    let platform = read("crates/app/src/platform.rs");
    let lines: Vec<&str> = platform.lines().map(str::trim).collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("const NOTIFY_SOUND: &str ="))
        .unwrap_or_else(|| panic!("`platform.rs` 里没有 `const NOTIFY_SOUND: &str =` 这一行——声音名单源没了，这条门失去判据对象"));
    let decl = lines[at];
    let name = decl
        .split('"')
        .nth(1)
        .unwrap_or_else(|| panic!("`{decl}` 里读不出字符串字面量——那一行不是 `const NOTIFY_SOUND: &str = \"…\";` 的形状"));
    assert!(!name.is_empty(), "`NOTIFY_SOUND` 是空串（{decl}）——`soundNamed:@\"\"` 不是系统默认音：默认那一枚的 `_toneFileName` 是 nil，不是空串");

    let path = format!("/System/Library/Sounds/{name}.aiff");
    assert!(
        std::path::Path::new(&path).exists(),
        "`NOTIFY_SOUND = \"{name}\"` 在 /System/Library/Sounds/ 下没有 {name}.aiff（查过 {path}）——这个名字没人能解析出来，横幅会静默"
    );
}

/// macOS 那一支发射面的 cfg 锚点（与 `scripts/m4/desktop_residency_checks.mjs` 里那枚同名常量同形）。
const MACOS_CFG: &str = "#[cfg(target_os = \"macos\")]";

/// 某一条 `notify_new_message` 声明的**函数体**与**上方 doc**（按 cfg 属性认，不靠行号）。
///
/// 三条声明的签名不再逐字相同（macOS 那一发的首个参数是 `_handle`），所以锚点认的是
/// 「`pub fn notify_new_message(` 这个前缀 + 上一行是那枚 cfg」这一对，而不是整行签名。
/// 函数尾只认**顶格的 `}`**：缩进过的 `}` 会被 `trim()` 变成同一个形状，用它找边界会把函数体截在半截 if 上。
fn desktop_notify(platform: &str, cfg: &str) -> (String, Vec<String>) {
    let raw: Vec<&str> = platform.lines().collect();
    let trimmed: Vec<&str> = raw.iter().map(|l| l.trim()).collect();
    const PREFIX: &str = "pub fn notify_new_message(";
    let start = trimmed
        .iter()
        .enumerate()
        .find(|(i, l)| l.starts_with(PREFIX) && *i > 0 && trimmed[i - 1] == cfg)
        .map(|(i, _)| i)
        .unwrap_or_else(|| panic!("`platform.rs` 里找不到挂在 `{cfg}` 上那发 `notify_new_message`——桌面发射面换人了，这两条门该重写而不是恒绿"));

    let end = raw
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, l)| l.starts_with('}'))
        .map(|(i, _)| i)
        .expect("桌面那发 `notify_new_message` 没有顶格的收尾 `}`——函数边界读不出来");

    let body: Vec<String> = trimmed[start + 1..end].iter().map(|l| l.to_string()).collect();
    let mut doc: Vec<String> = Vec::new();
    let mut i = start;
    while i > 0 {
        i -= 1;
        let l = trimmed[i];
        if l.starts_with("///") {
            doc.push(l.to_string());
        } else if l.is_empty() || l.starts_with("#[") {
            continue;
        } else {
            break;
        }
    }
    doc.reverse();
    (doc.join("\n"), body)
}

#[test]
fn the_desktop_delivery_does_not_take_the_plugins_blocking_spawn() {
    // 台账 §37.5：插件的 builder `show()` 在 macOS 分支里**自己**又 spawn 了一发
    // （tauri-plugin-notification-2.7.0/src/desktop.rs:435-438），投递于是以**阻塞**方式跑在
    // tokio worker 线程上；notify-rust 那层的 `send_blocking` 在非主线程分支里读主线程那一刻的
    // run-loop 状态（mac-usernotifications-0.3.1/src/lib.rs:232-233 那句 `is_waiting()`），
    // 读到 false 就直接 `Err(MainThreadNotRunning)`、future 一次都不 poll ⇒ `addRequest` 从未发生。
    // 载体上现读的 16 发里 12 发死在这一跳（add 面与 `usernoted` 面各 0 行，同毫秒的库写与泵臂都在）。
    // 外层把它包进 `run_on_main_thread` 修不了——线程由插件那次 spawn 决定（§37.9(a) 已自证不成立）。
    //
    // 这一条判的是**macOS 那一支**的发射面换没换：它不得再叫插件的 builder，必须走 notify-rust 的
    // `show_async`（`un.send().await`，全程不进 `block_on_current`）。判红口径同本档其他静态门。
    // Linux/Windows 那一支留在插件上（notify-rust 不在它们的依赖图上），不在本条判据范围内。
    let platform = read("crates/app/src/platform.rs");
    let (_doc, body) = desktop_notify(&platform, MACOS_CFG);
    assert!(!body.is_empty(), "桌面那发 `notify_new_message` 函数体是空的——这条门失去判据对象");
    let code: Vec<&str> = body
        .iter()
        .map(String::as_str)
        .filter(|l| !l.starts_with("//"))
        .collect();

    assert!(
        !code.iter().any(|l| l.contains("NotificationExt") || l.contains(".notification()")),
        "桌面发射面还在用 tauri-plugin-notification（现读：{code:?}）——插件在 desktop.rs:437 自己 spawn，\
         投递于是跑在 tokio worker 上，§37 那 12 枚拒发就是这么来的"
    );
    assert!(
        code.iter().any(|l| l.contains("show_async")),
        "桌面发射面没有 show_async 调用点（现读：{code:?}）——阻塞 `show()` 会读主线程那一刻是否在泵，\
         异步那条（`un.send().await`）才完全不进 `block_on_current`"
    );
    assert!(
        code.iter().any(|l| l.contains("tracing::warn!") || l.contains("warn!")),
        "桌面这一发的投递返回值又没人读了（现读：{code:?}）——插件那支是 `let _ =`，绕开它之后\
         这一发唯一的失败面就是这条 warn"
    );
}

#[test]
fn the_desktop_comment_does_not_claim_the_delivery_is_non_blocking() {
    // 台账 §37.9 末条（第五处假话注释）：那段 doc 引的是插件 builder `show()` 的 doc
    // （desktop.rs:115「投递在后台任务上」），那句**引用没错、结论错**——它说的是 builder
    // 立即返回，不是投递不阻塞；投递在 `:437` 那发 spawn 里以阻塞方式跑在 worker 线程上，
    // 而那正是 §37 十二枚拒发的现场。留着这句，下一个人会以为换线程无关紧要，从而去动泵臂。
    let platform = read("crates/app/src/platform.rs");
    let (doc, _body) = desktop_notify(&platform, MACOS_CFG);
    assert!(!doc.is_empty(), "桌面那发 `notify_new_message` 上方没有 doc 了——这条门失去判据对象");
    assert!(
        !doc.contains("本来就不阻塞"),
        "那段 doc 还在说插件的 `show()` 本来就不阻塞（现读：{doc}）——:115 那句 doc 说的是 builder 返回，\
         投递在 :437 的 spawn 里阻塞地跑在 worker 线程上"
    );
    assert!(
        doc.contains("437") && doc.contains("阻塞"),
        "那段 doc 没把「投递落在插件自己那发 spawn 里」写出来并给出锚点（现读：{doc}）——\
         更正要能被下一个人查到是哪一行证的"
    );
}
