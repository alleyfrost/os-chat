// `DEV_DEFAULT_FILTER` 那条注释的成因面——§33 的漂移门。
//
// 注释原先把上游泄漏指到「easytier 2.7 的 `sync_route_info` DEBUG 行 Debug-print 整个
// `NetworkIdentity`，里面 `network_secret: Some("…")` 就是 circle secret 的明文」。在钉住的那份
// 上游 checkout（`~/projects/github/EasyTier`，v2.7.0 那发）上逐条复量，两句都不成立：
// * `sync_route_info` 全仓 31 处命中，落在 tracing 宏里的只有一处，且是 **ERROR**、不带身份
//   （`peer_ospf_route.rs:3598` 打的是 `?ret` / `?my_peer_id` / `?dst_peer_id`）；
// * 真把整枚 `NetworkIdentity` Debug-print 出去的那行是 **WARN**
//   （`peers/foreign_network/client.rs:37`「add new peer conn in foreign network client」），
//   而 `PeerConn::get_network_identity()`（`peers/conn/peer_conn.rs:1410-1421`）把
//   `network_secret` 写死成 `None` ⇒ 这一行拿不到明文；它带得走的是圈子名和摘要那一格（真值）。
//
// ⇒ 「把 easytier 压到 warn」这个 remedy 压不住漏出去的那一行：**warn 正是它的级别**，
//   裸 `warn` 默认放行。真正拦得住的写法是 osctl 那三条 `easytier*=off` 钉
//   （`crates/osctl/src/logging.rs` 的 `filter_spec`），app 侧没有。
// 所以这里三条各钉一件事：注释文本、filter 的真实行为、以及「有钉 vs 没钉」的对照。
//
// 判红口径与本仓其他静态门一致（同源写法见 `crates/osnet/tests/dep_pin.rs`）：
// **锚点找不到就判红，不当跳过**。

use std::io::Write;
use std::sync::{Arc, Mutex};

use tracing_subscriber::prelude::*;

/// 把事件写进一块共享 buffer，好在测试里读回字符串——钉**行为**而不是钉 spec 字符串。
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // 中毒锁按本仓口径还原，不让一条测试的 panic 把取证变成 panic
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend_from_slice(buf);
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

/// 上游那行 identity 日志的 target（`peers/foreign_network/client.rs`）。
const UPSTREAM: &str = "easytier_core::peers::foreign_network::client";
/// 自家一行，用作对照：它落地才证明没落地的那行是被定点压掉的，不是整体静默。
const OWN: &str = "app::supervisor";

fn capture(spec: &str) -> String {
    let shared = Shared::default();
    let registry = tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(spec))
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(shared.clone())
                .with_ansi(false)
                .with_target(true),
        );
    tracing::subscriber::with_default(registry, || {
        tracing::debug!(target: UPSTREAM, "upstream identity debug");
        tracing::warn!(target: UPSTREAM, "upstream identity warn");
        tracing::warn!(target: OWN, "own warn");
    });
    let bytes = shared.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// 取 `pub const DEV_DEFAULT_FILTER` 上方连续的那一段 `///` 注释。
fn dev_filter_doc_block() -> String {
    let src = include_str!("../src/lib.rs");
    let const_line = src
        .find("pub const DEV_DEFAULT_FILTER")
        .expect("锚点没了：lib.rs 里找不到 `pub const DEV_DEFAULT_FILTER`");
    let mut block: Vec<&str> = Vec::new();
    for line in src[..const_line].lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if !trimmed.starts_with("///") {
            panic!("注释块被切断：`DEV_DEFAULT_FILTER` 上方出现了非 `///` 行 {trimmed:?}");
        }
        block.push(trimmed);
    }
    assert!(
        !block.is_empty(),
        "锚点没了：`DEV_DEFAULT_FILTER` 上方没有 `///` 注释"
    );
    block.reverse();
    block.join("\n")
}

#[test]
fn dev_filter_comment_does_not_blame_a_line_that_prints_no_identity() {
    let block = dev_filter_doc_block();
    assert!(
        !block.contains("sync_route_info"),
        "注释还在怪 `sync_route_info`：钉住的上游版本里那行是 ERROR，且一个身份字段都不打\
         （`peer_ospf_route.rs:3598`）。没有根据的因果不留在注释里。实际注释：\n{block}"
    );
    assert!(
        !block.contains("network_secret: Some("),
        "注释还在断言上游打的是明文凭据：`get_network_identity()` 把 `network_secret` 写死成 \
         `None`（`peer_conn.rs:1410-1421`）。实际注释：\n{block}"
    );
    assert!(
        block.contains("foreign_network"),
        "注释必须点名真正打印整枚 `NetworkIdentity` 的那行（`peers/foreign_network/client.rs`），\
         否则下次复量又没有锚点。实际注释：\n{block}"
    );
    assert!(
        block.contains("WARN"),
        "注释必须写明那一行是 WARN——级别就是这条门的全部原因：裸 `warn` 放行它。\
         实际注释：\n{block}"
    );
}

#[test]
fn dev_default_filter_passes_the_upstream_identity_warn() {
    let out = capture(app::DEV_DEFAULT_FILTER);
    assert!(
        out.contains("upstream identity warn"),
        "`DEV_DEFAULT_FILTER` 裸默认是 warn，应当放行上游那行 WARN（这正是圈子名与摘要能进 \
         `--stderr` 抓取文件的原因）。实际捕获：\n{out}"
    );
    assert!(
        !out.contains("upstream identity debug"),
        "这条字符串的全部作用应当是压住上游 DEBUG；放行它说明 filter 写法漂了。实际捕获：\n{out}"
    );
    assert!(
        out.contains("own warn"),
        "对照破了：自家 warn 都没落地，那「上游 debug 没落地」就不是 filter 判的。实际捕获：\n{out}"
    );
}

#[test]
fn only_the_upstream_off_pins_block_that_warn() {
    let pinned = format!(
        "{},easytier=off,easytier_core=off,easytier_proto=off",
        app::DEV_DEFAULT_FILTER
    );
    let out = capture(&pinned);
    assert!(
        !out.contains("upstream identity warn"),
        "对照不成立：`easytier*=off` 三条钉应当压住上游那行 WARN——osctl 用的就是这个写法。\
         压不住说明 EnvFilter 语义变了，本文件的结论要重读。实际捕获：\n{out}"
    );
    assert!(
        out.contains("own warn"),
        "钉只该压上游：自家 warn 一起被压住的话，这条对照什么也没证明。实际捕获：\n{out}"
    );
}
