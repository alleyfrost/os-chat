mod common;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use osnet::control::LocalInfo;
// Transport trait 不进作用域：Arc<TcpTransport> → Arc<dyn Transport> 的 unsizing 强制在
// callee 签名处解析，call site 只要 TcpTransport: Transport 成立即可（零 warning 约束，同 Task 6）。
use osnet::transport::TcpTransport;
use osshare::client::{Job, ShareClient};
use osshare::outbox::{
    backoff, backoff_ms, is_terminal, job_from_row, share_addr, Outbox, PeerResolver, StateEvent,
    Target,
};
use osshare::server::ShareServer;
use osshare::store::{now_ms, OutRow, OutState, Store};
use osshare_proto::ShareToken;
use tokio::sync::broadcast;

#[test]
fn backoff_is_30s_doubling_capped_at_600s() {
    // spec §5.2：min(30 * 2^(attempts-1), 600)
    let cases: [(i64, u64); 8] = [
        (0, 30), (1, 30), (2, 60), (3, 120), (4, 240), (5, 480), (6, 600), (40, 600),
    ];
    for (n, want) in cases {
        assert_eq!(backoff(n), Duration::from_secs(want), "attempts={n}");
        assert_eq!(backoff_ms(n), (want * 1000) as i64, "attempts={n}");
    }
}

#[test]
fn only_three_tokens_are_terminal() {
    assert!(is_terminal(ShareToken::Checksum));
    assert!(is_terminal(ShareToken::ProtoMismatch));
    assert!(is_terminal(ShareToken::StorageCorrupt));
    for t in [
        ShareToken::NoOverlayRoute, ShareToken::WriteTimeout, ShareToken::IdleTimeout,
        ShareToken::Busy, ShareToken::StorageIo, ShareToken::SendClosed, ShareToken::UnknownPeer,
    ] {
        assert!(!is_terminal(t), "{t:?} 必须可自动重发");
    }
}

#[test]
fn share_addr_uses_share_plane_port_not_ctrl_port() {
    let ip: std::net::Ipv4Addr = "10.77.0.9".parse().unwrap();
    assert_eq!(share_addr(ip).port(), osshare_proto::SHARE_PORT);
    assert_eq!(share_addr(ip).to_string(), "10.77.0.9:7443");
}

/// 测试用名单：可运行时翻在线/离线（真 roster 需要 intro-svc，本任务不该起服务器）。
struct FakeResolver {
    peers: Mutex<HashMap<String, Option<SocketAddr>>>,
}

impl FakeResolver {
    fn new(list: &[(&str, Option<SocketAddr>)]) -> Arc<Self> {
        let peers = list
            .iter()
            .map(|(h, a)| (h.to_string(), *a))
            .collect::<HashMap<_, _>>();
        Arc::new(Self { peers: Mutex::new(peers) })
    }
    fn set(&self, host: &str, addr: Option<SocketAddr>) {
        self.peers.lock().unwrap().insert(host.to_string(), addr);
    }
}

impl PeerResolver for FakeResolver {
    fn resolve(&self, hostname: &str) -> Option<SocketAddr> {
        *self.peers.lock().unwrap().get(hostname)?
    }
    fn hosts(&self) -> Vec<String> {
        let mut v: Vec<String> = self.peers.lock().unwrap().keys().cloned().collect();
        v.sort();
        v
    }
}

struct Node {
    send: Arc<Store>,
    recv: Arc<Store>,
    server: Arc<ShareServer>,
    resolver: Arc<FakeResolver>,
    outbox: Arc<Outbox>,
    rx: broadcast::Receiver<StateEvent>,
    dirs: Vec<PathBuf>,
    port: u16,
}

impl Node {
    async fn build(tag: &str) -> Node {
        let recv_dir = common::temp_dir(&format!("outb-{tag}-recv"));
        let send_dir = common::temp_dir(&format!("outb-{tag}-send"));
        let recv = Arc::new(Store::open(&recv_dir).await.unwrap().store);
        let send = Arc::new(Store::open(&send_dir).await.unwrap().store);
        let port = common::reserve_port();
        let server = ShareServer::start_with(
            Arc::new(TcpTransport::new()),
            recv.clone(),
            port,
            common::fast_timeouts(),
        );
        // brief 脚手架缺陷订正（同 Task 5/6）：start_with 只 spawn bind，回环上 tokio 对
        // 未监听端口立即 ECONNREFUSED（无 await 点）——首个派发会在 bind 完成前当场失败。
        common::wait_listening(port).await;
        let online = Some(SocketAddr::from(([127, 0, 0, 1], port)));
        let resolver = FakeResolver::new(&[
            ("dev-1", online), // 本机也在名单里：Target::All 必须排除
            ("dev-2", online),
            ("dev-3", online),
        ]);
        let client = Arc::new(ShareClient::new(
            Arc::new(TcpTransport::new()),
            LocalInfo { hostname: "dev-1".into(), display_name: "本机".into() },
            common::fast_timeouts(),
        ));
        let outbox = Outbox::new(send.clone(), client, resolver.clone(), "dev-1".into());
        let rx = outbox.subscribe();
        Node { send, recv, server, resolver, outbox, rx, dirs: vec![send_dir, recv_dir], port }
    }

    async fn row(&self, id: &str, target: &str) -> OutRow {
        self.send.outbox_get(id, target).await.unwrap().expect("应有 outbox 行")
    }

    /// 等指定 target 达到指定状态（中间事件允许出现，逐个吃掉）。
    async fn wait(&mut self, target: &str, want: OutState) -> StateEvent {
        for _ in 0..128 {
            let ev = tokio::time::timeout(Duration::from_secs(5), self.rx.recv())
                .await
                .unwrap_or_else(|_| panic!("5s 内没有 {target}→{want:?} 事件"))
                .expect("事件通道未关");
            if ev.target == target && ev.state == want {
                return ev;
            }
        }
        panic!("未等到 {target}→{want:?}");
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.outbox.stop();
        self.server.stop();
        for d in &self.dirs {
            std::fs::remove_dir_all(d).ok();
        }
    }
}

#[tokio::test]
async fn target_all_expands_one_row_per_peer_excluding_self() {
    let n = Node::build("expand").await;
    let job = Job::text("to all"); // 6 字节
    let hosts = n.outbox.enqueue(&job, &Target::All).await.unwrap();
    assert_eq!(hosts, vec!["dev-2".to_string(), "dev-3".to_string()], "self 必须排除");
    let rows = n.send.outbox_list().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.state == "queued" && r.attempts == 0 && r.total_size == 6));
    // 每行 meta_json 独立可还原成同一个 Job（id 以外无差异）
    for r in &rows {
        assert_eq!(job_from_row(r), Some(job.clone()));
    }
}

/// 裁决 1：`RosterSync::devices()` 不保证 hostname 唯一，而 `Store::outbox_enqueue` 的表
/// PRIMARY KEY 是 (id, target_hostname) 且 INSERT OR IGNORE 把 rows_affected==0 判成整批
/// storage-io 硬错——重复 hostname 必须在此展开时去重（首见序保留），否则一次正常「发给全部」
/// 会莫名排队失败。
struct DupResolver {
    list: Vec<String>,
    addr: Option<SocketAddr>,
}

impl PeerResolver for DupResolver {
    fn resolve(&self, hostname: &str) -> Option<SocketAddr> {
        if self.list.iter().any(|h| h == hostname) {
            self.addr
        } else {
            None
        }
    }
    fn hosts(&self) -> Vec<String> {
        self.list.clone()
    }
}

#[tokio::test]
async fn target_all_dedupes_repeated_hostnames_into_one_row_each() {
    let n = Node::build("dedupe").await;
    let dup = Arc::new(DupResolver {
        list: vec!["dev-2".into(), "dev-1".into(), "dev-3".into(), "dev-2".into()],
        addr: None,
    });
    let client = Arc::new(ShareClient::new(
        Arc::new(TcpTransport::new()),
        LocalInfo { hostname: "dev-1".into(), display_name: "本机".into() },
        common::fast_timeouts(),
    ));
    let ob = Outbox::new(n.send.clone(), client, dup, "dev-1".into());
    let job = Job::text("dup hosts");
    let hosts = ob.enqueue(&job, &Target::All).await.unwrap();
    assert_eq!(hosts, vec!["dev-2".to_string(), "dev-3".to_string()], "去重且保留首见序");
    assert_eq!(n.send.outbox_list().await.unwrap().len(), 2, "每主机恰一行，整批不得失败");
}

#[tokio::test]
async fn enqueue_to_a_device_that_is_not_in_the_circle_is_unknown_peer() {
    let n = Node::build("noself").await;
    // 名单只剩自己：Target::All 展开为空 → 明确报错且不留半行
    let solo = FakeResolver::new(&[("dev-1", None)]);
    let client = Arc::new(ShareClient::new(
        Arc::new(TcpTransport::new()),
        LocalInfo { hostname: "dev-1".into(), display_name: "本机".into() },
        common::fast_timeouts(),
    ));
    let ob = Outbox::new(n.send.clone(), client, solo, "dev-1".into());
    let err = ob.enqueue(&Job::text("x"), &Target::All).await.unwrap_err();
    assert_eq!(err.token, ShareToken::UnknownPeer);
    assert_eq!(n.send.outbox_list().await.unwrap().len(), 0, "报错不得留下半行");
    // 名单外的具名设备同样直接报错（离线但在名单里的设备走排队路径，见 offline 用例）
    let err2 = ob.enqueue(&Job::text("y"), &Target::One("dev-9".into())).await.unwrap_err();
    assert_eq!(err2.token, ShareToken::UnknownPeer);
}

#[tokio::test]
async fn online_peer_delivers_and_marks_row_delivered() {
    let mut n = Node::build("deliver").await;
    let job = Job::text("ship it"); // 7 字节
    n.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    assert!(n.outbox.flush_once().await.unwrap() >= 1);
    let ev = n.wait("dev-2", OutState::Delivered).await;
    assert_eq!(ev.id, job.id());
    assert!(ev.error_token.is_none());
    assert_eq!(ev.sent, Some(7));
    let row = n.row(job.id(), "dev-2").await;
    assert_eq!(row.state, "delivered");
    assert!(row.sent_at.is_some());
    assert_eq!(row.error_token, None);
    assert_eq!(n.recv.inbox_list(None, 10, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn offline_peer_stays_queued_with_backoff_and_token() {
    let mut n = Node::build("offline").await;
    n.resolver.set("dev-2", None);
    let job = Job::text("wait for me");
    n.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    n.outbox.flush_once().await.unwrap();
    let ev = n.wait("dev-2", OutState::Queued).await;
    assert_eq!(ev.error_token, Some(ShareToken::NoOverlayRoute));
    assert_eq!(ev.attempts, 1);
    let row = n.row(job.id(), "dev-2").await;
    assert_eq!(row.state, "queued");
    assert_eq!(row.attempts, 1);
    assert_eq!(row.error_token.as_deref(), Some("no-overlay-route"));
    let now = now_ms();
    assert!(row.next_retry_at > now, "退避必须把下次时刻推到未来：{}", row.next_retry_at);
    assert!(row.next_retry_at <= now + 31_000, "第一轮退避应约 30s，实为 {}", row.next_retry_at);
    // 未到时刻：再冲一次不该派发
    assert_eq!(n.outbox.flush_once().await.unwrap(), 0);
}

#[tokio::test]
async fn wake_host_flushes_before_the_backoff_window_closes() {
    // G5：对方上线（这里用 wake_host 模拟 PeerEvent::Online）→ ≤5s 送达，不等退避
    let mut n = Node::build("g5").await;
    n.outbox.start();
    n.resolver.set("dev-2", None);
    let job = Job::text("queue then flush");
    n.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    n.outbox.flush_once().await.unwrap();
    n.wait("dev-2", OutState::Queued).await;
    let row = n.row(job.id(), "dev-2").await;
    assert!(row.next_retry_at > now_ms(), "此刻还在 30s 退避窗口内");

    let online = Some(SocketAddr::from(([127, 0, 0, 1], n.port)));
    n.resolver.set("dev-2", online);
    let started = std::time::Instant::now();
    n.outbox.wake_host("dev-2");
    n.wait("dev-2", OutState::Delivered).await;
    assert!(started.elapsed() < Duration::from_secs(5), "G5 超时：{:?}", started.elapsed());
    assert_eq!(n.row(job.id(), "dev-2").await.state, "delivered");
}

#[tokio::test]
async fn terminal_checksum_fails_the_row_without_endless_retry() {
    // 源文件真实存在但 sha256 故意写错 → 服务端两次都判 checksum → 终态 failed
    let mut n = Node::build("terminal").await;
    let dir = common::temp_dir("outb-terminal-src");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bad.dat");
    std::fs::write(&path, vec![7u8; 200_000]).unwrap();
    let mut job = Job::file(&path).await.unwrap();
    match &mut job {
        Job::File { sha256, .. } => *sha256 = "0".repeat(64),
        _ => unreachable!(),
    }
    n.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    n.outbox.flush_once().await.unwrap();
    let ev = n.wait("dev-2", OutState::Failed).await;
    assert_eq!(ev.error_token, Some(ShareToken::Checksum));
    assert_eq!(n.row(job.id(), "dev-2").await.state, "failed");
    assert_eq!(n.recv.inbox_list(None, 10, 0).await.unwrap().len(), 0, "坏文件绝不进 inbox");
    // 终态行不再被任何一轮冲刷派发
    assert_eq!(n.outbox.flush_once().await.unwrap(), 0);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn retry_now_clears_backoff_and_delivers() {
    // UI「重发」口：行退回 queued(attempts=0, next_retry_at=0) 并立刻可派，不用等 30s
    let mut n = Node::build("retry").await;
    n.resolver.set("dev-2", None);
    let job = Job::text("retry me");
    n.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    n.outbox.flush_once().await.unwrap();
    n.wait("dev-2", OutState::Queued).await;
    let row = n.row(job.id(), "dev-2").await;
    assert_eq!(row.attempts, 1);
    assert!(row.next_retry_at > now_ms(), "重发前应在退避窗口内");

    n.outbox.retry(job.id(), "dev-2").await.unwrap();
    let row = n.row(job.id(), "dev-2").await;
    assert_eq!((row.state.as_str(), row.attempts, row.next_retry_at), ("queued", 0, 0));
    assert_eq!(row.error_token, None, "retry_now 必须清掉旧 token");

    n.resolver.set("dev-2", Some(SocketAddr::from(([127, 0, 0, 1], n.port))));
    assert!(n.outbox.flush_once().await.unwrap() >= 1, "retry 的 wake_host 应把行送进定向冲刷");
    n.wait("dev-2", OutState::Delivered).await;
    assert_eq!(n.recv.inbox_list(None, 10, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn progress_events_are_monotonic_and_delivered_carries_total() {
    let mut n = Node::build("progress").await;
    let dir = common::temp_dir("outb-progress-src");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("big.dat");
    let bytes: Vec<u8> = (0..1_500_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(&path, &bytes).unwrap();
    let job = Job::file(&path).await.unwrap();
    n.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    n.outbox.flush_once().await.unwrap();
    let mut seen: Vec<u64> = Vec::new();
    let mut done = false;
    for _ in 0..512 {
        let ev = tokio::time::timeout(Duration::from_secs(10), n.rx.recv())
            .await
            .expect("传输应在 10s 内落定")
            .expect("通道未关");
        if ev.target != "dev-2" {
            continue;
        }
        match (ev.state, ev.sent) {
            (OutState::Sending, Some(sent)) => seen.push(sent),
            (OutState::Delivered, Some(sent)) => {
                assert_eq!(sent, bytes.len() as u64, "送达事件的字节数必须等于总长");
                done = true;
                break;
            }
            (other, _) => panic!("意外状态 {other:?}"),
        }
    }
    assert!(done, "没等到 delivered 事件");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "进度不得回退：{seen:?}");
    assert!(seen.iter().all(|s| *s <= bytes.len() as u64), "进度不得超过总长：{seen:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// ≤10Hz 是结构性保证（`publish_progress` 的 `PROGRESS_MIN_INTERVAL` 门），
/// 不在单测里做墙上时钟计数断言；真机采样归 Task 13 的 G7 段。
#[test]
fn progress_throttle_constant_is_100ms() {
    assert_eq!(osshare::outbox::PROGRESS_MIN_INTERVAL, Duration::from_millis(100));
}
