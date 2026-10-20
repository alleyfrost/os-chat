# M4g — 桌面发布与常驻面 · 验收记录

日期：2026-10-20 · 分支 `main` · 依据 `specs/2026-10-19-m4g-desktop-residency-design.md`

这一档收的是 **M4g-T6**：`scripts/m4/desktop_bundle.sh` 构建门 + 首次打包产物 + 肉眼门 U100–U107 的实跑读数。
判据层（`desktop.rs` 四条纯判据 + 文案表 + tray id 表）、接线（关窗即隐藏 / Reopen / 单实例 / 托盘 / 两平面通知发射 /
自启两条命令）与 bundle 配置在 T1–T5 已提交，由本档的 ①② 两步复量，不在这里重述。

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
