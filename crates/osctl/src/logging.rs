//! logging.rs：osctl 的日志出口（补 m2-app-acceptance.md §5 欠账表里「osctl 无 tracing subscriber」那一行）。
//!
//! 两条口径，都是被现场坑过才这么定的：
//! 1. **默认 off**。osctl 的 stdout 是契约行（`EVENT`/`STATE`/`RECV`/`OUT`/表头），失败文案占 stderr 一行，
//!    两边都有门在逐字断言（`scripts/m1/*`、`scripts/m2/*`）。今天这个 bin 一个字都不打，
//!    所以「装个 subscriber 顺便 warn」会把每一条既有门都变成可疑——默认必须与今天的可观察行为**逐字相同**。
//!    要看日志就显式 `RUST_LOG=debug osctl …`，这是 opt-in，不是回归。
//! 2. **上游 easytier 系永远压 off**。app 侧那条同源的卫生口径写在 `app::DEV_DEFAULT_FILTER` 顶注里，
//!    但它压的是 debug/info；这里要更严一档：easytier 2.7 打身份的那行是 **WARN**
//!    （`peers/foreign_network/client.rs:37` 一次 Debug-print 两枚结构体：`?get_conn_info()` 带 network_name、
//!    隧道三枚 URL 与 noise 公私钥，`?get_network_identity()` 带 network_name 与 `network_secret_digest` 真值）。
//!    它**没有明文**——`get_network_identity()` 把 `network_secret` 写死成 `None`（`peer_conn.rs:1410-1421`）；
//!    拦它拦的是「圈子名 + 对端 URL + 摘要」这一组标识，摘要那一格另有门拦在档外
//!    （`crates/osnet/tests/archive_hygiene.rs`）。osctl 的日志天然是要 `2>` 进文件、进归档的，
//!    所以拼出来的 spec 末尾固定追加三条 `=off`，
//!    排在用户那段之后——EnvFilter 里后写的同 target 指令覆盖先写的 ⇒ `RUST_LOG=easytier_core=debug` 也压不动。
//!    真要读上游：去 VPS 上那一发 hub（M1 采集走的就是它），别让上面那一组落在用户机器上。
use tracing_subscriber::EnvFilter;

/// 上游那三个 crate 的库名（Cargo.lock:1935/2040/2107 就是 `easytier`、`easytier-core`、
/// `easytier-proto`；tracing target 前缀用下划线）。依赖图里没有第四个 easytier_*，这条清单是穷举。
const UPSTREAM_TARGETS: [&str; 3] = ["easytier", "easytier_core", "easytier_proto"];

/// 把（可能没有的）`RUST_LOG` 与卫生钉拼成一条 EnvFilter spec。
/// 纯函数：测试钉的是拼出来的行为，`init` 只是它的一个调用方。
pub fn filter_spec(rust_log: Option<&str>) -> String {
    let base = rust_log
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "off".to_string());
    let pins = UPSTREAM_TARGETS
        .iter()
        .map(|t| format!("{t}=off"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{base},{pins}")
}

/// 装 subscriber。osctl 是 bin，`main` 里只调一次；写 stderr（stdout 留给契约行）、
/// 关 ANSI（日志的形状是文件与管道，转义码是噪音）、留 target（诊断第一件事是知道谁发的）。
///
/// 这里刻意用 lossy 的 `EnvFilter::new`，而不是 `try_new` + 自造退路：钉在末尾的三条卫生钉
/// 一定解析得过，而 ERROR 那条 default directive 只在**整条 spec 一个 directive 都没解析出来**
/// 时才装（`filter/env/builder.rs:334`），statics 非空即不装 ⇒ 手打坏 `RUST_LOG` 的结局是
/// 「坏的丢掉、钉子留着、其余一律静默」，与没 opt-in 逐字相同，不需要额外一层兜底。
/// 代价只有一条，且只在坏输入时出现：上游会对每个被丢的 directive `eprintln!("ignoring …")`
/// （`builder.rs:154`），那一行落在的正是契约 stderr——不设 `RUST_LOG` 时永远不会发生。
pub fn init() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(filter_spec(
            std::env::var("RUST_LOG").ok().as_deref(),
        )))
        .with_target(true)
        .with_ansi(false)
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::prelude::*;

    /// 把事件写进一块共享 buffer，好在测试里读回字符串——
    /// 钉**行为**而不是钉 spec 字符串：字符串写法对了但 EnvFilter 不认，这类假绿只有跑一遍才知道。
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            // 中毒锁按本仓口径还原，不让一条测试的 panic 把取证变成 panic
            self.0.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Shared {
        type Writer = Sink;
        fn make_writer(&'a self) -> Self::Writer {
            Sink(self.0.clone())
        }
    }

    fn capture(spec: &str, emit: impl Fn()) -> String {
        capture_filter(EnvFilter::new(spec), emit)
    }

    fn capture_filter(filter: EnvFilter, emit: impl Fn()) -> String {
        let shared = Shared::default();
        let registry = tracing_subscriber::registry()
            .with(filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(shared.clone())
                    .with_ansi(false)
                    .with_target(true),
            );
        tracing::subscriber::with_default(registry, emit);
        let bytes = shared.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// 自家两条 target + 上游两条 target 各发一次 debug/warn。
    fn emit_four() {
        tracing::debug!(target: "osnet::roster", "自家 debug");
        tracing::warn!(target: "osnet::roster", "自家 warn");
        tracing::debug!(target: "easytier_core::common", "上游 debug");
        tracing::warn!(target: "easytier_core::common", "上游 warn");
    }

    /// 只有 ERROR 档的一组：`EnvFilter::new` 那条 default directive 正好是 ERROR，
    /// 所以这一组才分得出「坏的丢掉、其余静默」与「坏输入换来全局 ERROR」。
    fn emit_errors() {
        tracing::error!(target: "osnet::roster", "自家 error");
        tracing::error!(target: "easytier_core::common", "上游 error");
    }

    #[test]
    fn log_filter_silent_by_default_matches_no_subscriber() {
        let out = capture(&filter_spec(None), emit_four);
        assert!(
            out.is_empty(),
            "默认必须与「osctl 没有 subscriber」时的可观察行为相同（一个字都不打），实际打了：{out}"
        );
    }

    #[test]
    fn log_filter_bad_rust_log_does_not_enable_global_error() {
        // 前提：这条输入真的解析不了——否则整组测试是在钉一件本来就成立的事。
        let bad = "osnet=nonsense";
        assert!(
            EnvFilter::try_new(filter_spec(Some(bad))).is_err(),
            "前提破了：{bad} 竟然是合法 directive，这组测试测不到非法 RUST_LOG"
        );
        // 我起初以为 `EnvFilter::new` 是 lossy 之余还会盖一条 default = ERROR
        // （`filter/env/mod.rs:350-354` 确实把 ERROR 传进 builder），量过才发现那条 default
        // 只在 `!has_dynamics && statics.is_empty()` 时才装（`filter/env/builder.rs:334`）——
        // 而末尾三条卫生钉永远解析得过，statics 因此永不为空。所以手打坏 `RUST_LOG` 的结局
        // 是「坏的丢掉、其余静默」，与没 opt-in 逐字相同，不需要自造退路。
        // 这一条钉的就是那半截耦合：卫生钉在 ⇒ 不装 ERROR default（反证见
        // `log_filter_unpinned_bad_spec_enables_global_error`）。
        let out = capture_filter(EnvFilter::new(filter_spec(Some(bad))), emit_errors);
        assert!(
            !out.contains("自家 error"),
            "非法 RUST_LOG 要退成静默（与「没 opt-in」逐字相同），不能因为一个 typo 就开全局 ERROR。实际：{out}"
        );
    }

    #[test]
    fn log_filter_bad_rust_log_keeps_the_pins() {
        // 这一条不是「实现之后才成立」的行为，而是钉住我们依赖的那半截上游语义：
        // lossy 是**逐条**丢弃的（`builder.rs:146-159`），所以拼在末尾的卫生钉不会被坏的开头连坐
        // ——带那一组标识（圈子名 / 对端 URL / 摘要）的是 easytier 那一行 **WARN**（`client.rs:37`，成因见模块文档第 2 条），
        // 而 WARN 正是裸 `warn` 与裸 `debug` 都会放行的那一档，绝不能进日志。
        let out = capture_filter(EnvFilter::new(filter_spec(Some("osnet=nonsense"))), emit_errors);
        assert!(
            !out.contains("上游 error"),
            "坏 directive 不能把卫生钉一起丢掉。实际：{out}"
        );
    }

    #[test]
    fn log_filter_opt_in_debug_shows_our_own_crates() {
        let out = capture(&filter_spec(Some("debug")), emit_four);
        assert!(
            out.contains("自家 debug"),
            "RUST_LOG=debug 应当让自家 crate 的 debug 落地——这正是补这一片的理由。实际：{out}"
        );
    }

    #[test]
    fn log_filter_opt_in_debug_still_drops_upstream() {
        let out = capture(&filter_spec(Some("debug")), emit_four);
        assert!(
            !out.contains("上游 warn") && !out.contains("上游 debug"),
            "上游那行带标识的 WARN 就在 warn 档（裸 `warn`/`debug` 都放行它），绝不能因为裸 RUST_LOG=debug 就进日志。实际：{out}"
        );
    }

    #[test]
    fn log_filter_explicit_upstream_directive_stays_pinned() {
        let out = capture(&filter_spec(Some("easytier_core=debug")), emit_four);
        assert!(
            !out.contains("上游 debug") && !out.contains("上游 warn"),
            "卫生钉排在用户那段之后，RUST_LOG 点名上游也 lift 不动。实际：{out}"
        );
    }

    #[test]
    fn log_filter_later_directive_wins_when_pinned_first() {
        // 上一条之所以成立，靠的是「后写的同 target 指令覆盖先写的」这条 EnvFilter 语义。
        // 把顺序反过来就必须放行——否则上面那条是在钉「off 永远赢」，而我们要防的是 `RUST_LOG`，
        // 真出这种差别时得先看见，不能留一条假绿。
        let out = capture("easytier_core=off,easytier_core=debug", emit_four);
        assert!(
            out.contains("上游 debug"),
            "反序应当放行（证明防住靠的是顺序）。实际：{out}"
        );
    }

    #[test]
    fn log_filter_unpinned_bad_spec_enables_global_error() {
        // 这一条钉的不是我们的实现，是卫生钉**为什么承重**：同一条坏 spec 去掉末尾三条 `=off`，
        // statics 就全空 ⇒ `builder.rs:334` 那条 default = ERROR 装上 ⇒ 自家与上游的 error 一起落地。
        // 上游被全局 ERROR 放进来时带得走的那一组（圈子名 / 对端 URL / 摘要），成因见模块文档第 2 条。
        // 所以钉既压住 opt-in 的上游，也挡住「一个 typo 换来全局 ERROR」——去掉钉这条就必须红。
        let out = capture_filter(EnvFilter::new("osnet=nonsense"), emit_errors);
        assert!(
            out.contains("自家 error") && out.contains("上游 error"),
            "无钉的坏 spec 应当退成全局 ERROR（这才是卫生钉承重的证据），实际：{out:?}"
        );
    }

    #[test]
    fn log_filter_spec_is_valid_envfilter_syntax() {
        // 拼出来的这条 spec 是 `EnvFilter::new` 的输入。它一旦有一截写坏（多一个 `=`、
        // target 名打错成一档 level 之类），lossy 会把那截丢掉并往 stderr 打一行 `ignoring …`——
        // 症状是「用户明明 RUST_LOG=debug 了却一个字没有」，而且退出码一切正常。
        // 这一条挡的就是拼接自己写坏，不挡上游。
        for rust_log in [None, Some("debug"), Some(""), Some("warn,osnet=info")] {
            let spec = filter_spec(rust_log);
            assert!(
                EnvFilter::try_new(&spec).is_ok(),
                "filter_spec({rust_log:?}) = {spec:?} 不是合法 EnvFilter 语法"
            );
        }
    }
}
