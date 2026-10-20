// easytier 钉版漂移门。
//
// 为什么这条耦合需要一门而不是一句注释：数据面的两头是**不同产物**——客户端链的是本仓
// Cargo.toml 钉的那个 tag 编出来的库，VPS 上的 hub 跑的是 `deploy_vps.sh` 按
// `EASYTIER_VERSION` 从 GitHub release 下的官方二进制。两个数漂开不会有编译错误、不会有
// 红日志，两头各自都「正常」，只在用户那边表现为入不了圈、连不上，而且现场最难归因。
// 这是本仓第二条「不改代码也能漂」的版本耦合（前一条是产品号：`crates/app/src/commands.rs:776-790`
// 钉 crate 版本与 bundle 版本同数），差别在产品号漂了界面会显示错数、当场看得见，而这条漂了
// 没有任何一侧报错。所以它由文件文本判，不由运行时判。
//
// 基准（reference）取 `crates/osnet/Cargo.toml` 的 tag：osnet 是总 spec §9 认定的
// 「上游破坏性更新单点承接」那一层，它说了算；其余五处都必须是同一个数。
//
// 判红口径与本仓其他静态门一致：**锚点找不到就判红，不当跳过**——文件改名或写法变了，
// 这条门就该立刻停止作证，而不是变成一条恒真的绿。

use std::path::{Path, PathBuf};

const UPSTREAM_CRATES: [&str; 3] = ["easytier", "easytier-core", "easytier-proto"];

fn repo_root() -> PathBuf {
    // env!("CARGO_MANIFEST_DIR") 是 crates/osnet，上一级 crates/ 再上一级是仓库根
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("定位不到仓库根")
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {rel}（{path:?}）：{e}"))
}

/// 取一份 Cargo.toml 里所有指向上游 EasyTier 仓库、且带 `tag = "vX"` 的声明。
fn manifest_tags(text: &str, file: &str) -> Vec<String> {
    let found: Vec<String> = text
        .lines()
        .filter(|l| l.contains("EasyTier/EasyTier.git"))
        .filter_map(|l| l.split("tag = \"").nth(1).and_then(|s| s.split('"').next()))
        .map(|s| s.to_string())
        .collect();
    assert!(
        !found.is_empty(),
        "{file} 里找不到任何 EasyTier git 依赖的 tag= 声明——锚点没了，这条门已经判不了东西"
    );
    found
}

/// 同一份文件里的 tag 必须彼此相同（osnet 那两条不能一条 2.7 一条 2.8）。
fn one_tag(text: &str, file: &str) -> String {
    let tags = manifest_tags(text, file);
    let first = tags[0].clone();
    for t in &tags {
        assert_eq!(
            t, &first,
            "{file} 里两条 EasyTier 依赖钉了不同的 tag：{t} vs {first}"
        );
    }
    first
}

fn field(block: &str, key: &str) -> Option<String> {
    let pat = format!("{key} = \"");
    block.lines().find_map(|l| {
        let l = l.trim_start();
        l.starts_with(&pat)
            .then(|| l[pat.len()..].trim_end_matches('"').to_string())
    })
}

/// 取 Cargo.lock 里上游三个 crate 的 `source` 中的 tag 与 rev。
/// 缺任何一个都判红：lock 是本仓的源文件（见根 Cargo.toml 的说明），它漂了就是构建产物漂了。
fn lock_sources(text: &str, file: &str) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for block in text.split("[[package]]") {
        let Some(name) = field(block, "name") else {
            continue;
        };
        if !UPSTREAM_CRATES.contains(&name.as_str()) {
            continue;
        }
        let source = field(block, "source").unwrap_or_else(|| {
            panic!("{file} 里 {name} 没有 source 字段——它不该是指向上游的 git 依赖吗")
        });
        let after_tag = source.split("?tag=").nth(1).unwrap_or_else(|| {
            panic!("{file} 里 {name} 的 source 不带 ?tag=（漂成了分支或 rev 钉法）：{source}")
        });
        let (tag, rev) = after_tag
            .split_once('#')
            .unwrap_or_else(|| panic!("{file} 里 {name} 的 source 不带 #rev：{source}"));
        out.push((name, tag.to_string(), rev.to_string()));
    }
    for want in UPSTREAM_CRATES {
        assert!(
            out.iter().any(|(n, _, _)| n == want),
            "{file} 里找不到 {want} 这一条——锚点没了，这条门已经判不了东西"
        );
    }
    out
}

/// lock 的读数收敛成「一个 tag + 一个 rev」；三条各自漂开就是真漂开。
fn one_lock_source(text: &str, file: &str) -> (String, String) {
    let rows = lock_sources(text, file);
    let tag = rows[0].1.clone();
    let rev = rows[0].2.clone();
    for (name, t, r) in &rows {
        assert_eq!(
            t, &tag,
            "{file} 里 {name} 的 tag 与同 lock 的其它上游条目不一致：{t} vs {tag}"
        );
        assert_eq!(
            r, &rev,
            "{file} 里 {name} 的 rev 与同 lock 的其它上游条目不一致：{r} vs {rev}"
        );
    }
    (tag, rev)
}

fn deploy_pin(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("EASYTIER_VERSION="))
        .expect("deploy_vps.sh 里找不到 EASYTIER_VERSION——锚点没了，这条门已经判不了东西");
    line.split('"')
        .nth(1)
        .unwrap_or_else(|| panic!("deploy_vps.sh 的 EASYTIER_VERSION 不是双引号字符串：{line}"))
        .to_string()
}

fn reference_tag() -> String {
    one_tag(&read("crates/osnet/Cargo.toml"), "crates/osnet/Cargo.toml")
}

#[test]
fn reference_is_a_tag_shape_and_unique_within_osnet_manifest() {
    let tag = reference_tag();
    assert!(
        tag.starts_with('v') && tag[1..].chars().next().is_some_and(|c| c.is_ascii_digit()),
        "osnet 的 EasyTier tag 不是 vX.Y.Z 形态：{tag}"
    );
}

#[test]
fn both_locks_follow_the_reference_tag_and_share_one_rev() {
    let tag = reference_tag();
    // 根 lock 是入 git 的源文件（见根 Cargo.toml 的说明），它必须在场且自洽。
    let (root_tag, root_rev) = one_lock_source(&read("Cargo.lock"), "Cargo.lock");
    assert_eq!(
        root_tag, tag,
        "Cargo.lock 钉的 tag 与 osnet manifest 不一致"
    );
    assert_sha1("Cargo.lock", &root_rev);

    // probe/Cargo.lock 由 probe/.gitignore 排除在版本控制外：本机没有它只说明
    // probe 还没在这台机上构建过（cargo 会在第一次构建时生成），那不是漂移，判红就是假红。
    // 但**它一旦存在就必须与根 lock 链同一个 rev**——tag 是可移动的，上游 force-move
    // 过 v2.7.0 的话，两份 lock 会报同一个 tag、链不同一份代码，而 M0 探针量的
    // 正是 probe 那一份。这一格只有在两台机器都构建过时才作证， routine 里由脚本兜。
    let probe_lock = repo_root().join("probe/Cargo.lock");
    if probe_lock.exists() {
        let (p_tag, p_rev) = one_lock_source(&read("probe/Cargo.lock"), "probe/Cargo.lock");
        assert_eq!(
            p_tag, tag,
            "probe/Cargo.lock 钉的 tag 与 osnet manifest 不一致"
        );
        assert_eq!(
            p_rev, root_rev,
            "根 workspace 与 probe 链的不是同一个上游 rev——M0 数据面探针量的不是交付里那份代码"
        );
    }
}

fn assert_sha1(file: &str, rev: &str) {
    assert_eq!(rev.len(), 40, "{file} 的 rev 不像一个完整 git sha1：{rev}");
    assert!(
        rev.chars().all(|c| c.is_ascii_hexdigit()),
        "{file} 的 rev 不是十六进制：{rev}"
    );
}

#[test]
fn probe_manifest_pins_the_same_tag() {
    let tag = reference_tag();
    let probe_tag = one_tag(&read("probe/Cargo.toml"), "probe/Cargo.toml");
    assert_eq!(
        probe_tag, tag,
        "probe 钉的 EasyTier tag 与 osnet 不一致：{probe_tag} vs {tag}（M0 探针量的是另一份数据面）"
    );
}

#[test]
fn deploy_script_installs_the_hub_at_the_pinned_tag() {
    let tag = reference_tag();
    // deploy_vps.sh 用的是不带 v 的号（GitHub release 文件名与 `--version` 输出都是这个形态）
    let want = tag.trim_start_matches('v').to_string();
    let got = deploy_pin(&read("scripts/m1/deploy_vps.sh"));
    assert_eq!(
        got, want,
        "VPS 上跑的 hub 是 {got}，客户端链的却是 {want}——数据面两头不同版本，漂了就在这里"
    );
}

#[test]
fn osnet_module_doc_names_the_pinned_tag() {
    let tag = reference_tag();
    let first = read("crates/osnet/src/lib.rs")
        .lines()
        .next()
        .expect("crates/osnet/src/lib.rs 是空文件？")
        .to_string();
    assert!(
        first.starts_with("//!"),
        "crates/osnet/src/lib.rs 第一行不再是模块文档，这条门的锚点变了：{first}"
    );
    assert!(
        first.contains(&tag),
        "模块文档说的是「{first}」，钉的却是 {tag}——注释在替门说谎"
    );
}

#[test]
#[should_panic(expected = "锚点没了")]
fn manifest_without_anchor_fails_red_instead_of_passing_empty() {
    // 反「恒真的绿」：没有锚点的文本必须 panic，不能返回空集合被读成「一致」。
    manifest_tags("[dependencies]\nfoo = \"1\"", "假的/Cargo.toml");
}

#[test]
#[should_panic(expected = "锚点没了")]
fn empty_lock_fails_red_instead_of_passing_absence() {
    lock_sources("", "假的.lock");
}
