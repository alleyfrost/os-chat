//! osctl CLI：create / join / code / serve / send / inbox / peers / ping。
//!
//! stdout 只出面向用户的契约行：
//! - create：`circle created` + `code: <6位> (expires <RFC3339 UTC>)`
//! - join：`joined as dev-N <ipv4>`
//! - code refresh：`code: <6位> (expires <RFC3339 UTC>)`；revoke：`code revoked`
//! - serve：事件行 `EVENT <seq> <hostname> online|offline` + 5s 快照 `STATE <host> <display> <online|offline> rtt=<n>ms`
//! - serve --share：`SHARE ready port=7443`（bind 确认后才打）；损坏重建时先 `STORE recovered`。
//!   活体装配（bind 确认/收尾次序）的事实源在 `osshare::plane`（Plan B Task 3），本 bin 只是宿主。
//! - serve --share 事件行：`RECV <seq> <id> <kind> <from> <size> <name|->`（收件）、
//!   `OUT <id> <target> <state> <attempts> <token|-> <sent|->`（outbox 逐设备状态，G6）
//! - peers：表 `HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR`（None 打 `-`）
//! - ping：`pong <hostname> rtt=<n>ms`
//! - send：`QUEUED <id> <kind> <targets>`；`--wait >0` 再打 `RESULT <id> <target> <state> <attempts> <token|-> <sent|->`
//! - inbox：`INBOX ID KIND FROM SIZE RECEIVED_AT READ NAME` + 逐行；`--path <id>` → `BLOB <id> <绝对路径>`
//!
//! 失败一律 stderr 一行中文文案（P4：表驱动映射，绝不透传上游内部错误体）+ exit 1。

mod logging;
mod run;
mod share;

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};
use osshare::config::{data_dir, SavedConfig};
use osshare::onboard;
use osnet::HeartbeatConfig;

#[derive(Parser)]
#[command(name = "osctl", version, about = "oschat 圈子控制命令行")]
struct Args {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 创建圈子（本机成为 owner dev-1）
    Create {
        #[arg(long)]
        name: String,
    },
    /// 用匹配码加入圈子
    Join {
        code: String,
        #[arg(long)]
        name: String,
    },
    /// 匹配码生命周期管理（要用本机盘上保存的匹配码）
    Code {
        #[command(subcommand)]
        action: CodeAction,
    },
    /// 前台常驻组网：事件行 + 5s STATE 快照，SIGTERM/ctrl_c 干净退出。
    /// `--share` 同时挂分享面（7443 接收 + outbox 冲刷 + RECV/OUT 契约行）
    Serve {
        #[arg(long)]
        share: bool,
    },
    /// 入队一份分享（文本或文件）：`osctl send <target|all> [--text <内容> | <path>]`。
    /// 无常驻 serve 时只入队不派发（serve 是唯一拨号者，见 share.rs 头）。
    Send {
        /// `all` 或设备 hostname（dev-N）
        target: String,
        /// 文本内容（与 <path> 二选一）
        #[arg(long)]
        text: Option<String>,
        /// 文件路径（与 --text 二选一）
        path: Option<String>,
        /// 等终态秒数；0=只入队立即返回（G5「离线排队」证明用）
        #[arg(long, default_value_t = 120)]
        wait: u64,
    },
    /// 读本机收件箱（纯 SQLite，不组网）。
    /// 无常驻 serve 时用；`--path <id>` 只打该条 blob 的绝对路径（脚本 sha256 校验用）
    Inbox {
        /// 按来源设备 hostname 过滤
        #[arg(long)]
        peer: Option<String>,
        #[arg(long, default_value_t = 200)]
        limit: u32,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        /// 只打这一条的附件路径
        #[arg(long)]
        path: Option<String>,
    },
    /// 一次性观测：起临时 Osnet 等全员 app_online，打表格后退出。
    /// 无常驻 serve 时用；与本机常驻 serve 不能同虚IP并存（同机勿同跑）
    Peers {
        /// 等待秒数：超时仍有离线设备则 exit 1 + stderr 差值
        #[arg(long, default_value_t = 45)]
        wait: u64,
    },
    /// 一次性观测：临时 Osnet 控制面 ping 指定设备。
    /// 无常驻 serve 时用；与本机常驻 serve 不能同虚IP并存（同机勿同跑）
    Ping {
        hostname: String,
        /// 单次 ping 超时秒数
        #[arg(long, default_value_t = 5)]
        timeout: u64,
        /// 等 link 上线的最长秒数
        #[arg(long, default_value_t = 45)]
        wait: u64,
    },
}

#[derive(Subcommand)]
enum CodeAction {
    /// 重签发匹配码（新码 + 新 24h）
    Refresh,
    /// 吊销当前匹配码
    Revoke,
}

// ---- 子命令 ----

// 入网三命令 = osshare::onboard 的薄壳：HTTP 面/错误文案表/落盘全在库里，
// 这里只打契约行（Plan B Task 1；行文书与 M1 逐字节一致）。

async fn cmd_create(dir: &Path, name: String) -> Result<()> {
    let o = onboard::create(dir, &name).await?;
    println!("circle created");
    println!(
        "code: {} (expires {})",
        o.code,
        onboard::epoch_to_rfc3339(o.expires_at)
    );
    Ok(())
}

async fn cmd_join(dir: &Path, code: String, name: String) -> Result<()> {
    let cfg = onboard::join(dir, &code, &name).await?;
    println!("joined as {} {}", cfg.hostname, cfg.virtual_ipv4);
    Ok(())
}

async fn cmd_code(dir: &Path, action: CodeAction) -> Result<()> {
    match action {
        CodeAction::Refresh => {
            let (code, expires_at) = onboard::refresh_code(dir).await?;
            println!(
                "code: {code} (expires {})",
                onboard::epoch_to_rfc3339(expires_at)
            );
        }
        CodeAction::Revoke => {
            onboard::revoke_code(dir).await?;
            println!("code revoked");
        }
    }
    Ok(())
}

async fn run(args: Args) -> Result<(), String> {
    let dir = data_dir().map_err(|e| e.to_string())?;
    // 心跳参数：生产默认 5s tick；OSNET_HB_TICK_MS 仅测试/开发覆盖（from_env 单源）。
    let hb = HeartbeatConfig::from_env();
    // serve/peers/ping 前缀加载落盘配置（未入网 → 引导语，exit 1）。
    let store = match &args.cmd {
        Cmd::Create { .. } | Cmd::Join { .. } | Cmd::Code { .. } | Cmd::Inbox { .. } => None,
        Cmd::Serve { .. } | Cmd::Send { .. } | Cmd::Peers { .. } | Cmd::Ping { .. } => Some(
            SavedConfig::load(&dir)
                .await
                .map_err(|e| e.to_string())?,
        ),
    };
    let store_ref = store.as_ref();
    let result: Result<()> = match args.cmd {
        Cmd::Create { name } => cmd_create(&dir, name).await,
        Cmd::Join { code, name } => cmd_join(&dir, code, name).await,
        Cmd::Code { action } => cmd_code(&dir, action).await,
        Cmd::Serve { share } => run::cmd_serve(store_ref.unwrap(), hb, &dir, share)
            .await
            .map_err(anyhow::Error::msg),
        Cmd::Send { target, text, path, wait } => {
            share::cmd_send(store_ref.unwrap(), &dir, target, text, path, wait)
                .await
                .map_err(anyhow::Error::msg)
        }
        Cmd::Inbox { peer, limit, offset, path } => {
            share::cmd_inbox(&dir, peer, limit, offset, path)
                .await
                .map_err(anyhow::Error::msg)
        }
        Cmd::Peers { wait } => {
            run::cmd_peers(store_ref.unwrap(), hb, Duration::from_secs(wait))
                .await
                .map_err(anyhow::Error::msg)
        }
        Cmd::Ping {
            hostname,
            timeout,
            wait,
        } => run::cmd_ping(
            store_ref.unwrap(),
            hb,
            hostname,
            Duration::from_secs(timeout),
            Duration::from_secs(wait),
        )
        .await
        .map_err(anyhow::Error::msg),
    };
    result.map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() {
    // 日志出口。默认 filter 是 off ⇒ 装 subscriber 本身不改变今天的可观察行为
    // （stdout 契约行 + stderr 一行失败文案都有门在逐字断言）；要读日志是 `RUST_LOG=…` 显式 opt-in。
    // 为什么这一片必须存在、以及上游为什么永远压 off：见 logging.rs 头注。
    logging::init();
    if let Err(msg) = run(Args::parse()).await {
        eprintln!("{msg}");
        std::process::exit(1);
    }
}

// 纯函数测试（error table / rfc3339 / 随机形态）已随实现搬到
// `crates/osshare/tests/onboard.rs`（Plan B Task 1，断言逐字）。
