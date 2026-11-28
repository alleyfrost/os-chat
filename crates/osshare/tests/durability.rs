// 落盘持久性门：每一次 tmp→rename 之前必须把源文件刷到盘上，rename 之后必须把父目录刷到盘上。
//
// 为什么这条需要一门而不是一句注释：掉电/强杀留下的坏，**当场什么都不会发生**——
// 收件顺序是 rename→入库→尽力 Ack，而 SQLite 那一步（WAL + 默认 synchronous=FULL）在 commit 时
// 自己 fsync，是持久的；被 fsync 的只有它那半边。于是崩溃后可以留下「DB 行在、blob 的数据块没了」：
// 没有 fsync 时 APFS 允许保留目录项与文件长度而不保留脏页内容，读出来是一段零或陈旧字节。
// 收件时那道全量 sha 校验救不了它——校验在 rename 之前，protect 不了之后的掉电。
// 更糟的是重发也救不了：`already_had` 只按 DB 行判，同一 id 再发一次会被认成「已有」而不再写盘。
// （这句只对覆盖层臂成立——局域网臂没有那道前置短路，两臂的失败处理差别见 durability.rs 头部。）
//
// 代价先量过再做（2026-10-21，本机 APFS，读数进台账 §14）：
//   256MiB 一腿 sync_all 87–101ms（公网那腿 753s 的 0.013%）；
//   2KB / 64KB / 1MB 三档 sync_all 都是 2.6–4.7ms——**代价不随本文件大小走**（刷的是整卷脏缓存），
//   所以配置腿不会被这条门拖成可感知的慢。
//   `std::fs::File::sync_all()` 在 macOS 就是 fcntl(F_FULLFSYNC)（两臂同量级、实测同数），
//   对目录 fd 调 sync_all 成立——durable rename 靠的正是这一条，所以本文件把它钉成行为判据，
//   不靠文档措辞，也不靠我对 std 的记忆。
//
// 判红口径与本仓其他静态门一致：**锚点找不到就判红，不当跳过**，且**站点总数必须等于表长**——
// 多出一处没登记过的 rename，说明新增了一条不带落盘的写腿，这条门必须响。
// 扫描面只取 `crates/*/src/**`，不取 tests/：否则本文件里那些调用名会把自己判红（同族自指坑）。

use std::fs;
use std::path::{Path, PathBuf};

/// 一处 rename 的登记表。
struct Site {
    /// 相对仓库根的文件路径。
    file: &'static str,
    /// 该 rename 调用行的稳定片段（在**本文件内**必须恰好命中一次）。
    anchor: &'static str,
    /// true = 写腿（rename 的源是刚写完还没落盘的文件）⇒ 除目录刷之外，还要求 rename 之前刷源。
    /// false = 隔离腿（把一个已经在盘上的文件改名挪走）⇒ 只需要目录刷。
    write_leg: bool,
}

const SITES: [Site; 6] = [
    Site {
        file: "crates/app/src/lan/direct.rs",
        anchor: "rename(&p, &blob)",
        write_leg: true,
    },
    Site {
        file: "crates/app/src/lan/friends.rs",
        anchor: "rename(&path, &bad)",
        write_leg: false,
    },
    Site {
        file: "crates/app/src/lan/friends.rs",
        anchor: "rename(&tmp, &self.path)",
        write_leg: true,
    },
    Site {
        file: "crates/osshare/src/config.rs",
        anchor: "rename(&tmp_path, &final_path)",
        write_leg: true,
    },
    Site {
        file: "crates/osshare/src/server.rs",
        anchor: "rename(&tmp, &blob)",
        write_leg: true,
    },
    Site {
        file: "crates/osshare/src/store.rs",
        anchor: "rename(&p, &to)",
        write_leg: false,
    },
];

/// rename 之后允许隔几行找目录刷：站点里 rename 后紧跟的都是几行错误映射，12 行足够宽，
/// 又由下一条判据按「不越过下一次 rename」收口，不会串到下一格。
const DIR_WINDOW_LINES: usize = 12;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("定位不到仓库根")
}

/// 扫面：`crates/*/src/**/*.rs`，按路径排序保证读数可复现。
fn source_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    let crates = repo_root().join("crates");
    assert!(
        crates.is_dir(),
        "锚点没了：crates/ 不在位，这条门已经判不了东西"
    );
    let mut out = Vec::new();
    for crate_dir in fs::read_dir(&crates)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
    {
        let src = crate_dir.join("src");
        if src.is_dir() {
            walk(&src, &mut out);
        }
    }
    out.sort();
    assert!(
        !out.is_empty(),
        "锚点没了：crates/*/src 下一个 .rs 都没扫到"
    );
    out
}

fn lines_of(rel: &str) -> Vec<String> {
    let path = repo_root().join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("读不到 {rel}（{path:?}）：{e}——门不能因为读不动就当作干净"))
        .lines()
        .map(|l| l.to_string())
        .collect()
}

/// 一个文件里所有 `fs::rename(` 的行号（1 起，升序）。
fn rename_lines(lines: &[String]) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("fs::rename("))
        .map(|(i, _)| i + 1)
        .collect()
}

/// 锚点所在行号（1 起）；命中 0 次或多次都当场 panic 报出来——这两种都是锚点失效。
fn anchor_line(lines: &[String], anchor: &str, file: &str) -> usize {
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains(anchor))
        .map(|(i, _)| i + 1)
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "{file} 里锚点 {anchor:?} 命中 {} 次（期望恰好 1 次）——锚点没了或不唯一，这一格判不了",
        hits.len()
    );
    hits[0]
}

#[test]
fn the_rename_site_table_is_exhaustive() {
    let mut found = 0usize;
    for path in source_files() {
        let rel = path
            .strip_prefix(repo_root())
            .unwrap_or(path.as_path())
            .to_string_lossy()
            .into_owned();
        found += rename_lines(&lines_of(&rel)).len();
    }
    assert_eq!(
        found,
        SITES.len(),
        "`crates/*/src` 里 `fs::rename(` 共 {found} 处、登记表 {} 处——两者必须同数：\
         多出来的是没落盘判据的新写腿，少一行说明站点被搬走或改名了",
        SITES.len()
    );
    for site in SITES.iter() {
        anchor_line(&lines_of(site.file), site.anchor, site.file);
    }
}

#[test]
fn every_write_leg_rename_is_preceded_by_a_source_sync_in_its_own_segment() {
    let mut offenders: Vec<(&'static str, &'static str)> = Vec::new();
    for site in SITES.iter().filter(|s| s.write_leg) {
        let lines = lines_of(site.file);
        let at = anchor_line(&lines, site.anchor, site.file);
        // 「本段」= 上一次 rename 之后到本次 rename 之前。不越过上一次 rename，
        // 就不会把上一条写腿的刷盘算到这一条头上（同一文件两处 rename 是常态：friends.rs）。
        let seg_start = rename_lines(&lines)
            .iter()
            .filter(|n| **n < at)
            .max()
            .copied()
            .unwrap_or(0);
        if !lines[seg_start..at - 1]
            .iter()
            .any(|l| l.contains("sync_file("))
        {
            offenders.push((site.file, site.anchor));
        }
    }
    assert!(
        offenders.is_empty(),
        "这些 rename 之前没有 `sync_file(`（源文件落盘）：{:?}——\
         掉电可以留下「DB 行在、blob 数据块没了」，见本文件头部",
        offenders
    );
}

#[test]
fn every_rename_is_followed_by_a_parent_dir_sync() {
    let mut offenders: Vec<(&'static str, &'static str)> = Vec::new();
    for site in SITES.iter() {
        let lines = lines_of(site.file);
        let at = anchor_line(&lines, site.anchor, site.file);
        // 目录项是 rename 唯一的落盘证据：源文件刷得再干净，rename 这个动作没刷目录，
        // 掉电后就可能回到「还在 tmp 里」，而 DB 行已经指向 blobs 下的名字。
        let next = rename_lines(&lines)
            .iter()
            .filter(|n| **n > at)
            .min()
            .copied()
            .unwrap_or(usize::MAX);
        let upto = at + DIR_WINDOW_LINES;
        let upto = if next == usize::MAX {
            upto
        } else {
            upto.min(next - 1)
        };
        // 末行附近取不到 12 行：按文件实际长度收口，别把越界 panic 冒充成判红。
        let upto = upto.min(lines.len()).max(at);
        let has_dir_sync = lines[at..upto].iter().any(|l| l.contains("sync_dir_of("));
        if !has_dir_sync {
            offenders.push((site.file, site.anchor));
        }
    }
    assert!(
        offenders.is_empty(),
        "这些 rename 之后 {} 行内没有 `sync_dir_of(`（父目录落盘）：{:?}——rename 不刷目录等于没做完",
        DIR_WINDOW_LINES,
        offenders
    );
}

// ---- 下面这一判是**行为**判据：钉这条门赖以成立的平台事实，不是本仓代码的形状。

#[test]
fn std_can_fsync_a_directory_fd_so_rename_can_be_made_durable() {
    // 「对目录 fd 调 sync_all 会成功」是 durable rename 的全部依据。它由这一判钉住：
    // 哪天 std 或平台把它变成 unsupported，这一判先红，上面那条目录刷判据就得换成裸 fcntl。
    let dir = std::env::temp_dir().join(format!("oschat-durability-dir-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("建临时目录");
    let f = fs::File::open(&dir).expect("打不开目录 fd：这条判据要的证据本身就没了");
    let r = f.sync_all();
    drop(f);
    r.expect("对目录 fd 调 sync_all 失败——durable rename 的依据不成立了");
    fs::remove_dir_all(&dir).ok();
}
