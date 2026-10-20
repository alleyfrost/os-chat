# M4g–M4i — 桌面发布、常驻与分享接入面 · 验收记录

日期：2026-10-20 · 分支 `main` · 依据 `specs/2026-10-19-m4g-desktop-residency-design.md`（§0–§5）
与 `specs/2026-10-20-m4h-macos-share-intake-design.md`（§6 续段）。
§7 是 M4i 那一档，**没有自己的 spec**：它收的是上面两档登记下来的「未证边界」+ 一条按路线图重编的 Android 产物，
判据口径仍回到这两份 spec。

这一档收的是 **M4g-T6**：`scripts/m4/desktop_bundle.sh` 构建门 + 首次打包产物 + 肉眼门 U100–U107 的实跑读数。
判据层（`desktop.rs` 四条纯判据 + 文案表 + tray id 表）、接线（关窗即隐藏 / Reopen / 单实例 / 托盘 / 两平面通知发射 /
自启两条命令）与 bundle 配置在 T1–T5 已提交，由本档的 ①② 两步复量，不在这里重述。
§6 是 **M4h-T7** 的续段：分享接入面（`oschat://` / `file://` / 托盘剪贴板）的离线门 + U113–U120 实跑读数。
§7 是 **M4i-E** 的续段：屏幕解锁后把 §6 那六格「环境阻塞」重跑成读数，并把读码读出来的一格真缺陷
（交付门只交付不唤窗）走完整 TDD、重编产物、跑前后对照。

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
| 弹层六格（U113/U115/U116/U117 的界面半截 + U118 整条 + U114 的弹层半截） | **会话解锁**（本机屏幕锁着；`AXManualAccessibility` 写不进去，托盘菜单弹不开） | 屏解后按 §6.3 同一批腿重跑 `/tmp/m4h_sheet.swift`：接受腿读 `needle 命中节点≥1`、U115 读文件名+大小、U118 读菜单第三项与空剪贴板那一发，再跑 U119 补上 `桌面剪贴板是空的` 那个正对照 **→ §7.2 已全部读到，这一格结** |
| U114 挂起槽的下游 | 「进程被这一发生出 + 没走 Ignore」已读；「槽里的 payload 被 `take_pending_share` 取走并渲染成弹层」没读 | 同上；这一格专钉 spec §7 表里「`Opened` 早于 `setup`」那行排序不确定 **→ §7.2 读到弹层，这一格结** |
| U116 的「不弹层」 | 隐藏态与可见态在窗口服务器里同形（count 恒 1） | 屏解后读 DOM：`oschat://open` 之后 `取消按钮=0 发送给按钮=0`，而 `oschat://send?text=` 之后各 1 **（这句里「发送给按钮」那格是探针写错的判据，UI 里没有「发送给」三个字——正确三格见 §7.2 开头与 §7.3 第 1 条）** |
| 接受面在日志里没有正对照 | 不是缺陷，是 §3.1 的设计（见 §6.5 裁决） | 需要时单开一档判「要不要留一枚固定事件名」 |
| release 的 warn 噪音 | 载体修好后才看得见量：约 2 行/s（61 行/11 s；六条腿各 18 s 里新增 5–6 行），全是 easytier 的 warn | 不是缺陷；但归档口径要留一句：**新增行数不是命中数** |

---

## 7. M4i-E 续段（会话解锁后重跑六格 + 读码读出的一格真缺陷）

日期：2026-10-20 · 依据 `specs/2026-10-20-m4h-macos-share-intake-design.md` §7 的 U113–U120。
§6.6 那张表里六格「环境阻塞」在这一段全部重跑成读数，另外新增判据 ⑱ 与一次真缺陷的前后对照。
§7.5 是 **M4i-B**：这一档唯一一次合法重编（debug APK）的桌面插件泄漏读数复量，含一条取证方法更正。

### 7.0 前置：屏解判据 + 产物是新的

会话状态用 `CGSessionCopyCurrentDictionary()` 读，不猜：`onConsole=1 locked=nil`（上一段是 `locked=Yes`）。
同场探针 `m4h_sheet.swift` 对 oschat 读出 `role=AXWindow` 的子树、`AXManualAccessibility` 写得进去
——§6.2 那四条症状一起消失，才把界面六格从「环境阻塞」改判为「可跑」。

| 载体 | 大小 / mtime | 来源 |
| --- | --- | --- |
| 修前 `.app` 二进制 | 49,895,168 B / `Oct 20 11:35:32` | §6.0 那枚（判据 ⑱ 之前） |
| 修后 `.app` 二进制 | **49,895,264 B** / `Oct 20 12:20:08` | `bash scripts/m4/desktop_bundle.sh` rc=0，六步全绿（⑤/⑥ 各报「scheme oschat 命中 1 次、文档类型 Alternate 命中 1 次、内嵌 assets 命中 6 次」）；`.app` 48M、dmg 18M、`127.0.0.1:1420` 字面量 1 次（只抄，不是 U107 判据） |

「前后并排」不是同一份字节自比：大小差 96 B、mtime 差 44 分 36 秒，两枚各自可辨。

提交前同轮复量：`node --test test/desktop-residency-checks.test.js` **54/54**（桌面常驻那份，新增一条红测）；
十文件离线判据 **27 条读数、rc=0**（26→27，多的正是 ⑱）；`cargo test -p app --lib` 全绿（收尾复量：**125 passed / 0 failed**）。
（口径更正：这一发 54/54 的载体是**那一个文件**，不是 `test/*.test.js`。归档收尾时另跑了一次全套
`npm test`（= `node --test test/*.test.js`）：**340 pass / 0 fail**，13 个文件各自计数
7/6/16/54/29/5/9/9/9/54/37/48/57，加总即 340。）

### 7.1 缺陷：交付门只交付、不唤窗（读码读出 → TDD → 前后对照）

M4g-T2「关窗即隐藏」之后，桌面常态是**进程在、窗看不见**。`platform.rs` 的 `deliver_intake`
`Payload` 一支只做两发（写挂起槽 + 发 `EV_SHARE`），唤窗只在 `Reveal` 一支——于是关窗态下深链/托盘
交付的弹层落在一扇看不见的窗里：用户点完什么都没发生，而日志里两发动作都在、一个字不红。
交付不等于可见，这一格缺的是第三发。

| 面 | 落点 | 证据 |
| --- | --- | --- |
| 判据 | `desktop_residency_checks.mjs` 新增 ⑱：只切 `Payload` 那一支的臂内文本（marker → 下一个 `=>` → 下一个 `Intake::`），要求臂内有 `reveal_main_window(` | **不能整块 `includes`**——`Reveal` 一支永远调它，整块判据是永久绿的 |
| 红测 | `desktop-residency-checks.test.js` 新增「Payload 一支只交付不唤窗判红」（`cutLine` 剪掉那一行，断言恰好 1 条 fail 匹配 `/reveal_main_window/`）；27 条读数断言同步抬起 | 先观察到三条预期失败（合成 fixture 26≠27、红测 fails.length 0≠1、仓库现状 26≠27），落判据后仍红一次（`platform.rs:332` 那条就是生产 RED），落 Rust 后 54/0 |
| 生产码 | `crates/app/src/platform.rs` 的 `Payload` 一支三发，顺序**写槽 → 发事件 → 唤窗** | 唤窗必须排在后两发**之后**：序列化失败那条早退路不该闪窗，交付没落定就唤窗唤出来是空弹层 |

真机前后对照（同一台、同一批探针、各自独立日志载体）：

| | 修前 pid 59493（`/tmp/m4h-run3.log`） | 修后 pid 1578（`/tmp/m4i-post.log`） |
| --- | --- | --- |
| 关窗后 | 合成窗口 0 / AX 窗口 0 | 合成窗口 0 / AX 窗口 0 |
| `oschat://send?text=<sentinel>` | **仍 0 / 0**（交付落了看不见的窗） | **立刻 1 / 1**（`#11091 1040x721 at 236,103 layer=0`、`AXWindow title=oschat`） |
| 之后的 `oschat://open` | 1 / 1，且 DOM 里**已经**带着那张弹层：`needle 命中节点=1`、`取消按钮=1` | —（不必再补这一发） |
| 日志 | 新增 5 行、`接入面没收下这一发` 0、哨兵 0 | 新增 5 行、`接入面没收下这一发` 0、哨兵 0 |

⇒ 修前那一发证明的是缺陷本身（交付成功但看不见，日志一字不红）；修后同一腿第一次读到「深链自己把窗唤回来」。
提交 `cb1a806`（4 文件 +68/−11）。

### 7.2 U113–U120 · 界面半截的读数（本轮全部可读）

sentinel 每腿一枚、互不重复：`M4IPOST9xk4`（U113）/ 文件 `m4h-u115.txt`（U115）/ `M4ICOLD5xk7`（U114）/
`M4ITRAY6xk8`（U118）。`m4h_sheet.swift` 那对「取消按钮 / 发送给按钮」计数里，**后者是探针的判据写错了**：
弹层的发送出口是设备名按钮（`ShareSheet.vue:48`，标签=对端显示名），UI 里根本没有「发送给」三个字——
改写成 `m4i_sheet.swift` 的三格：`弹层标题命中`（h2=「要发给谁」）、`发送出口(设备名按钮)`、`无在线设备句`。

- **U113 深链文本** — **PASS**：`needle 命中节点=1`、`含 needle 的文本（前 60）：M4IPOST9xk4`、
  `文本节点=7 按钮=5`、`取消按钮=1`、`弹层标题命中=1`。同一发把窗从 0/0 唤回 1/1（§7.1）。
- **U115 打开方式** — **PASS**：`needle 命中节点=1`（文件名 `m4h-u115.txt` 出现在文件行）、
  `弹层文本：要发给谁 | 1 个文件 | 73 B | 圈里没有在线的设备——等它上线，或先取消这次分享。`
  文件名与大小都在，摘要那格走 `shareSummary` 的「N 个文件」。
- **U116 `oschat://open`** — **PASS**：关窗态 0/0 → 该发之后 1/1，且 `弹层标题命中=0 取消按钮=0`
  ——只唤窗不弹层。§6.4 第 3 条那句「不能靠 `CGWindowList` 的 count 判」在这一发上成立：
  区分靠的是 DOM，不是窗数。
- **U117 拒绝面** — **PASS**：三条形状各 `Ignore名=1 哨兵入日志=0 弹层标题命中=0`，界面维持 1/1 不变。
  新增行各 6（比接受腿多的正好那 1 行 warn）。
- **U118 托盘剪贴板** — **PASS，两半都读到**：托盘菜单**右键**才弹（`show_menu_on_left_click(false)`，
  `lib.rs:426`；左键=唤窗，`lib.rs:172-183`），落点从 AX 取：`AXPosition=(910.0,4.5) AXSize=36.0x24.0` → 中心 `(928,16.5)`。
  菜单三项照表：`打开 oschat / 发送剪贴板文本到 oschat / 退出 oschat`。
  (a) 剪贴板有文本 → `AXPress(「发送剪贴板文本到 oschat」)=ok` → 窗 0/0→1/1、`needle 命中节点=1`、
  `含 needle 的文本：M4ITRAY6xk8`，同发日志 `空剪贴板句=0 哨兵=0`；
  (b) 清空剪贴板 → 窗 0/0→1/1、`弹层标题命中=0`、`桌面剪贴板是空的` 命中 **1**。
  取证副作用登记：这两发**改写并清空了本机剪贴板**（`pbcopy` 只写不读，全程没 `pbpaste`）。
- **U119 隐私实测** — **PASS ×4**：载体是**同一条 U113–U118 序列**的两份 stderr 拼起来的
  `/tmp/m4i-all.log`（429 + 388 = **817 行**；分两份只因 U114 那发要冷启动重启进程、`--stderr` 只能开机时给）。
  四个 sentinel 各跑一遍探针，固定事件名两条同传：每次都是
  `① sentinel 命中 0 次（日志 817 行）` + `② 接入面没收下这一发 命中 3 次` + `② 桌面剪贴板是空的 命中 1 次`
  + `M4h PRIVACY PROBE PASS`，rc=0。**§6.6 缺的那个第二正对照本轮补齐了。**
  同轮载体卫生：`ESC 字节数=0`（99,079 B 全篇，判据 ⑰ 的运行时半截）、`ERROR=0`、`panic=0`。
- **U120 不自动发** — **PASS**：`outbox=15 inbox=7` 在本段全部腿之后仍是 `15 / 7`；
  更硬的一格是文件层——主库 `data.sqlite` mtime 停在 `Oct 17 17:40:08`、`-wal` **0 B**
  ⇒ 今天这些腿一条都没往存储里写过行。
- **U114 深链冷启动** — **PASS**：`osascript -e 'quit app "oschat"'` 退干净（`pgrep` 空，走的是退出而不是 `kill -TERM`，
  §6.3 那句「TERM 是探针路径不是用户路径」本轮补上了用户路径），随后
  `open -a "$APP" --stderr /tmp/m4i-part2.log "oschat://send?text=M4ICOLD5xk7"` 生出 pid **6445**；
  `lsof` 那行 `2u /private/tmp/m4i-part2.log`；合成窗 1、`needle 命中节点=1`、`弹层文本：要发给谁 | 圈里没有在线的设备…`、
  哨兵入日志 0。⇒ spec §7 表里「`Opened` 早于 `setup` 的排序不假定」那一格，由进程级 static 槽兜住了：
  两种顺序都能把 payload 交到界面（读数，不是机制证明）。

### 7.3 本档带回的更正与规则

1. **§6.6 的 U116 那行判据要改口径**：原文写「`取消按钮=0 发送给按钮=0`」，其中「发送给按钮」这个计数
   在 UI 里没有对应物（见 §7.2 开头）。正确三格是 `弹层标题命中=0` + `取消按钮=0` + `无在线设备句=0`。
2. **新增离线判据 ⑱**（`Payload` 一支要唤窗）+ 一条红测；M4h spec §5.2 的「七条 ⑩–⑯」原话已不作数，
   现为 ⑩–⑱、读数 25→26→27。
3. **桌面常驻档的交付契约是三发不是两发**：写槽 → 发事件 → 唤窗，顺序不能倒（后两发之前唤窗会闪空弹层，
   完全省掉唤窗则是「点了没反应」）。这条已写进 `platform.rs` 的文档注释与判据头。
4. **Android 字节面不受本次修复影响**：`deliver_intake` 整块在 `#[cfg(not(target_os = "android"))]` 里，
   所以 §7.5 那批 M4i-B 泄漏读数（APK 早于 `cb1a806`）仍然有效，不必为重编 APK 破一次「本档只重编一次」的规矩。

### 7.4 未证边界（M4i，登记不在本档修）

| 项 | 读数 | 下一档怎么跑 |
| --- | --- | --- |
| M4i-C 装机 + 手机面回归 U121–U126 | **环境阻塞（≠ PASS ≠ FAIL）**：`adb install -r -t -g app-universal-debug.apk` 报 `INSTALL_FAILED_ABORTED: User rejected permissions`，同场 `dumpsys window policy` `showing=true`、`dumpsys trust` `deviceLocked=1`——即 §6 之外的老坑「锁屏 install 假报权限红」。机上仍是 `versionName=0.2.0 lastUpdateTime=2026-10-19 17:20:55` | 人工解锁手机（华为这台要输入 PIN，探针代不了）→ 重跑同一条 `adb install -r -t -g` → `lastUpdateTime` 变今天 → U121–U126 |
| 双设备下的弹层出口 | 本机圈内**没有在线对端**，所以每条接受腿读到的都是 `发送出口=0` + 「圈里没有在线的设备」那句；设备名按钮那一格从未在桌面上点过 | 第二台设备入圈且在线 → U113 那一发之后读 `发送出口≥1` 并点它，验「不自动发」在桌面也成立（同 §6.3 的 outbox 计数法） |
| U105 半截：下次登录真自启 | 仍未证（要注销登录） | 打开自启 → 注销/重启 → 桌面出 `oschat` 且 `lsof` 两口在它名下；验完关掉 |
| U103/U104 圈子面与 LAN 面通知 | 仍缺第二台设备 | 同 §5，屏解状态下跑，通知授权那一下要手点「允许」 |

### 7.5 M4i-B 泄漏读数复量 + 一条取证方法更正

M4i-B 那发重编的是 **debug APK**（`app-universal-debug.apk` **1,290,460,772 B** / `Oct 20 12:07:16`，
sha256 `c4719f160e7c70fb9be67dd8cd08171d33d61c5119637978bbaf304150645578`）。包内
`lib/arm64-v8a/libapp.so` **652,389,344 B**、sha256 `10243180a74790c62d021c6830d0331b7f42c3f6ce92b1b78b51190c4de0ba70`
——与 `target/aarch64-linux-android/debug/libapp.so`（mtime `12:07:08`）**逐字同**，所以「读的是产物里那份」成立。

**更正（本档自己踩的坑）**：中文常量不能用 `strings -a | grep -cF` 数。`strings` 默认只提可打印 ASCII，
中文字的 UTF-8 字节根本不会被吐出来 ⇒ 桌面与 Android **两边都恒 0**，那一版「桌面固定事件名 0/0」是
**不可证伪的绿**，不是读数。改成字节级计数（直接读文件数 UTF-8 原文出现次数）之后，对偶才有形状：

| 桌面独有字面量（M4g/M4h 才该有的） | 桌面 `.app` 二进制 | Android `libapp.so` |
| --- | --- | --- |
| `接入面没收下这一发`（`INTAKE_IGNORED`） | 1 | **0** |
| `桌面剪贴板是空的`（`CLIPBOARD_EMPTY`） | 1 | **0** |
| `发送剪贴板文本到 oschat`（托盘项文案） | 1 | **0** |
| `oschat-tray`（ASCII，`strings` 也能数） | 4 | **0** |
| `oschat-tray-clipboard` | 1 | **0** |
| `reveal_main_window`（符号名，本就不指望命中） | 0 | 0 |

同一把尺子的反向对照：`com.oschat.app` 两边各 2（同源 identifier，两边都该有）、`开机自启` Android 1（两端共用的文案表，
`platform.rs` 里那份）、`autostart` 桌面 51 / Android 19。⇒ 桌面接入面**没有**跟着 `cfg` 漏进 Android 产物。

manifest 侧（载体 `intermediates/merged_manifest/universalDebug/…/AndroidManifest.xml`，mtime `Oct 19 13:40:10`、
sha 前 16 `eecbc8cd11c689b3`；Gradle 今天没重跑合并，这枚 manifest 就是上一档那份未变的）：
`android:scheme="oschat"` **0**、`android.intent.action.VIEW` **0**、`scheme` 属性总数 **0**、
`RECEIVE_BOOT_COMPLETED` **0**（`platform.rs:3` 那条「路线 B 不带它」的口径在产物里成立）；
权限名五条照旧：`FOREGROUND_SERVICE`、`FOREGROUND_SERVICE_REMOTE_MESSAGING`、`INTERNET`、`POST_NOTIFICATIONS`、
`com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`。

**为什么这发 APK 早于 `cb1a806` 仍然算数**：那条修复整块在 `#[cfg(not(target_os = "android"))]` 的
`deliver_intake` 里，Android 字节面一行没变——上面那五个「Android=0」的计数就是这件事的读数，
不必为本档破一次「只重编一次桌面产物」的规矩去重编 APK。

### 7.6 装机载体换成 13:06 那发（带 M4j）+ §7.5 的两处口径更正

M4j 两发（`0f50169` 建目录预检、`9728193` 匹配码形态判据）动的是 `osshare::onboard`，这条编译面
**两端共用**，所以 M4i-C 装机改用其后重编的那发产物：

- `app-universal-debug.apk` **1,290,473,292 B** / mtime `Oct 20 13:06:37` /
  sha256 `a4dad3b3d90707d5e52b6556afcaf339699146dec59d07e86a6de5b609fdbc70`；
- 包内 `lib/arm64-v8a/libapp.so` **652,401,864 B** / sha256 `7b7a78809578dbaa184560dc949ede6a51679c404371bc4ff1b663ef6b2ece8f`，
  与 `target/aarch64-linux-android/debug/libapp.so`（mtime `13:06:28`）**逐字同** ⇒ 读的还是产物里那份；
- `bash scripts/m3/android_apk.sh` 五步全绿（同一发日志尾：`M3 APK GATE PASS`）。

§7.5 那批发 12:07 的读数就此只作为「Android 字节面没被桌面改动带跑」的历史对照，**不是要装上去的那件**。

新载体上重跑同一把尺子（UTF-8 字节计数，非 `strings`）：

| 字面量 | 桌面 `.app`（12:20 那发） | Android `libapp.so`（13:06 这发） |
| --- | --- | --- |
| `接入面没收下这一发` / `桌面剪贴板是空的` / `发送剪贴板文本到 oschat` | 1 / 1 / 1 | **0 / 0 / 0** |
| `oschat-tray` / `oschat-tray-clipboard` | 4 / 1 | **0 / 0** |
| `匹配码要正好 6 位数字，请核对后重试`（M4j-T2） | 0 | **2** |
| `设备名不能是空的或只有空格与不可见字符，请换一个名字再试`（M4k，`e14c48a` 在 13:06 之后） | 0 | **0** |

最后两行是这发载体的**新鲜度判据**：M4j 那句在里面、M4k 那句不在 ⇒ 「13:06 = 带 M4j、不带 M4k」
不是叙述，是数出来的。装机那一轮因此验得到 U8-③ 的新文案，验不到 M4k 那句（它要下一次重编才上机）。

两处口径更正（§7.5 自己写的）：

1. **`开机自启` Android=1 与「两端共用的文案表」无关**。那一枚来自 `desktop.rs:115` 的
   `AUTOSTART_DESKTOP_ONLY`，只在 `platform.rs:191` 的 `#[cfg(target_os = "android")]` 分支里用；
   桌面侧的自启文案是 `desktop.rs:102` 那一族（说「自启」不说「开机自启」）。四个计数把这件事钉死：
   `自启` 桌面 4 / Android 1，`开机自启` 桌面 **0** / Android 1，`这台设备不提供开机自启` 桌面 **0** / Android 1，
   `没有落账` 桌面 1 / Android **0**——Android 那一枚 `自启` 就是那句 Android-only 文案本身，不多不少。
   旧括注把这条说成了共用，读数和结论都对，解释错了。
2. **字节计数只看得见 Rust 侧字面量，看不见 UI 文案**：dist 资源在产物里不是原文。实测
   `__oschatShare` 在 `crates/app/ui/dist/assets/index-B_hxUXrp.js` 里 1 次、在桌面二进制里 **0 次**，
   而 asset 键 `/index.html` 在同一二进制里 6 次——键名可读、内容不可读。所以这张表**不能**用来判
   「某句界面话在不在包里」；界面文案的上机证据只能来自真机读数（U 序列），不是来自这里。
   本节上面那两行用的是 Rust 常量（`onboard.rs` 的 `BAD_CODE_COPY` 与 `friendly_error` 那一行），恰好可读。

装机状态（13:18 复量）：`dumpsys trust` 仍 `deviceLocked=1`、`dumpsys window policy` 仍
`screenState=SCREEN_STATE_ON` ⇒ §7.4 第一行的环境阻塞照旧，等人工解锁后
`adb install -r -t -g` 这发 13:06 的产物。
