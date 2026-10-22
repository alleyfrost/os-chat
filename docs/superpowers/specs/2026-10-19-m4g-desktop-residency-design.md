# M4g 桌面发布与常驻面 设计

日期：2026-10-19 ｜ 上位 spec：`2026-10-10-oschat-cross-device-sync-design.md` §6（桌面形态）、§5（通知）、§10（M4 打磨发布）
现状起点：`crates/app/tauri.conf.json` 里 `bundle.active = false`、`targets = []`；`crates/app/src/` 全仓没有 `on_window_event` / `TrayIconBuilder` / autostart / single-instance 的任何一处；桌面收不到系统通知（Android 侧 `PlatformPlugin.kt` 早有 `MESSAGES_CHANNEL`）。

## 1. 范围与出界

**这一档做的（桌面 = macOS 为主，Linux/Windows 顺带）：**

1. **关窗即隐藏**：点红色 ✕ 不退出进程，数据面继续跑；`RunEvent::Reopen`（Dock 图标点击）与第二个实例的启动都把主窗唤回来。
2. **托盘常驻**：托盘图标 + 菜单「打开 oschat / 退出」；左键单击唤窗。
3. **单实例**：第二个进程不重复起数据面（两套 plane 抢同一份 store 与同一组端口是真损坏），并顺手唤窗。
4. **桌面通知**：收件新增（圈子面与 LAN 面两个发射点）发一条系统通知，正文说清「谁发了什么」。
5. **自启**：设置浮层一条开关，用户点头才往系统登记（默认关）。
6. **可安装的 .app**：`bundle.active` 打开、补齐 bundler 必填元数据，出门一个 `oschat.app`（顺带 .dmg）。

**出界（登记，不在本档）：**

- macOS 服务菜单 / `oschat://` URL scheme / Finder 打开方式（spec §6 第 2 项，要 Swift shim，单开一档）。
- 托盘右键「发送剪贴板文本→某设备」（§6 第 8 行的快捷项，依赖剪贴板读权限与设备选择 UI）。
-  notarization / 开发者证书分发：本机自用不需要，spec §1 已把发布资产判给出界。
- Android 面一字不动（本档所有依赖都关在桌面 cfg 里，见 §2）。

## 2. 依赖怎么关进桌面（这一节是本档的安全前提）

三条插件全部写成 target 专属依赖，不进取件面：

```toml
[target.'cfg(not(any(target_os = "android", target_os = "ios")))'.dependencies]
tauri-plugin-autostart = "2.7.0"
tauri-plugin-notification = "2.7.0"
tauri-plugin-single-instance = "2.5.4"
```

**为什么这样就够了（读的是上游源码，不是印象）**：Android 侧「哪个插件进 gradle、进 merged manifest」由 `tauri-build` 的 `generate_gradle_files` 决定，而它枚举的依据**只有构建脚本发出的 link 指令**——`tauri-build-2.7.2/src/mobile.rs:159-186` 逐条扫环境变量 `DEP_*_ANDROID_LIBRARY_PATH` 拼 `tauri.settings.gradle`。这些变量只有**真的为 android 目标编译了那个插件 crate** 才会出现；target 门一关，android 构建根本不编译它们，build 脚本不跑，gradle 里就没有那一项，manifest 也就没有任何新权限。这正是 M3b 裁决「不用官方 notification 插件」时担心的那条泄漏路径（`RECEIVE_BOOT_COMPLETED` / `WAKE_LOCK`），如今在源头被切断，而不是靠 `manifest_checks.mjs` 事后抓。

另外两条独立成立的旁证：`tauri-plugin-autostart-2.7.0/src/lib.rs:15` 自己就写了 `#![cfg(not(any(target_os = "android", target_os = "ios")))]`；`tauri-plugin-single-instance` 同理只在桌面有实现。

`tauri` 本身只加两个 feature：`tray-icon`（默认关，实测 `tauri-2.12.3/Cargo.toml` 的 `default = [wry, compression, common-controls-v6, dynamic-acl, x11, dbus]` 不含它）与 `image-png`（`Image::from_bytes` 的解码前提）。

**权限面**：三条插件的 Rust API 都走 `Manager`/`Ext` trait，不经 webview IPC ⇒ `capabilities/default.json` 一字不改（那张表管的是前端能调什么）。自启开关是 app 自己的 `#[tauri::command]`，与既有 29 条命令同源，也不需要新权限条目。

## 3. 关窗即隐藏与唤窗

`WindowEvent::CloseRequested { api, .. }` → `api.prevent_close()` + `window.hide()`。窗口**不销毁**，所以：
- 事件循环不会因为「最后一个窗口关了」在 Windows/Linux 上自己收摊（那条路要 Destroyed 才走）；
- 数据面（plane、LAN 面、重试环）本来就挂在 `async_runtime` 上，与窗口生死无关，隐藏后一切照跑；
- `RunEvent::Exit` 那条收尾（`spawn_blocking_shutdown`）只在真正退出时到——托盘「退出」调 `app.exit(0)`，走的正是这条路，不收尾句柄的那条纪律（M3a 立的）不变。

判据抽成纯函数放新模块 `crates/app/src/desktop.rs`：

```rust
pub fn hides_on_close(label: &str) -> bool   // 只有主窗「关窗=隐藏」；别的窗照旧关
pub fn reveals_on_reopen(has_visible_windows: bool) -> bool  // Dock 点击：没有可见窗才唤窗，已有窗时不误伤
```

`reveals_on_reopen` 的判据不是凑数：`RunEvent::Reopen { has_visible_windows }` 是 AppKit 的 `applicationShouldHandleReopen`，用户在 Dock 点一下时若窗口本来可见（正开着），再 `unminimize + show + set_focus` 一次会打断用户的窗口位置/最小化状态。`false` 才唤。

唤窗动作单点成一个函数 `fn reveal_main_window(handle)`：`unminimize()` → `show()` → `set_focus()`，三步都要（只 show 不 unminimize 的话，最小化过的窗唤出来还是缩在 Dock 里）。Reopen、托盘、单实例回调三个入口共用它。

## 4. 托盘

`TrayIconBuilder::with_id("oschat-tray")` + `.tooltip("oschat")` + 图标用 `include_bytes!("../icons/32x32.png")` 走 `Image::from_bytes`（编译期内嵌：不依赖运行时 cwd，也不依赖 bundle 里的 Resources 布局——`.app` 里 `icons/` 并不存在）。`show_menu_on_left_click(false)`，左键=唤窗，右键=菜单：

- 「打开 oschat」 → `reveal_main_window`
- 「退出 oschat」 → `app.exit(0)`

菜单项 id 是判据的一部分（点击分发按 id 匹配），所以 `desktop.rs` 里给出常量 `TRAY_ID` / `TRAY_OPEN_ID` / `TRAY_QUIT_ID`，`tray_action(menu_id) -> TrayAction` 纯函数把「哪个 id 干什么」钉成一张可测的表。

## 5. 桌面通知

发射点选在**Rust 侧的事件泵**，不是前端：常驻面成立的前提就是「窗可能是隐藏的」，把通知交给页面等于让它依赖一个我们正要允许用户关掉的载体。圈子面 `spawn_pumps` 的 EV_INBOX 发射处与 LAN 面 `spawn_lan_pump` 的 EV_INBOX 发射处各接一次（两个平面，一处都不能漏——M4e 的那条教训就是只改了一个平面）。

文案单源（`desktop.rs`，纯函数 + 表）：

```rust
pub fn notify_copy(from_display: &str, kind: &str, file_name: Option<&str>) -> (String, String)
// title = 发送方显示名；body: text→「发来了一条消息」，file→「发来了文件 <name>」，
// 其它 kind→「发来了一个 <kind> 条目」（未知 kind 不隐藏不报错，与 spec §7 同调）
```

实现走 `tauri_plugin_notification::NotificationExt`：`app.notification().builder().title(..).body(..).show()`。
上游 macOS 实现读的是 `tauri-plugin-notification-2.7.0/src/desktop.rs:518-531`：`notify_rust::set_application(if tauri::is_dev() { "com.apple.Terminal" } else { &self.identifier })`。
**这条事实要在验收里写清**：dev 构建的通知记在终端名下，只有跑在 `.app` 里才记在 `com.oschat.app` 名下——所以「通知归属对不对」这一格只能在打包产物上判，dev 里红不是缺陷。

Android 侧不动：既有 Kotlin 渠道（`MESSAGES_CHANNEL`）继续承担，桌面这条 `notify` 整块 `#[cfg(not(target_os = "android"))]`，绝不出现两条通知。

## 6. 自启

`tauri-plugin-autostart` 的 `ManagerExt::autolaunch()`，两条 app 命令：`autostart_state() -> bool`、`autostart_set(enabled: bool) -> Result<bool, String>`（读回真值而不是回声——登记失败要照实红）。
设置浮层加一行开关，**默认关**：往 `~/Library/LaunchAgents` 写 plist 是对用户系统的可见改动，app 自己起来就登记不合理（且 dev 构建登记的还是 `target/debug/` 那个路径）。
**这一行在设置浮层的公共尾，不在「已入网」分支里**（M4r 定稿，读数见验收档 §10.4）：常驻与入圈是两件事，
刚装好还没入圈的那台机器恰恰是要登录后自己起来的那台；守卫仍是平台判据 `canAutostart`，
而 `circle_status` 的 `platform` 取的是编译目标、`joined=false` 时同样带值，不需要为它另开一条命令。
macOS 策略取默认 `MacosLauncher::LaunchAgent`（源码 `tauri-plugin-autostart-2.7.0/src/lib.rs:26-45`）：SMAppService 那条要真签名，本机自用不适用。

## 7. 打包

`tauri.conf.json` 的 `bundle` 段打开并补元数据。先纠一条容易写假的口径：这些元数据在 `tauri-utils-2.10.1/src/config.rs:1645-1667` **全是 `Option`**，缺了不炸构建；`category` 的真实作用是 bundler 有它才往 Info.plist 写 `LSApplicationCategoryType`（`tauri-bundler-2.10.2/src/bundle/macos/app.rs:253-258`）。这一档还是把它写实——产物 plist 要有可抄的读数，一个连分类和描述都没有的 .app 也不叫发布物：

```json
"bundle": {
  "active": true,
  "targets": ["app", "dmg"],
  "category": "SocialNetworking",
  "shortDescription": "局域网与 P2P 设备间的点对点分享",
  "longDescription": "oschat 在你自己的设备之间直接传文本与文件：圈子面走 P2P 组网，局域网面走同网段直连。数据只落在本机与对端本机，不经任何第三方服务器。",
  "copyright": "© 2026 alleyfrost",
  "icon": [ …既有七条… ],
  "macOS": { "signingIdentity": "-", "hardenedRuntime": false }
}
```

`crate_name`/`productName` 用现有 `oschat`；`identifier` 用现有 `com.oschat.app`。产物：`target/release/bundle/macos/oschat.app` 与 `target/release/bundle/dmg/oschat_0.2.0_aarch64.dmg`。

**M4i §27 补一段（这一段原文没有，漏掉的代价实测到了）**：`macOS` 那一段不是可选装饰——`tauri-bundler` 只在 `bundle.macOS` 存在时才走整包签名那条路（`tauri-bundler-2.10.2/src/bundle/macos/sign.rs:41-42` 读不到就回 `None`，`app.rs:117-119` 那个 `else if let Some(keychain)` 块整个不跑），缺它的产物只剩链接器那枚 `<crate>-<hash>` adhoc 戳。macOS 的 `usernotificationsd` **按签名标识符认通知归属**，对不上就在它自己的连接鉴权层拒掉 `requestAuthorization`（台账 §26.9 引的是 daemon 原话，§27 是补上之后 daemon 放行的复量）。取 `signingIdentity: "-"`（自签/adhoc；bundler 对这枚身份有专门处理，`dmg` 那一腿不因此炸，`dmg/mod.rs:195-196`）+ `hardenedRuntime: false`（上游 `config.rs:658-659` 默认是 `default_true`，这里必须显式关掉，否则给一版本来能跑的产物新加一道运行时门）。分发口径不变：真要出门仍要 Developer ID + notarize。

发布口径不变（Cargo.toml 那条注释已经写了）：先 `npm --prefix crates/app/ui run build`，`--features custom-protocol` 必带——否则窗口读 devUrl，裸产物白屏。

## 8. 判据与门

1. **离线静态判据** `scripts/m4/desktop_residency_checks.mjs`（照 `manifest_checks.mjs` 的纪律：全绿才一次性打 stdout，stdout 非空 ⇔ 判据成立）：
   - 三条插件在 `Cargo.toml` 里必须位于 `[target.'cfg(not(any(target_os = "android", target_os = "ios")))'.dependencies]` 段内（在 `[dependencies]` 段就是红）；
   - `tauri.conf.json` 的 `bundle.active == true`、`targets` 含 `app`、`category`/`shortDescription` 非空、`icon` 含 `icons/icon.icns`；**M4i §27 加一条：`bundle.macOS.signingIdentity` 必须是非空字符串**（整段缺失或空串都判红——它空着的时候 bundler 一个 `codesign` 都不跑，产物停在链接器那枚 adhoc 戳上，通知归属无从谈起）；
   - `lib.rs` 的桌面 builder 链上四条注册都在（single-instance / autostart / notification / tray），且**发射通知的调用点数 ≥ 2**（圈子面 + LAN 面，M4e 那条漏平面的教训钉成字节判据）；
   - `capabilities/default.json` 的 permissions 一字未增（防「顺手加个 plugin:default」把权限面放宽）。
2. **构建门** `scripts/m4/desktop_bundle.sh`：①`cargo test -p app --lib` ②node 离线判据 + 既有四判据复量 ③`npm run build` + `ui_budget.sh` ④`cargo tauri build --features custom-protocol` ⑤产物结构断言（`Contents/MacOS/oschat` 存在且可执行、`Info.plist` 的 `CFBundleIdentifier == com.oschat.app`、`CFBundleIconFile` 指到真实 icns、内嵌前端产物命中 `/index.html`——**T6 实测更正：这一发不在 `Resources` 里**，`custom-protocol` 的资源是编进 Mach-O 的，`Contents/Resources/` 只有 `icon.icns`；真实判据是 `strings -a Contents/MacOS/oschat | grep -cF '/index.html'`，首跑命中 6；M4i 又加三格——链上 `UserNotifications.framework`（`otool -L`）、`request_notify_auth` 那句人话在字节里（`grep -aFc`）、**签名标识符等于 bundle id 且不是链接器那枚 adhoc 戳**（`codesign -dvvv` 读 `Identifier=` 与 `linker-signed` 两处，§27））⑥读数格（.app 体积、dmg 体积、整包 codesign 读数——只抄不判红，照 M3c release 门那三格的口径；签名那条的判红在 ⑤，吃的是内层可执行文件）。
3. **单测**：`desktop.rs` 四个纯判据 + 文案表 + tray id 表；`commands.rs` 两条自启命令的形态走 `cargo test -p app --lib`。
4. **肉眼门 U100–U107**（成文于本档 §9，跑真 .app）：✕ 后进程还在且托盘在 / 点 Dock 或托盘唤回原窗不重建 / 二次启动只唤窗不起第二进程 / 两台机互发消息桌面出通知且归属 oschat / 自启开关打开后 `~/Library/LaunchAgents/oschat.plist` 出现、关掉后消失 / 托盘退出后数据面干净收尾（进程消失 + 两口释放 + 无 panic 无收尾失败行；T6 更正：**不看「日志里有 shutdown 那一发」**，`supervisor::shutdown` 成功时不打日志）。

## 9. 真机/肉眼清单（U 段续号）

- U100 关窗=隐藏：点 ✕，主窗消失但进程仍在（`pgrep -x oschat`——dev 直跑的二进制叫 `app`，这条只在打包产物上判）、Dock 图标**仍在**、托盘在。
  （T6 判据更正：这张窗的「在不在」**不能用 System Events 的 `count of windows`**——`transparent: true` +
   `titleBarStyle: "Overlay"` + `macOSPrivateApi: true` 之下它会报 0 而窗口服务器仍报窗在场；且对它做一次
   `entire contents` 遍历会永久中毒那条 AX 会话（`killall "System Events"` 也不恢复）。
   可信的取法：`CGWindowListCopyWindowInfo([.optionOnScreenOnly])` 按 pid 过滤 = 窗，
   `NSRunningApplication.activationPolicy == .regular` = Dock 图标，裸 AX `AXExtrasMenuBar → AXChildren` = 托盘。
   交通灯按钮的 `name` 是 missing value，只能按 `subrole is "AXCloseButton"` 取。）
  （T2 接线时更正：本档初稿写「Dock 图标消失」是错的。`window.hide()` 只隐藏窗，Dock 图标归 `NSApplication.activationPolicy` 管，
  而这一档不调 `App::set_activation_policy`——留着 regular 才有「点 Dock 唤回」这一条路，也就是 U101 的前提。）
- U101 唤窗：托盘左键与 Dock 图标各一次，窗口回到前台且**不是**重新加载（会话滚动位置保持）。
  （T6 读数：两个入口都回到**同一个合成窗编号**，且隐藏前开着的设置浮层在唤回后仍在 DOM 里
   （`AXButton title='收起'`）——这是「不是重新加载」的自动化等价判据；滚动位置仍是肉眼格。
   要读到 webview 的 DOM，得先对 App 元素设 `AXManualAccessibility`/`AXEnhancedUserInterface`，
   WebKit 才把 `AXWebArea` 及以下 vend 出来。）
- U102 单实例：终端第二次拉起 `open -n oschat.app`，不出现第二个进程，已开窗口被唤到前台。
  （自动半截已在 T2 跑过：第二进程立即退出、没抢走 7444/7445，第一进程日志出现「单实例：第二实例已交出控制权，唤回主窗」。
   置顶与滚动位置仍是肉眼格。）
- U103 通知（圈子面）：对端发一条文本，桌面收到系统通知，标题=对端显示名、正文=「发来了一条消息」。
- U104 通知（LAN 面）：同网段设备发来一个文件，通知正文带文件名——这一格专门钉 M4e 那类「只改了一个平面」。
- U105 自启：设置里打开→`ls ~/Library/LaunchAgents/oschat.plist` 命中；关掉→文件消失。
  （T6 两处更正：①文件名实测是 `oschat.plist`、`Label=oschat`，取自 App 名而不是 bundle identifier；
   ②这一行只画在**已入圈**分支里（`Scene.vue` 设置浮层 `v-else`），未入圈的机器上根本没有可点的那一下——
   跑这格要先建/进一个圈子。`ProgramArguments` 抄的是 `.app/Contents/MacOS/oschat`，即登记指向打包产物。）
- U106 干净退出：托盘「退出 oschat」→ 进程消失、plane 两口释放、日志里没有收尾失败行也没有 panic。
  （T6 更正：初稿写「日志尾部有收尾那一发」是过强断言——`supervisor::shutdown` 与 `reveal_main_window`、
   `RunEvent::Reopen` 一样**只在失败时打日志**，成功无行，「日志里没有」不是反证。
   另一条口径：`kill <pid>`（SIGTERM）绕过 `RunEvent::Exit`，走不到收尾，**不能**当这一格的证据。
   托盘菜单要**右键**才弹（`show_menu_on_left_click(false)`），且 `AXPress` 在 `AXMenuBarItem` 上不触发
   `on_tray_icon_event`——要合成真实鼠标事件。）
- U107 产物可双击：Finder 里双击 `oschat.app` 起来的是内嵌前端（断 devUrl：把 1420 端口空着也能出画面）。

## 10. 风险与登记

| 风险 | 处置 |
|---|---|
| target 门失效导致插件泄漏进 Android manifest | §2 的源码依据 + `manifest_checks.mjs` 白名单双保险；本档不重编 APK，若下一档重编，门的红就是这一格的答案。**下一档（M4i-B）重编了，答案是绿的**：debug APK `lib/arm64-v8a/libapp.so` 里五条桌面独有字面量全 0（`接入面没收下这一发` / `桌面剪贴板是空的` / `发送剪贴板文本到 oschat` / `oschat-tray` / `oschat-tray-clipboard`），同把尺子在桌面 `.app` 二进制上各 ≥1；合并 manifest 里 `android:scheme="oschat"` 0、`android.intent.action.VIEW` 0、`RECEIVE_BOOT_COMPLETED` 0，权限仍是原来五条。反向对照防「测不到」：`com.oschat.app` 两边各 2、`开机自启` Android 1。**取证口径更正**：中文常量不能用 `strings -a` 加 `grep -cF` 数（`strings` 只吐 ASCII，两边恒 0 = 不可证伪的绿），要按文件字节数 UTF-8 原文。读数见 `docs/superpowers/m4-desktop-acceptance.md` §7.5 |
| dev 构建通知归属终端 | §5 写明「归属只在 .app 上判」，U103 必须在打包产物上跑 |
| 未签名 .app 被 Gatekeeper 拦 | 本机自产自用不受 quarantined 影响；从别处下载才会拦。分发面出界（§1） |
| 自启登记指向 dev 路径 | 默认关 + 只在 .app 里由用户点头；U105 的 plist 内容要抄 `ProgramArguments` 一格（T6 已抄：指的就是 `.app/Contents/MacOS/oschat`） |
| 首次 `show()` 自带系统授权框 | 这枚 adhoc 产物从没请求过通知权限，U103/U104 首跑时那一下要点「允许」，否则读到的是「没通知」这个假红。本轮没有第二台设备，这一格未证 |
| 「下次登录真自启」未证 | T6 只判到 plist 落盘/消失（`Label=oschat`、`RunAtLoad=true`），没注销登录复启。**M4i 仍未证**（这一格只能由注销/重启产生读数，重编产物与屏解都换不来它），登记在 `docs/superpowers/m4-desktop-acceptance.md` §7.4 第一列「U105 半截」 |
| ~~大文件 `Range` 续传（sync spec §7）~~ 已实现，本行只是更正 | T6 收尾复查发现这条旧账不成立——续传早就落地并进了 M2 的 G3 门：发送端协商偏移（`client.rs:233-253` 发 `ResumeFor`→读 `Resume{offset}`→`stream_file(..., offset, ...)`，`offset > total_size` 判 `StorageIo`），接收端答 `Resume` 且成功后才清 tmp（`server.rs:420-427`、`server.rs:637`），孤儿 tmp 7 天清理（`store.rs:17 TMP_TTL_MS` + `store.rs:438 prune_tmp`，经 `outbox.rs:344 prune()` / `plane.rs:233 spawn_prune` 起），单测钉两头（`tests/store.rs:157`「整 7 天即清」、:165「刚写的 tmp 不得被清」）。G3 实测读数：512MB 半截 kill -9 接收端 → 重启 →「界后首个 sending sent=8716288B ≥ 6356992B」+ sha256 一致 + 收件箱单行 + tmp 已清（`scripts/m2/integration_local.sh:434-467`）。<br>口径差一处：§7 写的是「`Range` 游标」，实现是私有协议里的 `ResumeFor`/`Resume` 协商，不是 HTTP Range——语义等价（从 tmp 前缀续，不从 0 重传），引用这条时按实现口径说。 |

T6 首跑（构建门 + U100–U107 读数 + 判定工具口径）见 `docs/superpowers/m4-desktop-acceptance.md`（2026-10-20）。
