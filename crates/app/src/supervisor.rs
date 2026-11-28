//! 生命周期：启动即装配、装配失败到点重试、退出前有序收尾。
//!
//! 三条不变式见 Task 3 的 plane.rs（Store 单源 / bind 先于就绪 / outbox→server→prune）。
//! 本文件加第四条 app 独有的：**Arc<Osnet> 只住在 Hub 里**（裁决 A）。
//!
//! 事件泵一共四条（spec §6 的四类事件里 `store:recovered` 由 bootstrap 直接发，不设泵；
//! 第四条是 M4d 的被踢感知，本来就不在那四类里）：
//! - peers：`PeerEvent`（Online/Offline/Rtt 任一）→ 重读 `engine.peers()` → 发**全量** `peers:changed`。
//!   全量代替增量：前端不需要维护 diff 逻辑，Lagged 丢事件也就无害（下一次事件自带真相）。
//! - inbox：`InboxNew` → `store.inbox_get(id)` → 发 `inbox:new`（与 `inbox_list` 同一个 InboxDto 形状）。
//! - outbox：`StateEvent` → 发 `outbox:state`。节流已在 outbox 内部做完（`PROGRESS_MIN_INTERVAL=100ms`），
//!   这里不再叠一层，否则 ≤10Hz 的口径就有两个事实源。
//! - kicked：osnet 鉴权 401 置位的 `watch<bool>` → 发 `circle:kicked` + 拆机，拆完自己退出。

use std::sync::Arc;
use std::time::Duration;

use osnet::{HeartbeatConfig, PeerEvent};
use osshare::config::SavedConfig;
use osshare::outbox::Outbox;
use osshare::plane::{friendly_osnet, start_osnet_with_uid, stop_osnet, SharePlane};
use osshare::error::user_copy;
use osshare::store::{Opened, Store};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tauri::{AppHandle, Emitter};

use crate::dto::{entry, invite_dto, lan_peer_dto, out_event, peers_dto, pending_dto};
use crate::lan::{LanEvent, LanService, LAN_NOT_READY};
use crate::state::{AppState, Hub};

/// 装配失败后的重试周期。15s 的来源：比 easytier 的重连退避（1→30s）短，
/// 比一次用户可感知的等待长；零配置原则下这是唯一的自愈路径，不能更长。
pub const RETRY_INTERVAL: Duration = Duration::from_secs(15);
/// 退出收尾上限：超过就放弃等待直接退出进程（裁决 B）。
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// 事件名常量（前端 Task 6 逐字对齐，两处不许各写一份字面量）。
pub const EV_PEERS: &str = "peers:changed";
pub const EV_INBOX: &str = "inbox:new";
pub const EV_OUTBOX: &str = "outbox:state";
pub const EV_RECOVERED: &str = "store:recovered";
/// F-7：`circle_status` 的一次性拉取赢不过异步装配，boot 缓存下 `ready:false` 后没有第二次——
/// 装配每次收口（成功或失败）都发这一条，payload 与 `circle_status` 返回体同形（CircleDto）。
pub const EV_CIRCLE: &str = "circle:changed";
/// M5：局域网面三条事件名（泵从单条 LanEvent 流映射，前端 Task 8 逐字对齐）。
pub const EV_LAN: &str = "lan:device";
pub const EV_LAN_PENDING: &str = "lan:pending";
pub const EV_LAN_INVITE: &str = "lan:invite";
/// M4d：被踢专用通道。payload = 被移出的 `network_name: String`，前端顶栏 banner 上屏「你已被移出圈子 {nn}」。
/// 不复用 `EV_CIRCLE`/`circle.errorCopy`：被踢是运行时事件、不是装配失败——写进 errorCopy 会让重试环
/// 误判（`retry_needed = !has_hub && error.is_some()`，被踢后 has_hub 已拆成 false，那条 error 会招来
/// bootstrap 重连，把「我已退圈」的真相又拉回装配流程）。专用通道让前端区分「我被踢了」与「我装配失败了」。
pub const EV_KICKED: &str = "circle:kicked";
/// M4h：桌面分享入向那一发。payload = `{text, files:[{path,name,size}]}`（与 Android 的
/// `takePendingShare` 回包同形，前端 `normalizeShare` 是唯一的判据）。发射点在 `platform::deliver_intake`，
/// 名字仍留在这张表里——事件名单源一处是这张表，不是「谁发的写在谁那儿」（§5.2 的前后两侧比的就是这两个字）。
pub const EV_SHARE: &str = "share:arrived";

/// `SavedConfig::load` 的三态。缺文件与坏文件的用户语义完全不同（前者是「还没入网」，
/// 后者是「本机配置坏了」），合并成一态就会让顶栏在两种情况下长一样。
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum LoadOutcome {
    Missing,
    Broken,
    Ok(SavedConfig),
}

pub async fn load_config(dir: &std::path::Path) -> LoadOutcome {
    if !dir.join(osshare::config::CONFIG_FILE).exists() {
        return LoadOutcome::Missing;
    }
    match SavedConfig::load(dir).await {
        Ok(c) => LoadOutcome::Ok(c),
        Err(e) => {
            // 证据只到「哪个文件、哪一步失败」为止（spec §9）：不用 `{e:?}`，因为 toml 的 code frame
            // 会回显出错行原文，而配置里 `secret`/`device_token` 是明文落盘。
            tracing::debug!("配置读取失败: {e}");
            LoadOutcome::Broken
        }
    }
}

/// 重试判据（纯函数，Step 1 有表）。`error` 是「上次装配失败的人话」，不是「未入网」。
pub fn retry_needed(has_hub: bool, error: &Option<String>) -> bool {
    !has_hub && error.is_some()
}

/// `circle_status` 的 `joined` 唯一读法（纯函数，表见 tests）。
/// 「入网」不是「oschat.toml 在盘上」，而是「盘上那份凭证服务端还认」：被踢/整圈解散后凭证是
/// **故意留着**的（`osshare::config::mark_revoked` 只标记不删，见那里的注释），所以必须由这一位
/// 把它读成未入网。留在 `matches!(loaded, Ok(_))` 上会让顶栏卡在「已入圈 + 连接中…」、入圈表单被藏掉，
/// 而唯一出路「退出圈子」必然 401——界面变成不可恢复（复评 N2）。
pub fn circle_joined(loaded: &LoadOutcome) -> bool {
    matches!(loaded, LoadOutcome::Ok(c) if !c.revoked)
}

/// M5d：本机该不该向局域网面播报自己的**圈子主机名**（`dev-N`）——`chost` 的唯一读法。
/// 与 `circle_joined` 同一条判据（那张表钉着二者不分叉）：已撤销的凭证还在盘上，但它对应的
/// `dev-N` 已经不属于这台机器了，继续播会让对端把它并到一个空位上。
pub fn circle_host_of(loaded: &LoadOutcome) -> Option<String> {
    match loaded {
        LoadOutcome::Ok(c) if !c.revoked => Some(c.hostname.clone()),
        _ => None,
    }
}

/// PC-3：LAN 重试判据（纯函数，表见下方测试）。`launch` 只跑一次，`LanService::start` 失败后
/// `lan_error` 永远不会被清——圈子装配重试环不碰 LAN。一个端口被占、另一个 app 释放掉它，
/// 那条降级人话就成了假情报，唯一出路是重启程序。重试环每轮再判一次：只在「还没装上」且
/// 「有过往 LAN 错误」时触发；已装上就绝不碰（不能把活着的 LanService 替换掉）。
pub fn lan_retry_needed(has_lan: bool, lan_error: &Option<String>) -> bool {
    !has_lan && lan_error.is_some()
}

/// M5 启动序（main setup 只 spawn 这一条 + 重试环）：
/// 开库（恢复事实在这里发）→ 起 LanService（失败=降级，不拦圈子装配）→ bootstrap。
/// 启动扫描不在这里：它归前端（F-1，store.js bootLanScan），后端发 scan 既没有 UI 信号又会双广播。
/// 次序靠串行 await 保证；launch 整体没有 AppHandle 造不出单测（ledger 裁决），T10 e2e 兜。
pub async fn launch(state: AppState, handle: AppHandle) {
    let dir = state.dir();
    // 设备唯一码：启动解析一次（Android 经插件读 ANDROID_ID，桌面走平台同步码）。
    let uid = crate::device::resolve_uid(&handle, &dir).await;
    state.install_uid(uid.clone());
    match Store::open(&dir).await {
        Ok(Opened { store, recovered }) => {
            let store = Arc::new(store);
            state.install_store(store.clone(), recovered);
            if recovered {
                emit_event(&handle, EV_RECOVERED, ());
            }
            match LanService::start(&dir, store.clone()).await {
                Ok(lan) => {
                    state.install_lan(lan.clone());
                    lan.set_device_uid(&uid);
                    // F-2：泵持有 store——Device 事件的 unread 与快照命令同一份读法（spec §7 一处口径）。
                    spawn_lan_pump(handle.clone(), lan.subscribe(), store.clone());
                    // 已入圈的设备重启即以自己的身份进局域网面（未入圈时配置缺席，静默跳过）。
                    let loaded = load_config(&dir).await;
                    if let LoadOutcome::Ok(c) = &loaded {
                        lan.set_display_name(&c.display_name);
                    }
                    // M5d：冷启时那一格也要同步（不只在 bootstrap 成功尾）——LAN 先于圈子装配起来，
                    // 盘上有未撤销的凭证就该立刻播，别让对端在 bootstrap 完成前少一个键。
                    lan.set_circle_host(circle_host_of(&loaded));
                }
                // LAN 起不来只降级局域网面：圈子照装（spec §9）。上游原文（e）只进日志；
                // F-4：降级人话落 state.lan_error，随 circle_status/circle:changed 出界（表驱动一句）。
                Err(e) => {
                    tracing::warn!("局域网发现未就绪: {e}");
                    state.set_lan_error(Some(LAN_NOT_READY.to_string()));
                }
            }
        }
        Err(e) => {
            // detail 是 osshare 自己的诊断串（不含文件内容），可进日志；出界的只有词表文案。
            tracing::warn!("本机记录库打开失败: {}", e.detail);
            state.set_error(Some(user_copy(e.token).to_string()));
        }
    }
    bootstrap(state.clone(), handle.clone()).await;
    // F-1：这里不再有「首扫」。启动扫描归前端 start()（store.js bootLanScan）——
    // spec §7 明写「不设独立扫描事件」，scanning 位只能由前端自己的 lan_scan promise 驱动；
    // 后端这条既看不见（无 UI 信号）又会与前端那条叠加成双广播。
}

/// 装配三步（严格顺序）：读配置 → start_osnet → SharePlane::attach → 装 Hub + 起三条泵。
///
/// 每一步失败都把已起的上一步**收干净**再返回：attach 失败必须 stop_osnet，
/// 否则一次失败的装配会在进程里留下一个活的 easytier 实例（下一次重试会在同一虚IP上再起一个）。
pub async fn bootstrap(state: AppState, handle: AppHandle) {
    // 收尾一旦开跑，重试环/命令再进的 bootstrap 必须永久关门，否则会在 3s 窗口里把数据面重新装配起来。
    // 必须先于 mark_booting：后查会让已收尾状态下 booting 被永久扣住（bootstrap 早退却不走 boot_done）。
    if state.is_shutting_down() {
        return;
    }
    if !state.mark_booting() {
        return; // 已有一次在飞（重试环与 join_circle 可以同时触发）
    }
    let r = bootstrap_inner(&state, &handle).await;
    match r {
        // 未入网：不是错误，顶栏负责入网表单。清掉过往错误，避免「重试中」的假象。
        Ok(None) => state.set_error(None),
        Err(msg) => {
            tracing::warn!("装配失败: {msg}");
            state.set_error(Some(msg));
        }
        Ok(Some(())) => state.set_error(None),
    }
    state.boot_done();
    // M3b（spec §3 调用点 1、4）：常驻通知的开与关只认这一条判据。放在 match 与 boot_done 之后——
    // hub 槽与 last_error 都已落定，取到的才是这一轮装配的真相；启动首帧那一次由 launch 里
    // 这条 bootstrap 顺带走过（未入网算 false，不另设调用点）。
    crate::platform::set_keep_alive(
        &handle,
        crate::platform::keep_alive_desired(state.has_hub(), &state.error()),
    );
    // F-7 的复位通道：无论这次装配成功还是失败，都把**当下**的 circle 状态推给前端。
    // 缺了它，boot 时那次 `circle_status` 竞态缓存的 ready:false 就永远是 false——
    // 真机症状即「名单自己在动、圆点却是灰的、发送锁死」。放在 match 之后：error 已落定，
    // 发出去的才是这一轮 bootstrap 的真相；失败也发，让 errorCopy 能自己到达顶栏。
    emit_event(
        &handle,
        EV_CIRCLE,
        crate::commands::circle_status_of(&state).await,
    );
}

async fn bootstrap_inner(state: &AppState, handle: &AppHandle) -> Result<Option<()>, String> {
    let dir = state.dir();
    let cfg = match load_config(&dir).await {
        LoadOutcome::Missing => return Ok(None),
        LoadOutcome::Broken => {
            return Err("本机配置文件不可读，请用 osctl 重新创建或加入圈子".to_string())
        }
        LoadOutcome::Ok(c) => c,
    };
    // M4d N2：凭证已被服务端撤销（被踢 / 整圈解散）时不再拿它装配——每一条鉴权请求都必 401，
    // 装起来只是一轮白起的数据面，外加每冷启一次就重演一遍「已被移出圈子」。与 Missing 同一先例：
    // `Ok(None)` 不写 last_error，写了就招来重试环用死 token 每 15s 再撞一次。
    if cfg.revoked {
        tracing::info!("本机凭证已被服务端撤销，跳过装配（重新创建或加入圈子即可恢复）");
        return Ok(None);
    }
    // M5 Task 1：库由启动点先开（Task 6 的 launch 安装）；plane 只收注入的 Arc，绝不再开第二次。
    // 取库放在起网之前：中间态（尚无安装点）报错时没有任何已起资源要收尾。
    let store = state
        .store()
        .ok_or_else(|| "本机记录库未能打开，请先修复数据目录后重试".to_string())?;
    let osnet = start_osnet_with_uid(&cfg, HeartbeatConfig::from_env(), &state.uid())
        .await
        .map_err(|e| friendly_osnet(&e, &cfg.hostname))?;
    let plane = match SharePlane::attach_with_store(&osnet, &cfg, store.clone()).await {
        Ok(p) => p,
        Err(msg) => {
            // 已起的 osnet 必须收掉（上面那段注释）。Arc<Osnet> 在这里还没进 Hub，直接交出唯一一份。
            if let Err(e) = stop_osnet(osnet).await {
                tracing::warn!(
                    "装配失败后的数据面收尾未成功: {}",
                    friendly_osnet(&e, &cfg.hostname)
                );
            }
            return Err(msg);
        }
    };
    // 泵只拿内层 Arc（裁决 A）：engine/store/outbox 都是 Hub 字段的克隆，不是 Arc<Osnet> 的克隆。
    // store 是启动点注入的那一份（M5 Task 1）——恢复事实也在那个点报，这里不再读 plane.recovered。
    let engine = osnet.engine.clone();
    // 三个接收器**各取一份**，然后按值交给泵。`peer_events()` 每次调用返回一个新订阅者
    // （`ControlEngine::events()` 内部就是 `subscribe()`），不要再 `resubscribe` 一次；
    // `plane.inbox_rx`/`out_rx` 还要留在 SharePlane 槽里（Task 3 的 store 单源钉测依赖 plane 活着），
    // 所以那两个各 resubscribe 一次。泵按值持有自己那一份，不需要 `&mut`，也不需要第二次 resubscribe。
    let peer_rx = osnet.peer_events();
    let inbox_rx = plane.inbox_rx.resubscribe();
    let out_rx = plane.out_rx.resubscribe();

    // M5：装配成功即把圈子身份同步给局域网面（cfg 下面要 move 进 Hub，先读）。LAN 降级态 no-op。
    if let Some(lan) = state.lan() {
        lan.set_display_name(&cfg.display_name);
        // M5d：走到这里 = 盘上那份凭证未撤销（`revoked` 在装配开头就 return 了），
        // 所以 `dev-N` 此刻确实归本机，可以播给局域网对端当合并键。
        lan.set_circle_host(Some(cfg.hostname.clone()));
    }
    // M4d：被踢感知的订阅句柄必须在 cfg/osnet move 进 Hub **之前**取（I2：watch 任务只持这条
    // `watch::Receiver<bool>`，绝不持 `Arc<RosterSync>`——多捏一份 sender 就永不落、changed() 不可 Err、
    // 每次 bootstrap 堆积一个僵尸任务）。receiver-only 只是退出链的一半：另一半是
    // `ControlEngine::stop()` drop 掉 `PeerEvent` 的唯一 Sender（N1），peers 泵据此才能收 Closed、
    // 落掉它那份 `Arc<ControlEngine>` 与 `Arc<Outbox>`——这两条分别经 `source`、`RosterResolver`
    // 捏着同一个 `Arc<RosterSync>`。整条链见 `RosterSync::revoked_watch()` 的文档。
    let revoked = osnet.roster.revoked_watch();
    // 对端改名（display_name 变、host 不变）不触发 PeerEvent → peers 泵不会重发快照，界面上挂着旧名。
    // 用一条轻量 mpsc 把「roster 变了」送进 peers 泵（泵内持 engine/store，可重发全量）。
    // 本任务只持 receiver + 发送端，不持 engine/Arc<RosterSync>（N1 的僵尸链不重演）：RosterSync 落 → changed Err 即退。
    let mut roster_watch = osnet.roster.state_watch();
    let (roster_hint_tx, roster_hint_rx) = tokio::sync::mpsc::channel::<()>(4);
    tokio::spawn(async move {
        while roster_watch.changed().await.is_ok() {
            if roster_hint_tx.send(()).await.is_err() {
                break;
            }
        }
    });
    let kicked_nn = cfg.network_name.clone();
    let hub = Arc::new(Hub {
        cfg,
        osnet,
        store: store.clone(),
        outbox: plane.outbox.clone(),
    });
    // M4-4：outbox 给泵一份——PeerEvent::Online 时 wake_host，不靠 backoff 自然到期。
    let plane_outbox = plane.outbox.clone();
    // 顺序：先装 Hub（circle_status 立刻能报 ready），再交出 plane 的所有权槽，最后起泵。
    // 不 clone 局部 hub：多留一份 Arc<Hub> 引用跨过下面的 await，会让收尾的 try_unwrap 合法地失败。
    state.install_hub(hub, plane);
    spawn_pumps(handle.clone(), engine.clone(), store.clone(), plane_outbox, peer_rx, inbox_rx, out_rx, roster_hint_rx);
    // M4d：第四条泵——订阅 osnet 的鉴权 401 revoked 信号（被踢/整圈解散，spec §2.4）。与三条数据泵并列，
    // 只拿 `watch::Receiver<bool>`（I2），拆机走 teardown_plane_and_osnet（与 leave_circle 同一条路）。
    spawn_kicked_watch(handle.clone(), state.clone(), revoked, kicked_nn);
    // 首帧全量：不等第一个 PeerEvent——设备已经在线时那件事可能永远不来。
    // 用局部 engine/store（进 Hub 前就取好的内层 Arc，裁决 A 的同一批克隆）：
    // 不依赖锁状态、不引用 hub，Arc<Hub> 计数从 install 起就只有一份。
    emit_event(handle, EV_PEERS, peers_snapshot(&engine, &store).await);
    Ok(Some(()))
}

/// 事件出界的唯一口径：失败必须留痕（F-5 诊断）。`let _ =` 会吞掉 emit 的错误——
/// 「泵活着、快照对、界面不动」和「emit 从来没成功过」在日志里就分不开了。
/// 错误文案只有事件名与 emit 错误本身：payload 可能含内容，绝不进日志（spec §9）。
/// `pub(crate)`：M4h 的分享入向（`platform::deliver_intake`）也走这一发，不开第二条 emit 口径。
pub(crate) fn emit_event<S: serde::Serialize + Clone>(h: &AppHandle, name: &str, payload: S) {
    match h.emit(name, payload) {
        // F-8 诊断：出界时刻留痕（与收端 `share inbox commit` 的差就是 Rust 段延迟；
        // 与界面出现的差就是 webview/前端段延迟）。文案只有事件名——payload 绝不进日志（spec §9）。
        Ok(()) => tracing::debug!("事件出界 {name}"),
        Err(e) => tracing::warn!("事件推送失败 {name}: {e}"),
    }
}

/// 「名单 + 未读计数」的一次快照读法。泵的每一条 `peers:changed`、bootstrap 的首帧、
/// Task 5 的 `peers`/`roster_refresh`/`inbox_mark_read_by_peer` 补发，全都走这一个函数——
/// 入参是两个**内层** Arc（裁决 A：不许出现 `Arc<Hub>` 或 `Arc<Osnet>`，否则收尾 try_unwrap 失败）。
pub async fn peers_snapshot(
    engine: &Arc<osnet::ControlEngine>,
    store: &Arc<Store>,
) -> Vec<crate::dto::PeerDto> {
    let unread = store.inbox_unread_counts().await.unwrap_or_default();
    peers_dto(&engine.peers(), &unread)
}

/// 三条数据泵（第四条被踢 watch 见 `spawn_kicked_watch`）。每条都在自己的 tokio 任务里，通道 Closed 即退出——
/// `stop_osnet`/`plane.stop()` 是它们的停止信号，本文件不设 abort 句柄（那会把裁决 A 的 Arc 归属又搞复杂）。
/// `Lagged` 是 continue 不是 break：泵没人 join 也没人重启，一次 break 就是那条路永久停。
/// 代价是丢帧后**要靠重取纠正**——前端只在 boot/入网成功/重试成功时 `pull()`，界面没有按需刷新出口
/// （未读角标不受影响，它随 peers 的全量快照走）。这条残余登记在 `m2-app-acceptance.md` §5。
#[allow(clippy::too_many_arguments)]
fn spawn_pumps(
    handle: AppHandle,
    engine: Arc<osnet::ControlEngine>,
    store: Arc<Store>,
    outbox: Arc<Outbox>,
    mut peer_rx: tokio::sync::broadcast::Receiver<PeerEvent>,
    mut inbox_rx: tokio::sync::broadcast::Receiver<osshare::server::InboxNew>,
    mut out_rx: tokio::sync::broadcast::Receiver<osshare::outbox::StateEvent>,
    mut roster_hint_rx: tokio::sync::mpsc::Receiver<()>,
) {
    // peers：任一事件 → 全量快照（含未读角标）。Rtt 事件也发全量，因为它就带在同一个 tick 里。
    // M4-4：Online 事件额外 wake_host——路由恢复即冲刷，不等 backoff 自然到期（与 osctl 同构）。
    {
        let h = handle.clone();
        let e = engine.clone();
        let s = store.clone();
        let ob = outbox.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    r = peer_rx.recv() => match r {
                    Ok(ev) => {
                        if let PeerEvent::Online(host) = &ev {
                            // G5：上线事件直接冲刷该设备的行（不受 next_retry_at 约束）。
                            ob.wake_host(host);
                            // 二次冲刷（2s 后）：对端的分享面 7443 严格晚于控制面 7442 就绪。
                            // 上线事件由第一份心跳/提示帧触发，完全可能早于对端的 7443；
                            // 那一冲只会拨号失败并按退避记一次 attempts，于是「上线即补达」退化成
                            // 30s 后的自然重试。wake_host 幂等：首冲已送达时这里空转。
                            let ob2 = ob.clone();
                            let hh = host.clone();
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(2)).await;
                                ob2.wake_host(&hh);
                            });
                        }
                        if let PeerEvent::Rtt(host, ms) = &ev {
                            tracing::debug!("rtt {host} = {ms}ms");
                        }
                        emit_event(&h, EV_PEERS, peers_snapshot(&e, &s).await);
                    }
                    Err(RecvError::Lagged(_)) => {
                        // 丢的是中间态，全量快照自带真相——与 osctl 「STATE 兜底」同一口径。
                        emit_event(&h, EV_PEERS, peers_snapshot(&e, &s).await);
                    }
                    Err(RecvError::Closed) => break,
                    },
                    hint = roster_hint_rx.recv() => match hint {
                        // roster 版本变更（含对端改名）→ 重发全量快照；发送端落（teardown）→ 退出本泵。
                        Some(()) => emit_event(&h, EV_PEERS, peers_snapshot(&e, &s).await),
                        None => break,
                    },
                }
            }
        });
    }
    // inbox：新条目 → 用 store 读回整行，发出与 inbox_list 完全同形的 DTO。
    {
        let h = handle.clone();
        let s = store.clone();
        tokio::spawn(async move {
            loop {
                match inbox_rx.recv().await {
                    Ok(n) => {
                        let row = s.inbox_get(&n.id).await.ok().flatten();
                        let Some(r) = row.as_ref() else {
                            tracing::warn!("收件事件找不到行 id={}", n.id);
                            continue;
                        };
                        // M3b（spec §4）：先算一次 DTO，出界与通知共用同一份——
                        // 两处各自构造就是两张表，正文/文件名/大小永不上屏由 notify_payload 守。
                        let dto = entry(r);
                        emit_event(&h, EV_INBOX, &dto);
                        crate::platform::notify_new_message(&h, &dto);
                    }
                    Err(RecvError::Lagged(_)) => continue, // 处置与代价见本函数文档注释
                    Err(RecvError::Closed) => break,
                }
            }
        });
    }
    // outbox：逐设备状态。节流已在 outbox 里做完，这里原样转发。
    {
        let h = handle;
        tokio::spawn(async move {
            loop {
                match out_rx.recv().await {
                    Ok(e) => {
                        emit_event(&h, EV_OUTBOX, out_event(&e));
                    }
                    Err(RecvError::Lagged(_)) => continue, // 处置与代价见本函数文档注释
                    Err(RecvError::Closed) => break,
                }
            }
        });
    }
}

/// Device 事件的 unread 单点读法（F-2 的可测半区：emit 需要 AppHandle，测试给不了，
/// 泵的同一条臂就调它）。spec §7「unread 一处口径」：与 `peers_snapshot`、commands.rs 的
/// `unread()` 同一份 store 读法——真相快照挂上的角标不再被后续设备事件清零
/// （旧版合空表 = 每条事件把 unread 打回 0）。
pub async fn lan_device_dto(
    store: &Arc<Store>,
    d: &crate::lan::discovery::Device,
) -> crate::dto::LanPeerDto {
    let unread = store.inbox_unread_counts().await.unwrap_or_default();
    lan_peer_dto(d, &unread)
}

/// LAN 单流的四路出口：Device→`lan:device`（unread 现读 store，见 `lan_device_dto`）；
/// Pending/Invite→两张弹窗事件；
/// InboxRow→复用 `inbox:new`（与圈子收件同形，前端把两个面合成一条会话流）。
fn spawn_lan_pump(handle: AppHandle, mut rx: broadcast::Receiver<LanEvent>, store: Arc<Store>) {
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => match ev {
                    LanEvent::Device(d) => emit_event(&handle, EV_LAN, lan_device_dto(&store, &d).await),
                    LanEvent::Pending(p) => emit_event(&handle, EV_LAN_PENDING, pending_dto(&p)),
                    LanEvent::Invite(i) => emit_event(&handle, EV_LAN_INVITE, invite_dto(&i)),
                    LanEvent::InboxRow(r) => {
                        let dto = entry(&r);
                        emit_event(&handle, EV_INBOX, &dto);
                        crate::platform::notify_new_message(&handle, &dto);
                    }
                },
                Err(RecvError::Lagged(_)) => continue, // 快照命令（lan_peers/lan_scan）按需补真相
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// 重试环：进程活多久跑多久。`retry_needed` 是它的唯一判据（Step 1 有表）。
/// PC-3：同一条环也判 LAN 重试。`launch` 只跑一次，`LanService::start` 失败后 `lan_error`
/// 永远不清——圈子装配重试不碰 LAN。端口被占又释放掉后，那条降级人话就成了假情报，
/// 唯一出路曾是重启程序。现在每轮也判 `lan_retry_needed`：命中就再试一次 `LanService::start`，
/// 成功就装槽 + 起泵 + 同步身份 + 清 lan_error + 发 circle:changed（让前端看到降级人话消失）。
pub fn spawn_retry_loop(state: AppState, handle: AppHandle) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(RETRY_INTERVAL).await;
            let has_hub = state.has_hub();
            let err = state.error();
            if retry_needed(has_hub, &err) {
                bootstrap(state.clone(), handle.clone()).await;
            }
            // PC-3：LAN 重试与圈子重试在同一条环上各自判、各自做。两条互不阻塞：
            // LAN 起不来不拦圈子装配（spec §9）；圈子失败也不拦 LAN 重试（端口可能已释放）。
            if lan_retry_needed(state.has_lan(), &state.lan_error()) {
                relaunch_lan(state.clone(), handle.clone()).await;
            }
        }
    });
}

/// PC-3：LAN 的重试体（`launch` 那半的复刻，但不重开 Store——Store 在 `launch` 已开）。
/// 成功路径与 `launch` 完全同次序：install_lan → 起 pump → set_display_name → 清 lan_error →
/// 发 `circle:changed`（lan_error 随 CircleDto 出界，前端看到降级人话消失）。
/// 失败路径只更新 `lan_error`（同一句文案），不发 `circle:changed`——避免每 15s 在屏幕上闪一下。
/// 不发 `EV_LAN` / `EV_LAN_PENDING` / `EV_LAN_INVITE`：成功后第一帧 Device 事件会自然到，
/// 前端要主动扫的话有自己的 `lan_scan` 出口（spec §7「不设独立扫描事件」）。
async fn relaunch_lan(state: AppState, handle: AppHandle) {
    let dir = state.dir();
    let Some(store) = state.store() else {
        // Store 都没开起来，这次进程的本分就是提示圈子库打开失败，LAN 重试无意义。
        return;
    };
    match LanService::start(&dir, store.clone()).await {
        Ok(lan) => {
            state.install_lan(lan.clone());
            lan.set_device_uid(&state.uid());
            spawn_lan_pump(handle.clone(), lan.subscribe(), store.clone());
            let loaded = load_config(&dir).await;
            if let LoadOutcome::Ok(c) = &loaded {
                lan.set_display_name(&c.display_name);
            }
            // M5d：这一份 LanService 是新建的，circle_host 槽默认空——不补这一格，
            // 端口空出来之前入的圈会在局域网面上「有名字但没有合并键」。
            lan.set_circle_host(circle_host_of(&loaded));
            // 清 lan_error 必须在 install_lan 之后：has_lan 现在才翻成 true，下一次环的判据
            // 走「已装上就不动」分支；不清就每 15s 白起一份 LanService（旧的还被 Arc 持着，会撞端口）。
            state.set_lan_error(None);
            emit_event(
                &handle,
                EV_CIRCLE,
                crate::commands::circle_status_of(&state).await,
            );
        }
        Err(e) => {
            // 上游原文只进日志；出界的 lan_error 仍是那一句表驱动文案（F-4 的同一条口径）。
            tracing::warn!("局域网重试未就绪: {e}");
            state.set_lan_error(Some(LAN_NOT_READY.to_string()));
        }
    }
}

/// 拆掉 plane + osnet 的共用核心：`take_for_shutdown` 取走 hub+plane 两个槽 → plane 先停
/// （outbox→server→prune 固定次序不许调换）→ `Arc::try_unwrap(hub)` 交出唯一一份 osnet 交 `stop_osnet`。
/// 不置 shutting_down、不清 last_error、不发事件——那些是各自调用方的事（进程退出 vs 退圈/被踢各不同）。
/// try_unwrap 失败不是极窄竞态：`send_file` 的 `Job::file` 哈希阶段（百 MB 量级 ≈ 亚秒到秒级）全程持有 Arc<Hub>
/// （传输阶段不持有——泵只持内层 Arc）。后果被夹住：plane 已先停、调用方各有兜底（退出走 SHUTDOWN_TIMEOUT=3s 截断、
/// 进程随即退出由 OS 回收；退圈/被踢降级为「仍共享→停引擎」）。绝不 panic。
async fn stop_plane_and_osnet(state: &AppState) {
    let Some((plane, hub)) = state.take_for_shutdown() else { return };
    if let Some(p) = plane {
        p.stop();
    }
    match Arc::try_unwrap(hub) {
        Ok(h) => {
            if let Err(e) = stop_osnet(h.osnet).await {
                tracing::warn!("数据面收尾未成功: {}", friendly_osnet(&e, "本机"));
            }
        }
        Err(held) => {
            // 兜底：交出 Hub 里那份 osnet 的一次引用，由 stop_osnet 自己判「独占→完整 stop / 仍共享→停引擎」。
            tracing::warn!("Hub 仍被命令持有，数据面收尾降级");
            let osnet = held.osnet.clone();
            drop(held);
            if let Err(e) = stop_osnet(osnet).await {
                tracing::warn!("降级收尾未成功: {}", friendly_osnet(&e, "本机"));
            }
        }
    }
}

/// 退圈 / 被踢共用的完整收尾（spec §2.4、§7）：拆 plane + osnet → 清 last_error →
/// 撤常驻通知（与 leave_circle 原那条同：M3b spec §3 调用点）→ 发 `circle:changed`（顶栏回到未入网态）。
/// `leave_circle`（自退）与 `spawn_kicked_watch`（被踢）都调它——两处各自拆一遍就是两份必然漂移的收尾次序。
/// 与 `shutdown` 的唯一区别：这里**不**置 shutting_down——退圈/被踢后用户可重新入网，装配门必须留着。
pub async fn teardown_plane_and_osnet(state: &AppState, handle: &AppHandle) {
    stop_plane_and_osnet(state).await;
    // M5d：退圈/被踢必须撤回那一格——凭证留在盘上（`mark_revoked` 只标记不删），
    // 若 LAN 面继续播旧 `dev-N`，对端会把这台已出圈的机器并到一个它不再占用的序号上。
    if let Some(lan) = state.lan() {
        lan.set_circle_host(None);
    }
    state.set_error(None);
    crate::platform::set_keep_alive(handle, false);
    emit_event(handle, EV_CIRCLE, crate::commands::circle_status_of(state).await);
}

/// M4d 第四条泵：订阅 osnet 的鉴权 401 `revoked` 信号感知「本机被移出圈子 / 整圈已解散」（spec §2.4、C1）。
/// 感知不到的根因（终审 C1）：鉴权就长在 devices 行上，kick 硬删 victim 行后其 token 任何后续 API 都 401，
/// `poll_once` 的 `error_for_status` 把 401 折成 Err、名单 watch 只在成功路写——「self 从名单消失」那一帧物理取不到。
/// 改判：以 osnet 在 poll/seen 撞 401 时置位的 `revoked` 为权威信号，不靠踢人方在线、也不靠那一帧。
/// **只持 `watch::Receiver<bool>`，绝不持 `Arc<RosterSync>`**（I2）。干净退出还要 N1 那一半：
/// `ControlEngine::stop()` drop 掉 `PeerEvent` 的唯一 Sender → peers 泵收 Closed 退出 → 落掉
/// `Arc<ControlEngine>`（经 `source`）与 `Arc<Outbox>`（经 `RosterResolver`）捏着的 `Arc<RosterSync>`
/// → 本 channel 的 sender 落 → `changed()` 返 Err → 任务收摊，不留僵尸。
/// 命中即发 `EV_KICKED`（专用通道，不污染重试环）再走 `teardown_plane_and_osnet`（与 leave_circle 同一条拆解路），
/// 然后 `return`——圈子拆了再订阅无意义，重新入网由 bootstrap 再起一条新 watch。
fn spawn_kicked_watch(
    handle: AppHandle,
    state: AppState,
    mut revoked: watch::Receiver<bool>,
    nn: String,
) {
    tokio::spawn(async move {
        loop {
            // 初值 false（新 channel），不会在装配瞬间误触发。
            if *revoked.borrow_and_update() {
                // N3：先把「盘上还认不认这份凭证」读一遍，再决定说不说「你被移出了圈子」。
                // 主动退圈同样制造 401：`leave_circle` 先打 DELETE（服务端删行 + 本地删文件），
                // 拆机之前那一轮 roster poll 若正好命中，撞的就是自己造成的 401。
                // 那一格此刻读出来是 Missing，于是这条误报被**构造**掉——把自愿说成受害是方向性错误。
                if circle_joined(&load_config(&state.dir()).await) {
                    // M4d N2：先把盘上那份凭证标成「服务端已撤销」，再拆机、再发事件。次序是功能的一部分：
                    // `teardown_plane_and_osnet` 收尾发的 `circle:changed` 里 `joined` 现读盘上（circle_joined），
                    // 标记若放在后面，前端收到的仍是 `joined:true` + `ready:false`——顶栏卡在「已入圈 + 连接中…」、
                    // 入圈表单被藏掉，而唯一出路「退出圈子」必然 401（本机 token 已无效），界面不可恢复。
                    // 只标记不删盘（osshare::config 的注释说明了为什么：401 也可能来自服务端库被误清后还原）。
                    if let Err(e) = osshare::config::mark_revoked(&state.dir()).await {
                        tracing::warn!("被踢后标记本机凭证失败: {e}");
                    }
                    emit_event(&handle, EV_KICKED, &nn);
                } else {
                    tracing::info!("鉴权 401 但本机凭证已不在盘上：这是主动退圈自致的 401，不发被踢横幅");
                }
                teardown_plane_and_osnet(&state, &handle).await;
                return;
            }
            // sender 被 drop（osnet 已停 = 退圈/退出/被踢收尾）＝正常收摊；错误只在关停时出现，不 panic。
            if revoked.changed().await.is_err() {
                break;
            }
        }
    });
}

/// `RunEvent::Exit` 的收尾。**次序不许调换**：plane（outbox→server→prune）先，数据面后
/// （两者都进 `stop_plane_and_osnet`，退圈/被踢共用同一拆解）。
/// 调用方负责不在 runtime 上下文里等它（裁决 B 的独立线程 + `recv_timeout`）。
pub async fn shutdown(state: AppState) {
    // 收尾一旦开跑，重试环/命令再进的 bootstrap 必须永久关门，否则会在 3s 窗口里把数据面重新装配起来。
    // 必须是第一条语句：早退（无事可做）同样算收尾开跑。
    state.begin_shutdown();
    // M5 退出告别：广播 Bye（try_send 同步，不占 3s 兜底的额度）。
    // 放在拆解早退**之前**：launch 次序里 LAN 先于圈子装配，
    // 「LAN 起来了但没入圈」的中间态从没装过 Hub——照样该说再见。
    if let Some(lan) = state.lan() {
        lan.bye();
    }
    stop_plane_and_osnet(&state).await;
}

/// 收尾 spawn 线程的两种结局：预算内完成 vs 超时后 join 等。
/// `SlowCompleted` 不是错误——`run_return` 返回前只要 join 拿了，runtime 销毁次序就稳；
/// 进程退出的总时长会多出 spawn 线程未跑完的那段时间，不报错。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownOutcome {
    WithinTimeout,
    SlowCompleted,
}

/// §7.3(i) BACK→SIGABRT：`run_return` 返回前必须 join 完收尾 spawn 线程。
/// `__cxa_finalize` 跑静态析构时 spawn 线程的 tokio runtime 还活着 ⇒ 并发销毁 ⇒
/// `pthread_mutex_lock on a destroyed mutex` ⇒ SIGABRT。
/// spawn 的 JoinHandle 不许丢：超时只走 `warn!`，仍 `handle.join()` 阻塞至线程退出。
///
/// join 的 Result **不许 unwrap**：spawn 线程 panic 时 join 返回 Err(payload)，
/// 在进程退出路径上再 panic 会 abort——原本要修的 SIGABRT 就这么回来。
/// `let _ =` 吞 Result 但记 `tracing::error!`：操作员看得见 spawn 线程崩了，主线程不跟着崩。
///
/// 主线程在 `Exit` 回调里阻塞的代价是「进程退出多等几秒」，远低于「进程崩溃」的代价。
/// 这是对裁决 B「主线程只等 3s」的修订：3s 是给用户体感一个「不会卡死」的承诺，
/// 但超时**不**意味着丢掉 spawn 线程，而是记一笔后再等它收尾。
pub fn spawn_blocking_shutdown<F>(shutdown: F, timeout: Duration) -> ShutdownOutcome
where
    F: FnOnce() + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let handle = std::thread::spawn(move || {
        shutdown();
        let _ = tx.send(());
    });
    match rx.recv_timeout(timeout) {
        Ok(()) => ShutdownOutcome::WithinTimeout,
        Err(_) => {
            tracing::warn!("收尾超过 {:?}，等待 spawn 线程完成后再退出", timeout);
            // 不 unwrap：spawn 线程 panic 时 join 返回 Err，在退出路径上再 panic 会 abort，
            // 把刚修好的 SIGABRT 又请回来。记 error 让操作员看得见，主线程继续走收尾。
            if let Err(p) = handle.join() {
                tracing::error!("收尾 spawn 线程 panic: {:?}", p);
            }
            ShutdownOutcome::SlowCompleted
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osshare::config::SavedConfig;
    use std::path::PathBuf;

    fn dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("oschat-sup-{}-{tag}", std::process::id()));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn cfg(code: Option<&str>) -> SavedConfig {
        SavedConfig {
            network_name: "oschat-aaaa1111".into(),
            secret: "AAAAAAAAAAAAAAAAAAAA".into(),
            hostname: "dev-1".into(),
            virtual_ipv4: "10.77.0.2".into(),
            display_name: "MBA".into(),
            platform: std::env::consts::OS.into(),
            device_token: "tok".into(),
            intro_url: "https://intro.example".into(),
            bootstrap_peers: vec![],
            current_code: code.map(str::to_string),
            revoked: false,
        }
    }

    /// 三种 load 结局必须是三种语义：没文件=没入网（不是错误）、坏文件=错误、好文件=凭证。
    #[tokio::test]
    async fn load_config_separates_missing_from_broken() {
        let d = dir("load-missing");
        assert!(matches!(load_config(&d).await, LoadOutcome::Missing));

        // 坏文件用「类型不对」构造：secret 是 String，写成整数必定反序列化失败，
        // 而非法 TOML 语法也可能被宽松解析成别的错误形态——语义要钉死在 Broken 一格。
        std::fs::write(d.join("oschat.toml"), "secret = 123\n").unwrap();
        assert!(matches!(load_config(&d).await, LoadOutcome::Broken), "坏配置必须是 Broken，不是 Missing");

        cfg(None).save(&d).await.unwrap();
        match load_config(&d).await {
            LoadOutcome::Ok(c) => assert_eq!(c.hostname, "dev-1"),
            other => panic!("好配置应读出，实际 {other:?}"),
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// 重试环的判据表：没有「已在飞」之外的任何隐式条件。
    #[test]
    fn retry_needed_table() {
        assert!(!retry_needed(true, &None), "已就绪：不重试");
        assert!(!retry_needed(true, &Some("x".into())), "已就绪但有过往错误：不重试");
        assert!(!retry_needed(false, &None), "未入网：等用户操作，不空转打网络");
        assert!(retry_needed(false, &Some("x".into())), "入网了但装配失败：到点重试");
    }

    /// M5d：`chost` 的读法表。给局域网面播的那一格必须和 `joined` **同一个口径**：
    /// 盘上有文件不等于「还在圈里」——已撤销的凭证一旦播出去，对端会把这台机器合并到一个
    /// 它早已不再占用的 `dev-N` 上（服务端重建库后序号还能复用），并错的代价比不并大。
    #[test]
    fn circle_host_of_table() {
        assert_eq!(circle_host_of(&LoadOutcome::Missing), None);
        assert_eq!(circle_host_of(&LoadOutcome::Broken), None);
        assert_eq!(
            circle_host_of(&LoadOutcome::Ok(cfg(None))),
            Some("dev-1".to_string()),
            "在圈里才播自己的圈子主机名"
        );
        assert_eq!(
            circle_host_of(&LoadOutcome::Ok(SavedConfig {
                revoked: true,
                ..cfg(None)
            })),
            None,
            "已撤销的凭证不许播——口径必须与 circle_joined 一致"
        );
        assert_eq!(
            circle_joined(&LoadOutcome::Ok(cfg(None))),
            circle_host_of(&LoadOutcome::Ok(cfg(None))).is_some(),
            "joined 与 chost 两个口径不许分叉"
        );
    }

    /// M4d N2：`joined` 的读法表。盘上有文件 ≠ 入网——被踢后那份凭证是**故意留着**的
    /// （mark_revoked 只标记不删），它必须读成未入网，否则顶栏卡在「已入圈 + 连接中…」。
    #[test]
    fn circle_joined_table() {
        assert!(!circle_joined(&LoadOutcome::Missing), "没文件＝没入网");
        assert!(!circle_joined(&LoadOutcome::Broken), "坏文件按未入网给出口");
        assert!(circle_joined(&LoadOutcome::Ok(cfg(None))), "好配置且未撤销才算入网");
        assert!(
            !circle_joined(&LoadOutcome::Ok(SavedConfig {
                revoked: true,
                ..cfg(None)
            })),
            "已撤销的配置必须读成未入网"
        );
    }

    /// PC-3：LAN 重试判据表。`launch` 只跑一次，`LanService::start` 失败后 lan_error 永远不会被清——
    /// 圈子装配重试环不碰 LAN。一个端口被占、另一个 app 释放掉它，那条降级人话就成了假情报，
    /// 唯一出路是重启程序。重试环每轮再试一次 LAN：只在「还没装上」且「有过往 LAN 错误」时触发，
    /// 已装上就绝不碰（不能把活着的 LanService 替换掉）。
    #[test]
    fn lan_retry_needed_table() {
        assert!(!lan_retry_needed(true, &None), "已装上 LAN：不动它");
        assert!(!lan_retry_needed(true, &Some("x".into())), "已装上但有过往错误：仍不动——错误是陈年的，重装会拆活体");
        assert!(!lan_retry_needed(false, &None), "没装上但也没过往错误：launch 还没跑过或这次启动没失败过，不空转");
        assert!(lan_retry_needed(false, &Some("x".into())), "没装上且上次失败了：到点重试，端口可能已释放");
    }

    /// F-5：`handle.emit` 对事件名有字符白名单（字母数字与 `-` `/` `:` `_`，tauri 2.12
    /// `event::event_name::is_event_name_valid`——它是 pub(crate)，调不到，这里以同一谓词做字符串门）。
    /// 此前四个事件名全带 `#`：泵活着、快照也对，但每一条 emit 都在 Rust 侧静默失败——
    /// Chrome 替身直接调 handler，从不经过 Tauri 事件层，所以门从来没人验过。
    #[test]
    fn event_names_are_emittable_by_tauri() {
        let emittable = |name: &str| {
            name.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/' | ':' | '_'))
        };
        for name in [
            EV_PEERS,
            EV_INBOX,
            EV_OUTBOX,
            EV_RECOVERED,
            EV_CIRCLE,
            EV_LAN,
            EV_LAN_PENDING,
            EV_LAN_INVITE,
            EV_KICKED,
        ] {
            assert!(emittable(name), "事件名 {name} 会被 Tauri 拒收（IllegalEventName）");
        }
    }

    /// F-2 门（spec §7「unread 一处口径」）：Device 事件的 unread 必须由泵从同一份 store 的
    /// `inbox_unread_counts` 现读——该 hostname 有收件行时，设备帧就带 unread>0；
    /// 真相快照（lan_scan/lan_peers）刚挂上的角标绝不被下一帧设备事件清零。
    #[tokio::test]
    async fn lan_device_dto_carries_real_inbox_unread() {
        let d = dir("lan-unread");
        let osshare::store::Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let row = osshare::store::InboxRow {
            id: "lt-1".into(),
            kind: "text".into(),
            from_hostname: "lan-1".into(),
            from_display: "One".into(),
            meta_json: r#"{"kind":"text","body":"hi"}"#.into(),
            blob_path: None,
            size: 2,
            received_at: osshare::store::now_ms(),
            read: false,
            deleted: false,
        };
        store.inbox_insert(&row).await.unwrap();
        let dev = |h: &str| crate::lan::discovery::Device {
            hostname: h.into(),
            display_name: h.into(),
            ip: "10.0.0.5".into(),
            tcp: 7445,
            online: true,
            friend: false,
            last_seen_round: 0,
            circle_host: None,
            device_uid: None,
        };
        assert_eq!(lan_device_dto(&store, &dev("lan-1")).await.unread, 1, "有未读行即带真值");
        assert_eq!(lan_device_dto(&store, &dev("lan-2")).await.unread, 0, "挂不到就是 0");
        std::fs::remove_dir_all(&d).ok();
    }

    /// 重试环不许并发：booting 旗标是 swap 而不是 load+store。
    #[test]
    fn booting_flag_is_single_flight() {
        let d = dir("booting");
        let s = AppState::new(d.clone());
        assert!(s.mark_booting(), "首次必须拿到许可");
        assert!(!s.mark_booting(), "在飞期间第二次必须被拒");
        s.boot_done();
        assert!(s.mark_booting(), "释放后必须可以再试");
        std::fs::remove_dir_all(&d).ok();
    }

    /// 收尾必须是「取走」而不是「读一下」：读会把 Arc<Hub> 留在状态里，try_unwrap 永远失败。
    #[test]
    fn take_for_shutdown_removes_both_handles() {
        let d = dir("shutdown");
        let s = AppState::new(d.clone());
        assert!(s.take_for_shutdown().is_none(), "空状态收尾不得 panic");
        assert!(!s.has_hub());
        std::fs::remove_dir_all(&d).ok();
    }

    /// 收尾一旦开跑，bootstrap 的门必须永久关闭——空状态上真调生产的 `shutdown`
    /// （它无事可做会早退），早退也挡不住旗标落闸。断的全是真生产行为，无 mock。
    #[tokio::test]
    async fn shutdown_closes_the_bootstrap_gate_permanently() {
        let d = dir("gate");
        let s = AppState::new(d.clone());
        assert!(!s.is_shutting_down(), "新建状态不得处于收尾态");
        shutdown(s.clone()).await;
        assert!(s.is_shutting_down(), "收尾开跑后 bootstrap 的门必须永久关闭");
        std::fs::remove_dir_all(&d).ok();
    }

    /// §7.3(i) BACK→SIGABRT：收尾 spawn 的线程不许被丢弃 JoinHandle。
    /// 原先那处 `std::thread::spawn`（现读 `lib.rs:373-380`）直接把 JoinHandle 扔在地上，主线程 `recv_timeout`
    /// 超时即返回；run_return 接着返回 → `__cxa_finalize` 跑静态析构，而 spawn 线程的 tokio
    /// runtime 还活着，并发销毁 → `pthread_mutex_lock on a destroyed mutex` → SIGABRT。
    /// 修复的契约：即便超时，调用方返回前必须 join 完 spawn 线程——这样新生的 runtime 与
    /// 静态析构次序被钉死，不会并发销毁。
    ///
    /// 这条钉的是「即使 timeout 触发，spawn 线程仍要先完成再返回」——所以 mock 让 shutdown
    /// 睡 2×timeout 再递增计数；若丢 JoinHandle，返回时计数还是 0。
    #[test]
    fn blocking_shutdown_waits_for_thread_even_when_timeout_fires() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let done = Arc::new(AtomicUsize::new(0));
        let done_clone = done.clone();
        let timeout = Duration::from_millis(50);
        let shutdown_fn = move || {
            std::thread::sleep(timeout * 2);
            done_clone.fetch_add(1, Ordering::SeqCst);
        };

        let outcome = spawn_blocking_shutdown(shutdown_fn, timeout);
        assert_eq!(
            done.load(Ordering::SeqCst),
            1,
            "超时后仍须 join 完 spawn 线程再返回"
        );
        assert_eq!(
            outcome,
            ShutdownOutcome::SlowCompleted,
            "超时即算 SlowCompleted"
        );
    }

    /// 对照组：shutdown 在预算内完成时返回 WithinTimeout，且线程的副作用照样落到调用方身上。
    #[test]
    fn blocking_shutdown_returns_within_timeout_when_fast() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let done = Arc::new(AtomicUsize::new(0));
        let done_clone = done.clone();
        let timeout = Duration::from_millis(200);
        let shutdown_fn = move || {
            done_clone.fetch_add(1, Ordering::SeqCst);
        };

        let outcome = spawn_blocking_shutdown(shutdown_fn, timeout);
        assert_eq!(done.load(Ordering::SeqCst), 1, "spawn 线程必须真的跑过");
        assert_eq!(
            outcome,
            ShutdownOutcome::WithinTimeout,
            "预算内完成 = WithinTimeout"
        );
    }

    /// PC-8：spawn 线程 panic 不许把 panic 带到调用方——在 Exit 回调里再 panic 会 abort，
    /// 把 §7.3(i) 刚修的 SIGABRT 又请回来。join 返回 Err(payload) 时吞掉、记 error!，
    /// 仍返回 SlowCompleted。钉的是「调用方不 panic」这条契约。
    ///
    /// 实现面：`let _ = handle.join()` 已经吞 Err 不传播 panic；PC-8 把吞换成 `if let Err(p) =
    /// handle.join() { tracing::error!(...) }`，行为不变（仍不 panic），但操作员看得见 spawn
    /// 线程崩过。这条测的是契约本身——不是新行为，是钉死它别回退到 `unwrap()` 那一版。
    #[test]
    fn blocking_shutdown_does_not_propagate_panic_from_spawn_thread() {
        let timeout = Duration::from_millis(50);
        let shutdown_fn = move || {
            panic!("收尾 spawn 线程故意崩，看调用方会不会跟着崩");
        };

        // 用 catch_unwind 包外层：spawn_blocking_shutdown 本身不许 panic。
        // 若哪天有人「按老文档 join().unwrap()」改回去，这条会红——unwrap 会把 panic 传播出来。
        let outcome = std::panic::catch_unwind(|| {
            spawn_blocking_shutdown(shutdown_fn, timeout)
        });
        assert!(
            outcome.is_ok(),
            "spawn 线程 panic 不许传播到调用方：catch_unwind 拿到 Err 说明 spawn_blocking_shutdown 自己 panic 了"
        );
        assert_eq!(
            outcome.unwrap(),
            ShutdownOutcome::SlowCompleted,
            "panic 仍算 SlowCompleted（超时后 join 拿到 Err）"
        );
    }
}
