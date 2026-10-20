//! 端到端补链（spec §10 G2/G3/G4/G5/G6 的数据面真相）。
//! 三个对端 = 同一 Mesh 的三个 Peer：各自的 Store（inbox+outbox 同库，和真机一致）、
//! 各自的 ShareClient/Outbox，共享一张假名单。全员初始离线，用例自己决定谁上线。

mod common;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{fast_timeouts, reserve_port, sha, temp_dir, wait_listening, FakeResolver};
use osnet::control::LocalInfo;
// Transport 供假控制面 t.bind；Listener 不在列：accept 在 Box<dyn Listener> 上直接解析，
// 无需 trait 进作用域（零 warning 约束）。
use osnet::transport::{TcpTransport, Transport};
use osshare::client::{hash_file, Job, ShareClient};
use osshare::outbox::{is_terminal, Outbox, Target};
use osshare::server::ShareServer;
use osshare::store::{now_ms, InboxRow, OutRow, Store, TMP_DIR};
use osshare_proto::{
    decode as decode_control, encode as encode_control, KnownMsg, Msg, PROTO_VERSION, ShareToken,
};

const HOSTS: [&str; 3] = ["dev-1", "dev-2", "dev-3"];
const MIB: usize = 1024 * 1024;

struct Peer {
    host: String,
    dir: PathBuf,
    store: Arc<Store>,
    addr: SocketAddr,
    client: Arc<ShareClient>,
    outbox: Arc<Outbox>,
    /// None = 这台离线（没有接收端在听）；`bring_online` 起 ShareServer 并写名单。
    server: Mutex<Option<Arc<ShareServer>>>,
}

struct Mesh {
    peers: HashMap<String, Arc<Peer>>,
    resolver: Arc<FakeResolver>,
}

impl Mesh {
    async fn build(tag: &str) -> Mesh {
        let seed: Vec<(&str, Option<SocketAddr>)> = HOSTS.iter().map(|h| (*h, None)).collect();
        let resolver = FakeResolver::new(&seed); // 在名单里、不可达：全员离线
        let mut peers = HashMap::new();
        for host in HOSTS {
            let dir = temp_dir(&format!("mesh-{tag}-{host}"));
            let store = Arc::new(Store::open(&dir).await.unwrap().store);
            let port = reserve_port();
            let client = Arc::new(ShareClient::new(
                Arc::new(TcpTransport::new()),
                LocalInfo { hostname: host.into(), display_name: host.into() },
                fast_timeouts(),
            ));
            let outbox = Outbox::new(store.clone(), client.clone(), resolver.clone(), host.into());
            outbox.start(); // 常驻循环照跑：wake/退避/冲刷都是真实节律
            peers.insert(
                host.to_string(),
                Arc::new(Peer {
                    host: host.to_string(),
                    dir,
                    store,
                    addr: SocketAddr::from(([127, 0, 0, 1], port)),
                    client,
                    outbox,
                    server: Mutex::new(None),
                }),
            );
        }
        Mesh { peers, resolver }
    }

    fn peer(&self, host: &str) -> Arc<Peer> {
        self.peers.get(host).cloned().unwrap_or_else(|| panic!("mesh 里没有 {host}"))
    }

    fn addr(&self, host: &str) -> SocketAddr {
        self.peer(host).addr
    }

    /// 「这台上线了」：起接收端 + 名单里写进可达地址。
    /// 订正（控制器裁决 1）：brief 原样是 sync fn——`start_with` 只 spawn accept 环，
    /// current-thread 运行时上紧接着的 dial 对未 bind 的回环端口**立即**拿 ECONNREFUSED
    /// 且不产生 await 点（accept 任务还没被 poll 过），首次连接当场失败。
    /// 这正是 Task 5/6 用 `wait_listening` 钉过的同一个竞态（见其注释），故：
    /// 本函数改 async，起服后、写名单前 `wait_listening`。不改用生产侧 wait_ready API
    /// （那是 Task 10 的范围）。
    async fn bring_online(&self, host: &str) {
        let p = self.peer(host);
        {
            let mut slot = p.server.lock().unwrap();
            if slot.is_none() {
                *slot = Some(ShareServer::start_with(
                    Arc::new(TcpTransport::new()),
                    p.store.clone(),
                    p.addr.port(),
                    fast_timeouts(),
                ));
            }
        } // 锁不跨 await：出作用域即放
        wait_listening(p.addr.port()).await;
        self.resolver.set(host, Some(p.addr));
    }

    fn write_file(&self, host: &str, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.peer(host).dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    async fn inbox_count(&self, host: &str) -> usize {
        self.peer(host).store.inbox_list(None, 200, 0).await.unwrap().len()
    }

    async fn wait_inbox(&self, host: &str, id: &str) -> InboxRow {
        for _ in 0..100 {
            if let Some(row) = self.peer(host).store.inbox_get(id).await.unwrap() {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{host} 的收件箱 5s 内没出现 {id}");
    }

    async fn row(&self, host: &str, id: &str, target: &str) -> OutRow {
        self.peer(host)
            .store
            .outbox_get(id, target)
            .await
            .unwrap()
            .unwrap_or_else(|| panic!("{} 没有发往 {target} 的 outbox 行", self.peer(host).host))
    }

    async fn wait_row(&self, host: &str, id: &str, target: &str, want: &str) -> OutRow {
        for _ in 0..100 {
            let r = self.row(host, id, target).await;
            if r.state == want {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{} 发往 {target} 的行 5s 内没到 {want}", self.peer(host).host);
    }

    /// 本机 tmp 目录里的残留文件名（入库/rename 之后必须是空）。
    fn tmp_left(&self, host: &str) -> Vec<String> {
        let d = self.peer(host).dir.join(TMP_DIR);
        match std::fs::read_dir(&d) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// 中断后等 tmp 长度落定（连续两次 100ms 读数相同且 >0）再续传。
    /// 必须等：上一传的接收任务若还在吸残余 socket 缓冲，就和续传抢同一个 tmp。
    async fn wait_tmp_settled(&self, host: &str, id: &str) -> u64 {
        let path = self.peer(host).store.tmp_path(id).unwrap(); // Task 5 起 tmp_path 返 Result（id 消毒单点）
        let mut last = u64::MAX;
        for _ in 0..100 {
            let n = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if n == last && n > 0 {
                return n;
            }
            last = n;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("tmp 从未出现或长度一直不稳：{}", path.display());
    }
}

impl Drop for Mesh {
    fn drop(&mut self) {
        for p in self.peers.values() {
            p.outbox.stop();
            if let Some(s) = p.server.lock().unwrap().as_ref() {
                s.stop();
            }
        }
    }
}

/// 确定性内容：跨 64KiB 分片边界既不是常量也不是全零，续传/篡改用例才有分辨力。
fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| ((i * 31 + i / 7) % 251) as u8).collect()
}

fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// G1/G2 网内真相：双向都收得到，文本按字节数、文件按全量 sha 对账；重复送只 already_had。
#[tokio::test]
async fn text_and_file_roundtrip_between_two_nodes() {
    let m = Mesh::build("rt").await;
    m.bring_online("dev-1").await;
    m.bring_online("dev-2").await;
    const M4: usize = 4 * MIB;

    // 正向：dev-1 → dev-2 文本
    let text = Job::text("hello m2 mesh"); // 13 字节
    let rep = m.peer("dev-1").client.send(m.addr("dev-2"), &text).await.unwrap();
    assert!(rep.ok, "{:?}", rep.token);
    assert!(!rep.already_had);
    assert_eq!(rep.bytes_sent, 13);
    let row = m.wait_inbox("dev-2", text.id()).await;
    assert_eq!(row.kind, "text");
    assert_eq!(row.from_hostname, "dev-1"); // 身份只取 Hello 自报名
    assert_eq!(row.size, 13);
    assert_eq!(row.meta_json, serde_json::to_string(&text.item()).unwrap());

    // 幂等：同 id 再送一次只报 already_had，不再多一行
    let rep2 = m.peer("dev-1").client.send(m.addr("dev-2"), &text).await.unwrap();
    assert!(rep2.ok && rep2.already_had, "重复 id 应 already_had：{rep2:?}");
    assert_eq!(m.inbox_count("dev-2").await, 1);

    // 反向：dev-2 → dev-1 文件（G2 缩档；脚本档 256MB/1GB 同一条路径）
    let bytes = pattern(M4);
    let want = sha(&bytes);
    let src = m.write_file("dev-2", "4m.bin", &bytes);
    let file = Job::file(&src).await.unwrap();
    assert_eq!(file.total_size(), M4 as u64);
    assert_eq!(file.sha256_opt().unwrap(), want);
    let rep3 = m.peer("dev-2").client.send(m.addr("dev-1"), &file).await.unwrap();
    assert!(rep3.ok, "{:?}", rep3.token);
    assert_eq!(rep3.bytes_sent, M4 as u64);
    let got = m.wait_inbox("dev-1", file.id()).await;
    assert_eq!(got.kind, "file");
    assert_eq!(got.from_hostname, "dev-2");
    assert_eq!(got.size, M4 as i64);
    let blob = PathBuf::from(got.blob_path.clone().unwrap());
    assert_eq!(hash_file(&blob).await.unwrap(), (M4 as u64, want));
    assert_eq!(std::fs::read(&blob).unwrap(), bytes);
    assert!(m.tmp_left("dev-1").is_empty(), "rename 入库后 tmp 必须为空");
}

/// G3：发送中途把 send future 丢掉（等价于接收端进程被打断）→ 服务端留 tmp、不入半行；
/// 同一 Job 再送必须从 tmp 现有长度续传，offset>0 且补齐的字节数 = 总长-offset。
#[tokio::test]
async fn interrupted_file_resumes_from_nonzero_offset() {
    const M8: usize = 8 * MIB;
    const CUT: u64 = 2 * MIB as u64;
    let m = Mesh::build("resume").await;
    m.bring_online("dev-2").await;
    let bytes = pattern(M8);
    let src = m.write_file("dev-1", "cut.bin", &bytes);
    let job = Job::file(&src).await.unwrap();
    let client = m.peer("dev-1").client.clone();

    // 到 CUT 就发信号，让 select 丢掉 send future：两半随 future drop → 对端 EOF/断链
    let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
    let mut tx = Some(tx);
    tokio::select! {
        biased;
        _ = &mut rx => {}
        r = client.send_with(m.addr("dev-2"), &job, move |p| {
            if p >= CUT {
                if let Some(t) = tx.take() {
                    let _ = t.send(());
                }
            }
        }) => {
            // 一次都没 await 就传完了 = 没复现中断，用例前提不成立（8MiB 一定超环回缓冲）；
            // 反过来，自己先撞到写超时也算「中途结束」，下面用 tmp 长度证明确实只传了一半
            if let Ok(rep) = r {
                panic!("没截住：整传在到达 {CUT} 前就跑完了 {rep:?}");
            }
        },
    }

    let settled = m.wait_tmp_settled("dev-2", job.id()).await;
    assert!(settled > 0, "G3 门：中断必须留下可续的前缀，实为 {settled}");
    assert!(settled < M8 as u64, "tmp 是完整文件就说明根本没中断：{settled}");

    let rep = client.send(m.addr("dev-2"), &job).await.unwrap();
    assert!(rep.ok, "{:?}", rep.token);
    assert_eq!(rep.resumed_from, settled, "续传起点必须正好是 tmp 现有长度");
    assert_eq!(rep.bytes_sent, M8 as u64 - settled);
    let row = m.wait_inbox("dev-2", job.id()).await;
    let blob = PathBuf::from(row.blob_path.unwrap());
    assert_eq!(hash_file(&blob).await.unwrap(), (M8 as u64, sha(&bytes)));
    assert_eq!(m.inbox_count("dev-2").await, 1, "中断那一传绝不许留半行");
    assert!(m.tmp_left("dev-2").is_empty());
}

/// G4：Job 建好后源文件被就地同长度改写 → 声明 sha 违约。
/// 服务端删 tmp + `Ack{checksum}`，发送端整传重传一次仍违约 → `Report{ok:false, checksum}`，
/// 且收件箱与 tmp 双侧零改动（重传那一次也是整传：resumed_from=0）。
#[tokio::test]
async fn mutated_source_file_fails_checksum_and_touches_no_inbox() {
    let m = Mesh::build("tamper").await;
    m.bring_online("dev-2").await;
    let mut bytes = pattern(200_000);
    let src = m.write_file("dev-1", "mut.bin", &bytes);
    let job = Job::file(&src).await.unwrap(); // 入队即哈希：声明的是改写前的 sha
    bytes.iter_mut().for_each(|b| *b ^= 0x5a);
    std::fs::write(&src, &bytes).unwrap(); // 同长度改写：只有内容违约

    // 订正（控制器裁决 4，Task 6/7 评审结转）：整传重传**恰好一次**必须有界死——
    // 若 `send_with` 的单次 re-send `if` 退化成无界 `while`，它会永远重发下去。
    // 有界窗口让那个变异体干净地失败（panic），而不是把整个测试挂死。
    let rep = tokio::time::timeout(
        Duration::from_secs(10),
        m.peer("dev-1").client.send(m.addr("dev-2"), &job),
    )
    .await
    .expect("checksum 重传须在 10s 内终止：钉死「整传重传恰好一次」，不许无界循环")
    .unwrap();
    assert!(!rep.ok, "篡改后必须失败：{rep:?}");
    assert_eq!(rep.token, Some(ShareToken::Checksum));
    assert_eq!(rep.resumed_from, 0, "重传那一次是整传，不是续传");
    assert_eq!(rep.bytes_sent, 200_000);
    assert_eq!(m.inbox_count("dev-2").await, 0, "失配绝不入库（含重传那一次）");
    assert!(m.tmp_left("dev-2").is_empty(), "失配必须删 tmp");
}

/// G5 + G6：三人名单、dev-3 先离线 → 「发给全部」在 dev-1 展开成两行，
/// 一行 delivered、一行 queued(no-overlay-route) 且退避推到未来；
/// dev-3 上线 + wake_host → ≤5s 补达（事件驱动，不靠 30s 退避），且 dev-2 不被顺带重发。
#[tokio::test]
async fn three_node_mesh_partial_delivery_then_online_catchup() {
    let m = Mesh::build("g5g6").await;
    m.bring_online("dev-2").await; // dev-3 全程先离线
    let dev1 = m.peer("dev-1");

    let job = Job::text("broadcast");
    let targets = dev1.outbox.enqueue(&job, &Target::All).await.unwrap();
    assert_eq!(targets, vec!["dev-2".to_string(), "dev-3".to_string()], "All=名单去自己、按名有序");

    // start() 后 enqueue 内部的 wake 可能已经冲过一轮，故这里只保证「冲过」，不断言派发条数
    dev1.outbox.flush_once().await.unwrap();
    let r2 = m.wait_row("dev-1", job.id(), "dev-2", "delivered").await;
    assert_eq!(r2.attempts, 0, "一次成功不该有重试计数");
    assert!(r2.sent_at.is_some());
    assert_eq!(r2.error_token, None);

    let r3 = m.row("dev-1", job.id(), "dev-3").await;
    assert_eq!(
        (r3.state.as_str(), r3.error_token.as_deref(), r3.attempts),
        ("queued", Some("no-overlay-route"), 1),
        "离线行要如实停在 queued，不是假装成功也不是 failed"
    );
    assert!(r3.next_retry_at > now_ms(), "离线行必须被推到退避之后：{}", r3.next_retry_at);
    assert_eq!(m.inbox_count("dev-2").await, 1);
    assert_eq!(m.inbox_count("dev-3").await, 0, "没送达就是没送达，绝不进半截数据");

    // dev-3 上线。真链路里这一步由 PeerEvent::Online 触发 wake_host（Task 10 的 serve 里接线），
    // 脚本档 Task 13 走真事件；本任务只钉 outbox→client→server 的补达链路。
    m.bring_online("dev-3").await;
    let started = std::time::Instant::now();
    dev1.outbox.wake_host("dev-3");
    m.wait_row("dev-1", job.id(), "dev-3", "delivered").await;
    assert!(started.elapsed() < Duration::from_secs(5), "G5 补达超时：{:?}", started.elapsed());
    assert_eq!(m.inbox_count("dev-3").await, 1);

    // G6 的「独立」：给 dev-3 补达不许让 dev-2 再收一份或状态倒退
    let r2 = m.row("dev-1", job.id(), "dev-2").await;
    assert_eq!((r2.state.as_str(), r2.attempts), ("delivered", 0));
    assert_eq!(m.inbox_count("dev-2").await, 1);
}

/// 两端口误连（Global Constraints 的 7442/7443 分野）：把分享帧投给讲老 codec 的端口，
/// 控制面老 codec 必须解不出（不串流），分享客户端必须**快速**拿到终态 proto-mismatch——
/// 归成非终态的 send-closed 就等于让 outbox 无限重拨一个永远错的端口。
#[tokio::test]
async fn dialing_the_control_plane_port_is_a_proto_error_not_a_hang() {
    let m = Mesh::build("misconnect").await;
    let port = reserve_port();
    // 订正（控制器裁决 2）：bind 移到 spawn 之前——brief 原样把 bind 放在 spawned task 里，
    // current-thread 运行时上 client 的 dial 可能先于该任务首次 poll（回环 ECONNREFUSED
    // 不产生 await 点，同裁决 1 的竞态族）。这里**不能**用 wait_listening 代劳：它
    // dial-and-drop，而假控制面只 accept 一条连接——探针会占掉唯一名额，client 的
    // send 会拨到探针那条流上，「is_err」就变成完全另一个原因了。
    let t = TcpTransport::new();
    let mut lis = t.bind(port, Duration::from_secs(2)).await.expect("假控制面 bind");
    let (probe_tx, probe_rx) = tokio::sync::oneshot::channel::<bool>();
    let fake_control = tokio::spawn(async move {
        let (mut r, mut w) = lis.accept().await.expect("假控制面 accept");
        // 老 codec 读我们的 `[len][0x0B][json]`：长度不含 tag，于是 payload 首字节是 0x0B —— 必炸
        let parsed = decode_control(&mut r).await;
        let _ = probe_tx.send(parsed.is_err());
        // 按控制面形态回一帧老 Hello：`[u32 len][JSON]`，无 tag，JSON 首字节 `{`(0x7B)
        let hello = Msg::Known(KnownMsg::Hello {
            proto: PROTO_VERSION,
            hostname: "dev-9".into(),
            display_name: "Legacy".into(),
        });
        let _ = encode_control(&mut w, &hello).await;
        tokio::time::sleep(Duration::from_millis(400)).await; // 让对端读到再收口
    });

    let started = std::time::Instant::now();
    let e = m
        .peer("dev-1")
        .client
        .send(loopback(port), &Job::text("wrong plane"))
        .await
        .expect_err("投给控制面端口必须报错，不能当成送出去了");
    assert_eq!(e.token, ShareToken::ProtoMismatch, "{e:?}");
    assert!(is_terminal(e.token), "proto-mismatch 必须是终态，否则 outbox 无限重拨");
    assert_eq!(e.to_string(), "proto-mismatch", "P4：只有 token，不透传上游原文");
    assert!(started.elapsed() < Duration::from_secs(3), "不许挂死：{:?}", started.elapsed());
    assert!(probe_rx.await.unwrap(), "控制面老 codec 竟能解出分享帧 = 两端口会串流");
    fake_control.abort();
}
