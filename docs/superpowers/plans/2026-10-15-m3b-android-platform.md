# M3b 平台面（Android 后台存活 + 消息通知 + 窄屏溢出）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Android 侧「已入圈且链路起来」时挂一条 `remoteMessaging` 前台服务、新消息到收件箱时上通知栏（发方显示名 + 固定句），并把 §6 第 8 项窄屏横向溢出在同一次重编里收掉。

**Architecture:** 一个本地 Kotlin 插件（`PlatformPlugin`）同时承担两条命令（`setKeepAlive` / `notifyMessage`）与两个通知渠道；`KeepAliveService` 是 app 模块内的普通 `Service`，常驻通知文案静态、零轮询。Rust 侧新增一个 `platform` 模块：注册插件、把「开关判据」写成纯函数、把「通知文案」写成单源常量，两条出口都走 `run_mobile_plugin_async`（异步变体，绝不阻塞泵与 setup 线程）。桌面侧同名函数是 no-op，所以调用点不写 `cfg` 噪声。前端只动两处：底栏窄屏折行 + 输入提示搬进纯函数。

**Tech Stack:** Rust / tauri 2.12.3（`plugin::Builder` + `PluginHandle::run_mobile_plugin_async`）、Kotlin（只用平台 API + 已在依赖里的 `androidx.lifecycle:lifecycle-process:2.10.0`）、Vue 3 + 原生 CSS、bash 门、adb + CDP（Node 内建 `WebSocket`）。

**Spec:** `docs/superpowers/specs/2026-10-15-m3b-android-platform-design.md`（路线 B、§3–§10 是本计划唯一的论证来源；冲突一律以 spec 为准，除非本文件「计划裁决」表已就地改判并写了理由）。

## Global Constraints

- 一次合法重编 → 一次装机 → 一次真机回归：**Task 6 的那一次 `bash scripts/m3/android_apk.sh` 是本档唯一一次 APK 构建**；此后除 `docs/` 之外不得再改任何进 APK 的源文件。
- `secret` / `device_token` 绝不进 IPC 响应、绝不进日志（logcat 与 stderr 同闸）；消息正文、文件名、大小、原始上游错误文本**永不上屏、永不上日志**。
- dev filter `warn,osnet=debug,osshare=debug,app=debug`、release 裸 `warn`、easytier 系永不 lift——`dev_filter_hygiene` 三条钉测继续有效，本档一字不改。
- 用户可见文案在 Rust 侧一张表里（`MSG_NOTIFY_BODY`），前端与 Kotlin 都不建第二张表。
- Kotlin 侧 `catch` 里只打固定短语，**不打 `e.message`**。
- 不新增运行时系统依赖：gradle 依赖不动、crates.io 依赖不动、`tauri.conf.json` 不动、`capabilities/default.json` 不动、`ipc.js` 不动。
- 「不要定时器轮询」：常驻通知静态文案、服务不读状态不计数不刷新；通知只在收件事件上挂钩。
- 桌面链逐字不动（M3a 口径）：`#[cfg(not(target_os = "android"))]` 那条 builder 一字不改。
- 本档只出 debug APK；Play 的 FGS 类型申报、release 签名、分享面板 intent-filter、MediaStore 另存**都不做**（留下一档）。
- 提交在本仓 `main` 上直接做（无 remote）；**任何 push / merge 需要用户明确同意**。
- 提交信息用仓内风格：`feat(m3b): …` / `fix(m3b): …` / `docs(m3b): …`，一句说清「改了什么 + 为什么」。

## 计划裁决（与 spec 文本的差异，全部带理由）

| # | 裁决 | 为什么 | 错了的代价 |
|---|---|---|---|
| R-1 | `notifyMessage` 的载荷是 `{title, body}` 两格，Kotlin `NotifyArgs` 也带 `body`（spec §4 的 Kotlin 片段只写了 `title`） | 只有把 `MSG_NOTIFY_BODY` 随载荷发过去，「文案单源在 Rust」才成立；否则 Kotlin 要抄第二张表，正是 spec §4 反对的那件事 | 零风险：两端都是本档新写的代码，字段名由本计划钉死 |
| R-2 | 收尾那一次「关服务」落在 `lib.rs` 的 `RunEvent::Exit` 分支，不落在 `supervisor::shutdown`（spec §3 调用点 3 写的是后者） | `shutdown(state)` 只有 `AppState`，没有 `AppHandle`；为一条 no-op 级语句把句柄塞进平台无关的收尾函数，代价是签名 churn + 那条 3s 预算的函数多一个依赖。同一时刻、同一语义 | 零风险：`Exit` 分支就是「收尾开跑那一刻」 |
| R-3 | 取插件句柄用 `handle.try_state::<Platform>()` + 固定 warn，不用 `state::<Platform>()`（spec §3 写的是后者） | 通知挂钩点在泵上；泵 panic 即那条路永久停（没人 join 也没人重启）。这条路径上没有值得为它 panic 的不变式 | 零风险：注册失败从「进程内炸」变成「日志一句固定人话」 |
| R-4 | `startForeground` 的三参重载只在 **API ≥ 34** 用，29–33 用两参（spec §3 写的是「API ≥ 29 三参，34 起才校验类型」） | `FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING` 这个类型位是 API 34 才进 framework 的枚举；API 31 的设备解析 `android:foregroundServiceType="remoteMessaging"` 得到 0，此时把那个常量传给三参 `startForeground` 走的是「类型未在 manifest 声明」的校验分支——那是一条 `IllegalArgumentException`。装机这台正是 API 31，赌不起 | 若判断错：29–33 少传一次类型，服务照常前台（两参是这些版本上所有 app 的既成用法），真机 U56 立刻看得见 |
| R-5 | Kotlin 类上**不写** `@Keep`（spec §9 风险表提了一句） | debug 构建不 minify，写了也是空转；而 `androidx.annotation` 只能靠 appcompat 的传递可见性拿到，正是 spec §3 拒绝赌的那类东西。真正的 release 混淆验证归签名分发档 | 若分发档启用了 minify 而没补 keep，反射派发会断——那一档本来就要重跑这条风险表 |

## 前置事实（都已读到源码/产物，实施时不必再查）

- `tauri-2.12.3/src/plugin/mobile.rs`：`register_android_plugin(&self, plugin_identifier, class_name) -> Result<PluginHandle<R>, PluginInvokeError>`（`:208`，类路径 = `identifier.replace('.','/') + "/" + class`，构造签名 `(Landroid/app/Activity;)V`，经 `activity.getPluginManager().load(webView, name, plugin, config)`）；`PluginHandle::run_mobile_plugin_async`（`:293`，tokio oneshot）与同步 `run_mobile_plugin`（`:324`，内部 `rx.recv()` **无超时**）。
- `tauri-2.12.3/src/plugin.rs:127`：`PluginHandle<R> { name: &'static str, handle: AppHandle<R> }`，手写了 `Clone`；setup hook 类型 = `FnOnce(&AppHandle<R>, PluginApi<R, C>) -> Result<(), Box<dyn Error>> + Send`。
- `mobile.rs:440` 的 Android `run_command` 直接 `activity.getPluginManager().runCommand(id, plugin, command, payload)`——**Rust→Kotlin 不需要前端参与、不过 JS ACL**（路线 B 的前提，实测过源码不是推断）。
- 注册范式逐字照抄官方 dialog 插件：`tauri-plugin-dialog-2.8.2/src/lib.rs:212-223`（`.setup(|app, api| { … app.manage(dialog); Ok(()) })`）与 `src/mobile.rs:18-27`。
- Kotlin 形状：`app.tauri.plugin.Plugin`（`/tmp/Plugin2123.kt`，tauri-v2.12.3 tag）`abstract class Plugin(private val activity: Activity)`、`open fun load(webView: WebView) {}`；`@InvokeArg class`、`@Command fun x(invoke: Invoke)`、`invoke.parseArgs(T::class.java)`、`JSObject()`、`invoke.resolve(..)`——与 `tauri-plugin-dialog-2.8.2/android/src/main/java/DialogPlugin.kt:53-84` 同一套（该文件就放在 `java/` 根目录、`package app.tauri.dialog`，可见 gradle 不要求目录与包名对齐）。
- `crates/app/gen/android/app/build.gradle.kts`：compileSdk 37 / minSdk 24 / targetSdk 37 / applicationId `com.oschat.app`；依赖里已有 `androidx.lifecycle:lifecycle-process:2.10.0`（前台抑制用它，**不新增依赖**）。
- `tauri.build.gradle.kts`：`implementation(project(":tauri-android"))` 在，`app.tauri.*` 可 import。
- 现有门：`scripts/m3/android_apk.sh:109`（`MM=` merged manifest，单数目录 + universalDebug）、`:111`（`PERMS` 已被 sed 剥成裸名 + `sort -u`）、`:118`（`grep -Fxq` 在位断言）、`:120`（`BAD` 白名单正则）。step ⑤ 已有「`node -e` 读配置 + `|| true` + `test -n`」这一族写法，新断言沿用同一形。
- 窄屏根因读数：`innerWidth 446` vs `visualViewport.width 374.22`、`body.scrollWidth 447`，最宽越界元素是底栏 `BUTTON.primary`（`x=356 right=447`）；因果实验给 `div.toolbar.panel` 加 `flex-wrap: wrap; min-width: 0` ⇒ 446→374 / 447→374 / 抽屉 `x` 203→130（`capture/m3b-2026-10-15/device-regression.txt` §5）。
- CDP 取证配方（上一档实测跑通）：`adb shell cat /proc/net/unix | grep -o 'webview_devtools_remote_<pid>'` → `adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>` → `curl -s http://127.0.0.1:9222/json` 拿 `webSocketDebuggerUrl` → Node 内建 `WebSocket` 发 `Runtime.evaluate`。
- 底栏那枚提示的选择器是 `.hint`（`Composer.vue:87`），底栏本体是 `.toolbar.panel`（`Scene.vue:203`），里面是 `brand / meta / dragfill / 刷新名单 / 扫描局域网`。

---

### Task 1: `platform` 模块的可测核心（判据纯函数 + 文案单源）

**Files:**
- Create: `crates/app/src/platform.rs`
- Modify: `crates/app/src/lib.rs`（模块声明块 `:16-21`，补一行 `pub mod platform;`）
- Test: `crates/app/src/platform.rs` 自带 `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: 无（本任务不碰任何既有函数）
- Produces:
  - `app::platform::MSG_NOTIFY_BODY: &str`（字面 `"发来了一条消息"`）
  - `app::platform::keep_alive_desired(has_hub: bool, error: &Option<String>) -> bool`
  - `app::platform::notify_payload(from_display: &str) -> serde_json::Value`
  - `app::platform::set_keep_alive(handle: &tauri::AppHandle, on: bool)`（本任务先给桌面 no-op 版；Task 2 补 Android 版）
  - `app::platform::notify_new_message(handle: &tauri::AppHandle, dto: &crate::dto::InboxDto)`（同上）

- [ ] **Step 1: 写红的测试（两张表，一条都先不要实现体）**

新建 `crates/app/src/platform.rs`：文档注释 + 两条纯函数的**占位体**（写死成会让表红的值，这样 Step 2 红在断言上而不是红在编译上）+ 桌面 no-op + `#[cfg(test)]` 块。

```rust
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
    let _ = (has_hub, error);
    true // 故意先写死：Step 2 要看到表里第 3、4 行红
}

/// `notifyMessage` 的载荷：**只有**发方显示名与固定正文。消息正文、文件名、大小、时间一律不进（spec §4）。
pub fn notify_payload(from_display: &str) -> serde_json::Value {
    let _ = from_display;
    serde_json::json!({})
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
```

- [ ] **Step 2: 跑一次，确认它按预期红**

Run: `cargo test -p app platform`
Expected: FAIL —— `keep_alive_desired_table` 挂在**表里第 2 行**（`has_hub=true, error=Some(..)` 期望 false、写死的实现返回 true；那个 `for` 在第一行不合就 `assert_eq!` 死掉，所以第 3、4 行看不到——写这条之前差点把「第 3 行」当成期望，实测执行序是 2）；`notify_payload_…` 挂在 `assert_eq!(obj.len(), 2, …)`，实际 0。
（`MSG_NOTIFY_BODY` 与两个 no-op 此刻没有测试——它们由下面那条字面断言与编译器守。）

- [ ] **Step 3: 写实现让它绿**

把两处占位体换成真实实现，其余一字不动：

```rust
pub fn keep_alive_desired(has_hub: bool, error: &Option<String>) -> bool {
    has_hub && error.is_none()
}

pub fn notify_payload(from_display: &str) -> serde_json::Value {
    serde_json::json!({ "title": from_display, "body": MSG_NOTIFY_BODY })
}
```

- [ ] **Step 4: 跑测试确认全绿**

Run: `cargo test -p app`
Expected: `platform::tests::keep_alive_desired_table` 与 `platform::tests::notify_payload_has_exactly_title_and_the_single_source_body` PASS；既有测试一条不许变红；输出里没有 warning。

- [ ] **Step 5: 确认 `lib.rs` 的模块声明已补**

`crates/app/src/lib.rs` 的那一组（现为 `pub mod commands; … pub mod supervisor;`）按字母序插入一行，改完是：

```rust
pub mod commands;
pub mod dto;
pub mod lan;
pub mod logcat;
pub mod platform;
pub mod state;
pub mod supervisor;
```

Run: `cargo check -p app`
Expected: 0 error 0 warning（`set_keep_alive` / `notify_new_message` 目前没有调用方——`pub` 项不报 dead_code，若真报了 unused 就把这两个函数暂时留到 Task 3 再加，不要写 `#[allow(dead_code)]`）。

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/platform.rs crates/app/src/lib.rs
git commit -m "feat(m3b): platform 模块的可测核心——服务开关判据纯函数 + 通知文案单源常量"
```

---

### Task 2: Rust→Kotlin 通道（插件注册 + 两条命令的 Android 实现）

**Files:**
- Modify: `crates/app/src/platform.rs`（把两个 no-op 拆成两侧各一份 + 新增 `Platform` / `init` / `KeepAliveArgs`）
- Modify: `crates/app/src/lib.rs`（Android 那条 builder：`:93-94`）

**Interfaces:**
- Consumes: Task 1 的 `notify_payload`、`MSG_NOTIFY_BODY`
- Produces:
  - `app::platform::init() -> tauri::plugin::TauriPlugin<tauri::Wry>`（**仅 `#[cfg(target_os = "android")]`**）
  - `app::platform::Platform`（私有内体，只被 `init` 构造、只被本模块 `try_state` 取回）
  - Task 1 声明的 `set_keep_alive` / `notify_new_message` 现在两侧都有真身（Android 干活，桌面空）

- [ ] **Step 1: 补 Android 侧 imports 与插件体**

`crates/app/src/platform.rs` 顶部现有 `use tauri::AppHandle;` + `use crate::dto::InboxDto;`，在它们之间改成（`Manager` / `Serialize` 只在 Android 编译，桌面不许出现未使用导入）：

```rust
use tauri::AppHandle;

#[cfg(target_os = "android")]
use serde::Serialize;
#[cfg(target_os = "android")]
use tauri::Manager;

use crate::dto::InboxDto;
```

- [ ] **Step 2: 写 `Platform` + `init`（照抄官方 dialog 的注册形）**

紧跟在 `MSG_NOTIFY_BODY` 常量之后插入：

```rust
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
```

- [ ] **Step 3: 两个 no-op 换成「Android 真实现 + 桌面 no-op」一对**

把 Task 1 里那两条 `pub fn set_keep_alive` / `pub fn notify_new_message` 整体替换为下面四段（顺序按此写，注释照抄）：

```rust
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
```

- [ ] **Step 4: `lib.rs` 的 Android builder 挂插件（桌面那条一字不动）**

`crates/app/src/lib.rs` 现在是两行贴 `#[cfg]` 的 builder：

```rust
#[cfg(not(target_os = "android"))]
let builder = tauri::Builder::default()
    .plugin(tauri_plugin_dialog::init())
    .manage(state.clone());
#[cfg(target_os = "android")]
let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
```

只改 Android 那一行（在它后面追加 `.plugin(...)`），改完是：

```rust
#[cfg(target_os = "android")]
let builder = tauri::Builder::default()
    .plugin(tauri_plugin_dialog::init())
    .plugin(crate::platform::init());
```

上面那段「桌面链逐字不动」的既有注释块保持原样，紧跟其后补一行为什么这里要加：

```rust
// M3b（spec §3）：Android 多挂一个本地插件承担前台服务与消息通知；桌面 builder 一字不动，
// 因为那两条命令在桌面是 no-op——挂上去只是把不存在的 Kotlin 类名塞进注册表。
```

- [ ] **Step 5: 两个 target 都编译过**

Run: `cargo test -p app`
Expected: 全绿、0 warning（桌面链里 `init` / `Platform` / `KeepAliveArgs` 不编译，不该出现 unused 报警）。

Run: `cargo check -p app --target aarch64-linux-android`
Expected: 通过，0 warning。若报 `generate_context!` 找不到前端产物，先 `npm run build --prefix crates/app/ui` 再 `cargo check -p app --target aarch64-linux-android --features custom-protocol`。
**这一步不许跳过**：Android 侧那三段代码在宿主机上永远不参与编译，这里是它唯一的编译器级守门（Task 6 的 APK 构建是第二道）。

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/platform.rs crates/app/src/lib.rs
git commit -m "feat(m3b): Rust→Kotlin 通道——keepalive 插件注册与两条命令的 Android 实现（桌面同名单源 no-op）"
```

---

### Task 3: 四个调用点接线（开关三点 + 通知两点）

**Files:**
- Modify: `crates/app/src/supervisor.rs`（`bootstrap` 收口 `:143` 之后、圈子收件 `:308`、LAN 收件 `:356`）
- Modify: `crates/app/src/commands.rs`（`leave_circle`，`:437-473`）
- Modify: `crates/app/src/lib.rs`（`app.run(move |_handle, event| …)` 的 `RunEvent::Exit` 分支，`:196-205`）

**Interfaces:**
- Consumes: Task 1/2 的 `keep_alive_desired`、`set_keep_alive`、`notify_new_message`；既有 `state.has_hub()`、`state.error()`、`crate::dto::entry`
- Produces: 无新对外接口（本任务的验收物是「服务在该在的时候在」——Task 6/7 量）

- [ ] **Step 1: `bootstrap` 收口处按判据开关**

`crates/app/src/supervisor.rs` 的 `bootstrap` 里，`state.boot_done();` 之后、F-7 那段注释之前插入：

```rust
    state.boot_done();
    // M3b（spec §3 调用点 1、4）：常驻通知的开与关只认这一条判据。放在 match 与 boot_done 之后——
    // hub 槽与 last_error 都已落定，取到的才是这一轮装配的真相；启动首帧那一次由 launch 里
    // 这条 bootstrap 顺带走过（未入网算 false，不另设调用点）。
    crate::platform::set_keep_alive(
        &handle,
        crate::platform::keep_alive_desired(state.has_hub(), &state.error()),
    );
```

- [ ] **Step 2: 退圈即关服务**

`crates/app/src/commands.rs` 的 `leave_circle`，把结尾那三行（`state.set_error(None);` / `let dto = circle_status_of(&state).await;` / `let _ = handle.emit(...)`）改成：

```rust
    state.set_error(None);
    // M3b（spec §3 调用点 2）：退圈后常驻通知必须翻掉、服务从 dumpsys 里消失（U57 量这条）。
    crate::platform::set_keep_alive(&handle, false);
    let dto = circle_status_of(&state).await;
    let _ = handle.emit(crate::supervisor::EV_CIRCLE, &dto);
    Ok(dto)
```

- [ ] **Step 3: 收尾开跑即关服务（裁决 R-2：落在 Exit 分支）**

`crates/app/src/lib.rs`：

1. `app.run(move |_handle, event| {` 的参数改名（`handle` 在该闭包里此前没被用过）：

```rust
    app.run(move |handle, event| {
```

2. `if let tauri::RunEvent::Exit = event {` 之内、**在 `let s = …` 之前**（Android 分支里那句「槽空就 return」必须挡不住关服务）插入：

```rust
            // M3b（spec §3 调用点 3，裁决 R-2）：收尾开跑这一刻就撤常驻通知。
            // 落在 Exit 分支而不是 supervisor::shutdown——那个函数只有 AppState、没有 AppHandle。
            // 桌面侧是 no-op，所以这一行不分平台。
            crate::platform::set_keep_alive(&handle, false);
```

- [ ] **Step 4: 两条收件泵挂通知（同形改，不新增事件通道）**

`supervisor.rs:308` 那段（圈子收件，`let Some(r) = row.as_ref() else { … }` 之后）：

```rust
                        // M3b（spec §4）：先算一次 DTO，出界与通知共用同一份——
                        // 两处各自构造就是两张表，正文/文件名/大小永不上屏由 notify_payload 守。
                        let dto = entry(r);
                        emit_event(&h, EV_INBOX, &dto);
                        crate::platform::notify_new_message(&h, &dto);
```

`supervisor.rs:356` 那段（LAN 收件，`LanEvent::InboxRow` 一个 arm 变成块）：

```rust
                    LanEvent::InboxRow(r) => {
                        let dto = entry(&r);
                        emit_event(&handle, EV_INBOX, &dto);
                        crate::platform::notify_new_message(&handle, &dto);
                    }
```

`LanEvent::Pending` / `LanEvent::Invite` 两条**不动**（spec §4：本档不给 LAN 弹窗发通知）。

- [ ] **Step 5: 接线本体无法单测——把「能测的都测了」这句话核实一遍**

Run: `grep -c "platform::" crates/app/src/supervisor.rs crates/app/src/commands.rs crates/app/src/lib.rs`
Expected: `supervisor.rs` 4（`set_keep_alive(` 与 `keep_alive_desired(` 各占一行——那个调用是折行的——外加两处通知）、`commands.rs` 1、`lib.rs` **2**（Task 3 的 `Exit` 那一句 + Task 2 已经落地的 `.plugin(crate::platform::init())`——写这条时只数了本档新增，漏了上一 Task 留在同一个文件里的那一条）。
Run: `cargo test -p app`
Expected: 全绿。判据那四格由 Task 1 的 `keep_alive_desired_table` 钉住；接线本身要 `AppHandle` 才造得出——同仓先例（`launch` 的 ledger 裁决：没有 AppHandle 就不硬凑单测，由 e2e/真机兜）。**不许**为了「有测试」写一条断不了任何东西的测试。

- [ ] **Step 6: 两个 target 复编译**

Run: `cargo test -p app`
Run: `cargo check -p app --target aarch64-linux-android`
Expected: 都通过、0 warning。

- [ ] **Step 7: Commit**

```bash
git add crates/app/src/supervisor.rs crates/app/src/commands.rs crates/app/src/lib.rs
git commit -m "feat(m3b): 前台服务接装配/退圈/收尾三点，两条收件泵挂消息通知（正文不出界）"
```

---

### Task 4: 前端两处（`composerHint` 纯函数 + 窄屏底栏折行）

**Files:**
- Modify: `crates/app/ui/src/state.js`（文件末尾追加导出）
- Modify: `crates/app/ui/src/Composer.vue`（`:47-51` 的 `hintText` + `<script setup>` 的 import）
- Modify: `crates/app/ui/src/glass.css`（`:430-432` 之后追加窄屏分支）
- Test: `crates/app/ui/test/state.test.js`（末尾追加三条）

**Interfaces:**
- Consumes: `state.circle.platform`（Rust 下发的平台串，App.vue 已经在用它渲染 `data-platform`）
- Produces: `composerHint({ isLan, linkReady, circleReady, platform }) -> string`（`state.js` 的具名导出，Composer 是唯一调用方）

- [ ] **Step 1: 写红的三条测试**

`crates/app/ui/test/state.test.js` 顶部第 3 行那个 `import { … } from '../src/state.js'` 的清单里加上 `composerHint`（按现有字母序插入），文件末尾追加：

```js
test('composerHint：桌面圈子就绪给键盘+拖拽那句（现状钉测，窄屏改动不许动它）', () => {
  assert.equal(
    composerHint({ isLan: false, linkReady: true, circleReady: true, platform: 'macos' }),
    '⌘/Ctrl + Enter 发送，文件可直接拖进窗口',
  )
})

test('composerHint：Android 圈子就绪换成移动端那句——触屏上既没有 ⌘/Ctrl 也没有拖进窗口（spec §6 第 8 项同族）', () => {
  assert.equal(
    composerHint({ isLan: false, linkReady: true, circleReady: true, platform: 'android' }),
    '输入后点发送',
  )
})

test('composerHint：局域网两态与未入圈三句都不分平台——搬进纯函数后语义一字不变', () => {
  for (const platform of ['macos', 'android']) {
    assert.equal(
      composerHint({ isLan: true, linkReady: true, circleReady: false, platform }),
      '局域网直连：对方需要确认',
      platform,
    )
    assert.equal(
      composerHint({ isLan: true, linkReady: false, circleReady: true, platform }),
      '对方不在局域网里',
      platform,
    )
    assert.equal(
      composerHint({ isLan: false, linkReady: false, circleReady: false, platform }),
      '还没连上圈子',
      platform,
    )
  }
})
```

- [ ] **Step 2: 跑一次，确认它按预期红**

Run: `npm test --prefix crates/app/ui 2>&1 | tail -20`
Expected: FAIL —— 报错是 `SyntaxError: The requested module '../src/state.js' does not provide an export named 'composerHint'`（导入面先红；这是预期的红法，因为函数还不存在）。

- [ ] **Step 3: 写 `composerHint`**

`crates/app/ui/src/state.js` 末尾追加（导出清单的最后一项，与 `timeline` 同层）：

```js
// 输入框那句提示（M3b spec §6 第 8 项的同族缺陷）：触屏上既没有 ⌘/Ctrl 键也没有「拖进窗口」，
// 桌面那句在手机上就是错的。判断搬进纯函数，Composer 只调用不判断。
export function composerHint({ isLan, linkReady, circleReady, platform }) {
  if (isLan) return linkReady ? '局域网直连：对方需要确认' : '对方不在局域网里'
  if (!circleReady) return '还没连上圈子'
  if (platform === 'android') return '输入后点发送'
  return '⌘/Ctrl + Enter 发送，文件可直接拖进窗口'
}
```

- [ ] **Step 4: Composer 只调用不判断**

`crates/app/ui/src/Composer.vue` 的 `<script setup>`：

1. 第一行 import 之后加一行（组件目前不 import 任何纯函数，这是第一条）：

```js
import { composerHint } from './state.js'
```

2. 把 `:47-51` 那段 `const hintText = computed(() => { … })` 整体换成：

```js
// 文案表在 state.js 的 composerHint 里（单源），组件只把四个当下状态递进去。
const hintText = computed(() =>
  composerHint({
    isLan: isLan.value,
    linkReady: linkReady.value,
    circleReady: circleReady.value,
    platform: state.circle.platform,
  }),
)
```

模板里 `<span class="hint">{{ hintText }}</span>`（`:87`）**不动**。

- [ ] **Step 5: 跑测试确认全绿**

Run: `npm test --prefix crates/app/ui`
Expected: 全绿（原 71 条 + 新 3 条），输出干净。

- [ ] **Step 6: 窄屏底栏折行（唯一的 CSS 增量）**

`crates/app/ui/src/glass.css` 在 `:432`（`.toolbar button, .toolbar .meta, .toolbar .brand { white-space: nowrap; flex: none; }`）之后、`/* —— 中心浮层：入网 / 设置 —— */` 之前插入：

```css
/* §6 第 8 项（M3b spec §6）：窄屏收掉横向溢出。根因读数——底栏一行的内容宽度 > 可见视口 ⇒
   文档横向溢出 ⇒ WebView 把**布局**视口撑宽（446 vs 374.22），而 vw 仍按可见视口算，
   于是贴右边界的东西（`right:12px` 的抽屉、底栏最后一枚按钮）一起跑到屏幕外。
   上面那条 nowrap/flex:none 是「宁可溢出也不把「刷/新/名/单」折成两截」的既成设计，
   它在窄窗里正是溢出源——所以只在窄屏放开折行，并把窄屏没有意义的拖拽占位收掉。
   阈值 520 CSS px 远低于桌面主窗（tauri.conf 里 1040 宽），宽窗读数一字不变。 */
@media (max-width: 520px) {
  .toolbar {
    flex-wrap: wrap;
    justify-content: center;
    row-gap: 6px;
  }

  .toolbar .dragfill {
    display: none;
  }
}
```

除此之外本文件**不加任何规则**（尤其：不动 `.toolbar button` 那条 nowrap、不动 `.panel-drawer`、不给 `.meta` 加 ellipsis——那些都是本档没判的事）。

也不补 `min-width: 0`：那一轮因果实验是 `flex-wrap: wrap` 与 `min-width: 0` 一起加的，读数无法把功劳分给哪一条——但 `.toolbar` 是 `position: absolute` 且 `left`/`right` 同时给定（`glass.css:415-419`），盒宽由包含块决定、与内容无关，`min-width` 在这个形上本就不参与。溢出源是**盒内** nowrap 成员 lay out 到盒外去撑大文档 scrollWidth，`flex-wrap` 才是收口的那一手。

- [ ] **Step 7: 体积与产物复量（读数必复量，不凭印象）**

Run: `npm run build --prefix crates/app/ui`
Run: `bash scripts/m2/ui_budget.sh`
Expected: `UI BUDGET PASS: <N>B < 204800B`。**把 N 抄进 Task 7 的台账**（M2/M3 那几轮的读数对照用）。

- [ ] **Step 8: Commit**

```bash
git add crates/app/ui/src/state.js crates/app/ui/src/Composer.vue crates/app/ui/src/glass.css crates/app/ui/test/state.test.js
git commit -m "feat(m3b): 输入提示搬进 composerHint 纯函数 + 窄屏底栏折行收口横向溢出"
```

---

### Task 5: Kotlin 两文件 + 单色图标 + manifest 增量

**Files:**
- Create: `crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt`
- Create: `crates/app/gen/android/app/src/main/java/com/oschat/app/KeepAliveService.kt`
- Create: `crates/app/gen/android/app/src/main/res/drawable/ic_stat_oschat.xml`
- Modify: `crates/app/gen/android/app/src/main/AndroidManifest.xml`

**Interfaces:**
- Consumes: Task 2 定死的字符串——插件标识 `com.oschat.app` + 类名 `PlatformPlugin`、命令名 `setKeepAlive` / `notifyMessage`、载荷字段 `on` / `title` / `body`
- Produces: Task 6 门要断言的 manifest 事实（`KeepAliveService` + `android:exported="false"` + `android:foregroundServiceType="remoteMessaging"` 同一个元素，三条 `uses-permission`）、渠道 id `oschat_keepalive` / `oschat_messages`、常驻通知正文与标题

- [ ] **Step 1: `PlatformPlugin.kt`**

```kotlin
// M3b 平台面（spec §3/§4）：一个本地插件同时承担前台服务开关与消息通知。
// 只用平台 API（Notification.Builder 而非 NotificationCompat）——不赌 androidx 的传递可见性；
// 唯一用到的 androidx 类是已在依赖里的 lifecycle-process（前台抑制）。
package com.oschat.app

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import android.webkit.WebView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.concurrent.atomic.AtomicInteger

@InvokeArg
class KeepAliveArgs {
  var on: Boolean = false
}

@InvokeArg
class NotifyArgs {
  // title = 发方显示名，body = Rust 侧单源常量随载荷发过来（裁决 R-1）。
  // 消息正文、文件名、大小、时间不会出现在这里——Kotlin 侧没有构造它们的能力。
  lateinit var title: String
  lateinit var body: String
}

@TauriPlugin
class PlatformPlugin(private val activity: Activity) : Plugin(activity) {

  override fun load(webView: WebView) {
    // NotificationChannel 是 API 26 才有的类，minSdk 24 必须分支。
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      notifications().createNotificationChannel(
        NotificationChannel(MESSAGES_CHANNEL, "oschat 消息", NotificationManager.IMPORTANCE_DEFAULT)
          .apply { lockscreenVisibility = Notification.VISIBILITY_PRIVATE }
      )
    }
  }

  @Command
  fun setKeepAlive(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(KeepAliveArgs::class.java)
      val intent = Intent(activity, KeepAliveService::class.java)
      if (args.on) {
        // API < 26 没有 startForegroundService；那条路上服务只是普通后台服务，24/25 也活得住几天。
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          activity.startForegroundService(intent)
        } else {
          activity.startService(intent)
        }
      } else {
        activity.stopService(intent)
      }
    } catch (e: Exception) {
      // 固定短语，不打 e.message（spec §8：上游原文不上日志）。被拒时服务多半本就在跑，保留即可（spec §9）。
      Log.w(TAG, "keepalive start rejected")
    }
    // 返回值本档不带语义（Rust 侧只在 Err 时记 warn）。
    invoke.resolve(JSObject())
  }

  @Command
  fun notifyMessage(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(NotifyArgs::class.java)
      // 前台抑制（U58）：app 正在自己前面时不再多弹一条，会话流照旧出现。
      val inForeground =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
      if (!inForeground) {
        val builder = baseBuilder()
        val notification = builder
          .setSmallIcon(R.drawable.ic_stat_oschat)
          .setContentTitle(args.title)
          .setContentText(args.body)
          .setVisibility(Notification.VISIBILITY_PRIVATE)
          .setAutoCancel(true)
          .setContentIntent(
            PendingIntent.getActivity(
              activity,
              0,
              Intent(activity, MainActivity::class.java),
              PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
          )
          .build()
        // 递增 id：多条消息各留一条，不互相顶掉。
        notifications().notify(MSG_ID.getAndIncrement(), notification)
      }
    } catch (e: Exception) {
      Log.w(TAG, "message notify rejected")
    }
    invoke.resolve(JSObject())
  }

  // Notification.Builder 的渠道形是 API 26 才有的构造，minSdk 24 必须分支（spec §4）。
  // 注解整条挂在函数上：块表达式末尾的注解不是 Kotlin 的稳定写法。
  @Suppress("DEPRECATION")
  private fun baseBuilder(): Notification.Builder =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) Notification.Builder(activity, MESSAGES_CHANNEL)
    else Notification.Builder(activity)

  private fun notifications(): NotificationManager =
    activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  companion object {
    private const val TAG = "oschat-platform"
    const val MESSAGES_CHANNEL = "oschat_messages"
    val MSG_ID = AtomicInteger(1)
  }
}
```

- [ ] **Step 2: `KeepAliveService.kt`**

```kotlin
// M3b 平台面（spec §3）：remoteMessaging 类型的常驻前台服务。
// 为什么不是 dataSync：那条对 targetSdk ≥ 15 有「24 小时内累计 6 小时」的硬时限，超时不调 stopSelf 就抛
// RemoteServiceException；remoteMessaging 无时限、不需要任何 runtime 权限，官方定义就是「设备间传文本消息」。
// 文案静态 = 零轮询：本服务不读状态、不计数、不定时刷新通知（用户的 standing rule 在这里同样成立）。
package com.oschat.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

class KeepAliveService : Service() {

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // 必须在 startForegroundService 之后 5s 内起前台，否则系统 ANR/崩——这里放在开跑第一行。
    asForeground()
    return START_STICKY
  }

  private fun asForeground() {
    val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      // 渠道在 service 里自建：服务可能被系统单独复活（START_STICKY），那时 load() 未必跑过。
      nm.createNotificationChannel(
        NotificationChannel(
          KEEPALIVE_CHANNEL,
          "oschat 圈子连接",
          NotificationManager.IMPORTANCE_LOW, // 不响、不弹 heads-up（spec §9 观感那条）
        )
      )
    }
    val notification = baseBuilder()
      .setSmallIcon(R.drawable.ic_stat_oschat)
      .setContentTitle("oschat")
      .setContentText("正在维持圈子连接")
      .setOngoing(true)
      .setContentIntent(
        PendingIntent.getActivity(
          this,
          1,
          Intent(this, MainActivity::class.java),
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      )
      .build()
    // 裁决 R-4：三参重载只在 API ≥ 34 用。remoteMessaging 这个类型位是 API 34 才进 framework 枚举，
    // 在 29–33 上 manifest 里那个值解析成 0，把常量传进去走的是「类型未声明」的校验分支——那是崩，不是忽略。
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      startForeground(NOTIF_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
    } else {
      startForeground(NOTIF_ID, notification)
    }
  }

  // 同上：渠道形构造是 API 26 才有，minSdk 24 必须分支；注解挂函数上。
  @Suppress("DEPRECATION")
  private fun baseBuilder(): Notification.Builder =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) Notification.Builder(this, KEEPALIVE_CHANNEL)
    else Notification.Builder(this)

  companion object {
    const val KEEPALIVE_CHANNEL = "oschat_keepalive"
    private const val NOTIF_ID = 4_711
  }
}
```

- [ ] **Step 3: 单色气泡 `ic_stat_oschat.xml`**

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- 状态栏小图标：单色（白），前台服务与消息通知共用（spec §5）。
     形状 = 带尾巴的气泡：M(3,4) → 右 18 → 下 12 → 左 11 → 尾巴 4×4 → 上回 → 收到 x=3 → 闭。 -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"
    android:viewportWidth="24"
    android:viewportHeight="24">
  <path
      android:fillColor="#FFFFFFFF"
      android:pathData="M3,4h18v12h-11l-4,4v-4H3z" />
</vector>
```

- [ ] **Step 4: manifest 增量**

`AndroidManifest.xml` 里 `<uses-permission android:name="android.permission.INTERNET" />` 之后补三条（同一层，仍在 `<manifest>` 下）：

```xml
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING" />
    <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
```

`<application …>` 内、`<activity>` 与 `<provider>` 之间加一条服务声明（**属性全写在一行**，方便 Task 6 的门按元素整体断言；合并器会把 `.KeepAliveService` 补全成 `com.oschat.app.KeepAliveService`）：

```xml
        <service android:name=".KeepAliveService" android:exported="false" android:foregroundServiceType="remoteMessaging" />
```

- [ ] **Step 5: 只跑 Kotlin 编译，不要整包**

先列一遍可用的 compile task（AGP 9 的变体名要实测，不猜）：

```bash
cd crates/app/gen/android && ./gradlew :app:tasks --all 2>/dev/null | grep -iE 'compile.*Kotlin'
```

再跑 debug 变体那一条（变体名可查：上一轮构建留的目录就是 `app/build/kotlin/compileUniversalDebugKotlin`，与门里 merged manifest 的 `merged_manifest/universalDebug` 同一口径）：

```bash
cd crates/app/gen/android && ./gradlew :app:compileUniversalDebugKotlin
```

Expected: `BUILD SUCCESSFUL`。若上一步的列表里给出的名字不是 `compileUniversalDebugKotlin`，以列表为准并在报告里写明实测名。这一步只编译 Kotlin + 处理资源，不需要 `libapp.so`，所以能把 R-4/R-5 那两处「编译器才看得见」的问题（`ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING` 在 compileSdk 37 里存不存在、`R.drawable.ic_stat_oschat` 的 id、`ProcessLifecycleOwner` 的可解析性）在 1 分钟内量出来，而不是等 Task 6 的整包。
若 gradle 报 `rust` 相关任务缺失才导致失败（它把 cargo 编进依赖图了），就跳过这一步、把这几项留给 Task 6，并在报告里写明跳过。

- [ ] **Step 6: Commit**

```bash
git add crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt \
        crates/app/gen/android/app/src/main/java/com/oschat/app/KeepAliveService.kt \
        crates/app/gen/android/app/src/main/res/drawable/ic_stat_oschat.xml \
        crates/app/gen/android/app/src/main/AndroidManifest.xml
git commit -m "feat(m3b): Kotlin 侧 PlatformPlugin + KeepAliveService（remoteMessaging）+ 单色气泡与三条权限"
```

#### 已知缺陷登记（终审）

终审在这两个文件里认出四条缺陷。**本档按写法原样继承（as written）**：它们都在已封板的产物里，
任何一条的修复都要再动 `crates/` ⇒ 触发下一次合法重编，而本轮唯一一次重编已在 `ac8a8e3` 花掉。
这里只登记，不改上面 Task 5 的 Kotlin 代码块。判据/取证面见 `docs/superpowers/m3-acceptance.md` §7.1–§7.2。

- **I1 · 系统回收后的幽灵常驻通知**（`KeepAliveService.kt:22-25`）：`onStartCommand` 无条件
  `asForeground()` 再回 `START_STICKY`，且 `:44` `setOngoing(true)`。被 LMK/「系统回收」杀掉后系统会带
  `intent == null` 复活服务 ⇒ 服务在没有 Rust 侧入圈状态的情况下重新挂上「正在维持圈子连接」，
  用户滑不掉（ongoing），只有 force-stop 能收。验收面探针见 §7.2 L-1（`adb shell am kill com.oschat.app`）。
  修复=下一个重编的 (a)：回 `START_NOT_STICKY`（或 `intent == null` 时不 `asForeground()`）。
- **I3 · Rust↔Kotlin 的 `on` 键是隐式契约**（`PlatformPlugin.kt:28` + tauri `PluginManager.kt:53-54`）：
  `KeepAliveArgs.on` 有默认值 `false`，且上游解析器关掉了 `FAIL_ON_UNKNOWN_PROPERTIES`。
  于是 Rust 侧一旦把载荷键改名（`on`→别的），Kotlin 不报错、按 `false` 走 `stopService` 分支，
  然后 `:72` 照样 `invoke.resolve()`——**停服却报成功，日志一行没有**。Rust 单测只钉 `title`/`body`，没钉 `on`。
  修复=下一个重编的 (c)（必显字段或 Rust 侧 pinned-key 断言）。
- **I4（Kotlin 侧的一半）· Kotlin 的拒绝永远不会变成 Rust 的 WARN**（`PlatformPlugin.kt:67-70`、`:102-104`）：
  两条 `@Command` 都是 `catch → Log.w(TAG, 固定短语) → invoke.resolve()`。Rust 那两个 warn 只在插件没注册时触发，
  所以「0 条 Rust WARN」不是「前台服务起干净」的证据；证据只能来自 logcat，且必须按 §7.1 的**三条 tag** 抓。
  `oschat-platform` 有 call site（`:69`、`:103`，TAG 在 `:119`）；**`oschat-service` 目前没有 call site**
  （`KeepAliveService.kt` 整个文件不打日志、没有 TAG），那条 tag 恒 0 行是事实、不是漏抓。
  修复=下一个重编的 (g)：服务侧补 TAG 与关键分支日志。
- **I2（写法面的一半）· `stop` 只能尽力而为**：`setKeepAlive(on=false)` 走 `activity` 上的
  `stopService`（`:65`），而 Exit 路径上 Activity 可能已经没了（详见 Task 7 那条登记）。
  本档不改成同步阻塞——那会死锁主线程。

---

### Task 6: 门的同步 + 一次合法重编

**Files:**
- Modify: `scripts/m3/android_apk.sh`（`:118-121` 那一段：三条存在性断言、白名单、新增结构断言）
- Create: `scripts/m3/narrow_viewport.sh`（真机门，需要 USB；**不进**本脚本）

**Interfaces:**
- Consumes: Task 5 落地的 manifest 事实（元素名、属性串、权限名）
- Produces: 装机用的 debug APK（本档唯一一次合法重编）+ 一条「多出来的权限即红」的纪律扩展

- [ ] **Step 1: 权限集同步（红线不变，多一条即红）**

`scripts/m3/android_apk.sh` 的 `:118-121` 现在是这样：

```bash
grep -Fxq 'android.permission.INTERNET' <<<"$PERMS" \
  || { echo "merged manifest 里没有 android.permission.INTERNET——网络面直接瘫，spec §4 红线"; exit 1; }
BAD=$(echo "$PERMS" | grep -vE '^(android\.permission\.INTERNET|com\.oschat\.app\.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION)$' || true)
test -z "$BAD" || { echo "多出未申请过的权限（spec §4 红线）：$BAD"; exit 1; }
```

替换成（`PERMS` 已被 sed 剥成裸名 + `sort -u`，所以逐条 `grep -Fxq` 走 here-string；`BAD` 的白名单只加同名三条，`DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` 那条既有豁免保留）：

```bash
grep -Fxq 'android.permission.INTERNET' <<<"$PERMS" \
  || { echo "merged manifest 里没有 android.permission.INTERNET——网络面直接瘫，spec §4 红线"; exit 1; }
# M3b 平台面（spec §7）：三条新申请逐条断言（不拼一条正则）——漏哪条就说哪条。
# here-string 而不是 `echo "$PERMS" | grep -q`：后者首命中即退出会让 echo 收 SIGPIPE(141)，pipefail 下是假红。
for P in android.permission.FOREGROUND_SERVICE \
         android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING \
         android.permission.POST_NOTIFICATIONS; do
  grep -Fxq "$P" <<<"$PERMS" \
    || { echo "merged manifest 里没有 $P——前台服务/通知起不来（spec §5 那三条申请少了这一条）"; exit 1; }
done
BAD=$(echo "$PERMS" | grep -vE '^(android\.permission\.(INTERNET|FOREGROUND_SERVICE|FOREGROUND_SERVICE_REMOTE_MESSAGING|POST_NOTIFICATIONS)|com\.oschat\.app\.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION)$' || true)
test -z "$BAD" || { echo "多出未申请过的权限（spec §4 红线）：$BAD"; exit 1; }
```

注一：`BAD` 那行仍走 `echo | grep -v`（**没有** `-q`，读尽输入不死管），既有形不动。
注二：`POST_NOTIFICATIONS` 是申在 manifest 里但本档**不写运行时请求路径**（这台是 API 31，通知默认可发；spec §9 已如实登记）。它在白名单里就是「申了、只在 13+ 用」的事实，不是遗漏。

- [ ] **Step 2: 服务声明的结构断言**

紧接 Step 1 那三行之后插入（这一段本身落在脚本的步骤④里，形沿用品步骤⑤ dev hook 那段的「node + `|| true` + `test -n`」；`$MM` 是文件参数，不吃 stdin）：

```bash
# M3b 平台面（spec §7）：`<service>` 必须**一个元素里**同时含服务名、exported="false"、remoteMessaging。
# 按元素整体匹配（`<service\b[^>]*>`，[^>] 能吃换行）而不是按行——合并器可能重排属性换行，
# 也可能把 `.KeepAliveService` 补全成 `com.oschat.app.KeepAliveService`，所以只按子串判、不假设相对形式。
# 「恰好一条」同时钉住两件事：声明在（少一条即红），以及没人偷偷加第二条服务（多一条也即红）。
SVC=$(node -e '
const fs = require("fs");
const xml = fs.readFileSync(process.argv[1], "utf8");
const tags = xml.match(/<service\b[^>]*>/g) || [];
const hit = tags.filter(t => t.includes("KeepAliveService")
  && t.includes("android:exported=\"false\"")
  && t.includes("android:foregroundServiceType=\"remoteMessaging\""));
if (hit.length !== 1) {
  throw new Error("KeepAliveService 的声明应为恰好一条（含 exported=false + remoteMessaging），" +
                  "实际命中 " + hit.length + " 条 / <service> 元素共 " + tags.length + " 条");
}
console.log("service 声明 = " + hit[0].replace(/\s+/g, " "));
' "$MM" || true)
test -n "$SVC" || { echo "④ 没能确认 KeepAliveService 声明（上一条 node 的报错就是原因）"; exit 1; }
echo "$SVC"
```

- [ ] **Step 3: 新真机门 `scripts/m3/narrow_viewport.sh`**

```bash
#!/usr/bin/env bash
# M3b 平台面真机门（spec §6/§7）：窄屏不许有横向溢出。
# 判据：document.body.scrollWidth <= visualViewport.width（§1 完成判据 4）。
# 需要：手机插着（USB 调试）+ oschat 在跑 + debug APK（WebView 自带 devtools socket，不必重编、不装任何东西）。
# **不进** android_apk.sh——那条构建门不许依赖设备；口径同 scripts/m1/hub_preflight.sh 那种「可单跑的门」。
# 跑法：bash scripts/m3/narrow_viewport.sh（仓库根）
set -euo pipefail
cd "$(dirname "$0")/../.."
[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"

ADB="${ANDROID_HOME:?ANDROID_HOME 未设（~/.zshenv）}/platform-tools/adb"
OUT=${OUT_DIR:-docs/superpowers/capture/m3b-platform-$(date +%F)}
mkdir -p "$OUT"
TMP=$(mktemp -d)
FORWARDED=0
# 一条 EXIT 兜两件 cleanup：门红在中间一步时也不许把 forward 与临时目录留在那儿。
trap 'if [ "$FORWARDED" = 1 ]; then "$ADB" forward --remove tcp:9222 >/dev/null 2>&1 || true; fi; rm -rf "$TMP"' EXIT
step() { echo; echo "== $*"; }

step "① app 必须在跑（devtools socket 名字里带 pid）"
# `|| true` 是必需的：adb 在 app 没跑时返回 1，set -euo pipefail 会让脚本死在赋值那行、
# 根本不走到下面那句人话（同仓 pipefail 教训的一类）。
# tr -d '\r' 也是必需的：adb shell 的行尾是 CRLF，带 \r 的 pid 拼进正则永远匹配不上。
PID=$("$ADB" shell pidof com.oschat.app 2>/dev/null | tr -d '\r' | awk '{print $1}' || true)
test -n "$PID" || { echo "com.oschat.app 没在跑——先 adb shell am start -n com.oschat.app/.MainActivity"; exit 1; }
UNIX=$("$ADB" shell cat /proc/net/unix | tr -d '\r' || true)
# grep -m1（命中即自己退出）+ here-string：`grep -q` 首命中即退出会让上游收 SIGPIPE(141)，pipefail 下是假红。
SOCK=$(grep -m1 -oE "webview_devtools_remote_${PID}" <<<"$UNIX" || true)
test -n "$SOCK" || { echo "pid=$PID 的 webview devtools socket 找不到——这条 APK 不是 debug 构建？"; exit 1; }
# 先摘掉**别人留下的** tcp:9222：上一次这条门被 `kill -9` 时 EXIT trap 没跑，那条 forward 还挂在那儿——
# 下面这条 forward 会照样成功、② 从那口**旧** socket 取出一个过期 target 而不是变红（静默错位比红更坏）。
# grep 走 here-string + `-m1`（同上面 SOCK= 那条纪律）：`grep -q` 首命中即退出会让上游收 SIGPIPE(141)，pipefail 下是假红。
FWD=$("$ADB" forward --list 2>/dev/null | tr -d '\r' || true)
grep -m1 'tcp:9222 ' <<<"$FWD" >/dev/null && "$ADB" forward --remove tcp:9222 >/dev/null 2>&1 || true
"$ADB" forward tcp:9222 "localabstract:$SOCK"
FORWARDED=1
echo "socket=$SOCK pid=$PID"

step "② 取 page target 的 webSocketDebuggerUrl"
JSON=$(curl -s http://127.0.0.1:9222/json || true)
test -n "$JSON" || { echo "② 9222 上没东西——forward 没成？"; exit 1; }
WS=$(node -e '
const j = JSON.parse(process.argv[1]);
const p = j.find(t => t.type === "page");
if (!p) throw new Error("/json 里没有 type=page 的 target");
console.log(p.webSocketDebuggerUrl);
' "$JSON" || true)
test -n "$WS" || { echo "② 拿不到 webSocketDebuggerUrl（上一条 node 的报错就是原因）"; exit 1; }
echo "target=$WS"

step "③ Runtime.evaluate 读三个量"
# Node 内建 WebSocket（v24 起无需 flag）——不新增任何 npm 依赖。
cat > "$TMP/cdp.mjs" <<'EOF'
// 顶部一条 20s 硬超时：socket 连上了、`Runtime.evaluate` 却永不返回（WebView 卡死——正是这一档会出的那种失败）
// 时，没有它这条门就**无限挂着**：既不给红也不给绿。走 stderr 的一行话 + `exit 1`，
// 于是 READ 是空的，由下面 ③ 那条 guard 把人话打出来——门变成红，而不是变成悬案。
setTimeout(() => { console.error('③ CDP 超时'); process.exit(1) }, 20000);
const [wsUrl, expr] = [process.env.CDP_WS, process.env.CDP_EXPR];
const ws = new WebSocket(wsUrl);
let id = 0;
const pending = new Map();
const send = (method, params) =>
  new Promise((res, rej) => { const i = ++id; pending.set(i, { res, rej }); ws.send(JSON.stringify({ id: i, method, params })); });
ws.onopen = async () => {
  try {
    const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) console.log('THROW: ' + JSON.stringify(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text));
    else console.log(JSON.stringify(r.result.value));
  } catch (e) {
    console.log('ERR ' + e.message);
  }
  ws.close();
  process.exit(0);
};
ws.onmessage = (ev) => { const m = JSON.parse(ev.data); const p = pending.get(m.id);
  if (p) { pending.delete(m.id); m.error ? p.rej(new Error(JSON.stringify(m.error))) : p.res(m.result); } };
ws.onerror = () => { console.log('WS-ERROR (is adb forward alive?)'); process.exit(1); };
EOF
EXPR='(() => {
  const vw = visualViewport.width;
  const tb = document.querySelector(".toolbar");
  const over = [];
  for (const el of document.querySelectorAll("body *")) {
    const r = el.getBoundingClientRect();
    if (r.right > vw + 0.5) over.push(el.tagName + "." + (el.className || "-") + "@" + Math.round(r.right));
  }
  return {
    innerWidth: innerWidth,
    visualWidth: vw,
    bodyScrollWidth: document.body.scrollWidth,
    docScrollWidth: document.documentElement.scrollWidth,
    toolbarRight: tb ? tb.getBoundingClientRect().right : null,
    hint: document.querySelector(".hint") ? document.querySelector(".hint").textContent : null,
    overflowers: over.slice(0, 8),
    overflowerCount: over.length,
  };
})()'
READ=$(CDP_WS="$WS" CDP_EXPR="$EXPR" node "$TMP/cdp.mjs" || true)
# cdp.mjs 把失败打成一行话（`THROW: …` / `ERR …` / `WS-ERROR …`），不是 JSON；
# 不在这里拦的话，④ 的 JSON.parse 会抛一堆 Node 栈，把「forward 没成 / socket 断了」这种人话盖掉。
# `|| true` 是这条 guard 能生效的前提：`ws.onerror` 走 `process.exit(1)`，set -e 下失败赋值会当场终止，
# 那一行话连同 `READ` 一起被丢掉、下面这个 case 永远不执行——本脚本最可能红的路径就成了一场静默死亡。
case "$READ" in
  '{'*) ;;
  *) echo "③ CDP 没给出读数：$READ"; exit 1;;
esac
echo "$READ" | tee "$OUT/narrow-viewport.json"

step "④ 断言 scrollWidth <= visualViewport.width"
node -e '
const r = JSON.parse(process.argv[1]);
if (typeof r.bodyScrollWidth !== "number" || typeof r.visualWidth !== "number") {
  throw new Error("读数不成立，判不了：\n" + JSON.stringify(r));
}
if (r.bodyScrollWidth > r.visualWidth) {
  throw new Error("横向溢出仍在：body.scrollWidth " + r.bodyScrollWidth + " > visualViewport.width " +
                  r.visualWidth + "（布局视口 innerWidth " + r.innerWidth + "，越界元素 " +
                  r.overflowerCount + " 个：" + r.overflowers.join(" / ") + "）");
}
console.log("PASS scrollWidth " + r.bodyScrollWidth + " <= visualWidth " + r.visualWidth +
            "（innerWidth " + r.innerWidth + "，toolbar.right " + r.toolbarRight + "，hint「" + r.hint + "」）");
' "$READ"

step "⑤ 截图落盘"
"$ADB" exec-out screencap -p > "$OUT/narrow-viewport.png"
ls -l "$OUT/narrow-viewport.png"
echo
echo "NARROW VIEWPORT GATE PASS: 无横向溢出（抽屉与底栏的观感归 U59 肉眼）"
```

- [ ] **Step 4: 语法检查新脚本（不跑它——它要插着的手机）**

Run: `bash -n scripts/m3/narrow_viewport.sh && chmod +x scripts/m3/narrow_viewport.sh && echo SYNTAX_OK`
Expected: `SYNTAX_OK`
Run: `bash -n scripts/m3/android_apk.sh && echo SYNTAX_OK`
Expected: `SYNTAX_OK`
（真正跑 `narrow_viewport.sh` 归 Task 7——USB 不在的时候它就是红，而且红的不是产品。）

- [ ] **Step 5: 跑一次门 = 本档唯一一次合法重编**

Run: `bash scripts/m3/android_apk.sh`
Expected: 五步全绿 + `M3a APK GATE PASS`，其中④那一段要看得见：
- `uses-permission 申请集：` 里四条 `android.permission.*`（INTERNET / FOREGROUND_SERVICE / FOREGROUND_SERVICE_REMOTE_MESSAGING / POST_NOTIFICATIONS）+ `com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`；
- 新增那行 `service 声明 = <service android:name="com.oschat.app.KeepAliveService" android:exported="false" android:foregroundServiceType="remoteMessaging" …>`。

**红的时候不许改断言去迁就产物**：门说的「多出来的权限即红」与「恰好一条」都是本轮故意加严的纪律，失败原因要么在产品侧（manifest/Kotlin），要么在门侧的匹配形（比如合并器换了属性顺序）——只有后者可以改门，并在提交说明里写清改了哪半截。
把 APK 的 mtime/尺寸两行读数抄进 Task 7 的台账（门自己会打 `stat` + `shasum -a 256`）。

- [ ] **Step 6: Commit**

```bash
git add scripts/m3/android_apk.sh scripts/m3/narrow_viewport.sh
git commit -m "feat(m3b): 门覆盖平台面——权限白名单加三条 + KeepAliveService 结构断言（恰好一条），外加窄屏真机门"
```

---

### Task 7: 既有门复量 + 装机 + 真机回归 U56–U60 + 台账回填

**Files:**
- Modify: `docs/superpowers/m3-acceptance.md`（新增 `## 7. 平台面（U56–U60）`）
- Modify: `docs/superpowers/m2-app-acceptance.md`（§9 续一段台账）
- Create: `docs/superpowers/capture/m3b-platform-<日期>/`（取证落盘）

**Interfaces:**
- Consumes: Task 6 产出的 APK、Task 6 的新脚本
- Produces: 验收事实与台账读数

- [ ] **Step 1: 既有门全部复量（设备无关，先跑）**

```bash
bash scripts/m5/lan_e2e.sh            # ①cargo test --workspace ②node --test ③vite build ④gzip ⑤release 编译
bash scripts/m2/integration_local.sh  # M2 G1–G7
bash scripts/m2/cross_check.sh        # M2 G8（要 docker；起不来就如实登记「G8 本轮未复量」，不许沉默跳过）
bash scripts/m2/ui_budget.sh          # 单独再打一次 gzip 读数（Task 4 Step 7 那次要能对上）
```
Expected: 全绿。**每一门的最后一行 PASS 文案与 gzip 字节数都抄进台账**（spec §1 完成判据 5 要求「读数复量，不凭印象」）。

- [ ] **Step 2: 装机**

```bash
adb devices                                   # 没有设备就停在这里，向用户要 USB
adb install -r crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
adb shell am start -n com.oschat.app/.MainActivity
```

- [ ] **Step 3: U56——已入圈后服务活着 + 息屏 5 分钟不丢消息**

入圈是既有态（手机已在圈里；若不在，先按 `m3-acceptance.md` §1 那两条走，那是用户的操作）。

```bash
adb shell dumpsys activity services com.oschat.app | grep -A 12 'KeepAliveService'
```
Expected 读数：条目存在、`foregroundId=4711`（或 `isForeground=true` 那一格非零）、`foregroundServiceType=0x…`/`remoteMessaging`。
然后：**亮屏时**请用户在 Mac 侧发一条文本给手机，确认可见 → 息屏 → 等 5 分钟 → 亮屏。

```bash
adb shell input keyevent 223                                   # POWER = 息屏
sleep 300                                                      # 一次性等待，不是轮询
adb shell input keyevent 224; adb shell input keyevent 82      # 亮屏 + 解锁滑开
adb shell dumpsys notification --noredact | grep -e oschat_messages -e '发来了一条消息' -e '正在维持圈子连接'
```
Expected：通知栏里有「<发方显示名> / 发来了一条消息」那一条，且常驻那条也在。
收件事实由用户在屏幕上判（会话流里出现那一条 = 通过）；**判定归用户，取证归 adb**。
息屏窗口里那一条消息的发送动作要用户配合（Mac 侧点发送）——这是唯一必须人做的一步。

- [ ] **Step 4: U57——退圈后服务消失**

```bash
adb shell dumpsys activity services com.oschat.app | grep -c KeepAliveService   # 退圈前：1
```
用户在手机上点「退出圈子」确认后：
```bash
adb shell dumpsys activity services com.oschat.app | grep -c KeepAliveService   # 退圈后：0
adb shell dumpsys notification | grep -c oschat                                  # 常驻通知翻掉
```
Expected: 第一条从 1 变 0；顶栏回到未入网态（肉眼）。
（这条做完手机就不在圈里了——U56 的取证要在退圈**之前**跑完。）

- [ ] **Step 5: U58——app 在前台时不多弹一条**

手机停在 app 前台，Mac 侧发一条文本：
```bash
adb shell dumpsys notification --noredact | grep -c '发来了一条消息'   # 前后差应为 0
```
Expected: 计数不变（前台抑制生效），会话流里那条照常出现（肉眼）。

- [ ] **Step 6: U59——窄屏门 + 截图**

```bash
bash scripts/m3/narrow_viewport.sh
```
Expected: `NARROW VIEWPORT GATE PASS: 无横向溢出`，`$OUT/narrow-viewport.json` 里 `bodyScrollWidth <= visualWidth`（预期 374 ≤ 374.22）、`hint` 是「输入后点发送」、`overflowerCount` 为 0。
肉眼看 `narrow-viewport.png`：底栏两行居中、不切右边界。
**若 `overflowers` 非空但 `scrollWidth` 已收平**——登记，不现场加 CSS 规则（本档的 CSS 增量已在 spec §6 钉死为两条；第三条要新判断，属下一档）。

- [ ] **Step 7: U60——拔电深睡那一发（只能用户跑）**

请用户：拔 USB → 入圈 → 息屏 20 分钟期间从 Mac 发一条 → 回 app 看那条。
判据（spec §7 原文）：消息到达 = 通过；进程被杀且重开才收到 = 登记为已知限制（华为省电黑名单不归 app 管）。
这一发的读数由用户口述、我落档；USB 充电会抑制 Doze，所以本档上一轮没收到它。

- [ ] **Step 8: 验收清单成文**

`docs/superpowers/m3-acceptance.md` 末尾（现在最后一节是 `## 6. 本轮登记给 M3b 的项…`）追加一节，条目格式沿用 §3 那种 `- [ ] **U56 …**` + `操作/期望/判定` 三格：

```markdown
## 7. 平台面（U56–U60）

设计：`specs/2026-10-15-m3b-android-platform-design.md` §7。装机与取证由 agent 经 adb 自动化，**判定是用户肉眼**。
前置：本档的 APK（`scripts/m3/android_apk.sh` 五步全绿那一次产物）、手机插着、手机已在圈里。

- [ ] **U56 已入圈 → 前台服务活着；息屏 5 分钟那一发不丢**
  操作：`adb shell dumpsys activity services com.oschat.app | grep -A 12 KeepAliveService` →
  亮屏时 Mac 发一条（确认亮屏可见）→ `adb shell input keyevent 223` 息屏 → 等 5 分钟 → 亮屏解锁 →
  Mac 再发一条 → `adb shell dumpsys notification --noredact | grep -e oschat_messages -e 发来了一条消息`。
  期望：`KeepAliveService` 条目在、`foregroundId` 非零；通知栏出现「<发方显示名> / 发来了一条消息」；
  亮屏后收件箱里有息屏期间那一条。
  判定：**待跑 / 结果**。

- [ ] **U57 退圈 → 服务从 dumpsys 里消失、常驻通知翻掉**
  操作：退圈前 `… | grep -c KeepAliveService`（应为 1）→ 手机上确认退圈 → 再数一次。
  期望：0；常驻那条翻掉；顶栏回到未入网态。
  判定：**待跑 / 结果**。（做完这条手机就不在圈里了——U56 的取证必须在它之前跑完。）

- [ ] **U58 app 在前台时来消息 → 通知栏不多弹一条**
  操作：手机停在 app 前台，Mac 发一条；前后各数一次 `dumpsys notification --noredact | grep -c 发来了一条消息`。
  期望：计数不变（`ProcessLifecycleOwner` 前台抑制），会话流照旧出现那一条。
  判定：**待跑 / 结果**。

- [ ] **U59 窄屏无横向溢出（`scripts/m3/narrow_viewport.sh` 绿 + 截图）**
  期望：`body.scrollWidth <= visualViewport.width`（374 ≤ 374.22）、`.hint` 文本是「输入后点发送」、
  越界元素计数 0；肉眼看底栏两行居中、抽屉右边界在屏内。
  判定：**待跑 / 结果**。

- [ ] **U60 拔电深睡 20 分钟那一发（只能用户跑）**
  操作：拔 USB → 入圈 → 息屏 20 分钟，期间 Mac 发一条 → 回 app。
  期望：消息到达 = 通过；进程被杀且重开才收到 = 登记（华为黑名单不归 app 管，spec §9）。
  判定：**待用户口述，agent 落档**。USB 充电抑制 Doze，这是上一档唯一没收到的混淆因子。
```

- [ ] **Step 9: 台账回填**

`docs/superpowers/m2-app-acceptance.md` §9 续一段，逐条给（**只写查得到的事实**，读数全部来自本轮的 stdout）：
- 四门复量结果与 gzip 字节数（Step 1）；
- `android_apk.sh` 五步绿的那一次 APK mtime/尺寸 + 权限集五条 + `service 声明` 那一行（Step 5 of Task 6）；
- U56–U60 的判定与 adb 取证原文（服务条目、通知计数、`narrow-viewport.json`）；
- 归档计数：`capture/m3b-platform-<日期>/` 里落了几份、卫生扫描（`grep -rniE 'secret|device_token|intro' docs/superpowers/capture/m3b-platform-<日期>/` 应为空命中）；
- 已知限制原样带过：API ≥ 33 的 `POST_NOTIFICATIONS` 运行时请求未写（换 13+ 设备前必须补 `PermissionHelper`）。

- [ ] **Step 10: Commit（文档轮）**

```bash
git add docs/superpowers/m3-acceptance.md docs/superpowers/m2-app-acceptance.md docs/superpowers/capture/m3b-platform-<日期>/
git commit -m "docs(m3b): 平台面真机回归 U56–U60 成文 + 台账回填（四门复量、门读数与已知限制）"
```

#### 已知缺陷登记（终审）

终审对本 Task 的取证面与判定面认出三条。同样**按写法继承**：修复要么动 `crates/`（下一次合法重编），
要么动门的判据（门已在本档唯一一次重编里跑绿）。登记落点：`docs/superpowers/m3-acceptance.md` §7.1、§7.2 L-1/L-2/L-3/L-4；
下面正文里的 **(a)/(b)/(g)** 那几个字母所属的「下一次合法重编必须带的包」权威清单在同档 **§7.3**（入仓，不依赖 SDD 工作区）。

- **I2 · Exit 路径上的「停服」只是尽力而为**：`RunEvent::Exit` 那发 `set_keep_alive(false)`
  （`crates/app/src/lib.rs:198`）经 `run_on_android_context` 投递到 wry 主线程管道
  （`wry-0.57.0/src/android/main_pipe.rs`），而 tauri 的 Exit 分支不等这条回调
  （`tauri-2.12.3/src/app.rs:580`）；`PlatformPlugin` 用的是 `activity` 句柄，
  `OnDestroy` 后 `run_on_android_context` 只会拿 tao 的 `NoAvailableActivity`
  （`tao-0.37.1/src/platform_impl/android/mod.rs:139`，`lib.rs:217-223` 的 3s `recv_timeout` 同理）。
  ⇒ 正常退圈（前台、Activity 在）能停；进程被系统回收/退出时序不保证停。U57 量的只是前台那条路。
  下一轮 (a) 的 `START_NOT_STICKY` 才是真保证；改成同步阻塞会死锁主线程，不做。
- **I4 · 本 Task 的取证过滤器原本只有一条 tag**：Step 1–5 的 `adb logcat` 口径按 `oschat` 一条写，
  Kotlin 的两条 `Log.w` 用的是 `oschat-platform`（`PlatformPlugin.kt:69`、`:103`，TAG 在 `:119`），
  服务侧还有 `oschat-service`。宽到三条是**取证面**修复（已落 §7.1，不动判据、不动脚本通过线）。
  注意：`oschat-service` 现在**没有 call site**（`KeepAliveService.kt` 不打日志），0 行是事实不是漏抓，补日志是下一轮 (g)。
- **I5 · 后台重启那一发没有覆盖**：`platform.rs:49-51` 的判据 + `supervisor.rs:381-391` 的 15s 决策
  会在瞬时错误后退避重发 `set_keep_alive(true)`（`supervisor.rs:147-150`），而 app 在后台时
  `startForegroundService` 会被 API 31+ 拒（`PlatformPlugin.kt:67-69` catch 成固定短语）。
  三个调用点（`supervisor.rs:147`、`commands.rs:471`、`lib.rs:198`）没有一个是「回到前台」。**code-verdict deferred**：
  U56 绿不得被读成覆盖后台重启；spec §9 那一行的原判据只对首次启动成立（已改）。修复=下一轮 (b)。
- **判定诚实性的三条前置**（不改脚本通过线）：U58 要「屏幕常亮 + app 在前台」（`PlatformPlugin.kt:80-81` 读
  `isAtLeast(RESUMED)`，息屏就会翻判据）；U56 的 `keyevent 82` 当解锁用要求这台机没设 PIN/图案；
  U59 的 `hint` 与 `overflowerCount` 是**读数、非门**，唯一门是 `bodyScrollWidth <= visualWidth`。

---

## 执行顺序与依赖

`1 → 2 → 3`（Rust 链，每步都跑两个 target）→ `4`（前端，独立，只依赖既有 `state.circle.platform`）→ `5`（Kotlin，依赖 2 定死的字符串）→ `6`（门 + **唯一一次**重编，依赖 1–5 全部落地）→ `7`（复量 + 装机 + 真机 + 文档）。

Task 4 可以在 1–3 任意时刻并行，但**必须早于 Task 6**——dist 是在 `android_apk.sh` 步骤②里 vite build、再被 custom-protocol 嵌进 `libapp.so` 的；前端晚于那次构建就是第二次重编，本档口径立刻破。
