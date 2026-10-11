//! 发送侧排队/退避/冲刷（spec §5.2）。DB 行是唯一事实源，进度只在内存。

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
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

#[derive(Clone, Debug, PartialEq)]
pub struct StateEvent {
    pub id: String,
    pub target: String,
    pub state: OutState,
    pub error_token: Option<ShareToken>,
    pub attempts: i64,
    /// Some(bytes)：进度事件（state=sending）与送达事件（state=delivered）携带。
    pub sent: Option<u64>,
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
        for h in self.handles.lock().unwrap().drain(..) {
            h.abort();
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// 记录任务句柄：push 前先剪掉已完成的（同 server.rs `push_handle`，评审同源纪律——
    /// `handles` 否则只增不减，长驻的 outbox 每轮派发给每个在飞行都 spawn 一个任务）。
    fn push_handle(&self, h: JoinHandle<()>) {
        let mut g = self.handles.lock().unwrap();
        g.retain(|x| !x.is_finished());
        g.push(h);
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
        self.pending_hosts.lock().unwrap().insert(hostname.to_string());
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
        let hosts: Vec<String> = self.pending_hosts.lock().unwrap().drain().collect();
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
        if !self.inflight.lock().unwrap().insert(key) {
            return false; // 已在飞：不重复派发
        }
        let s = self.clone();
        let h = tokio::spawn(async move { s.run_transfer(row, permit).await });
        self.push_handle(h);
        true
    }

    async fn run_transfer(self: Arc<Self>, row: OutRow, permit: OwnedSemaphorePermit) {
        let out = self.execute(&row).await;
        drop(permit);
        self.finish(&row, out).await;
        // 在 finish 落库**之后**再摘掉在飞标记：反过来会留出一个窗口——行在 DB 里仍是
        // sending（next_retry_at=0，被 due 查询当作崩溃恢复捞回），并发冲刷就能在同一行
        // 上派第二条传输，绕开退避把 inflight 闸劈腿。finish 写完行要么终态、要么带
        // 未来退避时刻，此后重新派发都无害。
        self.inflight.lock().unwrap().remove(&(row.id.clone(), row.target_hostname.clone()));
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
            let mut last = self.last_progress.lock().unwrap();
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
        });
    }

    async fn finish(self: &Arc<Self>, row: &OutRow, out: Exec) {
        let id = row.id.as_str();
        let target = row.target_hostname.as_str();
        match out {
            Exec::Delivered { bytes } => {
                let _ = self
                    .store
                    .outbox_set_state(id, target, OutState::Delivered, None, Some(now_ms()))
                    .await;
                self.publish(id, target, OutState::Delivered, None, row.attempts, Some(bytes));
            }
            Exec::Failed(token) => {
                let _ = self
                    .store
                    .outbox_set_state(id, target, OutState::Failed, Some(token.as_str()), None)
                    .await;
                self.publish(id, target, OutState::Failed, Some(token), row.attempts, None);
            }
            Exec::Retry(token) => {
                let attempts = row.attempts + 1;
                let next = now_ms() + backoff_ms(attempts);
                // 顺序不可颠倒（裁决 6）：先 bump（写 attempts/next_retry_at/queued），
                // 再 set_state 补 token——bump 语句不含 error_token 列，而 set_state 的
                // next_retry_at 只在 state='sending' 时清零，queued 不会抹掉刚写好的退避时刻。
                if let Err(e) = self.store.outbox_bump_attempts(id, target, next).await {
                    tracing::warn!("outbox bump {id}/{target}: {e}");
                    return;
                }
                let _ = self
                    .store
                    .outbox_set_state(id, target, OutState::Queued, Some(token.as_str()), None)
                    .await;
                self.last_progress.lock().unwrap().remove(&(id.to_string(), target.to_string()));
                self.publish(id, target, OutState::Queued, Some(token), attempts, None);
            }
        }
    }

    fn publish(
        &self,
        id: &str,
        target: &str,
        state: OutState,
        token: Option<ShareToken>,
        attempts: i64,
        sent: Option<u64>,
    ) {
        let _ = self.events.send(StateEvent {
            id: id.to_string(),
            target: target.to_string(),
            state,
            error_token: token,
            attempts,
            sent,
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
