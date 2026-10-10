use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::native_cli_instance_manager;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// Task 2（R2 决策门）：验证「无 [network_identity] 的 hub」能否被带身份的 client 穿线，
// 以及异网 client 是否被数据面拒绝。探针风格照抄 node.rs（宁复制不抽象，不命名 facade 类型）。
// CFG_HUB / cfg_client 为 brief Step 1 模板原文；[flags] no_tun = true 必填（M0 已验证，
// 非 root macOS 缺失则实例直接起不来）。

const CFG_HUB: &str = r#"
hostname = "hub"
instance_name = "hub"
listeners = ["tcp://0.0.0.0:11010"]

[flags]
no_tun = true
"#;

fn cfg_client(net: &str, id: u8) -> String {
    format!(r#"
hostname = "cli-{id}"
instance_name = "cli-{id}"
ipv4 = "10.77.0.{id}/24"
peer = [{{ uri = "tcp://127.0.0.1:11010" }}]

[flags]
no_tun = true

[network_identity]
network_name = "{net}"
network_secret = "preflight-secret"
"#)
}

// isolate：另一个网络（--net m1-iso），ipv4 10.77.0.9/24，peer 指同一 hub。
fn cfg_isolate(net: &str) -> String {
    format!(r#"
hostname = "iso"
instance_name = "iso"
ipv4 = "10.77.0.9/24"
peer = [{{ uri = "tcp://127.0.0.1:11010" }}]

[flags]
no_tun = true

[network_identity]
network_name = "{net}"
network_secret = "preflight-secret"
"#)
}

#[derive(Parser)]
struct Args {
    #[arg(long)]
    role: String, // "hub" | "client" | "isolate"
    #[arg(long, default_value = "m1-preflight")]
    net: String,
    #[arg(long)]
    id: Option<u8>, // client role 必填：1|2
    #[arg(long, default_value_t = 0)]
    send_mb: u64, // >0 时 client 作发送侧，连对端 10.77.0.1:10022 传 send_mb MB
}

fn hex32(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[tokio::main]
async fn main() -> Result<()> {
    // 诊断辅助：仅在 RUST_LOG 设置时输出 easytier 内部 tracing，不影响验证逻辑（同 node.rs）
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let manager = native_cli_instance_manager();

    // role -> 配置（hub 无 network_identity，isolate 走 cfg_isolate）
    let cfg = match args.role.as_str() {
        "hub" => CFG_HUB.to_string(),
        "client" => {
            let id = args.id.filter(|i| *i == 1 || *i == 2).ok_or_else(|| {
                anyhow::anyhow!("client role requires --id 1|2, got {:?}", args.id)
            })?;
            cfg_client(&args.net, id)
        }
        "isolate" => cfg_isolate(&args.net),
        other => anyhow::bail!("unknown role {other:?}, expected hub|client|isolate"),
    };

    // facade 启动 + is_ready()/latest_error() 轮询：原样复制 node.rs:69-91 已验证写法
    let id = manager.run_network_instance(
        TomlConfigLoader::new_from_str(&cfg)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    let inst = manager.instance(id).expect("instance");
    let t_ready = Instant::now();
    while !inst.is_ready() {
        if let Some(e) = inst.latest_error() {
            anyhow::bail!("{} instance failed to start: {e}", args.role);
        }
        if t_ready.elapsed() > Duration::from_secs(30) {
            anyhow::bail!("{} instance not ready in 30s", args.role);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    println!("[{}] instance running in {:?}", args.role, t_ready.elapsed());

    match args.role.as_str() {
        "hub" => {
            // 就绪后长驻，由脚本 kill
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
        "client" => {
            let cid = args.id.unwrap(); // 上面已校验 1|2
            if args.send_mb > 0 {
                // 发送侧：连对端（client-1 = 10.77.0.1）的 10022，重试循环照抄 node.rs dialer
                let dst: SocketAddr = "10.77.0.1:10022".parse()?;
                let mut stream = None;
                for i in 0..30 {
                    match inst.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
                        Ok(s) => {
                            stream = Some(s);
                            break;
                        }
                        Err(e) => {
                            println!("[client-{cid}] connect attempt {i}: {e:?}");
                            tokio::time::sleep(Duration::from_secs(2)).await;
                        }
                    }
                }
                let mut stream =
                    stream.ok_or_else(|| anyhow::anyhow!("client-{cid} connect failed after 30 attempts"))?;
                println!("[client-{cid}] connected to {dst}");
                let mut hasher = Sha256::new();
                let chunk = vec![9u8; 1 << 20];
                for _ in 0..args.send_mb {
                    hasher.update(&chunk);
                    stream.write_all(&chunk).await?;
                }
                stream.flush().await?;
                // node.rs carry-over 2：必须 shutdown 发 FIN，否则接收侧永远等不到 EOF
                stream.shutdown().await?;
                let sha: [u8; 32] = hasher.finalize().into();
                println!("CLIENT-{cid}-SENT sha256={}", hex32(&sha));
            } else {
                // 接收侧：只 bind 10022 收流，EOF 后打印 CLIENT-<id>-GOT sha256=<hex>
                let mut listener = inst.data_plane_tcp_bind(10022, Duration::from_secs(15)).await?;
                println!("[client-{cid}] bound 10022, waiting...");
                let (mut stream, peer) = listener.accept().await?;
                println!("[client-{cid}] accepted {peer}");
                let mut hasher = Sha256::new();
                let mut buf = vec![0u8; 1 << 20];
                loop {
                    let n = stream.read(&mut buf).await?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                }
                let sha: [u8; 32] = hasher.finalize().into();
                println!("CLIENT-{cid}-GOT sha256={}", hex32(&sha));
            }
        }
        "isolate" => {
            // 等 peer→hub 组网稳定再判定，避免把「还没连上 hub」误判成「被隔离」
            tokio::time::sleep(Duration::from_secs(3)).await;
            let dst: SocketAddr = "10.77.0.1:10022".parse()?;
            // 一次性 connect，5s 超时：失败=隔离生效（exit 0）；连上=泄漏（exit 1）
            match inst.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
                Err(e) => {
                    println!("ISOLATE-OK {e:?}");
                }
                Ok(mut s) => {
                    let _ = s.write_all(b"isolate-leak-probe").await;
                    println!(
                        "ISOLATE-LEAK connected to {dst} from different network {:?}",
                        args.net
                    );
                    std::process::exit(1);
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}
