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
