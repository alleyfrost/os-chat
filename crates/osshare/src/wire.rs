//! 分享面一条流上的帧收发。超时常量单点（spec §4.5）：集成/验收脚本经 env 注快参数。
//!
//! A9 纪律：本模块只借 `&mut` 两半，绝不 drop、绝不 shutdown——
//! 读半由调用方持有到 `recv_frame` 返回，写半持有到最后一帧 flush 完成。

use std::time::Duration;

pub const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(5);
/// 单实例同时接收上限，超出直接 busy（spec §4.5）。
pub const MAX_CONCURRENT_TRANSFERS: usize = 8;

#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub write: Duration,
    pub idle: Duration,
    pub dial: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self { write: WRITE_TIMEOUT, idle: IDLE_TIMEOUT, dial: DIAL_TIMEOUT }
    }
}

impl Timeouts {
    /// 与 `osnet::HeartbeatConfig::from_env` 同款做法：只暴露测试/开发需要的键，默认即生产值。
    pub fn from_env() -> Self {
        fn ms(key: &str) -> Option<Duration> {
            std::env::var(key).ok().and_then(|v| v.parse::<u64>().ok()).map(Duration::from_millis)
        }
        let d = Self::default();
        Self {
            write: ms("OSSHARE_WRITE_TIMEOUT_MS").unwrap_or(d.write),
            idle: ms("OSSHARE_IDLE_TIMEOUT_MS").unwrap_or(d.idle),
            dial: ms("OSSHARE_DIAL_TIMEOUT_MS").unwrap_or(d.dial),
        }
    }
}

/// 流式读写共用的唯一缓冲形状（永不为整文件建 Vec<u8>）。
pub fn chunk_buf() -> Vec<u8> {
    vec![0u8; osshare_proto::MAX_CHUNK]
}

pub async fn send_msg(
    w: &mut osnet::transport::BoxedWrite,
    to: Duration,
    msg: &osshare_proto::ShareMsg,
) -> Result<(), crate::error::ShareError> {
    let frame = osshare_proto::ShareFrame::Msg(msg.clone());
    let r = tokio::time::timeout(to, osshare_proto::encode_frame(w, &frame)).await;
    match r {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(crate::error::ShareError::io(e.kind(), format!("send msg: {e}"))),
        Err(_) => Err(crate::error::ShareError::token(
            osshare_proto::ShareToken::WriteTimeout,
            "frame write timed out",
        )),
    }
}

/// BIN 帧直写：不拷 payload（`ShareFrame::Bin(bytes.to_vec())` 每片白扔 64KiB，G7 预算不允许）。
/// `ShareFrame::Bin` 因此只用于接收侧。
async fn write_bin<W: tokio::io::AsyncWrite + Unpin>(
    w: &mut W,
    bytes: &[u8],
) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    debug_assert!(bytes.len() <= osshare_proto::MAX_CHUNK);
    if bytes.len() > osshare_proto::MAX_CHUNK {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "bin chunk over MAX_CHUNK",
        ));
    }
    let mut head = [0u8; 5];
    head[..4].copy_from_slice(&(bytes.len() as u32).to_be_bytes());
    head[4] = osshare_proto::TAG_BIN;
    w.write_all(&head).await?;
    w.write_all(bytes).await?;
    w.flush().await
}

pub async fn send_bin(
    w: &mut osnet::transport::BoxedWrite,
    to: Duration,
    bytes: &[u8],
) -> Result<(), crate::error::ShareError> {
    let r = tokio::time::timeout(to, write_bin(w, bytes)).await;
    match r {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(crate::error::ShareError::io(e.kind(), format!("send bin: {e}"))),
        Err(_) => Err(crate::error::ShareError::token(
            osshare_proto::ShareToken::WriteTimeout,
            "chunk write timed out",
        )),
    }
}

pub async fn recv_frame(
    r: &mut osnet::transport::BoxedRead,
    to: Duration,
) -> Result<Option<osshare_proto::ShareFrame>, crate::error::ShareError> {
    match tokio::time::timeout(to, osshare_proto::decode_frame(r)).await {
        Ok(Ok(v)) => Ok(v),
        // 截断/非法帧：按 kind 分桶——协议里没有「忽略半截帧」这一档
        Ok(Err(e)) => Err(match e.kind() {
            // tag 非法 / 长度越界 = 对端根本不讲分享帧（两端口误连的形态）→ 终态协议错，
            // 不许归 send-closed（那是非终态，outbox 会无限退避重拨一个永远错的端口）
            std::io::ErrorKind::InvalidData => crate::error::ShareError::token(
                osshare_proto::ShareToken::ProtoMismatch,
                format!("frame decode: {e}"),
            ),
            // 半截头/半截 body（UnexpectedEof）= 对端断在帧中间 → 通道不可信，保留 tmp 走续传
            _ => crate::error::ShareError::token(
                osshare_proto::ShareToken::SendClosed,
                format!("frame decode: {e}"),
            ),
        }),
        Err(_) => Err(crate::error::ShareError::token(
            osshare_proto::ShareToken::IdleTimeout,
            "no frame before idle timeout",
        )),
    }
}
