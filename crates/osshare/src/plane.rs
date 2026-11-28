//! osshare::plane —— 数据面 + 分享面的装配与收尾（两个宿主共用）。
//!
//! Plan B Task 3 上移自 `crates/osctl/src/{run,share}.rs`。理由与 `SavedConfig`（Plan A Task 2）、
//! `onboard`（Plan B Task 1）上移同源：app 与 osctl 的装配语义必须逐字节相同，而 bin 模块不是库。
//!
//! 三条不变式（改这个文件前先读完）：
//! 1. **只有一个 Arc<Store>**：`Store::open` 的「损坏即重命名重建」在一个目录上只该执行一次。
//!    `SharePlane::store` 是公开的，宿主拿它读库，绝不自己再 open。M5 的注入路径
//!    （`attach_with_store`）是同一不变式的另一面：宿主先开、plane 只收 Arc，绝不再开。
//! 2. **bind 确认先于就绪宣告**：`wait_ready(WAIT_BIND)` 为真才返回 Ok；调用方（osctl 打 `SHARE ready`、
//!    app 置 `ready=true`）依赖这个次序。反例见 Plan A Task 10 注意 1。
//! 3. **收尾次序 outbox → server → prune**：三者都持 `Arc<dyn Transport>` 指向 osnet 的 easytier 实例，
//!    先拆数据面会让在飞任务对着已销毁实例刷错误。调换次序 = Plan A Task 13 的 pgrep 核验变红。
//!
//! `attach_with` / `attach_with_store_transport` 是 `attach` / `attach_with_store` 的可测缝：
//! transport/resolver/port 注入后，装配语义不依赖 easytier 也能验。

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use osnet::control::{HeartbeatConfig, LocalInfo};
use osnet::transport::Transport;
use osnet::{Osnet, OsnetConfig, OsnetError, RosterConfig};
use osshare_proto::SHARE_PORT;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::client::ShareClient;
use crate::config::SavedConfig;
use crate::error::user_copy;
use crate::outbox::{Outbox, PeerResolver, RosterResolver, StateEvent};
use crate::server::{InboxNew, ShareServer};
use crate::store::{Opened, Store};
use crate::wire::Timeouts;

/// bind 确认上限：数据面就绪后 create_listener 是本地动作，10s 拿不到就是真失败。
const WAIT_BIND: Duration = Duration::from_secs(10);
/// 孤儿 tmp / 过期 delivered 行的巡检周期（spec §5.3；语义单测在 Plan A Task 3，这里只是长跑也要收）。
const PRUNE_INTERVAL: Duration = Duration::from_secs(3600);

/// intro-svc 存裸 IP（`10.77.0.3`）；easytier 要 CIDR（`10.77.0.3/24`）。已带掩码的原样通过。
pub fn normalize_ipv4(raw: &str) -> String {
    if raw.contains('/') {
        raw.to_string()
    } else {
        format!("{raw}/24")
    }
}

/// OsnetError → 用户文案（P4：表驱动、绝不透传上游原文；与 onboard 的 friendly_error 同风格）。
pub fn friendly_osnet(e: &OsnetError, hostname: &str) -> String {
    match e {
        OsnetError::Unreachable(_) => {
            format!("设备 {hostname} 当前不可达（离线或组网未就绪），请稍后重试")
        }
        OsnetError::Timeout(_) => format!("设备 {hostname} 控制链路无响应（超时）"),
        OsnetError::Handshake(_) => {
            format!("设备 {hostname} 控制握手失败，请确认双方 osctl serve 都在运行")
        }
        OsnetError::Config(_) => "网络实例启动失败，请检查本机配置与网络后重试".to_string(),
    }
}

/// 一份 SavedConfig 派生出三样东西（osnet 配置 / roster 配置 / 本地身份）。
/// 拆成纯函数的理由：这三样里的每个决定（CIDR、hub 不监听、instance_name 带 pid、尾斜杠剪除）
/// 都该能在 1ms 的单测里钉住，而不是靠起真实例。
pub struct NetParts {
    pub cfg: OsnetConfig,
    pub roster: RosterConfig,
    pub local: LocalInfo,
}

pub fn net_parts(store: &SavedConfig) -> NetParts {
    let intro_url = store.intro_url.trim_end_matches('/').to_string();
    let cfg = OsnetConfig {
        network_name: store.network_name.clone(),
        network_secret: store.secret.clone(),
        hostname: store.hostname.clone(),
        display_name: store.display_name.clone(),
        // 同机多实例并存（M0 已证允许，虚IP 各自不同）：hostname-pid 是唯一可行的命名。
        instance_name: format!("{}-{}", store.hostname, std::process::id()),
        virtual_ipv4: normalize_ipv4(&store.virtual_ipv4),
        peer_uris: store.bootstrap_peers.clone(),
        // hub 拓扑（hub-preflight R2）：本机不监听物理口，一律经 hub 中转。
        physical_listener: None,
        intro_url: intro_url.clone(),
        device_token: store.device_token.clone(),
    };
    let roster = RosterConfig {
        intro_url,
        network_name: store.network_name.clone(),
        device_token: store.device_token.clone(),
        device_uid: String::new(),
    };
    NetParts { cfg, roster, local: share_local_info(store) }
}

/// 分享面用的本地身份（与 osnet 控制面的 Hello 同源）。
pub fn share_local_info(store: &SavedConfig) -> LocalInfo {
    LocalInfo { hostname: store.hostname.clone(), display_name: store.display_name.clone() }
}

/// 组装并拉起 Osnet（hub 拓扑）。错误原样返回 `OsnetError`：映射文案由调用方负责
/// （osctl 走 `friendly_osnet`，app 的 IPC error 也走它——不要在这里提前 String 化，
/// `stop_osnet` 那条路径还要拿它做判断）。
pub async fn start_osnet(store: &SavedConfig, hb: HeartbeatConfig) -> Result<Arc<Osnet>, OsnetError> {
    start_osnet_with_uid(store, hb, "").await
}

/// 同 `start_osnet`，但把本机设备唯一码带进 roster（seen 回填 / 跨平面合并用）。
pub async fn start_osnet_with_uid(
    store: &SavedConfig,
    hb: HeartbeatConfig,
    uid: &str,
) -> Result<Arc<Osnet>, OsnetError> {
    let mut p = net_parts(store);
    if !uid.is_empty() {
        p.roster.device_uid = uid.to_string();
    }
    Osnet::start(p.cfg, p.roster, p.local, hb).await
}

/// 裁决 5：每条退出路径显式 stop（否则 ControlEngine 常驻任务持 Arc<ControlEngine>，
/// 进程带着活任务体面不了）。`Osnet::stop(self)` 按值收，需先取回 Arc 内体。
pub async fn stop_osnet(osnet: Arc<Osnet>) -> Result<(), OsnetError> {
    match Arc::try_unwrap(osnet) {
        Ok(o) => o.stop().await,
        Err(arc) => {
            // 理论不可达（宿主纪律：Arc<Osnet> 只住在状态里，泵任务一律 clone engine/roster/transport）。
            // 兜底至少停引擎任务——inst 会随最后一个 Arc 析构。
            arc.engine.stop();
            Ok(())
        }
    }
}

/// 分享面活体。`store`/`outbox`/两个接收器公开给宿主：osctl 的 select 环与 app 的事件泵同用这些句柄。
pub struct SharePlane {
    server: Arc<ShareServer>,
    /// 单源库句柄（不变式 1）：app 的 inbox/outbox 命令一律走它，绝不第二次 `Store::open`。
    pub store: Arc<Store>,
    pub outbox: Arc<Outbox>,
    /// Plan A Task 3 `Store::open` 的恢复事实：true → osctl 打 `STORE recovered`。
    /// app 不走这条——它用 `attach_with_store`，此字段恒 false，恢复事实由宿主自己的开库点报（M5 Task 1）。
    pub recovered: bool,
    pub inbox_rx: broadcast::Receiver<InboxNew>,
    pub out_rx: broadcast::Receiver<StateEvent>,
    prune: JoinHandle<()>,
}

/// `Debug` 手写而非 derive：内部句柄（server/store/outbox）都不实现 Debug，
/// 且 P4 口径不许错误路径打印内部结构——只暴露恢复事实，其余一律 `..`。
impl std::fmt::Debug for SharePlane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharePlane")
            .field("recovered", &self.recovered)
            .finish_non_exhaustive()
    }
}

impl SharePlane {
    /// 挂在**已起好的** Osnet 上：不新建数据面，只借 `osnet.transport`（Plan A Task 8 出口）。
    /// 自己开库并把恢复事实带在身上——osctl 路径用这条；app 走 `attach_with_store`。
    pub async fn attach(osnet: &Arc<Osnet>, cfg: &SavedConfig, dir: &Path) -> Result<Self, String> {
        let Opened { store, recovered } =
            Store::open(dir).await.map_err(|e| user_copy(e.token).to_string())?;
        Self::attach_opened(osnet, cfg, Arc::new(store), recovered).await
    }

    /// Store 由宿主先开（M5：app 启动即持库，LAN pending 落收件箱不依赖已入圈）。
    /// **恢复事实归宿主的打开点**，这里的 `plane.recovered` 恒 false。
    pub async fn attach_with_store(
        osnet: &Arc<Osnet>,
        cfg: &SavedConfig,
        store: Arc<Store>,
    ) -> Result<Self, String> {
        Self::attach_opened(osnet, cfg, store, false).await
    }

    async fn attach_opened(
        osnet: &Arc<Osnet>,
        cfg: &SavedConfig,
        store: Arc<Store>,
        recovered: bool,
    ) -> Result<Self, String> {
        let resolver: Arc<dyn PeerResolver> = Arc::new(RosterResolver::new(osnet.roster.clone()));
        Self::attach_inner(
            osnet.transport.clone(),
            resolver,
            share_local_info(cfg),
            store,
            recovered,
            SHARE_PORT,
        )
        .await
    }

    /// `attach` 的可测缝：transport/resolver/port 注入，开库动作留在壳里（tests/plane.rs 依赖原签名）。
    pub async fn attach_with(
        transport: Arc<dyn Transport>,
        resolver: Arc<dyn PeerResolver>,
        local: LocalInfo,
        dir: &Path,
        port: u16,
    ) -> Result<Self, String> {
        let Opened { store, recovered } =
            Store::open(dir).await.map_err(|e| user_copy(e.token).to_string())?;
        Self::attach_inner(transport, resolver, local, Arc::new(store), recovered, port).await
    }

    /// `attach_with_store` 的可测缝：注入库恒 recovered=false，与生产壳同语义。
    pub async fn attach_with_store_transport(
        transport: Arc<dyn Transport>,
        resolver: Arc<dyn PeerResolver>,
        local: LocalInfo,
        store: Arc<Store>,
        port: u16,
    ) -> Result<Self, String> {
        Self::attach_inner(transport, resolver, local, store, false, port).await
    }

    /// 装配本体。顺序即语义：ShareServer bind 确认 → Outbox 冲刷环 → 调用方才可宣告就绪。
    /// 不变式 1 由位置保证：**本体绝不开库**，`Store::open` 只存在于上面两个自开壳里。
    async fn attach_inner(
        transport: Arc<dyn Transport>,
        resolver: Arc<dyn PeerResolver>,
        local: LocalInfo,
        store: Arc<Store>,
        recovered: bool,
        port: u16,
    ) -> Result<Self, String> {
        let to = Timeouts::from_env();
        let server = ShareServer::start_with(transport.clone(), store.clone(), port, to);
        if !server.wait_ready(WAIT_BIND).await {
            server.stop();
            return Err(format!("分享端口 {port} 未能就绪（数据面未起或端口被占），请稍后重试"));
        }
        let client = Arc::new(ShareClient::new(transport, local.clone(), to));
        let outbox = Outbox::new(store.clone(), client, resolver, local.hostname.clone());
        outbox.start();
        // 先取接收器/prune 再 move 组装体（Plan A osctl 原形状；struct 字面量按书写序求值，
        // `server` 先进字段再 `server.subscribe()` 是 E0382）。
        let inbox_rx = server.subscribe();
        let out_rx = outbox.subscribe();
        let prune = spawn_prune(outbox.clone());
        Ok(Self { server, store, recovered, inbox_rx, out_rx, prune, outbox })
    }

    /// 收尾次序：**outbox → server → prune**，之后调用方才允许停 osnet（不变式 3）。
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
