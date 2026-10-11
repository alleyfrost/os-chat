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
                sha256: sha(content),
            }),
            total_size: content.len() as u64,
            sha256: Some(sha(content)),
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
