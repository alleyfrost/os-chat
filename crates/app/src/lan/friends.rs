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

/// 每安装唯一设备号的固定前缀，同时是**迁移判据**：不带它 host 就是旧版误写进来的圈子主机名。
const HOST_PREFIX: &str = "lan-";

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
                    Ok(()) => {
                        // 隔离腿的目录项落盘尽力而为：这张备份只是排障素材，为一个 fsync 的
                        // 失败去放弃重建空表（下一行照样 save）没道理。
                        let _ = osshare::durability::sync_dir_of(&bad);
                        tracing::warn!("lan 好友表损坏，已备份为 {:?} 并重建空表: {e}", bad)
                    }
                    Err(re) => tracing::warn!("lan 好友表损坏且备份未成: {e} / {re}"),
                }
                FriendsFile::default()
            }),
        };
        let store = Arc::new(Self { path, file: Mutex::new(file) });
        store.migrate_legacy_host();
        store.save();
        store
    }

    /// 本机 LAN 身份：`(host, disp)`。host 是**每安装唯一设备号**，生成一次即落盘恒稳，
    /// 之后任何路径都不许改它（`set_display_name` 只动 disp）。
    ///
    /// 为什么 host 必须由本机自己定：它是发现环的自影判据（`discovery.rs` 两条臂）与登记表键。
    /// 旧口径拿圈子 hostname 当 host，而圈子 hostname 只在圈内唯一（owner 恒为 `dev-1`），
    /// 于是两个圈子各一台设备会互相当成自己、发出去的 pong 被对方丢弃——真机上表现成「互相隐身」。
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

    /// 显示名换人（入圈/重命名后由 LanService 调）。host 段在这里**不可写**——见 `identity()` 的为什么。
    pub fn set_display_name(&self, disp: &str) {
        {
            let mut g = lock(&self.file);
            let id = g.identity.get_or_insert_with(|| Identity {
                host: gen_host(),
                disp: String::new(),
            });
            id.disp = disp.to_string();
        }
        self.save();
    }

    /// 旧版把圈子主机名写进过 host（那是当时的缺陷，不是配置）。开表时一次性换成唯一号，
    /// disp 原样保留——给人看的名字与身份键无关。幂等：新态直接返回。
    fn migrate_legacy_host(&self) {
        let migrated = {
            let mut g = lock(&self.file);
            match g.identity.as_mut() {
                Some(id) if !id.host.starts_with(HOST_PREFIX) => {
                    id.host = gen_host();
                    true
                }
                _ => false,
            }
        };
        if migrated {
            tracing::warn!("局域网身份里的旧圈子主机名已换成每安装唯一设备号（对端需重新互联）");
        }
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
            osshare::durability::sync_file(&tmp)?;
            std::fs::rename(&tmp, &self.path)?;
            // 名字已经换上，目录项的 fsync 失败只影响掉电后这条目录项的可见性；回手打一条
            // 「落盘失败」的 warn 反而是假话（表就在盘上），所以这腿静默尽力。
            let _ = osshare::durability::sync_dir_of(&self.path);
            Ok(())
        })();
        if let Err(e) = write {
            tracing::warn!("lan 好友表落盘失败: {e}");
        }
    }
}

/// 每安装唯一设备号。它不是凭证（`lan.json` 无凭证字段这条红线不变），也不当地址用
/// （地址一律取观测源 ip）——但它的**唯一性是功能正确性**：撞号的两个实例会把对方的
/// ping/pong 按自影判据丢弃，从此互相隐身。所以熵源要够：pid + 亚秒纳秒 + 进程内自增，
/// 全部 std，无新增依赖；生成一次即落盘，重启不重生成。
fn gen_host() -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{HOST_PREFIX}{pid:06x}{nanos:08x}{seq:02x}")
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
    fn identity_is_stable_across_reopen_and_display_name_never_moves_the_host() {
        let d = dir("id");
        let a = FriendStore::open(&d);
        let (h1, _) = a.identity();
        a.set_display_name("MBA");
        assert_eq!(
            a.identity(),
            (h1.clone(), "MBA".into()),
            "改名只动 disp——host 是发现环的键，被圈子主机名顶掉就让两台设备互相隐身"
        );
        let b = FriendStore::open(&d);
        assert_eq!(b.identity().0, h1, "host 是会话键，重开不许变");
        assert!(h1.starts_with(HOST_PREFIX));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn legacy_circle_hostname_migrates_to_an_install_id_on_open() {
        // 旧版把 SavedConfig.hostname 写进了 host：每个圈子的 owner 都叫 dev-1，
        // 于是不同圈子的两台设备在发现环里互相认成自己（M5c-A 的真机根因）。
        let d = dir("migrate");
        std::fs::write(
            d.join("lan.json"),
            r#"{"identity":{"host":"dev-1","disp":"Mac"},"friends":[]}"#,
        )
        .unwrap();
        let a = FriendStore::open(&d);
        let (host, disp) = a.identity();
        assert_ne!(host, "dev-1", "旧圈子主机名必须换掉");
        assert!(host.starts_with(HOST_PREFIX), "换成的每安装唯一号仍走同一条前缀口径");
        assert_eq!(disp, "Mac", "disp 是给人看的名字，与身份键无关，原样保留");
        assert_eq!(FriendStore::open(&d).identity().0, host, "迁移落盘，重开不许再生成一次");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn two_installs_never_share_a_device_id() {
        // 同一进程里开两份数据目录 = 真机上同时跑的两个实例。撞号不是显示问题：
        // 撞了之后双方的 ping/pong 都被对方的自影判据丢弃，永久互不可见。
        let a_dir = dir("uniq-a");
        let b_dir = dir("uniq-b");
        let a = FriendStore::open(&a_dir).identity().0;
        let b = FriendStore::open(&b_dir).identity().0;
        assert_ne!(a, b, "两份安装的设备号不许相同");
        std::fs::remove_dir_all(&a_dir).ok();
        std::fs::remove_dir_all(&b_dir).ok();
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
    fn display_name_persists_across_reopen() {
        let d = dir("setdisp");
        let a = FriendStore::open(&d);
        a.identity(); // 先烧掉自动生成那份
        a.set_display_name("MBA");
        let b = FriendStore::open(&d);
        assert_eq!(b.identity().1, "MBA", "入圈/改名后的显示名要持久，重启后还得是它");
        std::fs::remove_dir_all(&d).ok();
    }
}
