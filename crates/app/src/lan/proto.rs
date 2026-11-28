//! LAN 帧：UDP（裸 JSON，数据报即边界）与 TCP（u16 BE 长度前缀 + JSON）共用一个枚举。
//! 解析失败绝不 panic：UDP 侧回 None（丢弃 + debug 留痕，payload 不进日志），
//! TCP 侧回 io::Error(InvalidData)——直连会话随即终止，坏帧不许当半条消息往下走。

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const PROTO_V1: u8 = 1;
/// TCP 单帧上限。长度前缀是 u16，65535 本就是天花板——这条常量钉的是「协议意图」，
/// 校验分支因此恒等于 `len == 0` 拒绝（0 是心跳/空帧的暗号，我们不用）。
const MAX_FRAME: usize = 64 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum LanFrame {
    /// M5d：`chost` = 发方在**圈子面**的主机名（`dev-N`），跨平面合并的键。
    /// 只上 ping/pong 两帧，不上 hello：这一格的读者是「**还不认识我**的那台设备」，而它只在
    /// UDP 发现腿上第一次见到我（直连 hello 到达时，发送方早已在收方的登记表里——拨不上号就发不了直连）。
    /// `None`（未入圈 / 版本旧）不上线，`Some` 逐字上线。它是广播腿每轮都要发的字段，
    /// 所以比 U141 多一条 `skip_serializing_if`——没入圈的机器不该为这个键白占字节。
    Ping {
        v: u8,
        host: String,
        disp: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chost: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uid: Option<String>,
    },
    Pong {
        v: u8,
        host: String,
        disp: String,
        ip: String,
        tcp: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chost: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uid: Option<String>,
    },
    Bye { v: u8, host: String },
    Hello { v: u8, host: String, disp: String },
    /// kind: "text"（body 必 Some）| "file"（name/size 必给，body 为 None，字节随后走裸流）
    ///
    /// `sha256`（U141）：文件字节体的**声明摘要**——发送侧读一遍源文件算出来，先于字节到达，
    /// 收件方比对完自己那份增量哈希才入库。没有它，收件方存进去的 sha 只是「我对收到的字节算的」，
    /// 途中的损坏会被记成一条校验通过的摘要（自证）。旧对端不发这一格 → `None` → 退回自证行为，
    /// 所以字段必须带 `#[serde(default)]`：少了它，旧帧在新版本这边直接解不出来，
    /// 兼容窗口就变成「升级即断链」。
    Msg {
        v: u8,
        id: String,
        kind: String,
        body: Option<String>,
        name: Option<String>,
        size: i64,
        #[serde(default)]
        sha256: Option<String>,
    },
    /// U145 钉（codec 面）：`why` 是拒收**类别**，不是文字——理由只回三档枚举，
    /// 人话文案永远由发送侧的单源常量表出（对端写什么都不进本机的界面与日志）。
    /// 与 U141 同一套兼容口径：字段在末尾 + `#[serde(default)]`，旧对端的 ack 没这一格解成 `None`，
    /// `None` 映射回原来那条合并文案；旧对端收到带新格的 ack 靠「多余字段要容忍」那条。
    Ack {
        v: u8,
        id: String,
        ok: bool,
        #[serde(default)]
        why: Option<AckWhy>,
    },
    Invite { v: u8, host: String, disp: String, network_name: String, code: String },
}

/// 拒收理由的封闭集。形状刻意只有三档：
/// - 用户点拒与确认窗超时**不拆**——拆开发送侧就多知道一件「对面那个人主动按了拒绝」，
///   这是确认门要留给收件人的隐私（spec §5.2）。
/// - 每一档都对应发送侧**下一步动作不同**，这才是值得拆的理由：重发 / 让对方腾磁盘 / 重试连接。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AckWhy {
    /// 声明摘要与收到的字节不符：字节在途中坏了，重发有可能成。
    Corrupt,
    /// 收件方本机写不下去（建 tmp、落盘、rename、入库）：重发也白搭，得先腾磁盘或权限。
    Storage,
    /// 字节流在到达声明长度之前断了：连接掉了，不是对面不想要。
    Interrupted,
}

pub fn udp_encode(f: &LanFrame) -> Vec<u8> {
    serde_json::to_vec(f).expect("LanFrame 恒可序列化")
}

pub fn udp_decode(bytes: &[u8]) -> Option<LanFrame> {
    match serde_json::from_slice::<LanFrame>(bytes) {
        Ok(f) => Some(f),
        Err(e) => {
            tracing::debug!("lan udp 帧丢弃: {e}");
            None
        }
    }
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    f: &LanFrame,
) -> std::io::Result<()> {
    let body = serde_json::to_vec(f)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let len = u16::try_from(body.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame too big"))?;
    w.write_all(&len.to_be_bytes()).await?;
    w.write_all(&body).await?;
    w.flush().await
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Option<LanFrame>> {
    // read_exact 而非 read：半截头（1 字节）自己凑不齐，UnexpectedEof 即「对端没了」，
    // 与「帧坏了一半」在下文分两档归因——头缺是 EOF，体缺是 InvalidData。
    let mut head = [0u8; 2];
    match r.read_exact(&mut head).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u16::from_be_bytes(head) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame length illegal",
        ));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "frame truncated")
        }
        other => other.into(),
    })?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("frame json: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn udp_roundtrip_and_bad_frames_none() {
        let f = LanFrame::Ping { v: PROTO_V1, host: "dev-1".into(), disp: "MBA".into(), chost: None, uid: None };
        assert_eq!(udp_decode(&udp_encode(&f)), Some(f));
        assert_eq!(udp_decode(b"not json"), None);
        assert_eq!(udp_decode(b"{}"), None, "缺字段");
        assert_eq!(
            udp_decode(br#"{"t":"ping","v":1,"host":"a","disp":"b","extra":1}"#)
                .map(|x| matches!(x, LanFrame::Ping { .. })),
            Some(true),
            "多余字段要能容忍"
        );
    }

    #[tokio::test]
    async fn tcp_frame_len_prefix_roundtrip_and_eof() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let frame = LanFrame::Ack { v: PROTO_V1, id: "x1".into(), ok: true, why: None };
        write_frame(&mut client, &frame).await.unwrap();
        assert_eq!(read_frame(&mut server).await.unwrap(), Some(frame));
        drop(client);
        assert_eq!(read_frame(&mut server).await.unwrap(), None, "EOF 干净返回 None");
    }

    /// F-8 钉（codec 侧不变式）：超帧在本地 write_frame 就拒不发出（InvalidInput，
    /// 「frame too big」），一个字节都不许进流——这是直连侧专属文案的唯一归因来源。
    #[tokio::test]
    async fn tcp_write_frame_rejects_oversized_with_invalid_input() {
        let (mut client, mut server) = tokio::io::duplex(64);
        let big = LanFrame::Msg {
            v: PROTO_V1,
            id: "x".into(),
            kind: "text".into(),
            body: Some("a".repeat(70 * 1024)),
            name: None,
            size: 0,
            sha256: None,
        };
        let e = write_frame(&mut client, &big).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "超帧=本地前置校验不过");
        drop(client);
        let mut sink = Vec::new();
        let n = tokio::io::AsyncReadExt::read_to_end(&mut server, &mut sink)
            .await
            .unwrap();
        assert_eq!(n, 0, "拒发即一个字节都不许进流");
    }

    #[tokio::test]
    async fn tcp_garbage_tag_is_invalid_data() {
        use tokio::io::AsyncWriteExt;
        let (mut client, mut server) = tokio::io::duplex(64);
        client.write_all(&(2u16).to_be_bytes()).await.unwrap();
        client.write_all(b"{}").await.unwrap();
        drop(client);
        let e = read_frame(&mut server).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn tcp_zero_length_is_invalid_data() {
        use tokio::io::AsyncWriteExt;
        let (mut client, mut server) = tokio::io::duplex(64);
        client.write_all(&0u16.to_be_bytes()).await.unwrap();
        drop(client);
        let e = read_frame(&mut server).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData, "长度 0 必须被拒");
    }

    #[tokio::test]
    async fn tcp_truncated_body_is_invalid_data() {
        use tokio::io::AsyncWriteExt;
        let (mut client, mut server) = tokio::io::duplex(64);
        // 声明 10 字节却只喂 3 就关闭：read_exact 的 UnexpectedEof 必须归一成 InvalidData，
        // 而不是把半截流当成干净 EOF（那会让直连服务端悄悄丢一条其实损坏的消息）。
        client.write_all(&10u16.to_be_bytes()).await.unwrap();
        client.write_all(b"abc").await.unwrap();
        drop(client);
        let e = read_frame(&mut server).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData, "截断体要报错不是吞掉");
    }

    /// U141 钉（codec 面）：`Msg` 的声明摘要格是**可选**的，两个方向都要兼容。
    /// 旧对端的帧里根本没有 `sha256` 这一格——解出来必须是 `None`，而不是整帧判坏
    /// （判坏等于把「对端版本旧」变成「消息丢了」，那是回归）。新格加在末尾且带
    /// `#[serde(default)]` 正是为了这一条；旧对端收到带新格的帧靠的是上面那条「多余字段要容忍」。
    #[test]
    fn msg_frame_declared_sha_is_optional_in_both_directions() {
        let old = br#"{"t":"msg","v":1,"id":"x1","kind":"file","body":null,"name":"a.bin","size":10}"#;
        match udp_decode(old) {
            Some(LanFrame::Msg { sha256, id, size, .. }) => {
                assert_eq!(sha256, None, "旧帧没有这一格，要解成 None");
                assert_eq!(id, "x1");
                assert_eq!(size, 10);
            }
            other => panic!("旧形状的文件帧解不出来: {other:?}"),
        }
        let declared = "ab".repeat(32);
        let f = LanFrame::Msg {
            v: PROTO_V1,
            id: "x2".into(),
            kind: "file".into(),
            body: None,
            name: Some("a.bin".into()),
            size: 10,
            sha256: Some(declared.clone()),
        };
        assert_eq!(udp_decode(&udp_encode(&f)), Some(f), "声明出去的帧要能逐字回来");
        // text 帧不声明摘要：这一格恒 None，不许因为加了字段就变成 Some("")
        let t = br#"{"t":"msg","v":1,"id":"x3","kind":"text","body":"hi","name":null,"size":0}"#;
        assert!(matches!(udp_decode(t), Some(LanFrame::Msg { sha256: None, .. })));
    }

    /// U145 钉（codec 面）：拒收**理由**也是可选格，口径与上面那条一致——
    /// 旧对端的 ack 没有 `why`，解出来必须是 `None`（映射回原来那条合并文案），不许整帧判坏。
    /// 三档枚举走 snake_case 线上形状：这一格是对端与人都会读到的档，别留 CamelCase。
    #[test]
    fn ack_frame_reason_is_optional_and_snake_case() {
        let old = br#"{"t":"ack","v":1,"id":"x1","ok":false}"#;
        match udp_decode(old) {
            Some(LanFrame::Ack { ok: false, why, id, .. }) => {
                assert_eq!(why, None, "旧 ack 没有这一格，要解成 None");
                assert_eq!(id, "x1");
            }
            other => panic!("旧形状的 ack 解不出来: {other:?}"),
        }
        for w in [AckWhy::Corrupt, AckWhy::Storage, AckWhy::Interrupted] {
            let f = LanFrame::Ack { v: PROTO_V1, id: "x2".into(), ok: false, why: Some(w) };
            assert_eq!(udp_decode(&udp_encode(&f)), Some(f.clone()), "{f:?} 要逐字回来");
        }
        let wire = udp_encode(&LanFrame::Ack {
            v: PROTO_V1,
            id: "x3".into(),
            ok: false,
            why: Some(AckWhy::Corrupt),
        });
        let needle = b"\"why\":\"corrupt\"";
        assert!(
            wire.windows(needle.len()).any(|w| w == needle),
            "线上形状要认得出 snake_case 的 why"
        );
        // 接受的那一枚恒不带理由
        assert!(matches!(
            udp_decode(br#"{"t":"ack","v":1,"id":"x4","ok":true}"#),
            Some(LanFrame::Ack { ok: true, why: None, .. })
        ));
    }

    /// M5d 钉（codec 面）：发现两帧各带一个**可选**的圈子主机名格 `chost`——它是跨平面合并的键。
    /// 口径与 U141/U145 同一条：字段在末尾 + `#[serde(default)]`，旧对端的 ping/pong
    /// 没有这一格必须解成 `None`（`None` = 这一发不合并，退回今天那两个节点；判坏则等于把
    /// 「对面版本旧」变成「对面消失了」，那是回归）。
    /// 用 `Option<String>` 而不是空串：空串要再解释一次「未入圈」还是「旧版本」，而这两件都不是键。
    /// hello 不在这张名单上——合并键的读者是还没认识你的设备，直连腿到达时那一读早已过去。
    #[test]
    fn identity_frames_carry_optional_circle_host() {
        for old in [
            br#"{"t":"ping","v":1,"host":"lan-a","disp":"A"}"#.as_slice(),
            br#"{"t":"pong","v":1,"host":"lan-a","disp":"A","ip":"192.0.2.7","tcp":11010}"#.as_slice(),
        ] {
            let f = udp_decode(old).expect("旧形状的两帧照常解得出来");
            let chost = match f {
                LanFrame::Ping { chost, .. } | LanFrame::Pong { chost, .. } => chost,
                other => panic!("形状不是两帧之一: {other:?}"),
            };
            assert_eq!(chost, None, "旧对端没有 chost 这一格，要解成 None");
        }

        for f in [
            LanFrame::Ping { v: PROTO_V1, host: "lan-a".into(), disp: "A".into(), chost: Some("dev-1".into()), uid: None },
            LanFrame::Pong {
                v: PROTO_V1,
                host: "lan-a".into(),
                disp: "A".into(),
                ip: "192.0.2.7".into(),
                tcp: 11010,
                chost: Some("dev-1".into()),
                uid: None,
            },
        ] {
            assert_eq!(udp_decode(&udp_encode(&f)), Some(f.clone()), "{f:?} 要逐字回来");
        }

        // 线上形状认得出 key（前端与别的取面都按这个字面判存在）
        let wire = udp_encode(&LanFrame::Ping {
            v: PROTO_V1,
            host: "lan-a".into(),
            disp: "A".into(),
            chost: Some("dev-1".into()),
            uid: None,
        });
        let needle = b"\"chost\":\"dev-1\"";
        assert!(wire.windows(needle.len()).any(|w| w == needle), "线上要带 chost 这个 key");
        // 未入圈那一发不带键（而不是带 null）：省字节，也让线上形状与旧版本逐字相同
        let none_wire = udp_encode(&LanFrame::Ping {
            v: PROTO_V1,
            host: "lan-a".into(),
            disp: "A".into(),
            chost: None,
            uid: None,
        });
        assert!(!none_wire.windows(5).any(|w| w == b"chost"), "None 不该把这一格写上线");
    }
}
