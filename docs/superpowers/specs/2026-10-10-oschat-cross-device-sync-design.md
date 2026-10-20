# os-chat 跨设备分享 App — 设计文档

日期：2026-10-10
状态：已与用户逐段确认
上游参考源码：`~/projects/github/EasyTier`（浅克隆，用于查证）

## 1. 目标与非目标

**目标（一期）**

- 自己的多台终端组成一个「圈子」，像聊天软件一样把文本/文件发到指定设备或全部设备，每台设备有收件箱历史。
- 加入圈子全程零配置：用户只输入一个 6 位匹配码。
- 覆盖 macOS / Windows / Linux 桌面（菜单栏常驻）+ Android（系统分享面板接入）。
- 基于 EasyTier 核心组网，跟随上游更新。

**非目标（明确推迟）**

- iOS 一期不做。架构预留：网络核心独立成 `osnet` crate，接口与平台无关；二期经 `easytier-ios`/`easytier-ffi` 数据面露出接入（详见 §9 风险）。
- 邀请他人设备（per-device credential 签发/吊销）只预留接口，不实现。
- 服务器中转暂存（离线内容存 VPS 待拉取）不做；离线送达靠发送方排队重发。
- Windows WinRT 分享契约、Linux/KDE 分享菜单插件、shell 扩展不做，用「打开方式」+拖拽+URL scheme 兜底。
- 剪贴板同步、handoff 不做，仅作为协议 `ShareItem` 预留 kind。

## 2. 设计原则

- **P0 零配置**：用户全程只接触 6 位匹配码和设备显示名。portal 地址、network_name/secret、hostname、machine_id、端口、重试策略全部由 redeem 响应和内置默认值决定。不暴露配置文件；诊断信息只读展示在「开发者选项」。
- **P1 上游跟随**：EasyTier 以 Cargo **git 依赖**（锁 tag + `Cargo.lock` 固定）引入，不 fork、不 vendor 源码。全工程只有 `osnet` 触碰上游 API，升级破坏面隔离在这一层；例行「对上游最新 tag 编译 + 跑 M0 探针」作为升级检查。
- **P2 传输可替换**：`osnet` 对外接口定义为抽象的「连接/监听任意设备端口的流」。首选免 TUN 的用户态数据面（smoltcp），若探针不过，实现整体换为 TUN 虚拟网卡路线，上层协议与存储不变。
- **P3 内容不过服务器**：intro-svc 只在入网/名单阶段参与；分享内容走 P2P 虚网（打洞失败时流量经 portal 转发，内容由 easytier network secret 加密，intro-svc 无法解密）。
- **P4 失败诚实**：UI 状态只有三种收敛——`排队中`（自动重试）、`失败原因`（附重试）、`部分送达`（发全部逐设备显示）。不把 easytier 内部错误抛给用户。

## 3. 总体架构

```
┌─ 你的 VPS ──────────────────────────┐
│ portal（官方 easytier-web，自部署）   │ ← 组网入口/打洞协调 + 转发 fallback
│ intro-svc（新建，axum）              │ ← 匹配码签发/兑换、设备名单
└─────────────────────────────────────┘
                ▲ 仅入网/名单阶段
┌─ 每台设备（app 单进程）────────────────────────┐
│ UI（Tauri 2 + Vue3：桌面窗口/托盘 / Android）    │
│ osshare：收件箱(SQLite) + outbox 队列 + 自有帧协议  │
│           分享服务（bind 在 osnet 数据面 7443）      │
│ osnet：easytier-core 内嵌实例 +                  │
│        data_plane_tcp_connect/bind（无 TUN）      │
└────────────────────────────────────────────────┘
```

**仓库结构（单 Rust workspace + 前端）**

| 成员 | 形态 | 职责 |
|---|---|---|
| `osnet` | rlib | 网络适配层：core 实例生命周期、入网、`dial/listen/peer_status`。唯一依赖 easytier 上游 API 的 crate |
| `osshare-proto` | rlib | `ShareItem` 类型与线协议定义（serde，含版本协商头） |
| `osshare` | rlib | 应用层：分享 REST 服务与客户端、inbox/outbox 存储、重试调度 |
| `intro-svc` | 二进制 | VPS 介绍服务（HTTPS，小 API 面） |
| `app` | Tauri 2 | 桌面 + Android 壳：UI、托盘、系统分享集成（按平台条件编译） |

技术栈：Rust（tokio、axum、sqlx-sqlite、serde）+ Tauri 2 + Vue 3。参考实现：官方 `easytier-gui`（Tauri2+Vue3，已启 tray-icon/autostart/single-instance feature 组合）。

## 4. 组网与入网（osnet + intro-svc）

**匹配码生命周期**

1. 创建圈子：首台设备本地生成 `network_name = oschat-<uuid8>` 与 `network_secret`，向 intro-svc 注册，得到 6 位匹配码（一次性、默认 24h 过期、可刷新可撤销）。
2. 加入：其他设备输入匹配码 → `POST /redeem` 返回 `{network_name, secret, portal 地址, 分配 hostname}` → 本地生成持久化 `machine_id`（UUID）→ 启动内嵌 core 实例，connector 指向 portal → 打洞成功则 portal 仅剩协调心跳，失败则流量经 portal 转发。
3. 设备名单：每台设备入网时上报 `{hostname, 显示名, 平台, 加入时间}`；app 本地缓存，60s 轮询增量。虚网寻址用 magic-dns（hostname→虚 IP）。intro-svc 宕机不影响已缓存设备互传，只影响加新设备。
4. 移除设备：名单移除即失联（已入网虚网凭证一期不吊销，二期 credential 化）。

**osnet 对外接口（全部）**：`start(config)`、`stop`、`peer_status`、`dial(hostname, port) -> Stream`、`listen(port) -> Listener`。预留签名：`issue_credential/revoke`（一期 no-op）。

**安全**：匹配码走 HTTPS；secret 只出现在 redeem 响应体。6 位码 + 一次性 + 过期 + intro-svc 按 IP 限速防撞码。端到端依赖 easytier 自身加密（network secret 派生）；虚网内可选 TLS 一期不启用。

**上游 API 依据（本地源码查证）**：`CoreInstance::data_plane_tcp_connect/bind/udp_bind`（`easytier-core/src/instance/data_plane_extension.rs`）；dataplane 设计说明（`easytier-core/src/gateway/dataplane/mod.rs`）；NetworkConfig（`easytier-core/src/config/toml.rs`）；secure_mode 密钥对（同上）；credential 管理 RPC（`easytier-core/src/instance/management.rs`）；web_client token 拉配置（`easytier/src/web_client/mod.rs`）；FFI ABI（`easytier-contrib/easytier-ffi/DATA_PLANE_ABI.md`）。

## 5. 分享协议与存储（osshare）

**ShareItem 基类**（`#[serde(tag="kind")]` + untagged Known/Unknown 兜底，新 kind 即扩展口子）

- 一期：`Text { body }`、`File { name, size, sha256 }`（字节走 blob 通道；hash 用于校验与去重）。
- 预留：`Clipboard`、`Url`、`Handoff`。未知 kind：保留原始 payload 入收件箱并显示「请升级接收端」，不崩不丢。
- 公共字段：`id (uuidv7，幂等键)`、`from_hostname`、`created_at`；`expires_at` 一期不落（无过期语义需求）。

**线协议**（M2 修订，详见 `2026-10-10-m2-share-design.md` §0/§4）：
自有帧协议 over `osnet::dial/listen`，虚IP:7443 上 bind（控制面仍为 7442）。原设想 HTTP/1.1 + axum 因数据面
无 Drop-close、hyper 会过早释放流两半（A9 纪律无法证明）而弃用。

- 帧：`u32 长度前缀 + 1 字节 tag（0x0B JSON / 0x0D BIN）+ payload`，chunk ≤64KiB。
- `Hello` → `ShareMeta{id, item, total_size, sha256}` → `BIN*` → `End` → 收端回 `Ack{ok, already_had, error?}`。
- 幂等靠 `id`，重复上传返回 `already_had=true` 不重复入库；送达确认 = 收到 `Ack.ok`。
- 断点续传：`ResumeFor{id}` → `Resume{offset}`，发送端 seek 后续写；全量 sha256 失配则删 tmp 整传。
- 存活/版本协商在 `Hello.proto` 上完成（一期 `proto=1`），不匹配回 `Ack{error: proto-mismatch}`。

**存储（每设备一个 SQLite + blobs 目录）**

- `inbox(id, kind, from, meta_json, blob_path, received_at, read)`；UI 按 `from` 聚合为设备会话。
- `outbox(id, target_hostname, kind, meta_json, blob_path, state{queued|sending|delivered}, attempts, next_retry_at)`；「发给全部」展开为 per-device 行独立重试。
- 重试：指数退避 30s→10min 封顶；对端可达（dial 成功）立即冲刷队列。
- 落盘：先写 `tmp/`，hash 校验通过 rename 进 `blobs/`；未完成 tmp 超 7 天清理。「另存到系统位置」：Android 走 MediaStore/Downloads，桌面走系统保存面板。
- 收到 item → 系统通知（tauri notification / Android 通知渠道），点开直达对应条目。

## 6. 各端形态与系统集成

- **桌面**：托盘常驻（tray + autostart + single-instance）。点图标开主窗：圈子页 / 发送框 / 收件箱。关窗=隐藏。托盘右键快捷项：「发送剪贴板文本→某设备」。
- **macOS 分享接入**：系统「服务/分享」菜单（文本+文件，Info.plist NSServices + 约百行 Swift shim 处理服务回调）+ `oschat://` URL scheme + Finder 打开方式。
- **Android**：intent-filter 接 `text/plain`、`image/*`、`*/*`，进来弹「发到哪台设备」选择器。常驻靠**前台服务**（dataSync 类型）；被系统强杀后靠 outbox 排队语义兜底。不挂 VpnService（免 TUN 路线的收益）。
- **Windows/Linux**：打开方式→os-chat、拖拽入窗、`oschat://`；不做分享契约/shell 扩展。
- 所有分享入口（系统面板/托盘/主窗）汇到同一个 osshare 客户端 API。

## 7. 错误处理

- `osnet` 把底层错误统一映射为 `Unreachable / Handshake / Timeout` 三类，上层只见这三类。
- 匹配码错误区分「不存在」与「已过期/已使用」；不锁定，服务端限速。
- portal 不可达：已组网设备靠缓存 peer 表继续直连；新入网失败显示「协调服务器不可达」。
- 大文件断流：`Range` 游标续传；孤儿 tmp 7 天清理。
- 幂等靠 uuidv7 不靠时钟；`expires_at` 以服务端时间判定。
- SQLite 启动失败：重命名旧库→重建空库，blobs 保留，app 必须能起来。

## 8. 测试策略

分工：实现方负责单元/集成测试与探针脚本、build；真机实测与 dev 服务启停归用户。

1. **M0 数据面探针（spike，最先）**：两桌面进程内嵌 core，验证 `data_plane_tcp_bind/listen + connect` 双向传 1GB、断线重连、Android 目标交叉编译通过。结论决定 A/B 路线（不过则切 TUN 实现，其余设计不动）。
2. 单元测试：ShareItem 序列化兼容（未知 kind）、outbox 状态机、幂等去重、匹配码签发/兑换/过期。
3. 集成测试：CI 内三进程组网（portal 用本地实例），跨版本协议协商。
4. 手工矩阵：macOS 托盘/服务分享、Android 分享面板/前台服务被杀后补发、拔网线与睡眠唤醒恢复。

## 9. 风险与对策

| 风险 | 对策 |
|---|---|
| 数据面 API 新、可能有坑 | M0 探针前置；osnet 隔离墙使 A→B 降级只换一层 |
| Android 无 VpnService 时后台被杀 | 前台服务 + 发送方排队重发语义；UI 如实显示在线状态 |
| iOS 二期：`easytier-ios` 未露出 dataplane（Cargo `default-features=false` 仅启 `c-abi`，见 `easytier-contrib/easytier-ios/Cargo.toml`） | 缺口是绑定层非架构层；届时开 `ffi-dataplane` feature 或走 `attach_tun_fd` + NEPacketTunnelProvider 双路线评估 |
| EasyTier LGPL v3：Rust 静态链入的再分发义务 | 一期个人自用无分发问题；若日后上架，桌面用动态库形式、移动端按 LGPL 提供可重链接材料 |
| 上游破坏性更新 | P1 原则：git 依赖锁 tag，`osnet` 单点承接，例行升级探针（**已落地 2026-10-20**：漂移门 `crates/osnet/tests/dep_pin.rs` 随 `cargo test --workspace` 跑；例行工具 `scripts/m1/upgrade_easytier.sh`；六处钉版 surface 与量到的 cargo 行为见 `docs/superpowers/m1-deploy-vps.md` §8） |

## 10. 里程碑

- **M0 探针**：§8.1，产出「A 可行 / 降级 B」结论。
- **M1 入网闭环**：intro-svc + osnet + 两台桌面设备匹配码入网、互 ping、名单可见。
- **M2 分享闭环**：osshare 全链路（文本+文件+收件箱+outbox 重试），主窗 UI 可用。
- **M3 平台集成**：Android 分享面板 + 前台服务；macOS 服务菜单 + 托盘完善；Windows/Linux 兜底入口。
- **M4 打磨发布**：错误态 UI、通知、自启、VPS 部署脚本（portal+intro-svc 容器化）、升级例行。
  - 五格现状（2026-10-20 盘点）：错误态 UI ✅（M4k/M4b）、通知 ✅（M4g-T3 + M4h 深链）、自启 ✅（M4g-T4 + M4r 搬到未入网也可达）、升级例行 ✅（§9 那行，M4s）、VPS 部署脚本 ✅ **但形态与括号里的「容器化」不同**——实交付是 `scripts/m1/deploy_vps.sh` + systemd 单元（oschat-hub / oschat-intro），hub 用官方 release 二进制，无容器层。功能等价（守护 + 开机自启 + journald 收日志）且该形态已过 `m1-deploy-vps.md` §6 次验收，不为这一括号重构活部署；分歧记录在 `docs/superpowers/m1-deploy-vps.md` §8 末段。

每个里程碑独立 spec→plan→实施循环由 M0 之后决定；M1–M4 共用本文档。
