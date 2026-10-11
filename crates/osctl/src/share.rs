//! osctl 分享面装配：`serve --share` 的 ShareServer/Outbox 生命周期 + `send`/`inbox` 的契约行。
//!
//! **常驻 serve 是唯一拨号者**：`osctl send` / `osctl inbox`（Task 11）只是同一份
//! `data.sqlite` 的 SQLite 客户端——入队后由本进程 outbox 的 1s 冲刷环派发。
//! 依据：Task 3 把连接池钉在 WAL + busy_timeout=5000 + max_connections(4)，
//! 「DB 即队列」正是这套设置许可的形态；另开本地 RPC 口只会新增端口段、鉴权面与
//! P4 泄露面。Plan B 的 app 进程内直接 `Outbox::enqueue`，与本裁决同构。
//!
//! 契约行（stdout，与 M1 的 EVENT/STATE 同族：机器可读、除末列外字段无空格、None 打 `-`）：
//! - `SHARE ready port=7443`：**bind 确认成功**后才打（`ShareServer::wait_ready`）。
//! - `STORE recovered`：旧记录库损坏已重命名重建、blobs 保留（spec §5.3 的 headless 表达）。
//! - `RECV <seq> <id> <kind> <from_hostname> <size> <name|->`：新收件条目，文件名放末列。
//! - `OUT <id> <target> <state> <attempts> <token|-> <sent|->`：outbox 逐设备状态（G6 真相）。
//!   `state=sending` 的进度行 ≤10Hz（`PROGRESS_MIN_INTERVAL`），脚本只 grep 终态行。
//! - `QUEUED <id> <kind> <t1,t2,…>`：已写入 outbox（serve 负责派发）
//! - `RESULT <id> <target> <state> <attempts> <token|-> <sent|->`：`send --wait` 的逐设备终态回读
//! - `INBOX ID KIND FROM SIZE RECEIVED_AT READ NAME` 表头 + `INBOX <id> …` 行；`BLOB <id> <绝对路径>`
//! 失败一律 stderr 一行中文（`user_copy` 单源文案表）；P4：绝不透传上游原文。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use osnet::control::LocalInfo;
use osnet::roster::{RosterConfig, RosterSync};
use osnet::transport::TcpTransport;
use osnet::Osnet;
use osshare::client::Job;
use osshare::client::ShareClient;
use osshare::config::SavedConfig;
use osshare::error::user_copy;
use osshare::outbox::Target;
use osshare::outbox::{Outbox, PeerResolver, RosterResolver, StateEvent};
use osshare::server::{InboxNew, ShareServer};
use osshare::store::{InboxRow, OutRow, OutState, Opened, Store};
use osshare::wire::Timeouts;
use osshare_proto::{ShareToken, SHARE_PORT};
use tokio::task::JoinHandle;

/// bind 确认上限：数据面就绪后 create_listener 是本地动作，10s 拿不到就是真失败。
const WAIT_BIND: Duration = Duration::from_secs(10);
/// 孤儿 tmp / 过期 delivered 行的巡检周期（spec §5.3；语义单测在 Task 3，这里只是长跑期间也要收）。
const PRUNE_INTERVAL: Duration = Duration::from_secs(3600);

/// 分享面活体。`outbox`/两个接收器公开给 `run::cmd_serve` 的 select 环用。
pub struct SharePlane {
    server: Arc<ShareServer>,
    pub outbox: Arc<Outbox>,
    /// Task 3 `Store::open` 的恢复事实：true → 打一条 `STORE recovered`。
    pub recovered: bool,
    pub inbox_rx: tokio::sync::broadcast::Receiver<InboxNew>,
    pub out_rx: tokio::sync::broadcast::Receiver<StateEvent>,
    prune: JoinHandle<()>,
}

impl SharePlane {
    /// 挂在**已起好的** Osnet 上：不新建数据面，只借 `osnet.transport`（Task 8 出口）。
    /// 顺序即语义：Store::open → ShareServer bind 确认 → Outbox 冲刷环 → 调用方才可打 `SHARE ready`。
    pub async fn attach(
        osnet: &Arc<Osnet>,
        cfg: &SavedConfig,
        dir: &Path,
    ) -> Result<Self, String> {
        let Opened { store, recovered } =
            Store::open(dir).await.map_err(|e| user_copy(e.token).to_string())?;
        // 订正：`Store::open` 返回的是 `Opened { store: Store }`（Store 不实现 Clone），
        // 而 ShareServer/Outbox 都收 `Arc<Store>`——brief 的 `store.clone()` 无从推导，
        // 这里补上唯一的装箱点。
        let store = Arc::new(store);
        let to = Timeouts::from_env();
        let server =
            ShareServer::start_with(osnet.transport.clone(), store.clone(), SHARE_PORT, to);
        if !server.wait_ready(WAIT_BIND).await {
            server.stop();
            return Err(format!("分享端口 {SHARE_PORT} 未能就绪（数据面未起或端口被占），请稍后重试"));
        }
        let client = Arc::new(ShareClient::new(
            osnet.transport.clone(),
            LocalInfo {
                hostname: cfg.hostname.clone(),
                display_name: cfg.display_name.clone(),
            },
            to,
        ));
        let resolver: Arc<dyn PeerResolver> =
            Arc::new(RosterResolver::new(osnet.roster.clone()));
        let outbox = Outbox::new(store, client, resolver, cfg.hostname.clone());
        outbox.start();
        let inbox_rx = server.subscribe();
        let out_rx = outbox.subscribe();
        let prune = spawn_prune(outbox.clone());
        Ok(Self { server, outbox, recovered, inbox_rx, out_rx, prune })
    }

    /// 收尾次序：**outbox → server → prune**，之后调用方才允许停 osnet。
    /// 前两者持 `Arc<dyn Transport>` 指向 osnet 实例——先拆数据面会让在飞任务
    /// 对着已销毁的实例刷错误；prune 只读库，abort 无副作用。
    pub fn stop(self) {
        self.outbox.stop();
        self.server.stop();
        self.prune.abort();
    }
}

fn spawn_prune(outbox: Arc<Outbox>) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            // osctl 无 tracing subscriber（spec §9），失败只能吞：它不影响任何契约行。
            let _ = outbox.prune().await;
            tokio::time::sleep(PRUNE_INTERVAL).await;
        }
    })
}

/// `send` 等名单加载的上限。Task 8 卫生包 item 1 给 `RosterSync` 加了 `min_interval`
/// 节流（默认 5s），所以这条等待不会放大 intro-svc 请求。
const ROSTER_WAIT: Duration = Duration::from_secs(5);
/// 终态回读轮询间隔：够快（G2 断言秒级），够懒（不刷 SQLite 读锁）。
const SEND_POLL: Duration = Duration::from_millis(500);

pub fn send_target(arg: &str) -> Target {
    if arg.eq_ignore_ascii_case("all") {
        Target::All
    } else {
        Target::One(arg.to_string())
    }
}

/// `--text` 与 `<path>` 二选一（互斥与皆空都是用户面错误，不进 osshare）。
pub async fn pick_job(text: Option<String>, path: Option<String>) -> Result<Job, String> {
    match (text, path) {
        (Some(body), None) => Ok(Job::text(body)),
        (None, Some(p)) => {
            let j = Job::file(Path::new(&p))
                .await
                .map_err(|e| user_copy(e.token).to_string())?;
            Ok(j)
        }
        _ => Err("请只给一个来源：--text <内容> 或 <path> 文件（二选一）".to_string()),
    }
}

/// 每一行都到 delivered/failed 才算「发完了」。空集为假——单设备圈子发 all 不该被当成成功。
pub fn all_terminal(rows: &[OutRow]) -> bool {
    !rows.is_empty()
        && rows.iter().all(|r| {
            matches!(OutState::parse(&r.state), Some(OutState::Delivered) | Some(OutState::Failed))
        })
}

/// 队列生产者：展开/序列化/落行全在 `Outbox::enqueue`（Task 7），本进程不派发。
/// 因此 `Outbox::start()` **永不调用**，`ShareClient` 里的 `TcpTransport` 永不拨号——
/// 它是字段完备的占位（osnet 的裸 TCP 实现，可拨任意地址，但本进程不触发；不触 easytier），
/// 不是第二条发送路径。
pub async fn cmd_send(
    cfg: &SavedConfig,
    dir: &Path,
    target: String,
    text: Option<String>,
    path: Option<String>,
    wait: u64,
) -> Result<(), String> {
    let job = pick_job(text, path).await?;

    // 名单：只为「展开 all」与「校验具名设备」，读的是 intro-svc roster。
    let roster = RosterSync::new(RosterConfig {
        intro_url: cfg.intro_url.trim_end_matches('/').to_string(),
        network_name: cfg.network_name.clone(),
        device_token: cfg.device_token.clone(),
    });
    let roster_task = roster.clone().spawn(); // spawn 首轮立即拉一次
    let mut loaded = false;
    let deadline = tokio::time::Instant::now() + ROSTER_WAIT;
    while tokio::time::Instant::now() < deadline {
        if !roster.devices().is_empty() {
            loaded = true;
            break;
        }
        tokio::time::sleep(SEND_POLL).await;
    }
    if !loaded {
        roster_task.abort();
        return Err("设备名单拉取失败（intro 服务无响应）".to_string());
    }

    let Opened { store, .. } = Store::open(dir).await.map_err(|e| user_copy(e.token).to_string())?;
    // 订正（同 SharePlane::attach）：Store 不实现 Clone，Outbox 收 Arc<Store>——唯一装箱点。
    let store = Arc::new(store);
    let local = LocalInfo { hostname: cfg.hostname.clone(), display_name: cfg.display_name.clone() };
    let client = Arc::new(ShareClient::new(Arc::new(TcpTransport::new()), local, Timeouts::from_env()));
    let resolver: Arc<dyn PeerResolver> = Arc::new(RosterResolver::new(roster.clone()));
    // 订正（brief 原形把 resolver 移动进 Outbox::new 后又在其下调 hosts()，E0382）：
    // Arc 在此处克隆交接所有权，下面的 all-校验仍用原句柄。
    let outbox = Outbox::new(store.clone(), client, resolver.clone(), cfg.hostname.clone());

    // 单设备圈子的 `all`：enqueue 会折叠成 UnknownPeer，文案表里那句是「设备不在圈子里」，
    // 与事实不符（事实是「除了自己没别人」）。CLI 面先把这个事实说清楚。
    if matches!(send_target(&target), Target::All) {
        let peers: Vec<String> = resolver
            .hosts()
            .into_iter()
            .filter(|h| h != &cfg.hostname)
            .collect();
        if peers.is_empty() {
            roster_task.abort();
            return Err("圈子里暂无其他设备，请确认对方已入网后重试".to_string());
        }
    }

    let hosts = outbox
        .enqueue(&job, &send_target(&target))
        .await
        .map_err(|e| user_copy(e.token).to_string())?;
    println!("{}", queued_line(job.id(), job.kind(), &hosts));
    if wait == 0 {
        // 只入队：G5「目标离线→排队」的证据就是这一条 + 之后 serve 的 OUT 行。
        roster_task.abort();
        return Ok(());
    }

    let limit = Duration::from_secs(wait);
    let started = std::time::Instant::now();
    let rows: Vec<OutRow> = loop {
        let mut latest = Vec::with_capacity(hosts.len());
        for h in &hosts {
            let row = store
                .outbox_get(job.id(), h)
                .await
                .map_err(|e| user_copy(e.token).to_string())?;
            // 行读不回来只有一种可能（限在本命令的 `--wait` 上限内，远短于 30 天）：
            // serve 的 30 天 delivered 回收正好夹在中间。
            // 那是真异常，但绝不是「上游错误」——P4 口径给本地结论，不给 HTTP/驱动原文。
            let row = row.ok_or_else(|| "分享记录读取失败，请稍后重试".to_string())?;
            latest.push(row);
        }
        if all_terminal(&latest) || started.elapsed() >= limit {
            break latest;
        }
        tokio::time::sleep(SEND_POLL).await;
    };
    for r in &rows {
        println!("{}", result_line(r));
    }
    roster_task.abort();

    let failed: Vec<&OutRow> = rows
        .iter()
        .filter(|r| OutState::parse(&r.state) == Some(OutState::Failed))
        .collect();
    if !failed.is_empty() {
        // stdout 已给出逐设备真相（RESULT 行），stderr 只给人话结论。
        let token = failed[0]
            .error_token
            .as_deref()
            .and_then(ShareToken::parse)
            .unwrap_or(ShareToken::StorageIo);
        return Err(user_copy(token).to_string());
    }
    if rows.iter().any(|r| OutState::parse(&r.state) != Some(OutState::Delivered)) {
        return Err(format!(
            "{}s 内未全部送达（对方可能仍离线，serve 会按退避自动补达）",
            limit.as_secs()
        ));
    }
    Ok(())
}

/// 本机收件箱读：不组网、不碰 intro-svc（G1 断言因此可在接收端离线时读）。
pub async fn cmd_inbox(
    dir: &Path,
    peer: Option<String>,
    limit: u32,
    offset: u32,
    get_path: Option<String>,
) -> Result<(), String> {
    let Opened { store, .. } = Store::open(dir).await.map_err(|e| user_copy(e.token).to_string())?;
    if let Some(id) = get_path {
        let row = store
            .inbox_get(&id)
            .await
            .map_err(|e| user_copy(e.token).to_string())?
            .ok_or_else(|| format!("收件箱里没有条目 {id}"))?;
        let blob = row
            .blob_path
            .ok_or_else(|| "该条目是文本，没有附件文件".to_string())?;
        println!("{}", blob_line(&id, Path::new(&blob)));
        return Ok(());
    }
    let rows = store
        .inbox_list(peer.as_deref(), limit, offset)
        .await
        .map_err(|e| user_copy(e.token).to_string())?;
    println!("{}", inbox_header_line());
    for r in &rows {
        println!("{}", inbox_row_line(r));
    }
    Ok(())
}

pub fn queued_line(id: &str, kind: &str, targets: &[String]) -> String {
    format!("QUEUED {id} {kind} {}", targets.join(","))
}

/// RESULT 与 serve 的 OUT 行同尾（`<state> <attempts> <token|-> <sent|->`），
/// 差别只在首列关键字：`OUT` 是事件流，`RESULT` 是一次性回读。脚本两者都按列 grep。
/// `sent` 列取 `total_size`——`delivered` 行等价于「全部字节已确认」（Task 7 送达即全量校验通过），
/// 非送达行没有意义，打 `-`。
pub fn result_line(r: &OutRow) -> String {
    let delivered = OutState::parse(&r.state) == Some(OutState::Delivered);
    let sent = if delivered { r.total_size.to_string() } else { "-".to_string() };
    let token = r.error_token.as_deref().unwrap_or("-");
    format!(
        "RESULT {} {} {} {} {token} {sent}",
        r.id, r.target_hostname, r.state, r.attempts
    )
}

pub fn inbox_header_line() -> &'static str {
    "INBOX ID KIND FROM SIZE RECEIVED_AT READ NAME"
}

pub fn inbox_row_line(r: &InboxRow) -> String {
    format!(
        "INBOX {} {} {} {} {} {} {}",
        r.id,
        r.kind,
        r.from_hostname,
        r.size,
        r.received_at,
        r.read,
        blob_name(r.blob_path.as_ref())
    )
}

pub fn blob_line(id: &str, path: &Path) -> String {
    format!("BLOB {id} {}", path.display())
}

// ---- 契约行格式化（单测钉格式，与 run.rs 的 event_line/state_line 同风格）----

pub fn share_ready_line(port: u16) -> String {
    format!("SHARE ready port={port}")
}

pub fn store_recovered_line() -> &'static str {
    "STORE recovered"
}

/// 收件条目的可显示名：文件取 blob 的 file_name，文本/未知无 blob → `-`。
fn blob_name(blob_path: Option<&String>) -> String {
    blob_path
        .map(|p| {
            Path::new(p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "-".to_string())
        })
        .unwrap_or_else(|| "-".to_string())
}

pub fn recv_line(seq: u64, n: &InboxNew) -> String {
    format!(
        "RECV {seq} {} {} {} {} {}",
        n.id,
        n.kind,
        n.from_hostname,
        n.size,
        blob_name(n.blob_path.as_ref())
    )
}

pub fn out_line(e: &StateEvent) -> String {
    let token = e.error_token.map(|t| t.as_str()).unwrap_or("-");
    let sent = e
        .sent
        .map(|v| v.to_string())
        .unwrap_or_else(|| "-".to_string());
    format!(
        "OUT {} {} {} {} {token} {sent}",
        e.id,
        e.target,
        e.state.as_str(),
        e.attempts
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use osshare::outbox::StateEvent;
    use osshare::server::InboxNew;
    use osshare::store::OutState;
    use osshare_proto::ShareToken;

    const ID: &str = "019833dc-7f0f-7ce2-9d3a-1f2b3c4d5e6f";

    #[test]
    fn share_and_store_lines_match_contract() {
        assert_eq!(share_ready_line(SHARE_PORT), "SHARE ready port=7443");
        assert_eq!(store_recovered_line(), "STORE recovered");
    }

    /// RECV：文件名放末列（名字可以含空格，前六列恒无空格 → 脚本按列 grep）。
    #[test]
    fn recv_line_puts_name_last_and_dash_for_text() {
        let text = InboxNew {
            id: ID.into(),
            kind: "text".into(),
            from_hostname: "dev-2".into(),
            from_display: "Studio".into(),
            size: 13,
            blob_path: None,
        };
        assert_eq!(recv_line(1, &text), format!("RECV 1 {ID} text dev-2 13 -"));
        let file = InboxNew {
            kind: "file".into(),
            size: 4_194_304,
            blob_path: Some("/Users/x/oschat/blobs/0198/photo.png".into()),
            ..text
        };
        assert_eq!(recv_line(2, &file), format!("RECV 2 {ID} file dev-2 4194304 photo.png"));
    }

    /// OUT：None 一律打 `-`；P4——只有 kebab token，绝不出现上游原文。
    #[test]
    fn out_line_dash_and_token_shapes() {
        let delivered = StateEvent {
            id: ID.into(),
            target: "dev-2".into(),
            state: OutState::Delivered,
            error_token: None,
            attempts: 0,
            sent: Some(4096),
        };
        assert_eq!(
            out_line(&delivered),
            format!("OUT {ID} dev-2 delivered 0 - 4096")
        );
        let failed = StateEvent {
            state: OutState::Failed,
            error_token: Some(ShareToken::Checksum),
            attempts: 2,
            sent: None,
            ..delivered.clone()
        };
        assert_eq!(out_line(&failed), format!("OUT {ID} dev-2 failed 2 checksum -"));
        let queued = StateEvent {
            state: OutState::Queued,
            error_token: Some(ShareToken::NoOverlayRoute),
            attempts: 1,
            ..failed.clone()
        };
        assert_eq!(out_line(&queued), format!("OUT {ID} dev-2 queued 1 no-overlay-route -"));
        // 进度行（state=sending）：attempts=0、token=-、sent=Some(n)——脚本只 grep 终态行。
        let sending = StateEvent { state: OutState::Sending, error_token: None, attempts: 0, sent: Some(131_072), ..queued };
        assert_eq!(out_line(&sending), format!("OUT {ID} dev-2 sending 0 - 131072"));
    }

    /// 架构裁决的机器可读面：serve 是唯一拨号者 ⇒ osnet 的 transport 与 osnet 的 CTRL_PORT
    /// 不许出现在契约行里；分享面端口只有一个数字来源。
    #[test]
    fn share_plane_port_is_single_sourced() {
        assert_eq!(SHARE_PORT, 7443);
        assert_ne!(SHARE_PORT, osnet::CTRL_PORT);
    }

    use osshare::outbox::Target;
    use osshare::store::InboxRow;
    use osshare::store::now_ms;

    fn out_row(target: &str, state: &str, token: Option<&str>, attempts: i64) -> osshare::store::OutRow {
        osshare::store::OutRow {
            id: ID.into(),
            target_hostname: target.into(),
            kind: "file".into(),
            meta_json: "{}".into(),
            blob_path: None,
            total_size: 4096,
            state: state.into(),
            error_token: token.map(str::to_string),
            attempts,
            next_retry_at: 0,
            sent_at: None,
        }
    }

    #[test]
    fn send_target_maps_all_and_named_host() {
        assert_eq!(send_target("all"), Target::All);
        assert_eq!(send_target("ALL"), Target::All, "大小写不敏感：手滑不该变成错误");
        assert_eq!(send_target("dev-2"), Target::One("dev-2".into()));
    }

    /// --text 与 <path> 二选一，是 P0 零配置面唯一的输入歧义点。
    #[tokio::test]
    async fn pick_job_requires_exactly_one_source() {
        let j = pick_job(Some("hello m2".into()), None).await.unwrap();
        assert_eq!(j.kind(), "text");
        assert_eq!(j.total_size(), 8);
        for (t, p) in [(None, None), (Some("x".into()), Some("/tmp/a".into()))] {
            let e = pick_job(t, p).await.unwrap_err();
            assert!(e.starts_with("请只给一个来源"), "{e}");
        }
    }

    #[test]
    fn queued_and_result_lines_match_contract() {
        assert_eq!(queued_line(ID, "text", &["dev-2".into(), "dev-3".into()]),
            format!("QUEUED {ID} text dev-2,dev-3"));
        // 送达行的 sent = total_size（delivered 的定义就是全量校验通过，Task 5/6 已钉）。
        assert_eq!(result_line(&out_row("dev-2", "delivered", None, 0)),
            format!("RESULT {ID} dev-2 delivered 0 - 4096"));
        // 非送达行没有「已交字节」真相（库里只有 sent_at，无进度列）→ 恒打 `-`，绝不猜。
        assert_eq!(result_line(&out_row("dev-3", "failed", Some("checksum"), 2)),
            format!("RESULT {ID} dev-3 failed 2 checksum -"));
        assert_eq!(result_line(&out_row("dev-3", "queued", Some("no-overlay-route"), 1)),
            format!("RESULT {ID} dev-3 queued 1 no-overlay-route -"));
    }

    #[test]
    fn inbox_and_blob_lines_match_contract() {
        assert_eq!(inbox_header_line(),
            "INBOX ID KIND FROM SIZE RECEIVED_AT READ NAME");
        let row = InboxRow {
            id: ID.into(), kind: "file".into(), from_hostname: "dev-1".into(),
            from_display: "MBA".into(), meta_json: "{}".into(),
            blob_path: Some("/Users/x/oschat/blobs/0198/photo.png".into()),
            size: 4_194_304, received_at: 1_728_600_000_000, read: false, deleted: false,
        };
        assert_eq!(inbox_row_line(&row),
            format!("INBOX {ID} file dev-1 4194304 1728600000000 false photo.png"));
        assert_eq!(blob_line(ID, Path::new("/Users/x/oschat/blobs/0198/photo.png")),
            format!("BLOB {ID} /Users/x/oschat/blobs/0198/photo.png"));
        let text = InboxRow { kind: "text".into(), size: 13, blob_path: None, ..row };
        assert_eq!(inbox_row_line(&text),
            format!("INBOX {ID} text dev-1 13 1728600000000 false -"));
        assert!(now_ms() > 1_700_000_000_000, "received_at 口径是 epoch 毫秒");
    }

    /// vacuous 陷阱（Task 9 同族）：空行集不许判「全部终态」，否则 send 会当成功返回。
    #[test]
    fn all_terminal_needs_every_row_and_is_false_when_empty() {
        assert!(!all_terminal(&[]));
        assert!(!all_terminal(&[out_row("dev-2", "delivered", None, 0), out_row("dev-3", "queued", Some("no-overlay-route"), 1)]));
        assert!(all_terminal(&[out_row("dev-2", "delivered", None, 0), out_row("dev-3", "failed", Some("checksum"), 2)]));
        assert!(!all_terminal(&[out_row("dev-2", "sending", None, 0)]));
    }
}
