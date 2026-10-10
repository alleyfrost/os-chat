use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::native_cli_instance_manager;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// 与 loopback.rs 现文件一致（探针宁复制不抽象，不建共享模块）。
// 注意：brief 原文的 CFG 缺少 [flags] no_tun = true——Task 2 已验证非 root macOS
// 无此标志实例直接起不来，故以 loopback.rs 为准（carry-over 1）。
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

#[derive(Parser)]
struct Args {
    #[arg(long)]
    role: String, // "listener" | "dialer"
    #[arg(long, default_value_t = 1024)]
    size_mb: u64,
    #[arg(long)]
    reconnect_test: bool,
}

fn hex32(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[tokio::main]
async fn main() -> Result<()> {
    // 诊断辅助：仅在 RUST_LOG 设置时输出 easytier 内部 tracing，不影响验证逻辑
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    if args.role != "listener" && args.role != "dialer" {
        anyhow::bail!("unknown role {:?}, expected listener|dialer", args.role);
    }

    let manager = native_cli_instance_manager();
    let cfg = if args.role == "listener" { CFG_A } else { CFG_B };
    let id = manager.run_network_instance(
        TomlConfigLoader::new_from_str(cfg)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    let inst = manager.instance(id).expect("instance");

    // carry-over 3：data_plane_tcp_bind 不等待 runtime ready（Task 2 已验证）。
    // listener 在 bind 前轮询 is_ready()/latest_error()；dialer 由下方 connect 重试循环隐含处理。
    if args.role == "listener" {
        let t_ready = Instant::now();
        while !inst.is_ready() {
            if let Some(e) = inst.latest_error() {
                anyhow::bail!("instance failed to start: {e}");
            }
            if t_ready.elapsed() > Duration::from_secs(30) {
                anyhow::bail!("instance not ready in 30s");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        println!("[listener] instance running in {:?}", t_ready.elapsed());
    }

    let t0 = Instant::now();
    let mut hasher = Sha256::new();
    if args.role == "listener" {
        let mut listener = inst
            .data_plane_tcp_bind(10022, Duration::from_secs(15))
            .await?;
        println!("[listener] bound 10022, waiting...");
        let (mut stream, peer) = listener.accept().await?;
        println!("[listener] accepted {peer}");
        let mut buf = vec![0u8; 1 << 20];
        loop {
            // EOF（read==0）由 dialer 侧 shutdown() 产生（carry-over 2）
            let n = stream.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    } else {
        let dst: SocketAddr = "10.77.0.1:10022".parse()?;
        let mut stream = None;
        for i in 0..30 {
            match inst.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
                Ok(s) => {
                    stream = Some(s);
                    break;
                }
                Err(e) => {
                    println!("[dialer] attempt {i}: {e:?}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
        let mut stream = stream.expect("connect failed after 30 attempts");
        println!("[dialer] connected to {dst} after {:?}", t0.elapsed());
        let chunk = vec![7u8; 1 << 20];
        for _ in 0..args.size_mb {
            hasher.update(&chunk);
            stream.write_all(&chunk).await?;
        }
        stream.flush().await?;
        // carry-over 2（Task 2 实测结论）：必须 shutdown 发出 FIN，对端 read 才会返回 0；
        // 只 flush 会让 listener 永远等不到 EOF。
        stream.shutdown().await?;

        // --reconnect-test: 完成首轮传输后，模拟对端断流→重试→再次小流量
        if args.reconnect_test {
            // 半关闭后再来一个 ping，然后人为制造断流（listener 被 kill 由脚本负责）
            let mut listener_dead = false;
            for i in 0..30 {
                if listener_dead {
                    break;
                }
                let dst: SocketAddr = "10.77.0.1:10022".parse()?;
                match inst.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
                    Ok(mut s) => {
                        s.write_all(b"ping").await?;
                        // brief 原文缺 shutdown：不加则 listener 读满 "ping" 后等不到 EOF
                        // （与 Task 2/3 结论一致），这里修正（见 task-4-report）。
                        s.shutdown().await?;
                        println!("[dialer] reconnect attempt {i} OK, sent ping");
                        listener_dead = true; // 一轮验证即可，断流场景由外部 kill 触发
                    }
                    Err(e) => {
                        println!("[dialer] reconnect attempt {i}: {e:?}");
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
        }
    }

    let secs = t0.elapsed().as_secs_f64();
    // carry-over 4：finalize().into() 得到 [u8; 32]（sha2 Output 不是数组，Task 2 已验证）
    let sha: [u8; 32] = hasher.finalize().into();
    // sha 一致性由 two_process.sh 层面 grep 比对（两进程无法互相 ensure!，Task 2 审查决议）
    println!(
        "[{}] sha256={} {:.1} MB/s ({}MB in {:.1}s)",
        args.role,
        hex32(&sha),
        args.size_mb as f64 / secs,
        args.size_mb,
        secs
    );
    Ok(())
}
