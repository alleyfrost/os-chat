//! 本机设备名：**独立于圈子**的持久设置。
//!
//! 现状问题：设备名原先只存在于入圈手输面板（前端临时态），退圈即清；盘上只有 `oschat.toml.display_name`
//! （仅入圈后才有）。于是每次入圈都要重填。这里把它作为一个本地设置落盘（data 目录 `device_name` 文件），
//! 退圈/被踢都不清；没设过就回落到系统主机名。

use std::path::{Path, PathBuf};

fn file(dir: &Path) -> PathBuf {
    dir.join("device_name")
}

/// 系统主机名（默认名的来源）。取不到就用固定回落名。
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY：只写 buf 内的字节，长度用 buf.len()，返回 0 时才有定义内容。
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) } == 0;
    if ok {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        if let Ok(s) = std::str::from_utf8(&buf[..end]) {
            let t = s.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    "oschat".to_string()
}

/// 读设备名：盘上有非空值就用它，否则回落到主机名（永不返回空串）。
pub fn load(dir: &Path) -> String {
    if let Ok(s) = std::fs::read_to_string(file(dir)) {
        let t = s.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    hostname()
}

/// 存设备名（trim 后）；空串拒绝。
pub fn save(dir: &Path, name: &str) -> std::io::Result<()> {
    let t = name.trim();
    if t.is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "empty device name"));
    }
    std::fs::write(file(dir), t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oschat-devname-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn absent_file_falls_back_to_a_non_empty_hostname() {
        let d = tmp("absent");
        let n = load(&d);
        assert!(!n.trim().is_empty(), "默认名不能为空（回落主机名）");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn save_then_load_roundtrips_and_trims() {
        let d = tmp("roundtrip");
        save(&d, "  Studio  ").unwrap();
        assert_eq!(load(&d), "Studio", "存时 trim、读回一致");
        // 覆盖语义：后写的生效
        save(&d, "客厅 Mac").unwrap();
        assert_eq!(load(&d), "客厅 Mac");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn save_rejects_empty_and_keeps_previous() {
        let d = tmp("empty");
        save(&d, "keep").unwrap();
        assert!(save(&d, "   ").is_err(), "空名必须拒绝");
        assert_eq!(load(&d), "keep", "拒绝后旧值不被覆盖");
        std::fs::remove_dir_all(&d).ok();
    }
}
