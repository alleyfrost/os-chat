//! osctl CLI：create / join / code / serve / send / inbox / peers / ping。
//!
//! stdout 只出面向用户的契约行：
//! - create：`circle created` + `code: <6位> (expires <RFC3339 UTC>)`
//! - join：`joined as dev-N <ipv4>`
//! - code refresh：`code: <6位> (expires <RFC3339 UTC>)`；revoke：`code revoked`
//! - serve：事件行 `EVENT <seq> <hostname> online|offline` + 5s 快照 `STATE <host> <display> <online|offline> rtt=<n>ms`
//! - serve --share：`SHARE ready port=7443`（bind 确认后才打）；损坏重建时先 `STORE recovered`
//! - serve --share 事件行：`RECV <seq> <id> <kind> <from> <size> <name|->`（收件）、
//!   `OUT <id> <target> <state> <attempts> <token|-> <sent|->`（outbox 逐设备状态，G6）
//! - peers：表 `HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR`（None 打 `-`）
//! - ping：`pong <hostname> rtt=<n>ms`
//! - send：`QUEUED <id> <kind> <targets>`；`--wait >0` 再打 `RESULT <id> <target> <state> <attempts> <token|-> <sent|->`
//! - inbox：`INBOX ID KIND FROM SIZE RECEIVED_AT READ NAME` + 逐行；`--path <id>` → `BLOB <id> <绝对路径>`
//! 失败一律 stderr 一行中文文案（P4：表驱动映射，绝不透传上游内部错误体）+ exit 1。

mod run;
mod share;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use osshare::config::{data_dir, SavedConfig};
use osnet::HeartbeatConfig;
use rand::{distr::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// OSCHAT_INTRO_URL 缺省值（spec §4：VPS nginx 反代前缀）。
const DEFAULT_INTRO_URL: &str = "https://oschat.alleyfrost.cn/intro";
/// 共享 HTTP 客户端超时（controller 裁决：全命令统一 15s，禁 follow redirect）。
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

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
    /// 匹配码生命周期管理（仅创建设备）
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

// ---- wire shapes（intro-svc T5/T6 实测契约：secret 用 JSON key `secret`）----

#[derive(Serialize)]
struct CreateReq<'a> {
    network_name: &'a str,
    secret: &'a str,
    display_name: &'a str,
    platform: &'a str,
}

#[derive(Serialize)]
struct RedeemReq<'a> {
    display_name: &'a str,
    platform: &'a str,
}

#[derive(Deserialize)]
struct DeviceResp {
    hostname: String,
    virtual_ipv4: String,
    device_token: String,
}

#[derive(Deserialize)]
struct CreateResp {
    code: String,
    expires_at: i64,
    device: DeviceResp,
    // Fix round 1（controller 裁决）：create 响应补 redeem 同款运营字段。
    // ctrl_port 为常量 7442（redeem 路径 osctl 亦不落盘 SavedConfig，端口两侧对齐），
    // network_name 是本地生成值的回显，无需回读。
    #[serde(default)]
    bootstrap_peers: Vec<String>,
}

#[derive(Deserialize)]
struct RedeemResp {
    network_name: String,
    secret: String,
    device: DeviceResp,
    #[serde(default)]
    bootstrap_peers: Vec<String>,
    #[serde(default)]
    intro_url: String,
}

#[derive(Deserialize)]
struct RefreshResp {
    code: String,
    expires_at: i64,
}

// ---- 纯逻辑助手（单测覆盖）----

/// P4 错误映射表：intro-svc status + `{"error": "<variant>"}` → 固定中文文案。
/// 未收录的 status/非 JSON 响应（如 axum 默认 400 纯文本）一律并入通用兜底行，
/// 绝不回显上游内部信息。
fn friendly_error(status: u16, key: Option<&str>) -> String {
    let msg = match (status, key) {
        (404, _) => "匹配码不存在，请核对后重试",
        (410, Some("code_used")) => "匹配码已被使用",
        // T5 修订后 410 只有 expired/used 两态；未知 key 按 expired 引导刷新。
        (410, _) => "匹配码已过期，请在创建设备上刷新",
        // T5 变体（brief 表未列）：network_name UNIQUE 冲突，仅 create 路径可达。
        (409, Some("circle_exists")) => "圈子名已存在，请重新创建",
        (409, _) => "圈子已满",
        (429, _) => "尝试过于频繁，请稍后再试",
        (401, _) => "设备凭证无效或无权操作，请在创建设备上重试",
        _ => "服务暂时不可用，请稍后重试",
    };
    msg.to_string()
}

/// 把非 2xx 响应安全地折叠成用户文案：body 可为非 JSON（axum 400 纯文本），不 panic。
async fn api_error(resp: reqwest::Response) -> String {
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    let key = serde_json::from_str::<serde_json::Value>(&body).ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string));
    friendly_error(status, key.as_deref())
}

fn transport_error() -> anyhow::Error {
    anyhow!("无法连接 intro 服务，请检查网络后重试")
}

fn bad_response() -> anyhow::Error {
    anyhow!("服务响应异常，请稍后重试")
}

/// epoch 秒 → `YYYY-MM-DDTHH:MM:SSZ`（intro-svc expires_at 为 epoch 秒，T5 wire 事实；
/// 契约输出要求 RFC3339 UTC）。Howard Hinnant civil_from_days，无 date-time 依赖。
fn epoch_to_rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        tod / 3600 % 24,
        tod / 60 % 60,
        tod % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 圈子名：`oschat-<uuidv4-simple 前 8 hex>`。
fn gen_network_name() -> String {
    format!("oschat-{}", &Uuid::new_v4().simple().to_string()[..8])
}

/// 20 位随机 alphanumeric 网络密钥（CSPRNG：ThreadRng）。
fn gen_secret() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(20)
        .map(char::from)
        .collect()
}

fn intro_base() -> String {
    let raw = std::env::var("OSCHAT_INTRO_URL")
        .unwrap_or_else(|_| DEFAULT_INTRO_URL.to_string());
    let raw = raw.trim();
    if raw.is_empty() {
        return DEFAULT_INTRO_URL.to_string();
    }
    raw.trim_end_matches('/').to_string()
}

// ---- 子命令 ----

async fn cmd_create(client: &reqwest::Client, base: &str, dir: &PathBuf, name: String) -> Result<()> {
    let network_name = gen_network_name();
    let secret = gen_secret();
    let platform = std::env::consts::OS;
    let resp = client
        .post(format!("{base}/v1/circles"))
        .json(&CreateReq {
            network_name: &network_name,
            secret: &secret,
            display_name: &name,
            platform,
        })
        .send()
        .await
        .map_err(|_| transport_error())?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    let j: CreateResp = resp.json().await.map_err(|_| bad_response())?;
    let cfg = SavedConfig {
        network_name,
        secret,
        hostname: j.device.hostname,
        virtual_ipv4: j.device.virtual_ipv4,
        display_name: name,
        platform: platform.to_string(),
        device_token: j.device.device_token,
        intro_url: base.to_string(),
        // Fix round 1（controller 裁决）：create 响应已带 bootstrap_peers（与 redeem
        // 同款运营字段），owner 落盘即得 hub 地址，组网闭环；不再存空 vec。
        // ctrl_port 与 join 路径对齐——两侧都靠常量/服务约定，SavedConfig 无该字段（brief 10 字段不扩）。
        bootstrap_peers: j.bootstrap_peers,
        current_code: Some(j.code.clone()),
    };
    cfg.save(dir).await?;
    println!("circle created");
    println!("code: {} (expires {})", j.code, epoch_to_rfc3339(j.expires_at));
    Ok(())
}

async fn cmd_join(
    client: &reqwest::Client,
    base: &str,
    dir: &PathBuf,
    code: String,
    name: String,
) -> Result<()> {
    let platform = std::env::consts::OS;
    let resp = client
        .post(format!("{base}/v1/circles/{code}/redeem"))
        .json(&RedeemReq {
            display_name: &name,
            platform,
        })
        .send()
        .await
        .map_err(|_| transport_error())?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    let j: RedeemResp = resp.json().await.map_err(|_| bad_response())?;
    let cfg = SavedConfig {
        network_name: j.network_name,
        secret: j.secret,
        hostname: j.device.hostname.clone(),
        virtual_ipv4: j.device.virtual_ipv4.clone(),
        display_name: name,
        platform: platform.to_string(),
        device_token: j.device.device_token,
        // 服务公布的公网 URL 优先；为空（部署未配 INTRO_URL）回落实际调用的 base。
        intro_url: if j.intro_url.is_empty() {
            base.to_string()
        } else {
            j.intro_url
        },
        bootstrap_peers: j.bootstrap_peers,
        // 兑换码已消耗；current_code 是 owner 语义（refresh/revoke 仅 dev-1），joiner 置空。
        current_code: None,
    };
    cfg.save(dir).await?;
    println!("joined as {} {}", j.device.hostname, j.device.virtual_ipv4);
    Ok(())
}

async fn cmd_code(
    client: &reqwest::Client,
    dir: &PathBuf,
    action: CodeAction,
) -> Result<()> {
    let mut cfg = SavedConfig::load(dir).await?;
    // 请求发往本地存下的 intro_url（load 后即权威）；尾斜杠同样收窄。
    let base = cfg.intro_url.trim_end_matches('/').to_string();
    let code = cfg
        .current_code
        .clone()
        .ok_or_else(|| anyhow!("当前设备没有可用的匹配码（仅创建设备可刷新/吊销）"))?;
    let url = match action {
        CodeAction::Refresh => format!("{base}/v1/circles/{code}/refresh"),
        CodeAction::Revoke => format!("{base}/v1/circles/{code}"),
    };
    let req = match action {
        CodeAction::Refresh => client.post(url),
        CodeAction::Revoke => client.delete(url),
    };
    let resp = req
        .bearer_auth(&cfg.device_token)
        .send()
        .await
        .map_err(|_| transport_error())?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    match action {
        CodeAction::Refresh => {
            let j: RefreshResp = resp.json().await.map_err(|_| bad_response())?;
            cfg.current_code = Some(j.code.clone());
            cfg.save(dir).await?;
            println!("code: {} (expires {})", j.code, epoch_to_rfc3339(j.expires_at));
        }
        CodeAction::Revoke => {
            cfg.current_code = None;
            cfg.save(dir).await?;
            println!("code revoked");
        }
    }
    Ok(())
}

// ---- HTTP 客户端（controller 裁决：全命令共享一个 builder）----

/// Task 7 评审遗留（reqwest Client 无超时且默认 follow redirect）→ 统一收口：
/// 15s 总超时 + Policy::none()（intro-svc 是直连 API，任何 3xx 都按异常处理）。
fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("无法初始化 HTTP 客户端")
}

async fn run(args: Args) -> Result<(), String> {
    let client = http_client().map_err(|e| e.to_string())?;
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
        Cmd::Create { name } => cmd_create(&client, &intro_base(), &dir, name).await,
        Cmd::Join { code, name } => cmd_join(&client, &intro_base(), &dir, code, name).await,
        Cmd::Code { action } => cmd_code(&client, &dir, action).await,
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
    if let Err(msg) = run(Args::parse()).await {
        eprintln!("{msg}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_table_maps_wire_variants() {
        assert_eq!(friendly_error(404, Some("code_not_found")), "匹配码不存在，请核对后重试");
        assert_eq!(friendly_error(410, Some("code_expired")), "匹配码已过期，请在创建设备上刷新");
        assert_eq!(friendly_error(410, Some("code_used")), "匹配码已被使用");
        assert_eq!(friendly_error(409, Some("circle_full")), "圈子已满");
        assert_eq!(friendly_error(409, Some("circle_exists")), "圈子名已存在，请重新创建");
        assert_eq!(friendly_error(429, Some("rate_limited")), "尝试过于频繁，请稍后再试");
        assert_eq!(friendly_error(401, Some("unauthorized")), "设备凭证无效或无权操作，请在创建设备上重试");
    }

    /// P4 兜底：非 JSON body（axum 默认 400 纯文本 → key=None）与任何未知 status
    /// 都折叠为通用行，不含上游原文。
    #[test]
    fn error_table_generic_fallback_never_leaks() {
        let g = friendly_error(400, None);
        assert_eq!(g, "服务暂时不可用，请稍后重试");
        assert_eq!(friendly_error(500, Some("internal")), "服务暂时不可用，请稍后重试");
        assert_eq!(friendly_error(422, Some("invalid_request")), "服务暂时不可用，请稍后重试");
        assert!(!friendly_error(410, None).contains("internal"));
    }

    #[test]
    fn rfc3339_epoch_conversions() {
        assert_eq!(epoch_to_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(epoch_to_rfc3339(1_700_000_000), "2023-11-14T22:13:20Z");
        // 闰日两端
        assert_eq!(epoch_to_rfc3339(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(epoch_to_rfc3339(1_704_067_200), "2024-01-01T00:00:00Z");
        assert_eq!(epoch_to_rfc3339(1_735_689_600), "2025-01-01T00:00:00Z");
    }

    #[test]
    fn network_name_and_secret_shapes() {
        let nn = gen_network_name();
        assert!(nn.starts_with("oschat-"), "{nn}");
        assert_eq!(nn.len(), "oschat-".len() + 8, "{nn}");
        let sec = gen_secret();
        assert_eq!(sec.len(), 20);
        assert!(sec.chars().all(|c| c.is_ascii_alphanumeric()), "{sec}");
        assert_ne!(gen_secret(), sec); // 随机性（碰撞概率可忽略）
    }
}
