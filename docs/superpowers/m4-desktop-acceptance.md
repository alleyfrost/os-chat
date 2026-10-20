# M4g–M4h — 桌面发布、常驻与分享接入面 · 验收记录

日期：2026-10-20 · 分支 `main` · 依据 `specs/2026-10-19-m4g-desktop-residency-design.md`（§0–§5）
与 `specs/2026-10-20-m4h-macos-share-intake-design.md`（§6 续段）

这一档收的是 **M4g-T6**：`scripts/m4/desktop_bundle.sh` 构建门 + 首次打包产物 + 肉眼门 U100–U107 的实跑读数。
判据层（`desktop.rs` 四条纯判据 + 文案表 + tray id 表）、接线（关窗即隐藏 / Reopen / 单实例 / 托盘 / 两平面通知发射 /
自启两条命令）与 bundle 配置在 T1–T5 已提交，由本档的 ①② 两步复量，不在这里重述。
§6 是 **M4h-T7** 的续段：分享接入面（`oschat://` / `file://` / 托盘剪贴板）的离线门 + U113–U120 实跑读数。

**跑的是打包产物**，不是 `cargo tauri dev`：`open ./oschat.app`（LaunchServices 拉起），日志用
`open --env RUST_LOG=debug --stdout/--stderr` 收进 `/tmp/m4g-app2.log`。release 默认 filter 是裸 `warn`，
debug 是本次取证显式 opt-in（`RUST_LOG=debug`）——下面 §4 会说明为什么这件事本身是一格读数。

拓扑：一台 macOS arm64（本机）。**U103/U104 要第二台设备**，本轮不可跑（见 §5）。

---

## 0. 前置：构建门全绿

```bash
cd <仓库根>
bash scripts/m4/desktop_bundle.sh
```

2026-10-20 09:24 实跑（`/tmp/m4g-bundle.log`，exit 0）：

| 步 | 内容 | 读数 |
| --- | --- | --- |
| ① | `cargo test -p app --lib` | `test result: ok. 108 passed; 0 failed` |
| ② | 桌面常驻七文件离线判据 + 既有四判据复量 | 三条插件在桌面段、四条注册在桌面链、两平面各 1 处发射、`capabilities` 权限面逐字未变 |
| ③ | `npm run build` + `ui_budget.sh` + 前端下限门 | `UI BUDGET PASS: 46849B < 204800B`；es2018 零命中；CSS 四族零命中（235 条规则） |
| ④ | `cargo tauri build --features custom-protocol --bundles app` | `Finished 1 bundle`，`.app` 47.71 MiB |
| ⑤ | 产物结构断言 | `Contents/MacOS/oschat` 可执行、`CFBundleIdentifier=com.oschat.app`、`CFBundleExecutable=oschat`、`icon.icns` 在位、Mach-O 里 `/index.html` 字面量命中 6 次 |
| ⑥ | dmg 腿 + 结构复量 + 读数格 | 同上全绿；dmg 18M；`strings` 里 `127.0.0.1:1420` 命中 1 |

签名读数（本轮不修，登记为分发档成本）：

```
Identifier=app-d33d0c8eb07e0ea9
Format=app bundle with Mach-O thin (arm64)
flags=0x20002(adhoc,linker-signed)
Signature=adhoc
Info.plist=not bound
```

> 两处 `mainBinaryName` 的余痕：`CFBundleExecutable` 已是 `oschat`，但 adhoc 的 codegen identifier 仍叫
> `app-<hash>`（它是链接器按 crate target 名生成的，与 `mainBinaryName` 无关）。走 Developer ID 重签时
> 这一位会被 `com.oschat.app` 覆盖，所以本档不动它。

---

## 1. 判定工具（先钉这个，否则下面的读数不可读）

这一档的窗/托盘/Dock 判据**不能用 System Events**——本机实测（同一次跑里对照）：

- `count of windows` 对这张窗不可靠：窗配置是 `transparent: true` + `titleBarStyle: "Overlay"` +
  `macOSPrivateApi: true`，System Events 报 0 而窗口服务器仍报 1040x721 的窗在场。
- 更深的一坑：对它做一次 `entire contents of window 1` 遍历后，System Events 对该 App 的 AX 会话**永久中毒**
  （后续 `window 1` 报 -1719、`count of windows` 恒 0、取回的 14 个元素 `role` 全不可读），
  `killall "System Events"` 也不恢复。

换成这四个各自独立、且都能对照系统真值的判据（脚本在 `/tmp/m4g_*.swift`，本轮一次性探针，不入仓）：

| 判据 | 取法 | 证明的事 |
| --- | --- | --- |
| 窗在不在 | `CGWindowListCopyWindowInfo([.optionOnScreenOnly])` 按 pid 过滤 | 窗口服务器视角的合成窗（含编号、尺寸） |
| Dock 图标在不在 | `NSRunningApplication.activationPolicy == .regular` | 本档不调 `set_activation_policy`，regular 才是「点 Dock 唤回」的前提 |
| 托盘在不在 / 位置 | 裸 AX：`AXExtrasMenuBar → AXChildren`，再读 `AXPosition/AXSize` | 状态项个数与可点中心坐标 |
| 进程/端口 | `pgrep -xl oschat`、`lsof -nP -iTCP:7445 -sTCP:LISTEN`、`-iUDP:7444` | 常驻与数据面端口占用 |

另外三条驱动事实（踩过才知道的）：

1. **WebKit 的 DOM 要先点名才给**：遍历前必须对 App 元素
   `AXUIElementSetAttributeValue(app, "AXManualAccessibility"/"AXEnhancedUserInterface", true)`，
   否则拿不到 `AXWebArea`/`AXButton`/`AXTextField`。
2. **托盘左键要真事件**：对 `AXMenuBarItem` 做 `AXPress` 会激活 App 但**不**触发
   `on_tray_icon_event`（Tauri 那个回调读的是当前鼠标事件）。在状态项中心合成 `CGEvent` 左按下/抬起才会走到
   `reveal_main_window`。菜单只在右键弹开（`show_menu_on_left_click(false)`），没弹开时该项下没有 `AXMenu` 子节点。
3. **往 webview 的输入框写字要真点击**：`SetAXValue(AXValue)` 返回 ok 但不落（Vue `v-model` 收不到 input 事件），
   `AXFocused=true` + 整串键入也读不回。`NSRunningApplication.activate` 之后在输入框中心合成一次真实左键、
   再**逐字符**发 unicode 键入，文本才进 `state.onboardName`。U105 就是靠这条路打通的。

---

## 2. 肉眼门 U100–U107 · 实跑读数

同一枚打包实例跑完整个序列：pid **54489**、合成窗编号 **#10602**、`bundleId=com.oschat.app`、
托盘 frame `(981,4.5)+(36,24)`、日志 `/tmp/m4g-app2.log`。

- [x] **U100 关窗=隐藏** — **PASS**
  操作：`AXPress(AXCloseButton) -> ok`（红叉按 `subrole is "AXCloseButton"` 取，交通灯按钮 `name` 是 missing value）。
  读数：合成窗 1（`1034x717`，正在动画）→ **+2s 后 0**；`进程 pid=54489 活着`、`policy=regular(Dock有图标)`、
  `托盘 items=1`；`7445` LISTEN 与 `7444` 仍被 54489 持有；`关窗隐藏未生效` 命中 0；`panic` 命中 0。

- [x] **U101 唤窗（两个入口）且不是重新加载** — **PASS**
  操作 A：点 Dock 砖块（`click UI element "oschat" of list 1 of application process "Dock"`）。
  读数 A：合成窗 `count=1 #10602 1040x721`、`AX窗口 role=AXWindow`、`active=true`、**pid 仍是 54489**。
  操作 B：隐藏后在托盘中心 (999,16.5) 合成真实左键。
  读数 B：回到**同一个窗编号 #10602**（不是新窗）；再走一遍「隐藏→唤回」后，当时开着的设置浮层仍在 DOM 里
  （`AXButton title='收起'`、引导文案原样）⇒ **不是重新加载**。
  注：spec 那句「会话滚动位置保持」留作肉眼格；「浮层状态跨隐藏存活」是它的自动化等价判据。

- [x] **U102 单实例** — **PASS**
  操作：`open -n oschat.app`（强制第二实例）。
  读数：`pgrep 命中数=1`；日志那一发
  `2026-10-20T01:13:29.022909Z DEBUG 单实例：第二实例已交出控制权，唤回主窗`；
  窗 #10602 回到前台；`7445/7444` 仍属 54489（第二进程没抢到口）。

- [ ] **U103 通知（圈子面）** — **未跑（阻塞：要第二台设备）**，处置见 §5。
- [ ] **U104 通知（LAN 面）** — **未跑（阻塞：同上，且 LAN 面同机造不出广播域）**。

- [x] **U105 自启开关** — **PASS（两半）**
  前置：这台机器原本**未入圈**，而开机自启那一行只画在「已入圈」分支里
  （[Scene.vue:426-453](../../crates/app/ui/src/Scene.vue) 的 `v-else`），所以先按 §1(3) 那条路把设备名打进输入框
  → `创建圈子` 由 `enabled=false` 变 `true` → `AXPress` 后入圈成功（`mac-host 圈子在线`，
  `network_name=oschat-53d0f11e`，虚 IP `10.77.0.2`，主机名 `dev-1`）。
  设置浮层读数：`开机自启` / `已关闭` / 按钮 `开启`。
  打开半：`AXPress(「开启」) -> ok` →
  ```
  -rw-r--r--@ 1 alleyfrost staff 493 Oct 20 09:21 /Users/alleyfrost/Library/LaunchAgents/oschat.plist
  ```
  `plutil -p` 全文：
  ```
  "AssociatedBundleIdentifiers" => []
  "Label" => "oschat"
  "ProgramArguments" => [ 0 => ".../target/release/bundle/macos/oschat.app/Contents/MacOS/oschat" ]
  "RunAtLoad" => true
  ```
  ⇒ 登记指向的是**打包产物路径**，不是 dev 二进制（spec §10 那条「自启登记指向 dev 路径」的风险就此钉掉）。
  行回读 `已开启`、按钮文字换成 `关闭`。
  关掉半：`AXPress(「关闭」) -> ok` → 文件消失（`No such file or directory`），行回读 `已关闭`。
  旁证格（不算判据）：开着时 `launchctl list` 里那一行是 `application.com.oschat.app.<…>`——那是当前运行 App
  自己的 LaunchServices 登记，**不是**这个 plist 被 bootstrap 的证据。本轮没注销登录，所以
  「下次登录真自启」仍是未证边界。

- [x] **U106 干净退出** — **PASS（判据已按实测更正，见 §4）**
  基线：崩溃报告 `~/Library/Logs/DiagnosticReports` 里 oschat 计数 **0**；`panic` 命中 0；
  四条收尾失败关键词（`数据面收尾未成功` / `被命令持有` / `降级收尾未成功` / `收尾超过`）命中全 0。
  操作：在托盘中心合成**右键**（(999,16.5)）弹开 NSMenu →
  ```
  托盘项 children=AXMenu
  菜单项 2 条:
    1 AXMenuItem title='打开 oschat'
    2 AXMenuItem title='退出 oschat'
  AXPress(「退出 oschat」) -> ok
  ```
  （两条正是 `desktop::tray_menu_items()` 那张表，一字不多。）
  +4s 读数：`pgrep` 无命中（进程已退）；`tcp7445=0`、`udp7444=0`（两口释放）；崩溃报告计数仍 **0**；
  四条失败关键词与 `panic` 仍全 0。日志尾部是 easytier 自己的停链序列
  （`port-forward adapter stopping` → `peer … drop` / `PeerMap is dropped`），其中
  `ERROR I/O error: socket closed` 与 `WARN failed to send close event: channel closed` 是上游关 socket
  的常规噪音，不是本 App 的收尾失败分支。

- [x] **U107 产物可双击** — **PASS**
  操作：`open oschat.app`（dev server 不在跑，1420 空着）。
  读数：DOM 起来了——`AXWebArea 'oschat'`，按钮 `oschat 未加入圈子` / `刷新名单` / `扫描局域网` / `设置`；
  `lsof -nP -p <pid> -iTCP@127.0.0.1:1420` 命中 **0**（既没监听也没连出去）⇒ 界面来自内嵌产物。

---

## 3. 归档口径

- 本档只抄读数，不贴日志原文：那轮 `RUST_LOG=debug` 的输出里含上游 easytier Debug-print 的
  `NetworkIdentity`（内有 circle secret 明文），**一行都不抄进仓**。
- 匹配码不落档（它是活的凭证）。虚 IP、`network_name`、主机名按 M5 同口径允许出现。
- 探针脚本（`/tmp/m4g_*.swift`、`*.applescript`）是一次性取证工具，留在 `/tmp`，不入仓；
  要复用就照 §1 那张表重写。

---

## 4. 本档带回的 spec 更正（已回写进 spec）

1. **§8.2 判据⑤**「`Resources` 里内嵌前端产物命中 `/index.html`」是假的：`custom-protocol` 的产物是编进
   **Mach-O** 的，`Contents/Resources/` 下只有一个 `icon.icns`（本轮 `stat` 读数就三条：Mach-O、Info.plist、
   icon.icns）。门的真实判据是 `strings -a Contents/MacOS/oschat | grep -cF '/index.html'`，实测命中 6。
2. **§9 U106**「日志尾部有收尾那一发」过强：`supervisor::shutdown` 与 `reveal_main_window`、`RunEvent::Reopen`
   一样**只在失败时说话**（成功无日志行）。真实判据换成三条可自动化的：进程消失 + 两口释放 + 无失败关键词/panic/新崩溃报告。
   顺带一条口径：**`kill <pid>`（SIGTERM）不算这一格的证据**——它绕过 `RunEvent::Exit`，走不到收尾。
3. **§9 U105** 的 plist 路径实测是 `~/Library/LaunchAgents/oschat.plist`（`Label=oschat`，取自 App 名），
   不是 `com.oschat.app.plist`。
4. **U100 的取窗判据**补一句：这张窗在 System Events 里不可判，必须走窗口服务器（§1）。

---

## 5. 未证边界（登记，不在本档修）

| 项 | 缺什么 | 下一档怎么跑 |
| --- | --- | --- |
| U103 圈子面通知 | 第二台设备/对端发一条文本 | 对端发文本 → 本机看通知：标题=对端显示名、正文=「发来了一条消息」；**首次 `show()` 会先弹系统授权框**（这枚 adhoc 产物从没请求过通知权限），那一下要点「允许」，否则这一格读不到东西 |
| U104 LAN 面通知 | 同网段对端发来一个文件 | 通知正文带文件名；这一格专钉 M4e 那类「只接了一个平面」 |
| U105 半截：下次登录真自启 | 没注销登录复验 | 打开自启 → 注销/重启 → 桌面出 `oschat` 进程且 `lsof` 两口在它名下；验完关掉 |
| 分发签名 | 只 adhoc，`Info.plist=not bound` | Developer ID + notarize 一档（spec 已声明不在范围内） |
| Android 门复量 | `mainBinaryName` 改动后没重跑 Android 侧门 | 该字段只在桌面路径被读；仍应在下次接手机时随门复量一次 |

---

## 6. M4h 续段（macOS 分享接入面）· 离线门 + U113–U120 实跑

spec：`docs/superpowers/specs/2026-10-20-m4h-macos-share-intake-design.md`（§7 是这一段的清单）。

### 6.0 载体与提交前复量

同一枚打包实例：`target/release/bundle/macos/oschat.app`，`Contents/MacOS/oschat` **49,895,168 B**、
`Contents/Info.plist` **1,821 B**，两者 mtime 都是 `Oct 20 11:35:32`——构建门
`bash scripts/m4/desktop_bundle.sh` 在这一版源码上打过 `M4g DESKTOP BUNDLE GATE PASS`。

两份载体日志（都是 `open -a "$APP" --stderr <文件>` 接住的）：

| 日志 | 实例 | 用途 |
| --- | --- | --- |
| `/tmp/m4h-plain2.log` | pid **47590**（热启动段） | U113 / U115 / U116 / U117 / U119 / U120 |
| `/tmp/m4h-run3.log` | pid **59493**（U114 冷启动那一发） | 冷启动 + 载体复量 |

「stderr 真的接到了文件」这条不必靠推断：`lsof -p 47590` 里那一行是 `2u /private/tmp/m4h-plain2.log`。

提交前同轮重跑的三门：`node --test test/*.test.js` **339/339**；`cargo test -p app --lib`
**125 passed / 0 failed**；十文件离线判据 **26 条读数、rc=0**（比 M4g 那档多一条，多的正是 ⑰）。

### 6.1 判据 ⑰：桌面日志的载体——实跑读出来的两条缺陷

U117 那一发在修之前**读不到**，顺着这条往下挖出两格，都落了码、都各有红测：

| 缺陷 | 根因（读实的，不是猜的） | 修法 | 在产物上的证据 |
| --- | --- | --- | --- |
| 桌面 subscriber 的 writer 是 stdout | `tracing_subscriber::fmt()` 默认 `make_writer: io::stdout`；GUI 启动路径（Finder 双击 / `open` / 自启）下这个进程的 fd1 就是 `/dev/null` ⇒ 一条日志都不落，而「拒绝面没留痕」与「深链根本没进来」在日志里同形 | `.with_writer(std::io::stderr)`（判形状不判 filter：级别是用户可覆盖的面，writer 不是） | 修后 `lsof` 那行 `2u → 文件`；两份日志 1,028 / 395 行；⑯ 那枚固定事件名在文件里命中 3 次（U117 三条腿各一条） |
| 每一行裹着 ANSI 转义码 | 载体修好才看得见。`with_ansi` 的默认只看 cargo feature 与 `NO_COLOR`、**不看 writer 是不是终端**（tracing-subscriber 0.3.23 `impl Default for Layer`），而这一档的载体就是给人读的文件 | `.with_ansi(false)`（Android 那一支早就有，桌面补齐） | 修前 356 行里 **344 行**带转义码；修后两份日志 **0 行**（`grep -cF` 打 `ESC[` 计数） |

两条都走 TDD：先加红测（writer 不是 stderr 判红、`with_ansi(false)` 缺席判红、整块缺席判红），
观察到 `actual: 0 / expected: 1` 那种失败，再落判据与生产码。门里读数目本身也是判据——25→26。

### 6.2 环境阻塞：屏锁把界面那一半整段挡在外面

`ioreg` 的 `IOConsoleUsers` 里 **`CGSSessionScreenIsLocked=Yes`**（`CGSSessionScreenLockedTime=1792467526`）。
同场四条症状一起出现：

- oschat 的 DOM：`AXWindows count=1`，那一格 `role=**AXApplication**`（不是 `AXWindow`），遍历命中 **0** 个元素；
- 对 App 元素写 `AXManualAccessibility` 返回 **-25205**（attributeUnsupported）、`AXEnhancedUserInterface` 返回 **-25208**（notImplemented）；
- 托盘项本身读得到（`AXExtrasMenuBar` 那项 frame=`(909.0,4.5)+(36.0x24.0)`、中心 `(927,16.5)`），但合成右键后仍弹不开：children 里没有 `AXMenu`；
- `screencapture -x` 与 `screencapture -l<win>` 分别报 `could not create image from display` / `could not create image from window`。

「是屏锁还是这枚产物坏了」这条不能靠说，用同一支探针、同一场会话跑了第三方 App——形状一模一样：
Finder `AXWindows count=2`、那一格 `role=AXApplication`；Google Chrome `count=1`、同样 `role=AXApplication`。
⇒ 界面那一半（弹层、文件名与大小、菜单三项、剪贴板两发）本轮一律记 **环境阻塞（≠ PASS ≠ FAIL）**，
不拿「进程起来了、日志没报错」冒充它过了。对照：同一条判据链在 §1/§2（09:0x，未锁屏）是能读到
`AX窗口 role=AXWindow` 与 `AXWebArea 'oschat'` 的。

### 6.3 U113–U120 · 实跑读数（每条写明读到了哪半截）

sentinel 用 `M4HV2SENT9k3`；下面所有「命中」都是 `grep -cF` 的**固定事件名/哨兵计数**，不是新增行数
（release 的 warn 噪音约 2 行/s，行数不能当命中数用）。

- **U113 深链文本** `open "oschat://send?text=M4HV2SENT9k3"` — **交付门半截 PASS / 弹层半截 环境阻塞**
  读数：pid 47590 存活；这一段新增 5 行，`接入面没收下这一发` 命中 **0**、哨兵命中 **0**。
  口径：接受与拒绝在日志里就靠那枚固定事件名区分（拒绝必发一条，接受一个字都不打，§3.1）。
  所以 0 命中读作「这一发没走 Ignore 一支」，**不等于**「弹层出现了」。
- **U115 打开方式** `open -a "$APP" /tmp/m4h-u115.txt`（该文件 **73 B**）— 同上：新增 5 行、忽略名 0、哨兵 0；弹层里的文件名与大小 环境阻塞。
- **U116 `oschat://open`** — 新增 5 行、忽略名 **0**（这一支本就不该产生接入面痕迹，确实没产生）；
  「只唤窗、不弹层」两半都 环境阻塞：隐藏态的窗仍被窗口服务器列出（`oschat` 合成窗 count 恒 1，区分不了）。
- **U117 拒绝面** — **三条形状各产一条固定事件名**：

  | 腿 | 命令 | 新增行 | `接入面没收下这一发` |
  | --- | --- | --- | --- |
  | U117a | `open "oschat://nosuch?text=M4HV2SENT9k3"` | 6 | 1 |
  | U117b | `open "oschat://send?path=/tmp"`（目录） | 6 | 1 |
  | U117c | `open "oschat://send"`（空） | 6 | 1 |

  每条比接受腿多出的正好 1 行就是那一发 warn；U117a 把哨兵带进了 URL，日志里哨兵仍 0 命中
  ⇒ 拒绝面也没把 URL 的任何片段抄进日志。「界面无变化」半截 环境阻塞。
- **U118 托盘剪贴板** — **整条 环境阻塞**（屏锁下菜单弹不开，见 §6.2）。它同时是 U119 第二个正对照的来源。
- **U119 隐私实测** — `bash scripts/m4/intake_privacy_probe.sh /tmp/m4h-plain2.log M4HV2SENT9k3 接入面没收下这一发`：
  `① sentinel 命中 0 次（日志 989 行）` + `② 固定事件名「接入面没收下这一发」命中 3 次` +
  `M4h PRIVACY PROBE PASS`，rc=0。（989 行是跑探针那一刻的量，同一份文件后来涨到 1,028 行——载体一直在长。）
  另取三条活凭证做同源复量，先断言取到值再用（`secret`=20、`device_token`=32、`network_name`=15，只报计数）：
  plain2（1,028 行）与 run3（395 行）各 **0 / 0 / 0**。
  缺的半截：第二个正对照 `桌面剪贴板是空的` 命中 **0**——它只能由 U118 那一发产生。这一格读作
  **正对照缺席（环境阻塞）**，不读作 PASS：探针脚本对 0 命中本来就判红，本轮是靠只传一条名字才过的。
- **U120 不自动发** — **PASS**（这一条不需要屏）：`sqlite3 -readonly` 数 `data.sqlite`，
  跑序列前 `outbox=15 inbox=7`，六条腿 + 冷启动全跑完后仍 `outbox=15 inbox=7`
  ⇒ 没有哪条接入面自己调了 `sendText`。
- **U114 深链冷启动**（先 `kill -TERM 47590` 退出，再 `open -a "$APP" --stderr /tmp/m4h-run3.log "oschat://send?text=M4HV2SENT9k3"`）
  — **交付门半截 PASS / 弹层半截 环境阻塞**：新 pid **59493** 由这一发 URL 生出（进程起来这一条成立），
  run3 里忽略名 **0**、哨兵 **0**、ANSI **0**、`ERROR` **0**、`panic` **0**，`7445` LISTEN=1、`7444`=1。
  注：TERM 是探针路径，不是用户路径（用户路径是托盘「退出 oschat」，屏锁下弹不开）。

### 6.4 本档带回的 spec 更正

1. **§3.2 判据 ⑯ 那句「Ignore 那一发是接入面在日志里唯一的痕迹」需要一个载体才成立**：writer 若还是 stdout，
   这条痕迹与「深链根本没进来」同形。⑰ 就是为此而立的格（已在 `desktop_residency_checks.mjs` 头写全）。
2. **U113–U116 的「弹层出现」这一半，取证前提是「会话解锁」**，不是「app 在跑」：屏锁会话里
   **所有** App 的窗在 AX 上都退化成 `role=AXApplication`（§6.2 跑了 Finder/Chrome 做对照）。清单该把这一条写进依赖，
   免得下一轮把它读成缺陷。
3. **U116「只唤窗、不弹层」不能靠 `CGWindowList` 的 count 判**：M4g-T2 关窗即隐藏之后，隐藏态的窗仍被列出
   （实测 count 恒 1）。要么读 DOM，要么承认这一格是肉眼格。

### 6.5 一条裁决：不给「接受面」加固定事件名

屏锁把弹层六格全挡住之后，本轮考虑过在 `deliver_intake` 的接受那一支也补一枚内容无关的 warn
（那样冷启动那一发就能在日志里拿到正对照）。**裁决：不加。** 理由三条，都记在这儿免得下次再议：
① §3.1 第一条纪律的落点正是「接受的那一支什么都不留」，加一行是把设计改成取证工具；
② 它换不来弹层——只换来得知「交付门收下了」，而那一格已有离线判据（`platform.rs:332` 两发都在）与红测；
③ 界面读不到是硬件会话状态（屏幕锁着，探针不能代解），不是代码缺口。
若下一档仍受屏锁阻塞，再单开一档判这件事。

### 6.6 未证边界（M4h，登记不在本档修）

| 项 | 缺什么 | 下一档怎么跑 |
| --- | --- | --- |
| 弹层六格（U113/U115/U116/U117 的界面半截 + U118 整条 + U114 的弹层半截） | **会话解锁**（本机屏幕锁着；`AXManualAccessibility` 写不进去，托盘菜单弹不开） | 屏解后按 §6.3 同一批腿重跑 `/tmp/m4h_sheet.swift`：接受腿读 `needle 命中节点≥1`、U115 读文件名+大小、U118 读菜单第三项与空剪贴板那一发，再跑 U119 补上 `桌面剪贴板是空的` 那个正对照 |
| U114 挂起槽的下游 | 「进程被这一发生出 + 没走 Ignore」已读；「槽里的 payload 被 `take_pending_share` 取走并渲染成弹层」没读 | 同上；这一格专钉 spec §7 表里「`Opened` 早于 `setup`」那行排序不确定 |
| U116 的「不弹层」 | 隐藏态与可见态在窗口服务器里同形（count 恒 1） | 屏解后读 DOM：`oschat://open` 之后 `取消按钮=0 发送给按钮=0`，而 `oschat://send?text=` 之后各 1 |
| 接受面在日志里没有正对照 | 不是缺陷，是 §3.1 的设计（见 §6.5 裁决） | 需要时单开一档判「要不要留一枚固定事件名」 |
| release 的 warn 噪音 | 载体修好后才看得见量：约 2 行/s（61 行/11 s；六条腿各 18 s 里新增 5–6 行），全是 easytier 的 warn | 不是缺陷；但归档口径要留一句：**新增行数不是命中数** |
