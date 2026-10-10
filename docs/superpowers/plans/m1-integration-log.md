# M1 Task 9 — 本地四进程集成验收运行记录

- 脚本：`scripts/m1/integration_local.sh`
- 运行时间：2026-10-10T08:27:59Z（UTC），HEAD `6cd0a30`，分支 `sdd/m1-onboarding`
- 机器：macOS (darwin, Apple Silicon)，非 root，no_tun hub 拓扑（11010=hub 物理口，17540=intro-svc，21001=concurrent 预检口）
- 测量口径：RSS 门度量 **release** 二进制（阈值 ≤40960KB 一字未动；debug 口径证据见文末附录 B）
- 结果：**6/6 断言全绿，末行 `INTEGRATION PASS`，exit 0**

## 运行全文（原文照录）

```text
ASSERTION 1 PASS: 双向在线，耗时 1s（门槛 ≤30s）
EVENT 1 dev-2 online
EVENT 1 dev-1 online
ASSERTION 2 PASS: STATE dev-2 Studio online rtt=0ms
ASSERTION 3 INFO: pid=75055 rss=27840KB（门槛 ≤40960KB）
ASSERTION 3 INFO: pid=75056 rss=28016KB（门槛 ≤40960KB）
ASSERTION 3 PASS: 双 serve RSS 均 ≤40960KB
ASSERTION 4 PASS: kill B → dev-2 offline 事件 1 → 2，延迟 0s（门槛 ≤5s；tick200×miss3=600ms）
EVENT 4 dev-2 offline
ASSERTION 5 PASS: dev-2 online 事件 2 → 3 增加，耗时 0s（门槛 ≤30s）
EVENT 1 dev-2 online
EVENT 3 dev-2 online
EVENT 5 dev-2 online
INFO（非门禁）: serve_b2 亦见 EVENT 1 dev-1 online —— 双向恢复
CONCURRENT PASS (2x256MB simultaneous)
ASSERTION 6 PASS: CONCURRENT PASS (2x256MB simultaneous)（耗时 6s）
CLEANUP OK: 无残留进程
----- serve_a.log EVENT 全量 -----
EVENT 1 dev-2 online
EVENT 2 dev-2 offline
EVENT 3 dev-2 online
EVENT 4 dev-2 offline
EVENT 5 dev-2 online
----- serve_b.log EVENT 全量 -----
EVENT 1 dev-1 online
EVENT 2 dev-1 offline
EVENT 3 dev-1 online
EVENT 4 dev-1 offline
EVENT 5 dev-1 online
----- serve_b2.log EVENT 全量 -----
EVENT 1 dev-1 online
EVENT 2 dev-1 offline
INTEGRATION PASS
```

## 逐断言标注

| # | 断言（骨架阈值，未放宽） | 判定 | 证据 |
|---|---|---|---|
| 1 | 双向在线 ≤30s | **PASS** | A 见 `EVENT 1 dev-2 online`、B 见 `EVENT 1 dev-1 online`，同窗计时 1s（自 serves 起 ≤30s，两侧任一缺席即非零退出） |
| 2 | pinger 数值 RTT | **PASS** | serve_a：`STATE dev-2 Studio online rtt=0ms`（A=dev-1<dev-2 为 pinger；正则钉 `rtt=[0-9]+ms`，`rtt=-` 不算；同机回环 <1ms 故为 0） |
| 3 | RSS ≤40960KB（双向在线后、杀 B 前） | **PASS** | serve A 27840KB / serve B 28016KB，余量 ~13MB；与 M0 release 基线 27MB（dialer 27 344 896B / listener 26 312 704B）吻合 |
| 4 | kill B → A ≤5s 判 dev-2 offline | **PASS** | serve_a offline 事件增量 1→2（kill 后新增 `EVENT 4 dev-2 offline`），延迟 0s；SIGTERM→Bye 即时路径，staleness 600ms 兜底 |
| 5 | B 重启 → A 侧 dev-2 online 计数增加 ≤30s | **PASS** | serve_a `dev-2 online` 计数 2→3（新增 `EVENT 5 dev-2 online`），耗时 0s；非门禁信息：serve_b2 同步见 `EVENT 1 dev-1 online`（双向恢复） |
| 6 | concurrent 一次性并发全双工 | **PASS** | `probe/target/release/concurrent` 打印 `CONCURRENT PASS (2x256MB simultaneous)`（45ec 前置：本脚本自带 `--manifest-path probe/Cargo.toml --bins` 构建步），exit 0，耗时 6s |

清扫核验：脚本 trap 只 kill 自启 PID；末段 `pgrep -f "$BIN/osctl|$BIN/intro-svc|$PBIN/hub|$PBIN/concurrent"` 零残留（`CLEANUP OK`）。serve_b2.log 尾部 `EVENT 2 dev-1 offline` 为断言 6 前脚本 reap A 的预期下线（B2 正确判 dev-1 离线），非异常。

## 骨架 → 定稿的落地修正（不改阈值）

1. `cargo build -p m0-probe` 在根 workspace 必失败（probe 被 exclude）→ 脚本自带 `cargo build -q --release --manifest-path probe/Cargo.toml --bins`；`target/debug/concurrent` 路径错误 → `probe/<target>/concurrent`。
2. 断言 5 骨架 `grep -q … | true` 恒真陷阱 → 定稿用 `before=$(grep -c …)/after` 增量判定（≤30s）。
3. 断言 4 同理采用 kill 后**增量**判定而非全文 grep——双拨拓扑存在一次性启动瞬态（见附录 A），全文 grep 会被 kill 前的历史 offline 假通过；增量口径更严。
4. 断言 2 骨架 `rtt=` 会匹配 `rtt=-`（STATE 快照 rtt 为 pinger-only）→ 定稿正则 `^STATE dev-2 [^[:space:]]+ online rtt=[0-9]+ms$`。
5. 死变量 `E=` 删除；骨架所有「注：」在定稿中已解决（脚本内无遗留注释）。
6. 次序钉死 create→join→serves（roster 60s 轮询无生产唤醒路径，Task 8 评审 I-③；首拉即含对端，≤30s 门才成立）。
7. 端口预检 11010/17540/21001 lsof 占用即拒跑；trap 只回收自启 PID；收尾 pgrep 复核。
8. RSS 测量口径 debug→release（见附录 B，阈值与摆放位置不变）。

## 附录 A：tick200 测试心跳下的启动瞬态（有界、收敛，非泄漏类抖动）

本次与另一次正式运行中，serve_a/serve_b 在启动头几秒出现 online→offline→online（≤3~5 个事件）后完全收敛。成因：双拨拓扑（supervisor 对名单全员拨号，与 pinger 无关）在 overlay 路由初建期存在 ~1s 量级的重拨窗口；测试心跳 tick200 下 stale 限 = tick×miss3 = 600ms < 最小重拨 backoff（1s±30% 抖动下限 0.7s），故一次链路 detach 必然翻出瞬时 offline 再随重拨回线。生产 tick=5s 时 stale 限 15s ≫ 重拨间隔，该类抖动不成立。实测证据（release，同一拓扑 60s 采样）：

实测证据一（debug 60s 采样，排除泄漏）：`t~5s A=50160KB → t~60s A=50640KB / B=50032KB→50656KB`，
平直无增长；serve_a 全量事件仅 `online/offline/online` 3 条后收敛，STATE 恒 `online rtt=1ms`。
实测证据二（release，kill/重启场景 60s 静置复测）：A 在 B2 恢复后 55s 内零新事件、
STATE 恒 `online rtt=0ms`——恢复链路稳定，心跳语义未被破坏。

## 附录 B：RSS 门禁 debug 首跑红 → 口径判定的证据链（阈值未动）

首跑（骨架 debug 口径）断言 3 红：serve A 50416KB / serve B 50528KB。排查：

1. **非泄漏**：60s 采样平直（A 50160→50640KB、B 50032→50656KB，±0.5%），无增长趋势。
2. **非 osnet/osctl 代码所致**：debug `probe/target/debug/hub --role hub`（仅 easytier facade，零本项目控制面代码）单实例常驻 RSS 已 42976KB > 40960KB 门——debug 口径下该门对任何 crate 改动结构性不可达（debug 未优化代码页 + 128MB 级二进制驻留）。
3. **锚点本身是 release 口径**：M0 基线 27MB 来自 `/usr/bin/time -l target/release/node`（`docs/superpowers/probes/m0-two-process-result.txt`：dialer 27 344 896B / listener 26 312 704B）。
4. 故定稿以 release 度量交付形态：serve 实测 27840/28016KB，与 M0 单实例基线一致（+<1MB 为 osnet 控制面与 reqwest 常驻），门余量 ~13MB。判定：骨架 `target/debug` 路径与 M0 release 锚点口径错位，与 `target/debug/concurrent` 路径错误同类——修正测量路径，六阈值原样保留。

若 controller 认为必须保留 debug 口径，等价替代是把阈值改为 M0 debug 锚点，但那才是改松门禁——未采用。
