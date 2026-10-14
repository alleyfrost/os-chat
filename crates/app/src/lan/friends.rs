//! 互联好友表与 LAN 身份（`lan.json`，与 oschat.toml 同目录）。
//!
//! 这份表是「互联 = 常驻直连好友」这条决定的持久面：扫描时好友拿单播补 ping、场景里始终挂圈外层，
//! 都以它为依据。**里面没有任何凭证**（spec §9 红线：`lan.json` 无凭证字段），坏文件不许拦启动——
//! 改名 `.bad-<ms>` 备份后重建空表，降级成人话里的「互联关系没了」，而不是「App 打不开」。
//!
//! 全表驻内存，写走 tmp+rename 原子替换（与 SavedConfig::save 同法）；落盘失败只 warn 不重试——
//! 内存态仍是对的，下一次任何写动作自然再试一次，为这点便利引入退避环不值。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::state::lock;

/// 表文件名。`with_extension` 的两兄弟（`.tmp` 写、`.bad-<ms>` 备份）都从它派生。
const FILE: &str = "lan.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Friend {
    pub hostname: String,
    pub display_name: String,
    pub ip: String,
    pub added_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Identity {
    host: String,
    disp: String,
}

#[derive(Serialize, Deserialize, Default, Debug)]
struct FriendsFile {
    #[serde(default)]
    identity: Option<Identity>,
    #[serde(default)]
    friends: Vec<Friend>,
}

pub struct FriendStore {
    path: PathBuf,
    file: Mutex<FriendsFile>,
}

impl FriendStore {
    /// 打开即成：缺失→建默认并落盘；损坏→备份重建。永不返回 Err——这张表坏不该拦程序启动。
    pub fn open(dir: &Path) -> Arc<Self> {
        let path = dir.join(FILE);
        let file = match std::fs::read(&path) {
            Err(_) => FriendsFile::default(),
            Ok(bytes) => serde_json::from_slice::<FriendsFile>(&bytes).unwrap_or_else(|e| {
                let bad = dir.join(format!("lan.json.bad-{}", osshare::store::now_ms()));
                match std::fs::rename(&path, &bad) {
                    Ok(()) => tracing::warn!("lan 好友表损坏，已备份为 {:?} 并重建空表: {e}", bad),
                    Err(re) => tracing::warn!("lan 好友表损坏且备份未成: {e} / {re}"),
                }
                FriendsFile::default()
            }),
        };
        let store = Arc::new(Self { path, file: Mutex::new(file) });
        store.save();
        store
    }

    /// 本机 LAN 身份：入圈前自动生成（pid^盐 + 时间尾，落盘后恒稳），入圈后由 launch 用
    /// SavedConfig 的 hostname/display_name 覆盖（T6）。
    pub fn identity(&self) -> (String, String) {
        let mut g = lock(&self.file);
        if let Some(id) = &g.identity {
            return (id.host.clone(), id.disp.clone());
        }
        let host = gen_host();
        g.identity = Some(Identity { host: host.clone(), disp: host.clone() });
        drop(g);
        self.save();
        (host.clone(), host)
    }

    pub fn set_identity(&self, host: &str, disp: &str) {
        {
            let mut g = lock(&self.file);
            g.identity = Some(Identity { host: host.to_string(), disp: disp.to_string() });
        }
        self.save();
    }

    /// 新增才 true；重复 add 返回 false 且不改动旧行（ip 的新鲜度归发现环管，不在这张表里刷）。
    pub fn add(&self, host: &str, disp: &str, ip: &str) -> bool {
        {
            let mut g = lock(&self.file);
            if g.friends.iter().any(|f| f.hostname == host) {
                return false;
            }
            g.friends.push(Friend {
                hostname: host.to_string(),
                display_name: disp.to_string(),
                ip: ip.to_string(),
                added_at: osshare::store::now_ms(),
            });
        }
        self.save();
        true
    }

    pub fn remove(&self, host: &str) -> bool {
        let removed = {
            let mut g = lock(&self.file);
            let n = g.friends.len();
            g.friends.retain(|f| f.hostname != host);
            n != g.friends.len()
        };
        if removed {
            self.save();
        }
        removed
    }

    pub fn list(&self) -> Vec<Friend> {
        lock(&self.file).friends.clone()
    }

    pub fn is_friend(&self, host: &str) -> bool {
        lock(&self.file).friends.iter().any(|f| f.hostname == host)
    }

    /// 原子写：`lan.json.tmp` → rename。与 SavedConfig 同法；失败只留痕（见模块头）。
    fn save(&self) {
        let json = match serde_json::to_vec_pretty(&*lock(&self.file)) {
            Ok(j) => j,
            Err(e) => {
                tracing::warn!("lan 好友表序列化失败: {e}");
                return;
            }
        };
        let tmp = self.path.with_extension("json.tmp");
        let write = (|| -> std::io::Result<()> {
            std::fs::write(&tmp, &json)?;
            #[cfg(unix)]
            std::fs::set_permissions(
                &tmp,
                std::os::unix::fs::PermissionsExt::from_mode(0o600),
            )?;
            std::fs::rename(&tmp, &self.path)
        })();
        if let Err(e) = write {
            tracing::warn!("lan 好友表落盘失败: {e}");
        }
    }
}

/// 无 rand 依赖的一次性 host：pid 混盐 + 当前时间亚秒尾。撞名概率在此场景可忽略，
/// 且真撞上也只是两台设备共用会话键的显示问题——发现环以「观测源 ip」为准，不拿 host 当地址。
fn gen_host() -> String {
    let salt = (std::process::id() as u16) ^ 0x5af3;
    let tail = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_millis() as u16)
        .unwrap_or(0);
    format!("lan-{salt:04x}{tail:04x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("os-lan-fr-{}-{tag}", std::process::id()));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn identity_persists_and_is_stable_across_reopen() {
        let d = dir("id");
        let a = FriendStore::open(&d);
        let (h1, _) = a.identity();
        let b = FriendStore::open(&d);
        assert_eq!(b.identity().0, h1, "host 是会话键，重开不许变");
        assert!(h1.starts_with("lan-"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn add_remove_persist_and_broken_file_degrades() {
        let d = dir("add");
        let fs = FriendStore::open(&d);
        assert!(fs.add("lan-01aa", "小李的iPhone", "192.168.1.9"));
        assert!(!fs.add("lan-01aa", "小李的iPhone", "192.168.1.9"), "重复 add 返回 false");
        assert!(fs.is_friend("lan-01aa"));
        assert_eq!(FriendStore::open(&d).list().len(), 1, "落盘可复读");
        assert!(fs.remove("lan-01aa"));
        assert!(!fs.is_friend("lan-01aa"), "移除后不再享受单播补 ping 与常驻外圈（确认门一视同仁，spec §5.2 无豁免）");
        std::fs::write(d.join("lan.json"), "{{{坏文件").unwrap();
        let g = FriendStore::open(&d);
        assert!(g.list().is_empty(), "坏文件降级空表");
        assert!(d.join("lan.json").exists(), "降级后必须重建出合法文件");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn set_identity_overrides_and_survives_reopen() {
        let d = dir("setid");
        let a = FriendStore::open(&d);
        a.identity(); // 先烧掉自动生成那份
        a.set_identity("dev-1", "MBA");
        let b = FriendStore::open(&d);
        assert_eq!(b.identity(), ("dev-1".into(), "MBA".into()), "入圈后身份以 SavedConfig 覆盖并持久");
        std::fs::remove_dir_all(&d).ok();
    }
}
