//! 每设备一份 SQLite + blobs/tmp 生命周期（spec §5）。sqlx 运行时 API 单点：
//! 若交叉门要换 rusqlite，替换面收敛在本文件。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::Row;

use crate::error::ShareError;

pub const DB_FILE: &str = "data.sqlite";
pub const BLOBS_DIR: &str = "blobs";
pub const TMP_DIR: &str = "tmp";

/// 孤儿 tmp 生命周期（spec §5.3）。
const TMP_TTL_MS: i64 = 7 * 86_400_000;
/// delivered outbox 行回收龄。
const DELIVERED_TTL_MS: i64 = 30 * 86_400_000;

/// 全 crate 毫秒 UTC 单点（测试传参注入，不 monkey-patch 时钟）。
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutState {
    Queued,
    Sending,
    Delivered,
    Failed,
}

impl OutState {
    pub fn as_str(&self) -> &'static str {
        match self {
            OutState::Queued => "queued",
            OutState::Sending => "sending",
            OutState::Delivered => "delivered",
            OutState::Failed => "failed",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(OutState::Queued),
            "sending" => Some(OutState::Sending),
            "delivered" => Some(OutState::Delivered),
            "failed" => Some(OutState::Failed),
            _ => None,
        }
    }
}

#[derive(sqlx::FromRow, Debug, Clone, PartialEq)]
pub struct InboxRow {
    pub id: String,
    pub kind: String,
    pub from_hostname: String,
    pub from_display: String,
    pub meta_json: String,
    pub blob_path: Option<String>,
    pub size: i64,
    pub received_at: i64,
    pub read: bool,
    pub deleted: bool,
}

#[derive(sqlx::FromRow, Debug, Clone, PartialEq)]
pub struct OutRow {
    pub id: String,
    pub target_hostname: String,
    pub kind: String,
    pub meta_json: String,
    pub blob_path: Option<String>,
    pub total_size: i64,
    pub state: String,
    pub error_token: Option<String>,
    pub attempts: i64,
    pub next_retry_at: i64,
    pub sent_at: Option<i64>,
}

pub struct Opened {
    pub store: Store,
    /// 旧库损坏被重命名重建 → app 顶部横幅一次性提示（spec §5.3）。
    pub recovered: bool,
}

pub struct Store {
    dir: PathBuf,
    pool: SqlitePool,
}

const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS inbox (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, from_hostname TEXT NOT NULL,
  from_display TEXT NOT NULL, meta_json TEXT NOT NULL, blob_path TEXT,
  size INTEGER NOT NULL DEFAULT 0, received_at INTEGER NOT NULL,
  read INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS outbox (
  id TEXT NOT NULL, target_hostname TEXT NOT NULL, kind TEXT NOT NULL,
  meta_json TEXT NOT NULL, blob_path TEXT, total_size INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL, error_token TEXT, attempts INTEGER NOT NULL DEFAULT 0,
  next_retry_at INTEGER NOT NULL DEFAULT 0, sent_at INTEGER,
  PRIMARY KEY (id, target_hostname)
);
CREATE INDEX IF NOT EXISTS idx_outbox_due ON outbox(state, next_retry_at);
CREATE INDEX IF NOT EXISTS idx_inbox_from ON inbox(from_hostname, received_at DESC);
"#;

impl Store {
    pub async fn open(dir: &Path) -> Result<Opened, ShareError> {
        for sub in [BLOBS_DIR, TMP_DIR] {
            std::fs::create_dir_all(dir.join(sub))
                .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        }
        let db = dir.join(DB_FILE);
        let mut recovered = false;
        let mut pool = Self::pool(&db).await?;
        if Self::check(&pool).await.is_err() {
            tracing::warn!("data.sqlite unreadable or corrupt → rename + rebuild");
            pool.close().await;
            Self::discard(&db)?;
            recovered = true;
            pool = Self::pool(&db).await?;
        }
        // WAL 是写进库文件头的持久属性（与 busy_timeout 不同）：任意一条连接执行一次即
        // 固化，之后所有打开该文件的连接自动继承——一次性 execute(&pool) 对它是正确形态。
        // 收件箱读与分享面写并发时不互斥（G7 采样期不许出现 SQLITE_BUSY）。
        sqlx::query("PRAGMA journal_mode=WAL").execute(&pool).await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        // busy_timeout 不走 PRAGMA：它是每条连接的运行时设置、不落库文件，
        // `PRAGMA busy_timeout=5000` execute(&pool) 只覆盖执行该语句的那一条连接，
        // 而池 max_connections(4) 的连接是懒创建的——写入路径（outbox_enqueue 的
        // pool.begin、inbox_insert）可能落在从未执行该 pragma 的新连接上。
        // 5000ms 保证改在 SqliteConnectOptions::busy_timeout 显式逐连接下发（见 Self::pool），
        // 不再依赖 sqlx 内置默认值兜底，也不留一条语义撒谎的一次性语句。
        for stmt in DDL.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            sqlx::query(stmt).execute(&pool).await
                .map_err(|e| ShareError::storage(e.to_string()))?;
        }
        Ok(Opened { store: Self { dir: dir.to_path_buf(), pool }, recovered })
    }

    async fn pool(db: &Path) -> Result<SqlitePool, ShareError> {
        let opts = SqliteConnectOptions::new()
            .filename(db)
            .create_if_missing(true)
            // busy_timeout 是 per-connection 运行时设置（不像 journal_mode=WAL 会落库文件头
            // 被后来连接继承），必须在每条连接 establish 时下发：connect options 正是该位置，
            // 池内 4 条懒创建连接（含写入路径）都保证显式 5000ms（G7：不许出现 SQLITE_BUSY）。
            // 注：sqlx ≥0.8 的 SqliteConnectOptions 默认值恰好也是 5s，但那是库实现细节——
            // 计划数字（5000ms/4 连接/WAL）由本行显式钉死，不随 sqlx 默认漂移。
            .busy_timeout(Duration::from_millis(5000));
        SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))
    }

    /// integrity_check 必须返回单行 "ok"；否则视为损坏。
    async fn check(pool: &SqlitePool) -> Result<(), ShareError> {
        let row = sqlx::query("PRAGMA integrity_check")
            .fetch_optional(pool)
            .await
            .map_err(|e| ShareError::corrupt(e.to_string()))?;
        let verdict: String = row
            .and_then(|r| r.try_get::<String, _>(0).ok())
            .unwrap_or_default();
        if verdict == "ok" {
            Ok(())
        } else {
            Err(ShareError::corrupt(format!("integrity_check = {verdict:?}")))
        }
    }

    /// 旧库改名保留（绝不删除用户数据）；WAL 侧文件一并挪走。
    fn discard(db: &Path) -> Result<(), ShareError> {
        let ts = now_ms();
        for suffix in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{suffix}", db.display()));
            if p.exists() {
                let to = PathBuf::from(format!("{}.corrupt-{ts}{suffix}", db.display()));
                std::fs::rename(&p, &to).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
                // 隔离腿：目录项没落成不值得让程序开不了库——备份名丢了，原件也已经不叫原名。
                let _ = crate::durability::sync_dir_of(&to);
            }
        }
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// id 消毒的唯一收口（控制器裁决 1；Task 3 评审记为 deferred minor，Task 5 是第一个
    /// 消费 peer 可控 `ShareMeta.id` 的入口，在此落地）：
    /// `{id}.part` 与 `blobs/<id>/<name>` 只有本文件这一处拼接，`../../x` 这类 id
    /// 能写穿 tmp/blobs 之外。与 `name` 的消毒不同，**id 不许静默改写**（取末段重写会
    /// 让两条不同分享在幂等键上悄悄合并）；故校验口径为「末段必须等于 id 本身」：
    /// 含 `/`、`\`、`\0` 或 `.`/`..`/空 即非法，返回 ShareError。
    /// token 复用既有 10 词表里的 StorageIo（拒绝发生在存储路径装配层，是诚实归类；
    /// P4：不得新增 token），原始 id 只进 detail → tracing，绝不跨 IPC/DB/契约行。
    pub fn check_id(id: &str) -> Result<(), ShareError> {
        let no_sep = !id.contains('/') && !id.contains('\\') && !id.contains('\0');
        // ""、"."、".." 的 file_name() 为 None → 一并落在此处拒绝
        let last_is_whole =
            no_sep && Path::new(id).file_name().is_some_and(|f| f == std::ffi::OsStr::new(id));
        if last_is_whole {
            Ok(())
        } else {
            Err(ShareError::storage(format!("illegal share id {id:?}")))
        }
    }

    pub fn tmp_path(&self, id: &str) -> Result<PathBuf, ShareError> {
        Self::check_id(id)?;
        Ok(self.dir.join(TMP_DIR).join(format!("{id}.part")))
    }

    pub fn blob_path(&self, id: &str, name: &str) -> Result<PathBuf, ShareError> {
        Self::check_id(id)?;
        // 名称消毒：只取文件名末段，杜绝 "../" 与绝对路径注入
        let safe = Path::new(name)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "unnamed".to_string());
        let safe = safe.replace(['/', '\0'], "_");
        let safe = if safe.is_empty() { "unnamed".to_string() } else { safe };
        Ok(self.dir.join(BLOBS_DIR).join(id).join(safe))
    }

    /// tmp 是否该被清理（纯函数，单测时间注入）。
    pub fn tmp_should_drop(mtime_ms: i64, now: i64) -> bool {
        now.saturating_sub(mtime_ms) >= TMP_TTL_MS
    }

    /// 为 id 准备干净的 tmp/<id>.part：建 tmp/、清同 id 残留（truncate 空文件），返回可写路径。
    /// 先写 tmp → 全量 hash 通过 → rename 进 blobs（spec §5.1）；Task 5/6 的落盘接缝。
    pub fn new_tmp(&self, id: &str) -> Result<PathBuf, ShareError> {
        let p = self.tmp_path(id)?; // id 消毒单点：非法 id 到不了拼路径
        let dir = self.dir.join(TMP_DIR);
        std::fs::create_dir_all(&dir)
            .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        std::fs::File::create(&p)
            .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        Ok(p)
    }

    /// 认领已存在的 tmp 槽（续传前置检查）：文件存在 → Some(path)，否则 None。
    /// 不删除文件——rename 进 blobs 由调用方完成（保持本层纯存储职责）。
    /// 非法 id → None：越出目录的槽位一律不得被认领（裁决 1 的读侧半）。
    pub fn take_tmp(&self, id: &str) -> Option<PathBuf> {
        self.tmp_path(id).ok().filter(|p| p.exists())
    }

    pub async fn inbox_has(&self, id: &str) -> Result<bool, ShareError> {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inbox WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(n > 0)
    }

    /// 幂等插入：同 id 已存在 → 返回 false 且不覆盖（spec §5「重复上传 already_had 不重复入库」）。
    pub async fn inbox_insert(&self, row: &InboxRow) -> Result<bool, ShareError> {
        let r = sqlx::query(
            "INSERT OR IGNORE INTO inbox (id,kind,from_hostname,from_display,meta_json,blob_path,size,received_at,read,deleted)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        )
        .bind(&row.id).bind(&row.kind).bind(&row.from_hostname).bind(&row.from_display)
        .bind(&row.meta_json).bind(row.blob_path.clone()).bind(row.size)
        .bind(row.received_at).bind(row.read).bind(row.deleted)
        .execute(&self.pool)
        .await
        .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(r.rows_affected() == 1)
    }

    pub async fn inbox_get(&self, id: &str) -> Result<Option<InboxRow>, ShareError> {
        sqlx::query_as::<_, InboxRow>("SELECT * FROM inbox WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))
    }

    /// 分页 + 可选按设备过滤；软删行不出现。
    pub async fn inbox_list(
        &self,
        peer: Option<&str>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<InboxRow>, ShareError> {
        let sql = match peer {
            Some(_) => "SELECT * FROM inbox WHERE deleted=0 AND from_hostname=? ORDER BY received_at DESC LIMIT ? OFFSET ?",
            None => "SELECT * FROM inbox WHERE deleted=0 ORDER BY received_at DESC LIMIT ? OFFSET ?",
        };
        let mut q = sqlx::query_as::<_, InboxRow>(sql);
        if let Some(p) = peer {
            q = q.bind(p);
        }
        q.bind(limit).bind(offset).fetch_all(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))
    }

    /// M4l：一次翻掉某设备的全部未读行，返回**真被翻写的行数**。
    /// `deleted=0` 与 `inbox_unread_counts` 同口径——返回值要等于角标的减少量，把软删行一起翻会虚高。
    pub async fn inbox_mark_read_by_peer(&self, peer: &str) -> Result<u64, ShareError> {
        let r = sqlx::query("UPDATE inbox SET read=1 WHERE from_hostname=? AND read=0 AND deleted=0")
            .bind(peer)
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(r.rows_affected())
    }

    /// 软删：行保留、blob 保留（「另存后删」不丢原文件，spec §5.3）。
    pub async fn inbox_soft_delete(&self, id: &str) -> Result<(), ShareError> {
        sqlx::query("UPDATE inbox SET deleted=1 WHERE id=?").bind(id).execute(&self.pool).await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(())
    }

    /// 一键清空收件（可选按来源设备）：软删行 + **删掉对应的 blob 文件**。
    ///
    /// 与单条删除（`inbox_soft_delete`）刻意不同：单条删除保留了「另存后删」的余地，
    /// 而「清空历史」是用户明确表示这些内容不再需要，扣着字节不放只会让数据目录越滚越大。
    /// 行仍然留着（`deleted=1`）：对端重发同一个 id 时，`inbox_has` 依旧判重，
    /// 不会清完又冒出一条。blob 删除失败只记日志——行已经从列表消失，不该让整条命令回红。
    pub async fn inbox_soft_delete_all(&self, peer: Option<&str>) -> Result<u64, ShareError> {
        let q = match peer {
            Some(_) => "SELECT id, blob_path FROM inbox WHERE deleted=0 AND from_hostname=?",
            None => "SELECT id, blob_path FROM inbox WHERE deleted=0",
        };
        let mut stmt = sqlx::query_as::<_, (String, Option<String>)>(q);
        if let Some(p) = peer {
            stmt = stmt.bind(p);
        }
        let rows = stmt
            .fetch_all(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        let q = match peer {
            Some(_) => "UPDATE inbox SET deleted=1 WHERE deleted=0 AND from_hostname=?",
            None => "UPDATE inbox SET deleted=1 WHERE deleted=0",
        };
        let mut stmt = sqlx::query(q);
        if let Some(p) = peer {
            stmt = stmt.bind(p);
        }
        let n = stmt
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?
            .rows_affected();
        for (id, blob) in rows {
            if let Some(p) = blob {
                match std::fs::remove_file(&p) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => tracing::warn!("清历史时删 blob 失败（{id}）：{e}"),
                }
                // blobs/<id>/ 这层目录空了就顺手收掉；删不掉不影响结果。
                if let Some(dir) = Path::new(&p).parent() {
                    let _ = std::fs::remove_dir(dir);
                }
            }
        }
        Ok(n)
    }

    /// 清掉发送侧的终态记录（已送达/失败）。排队与发送中故意留着：半路删行会让
    /// outbox 的幂等判定对着不存在的行算，重试与进度也会丢。
    pub async fn outbox_delete_terminal(&self) -> Result<u64, ShareError> {
        Ok(sqlx::query("DELETE FROM outbox WHERE state IN ('delivered','failed')")
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?
            .rows_affected())
    }

    /// 未读角标数据源：每设备未读数（不含软删）。
    pub async fn inbox_unread_counts(&self) -> Result<Vec<(String, i64)>, ShareError> {
        let rows = sqlx::query("SELECT from_hostname, COUNT(*) n FROM inbox WHERE read=0 AND deleted=0 GROUP BY from_hostname")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push((
                r.try_get::<String, _>("from_hostname").unwrap_or_default(),
                r.try_get::<i64, _>("n").unwrap_or(0),
            ));
        }
        Ok(out)
    }

    /// 「发给全部」由调用方展开成多行后一次性入库（spec §5.2）。
    pub async fn outbox_enqueue(&self, rows: &[OutRow]) -> Result<(), ShareError> {
        let mut tx = self.pool.begin().await.map_err(|e| ShareError::storage(e.to_string()))?;
        for r in rows {
            let q = sqlx::query(
                "INSERT OR IGNORE INTO outbox (id,target_hostname,kind,meta_json,blob_path,total_size,state,error_token,attempts,next_retry_at,sent_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            )
            .bind(&r.id).bind(&r.target_hostname).bind(&r.kind).bind(&r.meta_json)
            .bind(r.blob_path.clone()).bind(r.total_size).bind(&r.state)
            .bind(r.error_token.clone()).bind(r.attempts).bind(r.next_retry_at).bind(r.sent_at);
            // 订正：brief 用 fetch_optional 检查插入——INSERT 无结果集恒为 None，成功入库也会误报；
            // 按 brief 自己的报错文案（rows_affected）改为 execute + rows_affected 判定。
            // Task 7 裁决 2：这里的「重复即硬错」与 inbox_insert 的幂等 Ok(false) 是刻意不对称——
            // inbox 重复是远端重发的合法协议事件，outbox 重复 (id,target) 键只能是本地调用方 bug
            // （静默 upsert 会把在传行的状态洗掉）；Target::All 的展开侧已去重，正常路径撞不到这里。
            let ins = q.execute(&mut *tx).await.map_err(|e| ShareError::storage(e.to_string()))?;
            if ins.rows_affected() == 0 {
                return Err(ShareError::storage("outbox insert returned no rows_affected"));
            }
        }
        tx.commit().await.map_err(|e| ShareError::storage(e.to_string()))
    }

    pub async fn outbox_due(&self, now: i64, limit: u32) -> Result<Vec<OutRow>, ShareError> {
        sqlx::query_as::<_, OutRow>(
            "SELECT * FROM outbox WHERE state IN ('queued','sending') AND next_retry_at<=? ORDER BY next_retry_at LIMIT ?",
        )
        .bind(now).bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ShareError::storage(e.to_string()))
    }

    pub async fn outbox_list(&self) -> Result<Vec<OutRow>, ShareError> {
        sqlx::query_as::<_, OutRow>("SELECT * FROM outbox ORDER BY id, target_hostname")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))
    }

    pub async fn outbox_get(&self, id: &str, target: &str) -> Result<Option<OutRow>, ShareError> {
        sqlx::query_as::<_, OutRow>("SELECT * FROM outbox WHERE id=? AND target_hostname=?")
            .bind(id).bind(target)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))
    }

    pub async fn outbox_set_state(
        &self,
        id: &str,
        target: &str,
        state: OutState,
        token: Option<&str>,
        sent_at: Option<i64>,
    ) -> Result<(), ShareError> {
        sqlx::query(
            "UPDATE outbox SET state=?1, error_token=?2, sent_at=COALESCE(?3, sent_at), next_retry_at=CASE WHEN ?1='sending' THEN 0 ELSE next_retry_at END WHERE id=?4 AND target_hostname=?5",
        )
        .bind(state.as_str()).bind(token).bind(sent_at).bind(id).bind(target)
        .execute(&self.pool)
        .await
        .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(())
    }

    /// 失败一轮：attempts+1、回 queued、退避到 next_retry_at。
    pub async fn outbox_bump_attempts(&self, id: &str, target: &str, next_retry_at: i64) -> Result<(), ShareError> {
        sqlx::query("UPDATE outbox SET attempts=attempts+1, state='queued', next_retry_at=?3 WHERE id=?1 AND target_hostname=?2")
            .bind(id).bind(target).bind(next_retry_at)
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(())
    }

    pub async fn outbox_retry_now(&self, id: &str, target: &str) -> Result<(), ShareError> {
        sqlx::query("UPDATE outbox SET state='queued', attempts=0, next_retry_at=0, error_token=NULL WHERE id=?1 AND target_hostname=?2")
            .bind(id).bind(target)
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(())
    }

    /// M4b-T1：删一行出站。只允许在 queued/failed 态调——sending 态在飞任务没有 per-task abort，
    /// 命令侧（outbox_cancel）负责拒绝，store 层只管删。
    pub async fn outbox_delete(&self, id: &str, target: &str) -> Result<(), ShareError> {
        sqlx::query("DELETE FROM outbox WHERE id=?1 AND target_hostname=?2")
            .bind(id).bind(target)
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(())
    }

    pub async fn prune_tmp(&self, now: i64) -> Result<usize, ShareError> {
        let dir = self.dir.join(TMP_DIR);
        let mut n = 0;
        let rd = std::fs::read_dir(&dir).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        for entry in rd.flatten() {
            let mtime = entry.path().metadata()
                .and_then(|m| m.modified())
                .map(|t| t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64)
                .unwrap_or(now);
            if Self::tmp_should_drop(mtime, now)
                && std::fs::remove_file(entry.path()).is_ok()
            {
                n += 1;
            }
        }
        Ok(n)
    }

    pub async fn prune_delivered(&self, now: i64) -> Result<usize, ShareError> {
        let r = sqlx::query("DELETE FROM outbox WHERE state='delivered' AND sent_at IS NOT NULL AND sent_at < ?")
            .bind(now - DELIVERED_TTL_MS)
            .execute(&self.pool)
            .await
            .map_err(|e| ShareError::storage(e.to_string()))?;
        Ok(r.rows_affected() as usize)
    }
}
