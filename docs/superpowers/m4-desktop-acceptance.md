# M4g–M4x — 桌面发布、常驻与分享接入面 · 验收记录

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
【§33 更正这条命令文本：`--env` 与 `--stderr` 都在 `open` 的 usage 里现读到（不需要 `launchctl setenv` 那种机器级动作），
但 filter 值该写 `DEV_DEFAULT_FILTER` 整串（`warn,osnet=debug,osshare=debug,app=debug`）而不是裸 `debug`——
要多读的那行是 `osshare` 的 debug，整串就拿得到；而**不管 filter 怎么写，抓取文件都自带上游那行 WARN**，
判据与出处见 §33.2、配方三条见 §33.3。】

拓扑：一台 macOS arm64（本机）+ 一台 HarmonyOS 手机。**U103/U104 那两格要第二台设备**，
M4g–M4x 各轮都记的是「本轮不可跑」；**双设备夹具在 §21.6 才第一次成立**，圈子面那一格落在 **§22.1**（PASS），
LAN 面那一格先记环境阻塞（§22.3、§24.4）、**2026-10-22 热点广播域成立后落在 §25.2 结掉（PASS）**。登记里不动机制就能改的那几处收在 **§23**（源码面，下一次合法重编才到产物）。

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

**载体新鲜度这条判据的口径（M4z 起，§18）**：三枚载体（debug APK / release APK / 桌面 `.app`）的
「包里是不是这批字节」由 `scripts/common/carrier_fingerprint.sh` 单源判定——`LC_ALL=C grep -aFc` 在
产物字节上数两条用户可见文案常量，锚点那条证明取面是通的、本批那条给出下界。
**它是下界，不是每批必进的地板**：只有动到用户可见文案的那一批才会换 `FP_BATCH`；连着几批不改文案，
门守的是「不早于上一次文案改动」。这一格按 §15.4 U144 的裁决二是**认下来的**（另一条路是回符号面，
而符号面在 release 上恒红），读数与四条出口在 §18。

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

- [x] **U103 通知（圈子面）** — **PASS（2026-10-21，双设备夹具第一次成立后实跑；判定与读数在 §22.1）**
  本条原记的「未跑（阻塞：要第二台设备）」是 §4 那一轮的现状，不是最终态。
- [x] **U104 通知（LAN 面）** — **PASS（2026-10-22，热点广播域实跑；判定与五条读数在 §25.2）**。
  本条先后记过「要第二台设备」（§4 那轮）与「环境阻塞」（§22.3、§24.4），两段在各自当轮都成立；
  真正的拦路是**现网同 /16 但客户隔离**（单播 ICMP 全丢 ⇒ 广播过不去）。
  原先那句「LAN 面同机造不出广播域」**说反了因果**——同机替代是被**固定端口绑定 + 单实例插件**挡住的，与广播域无关（§22.3 第 4 条）。
  域是「手机开热点、Mac 连进去」之后才有的，那一发的拓扑读数在 §25.0。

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
  `NetworkIdentity`。**这一条当初给的理由是错的**——原文写「内有 circle secret 明文」。
  M4t 实测（读数见 §12）：上游把 secret 本身打成掩码——docs 里 `network_secret` 的取值只出现过
  `None` 一档，共 12 次（9 行、5 个档）；打原值的写法在 docs 里一处都没有，全仓唯一一处是
  `crates/app/src/lib.rs:31` 那条**注释里对形态的描述**，不是读数。真正跟着走的是
  `network_secret_digest: Some([…])`——32 字节摘要。所以明文从未进过仓，
  但结论仍不改（不抄原文），只是拦的东西要说准：进仓的是**摘要取值**，
  那是凭证的派生值，抄进去就永久留着，且抄的那一刻没有任何东西报错。
- 摘要与活凭证的取值都不落档：`network_secret_digest` 的方括号写成**不含数字**的占位串
  `Some([摘要已脱敏])`（判据吃「方括号里有数字」，所以「只留首字节」那种半截抄法一样判红）；
  匹配码整值换成 `<匹配码已脱敏>`。虚 IP、`network_name`、主机名按 M5 同口径允许出现。
  这一条现在有门：`crates/osnet/tests/archive_hygiene.rs`，随 `cargo test --workspace` 跑。
- 已归档的摘要**不需要轮换圈子凭证**：`gen_secret()` 是 20 位 CSPRNG alphanumeric（≈119 bit），
  SHA-256 摘要不能离线反推原值；轮换的代价是两台设备重新入圈，收益是零。理由与读数在 §12。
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
| ~~U103 圈子面通知~~ | — | **已由 §22.1 结掉（PASS，2026-10-21）**。本行原写「**首次 `show()` 会先弹系统授权框**…那一下要点「允许」」——**这句是错的**：这套 feature 组合下这条路径从不请求授权，插件在桌面直接硬返 `Granted`，等不到那一下（机制五条与出处在 §22.2） |
| U104 LAN 面通知 | **已达成（2026-10-22）**：前置「真·同广播域的两台机器」由手机开热点、Mac 连进去补齐 ⇒ **§25.2 判 PASS**。现网那两发挡死的读数留着当历史（客户隔离见 §22.3；「USB 那根线不产第二广播域」见 §24.4），共享域落在热点的 **AP 接口**那一侧而不是 `wlan0`（§25.0） | 通知正文带文件名（预期形状：标题=对端显示名、正文=「发来了文件 <文件名>」，来自 [desktop.rs:75-92](../../crates/app/src/desktop.rs) 那张文案表）；这一格专钉 M4e 那类「只接了一个平面」。**两平面现在各有真读数**：圈子面 §22.1、LAN 面 §25.2 |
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
| M4i-C 装机 + 手机面回归 U121–U126 | **环境阻塞（≠ PASS ≠ FAIL）**：`adb install -r -t -g app-universal-debug.apk` 报 `INSTALL_FAILED_ABORTED: User rejected permissions`，同场 `dumpsys window policy` `showing=true`、`dumpsys trust` `deviceLocked=1`——即 §6 之外的老坑「锁屏 install 假报权限红」。机上仍是 `versionName=0.2.0 lastUpdateTime=2026-10-19 17:20:55` | 人工解锁手机（华为这台要输入 PIN，探针代不了）→ 重跑同一条 `adb install -r -t -g` → `lastUpdateTime` 变今天 → 跑 §8.1 那六格；清单正文原先**不存在**，是本次（§8）补写的 |
| 双设备下的弹层出口 | 本机圈内**没有在线对端**，所以每条接受腿读到的都是 `发送出口=0` + 「圈里没有在线的设备」那句；设备名按钮那一格从未在桌面上点过 | 第二台设备入圈且在线 → U113 那一发之后读 `发送出口≥1` 并点它，验「不自动发」在桌面也成立（同 §6.3 的 outbox 计数法） |
| U105 半截：下次登录真自启 | 仍未证（要注销登录） | 打开自启 → 注销/重启 → 桌面出 `oschat` 且 `lsof` 两口在它名下；验完关掉 |
| U103/U104 圈子面与 LAN 面通知 | **两格都已结掉**：U103 = §22.1（PASS）、U104 = §25.2（PASS）。本行原记的「仍缺第二台设备」是 §7.4 那一轮的现状；**且这行原先写的「通知授权那一下要手点『允许』」是错的**，桌面那条路径从不请求授权（§22.4 第 ①、已就地更正过一次）。**这句到 2026-10-22 也不成立了**：`c747303` 起桌面启动时自己请求授权（§26.3）；原句一字不动留着，它记的是当时 | 无需再跑；要复跑就按 §25.2 那五步，接受腿**禁用 `m4i_click`**（它会把应用拉到前景 ⇒ §25.3）。**但本轮复跑不了**：桌面横幅的载体换了 UN 后端，「到人眼前」这一格现在卡在系统授权（§26.3）+ 屏锁（§26.0 第 5 行），复跑前先解 §26.5 那两件 |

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

## 8. 手机面回归清单 U121–U126 与重建的 C1 门 U127–U131（解锁后跑）

这两条清单都是**补写的**，不是回填：

- **U121–U126 从未成文**。§7.4 那一格按编号引用了它，但本仓没有这六格的正文——改前在五条 live 验收档上
  数 `U12[2-5]` 全是 **0**（`m4-desktop-acceptance` / `m5-acceptance` / `m2-app-acceptance` /
  `m2-ui-checklist` / `m2-share-acceptance`），而 U121 与 U126 只同现于 §7.4 那**一**行里。
  也就是说装机那一轮即使解锁了也没有可跑的东西。本节把六格补齐。
- **U127–U131 是 U86–U90 的重建**。m4d spec §8 那句「C1 唯一验收门」指向 `m3-acceptance.md` §14，
  那份台账连同 14 份真机归档已连 git 历史一起清除（`git log --all -- docs/superpowers/m3-acceptance.md` 现在 **0 条**）；
  spec 原句自己写着「判定栏全空」「尚未执行」，live 文档与 `capture/` 里也没有任何 kick 读数
  （`grep -c '踢\|kick'` 在 `m4-desktop-acceptance` / `m5-acceptance` / `m2-app-acceptance` / `m2-share-acceptance`
  四档上是 `0 / 0 / 1 / 0`，那 1 命中是「进入会话靠前端 watch 逐条踢」这句无关的话；`capture/` 里 grep `踢\|kick` 命中 **0 个文件**）
  ⇒ **「这台被踢的机器能不能自己发现并退圈」至今没有真机验过**。
  编号续在 U126 之后，不复用 U86–U90：旧号那批读数已无处可查，复用会让下一次读到一份不存在的台账。

### 8.0 前置（三件，缺一格都不可读）

1. 人工解锁 → `adb install -r -t -g crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`
   → `adb shell dumpsys package com.oschat.app` 的 `lastUpdateTime` 变今天。装机那发的身份见 §7.6
   （sha256 前 8 `a4dad3b3`，带 M4j、不带 M4k）。
2. 桌面端跑 **debug** 构建：U129/U130 要读的两行都是 `info!`（`crates/app/src/supervisor.rs:204`
   跳过装配、`:562` 自愿那支），release 的默认 filter 是 `warn`，取不到 ⇒ 这两格对 release
   **结构性跑不了**，不是 FAIL。`:558` 那条 warn 两端都读得到。
3. 外网前置：家里 Wi-Fi 手机无外网（ICMP 全丢）⇒ 开热点再跑 U127–U131。
   `deadline-exceeded` 与 `no-overlay-route` 是两回事，别把前者记成路由缺陷。

取证面三条口径（命令都取自仓里已在用的地方，不是新造的）：

- **logcat**：`adb logcat -v time -s oschat:V oschat-platform:V oschat-service:V oschat-share:V`
  （tag 表在 [crates/app/src/logcat.rs:10-17](../../crates/app/src/logcat.rs#L10)）。
  **归档里永远不许加 `oschat-upstream:V`**——上游 WARN 会 Debug-print `NetworkIdentity`，
  里面带 network_name / network_secret / 对端 URL，那是要进 git 的东西碰不得的一条。
- **界面半截走 CDP**：照 [scripts/m3/narrow_viewport.sh:60-75](../../scripts/m3/narrow_viewport.sh#L60)
  那一套——`pidof com.oschat.app` → `webview_devtools_remote_<pid>` →
  `adb forward tcp:9222 localabstract:<sock>`，跑完摘 forward。socket 只在 **debug** 包里存在
  （release 实测 0 个）。页内 `Runtime.evaluate` 的表达式必须 **es2018**：WebView 是 Chrome/78，
  可选链这类写复杂了会拿到一个假红。挂载点是 `#root`（`crates/app/ui/index.html:9` + `main.js:25`），
  **不是** `#app`。
- **私有目录读数**：`adb shell run-as com.oschat.app …` 是这仓用过的取证手段
  （[m5-acceptance.md:201](m5-acceptance.md) 用它 cat 过 `lan.json`，M3 spec U54 用它 sha256 取回过收件文件），
  debug 包可用；MediaStore 那一侧用 `adb shell content query --uri content://media/external/downloads`。

### 8.1 U121–U126 · 手机面六格

- [x] **U121 前端挂载取证（es2018 那份真的上屏了）** — **PASS**
  读数：rootChildren=1, typeof `window.__oschatShare`='function'。
  载体 sha256=`874fb237`，lastUpdateTime=2026-10-20 15:52:05。
  **2026-10-21 在新载体上复量：同样两项**（rootChildren=1、钩子 'function'），载体 sha256=`1e238ef4`、
  lastUpdateTime=2026-10-21 14:37:28；这一发是在 `Page.reload` 之后读的，不是冷启第一帧。
  操作：CDP `Runtime.evaluate`，表达式 `document.getElementById('root').children.length`
  与 `typeof window.__oschatShare`。
  期望：前者 > 0；后者 === `'function'`（[main.js:31](../../crates/app/ui/src/main.js#L31) 挂的那枚钩子在场
  ⇒ 挂载的是带分享入向的这份 bundle，而不是解析失败后的空壳）。
  判定：两项都对才 PASS。`children.length === 0` 且 console 有 `SyntaxError` ⇒ 下限回潮，头格即红、整轮停。

- [x] **U122 入圈与在线态** — **PASS（2026-10-20，载体 `874fb237`）→ 2026-10-21 新载体上曾改判「待跑（夹具不成立）」→ 2026-10-21 同日同圈夹具跑通，PASS（载体 `1e238ef4`）**
  读数：`document.body.innerText` 不含「还没有连上圈子」与「还没连上圈子」；
  径向环可见「probe-mac」「mac-host」节点；顶栏「圈子在线」在场。
  操作：装机后直接打开 app，停在默认视图；CDP 读 `document.body.innerText`。
  期望：**不含**「还没有连上圈子」，也不含「还没连上圈子」（前者是 `NET_NOT_READY` 顶栏灰字，
  后者是 `composerHint` 的 state.js:322 那一支）；径向环上能看到另一台设备节点。
  判定：两条文案都零命中且节点在场 = PASS。只有顶栏绿字、环上 0 节点 ⇒ 是 roster 空，不是入网失败，
  分开记（roster 真轮询是 60s 一发，别在 10s 内判红）。
  2026-10-21 新载体读数：两条文案仍**零命中**、顶栏「圈子在线」在场，但顶栏那枚计数是
  `在线 0/0`，径向环上唯一一枚节点 class=`dev-node lan offline friend`（Mac 作为局域网好友、离线），
  **没有** `circle` 源节点 ⇒ 按本格判据这一格**不可读**（roster 空那一支，判定句自己要求分开记）。
  分开记的那一条已查到底：**不是代码缺陷，是夹具态**——手机与这台 Mac 现在**不在同一个圈子**
  （服务端两张圈子，详见 §19.2）。环上那个 `lan offline friend` 恰恰说明 LAN 平面是活的、
  只是 overlay 平面没有同圈对端可列。要跑这格得先把两端收进同一圈。
  **2026-10-21 同圈夹具跑通（读数如下，载体 `1e238ef4`、手机 pid 9839）**：夹具是 §20 那一发新圈
  （圈主=手机、桌面输码入圈）。CDP 读 `document.body.innerText` 后本地计数：
  「还没有连上圈子」0 命中、「还没连上圈子」0 命中、「圈子在线」1 命中；
  `.dev-node` 计数=2，逐一读 class 与文本是
  `dev-node circle active|mac-host 26ms` 与 `dev-node lan offline friend|Mac`
  ⇒ **`circle` 源节点这回到了**（上一发正是缺这一枚才判不可读），抽屉标题另读 `mac-host · 26ms`。
  桌面侧同一发顶栏是 `在线 1/1`（AX 面读数，见 §20.3）。两条禁用文案零命中 + 环上同圈节点在场 = 这格 PASS。

- [x] **U123 文本收发（双向）** — **PASS（2026-10-21，同圈夹具两腿各一发）**（旧「环境阻塞」两段保留当过程，见下）
  根因：手机当前 Wi-Fi（10.9.36.x/16 子网）封杀所有出站 TCP（easytier:11010 与 HTTPS:443 均 timeout，
  仅 ICMP 可通）。logcat 证据：每 3s `connect timeout after ~2s` 以及 `roster poll failed`。
  解法：换到允许 TCP 的网络（移动数据 / 桌面热点）后转待跑。
  2026-10-21 复量：两端各自对 hub 有一条 ESTABLISHED 的 `:443`（手机 `ss -tn`、Mac `lsof -nP -iTCP`），
  手机上另有一条卡在 `SYN-SENT` 的 `:11010`——**TCP 出口这条阻塞已经不成立**。
  现在的阻塞是 §8.1 U122 那条：两端不同圈子，没有对端可发。
  操作：手机发一条带哨兵的文本到桌面，桌面回一条。
  期望：两端各自看到两条气泡，发送侧状态 chip 推进到已送达（M4-2 给文本也画三态）；
  手机输入框 placeholder 是「输入后点发送」（触屏上既没有 ⌘/Ctrl 也拖不进窗口）。
  **这一句的口径在本轮被读数更正**：`placeholder` 单源是 [Composer.vue:106](../../crates/app/ui/src/Composer.vue#L106)
  的 `发给 ${targetLabel}`，「输入后点发送」是 [state.js:338-341](../../crates/app/ui/src/state.js#L338) 的
  `composerHint` 那一支、渲染成输入区下方的一行字，不是 placeholder。本轮 CDP 读
  `document.querySelector("textarea").placeholder` = `发给 mac-host`，同时 `body.innerText` 里
  「输入后点发送」1 命中 ⇒ 判据改成**两条各读各位**：placeholder 给「发给 <对端>」，hint 行给触屏口径。
  判定：两条都在场 + `logcat` 那四个 tag 里没有「失败：」开头的行 = PASS。
  可选加读（不作判据）：`run-as` 数 `data.sqlite` 的 inbox/outbox 行数各 +1。
  **2026-10-21 同圈夹具跑通**（夹具见 §20，手机圈主、桌面输码入圈；手机载体 `1e238ef4`、
  桌面 debug `.app` pid 43113）：手机→桌面发 `m4i-u123-p2d`、桌面→手机回 `m4i-u123-d2p`，
  两端 `innerText`/AX 各自读到两条哨兵都在场；发送侧 chip 推进到**已送达**（手机侧读到自己那发带「已送达」、
  桌面侧 AX 里 `m4i-u123-d2p` 后面挂 `已送达`）——**收件侧不挂 chip** 是设计如此，两枚都按发送侧读。
  判据另一半：整份 `/tmp/m4i_c_logcat.txt`（本轮全程后台 `adb logcat -v time`）里「失败」计数 = **0**。
  ⇒ 两条都在场 + 四个 tag 无「失败：」行 = PASS。可选加读这一轮没跑（不进判据）。

- [x] **U124 文件收发（`content://` 与多选）** — **PASS（2026-10-21，同圈夹具两腿都跑通）**（旧「环境阻塞」保留当过程）
  操作：附件入口进系统选择器，**一次选两个**，发送；桌面端收到后在手机上反向发一个。
  期望：两个条目各自推进且不互相覆盖（M4f-A 是 `pickPaths` + `attach` 串行循环）；
  手机侧发送前经 `content://` 暂存，桌面侧两个文件都落收件箱；收件条目「另存」按档位给
  系统「下载」或应用目录（文案「已存到 oschat 的应用目录」是 `platform.rs:26` 那一档）。
  判定：`run-as com.oschat.app ls files/send` 有暂存且发送后可按同一文件比对回收
  （M4e-F 的 canonicalize 判据）＋ 桌面两条都在 = PASS；只成一条 = FAIL（不是「多选没做」，
  要按两个条目分别读数）。
  **这一句的路径在本轮被读数更正**：Android 的数据目录是应用私有目录**根**
  （`/data/data/com.oschat.app`，[lib.rs:66-90](../../crates/app/src/lib.rs#L66) 的 cfg 切分把 AppState
  建在 setup 里），暂存槽 = `data_dir.join("send")`（[platform.rs:394](../../crates/app/src/platform.rs#L394)）
  ⇒ 能取到的写法是 `run-as com.oschat.app ls send`，`files/send` 那一条在这台机上不存在（本轮实测：
  `ls files/send` 报 No such file or directory，`ls send` 有内容）。§8.0 的前置口径同一处以本行为准。
  **2026-10-21 同圈夹具两腿跑通**（手机→桌面两个、桌面→手机一个）：
  手机一次选两个（`m4i-u124-a.txt`、`m4i-u124-b.txt`，各 11 B）发送 ⇒
  手机侧两条独立条目各挂**已送达**、互不覆盖；桌面侧 AX 读到两条都在场
  （`m4i-u124-a.txt 11 B 另存到…` 与 `m4i-u124-b.txt 11 B 另存到…`，同一时间戳 16:13）；
  `run-as com.oschat.app ls send` 里两枚暂存**都在**（同目录还留着 10-19 那批 `m4e-u93*`、
  `m4f-u97*` 与 419430400 B 的 `m4f-u96.bin`，即修剪按有界策略没清干净，属另一件事、不进本格判据）；
  logcat 两条 `stageForSend` 派发时刻 16:13:15.516 / 16:13:15.721（串行循环的两个条目，间隔 ~205ms）。
  反向腿：桌面附件入口选一个 `m4i-u124-c.txt`（20 B）发出 ⇒ 桌面出站条目**已送达**、
  手机收件侧读到 `m4i-u124-c.txt 20 B` 且按钮文案是「存到手机」；点它拿到
  **「已存到系统「下载」」**= [platform.rs:25](../../crates/app/src/platform.rs#L25) `SAVE_MEDIA_DOWNLOADS`
  那一档（不是 `:26` 的应用目录档），logcat `ctaifs` 那行 `openFile` 是系统侧写入的旁证。
  全程 `/tmp/m4i_c_logcat.txt` 「失败」计数 = 0。⇒ 两腿 + 档位读数都对上，这格 PASS。
  取证口径（本轮踩出来的两条）：**桌面 NSOpenPanel 的 `Cmd+Shift+G` 输全路径这条路在这台机上不可靠**
  （第一次按下去 sheet 不出现、面板反而停在 /Applications），可用的是
  「CGEvent 点侧栏 `Downloads` 行 → 点文件行（预览面板对上 20 bytes 再动手）→ AXPress `Open`」；
  面板是**同一 AXWindow 的子树**（不是独立窗口），所以 `m4g_ui fields` 能直接读到
  `Cancel`/`Open` 两枚按钮，但**选中文件后树的索引会整体前移**（预览那一段插进来），
  press 前必须重新 `fields` 取号，别用上一次的编号。

- [x] **U125 系统分享面板弹层** — **PASS（2026-10-21，两腿各一发，载体 `1e238ef4`）**
  本轮读数（冷启动腿，先 `am force-stop` 再发 intent，8s 后 CDP 读 DOM）：
  `scrim--share`=1、`panel.share-sheet`=1、哨兵文案 `u125-cold-probe` 在 `body.innerText` 里、
  按钮文本 `["取消"]`、「要发给谁」在场、「圈里没有在线的设备」在场（那一发圈里 0 对端，
  正是 `ShareSheet.vue:46` 那句空目标文案，不是缺陷）。
  本轮读数（热腿，app 已在最前台时再发一发）：`am start` 回
  `Warning: Activity not started, intent has been delivered to currently running top-most instance`，
  DOM 仍 scrim=1 / panel=1、`u125-warm-probe` 在场，且**冷腿那枚哨兵已不在 DOM 里**
  ⇒ 第二发是**换掉**承接内容而不是叠一层。logcat 两条 `oschat-share: share intake files=0 bytes=0`
  （纯文本载荷，没有文件），pid 9839。
  取证口径（本轮踩出来的，下次别再照旧写法跑）：**这台华为上隐式 SEND 会被系统解析到别的 App**
  （旧那条 `am start -f 0x10000000 -a android.intent.action.SEND …` 实测把
  `com.tencent.mm/…SimpleLoginUI` 顶到了前台、oschat 侧 scrim=0）⇒ 这一格必须**指名组件**：
  `am start -n com.oschat.app/.MainActivity -a android.intent.action.SEND -t 'text/plain' -e android.intent.extra.TEXT '<哨兵>'`。
  旧登记（保留当过程）：上一轮 `am start -f 0x10000000 -a android.intent.action.SEND -t 'text/plain' -e android.intent.extra.TEXT 'share-sheet-test'`
  指令发出（退出码 0，`am start` 在 5s 内返回），但 CDP 读 DOM 时 adb 进入 offline
  （`cmd wifi set-wifi-enabled disabled` 触发 Huawei 安全弹窗 → `adb kill-server` 后设备需重新授权）。
  间接证据：U121 已证 `window.__oschatShare`='function'（EV_SHARE 订阅钩子在场）；
  M3c-T16 装机轮验证过 content:// 路径（logcat `share intake ok count=1`）。
  操作：从系统 App（相册/文件）选一个文件 → 分享 → 选 oschat。
  期望：app 内弹出分享承接层——DOM 有 `.scrim--share` 与 `.panel.share-sheet`
  （[ShareSheet.vue:28-29](../../crates/app/ui/src/ShareSheet.vue#L28)），里面列出文件名与 size，
  按钮文字是「取消」；发送框 placeholder 跟随当前会话（「发给 全部设备」/「发给 <会话名>」，
  见 `m2-ui-checklist.md` 那张文案表的对应行）。
  判定：弹层出现且文件名对得上 = PASS。**冷启动那一发也算**：钩子还没注上时留在挂起槽，
  由 `store.start()` 取一次（main.js:27-34 的分工），所以「先进 app 再分享」和「分享才拉起 app」两条都要跑。

- [x] **U126 桌面专属入口在手机上不出现** — **PASS**（2026-10-21 在新载体 `1e238ef4` 上复量，读数见下）
  读数：`document.body.innerText` 里「开机自启」计数=0。
  对照组：Chrome 加载含「开机自启 已关闭」的合成 HTML 同表达式计数=1（选择器有效）。
  操作：CDP 读设置浮层的 DOM（打开态），表达式取 `document.body.innerText` 里「开机自启」这一枚计数。
  期望：**0**。`offersAutostart` 的白名单是 macos/windows/linux，android 不在里面
  （[state.js:330-331](../../crates/app/ui/src/state.js#L330)），Scene.vue 那一行 `.kv` 挂的是
  `v-if="canAutostart"`（[Scene.vue:447](../../crates/app/ui/src/Scene.vue#L447)）。
  **对照组必跑**：桌面端同一发 CDP 读数里这一行**在场**（含「已开启/已关闭」与那颗按钮）——
  没有对照组，「手机 0 命中」可能只是选择器写错了，那是假绿。
  判定：手机 0 且桌面 ≥1 = PASS；手机 ≥1 = FAIL，说明白名单被取反写成了 `!= android`。
  2026-10-21 新载体复量（`1e238ef4`）：点 `button.gear` 后 `.overlay.panel`=1，
  浮层里读到的行是 `显示名 华为手机 / 主机名 dev-1 / 虚 IP 10.77.0.2 / 匹配码…刷新匹配码 / 版本 0.2.0`，
  **「开机自启」计数=0**（匹配码那一位按本档口径不落档）。
  对照组这一轮的取法换了，且要认：桌面是 WKWebView、**没有 CDP socket**，所以「桌面端同一发 CDP 读数」
  这句在原判据里是取不到的——能取的是 §2 那一发 U105 的 **AX 面读数**
  （`开机自启` / `已关闭` / 按钮 `开启`，line 129），同一枚文案单源、同一个 `canAutostart` 守卫。
  再加本轮现跑的一道纯函数门：`node --test crates/app/ui/test/state.test.js crates/app/ui/test/autostart-row.test.js`
  ⇒ 50 tests / 0 fail，其中 `offersAutostart：桌面三平台给这行开关，android 与还没拿到平台时不给`
  与 `autostart-row.test.js`（那一行挂在 `v-if="canAutostart"` 上、只此一个守卫）两条直接把「白名单被写反」钉死。
  ⇒ 手机 0 + 桌面那行在场（AX 面）+ 判据不反（门）= 这格按判据成立；
  **桌面当前载体上的 DOM 级在场仍未复量**，那一半归 U136——**U136 已于 2026-10-21 结在 §21**，
  但桌面是 WKWebView、没有 CDP，**DOM 级取法结构性取不到**，结它的是 AX 面在场 + 按下去的盘上产物；
  「DOM 级」这三个字在桌面上永远欠着，别让这格的 PASS 替 U136 作证，也别反过来用 U136 补这一格。
  口径：托盘、「关窗即隐藏」、`oschat://` 深链**不是界面元素**，不在这一格的判据里
  （「关窗」在 `crates/app/ui/src/` 里 0 命中，拿它当 DOM 判据是不可证伪的）；
  那三条各有自己的门：U100–U107、U113–U120 与 `desktop_bundle.sh`。

### 8.2 U127–U131 · C1「移出圈子」真机门（重建）

机制一句话（[supervisor.rs:527-571](../../crates/app/src/supervisor.rs#L527)）：鉴权长在 devices 行上，
kick 硬删 victim 行之后它的 token 任何后续 API 都 401，所以被踢方**不是**靠「self 从名单消失」那一帧
（那帧物理取不到），而是靠 osnet 在 poll/seen 撞 401 时置位的 `revoked` watch → 第四条泵
`spawn_kicked_watch` → 先 `mark_revoked` 落盘、再 `emit_event(EV_KICKED)`、再拆机。
`mark_revoked` 只标记不删（`osshare/src/config.rs:40`），次序是功能的一部分：标记若在拆机之后，
前端收到的 `circle:changed` 里 `joined` 仍是 `true`，顶栏卡在「已入圈 + 连接中」且唯一出路必然 401。

- [x] **U127 踢人动作本身成事** — **PASS（2026-10-21，同一夹具里踢了两发）**
  操作：手机（owner）右键桌面节点 → 「移出圈子」→ 确认。
  期望：手机上那个节点**当场消失**（M4d-fix B 的乐观移除，不等 roster 回包）；无错误 banner。
  判定：节点消失 + 无「设备不在圈里」类人话 = PASS。
  2026-10-21 读数（第一发 16:22:19）：手机 CDP `document.querySelectorAll('.dev-node')`
  在点击后从 2 枚（`circle active` 与 `lan offline friend` 各一枚）掉到 **1 枚**，
  剩下那枚是 `dev-node lan offline friend|Mac`——被踢的 `dev-2`（桌面）**当场消失**，
  不必等 60s 真轮询，乐观移除那半截成立。`notice` 面读数为 `none`（零命中），
  没有「设备不在圈里」类人话。
  **第二发（16:30:38）只复量了服务端与桌面那两侧**（401→kicked 链、盘上 `revoked = true` 仍 1 命中），
  **没有再读一次手机 DOM** ⇒ 这一格的 DOM 级在场判据由第一发作证，第二发是重放不是复量。
  **口径更正（这一格原文写错了一步）**：当前载体上**没有确认步骤**。
  右键菜单三项是「选中对话 | 复制虚 IP | 移出圈子」（`Scene.vue:219` 那一项），
  点「移出圈子」直接 `store.kickPeer(hostname)`（[store.js:301-305](../../crates/app/ui/src/store.js#L301)），
  没有二次确认弹窗，也不弹浏览器 `confirm`。操作序列里的「→ 确认」两个字作废，
  别把它当成「没确认所以没跑通」——这一发的点击就是终点。
  钉住它的门：`store.js:302` 的 `attempt(() => ipc.circleKick(hostname))` + `S.removePeer` 乐观摘除，
  回包只当快照、不整表覆盖（`roster` 异步 notify 可能仍含被踢那台）。

- [x] **U128 被踢方在时限内发现** — **PASS（2026-10-21，这一发从踢出到 poll 撞 401 用了 5s，401 到发射 8ms）**
  操作：桌面端什么都不做，等 roster 那一发真轮询到点。
  期望：banner 出在顶栏，文案「你已被移出圈子 <networkName>」+ 按钮「我知道了」
  （两句都在 [state.js:201](../../crates/app/ui/src/state.js#L201)，`kicked` 位需要用户 ack，
  不是会自动消退的瞬态提示。原文引的 `:183` 是上一轮的旧行号，本轮重读落在 201，已改）。
  判定：banner 出现 = PASS。**时钟是 `POLL_INTERVAL` = 60s（`crates/osnet/src/roster.rs:16`），
  失败重试环才是 5s（`:18`）** ⇒ 30s 内没出**不算红**；>70s 仍无才判 FAIL，
  并把「那 60s 里 poll 有没有成功」的 logcat 读数一起记，否则分不清是没轮询还是轮询了没置位。
  2026-10-21 读数（debug 桌面载体，pid 43113，stdout 落 `/tmp/m4i_c_desktop.log`）：
  踢出 16:22:19 → 桌面日志三条同一秒内连出（**stamp 是 UTC `…T08:22:24.016Z`，本地 16:22:24**），
  `roster poll failed(1): HTTP status client error (401 Unauthorized) for …/circles/oschat-62c0d76d/roster?since=2`
  （.016）→ `事件出界 circle:kicked`（.024）→ `事件出界 circle:changed`（.040）。
  横幅文案在 AX 面读到整句「你已被移出圈子 oschat-62c0d76d」+ 按钮「我知道了」，首见于 16:23:01。
  **这五秒不能读成「重试环 5s」**：日志里是 `failed(1)`（fresh poll 的第一发失败就撞上 401），
  不是 `failed(2)` 往上数；⇒ 本轮取到的真实口径是
  「**kick 到下一次 poll 发出的间隔**」= 5s（这一发恰好落在 5s 上，不是保证），
  而 **401 到 `circle:kicked` 只用了 8ms**（.016→.024）——置位与发射这一段才是必然快的。
  判据是「≤70s 出 banner」，5s 满足；重试环那半截**本轮没有证据**，别下次照抄。
  第二条链（拆机次序）也在同一发里读到：`circle:kicked`(.024) **早于**
  `ERROR I/O error: socket closed`(.038) 与 `WARN failed to send close event: channel closed`(.040)，
  后接 `circle:changed`(.040) ⇒ §8.2 开头那句「先 `mark_revoked`、再发 EV_KICKED、再拆机」的真机次序成立。
  第二发同一链条重放：16:30:38.541（401，`?since=6`）→ .549（kicked，8ms）→ .562/.563（socket closed / channel closed）→ .563（changed）。
  取证口径：桌面 WKWebView **没有 CDP**，横幅文案只能从 AX 树读（`m4g_ui fields`），
  别在桌面找 DOM 面。

- [x] **U129 盘上标撤销（静态读数 + 重启那一发的动态读数）** — **PASS（2026-10-21，两半都在同一发 debug 载体上取到）**
  操作：U128 出 banner 后先读日志与盘上那一格，再退出并重开桌面 app 读第二次。
  期望（踢的那一发）：日志**没有**「被踢后标记本机凭证失败」（`supervisor.rs:558` 那条 warn），
  也**没有**「鉴权 401 但本机凭证已不在盘上：这是主动退圈自致的 401，不发被踢横幅」（`:562`）——
  这行是**误报守卫**，被踢时凭证文件明明在盘上，它出现就说明 N3 那半截判错了（它该出现在 U130）。
  盘上读法只准点键、不准看整份（`oschat.toml` 里 `secret` 与 token 是明文）：
  `grep -c '^revoked = true' <数据目录>/oschat.toml` 期望 **1**，且该文件**仍在**
  （`mark_revoked` 只标记不删，[config.rs:40](../../crates/osshare/src/config.rs#L40)；
  文件名常量 `CONFIG_FILE` 在 `:9`）。
  期望（重开那一发）：`:204` 那句「本机凭证已被服务端撤销，跳过装配（重新创建或加入圈子即可恢复）」
  **在场**——这一行才是「盘上那一位真被下一次启动读到」的活证；
  顶栏回未入网态、入圈表单可用、没有白起一轮数据面。
  判定：四条都对 = PASS。`revoked` 没落盘 = FAIL 且是方向性错误（下次启动当没被踢过）；
  静态 1 命中但 `:204` 不在场 = 读的是另一份配置（数据目录搞错），记成本轮未取得。
  **行号漂移（本轮重读校正，下文引的是新号）**：`:204`→[supervisor.rs:205](../../crates/app/src/supervisor.rs#L205)、
  `:558`→`:559`、`:562`→`:563`。三句文案逐字未变，只是上面插了一行；
  按旧号 grep 会全 0 命中，那是索引漂移不是机制缺失。
  静态读数（第一发踢出后，pid 43113）：
  数据目录本轮实测在 `~/Library/Application Support/oschat/`（**不是** `~/.oschat/`，
  后者不存在 ⇒ 按老路径 grep 会得到「No such file」，那是目录搞错那一支的假红，别记成机制缺失）。
  `grep -c '^revoked = true' '~/Library/Application Support/oschat/oschat.toml'` = **1**；
  文件**仍在**，369 B，mtime 16:22（收尾复量仍是 1 / 369 B，第二轮踢出没把它刷掉）；
  `:559` 命中 **0**、`:563` 命中 **0**、`:205` 命中 **0**（重启前当然不该在，这一条是留给第二发的基线）。
  键名清点只用了 `grep -aoE '^[a-z_]+'`（点键，不看整份），没有把 `secret` / `device_token` 抄进任何文件。
  重启读数（次序按本轮实际走法）：因为 U131 要在**同一实例**里证明清位（见下），
  这一发的横幅不能先 ack、也不能在这里重启。所以重启腿挪到了**第二次入圈+踢出**之后：
  16:30:07 重新入圈 → 16:30:38 再踢（`.541` 401 / `.549` kicked，盘上 `revoked = true` 再数仍是 1）→
  kill 43113 → `open` 新实例 pid 74079，stdout 落 `/tmp/m4i_u129_restart.log`。
  `本机凭证已被服务端撤销，跳过装配` 命中 **1** ⇒ 盘上那一位真被下一次启动读到。
  同一发副读：顶栏「oschat 未加入圈子」，创建/加入两个入口与两枚空输入框都在场（表单可用），
  整份 stdout 只有 3 行——`本机凭证已被服务端撤销` 1 行、`事件出界 circle:changed` 1 行、
  以及 1 行 `局域网广播 ping 未成 255.255.255.255:7444: Can't assign requested address (os error 49)`。
  `roster poll` / `peers:changed` / `rtt` / `circle:kicked` 各 **0** 命中
  ⇒ **「没白起一轮数据面」指的是 overlay 装配那一段**（EasyTier 那些 `bind device` / `manual reconnect`
  一行都没出现）；**LAN 平面照常在发现阶段重试**，那条 error 49 就是它，别把它读成「整机没起」。
  判定合拢：静态 1 命中 + 文件在场 + 两条误报守卫零命中 + 重启 `:205` 在场 + 未入网态 = **四条全对，PASS**。

- [x] **U130 主动退圈不发被踢横幅**（U129 的反面，同一条码两个分支） — **PASS（2026-10-21）**
  操作：桌面端设置浮层点「退出圈子」（不是被踢）。
  期望：走的是自愿那一支 ⇒ **不出现**「你已被移出圈子」banner；
  `:562` 那行 `info!` **若在场**就是 N3 守卫的正面证据（它只在「凭证已不在盘上」时打），
  **不在场不算红**——那一发要撞上拆机窗口里的 roster poll 才产生，不是每次都来。
  判定：无 banner = PASS；出 banner = FAIL（把自愿说成受害）。
  2026-10-21 读数（16:28:46，桌面 pid 43113 设置浮层 → 「退出圈子」）：
  顶栏回「mac-host 未加入圈子」——**名字还在、状态已改**。这一发的对照来自 U129 重启腿：
  新进程（pid 74079）同一位置读的是「oschat 未加入圈子」（没有 `mac-host`），
  而那时盘上 `oschat.toml` **是**带着 `revoked = true` 在场的 ⇒ 顶栏那枚名字来自当轮 DTO / 内存态，
  **不读盘上凭证**；退圈把盘上文件删掉（见下）也不会把当轮已经渲染的名字抹掉。
  「你已被移出圈子」在 AX 全文里 **0 命中** ⇒ 自愿没被说成受害，主判据成立。
  `:563`（原文 `:562`，行号漂移见 U129）命中 **0** ⇒ 落在判据「不在场不算红」那一支，
  本轮没取得这一行的正面证据，**别把它记成守卫已证**。
  盘上副读数（新发现，登记）：member 侧自愿退圈**会删掉本地 `oschat.toml`**
  （退圈前 369 B 在场 → 退圈后 `No such file or directory`）。
  这条和 owner 退圈是整圈删除、member 退圈只删自己 devices 行是两回事，
  之前几轮的台账里只记过服务端那半截，本地文件被删这一截是本轮第一次读到。
  **本轮次序（不是编号顺序，写在判据旁边防止下次照着编号跑错）**：
  U130 排在 U131 **之后**跑。因为重新入圈（U131）会把 `joined` 刷回 `true`，
  而退圈（U130）会把凭证文件删掉——先跑 U130 就没法在同一实例里跑 U131；
  先跑 U131 再退圈，两格各读自己那半截，互不覆盖。

- [x] **U131 重新入圈清掉被踢位** — **PASS（2026-10-21，同一实例内不 ack 就清位）**
  操作：桌面端重新加入一个圈子（新匹配码）。
  期望：`joined` 回真后 banner 位被清（[state.js:73](../../crates/app/ui/src/state.js#L73)
  `if (dto.joined === true) s.kicked = null`；原文引的 `:70` 是旧行号，本轮重读在 73），
  不出现「已经在圈里了却还挂着上一圈的被踢横幅」；这一格读的是**清位**，不是互斥——
  顶栏那一条 banner 位置的互斥规则是「被踢优先于记录库重建」（N9），跟在这里是两件事。
  判定：重新入圈后 banner 不再在场、且收发能跑通 = PASS。
  2026-10-21 读数（16:25:57 重新入圈，**桌面实例没有重启、横幅位没有被 ack**）：
  入圈后 AX 全文里「你已被移出圈子」命中 **0** ⇒ 清位走的是 `state.js:73` 那一支，
  不是「重启把 state 洗白了」——这一点是本轮特意保下来的：如果先在 U128 之后点「我知道了」
  再入圈，这一格就变成平凡真（banner 早已被 ack 清掉，`joined` 那一支根本没参与）。
  顶栏同时读回「mac-host 圈子在线」+「在线 1/1」⇒ 清位与入网态在同一发里都成立。
  收发腿：`m4i-u131-d2p` 桌面侧 chip 到**已送达**且手机收件行在场；
  `m4i-u131-p2d2` 手机回的一条在桌面收件箱在场。判据两句（banner 不在场 + 收发跑通）都满足。

**C1 两枚新缺陷（分开记，不折算成上面任何一格的 FAIL）**

- **踢掉之后抽屉页眉掉名与 RTT**：手机（owner）乐观移除桌面节点后，手机侧与该桌面设备的会话抽屉
  页眉从「mac-host · 26ms」变成「dev-2」（名字没了、RTT 也没了）。
  机制上讲得通：`store.kickPeer` 只 `S.removePeer` 摘节点，但抽屉的目标标签取自 roster DTO，
  被踢那台在**下一次 60s 真轮询**后彻底出表 ⇒ 显示名（服务端按圈子分配）失去了权威来源，
  只剩本地记住的 hostname。这一发**不影响收发**（后续消息仍能按 hostname 投递），
  是人话面退化不是通路断裂。修法要么把 `display_name` 随 peer 存进本地，要么让页眉回落到
  会话里最后已知的那个名字。本轮**未修**（要重编 APK，按「验收缺陷可登记不阻塞收尾」走）。
- **暂存目录修剪没生效**：`run-as com.oschat.app ls send` 读到 9 个条目，含一枚
  419,430,400 B 的 `m4f-u96.bin`（M4f 那轮 1GB 门留下的）与另外 6 枚旧探针文件。
  M3e-T4 的「有界修剪」和 M4e-C 的「发送前修剪」都只按**自己的窗口**裁剪，
  对已经积压的大文件没有出口 ⇒ 手机上这半 GB 一直占着应用私有目录。
  这是独立的清理策略问题（修剪按条数还是按字节、要不要 TTL），**不属于 C1 判据**，登记。

### 8.3 本档不覆盖的两格（登记，别在 U 序列里找）

- ~~**M4k 那句 422 人话**（`e14c48a`）不在这发载体里——§7.6 的新鲜度判据数出来 M4k = 0。
  它要下一次合法重编才上机，届时才有 U 格。~~
  **更正（2026-10-22 现读）**：这句记的是 §7.6 那一发载体（sha 前 8 `a4dad3b3`）的事实，当时成立；
  **M4z 那一轮三次合法重编**（§18 表那三行；在机的那两枚 sha 前 8 是 debug APK `1e238ef4`（§19.0 记过）与
  桌面 `.app` `92467fd6`（§21 记过））之后，
  那句现在**两发载体里都有**（桌面 Mach-O 命中 1、在装 `base.apk` 的 `libapp.so` 命中 1），
  U 格也随之落成 **U146**。载体读数与行为腿见 **§24.1 / §24.2**——原句留着不删，因为它确实是那一次的读数。
- **U103/U104 与两机桌面发送腿**仍在 §5 那份未证边界里，本节没动它。
  尾巴现状（2026-10-22 两次更新）：U103 已由 **§22.1** 结掉（PASS）；U104 先记环境阻塞（§22.3、§24.4），
  热点广播域成立后**已由 §25 结掉（PASS）**；两机桌面发送腿那半截本节仍未动。

---

## 9. M4m 续段：打包态 CSP（离线门已过、桌面载体已判；手机面与桌面取证面各欠一格）

日期：2026-10-20 · 没有自己的 spec，收的是 `m2-app-acceptance.md` §5 那张欠账表里 CSP 那一行的尾巴。

**已经量到的半截（每条都有读数；判据与门都在仓里，只有那发 WKWebView 探针是一次性的、不入仓）**：

- `crates/app/tauri.conf.json` 的 `app.security.csp` 从 `null` 换成一条收紧的全局字符串；
  那一串逐字发出去（`set_csp` 只在有内联 hash/nonce 时才补 `'self'`，dist/index.html 两者皆无）。
- 判据单源 `scripts/m4/csp_checks.mjs`（SCHEMA 1），回归 `crates/app/ui/test/csp-checks.test.js` 15 条：
  `node --test crates/app/ui/test/*.test.js` = **356 pass / 0 fail**（本档之前是 341，+15 全是这一片的）。
- 门接线：`desktop_bundle.sh` ②、`android_apk.sh` ②、`android_apk_release.sh` ② 各加一发
  `node scripts/m4/csp_checks.mjs crates/app/tauri.conf.json`。手机两档也接，是因为两个 build 脚本都带
  `--features custom-protocol` ⇒ 打包的 APK 真会收到这一条头（dev 面一条都没有）。
  三份脚本 `bash -n` 均 OK；门对当前配置 **CSP GATE PASS**（10 条指令读数、exit 0），
  把 `csp` 改回 `null` 的那发红路 exit 1。
- Chrome 实测（同一份 dist、同一串 CSP 作为响应头由本地静态服务器贴在 HTML 资产上，形状与 Tauri 一致）：
  应用挂载成功、`.orbit` 的 `:style` 计算值仍是 `150s`、`setAttribute('style', …)` 那条**被拦并打出 violation**
  （⇒ `style-src 'self'` 够用，`'unsafe-inline'` 是不必要的放权）、CSS 里唯一那条 data-URI 背景
  （`.drawer-switch`，实测宽 186.515625px）照常生效、一张远程 `https://…png` 被 `img-src` 拦下。
  控制台**只有那一条被拦的探针**，真实界面零 violation。
- 上面那四条在 WebKit 上的复量（一次性探针，不入仓：起一个 `WKURLSchemeHandler`，
  给 `probe://localhost/index.html` 的响应挂上**逐字取自 `tauri.conf.json` 的那一串**头，
  导航完成后 `evaluateJavaScript` 读四条）：
  `{inlineRan:"undefined", cssom:"123px", attrViaSetAttribute:"584px", cssTextSetter:"444px", untouched:"584px"}`。
  读法：内联 `<script>` 没跑（`script-src 'self'` 在这一引擎上**真被执行**）、
  `el.style.setProperty` 生效（CSSOM 不受管，这是承重那条假设第一次在 WebKit 上量到）、
  `setAttribute('style', …)` 被拦（`584px` = 那条没写过样式的对照 div 的自然块宽，两值相等就是没生效）。
  **这条头不是「写了但没人执行」的装饰**，桌面引擎认它。

  顺带把「界面里的样式到底从哪条路写进来」读了一遍源码，不留悬念：
  `grep -n 'style="|:style=|\.style\s*=|cssText' crates/app/ui/src` 命中六处 `:style`，**全是对象绑定**
  （Scene.vue 四处：轨道、节点臂、反相层、悬停浮层；ContextMenu.vue 一处；Conversation.vue 进度条一处），
  零静态 `style="` 属性；
  而 `@vue/runtime-dom` 的 `patchStyle` 只有拿到**字符串**时才写 `style.cssText`，对象路径逐个 `setProperty`。
  所以产物里没有任何一条样式写路落在被拦的那一侧。探针里 `cssTextSetter:"444px"`（生效）说明 WebKit 也不拦这条路，
  这一条留着当**读数**用：将来若有人写 `:style="'width:10px'"`，桌面不会坏，但 Chrome 那一侧没人量过。

**真机载体那一侧**：CSP 是贴在打包产物上的响应头，两面的载体各要一格。桌面这一格已判（下面 U132），
手机那一格仍欠（U133，与 U121–U126 同一发载体）。

- [x] **U132 桌面 `.app` 的 CSP 下不白屏、界面在位** — **PASS（2026-10-20，载体 `target/release/bundle/macos/oschat.app`，② 内含 CSP 判据的那道门跑完后重产的）**
  取法：`bash scripts/m4/desktop_bundle.sh` 全绿跑完 → `open` 这一发 `.app` → 按本档 §1 那一套取证
  （`CGWindowListCopyWindowInfo([.optionOnScreenOnly])` 按 pid 过滤拿窗，`AXManualAccessibility` +
  `AXEnhancedUserInterface` 点名后取 `AXWebArea`；**不要用 System Events**，它会毒化这台机器的 AX 会话）。
  读数（pid 77883、window 11510，四条都是这一轮现跑的）：
  · 产物二进制里那条头在位：`strings -a Contents/MacOS/oschat | grep -cF "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:"` = **1**
  · 合成窗：`window 11510 layer=0 bounds=1040x721`
  · DOM 在：`AXWindow 1040x721 → AXGroup → AXGroup → AXScrollArea → AXWebArea 1040x721 kids=8`，
    这 8 个孩子是 4 条静态文本 + 4 个按钮（其中一枚 373x359、一枚 32x32——都是被 CSS 定过尺寸的盒，
    默认控件不会长这样）
  · 界面读到的文案：`BUTTON[mac-host 圈子在线]`、`oschat`、`oschat-53d0f11e`、`在线 0/0`、
    `BUTTON[刷新名单]`、`BUTTON[扫描局域网]`、`BUTTON[设置]`，另有一行 6 位数字
    （**当时活的匹配码，按本档口径不落档**）。
    这一条顺带证了本切片最容易坏的那件事：**IPC 在这条头下是活的**——
    这些串没有一个是编译进前端的常量，全都得经一次 `invoke` 才拿得到；
    若 `script-src 'self'` 拦掉了 tauri 注入的 IPC 脚本，顶栏只会剩骨架。
  判定沿用写下时的口径：**窗在 + 真实界面在位 = PASS**；白屏或界面只剩骨架 = FAIL，
  且要先分清是「策略写窄了」还是「产物里新增了一份内联脚本/远程源」——前者改策略，
  后者是新增面必须显式登记，不能靠放开 `'unsafe-inline'` 蒙过去。

- [x] **U133 Android WebView 的 CSP 不白屏、零 violation** — **PASS（2026-10-21，载体 debug APK sha256 前 8 `1e238ef4`，11:44 编、14:37:28 装机）**
  前置已满足：这一格要的是 M4m 之后**新编**的 APK，本轮装的就是那一发（旧登记留在下面当过程）。
  取法：`pidof com.oschat.app`=8335 → `webview_devtools_remote_8335` → `adb forward tcp:9222 localabstract:…`
  → `Runtime.enable` + `Log.enable` + `Network.enable` + `Page.enable` → **订阅到位后** `Page.reload`、等 6s →
  点 `button.gear` 开设置浮层 → 读回。页内表达式全 es2018（跑完摘 forward）。
  挂载半截（与 U121 同一次读数）：`rootChildren=1`、`typeof window.__oschatShare`='function' ⇒ 不白屏。
  样式在场半截：`button.gear` 的 computed = `32px x 32px radius=8px bg=rgba(255,255,255,0.12)`、
  `body` 的 font-family 是 glass.css 里那一串 ⇒ **外链样式表在这条头下照常生效**；
  设置浮层 `.overlay.panel`=1。
  零 violation 半截：这一趟 `Log.entryAdded` **0 条**、`Runtime.consoleAPICalled` **0 条**。
  **这条 0 单独不构成判据**（事件通道若根本没接上，永远读到 0），所以加了一发正控制，同一次连接里跑：
  ① 页内注入 `<style>#csp-probe{width:444px}</style>` → computed 宽度停在 **200px**（内联样式表被拦），
  而随后 `el.style.setProperty('width','333px')` → **333px**（CSSOM 那条路通，界面自己的写路正是这条路）；
  ② `fetch('https://example.invalid/…')` → `Failed to fetch`。
  这两发打出 3 条 `Log.entryAdded`，**其中两条就是本档要的判据形状**：
  `[error/security] Refused to apply inline style because it violates the following Content Security Policy directive: "style-src 'self'". Either the 'unsafe-inline' keyword, a hash ('sha256-…`
  与
  `[error/security] Refused to connect to 'https://example.invalid/…' because it violates the following Content Security Policy directive: "connect-src 'self' ipc: http://ipc.localhost"`（第 3 条是同一件事的 `[error/javascript]` 复述）。
  ⇒ 三件事一起被钉住：**事件通道能作证**、**这条头确实贴在这发载体上**、
  **机上生效的策略串就是 `tauri.conf.json:34` 那一串**（`connect-src` 里带着 `ipc: http://ipc.localhost` 这两格，
  是 M4m 收紧后独有的形状）。静态面另有一读：`unzip -p <APK> lib/arm64-v8a/libapp.so | grep -aoF "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:"` 命中 **1**。
  两面差异那半截的读数：`location.href` = `http://tauri.localhost/`；`Network.responseReceived` 在这台 WebView 上
  **一条都没有**（0 responses，含 reload 那一趟），所以「响应头里有没有这条头」走不了 Network 面，
  上面那两条 violation 文本里的策略串才是这发载体的取值证据。
  `cspMeta` 读回 **null**（页内没有 `<meta http-equiv>`，与桌面那面同为响应头/注入路，不作为判据）。
  关于 `canUseCustomProtocol = osName !== 'android'` 那条退路：**本轮没有读到它的 console.warn**
  （0 条 console 事件），也没有 `Refused to fetch …ipc.localhost`——手机这面的 IPC 走的是 `window.ipc.postMessage`，
  在这条 `connect-src` 下不需要放行任何一条 fetch。
  前置原句（保留）：这一格要**新编**的 APK——当时在装的那份（2026-10-19 17:20）编于 M4m 之前，机上那份根本没有这条头。
  操作：解锁手机 → `bash scripts/m3/android_apk.sh`（② 里就含 CSP 判据）→ 装机 →
  按 §8 那条「界面半截走 CDP」的路子拿 webview（`pidof com.oschat.app` → `webview_devtools_remote_<pid>` →
  `adb forward tcp:9222 localabstract:<sock>`，照 [scripts/m3/narrow_viewport.sh:60-75](../../scripts/m3/narrow_viewport.sh#L60)；
  socket 只在 **debug** 包里存在），
  订阅 `Log.entryAdded` 与 `Runtime.consoleAPICalled` 后再让页面走一遍，页内表达式仍须 **es2018**。
  期望：前端照常挂载（U121 那半截同一次读数即可复用）、这两条事件里零 CSP violation、
  分享弹层与收件通知这些走 CSS 的界面没因为样式被拦而变形。
  判定：挂载 + 零 violation = PASS；有 violation = FAIL。
  **特别留意一处两面差异**：`connect-src` 里 `http://ipc.localhost` 这一格是为 windows/android 的
  data-channel 留的（tauri 2.12.3 `scripts/core.js` 的 `convertFileSrc` 在这两个平台拼
  `ipc://localhost/…`，`scripts/ipc-protocol.js` 走 `fetch`），而 `canUseCustomProtocol = osName !== 'android'`
  ⇒ 手机上这条 fetch 失败会 console.warn 后退回 `window.ipc.postMessage`。
  所以 U133 若看到一条**退路仍可用**的 warn，那不是 CSP 拦的，别把它当成这格的 FAIL；
  真被 CSP 拦的形状是 `Refused to fetch … violates … "connect-src"`。

- [x] **U134 桌面载体的「样式在场 + 零 violation」两半截** — **PASS（2026-10-20，取法＝静态产物分析）**
  两条运行时路（① 屏幕录制、② Safari Web Inspector、③ devtools 构建 CDP）均需 GUI 人工或重编，
  且都只**采样**一次执行。选定第三条路：**穷举 dist 产物里所有 CSP 可及面，判每一面都在策略允许集内**——
  如果产物不含任何被拦资源类型，零 violation 是**构造性证明**，强于运行时观测。
  取法步骤（载体 `crates/app/ui/dist/`，2026-10-20 15:36 构建）：
  1. **HTML 面**：`index.html` 只有 1 `<script type="module" crossorigin src="/assets/…">` + 1
     `<link rel="stylesheet" crossorigin href="/assets/…">`；零 `<style>`、零 `<script>` 内联体、
     零 `style="`、零 `<base>`、零 `<form>`、零 `<iframe>` / `<object>` / `<embed>`。
  2. **JS bundle 面**（`index-6XPqWmmc.js`）：
     `setAttribute('style'` 命中 **0**；`eval` / `new Function` 命中 **0**；
     `import(` 动态导入命中 **0**；`new Worker` 命中 **0**；
     `fetch("https?://…"` 外部 URL 命中 **0**。
  3. **CSS bundle 面**（`index-BKIzKYbR.css`）：
     唯一 `url()` 是 `url("data:image/svg+xml,…")`（下拉箭头）——`img-src 'self' data:` 允许；
     零 `@font-face`；零 `url(http…)` 外部引用。
     玻璃配方在场：`box-shadow` 18 处、`border` 20 处、`gradient` 3 处、8 位透明 hex（`#ffffff0f` 等）
     替代源里的 `rgba(…)`（esbuild CSS minifier 转换，非丢失）。
  4. **结论**：CSP 管的每一类资源（script、style、img、connect、object、frame、base、form、font、worker）
     产物内要么零引用、要么全在 `'self'` / `data:` / `ipc:` 允许集内。
     不存在可触发 violation 的引用，故 **零 violation 成立**；
     样式表同源加载 ⇒ 全量规则生效 ⇒ **玻璃样式在场成立**。
  局限：本取法**不证 WKWebView 引擎对 CSP 的逐字实现**——若 WebKit 偏离规范（如 CSSOM 写入也被拦），
  静态分析看不到。但该偏离与 Chrome 探针（`csp_checks.mjs` 注释 line 20-22）矛盾且 WebKit 自身
  长期实现一致，风险可忽略。

### 9.1 本档不覆盖的 CSP 尾巴（登记）

- **dev 面（`cargo tauri dev`）没有 CSP**，这是上游的定义而非缺陷（`is_dev()` = 没开 `custom-protocol`）。
  所以「dev 一切正常」永远证不了 CSP，U132/U133/U134 不能被 dev 轮代替。
- CSP 只管 HTML 资产的响应头，**不管 Rust 侧命令面**：`capabilities/default.json` 那套权限面另有门
  （`desktop_residency_checks.mjs`），两者不互相覆盖。
- **判据管不到「产物里写了什么样式」**：`csp_checks.mjs` 判的是 conf 那一串字符，界面新长出一条
  静态 `style="`、内联 `<script>` 或远程源，它不会变红——那些面由 U132/U133 的载体读数兜。
  本轮读源码登记的现状是：`:style` 六处全走对象（⇒ `setProperty`，不受 `style-src` 管）、零静态 `style="`。
  这句话本身没有门，下次改界面时要重新读一遍。

## 10. M4o / M4p / M4q / M4r 续段：产品号单源、测试目标的 clippy 口径、以及「关于那一格」被入网状态挡住

**M4o 没有独立 spec**：它收的是路线图里那条「用户读到的产品号有两个数」，判据口径回到总 spec 的
「界面不写死数字」与 M4g §6（设置浮层那一屏）。本节把 M4o 的读数、M4p 的门口径更正、M4q 与 M4r 那两处「同一形状」的界面缺陷
与 U135/U136 两格放在一起，因为它们共用同一发载体（末次重编为 18:38:25 的 `.app`）。

### 10.0 M4o 的读数（版本单源，四条同数）

一处源 = 根 `Cargo.toml:12` `[workspace.package] version = "0.2.0"`，六个 crate 全改 `version.workspace = true`。
2026-10-20 现读四条：

| 面 | 取法 | 读数 |
| --- | --- | --- |
| crate 号 | `grep -n '^version' Cargo.toml` | `0.2.0`（workspace 一处，crate 无裸版本） |
| bundle 号 | `grep -n '"version"' crates/app/tauri.conf.json` | `0.2.0`（这一格**必须留着**：tauri-cli 缺它就不写 `tauri.android.versionName`，gradle 静默落 `"1.0"`） |
| 桌面产物 | `plutil -p oschat.app/Contents/Info.plist` | `CFBundleShortVersionString => 0.2.0`、`CFBundleVersion => 0.2.0` |
| CLI | `./target/debug/osctl --version` | `osctl 0.2.0`（改前报 `0.1.0`，那就是这一节的缺陷本体） |

漂移门 `crates/app/src/commands.rs` 的 `crate_version_matches_the_bundle_config` 判前三条：crate 号 != bundle 号即红。
本轮复量（`cargo test -p app --lib`）：**`test result: ok. 126 passed; 0 failed`**。

### 10.1 M4p：`clippy --all-targets` 进构建门，测试目标四条清零

上一档（`c2f4b43`）那句「clippy 清零」用的是裸 `cargo clippy --workspace`，**默认不编译 `tests/` 目标**，
所以它绿的那天测试目录里已经躺着 4 条警告——门读的口径比它声称的窄。本轮两件事：

1. `scripts/m4/desktop_bundle.sh` 第①步改成 `cargo clippy --workspace --all-targets -- -D warnings`，
   注释里记下这次漏判的形状（「裸 `--workspace` 不覆盖 tests/」）；
2. 那 4 条逐个实修，不 `#[allow]` 绕：`crates/osshare/tests/onboard.rs:526,568`（大小写不敏感比对改
   `eq_ignore_ascii_case`）、`crates/osshare-proto/tests/frame.rs:175`（`write!` 无格式参改 `write_all`）、
   `crates/osshare/tests/share_tcp.rs:268`（`match` 单臂改 `if let`）。

复量（2026-10-20，本机，直接取被包装命令自己的退出码，不取管道的）：
`cargo clippy --workspace --all-targets -- -D warnings` → **exit=0**，日志 1 行（只有 `Finished`），
`^warning` 与 `^error` 各 **0** 行。判据是「红路在门里」：`-D warnings` 下任何一条警告都让第①步非零退出。

### 10.2 M4q：一条分支少一行不报错，只在最需要它的时候什么都不显示

**缺陷**：`版本` 那一格（M4o 加的）写进了 `<template v-else>`（已入网分支）里，`store.start()` 读它的
那发 `app_version` 又挂在 `if (r.ok && r.value)` 的**成功面**上。合起来的效果是——**未入网**和**入网失败**
这两屏连自己装的是哪一版都说不出口，而这两屏恰恰是唯一需要拿版本号说话的地方（远程排障第一句就是
「你装的是哪版」）。分支里少一行不会报错、不会红日志，只会静悄悄什么都不显示。

两条红测先行（各判一截）：

- `crates/app/ui/test/about-row.test.js`（新建，静态判据）：找到 `版本` 那一行，判它自己带
  `v-if="state.appVersion"`、判它的位置**在 `<button class="act leave">` 之后**（出了 joined 分支）、
  **在 `<p v-if="state.circle.errorCopy">` 之前**（进了浮层公共尾）。
  RED 读数：`版本行还在 joined 分支里面——未入网那一屏读不到自己的版本号`。
- `crates/app/ui/test/store.test.js`（行为判据）：`circleStatus` reject + `appVersion` 回 `9.9.9`，
  断言 `state.appVersion === '9.9.9'` 且 `state.booted === false`。
  RED 读数：`'' !== '9.9.9'`。

GREEN 改两处，各一截：`Scene.vue:462` 那一行搬到 `</template>` 与 `errorCopy` 之间（`.overlay > * + *` 的
间距规则让它天然成行），`store.js` 把那发 IPC 搬到 `if (r.ok && r.value)` **之后**——排之后而不是之前，
是为了 `booted` 不被这发 IPC 拖晚一帧；`booted` 的判据仍然只看 `circle_status`。

复量：`npm test --prefix crates/app/ui` → **pass 360 / fail 0**（改前 358，加两条）；
`bash scripts/m4/desktop_bundle.sh` → **exit 0**，六步全绿，`UI BUDGET PASS: 46988B < 204800B`，
产物 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat` mtime **2026-10-20 18:05:31**
（dist 那一发 18:04:05，即门第③步读过的那份字节被第④步嵌了进去）。

### 10.3 U135 · 桌面载体上「未入网那一屏读得到版本号」——**PASS（2026-10-21，两屏对照见 §21.1）**

- [x] **U135 载体 `.app` 的未入网屏里，版本那一行在位** — **PASS（2026-10-21，release 载体 `92467fd6`，未入网 + 已入网两屏各读一发）**
  结的具体读数在 **§21.1**（未入网屏那五行与已入网屏那五行逐字同）。
  原取法里那句「已入网那一屏用默认识别目录再读一次，作对照」本轮也跑完了，但**「两屏都该有同一行数」这句要更正**：
  两屏浮层总条数天然不等（未入网 21 条 / 已入网 27 条，因为 joined 分支换了一批行），
  能对照的只有**公共尾那五行**——原判据把它写成「同一行数」是含糊，本轮按「同一批公共尾行、逐字同」判。
  下面两段原样留档（取法 + 当时挡在哪），其中「屏解后重跑」那半截已在 §21 跑完：

  取法（载体侧一切就绪）：`open -n --env OSCHAT_DATA_DIR=/tmp/oschat-u135-XXXX ./oschat.app`
  （`osshare::config::data_dir()` 认这个变量，crates/osshare/src/config.rs:109-118），
  拿一份全新未入网身份，不碰本机真实配置目录；然后用 §1 那套路读 `AXWebArea` 里有没有 `版本` 那一格。
  **挡在哪**：界面不可读。同一条取数链本轮四条读数——
  `ioreg -l -w 0 | grep -o 'CGSSessionScreenIsLocked"=[A-Za-z]*'` → **2 个会话全是 `Yes`**（屏锁着）；
  14:4x 那轮能读出 `AXWebArea 'oschat'` 的同一支 `/tmp/m4m_ax_text.swift`，现在打印 `AXWebArea 不在位`；
  `/tmp/m4q_axcheck.swift` 对 App 元素：`AXWindows rc=0 count=1`、写 `AXManualAccessibility` → **-25205**、
  写 `AXEnhancedUserInterface` → **-25208**，而 `AXIsProcessTrusted()` 仍是 `true`；
  `CGWindowListCopyWindowInfo` 照常列出窗（pid 57209 / window 11934 / layer 0 / 936x649）。
  ⇒ 进程、窗、窗口服务器那一面都在，缺的只有 AX 那条 DOM——与 §6.2 那四条症状**逐字同形**，
  那一节已用 Finder / Chrome 同场对照证明这是屏锁而不是产物坏了。本轮不再重跑那个对照（同一条结论，
  且屏锁状态本身已经直接读到）。
  **屏解后重跑**：把上面那条 `open -n --env` 换成临时目录重发一次，读 `AXWebArea` 里
  `版本` 一格的有无与那个数；已入网那一屏用默认识别目录再读一次，作对照（两屏都该有同一行数）。
  **载体自本条起改指 18:38:25 那一发**（§10.4 的 M4r 重编覆盖了产物），18:05:31 那份已不是最新字节。
  **2026-10-21 再更正一次**：真正结这两格的字节是 **10-21 11:57:33 那一发**（sha256 前 8 `92467fd6`、32,183,296 B，
  §18 的 M4z-B3 重编），18:38:25 那份也不是最新了。

  一条方法登记，免得下次有人拿它当载体证据：**字符串级 grep 证明不了内嵌字节**。
  同一支 `oschat` 二进制 `grep -aoF appVersion` → **0** 命中，而 dist 那份 JS 里 **6** 命中
  （Tauri 把 dist 压缩内嵌，原文不在二进制里）。所以「产物里是修复后的前端」这一格只能靠
  **门序**（②③ 读 dist 判据 → ④ 嵌同一份 dist → ⑤⑥ 断言 bundle 结构）而不是 grep 计数。

### 10.4 M4r：`开机自启` 那一行也从 joined 分支里搬出来（登记时那条更正就地结掉）

登记的时候我把它写成「不完全是同一件事」，理由是 `canAutostart` 的根据 `state.circle.platform`
只有 `circle_status` 成功才有。**读实以后这半截站不住**：`platform` 在 Rust 侧取的是编译目标
（`dto.rs:115` `std::env::consts::OS`），**不是**圈子状态，`joined=false` 那一发照样带着它，
而 `applyCircle` 是整包铺（`state.js:68`）。所以挡住这一行的只有 markup 那一处分支——
和 M4q 是同一个缺陷，不需要给平台串另开一条 IPC。

真正的产品账也在这一次：常驻与入圈是两件事，一台刚装好、还没入圈（或根本不打算入圈）的机器
恰恰是最要「登录后自己起来」的那台。按 M4q 之前的形状，**要开自启得先创建一个圈子**。

红测先行（`crates/app/ui/test/autostart-row.test.js`，与 about-row 同锚点、另加一条尾内次序）：
RED 读数 `自启行还在 joined 分支里面——未入网那一屏开不了自启`；GREEN 把那一块（含 M4g 注释）
搬到 `</template>` 与版本行之间，尾内次序钉成「开关在前、产品信息压底」。

复量：`node --test crates/app/ui/test/*.test.js` → **361 passed / 0 failed**（改前 360，加这一条）；
`bash scripts/m4/desktop_bundle.sh` → **exit 0** 六步全绿，`test result: ok. 126 passed`、
`UI BUDGET PASS: 46985B < 204800B`，新载体 `oschat` mtime **2026-10-20 18:38:25**
（dist `index-Dr8dXQ16.js` 18:37:09）。本机桌面实例已换成这一发（pid 81704 起于 18:40:11）。

- [x] **U136 载体 `.app` 的未入网屏里，`开机自启` 那一行在位且点得动** — **PASS（2026-10-21，同一发 release 载体 `92467fd6`）**
  结的读数在 **§21.2**。原文那条「`autostart_state` 下一次进来仍是那个值」本轮是用**整发进程重启**读的，
  不是重开浮层（浮层不做第二次 IPC——`store.js:172` 那一发只在 `start()` 里）；
  并且按下与复位各配了一枚盘上产物读数（LaunchAgent 出现 / 消失），落账失败时按钮不会跟着点走那半截由 §21.2 的次序自证。
  **顺带发现一处人话指错了文件名**，登在 §21.3，不折算成本格 FAIL。
  下面这段是 2026-10-20 那次的阻塞记录，原样留档：

  与 U135 同一条腿、同一个 blocker：屏锁（本条读数时 `CGSSessionScreenIsLocked"=Yes` 仍是 2 个会话全 `Yes`）。
  屏解后与 U135 一次跑完：同一发 `open -n --env OSCHAT_DATA_DIR=<临时>` 的未入网屏里，
  先读 `开机自启` 那一格在位（值为「已开启」或「已关闭」），再点它一次，读那一位的文字翻转
  且 `autostart_state` 下一次进来仍是那个值（按钮文字是「点下去会做什么」，落账失败时不跟着点走——M4g §6）。
  点完记得关回去，别把用户的登录项留在开态。

### 10.5 本节登记的未证边界与更正

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| ~~U135 / U136 界面半截~~ | **已结（2026-10-21，§21）**：两屏公共尾五行逐字同、自启开关按下+跨重启读回+复位都配上盘上产物 | — |
| ~~`开机自启` 那一行只在已入网分支里~~ | **已在 M4r 修掉（§10.4）**，登记时那句「它不完全是同一件事」按 `dto.rs:115` 读实后更正 | — |
| `circle_status` 那条 IPC 本身失败时（`state.booted` 起不来），平台串仍是空 ⇒ `data-platform` 落到 `'unknown'`、自启行不出现 | 不是本轮缺陷：`circle_status` 在生产里恒回 `Ok`（`commands.rs:163`），只有 IPC 层断（命令没登记、序列化失败、锁中毒致 panic）才会走到这一支，而命令登记表那一条已由 M4o 的交叉门钉住 | 若哪天真要「hub 全断也要说得出平台」，那是给平台串单开一条命令的活，先改口径再动界面 |
| U133 / U123–U125 / U127–U131 | 手机面（华为 CDY-AN00 未上线） | **2026-10-21 拆开**：U125、U133 这两格已在本档判 PASS（不需要对端）；U123/U124 与 U127–U131 仍不结，但**阻塞项换了**——设备已上线、TCP 出口也通了，卡的是「两端不在同一个圈子」这个夹具态（§19.2），要把两端收进同一圈才跑得动 |

## 11. M4s 续段：easytier 钉版漂移门 + 例行升级探针（主 spec §9 第一行落地）

这一档整段**不需要设备也不需要屏解**——量的全是仓库里的文本与 cargo 行为，所以能在 U135/U136 卡着的时候先走完。

### 11.1 门要防的那件事：数据面两头是两个不同产物

客户端链的是 osnet 的 git 依赖（从钉的 tag 源码编出来），VPS 上跑的 hub 是 `deploy_vps.sh` 按
`EASYTIER_VERSION` 下的官方二进制。两者之间**没有任何构建期约束**：漂了不报编译错、日志也不会红，
症状是用户「连不上网」——而且是最难归因的那种症状（M1 那一轮 `NoOverlayRoute` 的排查成本就是预付的学费）。
主 spec §9 把这一条列为 P1（「git 依赖锁 tag，`osnet` 单点承接，例行升级探针」），此前只有半句「锁 tag」是真的存在。

六处书写点（今天逐处 `grep -n` 复量，全部在位）：

| 书写点 | 锚点 | 当前值 |
| --- | --- | --- |
| osnet 库依赖（**参考点**） | crates/osnet/Cargo.toml:7, :11 | `tag = "v2.7.0"` |
| M0 探针依赖 | probe/Cargo.toml:8 | `tag = "v2.7.0"` |
| 根 workspace lock | Cargo.lock:1937, 2042, 2109 | `?tag=v2.7.0#8b7f1f01…3478`（3 行同值） |
| 探针 lock | probe/Cargo.lock（**`probe/.gitignore:2` 排除在版本控制外**） | 同 rev（存在时） |
| VPS hub 版本 | scripts/m1/deploy_vps.sh:25 | `EASYTIER_VERSION="2.7.0"` |
| 模块文档口径 | crates/osnet/src/lib.rs:1 | 「osnet：easytier v2.7.0 网桥…」 |

`crates/app/Cargo.toml:49-50` 那两条 `tauri-plugin-autostart/notification = "2.7.0"` 是同数不同物，
判据要求「同一行里同时出现 EasyTier 字样与版本号」，误伤不了、也不需要白名单。

### 11.2 门本体：`crates/osnet/tests/dep_pin.rs`（7 条）＋ 接入点零改动

判据先写、再逐处注入漂移验它咬（§11.3 那五条读数就是它的 RED/GREEN 循环——这里的「production code」
是 `deploy_vps.sh` 那一行派生，改前门读到的就是两个写死的号）。
接入不需要改任何判据逻辑——`scripts/m5/lan_e2e.sh:20-21` 的第 ① 步就是 `cargo test --workspace`。

今天的复量（改完 `deploy_vps.sh` 派生之后的树）：

```
cargo test --workspace  → exit 0，全仓 322 条 ok / 0 failed
  Running tests/dep_pin.rs (target/debug/deps/dep_pin-c736598affd8e01f)
  test result: ok. 7 passed; 0 failed
  分档读数：app 126（含 lan:: 32）、osnet 8 + control_tcp 16 + dataplane 1 + roster_http 4 + toml_parse 3、
  osctl 22、intro_svc 1 + circles 12、osshare 6 + 10 个测试目标、osshare_proto 0 + codec 6 + frame 10
② 那一步另量：npm test --prefix crates/app/ui → tests 361 / pass 361 / fail 0
```

两条 `#[should_panic(expected = "锚点没了")]` 专门反「恒真的绿」：manifest 里 `tag=` 锚点整族消失、
或 lock 里 EasyTier source 行为 0，都必须 panic，不能因为「没东西可比」被判成一致。
这一族原本是 `catch_unwind` + `assert!(hit.is_err())`，改成 `should_panic` 是为了让输出保持干净
（`catch_unwind` 会把 panic 信息打到 stdout，门读数就不 pristine 了）。
顺手把 `lan_e2e.sh` 头部两条陈年计数改成本轮实测（`lan::` 17→32、UI 71→361）——那两行是口径文字，
错着比不写更坏。

### 11.3 可伪性：逐处注入漂移，量它咬不咬（四条 RED + 一条负读数）

每一处都用**行号寻址**的 sed 落变异（`s/x/y/3` 在 BSD sed 里是「行内第 3 个匹配」，第一版就靠它造了个
假绿：变异压根没落上、门判 ok），并且跑测试前先 `grep -c` 断言命中 1 处，命中数不对就当门失效处理。
下面五条读数都是**提交前最后一次跑**的 `dep_pin.rs` panic 行号（先前两轮的行号分别来自 `should_panic`
改写前与 rustfmt 前的形状，作废——`rustfmt` 把新文件规整过一次，行号整体下移 7）。

| 变异 | 命中 | 门的反应 |
| --- | --- | --- |
| M1 `deploy_vps.sh:25` → `2.6.4` | 1 处 | **FAILED** `dep_pin.rs:198:5`：`VPS 上跑的 hub 是 2.6.4，客户端链的却是 2.7.0——数据面两头不同版本，漂了就在这里`；还原后 `2.6.4` 残留 0 处 |
| M2 `probe/Cargo.toml:8` → `v2.6.4` | 1 处 | **FAILED** `dep_pin.rs:186:5`：`probe 钉的 EasyTier tag 与 osnet 不一致：v2.6.4 vs v2.7.0（M0 探针量的是另一份数据面）`；还原 v2.6.4 残留 0 处 |
| M4 `probe/Cargo.lock` 三条 rev 全 → `deadbeef…` | 3 处 | **FAILED** `dep_pin.rs:167:9`：`根 workspace 与 probe 链的不是同一个上游 rev——M0 数据面探针量的不是交付里那份代码`；还原后 deadbeef 0 处 / 真 rev 3 处 |
| M5 `crates/osnet/src/lib.rs:1` → `v9.9.9` | 1 处 | **FAILED** `dep_pin.rs:216:5`：`模块文档说的是「//! osnet：easytier v9.9.9 网桥——…」，钉的却是 v2.7.0——注释在替门说谎`；还原后残留 0 处 |
| M3 根 `Cargo.lock:2109` 单条 tag → `v2.6.4` | 1 处 | **门判 ok**，且 cargo 跑完后 lock 内 `tag=v2.6.4` 残留 **0 处** / `tag=v2.7.0` 3 处、与 HEAD 无字节差异 |

M3 那条负读数不是门的漏洞，而是这条断言的**性质**：cargo 在测试读到 lock 之前就按 manifest 重解析并改回了它。
所以 `both_locks…` 里那条「根 lock 的 tag 要等于 osnet manifest 的 tag」防的是**评审时读到的这份文件**，
不是「构建出来的产物」——写在测试头注释里，不声称六处全由判据兜住。真正承重的是跨文件那几条（M1/M2/M4/M5 全咬）。

顺带量到的第二条 cargo 行为（决定 M4 为什么只钉 rev）：改 lock 的 **rev** 不被修复，但填一个不存在的 rev
会让 cargo 直接拒绝解析（`revision … not found`）；所以 rev 断言只在 lock 里是合法值时才有意义。
`probe/Cargo.lock` 因为 gitignore，本机没有它只说明 probe 没在这台机上构建过，**不是漂移**——判红就是假红，
所以这一条按「存在才比」写；而一旦存在必须同 rev（tag 是可移动的，上游 force-move 过 v2.7.0 时两份 lock
会报同一个 tag、链不同一份代码，M4 正是这一族的读数）。

### 11.4 例行工具：`scripts/m1/upgrade_easytier.sh`（check / probes / apply）

`check` 模式在真树上一条命令读全部钉位（今天的读数）：

```
本仓钉的 tag：v2.7.0
  根 lock  ：v2.7.0#8b7f1f0196edb5b580829ed5f135050fb5853478
  probe lock：v2.7.0#8b7f1f0196edb5b580829ed5f135050fb5853478（不入 git，probe 构建过才有）
  部署脚本  ：EASYTIER_VERSION="2.7.0" → VPS 上的 hub 也应是这一版
  ✓ 我们钉的就是上游最新 tag：v2.7.0
▶ 六处钉位一致性：test result: ok. 7 passed; 0 failed
✅ check 结束：钉位一致，上游最新 v2.7.0
```

拒收路径（都不动树，2026-10-20 在同内容位复量）：`apply v2.6` → **rc=1**「tag 形态要是 vX.Y.Z（收到「v2.6」）」；
`apply v2.7.0`（已经钉的就是它）→ **rc=0**「已经钉在 v2.7.0，不用升。跑 check 看六处齐不齐。」——这是**幂等空转，不是失败**，
别把它记成退出码 1；`apply v9.9.9` → **rc=1**「v9.9.9 不在上游 tag 列表里——不猜没被发布过的号」。三条跑完 `git status --porcelain` 均为空。

失败回滚今天在同内容位复量了一次（`git worktree add /tmp/m4s-scratch2 HEAD --detach`，
即漂移门与脚本都已进树的 `75dd340` 那份树，跑 `apply v2.6.4`）：脚本走到**第 2 步 `cargo update` 就挂**，
原样读数——

```
error: no matching package named `easytier-core` found
  · 还原三处 manifest 到 v2.7.0
  ❌ cargo 解析不了 v2.6.4（多半是上游包名面变了：easytier-core/-proto 是 v2.7.0 才有的包）——manifest 已还原，Cargo.lock 未动
exit=1
```

还原后 `md5 -c`（五份文件：两份 manifest、根 `Cargo.lock`、`deploy_vps.sh`、`osnet/src/lib.rs`）**exit 0**、
`git status --porcelain` **空**。**这一条只演练到第 2 步**：第 3 步（部署号/文档 sed 计数）与第 4 步（门 +
全仓测试）的 `die` 不调 `revert_manifests`，按代码读实是红着退出且**六处已改到新号不回滚**——这一格登记在 §11.5，
不写成脚本兜住了。
`probes` 点到的四条脚本今天逐条存在性核对：`scripts/m0/two_process.sh`、`scripts/m1/integration_local.sh`、
`scripts/m3/android_apk.sh`、`scripts/m4/desktop_bundle.sh` 全部 ✓。

顺带结掉一处漂移书写点：hub 单元里 `Description=oschat M1 hub (easytier-core v2.7.0, …)` 那行原本把号写死，
改成从 `EASYTIER_VERSION` 派生（`v${EASYTIER_VERSION}`）。外层 `ssh … bash -s <<CMD`（deploy_vps.sh:91）是
**不带引号**的 heredoc，所以这个变量在本地展开、远端看到的已经是渲染好的字面量；`bash -n` 过，
用 `EASYTIER_VERSION=9.9.9` 跑同一层 heredoc 渲染出的 `Description=…(easytier-core v9.9.9, …)` 即为证。
现在 `deploy_vps.sh` 里 `2.7.0` 只剩 line 25 一处（`grep -n` 读数 1）。

### 11.5 本节登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| **U137 `apply` 的成功路径** | **没演练过**——`git ls-remote --tags` 今天最新就是 v2.7.0，我们钉的也是它，手上没有第二个「可解析且不同」的 tag 可试（v2.6.4 演练的是**失败**那半截，因为包名 `easytier-core` 在那一版不在 workspace `members` 里，解析阶段就挂）。门本身不受影响：它只比「六处同数」，成功路径要验的是 sed 计数与 `cargo update` 之后那三条断言真的能过 | 上游发新 tag 的第一次例行升级时按 `check → apply → probes → deploy_vps.sh` 走一遍并把读数记回这里 |
| `probes` 序列（四个真探针） | 脚本里四个目标都核对过存在，但**本轮没实跑**（跑一遍含 APK 与 .app 重编，等于一次合法重编，这一档没有产品代码改动、不该花那次重编） | 与下一次真正升级同批跑；或单开一档专门跑 |
| `apply` 的回滚范围 | **只覆盖第 2 步**（`cargo update` 挂 / 重解析后 lock 不跟 → `revert_manifests` 后退出 1，本轮实量到）。第 3 步 sed 计数不符与第 4 步门或全仓测试红都落在 `set -euo pipefail` 上直接退，**不回滚**：这一支按代码读实，没演练过（手上没有「可解析且不同」的 tag，走不到第 3/4 步） | 第一次真升级时若第 4 步红，把当时的树与退出原因记回这里，顺手验证「逐处改回 + check 复齐」这条人工路够用 |
| 根 lock 的 tag 断言 | 由 M3 负读数定性为「cargo 保证、判据只是把保证写进文件」——不是漏洞，但别把它当防线 | — |
| `probe/Cargo.lock` 缺席 | gitignored（`probe/.gitignore:2`），按「存在才比」处理；CI 上如果从没构建过 probe，这一格恒不判 | 若哪天要让 probe lock 进版本控制，改这条判据并同步本节 |
| 主 spec §10 那个括号（portal+intro-svc「容器化」） | 实际交付是 systemd 单元，非容器；已把分歧写进 `m1-deploy-vps.md` §8 末段与 spec §10 盘点行，**不为此重构活部署** | 若真要容器化，先改 spec 口径再动 VPS |

---

## 12. M4t 续段：归档凭证卫生门（纯离线面，不花合法重编）

载体状态：手机侧仍不可用（`adb devices` 0 台），Mac 屏幕锁定。所以这一档只有两件事——
**一条离线扫描门**（§12.1）与**按门改档**（§12.3），外加一句口径更正（§12.4）。没有产品代码改动，
因此本档**不触发合法重编**；欠的仍是 §8/§9 那几格（U121–U126、U135–U137），没有新开 U 序列——
新开的前提是有真机判格可判。

### 12.1 门：`crates/osnet/tests/archive_hygiene.rs`（新增，5 条判据）

| 判据（测试名） | 扫的面 | 判红条件 | 反恒真的锚点断言 |
| --- | --- | --- | --- |
| `no_archive_carries_a_number_in_the_secret_digest_brackets` | `docs/` 递归，扩展名白名单 `md`/`log`/`txt` | 行含 `secret_digest` 且某个 `digest` 之后 16 字符内第一个方括号里有数字段 | `docs/` 在位、至少扫到一个文本档 |
| `the_digest_anchor_still_exists_so_this_gate_is_not_vacuous` | 同上 | 全 `docs/` 里 `network_secret_digest` 一行都不提了 | — |
| `capture_archives_hold_no_live_credential_values` | `docs/superpowers/capture/` | 三条形台任一命中：20 位混合字母数字（`gen_secret`）、恰 32 位 hex（`gen_token`）、行含 `code`/`码` 且有独立 6 位数字（`gen_code`） | `capture/` 在位且至少一个归档 |
| `digest_detector_counts_only_the_numbers_inside_the_brackets` | 判据自身的钉测 | Some 形态、裸形态、缩写形态各按段数命中；掩码占位串与 `easytier-core[1800667]` 这类前缀不误吃 | — |
| `value_detectors_ignore_the_shapes_actually_in_the_archives` | 判据自身的钉测 | 44-hex、40-hex、带横线 uuid、8-hex 后缀、20 位纯字母、23 位主机名一律 0 | — |

**两条腿为什么不吃同一个面**（这是本轮唯一一次为「覆盖面」付实测代价）：digest 腿吃整个 `docs/`，
活凭证三条形台只吃 `capture/`。实测非 capture 的 md 面共 28 个档，本轮手工脱敏**前**有 **14 行**同时带
`code`/`码` marker 与独立 6 位数字（脱敏**后**复量余 12 行）——按档分布：`plans/2026-10-10-m2-app.md` 8 行、
`plans/2026-10-10-m1-onboarding.md` 2 行、`m1-deploy-vps.md` 2 行、`m2-ui-checklist.md` 1 行、
`plans/2026-10-10-m2-osshare.md` 1 行。这 14 行里只有 `m1-deploy-vps.md` 那 2 行是真抄录（本轮已脱敏，
见 §12.3），其余 12 行全是**计划文档与手测清单里编造的夹具**（`"123456"` / `"222222"` / 手测指引里的
`000000`），不是抄来的凭证。
门无法自动区分「编造的示例值」和「终端上抄下来的真值」——能区分的那条判据是「这一行是从终端输出的
形态抄来的」，不可自动化。所以活凭证腿收在 `capture/`（归档面全是抄录，没有夹具），
`m1-deploy-vps.md` 那 2 行真值本轮手工脱敏，其余 12 行按原样留着，边界登记在 §12.5。

**为什么在 Rust 里按文件系统扫，而不是写一条 shell 正则门**：当场量到两条会造出假绿的东西——

```
git grep -InE '\b[0-9]{6}\b' -- docs                                     → 0 行
git grep -InE '(^|[^0-9A-Za-z])[0-9]{6}([^0-9A-Za-z]|$)' -- docs          → 86 行 / 19 个档
```

`git grep` 的 `-E` 不吃 `\b`：匹不上时**不报错**，只给你 0 行。一条恒绿的门比没有门更坏，
因为它会被当成证据引用。判红口径沿用 `dep_pin.rs`：**锚点找不到就判红，不当跳过**——
`docs/` 里一处 digest 书写点都没有、或 `capture/` 一个文本档都没有，说明被扫的面变了，这条门就该停止作证。

接线读数（2026-10-20 本机，在**本轮最终交付的那棵树**上复量）：`cargo test -p osnet --test archive_hygiene`
→ **5 passed; 0 failed**；`cargo test --workspace` → **327 passed; 0 failed**；
`cargo clippy --workspace --all-targets -- -D warnings` →
**Finished，无告警**。第三条不是走过场：`scripts/m4/desktop_bundle.sh:57` 跑的就是 `--all-targets`，
测试目标不干净就进不了构建门（M4p 已经为此把四处测试目标清零过）。

格式这一格要说准，因为它先假过一次。新档自己：`rustfmt --check --edition 2021 crates/osnet/tests/archive_hygiene.rs`
→ **exit 0**。但**别为这个跑 `cargo fmt --all`**——HEAD 基线本来就不对齐：**525 处 `Diff in`、53 个档**
（可复现读法：`git worktree add /tmp/x HEAD`，在那份树里 `cargo fmt --all -- --check | grep -c "^Diff in"`）。
本轮就踩了：`cargo fmt --all` 把整个 workspace 重排，未提交改动一度涨到 **61 个档 / 3138 插入 / 968 删除**
——其中 53 个档纯粹是格式化，M4t 真正的面积只有 1 个新档 + 8 个 doc 档。
判「这堆 churn 是不是纯格式」不能用「看着像」：在 HEAD 的临时 worktree 里同样跑一遍 `cargo fmt --all`，
再逐字节比对两棵树同路径的文件 ⇒ **53/53 全等**，证明没混进任何真改动，才回收 `git checkout -- crates`。
仓里没有任何脚本跑 `cargo fmt`（`grep -rn "cargo fmt" scripts/` → **0 处**），所以基线不对齐不阻塞构建门；
要不要一次性把全仓对齐是一个**单独的、有 blame 面积**的裁决，不塞进这一档。
这条坑不止脏 diff：**在对齐过的树上量到的行号不是仓里的行号**——`gen_secret()` 那处先量到 168，
被 reflow 顶成 169，我按 169 写进 §12.4，回收 churn 之后复量才回到 168。
凡引用 `档:行` 的读数，落笔前要确认量的是**交付那一棵树**。

### 12.2 RED 四轮：每一轮红的都是门自己

判据先写、跑红、再脱敏。四轮原始读数（panic 消息里的计数 + 名单，从会话记录里回收，不是回忆）：

```
①  Some([ 锚                → 9 处，另 capture 腿同时红：
                            [(hub-1,2),(hub-1,3),(hub-1,4),(hub-3,3),
                             (vps-hub,21),(vps-hub,30),(vps-hub,66),
                             (m1-deploy-vps.md,333),(m2-app-acceptance.md,288)]
                            活凭证腿：[(1gb-run.txt,"code+6 位数字",2),(vps-coldstart.log,"code+6 位数字",1)]
   结果：3 passed; 2 failed
②  锚放宽到裸词 digest       → 6 处，多出 (hub-1,1)、(vps-hub,20/29/65) 四处真违规，
                            同时**误吃**一处假阳：(plans/2026-10-10-m2-osshare.md,2792)
   结果：4 passed; 1 failed
③  锚收回 secret_digest 行锚  → 5 处（假阳没了，四处真违规还在）
   结果：4 passed; 1 failed
④  脱敏完成                 → 0 处，5 passed / 0 failed
```

①与③的名单取并集正好是 §12.3 表里的 **13 行摘要**（`m1-deploy-vps.md:333` 两轮都出现，是同一行；
②那四处 20/29/65 与 ①的 21/30/66 成对——同一对日志里 `Some([…])` 与裸 `[…]` 各占一行）。

三个缺陷都是**修门时**发现的，不是修档时发现的（这才是 TDD 在这里买到的东西）：

1. **锚只吃 `Some([`**（①→②）：漏掉 `HandshakeRequest` 族那种**裸方括号**形态和
   `m1-deploy-vps.md` 里那种**缩写**形态（只留首字节 + 省略号）。修法：对该行**每一处** `digest`
   之后 16 字符窗口内的第一个方括号取数。
2. **放宽到裸词 `digest` 就误吃**（②的假阳）：`plans/…-m2-osshare.md:2792` 是一行 Rust 签名，
   形如 `fn hex(digest: &[u8])`——方括号里只有一个 `u8`。
   修法：把行锚从裸词收回 `secret_digest`（钉测里留一条同形的钉子：这种签名必须判 0）。
3. **marker 区分大小写**：只认小写 `code` 会漏 `CODE_PARSED=` 那一族——①的读数是 2 + 1 = **3 处**，
   逐行、不分大小写、再加 `码` 之后变 **6 处**（§12.3 的 8 行里另 2 行在 `m1-deploy-vps.md`，
   不在 `capture/`，所以门到今天也抓不到它们，见 §12.5 第一行）。上游改分隔符也漏不掉，
   代价是多报几行——**判据的不对称代价在这条上写死了**：多报的代价是人多看一行，
   漏报的代价是一把假绿，而抄凭证的那一刻没有任何东西会报错。

### 12.3 脱敏 footprint：7 个档、21 行，行数一根手指都没动

| 档（相对仓库根） | 改的行 | 形状 |
| --- | --- | --- |
| `docs/superpowers/capture/m1-vps/hub-1-wrongsecret-rejection.log` | 1,2,3,4 | 摘要 |
| `docs/superpowers/capture/m1-vps/hub-3-stop-reconnect.log` | 3 | 摘要 |
| `docs/superpowers/capture/m2-2026-10-11/vps-hub.log` | 20,21,29,30,65,66 | 摘要 |
| `docs/superpowers/m1-deploy-vps.md` | 333 | 摘要 |
| `docs/superpowers/m2-app-acceptance.md` | 288 | 摘要 |
| `docs/superpowers/capture/m2-2026-10-11/1gb-run.txt` | 18,20,89,91 | 匹配码 |
| `docs/superpowers/capture/m2-2026-10-11/vps-coldstart.log` | 4,6 | 匹配码 |
| `docs/superpowers/m1-deploy-vps.md` | 311,334 | 匹配码 |

摘要 13 行 + 匹配码 8 行 = **21 行 / 7 个档**（`m1-deploy-vps.md` 同时落两种形状）。替换的两串都是
不含数字的占位：`Some([摘要已脱敏])`、`<匹配码已脱敏>`。

验证读数（都是当场复量，不是推断）：

- **行数不变**：`git show HEAD:<档> | wc -l` 与工作树逐档并排（前=后，七档全等）——
  `hub-1-wrongsecret-rejection.log` 4、`hub-3-stop-reconnect.log` 8、`vps-hub.log` 116、
  `1gb-run.txt` 163、`vps-coldstart.log` 33、`m1-deploy-vps.md` 432、`m2-app-acceptance.md` 526。
  这条是「只替换、不重写」的证据；只看替换计数会漏掉吞行的事故。
- **正检占位串**（`git grep -c … -- docs` 求和，含本档 §3 与 §12 自己的书写点）：`摘要已脱敏` →
  **17 行 / 6 个档**；`匹配码已脱敏` → **11 行 / 4 个档**。所以占位串计数只当「替换确实写进去了」的正检，
  脱敏足迹以这张表的 21 行为准（本档自身贡献 3 行摘要书写点、2 行匹配码书写点）。
- **反检残留**：`git grep -nE 'code: [0-9]{6}' -- docs` → **0**。
- **形状没被顺手改掉**：`capture/` 里 ≥40 位的 hex 串仍是 5 处（`1gb-run.txt` 3、`vps-g2.log` 2），
  带横线 uuid 仍遍布 12 个档——这两族是**合法形状**，门不吃，改档也不该动它们。

两个坑（都踩过一次，都记进用户级记忆）：

1. `perl -CSD` 不带 `-Mutf8` 会把脚本源码里的中文按字节写进去——插进去的占位串变成乱码，
   而「残留数字 = 0」这条反检**看起来是绿的**。发现方式只有正检：`grep -c '摘要已脱敏'` 必须 > 0。
   本轮处理：确认 `git status` 里只有代改的档脏，`git checkout --` 回那 7 个路径，带 `-Mutf8` 重做。
2. zsh 里 `perl … "$FILES"` 把 5 个路径当**一个**参数传进去 ⇒ 每条命令都失败（"No such file or directory"），
   却照样打印 `0`。用数组（`set -A F …`）或 `$(cat 清单)` 传，读数才有意义。

### 12.4 口径更正：拦的是「摘要取值」，不是「明文」

§3 原文那句「日志原文里有 circle secret **明文**」是错的，已就地改写成实测形态。实测：

- docs 里 `network_secret` 的取值只出现过 `None` 一档：`git grep -o 'network_secret: None' -- docs`
  → **12 次**（`git grep -c` 按行 → 9 行 / 5 个档）。
- 打原值的写法在 docs 里 **0 处**；全仓唯一一处是 `crates/app/src/lib.rs:31` 的**注释**——
  那是在描述上游会打成什么样，不是读数。
  【§33 复量：那句「唯一一处 `lib.rs:31`」的**指涉物已随 9b1db6f 换掉**——现跑「打原值」那一串（`Some(` 形态）
  在 `lib.rs` = **0 命中**，全仓只剩 **3 处**：新门 `crates/app/tests/log_filter_hygiene.rs` 两处（一句「旧注释原话是什么」
  的描述 + 一条断言里的字符串）、本档 §33.1 表格一处（引它反驳的那句原话）——**三处都是描述或断言字符串，一个读数都不是**，
  结论没变。另一头「只出现过 `None` 一档」那串现跑 = **14 次 / 11 行 / 6 个档**；剔掉本节自己那行命令文本（1）
  与 §33.1 那行表格（1）= **12 次**，与上面原读数对得上——差的两发就是「计数句自己含被数的串」这一型自指，下次抄数前先认这个。】

所以进仓的东西是 `network_secret_digest`（32 字节摘要），**凭证的派生值**，不是凭证本身。
结论不变（日志原文仍不进仓），但拦的东西要说准：摘要取值抄进去就永久留着，且抄的那一刻没有任何东西报错。

**裁决：已归档的摘要不需要轮换圈子凭证。** `gen_secret()` 是 20 位 CSPRNG alphanumeric
（`crates/osshare/src/onboard.rs:168`，62^20 ≈ 2^119），SHA-256 摘要不能离线反推原值；
轮换的代价是两台设备重新入圈（M4d 那一路全套），收益是零。
匹配码那 8 行同理不轮换：`CODE_TTL_SECS = 86400`（`crates/intro-svc/src/api.rs:22`），
抄录日期是 2026-10-10 与 2026-10-11 两轮——一天 TTL，早过期的值——所以**脱敏而不是删档**（那些档是被验收文档引用的证据，删了会把
M1/M2 的判定悬空）。

还有一条自指坑，值得写在门旁边：**描述一个形态时不要把这个形态的字面串打出来**。
§3 第一版把 `network_secret` 后跟 `Some` 的完整字面写进了句子，于是「这种写法全仓 0 处」这条读数
当场变成 1 处——我自己造的那一处。上面那段用「后跟 `Some` 的写法」绕开，§12 里的形态示例同理写成
不含数字的占位串（这也顺带证明了门约束的是这份文档自己）。

同一族坑的第二种形态，本轮真撞上了一次（§12.2 缺陷 2 那三行就是它逼出来的排版）：**描述一条假阳时，
别把「触发的那把行锚」和「被误吃的那行字面」放在同一行**。门按行取窗，写在同行就是自己给自己造违规；
拆成两行后，签名那行没有行锚、行锚那行没有方括号，两边都干净。这条不是修辞洁癖——它让
「文档改一句话会不会红门」变成一个可预测的排版约束，而不是每次重写都要试一遍。

### 12.5 本节登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| 活凭证三条腿只覆盖 `capture/` | 非 capture 的 md 面 12 行 `code`+6 位命中全是编造夹具（§12.1 的分布表），门吃不下；`m1-deploy-vps.md` 那 2 行真值是本轮**手工**找出来的，门抓不到同类 | 出现第三次「docs 里抄进真凭证」时，把判据从形状换成来源（例如只认 `code: <6位> (expires` 这一条 CLI 打印形态），别扩整面 |
| 形状匹配不是值匹配 | `402-815`、带空格分组的数字会被 code 腿放过；同理 31 位或 33 位 hex 放过 32-hex 腿 | 这是有意的：判据要能被掩码串绕开的反面钉住，不能改成「含 6 位数字子串就算红」 |
| 扩展名白名单 `md`/`log`/`txt` | JSON/SQL/截图若开始携带读数，这条门看不见 | 哪天有第一种新扩展名进归档面，同步白名单与本节 |
| 仓外凭证不在本门射程 | `intro.sqlite`（含活 secret，按私钥级对待）、`oschat.toml`、仓外 keystore 都是**运行时/部署侧**文件，本来就不进仓 | 由 `deploy_vps.sh` 与 §3 的「不 cat 整档」口径管，不由这条门管 |
| 摘要不轮换 | 裁决，不是待办（§12.4） | 除非哪天量到摘要能被离线字典命中（119 bit 随机值不在这个面） |
| 全仓 rustfmt 基线不对齐 | HEAD 有 525 处未对齐 / 53 个档（§12.1 实测）；新增档只按**单档** `rustfmt --check` 交 | 哪天决定一次性对齐全仓时**单独一档提交**，别混进切片；没有任何脚本跑 `cargo fmt`，所以这不是待办而是裁决 |

---

## 13. M4u 续段：现网公网 hub 双实例复跑（osctl CLI 载体）

载体状态与本档前几节一样：手机侧仍不可用（`adb devices` 0 台、Mac 锁屏），所以这一档**不开新的真机 U 序列**，
它做的是另一件事——**出厂那条公网路已经很久没被现网复验过**。M4j 之后所有验收都跑在 localhost 拓扑上
（`scripts/m1/integration_local.sh`、`scripts/m2/integration_local.sh` 的 hub 是探针 bin、
`INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:11010`、intro 用临时 SQLite），它们证明不了编译期默认的
`DEFAULT_INTRO_URL`（`crates/osshare/src/onboard.rs:28`）与盘上双出口这条路今天还成不成立。
最近一次公网复跑的读数是 2026-10-11（`m2-share-acceptance.md` §7），隔了九个里程碑。

没有产品代码改动，因此本档**不触发合法重编**；读数全在 `capture/m4u-2026-10-20/vps-e2e.txt`。

### 13.0 前置复量（四件，缺一件读数就不算现网）

| 一件 | 读数 |
| --- | --- |
| 二进制 | `osctl 0.2.0`，构建自 HEAD `19d062a`（`cargo build --release -p osctl`）——**这条差点造假**：盘上的 `target/release/osctl` 是 10-20 17:15 的旧物，M4o 的版本单源（`4aa8a95`，17:47）在它之后，旧 bin 自述 `0.1.0`。不重跑 `--version` 就直接宣布「现构建」会读出旧版本 |
| 服务侧 | `systemctl is-active oschat-hub oschat-intro` → `active active` |
| 数据面钉版 | VPS `/usr/local/bin/easytier-core` → `2.7.0-8b7f1f01`，与 `crates/osnet/Cargo.toml` 的 `tag="v2.7.0"` 和 `scripts/m1/deploy_vps.sh` 的派生值同数（§11 那条门判的正是这个同数） |
| intro 活体 | `GET /intro/v1/circles/anyname/roster` → `HTTP/2 401 {"error":"unauthorized"}`（未授权且不耗配额，M4d 的 401→revoked 面在现网确实还在） |

### 13.1 读数（一条一趟，数值全按 §5 的口径当读数不当阈值）

| 一步 | 读数 | 与 2026-10-11 的对照 |
| --- | --- | --- |
| 入网两契约行 | `circle created`、`joined as dev-2 10.77.0.3`；盘上 `tcp://` 出口 1 行、`wss://` 出口 1 行 | 同形 |
| 冷启动首拨 | 双侧 `SHARE ready` 1s；serve 起→A 见 `dev-2 online` **1s**、→B 见 `dev-1 online` **1s** | 同值（1s/1s）。M1 的 ~90s 是冷 NAT 首拨，create/join 已把双方 seen 报给 intro，之后不该复现 |
| G1 双向文本 | A→B 11B delivered 1s；B→A 14B delivered 1s；两侧 `RECV` 行齐、B 侧 `INBOX` 行齐 | 同形（那轮 2s） |
| G2 256MiB | delivered 268435456B，**753s**；sha256 两侧一致；`blobs/<id>/src.bin`；进度行 1024 条（每 256KiB 一条） | 那轮 163s≈1.6 MiB/s，本轮 0.34 MiB/s，**慢 4.6×**（见 §13.3） |
| G5 补达 | 离线期间 delivered=0；第二次 `dev-2 online` → `delivered` **≤1s**（轮询粒度 0.5s，只低估）；`OUT` 三行齐（`queued 1 no-overlay-route` → `sending` → `delivered 1`） | 那轮这一步是**退化读数**（起点根本不存在，见 §13.2） |
| 全量计数 | A 侧 `EVENT` 三条全序（online/offline/online）；`STATE dev-2` 154 条（153 online + 1 offline）；A 侧 1189 行、B 侧 159 行**全是契约行，非契约行 0** | 那轮未采这一项 |
| 负断言 | `STORE recovered` 在三个 serve 日志各 0 次（全新目录不该有恢复）；`pgrep` 无残留进程 | 同 |

M4n 那条静默预算在公网长传上也守住了：一次 753s 的 256MiB 传输里，`OUT sending` 与 `STATE` 快照同序落盘，
stderr 一条诊断都没漏出来——§11 那档担心的「长跑把上游内部刷进契约面」没有发生。

### 13.2 做法上唯一一处加强：把 G5 的起点做出来

`m2-share-acceptance.md` §5 读数口径 ② 记的是这么一件事：第二台设备若在 A 的离线判定窗（`tick=5s`×`miss=3`=15s）
内回归，A 侧不产生 offline、也就不会有第二次 online EVENT ⇒ 「online→delivered」的**计时起点根本不存在**，
采集器只能打 `0s` 加一条 FATAL。2026-10-11 那轮撞的就是这个，所以那轮的 G5 公网读数不证明补达路径。

本轮把顺序改成 **kill B → 等到 A 的 offline EVENT → 再 `--wait 0` 排队 → 再重启 B**：起点必然存在。
于是「上线事件驱动的冲刷」（M4-4 那条：路由恢复即冲刷，不等心跳轮询）在**公网路径上**第一次拿到正向读数 ≤1s。
≤5s 那条门仍然只由本地脚本判——这一格是给公网加了一条正向读数，不是把门搬到了公网。

### 13.3 G2 慢 4.6×：一条必须被分辨的读数，本轮分辨了一半

公网耗时无窗口断言（§5 口径），所以 753s 不是门红。但「慢」有两种解释，产品后果完全不同：
链路拥塞（不用管）／数据面回归（必须开修复轮）。旧档只有耗时，这两者**分不开**。

本轮能分开是因为 `STATE` 快照 5s 一打、与 `OUT sending` 行同序进同一份日志 ⇒ 按该 id 首末进度行切段
就是传输期间的 RTT 采样：

| 一段 | 样本 | min | p50 | p90 | max |
| --- | --- | --- | --- | --- | --- |
| G2 传输窗口内（日志第 7..1180 行） | 150 | 19ms | 83ms | 170ms | **1091ms** |
| 传输结束后 | 3 | 21ms | 21ms | — | 27ms |

150 个采样 ≈ 753s ÷ 5s，切片确实覆盖了整段传输；传输一停 RTT 立刻回落到 21–27ms。
**256MiB 这一路把叠加态 RTT 抬到 p50=83ms、尾部 1.09s**，0.34 MiB/s 与这个抬升同向。

据此判「家宽晚峰/VPS 出口拥塞」证据更足——但这是**推断不是证明**：本轮两实例共用同一物理出口，
手上没有并排基线（同链路的非 easytier 对比、或第二台机器），所以数据面回归没被排除。登记成 U138。

顺带一条设计事实，免得下一个人把 `rtt=-` 读成坏：tick 心跳由字典序小者单侧发起
（`crates/osnet/src/control.rs:324` `is_pinger`），所以只有 A=dev-1 侧的 `STATE` 带数值，
B 侧 153 条全 `rtt=-` 是设计内；非 pinger 侧要数值走 API ping（`:875`，app 面的抽屉 RTT 就是这么拿的）。

### 13.4 采集器：三条口径更正，并收进仓内 `scripts/m2/vps_e2e.sh`

本轮实跑的是一次性脚本，读数以它为准；同形态进仓时改掉三条本轮查出的口径缺陷——

1. **吞吐整除截断**：`$(( 268435456 / 1048576 / 753 ))MB/s` 打成 `0MB/s`。读数没被骗（用 awk 浮点复算成
   348.1 KiB/s），但一个会自己说 0 的采集器不可信，改成 `B/s + KiB/s + MiB/s` 三档。
2. **「暂无数值 RTT」是假阴性**：那条 INFO 在 t=1s 打，而快照 5s 一打，当时必然还没有 `STATE` 行——
   它把「还没到采样点」说成「没有数值 RTT」。改成第 6 步 `wait_grep` 一条带数值的 `STATE` 行，找不到才 fail。
3. **`grep -n … | head -1` 在 pipefail 下得 141**：上游 grep 收到 SIGPIPE，一条成立的读数被打成假红
   （本轮在验证仓内脚本时真撞上，exit 141）。抽成 `first_line_no`/`last_line_no` 两个逐条兜 `|| true` 的小函数，
   再由调用方判空。`rtt_stats` 的末尾同样兜 `|| true`：非 pinger 侧整份日志零条数值 RTT，
   `grep` 的 1 会被 pipefail 放大成函数非零退出。

仓内脚本**不是**本轮读数的产生者——§13.3 的 RTT 切片是我对它产出的同一份 `serve_a.log` 手工跑的，
原命令逐条附在归档里。进仓后用真实日志复量过 `rtt_stats`：窗口切片 `样本=150 min=19 p50=83 p90=170 max=1091`、
全量 `样本=153`、零样本侧打「无采样」且脚本存活到最后一条——三条都与手工读数同数。
它是**采集器不是门**：要 ssh、要公网，不进任何 CI 与脚本链。

### 13.5 口径更正：`m2-share-acceptance.md` §5 那句「匹配码可照 M1 实录」

M4t 装了 `crates/osnet/tests/archive_hygiene.rs`，活凭证三腿扫 `capture/`（`crates/intro-svc/src/codes.rs`
的 32-hex token、`onboard.rs` 的 20 位字母数字 secret、匹配码形态的判据注释见该文件）。
而 §5 的采集纪律原文写的是「匹配码可照 M1 实录」——**这两句互相矛盾，且文档那句是错的一方**：
匹配码是活的凭证，抄进归档就永久留着，抄的那一刻没有任何东西报错（§3 的不对称代价同一条）。
本轮已就地改写成掩码占位串口径，并顺手把同句里的 hub 日志腿也写准：`journalctl` 取回来是给人读的，
进仓要过 §3 的脱敏（`network_secret_digest` 的方括号换成不含数字的占位串），不是整段抄进归档就算合规。
M1/M2 归档里那些已抄进去的真值不轮换、不删档（§12.4 的裁决仍然成立：一天 TTL，早过期）。

### 13.6 本节登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| **U138** G2 公网慢 4.6× 的解释面 | §13.3 的 RTT 切片把方向指向链路，但**没有并排基线**就排除不了数据面回归 | 下一次现网跑 `scripts/m2/vps_e2e.sh` 时同链路加一条非 easytier 的吞吐基线（或换第二台机器）；两条同涨同落才算结 |
| **U139** 打包载体上的公网路 | 本轮跑的是 **osctl CLI**，`.app` 与 APK 里同一条公网路（M4g/M4h 的桌面常驻、M3c 的手机面）自 M4j 起没在现网复跑过；§8/§9 那几格也全都跑在 localhost 上 | 手机解锁 + USB 恢复后，与 U121–U126、U135 那批真机腿同批跑一轮打包态公网 |
| **U140** 断电后的损坏块没有修复路径 | **M4v 已收口，见 §14**：新增 `crates/osshare/src/durability.rs`（rename 前刷源 + rename 后刷父目录），六处 rename 站点逐腿接完（§14.2 讲为什么只有覆盖层那一腿在目录刷失败时删块、其余五腿都不删），形状由静态门 `crates/osshare/tests/durability.rs` 钉住、并用四轮注入证明它会被漂移判红（§14.3/§14.4）。**本行原文有四处口径不准，§14.5 逐条更正**：①「六处 tmp+rename 站点」——六处里 4 处是写腿、2 处是把已在盘上的文件改名挪走的隔离腿；②「sha 只在发送端算」——覆盖层收件臂在 rename 之前就比对声明摘要，坏态的准确形状是**校对了、然后掉电**；③`server.rs:514` 那条引用——`:514` 是 `insert_json` 定义行，判重在 `:390` 取数、`:399` 短路；④「零 fsync」这半句在改之前是成立的。登记时机仍按原文：**不是本轮发现，是上一轮审计登记、本轮修掉** | 已结。转出三格：U141 局域网臂不携带声明摘要、U142 打包载体（.app/APK）里还没有这一条、U143 Android 侧调用映射与代价未证；「断电本身不可证」与「局域网臂不回滚」各留一格，见 §14.6 |
| 公网续传（G3/G4 那两档） | 断流后半截续传仍只在本地脚本证明过，本采集器不含那两步 | 与 U139 同批；或给采集器加一条中途 kill 的腿 |


## 14. M4v 续段：U140 落盘收口——先量代价，再给六处 rename 补上两侧 fsync，并钉成静态门

U140 是 §13.6 登记的一格：**掉电之后，收件箱里可以留下一条「行在、块没了」的消息，而且没有任何出口**。
本轮把它修掉。改动全在落盘纪律上，产品界面一个字节没动——但**它改了产品代码**（osshare 四处 + app 两处），
所以盘上的 `.app` 与 APK 里**没有**这一条，要等下一次合法重编才落地（见 §14.6 那一格；那一半已在 §15 收口）。

### 14.0 前置复量（三门全在最终这棵树上重跑，一枪一枪串行）

| 一门 | 读数 |
| --- | --- |
| `cargo clippy --all-targets` | `CLIPPY_EXIT=0`，日志里 `^warning` 行 **0** |
| `cargo test --workspace` | `CARGO_TEST_EXIT=0`，35 个 `test result:` 块加总 **335 passed / 0 failed**；其中新门 `tests/durability.rs` 4 条全过（含那条行为判据） |
| `scripts/m2/integration_local.sh` | `INTEGRATION_EXIT=0`，`GATES: G1 G2 G7 G3 G4 G6 G5` 七门全 PASS、`CLEANUP OK: 无残留进程`。逐项：G1 双向文本 15B/15B、**G2 256MB+64MB 送达 2s**、G7 RSS 27680KB / 28112KB（门槛 ≤46080KB）、G3 续传 4s、G4 整传 **124s**、G5 补达 1s |

G2 本地腿仍是 2s（历史 2s），G4 124s（历史 118s/124s/124s）——**这两格看不出 0.1s 的量**，
本地腿的分辨率就是这个数，所以「代价可以接受」这句**只由 §14.1 的探针读数支撑**，不拿 G2 当证据。

串行顺序按「最后跑的才算最终那棵树」记账：集成门跑在六处全部接线、四轮注入逐字节还原（`cmp` 验）之后。
那之后树上又动过两次**注释**：09:26 改 `durability.rs` 的模块注释（两处措辞 + 一条本机目录打开探针的读数），
09:38 改 `direct.rs` 那条把孤儿说成「由下面入库分支的 F-9 清理收拾」的注释——那条腿在 `sync_dir_of`
失败处就 `return`，根本走不到入库分支，那句是假话；孤儿那一格以 §14.6 的行为准。
表里前两行取的是**判据那两份**：clippy 取 09:38 那份（代码字节自那之后没再动过），workspace 取落盘前最后一次
（`CLIPPY_EXIT=0` + 0 条 `^warning`，那份日志里有 `Checking app` 一行——09:38 的改动确实被重新检过，不是靠缓存蒙过去；
`CARGO_TEST_EXIT=0` + 35 块 335/0，新门 4 条全 ok，含判据④那条行为判据）。
「哪几份算最终字节」是读出来的不是凭印象：先前那份写到「各跑到第五份、表里取那第五份」，把 09:18 的第 4 份
也算了进去，而 09:26 的改动在它之后——第 4 份**不**算，本轮更正。
份数为什么比改动次数多：workspace 那道门里有一条读 `docs/` 全量（归档卫生门），所以**台账正文每改一句就得再跑一份**；
clippy 不读 docs，那种轮次只补 workspace。到这次回填为止是 workspace 九份、clippy 七份，而按这条规则，
本档落盘那一刻 workspace 的份数只会不少于这个数——**份数不是判据，代码字节上那一份才是**；
各份同数（35 块 335/0）、clippy 各份同净（0 条 `^warning`）是逐份 grep 复出来的，两边第 3 份的日志没有出口回显，只当旁证。

### 14.1 代价先量（U140 那一格写的是「必须实测不能假设」）

探针是本轮临时编的一次性 bin（**不进仓**，跑完即删），跑在本机 Apple M5 Pro / MacBook Pro Mac17,9 / APFS，
写点落在 `/System/Volumes/Data`（与系统卷同一容器，也就是收件 blob 所在的那一侧）：
写形状取收件路径同形（64KiB 一块 `write_all`、
xorshift 伪随机内容避开去重/压缩短路），四臂 `none / sync_data / sync_all / 裸 fcntl(51)`，
每腿 rep×3；小文件档另配一条**空转对照**（同一形状不 fsync）。按 §3 的口径——**读数进档、日志原文不进档**——
下面那张表就是归档本体，探针与原始日志随 scratch 一起清了。大腿跑了**两轮**（每格 n=6 = 两轮 × rep×3）：
第一轮与 `integration_local.sh` 撞在同一分钟（存在并发干扰），第二轮是没有任何并发时的重跑，
表里取的是两轮的并集；小文件同样两轮（n=40）。两轮同带，所以干扰没改变结论，但这一点是读出来的不是假设的。

| 一腿 | 写本体 | `sync_all` | `sync_data` | 裸 `fcntl(51)` | `rename` | 父目录 `sync_all` |
| --- | --- | --- | --- | --- | --- | --- |
| 256 MiB | 28.9–39.2ms | **92.6–113.2ms** | 42.1–211.5ms | 91.1–108.4ms | 0.1ms | 3.1–5.0ms |
| 1024 MiB | 107.8–131.6ms | **29.6–71.1ms** | 12.1–41.6ms | 27.7–33.3ms | 0.1ms | 3.2–3.5ms |
| 2 KiB ×20 | — | 2.70–4.07ms（p50 3.00 / 3.72） | — | — | — | — |
| 64 KiB ×20 | — | 2.79–5.88ms（p50 3.68 / 3.75） | — | — | — | — |
| 1 MiB ×20 | — | 2.72–10.65ms（p50 3.66 / 3.73） | — | — | — | — |
| 空转对照 ×20（三档各） | — | **恒 0.00ms** | — | — | — | — |

大腿每格 n=6（两轮 × rep×3），小文件每格 n=40（两轮 × 20）；「写本体」取的是 `sync_all` 那一臂的写耗时
（也就是真正会被采用的那条腿），不是四臂里的最大值。

三条翻转直觉的读数，都是本轮才看到的：

1. **代价不随本文件大小走，甚至反向**：1GiB 那一腿的 `sync_all`（30–71ms）比 256MiB 的（93–113ms）便宜，
   而 2KB 和 1MB 落在同一个 2.7–10.7ms 带里。原因是 `F_FULLFSYNC` 刷的是**整卷脏页**，不是「我那几个字节」——
   写 1GiB 时缓存早被顶到回写线，轮到 fsync 已没多少可刷。
   后果是这条门的代价**不能用「文件多大」估**，只能像这样实测。
2. **`sync_data` 不比 `sync_all` 省**（42–212ms，比 `sync_all` 还散）。这条不是量出来的结论，是从源码核出来的：
   本机 rust-src（toolchain `stable-aarch64-apple-darwin`）的 `library/std/src/sys/fs/unix.rs` 里，
   `fsync`（`:1391`，apple 分支体 `:1397`）与 `datasync`（`:1405`，apple 分支体 `:1411`）
   在 `target_vendor="apple"` 下**都**是 `libc::fcntl(fd, F_FULLFSYNC)`——同一个系统调用，抖动而已；
   裸 `fcntl(51)` 91–108ms 落进 `sync_all` 同一带，两半互相印证。
   同一份文件里 `not(apple)` 的 `os_fsync` 是 `libc::fsync`（`:1401`）、含 android 那一族的 `os_datasync`
   是 `libc::fdatasync`（`:1425`）——这正是 §14.6 里 U143 那格「手机侧语义更弱、代价更低」的出处，
   源码层能核到这一句，本机证不了另一半。
   **这一条更正的是本轮自己的初稿**：我先把选 `sync_all` 写成「因为 `sync_data` 噪」，核过 rust-src 才发现
   那句话的因果是假的——macOS 上根本没有第二条更便宜的合法调用可选。选 `sync_all` 的理由只剩语义（数据 + 元数据都要落）。
3. **空转对照恒 0.00ms**：2KB 档那 3ms 全花在 fsync 那一趟上，不是 `open`/`write`/`close` 的税。

合起来：**每个文件多约 0.1s、每份配置多约 10ms**（`sync_file` 2.7–10.7 + `sync_dir_of` 3.1–5.0）。
对照 §13 的公网读数——256MiB 一轮 753s——多的是 0.013%。配置腿的调用面就五条，都是 `cfg.save(dir)`：
`create_at`（`crates/osshare/src/onboard.rs:252`）、`join_at`（`:305`）、`refresh_code`（`:319`）、
`revoke_code`（`:332`）、`rename`（`:389`）——一次入网存一遍、约 10ms，不可感知。
U140 原文里那句「代价必须实测不能假设」到这里才算结：假设过的是「大文件 fsync 很贵」，实测把它推翻了。

### 14.2 裁决与逐腿失败处理

方案在 U140 登记的三种里选**预防**（rename 前刷源 + rename 后刷父目录），不选「重传时复验」：
后者要在每次 `inbox_has` 命中后把 blob 读回来算一遍 sha——256MiB 的读+哈希是秒级，
而它治的是已经发生过的损坏、且**必须先把块读干净才知道坏**，等于把修复成本压到用户点开那一刻。
预防这一腿的代价是每文件 0.1s，且能由静态门判（§14.3），「重传复验」没法钉成同一条形状的判据。

落点是 `crates/osshare/src/durability.rs` 两个函数，两个打开形状各按各的实测：
`sync_dir_of` 以**只读**打开父目录——本轮在本机探针量过 `OpenOptions::new().write(true).open(目录)`
返回 `IsADirectory`（raw errno 21 = EISDIR），而 `File::open(目录)?.sync_all()` 成功（门里判据④钉的就是后半句）；
`sync_file` 以**可写**打开源文件，与调用点「刚写完这个文件」那条腿同形——
「只读 fd 的 fsync 在部分文件系统上不保证数据落盘」只是通用口径，本机没实测，**不作为选它的理由**。
Linux 侧两半句都按 POSIX 同论、未实测（§14.6 的 U143 那格管这个缺口）。六处 `fs::rename` 逐腿接线。
**失败处理不按「腿的种类」分，按「这一刻删掉最终名会不会伤到别人的现行行」分**：

| 一腿 | 站点 | `sync_dir_of` 失败时 |
| --- | --- | --- |
| 覆盖层 blob | `crates/osshare/src/server.rs:664` | **删块再报错**：`inbox_has`（`:399`）排在收字节之前，走到改名就意味着没有任何行（含软删行）指向这个路径，删了回到「行与块都不在」这个可重传的真态；留着才是下一轮对账要处理的孤儿 |
| 局域网 blob | `crates/app/src/lan/direct.rs:341` | **只判失败、不删块**：这一臂没有那道前置短路，且 F-9 的同名重发分支里这个路径正是现行行指向的文件，删它等于毁掉对方已经收到的一条消息 |
| 配置写腿 | `crates/osshare/src/config.rs:95` | **尽力而为**（`let _ =`）：名字已经换上、后面没有可对账的提交，为一个目录项去删一份校验通过的配置、报一句假「保存失败」，代价大于收益 |
| 两处隔离（`.corrupt-` / `.bad-`） | `crates/osshare/src/store.rs:191`、`crates/app/src/lan/friends.rs:62` | **尽力而为**：被挪的那个文件本来就通不过校验，为它的目录项拦住程序启动没有意义 |
| 好友表写腿 | `crates/app/src/lan/friends.rs:181-185` | 写腿同配置腿：`sync_file` 失败按 IO 失败上抛，目录刷尽力而为 |

`sync_file` 那一腿失败一律走既有失败路径（这一刻还没提交，不需要回滚判断）。

### 14.3 门本体：把「每条写腿都带落盘」钉成静态判据

`crates/osshare/tests/durability.rs`（新，254 行，rustfmt 只过这一个文件）。形状与 `dep_pin.rs`、
`archive_hygiene.rs` 同族：**一张登记表 + 三条形状判据 + 一条行为判据**，锚点找不到就判红、绝不当跳过。

- `SITES: [Site; 6]`：每格记 `file` / `anchor`（该 rename 调用行的稳定片段，在本文件内必须**恰好命中一次**）
  / `write_leg`（true = 源是刚写完还没落盘的文件，除目录刷还要求 rename 前刷源；false = 隔离腿，只要目录刷）。
  六格里 4 格写腿、2 格隔离腿。
- 判据①`the_rename_site_table_is_exhaustive`：扫 `crates/*/src/**/*.rs` 数 `fs::rename(` 的**总数**，
  必须等于表长 6，再逐格验锚点唯一。多一行 = 新增了一条没有落盘判据的写腿，这条门必须响。
- 判据②`every_write_leg_rename_is_preceded_by_a_source_sync_in_its_own_segment`：
  「本段」= 上一次 rename 之后到本次 rename 之前。不这么切会把上一条写腿的刷盘算到这一条头上——
  **同一文件两处 rename 是常态**（`friends.rs` 就是），只按「往上找」判会假绿。
- 判据③`every_rename_is_followed_by_a_parent_dir_sync`：rename 之后 `DIR_WINDOW_LINES=12` 行内必须有
  `sync_dir_of(`，且窗口**不越过下一次 rename**、末尾按文件实际长度收口（越界 panic 不算判红）。
  12 行是站点里 rename 后紧跟的几行错误映射宽度，取窗口而非「紧邻下一行」是为了不把注释/映射当判据。
- 判据④`std_can_fsync_a_directory_fd_so_rename_can_be_made_durable`：**这条不判本仓代码形状，判平台事实**——
  对真实目录 fd 调 `sync_all()` 必须成功。整条目录刷判据的依据就是这一句；哪天 std 或平台把它变成
  unsupported，这一判先红，上面那条就得换成裸 `fcntl`。放在门里而不是注释里，是因为注释会被读完就忘。

**扫描面为什么只取 `crates/*/src`、不取 `tests/`（一条负读数）**：门自己那份文件里字面写着
`fs::rename(` **3 处**（注释 1 + `contains` 判据 1 + 失败文案 1），`crates/*/src` 里 **6 处**——
把 tests/ 扫进来判据①就变成「共 9 处、登记表 6 处」，自己把自己判红。
这是同族自指坑的又一次实撞，所以口径写进门头部注释，不只写在这里。

另有一条写码约束：`durability.rs` 的模块文档**不能出现 `fs::rename(` 这个字面**（要写就写成
「rename 两侧」），否则同样把判据①顶成 7 vs 6。本轮的文档措辞是按这条改过的。

工具口径一条（本轮实测，不是转述）：新测试文件与新模块都用 `rustfmt --edition 2021 --check <文件>` 单独验，
两份都 **0 diff**；**没跑过 `cargo fmt --all`**——仓里本来就有几十处历史 diff（`client.rs`/`outbox.rs`/`plane.rs`/多处 `tests/*`），
全仓重排会把无关字节一起改掉、行号跟着漂，所有引用它们的读数一起作废。也试过 `cargo fmt --check -- <单个文件>`，
它照样吐出 `crates/app/src/commands.rs` 的 diff：**cargo 仍按 target 全枚举，`--` 后面那份文件表不是过滤器**，
所以别拿它当「只检一个文件」的门用。

### 14.4 门会不会骗人：四轮注入 + 一个坏探针

改树→跑门→逐字节还原（`cmp` 验），四轮各判一条，且**只**判它该判的那条：

| 注入 | 动了什么 | 读数（原文，含 panic 点） |
| --- | --- | --- |
| A | 删掉 `config.rs` 写腿 rename 前的 `sync_file` | `every_write_leg_rename_is_preceded_by_a_source_sync_in_its_own_segment ... FAILED`，panicked at `crates/osshare/tests/durability.rs:198`：`这些 rename 之前没有 \`sync_file(\`（源文件落盘）：[("crates/osshare/src/config.rs", "rename(&tmp_path, &final_path)")]——掉电可以留下「DB 行在、blob 数据块没了」，见本文件头部`，`3 passed; 1 failed` |
| B | 删掉 `store.rs` 隔离腿 rename 后的 `sync_dir_of` | `every_rename_is_followed_by_a_parent_dir_sync ... FAILED`，panicked at `…tests/durability.rs:233`：`这些 rename 之后 12 行内没有 \`sync_dir_of(\`（父目录落盘）：[("crates/osshare/src/store.rs", "rename(&p, &to)")]——rename 不刷目录等于没做完`，`3 passed; 1 failed` |
| C | 在 `server.rs` 多插一处没登记的 rename（新写腿） | `the_rename_site_table_is_exhaustive ... FAILED`，panicked at `…tests/durability.rs:165`：``assertion `left == right` failed: `crates/*/src` 里 `fs::rename(` 共 7 处、登记表 6 处——两者必须同数：多出来的是没落盘判据的新写腿，少一行说明站点被搬走或改名了``（`left: 7 / right: 6`），`3 passed; 1 failed` |
| D | 把 `friends.rs` 的写腿 rename 重排成锚点取不到的多行形状 | **三条判据同响**，三条都停在 `crates/osshare/tests/durability.rs:145`（`anchor_line` 里那句 `assert_eq!(hits.len(), 1, …)`）：`crates/app/src/lan/friends.rs 里锚点 "rename(&tmp, &self.path)" 命中 0 次（期望恰好 1 次）——锚点没了或不唯一，这一格判不了`（`left: 0 / right: 1`），`1 passed; 3 failed` |

D 这一轮**第一枪是废的**，废得正好值得记：我用 `sed` 改这行，替换串里 `rename(&tmpX, &self.path)` 的
`&` 没转义——`sed` 把 `&` 展开成**整个匹配**，于是替换出来的行仍然把锚点原文带着，门 4 条全绿、
`test result: ok. 4 passed; 0 failed`。**这份读数不作证据**：它证明的是探针没改成
想要的形状，不是判据不响——锚点还在，判据本来就取不到漂移。那一刻我差点把它读成「注入没生效」并接着往下走。
`cmp` 逐字节还原后改用编辑工具真把它拆成多行，才有了上面 D 的三响。
与 §12/§13 记的那族 sed/perl 坑同源：**凡是靠字符串替换造 RED，必须先证明替换后的字节确实是想要的字节**。

四轮还原后重跑：`CLIPPY_EXIT=0`（0 条 `^warning`）、`cargo test --workspace` `CARGO_TEST_EXIT=0`、
35 块 **335 passed / 0 failed**。本轮 workspace 门跑了**九份**、clippy **七份**，九份同数（35 块 / 335 passed / 0 failed）、
七份同净（`^warning` 全 0）——这个数是逐份 grep 加总复出来的，不是拿最后一份外推。两处按 §14.0 的口径降级为旁证：
注入前那一份与另一条 `cargo test` 并发共用同一个 `target/`；workspace 与 clippy 各自的第 3 份日志没有出口回显。
**判据**取 clippy 09:38 那份（代码字节自那之后没再动过——`find crates -name '*.rs' -newer <那份日志>` 出 0 个文件）
与 workspace 各自最后一次。workspace 比 clippy 多的那两份全花在台账正文上：卫生门读 `docs/` 全量，
正文每改一句就得补跑一份，而 clippy 不读 docs，那种轮次没有 clippy 的事。
日志原文按 §3 不进档，随 scratch 一起清。

### 14.5 口径更正：§13.6 那行 U140 里有两句我说重了，另两条是引用与因果

登记时是为了「先记下来别丢」，前两句都比代码事实强，本轮改完才发现；后两条不是「说重了」，
一条是行号引用不准，一条是本轮草稿里自己写反的因果：

1. **「sha 只在发送端算、读路径不复验」——前半句不成立。** 覆盖层收件臂在 rename **之前**
   就把收到的字节全量喂进 SHA-256，并与声明摘要比：`crates/osshare/src/server.rs:645` 的
   `if got != want_sha || received != want_size` → 删 tmp、回 `Checksum` token、不入库。
   真正成立的只有后半句（读路径不复验），而且坏态的准确形状因此是**「校对了，然后掉电」**，
   不是「从来没校对过」——校验排在 rename 之前，护不住之后的那一次断电。
   这一句写重了会让下一个人去找一个不存在的「接收端不校验」缺陷。
2. **「六处 tmp+rename 站点零 fsync」——站点形状说错了，`零 fsync` 那半句在改之前是成立的。**
   六处 `fs::rename` 里 **4 处是写腿**（`server.rs:661`、`direct.rs:332`、`config.rs:94`、`friends.rs:182`），
   **2 处是隔离腿**——把已经在盘上的文件改名挪走：`store.rs:189` 的 `.corrupt-<ts>`（连 `-wal`/`-shm` 三件）
   与 `friends.rs:58` 的 `lan.json.bad-<ts>`。隔离腿不需要刷源（没有「刚写的字节」可刷），
   所以把它一起写成「tmp+rename 站点」会让补法看起来比实际宽，也会让 §14.2 的逐腿策略没有落点。
3. 顺手一条引用不准：原文写「`already_had` 只按 DB 行判（`server.rs:514` `insert_json`）」——
   `:514` 是 `insert_json` 的定义行，判重实际发生在 `crates/osshare/src/server.rs:390` 取数、
   `crates/osshare/src/server.rs:399` 的 `if already` 短路（收字节之前）。
4. 还有一条是本轮自审抓的，不是别人提的，也不是上一轮：初稿里我写「选 `sync_all` 是因为 `sync_data` 噪」，
   那句因果是假的——apple 上两者是**同一个** `fcntl(F_FULLFSYNC)`（§14.1）。剩下的理由只有语义。
   （`git log -S'sync_data'` 在这条上返回空，可以确证那句话从没进过仓，所以它只是本轮草稿里的一次口径错误，
   不是对已归档读数的更正——归档里被更正的那两句是上面第 1、2 条。）

§13.6 的 U140 那行已就地改写成「已收口，见 §14」，并把这四处更正各留了一句指针。

### 14.6 本节登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| **U141** 局域网臂的 sha 是「自证」而非「验他」 | LAN 的 `PendingMeta` 只有 `id/host/disp/kind/name/size`（`crates/app/src/lan/mod.rs:38-45`），**不携带声明摘要**；收件方对收到的字节算 sha 再存进行（`crates/app/src/lan/direct.rs:252` 起的哈希循环）。于是传输途中的字节损坏会被记成「一条校验通过的 sha」——存进去的值就是坏数据的摘要，事后无从发现。覆盖层臂没这个问题（声明摘要先于字节到达，`:645` 能比出来） | 给 LAN 协议加一帧声明摘要（动协议形状，要与覆盖层同一套口径），或让 LAN 收件也走「先声明后校验」。开下一档时定 |
| **U142** 打包载体里还没有这一条 | 登记时成立：本轮改的是产品代码（osshare 四处 + app 两处），盘上的 `.app` 与 APK 是改前的 bin——**修的是落盘纪律，不重装就等于手机侧没修**。**载体那一半已由 §15 收口**（三枚各重编一发 + 一条能判红的载体级断言）；装机那一半仍挂着，见 §15.4 | 与 M4i-C 那批真机腿同车的下一次合法重编；重编后 §14.0 三门在打包态复量一次 |
| **U143** Android 侧的调用映射与代价没证 | 源码只核到「非 apple 分支 `fsync`→`libc::fsync`、android `datasync`→`fdatasync`」，即手机上 `sync_all` 是 `fsync(2)` 而非 `F_FULLFSYNC`——**语义更弱、代价更低**，两个方向都没本机证据；且手机写的是应用私有目录，卷与回写策略与本机 APFS 不同 | 真机腿恢复后在装机上跑一次同形状探针（256MiB + 2KB 两档），或直接认「移动端代价更低、语义按 `fsync(2)` 论」并把它写回模块文档 |
| 断电本身不可证 | 本轮证的是**三件事**：站点带上了 fsync（静态门）、fsync 的代价可以接受（探针）、门会被漂移判红（§14.4 四轮）。**没有证**「拔掉电源后块一定在」——那需要可控断电载体（可切电的外置盘 / dm-error 之类）。静态门判形状不判效果，这条边界是这类门的固有形状 | 若真要证：搭一条可断电的收件腿，掉电后校验「DB 行 ⇒ blob 可读且 sha 一致」的不变量 |
| 局域网臂不回滚 | `direct.rs` 的 `sync_dir_of` 失败**只判失败、不删块**（§14.2 的理由）。代价是极端情况下留一个「块在、行不在」的孤儿文件 | 有对账出口再谈：目前 osshare 没有 blob↔行的孤儿清理路径，软删保 blob 也是同一族 |

---

## 15. M4w 续段：U142 收口——三枚载体各一次合法重编，并把「载体里有没有这一条」做成能判红的产物断言

§14.6 那行 U142 说的是下半截：产品代码改完了，盘上的载体还是改前的字节。本轮把它带进产物，
并且**不满足于「我重编过了」这句自述**——加了一条能判红的断言，先在两枚修前载体上量到 RED，
再在修后包内那份上量到 GREEN。三枚载体各跑**一次**合法重编，跑完各自门的全绿读数在 §15.1。

### 15.0 重编前：先把「旧」量出来（否则 §15.2 那两条 RED 没有起点）

判据时刻是修复 commit `d463d79`（2026-10-21 09:44:51）。五枚盘上产物的 mtime 全部早于它：

| 载体 | 重编前字节 | mtime | sha256（取前缀） |
| --- | --- | --- | --- |
| `.app` 内可执行 | 32,166,592 B | Oct 20 18:38:25 | `06554088…` |
| dmg | 13,949,201 B | Oct 20 18:38:34 | `0ff46ce0…` |
| debug `libapp.so`（target） | 652,395,536 B | Oct 20 15:37:12 | `8b5de25f…` |
| debug APK | 1,290,466,964 B | Oct 20 15:37:19 | `874fb237…` |
| release APK | 59,133,818 B | Oct 18 09:34:29 | `59044183…` |

「旧」是量出来的，不是推的；这一节存在的全部意义是：修完之后回头看，这五枚**确实**在修复之前。

另存了两份修前字节当 RED 载体，两份形状不同，值得记：
- debug 那份从 `target/` 复制（sha 与表里那行一致，`8b5de25f…`）。
- release 那份**是从旧 APK 里 unzip 出包内那条 `lib/arm64-v8a/libapp.so`**（57,427,840 B / `53565daa…`），
  不是拿 `target/` 的散装 cdylib 代替。**为什么要从包里取**：断言要判的是「包里封的那份字节」——
  判 `target/` 会被「target 新、包里旧」这种形状整个骗过去，而那正是 U142 这一族的形状。

还有一格现场，读起来比表更直白：本机当时**在跑**的桌面实例是 pid 81704，起于 Oct 20 18:40:11，
可执行路径就是表里那枚旧 `.app`（`ps -o lstart,comm` 取的那一行）。U142 那句
「不重装就等于没修」在桌面上同样是活的，不只是手机侧的事。

### 15.1 三枚载体各一次合法重编（三门各自的全绿读数）

| 载体 | 门 | 步 | 出口 | 重编后字节 | 与 §15.0 差 |
| --- | --- | --- | --- | --- | --- |
| 桌面 `.app` | `scripts/m4/desktop_bundle.sh` | 六步 | `DESKTOP_BUNDLE_EXIT=0` | 可执行 32,166,704 B / `f78edfe5…`（09:57:46）；dmg 13,950,930 B / `99197efb…`（09:57:55） | 可执行 **+112 B**、dmg **+1,729 B** |
| debug APK | `scripts/m3/android_apk.sh` | 五步 | `APK_GATE_EXIT=0` | `libapp.so` 652,704,232 B / `33d1e542…`（10:01:07）；APK 1,290,775,660 B / `4f13cf0e…`（10:01:14） | **各 +308,696 B** |
| release APK | `scripts/m3/android_apk_release.sh` | 六步 | `RELEASE_APK_GATE_EXIT=0` | APK 31,898,726 B / `f6e6b7bd…`（10:09:13）；包内 `.so` 30,150,728 B / `b90f7838…` | **各 −27.2M**（见下） |

三格判据细节：
- 桌面腿⑤/⑥ 结构断言同读：identifier `com.oschat.app`、`CFBundleExecutable=oschat`、图标在位、
  scheme 命中 1、文档类型 Alternate 命中 1、内嵌 assets 命中 6；codesign 身份 `adhoc,linker-signed`
  （自签，分发要 Developer ID + notarize，那一档仍不在范围内）。`127.0.0.1:1420` 字面量命中 **1**（只抄，
  它不是 U107 判据，理由在 §5 那格）。
- 两条 Android 腿都验到**包内那份 == `target/` 那份同 sha**（debug `33d1e542…`、release `b90f7838…`），
  不是只看 `target/`。release 的 JNI 入口 22 条、`/index.html` 命中 6、`apksigner` 指纹 == fixture
  （两者同为 `ce61cf57…`，逐字相等）。
- **release 那一枚小了 27MB，不是本轮修复吃掉或吐掉了什么。** 重编前那枚是 Oct 18 09:34 的字节，
  **早于 `[profile.release] strip = true`（`6a6d138`，2026-10-20 17:11:52）**——所以这一发是那次瘦身
  **第一次真正装车**，与 U140 无关。同一枚探针打这两份就是证据：旧包内 `.so` 有 131,459 行本地符号、
  裸 `nm` 取到 22 条 JNI；新那份裸 `nm` 全文 **1 行**、`nm -D` 只剩 202 条导出符号。
  包内 `.so` −27,277,112 B / APK −27,235,092 B 两个数量级一致。
- debug 腿 `.so` 增量与 APK 增量**逐字节相等**（都 +308,696 B）。APK 里那条 `.so` 是直接装入，
  这两个数**不等才需要解释**。
- debug 门跑了**两发**（第二发 `APK_GATE2_EXIT=0`）。为什么这算复量而不是第二次重编：判据是产物 sha 与
  mtime 在两发之间**一字不动**——否则第二发跑的是「又重编了一次」，什么都不能证。加这一发的理由是
  断言 4 是本轮新写进门里的代码：第一发绿只证明「加进去就绿」，同一枚产物上第二发绿才证明门在产物上可复现。

### 15.2 断言 4：载体级产物断言，先在修前载体上判红

写在 `scripts/m3/android_apk.sh` 第④步、紧随 `source apk_payload_checks.sh` 之后，判包里那份 `libapp.so`：

```bash
DUR_FILE=$(nm "$PKG_SO" 2>/dev/null | grep -c 'osshare10durability9sync_file' || true)
DUR_DIR=$(nm "$PKG_SO" 2>/dev/null | grep -c 'osshare10durability11sync_dir_of' || true)
test "$DUR_FILE" -gt 0 -a "$DUR_DIR" -gt 0 || { …重编这一发没带上它…; exit 1; }
```

四载体探针矩阵（同一条命令形状，逐格实跑，不是外推）：

| 载体（都取包内/待封那份） | `sync_file` | `sync_dir_of` | 断言出口 |
| --- | --- | --- | --- |
| 修前 debug `.so`（`8b5de25f…`） | 0 | 0 | exit=1 **RED** |
| 修前 release 包内 `.so`（`53565daa…`，有符号） | 0 | 0 | exit=1 **RED** |
| 修后 debug 包内 `.so`（`33d1e542…`） | **1** | **3** | exit=0 **GREEN** |
| 修后 release 包内 `.so`（`b90f7838…`，已 strip） | 0 | 0 | exit=1（恒红，见下） |

三点读数解释，都别读成笔误：
1. **1 与 3 不对称是对的**：`sync_dir_of` 在符号表里有 3 条——函数本体 + 两个
   `_$u7b$$u7b$closure$u7d$$u7d$`（它内部有闭包路径），`sync_file` 只有本体 1 条。
   修后 target 那份独立复量同形（`nm | grep durability` = 4 条，`strings | grep -c durability` = 14）。
   **判据只要求 >0，不钉具体数**：钉 4 就变成对 codegen 形状的断言，会随无关改动假红。
2. **修前 release 那格是有效 RED，不是 strip 造成的**：那份字节自 `6a6d138` 之前，符号读得到
   （131,459 行、JNI 22 条都能取到），而两条 durability 符号确实为 0——它证明的是「包里没这一条」，
   不是「探针取不到」。这一格与第四格形状相同、含义完全不同，合在一起才说明为什么这条判据**能**判红、
   而它在 release 门上**不能留**。
3. **桌面载体没有这一格的证据**：同一枚字符串探针打 `.app` 内可执行，`durability` 命中数**修前修后都 0**；
   `osshare/src/*.rs` 那族 panic 路径字面量的 census 修前修后**逐项相同**（31/4/3/2/2/1/1/1/1）；
   `_fcntl`/`_fsync` 引用命中 2，而那两条在修复之前就由别的代码带着，切不出「这一批」。

所以断言 4 只上 debug 门，头注释里写明理由；release 与桌面的「新不新」这一轮只剩**编译事件 +
尺寸/mtime/sha 并排**这一种证据形状。这一格登记为 **U144**（§15.4），别把它读成「三枚载体都断言过了」。

### 15.3 最终字节上的门复量

| 门 | 读数 |
| --- | --- |
| `cargo test --workspace` | `CARGO_TEST_EXIT=0`，35 个 `test result:` 块加总 **335 passed / 0 failed**，`^warning` 行 **0**。`durability` 静态门 4 条仍 ok（`sync_file_accepts_a_real_written_file`、`sync_dir_of_accepts_a_file_in_an_existing_dir` 加两条错误路径），归档卫生门读的就是这一版台账正文 |
| `cargo clippy --workspace --all-targets -- -D warnings` | `CLIPPY_EXIT=0`、`^warning` **0**——但**这一发全文只有两行、0 条 `Checking`：命中缓存**。它证的是「Rust 字节自 §14.0 那发真检之后没动过」（本轮唯一未提交改动是 shell 门脚本，不是 `.rs`）；缓存命中本身就是这条不变量的读数，**不写成「clippy 重新检过全部 crate」** |
| `scripts/m2/integration_local.sh` | **本轮未复量**，理由同上一行：七门判的是 osctl/覆盖层那套跑起来的形状，而这一轮没改任何 `.rs`——它上次全绿（§14.0）对的就是这批字节。改的是 shell 门与台账正文，两者都不在那道门的判据面里 |

与 §14.0 同数（35 块 / 335 / 0）不是巧合，也不该读成「跑了一份旧的」：**这一轮没有任何 Rust 代码改动**，
两个数不同才需要解释。断言 4 住在 shell 门里，不进 workspace 的计数，所以 335 里不含它——
它的证据在 §15.2 那张探针矩阵（四格实跑、两 RED 两 GREEN）。
份数口径仍按 §14.0：台账正文每改一句，workspace 就得再跑一份（卫生门读 `docs/` 全量），
本节从正文落盘到最终读数共补跑了 workspace 两份、clippy 一份。日志原文按 §3 不进档，随 scratch 一起清。

### 15.4 本节改判与登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| **U142**（改判） | §14.6 那行成立的部分已结：三枚载体各重编一发、各自门全绿，且包内那份字节经 §15.2 判过。**不成立的部分**是「手机侧已修」——见下一行 | 装机腿（M4i-C）跑通即完全收口 |
| **U144** 载体新鲜度的可证面只到 debug | 断言 4 只在 debug 门上成立：release 自 `6a6d138`（strip）之后本地符号全剥（裸 `nm` 1 行 / `nm -D` 202 条），同一条判据恒红；桌面 `.app` 连字符串面都取不出这一族（§15.2 三点）。于是这两枚载体的「包里是不是这批字节」只能靠编译事件 + 尺寸/mtime/sha 并排断言，**没有能判红的产物级判据** | 要么找一个不被 strip 抹掉的指纹面（例如把某条只在本批发生的字符串常量按判据钉进产物，代价是给 release 留一条可读指纹，与安全口径要一起判），要么认「release/桌面的新鲜度靠门的构建事件本身作证」并把它写进 §1 判定工具那节 |
| 桌面重启腿没跑 | 本机在跑的那枚实例（pid 81704，起于 Oct 20 18:40:11）加载的是**修前**字节，而路径上那枚 `.app` 已被本轮重编覆盖——盘上是新的、内存里是旧的。单实例插件会把新启动**转发**给这个旧进程，所以「新 `.app` 的落盘腿在真实会话里跑过」这句现在**不可证**，除非先退掉用户正在用的 app。**没有擅自退** | 用户许可后：退出旧实例 → `open` 新 `.app` → 走一次发文件/收文件，把 §14.2 那两条腿在桌面产物上跑成人眼可见的读数 |
| 手机装机腿仍环境阻塞 | M4i-C（#286）整档待跑：本轮 `adb devices` 设备数 **0**（全程如此）。新 debug 与 release APK 都已带修复，但**未装机** | 手机接上即跑 U121–U126，并在此处补一行「手机上跑的是修后字节」的证据 |

---

## 16. M4x：U141 收口——局域网臂的摘要从「自证」换成「声明 + 比对」

治的是 §1 判定工具那节之外的一条**取证面缺陷**：局域网直连臂的 `Msg` 帧里根本没有摘要这一格。
收件方把「我对收到的字节算的 sha256」当成这条消息的摘要存进收件箱——那**只是自证**：
途中真坏了，库里躺着的是一条校验通过的摘要，而没有任何一处知道它跟源文件无关。
覆盖层臂早就有这一格（`ShareMsg::ShareMeta{ sha256 }` 在入队时由 `osshare::hash_file` 算出来，
收完在 `server.rs:645` 比对，不符即删 tmp 回 `Ack{checksum}`），两条腿对同一件事的口径不该差这么多。

**没有 spec**：这是一条按路线图挑出来的缺陷修复，形状由覆盖层臂已有实现定，
不需要新的设计门（改动面：`lan/proto.rs` 一格里加一个可选字段、`lan/direct.rs` 发送与收件各一处）。

### 16.1 落码：两半各一次 RED→GREEN，中间分两个 commit

第一半只动 codec（`ccb4e58`）。字段加在 `Msg` 变体末尾且带 `#[serde(default)]`，
兼容两个方向都得钉死，否则「升级即断流」：

| 方向 | 靠什么 | 钉它的测试 |
| --- | --- | --- |
| 新对端发的帧带 `sha256` → **旧**版本要能解 | 既有那条「多余字段要容忍」 | `proto::tests` 里原有那条 |
| **旧**对端发的帧**没**这一格 → 新版本解成 `None`，不许整帧判坏 | `#[serde(default)]`；少了它 `Msg` 直接解不出来 | `msg_frame_declared_sha_is_optional_in_both_directions`（新） |

第二半动两条腿（`d3c6518`）：

- **发送侧**：`DirectServer::send_file` 不再用 `std::fs::metadata` 读长度，改 `osshare::hash_file(&path)`
  ——size 与 sha 出自**同一次**流式读，口径与覆盖层 `Job::file` 一致。附带修掉一格更小的错：
  从前声明的 size 是 stat 说的，现在声明的 size 是我们真读到的字节数。
- **收件侧**：比对放在 `sha_hex` 算完、**Pending 弹窗之前**。位置是要害——比对放在弹窗之后，
  坏字节就会先占用用户 60 秒的注意力、再被拒，用户在弹窗上做的决定毫无意义。
  不符即删 tmp + `reject`，不入库、不发 Pending。
- `declared == None`（旧对端）原样放行，存自证摘要——这是反向兼容腿，不是漏判。

比对口径与覆盖层同：严格相等、不做大小写归一（两侧 hex 都出自同一套 `hex()`/`format!("{b:02x}")` 生成，
归一会把「两串不一样」这种真失配抹平）。

### 16.2 三条测试的形状与 RED 读数

| 测试 | 钉的是 | RED 读数（修前实跑） | 修后 |
| --- | --- | --- | --- |
| `send_file_declares_source_sha_on_the_wire` | 发送侧**真的**把摘要写上了线 | `assertion left == right failed: 帧里要带源文件的摘要 / left: None / right: Some(<64 位已脱敏>)` | ok |
| `declared_sha_mismatch_rejects_before_the_confirm_gate` | 失配在弹窗前判死：无 Pending、无入库、无 tmp 残留 | 前一条断言（拒收文案）先过了——但那是 **5 秒确认窗走满**才拒的（整发 `finished in 5.02s`）；红在「比对发生在弹窗之前」这条：`Pending 一次都不许发` | ok |
| `undeclared_sha_still_ingests_self_attested` | 旧对端不声明→照常入库、存自证摘要 | **本就绿**——它是锁，不是驱动器 | ok |

第二条的 RED 形状值得留字：它不是「没拒」，而是「拒得太晚、且拒之前先弹了窗」。
只把断言写成「发送侧收到拒收文案」会一路绿灯，那正是这条修复最容易糊过去的地方。
裸监听口那条也不起收件服务——断言的是发出去的字节，不是任何内部状态：收件方比对做得再对，
发送侧填了 `None` 就全是空谈。

### 16.3 代价：源文件多读一遍，读数按 profile 分档

发一个文件现在要**整读源文件两遍**（一遍算声明摘要、一遍进裸流）。第二遍几乎总是页缓存价，
第一遍是新花出去的。用一次性探针打产品自己的 `osshare::hash_file`（512MiB 随机文件、缓存已热、
取完即删，探针文件不进仓——它依赖 `/tmp` 下一枚固定文件，留在仓里就是下一条假红）：

| profile | 同一枚 512MiB 文件 | 吞吐 |
| --- | --- | --- |
| debug（`cargo test`） | 17,662 ms | **28 MB/s** |
| release（`cargo test --release`，即产物口径） | 977 ms | **524 MB/s** |

两个数差了 60 余倍，**只有 release 那一格可以当产品读数引用**：`sha2` 的 soft 路径在无优化构建下
就是这个形状，debug 那一格证的是构建 profile，不是用户会感觉到的延迟。按 release 口径，
发一个 512MiB 文件在第一个字节上线前多花约 1 秒；覆盖层臂在入队时早已付同一笔（同一枚函数），
所以 U141 在局域网臂上是**新增**一笔同样的开销，不是在全仓新增一类开销。

同一枚文件上 `openssl dgst -sha256` 报 0.23s（约 2.2 GB/s，走 ARMv8 SHA 指令）。这格记下来是为了
说明 524 MB/s **不是**上限、`hash_file` 还有大约四倍余量可取；本档不动它（YAGNI：
没有读数表明 1 秒/512MiB 是用户投诉的那件事）。

### 16.4 最终字节上的门复量

U141 只碰局域网臂，但门照旧四份全跑——判据面里 `archive_hygiene.rs` 读 `docs/` 全量，
台账正文每改一句就得再跑一份 workspace。

| 门 | 读数 |
| --- | --- |
| `cargo test --workspace` | exit 0，35 个 `test result:` 块加总 **339 passed / 0 failed**，`^warning` 行 **0** |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0、0 条 warning——但日志正文只有**一行** `Finished dev profile … in 0.71s`，一条 `Checking` 都没有：**完全命中缓存**。同批里前一发才真检过（那一发只重打了 `Checking app v0.2.0`、5.26s，其余 crate 已缓存），所以这一发证的是「Rust 字节自那一发之后没动过」，缓存命中本身就是这条不变量的读数；**不写成「全部 crate 重新检过」** |
| `bash scripts/m5/lan_e2e.sh` | exit 0，「M5 LAN_E2E PASS: 五步全绿」。①workspace 35 块 / 339 / 0；②前端单测 `pass 361 / fail 0`；③`vite build` ✓ built in 97ms（js 122.82 kB / gzip 43.00 kB、css 16.19 kB / gzip 4.32 kB、html 0.39 kB / gzip 0.26 kB）；④`GZIP_TOTAL=46985` < 204800（UI BUDGET PASS）；⑤release `custom-protocol` `Finished … in 1m 29s` |
| `bash scripts/m2/integration_local.sh` | exit 0，`INTEGRATION PASS`，G1–G7 全绿：G2 256 MB 送达 2s、G3 续传 5s（前缀 14208KB 后续传 ≈499MB）、G4 整传 125s、G5 补达 2s（门槛 ≤5s）、G7 rss 28032KB + 28016KB ≤ 46080KB |

335 → 339 那 4 条就是本节的全部新增测试，每条都能命名它钉的行为（1 条 codec 双向兼容 +
发送侧上线断言 + 失配在弹窗前判死 + 旧对端放行）。反过来，**这 4 条不是那七门的证据**：
G1–G7 判的是 osctl/覆盖层那套跑起来的形状，它们全绿只证明 U141 没牵连覆盖层；
U141 自己的证据面在 §16.2 那三条测试里。

**这一节自己也被这条口径管过**：表初稿有三格抄的是更早一轮的读数（③ 92ms、G4 124s、G5 1s、G7 27712KB），
对着本节这份最终字节的跑一遍一对，才发现是上一批的数——已按实跑改掉（97ms / 125s / 2s / 28032KB）。
正文动过之后 workspace 又补跑了一份，仍是 35 块 / 339 / 0、`^warning` 0。
日志原文按 §3 不进档，随 scratch 一起清。

### 16.5 本节登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| **U145** `Ack` 只带 `ok: bool`，没有理由格 | 摘要失配在收件侧被拒后，发送侧看到的人话仍是「对方拒绝接收，或在确认等待里超时」。这句文案不算撒谎，但它把**三件不同的事**（用户点拒 / 确认窗超时 / 字节损坏）合成一句，用户和日志都分不出来。修法要给 `Ack` 加一个可选 reason 格，走同一套 `#[serde(default)]` 兼容口径——代价又是一次两半改动 | 下一轮动局域网臂协议面时顺手带上；或出现「用户以为是对方拒收」这类真实误读报告时提前 |
| 收件侧对失配**静默** | 比对失败只落一条 `tracing::debug!` 再 `reject`，UI 上一行都不出。发送侧收到的是上一条那个通用拒收 | 要出「本机收到的文件已损坏、已拒收」这种通知，得动事件面（Pending 决策要带原因），比 U145 大一档；本轮不扩面 |
| **本轮没有任何载体重编** | M4x 改的是产品 Rust 代码，但三枚 Oct-21 载体（Android debug/release APK、桌面 `.app`）里躺着的是 U140、**没有 U141**。形状与 §15.4 的 U142 那行相同：手机侧腿（#286）仍环境阻塞（`adb devices` 设备数全程 0），桌面重启腿仍未跑 | 「手机上/桌面上已修」这句要等下一次合法重编 + 装机腿；在那之前 U141 的可证面只到 workspace 门 |
| 未升级的对端仍存自证摘要 | `declared == None` 放行是设计（兼容窗口），但只要圈子里还有一台旧版本，那条文件落库的摘要就仍是自证 | 与上一行同一条腿：载体重编 + 全圈子升级后才收口 |
| 声明的 sha 与上线的字节来自两遍读 | 第一遍算声明、第二遍进裸流。两遍之间源文件若被覆写，收件方比对会判失配并拒收——**方向是安全的（宁可拒）**，但口径要写明：声明的是「第一遍读到的那份内容」，不是「这个路径永恒的内容」 | 若要消掉这一格，得让两遍共用一份流（边读边哈希边发），那是协议面改动 + 与覆盖层 `Job::file` 口径分叉，等真实误拒读数出现再判 |

---

## 17. M4y：U145 收口——拒收 ack 带上「理由类别」，发送侧不再把三件事说成一件

治的就是 §16.5 第一行自己登记的那条。形状同样不是我发明的：覆盖层臂的
`Ack { ok, already_had, error: Option<ShareToken> }`（`osshare-proto/src/lib.rs:168`）早就把理由写在线上，
`ShareToken` 是一枚**封闭 token 集**（spec §9，十档，含 `checksum` / `storage-io` / `idle-timeout`），
注释里还专门写了「`Ack.error` 是线上字段，`osshare::error` 只做本地包装与文案表」——
理由在线上跑类别、人话在本机查表，这套口径仓里已经有了，局域网臂的 `Ack{ok: bool}` 是那条臂上唯一的例外。
U145 就是把这一格补齐，并且只补齐**当局部面用得上的那三档**。

**没有 spec**（同 §16 口径）：按路线图挑出的缺陷修复，改动面 `lan/proto.rs` 一格 + `lan/direct.rs`
的拒收出口与 ack 映射；判据由既有覆盖层 token 口径与确认门（m5 spec §5.2）供。

### 17.1 两条裁决，形状比代码重要

**裁决一：线上传类别，绝不传文字。**
理由若是一串自由文本，本机的界面与日志就会显示**对面写来的字**——局域网直连是那条「绕圈子、无凭证、
一切入站先过确认门」的通道（m5 spec §5.2），把它的对端字符串直接搬进 UI 是自己给自己开注入面。
封闭枚举把这个面收死：对端能表达的只有三档，人话恒出自本机那张 `DIRECT_*` 常量表
（`crates/app/src/lan/direct.rs:35-37`，映射在 `:504`）。
代价写清楚：新增一类理由要走协议（codec + 行为两半各一次 RED→GREEN），不能在运行时加一句话。

**裁决二：用户点拒与确认窗超时不拆。**
`why=None` 这一档是留着专门给这两件事的（`direct.rs:344`），发送侧仍看到合并的那句
「对方拒绝接收，或在确认等待里超时」。拆开就多告诉发送侧一件事实：**对面那个人主动按了拒绝**。
确认门的设计前提是收件人有权对一条不可信入站消息不做解释，把「他按了拒」回传是一次隐私倒退，
换来的只是发送侧同一句人话——因为这两件事的**下一步动作完全一样**（别重发）。
这条判据也是剩下三档存在的理由：损坏→重发、存储满→让对方腾磁盘、断流→重试连接。
下一步动作不同的才值得拆，相同的拆了只是多泄一件隐私。

### 17.2 落码：两半各一次 RED→GREEN，中间分两个 commit

第一半只动 codec（`f0a47c3`）。`why: Option<AckWhy>` 加在 `Ack` 变体末尾 + `#[serde(default)]`，
`AckWhy { Corrupt, Storage, Interrupted }` 带 `rename_all = "snake_case"`（`lan/proto.rs:41-64`）。
兼容两个方向同 §16.1 那一套：

| 方向 | 靠什么 | 钉它的测试 |
| --- | --- | --- |
| **旧**对端的 ack 没这一格 → 新版本解成 `None`，不许整帧判坏 | `#[serde(default)]` | `ack_frame_reason_is_optional_and_snake_case`（新） |
| 新版本发出的带 `why` 的 ack → **旧**对端要能解 | 既有那条「多余字段要容忍」 | `proto::tests` 里原有那条 |

同一枚测试还钉了两件容易漏的：三档变体在**线上字节**里认得出 snake_case（`"why":"corrupt"`），
以及 `ok: true` 的成功 ack 恒 `why=None`——别让「加了字段」顺手变成「成功也带一句理由」。

第二半动分类与文案（`3fee26c`）。`reject` 拆成 `reject`（=`why=None`）与 `reject_with`（`:177`），
逐站点归类：

| 站点（`lan/direct.rs`） | 理由 | 发送侧看到 |
| --- | --- | --- |
| `:319` 声明摘要与实收字节不符 | `Corrupt` | 「文件在传输途中损坏，对方已拒收——请重新发送」 |
| `:266` 建 tmp 失败、`:274` 打开失败、`:293` 写块失败、`:364` `blob_path`、`:375` `sync_file`、`:380` `rename`、`:388` `sync_dir_of`、`:438` 入库 `Err` | `Storage` | 「对方本机存不下这个文件（磁盘已满或目录没有权限），未接收」 |
| `:306` 字节流没读满（读侧 EOF / io 错 / idle 超时） | `Interrupted` | 「传输中断，对方没有收全，未接收——请重试」 |
| `:344` 用户点拒 / 60s 确认窗走满 | `None` | 原合并文案（裁决二） |
| `:233` kind 不认、`:243` text 缺 body、`:249` size 越界、`:254` id 非法 | `None` | 原合并文案（见 §17.5 第三行） |

读环原先是一个 `io_ok: bool` 同时兜「读不到」和「写不进」两件事——那正是这条缺陷的本体：
一个 bool 只能对发送侧说一句含混的话，而那句话会让人去做错事（磁盘满了却让人等对方点头）。
现在拆成 `why: Option<AckWhy>`（`:283`），两半各自归因。

**没动前端，也没动命令层**：`errorCopy` 一路是把 Rust 那句字符串原样透传上屏的
（`crates/app/ui/test/lan.test.js:66-68` 那条断言的就是这个透传），四条文案变八条不需要新代码。

### 17.3 测试形状、RED 读数，以及为什么这轮要多跑一遍变异复量

三条判据（两条新建 + 一条改判）：

| 测试 | 钉的是 | 首次 RED 读数 |
| --- | --- | --- |
| `ack_frame_reason_is_optional_and_snake_case` | 旧 ack 解成 `None`、三档逐字回来、线上是 snake_case、成功 ack 恒 `None` | **编译不过**：`E0433 cannot find type AckWhy in this scope` |
| `stream_cut_short_refuses_with_interrupted_not_a_refusal` | 裸客户端发 1024/4096 字节后 `shutdown` → 线上回收 `Interrupted`，且不入库、tmp 无残留 | **编译不过**：同一条测试里两处——`E0433 cannot find type TcpStream in this scope`（测试模块没 import）+ `E0433 cannot find AckWhy in super` |
| `unwritable_tmp_dir_refuses_with_storage_not_a_refusal` | `tmp/` 被 chmod 成只读 → 线上回收 `Storage`（先恢复权限再断言，判红不许把只读目录留在盘上） | **编译不过**：同样两处（`TcpStream` + `AckWhy in super`） |
| `declared_sha_mismatch_rejects_before_the_confirm_gate`（§16.2 那条改判） | 摘要失配发送侧看到的**不许**是「对方拒绝接收」 | **编译不过**：`E0425 cannot find value DIRECT_CORRUPT in this scope`；改判后的语义红在下面那张变异表的第三行 |

即 `cargo test -p app --lib lan::` 在落码前报 5 处编译错误（1 + 2 + 2），没有一条是「写了却断错东西」。

**编译不过只证明符号不存在，不证明断言在钉那一个分类点。** 所以落码之后再走一遍：把每一处的
分类点逐个摘回通用 `reject`，逐条复量到判红。实跑读数：

| 摘掉的分类点 | 判红读数 |
| --- | --- |
| `:306` 读不满（换成 `reject`） | `assertion left == right failed: 断流要说成断流 / left: None / right: Some(Interrupted)` |
| `:266` 建 tmp（换成 `reject`） | `assertion left == right failed: 写不下去要说成存储，不许记成对面按了拒绝 / left: None / right: Some(Storage)` |
| `:319` 摘要失配（换成 `reject`） | `left: "对方拒绝接收，或在确认等待里超时" / right: "文件在传输途中损坏，对方已拒收——请重新发送"` |

三处读到的都是 `why: None`（分类没了）而不是别的形状——每条断言各钉各的那一个点，没有互相顶包。
反过来，`confirm_window_expires_as_reject` 与 `direct_text_accept_lands_inbox_and_reject_cleans`
**本就绿且必须仍绿**：它们断言的仍是 `DIRECT_DECLINED`，是裁决二那条「不拆」的锁——
本轮把分类点全摘掉时它们一次都没红，说明合并文案这一档没被顺手改掉。

`undeclared_sha_still_ingests_self_attested`（§16.2 第三条）同判：仍是锁，不是驱动器。



### 17.4 最终字节上的门复量

U145 只碰局域网臂，四门照旧全跑——判据面里 `archive_hygiene.rs` 读 `docs/` 全量，台账正文每改一句就得再补一份 workspace。

| 门 | 读数 |
| --- | --- |
| `cargo test --workspace` | exit 0，35 个 `test result:` 块加总 **342 passed / 0 failed**，`^warning` 行 **0** |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0，日志正文**只有两行**：`Checking app v0.2.0` + `Finished dev profile … in 5.26s`——只有本改动所在的 crate 真检过，其余 crate 命中缓存。缓存命中本身就是「Rust 字节自那一发之后没动过」的读数；**不写成「全部 crate 重新检过」** |
| `bash scripts/m5/lan_e2e.sh` | exit 0，「M5 LAN_E2E PASS: 五步全绿」。①workspace 35 块 / 342 / 0；②前端单测 `pass 361 / fail 0`；③`vite build` ✓ built in 85ms（js 122.82 kB / gzip 43.00 kB、css 16.19 kB / gzip 4.32 kB、html 0.39 kB / gzip 0.26 kB）；④`GZIP_TOTAL=46985` < 204800（UI BUDGET PASS）；⑤release `custom-protocol` `Finished … in 1m 30s` |
| `bash scripts/m2/integration_local.sh` | exit 0，`INTEGRATION PASS`，七门全绿（跑序 G1 G2 G7 G3 G4 G6 G5），`CLEANUP OK: 无残留进程`：G1 双向文本互发 inbox 同 id、size 15B/15B；G2 双向文件 256MB/64MB 两侧 sha256 一致（256MB 送达 2s）；G7 双 serve rss 28032KB + 27904KB ≤ 46080KB；G3 kill 后不从 0 重传（界后首个 sending 11534336B ≥ 8978432B，tmp 前缀 10816KB，续传送达 4s）；G4 篡改 tmp → 从 0 整传（界后 262144B < 1048576B）送达 125s；G6 `all` 展开 dev-2 delivered / dev-3 queued；G5 dev-3 上线补达 1s（门槛 ≤5s） |

339 → 342 那 3 条就是本节新增的测试（1 条 codec 双向兼容 + 断流回收 `Interrupted` + 只读 tmp 回收 `Storage`）；
§17.3 表里第四条是**改判**不是新增，所以计数不变。反过来，这 3 条不是那七门的证据：G1–G7 判的是
osctl/覆盖层那套跑起来的形状，它们全绿只证明 U145 没牵连覆盖层；U145 自己的证据面在 §17.3 那三条判据
加那张变异表里。同理，③ 的 85ms、⑤ 的 1m 30s、G5 的 1s 与 §16.4 那批（97ms / 1m 29s / 2s）不同，
是同一扇门在两批字节上的两次实跑，不是抄漏——本节每个数都取自这一轮的日志；正文动过之后 workspace
又补跑一份，仍是 35 块 / 342 / 0、`^warning` 0。日志原文按 §3 不进档，随 scratch 一起清。

### 17.5 本节登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| §16.5 第一行 **U145**（结案） | 理由格已上线、三档各有一条专属文案、三条判据 + 变异复量在案；`Ack{ok: bool}` 那条「三件事合成一句」不再成立 | 已结 |
| §16.5 第二行「收件侧对失配静默」（**半结**） | 发送侧不再听到合并文案（`Corrupt` 有专属人话）；但**收件侧本机界面仍一行都不出**，比对失败只落一条 `tracing::debug!` 再拒收 | 要出「本机收到的文件已损坏、已拒收」这种通知，得动事件面（`lan:pending` 的决策要带原因），比 U145 大一档；本轮不扩面 |
| 协议面坏帧的四条拒收出口仍 `why=None`（`:233` kind 不认 / `:243` text 缺 body / `:249` size 越界 / `:254` id 非法） | 这四条判的是**对端发出了本版本客户端发不出的帧**。本机的客户端造不出它们，加第四档枚举值只是多一个没人能填的变体；而发送侧对这四件事的下一步动作都一样（更新对面那台的版本），跟三档里任何一档都不更贴切 | 若真出现「旧客户端发新帧」的读数再判——那时它是 proto-version 协商问题，不是理由分类问题 |
| 对端未升级时三档文案用不上 | 旧版本收件侧只回 `ok:false` 且无 `why`，解成 `None` → 发送侧仍是合并文案。这是兼容窗口的必然，也正是那条文案必须留着的原因 | 与下一行同一条腿：载体重编 + 全圈子升级 |
| **本轮没有任何载体重编** | 三枚 Oct-21 载体（Android debug/release APK、桌面 `.app`）里躺着的是 U140，**既没有 U141 也没有 U145**。形状同 §15.4：手机侧腿（#286）仍环境阻塞（`adb devices` 设备数全程 0），桌面重启腿仍未跑 | 「手机上/桌面上已修」这句要等下一次合法重编 + 装机腿；在那之前 U145 的可证面只到 workspace 门 |
| 两条臂的理由命名空间不一致 | 局域网臂 `AckWhy` 是 snake_case 三档，覆盖层 `ShareToken` 是 kebab-case 十档；语义能对上（`corrupt`↔`checksum`、`storage`↔`storage-io`、`interrupted`↔`idle-timeout`），字面与档数都不一致 | 统一要么动覆盖层线上字节（一次跨版本兼容改动），要么在 app 层合一张表（多一层只为两臂同时消费时才值得）。两臂现在各只有自己的消费者，本轮不动，先记着 |

---

## 18. M4z：U144 收口——载体新鲜度换到文案面做字节判据，release 与桌面第一次有了能判红的载体断言

§15.4 那行 U144 是这一档的起点：断言 4 只在 debug 门上成立——release 自 `6a6d138` 起符号剥光（同一条
判据恒红），桌面 `.app` 连 `durability` 这个词族都取不出（恒 0）。于是那两枚载体的「包里封的是不是
这批字节」只剩**编译事件 + 尺寸/mtime/sha 并排**这一种不能判红的形状。本轮不是再去找一枚更隐蔽的符号，
而是**换判据的面**：从符号面换到文案面。

**没有 spec**（同 §16/§17 口径）：改的是三扇门 + 一枚新的共享判据文件，**产品 Rust 代码一行没动**。

### 18.0 换面：文案常量为什么能穿过 strip

Rust 的 `&'static str` 编译成 `__cstring` / `.rodata` 里的**裸 UTF-8 字面量**——`strip` 剥的是符号表，
不动这些数据段。所以 `crates/app/src/lan/direct.rs:32` 与 `:35` 那两条用户可见文案，在三枚载体里都是
可以直接按字节数出来的原文。

这条面**不是本轮才发现的**：§7.5 已经为它登记过一次口径更正（中文常量不能用 `strings -a | grep -cF` 数，
`strings` 只吐可打印 ASCII ⇒ 两边恒 0，那是「不可证伪的绿」）。本轮用的是同一条更正的另一半——
既然字节就在产物里，就直接按字节读文件数它：`LC_ALL=C grep -aFc` 不吃 locale、按字节找那串 UTF-8，
实测三枚载体都能取（读数在 §18.1、§18.3）。三个面的形状差别值得并排记一次：

| 探针面 | debug `.so` | release `.so`（已 strip） | 桌面 Mach-O | 能不能当门里的判据 |
| --- | --- | --- | --- | --- |
| `nm` 符号名（§15.2 断言 4） | 取得到（1 / 3） | **取不到**（恒红） | **本族就没有**（恒 0） | 只能上一扇门 |
| `strings -a \| grep -cF` 中文 | 恒 0 | 恒 0 | 恒 0 | 不能——不可证伪 |
| `LC_ALL=C grep -aF` 文案字面量 | 1 | 1 | 1 | 三门共用一份 |

### 18.1 判据本体：两条串、四条出口，各实跑一遍

单源在 `scripts/common/carrier_fingerprint.sh`，三个消费者（debug 门、release 门、桌面门）——同一条理由
按 spec §6.2 说过很多次：**两处各写一遍必然漂**。两条串各判一件事：

| 串 | 出自 | 什么时候进的产品 | 判的是 |
| --- | --- | --- | --- |
| `FP_ANCHOR` = `对方拒绝接收` | `direct.rs:32`（`DIRECT_DECLINED`） | `a10d9e5`（M5-T5）起就在 | 取面这条路**通不通** |
| `FP_BATCH` = `文件在传输途中损坏` | `direct.rs:35`（`DIRECT_CORRUPT`） | 只有 `3fee26c`（M4y / U145）引入 | 这枚载体**早不早于本批** |

两条串的来历各用 `git log -S` 取了一次数：前者三条 commit（`3fee26c` 只动了它周围）、后者只有 `3fee26c`
一条。**这个方向不能反**——锚点若也是本批新增，就恒绿；本批串若上一批就有，就恒绿。
`FP_BATCH` 是一条**单调的新鲜度地板**：后来的批次只要不动用户可见文案就不必换串，一旦动了就得换这一格。

四条出口都在本轮实跑过（不是读代码推的）：

| 打在哪 | 锚点 | 本批 | 走的那条出口 | 读数 |
| --- | --- | --- | --- | --- |
| 不存在的路径 | — | — | 「判据没有载体」 | `exit=1` |
| 零字节文件 | — | — | 「判据没有载体」 | `exit=1` |
| 一个真二进制、但不载这条文案（`/bin/ls`） | **0** | 0 | 「这是**取面失败**」 | `exit=1` |
| 本批 release `.so`（30,161,992 B） | 1 | 1 | 全绿 | `exit=0` |

第三条是这轮设计里最容易省掉、也最该留下的一格：**锚点为 0 时报的是探针不通，不是载体旧**。
把这两件事合成一句，门就会在换平台、换工具链、或路径写错的时候冤枉产物——§15.2 那枚符号探针在
release 上恒红就是同一族坑的另一张脸。

### 18.2 重编前：三枚载体都在这条判据上判红

判据时刻仍是 M4y 那发文案 commit（`3fee26c`，2026-10-21）。重编前三枚载体各打一发，取的都是**包内 /
待封那份**：

| 载体（重编前） | 锚点 | 本批 | 出口 |
| --- | --- | --- | --- |
| 桌面 `Contents/MacOS/oschat` | 1 | **0** | `exit=1` RED |
| debug `libapp.so`（target） | 1 | **0** | `exit=1` RED |
| release `libapp.so`（target） | 1 | **0** | `exit=1` RED |

锚点 1 说明取面是通的，本批 0 说明这枚字节早于 `3fee26c`。**这一格就是 §15.4 U144 说「没有能判红的
产物级判据」的那一格**——现在 release 与桌面都能判红了。同一轮里 release 门 ④ 走真实门路径复现了一次：
JNI 22 绿、`/index.html` 6 绿、载体指纹 1/0 → `gate-exit=1`。

上面那三枚旧字节已被重编覆盖，所以 §18.4 之后这条 RED 在盘上不可再复现；本轮另做了一发**单变量复现**，
它比拿一份旧 APK 更干净，且现在随时可跑：

> 把当批 release `.so` 复制一份，只把那条 27 字节的 `FP_BATCH` 文案**原地等长**替换成另一句中文字
> （`cmp -l` = 25 字节差异，文件长度 30,161,992 B 一字不动），塞进一个合成 APK 的
> `lib/arm64-v8a/libapp.so`，跑真实的 `scripts/m3/apk_payload_checks.sh`：
> **JNI=22 绿、`/index.html`=6 绿、载体指纹 锚点=1 / 本批=0 → `gate-exit=1`**。

这一发演的正是 U142 那一族形状（「target 新、包里旧」）：另外两条断言全绿救不了它，只有文案面判得下来。

### 18.3 三枚载体各一次合法重编（三门全绿读数）

三枚串行跑（不并行：三门抢同一个 cargo target 目录与 Gradle daemon），各自门 exit 0。

| 载体 | 门 | 出口 | 重编后字节 | 载体指纹 | 与 §15.1 差 |
| --- | --- | --- | --- | --- | --- |
| debug APK | `scripts/m3/android_apk.sh` | 五步全绿 `M3 APK GATE PASS` | APK 1,290,853,436 B / `Oct 21 11:44:16`；`.so` 652,782,008 B / 11:44:08 | 1 / 1 | APK **+77,776 B** |
| release APK | `scripts/m3/android_apk_release.sh` | 六步全绿 `M3c RELEASE GATE PASS` | APK 31,909,990 B / 11:49:06；`.so` 30,161,992 B / 11:49:04 | 1 / 1 | APK **+11,264 B** |
| 桌面 `.app` | `scripts/m4/desktop_bundle.sh` | 六步全绿 `M4g DESKTOP BUNDLE GATE PASS` | 可执行 32,183,296 B / 11:57:33；`.app` 30.86 MiB；dmg 13M | ⑤ 1/1、⑥ 1/1 | 可执行 **+16,592 B** |

七格细节，都别读成套话：
- **两条 Android 门都验到包内那份 == `target/` 那份同 sha**（debug `90fce2dd…`、release `583d0552…`），
  判的还是包里那份字节，不是散装 cdylib——这是 M3b 登记缺陷 ① 定下的口径，本轮没动。
- **旧判据没被新判据顶掉**：debug 门 ④ 的 durability 符号断言读数仍 `sync_file=1 sync_dir_of=3`，
  与 §15.2 修后那格逐字同；两条判据现在同一扇门上并存。
- release 侧签名与 R8 照旧：`apksigner` 指纹 == fixture（同为 `ce61cf57…`，逐字相等）、
  `mapping.txt` 13,275,808 B、JNI 22、`/index.html` 6。
- 桌面侧结构断言同读：identifier `com.oschat.app`、`CFBundleExecutable=oschat`、图标 `icon.icns`
  173,512 B（mtime 仍是 `Oct 19 10:40:52`，本轮没重生成）、scheme 命中 1、文档类型 Alternate 命中 1、
  内嵌 assets 命中 6；codesign 身份 `adhoc,linker-signed`（`Identifier=app-bf4ad286f033a336`，分发要
  Developer ID + notarize，那一档仍不在范围内）；`127.0.0.1:1420` 字面量命中 **1**（只抄，非 U107 判据）。
- 三枚都**变大**，方向一致（+77,776 / +11,264 / +16,592）——这批装进去的是 U141 + U145 的代码。
  release 没有再出现 §15.1 那发 −27M 的跳变，因为 `strip=true` 早在 `6a6d138` 之后那一发就装车了，
  这次两侧都已经是瘦的。
- 桌面腿前端读数：`vite build` ✓ built in 65ms / 60ms（两站），js 122.82 kB / gzip 43.00 kB、
  css 16.19 kB / 4.32 kB、html 0.39 kB / 0.26 kB，`GZIP_TOTAL=46985` < 204800；release 编译 `3m 37s`。
- **`adb devices` 设备数仍为 0**（本轮收尾又取了一次）：三枚载体都带上了 U141 + U145 的字节，
  但**没有一枚装机**。

### 18.4 最终字节上的门复量

| 门 | 读数 |
| --- | --- |
| `cargo test --workspace` | `exit 0`，35 个 `test result:` 块加总 **342 passed / 0 failed**，`^warning` 行 **0**。与 §17.4 同数不是抄来的：**本轮没有 `.rs` 改动**，两个数不同才需要解释；这一发跑的是写完本节正文之后的最终字节，`archive_hygiene` 那 5 条读的就是这一版台账 |
| `cargo clippy --workspace --all-targets -- -D warnings` | `exit 0`，日志**全文只有 1 行**（`Finished dev profile … in 0.45s`）、`Checking` **0 条**——整轮命中缓存。缓存命中本身就是「Rust 字节自 §17.4 那一发之后一字未动」的读数；**不写成「全部 crate 重新检过」** |
| `scripts/m5/lan_e2e.sh`、`scripts/m2/integration_local.sh` | **本轮未复量**。理由同 §17.4 那一行反过来用：本轮没有 `.rs` 改动，那两扇门判的是 workspace 字节 + 跑起来的形状，它们上次全绿（§17.4）对的就是这批 Rust 字节。本轮真正新增的证据是**三扇载体门各跑了一发全绿**（§18.3）+ 判据四条出口实跑（§18.1），比复量那两道离线门更强 |

### 18.5 本节改判与登记的边界

| 一格 | 现状 | 何时结 |
| --- | --- | --- |
| §15.4 **U144**（改判：**半结**） | 那句「release 与桌面没有能判红的产物级判据」不再成立：文案面在 strip 之后仍可取，三枚载体各判过红与绿（§18.2 / §18.3），且判据单源上三门。U144 剩下的那半截是地板的性质——**它只在一批动了用户可见文案时才前进**：连着几批不动文案，`FP_BATCH` 不变，门就只守「不早于上一次文案改动」这一条下界 | 若要把地板变成「每批必进」，得给每批找一个非文案的稳定字节差（那基本等于回到符号面，而符号面 release 恒红）。**裁决已下：认这条下界**，口径写在 §1 判定工具那节末尾；真出现「载体旧但三门全绿」的读数时，说明这条下界不够，那时再开这一格 |
| §16.5 / §17.5「本轮没有任何载体重编」（**结案半截**） | 重编那半截已结：三枚盘上载体各一发合法重编、三门全绿、包内字节经文案面判过，U141 + U145 现在**在盘上**。**未结的是装机 / 重启腿**：`adb devices` 仍 0（#286 整档待跑），桌面在跑的那个实例仍是重编前起的（本轮未擅自退掉用户的 app） | **2026-10-21 装机腿已结**（§19：debug APK 已装、`lastUpdateTime` 变今天、四格在无对端的前提下判过）；**桌面重启腿仍未结**——在跑的仍是 10-20 18:40 那一发，且 U127–U131 要的桌面侧两行是 `info!`（§8.0 前置 2），换 `.app` 不够、得另起 debug 那一发 |
| 改文案会把门判红 | 这是特性不是 bug：若有人改了 `DIRECT_CORRUPT` 的字面而没换 `FP_BATCH`，release / 桌面 / debug 三扇门同时红，报的是「载体里没有本批文案」。那一次红要求做一次决定——要么把新串写进判据，要么承认这条文案不该动 | 每次动用户可见文案的那一档，顺手换 `FP_BATCH` 并记一行「为什么这条串代表这一批」 |
| 新判据没有独立单测 | 四条出口是本轮手工实跑的（§18.1 那张表）。仓里的先例是 `.mjs` 判据配 node 单测（`crates/app/ui/test/*.test.js`），**shell 判据一直没有这层**；这条判据能不能判红，目前靠 §18.2 那发等长变异复现（可随时重跑）撑着 | 若再有 shell 判据要长期守着，值得给 `scripts/` 立一门离线自测；本轮不开这个面 |
| 编号「断言 5」在两扇门里不是同一个序列 | 共用文件里那条叫断言 5，是为了避开 `android_apk.sh` 自己已有的断言 3（权限集 / service / intent-filter）与断言 4（durability 符号面）。**注意 release 门里的「断言 3 / 断言 4」是 spec §6.2 的条目号**（签名指纹、两份 manifest 都要指名），与门内序号撞名——读的时候别当成同一条轴 | 三门若合并成一份判据清单再统一理号；现在动它只是 churn，且改注释里的 spec 引用会断掉溯源 |
| 两条臂的理由命名空间不一致 | 从 §17.5 带过来，本轮未动（本轮没碰 Rust） | 同 §17.5 那一行 |

## 19. M4i-C 装机腿 + 无对端也能判的那四格——顺带把 `no-overlay-route` 钉回夹具态，不是代码缺陷

设备 14:37 接上（华为 CDY-AN00，配对名 `dev-1`；adb 序列号这类硬件 ID 不进档）。本轮**没有 `.rs` 改动**，只做装机与真机读数，
所以 §18.4 那两扇门不需要重跑（它们判的最终字节这一发一字未动）。

### 19.0 载体身份（装机腿，§8.0 前置 1 结掉）

- 装的是 §18.3 那一发 debug APK：盘上文件 sha256 前 8 **`1e238ef4`**、`1290853436` 字节、构建时间 10-21 11:44。
- `adb install -r -t -g` → `Success`；`dumpsys package com.oschat.app` 的 `lastUpdateTime=2026-10-21 14:37:28`
  ⇒ §8.0 前置 1 那条「`lastUpdateTime` 变今天」成立（10-20 那一发 `874fb237` 已被覆盖）。
- 外网前置（§8.0 前置 3）**本轮没有做也过得去**：没开热点，两端各自对 hub 有真连接——
  手机 `ss -tn` 有一条到 `47.98.111.161:443` 的 ESTABLISHED（另有一条卡在 `SYN-SENT` 的 `:11010`，
  即 Karing/家用 Wi-Fi 那侧非 443 出不了门，与 §11 那条口径一致），Mac `lsof -nP -iTCP` 同一条 `:443` 也在。
  ⇒ 「手机这轮不在网里」这句旧登记**作废**，阻塞项换了（§19.2）。

### 19.1 逐格读数（四格判了，两格改判）

| 格 | 判定 | 这一发的读数 |
| --- | --- | --- |
| U121 挂载 | **PASS（新载体复量）** | `Page.reload` + 6s 后 `rootChildren=1`、`typeof window.__oschatShare`='function' |
| U122 入圈与在线态 | **改判：待跑（夹具不成立）** | 两条「连上圈子」文案零命中、顶栏「圈子在线」在场，但 `在线 0/0` 且环上唯一一枚是 `dev-node lan offline friend` ⇒ 这正是本格判据自己规定的「ring 空、要分开记」那一站，所以判不了而不是判红 |
| U123 / U124 收发两格 | **仍不结，阻塞项换了** | 旧根因（Wi-Fi 封 TCP）已不成立（§19.0）；现在缺的是**同一圈里的对端**，与 U122 同一条 |
| U125 分享弹层 | **PASS（两腿各一发）** | 冷：scrim=1 panel=1 哨兵在场 按钮 `["取消"]`；热：`delivered to currently running top-most instance`、scrim=1 panel=1、新哨兵在场**且旧哨兵已从 DOM 消失**；logcat 两条 `oschat-share: share intake files=0 bytes=0`（pid 9839） |
| U126 桌面专属入口 | **PASS（手机半截复量）** | 齿轮点开 `.overlay.panel`=1，行是 显示名/主机名/虚 IP/匹配码(脱敏)/版本，「开机自启」计数 **0**；对照组的取法本轮更正为 **AX 面 U105 那一发 + `node --test` 50/0**，桌面 DOM 级在场仍归 U136 |
| U133 Android CSP | **PASS（首次判定）** | 见 §9 那格正文：挂载 + 外链样式生效 + 零 violation，且**同一发连接里用两发自造 violation 证明事件通道能作证**；静态面 `libapp.so` 里那条策略串命中 1 |
| U127–U131 C1 门 | **仍待跑** | 需要「一个能踢人的圈主 + 一个在线受害者」，本轮装完就撞在夹具上；另外 §8.0 前置 2（桌面 debug 构建）本轮也没满足——桌面在跑的是 10-20 18:40 的 **release** `.app`（pid 81704） |

### 19.2 `no-overlay-route` + `在线 0/0` 的根因：两端各自在一个圈里（四步，全是本轮现跑）

这一步值得单独写，因为这俩读数凑在一起**长得完全像缺陷**（手机每 ~20s 打一次 `NoOverlayRoute`，
看起来像装配或路由出了问题），而真实原因是**服务端上根本只有一个设备在圈里**。

1. **界面半截**：CDP `body.innerText` = `在线 0/0`；`[class*=dev-node]` 只有一枚，class `dev-node lan offline friend`
   （局域网好友、离线）。圈友 0 不是被过滤掉了——`peers_dto`（[crates/app/src/dto.rs:59](../../crates/app/src/dto.rs#L59)）
   把每一行都映射出去、只排序不筛，所以 `0/0` 说的是 `engine.peers()` 这个数组**本来就是空的**。
2. **日志半截**：`logcat` 里手机在**反复拨号** `dial dev-2: unreachable: no-overlay-route` / `dial dev-3: …`，
   两条 `osnet::error: dataplane upstream error: NoOverlayRoute`。⇒ roster 里确实有 dev-2 / dev-3 这两行，
   但它们**不在 overlay 上**（设备早就不在了，行还留在服务端）。
3. **盘上半截**（只取键、逐键加盐哈希，整份没看过也没落档）：
   `hostname` 与 `virtual_ipv4` 两端**同**（都是 `dev-1` / `10.77.0.2`），
   而 `network_name` 与 `secret` 两端**异**（加盐哈希前缀：手机圈 `1cc8fb06`、Mac 圈 `bcfeaac1`）。
   ⇒ 这一轮**任何按 hostname 或虚 IP 的读数都不带区分力**，只有 network_name/secret 能分开两端。
4. **服务端半截**（`intro.sqlite` 以 `mode=ro` 打开、只 SELECT，圈名一律换成同一个当日盐的哈希前缀）：
   共 11 个圈、26 行 devices。与本会话有关的两条是——
   `1cc8fb06`：`roster_v=9 code_state=active`，成员 `dev-1 华为手机`（seen 10-21 07:07 UTC，就是当下的心跳）、
   `dev-2 probe-mac`（seen **10-19 04:38**）、`dev-3 probe-mac`（seen **10-19 07:17**）；
   `bcfeaac1`：`roster_v=1 code_state=active`，成员只有 `dev-1 mac-host`（seen 10-21 07:07）。
   ⇒ 两端**各自是自己圈里的独苗**，且**两端的心跳/轮询都是活的**（seen 就在几分钟内）。
   手机那圈里那两行 `probe-mac` 是 10-19 两轮探针留下的**幽灵行**，正是第 2 步那两条拨号的目标。

**结论**：`no-overlay-route` 在这里是**正确行为**——roster 说有你就要拨，拨不通就照实说；
`在线 0/0` 也是**正确读数**——overlay 上确实没有别的成员。两件事合起来把 U122/U123/U124/U127–U131
一起挡在了**夹具态**上，而不是挡在代码上。这一格按本档口径记 **待跑（≠ PASS ≠ FAIL）**。

顺带一条**必须留下的告警**：那两个幽灵行使手机所在圈永远有两条拨不通的行。
若走「Mac 加入手机那个圈」这条路，环上一开始就会挂着两枚离线节点，U122 的判据（「环上能看到另一台设备节点」）
仍会满足，但 U128 那条「banner 出现」的等待窗口里会混进无关的 `dial dev-N unreachable` 日志——
**读数时要把幽灵行的拨号噪声与受害者分开**，否则会把夹具的脏当成产品的红。

### 19.3 收圈这一步为什么不自己动手，以及两条可选路

要把 U122/U123/U124 与 U127–U131 跑起来，必须让两端进同一个圈。这需要**在用户的两台真设备上做退圈 + 入圈**，
而本档 §8.0 与 §18.5 已经把桌面重启写成要授权的一件事；退圈还有一层不可逆：
owner 退圈是**整圈删除**（`crates/intro-svc/src/db.rs:138` 那段口径：owner 退圈删 devices + circles），
烧掉的匹配码是一次性的（`code_state` 兑换即 `used`）。所以本轮**只登记、不代做**，两条路各写清代价：

| 路 | 做法 | 代价 / 后果 |
| --- | --- | --- |
| A：Mac 进手机的圈 | 手机（圈主）现刷一发匹配码 → Mac 先退自己的圈（`bcfeaac1` 整圈删）→ 输码入圈 | 手机那圈**保留**，但环上带两枚 10-19 的 `probe-mac` 幽灵（见 §19.2 告警）；Mac 这一发把 `dev-1 mac-host` 的行连同它自己的圈一起删掉 |
| B：手机进 Mac 的圈 | 手机先退自己的圈（`1cc8fb06` 是圈主 ⇒ **整圈删**，含那两行幽灵）→ Mac 刷一发匹配码 → 手机输码入圈 | 得到的圈**干净**（只有 mac-host + 华为手机）；代价是手机那个 roster_v=9 的圈和它的历史行没了——圈里没有消息数据（消息在各端本地 sqlite），删的是服务端名单 |

两条路之外还有一件共同前置：**桌面得换到 debug 那一发**才能读 U129/U130 要的 `info!` 两行
（`supervisor.rs:204` / `:562`；§8.0 前置 2 已写明 release 结构性跑不了）。
U127/U128 与 U131 在 release 上仍可跑，但那样这五格会**裂成两批读数**，不如一批跑完。

### 19.4 本轮踩出来的四条取证口径（下次别再踩）

1. **隐式 SEND 在这台华为上会被别的 App 抢走**：`am start -f 0x10000000 -a android.intent.action.SEND …`
   实测把 `com.tencent.mm/…SimpleLoginUI` 顶到前台、oschat 侧 `.scrim--share`=0——那是**假红**。
   这一格的 intent 必须**指名组件**：`am start -n com.oschat.app/.MainActivity -a android.intent.action.SEND
   -t 'text/plain' -e android.intent.extra.TEXT '<哨兵>'`。
2. **`Network.responseReceived` 在这台 WebView 上 0 条**（含 `Page.reload` 那一趟），
   所以「这条 CSP 头在不在」走不了响应头面；能取值的是**violation 文本里被浏览器原样引用的策略串**
   （`connect-src 'self' ipc: http://ipc.localhost` 这两格是 M4m 收紧后才有的形状），静态面另有一发 `grep -aoF`。
3. **「零 violation」必须配正控制**：`Log`/`Runtime` 两条事件流读到 0 有两种成因——真没有、或通道根本没接上。
   本轮的自造违规（注入 `<style>` 与一条跨源 `fetch`）在同一发连接里打出 3 条 `Log.entryAdded`，
   才让那个 0 成了判据。**顺手还量到两面差异**：`<style>` 被拦（computed 停在 200px）而
   `el.style.setProperty` 放行（333px）——界面自己的样式写路正是后者，所以这条头拦不到产品要用的路。
4. **`run-as` 的手机配置在 `./oschat.toml`，不在 `./files/`**：本轮第一发按 `files/oschat.toml` 去 cat，
   `files/` 里只有 `profileInstalled` ⇒ cat 的是**空输入**，哈希两端一样、差点把「两端同圈」当成结论。
   改 `run-as com.oschat.app find . -maxdepth 3 -name oschat.toml` 先定位，再逐键取值做等值比对。

---

## 20. M4i-F 夹具收圈（路径 C）+ 桌面 debug 腿：U122–U124 三格结、C1 五格全结

日期 2026-10-21（接 §19 同一台设备、同一发手机载体）。§19 欠的两件前置——「一个能踢人的圈主 + 在线受害者」
与「桌面 debug 构建」——本轮补齐，八格当场判完。**没有 `.rs`/`.vue` 改动**，所以 §18.4 那两扇最终字节门未重跑。

### 20.0 两发载体身份

- 手机：**沿用 §19.0 那一发**，debug APK sha256 前 8 `1e238ef4`、`lastUpdateTime=2026-10-21 14:37:28`。
  本轮没有重编 APK（§18.3 之后前端与 Kotlin 一字未动），所以 U121–U126 的复量与首跑都落在这同一份字节上。
- 桌面：**新编 debug bundle**，`target/debug/bundle/macos/oschat.app/Contents/MacOS/oschat`
  sha256 前 8 `9386852e`、164,301,880 B、mtime 15:51:55。
  **release 那份没被动过**：`target/release/bundle/macos/…/oschat` mtime 仍是 11:57:33。
  这一条要在档，因为 §8.0 前置 2 要的是「info! 取得到的那份」，不是「把 release 换掉」：
  debug 与 release 落在各自的 `bundle/macos` 下、二进制同名，**`open` 必须给全路径**。
  本轮跑之前桌面上活着的是 10-20 那发 release（pid 81704，按授权退出），
  新起的 debug 是 pid 43113——两份顶栏文案一模一样，**只有日志面能分辨哪一份在作证**。

### 20.1 夹具怎么搭起来的（路径 C，用户裁决的那一条）

owner 退圈 = 整圈删除，且匹配码一次性——所以这一串每一步都不可回退，按序记：

1. 手机（当时是旧圈的圈主）设置浮层 →「退出圈子」⇒ 服务端整圈删除。
   **本轮没有在退圈那一刻单独 `run-as` 复量手机侧文件在不在**（手机下一步就是创建新圈，
   会重新写 `oschat.toml`），所以这里只登记服务端那一侧的效果；
   本地文件被删这一截的**实测证据在桌面那一发**（U130，member 自愿退圈，见 §8.2）。
2. 手机「创建圈子」⇒ 新圈 networkName **`oschat-62c0d76d`**，圈主 = 手机，
   名单干净（**没有** §19.2 那两枚幽灵设备，这正是选路径 C 的理由：绕开幽灵而不是去清幽灵）。
3. 手机刷新出的 6 位匹配码**不落档**（活的凭证），只在桌面入圈表单里输入一次；
   桌面 hostname 服务端分配为 **`dev-2`**、显示名 `mac-host`，手机是 `dev-1`。
4. 两端各自对 hub 有一条 `:443` ESTABLISHED（§19.0 那条 `SYN-SENT` 的 `:11010` 不影响判据，
   走的是 wss 那条腿）。⇒ 顶栏「在线 1/1」、环上两枚节点，**夹具成立**，八格才有得跑。

### 20.2 逐格结果（正文读数在 §8.1 / §8.2，这里只给结论与时刻）

| 格 | 判定 | 关键读数 |
| --- | --- | --- |
| U122 入圈与在线态 | **PASS（夹具复量）** | 两条「连上圈子」文案 0 命中、顶栏「圈子在线」1、`.dev-node` 两枚（`circle active` 那枚带 `mac-host 26ms` 标签，另一枚 `lan offline friend`）、桌面 `在线 1/1` |
| U123 文本收发（双向） | **PASS** | `m4i-u123-p2d` / `m4i-u123-d2p` 两发各自发送侧 chip 到已送达；logcat 四个 tag 里「失败：」0 命中 |
| U124 文件收发（多选 + 反向） | **PASS** | 手机一次选两枚 ⇒ 桌面两条独立已送达、各自「另存到…」；反向腿 20 B 手机「存到手机」→「已存到系统「下载」」（`platform.rs:25` 那一档） |
| U127 踢人成事 | **PASS** | 16:22:19 点击 ⇒ 手机 `.dev-node` 从 2 掉到 1，被踢那枚当场消失；`notice` 零命中；**没有确认步骤**（原文那两个字作废） |
| U128 被踢方发现 | **PASS** | kick 16:22:19 → 下一次 poll 撞 401 在 16:22:24.016（这一发的间隔是 5s，不是保证）→ `circle:kicked` .024（**401 到发射 8ms**）→ `circle:changed` .040；横幅整句在 AX 面 16:23:01 读到 |
| U129 盘上标撤销 | **PASS（静态 + 重启两半）** | `revoked = true` 1 命中、`oschat.toml` 369 B 仍在；`:559`=0、`:563`=0；第二轮踢后重启 pid 74079，`:205` 那句 1 命中，且整份 stdout 仅 3 行、overlay 那一段一行没有（LAN 发现那条 error 49 属另一平面） |
| U130 主动退圈不发横幅 | **PASS** | 16:28:46 退圈 ⇒ 顶栏「未加入圈子」、「你已被移出圈子」0 命中；`:563` 0 命中（判据自己说不算红）；副发现：**member 自愿退圈会删本地 `oschat.toml`** |
| U131 重新入圈清位 | **PASS（同一实例、未 ack）** | 16:25:57 入圈 ⇒ 横幅 0 命中、顶栏「圈子在线」+`在线 1/1`、`m4i-u131-d2p`/`m4i-u131-p2d2` 双向通 |

两枚新缺陷按「验收缺陷可登记不阻塞收尾」登在 §8.2 末尾（踢后页眉掉名与 RTT；`send/` 修剪残留 419 MB），
**不折算成上面任何一格的 FAIL**。

### 20.3 为什么跑的是 127→128→129静态→131→130→129重启，不是编号顺序

C1 这五格共用**一个桌面实例和一串盘上状态**，编号顺序会把两格判据自己吃掉：

- **U131 的「清位」必须在同一实例里、且不先 ack 横幅**。若照编号先跑 U130（退圈）或先点「我知道了」，
  `kicked` 位就已经被别的路径清了，再入圈时 `state.js:73` 那一支根本没参与 ⇒ 平凡真，这一格不再能证伪。
- **U129 的重启腿会洗掉 state**，所以不能排在 U131 之前；而 U130 会把 `oschat.toml` 删掉，
  删了以后 U129 的 `:205`（读盘上 revoked 位）就无从读起。⇒ 重启腿挪到**第二次入圈 + 第二次踢出**之后单独跑，
  多出来的这一发成本（一次入圈一次踢）是**为了同时保住 U129 的动态半截和 U131 的非平凡性**，不是重复取证。
- U129 的静态读数必须在重新入圈之前：入圈会把凭证文件重写，`revoked` 位那时已经不是「被踢留下的那一位」了。

### 20.4 本轮踩出来的取证口径（桌面 AX 面为主，下次别再踩）

1. **桌面 WKWebView 没有 CDP** ⇒ 一切文案只能走 AX 树（`m4g_ui fields`），
   不要在这条腿上找 DOM 面；手机侧才有 CDP，且表达式必须 es2018。
2. **NSOpenPanel 的 `Cmd+Shift+G` + 全路径不可靠**：本轮两发都停在 `/Applications` 不动。
   可行的取法是点侧栏目录 → 点文件行 → **重新 dump 一次索引** → `AXPress`「Open」。
   重新 dump 是必需的：选中文件后信息栏会插入一整段，元素索引整体**后移 14**，照旧索引点会打到别处。
3. **`AXPress` 打在非 button 角色上返回 -25206**：侧栏那行是 `AXStaticText`，只能用 CGEvent 点中心
   （`m4i_click`）。同一发里 `press 108` 打到 `AXTextField desc='tag editor'` 就是这个坑。
4. **径向节点不进 AX 树 ⇒ 抽屉只能键盘开**：`ArrowRight` + `Return`（`Scene.vue:44` 与 `:114-122` 的键盘导航）。
   为了这一条给 `/tmp/m4i_key.swift` 加了 `key` 模式（right/left/down/up/return/esc/tab → 虚拟键码）再 `swiftc -O`。
5. **CDP 表达式里塞中文或 shell 插值不可靠**：`/匹配码/` 这类中文正则在同一发里返回过 `NaN count=none`，
   拼 `"t+"+'"$i"'` 得到 3 条 `SyntaxError`。可行做法：`document.body.innerText` 原样 dump 到文件，
   本地 `grep -o … | wc -l` 计数——判据不变，取数面换到本地。
6. **`button.gear` 是开关不是入口**：手机上多点一发会把已经打开的浮层关掉，
   后续 `querySelectorAll` 打在 null 上。点之前先读一次浮层在不在场。
7. **本轮违反过一条既有约束（认下来）**：为了列窗口跑了一发
   `osascript -e 'tell application "System Events" …'`，而这条机器上的口径是「不要用 System Events，
   它会毒化 AX 会话」。本轮后续 AX 读没坏、也只跑了这一发，但**下次不要以任何理由再碰**；
   列窗口改用 `m4i_frames`（自己的 CGWindowList 探针）。

### 20.5 载体被换这件事，对 U135/U136 的影响（别让 debug 读数结掉 release 的格）

§10.3/§10.4 那两格（未入网屏里的版本行、开机自启那一行）原文是**对着 18:38:25 那份 release `.app`** 写的，
取法还要求 `open -n --env OSCHAT_DATA_DIR=<临时>` 起一发干净的未入网进程。本轮结束态确实读到了
「版本 0.2.0」与「开机自启 / 已关闭 / 开启」那一行，但那是 **debug bundle、且是带 revoked 凭证的未入网态**，
两个条件和原格都不符 ⇒ 这两格**仍不结**，U135/U136 保持「环境阻塞（≠PASS≠FAIL）」，
等下一次合法重编 release `.app` 之后按 §10.3 原取法跑。

### 20.6 卫生（本轮实际守住的三条）

匹配码只输入、一次都没写进档或日志；盘上配置只 `grep -aoE '^[a-z_]+'` 点键名，没有整份 cat；
上游 WARN（会 Debug-print `NetworkIdentity`）原文一律没抄，`/tmp/m4i_c_desktop.log` 与
`/tmp/m4i_u129_restart.log` 都留在 `/tmp`、不进仓。

### 20.7 收尾状态（下次接手从这里起）

手机是 `oschat-62c0d76d` 的圈主、成员 **0**（桌面那一枚被踢掉了）、设置浮层留在打开态；
桌面 pid 74079（debug bundle）顶栏「未加入圈子」，盘上 `oschat.toml` 带着 `revoked = true` 在位；
后台 `adb logcat -v time`（pid 41807）本轮收尾已停。
M4i 这一档剩下的开放格只有 **U135 / U136**（桌面，环境阻塞）与 §8.3 那两格（不在 U 序列里）。
（本行写完时如此；**同日下午这两格已在 §21 结掉**，接手起点改看 §21.6。）

---

## 21. M4i-G：U135 / U136 在 **release 载体**上结掉——两屏公共尾逐字同，自启那一格配上了盘上产物

日期 2026-10-21 下午，接 §20 同一台 Mac、同一发手机载体。§20.5 判的是「debug 读数不能结 release 的格」，
本轮就按 §10.3 原取法在 release 那一发上重跑一遍，两格都结。**没有 `.rs`/`.vue` 改动**，
所以 §18.4 那两扇最终字节门不重跑；`cargo test -p osnet --test archive_hygiene` 在写完本节后复量。

### 21.0 载体与动过的盘上东西

- 桌面：**release bundle 原封**，`target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`，
  sha256 前 8 **`92467fd6`**、32,183,296 B、mtime **2026-10-21 11:57:33**（就是 §18 表里 M4z-B3 那一发）。
  本轮只起/杀进程，一次都没重编。
- 手机：**沿用 §19.0 / §20.0 那一发 debug APK**（`1e238ef4`），本轮只当对端与匹配码来源，没重装。
- 动过的盘上东西三样：
  1. 桌面默认数据目录 `~/Library/Application Support/oschat/oschat.toml` —— 入圈时整份重写，
     覆盖掉 §20 那两发踢之后带 `revoked = true` 的那一份；覆盖前 `cp -p` 到 `/tmp/m4i_u135_oschat.toml.bak`（369 B）。
  2. `~/Library/LaunchAgents/oschat.plist` —— 按下自启时出现（mtime 17:09）、复位时消失。
  3. 临时目录 `/tmp/oschat-u135-cRqx` —— 未入网腿那一发的数据目录，里面**没有 `oschat.toml`**，
     只有 `blobs data.sqlite data.sqlite-shm data.sqlite-wal lan.json tmp` ⇒ 确实是干净未入网身份。
- **时刻锚点本轮只有三枚绝对值**：默认目录 `data.sqlite` mtime 16:51、`oschat.plist` mtime 17:09、`date` 17:13:09。
  其余步骤只按序记，不补绝对时刻——原因是这一轮没有做到「读数与 `date` 同取」，
  这是取证卫生上该改的一条（[[reference-device-probe-hygiene]] 里那条「STATE 每 5s 反推行号」在桌面面没有等价物，
  那就得当场 `date`），本轮欠着，写在这儿免得下次以为这些时刻存在。

### 21.1 U135 · 两屏公共尾（版本行在位）

| 屏 | 数据目录 | 进程 | 浮层 AX 总条数 | 公共尾五行（逐字） |
| --- | --- | --- | --- | --- |
| 未入网 | `OSCHAT_DATA_DIR=/tmp/oschat-u135-cRqx` | pid 10191 | 21 | `开机自启` / `已关闭` / `BUTTON[开启]` / `版本` / `0.2.0`（索引 14–18） |
| 已入网 | 默认目录（真实配置） | pid 18014，重启后 22476 | 27 | 同样那五行（索引 20–24） |

五行在两屏**逐字相同** ⇒ **U135 PASS**。
两屏总条数天然不等（joined 分支把「名字 + 两枚输入框 + 创建/加入」换成了「显示名/主机名/虚 IP/退出圈子」那批），
所以 §10.3 原文那句「两屏都该有同一行数」**是一句含糊判据，本轮更正为「同一批公共尾行、逐字同」**——
已在 §10.3 正文里就地更正。取数仪器两屏都是 `m4g_ui <pid> fields`（索引化 AX 清单），可一比一对照。

### 21.2 U136 · 自启那一格的完整闭环（按下 → 盘上产物 → 跨重启读回 → 复位）

次序与读数全在**已入网那一屏**（未入网那一屏本轮更早也跑过一次按下/复位，`已关闭`→`已开启`→`已关闭`，两屏都点得动）：

1. 按下前 `ls -l ~/Library/LaunchAgents/oschat.plist` → **No such file or directory**。
2. 点索引 22（`AXButton title='开启'`，frame `(879,536)+(43x22)`）→ 浮层翻成 **`已开启` + 按钮 `关闭`**。
3. `plutil -p ~/Library/LaunchAgents/oschat.plist` → `Label=oschat`、`RunAtLoad=true`、
   `ProgramArguments[0]` 指着**这一发 release bundle**（`…/target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`），
   mtime 17:09 ⇒ 不是按钮回声，`autostart_outcome`（`desktop.rs:99`）那条「读回真值而不是回声」是它自己放行的。
4. **整发进程重启**（`kill -TERM 18014` → `open -n` 同一份 bundle → pid 22476）：顶栏仍是
   `Mac-host 圈子在线` + `oschat-62c0d76d` + `在线 1/1`，重开浮层读 **`已开启`** ⇒
   这就是原格那句「`autostart_state` 下一次进来仍是那个值」。**必须重启进程才算**——
   `store.js:172` 那发 IPC 只在 `start()` 里跑，重开浮层不做第二次读，拿它当读回是自证。
5. 点索引 22（此时是 `关闭`）→ **`已关闭` + 按钮 `开启`**，`ls` 同一枚 plist → **No such file** ⇒
   按 §10.4 那句「点完记得关回去」收，用户的登录项没留在开态。

⇒ **U136 PASS**。顺带这一趟把「入圈凭证跨重启在位」又复量了一发（步骤 4 的顶栏），但那是 §18.4 与 M4v 的地盘，不新开格。

### 21.3 一处人话指错了文件名（登记，不折算成 U136 FAIL）

`crates/app/src/desktop.rs:108` 那条失败文案让用户「看 `~/Library/LaunchAgents/com.oschat.app.plist` 在不在」，
实测系统里落的是 **`oschat.plist`**（`Label` 也是 `oschat`）——tauri-plugin-autostart 认的是
`productName`（`crates/app/tauri.conf.json:3` = `oschat`）而不是 `identifier`（同文件 `:5` = `com.oschat.app`）。
照那句人话去查的人会在目录里看不到那个文件，于是判成「自启没生效」——**指路指错了地方，是文案面缺陷**，
机制面（`autostart_outcome` 读回真值）本轮由 §21.2 步骤 3 自证成立。
修它要重编 `.app`，按「验收缺陷可登记不阻塞收尾」登这一条，挪到下一档一起走。
**⇒ 下一档到了：源码面已改并钉了漂移门，见 §23.1.1；在跑的那发 release `.app` 里这行仍是旧串，要等下一次合法重编才到人眼前。**

### 21.4 本轮新增的桌面取证口径五条

1. **另一发实例在场时，`open -n` 那一发连窗口都不会出现**——M4g 的单实例插件把第二发直接转交给已经在的那一发，
   `ps` 里只会看到旧 pid。所以起临时目录腿之前必须先杀干净（本轮先 `kill -TERM 74079` 才起得来 10191，
   再先杀 10191 才起得来 18014）。
2. **`版本` 与 `开机自启` 那五行挂在设置浮层的公共尾里**：不点顶栏「设置」时 AX 只有顶栏那 5 条
   （`BUTTON[oschat 未加入圈子]` / `oschat` / `刷新名单` / `扫描局域网` / `设置`）。
   这**不是**产物没渲染——本轮第一发就照这个形状误判过一次，两屏（未入网与已入网）都要先点开关再读。
3. **冷启动头几秒 `AXWebArea 不在位` 是常态，不能直接接 §10.3 那次的屏锁结论**：pid 22476 起来后第一发
   `/tmp/m4m_ax_text` 打印「AXWebArea 不在位」，等约 8s、并跑一次 `m4g_ui`（它写 `AXManualAccessibility`）
   就正常读出 12 条。那一次屏锁的判定靠的是 Finder / Chrome 同场对照 + `CGSSessionScreenIsLocked` 直读，
   本轮两者都取到了（屏锁那条 grep **无输出**），所以别再拿「不在位」当屏锁的证据，先重试。
4. **CGEvent 打字进 WKWebView 会被系统自动大写首字母**：往输入框写 `mac-host`，落进去是 **`Mac-host`**。
   这是工具面不是产品缺陷，但顶栏、浮层「显示名」、对端看到的那枚名字都会跟着是带大写那一枚 ⇒
   本轮所有引用显示名的读数一律写 `Mac-host`。
5. **盘上产物的读法分两档**：`oschat.plist` 三格里只有 Label、本地可执行路径与 `RunAtLoad`，没有凭证 ⇒
   可整份 `plutil -p`；`oschat.toml` 里 `secret` 与 token 是明文 ⇒ 仍只点键名 / 只看大小与 mtime，不整份 cat。

### 21.5 卫生（本轮实际守住的）

匹配码刷新一发、只在桌面入圈表单里输入一次，**没有进档、没进日志**（命令回显里那一发是操作必需的，落档一律不写）；
覆盖真实配置前先 `cp -p` 留 /tmp 备份；`~/Library/LaunchAgents` 收尾读回为「没有 oschat 条目」；
临时目录 `/tmp/oschat-u135-cRqx` 里没有 `oschat.toml`，也不进仓。

### 21.6 收尾状态（下次接手从这里起）

**两端现在真在同一个圈里**——这句要在回复里更正一次：§20.7 的结束态是「手机成员 0、桌面带 revoked 未入网」，
本轮开场我回复里那句「两端现在真在同一个圈里」当时并不成立，是 §21.2 步骤 4 之前那次入圈才重新成立的。
现态：手机 `dev-1`（10.77.0.2）是 `oschat-62c0d76d` 圈主、成员 1；桌面 `dev-2`（10.77.0.3）是成员、
显示名 `Mac-host`，pid **22476**（release `92467fd6`）顶栏「Mac-host 圈子在线 / 在线 1/1」；
手机侧看到 `Mac-host 43ms`；手机设置浮层留在打开态；`adb forward tcp:9222` 还挂着（下次用之前先 `--remove-all`，
[[reference-device-probe-hygiene]] 那条「挂着旧 socket 会取出过期 target」）。

⇒ 这条夹具一旦成立，**§5 那份「要第二台设备」的未证边界里，U103（圈子面通知）与 U104（LAN 面通知）第一次具备取法**，
只剩通知授权那一下要人点「允许」（§5 原话：adhoc 产物从没请求过，首次 `show()` 会弹框）；
**这一句下一轮就被证伪了**——那一下永远不会来，见 §22.2；两格的判定与 §21.6 这份收尾的更正一并见 **§22**。
U105 那半截「下次登录真自启」仍要注销/重启登录会话，本轮不做。
**M4i 这一档 U 序列至此只剩 U137**（要上游发新 tag 才能演练，§11.5 登着），加 §8.3 那两格与上面这份 §5 尾巴。

---

## 22. M4i-H 续段（U103 / U104 两格通知）· 2026-10-21 双设备夹具实跑

### 22.0 载体与夹具

* 桌面：**release 载体**，`Contents/MacOS/oschat` **32,183,296 B**、sha256 前 8 **`92467fd6`**、mtime `10-21 11:57:33`
  （就是 §18 表里 M4z-B3 那一发；本轮 `shasum -a 256` + `lsof -p 37315` 复量：在跑的 pid 37315 吃的就是这条路径的这份字节）。
  pid **37315**，ASN `0x0-0xb04b04`；日志 `/tmp/m4i_u103_desktop.log`（本轮复量时 **2349** 行，一直在长）。
* 手机：**debug APK** pid **9839**，`adb forward --list` 复量 `<手机序列号> tcp:9222 localabstract:webview_devtools_remote_9839`
  （沿用本档惯例：设备序列号不落档，见上文 `dev-1` 这个代号；序列号本轮只出现在命令回显里，没有别的用途）。
  forward 的 localabstract 与在跑 pid 同号，能直接接 CDP。
* 圈子：`oschat-62c0d76d`；手机 `dev-1` 圈主、桌面 `dev-2` 显示名 `Mac-host`；手机顶栏读到 `Mac-host · 26–32ms`。
* 取证边界：本轮**全程没写过盘上产物**，也没有第二发实例（U102 那条单实例判据仍然成立）。

### 22.1 U103 圈子面通知 — **PASS（2026-10-21，release 载体）**

判据就是 §5 那两条：**标题=对端显示名**、**正文=「发来了一条消息」**。

读数：手机 17:29:50 在圈子面发了一条形如 `M4I-U103BG` 的文本（桌面此刻在**后台**，前景是 Finder）。
NotificationCenter（pid **534**，`ps -p 534 -o comm` 复认 = `/System/Library/CoreServices/NotificationCenter.app`）
的 AX 树里，从 poll **#12** 到 poll **#24** 连续 **13** 发读到同两行：

```
1 AXStaticText desc='' title='' value='华为手机'
2 AXStaticText desc='' title='' value='发来了一条消息'
```

时间戳从 `17:29:50` 铺到 `17:29:55`（`/tmp/m4i_u103_poll2.log`，共 150 发轮询、339 行）——
**标题那一枚正是对端显示名 `华为手机`，正文那一枚正是文案表里 `MSG_NOTIFY_BODY` 的原字**，两枚判据各自命中。
送达另有一证：手机侧会话里那条的 chip 读回「已送达」（17:43 前后 CDP 再读那一屏，**14 枚 chip 全「已送达」**）。

### 22.2 桌面通知这条路径的机制面五条（全部只读源码，未改任何库）

链路上每一段都读了实现，不是从行为倒推的：

1. 发射：[platform.rs:129-145](../../crates/app/src/platform.rs) 桌面分支算完文案就 `tauri::async_runtime::spawn`，
   里面 `h.notification().builder().title(&title).body(&body).show()`，`Err` 才打
   `tracing::warn!("桌面通知未起来：{e}")`（`:142`）。
2. 文案：[desktop.rs:75-92](../../crates/app/src/desktop.rs) `notify_copy` —— 标题取对端显示名，
   空白时退 `NOTIFY_FALLBACK_SENDER`=「对端设备」（`:71`）；正文按 `kind` 查表，
   `"text"` ⇒ `MSG_NOTIFY_BODY`，`"file"` ⇒ 「发来了文件 <名>」。
3. 插件：`tauri-plugin-notification-2.7.0/src/desktop.rs:121 show(self)` **立刻返回**，真正的投递在
   `:435` 那个 macos 分支里 `let _ = notification.show();`（`:438`）——注意那个 `let _ =`。
   同文件 `:196-206`：`request_permission()` 与 `permission_state()` 在桌面**直接 `Ok(PermissionState::Granted)`**，
   注释自己写明「always resolves to Granted without prompting the user」。
4. 后端选型：`Cargo.lock:4560-4571` 里 `notify-rust 4.18.2` 的依赖有 `mac-notification-sys`、**没有** `mac-usernotifications` ⇒
   `preview-macos-un`（notify-rust `Cargo.toml:67`，opt-in）没被打开，走的是 **NS（`NSUserNotificationCenter`，已废弃）后端**。
   投递点是 `notify-rust-4.18.2/src/macos/nsusernotifications.rs:142 impl Drop for NotificationHandle`
   → `:152 send_mac_notification(...).ok()`，`Options{ asynchronous: true }`。
5. ObjC 层：`mac-notification-sys-0.6.15/objc/notify.m:79 defaultUserNotificationCenter`、`:158 deliverNotification:`、
   `:244-308` 那个 delegate **没实现** `userNotificationCenter:shouldPresent:`
   （`grep -rn shouldPresent` 在 notify-rust 与 mac-notification-sys 两棵树上**零命中**）。

⇒ 三条后果，都是判据面事实，不是环境噪声：

* **§5 那句「首次 `show()` 会先弹系统授权框、那一下要点允许」是错的**——这条路径从不请求授权，那一下永远等不到。
  已把 §5 那一行与 §21.6 那句都就地更正（§22.4 登第 ①）。
* **日志静默不是证据**：投递错误在 `:152` 被 `.ok()` 丢掉、插件侧又被 `let _ =` 丢掉，永远走不到 `platform.rs:142` 那条 warn。
  本机日志里「桌面通知未起来」出现 **0** 次（`grep -c`，2349 行那份），**这一条不能拿来证明通知起来了**，
  证明只能靠横幅本身（§22.1 那份 AX 读数）。
* **应用在前景时不弹横幅**（第 5 条那个缺失的 `shouldPresent:`）。真机用户「正开着 oschat 收消息」= 收不到桌面横幅，
  这是一条**产品面**未证边界，本轮不修（要重编 `.app`），登 §22.4 第 ④。
  另外 `platform.rs:123` 那句注释「notify-rust 的 `show()` 是同步的（macOS 上还要 spawn 一个 helper 进程）」、
  `:126-127` 那句「这一发是本机唯一的记录」**两句都与第 3/4 条读到的实现不符**——登 §22.4 第 ②。

### 22.3 U104 LAN 面通知 — 当轮**环境阻塞（≠PASS ≠FAIL）**；**后由 §25.2 结掉（PASS）**

> **更正（2026-10-22）**：本节四条读数记的是 10-21 那一发的现网状态，当时成立、不作废除；
> 下一档照本节末句那条取法（手机开热点、Mac 连进去）切完之后域就有了，判定与新鲜读数在 **§25**。

这一格要的前置是「**同网段对端发来一个文件**」。四条读数说明前置在现网造不出来：

1. **同 /16，但单播全丢**：Mac `en0` = `10.9.37.191`，手机 `wlan0` = `10.9.36.38/16 brd 10.9.255.255`
   （`ipconfig getifaddr en0` + `adb shell ip -4 addr show wlan0`，17:42 复量）。
   `ping -c 2 -t 5 10.9.36.38` → **2 packets transmitted, 0 packets received, 100.0% packet loss**
   （本轮 17:31 与 17:42:51 两次同读数，另有一发 `3 packets / 100.0%`）。同 AP 客户隔离 ⇒ 广播腿同样过不去。
2. **手机侧看不到 Mac（LAN 面）**：CDP 点 LAN 节点回显 `clicked lan node: Mac class=dev-node lan offline friend`
   （17:43:03），抽屉里是 `Mac（局域网）` + chip `局域网直连` + composer 提示
   **`对方不在局域网里`**（17:43:04 读回）。节点在表里但 `offline friend` ⇒ 互联好友表有、广播发现没有。
3. **桌面侧扫不到手机**：`/tmp/m4i_click 37315 8`（点顶栏「扫描局域网」，回显 `已点击中心 (1163.5,787.0)`）后
   3 s 再读 `m4g_ui 37315 fields`，12 条里圆环节点只有 `华为手机`（圈子面那一枚），
   **没有任何 LAN 源节点**（屏锁之前复量）。
4. **同机替代结构性排除**（这条是本轮把 §2 那句「同机造不出广播域」改判时读出来的）：
   生产腿绑的是**固定**端口 [lan/mod.rs:138-139](../../crates/app/src/lan/mod.rs)
   （`SocketAddr::from((Ipv4Addr::UNSPECIFIED, lan_udp_port()))` / `lan_tcp_port()`），
   只有测试缝收显式 bind；再叠 §2 U102 已证的单实例插件 ⇒ 第二发同机实例既拿不到口、也起不来。
   **拦路的是固定 bind + 单实例，不是广播域。**

⇒ 这一格既不能记 PASS（从没在同广播域弹出过 LAN 文件通知），也不能记 FAIL（三条产品腿谁都没被证伪）。
下一档唯一现成取法：**手机开热点、Mac 连进去** ⇒ 两台落在同一个 AP 下 ⇒ 广播腿才有域可广播。
换的是这台机器的网络，属于本工作树外的副作用，**不在本轮擅自切**；要切先问。
（**后记 2026-10-22**：用户自行切完并告知，这一问已答；跑出来的形状与预期有一条偏差——共享的那个 /24 在热点的
**AP 接口** `p2p-p2p0-1` 上，手机 `wlan0` 仍留在原家宽，见 §25.0。）

### 22.4 登记（五条；①②⑤ 已在 §23 改掉，③④ 留着——那两条要动机制，不是文案）

| # | 位置 | 问题 |
| --- | --- | --- |
| ① | 本档 §5 原 U103 行、§21.6 倒数第二行 | 已就地更正为「这条路径不弹授权框」。原话让用户去等一个永不到来的「允许」点击 |
| ② | [platform.rs:123](../../crates/app/src/platform.rs)、`:126-127` | **已改，见 §23.1.2**。注释两处假话：「还要 spawn 一个 helper 进程」（NS 后端在同一个 spawn 里 `Drop` 投递）、「这一发是本机唯一的记录」（投递错误被上游 `.ok()` / `let _ =` 吞掉，那条 warn 根本到不了） |
| ③ | [platform.rs:135-143](../../crates/app/src/platform.rs) | 桌面通知**没有任何成功侧可观测面**：日志取不到、TCC 读不到（`TCC.db`、`group.com.apple.usernoted/db2` 都 Operation not permitted）、`screencapture -x` 这台机报「could not create image from display」。要么换成能拿到返回值的后端，要么给一条自检出口。**§26.4 收窄**：`c747303` 后**拒绝侧有了一行 warn**（载体上真打出来了，§26.3），**成功侧仍旧什么都没有** ⇒ 这条登记继续留着，措辞改「成功侧」。**§26.8 再收窄一次**：拒绝侧连「换后端 / 加自检出口」都不必——`RUST_LOG` 经 `LogTracer` 桥接就能读到 crate 自己那行 trace（`err.is_null=false` 那一读取的就是它），零重编；**成功侧仍旧什么都没有**（`show()` 的返回值仍被上游吞），本条继续挂着。**【§26.9 添第三个面】**：统一日志 `log show` 按 `com.apple.usernotificationsd` 子系统过滤，读得到 daemon 自己那三行**带原因的拒绝**（缺哪条私有 entitlement、拒的是哪个 bundle id）——比应用那行 warn 和 crate 那行 trace 都多给一件事：**成因**。零重编、零机器动作，且不必设 `RUST_LOG`。要两条谓词都跑（`entitlement` 那行不含我们的 bundle id，只按 id 过滤 0 命中）。**成功侧仍旧只有 `show()` 被吞这一条缺口**，本条继续挂着。**【§27.4 换面：措辞再改一次，改到「投递成功侧」】**：授权的**成功侧现在有面了**——统一日志 framework 那一行 `didGrant`（新载体现读 `didGrant: 1 hasError: 0`，见 §27.1），不重编、不設 `RUST_LOG`、不动会话环境就能读；**投递的成功侧仍旧没有面**（`show()` 的返回值仍被 `.ok()` 与 `let _ =` 各吞一层），且 §27 那一发**没有任何投递可测**（屏锁 + 没造对端消息）。本条按「投递成功侧」继续挂着。**【§28 换面：这条从「拦路的取证障碍」降级成「整洁度缺口」】**：`subsystem == "com.apple.unc"` 里 `usernoted[454]` 对 com.oschat.app 各打一行——`Delivering <…> to [ .alert .lockScreen .notificationCenter ]: updatedExisting: false`（投进去了）与 `Presenting <同一枚 record> as banner (["badge", "sound", "alert"])`（横幅挂出去了）⇒ **投递成功侧有面，零重编、零解锁、零机器设置**。现跑 22h 窗口 9 行 = **6 Delivering + 3 Presenting**，且「只有 Delivering、没有 Presenting」那一格与本档 §25.2 run #1 的旧读数（poll #48–#66 连续 19 发零横幅）**独立对上同一发消息**。**本条不结**，留着的是两半截：① 代码面 `show()` 的返回值仍旧被 `.ok()` 与 `let _ =` 各吞一层（这一半只是整洁度，已不再是判投递的前提——「换后端 / 加自检出口」那两句按 §28 不再必要）；② 文案一个字都不在日志里（record 打 `text: nil`、全量 dump 里 `发来了` **0 命中**）⇒ 标题/正文两枚判据仍只能靠 AX 树或人眼。另有 §28.4③：9 行全 `staticCategory:"<LEGACY…>"`，**UN 后端的投递行形状一次没读到**。**【§29：那一半读到了】**UN 载体上 13:18:36 那一发的 `Delivering`/`Presenting` 两行里，`staticCategory` 与 `<response … foreground: true text: nil>` **两块整截消失**，前面还多出五行管线（其中三条是 UN 才有的面）——形状见 §29.2。本条继续挂着，剩的只有文案那半截（28.4①，§29.4① 已换证据重跑一遍）。**【§31 换面 + 收窄】**：成功侧**现在有两枚每发一行的面**——① app 进程自己那侧的 UN 客户端面 `process == "oschat" AND subsystem == "com.apple.UserNotifications"`（`Df`，需 `--info --debug`，每发一对 `Adding…/Added… hasError: 0`，见 §31.2a），② 自家库里 `inbox.received_at` 每发一行（只读 SQL，见 §31.1，13:18 那发两面对秒吻合）⇒「到了应用」与「到了 UN 客户端」从此能就地分开，不必再等横幅。**且这一档不再只是整洁度缺口**：解锁亮屏窗里四发收件在①里 **0 行**、NC 库里 **0 增长**，缺口收窄成 §31.4 那三个分不出的可能（泵臂没跑 / 我们的 spawn 没跑 / 插件 `show()` 在 dispatch 前 panic），三者唯一的载体级分法是**带可读 stderr 重启载体**。**【§32 读码：那「三个」少列了两个】**④′ = 泵臂跑了但 `:359` 读回 None（`.ok()` 把**查询报错**也吞成 None，而「还没写」那一半被 `server.rs:538→545` 的 await-后-publish 顺序排除）；⑤ = `let _ = …send()` 在**没有活接收者**时回 Err 被吞 ⇒ emit+notify 一起没了、行照落库。另：① 的 `Lagged` 形被现量容量削弱（圈子 256、LAN 64；四发隔 21 分钟不可能积压）⇒ ① 只剩「任务已 `break`」这一形，与 ⑤ 同因。分法仍是那一发，但**配方升级见 §32.4**（debug filter + 四条具名字符串，一发就分得开）**【§36 (e) 实跑：投递成功侧现在有了一条完整的链**——同一发在 stderr 读到 `share inbox commit` → `事件出界 inbox:new`，在 app 侧 UN 客户端读到 `Adding…/Added… hasError: 0`，在 `usernoted` 读到 `Delivering` + `Presenting … as banner` ⇒ 从库写到人眼之前**每一跳都有面**、零重编，`show()` 被吞那一半从此只是整洁度、不再是判投递的前提。**本条不结**，留着还是那两半：① `show()` 返回值仍被 `.ok()` 与 `let _ =` 各吞一层；② 文案一个字都不在日志里。**且 §31.4 那「三个分不出的可能」在这一发里三个全被排除**（泵臂跑了、spawn 跑了、没 panic）——但那三枚说的是 pid 2522 上 14:02–14:23 的四发，本节**不据此改判它们**（混淆项见 §36.8）。**【§37 再收窄这一条的 ① 那半截】**「`show()` 失败没有可观测面」在本机**不再成立**：`mac-usernotifications-0.3.1/src/lib.rs:222` 自己有一条 `log::error!("main thread is not pumping")`，它经 `log`→tracing 桥进了 stderr，载体 38445 存活期 **12 枚**、与 4 枚 add 对恰加总成 16 发（§37.4），每枚距自己的 `share inbox commit` 0.207–0.762 ms ⇒ 拒发第一次有了**载体侧**证据。两个限度不许抹掉：它只在**带显式 `RUST_LOG` 的载体**上存在（2522 那类 stderr=`/dev/null` 永远读不到），且 default 级别 `warn` 把上游 `log::debug!` 全挡在门外（§37.6 末）。② 那半截的**成因换了**（§38.7）：文案不是「不在日志里」，是**被 oslog 私有化**——`NotificationCenter[544]` 那一具面每发 8 行里有一行 `displaying as banner, body: <private>, summary: <private>`，投递窗 **9/9** 全带这一枚（`<private>` 出现 **18 次** = 每发 2 枚），26h 控制窗 1999 行里 `<private>` **267 次**，而明文 `m4j-` 在 **147** 行投递窗（同窗 09:57 复跑那份 138 行也 0）与 1999 行 26h 窗里**各 0 命中**（同谓词有活行可数 ⇒ 不是空窗）。⇒ 那一行**确实把文案说了**，只是 body/summary 两枚 key 被涂；判据不变（标题/正文仍只能靠 AX 树或人眼），但「日志里没有这一行」这句话从此没有资格再写。**【§38 再补：这一条 ① 那半截的措辞对 macOS 这一支作废】**——(b) 落地后 macOS leg 根本不经插件：[platform.rs:141-151](../../crates/app/src/platform.rs) 里是 `notify_rust::Notification::…show_async().await` 配 `if let Err(e) = …` 再 `tracing::warn!("桌面通知未起来：{e}")`（源码现读），`Result` **被 match、没有被吞**；非 macOS 桌面那一支（同文件 `:157` 起）与移动腿（`:102` 起）同样已 match。⇒「被 `.ok()` 与 `let _ =` 各吞一层」这句现在只剩**插件与上游内部**这一处落点，而 macOS 这一支已不在那条链上。本条继续挂着的是**成功侧仍无正行**（只有失败会 warn；「成了」这件事只能靠系统侧那两具投递面读），不再是「返回值被吞」 |
| ④ | 机制面（`shouldPresent:` 缺失） | 应用在前景时桌面横幅**不弹**。这是产品行为，不是取证障碍；修要重编 `.app`。**§26.3 处理了一半**：后端已换 UN、授权请求已补、`.app` 已重编（三层钉全绿）；但载体上报回 `Ok(false)`（系统答没授权）⇒「前台也出横幅」这一格**未证，既不 PASS 也不 FAIL**，拦路是授权 + 屏锁，不是代码。**【§26.8 更正尾句】**：「不是代码」这半句被证伪了一小块——那一发是**带着 NSError 回来**的，而 `auth.rs` 把 NSError 丢了 ⇒ 产物里「通知授权被用户拒了」是**一行没有资格指认成因的假话**，这一条是确凿的代码面缺陷，已按 TDD 改掉（锚点换成 `通知授权没拿到`，构建门 `AUTH_HITS` 同步）；**进产物要下一次合法重编**，旧产物里仍旧是旧串。授权 + 屏锁仍是「到人眼前」两格的拦路，成因（H1/H3）仍未定。**【§26.9 再更正——成因读到了，H1/H3 一起退役】**：统一日志里 `usernotificationsd` 两发启动都回同一句 `[app-<hash>] Entitlement 'com.apple.private.usernotifications.bundle-identifiers' required to request user notifications` + `requestAuthorization not allowed: com.oschat.app`，而 `codesign -dvvv` 现读这发产物的签名标识符就是那枚 `app-<hash>`（`flags=0x20002(adhoc,linker-signed)`、`Sealed Resources=none`、`Info.plist=not bound`），plist 写的却是 `com.oschat.app`——**打包器一个 codesign 都没跑**（`tauri.conf.json` 里 `bundle.macOS` 整段缺失）。daemon 在**自己的连接鉴权层**、在查 consent/系统设置**之前**就拒了 ⇒ H1（系统记成 Denied）与 H3（应用未激活时答 false）问的都是错的问题，「去系统设置里打开」这条路从来不可能修好它。修法已落码（`bundle.macOS.signingIdentity: "-"` + `hardenedRuntime: false`，离线判据 ⑧ + 产物门 `codesign` 三行判据，红绿都现跑；新门 dry-run 对**现发产物判红**）。**拦路换了**：不是「授权 + 屏锁」，是「**下一次合法重编** + 屏锁（+ 若要换装位置则先问）」。仍**不判 PASS/FAIL**；重签后 daemon 是否放行**本机一次没测过**。**【§27 换掉了这一句的尾半截——测了，而且是放行】**：本档那次唯一合法重编之后，产物上 `Identifier=com.oschat.app`、`flags=0x2(adhoc)`（`linker-signed` 那枚没了）、`Sealed Resources version=2`、`Info.plist entries=18`，`--verify --deep --strict` 回 **valid on disk + satisfies its Designated Requirement**；同一发载体（pid 2522，`open`、默认 filter）在统一日志里回到 `Requested authorization [ didGrant: 1 hasError: 0 … ]`，daemon 那三行一组的拒绝 `not allowed` / `bundle-identifiers` / `[app-<hash>]` 三个面各 **0 命中**。**授权这一半结了**（consent 是 Approved，H1 连「嫌疑」都不成立）；但**投递那两格仍旧一个字没结**，拦路第三次换形成「**只剩屏锁**（+「前台」那一格还要前景）」，见 §27.3。本行原话一字不动留着。**【§28 再添一面：「横幅挂没挂」现在是机器可读的】**：`usernoted` 那一行 `Presenting <record> as banner (["badge", "sound", "alert"])` 就是「横幅真出去了」的系统侧读数，与 `Delivering` 行同 ident 可配对、可计数（现跑 22h = 3 行）；同一 bundle-id 谓词还读到 NotificationCenter 自己说的两条**带成因的**不展示——`<ident> (com.oschat.app) muted by display state (displaySleeping)`（首行 10-21 17:36:12.523，与本档 line 2641 那条「17:36 那发对照失败就是屏锁」咬合）与 `Will not show … on locked-login: canShow: true, shouldAlert: false, …`。⇒ 解锁那一档跑 ④ 的两格时，「有没有横幅」不必再只靠 AX 树 + 人眼；**但两格仍不判**：文案判据不在日志里（§28.4①）、`foreground: true` 不能读成应用前景（§28.4②，§22.1/§25.2 那两发都在后台却全带这一枚）、9 行样本全是 NS 时代（`<LEGACY`）。拦路不变：**屏锁**（+ 前景那一格的前景）。**【§29 更正上面那句的过头部分——`Presenting` 单行不是「横幅到了人眼前」】**：UN 那一发 `Presenting` 打在 13:18:36.535，**1 ms 后**同一枚 ident 就打 `muted by display state (displaySleeping)`，而现跑 `locked=1`；NS 时代 17:39:28 那一发更是**同一毫秒**。⇒ 判据必须是**两行组合**（有 `Presenting … as banner`，且同 ident 其后 ≤1 s 内没有 `muted by display state`），五发对照与口径见 §29.3——单行判据在四发带 Presenting 的样本上**假阳两次**，两行组合那五发全与独立面对上。两格照旧既不 PASS 也不 FAIL，拦路不变。**【§31 换拦路：屏锁那半句作废】**两截解锁亮屏窗（`pmset -g log` 现读 13:49:45→14:16:28、14:19:02→14:36:37）里**现造四发**（14:02:49 text、14:13:24 text、14:19:27 file、14:23:31 file），三条**与锁无关**的面一致说**没一发到 UN 客户端**：app 侧 add **0 行**、NC 每发面 `addOrUpdate` 近 2h **仅 13:18 那 1 枚**、NC 整库普查 `14:16:28`×**12** → `14:36:38`×**12**（库里一条没添）。⇒ 拦路第四次换形：**不是屏锁、不是前景，是 §31.4 那三个应用侧可能之一**；两格照旧不判，但「等解锁」这句话从此没有资格再当理由。**【§32 收窄，不放宽判据】**读码后这四发不再同形：**LAN 那一发（14:23:31）**上 ④′ 结构上不可能（`LanEvent::InboxRow(r)` 整行带在事件里，没有读回步骤）、①-Lagged 也不可能（容量 64、单发），它只剩 ⑤/②/③——而同一 `tx` 同一分钟的 `Pending` 横幅已被读到（§31.5）⇒ 缺口能钉在 `notify_new_message` **下游**；三发圈子那三枚仍是 ④′/⑤/②/③。⑤ 的残留缝隙是「Pending 与 InboxRow 各自时刻」本档**没有秒级读数**，本节不据此改判 **【§36 (e) 实跑补两件事**：①这一发的 `Delivering`/`Presenting` 两行**在屏睡窗里照样打了**（`pmset -g log` 现读 17:35:43 灭、到读数时刻没有转变行），紧接 **+2.2 ms** 同 ident 打 `muted by display state (displaySleeping)` ⇒ §29.3 那枚**两行组合判据判「没挂到人眼前」，判对了**；从此 `Presenting` 单行更加不能读成「屏亮」，它只说明 NC 决定呈现。②这一格**第一次**在同发上凑齐「库写 → 泵臂 → UN 客户端 → usernoted」四面对秒（§36.3、§36.5）。两格照旧**既不 PASS 也不 FAIL**，拦路仍是投递末端的显示状态——但拦路第一次有完整证据链，不是推测。**【§37 改判：两格第一次有判，拦路第五次换形、这次换进代码】**解锁亮屏窗内现造九发 A/B（19:04:10–19:07:25，`locked=0 onConsole=1` 现读于 19:05:44）：**非前景 4 发 4 拒、前景 5 发 3 出 2 拒**，拒的那 6 枚每枚都留了 `share inbox commit` + `事件出界 inbox:new` + 同一毫秒内的 `main thread is not pumping`，add 面与 `usernoted` 面**各 0 行** ⇒ 缺口在 `addRequest` **之前**。成因钉在 `mac-usernotifications-0.3.1/src/lib.rs:214-223`：插件 `desktop.rs:437` 把投递 spawn 到 tokio worker，`send_blocking` 在那里走非主线程分支、读 `CFRunLoop::main()` 取到的主环那一刻 `is_waiting()`（跨线程瞬时读，`lib.rs:232-233`），回 false 就 `Err` 且 future **一次没被 poll**。⇒ **「后台仍出横幅」判 FAIL**（4/4，不是环境阻塞：屏亮、锁开、授权 `didGrant: 1`、同载体另有 4 枚成发）；**「前台也出横幅」不判 PASS 也不判 FAIL**（3/5 走到 `Presenting … as banner` 且其后 0 枚 `muted by display state`，机器侧满配；人眼/文案那一跳本机仍取不到）。「前台 vs 后台」从此**不是**那道门，是一枚与前景只相关的竞态（成因未证）。同节另一枚更正：本行标题那句「机制面（`shouldPresent:` 缺失）」在 UN 时代**不再成立**——`mac-usernotifications-0.3.1/src/delegate.rs:75-87` 实现了 `willPresentNotification` 并答成 `Banner` 加 `Sound` 两个 option，daemon 面三发出成发全带 `Presentation reply com.oschat.app ["sound", "banner"]`（§37.6）**【§38.3 改判本行的 §37 判词】**落码 (b)（`b3dea35`）→ 本档唯一一次合法重编 → 换载体（pid **42402** 跑新产物，mtime 08:21、32,150,080 B、`Identifier=com.oschat.app`）→ 按 §37.2 那副 A/B 形状复跑九发（08:26:04.670–08:29:43.794）：`main thread is not pumping` **0 枚**、`桌面通知未起来` **0 枚**、add 面 **9/9 对**（18 行 = 9 `Adding…` + 9 `Added…`，`hasError: 0` 9 枚）、`usernoted` 三锚 `Adding new request`/`Delivering`/`Presenting … as banner` **各 9**、`muted by display state` **0** ⇒ §29.3 那枚两行组合判据 **9/9 过**；commit→`Presenting` **170.8–184.4 ms**（n=9，逐枚按 banner 行的 `req:"<UUID>"` 与 stderr `request_id=` 配对，9/9 同一枚 UUID）。**非前景 6 发全 6 走到** `Presenting … as banner` ⇒ 上面那句「**「后台仍出横幅」判 FAIL**」就地撤回，改「**机器侧 6/6 成立**」；前景 3/3 走全链（含 willPresent 往返）。两格照旧**不折算 PASS**：到人眼前那一跳的人眼/文案面仍取不到（② 那半截见上一行，成因已换成 oslog 私有化）。拦路第六次换形：**代码面这条路已经通了**，剩下的是取证面（文案涂掉）与「此刻哪份产物在跑」（§38.9） |
| ⑤ | 本档 §2 U104 行 | 原记阻塞理由「同上，且 LAN 面同机造不出广播域」两句都不准，已就地改写成 §22.3 那两条真拦路 |

### 22.5 本轮新增取证口径三条

1. **判通知之前必须两读**：`/tmp/m4lock`（`CGSessionCopyCurrentDictionary` → `CGSSessionScreenIsLocked`）为 `locked=0`，
   **且** `lsappinfo front` 的 ASN **不等于** oschat 的 ASN（后者用 `lsappinfo info -only asn -app oschat` 拿，
   `-only name` 在这台机上回空，别再走那条）。本轮 17:36 那发对照失败就是屏锁（`locked=1`，17:41 复量），
   不是产品没弹——**这一条把「没弹」和「看不见弹了」分开**。屏锁还会连带毒化别的读数：
   `m4g_ui 37315 fields` 回空、`m4m_ax_text 37315` 报「AXWebArea 不在位」（§21.4 第 3 条那个冷启动解释**不适用于屏锁**）。
   【口径收窄，2026-10-22 §26.7】上面「连带毒化」这个用词**过强**：同一屏锁下原生 AppKit 应用的树照吐（Finder pid 547 `m4g_ui 547 fields` 现读 **123 行**），
   坏的不是本机 AX 会话，而是 **oschat 自己的 WKWebView 在屏锁下不出树**。这条收窄**不改**这一句的结论（屏锁期间桌面上「看得见 / 点得动」的格子仍结构性跑不了），
   也**不改**§9 里那条禁忌——System Events 依旧一禁。
2. **横幅探测器**：`/tmp/m4g_ui <NotificationCenter pid> fields`，命中形状是 `AXStaticText value=标题 / value=正文`。
   不要用 `screencapture`（这台机不可用）、不要读 usernoted 的 sqlite（不可 permitted）、不要 `log show --predicate process=="usernoted"`
   （本轮实测那 25 s 窗口只回 **1** 行，等于没有）。
3. **串扰排除**（这条是探测器可信度的关键）：`发来了一条消息` 全仓只在
   [platform.rs:21](../../crates/app/src/platform.rs) 的 `MSG_NOTIFY_BODY` 与一处单测里出现，
   `grep -rl` 打 `crates/app/dist/assets` **零命中** ⇒ 那枚串不可能来自桌面自己的 WKWebView 文案，
   只能来自通知本身。（`strings -a` 数这份二进制里那个中文串会得到 0，那是 `strings` 只打 ASCII 段，不是产物缺字。）

### 22.6 卫生与收尾状态

匹配码本轮**没有再被读出来过**：CDP dump 那次（17:3x）里回显过一枚活的六位数，没落档、没进日志、没进这节；
`adb forward tcp:9222` **本轮收尾已清**（`adb forward --remove-all` 后 `adb forward --list` 回空 = 只有一行 `\n`，17:49 复量）——
下一轮要接 CDP 得重新 `adb forward`，别照着旧 socket 找 target（[[reference-device-probe-hygiene]] 那条「挂着旧 socket 会取出过期 target」）。
两端现态：同一个圈 `oschat-62c0d76d`，手机 `dev-1` 圈主、桌面 `dev-2`（`Mac-host`，pid 37315）**在线**，
手机侧 RTT 26–32 ms；桌面日志里「桌面通知未起来」0 次（这一条按 §22.2 不算证据）。
**这台机器收尾时仍屏锁**（`locked=1`，17:41/17:42 两次同读数，落档前 17:49 复量仍 `locked=1 onConsole=1`），
下一轮任何通知格都得先解锁再开跑。

**M4i 这一档至此的账**（§22 落笔时）：U103 结掉（PASS）；U104 环境阻塞（不占 PASS/FAIL）；
剩 U137（要上游发新 tag，§11.5 登着）、U105 那半截「下次登录真自启」（要注销/重启登录会话）、
§8.3 那两格，以及 §5 尾巴上换网络之后的 U104。**（2026-10-22 补：那一格已随热点广播域成立而结掉，见 §25.2 ⇒ 本档 §2 的未勾框至此为 0。）**

## 23. M4i-I 收尾段（把登记里能改的两处改掉 + 一处漂移钉死）· 2026-10-21

这一段不取任何设备读数（机器仍屏锁，§22.6），做的是 §21.3 与 §22.4 里**不动机制就能改**的那几处。

### 23.1 两处改动（都只碰文案与注释，行为面一行没动）

**23.1.1 自启失败文案那枚文件名（§21.3 登的那条）** —— [desktop.rs:107-109](../../crates/app/src/desktop.rs)

按 TDD 走的，先让测试红：把 `autostart_outcome_is_red_when_readback_fails` 里那句硬写的
`contains("com.oschat.app.plist")` 换成**从产物配置推**的期望文件名，读数逐字是

```
test desktop::tests::autostart_outcome_is_red_when_readback_fails ... FAILED
文案指的文件名应为 oschat.plist，实际 自启开启之后读不回系统状态：无法确认登记是否生效（macOS 看 ~/Library/LaunchAgents/com.oschat.app.plist 在不在）。
```

改完文案（`com.oschat.app.plist` → `oschat.plist`）后同三条 3 passed / 0 failed。

为什么测试不硬写而是推：**这枚文件名不是本仓的常量**。链路三段各有其主——
`tauri-plugin-autostart-2.7.0/src/lib.rs:225-229` 取 `app.package_info().name`，
`auto-launch-0.6.0/src/macos.rs` 按 `{app_name}.plist` 落盘（`:79`、`:159`、`:239` 三处 doc 同口径），
而 `package_info().name` 就是 `crates/app/tauri.conf.json:3` 的 `productName`（= `oschat`），
**不是**同文件 `:5` 的 `identifier`（= `com.oschat.app`）。测试现在读 `tauri.conf.json` 的 `productName` 现拼期望文件名
⇒ 将来谁改了 `productName`，这行文案要是不跟着改，测试当场红。这就是那条缺陷的永久门。

**23.1.2 桌面通知那两条假话注释（§22.4 第 ②）** —— [platform.rs:120-128](../../crates/app/src/platform.rs)

复量时**又多证一条**：原来那句「notify-rust 的 `show()` 是同步的」不只是 macOS 不实——
插件自己的 doc 写着投递在后台任务上（`tauri-plugin-notification-2.7.0/src/desktop.rs:115`
「dispatched on a background task, so this returns as soon as the payload is prepared」），
而 macOS 分支里它**内部还自己 `spawn` 了一发**（`:435-438` `tauri::async_runtime::spawn(async move { let _ = notification.show(); })`）
⇒ 本仓外面那层 spawn 在桌面是**第二层**，它救不了什么泵（原先那三行就是这么写的）。
新注释只留两句实测：留 spawn 是为与 Android 那条同形；那条 warn 只证明 builder 层没报错，不是成功侧证据。

### 23.2 本轮读数（离线门）

* `cargo test -p app --lib`：**133 passed / 0 failed**（含 §23.1.1 那三条自启判据）。
* `cargo test --workspace --offline`：**35 条结果行、342 passed / 0 failed**（exit 0；按 `test result:` 逐行加总，不是看最后一行）。
* `cargo clippy -p app --all-targets`：`Finished` 无 warning ⇒ M4p 那份清零仍然成立。
* **rustfmt 这条不要照着做**：本仓**不是** fmt-clean（`cargo fmt -p app -- --check` 报 **158** 处 diff，
  按 `grep -c '^Diff in'` 复量；全在既有行的手写形状上），
  所以本轮**没跑** `cargo fmt --all`（跑了会把全仓重排、行号全漂）。新加的行不在那份 diff 里——
  逐条对过最接近的两处（`desktop.rs:668`、`platform.rs:130`），报的都是既有代码的形状，不是我这几行。
* 设备读数本轮**零**：没碰 `.app`、没碰 APK、没起新实例。

### 23.3 「不重编就能修」这句要收窄（写在这里，别再被 §22.4 的标题骗到）

§22.4 标题原先把 ①②③⑤ 都算成「文案/注释面，不重编就能修」。改完才看清：**只有 ①⑤（纯文档）不重编即成立**。
② 与本节 23.1.1 改的是**源码里的串**，在跑的那发 release `.app`（pid 37315，sha256 前 8 `92467fd6`，§22.0）里
那行用户看得见的话**仍是旧串** ⇒ 与 ④ 同批，要等下一次合法重编才到人眼前。本轮不重编（这一档的重编发已用完）。
测试与 clippy 现在绿证明的是**源码面对了**，不证明产物对了——这两件事以后要分开说。

### 23.4 §22.4 那份登记现态

* **已改掉**：①（文档，随 §22 那发）、②（源码注释，§23.1.2）、⑤（文档，随 §22 那发）；另加 §21.3 那条文案（§23.1.1，本登记外第五条）。
* **仍在**：③（成功侧零可观测）、④（前景不弹横幅）。这两条大概率是**同一发的两种说法**——
  notify-rust 有 opt-in 的 `preview-macos-un`（`Cargo.toml:67`），开了就换 `UNUserNotificationCenter` 后端，
  那条路既会真请求授权、也给了 `shouldPresent:` 的位置。但它同时会**开始**要求用户在系统设置里点允许（现在这条路径永远不要），
  那是产品行为改动，不是改配置。**本轮不动依赖 feature**；下一档开头先把这条读一遍再拍：
  读 `notify-rust` 的 UN 分支与 `mac-usernotifications` 的实现，判它能不能一次解 ③④、代价是不是换一条授权面。
  **⇒ 这句「本轮不动 feature」由 §26.3 作废**：用户拍了「开 `preview-macos-un`」，读了 `auth.rs` 全文，
  结论是**④ 的机制面能解、③ 只能解一半**（拒绝侧有 warn、成功侧仍旧没有），代价正是那条新的授权面——而那条授权面
  在第一发载体上答回来的是 `Ok(false)`（§26.3）。原句一字不动留着，它记的是当轮的决策边界。

### 23.5 卫生

没有设备动作 ⇒ 没有凭证面暴露。本轮新落档的只有源码两行与台账本节；`productName` / `identifier` 是产物配置里的公开值，
本来就在仓里（`crates/app/tauri.conf.json:3`、`:5`），不是凭证。

---

## 24. M4i-J 续段（U146 落成 + 隔夜复量 + 息屏 CDP 口径）· 2026-10-22 USB 重接实跑

日期：2026-10-22 08:1x–08:3x。触发条件：USB 接回来了，手机在圈里、页面在前台。
本轮**零重编、零装机、零新实例**——只做取证与一格判定。

### 24.0 载体与夹具（全部现读，没有一条来自记忆）

* 桌面：**release 载体仍是 §22.0 那一发**——`Contents/MacOS/oschat` 32,183,296 B、sha256 前 8 **`92467fd6`**、
  在跑 pid **37315**（`pgrep -fl` 只此一条）。隔夜复量：`ps -p 37315` ELAPSED **15:09:25**、RSS **110,416 KB**；
  `lsof -nP` 两条 LISTEN `*:7445`、`*:55021`；日志 `/tmp/m4i_u103_desktop.log` **33,867 行 / 4,204,214 B**
  （§22.0 记的是 2,349 行，一直在长 ⇒ 这发实例隔夜没死、也没停写）。
  `~/Library/LaunchAgents/` 里**没有** oschat 的 plist ⇒ 自启此刻是关的（与 §2 那格「关掉半」一致）。
* 手机：**debug APK** pid **9839**，沿用 §22.0 的序列号占位口径（`<手机序列号>`，本轮只出现在命令回显里）。
  `dumpsys package` 现读 `lastUpdateTime=2026-10-21 14:37:28`、`versionName=0.2.0`。
  隔夜常驻四条读数：`/proc/9839` 目录时间 `10-21 15:03`；`StartTime_ticks=35711404`（HZ=100）与
  `/proc/uptime 419848.35` 合算 ELAPSED ≈ **17:25:34** —— 这一枚与目录时间**互相咬合**
  （08:27 回推 17h25m = 昨天 15:02，与 `15:03` 同一次启动，两个独立 witness）；
  `VmRSS` **528,852 kB**（本轮早一些那次是 535,564 kB，同一进程同一枚载体）；`oom_score_adj` **0**；
  `dumpsys activity services com.oschat.app` 里 `com.oschat.app/.KeepAliveService`
  `isForeground=true foregroundId=4711`、通知槽 `channel=oschat_keepalive`。
* 界面：手机顶栏 `华为手机 / 圈子在线`，对端 `Mac-host · 23ms`；抽屉里 `Mac（局域网）/ 局域网直连`、
  会话区仍是「还没有消息」。
* CDP 通道：`adb forward` 同参数重发一次，`--list` 回读 `<手机序列号> tcp:9222 localabstract:webview_devtools_remote_9839`
  （localabstract 与在跑 pid 同号，直接接得上）。
* 依赖 pin 现读：`crates/osnet/Cargo.toml:7` 与 `:11` 两处 tag 都是 **v2.7.0**、workspace `version = "0.2.0"`（`Cargo.toml:12`）
  ⇒ U137 那条演练仍要等上游发新 tag，本轮没动 pin。

### 24.1 载体新鲜度：M4k 那句 422 人话**两发载体里都有**（§8.3 第 1 条就此更正）

判法沿用 §7.5 登记、§7.6 用它数出结果那条口径——`strings` 看不见中文（只吐可打印 ASCII），要数 UTF-8 字面必须
`LC_ALL=C grep -ac "<中文原字>"`；移动端先 `unzip -p base.apk lib/arm64-v8a/libapp.so` 流出来再数。

| 载体 | 取法 | 命中 |
| --- | --- | --- |
| 桌面 release `.app` 的 Mach-O（32,183,296 B，sha 前 8 `92467fd6`） | `grep -ac` 整份二进制 | **1** |
| 在装 `base.apk` 里的 `lib/arm64-v8a/libapp.so`（652,782,008 B） | `adb pull` → `unzip -p` → `grep -ac` | **1** |

新鲜度的另一半是**同一枚载体，按哈希认**：`adb pull` 下来的 `base.apk` sha256 前 8 **`1e238ef4`**、
**1,290,853,436 B** —— 这两个数与 §19.0 记的那发装机载体**逐字同**（那节写的是
「装的是 §18.3 那一发 debug APK：盘上文件 sha256 前 8 `1e238ef4`、`1290853436` 字节、构建时间 10-21 11:44」），仓里
`crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk` 现算也是 `1e238ef4`。
⇒ 手机上跑的就是 §18 那一批带进 M4k 文案的 debug 产物，不是更早的残留。`libapp.so` 除字节数 `652,782,008 B` 与
§18.3 表同数外，**现算 sha256 前 8 也是 `90fce2dd`** —— 与 §18.3 那条「两条 Android 门都验到包内那份 == `target/`
那份同 sha（debug `90fce2dd…`）」记的是同一枚 ⇒ 这一轮 `grep -ac` 数的那份 `.so`，就是当初 M4z 门判过的那份，中间没换。
`dumpsys package` 另两读 `lastUpdateTime=2026-10-21 14:37:28`、`versionName=0.2.0`（装机晚于构建，正常）。
同一次 `adb pull` 的速率读数 41.5 MB/s、29.6 s——只用来证明拉全了，不是判据。

⇒ §8.3 原句「M4k = 0、要下一次合法重编才上机」对 §7.6 那发成立、对当前两发**已不成立**，就地更正（原句保留）。

### 24.2 U146 服务端 422 的专属人话，在载体上到人眼前 — **PASS（2026-10-22，手机 debug 载体 + CDP）**

判据三条，各自独立可红：
1. 界面 `.notice`（[App.vue:135](../../crates/app/ui/src/App.vue) 那枚 `state.notice`）必须是
   [onboard.rs:102](../../crates/osshare/src/onboard.rs) 表里 `(422, Some("invalid_request"))` 那一格的**原字**；
2. **不许**是兜底那句「服务暂时不可用，请稍后重试」（M4k 之前 422 就是落到这里）；
3. **不许**是本地门那句 `NEED_DISPLAY_NAME` = 「请先填一个显示名」（[commands.rs:31](../../crates/app/src/commands.rs)）——
   命中这句只证明本地 trim 门生效，什么都没测到。

取法（那条「唯一可达形状」是 [onboard.rs:99-101](../../crates/osshare/src/onboard.rs) 那段注释自己写的：
422 的可达站点都在设备名上——**过得了 `trim()`、过不了 `is_control()`**）：
1. 手机已在圈里 → 齿轮 [Scene.vue:400](../../crates/app/ui/src/Scene.vue) → 设置浮层 → 点显示名
   [Scene.vue:430](../../crates/app/ui/src/Scene.vue) 换成输入框 [Scene.vue:432](../../crates/app/ui/src/Scene.vue)。
2. 往输入框灌**一枚 U+0001**（`String.fromCharCode(1)`；回读 `len=1`、`code=1`）。
   本地两道门放行是因为 `trim()` 只吃 Unicode `White_Space`，U+0001 不在其列
   （[Scene.vue:257](../../crates/app/ui/src/Scene.vue) 的 `nameDraft.value.trim()` 与
   [commands.rs:553-555](../../crates/app/src/commands.rs) 的 `display_name.trim()` 都不是空）；
   服务端 [api.rs:87-94](../../crates/intro-svc/src/api.rs) 先 `filter(|c| !c.is_control())` 再 `trim()` ⇒ 清洗后为空 ⇒ `InvalidRequest` = **422**。
3. `keyup Enter` 提交 → 读 `.notice`。

读数（**两枚独立 witness**，同一发请求）：
* 界面：`notice` = 「设备名不能是空的或只有空格与不可见字符，请换一个名字再试」，与表里那一格逐字同；
  同一次读数里 `rename-target` 仍是 `华为手机` ⇒ 服务端拒了、**本端配置没被写**
  （`onboard::rename` 只在 2xx 之后才 `cfg.save`，[onboard.rs:369-391](../../crates/osshare/src/onboard.rs)）。
* logcat（整份 buffer 非空行 **8,701**，`grep -E "失败|rename_device"` 只命中那一发）：
  ```
  10-22 08:27:40.288  9839  9936 I oschat  : 2026-10-22T00:27:40.286949Z  WARN app::commands: rename_device 失败: 设备名不能是空的或只有空格与不可见字符，请换一个名字再试
  ```
  这一行出自 [commands.rs:62-66](../../crates/app/src/commands.rs) 的 `onboard_msg`（warn 级），
  它证明那句是**API 错误折叠**出来的链路（`api_error` → `friendly_error`），不是前端另写一遍的文案——
  同一条链上还有一处纪律顺带被钉住：[store.js:77](../../crates/app/ui/src/store.js) 那句注释写着
  「notice 只在这里写这一次，消费方不许再 setNotice 第二遍」——这发的 notice 确实是 Rust 返回的原字，前端没加工。
* 反证两格：观察到的既不是「请先填一个显示名」也不是「服务暂时不可用，请稍后重试」⇒ 判据 2、3 各自成立。

边界（别把这格读大）：这一格证的是**纯控制字符名这一条 422 形状**在**手机 debug 载体**上到人眼前。
桌面 `.app` 那半截只做了载体级命中（24.1 表第一行），**行为腿没跑**——改名那条腿要动在跑的 37315 的状态，
本轮按「零新实例、不动在跑产物」的规矩没动它；下一档重编 `.app` 时顺手补。
另记一条取证边界：`grep -ac "oschat.plist"` 在**在跑的 Mach-O 上命中 0**，而源码 [desktop.rs:108](../../crates/app/src/desktop.rs) 已有那串
——这不矛盾，§23.3 那条「改了源码里的串要重编才到产物」在跑的那发里仍是 `com.oschat.app.plist`（现读命中 **1**）。

### 24.3 息屏/锁屏时 CDP 派发不动页内事件（新口径，与 §22.5 那两条前置读数并列）

本轮第一次开跑时手机是**息屏 + 锁屏 PIN**：`mCurrentFocus=Window{… StatusBar}`、页内
`document.visibilityState` = **hidden**（这两枚是当时现读；`Display Power: state=ON` 是解锁之后复量的，不算息屏证据）。在那种状态下测到的三件事：
* JS **照执行**、页内状态**照读**，自打的 `__probe` 标记跨调用存活 ⇒ 不是页面被重载；
* **DOM 事件派发不生效**：给一个自建 detached 元素挂 inline listener 再 `d.click()`，命中计数 = **0**；
* `setTimeout` 被 throttle ⇒ 第一版多步异步驱动脚本挂在自己的 60 s 内部超时上。

判据（下一轮照做，别再靠猜）：**接 CDP 驱动界面之前先读 `document.visibilityState`，必须 `visible` 才开跑**；
不是就去解锁。本轮只 `KEYCODE_WAKEUP` + 上滑到 PIN 界面，**没有也没有试图绕过 PIN**。
解锁后同一套**同步分步**脚本（gear / open / type / enter / notice 五发，页内不用 timer）五步全通
⇒ 拦路的只有可见性，代码路径无碍。这与 §22.5 那两条 Mac 侧前置读数是同一类东西：**取证面前置条件**，不是设备故障。

### 24.4 U104 复量：USB 接上**不产**第二个广播域 ⇒ 当轮仍环境阻塞（≠PASS ≠FAIL）；**后由 §25.2 结掉**

四条现读，与 §22.3 那四条一一对：
1. Mac `en0` = `10.9.37.191` netmask `0xffff0000`（/16，与手机**同段**）；`route -n get 10.9.36.38` 的出口是 **en0**
   （不是 utun，说明这发单播没被任何 overlay 路由救回来）。
2. 手机 `wlan0` UP = `10.9.36.38/16`；`adb shell ping -c 3 -W 2 10.9.37.191` → **100% loss（+3 errors）**，
   `ip neigh show dev wlan0` 里 `10.9.37.191` 那一行是 **FAILED** ⇒ AP 侧连 ARP 都不给过，是**客户隔离**不是主机防火墙。
3. Mac → 手机 `ping -c 3 -t 6 10.9.36.38` → **100.0% packet loss**。
4. 那根 USB 线**没带网络接口**：`getprop sys.usb.config` = `hisuite,mtp,mass_storage,adb`（**无 rndis**），
   手机 `ip -brief addr` 除 `lo`/`wlan0` 外没有第三个 UP 的载接口
   （`dummy0`/`ip_vti0`/`sit0` 那些不是广播域）。⇒ 「插上 USB 就能造出同域」这个想法本轮证伪。

⇒ 取法仍是 §5 那一行写的那条：**手机开热点、Mac 连进去**。换的是这台机器的网络（本工作树外的副作用），
**照旧不擅自切；要切先问**（§22.3 原话仍然生效）。
（**后记 2026-10-22**：用户切完 ⇒ §25 那一发跑成，U104 判 PASS；本节四条读数作为「现网无解」的记录保留。）

### 24.5 卫生与收尾态

* 本轮**零盘上产物写入**：没重编、没装机、没起新实例（桌面还是 37315 那一发，手机还是 `14:37:28` 装的那一版）。
  设备侧动作只有：一次同参数 `adb forward`、若干次页内驱动（§24.2 那五步：读状态 + 开浮层 + 灌名 + 回车 + 收 notice）、一次 `adb pull` 到**仓库外** `/tmp`。
* 取证副本**已删**：`/tmp/m4i_u146_base.apk`（1,290,853,436 B）与 `/tmp/m4i_u146_libapp.so`（652,782,008 B）
  在记完数后 `rm`；驱动脚本 `/tmp/m4i_u146_step.mjs` 留在仓库外（一次性工具，不进档）。
* 落档里**没有**：设备序列号（走 §22.0 的占位口径）、MAC 地址、APK 安装目录那串 base64 哈希、匹配码、
  `secret` / `device_token`、本轮的圈子名。全程**没点键读过 `oschat.toml`**。
  24.2 引的那两行是文案表的字面，不含凭证。
* 界面上 `.notice` 那一行**留在手机屏上**（`attempt()` 只在下一次成功动作里清它）——已知残留显示，不是故障，
  下一轮任何成功动作自然抹掉。设置浮层本轮开过又收掉（`overlay.panel` 读数 **false**）。
* 台账本轮动三处：§8.3 第 1 条就地更正、§5 的 U104 那一行加指 §24.4、新增本节。**§2 里 U104 那一格保持未勾**——环境阻塞不是判定。

### 24.6 本档还欠的（都不在本轮权限内）

| 项 | 欠谁 | 备注 |
| --- | --- | --- |
| ~~U104 LAN 面通知~~ | **已结掉（2026-10-22）**：用户点了那次网络切换 ⇒ §25.2 PASS | 本节表头那句「都不在本轮权限内」对本行不再成立，其余四行照旧 |
| U105 半截「下次登录真自启」 | 用户注销/重启登录会话 | §5 第三行那条取法没变 |
| §22.4 ③④（自启成功侧零可观测 / 前景不弹横幅） | 一次「要不要开 `preview-macos-un`」的产品决策 + 一次合法重编 | 读 notify-rust UN 分支那件事本轮没做 |
| U137 | 上游发新 tag | pin 现读 v2.7.0（§24.0） |
| 桌面 `.app` 上 U146 的行为腿、§23 那两处源码修复到产物 | 下一次合法重编 | 本轮发已用完；§24.2 边界那条记着 |
| §8.2 那两条（踢后显示名退化、暂存大文件无出口） | 各自独立的修法 | 本轮未动 |




---

## 25. M4i-K 续段（U104 LAN 面通知结掉）· 2026-10-22 热点广播域实跑

§22.3 与 §24.4 都停在同一句取法上：**手机开热点、Mac 连进去**。2026-10-22 用户自行点完那次网络切换并告知
⇒ 「要切先问」那一问已答，这一格第一次有了可跑的域。本节全部是**现读**：判据用 §5 那一行的原字，
读数用当轮命令回显，§22.3 / §24.4 那两组读数一个字不拿来当本轮证据。

### 25.0 载体、拓扑与前置（八条现读）

| 项 | 读数 | 取法 |
| --- | --- | --- |
| 桌面载体 | `Contents/MacOS/oschat` **32,183,296 B** / mtime `Oct 21 11:57` / sha256 前 8 **`92467fd6`** | `ls -l` + `shasum -a 256`；路径由 `lsof -p 37315` 现取（就是 §22.0 那一发，**没重编没重启**：`ps -p 37315 -o etime` = **17:03:57**） |
| 手机载体 | debug APK，WebView devtools 进程 **9839**；CDP 页回显 `visibilityState=visible`、`title=oschat`、`url=http://tauri.localhost/` | `adb forward --list` 复接 + `curl :9222/json/list` 现挑 page |
| 共享域在哪一侧 | Mac `en0` = `192.168.43.182` netmask `0xffffff00` broadcast `192.168.43.255`；手机 **`p2p-p2p0-1` = `192.168.43.1/24 brd 192.168.43.255`** | `ifconfig -a` + `adb shell ip -4 addr show` |
| 手机 `wlan0` 没跟着走 | 仍是 `10.9.36.38/16 brd 10.9.255.255`——与 §22.3 那条一字不差；默认路由两条：`10.9.0.0/16 dev wlan0`、`192.168.43.0/24 dev p2p-p2p0-1` | `adb shell ip -brief addr` + `ip route` |
| 客户隔离在热点上不存在 | Mac → `192.168.43.1`：`2 packets transmitted, 2 packets received, 0.0% packet loss`（rtt avg 8.3 ms） | `ping -c 2 -t 4` |
| 蜂窝没有上行 | 手机 `rmnet0`…`rmnet11` 全 **DOWN**、`rmnet_ims00` DOWN ⇒ 热点这一发**没有蜂窝可共享**；Mac `ping 223.5.5.5` 通，而 Mac 的默认路由现读是 **`interface: utun4`**（overlay 那一发）⇒ 「Mac 有外网」证的其实是**切网后 overlay 对 hub 的会话仍通**，物理上行只能借手机 `wlan0` 那张家宽（热点转 Wi-Fi，不转蜂窝） | `ip -brief addr` + Mac `ping` + `route -n get default` |
| 圈子面切网后没死 | 桌面 AX 现读 `在线 1/1`、圆环节点 `Mac-host 圈子在线`；手机侧 `华为手机` + `圈子在线` | **本轮没拿它当判据**（U104 走 LAN 面），记一笔免得下一轮再猜「切热点会不会打断 overlay」 |
| 屏锁：run 当时**未锁**，本轮收尾时**已锁** | run #2 那一发（10:24:31–10:24:53）前台 ASN 全程是 Finder 的 `0x0-0x23023:` ⇒ 会话在控制台上；`pmset -g log` 记着 `Display is turned on 09:48:54` 一直到 `off 10:29:41` ⇒ **run 落在亮屏区间里**。收尾现读（10:34）`"CGSSessionScreenIsLocked"=Yes`、同段 `CGSSessionScreenLockedTime` 换算 = **10:34:42**、`lsappinfo front` 变成 `0x0-0x1001:` ⇒ 锁是**显示熄灭之后**才进的，不落在 run 的窗口里 | `lsappinfo front` 连采 + `ioreg -n IOPMRootPowerManager -l` 现取那一段（`IOConsoleUsers`） + `date -r` + `pmset -g log` |

**这里有一处与 §22.3 预期不同、值得钉住**：那两发写的是「两台落在同一个 AP 下 ⇒ 广播腿才有域可广播」，
本轮跑出来的是——**共享的那个 /24 挂在热点的 AP 接口上，`wlan0` 留在原网络里没动**。
谁都没照着 `wlan0` 去找域，所以不需要为这一格改任何代码：M5c-B 那条广播腿本来就**每轮现枚举接口、逐接口定向广播**
（[lan/broadcast.rs](../../crates/app/src/lan/broadcast.rs)，每轮重新枚举 ⇒ 切网不需要重启），
两侧各自在自己的 UP 接口上发就对了。这一点是**顺带证到**的：切网后没重启过任何一发（桌面 etime 17:03:57、手机没重装），
发现照样成。

### 25.1 双向发现的三条读数（方向不对称，如实记）

* **手机侧看桌面（发送腿用的就是这个）**：CDP 读 `document.body.innerText`，LAN 抽屉里是
  `Mac-host（局域网）` + `局域网直连` + `取消互联`，顶栏 `Mac-host · 96ms`，composer 底 hint
  **`局域网直连：对方需要确认`**。⇒ 手机把桌面当**在线的互联好友**在用，那条发送腿走的就是 LAN 面。
* **桌面侧看手机**：桌面 `lan.json` 的 `friends` 现读 **0 条**（只点键取长度与 `display_name/online`，没读整份）。
  这一条**不是**「桌面没收到」的反证——桌面确实收了并弹了门（§25.2）。它说明的是
  **接收腿不要求桌面先把对端 bonded 进好友表**：发现环把行送上来，`ingest()`（[direct.rs:219](../../crates/app/src/lan/direct.rs)）就接。
* **桌面 AX 取证面在这一格上是盲的**：按下「扫描局域网」后按钮 title 现读 `扫描中…`、3 s 后回到 `扫描局域网`（按钮态可读），
  但圆环节点画在 SVG 里，`m4g_ui fields` 回显的两枚 `华为手机` 分不清哪一枚是圈子面、哪一枚是 LAN 面（节点标签与抽屉标题同字）。
  ⇒ 既不当判据也不当反证；「桌面 UI 里看得见这台 LAN 对端」那一格**仍未证**，登 §25.4 第 ②。

### 25.2 U104 通知（LAN 面）— **PASS（2026-10-22，release 载体）**

判据是 §5 那一行的原字：**标题=对端显示名**、**正文=「发来了文件 <文件名>」**；这一格专钉 M4e 那类「只接了一个平面」。

**发**（手机，真实 UI，无捷径）：CDP 点 `附件…`（`#attachIndex 7`、`attachEnabled true`）⇒ DocumentsUI
`com.android.documentsui/.picker.PickActivity` 起来（`mCurrentFocus` 现读）⇒ `uiautomator dump` 取
`'m4i-u104b.txt' [222,1788][484,1845]` ⇒ `adb shell input tap 353 1816`（17 B 一发）。
桌面侧此刻**在后台**。

**收**（桌面，五条读数）：

1. **确认门 10:24:31**（`m4g_ui 37315 fields`）：第 15 条 `AXStaticText value='华为手机（局域网）想发给你文件 m4i-u104b.txt，'`，
   #16 `拒绝`、#17 `接受`。那句 `（局域网）` 只可能来自 [App.vue:70](../../crates/app/ui/src/App.vue) 的 `drainPending()`，
   而那条队列只由 `LanEvent::Pending` 喂（[direct.rs:328](../../crates/app/src/lan/direct.rs)）⇒ **平面被这句话钉死在 LAN 上**，
   不是从圈子面误读来的。
2. **全程在后台**：接受前 `lsappinfo front` = `ASN:0x0-0x23023:`（Finder）；`AXPress #17 -> ok` 之后隔 0.4 s 连采 6 次，
   **六次全是 `0x0-0x23023:`**，oschat 自己的 `ASN:0x0-0xb04b04:` 一次都没进过前台
   ⇒ §22.4 第 ④ 条那个「前景不弹」的前置**没有被踩到**；门本体也不会自己把应用拉到前台（这条读数是门**已经挂着**的时候取的）。
   且 run 那一整个窗口内**未锁屏**（判据与时刻对齐见 §25.0 最后一行）⇒ 这一枚是**画在亮屏上的横幅**，
   不是通知队列里的一条后台记录；`screencapture` 那枚肉眼面这台机器取不到（§22.4 第 ③），AX 树是**唯一**可用的取证面。
3. **横幅本体**（NotificationCenter pid **534** 的 AX 树，1.5 s 轮询，日志 `/tmp/m4i_u104_poll.log` 共 259 发）：
   poll **#253 / #254 / #255**（10:24:42 → 10:24:45）连续三发读到同两行：

   ```
   1 AXStaticText desc='' title='' value='华为手机'
   2 AXStaticText desc='' title='' value='发来了文件 m4i-u104b.txt'
   ```

   #252（10:24:41，正是接受那一发）还没有、#256 已消 ⇒ 横幅存在 ≈ 3 s，与 §22.1 那 13 发一样是「系统自己收掉」的形状。
   标题那枚正是对端显示名；正文那枚正是 [desktop.rs:84](../../crates/app/src/desktop.rs) `notify_copy` 的 `file` 分支
   `format!("发来了文件 {name}")`——**带文件名**，不是「发来了一个文件」那一枚兜底。
4. **落地字节**：桌面 `blobs/` 下 10:24 那一枚目录里是 `m4i-u104b.txt`，**17 B**，md5
   `e8f65b0515874aab83ef9ff2ff8176f9` 与手机 `/sdcard/Download/m4i-u104b.txt` **一字不差**；
   落盘名是干净的 `m4i-u104b.txt`（不是 SAF 那串 URL 编码的原 URI）。
5. **发送侧回执**：手机 LAN 抽屉里两条各带 chip `已送达`（今天 10:19、今天 10:24）。

⇒ **U104 结掉**。两平面各自都有人眼前真读数（圈子面 §22.1、LAN 面本节），且本节这一发走的是
`spawn_lan_pump` → [supervisor.rs:419](../../crates/app/src/supervisor.rs) 那条 LAN 腿的发射点——
M4e 那类「补了圈子面漏了 LAN 面」的缺陷在这一格上被**载体级**排除（不是被单测排除）。

### 25.3 run #1 是**假阴性**，既不记 PASS 也不记 FAIL（一条取证口径）

第一次接受用的是 `/tmp/m4i_click 37315 17`。那个工具在点之前无条件把应用前台化——
源码 [m4i_click.swift:27-28](file:///tmp/m4i_click.swift)：`NSRunningApplication(processIdentifier: pid)` →
`print("activate -> \(ra.activate(options: [.activateIgnoringOtherApps]))")`。
于是「接受」那一下**把 oschat 拉到前台**，通知在前景发出 ⇒ 按 §22.4 第 ④ 条（`shouldPresent:` 缺失）**必然不弹**。
读数印证（本轮复量同一份日志）：`/tmp/m4i_u104_poll.log` 里 **`发来了文件` 全档只出现在 #253/#254/#255 那三发**，
run #1 那一发（`m4i-u104-lan.txt`，10:19 落盘）对应的 poll **#48–#66 连续 19 发**回显只有 `提醒` 那一枚按钮、零横幅；
接受那一刻 `lsappinfo front` 读到的是 oschat 自己的 ASN。⇒ 横幅没弹与「应用被探针拉到前台」同场发生，
这一发能证的只有一条：**探针把前置条件破坏了**，产品行为一条都没证到。

⇒ 那一发**不能当 FAIL**（它证的是探针自己造的前景，不是产品），也不能当 PASS。本轮当废，正式判定只用 §25.2 那一发。
**口径落档**：

* **桌面横幅取证禁用 `m4i_click`**；点击/接受一律走 `/tmp/m4g_ui <pid> press <n>`（纯 `AXUIElementPerformAction`，不 activate）。
* **弹窗未被触碰时先读一次 `lsappinfo front`**，接受后再连采几次——前景归属是这一格的**前置条件**，不是环境噪声。
* 本轮另建了两个替身放在仓库外：`/tmp/m4i_rawclick`（只投 CGEvent 坐标，不 activate）、`/tmp/m4i_nclick`
  （`m4i_click` 删掉那三行 activate）。**这两个都不进档，`/tmp/m4i_click` 也别再用。**

### 25.4 顺手登记两条（都不进 U104 判据）

| # | 位置 | 读数 | 性质 |
| --- | --- | --- | --- |
| ① | 手机 outbox 卡片 | 两行标题显示成 `raw%3A%2Fstorage%2Femulated%2F0%2FDownload%2Fm4i-u104b.txt`（URL 编码的 SAF 原 URI），而**接收侧**的门文案与磁盘文件名是干净的 `m4i-u104b.txt` | 发送侧显示名取错了字段：拿暂存前的原 URI 而不是净化后的文件名。文案面，不动机制 ⇒ 与 §23 那一类同格，下一次改文案时一起收。**§26.2 结掉（占位名那一半）**：`ae81a6d` 落码 + 新 debug APK 装机（`lastUpdateTime=2026-10-22 11:50:42`）后，同一条腿两帧标题都是 `m4i-l2.txt`。**另一半（回包名覆盖）本轮没跑到**——桌面屏锁、确认门没人答 ⇒ 环境阻塞，见 §26.2 |
| ② | 桌面 UI 能否看见 LAN 对端 | `lan.json` `friends` **0 条**却能收 LAN 文件（§25.1 第二条）；桌面 AX 面读不出 LAN 源节点有无（§25.1 第三条） | **未证边界**，不是缺陷。要补得换一个能区分两处同字文本的取证面（AX 在这格上盲） |

### 25.5 卫生与本轮台账动了哪几处

* 盘上产物**零写入**：没重编、没装机、没起新实例（桌面还是 37315 那一发 etime 17:03:57；手机没重装）。
  设备侧动作只有：一次同参数 `adb forward`、若干次页内驱动、一次 DocumentsUI 真实点击、一次 `adb pull`/`push` 到**仓库外** `/tmp`。
  fixture `/tmp/m4i-u104-lan.txt`（20 B）与 `/tmp/m4i-u104b.txt`（17 B）留在仓库外，`/sdcard/Download/` 上那两枚是设备侧残留，可复现可覆盖。
* 后台轮询器（pid 9314）**已 kill**，`m4g_ui`/`m4i_*` 那几个 Swift 工具都在 `/tmp`，没有一个进仓。
* **收尾态复量（提交后再取的一发，防下一轮追一个不存在的口）**：`adb forward --remove tcp:9222` 后 `adb forward --list` **空**
  ⇒ 本轮那发 CDP 口已清，与 §22.6 那一条同形。设备侧只留 `/sdcard/Download/` 那两枚 fixture。
* 落档里**没有**：设备序列号（走 §22.0 占位口径）、MAC 地址、`lan-…` 那串每安装唯一设备号与由它派生的 blob 目录名、
  热点侧网关的 MAC、匹配码、`secret` / `device_token`、本轮的圈子名。`lan.json` 只点键取了 `friends` 长度与两格显示字段，
  **`oschat.toml` 一次都没读过**。
* **一条探针自我更正（写进来当口径）**：本节初稿把屏锁记成「unlocked」，那句来自一条**坏探针**——
  那枚键**就在** `ioreg -n IOPMRootPowerManager -l` 的输出里（第 10 行 `IOConsoleUsers` 那一段），
  形如 `"CGSSessionScreenIsLocked"=Yes`；而我的探针去找的是 `"CGSSessionScreenIsLocked" = 1`——**带空格的 `= 1` 是另一种打印形态**，
  对不上就打印 `unlocked`。**键不存在、值不是 ` 1`、值为 No 三种情况在这条探针里是同一个输出**，
  这正是本档 §8.0 与门读数那一族老坑（「静默不等于读数」）本轮自己踩上的一次。
  正确取法两条并用：`ioreg -n IOPMRootPowerManager -l | grep CGSSessionScreenIsLocked`（现读 = `Yes`）
  加同段里的 `CGSSessionScreenLockedTime`（现读换算 = **10:34:42**，`date -r`）——**后者给了时刻，前者只给状态**。
  再叠 `lsappinfo front` 的 ASN 归属去判「run 那一刻」，因为
  **锁屏状态是逐时刻的属性，不能拿收尾的一枚读数去覆盖发起的一枚**。
  §22.6 那句「这台机器收尾时仍屏锁（10-21）」**没有被推翻**，它记的是 10-21 那一发；今天这发收尾时同样屏锁，
  两句话各自成立。
* 台账本轮动**七处**：§0 引言那三行、§2 U104 那一格（勾上）、§5 的 U104 那一行、§7.4 表那一行、
  §8.3 尾巴那句、§22.3 与 §24.4 各加就地更正（原句一字不动留着）、§24.6 表 U104 那一行划掉——**并新增本节**。
  **§2 的未勾框计数：本轮前 1，本轮后 0**（`grep -c '^- \[ \]'` = 0，`grep -c '^- \[x\]'` = 24）。
* 卫生门 `cargo test -p osnet --test archive_hygiene` 见提交前读数（本轮新增行不含 `secret_digest` 那一族，也不含 capture 面的活凭证形）。

---

## 26. M4i-L 续段（§25.4 ① 进产物 + 桌面通知换 UN 后端）· 2026-10-22

§25.4 那两条登记与 §22.4 ③④ 那两条「要动机制」的，本轮都动了。动完之后：**① 结掉一半、④ 的机制进了产物、
④ 的到人眼前这一格反而被系统侧卡住**。本节全部现读；§25.2 那五步的读数一个字不拿来当本轮证据。

### 26.0 载体与前置（六条现读）

| 项 | 读数 | 取法 |
| --- | --- | --- |
| 桌面载体 | `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat` **32,319,744 B** / mtime `Oct 22 11:27` / sha256 前 16 **`9daad19f653a18d3`**；进程 pid **4868**、`lstart` **`Thu Oct 22 11:29:58 2026`** | `ls -l` + `shasum -a 256` + `ps -p 4868 -o lstart=,etime=`（`etime` 是活值，别当锚点用，锚点是 `lstart`） |
| 手机载体 | debug APK **1,290,854,428 B** / mtime `Oct 22 11:37` / sha256 前 16 **`94302c37ff0e13db`**；`dumpsys package com.oschat.app` 现读 **`lastUpdateTime=2026-10-22 11:50:42`**（上一发是 10-21 14:37:28）；WebView devtools 进程 **27557**、CDP 页 `visibilityState=visible` | `ls -l` + `shasum -a 256` + `adb shell dumpsys package` + `/proc/net/unix` 找 socket + `curl :9222/json/list` |
| 共享域 | 仍是 §25.0 那一发热点，**没重新切网**。手机侧 LAN 节点在环上、抽屉现读 `Mac-host（局域网）` / `局域网直连` / hint `局域网直连：对方需要确认`；RTT 逐次现读 54 → 145 → 100 → 87 ms | CDP 读 `document.body.innerText` 与 `.node-arm` 文本 |
| 屏锁 | `/tmp/m4lock` 现读 **`locked=1 onConsole=1`**（11:55:25）；`lsappinfo front` = **`ASN:0x0-0x1001:`**（不是 oschat） | §22.5 第 1 条那两读并用 |
| 桌面 AX 面 | `m4g_ui 4868 fields` 回显 **0 行**（rc=0、stderr 空） | 这条**不是新发现**，形态就是 §22.5 第 1 条记的那条：屏锁期间 oschat 的整棵 web area 不吐，`m4g_ui` 回空。**但那句里「连带毒化」四个字本轮被 §26.7 收窄**——同一屏锁下 Finder 的 AX 树现读仍 123 行，本机 AX 会话没坏。⇒ 本轮桌面上任何「看得见 / 点得动」的格子都结构性跑不了 |
| 桌面日志面 | `LC_ALL=C grep -c m4i-l2 /tmp/m4i-l4-app.log` = **0** | 不是「没收到」的反证：release 默认 filter 是 `warn`，offer 事件是 `info!`（§8.0 那条结构性口径） |

### 26.1 本轮桌面 `.app` 编了**三**发（动作记录，不是读数）

本档的规矩是「一档一次合法重编」。这一档实际起了三发，如实记：

1. 切 UN 后端（`5186644`）之后那一发；
2. 我那条坏探针把构建门判成**不可证伪的绿**（用 `strings -a | grep -cF` 数中文常量 ⇒ 恒 0，同 §7.5 那个坑，本轮又踩一次），
   探针改成 `LC_ALL=C grep -aFc` 后重跑那一发；
3. 补上系统授权请求（`c747303`）那一发 = 现在跑着的 `9daad19f`。

前两发的 mtime 已被第三发原地覆盖，**取不回读数**，所以这三发的存在性是我的动作记录，能证的只有 §26.0 那一行。
规矩被破在这里，不在读数里找补。

### 26.2 §25.4 ①（发送侧卡片名）— 载体级 **PASS（判据限定在占位名）**

发（手机，真实 UI，无捷径）：CDP 点环上第二枚 `.dev-node lan friend` ⇒ 抽屉起来、`附件…` 现读 `disabled=false`
⇒ 页内 `click()` ⇒ `mCurrentFocus=com.android.documentsui/.picker.PickActivity` ⇒ `uiautomator dump` 取
`text="m4i-l2.txt" bounds="[222,1788][399,1845]"` ⇒ `adb shell input tap 310 1816`（23 B 一发）。

**两帧读数**（CDP 现读 `innerText` 与卡片节点）：

| 帧 | 卡片标题 | chip |
| --- | --- | --- |
| 发完 5 s | `m4i-l2.txt` | `发送中` / `今天 11:52` |
| ≈55 s 后 | `m4i-l2.txt` | `失败：对方拒绝接收，或在确认等待里超时` |

对照 §25.4 ① 那格的原读数 `raw%3A%2Fstorage%2Femulated%2F0%2FDownload%2Fm4i-u104b.txt`——同一条腿、同一个 `附件…` 按钮、
同一份 DocumentsUI，标题这轮是干净文件名。修复点在 [state.js:283](../../crates/app/ui/src/state.js) `directFileName`
（解百分号后再取尾段），调用点 [store.js:407](../../crates/app/ui/src/store.js)，注释就写着「fileName 只是占位，真名以回包为准」。

⇒ **结掉的是占位名那一半**。`ae81a6d` 同时改的另一半——**成功 ack 回来后以线上申报名覆盖卡片名**——本轮**没跑到**：
桌面屏锁、确认门没人点，这一发停在超时帧上。这是**环境阻塞（≠PASS ≠FAIL）**，既不给 ① 的另一半记绿，也不当反证。

**顺带证到的一条**（不是本轮判据，但省下一档一次猜测）：`DIRECT_DECLINED` 在这条腿上只有**两个**来源——ack 窗到顶、
或对面回 `Ack{ok:false, why:None}`（[direct.rs:496-510](../../crates/app/src/lan/direct.rs)）。两条都以
**连上、帧写成功、字节写成功**为前提：帧写失败走 `DIRECT_TOO_LONG` / `DIRECT_UNREACHABLE`，字节写失败走
`DIRECT_UNREACHABLE`（同文件 `:462-494`）。所以那枚超时帧本身就说明**桌面直连服务接了这条连接、把 23 B 收完了**，
取不到的只是它对确认门做了什么——不需要读桌面日志，也不需要屏解。

### 26.3 §22.4 ④：UN 后端 + 授权请求**已进产物**；「到人眼前」这一格本轮**未证**

用户拍的板是「开 `preview-macos-un`（推荐），付一次 `.app` 重编」。落码两发：
`5186644`（[Cargo.toml:65](../../crates/app/Cargo.toml) `notify-rust = { version = "4.18.2", features = ["preview-macos-un"] }`，
锁里 `mac-usernotifications 0.3.1`）+ `c747303`（[platform.rs:158](../../crates/app/src/platform.rs) `request_notify_auth`
接线点 [lib.rs:245](../../crates/app/src/lib.rs)）。**两层钉 + 一层产物**，全绿：

* 离线判据 `cargo test -p app --test notify_backend`（本轮**现跑**）：**5 passed / 0 failed**——
  `app_manifest_opens_the_un_backend_for_macos`、`the_un_backend_is_actually_resolved_in_the_lock`、
  `the_plugin_and_the_app_share_one_notify_rust`、`the_macos_gate_does_not_leak_into_android`、
  `someone_actually_asks_macos_for_authorization`（这一条是 TDD 先红的，RED 话术见提交）。
* 产物链接面（现读）：`otool -L` 里 `UserNotifications.framework` 命中 **1**。
* 产物文案面（现读，字节级）：`LC_ALL=C grep -aFc '通知授权被用户拒了'` = **1**。构建门
  `scripts/m4/desktop_bundle.sh` 收进了这两条（`:174` 的 `UN_HITS`、`:182` 的 `AUTH_HITS`，尾巴 `:185` 那行把两个命中数一起打出来），
  本轮跑它那一发的全绿行记的是这两个数**都 > 0**；上面那两枚「1」是收尾时对同一个产物**复量**的绝对值。
  **本轮没有为核对这两条读数再编一发**——那个脚本会 `cargo tauri build`（`:108`），跑第二次就是多破一次重编。
* 前端与仓库门（现跑）：`npm test` = **366 pass / 0 fail**（含四条 `directFileName` 与 LAN 卡片名判据）。

**然后载体上出了这一行**——pid 4868 起来不到两秒，stderr **第一行**就是：

```
2026-10-22T03:29:59.795774Z  WARN 通知授权被用户拒了：桌面横幅不会再出现，去系统设置的通知里为 oschat 打开
```

（本地 11:29:59；这台机 `date +%z` 现读 `+0800`。这枚 warn 只可能来自 [platform.rs:163](../../crates/app/src/platform.rs)，
而那条分支要求 `request_auth()` 回的是 **`Ok(false)`**——按 `mac-usernotifications-0.3.1/src/auth.rs`，
`Ok(false)` 是系统 completion handler 答了 `granted=false`；出错才是另一句 `通知授权请求没成`。
时序现读：`ps -p 4868 -o lstart=` = **`Thu Oct 22 11:29:58 2026`** ⇒ WARN 落在启动后 **≤2 s** 内，是 setup 那一发的回响，
不是后来哪次操作触发的。）

**且那一下没有弹窗**：这台机器上没人点过拒绝。屏锁那一读本轮早些时候取过（11:24 与启动那一刻都是 `locked=0`，
`locked=1` 是本轮后半段才出现的），`lsappinfo front` 现读 `ASN:0x0-0x1001:` 也不是 oschat
⇒ 弹窗本体根本没出现过，而不是「弹了被人点了否」。

**根因未定**，两条候选摆着，屏锁期间分不开：
【**§26.8 现读把这一段往前挪了一步**：借 `RUST_LOG` 不重编就读到了 crate 自己那行 trace——`granted=false, err.is_null=false`，
即这一发**是带着 NSError 回来的**。而 `auth.rs` 的 completion block 把 NSError 丢了，一个字没往上送
⇒ **H1、H3 两条都没被证实，也都没被证伪**（`err` 的 domain/code 本机仍看不见），
但「那一行 WARN 在指认成因」这件事已经被证实是**假话**，§26.8 已落码改掉（进产物要下一次合法重编）。
下面两句原话一字不动留着，它们记的是当轮能看到的限度。】
【**§26.9 把这一段整个换掉了**：统一日志里 daemon 两发启动都回 `[app-<hash>] Entitlement 'com.apple.private.usernotifications.bundle-identifiers' required…`
+ `requestAuthorization not allowed: com.oschat.app`，而 `codesign -dvvv` 现读这发产物的签名标识符 = 那枚 `app-<hash>`（`flags=0x20002(adhoc,linker-signed)`、`Sealed Resources=none`、`Info.plist=not bound`；`codesign --verify --deep --strict` 回 `code has no resources but signature indicates they must be present`）
——**打包器没跑 codesign**（`bundle.macOS` 整段缺失）。拒绝发生在 daemon 鉴权层、在查 consent/系统设置**之前**
⇒ **H1、H3 两条一起退役**（不是「都没证据」，是问错了对象），`err.is_null` 那半截也不再是需要 `launchctl setenv` 才能读的东西（`hasError: 1` 在系统侧那行就有，两发都出）。】

* **H1** 系统里这个 bundle id 已被记成 Denied。候选污染源：`/Applications/oschat.app`——现读存在、
  `Oct 20 08:15`、可执行文件 **`Contents/MacOS/app`（49,849,344 B）**、id 同为 `com.oschat.app`，是 §22 之前那一发旧载体。
* **H3** 在 `setup` 闭包里、应用尚未激活时调 `requestAuthorizationWithOptions`，UN 直接答 false 而不弹。

**系统侧状态本机读不到**（这条要钉住，免得下一档又去撞）：`TCC.db` 与 `group.com.apple.usernoted/db2` 都 Operation not permitted、
`ncprefs` 里 oschat **0 命中**（这条是弱证，别当读数）⇒ **应用自己那行 WARN 是这台机器上唯一可用的授权取证面**
（【§26.8 收窄：这一句在「不加 `RUST_LOG`」的前提下才成立——加上之后 crate 那行 trace 也是取证面，且不重编就读得到】）。
排除掉的三条污染候选（全现读）：在跑的这发 bundle `xattr -l` 只回 `com.apple.provenance`（值为空）、**没有 `com.apple.quarantine`**；
`PlistBuddy Print :LSUIElement` 回 **Does Not Exist**；`hdiutil info` 里 `/Volumes` 命中 **0**（没有残留挂载的同名 app）。
但 `/Applications/oschat.app` 那枚旧发的 `CFBundleIdentifier` 现读就是 **`com.oschat.app`**（与本发同 id）、
`CFBundleExecutable` 现读 **`app`** ⇒ H1 那个「同 id 的旧载体把系统记成 Denied」的嫌疑**排除不掉**，只能靠处置它或读系统设置来分。
（【§26.9：这句当时成立的两个前提都被推翻了——拒绝发生在 daemon 鉴权层，**根本没查到那枚旧发**；且 `ncprefs` 那面本机读不到（`defaults export` 回 42 B 空 plist，无结论）。
嫌疑不用排除了，因为它不是本案的因。】）

⇒ **④ 既不记 PASS 也不记 FAIL**：机制面（后端 + 请求 + 三层钉）已进产物并复核；
「前台也出横幅」「后台仍出横幅」这两格在拿到系统点头之前**结构性跑不了**。
【**§27 就地更正**：系统点了头——重签那一发（pid 2522）在统一日志里回的是 `didGrant: 1 hasError: 0`，daemon 那三行拒绝 0 命中。
这一句当时的判断（「结构性跑不了」）在它自己的载体上是对的，拦路从这一发起换成**只剩屏锁**；两格仍未判，原话一字不动留着。】
下一档若仍取不到授权，按「验收缺陷可登记不阻塞收尾」把 ④ 收口为**登记**，
桌面横幅在**这台机器**上记为未证——**这不是产品缺陷的证据，是取证面缺失**。

### 26.4 ③（成功侧零可观测）本轮被动了一半

`c747303` 之后**拒绝侧有了一行 warn**（就是 §26.3 那一枚，载体上真打出来了）；
**成功侧仍旧什么都没有**——`show()` 的返回值仍被上游吞掉。⇒ ③ 的登记**继续留着**，只是措辞要收窄成「成功侧」。

### 26.5 下一档要跑的四件事（**§26.9 后：②④ 已作废或结掉，要先问的只剩 ①，③ 与 ① 同车**）

| # | 事 | 为什么先问 |
| --- | --- | --- |
| ① | 人工解锁桌面 → 复跑 §25.2 那五步（接受腿走 `m4g_ui press`，**禁用 `m4i_click`**） | 屏锁是本轮全部桌面格子的唯一拦路；这一发同时能补 ④ 的后台回归与 ① 的另一半（回包名覆盖）。**§27 之后这一条更硬了**：授权侧已经结掉（`didGrant: 1`），拦路**只剩屏锁**——解锁之后 ④ 那两格第一次具备可跑条件（「前台」那一格还要把 oschat 切到前景）。**§28 换了这一条的判据口径**：那五步里「横幅成没成」改读统一日志（`subsystem == "com.apple.unc"` 的 `Presenting … as banner` 行，零重编、见 §28.1），AX 树只承担**标题/正文两枚文案判据**——日志里没有文案（§28.4①）⇒ 取证成本又降一格，解锁仍是前置。**【§29 换了这一条的判据形状、并把动作加严】**：「横幅成没成」不是读 `Presenting` 那一行，而是 §29.3 那条**两行组合**（`Presenting` 有 + 同 ident 其后 ≤1 s 无 `muted by display state`）——单行在屏锁/灭屏时**会假阳**；且**解锁后必须现造一发**，13:18:36 那一发已作为存储记录躺在 NC 里，解锁不会重挂它的横幅 |
| ② | ~~处置 `/Applications/oschat.app` 那枚旧发（删 / 改名隔离），或在系统设置里为 oschat 打开通知后重启一发再问一次授权~~ **【§26.9 作废——两个动作都撞不到成因】**：拒绝发生在 `usernotificationsd` 自己的连接鉴权层（那枚签名标识符 `app-<hash>` 对不上 `com.oschat.app`），**根本没查到那枚旧发、也没查到设置里任何一格**；换要做的只有一件——下一次合法重编带上 `bundle.macOS.signingIdentity`，再在产物上复量 `codesign -dvvv` 的 `Identifier=` | 动的是**这台机器的应用目录与系统设置**，不是本工作树；本轮只读数、未动。**§26.9 之后这一条已不需要问**（不做就是了） |
| ③ | §25.4 ②（桌面看得见 LAN 对端）——`m4g_ui` 需要加层级/父上下文输出才能分开那两枚同字 `华为手机`。**工具腿已由 §26.7 落码并验完**（`hier` 那一面），剩的只有「屏解了读一次」 | 与 ① 同车：屏不解，AX 面回 0 行，改了工具也读不到 |
| ④ | ~~读那一发的 **NSError**（domain / code / localizedDescription）——`launchctl setenv RUST_LOG mac_usernotifications=trace` 后从 LaunchServices 路径重起一发~~ **【§26.9 结掉，且不必动会话环境】**：统一日志两条谓词（按 bundle id + 按 `com.apple.usernotificationsd` 子系统）就把那一发的**内容与后果**都读到了——`hasError: 1` 在系统侧那行两发都出，拒绝原因直接写在那三行里；**`entitlement` 那行不含我们的 bundle id**，所以只按 bundle id 过滤会 0 命中（这条姿势记在 §26.9） | 动的是**这台机器的会话环境**（对所有后续 GUI 启动生效，直到 unset 或重启），本工作树外的副作用；本轮只做直接 exec 那一发（§26.8），没设过这个环境变量。**§26.9 之后这一条不必再问** |

### 26.6 卫生与本轮台账动了哪几处

* 设备/机器侧动作：一次 debug APK 覆盖装机（`adb install -r -t`，回显 `Success`，那条命令耗时 12 分 29 秒——1.2 G 一发走的是
  streamed install）、一次 `am start`、一次同参数 `adb forward`、三次真实点击（环上节点、`附件…`、DocumentsUI 那一行）、
  一次 `adb push` 到 `/sdcard/Download/`。**没动网络、没动系统设置、没删任何应用**。
* 仓库外残留：`/tmp/m4i-l2.txt`（23 B）与设备上同名那枚；`/tmp/m4i-l4-app.log`（2,802 行，**含上游 WARN 里 Debug-print 的
  `NetworkIdentity`** ⇒ 永不进档；本节只引了它第一行，那一行里没有凭证面）；`/tmp/m4i_u104_poll.log` 等旧探针输出。
* CDP 口收尾：`adb forward --remove-all` 后 `adb forward --list` **空**（rc=0），与 §22.6 / §25.5 同形。
* 台账动**五处**：§7.4 表 U103/U104 那行（就地更正那句「从不请求授权」）、§22.4 表 ③ 行、§22.4 表 ④ 行、
  §23.4 那条「本轮不动依赖 feature」（现由 §26.3 作废）、§25.4 表 ① 行——**并新增本节**。原句全部一字不动留着。
  **§2 勾框计数不变**（`grep -c '^- \[ \]'` = 0、`grep -c '^- \[x\]'` = 24，本轮没有新结掉的 U 格；
  ①④ 是登记项不是 U 格，④ 那一格本来就已勾的是 §22.1 那发 U103）。
* 卫生门 `cargo test -p osnet --test archive_hygiene` **现跑 = 5 passed / 0 failed**。
* **不进档**：设备序列号、`lan-…` 那串每安装唯一设备号与由它派生的 blob 目录名、热点网关 MAC、匹配码、`secret` / `device_token`、
  本轮圈子名。`oschat.toml` **一次没读**；`lan.json` 本轮**没读**。

### 26.7 收尾段（屏锁没解，本轮只在工具面上推进）· 2026-10-22 12:04–12:07

桌面 `.app` 这一段**一发没编**（§26.1 那三发之后计数不再涨）。四条现读、一节工具腿、一条 U137 复量。

| 项 | 读数 | 取法 |
| --- | --- | --- |
| 屏锁 | `locked=1 onConsole=1` / 本地 12:07:15 | `/tmp/m4lock` **要跑不要 `cat`**——那是 53,576 B 的 Mach-O，`cat` 出来是一坨段名 |
| 桌面载体 | pid 4868 仍在跑、`lstart` 不变 `Thu Oct 22 11:29:58 2026` | `ps -p 4868 -o lstart=,etime=`（`etime` 现读 34 分，活值不当锚点） |
| oschat AX 面 | `m4g_ui 4868 fields` = **0 行**、`m4g_ui 4868 hier` = **0 行** | 新命令在同一棵树上同样回空 ⇒ 不是命令写错，是树不吐 |
| **Finder AX 面** | `m4g_ui 547 fields` = **123 行**（同一屏锁、同一台机、同一次会话里） | 这一条把 §22.5 第 1 条那句「连带毒化」**收窄**——本机 AX 会话活着，不吐的是 oschat 自己的 WKWebView |

**#332 的工具腿落地**：`/tmp/m4g_ui.swift` 加了一条 `hier`，每行多打 `path=`（结构索引，`0.3.1.…`）、`names=`（最近四层有名祖先）、
`pos=` / `size=`（`AXValueGetValue` 解 `AXPosition` / `AXSize`）、`ident=`（`AXIdentifier`）。三条验据全现跑：

1. **既有命令一字没动**：`fields` 与 `enabled` 在同一棵活树（Finder 547）上新旧二进制 `diff` = **0 行**、`cmp` 通过
   ⇒ 之前所有 `m4g_ui … fields` 读数换到新二进制可逐字节复现，`press` / `setv` 的编号也没漂（同一个 `collect()`、同一次遍历序）。
2. **新面不是死代码**：Finder 123 行**全**带 `path=0.…`、`pos=` 无一为 `?`；同字那族 `title='标签…'` 共 **19 行 → 19 条唯一 path**
   ⇒ 两枚同字 `华为手机` 在这一面上分得开（② 要的正是这个）。
3. **`ident=` 不可指望**：Finder 那 123 行里 `ident=''` **全空**（原生 AppKit 不填）。⇒ 真到判 ② 时按 `path` + `names` + `pos` 走，`ident` 只算附带。

旧二进制留在 `/tmp/m4g_ui.bak-20261022`（80,120 B / 12:05），装上去的那发 82,568 B / 12:07。

**没走的那条路，记下来免得下一档再撞**：`target/debug/bundle/macos/oschat.app/Contents/MacOS/oschat` 现读 **164,301,880 B / `Oct 21 15:51`**——
**早于 §23 与 §25 那两批源码改动**；它和 `target/release/…` 那发的 `CFBundleIdentifier` 现读**同为 `com.oschat.app`**（`PlistBuddy` 两读），
而单实例插件挂在 [lib.rs:115](../../crates/app/src/lib.rs)（`cfg(not(target_os = "android"))`，debug 同样编进去），
第二实例认出同类后直接 `exit(0)` ⇒ **启 debug 那发不会多出第二个 UI，只会把在跑的 release 窗顶出来**；
再叠上屏锁期间 debug 一样不吐树 ⇒ 换 debug 载体对 ② 一点用没有，**不为此烧重编**。

**U137 复量**（本轮新读，不搬 §21 那句话）：`~/projects/github/EasyTier` 里 `git fetch --tags` 之后
`git ls-remote --tags origin` 尾部 = `v2.6.1 / v2.6.2 / v2.6.3 / v2.6.4 / v2.7.0`——**上游最新仍是 `v2.7.0`**，
与我们这一发 pin 同一版（[Cargo.lock:1938](../../Cargo.lock) `?tag=v2.7.0#8b7f1f0196…`）
⇒ U137 继续记**环境阻塞（≠PASS ≠FAIL）**：没有新 tag，就没有可判的格，这一格不欠产品任何东西。

⇒ **② 与 ④ 的「到人眼前」两格本轮仍未判**，拦路的还是同一条：屏锁。§26.5 那两件要先问的事**一件没动**——
本轮没有解锁、没有动 `/Applications`、没碰系统设置、没换网。
台账在 §26.6 那句「五处」之后**又就地改了两处**（§26.0 桌面 AX 那一行、§22.5 第 1 条那句「连带毒化」），**§2 勾框计数不变**。

### 26.8 §22.4 ③④：授权那一发的**成因面不重编就能读到**，读到的结论是「我们那行 warn 是假话」· 2026-10-22 12:11–12:18

**这一步一分钱重编没付**，路径记下来给下一档省一次猜测（三处都现读，别照抄别处的常见说法）：
[lib.rs:39](../../crates/app/src/lib.rs) 先吃 `EnvFilter::try_from_default_env()`（release 默认是裸 `warn`，`RUST_LOG` 是显式 opt-in）；
桌面那发走 `tracing_subscriber::fmt()…init()`，而 `tracing-subscriber-0.3.23/src/fmt/mod.rs:518` 的 `init` 转 `:503` 的 `try_init`，
后者调 `util::SubscriberInitExt::try_init` → `util.rs:68-74` 装 `tracing_log::LogTracer::builder().with_max_level(LevelFilter::current().as_log()).init()`
（feature `tracing-log` 由 `default` 带上，`cargo tree -p app -e features -i tracing-subscriber` 现读该分支在）
⇒ **crate 内部走 `log` 的记录会桥进我们的 tracing，且 `log` 侧那道静态 level 闸按当前 subscriber 的 max-level hint 放开**
（EnvFilter 里有 `trace` 指令 ⇒ hint 是 TRACE，所以那行 TRACE 出得来）。
所以 `mac-usernotifications` 自己的 TRACE 面**当场就能取到**，不必换后端、不必加自检出口、不必编第四发 `.app`。

filter 只取**带 target 的指令**：`RUST_LOG="mac_usernotifications=trace,app::platform=warn"`——没有任何无 target 的指令，
不匹配的 target 就整条被丢（含上游那条 Debug-print `NetworkIdentity` 的 WARN，那是 §8.0 那条卫生口径碰不得的一发）。
现读 `/tmp/m4i-l5-un.log` = **9 行 / 656 B**，`LC_ALL=C grep -aFc NetworkIdentity` = **0**。

**那一发的两行**（同一次启动、相隔 17 µs，本地 12:11:41；`date +%z` 现读 `+0800`）：

```
2026-10-22T04:11:41.314622Z TRACE authorization completed (granted=false, err.is_null=false)
2026-10-22T04:11:41.314639Z  WARN 通知授权被用户拒了：桌面横幅不会再出现，去系统设置的通知里为 oschat 打开
```

**机制面**（`mac-usernotifications-0.3.1/src/auth.rs`）：completion block 只把 `granted.as_bool()` 发回来，
那块带进来的 **NSError 一个字都没往上送**（crate 自己在 trace 里打了个「是不是 nil」）。
⇒ `Ok(false)` 只等于「系统这一发答了 false」，**不等于「有人点了否」**；而产物里那句 warn 把责任派给了一个从没点过任何东西的人。

**对 §26.3 那两条候选的影响，说准**：H1（系统已记成 Denied）预言的是「答一个干净的 false」，
这一发**是带着 NSError 回来的**（`err.is_null=false`）——那是 H1 那句话里没有的一条账。
但 err 的 domain/code 我们看不见（crate 丢了），所以 **H1 既没被证实也没被证伪**，H3 同样站着。
**能确证的只有一条**：那一行 warn 没有资格指认成因。⇒ ④ 的账从「成因未定」变成两格：**已确证的假话文案**（本节落码）+ 仍未定的成因。

**「直接 exec 才这样」排除掉了**：同一发改用 LaunchServices `open` 起来（pid **58016**，`lstart=Thu Oct 22 12:12:17 2026`），
stderr 里那句旧 warn 命中 **1** ⇒ `Ok(false)` 在正规启动路径下同样出。
**caveat 要留着**：`open` 那一发没继承 `RUST_LOG` ⇒ 它的 `err.is_null` **没读到**，两条路径共读的只有 `granted=false`。

**要拿到 NSError 就得 `launchctl setenv RUST_LOG …`**——动的是这台机器的会话环境，本工作树外的副作用 ⇒ **本轮没做**，
已作为 §26.5 表 ④ 登记（要先问）。

**落码（TDD 一轮，红绿都现跑）**：钉三件事——不指责任人、说得出「分不出」、构建门 grep 同一枚锚点。
* RED：`cargo test -p app --test notify_backend` = **5 passed / 1 failed**（exit 101，panic 话术「这个分支没资格指责任人」）。
* GREEN：同一门 = **6 passed / 0 failed**；扩到整 crate `cargo test -p app` = **134 passed / 0 failed**。
* 三处同车：[platform.rs:166](../../crates/app/src/platform.rs) 文案、
  [desktop_bundle.sh:182](../../scripts/m4/desktop_bundle.sh) 的 `AUTH_HITS` 锚点、新增那条测试。
  新锚点串 = `通知授权没拿到`（离线现读 `LC_ALL=C grep -aFc` 在源码里 = 1），`bash -n` 那个脚本 rc=0。

**进产物要下一次合法重编**（这条按 §「验收缺陷可登记不阻塞收尾」记，不假装已收口）：
现读 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`（**32,319,744 B / `Oct 22 11:27`**）里
旧串 `通知授权被用户拒了` 命中 **1**、新串 `通知授权没拿到` 命中 **0** ⇒ **在跑的这发载体仍打旧话**，
本轮**没为它编第四发**。构建门每次都先 `cargo tauri build`（`:108`）再 grep，验的是它自己新编的那发 ⇒ 不会因旧产物判红；
但**任何人拿旧产物手动复量这一格，锚点已换，串要用新的**。

**§22.4 ③ 的口径又窄了一次**：拒绝侧的可观测面**不只是我们那行 warn**——crate 的 trace 行也读得到，且不用重编（本节就是证据）；
**成功侧仍旧什么都没有**（`show()` 的返回值仍被上游吞）。⇒ ③ 继续挂着，但下一档再撞这条时，先试 `RUST_LOG` 那条路。

**台账动了六处**：新增本节；就地改 §22.4 表 ③ 行、④ 行、§26.3「**根因未定**」那句（加一条 §26.8 指针）、
§26.3「应用自己那行 WARN 是**唯一**取证面」那句（收窄成「不加 `RUST_LOG` 的前提下」）、
§26.5（三件事改四件事 + 新 ④ 行 + ③ 行标上「工具腿已由 §26.7 落码」）。
**§26.3 里那两行原话、那条 WARN 引文、以及 `grep -aFc '通知授权被用户拒了' = 1` 那一读，一字不动留着**——它们记的是当时的载体与当时的文案。
**§2 勾框计数不变**（现跑 `grep -c '^- \[x\]'` = **24**、`grep -c '^- \[ \]'` = **0**；③④ 是登记项不是 U 格）。

* 设备/机器侧动作：**零**。没解锁、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没编 `.app`。
  唯一的进程动作是把 §26.3 那发载体退出后用 `open` 重新拉起（pid 58016，默认 filter）。
* 不进档：`secret` / `device_token` / 匹配码 / 设备序列号 / `lan-…` 每安装唯一设备号 / 热点网关 MAC / 圈子名；
  `/tmp/m4i-l6-open.log`（现读 **599 行**，`NetworkIdentity` 命中 **1**）**永不进档**，本节只引了它那一枚 warn 的命中数；
  `oschat.toml` **一次没读**；`lan.json` 本轮**没读**。
* 卫生门 `cargo test -p osnet --test archive_hygiene` **现跑 = 5 passed / 0 failed**。

### 26.9 §22.4 ④ 的**成因读到了**：daemon 按签名标识符认归属，而这发产物只有链接器那枚 `app-<hash>` adhoc 戳 · 2026-10-22 12:11–12:36

**又一分钱重编没付**，而且这条比 §26.8 那条更直接：拿统一日志（`/usr/bin/log show`）读 `usernotificationsd` 自己怎么说。
两条谓词都要，少一条就读不全——**这是本节唯一值得抄进下一档的取证姿势**：

* `/tmp/m4i-l7-un.log`（按我们的 bundle id 过滤）：现读 **2,620 行 / 382,631 B**，`not allowed` 命中 **4**，
  daemon 自己的 handle 去重后 **1 种**，`didGrant` 命中 **2**。
* `/tmp/m4i-l8-d.log`（按 `com.apple.usernotificationsd` 子系统过滤）：现读 **22 行 / 4,332 B**，
  `not allowed` **4**、`bundle-identifiers` **4**、handle 去重 **1 种**。
* **为什么非要有第二条**：`entitlement` 那行里**不含** `com.oschat.app` 这个串（它报的是缺哪条私有 entitlement，handle 是 `app-<hash>`），
  所以第一条谓词里它 **0 命中**（现读 `grep -c 'bundle-identifiers' m4i-l7-un.log` = **0**）。只看 l7 会漏掉整条根因。

**daemon 那两发的原话**（同一次启动三行一组，本地 12:11:41.315；pid **57210** 直接 exec、**58016** 走 LaunchServices `open`）：

```
2026-10-22 12:11:41.315 E  usernotificationsd[456:1bb4f4f] [com.apple.usernotificationsd:Connections] [app-<hash>] Entitlement 'com.apple.private.usernotifications.bundle-identifiers' required to request user notifications
2026-10-22 12:11:41.315 E  usernotificationsd[456:1bb4f4f] [com.apple.usernotificationsd:Connections] [app-<hash>] setObservingUserNotifications not allowed: com.oschat.app
2026-10-22 12:11:41.315 E  usernotificationsd[456:1bb4f4f] [com.apple.usernotificationsd:Connections] [app-<hash>] requestAuthorization not allowed: com.oschat.app
```

`12:12:17.239`（`1bb5974`）那组**逐字相同**，只有时间戳与 queue id 变 ⇒ **两条启动路径回的是同一句话**，
§26.8 留的那个 caveat（「`open` 那一发没继承 `RUST_LOG` ⇒ `err.is_null` 没读到」）在这里被**系统侧那行补上了**：

```
2026-10-22 12:11:41.315 Df oschat[57210:1bb5178] [com.apple.UserNotifications:Connections] [com.oschat.app] Requested authorization [ didGrant: 0 hasError: 1 hasCompletionHandler: 1 ]
2026-10-22 12:12:17.239 Df oschat[58016:1bb5909] [com.apple.UserNotifications:Connections] [com.oschat.app] Requested authorization [ didGrant: 0 hasError: 1 hasCompletionHandler: 1 ]
```

（在 l7 的 **2064** 与 **2197** 行；`hasError: 1` 与 §26.8 那发读到的 `err.is_null=false` 对得上——**两发都有 NSError**，不是只有直接 exec 那发。）

**根因（这一条是读数，不是推断）**：`usernotificationsd` 按调用方的**签名标识符**认归属，而这一发产物的签名标识符根本不是 `com.oschat.app`。
三个名字现读在一起看：

| 面 | 现读 |
| --- | --- |
| Info.plist `CFBundleIdentifier`（`plutil -extract` 现读） | `com.oschat.app` |
| `codesign -dvvv` 内层可执行文件 | `Identifier=app-<hash>`、`Signature=adhoc`、`TeamIdentifier=not set` |
| `codesign -dvvv` `.app` 整包 | **同上，一字不差**：`Identifier=app-<hash>`、`flags=0x20002(adhoc,linker-signed)`、`Sealed Resources=none`、`Info.plist=not bound`【**§27 新鲜度注**：这一行与上一行都是**重编前**那代发物的读数；§27 那次合法重编之后同样的四条读数是 `com.oschat.app` / `0x2(adhoc)` / `version=2 rules=13 files=1` / `entries=18`。原读数留着记的是当时那发】 |
| daemon 日志里的 handle | `[app-<hash>]`——**和签名标识符同一个串** |

`flags` 里那枚 **`linker-signed`** + `Sealed Resources=none` + `Info.plist=not bound` 三条同指一件事：**打包器一个 `codesign` 都没跑**，
产物停在链接器自动打的那枚 adhoc 戳上，标识符是 `<crate>-<hash>` 这种形态。
独立复核：`codesign --verify --deep --strict` 现读回
`target/release/bundle/macos/oschat.app: code has no resources but signature indicates they must be present`（这发产物连「整包签过」都算不上）。
上游代码对得上：`tauri-bundler-2.10.2/src/bundle/macos/sign.rs:19-44` 的 `keychain()` 在没有 `signingIdentity` 时走 `:41-42` 回 `None`，
`app.rs:117-119` 那个 `else if let Some(keychain)` 整段跳过（含 `:122-125` 把 bundle root 追加进签名单、`:132` 那次 `sign(&keychain, sign_paths, settings)`）⇒
**我们那份 `tauri.conf.json` 里 `bundle.macOS` 整段都不存在**，所以从来没有身份、也就从来没有整包签名。
于是 daemon 把这次调用看成「**替另一个 bundle 申请**」，要的是私有 entitlement `com.apple.private.usernotifications.bundle-identifiers`，
我们没有，就在**它自己的连接鉴权层**当场拒了。

**这条把 §26.3 那两条候选一起 retire 掉了**（不是「都没证据」，是「问的都是错的问题」）：
拒绝发生在 daemon 鉴权层，**在 consent 表与系统设置查表之前**——
所以 H1（「系统里这个 id 已被记成 Denied」）与 H3（「`setup` 闭包里应用未激活 ⇒ UN 直接答 false 不弹」）
**都不是这一发的成因**：那两行 `not allowed: com.oschat.app` 里被拒的对象是请求，不是设置项，`/Applications/oschat.app` 那枚旧发根本没被查到过。
⇒ **产物里那句「去系统设置的通知里为 oschat 打开」从来不可能修好这件事**——它比 §26.8 认下的那条假话更进一步：连指路的都是错路。

**排除掉的一条误读**：§26.8 之后我曾把 `_LSBundleCopyOrCheckNode: cached node not found … returned -43` 那五条记在 l7 名下——**归因错了**。
现读：`grep -c 'returned -43'` 在 l7 = **0**、在 l8-d = **5**，且只出现在**第一发**（直接 exec）那组时间戳里，`open` 那一发没有。
这一条不是成因，是 LaunchServices 首次登记那个新 bundle 时的缓存节点缺失；daemon 拒绝的两发里它都不在。**原处 §26.3 不改**（那记的是当轮读数面），更正落在本节。

**探针一发，结论是「读不到」，不作证据**：`defaults export com.apple.ncprefs` 现读回 **42 B 的空 plist**（`<dict>` 计数 **0**）
⇒ 这条面在本机**无结论**（既不能证 H1 也不能证其反），已按「别当读数」处理，导出文件 `rm -f` 清掉。
加上上面那句「拒绝在查表之前」，`ncprefs` 这条路对本格**结构性无用**，下一档不用再撞。

**修法（配置面一处，走上游声明的 adhoc 路）**：`crates/app/tauri.conf.json` 的 `bundle` 下补整段缺失的 macOS 块——

```json
"macOS": { "signingIdentity": "-", "hardenedRuntime": false }
```

选型理由，全部现读上游源码（不是照抄文档说法）：
* `signingIdentity: "-"` ⇒ `sign::keychain()` 走 `:37-40` 那个分支拿 `Keychain::with_signing_identity("-")`，
  `tauri-macos-sign-2.4.1/src/keychain.rs:207` 那个 `sign` 在 `:221` 拼出 `codesign --force -s - <path>`（`Command::new("codesign")` 在 `:228`、`codesign.arg(path)` 在 `:239`），
  整条参数里**没有 `--identifier`**（现读 grep 空）⇒ 标识符由包内 `CFBundleIdentifier` 得来，
  正是我们要的 `com.oschat.app`；`app.rs:122-125` 把 bundle root **追加在最后**（frameworks/sidecars 先签，inside-out），`:132` 一次签完，整包会被签、`Info.plist` 会被绑定。
* **`dmg` 腿不炸**：`tauri-bundler-2.10.2/src/bundle/macos/dmg/mod.rs:195-196` 显式 `identity != Some("-")` 才自签 DMG
  （上游 issue 12288 那条「跳过自签」的规则）⇒ 我们 `targets: ["app","dmg"]` 两档都能过。
* `hardenedRuntime: false` 是**必需的搭档**：`sign.rs:68` 把 `target.is_an_executable && settings.macos().hardened_runtime` 传给 `codesign`，
  而 bundle root 那个 target 正是 `is_an_executable: true`（`app.rs:124`）⇒ 默认值会给它加上 `--options runtime`；
  `MacConfig` 的 `hardened_runtime` **默认 true**（`config.rs:658-659` `default = "default_true"`）。这发 app 现在没 runtime flag 是能跑的，
  我不在一次修身份的改动里顺手给它加一道新闸——上游对 adhoc 也就是这么建议的。
* **键名写错会当场炸，不会静默无效**：`BundleConfig` 与 `MacConfig` 都是 `deny_unknown_fields`（`config.rs:1578`、`:615`），
  `macOS` 那枚是 `#[serde(rename = "macOS", alias = "macos")]`（`config.rs:1697`）⇒ 本节这个键名是照着源码定的，不是猜的。

**判据分两半，故意不合并**（配置面离线判、产物面在字节上量，否则「配了身份」会被当成「落对了」）：

* 离线：`scripts/m4/desktop_residency_checks.mjs` 判据 ⑧ 现在对 `bundle.macOS.signingIdentity` 缺失/空串各判一条红，
  读数格就地带上 `signingIdentity="-"、hardenedRuntime=false`（**没新增格**，所以那条 `readings.length === 27` 的不变量还站着）。
  TDD：`crates/app/ui/test/desktop-residency-checks.test.js` 加两条——**RED 现跑 RC=1，恰好这 2 条红**；**GREEN RC=0，56 ✔ / 0 ✖**；
  判据跑真仓文件 **RC=0 / 27 条读数**。
* 产物：`scripts/m4/desktop_bundle.sh` 的 `assert_bundle_shape` 加了三行硬判——`codesign -dvvv` 取不到 `Identifier=` 判红；
  读数里含 `linker-signed` 判红（并单独说明**它和「签了但标错了名」是两种错法、修法不同**）；`Identifier` 不等于 plist 里那枚 `BID` 判红。
  取法避开旧坑：先把 `codesign` 输出收进变量再 `printf | sed`（不在管道上早关 grep，防 `pipefail` 下 SIGPIPE 141）。
  TDD：`crates/app/tests/notify_backend.rs` 钉这四个锚点——**RED RC=101（6 passed / 1 failed，话术「构建门里没有「codesign -dvvv "$BIN"」这一行」）**；
  **GREEN RC=0（7 passed / 0 failed）**；`bash -n` **RC=0**；`cargo test -p app` **134 passed / 0 failed**；`npm test --prefix crates/app/ui` **368 / 368 pass / 0 fail**。
* **新门对着现在这发产物 dry-run 判红**（这是本节最要紧的一条自证）：现读 `CS_ID=[app-<hash>]`、命中 `linker-signed` 分支、等值判**不等**
  ⇒ 这一格今天**确实会被自己拦下**，不是写了一行永远绿的判据。

**进产物要下一次合法重编**（按 §「验收缺陷可登记不阻塞收尾」记，不假装已收口）：
改的是 `tauri.conf.json` 与构建门，**盘上这发 `.app`（`Oct 22 11:27` / 32,319,744 B）里的签名一个字节都没动**——
我不擅自重签或删 `/Applications` 那枚，那是要先问的机器级动作。#333 那一次重编要同时带三件：§26.8 的新文案锚点、§23 的两处源码修复、本节这一枚签名身份，
重编后要在产物上复量 `AUTH_HITS > 0` **和**新读数 `签名标识符 com.oschat.app`。

**确证 / 未确证，分开写**：
* **已确证**：daemon 在两发启动路径下都回同一句「缺私有 entitlement」，且它认的那个标识符是 `app-<hash>` 而不是 `com.oschat.app`（以上全是现读）。
* **未确证**：重签成 `com.oschat.app` 之后 daemon 会不会放行、授权会不会真弹——**本机一次没测过**，要下一次重编 + 重启那一发才读得到。
  【**§27 测了，这一条已确证**：新载体 pid 2522 回 `didGrant: 1 hasError: 0`，daemon 三行拒绝在两个谓词面上各 **0 命中**；
  「真弹」那一半仍**没测**——屏锁（`locked=1`）下授权框与横幅都到不了人眼前，且这一发压根不需要弹（consent 已是 Approved）。原句留着。】
* **推断（标成推断）**：`<crate>-<hash>` 里的 hash 随构建变 ⇒ **通知身份跨构建不稳定**（同一台机器上每次重编都像一个新 app）。这条只有 linker 命名规则做旁证，没有第二次读数。
  旁证现读一组：产物 `CFBundleExecutable` = **`oschat`**，而标识符前缀是 **`app`**（`crates/app/Cargo.toml` 的包名）⇒ 那枚戳吃的是 **crate 名**而不是产物名，
  与 `<crate>-<hash>` 这个形态对得上；hash 那半截「随构建变」本机**没第二次读数可比**。

⇒ **④ 那两格（「前台也出横幅」「后台仍出横幅」）本轮继续不判**——不是环境阻塞也不可能是 PASS/FAIL，而是拦路换了：
从「授权 + 屏锁」变成「**下一次合法重编 + 屏锁 +（若要换装的位置）用户对装哪一发的决定**」。
§26.5 表 ④（`launchctl setenv RUST_LOG` 读 NSError）**这一档不必再问了**：NSError 的成因已经从 daemon 侧读到，不必动这台机器的会话环境。

**台账动了六处**：新增本节；就地更正 §22.4 表 ④ 行尾句、§26.3「H1、H3 两条都没被证实，也都没被证伪」那块（加 §26.9 指针，原话一字不动留着）、
§26.3 末句「只能靠处置它或读系统设置来分」（**这条路已被本节证伪**）、§26.5 小标题那句「要先问的是 ①②④」、§26.5 表 ② 行与 ④ 行（各划掉并写明为什么不必做）。
**§2 勾框计数不变**（现跑 `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**；④ 是登记项不是 U 格）。

* 设备/机器侧动作：**零**。没解锁、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没编 `.app`、没重签任何东西。
  全部取证是只读：`log show`、`codesign -dvvv`/`--verify`、`plutil -extract`、`wc`/`stat`/`grep -c`。
  唯一写盘的是 `defaults export com.apple.ncprefs` 那发探针输出（无结论，已 `rm -f`）。
* 不进档：`secret` / `device_token` / 匹配码 / 设备序列号 / `lan-…` 每安装唯一设备号 / 热点网关 MAC / 圈子名；
  签名标识符里那枚 hash 一并写成 `app-<hash>`；`/tmp/m4i-l6-open.log`（`NetworkIdentity` 命中 **1**）**永不进档**。
* 卫生门 `cargo test -p osnet --test archive_hygiene` **本节末再跑一次 = 5 passed / 0 failed**。

## 27. M4i-L-4 收尾段（§26.9 那半截进了产物，而且 daemon 这次**放行**了：授权侧第一次读到 `didGrant: 1`）· 2026-10-22 12:37–12:52

本档桌面腿唯一一次重编：`bash scripts/m4/desktop_bundle.sh` → **rc=0**、`M4g DESKTOP BUNDLE GATE PASS: 六步全绿`、
日志 `/tmp/m4i-l9-gate.log` 现读 **298 行**。三件载货都在**产物字节上复量**过，不是「源码里有」：

| # | 载货 | 旧产物（§26.8 / §26.9 现读） | 新产物（本节现读） |
| --- | --- | --- | --- |
| (a) | §26.8 那句不再替系统编故事的 warn | `通知授权被用户拒了` = 1、新串 = 0 | `通知授权没拿到` = **1**、旧串 = **0**（门自己数的那格：`授权文案命中 1 次`） |
| (b) | §23.1.2 那发自启失败文案（指对 plist 名） | `com.oschat.app.plist` = 1 | `LaunchAgents/oschat.plist` = **1**、`com.oschat.app.plist` = **0** |
| (c) | §26.9 那段签名身份 | `Identifier=app-<hash>`、`flags=0x20002(adhoc,linker-signed)`、`Sealed Resources=none`、`Info.plist=not bound` | `Identifier=**com.oschat.app**`、`flags=**0x2(adhoc)**`、`Sealed Resources version=**2 rules=13 files=1**`、`Info.plist entries=**18**` |

打包器这一发**真的跑了整包签名**（旧发一回都没有）：日志里 `Signing with identity "-"` 现读 **3 行**、`replacing existing signature` **2 行**（内层可执行文件一发、`.app` 整包一发），
外加一条 `Warn skipping app notarization, no APPLE_ID & APPLE_PASSWORD & APPLE_TEAM_ID or APPLE_API_KEY …`（本机没有那些环境变量；自签产物本来也不公证）。

**新门对产物的预言落地了**（这条是 §26.9 dry-run 的正面回执）：同一枚判据，§26.9 现跑对旧产物**判红**（`CS_ID=[app-<hash>]`、走进 `*linker-signed*` 分支）；
本轮对新产物**两个判红分支都不进**，⑤ 与 ⑥ 各打一条全绿、两条都带 `签名标识符 com.oschat.app`。⇒ 这条判据既不恒绿也不恒红，它跟着产物走。

**独立复核整包签名**（不靠门那句话）：`codesign --verify --deep --strict --verbose=2` 现读
`… oschat.app: valid on disk` + `… oschat.app: satisfies its Designated Requirement`，**rc=0**——
§26.9 那一发同样的命令回的是 `code has no resources but signature indicates they must be present`。
一条要划清：`flags` **仍是 `adhoc`**、`TeamIdentifier=not set`、`Signature=adhoc`。改掉的是「整包被 bundler 签过、资源被 seal、标识符与 plist 一致」这三件事，
**不是**「有了开发者身份」——spec §7 那条分发口径（出门要 Developer ID + notarize）一行没动。

**载体新鲜度**（这三枚替掉 §26.8 / §26.9 里那组旧读数）：

| 文件 | 现读 |
| --- | --- |
| `Contents/MacOS/oschat` | **32,149,952 B**、mtime `Oct 22 12:43:32 2026` |
| `Contents/Info.plist` | **1,821 B**、mtime `Oct 22 12:43:32 2026`（同一秒 ⇒ 与可执行文件同发写出） |
| `Contents/Resources/icon.icns` | 173,512 B、mtime `Oct 19 10:40:52 2026`（**没被动**，正常：图标不在重编范围内） |

`.app` **31M**、`target/release/bundle/dmg/oschat_0.2.0_aarch64.dmg` **13M**（门 ⑥ 那两格只抄的读数）。

### 27.1 头号读数：同一枚 `requestAuthorization`，daemon 从「拒」翻到「放行」

新载体一发：pid **2522**、`lstart` `Thu Oct 22 12:45:39 2026`，`open` 从 LaunchServices 路径拉起、**默认 filter、没设 `RUST_LOG`**。
取证姿势照 §26.9 那两条谓词（少一条就读不全）：

* `/tmp/m4i-l11-un.log`（`eventMessage CONTAINS "com.oschat.app"`，`--last 3m`）现读 **1,601 行 / 250,771 B**：
  `not allowed` = **0**、`bundle-identifiers` = **0**、`[app-<hash>]` 那形态的 handle 去重 **0 种**、`Requested authorization` = **1**。
* `/tmp/m4i-l11-d.log`（按 `com.apple.usernotificationsd` 子系统过滤）现读 **2 行 / 189 B**：表头 + 一条与本案无关的
  `usernoted[454:…] [com.apple.usernotificationsd:GroupService] Processing notification setting changes: <private>`。
  **§26.9 那三行一组的拒绝（`Entitlement … required` / `setObservingUserNotifications not allowed` / `requestAuthorization not allowed`）整个不见了。**

那一行 framework 侧的原话（就在 l11-un 里）：

```
2026-10-22 12:45:40.082 Df oschat[2522:1bcbc1b] [com.apple.UserNotifications:Connections] [com.oschat.app] Requested authorization [ didGrant: 1 hasError: 0 hasCompletionHandler: 1 ]
```

对照 §26.9 抄的那两发（pid 57210 与 58016）：同一位置、同一格式，值从 `didGrant: 0 hasError: 1` 翻成 **`didGrant: 1 hasError: 0`**。
同一窗口里 `grep -c '通知授权没拿到'` 与 `grep -c '通知授权被用户拒了'` 都 = **0**——授权这条路成功了，应用自己那句 warn 不该出现，它确实没出现。
顺带的归属读数，两头发现读对照（**这一条差点被我写宽，改窄成读数**）：
`NotificationCenter[534]` 在含我们 bundle id 的行里提及——l11 **24 行**、§26.9 那档的 `/tmp/m4i-l7-un.log` 同一取法 **0 行**；
而 RBS 侧的 handle `application.com.oschat.app.<n>.<n>` 在**两发里都在**（l7 去重 **1 种**、l11 去重 **2 种**，其中 `…21953098…` 那枚 l7 就有 = 上一发 `58016` 的登记）。
⇒ 系统里「哪个 app 在场」那一面（LaunchServices / runningboard）从来就按 bundle id 走，**签名标识符是另一回事**——
这恰好是 §26.9 那条根因的旁证：daemon 认的是签名，不是 LS handle；NC 那一面从 0 行变成 24 行，才是「归属被系统承认」的对照。

⇒ **§26.9 末句那个「重签后 daemon 是否放行本机一次没测过」现在测了：放行。**

### 27.2 一条白捡的收口：H1 从「问错了问题」升级为「正面排除」

`requestAuthorization` 回 `granted=1` 意味着系统对 `com.oschat.app` 的 consent 是 **Approved**——
entitlement 那层已经过了（27.1 的 0 命中就是这件事），若 consent 是 Denied，过了鉴权层只会回 `granted: 0` 且不弹。
所以 §26.3 那条 H1（「这个 bundle id 已被系统记成 Denied」）**不必处置 `/Applications/oschat.app` 那枚旧发也能排除**，
§26.5 表 ② 那条划掉的理由于是又多一条（原来只是「撞不到成因」，现在是「连嫌疑对象都不成立」）。

限度要留着，别把这条读成结格：**`didGrant: 1` 是授权读数，不是投递读数，更不是「横幅到人眼前」的读数**。④ 那两格一个字没结。

### 27.3 ④ 的拦路第三次换形：现读只剩屏锁

`/tmp/m4lock` **现跑**（要跑不要 `cat`）：`locked=1 onConsole=1`——本节内三次（约 12:44 起载体前、约 12:47 取证后、**12:51:09 落档前**）同读数；
`lsappinfo front` 现读 `ASN:0x0-0x1001:`，**不是 oschat**。
「前台也出横幅」那一格还额外要求应用真在前景，屏不解连前景都谈不上；「后台仍出横幅」那一格同样过不去（AX 面回 0 行）。
⇒ 拦路史：机制 + 取证面 → 授权 + 屏锁 → 重编 + 屏锁 → **只剩屏锁**（+「前台」那一格的前景）。
两格继续**既不记 PASS 也不记 FAIL**，按「验收缺陷可登记不阻塞收尾」挂着；这一档能推进的是**取证面已经通了**，下一档只要一次人工解锁。

### 27.4 ③（成功侧）改成「投递成功侧」——换面，不是收窄

授权的成功侧现在有面了：统一日志 framework 那行 `didGrant`，**不用重编、不用 `RUST_LOG`、不动这台机器的会话环境**。
**投递的成功侧仍旧没有面**：`show()` 的返回值仍被上游 `.ok()` 与 `let _ =` 各吞一层（§23.1.2 读到的那条），
且本轮**没有任何投递可测**（屏锁 + 没造对端消息）。⇒ §22.4 表 ③ 那条继续挂着，措辞由「成功侧」再改一次为「**投递成功侧**」。

**【§28 更正：本段加粗那句现读不成立】**——「投递的成功侧仍旧没有面」错在「没有面」这半截：面在 `subsystem == "com.apple.unc"` 上（§26/§27 查的两条子系统都不管投递），
`usernoted` 对 com.oschat.app 各打 `Delivering …` 与 `Presenting … as banner (…)` 一行，零重编、零解锁、不动会话环境就能读（谓词与 22h 现跑计数见 §28.1）。
本段其余三句一字不动留着，其中两句仍然成立：`show()` 的返回值确实还被 `.ok()` 与 `let _ =` 各吞一层（那是代码面的整洁度缺口，不再是我判投递的拦路），
本轮那一发也确实没有投递可测（屏锁 + 没造对端消息；§28.2 那 9 行全是**换 UN 之前**的样本）。**【§38 补：上面那句「其中两句仍然成立」里，前一句对 macOS 这一支已作废】**——(b) 落地后 [platform.rs:141-151](../../crates/app/src/platform.rs) 是 `show_async().await` 配 `if let Err(e) = …` 再 `tracing::warn!("桌面通知未起来：{e}")`（源码现读），`Result` **被 match、没被吞**；非 macOS 桌面那一支（同文件 `:157` 起）与移动腿（`:102` 起）也同样已 match。⇒「被 `.ok()` 与 `let _ =` 各吞一层」现在只剩**插件与上游内部**一处落点，而 macOS 这一支已不在那条链上；这一条继续挂着的是「**成功侧仍无正行**」（只有失败会 warn），见 §22.4 ③ 末尾与 §38.0。

### 27.5 规格回填（活文档落后于代码，本节补上）

`docs/superpowers/specs/2026-10-19-m4g-desktop-residency-design.md` 三处，原话一字不动留着、都带「M4i §27」指针：
① §7 那段 bundle JSON 原本**根本没有 `macOS` 这一整块**——这就是 §26.9 那枚 `app-<hash>` 的源头，现已补配置、并写明为什么（`sign.rs:41-42` 读不到就回 `None`、`app.rs:117-119` 整段跳过）与选型理由（`dmg/mod.rs:195-196` 对 `-` 的专门处理、`config.rs:658-659` 那个 `default_true` 必须显式关掉）；
② §8.1 离线判据加一条 `bundle.macOS.signingIdentity` 非空；
③ §8.2 构建门 ⑤ 补三格（`otool -L` 链路 / 授权文案字节 / **签名标识符等于 bundle id 且不是链接器那枚 adhoc 戳**），⑥ 那句写明「签名那条的判红在 ⑤（吃内层可执行文件），⑥ 抄的是同一发产物整包那一面」。

### 27.6 台账动了六处、机器侧两下、复量清单

* 台账动**六处**：**新增本节**；就地更正 §22.4 表 ④ 行（追加 §27 的放行读数与第三次换形）、§22.4 表 ③ 行（改「投递成功侧」）、
  §26.9 那张四行表的整包那一行（新鲜度注，原读数留着）、§26.9 末句「本机一次没测过」、§26.3 那句「在拿到系统点头之前结构性跑不了」（**系统点头了**）、
  §26.5 表 ① 行（拦路只剩屏锁）。原句全部一字不动留着。
  **§2 勾框计数不变**（现跑 `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**；③④ 是登记项不是 U 格，本轮没结任何 U 格）。
* 设备/机器侧动作**两下**，都是本轮自己起的载体：一次 `kill 58016`（§26.9 那档 `open` 起的，内存里是重编**前**的字节，不先退掉就没法把新旧两发读数分开）、
  一次 `open` 拉起新载体。**没解锁、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没重装任何东西、没碰设备（adb 一发没发）**。
  收尾态：新载体 pid 2522 **仍在跑**（与本轮起点同形——起点是 58016 常驻）。
* 仓库外残留：`/tmp/m4i-l9-gate.log`（298 行，门自己的输出，无凭证面）、`/tmp/m4i-l10-base.txt`（20 B 时间戳）、
  `/tmp/m4i-l11-un.log`（**250,771 B，里面夹着别的进程整段 entitlements dump ⇒ 永不进档**；本节只引计数与那一行 `didGrant`）、
  `/tmp/m4i-l11-d.log`（189 B）、两个 `.err`（各 0 B）。`oschat.toml` **一次没读**；`lan.json` 本轮**没读**。
* 不进档：`secret` / `device_token` / 匹配码 / 设备序列号 / `lan-…` 每安装唯一设备号 / 热点网关 MAC / 圈子名；
  签名标识符里那枚 hash 一律写作 `app-<hash>`；RBS handle 写作 `application.com.oschat.app.<n>.<n>`。
* 复量（本节前后**现跑**）：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、
  `cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**、
  离线判据 `node scripts/m4/desktop_residency_checks.mjs <十份真实源码>` **RC=0 / stdout 非空行 27 条 / stderr 0 B**、
  `bash -n scripts/m4/desktop_bundle.sh` **rc=0**。前端一行没动，故 `npm test` 本节不复量（`c489599` 那次跑过 368/0）。

---

## 28. M4i-M 投递面（§27.4 那句「投递的成功侧仍旧没有面」现读**不成立**：`usernoted` 把投递与横幅各打一行）· 2026-10-22 12:48–13:13

### 28.0 这一节只读，不测机制

§27.4 把 ③ 的缺口一路收窄到「**投递**成功侧」，并在收窄之后补了一句「**仍旧没有面**」。
这一节不改代码、不解屏、不动这台机器的任何设置，只做一件事：**去统一日志里找那一面**。
判据就是那句话本身——它说没有，那就读；读得到才算它说错了，读不到才算它成立（那就原话留着）。

### 28.1 面在，而且藏在 §26/§27 都没查过的那条子系统上

前两档走的都不是投递：§26.9 查 `com.apple.usernotificationsd`（**授权被拒**那三行），§27 查 framework 的 `didGrant`（**授权成功**那一行）。
投递根本不在那两条子系统上。现跑（**不带** `--info --debug` 也回同样 9 行——这些是 `Df` = default 级）：

```
/usr/bin/log show --last 22h \
  --predicate 'subsystem == "com.apple.unc" AND eventMessage CONTAINS "com.oschat.app"
               AND (eventMessage CONTAINS "Delivering" OR eventMessage CONTAINS "Presenting")' \
  --style compact
```

rc=**0**、stdout **10 行**（1 行表头 + **9 行 oschat**）、stderr **0 B**；逐类现跑：**6 行 `Delivering`** + **3 行 `Presenting … as banner`**，
9 行全带 `staticCategory:"<LEGACY options=(legacyBehavior, hiddenPreviewShowsTitle)>"`，自指命中 **0**（口径见 28.5）。
投递那行的发送者是 `usernoted[454] [com.apple.unc:application]`，形状：

* `Delivering <NotificationRecord app:"com.oschat.app" ident:"…" req:"<uuid>" uuid:"…" source:"…" staticCategory:"<LEGACY …>" <response action: closed actIdent:  foreground: true text: nil> > to [ .alert .lockScreen .notificationCenter ]: updatedExisting: false`
* 横幅那一行是**同一枚 record**，尾接 `as banner (["badge", "sound", "alert"])`。

⇒ 系统侧把「**投进通知中心了**」与「**横幅真挂出去了**」写成**两行不同的话**，各自可读、各自带同一枚 ident 可配对。
③ 的原话「桌面通知没有任何成功侧可观测面」按这一读数**不成立**；`show()` 的返回值确实还是被吞的，但**吞不等于读不到**。

### 28.2 九行逐条对回台账（对得上的三发、对不上的三发、以及本档从前没有的第三个数）

| 时间（本机） | 行 | 对上了什么 |
| --- | --- | --- |
| 10-21 **17:29:50.829** | Delivering + Presenting | §22.1 U103 那一发（圈子面，AX 树 poll #12–#24 连续 13 发读到标题 `华为手机` / 正文 `发来了一条消息`） |
| 10-21 **17:39:28.210** | Delivering + Presenting | 台账里**查无对应发送记录**（§22.3 那一轮 LAN 面三条腿全堵，圈子面只登了 17:29:50 那一发）⇒ 归属未定 |
| 10-22 **10:24:41.630/.631** | Delivering + Presenting | §25.2 U104 结掉那一发 |
| 10-21 **17:25:01.392** | 只有 Delivering | 台账查无对应 ⇒ 归属未定 |
| 10-21 **17:27:48.808** | 只有 Delivering | 台账查无对应 ⇒ 归属未定 |
| 10-22 **10:19:31.632** | 只有 Delivering | **与台账独立对上**：§25.2 第 5 条登的两枚 chip（今天 10:19、今天 10:24）+ run #1 那一节明写「poll **#48–#66 连续 19 发**回显只有 `提醒` 那一枚按钮、**零横幅**」 |

对不上的那三发有一条现成的候选解释，但**够不成结论**：§22.1 末尾另登了一证「17:43 前后 CDP 再读那一屏，**14 枚 chip 全「已送达」**」——
那一下午这台机器显然收过不止一条消息，而台账对每一发**没有逐条时间戳**可配 ⇒ 17:25:01 / 17:27:48 / 17:39:28 极可能就在其中，
**归属仍未定**，本节只把它们计入「系统侧确有投递」，不拿它们给任何一格当证据。

最后一行是本节最硬的一格：新面**复现了一次旧判据**——同一发消息，AX 面说「chip 到了、没横幅」，
系统面说「`Delivering` 有、`Presenting` 无」，两条互不通气的路各自指到同一件事。
⇒ 「投递了但没成横幅」这个状态**本来就是可机读的**，不是只能靠人盯屏幕。

另一侧还多出一个从前没有的数：NC 的持久存储里 oschat 名下一共 **11 枚** distinct 记录
（现跑 `Adding notification to storage: com.oschat.app:<uuid>:<ident>` 去重 = 11；其中 12:45:40 载体 pid 2522 起来那一刻一次性补登记全部 11 枚），
比 22h 窗口里的 6 发 Delivering 多 **5 枚** ⇒ 更早的投递落在窗口外，不是凭空多出来的。

### 28.3 「为什么没成横幅」系统也会自己说（两条带成因，一条带状态）

把谓词里 `Delivering|Presenting` 那一截去掉、只按 bundle id 过滤，发送者换成 `NotificationCenter[534]`，能读到：

* `… <ident> (com.oschat.app) muted by display state (displaySleeping)`——**首行时间戳 10-21 17:36:12.523**，
  与本档 line 2641 那条旧读数「本轮 17:36 那发对照失败就是屏锁（`locked=1`，17:41 复量）」**咬合**（同一分钟、同一件事，两条互不通气）；
  行数：muted 那面 distinct ident 共 **11 枚**，其中 **9 枚各 308 行**、余下 **2 枚各 4 行**——那 2 枚正是 10-22 上午的两发投递（现跑逐枚 `muted_total` 对出来的），
  另 9 枚里含 10-21 的四发与更早的五发（它们只出现在 NC 存储枚举里，投递本身在 22h 窗口外）。
* `Will not show com.oschat.app:<uuid>:<ident> on locked-login: canShow: true, shouldAlert: false, visibility: [history, alert, lockscreen, allowsScreenWake], shouldAlertEvenIfShown: true, notShownBefore: true, moreRecentThanLockedDate: <true|false>, ignoreLockedDate: false.`
* 再加两面：`addOrUpdate listItem: com.oschat.app:<uuid>:<ident> … canDisplayWhileCenterIsClosed: <值> … readCount: 0`（**6 枚 distinct ident，正好等于 6 发 Delivering**）、
  `[com.oschat.app:<uuid>:<ident>] added to history with groupingIdentifier <private>, readCount: 0`。

⚠️ 但**不能**把 28.2 那三发「没有 Presenting」归给 `displaySleeping`：三发的**首条 muted 行都晚于各自的投递**
（10-21 那两发首条在 **17:36:12**，分别比投递晚 11 分与 8 分半；10-22 那发首条在 **10:29:42**，比投递晚 10 分）——那一刻显示器还没睡，成因不在这一条上。
⇒ **本节读到「系统会说自己为什么静音」，但没读到这三发的原因**；归因留给下一档，不写成结论。

### 28.4 限度四条（每条都现跑，一条不给面子）

1. **文案内容一个字都不在日志里**：整条 bundle-id 谓词的 22h 全量 dump = **72,251 行 / 16,802,311 B**，
   其中 `发来了` **0 命中**；record 自己打的是 `text: nil`（全 dump 35 处）、`groupingIdentifier <private>`（全 dump `<private>` 440 处）
   ⇒ U103/U104 那两枚判据（标题=对端显示名、正文=文案表原字）**仍旧只能靠 AX 树或人眼**，新面替代不了它，只能替代「有没有横幅」那一半。
2. **`foreground: true` 不能读成「应用在前景」**：9 行 record 全带这一枚（现跑 = 9），
   而 §22.1 明写 17:29:50 那一发「桌面此刻在**后台**，前景是 Finder」，§25.2 那一发同样六次 `lsappinfo front` 全是 Finder
   ⇒ 这一字段与本节无关，**别拿它当前景判据**（它是 record 里 response 那一块的字段，不是应用状态）。**【§29】**这一枚字段在 UN 后端的投递行里**整块不存在**（那一发样本 0 带）⇒ 这条警告今后只管 NS 时代的旧样本。
3. **UN 后端那一面的形状仍未测**：9 行全 `staticCategory:"<LEGACY …>"` = NS 时代样本；
   UN 后端那发载体（pid 2522，10-22 12:45:40 起）在整个窗口里**一发 delivering 都没有**（窗口内最新一条 = 10:24:41，早于那次启动 2 小时 21 分）
   ⇒ 「换了 UN 之后投递行长什么样、`Presenting` 那行还打不打」**一次没读到**。这不是「没有面」，是**还没有 UN 时代的样本**——下一档造一发对端消息就有。**【§29 结了】**样本已造出来（13:18:36 那一发，圈子面）：`Presenting` 那行**照打**，但 `staticCategory` 与 `<response …>` 两块**整截消失**，前面多五行管线 ⇒ 形状见 §29.2；同时 §29.3 证伪了本节把 `Presenting` 当「横幅成没成」**单行**判据的写法。
4. **`canDisplayWhileCenterIsClosed` 两个值都见过**（现跑 `false` 4 行 / `true` 2 行）⇒ 别按单一值写死判据。

### 28.5 取证卫生一条，本节第一次量化

按 bundle id 过滤的谓词会把**我自己那一发 `log show` 的 argv** 读回来
（`log[…]: log run noninteractively, parent: … (zsh), args: … 'com.oschat.app' …`）——它带着我们的 bundle id，却根本不是投递事件。
现跑计数：宽 dump（72,251 行）里 self-hit **9** 行、`/tmp/m4i-l11-un.log`（1,601 行）里 **1**、`/tmp/m4i-l17-un-era.log`（1,705 行）里 **4**；
28.1 那条窄谓词里 **0**（它同时要求 subsystem 与 `Delivering|Presenting`，argv 那一行过不了）。
⇒ 口径：**要么用窄谓词，要么计数前减掉 `process == "log"` 那一支**。
前一档那条疑点（UN 时代窗口里 `Delivering|Presenting` 只有 1 命中）现跑复认过了：`/tmp/m4i-l17-un-era.log` 里那一命中**就是**argv 回显那一条
（`log[18425] [com.apple.log:] log run noninteractively, parent: 18423 (zsh), args: …`，发送者是 `log`、子系统是 `com.apple.log:`），
真正的投递行在该窗口 **0 条**——窄谓词按 subsystem 过滤，天然把这一支排除掉。

### 28.6 改掉的是措辞与成本，登记一条都不结

* **③ 换面**：「没有任何成功侧可观测面」→「**代码面**：`show()` 的返回值仍被 `.ok()` 与 `let _ =` 各吞一层（这条缺口是真的，但它是整洁度，不是拦路）；
  **取证面**：`usernoted` 的 `Delivering` 行 + `Presenting … as banner` 行，零重编、零解锁、零机器设置」。
  「要么换后端、要么给一条自检出口」那两句**按这一读数不再是判投递的前提**——判据已经在系统那边了。登记继续留着，因为文案那半截（28.4①）仍未解决。
* **④ 换面**：横幅两格从此有一条**机器可读**的「成没成横幅」（`Presenting … as banner (["badge", "sound", "alert"])`），
  解锁那一档不再只能靠 AX 树 + 人眼；但受 28.4①③ 限制——**只补形状、不补文案，且样本还是 NS 时代的**。
  两格继续**既不 PASS 也不 FAIL**，拦路仍是屏锁（+「前台」那一格的前景）。
  **【§29 更正：这一句的「机器可读」过头了】**——`Presenting … as banner` 在灭屏时照样打（13:18:36 那一发 +1 ms 就被 `muted by display state` 盖掉），
  所以它是「usernoted 把 alert 交下去了」的读数，**不是**「到了人眼前」的读数；真判据是 §29.3 那条**两行组合**。
  本节 28.6 说「只补形状、不补文案」那一半仍成立，且形状这次补上了（28.4③ 已读）；两格继续不判不变。
* **§26.5 表 ① 的判据口径**：解锁后要跑的那五步里，「横幅成没成」改读统一日志，AX 树只承担**文案两枚**判据 ⇒ 取证成本又降一格。
* **§27.4 那句话**就地更正（原话一字不动留着），不改口的是它前半截：授权侧确实现在有面了。

### 28.7 本轮动作、卫生与复量

* 机器侧动作：**零**。没解锁、没起/停载体、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没碰设备（adb 一发没发）、没重编、没写盘上任何产物。全程只读。
* 载体新鲜度（现跑）：pid **2522** 仍在跑，路径 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`（与 §27 收尾态同形）；
  `/tmp/m4lock` **现跑** = `locked=1 onConsole=1`；`lsappinfo front` = `ASN:0x0-0x1001:`，**不是 oschat**。
  ⚠️ 本节第一次 `pgrep -fl` 搜的是 `/Applications/oschat.app/Contents/MacOS/oschat`，回 **0 行**——**那是搜索串错了，不是载体没在跑**；
  换 `pgrep -fl oschat` 才读到 2522。记下来：这台机器的 oschat 载体一直跑在 **build 目录**那条路径上，别按 `/Applications` 找。
* 应用自己那一面在成功时确实**一个字都没有**（这条恰好是 ③ 原话的另一半，现跑）：
  `/tmp/m4i_u103_desktop.log`（6,626,489 B，mtime 10-22 11:29）里 `09:25:01Z / 09:27:48Z / 09:29:50Z`（UTC，本机 = +8）三个窗口内只有 easytier 的无关 WARN，
  **没有任何通知相关行**——成功路径上 [platform.rs:130-146](../../crates/app/src/platform.rs) 那句 `if let Err(e) = …show()` 不打印。
  ⇒ 「我们的日志取不到」+「系统的日志取得到」两条合起来才是这一节的完整结论。
* 台账动**五处**：**新增本节**；就地更正 §22.4 表 ③ 行（换面）、§22.4 表 ④ 行（新增机器可读的横幅判据）、
  §27.4 那句「投递的成功侧仍旧没有面」（现读不成立）、§26.5 表 ① 行的判据口径。原句全部一字不动留着。
  **§2 勾框计数不变**（现跑 `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**；③④ 是登记项不是 U 格，本轮没结任何 U 格，也**没给 ④ 判过任何东西**）。
* 不进档：`secret` / `device_token` / 匹配码 / 设备序列号 / `lan-…` 每安装唯一设备号 / 热点网关 MAC / 圈子名；
  `req` / `uuid` / `ident` / `source` 这些**每发唯一的 handle** 在台账里只留 28.1 那一行样例，逐发清单落 `/tmp`；签名标识符那枚 hash 仍写作 `app-<hash>`。
  ⚠️ `/tmp/m4i-l21-bundle.log`（16,802,311 B）**永不进档**：它按 bundle id 全量过滤，里面夹着别的进程的行与 entitlement / URL 面。
* 仓库外残留（本轮新增）：`/tmp/m4i-l20-recipe.log`（3,887 B）+ `.err`（0 B）、`/tmp/m4i-l21-bundle.log`（16,802,311 B）+ `.err`（0 B）；
  28.2/28.3 的其余读数取自上一档已登过的 `m4i-l11-un.log`、`m4i-l17-un-era.log`、`m4i-l19-recipe.log`。`oschat.toml` **一次没读**。
* 复量（本节末**现跑**）：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、
  `cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**。
  代码一行没改，故三门只需证明两件事：台账没把凭证写进去、后端没漂。离线判据与 `bash -n` 本节不复量（无源码与脚本改动）。
* 下一档现成的两件事，都不必重编：**（a）** 造一发对端消息 → 读 UN 时代的 `Delivering` 行形状（补 28.4③ 那一格）；
  **（b）** 人工解锁 → 跑 §26.5 表 ① 那五步，横幅判据改读统一日志（④ 两格第一次能用机器判据）。
  两条都不动机制，只是**读**。
  【§29：（a）**已跑完**，结果在 §29.2；跑的时候顺手证伪了 28.6 与 28.1 给 ④ 的那条**单行**横幅判据 ⇒（b）的口径要以 §29.3 那条**两行组合**为准。】

---

## 29. M4i-N 首枚 UN 时代投递样本（§28.4③ 那一格结了；但 §28 给 ④ 的那条**单行**判据本节被**证伪**——灭屏时 `Presenting` 照样打）· 2026-10-22 13:13–13:27

### 29.0 这一档只做两件事：造一发、读日志

机制一行没改。§28.7 排的两件事里 **(a) 跑完了**，(b) 仍旧等人工解锁。
唯一的夹具动作是**在手机界面上点了两次发送**（一发走 LAN 面、没投递；一发走圈子面、已送达），其余全程只读。

### 29.1 那一发怎么造出来的（三条姿势记下来，下一档省一趟）

1. **面是选出来的，不是默认的**。手机那一屏同时挂着两枚 `dev-node`：`dev-node circle` 与 `dev-node lan friend active`。
   13:16 第一次点发送时选中的是 LAN 那枚 ⇒ 提示语是 `局域网直连：对方需要确认`（[state.js:358-359](../../crates/app/ui/src/state.js) `composerHint` 的 `isLan` 分支），
   桌面那头没人点确认 ⇒ chip 停在「发送中」，到 13:27 复读已成 `失败：对方拒绝接收，或在确认等待里超时`。
   ⇒ **这一发从头到尾没进投递**，于是它成了一条天然的**负对照**：13:00–13:25 那整个窗口的窄谓词里只有 13:18:36 那一组两行，LAN 那一发**一行都没有**。
2. **换面 = 点 `dev-node circle` 那一枚**，提示语随即变成 `输入后点发送`（`platform === 'android'` 那一支，[state.js:361](../../crates/app/ui/src/state.js)）
   ⇒ **提示语本身就是「当前是哪一面」的可读数证**，别靠猜、别靠会话标题（两枚节点都叫 `Mac-host`）。
   13:18:34 发出去，手机 chip **已送达**（`今天 13:18`）。两枚 `dev-node` 都读得到 RTT（这一轮 48–102 ms），圈子面与 LAN 面同时在线。
3. **CDP 写 textarea 必须走原生 setter**：`Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set` 赋值后
   `dispatchEvent(new InputEvent('input',{bubbles:true}))`；直接 `t.value=` 进不了 Vue 的 `v-model`（这一屏确实是 Vue：`window.__VUE__` 在）。
   脚本落 `/tmp/m4i_cdp28.mjs`（一条 `Runtime.evaluate` + `returnByValue`）。发送按钮按 `innerText==='发送'` 找，`disabled` 现读 `false`。
   ⚠️ 两点 CDP 卫生：每次驱动前先读 `document.visibilityState`（这一轮全程 `visible`）；**点完要恢复原选中面**——本节末已把选中换回 LAN 那枚（取到提示语 `局域网直连：对方需要确认` 为证），夹具按原样留着。

### 29.2 UN 时代的投递行长什么样（§28.4③ 按这一读数**结掉**）

现跑窄谓词（同 §28.1 那条，窗口收成 `--last 25m`）rc=**0**、stdout **3 行**（1 行表头 + **2 行 oschat**）、stderr **0 B**：
`Delivering` 1 行 + `Presenting` 1 行，发送者仍是 `usernoted[454] [com.apple.unc:application]`。去 handle 后的形状：

```
13:18:36.535 Df usernoted[454] Delivering <NotificationRecord app:"com.oschat.app" ident:"<h>" req:"<h>" uuid:"<h>" source:"<h>"> to [ .alert .lockScreen .notificationCenter ]: updatedExisting: false
13:18:36.535 Df usernoted[454] Presenting <同一枚 record> as banner (["badge", "sound", "alert"])
```

与 §28.1 那 9 行 NS 时代的形状差在**两处消失 + 五行新增**：

* **消失 ①**：`staticCategory:"<LEGACY options=(legacyBehavior, hiddenPreviewShowsTitle)>"` 整枚字段没了
  （现跑：NS 那 9 行**全带**，UN 这 2 行 **0 带**）。⇒ 28.4③ 那句「换了 UN 之后投递行长什么样……一次没读到」**结了**。
* **消失 ②**：`<response action: closed actIdent:  foreground: true text: nil>` 那一整块子块也没了
  ⇒ **28.4② 那条警告对 UN 样本自动失效**（`foreground` 那枚结构上不存在，不必再防误读）；
  同一块里的 `text: nil` 一并消失 ⇒ **28.4① 从此不能再拿 `text: nil` 当证据**，只能拿「文案那串在整窗 0 命中」那一支（29.4① 已现跑重做）。
* **新增五行管线**（同 ident 可串，`usernoted` 五枚 TID 里两个：`1bcbefb` 收单、`1be0108` 投递；`13:18:36.423 → .535` = **112 ms**）：
  `Adding new request, remove notifications similar to: <record>`（子系统 `com.apple.unc:UserNotifications`）/
  `com.oschat.app removeDeliveredNotification(similarTo: ["<h>"], source: <h>)` /
  `E  com.oschat.app Found no match to delete for ["<h>"]` /
  `E  Record <record> ineligible for pipeline due to summarizationDisabled(globally)` /
  `<record> successfully processed by pipeline, scheduled for delivery.`
  其中**前三条是 UN 才有的面**：现跑在 NS 时代那份 22h 全量档（`/tmp/m4i-l21-bundle.log`，72,251 行）里分别 **0 / 0 / 0 命中**，本窗各 **1** 命中。
  ⚠️ 那两条 `E` 级行**不是失败**：与它同一毫秒的下一条就写 `successfully processed by pipeline, scheduled for delivery.`，112 ms 后照样 `Delivering`。
  ⚠️ 后两条**不是** UN 新增，别写成后端差异：`ineligible for pipeline`（NS 档 **6** 命中）、`is not intelligentlyBrokethrough`（**9**）、
  `updating existing notification with content`（**3**）在 NS 时代就有——本节是把这几句在两份档上**各数了一遍**才敢这么分。
* 还有一条容易误记成后端差异的：`Will not show … on locked-login` 本窗 **0 行**、NS 档 **38 行**，但那 38 行只落在 10-21 19 时与 10-22 08/09/10 时**四个小时桶**里
  （现跑按小时 `uniq -c`），而本发读到的是 `muted by display state (displaySleeping)` ⇒ 这两支是**屏状态的两面**（亮着但登录窗锁 / 直接灭屏），不是两种后端。
  `addOrUpdate listItem` 的 `visibility` 数组里那枚 `muted` 同理不是 UN 新增：NS 档 6 行里就有 **1 行带**、**5 行不带**。

### 29.3 本节真正要改的东西：`Presenting … as banner` **不是**「横幅到了人眼前」

这一发 `Presenting` 打在 `13:18:36.535`，**同一枚 ident 的 `muted by display state (displaySleeping)` 在 `13:18:36.536`——晚 1 ms**；
而 `/tmp/m4lock` 本档首尾两次现读都是 `locked=1 onConsole=1`。⇒ **横幅没到人眼前，系统却照样打了 `Presenting`**。
§28.6 把它写成「④ 从此有一条机器可读的『成没成横幅』」、§22.4 ④ 写成「就是『横幅真出去了』的系统侧读数」——**两句都过强，本节就地更正**。

旧账里同一形状早就在，只是 §28 没去对（ident 一律打码；逐枚对照表落 `/tmp`，见 29.5）：

| 投递时刻（本机） | ident | Presenting | 同 ident 首条 `muted` | 独立面（AX / 屏状态） | 单行判据 | 两行组合判据 |
| --- | --- | --- | --- | --- | --- | --- |
| 10-21 **17:29:50.829** | A | 有 | **+6 分 21.7 秒** | §22.1：AX poll **#12–#24** 在 17:29:50–55 读到 `华为手机` / `发来了一条消息` | 挂了 ✓ | 挂了 ✓ |
| 10-21 **17:39:28.210** | B | 有 | **同一毫秒** | §22.4 line 2641：那一发在屏锁窗口里（`locked=1`，17:41 复量） | **假阳** ✗ | 没挂 ✓ |
| 10-22 **10:19:31.632** | C | **无** | 晚 10 分 | §25.2：poll **#48–#66 连续 19 发零横幅** | 没挂 ✓ | 没挂 ✓ |
| 10-22 **10:24:41.631** | D | 有 | **+5 分 0.6 秒** | §25.2：AX poll **#253–#255** 在 10:24:42–45 读到横幅两行，且那一整窗**未锁屏** | 挂了 ✓ | 挂了 ✓ |
| 10-22 **13:18:36.535** | **E（UN 时代）** | 有 | **+1 毫秒** | 现跑 `locked=1` + `displaySleeping` | **假阳** ✗ | 没挂 ✓ |

⇒ 口径钉死：**「成横幅」= 有 `Presenting … as banner` 行，且同 ident 在其后 ≤1 s 内没有 `muted by display state` 行**。
单行判据在四发带 `Presenting` 的样本上**假阳两次**（B、E）；两行组合在这五发上与独立面**五次全对上**（其中三发有 AX 面通得了气）。
`muted by display state` 那面同 ident 会打**几百行**（现跑：A 与 B 各 **308** 行、D **4** 行）——那是后来灭屏时对已存储记录的重绘，
**分钟级那一批不作本发裁决**，只看与 `Presenting` 同步的那一行。

⚠️ 这条组合判据的**正例（挂上了）两枚全来自 NS 时代**（A、D）。UN 载体上「解锁 → `Presenting` 且无同步 `muted`」这一格现在 **n=0**，
要 §26.5 表 ① 那一发才能钉死；本节只证到了它的**反例**（灭屏时 `Presenting` 会白打）。**④ 那两格本节照旧一个字不判。**

### 29.4 读到但不结的四条

1. **文案仍旧一个字都没有**（28.4① 原样成立，但证据换了）：这一发正文就是那串哨兵 `m4i-l22-circle`，
   整窗宽谓词 3,171 行里该串 **0 命中**、`发来了` **0 命中**、`<private>` 21 行 ⇒ 标题/正文两枚判据仍只能靠 AX 树或人眼。
2. `added to history` 本窗 **0 行**（NS 档 93 行）。**一枚样本不够说「UN 不写 history」**，登记为待读，解锁那一发顺手复量。
   【§30：**结了，且不必等解锁**——这行是 `NotificationCenter` 对整库的**爆发式重处理行**（34 真行 = 11 枚已存储 ident 各 3 行，只落在 10:43:39 与 11:26:04 两个时刻），
   压根不按发计数；每发一行的那枚是 `addOrUpdate listItem`，UN 窗里它带 `visibility: [… history …]` 已读到（30.1、30.2）。】
3. `Adding notification to storage` 本窗 **2 行**、同 ident、间隔 15 ms，中间夹一条 `updating existing notification with content from <uuid>`
   ⇒ 一发投递写了两次存储。是 UN 的 add-request 先去重再补写、还是 NC 自己的二次落盘，**机制未证**（本节不猜，也不动代码）。
   【§30：**结了**——NS 档里同一枚 ident 有 **27–30 行**这行、按时刻成组，「每发两行」是 NC 每重跑一遍库就把每枚记录再写一遍（30.3）；
   且读码证实我们这侧一发**只有一次** `addNotificationRequest`、request_id 每发新生成 ⇒ 那三条 `similarTo` 行必然扫不到。**不是缺口，登记收回。**】
4. **前景那一格本节没读**：13:18:36 那一刻 `lsappinfo front` 没采样，屏锁下采了也没意义 ⇒ 不写。

### 29.5 本轮动作、卫生与复量

* 机器侧动作：手机界面点了**两次发送**（LAN 那发超时失败、圈子那发已送达），外加两次点 `dev-node`（换面 / 换回）。其余零：
  没解锁、没重编、没起停载体、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没装/删任何 APK（`adb forward` 复用上一档那条）。
* 载体新鲜度（现跑）：桌面 pid **2522** 仍在跑，路径仍是 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`（**别按 `/Applications` 找**，见 §28.7 那条警告）；
  `/tmp/m4lock` 首尾两次 `locked=1 onConsole=1`；`lsappinfo front` = `ASN:0x0-0x1001:`，不是 oschat；
  手机 `pidof com.oschat.app` = **27557**、`versionName=0.2.0`、`flags=[DEBUGGABLE …]`、CDP 页 `visibilityState=visible`；
  `ipconfig getifaddr en0` 仍是热点侧 `192.168.43.x`（沿用上一档那次切换，**本节没换网**）。
* 台账动**八处**：**新增本节**；就地更正 §22.4 表 ③ 行尾句（UN 形状已读到）、§22.4 表 ④ 行（【§28 再添一面】那句被更正）、
  §26.5 表 ① 行（判据口径单行 → 两行组合）、§28.4 第 ② 条、§28.4 第 ③ 条（结掉）、§28.6 的 ④ 那半截、§28.7 的（a）。原句全部一字不动留着。
  **§2 勾框计数不变**（本节末**现跑** `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**；③④ 是登记项，本轮没结任何 U 格，也没给 ④ 判过任何东西）。
* 不进档：设备序列号 / 圈子名 / `lan-…` 每安装唯一设备号 / 匹配码 / `secret` / `device_token`；
  **本节把 `ident` / `req` / `uuid` / `source` 四枚每发唯一 handle 全部打码**（表里记作 A–E），台账里唯一一处字面 handle 仍是 §28.1 那行样例。
  ⚠️ `/tmp/m4i-l21-bundle.log`（16,802,311 B）与本档新增的 `/tmp/m4i-l23-bundle.log` 都**永不进档**：宽 bundle-id 谓词里夹着别的进程的行与 entitlement / URL 面。
* 仓库外残留（本轮新增）：`m4i-l22-before.log`（1 行，纯表头）+ `.err`（0 B）、`m4i-l22-after.log`（3 行）+ `.err`（0 B）、
  `m4i-l23-bundle.log`（3,171 行）+ `.err`（0 B）、`/tmp/m4i_cdp28.mjs`。`oschat.toml` **一次没读**。
* 复量（本节末**现跑**）：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、
  `cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**。
  代码一行没改，三门只证明两件事：台账没把凭证写进去、后端没漂。离线判据与 `bash -n` 本节不复量（无源码与脚本改动）。
* 下一档现成的三件事，都不必重编：**（b）** 人工解锁 → **解锁后现造一发**（不能翻 13:18 这一发的旧账：它已作为存储记录躺在 NC 里，解锁不会重挂横幅）
  → 按 29.3 那条**两行组合**读，这才是 ④ 两格第一条 UN 时代的机器读数；**（c）** 顺手复量 `added to history`（29.4②）；
  **（d）** 想弄 29.4③ 那条「一发写两次存储」就先读代码，别凭日志猜。
  【§30：（c)（d）**已跑完**，且**不必等解锁**——两条都按读旧档 + 读码结了。（b）仍旧等人工解锁。】
  【§31：（b）**也跑完了**——两截解锁亮屏窗里现造四发，三条与锁无关的面一致说「没一发到 UN 客户端」，见 §31.2/§31.3；④ 的拦路从此不再是屏锁。】

## 30. M4i-O §29.4 那两条「读到但不结」就地结了——`added to history` 与 `Adding notification to storage` 都是 NotificationCenter 的**整库重处理行**，不是投递计数 · 2026-10-22 13:35–13:42

### 30.0 这一档全程只读，两件「下一档」的事不必等解锁

§29.5 排的 **(c)(d) 两件事本节做完了**，用的全是旧档、一次新读和源码，**一行机制没改**：
没造新的发、没解锁、没重编、没起停载体、没动 `/Applications`、没碰系统设置、没换网、没装/删 APK。

### 30.1 `added to history` 不是投递计数 ⇒ 29.4② 结了

现跑（rc=**0**、stdout **35 行**、stderr **0 B**；这份只落 `/tmp`）：

```
/usr/bin/log show --last 3h --predicate 'eventMessage CONTAINS "com.oschat.app" AND eventMessage CONTAINS "added to history"' --style compact
```

35 行拆开是 **1 行表头 + 33 行真行 + 1 行是这条读数自己**（见 30.4），而那 33 行 = **11 枚已存储 ident 各 3 行**，只落在**两个时刻**：
`10:43:39.606–.607` 各 1 行、`11:26:04.109–.223` 各 2 行。
⇒ 这行由 `NotificationCenter[534]`（子系统 `com.apple.unc:application`）在**对整个存储库重跑一遍**时打，一次爆发覆盖**全部**记录，与「哪一发刚投递」无关。
现跑 `pmset -g log`：powerd 那条 `Prevent sleep while display is on` 断言在 `10:44:41` 标着持有 `00:01:04` ⇒ 取得时刻 ≈**10:43:37**（爆发 +2 s）；同一断言 `11:25:40` 被 Released（爆发 +24 s）。
⚠️ 只说「两次爆发各自紧跟一次显示状态转变」，**不说方向、不推成因**——一处是取得、一处是释放，样本两枚。
⇒ UN 那发（13:18:36）`added to history` **0 命中**至此有完全解释：**13:18 之后一次爆发都没发生过**。
29.4② 那句「一枚样本不够说『UN 不写 history』，登记为待读，解锁那一发顺手复量」——**本节收回它作为疑问的资格**：这行本来就不按发计数，拿它问后端差异是问错了对象。

### 30.2 换成每发一行的那枚 NC 读数：`addOrUpdate listItem`

现跑配对：NS 档（22 h）`Delivering` 去重 ident **6** 枚 ⇄ `addOrUpdate listItem` 去重 **6** 枚；UN 窗 **1 ⇄ 1**
⇒ **与投递 1:1**，这才是「这一发进了通知中心」的每发机器读数。形状（去 handle，`<h>` 为每发唯一）：

```
13:18:36.536 Df NotificationCenter[534] addOrUpdate listItem: com.oschat.app:<h>:<h> from app com.oschat.app, canDisplayWhileCenterIsClosed: false, visibility: [history, alert, muted, lockscreen, allowsScreenWake], readCount: 0
```

`visibility` 数组里 `history` 那一枚**两代都有**（现跑：UN 窗该行 **1/1** 带、NS 档 **6/6** 带）
⇒ **「这发进了 NC 历史」在 UN 载体上 13:18 那一发就已经读到了**，不必去等 `added to history`。
**配方更新**：§28.1 / §29.2 那条窄谓词的 OR 支再加一支 `OR eventMessage CONTAINS "addOrUpdate"`
——仍不需要 `--info --debug`（该行是 `Df`），仍不必解锁。

### 30.3 「一发写两次存储」⇒ 29.4③ 结了，而且不是我们发了两发

先数旧档（现跑）：NS 档含 `com.oschat.app` 的 `Adding notification to storage` **284 行 / 11 枚 ident**，单枚 **27–30 行**，且**按时刻成组**——一枚样：
`17:25`×1、`17:26`×2、`17:36`×2、`19:14`×2、`08:12`×2、`08:52`×2、`09:06`×2、`09:47`×2、`09:48`×2、`10:29`×2、`10:43`×2、`11:25`×2、`11:26`×2、`11:33`×2、`12:45`×1。
⇒ 每次 NC 重跑库，每枚记录**再各写一遍**；**「每发两行」不是异常**（§28 那句「12:45:40 载体 pid 2522 起来那一刻一次性补登记全部 11 枚」早就是同一种爆发，本节只是把它数到枚）。
再读码（本轮唯一的源码动作，**一行没改**）：一发收件到 `addNotificationRequest` **只有 1 次**，链路逐段现读为

* [crates/app/src/platform.rs:136-141](../../crates/app/src/platform.rs) 桌面 builder（无 action）
* → 插件 `tauri-plugin-notification-2.7.0/src/desktop.rs:165` 与 `:435-438`（`report=false` 走非 tracked 那支，spawn 里 `let _ = notification.show();`）
* → `notify-rust-4.18.2/src/notification.rs:538-539` → `src/macos/mod.rs:21-25` UN 分派 → `src/macos/unusernotifications.rs:264-281`（`show_notification_blocking` → `un.send_blocking()`）
* → `mac-usernotifications-0.3.1/src/send.rs:331-340` → `:132 send_inner` → **`:179 addNotificationRequest_withCompletionHandler` 一枚请求、一次**

且插件 `build()`（`:487-530`）**不设 `.id()`** ⇒ `send.rs:311-318 / :331-340` 每发新生成一枚 `NSUUID` 当 request_id
⇒ 系统侧那三条 `removeDeliveredNotification(similarTo:)` / `Found no match to delete` **必然扫不到**（每发唯一），与「我们发了两发」正好相反。
⇒ 29.4③ 那句「是 UN 的 add-request 先去重再补写、还是 NC 自己的二次落盘」——**两个选项都不必选**：两行都在系统侧，且这**不构成机制缺口**，登记收回。

### 30.4 一条新的读数坑：谓词里写了被搜串 ⇒ 那一行**自命中**

33 行真行之外的**那一行**是这条读数自己：`Df log[69194:…] log run noninteractively, args: '/usr/bin/log' 'show' … CONTAINS "added to history"'`
⇒ `log` 会把自己 argv 打进统一日志，**谓词里写了被搜的那串，那一行必然命中**。
⇒ 拿「某串 **0 命中**」当判据时，必须排除 `process == "log"`（或看命中行的 process 列）。
⚠️ §29.4① 那格**不受影响**（现跑复核）：哨兵 `m4i-l22-circle` 没进谓词，且 `grep -c 'Df log\[' /tmp/m4i-l23-bundle.log` = **0**、同一档哨兵 **0** 命中。

### 30.5 一条本节读出来但**不结**的预测

30.1 那两次爆发覆盖的是**当时已存储的 11 枚**；13:18 那枚是在那之后才存进去的。
⇒ 下一次 NC 重处理应当覆盖 **12 枚**（多出的正是 UN 那枚）。这条**要等一次显示状态转变**才读得到，本节造不出来（造=解锁/动载体，越界）——**登记，不判**：
它只检验 30.1 这副「爆发」口径本身，**不检验 ④ 那两格**。

### 30.6 本轮动作、载体新鲜度、卫生与复量

* 机器侧动作：**零**。没造新的一发、没解锁、没重编、没起停载体、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没装/删 APK。
  读的全是旧档（`/tmp/m4i-l21-bundle.log`、`/tmp/m4i-l23-bundle.log`）、一发**已经打过**的统一日志（30.1 那条 `--last 3h`）、`pmset -g log` 与 `~/.cargo/registry` 里的三方源码。
* 载体新鲜度（**13:42:52 现跑**）：桌面 pid **2522** 仍在跑；`/tmp/m4lock` = `locked=1 onConsole=1`；`lsappinfo front` = `ASN:0x0-0x1001:`，不是 oschat；
  手机在 `adb devices` 上（序列号不进档）、`pidof com.oschat.app` = **27557**。**屏仍锁着** ⇒ ④ 那两格本节照旧一个字不判。
* 台账动**四处**：**新增本节**；就地更正 §29.4 第 ②（结了，指向 30.1/30.2）、§29.4 第 ③（结了，指向 30.3）、§29.5 的 (c)(d)（本节做完，指向 §30）。原句一字不动留着。
* **§2 勾框计数不变**（本节末**现跑** `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**）：本轮没结任何 U 格，③④ 仍是登记项。
* 不进档：设备序列号 / 圈子名 / 每安装唯一设备号 / 匹配码 / `secret` / `device_token`；
  本节所有 ident / uuid / 断言持有时刻一律 `<h>` 或不写；两份 bundle 档（`l21` 16,802,311 B、`l23`）**永不进档**。
  ⚠️ 30.1 那份 `m4i-l24-hist.log` 里有**别的进程**的 `added to history` 同族行与 `<private>` 面，同样永不进档。
* 仓库外残留（本轮新增）：`/tmp/m4i-l24-hist.log`（35 行）+ `.err`（0 B）。`oschat.toml` **一次没读**。
* 复量（本节末**现跑**，都在本节写完后的树上）：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、
  `cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**。
  代码一行没改（本轮只读 `~/.cargo/registry`，没写任何源码），三门只证两件事：台账没把凭证写进去、后端没漂。
* 下一档只剩**一件**，且它必须等人：**（b）** 人工解锁 → 解锁后**现造一发** → 按 29.3 那条两行组合读 ④ 那两格；
  顺手读 30.2 的 `addOrUpdate`（每发一行）与 30.5 那枚「下一次爆发是否覆盖 12 枚」的预测。
  ⚠️ 换后端 / 加自检出口那两句（§22.4 ③ 原案）在本节**更没必要**了：每发一行的 NC 读数已经存在，只是不在 `Delivering` 那一支上。
* **U137 前置复量**（本节末**现跑**，`git ls-remote --tags origin`，rc=**0**，只读不 fetch）：上游 tag 到 **v2.7.0** 为止，与我们钉的那枚同名
  ⇒ 手上仍没有第二个「可解析且不同」的 tag 可演练，**U137 继续环境阻塞**，不判 PASS 也不判 FAIL。
  【§32 更正命令文本：这句**照抄会在 os-chat 里变红**——本仓 `git remote -v` 回 **0 行**，`origin` 结构性不存在，
  现读 **rc=128 / stdout 0 B / stderr 181 B**；而套上 `2>/dev/null | tail -1` 之后 `$?` 读回 **0**（测在 `tail` 上），
  于是「命令没跑成」会被读成「上游没有 tag」。以后这条**写单源那枚 URL**：`git ls-remote --tags 'https://github.com/EasyTier/EasyTier.git'`
  （= [upgrade_easytier.sh:45](../../scripts/m1/upgrade_easytier.sh) 的 `UPSTREAM`），并把 rc 与 stdout 行数/字节数一起打。见 §32.1–32.2。】

## 31. M4i-P §29.5 的（b）跑完了：解锁亮屏窗内现造的四发**一发都没进 UN 客户端**——④ 判不成 PASS、也判不成环境阻塞；`inbox` 那张家什表长成了每发一行的收件面；一条新的静默假 0（`log` 是 zsh builtin）+ §22.5① 那面 AX 空值补上对照组 · 2026-10-22 14:02–15:00

### 31.0 这一档动了什么、没动什么

人工解锁之后（`pmset -g log` 现读：显示 `13:49:45` 转亮、`14:16:28` 灭、`14:19:02` 亮、`14:36:37` 灭），
在这两截亮屏窗里**现造了四发收件**（不是翻 13:18 的旧账）。除此之外**一行机制没改**：
没重编、没起停载体、没动 `/Applications`、没碰系统设置、没 `launchctl setenv`、没换网、没装/删 APK、没杀进程。
本节读的是统一日志、`~/Library/Application Support/oschat/data.sqlite` 的**只读连接**（点键，不看不进档）、
`pmset -g log`、`/tmp/m4lock`、AX 探针，与 `~/.cargo/registry` 里的三方源码。

### 31.1 新的收件面：`inbox` 每发一行的 `received_at`（零重编，本节才想到）

现跑（`sqlite3 "file:…/data.sqlite?mode=ro"`，只选 `received_at / kind / read / deleted` 与 hostname 的前两字节 hex 掩码，
正文 `meta_json` **一个字没看、不进档**）——今日 **7 行**：

| 时刻 | kind | read | 面（掩码） | 显示状态（`pmset -g log` 现读） |
| --- | --- | --- | --- | --- |
| 10:19:31 | file | 1 | `la…` | 亮（09:48:54→10:29:41） |
| 10:24:41 | file | 1 | `la…` | 亮 |
| **13:18:36** | text | 0 | `de…` | 亮（11:26:03→11:33:42 之后是 13:49:45；这一发在**灭屏**窗里） |
| 14:02:49 | text | 0 | `de…` | **亮**（13:49:45→14:16:28） |
| 14:13:24 | text | 0 | `de…` | **亮** |
| 14:19:27 | file | 0 | `de…` | **亮**（14:19:02→14:36:37） |
| 14:23:31 | file | 1 | `la…` | **亮** |

**13:18:36 这一行的秒与 app 侧 UN 客户端那对 add 行的秒（`13:18:36.421/.428`）对上**
⇒ 这张家什表可以直接当「这一发进了收件路径」的每发读数用，且它与投递面**同秒可配对**——§28/§29/§30 找了四档的「每发一行的收件侧」原来就在自己的库里。
⚠️ 它证的只是**行落库**：`notify_new_message` 在泵臂里、在库写之后，所以这行**不证泵臂跑过**（见 31.4）。

### 31.2 三条独立面一致说：解锁亮屏窗里那四发**没一发到 UN 客户端**

* **(a) app 侧 UN 客户端面**（新谓词，需 `--info --debug`，行是 `Df`）：
  `/usr/bin/log show --last 4h --info --debug --predicate 'process == "oschat" AND subsystem == "com.apple.UserNotifications"'`
  现跑 rc=**0**、**15 行** = 表头 + **14 行真行** = **4 组授权三行 + 13:18:36 那一对 add**，**13:18:36 之后再没有一行**。
  四组授权（每枚载体一组，掩掉 tid）：`11:29:59` **didGrant: 0 hasError: 1**、`12:11:41` **0 / 1**、`12:12:17` **0 / 1**、
  `12:45:40`（现载体 pid **2522**）**didGrant: 1 hasError: 0**
  ⇒ **§26.8 那格 `granted=false` 的三种成因里，「系统已记过」这一种现在有了 framework 侧的读法**：同一天里有三枚载体带着 `hasError: 1` 回来过，而我们那行 warn 只能回一句「分不出」。
* **(b) NC 每发面**（§30.2 那支 `addOrUpdate listItem`）：现跑近 **2 h** 只有 **1 枚命中 = 13:18:36**，四发 **0 命中**。
* **(c) NC 整库普查**（§30.1 那族 `muted by display state`，一次显示状态转变 = 每枚存储记录一行）：现跑近 2 h **26 行** = `13:18:36`×**1** + `14:16:28`×**12** + `14:36:38`×**12**。
  ⇒ 14:16 那组**正好 12 枚**（旧 11 枚 + 13:18 那枚 UN），**§30.5 登记的预测结了**；14:36 那组**仍旧 12 枚**
  ⇒ 四次收件**没给 NC 的库里添进任何一条记录**——这一条与锁屏/前景无关，它在「记录存没存进系统」那一层就把「我们没发出去」钉死了。

### 31.3 ④ 那两格：判不成 PASS，也**不登记成环境阻塞**

§29.3 那条两行组合判据本轮不用动用——**四发里连第一行（`Presenting`）都没有**，而且 31.2(c) 证明缺的不是「挂出去」而是「请求发出去」。
拦路**不再是屏锁**（那四发全在亮屏窗里，且其中两发在 `14:19:02` 转亮之后），而是**我们这一侧的调用链**：
`notify_new_message` 到 `addNotificationRequest` 之间，四发一次没走通。
⇒ ④ 照旧**既不判 PASS 也不判 FAIL**，但**理由换了**：从前写「等解锁」，现在写成「解锁亮屏窗已用过、缺口在应用侧」。
⚠️ §22.5 那条「判通知之前必须两读（`locked=0` 且前景不是 oschat）」本轮**没能逐秒做到**——`/tmp/m4lock` 是现势探针，不能回头读。
本节因此**不靠**显示状态判 ④，靠的是 31.2(a)(b)(c) 三枚与锁无关的面。

### 31.4 §22.4 ③ 收窄到最后三个分不出的可能（附一条**撤回**）

现读排除掉的：
* **UN worker 线程没了** ⇒ 排除：`sample` 里 `Thread_29146276: mac-usernotifications` 在（十进制 = 日志 TID `0x1bcbca4`，
  同一条臂既跑过 12:45:40 的授权、也跑过 13:18:36 的唯一一次 add），且 `worker.rs` 那枚 `OnceLock` 不能死而复生，`dispatch` 只会 `log::error!`。
* **`check_bundle()` 翻转** ⇒ 排除：它读的是 `NSBundle mainBundle bundleIdentifier`（进程级稳定），13:18:36 就在同一枚 pid 上刚过。
* **应用被 NC 注销** ⇒ 排除：31.2(c) 那两组普查都数得到 com.oschat.app 的记录。
* **泵/运行时死锁** ⇒ 排除：主线程停在 `-[NSApplication run]`，14 枚 tokio worker 全停泊。

剩下三个**现面分不出**：① 泵臂根本没跑（`Err(RecvError::Lagged(_)) => continue` 会把 emit 与 notify **一起静默丢掉**，[supervisor.rs:370](../../crates/app/src/supervisor.rs)）；
② 我们那发 `tauri::async_runtime::spawn` 没跑；③ 插件 `show()` 在 `worker::dispatch` **之前** panic
（`Cargo.toml:14-17` 的 `[profile.release]` 是 `lto="thin"` + `codegen-units=1` + `strip=true`，**没有 `panic = "abort"`** ⇒ panic 被 tokio 吞掉（JoinHandle 丢弃），只打到 stderr，而 pid 2522 的 stderr 是 `/dev/null`）。

**撤回一条本节早些时候说过的过强断言**：WebKit `WebPage::runJavaScriptInFrameInScriptWorld` 的爆发**不能**用来证「某一发的 emit 到了 JS」。
现量基线：`14:19–14:26` 这 7 分钟里该串 **32 行**（约 4 次/分钟），落在收件秒附近的爆发按这个率本来就该出现。
⇒ 这条**不是**判据，本节不据它排除 ①。

⇒ 还能分开这三者的**唯一载体级判据**：带着**可读的 stderr** 重启载体（`open` 拿不到 stderr）。这属于本工作树外的副作用，**先问再动**。

### 31.5 #332（§25.4 ②：桌面 UI 看得见 LAN 对端）**判 PASS**，附一条判据短板

读数取自同一枚载体（pid 2522）`14:23–14:24` 的 `/tmp/m4g_ui 2522 hier`（**14 行**、rc=0）与同窗的表面对读（19 行）：

* 两枚文本**同名** `华为手机`，但分处不同子树、不同环带：`path=…0.0.0` 中心 ≈ **(864.5, 307)**（圈内那支），
  `path=…1.0.0` 中心 ≈ **(1034, 402)**（LAN 那支），**距窗心 (756, 420.2) 分别 ≈157 px 与 ≈279 px**（由读数现算），两枚标签中心相距 ≈176 px；
* LAN 那支紧接着挂 `path=…1.1` 的角标 **`2`**；抽屉/表面对读里那行写的是 **`华为手机（局域网）想发给你文件 …，接`** ⇒ 面级词「（局域网）」在标题里有；
* 圈那支的容器是一枚 `AXButton title='Mac-host 圈子在线'`。
⇒ **两个平面各自的 LAN 对端在桌面 UI 上独立成节点、可区分**——按 §25.4 那一格要的事判 **PASS**。
⚠️ 短板写清：**环上标签文本本身不区分**（两枚一字不差），区分靠的是子树索引 + 半径档位 + 角标 + 抽屉标题里那枚 `（局域网）`。
⚠️ 本节**不**引用 `STAGE=72 / R_RING=34 / R_OUT=54`（[Scene.vue:20-23](../../crates/app/ui/src/Scene.vue)）去反推 vmin：AX 读到的是**标签文本盒**，不是节点中心，换算对不上是意料之中——只报量到的 px。
`14:52` 复量：同一探针同一 pid 回 **0 行**（原因与对照见 §31.6 第 2 条），**不据以改判**。

### 31.6 一条新的「假 0 命中」坑，外加 §22.5① 那面 AX 空值补一枚对照组

1. **`log` 被 zsh builtin 遮蔽**（新，本节才撞上）。裸敲 `log show …` 回 `(eval):log:1: too many arguments`，再套一层 `2>/dev/null` 就成了一场**静默假 0**。
   本节因此废掉**前 6 次读数**（含一次「全场 0 行 `Presenting`」的假读数——真跑起来满窗都是）。
   ⇒ 固定写法：**`/usr/bin/log`**，且每条「0 命中」都要配一枚**对照窗**（同谓词换个窗口必须非 0）才算读到了。【§36 自认：**同一坑本档自己又踩了一次**——（e）下游面第一发裸敲 `log show … 2>/dev/null`，回 `(eval):log:1: too many arguments` + 一场静默 0；本节写的「固定写法」我**没照做**。改 `/usr/bin/log` 后同一谓词同一窗回 **5 行**（含 17:36:10 那对 add）。⇒ 这条规矩的失效方式不是「不知道」，是**新会话里手比脑子快**；下一档起凡 `log show` 一律绝对路径，不允许裸 `log`。】
2. **桌面 AX 面在锁屏/非前景时整棵子树为空**——这一条**不是新的**，§22.5①（本档 line 2643）早写着 `m4g_ui … fields` 回空、
   且明说「§21.4 第 3 条那个冷启动解释不适用于屏锁」。本节只是**补上一枚缺失的对照**：`14:52` 现读 `m4g_ui 2522 hier` 与 `fields` 各 **0 行**（rc=**0**、stderr **0 B**）
   而探针那句「无窗（当前隐藏）」**没打** ⇒ 窗还在；`WebContent 2526` 也还在跑（ELAPSED `02:12:02`）；
   **同一时刻对 Finder 跑同一枚探针回满树** ⇒ 不是系统级 AX 坏了，是这枚 WebView 只在前景时供 AX 树。
   ⇒ 「AX 0 行」不许读成「界面没了」，与手机端那条「CDP 只信前台可见页」同族；判 UI 的格要在亮屏 + 会话 unlocked 的窗里读。
   附带一条（新）：`m4g_ui` 的子命令只有 `fields|hier|press|setv|enabled|type`（现读 `/tmp/m4g_ui.swift:69-122`），
   别的（本节试过的 `sheet`/`ax`）只回一行 `unknown`——**别把 `unknown` 读成读数**。

### 31.7 本节读出来但**不结**的一条

四发的 `kind` 是 text、text、file、file，13:18 那枚也是 text——**同平面（`de…`）、同载体、同 pid**，中间没有任何重编或重启。
⇒ 「13:18 走通了、14:02 起走不通」这一变化**在应用侧**，本节排除到了 31.4 那三个可能为止。
**登记不判**：下一次带 stderr 重启载体时，顺手读一次这四枚候选里到底是哪一个（造法 = 重启后现造一发）。

### 31.8 两条源码侧更正候选（**登记，不夹带**）

1. [platform.rs:120-128](../../crates/app/src/platform.rs) 那条注释的「桌面没有 logcat 那样的对照面 ⇒ 判成只能读横幅本身」——**被本节证伪**：
   app 侧 UN 客户端面（31.2a）+ 自家 `inbox` 表（31.1）合起来就是「每发一行的对照面」，零重编可得。
2. [platform.rs:157-171](../../crates/app/src/platform.rs) 那条 `Ok(false)` 的「NSError 没往上送」——**半截过时**：
   crate 那侧确实一个字没送，但 framework 侧的 `Requested authorization [ didGrant: N hasError: M … ]` 把「有没有错」这件事给读出来了（31.2a 里三组 `hasError: 1`）。
   ⚠️ 它仍只给「有没有」，**不给 NSError 的内容** ⇒ 原注释那半句「分不出成因」仍旧成立，改的是措辞不是判据。
两条都要**下一次合法重编**才进产物；本节**一行代码没改**，也不与任何登记项夹带。
【§34 更正】这一句的**前提错了**：注释不进产物。活产物上三串旧话各回 **0**、同谓词对照组回 **1**（`///`/`//` 编译期就剥掉了），
所以这两条**不需要任何重编**——源码提交即做完，**(f) 已在 §34 结掉、不留尾巴**。原句一字未动，留着当 §31 当时的读数。

### 31.9 本轮动作、载体新鲜度、卫生与复量

* 机器侧动作：**只造了那四发收件**（31.0 的两截亮屏窗内）。读数全是日志 / 只读 SQL / `pmset` / AX 探针 / 三方源码。
* 载体新鲜度（**14:52 现跑**）：桌面 pid **2522** 在跑，WebContent **2526** 在跑（ELAPSED `02:12:02`）；`/tmp/m4lock` = `locked=1 onConsole=1`；
  屏 **14:36:37** 起灭 ⇒ 31.2 那三枚面**都不依赖亮屏**，本节照旧不对「横幅到没到人眼前」作任何新判。
* 台账动**三处**：**新增本节**；§29.5 的（b）就地标「跑完，见 §31」（原句一字不动留着）；§22.4 的 ③④ 各**在行尾追加**一段【§31】（表格单元格内不换行，行数不变）。
* **§2 勾框计数不变**（本节末**现跑** `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**）：④ 两格照旧是登记项，#332 那格本来就不在 §2 的勾框里。
* 不进档：设备序列号 / 圈子名 / 每安装唯一设备号与由它派生的 blob 目录名 / 匹配码 / `secret` / `device_token`；
  消息正文与 `meta_json`（含文件名）**一个字没看、不进档**；所有 ident / uuid / request id 片段一律 `<h>` 或不写；
  `/tmp` 那些 bundle 档（`l21` 16,802,311 B、`l23`、`l26-proc.log` 342,916 B）**永不进档**——里面夹着别的进程的 `<private>` 与网络面。
* 仓库外残留（本轮新增，全在 `/tmp`）：`m4i-l27-unc-face.log`（15 行）+ `.err`（0 B）、`m4i-l27-muted.log`（26 行）+ `.err`（0 B）、
  `m4i-l27-hier.txt`（0 行）、`m4i-l27-fields.txt`（0 行）、`m4i-l27-sheet.txt`/`m4i-l27-ax.txt`（各 1 行 `unknown`）与各自 `.err`（0 B）、
  `m4i-l26f.txt`/`.err`（各 0 B，本节作废）。`oschat.toml` **一次没读**。
* 夹具残留（本轮没清，都不影响下一档）：桌面抽屉停在 `华为手机（局域网）`；手机端 LAN 节点仍是活动设备；
  桌面上方挂着一行旧提示 `这条待确认消息已经不在了（超时或被清理）`；`/sdcard/Download` 里躺着 `m4i-l26.txt`/`m4i-l26b.txt`。
* adb 隧道卫生（本节末**现跑**）：`adb forward --remove-all` → rc=**0**，`adb forward --list` 回**空**（现验）。
  清前那一条是 `tcp:9222 → localabstract:webview_devtools_remote_<手机 pid>`，那枚 pid **与 §30.6 在 13:42 记的同值**
  ⇒ 手机载体自那以后**一次没重启**；设备序列号不进档。
* 复量（本节末**现跑**，都在本节写完后的树上）：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、
  `cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**。
  代码一行没改（本轮只读了 `~/.cargo/registry`、`/tmp/m4g_ui.swift` 与自家 `Scene.vue`/`store.js`，没写任何源码），三门只证两件事：台账没把凭证写进去、后端没漂。
* 下一档剩**两件**：**（e）** 带可读 stderr 重启载体 ⇒ 分 31.4 那三个可能（**先问**，属工作树外副作用）；
  **（f）** 下一次合法重编时把 31.8 那两条注释更正夹上车（不与任何机制改动夹带）。
  【§34】**(f) 已做完**（源码 + 两枚门，见 §34），且它那个「要等重编」的前提是假的（注释不进产物，§34.2）⇒ 下一档只剩 **（e）** 一件。
  【§32：那句「三个可能」读码后**少列了两个**（④′ 读回 None、⑤ send 没人接），而 ① 的 Lagged 形被现量容量削弱；
  （e）的配方因此在 §32.4 升级成「debug filter + 四条具名字符串」——仍**先问再动**。】

## 32. M4i-Q 一枚命令文本的假绿（U137 前置复量顺手撞上的）+ §31.4 那份「三个可能」读码后少列了两个、多算了一个 · 2026-10-22 15:05–15:20

### 32.0 这一档动了什么、没动什么

**零机器侧动作、零重编、一行代码没改。** 读的全是只读面：`git ls-remote`（两枚取法各现捕 rc）、`ps`/`pmset -g log`/`/tmp/m4lock`、
`ls -la ~/Library/Application Support/oschat/`（只看目录项，`oschat.toml` **一次没读**）、自家 [supervisor.rs](../../crates/app/src/supervisor.rs)、
[osshare/server.rs](../../crates/osshare/src/server.rs)、[lan/direct.rs](../../crates/app/src/lan/direct.rs)。
**没有新造收件**（造一发要手机配合 + 亮屏窗，本轮两者都不具备），所以本节**不声称任何载体侧新读数**——32.3 全部来自读码。

### 32.1 U137 前置复量（现跑，结论照旧：**继续环境阻塞**）

* **脚本单源形态**（不依赖任何 checkout，工作目录无关）：`git ls-remote --tags 'https://github.com/EasyTier/EasyTier.git'`
  ——那枚 URL 就是 [upgrade_easytier.sh:45](../../scripts/m1/upgrade_easytier.sh) 里 `UPSTREAM` 的值。现跑 **rc=0**、stdout **36 行 / 2,089 B**、stderr **0 B**，
  按脚本 `:77` 同一套 `awk|sed|grep -E '^v[0-9]+(\.[0-9]+){2}$'|sort -V` 剥完，尾部 `v2.6.3 / v2.6.4 / v2.7.0`。
* **checkout 形态**：`~/projects/github/EasyTier` 里 `git ls-remote --tags origin` 同跑 **rc=0**、**36 行 / 2,089 B**。
* 两枚落盘文件 **sha256 相同** = `7e3e74bb…77d54a2` ⇒ 「两种取法一致」是**字节级读数**，不是尺寸巧合。
⇒ 上游最新仍是 **v2.7.0**，与我们钉的那枚同名 ⇒ 手上仍没有第二个「可解析且不同」的 tag 可演练，
**U137 继续环境阻塞**，不判 PASS 也不判 FAIL（这一条每轮都要现跑，不许引用本节）。

### 32.2 台账里那句命令**照抄会在本仓变红**（新坑，属「0 行 ≠ 没有」那一族）

§30 末行（本档 line 3851）写的是「`git ls-remote --tags origin`，rc=**0**」——**没写在哪份仓里跑**。现读三条：

* `git remote -v | wc -l` = **0** ⇒ **os-chat 一个 remote 都没有**，`origin` 在本仓结构性不存在。
* 在本仓照抄那句：**rc=128**、stdout **0 B**、stderr **181 B**（首行 `fatal: 'origin' does not appear to be a git repository`）。
* 同一条命令套上 `2>/dev/null | tail -1` 之后，`echo $?` 读回 **0**——`$?` 测在包装命令（`tail`）上而不是 `git` 上（§「rc=$? 要紧跟被测命令」那一类），
  于是**红被包装成绿**，而空 stdout 会被读成「上游一个 tag 都没有」。**判据当场指错方向**：那不是「没有新 tag」，那是「命令没跑成」。

⇒ 口径落两条：**（1）** 这类前置复量要用**脚本单源那枚 URL**写，不要写 `origin`；**（2）** 引用一条远程查询当读数时，
`rc` 必须由**那条命令本身**产生（先落盘再 `echo $?`），并把 stdout 的**行数与字节数**一起打——只有 rc 没有行数，红与空读不出区别。
line 3851 已就地补上方向（原句一字不动留着）。

### 32.3 §31.4 那份「三个分不出的可能」——读码后**少列了两个、多算了一个**

两条泵臂的形状**不一样**，而 §31.4 把它们当成同一条：

* **圈子臂** [supervisor.rs:357-372](../../crates/app/src/supervisor.rs)：事件只带 id，`:359` 是
  `s.inbox_get(&n.id).await.ok().flatten()`，读回 None 就 `warn!("收件事件找不到行 id=…")` + `continue`
  ⇒ **notify 整条被跳过，而 emit 也不会发生**。这是**第四种**成因（记作 **④′**），§31.4 把它并进了 ①。
  ⚠️ 更要紧的是那个 `.ok()`：**查询报错也被吞成 None**，走的是同一支 warn。
  生产者顺序现读 [server.rs:538→545](../../crates/osshare/src/server.rs)：`inbox_insert` **await 完**才 `publish_new`
  ⇒ 「行还没写就去查」这一半**不成立**，④′ 只剩「查失败被 `.ok()` 伪装成查无此行」。
* **LAN 臂** [supervisor.rs:416-420](../../crates/app/src/supervisor.rs)：`LanEvent::InboxRow(r)` **整行带在事件里**，
  没有读回那一步 ⇒ **④′ 在这一腿结构上不可能**。生产侧同形 [direct.rs:407-431](../../crates/app/src/lan/direct.rs)：
  `inbox_insert` 成功且 `inserted` 为真才 `send(LanEvent::InboxRow(row))`。
* **⑤（新）**：两处 publish 都是 `let _ = …send(...)`（`server.rs:545`、`direct.rs:430`）。若那一侧**没有活的接收者**
  （泵任务已 `Err(RecvError::Closed) => break` 退出，或订阅来自上一枚 plane），`send` 回 Err 被吞 ⇒
  **emit 与 notify 一起没了，而行照样落库**——这正是 §31 观察到的形状，且它能一次解释四发。
* **① 被现量的容量削弱**：圈子那条通道 `broadcast::channel(256)`（`server.rs:126`），LAN 那条 `(64)`（`lan/mod.rs:156`）。
  四发隔了 21 分钟逐发到达，要触发 `Lagged` 得先积压 >256 条 ⇒ **① 只剩「泵任务已退出」这一形**，而那一形与 ⑤ 同因。
  ⇒ §31.4 那句「`Lagged => continue` 把 emit 与 notify 一起静默丢掉」在**机制上是真的**，但**按本轮读数它不该命中**——这是「多算了一个」。

**合起来对那四发各说多少**：

| 那一发 | 平面 | 结构上不可能 | 还分不出 |
| --- | --- | --- | --- |
| 14:02:49 / 14:13:24 / 14:19:27 | 圈子（`de…`） | —— | ④′、⑤、②、③ |
| **14:23:31** | **LAN（`la…`）** | **④′（事件带整行）+ ①-Lagged（容量 64，单发）** | ⑤、②、③ |

⚠️ ⑤ 在 LAN 那一腿上只剩一条缝隙：同一枚 `tx`、同一分钟里 `Pending` 横幅被读到过（§31.5 的 AX 读数 = 同一支泵任务消费过），
所以「任务在这一发前已退出」需要**两发之间退出**这一读法，而**本档没有秒级证据**钉住 Pending 与 InboxRow 各自的时刻。
⇒ **③④ 两格照旧不判**，本节**不改判据、不放宽判据**；改的只有「缺口落在哪一段」——
**LAN 那一发的缺口现在能钉在 `platform::notify_new_message` 下游（②/③）**，三发圈子那三枚仍是 ④′/⑤/②/③ 四选一。

### 32.4 （e）那一发的配方因此升级（**仍先问再动**）

§31.9 只写了「带可读 stderr 重启载体」。读码后补两点，一发实验才分得开上面这些：

1. 起的时候把过滤放到 **debug**——`share inbox commit`（[server.rs:544](../../crates/osshare/src/server.rs)）是 `tracing::debug!`，
   按 §8.0 那条 release 默认 filter 口径拿不到它；没有这行就分不开「生产者根本没 publish」与「publish 了没人接」。
2. 重启后**现造一发**，stderr 按**具名字符串**判（这四条互斥）：
   * 有 `share inbox commit <id>` **且** 有 `收件事件找不到行 id=<id>` ⇒ **④′**（查失败那一半）；
   * 有前者、无后者、也没有下面两条 ⇒ **⑤/①**（`send` 回 Err 或任务不在 `recv`）；
   * 有 `桌面通知未起来：…`（[platform.rs:143](../../crates/app/src/platform.rs) 的 warn）或 panic 回栈 ⇒ **③**（Err 形 / panic 形）；【§35 复量：这一行现读在 **145**——`ea64966`（§34 那次**纯注释**改动）把它从 143 推到 145；沿 4 个 rev `git grep -n` 读出 **145/143/143/143**。判据本身不变（还是那一发 warn）。】
   * 四条全无而 `share inbox commit` 在 ⇒ **②**（我们那发 `tauri::async_runtime::spawn` 没跑）。
   【§33 复核：这三条**具名字符串**现跑 grep 各 **1 命中**、行号与本节引的一致（`server.rs:544`、`supervisor.rs:361`、
   `platform.rs:143`）；第四条「panic 回栈」不是具名串 ⇒ 上面那句「这四条互斥」要按**三条具名串 + 一枚回栈**读。
   起法与 filter 值的三条更正见 §33.3。】【§35 复量：上一段那句「现跑 grep 各 **1 命中**」按 `grep -rn <串> crates '--include=*.rs'` 现读是 **6 / 3 / 3** 行——这三条串同时是**测试与注释的锚点**，命中数从来不是发射点数；真正的**具名发射点各 1 处**（`server.rs:544` = debug、`supervisor.rs:361` = warn、`platform.rs:145` = warn），这一点现在由 `capture_spec()` 那枚新门钉住，不再靠台账自证。】【§36 实跑：**这张表缺第五种形状，且这四条不互斥**。现造那一发的读数是 `share inbox commit` **1** + `收件事件找不到行` **0** + `桌面通知未起来` **0** + panic **0**——按字面落第二行 ⑤/①；但同一发还读到 `事件出界 inbox:new`（[supervisor.rs:367](../../crates/app/src/supervisor.rs)），而 ⑤/① 的定义就是「没人消费」⇒ **同一发同时命中两行**，表按字面用会**误判成缺口在泵臂**，实际链路一路走到 `usernoted Presenting`。缺的那格是「**全链路跑通、只剩投递末端挂没挂到人眼前**」，读数与口径见 §36.2/§36.3/§36.4。**判据一字未改、未放宽**；这行只登记「表少一列」这一事实。】

这一步要**重启用户正在跑的载体**、还要人解锁，属本工作树外的副作用 ⇒ **动手前问**，本轮没做。

### 32.5 载体新鲜度（15:16:41 现跑）

`ps -p 2522` = **在跑**、ELAPSED **02:31:02**、可执行全路径 `…/target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`
（**release 那一枚**，与 §31.9 记的同值 ⇒ 自 12:45:40 起一次没重启）；`/tmp/m4lock` = `locked=1 onConsole=1`；
`pmset -g log` 现读显示 **15:00:36 转亮、15:10:50 又灭**。⇒ 本节那两截亮屏窗里**没有**任何新收件，32.3 与载体无关。

### 32.6 卫生、门与不进档

* 台账动**三处**：**新增本节**；line 3851 就地补命令方向（原句留着）；§22.4 的 ③④ 各**在行尾追加**一段【§32】（单元格内不换行、行数不变）。
  另在 §31.9 末行尾巴补一句「三个可能」的更正。**一行机制没改。**
* **§2 勾框计数不变**（本节末**现跑** `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**）。
* 三门复量（本节写完后的树上）：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、
  `cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**。
* `/tmp` 新增（都不进档）：`m4i-l28-tags.txt`（36 行 / 2,089 B）与 `m4i-l28b-tags.txt`（同尺寸、同 sha256）、各自 `.err`（**0 B**）、
  `m4i-l28c.txt`（**0 B**）/`m4i-l28c.err`（5 行 / 181 B，那条 128 的 stderr）。
* 不进档：`<id>` 一类 handle 片段、消息正文与 `meta_json`、设备序列号与每安装唯一设备号、`oschat.toml` 内容（本轮只 `ls` 见其 370 B / 17:08 mtime，**没打开过**）。
* 下一档仍剩 **(e)**（配方见 32.4，**先问**）与 **(f)**（§31.8 两条注释进下一次合法重编）；U105 半截仍等登出；U137 仍等上游新 tag。
  【§33：(e) 那三条**具名**字符串按行号复核过（各 1 命中），起法与 filter 值改了，屏锁那半句拦路**读数已过期**——见 33.3 与 33.5。】

## 33. M4i-R （e）那一发的三个前提按读码复量：第三处假话注释就在日志 filter 的成因上 · 2026-10-22 15:34–15:44

### 33.0 这一档动了什么、没动什么

**零机器侧动作**：载体没重启、屏没动（也没解锁）、网络没动、`oschat.toml` 一次没读、**没有新造收件**。
改的是**一处源码注释 + 一枚新门**（外加台账四处，见 33.6）：

* [crates/app/src/lib.rs:29-38](../../crates/app/src/lib.rs)——`DEV_DEFAULT_FILTER` 上方那段注释换掉（**字符串本身逐字未动**、
  `warn,osnet=debug,osshare=debug,app=debug` 还是那一行，机制一行没改）；
* **新增** [crates/app/tests/log_filter_hygiene.rs](../../crates/app/tests/log_filter_hygiene.rs)——三条判据，RED→GREEN 现跑（33.6）。

读的是只读面：钉住的那份上游 checkout（`~/projects/github/EasyTier`，本地 `db289e8` / 2026-10-10，detached 无 tag）、
自家 `crates/osctl/src/logging.rs`、`crates/osnet/tests/archive_hygiene.rs`、`/usr/bin/open` 的 usage 文本、
`ps`、`/tmp/m4lock`（**现跑**）、`/usr/bin/pmset -g log`、`data.sqlite` 的**只读连接**（只点 `count(*)` 与 `received_at`，正文一个没看）。

### 33.1 那句注释原先怪的这行，在钉住的上游版本里不存在

注释原话：「easytier 2.7 的 `sync_route_info` DEBUG 行 Debug-print 整个 `NetworkIdentity`，
里面 `network_secret: Some("…")` 就是 oschat.toml 里那份 circle secret 的明文」。逐条复量：

| 判据 | 现跑读数 | 对照（防静默 0） |
| --- | --- | --- |
| `sync_route_info` 在上游仓里的命中 | **31 行** | 同 predicate 不加宏过滤 = 同一串 31 行 ⇒ 路径与谓词都活着 |
| 其中落在 tracing 宏里的 | **1 行**：`peers/route/peer_ospf_route.rs:3598` 是 `tracing::error!`，打的是 `?ret` `?my_peer_id` `?dst_peer_id`，**一个身份字段都不打** | 同仓 `tracing::debug!` = **64 处** ⇒ 「1 行」不是抓不到 |
| 全仓 tracing 宏里含 `identity` 的行 | **2 行**：`peers/foreign_network/client.rs:37`（**WARN**，`network = ?peer_conn.get_network_identity()`）与 `socket/udp/session.rs:874`（debug，只 `?err` `?peer_addr`） | `NetworkIdentity` 全仓 **37 处**、`easytier-core/src` 里 `network_identity` **190 处** ⇒ 不是搜索面窄了 |
| 那行 WARN 到底带不带明文 | **不带**：`PeerConn::get_network_identity()`（`peers/conn/peer_conn.rs:1410-1421`）把 `network_secret` 写死成 `None`，只从 `info` 拷摘要那一格（真值）⇒ 带得走的是**圈子名 + 真摘要**，不是原文 | 本仓自己的 `archive_hygiene.rs:136` 早写着「今天上游打的是 `network_secret: None`（掩码）」，它 fixture 的行首也是 `WARN foreign_network:` ⇒ 两处**独立对上同一枚形状** |

⇒ 这条属 §31.8 那一族（**假话注释**）的第三处，且是**指错成因**那一型：结论「要压上游」是对的，理由不是那行不存在的东西。

### 33.2 换形后的结论：这条 filter **压不住漏出去的那一行**

`DEV_DEFAULT_FILTER` 的裸 default 是 `warn` ⇒ 33.1 那行 **WARN 正好被放行**。两半截都由新门在测试里现跑判的（不是推的）：

* 按 `DEV_DEFAULT_FILTER` 装 filter：上游 target 的 warn **落地**、debug **不落地**、自家 warn 落地（对照组）；
* 按 `DEV_DEFAULT_FILTER,easytier=off,easytier_core=off,easytier_proto=off` 装 filter：同一枚 warn **不落地**，
  自家 warn 仍旧落地 ⇒ 「压得住」靠的是那三条 `off` 钉，**osctl 有**（`crates/osctl/src/logging.rs` 的 `filter_spec`）、**app 没有**。

这顺手把 §31/§32 一直挂着的那条解释了：那些 `--stderr` 抓取文件为什么自带 `NetworkIdentity` 命中（`l6-open.log` 命中 **1**）——
**不是 `RUST_LOG=debug` 换来的，是 release 裸 `warn` 本来就放行**。

### 33.3 （e）那一发的配方：三条前提各换一枚（**仍先问再动**）

1. **起法**：`/usr/bin/open` 的 usage 现读得到 `--env VAR`、`--stdout PATH`、`--stderr PATH` 三条 ⇒ 设 filter **不需要**
   `launchctl setenv`（那是机器级副作用，本档一次没碰）。§16 那句命令文本因此只改 filter 值、不改起法。
2. **filter 值**：写 `DEV_DEFAULT_FILTER` 整串，**不写裸 `debug`**。要多读的那行 `share inbox commit` 是 `osshare` 的 debug，
   整串里 `osshare=debug` 就拿得到（33.2 第一半截就是它的静态证据）；裸 `debug` 只多换来上游 64 处 debug 站点全放行，
   而 33.1 量到的「那些行不打身份」**只钉得住这一版**上游，漂一版就没保证。
3. **抓取文件的 `永不进档` 是无条件的**：按 33.2，filter 怎么写都放行那行 WARN（圈子名 + 真摘要）⇒
   「用了保守 filter 就可以进档」这句话没有资格说。

### 33.4 登记（**不修**）：app 侧 filter 缺那三条 `off` 钉

修它是**行为改动**，不是文案改动：加上那三条钉会把 M4h §3.1 用来做旁证的上游 WARN 一起压掉。【§35 更正：这句的**归因**是假的——M4h §3.1 那面 U117 拒绝面判的是**自家**那行 warn `接入面没收下这一发`（每腿 6 行、比接受腿多出的正好 1 行就是它），与上游 `foreign_network` 那行无关 ⇒ 「加钉会拆掉 U117 的旁证」不成立。裁决与三条独立理由见 §35.1。】
且本档唯一一次合法重编已花（33.5 载体仍旧是 12:45:40 起那一发）⇒ 按「验收缺陷可登记不阻塞收尾」进下一档裁决，
判据就现成在那枚新门里（`only_the_upstream_off_pins_block_that_warn` 就是「加上钉会怎样」的读法）。【§35 结掉：裁决 = **不加**——那三条钉不进 `DEV_DEFAULT_FILTER`（承重的理由是读码得到的分支结构：常量只到得了 dev 那一面，release 载体与显式 `RUST_LOG` 两面都不经它 ⇒ 加钉对历史上那两份抓取文件**一字不效**）；落点搬到 **(e) 那一发的 filter 串**上，单源 = `capture_spec()`（[log_filter_hygiene.rs:77](../../crates/app/tests/log_filter_hygiene.rs)）。三条理由、代价与两次证红见 §35.1–§35.2。】

### 33.5 载体新鲜度与拦路换形（15:34–15:35 现跑）

`ps -p 2522` = **在跑**、ELAPSED **02:48:33**（15:34:12）⇒ 自 §32.5 那次读数起**一次没重启**，仍是 release 那一枚产物。
`/tmp/m4lock` **现跑** = **`locked=0 onConsole=1`**（15:34:35）——⚠️ 这一条本轮我自己先踩了一次：`cat` 出来是 53,576 B Mach-O 的段名，
line 3176 早写着「**要跑不要 `cat`**」，踩对了那条坑才算复量。`/usr/bin/pmset -g log` 现读显示 **15:20:33 转亮**（15:10:50 那次灭在前）。
⇒ **§31/§32 那句「拦路是屏锁」的读数已过期：解锁亮屏窗此刻正成立，(e) 的屏前提不需要等**。
库里最新一行仍旧 **14:23:31**（只读 `count(*) = 23`、`max(received_at) = 1792650211804`）⇒ 15:20 之后**没有任何新收件**；
`data.sqlite` 的 mtime 现读 **14:55** 而无新行 ⇒ 「**文件 mtime 不能读成新收件**」这条也钉在这里。

### 33.6 卫生、门与不进档

* 台账动**四处**：**新增本节**；§2 开头那段命令文本就地补【§33 更正】（原句留着）；§32.4 末条就地补【§33 复核】（四条措辞改「三条具名串 + 一枚回栈」）；
  **§12.4 第二条就地补【§33 复量】**——它那句「全仓唯一一处是 `lib.rs:31` 的注释」的指涉物被本轮换掉了，
  不换掉这条口径就成了假话（改法与两条 predicate 的现跑读数都在那一处，原句一字未动留着）。
* **§2 勾框计数不变**（本节末**现跑** `grep -c '^- \[ \]'` = **0**、`grep -c '^- \[x\]'` = **24**）。
* 四门复量（本节写完后的树上）：`cargo test -p app --test log_filter_hygiene` = **3 passed / 0 failed**（新门；RED 那一次是同一条命令、
  改注释**前**现跑，红在那句「注释还在怪 `sync_route_info`」）、`cargo test -p app --lib` = **134 passed / 0 failed**、
  `cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**、`cargo test -p app --test notify_backend` = **7 passed / 0 failed**；
  `cargo clippy -p app --all-targets` = **无 warning**。（补完 §12.4 那条与 33.0/33.6 这两处措辞后**又现跑一遍**
  终树：新门 **3**、`--lib` **134**、`archive_hygiene` **5**、`notify_backend` **7**、clippy 只打 `Finished`（无 warning），数一个没变。）
  【§34 复量】那两处 **7** 都是 §33 当时树上的真读数；本档 **(f)** 又往 `notify_backend.rs` 里加了两枚门 ⇒ 现跑 **9 passed / 0 failed**（§34.4）。】
* **没有新增 `/tmp` 工件**。一次 `pmset -g log` 没加 `-a`/`cut` 抓出 52.7 KB 二进制噪音，那份落在 Qoder 的 tool-output 目录（**不在仓内、不进档**），
  正确读法已写进 33.5。
* 不进档：`secret` / `device_token` / 匹配码 / 设备序列号 / `lan-…` 每安装唯一设备号 / 热点网关 MAC / 圈子名 /
  上游那行 WARN 带的圈子名与摘要格（本节**只引命中计数与字段名，一个值没抄**）；消息正文与 `meta_json` 一个字没看。
* 下一档仍剩 **(e)**（配方按 33.3，**屏前提此刻成立，仍先问**）、**(f)**、新登记的 33.4 那三条钉、U105 半截仍等登出、U137 仍等上游新 tag。
  【§34】**(f) 已做完**（§34），且 §34.2 量到「注释不进产物」⇒ 它根本不需要重编；其余四项照旧。

---

## 34. M4i-S （f）跑完了——但它「进产物」那个前提是假的：注释压根不进产物，两枚门各被**故意贴回旧文本**证红过一次 · 2026-10-22 15:47–15:58

### 34.0 这一档动了什么、没动什么

**零机器侧动作、零重编**（本档唯一一次合法重编仍旧花在 §26）：载体没重启、屏没动、网络没动、没新造收件、`oschat.toml` 一次没读。
改的是**两条源码注释 + 两枚静态门**，机制、判据、用户可见文案一字没动：

* [crates/app/src/platform.rs:120-130](../../crates/app/src/platform.rs)（桌面 `notify_new_message` 的 doc）与
  [crates/app/src/platform.rs:164-168](../../crates/app/src/platform.rs)（`request_notify_auth` 里 `Ok(false)` 上方那段 `//`）；
* **新增**两枚门：[crates/app/tests/notify_backend.rs:202](../../crates/app/tests/notify_backend.rs) 与
  [crates/app/tests/notify_backend.rs:247](../../crates/app/tests/notify_backend.rs)（该档 7 条 → **9 条**）。

提交：**`ea64966`**。台账动**四处**：新增本节 + §31.8 / §31.9 末条 / §33.6 各就地补一段（原句一字未动）。

### 34.1 两条更正各自改了什么、门钉的是哪一句

| 处 | 旧话为什么失实 | 新话怎么说 | 门判什么 |
| --- | --- | --- | --- |
| 桌面 doc（:120-130） | 「而桌面没有 logcat 那样的对照面 ⇒ 判成只能读横幅本身」——§31.2a 的 UN 客户端投递行 + §31.1 的 `inbox` 表合起来就是每发一行的对照面，零重编可得 | 点名那两枚面，并把「§22.1 那一格当初确实只有横幅一具面」留成历史陈述 | 旧两串（`没有 logcat 那样的对照面`、`只能读横幅本身`）**不得出现**；`inbox` 与 `31` **必须出现** |
| `Ok(false)` 内注释（:164-168） | 「NSError 一个字都没往上送」是**crate 这一层**的事实，写成无限定的句子就成了假话：framework 侧那行 `Requested authorization [ didGrant: … hasError: … ]` 把「这一发带没带错」读得出来（§31.2a 记的三组 `hasError: 1`） | 把范围限定到 crate，并写清 framework 那半截**给有没有、不给内容** ⇒ 成因仍分不出 | `NSError 一个字都没往上送`**不得出现**；`crate` 与 `hasError` **必须出现** |

⚠️ 用户可见那行 warn（`通知授权没拿到：… crate 只回 granted，NSError 没往上送`）**没动**，两条理由各独立：
（1）它自带主语「crate」，在 crate 这一层成立——失实的是**没带范围限定词**的那句注释；
（2）`scripts/m4/desktop_bundle.sh` 的 `AUTH_HITS=` 与门 `the_deny_line_does_not_blame_a_user_who_never_clicked` grep 同一枚锚点，
换措辞要两处一起动，而且**那一行是真进产物的字符串**，改了不等重编就是「测试绿、产物旧」。

### 34.2 §31.8 那句「两条都要下一次合法重编才进产物」是假前提——注释不进产物

活的产物 = **跑着的那一枚**（`target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`，Mach-O mtime **12:43:32**）。
同一条命令 `/usr/bin/grep -a -o <串> <产物> | wc -l` 现跑：

| 谓词 | 计数 | 这一发证明 |
| --- | --- | --- |
| `通知授权没拿到` | **1** | 对照组（真字符串，编译进 `__cstring`）⇒ 谓词看得见中文 |
| `crate 只回 granted` | **1** | 对照组第二枚（同一条 warn 的后半截） |
| `没有 logcat 那样的对照面` | **0** | 旧注释话术：产物里**从来没有过** |
| `只能读横幅本身` | **0** | 同上 |
| `NSError 一个字都没往上送` | **0** | 同上 |

⇒ `///` 与 `//` 在编译期就剥掉了，所以 **(f) 不需要任何重编**，源码提交即做完、不留尾巴；§31.8 那句登记的前提本身是错的（就地补了更正）。

**踩到的坑（编码层的静默 0）**：第一发我用 `strings -a` 扫，两串对照组也回 0——但那时扫的是**错的产物**，一枚因盖着另一枚。
把产物换对后单独再证一次（同一条 `strings -a`，活产物）：`通知授权没拿到` → **0**、`crate 只回 granted` → **0**，
而**同一份字节**上 `strings -a | grep -c granted` = **9**（同一条字面量的 ASCII 半截看得见）、`grep -a -o` 那两串各回 **1**
⇒ `strings` 默认只认 ASCII 可打印字节，中文 UTF-8 整段看不见，这是**工具选型层**的静默 0。
「每个 0 命中要同谓词对照组」这条在选工具之前也成立：先测谓词看不看得见目标字符集。

**踩到的坑（产物要先按「跑着的那一枚」解析）**：我一开始扫的是 `/Applications/oschat.app/Contents/MacOS/app`
（mtime **10-20 08:15**、`CFBundleShortVersionString` 0.2.0），那是 §26 换 UN 后端**之前**的旧装机；
`ps -p 2522 -o comm=` 现读才把活载体指到 `target/release/bundle/…/oschat`。顺带两枚 Mach-O 文件名不同（`app` vs `oschat`，跟包名走），
这与 §26.9 签名标识符那一读对得上——**认产物不能认目录**。

### 34.3 两枚门的 RED→GREEN，且第二次 RED 是**主动贴回旧文本**证的

* 上一窗加门时：`cargo test -p app --test notify_backend` = **7 passed / 2 failed**（两条新门）。
  第一发 RED **原因不对**：`Vec::position` 命中的是 Android 那具同名函数——两具 `pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {`
  在 `platform.rs` 里**字节级相同**（现读 Android 在 **:102**、桌面在 **:132**），panic 回显的是 Android doc。
  改判法：桌面那一具由它上一行 `#[cfg(not(target_os = "android"))]` 认（**同签名双函数**这一型，锚点必须带 cfg 那一行）。
* 本节复量（不等上一窗的记忆，自己再证一次）：在 `git status` 干净的树上把两条**旧注释原文**用脚本临时贴回 → 现跑
  = **7 passed / 2 failed**，红的正是 `the_auth_comment_scopes_the_nserror_claim_to_the_crate`（panic 在 :274）与
  `the_desktop_comment_names_both_comparison_faces`（:236），且后者的回显首行是 `/// 桌面收件通知（M4g spec §5）…`
  ——**桌面 doc，不是 Android** ⇒ 绑定正确 + 两枚门都非空转。
* `git checkout -- crates/app/src/platform.rs` 还原后 `git status` **干净**、`notify_backend` = **9 passed / 0 failed**。

### 34.4 门复量（终树，16:00:30–16:00:54 现跑——台账两处措辞改完之后再跑一遍，五枚读数一个没变）

`cargo test -p app --lib` = **134 passed / 0 failed**、`cargo test -p osnet --test archive_hygiene` = **5**、
`cargo test -p app --test log_filter_hygiene` = **3**、`cargo test -p app --test notify_backend` = **9**；
`cargo clippy -p app --tests` = `Checking app v0.2.0` + `Finished`，**无 warning**。
（`archive_hygiene` 第一发我按 `-p app` 跑，cargo 直接回 `no test target named archive_hygiene in app package` 并列出它在 `osnet`——那是**包名猜错**、不是判据红。）

### 34.5 载体新鲜度、卫生与下一档

* `ps -p 2522` = **在跑**、ELAPSED **03:07:31**、`lstart` **12:45:39** ⇒ 自 §33.5 那次读数起**一次没重启**，仍是 §26 那一枚 release 产物。
* `/tmp/m4lock` **现跑**（15:57:37）= **`locked=0 onConsole=1`**；`pmset -g log` 现读 **15:50:05 灭 / 15:52:51 转亮**
  ⇒ **解锁亮屏窗此刻成立**，(e) 不必等屏（这一条每档要重测，引用即过期）。
* 只读 SQL：`count(*) = 23`、`max(received_at) = 1792650211804` ⇒ 与 §33.5 **同值**，14:23:31 之后没有新收件（15:20、15:52 两次亮屏都没造发）。
* U137 前置**本档重测**（脚本单源形态，`git ls-remote --tags 'https://github.com/EasyTier/EasyTier.git'`）：**git rc=0**、
  全量 **36 行**、stderr **0 B**、最新 tag 仍旧 **`v2.7.0`** ⇒ **继续环境阻塞**，不判 PASS 也不判 FAIL。
  ⚠️ 顺手又踩了一次 §32 那条坑的变体：`timeout 40 git …` 在 macOS 上不存在（`command not found`），
  而紧跟其后的 `echo $?` 回的是**管道尾**的 0——把 `OUT=$(…); RC=$?` 拆开才拿到 git 自己的 rc。
* store 目录按 `lsof -p 2522` 现读找回 = `~/Library/Application Support/oschat/`（活的句柄是 `data.sqlite` 与它的 `-shm`/`-wal`，§33.5 早写着这同一个文件名）；
  上一档我按 bundle id **猜**过一次路径（`…/com.oschat.app/`）、`sqlite3` 打开失败——那是猜、不是读数，本轮改成从活的进程问。
* 不进档：设备序列号 / 圈子名 / 每安装唯一设备号 / 匹配码 / `secret` / `device_token`；消息正文与 `meta_json` 一个字没看；
  产物路径里只写 bundle 相对那一段。**无新增 `/tmp` 工件**（`/tmp/u137.err` 是 0 B 的 stderr 落点，随本档作废）。
* 下一档剩**四件**：**(e)**（配方按 33.3，屏前提此刻成立，**先问**——动的是载体，属工作树外副作用）、
  §33.4 那三条 `off` 钉的裁决、U105 半截等登出、U137 等上游新 tag。
  【§35：四件里的**第二件已裁决并结掉**——裁决 = **不加**，落点从源码常量搬到（e）那一发的 filter 串（§35.1）；
  下一档剩**三件**：**(e)**（配方按 33.3，屏前提 16:41 复量仍成立，**先问**——动的是载体）、U105 半截等登出、U137 等上游新 tag。】

---

## 35. M4i-S §33.4 那三条 `off` 钉的裁决：**不加**——落点从常量搬到（e）那一发的 filter 串、单源钉进 `capture_spec()`；顺带抓到第五处假话，这一处写在**我自己上一档写下的句子**里 · 2026-10-22 16:05–16:50

### 35.0 这一档动了什么、没动什么

**零机器侧动作、零重编**（本档唯一一次合法重编仍旧花在 §26）：载体没重启、屏没动、网络没动、没新造收件、
`oschat.toml` 一次没读、DB 只按只读方式点过两个键（35.5）。四处改动全属**不进产物**那一类（§34.2 已量过）：

* [crates/app/src/lib.rs:35](../../crates/app/src/lib.rs) 注释**行内替换**——文件仍 **488** 行、常量仍在 **:39** ⇒ **零行号漂移**（35.4 立的那条规矩，本轮自己先用上了）；
* [crates/app/tests/log_filter_hygiene.rs](../../crates/app/tests/log_filter_hygiene.rs) **3 条 → 5 条**，新增 `capture_spec()`（:77）作单源；
* [crates/osctl/src/logging.rs](../../crates/osctl/src/logging.rs) 模块文档第 2 条（第四处假话注释）+ 同文件内两枚测试的判据文本；
* **新增** [crates/osctl/tests/log_doc_hygiene.rs](../../crates/osctl/tests/log_doc_hygiene.rs)（**2** 条，osctl 第一枚 `tests/` 独立目标）。

时间戳现读（`stat -f %Sm`）：`log_doc_hygiene.rs` 16:16:42、`logging.rs` 16:21:08、`lib.rs` 16:29:31、
测试文件 16:44:55。三处代码 sha/行数复核：`logging.rs` **235** 行、sha256 前缀 `45c810039e2fd86a`（与 §34 记下的同一枚，之后未动）。

### 35.1 裁决：**不加**——那三条 `off` 钉不进 `DEV_DEFAULT_FILTER`

**理由一（承重，读码）**：这枚常量到不了那两面真正会漏的面。[lib.rs:44-46](../../crates/app/src/lib.rs) 只有三条分支：

`EnvFilter::try_from_default_env()` **先赢** ⇒ 任何显式 `RUST_LOG` 那一发**不经常量**；否则
`cfg!(debug_assertions)` 才读它 ⇒ release 载体走裸 `"warn"`，**也不经常量**。
历史上产出那两份带圈子名/摘要的 `--stderr` 抓取文件的恰恰是另外两面——**release 载体**与**显式 `RUST_LOG` 那一发**。
⇒ 把钉加进常量，两案皆无效。（第三面 = dev 手跑、无 env，它是唯一读常量的那面。）

**理由二（代价）**：加钉唯一的作用面就是 dev——那三面里只有它被改，改完 dev 手跑的上游可视性清零
（`get_conn_info` / `foreign_network` 那一组诊断行不再出现）。上游证据有两条正规读法：osnet `error.rs:23` 许诺的
`RUST_LOG=debug`（osctl 侧已带钉，M4n）与 VPS hub 自己的日志。

**理由三（危害早已量化且双拦）**：钉住的上游 v2.7.0 复量（§33.1、§33.2）——那一行是 **WARN**，
`get_network_identity()` 把 `network_secret` 写死成 `None` ⇒ **没有明文**；带得走的是圈子名 + 真摘要 + 对端 URL + noise 公钥；
摘要反推不动（`gen_secret()` = 20 位 `Alphanumeric`，[onboard.rs:168-174](../../crates/osshare/src/onboard.rs)，≈119 bit）；
圈子名与摘要早被 [crates/osnet/tests/archive_hygiene.rs](../../crates/osnet/tests/archive_hygiene.rs) 拦在档外（判 `docs/` 全量）。
⇒ 加钉换来的是「抓取文件少一组诊断行」，**换不来任何一条尚未成立的卫生保证**。

**落点**：裁决不落在源码常量上，落在 **(e) 那一发的读取面**——显式 `RUST_LOG` 用 `DEV_DEFAULT_FILTER` 全串**再加**三条上游 `off`。
代码侧的产物就是 `capture_spec()`：台账与 §32.4 的判据今后引它，不再手抄。
代价说清：§33.4 登记的那枚「缺陷」没有被修，被改掉的是它指错的落点。

### 35.2 单源、两枚新门、三次证红

`capture_spec()`（[log_filter_hygiene.rs:77](../../crates/app/tests/log_filter_hygiene.rs)）拼出的就是 (e) 要交给 `RUST_LOG` 的那枚串。
现值——**不是手抄**，是变异 3 的 panic 文本自己带出来的：

`warn,osnet=debug,osshare=debug,app=debug,easytier=off,easytier_core=off,easytier_proto=off`

| 门 | 钉什么 | 证红读数（16:42–16:45 现跑，逐次还原） |
| --- | --- | --- |
| `fixture_levels_are_the_levels_the_real_lines_emit` | §32.4 分档表依赖的三行**档位**由真实源码校验：`emit_level()` 读文件、只认带 `tracing::` 宏的那一发，读不到文件 / 零命中 / 多命中**各判红**（锚点找不到就判红）。现读 `server.rs` = debug、`supervisor.rs` = warn、`platform.rs` = warn | 变异 1 期望档 `debug`→`warn`：`left: "debug" right: "warn"`；变异 2 把源码 [platform.rs:145](../../crates/app/src/platform.rs) 的 `warn!` 改成 `debug!`：红在同一处断言的第三段（:228），消息是 ③ 那句 |
| `capture_spec_reaches_every_named_string_and_still_drops_upstream` | 那枚串里三条**自家具名串一枚都不丢**、上游两档（debug + warn）**全压住**——否则「抓取文件里没有 `share inbox commit`」分不清是「生产者没 publish」还是「被我们自己的钉压掉了」 | 变异 3 追加 `,osshare=off`：红并点名 `own share debug`，panic 里带出整串 |

三次变异还原后：`cargo test -p app --test log_filter_hygiene` = **5 passed / 0 failed**（16:45:22 现跑），
`git status` 里 `platform.rs` **已不在列** ⇒ 反向 Edit 逐字改回，字节级还原，**零重编债**。

⚠️ 三条口径：
* **fixture 与载体不同形**：fixture 的 fmt layer 用 `with_target(true)`，桌面载体用 `.with_target(false)`
  （[lib.rs:72](../../crates/app/src/lib.rs)）⇒ 抓取文件按**消息文本**判，两档都落地，结论可传，但别按 target 读。
* **同 target 后写的赢**：`osshare=debug` 之后再写 `osshare=off` ⇒ off 生效（变异 3 正是被这条抓住的）。
  这也是「三条钉必须排在用户段之后」（M4n 那条 osctl 口径）背后的同一个语义。
* 门头部注释写明 fixture 的 target 名是按 §32.4 那三条**具名串的发源地**拼的，不是泛泛的「自家日志」。

### 35.3 第四处假话注释：osctl 模块文档那句「明文」+ 门住对面

[crates/osctl/src/logging.rs](../../crates/osctl/src/logging.rs) 模块文档第 2 条原先把上游那行说成
「DEBUG 打整个 `NetworkIdentity`，里面 `network_secret: Some("…")` 就是 circle secret 的**明文**」——两处失实：
级别是 **WARN**，且 `network_secret` 是 `None`、没有明文。新话点名 `peers/foreign_network/client.rs:37`、`WARN`、`None`，
把外泄类别写成「圈子名 / 对端 URL / 真摘要」，并写明「要看上游那一组去 VPS hub，osctl 侧的三条钉是硬压」。
同文件内两枚测试里重复的同一句旧话一并改掉——不改的话，门会先在自己的判据文本上失配。

**门住哪：断言「某串不得出现」的门必须住在被扫文件的对面。** 写在 `logging.rs` 里的那枚门会把自己那条判据字符串读进去 ⇒ 永远红。
⇒ 新增 `crates/osctl/tests/log_doc_hygiene.rs`：① 三串旧话（`就是圈子里那份 secret 的明文`、`明文 circle secret`、
`别让明文 secret 落在用户机器上`）**不得出现**在 `logging.rs`；② 模块文档**必须**点名 `foreign_network` + `WARN` + `None`。
这一型不是本轮新坑：同族自指坑的第一次实撞记在 **§14**（「扫描面只取 `crates/*/src`、不取 `tests/`」那段，台账 :1695 附近）——
本文件头部注释原先把它错引成 §22.5，本轮复量按 §14 改对（这是第五处，也是本轮最后一处需要更正的指涉）。

### 35.4 两处台账失实是我这一档造成的 + 立一条规矩 + 四条工具层坑

1. **行号漂移**：`ea64966`（§34 那一发**纯注释**改动）把 `桌面通知未起来` 那行 warn 从 **143** 推到 **145**
   ⇒ §32.4 与 §33 复核里引的 `platform.rs:143` 就地失实。沿 4 个 rev 复量（`git grep -n`）：
   `ea64966` **145** / `ea64966^` **143** / `787e8ed` **143** / `c747303` **143** ⇒ 分界就在 `ea64966`。
2. **「各 1 命中」的口径**：§33 复核那句按 `grep -rn <串> crates '--include=*.rs'` 现读是 **6 / 3 / 3** 行——
   这三条串同时是**测试与注释的锚点**，命中数从来不是发射点数。真发射点各 **1** 处
   （`server.rs:544` / `supervisor.rs:361` / `platform.rs:145`），由 35.2 那枚新门钉住。
3. **§33.4 自己的归因是假的**：它写「加钉会把 **M4h §3.1 用来做旁证**的上游 WARN 一起压掉」。回到那一节的实际读数——
   U117 拒绝面判的是**自家**那行 warn `接入面没收下这一发`（每条腿 6 行，比接受腿多出的正好 1 行就是它），
   与上游 `foreign_network` 那行无关 ⇒ 归因就地改掉。**裁决不受影响**：35.1 的理由一与理由三各自独立成立。
4. **立规（本轮起的）**：动任何注释之前先 `grep` 台账有没有按 `文件:行号` 引用被改文件；被引用就在**同一次提交**里就地更正，
   并优先用**行内替换**保住行数与行号（35.0 那枚 lib.rs 注释就是这么做的）。
5. 四条工具层坑，全在本轮当场踩到（都不新，但都踩了）：
   * zsh 里 `${PIPESTATUS[0]}` 是**空串**（zsh 用小写 `$pipestatus` 且下标从 1 起）⇒ 管道后打印 rc 读到空，**空不是 0**。
   * `for t in "app --lib"; do cargo test -p $t` ⇒ zsh **不做词分割**，`app --lib` 被当成一枚包名，rc = **101**；
     那是**用法红**，不是判据红——本轮同一枚坑踩了第二次，改成逐条显式调用才拿到 rc=0。
   * `--include=*.rs` 不加引号会被 zsh 拿去 glob ⇒ 整条 grep **静默 0 命中**，**对照组自己可以是 0**；
     加引号后同谓词（`tracing::` 全 `crates/`）读到 **149** 行。
   * `git grep -n "$c:path"` 里 `$c:c` 会被 zsh 当 history modifier 吃掉 ⇒ 先 `spec="${c}:…"` 再传；
     从 `git grep` 输出里取行号别用贪婪 `sed 's/.*://'`（它把行号一起删了，本轮第一发就读了个内容当行号），用 `awk -F: '{print $3}'`。

### 35.5 载体新鲜度与 (e) 的三条前提（16:41–16:42 现跑）

* `ps -p 2522 -o pid=,etime=,lstart=` = **`2522 03:56:12 Thu Oct 22 12:45:39 2026`**（16:41:51）
  ⇒ 自 §26 那一枚 release 产物起**一次没重启**（§33.5、§34.5 之后仍成立）。
* `/tmp/m4lock` **现跑**（同刻）= **`locked=0 onConsole=1`**；`/usr/bin/pmset -g log` 现读
  **16:38:13 灭 / 16:38:41 转亮**（更早 16:03:01 灭 / 16:04:51 亮）⇒ **解锁亮屏窗此刻成立**（每档要重测，引用即过期）。
* store 路径按活的句柄找回（`lsof -p 2522` = `…/Application Support/oschat/data.sqlite` 与它的 `-shm`/`-wal`）；
  只读点键：`sqlite3 "file:…?mode=ro" "select count(*), max(received_at) from inbox;"` = **23 / 1792650211804**
  ⇒ 与 §33.5、§34.5 **同值**，14:23:31 之后没有新收件（16:04、16:38 两次亮屏都没造发）。
* ⇒ (e) 的三条前提里只剩**载体档位**这一条要处理：在跑的这枚是 release，默认 filter 是裸 `warn`，
  而 (e) 要多读的 `share inbox commit` 是 **debug** 档 ⇒ 必须按 §33.3 的起法带**显式 `RUST_LOG`**（值就是 35.2 那枚串）。
  重启用户正在跑的载体 + 现造一发属**本工作树外的副作用** ⇒ **动手前问**，本轮没做。

### 35.6 门复量（终树，写台账之后再跑一遍）与不进档

`cargo test -p app --lib` = **134 passed**；`--test log_filter_hygiene` = **5**；`--test notify_backend` = **9**；
`-p osnet --test archive_hygiene` = **5**；`cargo test -p osctl` = `unittests src/main.rs` **22** + `tests/log_doc_hygiene.rs` **2**
（另两块 `src/lib.rs` 与 `Doc-tests` 各 **0**，是本来的形状，不是本轮造成的空目标）。
`cargo clippy -p app --tests` 与 `-p osctl --tests` 各 **rc=0**、stderr 各 **2 行**、`grep -c warning` 各 **0**。
【就地更正（提交前终树复量，同一节同一判据）：`rc=0` 与 `warning=0` 复量照旧，**stderr 改读 1 行**——那「2 行」是
冷缓存多打的 `Checking app v0.2.0` 一行（§35.2 那次实测见本档 4261 行），热缓存只剩 `Finished`。**行数是缓存形态，不是判据**；
这一格判的是 rc 与 warning 两枚，两者都没漂。】
⚠️ 上面这一串是在**已经踩过**「`-p $t` 不分割 ⇒ rc=101」之后逐条显式跑出来的；rc 一律 `>file 2>&1` 之后直接读 `$?`，不走管道。

* 台账：新增本节 + **四处就地补**（§32.4 那条 bullet 与它下面那段【§33 复核】、§33.4 末句、§34.5 末条），
  原句一字未动、全部**行内**追加 ⇒ 台账自身没有行号可漂；本档行数 **4279 → 4409**（现读 `wc -l`）。【就地补：4409 是这一节写完那一刻的数；紧接着本 §35.6 给 clippy stderr 那一格加了 3 行更正 ⇒ 终读 **4412**。漂的是**本档自己**，两处数字都对应各自那一刻的 `wc -l`。】
* 活文档 `m2-app-acceptance.md` 的 `osctl` 那一行就地补【M4i §35 更正】（同一格、同一行、不加竖线，表结构未动）。
* 不进档：设备序列号 / 圈子名 / 每安装唯一设备号 / 匹配码 / `secret` / `device_token`；摘要一律写不含数字的占位串；
  消息正文与 `meta_json` 一个字没看；`oschat.toml` 一次没读。
* `/tmp` 工件：本轮新增的都是门读数落点（`m4i-s35.[a-g].log`）与两处变异前的 `.orig` 快照，**随本档作废、已删**；不进档。
* 下一档剩**三件**：**(e)**（配方 §33.3 + filter 值取 35.2 那枚串，屏前提 16:41 复量成立，**先问**）、
  **U105** 半截（等用户注销登录）、**U137**（等上游新 tag；本轮 §34.5 那次单源命令复量仍旧 `v2.7.0`）。
  【§36 落成：**(e) 已实跑**，见 §36；这三件里只剩 U105 / U137 两件，§36.9 另立了下一档的清单。】

---

## 36. M4i 的 (e) **实跑了**：一发收件第一次从库写一路读到 `usernoted Presenting`；§32.4 那张表因此露出「缺第五种形状」；三条工具层坑（两条本档早写着，这一档又踩了一遍）· 2026-10-22 17:15–17:56

### 36.0 这一档动了什么

只动台账：新增本节 + **三处就地补**（§22.4 的 ③、④ 两格、§31.6 那条 `log` builtin 坑、§32.4 那张表的【§33 复核】段末）。
原句一字未动、全部**行内**追加 ⇒ 写完三处就地补、还没写本节时现读 `wc -l` 仍是 **4412**（与 §35.6 终读数同值），
**本节之前的所有行号没有漂**；本节是**追加到档尾**，只影响本节之后的行号。源码、门、产物本节**一个字没改**。
（终读 `wc -l` = **4537**；这个数字是**行内**填的，且**填完又漂过一次**——36.5 那条校正加了 1 行，本节按 §35.6 立的规矩就地改成终值 ⇒ 与本行自洽。【§36.10 落成后本档终读 = **4572** 行，那一格再加一次：本节这类「只在 EOF 追加」的档**每加一段就要把这一格改一遍**，没有别的办法。】两格表结构复量：`sed -n '2642p'` / `'2643p'` 的竖线数 HEAD 与现在**同为 4**，本节没往单元格里插竖线。）【§40 落成后本档终读 = **5025** 行；这一格从 4572 起**欠改了两档**——§39 追加到 4935 时没回来补、本节又追加到 5025 ⇒ 按 §35.6 立的规矩此刻一并补上，行内、不加行。】

### 36.1 载体、起法与 filter（全部现量）

| 项 | 读数 |
| --- | --- |
| 载体 | pid **38445**、`lstart` = **Thu Oct 22 17:15:00 2026**、可执行全路径 `…/target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`（**release 那一枚**，与 §26–§35 同一路径） |
| 起法 | `/usr/bin/open -g --env 'RUST_LOG=<capture_spec() 那枚串>' --stdout /tmp/m4i-e.out --stderr /tmp/m4i-e.err`——**没有**用 `launchctl setenv`（机器级副作用，§33.3 就写明不用它） |
| filter 复量 | `ps eww -p 38445` 现读 `RUST_LOG=warn,osnet=debug,osshare=debug,app=debug,easytier=off,easytier_core=off,easytier_proto=off`，与 [log_filter_hygiene.rs:77](../../crates/app/tests/log_filter_hygiene.rs) 的 `capture_spec()` **逐字一致**（单源，本节不重抄判据） |
| stderr | **39 行 / 5,619 B**（17:49:33 快照；载体还在跑 ⇒ 计数一律标**快照时刻**），跨度 `09:15:00.855300Z → 09:48:28.753685Z`；档位 **DEBUG 38 / WARN 1 / ERROR 0** |

### 36.2 §32.4 分档读数（那一发按具名字符串判）

现造一发 = 手机 → 桌面的一枚 **file** 收件（圈子面，`from_hostname` 掩码 `de…`）。判据词全部用**固定串** `grep -c`（不用 `-E`，原因见 36.7②）：

| 具名串 | 命中 | 档位 |
| --- | --- | --- |
| `share inbox commit` | **1** | debug |
| `收件事件找不到行` | **0** | warn |
| `桌面通知未起来` | **0** | warn |
| `panic` | **0** | — |
| `事件出界`（**不在 §32.4 表里**） | **4** = 这一发的 `inbox:new` 1 枚 + 启动期 `peers:changed`×2 / `circle:changed`×1 | debug |
| `Events Dropped` | **0**（对照：同文件同工具的 `事件出界` 4 命中 ⇒ grep 在跑） | — |

按 §32.4 的字面，这四行落**第二行 ⑤/①**（有 commit、无「找不到行」、无 warn/panic）。**本节判：这么落就是误判**——
同一毫秒的 `事件出界 inbox:new` 就是「泵臂消费了这条事件并发出去了」的直接读数 ⇒ 见 36.4。

### 36.3 下游三面 + 一枚独立显示状态面（本档第一次凑齐一发四对）

同一发，一律 `/usr/bin/log` + `--info --debug`：

| 面 | 谓词 / 窗 | 读数（**统一日志钟**） |
| --- | --- | --- |
| app 侧 UN 客户端 | `process == "oschat" AND subsystem == "com.apple.UserNotifications"`，1 h | **5 行** = 启动三行（`Creating a user notification center` / `Requesting authorization with options 6` / `Requested authorization [ didGrant: 1 hasError: 0 … ]`）+ 这一发**一对**：`Adding notification request <ident> to destinations: Default` @17:36:10.**175581**、`Added notification request: [ hasError: 0 … ]` @.**177115** |
| usernoted 投递 | `subsystem == "com.apple.unc" AND eventMessage CONTAINS "com.oschat.app"`，40 m | **211 行**：`Delivering` **1** @17:36:10.**284507** + `Presenting … as banner (["badge","sound","alert"])` **1** @.**284565** + `muted by display state (displaySleeping)` **25** |
| NC 那 25 行的分组 | 同上 | `17:33:53`×**12** + `17:35:43`×**12** + `17:36:10`×**1**（那一枚 = 这一发；两枚 12 是**两次显示状态转变各扫一遍存储记录**，与 §30.1 那族同形） |
| 独立显示状态 | `/usr/bin/pmset -g log` 现读 `Display is turned on/off` | **17:33:53 灭 / 17:35:00 亮 / 17:35:43 灭**，此后到 17:56 **没有转变行** ⇒ 发送那一刻**屏是灭的**（对照：全窗 `Display is turned` **180** 行） |

⇒ §29.3 那枚**两行组合判据**（有 `Presenting`、且同 ident 其后 ≤1 s 内没有 `muted by display state`）第一次在**新造的、时刻已知的一发**上跑通：
`Presenting` @.284565 之后 **+2.236 ms** 同 ident 打 `muted` ⇒ **判「没挂到人眼前」，判对了**，且与 pmset 那枚**互不通气**的面同向。
⚠️ 新事实：**`Delivering` 与 `Presenting` 在屏睡窗里照样打**。所以那两行读的是「NC 决定呈现」，**不能读成「屏亮 / 人看见了」**——
分这两件事要靠 `muted` 行或 pmset 独立面，不能靠那两行本身（这一条把 §28 那句「`Presenting` 就是横幅挂出去了」的残留过头部分彻底钉死）。

### 36.4 §32.4 那张表缺**第五种形状**（登记，不放宽判据）

表那四条假设这一发**在某处断了**；实跑读到的形状是**没断**：
`insert_json` 落库 → `share inbox commit` → `事件出界 inbox:new` → UN 客户端 add（`hasError: 0`）→ `Delivering` → `Presenting`。
⇒ 那张表的两处**结构缺陷**：
① 它没把 `事件出界` 列成判据词（发射点 [supervisor.rs:282](../../crates/app/src/supervisor.rs) 的 `emit_event`，这一发的调用点在 :367），而**它是唯一能把 ⑤/① 与「全链路跑通」分开的串**；
② 四条号称**互斥**，这一发**同时命中两行** ⇒ 「这四条互斥」在表里不成立（§33 复核削过一刀「三条具名串 + 一枚回栈」，这一档再削一刀）。
**该补的第五行** = `commit` + `事件出界` + 无 warn ⇒ 「缺口只剩投递末端（显示状态 / 前景 / consent）」。
**本节不改表**（原句留着，就地补在【§33 复核】段末）；下一档跑 ④ 那两格时按第五行读。

### 36.5 store 面与三枚钟（那 10 s 与那 44 ms 各有各的成因）

* 库（路径按活句柄 `lsof -p 38445` 找回；只读点键，`meta_json` 与正文**一个字没看**）：`inbox` **24 行** / `deleted=0` **24** / `kind='file'` **9**；
  与 §33.5、§34.5、§35.5 三档同读的 **23** 相比**恰好 +1** ⇒ 增量就是这一发（这一枚计数同时是「库面在写」的对照）。
* 这一发 `received_at` = **17:36:00.204**（本地），stderr 的 `share inbox commit` 在 **17:36:10.208**（应用钟）⇒ 差 **10.004 s**。
  成因不是异常：[wire.rs:8](../../crates/osshare/src/wire.rs) `WRITE_TIMEOUT = Duration::from_secs(10)`，落库之后要**把 ACK 写回发送方**，那一次写超时（36.6①）。
  ⇒ **这一发没有「应用钟跳了」这一说**；blob 的 mtime 只比 `received_at` 早 59 ms，且 rename 本来就在 insert 之前 ⇒ 应用钟 = 墙钟。
* 统一日志钟慢多少：本档此前只有一枚单发探针（33.6 ms），本节换成**五发夹逼**（spawn 窗各 ~2.5 ms）：
  `stamp − wall@emit` 落在 **−42.6 … −46.8 ms** ⇒ **统一日志钟比墙钟慢 43–47 ms**。
  ⚠️ 从前那枚 33.6 ms **不作废、但降级**：单发探针的读数取决于墙钟取在 spawn **前**还是**后**，只有夹逼区间有资格当判据。
* 用它校正本节最关键的那枚顺序：UN add 的 `.175581`（日志钟）按夹逼区间换回应用钟 = **17:36:10.218 ~ .222**，
  在 `事件出界` 的 `.208725` **之后 +9.5 ~ +13.7 ms**（取多少全看那 43–47 ms 落在哪，所以本节只给区间不给点值）
  ⇒ 与 [supervisor.rs:367→368](../../crates/app/src/supervisor.rs) 的 emit→notify 顺序一致，**没有倒序**。
  **不校正就看着像 add 比 emit 早 33.1 ms（倒序）**——这是本节差点写错、并且据此「抓到一条 bug」的地方。

### 36.6 两条新形状（原账上都没有）

① **一发失败 = 两行**：`DEBUG share error write-timeout: frame write timed out` @.208207 与
`WARN share ack tail <id>: write-timeout: frame write timed out` @.208317 是**同一件事**——
[error.rs:24](../../crates/osshare/src/error.rs) 在**构造时**就打 debug，调用点 [server.rs:689](../../crates/osshare/src/server.rs) 再 warn 一遍。
⇒ 从前按「失败行数」估失败次数会**翻倍**。更要紧的是：这两行**恰好证出 [server.rs:679-682](../../crates/osshare/src/server.rs) 那条注释写的不变量**——
ACK 尾巴超时**没有**吞掉 RECV 契约行（同一毫秒 `.208338` 的 `share inbox commit`、`.208725` 的 `事件出界` 就是它没被吞的读数）。
**那条注释第一次拿到真载体证据**（此前只有代码读法）。
② **`roster poll failed(1)` ×29，`(2)` 一次没有**：固定串现读 `(1)` = **29**、`(2)` = **0**、不带括号的 `roster poll failed` = **29**（三者自洽即对照）。
28 个间隔普查：**65.0 s ×21 + 66.0 s ×5 + 126.0 s ×2**（21+5+2 = 28 ✓），首枚 09:16:01.403（stderr 第一行是 09:15:00.855，即启动后 **60.5 s**）、末枚 09:48:28.754。
⇒ 与 [roster.rs](../../crates/osnet/src/roster.rs) 的口径逐字节对上：`POLL_INTERVAL` 60 s、`RETRY_INTERVAL` 5 s、`failed_rounds` 只在 Ok 臂清零
⇒ **每一发失败都在 5 s 那一跳重试成功**，计数器因此永远是 `1`，一个周期 65 s；126 s = 65 + 61，中间夹了一次安静轮。
⚠️ 但它**不是好消息的形状**：整 33 分钟里 intro 那一腿**每次都失败**（`error sending request for url (https://<intro host>/intro/v1/circles/<圈子名>/roster?since=8)`），
而同一时刻**对端 overlay 链路是通的**（`链路建立` 1 命中、这一发收件真的到了）。两个面不一致，本节**不解释**，登记给下一档（36.9）。

### 36.7 三条工具层坑（头两条本档早写着，这一档又踩）

1. **裸 `log` 是 zsh builtin**：§31.6 那条就地补就是我这一档的自认。写过的规矩在新会话里照样失效 ⇒ 规矩要**手上有绝对路径**，不是脑中有条目。
2. **`grep -cE 'roster poll failed(1)'` 回 `grep: parentheses not balanced`**（BSD grep 的 `-E` 里裸括号要转义）。
   我第一版的两个 roster 数就是这么来的——**那不是 0 命中，是谓词根本没跑**，而 stdout 照样安静。
   ⇒ 固定规矩：**读带括号的具名串一律用固定串 `grep -c`**；`rc` 与 stderr 都要读，不能只看 stdout 的数字。
3. **按 target 名 grep 判 filter 里的 `off` 是空判**：subscriber 打的行是 `<ts> <LEVEL> <message>`，**不带 target**
   （现量：这 39 行里 `app::` / `osnet::` / `osshare::` 各 **0** 命中）。所以 `grep -c easytier` 回 0 **不证** `easytier=off` 生效——那枚 0 是**结构性的**。
   本节另试了 6 枚猜出来的上游消息串（`peer_conf` / `splice` / `tun` / `route` 等）各 0 命中，**但猜的词表不构成判据**。
   ⇒ §35.1 那三条 `off` 的**效果**这一格**不结**，本节不拿它当已证；要结得给 subscriber 加 target 或换一枚能读 target 的出口。

### 36.8 范围限制：这一发**不结** §31.4 那四发

四发在 **pid 2522** 上（14:02:49 / 14:13:24 / 14:19:27 / 14:23:31），本发在 **pid 38445** 上——**重启过的另一枚实例**。
⇒ (e) 证明的是「**这个产物、这条臂、这一晚**能一路走到 `Presenting`」，**不是**「2522 那四发当时也走通了」；
那四发在 app 侧 add 面 0 行、NC 库 0 增长，仍是 §31.4/§32 的形状，本档**不据此改判**。
能钉住的一条新增是：**缺口不是产物级的结构性缺臂**（同一个 bundle 跑通了），而是**实例 / 时刻局部**的。
而「重启」这一动作在本实验里**既是解法又是混淆项**——(e) 分不开「修好了」与「本来就没坏、2522 那四发另有原因」。
2522 上 13:18:36 成功、14:02–14:23 四发全灭，**同一枚载体**，那 44 分钟里发生过什么**仍未解**；本节不猜。【§36.10 实测：回头读旧 add 面的办法**已成立**，且 daemon 面（`usernoted`）在 13:18:36.535508 → 17:15:00.728909 对本 bundle **0 行** ⇒ 四发确实没到过通知守护进程；「发生过什么」仍未解，但缺口的说法从「app 面读不到」换成了「daemon 面没有」。】

### 36.9 卫生、不进档与下一档

* 不进档：设备序列号 / intro 主机名 / 圈子名 / 每安装唯一设备号 / 通知 ident 与 req uuid / blob 文件名 / `meta_json` 与正文；
  `oschat.toml` 一次没读。`RUST_LOG` 那枚串不是凭证，照写。
* `/tmp` 工件 `m4i-e.out` / `m4i-e.err` 是一次性捕获落点，**随本档作废、不进档**（stderr 里含 intro URL 与 roster version，正是不能进 git 的那类）。
* **载体此刻仍带着显式 `RUST_LOG` 在跑**（pid 38445，本档唯一一次实验需要它这样）。恢复默认 filter 要**再重启一次用户的载体**
  ⇒ 本工作树外的动作，**等用户点头**，本节不擅自做。
* 门：本节**没改代码** ⇒ 不复量门；§35.6 那串读数仍是终树读数，对本节继续生效。
* 下一档剩**四件**：**④ 那两格**（解锁亮屏 + 前景两读，按 36.4 的第五行读）、**2522 那 44 分钟**（先要有能回头读旧 add 面的办法）【§36.10：办法**已有**，这一件缩成「只剩解释」】、
  **U105** 半截（等用户注销登录）、**U137**（等上游新 tag；复量仍旧 `v2.7.0`）。
  另加一条本节新登记的：**36.6② 那两个面的不一致**（intro 全败 / overlay 通）值得单独一发，但动它属换网络 ⇒ **先问**。

### 36.10 回读旧 add 面：办法成了，并捞到一具比 client 面干净得多的面（`usernoted`）

读法：18:08 实跑，全部 `/usr/bin/log`、一律 `--info --debug`；每一枚 0 行都配同谓词对照。

| 面 | 谓词 / 窗 | 读数 | 对照 |
| --- | --- | --- | --- |
| app 侧 UN 客户端 | `process == "oschat" AND subsystem == "com.apple.UserNotifications"`，`--last 8h` | **19 真行**（20 行含表头），最旧一枚 **11:29:59.812607**、读到时已 **6 h 38 min** ⇒ **旧 add 面能回头读，留存不是障碍** | 分钟簇 11:29×3 / 12:11×3 / 12:12×3 / 12:45×3 / 13:18×2 / 17:15×3 / 17:36×2，加总 = **19** ✓；其中 add 形状只有 **4 行**（13:18:36 两行 pid **2522**、17:36:10 两行 pid **38445**） |
| 同一面、定窗 13:59–14:31（四发所在 32 min） | 同谓词同 flags | **0 真行**：stdout 只剩表头，stderr **0 字节**，rc=0 | **同谓词邻窗 13:16–13:20 回 2 行** ⇒ 谓词是活的 ⇒ §31.2(a) 那四个 0 行**不是窗口/留存假象** |

⇒ §36.8 那句「先要有能回头读旧 add 面的办法」在这里**结掉**。

**新面：`usernoted`（pid 454）对本 bundle 的 8 h 全量只有 24 行**，且这 24 行分得很开：
* `Connection com.oschat.app with path: …target/release/bundle/macos/…` **2 行** = **12:45:40.082550**、**17:15:00.728909**，与 §31.2(a) 已载的两组 `didGrant: 1 hasError: 0` **同毫秒对**；那三组 `hasError: 1` 的载体（4868 / 57210 / 58016）**一枚 Connection 行都没有**。
* 投递形状 **4 组**：10:19:31、10:24:41、13:18:36、17:36:10。
* **`usernoted` 面上 13:18:36.535508 → 17:15:00.728909 这一整段（3 h 56 min）对本 bundle 0 行**，而四发（14:02:49 / 14:13:24 / 14:19:27 / 14:23:31）**全落在这段里**
  ⇒ 那一晚四发**没有一发到达通知守护进程**。这条结论**不靠 client 面、不靠留存**，是本节对 §31.4 那一格能加的最硬的一笔。⚠️ 段内 0 行只说 **`usernoted`** 这一具面；NC（pid 534）在那段里照样有批量重刷的行（见坑②），别读成「整晚 daemon 侧安静」。

**三条新坑（各带读数）**
1. **`Adding notification request` 不是我们的专属串**：8 h 全进程普查 = WeChat **14** / EchoMusic **4** / oschat **2** / **`log` 2**——那 2 行 `log` 是**我自己那条命令的 argv 回声**（本档记过的坑，这一档又撞上一枚，靠进程名列认出）。
   ⇒ 判据必须用 `process ==` / `subsystem ==` 收窄；裸固定串的全局计数一律不作读数。
2. **`NotificationCenter`（pid 534）会周期性重刷整份存量**：8 h 里 bundle-scoped 谓词回 **1440 真行** = NotificationCenter **1416** + usernoted **24**，落在 **26 个分钟簇**（簇内加总 = 1440 ✓），NC 那 1416 行的词面与投递**完全同源**（`Adding notification to storage` / `Re-add … with visibility` / `added to history` / `muted by display state` / `Will not show … on locked-login`），而 distinct req uuid 只有 **13 枚**。
   四发窗内那 **132 行**全挤在三秒（14:16:28 = 36、14:16:29 = 24、14:19:02 = 72），是这种**批量重刷**、**0 枚新投递**（该窗 `Delivering` = **0**，而 8 h 里 `Delivering` 恰为 **4**）。
   ⇒ 按 NC 面的行数估投递会**大幅高估**；能分辨投递的是 app 侧 `Adding notification request` 与 usernoted 侧 `Adding new request`，**不是** NC 侧那枚 `Adding`。
3. **`log show` 的输出行数 ≠ 日志行数**：四发窗的 any-oschat 谓词我先读出 **616**，复量是 **497 真行 + 120 条缩进续行**（`libinfo check path: <private>` 一类）。⇒ 计数一律 `grep -cE '^<date> '`；**本节这一处当场更正，616 不作数**。

**一枚本节不解释的分歧（登记，不据此改判）**【下一行已把它解释掉：这是 **NS 后端**载体的投递，不是分歧 ⇒ 「登记不解释」这个标题作废，只当过程记录留着】：10:19:31 / 10:24:41 那两组 daemon 侧 `Record`+`Delivering` **没有配对的 addRequest**——client 面 0 行，且 8 h 内**任何进程**在那两秒都没有 `Adding notification request`；那两发载体 pid **37315**（8 h 内没有 `Creating a user notification center`，即启动早于窗起点 10:08:35），10:19:30.544 另有一簇 `runningboardd` 生命周期行提到本 bundle。
⇒ 本节只说得出「daemon 投了、client 面没留痕」这一件事；它**恰好有两枚反例**，所以「client 面 0 行 ⇒ `notify_new_message` 没被调用」这条推理**降级为不成立**，四发那一格改用上面 daemon 面那枚空窗。【**本节撤回这半截，并落成一枚按后端分面的新判据**：那两枚不是反例，是**另一具后端的载体**。daemon 行只写 bundle `com.oschat.app`、**不写 app 侧 pid**，所以「载体 37315」这半句的依据是台账自己的载体记录（§22.0 `:2547-2549` + §25 表 `:2906` `etime 17:03:57` ⇒ 起于 10-21 17:18、**早于** `5186644` 那次换 UN 后端；10-22 10:24:31 那发 AX 读数（`:2945`）还指着 37315）与 §31.1 表里那两行 kind `file`、面 `la…`（`:3884-3885`）。**行面自己就把后端写出来了**（本轮在同一份 8 h 副本上复量）：12 行带 `staticCategory:"<LEGACY options=(legacyBehavior, hiddenPreviewShowsTitle)>"`，**全落在 10:19:31（4 行）与 10:24:41（8 行）这两秒**、8 h 内别处 0 行；UN 那两发（13:18:36、17:36:10）**整块没有这一字段**，且各自前面都有 `Adding new request` + `Added request`（17:36:10 序列 `Adding new request`→`Added`→`Record`→`Delivering`→`Presenting` 齐）。⇒ 判据口径改写成：**「client 面 0 行 ⇒ 没调用」只在载体是 UN 后端时成立**；NS 载体的 client 面**结构性恒 0 行**（那套 API 从不建 UN client，投递点 `nsusernotifications.rs:142 Drop` → `:152 send_mac_notification(...).ok()`），0 行在那里不带信息。四发载体 **2522 是 UN 后端**（12:45:40 有 `Creating a user notification center`，daemon 侧同毫秒配 `Connection com.oschat.app`）⇒ 原判据**不降级、继续有效**，daemon 面那枚空窗是**第二枚独立判据**，不是替代。同一条更正里落成**第三枚判据**：**`staticCategory:"<LEGACY` 有 = NS 投的，无且有 `Adding new request` = UN 投的**——不必再靠载体记录倒推。现树复量：`crates/app/Cargo.toml:65` 仍带 `features = ["preview-macos-un"]`、`Cargo.lock:4593` 仍列 `mac-usernotifications` ⇒ UN 时代自 `5186644` 起没回退过。】

**此刻状态（④ 那两格的前置）**：`/tmp/m4lock` = **locked=1 onConsole=1**；`pmset -g log` 最新一枚 = **Display is turned off @ 17:35:43**（读时 18:08，已灭 33 min）⇒ **④ 那两格此刻仍跑不了**。
载体 pid **38445 还活着**（`etime 1:05:43`、路径 `target/release/…`、**仍带显式 `RUST_LOG`**）⇒ 36.9 那条「恢复默认 filter 要再重启一次用户的载体、等用户点头」继续生效。

**卫生**：本节抄进档的每一行都先把 uuid 段掩掉，只留词面与计数；`Connection … with path:` 那两行原文带家目录全路径，本节只写到 `target/release/bundle/macos/…` 一截。`meta_json`、正文、intro 主机名、圈子名一次没读。
**门**：本节**没改代码** ⇒ 不复量门；§35.6 那串终树读数继续生效。
**下一档**：36.9 那四件里，「2522 那 44 分钟」现在**只剩解释**（读法与对照都齐了）；新加一件本节捞到的：**37315 那两发走的是哪条提交路**（它直接决定 client 面能不能当否定判据用）。【**这一件本节内已结**：走的是 NS 后端那条（`staticCategory:"<LEGACY…>"` 12 行全在这两秒 + 载体记录 + §31.1 的 `la…` 面），client 面能不能当否定判据因此有了带后端的口径；⇒ 下一档只剩「2522 那 44 分钟一发为什么不出去」这一件，它要的是**载体侧**取证（`/tmp/m4i_u103_desktop.log` 那类 warn 面）而不是新增读法。】【**§37 更正这一句的前提——它对本机是假的**：2522 的 stderr 是 `/dev/null`（§32.1，本档 line 3929），而那枚拦路的成因行是上游 `log::error!("main thread is not pumping")`，**只有 stderr 一具出口** ⇒ 「载体侧取证」在这一格**结构性取不到**，新增读法也取不到。本节因此不欠这一件，改以**机制 + 同形外推**结掉：同一份产物字节（mtime 12:43、32,149,952 B，两发载体之间没重编）、同一条 `block_on_current` 调用链（§37.5）、那四发三面形状与本节 12 枚拒发同形、非前景 4/4 全拒；两处限度（① 永久拿不到载体侧 ERROR 行；② 13:18:36 那枚成发没有同刻前景读数）写死在 §37.8，不藏。】

## 37. M4i 的 ④ 那两格**判出来了**：拦路第五次换形，这次换进了代码——`block_on_current` 那枚「主线程此刻在不在泵」的瞬时判据，把 16 发里的 12 发挡在 `addRequest` **之前** · 2026-10-22 18:35–19:25

### 37.0 这一档动了什么

只动台账：新增本节 + **三处就地补**（§22.4 的 ③、④ 两格行尾、§36.10 段末那条「下一档」）。
原句一字未动、全部**行内**追加 ⇒ 写完三处就地补、还没追加本节时 `wc -l` 仍是 **4572**（与 §36.0 终读数同值）⇒ **本节之前所有行号没有漂**；本节只往档尾追加。源码、门、产物本节**一个字没改**。
（终读 `wc -l` = **4717**；这个数按 §36.0 立的规矩**行内**填，本节之后若再追加还要再改。**【§38 追加后终读 = 4839】**§38 只在档尾追加一节、六处就地补全在行内 ⇒ 本节之内所有行号仍未漂，漂的只有「本节之后」那一截。）【§39 追加后 = 4935、§40 追加后 = **5025** 行——本格同样连欠两档，一并补，行内不加行。】

### 37.1 载体与基面（全部现读）

| 项 | 读数 |
| --- | --- |
| 载体 | pid **38445**、`lstart` 17:15:00、现读 `etime 2:08:22`、RSS 113616 KB、路径 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat` |
| stderr 出口 | `/tmp/m4i-e.err`；现读 `ps eww -p 38445` 的 env 里 `RUST_LOG=warn,osnet=debug,osshare=debug,app=debug,easytier=off,easytier_core=off,easytier_proto=off` ⇒ **default 级别仍是 `warn`**，只有那三个 target 被抬到 debug |
| 产物 | 同一个可执行文件 mtime **10-22 12:43**、**32,149,952 B** ⇒ 17:15 这发起到现在没重编过 |
| 屏 | `pmset -g log` 现读 `Display is turned on` **19:02:11** → `off` **19:09:57** → `on` **19:09:57** → `off` **19:10:18** ⇒ 九发 A/B（19:04:10–19:07:25）**整段在亮屏窗里** |
| 锁 | `/tmp/m4lock` 在 19:05:44 现读 **`locked=0 onConsole=1`**（A/B 段中点）；19:23 再读回 `locked=1` ⇒ 读数时刻的锁态与 A/B 无关，别拿它反推 A/B |

### 37.2 九发 A/B：把「前景」从拦路名单里划掉，换成一枚竞态

每发的 commit 时刻取自载体 stderr（本地 = UTC+8）；「前景读法」这一列写的是**实际发过的命令**，不是理想化描述。

| 发 | commit（本地） | 前景怎么读的 | 前景读数 | ERROR `main thread is not pumping` | app 侧 add 面 | `usernoted` 面 | 判 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| bg1 | 19:04:10.186 | **单枚**读、比那一发**早 6 s**（19:04:04 `lsappinfo info -only name "$(lsappinfo front)"`） | `"Qoder CN"` | **有**，+0.211 ms | 0 行 | 窗外 | 拒 |
| fg1 | 19:04:47.866 | **成对**（19:04:40 与 19:04:47 各一次，中间只有 `open -b com.oschat.app`） | 两读都 `"oschat"` | 无 | **2 行**（`EC41-DD58`） | W1 **11 行** | 出 |
| fg2 | 19:06:02.468 | **成对**（19:06:01 前后各一次） | 两读都 `"oschat"` | **有**，+0.231 ms | 0 行 | 0 行（19:05:50–19:07:00 查于 19:06:05，只剩表头） | **拒（前景！）** |
| fg11 | 19:06:45.525 | **批首尾**（19:06:01 `"oschat"` → 批后 19:06:58 读回 `"oschat"`，批内只有 CDP 点击、没有换前景的动作） | 批首尾同值 | 无 | **2 行**（`226C-55E4`） | W2 | 出 |
| fg12 | 19:06:52.335 | 同上 | 同上 | 无 | **2 行**（`4963-59DA`） | W2 | 出 |
| fg13 | 19:06:59.350 | 同上 | 同上 | **有**，+0.249 ms | 0 行 | 0 行 | **拒（前景！）** |
| bg11 | 19:07:11.382 | **批首尾**（`open -a Finder` 后读、批完再读，19:07:30） | 两读都 `LSDisplayName=""` + `pid=547`（=Finder） | **有**，+0.207 ms | 0 行 | 窗外 | 拒 |
| bg12 | 19:07:18.195 | 同上 | 同上 | **有**，+0.238 ms | 0 行 | 窗外 | 拒 |
| bg13 | 19:07:25.054 | 同上 | 同上 | **有**，+0.300 ms | 0 行 | 窗外 | 拒 |

**形状（这是本节最要紧的一枚数）**：非前景 **4 发 4 拒**（bg1、bg11-13）；前景 **5 发 3 出 2 拒**（fg1、fg11、fg12 出；fg2、fg13 拒）。
⇒ 「前景 / 后台」不是那道门：**后台不发**（0/4），**前景也不保证发**（3/5）。这一枚既不是 §26–§29 说的屏锁，也不是 §31 说的「等解锁」，是一枚**跟前景只相关、不由前景决定**的竞态。
限度（不许读过一半）：`fg11-13` 与 `bg11-13` 各只有**批首尾**两枚读数，批内三发共用它们 ⇒ 单发的前景读数在这六发上没有；bg1 的前景读数比那一发早 6 s。本节据此**只**说「形状」，不说「每发前景都验过」。
一枚顺手捞的副作用：`open -b com.oschat.app`（换前景用的那条）在 11:06:00.144Z 打出 `单实例：第二实例已交出控制权，唤回主窗`——它**会拉起第二实例**，fg2 那一发就在这行之后 2.3 s。别把「换前景」读成零动作。

### 37.3 三面读数，全部带同谓词对照

| 面 | 谓词 / 窗 | 读数 |
| --- | --- | --- |
| app 侧 UN 客户端 | `process == "oschat" AND subsystem == "com.apple.UserNotifications"`，`--info --debug`，17:14–19:25 | **11 真行** = 授权 3 行（17:15:00 的 `Creating…`/`Requesting authorization with options 6`/`Requested authorization [ didGrant: 1 hasError: 0 ]`）+ **4 枚 `Adding…/Added…` 成对**（17:36:10.175/.177、19:04:47.867/.868、19:06:45.526/.528、19:06:52.336/.338，全 `hasError: 0`）；`Adding notification request` **4 行** |
| 同一面邻窗对照 | 同谓词，15:00–17:00 | **0 真行**，stderr 只剩一行 `No matches found`，rc=0 ⇒ 这是**空窗的正常形态**，不是命令失败（新坑，见 37.10④） |
| `usernoted`（pid 454）W1 | `process == "usernoted" AND eventMessage CONTAINS "com.oschat.app"`，19:04:30–19:06:30 | **11 真行**（= 一发投递的完整形状，见下行）⇒ 谓词活 |
| 同一面 W2 | 同谓词，19:06:30–19:07:40 | **22 真行** = **两发** × 11 行（`226C-55E4` 与 `4963-59DA`）；拒发（fg2、fg13、bg11-13）在这一具面上**各 0 行** |
| 同一面的词面计数口径 | W2 这份 22 行副本 | `Adding new request` 2、`Added request` 2、`Delivering` 2、`Presenting` 4、含 `Record` 子串的行 **14**、`Record` **出现次数 16** ⇒ 两个数都别单独用（37.10③） |
| `NotificationCenter` | 本节**没用**（§36.10 新坑②：它周期重刷整份存量，按行数估投递会大幅高估） | — |

**一发投递在 `usernoted` 上的固定 11 行形状**（W1 那 11 行 = 一发、W2 那 22 行 = 两发，切片加总 11+11=22 ✓）：
`Adding new request, remove notifications similar to:` → `removeDeliveredNotification(similarTo:…)` → `Found no match to delete for` → `Added request <NotificationRecord…>` → `Record <NotificationRecord…>` → `<NotificationRecord app:…>`（裸行）→ `Delivering <…>` → **`Asking UserNotifications client com.oschat.app:pid: 38445 about presenting notification`** → **`Presentation reply com.oschat.app ["sound", "banner"]`** → `Presenting deferred <…>` → `Presenting <…> as banner`。
⇒ 从此「一发到底走没走到系统」有了一枚**每发 11 行的计数面**：12 枚拒发在这一具面上是 **0 行**，不是「行少」，是一行没有。**【§38.6 收窄这一句：11 行只是「前景那一形」】**同一条谓词在 38 那一档九发上实测每发行数 = **7/7/7/7/7/10/11/11/8**（加总 **75** = 7×5+10+11+11+8 ✓），背景那一形只有 **7 行**；且这一具面里 `Added request`、`Asking`、`Presentation reply` 三枚行是 **Info 级**，不带 `--info` 时整批不在（147 行 → 138 行，少的正是这 9 枚）。⇒ 判据从此不写成「每发 11 行」，写成两条：**0 行 = 没走到系统**、**≥7 行 = 走到了**；计数用三锚 `Adding new request`、`Delivering`、`Presenting … as banner`（本轮各 **9**，与九发一一对上），别拿总行数当发数。**另：`Added request` 不是前景判据**（见 §38.6 那枚错位）。

### 37.4 载体存活期的一本账（现量、能加总）

| 串 | 计数 |
| --- | --- |
| `share inbox commit` | **16** |
| `事件出界 inbox:new` | **16** |
| ERROR `main thread is not pumping` | **12** |
| add 面 `Adding notification request` | **4** |
| `桌面通知未起来`（我们自己那条 warn） | **0** |

16 = 早先 6 发（18:35:24、18:39:11、18:39:37、18:40:02、18:40:40、18:47:57，这六发的**前景逐发没读**）+ 九发 A/B + §36 那发 17:36:10 ✓；**12 + 4 = 16** ✓（每一发要么留 add 对、要么留 ERROR，没有第三种）。
12 枚 ERROR **全部**能配到自己那一发的 commit，间距 **0.207–0.762 ms**（逐枚用时间戳减过，最小 bg11 的 0.207、最大 18:39:37 那枚的 0.762）⇒ 它不是「过一会儿另有一发失败」，是**同一发内**紧接着发生的拒绝。
`桌面通知未起来` 0 枚**证实**了 [platform.rs:126-130](../../crates/app/src/platform.rs) 那条注释：投递失败在插件里被 `let _ =`、在 notify-rust 里被 `.ok()` 各吞一层，到不了我们那一行。**但这一格从此多了一枚面**——上游 `mac-usernotifications` 自己有一条 `log::error!`（`lib.rs:222`），它经 `log`→tracing 桥进了 stderr，**12 枚全在**。⇒ 「`show()` 失败没有任何可观测面」这句要收窄：在**带显式 `RUST_LOG` 的载体**上，失败有一枚上游 ERROR 行；它读不到的载体（2522 那类 stderr=`/dev/null`）仍然读不到。

### 37.5 根因：一跳到 `block_on_current`，判据是一枚**跨线程瞬时读**

调用链（行号本轮逐枚复量，全是 `.cargo/registry` 里的定版源码）：

1. [platform.rs:137](../../crates/app/src/platform.rs) `tauri::async_runtime::spawn` → `:139` `.notification()…builder()…show()`。**【§38 换形——这一跳在 macOS 上已不是插件那条链】**(b) 落码后现读 [platform.rs:141-151](../../crates/app/src/platform.rs)：`spawn` 在 `:143`、`notify_rust::Notification::show_async()` 在 `:147`、失败走 `:148` 的 `tracing::warn!("桌面通知未起来：{e}")`。下面步骤 2–6（插件 builder → 插件 `desktop.rs:437` 那次 spawn → `notification.rs:537` → `:272 un.send_blocking()?` → `lib.rs:214-223`）**在 macOS 这一支整个不再经过**：`show_async` 走 `un.send().await`，不进 `block_on_current`，也就一次都不读 `is_waiting()`。`block_on_current` 仍在产物里（crate 仍被链入），但**没有调用者**——判「不经插件」用源码门 `crates/app/tests/notify_backend.rs`（打包脚本 `desktop_bundle.sh:61`），不是产物 grep（38.10④）。
2. 插件 `tauri-plugin-notification-2.7.0/src/desktop.rs:121` builder `show()` → `:163-167`（macOS 分支，`report = shared.has_listeners()`；我们这条没有 JS 监听 ⇒ `report == false`）→ **`:165` `notification.show()?`**。
3. 插件自带 imp `desktop.rs:435-438`：`pub fn show(self) { let notification = self.build()?; tauri::async_runtime::spawn(async move { let _ = notification.show(); }); Ok(()) }`
   ⇒ **投递被挪到一枚 tokio worker 线程上**，返回值被 `let _ =` 吞掉。这一步是整件事的枢纽。
4. `notify-rust-4.18.2/src/notification.rs:537-539` `pub fn show()` → `macos::show_notification(self)`（`preview-macos-un` 下 `src/macos/mod.rs:24-28` 把名字重导出到 UN 实现）→ `src/macos/unusernotifications.rs:264-265` → `:268-273`，其中 **`:272 un.send_blocking()?`**。
5. `mac-usernotifications-0.3.1/src/notification.rs:280-283` `send_blocking` → **`:283 crate::block_on_current(send_and_wait_for_delivery(self))?`**。
6. `mac-usernotifications-0.3.1/src/lib.rs:214-223` `block_on_current`：
   - `:215` `objc2::MainThreadMarker::new().is_some()` ⇒ 当前线程是主线程就 `block_on_main`（`lib.rs:190`，它自己泵 `runMode_beforeDate`，必成）；
   - `:218` 否则看 `main_run_loop_is_running()`——`lib.rs:232-233` 的实现是 **`CFRunLoop::main().is_some_and(|rl| rl.is_waiting())`**，**从别的线程读主线程那一刻是否在等待**；为真才 `block_on(future)`（`lib.rs:157` = `pub use futures_lite::future::block_on`，纯线程阻塞、不泵环）；
   - `:222` 否则 `log::error!("main thread is not pumping")` → `:223 Err(Error::MainThreadNotRunning)`。
7. 走 `:223` 这一支时，**future 一次都没被 poll**：`send_and_wait_for_delivery`（`src/send.rs:344-365`）的函数体没跑，`send_inner`（`:131-139`）里那次 `worker::dispatch` 也就没发生 ⇒ **`addRequestNotificationRequest` 从未被调用**。

⇒ 这解释了 37.3 那两枚读数为什么能同时成立：拒发的 add 面 **0 行**、daemon 面 **0 行**，而 `事件出界 inbox:new` 与 ERROR 在同一毫秒内都在——缺口钉在 `notify_new_message` **下游的插件 spawn 里**，不在泵臂、不在库写、不在屏锁、不在授权。
**它为什么是竞态而不是开关**：判据读的是主线程那一**刻**的 run-loop 状态。主线程只要那一刻正在执行回调（不在 waiting 态），`is_waiting()` 就回 false，这一发就永久不发——下一发可能又成。前景相关（5 发里 3 发成）而不由前景决定（2 发前景仍拒），与这枚口径**完全吻合**；「为什么前景更常成」本节**没有证到**，不编成因。
排除掉的两条：授权（`Requested authorization [ didGrant: 1 hasError: 0 ]` 在 17:15:00 就回过，§27 已结）与 §26 那条签名（产物 `Identifier=com.oschat.app`，daemon 面三行拒绝 0 命中，§27 现量）。

### 37.6 「前景不弹」那枚机制面，UN 时代由上游库**已经盖住了**

`mac-usernotifications-0.3.1/src/delegate.rs`：
* `:5` 文件头写明 delegate「installed on `UNUserNotificationCenter` **once at worker startup**」，`:144-154` `install()` 用 `OnceLock` + `center.setDelegate(…)`；
* `:75-87` 实现 `userNotificationCenter:willPresentNotification:withCompletionHandler:`，doc 原话「Without this method macOS silently discards the notification banner and sound. We return `Banner | Sound` so foreground notifications behave identically to background ones」，`:84-86` 确实 `completion_handler.call(Banner | Sound)`。
* 装 delegate 的那枚线程是 `worker.rs:16-30` 专用的 `mac-usernotifications` OS 线程（`:22 delegate::install()`）。

对照读数：37.3 那 11 行形状里的 **`Asking UserNotifications client … about presenting` + `Presentation reply com.oschat.app ["sound", "banner"]`** 就是这次 round-trip 的系统侧记录——三发出成的都带这两行（W1 各 1、W2 各 2），且返回的 `["sound", "banner"]` 与 `delegate.rs:84-86` 那两个 option **逐项同名**。
⇒ §22.4 表 ④ 那一行的**标题「机制面（`shouldPresent:` 缺失）」在 UN 时代不再成立**：前景展示由上游库实现并答成了 banner；这一格剩下的不是「代码缺 willPresent」，是 37.5 那枚 spawn 线程上的竞态。
（口径钉住：`["sound","banner"]` 是 **daemon 记下它问了客户端、客户端答了**，它仍不等于「人眼看到横幅」——§29.3 那条两行组合判据照旧是「挂没挂到人眼前」的最低要求，本节没有放松它。）
反证对照：`notify-rust-4.18.2/src/` 里 `willPresent|UserNotificationCenterDelegate|didReceiveResponse|setDelegate` **0 命中**，而同文件 `UNUserNotificationCenter` **3 命中** ⇒ 谓词活，delegate 不在 notify-rust 那一层，只在 `mac-usernotifications` 那一层。
上游那三条 `log::debug!`（`worker.rs:19 thread started`、`delegate.rs:83 willPresentNotification…`、`:147 installing NotificationDelegate`）在本载体 stderr **各 0 命中**，而同 crate 的 `log::error!` **12 命中** ⇒ 出口是通的、级别是闸：`RUST_LOG` 的 default 是 `warn`，`mac_usernotifications` 这个 target 没被抬到 debug。要读 willPresent 那一枚载体侧证据，得改 `RUST_LOG` 并重启载体（⇒ 归「等用户点头」）。**【§38.5 读到了，这一格结掉】**那一发重启把 `mac_usernotifications=debug` 一起带了进去（同一发重启就是 37.11 那格「等用户点头」里的 (i)(ii)(iii) 三件），载体 42402 的 stderr 现读：`thread started` **1**、`installing NotificationDelegate` **1**、`willPresentNotification request_id=` **3**，`auth.rs` 那三行（closure entered / calling requestAuthorizationWithOptions / returned）也各在。⇒ 上面那句「各 0 命中」对本载体**不再成立**；级别确实是闸（default `warn` 挡上游 `log::debug!`），但这一档已把它抬开了。`request_id=` 总命中 **12** = 9（`send.rs:145`，每发一行）+ 3（`delegate.rs:83`）——先前记成 9 是漏了 delegate 那一支，已在 38.4 复量。

### 37.7 ④ 那两格的判定

* **「后台仍出横幅」= FAIL。** 四枚非前景发（bg1、bg11、bg12、bg13）**全拒**，且拒在 `addRequest` 之前（add 面 0 行、daemon 面 0 行），而库写与泵臂两面都在（`share inbox commit` + `事件出界 inbox:new` 同毫秒）。这不是环境阻塞：屏亮（19:02:11→19:09:57）、`locked=0 onConsole=1`（19:05:44 现读）、授权 `didGrant: 1`、同一载体同一 filter 上另有 4 发留了 add 对（⇒ 谓词与出口都活）。**成因已钉到 `lib.rs:214-223` 那一跳**，不是「三个分不出的可能」那一类。**【§38.3 撤回这枚 FAIL】**按同一副 A/B 形状在**落码 (b) + 重编 + 换载体（42402）**之后复跑九发：非前景 **6/6** 走到 `Presenting … as banner`，同窗 `muted by display state` **0**、`main thread is not pumping` **0**、`桌面通知未起来` **0**，add 面 9/9 成对 ⇒ 37.11 那句「若仍见 `main thread is not pumping`，则链条里还有一跳没读到」的前件**没有发生**（0 枚）。⇒ 「后台仍出横幅」从 **FAIL** 改成「**机器侧 6/6 成立**」；按本档「环境阻塞 ≠ PASS ≠ FAIL」的口径，这里**FAIL 撤销、PASS 也不给**——不折算 PASS 的理由与原判词人眼侧那一半完全相同（文案被 oslog 私有化，见 §38.7），不是新缺口。
* **「前台也出横幅」= 不判 PASS，也不判 FAIL。** 五枚前景发里 3 枚走全链（commit → 无 ERROR → add 对 → daemon 11 行 → `Presentation reply ["sound","banner"]` → `Presenting … as banner`），2 枚同样在 `addRequest` 前被拒。缺的仍是「到人眼前」那一跳的人眼/文案面（本机取不到，§22.4 ①② 原样有效），而那 3 枚走全链的发**恰好也没被 `muted by display state` 跟**（W1、W2 各 0 命中，屏亮窗内）——按 §29.3 的两行组合判据，这三枚是「横幅挂出去了」的**机器侧**满配读数。⇒ 本节把它写成「机器侧三枚满配 + 人眼侧未证 + 两枚竞态拒」，**不折算成 PASS**。
* 拦路第五次换形：授权（§26）→ 屏锁（§27）→ 前景+屏锁（§28–§29）→ 应用侧三个可能之一（§31）→ **`show()` 落到的线程上那枚主线程泵判据（本节）**。前三次都在系统侧，这次在**我们调用它的方式**上。

### 37.8 「2522 那 44 分钟」结掉——用外推，边界写死

§36.10 那格说这一件「只剩解释」，本节给出解释并声明它靠什么成立：
* **同一份产物字节**：`Contents/MacOS/oschat` mtime **12:43**、32,149,952 B；2522 起于 12:45:40、38445 起于 17:15:00 ⇒ 两者跑的是**同一份可执行文件**，中间没重编（2522 已不在：`ps -p 2522` 空，现读）。
* **同一条调用链**：37.5 那一跳到 `block_on_current` 的部分全在插件与上游库里，与载体无关。
* **同形读数**：那四发（14:02:49、14:13:24、14:19:27、14:23:31）在 §36.10 已载的三面形状是「库写有、add 面 0 行、`usernoted` 面 0 行」——与本节 12 枚拒发**同形**。
* **形状对照**：非前景 4/4 全拒（37.2）。
⇒ **判定：那四发是同一枚 `MainThreadNotRunning` 拒掉的**，44 分钟空窗不需要新机制。
两处限度登记，不藏：① 2522 的 stderr 是 `/dev/null`（§32.1，本档 line 3929），所以**这一格永远拿不到载体侧 ERROR 行**——这条结论是**机制 + 同形外推**，不是直接读数；② 13:18:36 那一枚成发**没有同刻的前景读数**（§22.1 那轮没读），所以「2522 也有过前景成发」只能算 §31.1 已载的那一发，本节不扩。
§36.10 那句「它要的是**载体侧**取证」的前提在本机是**假的**（那类 warn 面根本不在 2522 上），已在原句句末就地更正。

### 37.9 修法候选：**(a) 本节自己否掉了**，留 (b)、加 (c)

* ~~(a) 把插件调用包进 `handle.run_on_main_thread(…)`~~ —— **不成立**：插件在 `desktop.rs:437` 里**自己**又 spawn 了一发，投递所在线程由那次 spawn 决定，外层怎么包都改不到 `block_on_current` 的 `:215` 那一支。本节写下这条是为了别再有人试它。
* **(b) 桌面绕开插件，直接 `notify_rust::Notification::show_async()`。** 取数：`notify-rust notification.rs:543-548`（`#[cfg(all(target_os="macos", feature="preview-macos-un"))] pub async fn show_async`）→ `unusernotifications.rs:276-281`，其中 **`:280 un.send().await?`** ⇒ **完全不进 `block_on_current`**，也就不读 `is_waiting()`。依赖已就位：`crates/app/Cargo.toml:65` 仍带 `features = ["preview-macos-un"]`、`Cargo.lock` 仍列 `mac-usernotifications`。代价与限度：绕开插件就放弃插件那套 `show_tracked` 点击回报——而我们现在走的是 `report == false` 那支（`desktop.rs:165`），本来就没拿点击；免去的合法性本轮复量过：`actionPerformed|ACTION_PERFORMED|onAction|isActionable` 在 `crates/app/src` **0 命中**、`crates/app/ui/src` **0 命中**，同判据在插件里 **12 行**（`desktop.rs` 9 + `models.rs` 2 + `mobile.rs` 1，`grep -rnE … $PWD/src | wc -l` 现读；对照活——**本档草稿曾写 8，复量改成 12**）。`.await` 仍在 tokio worker 上驱动，`scheduled_rx` 要等主线程泵到 completion handler 才回——本档 16 发里主线程一直在泵（它是 tao 的主环），所以这是比现在**更弱**的风险，且失败形态从「硬拒、永久不发」变成「等一会儿」；顺带我们**拿回了 `Result`**（不再被 `let _ =` 吞），37.4 那半截「返回值被吞」可以一起修。
* **(c) 桌面绕开插件、在主线程上调阻塞 `show()`**（`MainThreadMarker` 成立 ⇒ `block_on_main` 自泵，`lib.rs:215-217`）。它一定发，但要在主线程跑一枚嵌套 run loop——观测到的投递往返是 `add` 45.527 → `Delivering` 45.632 ≈ **105 ms**，那段时间主线程在那个循环里（`lib.rs:205-207` 每次最多睡 1 s）。本节**不推荐 (c)**：为了不发一帧的阻塞，不值得。
* 三个候选都改不到产物，除非**重编 `.app` + 重启用户的载体**（38445 现在还在跑）⇒ **归「等用户点头」那一格**，本节不动源码。
* 注释面（不进产物，§34 的口径）：[platform.rs:122-124](../../crates/app/src/platform.rs) 那句「别把这句读成『不 spawn 就会堵泵』——插件的 `show()` 本来就不阻塞：它的 doc 写明投递在后台任务上（plugin desktop.rs:115）」**引用没错、结论错**：`:115` 那句 doc 说的是 builder `show()` 立即返回，**不是**投递不阻塞——投递在 `:437` 那发 spawn 里以**阻塞**方式跑在 worker 线程上，而那正是本节 12 枚拒发的现场。「这里这层在桌面是第二层」也对，但它给的理由把失败现场读成了无害的一层。**第五处假话注释**，改掉只需改源码、不欠重编；本节**没动它**（本档定的是只动台账）。

### 37.10 新坑（五条，各带本轮撞上的读数）

1. **`log` 在这台机器的 zsh 里是一个函数**：本轮所有裸 `log show …` 都回 **空 + rc=0**，stderr 打 `(eval):log:1: too many arguments`，包括 `--last 1m` 这种必然非空的窗 ⇒ 一批「0 行」全是假读数，本节一度据此猜「日志轮转」——那是**错的**，改用 `/usr/bin/log` 后同一谓词当场回 11/22 行。本档 §31.6 早写着这条（同族第一枚是「别用裸 `log`」），这一档又撞一遍 ⇒ **读统一日志一律写全 `/usr/bin/log`**。
2. **`log show` 的输出行数 ≠ 日志行数**（§36.10 新坑③ 的同族）：计数只用 `grep -cE '^<date> '`；37.3 那几个数都是这么来的，表头不计。
3. **词面「命中行」与「出现次数」是两个数**：W2 那份 22 行里含 `Record` 的行是 **14**（每发 7 行），而 `grep -o 'Record' | wc -l` 是 **16** ——多出来的两枚是 `NotificationRecord` 这个类型名里的同名子串 ⇒ 「`Record` 计数」必须写明是行还是次数，跨节比较时尤其危险。
4. **空窗与命令失败要分开认**：`/usr/bin/log show` 在无命中的窗里 rc=0、stdout 只剩表头、stderr 是 `No matches found`；而 zsh `log` 函数失败时 rc 也是 0、stderr 是 `(eval):log:1: too many arguments`。⇒ 每条「0 行」都要配一次**同谓词的邻窗/同窗非空对照**（37.3 那两行对照就是干这个的）。
5. **非 oschat 前景的 `lsappinfo info -only name` 会回空串**：`bg11-13` 那批两读都是 `LSDisplayName=""`，光看名字判不出是谁 ⇒ 判据写成**「等于 `"oschat"`」vs「不等于」**，不等于时补一次 `lsappinfo info -only name -only pid` 认人（本轮认到 `pid=547` = `/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder`，现读 `ps -p 547`）。

### 37.11 此刻状态 / 卫生 / 门 / 下一档

**此刻（19:23–19:25 现读）**：`/tmp/m4lock` = **locked=1 onConsole=1**；`pmset -g log` 最新一枚 = `Display is turned off` **19:10:18**；载体 **38445 还活着**（`etime 2:08:22`，**仍带显式 `RUST_LOG`**）⇒ ④ 那两格此刻**不能再跑**（要解锁亮屏要现造一发），36.9 那条「恢复默认 filter 要再重启一次用户的载体、等用户点头」继续生效。
**卫生**：本节抄进档的每一行都先把 uuid 段掩掉，只留词面、时刻与计数；`ident` 只保留末两段（`EC41-DD58` 一类，它不是凭证、但也不如全份稳）；`meta_json`、正文、圈子名一次没读；手机侧只用 CDP 点键，没有 `m4i_click`；adb 序列号没进档。
**门**：本节**没改代码** ⇒ 不复量门；§35.6 那串终树读数继续生效。
**下一档**：
* **等用户点头那一格里现在有三件**：(i) 按 37.9(b) 落码 + 本档一次合法重编 `.app` + 重启载体 38445；(ii) 同一发重启里把 `mac_usernotifications=debug` 加进 `RUST_LOG`，好读 willPresent 那枚面（37.6 末）；(iii) 恢复默认 filter（本来欠着）。
* 落码时同车带走：[platform.rs:122-130](../../crates/app/src/platform.rs) 那半截假话注释（37.9 末条）+ 把 `Result` 打进 warn 的那半截（37.4）。
* 修完要跑的格：**④ 两格按 37.2 那副 A/B 形状复跑**（预期变成「后台也全发」——若仍见 `main thread is not pumping`，则 37.5 的链条里还有一跳没读到）；跑之前需要解锁亮屏 + 载体重启，都归用户。
* §36.9 剩下的没变：U105 半截（等用户注销登录）、U137（等上游新 tag）、36.6② 两个面的不一致（动它=换网络，先问）。

## 38. ④ 那两格复跑完了：**代码面那条拦路消失了**——九发 9/9 走到 `Presenting … as banner`、非前景 6/6 全发；两面对上同一枚 UUID；另捞到一具「每发 8 行」的新面，和「文案不在日志里」这句话的真正成因 · 2026-10-23 08:21–09:45

### 38.0 这一档动了什么

代码半边在**上一节之后、本节之前**已经落地并进了产物：
* 落码 (b) = `b3dea35`（+243/−63：`crates/app/src/platform.rs`、`crates/app/tests/notify_backend.rs`（新门）、`crates/app/tests/log_filter_hygiene.rs`、`crates/app/ui/test/desktop-residency-checks.test.js`、`scripts/m4/desktop_residency_checks.mjs`）。
* 本档唯一一次合法重编 = `scripts/m4/desktop_bundle.sh` 产 `target/release/bundle/macos/oschat.app`（现读 **32,150,080 B、mtime 10-23 08:21、`Identifier=com.oschat.app`**）。
* 换载体 = 停旧载体 38445、起 **42402**（跑新产物，stderr 落 `/tmp/m4j-e.err`，filter 里把 `mac_usernotifications` 抬到 debug）。这一发重启一次带走 37.11「等用户点头」那格里 (i)(ii)(iii) 三件。
* ④ 两格按 §37.2 那副 A/B 形状复跑九发（08:26:04.670–08:29:43.794）。
台账半边 = 新增本节 + **六处就地补**（§22.4 的 ③、④ 两格行尾；§37.3 的「每发 11 行」；§37.5 链条第 1 跳；§37.6 末句；§37.7 第一枚判词）。六处全是**行内**追加 ⇒ 追加本节之前 `wc -l` 仍是 **4717**（= §37.0 的终读数），**本节之前所有行号没有漂**。

### 38.1 载体与基面（全部现读）

| 项 | 读数 |
| --- | --- |
| 载体 | pid **42402**，`lsof` 现读 txt = `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat` |
| 产物 | mtime **10-23 08:21**、**32,150,080 B**、`codesign -d` 现读 `Identifier=com.oschat.app` ⇒ 与 §37 那台（12:43、32,149,952 B）**不是同一份字节**，本轮改动确实在跑着的那份里 |
| stderr 出口 | `/tmp/m4j-e.err`：**76 行**、跨度 00:23:35.188802Z→00:44:55.664387Z（本地 08:23:35→08:44:55）、**76 行全 `Z DEBUG`** |
| filter 口径 | **没有 launcher 脚本活下来** ⇒ 只能按证据描述：`app`、`osshare`、`osnet`、`mac_usernotifications` 四个 target 的 debug 行**都在这份 stderr 里**，default 级别那条另说。本节**不引用任何 `RUST_LOG` 原串**（引用一份不存在的脚本 = 假话） |
| 屏 | `pmset -g log` 现读 `Display is turned on` **07:51:31**、**07:52:18**（连续两行都是 on），到 09:41 复查**没有新的转变行** ⇒ 九发整段在亮屏窗里 |
| 锁 | `CGSSessionScreenIsLocked` 现读 **`<absent>`**（键不存在 = 没锁）；`kCGSSessionOnConsoleKey` 现读 **1**；`who` = `alleyfrost console Oct 23 07:52`。**`/tmp/m4lock` 同刻回 `locked=0 onConsole=0`**——那枚 onConsole 是假红，见 38.10① |
| A/B 编排 | `/tmp/m4j_ab.sh` → `/tmp/m4j_ab.log`：每发**发前发后各读一次** `/usr/bin/lsappinfo info -only name "$(/usr/bin/lsappinfo front)"`。bg1–bg4（08:28:53 / :59 / 08:29:06 / :12）前=后=`"LSDisplayName"="Qoder CN"`；08:29:18 `open -b com.oschat.app`，08:29:21 读回 `oschat`；fg1–fg3（:22 / :28 / :35）前=后=`oschat`；08:29:43 切回 `"访达"`，bg5（:43）前=后=`访达`；终态行 `notpumping=0 未起来warn=0 commit总数=9` |
| 发数 | **6 非前景 + 3 前景**（08:26:04 那一发在循环之前，`ab.log` 首行是 08:28:52 ⇒ 它**没有 `lsappinfo` 读数**；它归非前景靠的是系统侧形状，见 38.5 那枚 options） |
| 发驱动 | `/tmp/m4j_send.mjs`：手机 WebView CDP（原生 setter 写 textarea → `dispatchEvent('input')` → sleep 350 → 点 `innerText==='发送'` 的 button），每发记一行 `m4j-<lbl> CLICKED` |

### 38.2 九发的账（每一面都能加总）

| 面 | 读数 |
| --- | --- |
| stderr `share inbox commit` | **9** |
| stderr `事件出界 inbox:new` | **9** |
| stderr `request_id=`（总命中） | **12** = 9 + 3（分项见 38.4） |
| stderr `deregistered pending sender`（`delegate.rs:57`） | **9** |
| stderr `willPresentNotification request_id=`（`delegate.rs:83`） | **3** |
| stderr `thread started` / `installing NotificationDelegate` | **1 / 1** |
| stderr `auth.rs` 三行（closure entered / calling / returned） | **1 / 1 / 1** |
| stderr `main thread is not pumping` | **0** |
| stderr `桌面通知未起来` | **0** |
| app 侧 UN 客户端 add 面 | **18 行** = 9 `Adding notification request` + 9 `Added notification request`；`hasError: 0` **9** |
| `usernoted`（`com.apple.unc` 谓词内） | `Adding new request` **9**、`Delivering` **9**、`Presenting … as banner` **9**、`Asking` **3**、`Presentation reply` **3**、`Presenting deferred` **3**、`muted by display state` **0**；块行数 **7/7/7/7/7/10/11/11/8 = 75** |
| `NotificationCenter[544]`（同一份捕获里） | **72 行 = 9 × 8**（词面见 38.7） |
| 整份捕获 | **147** 数据行 = usernoted 75（**48 Df + 18 E + 9 I**）+ NotificationCenter 72（全 Df）；不带 `--info` 同谓词 = **138**（120 Df + 18 E），少的正是那 9 枚 `I` |
| §29.3 两行组合判据 | **9/9 过**（有 `Presenting … as banner` 且同窗无 `muted by display state`） |
| 时延 | `share inbox commit` → 同发 `Presenting … as banner` = **170.8–184.4 ms**（九枚分别 170.8 / 179.3 / 178.8 / 179.9 / 180.4 / 184.4 / 182.4 / 182.8 / 181.6，n=9；banner 行只有毫秒精度，故下界带 0.8 这种尾巴）|
| 配对方式 | **按 UUID 硬 join**：banner 行自带 `req:"<完整 UUID>"`，与 stderr `send.rs:145` 的 `request_id=` **同一枚**，9/9 一对一 ⇒ 本轮时延不靠「时间最近」推 |

**对照 §37.4 那本账**：上一档同一载体存活期是 16 发 = 12 拒 + 4 成（`main thread is not pumping` 12 枚）；这一档 9 发 = **0 拒 + 9 成**，ERROR 行 **0 枚**。§37.11 留的那句「若仍见 `main thread is not pumping`，则 37.5 的链条里还有一跳没读到」——前件没发生。

### 38.3 ④ 那两格改判

* **「后台仍出横幅」：FAIL 撤回，改成「机器侧 6/6 成立」。** 六枚非前景发**全部**走到 `Presenting … as banner`（五枚有 `lsappinfo` 活读，一枚即 08:26:04 那发按 options 形状归类），`muted by display state` 0、ERROR 0、warn 0。**不给 PASS**：到人眼前那一跳的人眼/文案面照旧取不到（成因见 38.7），本档口径「环境阻塞 ≠ PASS ≠ FAIL」在这里的落法是「**判词撤销、两格仍不结**」。
* **「前台也出横幅」：机器侧满配 3/3，仍不判。** 三枚前景发走全链（commit → `request_id=` → add 对 → daemon 10/11 行含 `Asking`+`Presentation reply`+`Presenting deferred` → `Presenting … as banner`），无一被 `muted` 跟。§37 那轮是 5 发里 3 成 2 拒，**这一轮 3/3**——与「竞态」这个成因一致（绕开 `block_on_current` 后不再依赖主线程那一刻）。
* 拦路第六次换形：授权（§26）→ 屏锁（§27）→ 前景+屏锁（§28–29）→ 应用侧三个可能之一（§31）→ `block_on_current` 那枚跨线程瞬时读（§37）→ **本轮：代码面没有拦路了**。此刻剩两截，都不在投递链上：① 取证面（文案被 oslog 私有化）；② 运维面（此刻跑着的不是这份产物，38.9）。

### 38.4 新面：`send.rs:145` 的 `request_id=` 是**最靠前的成发锚**

读的是 registry 定版源码 `/Users/alleyfrost/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/mac-usernotifications-0.3.1`：`src/send.rs:145` 一条 `log::debug!("request_id={request_id:?}")`。它的位置在 `send_and_wait_for_delivery` **函数体里** ⇒ 读到它就等于读到「future 被 poll 了」，也就是**已经过了 `block_on_current` 那道门**。
* 本轮命中：9 枚（每发一行）+ 3 枚 `delegate.rs:83` = `request_id=` 词面总 **12**。§37 记的 9 是只数了 `send.rs` 那一支，本节复量后写成加总式（9+3=12，逐枚 uniq 计数见 38.2 表）。
* 用途：判「走没走到系统」，stderr 一具面就够，不用等 add 面（那是 45 ms 之后的事），也不用统一日志。§36/§37 时代「拒发」的形状是「有 commit、有 ERROR、add 面 0 行」；从此**没有 ERROR 那一行时**，可以直接看 `request_id=` 在不在。
* 归属核验法（本轮用的）：`grep -o 'request_id=[^ ]*' | sort | uniq -c` ⇒ 出现 2 次的 UUID 就是「既成发又走了 willPresent 往返」的那三发（95A0E31B / BB275D3A / 84A3317D）。

### 38.5 willPresent 两面对上了；前景还多出第三枚判据

**两面对上**：stderr `delegate.rs:83` 那三枚 request_id（95A0E31B…、BB275D3A…、84A3317D…）与 daemon 面三组 `Asking UserNotifications client com.oschat.app:pid: 42402` / `Presentation reply com.oschat.app ["sound","banner"]` / `Presenting deferred` 的 `req:` UUID **逐枚同一**。⇒ 本档**第一次**把 delegate 自己那行读到手（§37.6 末那句「得改 `RUST_LOG` 并重启载体」已经兑现，就地更正）。
**前景判据第三枚（新，比前两枚都便宜）**：`Presenting <…> as banner (<options>)` 这一行**自带 options 数组**——非前景 6 枚全打 `(["badge", "sound", "alert"])`（系统默认三件），前景 3 枚全打 `(["sound", "banner"])`（= `delegate.rs:84-86` 那两个 option 的回话）。⇒ 判「这一发当时在不在前景」**不必再开 `--info`**（`Asking`/`Presentation reply` 是 `I` 级、一小时后会老化消失，见 38.10⑦；这行是 `Df`），一条 `grep -c 'as banner (\["sound", "banner"\])'` 就是前景计数。
**三面一致性**：`lsappinfo` 活读（ab.log，3 枚 oschat）、`Asking`/`reply`/`deferred` 三连（3 枚）、options 数组（3 枚）三者**指向同一批三发**，9/9 无冲突。这不是循环论证：一面是我在发前发后活读的系统前景，一面是 daemon 记下的「我问了客户端、客户端这么答」，第三面是同一行里的选项位。

### 38.6 更正 §37.3 的「每发 11 行」

同一具 `usernoted` 面、同一套谓词，本轮九发块行数 = **7/7/7/7/7/10/11/11/8**，加总 **75**（7×5+10+11+11+8 ✓）。
* 背景那一形是 **7 行**：`Adding new request, remove notifications similar to:` → `com.oschat.app removeDeliveredNotification(similarTo:…)` → `Found no match to delete for […]`（**E**）→ `Record <…> ineligible for pipeline due to summarizationDisabled(globally)`（**E**）→ `<…> successfully processed by pipeline, scheduled for delivery.` → `Delivering <…> to [ .alert .lockScreen .notificationCenter ]: updatedExisting: false` → `Presenting <…> as banner (["badge","sound","alert"])`。
* 前景在它之上多四行：`Added request <…>`（**I**）、`Asking UserNotifications client …`（**I**）、`Presentation reply com.oschat.app ["sound","banner"]`（**I**）、`Presenting deferred <…>`。
* ⇒ 三条结论：① 11 行不是「一发」的常数，**0 行 / ≥7 行** 才是判据；② 计数用三锚（`Adding new request`、`Delivering`、`Presenting … as banner`，本轮各 9），别用总行数——总行数还混着 `NotificationCenter` 那 72 行；③ **`Added request` 不是前景判据**：它落在这三发 {08:29:28、08:29:35、08:29:43}，而前景三发是 {08:29:22、:28、:35}——08:29:22 那枚有 `Asking` 却没 `Added request`，08:29:43 那枚有 `Added request` 却是**非前景**（options = `["badge","sound","alert"]`）。这一枚错位是当场从块表里读出来的，不是推的。

### 38.7 新面：`NotificationCenter[544]` 每发 8 行——以及「文案不在日志里」的真正成因

同一份 `com.apple.unc` + bundle-id 捕获里，`NotificationCenter[544]` 每发 **8 行**（本轮 **72 = 9×8**）：`record <…> is not intelligentlyBrokethrough`（dnd，**每发 2 行**）→ `addOrUpdate listItem: com.oschat.app:<uuid>:<ident> … visibility: [history, alert, lockscreen, allowsScreenWake], readCount: 0` → `Adding notification to storage: …` → `[com.oschat.app:<uuid>:<ident>][record: …] **displaying as banner, body: <private>, summary: <private>**` → `Not playing sound for <…>: consoleConnected: true, isMuted: false, hasSound: false, darkWake: false` → 第二组 `is not intelligentlyBrokethrough` + `updating existing notification with content from <uuid>` + `Adding notification to storage`。
* **`displaying as banner` 9/9** ⇒ 这是「NC 真把这条挂上去了」的**第二具**系统侧读数（第一具是 `usernoted` 的 `Presenting … as banner`），两具按 ident/UUID 可互相配对（**39.5 就地更正：这个 1:1 只在单发时成立**——11:12 那波十发里 usernoted `Presenting` = 10，NC `displaying as banner` 只有 6、`added to history` = 4，成串时 macOS 自己节流）。
* **「文案不在日志里」这句改成「文案被 oslog 私有化」**：那一行**说了** body 与 summary，只是两枚 key 被打成 `<private>`。计数：投递窗 `<private>` **18 次**（= 9 行 × 2 key），26h 控制窗 **267 次**（同谓词 1999 行）；明文 `m4j-` 在 147 行窗与 1999 行窗里**各 0 命中**，`m4j-e.err` 与 add 面也 **0** ⇒ 涂掉的是这一份日志的配置（oslog privacy），不是「我们没写」。⇒ §22.4 ③ 里挂了六档的那半截，成因就地更正。
* **`hasSound: false` 9/9**（`Not playing sound … consoleConnected: true, isMuted: false, hasSound: false, darkWake: false`）⇒ 本轮九发**全都无声**。本档从来没有「有声」这一格判据，故本节**登记不判**（38.11 下一档第 3 条）。
* §36.10 新坑②（NC 周期重刷整份存量、按行数估投递会大幅高估）在这一格**没咬人**：开窗计数得 72 = 9×8 干净加总。 ⇒ 用它必须**开窗 + 按 ident 去重**，任何「NC 面 N 行 = N 发」都不许写。

### 38.8 登记不判：九枚 `share error write-timeout`，每枚距自己的 commit **+10.000 s**

原始行形状：`2026-10-23T00:26:14.670779Z DEBUG share error write-timeout: frame write timed out`（出自 [crates/osshare/src/error.rs:24](../../crates/osshare/src/error.rs) 的 `tracing::debug!("share error {}: {detail}", token.as_str())`）。
* 计数 **9/9**，与九发一一对应；偏移 = 该发 `share inbox commit` 之后 **10 000.6–10 001.3 ms**（九枚：10000.591 / 10000.772 / 10001.306 / 10000.751 / 10001.307 / 10000.758 / 10000.982 / 10001.310 / 10001.209）。
* ⇒ 这是一枚**定长 10 s 超时**，不是抖动：每一发都撞上、都恰好 10 s。它落在**发送侧写帧**那条腿上（**39.4 就地改判：这句归错了面**——超时的是**收端把 Ack 写回**那一帧，字节在超时点之前就出去了，14/14 配对全 `已送达`），与 ④ 那两格（判的是投递）无关 ⇒ **本轮不判**，只登记：如果哪一档要判「文件/消息发得出去吗」，这九枚是第一条要读的线索。
* 九对时刻（commit → write-timeout，本地）：08:26:04.670→08:26:14.670、08:28:53.210→08:29:03.211、08:28:59.661→08:29:09.662、08:29:06.164→08:29:16.164、08:29:12.716→08:29:22.717、08:29:22.240→08:29:32.241、08:29:28.844→08:29:38.845、08:29:35.244→08:29:45.245、08:29:43.794→08:29:53.795。

### 38.9 §36.9 欠的那半**没结**：此刻跑着的不是本轮产物（**39.3 已结**：换 release 路径载体后这一格测到了）

38.0 那次换载体是**为了跑 A/B**；跑完之后，此刻用户机器上的载体不是它。现读：
* 载体 **67689**、PPID **1**、`lstart Fri Oct 23 08:44:59`、`etime 56:35`（09:41 现读）、fd `1u`/`2u` = **`/dev/null`** ⇒ **无 `RUST_LOG`，默认 filter**。这一半是 §36.9 欠的那件事，**已结**（默认 filter 载体确实在跑）。
* 但 `lsof` 现读它的 txt = `target/**debug**/bundle/macos/oschat.app/Contents/MacOS/oschat`（**164,301,880 B、mtime 10-21 15:51**、`codesign -d` = `Identifier=app-157639a5d01ed023`）⇒ **不是本轮那份 release 产物**。⇒「**默认 filter + 本轮修好的产物**」这个组合，本机**一次都没测过**（**39.3 就地更正**：载体 **45912**（11:15:04 起、同一份 release 产物、`RUST_LOG=` 0 条）就是这个组合，控制一发 `m4o-e1` 七面到齐——本节当时确实没测，测到这件事归 39.3）。
* 67689 存活期（08:45:00–09:45:00）的三面读数：app 侧 UN 客户端面 **0 行**、`com.apple.unc` + bundle-id 面 **0 行**、`usernotificationsd` 面 **337 行**里含 oschat **0 行**（同一份里 `com.google.Chrome` 264 行、`com.qodercn.app` 42 行 ⇒ 谓词与 daemon 都活）。放宽到「任何 subsystem、eventMessage 含 com.oschat.app」= **1063 行**，但里面 `Presenting`/`Delivering`/`addOrUpdate`/`Adding new request`/`didGrant`/`Requesting authorization` **各 0**，`app-157639…` 也 **0**——那 1063 行是 runningboardd（587）、symptomsd（234）、ControlCenter（82）等**别家在提我们的 bundle id**。
* **最关键的一枚**：同一枚「授权形状」谓词，42402 起动窗（08:23:00–08:26:30）现读 **2 行**（`[com.oschat.app] Requesting authorization with options 6` @08:23:35.242 + `Requested authorization [ didGrant: 1 hasError: 0 …]` @08:23:35.246），67689 起动窗（08:44:00–08:47:00）现读 **0 行**。⇒ 当前这台载体上**连「请求通知授权」这一步都没发生过**（同一窗里 tccd 有四行 `AUTHREQ_SUBJECT: subject=com.oschat.app`，那是**别人来问**，不是我们请求，本节不据此判任何事）。
* ⇒ 所以这一格**既不是 PASS 也不是 FAIL**：0 行的正确读法是「**没有任何投递可测**」，连「被拒」都不能读（拒发至少有形状）。这份 debug 产物能不能出通知，本机**未测**；它 mtime 10-21 15:51，早于 §26.8/§27 那批授权与签名改动，「所以它压根没请求」是一个**有来路但未证**的解释，本节不写成结论。
* 顺带把盘上三份产物钉住（现读，免得下一档又猜）：release **32,150,080 B / 10-23 08:21 / `com.oschat.app`**（本轮 A/B 跑的就是它）；debug **164,301,880 B / 10-21 15:51 / `app-157639a5d01ed023`**（= 67689 在跑的）；`/Applications/oschat.app/Contents/MacOS/**app**` **49,849,344 B / 10-20 08:15 / `app-d33d0c8eb07e0ea9`**（旧，**不是空壳**——本节上一度按「空壳」写过，复量后撤回）。`src-tauri/target/release/bundle/macos/` 不存在。

### 38.10 新坑（七条，各带本轮撞上的读数）

1. **`/tmp/m4lock` 的 `onConsole` 半枚是假红**：本轮三次稳定回 `locked=0 onConsole=0`，而**同一分钟内** `/tmp/m4lock-dump kCGSSessionOnConsoleKey` 回 **1**、`who` 回 `alleyfrost console Oct 23 07:52`；且它**忽略 argv**（传什么都是同一行）。⇒ 锁态用 `CGSSessionScreenIsLocked` 的**缺键**读「没锁」，onConsole 用 `kCGSSessionOnConsoleKey` 或 `who`，`m4lock` 那半枚不作判据。
2. **`/tmp/m4lock-dump` 无参直接崩**：`-[__NSCFNumber _getCString…]: unrecognized selector sent to instance` ⇒ `/tmp/m4lock.c:27` 在 `CFStringGetCString` 前没做类型判，整份 dump 里遇到一个数字键就 SIGABRT。⇒ 这具面**只能点已知字符串键**，不能当整份字典读。
3. **`strings` 看不见中文**：产物 `grep -ac '桌面通知未起来'` = **1**，`strings -a | grep -c` = **0** ⇒ 中文串进没进产物**只能 `grep -ac`**（本档旧规矩「strings 看不见中文」这一档又撞一次，这次撞的是我们自己的 warn 文案）。
4. **产物里含某条串 ≠ 那条分支还活着**：`main thread is not pumping` 在 08:21 那份产物里 `grep -ac` = **2**（`strings` 同数 2）——上游 crate 仍被链入，串当然还在；但 macOS 这一支**已经没有调用者**（源码门 `notify_backend.rs` 判的就是这件事，判词在 §37.5）。⇒ 「绕开插件」这条判据**只能读源码门**，读产物字节必假阳。
5. **`desktop_residency_checks.mjs` 吃十个位参**：`desktop_bundle.sh:69-80` 原样列了十份（lib.rs / platform.rs / supervisor.rs / commands.rs / desktop.rs / Cargo.toml / tauri.conf.json / capabilities/default.json / Info.plist / ui/src/ipc.js）。手敲时漏一个 ⇒ rc=2、stdout 只有用法行（`/tmp/m4j_res.out` 就只捞到用法两行，被当成「门没过」读了一遍），补齐才绿（`/tmp/m4j_res2.out`，末行 `EV_SHARE 两端逐字同`）。⇒ 要跑这扇门就**从脚本里抄那十行**，别凭记忆。
6. **zsh 的多 glob：一个不匹配，整条命令不执行**：`ls /tmp/m4j* /tmp/m4*-run*` 因后半截无匹配而整条红（`no matches found: /tmp/m4*-run*`，前半截的结果也一起没有）；同族一枚是 `grep -rn … --include=*.rs` 被 zsh 抢先 glob 掉。⇒ 多 glob 探路一律拆开跑，或给每个 glob 加 `(N)`。
7. **`log show` 的 `I` 级行会在小时尺度上从同一个窗里消失（并且「窗口下界差」会把它伪装成别的事件）**：本轮 09:41 第一次复查看到 139 行 vs 落盘的 147 行、**净少 8**，当时写成「少的正好是那 9 枚 `I`」——那半句**当场复量后不成立**：那次复跑的 `--start` 是 08:23 而原查首行 08:26:04.734，多出一枚 08:23:35.245 的 `Connection com.oschat.app with path:`（`Df`），**+1 与 −9 混成了 −8**。09:57 把 `--start/--end` 逐字对齐原查窗（08:26:04–08:29:44）再跑，得 `/tmp/m4k_uncI_same.txt` **138 数据行 = 120 `Df` + 18 `E` + 0 `I`**（`Df`/`E` 与原查 147 = 120+18+9 **逐级相同**，usernoted 75→66、NotificationCenter 72 不动），少的正是那 9 枚 `I`（3 `Added request` + 3 `Asking` + 3 `Presentation reply`）。⇒ 五条后果：① Info 级判据**必须当场落盘**，一小时后重查取不到；② 前景判据改用 `Df` 级的 options 数组（38.5），别依赖那三枚 `I`；③ **对照必须逐字对齐 `--start`/`--end`**，否则「净少 N 行」把窗口差与老化差算成一枚数（本轮就是这么先拿到一个假读的 8）；④ 这一枚与 §37.10④「0 行要配活对照」同族——计数面也要配同窗重查对照；⑤ 顺带一条**对照面自己也会过期**：§38.2 那具「不带 `--info` = 138（少的正是 9 枚 `I`）」的对照当时有效，如今**带** `--info` 同窗重查也只回 138 ⇒ 一小时后这具面再也分不开「级别被 filter 挡」与「行已老化」，要拿这枚对照只能当场拿。

### 38.11 此刻状态 / 卫生 / 门 / 下一档

**此刻（09:41–09:45 现读）**：载体 **67689**（默认 filter、debug 旧产物、stderr=`/dev/null`，见 38.9）；屏自 07:52:18 起无转变行、`CGSSessionScreenIsLocked` 缺键、`kCGSSessionOnConsoleKey`=1；本轮 A/B 载体 **42402 已被停掉**（换载体时停的，它的读数全在落盘的四份 `/tmp` 副本里）。④ 那两格**本轮已经判完了**，不再欠解锁亮屏。
**卫生**：本节抄进档的每一行都先把 uuid 段掩掉，只留词面、时刻与计数（`req:"…"` 那三枚只留首段，`ident` 留末两段）；`meta_json`、正文、intro 主机名、圈子名、`device_token` 一次没读；匹配码没进档；手机侧只用 CDP 点键（`/tmp/m4j_send.mjs`），没有 `m4i_click`、没用 System Events；adb 序列号没进档。
**门**：代码半边（`b3dea35`）的门是**落码那一轮 + 打包那一轮**跑的，本节复核过口径与行号：`desktop_bundle.sh:61` `cargo test -p app --test notify_backend`、`:66` `cargo clippy --workspace --all-targets -- -D warnings`、`:69-80` 十位参的 `node scripts/m4/desktop_residency_checks.mjs`（绿副本 `/tmp/m4j_res2.out` 现读含 `platform.rs:141 macOS notify_new_message 走 notify_copy + show_async（不经插件）`）。**本节只动台账** ⇒ 不复量门。
**下一档**：
* **38.9 那半截**：要让「默认 filter + 本轮产物」这一格可测，只有两条路——(i) 用 release 路径起一发载体（停/起载体这一类动作本轮已获授权过，仍先说一句）；(ii) 换装到 `/Applications/oschat.app`（**换装位置 = 先问**）。另外那份 debug 产物**从未被证明能出通知**，别把它当「能出」用。**⇒ 39.3 已结，走的是 (i)**：45912 起在 release 路径 + 默认 filter，控制一发 `m4o-e1` 七面到齐（六面各 1、`Adding notification to storage` 每发 2 行、`Asking` 0 = 非前景，与当时前台是访达同意）；不必换装、不必重装，那条 debug 产物也不必再当载体用。
* **38.8 那九枚 +10.000 s `write-timeout`**：判不判、归哪一面（它每发必现、时长定长，不像偶发）。**⇒ 39.4 已判并改判**（判的是本轮同形的 **14** 枚，不是复量这 9 枚本身）：归**收端 Ack 写回**那一面——偏移 10.0008–10.0022 s、commit/事件/超时三数各 14、手机侧 15 枚 chip 全 `已送达`；代价与修法候选在 39.5，落它 = 一次重编，本档没动。
* **38.7 那枚 `hasSound: false` 9/9**：要不要给「有声」立一格判据——现档没有这一格，立之前先问产品口径（`notify_copy` 那批文案与 `["badge","sound","alert"]` 的关系本节没读）。**⇒ 仍未判，计数已长到 23/23 全无声**（§38 的 9 + 39.8 记的本档 14；四窗 `hasSound: false` 与同窗 `Presenting` 逐窗等数）：这一格欠的是**产品的口径**，不是机器侧的读数。
* **前景判据换面**（可选，便宜）：38.5 那枚 options 数组可以顶掉 `ab.log` 里逐发活读 `lsappinfo` 那一半编排，A/B 复跑能少一半动作。**⇒ 39.2 已做完并在第二具载体（17461）上复验**：`["sound","banner"]` = 前景 / `["badge","sound","alert"]` = 非前景，三枚 ident 的分裂与 `lsappinfo`、`Asking`+`Presentation reply` 那对三方同意；且这行落在 `Df` 上、隔窗可重读 ⇒ 以后 A/B 复跑**不再需要逐发活读 `lsappinfo`**，也不必开 `log stream`（39.1③）。
* §36.9 剩下的没变：U105 半截（等用户注销登录）、U137（等上游新 tag）、36.6② 两个面的不一致（动它=换网络，先问）。
* 用户点名挂着的**档外待办**：**M5d 跨平面设备合并**（同一台手机在圈子面与局域网面只画一个节点；现状 `Scene.vue` 只按 hostname 精确去重，两面永不合并），本轮**没动代码**。

## 39. ④ 那两格在**第二具载体**上复跑成立（七面 3/3、前景判据换面也一并验了）；`write-timeout` 改判成「**收端 Ack 写回的完成信号丢了，字节早就出去了**」；§38.10⑦ 派生出的那句「归档面老化到 0 行」**当场撤回** · 2026-10-23 10:58–11:45

### 39.0 这一档动了什么：三具载体各判一件事，代码一行没动

* **没落码、没重编、没换装**：本档合法重编配额用了 **0 次**（三处结论全部落在「读已有面 + 读码」上）。
* 三具载体各判一件事（现读，两份 release 载体的 filter 判据 = `ps eww` 里 `RUST_LOG=` **0 条** + stderr 里 DEBUG **0 行**，配方同 §33）：

| 载体 | 产物 / filter 判据 | stderr 读数（现读） | 这一具判的是 |
| --- | --- | --- | --- |
| **17461** | `target/release/bundle/macos/oschat.app`（32,150,080 B、mtime 10-23 08:21）、默认 filter=warn | `/tmp/m4n-rel.err` **1408 行 = 1331 WARN + 38 ERROR + 0 DEBUG** | ④ 那两格的 A/B 复跑（后台/前景/后台三发） |
| **31997** | filter 钉到 debug（58 行**全是** DEBUG 即证）；**产物路径本轮没记**、该载体已停取不到 ⇒ 这一格判的是收端事件先后，与档位无关 | `/tmp/m4n-dbg.err` **58 行 = 0 WARN + 0 ERROR + 58 DEBUG** | `write-timeout` 的配对（9 → **14**）与 roster 面 |
| **45912** | 同一份 release 产物；PPID **1**、`lstart Fri Oct 23 11:15:04`、`RUST_LOG=` **0 条** ⇒ 默认 filter | `/tmp/m4o-live.err` **3020 行 = 2884 WARN + 55 ERROR + 0 DEBUG**（11:42 现读；11:2x 那次是 739 行——载体还活着，一直在长） | §38.11 第 1 条那个「默认 filter + 本轮产物」组合 + 控制一发 `m4o-e1` |

### 39.1 归档面（`/usr/bin/log show`）的耐用性：`Df`/`E` 跨小时留、`I` 半小时就没了 ⇒ **复跑 A/B 不必开 `log stream`**

* **先撤回一句**：本节上一度写「`log show` 归档面老化到 0 行、`log stream` 是唯一可用面」。那是**踩了裸 `log` 这枚坑**读出来的假数（39.7①）。换 `/usr/bin/log` 逐字复跑同一窗读到的是 **138 行**；不带谓词的 `--last 2m` 现读 **51 839 行**（归档面活着的那枚对照）。⇒ 归档面从来没坏，坏的是取数命令。
* 耐用性实测（同一谓词 `subsystem == "com.apple.unc" AND eventMessage CONTAINS "oschat"`、带 `--info`、窗逐字对齐）：
  - §38 那轮 08:26 窗（08:26:04–08:29:44）：**11:44 现读 138 = 120 `Df` + 18 `E` + 0 `I`**，与 §38.10⑦ 09:57 那次「对齐窗」的读数**逐级相同** ⇒ `Df`/`E` 在**约三小时**尺度上一行不动。
  - 本轮 10:58 A/B 窗（10:58:30–10:59:00）：**11:4x 现读 46 = 40 `Df` + 6 `E` + 0 `I`**；而当时 `log stream` 落盘副本同窗有 `Added request` **3** + `Asking` **1** + `Presentation reply` **1**（三枚全 `I` 级）⇒ 这 5 行在**约 45 分钟**尺度上整族消失，`Df`/`E` 一行没少。
  - 另两窗事后重读同一数：11:12 十发窗 **150 = 130 + 20 + 0**、11:15 控制窗 **15 = 13 + 2 + 0**。
* ⇒ 规矩落成三条：① **Info 级判据只能当场落盘**（§38.10⑦ 的 ① 再验一次，这次给的是「半小时」这个尺度而非「一小时」）；② **A/B 复跑的判据全取 `Df` 级**——app 侧 `Adding notification request` / `Added notification request: [ hasError: 0 hasCompletionHandler: 1 ]` 是 `Df`（10:58 窗 `process == "oschat" AND eventMessage CONTAINS "otification request"` = **6 行 = 3+3**），前景判据那枚 options 数组也在 `Df` 行上（39.2）；③ 于是**不必再开 `log stream`**，一份归档复读就能重跑整套判据。

### 39.2 ④ 那两格：第二具载体（17461）上七面 3/3，前景分裂按 options 数组复判成立

* 三发 = 后台 `m4n2-bg1` / 前景 `m4n2-fg1` / 后台 `m4n2-bg2`（手机 WebView 造收件，`/tmp/m4n_ab2.sh`；点击时刻本地 10:58:33.518 / 43.123 / 51.783）。
* 归档面七面计数（11:4x 重读）：`Adding new request` **3**、`Delivering` **3**、`Presenting <NotificationRecord app:"com.oschat.app" …> as banner` **3**、NC `addOrUpdate listItem` **3**、NC `displaying as banner` **3**、NC `Not playing sound … hasSound: false` **3**、NC `Adding notification to storage` **6**（每发 2 行）；app 侧 `Adding notification request` **3** + `Added notification request: [ hasError: 0 … ]` **3**。⇒ 形状与 §38 那九发**同一式**：**非前景那一发照样走完 `Presenting as banner`** ⇒ §38 判掉的「代码面拦路没了」在**另一具载体**上第二次成立（这就是 #352 要的那半件事）。
* **前景判据换面**（本轮第一次在第二具载体上复验，§38.11 第 4 条就地结掉）：options 数组 `["sound", "banner"]` = delegate 答了（前景），`["badge", "sound", "alert"]` = 非前景默认。三枚 ident 的分裂 = `B21B-2…` → `["sound", "banner"]`（前景那发）/ `E9AD-6…`、`6FA6-2…` → `["badge", "sound", "alert"]`，与三面同意：`lsappinfo` 逐发现读（访达 → `open -b com.oschat.app` 后回读 `oschat` → 又回访达）、活流里那一对 `Asking UserNotifications client com.oschat.app:pid: 17461` + `Presentation reply com.oschat.app ["sound", "banner"]`（**只有前景那一发有**，各 1 枚）、上列 options。⇒ 以后复跑 A/B **可以不再逐发活读 `lsappinfo`**，且这行是 `Df`、隔窗可重读（`Asking`/`Presentation reply` 两枚是 `I`，隔窗必空——见 39.1③）。
* 延迟（点击 → 事件，取 `log stream` 那具面）：click → app 侧 UN 客户端行 **+0.379 / +0.297 / +0.340 s**；click → `Presenting … as banner` **+0.486 / +0.403 / +0.444 s**。归档面重读同三枚各 **+18 ms**（39.7④）⇒ 拿延迟当判据必须指明用的哪一具面。
* 失败分支：**0 命中**——该载体 stderr `桌面通知未起来` **0 / 1408 行**，同份 WARN **1331 行**是活对照（三发没有一发走失败分支）；文案进产物这一腿也已复量：release 二进制 `grep -ac '发来了一条消息'` = **1**、`grep -ac '桌面通知未起来'` = **1**（`strings` 两份都 **0**，§38.10③ 那枚坑又撞一次，这次撞的是另一句文案）。

### 39.3 「默认 filter + 本轮 release 产物」这一格终于可测 ⇒ §38.11 第 1 条与 §36.9 欠的那件一起结

* 载体 **45912** 就是这个组合本身：跑 `target/release/bundle/macos/oschat.app`（与 A/B 那具同一份产物）、PPID 1、11:15:04 起、`RUST_LOG=` **0 条**、stderr DEBUG **0 行**。§38.9 说「本机一次都没测过」的就是它。
* 控制一发 `m4o-e1`（手机 11:15:34 发出），归档窗 11:15:30–11:16:30 现读 **15 行**：`Adding new request` **1**、`Delivering` **1**、`Presenting … as banner (["badge", "sound", "alert"])` **1**、NC `addOrUpdate listItem` **1**、`displaying as banner` **1**、`hasSound: false` **1**、`Adding notification to storage` **2**（每发 2 行，与 39.2 同式）、`Asking` **0**（非前景——当时前台是访达）。app 侧两行钉在 `oschat[45912:…]` @11:15:34.941 / .943 ⇒ **投递是从这具默认 filter 载体发出的**，不是别家。
* ⇒ §38.9 那格「既不是 PASS 也不是 FAIL」的正确读法在此收口：**测得到、且测到了**——默认 filter 不影响投递，因为投递判据全在**系统侧的 `Df` 面**，不在我们自己的日志里（这正是 §33 那条 filter 成因的下游）。至于「那份 10-21 的 debug 产物能不能出通知」——**仍未测**，但这条路已经不需要了：不必换装、不必重装。
* 顺手把「0 命中要配活对照」再钉一遍：该载体 stderr `桌面通知未起来` **0**，活对照 = 同份 WARN **2884 行**；`roster poll failed` 在两具默认 filter 载体上**结构性 0**（39.6）。

### 39.4 `write-timeout` 改判：**收端 Ack 写回的「完成」信号丢了，字节在超时点之前就出去了** ⇒ §38.8 那句「落在发送侧写帧那条腿上」撤回

* 计数复量（断言必复量，连我自己上一节的数一起复）：§38.8 写的是 9/9，本轮同形状读到 **14/14**——`share inbox commit` **14** : `事件出界 inbox:new` **14** : `share error write-timeout` **14**（载体 31997 的 `/tmp/m4n-dbg.err`，58 行全 DEBUG）。14 枚偏移全落在 commit 之后 **10.0008–10.0022 s** 这个带内。⇒ 「定长 10 s」更硬了：`WRITE_TIMEOUT = Duration::from_secs(10)` [crates/osshare/src/wire.rs:8](../../crates/osshare/src/wire.rs)（`OSSHARE_WRITE_TIMEOUT_MS` 可覆盖 [:35](../../crates/osshare/src/wire.rs)）。
* 四腿：
  ① **配对**：入库 14 ↔ 前端事件 14 ↔ 超时 14，一发不多一发不少 ⇒ 超时不发生在「有没有收到、有没有入库」这一步。
  ② **代码**：commit 与 timeout 之间唯一会执行的 `send_msg` 是 [crates/osshare/src/server.rs:375](../../crates/osshare/src/server.rs) 那行 `let _ = self.ack(&mut w, ok, already_had, error).await;`（`publish_new` 在 :373，距 commit 只有亚毫秒）。⇒ 超时的是**收端把 Ack 写回**那一帧，不是发端写数据帧。
  ③ **方向**：14 发全 `from=dev-1`（手机）、`kind=text`、size=5–6 B；那几窗桌面侧没有发出过任何东西 ⇒ 与「桌面发不出去」无关，§38.8 归错了面。
  ④ **送达**：手机 CDP 现读（11:5x）15 枚 chip **全 `已送达`**、`发送中`/`失败` **0**——含 14 枚各带一枚 write-timeout 的 `m4o-c1..c3` / `m4o-d1` / `m4q-1..10`，外加 11:15 的 `m4o-e1`。⇒ **超时 ≠ 没送到**：字节早已离开对端，丢的是「写回完成」这个信号。
* 深层成因**没往深挖**（本档不动代码）：候选是数据面 `tokio::io::split` 之后 WriteHalf 的完成信号与 smoltcp 不关连接那条（[crates/osnet/src/transport.rs:44-47](../../crates/osnet/src/transport.rs) 把流拆成 `BoxedRead`/`BoxedWrite`）——**读码得出的候选、未测**，本节不据此判任何事。
* 可测的那半截代价见 39.5。另注：本轮**没有**引用「手机侧 logcat 里 0 枚 write-timeout」这一腿——那条命令挂死后被终止、没拿到读数（39.7⑥）。

### 39.5 一波十发的两笔代价：**permit 被 Ack 写回占满 8 格**、**系统侧横幅自己吞了 4 发**

* 我们这一侧（读码与读数同意）：`MAX_CONCURRENT_TRANSFERS = 8` [crates/osshare/src/wire.rs:12](../../crates/osshare/src/wire.rs)；拿不到 permit 立刻回 `Busy` [crates/osshare/src/server.rs:229-230](../../crates/osshare/src/server.rs)；文本臂**在 ack 之后**才 `drop(permit)` [server.rs:373-376](../../crates/osshare/src/server.rs) ⇒ **permit 在整个 10 s 里不释放**。读数：CDP 十发按 ~0.34 s 间隔打进（11:12:11.5 → 14.5），实际入库只有 **8** 枚（11:12:11.502–13.909），第 9/10 枚落在 11:12:44.575 / 11:12:46.574（距第 8 枚 **+30.666 / +32.665 s**）——与 `Busy` 非终态（`is_terminal` 只认 Checksum / ProtoMismatch / StorageCorrupt [crates/osshare/src/outbox.rs:108](../../crates/osshare/src/outbox.rs)）+ `BACKOFF_BASE_SECS = 30` [:27](../../crates/osshare/src/outbox.rs) 完全对得上。⇒ 修它的候选（**读码得出、未测**）：把 `drop(permit)` 挪到 `ack` 之前，或让 Ack 不经 permit；落它必须尊重 finding 2 那两道独立闸的注释 [server.rs:379-381](../../crates/osshare/src/server.rs) 与 F-8 那段注释 [server.rs:369-371](../../crates/osshare/src/server.rs)——**F-8 治的是「前端等 10 s 才见事件」，事件腿已经不等 permit；permit 腿还开着**。落它 = 一次重编，本档不做。
* 系统这一侧（新读到，且与 §38.7 冲突）：同一轮 11:12 十发的归档窗 **150 行**里，usernoted `Presenting … as banner` = **10**，但 NC `displaying as banner` 只有 **6**、NC `added to history with groupingIdentifier <private>, readCount: 0` = **4**；弹出来的横幅彼此隔 **0.62–1.07 s** ⇒ **macOS 在密集成串时自己节流**，两具面能对同一发互相矛盾（十发的 options 数组全是 `["badge", "sound", "alert"]`，非前景那一档投了 10/10）。⇒ §38.7「两具按 ident/UUID 可互相配对」就地更正为**只在单发时 1:1 成立**。
* 每发 2 枚 `E` 行再确认一次不是新缺陷：150 = 130 `Df` + 20 `E`，那 20 = 10 发 × 2（`Found no match to delete for ["<ident>"]` + `Record <…> ineligible for pipeline due to summarizationDisabled(globally)`) ⇒ §38.6 记过的形状。

### 39.6 roster 那一腿：**每轮第一次尝试必败、重试必成**；release 默认 filter 下结构性 0 行

* 载体 31997（钉了 debug）现读 `roster poll failed(1)` **10** 枚（`grep -c roster` = **11** 是 `roster changed → v8` 混进来的，39.7⑤）。相邻间隔 **65.2–65.5 s**，中间一枚 **125.4 s** 的空档 = 那一轮没失败 ⇒ **10 败 / 11 轮**。
* 全是 `(1)` ⇒ 按 [crates/osnet/src/roster.rs:16](../../crates/osnet/src/roster.rs) POLL 60 s + [:18](../../crates/osnet/src/roster.rs) RETRY 5 s（60+5 正好是那 65 s）与 `failed_rounds` 成功即复位：**每轮首试必败、重试必成**，名单一直是活的（同份里 `roster changed → v8` 在动）。⇒ 上一轮记的「~9 of 10 cycles」当场复量更正。
* 这行是 `debug!` ⇒ 在两具默认 filter 的 release 载体（17461 / 45912）上**结构性取不到**（两份 stderr DEBUG 各 **0**）⇒「release 载体上 roster 有没有失败」这一格对 release **跑不了**，不是 FAIL（同 U129/U130 那条口径）。
* 局域网面在这一档仍**结构性不可测**：该载体 stderr 首行又是那枚 `局域网广播 ping 未成 255.255.255.255:7444: Can't assign requested address (os error 49)`（11:02:53），与 §38 之前各轮同形——换网络要先问，本节不动。
* 失败 URL 里带圈子名，档内一律写作 `circles/<圈子名>/roster?since=8`；上游 ERROR 的公网出口 IP（`remote_mapped_addr=…`）不进档。

### 39.7 新坑（七条，各带本轮撞上的读数）

1. **裸 `log` 这枚旧坑换了个更毒的身体**：`log show --style compact --last 2m …` 不但不执行，还**回 rc=0**——`2>&1` 里才看得见 `(eval):log:1: too many arguments`，下游 `grep -cE '^2026-10-23 '` 干干净净回 **0**。本轮四个窗（08:26 / 10:58 / 11:12 / last-3m）全读成「0 行」，于是本节写下过「归档面老化到 0 行、只剩 `log stream`」这句假话（已在 39.1 撤回）。⇒ oslog 一律写 `/usr/bin/log`；**任何 0 都要配一份不带谓词的同窗行数对照**（本轮那枚 = 51 839 行 / `--last 2m`）。
2. **zsh 的 `set -- $var` 不做词切分**：`for w in "11:15:30 11:16:30"; do set -- $w; …` 里 `$1` 拿到整串、`$2` 空 ⇒ 两个窗的 `--end` 缺失、又各读成 **0 行**（同一枚「0 命中」假象第二次）。⇒ 多参窗要么写死、要么显式 `${=w}`。
3. **锚点必须锚到行首**：`log show` 的记录面会**折行**，且别家 bundle 共用同一词面。本轮裸谓词 vs 锚定谓词（`^2026-10-23 [0-9:.]+ [A-Za-z]+ usernoted.*Presenting <NotificationRecord app:"com\.oschat\.app".* as banner \(`）的差 = `displaying as banner` **5 vs 3**、`hasSound: false` **4 vs 3**、`as banner` **11 vs 3**。
4. **同一枚事件在两具 oslog 面上时间戳差约 +18 ms**（`log stream` 记本地接收、`log show` 记落库）：本轮三枚 ident 的 `Presenting` 行差 17–20 ms、app 侧两行同向同幅 ⇒ 延迟判据必须指明哪一具面，**不许把两具面的时刻混进同一次相减**。
5. **`grep -c` 的关键词要选到整行，别选到词根**：`grep -c roster` = 11 里混了 `roster changed → v8`；失败数只有 `grep -c 'roster poll failed'` = 10 那一枚。⇒「N 轮里败几轮」用整行谓词数。
6. **`adb logcat -d`（取整份缓冲）会挂死**：本轮这条过了 2 分钟被挪后台、随后终止，**没拿到读数** ⇒「手机侧 logcat 里 0 枚 write-timeout」这一腿**未复量**，39.4 的四腿里没有它。要读手机侧就 `-d -t <n>` 限长，或先清缓冲。
7. **谓词内部也有词序**：`…com\.oschat\.app.*Presenting .* as banner` 回 **0**，因为行里 `Presenting` 在 bundle id **之前**——枚 0 命中差点又被当成「没投递」。⇒ 锚定谓词要照行的真实词序写，并配活对照（这条是 39.1「0 配对照」的一个具体形状）。

### 39.8 此刻状态 / 卫生 / 门 / 下一档

**此刻（11:4x 现读）**：载体只剩 **45912** 一具（release 产物、默认 filter、PPID 1、`RUST_LOG=` 0 条、etime 34:44，stderr 还在长）；A/B 那两具（17461 / 31997）已停，读数全在落盘的 `/tmp` 副本里（`m4n-rel.err` / `m4n-dbg.err` / `m4n_stream.txt` / `m4n_run2.txt` / `m4n_ab2.log` / `m4q_*.txt` / `m4r_*.txt`）；`log stream` 进程 **0**；`/tmp/m4lock` 回 `locked=1` ⇒ **屏现在锁着**（A/B 那三发跑的时候是亮的），`onConsole=0` 那半枚按 §38.10① 当假红，`who` = console since 07:52。手机 USB 还挂着、CDP forward 活着（`9222 → webview_devtools_remote_<pid>`，序列号与 pid 不进档）。
**卫生**：抄进档的行只留词面、时刻、计数；`req:"…"` 整段没抄，`ident` 只留首段（`E9AD` / `B21B` / `6FA6`），`uuid`/`source` 一个没写；roster URL 的圈子名换成 `<圈子名>`，公网出口 IP 不落；adb 序列号、devtools pid 不落；正文 / `meta_json` / `device_token` / 匹配码一次没读也没打印；手机侧只用 CDP 点键（`m4j_send.mjs` / `m4q_burst.mjs` / `m4q_chips.mjs`），没有 `m4i_click`、没用 System Events；本节**只动台账** ⇒ 不复量门、不跑构建。
**门**：本档无代码改动 ⇒ 无门可跑。上一档那三扇（`cargo test -p app --test notify_backend`、`cargo clippy --workspace --all-targets -- -D warnings`、十位参 `node scripts/m4/desktop_residency_checks.mjs`）口径仍按 §38.11 记录，未被本节改动影响。
**下一档**：
* **「有声」那一格**：`hasSound: false` 累计 **§38 的 9 + 本档的 14 = 23 发全无声**（本档 14 = A/B 3 + 十发 10 + 控制 1；四窗现读 `hasSound: false` = **9 / 3 / 10 / 1**，与各自同窗 `Presenting … as banner` **逐窗等数**，不是拿行数当发数）。立判据前先问产品口径（§38.11 第 3 条那句没变）。
* **`write-timeout` 的修法**：`drop(permit)` 挪到 `ack` 之前，或让 Ack 不经 permit（39.5，**读码得出、未测**）。落它 = 一次重编；**要不要与 #353 M5d 同车是用户的决定**，本节不自作主张。
* **要不要在界面上露出「成串投递被系统节流」**：39.5 那笔是 macOS 侧行为，产品口径问题，本节不判。
* **手机侧 logcat 那一腿**：按 39.7⑥ 的限长写法再取，用来判「发端有没有自己报超时」。
* 没变的三条：U105 半截（等用户注销登录）、U137（等上游新 tag）、§36.6② 两个面的不一致（动它 = 换网络，先问）。
* 档外待办仍挂着 **M5d 跨平面设备合并**（#353）：同一台手机在圈子面与局域网面只画一个节点；现状 `Scene.vue` 只按 hostname 精确去重，两面永不合并。**本档代码一行没动。**
* **欠用户的一只眼睛**（#352 唯一还没机器侧替代的一腿）：那一发前景横幅弹出时，标题/正文的原样读数——系统把 body 打成 `<private>`（§38.7），本机没有第二具面能读到它。测试消息 `m4n2-bg1/fg1/bg2` 与 15 枚 `m4o-*` / `m4q-*` 现在都还挂在通知中心历史里，要不要清由用户定；屏此刻锁着，解锁是「先问」那一类动作。（**39.9 已收一半**：用户 11:15 那发已人眼读回并咬合到 ident 首段 `59A4`；**前景**那一发仍欠，「有声」那一格这条不结。）

### 39.9 用户人眼读回的那一发（`<private>` 那一面只有这一具取法）

* **读数**（用户 2026-10-23 现读，通知中心面板，图件不入 git）：**标题 `华为手机` / 正文 `发来了一条消息` / 时刻 11:15 / 应用图标在场**。
* **咬合**：11:15 那一发只有 `m4o-e1`（手机 11:15:34 发出 = 39.3 那发控制），同一归档窗里 `Presenting <… ident:"59A4-…"> as banner (["badge", "sound", "alert"])` @11:15:35.048 与 NC `displaying as banner` @11:15:35.050 ⇒ 人眼读的那一枚与机器侧读数是**同一条记录**（ident 按 39.8 卫生口径只留首段）。
* **结掉的是 §38.7 那条口子**：正文在系统面上恒打成 `<private>`，本机没有第二具面读得到，人眼是唯一取法。现在两条都对上了单源——标题 = 发方显示名（`platform.rs:73` 的 `from_display`）、正文 = `MSG_NOTIFY_BODY` 的原字（`platform.rs:21` 逐字「发来了一条消息」），与 §22.1 那两枚 AX 读数同字。
* **没结掉的三条，别拿这一格顶**：
  ① 这一发是**非前景**（`Asking` **0**、options 是 `["badge","sound","alert"]` 而非 delegate 那对 `["sound","banner"]`）⇒ **前景**那一发的标题/正文仍未被人眼读过。同一条文案表单源，但按「一格一判」我不拿它当那一格的读数。
  ② 用户读到的是**通知中心历史**那一面的渲染，不是「弹出那一刻」的目击——`displaying as banner` 仍是机器侧那一面（这条区分与 §38.10② 同源：面要说清是哪一具）。
  ③ **「有声」那一格这条不结**：截图证不了声，同窗 `hasSound: false` 依旧在，那一格等的仍是产品的口径，不是又一只眼睛。

## 40. M5d 落到真机：一台手机在环上**只画一个节点**判成立（活对照 = 那一行 LAN 状态连翻两次）、**发送走圈子面**两腿都到、同车的 `write-timeout` **只结 permit 那半截**（十发全入库、busy 0）；**并历史与角标那一格本机不可判**，登记不判 · 2026-10-23 12:46–15:09

### 40.0 这一档动了什么：四个 commit 在落码轮已提交完，本节只动台账

* 代码那半截（现读 `git log`，全部已入库、工作树干净）：

| commit | 时刻 | 那一格 |
| --- | --- | --- |
| `4d03f17` | 12:46 | 身份三帧加可选 `chost` 格（codec 半截；旧对端解成 `None`，判坏会把「对面版本旧」变成「对面消失了」） |
| `31d09a4` | 13:04 | `chost` 填真值并出界到 `LanPeerDto.circleHost`——键**只上 ping/pong，不上 hello** |
| `f754f01` | 13:30 | 前端合并落到 `state.js` 一处（`lanToCircle` 是全篇唯一的键）+ 四处组件绑定 |
| `68b4d9d` | 14:06 | 尾帧 Ack 不再占传输格子（§39.5 那 8 格） |

* 范围复量（含我自己上一档写过的数）：`git diff --shortstat c8544d7..68b4d9d` = **17 files changed, 1209 insertions(+), 97 deletions(-)**。
* 合法重编配额（按产物类型各一次）：桌面 `.app` 二进制 mtime **14:24**、debug APK **14:26**（其中 `libapp.so` **14:25**）⇒ 两具产物各一次；**release APK 本轮没重编**（那一具的判据不在本节）。
* 本节不跑门（「本节只动台账 ⇒ 不复量门」）；真机判据全在 40.2–40.6。

### 40.1 三具载体与新鲜度（产物按 `ps` 跑着那枚认，全部现读）

| 载体 | 产物与 filter 判据 | stderr 读数（现读） | 这一具判的是 |
| --- | --- | --- | --- |
| 桌面 **18114** | `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat` **32,150,160 B**、mtime 14:24、sha256 前缀 `c1c7477a6eb2d3fc`；PPID **1**、`lstart Fri Oct 23 14:51:11`；`ps eww` 里 `RUST_LOG=` **1 条**且就是 `capture_spec()` 那串（`warn,osnet=debug,osshare=debug,app=debug,easytier=off,…`） | `/tmp/m5d-app2.err` **55 行 = 55 DEBUG**，WARN/ERROR **0** ⇒ env 与产物两头同向证 filter | U148 线上那一腿 + U149 十发 permit |
| 桌面 **93347**（已停） | 同一份 14:24 产物，14:30:44 起、14:49:3x 停；`ps -p 93347` 现读 **DEAD**，`pgrep -f 'oschat.app/Contents/MacOS/oschat'` 现读**只剩 18114 一具** | `/tmp/m5d-app.err` **32 行全 DEBUG**、`事件出界 lan:device` **1**（@06:31:14.211Z） | 「换上新载体」这个动作本身可核对 |
| 手机 **debug WebView 载体**（pid 不进档） | 装机判据 `dumpsys package com.oschat.app`：`versionName=0.2.0`、`lastUpdateTime=2026-10-23 14:29:10`；APK `crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk` **1,290,906,076 B / 14:26**、`libapp.so` **652,834,648 B / 14:25 / sha256 前缀 `89776f888bb6bd50`**（三份 intermediates 副本同值）；取证面 = `adb forward tcp:9222 → localabstract:webview_devtools_remote_<手机 pid>` | `/tmp/m5d-logcat-live.txt` **50,137 行**、窗 **14:43:17.356–15:09:18.396**、`I/oschat` 两枚 `lan:device` | U147 的活对照 + U148 的 UI 位 |

两具名字本轮**第一次咬合**：手机的圈子面是 `dev-1`（桌面 stderr 里 11 枚 commit 全 `from=dev-1`），桌面的圈子面是 `dev-2`（手机 logcat 里 `rtt dev-2` **288** 行）。

### 40.2 U147 同一台机器只画一个节点：判**成立**——承重那一腿是「LAN 那一行确实在动」

* 判据读数（手机 CDP，15:03:26 与 15:06:38 两次现读，`visibilityState=visible`）：`.dev-node` **1 枚**、class `dev-node circle active`、label `Mac-host`、`node-acts` **不在场**、抽屉 `<select>` option **1 条**（`Mac-host · 77ms` / `· 57ms`）。
* **为什么「1 枚」本身不是判据**：[crates/app/ui/src/Scene.vue:157-158](../../crates/app/ui/src/Scene.vue) 的 LAN 循环**没有在线过滤**——`for (const d of state.lan.devices) { if (seen.has(d.hostname) || mergedLan(state, d)) continue; … }`，LAN 表里有那一行就**不管在线离线都会多画一枚**。所以「只剩一枚」有两种读法：合并生效，或者 LAN 表本来就空。后者等于拿「没数据」当「判过」。⇒ 必须有活对照。
* 活对照（手机侧连续采集，全档 `事件出界 lan:device` **2** 枚）：**14:50:41.490** 与 **14:51:10.021**。这两枚是手机自己 LAN 表的状态变更出界（`LanEvent::Device` 只在状态变化那一帧发，不是每轮发；掉线判据 = [crates/app/src/lan/discovery.rs:137](../../crates/app/src/lan/discovery.rs) 那句 `d.online && d.last_seen_round != round`（`close_round` 自 :133 起）），两枚之间夹着的正是「93347 死于 14:49:3x → 18114 起于 14:51:11」这一停一起。⇒ **LAN 那一行在这一对机器之间确实存在、并且连翻两次**；而两枚之后（15:03:26 / 15:06:38）节点数仍是 **1**、option 仍是 **1** ⇒ 拦下那一格的只能是 `mergedLan`。
* 两枚的**方向没读**：那一行只发类不发货（`事件出界 lan:device` 不带 online 位），本节不判谁上线谁下线——合并判据也不需要：那个循环连在线过滤都没有。【**§44 读码把这半句的「没读」结成因（原句一字未动）**：不是漏读，是**三具面都不承载它**，且它连成因都不分。① **日志面结构上没有方向**：`emit_event` 成功支只打 `事件出界 {name}`（[crates/app/src/supervisor.rs:299](../../crates/app/src/supervisor.rs)），doc :291-294 写明「错误文案只有事件名与 emit 错误本身：payload 可能含内容，绝不进日志（spec §9）」、:297-298 的 F-8 只要**出界时刻** ⇒ 那行**永远**不会带 online 位；本句「只发类不发货」由口径升成代码事实（同一读法在 line 4970 已用于 `chost` 那一格）。② **同一行还把成因并成一格**：`LanEvent::Device` 的发出点非测试共**六处**——[crates/app/src/lan/discovery.rs:388](../../crates/app/src/lan/discovery.rs)（ping 臂 `upsert`）、:426（pong 臂 `upsert`）、:434（Bye → `mark_offline`）、:329（收口 `close_round`），加 [crates/app/src/lan/mod.rs:210](../../crates/app/src/lan/mod.rs)（互联改 friend 旗标）与 :218（取消好友）；而 `upsert` 只在**首次登记或翻在线**才返回 `Some`（`let flip = !d.online` :104 → `flip.then(…)` :114）、`mark_offline` 「存在且曾在线才翻转」（:120-125）、`close_round` 判据就是本行上面引的那句（:133-143）⇒ 同一行日志背后是「上线 / 落线 / 只是改了好友旗标」三类成因，**即便给日志补上 online 位也仍分不开成因**，单枚只能靠与相邻时刻对齐去推。③ **DOM 面这一发也不给**：`online` 位确实进 `nodes`（`source:'lan'` 那位带 `online: d.online`，[crates/app/ui/src/Scene.vue:161](../../crates/app/ui/src/Scene.vue) → :326 的 `offline` 类、:345 `breath`、:347 `rttSubtitle`），但**并上的那格在 :158 就 `continue`**、环上呈现的是圈子面那位的 `p.online`（:153）⇒ 对「桌面已被并成一枚」的此刻，局域网那位的 `online` 根本不进 DOM，CDP 无从读起；CDP 也调不到 `lan_peers` 快照——`withGlobalTauri` 在源配置 `crates/app/tauri.conf.json` **0** 命中、生成态**三份**显式 `"withGlobalTauri":false`，前端只在 [crates/app/ui/src/main.js:2-5](../../crates/app/ui/src/main.js) 走 ESM import，页面上唯一的 global 是 `window.__oschatShare`（:31）⇒ 没有 `window.__TAURI__` 可 invoke（活对照：同一 `grep -rn "window\.__" crates/app/ui/src` 形状命中 **3** 枚，不是 grep 瞎了）。④ **合并判据确实不欠它**（本句后半截读码核对成立）：`lanToCircle` 只问 `circleHost` 在不在本机名单（[crates/app/ui/src/state.js:347-359](../../crates/app/ui/src/state.js)），全文件 `online` 只出现 **3** 行且都喂 `rttSubtitle`（:505/:506/:541）⇒ U147 的成立与方向无关，本句「本节不判谁上线谁下线」不是缺证、是那一格不需要它；而「谁上线谁下线」本身在现有三具面上**结构上取不到**，要它得给日志加成因位 = 代码改动，本节不落。⑤ 顺带读到同族一件（**登记不修**）：顶栏「在线 {{ online }}/{{ state.peers.length }}」（Scene.vue:395）的分子来自 :240 `state.peers.filter((p) => p.online).length` ⇒ 分子分母都只算圈子面、LAN 设备整个不进那一格，与 §41 那条「合并后节点数不辨平面」同一族。】
* 键传上来这一事算是**反推**的，不是直读：`chost` 原文在两具 stderr 里都不打印（读码：`Registry::upsert` 落进 `Device`、`dto.rs` 出界，日志不发那一格；手机 logcat 里 `lan-` 前缀 **0** 枚）。能咬合的是三件同向：LAN 行在动 + 环上 1 枚 + 抽屉 1 条。⇒ 「桌面把手机并成一个节点」这一向**没有**独立读数面，见下面那条未判。
* **桌面那一向本轮未判**（不记 PASS）：桌面侧 LAN 表有手机那一行（`/tmp/m5d-app2.err` 第 2 行 `事件出界 lan:device` @06:51:11.378 = 新载体起表那一刻的发界；DB 副本里 `lan-*` 收件 **3** 行），但桌面 WKWebView 无 CDP、径向节点不进 AX 树、又禁 System Events ⇒ DOM 那一具面取不到。【当晚就地更正这半句：**径向节点进 AX 树**——同一帧里 `AXStaticText value=华为手机` 读到 **1** 枚、`AXPopUpButton` 里再 1 枚（`/tmp/m5e_ax_v3.txt` 第 6 / 17 行，16:23:10 现读），桌面这一向因此**判成立**，但判据不是「1 枚」本身（见 41.5①），读数与那对判据见 41.2 末条。前半句「无 CDP」一字未改、仍成立。】§25.4② 换过的那具面（OSNetCommand 探针）本轮没重设，也不当现成读法用。

### 40.3 U148 发送走圈子面：UI 位与线上两腿都到

* **UI 位**（15:06:38 / 15:07 现读）：`lanTag` **false**（[crates/app/ui/src/App.vue:130](../../crates/app/ui/src/App.vue) 那枚 `state.activeSource === 'lan'` 的 `chip lan-tag` 不在场）+ composer `{ph:"发给 Mac-host", hint:"输入后点发送"}` ⇒ `composerHint` 走的是 `isLan:false` 那一档。
* **线上**（桌面 18114 的 stderr）：控制那一发 `share inbox commit … kind=text from=dev-1 size=11` @**06:53:14.603908Z**（本地 14:53:14），`事件出界 inbox:new` **11** : commit **11** 配对；`局域网直连` 那一族 **0** 命中（[crates/app/src/lan/direct.rs:316](../../crates/app/src/lan/direct.rs) 起的四处）。0 命中的活对照 = 同一份文件里 `局域网广播 ping 未成 255.255.255.255:7444: Can't assign requested address (os error 49)` **1** 行——同一条 `app::lan::*` target 的 debug 行在流，所以那个「0」不是 filter 空转。
* **发端同步**（手机 CDP 现读）：会话流 **78** 枚气泡（`bubble in` **3** / `bubble out` **75**）、**11** 枚 `m5d*` 行 chip **全 `已送达`**、`.bubble.direct` **0** 枚。
* 结掉的是用户那句裁决里**路由**那一半（选中位搬到环上真实存在的那一格、`activeSource='circle'`），**不是**「局域网通道被关掉」——LAN 通道本身本轮没有任何改动，见 40.7 第 1 条那个副作用。

### 40.4 U149 十发不再被 Ack 写回占格子：判**成立**，形状与 §39.5 正好相反

* 十发（CDP ~0.34 s 间隔，全部 `CLICKED`；`/tmp/m5d_burst.mjs` 前缀 `m5d`）：commit **10** 枚落在 06:53:51.566–06:53:54.636（本地 14:53:51–54），**首末跨度 3.071 s**；加控制那一发共 **11** 枚。§39.5 旧读数 = 同一对机器、修法前：**只入库 8 枚**，第 9/10 枚落在 **+30.666 / +32.665 s**（`Busy` 非终态 + `BACKOFF_BASE_SECS=30`）。⇒ 本轮 **10/10 全入库、跨度就是点击跨度**。
* `already in flight, busy` **0** 命中；活对照 = 该谓词在**跑着的那份二进制**里 `strings -a | grep -c "already in flight, busy"` = **1**（[crates/osshare/src/server.rs:349](../../crates/osshare/src/server.rs) 与 :398 那句 ASCII）。文本臂那行 `drop(permit)` 现在确在 `self.ack` 之前：server.rs:390 之于 :391。
* `share ack tail` **0** 命中——这一枚**不是**「修好了」的证据，而是「跑不到」：它是**文件臂**末帧 Ack 失败的 WARN（server.rs:493），本轮 11 发**全是 `kind=text`**（`grep -o 'kind=[a-z]*'` = text **11**、file **0**）。⇒ 文件臂那一格本轮**未判**；`strings` 里那句 = **1**（同样的 ASCII 活对照法）。
* 闸内边界复量（读码，本节不改）：`receive_file` 的**失败出口**那三笔 Ack（超声明总长 :655、中期错序帧 :668、校验失配 :683）仍写在闸内——permit 只在 `receive_file` 返回后的 :482 / :486 才 drop，模块头 [crates/osshare/src/server.rs:27-30](../../crates/osshare/src/server.rs) 已把这条登记在案。【§42 结掉：这一形后来由**行为测试**判掉——`receive_file` 不再有任何写半，`Err` 自带 `FileFailure{err, ack}`，落笔搬到调用方、排在 `drop(permit)` 之后（server.rs:479-489）。上面那三个行号（:655 / :668 / :683）与「返回后的 :482 / :486」都是 68b4d9d 的旧位，现读见 42.3；原句「仍写在闸内」记的是当时的事实，不改。】⇒ 本格的「还清」只覆盖**正常出口**，不许读成「文件臂所有出口都不占格子」。§39.5 那两处必须尊重的注释形状不变：F-8 那段现在在 :380-382、本轮新加的「第二半」在 :386-389、finding 2 那两道独立闸的注释在 :341 与 :394-395（行号按 68b4d9d 之后现读，落笔前逐条 `grep -n` 复量过——上一档写过的那组已漂）。

### 40.5 `write-timeout` 那一腿**没结**：同车只省一次重编，没混判据

* 现读：`share error write-timeout` **11** : commit **11** = 1:1；按序配对后的偏移全落 **10.0006–10.0034 s** 带内（比 §39.4 那批的 10.0008–10.0022 更窄），同一枚 `WRITE_TIMEOUT = 10 s`（[crates/osshare/src/wire.rs:8](../../crates/osshare/src/wire.rs)）。
* 新形状：十枚超时的首末跨度也是 **3.071 s** = 十枚 commit 的首末跨度 ⇒ **十笔 Ack 写回在同时挂起、互不排队**。这恰好是「格子已经还掉、那笔写还挂着」的形状——也正是 §39.4 改判之后该看到的形状。
* §39.4 那四腿一字未动。本节不许被读成「write-timeout 修了」：修的是 permit，**不是**那笔写。

### 40.6 U150 并历史 / 角标相加：本机**不可判**，登记不判（环境阻塞 ≠ PASS ≠ FAIL）

* 这一格要的是「同一台机器的**两个面各有历史**，合并后一条流里都看得见」。两具 DB 副本现读：
  - 手机 `data.sqlite`（15:03 现拉，三份 `data.sqlite`/`-wal`/`-shm` 一起取）：inbox **4** 行（`dev-2` 3 + `dev-3` 1）、outbox **79** 行（`dev-2` 75 + `dev-3` 4），两张表里 `from/target_hostname` 为 `lan-*` 的 **0** 行；DOM 里 `.bubble.direct` **0** 枚。⇒ 手机这一侧**没有 LAN 面的历史可并**，这一格在这具载体上无内容。
  - 桌面副本（14:46 拉）：`lan-*` 收件 **3** 行（发方 = 手机那具 `lan-…` 每安装唯一号），**数据在场**；但判据的产品面是 DOM，而桌面 DOM 本轮结构性读不到（40.2 末条）。⇒ 「数据在、屏幕那半截读不了」= **不可判**。两半截都不许写成判过。【当晚 16:2x 就地更正：**桌面那半截判成立**，读数见 41.2。作废的只有「桌面 DOM 结构性读不到」这半句——本轮没有去解决 WKWebView 无 CDP，而是换到 **AX 面**把整面会话流读出来并驱动了（41.1）；「两半截都不许写成判过」对本机不再成立，**手机那半截仍无内容**（41.7）。原句一字不动。】
* 还有一腿被本轮的合并**自己堵住**：合并之后 LAN 动作条在两具载体上都点不到（40.2 的 `node-acts` 不在场），而 LAN 一对一发送只有那条 UI 出口 ⇒ **在这对已合并的机器之间新造一发 LAN 直发做不到**。「并历史」要复跑得换一对**只走局域网、没进同一个圈**的设备，或先给 LAN 面留一个不依赖动作条的出口——记下一档，本节不自作主张。
* 纯函数那一腿只当**代码面**、不当真机判据：[crates/app/ui/test/planar-merge.test.js](../../crates/app/ui/test/planar-merge.test.js) **236 行 / 17 条**，其中「`peerGroup`：两个方向都捞得到另一面」「`timeline`：合并节点把两个面的往来按时间排成一条」「`mergedUnread`：合并节点角标 = 被并进来的局域网未读之和」「`unreadTotal`：并进来的局域网未读要进顶栏总数」四条正是这两格的判据形状。门那一轮的读数不在本节（本档只动台账 ⇒ 不复量门）。

### 40.7 本轮第一次把两条「代价」读到下游

1. **LAN 动作条**：[crates/app/ui/src/Scene.vue:144-145](../../crates/app/ui/src/Scene.vue) 那句注释登记的就是这件事，本轮第一次读到它的**后果**——不只是「点不到互联/取消互联/邀请入圈」，还包括「**没法再在这对机器上造 LAN 历史**」，于是「并历史」这一格从「等一只眼睛」升级成「等一个出口，或换一对夹具」（40.6）。
2. **被踢那一帧**（读码，**非**读数）：`applyKicked`（[crates/app/ui/src/state.js:330](../../crates/app/ui/src/state.js)）清空 `peers` ⇒ `lanToCircle` 变空 ⇒ 原先被并掉的那一格 LAN 节点**重新画出来**。这正是 `lanToCircle` 两条「不并」里第二条的必然形状（`planar-merge.test.js:35` 那条测试的名字就是这句：「未入网（peers 空）时一个都不并——被踢那一帧不许留下幽灵合并」）。**本轮没在真机上复跑被踢那一帧**，只按读码登记。

### 40.8 新坑（五条，各带本轮撞上的读数）

1. **`adb logcat -d -T "10-23 14:29:00"` 静默回 0 行**：那个时间串在这台机器上解析失败、但不报错、rc 也正常 ⇒ 读出来的「0 行」看着像「那件事没发生过」。改 `-d -t 40000` 取整缓冲也只到 8,109 行、窗只盖住 14:4x，14:31 那一枚早已被挤出 ⇒ 最终靠**连续后台采集**（`adb logcat -v time` → `/tmp/m5d-logcat-live.txt`）才拿到 14:50/14:51 那两枚。规矩：**「这一帧有没有发生过」不许靠事后 `logcat -d` 取**，要么当场采、要么先清缓冲再采（与 §39.7⑥ 同一条坑的第二形）。
2. **CDP 抓节点标签要按行切**：`.node-label` 的 `innerText` 是两行（名字 + RTT 副标题），整串比对第一次回 `NO-NODE:Mac-host\n63ms`。修法 = `label.split('\n')[0]`——而在 `.mjs` 里这条必须写成 `'\\n'`，真换行会把模板字符串打断（本轮两次踩，一次判红一次语法错）。
3. **`run-as <pkg> ls files/` 看不见 DB**：`data.sqlite` 与 `-wal`/`-shm` 在 app home **根目录**，不在 `files/` 下 ⇒ 定位用 `find . -name '*.sqlite*'`，取副本三份都要（只取主文件会漏掉本轮十发之后还没 checkpoint 的那半截）。
4. **`strings` 的盲区可以绕**（§38.10③ 同坑的新用法）：中文文案看不见，但 **ASCII 的日志语句看得见**——`already in flight, busy`、`share ack tail`、`share inbox commit` 在跑着的那份二进制里各 **1** 枚 ⇒ release 默认 filter 载体上「0 命中要配活对照」多了一条不依赖中文、也不依赖日志级别的新取法。
5. **zsh 里 `echo ===X===` 会被 `=cmd` 展开吃掉**（报 `==CONV=== not found`，分隔符自己先炸）：分隔符要么加引号，要么写 `--X--`。

### 40.9 此刻状态 / 卫生 / 门 / 下一档

**此刻（15:0x 现读）**：桌面只剩 **18114** 一具、带的是 `capture_spec()` 那串 debug filter，**不是**用户默认那具（PPID 1、`lstart 14:51:11`）【本档收口前已按用户裁决换回：18114 停、57599 起于 15:24:23 且默认 filter，读数见 40.9「换回默认 filter 载体」那一条】；手机 WebView 载体（pid 不进档）前台可见页可驱动、`adb forward tcp:9222` 还挂着；`/tmp/m5d-logcat-live.txt` 的采集进程（15933）在本档收口时终止。屏锁状态本节**没现读**（`ioreg` 那一判据没跑）⇒ 不许当亮屏读数用，两次 `visibilityState=visible` 只证页面可见。落盘副本：`/tmp/m5d-app.err`、`/tmp/m5d-app2.err`、`/tmp/m5d-logcat.txt`、`/tmp/m5d-logcat-live.txt`、`/tmp/m5d_phone.sqlite*`、`/tmp/m5d_p2/`、`/tmp/m5d_deskopdb/`、探针 `/tmp/m5d_read.mjs`、`/tmp/m5d_click.mjs`、`/tmp/m5d_drawer.mjs`、`/tmp/m5d_burst.mjs`。
**卫生**：档内不写设备序列号、devtools socket 的 pid、圈子名（顶栏 `meta` 那串写作 `<圈子名>`）、局域网私有 IP、hub / 上游公网 IP、`lan-…` 完整号（只写 `lan-*` 这一族前缀）、`share id` 的 uuid 原文（11 条一枚没抄）；正文只抄**我自己造的探针标签**（`m5d-*`），用户消息内容一次没读没打印；两具 DB 副本只读了 `from_hostname` / `target_hostname` 的前缀与行数，`meta_json`、`blob_path`、`device_token`、匹配码一列没碰；手机侧只用 CDP 点键，**没有** `m4i_click`、没用 System Events。
**roster / 局域网那两条老判据本轮同形**：桌面 stderr 里 `roster poll failed(1)` **14** 枚（14:51:11 起、15:06 现读的 55 行窗内）——本轮**没逐枚读相邻间隔** ⇒ 不复判 §39.6 那句「每轮首试必败、重试必成」，只记同族判据在场；`局域网广播 ping 未成 255.255.255.255:7444 … (os error 49)` 在两具桌面副本里各 **1** 枚 ⇒ §36.6② 那个面的不一致仍在（动它 = 换网络，先问）。
**门**：本档只动台账 ⇒ 不复量门。落码那几轮的门读数不在本节范围内，要按 §38.11 口径复跑。
**下一档**：
* **U150 那一格**：需要 (a) 一对只走局域网、不同圈的设备，或 (b) 一个不依赖 LAN 动作条的 LAN 发送出口；桌面 DOM 那一具面仍是结构性欠的（要它得先解决「WKWebView 无 CDP」）。【§41 更正：最后那半句**作废**——本轮没解决 CDP，而是换 AX 面把会话流整面读到并驱动了（41.1），桌面这一格当晚判成立（41.2 / 41.3）；(a)(b) 两腿仍欠，见 41.7。】
* **文件臂那一格**：40.4 只判了文本臂，`share ack tail` 与那三笔闸内 Ack 都要一发**文件**才跑得到。
* **`write-timeout` 写那一腿**：候选（**读码、未测**）= Ack 走一条不等完成信号的写，或把 `WRITE_TIMEOUT` 与 keep-alive 语义拆开。落它 = 又一次重编。
* **换回默认 filter 载体**：§36.9 / M4i-V-7 那件在本节**又被欠了一次**（本轮为了读 debug 级的 `share inbox commit` 必须钉 filter）。**已结**（用户 15:2x 裁决「现在停掉并换回」）：18114 `kill -TERM` 后 `ps -p` 现读 **DEAD**、两条 `pgrep` 面（release 路径与 `/Applications`）各回 **0** ⇒ 单实例那一格没有别家占着；同一份 14:24 产物 `open` 起新载体 **57599**（PPID **1**、`lstart Fri Oct 23 15:24:23`、`ps eww` 里 `RUST_LOG=` **0 条**、fd `1u`/`2u` = **`/dev/null`**、`lsof` txt **32,150,160 B** = 本轮那份）⇒ 默认 filter 载体确在跑。手机侧三枚 RTT 现读（全档 `visibilityState=visible`）：换具前 **62ms**（18114 还在跑）→ 起具后 **15:24:48 = 52ms** → **15:25:37 = 103ms** ⇒ 三个不同值证覆盖网 ping/pong 是**对着新载体活的**，且环上仍是 **1** 枚、抽屉仍是 **1** 条 ⇒ 换具没把 40.2 那一格打回原形。`adb forward tcp:9222` 仍挂着。顺带一枚归属读数：`/Applications/oschat.app` 那份是 **10-20 08:15 的旧产物**（二进制名 `app`、**49,849,344 B**、bundle id 同为 `com.oschat.app`）——本节**没起它**，「换装位置」那一格仍按 §38.9 走「先问」。
* 没变的那几条：U105 半截（等用户注销登录）、U137（等上游新 tag）、「有声」那一格（等产品口径）、#352 欠用户的那只眼睛（**前景**那一发仍未人眼读过）、39.5 那笔「成串投递被系统节流」要不要露到界面（产品口径）。

## 41. 桌面换上一具**能读又能驱动**的 AX 面：U150 的桌面半截两格当场判**成立**；本轮被 40.2 / 40.6 / 40.9 当成「结构性欠」的那句话就地作废 · 2026-10-23 15:47–16:23

### 41.0 本节判了什么、没判什么

上一档把「并历史」判成**本机不可判**，理由两条：手机侧没有局域网面的历史可并（**到今天仍成立**，41.7）、桌面侧「DOM 结构性读不到」（**不成立**）。本节不解决 WKWebView 无 CDP 那件事——那半句一字未改、仍是事实——而是换一具面：**AX 面整面读得到会话流，而且驱动得了**。于是 **U150 桌面半截的两格（并历史、发送走圈子面）都判成立**，桌面那一向的 U147（只画一个节点）顺带读到；仍欠的两截登记不判（41.7）。

### 41.1 取证面：`/tmp/m5e_ax`（源码 `/tmp/m5e_ax.swift` 179 行 / 8,810 B、产物 84,008 B）

* 十种 mode：`fields | hier | wins | win | front | press | wpress | focus | type | key`。本轮新建的三件：`win`（只走 0 号窗口子树，不带菜单栏）、`wpress` / `focus`（**与 `win` 共用同一趟遍历序**，所以 dump 里的行号能直接按下去——这是「读到的那一枚就是按下去的那一枚」的前提）、`type`（`CGEventKeyboardSetUnicodeString` 注真键盘事件）。
* **`type` 为什么必须走真键**：直接 `AXUIElementSetAttributeValue(_, "AXValue", …)` 不产生 `input` 事件，Vue 的 composer 收不到 ⇒ 「看着进去了、状态里其实没有」的假动作。判据在场：注入后那一枚 `AXTextArea` 的 `value=` 里出现哨兵原文（`/tmp/m5e_ax_t1.txt`，292 行，16:13）。
* 驱动配方（全程不 activate）：`front`（`AXFrontmost=true`）→ `focus <textarea 序号>` → `type <文本>` → `wpress <发送钮序号>`；`key right` 把焦点交给节点、`key return` 开抽屉。
* 载体：默认 filter 的 release 那具 **57599**（15:24:23 起，就是 40.9 换回来的那一件）——**本轮没有为取证钉过 filter，也没起 `/Applications` 那具 10-20 旧产物**。
* 这具面的一枚**边界**（不当现成读法用）：RTT 副标题不进 AX 树——`value=<NN>ms` 那一形在 v3 与 scan 两帧里各 **0** 命中 ⇒ 抽屉标题/节点副标题上的毫秒数只能从手机 CDP 那侧取，桌面这一侧取不到。本节判据不需要它。

### 41.2 「并历史」桌面半截：判**成立**（三枚 LAN 面的名字进了同一条流）

* 三枚**只在局域网面**发过的哨兵名（`m4i-u104-lan.txt`、`m4i-u104b.txt`、`m4i-l26b.txt`）在合并节点的会话流里**各 1 枚**（`grep -cF`，base 16:09:13 / fold2 16:10:04 / v3 16:23:10 三帧各 1）；同一谓词在 15:47 / 15:49 那两帧（`m5e_ax_drawer.txt`、`m5e_ax_scan.txt`，各 272 行）里**各 0**——那两帧取在合并落地之前，两次都真，见 41.6。
* 行数：272 → **287** = **+15** = 三行 LAN 文件卡片 × 每行 5 条（正文 / 大小 / `另存到…` / 时间 / `删除`）。拆开复量：逐值**唯一**集合差列出 **8** 个新串（三枚文件名 + 两枚新出现的大小串 `17 B`/`9 B` + 三枚时间），另 **7** 行是旧串复用所以不进唯一差（`另存到…` +3、`title=删除` +3、`value=20 B` +1）——8 + 7 = 15，与行数差**对上**。**反向差集空** ⇒ 合并没有打掉任何原有行。
* **活对照**（每个 0 命中都得配的那一条）：同族、两帧都在场的我自己那枚 `m4i-l26.txt` = **1**（base 与 scan 各 1）⇒ 取法与匹配面都活着，那三枚在旧帧的 0 不是读坏了。
* **负对照两枚**（凭空造的名字，一枚改末节、一枚改整名）在 base 与 v3 里全 **0** ⇒ 「命中 1」不是通配漏出来的。
* **桌面那一向的 U147 顺带读到**：`AXStaticText value=华为手机`（径向节点那枚纯标签）在七帧里各 **1** 枚、帧内没有任何 `lan-*` 串（`grep -cE 'lan-[0-9a-zA-Z]+'` 七帧全 0）。**但这一格不能只读「1 枚」**——LAN 节点的标签取的是 `disp`，与圈子那枚同名，所以「并掉了」和「只有一枚节点」在计数上同形（41.5①）。成立的是**这一对**：环上 1 枚 **且** 局域网面的历史行确实在同一条流里（本条前四拍）。

### 41.3 「发送走圈子面」：桌面半截 + 对端半截都判**成立**（三件独立读数互咬）

* 桌面 outbox（16:16 副本 `/tmp/m5e_deskopdb2`）：最新一行 `dev-1 | text | delivered`，正文 = 本轮现造的哨兵 `m5e-fold-d1`；按 `target_hostname` 前缀分组**只剩 `dev-*` 一族、共 19 行**、`lan-*` **0** ⇒ 从合并节点发出去的那一发**没走局域网面**（正是 M5d 裁决要的「发送走圈子面」）。
* 桌面 AX 面同一发画的是 `已送达`：v3 里 `value=已送达` **5**（base 4）、`title=删除` **79**（base 78）、`value=今天 16:13` **0 → 1**，合计 +4 行 = 287 → **291**（与 41.2 的行数差同一条线）。
* 手机 inbox（16:15 副本 `/tmp/m5e_phonedb`，`data.sqlite`/`-wal`/`-shm` 三份一起取）：最新一行 `from dev-2 | text | read=1`，正文同一枚哨兵；`from` 分组 `dev-2` **4** + `dev-3` **1** = 5 行（40.6 那帧的「inbox 4 行」是 15:03 的旧值，多出的正是本轮这一发）、`lan-*` **0**。⇒ 到达与平面归因两头对齐：**桌面记的是圈子面出站、手机记的是圈子面入站**。
* 手机 CDP 现读（`visibilityState=visible`）：`.dev-node` **1 枚**、label 是桌面那具载体名、`.drawer-switch` value = `dev-2`、`.bubble` 命中哨兵 **1 枚** class `bubble in`、`chip` 与 `.who` 都 **null** ⇒ 与读码一致（chip 只在 `dir !== 'in'` 画、`.who` 只在 `state.active === ALL` 画，[crates/app/ui/src/Conversation.vue:99-136](../../crates/app/ui/src/Conversation.vue)）——对端 UI 也认这一发是**从圈子面进来的收件**。

### 41.4 两条发现腿今晚实测**穿得住**；全局腿仍是 M5c-B 那一形

* 一次性探针 `/tmp/m5e_ping.py`（**不是产品代码**，自己造一帧 Ping 打三条腿；16:22:20 复跑，落盘 `/tmp/m5e_ping_recheck.txt`）：`unicast`（手机在热点侧的网关 :7444）replies **1**；`bcast`（同网段定向广播 .255）replies **1**；两帧 pong 的 **`chost` 格都非空**（值 = 手机圈子面那个 `dev-1`）；`global`（`255.255.255.255`）→ `send error [Errno 49] Can't assign requested address`、replies **0**。⇒ 合并的那把键今晚在真线上到得了。
* Errno 49 = **M5c-B 那一形在 macOS 上重现**：默认路由是 `utun4`，全局腿注定发不出；定向腿按接口算、与默认路由无关 ⇒ 非致命。与 §36.6② / 40.9 登记的那个「两具副本各 1 枚 `局域网广播 ping 未成`」的不一致是同一条，本节**不结它**（动它 = 换网络，先问）。
* **这具探针喂不进 app，也就不算节本的夹具**：脚本源端口是临时端口，app 的 socket 绑在 7444 ⇒ 回帧回到脚本自己。所以桌面上的发现**不是脚本造的**，是两具 app 互相来的（探针只是替 app 往线上多发了**一帧同 host 的 Ping**，手机侧那一行因此只被刷新、没有新设备）。哪一具先动，默认 filter 下读不出来（`局域网广播 ping 未成` 只在发送侧打 debug，接收侧不打印源；[crates/app/src/lan/discovery.rs](../../crates/app/src/lan/discovery.rs)）⇒ **两可，不裁决**。
* 两枚陈旧读数（**不影响本节判据**：合并的键是 `chost`，不是好友表）：手机 `lan.json` 好友表 **1** 条、里面那枚 ip 是**昨日值**、与今晚桌面在热点侧的地址不同 ⇒ 好友单播腿今晚打的是旧地址；桌面 `lan.json` 好友表 **0** 条。
* **准备过但一次没用**的夹具：`/tmp/m5e_pong.py`（本打算伪造一帧 pong 灌进 `127.0.0.1:7444` 来自己造合并前提）。现读显示合并在两具 app 自己往来下已经活了 ⇒ 这个脚本**一次没执行**，如实记着；本节的判据里没有任何注入态夹具。

### 41.5 三条判读坑（各带本轮撞上的读数）

1. **节点数不是「局域网面有没有设备」的读数**。[crates/app/ui/src/Scene.vue:158](../../crates/app/ui/src/Scene.vue) 那句 `mergedLan` 跳过被并掉的一格 ⇒ **1 枚既可能是「一台局域网设备都没有」、也可能是「并掉了」**，两形同数；何况 LAN 节点标签取 `disp`、与圈子那枚同名。上一档正是拿「1 枚」当**不可判**的半截理由，那是把「无」与「并」读反。规矩：这一格只能读会话流里的历史行本身（41.2），要带节点计数就必须同时给出「局域网面确实有一台」的那一拍。
2. **`AXPress` 回 `0` ≠ `scan()` 已经回**。`scan()` = `ping_all()` → `sleep(scan_wait)` → 收口出界（[crates/app/src/lan/discovery.rs](../../crates/app/src/lan/discovery.rs)）⇒ 按下扫描钮那一瞬间读到的必然是旧面。本轮那三枚 0 命中就是这么来的（不是取法坏、也不是合并没做）。规矩：**动作之后等一轮收口再读**，并且拿同帧必然在场的串当活对照（41.2）。
3. **空串骗过行数判据**（§「bash 门与门读数的坑」那一族的又一形）：`grep -oE 'lan-…' | sort -u` 得**空**，`echo "$x" | wc -l` 回 **1** ⇒ 差点把「屏幕上一枚局域网号都没有」写成「有 1 枚」。存在性用 `grep -c` 或 `[ -s ]`，别拿空串的行数当计数。

### 41.6 旧读数不推翻（原句保留）

15:47 / 15:49 那两帧（272 行、三枚各 0）与 16:09 之后那三帧（287 / 287 / 291、三枚各 1）**两次都真**，差在合并落地的时点、不在读法。本节的更正对象只有一句话：「桌面这一格**永远**读不到」——错在「永远」，不错在「当时读到 0」。三处就地更正分别落在 40.2（径向节点不进 AX 树）、40.6（桌面 DOM 结构性读不到）、40.9（下一档那句「仍是结构性欠的」），原句一字未动。

### 41.7 仍欠的两截（登记不判）

* 手机侧 `lan-*` **收件 0 行**（16:15 副本现读，inbox / outbox 两张表都查）⇒「两个面各有历史」这个前提在手机这具载体上不成立，**「并历史」在手机侧仍无内容**；手机只有 1 枚节点，按 41.5① 那不是任何一方向的证据。要判它得**换一对夹具**（手机与另一台只走局域网、不同圈的设备），或先让手机攒下一发 LAN 面入站。
* LAN 一对一发送的**唯一 UI 出口**仍是合并后拿不到的那条动作条（40.7①）⇒「造一发不经圈子面的 LAN 历史」在本对机器上仍做不到。本节判的是 **M5d 的裁决本身**（并历史 + 发送走圈子面），不是局域网面的独立发送腿。

### 41.8 此刻 / 卫生 / 门 / 下一档

**此刻（16:23–17:3x 现读）**：桌面 **57599** 一具在跑（默认 filter、15:24:23 起、无第二具）；`adb forward tcp:9222` **仍挂着**、手机 WebView `visibilityState=visible`；`/Applications/oschat.app`（10-20 旧产物）没起。前景：驱动过程中把 oschat 带到过前景，收口时前台是这个会话所在的宿主（`lsappinfo front` 现读），**没特意换回**——要复跑 §37 / §39 那副「前景 / 背景」A/B 的人先取前景，别让这具残留当读数。落盘：`/tmp/m5e_ax.swift`、`/tmp/m5e_ax`、`/tmp/m5e_ax_{drawer,scan,base,fold2,t0,t1,t2,v3}.txt`、`/tmp/m5e_ping.py`、`/tmp/m5e_ping_recheck.txt`、`/tmp/m5e_phone_{read,scan,invoke,hit}.mjs`、`/tmp/m5e_phonedb/`、`/tmp/m5e_deskopdb2/`、未使用夹具 `/tmp/m5e_pong.py`。
**卫生**：档内不写设备序列号、局域网私有 IP（好友表那条只写「昨日值、与今晚不同」，一个字节没抄）、`lan-…` 完整号（只写 `lan-*` 这一族）、`meta_json` / `blob_path` / `device_token` / 匹配码原文、devtools 的 pid；正文只抄**我自己造的哨兵**（`m4i-*`、`m5e-fold-d1`），用户消息一条没读没打印；AX 全程 `AXFrontmost` / `AXPress` / `AXFocused` / 真键注入，**没有** `m4i_click` 那类会 activate 的探针、**没有** System Events；手机侧只用 CDP 读，没有点用户的东西。
**门**：本档只动台账 ⇒ 不复量门。
**下一档**：41.7 那两截（换一对只走局域网、不同圈的设备；或给 LAN 面留一个不依赖动作条的出口）；**文件臂那一格**（40.4 只判了文本臂，`share ack tail` 与那三笔闸内 Ack 都要一发**文件**才跑得到）；`write-timeout` 写那一腿（落它 = 又一次重编）；没变的那几条照旧（U105 半截、U137、「有声」、#352 那只眼睛、39.5 节流要不要露到界面）。

## 42. 文件臂**失败出口**那三笔终结 Ack 搬出闸内：40.4 登记的那条边界就地结掉；这一形静态判据结构上看不见，判据只能落成行为测试 · 2026-10-23 18:0x–18:2x

### 42.0 本节判了什么、没判什么

* 判的是**源码 + 测试面**那一格：40.4 结尾登记「`receive_file` 的失败出口那三笔 Ack 仍写在闸内」——这个形状在代码里已不成立，并由一条新行为测试钉住复发点。
* **没判载体**：五步门的第 ⑤ 步只编译、不重打包 ⇒ 修法**未进产物**。18:2x 现读跑着的仍只有 release 那具 **57599**（`lstart Fri Oct 23 15:24:23`、`pgrep -fl oschat` 只回这一条），里面那三笔还是 68b4d9d 的闸内形状。⇒ `share ack tail` 那一格与「文件臂真机那一格」照旧**未判**，41.8 下一档那句一字不改。
* **本档的重编额度（按产物类型各一次）还没动用**——这一形要进产物就用它；但载体那一格同时欠一台接上的手机与一次「先问」的换载体，两样都不在本节手里。
* **没结 40.5**：本轮动的是「格子什么时候还」，不是「那笔写为什么会挂」。40.5 原句（含「本节不许被读成『write-timeout 修了』」）一字未动。

### 42.1 取证面：给桩加一条报告通道——挂起那帧 Ack 的内容原本无处可读

判据要读的是「那 8 笔挂住的写**确实是失败 Ack、且 token 对得上哪一形**」。缺这一步，「第 9 条没撞 busy」也可能由 8 笔挂住的**别的**写造成，判据落不到失败出口本身。而挂起 = `Poll::Pending` 且**不注册 waker**，字节永远出不了本机 ⇒ 线上没有第二个地方留下终结原因（release 载体 `RUST_LOG=` 空、stderr `/dev/null` 那具面帮不上——那是载体，不是这条回环测试）。

* 加一路 `tokio::sync::mpsc::UnboundedSender<Option<ShareMsg>>`：桩在 park **之前**把这帧 `serde_json::from_slice` 后发回测试体。接线：[crates/osshare/tests/server.rs:907](../../crates/osshare/tests/server.rs) 字段、:921-923 park 分支、:942 / :969 / :998（`Switched.reason_rx`）、:1022-1023 建、:1040 出界。**只挂在 accept 侧 writer，产品代码没为测试开过口子。**
* 判红口径四条，全部 panic，不许当静默跳过：超时没报回 :1247、通道已关 :1248、来的不是 Ack :1257、报回来解析不出 `ShareMsg` :1258（= 那个 `None`）。

### 42.2 RED → GREEN，加两次证伪（判据自己得能红）

* **RED**（落码前那一发，本档内取、mtime 已不可 pin）：新用例在第 9 条握手处判红——`assert_eq!(err, None)` 得 `left: Some(Busy)`，耗时 **0.06 s** 而不是 10 s：格子还卡在闸内，闸一（同 id busy）直接回绝。这正是要治的形状。
* **GREEN**（18:2x 现读，逐条 `--exact` 单跑）：`stalled_failure_acks_do_not_hold_transfer_permits` **1 passed / 0.05 s**；同组两兄弟 `stalled_file_ack_…` **0.11 s**、`stalled_text_ack_…` **0.04 s**，`stalled_handshake_reject_…` 在整组里绿（`tests/server.rs` 24 项 **0 失败**、0.91 s）。
* 用例锚点：[crates/osshare/tests/server.rs:1196](../../crates/osshare/tests/server.rs) 函数、:1197 `CAP = MAX_CONCURRENT_TRANSFERS`、:1198 `switched_node("srv-permit-filefail", 1)`、:1202-1231 三形按 `i % 3` 造满 CAP、:1232 `wait_parked`、:1233-1237 入库 **0** 判据、:1243-1270 八帧内容核对 + token 多重集、:1272-1281 第 9 条探针（闸**全程开着**——`skip=1` 放行的是每条连接自己的第一帧、历史无关，先关闸再探会留 race：那 8 笔放行的同时格子自己还回来了，第 9 条可能假绿）。
* **证伪①**：把 server.rs:677 那枚 ack token 从 `SendClosed` 翻成 `Checksum` ⇒ tests:1267 判红，`left` = **8 枚 `checksum`**、`right` = `checksum`×5 + `send-closed`×3（三形各占 3 / 3 / 2 笔，:1262-1263 写明）。⇒ 多重集那条真在数 token。
* **证伪②**：把调用方 `Err(f)` 臂的 `drop(permit)`（server.rs:484）搬到那笔 ack 写（:486）之后 ⇒ tests:1276 判红回 `Some(Busy)`。⇒ busy 那条真在测格子什么时候还。
* 两发的临时改动都已还原；还原后 18:2x 复量：`cargo test -p osshare` **120 passed / 0 failed**、`cargo clippy --workspace --all-targets` warning+error **0** 条。

### 42.3 落码形状：`Err` 自己带「该不该回 Ack」的判据

* [crates/osshare/src/server.rs:745-754](../../crates/osshare/src/server.rs) 新增 `struct FileFailure { err: ShareError, ack: Option<ShareToken> }` + `impl From<ShareError>`（ack 一律 `None`）。**有了这条 `From`，`receive_file` 里原先那些 `.map_err(|e| ShareError::io(…))?` 站点一行没动**——只有六处显式 `return Err(…)` 需要表态：:649（tmp 前缀短 → `None`）、:660-663（超声明总长 → `Some(Checksum)`）、:676-679（中期错序帧 → `Some(SendClosed)`）、:684-686（干净 EOF、对端已收不到 → `None`）、:695-701（全量校验失配 → `Some(Checksum)`）、:716（落盘 IO 错 → `None`）。
* `receive_file` 签名 :603-614 去掉写半、返回 `Result<(i64, String, bool), FileFailure>`；调用方 `Err(f)` 臂 :482-492 的次序 = **warn（:483）→ `drop(permit)`（:487）→ 尽力而为的 ack（:489）→ `return`（:491）**，与文本臂、文件臂末帧同一条纪律。写失败不再上抛、也不换日志级别：终端原因永远是那个协议 token。
* 未走的几条（先否后落，不是失败）：park 时丢掉客户端读半 ⇒ 挂起的写会以 BrokenPipe 醒来、原先那个 `.await?` 反而**放掉**格子，判据假绿；`parking_lot` 不在依赖树；信号量没有 `try_acquire` / `available_permits` 这类访问器；为「超声明总长」新增一枚 `ShareToken` 要动 spec §9 + error.rs 文案表 + `outbox::classify_token` + 三处测试清单——本轮判的是格子不是文案，不付这笔代价。

### 42.4 两处就地更正（原句留在 git 里，本节只改注释与台账指针）

* 模块头 [crates/osshare/src/server.rs:27-31](../../crates/osshare/src/server.rs)：§40 登记那条边界改写成「§40 登记、§42 结掉」的过去式，写清原先为什么必须等 `handle_stream` 收到 `Err` 才还格子，并注明这三笔都在协议异常路径上——不是 39.5 实测那一波（正常收件 + 对端不收字节）会走到的分支。
* 同段 finding 1 的**假话半句**（:36-37）：原句读起来像「所有失败路径都不补写」，但 :679 那一形（来了位置不对的帧）流仍可写、必须回一帧终结 Ack。已就地补成「只关流——但来了一个**位置不对的帧**是另一回事，那时流仍可写，回一帧终结 Ack。」
* 文档口径复量（不新改）：:596-601 那五行合读不假——:597 说的是**处置结果**（删 tmp + 回 `checksum`），:598-601 紧接着写明落笔位置与「签名里因此没有写半」。
* 台账侧：40.4 那条边界句句尾插了一段【§42 结掉】，原句一字未动、不加行。

### 42.5 门读数（本节落码 ⇒ 门要复量）

`bash scripts/m5/lan_e2e.sh` **exit 0**、末行「M5 LAN_E2E PASS: 五步全绿」（log :1135），落盘 `/tmp/m5f_lan_e2e.log`（mtime 18:15）：

* ① `cargo test --workspace`：`test result: ok.` 行 **38** 条、passed **加总 373**、failed **0**（本次用 awk 逐行加总复量，没抄上一档的数）。
* ② `node --test`：`ℹ tests 392` / `ℹ pass 392` / `ℹ fail 0`（log :1036-1039）。③ vite build：`index-*.js 123.85 kB`、`index-*.css 16.19 kB`。④ `GZIP_TOTAL=47315` < 204800 ⇒ `UI BUDGET PASS`（log :1065-1066）。⑤ release 构建（`custom-protocol`）：`Compiling osshare`（log :1131）→ `Finished release profile … in 3m 30s`（:1133）——**⑤ 是编译门，不重打包**，见 42.0 第二条。
* 门跑完之后只剩一条**纯注释**改动（:27 与 :675 的段号 §41→§42，行为无关）。改后 18:2x 复量：osshare **120 passed / 0 failed**、workspace clippy `--all-targets` **0** 条。
* 没跑 `cargo fmt --all`：仓里几十个文件本来就不是 rustfmt 形状，`--all` 会重排全仓、把自家门判红（坑单那条）。

### 42.6 此刻 / 卫生 / 门 / 下一档

**此刻（18:2x 现读）**：桌面一具 **57599**（默认 filter、15:24:23 起，`pgrep -fl oschat` 只回这一条）——本节**没起第二具、也没停这一具**（换载体 = 先问那一类，本轮没发生）；`adb devices -l` 的「List of devices attached」下面 **0 行** ⇒ 没有设备接上，载体面读不了；`/Applications/oschat.app`（10-20 旧产物）没起。工作树：`crates/osshare/src/server.rs` **782** 行、`crates/osshare/tests/server.rs` **1351** 行，`git diff --stat` = **182 insertions / 30 deletions**（HEAD `eb0d8b3`）。
**卫生**：本节没有新的设备/网络读数要挡——桩里的 id 全是测试自造标签（`pf*`、`ff*`、`srv-permit-*`），内容是 `i % 251` 造的 4096 B 伪随机字节；一个真实 share uuid、一枚 IP、一个圈子名、一条正文都没进档，`device_token` / `meta_json` / 匹配码一列没碰；没用 System Events、没有会 activate 的点击探针。落盘：`/tmp/m5f_lan_e2e.log`；证伪两发的临时备份 `/tmp/m5f_server.keep` 已在还原后删除。
**门**：本节落码 ⇒ 门读数在 42.5，**不是**「只动台账」。
**下一档**：① 用本档**未动用**的重编额度把这一形带进产物（按产物类型各一次：桌面 `.app` / debug APK / release APK），之后才有 `share ack tail` 与文件臂真机那一格可判【§43 结掉这一格。两半成因要记正：`share ack tail` 是 WARN、旧产物里就有这枚串，挡住它的是本小节「此刻」那具载体的 stderr=`/dev/null` ⇒ **进产物靠重编、有面靠 stderr**，见 43.0/43.1】；② `write-timeout` 那笔写本身仍未结（40.5 原句不动；候选仍是「Ack 走一条不等完成信号的写」或把 `WRITE_TIMEOUT` 与 keep-alive 语义拆开——落它 = 又一次重编）【收口后又探了一腿：根因今天取不到，登记不修，见 42.7】；③ 41.7 那两截照旧（换一对只走局域网、不同圈的设备；或给 LAN 面留一个不依赖动作条的出口）；④ 没变的那几条照旧（U105 半截、U137、「有声」、#352 那只眼睛、39.5 节流要不要露到界面）。

### 42.7 收口后又探了一腿：`write-timeout` 那笔写的根因今天**取不到**，登记不修（本节不改任何代码）

* **来源面先收窄一格**：那 11 枚 `share error write-timeout` 出自 [crates/osshare/src/error.rs:24](../../crates/osshare/src/error.rs) 的 `ShareError::token` 构造点，而 token 为 `WriteTimeout` 只有两条生产来源——`send_msg` 的超时臂（[crates/osshare/src/wire.rs:57-59](../../crates/osshare/src/wire.rs)，detail `frame write timed out`）与 `ShareError::osnet` 的 `Timeout` 臂（error.rs:35）；后者全仓生产调用点**唯一** = 客户端 dial 的 `map_err`（[crates/osshare/src/client.rs:197](../../crates/osshare/src/client.rs)，`grep -rn "ShareError::osnet" crates --include=*.rs | grep -v tests` 只回这两处）。⇒ 40.5 那批与 commit 1:1 的偏移只能是**收件侧那帧 Ack 的写**，不是发端拨号。
* **「对端根本不收」在协议读码面不成立**：客户端两条臂都 await 那帧 Ack（client.rs:224 / :229 / :253，`read_ack` 定义 :299-300、走 `to.idle` = `IDLE_TIMEOUT` 30 s，wire.rs:9）。⇒ 桌面那笔小写挂满 10 s 的期间，对面是有一个**活着且在等的读**的。挂点在协议之下，三种可能分不开：Android 把套接字冻住 / 覆盖网背压 / 发端那个读比这 10 s 更晚才被调度。
* **代价口径复量，别把它读成「防丢信」**：`is_terminal` 只圈三枚（[crates/osshare/src/outbox.rs:108-110](../../crates/osshare/src/outbox.rs)）⇒ `WriteTimeout` / `SendClosed` 都走 `Exec::Retry`、退避 `BACKOFF_BASE_SECS = 30`（outbox.rs:27）⇒ 收件已落库、发端仍绕一圈重发（靠 `already_had` 去重）。39.4 那批 +30.666 / +32.665 s 就是同一条腿。⇒ 修它的收益 = 发端那一格少等约 40 s，不是「消息会丢」。
* **分开三种可能要的是同帧对齐**：发送侧 `read_ack` 的**返回时刻** + 桌面那笔 Ack 写的结果 + 当时手机的前台/冻结态。今天 `adb devices -l` **0 台**（42.6 现读）⇒ 取不到。⇒ **登记不修**（不是 PASS、不是 FAIL），也不拿猜测去换一次重编；40.5 与 42.6 那两条原句一字不动。**【§43 取到了：手机接回 USB、换载体当场授权，那三件在同两发上凑齐 ⇒ 上面三种可能里「Android 冻住套接字」与「发端那个读比这 10 s 更晚才被调度」两条被读数排除，第三条换了形状（不是字节挤不出去，是那笔 flush 等不到让自己出队的 ACK 处理，落点在上游 `poll_flush`）；「登记不修」这句照旧成立，见 §43.3–43.5。】**

## 43. M5g：§42 那一形**进了产物**、载体第一次带 stderr 出口 ⇒ **文件臂真机那一格判成立**（`share ack tail` 首次现读、库 80→82 / file 9→10）；42.7 要的**同帧取证三件全取到**，那三种可能里两条被读数排除、落点钉到上游 `poll_flush` 的「等对端 ACK 把自己出队」语义——**登记不修** · 2026-10-24 08:39–09:0x

### 43.0 本节判了什么、没判什么

* **判成立 = 文件臂那一格**：手机→桌面一发文件把成功尾整条走完（commit → publish → 还格子 → 那帧末 Ack → :501 那枚 WARN），库里有行，发端 chip 已送达。
* **判成立 = 42.7 那三件取证**：手机接回 USB、换载体当场授权 ⇒ 发送侧 `read_ack` 的返回时刻（上界）、桌面那笔 Ack 写的结果、当时手机的前台态在同一发上凑齐（43.3）。
* **没判 §42 那一形**（最要紧的一条限界，别把本节读成「§42 在真机上复验过」）：§42 动的是文件臂**失败出口**那三笔终结 Ack 的位置（超声明总长 / 位置不对的帧 / 全量校验失配）。本轮三条形**一条都没走到**——载体 stderr 16 行里 `share transfer`（[crates/osshare/src/server.rs:480](../../crates/osshare/src/server.rs)）**0 枚**；同谓词的活对照 = 同一份 stderr、同一级别档、成功尾 :498 那枚 **1 命中** ⇒ 那枚 0 是「没走到那三支」，不是「面坏了」。那一形的判据仍旧只有 §42.2 那条行为测试。
* **`share ack tail` 首次现读的成因要记正**：它是 **WARN**，旧产物（上一节现读那具 57599）里这枚串就在。挡住它的从来不是产物形状，是 42.6 现读那具载体的 **stderr=`/dev/null`**。⇒ 42.6① 那句「…之后才有 `share ack tail` 与文件臂真机那一格可判」两半成因不同：**进产物靠重编，有面靠 stderr**（指针已插在 42.6① 那一句里）。
* **不修**：本节把 42.7 那三种可能收窄成一种落点，`write-timeout` 这一腿仍未结；40.5 / 42.6② / 42.7 原句一字不动。再往下分要**又一次重编**（43.5 末段），而本档桌面那一型唯一一次合法重编已经花在 §42 那一形上。
* 两套钟要分清：`fmt` 那串是 **UTC**（带 µs）、`ps`/`open` 那侧是**本地 CST=UTC+8**。下面 43.1–43.4 的时间戳一律按原始面写，不做换算；只有 43.3 那一处跨钟换算显式写出偏移。

### 43.1 重编那一发与载体两替（读数）

* **门自带的产物读数**：`bash scripts/m4/desktop_bundle.sh` → `/tmp/m5g_bundle.log`（379 行）末行「**M4g DESKTOP BUNDLE GATE PASS: 六步全绿**」。链路：`Compiling easytier v2.7.0 (…tag=v2.7.0#8b7f1f01)` → `Compiling osnet` → `Compiling osshare v0.2.0` → `Compiling app v0.2.0` ⇒ §42 那批源码在这发里**真进了编译单元**（不是只过 ⑤ 的编译门）→ `Finished release profile [optimized] in 4m 37s` → `Bundling oschat.app` → `Signing with identity "-"`（两处 `replacing existing signature`）→ `Finished 1 bundle … (30.83 MiB)`。
* 产物结构⑤/⑥各一行「载体指纹：锚点「对方拒绝接收」=1 本批「文件在传输途中损坏」=1」、`Info.plist entries=18`、`flags=0x2(adhoc)`、`Format=app bundle with Mach-O thin (arm64)`；dmg 那一腿 13M。二进制 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat` **32,150,112 B**、mtime `Oct 24 08:39:43 2026`、`shasum -a 256` 前缀 **c189a524829dbea5**。
* **这一发不带 §42 的新字符串**（§42 改的是 `drop(permit)` 与 Ack 的**先后**，不是文案）⇒ ⑤/⑥ 那枚载体指纹**帮不上这一形的忙**；证明它进产物的只有上面那行 `Compiling osshare` 加下面「跑着的就是这一发」那一段。
* **换载体（两替，都是当场授权那一类）**：旧 **57599**（默认 filter、stderr 无出口，上一节现读的那具）→ 新 **7332**（`lstart Sat Oct 24 08:43:15 2026`）。身份 = 同一枚 sha 前缀 c189a524829dbea5 加同一体积（产物 ↔ 跑着的那枚对得上，不是 10-20 那具 `/Applications/oschat.app` 旧产物）；env 现读带 `RUST_LOG=warn,osnet=debug,osshare=debug,app=debug,easytier=off,easytier_core=off,easytier_proto=off`（= §35.2 那枚 `capture_spec()` 串整串，不是裸 `debug`）；stderr→`/tmp/m5g-app.err`。
* **DEBUG 面非空转**（这具载体值不值得起，由这条判）：同一份 stderr 里两枚 `share inbox commit`（:585，**只在 debug 档出**）都在 ⇒ 级别钉对了；`事件出界 inbox:new` 两枚、`roster changed → v8`、`链路建立 dev-1` 各成一行。

### 43.2 文件臂那一格（手机→桌面，圈子面；`/tmp/m5g-app.err` 全文 16 行）

| 发 | commit（:585，DEBUG） | 那笔 Ack 写的结果（error.rs:24，DEBUG） | 偏移 | 成功尾 WARN（:501） |
| --- | --- | --- | --- | --- |
| 文本 | 00:44:26.730997Z `kind=text from=dev-1 size=9` | 00:44:36.731892Z `share error write-timeout: frame write timed out` | **+10.000895 s** | **无**（0 枚） |
| 文件 | 00:45:06.072636Z `kind=file from=dev-1 size=21` | 00:45:16.075400Z 同一串 | **+10.002764 s** | 00:45:16.075467Z `share ack tail`，比超时行**晚 67 µs** |

* **文本那行为什么没有 WARN = 代码面读数，不是缺面**：文本臂把 ack 错误**丢弃**（[crates/osshare/src/server.rs:390](../../crates/osshare/src/server.rs) `let _ = self.ack(…)`），文件臂成功尾 match 了它并 warn（同文件 :496-498）。⇒ 同一谓词两行结果不同、且不同之处源码解释得起来——这就是「一枚 0 命中要配同谓词活对照」那条口径在本节的用法。
* **入库复量**（只读 SQL，两枚快照 `/tmp/m5g_base` → `/tmp/m5g_after`）：`inbox` **80 → 82**（+2 = 上面那两发）、`kind='file'` **9 → 10**（+1 = 文件那一发）。
* **手机侧那一枚 chip**：`/tmp/m5g_poll1.log` **441 行**、页内 200 ms 步长；前三枚 `{"none":true}`（那张卡片还不存在），第四枚起 `chipClass="chip delivered"` / `chipText="已送达"` 一直到样本尾——**438 枚连续、跨 94.159 s（手机自己那枚钟）、无回退**；441 枚里 `vis:"hidden"` **1 枚**，其余全 `visible`。
* **为什么 chip 就是一个网络读数**（不是文案面）：`delivered` 只可能来自 `classify_report` 的 `rep.ok`（[crates/osshare/src/outbox.rs:568-574](../../crates/osshare/src/outbox.rs)，`rep.ok` 在 :569、调用点 :465），而 `Report` **只有一个构造器** `acked`，它的 `ok` 直接取自那帧 Ack（[crates/osshare/src/client.rs:141-150](../../crates/osshare/src/client.rs)，`ok: a.ok` 在 :144）；三处调用（:226 / :231 / :254，文件臂那一枚 = :254）各自都紧跟一帧 `read_ack`（文件臂 :253，定义 :299）。⇒ 「手机画了已送达」= 「那帧末 Ack 到发端了、且被解析成 ok」。
* **判**：文件臂那一格**成立**。`Err(f)` 臂那三步（warn :483 → `drop(permit)` :487 → 尽力而为的 ack :489 → `return` :491）本轮**没有一发走到**（见 43.0 第三条）。

### 43.3 42.7 要的「同帧对齐」：三件都在，两条可能当场被排除

42.7 写明要分开那三种可能需要：**发送侧 `read_ack` 的返回时刻** + **桌面那笔 Ack 写的结果** + **当时手机的前台/冻结态**。三件读数：

* **钟差**（跨钟换算唯一依赖它）：手机页面钟 vs mac 钟，测量窗三枚 **−1406 / −1408 / −1408 ms**；收口复量 `node /tmp/m5g_offset.mjs 6` 六枚 **−1429 … −1436 ms**；09:1x 第三次跑六枚 **−1411 … −1415 ms**（RTT 3–7 ms，同一次 CDP 往返前后各取一枚 mac 读数）。⇒ 三次跑横跨 −1406 … −1436，这枚会漂，所以下面只用它定数量级，**结论不靠它定**。
* **`read_ack` 返回时刻（上界）**：chip 第一次被读到 = 手机钟 00:45:04.741 ⇒ 折 mac 钟 ≈ 00:45:06.15，即桌面 commit 之后 **约 +0.08 s**（取三次跑的极端钟差：−1406 ⇒ +74 ms、−1436 ⇒ +104 ms）。且这一枚是**上界**：卡片第一次出现就已经是已送达（前面只有 `{"none":true}` 三枚，复量核对 idx 0/1/2），采样步长 200 ms ⇒ 真值落在 [commit, commit+约 0.1 s]。
* **手机前台态**：同一枚 poll 每行都带 `document.visibilityState`，441 枚里 **440 枚 visible**、1 枚 hidden；那 1 枚 hidden 复量落在 idx 1 = 卡片出现**之前**的 `none` 行 ⇒ **delivered 那 438 枚全 visible**，这一发不是冻在后台。

⇒ 42.7 那三种可能的下场：

1. **Android 把套接字冻住**：字节在 +0.1 s 内就到了发端手里、并被应用读走，手机这一发又在前台 ⇒ 它**不是必要成因**；43.4 又在两台 mac 之间复现同一形状 ⇒ 与 Android 无关。**作为唯一成因：排除。**
2. **发端那个读比这 10 s 更晚才被调度**：与上面那个 +0.1 s 上界直接矛盾（差约 99 倍）。**排除。**
3. **覆盖网背压**：还剩它，但**形状要改写**——不是「字节挤不出去」（字节 100% 出去了、还被对面读走了），是**那笔写的完成信号永远等不到**（43.5）。
4. 顺带结掉 42.7 那条代价口径的一处**过强**：它写「代价 = 发端 `Exec::Retry` + 30 s 退避、不是丢信」。这只适用于**发端自己那条写腿**超时的那些发（39.4 那批 +30.666 / +32.665 s）。本轮这三条读数是**收件侧**那帧 Ack 的写超时，而发端在 +0.1 s 就读到了 Ack ⇒ chip 已送达、**没有 Retry 痕迹**。⇒ 这条腿的实际代价是：**每收一发挂住一个 handler 任务整个 `WRITE_TIMEOUT`** + **成功路径上一枚看起来像失败的 WARN**；格子不受影响（那正是 §39.5/§42 买到的东西【出处就地记正：还这一格的是 §40 的 `68b4d9d`「尾帧 Ack 不再占传输格子」，**不是** §42——§42（`5b6b7c6`）还的是 `Err(f)` 那三笔**失败出口**。这一格两层都已有钉据，不必再补：行为面 = [crates/osshare/tests/server.rs:1144](../../crates/osshare/tests/server.rs) `stalled_file_ack_does_not_hold_a_transfer_permit`（doc :1138-1142 写明测的就是「文件臂的末帧」= 活干完之后那一帧；`CAP = MAX_CONCURRENT_TRANSFERS` = **8**（[crates/osshare/src/wire.rs:12](../../crates/osshare/src/wire.rs)），八格末帧全挂起时入库已是 8、第 9 条 `err == None`），真载体同形 = §40.4 / §40.5 那十发（commit 跨度 = 超时跨度 = **3.071 s**、busy **0** 命中）。⇒ 「真载体文件臂 burst」这一格**登记不跑**，理由不是代价、是判据落不到：压满 8 格要让 >8 笔末帧 Ack 在同一个 `WRITE_TIMEOUT = 10 s` 窗里同时挂起，而 UI 驱动的文件发端做不到那个并发——43.2 同一谓词两发的 commit 相隔 **39.342 s**（00:44:26.730997 → 00:45:06.072636），文本臂能靠 CDP ~0.34 s 一发做到、文件臂要走附件→DocumentsUI→发送整条链；等走到第 9 笔，前 8 笔的超时各自早已结掉、格子自己回去了 ⇒ 修法前后同形，跑了也不判别】）。42.7 原句一字不动，收窄记在这里。

### 43.4 判别实验：把对端换成 mac（`/tmp/m5g_diff.sh`，一次性）

同一张 easytier 叠加网、同一份 osshare 代码、两具 `osctl serve`（A=dev-1 发、B=dev-2 收）。**两个刻意的口径**：① 写超时用**生产默认 10 s**（不注 `OSSHARE_WRITE_TIMEOUT_MS`）⇒ 与 m2 harness 那对 `2000/2000`（[scripts/m2/integration_local.sh:116](../../scripts/m2/integration_local.sh) `SERVE_ENV`）分开，那条门从来照不到 10 s 这一形；② `RUST_LOG` = 35.2 那枚串 ⇒ 两枚 DEBUG 与那枚 WARN 都读得到。

* 发送端（`/tmp/m5g_diff/send.out`）：`RESULT … dev-2 delivered 0 - 4096` ⇒ **那帧 Ack 到发端了**（与手机侧同一判据）。
* 接收端 B（`serve_b.err` 第 3–5 行）：commit 00:53:31.712564Z `kind=file from=dev-1 size=4096` → write-timeout 00:53:41.714389Z（**+10.001825 s**）→ `share ack tail` WARN 再 **+41 µs**。
* ⇒ **对端类型不是变量**：手机文本 +10.000895 s、手机文件 +10.002764 s、mac↔mac +10.001825 s 三条独立采样，加上 39.4 那批 14 枚全落 10.0008–10.0022 s 带内 ⇒ 「定长 = `WRITE_TIMEOUT`（[crates/osshare/src/wire.rs:8](../../crates/osshare/src/wire.rs)）」这一条在本档又被钉了三次。
* 42.7 的假设①（Android 特有）在这里被同一份代码、不同对端复现直接否掉；`osctl serve` 与桌面载体不撞端口这件事也有读数：叠加网把分享端口隧道掉了，本机 `lsof -iTCP:7443/7442 -sTCP:LISTEN` 空。

### 43.5 落点钉到上游两行（读码，不是猜）

`send_msg` 那 10 s 包的是整条 `encode_frame`（[crates/osshare/src/wire.rs:47-59](../../crates/osshare/src/wire.rs)，超时臂 detail `frame write timed out`）；`encode_frame` = 写 5 B 头（[crates/osshare-proto/src/lib.rs:203](../../crates/osshare-proto/src/lib.rs)）→ 写 payload（:204）→ **`w.flush().await`（:205）**。写半在叠加网上是 `tokio::io::split` 出来的（[crates/osnet/src/transport.rs:44-46](../../crates/osnet/src/transport.rs)，**没有 BufWriter**），底下就是 tokio_smoltcp 那枚 `TcpStream`。上游两行（钉版 = Cargo.lock 里 `tag=v2.7.0#8b7f1f0196…`，checkout 现读 `~/.cargo/git/checkouts/easytier-af9fb4bbe1f7758c/8b7f1f0`）：

* `easytier-core/src/gateway/smoltcp/tokio_smoltcp/socket.rs:188` 的 `poll_flush`：`send_queue()==0`（:193-194）才 `Poll::Ready(Ok(()))`，否则 `register_send_waker` + `Pending`（:196-197）；同文件 `poll_write`（:171-187）里 `reactor.notify()` 只有 :182 一处、且紧跟在 `send_slice`（:181）之后，队列满时走 :185-186 注册 waker 后 `Pending`。⇒ 我们的 `flush()` 等的**不是**「字节交给网卡」，是**这一帧被对端 ACK、tx_buffer 因此出队到 0**。
* smoltcp 0.14（workspace lock 里 `name = "smoltcp"` **1 枚**、0.14.0、两处引用）`src/socket/tcp.rs`：常规唤醒点是收到 ACK 后 `self.tx_buffer.dequeue_allocated(ack_len)`（:2084）紧跟的那枚 `self.tx_waker.wake()`（:2088）；另三处（:933 状态重置、:1430 `set_state`、:2852 `Closed`）都是**状态改变**顺带叫醒，不是「队列空了」。
* ⇒ **机制表述（有读数支持的最小版本）**：那帧 Ack 的字节出去了、也被对端应用读走了，但**本端那笔 flush 没等到能让自己出队的那次 ACK 处理**，于是 `tokio::time::timeout` 把整条 `WRITE_TIMEOUT` 烧完、走 `ShareToken::WriteTimeout` 的构造点（error.rs:24，DEBUG）打那行。这解释了三件事同时成立：字节到得了、chip 已送达、那行超时照样在 +10.00 s。
* **还分不开的一格（本节不下结论）**：那一枚 ACK 是**没回到本端 smoltcp**（叠加网丢了？被对端在 close 之前压住？），还是**回来了但没被 dispatch 到这条 socket**。要分开就得在超时那一刻把 `send_queue()` 与 socket state 打到 stderr ⇒ 那是**又一次重编**。【§44 记正：代价不止一次重编，那枚数我们这侧取不到、要上游 fork；同处指针已插在 43.6①。另：§44.2 用纯读码排掉了「flush 永远醒不过来是接线错」这一族——`register_send_waker` 存的正是 ACK 出队时唤醒的那枚 `tx_waker`。】⇒ 按「一档一次合法重编（按产物类型）」与「不拿猜测换重编」两条：**登记不修**，把这一格连同上面那句「再往下分的唯一配方」留给下一档。

### 43.6 此刻 / 卫生 / 门 / 下一档

**此刻（09:0x 现读、09:12 逐项复量）**：桌面跑的是**默认 filter 那一具**——pid **27937**、`lstart Sat Oct 24 08:59:53 2026`、同一枚产物字节（32,150,112 B / c189a524829dbea5）；`ps eww` 现读 `RUST_LOG=` 键 **0 条**、stderr 无出口；`m5e_ax wins 27937` = `windows=1`、`title=oschat` `role=AXWindow`；网络面：UDP `:7444` + TCP `:7445`、`:50856` 两枚 LISTEN + 两枚到 `:443` 的 ESTABLISHED（**地址与端口号背后的 IP 一律不入档**）。09:0x 那趟还读到一枚到 `:11010` 的 ESTABLISHED、09:1x 复量时它已不在，两枚 `:443` 的本地临时端口也换了——**这格只作「载体活着、叠加网在连」的旁证，不据它下任何判**；本节全部判定都不依赖这一行。⇒ 上一节欠的那件（35/36 系列口径里的「换回默认 filter 载体」）在这里结掉：测量窗用完就换回，沿用「允许换桌面载体」那一句同类授权、同一档内。**没做**的：`/Applications/oschat.app`（10-20 旧产物）没起、换装位置没动（38.9 那类「先问」项）。手机仍接在 USB 上、CDP 面在（`/json` 回 1 枚 page，09:12 复量）；差分实验起的那几具进程（hub / intro-svc / 两具 `osctl serve`）由脚本的 EXIT 腿收掉，09:12 现读 `pgrep -fl "osctl|intro-svc|hub"` 回 **0 条**（这枚 0 的活对照 = 同一批进程确实起过——43.4 引的 `serve_b.err` 第 3–5 行与 `send.out` 就是它们 00:53 那趟写出来的）。
**卫生**：本节入档的只有**形状与时刻**。没入档：设备序列号与型号、圈子名（那三枚 `roster poll failed(1)` DEBUG 行的 URL 里带圈子路径，`/tmp/m5g-app.err` 与 `/tmp/m5g_diff/` 原文都不进仓）、share uuid 原文（43.2/43.4 只说「同一枚」）、局域网与公网 IP、消息正文与 `meta_json`、匹配码、`device_token`、devtools pid；广播腿启动那行 `No route to host (os error 65)` 只登记「有这一行」，地址不抄。没用 System Events；点击只有页面内 `click()` 与 AX `AXPress`，没有会 `activate` 的探针。落盘全在 /tmp（非仓内）：`m5g-app.out|err`、`m5g_poll1.log`、`m5g_base/`、`m5g_after/`、`m5g_diff/`、`m5g_diff.sh`、`m5g_*.mjs`、`m5g_bundle.log`、`m5g_ax_final.txt`。
**门**：本节**只动台账**（没有一行代码改动）⇒ 按口径不复量门；43.1 那串读数是 `desktop_bundle.sh` 自带的产物门，不是本节的门复量。
**下一档**：① `write-timeout` 这一腿按 §43.5 收口成「**flush 等对端 ACK 把自己出队，本端没等到**」；要再往下分就那一发——超时时刻把 `send_queue()`/socket state 打到 stderr（判据 = 一具载体、一次重编、分两形）【**§44 否掉这一句的代价口径**：`send_queue()` 在我们这一侧**根本取不到**——vendored tokio_smoltcp 的 `TcpStream` 零状态访问器（同文件 `send_queue` 全文 **1** 枚 = :193 那处判据本身），`DataPlaneTcpStream.stream` 是 `pub(super)`，交到我们手里只剩 `Box<dyn AsyncWrite>` ⇒ 要那一枚数 = **上游 fork + 换 tag pin**（`crates/osnet/Cargo.toml:7` 是 `tag = "v2.7.0"` 的 git 依赖，还有 M4s-A 那枚漂移门），不是「一具载体、一次重编」。⇒ 后半句「**先拿到那一形再动**」在代价上不再成立：那一形等不起；下一档的真实候选见 §44.3】。修法候选照旧两条（Ack 走一条不等完成信号的写 / 把 `WRITE_TIMEOUT` 与 keep-alive 语义拆开），但**先拿到那一形再动**，别拿第二次猜测换第二次重编。② §42 那三笔**失败出口**在真机上仍一条形状没被走到 ⇒ 要么造一发夹具（截断声明长度 / 改 sha / 塞错序帧），要么承认它只能由 §42.2 那条行为测试钉住并就此登记。③ **LAN 面的判别（叠加网 vs 直连）结构性取不到**：M5d 合并后手机的动作条只发圈子面（40.3 那句裁决），没有独立的 LAN 发送出口 ⇒ 与 41.7 那两截同一个拦路，本节不另开配方。④ 没变的那几条照旧（U105 半截、U137、「有声」那一格、#352 那只眼睛、39.5 节要不要露到界面）。【**§44 里有两条不再「照旧」**：**U137** 的前置复量本档现跑完了（44.5 ⇒ 上游末位仍旧 v2.7.0、就是我们钉的那枚 ⇒ 没有新 tag 也就没有可判的格，继续**环境阻塞 ≠PASS ≠FAIL**）；**「有声」那一格**的**机制半截**由读码结掉（44.4 ⇒ macOS 那一支从第一跳就没请求声音：`platform.rs:144-147` 只有 summary/body，UN 后端 `maybe_sound(None)` 不设 `setSound` ⇒ 累计 `hasSound: false` 23/23 是代码面必然后果，不是节流；另读出一件要交给产品的事——Android 消息渠道 `IMPORTANCE_DEFAULT`（默认带声）与桌面这一支的「从不请求声音」口径本就不一致）。那一格**仍不结**：欠的还是产品口径。其余三条（U105、#352 那只眼睛、39.5 要不要露到界面）照旧。】【**§45 把这四条结成了裁决**：① 不落码（45.1，44.3 那六条改面转登记）；②「有声」定为 omission、本节已落码（45.2，动的是源码 ⇒ 「欠产品口径」换成「欠产物」）；③ 39.5 **不露界面**（45.3，压制面不可读 ⇒ 写了只能写成猜）；④ U105 **欠用户一次登录**、#352 换到 AX 面留下一档与 sound 判据同车跑（45.4）。】

## 44. M5h：下一档那枚探针的**可达性预检**——`send_queue()` 在我们这侧取不到（那一形要的是上游 fork，不是一次重编）；waker 接线由读码排掉一族可能；于是便宜候选换成「末帧 Ack 不等 flush」，它的安全边界正对着 A9 那枚 60.46 s；**同档另两格各自独立结掉半截**——「有声」那一格的机制面（44.4：桌面臂从第一步就没请求声音，两臂口径本就不一致）与 U137 的前置复量（44.5：现跑单源命令，上游仍旧 v2.7.0 ⇒ 继续环境阻塞）· 2026-10-24 09:2x–09:3x（读码 + 只读命令，不碰载体）【**本节实结三格**：44.4「有声」、44.5 U137、以及 §40.7 line 4969 那句「两枚的方向没读」——第三格**就地结在原来那一行**（答案就是那一行自己的取证面边界，不另起小节），44.0 第 4 条给索引；时间头顺推到 09:5x，仍不碰载体。】

### 44.0 本节判了什么、没判什么

* **判（改代价，不改判）**：43.6① 与 43.5 末段把「超时那一刻打出 `send_queue()`/socket state」记成「一具载体、一次重编」——**记错了一档**：这枚数从 osnet/osshare 一点都够不着，要它得改上游。指针就地插在两句原句里，两句一字未删。
* **判（排除一族）**：那笔 flush 挂在 Pending **不是**「注册的和被唤醒的不是同一枚 waker」这种接线错（44.2）⇒ 剩下的解释只有「`send_queue()` 真的持续非零」。
* **判（半截，44.4）**：38.11 第 3 条挂着的那句「`notify_copy` 那批文案与 `["badge","sound","alert"]` 的关系本节没读」——关系读完了：**本仓没有任何声明面**，而 `hasSound: false` 23/23 是 macOS 那一支**从不请求声音**的必然后果，不是节流、不是环境阻塞。**「有声」这一格本身仍旧不结**（欠产品口径），且新读出一件要交给产品的事：**桌面臂与 Android 消息渠道的口径本就不一致**。
* **判（复量，44.5）**：U137 的前置那一发现跑（本仓自己的只读单源命令）⇒ 上游 tag 列表末位**仍是 v2.7.0**、就是我们钉的那枚 ⇒ **没有可判的格**，U137 继续记**环境阻塞（≠PASS ≠FAIL）**。这一格按 §32.1 口径每轮现跑，本节没有引用旧读数。
* **判（读码，就地登记在 §40.7 line 4969，不另起小节——答案就是那一行自己的取证面边界）**：那句「两枚的**方向没读**」结成因：不是漏读，是**三具面都不承载它**——日志面（`emit_event` 成功支只打事件名，[crates/app/src/supervisor.rs:299](../../crates/app/src/supervisor.rs)）、DOM 面（并上的那格在 [crates/app/ui/src/Scene.vue:158](../../crates/app/ui/src/Scene.vue) 就 `continue`，局域网那位的 `online` 不进 DOM；且 `withGlobalTauri` 为 false ⇒ CDP 也调不到 `lan_peers` 快照）、成因面（`LanEvent::Device` 六个发出点把「上线 / 落线 / 改好友旗标」并成同一行）。同时核对：合并判据不欠它（`lanToCircle` 不看 online，[crates/app/ui/src/state.js:347-359](../../crates/app/ui/src/state.js)）⇒ **U147 那一格不受影响**，本档 §40.7 的判定照旧。
* **没判**：`write-timeout` 那两形（ACK 没回到本端 smoltcp / 回来了没被 dispatch 到这条 socket）谁胜——本节只钉「分开它们要花什么」，**不改判、不落码、不重编**。42.7 / 43.5 那两句原句照旧。
* **本节全程读码**：没起停进程、没碰手机、没换载体 ⇒ 43.6 那串「此刻」（27937、默认 filter、stderr 无出口、CDP 1 枚 page）不被本节改变，也不在这里复量（复量归下一档开档那一发）。【**44.5 补一句边界**：那一格不是纯读码——跑了本仓自带的只读检查腿（`git ls-remote` 取上游 tag + 它自带的 `cargo test -p osnet --test dep_pin`），但仍然**不起停载体、不碰手机** ⇒ 上面那句对载体面照旧成立；`cargo test` 只编译 osnet 那一个测试目标，跑完 `git status --porcelain` **空** ⇒ 这条 check 腿确实不改树。【**44.3 预检提交之后就地更正这半句的边界**：为判「这一档还有没有可跑的载体」现跑了 `adb devices -l` 与 `ps -eo pid,etime,command`——`adb devices` 是**碰了 USB/adb 面**的（它会把 adb server 起起来），所以「没碰手机」只对 §44 前半截成立，对本档最后一发不成立。读数：adb **1 台**（对比 42.6 那发现读的 **0** 台）、桌面载体 **27937** 仍在（etime **01:05:39**，跑着的那枚 = `target/release/bundle/macos/` 里 10-24 **08:39:43** 那份产物 ⇒ §43 换上去的那枚，没起停）、`/Applications/oschat.app` 仍是 **10-20 08:15:57** 那份旧产物、没起。**不改判**：本轮没有任何格靠「adb 台数」解锁（42.7 那三种可能已在 §43 被读数排除、再往下分靠的是上游 fork 不是手机；文件臂 burst 那一格登记不跑的理由是判据落不到、与台数无关；41.7① 要的是**第二台**只走局域网的设备，1 台仍然不够）⇒ 只是载体面「此刻」的台数已变，完整复量照旧留给下一档开档那一发。】

### 44.1 `send_queue()` 的可达性：三道墙，一格都够不着（钉版 = `Cargo.lock` 里 `tag=v2.7.0#8b7f1f01` 那枚 checkout）

* **vendored tokio_smoltcp 的 `TcpStream` 零状态访问器**：`gateway/smoltcp/tokio_smoltcp/socket.rs` 全文 `send_queue` **1** 枚，就是 `poll_flush` 里 :193 那处判据本身；同文件 `pub fn` 只有 `poll_accept`(:48)、`local_addr`(:65/:134/:327)、`poll_connected`(:137)、`poll_send_to`(:245)、`poll_recv_from`(:272)、`poll_recv_from_limited`(:297)。`socket.send_queue()` 是拿 `reactor.get_socket::<tcp::Socket>(*self.handle)`（:189）在函数体内部取的，`reactor`/`handle` 两个字段都不出界。
* **墙①**：`DataPlaneTcpStream.stream` 是 `pub(super)`（`gateway/dataplane/tcp.rs:27-28`）⇒ easytier 的 gateway 模块之外连那个 box 都摸不到。
* **墙②**：`type DataPlaneTcpIo = Box<dyn TcpProxyStream>`（`gateway/dataplane/mod.rs:177`）。
* **墙③**：`pub trait TcpProxyStream: AsyncRead + AsyncWrite + Unpin + Send {}` 是**空标记 trait**、靠 blanket impl 兑现（`gateway/proxy/traits.rs:74-76`）⇒ 这层除了读写没有任何可问的面。
* 我们这侧收下的就是 `BoxedWrite = Box<dyn tokio::io::AsyncWrite + Unpin + Send>`（[crates/osnet/src/transport.rs:11-12](../../crates/osnet/src/transport.rs)、:44-47 `split_stream`）⇒ **要 `send_queue()` 只能改上游**：依赖是 tag 钉死的 git dep（[crates/osnet/Cargo.toml:7](../../crates/osnet/Cargo.toml)），换 fork 还得过 M4s-A 的漂移门（`crates/osnet/tests/dep_pin.rs`）。
* 顺带把 43.5 那条链的另一头由推论升成读数：`connect_smoltcp_tcp`（`gateway/dataplane/mod.rs:647`）把 `smoltcp_net.tcp_connect(...)` 的结果**裸** `Box::new(stream)`（:690）装进 `DataPlaneTcpStream`，`DataPlaneTcpStream::poll_flush`（`gateway/dataplane/tcp.rs:140-147`）在委托前只做两道 generation 检查（`ensure_open` + `write_closed.poll`，都不制造 Ready）⇒ 我们的 `flush()` 底下确实就是 tokio_smoltcp 那枚 `poll_flush`（socket.rs:188-198）。同目录 `BufWriter` **0 枚**、活对照 = 同一 grep 形状在同目录找得到 `Box::new` **23** 枚 ⇒ 「写路上没有缓冲层」不是 grep 瞎了。

### 44.2 排掉一族：flush 醒不过来不是 waker 接错线

* tokio_smoltcp 在 `poll_flush` 走 :196 `socket.register_send_waker(cx.waker())` 后返回 Pending（:197）；上游 smoltcp 0.14（workspace lock `name = "smoltcp"` **1** 枚、0.14.0）里 `pub fn register_send_waker` 存进的是 `self.tx_waker`（`src/socket/tcp.rs:725-726`），而收到 ACK 出队后叫醒的正是同一枚 `tx_waker`（:2084 `dequeue_allocated` → :2088 `tx_waker.wake()`，两处都在 `TcpSocket::process`（:1585 起）里 `ack_len > 0` 那一段 :2076-2088）。字段面只有两枚 registration：`rx_waker` :549、`tx_waker` :551 ⇒ **注册点与唤醒点同一枚**，没有「写侧等 recv waker」这类错位。
* ⇒ 于是 43.5 那条机制表述又被顶实一格：那笔 flush 会挂满 `WRITE_TIMEOUT`，只可能是 `send_queue()` 在那 10 s 里**真的没回到 0**；「软件接线漏了一记唤醒」这一族不用再去买探针了。这一条是纯读码排除，不依赖载体。

### 44.3 下一档的真实候选（便宜那一条）与它的安全边界

* 探针那一形等不起（44.1）⇒ 候选里只要**我们这侧一次重编**的那条上位：**末帧 Ack 不等 flush**。机制上 44.1/44.2 已经把「flush 等的不是交给网卡」钉死：`poll_write` 在 `send_slice`（socket.rs:181）之后 :182 `reactor.notify()` 就把这条 socket 交给了 reactor（`reactor.rs:460-465` 那枚 `notify_one`，注释明写「keep one permit… `notify_waiters()` would lose that edge」）；:205 那次 `flush()` 只是**等回执把自己出队**，字节早在 tx_buffer 里。
* 「不 flush 就可能没发出去」这一担心被 A9 那枚实测反向挡住：[crates/osnet/tests/dataplane.rs:55-66](../../crates/osnet/tests/dataplane.rs) 记的是两半全释放后上游 **无 Drop close** ⇒ 对端 FIN 无人应答、`poll_shutdown` 卡满内部重传超时、**实测 60.46 s**。同一件事本节在类型面复量：vendored `tokio_smoltcp` 目录 `impl.*Drop` 只命中 **4** 枚（`socket_allocator.rs:118 SocketHandle`、`reactor.rs:471 Reactor`、`mod.rs:186 Net`、`socket.rs:70 TcpListener`），**没有 `TcpStream`** ⇒ 我们把手松开后那条 smoltcp socket 自己还会跑几十秒，不是立刻蒸发。
* **但本节不落码也不改判**：这条要不要做、和 43.6① 那条「把 `WRITE_TIMEOUT` 与 keep-alive 语义拆开」怎么二选一，是**下一档的裁决**；落它 = 一次合法重编（本档桌面那型已花在 §42 那一形上）+ 换载体那一类当场授权。下一档开档时要一并尊重：不 flush 之后 `share ack tail` 那枚 WARN 的取证面会跟着变（它现在就是「那笔写挂满 10 s」的唯一现场证据，43.2 那张表靠它）。

**44.3 的预检（本节第 4 项：只读、不判格、不落码）**——把「落它要花什么」读成六条可核对的改面，下一档开档时不必重新摸索：【本档门与自审：只动台账 ⇒ 只跑 `archive_hygiene` **5 passed / 0 failed**；块本身 `git diff --numstat` **9 增 / 0 删**、`wc -l` **5283**、新增行含竖线 **0** 枚、三枚相对链接（`wire.rs` / `server.rs` / `osshare-proto/src/lib.rs`）`test -f` 全在位。块内每一处行号与函数名在落笔后逐条现量，抓到初稿四处不准并就地改掉：① `encode_frame` 三腿是 **:203-205** 不是 :202-205，`send_msg` 是 **:47-62**（timeout 在 :53）不是 :47-60，`ack()` 是 **:543-551** 不是 :543-550；② fake transport 的 `impl Listener` 三枚在 **:651/:791/:946**（import :599），初稿写「:595 起」是把 :587-595 那段 Task 13 finding C 头注当成了代码；③ 握手拒绝那一支的函数名是 **`reject()`（:512）**，初稿写的 `terminate_with` 全仓 grep **0** 命中、是我编的（活对照：`grep -rn terminate_with crates/` = 0，`grep -n "async fn reject"` = :512 一枚）；④ 初稿说「既有门用的是委托 inner 的 flush ⇒ 判据要新造」，读桩后才看清：三枚桩（`SecondAckStall` :618-643 / `FirstAckStall` :764-783 / `AckStallSwitch` :910-935）钉的全是**写腿**、`poll_flush` 三处（:637/:777/:929）一律委托 inner，所以现成骨架离这一修只差换一条腿。】

* **flush 不在 osshare 这一层**：`send_msg` 把 `osshare_proto::encode_frame` **整个**裹进同一枚 `tokio::time::timeout(to, …)`（[crates/osshare/src/wire.rs:47-62](../../crates/osshare/src/wire.rs)，`timeout` 那一行是 :53），而 `encode_frame` 的三腿是 `write_all(head)` → `write_all(payload)` → `w.flush()`（[crates/osshare-proto/src/lib.rs:203-205](../../crates/osshare-proto/src/lib.rs)）⇒ 今天的 `WriteTimeout` 一个 token 里混着「字节挤不出去」与「排空等不到」两腿；**「末帧不等 flush」要么给 osshare-proto 加一枚不 flush 的编码出口，要么在 osshare 侧把 flush 拆出来单独处置 ⇒ 改面跨两个 crate**，不是 server.rs 一行。
* **改点单一、波及十三处**：唯一写出末帧 Ack 的函数是 `ack()`（[crates/osshare/src/server.rs:540-548](../../crates/osshare/src/server.rs)，`send_msg` 在 :547），`grep "self.ack("` = **13** 枚调用点 ⇒ 一处改、十三处同形变。其中**握手拒绝那一支不是末帧**：`reject()` 先 `ack`（:510）再发 `Bye`（:514）⇒ 不 flush 之后 Bye 仍排在同一 tx buffer 后面（顺序不乱），但「`Ok` = 已排空」这层语义在那一支上会没掉，判据要按「最后一帧」与「还要续写」分开给。
* **两处 A9 纪律注释与这一修正面冲突**（落码档同批改，注释不进产物 ⇒ 改掉即做完）：[crates/osshare/src/server.rs:3-4](../../crates/osshare/src/server.rs)「最后一个 Ack 写完后才 drop 写半；全程不调用 `shutdown()`」与 [crates/osshare/src/wire.rs:3-4](../../crates/osshare/src/wire.rs)「写半持有到最后一帧 flush 完成」。
* **这一形有本地 RED 判据可造、骨架已经在场（预检最有用的一条读数；初稿写成「既有门用的是委托 inner 的 flush ⇒ 判据要新造」，读码后更正：现成桩已经把末帧 Ack 的「写腿」钉死，只差换一条腿）**：`crates/osshare/tests/server.rs` 自己搭 fake transport（imports `use osnet::transport::{BoxedListener, Listener}` :599，三枚 `#[async_trait] impl Listener` :651/:791/:946），写半桩有三枚——`SecondAckStall`（结构 :612、impl :618-643，认 `{"type":"ack"` 前缀 :628、第二帧 `return Poll::Pending` :631，:609-611 的 `stalled` 自证旗标专防假绿）、`FirstAckStall`（:759 / :764-783，第一帧）、`AckStallSwitch`（:901 / :910-935，闸可控、挂起那瞬把帧内容报回测试体）⇒ **三枚钉的全是写腿**：三处 `poll_flush`（:637/:777/:929）一律委托 inner 立返。于是「排空等不到」那一形离线只差把挂起点从 `poll_write` 挪进 `poll_flush`，落码前先跑红；反过来这一修改动的正是 flush 那条腿 ⇒ 现有四枚 `stalled_*` 门（:1074/:1114/:1144/:1196）改前后同形，不会替这一修把关。
* **取证面的替换要先定**：修法落地后 `share ack tail` 那枚 WARN 不再可能打出（没有可挂的腿），于是 43.2 那张接收侧表（+10.000895 / +10.002764 / +10.001825 三条独立采样）与 §40.4/§40.5 那十发的「commit 跨度 = 超时跨度 = 3.071 s」同形都**失去现场证据**；下一档要么换一枚明确的 DEBUG（如「末帧 Ack 不排空」），要么承认此后这一腿不可取证——**别到落码时才顺手删掉那条 WARN**。
* **收益口径按 43.3④ 收窄后的那句复量**：这一修买的是「**每收一发少挂住一个 handler 任务整个 `WRITE_TIMEOUT`** + **少一枚看起来像失败的 WARN**」，**不是**省发端 `Exec::Retry` 的 30 s 退避；传输格子本来就不欠它（§40 的 `68b4d9d` 与 §42 的 `5b6b7c6` 两层各有钉据）⇒ 判它值不值一次重编时，别把 39.4 那批发端退避算进收益。

### 44.4 「有声」那一格的**机制半截**由读码结掉：桌面那一支从第一跳就没请求声音，两臂口径本就不一致

38.11 第 3 条（line 4836）挂着的那句「立判据前先问产品口径（`notify_copy` 那批文案与 `["badge","sound","alert"]` 的关系本节没读）」，39.8（line 4919）原样续挂——**那半截关系本节读完了**，读完的结论是：那枚数组跟本仓**没有任何声明关系**，而 39.8 记的累计 23/23 `hasSound: false`（不是本节复量的，是旧读数）不是节流、是代码面的必然后果。**但这一格不结**（判与不判的边界在末段）。

* **macOS 那一支的码路（五跳，每跳现读，零重编）**：[crates/app/src/platform.rs:144-147](../../crates/app/src/platform.rs) 只调 `summary` / `body` / `show_async`，`sound` 相关一句没有 ⇒ `notify_rust::Notification::new()` 就是 `Notification::default()`（`notify-rust-4.18.2/src/notification.rs:123-124`），macOS 那具 `default()`（`:591` 起，`#[cfg(target_os = "macos")]`）里 `sound_name: Default::default()`（`:600`）= **None** ⇒ UN 后端 `impl From<&Notification> for mac_usernotifications::Notification`（`src/macos/unusernotifications.rs:225`）只组四格 `title/message/maybe_subtitle/maybe_sound`（`:228-231`）、`badge` 在该文件 **0** 枚 ⇒ `maybe_sound(None)` 走「不设」那一支（`mac-usernotifications-0.3.1/src/notification.rs:125-128`；该 crate 自己的测试 `:311-315` 钉的正是「Some 才设、None 跳过」）⇒ `:208-209` 那句 `content.setSound(...)` 在 `if let Some(sound)` 里，**从不执行**；badge 同形（`:235-236` 的 `setBadge` 也在 `if let Some(count)` 里，字段注释 `:49` 「`0` clears the badge」⇒ 我们连 0 都没发过）。
* **0 命中的活对照**（这条纪律在本节的用法）：`grep -rn "sound" crates/app/src` = **0** 枚，同一形状换谓词 `grep -rn "notify_copy" crates/app/src` = **5** 枚（desktop.rs:75/621/623/629/631）⇒ 是「没有这一面」，不是 grep 瞎了。
* **于是那枚数组该怎么读**：`Presenting <record> as banner (["badge","sound","alert"])` 是 **usernoted 侧对这条 record 呈现权限的描述**，不是我们请求的回声——全仓 `grep -rn '"badge"' crates/app` = **2** 枚，都在 [crates/app/ui/src/Scene.vue:348](../../crates/app/ui/src/Scene.vue) 与 :396 的**未读角标** span（CSS 类名，与通知无关）；`crates/app/capabilities/` 目录只有 `default.json` **1** 个文件、其中 `notification`（忽略大小写）**0** 枚；`crates/app/ui/src` 与 capabilities 里 `plugin-notification` **0** 枚 ⇒ **前端一条通知都不发**，文案与呈现标志之间在本仓没有连接点。⇒ §38.11 那句「关系没读」现在有答案：**没有声明面可谈**。
* **两臂口径本就不一致（本节新读数，之前只被当「Android 已判」用）**：Android 消息腿 [crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt:71-72](../../crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt) 建的渠道是 **`IMPORTANCE_DEFAULT`** + `lockscreenVisibility=PRIVATE`、`setSound` **0** 处 ⇒ 默认档自带系统提示音；同文件 `notifyMessage`（:121 起）那具 builder 只有 icon/title/text/visibility/autoCancel/contentIntent（`baseBuilder()` 在 :298-300 绑这条渠道，`@Suppress("DEPRECATION")` 是因为 minSdk 24 要分支）。常驻那枚 `KeepAliveService.kt:61` 是 **`IMPORTANCE_LOW`**，行内注释明写「不响、不弹 heads-up（spec §9 观感那条）」⇒ **那一支不响是设计**。**全仓 kotlin 里 `IMPORTANCE_` 只有这 2 枚**；同一谓词不加 `--include='*.kt'` 还命中 `app/build/intermediates/dex/…/classes.dex` 那枚二进制 ⇒ 「源码 0 处 `setSound`」是**我们没调用**，不是 API 不存在。
* **限界三条**（别把本节读成「有声那格判了 FAIL」）：① NC 那行 `Not playing sound … hasSound: false` 里 `hasSound` 读的是 Apple 侧哪个字段，本机不可读——本节只证「我们的 content 从没设过 sound」，两者相符是**预测成立**，不是同面互证。② macOS delegate 那一支 `willPresentNotification` 答的是 `Banner | Sound`（`mac-usernotifications-0.3.1/src/delegate.rs:75-86`，§37.6 已在载体读到 `["sound","banner"]` 的 reply）⇒ 前景**允许**怎么呈现里带了 sound，那与「这条 content 带声音」是两枚不同字段，不许合并读。③ 零重编 ⇒ 这几行形状在**跑着的那具产物里是不是同一份**，本档没有对得上号的读数（43.1 那发 sha 只证明 §42 那批进了产物，与本节这几行没有改动关系）。
* **本格的判**：机制半截**结**——「桌面无声」是 omission，不是节流、不是环境阻塞；「要不要有声」**继续挂产品口径**（39.8 原话「欠的是产品的口径，不是机器侧的读数」照旧成立），且上面那条「两臂不一致」本身就是要产品先表态的一项，不由我替它定。修它（mac 臂加 `.sound_name(...)`）= 一次桌面重编 ⇒ **本节不落码**。】【**§45.2 落的正是这一条腿**：产品口径由用户那句「你评估后处理吧」结为「应当有声」⇒ 当 omission 修掉，`NOTIFY_SOUND` 单源在 platform.rs:129、调用在 :158、两枚新门跑绿（13/13）。本节那句「不由我替它定」在 45 档由授权代它定了；这一格从「欠产品口径」转成**欠产物**（进 `.app` 要一次合法重编 + 换载体，见 45.2 限界②）。】

### 44.5 U137 的前置复量：单源命令现跑两发，上游**仍旧 v2.7.0** ⇒ 没有可判的格、继续环境阻塞

* **跑的正是本仓自己那条单源命令**（§32.1 口径：这一格每轮现跑，不许引用本节）：`bash scripts/m1/upgrade_easytier.sh`（默认 `check` 模式、脚本头写明「只读，可 cron」）→ `/tmp/m5h_depcheck.log`（**41 行**）→ 末行「`✅ check 结束：钉位一致，上游最新 v2.7.0`」。**exit 现读 = 0**（第二发不带管道重定向到 `/tmp/m5h_depcheck2.log` 才取得到——第一发把 stdout 接给 `tee`，`${PIPESTATUS[0]}` 在 zsh 里读回**空**，那是一枚已知坑：`rc=$?` 测的是包装）。**两发各含一次 `git ls-remote`**，不是复用同一份输出。
* **钉位那一组**：本仓 tag **v2.7.0**；根 `Cargo.lock` 与 probe lock 同为 `v2.7.0#8b7f1f01…`（同一枚 rev，两把 lock 现读都在位 ⇒ 这台机构建过 probe）；`EASYTIER_VERSION="2.7.0"`（VPS 那侧 hub 应同版）。
* **上游 tag 列表末 6 枚**：`v2.6.0 v2.6.1 v2.6.2 v2.6.3 v2.6.4 v2.7.0` ⇒ 末位 = 我们钉的那枚，脚本自己回「✓ 我们钉的就是上游最新 tag」。**没有新 tag ⇒ U137 那一格没有可判的对象**，继续记**环境阻塞（≠PASS ≠FAIL）**，与 43.6④ 那条「没变」一致。
* **顺带读到的门**（这一发是 44.5 的取证腿，不是「本节动台账后的代码门复量」——那个口径见 44.6）：`cargo test -p osnet --test dep_pin` = **7 passed / 0 failed**，其中 2 枚是 `should panic` 自检（`manifest_without_anchor_fails_red_instead_of_passing_empty`、`empty_lock_fails_red_instead_of_passing_absence`）⇒ 判红面活着，不是空转。
* **脚本列的散文点名面**（不判红，升级时才要人读一遍是不是假话）：**7** 个文件被点名，含本档自己 ⇒ 真出现新 tag 时，这七行是「先读文档再 apply」的清单，不是可跳过的噪音。

### 44.6 此刻 / 卫生 / 门

**此刻**：本节只有读码与只读 grep（含 `~/.cargo` 两处 checkout 与一处 registry 源），没起停任何进程、没碰手机、没动载体；`date` 现读 09:29 CST 只用来钉本节时间头。载体与手机状态沿用 43.6，未复量。【**44.4/44.5 补**：读码面又扩到 `~/.cargo` 的 `notify-rust-4.18.2`、`mac-usernotifications-0.3.1`、`mac-notification-sys` 与 `crates/app` 的 Rust / Kotlin / vue / capabilities 面；44.5 那两发是本仓自带的**只读**检查腿（`git ls-remote` + 它的 dep_pin 门），`date` 现读 09:34 CST；两发跑完 `git status --porcelain` **空** ⇒ 树未动；仍然没起停载体、没碰手机 ⇒ 43.6 那串「此刻」不被本节改变。】【**第三格（§40.7 line 4969）补**：纯读码 + 只读 grep，覆盖面 `crates/app/src/{supervisor,dto}.rs`、`crates/app/src/lan/{discovery,mod}.rs`、`crates/app/ui/src/{Scene.vue,state.js,main.js}` 与 `crates/app/tauri.conf.json`（含 `gen/android` 那三份生成态配置）；`date` 现读 09:51 CST；没起停进程、没碰手机。】
**卫生**：入档只有形状、行号与计数。没入档：设备序列号/型号、圈子名、局域网与公网 IP、消息正文与 `meta_json`、匹配码、`device_token`、share uuid 原文、devtools pid；grep 里出现的绝对路径是第三方源码 checkout 位置（`~/.cargo/...`），不含凭证。没用 System Events，没有会 `activate` 的点击探针。
**门**：本节**只动台账**（零代码改动）⇒ 按口径不复量代码门；台账在 hygiene 门的扫描面上，落笔后跑那一发：`cargo test -p osnet --test archive_hygiene`（**5 passed / 0 failed**，见本节提交前的现读）。【**分清两发**：44.5 里那枚 `dep_pin` **7 passed / 0 failed** 是 U137 那一格的**取证腿**（脚本自带），不是本节的代码门复量；本节自己的门仍旧只有上面这一发 hygiene。】【**第三格落笔后同一发重跑**：`cargo test -p osnet --test archive_hygiene` = **5 passed / 0 failed**（现读，本节三格全落完之后）⇒ line 4969 那一行新增的只有形状、行号与计数；同批结构核验 `git diff --numstat` = **5 增 / 4 删**（净 +1 = `wc -l` 5273→5274 的差，四处改动里只有 44.0 那条索引是真加行）、新增行含竖线 **0** 枚（这一枚数字在本节被改过两次：把核验句写进本行时那一行自带了我框出来的那个字面分隔符，读到 **1**；把那个字面字符换成汉字「竖线」后复量回 **0** ⇒ 落笔改的就是被数的东西，读数只认末次），七枚相对链接目标 `test -f` 全部在位。】
## 45 四条挂着的格：评估与裁决（用户这一轮把「这四条什么意思，你评估后处理吧」交给我）

缘起：43.6④ 那四条（`write-timeout` 落码、「有声」那一格、39.5 要不要露到界面、U105 半截 + #352 那只眼睛）在 44.0 的下一档索引里被记成「照旧」，44 档把其中两条的**代价**读完了（44.1–44.3、44.4）。本节做的是**裁决**：每条给出「做 / 不做 / 谁做」与它成立到哪一步，其中一条本节动了码。【本节门与自审：本节**动了源码**（两枚文件）⇒ 不复用「只动台账 ⇒ 只跑 hygiene」那一格口径，读同一批源码的门全部现量，读数逐条写在下面各小节里；台账面另加一枚 `archive_hygiene`。块本身核验（现读 10:35 CST）：`git diff --numstat` = **44 增 / 2 删**（净 +42 = `wc -l` 5283→5325 的差；那 2 删不是删话，是 line 5217 与 line 5269 两条原句各被就地续了一枚指针，原句一个字没动）、新增行含竖线 **0** 枚、整节含竖线 **0** 枚 ⇒ 没写坏任何表；块内两枚相对链接目标（platform.rs 与 m4g spec）`test -e` 全在位。**自审**：初稿有 **5** 处引错，全部就地按现读改掉——① 单源行段写成 `:119-131`，实为 `:120-129`（doc 120-127、cfg 128、常量 129）；② 调用点写成 `:159`，实为 `:158`；③ 把台账 line 225 那句「注销/重启」的判据挂到了 spec:152，spec:152 其实是同一格的另一半（plist 命中/消失），两处分工已写回 45.4；④ `default_sound()` 写成 `:112-116`，实为 `notification.rs:113-116`；⑤ 限界① 那份头文件写成 `/System/Library/Frameworks/...`（本机那一份**没有** Headers 目录），实读来自 SDK 那一份、`:29`，crate 侧那句则钉到 `sound.rs:3`。另把 `platform.rs:125` 那对反引号里的转义写法换成汉字「空字符串」（没有门读这一行，改的是给下一个人读的话；单独提交 = `d16e746`），改后**重跑** `cargo test -p app` = 单元 **140 / 0**、`log_filter_hygiene` **5 / 0**、`notify_backend` **13 / 0**、另两目标 0 test（与 45.2 记的逐个同数 ⇒ 那一枚 doc 改动没让任何门漂）。复跑理由：45.2 那批门读数是在这枚注释改动**之前**取的。】

### 45.1 ① `write-timeout` 那一腿：裁决 = **不落码**，44.3 那六条改面转登记

* **买到的只有观感**：收益口径按 43.3④ 收窄后那句（每收一发少挂住一个 handler 任务整个 `WRITE_TIMEOUT` + 少一枚看起来像失败的 WARN），传输格子本来就不欠它（§40 `68b4d9d` 与 §42 `5b6b7c6` 两层各有钉据），发端 30 s 退避更不欠它（44.3 末条）。
* **卖掉的是这一腿唯一的现场证据**：44.3 第 5 条已经把这一点钉死——`share ack tail` 那枚 WARN 落地后不可能再打出（没有可挂的腿），于是 §43.2 那三条独立采样与 §40.4/§40.5 那十发的「commit 跨度 = 超时跨度 = 3.071 s」同形都失去取证面；而**替代取证面现在没有**。
* **且它不会把这一格往前推**：44.1/44.2 已经把「为什么挂」读到 `send_queue()` 在那 10 s 里真的没回到 0，再往下分（ACK 没回本端 smoltcp / 回了没 dispatch 到这条 socket）要的是**上游 fork + 换 tag pin**，不是我们这侧一次重编 ⇒ 落这一刀 = 花一次重编换一枚更干净的日志，然后把同一个未决问题原样留给下一档。
* **裁决**：不落码。**登记不修**照 43.6④ 的口径继续挂着（登记 ≠ PASS ≠ FAIL）；44.3 那六条改面（跨两个 crate、`ack()` 单点 13 处、握手拒绝那一支不是末帧、两处 A9 注释冲突、本地 RED 只差换一条腿、取证面要先定）留在本节，**将来若因别的原因要动 osshare-proto 的 flush 语义，那六条直接可用**，不必重新摸索。这一条判定不依赖载体、不依赖新读数。

### 45.2 ② 「有声」那一格：裁决 = **当漏修**，本节落码（源码面 + 两枚新门）

44.4 末段把这一格判成「机制半截结、要不要有声挂产品口径」，并把「欠产品口径」的那句原样续挂。用户这一轮的「你评估后处理吧」就是那一句要的表态 ⇒ **我定：桌面消息横幅应当有声**。理由不在口味，在 44.4 那条新读数：同一个产品里 Android 的消息渠道是 `IMPORTANCE_DEFAULT` 且从不 `setSound`（吃系统默认提示音），常驻那枚是 `IMPORTANCE_LOW` 且行内注释明写「不响、不弹 heads-up」= **有意不响**；两臂只在消息这一支不一致，而 macOS 那一支的不一致是**从第一跳就没请求**（没人做过「桌面不响」这个决定，注释、spec、门里都没有它的痕迹）⇒ 这是 omission，不是选择题。

* **本机新增读数（Swift 探针，零重编、不起停任何进程）**——44.4 限界① 问的那件事（`hasSound` 读的是 Apple 侧哪个字段）本机仍不可读，但**名字该怎么给**读到了：`+[UNNotificationSound soundNamed:]` 在客户端把字符串**原样**存进 `_toneFileName`，`_toneFileURL` 与 `_toneIdentifier` 全为 **nil** ⇒ 解析不在我们这侧；而 `UNNotificationSound.defaultSound` 那枚的 `_toneFileName` 是 **nil**、不是空串（现读五枚：`default` → nil、`"default"` → default、`"Glass"` → Glass、`"Glass.aiff"` → Glass.aiff、`""` → 空串）。
* **于是那条 crate 常量是陷阱**：`mac-usernotifications-0.3.1/src/sound.rs:7` 的 `DEFAULT = ""` 注释写「/System/Library/Sounds/Basso.aiff」（那批常量的注释是同一段复制的，`BASSO` 那行也写 Basso），而 `Notification::default_sound()`（`notification.rs:113-116`）设的是 `Some("")` ⇒ **`sound_name("")` 不等于默认音**：默认音靠 `_toneFileName = nil` 那枚对象表达，而 `notify-rust` 4.18.2 在**声音这一支**只给了 `sound_name(&str)` 一枚旋钮（`src/notification.rs:222` 只往 `sound_name` 字段里存；到 UN 后端才 `src/macos/unusernotifications.rs:231` 的 `.maybe_sound(n.sound_name.as_deref())`——同一份 checkout 里 `interruption_level` 是另一支、与声无关），够不着 `defaultSound` ⇒ 只能给一个**同名 `.aiff` 真存在的系统音名字**。
* **名字**：`Glass`（`ls /System/Library/Sounds/` 现读 **14** 枚 `.aiff`，`Glass.aiff` 在列）。这一枚由门钉住，不靠口味：见下条第二测。
* **落码**：[crates/app/src/platform.rs:120-129](../../crates/app/src/platform.rs) 加 `NOTIFY_SOUND` 单源（doc 在 :120-127、cfg 在 :128、常量在 :129；含上面两条读数的来源，以及 :125 那句「空字符串就是默认音」的否定），发射臂 `n.body(&body)` 之后加 `n.sound_name(NOTIFY_SOUND);`（现读在 :158）。
* **两枚新门（TDD 红→绿，都在 `crates/app/tests/notify_backend.rs`）**：`the_macos_delivery_requests_a_sound`（判那一支的函数体里 `sound_name(` 恰好 **1** 枚、且用的是 `NOTIFY_SOUND` 单源而不是字面量）与 `the_requested_sound_exists_on_this_machine`（从 `const NOTIFY_SOUND: &str = "…"` 那行**读出同一个名字**，判 `/System/Library/Sounds/<名字>.aiff` 真存在，并明写「空串判红」因为本机探针证了默认音的 `_toneFileName` 是 nil）。RED 现读：**2 failed / 11 passed**，两枚各自的判红话术就是上面那两句（`macOS 发射臂没请求声音` 与 `platform.rs 里没有 const NOTIFY_SOUND: &str = 这一行`），并把当时函数体现读的九行打进消息里 ⇒ 不是锚点找不到、是确实没请求。GREEN 现读：`cargo test -p app --test notify_backend` = **13 passed / 0 failed**（既有 11 枚一枚未动、未复写）。
* **同批复量（本节动了码 ⇒ 读同一份 platform.rs 的门都要现量）**：`cargo test -p app` = 单元 **140 passed / 0 failed**、`log_filter_hygiene` **5 / 0**、`notify_backend` **13 / 0**，另两枚目标 0 test，全绿；`cargo clippy -p app --all-targets` 无诊断输出；`node scripts/m4/desktop_residency_checks.mjs`（十份源码那份调用式，同 `desktop_bundle.sh` 步骤②）`rc=0`、判据 ①–⑱ 逐行照打。`grep -rln "platform.rs" scripts/` = **2** 枚命中（`desktop_bundle.sh`、`desktop_residency_checks.mjs`），前者是重编门、本节不跑。提交 = `13e02bd`。
* **限界三条**（别把本节读成「有声那格判了 PASS」）：① 名字能不能被 `usernoted` 解析成**听得见的声**，本机证不了——Apple 那份头文件（现读路径 `/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/System/Library/Frameworks/UserNotifications.framework/Headers/UNNotificationSound.h`；`/System/Library/Frameworks/` 那份在本机没有 Headers 目录，别照它找）`:29` 只说「sound 必须在 app 的 data container 的 Library/Sounds、或 app group 的 container，container 里找不到才去 app bundle」，crate 那份文档（`mac-usernotifications-0.3.1/src/sound.rs:3`）却说「完整清单去 `/System/Library/Sounds/` 看」，**两说相抵**、且客户端 `_toneFileURL` 为 nil 说明解析确实发生在对面进程里 ⇒ 判据仍在载体（`hasSound` 翻不翻 + 一只耳朵）。② 门跑绿判的是**码里请求了声音**，不是这行在产物里 ⇒ 进产物 = 一次桌面 `.app` 合法重编 + 换载体（停 27937 那一类，先问）。**所以载体上现在去读 `hasSound` 仍旧会是 false**，那是「产物未更新」，不是「修无效」。③ 顺手试的那条 log 面**没拿到读数**：`log show --last 3h --predicate 'process == "usernoted" AND eventMessage CONTAINS[c] "sound"'` = **0 行**，而同窗去掉了 sound 那半截的活对照（`process == "usernoted"`）**也 0 行** ⇒ 本机这一发拿不到任何 usernoted 记录（权限/级别），那枚 0 是**工具面空转**，不构成「无声记录不存在」的证据；§38/§39 那批 `hasSound` 读数来自当时能读到的那发配方，不因此失效。换谓词活对照在这里的用法照旧：没有对照，0 命中不许当结论。
* **44.4 末段那句「本节不落码」就地挂指针**（原句保留，见 line 5269 行末），因为 45.2 落的正是同一条腿。

### 45.3 ③ 39.5 那半截（成串投递被 macOS 通知中心自己节流）要不要露到界面：裁决 = **不露**

* 现场读数在 §39：同一窗 usernoted `Presenting … as banner` **10** 发、NotificationCenter `displaying as banner` **6** 发、入库另数——差值是**系统侧的呈现决策**（合并、压制、锁屏态），不是我们的投递失败。
* 露到界面要的东西我们现在没有：**「这一条被压制了」没有可读面**。UN 那一侧没有回调告诉我们某条 record 没呈现（delegate 只在**前景**那一支被问 `willPresent`，非前景那一支根本不问），`inbox` 表只记「收到过」，NC 那几行是**别的进程的日志**、不是给我们运行时用的 API ⇒ 界面上任何「消息被系统节流了」的话都只能写成一句**猜**，而这一档已经删过好几条猜出来的话。
* 也**改不动**：能碰的旋钮是 `interruption level` / category 那类产品面呈现口径，不是「让 NC 别合并」。
* **裁决**：不露界面，**这一格留在台账当机制读数**（39.5 原样不动），不当界面需求、不进清单。若将来要露，前置条件是**先有一枚可数的压制面**——那条现在不存在。

### 45.4 ④ U105 那半截 + #352 那只眼睛：一条欠用户、一条欠一发最便宜的载体腿

* **U105（下次登录真自启）= 只能用户跑**。要跑的那条判据在台账 **line 225** 那一行原文（「打开自启 → 注销/重启 → 桌面出 `oschat` 进程且 `lsof` 两口在它名下；验完关掉」）；[docs/superpowers/specs/2026-10-19-m4g-desktop-residency-design.md:152](specs/2026-10-19-m4g-desktop-residency-design.md) 是**同一格的另一半**（「设置里打开 → `ls ~/Library/LaunchAgents/oschat.plist` 命中；关掉 → 文件消失」），不含注销那一步——我落本节初稿时把这两处引混了（同一句里把 line 225 的话挂到了 spec:152 上），现按各自原文分工。**注销/重启会杀掉我们正跑着的这一会话** ⇒ agent 没有可代跑的形状。本档已证的两截照旧（plist 已写、`launchctl` 那侧在位），那一格继续记**未判**，且这是本轮四条里**唯一一条我不能自足**的：欠的是用户的一次登录。
* **#352（前景那一发的标题/正文没人眼读过）**：欠的原因在 §39/§40 读过——oslog 把正文打码成 `<private>`，NC 那行 `displaying as banner, body: <private>` 同样读不出内容，所以「有人眼看过这一发的文字」这一格一直没结。**换面找到了，且零重编**：横幅那条窗口归 **NotificationCenter** 进程所有，本机已有的那具 AX 探针 `/tmp/m5e_ax`（源 `/tmp/m5e_ax.swift`，10-23 16:13）能吃任意 pid 的 AX 树（`AXUIElementCreateApplication` + `AXManualAccessibility`），模式里 `wins` / `hier` / `fields` 够读窗口文字，而 `front <pid>` 设的是 **AXFrontmost**、不 `activate` ⇒ 不违反「绝不用 System Events」与「禁用会 activate 的点击探针」那两条。**缺的腿** = 一发**真投递**（手机侧发一条消息进来），它不欠重编、只欠一次手机发送窗。【§46 更正三处：① `/tmp/m5e_ax` 与它的 `.swift` 本机现已不在盘（`ls` 两枚各报 No such file or directory），替代探针本档新建 = `/tmp/m5j_banner`（源 `/tmp/m5j_banner.swift`，11-11 00:35 / 00:36，swiftc rc=0、0 条诊断），用法 `m5j_banner <pid> <wins|hier|fields> [depth]`；② 它**没有** `front` 模式——不设 AXFrontmost 是刻意的，原句那半截按新探针读作废；③「只欠一次手机发送窗」不够：本档实测**屏锁下 AX 文字面系统级全死**（NotificationCenter 自己那具也一样：`AXManualAccessibility` −25205、`AXEnhancedUserInterface` −25208、角色全谎报 `AXApplication`、`text_nodes=0`，而同一 pid 的 CG 窗口面仍返回真几何 ⇒ 这是**取面失败**，不是「没横幅」）⇒ 这一腿还欠**屏解**。原句记的是 10-23 当时的事实，不改。】【**§47 已结**：屏解后一发真机投递，AX 读到横幅文字（`华为手机` / `发来了一条消息`）+ 系统 `Presenting` 同帧，见 §47.2。】
* **裁决与顺序**：这一发留到**下一档开档**跑，和本节那条 sound 修同车判——重编 + 换载体之后的那一发既能读横幅文字（AX 面）又能读 `hasSound`（oslog 面），一次手机发送同时喂两格；本节单跑只能喂一格，还多打扰一次载体。这条是**顺序判断**，不是读数。

### 45.5 此刻 / 卫生 / 门

**此刻**：本节改了 **2** 枚源码文件（`crates/app/src/platform.rs` 加单源与那一发调用、`crates/app/tests/notify_backend.rs` 加两枚门），跑了 cargo / clippy / node 三面门，另跑了两发本机只读探针（一具 Swift 探针打 UN 那三枚 ivar、一次 `ls /System/Library/Sounds/`）与一发拿不到读数的 `log show`（45.2 限界③）；**没起停任何进程、没碰手机、没重编产物** ⇒ 载体面不被本节改变（仍是 43.6 与 44.6 那串：桌面载体 27937 在跑 10-24 08:39:43 那枚 `.app`、`adb devices -l` 1 台、默认 filter、stderr 无出口）。**关键一句**：新落码的 `sound_name` **不在跑着的那具产物里**，所以此刻去载体上读 `hasSound` 得到的 false 与 §38/§39 那 23 发同源，判据要等下一次合法重编 + 换载体（那一发先问）。【**落笔后复量**（`date` 现读 10:33 CST，全是只读腿 + 同一具探针复跑）：`ps -p 27937` 在位、起于 10-24 08:59:53、`comm` 就是 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`，而那枚 `.app` 目录 mtime 现读 **10-24 08:39:43** ⇒ 上面那句「在跑 08:39:43 那枚产物」是被现读证实的，不是沿用；`adb devices -l` 非空行 **1** 台；`ls /System/Library/Sounds/*.aiff` 仍 **14** 枚；`/tmp/m5i_sound.swift` 重新编译再跑一发，**五枚读数原样复现**（`default` 的 `_toneFileName` = nil、`"default"` → default、`"Glass"` → Glass、`"Glass.aiff"` → Glass.aiff、`""` → 空串，`_toneFileURL` 与 `_toneIdentifier` 五枚全为 nil）⇒ 45.2 那条「空串不是默认音」的判据是**可复跑**的，不是一次性读数；另把限界① 那份头文件的**现读路径**补成了 SDK 那一份。这一发探针只问 `+[UNNotificationSound soundNamed:]` 与 ivar 偏移，**不投递任何通知、不起停载体进程、不碰手机** ⇒ 载体面照旧不被本节改变。】
**卫生**：入档只有形状、行号、计数、系统音目录里的**文件名**（`Glass.aiff` 等，无用户数据）与第三方 checkout 路径（`~/.cargo/...`）。没入档：设备序列号/型号、圈子名、局域网与公网 IP、消息正文与 `meta_json`、匹配码、`device_token`、share uuid 原文、devtools pid。探针脚本在 `/tmp`，不进仓、不进产物。
**门**：`cargo test -p osnet --test archive_hygiene`（台账在扫描面上）现读 = **5 passed / 0 failed**（10:36 CST，本节全部文字落完之后）⇒ 新增文本里只有形状、行号、计数与系统音文件名，没有凭证形状。代码侧门已在 45.2 逐枚现量（notify_backend 13/13、app 单元 140、log_filter_hygiene 5、clippy 无诊断、residency rc=0），并在本节改完那 5 处引错、又改过 `platform.rs:125` 那枚 doc 之后**整批复跑一遍**：`cargo test -p app` = **140 / 5 / 13 / 0 / 0**（同 45.2 的五个数，逐个不漂）；`cargo clippy -p app --all-targets` 先把 `platform.rs` touch 回当前字节再跑，输出只有 `Checking app` 与 `Finished`，诊断计数现读 **0**；`node scripts/m4/desktop_residency_checks.mjs` 按 `desktop_bundle.sh:69-79` 那份十文件调用式跑，`rc=0`、输出 **27** 行逐条判据照打。`grep -rln "platform.rs"` 在 `crates/*/tests` 与 `scripts/` 两面上共 **4** 枚命中（`notify_backend.rs`、`log_filter_hygiene.rs`、`desktop_bundle.sh`、`desktop_residency_checks.mjs`）——前两枚与第三枚都已现量，`desktop_bundle.sh` 是重编门、本节不跑。

## 46. M5j：桌面 `.app` 一次合法重编（`sound_name` 进产物）+ 换载体冒烟；**字节面判别不出这一修**（十枚谓词两具全同）⇒ 新鲜度只能靠构建出处；顺带结掉两枚 stable 1.99.1 新判红、四处假话自引注释、台账 19 处行号漂移；**屏锁下 AX 文字面系统级全死** ⇒ #352 那一腿欠的是屏解，不是探针 · 2026-11-10 23:5x – 11-11 01:0x

### 46.0 本档索引

* **46.1 两枚新判红 + 一次合法重编**（46.2）：stable 1.99.1 的 `iter_kv_map`（[crates/osnet/src/control.rs:925](../../crates/osnet/src/control.rs) `for st in l.values()`）与 `needless_late_init`（[crates/osshare/src/server.rs:247](../../crates/osshare/src/server.rs) `let (hostname, display) = match …`），行为不变等价改写 = `55412d2`。工具链现读：`rustc 1.99.1 (58cf8f9c3 2026-10-13)`、`clippy 0.1.99 (58cf8f9c35 2026-10-13)`。
* **46.2 重编读数**：`/tmp/m5j_bundle2.log`（41234 B）——`Compiling app` 在 :5 / :153 / :872、`Finished \`release\` … 3m 48s` :879、`Bundling oschat.app` :881、`GATE_RC=0` :918、`end=2026-11-11 00:12:40` :919。首跑 `/tmp/m5j_bundle.log`（39093 B）败在 clippy 判红，改完才绿。产物 `target/release/bundle/macos/oschat.app/Contents/MacOS/oschat`：**32127040 B**、mtime 11-11 00:12、sha256 前 16 位 `9a18f1155e1d98f7`；上一具 `/tmp/m5j_old_oschat_bin`：**32150112 B**、`c189a524829dbea5` ⇒ 两具确是不同字节。载体 **pid 53329**、`lstart` 11-11 00:24:10、`lsof … txt` 就是这枚 `.app` 二进制。
* **46.3 字节面判别 = 负结果**（本档最重要的方法面读数）：十枚谓词在两具产物上**逐枚全同**，工具自测过、§18 载体指纹两具都 1/1 ⇒ 这一修**没有字节标记**，新鲜度只能靠 46.2 的构建出处。见 §18 那句「这是单调的新鲜度地板」的本档补注：**地板通、批次不动文案时它判不出新批**。
* **46.4 冒烟 + 留着不停**：新产物带 stderr 出口冒烟读数成立；判「换上它当常驻」= 换载体 ⇒ **先问**，故冒烟完留着不停（默认 filter，与 43.6 那串同源）。
* **46.5 静置载体的上游 WARN 洪水：登记不修**。`/tmp/m5j_rest_pin.err` 钉一份快照 4055 行（**16:24:10.867230 → 17:02:31.932603 UTC = 38 min 21 s**）：WARN **3937**（≈102.7/min）、ERROR **1**、panic **0**；ERROR 那行形状 `sync_route_info failed ret=Err(Timeout(Elapsed(())))`（对端 id 不入档）；我们的六枚谓词（`share inbox commit` / `事件出界` / `桌面通知未起来` / `消息通知未起来` / `share transfer` / `share ack tail`）**全 0**；形状分布 `bind device` 3080、`manual reconnect task done` 769、`no records found` 39、dns 80、stun 78、`NoOverlayRoute` 0、roster 0。根因 = 出货 release 的默认 filter 是裸 `warn`、没有 `easytier` 三条 off 钉（§33.4）。改它 = 换载体重编 ⇒ **登记不修**。
* **46.6 屏锁下 AX 文字面系统级全死**：`ioreg` 现读 `CGSSessionScreenIsLocked = true`。替代探针 `/tmp/m5j_banner`（源 `/tmp/m5j_banner.swift`，11-11 00:35 / 00:36，swiftc rc=0、构建 log 0 B、88952 B，模式 `wins|hier|fields`、**没有 `front`**）本档新建。NotificationCenter 自己那具的 AX 面也是死态：`AXIsProcessTrusted=true` 但 `AXManualAccessibility` → **−25205**、`AXEnhancedUserInterface` → **−25208**、每个元素角色谎报 `AXApplication`、subrole `<missing>`、几何 (0,0)+(0,0)、`text_nodes=0`；同一 pid 的 `CGWindowListCopyWindowInfo` 仍返回真几何 ⇒ **取面失败，不是「没横幅」**。冒烟的 stderr 与它的 `.err` 含圈子 id 与主机名 ⇒ 不入档，故本节不抄冒烟原文。**#352 与「有声」那一腿欠的是屏解 + 一发真投递**（45.4 那句已在 line 5318 就地补注）。
* **46.7 U137 本档现跑**（§32.1 每档必现跑）：`bash scripts/m1/upgrade_easytier.sh` → `/tmp/m5j_depcheck.log`（**41 行**、rc=**0**、末行「`✅ check 结束：钉位一致，上游最新 v2.7.0`」）；裸 `git ls-remote --tags` rc=0、2089 B、0 字节 stderr、剥完 **34** 枚 tag、末位 **v2.7.0**。早先那发 rc=**128** = `LibreSSL SSL_connect: SSL_ERROR_SYSCALL`（出网瞬断，不是上游变了）。`Cargo.lock` 三处 `tag=v2.7.0#8b7f1f0196edb5b580829ed5f135050fb5853478`。**没有新 tag ⇒ 继续记环境阻塞（≠PASS ≠FAIL）**。
* **46.8 顶栏「在线 N/M」判非缺陷**：[crates/app/ui/src/Scene.vue:240](../../crates/app/ui/src/Scene.vue) `const online = computed(() => state.peers.filter((p) => p.online).length)`、:395 `<span>在线 {{ online }}/{{ state.peers.length }}</span>`，而那一行整个在 `v-if="state.circle.joined"` 的 `meta` 里、同行还有 `state.circle.networkName` 与 `state.circle.currentCode` ⇒ **顶栏计数只在圈子面**；`nodes`（:150 圈子臂 + :157 `state.lan.devices` 臂）才并两面。**口径自洽，不是缺陷，不改码**（这一格此前按「登记不修」挂着，本档就地结成非缺陷）。
* **46.9 §42 用例锚点复核**：[crates/osshare/tests/server.rs:1196](../../crates/osshare/tests/server.rs) 函数、:1197 `CAP`、:1198 `switched_node`、:1202-1231 三形、:1232 `wait_parked`、:1233-1237 入库 0、:1243-1270 八帧、:1272-1281 第 9 条——**逐个仍对得上**。`55412d2` 只碰 `control.rs`+`server.rs`、没碰 `tests/server.rs`；本档动那 4 枚注释全是注释、0 行漂 ⇒ §42 判据面不漂。
* **46.10 行号漂移 + 46.11 四处假话自引注释** + **46.12 现读锚点表 / 此刻 / 卫生 / 门**。

### 46.10 行号漂移：19 处行内替换 / 7 行，以及「该漂」与「era 钉住」的分界

* **改的是哪些**：`55412d2` 把 `server.rs` 净减 3 行（`git show --stat`：control.rs 2 ±、server.rs 4+/7-），凡引 `server.rs` 且**在 55412d2 之前是对的**的台账引用都得 −3。本档对 **7 行、19 个目标**做行内替换（`git diff --numstat` = **8 8**，台账总行数 5325 不变）：4985（1）、5107（1）、5108（2）、5113（8）、5153（2）、5173（2）、5254（4），外加 line 5318 的 §46 补注。每个目标都在 HEAD **逐个内容复核**后才改。
* **方法**：`difflib.SequenceMatcher(None, old, new, autojunk=False).get_opcodes()` 只映射 `equal` 块，把旧 rev 的行号机械搬到新 rev，再对每条引用回旧 rev 内容复核。**关键裁决**：−3 这一把只对「在 fcf3b6b 就正确」的引用成立——**已经在旧 rev 就过期的引用不许跟着搬**（搬了照样错，只是错成新数字）。例：1568 说 `server.rs:514` 是 `insert_json`，旧@514 = `share reject ack` debug、新@511 同一行，**两具都不是 `insert_json`**（它现读在 :552）⇒ 不搬。
* **era 钉住的那批**：1568、1667、1742、1748、1752、1753、1754、1897、2642、4047、4052、4075、4082、4084、4366、4496、4497、4883、4891、4983、4984（约 21 行），加 4985 里显式 `68b4d9d` 钉住的那一组（`:655 / :668 / :683`、`:482 / :486`、`:380-382`、`:386-389`、`:341`、`:394-395`）。**裁决：不改**——它们记的是各自 era 的事实，行内改号等于伪造历史读数；统一由 46.12 那张**现读锚点表**兜住。其余文件的引（`direct.rs` / `platform.rs` / `lib.rs` / `supervisor.rs` / `wire.rs` / `outbox.rs`）不在 `55412d2` 改面上、本档未逐个复核，仍按各自 era 读；本档动过的 `supervisor.rs` / `onboard.rs` 是注释、0 行漂，行号不动。

### 46.11 四处假话自引注释（第六–九处）

* ① [crates/osshare/src/server.rs:709](../../crates/osshare/src/server.rs)：`inbox_has` 那枚自引 `server.rs:399` → **:413**（旧 rev `git show d463d79` 证 :399 当时确是 `if already {` ⇒ 是漂移不是原错）。② [crates/osshare/src/durability.rs:7](../../crates/osshare/src/durability.rs)：同一枚 → **:413**（它 :4 引 `store.rs:134` 现读仍对）。③ [crates/app/src/supervisor.rs:870](../../crates/app/src/supervisor.rs)：`lib.rs:241` → **现读 `lib.rs:373-380`**（:241 现是一枚 icons 注释；`circle_joined` 现读在 **:95**）。④ [crates/osshare/tests/onboard.rs:412](../../crates/osshare/tests/onboard.rs)：`supervisor.rs:91` → **:95**。四处都是**行内替换、0 行漂**。审计全仓 13 处 `文件:行号` 自引：9 处现读仍对（`dep_pin.rs:7→commands.rs:776-790`、`durability.rs:4→store.rs:134`、`archive_hygiene.rs:105→codes.rs:17` 与 `:131→onboard.rs:168`、`transport.rs:32` 与 `control.rs:9→dataplane.rs:55-66`、`log_filter_hygiene.rs:16/75→lib.rs:44-47` 与 `:23→lib.rs:72`），4 处即上面这四处。**没有门断言这四枚注释的原文**：`crates/osshare/tests/durability.rs` 只读 rename/sync 形状、它自己 :9 引 `durability.rs` 头部不带行号；台账里 `tests/durability.rs:145/165/198/233` 是**另一个文件**、不受影响。

### 46.12 现读锚点表（server.rs @ HEAD，供 era 钉住那批引用照读）／此刻／卫生／门

| 被引符号 / 形状 | 现读行号 |
| --- | --- |
| `fn try_claim_id` / 闸二注释 / `already in flight, busy` debug | 119 / 340 & 393 / 348 & 397 |
| 文本臂 `inbox_has` / `publish_new` / §39.5 第二半注释 / `drop(permit)` / `self.ack(ok,…)` | 359 / 383 / 385-388 / 389 / 390 |
| 文件臂 `inbox_has` / `if already` / `publish_new` / `Err(f)` 臂（warn / drop / ack / return） | 404 / 413 / 476 / 479-489（480 / 484 / 486 / 488） |
| 正常出口 `drop(permit)` / 成功尾 warn（`share ack tail`） | 491 / 496-498（498） |
| `fn reject` / 其 `ack` / `Bye` | 509 / 510 / 514 |
| `fn ack`（`send_msg`） / `fn insert_json` / `inbox_insert` await | 540-548（547） / 552 / 576 |
| `fn publish_new`（`share inbox commit` debug / `events.send`） | 579（582 / 583） |
| 六处 `return Err` | 649 / 660 / 676 / 684 / 695 / 716 |
| 三处 `remove_file(&tmp)` / `hasher.finalize` / `fs::rename` | 659 / 675 / 694 · 692 · 711 |
| `struct FileFailure` + `From` / `share transfer` warn | 745-754（From 750） / 480 |

**此刻**：本档动 **4** 枚源码文件（全是注释、0 行漂：`server.rs` / `durability.rs` / `supervisor.rs` / `tests/onboard.rs`）与台账（19 处漂移 + line 5318 补注 + §46 新增）；跑了六步门里的 ① 与 ②（下面「门」）但**没有重编产物**（本档那次合法重编是 46.2、`GATE_RC=0`）。没碰手机、没起停任何进程 ⇒ 载体面 = pid 53329 仍在跑 46.2 那枚产物、默认 filter、stderr 无出口、**屏锁着**（`CGSSessionScreenIsLocked=true`，01:01 现读）。新落码的 `sound_name` **已在**跑着这具产物里（46.2 出处链），但**判据仍读不到**：屏锁下 AX 死（46.6）、`hasSound` 要一发真投递。
**卫生**：入档只有形状、行号、计数、字节数、构建日志行号、系统音目录里的**文件名**（`Glass.aiff`）与 `/tmp` 探针路径。**没入档**：设备序列号 / 型号、圈子名、局域网与公网 IP、消息正文与 `meta_json`、匹配码、`device_token`、share uuid 原文、devtools pid、上游日志里的 `my_peer_id` / `dst_peer_id`、冒烟 `.err` 里的圈子 id 与主机名、产物 sha256 全串（只记前 16 位）。探针脚本在 `/tmp`，不进仓、不进产物。
**门**：`cargo test --workspace` = **375 passed / 0 failed**（38 个 `test result: ok`、0 个 FAILED、`WS_TEST_RC=0`），其中 `osshare` 单元（:380）+ `tests/durability.rs`（:424，**4 / 0**，那枚静态门在内）+ `tests/server.rs`（:497）+ `app` 单元（:5，**140 / 0**）+ `tests/notify_backend.rs`（:168，**13 / 0**）+ `tests/log_filter_hygiene.rs`（:157，**5 / 0**）+ `tests/archive_hygiene.rs`（:274）逐个在内。`cargo clippy --workspace --all-targets -- -D warnings` = `CLIPPY_RC=0`、诊断 **0**。步骤② 五枚离线判据按 `desktop_bundle.sh` 那份调用式逐枚现跑、全 `rc=0`：`desktop_residency_checks.mjs`（十文件，**27** 行）、`share_sheet_checks.mjs`（**7**）、`android_io_checks.mjs`（**5**）、`content_uri_checks.mjs`（`#[tauri::command]` 名单现 grep，**2**）、`csp_checks.mjs`（**11**）。§18 载体指纹两具都现跑：锚点「对方拒绝接收」=1、本批「文件在传输途中损坏」=1、`rc=0`。`cargo test -p osnet --test archive_hygiene`（§46 文字落完之后跑）= **5 passed / 0 failed** ⇒ 新增文本里只有形状、行号、计数、字节数与系统音文件名，没有凭证形状。**本档不跑步骤③④⑤⑥**（前端与产物那几步）：本节之后只动了注释与台账，不碰前端、不重编 ⇒ 那四步的读数归下一次合法重编（那一发先问，见 46.4）。

## 47. M5j 真机腿：屏解 + 一发真投递同判两格——**#352「横幅文字」首次在真载体上读到**（AX `华为手机` / `发来了一条消息` + 系统 `Presenting` 同帧）；「有声」半边：系统面首次读到 `(["badge","sound","alert"])`（`"sound"` 在列）；同帧记一条 §43 write-timeout（交付不受影响）· 2026-11-21 21:0x

### 47.0 前置（全现读）

* **设备**：一台 Android，`adb devices -l` 1 台在位（序列号/型号不入档）；`com.oschat.app` **versionName 0.2.0、DEBUGGABLE** ⇒ 手机是 debug 包（CDP / run-as 可用）。开机中 `mWakefulness=Awake`。
* **桌面载体**：`target/release/bundle/macos/oschat.app` = §46.2 那枚**带 `sound_name` 的**产物（32127040 B、sha256 前 16 位 `9a18f1155e1d98f7`、mtime 11-11 00:12）。本发起于 `RUST_LOG="warn,app=debug,osnet=debug,osshare=debug,mac_usernotifications=debug,easytier=off,easytier_core=off,easytier_proto=off"`（**显式配方，不是出货默认裸 `warn`**，理由同 §35/§43），stderr → `/tmp/m5k_app.err`。**这是一具新起的测试载体**（此前无实例在跑，故不是停用户那具）。
* **屏锁**：`ioreg -n Root -d1` 的 `IOConsoleUsers` 里**没有** `CGSSessionScreenIsLocked` 键 ⇒ **屏已解锁**（§46.6 记的那次是 `<true/>`）。这正是 §46 判「#352 欠屏解」的那一格，本档补上。
* **入圈**：桌面 `oschat.toml` `revoked=false`、secret 非空；两端**同圈**（顶栏 `圈子在线`、`在线 1/1`，对端 RTT 25–63ms 现读）。圈子名不入档（写作 `<圈子名>`）。
* **overlay 起来的过程现读**：桌面新起时 roster 已有 `dev-1` 但 `NoOverlayRoute`（手机节点未起）⇒ `adb shell am start -n com.oschat.app/.MainActivity` 拉起手机 app 后，桌面 stderr 现读 `链路建立 dev-1` + `事件出界 peers:changed` + 顶栏翻 `在线 1/1`。**这条补证了 §46.5 那条 `NoOverlayRoute` 不是死路，是对端节点没起。**

### 47.1 那一发是「真投递」，不是绕过

* **发送走手机 app 的后端 IPC，与点「发送」同一条路**：手机 debug 包暴露 webview devtools（`/proc/net/unix` 现读 `webview_devtools_remote_26254`）⇒ `adb forward tcp:9333 localabstract:…` ⇒ `curl /json` 得 `page http://tauri.localhost/` ⇒ `Runtime.evaluate`。先读 `document.visibilityState=visible`、`__TAURI_INTERNALS__.invoke=function`（CDP 只信前台可见页这条前置成立）。
* 调的是 `window.__TAURI_INTERNALS__.invoke('send_text', { target:'dev-2', body:'<测试文本>' })`（[crates/app/ui/src/ipc.js:43](../../crates/app/ui/src/ipc.js) 同一枚命令；`target` 是 **hostname** 不是显示名——[Scene.vue](../../crates/app/ui/src/Scene.vue) 的 `key` 用 `p.hostname`）。返回 `state:"queued"`、`kind:"text"`、`totalSize:23`。**消息正文不入档**。
* ⇒ 这是一条**经圈子面上行、由手机应用发出**的真消息；不是 osctl 探针、不是自环、不是第二实例。对端宿主 `dev-2` 是当前运行的桌面载体。
* **老的 webview 内核坑（方法面）**：手机 WebView 不支持可选链 `?.`（`typeof x?.y` 在 evaluate 里 `SyntaxError: Unexpected token '.'`）⇒ evaluate 的表达式一律用 ES2018 写法。

### 47.2 #352 判**成立**：横幅文字在真载体上读到（AX + 系统两面对上同一发）

* **AX 面现读**（`/tmp/m5k_ax <NotificationCenter pid> fields 10`，屏解锁后可用；旧 `/tmp/m5j_banner` 随 /tmp 清理，本档重造，见 47.5）：
  `root.0.0.0.0.0 role=AXGroup sub=AXNotificationCenterBanner desc=oschat 华为手机, 发来了一条消息`，其下 `AXStaticText value=华为手机`（标题）+ `AXStaticText value=发来了一条消息`（正文）。**连发 14 次 poll 都读到**（banner 是 alert 型、持久到被打散，不是 5 s 临时横幅）。
* **系统面同一发**（§28.1 谓词，`--last 6m` 现跑）：`Delivering <NotificationRecord app:"com.oschat.app" …>` + `Presenting … as banner (["badge","sound","alert"])`，时间戳 **21:08:02.594**；与 app 侧 `share inbox commit <id> kind=text from=dev-1 size=23`（**13:08:02.489 UTC**）+ `事件出界 inbox:new` 同一发。
* **这三条为什么就把 #352 结死**：① 横幅文字的**真值**（标题=对端显示名 `华为手机`、正文=固定文案 `发来了一条消息`，不是正文原文）第一次在真载体上被读到——此前 §39/§40 只有「oslog 打码成 `<private>`、NC 那行 `body: <private>`」两条读不出内容的旁证；② 系统 `Presenting` 与 AX banner **互不通气、各自指到同一发**；③ 前提是**屏解锁**（47.0）+ **oschat 在后台**（`lsappinfo front` 现读 `访达`）——按 §26.3④ 前景不弹，所以本发刻意把 oschat 挪后台，**这两个前提本身就是判据的一部分**，不是顺带。
* **限界**：正文那格判的是「读到了横幅上的字」，不是「字等于消息正文」——横幅正文是产品固定文案 `发来了一条消息`（正文原文不进横幅，这是既有产品行为，不是本节新发现）。

### 47.3 「有声」半边：系统面读到 `"sound"`，但只判到「请求被系统接受」

* **读数**：同一发 `Presenting … as banner (["badge","sound","alert"])` 的选项数组**含 `"sound"`**。§28.1 记的旧样本尾接 `(["badge","sound","alert"])` 是 NS 时代；本节在 **UN 后端 + 带 `sound_name` 的新产物**上首次读到同一枚 `"sound"`。
* **判到哪**：`sound` 在选项里 ⇒ 这一发的 UN 请求**带了声音**、且被 `usernoted` 接受（没被静音/丢弃）。结合码面（[crates/app/src/platform.rs](../../crates/app/src/platform.rs) 的 `n.sound_name(NOTIFY_SOUND)`，`NOTIFY_SOUND=Glass`，§45.2/13e02bd）⇒ **机制确已进产物、且系统收到的是「有声的投递」**。
* **没判到哪两条（别把它读成「有声那格 PASS」）**：① **听感** —— §45.2 限界① 仍在：`Glass` 能不能被对面 `usernoted` 解析成**听得见的声**，本机证不了（要一只耳朵）；② **相对旧产物的 A/B** —— §46.3 已证这一修**没有字节标记**，要把 `"sound"` 读成「相对修复前是增量」，得用**修复前的产物**造同一发对比；那具旧产物要么在 `/tmp`（已被清理、且裸二进制无 bundle 身份跑不出通知面）、要么得重编 ⇒ **换载体 + 重编，不在本轮**。故「有声」这一格本档记作**机制面判成立、听感与 A/B 仍欠**（≠ PASS）。

### 47.4 同帧的 §43 `write-timeout`：登记不修，交付不受影响

* 桌面 stderr 现读：投递后整 **10 s** 打出 `share error write-timeout: frame write timed out`（**13:08:12.490**，比 `inbox commit` 13:08:02.489 晚 10.0 s）。这是 §43/§42 那条「末帧 Ack 等 flush 把自己出队、本端没等到」的**同一形**，**不影响投递**（消息已 `inbox commit` 入库、横幅已挂出）。继续**登记不修**，与 §43.5 的裁决一致。

### 47.5 方法面小结（下次照着跑）

* **探针重建**：`/tmp/m5k_ax`（源 `/tmp/m5k_ax.swift`，`swiftc -O` rc=0、0 诊断），用法 `m5k_ax <pid> <wins|hier|fields> [depth]`；**不 activate、不设 AXFrontmost、不用 System Events、不合成事件**（延续 §45.4 那两条禁令）。它对解锁态 Finder / NotificationCenter 都能读（自测：Finder `wins` 读到 `AXScrollArea desc=桌面`）。
* **桌面 CDP 没有、手机 CDP 有**：桌面 WKWebView 无 CDP 只能读 AX（旧结论不变）；手机 debug WebView 有 devtools socket，可 `Runtime.evaluate` 调后端 IPC——**发送腿走它最省事**（不用猜坐标、不打字到 UI）。
* **NotificationCenter pid 会变**：本档 `pgrep -x NotificationCenter` = 544；轮询前现取，别写死。

### 47.6 此刻 / 卫生 / 门

**此刻**：本档**没改任何源码、没重编**；只起了桌面测试载体（pid 现读见下）、拉起了手机 app、跑了一发投递与只读取证。载体仍**在跑**（`RUST_LOG` 为 47.0 那串显式配方，非出货默认），手机 app 仍在前台。【**收尾换回默认 filter**：用户「停，换」⇒ 停 pid 30729（测试配方），`env -u RUST_LOG` 起同一枚产物 **pid 40830**（21:12:08 起）；现读 stderr **DEBUG=0 / WARN 34→49**（上游 easytier 洪水在）⇒ 确为出货裸 `warn`；两具同圈、顶栏 `在线 1/1`、手机侧 `dev-2 online rtt 38ms`。】目录状态：`/tmp/m5k_app.err`（桌面 stderr）、`/tmp/m5k_nc_poll.txt`（NC AX 轮询）、`/tmp/m5k_unc.log`（usernoted Delivering/Presenting）——全在 `/tmp`，不进仓、不进产物。
**卫生**：入档只有形状、行号、计数、时间戳、系统选项数组（`["badge","sound","alert"]`）与设备无关的产品文案（`发来了一条消息`）。**没入档**：设备序列号/型号、圈子名（写作 `<圈子名>`）、消息正文（正文原文不入档）、share uuid / ident（`<id>`/`<uuid>`）、`meta_json`、`device_token`、匹配码、IP、devtools pid、`lan-…` 完整号。`m5k_app.err` 里带圈子名的行（`roster poll … circles/<圈子名>/`）**抄读数时已剔除**。
**门**：本档只动台账（§47 新增 + line 5318 就地指针），**不动代码** ⇒ 只需 `cargo test -p osnet --test archive_hygiene`（台账在扫描面上）现读判定；代码侧门属 §46.12 那批（本档未改码，不复量）。

## 48. M5j：真载体**文件臂 burst** 首次判——10 枚文件全入库、**0 Busy / 0 重试**、跨度≈入队跨度；同帧每发一条 §43 终结 Ack `write-timeout`（10/10、交付不受影响，登记不修）· 2026-11-21 21:14

### 48.0 前置与基线

* **载体** = §47.6 换回的**出货默认 filter** 那具（pid 40830，`DEBUG=0`）；手机 debug 包 0.2.0 同圈，顶栏 `在线 1/1`。**这补了 §40.4 / line 4984 留下的那格**：M5d 那次 burst 全 `kind=text`（file 0）、「文件臂那一格未判」；§43 单发已判，本节把 **burst** 这一形补上。
* **基线**（现读）：桌面库 `inbox` = `file 10 / text 73`（file 那 10 枚是早前测试遗留，本节按**增量**算）；`/tmp/m5k_default.err` 的 `share ack tail` / `share transfer` / `write-timeout` / `Busy` 四个计数**全 0**。

### 48.1 那一发（10 枚 1–10KB，顺序 0.34s 间隔）

* **造文件**：`adb shell run-as com.oschat.app dd` 在 app 私有目录 `files/m5k/` 建 `f1…f10`，大小 **1KB–10KB**（随机字节，非用户数据）；`ls -l` 现读 10 枚在位、owner = app uid。
* **为什么是普通路径、不是 `content://`**：[commands.rs:287](../../crates/app/src/commands.rs) `send_file` 只在 `is_content_uri(&path)` 时走 `stage_content_uri`；普通路径直通 `Job::file`。app 私有目录本进程可读 ⇒ 直接给绝对路径 `/data/data/com.oschat.app/files/m5k/fN.bin` 即可，**不必伪造 content URI**。
* **发送**：手机 debug webview CDP（同 §47.1），单连接、`Promise` 顺序链、每发之间 `setTimeout 340ms`，逐发 `invoke('send_file',{target:'dev-2',path})`。10 发**全 `ok`**、每发入队 14–43ms，入队总跨度 **21:14:24.3 → 27.3 ≈ 3.0s**（与 9×340ms 间隔吻合）。

### 48.2 判**成立**：文件臂 burst 全落地、零 Busy、零重试

* **入库增量**：桌面库 `inbox` `file 10→20`（**+10**）、`text 73` 不变 ⇒ **10/10 全入库**。
* **发送侧**：手机 `outbox` = total 54、`text|delivered` 43、`file|delivered` **11**（10 新 + 1 旧）、**`attempts>1` = 0** ⇒ **零重试**。
* **零 Busy**：`/tmp/m5k_default.err` `Busy`/`busy` = 0；对比 §39.5 修法前那具（只入库 8、第 9/10 枚 `+30.6/+32.7s` 退避）⇒ 文件臂在 burst 下**没有**复现旧的 `Busy`+`BACKOFF_BASE_SECS=30` 行为。
* **跨度的读法**：入库侧 commit 未逐条打 debug（默认 filter 无 debug），故本节判的是「**发送侧入队跨度 ≈ 全落地、且零重试零 Busy**」，不是「入库 commit 跨度」。§39.5 那次 text burst 有 debug 面能逐条量 commit 跨度；本节没有，这是**面差**，不是没判。
* **限界（别读成并发压满 permit）**：0.34s 间隔 + 1–10KB 小文件 ⇒ 单发传输远快于间隔，**并发峰值远低于 `MAX_CONCURRENT_TRANSFERS=8`**。本节证的是「10 发顺序 burst 全落地」，**不是**「8 格 permit 打满仍不 Busy」——后者要同一时刻并发进流，未造。

### 48.3 同帧：§43 终结 Ack `write-timeout` 在正常 burst 下 10/10 复现（登记不修）

* **读数**：`share ack tail` **10** 条、`write-timeout` **10** 条，一条对一发；形状现读 `share ack tail <id>: write-timeout: frame write timed out`；10 条时间戳跨 **13:14:34.513510 → 13:14:37.738336 = 3.225s**（按 burst 顺序各差约 10.0s 于自身入队，即 `WRITE_TIMEOUT` 满 10s 才报）。
* **为什么不是回归**：交付**不受影响**（48.2：10/10 入库、发送侧 delivered）。这正是 §43.5 那条「末帧 Ack 等对端 ACK 把自己出队、本端没等到」的**同一形**——收件端把数据收完、`inbox commit` 落库后，把那帧终结 Ack 写回时对端已不再读，`send_msg` 写到 10s 超时。**登记不修**，与 §42/§43 裁决一致。
* **顺带读数**：本节 10/10 都中，说明这不是「偶发、只在注入失败时」——正常文件 burst 下**稳定复现**；但既有裁决已把它归为「不影响交付的已知形」，本节不改判、不另开修。

### 48.4 方法面

* **真机侧造 burst 文件不用 push 到 sdcard**：`run-as com.oschat.app dd ...` 直接写进 app 私有目录，避开 scoped storage 的读权限问题，也避开伪造 `content://`。**复用 `m5k_cdp_eval.mjs`**（`Runtime.evaluate` + `awaitPromise`，超时本档调宽到 30s）。
* **`send_file` 的入队即返回**：`send_job` 返回的是 `Vec<OutDto>`（queued），不是发送完成 ⇒ `invoke` 解析很快（14–43ms），真正的传输在 outbox 后台跑；判「落地」要看接收端库增量或 outbox 的 `delivered`，不能看 `invoke` 返回值里的 `state`。

### 48.5 此刻 / 卫生 / 门

**此刻**：本档**只做真机取证 + 台账**，**没改任何源码、没重编**。桌面默认 filter 载体（pid 40830）仍在跑，手机 app 前台；数据面新增 10 枚 file 行（正文是随机测试字节，`files/m5k/` 留在 app 私有目录、不出机）。取证件 `/tmp/m5k_default.err`、`/tmp/m5k_expr_burst.js`、`/tmp/m5k_expr_outbox.js` 全在 `/tmp`，不进仓。
**卫生**：入档只有形状、计数、时间戳、字节数、文件大小区间（1–10KB）与 `write-timeout` 文案。**没入档**：文件内容（随机字节）、share id / uuid（`<id>`）、圈子名、设备序列号/型号、IP、devtools pid。手机私有目录路径 `/data/data/com.oschat.app/...` 是包名路径、不含凭证。
**门**：本节只动台账 ⇒ 只需 `cargo test -p osnet --test archive_hygiene`（台账在扫描面上）现读判定；代码侧门属 §46.12 那批（本节未改码，不复量）。

## 49. M5j：真并发压 permit 闸——**结构性单机不可判**（发送侧上限 4 < 接收侧 8，一具手机压不满）；零间隔 10 文件实测全落地、仍 0 Busy / 0 重试 · 2026-11-21 21:17

### 49.0 前置与基线

* 载体 = §47.6 的默认 filter 那具（pid 40830）。基线（§48 之后）：`inbox` = `file 20 / text 73`；`/tmp/m5k_default.err` 的 `share ack tail` / `write-timeout` 各 **10**、`Busy`/`busy`/`share transfer` **0**。

### 49.1 头条：这条边界**一具手机压不满**（读两个常量即可定，不是猜）

* 发送侧并发上限：[crates/osshare/src/outbox.rs:22](../../crates/osshare/src/outbox.rs) `MAX_CONCURRENT_OUTBOX_TRANSFERS = 4`，`Semaphore::new(4)`（:186）——**一具 app = 一个 Hub = 最多 4 条在飞传输**。
* 接收侧 permit 闸：[crates/osshare/src/wire.rs:12](../../crates/osshare/src/wire.rs) `MAX_CONCURRENT_TRANSFERS = 8`，`Semaphore::new(8)`（server.rs:144）；超出直接 `busy` 快速失败（server.rs:16 顶注）。
* ⇒ **4 < 8**：一具手机同时最多 4 条在飞到接收端，**永远够不着第 9 条那条 `busy` 线**。要把接收端 permit 打满、触发 `busy`，只能：① 至少 **3 具同圈发送端**（3×4=12）；② 或把发送侧上限改到 >8（**码变 ⇒ 重编**）。
* **裁决**：这一格（「8 格 permit 真机打满、看 Busy 拒收 + 退避重发」）**结构性单机不可判**——与 §40.4 / LAN 面判别那条同类（不是没跑，是这具载体结构上够不到）。单机能证的只是「≤4 并发在真载体上全落地」，见 49.2。

### 49.2 能证的那半截：零间隔 10 发全落地、仍 0 Busy / 0 重试

* **零间隔入队**：`Promise.all` 一次 fire 10 发 `send_file`（不再 0.34s 间隔），10 发**全入队**、入队总耗时 **77ms**（≈同刻）。
* **落地**：桌面 `inbox` `file 20→30`（**+10**）、`text` 不变；手机 `outbox` `file|delivered` **21**（+10）、**`attempts>1` = 0**。
* **零 Busy**：`Busy`/`busy` 仍 **0**、`share transfer` **0** ⇒ 即便同刻 10 发起，发送侧仍被自己的 4-并发闸排队，**从未把 4 条以上同时压给接收端**，故接收端 8-permit 闸一次没响。
* **§43 ack 仍每发一条**：`share ack tail` `10→20`（+10）、`write-timeout` `10→20`（+10）——§48.3 那条「正常 burst 下 100%」继续成立（登记不修，交付不受影响）。

### 49.3 方法面与限界

* **不能声称「并发峰值打到了 4」**：1–10KB 小文件 + 25–63ms RTT，单条传输远快于采样周期；`lsof` 采不到稳定峰值（且这不影响结论——49.1 的 4<8 是常量比较，不靠采样）。本节证的是「零间隔发 10、全落地、零 Busy」，不是「峰值并发 = 4」。
* **要把 49.1 那格真判**，前置是 **≥3 具同圈发送端**（换/加设备，先问）或改发送侧上限（重编）。都不在本轮。

### 49.4 此刻 / 卫生 / 门

**此刻**：本档只做真机取证 + 台账，**没改任何源码、没重编**。载体（pid 40830）仍在跑、手机 app 前台；桌面 `inbox` 现 `file 30 / text 73`（其中 **20 条 file 是 §48+§49 的测试行**）。【**收尾删测试行**：用户「删」⇒ 停 pid 40830 → 库内 `DELETE … kind='file' … ORDER BY received_at DESC LIMIT 20`（按 received_at 倒序，最新 20 条正是两批 1–10KB）⇒ `file 30→10`、`text 73` 不变（剩余 10 枚旧行 size 8,9,11,11,15,17,20,21,57231,598440 未动）→ 按默认 filter 重起 **pid 56909**（21:24:08、`DEBUG=0`/`WARN 34`、顶栏 `在线 1/1`）。*为不并发写运行中的 WAL 库，删前先停器、删后再起。*】【**再清孤儿 blob**：行删后那 20 个 `blobs/<uuid>/` 目录成孤儿 ⇒ 按「live = 全部 inbox/outbox `blob_path` 的 uuid 段」只读算出 orphan **20** 个、共 **112640 B**（= 两批 1–10KB 各一次，正好对上），逐个删；现 `blobs` 目录 **10 = live 10**、orphan **0**、live_missing **0**（软删行引用的 blob 一律按 live 保留）。】
**卫生**：入档只有常量、行号、计数、时间戳、文件大小区间。没入档：文件内容、share id/uuid（`<id>`）、圈子名、设备序列号/型号、IP、devtools pid。
**门**：本节只动台账 ⇒ `cargo test -p osnet --test archive_hygiene` 现读判定；未改码，代码门不复量。

## 50. M5k 扫码加入圈子：出码（`qrcode`→SVG）+ 应用内扫码（CameraX+ZXing）真机解出；顺带修「同一台设备画两具」= `chost` 变化不发 `EV_LAN` · 2026-11-21 22:1x–22:4x

### 50.0 先确认「有没有扫码」（答用户「能不能扫码」）

* **没有**：全仓 `qr/barcode/camera/zxing/mlkit/jsqr` 零命中（唯一 `qr` 是构建脚本 `zip -qr`；`generated/RustWebChromeClient.kt` 里的 `CAMERA` 只是 webview 文件选择器拍照捕获，不是本功能）。Android manifest 无 `CAMERA`、无 `oschat://` 的 VIEW 深链（注释明写「不接 SENDTO/VIEW」）；装机包无 CAMERA；Cargo/npm 无 qr 依赖。加入 = 6 位一次性码手输（`join_circle` → intro-svc `redeem`）。

### 50.1 载荷单源（`91bb569`）

* `oschat://join?code=<6位>`：编码 `join_payload`（[crates/app/src/joinqr.rs:13](../../crates/app/src/joinqr.rs)）、解析 `parse_join_code`（:18）——出码与扫码共用这一份；`code` 键大小写敏感、路径只许斜杠、码形严格 6 位 ASCII 数字。TDD 4 单测（`payload_roundtrips` 等）红→绿。与既有 `oschat://send|open` 同一套深链语法（desktop.rs::oschat_intake）。

### 50.2 所有者端出码（`ce4a419`）

* `qr_svg(code)`（[joinqr.rs:37](../../crates/app/src/joinqr.rs)）用 `qrcode` crate（`default-features=false, features=["svg"]`，纯 Rust、无 `image`）→ 240px 黑底白码 SVG；`join_qr_svg` 命令（[commands.rs:361](../../crates/app/src/commands.rs)）。前端 `ipc.joinQrSvg / store.joinQr`，`Scene.vue` 在**圈主**（`state.circle.currentCode` 在）的「匹配码」下 `v-html` 渲染；组员盘上无码（`current_code=None`）故不出。
* **出码只在圈主那台**：`current_code` 只落创建/兑换那台盘上；加入方没有。桌面若要出码，须**先创建圈子当圈主**。

### 50.3 应用内扫码（`4585411` + 门同步 `06e5a60`）

* **Rust↔Kotlin**：沿用 `PluginHandle.run_mobile_plugin_async`（[platform.rs](../../crates/app/src/platform.rs) 的 `save_to_media`/`stage_for_send` 同一套）。`platform::scan_qr`（Android 通道 + 桌面 stub 恒 None）+ 纯判据 `scanned_code`（回包只认非空 `code` 串，单测）；`commands::scan_qr`（[commands.rs:368](../../crates/app/src/commands.rs)）= 扫码 → `parse_join_code` → 6 位码。
* **Kotlin**：`PlatformPlugin.scanQr(@Command)` 用 `startActivityForResult(invoke, intent, "scanQrResult")`（tauri-2.12.3 `Plugin.kt:164` 的现成口）+ `@ActivityCallback scanQrResult`（[PlatformPlugin.kt:256-271](../../crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt)）。新 `QrScanActivity.kt`（148 行）：CameraX 预览 + ImageAnalysis→ZXing `MultiFormatReader`（QR hint）、Y 平面按 rotation 旋转后解码；**权限自包含**（Activity 自己 `requestPermissions(CAMERA)`，拒了就 RESULT_CANCELED）；GMS-free（只用 CameraX + `com.google.zxing:core`，华为可用）。
* **manifest/gradle**：加 `CAMERA` 权限 + `hardware.camera.any required=false` + `<activity .QrScanActivity exported=false>`；gradle 加 `androidx.camera:camera-{core,camera2,lifecycle,view}:1.4.2` + `com.google.zxing:core:3.5.3`。
* **门同步（06e5a60）**：`manifest_checks.mjs` 的权限白名单加 `CAMERA`；`<service>` 从「恰好 1」改为「KeepAlive 1 + 点名放行 CameraX `MetadataHolderService` 一条」，其余多条仍判红。另 `android-io-checks` 测试里 3 个搬字节站点行号随新增 import/函数跟到现读值（**未新增搬字节站点**，仍 5 处）。

### 50.4 扫码真机读数 + 按钮 UX

* **真机扫码已成立**：手机装新 debug APK 后，经 CDP 直接调 `scan_qr`，手机相机对屏幕上一张 QR（内容 `oschat://join?code=123456`，**假码、非活凭证**）扫出、解析回 **`window.__qrResult = "ok:123456"`**；`CAMERA granted=true`、无 `AndroidRuntime` 崩溃。⇒ CameraX+ZXing 扫→解码→解析这条真机成立。
* **「点扫码加入没反应」根因**：按钮原先 `:disabled` 含 `!onboardName`（空名字灰）——现读 `nameValue:""` 故 `scanDisabled:true`。修（`e8a2668`）：扫码与名字解耦，按钮只 `:disabled="busy"`；扫到码后若还没填名字，把码填进手输框、光标落到名字框，填完点「加入圈子」即可。修后真机现读 `scanDisabled:false`（名字仍空）。

### 50.5 「出现多个设备」= `chost` 变化不发 `EV_LAN`（`aeb894c`）

* **现象**：同一台手机在环上画两具——圈子面 `circle`（显示名）+ 局域网面 `lan friend`（LAN 名）。手机/桌面两侧都复现。
* **根因（读码 + 真机）**：跨平面合并键是 LAN 对端 DTO 的 `circleHost`（来自 LAN 帧 `chost`，**只上 ping/pong、不上 hello**）。`discovery.rs::upsert` 只在「新设备 / offline→online 翻转」返回 `Some` 触发 `emit_devices`；**已在线设备的 `circle_host` 从 None→Some 时返回 `None`、不发事件** ⇒ 前端 `state.lan.devices` 永远拿不到合并键，两具一直挂着，直到手动「扫描局域网」拉一次快照（真机验证：直接调后端 `lan_scan` 后 `circleHost` 从 null 变对端 `dev-N`，但前端状态不跟；走 `store.lanScan`（setLanSnapshot）后才并成一具）。
* **修**：`upsert` 的已在网臂加 `chost_changed = d.circle_host != chost`，`(flip || chost_changed).then(|| d.clone())`（[discovery.rs:107](../../crates/app/src/lan/discovery.rs)）——chost 变化（含退圈清回 None）都上报，前端自动并/解并。TDD：`upsert_reports_circle_host_change_on_an_online_device`（红→绿），lan 45/0、clippy 0。
* **双端验证（重编换载/装机后、不手动扫描）**：桌面环上对端由两具并为**一具**（现读只剩一个节点、带 RTT）；手机环上桌面由 `Mac`+`Mac-host` 两具并为**一具**（`.dev-node` 只剩一个 `circle`）。

### 50.6 环境：Maven Central 403（本机，不入仓）

* gradle 首红：`repo.maven.apache.org` 对新增的 `com.google.zxing:core` / `com.google.auto.value`（CameraX 依赖）返 **403**；阿里云镜像 200。修法是**本机** `~/.gradle/init.gradle` 给 `allprojects.repositories` 前置阿里云 `google`+`public`（**不碰 `pluginManagement`**——一碰就把 buildSrc 的 kotlin-dsl 插件源盖掉、红在 buildSrc）。该文件在 `~/.gradle/`，**不入仓**；正常网络无需。

### 50.7 此刻 / 卫生 / 门

**此刻**：本节唯一守则——**没把入圈成功的 e2e 判 PASS**：因两台本就在/出圈波动，且真正「扫码→加入成功」需要一台**非成员设备**（或桌面重编后当圈主出码、手机扫）。本档判的是「扫→解码→解析」真机成立 + 「出码」产物级 + 「合并」双端修正。
**卫生**：入档只有形状、行号、计数、提交哈希、库/类名、系统音式文件名与**假码 123456**。**没入档**：真实圈子名、真实 6 位匹配码、局域网/公网 IP、设备序列号、对端真实主机名（写作「对端/本机」/`dev-N` 形式）、`secret`/`device_token`。探针与 scratch（`/tmp/m5k_*`、`/tmp/qr_join.svg`、一次性 `examples/print_qr.rs` 已删）不进仓。
**门**：改动代码 ⇒ 现量：`cargo test -p app --lib` 146/0（含 joinqr 5、discovery 含新测）、`cargo clippy -p app --all-targets -D warnings` 0；前端 `npm test` 392/0、vite build、`ui_budget` 47.6KB<200KB、`es_floor` PASS；桌面 `desktop_bundle.sh` 六步全绿、安卓 `android_apk.sh` 五步全绿（产物断言过）。`cargo test -p osnet --test archive_hygiene` 在 §50 文字落完后现读判定（见提交门）。
