use osshare_proto::{encode, decode, KnownMsg, Msg, MAX_FRAME_LEN, PROTO_VERSION};
use tokio::io::AsyncWriteExt;

fn all() -> Vec<Msg> {
    vec![
        Msg::Known(KnownMsg::Hello { proto: PROTO_VERSION, hostname: "dev-1".into(), display_name: "MBA \"work\"".into() }),
        Msg::Known(KnownMsg::Ping { seq: 7, ts_millis: 1728000000000 }),
        Msg::Known(KnownMsg::Pong { seq: 7 }),
        Msg::Known(KnownMsg::RosterHint),
        Msg::Known(KnownMsg::Bye { reason: "leaving".into() }),
    ]
}

#[tokio::test]
async fn roundtrip_all_known_types() {
    for msg in all() {
        let (mut r, mut w) = tokio::io::duplex(4096);
        let m = msg.clone();
        let (rx, res) = tokio::join!(
            async move { decode(&mut r).await },
            async move { encode(&mut w, &m).await }
        );
        res.unwrap();
        assert_eq!(rx.unwrap().as_ref(), Some(&msg), "{msg:?}");
    }
}

#[tokio::test]
async fn clean_eof_is_none() {
    let (r, _w) = tokio::io::duplex(16);
    drop(_w);
    let mut r = r;
    assert_eq!(decode(&mut r).await.unwrap(), None);
}

#[tokio::test]
async fn truncated_body_is_err() {
    let (mut r, mut w) = tokio::io::duplex(64);
    w.write_u32(10).await.unwrap(); // 声称 10 字节
    w.write_all(b"abc").await.unwrap(); // 只给 3 字节
    w.shutdown().await.unwrap(); // 关写端 → 读侧 EOF
    assert!(decode(&mut r).await.is_err());
}

#[tokio::test]
async fn oversized_len_rejected() {
    let (mut r, mut w) = tokio::io::duplex(64);
    w.write_u32(MAX_FRAME_LEN + 1).await.unwrap();
    assert!(decode(&mut r).await.is_err());
}

#[tokio::test]
async fn unknown_type_decodes_as_unknown() {
    let (mut r, mut w) = tokio::io::duplex(4096);
    let json = br#"{"type":"clipboard_sync","x":1}"#;
    let (rx, _) = tokio::join!(
        async move { decode(&mut r).await },
        async move {
            w.write_u32(json.len() as u32).await.unwrap();
            w.write_all(json).await.unwrap();
        }
    );
    match rx.unwrap().unwrap() {
        Msg::Unknown(v) => assert_eq!(v["type"], "clipboard_sync"),
        other => panic!("expected Unknown, got {other:?}"),
    }
}

#[tokio::test]
async fn invalid_json_is_err() {
    let (mut r, mut w) = tokio::io::duplex(64);
    let bad = b"{not json";
    let (rx, _) = tokio::join!(
        async move { decode(&mut r).await },
        async move {
            w.write_u32(bad.len() as u32).await.unwrap();
            w.write_all(bad).await.unwrap();
        }
    );
    assert!(rx.is_err());
}
