//! ControlEngine 语义测试：TcpTransport 走回环，快心跳参数（tick 40ms）。
//! 验收本体 = heartbeat_online_offline_and_rtt 的 4 断言链路（brief Step 2）。

use osnet::control::{ControlEngine, HeartbeatConfig, LocalInfo, PeerEvent, PeerSource};
use osnet::transport::{TcpTransport, Transport};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

// 独立端口段，避开 21001/21011/11010（dataplane/toml 测试）与 17540（intro-svc）。
const PORT_A1: u16 = 21041;
const PORT_B1: u16 = 21042;
const PORT_A2: u16 = 21043;
const PORT_B2: u16 = 21044;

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
                    Ok(PeerEvent::Rtt(..)) | Err(_) => continue,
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
