# M2 Plan B · app 侧收尾记录

**口径**：本文档登记 Plan B（`plans/2026-10-10-m2-app.md`）的收尾读数与欠账。后端逐门证据在
`m2-share-acceptance.md`（Plan A Task 14）；真机手测 36 条在 `m2-ui-checklist.md`（Task 9）。
三份互不重复：门在脚本里，界面在清单里，本文档只放**app 侧独有的读数与决定**。

**指针勘误**：本文档里所有 `m3-acceptance.md` 指向都是**死链**——那份 M3 真机台账（含它的 git 历史与 14 份真机归档）
已在 2026-10-20 之前的清理中整体删除，文件不存在。历史读数照旧有效（它们记录的是当时实跑的结果，不重写）；
唯一受影响的是「照着这条指针去找一份还能跑的清单」——手机面现存的可执行清单是
[`m4-desktop-acceptance.md` §8.1](m4-desktop-acceptance.md)（U121–U126，本文档 §7 提到的装机位与回归程序都在里面）。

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
| CSP | **已修（2026-10-20，M4m）**。`security.csp` 不再是 `null`，换成一条收紧的全局字符串（`default-src 'self'` + `script-src 'self'` + `style-src 'self'` + `img-src 'self' data:` + `connect-src 'self' ipc: http://ipc.localhost` + `object-src/frame-src/form-action/frame-ancestors 'none'` + `base-uri 'self'`）。**「dev 下会白屏」那句理由是假的**：tauri 2.12.3 `manager/mod.rs:361-370` 的 `fn csp()` 只在 `!is_dev()` 时读 `security.csp`（dev 读未配的 `dev_csp`），而 tauri-build 2.7.2 `src/lib.rs:593-611` 把 `is_dev()` 定义为「编译时**没有** `custom-protocol`」——dev 面从来收不到这一条头，Vite 内联样式与 HMR 跟它无关。打包态这条头是贴在 HTML 资产上的**响应头**（`manager/mod.rs:422-450` → `protocol/tauri.rs:182`），`set_csp` 只在有内联 hash/nonce 时才补 `'self'`，dist/index.html 两者皆无 ⇒ 写进去的那串就是发出去的那串，逐字。 | **桌面载体已判**（U132 PASS，2026-10-20：② 内含 CSP 判据的门全绿跑完后重产的 `.app`，`AXWebArea 1040x721 kids=8` + 真实文案在位，产物二进制里那条头 `grep -cF`=1）；WebKit 对该头的**执行**也量到了（一次性探针：内联脚本被拦、CSSOM 生效、`setAttribute('style')` 被拦）。仍欠两格：Android WebView（U133，随 M4i-C 装机一起跑）与桌面载体的「样式在场 + 零 violation」（U134，取证面未定，`screencapture` 在这台机器上被拒两次）。离线判据 `scripts/m4/csp_checks.mjs` 已接进三道构建门 | 判据回归 `crates/app/ui/test/csp-checks.test.js`（15 条）；`m4-desktop-acceptance.md` §9（U132 读数、U133/U134 待跑） |
| 托盘 / 自启 / 单例 / `oschat://` | **已做（2026-10-19/20，M4g + M4h）**。关窗即隐藏 + Dock Reopen + 单实例 + 托盘 + 收件通知 + 自启开关 + `oschat://` 深链与托盘剪贴板，`.app`/`.dmg` 由 `scripts/m4/desktop_bundle.sh` 构建门产出 | 已判：U100/U101/U102/U105/U106/U107 真机 PASS。**仍欠三格**：U103/U104（通知两平面，要第二台设备）、U105 半截「下次登录真自启」（要注销登录复验） | `m4-desktop-acceptance.md` §2 与 §5/§8 的未证边界表 |
| `osctl` 无 tracing subscriber | **已修（2026-10-20，M4n）**。`crates/osctl/src/logging.rs` 装 subscriber，`main` 第一行 `logging::init()`。两条口径：**默认 `off`** ⇒ 装它本身不改变可观察行为（2026-10-20 重取：成功路径 stderr **0 B**、失败路径 **1 行 / 73 B + exit 1**，`RUST_LOG` 开与关两份 stderr 与 stdout 各自 `cmp` **逐字相同**）；`RUST_LOG` 是唯一开关，拼出的 spec 末尾固定追加 `easytier=off,easytier_core=off,easytier_proto=off`（= Cargo.lock 里全部三个 easytier crate），**排在用户那段之后** ⇒ `RUST_LOG=debug`、甚至点名 `RUST_LOG=easytier_core=debug` 都压得住——因为 easytier 2.7 连 WARN 都 Debug-print 整个 `NetworkIdentity`（含明文 circle secret）【M4i §35 更正：这句的**成因**是假的。在钉住的上游 v2.7.0 上复量——打身份那一行是 **WARN**（`peers/foreign_network/client.rs:37`），且 `get_network_identity()` 把 `network_secret` 写死成 `None` ⇒ **没有明文**；带得走的是圈子名 / 对端 URL / 真摘要那一组标识。「连 WARN 都 Debug-print 明文」不成立，三条 `off` 钉照旧要压它（拦的是那一组标识，不是明文）；复量与门见 `m4-desktop-acceptance.md` §33.1–§33.2 与 §35.3】，而 osctl 的日志天生要 `2>` 进文件。反向对照测试钉住「防住靠的是顺序而非 off 永远赢」。这一下 `crates/osnet/src/error.rs:23` 那条注释「原始上游证据降级为 debug 日志，经 RUST_LOG=debug 获取」才第一次成真话 | 已判：opt-in 真的能 lift——`RUST_LOG=debug osctl inbox --limit 1` 落 **9 行 DEBUG**，全是 `sqlx::query`；绑参不回显（`dev-1` 与 `secret`/`device_token`/`network_name` 三个真值在四份读数文件里命中各 **0** 次，只出长度 20/32/15）。**网络路径同样 lift，且钉真的在压**：用 `OSCHAT_DATA_DIR` 指向一份合成的假配置（假 network_name / 假 secret / `127.0.0.1:9` 的 intro 与 bootstrap，真凭证一个字都不进探针）跑 `RUST_LOG=debug osctl ping`，stderr 落 **65 行 DEBUG + 5 行 INFO**，其中 `osnet::roster: roster poll failed(N): …` **2 行**（自家 target 走真网络失败路径落地，比 sqlx 那条更贴近这一片的初衷）；同一档里 hickory/hyper 的 DNS 行照落，而 **`easytier` / `easytier_core` / `easytier_proto` 三个 target 命中 0 行**——那 40 处「easytier」字样全在 `hickory_*` 行的域名字符串里（`stun.easytier.cn`，easytier 内置 STUN 回退，探针确实往外发了 DNS，别把它读成气隙）。注：这一发只能证明「同档下别人的行在、easytier 的行不在」，**分不出「上游这趟没发」与「钉压住了」**——那个区分由两条顺序测试扛着。**卫生钉的第二重承重**也量到了：手打坏 `RUST_LOG=osnet=nonsense` ⇒ stderr 恰好 **1 行**、是上游 `builder.rs:154` 那句 `ignoring …`、日志 **0 行**、stdout 与裸跑 `cmp` 相同（tracing-subscriber 0.3.23 的 default=ERROR 只在 `!has_dynamics && statics.is_empty()` 时装，`builder.rs:334`；钉一定解析得过 ⇒ statics 非空 ⇒ 一个 typo 换不来全局 ERROR）。同一坏 spec **去掉钉**立刻落 `自家 error` + `上游 error` 两行，这条对照做成了测试。**仍欠那一发特定读数**：`error.rs:23` 那条 `dataplane upstream error:`（target = `osnet::error`，只有 `transport.rs:85,93` 两处 `map_err` 会触发它）——本轮 hermetic ping 在等到 link 之前就超时退出，压根没走到 transport RPC，所以命中 **0**；补它需要一个连得上的对端（活体 hub + 第二台设备，或本机双实例），且本机此刻常驻着 app 的 plane（`pgrep -xl oschat` 抓到 1 个），同虚IP不能同跑，留到那一轮 | `cargo test -p osctl`（logging 9 条 + 既有 13 条 = 22）；`m1-deploy-vps.md` §6.2 采集纪律、spec §9 末行 |
| 文本条目没有状态 chip | **已修（2026-10-13，`0f8f2dc`）**。文本气泡加 chip + 重试按钮，与文件卡片共用 `chipText`/`LABEL`（queued/sending/delivered/failed） | 真机 WKWebView 肉眼看文本气泡出现 chip | Task 9 U25 的口径注；Conversation.vue text 分支 |
| 收件没有删除入口 | **已修（2026-10-13，`40ec302`）**。收件气泡时间戳旁加「删除」按钮，先 `host.confirm` 再 `store.remove`；`inbox_delete` 后端已在，前端就地 splice | 真机 WKWebView 肉眼看删除按钮 + 删除后条目消失 | Task 9 §13 表；Conversation.vue `.act.delete` |
| 按设备批量标已读 | **已修（2026-10-20，M4l）**。`Store::inbox_mark_read_by_peer(peer)` 一条 `UPDATE` 翻掉该设备的全部未读行（`deleted=0` 与 `inbox_unread_counts` 同口径，返回值等于角标减少量）；命令同名注册，回包是行数、仍补发一次 `peers:changed`（裁决 F 不变）。逐行路径整体退役：`Store::inbox_mark_read`、`inbox_mark_read` 命令、`ipc.inboxMarkRead`、`store.markRead` 全删，前端 watch 合批成「进入会话 = 该设备一次 IPC」。**Task 8 注意 4 换形**：那条要求「行的 read 以库的回包为准」，一条 UPDATE 翻 N 行之后库无法再回 N 个 DTO，权威换成**那一发 IPC 的成功回执**（resolve 才翻、reject 一行都不翻）——它禁的是「没有确认就谎报已读」，不是「必须拿到行」。**真机门未跑**：省下的 N-1 次 IPC/N-1 次广播只在 `store.test.js` 的调用序列上有证据，红点收敛时序要等设备解锁后按 §4 的 U 序列复看 | 真机 WKWebView 看进入会话后角标一次收敛、无逐条抖动 | `store.rs` `inbox_mark_read_by_peer`；`store.js` watch + `state.js` `markPeerRead` |
| 三条事件泵的存活测试 | 泵收到 `Lagged` 会 `continue`（终审 item 6 修复 `69c5824`），但**没有一条自动门能让「泵死了」变红**：观测 `emit` 要 `tauri::AppHandle`，本计划的 Rust 门不开 tauri 的 `test` feature | 给泵注入可替换 sink（或开 `test` feature），写「`Lagged` 之后仍会发下一帧」的存活测试 | 终审修复轮的 TDD 例外成文（`final-fix-report.md`） |
| 列表的按需刷新（`Lagged` 丢帧之后的纠正路径） | **已修（2026-10-13，`8cc53d5`）**。`select` 触发 `setTimeout(() => void pull(), 0)`——切会话时自动重取三条列表。`setInbox` 用 `prevMap` 保留本地 `read` 值（防 pull 覆盖 markRead 刚翻过的状态）。`marked` 在 `select` 时清空（失败的那条下次 select 再试，不退回 marked 否则同 tick 的 setInbox 立即重试） | 真机 WKWebView 肉眼看切会话后内容更新 | 终审复审（`final-fix-rereview.md`）；`store.js` select + `state.js` setInbox |
| **F-8 真机「消息内容滞后 8~10s」（角标先动、内容后出）** | **已修（2026-10-13，`3a41d67`）**。根因：文本臂 `ack().await` 在 `publish_new()` 之前——ack 写回发送方要走数据面，当数据面慢时 ack 写 future 活满 `WRITE_TIMEOUT=10s` 才超时放行，`publish_new` 被阻塞整 10s（日志铁证：aa 09:29:16.217 入库 → 09:29:26.220 才 publish_new）。文件臂 Task 13 已修（ack 降级尾段），文本臂漏了。修法与文件臂同构：入库后先 `publish_new`（前端即时显示），`ack` 降为尽力而为。TDD：`text_receive_publishes_event_when_ack_write_stalls`（生产级 10s timeout，2s 窗口断言事件到达——RED 复现 bug，GREEN 验证修复）。链路翻转留痕三条（`84257c2`：建立/失联/摘环 debug）作为副产品保留。 | 用户真机复测（2026-10-13）：消息内容即时显示，不再滞后 | `server.rs:368-375`（text 臂调换）；`tests/server.rs:744+`（RED→GREEN 测试） | 用户真机复测（2026-10-13）+ `/tmp/m2ui/f8b-*.log` 取证 |
| `NoOverlayRoute` 后等路由恢复即冲刷 | **已修（2026-10-13，`811983c`）**。app 的 `spawn_pumps` 现在接收 `Arc<Outbox>`，`PeerEvent::Online` 时调 `wake_host`（与 osctl 同构）：立即冲一次 + 2s 后补冲，绕过 `next_retry_at` 的 30s 退避 | 真机断网恢复后 ≤5s 内排队消息自动送达 | `supervisor.rs` spawn_pumps peers 泵；`outbox.rs` wake_host 语义 |
| Windows/Linux 观感与 acrylic | Linux 走渐变退化路径；Windows acrylic 未实机验 | 两平台实机一遍 + 退化路径判据进清单 | spec §7 视觉基调、§11 风险表 |
| **F-1 拖拽不识别 enter/drop** | **代码已修**（`crates/app/ui/src/host.js` 改读 `ev.payload.type`/`paths`；`host.test.js` 的 fixture 按真包 rewrap 之后的形状重造，加了一条「顶层 type 不算数」的回归钉）——**M2 现场判定未撤销**：Chrome 替身只证 JS 层识别到了 payload.type，**WKWebView 里 macOS 把 Finder 的 drop 送进 webview 那一段还没跑过**。 | 真 WKWebView 里跑 U17/U18/U19（U19 从「假阳性」变真阳性）；替身里所有 `.drop` 遮罩与文件卡片渲染的证据仍然算数 | `chrome-ui-verify.md` §6/§14；`1e24f5a` fix(m2) F-1 |
| **F-2 发件时间戳在送达后仍「待发送」（代码已修）** | 已按 (a) 落地：`StateEvent` 加 `sent_at`（`outbox.rs` finish 的 delivered 分支与 store 写同一个 `now_ms()`），`OutEventDto.sent_at` 出界为 `sentAt`，`applyOutEvent` 只在 `ev.sentAt != null` 时合并（其余事件不抹旧值）。门：Rust `out_event_carries_sent_at_only_on_delivered` + 前端「sentAt 只在 delivered 事件合并进来」回归测试；osctl `out_line` 断言不变即行契约未动的证明 | 真机 WKWebView 里复看一次 stamp 在送达后立刻翻（Chrome 替身已证机制，`chrome-ui-verify.md` §8） | `chrome-ui-verify.md` §3/§8/§14 |
| **F-3 dev 构建把 circle secret 打进 tracing 日志** | **代码已修**（`crates/app/src/main.rs` 的 dev 默认换 `"warn,osnet=debug,osshare=debug,app=debug"`；`easytier*` 系 crate 从默认 filter 里消失，自家三条留 debug）。`main.rs::tests` 三条字符串门：裸 default 必须 warn、easytier 系不许 lift、自家三条必须留 debug。**RED 已跑**（临时把 filter 换回 `"debug"` → 两条 test 挂，`does_not_lift_easytier` 通过是符合预期的，因为裸 `debug` 里没有 target 指令）| `RUST_LOG` 覆盖仍然是用户的显式 opt-in（注释里写明「一旦显式 debug，easytier 的 secret 会回来，用户自担风险」——EnvFilter 的 env 覆盖语义不能改，改了会破坏调试工作流）。运行时冒烟 grep 门需要一台已入网真机+Hub+SQLite，不适合塞 CI，字符串层同源挡住回归 | `chrome-ui-verify.md` §14；本次 fix commit |
| **F-4 join 先烧码后落盘——本地失败烧掉一次性匹配码** | **代码已修**（`onboard.rs::join_at` 在发 redeem **之前** `create_dir_all(dir)`，失败即止、文案与 `config.rs` 的 save 同源）。真机触发链：第二窗终端没 `export M` ⇒ `OSCHAT_DATA_DIR="/app2"` ⇒ redeem 成功烧码 ⇒ cfg.save「无法创建数据目录」⇒ 重试永远「匹配码已被使用」。门：`tests/onboard.rs::join_does_not_redeem_when_data_dir_unwritable`（文件占住目录位 ⇒ 断言 fake intro 的 seen **为空**；RED 已跑：修复前 redeem 发出去了）| **M4j-T1 已修**（`create_at` 开头加上同一条 `create_dir_all` 预检，`onboard.rs:203`）。**判据更正**：旧口径「create 失败 owner 直接重建圈子即可」低估了危害——`network_name` 是 `circles` 的 PRIMARY KEY（`intro-svc/src/schema.sql:2`，重复插串走 `ApiError::CircleExists`），POST 一成功服务端就落下圈子加已签发的 device_token 与首码，本机 `cfg.save` 失败后永远认不出它，客户端既列不出也删不掉，重试只是换个随机名再造一个孤儿。门：`tests/onboard.rs::create_does_not_post_when_data_dir_unwritable`（文件占住目录位 ⇒ 断言 fake intro 的 seen **为空**；RED 已跑：修复前 POST 确实发出去了）。错误文案两句本就同源（`config.rs:52`），所以判据只能是不发请求、不能是文案 | 用户真机第二窗现场（2026-10-12，WARN 三连：不存在→目录→已被使用）|
| **F-5 四条事件泵全军静默失败——事件名带 `#` 被 Tauri 拒收** | **代码已修**（根因：Tauri 事件名白名单只收 字母数字 与 `-` `/` `:` `_`，tauri 2.12 `event::event_name::is_event_name_valid`；`peers#changed`/`inbox#new`/`outbox#state`/`store#recovered` 四个名字**全部** `IllegalEventName`——泵活着、快照也对（`rtt dev-4 = 22ms` 与 WARN 并排出现在同一份日志），但每一条 emit 都在 Rust 侧失败。五处 `let _ = h.emit(..)` 吞错误让它成了黑盒；Chrome 替身直接调 handler、从不经过 Tauri 事件层，所以前端 43 条测试全绿也照不出来。修复：四个事件名 `#`→`:`，Rust `EV_*` 常量 + `ipc.js` + spec §6 三处同源一起改；门 `supervisor::tests::event_names_are_emittable_by_tauri`（**RED 已跑**：挂在「事件名 peers#changed 会被 Tauri 拒收」）。同时 emit 收进 `emit_event` helper：失败必 WARN、文案只带事件名不带 payload（spec §9）。 | 真机 WKWebView 肉眼门：**已判闭（2026-10-12 用户双窗复测：名单自动出现、消息可送达）**；替身里旧事件名的 stub 数据已随改名更新 | 本次 fix commit；探针日志 35+ 条 `事件推送失败 peers#changed` WARN 即根因铁证 |
| **F-6 真机「灰蒙蒙」：面板 alpha 太透，浅色壁纸对比不足** | **已调**（`--panel` 0.46→0.66、`--panel-solid` 0.74→0.86，配方向下压暗底色；spec §7 钉的是「半透明面板+高光描边+柔阴影」的配方，alpha 是实现数值）。**二次修正**：alpha 只挡了面板内，整窗仍灰——真正的根因是 vibrancy 跟随系统浅色外观：`tauri.conf.json` 窗口加 `"theme": "Dark"` 强制深色外观，系统毛玻璃自己变深。 | 判据=用户肉眼两次 | 纯 CSS，无行为改动，不设代码门。 | 若顶栏区（裸 vibrancy，无面板）仍嫌淡，下一档是给 `.topbar` 单独一层浅底；先收用户复看反馈 | 用户真机反馈（2026-10-12）|
| **F-7 `circle.ready` boot 竞态——缓存成 false 后没有复位通道** | **代码已修**（根因：`store.start()` 的那一次 `circle_status` 拉在异步 `bootstrap` 完成之前，缓存下来的就是 `ready:false`；此后没有任何事件碰 `state.circle`——泵只发 peers/inbox/outbox。真机症状即截图那样：「名单自己在动（泵活着 = Hub 已装上），顶栏圆点却是灰的、发送锁『还没连上圈子』」。修复：第五条事件 `circle:changed`，payload 与命令返回体**同源**（都是 `commands::circle_status_of`，一份读法两个入口）；bootstrap 每轮收口都发（失败也发，让 `errorCopy` 自己到达顶栏）；前端 `store.js` 绑它走 `applyCircle`（覆盖合并，重复推送无害）。Chrome 替身照不出它的原因：替身的 `circle_status` 恒给 `ready:true`，竞态恰恰是真机才有时序的那一种。 | 门两条，RED 均已跑：`event_names_are_emittable_by_tauri` 加 `EV_CIRCLE`（先挂在常量缺失的编译）；`store.test.js` 新增「circle:changed 复位 ready」+ 监听数 4→5 钉（先挂在 `EV_CIRCLE` 无导出） | 真机肉眼门：**已判闭（2026-10-12 用户双窗复测：能发送、消息记录出内容、名单与角标自己在动）**——圆点复位通道生效 | 用户真机截图（2026-10-12，窗口 a a：在线 1/3 却「还没连上圈子」）与其后的送达复测反馈 |

## 6. spec 回写差异表（Step 6 的产物登记）

| spec 位置 | 原句 | 改成 | 依据 |
|---|---|---|---|
| §6 events 行 | `peer#changed` | `peers#changed` → **`peers:changed`**（四条同例，F-5） | Tauri 事件名白名单不收 `#`；实现 `EV_*` 常量 + `ipc.js` + spec §6 三处同源同改，门 `supervisor::tests::event_names_are_emittable_by_tauri` |
| §9 `user_copy` 那句 | 「……出 IPC 给 UI 查表」 | 「……出 IPC 时与 kebab token 一起下发 `errorToken`+`errorCopy`，前端只渲染不翻译」 | 裁决 3（更严格地满足同一意图：消灭第二处文案） |
| §7 信息架构 | 只写了文件卡片有 chip | 补一句「文本条目只有气泡 + 时间戳，chip 是文件卡片专属」 | Task 8 模板事实 + U25 口径注 |
| §7 信息架构 | 只写了「另存到…」 | 补一句「M2 界面没有删除入口；`inbox_delete` 是命令面预留」 | Task 9 §13 表 + §5 欠账表 |
| §6 events 行 | 只列四条事件 | 补第五条 `circle:changed`（与 `circle_status` 返回体同形） | F-7：boot 的一次性拉取赢不过异步装配，`ready` 复位只能靠事件通道；`supervisor.rs` 的 `EV_CIRCLE` + `ipc.js` + spec §6 三处同源同改 |

Step 6 的回写是前三处（第三处一句覆盖表内两行口径）；第四行是 F-7 修复时的追加回写。
四处均已在 `docs/superpowers/specs/2026-10-10-m2-share-design.md` 落字并逐字替换；
spec 的阈值与 M2/M4 范围划分未动（第四处只扩 events 清单，属裁决 C/§6 同一接口的补通道，不是新命令）。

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

## 8. M5 追加读数（局域网发现 + 径向场景，2026-10-14）

M5 的自动门与归档不另立文档，登记在这里（本文档是各里程碑门读数的连续台账）：

- **五步集成门 `scripts/m5/lan_e2e.sh`：`M5 LAN_E2E PASS`（终审修复轮后在最终 HEAD 复跑）**——
  ① `cargo test --workspace` 32 个 suite 全 ok（app lib 54 条，终审轮净增 7）；② node --test 77 条 fail 0（净增 6）；③ vite build；
  ④ G-UI 复量 `GZIP_TOTAL=41249 < 204800`（演进：41140 首跑 → 41146 fx 光圈形状 +6B → 41249 终审修复轮 → 41249 复评残余 key 修复后同值复跑）；
  ⑤ release（custom-protocol）编译 21.82s（增量；首跑 38.07s）。
- **终审（全分支评审 d456261..e658c49）：CHANGES_REQUESTED → 一轮修复（`647c1e0` Rust + `4012e06` 前端）→ 窄复评 APPROVED**——
  4 Important（boot 扫描 UI 不可见、Device 事件抹 unread、`lan_peers` 孤儿无自愈、`lan_error` 缺字段）
  + 5 Minor（自我波纹 seq 重挂、扫描轮原子捕获、死代码清、超长文本专属文案、重复 id 孤儿 blob 即清）全部 ADDRESSED；
  2 Minor 裁决接受不修（pong ip 回显语义偏差无行为后果、注册表无上限受实际网络约束）。
  复评残余的 Vue 重复 key 警告另补 `2088b05`。评审/修复/复评的原文是当时的 SDD 草稿（`.superpowers/` 被 git-ignored、不入仓），
  仓内可查的锚只有点名的 `647c1e0`（Rust 修复）、`4012e06`（前端修复）、`2088b05`（复评残余 Vue key）
  ——要读结论就看这行本身，别去仓里翻那些文件。
- **M2 G1–G7 回归复跑：`EXIT=0`、`INTEGRATION PASS`、`GATES: G1 G2 G7 G3 G4 G6 G5`**（口径同 §2）。
- **G8 交叉编译门：`DOCKER_EXIT=0 MUSL_EXIT=0 GNU_EXIT=0 MSVC_EXIT=0`**（rustc 1.96.1；OrbStack 起 docker 后跑）。
- **G9** = workspace 测试，与 lan_e2e 步骤①同源，不重复跑。
- 归档：`docs/superpowers/capture/m5-2026-10-14/`（`lan-e2e.txt`、`m2-gates-regress.txt`；
  按取值形态扫 `secret =` / `device_token =` 零命中，口径同 §7 末条）。
- **U37–U47 真机清单未跑**（要两台同 Wi-Fi 真实设备）：清单在 `docs/superpowers/m5-acceptance.md`，
  判定栏留空等用户真机 run；界面半区的替身证据图在 `docs/superpowers/m5-screens/01–07`。
- **fx 光圈形状修复**（用户实拍反馈「光圈和自己的形状不相符，比如《客厅的电脑》」）：
  `.fx` 基规则硬编码 `border-radius:50%`，局域网节点是 14px 方棱球——圆环套方球即「光不配形」。
  修复加一条 `.dev-node.lan .fx { border-radius: 14px; }`（光圈跟节点形状走；圈子圆球仍 50%）。
  替身实测：LAN 节点 flash 的 `.fx` computed `borderRadius: 14px`，亮帧截图光晕与方棱球同形。纯 CSS，不设代码门。

## 9. M3a（Android）门读数与 M0 条件 (a) 闭环

- `scripts/m3/android_apk.sh`：四步全绿 @ HEAD `99ebac0`，跑的是**出厂那版脚本**（`046b13d`，101 行）。
  整轮输出的落盘时刻（18:38:12）只有编排者的操作记录，**档里查不到**——归档里 :65/:71 那两个 `18:14` 是 **APK 的构建时刻**、不是这轮跑完的时刻，
  能钉住本轮结束时点的最多只有 :72 里 SO 的 mtime `Oct 14 18:38:04 2026`。
  归档里「三条断言 :66-70 → 指纹 :71-73 → 末行 PASS :75」这个行序，与出厂脚本逐一对得上：JNI 计数在脚本 `:66`、
  打印在它下一行的 echo（`:67`），指纹两条命令在 `:97`（stat）/ `:98`（shasum）。
  行号口径（**别把两套混写**）：本节**不带文件名前缀**的裸 `:NN` 一律是 **gate.txt** 的行号（该文件 75 行，末行 :75 就是 PASS）；
  引用门脚本自己时必须写成 `scripts/m3/android_apk.sh:NN`——出厂那版是 **101 行**（`wc -l` 实测：
  末三行逐字是 `:99` 空行、`:100` **裸 `echo`**（不带参数，只打印一个空行）、
  `:101` 的 `echo "M3a APK GATE PASS: 四步全绿（真机验收 U48–U55 归 m3-acceptance.md）"`——**最后一条语句在 `:101`**；
  `wc -l` 数到 101 是因为末行以换行符结尾，不是因为另有一个第 102 行的空行。
  顺带提醒：想去「修 `:100` 那条最后语句」的人，动的是 `:99` 的空行与 `:100` 那条只打印一个空行的裸 echo，不是 PASS 行），
  它和归档的行数不是一回事。清单 `m3-acceptance.md` §0 沿用的就是这条约定；两边引用同源（`046b13d` 版脚本 + 它产出的这份归档），
  脚本若再被改，行号要按新一轮归档重数。
  归档在 `docs/superpowers/capture/m3-2026-10-14/gate.txt`（**75 行**），下面的读数**逐字抄该文件**（冒号后是 gate.txt 的行号）：
  ① 预检 `openjdk version "17.0.20.1" 2026-08-18`（:3）、`compileSdk=37 apksigner=…/build-tools/37.0.0/apksigner`（:4）；
  ② vite `vite v8.3.4` / 27 modules / `✓ built in 71ms`（:11 / :13 / :20）；
  ③ `Using installed NDK: /Users/alleyfrost/Library/Android/sdk/ndk/27.3.13750724`（:23 与 :51）、
  `Finished 1 APK at: …/app-universal-debug.apk`（:60-61）；
  ④ `JNI 入口符号（Java_com_oschat_app_Rust*）= 22`（:66）、
  `内嵌 assets：libapp.so 命中 /index.html 次数 = 6`（:67）、`uses-permission 申请集` 恰两条
  `android.permission.INTERNET` + `com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`（:68-70）、
  产物指纹三行（:71-73，逐字读数见下条）、
  `apksigner verify` **过签且无输出行**（调用在出厂脚本 `:62`、紧跟 `ls -lh`（`:61`）之后、三条断言之前，非零即整门中断；
  归档里 :65 就是 `ls -lh` 那行、:66 已经是断言 1 的 JNI 行 ⇒ verify 成功时**在 :65 与 :66 之间不留任何行**，
  「过签」这件事在档里只有这个「中间什么都没有」的形状，没有 PASS 字样可抄）。
  末行 `M3a APK GATE PASS: 四步全绿（真机验收 U48–U55 归 m3-acceptance.md）`（:75）。
- **门脚本在出厂前被改过三轮，归档是第三轮那版脚本跑出来的**（如实登记取数时点）：
  `aa5523d`（Task 6 评审 I-1/I-2/M-3~M-6）改的是**门脚本本体**——
  ④ 新增产物指纹（`stat` 尺寸/mtime + `shasum -a 256 libapp.so`）、权限断言补「在位侧」
  （少了 `android.permission.INTERNET` 也红，不再只拦「多」，`android_apk.sh:90`）、merged manifest 只取**单数**目录 `*/merged_manifest/*`（`:81`）；
  `983eb3e` 再把指纹那两条命令的输出（`stat` 出两行、`shasum` 出一行，归档里是 :71-73 三行）从三条断言**之前**移到**之后**（断言的人话必须先于诊断出）；
  `046b13d`（Task 6 复评 Minor）只改两条断言的**写法**（`echo|grep -q` 换 here-string 防 SIGPIPE 假红，`:40`/`:90`）与注释，
  **没动 ①-③ 的构建命令、也没动桌面码**（`git diff 983eb3e 046b13d` 列 4 个文件，其中**只有一个非文档文件**——就是门脚本本身；
  另 3 个是 `docs/superpowers/` 下的归档 `gate.txt` 与台账/清单两份）。
  换归档的理由只有一个：让「归档 = 出厂 HEAD 的脚本」成立，本节与清单 §0 从此只需一套行号口径。
  ⇒ 上面那些指纹行**就在 gate.txt 里**（:71-73，位置在三条断言 :66-70 之后、末行 PASS 之前）。逐字读数：
  `…/app-universal-debug.apk 1268719458 B mtime=Oct 14 18:14:23 2026`（:71）、
  `target/aarch64-linux-android/debug/libapp.so 630648384 B mtime=Oct 14 18:38:04 2026`（:72）、
  `4553d4c5ce2e67361a85e44b8396de5e2652f5995f662b0ad09cb0c2f93431e1  target/aarch64-linux-android/debug/libapp.so`（:73）。
  磁盘 cdylib 与 APK 内那份**仍然逐字节相等**：本轮实测 `unzip -p <APK> lib/arm64-v8a/libapp.so | shasum -a 256`
  → 同一个 `4553d4c5…31e1`，新库真在包里（不是 jniLibs 那条符号链接的把戏）。
  **APK 的 mtime 逐字未变**（:71 仍是 18:14:23，而 :72 的 SO 是 18:38:04）——这一轮 gradle 判定 UP-TO-DATE 没重打包、
  cargo 重链了逐字节相同的 `.so`（:73 的哈希与前一轮同值），所以 :71 与 :73 同时不变是**一致**的，不是归档没刷新。
  与上一轮归档逐字对照——上一轮那份在 git 里取得到：`git show 832b446:docs/superpowers/capture/m3-2026-10-14/gate.txt`
  （`983eb3e` 版脚本的产物，`832b446` 是它入仓的提交），再跟 HEAD 工作树里这份比：**只差 6 行**
  （`:20`/`:40`/`:42`/`:52` 四个计时、`:50` 一个临时端口、`:72` SO 的 mtime），
  把数字全剥掉后两份逐字节同形（`diff <(git show 832b446:docs/superpowers/capture/m3-2026-10-14/gate.txt | sed -E 's/[0-9]+//g') <(sed -E 's/[0-9]+//g' docs/superpowers/capture/m3-2026-10-14/gate.txt)` 无输出）
  ⇒ 换归档没有改变任何断言读数。
  权限那条读数也按新脚本的取法复核过：`merged_manifest/`（`intermediates/merged_manifest/universalDebug/processUniversalDebugMainManifest/AndroidManifest.xml`）
  与 `merged_manifests/`（`…/universalDebug/processUniversalDebugManifest/AndroidManifest.xml`）两份 manifest 的 `<uses-permission>` 集合
  **同为上面那两条**，所以钉单数目录不改变这条结论。
  ⇒ 这组读数**打在门脚本出厂版（`046b13d`）+ HEAD `99ebac0` 的源码树上**。
  门脚本若起新一轮改动**动了构建或断言输出**，装机前照清单 §0 第 1 步重跑，本节整节按新归档重对。
- debug APK：`crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`，
  gate.txt:65 的 `ls -lh` = **1.2G**（gate.txt:71 的 `stat` 逐字 = 1,268,719,458 B），apksigner verify 过签。
  **尺寸比 Task 2 那轮的 ≈638 MB 翻了一倍**——不是新构建变胖：中央目录记到的内容合计 638,422,935 B
  （与 Task 2 那轮的 ≈638 MB **同一量级**；那一轮没有逐字留档，本轮不拿它当算术输入），
  而 CD 起始偏移是 1,268,629,056 B、尾部间隙 22 B ⇒ 数据区里约 630 MB 是不被 CD 引用的字节
  （这半截可核：上一轮自己拆 EOCD 核过；本轮 APK 尺寸逐字未变（:71 同值）⇒ 同一套算术照旧成立，本轮没重拆），装机按整文件传输计。
  产物卫生归 M3b，**不是 M3a 的 FAIL**；
  清单 §0 的装机耗时预告按 1.2G 写，不再引用过时的 638MB。
- 构建耗时：**gate.txt 里没有整轮总耗时行**（门脚本自身没有任何计时语句），能逐字抄的只有各步的原生输出——
  ② `✓ built in 71ms`（:20）、③ 内 beforeBuildCommand 的 `✓ built in 56ms`（:40）、
  ③ cargo `Finished dev profile [unoptimized + debuginfo] target(s) in 5.73s`（:42）与 `… in 0.42s`（:52）、
  ③ gradle `Configuration cache entry reused.`（:59，不带时间）。
  ⇒ 归档的这轮是**增量轮**（cargo 两轮皆秒级、gradle 配置缓存复用）；首轮含 gradle 联网下载的耗时未留档。
  口径同 M2/M5「耗时逐轮留 stdout」，本门没留总数，这里不编一个墙钟数。
- 工具链版本号钉数：compileSdk **37** · targetSdk **37** · minSdk **24** · build-tools **37.0.0** ·
  gradle wrapper **9.6.1** · AGP **9.3.1** · Kotlin **2.2.10** · tauri-cli **2.12.2** · NDK **27.3.13750724**。
  来源分两类，不混着说：gate.txt 原文只带 compileSdk / build-tools（:4）/ NDK（:23、:51）三项；
  targetSdk / minSdk 读自 `cargo tauri android init` 的生成物（`crates/app/gen/android/app/build.gradle.kts:23`（minSdk 24）、
  `:24`（targetSdk 37）；同文件 `:18` 的 compileSdk 37 与 gate.txt:4 一致），
  gradle wrapper / AGP / Kotlin 同理（`crates/app/gen/android/gradle/wrapper/gradle-wrapper.properties:3` = `gradle-9.6.1-bin.zip`、
  `crates/app/gen/android/build.gradle.kts:7`（AGP 9.3.1）/ `:8`（Kotlin 2.2.10））；
  **tauri-cli 2.12.2 不在 gate.txt 里**——门 ① 对它只做 `grep -qE 'tauri-cli 2\.12'` 断言、不回显版本
  （`scripts/m3/android_apk.sh:36-37`），所以这一项的取证是在 Mac 上直接跑 `cargo tauri --version`
  → `tauri-cli 2.12.2`，不是从归档里抄的。
- **M0 条件 (a) 闭环**：easytier-core/ring 对 `aarch64-linux-android` 的编译已由上述**真实构建**兑现——
  `docs/superpowers/probes/2026-10-10-m0-dataplane-result.md:32` 的遗留验证项（矩阵行 5 的 FAIL×2，根因是缺 NDK clang）
  在工具链补齐后关闭：Task 1 的 `cargo check -p app --target aarch64-linux-android --lib` 绿、
  Task 6 的 `cargo tauri android build --apk --debug --target aarch64 --features custom-protocol` 绿，
  且链接期证据在案：tauri-cli 逐条打印 `libapp.so requires shared lib`，其中含 **`liblog.so`**（gate.txt:46 / :56）——
  Task 3 那条「cargo check 只编译不链接」的 ⚠️ 由此销案，`crates/app/build.rs` 无需改动。不存在「check 过了跑不起来」的中间态。
- 桌面回归：`bash scripts/m5/lan_e2e.sh` → **`M5 LAN_E2E PASS`**（本轮直跑读数 `GZIP_TOTAL=41277 < 204800B`、末行 PASS，五步全绿）。
  **这一轮 `lan_e2e` 的 stdout 未归档**——`capture/m3-2026-10-14/` 里只有 gate.txt 一份，要复现这五步就跑 `bash scripts/m5/lan_e2e.sh`。
  「与上面的门归档是**同一轮**（同一台 Mac、HEAD `99ebac0`、18:38 那一次）」是**编排者的操作记录**，不是档里查得到的事实：
  归档侧能钉住本轮结束时点的时间只有 gate.txt:72 里 SO 的 mtime `Oct 14 18:38:04 2026`（:65/:71 那两个 18:14 是 APK 的构建时刻），
  它钉得住门这一侧，钉不住 `lan_e2e` 那侧——
  两个输出同时刻落盘在仓内没有可核对的留痕，本节不把它写成既成证据。
  `aa5523d`/`983eb3e`/`046b13d` 三个提交只动门脚本本体、`832c953` 只动 `dto.rs` 的一条注释
  （各自 `git show --stat` 实证），都不改桌面行为 ⇒ 桌面面在这串提交上没有可回归的表面积。
  **41277 与 §8 的 41249 的对账**：§8 那个 `GZIP_TOTAL=41249` 出自 M5 轮的归档 `docs/superpowers/capture/m5-2026-10-14/lan-e2e.txt`
  （`lan-e2e.txt:543` 就是它的 GZIP_TOTAL 行，不是 gate.txt 的行号），本节的 `41277` 是 M3a 这轮重跑的读数——**两个时点、同一条 <204800B 门、都过**，
  后者不修正前者；两数之差本轮没有核过的成因，不编。
- 离线四门同轮读数（HEAD `99ebac0`，编排者亲跑，一次记全）：
  `bash scripts/m3/android_apk.sh` 末行 PASS（见上）· `bash scripts/m5/lan_e2e.sh` 五步 PASS（见上）·
  `cargo test --workspace` **215 passed / 0 failed、0 warning**（其中 `cargo test -p app --lib` 那 60 条是 Android 装配面的门）·
  `node --test`（`crates/app/ui`）**79 pass / 0 fail**。
  四道门的 stdout 只有 `android_apk.sh` 那份入了档（`gate.txt`），其余三条是本机直跑读数、未归档，重跑即得。
- **真机清单 U48–U55：`docs/superpowers/m3-acceptance.md`——2026-10-15 已首跑，判定栏已回填**。
  本清单要 **Mac×1 + 手机×1 两台真实设备**、同一 Wi-Fi，跑前 `bash scripts/m3/android_apk.sh` 全绿才算基线；
  10-14 用户关闭 USB 调试时八条判定栏全空（空 = 没跑，不许当成通过），10-15 重连后装机跑完。
  **结果**：U48 / U49 / U50 / U55 **PASS**，U51 拆两半（触屏等价口径 PASS、跨机互扫**环境阻塞**），
  U52 / U53 / U54 **未跑**——同一处 AP 隔离挡的（两机同 SSID 同 `/16`，单播双向 100% 丢、TCP 7445 拒），
  按 §0 口径连接问题不写进代码判定，所以 U51 那半句与 U52 / U53 / U54 **既不是 PASS 也不是 FAIL**，重跑前提写在 U51 判定栏。
  ⇒ 计划 `docs/superpowers/plans/2026-10-14-m3-android.md:835` 的收尾判据第 2 项原文是「U48–U55 判定栏有回填（PASS/FAIL/未触发各归其位）」——
  **八条判定栏现在全有读数，这一项成立**；没成立的是「未触发」那三类里有一处需要换网络才能收口，
  连同本轮登记的七项一起进 `m3-acceptance.md` §6 交给 M3b。
  归档：`capture/m3-2026-10-15/`（logcat 678 行 + 8 张截图 + Mac 侧对照读数），扫描读数见 `m3-acceptance.md` §4 末。
- 归档：`docs/superpowers/capture/m3-2026-10-14/gate.txt` **零命中**——既按取值形态扫，也按 `m3-acceptance.md` §4 那条裸词命令扫，
  口径同 §7 末条（§8 的 M5 归档就是这么扫的）；logcat 与截图待真机 run 后入同目录，入目录前先过同一条扫描。
  **10-15 真机那一批入的是 `capture/m3-2026-10-15/`**（装机与取证隔着一天，且那一轮的门产物已在上面这份里）；
  它的**裸词初筛不是 0 而是 5**——五条全是 easytier WARN 行里 Debug-print 的 `NetworkIdentity`，
  形状 `network_secret: None, network_secret_digest: Some([摘要已脱敏])`，**字段名在、取值不在**，
  按取值形态与按取值反查都是 0（逐字段计数在 `m3-acceptance.md` §4 末）。
  ⇒ 这条正是 §4 当初写「裸词只是初筛」预留的情形：**初筛非 0 不拦归档，取值形态非 0 才拦**。
- **终审登记的脚本隐患（M3b 一次重跑门时一起修）**：本轮**一行脚本没改**——改脚本就让「出厂脚本 ≠ 归档那版脚本」重新成立、
  行号口径退回两套；真正划算的时机是下一次合法重跑门 + 重新归档 + 重装 1.2G APK。下面四条只登记，
  行号是 `scripts/m3/` 这两个文件自己的实测行号（不带文件名的裸 `:NN` 照本节口径仍是 gate.txt）。
  ① **门跑的是散装 cdylib，不是包里的字节**：`scripts/m3/android_apk.sh:66`（`nm -D "$SO"`）与 `android_apk.sh:73`（`strings -a "$SO"`）
  都作用在 `android_apk.sh:26` 定义的 `SO=target/aarch64-linux-android/debug/libapp.so`，而本节的产物口径是 APK。
  归档那一轮就把错位摆在眼前：APK mtime `Oct 14 18:14:23 2026`（:71）vs SO mtime `Oct 14 18:38:04 2026`（:72）
  ——PASS 断言的字节在 APK 封板之后 23 分 41 秒（:71→:72 两个 mtime 相减）被重链过。
  本轮**字节已由 `unzip -p … | shasum -a 256` 手工对平**（见本节上文），所以这一条是**未被机器守住的不变量**，不是本轮读数有问题。
  修法：这两条断言改跑 `unzip -p "$APK" lib/arm64-v8a/libapp.so` 的导出副本，`android_apk.sh:97-98` 的 `stat`/`shasum`
  留作新鲜度指纹；再加一条「APK 里只有 `lib/arm64-v8a/` 一个 abi 目录」的断言（今天成立——已实测——但没有东西让它继续成立）。
  ② **`scripts/m3/toolchain_setup.sh:35` 会在自己那句人话提示之前退出**：
  `NDK_VER=$("$SM" --list 2>/dev/null | grep -oE 'ndk;27\.[0-9]+\.[0-9]+' | sort -uV | tail -1)`
  在 `set -euo pipefail`（`scripts/m3/toolchain_setup.sh:4`）下是「赋值取自管道」且**没有 `|| true`**，
  `sdkmanager` 不在、或装了但列表里没有 ndk;27.x 时 shell 死在
  `scripts/m3/toolchain_setup.sh:35`，`scripts/m3/toolchain_setup.sh:36` 那句告诉操作者装什么的话永远不打印。
  修法：补 `|| true`，与 `scripts/m3/android_apk.sh:42-43`、`android_apk.sh:47-48` 已有的写法同构。
  ③ **`scripts/m3/android_apk.sh:29`、`android_apk.sh:30` 还剩两处同类 SIGPIPE 假红**：`android_apk.sh:29` 是
  `java -version 2>&1 | head -1`——OpenJDK 打三行，`head` 读一行就关管道，写侧 SIGPIPE=141，pipefail 下整条门死掉且**不给任何消息**；
  `android_apk.sh:30` 更糟——`| grep -q 'version "17' || { echo "JDK 必须 17…"; exit 1; }` 在 SIGPIPE 时会**走进 `||` 分支**，
  把 JDK 版本没问题的人误报成版本不对。`android_apk.sh:36`（`cargo tauri --version | grep -qE`）同类，但单行输出、风险低。
  修法：`RT=$(java -version 2>&1 || true)` 再用 here-string 喂 `head`/`grep`，就是本文件 `android_apk.sh:38-41`、`android_apk.sh:90`
  已经在用的那个写法。
  ④ 顺带登记三条 Minor（一句话各一条，不展开）：`scripts/m3/android_apk.sh:81` 的 merged manifest 仍按 `head -1` 在 variant 之间任选（该钉 `universalDebug`）；
  `android_apk.sh:59` 的 `find -name '*.apk' | head -1` 该钉成 `app-universal-debug.apk`；
  `scripts/m3/toolchain_setup.sh` 不装 `platforms;android-37`/`build-tools;37.0.0`（全文只 `--install` platform-tools 与 NDK），
  新机器会「脚本绿、门红」，至少该在末尾把这两条 `sdkmanager` 命令打出来。
  **⇒ M3b 已收（2026-10-15，脚本 `a2e20a2`，一次合法重跑门 + 重新归档 + 重装 1.2G）**：四条全落在 `scripts/m3/`，门从四步变五步。
  「出厂脚本 ≠ 归档那版脚本」这条约束这一轮**没有被破坏**——顺序是**先提交脚本、再重跑门**，
  归档 `capture/m3b-2026-10-15/gate-five-steps-1246.txt`（81 行，`GATE rc=0` 在 :81）出自 `a2e20a2` 那一版。
  上面登记的行号是**改前**口径，下面只给改后事实与读数：
  ① 两条字节断言改跑 `unzip -p "$APK" lib/arm64-v8a/libapp.so` 的导出副本（BSD `nm` 不吃 stdin，所以落 `mktemp -d`、`trap` 退出时删），
  再加「APK 里 abi 目录恰好一个 `arm64-v8a`」（按 listing 精确比对，不 `| grep -q`）；`stat` 打三份、`shasum` 并排打两份。
  **这一跑就是那条不变量的现场演示**：`target/` 那份被重链（:72 `mtime=12:46:09`，晚于 APK 封板 :71 `12:43:43` 1 分 16 秒），
  两份 sha256 却相同（:74/:75 `ed1c3568…33245`）——**改前那种「断言跑散装那份」这次恰好没出错，出错与否本来就不归它管**；
  改后断言守的是装机那一份，散装那份只是构建中间物。
  ② 补 `|| true` 后判定交回显式守卫。复量必须在 `bash -c` 里做：**本会话 shell 是 zsh，`set -e` 语义不同**，
  同一句旧形在 zsh 子 shell 里照样走到下一行、会得出反的结论；`bash -c` 下旧形死在赋值行（rc=1、零输出），新形走到那句人话（rc=3）。
  ③ 三处同类假红（`java -version | head -1`、`java -version | grep -q 'version "17'`、`cargo tauri --version | grep -qE`）
  改成先 `VAR=$(cmd 2>&1 || true)` 再用 here-string 喂 `head`/`grep`——与本文件既有 `RT=`/`INST=` 写法同构。
  ④ 三条全收：merged manifest 钉到 `intermediates/merged_manifest/universalDebug`；APK 路径钉 `app-universal-debug.apk`
  （不再 `find … | head -1`）；`toolchain_setup.sh` 新增 ③b 装 platform 与 build-tools（compileSdk 读 init 生成物，
  platform 包名按前缀从 `sdkmanager --list` 取——仓库不发裸 `platforms;android-37`，在位的是 `android-37.0`），
  并按 `--list_installed` 只补缺的那条；该脚本因此也 `cd` 到仓库根。在位机器上 ③b 读数两条都是「已在位」、不重装。
  同一版脚本还加了第五步（静态钉 dev hook 的配置形态）——那条收的是**下面 dev 那一条**的半截，读数与判据写在那里，不在这儿重复。
- **桌面 dev 路径本轮无门覆盖（M3b 桌面回归项，不是 M3a 的 FAIL）**：`crates/app/tauri.conf.json:7`（`beforeDevCommand`）
  与 `crates/app/tauri.conf.json:9`（`beforeBuildCommand`）由 `6c64ead` 从 `npm --prefix ui run …` 改成了 `npm run …`。
  **已证的部分**：`beforeBuildCommand` 由 Android 门实跑过——归档 :11（`vite v8.3.4 building client environment for production...`）
  与 :20（`✓ built in 71ms`）就是它成功的输出；这同时**反证 hook 的工作目录不是 `crates/app`**——那里没有 `package.json`
  （只有 `crates/app/ui/package.json`），`npm run build` 在 `crates/app` 跑不起来。
  **未证的部分**：`scripts/m5/lan_e2e.sh:27` 走的是 `npm run build --prefix crates/app/ui`（不经 tauri CLI），
  所以桌面 `cargo tauri dev` 那条路径本轮没有任何门覆盖它 ⇒ 登记 M3b：跑一次 `cargo tauri dev` 并把读数记进本台账。
  **⇒ M3b 已跑（2026-10-15 11:43–11:55，归档 `capture/m3b-2026-10-15/desktop-dev.txt`；A/B 是修之前，C/D 是修之后）**，读数一句话：
  **（修之前）`cargo tauri dev` 从仓根跑不起来，从 `crates/app` 跑得起来**——
  ① 仓根：`BeforeDevCommand` 死在 `npm error path …/os-chat/crates/package.json`（ENOENT，5 秒内自己退出，无窗口无 vite）；
  ② `crates/app`：`VITE v8.3.4 ready in 127 ms` + `Local: http://127.0.0.1:1420/` → `Compiling app v0.1.0` →
  `Finished dev profile in 6.82s` → `Running …/target/debug/app`，`curl` 打 devUrl 得 **200 / 349B**，
  应用侧出 `事件出界 circle:changed`、`roster changed → v4`。
  **根因是 CLI 的目录解析不是本项目代码**：`tauri-cli-2.12.2` 的 hook cwd 取 `dirs.frontend`（`src/dev.rs:158`），
  而 frontend 只在**当前目录往下 3 层**内找 `package.json`（`src/helpers/app_paths.rs:157` + `:70` 的 `max_depth(3)`），
  找不到就退成 `tauri.parent()`（`app_paths.rs:148`）——仓根时 `crates/app/ui/package.json` 在第 4 层 ⇒ 退成 `crates/`；
  在 `crates/app` 时它在第 2 层 ⇒ `crates/app/ui`。Android 门从来不撞这条，因为 `scripts/m3/android_apk.sh:55` 就是
  `(cd crates/app && cargo tauri android build …)`。
  **登记时那句「已证的部分」的锚点写歪了，这里推翻**：`beforeBuildCommand` 的证据是出厂归档的 **:26**
  （`Running beforeBuildCommand \`npm run build\``）连同它后面那段 `✓ built in 56ms`；:11/:20（`71ms`）是门脚本自己
  step ② 的 `npm run build --prefix crates/app/ui` 的输出，不是 hook 的。结论方向没变（hook 的 cwd 不是 `crates/app`，
  而是 `crates/app/ui`），但那条「npm run build 在 crates/app 跑不起来」的推理当时是靠错锚点撑起来的，现在由 B 那发实测撑着。
  **改这条之前先量过字节**：`crates/app/tauri.conf.json` 的 `build` 段（含两个 hook）**不进 `libapp.so`**——
  对 `target/aarch64-linux-android/debug/libapp.so` 跑 `strings -a | grep -oE` 数出来的读数是
  `beforeDevCommand` / `beforeBuildCommand` / `devUrl` / `frontendDist` 各 **0**，而同一个文件里
  `trafficLightPosition` **2**、`dragDropEnabled` **2**（`app` 段的窗口配置确实是编进去的）。
  机制也不只在 `tauri-codegen-2.7.2/src/context.rs:178,182` 那里「只读 `config.build` 来定位资源」——
  真正把两个 hook 丢掉的是 `tauri-utils-2.10.1/src/config.rs:4637-4638`：`impl ToTokens for BuildConfig`
  把 `before_dev_command` / `before_build_command` 直接写成 `quote!(None)`，编进产物的那份 config 里它们恒为 `None`。
  **但「不编进产物」这句当时说宽了，这里收窄成「不进 `libapp.so`」**：APK 里确实另有一份 config 副本
  `assets/tauri.conf.json`（本轮 `unzip -v` 量到 `2415 B → Defl:N 1204 B`、CRC `26f7c81c`；
  它在壳工程里的那一份 `crates/app/gen/android/app/src/main/assets/tauri.conf.json` mtime `11:54:52` 落在门 step ③ 区间内——
  注意这份也不是源件，`app/.gitignore:3` 就忽略着它——gradle 再把它 merge 进
  `intermediates/assets/universalDebug/mergeUniversalDebugAssets/tauri.conf.json`）；
  那份是解析后重新序列化的形态（本轮 `python3 -c json.load` 读出来核对过：它的 `build` 段比我写的那份多
  `"wait": false`、`"removeUnusedCommands": false`、`"additionalWatchFolders": []`、`"windows": {"staticVCRuntime": true}` 四项默认值，
  `devUrl` 也被补成带尾斜杠的 `http://127.0.0.1:1420/`）；
  产物里没有任何一方把这份副本**当配置用**：Rust 侧 `strings -a libapp.so | grep -c "tauri.conf.json"` = **0**
  （同一个 SO 里 `tauri.conf` 只 1 命中，且不带 `.json` 后缀）；壳工程 Kotlin 全文 `assets` **0 命中**；
  APK 的 `classes.dex` 里确实有这个文件名字面量，出处是 `tauri-2.12.2/mobile/android/.../plugin/PluginManager.kt:231`
  `FsUtils.readAsset(context.assets, "tauri.conf.json")`——但那段只反序列化 `plugins` 一个字段
  （`:234` 配 `FAIL_ON_UNKNOWN_PROPERTIES=false`，`:243-245` 的 `internal class Config { lateinit var plugins }`），
  而 `loadConfig` 在整份 tauri-api 里**只有定义、没有调用点**（grep `loadConfig` 只命中 `:230` 那一行）。
  ⇒ 改 `build` 段对运行时惰性；**真要改 `plugins` 段，这份 asset 就是活的，得按改产物的规矩办**。
  （先记这两组实测是因为我一开始写的是「改 `beforeDevCommand` 会换掉编进 `libapp.so` 的 config ⇒ APK 变字节」——那句是**错的**，已推翻。）

  **⇒ 这一条已经修了，不是「按使用规矩收」**：`crates/app/tauri.conf.json:7` 现在钉成对象形态
  `"beforeDevCommand": { "script": "npm run dev", "cwd": "./ui" }`。类型事实：`build.before_dev_command`
  是 `tauri-utils-2.10.1/src/config.rs:3722-3735` 的 `BeforeDevCommand::ScriptWithOptions { script, cwd, wait }`
  （`untagged` + `rename_all = "camelCase"`，`wait` 是 `#[serde(default)]` ⇒ 不写就是 `false`，与原字符串形态同行为）；
  CLI 2.12.2 依赖的正是仓里 lock 的这份 2.10.1。相对 `cwd` 为什么落在 `crates/app/ui`：`dev.rs:148` 先
  `set_current_dir(dirs.tauri)`，`:158` 取 `script_cwd.unwrap_or(dirs.frontend)`，`:171/:181` 交给 `Command::current_dir(cwd)`。
  RED = 上面 A 那发（仓根 ENOENT）；GREEN = 同一天修完两发（归档 `desktop-dev.txt` 的 C/D 段）：
  **仓根**`Running BeforeDevCommand (\`npm run dev\`)` → `VITE v8.3.4 ready in 97 ms` → `Compiling app v0.1.0` → `Running target/debug/app`；
  **`crates/app`**同一条 hook → `ready in 95 ms` → `Finished dev profile in 0.28s` → 起来。
  两发都用 `OSCHAT_DATA_DIR=$(mktemp -d)`（用完已删）起隔离身份，`manual reconnect` **0 条**（B 那发 23 条），
  只剩 `局域网发现未就绪: Address already in use (os error 48)`——用户的 `./target/release/app`（97602）还占着 UDP 7444，与这条路无关。
  **`beforeBuildCommand` 故意留在字符串形态**：`build.rs:166` 同样先 chdir 到 `dirs.tauri`、`helpers/mod.rs:75-80`+`:94`
  的 `run_hook` 语义与 dev 一致，所以给它相对 `cwd` 也是确定的——但它已被两轮门实跑过（`capture/m3b-2026-10-15/gate.txt:26`、
  `gate-rerun-1154.txt:26`，两份都是 `Running beforeBuildCommand \`npm run build\``），
  本轮唯一要证的是「dev 那条 hook 修好了且不改字节」，没有理由同时给 build 侧加一个未验变量。
  **字节判定（复量过）**：改完 config 重跑门 ⇒ 末行 `M3a APK GATE PASS: 四步全绿（真机验收 U48–U55 归 m3-acceptance.md）`
  （归档 `capture/m3b-2026-10-15/gate-rerun-1154.txt`，75 行；与 10:42 那一轮 `gate.txt` `diff` 只差 8 行——:20/:40 的 vite 时长、
  :42/:52 的 cargo 时长、:50 那条连接的端口号、:65/:71/:72 的 mtime，其余 67 行一致）；
  `build.rs` 确实因 `tauri.conf.json` 变了而重跑（SO mtime `11:54:51` 是新的）、重链出来的 `libapp.so` 与 10:42 那一轮
  **同一个 sha256** `9b8cc33ae6cdbd8cc86f2494bc1bf61fb4cd9d364c72bb38bc568dd53f006cc8`（两份归档各在 :73）
  ⇒ **代码字节没动，装机不欠**。两份归档的 APK 总长都是 `1,268,720,162 B`，但这只是**等长**——里面那份
  `assets/tauri.conf.json` 内容确实变了，整包 sha 本轮没比 ⇒ 不拿等长当「同一份产物」的判据。
  **仍未收的是这半截**：门从来不覆盖 dev 路径（`scripts/m3/android_apk.sh` 不跑 `cargo tauri dev`），
  这条不变量现在靠两发实测 + 本台账撑着；要机器守住得改脚本 ⇒ 与 ①②③④ 同一轮合法改脚本一起收。
  **⇒ 已收（2026-10-15，同一版脚本 `a2e20a2`）**：`scripts/m3/android_apk.sh` 从四步变五步，第五步是**静态**断言——
  读 `crates/app/tauri.conf.json` 的 `build.beforeDevCommand`，要求它是 `{script, cwd}` 对象形（字符串形直接红，
  消息点名「仓根那条路径在 `crates/package.json` 上 ENOENT」即上面 A/B 两发），再 `path.resolve("crates/app", cwd)`
  解析出目录并确认那里的 `package.json` 有 `dev` 脚本。读数在归档 `capture/m3b-2026-10-15/gate-five-steps-1246.txt` :78
  （`dev hook = \`npm run dev\` @ …/crates/app/ui（dev 脚本：vite）`）。
  RED 不是纸面推的：把 `beforeDevCommand` 临时改回字符串形跑这一步 ⇒ 红；改回对象形 ⇒ 上面那行绿。
  **为什么不真起 dev server**：`cargo tauri dev` 会开一个窗口并占 UDP 7444（局域网发现端口），
  门与真机验收并跑就抢那一格——上面 pid 97602 那条 `Address already in use (os error 48)` 就是这个抢法现场发生的；
  而这条断言要防的是「hook 退回字符串形」那个**配置事实**，静态读配置已经足够，不需要跑起进程。
  语义锚点仍是 `dev.rs:148`（chdir 到 `dirs.tauri`）→ `:158`（取 `script_cwd.unwrap_or(dirs.frontend)`）→ `:181`
  （`Command::current_dir(cwd)`）⇒ 相对 `cwd` 相对 `crates/app` 解析，所以断言里那句 `path.resolve("crates/app", cwd)` 就是 CLI 的落点。
  **这条静态门不替代 C/D 那两发实测**：它守的是配置形态，不证「CLI 真的能跑起 vite」；两发实测的读数留在 `desktop-dev.txt`。
  **B 那发里的两条 WARN 不算这条路的判定**：`局域网发现未就绪: Address already in use (os error 48)` 与 23 条
  `manual reconnect … connect timeout` 是因为跑 dev 时机器上从 08:56 起就有用户的 `./target/release/app`（pid 97602）
  在跑**同一份配置、同一个 `dev-1` 身份**——UDP 7444 被它占着、hub 会话也被它占着；网络没问题的反证是同一时刻
  手机端 `在线 1/1`（`capture/m3b-2026-10-15/07-u49f-重新入圈在线.png`）。干净复跑要么先退掉在跑的那一份，
  要么用 `OSCHAT_DATA_DIR`（`crates/osshare/src/config.rs:90-99`）起一份隔离配置。

- **M3b 第一段重跑门（2026-10-15 10:42，含 `96903ea` 的树）**：`scripts/m3/android_apk.sh` 四步全绿，
  末行 `M3a APK GATE PASS: 四步全绿（真机验收 U48–U55 归 m3-acceptance.md）`（:75），归档 `capture/m3b-2026-10-15/gate.txt`。
  - **行号口径这一轮只有一套**：`scripts/m3/` 最后一次改动是 `046b13d`，本轮**一行没再动**（改的是 `discovery.rs` 与
    `scripts/m1/deploy_vps.sh`）⇒ 新归档出自**当前 HEAD 上那份脚本**，本节那些不带文件名的归档 `:NN`
    （`:65` 的 `ls -lh`、`:66-70` 三条断言、`:71-73` 指纹三行、`:75` 末行 PASS）对两份归档同时成立，不必再换算另一版；
    上面 ①②③④ 里带 `android_apk.sh:` / `toolchain_setup.sh:` 前缀的是**脚本行号**，口径不变。新档也是 **75 行**。
    （第三份 `gate-rerun-1154.txt`——11:54 为验 dev hook 那行改动换不换字节而重跑的那一发——同样 75 行、同一口径：
    `scripts/m3/` 到 11:55 为止仍一行没动。）
  - **产物指纹**：APK `1,268,720,162 B` mtime `Oct 15 10:42:03`；SO `630,649,088 B` mtime `10:41:52`；
    `shasum -a 256 libapp.so` = `9b8cc33ae6cdbd8cc86f2494bc1bf61fb4cd9d364c72bb38bc568dd53f006cc8`。
    **与出厂那轮的差**：APK 净 **+704 B**（出厂 `gate.txt:71` = `1,268,719,458 B`）——真机侧的装机读数在
    `m3-acceptance.md` §6 第 1 项末条。
  - **① 那条 SO/APK 错位本轮没有复现**：SO mtime 早于 APK **11 秒**（出厂那轮晚 23 分 41 秒）⇒ 这次封板用的确实是刚链好的字节。
    但**别把它读成修好了**：`nm`/`strings` 两条断言仍作用在散装 `target/aarch64-linux-android/debug/libapp.so` 上，
    那个不变量依旧没被机器守住，本轮只是同一次门里「先链后封」的顺序碰巧对了。① 的修法（改跑 `unzip -p` 的导出副本 +
    钉 abi 目录）与 ②③④、「桌面 dev 路径无门覆盖」四条**全部仍在册**，等下一次合法改脚本时一起收。
    **这句写于 10:42 那一轮，当时口径留着不改**；11:53 之后「桌面 dev 路径」这条已收窄——hook 本身修了、dev 两发实测绿了，
    在册的只剩「门覆盖 dev 路径」那半截（见上面那条末段）。
- **M3b 平台面 Task 7 Step 1 四门复量（2026-10-15 16:47–17:02，HEAD `ec4c605`；手机未插电，本段全部为设备无关读数）**：
  - `bash scripts/m5/lan_e2e.sh` 末行逐字 **`M5 LAN_E2E PASS: 五步全绿`**。① `cargo test --workspace` 32 个测试二进制全
    `test result: ok`、合计 **221 passed / 0 failed**（上面 §9「215 passed」是 M3a 轮读数，留档不覆写）；
    ② `node --test`（`crates/app/ui`）**pass 85 / fail 0**（M3a 轮 79 → 增量是本档 Task 4 的 composerHint 等 6 条）；
    ③ vite v8.3.4 / 27 modules / `✓ built in 75ms`，显示三行 `index.html 0.39 kB │ gzip 0.26 kB`、
    `index-CwcUGvhm.css 11.74 kB │ gzip 3.40 kB`、`index-D0MhenJ2.js 108.40 kB │ gzip 38.32 kB`；
    ④ **`GZIP_TOTAL=41496`**、`UI BUDGET PASS: 41496B < 204800B（依赖只有 vue 本体，无组件库）`；
    ⑤ 宿主 release `Finished` in 19.44s（该步是这道门自带编译，**不是** Android 重编——本档 Android 面只有 Task 6 那一次封板）。
  - `bash scripts/m2/integration_local.sh` 末行逐字 **`INTEGRATION PASS`**、`GATES: G1 G2 G7 G3 G4 G6 G5`、
    `CLEANUP OK: 无残留进程`。七条 `GATE G* PASS` 行**逐字折进本台账**（口径同其它门：仓外报告不算归档面），
    顺序即 `GATES:` 那一行：
    - `GATE G1 PASS: 双向文本互发：RESULT+RECV+inbox 同一 id，size 15B/15B；文本 --path 非零退出且有人话文案`
    - `GATE G2 PASS: 双向文件互发 256MB/64MB，两侧 sha256 一致，blob 落 blobs/<id>/<name>`
    - `GATE G7 PASS: 双 serve（含分享面）RSS 均 ≤45MB/实例`
    - `GATE G3 PASS: kill 后未从 0 重传：界后首个 sending sent=8388608B ≥ 6291456B（tmp 前缀 8192KB），全量校验一致，收件箱单行；续传送达 4s`
    - `GATE G4 PASS: 篡改 tmp 并补齐到 total → 界后首个 sending sent=262144B < 1048576B（确证从 0 整传）→ sha256 一致、收件箱单行、tmp 已删；整传送达 222s`
    - `GATE G6 PASS: all 展开为 dev-2/dev-3（排除自己）：dev-2 delivered、dev-3 queued —— 部分送达是逐设备真相，不是聚合结论`
    - `GATE G5 PASS: dev-3 上线 → 补达实测 2s（门槛 ≤5s；判别窗 2s<25s（退避 30s）；上线冲刷见 crates/osctl/src/run.rs 的 PeerEvent::Online 分支：首冲 + 2s 二次冲刷）`
    **G4 那 222s 的退避 caveat 就记在这七行旁边**：本轮 stdout 里同一 id（`01a13ec3-e8f1-…`，UUID 尾部照
    `m2-share-acceptance.md:209` 既有形态收成省略号、不入文）连打三条——**下面这一行是三条归并的摘录，不是一条逐字**
    （逐字各条只差预算数字：`OUT INFO: 01a13ec3-e8f1-… dev-2 在等退避 ⇒ 沉默预算 120s（送达窗 256s 不变）`、
    同前缀 `150s`、同前缀 `210s`），之后才 `G4 INFO: 失配整传送达耗时 222s（窗 256s；64MB 整传）`
    ——三段退避全在诚实窗内，判据（界后首个 `sent=262144B` = 4×64KiB，确证从 0 整传）与速率无关、成立；
    登记这条只是说明耗时那一列不是本机吞吐，不重跑。
    其余 INFO 读数（反引号内逐字，含此前被截掉的尾注）：
    `G2 INFO: 256MB 送达耗时 2s（窗 600s）——与 G3/G4 的 INFO 同批给 Task 14 做速率对照`、
    `G7 INFO: pid=88936 rss=31392KB（门槛 ≤46080KB）`、
    `G7 INFO: pid=88937 rss=31488KB（门槛 ≤46080KB）`、`G3 INFO: 送达耗时 4s（窗 2048s；前缀 8192KB 后续传 ≈504MB）`；
    G5 补达 2s（门槛 ≤5s，见上面 G5 那行）。（本轮 stdout 里还有第四条 `OUT INFO`，是 G3 那个 id 的一发退避：
    `OUT INFO: 01a13ec3-9441-… dev-2 在等退避 ⇒ 沉默预算 120s（送达窗 2048s 不变）`，同样在窗内。）
  - `bash scripts/m2/cross_check.sh`（G8，docker 在位——**没有「本轮未复量」要登记**）末行逐字
    **`G8 PASS: ① osshare-proto × msvc(宿主) ② osshare+osnet × linux-musl ③ osshare+osnet × windows-gnu（只 check，不链接不打包）`**，
    读数 `DOCKER_EXIT=0 MUSL_EXIT=0 GNU_EXIT=0 MSVC_EXIT=0`、
    `TOOLCHAIN rustc=rustc 1.96.1 (31fca3adb 2026-06-26) protoc=libprotoc 3.21.12 musl-gcc=/usr/bin/musl-gcc mingw-gcc=/usr/bin/x86_64-w64-mingw32-gcc`。
    **取证落点本轮改了口径（判据与构建面一字未动）**：该门默认把读数**覆写**进 M2 出厂归档
    `capture/m2-cross/cross_check-readings.txt`（`c13be36` 入仓）——复量一次就销毁一次历史证据；
    本轮经脚本自带的 `G8_LOG_DIR` 覆盖口把读数出点改到仓外临时位，仓内归档件**零改动**（`git status` 复核）。
    下一次再复量同此，或等一个裁定把「复量不覆出厂档」钉进脚本。
  - `bash scripts/m2/ui_budget.sh` 单独复量：分项逐字 `273 index.html` / `3409 assets/index-CwcUGvhm.css` /
    `37814 assets/index-D0MhenJ2.js`、`GZIP_TOTAL=41496`、末行 `UI BUDGET PASS: 41496B < 204800B（依赖只有 vue 本体，无组件库）`
    ——与 lan_e2e ④ 步等值（同一组 dist 字节、确定性压缩）。
- **ui_budget 41496 的三轮对账（Task 4 的 41496 / Task 6 vite 显示的「≈41,980」/ 本轮 41496）**——本轮在同一组 dist 上实测拆解：
  新鲜读数与 Task 4 **逐文件字节相等**（273+3409+37814=41496；内容哈希文件名 `index-D0MhenJ2.js`/`index-CwcUGvhm.css`
  三轮同名同字节，Task 4→Task 6→本轮前端没再动过）。Task 6 那三个数是 **vite 自己构建摘要的显示列**，不是任何一条门的字节读数：
  vite 8.3.4 的 kB 口径经本轮 raw 列钉死为 **1000 基 + 截断两位**（391→0.39、11749→11.74、108407→108.40 三条同时成立，1024 基对不上）；
  同口径套回 gzip 列，vite 那三行背后的真实字节只被约束成 html ∈[260,270)、css ∈[3400,3500)、js ∈[38320,38400)，
  三个下界相加 260+3400+38320 = **41980**、三个上界相加 270+3500+38400 = 42170 ⇒ **vite 自己的总量口径是 [41980, 42170) B**
  （「41.98 kB」= 逐行截断后的显示值相加，正是这个区间的下界，本来就是算术假想数、不是测量）。
  **本轮 41496 不在这个区间里**（比下界还低 484 B），**而两数仍然不矛盾——理由不是包含，是两边量的就不是同一个东西**：
  vite 那一列是它对**同一组 raw 字节**用**自己那套压缩器**估出来的显示值，从来不是任何一条门的字节读数；
  门的读数口径是 `gzip -c -9` 打出的产物字节数。**两者之间既不需要包含关系，也不该有等式**。
  压缩器确实不同形：`gzip -c -9` CLI 每行 = node zlib L9 + GNU gzip 对文件输入多写的 FNAME 头（basename+NUL：11/19/18 B），
  三行等式逐字成立（262+11=273、3390+19=3409、37796+18=37814）；而 vite 的 js 区间 [38320,38400) **任何 node zlib level 都复现不了**
  （L4=38973、L5=38012 夹住它）⇒ 出自 vite 自己的实现。
  **字节级锚点只有一条：273 + 3409 + 37814 = 41496（Task 4 ↔ 本轮，逐文件实测相等）。**
  **结论（2026-10-15 复核修订）**：本轮读数对 Task 4 是**逐字节等**；对 Task 6 只是**同一组 raw 字节的另一套显示口径**，
  与其 [41980,42170) 区间**无包含关系**（41496 在区间外、低 484 B）。本条先前写的「区间 [40980, 42170)、41496 落在其中」
  是下界算错（260+3400+38320 得 41980，不是 40980）搭出来的一座假桥接——结论没变（不矛盾），**理由换成上面那句**，桥已拆。
- **Task 6 打包门（本档唯一一次合法 Android 重编，2026-10-15 16:31–16:32）读数结转**——末行逐字
  `M3a APK GATE PASS: 五步全绿（真机验收 U48–U55 归 m3-acceptance.md）`（括号里的 U 号仍是旧文案，平台面条目在同一文件
  已是 §7 U56–U60——那是门脚本的一行措辞，下一次**合法**改脚本时顺手修，本轮不为它动脚本）：
  APK `crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`
  **1,269,980,527 B** · mtime `Oct 15 16:31:58 2026`（`ls -lh` = 1.2G）——相对 12:46 那发封板的 `1,268,799,138 B`
  （`capture/m3b-2026-10-15/gate-five-steps-1246.txt` :71）净 **+1,181,389 B**，本平台面（Kotlin 服务+图标+Rust platform+前端两处）的体积代价记这里；
  `target/aarch64-linux-android/debug/libapp.so` **631,909,376 B** · mtime `16:31:52`，APK 导出副本（gate ① 修后断言对象）mtime `16:32:05`，
  **两份 sha256 并排逐字相同 `79940eeba4d99ade8ccc69cbd01e0694fafa8ac39a2b8a5d8938e11205a421b2`**；
  JNI 入口符号（`Java_com_oschat_app_Rust*`）= **22**；APK 里 `libapp.so` 命中 `/index.html` = **6**；
  vite ② 的 gzip 三行与上面复量轮同值；`uses-permission` 申请集**恰五条**逐字：
  `android.permission.FOREGROUND_SERVICE`、`android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING`、
  `android.permission.INTERNET`、`android.permission.POST_NOTIFICATIONS`、`com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`；
  `service 声明 = <service android:name="com.oschat.app.KeepAliveService" android:exported="false" android:foregroundServiceType="remoteMessaging" />`（恰好一条，结构断言在门里）。
  全量输出 86 行暂存 `/tmp/task6-gate-run.log`（仓外，重启即失）——本节是该读数的归档面。
- **U56–U60 设备面：本轮未跑**（手机未插电，全程零 `adb` 调用、零 `narrow_viewport.sh`）——
  清单与装机/回归程序（计划 Task 7 Step 2–7）已成文于 `m3-acceptance.md` §7（含 §7.0 装机位）——口径如实写：
  **§7.0 装机块与计划逐字符一致；U56–U60 五条是程序逐字、措辞随本档就地微调**（去掉粗体、「第一条从 1 变 0」→「第一条计数从 1 变 0」、
  「我落档」→「agent 落档」、常驻通知那句补一处分说），命令与判据内容一字未改，
  各条判定栏一律「待装机复验」；`capture/m3b-platform-<日期>/` **本轮未建、落档 0 份**（设备轮跑
  `scripts/m3/narrow_viewport.sh` 时按其 `OUT` 默认路径自动建目录并落 `narrow-viewport.json`/`.png`），
  那条卫生扫描（`grep -rniE 'secret|device_token|intro'` 应为空命中）随取证件一起留给设备轮。
  本轮两份仓内文档改动已按 §7 末四条**取值形态** pattern 扫过：**零命中**；无独立 6 位匹配码、无设备序列号、无私钥形态。
- **已知限制原样带过（spec §9 首行 + 华为行）**：API ≥ 33 的 `POST_NOTIFICATIONS` **运行时请求路径本档未写**——
  如实登记：这台是 API 31，通知默认可发；**换 13+ 设备前必须补 `PermissionHelper` 那条请求，否则通知静默不出现**；
  华为 EMUI 省电黑名单不归 app 管（`remoteMessaging` 也救不了强杀），U60 那一发专门量这个。
- **四门 stdout 归档形态要说清**：本轮四道门的完整输出都只在本机仓外临时文件（`/tmp/task7-*.log`），
  **未落仓**——按 spec §1 完成判据 5，台账要的是读数复量，四条命令均设备无关、重跑即得；
  正式的门归档件（gate.txt 那一级）等装机轮与设备证据一起进 `capture/m3b-platform-<日期>/`。
