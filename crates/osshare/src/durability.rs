//! U140 持久化收口：rename 两侧的两步 fsync。
//!
//! 本 crate 的落盘全是「先写 tmp，再 rename 到最终名」，rename 之后紧接着把行写进
//! SQLite——而 SQLite 走 WAL 且没设 `synchronous`（store.rs:134），默认 FULL ⇒ **每次
//! commit 自己就 fsync**。数据块这一侧却一个 fsync 都没有：写完 flush 就 rename。
//! 掉电/强杀留下的正是「DB 行在、blob 数据块没了」这种最难查的态——收件箱看得见、点开是空的，
//! 而覆盖层重发也修不了：`inbox_has`（server.rs:413）只看 DB 行，命中就在收字节之前短路返回。
//!
//! 补法是 rename 两侧各一步：
//!   - `sync_file` —— rename **前**，把源文件的数据真正落到介质上；
//!   - `sync_dir_of` —— rename **后**，把父目录里那条目录项落下去。
//!     POSIX 不保证 rename 自身持久，只保证它在目录项落盘后才算数。
//!
//! 两步的分工不同，失败处理也不同——判据是**这一刻删掉最终名会不会伤到别人的现行行**：
//!   - `sync_file` 失败一律按 IO 失败处理：这一腿还没提交，走既有失败路径即可；
//!   - 覆盖层 blob 腿（server.rs）的 `sync_dir_of` 失败**删块再报错**：`inbox_has` 已排在收字节
//!     之前，走到改名就意味着没有任何行（含软删行）指向这个路径，删了回到「行与块都不在」；
//!   - 局域网 blob 腿（lan/direct.rs 没有那道前置短路）的 `sync_dir_of` 失败**只判失败不删块**：
//!     同名重发时这个路径正是现行行指向的文件，删它等于毁掉对方已经收到的一条消息；
//!   - 配置写腿与两处隔离（`.bad-` / `.corrupt-`）**尽力而为**：名字已经换上、后面没有可对账的
//!     提交，为一个目录项去删一份校验通过的数据、报一句假「保存失败」、或拦住程序启动，
//!     代价都大于收益。
//!
//! 代价（2026-10-21 在本机实测：Apple M5 Pro / MacBook Pro Mac17,9 / APFS，探针落在
//! `/System/Volumes/Data`，与系统卷同一容器；读数与样本量见台账 §14.1，
//! 下面取的是**大腿两轮 × rep×3、小文件两轮 × 20 的并集**，不是单次采样——探针与日志不进仓，跑完即删）：
//!   - 256MiB 的 `sync_all` ≈ 93–113ms，1GiB ≈ 30–71ms，而写本体只 28–132ms——**1GiB 这一腿
//!     的 fsync 比 256MiB 便宜**，因为刷的是卷上脏页（写大文件已经把缓存顶到回写线上），
//!     不是「我那几个字节」；
//!   - 2KB / 64KB / 1MB 三档都是 2.7–10.7ms，同样与大小无关；同形状的空转对照恒 0.00ms，
//!     所以这几毫秒确实全花在 fsync 那一趟上；
//!   - 目录 fd 的 `sync_all` 3.1–5.0ms；`rename(2)` 本身 0.1–0.4ms。
//!
//! 走的是哪条系统调用（从本机 rust-src 源码核过，非凭记忆）：apple 上 `sync_all` 与 `sync_data`
//! **都**是 `fcntl(F_FULLFSYNC)`（`library/std/src/sys/fs/unix.rs` 的 `fsync`/`datasync` 两函数），
//! 所以「换 sync_data 省一点」这条路在 macOS 上不存在——实测 sync_data 42–212ms 与 sync_all
//! 同带（甚至更散），那就是同一个调用的抖动，裸 `fcntl(51)` 91–108ms 也落在同一带里。
//! Android 那侧不同：`sync_all` 是 `fsync(2)`、`sync_data` 是 `fdatasync`，语义与代价都没在
//! 本机证过，登记成边界（台账 §14.6）。
//!
//! 即每个文件多约 0.1s、每份配置多约 10ms——相对公网传输（256MiB 一轮 753s）可以忽略。

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// rename 前：把源文件的数据刷到介质。以可写方式打开，与调用点「刚写完这个文件」的那条腿同形
/// （「只读 fd 的 fsync 在部分文件系统上不保证数据落盘」是通用口径，本机没实测，不作为选它的理由）。
pub fn sync_file(path: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).open(path)?.sync_all()
}

/// rename 后：把父目录的目录项刷到介质。目录只能以只读方式打开——本机实测
/// `OpenOptions::new().write(true).open(目录)` 返回 `IsADirectory`（errno 21 = EISDIR），
/// 而 `File::open(目录)?.sync_all()` 成功（静态门 `tests/durability.rs` 的判据④钉的就是这条）。
/// Linux 那半句按 POSIX 同论，本机未实测。
pub fn sync_dir_of(path: &Path) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "osshare-durability-{}-{tag}-{}",
            std::process::id(),
            crate::store::now_ms()
        ));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    #[test]
    fn sync_file_accepts_a_real_written_file() {
        let dir = scratch("file-ok");
        let p = dir.join("blob");
        std::fs::write(&p, b"payload").expect("写文件");
        sync_file(&p).expect("已写入的文件该能 sync");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sync_file_errors_on_a_missing_path() {
        let dir = scratch("file-missing");
        let missing = dir.join("nope");
        let e = sync_file(&missing).expect_err("不存在的路径必须报错，不能静默成功");
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sync_dir_of_accepts_a_file_in_an_existing_dir() {
        let dir = scratch("dir-ok");
        let p = dir.join("cfg.toml");
        std::fs::write(&p, b"k = 1").expect("写文件");
        sync_dir_of(&p).expect("父目录存在时该能 sync 目录项");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sync_dir_of_errors_when_the_parent_is_gone() {
        let dir = scratch("dir-missing");
        let orphan = dir.join("absent").join("cfg.toml");
        let e = sync_dir_of(&orphan).expect_err("没有父目录可 sync，必须报错而不是静默成功");
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        std::fs::remove_dir_all(&dir).ok();
    }
}
