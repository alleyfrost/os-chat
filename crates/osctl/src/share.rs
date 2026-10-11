//! osctl 分享面装配：`serve --share` 的 ShareServer/Outbox 生命周期 + 四类契约行。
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
//! 失败一律 stderr 一行中文（`user_copy` 单源文案表）；P4：绝不透传上游原文。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use osnet::control::LocalInfo;
use osnet::Osnet;
use osshare::client::ShareClient;
use osshare::config::SavedConfig;
use osshare::error::user_copy;
use osshare::outbox::{Outbox, PeerResolver, RosterResolver, StateEvent};
use osshare::server::{InboxNew, ShareServer};
// 订正（controller 裁决 2）：本文件生产代码只经 `e.state.as_str()` 用 OutState，
// 顶层不导入该类型（非 test 构建下就是 unused import，零 warning 是全局硬约束）；
// 它只在下方测试模块里导入。
use osshare::store::{Opened, Store};
use osshare::wire::Timeouts;
use osshare_proto::SHARE_PORT;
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
}
