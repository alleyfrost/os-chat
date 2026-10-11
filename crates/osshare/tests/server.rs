mod common;

use common::{fast_timeouts, reserve_port, FAST};
use osshare::server::{InboxNew, ShareServer};
// 订正：brief 原文 import 了 store::{InboxRow, OutRow, OutState}，但本文件测试体从未引用——
// 「cargo check -p osshare --all-targets 零 warning」是全局约束，未使用 import 必须删，只留 Store。
use osshare::store::Store;
use osshare_proto::{
    encode_frame, PROTO_VERSION, ShareFrame, ShareItem, ShareMsg, ShareToken, TAG_JSON, MAX_CHUNK,
};
use osnet::transport::{BoxedRead, BoxedWrite, TcpTransport, Transport};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;

struct Node {
    store: Arc<Store>,
    server: Arc<ShareServer>,
    port: u16,
    dir: std::path::PathBuf,
}

async fn node() -> Node {
    let dir = common::temp_dir("srv");
    let store = Arc::new(Store::open(&dir).await.unwrap().store);
    let port = reserve_port();
    let server = ShareServer::start_with(
        Arc::new(TcpTransport::new()),
        store.clone(),
        port,
        fast_timeouts(),
    );
    // 订正：spawn 的 accept 环未必先于首次 dial 完成 bind（见 common::wait_listening 注释）
    common::wait_listening(port).await;
    Node { store, server, port, dir }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.server.stop();
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// 裸帧客户端：拨上去按序写帧，返回 (读半, 写半) 由调用方继续驱动。
async fn dial(port: u16) -> (BoxedRead, BoxedWrite) {
    let t = TcpTransport::new();
    t.dial(format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_secs(2))
        .await
        .unwrap()
}

fn hello(proto: u8) -> ShareMsg {
    ShareMsg::Hello { proto, hostname: "dev-9".into(), display_name: "Sender".into() }
}

fn meta_text(id: &str, body: &str) -> ShareMsg {
    ShareMsg::ShareMeta {
        id: id.into(),
        item: ShareItem::Known(osshare_proto::KnownShareItem::Text { body: body.into() }),
        total_size: body.len() as u64,
        sha256: None,
        created_at: 1,
    }
}

async fn write(w: &mut BoxedWrite, msg: &ShareMsg) {
    encode_frame(w, &ShareFrame::Msg(msg.clone())).await.unwrap();
}

async fn read(r: &mut BoxedRead) -> ShareMsg {
    match osshare::wire::recv_frame(r, Duration::from_secs(2)).await.unwrap() {
        Some(ShareFrame::Msg(m)) => m,
        other => panic!("期望 JSON 帧，实为 {other:?}"),
    }
}

async fn ack(r: &mut BoxedRead) -> (bool, bool, Option<ShareToken>) {
    match read(r).await {
        ShareMsg::Ack { ok, already_had, error } => (ok, already_had, error),
        m => panic!("期望 Ack，实为 {m:?}"),
    }
}

#[tokio::test]
async fn text_transfer_inserts_once_and_second_is_already_had() {
    let n = node().await;
    let mut ev = n.server.subscribe();

    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    write(&mut w, &meta_text("t1", "hello share")).await;
    write(&mut w, &ShareMsg::End).await;
    assert_eq!(ack(&mut r).await, (true, false, None));
    drop((r, w));

    // 订正：显式标注 InboxNew——brief import 了它但原文只在类型推导里出现，
    // 不加标注就是 unused_imports（零 warning 约束）；标注顺带钉死 Produce 路径。
    let got: InboxNew = ev.recv().await.unwrap();
    assert_eq!((got.id.as_str(), got.kind.as_str(), got.from_hostname.as_str()), ("t1", "text", "dev-9"));
    assert_eq!(got.size, 11);

    // 同 id 重传：already_had，行数不变
    let (mut r2, mut w2) = dial(n.port).await;
    write(&mut w2, &hello(PROTO_VERSION)).await;
    write(&mut w2, &meta_text("t1", "hello share")).await;
    write(&mut w2, &ShareMsg::End).await;
    assert_eq!(ack(&mut r2).await, (true, true, None));
    drop((r2, w2));
    assert_eq!(n.store.inbox_list(None, 50, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn proto_mismatch_acks_and_stores_nothing() {
    let n = node().await;
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION + 7)).await;
    let (ok, had, err) = ack(&mut r).await;
    assert!(!ok && !had);
    assert_eq!(err, Some(ShareToken::ProtoMismatch));
    match read(&mut r).await {
        ShareMsg::Bye { .. } => {}
        m => panic!("proto 不匹配必须收 Bye，实为 {m:?}"),
    }
    drop((r, w));
    assert!(n.store.inbox_list(None, 10, 0).await.unwrap().is_empty());
}

#[tokio::test]
async fn unknown_item_kind_is_stored_as_unknown_not_dropped() {
    let n = node().await;
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    // 手写未来 kind：解码落 ShareItem::Unknown
    let raw = serde_json::json!({
        "type": "share_meta", "id": "u1", "item": {"kind": "clipboard", "text": "hi"},
        "total_size": 0, "sha256": null, "created_at": 1
    });
    let bytes = serde_json::to_vec(&raw).unwrap();
    use tokio::io::AsyncWriteExt;
    w.write_all(&(bytes.len() as u32).to_be_bytes()).await.unwrap();
    w.write_all(&[TAG_JSON]).await.unwrap();
    w.write_all(&bytes).await.unwrap();
    // 订正：brief 原文 `w.flush().await;` 丢弃 Result → unused_must_use（零 warning 约束）；
    // unwrap 不弱化断言——flush 失败本就应让测试红。
    w.flush().await.unwrap();
    write(&mut w, &ShareMsg::End).await;
    assert_eq!(ack(&mut r).await, (true, false, None));
    drop((r, w));
    let row = n.store.inbox_get("u1").await.unwrap().unwrap();
    assert_eq!(row.kind, "unknown");
    assert!(row.meta_json.contains("clipboard"), "原文必须保留：{}", row.meta_json);
}

fn sha_hex(b: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b);
    h.finalize().iter().map(|x| format!("{x:02x}")).collect()
}

async fn file_handshake(
    r: &mut BoxedRead,
    w: &mut BoxedWrite,
    id: &str,
    content: &[u8],
    name: &str,
) -> u64 {
    write(w, &hello(PROTO_VERSION)).await;
    write(
        w,
        &ShareMsg::ShareMeta {
            id: id.into(),
            item: ShareItem::Known(osshare_proto::KnownShareItem::File {
                name: name.into(),
                size: content.len() as u64,
                sha256: sha_hex(content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha_hex(content)),
            created_at: 1,
        },
    )
    .await;
    assert_eq!(ack(r).await, (true, false, None));
    write(w, &ShareMsg::ResumeFor { id: id.into() }).await;
    match read(r).await {
        ShareMsg::Resume { offset } => offset,
        m => panic!("期望 Resume，实为 {m:?}"),
    }
}

async fn stream_from(w: &mut BoxedWrite, content: &[u8], offset: u64) {
    let mut at = offset as usize;
    while at < content.len() {
        let end = (at + MAX_CHUNK).min(content.len());
        osshare::wire::send_bin(w, FAST, &content[at..end]).await.unwrap();
        at = end;
    }
    write(w, &ShareMsg::End).await;
}

#[tokio::test]
async fn file_transfer_commits_blob_and_clears_tmp() {
    let n = node().await;
    let content: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let (mut r, mut w) = dial(n.port).await;
    let offset = file_handshake(&mut r, &mut w, "f1", &content, "big.bin").await;
    assert_eq!(offset, 0, "无 tmp 时 offset 必须 0");
    stream_from(&mut w, &content, offset).await;
    assert_eq!(ack(&mut r).await, (true, false, None));
    drop((r, w));

    let row = n.store.inbox_get("f1").await.unwrap().unwrap();
    assert_eq!(row.kind, "file");
    assert_eq!(row.size, content.len() as i64);
    let blob = std::path::PathBuf::from(row.blob_path.clone().unwrap());
    assert_eq!(std::fs::read(&blob).unwrap(), content);
    assert!(!n.store.tmp_path("f1").unwrap().exists(), "入库后 tmp 必须已 rename 走");
    assert_eq!(blob.file_name().unwrap(), "big.bin");
}

/// G3 的机制内核：已有 tmp 前缀 → 回 Resume{offset=前缀长} → 全量 hash 仍成立。
#[tokio::test]
async fn resume_from_existing_tmp_hashes_full_prefix() {
    let n = node().await;
    let content: Vec<u8> = (0..300_000u32).map(|i| (i % 197) as u8).collect();
    let half = 120_000usize;
    // 订正：std::fs::write 是同步函数，brief 原文对其 `.await`（E0277 不可能编译）；
    // 去掉 await，语义不变——写入仍在握手前同步完成。
    std::fs::write(n.store.tmp_path("f2").unwrap(), &content[..half]).unwrap();

    let (mut r, mut w) = dial(n.port).await;
    let offset = file_handshake(&mut r, &mut w, "f2", &content, "part.bin").await;
    assert_eq!(offset, half as u64, "续传起点必须等于既有 tmp 长度");
    stream_from(&mut w, &content, offset).await;
    assert_eq!(ack(&mut r).await, (true, false, None));
    drop((r, w));

    let row = n.store.inbox_get("f2").await.unwrap().unwrap();
    assert_eq!(std::fs::read(row.blob_path.unwrap()).unwrap(), content, "全量校验通过才入库");
}

/// 校验失配：删 tmp、不入库、Ack{checksum}（G4 接收侧半）。
#[tokio::test]
async fn checksum_mismatch_drops_tmp_and_stores_nothing() {
    let n = node().await;
    let content: Vec<u8> = vec![9u8; 70_000];
    let (mut r, mut w) = dial(n.port).await;
    let offset = file_handshake(&mut r, &mut w, "f3", &content, "x.bin").await;
    // 故意写坏尾段
    let mut bad = content.clone();
    let i = bad.len() - 10;
    bad[i] = bad[i].wrapping_add(1);
    stream_from(&mut w, &bad, offset).await;
    let (ok, had, err) = ack(&mut r).await;
    assert!(!ok && !had);
    assert_eq!(err, Some(ShareToken::Checksum));
    drop((r, w));
    assert!(!n.store.tmp_path("f3").unwrap().exists(), "失配必须删 tmp");
    assert!(n.store.inbox_get("f3").await.unwrap().is_none(), "失配绝不入库");
}

#[tokio::test]
async fn ninth_concurrent_transfer_is_busy() {
    let n = node().await;
    let content: Vec<u8> = vec![1u8; 200_000];
    let mut hold: Vec<(BoxedRead, BoxedWrite)> = Vec::new();
    for i in 0..osshare::wire::MAX_CONCURRENT_TRANSFERS {
        let (mut r, mut w) = dial(n.port).await;
        let id = format!("busy{i}");
        file_handshake(&mut r, &mut w, &id, &content, "h.bin").await;
        hold.push((r, w)); //  permit 仍在手上：只握手不写数据
    }
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    write(
        &mut w,
        &ShareMsg::ShareMeta {
            id: "busy-9".into(),
            item: ShareItem::Known(osshare_proto::KnownShareItem::File {
                name: "h.bin".into(),
                size: content.len() as u64,
                sha256: sha_hex(&content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha_hex(&content)),
            created_at: 1,
        },
    )
    .await;
    let (ok, _, err) = ack(&mut r).await;
    assert!(!ok);
    assert_eq!(err, Some(ShareToken::Busy), "超出 8 路必须 busy 快速失败");
    drop((r, w));
    drop(hold);
}

/// 半途中断（发送端 drop）→ 已写的 tmp 保留供续传，且不入库。
#[tokio::test]
async fn aborted_transfer_keeps_tmp_for_resume() {
    let n = node().await;
    let content: Vec<u8> = vec![3u8; 200_000];
    let (mut r, mut w) = dial(n.port).await;
    file_handshake(&mut r, &mut w, "f4", &content, "z.bin").await;
    osshare::wire::send_bin(&mut w, FAST, &content[..50_000]).await.unwrap();
    drop((r, w)); // 连接断
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(std::fs::read(n.store.tmp_path("f4").unwrap()).unwrap().len(), 50_000,
        "中断进度必须留在 tmp（G3 前提）");
    assert!(n.store.inbox_get("f4").await.unwrap().is_none());
}

/// 控制器裁决 1（Task 3 评审 deferred minor 在此落地）：`ShareMeta.id` 是 peer 可控的
/// 存储路径组件——`{id}.part` 与 `blobs/<id>/<name>` 直接拼接时 `../../evil` 能写穿
/// tmp/blobs 之外。消毒收口在 Store（唯一拼路径处），非法 id 走 server 既有错误路径：
/// Ack{ok:false,error:<既有 token>}、不入库、不在 tmp/ 与 blobs/ 之外创建任何文件、不崩。
#[tokio::test]
async fn traversal_id_rejected_without_files_outside_store_dirs() {
    let n = node().await;
    let content: Vec<u8> = vec![7u8; 60_000];
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    write(
        &mut w,
        &ShareMsg::ShareMeta {
            id: "../../evil".into(),
            item: ShareItem::Known(osshare_proto::KnownShareItem::File {
                name: "e.bin".into(),
                size: content.len() as u64,
                sha256: sha_hex(&content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha_hex(&content)),
            created_at: 1,
        },
    )
    .await;
    let (ok, had, err) = ack(&mut r).await;
    assert!(!ok && !had, "非法 id 必须整传拒绝");
    // P4：只能出既有 kebab-case 词表。拒绝发生在 Store 的路径装配层 → 诚实归类 StorageIo，
    // 不得为此新增 token（brief 的 ShareToken 词表冻结为 10 个）。
    assert_eq!(err, Some(ShareToken::StorageIo));
    drop((r, w));

    // 越界落点逐一验伪：未经消毒时 tmp 会写成 <tmp根>/evil.part、blobs 会写成 <tmp根>/evil/<name>
    let base = std::env::temp_dir();
    assert!(!base.join("evil.part").exists(), "id 消毒失守：tmp 拼路径写到了 store 目录之外");
    assert!(!base.join("evil").exists(), "id 消毒失守：blobs 拼路径写到了 store 目录之外");
    // 目录内也没碰：tmp/ 与 blobs/ 必须原样是空的
    assert_eq!(std::fs::read_dir(n.dir.join("tmp")).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(n.dir.join("blobs")).unwrap().count(), 0);
    // 不入库
    assert!(n.store.inbox_list(None, 10, 0).await.unwrap().is_empty());
}

/// 名单里不存在的 from_display 回落 Hello 自报名（spec §4.2 身份口径）。
#[tokio::test]
async fn from_display_defaults_to_hello_self_report() {
    let n = node().await;
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    write(&mut w, &meta_text("d1", "x")).await;
    write(&mut w, &ShareMsg::End).await;
    ack(&mut r).await;
    drop((r, w));
    let row = n.store.inbox_get("d1").await.unwrap().unwrap();
    assert_eq!((row.from_hostname.as_str(), row.from_display.as_str()), ("dev-9", "Sender"));
}
