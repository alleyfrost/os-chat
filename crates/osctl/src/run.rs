//! run.rs：Osnet 组装 + serve / peers / ping 三命令。
//!
//! 拓扑分支（Task 2 hub-preflight.md 结论，controller 裁决 R2）：
//! hub 无身份可行，R2 回退**不启用** → `physical_listener = None`，
//! `peer_uris = store.bootstrap_peers`（intro-svc 下发的 hub 物理地址）。
//!
//! 分享面（Task 10）：`serve --share` 在同一个 select 环里挂 ShareServer/Outbox 的接收器。
//! 未挂分享面时两个接收器是 `None`，`recv_or_pending` 让对应分支永不 ready——
//! `tokio::select!` 分支不支持 `#[cfg]`/条件，与 shutdown 信号同一套处理方式。
//!
//! 虚IP归一化（计划文本 bug，controller 裁决）：intro-svc 返回裸 `10.77.0.n`，
//! easytier TOML 的 `ipv4` 需要 CIDR 全文 `10.77.0.n/24` —— 在 with_osnet 补掩码。
//!
//! 一次性观测的主动探测（adaptation）：设计 §4.4 pinger 单向心跳（字典序小者发），
//! 加 roster 轮询 60s 周期——新入网者的对端（如 dev-2 观测 dev-1）在 dev-1 的名单
//! 刷新前不会向 dev-2 发起任何帧，被动等待 `app_online` 最长 60s+，与 brief
//! `peers --wait 30` 的期望冲突。peers/ping 在等待循环里对离线名单项发一次
//! 短超时 `engine.ping`（Pong 回在既有拨出链路上 → touch 判在线 + RTT），
//! 把观测窗口从「等对端名单收敛」折叠进观测本身。常驻 serve 不探测——
//! 名单 60s 内自然收敛，心跳接管。

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use osnet::{
    HeartbeatConfig, LocalInfo, Osnet, OsnetConfig, OsnetError, PeerEvent, PeerState, RosterConfig,
};
use osshare_proto::SHARE_PORT;
use tokio::sync::broadcast::error::RecvError;

use osshare::config::SavedConfig;

use crate::share::{
    out_line, recv_line, share_ready_line, store_recovered_line, SharePlane,
};

/// serve STATE 快照周期（brief 钉死 5s，与 OSNET_HB_TICK_MS 无关）。
const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(5);
/// peers/ping 等待循环的重查间隔。
const OBSERVE_POLL: Duration = Duration::from_millis(250);
/// peers 探测单次 ping 的短超时：够覆盖同机 RTT，不至于拖死等待循环。
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// intro-svc 存裸 IP（`10.77.0.3`）；easytier 要 CIDR（`10.77.0.3/24`）。
/// 已带掩码的原样通过。
pub fn normalize_ipv4(raw: &str) -> String {
    if raw.contains('/') {
        raw.to_string()
    } else {
        format!("{raw}/24")
    }
}

/// OsnetError → 用户文案（P4：表驱动、绝不透传上游原文；与 Task 7 friendly_error 同风格）。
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

/// 组装并拉起 Osnet（hub 拓扑）：store → OsnetConfig + RosterConfig + LocalInfo。
/// instance_name = `{hostname}-{pid}`（同机多实例并存，M0 已证允许，虚IP 各自不同）。
pub async fn with_osnet(store: &SavedConfig, hb: HeartbeatConfig) -> Result<Arc<Osnet>, OsnetError> {
    let intro_url = store.intro_url.trim_end_matches('/').to_string();
    let cfg = OsnetConfig {
        network_name: store.network_name.clone(),
        network_secret: store.secret.clone(),
        hostname: store.hostname.clone(),
        display_name: store.display_name.clone(),
        instance_name: format!("{}-{}", store.hostname, std::process::id()),
        virtual_ipv4: normalize_ipv4(&store.virtual_ipv4),
        peer_uris: store.bootstrap_peers.clone(),
        // hub 拓扑（hub-preflight R2 决策）：本机不监听物理口，一律经 hub 中转。
        physical_listener: None,
        intro_url: intro_url.clone(),
        device_token: store.device_token.clone(),
    };
    let roster_cfg = RosterConfig {
        intro_url,
        network_name: store.network_name.clone(),
        device_token: store.device_token.clone(),
    };
    let local = LocalInfo {
        hostname: store.hostname.clone(),
        display_name: store.display_name.clone(),
    };
    Osnet::start(cfg, roster_cfg, local, hb).await
}

// ---- 契约行格式化（单测钉格式）----

fn event_line(seq: u64, hostname: &str, online: bool) -> String {
    format!(
        "EVENT {seq} {hostname} {}",
        if online { "online" } else { "offline" }
    )
}

fn state_line(p: &PeerState) -> String {
    let status = if p.app_online { "online" } else { "offline" };
    match p.rtt_ms {
        Some(ms) => format!("STATE {} {} {status} rtt={ms}ms", p.hostname, p.display_name),
        None => format!("STATE {} {} {status} rtt=-", p.hostname, p.display_name),
    }
}

/// peers 表格：列钉 HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR，None 打 `-`。
pub const PEERS_HEADER: &str = "HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR";

fn peer_row_line(p: &PeerState) -> String {
    let rtt = p
        .rtt_ms
        .map(|v| v.to_string())
        .unwrap_or_else(|| "-".to_string());
    let err = p.last_error.clone().unwrap_or_else(|| "-".to_string());
    format!(
        "{} {} {} {rtt} {err}",
        p.hostname, p.display_name, p.app_online
    )
}

fn render_table(rows: &[PeerState]) -> String {
    let mut out = String::with_capacity(PEERS_HEADER.len() + rows.len() * 32);
    out.push_str(PEERS_HEADER);
    out.push('\n');
    for r in rows {
        out.push_str(&peer_row_line(r));
        out.push('\n');
    }
    out
}

fn missing_line(missing: &[String]) -> String {
    format!("未全员在线: {}", missing.join(","))
}

/// 裁决 5：每条退出路径显式 stop（否则 ControlEngine 常驻任务持 Arc<ControlEngine>，
/// 进程带着活任务体面不了）。`Osnet::stop(self)` 按值收，需先取回 Arc 内体。
async fn stop_osnet(osnet: Arc<Osnet>) -> Result<(), OsnetError> {
    match Arc::try_unwrap(osnet) {
        Ok(o) => o.stop().await,
        Err(arc) => {
            // 理论不可达（命令路径只持一份 Arc）；兜底至少停引擎任务。
            arc.engine.stop();
            Ok(())
        }
    }
}

// ---- serve ----

/// 前台常驻：事件行 + 5s STATE 快照；SIGTERM/ctrl_c → stop → 干净退出。
/// `share=true` 额外挂分享面：`SHARE ready` + RECV/OUT 契约行 + PeerEvent::Online 冲刷（G5）。
pub async fn cmd_serve(
    store: &SavedConfig,
    hb: HeartbeatConfig,
    dir: &Path,
    share: bool,
) -> Result<(), String> {
    let osnet = with_osnet(store, hb)
        .await
        .map_err(|e| friendly_osnet(&e, &store.hostname))?;
    let mut events = osnet.peer_events();
    let mut ticker = tokio::time::interval(SNAPSHOT_INTERVAL);
    let mut seq = 0u64;
    let mut recv_seq = 0u64;

    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|e| format!("无法监听 SIGTERM: {e}"))?;
    // SIGTERM（unix）与 ctrl_c 双通道 → 同一条 stop 收尾路径。
    let shutdown = async {
        #[cfg(unix)]
        tokio::select! {
            _ = term.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    };
    tokio::pin!(shutdown);

    // 装配顺序即语义：bind 未确认成功就打印 `SHARE ready` 会把「端口没起来」瞒到
    // 第一次真实发送才暴露——那时脚本的断言窗已经错过。
    // （订正：brief 的 `let mut plane` 在本函数里从不原地改写——收尾是 `if let Some(p) = plane`
    // 按值移出——`mut` 即 unused_mut，零 warning 约束下去掉。）
    let plane = match share {
        // osctl 是 `std::process::exit(1)` 的一次性进程：`?` 提前返回不回收已启动的 Osnet/roster
        // 也无可观察后果。此理由不可迁移——Plan B 是长驻进程，attach 失败必须显式 stop 自己起的
        // Osnet 并 abort roster 任务。
        true => Some(SharePlane::attach(&osnet, store, dir).await?),
        false => None,
    };
    if let Some(p) = &plane {
        if p.recovered {
            println!("{}", store_recovered_line());
        }
        println!("{}", share_ready_line(SHARE_PORT));
    }
    let mut inbox_rx = plane.as_ref().map(|p| p.inbox_rx.resubscribe());
    let mut out_rx = plane.as_ref().map(|p| p.out_rx.resubscribe());

    loop {
        tokio::select! {
            ev = events.recv() => match ev {
                Ok(PeerEvent::Online(h)) => {
                    seq += 1;
                    println!("{}", event_line(seq, &h, true));
                    // G5：上线事件直接冲刷该设备的行（不受 next_retry_at 约束）。
                    if let Some(p) = &plane {
                        p.outbox.wake_host(&h);
                        // 二次冲刷（2s 后）：对端的**分享面严格晚于控制面**就绪——
                        // 7442 在 Osnet::start 里 bind，7443 要等 Store::open 之后（本任务 attach 的次序）。
                        // 上线事件由第一份心跳/提示帧触发，完全可能早于对端的 7443；那一冲只会
                        // 拨号失败并按退避记一次 attempts，于是「上线即补达」退化成 30s 后的自然重试，
                        // G5 的 ≤5s 与 Task 13 的 G3/G4 窗口都不成立。这是生产事实（对端 app 冷启动
                        // 就是这个次序），不是测试假象。wake_host 幂等：首冲已送达时这里空转。
                        // 单测面 = Task 9 的 wake 机制用例 + Task 13 的 G5 脚本门；
                        // select 分支本身不做单测（要 fake resolver + 真 Outbox + 时钟，成本远超收益）。
                        let ob = p.outbox.clone();
                        let hh = h.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            ob.wake_host(&hh);
                        });
                    }
                }
                Ok(PeerEvent::Offline(h)) => {
                    seq += 1;
                    println!("{}", event_line(seq, &h, false));
                }
                // RTT 事件不进 stdout 契约行（每 tick 都发，会刷屏）；快照行已带 rtt。
                Ok(PeerEvent::Rtt(..)) => {}
                // 慢消费者丢事件：STATE 快照与 `osctl inbox` 读库兜底，不失明。
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            n = recv_or_pending(&mut inbox_rx) => {
                recv_seq += 1;
                println!("{}", recv_line(recv_seq, &n));
            },
            e = recv_or_pending(&mut out_rx) => {
                println!("{}", out_line(&e));
            },
            _ = ticker.tick() => {
                for p in osnet.peers() {
                    println!("{}", state_line(&p));
                }
            },
            _ = &mut shutdown => break,
        }
    }
    // 裁决 5 + 收尾次序：分享面（outbox→server）先停，再拆 osnet 数据面。
    if let Some(p) = plane {
        p.stop();
    }
    stop_osnet(osnet)
        .await
        .map_err(|e| friendly_osnet(&e, &store.hostname))
}

/// 分享面接收器的 select 占位读法：`None`（未挂分享面）或通道已 Closed → 永不返回，
/// 等价于该分支不存在。Lagged 继续读——丢的是 sending 进度行，终态行仍会被下一条送达。
/// `T: Clone` 是 `broadcast::Receiver::recv` 的既有要求（InboxNew/StateEvent 皆 Clone）。
async fn recv_or_pending<T: Clone>(
    rx: &mut Option<tokio::sync::broadcast::Receiver<T>>,
) -> T {
    loop {
        match rx.as_mut() {
            None => std::future::pending::<()>().await,
            Some(r) => match r.recv().await {
                Ok(v) => return v,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => std::future::pending::<()>().await,
            },
        }
    }
}

// ---- peers ----

/// 一次性观测：临时 Osnet，等名单全员（除 self）app_online 或超时。
/// 表格必出（stdout）；全员在线 exit 0，否则 exit 1 + stderr 差值行。
pub async fn cmd_peers(
    store: &SavedConfig,
    hb: HeartbeatConfig,
    wait: Duration,
) -> Result<(), String> {
    let osnet = with_osnet(store, hb)
        .await
        .map_err(|e| friendly_osnet(&e, &store.hostname))?;
    let outcome = peers_observe(&osnet, &store.hostname, wait).await;
    let stop_err = stop_osnet(osnet)
        .await
        .err()
        .map(|e| friendly_osnet(&e, &store.hostname));
    match outcome {
        Ok(()) => stop_err.map_or(Ok(()), Err),
        Err(msg) => Err(msg),
    }
}

async fn peers_observe(
    osnet: &Arc<Osnet>,
    self_hostname: &str,
    wait: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + wait;
    loop {
        let rows = osnet.peers();
        let devices = osnet.roster.devices();
        // roster 首拉成功前名单为空——"vacuous all-online" 不算数。
        let loaded = !devices.is_empty();
        let others: Vec<&str> = devices
            .iter()
            .map(|d| d.hostname.as_str())
            .filter(|h| *h != self_hostname)
            .collect();
        // 以名单为准逐员核对：rows 缺席（如虚IP非法不可拨号）同样算未上线。
        let online: std::collections::HashSet<&str> = rows
            .iter()
            .filter(|r| r.app_online)
            .map(|r| r.hostname.as_str())
            .collect();
        let missing: Vec<String> = others
            .iter()
            .filter(|h| !online.contains(**h))
            .map(|h| h.to_string())
            .collect();
        if loaded && missing.is_empty() {
            print!("{}", render_table(&rows));
            return Ok(());
        }
        // 主动探测（见模块头 adaptation）：Pong 回在既有链路 → 对端 touch 判在线。
        for h in &missing {
            let _ = osnet.ping(h, PROBE_TIMEOUT).await;
        }
        if Instant::now() >= deadline {
            let msg = if !loaded {
                "设备名单拉取失败（intro 服务无响应）".to_string()
            } else {
                missing_line(&missing)
            };
            // 探测后重读一次，表格反映最新观测。
            print!("{}", render_table(&osnet.peers()));
            return Err(msg);
        }
        tokio::time::sleep(OBSERVE_POLL).await;
    }
}

// ---- ping ----

/// 一次性观测：临时 Osnet，等 link 上线（≤wait）后控制面 ping。
/// 成功 `pong <hostname> rtt=<n>ms`；失败映射类文案 exit 1。
pub async fn cmd_ping(
    store: &SavedConfig,
    hb: HeartbeatConfig,
    hostname: String,
    timeout: Duration,
    wait: Duration,
) -> Result<(), String> {
    let osnet = with_osnet(store, hb)
        .await
        .map_err(|e| friendly_osnet(&e, &store.hostname))?;
    let outcome = ping_observe(&osnet, &hostname, timeout, wait).await;
    let stop_err = stop_osnet(osnet)
        .await
        .err()
        .map(|e| friendly_osnet(&e, &store.hostname));
    match outcome {
        Ok(()) => stop_err.map_or(Ok(()), Err),
        Err(msg) => Err(msg),
    }
}

async fn ping_observe(
    osnet: &Arc<Osnet>,
    hostname: &str,
    timeout: Duration,
    wait: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + wait;
    loop {
        let devices = osnet.roster.devices();
        let loaded = !devices.is_empty();
        // 名单已加载且不含该 hostname → 早退（等下去也不会出现在链路里）。
        if loaded && !devices.iter().any(|d| d.hostname == hostname) {
            return Err(format!("设备 {hostname} 不在名单"));
        }
        let last_err = match osnet.ping(hostname, timeout).await {
            Ok(ms) => {
                println!("pong {hostname} rtt={ms}ms");
                return Ok(());
            }
            Err(e) => e,
        };
        if Instant::now() >= deadline {
            // 名单从未加载 → 引导语；否则映射类文案（P4，不透传上游）。
            let msg = if osnet.roster.devices().is_empty() {
                "设备名单拉取失败（intro 服务无响应）".to_string()
            } else {
                friendly_osnet(&last_err, hostname)
            };
            return Err(msg);
        }
        tokio::time::sleep(OBSERVE_POLL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(host: &str, disp: &str, online: bool, rtt: Option<u64>, err: Option<&str>) -> PeerState {
        PeerState {
            hostname: host.into(),
            display_name: disp.into(),
            app_online: online,
            rtt_ms: rtt,
            last_error: err.map(str::to_string),
        }
    }

    #[test]
    fn ipv4_normalization_appends_only_when_missing_mask() {
        assert_eq!(normalize_ipv4("10.77.0.3"), "10.77.0.3/24");
        assert_eq!(normalize_ipv4("10.77.0.3/24"), "10.77.0.3/24");
        assert_eq!(normalize_ipv4("10.77.0.3/16"), "10.77.0.3/16");
    }

    #[test]
    fn event_and_state_lines_match_contract() {
        assert_eq!(event_line(3, "dev-1", true), "EVENT 3 dev-1 online");
        assert_eq!(event_line(4, "dev-2", false), "EVENT 4 dev-2 offline");
        // brief 样例：`STATE dev-1 MBA online rtt=4ms`
        assert_eq!(
            state_line(&row("dev-1", "MBA", true, Some(4), None)),
            "STATE dev-1 MBA online rtt=4ms"
        );
        // rtt None 打 `-`（对齐表格 None 规则）
        assert_eq!(
            state_line(&row("dev-1", "MBA", false, None, None)),
            "STATE dev-1 MBA offline rtt=-"
        );
    }

    #[test]
    fn peers_table_columns_and_none_dash() {
        let t = render_table(&[
            row("dev-1", "MBA", true, Some(4), None),
            row("dev-2", "Studio", false, None, Some("dial refused")),
        ]);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[0], "HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR");
        assert_eq!(lines[1], "dev-1 MBA true 4 -");
        assert_eq!(lines[2], "dev-2 Studio false - dial refused");
    }

    #[test]
    fn missing_line_lists_offline_hosts() {
        assert_eq!(
            missing_line(&["dev-1".to_string(), "dev-3".to_string()]),
            "未全员在线: dev-1,dev-3"
        );
    }

    /// P4：四类 OsnetError 全映射中文，且绝不回显上游原文。
    #[test]
    fn friendly_osnet_never_leaks_upstream() {
        let upstream = "DataPlaneError { kind: NoOverlayRoute, message: \"destination ...\" }";
        let cases = [
            OsnetError::Unreachable(upstream.into()),
            OsnetError::Timeout(upstream.into()),
            OsnetError::Handshake(upstream.into()),
            OsnetError::Config(upstream.into()),
        ];
        for e in cases {
            let m = friendly_osnet(&e, "dev-1");
            assert!(m.starts_with("设备 dev-1") || m.starts_with("网络实例启动失败"), "{m}");
            assert!(!m.contains("DataPlaneError"), "{m}");
            assert!(!m.contains("NoOverlayRoute"), "{m}");
        }
        // Config 与设备无关（start/stop 失败），不带 hostname。
        assert_eq!(
            friendly_osnet(&OsnetError::Config("x".into()), "dev-9"),
            "网络实例启动失败，请检查本机配置与网络后重试"
        );
    }

    /// R3：控制端口单源——osnet::CTRL_PORT 是唯一定义点，osctl 只引用不复制。
    #[test]
    fn ctrl_port_is_single_sourced() {
        assert_eq!(osnet::CTRL_PORT, 7442);
    }
}
