# M3a — Android 可安装可验收的 app · 设计

日期：2026-10-14 · 分支 `main` · 上游：总 spec `2026-10-10-oschat-cross-device-sync-design.md` §10（M3 平台集成）
拆分决定（用户已确认）：M3 拆两步——**M3a 本文档**（手机装 APK、入圈、当双设备验收的第二台）与
**M3b**（分享面板 intent-filter、dataSync 前台服务、通知渠道、MediaStore 另存、release 签名分发）。
动机：M5 的 U37–U47 需要两台真实设备；用户的手机就是第二台，M3a 解锁它。

## 1. 目标与非目标

**目标（M3a 完成判据）**

1. `scripts/m3/android_apk.sh` 全自动门绿：工具链预检 → `tauri android build --apk --debug --target aarch64` → APK 存在且 `apksigner verify` 通过。
2. debug APK 经 USB（adb）装到用户手机：能建圈/入圈（匹配码）、径向面显示圈子 peer 与局域网设备、Mac↔手机文本互发（含接收确认门）、手机收 Mac 文件（app 私有目录，sha256 一致）。
3. M0 遗留条件 (a)（`probes/2026-10-10-m0-dataplane-result.md:32`：easytier-core/ring 对 `aarch64-linux-android` 的 API 验证欠账）由这条真实构建兑现并在台账闭环——编不过即门红，不存在「check 过了跑不起来」的中间态。
4. 真机清单 U48–U55（§7）交用户跑，判定栏回填。

**非目标（全部划给 M3b，本文档不实现、不预留半截）**

- 分享面板（intent-filter）、前台服务与后台存活（Doze 对抗）、系统通知渠道、MediaStore「另存到公开目录」、release 签名与分发、x86_64/模拟器产物门、iOS。

## 2. 构建与工具链

- 开发机命令行工具链（用户已授权安装，全在用户目录/标准位置，不装 Android Studio IDE）：
  JDK 17（brew `openjdk@17`）、Google `cmdline-tools` → `sdkmanager` 装 `platform-tools`、
  `platforms;android-*`、`build-tools`、`ndk;{version}`。
  **SDK/NDK 的具体版本号不凭记忆钉死**：一律以 `tauri android init` 生成物（`gen/android` 的 gradle 配置）
  与 `tauri android build` 的报错要求为准，计划期实测后把实际装的版本号写进门脚本预检清单（决策规则，不是 TBD）。
  环境变量 `ANDROID_HOME` / `ANDROID_NDK_HOME` 落 `~/.zshenv`（构建门脚本不假设交互 shell）。
- `tauri-cli` 用 `cargo install --locked --version "~2.12"` 安装，与 Cargo.lock 的 tauri 2.12.x 同代
  （Tauri 的 conf schema 与 CLI 版本强耦合，肉眼门定版教训：以 lock 里的 crate 版本反推 CLI 区间）。
- `tauri android init` 生成 `crates/app/gen/android/`（gradle 壳工程）**入仓**——Tauri 官方约定生成物是工程一部分，
  后续 M3b 要改 manifest/加服务就在它上面改。`.gitignore` 只排 gradle 构建缓存（`gen/android/**/build/`、`.gradle/`）。
- 产物口径：**只出 arm64-v8a debug APK**（`--target aarch64 --debug`，Tauri 默认 debug keystore 自动签名）。
  minSdk 用 Tauri 2 默认 24（Android 7.0）；不做 release、不做 universal。
- 首次构建需联网（gradle 依赖 + crates.io 对 aarch64 的 target 拉取），与 G8 同理**不许 `--offline`**。

## 3. Rust 侧平台切分（三处，不侵入共享逻辑）

1. **数据目录**（`crates/app/src/lib.rs`，`run()` 内的数据目录块）：`osshare::config::data_dir()` 走 `dirs::config_dir()`，
   Android 上恒为 `None` → 现状的「拿不到就退出」在手机上必炸。改法：目录解析挪进 `setup`——
   桌面分支保持 `data_dir()` 原样（含 `OSCHAT_DATA_DIR` 测试注入点，一字不动）；
   Android 分支用 Tauri path resolver 的 `app_data_dir()`（app 私有目录，卸载即清；
   resolver 要 AppHandle，所以 `AppState` 的创建随之入 setup）。**退出收尾拿的还是同一个 Arc 内体**——lib.rs 里那条
   「不许改成闭包里 app.state::<AppState>()」的可见性纪律原样保持（外层句柄用显式克隆链传，不用二次查表）。
   `oschat.toml` 的权限与内容口径不因换目录而变：secret/device_token 仍只在本地文件，从不出界。
   执行期勘误：原文这一条锚的是 `crates/app/src/main.rs:24`（数据目录块），`794beda`（装配上移 `lib::run` + `mobile_entry_point`）起
   装配整体搬进 `crates/app/src/lib.rs` 的 `run()`，`main.rs` 只剩 `fn main() { app::run(); }`（现 11 行）——本条说的是搬动后的同一块。
2. **日志出口**：`tracing_subscriber::fmt()` 写 stderr，Android 上等于黑洞、logcat 取不到证据。
   Android 分支把同一 `EnvFilter` 的输出桥到 logcat（计划期已决：`extern "C"` 直连 liblog 的
   `__android_log_write`，挂在 tracing 的 fmt Layer 上——零新依赖；`android_logger`/`tracing-android`
   这类桥接 crate 多年不更新，不值得钉）。
   **F-3 卫生口径跨平台不变**：dev filter `warn,osnet=debug,osshare=debug,app=debug`、release 裸 `warn`、
   easytier 系永不 lift（`dev_filter_hygiene` 测试钉的字符串层与平台无关，继续有效）；
   logcat 与 stderr 都只是出口形态，EnvFilter 是唯一闸。
3. **窗口与玻璃**：vibrancy 两块 `cfg(target_os)` 天然不进 Android；tauri.conf 的桌面窗口参数
   （transparent/titleBarStyle/…）移动端被忽略，不需要拆 conf（Tauri 按平台取子集）。
   前端 `data-platform` 在 Android 走**渐变退化分支**：`std::env::consts::OS` 在 Android 上是
   `"android"`，glass.css 现存两条选择器（`--inset` 与渐变底）都只列了 linux/unknown，
   需要各补一条 `[data-platform='android']`——扩选择器，不新增规则（勘误：原文「零新 CSS」按此理解）。

## 4. 权限与 manifest

- 需要的权限只有 `INTERNET`（Tauri 模板默认带，构建后从合并 manifest 里核对一遍作为证据，不新增申请）。
- 发现面用全局广播 `255.255.255.255:7444` + 好友单播（`discovery.rs::ping_all` 现状），
  **不是 multicast** → 不需要 `CHANGE_WIFI_MULTICAST_STATE`。
- 不申请任何存储/位置权限：收件落 app 私有目录；「另存到公开目录」在 Android 上**入口外观不变、点击即回固定文案、不弹系统选择器**
  （执行期口径：不置灰、不 `disabled`——按字面置灰就点不动，也就出不了那句文案；拦截兜在 `save_to` 的 Rust 早返回上，
  界面侧只看 `saveBlocked` 在场与否。`m3-acceptance.md` 的 U54 与该清单 §5 已写明「看到按钮没变灰是设计行为、弹出选择器才是 FAIL」，以此为准）。
  文案走 app 侧新增常量 `SAVE_NOT_ON_ANDROID`
  （commands.rs，与 `LAN_NOT_READY` 同一先例；勘误：原文「复用 user_copy 表加 token」不取——
  `ShareToken` 是分享线协议的枚举，UI 门不许塞进协议表），经 `circle_status` 的新字段
  `saveBlocked`（Option，形态同 `lanError`）下发，前端只渲染不建表。
- 确认门与文件选择走 `tauri-plugin-dialog` 2.8（Android 实现为系统 AlertDialog / SAF 选择器），前端 `host.js` 不改。

## 5. 移动端 UI 口径

- M5 径向面是 vmin 尺度 + 底部抽屉，竖屏天然可用；M3a **不做专门移动端重排**。
- 真机验收先跑，破在哪修哪，预算封顶一条 CSS media query 的量级（预期破点：软键盘弹起遮挡抽屉输入框、顶栏挤压）。
- 手机侧「发文件」入口保留（dialog 插件能开 SAF），但**验收不承诺**大文件从手机发出——厂商选择器行为不在本轮锁死。

## 6. 已知限制（如实登记，不当 bug 修）

- **Doze/后台冻结**：息屏或切后台后厂商省电会冻结 socket，圈子面与 LAN 面的后台存活归 M3b 前台服务；
  M3a 全部验收在「亮屏 + 前台」下跑。
- **AP 隔离**：与 Mac 侧 U 清单同一前提——手机与 Mac 连同一 Wi-Fi 且路由器不开 AP 隔离；
  扫不到先查网络环境再查代码（M5 清单 §0 的口径沿用）。
- 手机与 Mac 各持独立 `oschat.toml`，手机入圈走既有 create/join 匹配码面，**零协议改动**。

## 7. 门与验收

- **自动门** `scripts/m3/android_apk.sh`（仓库根跑）：
  ① 工具链预检（`java -version` ≥17、`$ANDROID_HOME`/`$ANDROID_NDK_HOME` 在位、`tauri` CLI 版本区间）；
  ② `npm run build --prefix crates/app/ui`（APK 内嵌 dist，先产）；
  ③ `tauri android build --apk --debug --target aarch64`；
  ④ APK 存在 + `apksigner verify` 通过。读数落 `docs/superpowers/capture/m3-<日期>/`。
- 既有门全部不动：workspace 测试、node --test、gzip 预算、M2 G1–G8 回归、lan_e2e 五步。
  **G8 不扩 android 目标**——真实 APK 构建比 `cargo check` 强，另立 check 门是重复。
- **真机清单 U48–U55**（`docs/superpowers/m3-acceptance.md`，装机与 logcat 取证由我经 adb 自动化，判定是用户肉眼）：
  - U48 adb 装机首启：窗口出来、径向面画出（渐变退化底）、无白屏无崩。
  - U49 手机建圈或匹配码入圈：顶栏圆点绿、`circle:changed` 通道在 logcat 留痕可查。
  - U50 手机径向面看到 Mac 的圈子 peer（圆球环内）+ Mac 端看到手机。
  - U51 LAN 互扫：手机与 Mac 互为环外方棱球；U37 同判据（漂移/正向标签/悬停停转在触屏上按「点选停转」等价口径）。
  - U52 Mac→手机直发文本：手机弹系统确认 → 接受落收件箱。
  - U53 手机→Mac 直发文本：Mac 弹确认 → 落收件；拒绝路径出红脉冲。
  - U54 Mac→手机发文件（如 64MB）：手机收件落私有目录，`adb shell run-as` 取回后 sha256 与源一致。
  - U55 断 Wi-Fi 30s 重连（亮屏前台）：节点翻灰再回在线，无需重启 app。
- **台账**：`docs/superpowers/m2-app-acceptance.md` 加 §9（M3a 门读数 + M0 条件 (a) 闭环记录）。

## 8. 安全约束（全文沿用，M3a 无一放松）

- `secret` / `device_token` 绝不进 IPC 响应、绝不进日志（logcat 与 stderr 同闸）；
  6 位匹配码只进弹窗文案一次，不落日志不进存储。
- `oschat.toml` 内容不入仓——**按字段分三档**（M3b 收窄：字面版「内容一律不入仓」永远做不到，
  `SavedConfig`（`crates/osshare/src/config.rs`）里的 `display_name`/`hostname` 就是这份配置的字段，而径向面必须把它们画出来，
  U50 的判据本身依赖它）：
  - **绝不允许**入仓/入日志/入截图：`secret`、`device_token`，以及任何私钥形态。
  - **允许出现在归档**：`network_name`、6 位匹配码（只进弹窗/顶栏那一处，即上条口径）、虚 IP、`display_name`/`hostname`（设备显示名与节点标签是产品可见面）。
  - **一律不进日志**：任何配置**取值**——logcat 只许出现字段名形状（如 Debug-print 的 `network_secret: None`）。
  归档（含 logcat 摘录、截图）仍按**取值形态**扫描零命中，口径不变；变的只是「零命中」的主语从「内容」收成上面第一档。
- 原始上游错误文本永不上屏；Android 新增的用户可见文案（§4 那句「本机不支持另存到公共目录…」的提示）进 Rust 侧单源表
  （app 常量，见 §4 勘误），前端不建第二张表。
- 不新增运行时系统依赖；工具链是开发机依赖，已经用户显式授权。

## 9. 风险表

| 风险 | 缓解 |
|---|---|
| ring/easytier 在 NDK 下编译失败（M0 条件 (a) 兑现不了） | 门②③立刻红；退路是钉 Tauri 推荐 NDK 版本重试，仍不过则回到总 spec 方案 B 预案（本轮不预写） |
| gradle/依赖下载被网络卡（首次构建） | 脚本显式报错不吞码（G8 读数纪律同款）；重跑幂等 |
| tauri-cli 与 conf schema 版本漂移 | CLI 版本区间钉 `~2.12`，与 Cargo.lock 同源；肉眼门定版教训沿用 |
| 厂商 ROM 对前台 socket 的额外限制（Doze 之外还有省电黑名单） | 已知限制 §6 如实登记；U55 只承诺亮屏前台 |
| 触屏无 hover，「悬停停转」判据失效 | U51 的等价口径：点选节点即选中会话，同时全场停转（`:has(:hover)` 之外不加新机制，触屏上以选中态为准）——真机若完全不触发停转，登记为 M3b 触屏交互项，M3a 不阻塞 |
