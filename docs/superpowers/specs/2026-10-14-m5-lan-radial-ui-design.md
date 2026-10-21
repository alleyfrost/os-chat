# M5：局域网发现 + 鸿蒙式万物互联 UI — 设计文档

日期：2026-10-14
状态：已与用户确认语义（互联=常驻直连；临时=一次性；入圈=推送邀请对方弹窗确认；局域网消息=接收方确认后才落收件箱）
前置：M2 分享闭环（osshare store/outbox/server/client）、M3 玻璃主窗、M4 技术债清零。

## 1. 背景与目标

现状：设备只能通过 intro-svc 圈子名单互相发现，前端是三栏「侧边栏会话管理」布局。
目标（用户原话拆解）：

1. 废除侧边栏三栏布局，改**径向场景**：本机在中心，圈内设备在圈内环列，圈外（局域网）设备在圈边界外。
2. 特效事件驱动：扫描时自中心向外阵阵波纹；发送时发送设备发波纹；收消息闪烁；发送失败红色脉冲。
3. **局域网扫描**：App 打开时向局域网广播「是否有其他终端」，应答即发现；点设备可选 互联 / 临时直发 / 加入圈子。
4. 硬约束：**不做定时器轮询请求**。所有网络活动由事件触发（启动、用户点扫描、收到入站探测、入出站状态变化）。

## 2. 范围与非目标

范围内：UDP 发现协议、局域网直连消息（文本+文件，接收方确认后入库）、互联好友表、入圈邀请、径向 Scene UI 与动效、Conversation 滑入面板保留。

非目标（明确不做）：
- 直连消息不进 Outbox 重试队列（一次性尽力送达，失败即失败，用户可再点发送）。
- 不做跨网段/VLAN 发现、不做 mDNS。
- 不做局域网组网/穿透——LAN 直连仅在广播可达的同网段。
- 不新增第三方依赖（UDP/TCP 用已有 tokio；帧编解码手写，风格对齐 osshare-proto）。
- 圈子侧协议、intro-svc、osnet、EasyTier 全部不动。

## 3. 端口与命名空间

| 平面 | 传输 | 端口 | 归属 |
|---|---|---|---|
| 控制面（圈） | overlay TCP | 7442 | 既有，不动 |
| 分享面（圈） | overlay TCP | 7443 | 既有，不动 |
| **局域网发现** | **UDP 广播/单播** | **7444** | 新增 |
| **局域网直连** | **LAN TCP** | **7445** | 新增 |

LAN 平面（7444/7445）与 overlay 平面完全隔离：LAN 服务器 bind `0.0.0.0`，走真实网卡；overlay 的 `TcpTransport::bind` 只 bind LOCALHOST，互不干扰。

## 4. 局域网发现协议（UDP 7444）

帧格式：2 字节大端长度前缀 + UTF-8 JSON。字段 `t` 为类型。

- `ping`：`{t:"ping", v:1, host, disp}` —— 探测「有没有其他终端」。
- `pong`：`{t:"pong", v:1, host, disp, ip}` —— 应答；`ip` 为应答方自报的 LAN IPv4。
- `bye`：`{t:"bye", v:1, host}` —— App 退出时宣告下线（尽力而为）。

事件规则（全部事件驱动，无轮询）：

1. **启动扫描**：App 装配完成即发一次广播 `ping`（等同用户点扫描）。
2. **用户点扫描**：广播 `ping`；扫描进行中置 `scanning` 标志（驱动波纹动效），Rust 侧一次性 3s 截止任务（one-shot，非周期定时器）清标志并广播 `lan:scan` 结果快照。
3. **收到 ping**：单播回 `pong`；若来源主机不在本地已知表，**补发一次单播 ping**（双向对称发现，A 开机也能让 B 立刻看见 A）。
4. **收到 pong**：更新/插入 LAN 设备表，`online=true`，记 `last_seen`。
5. **收到 bye**：该设备 `online=false`，推 `lan:device` 事件。
6. 好友表（互联过的）里的设备永远保留在列表（可灰显），`online` 由 ping/pong 交互刷新——离线判定只在扫描时刻做（本轮扫描未收到 pong 的置离线），无后台超时器。

本机 LAN IP 获取：对 `8.8.8.8:53` `UdpSocket::connect` 后读 `local_addr()`（不发包，OS 路由查询惯用法），失败回退 `127.0.0.1`。

## 5. 局域网直连（LAN TCP 7445）

### 5.1 协议

同一帧格式（长度前缀 JSON）做控制帧，文件字节沿用 osshare-proto 的 `ShareItem`/已知帧语义子集：

- `hello`：`{t:"hello", v:1, host, disp}`（连接后首帧，proto 不符即断）。
- `msg`：`{t:"msg", v:1, id, kind:"text"|"file", meta, size}` —— 随后 kind=text 无字节体；kind=file 紧跟 `size` 字节原始流（客户端写入，服务端读满）。
- `ack`：`{t:"ack", v:1, id, ok}` —— 服务端的**终结回答**：ok=true 表示用户已确认接收并入库；ok=false 表示拒绝。
- `invite`：`{t:"invite", v:1, network_name, code}` —— 入圈邀请（§5.4）。

超时：服务端等用户确认的上限 60s（one-shot `tokio::time::timeout`，超时=拒绝）；发送端等 `ack` 的超时**定死 75s**（覆盖对端 60s 确认窗 + 余量——不复用 `Timeouts`，否则发送方会在用户还没点确认前就先超时，是协议矛盾）。发送侧命令返回即终结状态（sent/failed），不重试。

上面 `msg` 与 `ack` 两条的帧形状，后续被两轮缺陷修复各补了一格，本节列的仍是**修复前**的线上形状：`msg` 现带发送侧算好的声明摘要，收件方比对实收字节、不符即拒（M4x / U141）；`ack` 的拒绝分支现带可选理由类别，旧对端不带这一格时解成「无原因」并退回上面那条合并文案（M4y / U145）。判据、兼容两向与读数见 `docs/superpowers/m4-desktop-acceptance.md` §16、§17。

### 5.2 接收确认门（安全设计）

LAN 直连消息**绕过圈子、无凭证**，是全新的不可信入口，因此：

1. 服务端收到 `msg` 后，文件字节先落 `Store::new_tmp(id)` 临时文件（沿用 tmp 治理），文本直接进内存。
2. 发 `lan:pending` 事件 `{id, host, disp, kind, name, size}`，前端弹 `host.confirm`（Tauri 原生对话框）。
3. 用户确认 → 命令 `lan_accept(id)` → 正式 `inbox_insert`（`from_hostname=host`，与会话模型天然兼容）→ 回 `ack ok=true`。
4. 用户拒绝或超时 → 丢弃 tmp → `ack ok=false` → 发送侧显示「对方拒绝/未响应」。

   这句文案在 M4y / U145 之后只覆盖**无理由格**的分支：字节损坏、本机存不下、传输断流三类拒收各有一条专属文案（台账 §17）。「用户点了拒绝」与「用户没来得及点」刻意合并不拆，是这一门要留给收件人的隐私。

pending 表是内存表（App 重启即失效，tmp 由既有 prune 清理）——**pending 不落库**，未确认的消息不占用收件箱语义。

### 5.3 互联 / 临时 两种动作

- **临时直发**：对发现的 LAN 设备直接调 `lan_send_direct(host, body/path)`，连接即用一次，不留关系。
- **互联**：把设备写入好友表 `lan.json`（`{host, disp, ip, joined_at}`，原子写，与 oschat.toml 同目录）。好友在每次扫描中单播补 ping（广播打不到的历史好友靠单播刷新），并始终显示在场景圈外层。`lan_unfriend(host)` 移除。
- 会话对象统一：前端 active peer 带 `source: "circle" | "lan"`；Composer 按 source 路由 `send_text`（走 Outbox 圈）或 `send_direct`（一次性直连）。直发消息气泡状态由前端本地记录（发送中/已送达/失败），不进 outbox 表。

### 5.4 入圈邀请

圈成员对 LAN 设备点「加入圈子」→ `lan_invite(host)` → 经直连通道推 `invite{network_name, code}`（code = 本机 `current_code`，仅 owner 有值——**非 owner 时前端禁用该动作**，显示「请让圈主邀请」）。
被邀端收到 → 推 `lan:invite` 事件 → 前端弹确认（「{disp} 邀请你加入圈子 {network_name}」）→ 确认后走**现成** `store.joinCircle(code, displayName)` 流程。显示名取 Scene onboard 浮层当前输入值；若为空，浮层自动打开并要求先填名字再入圈（确认框不承载文本输入——Tauri dialog 只有 confirm，没有 prompt）。
6 位匹配码本就是「展示给邀请对象的凭证」，经 LAN 推送与口头告知等价；**circle secret / device_token 绝不进此通道**。

## 6. Store 单例调整（关键架构改动）

LAN pending 在「未入圈」时也要能落收件箱，而现状 `Store::open` 深藏在 `plane::attach_with`（只有入圈后才存在）。为守住「同一目录只有一个 Arc<Store>」不变式：

- **App 启动即 `Store::open(dir)`**，`Arc<Store>` 存入 `AppState`（`recovered` 事实同当前时点，横幅语义不变）。
- `plane` 新增 `attach_with_store(transport, resolver, local, store: Arc<Store>, port)`；既有 `attach_with` 改为「开 store → 调它」的薄壳，**osctl 行为零变化**。
- LanService 与 app 命令共用 `AppState.store`。
- 启动次序：Store::open 先于 boot 的 plane attach（attach 不再自行开库）。

## 7. IPC 命令与事件表（新增 9 命令 + 3 事件）

| 命令 | 入参 | 返回 | 说明 |
|---|---|---|---|
| `lan_scan` | {} | `Vec<LanPeerDto>` | 触发一次扫描（广播+好友单播），**命令 await 到 3s 截止**再回终态快照（前端的 scanning 标志随 promise 落地清除，不设独立 scan 事件） |
| `lan_peers` | {} | `Vec<LanPeerDto>` | 当前 LAN 设备表快照（含好友） |
| `lan_interconnect` | host | `LanPeerDto` | 写好友表（host 需已在设备表） |
| `lan_unfriend` | host | {} | 移出好友表 |
| `lan_send_text` | host, body | `DirectResultDto` | 一次性直发文本 |
| `lan_send_file` | host, path | `DirectResultDto` | 一次性直发文件 |
| `lan_accept_pending` | id | `InboxRowDto` | 确认收下一条 pending |
| `lan_reject_pending` | id | {} | 拒绝一条 pending |
| `lan_invite` | host | `String`(人话回执) | 推送入圈邀请（非 owner/无 code → 错误人话） |

事件：`lan:device`（LanPeerDto，发现/上线/下线）、`lan:pending`（PendingDto）、`lan:invite`（`{host, disp, networkName, code}`）。
`LanPeerDto` = `{hostname, display_name, ip, online, friend, unread}`——**unread 用同一 `inbox_unread_counts`**（LAN 消息也落 inbox，按 hostname 计数，一处口径）。

## 8. 径向场景 UI（前端）

### 8.1 布局

`App.vue` 废除 `.cols` 三栏，改为：

```
┌────────────────────────────┐
│  Scene（全屏径向场景）        │
│   · 中心：本机（发光球体）     │
│   · 圈子环：一个大圆环边界     │
│     - 环内周向均布圈内设备     │
│     - 环外（半径更大）布 LAN 设备│
│   · 未读角标 / 在线亮度分级     │
├────────────────────────────┤
│  底部浮动工具条：扫描 / 顶栏动作 │
└────────────────────────────┘
点任一设备 → 右侧滑入面板（420px）：
  Conversation.vue + Composer.vue（原样复用）
```

- 设备位置：按 hostname 稳定角位（圆周内均分），LAN 设备在圈外另起一圈均分——纯计算，不用拖拽。
- 在线/离线两态：圈内在线=常亮+慢呼吸光晕；离线=灰显半透明。LAN 设备同规则但形状区分（圆形=圈，圆角方=LAN）。
- onboard（未入圈）视图保留：创建/加入圈子表单收进中心设备点开的浮层，不再占顶栏。

### 8.2 动效（全 CSS keyframes，事件驱动）

| 触发 | 效果 | 生命周期 |
|---|---|---|
| `scanning=true`（点扫描/启动） | 中心向外**阵阵波纹**（2 层 delay 错开的扩散圆环，loop） | `lan_scan` 的 promise 落定（3s 截止）→ 置 false 停止；扫描期间 pong 经 `lan:device` 实时入列 |
| 发送成功发起（圈/直连） | **发送设备**位置向外波纹（一次） | animationend 清 class |
| `EV_INBOX`（收消息） | 该 from 设备**闪烁**（白光亮灭 2 次） | animationend |
| 直发失败 / outbox failed | 目标设备**红色脉冲+抖** | animationend |

动画状态进 `state.js`：`fx: { [hostname]: {kind, seq} }`，seq 自增防同帧同类重放；组件用 `:key="fx.seq"` 重挂载触发。无 setInterval/setTimeout 轮询（animationend 是浏览器事件，合法）。

### 8.3 状态层

`state.js` 新增 reducer：`applyLanPeer`（upsert by hostname）、`applyLanSnapshot`、`setLanScanning`、`setFx`/`clearFx`、`setPanel`（active peer + source）、`addDirect`/`updateDirect`（直发消息本地气泡：`{id, target, kind, text?, name?, state: sending|sent|failed, ts}`，与会话流按 hostname 归并显示）。`store.js` 新增对应 actions 包装 9 条命令；ipc.js 镜像命令表（node --test 逐字钉住命令名与参数 key 的测试随之扩展）。

## 9. 错误处理与红线

- LAN 帧解析失败：丢弃 + `tracing::debug`（绝不 panic、绝不回显原始错误给用户；用户侧只看到扫描无新结果）。
- 直连 TCP 连接拒绝/超时：`DirectResultDto{ok:false, copy:"对方设备不可达…"} `——表驱动文案，沿用 user_copy 风格。
- 7444/7445 bind 失败：LAN 平面整体降级为「局域网不可用」人话，**不影响圈子平面启动**；`circle_status` 加 `lan_error: Option<String>`。
- macOS 首次监听可能弹防火墙授权（系统行为，非新依赖）；验收文档记录。
- 安全红线不变：`secret`/`device_token` 不进 IPC、不进日志、不入仓；invite 通道只含 6 位 code；`lan.json` 无凭证字段；LAN 接收必须过确认门（§5.2 是本设计唯一的不可信入口）。

## 10. 测试与验收门

Rust（cargo test --workspace 全绿为门）：
1. 发现帧编解码往返 + 坏帧拒绝；pong 应答逻辑（testnet 双 UdpSocket 回环）。
2. 直连协议：本机 127.0.0.1 双端——hello/msg(text)/ack 往返；file 字节体长度准确；60s 确认超时→reject；拒绝→tmp 已清。
3. 好友表原子写往返；损坏文件→降级空表 + 文案。
4. `lan_invite`：无 hub/非 owner → 人话错误；有 code → 帧内容正确。
5. Store 单例改造：osctl `attach_with` 行为不变（既有测试全绿即证）。

前端（node --test 全绿为门）：
6. ipc.js 新 8 命令逐字镜像；store reducer 全套（upsert/快照/fx/panel/source 路由）。
7. Composer 按 source 路由 send_text/send_direct；直发气泡本地三态。

肉眼门（真机，两设备同网段，记入 `docs/superpowers/m5-acceptance.md`）：
8. U 序列新增：开机自动扫描出波纹且对端出现在圈外；互联后重启仍见；临时直发文本/文件 → 接收弹窗确认 → 落收件箱+闪烁；拒绝 → 发送方红色脉冲；owner 邀请入圈 → 被邀端确认后圈子环内出现双机；无定时器网络请求（`tcpdump` 抽查 60s 静默）。

## 11. 实施切分（供 writing-plans）

1. L-A：osshare `attach_with_store` + AppState 持 Store（回归门：osctl/app 既有测试）。
2. L-B：`crates/app/src/lan/`（proto.rs 编解码 → probe.rs UDP 服务 → direct.rs TCP 服务/客户端 → friends.rs）+ 单测。
3. L-C：9 条命令 + 3 事件接线（supervisor 装配 LanService，boot 后首扫）+ dto。
4. L-D：前端 state/store/ipc 扩展 + node 测试。
5. L-E：Scene.vue + 动效 + 滑入面板 + App.vue 重构 + glass.css。
6. L-F：双实例集成脚本 + 验收文档。

## 12. 已知风险

- 广播被路由器 AP 隔离拦截：设计内降级（扫不到=只有直连单播好友可见）；验收记录该环境事实。
- 同机双实例测试时 LAN 端口互斥：第二实例降级 LAN 不可用——集成脚本用双机或接受降级说明。
- `8.8.8.8` connect 取 IP 在无默认路由环境失败：回退枚举不做（YAGNI），回退 127.0.0.1 并在 pong 自报 ip 后由对端以**观测到的源 IP**为准（服务端 accept 可得 peer_addr，双保险）。
