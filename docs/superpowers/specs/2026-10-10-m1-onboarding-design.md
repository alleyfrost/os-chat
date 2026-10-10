# M1 入网闭环（Onboarding）设计

日期：2026-10-10
状态：已实施（本地主验收 2026-10-10 全绿，见 `plans/m1-integration-log.md`；VPS 次验收待用户执行，部署与次验收清单见 `../m1-deploy-vps.md`）
父文档：`2026-10-10-oschat-cross-device-sync-design.md`（master spec，§10 里程碑 M1）
关键输入：`docs/superpowers/probes/2026-10-10-m0-dataplane-result.md`（M0 结论三条件与映射表）

## 0. 一句话目标

首台设备创建圈子拿到 6 位匹配码，第二台设备输入匹配码入网，两台设备互 ping、在名单里互相可见（含 app 层在线状态）；用户全程只接触匹配码和设备显示名。

## 1. 决策记录

| # | 决策 | 内容 | 依据 |
|---|---|---|---|
| D1 | 交付形态 | CLI 闭环（`osctl`），Tauri UI 归 M2 | 用户确认；UI 不阻塞网络层返工 |
| D2 | 验收环境 | 本地四进程集成为主验收；VPS 双真机为次验收 | 用户确认；跨网 Handshake 形态须在 M1 采集 |
| D3 | TLS | 复用 VPS 现有 AcePanel nginx 反代 `oschat.alleyfrost.cn`（证书已备），intro-svc 绑 127.0.0.1；hub 走裸 tcp 11010 不经反代（内容已由 network secret 加密） | 实测 VPS 配置 `/opt/ace/sites/oschat_alleyfrost_cn/config/nginx.conf` 含 `site/*.conf` 自定义 include |
| D4 | 连接模型 | 方案 1 双通道：持久控制流（长度前缀帧）+ 一次性数据流（EOF 定界）；M1 只落地控制通道，数据流规则为 M2 预留 | 用户选定；M0 条件 (c) |
| D5 | 寻址 | hostname→虚IP 由 intro-svc 确定性分配（每圈子 `10.77.0.2..254/24`），roster 为解析权威 | 偏离 master §4 的 magic-dns，理由见 §9 |
| D6 | hub 形态 | 公网 bootstrap 节点 = 上游 `easytier-core` 二进制纯监听实例，不跑 easytier-web 控制台 | 上游 v2.7.0 `peer_conn.rs:700-770` 认证分类支持无盘身份服务多网络；M1 预检实测兜底，见 §9 R2 |

## 2. 范围

**做**：osnet / osshare-proto / intro-svc / osctl 四个 workspace 成员；创建与加入圈子全流程；设备名单同步；控制流 ping/心跳/在线状态；错误三分类映射；本地集成测试与 VPS 部署流程文档化。

**不做**：Tauri UI、文件分享与 inbox/outbox（M2）；Android（M3）；容器化部署脚本与 easytier-web 控制台（M4）；per-device credential 签发吊销（接口 no-op）；匹配码邀请他人设备。

## 3. 组件与依赖

```
Cargo workspace（仓库根）
├─ crates/osnet/          # 唯一依赖 easytier 上游 API
├─ crates/osshare-proto/  # 纯 serde + 帧编解码，零上游知识
├─ crates/intro-svc/      # axum + sqlx(SQLite)，独立二进制
├─ crates/osctl/          # clap CLI，组装三者（M2 Tauri 后端的同层替身）
└─ probe/                 # M0 throwaway，原样保留
```

- `easytier = { git, tag = "v2.7.0", features = ["smoltcp"] }` 只出现在 `osnet/Cargo.toml`（P1 升级隔离墙）。
- 依赖方向：`osctl → {osnet, osshare-proto, intro-svc 仅经 HTTP}`；`osnet → osshare-proto`（心跳帧编解码需要）；proto 不反向依赖任何东西。
- `osnet::Stream` 是自有 newtype（`AsyncRead + AsyncWrite`），不 re-export `DataPlaneTcpStream` 类型。

## 4. osnet 设计

### 4.1 生命周期（探针已验证路径的固化）

启动序列照抄 `probe/src/bin/node.rs:69-91` 实测形态：

1. `native_cli_instance_manager().run_network_instance(TomlConfigLoader::new_from_str(toml), ConfigFileControl::new(None, Default::default()))`
2. TOML 必含 `[flags] no_tun = true`（M0 实测：非 root macOS 缺失即启动失败）；`instance_name` = hostname（同机多实例唯一）。
3. bind 前轮询 `is_ready()`/`latest_error()`，30s 未就绪硬失败（node.rs:81-88 形态）。
4. 停机：`stop` 逆序关停 supervisor → 实例；quinn `socket closed` 退出噪音在日志层过滤（M0 §1 注意项）。

### 4.2 对外接口

```rust
osnet::Osnet::start(OsnetConfig) -> Result<Arc<Osnet>, OsnetError>
// OsnetConfig { network_name, network_secret, hostname, virtual_ipv4,
//               bootstrap_peers: Vec<String>, device_token, intro_url }
osnet::start() 之后自动：listen 控制端口 7442 + 对 roster 每个 peer 维持控制连接

osnet::stop()
osnet::dial_virtual(ipv4, port) -> Result<Stream, OsnetError>   // M2 数据流用，M1 即有
osnet::listen_virtual(port) -> Result<Listener, OsnetError>     // 虚IP上的监听
osnet::resolve(hostname) -> Option<Ipv4Addr>                    // roster→虚IP（D5）
osnet::peers() -> Vec<PeerState>  // { hostname, display_name, app_online, rtt_ms, last_error }
osnet::peer_events() -> broadcast Receiver<PeerEvent>           // 上线/离线/RTT 变化
```

### 4.3 错误映射（M0 输入表落地）

`OsnetError { Unreachable | Timeout | Handshake | Config }`，构造点映射：

| 上游形态（v2.7.0 实测） | OsnetError | osnet 行为 |
|---|---|---|
| `DataPlaneError NoOverlayRoute`（即时失败） | Unreachable | 重连退避；roster 里保留但标离线 |
| `DataPlaneError DeadlineExceeded`（卡满 timeout） | Timeout(连接期) | dial 超时固定 5s；不与 Unreachable 合并（M0 明令） |
| 传输期停滞（60s 黑洞一族） | Timeout(传输期) | 由心跳/写超时先于黑洞触发（§4.4） |
| 握手失败 | Handshake | M1 期无实测样本，VPS 次验收采集回填（§8.3） |
| 启动失败/配置坏（含 `latest_error`） | Config | start 返回即失败，带原文 |

### 4.4 心跳与超时（M0 条件 (b) 的答卷）

控制流 supervisor task（每 peer 一条持久出向连接）：

- 帧写超时 **2s**；心跳 **5s** 一跳（Ping{seq,ts}），连丢 **3** 次（15s）判 app 离线并拆连接 → 远低于 60s 黑洞，满足验收 §2-2。
- 重连退避 1/2/4/8/16s 封顶 30s，±30% jitter；peering 就绪后首连 ≈2s 实测节奏（M0 表）足够。
- pinger 约定：每对设备中 hostname 字典序小的一方发 Ping/Pong 计时，另一方只回 Pong——双向都 dial（overlay 内对称可达），但 RTT 只有一个权威来源，避免双心跳。
- 连接活性判定：本端任一方向（出向流或入向流）心跳在窗口内即 `app_online=true`。
- 预算：心跳带宽 <100 B/s/对；supervisor 内存开销 O(peers)。

### 4.5 资源与性能预算

- 单实例 RSS ≤ 40MB（M0 基线 27.3/26.3MB）；集成测试断言之。
- 实例启动 ≈202ms（单样本基线，不设门禁）；首连（peering 就绪后）≈2s 内。

## 5. intro-svc 设计

axum 0.8 + sqlx/SQLite，单二进制；VPS 上绑 `127.0.0.1:7540`，经 AcePanel 反代暴露为 `https://oschat.alleyfrost.cn/intro/`（新增 `site/*.conf` location，代理段文档化、由 M1 部署清单给出）。

### 5.1 数据模型

```sql
circles( network_name PK, secret, code TEXT UNIQUE NULL, code_expires_at, 
         created_at, owner_hostname )
devices( network_name, hostname, display_name, platform, virtual_ipv4, 
         device_token, joined_at, last_seen_at, PRIMARY KEY(network_name, hostname) )
counters( network_name, next_ordinal )   -- hostname = "dev-<n>"
```

- 匹配码：6 位数字，一次性，默认 24h；`refresh` 重签发、`revoke` 置 NULL。
- 虚IP分配：每圈子 `10.77.0.2..254`（圈子间网络隔离，跨圈重码无害）；耗尽返回 Config 类错误「圈子已满」。
- hostname：服务端按序分配 `dev-1..`（用户不接触）；display_name 自由文本，存储前做长度/控制字符清洗。
- `device_token`：redeem 时签发 32-hex，名单读写与未来移除操作都要它——per-device credential 的轻量前奏，一期接口预留 `issue_credential/revoke` no-op。

### 5.2 API（全部挂在 /intro/v1 下）

| 方法 路径 | 说明 |
|---|---|
| `POST /circles` | 创建圈子：body `{network_name, secret, display_name, platform}`（首台设备本地生成凭证后注册）→ `{code, expires_at, device:{hostname, virtual_ipv4, device_token}}`——owner 即 dev-1，也要拿到设备分配 |
| `POST /circles/{code}/redeem` | body `{display_name, platform}` → `{network_name, secret, hostname, virtual_ipv4, device_token, bootstrap_peers:[tcp://…:11010], intro_url, ctrl_port:7442}`；一次性消费 |
| `POST /circles/{code}/refresh` `DELETE /circles/{code}` | 需 owner device_token；重签发/吊销 |
| `GET /circles/{id}/roster?since=<version>` | 增量：`{version, devices:[{hostname, display_name, platform, virtual_ipv4, joined_at}]}`；无变化 304 语义；设备侧 60s 轮询（沿用 master §4.3） |
| `POST /devices/me/seen` | Bearer device_token 刷新 last_seen_at；顺带返回当前 roster version |

- 错误区分「码不存在」(404 `code_not_found`) 与「已过期/已使用」(410 `code_spent`)——P4 失败诚实。
- 限速：redeem 按 IP token bucket 3/min + 10/h（P0 零配置下不锁用户，只抬撞库成本）；创建圈子 5/h/IP。
- 时钟：过期判定用服务端时间（master §7）。

## 6. 控制协议（osshare-proto M1 子集）

- 帧：`u32 big-endian 长度（≤64KiB）+ UTF-8 JSON`；编解码器含截断/超限负例测试。
- 消息：`Hello{proto:1, hostname, display_name}`（连接建立后首帧，版本协商即 `X-Osch-Proto` 的帧内等价物）、`Ping{seq, ts_millis}`、`Pong{seq}`、`RosterHint{}`（roster 有新 version，对端应轮询）、`Bye{reason}`。
- 未知 `type` 忽略不崩（为 ShareItem kind 扩展口子立同款规矩）。
- 控制监听端口 = 虚IP 上 7442（与物理 peering 端口两回事，M0 语义点固化进文档）。

## 7. 端到端流程

**创建（设备 A）**：`osctl create --name "MacBook"` → 本地生成 `network_name=oschat-<uuid8>`+secret → 存 `oschat.toml`（数据目录，0600）→ `POST /circles` → 打印 6 位码与有效期。

**加入（设备 B）**：`osctl join 482913 --name "Studio"` → redeem → 落盘（凭证+device_token+虚IP）→ `osnet::start` → peering 至 bootstrap hub（`peer=[{uri=tcp://…:11010}]`，A 已在网上）→ 路由收敛 → 互建控制流 → `osctl peers` 显示 dev-1/dev-2，app_online=true。

**互 ping**：`osctl ping dev-1` → 走活控制流 Ping/Pong 打 RTT；控制流不通时报 OsnetError 映射类别而非上游原文（P4）。

**断流表现**：kill B → A 心跳 15s 窗口内 `app_online=false`；B 重启 → 退避重连 2s 节奏回线，roster 刷新。

## 8. 测试策略（分工沿用 master §8：实现方跑集成，用户做真机实测）

### 8.1 单元
帧编解码（roundtrip/截断/64KiB 超限/未知 type 忽略）；匹配码状态机（有效/过期/已用/不存在）；虚IP 分配器（耗尽/并发）；错误映射纯函数（三形态→三类）；display_name 清洗。

### 8.2 本地集成（主验收，CI 可离线重复）
`scripts/m1/integration_local.sh`：hub（上游二进制或测试辅助实例）+ intro-svc（临时端口+临时 SQLite）+ 两个 osctl 进程，断言链：create→redeem→peers 互见→ping RTT<2s→kill B→A 15s 内标离线→重启 B→回线。RSS 断言 ≤40MB/实例。

### 8.3 VPS 次验收清单（用户执行）
部署 hub+intro-svc（按文档，反代 location 加一条）→ 两台真实 macOS 设备 `create/join` 全流程 → 同 8.2 断言链在跨网 NAT 下重跑 → **Handshake 采集**：错误 secret、过期码、hub 不可达三种注入的原始报错回填映射表。

### 8.4 M0 遗留验证项闭环
真并发全双工：探针级一次性测试——两条 stream 同时 A→B、B→A 各 256MB，sha 各自一致（M0 只测了顺序两向）。放 `probe/` 或 osnet 测试，一次性。

## 9. 风险与偏离登记

| # | 项 | 处理 |
|---|---|---|
| R1 | **偏离 master §4：magic-dns → intro-svc 分配虚IP** | 理由：M0 未验证上游 magic-dns 面，确定性分配零上游风险且 roster 本就是权威名单；M4 可复评切回。本设计文档记录在案即视为对 master 的修订 |
| R2 | **hub 多网络共享行为未实测**（认证分类表暗示可行，转发隔离未验证） | M1 计划预检任务：本地三进程验 hub 混网络隔离；若上游要求 hub 绑定网络，回退为「intro-svc 动态下发 bootstrap peer 列表 + 同机直连」，跨网 NAT 场景推 M4（影响次验收不影响主验收） |
| R3 | Handshake 错误形态 M1 前未知 | 映射表预留 Handshake 分支 + §8.3 采集任务；不猜实现 |
| R4 | 6 位数字码空间 10^6 撞库 | redeem 限速 + 一次性 + 24h 过期；owner 可刷新。可接受（自用圈子） |
| R5 | device_token 明文落盘 | 0600 + 数据目录，自用威胁模型够用；系统 keychain 归 M4 复评 |
| R6 | Android（M3）依赖 M1 接口无平台假设 | osnet 接口不出现桌面专属 API（除 TUN 无关）；NDK 重跑条件 (a) 不因 M1 变化 |

## 10. 性能与资源约束（用户三条硬指标在本里程碑的投影）

- 性能：ping RTT（心跳通道）毫秒级；入网全流程（redeem→互见）目标 <30s 含 peering。
- 低占用：单实例 RSS ≤40MB；心跳带宽 <100 B/s/对；intro-svc 单机 SQLite，无守护队列。
- 功能完善（M1 范围内）：错误文案三态区分、离线/回线自愈、断言链全覆盖 §8.2，不留 TODO 型空壳。
