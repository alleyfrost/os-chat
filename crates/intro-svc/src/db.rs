//! SqlitePool wrapper with schema self-bootstrap.

use std::str::FromStr;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

#[derive(Debug, Clone)]
pub struct Db {
    pub pool: SqlitePool,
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
        Ok(Self { pool })
    }
}
