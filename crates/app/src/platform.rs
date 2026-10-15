//! M3b 平台面（spec §3/§4）：Android 的后台存活前台服务与消息通知。
//!
//! 为什么不是官方 notification 插件：spec §2 路线 B——它无条件带进 `RECEIVE_BOOT_COMPLETED`
//! 与 `WAKE_LOCK` 两条我们不用的权限，还要补一张 drawable 才不是状态栏一个系统「ℹ️」。
//! Rust→Kotlin 走 `PluginHandle::run_mobile_plugin_async`：异步变体；同步版内部是**没有超时**的
//! `rx.recv()`（官方 dialog 插件因此把每次调用塞进 `std::thread::spawn`），泵与 setup 线程都不许被它堵住。

use tauri::AppHandle;

use crate::dto::InboxDto;

/// 新消息通知的正文。用户可见文案在 Rust 侧一张表里（同 `SAVE_NOT_ON_ANDROID` / `LAN_NOT_READY` 的先例），
/// 前端与 Kotlin 都不建第二张表——所以这句随载荷发过去（裁决 R-1）。
pub const MSG_NOTIFY_BODY: &str = "发来了一条消息";

/// 服务开关的唯一判据（spec §3 调用点的表，纯函数便于钉测）：已入圈**且**上一轮装配没有错误。
/// 「未入网」走 `error: None` 那一格——它由 `has_hub == false` 判掉，不是错误态。
pub fn keep_alive_desired(has_hub: bool, error: &Option<String>) -> bool {
    has_hub && error.is_none()
}

/// `notifyMessage` 的载荷：**只有**发方显示名与固定正文。消息正文、文件名、大小、时间一律不进（spec §4）。
pub fn notify_payload(from_display: &str) -> serde_json::Value {
    serde_json::json!({ "title": from_display, "body": MSG_NOTIFY_BODY })
}

/// 桌面侧空实现：调用点因此不写 `cfg` 噪声（Task 2 给 Android 版）。
pub fn set_keep_alive(_handle: &AppHandle, _on: bool) {}

/// 桌面侧空实现，理由同上。
pub fn notify_new_message(_handle: &AppHandle, _dto: &InboxDto) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_alive_desired_table() {
        let cases = [
            (true, None, true),
            (true, Some("装配失败".to_string()), false),
            (false, None, false),
            (false, Some("装配失败".to_string()), false),
        ];
        for (has_hub, error, want) in cases {
            assert_eq!(
                keep_alive_desired(has_hub, &error),
                want,
                "has_hub={has_hub} error={error:?}"
            );
        }
    }

    #[test]
    fn notify_payload_has_exactly_title_and_the_single_source_body() {
        let p = notify_payload("Studio");
        let obj = p.as_object().expect("载荷必须是对象");
        assert_eq!(obj.len(), 2, "载荷只有 title 与 body 两格，多一格就是漏内容");
        assert_eq!(obj["title"].as_str(), Some("Studio"), "title = 发方显示名，逐字");
        assert_eq!(
            obj["body"].as_str(),
            Some("发来了一条消息"),
            "body 钉字面：改文案必须显式改这条测试（同 SAVE_NOT_ON_ANDROID 的钉法）"
        );
    }
}
