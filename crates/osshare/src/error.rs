//! ShareError：对外只有 kebab-case token（P4）；detail 只进 tracing，绝不跨 IPC/DB/契约行。

use osnet::OsnetError;
use osshare_proto::ShareToken;

/// `Display` 恒等于 `token.as_str()`——任何 `format!("{e}")` 落进 UI/日志契约行的都是 token。
#[derive(Debug, Clone, PartialEq)]
pub struct ShareError {
    pub token: ShareToken,
    pub detail: String,
}

impl std::fmt::Display for ShareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.token.as_str())
    }
}

impl std::error::Error for ShareError {}

impl ShareError {
    pub fn token(token: ShareToken, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        tracing::debug!("share error {}: {detail}", token.as_str());
        Self { token, detail }
    }

    /// osnet 四类 → token（spec §9：复用 classify_dataplane 已确立的口径，不重分桶）。
    /// `ShareError::osnet` 的生产调用点全仓唯一 = `client.rs` 里 `transport.dial` 的 `map_err`，
    /// 而 dial 只产 Timeout/Unreachable ⇒ `Config` 在分享路径上不可达；
    /// 留臂不是死码，是它哪天泄漏过来时仍有确定的桶（删臂就变成 panic 面）。
    pub fn osnet(e: &OsnetError) -> Self {
        let token = match e {
            OsnetError::Unreachable(_) => ShareToken::NoOverlayRoute,
            OsnetError::Timeout(_) => ShareToken::WriteTimeout,
            OsnetError::Handshake(_) => ShareToken::SendClosed,
            OsnetError::Config(_) => ShareToken::StorageIo,
        };
        Self::token(token, e.to_string())
    }

    /// 本机文件 IO：path/临时文件族一律 StorageIo；写通道 broken/closed 归 SendClosed。
    pub fn io(kind: std::io::ErrorKind, detail: impl Into<String>) -> Self {
        let token = match kind {
            std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::WriteZero
            | std::io::ErrorKind::NotConnected => ShareToken::SendClosed,
            _ => ShareToken::StorageIo,
        };
        Self::token(token, detail.into())
    }

    pub fn storage(detail: impl Into<String>) -> Self {
        Self::token(ShareToken::StorageIo, detail)
    }

    pub fn corrupt(detail: impl Into<String>) -> Self {
        Self::token(ShareToken::StorageCorrupt, detail)
    }
}

/// 唯一文案表：`osctl` 与 app 共用，避免两处漂移（spec §9）。
pub fn user_copy(t: ShareToken) -> &'static str {
    match t {
        ShareToken::NoOverlayRoute => "对方设备当前不可达（离线或未组网），已排队等待自动重发",
        ShareToken::WriteTimeout => "链路写入超时，已排队等待自动重发",
        ShareToken::IdleTimeout => "传输中途无响应，已保留进度等待续传",
        ShareToken::Busy => "对方正在处理其他传输，稍后自动重发",
        ShareToken::Checksum => "文件校验不一致，已放弃续传整传重发仍未成功",
        ShareToken::ProtoMismatch => "对方版本过旧，请在接收端升级后重试",
        ShareToken::StorageCorrupt => "本机记录库已损坏并自动重建，历史收件箱可能需要重新接收",
        ShareToken::StorageIo => "本机存储读写失败，请检查磁盘空间与目录权限",
        ShareToken::SendClosed => "传输通道已关闭，正在自动重试",
        ShareToken::UnknownPeer => "该设备不在当前圈子里，或已被移出",
    }
}
