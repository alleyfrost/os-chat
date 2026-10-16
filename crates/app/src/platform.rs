//! M3b 平台面（spec §3/§4）：Android 的后台存活前台服务与消息通知。
//!
//! 为什么不是官方 notification 插件：spec §2 路线 B——它无条件带进 `RECEIVE_BOOT_COMPLETED`
//! 与 `WAKE_LOCK` 两条我们不用的权限，还要补一张 drawable 才不是状态栏一个系统「ℹ️」。
//! Rust→Kotlin 走 `PluginHandle::run_mobile_plugin_async`：异步变体；同步版内部是**没有超时**的
//! `rx.recv()`（官方 dialog 插件因此把每次调用塞进 `std::thread::spawn`），泵与 setup 线程都不许被它堵住。

use std::path::Path;

use tauri::AppHandle;

use serde::Serialize;
#[cfg(target_os = "android")]
use tauri::Manager;

use crate::dto::InboxDto;

/// 新消息通知的正文。用户可见文案在 Rust 侧一张表里（同 `SAVE_TO_DESKTOP_ONLY` / `LAN_NOT_READY` 的先例），
/// 前端与 Kotlin 都不建第二张表——所以这句随载荷发过去（裁决 R-1）。
pub const MSG_NOTIFY_BODY: &str = "发来了一条消息";

/// 另存出向的四句人话（spec §5.1 的文案单源）。Kotlin 只回 `SaveRules` 那两个拼法，
/// 表在这里——上屏的永远是这一份，不是任何上游文本。
pub const SAVE_MEDIA_DOWNLOADS: &str = "已存到系统「下载」";
pub const SAVE_MEDIA_APP_DIR: &str = "已存到 oschat 的应用目录";
pub const SAVE_MEDIA_FAILED: &str = "手机拒绝了这次保存——请重试，或先在收件箱里删除这条";
pub const SAVE_MEDIA_NO_DIALOG: &str = "桌面端请用「另存到…」的保存面板";

/// placement 字面值 → 成品句的唯一查表。不在表上的一律 None（调用方据此判失败）。
pub fn save_media_copy(placement: &str) -> Option<&'static str> {
    match placement {
        "downloads" => Some(SAVE_MEDIA_DOWNLOADS),
        "app_dir" => Some(SAVE_MEDIA_APP_DIR),
        _ => None,
    }
}

/// Kotlin 侧 `com.oschat.app.PlatformPlugin` 的 Rust 句柄。它承担两条命令与两个渠道（spec §3/§4）。
#[cfg(target_os = "android")]
#[derive(Clone)]
struct Platform(tauri::plugin::PluginHandle<tauri::Wry>);

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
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

#[derive(Serialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct SaveToMediaArgs {
    src: String,
    name: String,
}

/// 把收件里的文件存到手机的公开位置（spec §5.1）。**同步等回包**——这是用户点击触发的一次动作，
/// 不在任何泵线程上；调用方（IPC 命令）本来就跑在 `async_runtime` 上。
/// Kotlin 失败回空对象（地基读数 6：org.json 的 `put(key, null)` 是删键），所以 `get` 拿不到就是没存成。
#[cfg(target_os = "android")]
pub async fn save_to_media(handle: &AppHandle, src: &Path, name: &str) -> Result<String, String> {
    let Some(platform) = handle.try_state::<Platform>() else {
        tracing::warn!("keepalive 插件未注册");
        return Err(SAVE_MEDIA_FAILED.to_string());
    };
    let platform = platform.inner().clone();
    let args = SaveToMediaArgs {
        src: src.to_string_lossy().into_owned(),
        name: name.to_string(),
    };
    let resp = platform
        .0
        .run_mobile_plugin_async::<serde_json::Value>("saveToMedia", args)
        .await
        .map_err(|_e| {
            // 通道级失败（Kotlin 抛在 resolve 之前）：日志只有事件名，没有异常原文。
            tracing::warn!("saveToMedia 通道未回包");
            SAVE_MEDIA_FAILED.to_string()
        })?;
    let placement = resp.get("placement").and_then(|v| v.as_str()).unwrap_or("");
    save_media_copy(placement)
        .map(str::to_string)
        .ok_or_else(|| {
            tracing::warn!("saveToMedia 未给出可用 placement");
            SAVE_MEDIA_FAILED.to_string()
        })
}

/// 非 Android 没有这条路：`save_mode` 在那些平台上是 `dialog`，前端根本不会调这条命令。
/// 留着这个 stub 是为了让 `commands.rs` 不需要在自己的函数体里再写一次 cfg。
#[cfg(not(target_os = "android"))]
pub async fn save_to_media(_handle: &AppHandle, _src: &Path, _name: &str) -> Result<String, String> {
    Err(SAVE_MEDIA_NO_DIALOG.to_string())
}

/// Kotlin 侧 `com.oschat.app.SharePlugin` 的 Rust 句柄（spec §2.1 路线 B）。
/// 它与 `Platform` 是两个插件、两个类：一个管「我们往 Kotlin 发」（另存、前台、通知），
/// 一个管「Kotlin 往我们这里存」（分享到达）。合在一起会让注册失败的影响面变大。
#[cfg(target_os = "android")]
#[derive(Clone)]
struct Share(tauri::plugin::PluginHandle<tauri::Wry>);

/// 分享插件本体。identifier `oschat_share`（spec §3）只在 `register_android_plugin` 里出现一次。
#[cfg(target_os = "android")]
pub fn share_init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("oschat_share")
        .setup(|app, api| {
            app.manage(Share(
                api.register_android_plugin("com.oschat.app", "SharePlugin")?,
            ));
            Ok(())
        })
        .build()
}

/// 从 `takePendingShare` 的回包里取载荷。空对象 / null / `payload: null` 三种都判 None。
/// 不带 cfg——这条判据与平台无关，钉它的单测在桌面跑。（桌面的 `take_pending_share` stub 直接回 None：
/// 那边没有 Kotlin 槽可取，不是「也走这条判据」。）
pub fn extract_pending(resp: &serde_json::Value) -> Option<serde_json::Value> {
    let payload = resp.get("payload")?;
    if payload.is_null() {
        return None;
    }
    Some(payload.clone())
}

/// 启动完成时取一次挂起的分享（spec §3：一次性取用，不是轮询）。
/// 取到即清槽由 Kotlin 负责（`takePendingShare` 里那一行）。
#[cfg(target_os = "android")]
pub async fn take_pending_share(handle: &AppHandle) -> Option<serde_json::Value> {
    let Some(share) = handle.try_state::<Share>() else {
        tracing::warn!("oschat_share 插件未注册");
        return None;
    };
    let share = share.inner().clone();
    // 通道级失败（Kotlin 抛在 resolve 之前、插件未注册成功、方法名不匹配）只留固定事件名：
    // 与同模块 `save_to_media` 的口径一致——异常原文绝不进日志，但静默 `.ok()?` 吞掉更不许。
    let Ok(resp) = share
        .0
        .run_mobile_plugin_async::<serde_json::Value>("takePendingShare", serde_json::json!({}))
        .await
    else {
        tracing::warn!("takePendingShare 通道未回包");
        return None;
    };
    extract_pending(&resp)
}

/// 桌面没有这一发：分享入向是 Android 的 intent 语义，桌面既没有 `SharePlugin` 也没有挂起槽。
/// 留着这个 stub 是为了让 `commands.rs::pending_share` 不需要在自己的函数体里再写一次 cfg
/// （同下面那条 `save_to_media` 的 stub）。
#[cfg(not(target_os = "android"))]
pub async fn take_pending_share(_handle: &AppHandle) -> Option<serde_json::Value> {
    None
}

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

    /// §7.3(c)：`Invoke.parseArgs` 用的 Jackson 关掉了未知键报错
    /// （`tauri-2.12.3/.../plugin/PluginManager.kt:53-54` 的 `.disable(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES)`），
    /// 所以 Rust 侧一改键名，Kotlin 的 `var on: Boolean = false` 就**静默**停在 false——服务被关掉，两边都不报错。
    /// 唯一的防线是把线上字节钉死：这一条断言的是**序列化结果**，不是结构体形状。
    #[test]
    fn keep_alive_args_wire_key_is_exactly_on() {
        assert_eq!(
            serde_json::to_vec(&KeepAliveArgs { on: true }).unwrap(),
            br#"{"on":true}"#,
            "on 这个键名是 Rust↔Kotlin 的唯一接头，改名必须同时改 Kotlin 并让这条测试红"
        );
        assert_eq!(
            serde_json::to_vec(&KeepAliveArgs { on: false }).unwrap(),
            br#"{"on":false}"#
        );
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
            "body 钉字面：改文案必须显式改这条测试（同本模块 SAVE_MEDIA_* 的常量表纪律）"
        );
    }

    /// placement 字面值 ↔ 成品句的唯一一张表（spec §5.1）。Kotlin 的 SaveRules 只可能回这两个
    /// 拼法；其余一律 None → 调用方拿「手机拒绝了」那句——空对象、错拼、大小写不同都算「没存成」。
    #[test]
    fn save_media_copy_table_is_the_two_placements_only() {
        assert_eq!(save_media_copy("downloads"), Some(SAVE_MEDIA_DOWNLOADS));
        assert_eq!(save_media_copy("app_dir"), Some(SAVE_MEDIA_APP_DIR));
        for bad in ["", "Downloads", "downloads/", "app-dir", "unknown"] {
            assert_eq!(save_media_copy(bad), None, "「{bad}」不在表上");
        }
    }

    #[test]
    fn save_media_strings_are_distinct_and_carry_no_path_shape() {
        let all = [
            SAVE_MEDIA_DOWNLOADS,
            SAVE_MEDIA_APP_DIR,
            SAVE_MEDIA_FAILED,
            SAVE_MEDIA_NO_DIALOG,
        ];
        // 两两比对（上三角，不拿某句和它自己比——四句必须互不相同）。
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert_ne!(all[i], all[j], "第 {i} 句与第 {j} 句不该同文");
            }
            // 文案里不出现路径分隔符与异常原文的形状（spec §9：上屏的只有固定中文）。
            assert!(
                !all[i].contains('/') && !all[i].contains(':'),
                "文案不该带路径: {}",
                all[i]
            );
        }
    }

    /// Kotlin 的空槽回包是 `{}`（org.json 的 `put(key, null)` 是删键，不是写 null——地基读数 6），
    /// 而「有载荷」回 `{"payload":{…}}`。这四种形状都必须判对：把空对象当成有货，
    /// 前端就会弹出一张空白的「要发给谁」。
    #[test]
    fn extract_pending_treats_every_empty_shape_as_none() {
        assert!(extract_pending(&serde_json::json!({})).is_none());
        assert!(extract_pending(&serde_json::Value::Null).is_none());
        assert!(extract_pending(&serde_json::json!({ "payload": null })).is_none());
        let got = extract_pending(&serde_json::json!({ "payload": { "text": "hi", "files": [] } }));
        let got = got.expect("有 payload 就必须取到");
        assert_eq!(got["text"].as_str(), Some("hi"));
        assert_eq!(got["files"].as_array().map(|a| a.len()), Some(0));
    }

    /// 跨语言边界的键名是协议：Kotlin `parseArgs` 关着 FAIL_ON_UNKNOWN_PROPERTIES，键拼错不报错，
    /// Jackson 只按字段名填——`lateinit` 拿不到值就在 resolve 之前抛，症状是无声失败。
    /// 这里钉**序列化字节**：键必须恰好是 `src`、`name`（与 Kotlin SaveToMediaArgs 同名），顺序是声明序。
    #[test]
    fn save_to_media_args_serializes_to_exact_src_name_keys() {
        let json = serde_json::to_string(&SaveToMediaArgs {
            src: "/a/blobs/c/d.bin".into(),
            name: "d.bin".into(),
        })
        .unwrap();
        assert_eq!(json, r#"{"src":"/a/blobs/c/d.bin","name":"d.bin"}"#);
    }
}
