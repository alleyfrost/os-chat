# M3c — Android 分享面板 + MediaStore 另存 + release 签名分发 · 设计

日期：2026-10-16 · 分支 `main`（本仓无 remote，一切直接落 `main`）
上游：总 spec `2026-10-10-oschat-cross-device-sync-design.md` §10 的 **M6 打包与分发**，
经 M3a 设计 `2026-10-14-m3-android-design.md:5,19` 的拆分（M3b = 分享面板 / 前台服务 / 通知渠道 / MediaStore 另存 / release 签名分发），
再经 M3b 平台设计 `2026-10-15-m3b-android-platform-design.md:6` 的顺延（「分享面板（intent-filter）、MediaStore 另存、release 签名分发**留下一档**，本文档不实现、不预留半截」）。
本档就是那一档：三块一起做，因为**一次合法重编 → 一次装机 → 一次真机回归**这条切档判据下它们同车。

同车必须带的还有 `docs/superpowers/m3-acceptance.md` §7.3 那份八格清单：(a)–(g) 七格今天全都动 `crates/` 或动 `android_apk.sh`，
(h) 的码已在 `f0bdff7` 修好、只剩进包——**本档的重编是它们唯一的落地机会**（本文 §6.5）。

**编号口径**（防混）：下文裸写的 `§7.1` / `§7.2` / `§7.3` 一律指 `docs/superpowers/m3-acceptance.md` 的那三节
（本档的「门的同步与验收」是本文 §7，它不带子编号，引用时写「本文 §7」）；其余 `§N` 与 `§6.x` 指本档。

## 1. 目标与完成判据

1. **分享面板（入向）**：手机任一 app 里「分享文本 / 分享文件」能落到 oschat，用户在 oschat 内选定圈内某台设备后发出；
   冷启动与热启动两条路都收（`launchMode="singleTask"` 已定，热启动走 `onNewIntent`）；**这一面在自动门里有断言守着**（本文 §5 末），不是只有真机清单。
2. **另存（出向）**：收件箱里的文件条目在手机上不再灰掉，点它能把那份 blob 存进系统可见的公开位置，
   并在 `adb` 里核到那一格存在（API ≥ 29 走 MediaStore Downloads；API 24–28 走 app 外部目录，文案如实区分）。
3. **release 产物**：`scripts/m3/android_apk.sh` 之外能出一条**用我们自己的 keystore 签好名**的 release APK，
   `apksigner verify` 绿且证书指纹与钉住的 fixture 一致；keystore 与口令**一个字节都不入仓、不入 argv、不入日志**。
4. 既有门全绿且**读数复量**：workspace 测试、`node --test`、M2 G1–G8、M5 `lan_e2e`、gzip 体积门、`android_apk.sh` 五步。
5. 真机回归 U62–U69 全部有判定或按 §7.2 口径登记；设备序列号不进归档。

## 2. 路线裁决

### 2.1 分享面板入向：Kotlin 收 intent → 拷进 app 私有目录 → 推给现有 JS 发送路

| 路线 | 内容 | 结论 |
|---|---|---|
| A | 改 `MainActivity.kt` 手写 `onNewIntent`/`getIntent()`，再新增一条 Kotlin→Rust 入向通道 | 不取：壳里 `TauriActivity.kt:26-28` **已经把 intent 转发给 `PluginManager.onNewIntent`**，而 `tauri-2.12.3/mobile/android/.../PluginManager.kt:102-106` 逐条派发给每个插件的 `onNewIntent`（`Plugin.kt:57` 就是这个 open 钩子）——MainActivity 那半截是重写框架已经做的事；而「Kotlin→Rust 入向」根本没有现成通道，硬造就是新 IPC 面 |
| **B** | **一个本地 `SharePlugin`（与 `PlatformPlugin` 并列注册）实现 `load(webView)` + `onNewIntent(intent)`：读 `EXTRA_TEXT`/`EXTRA_STREAM`/`ClipData`，把 `content://` 流拷进 app 私有目录，再 `webView.evaluateJavascript` 把绝对路径交给 JS，JS 调**已有**的 `send_text` / `send_file`** | **取**：零新增 JS→Kotlin 直连面（不动 capabilities）、零新增权限、零轮询；发出去走的是与界面发送完全同一条路（同一 `Job::file` 流式 sha256+size，`commands.rs:247-261`），因此不存在「分享面专用」的第二套投递语义 |
| C | JS 侧定时问 Kotlin「有没有待处理的分享」 | 不取：用户长期口径就是「尽量不要定时器轮询反复发送请求」，而 B 是事件驱动的 |

支撑 B 的三条源码事实（本轮读到原文，不是推断）：

- `Plugin.kt:57 open fun onNewIntent(intent: Intent) {}` 是官方留的钩子，`PluginManager.kt:102-106` 是派发点，
  `TauriActivity.kt:26-28` 是我壳里的调用点（三者同代 `tauri 2.12.3`，与 Cargo.lock 一致）。
- `Plugin.load(webView: WebView)` 给得到**活的 WebView 引用**（`PlatformPlugin.load` 今天就收到它，只是没用），
  于是 Kotlin→JS 的方向不需要注册任何 JS 侧监听器；反过来走 `Plugin.trigger`（`Plugin.kt:208-229`）要先由 JS
  `invoke('plugin:…|registerListener')`，那就得往 capabilities 里加命令白名单——多开一面，不取。
- 冷启动那一发不靠 `onNewIntent`：插件在 `load` 里读 `activity.intent`（`Plugin` 构造参数就是 Activity），
  与热启动共用同一个入口函数。

**范围裁剪（不是遗漏）**：只接 `ACTION_SEND` 与 `ACTION_SEND_MULTIPLE` 两类，MIME 收 `text/plain` 与 `*/*`（文件）。
不接 `ACTION_SENDTO`/`ACTION_VIEW`（那是「用 oschat 打开这个文件」，语义是另一条产品线）；
多流分享今天**逐个入队、逐个发**，不做批量选择器。

### 2.2 另存出向：自己写 MediaStore，不用 dialog 插件的保存面板

| 路线 | 内容 | 结论 |
|---|---|---|
| A | 放开 `saveDialog`（dialog 插件移动端 `DialogPlugin.kt:199-224` 走 `ACTION_CREATE_DOCUMENT`），Rust 再往返回路径写 | 不取：那条路返回的是 `content://` URI 字符串而不是文件路径，而 `save_to`（`commands.rs:366-402`）拿它当路径使——`PathBuf::from(dest)` + `tokio::fs::create_dir_all(parent)` + `tokio::fs::copy` 对一个 `content:` 串就是 ENOENT，`outside_data_dir`（`commands.rs:99-116`）那条解析后再比的检查对它也没有意义——**M3a 当初灰掉另存正是这个原因**，不是偷懒；要用它还得多一条 Kotlin「按 URI 写」的命令，把一次 IPC 拆成两跳 |
| **B** | **Kotlin 侧一条 `saveToMedia` 命令：API 29+ 用 `MediaStore.Downloads`（`IS_PENDING` 写法）把 blob 拷进公开下载目录；API 24–28 落 `getExternalFilesDir(DIRECTORY_DOWNLOADS)`** | **取**：Android 10+ 写自己的 MediaStore 条目**不需要任何运行时权限**，manifest 一字不加（`android_apk.sh:118-129` 那三条逐条断言与 `BAD` 白名单因此一字不动）；minSdk 24 那五年走的是 app 自己的外部目录，同样零权限，差别只是「Files 里看得到、系统下载列表里看不到」，这句话进文案而不是进日志 |
| C | 继续灰掉 | 不取：M3 的动机就是「手机上也能把收到的东西留下来」 |

Rust 侧新增 `platform::save_to_media(src, name, mime)`（沿用 `set_keep_alive` 的 `run_mobile_plugin_async` 异步范式，
`platform.rs:58-77`——同步版内部是没有超时的 `rx.recv()`，泵线程一律不许碰），
命令 `save_to_media(id)` 复用 `blob_source(row)`（`commands.rs:118-128`）与 `NO_FILE_TO_SAVE` 那句单源文案。

### 2.3 release 签名：gradle `signingConfigs` + 一条 git-ignored 的 properties

`cargo tauri android build` 那一侧不管签名（本轮在 `tauri-cli-2.12.2/src/mobile/android/` 全文 grep `signing|keystore`
只命中 CLI 自己往 `build.gradle.kts` 写 debug applicationId suffix 的正则与测试，没有任何 release 签名逻辑）；
而我们的 `crates/app/gen/android/app/build.gradle.kts` 里 `getByName("release") { optimization{enable=true}; proguardFiles(…) }`
**今天根本没有 `signingConfig`** ⇒ 现在的 release 产物是未签名的，装不上机。
所以签名是纯 gradle 事：`signingConfigs { create("release") { … } }` 从一个 **git-ignored** 的
`crates/app/gen/android/app/keystore.properties` 读（键名 `storeFile/storePassword/keyAlias/keyPassword`），
文件不存在时 release 退化为「明确报错」而不是静默未签名（判据见 §6.2）。keystore 本体放仓外（`~/oschat-release.keystore`），
`keytool` 只作为一次性开发机动作，**不进任何脚本的 argv**（口令走 `env:`/`:file` 前缀，计划开工的第一发探针先复量 JDK 17 的 keytool 支持哪一种写法）。

## 3. 分享面板（入向）

**Kotlin**（新文件 `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt`）：

- `@TauriPlugin class SharePlugin(private val activity: Activity) : Plugin(activity)`，`load(webView)` 存下引用并处理冷启动那一发。
- 归一化出一个纯判据函数（可测的部分，见 §7）：`Intent` → `SharePayload`，
  `SharePayload` 只有两形：`Text(String)` 与 `Files(List<落盘后的绝对路径>)`。
- `content://` 落盘：`context.contentResolver.openInputStream(uri)` 流式拷进
  `File(activity.filesDir, "oschat-share/")`，文件名取 `OpenableColumns.DISPLAY_NAME`，
  **净化后**才拼路径（只留字母数字与 `._-`，余者替换成 `_`；空名回落 `shared-<seq>`）——
  `DISPLAY_NAME` 是别的 app 给的字，`../../` 或 `/` 直接拼就把写路径交给了外部输入。
  拷贝用固定缓冲流逐块搬，**不为大文件建 `ByteArray`**（与 `Job::file` 同一条纪律）。
- 交给 JS：`webView.evaluateJavascript("window.__oschatShare&&__oschatShare(" + json + ")", null)`，回主线程执行；
  `json` 由 Kotlin 侧 `JSONObject` 构造（不是字符串拼接），形状 `{ kind: "text"|"files", paths|text }`。
- **冷启动那一发不能靠推**（`load(webView)` 早于页面里的钩子出生，`&&` 守卫会把意图静默吞掉）：
  Kotlin 侧留一格「最后一发未消费」的挂起槽，前端启动完成时经 Rust 取一次——新增一条**普通 tauri 命令**
  `pending_share()`（Rust → Kotlin 用已有的 `run_mobile_plugin_async` 通道，Kotlin 侧那条 `@Command` 叫
  `takePendingShare`；JS 面前不新增 plugin 白名单），取到即清槽。**这是启动时的一次性取用，不是轮询**（热启动那一发仍然是事件驱动的推）。
  > **勘误（M3e-T3，`10e4561`；设计叙述不变，只改「清」的口径）**：上面那句「取到即清槽」按字面实现成**无条件清位**会有 ack 竞态——
  > 推 JS 的回调（`deliver()`）迟到时，槽里躺的已经是**第二发**intent，无比较的清位会把用户刚分享的那一发静默吞掉。
  > 现在清位一律**带比较，且比较与清位合成原子一步**（compare-and-set：只把**自己先前读到的那一发**换成 null，比对失败什么都不动），比的是**引用同一性**（`===`）而不是内容——
  > `org.json.JSONObject` 没重写 `equals`（`android-37.0` 的 `android.jar` 里 `javap` 数到 0 个 `equals`，`==` 与 `.equals` 在这一格等价），
  > 而按内容比（比 `toString()`）会把**连发的两发同样文本**当成同一发：第一发消费完照样对得上，于是把还该展示的第二发清掉。
  > 「带比较」本身还不够（M3e 终审 Important-1）：`@Volatile var` + `if (pending !== payload) return false; pending = null` 是**读—比—清三步**，
  > `@Volatile` 只给可见性不给原子性，两条 ack 路（`deliver()` 的 JS 回调在 WebView 线程、`takePendingShare` 在插件命令线程）
  > 可以各自读到 `pending === payload` 再各自清位，于是**同一发被 ack 两次**。`ShareSlotTest` 里八条线程先在同一个数上热自旋、
  > 主线程一改号同时冲进 `clearIfSame`，把这个交错打了出来：修复前**同一发被 2–7 条线程同时报 true**（窄复评用手写夹具按同形状复跑 6 次，
  > 读数 2、3、7、5、7、5——赢的条数取决于交错，不是常数），修复后（`AtomicReference.compareAndSet`）**6 次复跑恒为 1 条**，从未 0、从未 >1。
  > 判据与理由单源在
  > `crates/app/gen/android/app/src/main/java/com/oschat/app/ShareSlot.kt`，六条 JVM 单测钉住。
  > **落码在仓里、不在装机那份**（Kotlin ⇒ 归下一次合法重编），状态戳见 `m3-acceptance.md` §10。
- **日志口径**：只打条数与字节数，不打文件名、不打文本内容（与 M3b spec §4 通知那条「只打发方显示名与固定正文」同一条闸，本文 §8）。

**前端**（`crates/app/ui/src/`）：`main.js` 注进 `window.__oschatShare`（**只注这一个钩子**，host.js 的注入缝纪律不变），
启动完成时向 Rust 取一次 `pending_share()`；两条来源都落进 `store.js` 同一个 `sharedArrived(payload)` 动作：
未入网 → 用现有固定文案拒收；已入网 → 把 payload 摆进现有的「选设备再发」入口，用户点名某台设备后调 `sendText`/`sendFile`。
**绝不自动发**：分享面板进来的是「意图」，收件人必须由用户点定。

**Rust**：`lib.rs` 的 Android 分支多注册一个插件（与 `platform::init()` 同一处 setup，identifier 取 `oschat_share`），
命令表加两条（`save_to_media`、`pending_share`），两条在非 Android 平台都是 `#[cfg]` no-op（沿用 `platform.rs:79-80,102-103` 的形状）。

**manifest**：`.MainActivity` 加**一条** `<intent-filter>`：两个 `<action>`（`SEND` 与 `SEND_MULTIPLE`）+ `<category DEFAULT/>` + `mimeType */*`。
**不照抄官方样例那两条 filter**——`*/*` 已经把 `text/plain` 吞了，第二条只是把同一个匹配写两遍（MIME 的分流在 Kotlin 的判据函数里做，不在 manifest 里做）。
`android:exported` 已有（`true`，MAIN/LAUNCHER 那条要求的），**不新增任何 uses-permission**。

## 4. 另存（出向）

- **入口形态从「灰掉」改成「分平台两形」**：`dto.rs` 现在带 `save_blocked: Option<String>`（`:39-40`，值来自 `save_blocked_for(std::env::consts::OS)`，`:119`/`:126`，钉在 `:502-510`）。
  本档换成 `save_mode: Option<String>`——`"dialog"`（桌面）、`"media"`（Android）、`None`（未入网等不可用态），
  前端只认这三值、不建第二张表（`state.js:30` 那条注释的口径同步改）。旧常量 `SAVE_NOT_ON_ANDROID` 随之下线：
  **它是「Android 没有另存」这句话的载体，那句话现在不成立了**（不是「保留以防回退」——留着就是一句假话）。
- 命令 `save_to_media(id)`：`blob_source` 出绝对路径 → `platform::save_to_media` → Kotlin 按 §2.2 两条分支写 →
  成功回一句固定人话（`已存到系统「下载」` / `已存到 oschat 的应用目录`，两条都在 Rust 侧单源表里，按 API 分支返回其一），
  失败回**另一句**固定人话，**绝不带上游异常原文**（本文 §8）。
- 桌面 `save_to` 一字不动：`outside_data_dir` 那两道检查（`commands.rs:99-116`）守的是「被注入的 webview 覆盖自己的凭证文件」，
  与 Android 那条路无关，不许顺手「统一」。

## 5. 权限与 manifest 净增量（一张表说完）

| 面 | 增量 | 门的白名单 |
|---|---|---|
| 分享入向 | `.MainActivity` **一条** `<intent-filter>`（`SEND` + `SEND_MULTIPLE` + `*/*`） | **零条 uses-permission** ⇒ `android_apk.sh:118-129` 的三条逐条断言与 BAD 白名单**不改** |
| 另存出向 | 无 manifest 改动（MediaStore 写自己条目不需要权限；外部 app 目录不需要权限） | 同上 |
| release 签名 | 无 manifest 改动（gradle 侧） | 同上 |

⇒ 门的三条逐条断言与 `BAD` 白名单（`android_apk.sh:118-129`）**一字不动**。
但**别把「零新增权限」读成「(d) 不用做」**：§7.3(d) 那条 `POST_NOTIFICATIONS` 的**运行时申请**动的是 Kotlin
（壳里那份 `generated/PermissionHelper.kt` 通读四条全是**查**的口子、没有**求**的，所以这一发走 `Activity.requestPermissions`），不动 manifest，所以它照样在本文 §6.5 的同车清单里。

**门要长的一条（不是权限，是声明）**：merged manifest 里**恰好一条**同时含 `android.intent.action.SEND` 与 `*/*` 的 `<intent-filter>`
（按元素整体匹配 + `hit.length === 1`，口径与 §7.3(e) 那条 `<service>` 断言同形）。
理由与 M3b 那条教训一致——**新增的面若没有断言，门就守不住它**：今天这道门对分享声明一条都不数，删掉 filter 也不会红。

## 6. release 签名与产物门

### 6.1 构建

新增 `scripts/m3/android_apk_release.sh`：**不复用 `android_apk.sh` 的第③步**（那道门钉的是 debug 产物路径与 debug 签名，
`android_apk.sh:66-68` 那句注释「钉实测，不钉计划正文的路径」就是它的口径），而是同一工具链预检之后
`cargo tauri android build --apk --target aarch64 --features custom-protocol`（去掉 `--debug`），
产物路径由计划开工的第一发探针实测填写（release 下 `apk/universal/release/…` 与是否 `-unsigned` 后缀**没有证据，不许照抄常识**）。

### 6.2 断言（按可读的失败信息逐条给）

1. `keystore.properties` 存在 → 不存在直接给「release 门需要签名配置，仓里没有也不该有」并红；
2. 产物 APK 存在且 `apksigner verify` 绿；
3. **证书指纹**：`apksigner verify --print-certs` 里 `certificate SHA-256 digest:` 那一行（标签名以实测为准，
   M3c 首次 release 构建复量到的是这一串词，不是 spec 起草时写的 `SHA-256 certificate fingerprint`；
   整行行首带签名方案前缀 `V2 Signer: `，抽取按子串匹配——`^certificate …` 那种行首锚第一发就会红，这正是 release-1 的红）
   归一化成小写无冒号后必须逐字等于 `scripts/m3/release-signer-fixture.txt`（入仓，只有指纹，不含私钥信息）
   ——不等就是有人换了 keystore，已装机的手机将升不了级；
   （fixture 取自 `keytool -list -v` 的 `SHA256:` 行；两把工具对同一张证书给同一串字节**不是先验**，
   所以门里 Step ④ 把两行并排打出来再比——抽取式按实测 `V2 Signer:` 前缀修好之后那次
   （`capture/m3c-android-distribution-2026-10-17/release-gate.txt:66`）的并排读数就是这条等价性的证据，
   那发实测两侧逐字相同：`ce61cf57da9e3a946017d9670215a780b46cc6eaa899781be661cc914d40ebcd`；
   **第一发是红的，红在抽取式不是换 keystore**——归档 `release-gate-probe-run1-red.txt:693-695` 的并排读数是
   `apksigner=`（空）→ 判红 `rc=1`，它证明的是抽取式抓不到带 `V2 Signer: ` 前缀的那一行，不是等价性。）
4. release 的 merged manifest 侧**再数一遍权限集**（与 debug 同一套判据，白名单一字不差）：
   今天 `android_apk.sh:109` 钉死 `merged_manifest/universalDebug`，release 是另一个 variant 目录 ⇒
   **两处都要显式钉 variant**，不许 `head -1` 在 variant 之间任选（这正是 §7.3(e) 同族的缺陷）。

### 6.3 卫生（红线，沿用 M1 起全部口径）

- keystore 本体、`keystore.properties`、任何口令：不入仓（`crates/app/gen/android/app/keystore.properties` 写进 `.gitignore`）、
  不入 argv（脚本一律 `env:` 传）、不入日志与截图（`set +x` 包住那一段，且不打 `env | grep`）。
- 指纹 fixture 是公开信息，入仓；它替代的是「keystore 不能入仓」那格可验证性。
- **本档不碰 Play**：`remoteMessaging` 的 Play 政策申报、上架、x86_64/模拟器产物、iOS 全部不在范围内（M3b spec `:206` 那一行的口径原样沿用；同一张表的 `:207`「release 验证归签名分发档」就是本档，见本文 §6.4）。

### 6.4 release 混淆会打断 Rust→Kotlin 反射派发（本档必须处理，不是假设）

今天所有装机都是 debug，而 debug 块显式 `isMinifyEnabled = false`（`build.gradle.kts:33`）——**R8 从没在我们的产物上跑过**。
release 块（`build.gradle.kts:41-51`，`optimization{enable=true}` + `proguardFiles(*fileTree(".") { include("**/*.pro") })`）
到底开没开混淆是**本节末要复量的那一格**；但不管答案是哪一边，现有三份 `.pro` **没有任何一条**保住插件派发面（本轮逐字读过）：

- `app/src/main/java/com/oschat/app/generated/proguard-wry.pro`（AUTO-GENERATED，「DO NOT MODIFY」）保的是 `com.oschat.app.*` 的 **native 方法**（`:7-9`）与 `WryActivity`/`Ipc`/`RustWebView` 这几个框架类的成员（`:11-35`）；
- `app/proguard-tauri.pro` 只保 `TauriActivity.getPluginManager()` 一条成员（`:3-4`）；
- `app/proguard-rules.pro` 通篇是 AGP 模板注释，**零条规则**。

⇒ 我们自己那三份文件对这一格的贡献是**零**，反射派发面在**本仓的配置里**今天没有保证。敞开的后果：
`PlatformPlugin` / 新增的 `SharePlugin` 的 `@Command` 方法名（`setKeepAlive`、`notifyMessage`、`saveToMedia`、`takePendingShare`）
和 `@InvokeArg` 类的字段（`KeepAliveArgs.on`）都是**反射按名字找的**（`PluginHandle.kt:38` 读 `getAnnotation(TauriPlugin::class)`、
`:163-173` 逐个方法 `isAnnotationPresent(Command::class)`；`invoke.parseArgs` 靠 Jackson 按字段名绑。注意 `PluginManager.kt` 全文零次注解读取，
本档第一版把反射记在 `PluginManager` 名下是错的），
R8 改名或裁掉之后**编译不报错、门不报错**，症状是前台服务与通知在 release 装机上静默失效——
而 §7.3(c) 已经登记过「键名不匹配会静默降级成 `on = false` 并照报成功」，混淆是同一格的第二个触发源。

**一处必须收窄的口径（Task 11 评审轮读到的框架侧事实）**：敞开的不是「全世界没人保」，而是「本仓的配置里没人保」。
tauri 自己随库带了一份 `mobile/android/consumer-rules.pro`，`:19-25` 就是 `-keep @TauriPlugin public class * { @Command public <methods>; … }`、
`:27-29` 就是 `-keep @InvokeArg public class * { *; }`，经同目录 `build.gradle.kts:16` 的 `consumerProguardFiles` 挂上。
所以本节真正要保的不是「从无到有」，而是**不把这一格押在一份仓外、随 cargo 版本漂移、且对源码依赖是否真传播尚未验证的文件上**
（`:tauri-android` 是 `tauri.settings.gradle` 里的源码 project 依赖，AGP 对它是否传播 consumer 规则**没有读数**，Task 13 读合并配置）。
另外那份框架规则**覆盖不到**的一格今天确实敞开：框架基类 `app.tauri.plugin.Plugin`（`Plugin.kt:45`）**没有** `@TauriPlugin`，
却带 4 个走反射派发的 `@Command`（`registerListener`/`removeListener`/`checkPermissions`/`requestPermissions`，`:233/:247/:267/:292`）
——它只由下面第三条规则保着，所以第三条**承重**、不是冗余（A/B 读数见计划 Task 11 Step 1）。
另有一条要一起处理：M3b spec `:207` 写着「类上带 `@Keep`」——**插件类上没有**（本轮 grep 过 `PlatformPlugin.kt`：只有 `@TauriPlugin`），
那句是 spec 超前于实现的登记，本档把它落实。
（落实时的现场校正，2026-10-16 Task 11 预检复量：这句「全文无 `Keep` 注解」已被本档 Task 2 推翻——`PlatformPlugin.kt:20` 有 `import androidx.annotation.Keep`、`:37` 有 `@Keep`，但两条都服务于 `SaveToMediaArgs` 那个 `@InvokeArg` 载荷类，**插件类 `:54` 依旧只有 `@TauriPlugin`**，所以「落实」这一格仍然成立；`SharePlugin.kt` 则是 import 与注解两条都缺。留下的教训：「全文无 X」这种全称断言只在写下的那一刻有效，加一个注解就过期，要写就写成「哪一格没有」。）

**修法（写进我们自己那份 `proguard-rules.pro`，两份 AUTO-GENERATED 一字不动）**：按注解保，不按类名枚举——

```pro
-keep @app.tauri.annotation.TauriPlugin class * { *; }
-keep @app.tauri.annotation.InvokeArg class * { *; }
-keepclasseswithmembers class * { @app.tauri.annotation.Command <methods>; }
-keepattributes *Annotation*
```

（`@InvokeArg` 那条保的是 Jackson 要按名字读的字段；`<methods>` 那条保的是框架基类 `Plugin` 的 4 个反射命令，见上。**注解在 keep 规则里写在哪一位决定它筛什么**：写在 `class` 之前筛**类注解**，
写在成员类型之前筛**成员注解**；放错位的规则不报错、只是静默匹配空集。本档第一版正是错位的——
`-keepclassmembers class * { @InvokeArg *; }` 与 `-keepclassmembers @Command class * { *; }` 两条都是死规则。
依据有两层，第二层是今天才补上的硬读数：
① 框架源码的 `@Target`——`annotation/InvokeArg.kt:8` 是 `@Target(AnnotationTarget.CLASS)`（**只**能挂类，所以永远匹配不到成员），
`annotation/PluginMethod.kt:8` 声明的 `annotation class Command` 无 `@Target`、我们的代码把它挂在方法上（所以 class 位匹配不到任何类）；
② **R8 自己会报死规则**——`~/Library/Android/sdk/cmdline-tools/latest/lib/r8.jar`（8.2.33）喂上 app + tauri 两份真实 class 输入后，
那两条各自打出 `Proguard configuration rule does not match anything`，而上面这四条**一条都不打**。这条探针的完整命令与口径限制在计划 Task 11 Step 1，
它证「语法有效 + 这四条确实匹配得上」，不证 release 的最终合并配置。）

`-keepattributes *Annotation*` 与前三条是两回事：前三条管**收缩期怎么匹配**，这一条管**运行时反射能不能在 dex 里读到注解**
（`PluginHandle.kt:38/163-173` 用 `getAnnotation()`/`isAnnotationPresent` 扫）。AGP 9.3.1 的默认 proguard 配置里是否已经带同名规则，
**今天没有读数**（release 尚未构建过），所以按双保险留着。Task 13 首次 release 构建的取证点因此是三条，都读 `build/outputs/mapping/universalRelease/`：
`configuration.txt` 里 (a) AGP 默认配置带不带 `*Annotation*`、(b) tauri 那份 `consumer-rules.pro` 有没有进合并列表，`mapping.txt` 里 (c) `KeepAliveArgs.on`
与 `app.tauri.plugin.Plugin` 必须不出现改名。

**必须先复量的一格**：release 块今天写的是 `optimization { enable = true }`（AGP 9 的形状，`build.gradle.kts:41-51`），
而 debug 块显式 `isMinifyEnabled = false`（`:33`）。`optimization.enable` 是否等价于旧的 `isMinifyEnabled = true`、
`proguardFiles` 是否随之生效，**没有证据**——计划开工的第一发探针直接量：release 构建后 `build/outputs/mapping/**/mapping.txt`
（或 `usage.txt`）**存不存在**。存在 = R8 跑过，本节是承重；不存在 = 今天 release 根本不混淆，三条 keep 规则**照样落**
（按注解保不依赖混淆是否开着，代价是零），并把「release 未开混淆」登记成事实而不是假设。

  **M3c 实测答案**：`build/outputs/mapping/**/mapping.txt` **在位**（读数见 `m3-acceptance.md` §8 的 U68 那一行）
  ⇒ release 侧 R8 **跑过**（AGP 9.3.1 的 `optimization { enable = true }` 确实触发 R8），本节那三条按注解的 keep 规则**是承重**。
  取证点 (a) 的实测口径：`configuration.txt` 里 `keepattributes` 含 Annotation 的 6 行中，AGP 9.3.1 默认段（`:1` 段头、读数在 `:14`）
  是 `AnnotationDefault`…`Signature` 的多行枚举式、**不带 `*Annotation*` 通配**；通配那行 `:150` 来自 app 自己 `proguard-rules.pro`（段头 `:93`），
  逐段行号归属见 `m3-acceptance.md` §8 U68 取法列——所以 (a) 的答案是「默认不带，app 那条独立在场」。

**判据**：这一格的验收是本文 §7 表的 **U68** 那一行（四条同时绿才算过），判据只在那儿写一次，本节不建第二张。

### 6.5 同车清单（照 §7.3 全带，别只挑一条）

本档这一次合法重编**必须**同时带上 `m3-acceptance.md` §7.3 的 (a)–(g) 七格与 (h) 那条已落地的码
（`f0bdff7`，动 `crates/osnet`）。其中 (e)/(f) 是 `android_apk.sh` 的判据与输出面，本档反正要重跑那道门——
**顺带一起修**，不留到下一档。(a)–(g) 的真机复验落点是本文 §7 的 U67，(h) 的落点是 U69。

## 7. 门的同步与验收

**门侧同步（两条，都要真跑一次门才有读数）**：`android_apk.sh` 加本文 §5 末那条 `<intent-filter>` 恰好一条的断言（与 §7.3(e) 同一次重跑一起验，一次重编不欠两回）；新建 `scripts/m3/android_apk_release.sh`（本文 §6）。

**可测核心（Rust/纯函数/Node，RED 先行）**：
`save_mode_for(platform)` 的三值表；`SharePayload` 的判据侧等价物（Kotlin 无法在 JVM 单测里跑 tauri 的 Invoke，
于是净化文件名与 MIME→分支这两段抽成 Kotlin 纯函数，用 `crates/app/gen/android/app/src/test/...` 的 junit4 跑——
该依赖今天已在（`build.gradle.kts` 里 `testImplementation("junit:junit:4.13.2")`），但**门不跑 gradle test**，
所以那两条测试由脚本手工跑一次并归档读数，登记为「非门覆盖」）。

**真机清单 U62–U69**（判据都写成能一眼判红绿的形状）：

| 编号 | 判据 | 取法 |
|---|---|---|
| U62 | 别的 app（系统「文件」）分享一个 PDF → oschat 出现「要发给谁」，点 Mac 后 Mac 收件箱出现该文件且字节数一致 | `adb shell am start -a android.intent.action.SEND -t application/pdf --es android.intent.extra_stream <uri>` 只作兜底复现，正跑用人工分享面板；Mac 侧核 `osctl inbox`/界面上的 size |
| U63 | 热启动（oschat 已在后台）分享一段文本 → 同样进「要发给谁」，不重启 app | 前后台各一发，`dumpsys activity` 佐证进程没换（pid 不变） |
| U64 | 冷启动分享：app 已划掉，从分享面板进来后那一条意图仍在 | `am force-stop` 后走一发 |
| U65 | 收件箱点一条文件 → 手机提示「已存到系统「下载」」，`adb shell content query --uri content://media/external/downloads`（或 `run-as` 列目录）能指到那一格 | 两条 API 分支各按设备实际档位判，读数以「目录 + 文件名 + size」三列进归档 |
| U66 | release APK 装得上、签名与 debug 不同、且旧 debug 版**被拒覆盖安装**（升级路径由签名决定，这是 release 产物唯一能自动判的语义） | `apksigner verify --print-certs` 两份并排 + `adb install -r` 的报错文案（预期是签名不符，属**判据**不是故障） |
| U67 | §7.3 同车清单的复验，分三档：**真机档** (a)(b)(c)(g)——`KeepAliveService` 不再在 `intent==null` 时自建通知、回前台重发 `set_keep_alive`、`on` 键显式、服务里有日志（`oschat-service` tag 真有行）；**登记档** (d)——`POST_NOTIFICATIONS` 运行时申请要 API ≥ 33 才触发，当前装机是 API 31，按 §7.2 的 L-4 口径**只登记不判**；**门读数档** (e)(f)——门的输出里有 `tags.length` 断言、且两处「U48–U55」括注已换口径 | 各自的真机判据沿用 §7.2/§7.3 原文，不重述；(e)(f) 直接取 `android_apk.sh` 的 stdout |
| U68 | release 产物上混淆没有打断反射派发：**四条同绿**才算过——前台服务在（`dumpsys activity services` 有 `KeepAliveService`）、新消息通知出得来、「另存」能用、分享进来能用。任一静默失效即红（编译与门都不会报，见本文 §6.4） | release APK 装机，四条各取一发读数；判据与 U56/U57 同源，不重述 |
| U69 | §7.3(h) 那格「进包」的复验：手机退圈后，Mac 侧名单里那条**消失**，不再是「仍在圈内·不在线」 | Mac 界面 + `osctl peers` 各一发（`osctl peers` 会起一条临时 Osnet，不与常驻 serve 同跑）；两份读数并排进归档 |

归档位置：`docs/superpowers/capture/m3c-android-distribution-<date>/`（不写设备序列号；截图先过 §7.1 那条过滤器口径）。

## 8. 安全约束（全文沿用，本轮无一放松）

`secret`/`device_token`/任何私钥形态绝不进 IPC 响应、日志、截图、归档；`oschat.toml` 取值不进日志；
不 cat `intro.sqlite`；上游异常原文永不上屏（固定中文文案单源）；分享进来的文件名**必须净化后才拼路径**；
分享的**内容**不进日志（连截断版都不打）；探针圈收干净；不新增运行时系统依赖；VPS 不加新包；本轮不 push。

## 9. 风险与已知限制

| 风险 | 处置 |
|---|---|
| `evaluateJavascript` 推给 JS 时页面还没起（冷启动那一发早于 `DOMContentLoaded`） | Kotlin 侧留一个「未消费的最后一发」挂起槽，JS 注册钩子时由 JS 主动取一次 `pending_share()`（Rust 命令，内部走已有的 `run_mobile_plugin_async` 到 Kotlin 的 `takePendingShare`）——这仍是事件驱动，不是轮询；两发之间不做队列（分享面板一次只出一件事） |
| 别的 app 给的 `content://` 可能读不到（对方只授权了瞬时 URI） | 读失败即回固定人话「无法读取那份分享」，不重试不排队；URI 权限不长期持有（不做持久化授权，那是另一条产品线） |
| MediaStore Downloads 在部分厂商 ROM 的 Files 里排序靠后 | 归档里登记实际落点路径，不承诺「在系统下载列表第一屏看得到」 |
| release 签名一旦换 keystore，老装机全断 | §6.2 断言 3 的指纹 fixture 就是这一条的门；keystore 落仓外由人保管，本档不生成、不入库、不代存 |
| 三块同车 = 一次装机判据变多，U62–U69 有一发需要 USB 而设备不在手 | 沿用 M3a/M3b 的口径：判定栏可留空并登记「装机顺延」，不许写 FAIL，也不许写 PASS |
| `filesDir/oschat-share/` 只写不删（发完之后那份拷贝没人管） | 本档**不做**自动清理：M3b 那条 7 天清理只认库里的 `blob_path`，往它里面塞一条「顺手清分享目录」会把两个生命周期搅在一起。登记为已知限制（§7.2 同一格口径），卸载即由系统回收 |

## 10. 文件清单（谁改哪）

| 文件 | 动作 |
|---|---|
| `crates/app/gen/android/app/src/main/AndroidManifest.xml` | **一条** `<intent-filter>`（`SEND`+`SEND_MULTIPLE`+`*/*`）；**零条 uses-permission** |
| `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt` | 新建（`load`/`onNewIntent`/落盘/推 JS + 挂起槽） |
| `crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt` | 同车清单 (c)：`on` 键显式（配 Rust 侧 `#[cfg(test)]` serde 断言）；(d) 在 `load` 里申请 `POST_NOTIFICATIONS`——经 `Activity.requestPermissions`，**不是** `generated/PermissionHelper.kt`（那份只有「查」的口子，本轮通读四条全是 `has*/getUndefined*`）；补类上的 `@Keep`（落实 M3b spec `:207` 那句超前于实现的话） |
| `crates/app/gen/android/app/src/main/java/com/oschat/app/KeepAliveService.kt` | 同车清单 (a)：`intent == null` 不再 `asForeground()`（或改回 `START_NOT_STICKY`）+ `startForeground` 套 `try/catch`；(g)：补 TAG 与关键分支日志，让 `oschat-service` 那条 tag 真有 call site |
| `crates/app/gen/android/app/proguard-rules.pro` | 本文 §6.4 那三条按注解的 keep 规则（两份 AUTO-GENERATED 一字不动） |
| `crates/app/gen/android/app/src/test/java/com/oschat/app/SharePluginTest.kt` | 新建（文件名净化 + MIME 分支两条纯函数判据） |
| `crates/app/gen/android/app/build.gradle.kts` | release `signingConfigs` + `keystore.properties` 读取 |
| `crates/app/gen/android/app/keystore.properties` | 新建但**git-ignored**；`.gitignore` 加一行 |
| `crates/app/src/platform.rs` | `oschat_share` 插件注册与句柄、`save_to_media`、`take_pending`、文案单源、纯函数判据 + 测试（同车清单 (c) 的键名断言也落在这里） |
| `crates/app/src/commands.rs` | `save_to_media(id)` 与 `pending_share()` 两条命令；`SAVE_NOT_ON_ANDROID` 下线 |
| `crates/app/src/dto.rs` | `save_blocked` → `save_mode` 三值表 + 测试改写 |
| `crates/app/src/lib.rs` | Android 分支注册第二个插件；命令表加**两条**；同车清单 (b)——回前台那次 `set_keep_alive(desired)` 的 Rust 生命周期观察者 |
| `crates/app/ui/src/{main.js,store.js,state.js,Conversation.vue,glass.css}` | `__oschatShare` 注入、`sharedArrived` 动作、启动取一次 `pending_share`、入口由灰改分平台（`state.js:30` 那条注释同步改） |
| `scripts/m3/android_apk_release.sh` | 新建（本文 §6） |
| `scripts/m3/release-signer-fixture.txt` | 新建（只有证书指纹） |
| `scripts/m3/android_apk.sh` | 本文 §5 末那条 `<intent-filter>` 恰好一条的断言（新增面必须有断言）+ 同车清单 (e)/(f) 两条顺带修——debug 侧的 variant 今天已钉在 `:107-109`，本档要动的是补 `tags.length` 断言与两处括注；release 脚本按同一条口径再钉一次自己的 variant（要重跑门，本档已重跑） |
| `docs/superpowers/m3-acceptance.md` | §7.3 八格回填 + U62–U69 判定栏（新 §8 或续在 §7 之后） |
