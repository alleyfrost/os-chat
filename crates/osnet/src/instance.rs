use std::sync::Arc;
use std::time::{Duration, Instant};

use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::{
    native_cli_instance_manager, NativeCoreInstance, NativeInstanceManager,
};
use uuid::Uuid;

use crate::config::OsnetConfig;
use crate::error::OsnetError;

pub struct NetworkInstance {
    manager: NativeInstanceManager,
    id: Uuid,
}

impl NetworkInstance {
    /// 形态 = 已验证的 probe/src/bin/node.rs:69-91 + manager stop API。
    pub fn start(cfg: &OsnetConfig) -> Result<Self, OsnetError> {
        let manager = native_cli_instance_manager();
        let loader = TomlConfigLoader::new_from_str(&cfg.to_toml())
            .map_err(|e| OsnetError::Config(e.to_string()))?;
        let id = manager
            .run_network_instance(loader, ConfigFileControl::new(None, Default::default()))
            .map_err(|e| OsnetError::Config(e.to_string()))?;
        Ok(Self { manager, id })
    }

    pub fn instance(&self) -> Arc<NativeCoreInstance> {
        self.manager.instance(self.id).expect("instance must exist")
    }

    /// bind 不等 runtime ready——M0 实测缺口，轮询形态照抄 node.rs:81-88。
    pub async fn wait_ready(&self, timeout: Duration) -> Result<(), OsnetError> {
        let inst = self.instance();
        let t = Instant::now();
        while !inst.is_ready() {
            if let Some(e) = inst.latest_error() {
                return Err(OsnetError::Config(format!("instance failed to start: {e}")));
            }
            if t.elapsed() > timeout {
                return Err(OsnetError::Config("instance not ready in time".into()));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Ok(())
    }

    /// Step 1 实测：delete_network_instances 收 `impl IntoIterator<Item = Uuid>`
    /// （manager.rs:398）——brief 的 `&[self.id]` 迭代出 `&Uuid` 不合签名，改传 `[self.id]`。
    pub async fn stop(self) -> Result<(), OsnetError> {
        self.manager
            .delete_network_instances([self.id])
            .await
            .map_err(|e| OsnetError::Config(format!("stop failed: {e}")))?;
        Ok(())
    }
}
