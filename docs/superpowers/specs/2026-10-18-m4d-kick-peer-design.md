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

**结论**：被踢感知必须新增一条订阅路径。原稿设想「supervisor 订阅 `roster.state_watch()`，检测 self 从名单消失」——**终审证伪（C1）**：鉴权就长在 devices 行上（`device_by_token` 读该行），kick 把 victim 行硬删后，victim 任何后续 API 调用都 401（见 §4），`poll_once` 的 `.error_for_status()?` 把 401 折成 `Err`，而 watch **只在轮询成功那一路写**——名单永不再更新，self「从名单消失」这一帧物理上取不到。**改判方案 B**：被踢 = 鉴权 poll/seen 命中 **401**。osnet 在 poll/seen 撞 401 时置一条 `revoked` watch 信号，supervisor 订阅它 → 感知即等于「服务端不再认我这台」，同时覆盖「圈主退圈解散整圈」（owner 分支整圈删，每个成员下次 poll 也 401）。

### 1.4 前端

[crates/app/ui/src/Scene.vue:208](../../../crates/app/ui/src/Scene.vue#L208) `onNodeMenu`——圈子设备非本机时只挂「选中对话」「复制虚 IP」。

## 2. 设计

### 2.1 权限模型：圈内设备对等可踢

**决策**：圈内任意设备都能踢任意其他设备，**含圈主 dev-1**。非 owner 调 `DELETE /v1/circles/:network_name/devices/:hostname` 也允许。

**理由**：用户选择（终审 I6 裁决）。与现有「退出圈子」按钮的 owner-only 权限模型不同——kick 是对等关系，不依赖 owner 身份。圈主在这套模型里只是「第一个入网的一台」，不是特权账户；踢掉圈主后圈子仍由剩余成员对等维持，匹配码管理权随之下放（见下）。

**约束**：
- **自踢拒绝**：调 `DELETE /v1/circles/:nn/devices/:hostname` 且 `:hostname == 自己` → `422 self_kick`（终审 I5 改判：原稿要复用 `invalid_request`，但客户端文案表只能按 key 选人话，共用一个 key 就会把「你点了自己」报成「服务暂时不可用」。状态码仍是 422，只是换 `ApiError::SelfKick` 变体）。自退走 `/devices/me`，语义不同。
- **跨圈拒绝**：Bearer token 所属圈 ≠ path 里的 `:network_name` → `401 unauthorized`（与 roster 端点同码，不泄露圈子存在性）。
- **踢不存在设备**：`:hostname` 不在圈内 → `404 device_not_found`（终审 I5 改判：同一个 404 折成「匹配码不存在」，对一条根本不传码的路径是答非所问。新增 `ApiError::DeviceNotFound`，状态码仍是 404）。

**权限面放宽（终审 I6）**：既然圈主可被踢，`refresh`/`revoke`（匹配码重刷/作废）若仍锁 owner-only，踢掉 dev-1 后圈子会**孤儿化**——没人能管匹配码。故把 [member_for_code](../../../crates/intro-svc/src/api.rs#L328)（原名 `owner_for_code`，放宽后名字要说真话）的 `hostname == "dev-1"` 硬门放宽为「token 属该圈即可」：圈内任意设备可 refresh/revoke，跨圈仍 401（`dev_net != cname` 守卫保留）。这是本次唯一一处动到既有端点鉴权语义的改动，须同步改既有断言「非 owner refresh → 401」的测试为 200（§3.3b）。

### 2.2 服务端契约

**新增端点**：`DELETE /v1/circles/:network_name/devices/:hostname`

**鉴权**：Bearer device token，token 所属圈必须等于 `:network_name`。

**响应**：
- 成功：`200 OK { "ok": true }`
- 自踢：`422 self_kick`
- 跨圈：`401 unauthorized`
- 踢不存在设备：`404 device_not_found`
- DB 错误：`500 internal`

**副作用**：删 devices 行 + `UPDATE circles SET roster_version = roster_version + 1`（与 `leave_device` 非 owner 分支同构）。

**为什么不在 URL 里省略 `:network_name`**：token 已含圈归属，但 URL 里的圈名是 REST 语义——与 `/circles/:network_name/roster` 一致，便于审计与路由分组。

**客户端文案（终审 I5）**：[`onboard::friendly_error(status, key)`](../../../crates/osshare/src/onboard.rs) 是按「状态码 + error key」选人话的表（P4 纪律：上游失败翻译成中文，绝不透传 body/status）。kick 原本落在 redeem 那套键上，两句都答非所问，故表里加两行：

| 服务端 | 客户端人话 |
|--------|-----------|
| `404 device_not_found` | `user_copy(ShareToken::UnknownPeer)` = 「该设备不在当前圈子里，或已被移出」。**单源**：与局域网面的未知对端共用同一句，测试钉住两处不许漂移 |
| `422 self_kick` | 「不能把自己移出圈子，要离开请用「退出圈子」」——自踢是用户动作错，不许折叠成「服务暂时不可用」 |

**登记为尾巴（不在本档做）**：既有的 `(422, invalid_request) → 「服务暂时不可用，请稍后重试」` 仍是 `rename`/`create` 空名的兜底。改那个 key 要连带动一条与本档无关、且已被测试钉死的文案，留给下一档。

### 2.3 app IPC 命令

**新增**：`circle_kick(hostname: String) -> Result<Vec<PeerDto>, String>`

返回值形态与 [roster_refresh](../../../crates/app/src/commands.rs#L218) 一致——返回**当下**名单快照。

> **终审更正（I4）**：原稿称「回包就是最新名单、命令内已做完 roster poll、前端不必再 refresh」——**证伪**。`poll_now()` 是异步唤醒（节流 `notify_one`），真正拉取在后台循环里；`snap()` 读 `engine.peers()` = 内存 roster（尚未刷新）**∪ 尚未过期的 links**（[control.rs:758](../../../crates/osnet/src/control.rs#L758)），所以 `circle_kick` 紧跟 `poll_now()` 的回包**可能仍含被踢者**。命令体的 poll+hint 让名单在随后 5–60s 内自行收敛并泵 `peers:changed`；「踢完节点环立刻少一个」的即时感由**前端乐观移除**补上（§2.5），不靠这个回包当权威。

**实现**（[crates/app/src/commands.rs](../../../crates/app/src/commands.rs)）：
1. `hub = state.hub()?`——与 `roster_refresh`/`send_text` 同一条「无 Hub = 未入网」人话出口（`hub()?` 返 `HUB_NOT_READY`）。
2. 调 `osshare::onboard::kick(&dir, &hostname).await`（封装 `DELETE /v1/circles/:nn/devices/:hostname`）。
3. API 失败：返 `Err(share_msg("circle_kick", e))`，不本地拆，不 poll roster。
4. API 成功：复用 `roster_refresh` 的三步（`hub.osnet.roster.poll_now()` + `hub.osnet.engine.send_hint()` + `Ok(snap(&hub).await)`）。命令体**不**等那次 HTTP 拉完（`poll_now` 是异步唤醒）——回包是当下快照、可能仍含被踢者（I4）；即时收敛靠后台轮询随后泵 `peers:changed`，界面即时感由前端乐观移除补（§2.5）。

**与 `leave_circle` 的区别**：`leave_circle` 是自退（调 `/devices/me` + 拆 plane，返 `CircleDto`）；`circle_kick` 是踢他机（调 `/devices/:hostname`，不拆本地 plane，返 `Vec<PeerDto>`）。

### 2.4 被踢感知：osnet 鉴权 401 → `revoked` 信号 → supervisor 订阅

> **终审更正（C1）**：原稿设计「订阅 `roster.state_watch()`，检测 self 从名单消失」对真实服务器根本不可达——见 §1.3。被踢者下次任何 API 都 401（§4 已写死这一事实），轮询错误路径从不写 watch。改判：被踢 = 鉴权 poll/seen 命中 401。

**现状**：supervisor 只消费 ControlEngine 的 `PeerEvent`（Online/Offline/Rtt），而 ControlEngine 在 roster 变化时**不发 PeerEvent**（[control.rs:600-614](../../../crates/osnet/src/control.rs#L600) 只摘 links）。`RosterSync` 轮询循环撞 401 时只 `failed_rounds++`（[roster.rs:144](../../../crates/osnet/src/roster.rs#L144)），错误不外泄给任何订阅者——所以「服务端不再认我这台」今天没有任何出口。

**新增 · osnet**（[crates/osnet/src/roster.rs](../../../crates/osnet/src/roster.rs)）：`RosterSync` 加一条 `revoked: watch::Sender<bool>`（初值 `false`）+ `pub fn revoked_watch(&self) -> watch::Receiver<bool>`。轮询循环的两处错误分支（`poll_once` 的 Err、`report_seen` 的 Err）命中 **401**（`e.status() == Some(StatusCode::UNAUTHORIZED)`）时 `revoked.send(true)`。语义：服务端不再认这枚 device_token（被踢，或整圈已解散）——这是权威判定，不靠踢人方在线。

**新增 · supervisor**（[crates/app/src/supervisor.rs](../../../crates/app/src/supervisor.rs)）：装配成功起泵时多 spawn 一条 **revoked watch 任务**，订阅 `roster.revoked_watch()`。

```rust
// bootstrap 里：在 cfg/osnet move 进 Hub 之前取 Receiver（不取 Arc<RosterSync>——见下方 I2 不变式）
let revoked = osnet.roster.revoked_watch();   // watch::Receiver<bool>
let nn = cfg.network_name.clone();
tokio::spawn(async move {
    loop {
        if *revoked.borrow_and_update() {
            // 服务端不再认我＝被移出圈子（或整圈解散）——走与 leave_circle 同构的本地拆除
            // 不调 DELETE /v1/devices/me（服务端那行已经没了，调它也是 401）
            emit_event(&handle, EV_KICKED, &nn);
            teardown_plane_and_osnet(&state, &handle).await;
            return;   // 拆完即退；重新入网由 bootstrap 再起一条新 watch
        }
        if revoked.changed().await.is_err() { break; }  // sender 落 = osnet 已停 = 正常收摊
    }
});
```

**事件常量**：`pub const EV_KICKED: &str = "circle:kicked";`——专用通道，payload 是被踢的 `network_name: String`。**不复用 `EV_CIRCLE`**：`circle:changed` 的 payload 是 `CircleDto`、`errorCopy` 由 bootstrap 装配失败时写；被踢塞进 `errorCopy` 会污染重试环（`retry_needed` 在 `has_hub=false && error.is_some()` 时重试，被踢拆掉 hub 后会误触发 bootstrap 重连风暴）。**不复用 `state.notice`**：notice 是前端用户动作的失败反馈，被踢是后端主动通知。专用通道让前端区分「我被踢了」与「我装配失败了」。

**关键不变式**：
- **I2（终审新增，必须守）**：revoked watch 任务只持 `watch::Receiver<bool>`，**绝不持 `Arc<RosterSync>`**。旧写法持 Arc → sender 永不落 → `changed().is_err()` 不可达 → 每次 bootstrap 堆积一个僵尸任务（与 [osnet/lib.rs:39-41](../../../crates/osnet/src/osnet/lib.rs#L39) 已修的转发任务同款反模式）。Receiver-only：teardown `stop_osnet` 消费掉 Osnet、最后一个 `Arc<RosterSync>` 落 → sender 落 → 本任务 `changed()` 返 Err → 干净退出。
- 初值 `false`：冷启动、尚未被踢时不触发——命中只可能来自一次真实 401。
- 拆除后置 `circle.joined = false`，前端回未入网态（`teardown_plane_and_osnet` 清 Hub 槽后 `circle_status_of` 自然返 `joined=false`）。
- `teardown_plane_and_osnet` 是 `leave_circle` 拆 plane + osnet 那段抽出的共用函数（§7 文件清单）。
- `kicked_judge` 纯函数随本机制**下线删除**（prev/cur self 判据已无意义；权威信号是 401）。

**人话文案**：`"你已被移出圈子 {network_name}"`——`App.vue` 顶部 banner 只读 `state.kicked` 显示（不写进 notice）；点「我知道了」清 `kicked`。

### 2.5 前端

**store**（[crates/app/ui/src/store.js](../../../crates/app/ui/src/store.js)）：加 `kickPeer(hostname)` action。调 `ipc.circleKick(hostname)`，成功后**本地乐观移除** `hostname`（`S.removePeer(state, hostname)`），**不**把回包当权威名单 `applyPeers`（I4：回包可能仍含被踢者）。随后后台轮询泵 `peers:changed` 会覆盖成服务端真相，两处收敛方向一致，重复无害。失败由 `attempt` 写 `state.notice`（裁决 3：用户动作失败走 notice，不写 `circle.errorCopy`）。

**ipc.js**：加 `circleKick: (hostname) => invoke('circle_kick', { hostname })` + 导出 `EV_KICKED = 'circle:kicked'`。

**state.js**：加 `kicked: null` 字段（`{ networkName } | null`）+ `setKicked(s, nn)` mutator + `removePeer(s, hostname)`（从 `s.peers` 过滤掉该 hostname，I4 乐观移除用）。

**store.js 事件订阅**：加 `[EV_KICKED, (nn) => S.applyKicked(state, nn)]`。**I3（终审）**：`applyKicked` 不止置 `kicked`，还要比照 `leaveCircle` 清 `peers/inbox/outbox` + `setActive(null)`（被踢 = 未入网态，不该残留旧节点环与消息；LAN directs 留着，U46 退圈后局域网仍可用）——旧写法只 `setKicked`，`Scene.vue` 从 `state.peers` 无条件画节点 → phantom 节点常驻。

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
- 自踢：踢自己 → 422 self_kick。
- 跨圈：token 属圈 A，path 是圈 B → 401 unauthorized。
- 踢不存在：踢 `dev-99` → 404 device_not_found。
- **被踢设备下次 roster poll → 401**（C1 的服务端真相，原稿误写成「名单不含自己」——被踢者 token 已随行删除失效，根本拉不到名单）。dev-2 拿真 token redeem → owner kick dev-2 → dev-2 用其原 token `GET /roster` → 断言 **401**（`device_by_token` 返 None）。这条是 C1 唯一能在离线钉死的前提。

### 3.2 app commands 测试

- `circle_kick` 成功：mock `onboard::kick` 返 Ok → 命令调 `roster.poll_now()` + `engine.send_hint()` + 返 `snap(&hub)`（Vec<PeerDto>，不含被踢的 hostname）。
- `circle_kick` 失败：mock 返 Err → 不调 `poll_now`，返 `Err(share_msg)`。
- `circle_kick` 无 Hub：`state.hub()?` 返 `HUB_NOT_READY` 人话。

### 3.3 osnet 401→revoked 测试（[crates/osnet/tests/roster_http.rs](../../../crates/osnet/tests/roster_http.rs)）

用现成的 `serve_intro`（真 intro-svc 经 `axum::serve` 起临时端口）跑真实 client↔server 链路——这是 C1 唯一的离线证伪门：

- create 圈 + redeem 一台 guest → `RosterSync(guest)` spawn → `wait_devices` 见到自己在名单（200 路）。
- owner 走 `DELETE /v1/circles/:nn/devices/dev-2` 踢掉 guest。
- guest 的 `RosterSync` 继续 poll/seen → 撞 401 → 断言 `revoked_watch()` 在 5s 内置 `true`。
- 反向：不踢时 `revoked_watch()` 恒 `false`（401 之外不触发，网络错误不算）。

**注**：`kicked_judge` 纯函数与其 `kicked_judge_only_on_self_disappearing` 单测随机制下线删除——权威信号现在是 revoked watch，不是 prev/cur self 判据。

### 3.3b I6 匹配码权限面测试（[crates/intro-svc/tests/circles.rs](../../../crates/intro-svc/tests/circles.rs)）

- 非 owner（dev-2）`POST /v1/circles/:code/refresh` → 现在必须 **200**（放宽：圈内任意设备可管匹配码）。
- 跨圈 token `refresh` → 仍 401（`dev_net != cname` 守卫保留）。
- 踢掉 owner dev-1 后，剩余成员仍能 refresh/revoke（不再孤儿化）。既有断言「非 owner → 401」的旧测试据此改为断言 200，并改名 `any_member_refresh_and_revoke_with_token`。
- 被踢那台的 token 在**每个**鉴权端点都失效：guest 先 `GET /roster` → 200，kick dev-1 后再 `GET /roster` 与 `POST /refresh` 都 → 401（`kicked_victim_token_authenticates_as_401_everywhere`，钉的是 C1 的前提：401 是唯一的被踢信号源）。

### 3.4 前端 store 测试

- `kickPeer` 调 `circleKick` IPC，成功后**乐观移除**：`state.peers` 不再含该 hostname（断言 `removePeer` 效果，不依赖回包内容）。
- `kickPeer` 失败：`attempt` 写 `state.notice`，`peers` 不动。
- `EV_KICKED` 事件 → `applyKicked(state, nn)`：`state.kicked.networkName === nn` **且** `peers/inbox/outbox` 清空、`active` 置 null（I3：被踢态不留 phantom 节点）。

### 3.5 真机回归

- 手机踢电脑：手机长按电脑节点 → 移出圈子 → 电脑节点消失。
- 电脑感知被踢：手机踢电脑 → 电脑下次 roster poll/seen 撞 **401** → `revoked` 置真 → 自动退圈 + 顶部 banner「你已被移出圈子 {nn}」+ 节点环清空。**这一条是 C1 的真正验收门**——C1 是跨进程协议失效，离线全绿不代表修对，必须真机跑通才算 M4d 完成。
- 跨圈拒绝：用另一圈的 token 踢 → 401。
- 自踢拒绝：踢自己 → 422。

## 4. 安全

- **越权踢人**：圈内任意设备可踢——用户明确选择。服务端只验 Bearer token 归属圈 = path 圈，不验 owner 身份。
- **踢伪造 hostname**：`:hostname` 是 path 参数，服务端只在 devices 表里按 `(network_name, hostname)` 删——不存在的 hostname 返 404，不泄露圈内其他设备存在性。
- **被踢设备重放**：被踢设备的 Bearer token 在服务端那行已删，下次任何 API 调用都返 401（`device_by_token` 返 None）。本地拆除后 token 也随之废弃。

## 5. 不做的事

- **不**加 osnet ControlMsg::Kicked 控制面消息。理由：osnet 控制面是 P2P 通道，被踢感知依赖踢人方在线——踢人方关机后被踢设备永远收不到。roster poll 是被踢设备自己拉服务端，不依赖踢人方在线。
- **不**加服务端推送（WebSocket/SSE）。理由：roster poll 已是现成的名单变更通知通道，秒级延迟（用户操作触发 poll_now）够用。
- **不**在 roster 响应里加 `kicked: true` 字段。理由（终审更正）：被踢 = 鉴权 401 本身（token 已随行删除失效），不需要 roster 响应体多带一个标志；改 401 信号也让「整圈解散」自然复用同一路。
- **不**动数据面控制协议（不加 ControlMsg::Kicked、不加服务端推送）。被踢感知的权威源就是 `revoked`——401 来自设备自己拉 intro-svc，不依赖踢人方在线。
- **前端乐观移除被踢节点**（终审更正，原「不乐观移除」作废）：`circle_kick` 回包不是权威名单（I4），界面即时少一个节点改由 `removePeer` 本地移除补上，后台轮询随后覆盖为服务端真相。后端命令体仍**不**伪造「已删」返回。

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
| `crates/intro-svc/src/api.rs` | 加 `kick` handler + `DELETE /v1/circles/:nn/devices/:hostname` 路由；**I6**：`owner_for_code` → `member_for_code`，放宽为「token 属该圈即可」（去掉 `hostname=="dev-1"` 硬门，跨圈 401 守卫保留）；**I5**：kick 用 `SelfKick`/`DeviceNotFound` 两个新键 |
| `crates/intro-svc/src/db.rs` | 加 `kick_device(nn, hostname)`（复用 `leave_device` 非 owner 分支逻辑，但语义独立） |
| `crates/intro-svc/src/lib.rs` | 注册新路由；**I5**：`ApiError` 加 `DeviceNotFound`（404）与 `SelfKick`（422）两个变体 + `code()`/状态码两处分支 |
| `crates/intro-svc/tests/circles.rs` | 加 kick 端点测试 + **被踢后原 token GET /roster → 401**（C1 前提）+ **非 owner refresh → 200**（I6，旧「非 owner → 401」断言据此改） |
| `crates/osnet/src/roster.rs` | **C1**：`RosterSync` 加 `revoked: watch::Sender<bool>` + `revoked_watch()`；poll/seen Err 分支命中 401 → `revoked.send(true)` |
| `crates/osnet/tests/roster_http.rs` | **C1**：owner kick guest → guest `revoked_watch()` 5s 内 `true`；反向不踢恒 `false` |
| `crates/osshare/src/onboard.rs` | 加 `kick(dir, hostname)` 封装 DELETE；**I5**：`friendly_error` 表加 `(404, device_not_found)`/`(422, self_kick)` 两行；**I6**：更正「`current_code` 是 owner 语义」的注释——组员没码是数据缺口不是权限缺口 |
| `crates/app/src/commands.rs` | 加 `circle_kick` IPC 命令（返 `Vec<PeerDto>`，内联 `roster_refresh` 三步）；**I4**：更正 doc——回包是当下快照可能仍含被踢者，即时收敛靠前端乐观移除 |
| `crates/app/src/lib.rs` | 注册 `circle_kick` invoke_handler |
| `crates/app/src/supervisor.rs` | 加 `EV_KICKED` 常量 + **revoked watch 任务**（订阅 `roster.revoked_watch()`，**只持 Receiver 不持 Arc<RosterSync>**——I2；装配成功后 spawn）+ 抽出 `teardown_plane_and_osnet` 共用函数；`kicked_judge` 及其单测下线 |
| `crates/app/ui/src/ipc.js` | 加 `circleKick` + 导出 `EV_KICKED` |
| `crates/app/ui/src/store.js` | 加 `kickPeer` action（**I4**：成功后 `removePeer` 乐观移除，不再 `applyPeers`）+ `EV_KICKED` 订阅 → `applyKicked` |
| `crates/app/ui/src/state.js` | 加 `kicked` 字段 + `setKicked` mutator + **`removePeer(s, hostname)`**（乐观移除）+ **`applyKicked(s, nn)`**（清 peers/inbox/outbox/active，回未入网态） |
| `crates/app/ui/src/Scene.vue` | `onNodeMenu` 圈子设备非本机追加「移出圈子」项 |
| `crates/app/ui/src/App.vue` | 顶部 banner 加 `state.kicked` 分支 + 「我知道了」按钮 |
| `crates/app/src/commands.rs` · `crates/app/src/lan/mod.rs` | **I6 文案诚实性**：两道匹配码门的拒绝句去掉「不是圈主 / 只有圈主能邀请」这种身份理由（服务端已不这么判），改说「这台设备上没有保存匹配码」；常量随机制改名 `NO_LOCAL_CODE` / `NO_LOCAL_CODE_INVITE` |
| `crates/app/ui/src/Scene.vue` · `ipc.js` | **I4/I6 注释更正**：`circleKick` 回包是「当下」不是「踢后」快照；刷新匹配码的 `v-if` 门是「本机有没有码」，不是「圈主门」 |

## 8. 验收门

- `cargo test -p intro-svc` 绿（含 kick 端点 + 被踢→401 + 非 owner refresh→200）。
- `cargo test -p osnet` 绿（含 401→revoked 正反向）。
- `cargo test -p app` 绿（含 circle_kick 成功/失败/无 Hub 三条；`kicked_judge` 单测随机制删除）。
- `node --test crates/app/ui/test/*.test.js` 绿（含 kickPeer 乐观移除 + applyKicked 清集合 + EV_KICKED 订阅）。
- **真机回归（C1 唯一验收门）**：手机踢电脑成功（电脑节点消失），电脑下次 poll/seen 撞 401 → `revoked` 置真 → 自动退圈 + 人话 banner。C1 是跨进程协议失效，**离线全绿不代表修对**。
- `cargo test -p osshare` 绿（含 kick 的两条专属人话：`device_not_found` 单源、`self_kick` 不折叠成兜底句）。
- 跨圈与自踢拒绝按预期返 4xx（`401 unauthorized` / `422 self_kick`）；踢 owner dev-1 后剩余成员仍可 refresh/revoke。
- **I6 的已知残余（登记，不在本档解）**：`current_code` 只在 create/redeem 那一次落盘，组员盘上本来就没有码。放宽服务端权限面之后，「任何一台有码的设备都能刷」在 UI 上仍然只有创建那台做得到——要让组员也能刷，得把码随 roster 下发，那是 wire 契约 + VPS 重部署，独立一档。
