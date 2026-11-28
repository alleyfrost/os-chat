//! UDP 发现：ping/pong/bye 三帧 + 设备登记表 + 扫描轮。
//!
//! 离线判定的唯一时钟是**扫描轮**（spec §5 事件规则 6）：监听环只会置 online，永不置 offline；
//! 落线只发生在 scan() 的收口时刻（本轮未应答）。于是「没有任何周期发送」这条红线成立——
//! 帧只在三处出场：用户/命令触发 scan()、入站 ping 的应答 pong、未知来源的一次性回探 ping。
//!
//! 对称发现的环：新起的设备广播 ping → 老设备回 pong 并**因为不认识它**补一发单播 ping →
//! 新设备（它的监听环同样在收帧）登记老设备。两边互见，零轮询。回环不成旋：
//! 补 ping 前 host 已入表（`knows` 先查后插的顺序在代码里钉死），对端的 pong 再触发不了补发。

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::broadcast;

use super::friends::{Friend, FriendStore};
use super::proto::{self, LanFrame, PROTO_V1};
use super::{lan_tcp_port, lan_udp_port, LanEvent};
use crate::state::lock;

/// host 长度上限：超帧的 ping/pong 直接丢（不进表、不回包），防恶意灌表。
pub const KEY_MAX: usize = 120;

/// 一台局域网设备。`tcp` 是对端 pong 播报的**实际**直连口（双实例降级时那是 ephemeral 口，
/// 不是常量）；只由 Ping 登记时以公认端口猜（`lan_tcp_port`），首个 pong 到达即修正。
/// `circle_host` = 对端在**圈子面**的主机名（`dev-N`），跨平面合并的键。它只有 UDP 发现腿能给：
/// 直连 hello 到达时对面早已在我表里了。`None` = 对面未入圈或版本旧——前端据此**不并**，
/// 退回今天那两个节点（并错的代价比不并大得多）。
#[derive(Clone, Debug)]
pub struct Device {
    pub hostname: String,
    pub display_name: String,
    pub ip: String,
    pub tcp: u16,
    pub online: bool,
    pub friend: bool,
    pub last_seen_round: u64,
    pub circle_host: Option<String>,
    pub device_uid: Option<String>,
}

/// hostname → Device 的登记表。所有写路径都返回「是否有对外可见的变化」：
/// 首次得见或 offline→online 的翻转才值得推事件，常态 pong 刷新不刷屏。
///
/// F-6：轮次住在**同一把锁的临界区里**（`RegInner.round`），不再由调用方读外部计数器再传入——
/// 「先 load 轮次、后处理帧」的中途 fetch_add 会让突发帧带上旧轮次，被本轮收口误标离线。
/// 写入自身原子捕获轮次：begin_round 与 upsert 互斥排队，帧只会带上它落表那一刻的轮次。
#[derive(Default)]
pub struct Registry(Mutex<RegInner>);

#[derive(Default)]
struct RegInner {
    /// 已开启的扫描轮号（spec §5 规则 6：离线判定的唯一时钟）。
    round: u64,
    devices: HashMap<String, Device>,
}

impl Registry {
    fn with<R>(&self, f: impl FnOnce(&mut RegInner) -> R) -> R {
        // 中毒不 panic（state.rs lock() 同款纪律：这张表读路径比写路径更重要，不能因一次 panic 锁死）
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut m)
    }

    /// 开一轮新扫描：轮次 +1 并返回新值（与登记表写入同一把锁——收口用的令牌就取自这里）。
    pub fn begin_round(&self) -> u64 {
        self.with(|i| {
            i.round += 1;
            i.round
        })
    }

    /// 插入或刷成在线，轮次由本写入在临界区内自取。`tcp=None` 表示「这条帧没播报端口」
    /// ——保留已有值，缺省用公认口。
    /// `chost` **按最新一帧覆盖**（不像 tcp 那样保留旧值）：这一格是「对面此刻在不在圈里」的观测，
    /// 不再申报就是它退圈了/降级了，留着旧值会把两个本来该分开的节点并在一起。
    #[allow(clippy::too_many_arguments)]
    pub fn upsert(
        &self,
        host: &str,
        disp: &str,
        ip: &str,
        tcp: Option<u16>,
        friend: bool,
        chost: Option<String>,
        uid: Option<String>,
    ) -> Option<Device> {
        self.with(|m| match m.devices.get_mut(host) {
            None => {
                let d = Device {
                    hostname: host.to_string(),
                    display_name: disp.to_string(),
                    ip: ip.to_string(),
                    tcp: tcp.unwrap_or_else(lan_tcp_port),
                    online: true,
                    friend,
                    last_seen_round: m.round,
                    circle_host: chost,
                    device_uid: uid,
                };
                m.devices.insert(host.to_string(), d.clone());
                Some(d)
            }
            Some(d) => {
                let flip = !d.online;
                // M5k：chost 变化也要上报（触发 EV_LAN）。否则已在线设备的合并键从 None→Some 时
                // 前端永远拿不到它，同一台设备会一直画成两具（圈子面 + 局域网面），直到手动扫描拉快照。
                let chost_changed = d.circle_host != chost;
                // 设备唯一码首次到达 / 变化同样要上报——前端并节点需要它。
                let uid_changed = d.device_uid != uid;
                d.online = true;
                d.last_seen_round = m.round;
                d.ip = ip.to_string();
                if let Some(t) = tcp {
                    d.tcp = t;
                }
                d.display_name = disp.to_string();
                d.friend = friend;
                d.circle_host = chost;
                d.device_uid = uid;
                (flip || chost_changed || uid_changed).then(|| d.clone())
            }
        })
    }

    /// 存在且曾在线才翻转；返回翻出来的设备供推事件。
    pub fn mark_offline(&self, host: &str) -> Option<Device> {
        self.with(|m| {
            let d = m.devices.get_mut(host)?;
            if !d.online {
                return None;
            }
            d.online = false;
            Some(d.clone())
        })
    }

    /// 扫描收口：在线且本轮未应答（`last_seen_round != round`）→ 落线。返回全部翻出来的设备。
    /// `round` 必须是本轮 `begin_round` 的返回值——帧的轮次由写入自取，这里只做比较。
    pub fn close_round(&self, round: u64) -> Vec<Device> {
        self.with(|m| {
            let mut flipped = Vec::new();
            for d in m.devices.values_mut() {
                if d.online && d.last_seen_round != round {
                    d.online = false;
                    flipped.push(d.clone());
                }
            }
            flipped
        })
    }

    /// 在线优先、再 hostname——与 `peers_dto` 同一条排序规则，圈内外列表观感一致。
    pub fn snapshot(&self) -> Vec<Device> {
        let mut v = self.with(|m| m.devices.values().cloned().collect::<Vec<_>>());
        v.sort_by(|a, b| {
            b.online.cmp(&a.online).then_with(|| a.hostname.cmp(&b.hostname))
        });
        v
    }

    pub fn get(&self, host: &str) -> Option<Device> {
        self.with(|m| m.devices.get(host).cloned())
    }

    pub fn knows(&self, host: &str) -> bool {
        self.with(|m| m.devices.contains_key(host))
    }

    /// 好友补表：不在表里的以 online=false 挂进来（在线与否交给扫描裁决），
    /// 表里的一律把 friend 刷成好友表现值——两张表不许漂移（计划 Task 4 实现钉）。
    pub fn sync_friends(&self, friends: &[Friend]) {
        self.with(|m| {
            for f in friends {
                m.devices.entry(f.hostname.clone()).or_insert_with(|| Device {
                    hostname: f.hostname.clone(),
                    display_name: f.display_name.clone(),
                    ip: f.ip.clone(),
                    tcp: lan_tcp_port(),
                    online: false,
                    friend: true,
                    last_seen_round: 0,
                    // 好友表里没有这一格（它是持久化的联系人名册，不是观测）：
                    // 补进来的行先不并，等它自己的 ping/pong 到达再落键。
                    circle_host: None,
                    device_uid: None,
                });
            }
            for (h, d) in m.devices.iter_mut() {
                d.friend = friends.iter().any(|f| &f.hostname == h);
            }
        })
    }
}

pub struct Discovery {
    udp: Arc<UdpSocket>,
    registry: Arc<Registry>,
    friends: Arc<FriendStore>,
    /// 与 DirectServer 共享的同一份 Arc（LanService 创建，T6）：身份只有一个真源。
    identity: Arc<Mutex<(String, String)>>,
    /// 本机在**圈子面**的主机名（`dev-N`）。单独一颗 Cell，不并进上面那个 `(host, disp)` 元组：
    /// 那一颗由 `FriendStore::identity()` 持久化，而这一个是**运行时事实**——入圈才有、退圈即无，
    /// 落进好友表就变成「重启后还顶着个已作废的圈子主机名」。
    circle_host: Arc<Mutex<Option<String>>>,
    /// 本机设备唯一码（硬件派生，跨平面合并键）。启动后由 supervisor 注入一次，此后每帧带上。
    device_uid: Arc<Mutex<Option<String>>>,
    /// pong 里播报的直连服务口（本实例实际绑定的那个）。
    tcp_port: u16,
    scan_wait: Duration,
    tx: broadcast::Sender<LanEvent>,
}

impl Discovery {
    pub async fn start_for(
        friends: Arc<FriendStore>,
        bind: SocketAddr,
        tcp_port: u16,
        scan_wait: Duration,
        identity: Arc<Mutex<(String, String)>>,
        circle_host: Arc<Mutex<Option<String>>>,
        tx: broadcast::Sender<LanEvent>,
    ) -> Result<Arc<Self>, String> {
        let udp = Arc::new(UdpSocket::bind(bind).await.map_err(|e| e.to_string())?);
        if let Err(e) = udp.set_broadcast(true) {
            // 广播权限拿不到不是死刑：好友单播仍能刷新历史设备（spec 已知风险 1 的降级路径）。
            tracing::warn!("局域网发现：广播不可用（{e}），扫描只能靠好友单播刷新");
        }
        let this = Arc::new(Self {
            udp,
            registry: Arc::default(),
            friends,
            identity,
            circle_host,
            device_uid: Arc::new(Mutex::new(None)),
            tcp_port,
            scan_wait,
            tx,
        });
        // 首装即补表：重启后好友要立刻可见（离线态），不等用户第一次点扫描。
        this.registry.sync_friends(&this.friends.list());
        tokio::spawn(listen(this.clone()));
        Ok(this)
    }

    /// 一轮完整扫描：好友补表 → 广播腿（逐接口定向 + 全局）+ 好友单播 ping → 收集窗 → 收口 → 终态快照。
    /// 命令侧（lan_scan）await 到这条返回即「扫描结束」，前端 scanning 标志随 promise 落地清除。
    pub async fn scan(&self) -> Vec<Device> {
        let r = self.registry.begin_round();
        self.registry.sync_friends(&self.friends.list());
        self.ping_all().await;
        tokio::time::sleep(self.scan_wait).await;
        self.close_round_emit(r);
        self.registry.snapshot()
    }

    /// 只走「收口 + 快照」不发帧的缝：回环测试里 :0 端口收不到按公认口发出的广播，
    /// 扫描的收集-截止语义要能单独验。
    pub async fn scan_local(&self) -> Vec<Device> {
        let r = self.registry.begin_round();
        tokio::time::sleep(self.scan_wait).await;
        self.close_round_emit(r);
        self.registry.snapshot()
    }

    pub fn local_addr(&self) -> SocketAddr {
        // bind 已成功，local_addr 在这颗 socket 上不可能失败（std UdpSocket 同签名都是 unwrap 口径）。
        self.udp.local_addr().expect("已绑定的 UDP 口必有本地地址")
    }

    pub fn registry_snapshot(&self) -> Vec<Device> {
        self.registry.snapshot()
    }

    pub fn registry_get(&self, host: &str) -> Option<Device> {
        self.registry.get(host)
    }

    pub fn registry_sync_friends(&self, friends: &[Friend]) {
        self.registry.sync_friends(friends);
    }

    /// 显示名换人（入圈/重命名后由 LanService 调）：共享 Arc 立即生效 + 好友表持久化同一份。
    /// host 段**不经这条路改**——它是每安装唯一设备号。被圈子主机名顶掉的那一刻，两个圈子
    /// 各自的 owner（同名 `dev-1`）会把对方的 ping/pong 按自影判据丢弃，永久互相隐身。
    pub fn set_display_name(&self, disp: &str) {
        {
            lock(&self.identity).1 = disp.to_string();
        }
        self.friends.set_display_name(disp);
    }

    /// M5d：入圈/退圈后同步圈子主机名（supervisor 三处与 `set_display_name` 同批调用）。
    /// `None` = 退圈/未入圈——此后发出的每一帧都不带键，对面的合并随之撤掉（不并比并错安全）。
    pub fn set_circle_host(&self, chost: Option<String>) {
        *lock(&self.circle_host) = chost;
    }

    fn own_circle_host(&self) -> Option<String> {
        lock(&self.circle_host).clone()
    }

    /// 注入本机设备唯一码（supervisor 在 launch 解析后调一次）。
    pub fn set_device_uid(&self, uid: String) {
        *lock(&self.device_uid) = Some(uid);
    }

    fn own_uid(&self) -> Option<String> {
        lock(&self.device_uid).clone()
    }

    async fn ping_all(&self) {
        let ping = proto::udp_encode(&self.ping_frame());
        // 逐接口定向广播 + 一条全局广播：只发 255.255.255.255 在默认路由是 VPN/TUN 的机器上
        // 一发就 EADDRNOTAVAIL（M5c-B 真机根因），定向腿按接口算、与默认路由无关。
        for dst in crate::lan::broadcast::legs(lan_udp_port()) {
            if let Err(e) = self.udp.send_to(&ping, dst).await {
                tracing::debug!("局域网广播 ping 未成 {dst}: {e}");
            }
        }
        // 好友单播：广播穿不过 AP 隔离/跨网段时，历史好友靠这条腿刷新（spec 已知风险 1）。
        for f in self.friends.list() {
            match format!("{}:{}", f.ip, lan_udp_port()).parse::<SocketAddr>() {
                Ok(addr) => {
                    if let Err(e) = self.udp.send_to(&ping, addr).await {
                        tracing::debug!("局域网好友单播 ping 未成 {}: {e}", f.hostname);
                    }
                }
                Err(_) => tracing::debug!("好友 {} 的记录 ip 不可解析，跳过单播", f.hostname),
            }
        }
    }

    fn ping_frame(&self) -> LanFrame {
        let (host, disp) = lock(&self.identity).clone();
        let chost = self.own_circle_host();
        let uid = self.own_uid();
        LanFrame::Ping { v: PROTO_V1, host, disp, chost, uid }
    }

    fn emit_devices(&self, devs: Vec<Device>) {
        for d in devs {
            // 泵没订阅时 send 报错是常态（channel 满/无人），LAN 事件丢一帧由下次扫描纠正，留痕即可。
            let _ = self.tx.send(LanEvent::Device(d));
        }
    }

    fn close_round_emit(&self, r: u64) {
        let flipped = self.registry.close_round(r);
        self.emit_devices(flipped);
    }

    /// 改名即时公告：对当前各网段各发一帧 ping（只在用户动作时调，不违反「不周期发送」红线）。
    pub async fn announce(&self) {
        self.ping_all().await;
    }

    /// 退出告别：每个网段各一帧 Bye + 一条全局广播，尽力而为（对端收到即翻离线，不用等它扫描收口）。
    /// `try_send_to` 同步——`bye` 因此是同步的，shutdown 首段在任何 await 之前调得动。
    pub fn bye(&self) {
        let (host, _disp) = lock(&self.identity).clone();
        if host.is_empty() {
            return; // 还没有身份，没有可告别的（未入网且未命名的首启窗口）
        }
        let frame = proto::udp_encode(&LanFrame::Bye { v: PROTO_V1, host });
        for dst in crate::lan::broadcast::legs(lan_udp_port()) {
            if let Err(e) = self.udp.try_send_to(&frame, dst) {
                tracing::debug!("局域网广播 Bye 未成 {dst}: {e}");
            }
        }
    }

    /// 测试缝：按 pong 视角预置一台设备（disp/ip/tcp 全给定）——聚合层测试借此构造对端。
    /// 圈子主机名不带：那一格只有真帧才给（`chost` 是观测，不是构造参数）。
    #[cfg(test)]
    pub fn upsert_test(&self, host: &str, disp: &str, ip: &str, tcp: u16) {
        let friend = self.friends.is_friend(host);
        self.registry.upsert(host, disp, ip, Some(tcp), friend, None, None);
    }
}

/// 监听环：recv → 解码 → 三条规则。任何错误都不许终止这个环（一次 send 失败 ≠ 面没了）。
async fn listen(this: Arc<Discovery>) {
    let mut buf = [0u8; 2048];
    loop {
        let (n, src) = match this.udp.recv_from(&mut buf).await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("局域网监听环 recv 失败: {e}");
                continue;
            }
        };
        let Some(frame) = proto::udp_decode(&buf[..n]) else { continue };
        match frame {
            LanFrame::Ping { v, host, disp, chost, uid } => {
                if v != PROTO_V1 || host.is_empty() || host.len() > KEY_MAX {
                    continue;
                }
                let (me_host, me_disp) = lock(&this.identity).clone();
                let me_chost = this.own_circle_host();
                let me_uid = this.own_uid();
                // 发现帧走 255.255.255.255 广播，本机 socket 会收到自己发出的那一帧——不剔掉就是把自己登记成 peer
                // （M3a 真机上那枚永不掉线的「环外自己」）。判据只能按 host 不能按源 IP：
                // M2 的同机双实例验收拓扑里两台设备共用 127.0.0.1，按 IP 过滤会把对端当成自己。
                if !me_host.is_empty() && host == me_host {
                    continue;
                }
                let ip = src.ip().to_string();
                let known = this.registry.knows(&host);
                let friend = this.friends.is_friend(&host);
                // 先登记再决定回探：回探只发给「此前不认识」的 host，登记在前保证即使
                // 对端的 pong 与我们的回探交错在路上，也不会形成二次回探。
                let d = this.registry.upsert(&host, &disp, &ip, None, friend, chost, uid);
                if let Some(d) = d {
                    this.emit_devices(vec![d]);
                }
                let pong = proto::udp_encode(&LanFrame::Pong {
                    v: PROTO_V1,
                    host: me_host.clone(),
                    disp: me_disp.clone(),
                    ip,
                    tcp: this.tcp_port,
                    chost: me_chost.clone(),
                    uid: me_uid.clone(),
                });
                if let Err(e) = this.udp.send_to(&pong, src).await {
                    tracing::debug!("局域网 pong 应答未成: {e}");
                }
                if !known {
                    let ping = proto::udp_encode(&LanFrame::Ping {
                        v: PROTO_V1,
                        host: me_host,
                        disp: me_disp,
                        chost: me_chost,
                        uid: me_uid,
                    });
                    if let Err(e) = this.udp.send_to(&ping, src).await {
                        tracing::debug!("局域网回探 ping 未成: {e}");
                    }
                }
            }
            LanFrame::Pong { v, host, disp, tcp, ip: _, chost, uid } => {
                if v != PROTO_V1 || host.is_empty() || host.len() > KEY_MAX {
                    continue;
                }
                // 同一条自影判据（理由见 Ping 臂那条注释）：pong 臂也不许把自己收进表。
                let me_host = lock(&this.identity).clone().0;
                if !me_host.is_empty() && host == me_host {
                    continue;
                }
                // ip 一律以观测源为准：自报字段在 NAT/多网卡下会说谎，源地址不会（spec 已知风险 3）。
                let ip = src.ip().to_string();
                let friend = this.friends.is_friend(&host);
                if let Some(d) = this.registry.upsert(&host, &disp, &ip, Some(tcp), friend, chost, uid) {
                    this.emit_devices(vec![d]);
                }
            }
            LanFrame::Bye { v, host } => {
                if v != PROTO_V1 || host.is_empty() {
                    continue;
                }
                if let Some(d) = this.registry.mark_offline(&host) {
                    this.emit_devices(vec![d]);
                }
            }
            // 直连类帧出现在 UDP 口 = 对方发错地方（或版本错），丢弃即可。
            _ => tracing::debug!("局域网 UDP 收到直连帧，丢弃"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lan::{friends::FriendStore, proto};
    use std::time::Duration;
    use tokio::net::UdpSocket;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("os-lan-disc-{}-{tag}", std::process::id()));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn test_ident() -> Arc<Mutex<(String, String)>> {
        Arc::new(Mutex::new(("lan-a".into(), "A".into())))
    }

    /// 未入圈那颗：裸启动的发现面没有圈子主机名，要能单独验它「什么都不带」的那一腿。
    fn test_chost() -> Arc<Mutex<Option<String>>> {
        Arc::new(Mutex::new(None))
    }

    async fn start_disc(dir: &std::path::Path, wait: Duration) -> Arc<Discovery> {
        let (tx, _rx) = tokio::sync::broadcast::channel(16);
        Discovery::start_for(
            FriendStore::open(dir),
            "127.0.0.1:0".parse().unwrap(),
            7445,
            wait,
            test_ident(),
            test_chost(),
            tx,
        )
        .await
        .unwrap()
    }

    #[test]
    fn upsert_reports_circle_host_change_on_an_online_device() {
        let reg = Registry::default();
        assert!(reg.upsert("h", "H", "1.2.3.4", None, false, None, None).is_some(), "首次登记=新设备");
        assert!(reg.upsert("h", "H", "1.2.3.4", None, false, None, None).is_none(), "同值不报");
        // chost 从 None→Some：必须上报，否则前端永远拿不到跨平面合并键，同一台会画两具。
        let d = reg
            .upsert("h", "H", "1.2.3.4", None, false, Some("dev-1".into()), None)
            .expect("chost 变化必须上报");
        assert_eq!(d.circle_host.as_deref(), Some("dev-1"));
        // 对面退圈：chost 回到 None，同样要上报（解除合并）。
        assert!(
            reg.upsert("h", "H", "1.2.3.4", None, false, None, None).is_some(),
            "退圈清键也要上报"
        );
    }

    #[test]
    fn upsert_reports_device_uid_change() {
        let reg = Registry::default();
        assert!(reg.upsert("h", "H", "1.2.3.4", None, false, None, None).is_some(), "首次登记=新设备");
        assert!(reg.upsert("h", "H", "1.2.3.4", None, false, None, None).is_none(), "同值不报");
        let d = reg
            .upsert("h", "H", "1.2.3.4", None, false, None, Some("uid-x".into()))
            .expect("uid 变化必须上报（前端并节点要用）");
        assert_eq!(d.device_uid.as_deref(), Some("uid-x"));
    }

    /// F-6 钉（M-3 竞态）：扫描轮次必须由登记表写入**自身**在同一临界区内捕获——
    /// 调用方再也带不进旧轮次。旧形态：listen 先 `round.load()` 再处理帧，scan 的
    /// fetch_add 插在中间，突发帧落表时被打上旧轮 → 本轮收口把「刚被见过」的设备误标离线。
    #[test]
    fn upsert_stamps_the_round_captured_atomically_with_the_write() {
        let reg = Registry::default();
        assert_eq!(reg.begin_round(), 1, "扫描轮从 1 起开");
        let d = reg
            .upsert("h", "H", "1.2.3.4", None, false, None, None)
            .expect("首次得见=可见变化");
        assert_eq!(d.last_seen_round, 1, "本轮开闸后写入的帧带本轮");
        assert_eq!(reg.begin_round(), 2);
        reg.mark_offline("h");
        let d = reg
            .upsert("h", "H", "1.2.3.4", None, false, None, None)
            .expect("翻在线=可见变化");
        assert_eq!(d.last_seen_round, 2, "轮次在读锁临界区里取——外面递不进旧值");
        assert!(
            reg.close_round(2).iter().all(|x| x.hostname != "h"),
            "本轮见过的设备不许被本轮收口误标离线",
        );
    }

    #[tokio::test]
    async fn ping_pong_over_loopback_and_unknown_gets_pingback() {
        let d = tmp_dir("a");
        let a = start_disc(&d, Duration::from_millis(300)).await;
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "lan-b".into(),
            disp: "B".into(),
            chost: None,
            uid: None,
        });
        raw.send_to(&ping, a.local_addr()).await.unwrap();

        // B 应收到两帧：应答 Pong + 未知回探的单播 Ping（顺序不定，两条都必须到）
        let mut got_pong = false;
        let mut got_ping = false;
        let mut buf = [0u8; 2048];
        for _ in 0..2 {
            let (n, _) = tokio::time::timeout(Duration::from_secs(1), raw.recv_from(&mut buf))
                .await
                .expect("两帧应在 1s 内到齐")
                .unwrap();
            match proto::udp_decode(&buf[..n]) {
                Some(proto::LanFrame::Pong { host, ip, tcp, .. }) => {
                    assert_eq!(host, "lan-a", "pong 带的是本机身份");
                    assert_eq!(ip, "127.0.0.1", "pong 的 ip 以观测源为准，不是自报");
                    assert_eq!(tcp, 7445, "pong 播报的是直连服务端口");
                    got_pong = true;
                }
                Some(proto::LanFrame::Ping { host, .. }) => {
                    assert_eq!(host, "lan-a");
                    got_ping = true;
                }
                other => panic!("不该收到其它帧: {other:?}"),
            }
        }
        assert!(got_pong && got_ping);

        // A 的 registry 里 B 已上线（收 Ping 即登记，不等它的 pong）
        let devs = a.registry_snapshot();
        assert!(devs.iter().any(|x| x.hostname == "lan-b" && x.online && x.ip == "127.0.0.1"));
        std::fs::remove_dir_all(&d).ok();
    }

    /// M5d 钉（发现腿·出向）：入圈之后本机发的 pong 与回探 ping 都带上圈子主机名——
    /// 那是对面把「同一台手机的两个节点」并成一个的唯一键，只有 UDP 腿能把它送给还不认识我的设备。
    /// 两帧都要带：pong 是「我答了你」，回探 ping 是「我也第一次看见你」，收到哪一帧都该立刻有键。
    #[tokio::test]
    async fn joined_discovery_announces_its_circle_host_in_both_replies() {
        let d = tmp_dir("chost-out");
        let a = start_disc(&d, Duration::from_millis(50)).await;
        a.set_circle_host(Some("dev-7".into()));
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "lan-b".into(),
            disp: "B".into(),
            chost: None,
            uid: None,
        });
        raw.send_to(&ping, a.local_addr()).await.unwrap();
        let mut buf = [0u8; 2048];
        let mut seen = vec![];
        for _ in 0..2 {
            let (n, _) = tokio::time::timeout(Duration::from_secs(1), raw.recv_from(&mut buf))
                .await
                .expect("pong 与回探 ping 应在 1s 内到齐")
                .unwrap();
            seen.push(proto::udp_decode(&buf[..n]).expect("回帧解得出来"));
        }
        for f in &seen {
            let chost = match f {
                proto::LanFrame::Pong { chost, .. } | proto::LanFrame::Ping { chost, .. } => chost,
                other => panic!("不该收到其它帧: {other:?}"),
            };
            assert_eq!(chost.as_deref(), Some("dev-7"), "入圈后两帧都带圈子主机名: {f:?}");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// M5d 钉（发现腿·未入圈）：没进圈的那台不该为这个键白占字节，也不该让对面猜出一个假主机名。
    /// 这一条在接线前就成立（那时恒 None），它是**回归钉**不是 RED：接线后 None 那一腿必须还在。
    #[tokio::test]
    async fn bare_discovery_announces_no_circle_host() {
        let d = tmp_dir("chost-bare");
        let a = start_disc(&d, Duration::from_millis(50)).await;
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "lan-b".into(),
            disp: "B".into(),
            chost: None,
            uid: None,
        });
        raw.send_to(&ping, a.local_addr()).await.unwrap();
        let mut buf = [0u8; 2048];
        for _ in 0..2 {
            let (n, _) = tokio::time::timeout(Duration::from_secs(1), raw.recv_from(&mut buf))
                .await
                .expect("两帧应在 1s 内到齐")
                .unwrap();
            let f = proto::udp_decode(&buf[..n]).expect("回帧解得出来");
            let chost = match &f {
                proto::LanFrame::Pong { chost, .. } | proto::LanFrame::Ping { chost, .. } => chost,
                other => panic!("不该收到其它帧: {other:?}"),
            };
            assert_eq!(chost.as_deref(), None, "未入圈那一发不许带键（线上形状与旧版本逐字相同）: {f:?}");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// M5d 钉（发现腿·入向）：对端申报的圈子主机名要落到登记表那一行并随 Device 出界——
    /// 前端认「这就是我已在圈子里看见的那台设备」只有这个键能做（局域网 host 每安装唯一，
    /// 显示名用户可以撞、`ip` 会变、`virtual_ipv4` 与 `dev-N` 同出一个序数不是独立信息）。
    /// 旧对端不申报 → 行上是 `None` → 前端不并（退回今天那两个节点，而不是并错）。
    #[tokio::test]
    async fn observed_circle_host_lands_on_the_device_row() {
        let d = tmp_dir("chost-in");
        let a = start_disc(&d, Duration::from_millis(50)).await;
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "lan-b".into(),
            disp: "B".into(),
            chost: Some("dev-3".into()),
            uid: None,
        });
        raw.send_to(&ping, a.local_addr()).await.unwrap();
        let got = tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if let Some(x) = a.registry_snapshot().iter().find(|x| x.hostname == "lan-b") {
                    return x.clone();
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("lan-b 应随 ping 入表");
        assert_eq!(got.circle_host.as_deref(), Some("dev-3"), "申报进来的键要挂在设备行上");
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn scan_marks_non_responders_offline() {
        let d = tmp_dir("scan");
        let disc = start_disc(&d, Duration::from_millis(80)).await;
        // 预置一台「曾上线」的设备：它不应答任何 ping（scan_local 不发帧），扫描收口必须把它落线下
        disc.upsert_test("lan-ghost", "lan-ghost", "127.0.0.1", 7445);
        let after = disc.scan_local().await;
        assert!(after.iter().any(|x| x.hostname == "lan-ghost" && !x.online));
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn oversized_host_is_dropped_without_reply() {
        let d = tmp_dir("keymax");
        let a = start_disc(&d, Duration::from_millis(50)).await;
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "x".repeat(KEY_MAX + 1),
            disp: "灌表".into(),
            chost: None,
            uid: None,
        });
        raw.send_to(&ping, a.local_addr()).await.unwrap();
        let mut buf = [0u8; 2048];
        let e = tokio::time::timeout(Duration::from_millis(200), raw.recv_from(&mut buf)).await;
        assert!(e.is_err(), "超长 host 的 ping 不许有任何回帧（不回 pong 也不回探）");
        assert!(a.registry_snapshot().is_empty(), "超长 host 不许进表");
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn self_ping_is_dropped_without_any_reply_or_registry_entry() {
        let d = tmp_dir("self-ping");
        let a = start_disc(&d, Duration::from_millis(50)).await;
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        // 本机身份就是 test_ident() 的 lan-a：广播回环会把自己那帧 Ping 送回自己
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "lan-a".into(),
            disp: "A".into(),
            chost: None,
            uid: None,
        });
        raw.send_to(&ping, a.local_addr()).await.unwrap();
        let mut buf = [0u8; 2048];
        let e = tokio::time::timeout(Duration::from_millis(200), raw.recv_from(&mut buf)).await;
        assert!(e.is_err(), "自影 ping 不许有任何回帧（既不 pong 自己也不回探自己）");
        assert!(
            a.registry_snapshot().iter().all(|x| x.hostname != "lan-a"),
            "本机自己不许进局域网登记表（M3a 真机逼出的自影节点）",
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn self_pong_does_not_enter_registry() {
        let d = tmp_dir("self-pong");
        let a = start_disc(&d, Duration::from_millis(50)).await;
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let pong = proto::udp_encode(&proto::LanFrame::Pong {
            v: proto::PROTO_V1,
            host: "lan-a".into(),
            disp: "A".into(),
            ip: "127.0.0.1".into(),
            tcp: 7445,
            chost: None,
            uid: None,
        });
        raw.send_to(&pong, a.local_addr()).await.unwrap();
        let mut buf = [0u8; 2048];
        let e = tokio::time::timeout(Duration::from_millis(200), raw.recv_from(&mut buf)).await;
        assert!(e.is_err(), "pong 臂本就不回帧，自影过滤也不许改变这件事");
        assert!(a.registry_snapshot().iter().all(|x| x.hostname != "lan-a"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn bye_flips_offline_and_emits_device_event() {
        let d = tmp_dir("bye");
        let (tx, mut rx) = tokio::sync::broadcast::channel(16);
        let disc = Discovery::start_for(
            FriendStore::open(&d),
            "127.0.0.1:0".parse().unwrap(),
            7445,
            Duration::from_millis(50),
            test_ident(),
            test_chost(),
            tx,
        )
        .await
        .unwrap();
        let raw = UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
        let ping = proto::udp_encode(&proto::LanFrame::Ping {
            v: proto::PROTO_V1,
            host: "lan-b".into(),
            disp: "B".into(),
            chost: None,
            uid: None,
        });
        raw.send_to(&ping, disc.local_addr()).await.unwrap();
        // 排干 ping 触发的两帧回包（pong + 回探），事件则收 Device(online) 一条
        let mut buf = [0u8; 2048];
        for _ in 0..2 {
            raw.recv_from(&mut buf).await.unwrap();
        }
        let ev = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await.unwrap().unwrap();
        assert!(matches!(ev, LanEvent::Device(x) if x.hostname == "lan-b" && x.online));

        let bye = proto::udp_encode(&proto::LanFrame::Bye { v: proto::PROTO_V1, host: "lan-b".into() });
        raw.send_to(&bye, disc.local_addr()).await.unwrap();
        let ev = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await.unwrap().unwrap();
        assert!(matches!(ev, LanEvent::Device(x) if x.hostname == "lan-b" && !x.online),
            "Bye 必须即时落线并推事件，不等下一次扫描");
        std::fs::remove_dir_all(&d).ok();
    }
}
