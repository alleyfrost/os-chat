// 归档凭证卫生门。
//
// 规则本身写在 `docs/superpowers/m4-desktop-acceptance.md` §3：读数进档、日志原文不进档，
// 匹配码（活的凭证）不落档。这条门把那句口径变成可跑的判据——因为**违反它的成本是不对称的**：
// 一份 hub 日志抄进仓，里面就永久躺着圈子凭证的派生值，而抄的那一刻没有任何东西会报错。
//
// 为什么住在 osnet：这条门读的是**上游 easytier 的 Debug 打印形态**（`NetworkIdentity` 那一族字段），
// 上游怎么打、打哪几个字段，归 osnet 这面承接上游变化的墙说了算；同类的仓内文本门 `dep_pin.rs` 也在这里。
// 门随 `cargo test --workspace` 跑（= `scripts/m5/lan_e2e.sh` 第①步），不需要人记得跑。
//
// 两个扫描面，因为两种值的风险不同：
// - 摘要那一族（`network_secret_digest`）判 **`docs/` 全量**（含 `docs/superpowers/capture/`）——
//   文档抄读数时也常把方括号里的数字一起抄进来。
// - 活凭证三形（circle secret / device_token / 匹配码）只判 **`capture/`**：那里贴的是真机与 VPS 的
//   原始输出。`docs/superpowers/plans/` 里合法地躺着大量**编造的**示例码与示例 token（计划文档的
//   fixture），把它们一起判会淹死在假红里，反而让人关掉这条门。
//
// 判红口径与 `dep_pin.rs` 一致：**锚点找不到就判红，不当跳过**。docs 里一处 digest 书写点都没有、
// 或 capture 归档一个文件都没有，说明被扫的面变了，这条门就该停止作证。
//
// 为什么判「方括号里有数字」而不是「有没有 32 个数字」：脱敏写法是 `Some([摘要已脱敏])` 这种**不含数字**
// 的占位串，而完整摘要、以及「只留首字节」那种半截抄法（`Some([44, …])`）都会留下数字。
// 一条判据同时挡住全量与残片，且脱敏串本身不会被误判。

use std::fs;
use std::path::{Path, PathBuf};

const TEXT_EXTS: [&str; 3] = ["md", "log", "txt"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("定位不到仓库根")
}

/// 收集 `docs/` 下所有文本档（扩展名白名单），按路径排序保证读数可复现。
fn docs_text_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| TEXT_EXTS.contains(&e))
            {
                out.push(path);
            }
        }
    }
    let docs = repo_root().join("docs");
    assert!(
        docs.is_dir(),
        "锚点没了：docs/ 不在位，这条门已经判不了东西"
    );
    walk(&docs, &mut out);
    out.sort();
    out
}

/// 该行里每一处 `digest` 之后**第一个**方括号内的连续数字段数之和。0 = 这一行干净。
/// 行锚点用 `secret_digest`（凭证字段名的一部分），扫描单元用 `digest`——因为同一族值在本仓里有三种写法，
/// 实测都出现过：`network_secret_digest: [27, …]`（vps-hub.log L20 那种**裸方括号**）、
/// `network_secret_digest: Some([…])`（带 Option）、以及文档里的缩写 `…digest [44, …错误摘要…]`。
/// 只认 `Some([` 会放过前两种；干脆不认行锚点、逢 `digest` 就吃方括号，则会咬到
/// `fn hex(digest: &[u8])` 这种无关代码（`u8` 里那个 8 就是数字段）。
/// 方括号与 `digest` 之间最多隔 16 个字符、且中途先遇到 `]` 就放弃——
/// 这样同一行的 syslog 前缀 `easytier-core[1800667]` 不会被当成摘要数组。
fn digest_digit_runs(line: &str) -> usize {
    if !line.contains("secret_digest") {
        return 0;
    }
    let mut total = 0;
    let mut from = 0;
    while let Some(rel) = line[from..].find("digest") {
        let start = from + rel + "digest".len();
        from = start;
        let rest = &line[start..];
        let Some(open) = rest
            .char_indices()
            .take(16)
            .find(|(_, c)| *c == '[' || *c == ']')
            .filter(|(_, c)| *c == '[')
            .map(|(k, _)| k)
        else {
            continue;
        };
        let after_open = &rest[open + 1..];
        let close = after_open.find(']').unwrap_or(after_open.len());
        total += after_open[..close]
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .count();
    }
    total
}

/// 恰为 32 位的十六进制段——`gen_token` 的 device_token 形态（`crates/intro-svc/src/codes.rs:17`）。
/// 段的边界是「非十六进制字符」，这样归档里**实际存在的**两块更长的十六进制不会误判：
/// 44 位的分享块摘要、以及带连字符的 uuid（段长 8/4/4/4/12）；40 位 git rev 同理。
/// 反过来，被非十六进制字母贴着的 32 位（`devicet<32hex>`）仍然读得出来——
/// 宁可多报（有人多看一行），不可漏报（一把假绿）。
fn hex32_runs(text: &str) -> usize {
    let b = text.as_bytes();
    let mut hits = 0;
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_hexdigit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_hexdigit() {
            i += 1;
        }
        if i - start == 32 {
            hits += 1;
        }
    }
    hits
}

/// 恰为 20 位、**同时含字母与数字**的字母数字段——`gen_secret` 的 circle secret 形态
/// （`crates/osshare/src/onboard.rs:168`，`Alphanumeric` take(20)）。
/// 为什么要「同时含字母与数字」这一条：上游日志里确实躺着纯字母的 20 字符结构体名
/// （`PeerInfoForGlobalMap`，本档实测在 `capture/m2-2026-10-11/vps-hub.log`），不加这一条就误判；
/// 而真随机 20 位落进「纯字母」那一档的概率是 (52/62)^20 ≈ 2%，用它换掉那批假红是划算的。
/// 这一条今天判的是**零**（vps-hub.log 里那 42 个 20 字符全是 hostname 与结构体名的切段），
/// 留着是因为今天上游打的是 `network_secret: None`（掩码），哪天它改回打原值，这条门先响。
fn secret20_runs(text: &str) -> usize {
    let b = text.as_bytes();
    let mut hits = 0;
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_alphanumeric() {
            i += 1;
        }
        if i - start != 20 {
            continue;
        }
        let win = &b[start..i];
        if win.iter().any(u8::is_ascii_digit) && win.iter().any(u8::is_ascii_alphabetic) {
            hits += 1;
        }
    }
    hits
}

/// 匹配码形态：**逐行**判——行内有 `code`（不分大小写）或 `码` 这个 marker，就数该行所有独立的 6 位数字段。
/// 为什么不由「marker 之后隔几个字符」判：同一个码在归档里有两种写法，`code: 402815` 与
/// `CODE_PARSED=402815`，后者 marker 与数字之间隔着 `_PARSED=`；按行判一次覆盖两种，
/// 上游改分隔符也不会漏。`码` 这个 marker 今天一个都没命中（capture 里全是英文键名），
/// 留它是为了将来有人用中文写归档读数。多报的代价是有人多看一行，漏报的代价是一把假绿。
fn code6_hits(text: &str) -> usize {
    text.lines()
        .filter(|line| line.to_ascii_lowercase().contains("code") || line.contains('码'))
        .map(|line| {
            let b = line.as_bytes();
            let mut runs = 0;
            let mut i = 0;
            while i < b.len() {
                if !b[i].is_ascii_digit() {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                let left_ok = start == 0 || !b[start - 1].is_ascii_alphanumeric();
                let right_ok = i == b.len() || !b[i].is_ascii_alphanumeric();
                if i - start == 6 && left_ok && right_ok {
                    runs += 1;
                }
            }
            runs
        })
        .sum()
}

#[test]
fn no_archive_carries_a_number_in_the_secret_digest_brackets() {
    let files = docs_text_files();
    assert!(!files.is_empty(), "锚点没了：docs/ 下一个文本档都没扫到");
    let mut offenders: Vec<(String, usize)> = Vec::new();
    for path in &files {
        let text = fs::read_to_string(path).unwrap_or_else(|e| {
            panic!("读不到 {:?}：{e}——门不能因为读不动就当作干净", path);
        });
        for (n, line) in text.lines().enumerate() {
            let runs = digest_digit_runs(line);
            if runs > 0 {
                offenders.push((
                    path.strip_prefix(repo_root())
                        .unwrap_or(path.as_path())
                        .display()
                        .to_string(),
                    n + 1,
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "归档/文档里 `network_secret_digest` 的方括号还带数字（{} 处）——那是圈子凭证的派生值，\
         按 m4-desktop-acceptance.md §3 的口径必须换成不含数字的占位串：{:?}",
        offenders.len(),
        offenders
    );
}

#[test]
fn the_digest_anchor_still_exists_so_this_gate_is_not_vacuous() {
    // 上一条判据是「数字必须为 0」；这一条保证「字段本身还在」。两者合起来才不恒真：
    // 若哪天文档整体重写、这一族字段不再出现在任何档里，这条判据就该停止作证。
    let files = docs_text_files();
    let mut anchor_lines = 0;
    for path in &files {
        let text = fs::read_to_string(path).unwrap_or_default();
        anchor_lines += text
            .lines()
            .filter(|l| l.contains("network_secret_digest"))
            .count();
    }
    assert!(
        anchor_lines >= 1,
        "锚点没了：docs/ 里一处 `network_secret_digest` 都不提了，这条门已经判不了东西"
    );
}

#[test]
fn capture_archives_hold_no_live_credential_values() {
    let capture = repo_root().join("docs/superpowers/capture");
    assert!(
        capture.is_dir(),
        "锚点没了：docs/superpowers/capture/ 不在位，这条门已经判不了东西"
    );
    let files = docs_text_files();
    let archives: Vec<&PathBuf> = files.iter().filter(|p| p.starts_with(&capture)).collect();
    assert!(
        !archives.is_empty(),
        "锚点没了：capture/ 下一个文本归档都没有，这条门已经判不了东西"
    );
    let mut offenders: Vec<(String, &'static str, usize)> = Vec::new();
    for path in &archives {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("读不到 {:?}：{e}——门不能因为读不动就当作干净", path));
        let rel = path
            .strip_prefix(repo_root())
            .unwrap_or(path.as_path())
            .display()
            .to_string();
        let n = secret20_runs(&text);
        if n > 0 {
            offenders.push((rel.clone(), "20 位字母数字混合（circle secret 形态）", n));
        }
        let t = hex32_runs(&text);
        if t > 0 {
            offenders.push((rel.clone(), "32 位十六进制（device_token 形态）", t));
        }
        let m = code6_hits(&text);
        if m > 0 {
            offenders.push((rel, "code/码 同行 6 位数字（匹配码形态）", m));
        }
    }
    assert!(
        offenders.is_empty(),
        "capture 归档里出现了活凭证形态的值：{:?}——匹配码与 circle secret 是凭证，按 §3 口径不落档",
        offenders
    );
}

#[test]
fn digest_detector_counts_only_the_numbers_inside_the_brackets() {
    let full = "WARN foreign_network: exp: NetworkIdentity { network_name: \"x\", network_secret: None, network_secret_digest: Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32]) }";
    assert_eq!(digest_digit_runs(full), 32, "完整摘要必须被数出来");

    let half = "exp: network_secret_digest: Some([44, …正确摘要…])";
    assert_eq!(digest_digit_runs(half), 1, "只留首字节的半截抄法也要判红");

    let clean = "exp: network_secret_digest: Some([摘要已脱敏])";
    assert_eq!(digest_digit_runs(clean), 0, "不含数字的占位串不得误判");

    // 文档里还有一种**缩写**写法：`real: NetworkIdentity { …digest [44, …错误摘要…] }`，
    // 没有 `Some(`、方括号直接跟在 `digest` 后面，里头仍是首字节真值。
    let short = "real: NetworkIdentity { …digest [44, …错误摘要…] }, credential_trusted: false";
    assert_eq!(
        digest_digit_runs(&format!(
            "exp: network_secret_digest: Some([摘要已脱敏]) {short}"
        )),
        1,
        "同行缩写形态的残片抄法也要判红"
    );

    // 上游另有一族行直接打裸方括号（vps-hub.log L20 实测形状）。
    let bare = "handshake request: HandshakeRequest { network_secret_digest: [27, 94, 38] }";
    assert_eq!(
        digest_digit_runs(bare),
        3,
        "裸方括号（无 Some 包装）必须被数出来"
    );

    // 同一条 hub 日志行里 syslog 前缀自带 `easytier-core[1800667]` 这种带数字的方括号；
    // 判据只吃 `digest` 之后那一个方括号，不能被它误拖。
    let pid = "Oct 10 20:32:00 host easytier-core[1800667]: exp: network_secret_digest: Some([摘要已脱敏])";
    assert_eq!(
        digest_digit_runs(pid),
        0,
        "行内其它带数字方括号不得算进摘要"
    );

    // 行锚点挡住的反例：计划文档里的 Rust 代码，`&[u8]` 里那个 8 不是摘要。
    assert_eq!(digest_digit_runs("fn hex(digest: &[u8]) -> String {"), 0);

    assert_eq!(digest_digit_runs("nothing here"), 0);
}

#[test]
fn value_detectors_ignore_the_shapes_actually_in_the_archives() {
    // 每一条非判据都取自本档在 capture/ 里实测到的形状，不是编的。
    assert_eq!(
        hex32_runs("rev=8b7f1f0196edb5b580829ed5f135050fb5853478"),
        0,
        "40 位 git rev"
    );
    assert_eq!(
        hex32_runs("1d3c 0123456789abcdef0123456789abcdef0123456789ab  /tmp/m2-1gb/1gb.bin"),
        0,
        "44 位分享块摘要（vps-g2.log:20 实测）"
    );
    assert_eq!(
        hex32_runs("blobs/01a12aa9-ca11-73f1-8811-d2129462813e/src.bin"),
        0,
        "带连字符的 uuid（vps-g2.log:21 实测）"
    );
    assert_eq!(hex32_runs("oschat-74a2aec3"), 0, "8 位圈子名后缀");

    assert_eq!(
        hex32_runs("session_id=0123456789abcdef0123456789abcdef"),
        1,
        "贴着键名的 32 位必须报"
    );
    assert_eq!(hex32_runs("oschat-0123456789abcdef0123456789abcdef"), 1);
    assert_eq!(hex32_runs("devicet0123456789abcdef0123456789abcdef"), 1);

    assert_eq!(
        secret20_runs("PeerInfoForGlobalMap { direct_peers: {} }"),
        0,
        "纯字母的 20 字符结构体名（vps-hub.log:41 实测）"
    );
    assert_eq!(secret20_runs("iZbp1hfdgpn38gziauefvjZ"), 0, "23 字符主机名");
    assert_eq!(secret20_runs("network_secret: Ab3dEf6hIjKl0mNoPqRs"), 1);

    assert_eq!(code6_hits("code: 402815 (expires 2026-10-12T11:08:10Z)"), 1);
    assert_eq!(code6_hits("CODE_PARSED=402815"), 1, "大写键名隔了 _PARSED=");
    assert_eq!(code6_hits("匹配码 402815 已兑换"), 1, "中文 marker");
    assert_eq!(code6_hits("code=404"), 0);
    assert_eq!(code6_hits("code 4028150"), 0, "7 位不是匹配码形态");
    assert_eq!(
        code6_hits("expires 2026-10-12T11:08:10Z"),
        0,
        "无 marker 的行不数"
    );
}
