//! HTTP handlers：create / redeem / refresh / revoke / roster / seen。
//! 错误体一律 `{"error": "<code>"}`，状态码映射见 `ApiError::into_response`。

use axum::extract::{FromRequestParts, Json, Path, Query, State};
use axum::http::{request::Parts, HeaderMap};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use std::future::Future;
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::codes::{gen_code, gen_token};
use crate::{ApiError, AppState};

/// 虚IP 上控制监听端口（与物理 peering 端口两回事，spec §6）。
/// 与 `osnet::CTRL_PORT` 同值的**重复常量**（本 crate 有意不依赖 osnet）：改一处必须改两处，
/// 现无任何断言钉两侧相等。
pub const CTRL_PORT: u16 = 7442;
/// 匹配码默认有效期 24h（epoch 秒）。
const CODE_TTL_SECS: i64 = 86400;
/// 每圈虚IP池 10.77.0.2..=10.77.0.254 → 末段上限 254，共 253 槽（ordinal 1..=253）。
const MAX_LAST_OCTET: i64 = 254;

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 可选的对端地址提取器：等价于 `Option<ConnectInfo<SocketAddr>>`，但 axum 0.8 起
/// `Option<T>` 走 `OptionalFromRequestParts`，ConnectInfo 未实现之，故自读 extensions
/// （`into_make_service_with_connect_info::<SocketAddr>()` 会在请求扩展里放入 SocketAddr）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct MaybePeer(pub Option<SocketAddr>);

impl FromRequestParts<crate::AppState> for MaybePeer {
    type Rejection = std::convert::Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &crate::AppState,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Ok(Self(parts.extensions.get::<SocketAddr>().copied())))
    }
}

/// IP 识别：X-Forwarded-For 首项优先（VPS 在 nginx 反代后），其次 ConnectInfo，
/// oneshot 测试无 ConnectInfo → 回落 "127.0.0.1"（brief 注记）。
fn client_ip(headers: &HeaderMap, connect: Option<SocketAddr>) -> String {
    if let Some(v) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
    {
        let first = v.trim();
        if !first.is_empty() {
            return first.to_string();
        }
    }
    match connect {
        Some(addr) => addr.ip().to_string(),
        None => "127.0.0.1".to_string(),
    }
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let v = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    let mut it = v.splitn(2, ' ');
    let scheme = it.next()?.trim();
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = it.next()?.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

/// display_name 清洗：去控制字符、trim、截 64 字符；清洗后为空 → None（422）。
fn sanitize_display_name(raw: &str) -> Option<String> {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return None;
    }
    Some(cleaned.chars().take(64).collect())
}

/// device_uid 清洗：trim、限长 64、只留 [A-Za-z0-9_-]；非法字符剔除后为空即视为「未提供」。
fn sanitize_uid(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect()
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateReq {
    #[serde(default)]
    network_name: String,
    #[serde(default)]
    secret: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    device_uid: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RedeemReq {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    device_uid: String,
}

/// POST /v1/circles —— 创建圈子；owner 即 dev-1（77846f6 修订：响应含设备分配；
/// Fix round 1 controller 裁决：响应并含 redeem 同款运营字段 bootstrap_peers/ctrl_port/network_name）。
pub async fn create(
    State(st): State<AppState>,
    headers: HeaderMap,
    connect: MaybePeer,
    Json(body): Json<CreateReq>,
) -> Result<Response, ApiError> {
    let ip = client_ip(&headers, connect.0);
    // create 限速：5/h/IP（per_min=0 不限）。独立桶道（key 前缀 c|）：
    // 否则 create 的尝试会挤占同 IP 的 redeem 分钟窗（Limiter 语义按「通道:IP」计）。
    let bucket = format!("c|{ip}");
    if !st.limiter.check(&bucket, 0, 5) {
        return Err(ApiError::RateLimited);
    }
    st.limiter.record(&bucket);

    let network_name = body.network_name.trim().to_string();
    let secret = body.secret.clone();
    if network_name.is_empty() || secret.trim().is_empty() {
        return Err(ApiError::InvalidRequest);
    }
    let display_name = sanitize_display_name(&body.display_name).ok_or(ApiError::InvalidRequest)?;

    let now = now_epoch();
    let expires = now + CODE_TTL_SECS;
    let mut last_err: Option<sqlx::Error> = None;
    for _ in 0..5 {
        // ThreadRng 是 Rc 包装，绝不能横跨 await 存活 → 块内即用即弃
        let (code, token) = {
            let mut rng = rand::rng();
            (gen_code(&mut rng), gen_token(&mut rng))
        };
        let mut tx = st.db.pool.begin().await?;
        let ins = sqlx::query(
            "INSERT INTO circles (network_name, secret, code, code_state, code_expires_at, created_at) VALUES (?, ?, ?, 'active', ?, ?)",
        )
        .bind(&network_name)
        .bind(&secret)
        .bind(&code)
        .bind(expires)
        .bind(now)
        .execute(&mut *tx)
        .await;
        if let Err(e) = ins {
            drop(tx);
            let msg = e.to_string();
            if msg.contains("circles.network_name") {
                return Err(ApiError::CircleExists);
            }
            if msg.contains("circles.code") {
                last_err = Some(e); // 码撞库：换码重试
                continue;
            }
            return Err(ApiError::Db(e));
        }
        // owner 设备：ordinal 固定 1 → dev-1 / 10.77.0.2
        sqlx::query(
            "INSERT INTO devices (network_name, hostname, display_name, platform, virtual_ipv4, device_token, joined_at, device_uid) VALUES (?, 'dev-1', ?, ?, '10.77.0.2', ?, ?, ?)",
        )
        .bind(&network_name)
        .bind(&display_name)
        .bind(&body.platform)
        .bind(&token)
        .bind(now)
        .bind(sanitize_uid(&body.device_uid))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        // controller 裁决（Fix round 1）：create 响应与 redeem 同源的运营字段——
        // owner 侧 osctl 需要 bootstrap_peers/ctrl_port 才能起 osnet 组网，
        // 否则创建设备永远拿不到 hub 地址（死路）。network_name 为请求回显，对称且免费。
        return Ok(Json(json!({
            "code": code,
            "expires_at": expires,
            "device": {
                "hostname": "dev-1",
                "virtual_ipv4": "10.77.0.2",
                "device_token": token,
            },
            "network_name": network_name,
            "bootstrap_peers": st.cfg.bootstrap_peers,
            "ctrl_port": CTRL_PORT,
        }))
        .into_response());
    }
    Err(last_err.map_or(ApiError::Internal, ApiError::Db))
}

/// POST /v1/circles/{code}/redeem —— 一次性兑换，顺序分配 dev-<n>/10.77.0.(n+1)。
pub async fn redeem(
    State(st): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
    connect: MaybePeer,
    Json(body): Json<RedeemReq>,
) -> Response {
    let ip = client_ip(&headers, connect.0);
    // redeem 限速：3/min + 10/h/IP（独立桶道 r|）
    let bucket = format!("r|{ip}");
    if !st.limiter.check(&bucket, 3, 10) {
        return ApiError::RateLimited.into_response();
    }
    let outcome = redeem_inner(&st, &code, &body).await;
    // 按 IP 记次，仅 code_used 除外：对已消耗码的重复确认无攻击面、不烧配额；
    // 撞库形态（404/过期/有效尝试）全部计入。
    if !matches!(outcome, Err(ApiError::CodeUsed)) {
        st.limiter.record(&bucket);
    }
    match outcome {
        Ok(resp) => resp,
        Err(e) => e.into_response(),
    }
}

async fn redeem_inner(st: &AppState, code: &str, body: &RedeemReq) -> Result<Response, ApiError> {
    let display_name = sanitize_display_name(&body.display_name).ok_or(ApiError::InvalidRequest)?;
    let now = now_epoch();
    let mut tx = st.db.pool.begin().await?;
    let row = sqlx::query(
        "SELECT network_name, secret, code_state, code_expires_at FROM circles WHERE code = ?",
    )
    .bind(code)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(ApiError::CodeNotFound); // tx drop 即回滚
    };
    let name: String = row.try_get("network_name")?;
    let secret: String = row.try_get("secret")?;
    let state: String = row.try_get("code_state")?;
    let expires: i64 = row.try_get("code_expires_at")?;

    if state == "used" {
        return Err(ApiError::CodeUsed);
    }
    if state == "expired" {
        // 过期探针可重复：第二次及以后仍答 code_expired（不再谎报已消耗）
        return Err(ApiError::CodeExpired); // tx drop 即回滚
    }
    if state != "active" {
        return Err(ApiError::CodeNotFound); // revoked 的码已置 NULL，查得到即脏数据 → 视为不存在
    }
    if expires < now {
        // 过期且从未兑换：置 expired（controller 裁决，区别于 brief 的置 used），码保留供 owner refresh/revoke
        sqlx::query("UPDATE circles SET code_state = 'expired' WHERE network_name = ?")
            .bind(&name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Err(ApiError::CodeExpired);
    }

    // 序号分配：MAX(CAST(substr(hostname,5) AS INTEGER))+1 —— 基于最大序号而非行数，
    // 已用/吊销设备留下的空洞不会被复用（oneshot/dev 删除场景同理）。
    let n: i64 = sqlx::query(
        "SELECT COALESCE(MAX(CAST(substr(hostname, 5) AS INTEGER)), 0) + 1 FROM devices WHERE network_name = ?",
    )
    .bind(&name)
    .fetch_one(&mut *tx)
    .await?
    .try_get(0)?;
    if n + 1 > MAX_LAST_OCTET {
        return Err(ApiError::CircleFull); // tx drop 回滚
    }
    let hostname = format!("dev-{n}");
    let ipv4 = format!("10.77.0.{}", n + 1);
    let token = {
        let mut rng = rand::rng();
        gen_token(&mut rng)
    };
    sqlx::query(
        "INSERT INTO devices (network_name, hostname, display_name, platform, virtual_ipv4, device_token, joined_at, device_uid) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&hostname)
    .bind(&display_name)
    .bind(&body.platform)
    .bind(&ipv4)
    .bind(&token)
    .bind(now)
    .bind(sanitize_uid(&body.device_uid))
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE circles SET code_state = 'used', roster_version = roster_version + 1 WHERE network_name = ?")
        .bind(&name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(json!({
        "network_name": name,
        "secret": secret,
        "code": code,
        "expires_at": expires,
        "device": {
            "hostname": hostname,
            "virtual_ipv4": ipv4,
            "device_token": token,
        },
        "bootstrap_peers": st.cfg.bootstrap_peers,
        "intro_url": st.cfg.intro_url_pub,
        "ctrl_port": CTRL_PORT,
    }))
    .into_response())
}

/// 校验 Bearer 是该 :code 所属圈子的**成员设备**，返回 network_name。
/// refresh 允许 active/used/expired 状态的码做再签发（UPDATE 不带状态门禁
/// → 天然支持从 expired 再武装）；只看码字符串是否命中该圈子当前码。
/// M4d（I6）权限面放宽：原先钉死 `hostname == "dev-1"`，而 owner 现在是可以被踢的——
/// ordinal 永不重发（kick 不动分配器），踢掉 dev-1 后再没有任何设备能刷新/吊销，
/// 匹配码就永久孤儿化。门禁因此从「是不是 owner」换成「是不是这个圈子的设备」；
/// 跨圈仍旧 401（下面 code 与 dev_net 的比对），泄露面没有变宽。
async fn member_for_code(
    st: &AppState,
    headers: &HeaderMap,
    code: &str,
) -> Result<String, ApiError> {
    let token = bearer_token(headers).ok_or(ApiError::Unauthorized)?;
    let dev = sqlx::query("SELECT network_name FROM devices WHERE device_token = ?")
        .bind(&token)
        .fetch_optional(&st.db.pool)
        .await?;
    let Some(dev) = dev else {
        return Err(ApiError::Unauthorized);
    };
    let dev_net: String = dev.try_get("network_name")?;
    if dev_net.is_empty() {
        return Err(ApiError::Unauthorized); // 行在却名实不符：与 roster 同口径按无权处理
    }
    let circle = sqlx::query("SELECT network_name FROM circles WHERE code = ?")
        .bind(code)
        .fetch_optional(&st.db.pool)
        .await?;
    let Some(circle) = circle else {
        return Err(ApiError::CodeNotFound);
    };
    let cname: String = circle.try_get("network_name")?;
    if cname != dev_net {
        return Err(ApiError::Unauthorized); // 码属于别人的圈子
    }
    Ok(cname)
}

/// POST /v1/circles/{code}/refresh —— 圈内任意设备重签发（I6）：新码 + 新 24h，state 回 active，
/// roster_version 不变（名单未动）。
pub async fn refresh(
    State(st): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let name = member_for_code(&st, &headers, &code).await?;
    let now = now_epoch();
    let expires = now + CODE_TTL_SECS;
    let mut last_err: Option<sqlx::Error> = None;
    for _ in 0..5 {
        let new_code = {
            let mut rng = rand::rng();
            gen_code(&mut rng)
        };
        let r = sqlx::query(
            "UPDATE circles SET code = ?, code_state = 'active', code_expires_at = ? WHERE network_name = ?",
        )
        .bind(&new_code)
        .bind(expires)
        .bind(&name)
        .execute(&st.db.pool)
        .await;
        match r {
            Ok(_) => {
                return Ok(Json(json!({ "code": new_code, "expires_at": expires })).into_response())
            }
            Err(e) if e.to_string().contains("circles.code") => {
                last_err = Some(e);
                continue;
            }
            Err(e) => return Err(ApiError::Db(e)),
        }
    }
    Err(last_err.map_or(ApiError::Internal, ApiError::Db))
}

/// DELETE /v1/circles/{code} —— 圈内任意设备吊销（I6）：state='revoked'，code 置 NULL。
pub async fn revoke(
    State(st): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let name = member_for_code(&st, &headers, &code).await?;
    sqlx::query("UPDATE circles SET code_state = 'revoked', code = NULL WHERE network_name = ?")
        .bind(&name)
        .execute(&st.db.pool)
        .await?;
    Ok(Json(json!({ "ok": true })).into_response())
}

// ---- Task 6：roster 轮询 / seen 心跳 ----

/// 手写 Bearer 提取器（brief）：缺 header / 非 Bearer 前缀 / 空 token → 401。
/// 只做「拆出 token」，归属校验在各 handler（device_by_token → 401 / 跨圈 → 401）。
pub(crate) struct Auth {
    pub(crate) token: String,
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            bearer_token(&parts.headers)
                .map(|token| Self { token })
                .ok_or(ApiError::Unauthorized),
        )
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct RosterQuery {
    #[serde(default)]
    since: Option<u64>,
}

#[derive(Debug, Serialize)]
struct RosterResp {
    version: i64,
    devices: Vec<crate::db::RosterDevice>,
}

/// GET /v1/circles/{network_name}/roster?since=<v> —— Bearer 设备 token，圈内全量/增量。
/// since==当前 version → devices 空数组（304 式增量，RosterSync 依赖）；since 缺省 → 全量。
/// 跨圈子 token → 401（与伪造 token 同码，不泄露圈子存在性）。
pub async fn roster(
    State(st): State<AppState>,
    auth: Auth,
    Path(nn): Path<String>,
    Query(q): Query<RosterQuery>,
) -> Result<Response, ApiError> {
    let Some(dev) = st.db.device_by_token(&auth.token).await? else {
        return Err(ApiError::Unauthorized);
    };
    if dev.network_name != nn {
        return Err(ApiError::Unauthorized); // 跨圈
    }
    let cur = st
        .db
        .roster_version(&nn)
        .await?
        .ok_or(ApiError::CodeNotFound)?; // 设备在圈在 → 理论不可达；名实不符按不存在
    let devices = if q.since == Some(cur as u64) {
        Vec::new()
    } else {
        st.db.devices(&nn).await?
    };
    Ok(Json(RosterResp {
        version: cur,
        devices,
    })
    .into_response())
}

/// POST /v1/devices/me/seen —— Bearer 设备 token：更新 last_seen_at，
/// 顺带回当前 roster_version（客户端据此判断名单是否已变）。可选体带 device_uid：空→非空回填并 bump。
#[derive(Debug, Deserialize)]
pub(crate) struct SeenReq {
    #[serde(default)]
    device_uid: String,
}

pub async fn seen(
    State(st): State<AppState>,
    auth: Auth,
    body: Option<Json<SeenReq>>,
) -> Result<Response, ApiError> {
    let Some(dev) = st.db.device_by_token(&auth.token).await? else {
        return Err(ApiError::Unauthorized);
    };
    if let Some(Json(b)) = body {
        let uid = sanitize_uid(&b.device_uid);
        if !uid.is_empty() {
            st.db
                .set_device_uid_if_empty(&dev.network_name, &dev.hostname, &uid)
                .await?;
        }
    }
    let cur = st
        .db
        .roster_version(&dev.network_name)
        .await?
        .ok_or(ApiError::CodeNotFound)?;
    st.db.mark_seen(&dev.network_name, &dev.hostname, now_epoch()).await?;
    Ok(Json(json!({ "version": cur })).into_response())
}

// ---- 设备重命名 / 退出圈子 ----

#[derive(Debug, Deserialize)]
pub(crate) struct RenameReq {
    #[serde(default)]
    display_name: String,
}

/// PATCH /v1/devices/me —— Bearer 设备 token：改 display_name，bump roster_version。
pub async fn rename(
    State(st): State<AppState>,
    auth: Auth,
    Json(body): Json<RenameReq>,
) -> Result<Response, ApiError> {
    let Some(dev) = st.db.device_by_token(&auth.token).await? else {
        return Err(ApiError::Unauthorized);
    };
    let Some(name) = sanitize_display_name(&body.display_name) else {
        return Err(ApiError::InvalidRequest);
    };
    st.db.rename_device(&dev.network_name, &dev.hostname, &name).await?;
    Ok(Json(json!({ "ok": true, "display_name": name })).into_response())
}

/// DELETE /v1/devices/me —— Bearer 设备 token：退出圈子。
/// owner 退圈 → 整圈删除（devices + circles）；joiner 退圈 → 只删自己 + bump roster_version。
pub async fn leave(
    State(st): State<AppState>,
    auth: Auth,
) -> Result<Response, ApiError> {
    let Some(dev) = st.db.device_by_token(&auth.token).await? else {
        return Err(ApiError::Unauthorized);
    };
    let is_owner = dev.hostname == "dev-1";
    st.db.leave_device(&dev.network_name, &dev.hostname, is_owner).await?;
    Ok(Json(json!({ "ok": true })).into_response())
}

/// DELETE /v1/circles/{network_name}/devices/{hostname} —— Bearer 设备 token：
/// 圈内任意设备踢任意他机（spec §2.1 对等可踢，不验 owner 身份；owner 也在可踢范围内，见 I6）。
/// 自踢 → 422 self_kick（自退走 `/devices/me`，语义不同）；
/// 跨圈 → 401 unauthorized（不泄露圈子存在性）；
/// 踢不存在 → 404 device_not_found（I5：这是设备不存在，不能借匹配码的 key 传出去）。
pub async fn kick(
    State(st): State<AppState>,
    auth: Auth,
    Path((nn, hostname)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let Some(dev) = st.db.device_by_token(&auth.token).await? else {
        return Err(ApiError::Unauthorized);
    };
    if dev.network_name != nn {
        return Err(ApiError::Unauthorized); // 跨圈：与 roster 同码，不泄露圈子存在性
    }
    if dev.hostname == hostname {
        return Err(ApiError::SelfKick); // 自踢：422 self_kick（I5 分键，客户端才能说对口的人话）
    }
    let rows = st.db.kick_device(&nn, &hostname).await?;
    if rows == 0 {
        return Err(ApiError::DeviceNotFound); // 名实不符按「设备不存在」，不再是「匹配码不存在」（I5）
    }
    Ok(Json(json!({ "ok": true })).into_response())
}
