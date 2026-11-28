//! M5 局域网面：发现（UDP）+ 直连（TCP）+ 互联好友表。
//! 与圈子数据面（osnet/easytier）物理隔离：自己的 0.0.0.0 套接字，不经 Transport 抽象
//! （osnet TcpTransport 只绑 localhost，语义也不同——这里对端是局域网上的陌生机器）。

pub mod broadcast;
pub mod direct;
pub mod discovery;
pub mod friends;
pub mod proto;

use std::env;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use osshare::store::{InboxRow, Store};

use crate::state::lock;
use direct::DirectServer;
use discovery::{Device, Discovery};
use friends::FriendStore;

/// LAN 面的单一事件流（supervisor 的泵订阅这一条，映射成三条 IPC 事件）。
/// Declined 不设变体：发送侧失败由命令返回值给（spec §7 只有 device/pending/invite 三条事件，
/// 本地拒绝是 UI 自己发起的，无需回声）。
#[derive(Clone)]
pub enum LanEvent {
    Device(discovery::Device),
    Pending(PendingMeta),
    Invite(InviteMeta),
    InboxRow(InboxRow),
}

/// 待确认消息的元数据（`lan:pending` 事件的载荷：弹窗只消费这些，字节体在服务端 tmp）。
#[derive(Clone, Debug)]
pub struct PendingMeta {
    pub id: String,
    pub host: String,
    pub disp: String,
    pub kind: String,
    pub name: Option<String>,
    pub size: i64,
}

/// 入圈邀请（`lan:invite` 事件的载荷；code 是 6 位匹配码——这是它唯一一次跨 IPC，
/// 只进弹窗文案，不落日志不进存储）。
#[derive(Clone, Debug)]
pub struct InviteMeta {
    pub host: String,
    pub disp: String,
    pub network_name: String,
    pub code: String,
}

/// 环境变量口径与 osshare::wire::Timeouts::from_env 同源：解析失败回落默认，绝不 panic。
fn env_u16(key: &str, default: u16) -> u16 {
    env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn env_ms(key: &str, default: u64) -> Duration {
    env::var(key)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or_else(|| Duration::from_millis(default))
}

/// UDP 发现口（默认 7444）：广播目的端口，也是好友单播刷新的目的端口——
/// 所有实例监听同一个约定端口；pong 里播报的 `tcp` 才是各实例的真实直连口。
pub fn lan_udp_port() -> u16 {
    env_u16("OSCHAT_LAN_UDP_PORT", 7444)
}

/// 直连 TCP 口的默认值（7445）。生产上 DirectServer 先绑定、把实际口经 pong 播报出去；
/// 此常量只用于「由 Ping 登记、还没见过其 pong 的陌生设备」的端口猜测（pong 到达即修正）。
pub fn lan_tcp_port() -> u16 {
    env_u16("OSCHAT_LAN_TCP_PORT", 7445)
}

/// 一轮扫描的收集窗：发出 ping 后等这么久收口，把本轮未应答者置离线。
pub fn scan_wait() -> Duration {
    env_ms("OSCHAT_LAN_SCAN_MS", 3000)
}

/// 服务端等用户点确认的上限（spec §5.1：60s，one-shot timeout，超时=拒绝）。
pub fn confirm_wait() -> Duration {
    env_ms("OSCHAT_LAN_CONFIRM_MS", 60_000)
}

/// 发送端等 ack 的上限：**定死 75s**——必须覆盖对端 60s 确认窗 + 余量。
/// 不复用 `Timeouts`：发送方在用户还没点确认前就先超时是协议矛盾（spec §5.1）。
pub fn ack_wait() -> Duration {
    env_ms("OSCHAT_LAN_ACK_MS", 75_000)
}

pub const LAN_NOT_READY: &str = "局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试";
pub const NO_LAN_TARGET: &str = "还不认识这台设备——先点扫描，找到它再操作";
/// M4d（I6）：缺口是「本机盘上没有匹配码」——能发邀请的是手里有码的设备，不是某个身份。
/// （旧文案写成「只有圈主能邀请」，I6 放宽服务端权限面后那就是假话。）
pub const NO_LOCAL_CODE_INVITE: &str = "这台设备上没有保存匹配码，发不了入圈邀请；请把匹配码口头告诉对方，让对方加入";
const PENDING_GONE: &str = "这条待确认消息已经不在了（超时或被清理）";

static LAN_ID: AtomicU64 = AtomicU64::new(0);

/// 直连消息 id：`{prefix}-{pid:x}-{seq:x}-{now_ms}`——无 '/'、无空格，过 `Store::check_id`；
/// pid 防跨进程撞号（两台测试实例同毫秒），seq 防同进程撞号。
fn next_id(prefix: &str) -> String {
    format!(
        "{prefix}-{:x}-{:x}-{}",
        std::process::id(),
        LAN_ID.fetch_add(1, Ordering::Relaxed),
        osshare::store::now_ms()
    )
}

/// LAN 面聚合体：发现（UDP）+ 直连（TCP）+ 好友表，一条事件流对外。
/// 身份 `(host, display_name)` 是**一颗共享 Arc**——Discovery 与 DirectServer 各持克隆，
/// `set_display_name` 写一次两边同时可见（hello/pong/ping 播报的永远是最新身份）。
/// host 段来自 `FriendStore::identity()`：每安装唯一，入圈/改名都不动它（圈子主机名只在圈内唯一，
/// 拿它当 LAN 身份会让不同圈子的同名设备互相认成自己）。
pub struct LanService {
    disc: Arc<Discovery>,
    direct: Arc<DirectServer>,
    pub friends: Arc<FriendStore>,
    tx: tokio::sync::broadcast::Sender<LanEvent>,
    identity: Arc<Mutex<(String, String)>>,
}

impl LanService {
    /// 生产入口：UDP/TCP 都绑 0.0.0.0 的约定口。绑定失败原样 String 上抛——
    /// 调用方（supervisor::launch）把它降级成一条 warn，圈子装配不受牵连（spec §9）。
    pub async fn start(dir: &Path, store: Arc<Store>) -> Result<Arc<Self>, String> {
        Self::start_for(
            dir,
            store,
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, lan_udp_port())),
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, lan_tcp_port())),
            scan_wait(),
        )
        .await
    }

    /// 测试缝：bind 口与扫描窗由调用方给（`127.0.0.1:0` + 短窗）。
    /// 次序钉：**DirectServer 先绑**——拿到实际 TCP 口才能塞进 Discovery 的 pong 播报。
    pub async fn start_for(
        dir: &Path,
        store: Arc<Store>,
        udp_bind: SocketAddr,
        tcp_bind: SocketAddr,
        wait: Duration,
    ) -> Result<Arc<Self>, String> {
        let friends = FriendStore::open(dir);
        let identity = Arc::new(Mutex::new(friends.identity()));
        let circle_host = Arc::new(Mutex::new(None));
        let (tx, _) = tokio::sync::broadcast::channel(64);
        let (direct, tcp_port) =
            DirectServer::start(store, tx.clone(), tcp_bind, confirm_wait()).await?;
        let disc = Discovery::start_for(
            friends.clone(),
            udp_bind,
            tcp_port,
            wait,
            identity.clone(),
            circle_host,
            tx.clone(),
        )
        .await?;
        Ok(Arc::new(Self { disc, direct, friends, tx, identity }))
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<LanEvent> {
        self.tx.subscribe()
    }

    /// 一轮完整扫描（await 到即收口完成）；命令侧的 scanning 标志随返回清除。
    pub async fn scan(&self) -> Vec<Device> {
        self.disc.scan().await
    }

    pub fn snapshot(&self) -> Vec<Device> {
        self.disc.registry_snapshot()
    }

    /// 入圈/重命名后同步显示名（bootstrap 成功尾 + launch 读配置时）。
    /// 只写 Discovery 侧——内部同时落好友表持久化与共享 Arc。host 段不在参数里：**它不可变**。
    pub fn set_display_name(&self, disp: &str) {
        self.disc.set_display_name(disp);
    }

    /// M5d：同步本机**圈子面**主机名（`dev-N`），随 ping/pong 播给局域网对端做跨平面合并的键。
    /// `None` = 当前不在圈里 → 不播 → 对端撤回合并。调用方是 supervisor 的三处身份同步点
    /// （launch 读配置 / bootstrap 成功尾 / relaunch_lan）与退圈拆除——见 `supervisor.rs`。
    pub fn set_circle_host(&self, chost: Option<String>) {
        self.disc.set_circle_host(chost);
    }

    /// 注入本机设备唯一码（supervisor launch 解析后调一次）。此后每帧 ping/pong 带上它。
    pub fn set_device_uid(&self, uid: &str) {
        self.disc.set_device_uid(uid.to_string());
    }

    /// 改名后即时公告：对本网段发一次 ping，同 LAN 对端毫秒级拿到新显示名（不依赖圈子/服务端）。
    pub async fn announce(&self) {
        self.disc.announce().await;
    }

    fn ident(&self) -> (String, String) {
        lock(&self.identity).clone()
    }

    /// 互联 = 常驻直连好友：写好友表（add 内部即持久化）→ 登记表刷 friend 旗标 → 发一条 Device 事件。
    /// 同步（无网络 IO）：两张表都是本地内存/文件操作，没有任何 await 可做的理由。
    pub fn interconnect(&self, host: &str) -> Result<Device, String> {
        let d = self.disc.registry_get(host).ok_or(NO_LAN_TARGET.to_string())?;
        self.friends.add(&d.hostname, &d.display_name, &d.ip);
        self.disc.registry_sync_friends(&self.friends.list());
        let out = self.disc.registry_get(host).ok_or(NO_LAN_TARGET.to_string())?;
        let _ = self.tx.send(LanEvent::Device(out.clone()));
        Ok(out)
    }

    pub fn unfriend(&self, host: &str) {
        self.friends.remove(host);
        self.disc.registry_sync_friends(&self.friends.list());
        if let Some(d) = self.disc.registry_get(host) {
            let _ = self.tx.send(LanEvent::Device(d));
        }
    }

    /// 直发文本。注意拨的是 `d.tcp`（对端 pong 播报的实际直连口），**不是**本机的监听口——
    /// 计划骨架里写的 self.tcp_port 是缺陷：那会拨到自己身上。
    pub async fn send_text(&self, host: &str, body: String) -> Result<(), String> {
        let d = self.disc.registry_get(host).ok_or(NO_LAN_TARGET.to_string())?;
        DirectServer::send_text(&d.ip, d.tcp, self.ident(), next_id("lt"), body, ack_wait()).await
    }

    /// 回包是**帧上申报的那个名字**（§25.4 ①）：发送方的卡片要显示线上名，
    /// 而线上名只有这里知道——Android 暂存会按已有文件去重改名，路径尾段只是占位。
    pub async fn send_file(&self, host: &str, path: PathBuf) -> Result<String, String> {
        let d = self.disc.registry_get(host).ok_or(NO_LAN_TARGET.to_string())?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        DirectServer::send_file(&d.ip, d.tcp, self.ident(), next_id("lf"), path, name.clone(), ack_wait()).await?;
        Ok(name)
    }

    pub fn decide_pending(&self, id: &str, accept: bool) -> Result<(), String> {
        if self.direct.decide(id, accept) {
            Ok(())
        } else {
            Err(PENDING_GONE.to_string())
        }
    }

    /// 入圈邀请：走直连通道推 Invite 帧；ack 只代表送达（对方弹窗已弹），决策不回传（spec §5.4）。
    pub async fn invite(&self, host: &str, network_name: String, code: String) -> Result<(), String> {
        let d = self.disc.registry_get(host).ok_or(NO_LAN_TARGET.to_string())?;
        DirectServer::send_invite(&d.ip, d.tcp, self.ident(), network_name, code, ack_wait()).await
    }

    /// 退出告别（shutdown 首段）：广播 Bye，尽力而为。
    pub fn bye(&self) {
        self.disc.bye();
    }

    /// 测试缝：登记表里挂一台设备（带对端**实际** tcp 口——`:0` 绑定下 7445 的猜值是错的）。
    #[cfg(test)]
    pub fn registry_test_inject(&self, host: &str, disp: &str, ip: &str, tcp: u16) {
        self.disc.upsert_test(host, disp, ip, tcp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osshare::store::{Opened, Store};
    use std::time::Duration;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("os-lan-svc-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn lan_service_binds_ephemeral_and_snapshot_maps_friend() {
        let d = tmp_dir("svc");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let svc = LanService::start_for(
            &d,
            Arc::new(store),
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
        // 互联 = 写好友表 + friend 旗标 + Device 事件（快照计数不重复登记）
        svc.registry_test_inject("lan-9", "Nine", "127.0.0.1", 7445);
        let dev = svc.interconnect("lan-9").unwrap();
        assert!(dev.friend);
        assert_eq!(svc.snapshot().iter().filter(|x| x.hostname == "lan-9" && x.friend).count(), 1);
        // 好友重开可见（sync_friends 在建发现面时就补表，不等扫描）
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let svc2 = LanService::start_for(
            &d,
            Arc::new(store),
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
        assert!(svc2.snapshot().iter().any(|x| x.hostname == "lan-9" && x.friend));
        // 解除互联：好友表与登记表不许漂移
        svc2.unfriend("lan-9");
        assert!(!svc2.friends.is_friend("lan-9"));
        assert!(svc2
            .snapshot()
            .iter()
            .filter(|x| x.hostname == "lan-9")
            .all(|x| !x.friend));
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn invite_delivers_network_name_and_code_verbatim() {
        // 接收端：一台裸 DirectServer（ephemeral 口），Invite 事件逐字断言
        let dr = tmp_dir("inv-r");
        let Opened { store, .. } = Store::open(&dr).await.unwrap();
        let (tx, mut rx) = tokio::sync::broadcast::channel(16);
        let (_srv, port) = direct::DirectServer::start(
            Arc::new(store),
            tx.clone(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        // 邀请端：LanService，登记表里挂上接收端的**实际** ephemeral 口（pong 播报的就是它）
        let di = tmp_dir("inv-i");
        let Opened { store, .. } = Store::open(&di).await.unwrap();
        let svc = LanService::start_for(
            &di,
            Arc::new(store),
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
        // 邀请端的身份：host 走 Hello 申报（Invite 帧里重复的 host 不是权威源）。
        // 未入圈的裸服务也必须有身份——host 为空会被对端按 `host.is_empty()` 丢弃，
        // 于是「没进圈的设备在局域网面上根本看不见」（M5c-A 顺带治掉的缺陷）。
        svc.set_display_name("I");
        let (my_host, my_disp) = svc.ident();
        assert!(!my_host.is_empty() && my_host.starts_with("lan-"), "裸启动的自带设备号：{my_host}");
        assert_eq!(my_disp, "I");
        // 未认识的设备 → NO_LAN_TARGET（先于任何网络 IO）
        assert_eq!(
            svc.invite("ghost", "oschat-aaaa1111".into(), "123456".into()).await.unwrap_err(),
            NO_LAN_TARGET
        );
        svc.registry_test_inject("lan-r", "R", "127.0.0.1", port);
        svc.invite("lan-r", "oschat-aaaa1111".into(), "123456".into())
            .await
            .unwrap();
        let got = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let LanEvent::Invite(i) = rx.recv().await.unwrap() {
                    return i;
                }
            }
        })
        .await
        .expect("Invite 事件必须到达接收端");
        assert_eq!(got.network_name, "oschat-aaaa1111");
        assert_eq!(got.code, "123456", "匹配码逐字过线——它只这一次跨 IPC（弹窗文案），不落日志");
        assert_eq!(got.host, my_host, "host 取邀请端 Hello 申报的身份（每安装唯一号，不是圈子主机名）");
        assert_eq!(got.disp, "I");
        std::fs::remove_dir_all(&dr).ok();
        std::fs::remove_dir_all(&di).ok();
    }

    /// §25.4 ①：发送侧要把**申报上线的那个数名字**回传。
    /// 卡片的占位名由路径推，而真正进收件方目录的名字是 Rust 取的这一个（Android 暂存还会去重改名）——
    /// 只有回传，前端才有单一源可覆盖，否则「卡片名 ≠ 线上名」这一族缺陷修不掉。
    #[tokio::test]
    async fn send_file_returns_the_name_declared_on_the_wire() {
        let dr = tmp_dir("name-r");
        let Opened { store, .. } = Store::open(&dr).await.unwrap();
        let (tx, mut rx) = tokio::sync::broadcast::channel(16);
        let (srv, port) = direct::DirectServer::start(
            Arc::new(store),
            tx,
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let di = tmp_dir("name-i");
        let Opened { store, .. } = Store::open(&di).await.unwrap();
        let svc = LanService::start_for(
            &di,
            Arc::new(store),
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
        svc.set_display_name("I");
        svc.registry_test_inject("lan-r", "R", "127.0.0.1", port);
        let src = di.join("m4i-u104b.txt");
        std::fs::write(&src, b"hello lan\n").unwrap();

        let mut fut = std::pin::pin!(svc.send_file("lan-r", src));
        // 确认门在收件侧：先把 pending 捞出来，发送侧才可能拿到 ack
        let pend = loop {
            tokio::select! {
                r = &mut fut => panic!("用户还没确认，发送侧不该先返回: {r:?}"),
                ev = rx.recv() => {
                    if let Ok(LanEvent::Pending(p)) = ev {
                        break p;
                    }
                }
            }
        };
        assert_eq!(pend.name.as_deref(), Some("m4i-u104b.txt"), "帧上申报的名字");
        assert!(srv.decide(&pend.id, true));
        let got = tokio::time::timeout(Duration::from_secs(5), &mut fut).await.unwrap().unwrap();
        assert_eq!(got, "m4i-u104b.txt", "回传的名字就是线上申报的那一个");
        std::fs::remove_dir_all(&dr).ok();
        std::fs::remove_dir_all(&di).ok();
    }
}
