//! osshare：本地存储层。`oschat.toml`（0600，原子写；数据目录 0700）保存圈子配置与设备凭证。

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

/// 配置文件名（相对数据目录）。
pub const CONFIG_FILE: &str = "oschat.toml";

/// 落盘的圈子/设备状态。字段名与 intro-svc redeem 响应对齐（`secret` 而非
/// network_secret，T5 wire 事实）；`current_code` 只对** redeem/create 时拿到它的那台设备**有效
/// （M4d I6：服务端刷新/吊销门已放宽到「圈内成员 + 有效码」，不再认 dev-1 身份；
/// joiner 落盘置空是因为它兑换掉的是别人的码，不是因为它没权限）。
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct SavedConfig {
    pub network_name: String,
    pub secret: String,
    pub hostname: String,
    pub virtual_ipv4: String,
    pub display_name: String,
    pub platform: String,
    pub device_token: String,
    pub intro_url: String,
    pub bootstrap_peers: Vec<String>,
    pub current_code: Option<String>,
    /// 盘上凭证已被服务端撤销（被踢出圈子，或整圈解散——两条都是鉴权 401，C1）。
    /// **标记而不删文件**：401 也可能来自服务端库被误清后从备份还原，删盘就把可恢复事故
    /// 变成这台设备不可恢复的凭证丢失。置真后 app 不再拿它装配（必 401，白起一轮数据面），
    /// 顶栏回到未入网态；重新 `create`/`join` 会整份覆盖，这一位自然回到 false。
    /// `serde(default)` 是硬要求：已入网设备盘上的老文件没有这一键，缺了它 `load` 会把
    /// 每一份正常配置判成「配置文件损坏」，等于一次全员强制重新入网。
    #[serde(default)]
    pub revoked: bool,
}

/// 把盘上那份凭证标为「已被服务端撤销」，其余字段原样留着。
/// 只在读得到的配置上操作：文件缺失或损坏时**不**新建一份（那会造出一份没有 token 的假配置，
/// 让下一次 `load_config` 从 Missing/Broken 变成 Ok）。
pub async fn mark_revoked(dir: &Path) -> Result<()> {
    let mut cfg = SavedConfig::load(dir).await?;
    cfg.revoked = true;
    cfg.save(dir).await
}

impl SavedConfig {
    /// 原子保存：`create_dir_all`（unix 数据目录收窄至 0700）→ 写 `oschat.toml.tmp`
    /// （unix 出生即 0600，rename 前再 chmod 兜底）→ rename。
    /// 权限在 rename 前落到位，避免最终文件存在而权限未收窄的窗口。
    pub async fn save(&self, dir: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self).context("序列化本地配置失败")?;
        std::fs::create_dir_all(dir).context("无法创建数据目录")?;
        let final_path = dir.join(CONFIG_FILE);
        let tmp_path = dir.join(format!("{CONFIG_FILE}.tmp"));
        #[cfg(unix)]
        {
            use std::fs::OpenOptions;
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            // 数据目录只在当前 mode 存在 group/other 位（比 0700 松）时收窄，
            // 不激进地 chmod 已有更严目录。
            if let Ok(meta) = std::fs::metadata(dir) {
                if meta.permissions().mode() & 0o777 & 0o077 != 0 {
                    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
                        .context("设置数据目录权限失败")?;
                }
            }
            // 出生即 0600：umask 只会从创建 mode 中去位、不会加位，
            // 关闭 write→chmod 之间临时文件被 group/other 读取的窗口。
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp_path)
                .context("打开临时配置文件失败")?;
            file.write_all(content.as_bytes())
                .context("写入临时配置文件失败")?;
            drop(file);
            // belt & braces：tmp 若为残留文件（旧 mode 更松）或非常规 umask 边界，
            // rename 前仍强制 0600。
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))
                .context("设置配置文件权限失败")?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&tmp_path, content.as_bytes()).context("写入临时配置文件失败")?;
        }
        // U140：rename 前把内容刷到介质——这一腿还能干净失败（最终名没换上，调用方按既有
        // 错误路径处理）。rename 后的目录项那一腿尽力而为：配置已经在盘上了，此刻回手报
        // 「保存失败」是假话，而 create/join 的 save 排在服务端建圈/兑换**之后**，返 Err
        // 会让用户重跑一次、白烧一个圈子或一个一次性匹配码。
        crate::durability::sync_file(&tmp_path).context("写入临时配置文件失败")?;
        std::fs::rename(&tmp_path, &final_path).context("原子替换配置文件失败")?;
        let _ = crate::durability::sync_dir_of(&final_path);
        Ok(())
    }

    /// 读盘；文件不存在 → 引导语（未入网提示），不回显任何 IO 细节之外的上游信息。
    pub async fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(CONFIG_FILE);
        if !path.exists() {
            return Err(anyhow!("not joined yet — run osctl create or osctl join <code>"));
        }
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("无法读取配置文件 {}", path.display()))?;
        let cfg: SavedConfig = toml::from_str(&raw)
            .with_context(|| format!("配置文件损坏：{}", path.display()))?;
        Ok(cfg)
    }
}

/// `OSCHAT_DATA_DIR`（测试注入点）或 `dirs::config_dir()/oschat`。
/// app 与 osctl 共用同一份圈子凭证：已入网机器必须能被任一端认出（spec §2）。
pub fn data_dir() -> anyhow::Result<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("OSCHAT_DATA_DIR") {
        let d = std::path::PathBuf::from(d);
        if !d.as_os_str().is_empty() {
            return Ok(d);
        }
    }
    let base = dirs::config_dir().context("无法定位系统配置目录，请设置 OSCHAT_DATA_DIR")?;
    Ok(base.join("oschat"))
}
