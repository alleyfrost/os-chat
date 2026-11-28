use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::Result;
use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::native_cli_instance_manager;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// Task 2（M0 遗留补验）：真并发全双工——同进程双实例，两条独立 stream 同时双向各 256MB、
// 不同 pattern。M0（loopback.rs）只测过顺序两向，这里补「同时双向」。
// 双实例启动与 ready 轮询照抄 loopback.rs（探针宁复制不抽象）。
// 物理 listener 沿用 21001（与 loopback 同机同法）；虚拟口用 10023/10024，避开 hub 预检的 10022。

const CFG_A: &str = r#"
hostname = "conc-a"
instance_name = "conc-a"
ipv4 = "10.77.0.1/24"
listeners = ["tcp://0.0.0.0:21001"]

[flags]
no_tun = true

[network_identity]
network_name = "m1-concurrent"
network_secret = "preflight-secret"
"#;

const CFG_B: &str = r#"
hostname = "conc-b"
instance_name = "conc-b"
ipv4 = "10.77.0.2/24"
peer = [{ uri = "tcp://127.0.0.1:21001" }]

[flags]
no_tun = true

[network_identity]
network_name = "m1-concurrent"
network_secret = "preflight-secret"
"#;

const MB: u64 = 256;

// sha_of(pattern, mb) 现算：mb 次 1MB vec![p;1<<20] 过 sha2（与发送侧同构造，独立于传输）
fn sha_of(pattern: u8, mb: u64) -> [u8; 32] {
    let mut hasher = Sha256::new();
    let chunk = vec![pattern; 1 << 20];
    for _ in 0..mb {
        hasher.update(&chunk);
    }
    hasher.finalize().into()
}

async fn send_pattern<W: AsyncWriteExt + Unpin>(w: &mut W, pattern: u8, mb: u64) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let chunk = vec![pattern; 1 << 20];
    for _ in 0..mb {
        hasher.update(&chunk);
        w.write_all(&chunk).await?;
    }
    w.flush().await?;
    // loopback.rs 结论：必须 shutdown 发 FIN，接收侧 EOF 语义才成立（只 flush 永不结束读）
    w.shutdown().await?;
    Ok(hasher.finalize().into())
}

async fn recv_to_eof<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<[u8; 32]> {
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

    // 照抄 loopback.rs：bind 前轮询 is_ready()/latest_error()，30s 硬失败不放宽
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
    println!("[conc] both instances running in {:?}", t0.elapsed());

    // 两条独立 stream，口不同（brief Step 2）：
    //   S1（A→B, pattern 0xAB）：A 侧 serve 口 10023、B 拨入；A 在 accept 侧写，B 在 connect 侧读
    //   S2（B→A, pattern 0xCD）：B 侧 serve 口 10024、A 拨入（方向自定，两条口不同）
    let mut listener_a = inst_a.data_plane_tcp_bind(10023, Duration::from_secs(10)).await?;
    let mut listener_b = inst_b.data_plane_tcp_bind(10024, Duration::from_secs(10)).await?;

    // 拨号重试循环照抄 loopback.rs（同机秒连，重试只兜底组网延迟）。
    // loopback 已验证 connect 可先于 accept 完成，两流各自独立建立。
    let dst_a: SocketAddr = "10.77.0.1:10023".parse()?;
    let dst_b: SocketAddr = "10.77.0.2:10024".parse()?;

    let mut s1_b = None; // S1 的 B 侧（B 拨 A:10023）
    for i in 0..12 {
        match inst_b.data_plane_tcp_connect(dst_a, Duration::from_secs(5)).await {
            Ok(s) => { s1_b = Some(s); break; }
            Err(e) => {
                println!("[conc] B->A:10023 connect attempt {i} failed: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let s1_b = s1_b.expect("S1 (B dial 10023) never succeeded");

    let mut s2_a = None; // S2 的 A 侧（A 拨 B:10024）
    for i in 0..12 {
        match inst_a.data_plane_tcp_connect(dst_b, Duration::from_secs(5)).await {
            Ok(s) => { s2_a = Some(s); break; }
            Err(e) => {
                println!("[conc] A->B:10024 connect attempt {i} failed: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let s2_a = s2_a.expect("S2 (A dial 10024) never succeeded");
    println!("[conc] both streams dialed (10023 + 10024)");

    let (s1_a, _) = listener_a.accept().await?;
    let (s2_b, _) = listener_b.accept().await?;
    println!("[conc] both streams accepted");

    // split 出四条半：S1 A 写 / B 读（0xAB），S2 B 写 / A 读（0xCD）
    let (_s1_a_r, mut s1_a_w) = tokio::io::split(s1_a);
    let (mut s1_b_r, _s1_b_w) = tokio::io::split(s1_b);
    let (mut s2_a_r, _s2_a_w) = tokio::io::split(s2_a);
    let (_s2_b_r, mut s2_b_w) = tokio::io::split(s2_b);

    // 四条半（2 发 2 收）try_join! 真并发
    let (sha_ab_send, sha_ab_recv, sha_ba_send, sha_ba_recv) = tokio::try_join!(
        send_pattern(&mut s1_a_w, 0xAB, MB),
        recv_to_eof(&mut s1_b_r),
        send_pattern(&mut s2_b_w, 0xCD, MB),
        recv_to_eof(&mut s2_a_r),
    )?;

    let sha_ab_expect = sha_of(0xAB, MB);
    let sha_ba_expect = sha_of(0xCD, MB);
    anyhow::ensure!(sha_ab_send == sha_ab_recv, "A->B concurrent sha mismatch (send/recv)");
    anyhow::ensure!(sha_ba_send == sha_ba_recv, "B->A concurrent sha mismatch (send/recv)");
    anyhow::ensure!(sha_ab_send == sha_ab_expect, "A->B concurrent sha mismatch");
    anyhow::ensure!(sha_ba_send == sha_ba_expect, "B->A concurrent sha mismatch");

    fn hex32(b: &[u8; 32]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }
    println!("[conc] A->B 0xAB {MB}MB sha256={} (send==recv==sha_of)", hex32(&sha_ab_send));
    println!("[conc] B->A 0xCD {MB}MB sha256={} (send==recv==sha_of)", hex32(&sha_ba_send));
    println!("CONCURRENT PASS (2x256MB simultaneous)");
    Ok(())
}
