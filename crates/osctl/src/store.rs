//! osctl：本地存储层。`oschat.toml`（0600，原子写）保存圈子配置与设备凭证。

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

/// 配置文件名（相对数据目录）。
pub const CONFIG_FILE: &str = "oschat.toml";

/// 落盘的圈子/设备状态。字段名与 intro-svc redeem 响应对齐（`secret` 而非
/// network_secret，T5 wire 事实）；`current_code` 仅 owner（dev-1）语义有效。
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
}

impl SavedConfig {
    /// 原子保存：`create_dir_all` → 写 `oschat.toml.tmp`（unix 先置 0600）→ rename。
    /// 权限在 rename 前落到位，避免最终文件存在而权限未收窄的窗口。
    pub async fn save(&self, dir: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self).context("序列化本地配置失败")?;
        std::fs::create_dir_all(dir).context("无法创建数据目录")?;
        let final_path = dir.join(CONFIG_FILE);
        let tmp_path = dir.join(format!("{CONFIG_FILE}.tmp"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&tmp_path, content.as_bytes()).context("写入临时配置文件失败")?;
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))
                .context("设置配置文件权限失败")?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&tmp_path, content.as_bytes()).context("写入临时配置文件失败")?;
        }
        std::fs::rename(&tmp_path, &final_path).context("原子替换配置文件失败")?;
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
