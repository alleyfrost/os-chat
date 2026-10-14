//! M5 局域网面：发现（UDP）+ 直连（TCP）+ 互联好友表。
//! 与圈子数据面（osnet/easytier）物理隔离：自己的 0.0.0.0 套接字，不经 Transport 抽象
//! （osnet TcpTransport 只绑 localhost，语义也不同——这里对端是局域网上的陌生机器）。

pub mod direct;
pub mod discovery;
pub mod friends;
pub mod proto;

use std::env;
use std::time::Duration;

use osshare::store::InboxRow;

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
