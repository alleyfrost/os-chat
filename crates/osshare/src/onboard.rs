//! osshare::onboard —— intro-svc 的 HTTP 客户端与入网编排。
//!
//! 上移自 `crates/osctl/src/main.rs`（Plan B Task 1）。理由与 spec §2 把 SavedConfig
//! 上移同源：app 与 osctl 都要能创建/加入圈子，错误文案表与请求时序只留一份事实源，
//! 否则两处文案必然漂移（spec §9 的同一纪律）。
//!
//! P4：本模块对外的错误 `String` 一律是 `friendly_error` 表里的固定中文；绝不把上游
//! body / status / headers 拼进返回值。原始证据由调用方的 tracing 处理（osshare 不装 subscriber）。
//!
//! 请求口径原样搬运（一字未改）：15s 总超时 + `Policy::none()`（intro-svc 是直连 API，
//! 任何 3xx 都按异常处理）；create/redeem 走 POST + JSON；refresh/revoke 带
//! `Authorization: Bearer <device_token>`。

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use rand::distr::Alphanumeric;
use rand::Rng as _;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::SavedConfig;
use crate::user_copy;
use osshare_proto::ShareToken;

/// intro-svc 的公网入口（spec §4：nginx 反代前缀）。真机零配置靠的就是这条默认值。
pub const DEFAULT_INTRO_URL: &str = "https://oschat.alleyfrost.cn/intro";
/// 全命令统一 15s 总超时。
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Serialize)]
struct CreateReq<'a> {
    network_name: &'a str,
    secret: &'a str,
    display_name: &'a str,
    platform: &'a str,
    device_uid: &'a str,
}

#[derive(Serialize)]
struct RedeemReq<'a> {
    display_name: &'a str,
    platform: &'a str,
    device_uid: &'a str,
}

#[cfg(test)]
mod uid_wire_tests {
    use super::*;

    #[test]
    fn create_and_redeem_requests_include_device_uid() {
        let c = CreateReq {
            network_name: "n",
            secret: "s",
            display_name: "d",
            platform: "x",
            device_uid: "uid-x",
        };
        assert_eq!(serde_json::to_value(&c).unwrap()["device_uid"], "uid-x");
        let r = RedeemReq { display_name: "d", platform: "x", device_uid: "uid-y" };
        assert_eq!(serde_json::to_value(&r).unwrap()["device_uid"], "uid-y");
    }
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
    // ctrl_port 是常量 7442，network_name 是本地生成值的回显——都不回读（M1 已定）。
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

/// create 的成功产出：已落盘的凭证 + 首张匹配码与其到期时刻（epoch 秒）。
pub struct Created {
    pub cfg: SavedConfig,
    pub code: String,
    pub expires_at: i64,
}

// ---- 纯逻辑（单测覆盖）----

/// P4 错误映射表：intro-svc status + `{"error": "<variant>"}` → 固定中文文案。
/// 未收录的 status/非 JSON 响应（如 axum 默认 400 纯文本）一律并入通用兜底行，
/// 绝不回显上游内部信息。
pub fn friendly_error(status: u16, key: Option<&str>) -> String {
    let msg = match (status, key) {
        // M4d（I5）：kick 的两条失败说**这个动作自己的**话。404 原先一路落到「匹配码不存在」，
        // 而踢人这条路上没有匹配码；这一句与发送路径共用 `user_copy(UnknownPeer)`——
        // 「那台设备不在圈里」在发不了和踢不掉两处必须是同一句话，文案表只留一处事实。
        (404, Some("device_not_found")) => user_copy(ShareToken::UnknownPeer),
        (422, Some("self_kick")) => "不能把自己移出圈子，要离开请用「退出圈子」",
        // M4k：服务端认下了请求、拒了内容。这一句不许并进下面的兜底行——兜底那句说的是服务，
        // 而这条错在输入。可达站点都在设备名上（create/redeem 的 sanitize 与 PATCH rename），
        // 所以人话点名设备名；create 缺 network_name/secret 那一处由 `gen_*` 保证非空，不可达。
        (422, Some("invalid_request")) => "设备名不能是空的或只有空格与不可见字符，请换一个名字再试",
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
pub async fn api_error(resp: reqwest::Response) -> String {
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    let key = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string));
    friendly_error(status, key.as_deref())
}

pub fn transport_error() -> anyhow::Error {
    anyhow!("无法连接 intro 服务，请检查网络后重试")
}

pub fn bad_response() -> anyhow::Error {
    anyhow!("服务响应异常，请稍后重试")
}

/// epoch 秒 → `YYYY-MM-DDTHH:MM:SSZ`（intro-svc expires_at 为 epoch 秒，T5 wire 事实；
/// 契约输出要求 RFC3339 UTC）。Howard Hinnant civil_from_days，无 date-time 依赖。
pub fn epoch_to_rfc3339(secs: i64) -> String {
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
pub fn gen_network_name() -> String {
    format!("oschat-{}", &Uuid::new_v4().simple().to_string()[..8])
}

/// 20 位随机 alphanumeric 网络密钥（CSPRNG：ThreadRng）。
pub fn gen_secret() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(20)
        .map(char::from)
        .collect()
}

/// 匹配码形态：恰好 6 位 ASCII 数字——`intro-svc/src/codes.rs::gen_code` 的 `{:06}` 只会发这一种。
/// 客户端先判这一条有两个理由：一位 typo 不该落成 catch-all「服务暂时不可用」（那是假话，
/// 错在输入不在服务），含 `#` 或空格的输入更会把请求打到 URL 上的别处去。
pub fn code_shape_ok(code: &str) -> bool {
    code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())
}

/// 形态不对时的那句人话。服务端对形态错没有专属响应（它只会说「不存在」），所以这句只在客户端有。
const BAD_CODE_COPY: &str = "匹配码要正好 6 位数字，请核对后重试";

/// `OSCHAT_INTRO_URL`（测试注入点）或 `DEFAULT_INTRO_URL`；去尾斜杠、空串回落默认。
pub fn intro_base() -> String {
    let raw = std::env::var("OSCHAT_INTRO_URL").unwrap_or_else(|_| DEFAULT_INTRO_URL.to_string());
    let raw = raw.trim();
    if raw.is_empty() {
        return DEFAULT_INTRO_URL.to_string();
    }
    raw.trim_end_matches('/').to_string()
}

/// 全命令共享一个 builder（controller 裁决：15s + 禁 redirect）。
pub fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("无法初始化 HTTP 客户端")
}

// ---- 编排 ----

/// base = `intro_base()`（env 或生产默认）。
pub async fn create(dir: &Path, display_name: &str) -> Result<Created> {
    create_uid(dir, display_name, "").await
}

pub async fn create_uid(dir: &Path, display_name: &str, device_uid: &str) -> Result<Created> {
    create_at_uid(&intro_base(), dir, display_name, device_uid).await
}

pub async fn create_at(base: &str, dir: &Path, display_name: &str) -> Result<Created> {
    create_at_uid(base, dir, display_name, "").await
}

/// 创建圈子：本地生成 network_name/secret → POST → 落盘 → 回首张匹配码。
pub async fn create_at_uid(base: &str, dir: &Path, display_name: &str, device_uid: &str) -> Result<Created> {
    // F-4 的 create 半边（与 join_at 同一条规矩）：目录建不出来就在 POST 之前停手。
    // 这里烧掉的不是一次性匹配码，而是服务端那个 `network_name`（唯一约束）加上已经签发的
    // device_token——落盘一失败本机就再也认不出它，重试只会换个随机名再造一个孤儿。
    std::fs::create_dir_all(dir).context("无法创建数据目录")?;
    let client = http_client()?;
    let network_name = gen_network_name();
    let secret = gen_secret();
    let platform = std::env::consts::OS;
    let resp = client
        .post(format!("{base}/v1/circles"))
        .json(&CreateReq {
            network_name: &network_name,
            secret: &secret,
            display_name,
            platform,
            device_uid,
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
        display_name: display_name.to_string(),
        platform: platform.to_string(),
        device_token: j.device.device_token,
        intro_url: base.to_string(),
        // Fix round 1（controller 裁决）：create 响应已带 bootstrap_peers（与 redeem
        // 同款运营字段），owner 落盘即得 hub 地址，组网闭环；不存空 vec。
        bootstrap_peers: j.bootstrap_peers,
        current_code: Some(j.code.clone()),
        revoked: false,
    };
    cfg.save(dir).await?;
    Ok(Created {
        cfg,
        code: j.code,
        expires_at: j.expires_at,
    })
}

pub async fn join(dir: &Path, code: &str, display_name: &str) -> Result<SavedConfig> {
    join_uid(dir, code, display_name, "").await
}

pub async fn join_uid(dir: &Path, code: &str, display_name: &str, device_uid: &str) -> Result<SavedConfig> {
    join_at_uid(&intro_base(), dir, code, display_name, device_uid).await
}

pub async fn join_at(base: &str, dir: &Path, code: &str, display_name: &str) -> Result<SavedConfig> {
    join_at_uid(base, dir, code, display_name, "").await
}

/// 用匹配码入网：先验本地、redeem → 落盘 → 回凭证（契约行 `joined as <host> <ipv4>` 由调用方打）。
pub async fn join_at_uid(base: &str, dir: &Path, code: &str, display_name: &str, device_uid: &str) -> Result<SavedConfig> {
    // M4j-T2：形态判据排在最前——先于目录预检、更先于 redeem（理由见 `code_shape_ok`）。
    if !code_shape_ok(code) {
        return Err(anyhow!(BAD_CODE_COPY));
    }
    // F-4：匹配码是一次性的，烧不起本地失败——目录建不出来就在发 redeem 之前停手，
    // 错误文案与 config.rs 的 save 同源（同一句话，两个时机说）。
    std::fs::create_dir_all(dir).context("无法创建数据目录")?;
    let client = http_client()?;
    let platform = std::env::consts::OS;
    let resp = client
        .post(format!("{base}/v1/circles/{code}/redeem"))
        .json(&RedeemReq { display_name, platform, device_uid })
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
        display_name: display_name.to_string(),
        platform: platform.to_string(),
        device_token: j.device.device_token,
        // 服务公布的公网 URL 优先；为空（部署未配 INTRO_URL）回落实际调用的 base。
        intro_url: if j.intro_url.is_empty() {
            base.to_string()
        } else {
            j.intro_url
        },
        bootstrap_peers: j.bootstrap_peers,
        // 兑换码已消耗；joiner 置空 `current_code`——它换掉的是别人那串码，本机盘上没什么留下。
        // M4d I6 后这不再是「owner 才有权刷/吊」的身份门，只是「本机没这串码」的数据缺口。
        current_code: None,
        revoked: false,
    };
    cfg.save(dir).await?;
    Ok(cfg)
}

/// 刷新匹配码（要用本机盘上那串码，不是身份门）。`base` 取存好的 `intro_url`——load 后即权威。
pub async fn refresh_code(dir: &Path) -> Result<(String, i64)> {
    let mut cfg = SavedConfig::load(dir).await?;
    let code = require_code(&cfg)?;
    let resp = code_request(&cfg, "POST", &code).await?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    let j: RefreshResp = resp.json().await.map_err(|_| bad_response())?;
    cfg.current_code = Some(j.code.clone());
    cfg.save(dir).await?;
    Ok((j.code, j.expires_at))
}

/// 吊销匹配码（要用本机盘上那串码，不是身份门）。
pub async fn revoke_code(dir: &Path) -> Result<()> {
    let mut cfg = SavedConfig::load(dir).await?;
    let code = require_code(&cfg)?;
    let resp = code_request(&cfg, "DELETE", &code).await?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    cfg.current_code = None;
    cfg.save(dir).await?;
    Ok(())
}

fn require_code(cfg: &SavedConfig) -> Result<String> {
    let code = cfg
        .current_code
        .clone()
        .ok_or_else(|| anyhow!("这台设备上没有保存匹配码——刷新/吊销要用本机盘上的那串码（加入圈子的那台不留这串码）"))?;
    // 同一判据、同一句话，守的是**盘上**那串码（`oschat.toml` 是用户能编辑的文件）。
    if !code_shape_ok(&code) {
        return Err(anyhow!(BAD_CODE_COPY));
    }
    Ok(code)
}

/// refresh = POST {base}/{code}/refresh；revoke = DELETE {base}/{code}。都带 Bearer。
async fn code_request(cfg: &SavedConfig, method: &str, code: &str) -> Result<reqwest::Response> {
    let base = cfg.intro_url.trim_end_matches('/');
    let url = match method {
        "DELETE" => format!("{base}/v1/circles/{code}"),
        _ => format!("{base}/v1/circles/{code}/refresh"),
    };
    let req = match method {
        "DELETE" => http_client()?.request(reqwest::Method::DELETE, url),
        _ => http_client()?.post(url),
    };
    req.bearer_auth(&cfg.device_token)
        .send()
        .await
        .map_err(|_| transport_error())
}

// ---- 设备重命名 / 退出圈子 ----

/// PATCH /v1/devices/me —— Bearer 鉴权，改 display_name，服务端 bump roster_version。
/// 成功后更新本地 config 并落盘；内存中的 Hub.cfg 由调用方（commands）在 IPC 层更新。
pub async fn rename(dir: &Path, display_name: &str) -> Result<String> {
    let mut cfg = SavedConfig::load(dir).await?;
    let base = cfg.intro_url.trim_end_matches('/');
    let resp = http_client()?
        .patch(format!("{base}/v1/devices/me"))
        .bearer_auth(&cfg.device_token)
        .json(&serde_json::json!({ "display_name": display_name }))
        .send()
        .await
        .map_err(|_| transport_error())?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    let j: serde_json::Value = resp.json().await.map_err(|_| bad_response())?;
    let name = j
        .get("display_name")
        .and_then(|v| v.as_str())
        .unwrap_or(display_name)
        .to_string();
    cfg.display_name = name.clone();
    cfg.save(dir).await?;
    Ok(name)
}

/// DELETE /v1/devices/me —— Bearer 鉴权，退圈。owner 退圈整圈删除。
/// 成功后删除本地 oschat.toml——调用方负责停 plane + osnet + 发 circle:changed。
pub async fn leave(dir: &Path) -> Result<()> {
    let cfg = SavedConfig::load(dir).await?;
    let base = cfg.intro_url.trim_end_matches('/');
    let resp = http_client()?
        .delete(format!("{base}/v1/devices/me"))
        .bearer_auth(&cfg.device_token)
        .send()
        .await
        .map_err(|_| transport_error())?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    let toml = dir.join(crate::config::CONFIG_FILE);
    let _ = std::fs::remove_file(&toml);
    Ok(())
}

/// DELETE /v1/circles/{network_name}/devices/{hostname} —— Bearer 鉴权，把**另一台**设备移出圈子。
/// 圈内对等可踢（server 侧只验 token 归属圈 = path 圈，不验 owner）。
/// 与 `leave` 的唯一区别：**绝不删本地 oschat.toml**——踢人方自己还在圈里。
/// 拆机发生在**被踢那台**身上，不在这里：`commands::circle_kick` 只 `poll_now()` + `send_hint()`
/// 让本机名单尽快收敛（服务端删行时 bump roster_version，这一拉必看到新名单）。被踢那台也**不是**
/// 「下次 poll 看到 version 变了」才感知——devices 行一删，它的 token 任何后续 API 都 401（终审 C1），
/// 感知走 osnet 的 `revoked` 信号 → supervisor 拆机。
pub async fn kick(dir: &Path, hostname: &str) -> Result<()> {
    let cfg = SavedConfig::load(dir).await?;
    let base = cfg.intro_url.trim_end_matches('/');
    let resp = http_client()?
        .delete(format!(
            "{base}/v1/circles/{}/devices/{}",
            cfg.network_name, hostname
        ))
        .bearer_auth(&cfg.device_token)
        .send()
        .await
        .map_err(|_| transport_error())?;
    if !resp.status().is_success() {
        return Err(anyhow!("{}", api_error(resp).await));
    }
    Ok(())
}
