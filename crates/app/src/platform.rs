//! M3b 平台面（spec §3/§4）：Android 的后台存活前台服务与消息通知。
//!
//! 为什么不是官方 notification 插件：spec §2 路线 B——它无条件带进 `RECEIVE_BOOT_COMPLETED`
//! 与 `WAKE_LOCK` 两条我们不用的权限，还要补一张 drawable 才不是状态栏一个系统「ℹ️」。
//! Rust→Kotlin 走 `PluginHandle::run_mobile_plugin_async`：异步变体；同步版内部是**没有超时**的
//! `rx.recv()`（官方 dialog 插件因此把每次调用塞进 `std::thread::spawn`），泵与 setup 线程都不许被它堵住。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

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

/// 收件横幅要播的那枚系统音的名字。
///
/// 单源放在这里是因为 `usernoted` 侧**只认名字**：`+[UNNotificationSound soundNamed:]` 在客户端
/// 把字符串原样存进 `_toneFileName`、不查任何目录（本机实测：`Glass` 存 `Glass`、`Glass.aiff` 存
/// `Glass.aiff`、空串存空串，而 `UNNotificationSound.defaultSound` 那枚的 `_toneFileName` 是 **nil**）
/// ⇒ 「空字符串就是默认音」不成立，`notify-rust` 也够不着 `defaultSound`（它只转 `sound_name`）。
/// 所以这里必须给一个**同名 `.aiff` 真在 `/System/Library/Sounds/` 下**的名字，由
/// `crates/app/tests/notify_backend.rs` 的 `the_requested_sound_exists_on_this_machine` 判这一点。
#[cfg(target_os = "macos")]
const NOTIFY_SOUND: &str = "Glass";

/// macOS 收件通知（M4g spec §5 + M4i 台账 §37）：正文只从 `desktop::notify_copy` 那张表来，
/// 两处发射点共用一份。
///
/// 这一发**不走插件**：插件的 builder `show()` 在它自己的 macOS 分支里又 spawn 了一发
/// （tauri-plugin-notification-2.7.0/src/desktop.rs:437），投递于是以**阻塞**方式跑在 tokio worker
/// 线程上；notify-rust 那层的 `send_blocking` 在非主线程分支里要读主线程**那一刻**是否在泵
/// （mac-usernotifications-0.3.1/src/lib.rs:232-233 那句 `is_waiting()`，一枚跨线程瞬时读），读到
/// false 就 `Err(MainThreadNotRunning)`、future 一次都不 poll ⇒ `addRequest` 从未发生。载体上 16 发
/// 里 12 发死在这一跳（§37.4：统一日志的 add 面与 `usernoted` 面各 0 行，同毫秒的库写与泵臂都在）。
/// 外层包 `handle.run_on_main_thread(…)` 修不到它——投递落在哪条线程由插件那次 spawn 决定
/// （§37.9(a) 已自证不成立）。`show_async()` 走的是 `un.send().await`
/// （notify-rust-4.18.2/src/macos/unusernotifications.rs:280），全程不进 `block_on_current`，
/// 而且把返回值交回我们手上——插件那一支是 `let _ =`。
///
/// 下面那条 warn 于是读得到投递结果，但它仍**不是成功侧证据**：每发一行的对照面是统一日志里
/// UN 客户端那具的投递行 + 自家 `inbox` 表，零重编可得（§31.2 与 §37.3；「桌面除了横幅没有第二具面」
/// 那句已被 §31 推翻，链路各段做什么见 §22.2）。
///
/// `notify_rust` 只在本 crate 的 macos 目标段里（Cargo.toml），所以 Linux/Windows 那一支留在下面
/// 的插件实现里——`_handle` 因此没被用上：UN 这条路不需要 AppHandle。
#[cfg(target_os = "macos")]
pub fn notify_new_message(_handle: &AppHandle, dto: &InboxDto) {
    let (title, body) = crate::desktop::notify_copy(&dto.from_display, &dto.kind, dto.file_name.as_deref());
    tauri::async_runtime::spawn(async move {
        let mut n = notify_rust::Notification::new();
        n.summary(&title);
        n.body(&body);
        n.sound_name(NOTIFY_SOUND);
        if let Err(e) = n.show_async().await {
            tracing::warn!("桌面通知未起来：{e}");
        }
    });
}

/// 非 macOS 桌面（Linux / Windows）仍走插件：`notify_rust` 不在那两个目标的依赖图上，
/// 而插件那条链在这里只是**没被 §37 那枚竞态命中**（`block_on_current` 是 macOS UN 后端独有的），
/// 不是已验证可用——本仓的桌面产物与真机判据都只在 macOS 上跑过。
#[cfg(all(not(target_os = "android"), not(target_os = "macos")))]
pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {
    use tauri_plugin_notification::NotificationExt;
    // `handle.notification()` 的前提是插件挂在桌面 builder 链上（lib.rs，M4g-T3 同一发）。
    let (title, body) = crate::desktop::notify_copy(&dto.from_display, &dto.kind, dto.file_name.as_deref());
    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = h
            .notification()
            .builder()
            .title(&title)
            .body(&body)
            .show()
        {
            tracing::warn!("桌面通知未起来：{e}");
        }
    });
}

/// macOS 换到 UN 后端之后，投递多了一道**系统授权**：`UNUserNotificationCenter` 在
/// `NotDetermined` 下根本不投递（NS 后端不吃这一步，所以换之前这条链从来不需要授权）。
/// 也没人替我们要——插件的 `request_permission` 在桌面上恒回 `Granted`、从不问
/// （tauri-plugin-notification-2.7.0/src/desktop.rs:197-199），notify-rust 只把 `request_auth`
/// 原样转出去、`show()` 里不会代问。所以这一发只能在装配时自己打一次。
///
/// `request_auth()` 内部把活派给它自己的 worker 线程再 await 一枚 oneshot，在 tauri 的
/// async_runtime 上等是安全的；但仍只在 spawn 里等——setup 阻塞 = 窗口不出来。
/// 授权是**一次性**的：系统记过之后再来问不回弹窗，只回当下的授权状态，所以每次启动打这一发是稳的。
#[cfg(target_os = "macos")]
pub fn request_notify_auth() {
    tauri::async_runtime::spawn(async move {
        match notify_rust::request_auth().await {
            Ok(true) => {}
            // 这一支只能说「系统答了 false」，不能说「有人点了否」：mac-usernotifications-0.3.1/src/auth.rs
            // 的 completion block 只把 `granted.as_bool()` 发回来，那块带进来的 NSError 只在 **crate 这一层**
            // 没往上送（M4i §26.8 载体现读：`granted=false, err.is_null=false`）。范围要说准：framework 侧那行
            // `Requested authorization [ didGrant: … hasError: … ]` 读得到「这一发带没带错」（§31.2a 三组
            // `hasError: 1`），但只给有没有、不给 NSError 的内容 ⇒ 成因仍分不出，改的是措辞不是判据。
            Ok(false) => {
                tracing::warn!("通知授权没拿到：分不出是系统已记过（去系统设置的通知里为 oschat 打开）还是授权请求本身出错——crate 只回 granted，NSError 没往上送")
            }
            Err(e) => tracing::warn!("通知授权请求没成：{e}"),
        }
    });
}

/// 桌面自启的**当下真值**（M4g spec §6）：读系统登记状态，不是读前端点过什么。
///
/// 读不回时返回 `false` 并记 warn——界面上那行开关本来就默认关，「读不到」与「没开」在这条
/// 命令的签名（`-> bool`）下合并成同一个显示。代价由 `autostart_apply` 的读回门兜：
/// 用户真去点那一下，系统认不认当场就有结论。
#[cfg(not(target_os = "android"))]
pub fn autostart_enabled(handle: &AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    // `autolaunch()` 内部是 `self.state::<AutoLaunchManager>()`——插件没挂在桌面 builder 链上会直接 panic，
    // 所以注册（lib.rs）与这两条命令必须同一次提交。
    match handle.autolaunch().is_enabled() {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("自启状态读不回，界面按「关」显示：{e}");
            false
        }
    }
}

/// 登记/注销开机自启，然后**读回系统那边的真值**再定成败（spec §6「读回真值而不是回声」）。
///
/// 登记动作本身报错不提前返回：它和「命令成功但系统没变」在这一层是同一件事——只要读回来的
/// 值不等于用户点的那一下就得红。人话单源在 `desktop::autostart_outcome`，这里只留日志原文。
#[cfg(not(target_os = "android"))]
pub fn autostart_apply(handle: &AppHandle, enabled: bool) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = handle.autolaunch();
    let action = if enabled { manager.enable() } else { manager.disable() };
    if let Err(e) = action {
        tracing::warn!("自启登记动作未回：{e}");
    }
    crate::desktop::autostart_outcome(enabled, manager.is_enabled().ok())
}

/// Android 不提供自启（那个 crate 不在 android 依赖图上，spec §2），但命令名单是两条链共用的。
/// 关的那一半照常回 `Ok(false)`：前端初始读一次，不该在手机上白白红一声。
#[cfg(target_os = "android")]
pub fn autostart_enabled(_handle: &AppHandle) -> bool {
    false
}

#[cfg(target_os = "android")]
pub fn autostart_apply(_handle: &AppHandle, enabled: bool) -> Result<bool, String> {
    if enabled {
        Err(crate::desktop::AUTOSTART_DESKTOP_ONLY.to_string())
    } else {
        Ok(false)
    }
}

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
/// 不带 cfg——这条判据与平台无关，钉它的单测在桌面跑。（桌面这一发**不经过**这里：M4h §3.2 的
/// `DESKTOP_SHARE` 槽存的就是 payload 本体，没有 Kotlin 那层 `{payload: …}` envelope 要剥。）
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

/// 桌面分享入向的挂起槽（M4h §3.2）：进程级 `static`，**不是 managed state**。
///
/// 为什么不能是 managed state：`RunEvent::Opened` 可以早于 `setup`。app 没在跑的时候点开一条深链，
/// LaunchServices 先把进程起来再把 URL 投进 `application:openURLs:`，那一刻 `AppHandle` 已经有了、
/// managed state 还是空的（tauri 2.12.3 在 `RunEvent::Ready` 才跑 setup，`app.rs:1442-1444`；
/// tao 0.37.1 的 callback 则在 run loop 起起来之前就装好了，`event_loop.rs:233-234`）。
/// 谁先谁后这一格本仓读不到 AppKit 的事实，所以不赌顺序：槽兜冷启动、事件兜热启动，两条都成立。
#[cfg(not(target_os = "android"))]
static DESKTOP_SHARE: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);

/// 写槽。覆盖语义 = 后写的那一发是最新意图；同一次 `Opened` 里的多条 URL 已经在
/// `desktop::intake_from_urls` 合并成一条了，所以这里不存在「挤掉第二条」。
#[cfg(not(target_os = "android"))]
pub fn stash_desktop_share(value: serde_json::Value) {
    let mut slot = DESKTOP_SHARE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *slot = Some(value);
}

/// 取即清：第二个人来取必须是 `None`，否则前端会弹同一发两次。
#[cfg(not(target_os = "android"))]
pub fn take_desktop_share() -> Option<serde_json::Value> {
    DESKTOP_SHARE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// 交付一次外部接入（M4h §3.2）——深链、Finder 打开方式、托盘剪贴板三个入口共用这一道门。
///
/// `Payload` 那一支三发，**顺序是先写槽、再发事件、最后唤窗**：冷启动那一刻前端还没有订阅者，事件必然落空，
/// 只有槽能把这一发带到 `start()` 之后的 `pending_share()`；反过来（先发后写）如果进程在两步之间
/// 没了，两边都留不下。唤窗必须在两发之后（体内那条早退路不该闪窗），也必须有——关窗即隐藏之后
/// 「进程在、窗看不见」就是常态，不唤窗的交付等于没交付（M4i 读码读出来的那一格）。
/// `Ignore` 不交付任何东西，也只打 `desktop::INTAKE_IGNORED` 这一条
/// **固定**事件名——URL 的任何片段都不进日志（§3.1 第一条纪律：那串文本可能就是用户刚复制的密码）。
#[cfg(not(target_os = "android"))]
pub fn deliver_intake(handle: &AppHandle, intake: crate::desktop::Intake) {
    match intake {
        crate::desktop::Intake::Ignore => {
            tracing::warn!("{}", crate::desktop::INTAKE_IGNORED);
        }
        crate::desktop::Intake::Reveal => crate::reveal_main_window(handle),
        payload @ crate::desktop::Intake::Payload { .. } => {
            let Some(json) = payload.share_json() else {
                // 这个形状（String / u64）序列化不会失败；真失败了也不能 panic，红一声比把常驻面变成崩溃强。
                tracing::warn!("分享入向没能出 JSON：这一发不交付");
                return;
            };
            stash_desktop_share(json.clone());
            crate::supervisor::emit_event(handle, crate::supervisor::EV_SHARE, json);
            // 唤窗排在最后两发**之后**：序列化失败那条早退路不该闪一下窗，而交付没落定就唤窗
            // 唤出来的是空弹层。这一发不能省——M4g 的「关窗即隐藏」让常态变成「进程在、窗看不见」，
            // 弹层落在看不见的窗里就是「点了什么都没发生」，而日志里两发动作都在、一个字不红。
            crate::reveal_main_window(handle);
        }
    }
}

/// 托盘「发送剪贴板文本」那一发读到的文本（M4h §3.4）；没有文本就是 `None`。
///
/// 只在主线程读：这条只在 `on_menu_event` 里调用，而 tauri 的 RunEvent 回调就跑在主线程上；
/// `NSPasteboard` 的类方法按 AppKit 文档也是主线程面。
#[cfg(target_os = "macos")]
pub fn clipboard_text() -> Option<String> {
    // 这两个方法在 objc2-app-kit 的 `extern_methods!` 里（`NSPasteboard.rs`），
    // 是 `unsafe fn`：唯一的实际约束就是上面那句主线程。`MainThreadMarker` 这一版 API 不要。
    unsafe {
        let board = objc2_app_kit::NSPasteboard::generalPasteboard();
        board
            .stringForType(objc2_app_kit::NSPasteboardTypeString)
            .map(|text| text.to_string())
    }
}

/// Linux / Windows 的剪贴板本档不接（spec §1 非范围：要接得引 `arboard` 或插件权限面）。
/// 恒回 `None` ⇒ 托盘那一项在这两个平台上落到 `CLIPBOARD_EMPTY` 那句人话。
/// 本仓没有这两个平台的产物与构建路径（`desktop_bundle.sh` 只出 `.app`），所以登记在这里，
/// 不再开第三条 cfg 分支去读一个读不到的东西。
#[cfg(all(not(target_os = "android"), not(target_os = "macos")))]
pub fn clipboard_text() -> Option<String> {
    None
}

/// 桌面这一发读的就是上面那个槽（M4h §3.2）。
///
/// 这条原来是恒回 `None` 的 stub，注释写着「桌面没有这一发」——那句话从今天起不成立，
/// 所以连同注释一起改掉：分享入向不再是 Android 的 intent 专属面，深链与「打开方式」同样会往槽里写。
#[cfg(not(target_os = "android"))]
pub async fn take_pending_share(_handle: &AppHandle) -> Option<serde_json::Value> {
    take_desktop_share()
}

/// content URI 落地暂存目录的唯一判据：应用数据目录下的 `send/`。
/// 装配口径与 `store::blob_path` 同一条纪律——**路径归 Rust 管，Kotlin 只搬字节**：
/// Kotlin 收到的不是一个可以拼的名字，是它只需要 `File(dir)` 的那个目录。
pub fn send_staging_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("send")
}

/// 选择面板回的是文件系统路径，还是 Android 的 `content://` URI。
/// 为什么要有这一发：Android 的 `tauri-plugin-dialog` 用 `ACTION_GET_CONTENT` 并把
/// `uri.toString()` 原样交回，这种串进 `File::open` 永远失败，症状是 `StorageIo` 那句
/// 「检查磁盘空间与目录权限」——跟权限无关，所以修法不是要权限，是先落一个真路径。
/// 只认小写前缀：`ContentResolver` 发出的 URI 一律是小写 scheme，`CONTENT://` 那种写法
/// 走不到这条路（把它判成 content URI = 拿一个根本打不开的串去问 Kotlin）。
pub fn is_content_uri(s: &str) -> bool {
    s.starts_with("content://")
}

/// 暂存目录里**当前没有任何 outbox 行引用**的路径 = 可回收的一批。
/// `live` 由调用方从 `store::outbox_list()` 已有的 `blob_path` 列凑出来（不为这条新开查询），
/// `existing` 是目录里的实际文件。**不带 TTL**：outbox 行会按退避重试，一条按钟点的规则
/// 能删掉正等着重发的文件。纯函数，顺序跟随 `existing`。
pub fn stale_send_staging(existing: &[String], live: &HashSet<String>) -> Vec<String> {
    existing
        .iter()
        .filter(|p| !live.contains(p.as_str()))
        .cloned()
        .collect()
}

#[derive(Serialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct StageForSendArgs {
    uri: String,
    dir: String,
}

/// `stageForSend` 回包 → 暂存后的真路径。判据与 `extract_pending` 同一条纪律：只认那一格非空串。
pub fn staged_path(resp: &serde_json::Value) -> Option<String> {
    let p = resp.get("path")?.as_str()?;
    if p.is_empty() {
        return None;
    }
    Some(p.to_string())
}

/// `send_staging_dir` 里没有任何发件行引用的文件删掉，返回删掉的条数（只为调用方的日志）。
/// 同步 IO：`Job::file` 的哈希本来就是 `std::io::Read` 的阻塞流（Plan A Task 6），
/// 这条回收只在同一次点击里做，比它轻一个量级。
/// 三种「读不动」都不算发送失败：目录还不存在（本机第一次发文件）、单个文件删不掉（正被占用）
/// ——回收失败不该让一次本可以成功的发送失败，所以只留事件名日志。
/// **比对前先各自 canonicalize**：`live` 里的那串是 Kotlin 回的（Android 上 `/data/data/…`），
/// `read_dir` 拼的是 Rust 递出去的（`/data/user/0/…`），同 inode 不同字节。按字符串比会把
/// 正被引用的一份删掉（真机 U93 复验抓到，日志 `send 暂存回收 1 份`）。
/// 删的是 `existing` 里那串原路径——canonical 化只服务于判等，不改磁盘上的入口。
pub fn prune_staging_dir(dir: &Path, live: &HashSet<String>) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let existing: Vec<String> = rd
        .filter_map(|e| e.ok())
        .map(|e| same_file_key(&e.path()))
        .collect();
    let live: HashSet<String> = live.iter().map(|p| same_file_key(Path::new(p))).collect();
    let mut dropped = 0;
    for stale in stale_send_staging(&existing, &live) {
        match std::fs::remove_file(Path::new(&stale)) {
            Ok(_) => dropped += 1,
            Err(_) => tracing::warn!("send 暂存回收失败"),
        }
    }
    dropped
}

/// 「是不是同一个文件」的键。canonicalize 失败（文件已经不在了）时退回原串：
/// 一条指向不存在内容的引用本来就删不掉任何东西，退回字符串不会误删，也不会漏判该删的那批。
fn same_file_key(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// 把 `content://` URI 的字节抄进应用私有目录，回那条真路径（M4e 修法本体）。
/// 方向与 `save_to_media` 相反：那条是我们往公开位置写，这条是把 provider 的字节取进来。
/// **目录由 Rust 给定**（`send_staging_dir`），Kotlin 只搬字节 + 净化文件名，不参与路径决策。
/// 同步等回包：这是用户点「发送」之后的一次动作，不在任何泵线程上（同 `save_to_media`）。
/// 失败只回 `None`、日志只留事件名；上屏的人话由调用方查 `StorageIo` 那张表——这里不建第二张。
#[cfg(target_os = "android")]
pub async fn stage_for_send(handle: &AppHandle, uri: &str, dir: &Path) -> Option<String> {
    let Some(platform) = handle.try_state::<Platform>() else {
        tracing::warn!("keepalive 插件未注册");
        return None;
    };
    let platform = platform.inner().clone();
    let args = StageForSendArgs {
        uri: uri.to_string(),
        dir: dir.to_string_lossy().into_owned(),
    };
    let Ok(resp) = platform
        .0
        .run_mobile_plugin_async::<serde_json::Value>("stageForSend", args)
        .await
    else {
        // 通道级失败不带异常原文，口径同本模块另外三条（spec §8）。
        tracing::warn!("stageForSend 通道未回包");
        return None;
    };
    staged_path(&resp)
}

/// 桌面没有这一发：`tauri-plugin-dialog` 在桌面上回的就是文件系统路径，`is_content_uri` 恒假，
/// 调用方那个分支根本走不到。留着 stub 是为了让 `commands.rs::send_file` 不必再写一次 cfg
/// （同 `save_to_media` / `take_pending_share` 的两条 stub）。
#[cfg(not(target_os = "android"))]
pub async fn stage_for_send(_handle: &AppHandle, _uri: &str, _dir: &Path) -> Option<String> {
    None
}

/// Android 稳定设备码：`Settings.Secure.ANDROID_ID`（插件读）。桌面返回 None（走平台同步读）。
#[cfg(target_os = "android")]
pub async fn device_uid(handle: &AppHandle) -> Option<String> {
    let Some(platform) = handle.try_state::<Platform>() else {
        return None;
    };
    let platform = platform.inner().clone();
    let Ok(resp) = platform
        .0
        .run_mobile_plugin_async::<serde_json::Value>("deviceUid", serde_json::json!({}))
        .await
    else {
        tracing::warn!("deviceUid 通道未回包");
        return None;
    };
    uid_from(&resp)
}

#[cfg(not(target_os = "android"))]
pub async fn device_uid(_handle: &AppHandle) -> Option<String> {
    None
}

/// 回包取 `uid`：只认非空串（判据同 `staged_path`/`scanned_code`）。
pub fn uid_from(resp: &serde_json::Value) -> Option<String> {
    resp.get("uid")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// `scanQr` 回包 → 二维码原文。判据同 `staged_path`：只认那一格非空串。
pub fn scanned_code(resp: &serde_json::Value) -> Option<String> {
    let s = resp.get("code")?.as_str()?;
    (!s.is_empty()).then(|| s.to_string())
}

/// 拉起相机扫码（加入端）。Kotlin 的 `QrScanActivity` 自己请求权限与解码，解出第一枚 QR 就回包；
/// 取消/拒绝/无码回空对象 ⇒ 这里判 None。桌面 stub 恒 None（没有这条路）。
#[cfg(target_os = "android")]
pub async fn scan_qr(handle: &AppHandle) -> Option<String> {
    let Some(platform) = handle.try_state::<Platform>() else {
        tracing::warn!("keepalive 插件未注册");
        return None;
    };
    let platform = platform.inner().clone();
    let Ok(resp) = platform
        .0
        .run_mobile_plugin_async::<serde_json::Value>("scanQr", serde_json::json!({}))
        .await
    else {
        tracing::warn!("scanQr 通道未回包");
        return None;
    };
    scanned_code(&resp)
}

#[cfg(not(target_os = "android"))]
pub async fn scan_qr(_handle: &AppHandle) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 桌面挂起槽的取用语义（M4h §3.2）。整个序列放在**一条**测试里：槽是进程级 static，
    /// 拆开写就成了两条互相读对方状态的测试——`cargo test` 并行跑时谁先谁后没有保证。
    #[cfg(not(target_os = "android"))]
    #[test]
    fn desktop_share_slot_is_take_clears() {
        assert!(
            take_desktop_share().is_none(),
            "开局必须是空的：冷启动没有槽就意味着 pending_share 回 None"
        );
        stash_desktop_share(serde_json::json!({"text":"旧"}));
        stash_desktop_share(serde_json::json!({"text":"新"}));
        assert_eq!(
            take_desktop_share(),
            Some(serde_json::json!({"text":"新"})),
            "槽只有一格：后写的那一发是最新意图"
        );
        assert!(
            take_desktop_share().is_none(),
            "取即清：第二次取必须是 None，否则前端 start() 会弹第二次"
        );
    }

    #[test]
    fn scanned_code_reads_only_a_non_empty_string() {
        for empty in [
            serde_json::json!({}),
            serde_json::Value::Null,
            serde_json::json!({ "code": null }),
            serde_json::json!({ "code": 7 }),
            serde_json::json!({ "code": "" }),
        ] {
            assert_eq!(scanned_code(&empty), None, "「{empty}」不是成品");
        }
        assert_eq!(
            scanned_code(&serde_json::json!({ "code": "oschat://join?code=123456" })).as_deref(),
            Some("oschat://join?code=123456")
        );
    }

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

    /// Android 文件选择器回的是 `content://`（真机读数，§16）：`tauri-plugin-dialog` 2.8.2 的
    /// `DialogPlugin.createPickFilesResult` 放的是 `uri.toString()`，而 `ACTION_GET_CONTENT` 只给
    /// content URI。这条判据是 `send_file` 要不要暂存的唯一分支，所以它必须只认前缀本身——
    /// 认「读不开」会把真·磁盘错误也吞进暂存那条路。
    #[test]
    fn is_content_uri_recognizes_only_the_content_scheme() {
        assert!(is_content_uri(
            "content://com.android.providers.media.documents/document/image%3A33833"
        ));
        assert!(is_content_uri("content://media/external/images/media/1"));
        for not in [
            "/data/user/0/com.oschat.app/files/send/a.jpg", // 暂存后的真路径
            "file:///sdcard/Download/a.jpg",                // file scheme 不是 content
            "CONTENT://x/y",                                // scheme 大小写敏感：Android 只发小写
            "",
            "content:/x", // 少一根斜杠就不是 URI
        ] {
            assert!(!is_content_uri(not), "「{not}」不该判成 content URI");
        }
    }

    /// 暂存目录的单源在 Rust（与 `Store::blob_path` 同一口径：路径装配不进 Kotlin）。
    /// Kotlin 只往 Rust 给的那个目录里流式拷字节，所以换目录、改清理策略都不用碰两边。
    #[test]
    fn send_staging_dir_is_the_send_child_of_the_data_dir() {
        assert_eq!(
            send_staging_dir(Path::new("/d")),
            PathBuf::from("/d/send"),
            "数据目录下的 send/，逐字"
        );
        assert_eq!(
            send_staging_dir(Path::new("/a/b/oschat")),
            PathBuf::from("/a/b/oschat/send")
        );
    }

    /// 暂存副本的存活判据：被任何一行 outbox 引用着就留着，没人引用就是垃圾。
    /// 不用 TTL——出站行会按退避重发，活多久由名单说了算，时钟说了不算。
    #[test]
    fn stale_send_staging_drops_only_the_unreferenced_paths() {
        let existing = vec![
            "/d/send/a.jpg".to_string(),
            "/d/send/b.bin".to_string(),
        ];
        let live: std::collections::HashSet<String> =
            ["/d/send/a.jpg".to_string()].into_iter().collect();
        assert_eq!(stale_send_staging(&existing, &live), vec!["/d/send/b.bin".to_string()]);

        // 全被引用 ⇒ 一条都不删；全没人引用（含空名单）⇒ 全删。
        let all_live: std::collections::HashSet<String> = existing.iter().cloned().collect();
        assert!(stale_send_staging(&existing, &all_live).is_empty());
        assert_eq!(
            stale_send_staging(&existing, &std::collections::HashSet::new()),
            existing
        );
        assert!(stale_send_staging(&[], &all_live).is_empty());
    }

    /// `live` 里不在目录中的路径（桌面发件行的原始路径、已删掉的暂存名）不参与运算：
    /// 这条判据只输出「目录里有、名单里没有」的差集，反向的差集不是它的职责。
    /// 反过来也必须成立——目录里那个没人引用的文件不能因为名单里有**别的**路径就逃过回收，
    /// 否则每次跨设备发文件都往暂存目录里永久留一份副本。
    #[test]
    fn stale_send_staging_ignores_live_paths_that_are_not_in_the_dir() {
        let existing = vec!["/d/send/a.jpg".to_string()];
        let live: std::collections::HashSet<String> = ["/home/u/Downloads/x.pdf".to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            stale_send_staging(&existing, &live),
            existing,
            "名单里那条不相干的路径不该保护 a.jpg"
        );
    }

    /// 跨语言边界的键名就是协议（同 `on` / `src`+`name` 两条的先例）：Kotlin 的 `parseArgs`
    /// 关着 `FAIL_ON_UNKNOWN_PROPERTIES`，键拼错**不报错**，只是拿不到值。
    /// 这里钉序列化字节，不钉结构体形状。
    #[test]
    fn stage_for_send_args_wire_keys_are_exactly_uri_then_dir() {
        let json = serde_json::to_string(&StageForSendArgs {
            uri: "content://media/external/images/media/1".into(),
            dir: "/data/user/0/com.oschat.app/files/send".into(),
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"uri":"content://media/external/images/media/1","dir":"/data/user/0/com.oschat.app/files/send"}"#
        );
    }

    /// Kotlin 写成回 `{"path":"<真路径>"}`，任何失败回空对象（同 `takePendingShare` 的地基读数 6）。
    /// 空对象 / null / `path: null` / `path` 不是串 / 串为空 都判 None——空路径当成功会把
    /// 一个打不开的空串交给 `Job::file`，症状退回本次要修的假话文案。
    #[test]
    fn staged_path_reads_only_a_non_empty_path_string() {
        for empty in [
            serde_json::json!({}),
            serde_json::Value::Null,
            serde_json::json!({ "path": null }),
            serde_json::json!({ "path": 7 }),
            serde_json::json!({ "path": "" }),
        ] {
            assert_eq!(staged_path(&empty), None, "「{empty}」不是成品");
        }
        assert_eq!(
            staged_path(&serde_json::json!({ "path": "/d/send/a.jpg" })).as_deref(),
            Some("/d/send/a.jpg")
        );
    }

    /// 上面那条纯判据的落盘那一半：真的建目录、真的删文件。
    /// 判据对了但删错文件（或一个都没删）在这条上会红——它钉的是磁盘上的结果，不是返回值。
    #[test]
    fn prune_staging_dir_deletes_only_the_unreferenced_files() {
        let dir = std::env::temp_dir().join(format!("oschat-send-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let kept = dir.join("kept.jpg");
        let gone = dir.join("gone.jpg");
        std::fs::write(&kept, b"keep").unwrap();
        std::fs::write(&gone, b"drop").unwrap();
        let live: std::collections::HashSet<String> =
            [kept.to_string_lossy().into_owned()].into_iter().collect();

        assert_eq!(prune_staging_dir(&dir, &live), 1);
        assert!(kept.exists(), "发件行还指着的那份绝不能删");
        assert!(!gone.exists(), "没人引用的那份必须回收");

        // 目录不存在 = 本机第一次发文件，不是错误
        let fresh = std::env::temp_dir().join(format!(
            "oschat-send-prune-{}-missing",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&fresh);
        assert_eq!(prune_staging_dir(&fresh, &live), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 真机 U93 复验抓到的那条：同一份文件有两种写法。Kotlin 回的是 canonical 形
    /// （Android 上 `/data/data/…`），Rust 这侧 `read_dir` 拼的是自己递出去的那串
    /// （`/data/user/0/…`——`/data/user/0` 是指向 `/data/data` 的符号链接）。同 inode、不同字节，
    /// 纯字符串比对会把发件行正指着的那份判成没人引用删掉，下一次退避重发就没字节可读。
    /// 所以这条钉的是「按是不是同一个文件比」，不是「按路径字符串比」。
    #[cfg(unix)]
    #[test]
    fn prune_staging_dir_keeps_files_reached_through_a_symlinked_dir_form() {
        let root =
            std::env::temp_dir().join(format!("oschat-send-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = root.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let staged = real.join("a.txt");
        std::fs::write(&staged, b"payload").unwrap();

        let live: std::collections::HashSet<String> = [std::fs::canonicalize(&staged)
            .unwrap()
            .to_string_lossy()
            .into_owned()]
        .into_iter()
        .collect();

        assert_eq!(
            prune_staging_dir(&link, &live),
            0,
            "同 inode 的两种写法不能判成没人引用"
        );
        assert!(staged.exists(), "被引用那份必须还在磁盘上");

        std::fs::remove_dir_all(&root).ok();
    }
}
