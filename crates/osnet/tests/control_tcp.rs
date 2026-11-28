//! ControlEngine 语义测试：TcpTransport 走回环，快心跳参数（tick 40ms）。
//! 验收本体 = heartbeat_online_offline_and_rtt 的 4 断言链路（brief Step 2）。

use osnet::control::{ControlEngine, HeartbeatConfig, LocalInfo, PeerEvent, PeerSource};
use osnet::transport::{TcpTransport, Transport};
use osshare_proto::{decode, encode, KnownMsg, Msg, PROTO_VERSION};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;

// 独立端口段，避开 21001/21011/11010（dataplane/toml 测试）与 17540（intro-svc）。
const PORT_A1: u16 = 21041;
const PORT_B1: u16 = 21042;
const PORT_A2: u16 = 21043;
const PORT_B2: u16 = 21044;
/// 只给 `stop_closes_event_channel` 用（它不组对，单独占一个端口即可）。
const PORT_STOP: u16 = 21045;

/// 测试用地址源：固定互指 127.0.0.1 端口（替代真 roster 的 HTTP）。
struct InMemoryPeerSource {
    rows: Vec<(String, SocketAddr, String)>, // (hostname, dial addr, display_name)
    tx: watch::Sender<(u64, Vec<(String, SocketAddr)>)>,
}

impl InMemoryPeerSource {
    fn new(rows: Vec<(String, SocketAddr, String)>) -> Arc<Self> {
        let peers: Vec<_> = rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect();
        let (tx, _rx) = watch::channel((1, peers));
        Arc::new(Self { rows, tx })
    }
}

impl PeerSource for InMemoryPeerSource {
    fn peers(&self) -> Vec<(String, SocketAddr)> {
        self.rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect()
    }
    fn display_name(&self, hostname: &str) -> Option<String> {
        self.rows.iter().find(|(h, _, _)| h == hostname).map(|(_, _, d)| d.clone())
    }
    fn watch(&self) -> watch::Receiver<(u64, Vec<(String, SocketAddr)>)> {
        self.tx.subscribe()
    }
}

/// 卫生包探针源：`refresh()` 次数是「引擎被叫醒去拉名单」的唯一可观测口。
/// `rows` 为空 → 引擎不拨出；`watch` 的 sender 必须由结构体持有（drop 会让 `changed()` 立刻 Err，
/// 出向跟踪任务当场退出）。
struct ProbeSource {
    rows: Vec<(String, SocketAddr, String)>,
    tx: watch::Sender<(u64, Vec<(String, SocketAddr)>)>,
    refreshes: AtomicUsize,
}

impl ProbeSource {
    fn new(rows: Vec<(String, SocketAddr, String)>) -> Arc<Self> {
        let peers: Vec<_> = rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect();
        let (tx, _rx) = watch::channel((1, peers));
        Arc::new(Self {
            rows,
            tx,
            refreshes: AtomicUsize::new(0),
        })
    }

    fn count(&self) -> usize {
        self.refreshes.load(Ordering::Relaxed)
    }
}

impl PeerSource for ProbeSource {
    fn peers(&self) -> Vec<(String, SocketAddr)> {
        self.rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect()
    }
    fn display_name(&self, hostname: &str) -> Option<String> {
        self.rows
            .iter()
            .find(|(h, _, _)| h == hostname)
            .map(|(_, _, d)| d.clone())
    }
    fn watch(&self) -> watch::Receiver<(u64, Vec<(String, SocketAddr)>)> {
        self.tx.subscribe()
    }
    fn refresh(&self) {
        self.refreshes.fetch_add(1, Ordering::Relaxed);
    }
}

/// 名单会收缩的源：退圈/被移出这一条腿在测试里的唯一可观测口
/// （`InMemoryPeerSource`/`ProbeSource` 的 rows 建好就不再变，画不出「名单里少了一个」）。
/// rows 在 `Mutex` 后 ⇒ `peers()` 读到收缩后的名单；watch 同批发出去，与真 roster 的收缩形状一致。
struct MutablePeerSource {
    rows: Mutex<Vec<(String, SocketAddr, String)>>,
    tx: watch::Sender<(u64, Vec<(String, SocketAddr)>)>,
}

impl MutablePeerSource {
    fn new(rows: Vec<(String, SocketAddr, String)>) -> Arc<Self> {
        let peers: Vec<_> = rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect();
        let (tx, _rx) = watch::channel((1, peers));
        Arc::new(Self { rows: Mutex::new(rows), tx })
    }

    /// 模拟一次 poll 拉到「这个人已经不在了」的名单。
    fn remove(&self, hostname: &str) {
        let peers = {
            let mut rows = self.rows.lock().unwrap();
            rows.retain(|(h, _, _)| h != hostname);
            rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect()
        };
        let _ = self.tx.send((2, peers));
    }

    /// 模拟又一轮 poll 拉到「这个人回来了」（重新入圈）。可以反复调：每轮都发一条新的 watch 值，
    /// 于是「上一轮任务还没退干净」的那一刻由下一轮补上——真实轮询本来就是周期性的。
    fn re_add(&self, hostname: &str, addr: SocketAddr, display: &str) {
        let peers = {
            let mut rows = self.rows.lock().unwrap();
            if !rows.iter().any(|(h, _, _)| h == hostname) {
                rows.push((hostname.to_string(), addr, display.to_string()));
            }
            rows.iter().map(|(h, a, _)| (h.clone(), *a)).collect()
        };
        let _ = self.tx.send((3, peers));
    }
}

impl PeerSource for MutablePeerSource {
    fn peers(&self) -> Vec<(String, SocketAddr)> {
        self.rows
            .lock()
            .unwrap()
            .iter()
            .map(|(h, a, _)| (h.clone(), *a))
            .collect()
    }
    fn display_name(&self, hostname: &str) -> Option<String> {
        self.rows
            .lock()
            .unwrap()
            .iter()
            .find(|(h, _, _)| h == hostname)
            .map(|(_, _, d)| d.clone())
    }
    fn watch(&self) -> watch::Receiver<(u64, Vec<(String, SocketAddr)>)> {
        self.tx.subscribe()
    }
}

/// 连到引擎的 accept 口（bind 发生在 start 里的异步任务，故有界重试）。
async fn dial_accept_port(port: u16) -> TcpStream {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match TcpStream::connect(addr).await {
            Ok(s) => return s,
            Err(_) => {
                assert!(Instant::now() < deadline, "engine never bound {port}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
}

fn hello(host: &str) -> Msg {
    Msg::Known(KnownMsg::Hello {
        proto: PROTO_VERSION,
        hostname: host.into(),
        display_name: format!("Mock-{host}"),
    })
}

/// 只跑 accept 侧的单机引擎（不出向拨号：rows 由调用方决定）。
fn accept_only(src: Arc<dyn PeerSource>, port: u16) -> Arc<ControlEngine> {
    let e = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src,
        LocalInfo {
            hostname: "dev-2".into(),
            display_name: "Two".into(),
        },
        fast_hb(),
        port,
    );
    e.start();
    e
}

/// 当前 app_online 读数（True = 在名单/链路表里且在线）。
fn online(e: &ControlEngine, host: &str) -> bool {
    e.peers()
        .into_iter()
        .any(|p| p.hostname == host && p.app_online)
}

fn fast_hb() -> HeartbeatConfig {
    HeartbeatConfig {
        tick: Duration::from_millis(40),
        miss_limit: 3, // 离线判定 120ms
        write_timeout: Duration::from_millis(500),
        dial_timeout: Duration::from_secs(2),
        backoff: vec![Duration::from_millis(50)],
    }
}

/// A=dev-2（pinger：dev-2 < dev-3），B=dev-3。返回两侧引擎。
fn spawn_pair(
    ta: Arc<dyn Transport>,
    tb: Arc<dyn Transport>,
    hb: HeartbeatConfig,
    port_a: u16,
    port_b: u16,
) -> (Arc<ControlEngine>, Arc<ControlEngine>) {
    let addr_a: SocketAddr = format!("127.0.0.1:{port_a}").parse().unwrap();
    let addr_b: SocketAddr = format!("127.0.0.1:{port_b}").parse().unwrap();
    let src_a = InMemoryPeerSource::new(vec![("dev-3".into(), addr_b, "Mock-Three".into())]);
    let src_b = InMemoryPeerSource::new(vec![("dev-2".into(), addr_a, "Mock-Two".into())]);
    let ea = ControlEngine::new(
        ta, src_a,
        LocalInfo { hostname: "dev-2".into(), display_name: "Two".into() },
        hb.clone(), port_a,
    );
    let eb = ControlEngine::new(
        tb, src_b,
        LocalInfo { hostname: "dev-3".into(), display_name: "Three".into() },
        hb.clone(), port_b,
    );
    ea.start();
    eb.start();
    (ea, eb)
}

async fn wait_state(e: &ControlEngine, host: &str, online: bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if e.peers().iter().any(|p| p.hostname == host && p.app_online == online) {
            return;
        }
        assert!(Instant::now() < deadline, "{host} never reached app_online={online}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_state_rtt(e: &ControlEngine, host: &str) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(rtt) = e
            .peers()
            .into_iter()
            .find(|p| p.hostname == host)
            .and_then(|p| p.rtt_ms)
        {
            return rtt;
        }
        assert!(Instant::now() < deadline, "{host} never produced rtt");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// 等 host 的出向链路真正挂上（attempt 存在、可发帧）后返回 API ping 的 RTT。
/// online 位由首个入向帧（Hello）翻转，但拨回链路可能仍在退避重拨窗口里——
/// 彼时 send_on 得到 Unreachable；有界等待链路收敛后 ping 必须通达（断言不放宽）。
async fn wait_ping(e: &ControlEngine, host: &str) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(rtt) = e.ping(host, Duration::from_millis(500)).await {
            return rtt;
        }
        assert!(Instant::now() < deadline, "{host} link never became pingable");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn heartbeat_online_offline_and_rtt() {
    // 快参数：tick 40ms/miss 3 → 离线判定 120ms；全测试预算 <3s
    let hb = fast_hb();
    // A/B 两个引擎实例，各自 bind 一个临时端口；peer source 互指
    let ta: Arc<dyn Transport> = Arc::new(TcpTransport::new());
    let tb: Arc<dyn Transport> = Arc::new(TcpTransport::new());
    let (ea, eb) = spawn_pair(ta, tb, hb, PORT_A1, PORT_B1);
    // dev-2 < dev-3 字典序 → dev-2 是 pinger
    // 1. 上线：两侧 3s 内看到对方 app_online
    wait_state(&ea, "dev-3", true).await;
    wait_state(&eb, "dev-2", true).await;
    // 2. RTT 只在 pinger 侧产生（tick 驱动）：dev-2 侧自动出 RTT，dev-3 侧此刻仍无
    let rtt = wait_state_rtt(&ea, "dev-3").await;
    assert!(rtt < 1000, "tick rtt {rtt}ms implausible");
    assert!(
        eb.peers().iter().find(|p| p.hostname == "dev-2").unwrap().rtt_ms.is_none(),
        "non-pinger must not produce heartbeat RTT"
    );
    // 3. ping API（pinger 与非 pinger 都能拿到 RTT；非 pinger 侧先等有向链路挂上）
    let rtt = wait_ping(&eb, "dev-2").await;
    assert!(rtt < 1000, "rtt {rtt}ms");
    // 4. B 下线（显式 stop 接口）→ A 侧 120ms 级判离线，不应等 60s
    eb.stop();
    wait_state(&ea, "dev-3", false).await;
}

#[tokio::test]
async fn peer_events_online_then_offline() {
    let hb = fast_hb();
    let ta: Arc<dyn Transport> = Arc::new(TcpTransport::new());
    let tb: Arc<dyn Transport> = Arc::new(TcpTransport::new());
    let (ea, eb) = spawn_pair(ta, tb, hb, PORT_A2, PORT_B2);
    let mut ev_a = ea.events();
    let mut ev_b = eb.events();
    // 双侧各收 Online → online 事件 ×2
    let online = tokio::time::timeout(Duration::from_secs(3), async {
        let mut n = 0;
        while n < 2 {
            let (a, b) = tokio::join!(ev_a.recv(), ev_b.recv());
            for ev in [a, b] {
                match ev {
                    Ok(PeerEvent::Online(_)) => n += 1,
                    Ok(PeerEvent::Offline(h)) => panic!("offline before stop: {h}"),
                    Ok(PeerEvent::Rtt(..)) | Ok(PeerEvent::Removed(_)) | Ok(PeerEvent::Renamed(_)) | Err(_) => continue,
                }
            }
        }
    })
    .await;
    online.expect("two Online events within 3s");
    // send_hint 不破坏链路：hint 后 API ping 仍通。先等 eb 出向链路挂上（online 翻转
    // 只证明有入向帧，ping 需要可写的出向 attempt）。
    wait_ping(&eb, "dev-2").await;
    ea.send_hint();
    let rtt = wait_ping(&eb, "dev-2").await;
    assert!(rtt < 1000, "rtt after hint {rtt}ms");
    // stop → 对侧快速 Offline（tick 40ms 语义：~120ms 判定，1s 上限充裕）
    eb.stop();
    let offline = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if matches!(ev_a.recv().await, Ok(PeerEvent::Offline(h)) if h == "dev-3") {
                return true;
            }
        }
    })
    .await;
    assert!(matches!(offline, Ok(true)), "no Offline(dev-3) event within 1s");
}

#[test]
fn heartbeat_defaults_pinned_by_global_constraints() {
    let d = HeartbeatConfig::default();
    assert_eq!(d.tick, Duration::from_secs(5));
    assert_eq!(d.miss_limit, 3);
    assert_eq!(d.write_timeout, Duration::from_secs(2));
    assert_eq!(d.dial_timeout, Duration::from_secs(5));
    assert_eq!(
        d.backoff,
        vec![1, 2, 4, 8, 16, 30].into_iter().map(Duration::from_secs).collect::<Vec<_>>()
    );
}

#[test]
fn from_env_overrides_tick_only() {
    std::env::set_var("OSNET_HB_TICK_MS", "33");
    let c = HeartbeatConfig::from_env();
    std::env::remove_var("OSNET_HB_TICK_MS");
    let d = HeartbeatConfig::default();
    assert_eq!(c.tick, Duration::from_millis(33));
    assert_eq!(c.miss_limit, d.miss_limit);
    assert_eq!(c.write_timeout, d.write_timeout);
    assert_eq!(c.dial_timeout, d.dial_timeout);
    assert_eq!(c.backoff, d.backoff);
}

/// 卫生包 item 1b：名单外的 hostname 自报 Hello → 必须催一次 roster。
#[tokio::test]
async fn hello_from_unknown_hostname_wakes_roster() {
    const P: u16 = 21045;
    let src = ProbeSource::new(vec![]); // 名单里没有 dev-7
    let e = accept_only(src.clone(), P);
    let mut sock = dial_accept_port(P).await;
    encode(&mut sock, &hello("dev-7")).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while src.count() == 0 {
        assert!(
            Instant::now() < deadline,
            "unknown Hello never refreshed the roster"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // 名单外的自报名对端必须仍出现在快照里（spec §8.1 的那条腿）：§7.3(h) 的摘除只认
    // 「曾在名单、如今被收回」，把这条一并滤掉就等于「新设备拨通了我却永远看不见它」。
    let mut seen = false;
    let vis_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if e.peers().iter().any(|p| p.hostname == "dev-7") {
            seen = true;
            break;
        }
        if Instant::now() >= vis_deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        seen,
        "名单外的入向对端被收回判据误伤：它从未在名单里，不该当作被踢的成员摘掉"
    );
    e.stop();
}

/// 对照：已知名自报不该催名单（否则 item 1b 的断言只是「所有 Hello 都 refresh」的假阳性）。
#[tokio::test]
async fn hello_from_known_hostname_does_not_wake_roster() {
    const P: u16 = 21046;
    const NOWHERE: u16 = 21047; // 无人监听：supervisor 只会拨失败，绝不产生 refresh
    let src = ProbeSource::new(vec![(
        "dev-7".into(),
        SocketAddr::from(([127, 0, 0, 1], NOWHERE)),
        "Seven".into(),
    )]);
    let e = accept_only(src.clone(), P);
    let mut sock = dial_accept_port(P).await;
    encode(&mut sock, &hello("dev-7")).await.unwrap();
    // 先证明 Hello 真被处理（链路翻在线），再看名单没被催
    wait_state(&e, "dev-7", true).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(src.count(), 0, "known hostname must not wake the roster");
    e.stop();
}

/// 卫生包 item 2：accept 侧入向 Pong 不参与存活判定——非 pinger 侧只能靠 staleness 判离线，
/// 不许被 Pong 反向续命。Ping 风暴对照排除「帧根本没被读到」的空断言。
#[tokio::test]
async fn incoming_pong_does_not_keep_accept_link_alive() {
    const P: u16 = 21048;
    let src = ProbeSource::new(vec![]);
    let e = accept_only(src, P); // fast_hb：stale_limit = 40ms * 3 = 120ms
    let mut sock = dial_accept_port(P).await;
    encode(&mut sock, &hello("dev-7")).await.unwrap();
    wait_state(&e, "dev-7", true).await;
    // 这条连接确实在被引擎读取：Ping 必得 Pong 回帧
    encode(&mut sock, &Msg::Known(KnownMsg::Ping { seq: 7, ts_millis: 0 }))
        .await
        .unwrap();
    let echoed = tokio::time::timeout(Duration::from_secs(2), decode(&mut sock))
        .await
        .expect("accept link stopped reading frames");
    assert!(
        matches!(echoed, Ok(Some(Msg::Known(KnownMsg::Pong { seq: 7 })))),
        "expected pong echo, got {echoed:?}"
    );
    // Pong 风暴 1s（每 20ms 一帧）。正确语义：名单新鲜度只到 Hello/Ping 为止 →
    // 离线必须在 ~120-200ms 到点。若实现把 Pong 也 touch，链路会被续命到整个风暴结束。
    let t0 = Instant::now();
    let mut offline_at: Option<Duration> = None;
    for i in 0..50u64 {
        let _ = encode(&mut sock, &Msg::Known(KnownMsg::Pong { seq: 9000 + i })).await;
        if offline_at.is_none() && !online(&e, "dev-7") {
            offline_at = Some(t0.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let at = offline_at.expect("accept-side Pong must not keep the link alive");
    assert!(
        at < Duration::from_millis(400),
        "Pong looks like it refreshed the link: offline only after {at:?}"
    );
    e.stop();
}

/// item 2 的对照半边：同一连接同一节奏发 Ping → 必须一路保活（证明上一条不是 harness 失灵）。
#[tokio::test]
async fn incoming_ping_keeps_accept_link_alive() {
    const P: u16 = 21049;
    let src = ProbeSource::new(vec![]);
    let e = accept_only(src, P);
    let mut sock = dial_accept_port(P).await;
    encode(&mut sock, &hello("dev-7")).await.unwrap();
    wait_state(&e, "dev-7", true).await;
    for i in 0..15u64 {
        encode(
            &mut sock,
            &Msg::Known(KnownMsg::Ping {
                seq: 500 + i,
                ts_millis: 0,
            }),
        )
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(online(&e, "dev-7"), "Ping must refresh accept-side liveness");
    }
    e.stop();
}

/// 卫生包 item 1c：链路假→真翻转即刻把名单变化广播出去（`send_hint`）。
/// 我们扮演被拨的对端：读走 Hello → 回一个 Ping 触发翻转 → 必须在这条链路上收到 RosterHint。
#[tokio::test]
async fn online_flip_broadcasts_roster_hint_on_the_link() {
    const DIAL_TARGET: u16 = 21050;
    const ENGINE_PORT: u16 = 21051;
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], DIAL_TARGET)))
        .await
        .unwrap();
    let src = ProbeSource::new(vec![(
        "dev-2".into(),
        listener.local_addr().unwrap(),
        "Two".into(),
    )]);
    // dev-2 < dev-3 → 引擎（dev-3）非 pinger：不会有 tick Ping 干扰，翻转只可能由我们的 Ping 引起
    let e = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src.clone(),
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        fast_hb(),
        ENGINE_PORT,
    );
    e.start();
    let (mut sock, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
        .await
        .expect("engine never dialed its roster peer")
        .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(3), decode(&mut sock))
        .await
        .expect("no hello from engine");
    assert!(
        matches!(first, Ok(Some(Msg::Known(KnownMsg::Hello { .. })))),
        "expected hello, got {first:?}"
    );
    encode(&mut sock, &Msg::Known(KnownMsg::Ping { seq: 1, ts_millis: 0 }))
        .await
        .unwrap();
    let mut saw_hint = false;
    for _ in 0..8 {
        let Ok(Ok(Some(m))) =
            tokio::time::timeout(Duration::from_secs(2), decode(&mut sock)).await
        else {
            break;
        };
        if matches!(m, Msg::Known(KnownMsg::RosterHint)) {
            saw_hint = true;
            break;
        }
    }
    assert!(saw_hint, "Online flip must broadcast RosterHint (spec §8.1)");
    // 名单里 dev-2 是已知名 → 本用例的 refresh 计数只可能来自「收到 hint」
    assert_eq!(src.count(), 0, "hint test must not trip the unknown-name refresh path");
    e.stop();
}

/// 卫生包 item 1c 的反向钉（裁决 5）：hint 只在假→真翻转那一次发——
/// 已在线链路的后续帧不得再广播（重拨往返/连点不放大）。
#[tokio::test]
async fn repeat_touch_on_online_link_does_not_amplify_hints() {
    const DIAL_TARGET: u16 = 21052; // 紧随 brief 段 21045-21051；全仓无其他占用（计划端口段 21045-21055 内）
    const ENGINE_PORT: u16 = 21053;
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], DIAL_TARGET)))
        .await
        .unwrap();
    let src = ProbeSource::new(vec![(
        "dev-2".into(),
        listener.local_addr().unwrap(),
        "Two".into(),
    )]);
    // dev-3 非 pinger：不自动发 tick Ping，一切帧都来自本用例，hint 计数只可能来自 touch 翻转。
    let e = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src.clone(),
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        fast_hb(),
        ENGINE_PORT,
    );
    e.start();
    let (mut sock, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
        .await
        .expect("engine never dialed its roster peer")
        .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(3), decode(&mut sock))
        .await
        .expect("no hello from engine");
    assert!(
        matches!(first, Ok(Some(Msg::Known(KnownMsg::Hello { .. })))),
        "expected hello, got {first:?}"
    );
    // Ping#1：假→真翻转 → 恰好一个 hint（hint 在 try_send(Pong) 之前入队，必在 Pong{1} 前到达）
    encode(&mut sock, &Msg::Known(KnownMsg::Ping { seq: 1, ts_millis: 0 }))
        .await
        .unwrap();
    let mut hints = 0usize;
    let mut answered = false;
    for _ in 0..8 {
        let Ok(Ok(Some(m))) =
            tokio::time::timeout(Duration::from_secs(2), decode(&mut sock)).await
        else {
            break;
        };
        match m {
            Msg::Known(KnownMsg::RosterHint) => hints += 1,
            Msg::Known(KnownMsg::Pong { seq: 1 }) => {
                answered = true;
                break;
            }
            _ => {}
        }
    }
    assert!(answered, "engine never answered Ping#1");
    assert_eq!(hints, 1, "first flip must broadcast exactly one hint");
    // Ping#2/#3：同链路已在线 → hint 计数不得再动（链路靠 Ping 刷 fresh，全程不翻转）
    for seq in 2..=3u64 {
        encode(&mut sock, &Msg::Known(KnownMsg::Ping { seq, ts_millis: 0 }))
            .await
            .unwrap();
        let mut saw_pong = false;
        for _ in 0..8 {
            let Ok(Ok(Some(m))) =
                tokio::time::timeout(Duration::from_secs(2), decode(&mut sock)).await
            else {
                break;
            };
            match m {
                Msg::Known(KnownMsg::RosterHint) => hints += 1,
                Msg::Known(KnownMsg::Pong { seq: s }) if s == seq => {
                    saw_pong = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_pong, "engine never answered Ping#{seq}");
    }
    assert_eq!(
        hints, 1,
        "repeat touches on an online link must not amplify hints (spec §8.1c)"
    );
    e.stop();
}

/// D2 评审钉（Task 8 评审轮）：全新出向链路的读宽限**恰好一个 stale_limit 窗口**——
/// 对端 TCP 可连但应用静默（永不回帧）时，钉三件事：
///   (1) 宽限期内不得误报 Online：attach 的宽限只盖 `last_alive` 章，不碰 online/事件
///       （F-1 口径「Online 只凭入向帧」完整保留）。若把宽限改成 touch 式实现，这里炸。
///   (2) 宽限有界：拆除既不是「立即」也不是「永不」。
///       · 下界（>= stale_limit/2）杀 D2 前置 bug：attach 不盖章 → wait_stale 首拍即 Ready
///         → 读环在 Hello 冲送后几 ms 内当场判死，EOF 远早于下界 → FAILED。
///       · 上界（循环 deadline = stale_limit + 1s slack）杀「永久新鲜」式回归：
///         若 last_alive 被持续刷新，EOF 永不到来 → 有界轮询 panic。
///   (3) 拆除后重拨：supervisor 靠 backoff 恢复，对端须在 stale_limit+backoff+slack 内
///       看到第二条入向连接、且其上带新的 Hello（真实协议尝试，不是半开残留）。
/// 观测口全部来自引擎已有行为（EOF = 读环拆除后两半 drop 的内核 FIN、events/peers 快照、
/// listener 侧 accept），不 shutdown、不 force-close（A9）。
#[tokio::test]
async fn dial_link_staleness_grace_is_bounded_then_redials() {
    const DIAL_TARGET: u16 = 21054; // 21053 之后的空闲对：全仓 grep 零引用、lsof 无监听、低于 macOS 动态段(49152)
    const ENGINE_PORT: u16 = 21055;
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], DIAL_TARGET)))
        .await
        .unwrap();
    let src = ProbeSource::new(vec![(
        "dev-2".into(),
        listener.local_addr().unwrap(),
        "Two".into(),
    )]);
    // dev-3 > dev-2 → 引擎非 pinger：除 Hello 外不发任何帧，静默对端的读环命运只由宽限决定。
    let e = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src,
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        fast_hb(), // stale_limit = 40ms × 3 = 120ms；backoff = 50ms（jitter ±30% → ≤65ms）
        ENGINE_PORT,
    );
    // start 前订阅：宽限期内任何 Online 事件都无从逃逸。
    let mut events = e.events();
    e.start();

    let (mut sock, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
        .await
        .expect("engine never dialed its roster peer")
        .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(3), decode(&mut sock))
        .await
        .expect("no hello on first dial");
    assert!(
        matches!(first, Ok(Some(Msg::Known(KnownMsg::Hello { .. })))),
        "expected hello, got {first:?}"
    );

    // (1)+(2)：从 Hello 落定起有界轮询。EOF = 引擎读环拆除（r/w 两半 drop → FIN）。
    let stale_limit = Duration::from_millis(120); // fast_hb：tick 40ms × miss_limit 3
    let t0 = Instant::now();
    let torn_down_at = loop {
        // (1) 快照口：宽限期 app_online 必须恒 false（attach 章不得翻转 online）。
        assert!(
            !online(&e, "dev-2"),
            "grace window flipped an app-silent dial link to Online — attach must not touch()"
        );
        // (1) 事件口：宽限期不得出现 Online(dev-2)。
        while let Ok(ev) = events.try_recv() {
            if let PeerEvent::Online(h) = ev {
                panic!("Online({h}) event during the grace window of an app-silent dial link");
            }
        }
        match tokio::time::timeout(Duration::from_millis(20), decode(&mut sock)).await {
            Err(_elapsed) => {} // 连接仍在、对端仍静默：宽限期内的正常态
            Ok(Ok(Some(m))) => panic!("silently-dialed peer unexpectedly replied {m:?}"),
            // EOF（干净关闭）或读错都意味着引擎侧两半已 drop = 读环已拆除。
            Ok(Ok(None)) | Ok(Err(_)) => break t0.elapsed(),
        }
        // (2) 上界：宽限必须终结——恰为一个 stale_limit 窗口 + 调度 slack；
        // 「永久新鲜」的回归会在这里被有界轮询炸掉，而不是空转到测试超时。
        assert!(
            t0.elapsed() < stale_limit + Duration::from_millis(1_000),
            "dial link never torn down — the staleness grace must be bounded to one window"
        );
    };
    // (2) 下界：拆除不得早于半个 stale_limit。前置 bug（attach 无章）里首拍即判死，
    // EOF 距 Hello 只有几 ms；正常宽限里 EOF 距 Hello ≈ 120ms − 写 Hello 的传输零头。
    assert!(
        torn_down_at >= Duration::from_millis(60),
        "link torn down after {torn_down_at:?} — that is immediate (pre-fix D2 bug: no grace \
         stamp in attach), not after one bounded stale_limit window"
    );

    // (3) 重拨：拆除 → supervisor 睡 backoff（≤65ms）→ 再拨。预算 = stale_limit + backoff + slack。
    let budget = stale_limit + Duration::from_millis(50) + Duration::from_millis(1_000);
    let (mut sock2, _) = match tokio::time::timeout(budget, listener.accept()).await {
        Err(_) => panic!("no redial within {budget:?} — supervisor must re-dial after the grace"),
        Ok(Err(err)) => panic!("second inbound connection failed: {err}"),
        Ok(Ok(pair)) => pair,
    };
    let second = tokio::time::timeout(Duration::from_secs(3), decode(&mut sock2))
        .await
        .expect("redial connected but never sent a hello");
    assert!(
        matches!(second, Ok(Some(Msg::Known(KnownMsg::Hello { .. })))),
        "expected hello on redial, got {second:?}"
    );
    // 第二轮宽限同样不得误报 Online（此刻对端依旧静默）。
    assert!(
        !online(&e, "dev-2"),
        "redial grace must not flip online either"
    );
    e.stop();
}

/// 退圈（或被移出）的设备必须**从快照里消失**，而不是留成一行 offline。
/// 设备轮实测到的反面形态：手机 11:04:38 退圈、服务端 devices 已只剩圈主、圈主也 poll 到了不含它的名单，
/// 那个常驻进程仍每 5s 打 `STATE dev-2 Phone offline rtt=110ms`，一直到进程被停掉（整份日志 1914 行）。
/// 根因是快照取法「名单 ∪ links.keys()」而 links 从不摘除——本测试钉的是修好之后的语义。
#[tokio::test]
async fn departed_peer_leaves_the_snapshot() {
    const P_A: u16 = 21056;
    const P_B: u16 = 21057;
    let hb = fast_hb();
    let addr_a: SocketAddr = format!("127.0.0.1:{P_A}").parse().unwrap();
    let addr_b: SocketAddr = format!("127.0.0.1:{P_B}").parse().unwrap();

    // A = dev-2（pinger，dev-2 < dev-3），名单可变；B = dev-3，静态名单即可。
    let src_a = MutablePeerSource::new(vec![("dev-3".into(), addr_b, "Mock-Three".into())]);
    let ea = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_a.clone(),
        LocalInfo {
            hostname: "dev-2".into(),
            display_name: "Two".into(),
        },
        hb.clone(),
        P_A,
    );
    let src_b = InMemoryPeerSource::new(vec![("dev-2".into(), addr_a, "Mock-Two".into())]);
    let eb = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_b,
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        hb.clone(),
        P_B,
    );
    ea.start();
    eb.start();

    // 先证明这条链路真的建起来过（不然是「从没出现过」的假绿）。
    wait_state(&ea, "dev-3", true).await;

    // 退圈：服务端删行 → 本机名单收缩；手机侧网络面随之拆除。
    ea.peers()
        .into_iter()
        .find(|p| p.hostname == "dev-3")
        .expect("dev-3 in roster before the exit");
    src_a.remove("dev-3");
    eb.stop();

    // 名单已不含它且链路已失联 ⇒ 快照里不该再有这一行（offline 也不行）。
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if !ea.peers().iter().any(|p| p.hostname == "dev-3") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "dev-3 已不在名单且已失联，却仍留在快照里（幽灵成员）"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    ea.stop();
}

/// 幽灵的第二种形态（M4d 真机轮 U86 实测）：链路摘了、后端快照也干净了，但**摘除本身不发事件**。
/// 手机上 `roster changed → v14`（09:20:47）→ 最后一次 `事件出界 peers:changed`（09:20:49）→
/// `链路移除 dev-1：失联且已不在名单`（09:20:50）——事件早于摘除 1.6s，摘除之后没有下一条事件。
/// app 的 peers 泵是「任一事件 → 全量快照」，没事件就不重取，界面上那颗灰节点一直挂到 81s 后仍在。
/// 上面的 `departed_peer_leaves_the_snapshot` 只能证后端快照，证不到出界这一环，所以另钉一条。
#[tokio::test]
async fn reaped_link_emits_removed_event() {
    const P_A: u16 = 21058;
    const P_B: u16 = 21059;
    let hb = fast_hb();
    let addr_a: SocketAddr = format!("127.0.0.1:{P_A}").parse().unwrap();
    let addr_b: SocketAddr = format!("127.0.0.1:{P_B}").parse().unwrap();

    let src_a = MutablePeerSource::new(vec![("dev-3".into(), addr_b, "Mock-Three".into())]);
    let ea = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_a.clone(),
        LocalInfo {
            hostname: "dev-2".into(),
            display_name: "Two".into(),
        },
        hb.clone(),
        P_A,
    );
    let src_b = InMemoryPeerSource::new(vec![("dev-2".into(), addr_a, "Mock-Two".into())]);
    let eb = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_b,
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        hb.clone(),
        P_B,
    );
    // 订阅早于摘除：真消费者（app 的 peers 泵）就是在这条通道上等「名单短了一条」。
    let mut rx = ea.events();
    ea.start();
    eb.start();
    wait_state(&ea, "dev-3", true).await;

    src_a.remove("dev-3");
    eb.stop();

    // 先等后端快照真的收缩，否则「没收到 Removed」可能只是摘除还没发生（假红）。
    let mut deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if !ea.peers().iter().any(|p| p.hostname == "dev-3") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "dev-3 仍留在快照里：摘除没发生，后面的出界断言无从谈起"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 收缩之后必须还有一条 Removed 出界。Removed 与摘除在同一次 check_staleness 里发生，
    // 所以这里不存在「事件已在缓冲里被错过」的窗口；先前那批 Online/Offline/Rtt 直接吞掉。
    deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
            Err(_) => {}
            Ok(Err(RecvError::Closed)) => panic!("事件通道提前 Closed：dev-3 的摘除送不到订阅者"),
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Ok(PeerEvent::Removed(h))) => {
                assert_eq!(h, "dev-3", "Removed 带错了 hostname");
                ea.stop();
                return;
            }
            Ok(Ok(_)) => {}
        }
        assert!(
            Instant::now() < deadline,
            "摘除后 2s 内没有 PeerEvent::Removed 出界 ⇒ 界面上的幽灵节点不会消失"
        );
    }
}

/// 名单收回 = 成员资格没了，可链路还活着——这是上一条测不到的形态（M4d 真机轮 U86 第二次实测）。
/// 手机上踢掉一台**仍在发帧**的设备：服务端 dev-2 行已删（DB 读数确认）、本机名单已收缩，
/// 但圈环上那颗节点从 01:48:22 一直活到采样结束（≥135s），RTT 每轮照常刷新——
/// 因为「失联 AND 不在名单」的与判据永远不成立：被踢方只要不主动拆机，链路就新鲜。
/// 判据换成名单权威：曾出现在名单里、如今不在 ⇒ 摘链路 + 出界，**不看新鲜度**；
/// 从未入过名单的对端（自报名、等 roster 刷新那台，spec §8.1）不受影响，仍能靠并集先露出来。
#[tokio::test]
async fn roster_revocation_drops_live_link() {
    const P_A: u16 = 21060;
    const P_B: u16 = 21061;
    let hb = fast_hb();
    let addr_a: SocketAddr = format!("127.0.0.1:{P_A}").parse().unwrap();
    let addr_b: SocketAddr = format!("127.0.0.1:{P_B}").parse().unwrap();

    let src_a = MutablePeerSource::new(vec![("dev-3".into(), addr_b, "Mock-Three".into())]);
    let ea = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_a.clone(),
        LocalInfo {
            hostname: "dev-2".into(),
            display_name: "Two".into(),
        },
        hb.clone(),
        P_A,
    );
    // 对端名单里一直有 dev-2 ⇒ 它照常应答 Ping，链路始终新鲜。这正是真机那一幕：
    // 被踢的 osctl 不会自己拆机，`eb.stop()` 一停就把「活着被收回」变成「失联」，测不到这一条。
    let src_b = InMemoryPeerSource::new(vec![("dev-2".into(), addr_a, "Mock-Two".into())]);
    let eb = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_b,
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        hb.clone(),
        P_B,
    );
    let mut rx = ea.events();
    ea.start();
    eb.start();
    wait_state(&ea, "dev-3", true).await;
    // 出向链路确实在跑（有 RTT）：后面「快照里再也没有它」才只能是摘除的结果，不是没连上。
    wait_state_rtt(&ea, "dev-3").await;

    src_a.remove("dev-3");

    let mut deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if !ea.peers().iter().any(|p| p.hostname == "dev-3") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "dev-3 已被名单收回却仍在快照里：链路新鲜就不摘 ⇒ 踢人方永远收敛不了"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
            Err(_) => {}
            Ok(Err(RecvError::Closed)) => panic!("事件通道提前 Closed：收回的链路摘除送不到订阅者"),
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Ok(PeerEvent::Removed(h))) => {
                assert_eq!(h, "dev-3", "Removed 带错了 hostname");
                ea.stop();
                eb.stop();
                return;
            }
            Ok(Ok(_)) => {}
        }
        assert!(
            Instant::now() < deadline,
            "名单收回后 2s 内没有 PeerEvent::Removed 出界 ⇒ 界面上的幽灵节点不会消失"
        );
    }
}

/// M4d U86 的第二条腿：名单收回**不能把重新入圈永久挡在门外**。
/// 摘除表项之外还要成立的是：那次正在跑的出向尝试会收尾（`wait_stale` 见表项消失/不再新鲜即 break），
/// supervisor 查到名单已无此机就退出并清 `peer_tasks`——否则 `ensure_supervisor` 见到同名永久 return，
/// 这台机器即使回到名单里也再没有出向 attempt，`send_on` 恒 Unreachable，踢人方看它只有「消失」没有「回来」。
/// 判据取 ping 通达而不是 `app_online`：对端的入向帧会把表项重新插回并把 online 置真，
/// 那半截不需要出向链路，用它做判据这条性质就白测了。
#[tokio::test]
async fn revoked_link_lets_a_rejoiner_dial_back() {
    const P_A: u16 = 21062;
    const P_B: u16 = 21063;
    let hb = fast_hb();
    let addr_a: SocketAddr = format!("127.0.0.1:{P_A}").parse().unwrap();
    let addr_b: SocketAddr = format!("127.0.0.1:{P_B}").parse().unwrap();

    let src_a = MutablePeerSource::new(vec![("dev-3".into(), addr_b, "Mock-Three".into())]);
    let ea = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_a.clone(),
        LocalInfo {
            hostname: "dev-2".into(),
            display_name: "Two".into(),
        },
        hb.clone(),
        P_A,
    );
    // 对端名单里一直有 dev-2：它既照常应答 Ping，也一直在往我们这头拨（入向帧会复活表项）。
    let src_b = InMemoryPeerSource::new(vec![("dev-2".into(), addr_a, "Mock-Two".into())]);
    let eb = ControlEngine::new(
        Arc::new(TcpTransport::new()),
        src_b,
        LocalInfo {
            hostname: "dev-3".into(),
            display_name: "Three".into(),
        },
        hb.clone(),
        P_B,
    );
    ea.start();
    eb.start();
    wait_state(&ea, "dev-3", true).await;
    wait_ping(&ea, "dev-3").await;

    src_a.remove("dev-3");
    // 先确证出向 attempt 已经随摘除收口（不如此，下面的「重新拨回来」无从谈起）。
    let gone_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if ea.ping("dev-3", Duration::from_millis(300)).await.is_err() {
            break;
        }
        assert!(Instant::now() < gone_deadline, "名单收回后出向链路还在被拨：ping 一个非成员");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 名单里重新出现（每 200ms 重发一次，复刻真实 roster poll 的节拍）⇒ 必须重新拨起来。
    let back = Instant::now() + Duration::from_secs(6);
    loop {
        src_a.re_add("dev-3", addr_b, "Mock-Three");
        if ea.ping("dev-3", Duration::from_millis(400)).await.is_ok() {
            break;
        }
        assert!(
            Instant::now() < back,
            "重新入圈后 6s 内拨不回来：摘除没终止那次尝试，supervisor 卡在 run_attempt 里占着 peer_tasks"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    ea.stop();
    eb.stop();
}

/// M4d N1：`stop()` 必须关掉 `PeerEvent` 广播通道，让每个订阅者拿到 `Closed` 而不是永远 await。
/// 不关的后果不是「少一条日志」：app 的 peers 泵按值持着 `Arc<ControlEngine>` 等在 `recv()` 上，
/// broadcast 只有在**所有** Sender 落掉后才 Closed，而唯一的 Sender 就住在这个 engine 里——
/// 于是泵永不退出 → engine 活 → `source`（`Arc<dyn PeerSource>`）活 → `RosterSync` 活 →
/// `revoked` 的 watch::Sender 活 → 被踢 watch 的 `changed()` 永不返 Err。
/// 每轮退圈/重入圈堆一条僵尸任务（`osnet/lib.rs` 的名单转发任务是同一条自指环，当年在
/// Android 反复起停时把进程卡死，修法也是「每条退出路径显式收口」）。
#[tokio::test]
async fn stop_closes_event_channel_for_subscribers() {
    let src = InMemoryPeerSource::new(vec![]);
    let e = accept_only(src, PORT_STOP);
    // 先取一份订阅（真实消费者就是 app 的 peers 泵：它拿的是订阅者，不是 Sender）。
    let mut rx = e.events();
    e.stop();
    // 有界等待：拿不到 Closed 就是「永远等在 recv() 上」的那个僵尸形态。
    let got = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("stop() 后 2s 内 recv() 必须返回，不能永远 await");
    assert!(
        matches!(got, Err(RecvError::Closed)),
        "stop() 后通道必须判 Closed，实际 {got:?}"
    );
}
