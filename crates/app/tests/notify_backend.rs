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
    let lines: Vec<&str> = platform.lines().map(str::trim).collect();
    // 桌面与 Android 那两条签名**逐字相同**，取第一条会落到 Android 那一发上——锚点是「上一行是桌面 cfg」。
    let at = lines
        .iter()
        .enumerate()
        .find(|(i, l)| {
            **l == "pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {"
                && *i > 0
                && lines[i - 1] == "#[cfg(not(target_os = \"android\"))]"
        })
        .map(|(i, _)| i)
        .expect("`platform.rs` 里找不到挂在 `cfg(not(target_os = \"android\"))` 上那发 `notify_new_message`——桌面发射面换人了，这条门该重写而不是恒绿");
    let mut doc: Vec<&str> = Vec::new();
    let mut i = at;
    while i > 0 {
        i -= 1;
        let l = lines[i];
        if l.starts_with("///") {
            doc.push(l);
        } else if l.is_empty() || l.starts_with("#[") {
            continue;
        } else {
            break;
        }
    }
    assert!(!doc.is_empty(), "`notify_new_message` 上方没有 doc 注释了——这条门失去判据对象");
    doc.reverse();
    let text = doc.join("\n");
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
