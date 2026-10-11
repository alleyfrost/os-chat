mod common;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use osnet::control::LocalInfo;
// Transport trait 无需进作用域：Arc<TcpTransport> → Arc<dyn Transport> 的 unsizing 强制
// 在 callee 签名处解析，call site 只要 TcpTransport: Transport 成立即可（零 warning 约束）。
use osnet::transport::TcpTransport;
use osshare::client::{hash_file, new_id, Job, ShareClient};
use osshare::server::ShareServer;
use osshare::store::Store;
use osshare_proto::{KnownShareItem, ShareItem};
use sha2::{Digest, Sha256};

struct Node {
    store: Arc<Store>,
    server: Arc<ShareServer>,
    port: u16,
    dir: PathBuf,
}

async fn node() -> Node {
    let dir = common::temp_dir("cli");
    let store = Arc::new(Store::open(&dir).await.unwrap().store);
    let port = common::reserve_port();
    let server = ShareServer::start_with(
        Arc::new(TcpTransport::new()),
        store.clone(),
        port,
        common::fast_timeouts(),
    );
    // brief 缺陷订正：start_with 只 spawn bind，回环上 tokio 对未监听端口立即
    // ECONNREFUSED（无 await 点）——拨号方会在 bind 完成前当场失败。等 accept 环就绪。
    common::wait_listening(port).await;
    Node { store, server, port, dir }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.server.stop();
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

fn dst(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn client() -> ShareClient {
    ShareClient::new(
        Arc::new(TcpTransport::new()),
        LocalInfo { hostname: "dev-1".into(), display_name: "MBA".into() },
        common::fast_timeouts(),
    )
}

fn write_at(dir: &std::path::Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[tokio::test]
async fn text_lands_in_inbox_with_sender_identity() {
    let n = node().await;
    let job = Job::text("hello m2");
    let rep = client().send(dst(n.port), &job).await.unwrap();
    assert!(rep.ok, "{:?}", rep.token);
    assert!(!rep.already_had);
    assert_eq!(rep.id, job.id());
    assert_eq!(rep.resumed_from, 0);
    assert_eq!(rep.bytes_sent, 8);
    let row = n.store.inbox_get(job.id()).await.unwrap().expect("inbox 应有行");
    assert_eq!(row.kind, "text");
    assert_eq!(row.from_hostname, "dev-1");
    assert_eq!(row.from_display, "MBA");
    assert_eq!(row.size, 8);
    assert_eq!(row.meta_json, serde_json::to_string(&job.item()).unwrap());
}

#[tokio::test]
async fn same_id_resend_is_already_had_and_makes_no_second_row() {
    let n = node().await;
    let job = Job::text("dup");
    let c = client();
    assert!(c.send(dst(n.port), &job).await.unwrap().ok);
    let rep = c.send(dst(n.port), &job).await.unwrap();
    assert!(rep.ok && rep.already_had, "重复 id 应 already_had：{rep:?}");
    assert_eq!(n.store.inbox_list(None, 10, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn file_bytes_land_in_blob_and_sha_matches_source() {
    let n = node().await;
    let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect(); // > 4 片
    let path = write_at(&n.dir, "bin.dat", &bytes);
    let job = Job::file(&path).await.unwrap();
    assert_eq!(job.total_size(), bytes.len() as u64);
    assert_eq!(job.sha256_opt().unwrap(), sha(&bytes));

    let mut seen = Vec::new();
    let rep = client()
        .send_with(dst(n.port), &job, |p| seen.push(p))
        .await
        .unwrap();
    assert!(rep.ok, "{:?}", rep.token);
    assert_eq!(rep.bytes_sent, bytes.len() as u64);
    // 进度单调、末值 = 总长
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "进度必须单调：{seen:?}");
    assert_eq!(*seen.last().unwrap(), bytes.len() as u64);

    let row = n.store.inbox_get(job.id()).await.unwrap().expect("file 应入库");
    assert_eq!(row.kind, "file");
    assert_eq!(row.size, bytes.len() as i64);
    let blob = PathBuf::from(row.blob_path.clone().unwrap());
    assert_eq!(std::fs::read(&blob).unwrap(), bytes);
    assert!(!n.store.tmp_path(job.id()).unwrap().exists(), "入库后 tmp 必须消失（rename）");
}

#[tokio::test]
async fn resume_uses_seeded_tmp_prefix_and_reports_offset() {
    let n = node().await;
    let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 199) as u8).collect();
    let id = new_id();
    // 服务端已有前 65536 字节的 tmp：客户端必须 seek 过去，只补尾部
    std::fs::write(n.store.tmp_path(&id).unwrap(), &bytes[..65_536]).unwrap();
    let path = write_at(&n.dir, "resume.bin", &bytes);
    let job = Job::File {
        id: id.clone(),
        name: "resume.bin".into(),
        path: path.to_string_lossy().to_string(),
        total_size: bytes.len() as u64,
        sha256: sha(&bytes),
    };
    let rep = client().send(dst(n.port), &job).await.unwrap();
    assert!(rep.ok, "{:?}", rep.token);
    assert_eq!(rep.resumed_from, 65_536);
    assert_eq!(rep.bytes_sent, (bytes.len() - 65_536) as u64);
    let row = n.store.inbox_get(&id).await.unwrap().expect("续传完成应入库");
    assert_eq!(std::fs::read(PathBuf::from(row.blob_path.unwrap())).unwrap(), bytes);
}

#[tokio::test]
async fn checksum_mismatch_drops_tmp_and_retransmits_full_once() {
    let n = node().await;
    let bytes: Vec<u8> = (0..120_000u32).map(|i| (i % 97) as u8).collect();
    let id = new_id();
    // 坏 tmp：前缀是别的内容 → 拼接后全量 sha 必失配 → 服务端删 tmp + Ack{checksum}
    std::fs::write(n.store.tmp_path(&id).unwrap(), vec![0u8; 70_000]).unwrap();
    let path = write_at(&n.dir, "fix.bin", &bytes);
    let job = Job::File {
        id: id.clone(),
        name: "fix.bin".into(),
        path: path.to_string_lossy().to_string(),
        total_size: bytes.len() as u64,
        sha256: sha(&bytes),
    };
    let rep = client().send(dst(n.port), &job).await.unwrap();
    // 重传那一次的结果：整传（resumed_from 0）且成功
    assert!(rep.ok, "checksum 后应有一次整传重传成功：{:?}", rep.token);
    assert_eq!(rep.resumed_from, 0);
    assert_eq!(rep.bytes_sent, bytes.len() as u64);
    assert_eq!(n.store.inbox_list(None, 10, 0).await.unwrap().len(), 1, "重传不得产生第二行");
}

#[tokio::test]
async fn refusing_peer_maps_to_no_overlay_route() {
    // 预留但没人监听的端口 → TcpTransport 报 Unreachable → token no-overlay-route
    let port = common::reserve_port();
    let job = Job::text("nobody home");
    let err = client().send(dst(port), &job).await.unwrap_err();
    assert_eq!(err.token, osshare_proto::ShareToken::NoOverlayRoute);
    // P4：Display 只有 token，不带上游原文
    assert_eq!(err.to_string(), "no-overlay-route");
}

#[tokio::test]
async fn hash_file_matches_known_vector() {
    let dir = common::temp_dir("hash");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("abc");
    std::fs::write(&p, b"abc").unwrap();
    let (size, hex) = hash_file(&p).await.unwrap();
    assert_eq!(size, 3);
    assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn job_item_roundtrips_known_kinds() {
    let t = Job::text("x");
    assert_eq!(t.item(), ShareItem::Known(KnownShareItem::Text { body: "x".into() }));
    assert_eq!(t.kind(), "text");
    assert_eq!(t.total_size(), 1);
    assert_eq!(t.sha256_opt(), None);
}
