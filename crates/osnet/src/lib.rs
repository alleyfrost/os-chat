//! osnet：easytier v2.7.0 网桥——配置生成、错误映射、实例生命周期、Transport 抽象，
//! 及 Task 4 控制面：roster 客户端 + ControlEngine（心跳/重连/事件/ping）。

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

pub mod config;
pub mod control;
pub mod error;
pub mod instance;
pub mod roster;
pub mod transport;

pub use config::OsnetConfig;
pub use control::{
    ControlEngine, HeartbeatConfig, LocalInfo, PeerEvent, PeerSource, PeerState,
};
pub use error::{classify_dataplane, OsnetError};
pub use instance::NetworkInstance;
pub use roster::{DeviceRow, RosterConfig, RosterSync};
pub use transport::{
    BoxedListener, BoxedRead, BoxedWrite, DataPlaneListener, DataplaneTransport, Listener, Stream,
    TcpTransport, Transport,
};

/// 控制端口（虚IP 上，Global Constraints 钉死）。
pub const CTRL_PORT: u16 = 7442;

/// roster → PeerSource 适配：虚IP:CTRL_PORT 作拨号地址，roster 变更经 watch 转发。
pub struct OverlayPeerSource {
    roster: Arc<RosterSync>,
    tx: watch::Sender<(u64, Vec<(String, SocketAddr)>)>,
    /// 名单版本缓存：peers() 同步返回时带上当前 version。
    version: watch::Receiver<(u64, Vec<(String, SocketAddr)>)>,
    /// 名单转发任务：`PeerSource::stop()` 显式 abort。
    /// 以前它靠 roster watch 的 sender drop 才结束，而 sender 被 `Arc<Self>` 持有 → 永不退出
    /// （spec §8.3：Android 反复起停、集成脚本反复起进程的句柄堆积都卡在这）。
    forwarder: Mutex<Option<JoinHandle<()>>>,
}

impl OverlayPeerSource {
    pub fn new(roster: Arc<RosterSync>) -> Arc<Self> {
        let (tx, version) = watch::channel((0u64, Vec::new()));
        let forwarder = {
            let roster = roster.clone();
            let mut rx = roster.state_watch();
            let map = Self::map_state;
            let tx = tx.clone();
            tokio::spawn(async move {
                loop {
                    let mapped = {
                        let st = rx.borrow_and_update();
                        map(st.0, &st.1)
                    };
                    let _ = tx.send(mapped);
                    if rx.changed().await.is_err() {
                        break;
                    }
                }
            })
        };
        Arc::new(Self {
            roster,
            tx,
            version,
            forwarder: Mutex::new(Some(forwarder)),
        })
    }

    fn map_state(
        version: u64,
        devices: &[DeviceRow],
    ) -> (u64, Vec<(String, SocketAddr)>) {
        (
            version,
            devices
                .iter()
                .filter_map(|d| {
                    let ip: Ipv4Addr = d.virtual_ipv4.parse().ok()?;
                    Some((d.hostname.clone(), SocketAddr::from((ip, CTRL_PORT))))
                })
                .collect(),
        )
    }
}

impl PeerSource for OverlayPeerSource {
    fn peers(&self) -> Vec<(String, SocketAddr)> {
        self.version.borrow().1.clone()
    }

    fn display_name(&self, hostname: &str) -> Option<String> {
        self.roster
            .devices()
            .into_iter()
            .find(|d| d.hostname == hostname)
            .map(|d| d.display_name)
    }

    fn device_uid(&self, hostname: &str) -> Option<String> {
        self.roster
            .devices()
            .into_iter()
            .find(|d| d.hostname == hostname)
            .and_then(|d| (!d.device_uid.is_empty()).then_some(d.device_uid))
    }

    fn watch(&self) -> watch::Receiver<(u64, Vec<(String, SocketAddr)>)> {
        self.tx.subscribe()
    }

    fn refresh(&self) {
        self.roster.poll_now();
    }

    fn stop(&self) {
        if let Some(h) = self.forwarder.lock().unwrap_or_else(|e| e.into_inner()).take() {
            h.abort();
        }
    }
}

/// 组装体：easytier 实例 + roster 轮询 + 控制引擎，一把 start/stop。
pub struct Osnet {
    inst: NetworkInstance,
    _roster_task: JoinHandle<()>,
    pub roster: Arc<RosterSync>,
    pub engine: Arc<ControlEngine>,
    /// 数据面 Transport 出口：`osshare` 侧（`osctl serve --share` / app）用它构造
    /// `ShareServer`/`ShareClient`——osshare 不许自己碰 easytier（P1 隔离墙）。
    pub transport: Arc<dyn Transport>,
    source: Arc<dyn PeerSource>,
}

impl Osnet {
    /// 全量拉起：NetworkInstance → wait_ready(30s) → RosterSync → ControlEngine
    /// （DataplaneTransport，虚IP 上 CTRL_PORT）。
    pub async fn start(
        cfg: OsnetConfig,
        roster_cfg: RosterConfig,
        local: LocalInfo,
        hb: HeartbeatConfig,
    ) -> Result<Arc<Self>, OsnetError> {
        let mut cfg = cfg;
        if cfg.instance_name.is_empty() {
            cfg.instance_name = format!("{}-{}", cfg.hostname, std::process::id());
        }
        let inst = NetworkInstance::start(&cfg)?;
        inst.wait_ready(Duration::from_secs(30)).await?;
        let roster = RosterSync::new(roster_cfg);
        let _roster_task = roster.clone().spawn();
        let source: Arc<dyn PeerSource> = OverlayPeerSource::new(roster.clone());
        let transport: Arc<dyn Transport> = Arc::new(DataplaneTransport::new(inst.instance()));
        let engine = ControlEngine::new(transport.clone(), source.clone(), local, hb, CTRL_PORT);
        engine.start();
        Ok(Arc::new(Self {
            inst,
            _roster_task,
            roster,
            engine,
            transport,
            source,
        }))
    }

    pub fn peers(&self) -> Vec<PeerState> {
        self.engine.peers()
    }

    pub fn peer_events(&self) -> tokio::sync::broadcast::Receiver<PeerEvent> {
        self.engine.events()
    }

    pub async fn ping(&self, hostname: &str, timeout: Duration) -> Result<u64, OsnetError> {
        self.engine.ping(hostname, timeout).await
    }

    pub async fn stop(self) -> Result<(), OsnetError> {
        self.engine.stop();
        self.source.stop(); // 名单转发任务随 stop 退出（spec §8.3）
        self._roster_task.abort();
        self.inst.stop().await
    }
}

/// Osnet 组装冒烟（不拉真实例）：OverlayPeerSource 映射与去重语义。
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // OverlayPeerSource::new 内部 spawn 转发任务 → 需 tokio 运行时。
    #[tokio::test]
    async fn overlay_source_maps_ipv4_to_ctrl_port() {
        let roster = RosterSync::new(RosterConfig {
            intro_url: "http://127.0.0.1:1".into(),
            network_name: "n".into(),
            device_token: "t".into(),
            device_uid: "uid-t".into(),
        });
        let src = OverlayPeerSource::new(roster.clone());
        let mapped = OverlayPeerSource::map_state(
            9,
            &[
                DeviceRow {
                    hostname: "dev-2".into(),
                    display_name: "MBA".into(),
                    platform: "macos".into(),
                    virtual_ipv4: "10.77.0.3".into(),
                    device_uid: "uid-2".into(),
                },
                DeviceRow {
                    hostname: "dev-4".into(),
                    display_name: "X".into(),
                    platform: "android".into(),
                    virtual_ipv4: "not-an-ip".into(), // 非法 → 剔除
                    device_uid: "uid-4".into(),
                },
            ],
        );
        assert_eq!(mapped.0, 9);
        assert_eq!(
            mapped.1,
            vec![("dev-2".to_string(), format!("10.77.0.3:{CTRL_PORT}").parse().unwrap())]
        );
        // 名单外 hostname → resolve/peers 均无
        let hosts: HashSet<String> = src.version.borrow().1.iter().map(|(h, _)| h.clone()).collect();
        assert!(!hosts.contains("dev-4"));
    }

    /// 卫生包 item 3：`stop()` 后 roster 变更不得再流进 `peers()`——转发任务真的死了。
    /// 观测口是行为而非 `is_finished()`：任务若还活着，v2 名单一定会被搬进来。
    #[tokio::test]
    async fn source_stop_kills_the_forwarder() {
        let roster = RosterSync::new(RosterConfig {
            intro_url: "http://127.0.0.1:1".into(),
            network_name: "n".into(),
            device_token: "t".into(),
            device_uid: "uid-t".into(),
        });
        let src = OverlayPeerSource::new(roster.clone());
        let row = |h: &str, ip: &str| DeviceRow {
            hostname: h.into(),
            display_name: h.into(),
            platform: "macos".into(),
            virtual_ipv4: ip.into(),
            device_uid: format!("uid-{h}"),
        };
        roster.state_tx.send((1, vec![row("dev-2", "10.77.0.3")])).unwrap();
        for _ in 0..100 {
            if !src.peers().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(src.peers().len(), 1, "forwarder must carry roster → peers");
        PeerSource::stop(&*src);
        roster
            .state_tx
            .send((2, vec![row("dev-2", "10.77.0.3"), row("dev-3", "10.77.0.4")]))
            .unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            src.peers().len(),
            1,
            "forwarder must not run after PeerSource::stop()"
        );
    }
}
