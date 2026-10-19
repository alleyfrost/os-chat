//! 桌面常驻面（M4g spec §3–§6）的**判据与文案表**——这一层不碰 tauri 运行时，
//! 所以四张表都能在 `cargo test -p app --lib` 里判红绿；接线（隐藏窗、托盘、通知）在 lib.rs 的
//! 桌面 cfg 分支里，它只负责「按这里的判据办事」，判据本身不许写在那儿。

/// 托盘图标的 id（`TrayIconBuilder::with_id`）——也是「这个托盘是我们建的」唯一可读的证据。
pub const TRAY_ID: &str = "oschat-tray";
pub const TRAY_OPEN_ID: &str = "oschat-tray-open";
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
    Quit,
    /// 不是我们的 id（别的托盘、或将来加进来的菜单项）——什么都不做，不猜。
    Ignore,
}

pub fn tray_action(menu_id: &str) -> TrayAction {
    match menu_id {
        TRAY_OPEN_ID => TrayAction::ShowWindow,
        TRAY_QUIT_ID => TrayAction::Quit,
        _ => TrayAction::Ignore,
    }
}

/// 托盘右键菜单的条目：`(菜单项 id, 文案)`，数组顺序就是菜单顺序（「打开」在上）。
///
/// 表留在判据层而不是接线层，因为 id 与分发必须同源：菜单里出现一条 `tray_action` 认不出的 id，
/// 用户看到的就是**点了没反应**的菜单项——那种漂移在肉眼门上极难抓，单测一行钉得住。
pub fn tray_menu_items() -> [(&'static str, &'static str); 2] {
    [(TRAY_OPEN_ID, "打开 oschat"), (TRAY_QUIT_ID, "退出 oschat")]
}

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
        assert_eq!(items[0].0, TRAY_OPEN_ID, "「打开」必须排在「退出」上面");
        assert_eq!(items[1].0, TRAY_QUIT_ID);
        for (id, label) in items {
            assert!(!label.trim().is_empty(), "菜单项 {id} 不许空白文案");
            assert_ne!(tray_action(id), TrayAction::Ignore, "菜单里有 {id} 但分发不认——点了没反应");
        }
        assert_eq!(TRAY_TOOLTIP.trim(), "oschat", "托盘悬停名字不许空");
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
}
