//! 集成测试公用小工具：真实端口预留（TcpTransport::bind 需要显式端口）+ 互不撞的临时目录。

#![allow(dead_code)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use osshare::outbox::PeerResolver;

/// 借内核分配一个空闲端口随即释放。TOCTOU 窗口在同机单脚本纪律下可接受
/// （M1 骨架的 lsof 预检是同族做法）。
pub fn reserve_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

/// 每个测试一个唯一临时目录：同一 test binary 内的 `#[tokio::test]` 是并发跑的，
/// 只用 `process::id()` 会让多个 node() 撞进同一个 SQLite/tmp 目录。
pub fn temp_dir(prefix: &str) -> std::path::PathBuf {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("oschat-{prefix}-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&p).ok();
    p
}

pub const FAST: Duration = Duration::from_millis(400);

pub fn fast_timeouts() -> osshare::wire::Timeouts {
    osshare::wire::Timeouts { write: FAST, idle: Duration::from_secs(5), dial: FAST }
}

/// 等 accept 环真的完成 bind。brief 脚手架未覆盖的竞态：tokio 对已关闭端口的
/// `TcpStream::connect` 在回环上**立即**拿 ECONNREFUSED、不产生 await 点——
/// `ShareServer::start_with` 刚 spawn 的 accept 任务还没被调度 bind，测试的 dial
/// 就当场失败（全组 Connection refused）。固定 sleep 在同 binary 并发测试下不可靠，
/// 故用 poll-connect 探针：连上即弃（server 端握手读到 EOF 正常收尾，不占 permit）。
pub async fn wait_listening(port: u16) {
    let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("listener not ready on port {port}");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// 独立哈希参考值：测试侧自己算 sha 才能审生产侧（`client::hash_file` 不能自己证自己）。
pub fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// 可运行时翻在线/离线的假名单（真 roster 要 intro-svc，单元层不该起服务器）。
/// Task 7 先写在 outbox.rs 里，Task 9 的 Mesh 也要它 → 集中到这里，只此一份。
pub struct FakeResolver {
    peers: Mutex<HashMap<String, Option<SocketAddr>>>,
}

impl FakeResolver {
    pub fn new(list: &[(&str, Option<SocketAddr>)]) -> Arc<Self> {
        let peers = list
            .iter()
            .map(|(h, a)| (h.to_string(), *a))
            .collect::<HashMap<_, _>>();
        Arc::new(Self { peers: Mutex::new(peers) })
    }
    /// `None` = 在名单里但不可达（离线）；`Some(addr)` = 上线。
    pub fn set(&self, host: &str, addr: Option<SocketAddr>) {
        self.peers.lock().unwrap().insert(host.to_string(), addr);
    }
}

impl PeerResolver for FakeResolver {
    fn resolve(&self, hostname: &str) -> Option<SocketAddr> {
        *self.peers.lock().unwrap().get(hostname)?
    }
    fn hosts(&self) -> Vec<String> {
        let mut v: Vec<String> = self.peers.lock().unwrap().keys().cloned().collect();
        v.sort();
        v
    }
}
