use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const MAX_FRAME_LEN: u32 = 64 * 1024;
pub const PROTO_VERSION: u8 = 1;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KnownMsg {
    Hello { proto: u8, hostname: String, display_name: String },
    Ping { seq: u64, ts_millis: u64 },
    Pong { seq: u64 },
    RosterHint,
    /// 改名直连通知：对端收到即刷新链路显示名（旧版本解成 Unknown 忽略）。
    Identity { display_name: String },
    Bye { reason: String },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Msg {
    Known(KnownMsg),
    Unknown(serde_json::Value),
}

pub async fn encode<W: tokio::io::AsyncWrite + Unpin>(w: &mut W, msg: &Msg) -> std::io::Result<()> {
    let json = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if json.len() as u32 > MAX_FRAME_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame too large"));
    }
    w.write_u32(json.len() as u32).await?;
    w.write_all(&json).await?;
    w.flush().await
}

pub async fn decode<R: tokio::io::AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Option<Msg>> {
    let mut hdr = [0u8; 4];
    let mut off = 0;
    while off < 4 {
        let n = r.read(&mut hdr[off..]).await?;
        if n == 0 {
            // 头部未读到任何字节即 EOF → 干净关闭；读到半截是协议错误
            return if off == 0 { Ok(None) } else { Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)) };
        }
        off += n;
    }
    let len = u32::from_be_bytes(hdr);
    if len > MAX_FRAME_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame over 64KiB"));
    }
    let mut buf = vec![0u8; len as usize];
    let mut off = 0;
    while off < buf.len() {
        let n = r.read(&mut buf[off..]).await?;
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        off += n;
    }
    let v: serde_json::Value = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let msg = serde_json::from_value::<Msg>(v.clone())
        .unwrap_or(Msg::Unknown(v));
    Ok(Some(msg))
}

// ===================== 分享帧协议（M2，spec §4）=====================

/// 分享面端口（虚IP 上；控制面 CTRL_PORT=7442 由 osnet 持有）。
pub const SHARE_PORT: u16 = 7443;
/// 单帧 payload 上限：BIN chunk 与 JSON 帧同界（= MAX_FRAME_LEN）。
pub const MAX_CHUNK: usize = 64 * 1024;
pub const TAG_JSON: u8 = 0x0B;
pub const TAG_BIN: u8 = 0x0D;

/// 线上可见错误 token（spec §9）。定义在 proto：`Ack.error` 是线上字段，
/// osshare::error 只做本地包装与文案表，否则会出现 proto → osshare 的反向依赖。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum ShareToken {
    NoOverlayRoute,
    WriteTimeout,
    IdleTimeout,
    Busy,
    Checksum,
    ProtoMismatch,
    StorageCorrupt,
    StorageIo,
    SendClosed,
    UnknownPeer,
}

impl ShareToken {
    /// kebab-case 字面量：与 serde 形态一致（tests/frame.rs 逐变体断言相等）。
    pub fn as_str(&self) -> &'static str {
        match self {
            ShareToken::NoOverlayRoute => "no-overlay-route",
            ShareToken::WriteTimeout => "write-timeout",
            ShareToken::IdleTimeout => "idle-timeout",
            ShareToken::Busy => "busy",
            ShareToken::Checksum => "checksum",
            ShareToken::ProtoMismatch => "proto-mismatch",
            ShareToken::StorageCorrupt => "storage-corrupt",
            ShareToken::StorageIo => "storage-io",
            ShareToken::SendClosed => "send-closed",
            ShareToken::UnknownPeer => "unknown-peer",
        }
    }

    /// `as_str` 的逆：outbox.error_token 从库里读回来要给人话（`user_copy`）时的唯一入口。
    /// 词表只许有这一处定义——osctl / app 不许自己 match 字符串。
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "no-overlay-route" => Some(ShareToken::NoOverlayRoute),
            "write-timeout" => Some(ShareToken::WriteTimeout),
            "idle-timeout" => Some(ShareToken::IdleTimeout),
            "busy" => Some(ShareToken::Busy),
            "checksum" => Some(ShareToken::Checksum),
            "proto-mismatch" => Some(ShareToken::ProtoMismatch),
            "storage-corrupt" => Some(ShareToken::StorageCorrupt),
            "storage-io" => Some(ShareToken::StorageIo),
            "send-closed" => Some(ShareToken::SendClosed),
            "unknown-peer" => Some(ShareToken::UnknownPeer),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KnownShareItem {
    Text { body: String },
    File { name: String, size: u64, sha256: String },
}

/// 扩展口子：新 kind 即 `Unknown` 原文保留（总 spec §5），UI 显示「请升级接收端」。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum ShareItem {
    Known(KnownShareItem),
    Unknown(serde_json::Value),
}

impl ShareItem {
    /// inbox.kind 列取值：Some("text"|"file") 或 None（未知 kind 落库存 "unknown"）。
    pub fn kind(&self) -> Option<&'static str> {
        match self {
            ShareItem::Known(KnownShareItem::Text { .. }) => Some("text"),
            ShareItem::Known(KnownShareItem::File { .. }) => Some("file"),
            ShareItem::Unknown(_) => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShareMsg {
    Hello { proto: u8, hostname: String, display_name: String },
    ShareMeta {
        id: String,
        item: ShareItem,
        total_size: u64,
        sha256: Option<String>,
        created_at: u64,
    },
    End,
    ResumeFor { id: String },
    Resume { offset: u64 },
    Ack { ok: bool, already_had: bool, error: Option<ShareToken> },
    Bye { reason: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum ShareFrame {
    Msg(ShareMsg),
    Bin(Vec<u8>),
    /// 未知 type 的 JSON 帧：原文保留，不崩不丢（前向兼容）。
    Unknown(serde_json::Value),
}

fn invalid_data(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())
}

/// `[u32 BE payload 长度][tag][payload]`；不 shutdown（A9 由调用方管两半的生命周期）。
pub async fn encode_frame<W: tokio::io::AsyncWrite + Unpin>(
    w: &mut W,
    frame: &ShareFrame,
) -> std::io::Result<()> {
    let (tag, payload): (u8, Vec<u8>) = match frame {
        ShareFrame::Msg(m) => (TAG_JSON, serde_json::to_vec(m).map_err(invalid_data)?),
        ShareFrame::Unknown(v) => (TAG_JSON, serde_json::to_vec(v).map_err(invalid_data)?),
        ShareFrame::Bin(b) => (TAG_BIN, b.clone()),
    };
    if payload.len() > MAX_CHUNK {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "frame payload over MAX_CHUNK",
        ));
    }
    let mut head = [0u8; 5];
    head[..4].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    head[4] = tag;
    w.write_all(&head).await?;
    w.write_all(&payload).await?;
    w.flush().await
}

pub async fn decode_frame<R: tokio::io::AsyncRead + Unpin>(
    r: &mut R,
) -> std::io::Result<Option<ShareFrame>> {
    let mut head = [0u8; 5];
    let mut off = 0;
    while off < 5 {
        let n = r.read(&mut head[off..]).await?;
        if n == 0 {
            // 干净 EOF 只在「一字节都没读到」时成立；半截头是协议错
            return if off == 0 {
                Ok(None)
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof))
            };
        }
        off += n;
    }
    let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    if len > MAX_CHUNK {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame over 64KiB",
        ));
    }
    // Task 9 修复（端到端补链门的 RED 证据）：tag 判定必须在读 body 之前。
    // 5 字节头一到，未知 tag 即成定局；旧顺序「读完 len 字节才查 tag」遇到
    // 只回一帧就静默的老控制面（`[u32 len][JSON]`，tag 位吃掉 JSON 首字节，
    // 帧内 body 恒比 len 少 1）会吊死等最后 1 字节，让终态 proto-mismatch
    // 退化成非终态超时——outbox 于是无限重拨一个永远错的端口。
    // 快速拒绝留下的残帧无所谓：调用方（recv_frame 归类后）本就丢弃整条连接。
    if !matches!(head[4], TAG_JSON | TAG_BIN) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unknown frame tag {:#04x}", head[4]),
        ));
    }
    let mut buf = vec![0u8; len];
    let mut off = 0;
    while off < buf.len() {
        let n = r.read(&mut buf[off..]).await?;
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        off += n;
    }
    match head[4] {
        TAG_BIN => Ok(Some(ShareFrame::Bin(buf))),
        TAG_JSON => {
            let v: serde_json::Value = serde_json::from_slice(&buf).map_err(invalid_data)?;
            let decoded = serde_json::from_value::<ShareMsg>(v.clone());
            Ok(Some(match decoded {
                Ok(m) => ShareFrame::Msg(m),
                Err(_) => ShareFrame::Unknown(v),
            }))
        }
        // 结构上不可达：`:238` 的 `matches!` 已在读 body 之前拒掉未知 tag。留这一臂是穷尽性
        // 防御——新增 tag 常量时若忘了同步改 `:238`，新 tag 会落到这里被判 InvalidData 而不是被解析。
        other => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unknown frame tag {other:#04x}"),
        )),
    }
}
