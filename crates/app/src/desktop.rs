//! 桌面常驻面（M4g spec §3–§6）的**判据与文案表**——这一层不碰 tauri 运行时，
//! 所以四张表都能在 `cargo test -p app --lib` 里判红绿；接线（隐藏窗、托盘、通知）在 lib.rs 的
//! 桌面 cfg 分支里，它只负责「按这里的判据办事」，判据本身不许写在那儿。

/// 托盘图标的 id（`TrayIconBuilder::with_id`）——也是「这个托盘是我们建的」唯一可读的证据。
pub const TRAY_ID: &str = "oschat-tray";
pub const TRAY_OPEN_ID: &str = "oschat-tray-open";
pub const TRAY_CLIPBOARD_ID: &str = "oschat-tray-clipboard";
pub const TRAY_QUIT_ID: &str = "oschat-tray-quit";

/// 主窗 label（与 tauri.conf.json 的 `app.windows[0].label` 同源，M2 起就是这条字面值）。
pub const MAIN_WINDOW: &str = "main";

/// 关窗（红色 ✕）走「隐藏」还是走「关闭」：只有主窗隐藏。
///
/// 别的窗不隐藏的判据不是凑数：`prevent_close` 是全局生效的钩子，将来若多开一个窗（分享面板之类），
/// 把它的 ✕ 也吞掉就等于给用户一个「关不掉的窗」。
pub fn hides_on_close(label: &str) -> bool {
    label == MAIN_WINDOW
}

/// Dock 图标点击（`RunEvent::Reopen`）要不要唤窗：**已经有可见窗时不唤**。
///
/// 唤窗动作是 `unminimize + show + set_focus`，对着一扇本来就好好开着的窗跑一遍，
/// 会把用户手动最小化掉的窗强行弹回来——那是打断，不是唤醒。
pub fn reveals_on_reopen(has_visible_windows: bool) -> bool {
    !has_visible_windows
}

/// 托盘菜单点击的分发结果。
#[derive(Debug, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    /// M4h §3.4：读系统剪贴板的文本，走 §3.2 同一条分享入向门。
    Clipboard,
    Quit,
    /// 不是我们的 id（别的托盘、或将来加进来的菜单项）——什么都不做，不猜。
    Ignore,
}

pub fn tray_action(menu_id: &str) -> TrayAction {
    match menu_id {
        TRAY_OPEN_ID => TrayAction::ShowWindow,
        TRAY_CLIPBOARD_ID => TrayAction::Clipboard,
        TRAY_QUIT_ID => TrayAction::Quit,
        _ => TrayAction::Ignore,
    }
}

/// 托盘右键菜单的条目：`(菜单项 id, 文案)`，数组顺序就是菜单顺序（「打开」在最上，「退出」兜底）。
///
/// 表留在判据层而不是接线层，因为 id 与分发必须同源：菜单里出现一条 `tray_action` 认不出的 id，
/// 用户看到的就是**点了没反应**的菜单项——那种漂移在肉眼门上极难抓，单测一行钉得住。
pub fn tray_menu_items() -> [(&'static str, &'static str); 3] {
    [
        (TRAY_OPEN_ID, "打开 oschat"),
        (TRAY_CLIPBOARD_ID, "发送剪贴板文本到 oschat"),
        (TRAY_QUIT_ID, "退出 oschat"),
    ]
}

/// 托盘点「发送剪贴板文本」时剪贴板里没文本——这是一条**固定**日志事件名，不是内容：
/// 剪贴板里那句话永远不许进日志（spec §3.1 第一条纪律）。
pub const CLIPBOARD_EMPTY: &str = "桌面剪贴板是空的";

/// 托盘悬停 tooltip。
pub const TRAY_TOOLTIP: &str = "oschat";

/// 发件方在通知里怎么称呼：显示名为空（改名没填、或库里就是空串）时不许出现「空白标题」，
/// 那在通知中心看着就像 app 坏了。
pub const NOTIFY_FALLBACK_SENDER: &str = "对端设备";

/// 桌面通知的标题与正文（M4g spec §5）。文案单源在这里，两处发射点共用一份——
/// 「一条都不能漏」那条纪律（M4e 只改了一个平面）靠的是**表只有一张**，不是靠调用点自觉。
pub fn notify_copy(from_display: &str, kind: &str, file_name: Option<&str>) -> (String, String) {
    let title = if from_display.trim().is_empty() {
        NOTIFY_FALLBACK_SENDER.to_string()
    } else {
        from_display.to_string()
    };
    let body = match kind {
        "text" => crate::platform::MSG_NOTIFY_BODY.to_string(),
        "file" => match file_name {
            Some(name) if !name.trim().is_empty() => format!("发来了文件 {name}"),
            _ => "发来了一个文件".to_string(),
        },
        other => format!("发来了一个 {other} 条目"),
    };
    (title, body)
}

/// 自启开关的成败判据（M4g spec §6）：**读回真值而不是回声**。
///
/// `requested` 是用户点的那一下，`readback` 是登记动作之后系统那边的当下状态
/// （`None` = 连读都读不到）。只有两者一致才算成——`autolaunch().enable()` 不报错
/// 并不等于 plist 落盘了：macOS 那条路要往 `~/Library/LaunchAgents` 写文件，权限、磁盘，
/// 以及用户自己删掉那个 plist 都能让它「命令成功、系统没变」。
/// 这里红一声，界面上那行开关就不会假装是「已开启」。
pub fn autostart_outcome(requested: bool, readback: Option<bool>) -> Result<bool, String> {
    let want = if requested { "开启" } else { "关闭" };
    match readback {
        Some(actual) if actual == requested => Ok(actual),
        Some(actual) => Err(format!(
            "自启{want}没有落账：系统那边读回来的是「{}」。这一行开关不按你点的显示。",
            if actual { "开启" } else { "关闭" }
        )),
        None => Err(format!(
            "自启{want}之后读不回系统状态：无法确认登记是否生效（macOS 看 ~/Library/LaunchAgents/oschat.plist 在不在）。"
        )),
    }
}

/// Android 这一侧不提供自启（`tauri-plugin-autostart` 只在桌面依赖段，spec §2）。
/// 命令照样要编译得过——`invoke_handler` 那份名单是两条平台链共用的。
pub const AUTOSTART_DESKTOP_ONLY: &str = "这台设备不提供开机自启";

// —— M4h §3.1：深链与「打开方式」的语法。`url` 类型用 tauri 自己re-export 的那一份
// （tauri-2.12.3/src/lib.rs:92 `pub use url::Url`），所以 `RunEvent::Opened` 的 `urls` 能直接喂进来，
// 本仓不必为它新增一条直接依赖。

/// 本档认领的深链 scheme。`crates/app/Info.plist` 的 `CFBundleURLSchemes` 必须与此**逐字同**
/// （离线判据 §5.2 比的就是这两个字）。
pub const INTAKE_SCHEME: &str = "oschat";

/// 接入面**没收下**这一发时打的固定事件名（spec §3.1 表的最后一行：其它 scheme / host /
/// 解析失败 → `Ignore`，「只打固定事件名」）。
///
/// 两个讲究都刻意的：
/// - 里面不许有可插值的位置（单测 `fixed_intake_log_names_cannot_carry_content` 钉这一条）——
///   `oschat://send?text=…` 的那串文本可能就是用户刚复制的密码，URL 的任何片段都不能进日志。
/// - 它是这一支在日志里**唯一**的痕迹：交付门对内容一个字都不打，所以 U117 那句
///   「界面无变化 + 日志里只有固定事件名」的日志半截全靠这一条；静默 return 的话，
///   「被拒绝」和「深链根本没进来」读起来是同一份空白。
pub const INTAKE_IGNORED: &str = "接入面没收下这一发";

/// 一条要发出去的文件。`path` 是这台机器上的绝对路径，`name`/`size` 是给弹层看的展示值。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct IntakeFile {
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// 一次外部接入判出来的结果：一串 `RunEvent::Opened` 的 URL，或托盘那一发的剪贴板文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intake {
    /// 不是我们的形状——不交付内容，只在日志里留一条 `INTAKE_IGNORED` 固定事件名。
    Ignore,
    /// 只唤窗，不产生内容。
    Reveal,
    Payload {
        text: Option<String>,
        files: Vec<IntakeFile>,
    },
}

impl Intake {
    /// 出界给前端的 JSON。形状必须正好是前端 `normalizeShare`（state.js:336）认的那一份：
    /// `{text, files:[{path,name,size}]}`，`text` 缺时是 null，不是键缺失——前端按 `typeof` 判。
    pub fn share_json(&self) -> Option<serde_json::Value> {
        #[derive(serde::Serialize)]
        struct Share<'a> {
            text: Option<&'a str>,
            files: &'a [IntakeFile],
        }
        match self {
            Intake::Payload { text, files } => serde_json::to_value(Share {
                text: text.as_deref(),
                files,
            })
            .ok(),
            _ => None,
        }
    }
}

fn non_blank(s: &str) -> Option<String> {
    (!s.trim().is_empty()).then(|| s.to_string())
}

/// 路径 → 一条可发的文件：**普通文件 + 读得到 metadata**，否则整条丢（不半成品入弹层）。
/// 非 UTF-8 的路径也丢：这个字符串要原样交给发送路径，lossy 之后的路径是找不到文件的。
fn intake_file_of(path: &str) -> Option<IntakeFile> {
    let p = std::path::Path::new(path);
    let meta = std::fs::metadata(p).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(IntakeFile {
        path: p.to_str()?.to_string(),
        name: p.file_name()?.to_str()?.to_string(),
        size: meta.len(),
    })
}

/// `oschat://` 那一支。语法只认 host：`send` 带内容、`open` 与空 host 只唤窗；
/// 路径段（`oschat://send/x`）不在 §3.1 的表里 ⇒ Ignore，不猜。
fn oschat_intake(u: &tauri::Url) -> Intake {
    if !u.path().chars().all(|c| c == '/') {
        return Intake::Ignore;
    }
    match u.host_str().unwrap_or("").to_ascii_lowercase().as_str() {
        "send" => send_intake(u),
        "open" | "" => Intake::Reveal,
        _ => Intake::Ignore,
    }
}

/// `oschat://send?text=…&path=…`。查询串按 `application/x-www-form-urlencoded` 解
/// （`Url::query_pairs`），与浏览器 `URLSearchParams.get()` 同口径：`+` 是空格、`%2B` 是字面加号。
/// 两端读法不一致的话，同一条深链在发起方和收端会显示成两段不同的内容。
fn send_intake(u: &tauri::Url) -> Intake {
    let mut text: Option<String> = None;
    let mut files: Vec<IntakeFile> = Vec::new();
    for (key, value) in u.query_pairs() {
        match key.as_ref() {
            "text" => {
                if text.is_none() {
                    text = non_blank(&value);
                }
            }
            "path" => files.extend(intake_file_of(&value)),
            _ => {}
        }
    }
    if text.is_none() && files.is_empty() {
        Intake::Ignore
    } else {
        Intake::Payload { text, files }
    }
}

/// Finder「打开方式」与拖到 Dock 图标那一条：`file://` 由 `to_file_path()` 解百分号，
/// 带 host 的 `file://server/share` 在这条路上拿不到本地路径 ⇒ Ignore。
fn file_intake(u: &tauri::Url) -> Intake {
    let local = u
        .to_file_path()
        .ok()
        .and_then(|p| p.to_str().map(str::to_string));
    match local.as_deref().and_then(intake_file_of) {
        Some(f) => Intake::Payload {
            text: None,
            files: vec![f],
        },
        None => Intake::Ignore,
    }
}

pub fn intake_from_url(u: &tauri::Url) -> Intake {
    match u.scheme() {
        INTAKE_SCHEME => oschat_intake(u),
        "file" => file_intake(u),
        _ => Intake::Ignore,
    }
}

/// 托盘「发送剪贴板文本」那一发的判据（M4h §3.4）。
/// 剪贴板里没有文本（`None`）或全是空白 ⇒ `Reveal`：只唤窗，界面上不出现一张空弹层，
/// 调用点另外打一条 `CLIPBOARD_EMPTY` 的固定事件名。
/// 有文本 ⇒ **原样**交出，不 trim：内容本身要保真（用户复制的缩进、结尾换行都是内容），
/// 「空白算不算内容」已经在这条判据里判掉了。
pub fn clipboard_intake(text: Option<&str>) -> Intake {
    match text.and_then(non_blank) {
        Some(t) => Intake::Payload {
            text: Some(t),
            files: Vec::new(),
        },
        None => Intake::Reveal,
    }
}

/// 一次 `Opened` 给多条 URL（Finder 多选「打开方式」）→ **合并成一条**，弹层只弹一次。
/// 文本取第一条非空，文件按 URL 顺序排；`Payload` 盖过 `Reveal`（两者本来都要唤窗，§3.2）。
/// 空数组是合法输入：tao 用 `flat_map` 丢掉了 parse 失败的 URL，全丢光也照样分发（§2.1）。
pub fn intake_from_urls(urls: &[tauri::Url]) -> Intake {
    let mut text: Option<String> = None;
    let mut files: Vec<IntakeFile> = Vec::new();
    let mut reveal = false;
    for u in urls {
        match intake_from_url(u) {
            Intake::Ignore => {}
            Intake::Reveal => reveal = true,
            Intake::Payload {
                text: t,
                files: f,
            } => {
                if text.is_none() {
                    text = t;
                }
                files.extend(f);
            }
        }
    }
    if text.is_none() && files.is_empty() {
        if reveal {
            Intake::Reveal
        } else {
            Intake::Ignore
        }
    } else {
        Intake::Payload { text, files }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_on_close_only_for_main_window() {
        assert!(hides_on_close(MAIN_WINDOW));
        assert!(hides_on_close("main"));
        assert!(!hides_on_close("share-sheet"));
        assert!(!hides_on_close(""));
    }

    #[test]
    fn reopen_reveals_only_when_nothing_visible() {
        assert!(reveals_on_reopen(false));
        assert!(!reveals_on_reopen(true));
    }

    #[test]
    fn tray_menu_ids_dispatch() {
        assert_eq!(tray_action(TRAY_OPEN_ID), TrayAction::ShowWindow);
        assert_eq!(tray_action(TRAY_QUIT_ID), TrayAction::Quit);
        assert_eq!(tray_action("oschat-tray-about"), TrayAction::Ignore);
        assert_eq!(tray_action(""), TrayAction::Ignore);
    }

    #[test]
    fn tray_menu_entries_are_all_dispatchable() {
        let items = tray_menu_items();
        assert_eq!(items[0].0, TRAY_OPEN_ID, "「打开」必须排在最上面");
        assert_eq!(
            items[items.len() - 1].0,
            TRAY_QUIT_ID,
            "「退出」必须排在最后一条——macOS 菜单的通用形状"
        );
        for (id, label) in items {
            assert!(!label.trim().is_empty(), "菜单项 {id} 不许空白文案");
            assert_ne!(tray_action(id), TrayAction::Ignore, "菜单里有 {id} 但分发不认——点了没反应");
        }
        assert_eq!(TRAY_TOOLTIP.trim(), "oschat", "托盘悬停名字不许空");
    }

    // —— M4h §3.1/§3.4：深链语法与托盘剪贴板项 ——

    fn url_of(raw: &str) -> tauri::Url {
        tauri::Url::parse(raw).expect("测试里的 URL 必须能 parse")
    }

    fn temp_file(tag: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "oschat-m4h-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::UNIX_EPOCH
                .elapsed()
                .map(|e| e.subsec_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, bytes).expect("测试临时文件必须写得上");
        path
    }

    fn path_param(path: &std::path::Path) -> String {
        // `path=` 是查询参数，取值按 form-urlencoded 解 ⇒ 空格要写成 %20 而不是 +。
        path.to_string_lossy().replace(' ', "%20")
    }

    #[test]
    fn intake_text_from_query_is_percent_decoded() {
        assert_eq!(
            intake_from_urls(&[url_of("oschat://send?text=%E4%BD%A0%E5%A5%BD%20a%2Bb")]),
            Intake::Payload {
                text: Some("你好 a+b".to_string()),
                files: vec![],
            },
            "深链文本要按查询参数规则解码；%2B 解出来是字面 +，不该再被当成分隔符"
        );
    }

    #[test]
    fn intake_text_plus_sign_is_a_space_like_browsers_read_it() {
        // `query_pairs` 走 application/x-www-form-urlencoded ⇒ `+` 是空格，与浏览器
        // URLSearchParams.get() 同口径。两端口径不一致会让同一条深链在两边显示成不同内容。
        assert_eq!(
            intake_from_urls(&[url_of("oschat://send?text=a+b")]),
            Intake::Payload {
                text: Some("a b".to_string()),
                files: vec![],
            }
        );
    }

    #[test]
    fn intake_oschat_open_only_reveals() {
        assert_eq!(intake_from_urls(&[url_of("oschat://open")]), Intake::Reveal);
        assert_eq!(
            intake_from_urls(&[url_of("oschat://open?text=ignored")]),
            Intake::Reveal,
            "`open` 的查询串不解释：唤窗这一发不产生内容"
        );
        assert_eq!(intake_from_urls(&[url_of("oschat://")]), Intake::Reveal);
        assert_eq!(intake_from_urls(&[url_of("oschat:///")]), Intake::Reveal);
    }

    #[test]
    fn intake_rejects_every_shape_it_does_not_own() {
        for raw in [
            "http://example.com/oschat?text=x",
            "https://oschat/send?text=x",
            "oschat://send",
            "oschat://send?text=",
            "oschat://send?body=hello",
            "oschat://nosuch?text=x",
            "mailto:someone@example.com",
        ] {
            // 解析失败的串（`"not a url at all"` 那一类）到不了这里：tao 在 `flat_map` 里就丢掉了（§2.1）。
            assert_eq!(
                intake_from_urls(&[url_of(raw)]),
                Intake::Ignore,
                "{raw} 不该被解释成任何一发"
            );
        }
    }

    #[test]
    fn intake_blank_text_is_not_content() {
        // 与托盘剪贴板同一条判据：全空白 = 没有内容，不产生一张空白弹层。
        assert_eq!(
            intake_from_urls(&[url_of("oschat://send?text=%20%20")]),
            Intake::Ignore
        );
    }

    #[test]
    fn intake_file_url_delivers_a_real_file() {
        let path = temp_file("ok", b"12345");
        let got = intake_from_urls(&[url_of(&format!("file://{}", path_param(&path)))]);
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(
            got,
            Intake::Payload {
                text: None,
                files: vec![IntakeFile {
                    path: path.to_string_lossy().to_string(),
                    name,
                    size: 5,
                }],
            },
            "「打开方式」那一条要给真名字与真字节数"
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn intake_path_query_must_name_a_regular_file() {
        let dir = std::env::temp_dir();
        let missing = dir.join(format!("oschat-m4h-missing-{}", std::process::id()));
        for path in [dir.as_path(), missing.as_path()] {
            assert_eq!(
                intake_from_urls(&[url_of(&format!("oschat://send?path={}", path_param(path)))]),
                Intake::Ignore,
                "{path:?} 不是普通文件 ⇒ 不半成品入弹层"
            );
        }
    }

    #[test]
    fn intake_text_and_path_share_one_payload() {
        let path = temp_file("both", b"abc");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(
            intake_from_urls(&[url_of(&format!(
                "oschat://send?text=hi&path={}",
                path_param(&path)
            ))]),
            Intake::Payload {
                text: Some("hi".to_string()),
                files: vec![IntakeFile {
                    path: path.to_string_lossy().to_string(),
                    name,
                    size: 3,
                }],
            }
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn intake_merges_multi_selection_into_one_payload() {
        // Finder 多选「打开方式」会给一串 URL；弹层只能弹一次。
        let a = temp_file("m1", b"aa");
        let b = temp_file("m2", b"bbb");
        let got = intake_from_urls(&[
            url_of(&format!("oschat://send?text=first&path={}", path_param(&a))),
            url_of(&format!("file://{}", path_param(&b))),
            url_of("oschat://send?text=second"),
            url_of("http://example.com/"),
        ]);
        let Intake::Payload { text, files } = &got else {
            panic!("多选要合成一条 payload，实得 {got:?}");
        };
        assert_eq!(text.as_deref(), Some("first"), "文本取第一条非空");
        assert_eq!(files.len(), 2, "两条文件都要在，顺序照 URL 顺序");
        assert_eq!(files[0].size, 2);
        assert_eq!(files[1].size, 3);
        assert_eq!(
            got,
            Intake::Payload {
                text: Some("first".to_string()),
                files: vec![
                    IntakeFile {
                        path: a.to_string_lossy().to_string(),
                        name: a.file_name().unwrap().to_string_lossy().to_string(),
                        size: 2,
                    },
                    IntakeFile {
                        path: b.to_string_lossy().to_string(),
                        name: b.file_name().unwrap().to_string_lossy().to_string(),
                        size: 3,
                    },
                ],
            }
        );
        std::fs::remove_file(&a).ok();
        std::fs::remove_file(&b).ok();
    }

    #[test]
    fn intake_empty_url_list_is_ignored() {
        // tao 用 flat_map 丢掉了 parse 失败的 URL，全丢光也照样分发空数组（spec §2.1）——
        // 空数组既不写槽也不发事件。
        assert_eq!(intake_from_urls(&[]), Intake::Ignore);
    }

    #[test]
    fn intake_json_matches_the_frontend_share_shape() {
        // 前端 normalizeShare 认的是 {text, files:[{path,name,size}]}（state.js:336）。
        // 这条断言把「Rust 出界的键名」钉在前端读的那几个字上。
        let v = Intake::Payload {
            text: Some("hi".to_string()),
            files: vec![IntakeFile {
                path: "/tmp/a".to_string(),
                name: "a".to_string(),
                size: 7,
            }],
        }
        .share_json()
        .expect("有内容的 payload 要有 JSON");
        assert_eq!(v["text"], "hi");
        assert_eq!(v["files"][0]["path"], "/tmp/a");
        assert_eq!(v["files"][0]["name"], "a");
        assert_eq!(v["files"][0]["size"], 7);
        assert!(Intake::Reveal.share_json().is_none());
        assert!(Intake::Ignore.share_json().is_none());
    }

    #[test]
    fn tray_clipboard_item_is_the_middle_one() {
        let items = tray_menu_items();
        assert_eq!(items.len(), 3, "M4h §3.4：托盘三项");
        assert_eq!(items[1].0, TRAY_CLIPBOARD_ID);
        assert_eq!(tray_action(TRAY_CLIPBOARD_ID), TrayAction::Clipboard);
        assert_eq!(items[1].1, "发送剪贴板文本到 oschat");
    }

    #[test]
    fn clipboard_intake_keeps_the_text_verbatim() {
        // 判空用 trim，交付用原样：用户复制的缩进与结尾换行是内容，不是空白噪声。
        assert_eq!(
            clipboard_intake(Some("  你好 \n")),
            Intake::Payload {
                text: Some("  你好 \n".to_string()),
                files: vec![],
            }
        );
    }

    #[test]
    fn clipboard_intake_has_nothing_to_send() {
        for blank in [None, Some(""), Some("   "), Some("\n\t")] {
            assert_eq!(
                clipboard_intake(blank),
                Intake::Reveal,
                "{blank:?} 不算内容：只唤窗，不产生空弹层"
            );
        }
    }

    #[test]
    fn clipboard_empty_phrase_is_a_fixed_line() {
        // 这条是日志事件名，不是内容：剪贴板里那句话永远不许进日志（spec §3.1 第一条纪律）。
        assert!(!CLIPBOARD_EMPTY.trim().is_empty());
        assert!(
            CLIPBOARD_EMPTY.contains("剪贴板"),
            "人话要让人看懂是哪一格空了：{CLIPBOARD_EMPTY}"
        );
    }

    #[test]
    fn fixed_intake_log_names_cannot_carry_content() {
        // 两条接入面的日志都是**固定**事件名：调用点走 `warn!("{}", 常量)`，所以「这一行里会不会
        // 出现 URL 片段 / 剪贴板文本」只取决于常量本身有没有可插值的位置。没有 `{}` 就没有内容可插——
        // 这把 §3.1 第一条纪律（分享内容不进日志）从注释变成一条读数（U119 的静态那一半）。
        for phrase in [INTAKE_IGNORED, CLIPBOARD_EMPTY] {
            assert!(
                !phrase.contains('{'),
                "固定事件名里不许有插值位，否则日志会带进内容：{phrase}"
            );
        }
        assert!(
            INTAKE_IGNORED.contains("接入"),
            "人话要让人看懂是哪一面没收下这一发：{INTAKE_IGNORED}"
        );
    }

    #[test]
    fn notify_copy_uses_the_android_message_phrase_for_text() {
        assert_eq!(
            notify_copy("U87", "text", None),
            ("U87".to_string(), crate::platform::MSG_NOTIFY_BODY.to_string())
        );
    }

    #[test]
    fn notify_copy_names_the_file() {
        assert_eq!(
            notify_copy("U87", "file", Some("票.pdf")),
            ("U87".to_string(), "发来了文件 票.pdf".to_string())
        );
        // file_name 为空串的条目不该拼出「发来了文件 」这种半截话。
        assert_eq!(
            notify_copy("U87", "file", None),
            ("U87".to_string(), "发来了一个文件".to_string())
        );
    }

    #[test]
    fn notify_copy_does_not_hide_unknown_kind() {
        // spec §7：未知 kind 不隐藏不报错——原文进正文，用户看得见。
        assert_eq!(
            notify_copy("U87", "audio", None),
            ("U87".to_string(), "发来了一个 audio 条目".to_string())
        );
    }

    #[test]
    fn notify_copy_falls_back_when_sender_blank() {
        assert_eq!(
            notify_copy("  ", "text", None).0,
            NOTIFY_FALLBACK_SENDER.to_string()
        );
    }

    #[test]
    fn autostart_outcome_accepts_only_a_matching_readback() {
        assert_eq!(autostart_outcome(true, Some(true)), Ok(true));
        assert_eq!(autostart_outcome(false, Some(false)), Ok(false));
    }

    #[test]
    fn autostart_outcome_is_red_when_system_disagrees() {
        // 回声防护：enable() 没报错不等于 plist 落盘了——读回来不是点的那个值就照实红。
        let e = autostart_outcome(true, Some(false)).unwrap_err();
        assert!(e.contains("开启"), "{e}");
        assert!(e.contains("关闭"), "{e}");
        assert!(!e.contains("已开启"), "{e}");
        assert!(autostart_outcome(false, Some(true)).is_err(), "反向不一致同样要红");
    }

    #[test]
    fn autostart_outcome_is_red_when_readback_fails() {
        // 读不回来同样不许绿：这一格是「不知道系统状态」，不是「状态是关」。
        let e = autostart_outcome(true, None).unwrap_err();
        assert!(e.contains("读不回"), "{e}");
        // 指路的文件名必须与系统真落盘那份同字。名字不是常量：auto-launch 写的是
        // `~/Library/LaunchAgents/{app_name}.plist`，`app_name` 取 `app.package_info().name`
        // = tauri.conf.json 的 `productName`（M4i §21.3 实测过一回落错文件的代价）⇒ 从产物配置推，别硬写。
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let plist = format!("{}.plist", conf["productName"].as_str().unwrap());
        assert!(e.contains(&plist), "文案指的文件名应为 {plist}，实际 {e}");
    }
}
