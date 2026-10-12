# M2 Plan B · app 侧收尾记录

**口径**：本文档登记 Plan B（`plans/2026-10-10-m2-app.md`）的收尾读数与欠账。后端逐门证据在
`m2-share-acceptance.md`（Plan A Task 14）；真机手测 36 条在 `m2-ui-checklist.md`（Task 9）。
三份互不重复：门在脚本里，界面在清单里，本文档只放**app 侧独有的读数与决定**。

**分工**：实现方跑构建/单元/集成/本文档；用户在真机上跑 36 条（WKWebView 不暴露 CDP，agent 无法自证 UI）。

> **收尾时点状态（2026-10-12）**：构建/单元/集成/门复跑全部实跑实填（§2）；
> `m2-ui-checklist.md` §15 实跑记录表当前已填 0/36——用户真机 run 尚未发生，
> 故 RSS 三数（Step 2）与手测分流（Step 4）在本轮登记为**未跑**并写明前置，不留空格。

## 1. 三条硬指标在 app 侧的落点

| 指标 | 门 / 观测 | 读数 | 归档 |
|---|---|---|---|
| 体积 | `scripts/m2/ui_budget.sh`（门，<204800B） | `GZIP_TOTAL=36334` | `app-gzip.txt` |
| 占用 | RSS **观测**（不设门，理由见 §4） | 未跑（等 §15 真机 run）：主进程 / WebContent / 合计三数需 app+两台 osctl 在线 60s、窗口内发起 256MB 传输、静置 10s 后采样；agent 无法驱动 WKWebView 窗口 | `app-rss.txt`（待真机 run 后生成） |
| 功能 | G1–G9 的界面半区 = `m2-ui-checklist.md` U1–U36 | 未跑（等 §15 真机 run）：PASS / FAIL / 未触发 三态均需用户逐条判定后填写 | `app-*.png`（待真机 run 后生成） |

后端门（G1–G9）不动，app 侧不重复测（Task 9 裁决 9-A）。
占用一行**口径与 Plan A G7 不同是刻意的**（G7 是门、这里是观测），理由见 §4，别让下一个人以为漏了一道门。
`app-m2-local-rerun.txt` 与 `app-m1-regress.txt` 里的 `rss=` 行是 **osctl 侧的 G7/M1 门读数**，不是本行的三数——
本行只收 app 主进程 / `com.apple.WebKit.WebContent` / 合计。

§15 真机 run 完成后，RSS 三数与 U 计数三态按 Task 9 §0/§2 的现场与裁决 10-B 的固定采样时机补进本表；
采样时机换过的读数与 G7 无从对照，不要采。

## 2. 收尾门复跑读数

```
npm --prefix crates/app/ui test   → ℹ tests 41 / ℹ pass 41 / ℹ fail 0（EXIT=0；41 为 Task 8 修复轮 1 后真值）
cargo test -p app --lib           → test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
bash scripts/m2/ui_budget.sh      → GZIP_TOTAL=36334 / UI BUDGET PASS: 36334B < 204800B（依赖只有 vue 本体，无组件库）
cargo test --workspace            → EXIT=0；31 个 `test result:` 套件行，合计 176 passed; 0 failed
cargo check -p app --all-targets  → EXIT=0；日志内 warning 计数 = 0
scripts/m2/integration_local.sh   → EXIT=0（尾部 `GATES: G1 G2 G7 G3 G4 G6 G5` / `CLEANUP OK: 无残留进程` / `INTEGRATION PASS`）
scripts/m1/integration_local.sh   → EXIT=0（尾部 `INTEGRATION PASS`；M1 契约行回归）
release build 耗时                → 热缓存（增量，本次实跑归档）：Finished in 11.91s / real 11.949s，EXIT=0，
                                    裸二进制 target/release/app = 49004896B；
                                    不含热缓存：**非本档归档运行**——引用控制方派发前预检实测 1m24s（exit 0，同命令）。
```

原样贴，不转述、不删减（同 Plan A Task 14 的采集纪律）。归档文件（均在
`docs/superpowers/capture/m2-2026-10-12/`）：构建与体积 `app-gzip.txt`、`app-release-build.txt`（含 time 行与 ls -l）、
`app-embedded-assets.txt`；单元与检查 `app-npm-test.txt`、`app-cargo-lib.txt`、`app-cargo-workspace.txt`、
`app-cargo-check.txt`；集成 `app-m2-local-rerun.txt`、`app-m1-regress.txt`。

上面四条单元/检查读数是**收尾后补跑补齐的**：计划的 Step 3 只给两条集成脚本写了 `tee` 目标，
前四条只有 §2 的转述行没有原始归档——里程碑记录里的数字必须能指回一份原始输出，
所以复跑一次并把全量日志落进 `$CAP`（读数与补跑前逐项一致：41/41/0、24、31 套件 176/0、warning 0）。
计划正文已同步补上这四条的 `tee` 目标。

`strings -a target/release/app | grep -o 'assets/index-[A-Za-z0-9-]*\.js' | sort -u` →
`assets/index-CESCUNAt.js`，与 `crates/app/ui/dist/assets/index-CESCUNAt.js` 同名：
`--features custom-protocol` 生效、发布二进制自带内容的证据成立（打印为空才是 feature 没生效）。

## 3. 手测结果分流

| U | 判定 | 分流 | 处置 |
|---|---|---|---|
| U1–U36（全表） | 未跑（等 `m2-ui-checklist.md` §15 由用户真机填） | 不适用——分流以判定为前提 | 填入后按 ①代码缺陷→回 Task 4–8 开修复轮 ②未触发→登记自动门覆盖处 ③观感→归档交设计 逐条分流；本轮不代填、不代判 |

**判据现状**：条目数 `grep -c '^- \[ \] \*\*U'` = **36**（与判据一致）；`§15 已填` = **0**（awk 实测）；
`$CAP` 内 `app-*.png` = **0**。「两条计数都必须是 36」的核对**登记为未过**（原因：真机 run 尚未发生，
非本轮引入的回归）。空判定 = 没跑 = 本任务不许收尾——本轮据注意 5 走「未跑」登记路径：
上表每一格都有内容与理由，无空格；但 M2 界面半区的**收尾确认以 §15 填齐 36 行为准**，在那之前
本文档 §1 功能行与 §7 交付确认第 1（部分）/5 项不成立。

## 4. 为什么 app 的 RSS 不设门（裁决 10-A 的成文）

可控面已经各有门：前端产物 `ui_budget.sh`、常驻无界面进程 Plan A G7（osctl ≤45MB）。
窗口进程的界面半跑在系统 `com.apple.WebKit.WebContent` 子进程里，那部分不由本仓代码决定；
把它纳入门等于把 Apple 的实现细节当验收标准。所以这里给三个数作为**证据**，
合计 ≥200MB 才触发停手排查（内存泄漏的形状，不是口径差异）。
**这不是漏了一道门**——下一个人看到「G7 只 osctl 有门」时应能在这一节读到决定与理由。

采样时机固定（裁决 10-B）：两台设备在线满 60s → 完成一次 256MB 传输 → 静置 10s 再采；
若 `pgrep -x app` 抓到多个进程（同机还跑着 app2 那扇测试窗），用 `-p` 指定当前窗的 PID，
并在补记时写下「另有 N 个同类进程未计」。

## 5. M4 欠账表（唯一登记处）

| 项 | 现状 | M4 要做 | 出处 |
|---|---|---|---|
| macOS `.app` / `.dmg` 打包、图标资产 | `tauri.conf.json` 的 `bundle.active=false`、`icon=[]`；发布门是裸二进制 | 填回 `bundle` 三行 + 图标资产 + 签名 | Task 2 的三处刻意选择；spec §1 把打包出 M2 |
| CSP | `security.csp=null`（dev 下 Vite 内联样式 + HMR 会白屏） | 打包态才可真验，写死 CSP 并验窗不白 | Task 2 conf 注释；spec §11 |
| 托盘 / 自启 / 单例 / `oschat://` | 未做；同机两扇窗靠手工 Cmd-Q | 单例 + 托盘 + 关窗不退出 | spec §1 出 M2 清单、§11 风险表 |
| `osctl` 无 tracing subscriber | app 侧有（dev debug / release warn），osctl 仍静默 | 补 osctl 侧 | spec §9 末行 |
| 文本条目没有状态 chip | chip 只长在文件卡片上（spec §7 原样实现）；文本的排队态只有时间戳「待发送」 | 设计确认要不要给文本也画三态；改了要同步 U10/U11/U25 的判据 | Task 9 U25 的口径注 |
| 收件没有删除入口 | `inbox_delete` 命令与 `store.remove`/`ipc.inboxDelete` 都在并被 Task 6 测覆盖，界面无出口 | 加删除动作 + U22 的软删/保留 blob 判据 | Task 9 §13 表 |
| 按设备批量标已读 | 只有逐条 `inbox_mark_read`；进入会话靠前端 watch 逐条踢 | `mark_read_by_peer(peer)` 一条命令（省 N 次 IPC） | Task 8 的 `markOne` |
| 三条事件泵的存活测试 | 泵收到 `Lagged` 会 `continue`（终审 item 6 修复 `69c5824`），但**没有一条自动门能让「泵死了」变红**：观测 `emit` 要 `tauri::AppHandle`，本计划的 Rust 门不开 tauri 的 `test` feature | 给泵注入可替换 sink（或开 `test` feature），写「`Lagged` 之后仍会发下一帧」的存活测试 | 终审修复轮的 TDD 例外成文（`final-fix-report.md`） |
| 列表的按需刷新（`Lagged` 丢帧之后的纠正路径） | 全量重取只有 `pull()` 一处，且只在 boot / 入网成功 / 重试成功三个时机调用（`store.js:76,114,158`）；顶栏那颗按钮走 `refreshPeers()`，只重取 peers。泵丢一帧后收件列表与 outbox chip 会停在旧值直到下一次 `pull()`（未读角标不受影响：`peers_snapshot` 自带 unread 计数） | 切会话/切设备时按 `peer` 调 `inbox_list` 重取，或让顶栏刷新键走 `pull()` 三条一起取 | 终审复审（`final-fix-rereview.md`）对我方注释措辞的纠正；口径同步在 `supervisor.rs` 的 `spawn_pumps` 文档注释 |
| Windows/Linux 观感与 acrylic | Linux 走渐变退化路径；Windows acrylic 未实机验 | 两平台实机一遍 + 退化路径判据进清单 | spec §7 视觉基调、§11 风险表 |
| **F-1 拖拽不识别 enter/drop** | `host.js:26` 读 `ev.type`，真包把 `type` 挂在 `ev.payload.type`（`assets/index-CESCUNAt.js:77804` 的 rewrap），四条 `tauri://drag-*` 事件都被恒识别成 `phase='leave'`；遮罩不亮、松手不发送。**Task 8 的 `host.test.js` 用错替身形状（顶层 `type`），测试全绿而现场全崩** | 修：`host.js` 改读 `ev.payload.type`/`ev.payload.paths`；测试替身形状按真包 rewrap 之后的形状造；修完必须在真 WKWebView 里重跑 U17/U18/U19（替身只证 JS 层识别，不证 macOS 把 Finder 的 drop 送进 webview 那一段） | `chrome-ui-verify.md` §6/§14 |
| **F-2 发件时间戳在送达后仍「待发送」** | `OutEventDto` 没有 `sentAt`（`dto.rs:172`），`applyOutEvent` 因此也合不回 `row.sentAt`（`state.js:93`），`Conversation.vue:32` `stampOf` 依赖 `row.sentAt`——**送达之后 chip 已经「已送达」而 stamp 仍是「待发送」**，直到下一次 `pull()`（只在 boot/onboard/retry-success 三处跑）| 二选一：**(a)** `OutEventDto` 加 `sent_at` 字段（delivered 事件本来就带时间），`applyOutEvent` 合并；**(b)** 送达事件触发一次 `pull()`。两种都要加一条 §5 的「事件之后时间戳自己更新」自动门。与上一行「列表的按需刷新」欠账同族，本条把它的具体形状钉死 | `chrome-ui-verify.md` §3/§8/§14 |
| **F-3 dev 构建把 circle secret 打进 tracing 日志** | `main.rs:9-11` 的 dev 默认 `EnvFilter::new("debug")` 是**全体 target** debug，easytier 的 `sync_route_info` DEBUG 行里的 `NetworkIdentity { network_secret: Some("…") }` Debug 打印被整段落盘——`/tmp/m2ui/app.log` 取证 231 行含真 secret（逐字节 = `oschat.toml` 的 `secret` 字段值）。**违反用户 standing rule：secret/device_token 绝不进日志**；release 默认 warn 不受影响 | 修：dev 默认换 `"warn,easytier=info,easytier_core=warn,osnet=debug,osshare=debug,app=debug"`（自家 crate 保 debug，easytier 一律压到 info/warn）；加一条自动门：`cargo run` 冒烟一次后 `grep -c "$SECRET" app.log` 必须 0；`RUST_LOG` 覆盖仍可用（用户显式设 debug 自担风险，写在 main.rs 注释） | `chrome-ui-verify.md` §14 |

## 6. spec 回写差异表（Step 6 的产物登记）

| spec 位置 | 原句 | 改成 | 依据 |
|---|---|---|---|
| §6 events 行 | `peer#changed` | `peers#changed` | Task 4 的 `EV_PEERS` 常量 + Task 6 的 `ipc.js` 逐字对齐，已跑绿 |
| §9 `user_copy` 那句 | 「……出 IPC 给 UI 查表」 | 「……出 IPC 时与 kebab token 一起下发 `errorToken`+`errorCopy`，前端只渲染不翻译」 | 裁决 3（更严格地满足同一意图：消灭第二处文案） |
| §7 信息架构 | 只写了文件卡片有 chip | 补一句「文本条目只有气泡 + 时间戳，chip 是文件卡片专属」 | Task 8 模板事实 + U25 口径注 |
| §7 信息架构 | 只写了「另存到…」 | 补一句「M2 界面没有删除入口；`inbox_delete` 是命令面预留」 | Task 9 §13 表 + §5 欠账表 |

回写只做这三处替换（第三处一句覆盖表内两行口径），已在
`docs/superpowers/specs/2026-10-10-m2-share-design.md` 落字并逐字替换；
spec 的阈值、门定义与 M2/M4 范围划分未动。

**§9 那句的「同一处口径」有两段文字**（评审轮补记）：brief 引用的原句「出 IPC 给 UI 查表」并不只在
`user_copy` bullet 里，它同时是 §9 段首列举 `ShareToken` 三个去向的那行叙述
（「线上进 `Ack.error`、落库进 `outbox.error_token`、**出 IPC 给 UI 查表**」）。
实现方按逐字纪律只替换了 bullet（正确——它不该自己扩大回写范围），控制方复算后把段首那半截补齐为
「出 IPC 时与 `errorCopy` 一并下发 ⇒ UI 不查表」，仍是**同一处回写**、不是第四处：
不补这半截，§9 会出现「bullet 说下发、段首说查表」的自我矛盾，而那正是裁决 3 要消灭的第二处口径。
计划的 Step 6 引文把两段混成一处，属计划缺陷，已按此登记。

## 7. 交付确认

- [ ] §1 三个读数齐（gzip 字节级 ✅ `36334`；RSS 三数与 U 计数三态 = 未跑，等 §15 真机 run——本项以真机 run 后补记为准）
- [x] §2 七行复跑读数齐，两条集成脚本 EXIT=0
- [x] §3 无空白判定行（全表登记为「未跑 + 前置 + 补记路径」，无空格）
- [x] §4/§5/§6 已读过一遍（欠账与回写是本文档的全部「非读数」内容）
- [ ] `m2-ui-checklist.md` §15 已填，截图在 `$CAP`（当前 §15 已填 = 0，`app-*.png` = 0；等用户真机 run）
- [x] 归档内不含 `oschat.toml` 内容、`secret` 值、`device_token`（`$CAP` 全文按**取值形态**扫描：
      `^\s*secret\s*=`、`device_token\s*=`、`network_name\s*=\s*"`、PEM 头 → **零命中**；
      按**裸词**扫 `secret` 会有两条命中，那是 `app-cargo-workspace.txt:174/:219` 的 Rust **测试函数名**
      （`toml_escapes_quotes_in_secret`、`network_name_and_secret_shapes`），是标识符不是配置内容。
      裸词扫法会随测试命名而变化，本条以取值形态为准）
