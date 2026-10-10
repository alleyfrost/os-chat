use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::Result;
use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::native_cli_instance_manager;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const CFG_A: &str = r#"
hostname = "probe-a"
instance_name = "probe-a"
ipv4 = "10.77.0.1/24"
listeners = ["tcp://0.0.0.0:21001"]

[flags]
no_tun = true

[network_identity]
network_name = "m0-probe"
network_secret = "m0-probe-secret"
"#;

const CFG_B: &str = r#"
hostname = "probe-b"
instance_name = "probe-b"
ipv4 = "10.77.0.2/24"
peer = [{ uri = "tcp://127.0.0.1:21001" }]

[flags]
no_tun = true

[network_identity]
network_name = "m0-probe"
network_secret = "m0-probe-secret"
"#;

fn pattern_byte(i: u64) -> u8 {
    (i / 4096) as u8
}

async fn send_payload<W: AsyncWriteExt + Unpin>(w: &mut W, mb: u64) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let chunk = vec![0u8; 1 << 20];
    for m in 0..mb {
        let mut c = chunk.clone();
        for (j, b) in c.iter_mut().enumerate() {
            *b = pattern_byte(m * (1 << 20) + j as u64);
        }
        hasher.update(&c);
        w.write_all(&c).await?;
    }
    w.flush().await?;
    // brief 代码缺口补全：recv_payload 以 EOF 为结束条件，发送侧必须 shutdown 发出 FIN，
    // 否则 join! 永远等不到接收完成（实测 1MB/64MB 均死锁于此）。
    w.shutdown().await?;
    println!("[probe] send_payload {mb}MB sent and stream shut down");
    Ok(hasher.finalize().into())
}

async fn recv_payload<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

#[tokio::main]
async fn main() -> Result<()> {
    // 诊断辅助：仅在 RUST_LOG 设置时输出 easytier 内部 tracing，不影响验证逻辑
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let manager = native_cli_instance_manager();
    let id_a = manager.run_network_instance(
        TomlConfigLoader::new_from_str(CFG_A)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    let inst_a = manager.instance(id_a).expect("instance a");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let id_b = manager.run_network_instance(
        TomlConfigLoader::new_from_str(CFG_B)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    let inst_b = manager.instance(id_b).expect("instance b");

    // 实例启动是 spawn 的异步任务，data_plane_tcp_bind 首行 acquire_data_plane_ref() 不做等待；
    // 探针侧轮询 is_ready()（Running 意味着 start_components 已跑完 start_runtime）。
    // 失败时 latest_error() 带出真实启动错误；超时同样硬失败，不放宽判定。
    let t0 = Instant::now();
    while !inst_a.is_ready() || !inst_b.is_ready() {
        if let Some(e) = inst_a.latest_error().or_else(|| inst_b.latest_error()) {
            anyhow::bail!("instance failed to start: {e}");
        }
        if t0.elapsed() > Duration::from_secs(30) {
            anyhow::bail!(
                "instances not ready in 30s (a_ready={}, b_ready={})",
                inst_a.is_ready(),
                inst_b.is_ready()
            );
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    println!("[probe] both instances running in {:?}", t0.elapsed());

    // B 在虚网 IP 10.77.0.2 上监听 10022
    let mut listener = inst_b
        .data_plane_tcp_bind(10022, Duration::from_secs(10))
        .await?;

    // A→B 连接，重试直到打点建立（同机 tcp 直连应秒连）
    let dst: SocketAddr = "10.77.0.2:10022".parse()?;
    let mut stream_ab = None;
    for i in 0..12 {
        match inst_a.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
            Ok(s) => { stream_ab = Some(s); break; }
            Err(e) => {
                println!("[probe] connect attempt {i} failed: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let stream_ab = stream_ab.expect("A->B connect never succeeded");
    println!("[probe] A->B connected");

    // tokio::io::split 返回 (ReadHalf, WriteHalf)：brief 代码顺序笔误，此处取 WriteHalf 作发送侧
    let (_a_read, mut a_write) = tokio::io::split(stream_ab);
    let (accept_res, send_res) = tokio::join!(
        async {
            let (mut s, peer) = listener.accept().await?;
            println!("[probe] B accepted from {peer}");
            recv_payload(&mut s).await
        },
        send_payload(&mut a_write, 64),
    );
    let sha_a_to_b = send_res?;
    let sha_b = accept_res?;
    let sha_match_ab = sha_a_to_b == sha_b;
    println!("[probe] A->B 64MB sha match: {}", sha_match_ab);
    // sha 不一致必须硬失败：PASS 不允许在 match=false 时打印
    anyhow::ensure!(sha_match_ab, "A->B 64MB sha mismatch");

    // B→A 反向流：A 侧监听，B 拨号
    let mut listener_a = inst_a.data_plane_tcp_bind(10023, Duration::from_secs(10)).await?;
    let dst2: SocketAddr = "10.77.0.1:10023".parse()?;
    let mut stream_ba = None;
    for i in 0..12 {
        match inst_b.data_plane_tcp_connect(dst2, Duration::from_secs(5)).await {
            Ok(s) => { stream_ba = Some(s); break; }
            Err(e) => {
                println!("[probe] reverse connect attempt {i} failed: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let stream_ba = stream_ba.expect("B->A connect never succeeded");
    let (_, mut b_write) = tokio::io::split(stream_ba);
    let (accept2, send2) = tokio::join!(
        async {
            let (mut s, _) = listener_a.accept().await?;
            recv_payload(&mut s).await
        },
        send_payload(&mut b_write, 64),
    );
    let sha_b_to_a = send2?;
    let sha_a_recv = accept2?;
    let sha_match_ba = sha_b_to_a == sha_a_recv;
    println!("[probe] B->A 64MB sha match: {}", sha_match_ba);
    anyhow::ensure!(sha_match_ba, "B->A 64MB sha mismatch");
    println!("[probe] LOOPBACK PASS");
    Ok(())
}
