//! 发送侧排队/退避/冲刷（spec §5.2）。DB 行是唯一事实源，进度只在内存。

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::{broadcast, Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
// 订正（brief 提醒条 1 相反）：tokio 1.53 里 `MissedTickBehavior` 只在 `tokio::time`，
// `tokio::task` 没有该重导出（编译当场 E0432）。
use tokio::time::MissedTickBehavior;

use osnet::roster::RosterSync;
use osshare_proto::{KnownShareItem, ShareItem, ShareToken, SHARE_PORT};

use crate::client::{Job, Report, ShareClient};
use crate::error::ShareError;
use crate::store::{now_ms, OutRow, OutState, Store};

pub const MAX_CONCURRENT_OUTBOX_TRANSFERS: usize = 4;
pub const FLUSH_INTERVAL: Duration = Duration::from_secs(1);
pub const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(100);
/// 单轮最多捞多少行（有界内存 + 4 路并发，捞多了也派发不出去）。
const DUE_LIMIT: u32 = 32;
const BACKOFF_BASE_SECS: u64 = 30;
const BACKOFF_MAX_SECS: u64 = 600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    All,
    One(String),
}

impl Target {
    /// 「发给谁」的唯一解析口径（裁决 G）：`osctl send <target>` 与 app 的 `send_text` 共用。
    /// 只认全等的 `all`（大小写不敏感），**不 trim**：两侧空白会落进 `One`——
    /// `" all "` 按具名目标走，让名单去拒绝——把「其实只想发给一台」误展开成群发是不可逆的，宁可拒绝。
    pub fn parse(arg: &str) -> Self {
        if arg.eq_ignore_ascii_case("all") {
            Target::All
        } else {
            Target::One(arg.to_string())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StateEvent {
    pub id: String,
    pub target: String,
    pub state: OutState,
    pub error_token: Option<ShareToken>,
    pub attempts: i64,
    /// Some(bytes)：进度事件（state=sending）与送达事件（state=delivered）携带。
    pub sent: Option<u64>,
    /// Some(ms since epoch)：**只有 delivered 事件**携带，与 `store.outbox_set_state(... Some(now_ms()))`
    /// 是同一个时刻——前端把它合进 `row.sentAt`，`Conversation.vue` 的 `stampOf` 立刻能从
    /// 「待发送」翻到真实时间（F-2：OutEventDto 曾经不带 sentAt，导致送达后界面上的时间戳说谎）。
    pub sent_at: Option<i64>,
}

/// 名单 → 分享面地址。抽成 trait 让 outbox 测试不依赖 intro-svc。
pub trait PeerResolver: Send + Sync + 'static {
    fn resolve(&self, hostname: &str) -> Option<SocketAddr>;
    fn hosts(&self) -> Vec<String>;
}

/// 分享面地址永远用 SHARE_PORT，绝不是 CTRL_PORT（7442）——测试钉住这条。
pub fn share_addr(ip: std::net::Ipv4Addr) -> SocketAddr {
    SocketAddr::from((ip, SHARE_PORT))
}

pub struct RosterResolver {
    roster: Arc<RosterSync>,
}

impl RosterResolver {
    pub fn new(roster: Arc<RosterSync>) -> Self {
        Self { roster }
    }
}

impl PeerResolver for RosterResolver {
    fn resolve(&self, hostname: &str) -> Option<SocketAddr> {
        self.roster.resolve(hostname).map(share_addr)
    }
    fn hosts(&self) -> Vec<String> {
        self.roster.devices().into_iter().map(|d| d.hostname).collect()
    }
}

pub fn backoff(attempts: i64) -> Duration {
    let n = attempts.max(1) as u64;
    let factor = 1u64.checked_shl((n - 1).min(63) as u32).unwrap_or(u64::MAX);
    Duration::from_secs(BACKOFF_BASE_SECS.saturating_mul(factor).min(BACKOFF_MAX_SECS))
}

pub fn backoff_ms(attempts: i64) -> i64 {
    backoff(attempts).as_millis() as i64
}

/// 只有这三个 token 是「重发也没用」（spec §9）；其余继续排队退避。
/// busy 也在可重发之列（控制器裁决 3）：Task 5 的 per-id 在传闸撞到同 id 第二连接时
/// 回 busy，而首轮退避恰是 30s、服务端 idle 超时也是 30s——旧持有者被 reap 后
/// 下一次自然派发就能成功，自愈，不需要任何特判或即时重派。
pub fn is_terminal(t: ShareToken) -> bool {
    matches!(t, ShareToken::Checksum | ShareToken::ProtoMismatch | ShareToken::StorageCorrupt)
}

/// 行 → 发送任务：`Unknown` kind（对端版本能收但我们发不出）返回 None。
pub fn job_from_row(row: &OutRow) -> Option<Job> {
    let item: ShareItem = serde_json::from_str(&row.meta_json).ok()?;
    match item {
        ShareItem::Known(KnownShareItem::Text { body }) => {
            Some(Job::Text { id: row.id.clone(), body })
        }
        ShareItem::Known(KnownShareItem::File { name, size, sha256 }) => Some(Job::File {
            id: row.id.clone(),
            name,
            path: row.blob_path.clone()?,
            total_size: size,
            sha256,
        }),
        ShareItem::Unknown(_) => None,
    }
}

enum Exec {
    Delivered { bytes: u64 },
    Failed(ShareToken),
    Retry(ShareToken),
}

/// 在飞认领的 RAII 守卫（与 `server.rs` 的 `IdClaim` 同族同形）。
///
/// `(id,target)` 的唯一性靠 `inflight` 集合把守，而摘除若是普通语句就只覆盖正常返回路径：
/// `stop()` 的 `abort()` 与 panic 两条取消路径都不执行后续语句，漏掉的 key 会让该行此后
/// 每秒被 due 捞回、每次被闸拒（现象是「点重发毫无反应、日志里一个错误都没有」）。
/// 认领必须**在任何退出路径（含 panic、含 abort-drop）都释放**，这只能是 `Drop`。
struct InflightClaim {
    ob: Arc<Outbox>,
    key: (String, String),
}

impl Drop for InflightClaim {
    fn drop(&mut self) {
        // Drop 里 panic 会连坐正在 unwinding 的任务，故与 server 侧同口径取毒锁 inner。
        self.ob.lock_inflight().remove(&self.key);
    }
}

pub struct Outbox {
    store: Arc<Store>,
    client: Arc<ShareClient>,
    resolver: Arc<dyn PeerResolver>,
    local_hostname: String,
    events: broadcast::Sender<StateEvent>,
    wake: Arc<Notify>,
    stopped: Arc<AtomicBool>,
    transfers: Arc<Semaphore>,
    inflight: Arc<Mutex<HashSet<(String, String)>>>,
    /// wake_host 收集的「不等退避立刻冲」的 target。
    pending_hosts: Arc<Mutex<HashSet<String>>>,
    last_progress: Arc<Mutex<HashMap<(String, String), Instant>>>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl Outbox {
    pub fn new(
        store: Arc<Store>,
        client: Arc<ShareClient>,
        resolver: Arc<dyn PeerResolver>,
        local_hostname: String,
    ) -> Arc<Self> {
        let (events, _) = broadcast::channel(512);
        Arc::new(Self {
            store,
            client,
            resolver,
            local_hostname,
            events,
            wake: Arc::new(Notify::new()),
            stopped: Arc::new(AtomicBool::new(false)),
            transfers: Arc::new(Semaphore::new(MAX_CONCURRENT_OUTBOX_TRANSFERS)),
            inflight: Arc::new(Mutex::new(HashSet::new())),
            pending_hosts: Arc::new(Mutex::new(HashSet::new())),
            last_progress: Arc::new(Mutex::new(HashMap::new())),
            handles: Mutex::new(Vec::new()),
        })
    }

    /// 起后台冲刷环（1s 心跳 + wake 立即冲）。
    pub fn start(self: &Arc<Self>) {
        let s = self.clone();
        let h = tokio::spawn(async move { s.run().await });
        self.push_handle(h);
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.wake.notify_one();
        for h in self.handles.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            h.abort();
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// 记录任务句柄：push 前先剪掉已完成的（同 server.rs `push_handle`，评审同源纪律——
    /// `handles` 否则只增不减，长驻的 outbox 每轮派发给每个在飞行都 spawn 一个任务）。
    fn push_handle(&self, h: JoinHandle<()>) {
        let mut g = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|x| !x.is_finished());
        g.push(h);
    }

    /// 在飞认领表唯一的取锁口径（镜像 `server.rs::lock_registry`）：`dispatch` 的 insert 与
    /// 守卫的 remove 共用它，两条路径对同一崩溃状态的行为才可能一致（一侧 panic 一侧静默放行=假对称）。
    fn lock_inflight(&self) -> MutexGuard<'_, HashSet<(String, String)>> {
        self.inflight.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<StateEvent> {
        self.events.subscribe()
    }

    /// 有东西可做了（新入队 / PeerEvent::Online 批量到达）：冲一轮，但只冲「已到时刻」的行。
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// 指定设备上线：它的行不受退避时刻约束，立刻冲（G5 ≤5s 靠这条）。
    pub fn wake_host(&self, hostname: &str) {
        self.pending_hosts.lock().unwrap_or_else(|e| e.into_inner()).insert(hostname.to_string());
        self.wake.notify_one();
    }

    /// 入队并按 Target 展开成 per-target 行（spec §5.2「发给全部」在此展开）。
    pub async fn enqueue(
        self: &Arc<Self>,
        job: &Job,
        target: &Target,
    ) -> Result<Vec<String>, ShareError> {
        let hosts: Vec<String> = match target {
            Target::All => {
                // 控制器裁决 1：必须按 hostname 去重（保留首见序）。`Store::outbox_enqueue`
                // 的表 PRIMARY KEY 是 (id, target_hostname)，INSERT OR IGNORE 撞上重复键时
                // rows_affected==0 会被判成整批 storage-io 硬错——而 `RosterSync::devices()`
                // 是普通 Vec、不保证 hostname 唯一。不去重的话，名单里一个重复条目就会让
                // 整批 enqueue 以 storage-io 失败（一条都排不进队，且看不出是名单问题）。
                let mut seen: HashSet<String> = HashSet::new();
                self.resolver
                    .hosts()
                    .into_iter()
                    .filter(|h| h != &self.local_hostname)
                    .filter(|h| seen.insert(h.clone()))
                    .collect()
            }
            Target::One(h) => {
                // 名单外的具名设备直接拒绝；「离线但在名单里」才是排队路径
                if h == &self.local_hostname || !self.resolver.hosts().iter().any(|x| x == h) {
                    return Err(ShareError::token(
                        ShareToken::UnknownPeer,
                        format!("peer {h} not in roster"),
                    ));
                }
                vec![h.clone()]
            }
        };
        if hosts.is_empty() {
            return Err(ShareError::token(ShareToken::UnknownPeer, "no peer to enqueue"));
        }
        let meta_json = serde_json::to_string(&job.item())
            .map_err(|e| ShareError::storage(format!("meta json: {e}")))?;
        let blob_path = match job {
            Job::File { path, .. } => Some(path.clone()),
            Job::Text { .. } => None,
        };
        let rows: Vec<OutRow> = hosts
            .iter()
            .map(|t| OutRow {
                id: job.id().to_string(),
                target_hostname: t.clone(),
                kind: job.kind().to_string(),
                meta_json: meta_json.clone(),
                blob_path: blob_path.clone(),
                total_size: job.total_size() as i64,
                state: OutState::Queued.as_str().to_string(),
                error_token: None,
                attempts: 0,
                next_retry_at: 0,
                sent_at: None,
            })
            .collect();
        self.store.outbox_enqueue(&rows).await?;
        self.wake();
        Ok(hosts)
    }

    /// 手动重发一行（UI「重发」口）：清零退避与 attempts，保留行。
    pub async fn retry(self: &Arc<Self>, id: &str, target: &str) -> Result<(), ShareError> {
        self.store.outbox_retry_now(id, target).await?;
        self.wake_host(target);
        Ok(())
    }

    /// M4b-T1：取消并删除一行出站。接受 queued/failed/delivered 态——这三态都没有在飞任务，
    /// 删了安全。sending 态拒绝（在飞任务没有 per-task abort）。UI 在这三态显示「删除」，
    /// queued/failed 额外显示「取消」（语义上「取消」= 不发了，「删除」= 记录也不要了，
    /// 后端都是删行——前端文案区分、后端同一条路径）。
    pub async fn cancel(self: &Arc<Self>, id: &str, target: &str) -> Result<(), ShareError> {
        let row = self
            .store
            .outbox_get(id, target)
            .await?
            .ok_or_else(|| ShareError::token(ShareToken::UnknownPeer, format!("row {id}/{target} not found")))?;
        let state = OutState::parse(&row.state);
        match state {
            Some(OutState::Queued) | Some(OutState::Failed) | Some(OutState::Delivered) => {
                self.store.outbox_delete(id, target).await?;
                let _ = self.events.send(StateEvent {
                    id: id.to_string(),
                    target: target.to_string(),
                    state: OutState::Queued,
                    error_token: None,
                    attempts: row.attempts,
                    sent: None,
                    sent_at: None,
                });
                Ok(())
            }
            _ => Err(ShareError::token(
                ShareToken::Busy,
                format!("cannot cancel row in state {}", row.state),
            )),
        }
    }

    /// 孤儿 tmp 与过期 delivered 行的回收（serve 里定时调，spec §5.3）。
    pub async fn prune(self: &Arc<Self>) -> Result<(usize, usize), ShareError> {
        let now = now_ms();
        Ok((self.store.prune_tmp(now).await?, self.store.prune_delivered(now).await?))
    }

    async fn run(self: Arc<Self>) {
        let mut tick = tokio::time::interval(FLUSH_INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            if self.stopped() {
                return;
            }
            if let Err(e) = self.flush_once().await {
                tracing::warn!("outbox flush: {e}");
            }
            tokio::select! {
                _ = tick.tick() => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    /// 一轮冲刷：先处理「不等退避」的定向 target，再处理到点的行。返回派发出去的任务数。
    pub async fn flush_once(self: &Arc<Self>) -> Result<usize, ShareError> {
        if self.stopped() {
            return Ok(0);
        }
        let mut dispatched = 0;
        let hosts: Vec<String> = self.pending_hosts.lock().unwrap_or_else(|e| e.into_inner()).drain().collect();
        if !hosts.is_empty() {
            let set: HashSet<String> = hosts.into_iter().collect();
            let rows: Vec<OutRow> = self
                .store
                .outbox_list()
                .await?
                .into_iter()
                .filter(|r| set.contains(&r.target_hostname))
                .collect();
            dispatched += self.dispatch_all(&rows);
        }
        let due = self.store.outbox_due(now_ms(), DUE_LIMIT).await?;
        dispatched += self.dispatch_all(&due);
        Ok(dispatched)
    }

    fn dispatch_all(self: &Arc<Self>, rows: &[OutRow]) -> usize {
        // 形态订正：brief 的 match-arm+if 触发 clippy 1.96 collapsible_match；改 matches! 谓词，
        // 语义逐字不变——仅 queued/sending 行参与派发，计数 = dispatch 返回 true 的次数。
        let mut n = 0;
        for r in rows {
            let dispatchable = matches!(
                OutState::parse(&r.state),
                Some(OutState::Queued) | Some(OutState::Sending)
            );
            if dispatchable && self.dispatch(r.clone()) {
                n += 1;
            }
        }
        n
    }

    fn dispatch(self: &Arc<Self>, row: OutRow) -> bool {
        let Ok(permit) = self.transfers.clone().try_acquire_owned() else {
            return false; // 4 路已满：下一轮再来，行留在 queued
        };
        let key = (row.id.clone(), row.target_hostname.clone());
        if !self.lock_inflight().insert(key.clone()) {
            return false; // 已在飞：不重复派发
        }
        let s = self.clone();
        let claim = InflightClaim { ob: s.clone(), key };
        let h = tokio::spawn(async move { s.run_transfer(row, permit, claim).await });
        self.push_handle(h);
        true
    }

    async fn run_transfer(
        self: Arc<Self>,
        row: OutRow,
        permit: OwnedSemaphorePermit,
        claim: InflightClaim,
    ) {
        let out = self.execute(&row).await;
        drop(permit);
        self.finish(&row, out).await;
        // 在 finish 落库**之后**再摘掉在飞标记：反过来会留出一个窗口——行在 DB 里仍是
        // sending（next_retry_at=0，被 due 查询当作崩溃恢复捞回），并发冲刷就能在同一行
        // 上派第二条传输，绕开退避把 inflight 闸劈腿。finish 写完行要么终态、要么带
        // 未来退避时刻，此后重新派发都无害。
        // 摘除改由守卫承担（Drop + 这个显式 drop 点），位置不变；换来的是 `stop()` 的
        // `abort()` 与 panic 两条取消路径同样会释放，不再只覆盖正常返回。
        drop(claim);
        self.wake(); // 有空位了就让下一轮立刻接上
    }

    async fn execute(self: &Arc<Self>, row: &OutRow) -> Exec {
        let Some(job) = job_from_row(row) else {
            return Exec::Failed(ShareToken::StorageIo); // 本机发不出的 kind
        };
        let Some(dst) = self.resolver.resolve(&row.target_hostname) else {
            return Exec::Retry(ShareToken::NoOverlayRoute);
        };
        // 状态先行：崩溃后行停在 sending 且 next_retry_at=0，会被 outbox_due 捞回来
        let _ = self
            .store
            .outbox_set_state(
                &row.id,
                &row.target_hostname,
                OutState::Sending,
                row.error_token.as_deref(),
                None,
            )
            .await;
        let this = self.clone();
        let key = (row.id.clone(), row.target_hostname.clone());
        // 控制器裁决 4：进度**不保证单调**——client 在 checksum 失配时会断开重拨、从
        // offset 0 整传重发，同一个闭包会先收到大字节数再收到小值。节流只按「距上次
        // 发布 ≥100ms」放行，绝不允许改成「只接受递增 sent」的判断；Queued/状态事件
        // 也不得由进度字节驱动（它们只来自 finish）。后来的任务别把它「修好」。
        let progress = move |sent: u64| this.publish_progress(&key, sent);
        match self.client.send_with(dst, &job, progress).await {
            Ok(rep) => classify_report(rep),
            Err(e) => classify_token(e.token),
        }
    }

    fn publish_progress(&self, key: &(String, String), sent: u64) {
        let now = Instant::now();
        {
            let mut last = self.last_progress.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(prev) = last.get(key) {
                if now - *prev < PROGRESS_MIN_INTERVAL {
                    return; // ≤10Hz（spec §6）
                }
            }
            last.insert(key.clone(), now);
        }
        let _ = self.events.send(StateEvent {
            id: key.0.clone(),
            target: key.1.clone(),
            state: OutState::Sending,
            error_token: None,
            attempts: 0,
            sent: Some(sent),
            sent_at: None,
        });
    }

    async fn finish(self: &Arc<Self>, row: &OutRow, out: Exec) {
        let id = row.id.as_str();
        let target = row.target_hostname.as_str();
        match out {
            Exec::Delivered { bytes } => {
                // 送达时刻取一次，写库与发事件用同一个 ts——前端 stampOf 立刻能翻。
                let ts = now_ms();
                let _ = self
                    .store
                    .outbox_set_state(id, target, OutState::Delivered, None, Some(ts))
                    .await;
                self.publish(id, target, OutState::Delivered, None, row.attempts, Some(bytes), Some(ts));
            }
            Exec::Failed(token) => {
                let _ = self
                    .store
                    .outbox_set_state(id, target, OutState::Failed, Some(token.as_str()), None)
                    .await;
                self.publish(id, target, OutState::Failed, Some(token), row.attempts, None, None);
            }
            Exec::Retry(token) => {
                let attempts = row.attempts + 1;
                let next = now_ms() + backoff_ms(attempts);
                // 顺序不可颠倒（裁决 6）：先 bump（写 attempts/next_retry_at/queued），
                // 再 set_state 补 token——bump 语句不含 error_token 列，而 set_state 的
                // next_retry_at 只在 state='sending' 时清零，queued 不会抹掉刚写好的退避时刻。
                // 这里的早退意味着本次不发任何事件（后面的 last_progress 清理与 publish 都被跳过）：
                // bump 没写成的行状态本就不可信，发一个「已排队」的假事件比沉默更糟。
                if let Err(e) = self.store.outbox_bump_attempts(id, target, next).await {
                    tracing::warn!("outbox bump {id}/{target}: {e}");
                    return;
                }
                let _ = self
                    .store
                    .outbox_set_state(id, target, OutState::Queued, Some(token.as_str()), None)
                    .await;
                // 条目只在 Retry 清：Delivered/Failed 是终态、行不再进进度路径，留着只是把上次
                // 时刻冻在表里 ⇒ 累计基数由 prune() 对终态行的回收节奏封顶（DUE_LIMIT 只界定
                // 单轮派发条数，不界定本表的累计规模），收口留 M3。
                self.last_progress.lock().unwrap_or_else(|e| e.into_inner()).remove(&(id.to_string(), target.to_string()));
                self.publish(id, target, OutState::Queued, Some(token), attempts, None, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn publish(
        &self,
        id: &str,
        target: &str,
        state: OutState,
        token: Option<ShareToken>,
        attempts: i64,
        sent: Option<u64>,
        sent_at: Option<i64>,
    ) {
        let _ = self.events.send(StateEvent {
            id: id.to_string(),
            target: target.to_string(),
            state,
            error_token: token,
            attempts,
            sent,
            sent_at,
        });
    }
}

fn classify_token(t: ShareToken) -> Exec {
    if is_terminal(t) {
        Exec::Failed(t)
    } else {
        Exec::Retry(t)
    }
}

fn classify_report(rep: Report) -> Exec {
    if rep.ok {
        Exec::Delivered { bytes: rep.bytes_sent }
    } else {
        classify_token(rep.token.unwrap_or(ShareToken::SendClosed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Timeouts;
    use osnet::control::LocalInfo;
    use osnet::transport::TcpTransport;
    use std::sync::atomic::AtomicU32;
    use std::path::PathBuf;

    const FAST: Duration = Duration::from_millis(400);
    /// 静默对端下的挂起余量：远大于用例的观测窗，传输在 abort 之前不可能自己收尾。
    const STALL: Duration = Duration::from_secs(60);

    /// 只认 dev-2，且它永远指向那台静默对端。
    struct FixedResolver {
        addr: SocketAddr,
    }

    impl PeerResolver for FixedResolver {
        fn resolve(&self, hostname: &str) -> Option<SocketAddr> {
            (hostname == "dev-2").then_some(self.addr)
        }
        fn hosts(&self) -> Vec<String> {
            vec!["dev-1".to_string(), "dev-2".to_string()]
        }
    }

    struct Fix {
        store: Arc<Store>,
        ob: Arc<Outbox>,
        dir: PathBuf,
    }

    impl Drop for Fix {
        fn drop(&mut self) {
            self.ob.stop();
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    /// 静默对端：accept 到的流一律握住、一帧不回，发送侧就停在 `read_ack` 的 idle 窗里。
    /// 用例要的是「任务确实在飞」这个前提，不是协议行为；流一旦 drop 对端立刻拿到 EOF，
    /// 传输会提前自己收尾，abort 路径就再也踩不到。
    async fn fixture(to: Timeouts, tag: &str) -> Fix {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "oschat-claim-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let store = Arc::new(Store::open(&dir).await.unwrap().store);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let held: Arc<Mutex<Vec<tokio::net::TcpStream>>> = Arc::new(Mutex::new(Vec::new()));
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                held.lock().unwrap().push(s);
            }
        });
        let client = Arc::new(ShareClient::new(
            Arc::new(TcpTransport::new()),
            LocalInfo { hostname: "dev-1".into(), display_name: "本机".into() },
            to,
        ));
        let ob =
            Outbox::new(store.clone(), client, Arc::new(FixedResolver { addr }), "dev-1".into());
        Fix { store, ob, dir }
    }

    fn inflight(ob: &Outbox) -> Vec<(String, String)> {
        ob.inflight.lock().unwrap().iter().cloned().collect()
    }

    /// 轮询到「表内是否含该 key」如愿为止；上界是墙上时钟，宁可红也不要挂死。
    async fn wait_inflight(
        f: &Fix,
        key: &(String, String),
        want: bool,
        within: Duration,
        why: &str,
    ) {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            if inflight(&f.ob).contains(key) == want {
                return;
            }
            if tokio::time::Instant::now() >= deadline {
                panic!(
                    "{why}（期望含={want}，实为含={:?}，表内 {:?}）",
                    inflight(&f.ob).contains(key),
                    inflight(&f.ob)
                );
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// 状态先行的那次写发生在 `send_with` 之前，所以「行成 sending」= 任务已经进传输体。
    async fn wait_row_state(store: &Store, id: &str, target: &str, want: &str, within: Duration) {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            let got = store.outbox_get(id, target).await.unwrap().map(|r| r.state);
            if got.as_deref() == Some(want) {
                return;
            }
            if tokio::time::Instant::now() >= deadline {
                panic!("{id}/{target} 没在 {within:?} 内变成 {want}，实为 {got:?}");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// 取消路径（`stop()` 里那条 `h.abort()`）不许泄漏在飞认领：漏掉的 key 会让同一
    /// `(id,target)` 永远插不进 `inflight`，行被 due 反复捞回又被闸拒——静默永久失去传输。
    #[tokio::test]
    async fn stop_aborts_holder_and_releases_inflight_claim() {
        let to = Timeouts { write: STALL, idle: STALL, dial: Duration::from_secs(5) };
        let f = fixture(to, "abort").await;
        let job = Job::text("hold the in-flight slot");
        let key = (job.id().to_string(), "dev-2".to_string());
        f.ob.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
        assert_eq!(f.ob.flush_once().await.unwrap(), 1, "首轮必须真的派发出去");
        wait_row_state(&f.store, job.id(), "dev-2", "sending", Duration::from_secs(5)).await;
        // 假绿防线：认领压根没闸住的话，下面的断言什么都测不到
        wait_inflight(&f, &key, true, Duration::from_secs(2), "派发后认领必须在表里").await;

        f.ob.stop();
        wait_inflight(&f, &key, false, Duration::from_secs(10), "abort 后认领必须释放").await;
    }

    /// 对照用例：正常收尾（finish 之后摘）这条旧路径本来就该绿，钉住主用例失败的成因是
    /// 「取消路径泄漏」而不是「没有闸」。
    #[tokio::test]
    async fn normal_finish_releases_inflight_claim() {
        let f = fixture(Timeouts { write: FAST, idle: FAST, dial: FAST }, "finish").await;
        let job = Job::text("time out then retry");
        let key = (job.id().to_string(), "dev-2".to_string());
        f.ob.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
        assert_eq!(f.ob.flush_once().await.unwrap(), 1, "首轮必须真的派发出去");
        wait_row_state(&f.store, job.id(), "dev-2", "sending", Duration::from_secs(5)).await;
        wait_inflight(&f, &key, true, Duration::from_secs(2), "派发后认领必须在表里").await;

        wait_inflight(&f, &key, false, Duration::from_secs(10), "finish 之后认领应已释放").await;
        f.ob.retry(job.id(), "dev-2").await.unwrap();
        assert!(f.ob.flush_once().await.unwrap() >= 1, "认领释放后同一 (id,target) 必须可再派发");
    }

    /// M4b-T1：cancel 一行 queued 的出站——直接删行，在飞任务不归它管（UI 只在 queued/failed 态显示「取消」）。
    /// 钉三件事：删完读不回、不再被 due 捞回、inflight 不受影响（没派发过的行没有在飞认领）。
    #[tokio::test]
    async fn cancel_removes_queued_row_and_keeps_it_out_of_due() {
        let f = fixture(Timeouts { write: FAST, idle: FAST, dial: FAST }, "cancel-queued").await;
        let job = Job::text("cancel me before I send");
        let id = job.id().to_string();
        let target = "dev-2".to_string();
        f.ob.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
        // 不 flush——行停在 queued，没有在飞认领
        assert_eq!(inflight(&f.ob).len(), 0, "未派发的行不该有在飞认领");
        let before = f.store.outbox_list().await.unwrap();
        assert_eq!(before.len(), 1, "入队后应有一行");

        f.ob.cancel(&id, &target).await.unwrap();

        assert!(f.store.outbox_get(&id, &target).await.unwrap().is_none(), "cancel 后行必须读不回");
        let due = f.store.outbox_due(now_ms(), 32).await.unwrap();
        assert!(due.iter().all(|r| r.id != id || r.target_hostname != target), "cancel 的行不许回到 due");
        assert_eq!(inflight(&f.ob).len(), 0, "cancel 未派发的行不应碰 inflight");
    }

    /// M4b-T1：cancel 一行 failed 的出站——与 queued 同形（都是不在飞的态），删完就没了。
    /// 这态是用户最常想取消的：「发不出去就别发了」。
    #[tokio::test]
    async fn cancel_removes_failed_row() {
        let f = fixture(Timeouts { write: FAST, idle: FAST, dial: FAST }, "cancel-failed").await;
        let job = Job::text("fail then cancel");
        let id = job.id().to_string();
        let target = "dev-2".to_string();
        f.ob.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
        f.ob.flush_once().await.unwrap();
        // FAST 超时后行进 failed（send_with 对静默对端会超时 → Retry → 但 is_terminal(NoOverlayRoute) 是 false…
        // FixedResolver 永远 resolve 得到 dev-2，所以走的是 Timeout/Busy 那条 Retry 路径，不是 Failed。
        // 要让行真正进 failed，得手动 set_state。
        f.store
            .outbox_set_state(&id, &target, OutState::Failed, Some("send_closed"), None)
            .await
            .unwrap();

        f.ob.cancel(&id, &target).await.unwrap();

        assert!(f.store.outbox_get(&id, &target).await.unwrap().is_none(), "cancel failed 行后必须读不回");
    }

    /// M4b-T1：cancel 一行 delivered 的出站——已送达的记录也能删（「消息记录能删除」）。
    /// delivered 与 queued/failed 一样不在飞，删了安全。
    #[tokio::test]
    async fn cancel_removes_delivered_row() {
        let f = fixture(Timeouts { write: FAST, idle: FAST, dial: FAST }, "cancel-delivered").await;
        let job = Job::text("delivered then delete");
        let id = job.id().to_string();
        let target = "dev-2".to_string();
        f.ob.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
        f.store
            .outbox_set_state(&id, &target, OutState::Delivered, None, Some(now_ms()))
            .await
            .unwrap();

        f.ob.cancel(&id, &target).await.unwrap();

        assert!(f.store.outbox_get(&id, &target).await.unwrap().is_none(), "cancel delivered 行后必须读不回");
    }

    /// M4b-T1：cancel 一行 sending 的出站——拒绝。在飞任务不能被取消命令中断（没有 per-task abort），
    /// UI 只在 queued/failed 态显示「取消」按钮。这条钉住「sending 态 cancel 是错误」的契约。
    #[tokio::test]
    async fn cancel_rejects_sending_row() {
        let to = Timeouts { write: STALL, idle: STALL, dial: Duration::from_secs(5) };
        let f = fixture(to, "cancel-sending").await;
        let job = Job::text("currently sending, cant cancel");
        let id = job.id().to_string();
        let target = "dev-2".to_string();
        f.ob.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
        f.ob.flush_once().await.unwrap();
        wait_row_state(&f.store, &id, &target, "sending", Duration::from_secs(5)).await;

        let err = f.ob.cancel(&id, &target).await;
        assert!(err.is_err(), "sending 态的行不许 cancel——在飞任务没有 per-task abort");
        // 行还在——cancel 没删掉
        assert!(f.store.outbox_get(&id, &target).await.unwrap().is_some(), "cancel 被拒后行必须在");
    }
}
