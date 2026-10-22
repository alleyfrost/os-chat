// osctl 日志文档的漂移门——与 `crates/app/tests/log_filter_hygiene.rs` 同一族（M4i 台账 §33 查出 app 侧那处，
// §35 查出本文件这一处，两句是同一枚假话：把上游 `NetworkIdentity` 那一行说成「漏明文 secret」）。
//
// 在钉住的上游 checkout（`~/projects/github/EasyTier`，本地 `db289e8`）上复量过的事实：
// * 打身份的那行是 **WARN**：`easytier-core/src/peers/foreign_network/client.rs:37` 一次 Debug-print 两枚结构体
//   （`peer_conn = ?get_conn_info()` 与 `network = ?get_network_identity()`）；
// * `PeerConn::get_network_identity()`（`peers/conn/peer_conn.rs:1410-1421`）把 `network_secret` **写死成 `None`**
//   ⇒ 这一行拿不到明文；带得走的是圈子名、隧道三枚 URL 与 `network_secret_digest` 那一格（真值）；
// * 所以下面第 2 条卫生口径**照旧成立**（osctl 的 stderr 天然进文件、进归档，那一组标识一个字都不该进去），
//   失实的只是它的**理由**。拦与不拦由门判，理由由注释说——理由错了就得改，哪怕修法一行没动。
//
// 判红口径与本仓其他静态门一致：**锚点找不到就判红，不当跳过**。
// 门放在独立的测试文件里，正因为它要断言「某些字面串不得出现」——写在被打扫的那个文件里，
// 门就会在自己的 assert 文本上永远判红（同族自指坑的第一次实撞记在台账 §14 的「扫描面只取 `crates/*/src`」那段）。

use std::path::Path;

fn logging_src() -> String {
    // `crates/osctl`（tests 的上一级就是 crate 根），与 `crates/app/tests/notify_backend.rs` 同源写法。
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/logging.rs");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {}：{e}", path.display()))
}

/// 取文件开头连续的那一段 `//!` 模块文档（第一条非 `//!` 行即停）。
fn module_doc(src: &str) -> String {
    let mut block: Vec<&str> = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//!") {
            block.push(trimmed);
        } else if trimmed.is_empty() {
            continue;
        } else {
            break;
        }
    }
    assert!(
        !block.is_empty(),
        "锚点没了：`crates/osctl/src/logging.rs` 开头已经没有 `//!` 模块文档"
    );
    block.join("\n")
}

#[test]
fn doc_does_not_call_the_upstream_identity_line_plaintext() {
    let doc = module_doc(&logging_src());
    for old in [
        "就是圈子里那份 secret 的明文",
        "明文 circle secret",
        "别让明文 secret 落在用户机器上",
    ] {
        assert!(
            !logging_src().contains(old),
            "本文件里还留着 {old:?}——它断言上游那行打的是明文凭据，而 `get_network_identity()` \
             把 `network_secret` 写死成 `None`（`peer_conn.rs:1410-1421`）。拦它靠的是圈子名 / 对端 URL / \
             真摘要那一组标识，成因见 `crates/osnet/tests/archive_hygiene.rs` 与 M4i 台账 §33.1、§35。\
             实际模块文档：\n{doc}"
        );
    }
}

#[test]
fn doc_names_the_real_line_and_its_level() {
    let doc = module_doc(&logging_src());
    for anchor in ["foreign_network", "WARN", "None"] {
        assert!(
            doc.contains(anchor),
            "模块文档必须点名真正打身份的那行（`foreign_network/client.rs`）、它的级别（WARN，正是裸 `warn` \
             放行它的那一档）与掩码那一格（`network_secret` = `None`）——少了任一枚，下次复量又没有锚点。\
             实际模块文档：\n{doc}"
        );
    }
}
