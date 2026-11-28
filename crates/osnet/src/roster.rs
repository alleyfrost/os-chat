//! Roster 客户端：intro-svc 名单轮询（60s 周期 / 5s 请求超时 / Bearer device_token），
//! 304 式增量（version 相同 → devices 空数组，维持旧名单）。
//! 状态存储选 `tokio::sync::watch`（brief 二选一）：OverlayPeerSource/ControlEngine
//! 需要「最新值 + 变更通知」，watch 一步到位；RwLock 还得自建通知，双份机制。
//! seen 上报（`POST /v1/devices/me/seen`，Bearer）与轮询同周期，维持 last_seen_at。

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use reqwest::StatusCode;
use tokio::sync::{watch, Notify};

/// 轮询周期（设计 §5：设备侧 60s 轮询，master §4.3）。
pub const POLL_INTERVAL: Duration = Duration::from_secs(60);
/// 失败轮后的快速重试间隔。
pub const RETRY_INTERVAL: Duration = Duration::from_secs(5);
/// 单次 HTTP 请求超时（brief：5s request timeout）。
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// `poll_now()` 的最小实拉间隔（spec §8.1）。窗口内的重复唤醒折算成「窗口结束再拉」：
/// 既不高频放大请求，也不丢唤醒——最坏延后一个窗口，远好于退回 60s 周期。
pub const MIN_POLL_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceRow {
    pub hostname: String,
    pub display_name: String,
    pub platform: String,
    pub virtual_ipv4: String,
    #[serde(default)]
    pub device_uid: String,
}

#[derive(Deserialize)]
struct RosterResp {
    version: u64,
    devices: Vec<DeviceRow>,
}

#[derive(Deserialize)]
struct SeenResp {
    version: u64,
}

#[derive(Serialize)]
struct SeenBody<'a> {
    device_uid: &'a str,
}

#[derive(Clone, Debug)]
pub struct RosterConfig {
    pub intro_url: String,
    pub network_name: String,
    pub device_token: String,
    pub device_uid: String,
}

type RosterState = (u64, Vec<DeviceRow>);

pub struct RosterSync {
    cfg: RosterConfig,
    /// `pub(crate)`：同 crate 的名单注入点（roster.rs 单元 + lib.rs 卫生包用例）。
    pub(crate) state_tx: watch::Sender<RosterState>,
    /// 同一 channel 的接收侧：同步 borrow 读最新值，也供 OverlayPeerSource 订阅变更。
    state: watch::Receiver<RosterState>,
    /// 鉴权失效信号（C1）：poll/seen 撞 **401** = 服务端不再认这枚 device_token（本机被移出圈子，
    /// 或圈主退圈整圈删）。`revoked_watch()` 让 supervisor 权威感知——不靠踢人方在线、不靠名单里
    /// self 消失那一帧（那一帧物理上取不到：被踢者 token 已随行删除失效，根本拉不到名单）。
    revoked_tx: watch::Sender<bool>,
    /// 种子接收端：保证 `revoked_tx.send` 永不因「无接收者」失败（同 `state`/`state_tx` 双持口径）。
    revoked: watch::Receiver<bool>,
    poll: Notify,
    /// 最近一次「放行实拉」的时刻 = 节流窗口原点（`None` = 还没拉过，首轮不受限）。
    last_wake: Mutex<Option<Instant>>,
    min_interval: Duration,
    http: reqwest::Client,
}

impl RosterSync {
    pub fn new(cfg: RosterConfig) -> Arc<Self> {
        Self::with_min_interval(cfg, MIN_POLL_INTERVAL)
    }

    /// 节流窗口可注入：集成测试用 50ms 保留「连点即连拉」节奏，生产走 `new()` 的 5s。
    pub fn with_min_interval(cfg: RosterConfig, min_interval: Duration) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect("reqwest client");
        let (state_tx, state) = watch::channel((0, Vec::new()));
        let (revoked_tx, revoked) = watch::channel(false);
        Arc::new(Self {
            cfg,
            state_tx,
            state,
            revoked_tx,
            revoked,
            poll: Notify::new(),
            last_wake: Mutex::new(None),
            min_interval,
            http,
        })
    }

    /// 唤醒轮询循环立即拉一次（RosterHint / 陌生 hostname / seen 版本超前 / 入网 redeem）。
    /// `notify_one` 而非 `notify_waiters`：循环正忙于一次 HTTP 轮时，唤醒必须记账。
    /// 请求放大由 `spawn` 循环的节流窗口兜（`min_interval`），这里可以放心连点。
    pub fn poll_now(&self) {
        self.poll.notify_one();
    }

    pub fn version(&self) -> u64 {
        self.state.borrow().0
    }

    pub fn devices(&self) -> Vec<DeviceRow> {
        self.state.borrow().1.clone()
    }

    /// hostname → 虚IP。未知/非法 IP 返回 None。
    pub fn resolve(&self, hostname: &str) -> Option<Ipv4Addr> {
        self.devices()
            .into_iter()
            .find(|d| d.hostname == hostname)
            .and_then(|d| d.virtual_ipv4.parse().ok())
    }

    /// 名单状态 watch 接收端（OverlayPeerSource 订阅入口）。
    pub fn state_watch(&self) -> watch::Receiver<RosterState> {
        self.state.clone()
    }

    /// 鉴权失效 watch 接收端（supervisor 被踢感知入口，C1）。收到 `true` = 服务端不再认本机 token。
    /// 调用方**只持本 Receiver、绝不持 `Arc<RosterSync>`**（I2）。退出链的另一半在 `ControlEngine::stop()`：
    /// 它 drop 掉 `PeerEvent` 的唯一 Sender，peers 泵才会从 `recv()` 拿到 Closed 而退出、落掉它那份
    /// `Arc<ControlEngine>`——否则 engine → `source` → `Arc<RosterSync>` 长命，本 channel 的 sender 永不落、
    /// `changed()` 永不返 Err，订阅任务变成每轮退圈堆一条的僵尸（M4d 复评 N1，测在 control_tcp.rs 的
    /// `stop_closes_event_channel_for_subscribers`）。
    pub fn revoked_watch(&self) -> watch::Receiver<bool> {
        self.revoked.clone()
    }

    /// 后台轮询循环：poll_once + report_seen，成功睡 60s、失败睡 5s，poll_now 可提前唤醒。
    pub fn spawn(self: Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut failed_rounds = 0u32;
            loop {
                // 节流：距上次放行不足 min_interval → 先睡到窗口结束再回顶部复查。
                // 这一觉只等不发，所以「放大上界 = 每窗口一次」和「唤醒不丢」同时成立；
                // 连点 poll_now 时多余的 permit 也只会反复缩短这一觉，不会多拉一次。
                // PC-4：中毒锁不 panic（同 app/state.rs 的 lock() 口径：取回 inner 继续读状态）。
                // 轮询循环是常驻任务，一次 panic 在别处留下中毒锁后会让 60s 名单更新永久卡死。
                let last = *self.last_wake.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(gap) = last.map(|t| self.min_interval.saturating_sub(t.elapsed())) {
                    if !gap.is_zero() {
                        tokio::select! {
                            () = tokio::time::sleep(gap) => {}
                            () = self.poll.notified() => {}
                        }
                        continue;
                    }
                }
                *self.last_wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                match self.poll_once().await {
                    Ok(changed) => {
                        failed_rounds = 0;
                        if changed {
                            tracing::debug!("roster changed → v{}", self.version());
                        }
                    }
                    Err(e) => {
                        failed_rounds += 1;
                        // C1：401 = 服务端不再认本机 token（被踢，或整圈解散）→ 置权威 revoked 信号。
                        // 只认 401：5xx/网络错误是临时故障，不得把在线设备误判为已出局。
                        if e.status() == Some(StatusCode::UNAUTHORIZED) {
                            let _ = self.revoked_tx.send(true);
                        }
                        tracing::debug!("roster poll failed({failed_rounds}): {e}");
                    }
                }
                if failed_rounds == 0 {
                    // seen 心跳：失败不影响轮询节律；服务端顺带回当前 version，
                    // 超前本地即名单已变 → 提前拉取。
                    match self.report_seen().await {
                        Ok(v) if v > self.version() => self.poll_now(),
                        Ok(_) => {}
                        Err(e) => {
                            // seen 也走同一 Bearer：401 同样是被移除的权威信号（roster GET
                            // 可能命中缓存/网关先于 seen，任一路撞 401 都该置位）。
                            if e.status() == Some(StatusCode::UNAUTHORIZED) {
                                let _ = self.revoked_tx.send(true);
                            }
                            tracing::debug!("roster seen failed: {e}");
                        }
                    }
                }
                let sleep = if failed_rounds > 0 {
                    RETRY_INTERVAL
                } else {
                    POLL_INTERVAL
                };
                tokio::select! {
                    () = tokio::time::sleep(sleep) => {}
                    () = self.poll.notified() => {}
                }
            }
        })
    }

    /// 304 式增量：`since == version` 时服务端回 `{version, devices: []}` → 无变化。
    async fn poll_once(&self) -> Result<bool, reqwest::Error> {
        let cur = {
            let st = self.state.borrow();
            (st.0, st.1.clone())
        };
        let url = format!("{}/v1/circles/{}/roster", self.cfg.intro_url, self.cfg.network_name);
        let resp = self
            .http
            .get(url)
            .query(&[("since", cur.0.to_string())])
            .bearer_auth(&self.cfg.device_token)
            .send()
            .await?
            .error_for_status()?
            .json::<RosterResp>()
            .await?;
        if resp.version == cur.0 && resp.devices.is_empty() {
            return Ok(false); // 无变化
        }
        let devices = if resp.devices.is_empty() {
            cur.1 // 服务端仅在增量时回空数组；全量清空语义 M1 不存在（无移除端点）
        } else {
            resp.devices
        };
        let _ = self.state_tx.send((resp.version, devices));
        Ok(true)
    }

    /// Bearer device_token 刷新 last_seen_at，返回服务端当前 roster version。
    async fn report_seen(&self) -> Result<u64, reqwest::Error> {
        let url = format!("{}/v1/devices/me/seen", self.cfg.intro_url);
        let resp = self
            .http
            .post(url)
            .bearer_auth(&self.cfg.device_token)
            .json(&SeenBody { device_uid: &self.cfg.device_uid })
            .send()
            .await?
            .error_for_status()?
            .json::<SeenResp>()
            .await?;
        Ok(resp.version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> RosterConfig {
        RosterConfig {
            intro_url: "http://127.0.0.1:17540".into(),
            network_name: "oschat-ab12cd34".into(),
            device_token: "tok".into(),
            device_uid: "uid-test".into(),
        }
    }

    #[test]
    fn device_row_deserializes_intro_svc_row() {
        // 服务端行含额外字段（joined_at 等）——serde 默认忽略，须保持不炸
        let json = r#"{"version":7,"devices":[{"hostname":"dev-2","display_name":"MBA","platform":"macos","virtual_ipv4":"10.77.0.3","joined_at":123}]}"#;
        let resp: RosterResp = serde_json::from_str(json).unwrap();
        assert_eq!(resp.version, 7);
        assert_eq!(resp.devices.len(), 1);
        assert_eq!(resp.devices[0].hostname, "dev-2");
        assert_eq!(resp.devices[0].display_name, "MBA");
    }

    #[test]
    fn device_row_parses_device_uid_with_default() {
        let j = r#"{"hostname":"dev-1","display_name":"A","platform":"macos","virtual_ipv4":"10.77.0.2","device_uid":"uid-x"}"#;
        let r: DeviceRow = serde_json::from_str(j).unwrap();
        assert_eq!(r.device_uid, "uid-x");
        let j2 = r#"{"hostname":"dev-2","display_name":"B","platform":"macos","virtual_ipv4":"10.77.0.3"}"#;
        let r2: DeviceRow = serde_json::from_str(j2).unwrap();
        assert_eq!(r2.device_uid, "", "缺省容错（旧服务端不下发）");
    }

    #[test]
    fn resolve_parses_valid_and_rejects_unknown() {
        let rs = RosterSync::new(cfg());
        assert_eq!(rs.version(), 0);
        assert!(rs.devices().is_empty());
        assert!(rs.resolve("dev-2").is_none());
        // 注入状态：watch 写入 → resolve/version/devices 立即可见
        rs.state_tx
            .send((
                3,
                vec![
                    DeviceRow {
                        hostname: "dev-2".into(),
                        display_name: "MBA".into(),
                        platform: "macos".into(),
                        virtual_ipv4: "10.77.0.3/24".into(),
                        device_uid: "uid-2".into(),
                    }, // 带掩码 → 非法，resolve 须 None
                    DeviceRow {
                        hostname: "dev-3".into(),
                        display_name: "Studio".into(),
                        platform: "android".into(),
                        virtual_ipv4: "10.77.0.4".into(),
                        device_uid: "uid-3".into(),
                    },
                ],
            ))
            .unwrap();
        assert_eq!(rs.version(), 3);
        assert_eq!(rs.resolve("dev-2"), None);
        assert_eq!(rs.resolve("dev-3"), Some("10.77.0.4".parse().unwrap()));
        assert_eq!(rs.devices().len(), 2);
    }
}
