use osshare::wire::{chunk_buf, recv_frame, send_bin, send_msg, Timeouts};
use osshare_proto::{ShareFrame, ShareMsg, ShareToken, MAX_CHUNK};
use osnet::transport::{BoxedRead, BoxedWrite};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

fn pair() -> (BoxedRead, BoxedWrite, BoxedRead, BoxedWrite) {
    let (a1, b1) = tokio::io::duplex(64 * 1024);
    let (a2, b2) = tokio::io::duplex(64 * 1024);
    // slot0/slot1 是同一条 duplex 的读/写（a1 ← b1），slot2/slot3 是另一条。
    // 用例一律按 `let (mut r, mut w, _, _)` 取「一对」——顺序写反就是两个空对接，
    // recv_frame 只会等到 idle 超时，永远绿不了。
    (Box::new(a1), Box::new(b1), Box::new(a2), Box::new(b2))
}

const T: Duration = Duration::from_secs(2);

#[tokio::test]
async fn msg_frame_roundtrips_over_wire() {
    let (mut r, mut w, _, _) = pair();
    let msg = ShareMsg::Resume { offset: 4096 };
    let (rx, tx) = tokio::join!(recv_frame(&mut r, T), send_msg(&mut w, T, &msg));
    assert_eq!(rx.unwrap(), Some(ShareFrame::Msg(msg)));
    tx.unwrap();
}

#[tokio::test]
async fn bin_frame_roundtrips_over_wire() {
    let (mut r, mut w, _, _) = pair();
    let bytes = vec![7u8; 1024];
    let b = bytes.clone();
    let (rx, tx) = tokio::join!(recv_frame(&mut r, T), send_bin(&mut w, T, &b));
    tx.unwrap();
    assert_eq!(rx.unwrap(), Some(ShareFrame::Bin(bytes)));
}

/// duplex 缓冲写满且无人读 → 写超时必须是 write-timeout token（spec §4.5 发送侧判死）。
#[tokio::test]
async fn saturated_write_hits_write_timeout() {
    let (_r, w) = tokio::io::duplex(16);
    let mut w: BoxedWrite = Box::new(w);
    let big = vec![3u8; MAX_CHUNK];
    let e = send_bin(&mut w, Duration::from_millis(120), &big).await.unwrap_err();
    assert_eq!(e.token, ShareToken::WriteTimeout, "{e:?}");
    assert_eq!(e.to_string(), "write-timeout");
}

/// 对端活着但一帧不发 → idle 超时（接收侧丢弃本传，tmp 留给续传）。
#[tokio::test]
async fn silent_peer_hits_idle_timeout() {
    let (r, _w) = tokio::io::duplex(64);
    let mut r: BoxedRead = Box::new(r);
    let keep = _w; // 保持写半存活，确保不是 EOF
    let e = recv_frame(&mut r, Duration::from_millis(80)).await.unwrap_err();
    assert_eq!(e.token, ShareToken::IdleTimeout);
    drop(keep);
}

/// 写半 drop → 干净 EOF → Ok(None)（不是错误：文本/文件传的结束形态）。
#[tokio::test]
async fn clean_eof_is_none() {
    let (r, w) = tokio::io::duplex(64);
    let mut r: BoxedRead = Box::new(r);
    drop(w);
    assert_eq!(recv_frame(&mut r, T).await.unwrap(), None);
}

/// 半截帧（对端中途死）→ 通道不可信 → send-closed 族，绝不静默吞掉。
#[tokio::test]
async fn truncated_frame_is_send_closed() {
    let (r, w) = tokio::io::duplex(64);
    // brief 原文此处直接把 DuplexStream 喂给 recv_frame/send_*（签名要 &mut BoxedRead/BoxedWrite），
    // 编不过；按本文件其余用例的既有写法包一层 Box，语义不变（半截帧 → SendClosed）。
    let mut r: BoxedRead = Box::new(r);
    let mut w: BoxedWrite = Box::new(w);
    w.write_all(&[0, 0, 4, 0, 0x0D, 1, 2]).await.unwrap(); // 声明 1024B 只给 2B
    drop(w);
    let e = recv_frame(&mut r, T).await.unwrap_err();
    assert_eq!(e.token, ShareToken::SendClosed, "{e:?}");
}

/// 两端口误连（Global Constraints）：控制面老 codec 帧（`[u32 len][JSON]`，无 tag）喂进
/// `recv_frame` → tag 读到 `{`(0x7B) → `decode_frame` 报 InvalidData → **proto-mismatch（终态）**。
/// 归 send-closed 会让 outbox 无限重拨同一个错端口（退避 30s→600s 循环，永不放弃）。
#[tokio::test]
async fn legacy_control_frame_is_proto_mismatch_on_the_share_plane() {
    let (_, _, mut r, mut w) = pair();
    let json = br#"{"type":"hello","proto":1,"hostname":"dev-9","display_name":"Legacy"}"#;
    let mut raw = (json.len() as u32).to_be_bytes().to_vec();
    raw.extend_from_slice(json);
    // 历史订正（Task 4）：brief 原文到此只喂 {json} 就 drop——老实现「读完 body 才查 tag」时，
    // len 吃掉 JSON 首字节后 body 恒差 1 字节，会先撞上 UnexpectedEof（SendClosed 桶）。
    // 补的这 1 个 0x00 模拟真实控制面 hello 后的下一帧长度头首字节（流还在、但帧型不对）。
    // Task 9 起 decode_frame 已改为 tag 先判（osshare-proto 生产修复，unknown_tag_is_err
    // 不再依赖后续字节）；本字节保留——形态不变，断言的是同一条「tag 非法 → proto-mismatch」。
    raw.push(0x00);
    w.write_all(&raw).await.unwrap();
    drop(w);
    let e = recv_frame(&mut r, T).await.unwrap_err();
    assert_eq!(e.token, ShareToken::ProtoMismatch, "{e:?}");
    assert_eq!(e.to_string(), "proto-mismatch");
}

#[tokio::test]
async fn env_overrides_are_picked_up_and_defaults_are_prod_values() {
    let d = Timeouts::default();
    assert_eq!(d.write, Duration::from_secs(10));
    assert_eq!(d.idle, Duration::from_secs(30));
    assert_eq!(d.dial, Duration::from_secs(5));
    // 单点注入口（脚本/集成用；库内调用方走 from_env）
    std::env::set_var("OSSHARE_IDLE_TIMEOUT_MS", "250");
    std::env::set_var("OSSHARE_WRITE_TIMEOUT_MS", "100");
    let f = Timeouts::from_env();
    assert_eq!(f.idle, Duration::from_millis(250));
    assert_eq!(f.write, Duration::from_millis(100));
    std::env::remove_var("OSSHARE_IDLE_TIMEOUT_MS");
    std::env::remove_var("OSSHARE_WRITE_TIMEOUT_MS");
    assert_eq!(chunk_buf().len(), MAX_CHUNK);
}
