//! ControlEngine：控制面心跳/重连/事件/ping——M0 条件 (b) 的答卷。
//!
//! 实现规约（M0 教训级）：
//! - 写半不得跨 .await 持 std Mutex。每条出向拨号链路用 per-peer `mpsc<Msg>` +
//!   独占 `BoxedWrite` 的专用 writer 任务序列化；tick/staleness/ping/hint 全部走通道 try_send。
//! - 没有任何「等流自己报错」路径：所有帧写出裹 `timeout(write_timeout, encode)`；
//!   读环以 tick 驱动 staleness / writer 死亡信号为界，dial 以 dial_timeout 为界。
//! - Offline 判定纯 tick 驱动（`elapsed > tick*miss_limit`），不依赖 EOF/流错误到达——
//!   dataplane 上游无 Drop-close，静默断流永远不会有 FIN（tests/dataplane.rs:55-66）。
//! - A9：读半由 decode 持有直到返回（EOF/err/stale/writer 死），写半由 writer 持有
//!   直到冲送完队列（含 Bye）或写失败——控制面从不调用 `shutdown()`，规避 60s FIN 卡死。

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use osshare_proto::{decode, encode, KnownMsg, Msg, PROTO_VERSION};
use rand::Rng;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::error::OsnetError;
use crate::transport::{BoxedRead, BoxedWrite, Transport};

/// 心跳参数。生产默认 = Global Constraints 钉死值；测试经 from_env 快参数化。
#[derive(Clone, Debug)]
pub struct HeartbeatConfig {
    pub tick: Duration,
    pub miss_limit: u32,
    pub write_timeout: Duration,
    pub dial_timeout: Duration,
    pub backoff: Vec<Duration>,
}

impl Default for HeartbeatConfig {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(5),
            miss_limit: 3,
            write_timeout: Duration::from_secs(2),
            dial_timeout: Duration::from_secs(5),
            backoff: vec![1, 2, 4, 8, 16, 30]
                .into_iter()
                .map(Duration::from_secs)
                .collect(),
        }
    }
}

impl HeartbeatConfig {
    /// 仅 `OSNET_HB_TICK_MS` 可覆盖 tick（测试/开发用），其余保持默认。
    pub fn from_env() -> Self {
        let mut c = Self::default();
        if let Ok(ms) = std::env::var("OSNET_HB_TICK_MS") {
            if let Ok(ms) = ms.parse::<u64>() {
                c.tick = Duration::from_millis(ms);
            }
        }
        c
    }

    fn stale_limit(&self) -> Duration {
        self.tick * self.miss_limit
    }

    fn backoff_at(&self, i: usize) -> Duration {
        if self.backoff.is_empty() {
            return Duration::from_millis(250);
        }
        self.backoff[i.min(self.backoff.len() - 1)]
    }
}

/// 本地身份（hostname/display_name 两项）。derive 面：`Clone`（装配层 `ShareClient` 与 `Outbox`
/// 都要它，见 osshare::plane）、`Debug + PartialEq`（`share_local_info ≡ net_parts().local` 的钉测用）。
#[derive(Clone, Debug, PartialEq)]
pub struct LocalInfo {
    pub hostname: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeerState {
    pub hostname: String,
    pub display_name: String,
    pub app_online: bool,
    pub rtt_ms: Option<u64>,
    pub last_error: Option<String>,
    pub device_uid: Option<String>,
}

#[derive(Clone, Debug)]
pub enum PeerEvent {
    Online(String),
    Offline(String),
    Rtt(String, u64),
    /// 一条链路被从 `links` 里摘掉（失联且已不在名单）。必须出界：快照取法是
    /// 「名单 ∪ links.keys()」，摘除让 `peers()` 收缩，而消费者只在**收到事件时**才重取快照——
    /// 不发事件，界面上那颗灰节点就永远留着（M4d 真机轮 U86 实测 81s 后仍在）。
    Removed(String),
    /// 对端改名（经 Identity 直连帧）：名字变了，重发快照即可（前端据此刷新标签）。
    Renamed(String),
}

/// 引擎的名单/地址源：真实现为 roster（OverlayPeerSource，虚IP:CTRL_PORT），
/// 测试注入内存表——解耦 ControlEngine 与 intro-svc HTTP。
pub trait PeerSource: Send + Sync + 'static {
    fn peers(&self) -> Vec<(String, SocketAddr)>;
    fn display_name(&self, hostname: &str) -> Option<String>;
    /// 设备唯一码（跨平面合并键）；缺省 None = 该源不提供。
    fn device_uid(&self, _hostname: &str) -> Option<String> {
        None
    }
    fn watch(&self) -> watch::Receiver<(u64, Vec<(String, SocketAddr)>)>;
    /// RosterHint 到达 → 请求即时刷新（roster 侧 = poll_now，内存源 = no-op）。
    fn refresh(&self) {}
    /// 随宿主停机回收常驻任务（`OverlayPeerSource` 用它 abort 名单转发任务）。默认：无任务可收。
    fn stop(&self) {}
}

/// 一次拨号尝试的写侧句柄：Arc 身份比对，防旧 writer 误摘新链路。
struct Attempt {
    tx: mpsc::Sender<Msg>,
}

struct LinkState {
    last_alive: Option<Instant>,
    /// 事件去重位：状态翻转才发（入向帧 touch 置 Online，staleness/Bye 置 Offline）。
    online: bool,
    attempt: Option<Arc<Attempt>>,
    writer: Option<JoinHandle<()>>,
    rtt_ms: Option<u64>,
    /// Hello 上报名优先于 source 名单名。
    display: Option<String>,
    last_error: Option<String>,
}

impl LinkState {
    fn new() -> Self {
        Self {
            last_alive: None,
            online: false,
            attempt: None,
            writer: None,
            rtt_ms: None,
            display: None,
            last_error: None,
        }
    }
}

const WRITE_CHANNEL_CAP: usize = 64;
const EVENT_BROADCAST_CAP: usize = 64;

pub struct ControlEngine {
    local: LocalInfo,
    /// 本机显示名（可被改名更新；Hello 与 Identity 播报都取这一份）。
    local_display: Mutex<String>,
    hb: HeartbeatConfig,
    transport: Arc<dyn Transport>,
    source: Arc<dyn PeerSource>,
    port: u16,
    links: Mutex<HashMap<String, LinkState>>,
    /// supervisor 去重表。
    peer_tasks: Mutex<HashSet<String>>,
    /// 曾在名单里出现过的主机。名单是成员资格的唯一权威（intro-svc 的 roster SQL 不按
    /// `last_seen_at` 过滤，缺席＝不在这个圈里，不是「这一阵安静」），但**缺席本身分两种**：
    /// 「这个人的行被收回了」（退圈/被踢）与「我还没拉到它的行」（对端先拨我，spec §8.1）。
    /// 前者要摘链路、后者要留链路——`listed` 就是区分这两者的那一位。单调累积、从不回收：
    /// 重新入圈的主机本来就会由名单一路再露出来，留着旧记录只会让摘除更快生效，不会误伤。
    listed: Mutex<HashSet<String>>,
    /// `Option` 是刻意的：tokio 1.53.2 的 broadcast **没有** `Sender::close()`——`close_channel()`
    /// 是私有的，只在最后一个强引用 Sender drop 时才调（`Receiver::is_closed()` 的判据就是 `num_tx == 0`）。
    /// 而 `stop()` 只有 `&self`，动不了非锁字段。于是「让每个订阅者拿到 `Closed`」的唯一写法是
    /// 把这份**唯一**的 Sender 在 stop 里 drop 掉；订阅者不 drop 通道就永远活着。
    /// 不这么做的后果不是洁癖：app 的 peers 泵按值持 `Arc<ControlEngine>` 等在 `recv()` 上，
    /// 泵不退出 → engine → `source` → `RosterSync` → `revoked` 的 `watch::Sender` 全跟着活，
    /// 被踢 watch 的 `changed()` 永不返 Err，每轮退圈/重入圈堆一条僵尸任务（M4d 复评 N1；
    /// `lib.rs` 的名单转发任务是同一条自指环，当年的修法也是「每条退出路径显式收口」）。
    events: Mutex<Option<broadcast::Sender<PeerEvent>>>,
    /// seq →（发起链路 hostname, t0）。Pong 到达算 RTT。
    pending: Mutex<HashMap<u64, (String, Instant)>>,
    api_pings: Mutex<HashMap<u64, oneshot::Sender<u64>>>,
    seq: AtomicU64,
    stopped: AtomicBool,
    shutdown: Mutex<Vec<JoinHandle<()>>>,
}

impl ControlEngine {
    pub fn new(
        transport: Arc<dyn Transport>,
        source: Arc<dyn PeerSource>,
        local: LocalInfo,
        hb: HeartbeatConfig,
        port: u16,
    ) -> Arc<Self> {
        let (events, _rx) = broadcast::channel(EVENT_BROADCAST_CAP);
        let local_display = Mutex::new(local.display_name.clone());
        Arc::new(Self {
            local,
            local_display,
            hb,
            transport,
            source,
            port,
            links: Mutex::new(HashMap::new()),
            peer_tasks: Mutex::new(HashSet::new()),
            listed: Mutex::new(HashSet::new()),
            events: Mutex::new(Some(events)),
            pending: Mutex::new(HashMap::new()),
            api_pings: Mutex::new(HashMap::new()),
            seq: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
            shutdown: Mutex::new(Vec::new()),
        })
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn push(&self, h: JoinHandle<()>) {
        self.shutdown.lock().unwrap_or_else(|e| e.into_inner()).push(h);
    }

    fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::Relaxed)
    }

    /// 发一条 `PeerEvent`。关停后（Sender 已被 `stop()` drop）静默丢弃——引擎已死，
    /// 不该再有事件出界；调用方全是 best-effort，与原 `let _ = self.events.send(..)` 同语义。
    fn emit(&self, ev: PeerEvent) {
        let l = self.events.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = l.as_ref() {
            let _ = tx.send(ev);
        }
    }

    /// 起四类常驻任务：accept、出向名单跟踪、tick 发送、staleness 检查。
    pub fn start(self: &Arc<Self>) {
        {
            // accept 侧：bind 失败（端口未就绪/被占）按 backoff 重建监听。
            let s = self.clone();
            self.push(tokio::spawn(async move {
                let mut backoff_i = 0usize;
                loop {
                    if s.stopped() {
                        break;
                    }
                    match s.transport.bind(s.port, s.hb.dial_timeout).await {
                        Ok(mut listener) => {
                            backoff_i = 0;
                            loop {
                                if s.stopped() {
                                    break;
                                }
                                match listener.accept().await {
                                    Ok((r, w)) => {
                                        let s2 = s.clone();
                                        let h = tokio::spawn(async move {
                                            s2.handle_accepted(r, w).await;
                                        });
                                        s.push(h);
                                    }
                                    Err(e) => {
                                        tracing::debug!("control accept: {e}");
                                        break; // listener 失效 → 外层重建
                                    }
                                }
                            }
                        }
                        Err(e) => tracing::warn!("control bind {} failed: {e}", s.port),
                    }
                    if s.stopped() {
                        break;
                    }
                    tokio::time::sleep(jitter(s.hb.backoff_at(backoff_i))).await;
                    backoff_i += 1;
                }
            }));
        }
        {
            // 出向：watch 名单里每个 peer 起 supervisor（peer_tasks 去重）。
            let s = self.clone();
            self.push(tokio::spawn(async move {
                let mut rx = s.source.watch();
                loop {
                    let peers = {
                        let st = rx.borrow_and_update();
                        st.1.clone()
                    };
                    {
                        // 先把名单记进 `listed` 再拨号：名单收回（② 类摘除）的判据全靠这一位。
                        let mut listed = s.listed.lock().unwrap_or_else(|e| e.into_inner());
                        for (host, _addr) in &peers {
                            listed.insert(host.clone());
                        }
                    }
                    for (host, _addr) in peers {
                        if host != s.local.hostname {
                            s.ensure_supervisor(host);
                        }
                    }
                    if rx.changed().await.is_err() {
                        break;
                    }
                }
            }));
        }
        {
            // staleness 检查器：每 tick/2 扫 last_alive，超时翻转 → Offline 事件。
            // 这是离线判定的唯一来源——不依赖任何流错误到达（M0 条件 b）。
            let s = self.clone();
            self.push(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(s.hb.tick / 2).await;
                    s.check_staleness();
                }
            }));
        }
        {
            // tick 发送器：pinger 侧对每条活链路每 tick 发一个 Ping。
            let s = self.clone();
            self.push(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(s.hb.tick).await;
                    s.tick_pings();
                }
            }));
        }
    }

    fn is_pinger(&self, peer: &str) -> bool {
        // 设计 §4.4：字典序小者为 pinger，单侧发起心跳；双侧仍互发 Hello。
        self.local.hostname.as_str() < peer
    }

    fn ensure_supervisor(self: &Arc<Self>, hostname: String) {
        {
            let mut pt = self.peer_tasks.lock().unwrap_or_else(|e| e.into_inner());
            if pt.contains(&hostname) {
                return;
            }
            pt.insert(hostname.clone());
        }
        let s = self.clone();
        self.push(tokio::spawn(async move {
            s.supervisor(&hostname).await;
            // 名单移除后退出，允许将来重新入网时再建。
            s.peer_tasks.lock().unwrap_or_else(|e| e.into_inner()).remove(&hostname);
        }));
    }

    async fn supervisor(self: &Arc<Self>, hostname: &str) {
        let mut backoff_i = 0usize;
        loop {
            if self.stopped() {
                break;
            }
            let addr = match self.source_lookup(hostname) {
                Some(a) => a,
                None => break, // 名单移除
            };
            match self.transport.dial(addr, self.hb.dial_timeout).await {
                Ok((r, w)) => {
                    backoff_i = 0;
                    self.run_attempt(hostname, r, w).await;
                }
                Err(e) => {
                    // dial 以 dial_timeout 为界；失败仅记错，重拨走 backoff。
                    tracing::debug!("dial {hostname}: {e}");
                    self.set_last_error(hostname, &e.to_string());
                }
            }
            if self.stopped() {
                break;
            }
            tokio::time::sleep(jitter(self.hb.backoff_at(backoff_i))).await;
            backoff_i += 1;
        }
    }

    /// 一次拨号尝试的完整生命周期：Hello 入队 → 读环（decode 半持 r 直到返回，A9）→
    /// 摘除本尝试的写侧。任何等待均有界：写 timeout(write_timeout)，读受 staleness/writer 死亡约束。
    async fn run_attempt(self: &Arc<Self>, hostname: &str, mut r: BoxedRead, w: BoxedWrite) {
        let (tx, rx) = mpsc::channel(WRITE_CHANNEL_CAP);
        let attempt = Arc::new(Attempt {
            tx: tx.clone(),
        });
        let (death_tx, mut death_rx) = oneshot::channel::<()>();
        // _kill_tx：仅靠作用域结束时 drop 通知 writer 退出（先冲后方 Bye/队列），不能被提前使用。
        let (_kill_tx, kill_rx) = oneshot::channel::<()>();
        // 写半交给独占 writer 任务；kill_tx 随本函数作用域结束而落，writer 即退。
        let writer = {
            let s = self.clone();
            let host = hostname.to_string();
            let att = attempt.clone();
            tokio::spawn(async move {
                s.write_loop(host, w, rx, att, kill_rx, death_tx).await;
            })
        };
        self.attach(hostname, attempt.clone(), writer);
        let hello = Msg::Known(KnownMsg::Hello {
            proto: PROTO_VERSION,
            hostname: self.local.hostname.clone(),
            display_name: self.local_disp(),
        });
        if tx.try_send(hello).is_err() {
            self.set_last_error(hostname, "writer channel closed");
            self.detach(hostname, &attempt);
            return;
        }
        // 出向链路不在 Hello 入队处 touch：online 只来自入向帧（on_dial_frame /
        // handle_accepted 的 touch）——否则「TCP 可连但应用静默」的对端会随每轮重拨
        // 反复误报 Online，app_online 抖动而非稳定判离线。
        loop {
            let msg = tokio::select! {
                biased;
                _ = &mut death_rx => break, // writer 写侧已死（write_timeout 到/IO 错）→ 立即重拨
                m = decode(&mut r) => match m {
                    Ok(Some(m)) => m,
                    // EOF / 协议错 / decode 内部错：读半至此被持有到返回（A9）
                    _ => break,
                },
                _ = self.wait_stale(hostname) => break,
            };
            if self.on_dial_frame(hostname, &tx, msg) {
                break;
            }
        }
        self.detach(hostname, &attempt);
        if !self.stopped() {
            self.set_last_error(hostname, "stream closed");
        }
        // tx/attempt/kill_tx 随作用域释放：writer 冲送余队（含 Bye）后经 kill/None 退出，
        // BoxedWrite 在那时才 drop——写侧「shutdown 完成」先于释放（A9）。
    }

    /// 出向拨号链路的帧处理；返回 true = 结束本尝试。
    fn on_dial_frame(self: &Arc<Self>, hostname: &str, tx: &mpsc::Sender<Msg>, msg: Msg) -> bool {
        self.touch(hostname);
        match msg {
            Msg::Known(KnownMsg::Hello { display_name, .. }) => {
                self.set_display(hostname, display_name);
            }
            Msg::Known(KnownMsg::Ping { seq, .. }) => {
                // 异常形态：对端在我们拨的链路上 Ping（正常应答在 accept 侧）。
                // Pong 经同一 writer 通道序列化，不碰写半。
                let _ = tx.try_send(Msg::Known(KnownMsg::Pong { seq }));
            }
            Msg::Known(KnownMsg::Pong { seq }) => self.complete_pong(hostname, seq),
            Msg::Known(KnownMsg::Identity { display_name }) => {
                self.set_display(hostname, display_name);
                self.emit(PeerEvent::Renamed(hostname.to_string()));
            }
            Msg::Known(KnownMsg::RosterHint) => self.source.refresh(),
            Msg::Known(KnownMsg::Bye { reason }) => {
                tracing::debug!("peer {hostname} bye: {reason}");
                self.force_offline(hostname);
                return true;
            }
            Msg::Unknown(_) => {} // 忽略不崩（前向兼容）
        }
        false
    }

    /// 入向链路（accept 侧）：Hello 定名 → 读环；Ping 就地回 Pong（本任务独占写半）。
    /// 握手前以 stale_limit 为读界；握手后由 staleness 约束——链路僵死即释放任务，防泄漏。
    async fn handle_accepted(self: Arc<Self>, mut r: BoxedRead, mut w: BoxedWrite) {
        let mut peer: Option<String> = None;
        loop {
            if self.stopped() {
                break;
            }
            let msg = match peer.as_ref() {
                None => {
                    match tokio::time::timeout(self.hb.stale_limit(), decode(&mut r)).await {
                        Ok(Ok(Some(m))) => m,
                        _ => break, // 握手拖延/EOF/错误
                    }
                }
                Some(h) => {
                    let h = h.clone();
                    tokio::select! {
                        biased;
                        m = decode(&mut r) => match m {
                            Ok(Some(m)) => m,
                            _ => break,
                        },
                        _ = self.wait_stale(&h) => break,
                    }
                }
            };
            match msg {
                Msg::Known(KnownMsg::Hello {
                    hostname,
                    display_name,
                    ..
                }) => {
                    if hostname == self.local.hostname {
                        break; // 自环
                    }
                    self.touch(&hostname);
                    self.set_display(&hostname, display_name);
                    // 「新设备拨我 → 我立刻知道它存在」（spec §8.1）：自报名不在名单 → 催一次 roster。
                    // 请求放大由 RosterSync 的 min_interval 窗口兜，这里每帧调都安全。
                    if self.source_lookup(&hostname).is_none() {
                        self.source.refresh();
                    }
                    peer = Some(hostname);
                }
                Msg::Known(KnownMsg::Ping { seq, .. }) => {
                    if let Some(h) = peer.as_ref() {
                        self.touch(h);
                    }
                    // Pong 回在同一入向链路（协议对称性），受 write_timeout 约束。
                    if timeout_write(self.hb.write_timeout, &mut w, &Msg::Known(KnownMsg::Pong {
                        seq,
                    }))
                    .await
                    .is_err()
                    {
                        break;
                    }
                }
                Msg::Known(KnownMsg::Pong { seq }) => {
                    if let Some(h) = peer.as_ref() {
                        self.complete_pong(h, seq);
                    }
                }
                Msg::Known(KnownMsg::Identity { display_name }) => {
                    if let Some(h) = peer.as_ref() {
                        self.set_display(h, display_name);
                        self.emit(PeerEvent::Renamed(h.clone()));
                    }
                }
                Msg::Known(KnownMsg::RosterHint) => self.source.refresh(),
                Msg::Known(KnownMsg::Bye { reason }) => {
                    tracing::debug!("incoming bye: {reason}");
                    if let Some(h) = peer.as_ref() {
                        self.force_offline(h);
                    }
                    break;
                }
                Msg::Unknown(_) => {}
            }
        }
        // r/w 至此才被释放：decode 返回（EOF/err/timeout/stale）+ 写侧无在途帧
        // ——满足 A9「读半活到 decode 返回、写半活到写完成」。
    }

    /// writer 独占循环：每帧裹 timeout(write_timeout)；超时/IO 错 = 链路写侧死亡，
    /// 自我摘除并通知 supervisor（death 信号），绝不跨 await 持锁。
    async fn write_loop(
        self: Arc<Self>,
        hostname: String,
        mut w: BoxedWrite,
        mut rx: mpsc::Receiver<Msg>,
        attempt: Arc<Attempt>,
        mut kill: oneshot::Receiver<()>,
        death: oneshot::Sender<()>,
    ) {
        loop {
            let msg = tokio::select! {
                biased;
                // 先冲队列（stop 时排队的 Bye 优先于 kill 送出）
                m = rx.recv() => match m {
                    Some(m) => m,
                    None => break,
                },
                _ = &mut kill => break,
            };
            if timeout_write(self.hb.write_timeout, &mut w, &msg)
                .await
                .is_err()
            {
                self.set_last_error(&hostname, "write timeout/broken");
                self.detach(&hostname, &attempt);
                let _ = death.send(());
                return; // 不经 kill：w 随作用域释放（A9：写完成/失败后才落）
            }
        }
        self.detach(&hostname, &attempt);
        let _ = death.send(());
    }

    /// 链路的 staleness 等待器：持续 stale_limit 无任何入向帧才返回；
    /// 期间任一链路（含 accept 侧）有帧即刷新，永不误杀活链路。
    async fn wait_stale(&self, hostname: &str) {
        let lim = self.hb.stale_limit();
        loop {
            let fresh = {
                let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
                l.get(hostname)
                    .and_then(|s| s.last_alive)
                    .is_some_and(|t| t.elapsed() < lim)
            };
            if !fresh {
                return;
            }
            tokio::time::sleep((self.hb.tick / 2).max(Duration::from_millis(1))).await;
        }
    }

    fn source_lookup(&self, hostname: &str) -> Option<SocketAddr> {
        self.source
            .peers()
            .into_iter()
            .find(|(h, _)| h == hostname)
            .map(|(_, a)| a)
    }

    /// 任何入向帧刷新 last_alive；假→真翻转即发 Online 事件（锁外 send）。
    fn touch(&self, hostname: &str) {
        let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
        let st = l.entry(hostname.to_string()).or_insert_with(LinkState::new);
        st.last_alive = Some(Instant::now());
        let ev = if !st.online {
            st.online = true;
            Some(PeerEvent::Online(hostname.to_string()))
        } else {
            None
        };
        drop(l);
        if let Some(ev) = ev {
            tracing::debug!("链路建立 {hostname}");
            self.emit(ev);
            // 链路刚建立 → 把手上的名单变化立刻告诉对端（spec §8.1 的后半条腿）。
            // 只在假→真这一次翻转发；同一链路的后续帧只刷新 last_alive，不重复广播。
            // links 锁已 drop —— send_hint/send_on 自己会再取同一把锁，不能在里面调。
            self.send_hint();
        }
    }

    fn check_staleness(&self) {
        let lim = self.hb.stale_limit();
        let mut fired = Vec::new();
        let mut stale_hosts = HashSet::new();
        let mut link_hosts = Vec::new();
        {
            let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            for (h, st) in l.iter_mut() {
                link_hosts.push(h.clone());
                let now_online = st.last_alive.is_some_and(|t| t.elapsed() < lim);
                if !now_online {
                    stale_hosts.insert(h.clone());
                }
                if st.online && !now_online {
                    st.online = false;
                    // F-8 取证：失联翻转必须留痕，否则「发送后 10s 才到」中间的等待无从解释。
                    tracing::debug!("链路失联 {h}：{}s 无入向帧", lim.as_secs());
                    fired.push(PeerEvent::Offline(h.clone()));
                }
            }
        }
        // §7.3(h)：已不在名单的链路从 links 摘掉，否则 peers() 的并集永远留着这条幽灵。
        // 只在锁外查名单（source_lookup 会取 source 的锁，不能嵌在 links 锁里）。
        // 两种缺席都要摘（名单是成员资格的唯一权威，roster SQL 不按 last_seen 过滤）：
        // ① 失联且不在名单——对端已经不说话了；
        // ② 曾在名单、如今被收回——被踢/退圈那台**还在正常应答 Ping**，新鲜度永远不失效
        //    （M4d 真机轮 U86 实测：踢完 135s 节点仍在、RTT 每轮刷新）。只判 ① 等于把踢人方的
        //    收敛外包给被踢方自觉拆机，旧版 app、被格式化的 token 持有者一律收不干净。
        // 从未入过名单的链路不摘——「对方先拨我、我还没拉到名单」那条腿（spec §8.1）要留着露出。
        let mut gone: Vec<(String, &'static str)> = Vec::new();
        for h in link_hosts {
            if self.source_lookup(&h).is_some() {
                continue;
            }
            if stale_hosts.contains(&h) {
                gone.push((h, "失联且已不在名单"));
            } else if self.listed.lock().unwrap_or_else(|e| e.into_inner()).contains(&h) {
                gone.push((h, "名单已收回"));
            }
        }
        if !gone.is_empty() {
            let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            for (h, why) in &gone {
                if l.remove(h).is_some() {
                    tracing::debug!("链路移除 {h}：{why}");
                    // 摘表项就够：那次正在跑的尝试由 `wait_stale` 自己收尾（表项没了或不再新鲜
                    // 即 break）→ supervisor 查到名单已无此机 → 退出并清 `peer_tasks`，
                    // 于是这台机器重新入圈时拨得回来（`revoked_link_lets_a_rejoiner_dial_back` 钉这条）。
                    // 这里不 abort writer：`attach` 在重新拨号时已经杀过上一任 writer，摘除当场再 abort
                    // 没有可观测的差别（实测 10/10 无 abort 也稳定拨回来），留着是无人能证的防御码。
                    // 摘除必须自己发一条：失联翻转那次事件早于这里（实测早 1.6s），
                    // 只靠它的话，消费者重取的快照里幽灵还在。
                    fired.push(PeerEvent::Removed(h.clone()));
                }
            }
        }
        // 无应答的 pending（死链上发出的 Ping）按 stale_limit 清理，防泄漏 + 解除 api ping。
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            let stale: Vec<u64> = pending
                .iter()
                .filter(|(_, (_, t0))| t0.elapsed() > lim)
                .map(|(s, _)| *s)
                .collect();
            let mut api = self.api_pings.lock().unwrap_or_else(|e| e.into_inner());
            for s in stale {
                pending.remove(&s);
                api.remove(&s);
            }
        }
        for ev in fired {
            self.emit(ev);
        }
    }

    /// pinger 侧 tick 心跳：每 peer 独立 seq 入各自写通道，try_send 满/关即弃帧
    /// （staleness 兜底判定离线，不阻塞 tick 任务）。
    fn tick_pings(&self) {
        let targets: Vec<(String, mpsc::Sender<Msg>)> = {
            let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            l.iter()
                .filter(|(h, st)| self.is_pinger(h) && st.attempt.is_some())
                .map(|(h, st)| (h.clone(), st.attempt.as_ref().unwrap().tx.clone()))
                .collect()
        };
        for (host, tx) in targets {
            let seq = self.next_seq();
            self.pending
                .lock()
                .unwrap()
                .insert(seq, (host.clone(), Instant::now()));
            let ping = Msg::Known(KnownMsg::Ping {
                seq,
                ts_millis: now_millis(),
            });
            if tx.try_send(ping).is_err() {
                tracing::debug!("tick ping to {host} dropped (writer dead/full)");
            }
        }
    }

    fn complete_pong(&self, link_hostname: &str, seq: u64) {
        let entry = self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&seq);
        let Some((peer, t0)) = entry else {
            return; // 迟到/未知 seq
        };
        // seq 全局唯一但双端各自计数会撞号：Pong 只在其发起链路上可信。
        if peer != link_hostname {
            return;
        }
        let rtt = t0.elapsed().as_millis() as u64;
        {
            let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(st) = l.get_mut(&peer) {
                st.rtt_ms = Some(rtt);
            }
        }
        let api = self.api_pings.lock().unwrap_or_else(|e| e.into_inner()).remove(&seq);
        if let Some(tx) = api {
            let _ = tx.send(rtt); // API ping 等它；Rtt 事件仍广播（peers 快照与事件都算数）
        }
        self.emit(PeerEvent::Rtt(peer, rtt));
    }

    fn attach(self: &Arc<Self>, hostname: &str, attempt: Arc<Attempt>, writer: JoinHandle<()>) {
        let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
        let st = l.entry(hostname.to_string()).or_insert_with(LinkState::new);
        if let Some(old) = st.writer.replace(writer) {
            old.abort(); // 上一尝试的 writer 若还挂着，杀掉
        }
        st.attempt = Some(attempt);
        st.last_error = None; // 重拨成功即清陈旧错误
        // 出向尝试的「首次宽限」：只刷新鲜度（last_alive），不碰 online、不发事件——
        // F-1（8dc3cd0）删掉 Hello 入队处的 touch() 后，全新拨出链路的 last_alive=None
        // 会让 wait_stale 首拍即 Ready，读环在对端回帧（哪怕 1ms 后的 Ping）之前当场判死；
        // 互拨的成对场景靠 accept 侧 touch 掩盖了它，单向应答场景（新设备只接不拨）则
        // Hello 的应答帧永远无人读。宽限=首个 staleness 窗口；online 判定仍只凭入向帧。
        st.last_alive = Some(Instant::now());
    }

    /// 摘除当前尝试（清 attempt → 该链路的 tick/ping 入口关闭）。
    fn detach(&self, hostname: &str, attempt: &Arc<Attempt>) {
        let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(st) = l.get_mut(hostname) {
            if st
                .attempt
                .as_ref()
                .is_some_and(|a| Arc::ptr_eq(a, attempt))
            {
                st.attempt = None;
                // F-8 取证：摘环与「失联翻转」是两种死法——前者 socket 已断，后者只是无帧。
                tracing::debug!("链路摘环 {hostname}");
            }
        }
    }

    fn set_last_error(&self, hostname: &str, e: &str) {
        let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
        let st = l.entry(hostname.to_string()).or_insert_with(LinkState::new);
        st.last_error = Some(e.to_string());
    }

    fn local_disp(&self) -> String {
        self.local_display
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 改本机播报名（后续 Hello 与 Identity 都用新名）。
    pub fn set_local_display(&self, name: String) {
        *self.local_display.lock().unwrap_or_else(|e| e.into_inner()) = name;
    }

    /// 改名广播：向当前所有直连链发 Identity，对端即时刷新名字，不依赖服务端轮询。
    pub fn announce_display(&self) {
        let name = self.local_disp();
        let hosts: Vec<String> = {
            let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            l.iter()
                .filter(|(_, st)| st.attempt.is_some())
                .map(|(h, _)| h.clone())
                .collect()
        };
        for h in hosts {
            let _ = self.send_on(&h, Msg::Known(KnownMsg::Identity { display_name: name.clone() }));
        }
    }

    fn set_display(&self, hostname: &str, d: String) {        let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
        let st = l.entry(hostname.to_string()).or_insert_with(LinkState::new);
        st.display = Some(d);
    }

    /// 对端明确 Bye：立即判离线（比等 staleness 快一拍），事件仍走翻转去重。
    fn force_offline(&self, hostname: &str) {
        let ev = {
            let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            let st = l.entry(hostname.to_string()).or_insert_with(LinkState::new);
            st.last_alive = None;
            if st.online {
                st.online = false;
                Some(PeerEvent::Offline(hostname.to_string()))
            } else {
                None
            }
        };
        if let Some(ev) = ev {
            self.emit(ev);
        }
    }

    fn send_on(&self, hostname: &str, msg: Msg) -> Result<(), OsnetError> {
        let tx = {
            let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            l.get(hostname)
                .and_then(|st| st.attempt.as_ref())
                .map(|a| a.tx.clone())
        };
        let tx = tx.ok_or_else(|| OsnetError::Unreachable(format!("no link to {hostname}")))?;
        tx.try_send(msg)
            .map_err(|_| OsnetError::Timeout(format!("writer channel full/closed: {hostname}")))
    }

    /// source 名单 ∪ 已知链路 → 状态快照。
    pub fn peers(&self) -> Vec<PeerState> {
        let mut hosts: HashSet<String> = self
            .source
            .peers()
            .into_iter()
            .map(|(h, _)| h)
            .filter(|h| *h != self.local.hostname)
            .collect();
        {
            let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            let listed = self.listed.lock().unwrap_or_else(|e| e.into_inner());
            for h in l.keys() {
                // 名单收回过的机器即使还留着一条链路记录（摘除与 `set_last_error` 的重插之间
                // 有一瞬，或 stop 前那轮 check_staleness 还没跑到），也不算成员——快照先于摘除收敛。
                // 从未入过名单的留在并集里：那是 spec §8.1 的「对端先拨我」那半截。
                if !hosts.contains(h.as_str()) && listed.contains(h.as_str()) {
                    continue;
                }
                hosts.insert(h.clone());
            }
        }
        let mut out = Vec::with_capacity(hosts.len());
        for h in hosts {
            let snap = {
                let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
                l.get(&h)
                    .map(|st| (st.display.clone(), st.online, st.rtt_ms, st.last_error.clone()))
            };
            let (display, online, rtt, err) = snap.unwrap_or((None, false, None, None));
            // 名字以**对端自报**为准（Hello 握手名 + 改名时 Identity 直连帧刷新）；roster 只作兜底。
            // 旧实现 Hello 只发一次、改名不重发，于是「改名只有重启（重新握手）才同步」——Identity 修的就是这个。
            let display_name = display
                .or_else(|| self.source.display_name(&h))
                .unwrap_or_else(|| h.clone());
            let uid = self.source.device_uid(&h);
            out.push(PeerState {
                hostname: h,
                display_name,
                app_online: online,
                rtt_ms: rtt,
                last_error: err,
                device_uid: uid,
            });
        }
        out.sort_by(|a, b| a.hostname.cmp(&b.hostname));
        out
    }

    /// 订阅 `PeerEvent`。关停后不再返回活通道：造一条「发送端已 drop」的通道，`recv()` 立刻 `Closed`，
    /// 与关停前就订阅上的泵同一结局（引擎已死，谁都不该继续 await）。
    pub fn events(&self) -> broadcast::Receiver<PeerEvent> {
        let l = self.events.lock().unwrap_or_else(|e| e.into_inner());
        match l.as_ref() {
            Some(tx) => tx.subscribe(),
            None => {
                let (tx, rx) = broadcast::channel(1);
                drop(tx);
                rx
            }
        }
    }

    /// API ping：任何角色都可对已拨链路发 Ping（非 pinger 靠它拿 RTT）。
    /// 有写通道 → 注册 pending seq + oneshot，await 裹 timeout → Err(Timeout)；无 → Err(Unreachable)。
    pub async fn ping(&self, hostname: &str, timeout: Duration) -> Result<u64, OsnetError> {
        let seq = self.next_seq();
        let (resp_tx, resp_rx) = oneshot::channel::<u64>();
        self.api_pings.lock().unwrap_or_else(|e| e.into_inner()).insert(seq, resp_tx);
        self.pending
            .lock()
            .unwrap()
            .insert(seq, (hostname.to_string(), Instant::now()));
        let ping = Msg::Known(KnownMsg::Ping {
            seq,
            ts_millis: now_millis(),
        });
        if let Err(e) = self.send_on(hostname, ping) {
            self.cleanup_ping(seq);
            return Err(e);
        }
        match tokio::time::timeout(timeout, resp_rx).await {
            Ok(Ok(rtt)) => Ok(rtt),
            _ => {
                self.cleanup_ping(seq);
                Err(OsnetError::Timeout(format!("ping {hostname}")))
            }
        }
    }

    fn cleanup_ping(&self, seq: u64) {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&seq);
        self.api_pings.lock().unwrap_or_else(|e| e.into_inner()).remove(&seq);
    }

    /// 名单已变提示：广播 RosterHint 给所有在线链路。
    pub fn send_hint(&self) {
        let hosts: Vec<String> = {
            let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            l.iter()
                .filter(|(_, st)| st.online)
                .map(|(h, _)| h.clone())
                .collect()
        };
        for h in hosts {
            let _ = self.send_on(&h, Msg::Known(KnownMsg::RosterHint));
        }
    }

    /// 尽力 Bye（try_send 入队，writer 任务不被 abort、自然冲送后退出）→ abort 其余全部句柄。
    /// Bye 是 best-effort：dataplane 无 Drop-close，对端离线判定仍靠 staleness。
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        {
            let l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            for st in l.values() {
                if st.online {
                    if let Some(a) = st.attempt.as_ref() {
                        let _ = a.tx.try_send(Msg::Known(KnownMsg::Bye {
                            reason: "stop".into(),
                        }));
                    }
                }
            }
        }
        {
            let mut hs = self.shutdown.lock().unwrap_or_else(|e| e.into_inner());
            for h in hs.drain(..) {
                h.abort(); // supervisor/accept/跟踪任务立停；writer 不在 shutdown 表内——
                           // supervisor future 释放 kill_tx 后 writer 冲送 Bye 再退出（A9：写半活到写完成）
            }
        }
        {
            // 摘除所有写通道引用：tick/ping 立即得到 Unreachable。
            let mut l = self.links.lock().unwrap_or_else(|e| e.into_inner());
            for st in l.values_mut() {
                st.attempt = None;
            }
        }
        // N1（M4d）：最后 drop 掉这份唯一的 Sender，让每个订阅者拿到 `Closed`。
        // tokio 1.53.2 没有 `Sender::close()`（`close_channel()` 是私有的，只在最后一个强 Sender drop
        // 时才调；`Receiver::is_closed()` 的判据就是 `num_tx == 0`），而 `stop()` 只有 `&self`，
        // 动不了非锁字段——所以字段是 `Mutex<Option<Sender>>`，收口靠 `take()`。
        // 不 drop 的后果：按值持 `Arc<ControlEngine>` 的消费者（app 的 peers 泵）等在 `recv()` 上永不退出
        // → engine → `source` → `RosterSync` → `revoked` 的 `watch::Sender` 全跟着活
        // → 被踢 watch 的 `changed()` 永不返 Err，每轮退圈/重入圈堆一条僵尸任务。
        // 放在最后：已缓冲的 PeerEvent 仍会被 drain 完，drop 只挡后续 `emit`（关停后静默丢弃，不 panic）。
        drop(self.events.lock().unwrap_or_else(|e| e.into_inner()).take());
    }
}

/// 帧写出：timeout(write_timeout) 包裹；超时与 IO 错都归 Timeout（写死=链路死）。
async fn timeout_write(d: Duration, w: &mut BoxedWrite, msg: &Msg) -> Result<(), OsnetError> {
    tokio::time::timeout(d, encode(w, msg))
        .await
        .map_err(|_| OsnetError::Timeout("frame write timed out".into()))?
        .map_err(|e| OsnetError::Timeout(format!("frame write io: {e}")))
}

/// backoff ±30% jitter（Global Constraints）。
fn jitter(base: Duration) -> Duration {
    let f: f64 = rand::rng().random_range(0.7..1.3);
    base.mul_f64(f)
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}
