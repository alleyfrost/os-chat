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
///
/// P4（最终复盘 F-2）：payload 是 osnet 自有的分类 token（kebab-case，与 kind 一对一），
/// 不含上游 kind debug 名与 message 原文——last_error 快照列（osctl peers）逐字打印
/// `to_string()`，token 化即封死该旁路。原始上游证据降级为本函数一条 debug 日志，
/// 经 RUST_LOG=debug 获取（VPS 采集纪律见 m1-deploy-vps.md §6.2）。
pub fn classify_dataplane(e: &DataPlaneError) -> OsnetError {
    tracing::debug!("dataplane upstream error: {:?}: {}", e.kind(), e.message());
    match e.kind() {
        DataPlaneErrorKind::NoOverlayRoute => OsnetError::Unreachable("no-overlay-route".into()),
        k if matches!(
            k,
            DataPlaneErrorKind::InstanceStopped
                | DataPlaneErrorKind::HandleClosed
                | DataPlaneErrorKind::Cancelled
        ) =>
        {
            let token = match k {
                DataPlaneErrorKind::InstanceStopped => "instance-stopped",
                DataPlaneErrorKind::HandleClosed => "handle-closed",
                _ => "cancelled",
            };
            OsnetError::Unreachable(token.into())
        }
        DataPlaneErrorKind::DeadlineExceeded => OsnetError::Timeout("deadline-exceeded".into()),
        DataPlaneErrorKind::PathNotReady => OsnetError::Timeout("path-not-ready".into()),
        // Handshake 无实测形态（M0），VPS 次验收采集后在此补分支（设计 §9 R3）。
        // 兜底维持 Timeout（不重分桶，M0 no-merge 约束）。
        _ => OsnetError::Timeout("unclassified".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    /// 假上游 message 指纹：任何一条 payload 里出现即 P4 泄漏（F-2）。
    const UPSTREAM_MARK: &str = "UPSTREAM-RAW-7f3a1e: destination unreachable via overlay fabric";

    /// `DataPlaneError::new` 是 easytier pub(crate)——公开构造通道只有 `From<io::Error>`：
    /// ErrorKind 决定落到的 DataPlaneErrorKind，自定义 payload 携带可追踪的上游 message。
    /// 注：NoOverlayRoute/InstanceStopped 无 io::ErrorKind 映射，公开 API 不可构造，
    /// 其分支由 match 结构钉住（真形态归 VPS 次验收 §6.2 采集，dataplane 集成层覆盖）。
    fn dp(kind: io::ErrorKind) -> DataPlaneError {
        DataPlaneError::from(io::Error::new(kind, UPSTREAM_MARK))
    }

    #[test]
    fn unreachable_family_maps_to_cancelled_and_handle_closed_tokens() {
        // Interrupted→Cancelled、BrokenPipe→HandleClosed（From<io::Error> 映射表）
        for e in [
            classify_dataplane(&dp(io::ErrorKind::Interrupted)),
            classify_dataplane(&dp(io::ErrorKind::BrokenPipe)),
        ] {
            match &e {
                OsnetError::Unreachable(t) => {
                    assert!(
                        *t == "cancelled" || *t == "handle-closed",
                        "payload 应为分类 token，实为 {t:?}"
                    );
                }
                other => panic!("变体映射改变：期望 Unreachable，实为 {other:?}"),
            }
            assert!(!e.to_string().contains(UPSTREAM_MARK), "payload 泄漏上游原文：{e}");
        }
    }

    #[test]
    fn timeout_family_maps_to_deadline_and_path_tokens() {
        // TimedOut→DeadlineExceeded、NotConnected→PathNotReady：M0 结论表，不得与他族合并
        let d = classify_dataplane(&dp(io::ErrorKind::TimedOut));
        assert!(
            matches!(&d, OsnetError::Timeout(t) if t == "deadline-exceeded"),
            "{d:?}"
        );
        let p = classify_dataplane(&dp(io::ErrorKind::NotConnected));
        assert!(
            matches!(&p, OsnetError::Timeout(t) if t == "path-not-ready"),
            "{p:?}"
        );
        for e in [d, p] {
            assert!(!e.to_string().contains(UPSTREAM_MARK), "payload 泄漏上游原文：{e}");
        }
    }

    #[test]
    fn catch_all_folds_unknown_kinds_into_unclassified_timeout() {
        // ConnectionRefused/AddrInUse/Other→Io：兜底维持 Timeout（VPS §6.2 采集前不收窄）
        for k in [
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::AddrInUse,
            io::ErrorKind::Other,
        ] {
            let e = classify_dataplane(&dp(k));
            assert!(
                matches!(&e, OsnetError::Timeout(t) if t == "unclassified"),
                "兜底变体/token 改变：{e:?}"
            );
            assert!(!e.to_string().contains(UPSTREAM_MARK), "payload 泄漏上游原文：{e}");
        }
    }

    #[test]
    fn display_prefix_stays_classification_not_upstream_text() {
        // LAST_ERROR 快照列（osctl peers）逐字打印 to_string()：Display 前缀族不变 + 无 kind debug 名
        let e = classify_dataplane(&dp(io::ErrorKind::TimedOut));
        assert_eq!(e.to_string(), "timeout: deadline-exceeded");
        assert!(!e.to_string().contains("DeadlineExceeded"), "{e}");
    }
}
