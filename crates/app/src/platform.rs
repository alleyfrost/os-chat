//! M3b 平台面（spec §3/§4）：Android 的后台存活前台服务与消息通知。
//!
//! 为什么不是官方 notification 插件：spec §2 路线 B——它无条件带进 `RECEIVE_BOOT_COMPLETED`
//! 与 `WAKE_LOCK` 两条我们不用的权限，还要补一张 drawable 才不是状态栏一个系统「ℹ️」。
//! Rust→Kotlin 走 `PluginHandle::run_mobile_plugin_async`：异步变体；同步版内部是**没有超时**的
//! `rx.recv()`（官方 dialog 插件因此把每次调用塞进 `std::thread::spawn`），泵与 setup 线程都不许被它堵住。

use tauri::AppHandle;

#[cfg(target_os = "android")]
use serde::Serialize;
#[cfg(target_os = "android")]
use tauri::Manager;

use crate::dto::InboxDto;

/// 新消息通知的正文。用户可见文案在 Rust 侧一张表里（同 `SAVE_NOT_ON_ANDROID` / `LAN_NOT_READY` 的先例），
/// 前端与 Kotlin 都不建第二张表——所以这句随载荷发过去（裁决 R-1）。
pub const MSG_NOTIFY_BODY: &str = "发来了一条消息";

/// Kotlin 侧 `com.oschat.app.PlatformPlugin` 的 Rust 句柄。它承担两条命令与两个渠道（spec §3/§4）。
#[cfg(target_os = "android")]
#[derive(Clone)]
struct Platform(tauri::plugin::PluginHandle<tauri::Wry>);

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct KeepAliveArgs {
    on: bool,
}

/// 插件本体：`setup` 里注册 Kotlin 类并把句柄 manage 进去——注册失败就是插件起不来，
/// 只把 Err 交给 tauri（它记自己的日志），我们不在这里吞。
/// 名字 `"keepalive"` 是 `PluginManager.runCommand` 的查找键，与 Kotlin 类名解耦。
#[cfg(target_os = "android")]
pub fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("keepalive")
        .setup(|app, api| {
            app.manage(Platform(
                api.register_android_plugin("com.oschat.app", "PlatformPlugin")?,
            ));
            Ok(())
        })
        .build()
}

/// 服务开关的唯一判据（spec §3 调用点的表，纯函数便于钉测）：已入圈**且**上一轮装配没有错误。
/// 「未入网」走 `error: None` 那一格——它由 `has_hub == false` 判掉，不是错误态。
pub fn keep_alive_desired(has_hub: bool, error: &Option<String>) -> bool {
    has_hub && error.is_none()
}

/// `notifyMessage` 的载荷：**只有**发方显示名与固定正文。消息正文、文件名、大小、时间一律不进（spec §4）。
pub fn notify_payload(from_display: &str) -> serde_json::Value {
    serde_json::json!({ "title": from_display, "body": MSG_NOTIFY_BODY })
}

/// 开或关前台服务（spec §3）。**绝不**在调用线程等 Kotlin——那是条没有超时的 `rx.recv()`，
/// 泵线程被堵住就等于那条收件路永久停。失败只留固定人话（不带异常原文，spec §8）。
#[cfg(target_os = "android")]
pub fn set_keep_alive(handle: &AppHandle, on: bool) {
    let Some(platform) = handle.try_state::<Platform>() else {
        tracing::warn!("keepalive 插件未注册");
        return;
    };
    let platform = platform.inner().clone();
    tauri::async_runtime::spawn(async move {
        let args = KeepAliveArgs { on };
        if let Err(_e) = platform
            .0
            .run_mobile_plugin_async::<serde_json::Value>("setKeepAlive", args)
            .await
        {
            tracing::warn!("前台服务未起来");
        }
    });
}

#[cfg(not(target_os = "android"))]
pub fn set_keep_alive(_handle: &AppHandle, _on: bool) {}

/// 新消息上通知栏（spec §4）。title = 发方显示名、body = `MSG_NOTIFY_BODY`，其余一概不发过去。
#[cfg(target_os = "android")]
pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {
    let Some(platform) = handle.try_state::<Platform>() else {
        tracing::warn!("keepalive 插件未注册");
        return;
    };
    let platform = platform.inner().clone();
    let payload = notify_payload(&dto.from_display);
    tauri::async_runtime::spawn(async move {
        if let Err(_e) = platform
            .0
            .run_mobile_plugin_async::<serde_json::Value>("notifyMessage", payload)
            .await
        {
            tracing::warn!("消息通知未起来");
        }
    });
}

#[cfg(not(target_os = "android"))]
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
