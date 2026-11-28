mod common;

use common::{fast_timeouts, reserve_port, sha, FAST};
use osshare::server::{InboxNew, ShareServer};
// 订正：brief 原文 import 了 store::{InboxRow, OutRow, OutState}，但本文件测试体从未引用——
// 「cargo check -p osshare --all-targets 零 warning」是全局约束，未使用 import 必须删，只留 Store。
use osshare::store::Store;
use osshare_proto::{
    encode_frame, PROTO_VERSION, ShareFrame, ShareItem, ShareMsg, ShareToken, TAG_JSON, MAX_CHUNK,
};
use osnet::transport::{BoxedRead, BoxedWrite, TcpTransport, Transport};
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

// 本地 sha_hex 已上移 common::sha（Task 9 Step 1：与 client.rs/ShareClient 审计口径同源）

fn file_meta(id: &str, content: &[u8], name: &str) -> ShareMsg {
    ShareMsg::ShareMeta {
        id: id.into(),
        item: ShareItem::Known(osshare_proto::KnownShareItem::File {
            name: name.into(),
            size: content.len() as u64,
            sha256: sha(content),
        }),
        total_size: content.len() as u64,
        sha256: Some(sha(content)),
        created_at: 1,
    }
}

async fn file_handshake(
    r: &mut BoxedRead,
    w: &mut BoxedWrite,
    id: &str,
    content: &[u8],
    name: &str,
) -> u64 {
    write(w, &hello(PROTO_VERSION)).await;
    write(w, &file_meta(id, content, name)).await;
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
                sha256: sha(&content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha(&content)),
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
                sha256: sha(&content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha(&content)),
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

// ============ 评审修复轮 2（Task 5）============

/// 手写裸 JSON 帧（不经 encode_frame）：构造「ShareMeta 读得到但解不成 ShareMsg」的畸形帧。
async fn write_raw_json(w: &mut BoxedWrite, payload: &[u8]) {
    use tokio::io::AsyncWriteExt;
    let mut head = [0u8; 5];
    head[..4].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    head[4] = TAG_JSON;
    w.write_all(&head).await.unwrap();
    w.write_all(payload).await.unwrap();
    w.flush().await.unwrap();
}

/// 有界轮询等 server 把已投递的 chunk 落盘——不是靠「比 idle 短的固定 sleep」抢时序，
/// 而是等到可观测状态成立（超时即失败）。
async fn wait_tmp_len(store: &Store, id: &str, want: u64) {
    let p = store.tmp_path(id).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let len = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        if len == want {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("tmp {id} 停在 {len}，未到 {want}");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// finding 1（首帧非 Hello）：流仍可写时必须给终态回答——Ack{ok:false} + Bye，
/// 绝不静默关流让误连方（如拨到 SHARE_PORT 的控制面）挂到自己的 idle 超时。
#[tokio::test]
async fn non_hello_first_frame_gets_ack_and_bye() {
    let n = node().await;
    let (mut r, mut w) = dial(n.port).await;
    // 合法帧、错的位置：分享面第一帧必须是 Hello
    write(&mut w, &ShareMsg::End).await;
    let (ok, had, err) = ack(&mut r).await;
    assert!(!ok && !had);
    assert_eq!(err, Some(ShareToken::ProtoMismatch), "帧序错误是协议层拒绝");
    match read(&mut r).await {
        ShareMsg::Bye { .. } => {}
        m => panic!("握手拒绝必须收 Bye，实为 {m:?}"),
    }
    drop((r, w));
    assert!(n.store.inbox_list(None, 10, 0).await.unwrap().is_empty());
}

/// finding 1（ShareMeta 读失败/解不出）：两种畸形形态（JSON 本身解不了、解得出但不是
/// ShareMsg）都要 Ack{ok:false,error:"proto-mismatch"} + Bye。
#[tokio::test]
async fn undecodable_share_meta_gets_ack_and_bye() {
    let n = node().await;

    // (a) 帧体不是合法 JSON：decode → InvalidData → recv_frame 归 proto-mismatch
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    write_raw_json(&mut w, b"{not json at all").await;
    let (ok, had, err) = ack(&mut r).await;
    assert!(!ok && !had);
    assert_eq!(err, Some(ShareToken::ProtoMismatch));
    match read(&mut r).await {
        ShareMsg::Bye { .. } => {}
        m => panic!("meta 解码失败必须收 Bye，实为 {m:?}"),
    }
    drop((r, w));

    // (b) 合法 JSON、未知 type：解码落 ShareFrame::Unknown，同样不是 ShareMeta
    let (mut r2, mut w2) = dial(n.port).await;
    write(&mut w2, &hello(PROTO_VERSION)).await;
    write_raw_json(&mut w2, br#"{"type":"totally_new_message","x":1}"#).await;
    let (ok2, _, err2) = ack(&mut r2).await;
    assert!(!ok2);
    assert_eq!(err2, Some(ShareToken::ProtoMismatch));
    match read(&mut r2).await {
        ShareMsg::Bye { .. } => {}
        m => panic!("meta 形状错误必须收 Bye，实为 {m:?}"),
    }
    drop((r2, w2));
    assert!(n.store.inbox_list(None, 10, 0).await.unwrap().is_empty());
}

/// finding 4：proto 先判——版本不符的对端永远配不上，任何 hostname 形态都必须是终态
/// proto-mismatch（原实现把空 hostname 短路成非终态 send-closed，outbox 会无限退避重拨）；
/// 版本正确 + 空 hostname 沿用既有 send-closed（本例把两个选择都钉死）。
#[tokio::test]
async fn hello_proto_checked_before_hostname() {
    let n = node().await;

    // proto=99 且 hostname 为空：必须 proto-mismatch，不得是 send-closed
    let (mut r, mut w) = dial(n.port).await;
    write(&mut w, &ShareMsg::Hello { proto: 99, hostname: String::new(), display_name: "S".into() })
        .await;
    let (ok, _, err) = ack(&mut r).await;
    assert!(!ok);
    assert_eq!(err, Some(ShareToken::ProtoMismatch), "版本不符永远是终态 proto-mismatch");
    match read(&mut r).await {
        ShareMsg::Bye { .. } => {}
        m => panic!("必须收 Bye，实为 {m:?}"),
    }
    drop((r, w));

    // proto 正确、hostname 空：保持既有非终态 send-closed（+ Bye）
    let (mut r2, mut w2) = dial(n.port).await;
    write(&mut w2, &ShareMsg::Hello {
        proto: PROTO_VERSION,
        hostname: String::new(),
        display_name: "S".into(),
    })
    .await;
    let (ok2, _, err2) = ack(&mut r2).await;
    assert!(!ok2);
    assert_eq!(err2, Some(ShareToken::SendClosed), "版本正确时空 hostname 沿用既有 token");
    match read(&mut r2).await {
        ShareMsg::Bye { .. } => {}
        m => panic!("必须收 Bye，实为 {m:?}"),
    }
    drop((r2, w2));
    assert!(n.store.inbox_list(None, 10, 0).await.unwrap().is_empty());
}

/// finding 2：同一 id 的第二条并发连接必须 busy 快速失败，且**完全不碰**第一条的 tmp 槽
/// （旧实现里 `File::create` 会把在传的 A 截断）；A 之后照常完成，blob/inbox 全对。
/// 同步点是「A 的握手 Ack 已收」——claim 先于该 Ack 建立，故 B 必然看到 claim 在手上。
#[tokio::test]
async fn same_id_second_connection_is_busy_without_disturbing_first() {
    let n = node().await;
    let content: Vec<u8> = (0..150_000u32).map(|i| (i % 97) as u8).collect();
    let first_chunk = MAX_CHUNK; // A 停在 mid-transfer：只交一片，不 End

    let (mut ra, mut wa) = dial(n.port).await;
    let offset = file_handshake(&mut ra, &mut wa, "dup1", &content, "d.bin").await;
    assert_eq!(offset, 0);
    osshare::wire::send_bin(&mut wa, FAST, &content[..first_chunk]).await.unwrap();
    wait_tmp_len(&n.store, "dup1", first_chunk as u64).await;

    // B：同 id 另开一条——busy，且不读 store、不碰文件
    let (mut rb, mut wb) = dial(n.port).await;
    write(&mut wb, &hello(PROTO_VERSION)).await;
    write(
        &mut wb,
        &ShareMsg::ShareMeta {
            id: "dup1".into(),
            item: ShareItem::Known(osshare_proto::KnownShareItem::File {
                name: "d.bin".into(),
                size: content.len() as u64,
                sha256: sha(&content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha(&content)),
            created_at: 1,
        },
    )
    .await;
    let (ok, had, err) = ack(&mut rb).await;
    assert!(!ok && !had);
    assert_eq!(err, Some(ShareToken::Busy), "同 id 在传必须 busy（非终态，outbox 退避重拨）");
    drop((rb, wb));
    assert_eq!(
        std::fs::metadata(n.store.tmp_path("dup1").unwrap()).unwrap().len(),
        first_chunk as u64,
        "busy 的连接一个字节都不许动 A 的 tmp"
    );
    assert!(n.store.inbox_get("dup1").await.unwrap().is_none());

    // A 照常完成：续传语义不被 B 破坏
    stream_from(&mut wa, &content, first_chunk as u64).await;
    assert_eq!(ack(&mut ra).await, (true, false, None));
    drop((ra, wa));

    let row = n.store.inbox_get("dup1").await.unwrap().unwrap();
    assert_eq!(row.size, content.len() as i64);
    assert_eq!(std::fs::read(row.blob_path.unwrap()).unwrap(), content);
    assert!(!n.store.tmp_path("dup1").unwrap().exists());
}

/// finding 2 的生命周期半：claim 必须随 stop() 一并释放（abort 只是请求取消，被 abort 的
/// 任务在未来某次 poll 才 drop——RAII 单独保证不了「stop() 返回前已释放」）。
#[tokio::test]
async fn stop_releases_in_flight_id_claim() {
    let n = node().await;
    let content: Vec<u8> = vec![5u8; 10_000];
    let (mut r, mut w) = dial(n.port).await;
    file_handshake(&mut r, &mut w, "held1", &content, "h.bin").await;
    assert_eq!(n.server.in_flight_count(), 1, "握手 Ack 之后 claim 必须在手上");
    n.server.stop();
    assert_eq!(n.server.in_flight_count(), 0, "stop() 返回前必须清空 claim 登记");
    drop((r, w));
}

/// `SHARE ready` 契约行（Task 10）的事实源：bind 真成功才算 ready。
/// 端口被占时 `wait_ready` 必须返回 false——否则 osctl 会把「没立起来」的分享面
/// 报成就绪，脚本的第一次真实发送才会暴露，且那时已错过断言窗。
#[tokio::test]
async fn wait_ready_reflects_actual_bind() {
    let dir = common::temp_dir("srv-ready");
    let store = Arc::new(Store::open(&dir).await.unwrap().store);

    let port = reserve_port();
    let server =
        ShareServer::start_with(Arc::new(TcpTransport::new()), store.clone(), port, fast_timeouts());
    assert!(
        server.wait_ready(Duration::from_secs(2)).await,
        "bind 成功后 wait_ready 必须为 true"
    );
    server.stop();

    // 换一个一定被占住的端口：先占再 start_with，bind 永远失败（accept_loop 按 dial 周期重试也拿不到）。
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = busy.local_addr().unwrap().port();
    let dead =
        ShareServer::start_with(Arc::new(TcpTransport::new()), store, busy_port, fast_timeouts());
    assert!(
        !dead.wait_ready(Duration::from_millis(800)).await,
        "端口被占时 wait_ready 不得为 true"
    );
    dead.stop();
    drop(busy);
    std::fs::remove_dir_all(&dir).ok();
}

// ---- Task 13 实跑发现 C：末帧 Ack 的写结果不得决定收件事件是否发布 ----
//
// 集成实跑的形态：接收端把文件收完、校验、rename、入库都成功，发送端也收到了末帧
// Ack（OUT delivered），但接收端 serve 的 stdout 里**没有 RECV 行**——因为
// `receive_file` 尾部对末帧 Ack 用 `?` 上抛：hub 中转的背压让 Ack 写 future 在
// 2s 写超时边界被取消（字节已发出，future 仍算失败），Err 路径直接跳过 publish_new。
// 文本臂不受此影响，因为它对 ack 是 `let _ =` best-effort——本测试把文件臂钉到
// 与文本臂同源的事实语义：**入库成功 ⇒ 事件必发**，Ack 写失败只是网络尾段故障，
// 由发送端按 spec §4.4 的幂等重传（already_had）补确认，不由事件链买单。

use async_trait::async_trait;
use osnet::error::OsnetError;
use osnet::transport::{BoxedListener, Listener};
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

/// 包装写半：**第二帧** Ack（末帧确认）的写永远挂起不返回（不唤醒），模拟
/// 「写 future 活到超时被取消」。第一帧 Ack（握手 ack1）照常放行，
/// 保证测试走的是「传输已完成、只差末帧 Ack 落笔」这条真实分支。
///
/// `stalled` 是桩的**自证旗标**（Task 13 评审 M-3）：前缀匹配认不出 Ack 时（例如写半被
/// 拆成两段投递，header 与 body 各一次 `poll_write`），两帧都会照常转发——测试会以 0 成本
/// 假绿，什么也没测。走进 `Poll::Pending` 分支时置位，测试体收到事件后断言它必须为真。
struct SecondAckStall {
    inner: BoxedWrite,
    acks_forwarded: usize,
    stalled: Arc<AtomicBool>,
}

impl tokio::io::AsyncWrite for SecondAckStall {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // get_mut() 已经把 Pin<&mut Self> 解成 &mut Self，acks_forwarded 的 &mut 借用照旧可用。
        let me = self.get_mut();
        // encode_frame 把 payload 整段交给一次 write_all：ShareMsg 是内部标签序列化，
        // Ack 的 JSON 以 {"type":"ack" 开头。
        if buf.starts_with(b"{\"type\":\"ack\"") {
            if me.acks_forwarded == 1 {
                me.stalled.store(true, Ordering::SeqCst);
                return Poll::Pending; // 末帧 Ack：永不完成，send_msg 的 timeout 是唯一出口
            }
            me.acks_forwarded += 1;
        }
        Pin::new(&mut me.inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

struct StallListener {
    inner: BoxedListener,
    stalled: Arc<AtomicBool>,
}

#[async_trait]
impl Listener for StallListener {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let (r, w) = self.inner.accept().await?;
        Ok((
            r,
            Box::new(SecondAckStall {
                inner: w,
                acks_forwarded: 0,
                stalled: self.stalled.clone(),
            }),
        ))
    }
}

/// 真回环 TCP（握手与字节流都是实的），只把 accept 出来的写半包一层「末帧 Ack 挂起」。
struct StallTransport {
    inner: TcpTransport,
    stalled: Arc<AtomicBool>,
}

#[async_trait]
impl Transport for StallTransport {
    async fn dial(
        &self,
        dst: std::net::SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        self.inner.dial(dst, timeout).await
    }
    async fn bind(
        &self,
        port: u16,
        timeout: Duration,
    ) -> Result<BoxedListener, OsnetError> {
        Ok(Box::new(StallListener {
            inner: self.inner.bind(port, timeout).await?,
            stalled: self.stalled.clone(),
        }))
    }
}

#[tokio::test]
async fn file_receive_publishes_event_when_final_ack_write_stalls() {
    let dir = common::temp_dir("srv-ackstall");
    let store = Arc::new(Store::open(&dir).await.unwrap().store);
    let port = reserve_port();
    // M-3：桩与测试体共享的自证旗标——末帧 Ack 到底有没有被挂起，由桩自己报告。
    let stalled = Arc::new(AtomicBool::new(false));
    // #357 复量升级：这里换成**生产级** write timeout（10 s）。原用例跑 `fast_timeouts()`
    //（400 ms），无论 publish_new 排在末帧 Ack 之前还是之后，3 s 窗口都收得到事件——
    // 它只钉得住 Task 13 那条「Ack 写失败不得吞掉事件」，钉不住 F-8 那条「事件不得**等**
    // Ack 写完」。文本臂（见下面 F-8 一节）早就是生产超时；文件臂补齐到同一口径。
    let server = ShareServer::start_with(
        Arc::new(StallTransport {
            inner: TcpTransport::new(),
            stalled: stalled.clone(),
        }),
        store.clone(),
        port,
        osshare::wire::Timeouts::default(),
    );
    common::wait_listening(port).await;
    let mut ev = server.subscribe();

    let content: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
    let (mut r, mut w) = dial(port).await;
    let offset = file_handshake(&mut r, &mut w, "ack-stall-1", &content, "s.bin").await;
    assert_eq!(offset, 0);
    stream_from(&mut w, &content, offset).await;
    // 不再读末帧 Ack（它永远写不出来）。入库已经完成——事件必须照发。
    let got = tokio::time::timeout(Duration::from_secs(3), ev.recv()).await;
    match got {
        Ok(Ok(n)) => {
            assert_eq!(n.id, "ack-stall-1");
            assert_eq!(n.kind, "file");
            assert_eq!(n.size, content.len() as i64);
            assert!(n.blob_path.is_some(), "文件事件必须带 blob 路径");
        }
        Ok(Err(e)) => panic!("事件通道异常: {e}"),
        Err(_) => panic!(
            "末帧 Ack 写挂起后没有发布收件事件——publish_new 被 Ack 写结果绑定了；\
             RECV 契约行（Task 13 G2/G3/G4）会因此整类丢失"
        ),
    }
    // M-3 的自证：事件收到 ⇒ 桩**必须**真的把末帧 Ack 挂起过。没挂起就是两帧照常写出、
    // 本测试什么都没测（前缀匹配认不出 Ack、或写半被拆段时的 0 成本假绿）。
    // 修好之后事件**先于**那笔 Ack 写发生（这正是要钉的顺序），所以这里是有界轮询而不是当场断言。
    wait_flag(
        &stalled,
        "桩没挂起末帧 Ack——测试没测到东西",
    )
    .await;
    // 入库事实同样必须成立（与事件同源，不该靠重传再走一遍）。
    let row = store.inbox_get("ack-stall-1").await.unwrap().unwrap();
    assert_eq!(row.kind, "file");
    drop((r, w));
    server.stop();
    std::fs::remove_dir_all(&dir).ok();
}

// ---- F-8：文本臂的 Ack 写挂起不得阻塞收件事件 ----
//
// 真机取证：aa 09:29:16.217 入库，09:29:26.220 才 publish_new——10 秒全卡在
// `self.ack().await`（ack 写回 bb 超时）。text 路径只有一次 ack，挂起它就
// 是挂起整个 publish_new。文件臂已修（上面的测试），文本臂漏了——本测试钉它。
// 修法与文件臂同构：入库后先 publish_new，ack 降级为尽力而为。

/// 包装写半：**第一帧** Ack 的写永远挂起（text 路径只有一次 ack）。
struct FirstAckStall {
    inner: BoxedWrite,
    stalled: Arc<AtomicBool>,
}

impl tokio::io::AsyncWrite for FirstAckStall {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        if buf.starts_with(b"{\"type\":\"ack\"") {
            me.stalled.store(true, Ordering::SeqCst);
            return Poll::Pending;
        }
        Pin::new(&mut me.inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

struct FirstStallListener {
    inner: BoxedListener,
    stalled: Arc<AtomicBool>,
}

#[async_trait]
impl Listener for FirstStallListener {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let (r, w) = self.inner.accept().await?;
        Ok((
            r,
            Box::new(FirstAckStall {
                inner: w,
                stalled: self.stalled.clone(),
            }),
        ))
    }
}

struct FirstStallTransport {
    inner: TcpTransport,
    stalled: Arc<AtomicBool>,
}

#[async_trait]
impl Transport for FirstStallTransport {
    async fn dial(
        &self,
        dst: std::net::SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        self.inner.dial(dst, timeout).await
    }
    async fn bind(
        &self,
        port: u16,
        timeout: Duration,
    ) -> Result<BoxedListener, OsnetError> {
        Ok(Box::new(FirstStallListener {
            inner: self.inner.bind(port, timeout).await?,
            stalled: self.stalled.clone(),
        }))
    }
}

#[tokio::test]
async fn text_receive_publishes_event_when_ack_write_stalls() {
    let dir = common::temp_dir("srv-ackstall-text");
    let store = Arc::new(Store::open(&dir).await.unwrap().store);
    let port = reserve_port();
    let stalled = Arc::new(AtomicBool::new(false));
    // 生产级 write timeout（10s）：真机复现条件——ack().await 要等满 10s 才放行。
    // 如果 publish_new 仍在 ack 之后，事件要到 10s 后才到；2s 窗口收不到 = RED。
    let to = osshare::wire::Timeouts::default();
    let server = ShareServer::start_with(
        Arc::new(FirstStallTransport {
            inner: TcpTransport::new(),
            stalled: stalled.clone(),
        }),
        store.clone(),
        port,
        to,
    );
    common::wait_listening(port).await;
    let mut ev = server.subscribe();

    let (r, mut w) = dial(port).await;
    write(&mut w, &hello(PROTO_VERSION)).await;
    write(&mut w, &meta_text("ack-stall-text-1", "hello share")).await;
    write(&mut w, &ShareMsg::End).await;
    // 不读 ack（它永远写不出来）。入库已经完成——事件必须照发。
    let got = tokio::time::timeout(Duration::from_secs(2), ev.recv()).await;
    match got {
        Ok(Ok(n)) => {
            assert_eq!(n.id, "ack-stall-text-1");
            assert_eq!(n.kind, "text");
            assert_eq!(n.size, 11);
        }
        Ok(Err(e)) => panic!("事件通道异常: {e}"),
        Err(_) => panic!(
            "Ack 写挂起后 2s 内没有发布收件事件——publish_new 被 ack().await 绑定了；\
             文本臂与文件臂同构：入库成功 ⇒ 事件必发，ack 写只是网络尾段"
        ),
    }
    assert!(
        stalled.load(Ordering::SeqCst),
        "桩没挂起 Ack——测试没测到东西"
    );
    let row = store.inbox_get("ack-stall-text-1").await.unwrap().unwrap();
    assert_eq!(row.kind, "text");
    drop((r, w));
    server.stop();
    std::fs::remove_dir_all(&dir).ok();
}

// ---- #357（§39.5 的 permit 腿）：尾段那一笔尽力而为的写不许占着传输格子 ----
//
// §39.4/39.5 实测到的形态：文本臂在 `publish_new` 之后仍是 `ack().await` 写完才 `drop(permit)`，
// 于是「对端不收字节」这个纯网络尾段把 8 格 permit 之一占满整个 `WRITE_TIMEOUT`（生产 10 s）。
// 一波十发的读数正是它：入库 8 枚，第 9/10 枚撞闸一回 `busy`（非终态）→ +30 s 退避重发。
// 下面两发用同一具**可开关**的写桩把这条腿变成确定性判据；judge 那条钉住桩够不着的其余退出点。

use std::sync::atomic::AtomicUsize;

/// 写半包装：`stall` 为真时，Ack 帧的写永远挂起（不注册唤醒）——唯一出口是写超时。
/// `parked` 数的是**真的**走进 `Poll::Pending` 的 Ack 帧数：既是测试的同步点（等 8 格全挂住
/// 再放行第 9 条），也是桩的自证旗标（Task 13 评审 M-3 同族——前缀匹配认不出 Ack 就是 0 成本假绿）。
/// `stall` 关掉后已挂住的写**不会复活**：它们不再被 poll，到点由写超时收口。
/// `skip` 放行前 `skip` 帧 Ack：文本臂/握手拒绝只有一帧，取 0；文件臂有两帧（握手 ack1 与末帧），
/// 取 1——ack1 写不出去就没有传输，能挂住的只有「干完活之后那一帧」。计数在**每个连接**的包装里，
/// 只在闸开着时才计数（放行第 9 条时闸已关，不受历史影响）。
///
/// `reason_tx`：挂起那一瞬把**这帧 Ack 的内容**报回测试体（`None` = 解析不出来，测试体据此判红，
/// 不当静默）。写半挂住之后字节永远不会到对端，线上进不去日志、也读不出终结原因——没有这条通道，
/// 「8 笔挂住的写」就只是一句假设，三形各自的 token 无从取证。报告排在 `Poll::Pending` 之前发出：
/// 那一刻正是**调用方还握着 permit**（修之前）/ **格子已经还回去**（修之后）的分界点。
struct AckStallSwitch {
    inner: BoxedWrite,
    stall: Arc<AtomicBool>,
    parked: Arc<AtomicUsize>,
    skip: usize,
    forwarded: usize,
    reason_tx: Arc<tokio::sync::mpsc::UnboundedSender<Option<ShareMsg>>>,
}

impl tokio::io::AsyncWrite for AckStallSwitch {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        if me.stall.load(Ordering::SeqCst) && buf.starts_with(b"{\"type\":\"ack\"") {
            if me.forwarded < me.skip {
                me.forwarded += 1;
            } else {
                me.parked.fetch_add(1, Ordering::SeqCst);
                let parsed = serde_json::from_slice::<ShareMsg>(buf).ok();
                let _ = me.reason_tx.send(parsed);
                return Poll::Pending; // 不放开闸就永不完成，send_msg 的超时是唯一出口
            }
        }
        Pin::new(&mut me.inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

struct SwitchListener {
    inner: BoxedListener,
    stall: Arc<AtomicBool>,
    parked: Arc<AtomicUsize>,
    skip: usize,
    reason_tx: Arc<tokio::sync::mpsc::UnboundedSender<Option<ShareMsg>>>,
}

#[async_trait]
impl Listener for SwitchListener {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let (r, w) = self.inner.accept().await?;
        Ok((
            r,
            Box::new(AckStallSwitch {
                inner: w,
                stall: self.stall.clone(),
                parked: self.parked.clone(),
                skip: self.skip,
                forwarded: 0,
                reason_tx: self.reason_tx.clone(),
            }),
        ))
    }
}

/// 真回环 TCP（握手与字节流都是实的），只把 accept 出来的写半包一层可开关的 Ack 挂起。
struct SwitchTransport {
    inner: TcpTransport,
    stall: Arc<AtomicBool>,
    parked: Arc<AtomicUsize>,
    skip: usize,
    reason_tx: Arc<tokio::sync::mpsc::UnboundedSender<Option<ShareMsg>>>,
}

#[async_trait]
impl Transport for SwitchTransport {
    async fn dial(
        &self,
        dst: std::net::SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        self.inner.dial(dst, timeout).await
    }
    async fn bind(&self, port: u16, timeout: Duration) -> Result<BoxedListener, OsnetError> {
        Ok(Box::new(SwitchListener {
            inner: self.inner.bind(port, timeout).await?,
            stall: self.stall.clone(),
            parked: self.parked.clone(),
            skip: self.skip,
            reason_tx: self.reason_tx.clone(),
        }))
    }
}

struct Switched {
    store: Arc<Store>,
    server: Arc<ShareServer>,
    port: u16,
    stall: Arc<AtomicBool>,
    parked: Arc<AtomicUsize>,
    reason_rx: tokio::sync::mpsc::UnboundedReceiver<Option<ShareMsg>>,
    dir: std::path::PathBuf,
}

impl Drop for Switched {
    fn drop(&mut self) {
        self.server.stop();
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// 生产默认超时（write 10 s）——真机复现条件。这里**不用** `common::wait_listening` 探 bind：
/// 那枚探针连上就断，会让服务端走一条 EOF 拒绝路、写一帧 Ack；探针与开闸之间没有可观测的
/// 收口点，那一帧就可能被算进 `parked`（实测把同步点提前满足，8 格只入库 7 条）。
/// `wait_ready` 读的是 bind 标志本身，一条连接都不造。
async fn switched_node(tag: &str, skip: usize) -> Switched {
    let dir = common::temp_dir(tag);
    let store = Arc::new(Store::open(&dir).await.unwrap().store);
    let port = reserve_port();
    let stall = Arc::new(AtomicBool::new(false));
    let parked = Arc::new(AtomicUsize::new(0));
    // 挂起帧的内容报告：写半一旦挂住，那帧 Ack 永远不到对端，线上没有任何地方留下它。
    // 报告在返回 Pending 之前发出——「这一格挂的是哪一笔写、带着哪个终结 token」因此是可读的，
    // 而不是「8 笔挂住的写」的一句假设。
    let (reason_tx, reason_rx) = tokio::sync::mpsc::unbounded_channel::<Option<ShareMsg>>();
    let reason_tx = Arc::new(reason_tx);
    let server = ShareServer::start_with(
        Arc::new(SwitchTransport {
            inner: TcpTransport::new(),
            stall: stall.clone(),
            parked: parked.clone(),
            skip,
            reason_tx,
        }),
        store.clone(),
        port,
        osshare::wire::Timeouts::default(),
    );
    assert!(
        server.wait_ready(Duration::from_secs(5)).await,
        "分享面没 bind 起来（wait_ready 超时）"
    );
    Switched { store, server, port, stall, parked, reason_rx, dir }
}

/// 有界轮询等第 `want` 格真的挂在 Ack 写里（与 `wait_tmp_len` 同族：等可观测状态成立，不抢时序）。
async fn wait_parked(parked: &AtomicUsize, want: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let n = parked.load(Ordering::SeqCst);
        if n >= want {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("只有 {n}/{want} 格挂在了 Ack 写里——桩没生效，后面的断言什么都没测");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// 有界轮询等桩的自证旗标置位。修好之后「事件先于那笔 Ack 写」，当场断言必然读到 false。
async fn wait_flag(flag: &AtomicBool, why: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if flag.load(Ordering::SeqCst) {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("{why}");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// 文本臂尾帧：8 格的 Ack 写全挂住 ⇒ 第 9 条照常收，不得撞闸一。
#[tokio::test]
async fn stalled_text_ack_does_not_hold_a_transfer_permit() {
    const CAP: usize = osshare::wire::MAX_CONCURRENT_TRANSFERS;
    let n = switched_node("srv-permit-text", 0).await;
    n.stall.store(true, Ordering::SeqCst);
    let mut hold: Vec<(BoxedRead, BoxedWrite)> = Vec::new();
    for i in 0..CAP {
        let (r, mut w) = dial(n.port).await;
        write(&mut w, &hello(PROTO_VERSION)).await;
        write(&mut w, &meta_text(&format!("pv{i}"), "hello share")).await;
        write(&mut w, &ShareMsg::End).await;
        hold.push((r, w)); // 不读那帧 Ack：开着闸的时候它永远写不出来
    }
    wait_parked(&n.parked, CAP).await;
    assert_eq!(
        n.store.inbox_list(None, 50, 0).await.unwrap().len(),
        CAP,
        "8 格必须都已入库——占着格子的只是尾段那一笔写，不是「还在传」"
    );

    // 放开闸，第 9 条的 Ack 才读得到（Busy 与正常收讫都写在这一帧上）。
    n.stall.store(false, Ordering::SeqCst);
    let (mut r9, mut w9) = dial(n.port).await;
    write(&mut w9, &hello(PROTO_VERSION)).await;
    write(&mut w9, &meta_text("pv-ninth", "hello share")).await;
    write(&mut w9, &ShareMsg::End).await;
    let (ok, had, err) = ack(&mut r9).await;
    assert_eq!(
        err,
        None,
        "第 9 条撞了闸一（busy）：前 8 格的 permit 还卡在 Ack 写里，一等就是整个 WRITE_TIMEOUT"
    );
    assert!(ok && !had, "闸一放行后第 9 条必须正常入库，实为 ok={ok} already_had={had}");
    drop((r9, w9));
    drop(hold);
}

/// 握手层拒绝同一条腿：拒绝那两帧（Ack + Bye）也是尽力而为的写，占的却是**一笔工作都没做过**
/// 的连接的格子。8 条首帧错位的连接（控制面误拨到 SHARE_PORT 正是这一形态）就能让分享面
/// 对真实传输关门 10 s。
#[tokio::test]
async fn stalled_handshake_reject_does_not_hold_a_transfer_permit() {
    const CAP: usize = osshare::wire::MAX_CONCURRENT_TRANSFERS;
    let n = switched_node("srv-permit-reject", 0).await;
    n.stall.store(true, Ordering::SeqCst);
    let mut hold: Vec<(BoxedRead, BoxedWrite)> = Vec::new();
    for _ in 0..CAP {
        let (r, mut w) = dial(n.port).await;
        write(&mut w, &ShareMsg::End).await; // 合法帧、错的位置：首帧必须是 Hello
        hold.push((r, w));
    }
    wait_parked(&n.parked, CAP).await;

    n.stall.store(false, Ordering::SeqCst);
    let (mut r9, mut w9) = dial(n.port).await;
    write(&mut w9, &hello(PROTO_VERSION)).await;
    write(&mut w9, &meta_text("after-rejects", "hello share")).await;
    write(&mut w9, &ShareMsg::End).await;
    let (ok, had, err) = ack(&mut r9).await;
    assert_eq!(err, None, "8 条被拒的连接把 permit 占满了——拒绝的尾帧写同样该先还格子");
    assert!(ok && !had, "实为 ok={ok} already_had={had}");
    drop((r9, w9));
    drop(hold);
}

/// 文件臂的末帧同一条腿：`receive_file` 在校验通过 + rename + 入库**之后**仍要先写完
/// 那帧尽力而为的 Ack 才返回，`handle_stream` 才 publish、才 `drop(permit)`。于是同一笔
/// 网络尾段故障同时压着两样东西：收件事件（F-8 同形，上面那条用例已升级成生产超时）和
/// permit（§39.5 同形，本条）。`skip=1` 放行握手那帧 ack1——它写不出去就没有传输，
/// 能挂住的只有「活干完之后那一帧」。
#[tokio::test]
async fn stalled_file_ack_does_not_hold_a_transfer_permit() {
    const CAP: usize = osshare::wire::MAX_CONCURRENT_TRANSFERS;
    let n = switched_node("srv-permit-file", 1).await;
    n.stall.store(true, Ordering::SeqCst);
    let content: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
    let mut hold: Vec<(BoxedRead, BoxedWrite)> = Vec::new();
    for i in 0..CAP {
        let (mut r, mut w) = dial(n.port).await;
        let offset = file_handshake(&mut r, &mut w, &format!("pf{i}"), &content, "p.bin").await;
        assert_eq!(offset, 0, "无 tmp 时 offset 必须 0");
        stream_from(&mut w, &content, offset).await;
        hold.push((r, w)); // 不读末帧 Ack：开着闸的时候它永远写不出来
    }
    wait_parked(&n.parked, CAP).await;
    assert_eq!(
        n.store.inbox_list(None, 50, 0).await.unwrap().len(),
        CAP,
        "8 格必须都已入库——占着格子的只是尾段那一笔写，不是「还在传」"
    );

    // 放开闸，第 9 条的 Ack 才读得到（Busy 与正常握手都写在这一帧上）。
    n.stall.store(false, Ordering::SeqCst);
    let (mut r9, mut w9) = dial(n.port).await;
    write(&mut w9, &hello(PROTO_VERSION)).await;
    write(&mut w9, &file_meta("pf-ninth", &content, "p.bin")).await;
    let (ok, had, err) = ack(&mut r9).await;
    assert_eq!(
        err,
        None,
        "第 9 条撞了闸一（busy）：前 8 格的 permit 还卡在末帧 Ack 写里，一等就是整个 WRITE_TIMEOUT"
    );
    assert!(ok && !had, "闸一放行后第 9 条必须正常握手，实为 ok={ok} already_had={had}");
    write(&mut w9, &ShareMsg::ResumeFor { id: "pf-ninth".into() }).await;
    match read(&mut r9).await {
        ShareMsg::Resume { offset } => assert_eq!(offset, 0),
        m => panic!("期望 Resume，实为 {m:?}"),
    }
    stream_from(&mut w9, &content, 0).await;
    assert_eq!(ack(&mut r9).await, (true, false, None), "第 9 条必须完整收到");
    drop((r9, w9));
    drop(hold);
}

/// 文件臂**失败出口**那三笔 Ack（超声明总长、传输中期错序帧、校验失配）：§40 登记的边界——
/// 它们写在 `receive_file` 里面，permit 要等函数把 Err 交回 `handle_stream` 才还。于是 §39.5
/// 那一波（对端不收字节）在协议异常路径上照样成立：8 笔失败 Ack 挂满 `WRITE_TIMEOUT`（生产 10 s）
/// 就等于分享面对真实传输关门 10 s。本条把三形各造若干、合计占满 CAP，再验第 9 条不被闸一挡。
///
/// 闸**全程开着**探第 9 条（与上面两条先关闸再探不同）：`skip=1` 放行的是每条连接自己的第一帧
/// Ack，历史无关。关闸再探会留一个 race——放行那 8 笔的同时格子自己还回来了，第 9 条可能假绿。
/// 判据要读的是「失败 Ack 还挂着的时候，格子已经不在了」。
#[tokio::test]
async fn stalled_failure_acks_do_not_hold_transfer_permits() {
    const CAP: usize = osshare::wire::MAX_CONCURRENT_TRANSFERS;
    let mut n = switched_node("srv-permit-filefail", 1).await;
    n.stall.store(true, Ordering::SeqCst);
    let good: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
    let mut hold: Vec<(BoxedRead, BoxedWrite)> = Vec::new();
    for i in 0..CAP {
        let (mut r, mut w) = dial(n.port).await;
        let id = format!("ff{i}");
        match i % 3 {
            // 形一：字节数超出 share-meta 声明的 total_size（声明 2048、实发 4096）
            0 => {
                let small = good[..2048].to_vec();
                let offset = file_handshake(&mut r, &mut w, &id, &small, "f.bin").await;
                assert_eq!(offset, 0);
                stream_from(&mut w, &good, offset).await;
            }
            // 形二：传输中期来了一个不该来的帧（期望 Bin/End，来了 Hello）
            1 => {
                let offset = file_handshake(&mut r, &mut w, &id, &good, "f.bin").await;
                assert_eq!(offset, 0);
                osshare::wire::send_bin(&mut w, FAST, &good[..1024]).await.unwrap();
                write(&mut w, &hello(PROTO_VERSION)).await;
            }
            // 形三：长度对、内容坏 → 全量校验失配
            _ => {
                let offset = file_handshake(&mut r, &mut w, &id, &good, "f.bin").await;
                assert_eq!(offset, 0);
                let mut bad = good.clone();
                let i = bad.len() - 1;
                bad[i] = bad[i].wrapping_add(1);
                stream_from(&mut w, &bad, offset).await;
            }
        }
        hold.push((r, w)); // 不读那帧失败 Ack：开着闸的时候它永远写不出来
    }
    wait_parked(&n.parked, CAP).await;
    assert_eq!(
        n.store.inbox_list(None, 50, 0).await.unwrap().len(),
        0,
        "三形都是终端失败，一格都不该入库"
    );

    // 挂起那 8 帧的内容读数：写半一旦挂住，字节永远到不了对端，线上没有第二个地方能留下
    // 终结原因。这里逐帧核对「挂住的确实是失败 Ack、且 token 对得上那一形」——少了这一步，
    // 「第 9 条没撞 busy」也可能由 8 笔挂住的**别的**写造成，判据就落不到失败出口本身。
    // `None`（解析不出 ShareMsg）按判红处理，绝不当静默跳过。
    let mut tokens: Vec<&'static str> = Vec::new();
    for i in 0..CAP {
        let msg = tokio::time::timeout(Duration::from_secs(5), n.reason_rx.recv())
            .await
            .unwrap_or_else(|_| panic!("第 {} 笔挂起帧没有报回内容（桩没挂住预期的失败 Ack）", i + 1))
            .unwrap_or_else(|| panic!("第 {} 笔：报告通道已关", i + 1));
        match msg {
            Some(ShareMsg::Ack { ok, already_had, error }) => {
                assert!(
                    !ok && !already_had,
                    "挂住的应是终结 Ack，实为 ok={ok} already_had={already_had}"
                );
                tokens.push(error.map(|t| t.as_str()).unwrap_or("<无理由格>"));
            }
            Some(other) => panic!("挂住的帧不是 Ack，实为 {other:?}"),
            None => panic!("挂起的 Ack 解析不出 ShareMsg（判据落不到协议理由，判红不当跳过）"),
        }
    }
    tokens.sort_unstable();
    // 三形各占的连接数：i%3==0 超声明总长（3 笔）、i%3==1 传输中期错序帧（3 笔）、
    // i%3==2 校验失配（2 笔）；前两形落 checksum 的是 3+2=5 笔，错序帧落 send-closed 3 笔。
    let mut expected = vec!["checksum"; 5];
    expected.extend(std::iter::repeat_n("send-closed", 3));
    expected.sort_unstable();
    assert_eq!(
        tokens, expected,
        "挂住的 8 笔 Ack 的终结理由与三形对不上"
    );

    let (mut r9, mut w9) = dial(n.port).await;
    write(&mut w9, &hello(PROTO_VERSION)).await;
    write(&mut w9, &file_meta("ff-ninth", &good, "f.bin")).await;
    let (ok, had, err) = ack(&mut r9).await;
    assert_eq!(
        err,
        None,
        "第 9 条撞了闸一（busy）：8 格的失败 Ack 还卡在闸内，一等就是整个 WRITE_TIMEOUT"
    );
    assert!(ok && !had, "闸一放行后第 9 条必须正常握手，实为 ok={ok} already_had={had}");
    drop((r9, w9));
    drop(hold);
}

/// 静态判据：`server.rs` 里凡 `drop(permit);` 紧跟在一条**独立的尾段写**语句之后，就是本条
/// 缺口的复发点。行为测试覆盖四格（文本臂尾帧、握手层拒绝、文件臂末帧、文件臂失败出口的三笔
/// 终结 Ack）；文件臂在收字节之前的几个提前退出（同 id busy、`inbox_has` 报错、已 delivered、
/// 缺 sha）够不着真桩，只能这样钉住。
/// 判据只认「上一行是 `<写>.await;` 一整句」——写完紧接着就 return 的那种形状。以 `{` 收尾的
/// 写（文件臂 ack1、续传协商的 Resume）不算命中：那两笔的成败决定**要不要接着干活**，
/// 成功之后才是真传输，格子在那儿仍属于工作本身（纪律见 server.rs 模块头的「permit 的持有范围」）。
fn tail_writes_holding_permit(src: &str) -> Vec<usize> {
    let mut hits = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if line.trim_start() != "drop(permit);" {
            continue;
        }
        // 往上找最近一条真代码（跳空行与注释）
        let prev = lines[..i].iter().rev().find(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with("//")
        });
        let Some(p) = prev else { continue };
        let t = p.trim();
        if t.ends_with(".await;")
            && (t.contains("self.ack(") || t.contains("self.reject(") || t.contains("send_msg("))
        {
            hits.push(i + 1);
        }
    }
    hits
}

fn server_src() -> String {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/src/server.rs");
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("读不到 {p}: {e}（锚点读不到一律判红，不当跳过）"))
}

#[test]
fn permit_discipline_judge_can_go_red() {
    // 改之前的形状必须判红，否则这条判据是空转。
    let before = "async fn handle_stream() {\n    let _ = self.ack(&mut w, ok, had, error).await;\n    drop(permit);\n}\n";
    assert_eq!(tail_writes_holding_permit(before), vec![3]);
    let reject = "async fn handle_stream() {\n    self.reject(&mut w, token).await;\n    drop(permit);\n    return;\n}\n";
    assert_eq!(tail_writes_holding_permit(reject), vec![3]);
    // 写已经完成的分支不算命中（这是判据的边界，不是漏判）：上一行以 `{` 收尾。
    let done = "async fn handle_stream() {\n    if send_msg(&mut w, t, &msg).await.is_err() {\n        drop(permit);\n        return;\n    }\n}\n";
    assert!(tail_writes_holding_permit(done).is_empty());
}

#[test]
fn server_tail_writes_never_hold_the_transfer_permit() {
    let src = server_src();
    assert!(
        src.contains("async fn handle_stream"),
        "server.rs 里 handle_stream 锚点找不到（判据的形状变了，先看这里）"
    );
    let hits = tail_writes_holding_permit(&src);
    assert!(
        hits.is_empty(),
        "server.rs:{} 的 drop(permit) 紧跟在尾段写之后——permit 被一笔尽力而为的写占满 WRITE_TIMEOUT，\
         §39.5 实测的正是这个：8 格卡死 ⇒ 第 9 条 busy ⇒ 非终态退避 30 s",
        hits
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
}
