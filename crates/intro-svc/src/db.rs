//! SqlitePool wrapper with schema self-bootstrap.

use std::str::FromStr;

use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::Row;

#[derive(Debug, Clone)]
pub struct Db {
    pub pool: SqlitePool,
}

/// Bearer token 归属的最小设备视图。
#[derive(Debug, Clone)]
pub(crate) struct DeviceAuth {
    pub(crate) network_name: String,
    pub(crate) hostname: String,
}

/// roster 行：字段名即 JSON 契约（osnet `roster::DeviceRow` + joined_at）。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RosterDevice {
    pub(crate) hostname: String,
    pub(crate) display_name: String,
    pub(crate) platform: String,
    pub(crate) virtual_ipv4: String,
    pub(crate) device_uid: String,
    pub(crate) joined_at: i64,
}

impl Db {
    /// `:memory:` 直连；文件路径拼 `sqlite://{path}` url。
    /// 内存库必须限制为单连接：SQLx 连接池里每个 `:memory:` 连接是独立数据库，
    /// max_connections(1) 保证 handler 与测试旁路 SQL 看到同一个库。
    pub async fn connect(path: &str) -> Result<Self, sqlx::Error> {
        let in_memory = path == ":memory:";
        let url = if in_memory {
            "sqlite::memory:".to_string()
        } else {
            format!("sqlite://{path}")
        };
        let mut opts = SqliteConnectOptions::from_str(&url)?;
        if !in_memory {
            opts = opts
                .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
                .create_if_missing(true);
        }
        let mut builder = SqlitePoolOptions::new();
        if in_memory {
            builder = builder.max_connections(1);
        }
        let pool = builder.connect_with(opts).await?;
        sqlx::raw_sql(include_str!("schema.sql"))
            .execute(&pool)
            .await?;
        let has: Option<(String,)> =
            sqlx::query_as("SELECT name FROM pragma_table_info('devices') WHERE name='device_uid'")
                .fetch_optional(&pool)
                .await?;
        if has.is_none() {
            sqlx::raw_sql("ALTER TABLE devices ADD COLUMN device_uid TEXT NOT NULL DEFAULT ''")
                .execute(&pool)
                .await?;
        }
        Ok(Self { pool })
    }

    /// Token → 设备归属（roster/seen 鉴权共用）。未知 token → None（401）。
    pub(crate) async fn device_by_token(&self, token: &str) -> Result<Option<DeviceAuth>, sqlx::Error> {
        let row = sqlx::query("SELECT network_name, hostname FROM devices WHERE device_token = ?")
            .bind(token)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| DeviceAuth {
            network_name: r.get("network_name"),
            hostname: r.get("hostname"),
        }))
    }

    /// 圈子当前 roster_version；圈子不存在 → None。
    pub(crate) async fn roster_version(&self, network_name: &str) -> Result<Option<i64>, sqlx::Error> {
        let row = sqlx::query("SELECT roster_version FROM circles WHERE network_name = ?")
            .bind(network_name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.get("roster_version")))
    }

    /// 圈内全量设备名单（按 joined 顺序；行序不做契约）。
    pub(crate) async fn devices(&self, network_name: &str) -> Result<Vec<RosterDevice>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT hostname, display_name, platform, virtual_ipv4, device_uid, joined_at FROM devices WHERE network_name = ? ORDER BY CAST(substr(hostname, 5) AS INTEGER)",
        )
        .bind(network_name)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| RosterDevice {
                hostname: r.get("hostname"),
                display_name: r.get("display_name"),
                platform: r.get("platform"),
                virtual_ipv4: r.get("virtual_ipv4"),
                device_uid: r.get("device_uid"),
                joined_at: r.get("joined_at"),
            })
            .collect())
    }

    /// 本机行的 uid（读；测试用）。
    #[cfg(test)]
    pub(crate) async fn device_uid_of(
        &self,
        network_name: &str,
        hostname: &str,
    ) -> Result<Option<String>, sqlx::Error> {
        let row = sqlx::query("SELECT device_uid FROM devices WHERE network_name = ? AND hostname = ?")
            .bind(network_name)
            .bind(hostname)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.get::<String, _>("device_uid")))
    }

    /// 仅当现有 uid 为空时写入非空 uid，并 bump roster_version。返回是否改动。
    pub(crate) async fn set_device_uid_if_empty(
        &self,
        network_name: &str,
        hostname: &str,
        uid: &str,
    ) -> Result<bool, sqlx::Error> {
        if uid.is_empty() {
            return Ok(false);
        }
        let mut tx = self.pool.begin().await?;
        let cur: Option<(String,)> = sqlx::query_as(
            "SELECT device_uid FROM devices WHERE network_name = ? AND hostname = ?",
        )
        .bind(network_name)
        .bind(hostname)
        .fetch_optional(&mut *tx)
        .await?;
        let empty = matches!(&cur, Some((s,)) if s.is_empty());
        if !empty {
            return Ok(false);
        }
        sqlx::query("UPDATE devices SET device_uid = ? WHERE network_name = ? AND hostname = ?")
            .bind(uid)
            .bind(network_name)
            .bind(hostname)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE circles SET roster_version = roster_version + 1 WHERE network_name = ?")
            .bind(network_name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// seen 心跳：只动 last_seen_at，不 bump roster_version（在线状态是应用层语义，非名单变更）。
    pub(crate) async fn mark_seen(
        &self,
        network_name: &str,
        hostname: &str,
        ts: i64,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE devices SET last_seen_at = ? WHERE network_name = ? AND hostname = ?")
            .bind(ts)
            .bind(network_name)
            .bind(hostname)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// 改 display_name 并 bump roster_version（名单变更 → 对端下次 poll 拉到新名）。
    pub(crate) async fn rename_device(
        &self,
        network_name: &str,
        hostname: &str,
        new_name: &str,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE devices SET display_name = ? WHERE network_name = ? AND hostname = ?")
            .bind(new_name)
            .bind(network_name)
            .bind(hostname)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE circles SET roster_version = roster_version + 1 WHERE network_name = ?")
            .bind(network_name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// 删设备行并 bump roster_version。owner 退圈时整圈删掉（devices + circles）。
    pub(crate) async fn leave_device(
        &self,
        network_name: &str,
        hostname: &str,
        is_owner: bool,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        if is_owner {
            sqlx::query("DELETE FROM devices WHERE network_name = ?")
                .bind(network_name)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM circles WHERE network_name = ?")
                .bind(network_name)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("DELETE FROM devices WHERE network_name = ? AND hostname = ?")
                .bind(network_name)
                .bind(hostname)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE circles SET roster_version = roster_version + 1 WHERE network_name = ?")
                .bind(network_name)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// 删他机设备行并 bump roster_version（kick 端点专用）。
    /// 与 `leave_device` 非 owner 分支同构：单行 DELETE + version bump。
    /// rows affected=0 时调用方判 `DeviceNotFound`——名实不符按「设备不存在」（I5 从 `CodeNotFound` 分出来的键）。
    /// **不接收 is_owner**：自踢在 handler 层拦（spec §2.1），DB 层只管删他机。
    pub(crate) async fn kick_device(
        &self,
        network_name: &str,
        hostname: &str,
    ) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query("DELETE FROM devices WHERE network_name = ? AND hostname = ?")
            .bind(network_name)
            .bind(hostname)
            .execute(&mut *tx)
            .await?;
        let rows = res.rows_affected();
        if rows == 0 {
            // 不存在不 bump version——避免「踢空气」把对端 roster 拉一遍
            tx.rollback().await?;
            return Ok(0);
        }
        sqlx::query("UPDATE circles SET roster_version = roster_version + 1 WHERE network_name = ?")
            .bind(network_name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seeded_db() -> Db {
        let db = Db::connect(":memory:").await.unwrap();
        sqlx::raw_sql("INSERT INTO circles (network_name, secret, code, code_state, code_expires_at, roster_version, created_at) VALUES ('net-x','s','111111','active',0,1,0);").execute(&db.pool).await.unwrap();
        sqlx::raw_sql("INSERT INTO devices (network_name, hostname, display_name, platform, virtual_ipv4, device_token, joined_at) VALUES ('net-x','dev-1','A','macos','10.77.0.2','tok',0);").execute(&db.pool).await.unwrap();
        db
    }

    #[tokio::test]
    async fn db_backfills_device_uid_only_when_empty_and_roster_carries_it() {
        let db = seeded_db().await;
        assert_eq!(db.device_uid_of("net-x", "dev-1").await.unwrap().as_deref(), Some(""), "默认空");
        assert!(db.set_device_uid_if_empty("net-x", "dev-1", "uid-abc").await.unwrap(), "空→非空须 true");
        assert_eq!(db.device_uid_of("net-x", "dev-1").await.unwrap().as_deref(), Some("uid-abc"));
        assert!(!db.set_device_uid_if_empty("net-x", "dev-1", "uid-zzz").await.unwrap(), "非空不覆盖");
        assert_eq!(db.device_uid_of("net-x", "dev-1").await.unwrap().as_deref(), Some("uid-abc"));
        let rows = db.devices("net-x").await.unwrap();
        assert_eq!(rows[0].device_uid, "uid-abc", "roster 行带 uid");
    }

    #[tokio::test]
    async fn connect_adds_device_uid_column_to_legacy_db() {
        let path = std::env::temp_dir().join(format!("intro-legacy-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::fs::File::create(&path).unwrap(); // SqlitePool::connect 不建缺失文件
        let url = format!("sqlite://{}", path.display());
        let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
        sqlx::raw_sql("CREATE TABLE devices(network_name TEXT, hostname TEXT, display_name TEXT, platform TEXT, virtual_ipv4 TEXT, device_token TEXT, joined_at INTEGER, last_seen_at INTEGER, PRIMARY KEY(network_name,hostname));").execute(&pool).await.unwrap();
        pool.close().await;
        let db = Db::connect(&url).await.unwrap();
        let cols: Vec<String> = sqlx::query("PRAGMA table_info(devices)")
            .fetch_all(&db.pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(cols.iter().any(|c| c == "device_uid"), "迁移必须补列: {cols:?}");
        let _ = std::fs::remove_file(&path);
    }
}
