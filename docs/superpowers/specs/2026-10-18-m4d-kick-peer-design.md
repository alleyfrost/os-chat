# 移出圈子（M4d）设计

> **范围**：圈子内任意设备把另一台设备移出圈子。用户反馈：长按终端菜单只有「选中对话」「复制虚 IP」，缺「移出圈子」出口。
>
> **不在本轮**：局域网直连设备的「互联」关系（M5 的 `lanUnfriend`）不受影响——踢人只动圈子 roster，不动 lan friends 表。

## 1. 现状

### 1.1 服务端（intro-svc）

[crates/intro-svc/src/api.rs:513](../../../crates/intro-svc/src/api.rs#L513) `DELETE /v1/devices/me`——Bearer 鉴权，仅删自己。owner 退圈 → 整圈删；joiner 退圈 → 只删自己 + bump roster_version。**没有「删他机」端点**。

[crates/intro-svc/src/db.rs:139](../../../crates/intro-svc/src/db.rs#L139) `leave_device(network_name, hostname, is_owner)`——owner 分支整圈删，非 owner 分支只删单设备行 + bump roster_version。这条函数的**非 owner 分支**就是 kick 的 DB 操作原型。

### 1.2 app（commands + supervisor）

[crates/app/src/commands.rs:487](../../../crates/app/src/commands.rs#L487) `leave_circle`——调 `osshare::onboard::leave`（DELETE /v1/devices/me），成功后拆 plane + osnet。这是**自退**的完整路径，kick 的被踢感知走的是与之同构的本地拆除。

### 1.3 osnet（roster sync）

[crates/osnet/src/roster.rs:52](../../../crates/osnet/src/roster.rs#L52) `RosterSync`——60s 周期轮询 + `poll_now()` 唤醒（切会话/收到消息时触发），watch channel 通知订阅者名单变更。

**现有订阅者**：
- [crates/osnet/src/lib.rs:50](../../../crates/osnet/src/lib.rs#L50) `OverlayPeerSource::new`——订阅 roster state，映射成 `(version, Vec<(hostname, SocketAddr)>)` 喂给 ControlEngine 的 PeerSource。这条通道只管「名单里的设备有哪些 peer」，**不检测「自己是否还在名单」**。

**ControlEngine 侧**：[crates/osnet/src/control.rs:592-614](../../../crates/osnet/src/control.rs#L592)——roster 里消失的设备会被 `source_lookup` 返 None，链路 stale 后从 `links` 摘掉，但**不发任何 PeerEvent**。所以 supervisor 通过 PeerEvent 拿不到「自己被踢」的信号。

**结论**：被踢感知必须新增一条订阅路径——supervisor 直接订阅 `roster.state_watch()`，检测「self hostname 从名单消失」。

### 1.4 前端

[crates/app/ui/src/Scene.vue:208](../../../crates/app/ui/src/Scene.vue#L208) `onNodeMenu`——圈子设备非本机时只挂「选中对话」「复制虚 IP」。

## 2. 设计

### 2.1 权限模型：圈内设备对等可踢

**决策**：圈内任意设备都能踢任意其他设备。非 owner 调 `DELETE /v1/circles/:network_name/devices/:hostname` 也允许。

**理由**：用户选择。与现有「退出圈子」按钮的 owner-only 权限模型不同——kick 是对等关系，不依赖 owner 身份。

**约束**：
- **自踢拒绝**：调 `DELETE /v1/circles/:nn/devices/:hostname` 且 `:hostname == 自己` → `422 invalid_request`（复用 `ApiError::InvalidRequest` 的 422，与 `rename` 空名同码）。自退走 `/devices/me`，语义不同。
- **跨圈拒绝**：Bearer token 所属圈 ≠ path 里的 `:network_name` → `401 unauthorized`（与 roster 端点同码，不泄露圈子存在性）。
- **踢不存在设备**：`:hostname` 不在圈内 → `404 code_not_found`（复用现有 `CodeNotFound` 变体语义）。

### 2.2 服务端契约

**新增端点**：`DELETE /v1/circles/:network_name/devices/:hostname`

**鉴权**：Bearer device token，token 所属圈必须等于 `:network_name`。

**响应**：
- 成功：`200 OK { "ok": true }`
- 自踢：`422 invalid_request`
- 跨圈：`401 unauthorized`
- 踢不存在设备：`404 code_not_found`
- DB 错误：`500 internal`

**副作用**：删 devices 行 + `UPDATE circles SET roster_version = roster_version + 1`（与 `leave_device` 非 owner 分支同构）。

**为什么不在 URL 里省略 `:network_name`**：token 已含圈归属，但 URL 里的圈名是 REST 语义——与 `/circles/:network_name/roster` 一致，便于审计与路由分组。

### 2.3 app IPC 命令

**新增**：`circle_kick(hostname: String) -> Result<Vec<PeerDto>, String>`

返回值形态与 [roster_refresh](../../../crates/app/src/commands.rs#L218) 一致——成功后立即返回当前名单快照，前端不必再调一次 `refreshPeers`。

**实现**（[crates/app/src/commands.rs](../../../crates/app/src/commands.rs)）：
1. `hub = state.hub()?`——与 `roster_refresh`/`send_text` 同一条「无 Hub = 未入网」人话出口（`hub()?` 返 `HUB_NOT_READY`）。
2. 调 `osshare::onboard::kick(&dir, &hostname).await`（封装 `DELETE /v1/circles/:nn/devices/:hostname`）。
3. API 失败：返 `Err(share_msg("circle_kick", e))`，不本地拆，不 poll roster。
4. API 成功：复用 `roster_refresh` 的三步（`hub.osnet.roster.poll_now()` + `hub.osnet.engine.send_hint()` + `Ok(snap(&hub).await)`）。**不**乐观移除——服务端 bump roster_version 后，poll 拉回的名单就是权威；这一步把「踢完名单即时刷新」做进命令本体，前端只调一次 IPC。

**与 `leave_circle` 的区别**：`leave_circle` 是自退（调 `/devices/me` + 拆 plane，返 `CircleDto`）；`circle_kick` 是踢他机（调 `/devices/:hostname`，不拆本地 plane，返 `Vec<PeerDto>`）。

### 2.4 被踢感知：supervisor 新增 roster watch 订阅

**现状**：supervisor 没有直接订阅 roster watch——它只消费 ControlEngine 的 `PeerEvent`（Online/Offline/Rtt），而 ControlEngine 在 roster 变化时**不发 PeerEvent**（[control.rs:600-614](../../../crates/osnet/src/control.rs#L600) 只摘 links，不发事件）。所以靠 PeerEvent 感知不到被踢。

**新增**（[crates/app/src/supervisor.rs](../../../crates/app/src/supervisor.rs)）：

1. **事件常量**：加 `pub const EV_KICKED: &str = "circle:kicked";`——专用通道，payload 是被踢的 `network_name: String`。**不复用 `EV_CIRCLE`**：`circle:changed` 的 payload 是 `CircleDto`（装配收口事件，`errorCopy` 由 `bootstrap` 在装配失败时写）；被踢是运行时事件，不是装配失败，塞进 `errorCopy` 会污染重试环（`retry_needed` 只在 `has_hub=false && error.is_some()` 时重试，被踢后 `has_hub` 已被拆成 false，会误触发 bootstrap 重连）。**不复用 `state.notice`**：notice 是前端用户动作的失败反馈（`attempt` 写），被踢是后端主动通知。专用通道让前端能区分「我被踢了」与「我装配失败了」两种 UI 路径。
2. **roster watch 任务**：supervisor 起泵时（[launch](../../../crates/app/src/supervisor.rs) 装配成功分支）多 spawn 一个任务，订阅 `roster.state_watch()`，检测「self hostname 从名单消失」。

**伪码**：
```rust
// supervisor 装配成功后多 spawn 一条 roster watch 任务
let roster = hub.osnet.roster.clone();  // Arc<RosterSync>
let self_host = cfg.hostname.clone();
let nn = cfg.network_name.clone();
let handle = handle.clone();
tokio::spawn(async move {
    let mut rx = roster.state_watch();
    let mut prev_has_self = false;  // 首次拉 roster 前 prev 是空
    loop {
        let cur_has_self = {
            let st = rx.borrow_and_update();
            st.1.iter().any(|d| d.hostname == self_host)
        };
        if prev_has_self && !cur_has_self {
            // 自己被移出圈子——走与 leave_circle 同构的本地拆除
            // 但不调 DELETE /v1/devices/me（服务端那行已经没了）
            let _ = handle.emit(EV_KICKED, &nn);  // 事件出界，前端显示人话
            teardown_plane_and_osnet(&state).await;
            break;  // 拆完即退，不再订阅
        }
        prev_has_self = cur_has_self;
        if rx.changed().await.is_err() { break; }
    }
});
```

**关键不变式**：
- `prev_has_self` 初值 `false`——初次拉 roster 时 `prev = false`，不会误触发。
- **冷启动场景**：app 启动时 roster 还没拉到，`prev_has_self = false`。若启动时 self 已被踢，roster poll 拉回的名单不含 self，`cur_has_self = false`，不触发——这条场景由 `circle_status` 命令的 `joined=true` 但 roster 拉回不含 self 的状态判定（此时前端显示空名单，用户可手动 `leave_circle`）。
- 拆除后置 `circle.joined = false`，前端回到未入网态（由 `teardown_plane_and_osnet` 清 Hub 槽后，`circle_status_of` 自然返 `joined=false`）。
- `teardown_plane_and_osnet` 是 `leave_circle` 那段拆 plane + osnet 的逻辑抽出来的共用函数（见 §7 文件清单）。

**人话文案**：`"你已被移出圈子 {network_name}"`——前端 `EV_KICKED` 监听器置 `state.kicked = { networkName: nn }`，`App.vue` 顶部 banner 显示这条文案（与 `state.notice` 同位置，但只读 `kicked` 字段——不写进 notice）。用户点「我知道了」清 `kicked`，回到未入网态。

### 2.5 前端

**store**（[crates/app/ui/src/store.js](../../../crates/app/ui/src/store.js)）：加 `kickPeer(hostname)` action。调 `ipc.circleKick(hostname)`，成功后 `S.applyPeers(state, r.value)`（回包就是 `Vec<PeerDto>`，命令内已做 roster poll）——**不**再调 `refreshPeers()`，`circle_kick` 的返回值已经是最新名单。失败由 `attempt` 写 `state.notice`（裁决 3：用户动作失败走 notice，不写 `circle.errorCopy`）。

**ipc.js**：加 `circleKick: (hostname) => invoke('circle_kick', { hostname })` + 导出 `EV_KICKED = 'circle:kicked'`。

**state.js**：加 `kicked: null` 字段（`{ networkName } | null`）+ `setKicked(s, nn)` mutator。

**store.js 事件订阅**：加 `[EV_KICKED, (nn) => S.setKicked(state, nn)]`。

**App.vue**：顶部 banner 区，`v-if="state.kicked"` 显示 `"你已被移出圈子 {{ state.kicked.networkName }}"` + 「我知道了」按钮（清 `kicked`）。与 `notice` 同位置不同分支——一次只显示一条最该说的话。

**Scene.vue `onNodeMenu`**：圈子设备非本机时，在「选中对话」「复制虚 IP」后追加：
```javascript
items.push({ label: '移出圈子', danger: true, action: () => store.kickPeer(n.hostname) })
```

**人话**：
- 踢他机成功：不弹（回包已刷新名单，被踢设备从节点环消失就是反馈）。
- 踢他机失败：`attempt` 写 `state.notice`（裁决 3）。
- 被踢感知：`EV_KICKED` 事件 → `state.kicked` → 顶部 banner。

## 3. 测试面

### 3.1 intro-svc 单元测试（[crates/intro-svc/tests/circles.rs](../../../crates/intro-svc/tests/circles.rs)）

- kick 他机：owner 踢 dev-2 → 200，roster 不再含 dev-2，roster_version +1。
- kick 他机：非 owner 踢 dev-3 → 200（对等可踢）。
- 自踢：踢自己 → 422 invalid_request。
- 跨圈：token 属圈 A，path 是圈 B → 401 unauthorized。
- 踢不存在：踢 `dev-99` → 404 code_not_found。
- 被踢设备下次 roster poll：拉到的名单不再含自己，version 已 bump。

### 3.2 app commands 测试

- `circle_kick` 成功：mock `onboard::kick` 返 Ok → 命令调 `roster.poll_now()` + `engine.send_hint()` + 返 `snap(&hub)`（Vec<PeerDto>，不含被踢的 hostname）。
- `circle_kick` 失败：mock 返 Err → 不调 `poll_now`，返 `Err(share_msg)`。
- `circle_kick` 无 Hub：`state.hub()?` 返 `HUB_NOT_READY` 人话。

### 3.3 supervisor roster watch 测试

- 名单从含 self 变为不含 self → 触发 `EV_KICKED` 事件（payload = network_name）+ 本地拆除。
- 名单从空变为含 self（初次入网）→ 不触发 kicked。
- 名单从含 self 变为不含 self 但 prev 是空（首次拉 roster 时 self 已被踢）→ 不触发（prev_has_self = false）。

### 3.4 前端 store 测试

- `kickPeer` 调 `circleKick` IPC，成功后 `applyPeers(state, r.value)`，**不**调 `refreshPeers`。
- `kickPeer` 失败：`attempt` 写 `state.notice`。
- `EV_KICKED` 事件 → `setKicked(state, nn)` → `state.kicked.networkName === nn`。

### 3.5 真机回归

- 手机踢电脑：手机长按电脑节点 → 移出圈子 → 电脑节点消失。
- 电脑感知被踢：电脑收到 roster poll → 名单不再含自己 → 自动退圈 + 人话提示。
- 跨圈拒绝：用另一圈的 token 踢 → 401。
- 自踢拒绝：踢自己 → 422。

## 4. 安全

- **越权踢人**：圈内任意设备可踢——用户明确选择。服务端只验 Bearer token 归属圈 = path 圈，不验 owner 身份。
- **踢伪造 hostname**：`:hostname` 是 path 参数，服务端只在 devices 表里按 `(network_name, hostname)` 删——不存在的 hostname 返 404，不泄露圈内其他设备存在性。
- **被踢设备重放**：被踢设备的 Bearer token 在服务端那行已删，下次任何 API 调用都返 401（`device_by_token` 返 None）。本地拆除后 token 也随之废弃。

## 5. 不做的事

- **不**加 osnet ControlMsg::Kicked 控制面消息。理由：osnet 控制面是 P2P 通道，被踢感知依赖踢人方在线——踢人方关机后被踢设备永远收不到。roster poll 是被踢设备自己拉服务端，不依赖踢人方在线。
- **不**加服务端推送（WebSocket/SSE）。理由：roster poll 已是现成的名单变更通知通道，秒级延迟（用户操作触发 poll_now）够用。
- **不**在 roster 响应里加 `kicked: true` 字段。理由：watch 回调检测「self 从名单消失」已足够，不必改 roster 响应契约。
- **不**乐观移除被踢设备。理由：服务端 bump roster_version 后，roster poll 拉回的名单是权威；乐观移除会在网络失败时与服务端不一致。

## 6. 架构边界

```
┌─────────────────────────────────────────────────────────────┐
│ 前端 Scene.vue onNodeMenu                                     │
│   圈子设备非本机 → { 选中对话, 复制虚IP, 移出圈子(danger) } │
│   store.kickPeer(hostname)                                   │
└─────────────────────────────────────────────────────────────┘
                              │ IPC: circle_kick(hostname) -> Vec<PeerDto>
                              ▼
┌─────────────────────────────────────────────────────────────┐
│ app commands.rs::circle_kick                                  │
│   hub = state.hub()?                                          │
│   osshare::onboard::kick(dir, hostname)                      │
│   成功 → roster.poll_now() + engine.send_hint() + snap()   │
│   失败 → Err(share_msg)                                       │
└─────────────────────────────────────────────────────────────┘
                              │ HTTP DELETE /v1/circles/:nn/devices/:hostname
                              ▼
┌─────────────────────────────────────────────────────────────┐
│ intro-svc api.rs::kick                                        │
│   Bearer 鉴权 + 跨圈拒绝 + 自踢拒绝                          │
│   db.kick_device(nn, hostname) → 删行 + bump roster_version │
└─────────────────────────────────────────────────────────────┘

被踢设备感知（独立路径，不依赖踢人方在线）：
┌─────────────────────────────────────────────────────────────┐
│ 被踢设备 supervisor roster watch 任务                         │
│   roster.state_watch() 订阅                                  │
│   prev_has_self && !cur_has_self                             │
│   → handle.emit(EV_KICKED="circle:kicked", network_name)    │
│   → teardown_plane_and_osnet()（与 leave_circle 同构）       │
└─────────────────────────────────────────────────────────────┘
                              │ Tauri event: circle:kicked
                              ▼
┌─────────────────────────────────────────────────────────────┐
│ 前端 store.js EV_KICKED 订阅                                  │
│   S.setKicked(state, nn)                                     │
│   → App.vue 顶部 banner: "你已被移出圈子 {nn}"              │
│   → 用户点「我知道了」清 kicked，回到未入网态                │
└─────────────────────────────────────────────────────────────┘
```

## 7. 文件清单

| 文件 | 改动 |
|------|------|
| `crates/intro-svc/src/api.rs` | 加 `kick` handler + `DELETE /v1/circles/:nn/devices/:hostname` 路由 |
| `crates/intro-svc/src/db.rs` | 加 `kick_device(nn, hostname)`（复用 `leave_device` 非 owner 分支逻辑，但语义独立） |
| `crates/intro-svc/src/lib.rs` | 注册新路由 |
| `crates/intro-svc/tests/circles.rs` | 加 kick 端点测试（6 条） |
| `crates/osshare/src/onboard.rs` | 加 `kick(dir, hostname)` 封装 DELETE |
| `crates/app/src/commands.rs` | 加 `circle_kick` IPC 命令（返 `Vec<PeerDto>`，内联 `roster_refresh` 三步） |
| `crates/app/src/lib.rs` | 注册 `circle_kick` invoke_handler |
| `crates/app/src/supervisor.rs` | 加 `EV_KICKED` 常量 + roster watch 任务（装配成功后 spawn）+ 抽出 `teardown_plane_and_osnet` 共用函数（`leave_circle` 与 kick watch 共用） |
| `crates/app/ui/src/ipc.js` | 加 `circleKick` + 导出 `EV_KICKED` |
| `crates/app/ui/src/store.js` | 加 `kickPeer` action + `EV_KICKED` 订阅 → `setKicked` |
| `crates/app/ui/src/state.js` | 加 `kicked: null` 字段 + `setKicked` mutator |
| `crates/app/ui/src/Scene.vue` | `onNodeMenu` 圈子设备非本机追加「移出圈子」项 |
| `crates/app/ui/src/App.vue` | 顶部 banner 加 `state.kicked` 分支 + 「我知道了」按钮 |

## 8. 验收门

- `cargo test -p intro-svc` 绿（含新 kick 测试 6 条）。
- `cargo test -p app` 绿（含 circle_kick 成功/失败/无 Hub 三条）。
- `node --test crates/app/ui/test/` 绿（含 kickPeer 成功/失败 + EV_KICKED 订阅 三条）。
- 真机回归：手机踢电脑成功（电脑节点消失），电脑感知被踢自动退圈 + 人话 banner。
- 跨圈与自踢拒绝按预期返 4xx。
