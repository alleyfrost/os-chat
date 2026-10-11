use osshare_proto::{
    decode_frame, encode_frame, ShareFrame, ShareItem, ShareMsg, ShareToken, KnownShareItem,
    MAX_CHUNK, SHARE_PORT, TAG_BIN, TAG_JSON,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn meta_file() -> ShareMsg {
    ShareMsg::ShareMeta {
        id: "0194-uuid-v7".into(),
        item: ShareItem::Known(KnownShareItem::File {
            name: "a.bin".into(),
            size: 4096,
            sha256: "ab".repeat(32),
        }),
        total_size: 4096,
        sha256: Some("ab".repeat(32)),
        created_at: 1_728_000_000_000,
    }
}

#[tokio::test]
async fn json_frame_carries_tag_0x0b_and_len_prefix() {
    let msg = ShareMsg::Hello { proto: 1, hostname: "dev-1".into(), display_name: "MBA".into() };
    // 编码→线上字节断言
    let (r2, mut w2) = tokio::io::duplex(4096);
    encode_frame(&mut w2, &ShareFrame::Msg(msg.clone())).await.unwrap();
    drop(w2);
    let mut bytes = Vec::new();
    r2.take(8192).read_to_end(&mut bytes).await.unwrap();
    let len = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
    assert_eq!(bytes[4], TAG_JSON, "JSON 帧 tag 应为 0x0B");
    assert_eq!(bytes.len(), 5 + len);
    assert_eq!(bytes[5], b'{', "JSON payload 首字节必须是 {{ (0x7B)");
    let (mut r3, mut w3) = tokio::io::duplex(8192);
    w3.write_all(&bytes).await.unwrap();
    drop(w3);
    assert_eq!(decode_frame(&mut r3).await.unwrap(), Some(ShareFrame::Msg(msg)));
}

#[tokio::test]
async fn bin_frame_roundtrip_and_tag() {
    let payload = vec![0x7B; 1024]; // 首字节与 JSON tag 撞也无妨：tag 决定语义
    let (r, mut w) = tokio::io::duplex(8192);
    encode_frame(&mut w, &ShareFrame::Bin(payload.clone())).await.unwrap();
    drop(w);
    let mut bytes = Vec::new();
    r.take(8192).read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes[4], TAG_BIN, "BIN 帧 tag 应为 0x0D");
    let (mut r2, mut w2) = tokio::io::duplex(8192);
    encode_frame(&mut w2, &ShareFrame::Bin(payload.clone())).await.unwrap();
    drop(w2);
    assert_eq!(decode_frame(&mut r2).await.unwrap(), Some(ShareFrame::Bin(payload)));
}

#[tokio::test]
async fn all_msg_variants_roundtrip() {
    let msgs = vec![
        ShareMsg::Hello { proto: 1, hostname: "dev-2".into(), display_name: "Phone".into() },
        meta_file(),
        ShareMsg::End,
        ShareMsg::ResumeFor { id: "x".into() },
        ShareMsg::Resume { offset: 131072 },
        ShareMsg::Ack { ok: false, already_had: false, error: Some(ShareToken::Checksum) },
        ShareMsg::Ack { ok: true, already_had: true, error: None },
        ShareMsg::Bye { reason: "done".into() },
    ];
    for m in msgs {
        let (mut r, mut w) = tokio::io::duplex(8192);
        encode_frame(&mut w, &ShareFrame::Msg(m.clone())).await.unwrap();
        drop(w);
        assert_eq!(decode_frame(&mut r).await.unwrap(), Some(ShareFrame::Msg(m.clone())), "{m:?}");
    }
}

#[tokio::test]
async fn clean_eof_is_none_and_half_header_is_err() {
    let (mut r, _w) = tokio::io::duplex(16);
    drop(_w);
    assert_eq!(decode_frame(&mut r).await.unwrap(), None);

    let (mut r, mut w) = tokio::io::duplex(16);
    w.write_all(&[0, 0, 0, 9]).await.unwrap(); // 半截头（还差 tag）
    drop(w);
    assert!(decode_frame(&mut r).await.is_err(), "半截 5 字节头必须是协议错");
}

#[tokio::test]
async fn oversize_len_is_err() {
    let (mut r, mut w) = tokio::io::duplex(64);
    w.write_all(&((MAX_CHUNK as u32 + 1).to_be_bytes())).await.unwrap();
    w.write_all(&[TAG_BIN]).await.unwrap();
    drop(w);
    let e = decode_frame(&mut r).await.unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
}

#[tokio::test]
async fn unknown_tag_is_err() {
    let (mut r, mut w) = tokio::io::duplex(64);
    w.write_all(&(2u32).to_be_bytes()).await.unwrap();
    w.write_all(&[0xFF, b'x', b'y']).await.unwrap();
    drop(w);
    assert_eq!(decode_frame(&mut r).await.unwrap_err().kind(), std::io::ErrorKind::InvalidData);
}

#[tokio::test]
async fn unknown_msg_type_keeps_raw_payload() {
    let (mut r, mut w) = tokio::io::duplex(4096);
    let raw = serde_json::to_vec(&serde_json::json!({"type":"future-thing","note":"hi"})).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(raw.len() as u32).to_be_bytes());
    bytes.push(TAG_JSON);
    bytes.extend_from_slice(&raw);
    w.write_all(&bytes).await.unwrap();
    drop(w);
    match decode_frame(&mut r).await.unwrap() {
        Some(ShareFrame::Unknown(v)) => assert_eq!(v["type"], "future-thing"),
        other => panic!("未知 type 必须落 ShareFrame::Unknown 原文，实为 {other:?}"),
    }
}

#[tokio::test]
async fn share_item_kind_tag_and_unknown_is_tolerated() {
    let t = ShareItem::Known(KnownShareItem::Text { body: "hi".into() });
    assert_eq!(t.kind(), Some("text"));
    assert_eq!(meta_file_item_kind(), Some("file"));
    // 新 kind 原文进 Unknown，不炸
    let v: ShareItem = serde_json::from_str(r#"{"kind":"handoff","device":"tv"}"#).unwrap();
    assert_eq!(v.kind(), None);
    match v {
        ShareItem::Unknown(o) => assert_eq!(o["device"], "tv"),
        other => panic!("{other:?}"),
    }
    // 已知 kind 的 serde 形态钉住（tag="kind" + snake_case）
    assert_eq!(serde_json::to_string(&t).unwrap(), r#"{"kind":"text","body":"hi"}"#);
}

fn meta_file_item_kind() -> Option<&'static str> {
    ShareItem::Known(KnownShareItem::File { name: "n".into(), size: 1, sha256: "x".into() }).kind()
}

#[tokio::test]
async fn token_serde_form_is_kebab_case_and_matches_as_str() {
    let all = [
        ShareToken::NoOverlayRoute, ShareToken::WriteTimeout, ShareToken::IdleTimeout,
        ShareToken::Busy, ShareToken::Checksum, ShareToken::ProtoMismatch,
        ShareToken::StorageCorrupt, ShareToken::StorageIo, ShareToken::SendClosed,
        ShareToken::UnknownPeer,
    ];
    assert_eq!(all.len(), 10, "ShareToken 必须是 10 个变体（spec §9）");
    for t in all {
        let s = serde_json::to_string(&t).unwrap();
        assert_eq!(s, format!("\"{}\"", t.as_str()), "{t:?}");
        assert!(t.as_str().bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            && !t.as_str().contains('_'), "{}", t.as_str());
        // parse 是 as_str 的逆：读库路径（Task 11 的 RESULT→人话）依赖这条双向一致性。
        assert_eq!(ShareToken::parse(t.as_str()), Some(t), "{t:?}");
    }
    assert_eq!(ShareToken::parse("NoOverlayRoute"), None, "snake/驼峰形态不是词表");
    assert_eq!(ShareToken::parse(""), None);
    assert_eq!(SHARE_PORT, 7443);
    assert_eq!(MAX_CHUNK, 64 * 1024);
}

/// RED→GREEN 证据（Task 9 误连门，修 osshare-proto 生产模块）：5 字节头一到，
/// 未知 tag 已成定局，必须当场 InvalidData——旧形态「读完 body 才查 tag」：
/// 老控制面帧 `[u32 len][JSON]`（无 tag）误投分享面时，tag 吃掉 JSON 首字节，
/// 帧内实存 body 恰比 len 少 1 字节；对端回完这一帧就静默 → decode_frame 吊死
/// 等最后 1 字节，终态 proto-mismatch 退化成非终态 idle-timeout/send-closed，
/// outbox 会对永远错的端口无限重拨（Task 9 门的反面教材）。
#[tokio::test]
async fn unknown_tag_fails_before_payload_arrives() {
    let (mut r, mut w) = tokio::io::duplex(128);
    w.write_all(&(60u32).to_be_bytes()).await.unwrap();
    w.write_all(&[b'{']).await.unwrap(); // 未知 tag；w 保活：流不断、body 永远不来
    let e = tokio::time::timeout(std::time::Duration::from_millis(200), decode_frame(&mut r))
        .await
        .expect("未知 tag 必须 5 字节头一到就判死，不许等 body")
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
}
