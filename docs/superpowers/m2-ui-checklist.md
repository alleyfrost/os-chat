# M2 — 真机 UI 手测清单

日期：2026-10-__（首跑当天填）· 分支 `main` · 依据 `specs/2026-10-10-m2-share-design.md`（§6 接线、§7 UI、§9 文案、§10 分工）

这份清单收的是**只有眼睛和手能验**的那一半。另一半（文本/文件互发、256MB、断点续传、校验失配、并发上限、
退避与清理的时间边界）由 `plans/2026-10-10-m2-osshare.md` Task 13 的 `scripts/m2/integration_local.sh` 断言，
不在这里重复——逐条对照见 §13。

分工约定：实现方（agent）手里的门只有 `cargo test -p app --lib`、`npm --prefix crates/app/ui test`、
`npm run build`、`scripts/m2/ui_budget.sh` 与 Plan A 的集成脚本；**没有一项能证明「这扇窗长什么样、说得像人话」**。
WKWebView 不暴露 CDP，agent 无法自证 UI（M1 同口径）。所以下面 36 条逐条由用户在真机上跑，
每条给「操作 / 期望 / 判定」，命令可整段复制。截图与日志归档见 §14。

拓扑（同一台 macOS，三个 `OSCHAT_DATA_DIR` 隔离出三台设备，走 M1 已部署的公网链路）：

```
app      dev-1  玻璃主窗（人类界面）              $HOME/oschat-m2-ui/app
osctl    dev-2  常驻 serve --share（陪练）        $HOME/oschat-m2-ui/d2
osctl    dev-3  常驻 serve --share（会被杀掉：离线排队 / 部分送达 / 失败态都用它）  $HOME/oschat-m2-ui/d3
       │
       ├─ 控制面与匹配码：https://oschat.alleyfrost.cn/intro（编译期默认，不需要任何环境变量）
       └─ 组网中转：tcp://47.98.111.161:11010 + wss://oschat.alleyfrost.cn/easytier/
```

三台设备同机跑，靠各自的 **overlay 虚 IP** 区分；hostname 与虚 IP 由 intro 按入网顺序发号，
**以 `joined as dev-N <ip>` 那行为准**（下面写 dev-2/dev-3 只是预期，不是断言）。

---

## 0. 前置（先跑一遍再开始；会话按下面每条现开，不预定五个）

```bash
cd <仓库根>

# 1) 前端门与产物（app 编译期要读 ui/dist）
npm --prefix crates/app/ui install
npm --prefix crates/app/ui test        # 期望：41 条全绿（Task 8 修复轮 1 后；主体是 39）
npm --prefix crates/app/ui run build   # 期望：生成 dist/，无 error

# 2) Rust 门与预算门
cargo test -p app --lib                # 期望：24 条全绿
bash scripts/m2/ui_budget.sh           # 期望：UI BUDGET PASS

# 3) 两个二进制。debug 构建：app 侧 tracing 在 dev profile 才是 debug 级，日志够看。
#    app 必须带 `--features custom-protocol`：不开这条时 dev 与 release 都走 tauri 的 dev 分支，
#    窗口永远加载 devUrl（127.0.0.1:1420），而 `cargo run` 不会跑 beforeDevCommand
#    ⇒ 起来是**白屏**，那是构建口径问题不是界面缺陷（osctl 是命令行，不带 feature 照常）。
cargo build -q -p osctl
cargo build -q -p app --features custom-protocol

# 4) 专用数据目录（绝不碰 ~/Library/Application Support/oschat——那是真凭证）
M="$HOME/oschat-m2-ui"
rm -rf "$M" && mkdir -p "$M/app" "$M/d2" "$M/d3"

# 5) 控制面活着探针：401 = 服务在跑且不耗配额
curl -i -s https://oschat.alleyfrost.cn/intro/v1/circles/anyname/roster | head -1
```

判定：五步全绿/全对才继续。第 5 步拿不到 401（连不上、502）→ 先按 `m1-deploy-vps.md` §5 排查 nginx 与
systemd，**不要在带病的控制面上测 UI**——那时得到的「匹配码不存在」是环境问题，不是界面问题。

后续每个终端里先设两个变量（本文档所有命令都假定它们存在）。
**必须先 `cd <仓库根>` 再设 `$O`**：它是相对 `$PWD` 的路径，从别的目录设下去不报错，只是后面每条 `$O` 都指到一个不存在的文件：

```bash
cd <仓库根>
export M="$HOME/oschat-m2-ui"
export O="$PWD/target/debug/osctl"
```

如果 256MB 那一节（U15）在 debug 构建下慢到不可忍受，改跑
`cargo build -q --release -p app -p osctl` 并用 `target/release/osctl`；release 起 app 前必须先
`npm --prefix crates/app/ui run build`（同一份 dist）。切换构建档不会改变任何一条的判定标准。

---

## 1. 首屏与零配置（未入网）

```bash
env OSCHAT_DATA_DIR="$M/app" cargo run -q -p app --features custom-protocol
```

- [ ] **U1 空目录起窗。** 期望一扇透明玻璃窗：顶栏只有 `oschat` + 两个输入框（占位文案
      「这台设备的名字」「6 位匹配码」）+「创建圈子」「加入圈子」+ 右侧一个灰掉的「刷新名单」；
      左栏一句话「还没有圈子。在上方起个名字，或填另一台设备的匹配码。」；
      右栏「还没有消息。发一条试试。」；底部 textarea 与「附件…」「发送」全禁用，
      hint 是「还没连上圈子」。
      **判定**：顶部出现红字错误条 = FAIL——未入网是初始态不是故障（Task 6 裁决 K：`pull()` 必须吞掉
      `NET_NOT_READY`）。这条是整个 §1 的核心判据。
- [ ] **U2 零配置计数。** 整窗只有 **2 个输入框**（发送框的 textarea 是内容，不是配置面）。
      **判定**：出现第 3 个输入框、任何开关/下拉/主题按钮 = FAIL（spec §7 的 P0 破口）。
- [ ] **U3 拖窗与双击。** 按住顶栏空白带（`oschat` 与「刷新名单」之间）拖动 → 窗口跟着走；
      双击同一处 → 最大化/还原。
      **判定**：双击有效但**拖不动** → `capabilities/default.json` 少 `core:window:allow-start-dragging`
      （Task 7 Step 7；`window:default` 里有 `internal_toggle_maximize` 但没有 `start_dragging`，
      所以这个症状组合是该权限缺口的签名，别去查 CSS）。两处都无反应 → 看 `.dragfill` 上有没有
      `data-tauri-drag-region`。
- [ ] **U4 玻璃底。** 面板应透出桌面壁纸/桌面颜色（macOS vibrancy + `transparent: true`）。
      **判定**：整窗死黑不透明 = `apply_vibrancy` 或 `transparent` 没生效（Task 2/4）；
      能透出但文字对比度不够读不清 = 记下来交设计判，不阻塞本里程碑。
      非 macOS 平台（Linux 走 `data-platform='linux'` 的深灰渐变底）只抽查这一条，观感以「自洽不崩」为准。
      **冷启动首帧另记一条观察（Task 7 评审的连带事实，不判 FAIL）**：`circle_status` 返回之前
      `data-platform` 是 `unknown`，于是首帧是「深灰渐变 + 顶栏内缩 14px」，返回后才切成
      「透出毛玻璃 + 内缩 84px」。macOS 上这会表现为一次可感知的底色变化与顶栏内容下移。
      目视确认：跳动是否在**一次**之内完成、有没有停在 `unknown` 下不来（停住 = `circle_status` 失败，
      那是另一条问题，按 §1 的红字判据查）。把「看到了/没看到」写进 U4 的归档说明。

## 2. 入网（创建 / 加入 / 匹配码负路径）

- [ ] **U5 app 创建圈子。** 在「这台设备的名字」填 `阿桃` → 点「创建圈子」。
      期望顶栏切成 joined 形态：圈子名（`oschat-xxxxxxxx`）、显示名、一个点（装配中可能先灰后绿）、
      `在线 0/0`、一张 6 位码。左栏文案先「正在连接圈子…」后「圈子里还没有别的设备…」。
      另开终端核对凭证落盘（**只看，不抄**）：
      ```bash
      ls -l "$M/app"                     # 期望 oschat.toml 是 0600、目录 0700
      ```
      **判定**：权限不是 0600/0700 = FAIL（Plan A Task 2 的 config 语义）。
      截图里出现 `oschat.toml` 的**内容** = 这份归档不交付（凭证纪律）。
- [ ] **U6 两台陪练入网 + 起常驻 serve。** 匹配码是一次性的，所以第二台之前先重签一张：
      ```bash
      env OSCHAT_DATA_DIR="$M/d2" $O join <顶栏那 6 位码> --name Studio-B    # 期望 joined as dev-2 10.77.0.x
      env OSCHAT_DATA_DIR="$M/app" $O code refresh                          # 期望 code: <新6位> (expires …)
      env OSCHAT_DATA_DIR="$M/d3" $O join <新码> --name Studio-C             # 期望 joined as dev-3 10.77.0.y
      env OSCHAT_DATA_DIR="$M/d2" $O serve --share >"$M/serve_d2.log" 2>&1 & echo $! > "$M/d2.pid"
      env OSCHAT_DATA_DIR="$M/d3" $O serve --share >"$M/serve_d3.log" 2>&1 & echo $! > "$M/d3.pid"
      grep -h 'SHARE ready' "$M"/serve_d*.log                                # 期望两行
      ```
      `code refresh` 跑在 `$M/app` 上是有意的：那是 app 自己写的凭证，osctl 用同一个 `OSCHAT_DATA_DIR`
      就能以同一台设备身份操作（Plan A 早就定下的注入口）。它不影响正在运行的窗，也**不会改顶栏那张码**——`circle_status` 只在启动与创建/加入时读盘，运行中的窗不重取（`store.js` 只有那三处调用点）。
      期望界面：左栏在几秒内自己长出两行（绿点、RTT 数字、`Studio-B`/`Studio-C`），
      顶栏 `在线 2/2`，**不需要点「刷新名单」**。
      **判定**：必须手点「刷新名单」才出现 = FAIL（Plan A §8.1 的唤醒闭环没接上）；
      超过 5s 才自己长出来 = 记下秒数判 FAIL（M1 的 60s 轮询老毛病）。
      顶栏那张 6 位码**此刻仍显示旧的那张，这是正常形态不是 FAIL**；新码以 `code refresh` 打印的那张为准。
- [ ] **U7 app 走「加入」路径。** 先 **Cmd-Q 完全退出**第一扇窗（两扇同名窗会分不清哪条是哪条；
      两个进程本身可以共存，但别在清单里这么干）。
      ```bash
      mkdir -p "$M/app2" "$M/seed"
      env OSCHAT_DATA_DIR="$M/seed" $O create --name MBA-Seed     # 期望 circle created + code: <6位>
      # seed 必须落在**另一个目录**：$M/app2 里只要已有凭证，窗一起来就是 joined（U9 与裁决 E），
      # 「加入」表单永远不出现，本条要验的那次兑换也就从来没发生过。
      env OSCHAT_DATA_DIR="$M/app2" cargo run -q -p app --features custom-protocol           # 未入网首屏 → 填名字 + 填那张码 → 「加入圈子」
      ```
      期望：顶栏进 joined，圈子名与 `grep network_name "$M/app2/oschat.toml"` 的取值一致
      （**只 grep 这一个键**：`oschat.toml` 里 `secret` 是明文凭证，`cat` 它会把圈子密钥打进终端；
      这条也不许截图，见 §14 的「凭证纪律（硬性）」）。
      测完 Cmd-Q，再按 U1 的命令起回 `$M/app` 那扇。
- [ ] **U8 匹配码负路径文案。** 在**另一个空目录**的未入网首屏试（U7 跑完的 `$M/app2` 已经 joined，拿它测只会看到表单不出现；
      `mkdir -p "$M/app3"` 后用 `env OSCHAT_DATA_DIR="$M/app3" cargo run -q -p app --features custom-protocol` 起一扇——
      这扇在这几试之后**仍停在未入网首屏**，U19 的拖拽测的就是它）：
      ① 码填 `000000` → 期望红字「匹配码不存在，请核对后重试」；
      ② 显示名留空 → 期望「创建圈子」「加入圈子」**都是禁用态**（前端就拦住，不发请求）。
      ③ 码填 `12345`（少一位）→ 期望红字「匹配码要正好 6 位数字，请核对后重试」，
      且**这一发不出网**：形态判据排在 `join_at` 最前（M4j-T2），intro 侧不该看到这条请求，
      所以看到的既不是「匹配码不存在」也不是「服务暂时不可用」。
      **判定**：出现英文串、`404`、HTTP 细节 = FAIL（P4：只有表驱动中文出界）。
      不要为了测「已过期」去改 intro-svc 的库——那条文案 M1 已实跑（`m1-deploy-vps.md` §7 步骤 2），
      UI 侧只验它和 osctl 用的是**同一张表**（Task 1 的搬运没造出第二处文案）。
- [ ] **U9 已有凭证时不再出现入网表单（裁决 E 的界面形态）。**
      ```bash
      env OSCHAT_DATA_DIR="$M/app" cargo run -q -p app --features custom-protocol     # 目录不删
      ```
      期望：直接进 joined 形态，两个输入框不出现。
      **判定**：`本机已经连上圈子了。要换一个圈子请先退出本程序，再用 osctl 重新加入`
      这句只应在**连点两次**创建/加入时短暂闪现（防连点的兜底）；常驻显示 = FAIL（`has_hub` 判定跑偏）。

---

## 3. 文本消息

约定：每条现场内容带一个时刻标记（`$(date +%H%M)`），这样 §14 的截图和 `osctl inbox` 的行能互相对上。

- [ ] **U10 单发（app → d2）。** 左栏点 `Studio-B` → 发送框输入 `UI-<HHMM> 你好` → ⌘↵。
      期望：右栏立刻出现一条**右侧**气泡，内容逐字一致；时间戳「今天 HH:MM」。
      **文本条目就是气泡 + 时间戳，没有 chip**（spec §7 只给文件卡片定了 chip，Task 8 照此实现）。
      所以本节验内容/归属/时间戳，三态到 §4 与 §8 用文件卡片验。
      对方侧核对：
      ```bash
      env OSCHAT_DATA_DIR="$M/d2" $O inbox --peer dev-1 | tail -3
      ```
      期望出现一行 `INBOX … text … dev-1 …`，READ 列为 0。
      **判定**：界面有气泡但 `inbox` 查不到 = FAIL（界面无中，但库里没落——两端各判一次）；
      库里有一条但界面出现两条 = FAIL（`upsertInbox` 的 id 去重没起作用）。
- [ ] **U11 发给全部 = 两张卡，不是汇总。** 左栏点「全部设备」→ 发 `全部-<HHMM>`。
      期望：右栏出现**两张**同内容气泡，各自上方 `.who` 一行分别是 `Studio-B` / `Studio-C`。
      **判定**：两张合并成一张 = FAIL。文本没有 chip，所以「两张各自独立演化」这里看不见——
      那是 U27 用文件卡片验的东西；别在文本上判「状态跟随」。
      看到「重复两张」判成 bug 是这份清单最容易被误读的地方——它就是 spec §5.2
      「『发给全部』展开成 per-target 行」的界面真相。
- [ ] **U12 对方发进来（d2 → app）。**
      ```bash
      env OSCHAT_DATA_DIR="$M/d2" $O send dev-1 --text "进来-<HHMM>" --wait 30
      ```
      期望：app 右栏几秒内长出**左侧**气泡；如果当前会话不是 Studio-B，Studio-B 那行右上角标 +1。
      **判定**：气泡出现了但角标没动（当 active ≠ dev-2）= FAIL
      （`inbox:new` 没接到，或 Rust 没补发带新计数的 `peers:changed`——Task 5 的裁决 F）。
- [ ] **U13 时间戳跨天。** 挑一条历史文本（app 关闭时改库）：
      ```bash
      sqlite3 "$M/app/data.sqlite" "UPDATE inbox SET received_at = received_at - 86400000 WHERE id='<那条 id>';"
      ```
      期望显示「昨天 HH:MM」；再减一天（累计两天）→ `MM-DD HH:MM`；
      减到上一年（`- 31536000000`）→ `YYYY-MM-DD HH:MM`。
      **判定**：出现 `NaN`/`Invalid Date`/`今天` 挂在一周前的条目 = FAIL（format.js 兜底或跨月分支）。
      跨月/跨年分支各看一次即可；跑完把**改了多少就加回多少**（减过一天补 `+ 86400000`、两天补 `+ 172800000`、一年补 `+ 31536000000`；只补 86400000 会把改过两天/一年的那条永久留在旧日期里，后面每一节的时间戳都跟着错），
      免得后面的节被带偏。

## 4. 文件与进度

- [ ] **U14 小文件 + 两端哈希。**
      ```bash
      echo hello > "$M/tiny.txt"          # 6 字节
      ```
      左栏选 Studio-B → 点「附件…」→ 选它。期望卡片出现：文件名 `tiny.txt`、大小 `6 B`、chip 走到「已送达」。
      ```bash
      ID=$(env OSCHAT_DATA_DIR="$M/d2" $O inbox --peer dev-1 | awk '$1=="INBOX" && $3=="file" {print $2}' | tail -1)
      P=$(env OSCHAT_DATA_DIR="$M/d2" $O inbox --path "$ID" | awk '$1=="BLOB"{print $3}')
      shasum -a 256 "$M/tiny.txt" "$P"     # 期望两个哈希逐字相同
      ```
      **判定**：6 字节显示成 `0 B` = FAIL（formatSize 的 <1KB 分支被写成整除）；
      显示成 `0.0 KB` 同样 FAIL。哈希不同 = **后端事故**，立刻停手并归档 `serve_d2.log`（Plan A 的 G1/校验门被破了）。
- [ ] **U15 256MB 与进度条手感。**
      ```bash
      dd if=/dev/zero of="$M/big.bin" bs=1m count=256
      shasum -a 256 "$M/big.bin"
      ```
      左栏选 Studio-B → 附件选它。期望：卡片大小显示 `256 MB`（`format.js` 只对 <10 的值留一位小数，`256.0 MB` 是永不出现的期望串）；进度条从 0 平滑爬到满，
      **肉眼看不到逐帧抖动**（Rust 侧已按 `PROGRESS_MIN_INTERVAL=100ms` 节流，界面不该拿到 10Hz 以上的更新）；
      结束后 chip「已送达」。
      ```bash
      ID=$(env OSCHAT_DATA_DIR="$M/d2" $O inbox --peer dev-1 | awk '$1=="INBOX" && $5+0>100000000 {print $2}' | tail -1)
      P=$(env OSCHAT_DATA_DIR="$M/d2" $O inbox --path "$ID" | awk '$1=="BLOB"{print $3}')
      shasum -a 256 "$M/big.bin" "$P"
      ```
      **判定**：进度条一路跳到 100%（看不见过程）= 记 FAIL 并附一段录屏——那是节流没生效的证据；
      条子在动但数字/宽度偶尔回退 = FAIL（`upsertOutbox` 用了错的复合键，进度串台）。
      哈希不一致同 U14：停手归档，不是 UI 的事。
- [ ] **U16 重启不显示陈旧百分比。** 上面那条大文件正在发送中时 **Cmd-Q 退出 app**，等 3 秒再起。
      期望：那张卡回来时 chip 是「排队中」「发送中」或「已送达」**三者之一且不带数字**，**没有 47% 之类的旧百分比**
      （进度只在内存态，spec §6；`sending` 是状态先行落库的产物——`outbox_due` 连 `sending` 一起捞，重启后由冲刷环接管，所以它合法）。
      **判定**：重启后带着一路上一次的百分比 = FAIL（内存态漏进了 DTO，或在库里被持久化了）。

## 5. 拖拽进窗

- [ ] **U17 拖入即发送。** 从 Finder 拖一个文件进窗口 → 期望遮罩「松手，发给 <当前会话名>」亮起 →
      松手 → 遮罩消失 → 卡片出现，且目标就是左栏当前选中的那台（不是「最近一台」也不是「全部」）。
- [ ] **U18 一次拖多个。** Finder 里框选 3 个文件一起拖入 → 期望 3 张卡**按序**出现（串行 `sendFile`，
      一张一个回包），不是三张同时闪出来。
- [ ] **U19 未入网时拖入不发送。** 用 U8 那扇**还没加入**的 `$M/app3` 窗拖文件进去
      （`$M/app` 从 U5 起、`$M/app2` 从 U7 起都已 joined，拿它们测不出「未入网」这一半）。
      关了也不要紧：`$M/app3` 里从没落过凭证，按 U8 的命令重开一扇仍是未入网首屏。
      期望遮罩**不亮**、右栏什么都不多。
      **判定**：遮罩在未 ready 时也亮 = FAIL（Task 8 的 `dropping = phase !== 'leave' && ready`）；
      亮了但松手报错红字 = FAIL（应静默丢弃而不是把「你没入网」骂一遍）。
      若**连 enter 回调都没有**（怎么拖都不亮、U17 也测不了）：先确认 `tauri.conf.json` 的
      `dragDropEnabled: true` 在（Task 2 已写），再确认前端跑的是 Task 8 之后的 `ui/dist`
      （改过 CSS/组件却忘了 `npm run build`，窗里还是旧包——这是最容易误判成「拖拽坏了」的原因）。

---

## 6. 另存（系统保存面板与写入边界）

- [ ] **U20 另存到桌面。** 找一条**收件**文件条目（U14/U15 的反方向：d2 发给 app 的那个）。
      没有就造一条——文件是**位置参数**，不是 `--file`：
      ```bash
      env OSCHAT_DATA_DIR="$M/d2" $O send dev-1 "$M/tiny.txt" --wait 30
      ```
      点卡片上的「另存到…」→ 期望系统保存面板出现且**默认文件名 = 原文件名** → 存到桌面 →
      界面无红字，桌面那个文件哈希与源头一致。
      **判定**：面板根本不出现 = `dialog:default` 权限没给（Task 2/7 的 capabilities）；
      面板出现、选完之后什么都没发生 = `host.js` 的注入断了（`main.js` 是唯一 import plugin-dialog 的地方）；
      默认文件名变成 `undefined`/空 = `chooseDest(row.fileName || row.id)` 的兜底没走。
- [ ] **U21 另存进自己的数据目录必须被拒（裁决 H）。** 保存面板里按 ⌘⇧G，输入
      `$HOME/oschat-m2-ui/app`，文件名随便 → 保存。
      期望：红字「不能保存到 oschat 自己的数据目录里」；该目录里**没有**多出这个文件；
      `oschat.toml` / `data.sqlite` 一切照常（窗继续能用，后续测试不受影响）。
      ```bash
      ls "$M/app"
      ```
      **判定**：文件真的写进了数据目录 = **最高级 FAIL**（这是「按前端给的字符串写盘」的唯一一条命令，
      边界没守住等于把 oschat.toml 当可覆盖文件）。这条比观感重要，别因为窗还能用就放过。

## 7. 未读角标

- [ ] **U22 角标出现与进会话清零。** 左栏选「全部设备」（这样任何会话都不会被自动标读）→
      ```bash
      env OSCHAT_DATA_DIR="$M/d2" $O send dev-1 --text "角标-<HHMM>" --wait 30
      ```
      期望：Studio-B 那行右上角标 1，「全部设备」那行角标也 1（汇总）。
      点进 Studio-B → 期望几秒内**两处**角标都消失（气泡仍在，只是不再算未读）。
      **判定**：进会话后角标还挂着 = FAIL（Task 8 的 `watch` 没建、或 `all` 条件写反）；
      进会话后**消息也不见了** = FAIL（把 `read` 当成 `deleted` 用了，Task 5 的两条命令语义被混了）；
      只有 Studio-B 清了、「全部设备」还挂着 = FAIL（Rust 没在 `inbox_mark_read_by_peer` 后补发 `peers:changed`，
      那是 Task 5 裁决 F 的活，不是前端该补的）。
- [ ] **U23 「全部设备」视图不自动清零。** 停在「全部设备」里，让两台各发东西进来：
      ```bash
      env OSCHAT_DATA_DIR="$M/d2" $O send dev-1 --text "A1" --wait 30
      env OSCHAT_DATA_DIR="$M/d3" $O send dev-1 --text "A2" --wait 30
      env OSCHAT_DATA_DIR="$M/d2" $O send dev-1 --text "A3" --wait 30
      ```
      期望：角标停在 **3**（不因为「气泡已经看得见」就自己清），三条都在右栏。
      然后点进 Studio-B → 它的 2 清掉，「全部设备」跟着变 1。
      **判定**：在 all 视图里角标自己归零 = FAIL（spec §7 左栏唯一的信息被抹掉，等于永久失明）。
- [ ] **U24 后台标读失败是静默的（裁决 K 的后台半边）。** 停在「全部设备」，让 d2 发一条进来，
      再等 10s（这期间 app **一条标读都不会发**——停在「全部设备」时自动标读整条不跑，正是 U23 钉住的形状，
      M5 之后 `store.js:198` 的 watch 条件是 `r.fromHostname === state.active`，面板关着时 `active=null`
      匹配不到任何 hostname，所以不需要 `!== ALL` 那道显式门），然后在另一终端直接删库里那条：
      ```bash
      ID=$(env OSCHAT_DATA_DIR="$M/app" $O inbox --peer dev-2 | awk '$1=="INBOX" && $7+0==0 {print $2}' | tail -1)
      sqlite3 "$M/app/data.sqlite" "DELETE FROM inbox WHERE id='$ID';"
      ```
      期望：**不出现红字**。界面上那条气泡**这轮不会消失**（没有事件源，运行中也没有周期重取），
      重启窗之后它不再回来 = 存储侧 `deleted`/查询口径正常。
      **判定**：出现「这条记录已经不在了」= FAIL——后台动作把错误糊到了界面上；
      用户什么都没做，就不该被骂（红字只服务用户点出来的动作）。
      本条不测红字的种类，只钉「后台路径的错误不糊到界面」——
      `store.test.js` 的「后台标读失败」一条已经在自动门里钉过同一语义。

---

## 8. 三态、离线排队与部分送达（spec §9 的三态收敛）

- [ ] **U25 离线排队：无用户动作，也无红字。** 本节一律用**文件**（chip 长在文件卡片上，文本看不到状态）。
      ```bash
      kill "$(cat "$M/d3.pid")"          # d3 下线
      echo queued > "$M/q.txt"
      ```
      等左栏 Studio-C 的绿点变灰（几秒内；「刷新名单」能立刻逼出状态）。
      app 左栏选 Studio-C → 附件 `$M/q.txt`。
      期望：卡片 chip 停在「**排队中**」；没有红字、**没有重试按钮**
      （排队是自动恢复态，给它一个按钮等于告诉用户「你得管」）。
      顺带记一条 M2 的界面口径：此刻同一目标上的**文本**条目只有时间戳「待发送」，没有 chip——
      文本/文件的状态表达不对称是 spec §7 的原样实现，差异已进 Task 10 的 M4 欠账表，
      **不要**在现场临时给文本补一个 chip（那会多出第三种状态表达，与 Task 8 的分工注释冲突）。
      **判定**：出现「失败：…」= 记下 chip 后半句原文（Plan A 把 `no-overlay-route` 的 user_copy
      写成「对方设备当前不可达（离线或未组网），已排队等待自动重发」——它描述的是排队，
      若界面把它挂成失败态，就是 chip 的 state 与 token 串了）；出现重试按钮 = FAIL（`state==='failed'` 才渲染它）。
- [ ] **U26 上线补达 ≤5s（G6 的界面半条）。** d3 还下线着、U25 那条还排着的时候：
      ```bash
      T0=$(node -e 'console.log(Date.now())')
      env OSCHAT_DATA_DIR="$M/d3" $O serve --share >"$M/serve_d3b.log" 2>&1 & echo $! > "$M/d3.pid"
      for i in $(seq 1 20); do grep -q 'SHARE ready' "$M/serve_d3b.log" && break; sleep 1; done
      # inbox_list 是 received_at **降序**，所以最新那条在 head 不在 tail；
      # §3 的「全部-<HHMM>」那条文本早已落在 dev-3 库里，取 tail 会拿几小时前那条去减 T0，得一个大负数。
      R=$(env OSCHAT_DATA_DIR="$M/d3" $O inbox --peer dev-1 | awk '$1=="INBOX" && $6+0>0 {print $6}' | head -1)
      if [ -z "$R" ]; then echo "未触发：d3 的库里还没有 dev-1 的收件事件——本条判未触发，别接着算 Δms"; fi
      # 空 R 喂进 node 得到的是**大负数**（`Number("")=0`，Δ = -T0），看着像超时其实什么都没测到，
      # 所以下面这行必须关在 if 里；`[ -n ] && node …` 的写法在 R 为空时会返回非零，别省这一步。
      if [ -n "$R" ]; then node -e 'console.log("Δms =", Number(process.argv[2]) - Number(process.argv[1]))' "$T0" "$R"; fi
      ```
      期望：app 里那张「排队中」的卡**自己**变「已送达」（谁都不必点）；d3 的库里出现了那条；
      `Δms` ≤ 5000。
      **判定**：Δ ≤ 5000 且界面自己翻新 = PASS。Δ 超了 → 记下秒数判 FAIL（Plan A 的门是事件驱动冲刷，
      走成轮询就会在这里露出来）。界面已送达但 d3 库里查不到 = FAIL（状态与库两份真相，取库）。
      注意：d3 离线期间 outbox 按 `30s → 600s` 退避（Plan A 阈值，别在清单里调），
      所以**不要**用「d3 一直不上线」去测排队时长——上线冲刷才是本条的判定点。
- [ ] **U27 部分送达 = 逐设备两张卡。**
      ```bash
      kill "$(cat "$M/d3.pid")"
      ```
      app 左栏选「全部设备」→ 附件一个文件（`echo part > "$M/p.txt"` 再选它）。
      期望：两张卡，`.who` 分别是 Studio-B / Studio-C；Studio-B 那张走到「已送达」，
      Studio-C 那张停「排队中」。**界面上没有「部分送达」这四个字**——它是两张卡各自的态，
      这就是 spec §9「部分送达（逐设备）」的实现口径（裁决：不造汇总条，汇总条要么说谎要么过时）。
      再按 U26 起回 d3 的 serve → Studio-C 那张自己变「已送达」。
      **判定**：出现一句「部分送达」的汇总横幅 = FAIL（多出来的状态必然与逐设备状态打架）；
      两张卡状态跟着一起变 = FAIL（Task 6 的 `out:${id}:${target}` 复合键写错）。

## 9. 断网恢复与重启

- [ ] **U28 本机断网 → 恢复（你来按，agent 不代跑）。** 系统设置 → Wi-Fi 关闭（或拔网线）。
      命令行等价（先查接口名，别照抄 `en0`）：
      ```bash
      networksetup -listallhardwareports | awk '/Wi-Fi|AirPort/{getline; print $2}'
      networksetup -setairportpower <上面那个> off      # 恢复：同命令换 on
      ```
      期望（断网后 30~90s 内——overlay 有缓存，别期待秒变）：
      - `在线` 从 `2/2` 掉到 `0/2`（名单是事件驱动刷新的，这一条会动）；
      - **顶栏绿点保持绿色、不出现灰字——这是设计如此，判 PASS**。`ready` 只有一个来源：
        本机有没有 Hub（`has_hub`）。拔网线不拆 Hub，而 `errorCopy` 只在装配失败时才置位，
        断网走不到那条路径。「掉线把绿点变灰」今天**没有实现可钉**，已记进 §13；
      - 此时继续发消息：textarea 仍可用，发出去的进入排队（文件卡片 chip「排队中」，
        文本条目时间戳「待发送」——同 U25 的口径）。
      恢复网络后期望：`在线` 回 `2/2`、排队的卡在 ≤5s 内自己「已送达」（同 U26 的冲刷路径）。
      **判定**：断网导致窗崩/白屏/整窗消失 = **最高级 FAIL**（spec §5.3「app 必须能起来」的姊妹要求：
      不能因为掉线就死）；断网期间出现**红字**（`notice`）= FAIL（装配重试是后台路径，裁决 K：
      用户什么都没做就不该被骂）；`在线` 一直 `0/2` 且**手点「刷新名单」也回不来** = FAIL（名单刷新坏了）；
      恢复后卡一直「排队中」直到手点重试 = FAIL（冲刷环没被上线事件叫醒）。
- [ ] **U29 重启后不重复画同一张卡。** 断网恢复做完后 Cmd-Q 再起 app。
      期望：收件历史仍在（SQLite），发件卡回来且**一条一张**（按 `id|target`）。
      **判定**：同一条消息重启后出现两张 = FAIL（`outbox_list` 的一次拉齐 + `upsertOutbox` 去重）；
      收件历史没了但没弹横幅 = FAIL（那说明库被动过而恢复语义没走——顺手按 §10 查一下目录）。

---

## 10. 恢复横幅（SQLite 损坏重建）——破坏性，只在 `$M/app` 里做

- [ ] **U30 损坏重建走横幅，不弹窗，blob 一个不丢。**
      ```bash
      # 1) 先确认自己没跑错目录：必须同时列出 oschat.toml 与 data.sqlite
      ls "$M/app"
      # 2) 记下重建前有几个 blob
      find "$M/app/blobs" -type f | wc -l
      # 3) Cmd-Q 完全退出 app，然后把库写成垃圾
      printf 'not a database at all' > "$M/app/data.sqlite"
      env OSCHAT_DATA_DIR="$M/app" cargo run -q -p app --features custom-protocol
      ```
      期望：窗**正常起来**；顶栏下方一条横幅：
      「本机记录库损坏过，已自动重建：文件都还在，收发历史需要重新同步。」+「知道了」按钮；
      点「知道了」→ 横幅消失。
      ```bash
      ls "$M/app" | grep '^data.sqlite.corrupt-'                 # 期望至少一个
      find "$M/app/blobs" -type f | wc -l                        # 期望与步骤 2 的数字一致
      sqlite3 "$M/app/data.sqlite" "SELECT count(*) FROM inbox;" # 期望 0
      ```
      **判定**：以**弹窗**形式提示 = FAIL（spec §7 要求一次性横幅，不抢焦点）；
      blob 数变少 = **最高级 FAIL**（恢复路径把用户的文件删了，这条判负就不用往下测了）；
      没有 `data.sqlite.corrupt-<ts>` 文件 = FAIL（直接覆盖而不是重命名，回滚证据丢了）；
      横幅在点掉之后本次运行又出现 = FAIL（banner 是内存态）。
- [ ] **U31 恢复事实属于那一次装配。** 再 Cmd-Q 起一次（什么都不改）。
      期望：**不再有横幅**，顶栏下方干净（`store:recovered` 只在重建发生的那一次 bootstrap 里为真）。
      **判定**：每次都弹横幅 = FAIL（把一次性事件当成了持久标记）。
      测完本节注意：`$M/app` 的收发历史此刻是空的，继续 §11 之前先随便发两条进来。

## 11. 前向兼容：读不懂的条目类型

- [ ] **U32 注入一条未知 kind（app 关闭时跑；schema 逐字来自 spec §5.2）。**
      ```bash
      # Cmd-Q 退出 app
      sqlite3 "$M/app/data.sqlite" <<'SQL'
      INSERT INTO inbox(id,kind,from_hostname,from_display,meta_json,size,received_at,read,deleted)
      VALUES ('probe-unknown','video','dev-2','Studio-B','{"kind":"video","duration":12}',1024,
              CAST(strftime('%s','now') AS INTEGER)*1000,0,0);
      SQL
      env OSCHAT_DATA_DIR="$M/app" cargo run -q -p app --features custom-protocol
      ```
      期望右栏最下方多一条**左侧**气泡：`.who` = `Studio-B`，正文两行——
      「不认识的条目类型，这条要更新版本才能读。」+ 原文摘要（那段 meta_json 的原文，超过 160 字截断加省略号）；
      **没有**「另存到…」（这条没有 blob），**没有**红字；左栏 Studio-B 的角标把它算进未读。
      **判定**：这条**根本不出现** = FAIL（前向兼容的反面：把读不懂的东西藏起来，用户永远不知道对方发过）；
      画成「一个已送达的文件」= FAIL（Task 8 注意 2：`needsUpgrade` 分支必须在 `kind` 分支之前）；
      显示 `undefined` / `[object Object]` = FAIL（`raw` 兜底没做）。
      长摘要截断单独看一眼就够（不要求造一条 5000 字的）。
      ```bash
      # 测完把探针清掉，免得它继续污染角标计数
      # Cmd-Q 退出 app 后：
      sqlite3 "$M/app/data.sqlite" "DELETE FROM inbox WHERE id='probe-unknown';"
      ```
- [ ] **U33 未知条目进「全部设备」汇总。** 重新注入（U32 的 INSERT 再跑一次）后切到「全部设备」：
      期望它仍在，`.who` 指出来源是 Studio-B。
      **判定**：只在某个会话视图里出现、在 all 里消失 = FAIL（`timeline` 的过滤条件写歪）。

---

## 12. 观感与文案抽查（一次过，五分钟）

- [ ] **U34 配置面只有两个。** 全程用下来找不到主题/字号/布局开关。有 = FAIL（P0）。
- [ ] **U35 不卡。** 拖窗移动、滚一段长历史、发一个 256MB 的同时再发文本。
      期望观感上不出现明显掉帧（CSS 层没有 `backdrop-filter`：透明 webview 背后本来没有内容可糊，
      那条属性在这里只会白烧 GPU；系统毛玻璃由 vibrancy 在窗口底下算一次）。
      明显卡顿 → 记下机型/GPU 占用截图归档，**不阻塞判定**（Plan B 不设帧率门，Plan A 的门是 RSS）。
- [ ] **U36 文案抽查。** 对着下表看现场出现过的**每一句**：任何一格被命中时，句子里不得出现
      `no-overlay-route` 这类 kebab token、`DataPlaneError`/`os error -110` 这类上游原文、
      绝对路径、`undefined`/`NaN`。出现即 FAIL 并附截图——这是 P4 最接近用户的证据，比 24 条 Rust 测更硬。

      | 现场可能出现的句子 | 出处 |
      |---|---|
      | 还没有圈子。在上方起个名字，或填另一台设备的匹配码。 | DeviceList 空态（未入网） |
      | 正在连接圈子… | 同上（joined 但未 ready） |
      | 圈子里还没有别的设备。新设备入网后几秒内就会出现在这里，也可以点「刷新名单」。 | 同上（ready 且名单空） |
      | 还没有消息。发一条试试。 | Conversation 空态 |
      | 排队中 / 发送中 / 已送达 / 失败：<人话> | 文件卡片 chip 四态（界面标签，不是 token 表） |
      | ⌘/Ctrl + Enter 发送，文件可直接拖进窗口 / 还没连上圈子 | Composer hint |
      | 发给 全部设备 / 发给 <会话名> | 发送框 placeholder（跟随当前会话） |
      | 松手，发给 <会话名> | 拖拽遮罩 |
      | 本机记录库损坏过，已自动重建：文件都还在，收发历史需要重新同步。 | 恢复横幅 |
      | 不认识的条目类型，这条要更新版本才能读。 | 未知 kind 条目 |
      | 这条记录没有可保存的文件（可能已被清理） | `save_to` |
      | 不能保存到 oschat 自己的数据目录里 | `save_to`（裁决 H） |
      | 这条记录已经不在了 | `save_to` / `save_to_media` 竞态（M4l 之后逐行 `inbox_mark_read` 已退役，标读那条不再产这句话） |
      | 还没有连上圈子，正在重试；也可以先创建或加入一个圈子 | `NET_NOT_READY`（正常只出现在灰字状态位） |
      | 匹配码不存在，请核对后重试 / 匹配码已过期，请在创建设备上刷新 / 匹配码已被使用 / 圈子已满 / 尝试过于频繁，请稍后再试 / 设备凭证无效或无权操作，请在创建设备上重试 / 无法连接 intro 服务，请检查网络后重试 / 服务暂时不可用，请稍后重试 | 入网负路径（`osshare::onboard` 的表，与 osctl **同一张**）|
      | 匹配码要正好 6 位数字，请核对后重试 | 入网形态判据（M4j-T2；这一句**只在客户端**，服务端对形态错没有专属响应，只会说「不存在」；join 与盘上码的 refresh/revoke 同一句）|
      | 设备名不能是空的或只有空格与不可见字符，请换一个名字再试 | 服务端 `422 invalid_request`（M4k：原先折叠成「服务暂时不可用」——那是把输入错报成服务故障；可达站点是 create/redeem 的 `sanitize_display_name` 与 PATCH rename 三处）|
      | 本机已经连上圈子了。要换一个圈子请先退出本程序，再用 osctl 重新加入 | 裁决 E 守卫（只该闪现） |
      | 请先填一个显示名 | 空名守卫（按钮已禁用，正常走不到；出现即禁用逻辑漏了） |
      | 对方设备当前不可达（离线或未组网），已排队等待自动重发 / 链路写入超时，已排队等待自动重发 / 传输中途无响应，已保留进度等待续传 / 对方正在处理其他传输，稍后自动重发 / 文件校验不一致，已放弃续传整传重发仍未成功 / 对方版本过旧，请在接收端升级后重试 / 本机记录库已损坏并自动重建… / 本机存储读写失败… / 传输通道已关闭，正在自动重试 / 该设备不在当前圈子里，或已被移出 | `user_copy` 十句（只在「失败：<人话>」后半句与灰字状态里出现） |

## 13. 不在本清单里（已被自动门覆盖，别手测）

| 项 | 为什么手测不了 / 不必 | 归谁 |
|---|---|---|
| G2 的 1GB 档 | 单跑十几分钟，Plan A 已实跑归档 | `integration_local.sh` 之外的 1GB 单跑记录 |
| G3 断点续传（`offset>0` 而非整重传） | 界面只看得到「发送中」，看不见 offset | Plan A Task 13 的 G3 断言 |
| G4 校验失配 → 整传且只落一条 | 需要注入哈希失配 | 同上 |
| 并发 8 路上限 / `Busy` 快速失败 | 手测造不出 8 路并发 | `crates/osshare/tests/` 集成测 |
| 幂等（同 id 二次上传 `already_had`） | 前端无法造重复 id | 同上 |
| 退避 30s→600s 边界、attempts 累加 | 要时间注入 | osshare 单测（时间注入） |
| 孤儿 `tmp/*.part` 7 天清理、`delivered` 30 天回收 | 要时间注入 | 同上 |
| `secret` / `device_token` 不出 IPC | WKWebView 里 DevTools 不可用/不可靠；且归档时人工保证不贴 `oschat.toml` | Task 5 的泄露专测 |
| 收件箱软删（`inbox_delete`） | **M2 界面没有删除入口**：spec §7 的信息架构没列它。`ipc.inboxDelete` 与 `store.remove` 已写好并被 Task 6 的 store 测试覆盖，UI 出口记在 M4 欠账（Task 10 的 spec 回写） | Plan A 的 store 单测 |
| G7 RSS、G8 交叉编译门 | 不是界面 | Plan A |
| 断网时绿点变灰 / 灰字状态 / 顶栏那张码在运行中自己刷新 | **没有实现可钉**：`ready` 只取 `has_hub`，拔网线不拆 Hub；`errorCopy` 只由装配失败置位；`circle_status` 只在启动与创建/加入时读盘，运行中不重取 | 若将来要做「链路中断」指示，得先定义信号源（那是新接口，不是补 UI）→ Task 10 的 M4 表 |

## 14. 记录与归档

```bash
D="docs/superpowers/capture/m2-$(date +%Y-%m-%d)"; mkdir -p "$D"
screencapture -x "$D/U05-created.png"        # 文件名一律「U<编号>-<关键词>.png」
cp "$M"/serve_d*.log "$D/"                    # 陪练侧的契约行日志一起留
```

- 关键 PASS 各一张截图，**所有 FAIL 必须有截图**；断网/崩溃类附 app 侧日志片段。
- 起 app 时把日志落盘（debug 构建的 subscriber 已是 debug 级；若发现日志太薄，显式给一层）：
  ```bash
  RUST_LOG=app=debug,osshare=debug env OSCHAT_DATA_DIR="$M/app" cargo run -q -p app --features custom-protocol 2>&1 | tee "$D/app-run.log"
  ```
- 逐条判定结果直接写进 §15（跑的人改这份文档），原始文件留在 `capture/m2-<date>/`——沿用 M1 的采集纪律。
- **凭证纪律（硬性）**：归档里不得出现 `oschat.toml` 的**内容**、`secret`、`device_token`。
  6 位匹配码、`network_name`、虚 IP 可以出现（匹配码一次性且 24h 过期，不是凭证）。

## 15. 实跑记录（跑的人每验一条追加一行，36 行齐才算跑完）

| U | 判定 | 一句话备注 |
|---|---|---|

最后一行写汇总：`PASS __ / FAIL __ / 未触发 __`（三者相加必须等于 36；未触发要写明为什么，
且只能来自 §13 已认过的口径）。
