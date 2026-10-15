# M3b-平台 — Android 系统集成（后台存活 + 消息通知 + 窄屏溢出）· 设计

日期：2026-10-15 · 分支 `main` · 上游：总 spec `2026-10-10-oschat-cross-device-sync-design.md` §10（M3 平台集成）
与 M3a 设计 `2026-10-14-m3-android-design.md` §1 的拆分决定（M3b = 分享面板 / 前台服务 / 通知渠道 / MediaStore 另存 / release 签名分发）。
本轮再切一次：**本文档只做「后台存活 + 消息通知 + §6 第 8 项窄屏横向溢出」**（用户裁决：「A1：后台存活+通知（+CSS）」），
分享面板（intent-filter）、MediaStore 另存、release 签名分发**留下一档**，本文档不实现、不预留半截。

切档判据沿用 M3a/M3b 那一套：**一次合法重编 → 一次装机 → 一次真机回归**。前台服务与通知必须同一次重编
（两者共用一张小图标、一组渠道、同一段 manifest 增量），第 8 项 CSS 只动前端产物，搭这趟车不再单独装机。

## 1. 目标与完成判据

1. `scripts/m3/android_apk.sh` 全自动门绿，且门覆盖本轮新增的面（§7）：合并 manifest 里有 `remoteMessaging` 前台服务声明、
   权限白名单扩到本轮的三条且「多出来的权限即红」这条纪律不变。
2. 手机侧：已入圈且链路起来时前台服务活着（`dumpsys activity services` 可查）、`oschat_messages` 渠道存在、
   新消息到达时通知栏出现「<发方显示名> / 发来了一条消息」；退圈后服务消失。
3. 息屏 5 分钟窗口里 Mac→手机发出的文本**不丢**：亮屏后收件箱里有那一条（U56 的判据，`adb` 取证）。
4. §6 第 8 项收口：真机 `document.body.scrollWidth <= visualViewport.width` 成立，底栏不再把布局视口撑宽（U59 + 新脚本门）。
5. 既有门全绿：workspace 测试、`node --test`、M2 G1–G8、M5 lan_e2e、gzip 体积门（**读数复量，不凭印象**）。

## 2. 路线裁决（三条都比过，取 B）

| 路线 | 内容 | 结论 |
|---|---|---|
| A | 官方 `tauri-plugin-notification` 2.7.0（`tauri ^2.12`，与 Cargo.lock 同代）做通知 + 自写 Kotlin 插件做前台服务 | 不取：它的 `android/src/main/AndroidManifest.xml` 无条件带进 `RECEIVE_BOOT_COMPLETED` + `WAKE_LOCK`（本地通知/开机恢复用，我们不发定时通知），门白名单要多两条我们不用的权限；带 jackson/material/appcompat 三条 gradle 依赖；默认小图标兜到 `android.R.drawable.ic_dialog_info`（`TauriNotificationManager.kt:445`），不补 drawable 就是状态栏一个系统「ℹ️」 |
| **B** | **一个本地 Kotlin 插件同时承担前台服务与消息通知**；Rust 用 `tauri::plugin::Builder` 直接注册，不新增 crate、不新增 gradle 模块、不新增 crates.io 依赖 | **取**：权限只申要用的三条，Kotlin 形状有上游范式可抄，门与卫生口径都只长一点点 |
| C | 不写服务，只在文档里教用户把 app 加进华为「应用启动管理」白名单 | 不取：后台存活从产品能力变成用户手工配置，M3 的动机落空 |

支撑 B 的两个事实（都读到源码，不是推断）：

- **Rust→Kotlin 通道是官方在用的路**：`tauri-2.12.3/src/plugin/mobile.rs:208 register_android_plugin(identifier, class)`
  经 `PluginManager.load` 反射装载并 `@Command` 派发；`PluginHandle::run_mobile_plugin_async`（同文件 `:293`，
  `run_command` + tokio oneshot）是**异步变体**——`:324` 的同步 `run_mobile_plugin` 内部 `rx.recv()` 会阻塞调用线程
  （官方 dialog 插件因此把每次调用塞进 `std::thread::spawn`）。我们走异步变体，泵与工作线程都不许被它堵住。
- **Kotlin 侧范式**：`abstract class Plugin(private val activity: Activity)`（`Plugin.kt:45`，JNI 签名 `(Landroid/app/Activity;)V`
  与 `mobile.rs` 里 `new_object` 一致）、`open fun load(webView)`（`:49`）、`@InvokeArg class Args` +
  `@Command fun cmd(invoke: Invoke)` + `invoke.parseArgs(..)/invoke.resolve(..)`（逐条对过官方 notification 插件的 `NotificationPlugin.kt:70-160`）。
  因此 Kotlin 落在 `crates/app/gen/android/app/src/main/java/com/oschat/app/`，与 `MainActivity.kt` 同级、同一个 app 模块，
  不需要 AAR 或 `buildSrc` 改动。

**对上游 §6 预留的一处更正（本轮的裁决，不是遗漏）**：前台服务类型用 **`remoteMessaging`**，不用 M3a spec §6 里写的 `dataSync`。
理由（官方 behavior-changes 与 fgs/service-types 原文）：`dataSync` 对 targetSdk ≥ 34 的应用有
「24 小时内累计 6 小时」的硬时限（Android 15/API 35 起超时由系统调 `Service.onTimeout(int,int)`，要求几秒内 `stopSelf()`，
否则抛 `RemoteServiceException: A foreground service of type dataSync did not stop within its timeout`；时限由 app 的**所有**
dataSync 服务共享，用户把 app 切回前台才重置）——一个 7×24 常驻的会话面拿它做常驻载体是错的；
`remoteMessaging` 无时限、不需要任何 runtime 权限，官方定义就是「Transfiere mensajes de texto de un dispositivo a otro」。
oschat 的圈子面在手机上做的正是「设备间持续传文本消息」，语义与限制都对得上。需要的只是两条 normal 级权限。

## 3. 前台服务（`remoteMessaging`）

**Kotlin（新增两个文件，app 模块内；只用平台 API + 已在 deps 里的 `lifecycle-process`，不新增 gradle 依赖，
也不赌 `androidx.core` 的传递可见性——所以是 `Notification.Builder` 而不是 `NotificationCompat`）**

- `KeepAliveService.kt`：`Service`，`onStartCommand` 里按版本分支起前台——API ≥ 29 用
  `startForeground(NOTIF_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)`（34 起才校验类型，29–33 传第三参被忽略），
  更低版本用两参重载；渠道 `oschat_keepalive` 只在 API ≥ 26 建（`IMPORTANCE_LOW`、无提示音、`setOngoing(true)` 常驻）。
  通知文案静态：标题 `oschat`、正文 `正在维持圈子连接`，`contentIntent` 打开 `MainActivity`。
  **静态文案 = 零轮询**：服务不读状态、不计数、不定时刷新通知（用户的 standing rule「不要定时器轮询」在这里同样成立）。
  `onBind` 返回 `null`；`START_STICKY`。
- `PlatformPlugin.kt`（同一个插件承担两条命令，名字按此定）：`class PlatformPlugin(private val activity: Activity) : Plugin(activity)`，
  命令一 `@Command fun setKeepAlive(invoke: Invoke)`，载荷 `@InvokeArg class KeepAliveArgs { var on: Boolean = false }`；
  `on=true` → `startForegroundService(Intent(activity, KeepAliveService::class.java))`（API ≥ 26；更低用 `startService`），
  `on=false` → `stopService(同一 Intent)`；两条都 `try/catch (Exception)`，
  失败只 `Log.w(TAG, "keepalive start rejected")` **不带任何异常消息里的账号/设备信息**，
  然后 `invoke.resolve(JSObject())`（返回值本档不带语义，Rust 侧只记 warn）。幂等靠系统语义：重复 `startForegroundService`
  对同一服务只是再次 `onStartCommand`。

**Rust（新增 `crates/app/src/platform.rs`，桌面侧同名函数是 no-op）**

- 插件注册点：`crates/app/src/lib.rs:88-95` 那对 `#[cfg]` builder 语句——Android 那行（`:94`）在
  `.plugin(tauri_plugin_dialog::init())` 之后加 `.plugin(crate::platform::init())`；该函数内部是
  `tauri::plugin::Builder::new("keepalive").setup(|_app, api| Ok(Platform(api.register_android_plugin("com.oschat.app", "PlatformPlugin")?))).build()`。
  句柄存进 `Platform`（`PluginHandle` 可克隆），由 `platform` 模块自己持有。`pub mod platform;` 落在 `lib.rs:15-20` 那组模块声明里。
  形态纪律：`init()` 带 `#[cfg(target_os = "android")]`，**桌面那行 builder 一字不动**（沿用 M3a「桌面链逐字不动」的口径）；
  `set_keep_alive` / `notify_new_message` 两侧都有定义、桌面侧是空实现——这样两条泵与 `leave_circle` 的调用点不写 `cfg`。
- 开关时机（用户裁决：**只在已入圈且链路起来时**）写成纯函数，便于表驱动单测：
  `pub fn keep_alive_desired(has_hub: bool, error: &Option<String>) -> bool { has_hub && error.is_none() }`。
  四个调用点，全部只在 Android 编译出真实现：
  1. `supervisor::bootstrap`（`crates/app/src/supervisor.rs:134-142` 的 match 收口处）——成功→`true`，
     `Err`/`Ok(None)`（装配失败 / 未入网）→`false`；
  2. `commands::leave_circle`（`crates/app/src/commands.rs:437-473`，拆除之后）→`false`；
  3. `supervisor::shutdown`（`:381` 起，收尾开跑时）→`false`；
  4. 启动首帧：`launch`（`:81`）里未入网时 `bootstrap` 已把 `false` 走一遍，不另设调用。
- 调用形态：`platform::set_keep_alive(&handle, on)` 内部取 `handle.state::<Platform>()`
  （插件 `setup` 的返回值由 Tauri 自动 manage——官方 dialog 插件就是 `state::<Dialog<R>>()`，`tauri-plugin-dialog-2.8.2/src/lib.rs:104` 与 `:219` 同一机制），
  再 `tauri::async_runtime::spawn` + `run_mobile_plugin_async("setKeepAlive", …)`，
  **绝不**在泵或 setup 线程里同步等 Kotlin（那是一条没有超时的 `rx.recv()`）。失败只 `tracing::warn!("前台服务未起来")`——
  文案不带异常原文。
- **机制边界（期望写死，别把前台服务当万能）**：它抬的是**进程优先级**（procstate 从 cached 升到 foreground-service，
  防 LMK/oom-adj 回收、防后台服务被停）；Doze 的**网络挂起**与厂商省电黑名单不在它管辖内
  （那是 `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` / 用户手工白名单那条路，本档不做、不申请）。
  上一档两发测量（息屏 4 分钟、HOME 切后台 3 分钟都没冻结）带着「USB 在充抑制 Doze」这个混淆因子，
  所以本轮把拔电那一发单独立成 U60——**判据是消息到不到，不是服务在不在**。

## 4. 消息通知

**文案单源（Rust）**：`crates/app/src/platform.rs` 里 `pub const MSG_NOTIFY_BODY: &str = "发来了一条消息";`
——与 `SAVE_NOT_ON_ANDROID`（定义在 `commands.rs:48`，`dto.rs:127` 消费）、`LAN_NOT_READY`（`lan.rs`）同一先例：
用户可见文案在 Rust 侧一张表里，前端不建第二张表。**title = 发方 `from_display`，body = 这个常量**，
消息正文、文件名、大小、时间一律不进通知（用户裁决：「发方名+固定句，不含正文」）。

**挂钩点两条，都是既有那两处**（不新增事件通道、不改 `ipc.js`）：

- 圈子收件：`supervisor.rs:308` `emit_event(&h, EV_INBOX, entry(r))` → 改成先 `let dto = entry(r);`，
  `emit_event(&h, EV_INBOX, &dto)`，再 `platform::notify_new_message(&h, &dto)`。
- LAN 收件：`supervisor.rs:356` `LanEvent::InboxRow(r) => emit_event(&handle, EV_INBOX, entry(&r))` 同形改。

`notify_new_message` 读 `InboxDto.from_display`（`dto.rs:133-150`），同样走 `spawn` + `run_mobile_plugin_async("notifyMessage", …)`，
**桌面侧 no-op**（`#[cfg(not(target_os = "android"))]` 直接返回），所以两条泵的代码不分平台、不写 `cfg` 噪声。

**Kotlin**：`PlatformPlugin.kt` 的第二条命令 `@Command fun notifyMessage(invoke: Invoke)`，
`@InvokeArg class NotifyArgs { lateinit var title: String }`；渠道 `oschat_messages` 在 `load()` 里创建
（**只在 API ≥ 26 建**——`NotificationChannel` 是 26 才有的类，minSdk 24 必须分支；低版本直接用 `Notification.Builder(context)` 不带渠道）、
`IMPORTANCE_DEFAULT`、`setVisibility(VISIBILITY_PRIVATE)`（正文本来就不含内容，Private 只是把锁屏这层也收干净）；
`setSmallIcon(R.drawable.ic_stat_oschat)`；id 用一个 `AtomicInteger` 递增（多条消息各留一条，不互相顶掉）。
**前台不弹**：`ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)` 时直接 `invoke.resolve()` 返回——
`androidx.lifecycle:lifecycle-process:2.10.0` 已在 `app/build.gradle.kts` 的依赖里，不新增依赖。

**本档只给「新消息」发通知**（上面那两处收件挂钩）。`lan:pending`（对端请求互联，`supervisor.rs:354`）与
`lan:invite`（入圈邀请，`:355`）**不发通知**——它们要的是同意/拒绝的交互落点，单独发一条「点开回到 app」的通知
只是把弹窗换个地方，归下一档与分享面板一起设计。

**本档不写运行时授权请求**（如实登记为已知限制，见 §9）：`POST_NOTIFICATIONS` 的运行时弹窗只存在于 API ≥ 33，
这台 HUAWEI HBP-AL00 是 API 31，通知默认可发；换 13+ 设备前必须补 `PermissionHelper` 那条路径，否则通知静默不出现。

## 5. manifest / 资源增量（全部入仓，`crates/app/gen/android/`）

`app/src/main/AndroidManifest.xml`（tracked）加：

```xml
<uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
<uses-permission android:name="android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING" />
<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
<service android:name=".KeepAliveService" android:exported="false"
         android:foregroundServiceType="remoteMessaging" />
```

`app/src/main/res/drawable/ic_stat_oschat.xml`：单色（白）气泡矢量，状态栏两处通知共用。
**不新增 gradle 依赖**，不动 `build.gradle.kts`，不动 `capabilities/default.json`（Rust→Kotlin 不过 JS ACL，前端一行不改），
不动 `tauri.conf.json`。`oschat.toml` 的字段档位口径（M3a spec §8）不因本轮改变：`from_display` 属于「允许出现在归档」那档，
通知与日志里都不出现 `secret`/`device_token`/消息正文。

## 6. §6 第 8 项：窄屏横向溢出（同车修掉）

根因读数（`docs/superpowers/m3-acceptance.md` §6 第 8 项，`capture/m3b-2026-10-15/device-regression.txt` §5）：
`innerWidth 446` vs `visualViewport.width 374.22`、`body.scrollWidth 447`——文档横向溢出把 WebView 的**布局**视口撑宽，
而 `vw` 仍按**可见**视口算，于是贴右边界元素出屏；因果实验 446→374 / 447→374 / 抽屉 `x=203→130`。

改法两处：

1. `crates/app/ui/src/glass.css`：现有 `.toolbar`（`:415`）与 `white-space: nowrap; flex: none`（`:430-432`）是
   「宁可溢出也不折行」的既成设计，它在窄窗里正是溢出源。窄屏分支放开折行、收起拖拽占位：
   `@media (max-width: 520px)` 里 `.toolbar { flex-wrap: wrap; justify-content: center; row-gap: 6px; }` +
   `.toolbar .dragfill { display: none; }`（`:427` 那条 `flex:1` 在窄屏没有意义）。扩选择器不新增别的规则，
   宽窗（含桌面）读数一字不变。
2. `crates/app/ui/src/Composer.vue:50` 那句 `'⌘/Ctrl + Enter 发送，文件可直接拖进窗口'` 是同一族缺陷的另一处（触屏上既没有
   ⌘/Ctrl 也没有拖拽）：抽成 `state.js` 的纯函数
   `export function composerHint({ isLan, linkReady, circleReady, platform })`（Android 分支给 `'输入后点发送'`），
   Composer 只调用不判断，`crates/app/ui/test/state.test.js` 补三条用例覆盖四态 + 平台分支（**先跑红**）。

门：新增 `scripts/m3/narrow_viewport.sh`（真机门，需要 USB）——`adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>`
→ CDP `Runtime.evaluate` 读 `document.body.scrollWidth`、`visualViewport.width`、`.toolbar` 的 `getBoundingClientRect().right`，
断言 `scrollWidth <= visualViewport.width`，读数落 `docs/superpowers/capture/m3b-<日期>/`。
它不进 `android_apk.sh`（那要一台插着的手机，构建门不许依赖设备），口径与 `scripts/m1/hub_preflight.sh` 那种「可单跑的门」一致。

## 7. 门的同步与验收

`scripts/m3/android_apk.sh` 的权限面（`:109-120`）必须与 §5 同步，**红线不变**（多出来的权限即红）：

- `:118` 那组存在性断言补三条：`FOREGROUND_SERVICE`、`FOREGROUND_SERVICE_REMOTE_MESSAGING`、`POST_NOTIFICATIONS`；
- `:120` 的 `BAD` 白名单正则补同样三条（保留 `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` 那条既有豁免）；
- 新增两条结构断言：合并 manifest 里存在**同一行**同时含 `KeepAliveService`、`android:exported="false"`、
  `android:foregroundServiceType="remoteMessaging"` 的 `<service>` 元素。
  （合并器会把 `.KeepAliveService` 补全成 `com.oschat.app.KeepAliveService`，所以断言按子串写，不假设相对形式。）
  断言仍跑在**包里那份** merged manifest 上（`$MM`，单数目录那条既有纪律）。

真机清单在 `docs/superpowers/m3-acceptance.md` 追加（U48–U55 的编号口径续到 U60，装机与取证由我经 adb 自动化，判定是用户肉眼）：

- **U56** 已入圈 → `dumpsys activity services com.oschat.app` 里 `KeepAliveService` 活着且 `foregroundId` 非零；
  息屏 5 分钟，Mac 侧发一条文本 → 亮屏后收件箱有那一条、通知栏出现「<发方名> / 发来了一条消息」。
- **U57** 退圈 → 服务从 `dumpsys` 里消失、常驻通知翻掉，顶栏回到未入网态。
- **U58** app 在前台时来消息 → 通知栏**不**多弹一条（前台抑制生效），会话流照旧出现。
- **U59** `scripts/m3/narrow_viewport.sh` 绿 + 截图：底栏两行居中、`Composer` 提示变成移动端那句、无横向溢出。
- **U60** 拔电深睡那一发（上一档唯一没收到的混淆因子：USB 充电会抑制 Doze）——息屏 20 分钟后回到 app，
  看那条期间到达的消息是否还在。这条**只能用户跑**，判据写明「消息到达 = 通过；进程被杀且重开才收到 = 登记」。

台账：`docs/superpowers/m2-app-acceptance.md` §9 续一段（门读数 + U56–U60 判定 + 归档计数与卫生扫描读数）。

## 8. 安全约束（全文沿用，本轮无一放松）

- `secret` / `device_token` 绝不进 IPC 响应、绝不进日志（logcat 与 stderr 同闸）；dev filter
  `warn,osnet=debug,osshare=debug,app=debug` 与 release 裸 `warn` 一字不改，`dev_filter_hygiene` 三条钉测继续有效。
- 通知与常驻通知的文案都是「固定句 + 显示名」或纯静态：**消息正文、文件名、大小、原始上游错误文本永不上屏、永不上日志**；
  Kotlin 侧 `catch` 里只打固定短语，不打 `e.message`。
- 本轮 Rust→Kotlin 的两条命令（`setKeepAlive` / `notifyMessage`）载荷里不含任何凭证；`notifyMessage` 只带 title。
- 新增运行时系统依赖：**零**（Kotlin 两个文件、一张矢量 drawable、三条 manifest 权限；gradle 与 crates.io 都不动）。
- 本轮不 push；分发面（Play 的 FGS 类型申报、release 签名）整块归下一档，本档只出 debug APK。

## 9. 风险与已知限制

| 风险 / 限制 | 处置 |
|---|---|
| API ≥ 33 需要 `POST_NOTIFICATIONS` 运行时授权，本档不写请求路径 | 已知限制，如实登记：这台是 API 31，通知默认可发；换 13+ 设备前必须补 `PermissionHelper`（`app/src/main/java/com/oschat/app/generated/PermissionHelper.kt` 已在）那条请求，否则通知静默不出现 |
| Android 12+ 从后台启动前台服务会被拒（`ForegroundServiceStartNotAllowedException`） | **本行由终审就地更正（原句的推理对象错了）**：原写的「被拒时服务多半本就在跑，`catch` 后保留即可」说的是**第一次开点**（装配成功那一刻，正常在亮屏前台）。代码实际还会产出第二种情形——`platform.rs:49-51` 只要 `error.is_some()` 就返回 `false`，一次**瞬时**装配失败会先把服务停掉，`supervisor.rs:381-391`（15s 环）随后在**后台**重跑 `bootstrap`、成功即再发一次 `setKeepAlive(true)` → 那一次是真后台启动，被拒时服务**并不**在跑，`catch` 后保留的是「没有服务」这件事。三个调用点里没有「app 回到前台」那一格 ⇒ 后果是后台送达一直关着，直到用户手动打开 app。**不在此档码修**：机制、判定口径与探针登记在 `docs/superpowers/m3-acceptance.md` §7.2 的 L-3（code-verdict deferred：**绿 U56 不得被读成覆盖后台重启**）；码修（前台 resume 重发 `set_keep_alive(desired)`）已登记进下一个合法重编的包（机制与判定口径在 `m3-acceptance.md` §7.2 L-3，待办第 **(b)** 位在其 §7.3 那份清单），等 spec owner 裁定 |
| 华为 EMUI 在 Doze 之外还有省电黑名单，`remoteMessaging` 也救不了被系统强杀 | 已知限制沿用 M3a §6：白名单不归 app 管；U60 那一发专门量这个 |
| `remoteMessaging` 的 Play 政策要求解释用途 | 属 release 分发档（下一档），本档只出 debug APK，登记不实现 |
| Kotlin 反射派发要求类可被 ProGuard 保留，release 混淆可能打断 | 类上带 `@Keep`；真正的 release 验证归签名分发档，本档 debug 构建不受影响 |
| 前台服务多一条常驻通知，观感上像「系统在占用」 | 常驻通知是 `IMPORTANCE_LOW`（不响、不弹 heads-up），且退圈即消失；U57 量这条 |
| 窄屏 media query 影响桌面布局 | 阈值 520px 远低于桌面窗口宽度；`ui_budget` 与桌面回归口径不变，读数复量 |

## 10. 文件清单（谁改哪）

- 新增 `crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt`（两条 `@Command` + 两个渠道建立 + 前台抑制）
- 新增 `crates/app/gen/android/app/src/main/java/com/oschat/app/KeepAliveService.kt`
- 新增 `crates/app/gen/android/app/src/main/res/drawable/ic_stat_oschat.xml`
- 改 `crates/app/gen/android/app/src/main/AndroidManifest.xml`（三条 uses-permission + `<service>`）
- 新增 `crates/app/src/platform.rs`（`init`/`Platform`、`keep_alive_desired`、`MSG_NOTIFY_BODY`、`set_keep_alive`、`notify_new_message` + 桌面 no-op + 单测）
- 改 `crates/app/src/lib.rs`（`:88-95` Android builder 挂插件 + `:15-20` 补 `pub mod platform;`）
- 改 `crates/app/src/supervisor.rs:134-142`（开关时机）、`:308`、`:356`（通知挂钩）、`shutdown`（关）
- 改 `crates/app/src/commands.rs:437-473`（退圈后关服务）
- 改 `crates/app/ui/src/glass.css`（窄屏 `.toolbar` 分支）、`crates/app/ui/src/Composer.vue:50` + `src/state.js`（`composerHint`）、`test/state.test.js`
- 改 `scripts/m3/android_apk.sh:109-120`（权限白名单与结构断言）
- 新增 `scripts/m3/narrow_viewport.sh`（真机门）
- 改 `docs/superpowers/m3-acceptance.md`（U56–U60）、`docs/superpowers/m2-app-acceptance.md` §9（台账）
