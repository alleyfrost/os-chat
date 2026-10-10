use easytier_core::gateway::{DataPlaneError, DataPlaneErrorKind};
use thiserror::Error;

#[derive(Error, Debug, Clone)]
pub enum OsnetError {
    #[error("unreachable: {0}")]
    Unreachable(String),
    #[error("timeout: {0}")]
    Timeout(String),
    #[error("handshake: {0}")]
    Handshake(String),
    #[error("config: {0}")]
    Config(String),
}

/// M0 结论表落地：NoOverlayRoute=即时离线，DeadlineExceeded=卡满超时——分类不得合并。
pub fn classify_dataplane(e: &DataPlaneError) -> OsnetError {
    let msg = format!("{:?}: {}", e.kind(), e.message());
    match e.kind() {
        DataPlaneErrorKind::NoOverlayRoute => OsnetError::Unreachable(msg),
        k if matches!(
            k,
            DataPlaneErrorKind::InstanceStopped
                | DataPlaneErrorKind::HandleClosed
                | DataPlaneErrorKind::Cancelled
        ) =>
        {
            OsnetError::Unreachable(msg)
        }
        DataPlaneErrorKind::DeadlineExceeded | DataPlaneErrorKind::PathNotReady => {
            OsnetError::Timeout(msg)
        }
        // Handshake 无实测形态（M0），VPS 次验收采集后在此补分支（设计 §9 R3）。
        _ => OsnetError::Timeout(msg),
    }
}
