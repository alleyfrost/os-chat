//! Android logcat 出口（M3a spec §3.2）：EnvFilter 不动，只换出口形态。
//! `android_logger`/`tracing-android` 这类桥接 crate 多年不更，不值得钉——
//! 直连 liblog 的 `__android_log_write`，零新依赖。
//! 本模块桌面也编译：换行切分逻辑（drain_lines）要能进单测；
//! emit 在桌面是 no-op（这个出口在桌面根本不安装，见 lib.rs `run()` 的 cfg 分支）。

use std::cell::RefCell;
use std::io;

pub const TAG: &str = "oschat";
/// ANDROID_LOG_INFO=4（android/log.h）。级别闸全在 EnvFilter——能到这里的内容都已放行，
/// 行内保留 fmt 格式化出的级别字样（warn/debug 肉眼可辨），出口不再二次判级。
#[cfg(target_os = "android")]
const PRIORITY_INFO: i32 = 4;

thread_local! {
    static LINE_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// 从 buf 里按换行切出完整行（换行符本身不进 emit），逐行调 emit；不完整尾巴留缓冲。
pub fn drain_lines(buf: &mut Vec<u8>, mut emit: impl FnMut(&str)) {
    while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
        let line: Vec<u8> = buf.drain(..=pos).collect();
        let body = String::from_utf8_lossy(&line[..line.len() - 1]);
        emit(&body);
    }
}

#[derive(Clone, Default)]
pub struct LogcatMakeWriter;

pub struct LogcatGuard;

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogcatMakeWriter {
    type Writer = LogcatGuard;
    fn make_writer(&'a self) -> LogcatGuard {
        LogcatGuard
    }
}

impl io::Write for LogcatGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        LINE_BUF.with(|b| {
            let mut v = b.borrow_mut();
            v.extend_from_slice(buf);
            drain_lines(&mut v, emit);
        });
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        // 尾巴没有换行的部分：flush 时强制出行，最后一条日志不许永远卡在 thread-local
        // 等下一个事件的同线程复用。
        LINE_BUF.with(|b| {
            let mut v = b.borrow_mut();
            drain_lines(&mut v, emit);
            if !v.is_empty() {
                let line = String::from_utf8_lossy(&v).to_string();
                emit(&line);
                v.clear();
            }
        });
        Ok(())
    }
}

#[cfg(target_os = "android")]
extern "C" {
    fn __android_log_write(
        prio: i32,
        tag: *const std::os::raw::c_char,
        msg: *const std::os::raw::c_char,
    ) -> i32;
}

fn emit(line: &str) {
    // NUL 是 liblog 的串尾：整行替换成空格而不是截断——丢半行比一行里多个怪字符更难查。
    let safe = line.replace('\0', " ");
    #[cfg(target_os = "android")]
    {
        let c = std::ffi::CString::new(safe).unwrap_or_default();
        let tag = std::ffi::CString::new(TAG).expect("TAG 不含 NUL");
        unsafe { __android_log_write(PRIORITY_INFO, tag.as_ptr(), c.as_ptr()) };
    }
    #[cfg(not(target_os = "android"))]
    let _ = safe;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_lines_emits_complete_lines_only() {
        // fmt 的一条事件分多段 write（时间戳/级别/target/正文/换行）：
        // 半行进 logcat 会把一条日志劈成两行——只放行到换行为止，余下的留在缓冲。
        let mut buf = b"ab\ncd".to_vec();
        let mut got: Vec<String> = Vec::new();
        drain_lines(&mut buf, |l| got.push(l.to_string()));
        assert_eq!(got, ["ab"]);
        assert_eq!(buf, b"cd", "不完整行必须留在缓冲里");
        buf.extend_from_slice(b"e\n");
        let mut got2: Vec<String> = Vec::new();
        drain_lines(&mut buf, |l| got2.push(l.to_string()));
        assert_eq!(got2, ["cde"]);
        assert!(buf.is_empty());
    }

    #[test]
    fn tag_is_stable_for_logcat_filter() {
        assert_eq!(TAG, "oschat");
        assert!(!TAG.contains('\0'), "TAG 进 C 字符串，不许含 NUL");
    }
}
