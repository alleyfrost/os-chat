# M4h 设计：macOS 分享接入面（`oschat://` 深链 + 打开方式 + 托盘剪贴板）

日期：2026-10-20　状态：待实施
上游档：`2026-10-10-oschat-cross-device-sync-design.md` §6「各端形态与系统集成」桌面两条、
`2026-10-16-m3c-android-distribution-design.md` §3（分享入向的那一道门）

## 1. 范围与非范围

总 spec §6 桌面那一段列了四件事，前三件已由 M4g 交付（托盘常驻、关窗即隐藏、单实例+自启），
剩下的两件在本文：

- **做**：`oschat://` URL scheme 收流（含 `file://`，也就是 Finder「打开方式」与拖到 Dock 图标那一条路）。
- **做**：托盘右键第三项「发送剪贴板文本到 oschat」（§6 原文是「发送剪贴板文本→某设备」，本文收窄成
  「→弹层」，理由见 §3.4——目标设备必须由用户在弹层上点定，这是 M3c 立的不变量）。
- **不做**：系统「服务」菜单（NSServices）。它要求 App 里跑一个处理 `NSConnection` 回调的 Swift shim
  （§6 估「约百行」），并在 bundle 里附一份 `.plist` 服务定义——那是本仓第一件需要带外原生编译步骤的产物，
  构建门从此要多一条「Swift 编译器在不在」的前置。深链 + 托盘两项已经覆盖了它 90%  ergonomics
  （选中文本 → ⌘C → 托盘点一下），成本却是一个数量级。登记在 §8，等分发面真要对外时再说。
- **不做**：Windows/Linux 的 `oschat://` 注册（`RunEvent::Opened` 是 mac/ios/android 才有的变体，
  Windows 要另走 deep-link 插件的注册表路径）。托盘剪贴板那一项跨桌面平台可用，但判据只在 macOS 上落。
- **不动**：Android 的分享面板一条也不改（手机已断连，本档没有重编 APK 的授权）。

## 2. 上游事实（本轮逐条实测，不是记忆）

1. **`RunEvent::Opened` 在 macOS 上是原生事件，不需要 tauri-plugin-deep-link**（发射者是 **tao**，不是 wry：
   `grep Opened wry-0.57.0/src` = 0 命中）：
   - `tao-0.37.1/src/platform_impl/macos/app_delegate.rs:65-68` 无条件注册 `application:openURLs:`；
     `:136-147` 把每条 `NSURL.absoluteString()` 过 `url::Url::parse` 后用 **`flat_map`** 收集 ⇒
     **解析失败的 URL 被静默丢掉，全丢光也照样分发 `Event::Opened { urls: vec![] }`**（前端要能吃空数组）。
   - `app_state.rs:309-311` `open_urls` → `handle_nonuser_event`；`:203-212` 只在 callback 已装时分发，
     **没装就丢，不排队**。
   - `event_loop.rs:233-234`：`AppState::set_callback` 就在 `msg_send![app, run]` 前一行 ⇒ callback 一定先于
     AppKit 的 run loop 存在。真正会丢的是**下一条**：`did_finish_launching`（`app_delegate.rs:124-128`）
     → `AppState::launched` 才在 `app_state.rs:303` 分发 `NewEvents(StartCause::Init)` →
     `tauri-runtime-wry-2.12.1/src/lib.rs:4119-4121` 换成 `RunEvent::Ready` → `tauri-2.12.3/src/app.rs:1442-1444`
     **在 Ready 里才跑 `setup`**。`openURLs` 落在 Ready 前还是后由 AppKit 决定（本仓读不到，也不假定），
     落前的那一发面对的是「callback 有、`setup` 没有」的窗口 ⇒ §3.2 的槽**不能**是 managed state。
   - `lib.rs:4333-4335` `Event::Opened` → `callback(RunEvent::Opened)`，`tauri-2.12.3/src/app.rs:2796-2797`
     直通（cfg 门 `any(macos, ios, android)`，无 feature 门）。
   本机 Cargo.lock 钉的就是 tauri 2.12.3 / runtime-wry 2.12.1 / tao 0.37.1 / wry 0.57.0。
2. **CFBundleURLTypes 由 bundler 写，但来源是插件配置**：
   `tauri-cli-2.12.2/src/interface/rust.rs:883-896` 只在 `config.plugins["deep-link"].desktop` 存在时
   填 `settings.deep_link_protocols`，`tauri-bundler-2.10.2/src/bundle/macos/app.rs:295-320` 再写成 CFBundleURLTypes。
   本档**不**走这条路：往配置里塞一个我们并不注册的插件键，读代码的人会以为有那个插件。
3. **`crates/app/Info.plist` 会被自动合并，且只在 macOS 构建里**：
   `tauri-cli-2.12.2/src/interface/rust.rs:1626-1641`——`#[cfg(not(target_os = "macos"))] info_plist: None`，
   macos 分支里先 `tauri_dir.join("Info.plist")`（存在即入 merge 列表）再叠 `bundle.macOS.infoPList`，
   合并结果以 `PlistKind::Plist` 传给 bundler；`tauri-bundler .../macos/app.rs:350-361` 把用户键**最后**
   `plist.insert` 进去（同名键覆盖生成值）。`tauri_dir` = `crates/app`（门脚本 ④ 就 `cd crates/app` 构建）。
4. **`bundle.fileAssociations` 会漏进 Android manifest**：`tauri-utils-2.9.3/src/config.rs:1206-1207`
   明写 macOS/iOS 与 **Android**（`<intent-filter>` 的 `android:mimeType`）共用这一份声明。
   本档没有手机，`manifest_checks.mjs` 的白名单复量做不了 ⇒ 手写 Info.plist，不走配置键。
   文档键名照抄 `tauri-utils-2.9.3/src/config.rs:1351-1392` 的发射形状：
   `CFBundleTypeExtensions` / `LSItemContentTypes` / `CFBundleTypeName` / `CFBundleTypeRole` / `LSHandlerRank`。
5. **剪贴板不需要新依赖**：`Cargo.lock:4648` 已有 `objc2-app-kit 0.3.2`（tauri 在 macOS 上就依赖它），
   `objc2-foundation` 同锁 0.3.2、`objc2` 0.6.5。API 事实：
   `objc2-app-kit-0.3.2/src/generated/NSPasteboard.rs:322-326` `generalPasteboard() -> Retained<NSPasteboard>`
   （**不**要 `MainThreadMarker`），同文件 468-470 `stringForType(&self, &NSPasteboardType) -> Option<Retained<NSString>>`，
   16 行 `NSPasteboardTypeString`。
6. **分享入向的门已经只有一道**：`crates/app/ui/src/store.js:79-88 shareArrived(payload)`
   （判据在 `state.js:336-352 normalizeShare`：`{text?, files:[{path,name,size}]}`，空意图回 null），
   落地是 `S.setShare` ⇒ `App.vue:117 <ShareSheet />`，发送永远要用户点定目标（`store.js:92-105 shareSend`）。
   冷启动那一发由 `commands.rs:521-524 pending_share` 取挂起槽。
   **本档全部复用它，不新建第二条 intake。**

## 3. 设计

### 3.1 语法（纯函数，`desktop.rs::parse_intake_url`）

输入 `&url::Url`（`RunEvent::Opened` 给的类型），输出 `Intake`：

| 输入 | 判定 |
|---|---|
| `oschat://send?text=<pct>` | `Payload { text: Some(decoded) }` |
| `oschat://send?path=<pct>` | 路径存在且是**普通文件**才成 `Payload { files: [file_of(path)] }`；否则 `Ignore` |
| `oschat://send?text=…&path=…` | 同一条 payload 两格都带 |
| `oschat://open`（或 host 空、路径为 `/`） | `Reveal`：只唤窗，不产生 payload |
| `file:///…` | `Payload { files: [file_of(path)] }`（Finder 打开方式、拖到 Dock） |
| 其它 scheme / host / 查询解析失败 | `Ignore`，只打固定事件名 |

三条纪律：
- **不解释内容、不落日志**（沿用 `commands.rs:521-522` 那句「分享内容不进日志」）。`Ignore` 的 warn 行
  里不许出现 URL 的任何片段——文本可能就是用户刚复制的密码。
  这条纪律的落点是常量形状：`desktop::INTAKE_IGNORED`（与 `CLIPBOARD_EMPTY` 同族）是 `&'static str`
  且**内部不含 `{`**，单测 `fixed_intake_log_names_cannot_carry_content` 钉住这一格——
  没有插值位，内容就结构上进不去，不依赖调用点自觉。
- **不设文本长度门**。帧界 64 KB 的单源在 `osshare-proto/src/lib.rs:4 MAX_FRAME_LEN`，
  超界由既有发送路径回人话；intake 再判一次就是第二个真值来源。
- 一次 `Opened` 给多个 URL（多选文件「打开方式」）→ 逐个解析后**合并成一条 payload**（files 数组，text 取第一条非空），
  不让 ShareSheet 弹两次。**`urls` 空数组是合法输入**（§2.1：tao 用 `flat_map`，解析失败的会被它先丢掉），
  此时既不写槽也不发事件——空 payload 过不了 `normalizeShare`，走那一发只会多一条没有主人的事件。

`file_of(path)`：`name` 取路径末段，`size` 用 `fs::metadata`；读不到 metadata 就整个 `Ignore`（不半成品入弹层）。

### 3.2 交付通路（一条门，两处落）

`platform::deliver_intake(&AppHandle, Intake)`（落码时定在 `platform.rs` 而不是 `desktop::`：
本仓的分层纪律是「判据与文案表在 `desktop.rs`（纯），动作在 `platform.rs`/`lib.rs`（接线）」，
这道门要碰 `AppHandle`、写槽、发事件，属于接线层。§5.2 的那条判据因此被拆成两档——
⑩「`Opened` 分支在 macos cfg 下且把 urls 交给 `intake_from_urls` + `deliver_intake`」与
⑪「`deliver_intake` 体内两发动作都在」，合起来才是本节这一条「同时有写槽与发事件」）：

1. `Reveal` → 已有的 `reveal_main_window`。
2. `Ignore` → 只打 `desktop::INTAKE_IGNORED`（§3.1 那条纪律的日志落点；不交付、不解释内容）。
   这一支原来是 `=> {}`，于是 U117 后半句「日志里只有固定事件名」没有载体——
   「深链被拒」与「深链根本没到」在日志里读起来一模一样。
3. `Payload` → **先写挂起槽，再发事件，最后唤窗**（前两步的顺序不能反：反了就有「事件已发、槽还空」的丢帧窗口；
   唤窗必须在两发之后——体内那条序列化早退路不该闪一下窗）：
   - 唤窗这一发是 M4i 读码补的，本档 §3.2 原文只有两发。理由不在接入面里，在 M4g 那一档的「关窗即隐藏」：
     桌面常驻的常态从此是「进程在、窗看不见」，两发都做完而窗不唤，弹层就落在看不见的窗里，
     症状与整块缺席一模一样（用户点完什么都没发生），而日志一个字不红。托盘剪贴板那一条走的也是这道门。
   - 槽是 `platform.rs` 里的**进程级 static**（`static DESKTOP_SHARE: Mutex<Option<Value>>`，
     顶层 `static` 初始化器支持 `Mutex::new`，不需要 `OnceLock` 包一层），不是 managed state。
     §2.1 读实的两条理由：① `Opened` 可能早于 `setup`（`setup` 挂在 `Ready` 上），那一刻 managed state 还没装；
     ② 即便晚于 `setup`，`emit` 到的是 webview，而前端的 `EV_SHARE` 订阅要等 JS 跑起来才有——
     冷启动点开 URL 时这两格都可能是空的。static 槽不依赖 `AppHandle` 的任何一面，所以两头都兜得住。
   - 事件 `share:arrived`（与 supervisor 其它事件同一条 `emit_event` 通道）。
     前端 `pendingShare()` 与 `EV_SHARE` 订阅都接到 `shareArrived`，谁先到谁生效；
     槽是「取即清」（`take_pending_share` 一次性），不会与前端的订阅重复弹层。

`take_pending_share` 原来是桌面 stub（恒回 None，注释写着「桌面没有这一发」）——
已改为读真槽、取即清，那条注释一并作废（假话注释是本档红线）。本档不写行号：
这几份文件在后续切片里还要动，钉行号只制造无意义 diff——离线判据同理，行号只当读数打印，不作断言。

Android 分支一字不动：`run_mobile_plugin` 那一条与 static 槽互不相干，两条 stub 的 cfg 边界保持原样。

### 3.3 声明面（新增 `crates/app/Info.plist`）

一份 plist，两组键：

- `CFBundleURLTypes`：一条 dict，`CFBundleURLSchemes=[oschat]`、`CFBundleURLName=com.oschat.app.oschat`、
  `CFBundleTypeRole=Viewer`。
- `CFBundleDocumentTypes`：一条 dict，`LSItemContentTypes=[public.data]`、`CFBundleTypeExtensions=["*"]`、
  `CFBundleTypeName="文件"`、`CFBundleTypeRole=Viewer`、**`LSHandlerRank=Alternate`**。
  `Alternate` 是刻意的：`Owner` 会让 LaunchServices 把 oschat 报成这类文件的默认编辑器，
  而它只是「发给另一台设备」的一个出口。

不新增 `tauri.conf.json` 键，不新增 Rust 依赖里的插件注册，`capabilities/default.json` 权限面一字不增
（事件是 Rust→前端，`emit_event` 早就在用；这条与 M4g 那条「防顺手加权限」的门同源）。

### 3.4 托盘第三项

`tray_menu_items()` 从 2 条长到 3 条：`打开 oschat` / **`发送剪贴板文本到 oschat`** / `退出 oschat`
（剪贴板项排在中间，退出仍排最后——这是 macOS 菜单的通用形状，不改）。

`TrayAction` 多一支 `Clipboard`。`lib.rs` 的 `on_menu_event` 分发里：读 `NSPasteboard` 的
`NSPasteboardTypeString` → 空/全空白 → 只唤窗并打固定事件名 `desktop::CLIPBOARD_EMPTY`（值就是「桌面剪贴板是空的」，
人话单源仍在 `desktop.rs`）；
有文本 → `Intake::Payload{text}` 走 §3.2 同一条门。**不做「直接发给某设备」**：
目标必须由用户在弹层上点定（M3c 不变量），而且静态托盘菜单里塞设备名意味着每次 roster 变动都要重造菜单，
那是用一份会过期的缓存换一次点击——不值。

## 4. 数据流

```
外部：open oschat://send?text=…   Finder 打开方式(file://)   托盘「发送剪贴板文本」
                     │                     │                        │
              RunEvent::Opened        RunEvent::Opened        MenuEvent(id=clipboard)
                     │                     │                        │
                     └──── desktop::parse_intake_url ──── NSPasteboard.stringForType
                                   │                              │
                                   └────────── Intake ────────────┘
                                                │
                                   desktop::intake_deliver
                                     ├─ static 挂起槽（冷启动兜底）
                                     └─ emit share:arrived（热启动）
                                                │
              前端 store.shareArrived（唯一门）→ normalizeShare → ShareSheet
                                                │
                                   用户点定目标 → shareSend → sendText/sendFile
```

冷启动竞态由槽兜住（前端 `start()` 里 `pendingShare()` 取一次），热启动由事件兜住。

## 5. 判据与门

1. **单测**（`cargo test -p app --lib`）：§3.1 语法表逐行（含 pct 解码、path 不是普通文件、
   多 URL 合并、`oschat://open` 只 Reveal）；`tray_menu_items()` 三条与 id 表；`TrayAction` 认不出的 id 仍 Ignore。
2. **离线静态判据**（`scripts/m4/desktop_residency_checks.mjs`，SCHEMA 升一号）：本节原写「加四条」，
   落码是**七条**（编号接 M4g 的 ①–⑨，即 ⑩–⑯；读数的**条数本身**是判据——`node --test` 里钉住
   「全绿时正好 25 条读数」，少一条说明那一档没跑）：
   - ⑩ lib.rs 的 `Opened` 分支每一处都在 `#[cfg(target_os = "macos")]` 下，且紧邻体内把 `urls`
     同时交给 `desktop::intake_from_urls` 与 `platform::deliver_intake`；
   - ⑪ 桌面 `deliver_intake` 体内两发动作都在：`stash_desktop_share(` 与 `emit_event(` + `EV_SHARE`
     （§3.2 那一条拆成的另一半；**先后**判不了——那要读两条语句的顺序，所以顺序钉在代码注释里）；
   - ⑯ 桌面 `deliver_intake` 的 `Intake::Ignore` 一支要有 `tracing::warn!` 且引用 `desktop::INTAKE_IGNORED`
     常量（现拼字符串判红——现拼就是第二张表，与 `notify_copy` 同一条纪律）；
   - ⑫ 桌面 `take_pending_share` 体内真读那个槽（要有 `take_desktop_share(`）；
   - ⑬ `tray_menu_items()` 表里正好三项；
   - ⑭ `crates/app/Info.plist` 的 `CFBundleURLSchemes` 含 `desktop::INTAKE_SCHEME` **按字节比**
     （不是「含 oschat」：声明面写 oschat、判据面写 oschat-x 也能过「含」），且 `LSHandlerRank=Alternate`；
     这条读 plist 原文——XML 里没有 Rust 的注释/字符串规则，拿代码扫描器扫它是假读数；
   - ⑮ `EV_SHARE` 事件名在 `supervisor.rs` 与 `ui/src/ipc.js` 两边**逐字同**。
   被扫文件从 M4g 的八份加到十份（补 `desktop.rs`、`Info.plist`、`ipc.js`）。
   **列表后补的两档（原话「七条 ⑩–⑯」因此不作数）**：⑰ 是 T7 实测读实的——桌面 tracing 的
   writer 必须是 stderr 且显式 `with_ansi(false)`，否则 `open`/Finder 双击起来的进程 fd1 就是 `/dev/null`，
   ⑯ 那一发与 `CLIPBOARD_EMPTY` 那句人话谁都读不到（§5.5）；⑱ 是 M4i 读码补的——`Payload` 一支要唤窗，
   见 §3.2 那条更正。读数条数随之 25 → 26 → 27，`node --test` 钉的就是这个数：少一条就是那一档没跑。
3. **前端单测**（`node --test`）：`EV_SHARE` 常量、订阅接线、`offersShareIntake(platform)` 判据（android+macos 给，
   windows/linux 暂不给——没有注册面就没有挂起槽），冷启动那条门的平台判据从 `=== 'android'` 换成纯函数。
   离线判据的回归测试同步加了三档 red-by-construction（⑯ 不打 warn / ⑯ 现拼文案 / ⑪–⑯ 整支缺席），
   每档合成后**只**产出一条 fail。
4. **构建门**（`scripts/m4/desktop_bundle.sh` ⑤ 产物断言加两格）：读的是**产物里那份**
   `Contents/Info.plist`（⑭ 绑的是源码 plist，这两格才回答「tauri-cli 到底合没合进 .app」）。
   落地形状：`plutil -extract CFBundleURLTypes json -o -` 里 `"oschat"` 命中数 > 0、
   `CFBundleDocumentTypes json` 里 `"Alternate"` 命中数 > 0。
   两处偏离 spec 原话的理由：`raw` 提不了数组/字典，只能用 `json`；计数用 `grep -cF … || true` 而不是
   `grep -q`（`pipefail` 下 `grep -q` 会因 SIGPIPE 返回 141，是永久假红）。
   既有四判据与 UI 预算复量照跑。
5. **隐私实测**（新，`scripts/m4/intake_privacy_probe.sh <日志> <sentinel> [固定事件名…]`）：
   深链带一个唯一 sentinel 串 → 跑完取证后 sentinel 命中数必须 = 0；同一条对托盘剪贴板文本再判一次。
   第二条腿是**正对照**：每个固定事件名命中数必须 ≥ 1——没有它，那个 0 只能读成「那一发没跑过」。
   探针自己遵守同一条纪律：判红只印行号（`grep -nF … | cut -d: -f1`），不抄日志原文。
   这条把「内容不进日志」从注释变成读数；它不在构建门里（构建门只产产物，驱动不了 app），
   捕获载体是 `open target/release/bundle/macos/oschat.app --stderr <日志>`。

## 6. 切片

- **T1**：`desktop.rs` 语法表 + `Intake` + 托盘三项与 `TrayAction::Clipboard`（TDD，纯函数）。
- **T2**：`platform.rs` static 槽 + 桌面 `take_pending_share` 真值 + `deliver_intake`（含那条 stub 注释的作废改写）。
- **T3**：`crates/app/Info.plist` + lib.rs `RunEvent::Opened` 接线。
- **T4**：`NSPasteboard` 读 + 托盘项接线。
  依赖实测只加了**一条**：`[target.'cfg(not(any(target_os = "android", target_os = "ios")))'.dependencies]`
  里的 `objc2-app-kit = 0.3.2`（`default-features = false, features = ["std", "NSPasteboard"]`）。
  本节原话要的三个 crate 是多余的：`generalPasteboard()` 与 `stringForType()` 就在 `objc2-app-kit` 的
  `extern_methods!` 里（`NSPasteboard.rs`），`objc2` 与 `objc2-foundation`
  由它传递依赖带进来，直接写路径即可；手写 `extern "C" msgSend` 更不必（sels 是 static，签名要自己维护）。
- **T5**：前端 `EV_SHARE` + 订阅 + `offersShareIntake` 纯函数 + 四处单测。
- **T6**：离线判据 ⑩–⑯（七条，SCHEMA 2→3）+ 构建门 ② 补到十份文件、⑤ 加产物 plist 两格 + 隐私探针脚本。
  实现期发现的 spec/代码缺口就在这一档补的：`deliver_intake` 的 `Ignore` 一支原本是 `=> {}`，
  与 §3.1 第三条纪律和 U117 的判据都不符，于是新增 `desktop::INTAKE_IGNORED` 与判据 ⑯（见 §3.2 第 2 点）。
- **T7**：`.app` 重编实跑 U113–U120 + 归档续段（写进 `docs/superpowers/m4-desktop-acceptance.md`）。

## 7. 肉眼/实测清单（U 段续号，接 M5c 的 U112）

- U113 深链文本：`open "oschat://send?text=<sentinel>"`（app 已在跑）→ 弹层出现、摘要里有那一串。
- U114 深链冷启动：先退出 app 再 `open "oschat://send?text=…"` → 进程起来、弹层带着那一发（挂起槽这条路）。
- U115 打开方式：`open -a oschat.app <某文件>` → 弹层显示文件名与大小。
- U116 `oschat://open`：只唤窗，不弹层。
- U117 拒绝面：`open "oschat://nosuch?text=x"` 与 `path=` 指向目录 → 界面无变化，日志里只有固定事件名
  （`desktop::INTAKE_IGNORED`，判据 ⑯ 保证它一定打得出来）。
- U118 托盘剪贴板：复制一段文本 → 托盘点第三项 → 弹层带文本；复制为空（清空剪贴板）→ 只唤窗 + 那句人话。
- U119 隐私：把 U113–U118 写进**同一份**日志（`open --stderr` 追加），跑
  `scripts/m4/intake_privacy_probe.sh <日志> <sentinel> 接入面没收下这一发 桌面剪贴板是空的`
  ——sentinel 命中数必须 = 0（那串在深链文本与剪贴板文本里各出现过一次）；
  两个固定事件名各 ≥1 是正对照，它们来自 U117 的拒绝面与 U118 的空剪贴板那两发，
  没有这两发就不该在同一份日志里跑探针。
- U120 不自动发：以上任何一条之后，outbox 里没有新行（`sendText` 没被自动调过）。

## 8. 风险与登记

| 风险 | 处置 |
|---|---|
| macOS 15 起「app 读取剪贴板」会给用户弹一条归属提示 | 我们只在用户**点了托盘那一项**之后读，属于 user-originated；仍登记，实测时抄下系统那条通知的原文 |
| 深链是外部可发起面：网页里一个 `oschat://send?path=/etc/passwd` 就能让弹层 nominate 一个文件 | 交付面只到「弹层里出现一个名字」，发送必须用户点定目标（§3.4 的收窄）；`path=` 还多一道「必须是普通文件且可读 metadata」。真正的防线是 M3c 那条「绝不自动发」，本档不削弱它 |
| `Opened` 早于 `setup` 的顺序 | §2.1 读实：tao 的 callback 一定先于 run loop（`event_loop.rs:233-234`），但 tauri 的 `setup` 挂在 `Ready` 上（`app.rs:1442-1444`），而 `openURLs` 落在 `Ready` 前后由 AppKit 决定 —— 这一格本仓读不到 AppKit，**不假定**。交付面因此用进程级 static 槽（§3.2），两种顺序都兜住；U114 就是来量这一格的读数，不是来验证某个机制。 |
| 手写 Info.plist 没有 schema 校验 | 键名逐字照抄 tauri-utils 的发射形状（§2.4），且构建门 ⑤ 从**产物**里读回（读的是 plist 本身，不是配置） |
| NSServices 缺席 | §1 已裁：本轮不做，登记在此。要做得先给构建门加一条 Swift 前置 |
| 手机/APK 侧的分享面复量 | 本档不碰 Android 一行；`manifest_checks.mjs` 不受影响（没有新增配置键） |
