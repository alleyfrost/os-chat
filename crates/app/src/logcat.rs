//! Android logcat 出口（M3a spec §3.2）：EnvFilter 不动，只换出口形态。
//! `android_logger`/`tracing-android` 这类桥接 crate 多年不更，不值得钉——
//! 直连 liblog 的 `__android_log_write`，零新依赖。
//! 本模块桌面也编译：换行切分逻辑（drain_lines）要能进单测；
//! emit 在桌面是 no-op（这个出口在桌面根本不安装，见 lib.rs `run()` 的 cfg 分支）。

use std::cell::RefCell;
use std::io;

pub const TAG: &str = "oschat";

/// easytier 系（含 `easytier_core` / `easytier_proto`）走这一条独立 tag。
/// 原因在 §7 尾巴第 8 条：**tag 过滤挡不住字段**，上游 WARN 里 Debug-print 的
/// `NetworkIdentity` 带 network_name / network_secret / digest / 对端 URL。分 tag 之后，
/// 归档白名单（`-s oschat:V oschat-platform:V oschat-service:V oschat-share:V`）**结构上**收不到它；
/// 真要诊断重连那类上游 WARN，显式往白名单里加 `oschat-upstream:V`，加的人当场知道自己捞进了什么。
pub const UPSTREAM_TAG: &str = "oschat-upstream";

/// 按 tracing target 选 logcat tag。纯函数、桌面也编译（这条判据归 `cargo test -p app --lib`）。
/// 规则刻意窄，只挡上游：tauri / vue / 自家 crate 都留在主 tag——要挡的是「上游 Debug-print 凭证形状」，
/// 不是别人的噪声。
pub fn tag_for_target(target: &str) -> &'static str {
    if target.starts_with("easytier") {
        UPSTREAM_TAG
    } else {
        TAG
    }
}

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

pub struct LogcatGuard {
    tag: &'static str,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogcatMakeWriter {
    type Writer = LogcatGuard;
    fn make_writer(&'a self) -> LogcatGuard {
        LogcatGuard { tag: TAG }
    }
    /// fmt layer 在事件路径上调的是这一条（`make_writer_for(event.metadata())`），不是 `make_writer`——
    /// 分 tag 生效就生效在这里。签名按 tracing-subscriber 0.3.23 `src/fmt/writer.rs` 核对：
    /// 参数是 `tracing_core::Metadata`（`tracing::Metadata` 是同一条的 re-export），**不是** `CallsiteMetadata`；
    /// `Metadata::target()` 直接返 `&str`。
    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> LogcatGuard {
        LogcatGuard {
            tag: tag_for_target(meta.target()),
        }
    }
}

impl io::Write for LogcatGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        LINE_BUF.with(|b| {
            let mut v = b.borrow_mut();
            v.extend_from_slice(buf);
            drain_lines(&mut v, |l| self.emit(l));
        });
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        // 尾巴没有换行的部分：flush 时强制出行，最后一条日志不许永远卡在 thread-local
        // 等下一个事件的同线程复用。
        LINE_BUF.with(|b| {
            let mut v = b.borrow_mut();
            drain_lines(&mut v, |l| self.emit(l));
            if !v.is_empty() {
                let line = String::from_utf8_lossy(&v).to_string();
                self.emit(&line);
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

impl LogcatGuard {
    fn emit(&self, line: &str) {
        // NUL 是 liblog 的串尾：整行替换成空格而不是截断——丢半行比一行里多个怪字符更难查。
        let safe = line.replace('\0', " ");
        #[cfg(target_os = "android")]
        {
            let c = std::ffi::CString::new(safe).unwrap_or_default();
            let tag = std::ffi::CString::new(self.tag).expect("tag 不含 NUL");
            unsafe { __android_log_write(PRIORITY_INFO, tag.as_ptr(), c.as_ptr()) };
        }
        #[cfg(not(target_os = "android"))]
        let _ = (safe, self.tag);
    }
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

    #[test]
    fn upstream_targets_get_their_own_tag() {
        // 归档白名单是 `-s oschat:V …`，按 tag 过滤。easytier 的 WARN 会把整个 NetworkIdentity
        // 打在行里（network_name/network_secret/digest/对端 URL），以前它们和本机日志同一个 tag ⇒ 一旦上游
        // 打出真 secret 就整块落进归档。分流到 oschat-upstream 后，白名单**结构上**收不到它。
        assert_eq!(
            tag_for_target("easytier_core::connectivity::manual"),
            UPSTREAM_TAG
        );
        assert_eq!(
            tag_for_target("easytier_proto::transport::udp::stun"),
            UPSTREAM_TAG
        );
        assert_eq!(tag_for_target("easytier"), UPSTREAM_TAG);
    }

    #[test]
    fn own_and_third_party_targets_stay_on_the_main_tag() {
        assert_eq!(tag_for_target("app::commands"), TAG);
        assert_eq!(tag_for_target("osnet::control"), TAG);
        assert_eq!(tag_for_target("osshare::outbox"), TAG);
        assert_eq!(tag_for_target("tauri::runtime"), TAG);
        assert_eq!(tag_for_target(""), TAG);
    }

    #[test]
    fn upstream_tag_differs_from_main_tag_by_a_whole_suffix() {
        // adb 的 `-s oschat:V` 是**全等**匹配 tag，前缀关系本身无害；有害的是有人把白名单写成通配。
        // 这条钉的是「两条 tag 只差一个完整后缀段」这个形状，写清它为什么可以接受。
        assert_eq!(UPSTREAM_TAG, "oschat-upstream");
        assert!(
            UPSTREAM_TAG.starts_with(TAG),
            "命名上是同族（肉眼归类好读）"
        );
        assert!(
            UPSTREAM_TAG[TAG.len()..].starts_with('-'),
            "多出的一段必须以 - 开头，不许 `oschatupstream` 那种歧义形"
        );
        assert!(!UPSTREAM_TAG.contains('\0'), "和 TAG 一样要进 C 字符串");
    }
}
