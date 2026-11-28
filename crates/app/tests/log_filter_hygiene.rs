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
// §35 的裁决：app 侧**也不加**——`DEV_DEFAULT_FILTER` 只在 `debug_assertions` 那半截生效（[lib.rs:44-47](../src/lib.rs)），
// 改它治不到产出那两份泄漏抓取文件的 release 载体，也治不到显式 `RUST_LOG` 那一发；要拦就在（e）那一发的串里拼
// （单源 = 本文件 `capture_spec()`）。
//
// 所以这里五测试各钉一件事：注释文本、裸常量的真实行为、「有钉 vs 没钉」的对照、
// fixture 的档位与**真实发射行**一致、以及 `capture_spec()` 那一发确实读得到三条具名字符串。
// 一处**已知不等价**（不影响结论，但别把本文件当载体的复刻）：抓取层的 target 面——
// 这里的 fmt 层 `with_target(true)`，桌面载体是 `with_target(false)`（[lib.rs:72](../src/lib.rs)）。
// 判据一律认**消息文本**，两侧都能落，所以结论照原样成立；真正靠 target 区分的是本文件内部的选路，
// 而载体侧靠消息文本区分就够（§32.4 那三条具名字符串本来就是文本判据）。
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
/// 自家两条，用作对照：它们落地才证明没落地的那两行是被定点压掉的，不是整体静默。
/// 这两枚 target 就是 M4i 台账 §32.4 那三条**具名字符串**的发源地
/// （`osshare::server` = `server.rs` 的 `share inbox commit …`，`app::supervisor` = `supervisor.rs` 的
/// `收件事件找不到行 id=`，`app::platform` = `platform.rs` 的 `桌面通知未起来：`），
/// 所以按（e）那一发的读取面拼，不按泛泛的「自家日志」拼。
const OWN_SHARE: &str = "osshare::server";
const OWN: &str = "app::supervisor";
const OWN_NOTIFY: &str = "app::platform";

/// （e）那一发抓取用的 filter 串——**单源在这里**，台账只引它（§33.4 的裁决：`DEV_DEFAULT_FILTER` 本身不动，
/// 只在显式 `RUST_LOG` 里追加那三条上游 `off` 钉；理由与代价见 §35）。
/// 这一枚串必须经 `RUST_LOG` 交给载体，不能被 `DEV_DEFAULT_FILTER` 顶替：[lib.rs:44-47](../src/lib.rs)
/// 那两处分支里，显式 env 先赢、否则只在 `debug_assertions` 下用常量 ⇒ 常量既碰不到 release 载体，也碰不到这一发。
fn capture_spec() -> String {
    format!(
        "{},easytier=off,easytier_core=off,easytier_proto=off",
        app::DEV_DEFAULT_FILTER
    )
}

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
        tracing::debug!(target: OWN_SHARE, "own share debug");
        tracing::warn!(target: OWN, "own warn");
        tracing::warn!(target: OWN_NOTIFY, "own notify warn");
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
    // 拼法单源在 `capture_spec()`——本文件与台账 §35 引的都是同一枚串，不在这里重拼一份。
    let out = capture(&capture_spec());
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

/// 在真实源码里找那一行发射，返回它用的 `tracing::` 宏名。
/// 判红口径与本文件其余门一致：**锚点找不到就判红**，读不到文件、一行不匹配都算红。
///
/// 命中**多行**时不再直接红，改为判「这些行是不是同一档」——因为一条 marker 可以合法地长在
/// 几枚 cfg 双胞胎里（`platform.rs` 的桌面通知从 M4i §37.9(b) 起有 macOS 与其余桌面两条腿，
/// 各自一发，编译期只有一具在场）。本门要的是**档位**这一枚读数，不是发射点唯一性：
/// 两条腿漂到不同档、或一起漂离 fixture 那一档，这条照样红。
fn emit_level(rel: &str, marker: &str) -> &'static str {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    let src = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("锚点没了：读不到 {}（{e}）", path.display()));
    let hits: Vec<&'static str> = src
        .lines()
        .filter(|line| line.contains(marker))
        .filter_map(|line| {
            ["debug", "info", "warn", "error"]
                .into_iter()
                .find(|level| line.contains(&format!("tracing::{level}!")))
        })
        .collect();
    assert!(
        !hits.is_empty(),
        "`{marker}` 在 {} 里没有一行带 `tracing::` 宏的发射——锚点没了，本门失去判据对象",
        path.display(),
    );
    let uniq: Vec<&'static str> = {
        let mut v = hits.clone();
        v.sort_unstable();
        v.dedup();
        v
    };
    assert!(
        uniq.len() == 1,
        "`{marker}` 在 {} 里匹配到 {hits:?} 共 {} 行发射、档位不唯一——cfg 双胞胎各写一档的话，\
         本门那句「档位」就没有答案了",
        path.display(),
        hits.len(),
    );
    uniq[0]
}

#[test]
fn fixture_levels_are_the_levels_the_real_lines_emit() {
    // 上面两条行为门读的是**档位**：`share inbox commit` 那一行取不取得到，取决于它是 debug 还是 warn，
    // 而这正是 §8.0 那一格踩过的坑（release 默认 filter 是 `warn`，一行 `info!` 结构性取不到）。
    // fixture 里的档位是手写的，所以必须对着真实发射手校验——**源码里的档位漂了这条就红**，
    // 不能靠台账里那句「是 `tracing::debug!`」自证。
    assert_eq!(
        emit_level("../osshare/src/server.rs", "share inbox commit"),
        "debug",
        "（e）要多读的那行档位变了 ⇒ §33.3 的 filter 值要重拼、本文件的对照面要重读"
    );
    assert_eq!(
        emit_level("src/supervisor.rs", "收件事件找不到行 id="),
        "warn",
        "④′ 判据那一行的档位变了 ⇒ §32.4 的分档表要重读"
    );
    assert_eq!(
        emit_level("src/platform.rs", "桌面通知未起来"),
        "warn",
        "③ 判据那一行的档位变了 ⇒ §32.4 的分档表要重读"
    );
}

#[test]
fn capture_spec_reaches_every_named_string_and_still_drops_upstream() {
    // 这条钉的是（e）那一发的**读取面**：三条具名字符串各来自一枚 target、各自一档，
    // 追加那三条 `off` 之后必须**一枚都不丢**——否则「抓取文件里没有 `share inbox commit`」
    // 就分不清是「生产者没 publish」还是「被我们自己的钉压掉了」（§32.4 的判据依赖这一格）。
    let spec = capture_spec();
    let out = capture(&spec);
    for marker in ["own share debug", "own warn", "own notify warn"] {
        assert!(
            out.contains(marker),
            "`{spec}` 把（e）要读的 `{marker}` 一起压掉了——这一发抓取文件就没法按 §32.4 分档。\
             实际捕获：\n{out}"
        );
    }
    assert!(
        !out.contains("upstream identity debug") && !out.contains("upstream identity warn"),
        "同一个串里上游两档都该被 `off` 压住——圈子名/对端 URL/摘要那一组不能进 /tmp 抓取文件。\
         实际捕获：\n{out}"
    );
}
