//! 本机设备名：**独立于圈子**的持久设置。
//!
//! 现状问题：设备名原先只存在于入圈手输面板（前端临时态），退圈即清；盘上只有 `oschat.toml.display_name`
//! （仅入圈后才有）。于是每次入圈都要重填。这里把它作为一个本地设置落盘（data 目录 `device_name` 文件），
//! 退圈/被踢都不清；没设过就回落到系统主机名。

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

fn file(dir: &Path) -> PathBuf {
    dir.join("device_name")
}

/// 系统主机名（默认名的来源）。取不到就用固定回落名。
#[cfg(not(windows))]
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

/// Windows 没有 libc 的 `gethostname`；`COMPUTERNAME` 与系统里看到的本机名同源，
/// 且同样不含用户名（`USERNAME` 在任何 Windows 上都只是账号名，拿它当设备名会把凭据语义带进广播帧）。
#[cfg(windows)]
pub fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "oschat".to_string())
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

fn uid_file(dir: &Path) -> PathBuf {
    dir.join("device_uid")
}

fn hash_uid(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("uid-{}", &hex[..32])
}

/// 16 字节随机源（无 uuid crate）：/dev/urandom，读不到就是全 0（极罕见，仍可作一次性种子）。
fn uuid_like() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 纯/可测：文件优先，其次平台值，再次随机；结果落盘。
/// 文件只是缓存——平台值稳定时，即便文件被删，重算仍是同一个 `uid-<hex>`。
pub fn derive_uid(platform_value: Option<&str>, dir: &Path) -> String {
    if let Ok(s) = std::fs::read_to_string(uid_file(dir)) {
        let s = s.trim().to_string();
        if !s.is_empty() {
            return s;
        }
    }
    let raw = platform_value
        .map(|s| s.to_string())
        .or_else(platform_uid_sync)
        .unwrap_or_else(uuid_like);
    let uid = hash_uid(&raw);
    let _ = std::fs::write(uid_file(dir), &uid);
    uid
}

/// 桌面平台稳定码：macOS=IOPlatformUUID，Linux=machine-id；拿不到返回 None（交给随机兜底）。
/// Android 不在这条同步路径上（要插件），由 Task 7 的 `platform::device_uid` 异步提供。
fn platform_uid_sync() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("ioreg")
            .args(["-rd1", "-c", "IOPlatformExpertDevice"])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout);
        s.lines()
            .find(|l| l.contains("IOPlatformUUID"))?
            .split('"')
            .nth(3)
            .map(|v| v.to_string())
    }
    #[cfg(target_os = "linux")]
    {
        for p in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Ok(s) = std::fs::read_to_string(p) {
                let s = s.trim();
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

/// 启动一次性解析：Android 走插件（`platform::device_uid`），桌面走平台同步读（`derive_uid` 内的回退）。
pub async fn resolve_uid(handle: &tauri::AppHandle, dir: &Path) -> String {
    let platform = crate::platform::device_uid(handle).await;
    derive_uid(platform.as_deref(), dir)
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

    #[test]
    fn derive_uid_is_stable_from_platform_value() {
        let d = tmp("duid-a");
        let a = derive_uid(Some("PLATFORM-UUID-1"), &d);
        assert!(a.starts_with("uid-"), "形态 uid-<hex>: {a}");
        assert_eq!(a.len(), 36, "uid- + 32 hex：{a}");
        // 文件已存在 → 持久化优先，不因平台值变化而漂
        assert_eq!(derive_uid(Some("PLATFORM-UUID-1"), &d), a);
        assert_eq!(derive_uid(Some("OTHER-VALUE"), &d), a, "持久化优先");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn derive_uid_falls_back_to_random_and_persists() {
        let d = tmp("duid-b");
        let a = derive_uid(None, &d);
        assert!(a.starts_with("uid-"), "{a}");
        assert_eq!(derive_uid(None, &d), a, "无平台值时随机后必须持久化稳定");
        std::fs::remove_dir_all(&d).ok();
    }
}
