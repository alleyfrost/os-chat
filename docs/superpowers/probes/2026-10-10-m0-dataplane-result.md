# M0 数据面探针结论

- 日期：2026-10-10（探针运行与汇总同日）
- 依赖：easytier git tag `v2.7.0`，cargo 实际解析 commit `8b7f1f0196edb5b580829ed5f135050fb5853478`（`probe/Cargo.lock:1132`）
- 机器环境：Apple Silicon（arm64），macOS 26.5.1（Build 25F80，即 Darwin 25.5.0，`sw_vers` 实测）；rustc：Task 1 预检确认 `1.95.0`（`docs/superpowers/plans/2026-10-10-m0-dataplane-probe.md:17`，满足上游 `rust-version = 1.95`），本任务汇总时 `rustc --version` 实测 `1.96.0 aarch64-apple-darwin`（期间工具链小版本升级，探针各任务运行记录未单独存 rustc 版本，不影响结论）；protoc `libprotoc 36.2`
- 证据文件缩写：`task-N-report.md` = `.superpowers/sdd/2026-10-10-m0-dataplane-probe/task-N-report.md`；`flaky` = `docs/superpowers/probes/m0-flaky.txt`；`2proc` = `docs/superpowers/probes/m0-two-process-result.txt`（两份原始抓取已与本结论一同入库，与运行期 `/tmp/m0-flaky.txt`、`/tmp/m0-two-process-result.txt` 逐字节一致，本文行号对两处均有效）；`target-check.md` = `probe/target-check.md`（已提交）

## 结果矩阵

| # | 检查项 | 结果 | 证据（关键日志行） |
|---|---|---|---|
| 1 | 进程内双实例 bind/connect 64MB 双向（顺序两向，各一条独立 stream） | **PASS**（免 TUN、非 root，两向 sha256 各自一致；LOOPBACK PASS 为硬校验，mismatch 即非零退出） | `A->B 64MB sha match: true` / `B->A ... true` / `LOOPBACK PASS`（task-2-report.md:16-19；评审修复后复跑 task-2-report.md:80-83）；端到端 3.0s（task-2-report.md:22） |
| 2 | 双进程 1GB sha 一致 + 吞吐 MB/s | **PASS / 184.5 MB/s**（dialer 侧；口径含建链等待，纯传输段为 task-3 报告估算 ≈280 MB/s，单样本） | 两端 `sha256=9cf787ae…da0c65` 相等、`SHA MATCH OK`、`TWO_PROCESS PASS`（2proc:5,30,51,54）；吞吐与口径（task-3-report.md:45-47）；RSS dialer 27 344 896 B / listener 26 312 704 B（2proc:52-53） |
| 3 | 流中途 SIGKILL 错误形态 | **记录原文**：write 当刻无错、流无声停住；kill 后 60.003s 才 `Error: broken pipe`（exit 1） | kill 11:15:28、dialer exit 11:16:28 status 1（flaky:13,16）；内部首条 ERROR `03:15:28.147845Z`（flaky:25）→ `Error: broken pipe`（flaky:27,40）；机制与 `peer_session.rs:15 SESSION_IDLE_TIMEOUT=60s` 吻合——单样本、一致性推断非证实（task-4-report.md:29） |
| 4 | 对端重启后重连 | **PASS**：首连 attempt 0–4 失败、attempt 5 成功（connected after 10.0099s）；reconnect attempt 0 `DeadlineExceeded`、attempt 1 成功 | flaky:51-56,58-59；重连后 4 字节 ping 的 sha `758d61f2…fe931` 与 `printf ping \| shasum -a 256` 独立比对相等（flaky:72,105） |
| 5 | android cargo check（default / 最小 feature） | **FAIL ×2**（exit=101），均止于 `ring v0.17.14` build.rs 找不到 `aarch64-linux-android-clang`——**工具链缺失，不是 API 不可移植证据** | `error: failed to run custom build command for ring v0.17.14`（m0-android-default.log:123、m0-android-nodefault.log:167；target-check.md:25-28）；最小 feature 下 tun 未进依赖图（target-check.md:59-60） |

> **口径收窄说明**：spec §8 第 1 条对 M0 的原案要求是"双向传 1GB"；M0 的实际满足方式为 **64MB 双向（进程内，矩阵行 1）+ 1GB 单向（双进程，矩阵行 2）**，1GB 量级的双向传输未实测。

## 判定

- [ ] 方案 A 成立：M1 按 spec 原案推进
- [x] **方案 A 有条件成立**（条件见下）
- [ ] 方案 A 不成立 → 降级 B：osnet 换 TUN 实现，spec §2-P2 生效

**判定理由（证据链，与 controller 预审意见一致，已独立复核）**：桌面/同机免 TUN 数据面路径的可行性由素材①②③构成充分证据——进程内双实例双向（顺序两向）64MB 一致（矩阵行 1）、双进程 1GB 端到端 sha 一致且有吞吐/RSS 基线（矩阵行 2）、断流/重连的错误形态全部实测并有原文（矩阵行 3、4），全程非 root、无 TUN。未闭环项不构成反证：矩阵行 5 的两个 FAIL 都停在 ring 的 build.rs 缺 NDK clang（target-check.md:64-65），`easytier-core` 本体在 android 未获 check 机会（target-check.md:67），API 层可移植性"待定"而非"被否"（target-check.md:70）。故不判 A 成立（移动端验证欠账未清），也不降级 B（无任何 A 路径失败的实测证据）。

**验证边界（遗留验证项）**：矩阵行 1 的"双向"是 A→B、B→A **顺序两向、各一条独立 stream**（`loopback.rs`），同时双向（真并发全双工）与 1GB 双向均未在本探针验证，列为 M1 遗留验证项。

**条件**：

- (a) **android/移动端 API 验证欠账必须在 M3 前补齐**：配好 NDK 环境后重跑两组 `cargo check`，直到 easytier-core/smoltcp API 面真正被 check 到（task-5-report.md:28-29；缺口定义见矩阵行 5）。在此条件兑现前，M1 不得删除方案 B 的回退预案。
- (b) **M1 的 osnet 必须内建写超时/应用层心跳**：实测数据面无内建快速断流检测——传输中途对端 SIGKILL 后写侧无声停住 ≈60.0s 才 broken pipe（flaky:25-27；task-4-report.md:47），断流的即时事实（`peer_manager: forward packet error … PeerNoConnectionError`）只存在于 easytier 内部 tracing、不进入 stream API 返回值（flaky:25；task-4-report.md:48）。不自建超时/心跳则调用方最长挂 1 分钟。
- (c) **EOF/分帧语义按 Task 2 发现设计**：`flush` 不产生 FIN，发送侧必须显式 `shutdown()` 接收端才能得到 EOF（read==0），否则按 EOF 收尾的接收方 0% CPU 死锁（task-2-report.md:33；影响 osnet/osshare 协议，task-2-report.md:59）。

## 给 M1 的输入

### 1. 错误 kind 清单 → osnet 三分类映射表

实测出现的上游错误形态共 3 类（全部为 v2.7.0 运行原文，task-4-report.md:44-50）：

| 上游实测形态（原文） | 触发条件 | osnet 分类映射 | 处理策略 |
|---|---|---|---|
| `DataPlaneError { kind: NoOverlayRoute, message: "destination has no EasyTier overlay route" }`（flaky:51-55） | 对端从未出现/无 overlay 路由；connect **即时失败** | **Unreachable** | 可重试；2s 重试节奏实测足够（flaky:46-47：11:17:36 起 listener、11:17:38 即连上，对端就绪后 ≈2s） |
| `DataPlaneError { kind: DeadlineExceeded, message: "data-plane deadline exceeded" }`（flaky:58） | 对端在路由表中但已死/退场中；connect **卡满传入 timeout** 才失败（探针用 5s） | **Timeout**（连接期） | 与 NoOverlayRoute 是**两种不同 kind，分类映射不能合并按"连不上"处理**（task-4-report.md:46）；路由表驻留阈值未测（task-4-report.md:63） |
| 写侧停滞后 io error：进程 `Error: broken pipe`，exit 1（flaky:27） | 传输中途对端 SIGKILL；**write 不立即报错**，流无声停住 ≈60.0s（单样本，与 `SESSION_IDLE_TIMEOUT=60s` 推断吻合）（task-4-report.md:29,47） | **Timeout**（传输期）——stream API 无法即时感知，只能由 osnet 写超时/心跳判 | osnet 必须自建写超时（建议 ≪60s）+ 应用层心跳；这是探针最有价值的负面结论（task-4-report.md:62） |

- **Handshake 类在 M0 未出现实测形态**（同机回环 peering 全程 tcp 直连，无凭证/时钟类握手失败）；M1 跨真实网络时需自行采集握手失败形态再补映射。
- 日志层注意：每进程退出期一行 `quinn::endpoint: I/O error: socket closed` 为无害拆除噪音，需在日志层过滤（flaky:26；task-4-report.md:49）。

### 2. TOML 配置要点（v2.7.0 实测缺口①的落地形式）

- `[flags] no_tun = true` **必需**（非 root macOS）：缺失时实例启动报 `instance failed to start: rust tun error Operation not permitted (os error 1)`（task-2-report.md:30-32）；easytier 官方测试同样显式置此 flag。
- 双实例同进程时 `instance_name` 必须唯一（`probe-a`/`probe-b`，node.rs:16,30），网络身份 `network_name`/`network_secret` 两实例一致（node.rs:24-25,38-39）。
- peer uri 形式：监听侧 `listeners = ["tcp://0.0.0.0:21001"]`（物理 peering 端口），拨号侧 `peer = [{ uri = "tcp://127.0.0.1:21001" }]`（node.rs:18,32）。
- **bind 端口语义 = 虚网 IPv4 上的端口**：`data_plane_tcp_bind(10022, …)` 绑定本实例虚网地址（如 `10.77.0.1:10022`），connect 目的 = 对端虚网 IPv4:port（node.rs:97,112）；与物理 listener 端口（21001）完全两回事。
- **bind 不等待 runtime ready**：`data_plane_tcp_bind` 首行 `acquire_data_plane_ref()?` 在实例尚未启动完成时报 `data-plane runtime is not running`；bind 前须轮询 `is_ready()`/`latest_error()`（task-2-report.md:33,58；node.rs:81-88 为轮询 `is_ready()` + 30s 超时硬失败实现）。

### 3. 吞吐基线与内存占用（同机 loopback tcp，单样本，未测方差）

- dialer **184.5 MB/s**（1024MB in 5.6s，**口径含建链等待，为下限值**）、listener 107.3 MB/s（9.5s）（2proc:5,30）——注意：listener 的 9.5s 计时自 bind/accept 前起算，**含 accept 等待**（脚本 `sleep 5` 后才起 dialer，dialer 又有 ≈2s 连接重试，2proc:4），故该值不是纯传输吞吐，M1 不得按传输带宽口径读取。
- 纯传输段估算 ≈**280 MB/s**——注意：这是 task-3 报告按连接耗时 2.0s 扣除后的推算，非直接实测（task-3-report.md:46-47）；引用时必须带此口径限定。
- RSS：dialer 27.3 MB / listener 26.3 MB（各含一个完整 easytier 实例，no_tun 模式）（2proc:52-53；task-3-report.md:48）→ 单实例数据面驻留 ≈27 MB 量级，是 os-chat 移动端的内存预算锚点。
- 进程启动（instance running）≈202 ms（2proc:27，仅此 listener 侧打印此行，dialer 无对应实测）；connect 在 peering 就绪后 ≈2s（2proc:4）。

### 4. EOF 定界对 osshare 分帧的含义

- 实测语义：`DataPlaneTcpStream` 上 `flush` 不发 FIN，**只有发送侧 `shutdown()` 才产生 EOF**（v2.7.0 `poll_shutdown` 直通 smoltcp 发 FIN）；接收侧以 read==0 结束（task-2-report.md:33）。
- 对 M1 的含义：osshare 传输单元二选一——(1) **一条 stream 传一个单元、尾部 shutdown 定界**（探针用法，天然适配"文件/消息整体"语义），或 (2) stream 内**长度前缀分帧**复用持久连接（shutdown 只作连接级关闭）。若混用，协议层必须显式区分 EOF-单元结束与 EOF-连接断开；该选择是 M1 协议设计的第一决策点（task-2-report.md:59）。
- 附带教训（compile 级探针小项，不影响 M1 设计）：sha2 `finalize()` 需 `.into()`；`tokio::io::split` 返回 `(ReadHalf, WriteHalf)`（task-2-report.md:28-29）。

### 5. M3 NDK 重跑清单（兑现判定条件 (a)）

1. 安装 Android NDK，设 `CC_aarch64_linux_android=<ndk>/toolchains/llvm/prebuilt/darwin-x86_64/bin/clang`（target-check.md:69）。
2. 重跑两组 `cargo check --target aarch64-linux-android --bin node`：①default features + smoltcp；②`default-features=false, features=["aes-gcm","logging","smoltcp"]`（target-check.md:12,38）。
3. 预期两组均推进到 `easytier-core` 的 check——M0 未获得的 API 层结论在此补齐；在此之前 easytier-core 本体在 android **未获 check**（task-5-report.md:22；task-6 判定条件 (a)）。
4. 已知约束：**ring 无法靠裁 features 绕开**——最小 feature 下唯一引入链为 `snow → easytier-core`（非 feature 门控，上游源码复核），NDK 是 android 构建硬前提（target-check.md:49-58）。
5. 无需验证项：`tun` 在最小配置下未进入依赖图，brief 担心的 tun-on-android 失败面不存在（target-check.md:59-60）。
6. M0 范围内 portal/打洞未测（探针为同机 tcp 直连），跨网/真机行为归 M1/M3，结论不外推（task-6 brief Self-Review；task-4-report.md:64）。
