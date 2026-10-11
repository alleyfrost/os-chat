//! 集成测试公用小工具：真实端口预留（TcpTransport::bind 需要显式端口）+ 互不撞的临时目录。

#![allow(dead_code)]

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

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
