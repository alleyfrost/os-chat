# 设备唯一码（deviceUid）贯穿两平面 —— 设计

日期：2026-11-28
状态：已实施（2026-11-28；T1–T8 完成，T9 的离线门、VPS 部署与三载体重编完成；真机三格只证「同机必并」，另两格待复验——见 `../plans/2026-11-28-device-uid.md` 顶部执行状态与 `../../DEVELOPMENT.md` §14）

## 1. 背景与实测证据

同一台 Mac 在手机上显示成两具节点（圈子面一具、局域网面一具，显示名都叫「Mac」）。

实测（读两台真实配置）：

- Mac：圈子名 `dev-1`，局域网身份 `lan-00ad141149183800`，`oschat.toml` joined、`lan.json` disp=Mac
- 手机：圈子名 `dev-2`，局域网身份 `lan-007810213781cc00`，同一圈子 `oschat-758dccd7`
- 手机 roster 里确有 `dev-1`，合并只差「Mac 上报的跨平面键 `chost`」

根因两条叠加：

1. **不是身份不唯一**：`lan-<hex>` 是每安装生成、持久化的唯一码（`friends.rs::identity`），两台确实不同。
2. **两个平面各用各的名字**：圈子面是服务端序号 `dev-N`，局域网面是 `lan-<hex>`；当前唯一桥梁是「对端自愿在 ping/pong 里报 `chost=dev-N`」。而这台在跑的 Mac 是 10 月 20 日的旧包，二进制里没有 `chost` 字段（`strings` 命中 0），手机收不到键 → 不并。

「靠对端配合报圈子名」既脆（换旧包就失效）又需要两个名字体系。用户要求：**用每设备的唯一码根治，且不同设备绝不能被并成一具。**

## 2. 目标与不变量

- **I1**：同一台物理机，无论显示名、圈子名、局域网名怎么变，两个平面最终并成一具。
- **I2**：两台不同物理机，即使显示名相同，也**绝不**被并成一具。
- **I3**：版本偏差（一侧无 uid）时退回现有行为（不并），绝不因缺字段而断链或误并。
- **非目标**：不改「发送走圈子面」的既有裁决；不改自影判据（按 `host`）；不引入新服务。

## 3. deviceUid 的定义

`deviceUid` = 平台稳定设备码，**SHA-256 后取前 32 hex**，加前缀 `uid-`（不广播原始硬件号）。

| 平台 | 采集来源 |
|---|---|
| macOS | `ioreg -rd1 -c IOPlatformExpertDevice` 的 `IOPlatformUUID` |
| Linux | `/etc/machine-id`，退回 `/var/lib/dbus/machine-id` |
| Windows | 注册表 `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid` |
| Android | `Settings.Secure.ANDROID_ID`（Kotlin 侧读，经插件命令回 Rust） |
| 其余/读取失败 | 首次生成随机 UUID 并持久化 |

**持久化**：数据目录新文件 `device_uid`（内容即最终 `uid-…` 字符串）。
- 启动时先读文件，存在即用（保证 API 变化也不漂移）。
- 不存在才按平台采集 + 哈希后写入。
- 回退链：文件 → 平台采集 → 随机。三条都只在首次写一次。

实现落点（**异步、一次性、缓存**，不能是随手 `device::uid(dir)` 同步函数）：

- `device` 模块提供 `pub async fn resolve_uid(handle: &AppHandle, dir: &Path) -> String`：
  1. 文件 `device_uid` 存在 → 直接用；
  2. 否 → 平台采集（Android 走 `platform::device_uid(handle).await`；桌面同步读）→ SHA-256 截断 → 写文件；
  3. 平台也拿不到 → 随机 UUID 兜底 → 写文件。
- Android 采集走 `PlatformPlugin` 的 `@Command deviceUid()`（Kotlin `Settings.Secure.ANDROID_ID`），Rust 侧 `run_mobile_plugin_async`——**完全复用 `platform::stage_for_send` 的范式**（cfg android 实现 + 桌面 stub 返回 None）。
- **生命周期**：在 `supervisor::launch` **最顶部** `let uid = device::resolve_uid(&handle, &dir).await;` 一次解析，缓存进 `AppState` 新槽（`uid()` getter），此后 LAN 启动、osnet 装配、命令侧注册都读缓存值——任何深模块（osnet）都不碰 Android 插件。

> 为什么必须是异步且集中：`ANDROID_ID` 只有插件能读，插件要 Activity/上下文；散落在 osnet/书上不可行。desktop 上这步近似零成本。

## 4. 圈子面改造（让 roster 带上 uid）

### 4.1 intro-svc（服务端，本仓）

- `schema.sql`：`devices` 表加列 `device_uid TEXT NOT NULL DEFAULT ''`。
  - 既库迁移：`Db::connect` 在 `raw_sql(schema)` 后，先 `PRAGMA table_info(devices)` 查列；无 `device_uid` 才执行一次 `ALTER TABLE devices ADD COLUMN device_uid TEXT NOT NULL DEFAULT ''`。幂等、不吞错。
- `CreateReq` / `RedeemReq` 加 `#[serde(default)] device_uid: String`；清洗（trim、限长 64、允许空）。
- 两处 `INSERT INTO devices …` 写入 `device_uid`。
- `RosterDevice` 加 `device_uid`；`devices()` 的 `SELECT` 带上该列（JSON 键即 `device_uid`，与 osnet `DeviceRow` 对齐）。
- **回填**：`POST /devices/me/seen` 的请求体加可选 `device_uid`；若本机行当前为空且上报非空 → 更新并 `bump roster_version`（否则已入网的老设备永远空 uid）。`seen` 已有鉴权，改动最小。

### 4.2 osshare::onboard（客户端注册）

- `create(&dir, display_name, device_uid)` / `join(&dir, code, display_name, device_uid)` 增参；请求体带上。
  【实现落法（2026-11-28 更正）：实际采用**增量 API**——新增 `create_uid` / `create_at_uid` / `join_uid` / `join_at_uid`，
  旧名（`create` / `join` / `create_at` / `join_at`）委托空串 uid；`osctl` 与既有测试因此零改动。】
- `commands.rs` 的 `create_circle` / `join_circle` 传 `state.uid()`（缓存值，不再现场解析）。
- `osctl` 的 create/join 调用点同步改签名、传空串（旧行为：不并即可；osctl 非界面载体）。
- `supervisor` / 其它 `onboard::create|join` 调用点一并核对签名。

### 4.3 osnet（roster 透传到 PeerState）

- `roster::DeviceRow` 加 `#[serde(default)] device_uid: String`。
- `PeerSource` trait 加 `fn device_uid(&self, hostname: &str) -> Option<String>`（默认 `None`）；`OverlayPeerSource` 从 roster 行取值；内存测试源按需实现。
- `PeerState` 加 `pub device_uid: Option<String>`；`ControlEngine::peers()` 从 `source.device_uid(h)` 填。
- `RosterConfig` 加 `device_uid: String`；`report_seen()` 的请求体带上它（供服务端回填）。

### 4.4 app DTO

- `PeerDto` 加 `pub device_uid: Option<String>`（camelCase → `deviceUid`）；`peers_dto` 映射。

## 5. 局域网面改造

- `lan/proto.rs`：`Ping` / `Pong` 末尾加 `#[serde(default, skip_serializing_if = "Option::is_none")] uid: Option<String>`（与 `chost` 同一兼容口径：旧对端解成 `None`）。
- `lan/discovery.rs`：
  - `Device` 加 `device_uid: Option<String>`。
  - `Discovery::start_for(...)` 增参 `uid: String`（launch 从 `AppState.uid()` 传入）；`ping_frame` / `pong` 填 `uid = Some(self.uid)`。
  - `upsert` 增 uid 参；「变化即上报」的多余条件从 `chost` 扩为 `chost || uid`（前端要拿到 uid 才能并）。
  - 监听臂解析 `uid` 落表。
- `dto::LanPeerDto` 加 `pub device_uid: Option<String>`（→ `deviceUid`）；`lan_peer_dto` 映射。

## 6. 前端合并（按 uid，chost 回退）

`state.js::lanToCircle` 改判据：

```
for d in lan.devices:
  if d.deviceUid != null:
      hit = peers.find(p => p.deviceUid === d.deviceUid)   // 主键：唯一码相等
  else:
      hit = peers.find(p => p.hostname === d.circleHost)    // 回退：旧对端报圈子名
  if hit: map.set(d.hostname, hit.hostname)
```

- **I2 保证**：主键是 `deviceUid` 相等；不同设备 uid 天生不同 → 不会并（即便同名）。
- **I3 保证**：任一侧无 uid 时退回现有 `chost` 逻辑，行为与今天一致。
- `peers` 的 `deviceUid` 来自 §4.4；`lan.devices` 的 `deviceUid` 来自 §5。
- `peerGroup` / `mergedUnread` / `nodeKey` / `displayOf` / `retargetActive` 的其余逻辑不变（它们只消费 `lanToCircle`）。

## 7. 版本偏差矩阵

| 服务端 | 客户端 | 结果 |
|---|---|---|
| 旧（无列） | 新 | 注册 `device_uid` 被忽略（serde 容忍未知字段），roster 无 uid → 回退 chost |
| 新 | 旧 | roster 该设备 uid 为空 → 新客户端回退 chost；旧客户端不认 uid 字段（未读） |
| 新 | 新 | 按 uid 并；`seen` 回填让老圈子成员在 60s 内补齐 |

> 需要 **intro-svc 重新部署**（VPS）才能让 roster 真正下发 uid；部署时机另行与用户确认。

## 8. 隐私

- 线上只传 `uid-<hash32>`，不传原始 `IOPlatformUUID` / `ANDROID_ID`。哈希不可逆；同设备稳定、跨设备无关。

## 9. 验收

单元/离线门：

- `device::uid`：读文件稳定；无文件时按平台/随机生成并落盘；两次调用一致。
- intro-svc：注册写入 uid、roster 返回 uid、`seen` 回填空 uid 且 bump 版本、旧库迁移加列不丢数据。
- osnet：`DeviceRow` 解出 device_uid；`peers()` 把 uid 带进 PeerState。
- app dto：`peers_dto` / `lan_peer_dto` 透出 `deviceUid`。
- lan codec：Ping/Pong 带 uid 往返；uid=None 时不上线、旧帧可解。
- discovery：uid 变化触发一次 Device 事件。
- **前端关键判据（TDD 红→绿）**：
  - ① 两台「显示名相同、uid 不同」→ **不并**（I2）
  - ② 一具圈子 + 一具局域网且 uid 相同 → 并成一具（I1）
  - ③ 局域网侧无 uid、但 chost 命中 → 回退并（I3）
  - ④ 局域网侧 uid 与任何 peer 都不同 → 不并

真机（换新载体验收）：

- 手机 + Mac 同圈、同局域网 → 环上**只一具** Mac。
- 把 Mac 显示名改成别的 → 仍一具（uid 稳定、名字变了不影响）。
- 再加入第三台设备 → 仍是各自独立（uid 不同不并）。

## 10. 实施切片（供后续 writing-plans 分解）

1. `device::uid` + Android/Kotlin 采集（TDD）。
2. intro-svc：schema 迁移 + 注册/roster + seen 回填（TDD）。
3. osshare::onboard 增参 + commands 接线。
4. osnet：DeviceRow / PeerSource / PeerState 透传（TDD）。
5. app dto：两处 DTO 透出。
6. lan proto + discovery + dto（TDD）。
7. 前端 `lanToCircle` 按 uid + 四条判据（TDD）。
8. 门全量复量 + intro-svc 部署 + 三载体重编 + 真机三格。

## 11. 自审发现（已知边界与风险）

- **B1 seen 回填只做空→非空**：设备原本 uid 为空才补；已非空不覆盖。正常重装会重算出**同一硬件值**（文件只是缓存），不漂；把同一 data 目录整体拷到另一台机器会沿用旧 uid（身份跟随数据而非硬件）——接受，属罕见误用。
- **B2 LAN 的 uid 是自报、可伪造**：信任级别等同今天的 `chost`。伪造只影响**显示合并**（把某节点并到别处/隐藏），**不影响发送路由**（发送仍按 hostname 解析）。LAN 威胁模型本就信任对端自报显示名，接受。
- **B3 脏数据**：服务端若两条 peer 撞同一 uid（不应发生），前端取第一个；因不同设备 uid 天生不同，不影响 I2。
- **B4 校验**：uid 入服务端前做 trim + 限长 64 + 只允许 `[A-Za-z0-9_-]`；非法视为空（不并，而非拒绝入圈）。

## 12. 成本/收益与决策点（自审结论）

必须诚实说明：**「两个 mac」的即时成因是旧载体不带 `chost`，换新桌面 `.app` 今天就一具**，与本次改造无关。本次改造的增量价值与成本：

- 增量价值：合并键从「对面自报圈子名」升级为「设备唯一码」——(a) 不再依赖对面与本机同圈且同版本报键；(b) 设备退圈重入（`dev-N` 会变）后仍认得是同一台；(c) 与显示名/圈子名彻底解耦。
- 成本：intro-svc 加列+迁移+**VPS 重部署**、osnet/PeerState 透传、LAN 帧、双端 DTO、Android 读 `ANDROID_ID` 插件、三载体重编。
- **备选（更小）**：把现有每安装唯一码 `lan-<hex>`（已持久化）直接当 uid 注册进 roster —— 零 Android 插件、零硬件读取；同安装跨平面必并、异安装绝不并；代价是**重装即新身份**（旧节点离线残留）。硬件派生（本文主案）额外换来「重装后仍是同一台」。

决策点：**已裁决——硬件派生（用户 2026-11-28 选定）**。理由：要「重装后仍是同一台」。备选（install 派生 `lan-<hex>`）仅作为 Android 插件链若被证实不可行时的降级方案，管线完全相同、只换 `device::resolve_uid` 一个函数。
