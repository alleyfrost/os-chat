//! Task 5 端点测试：圈子创建/兑换/分配器/码生命周期/限速。
//!
//! brief 两处「实现时重构」注记的落实：
//! - 测试直接持有 `Db` 克隆做旁路 SQL（brief 的 `with_state_test` 是伪代码，Router 不暴露状态），
//!   故 `app()` 返回 `(Router, Db)`，先建 Db、传引用给 `router`。
//! - rate-limit 测试对同一 router 连发（真实限额，语义以「429 出现在第 4 次 redeem」为准）。
//!   oneshot 请求无 ConnectInfo → 服务端按 brief 注记回落 "127.0.0.1" 计数；
//!   create 4 次仍在 5/h 内，redeem 第 4 次 → 429。
//! - 旁路 UPDATE 语句逐字采用 brief：`UPDATE circles SET code_expires_at = 1 WHERE code = ?`。

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use intro_svc::{router, Config, Db};
use tower::ServiceExt; // oneshot

async fn post(
    app: &axum::Router,
    uri: &str,
    body: serde_json::Value,
    auth: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = auth {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    // brief 的 `.unwrap().and_then(|r| app.oneshot(r))` 组合子写法不成立（Request 非 Service/Future），
    // 语义等价改写为直接 oneshot：
    let req = b.body(Body::from(body.to_string())).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let code = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (code, json)
}

async fn del(
    app: &axum::Router,
    uri: &str,
    auth: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut b = Request::builder().method("DELETE").uri(uri);
    if let Some(t) = auth {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    let req = b.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let code = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (code, json)
}

async fn get(
    app: &axum::Router,
    uri: &str,
    auth: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut b = Request::builder().method("GET").uri(uri);
    if let Some(t) = auth {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    let req = b.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let code = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (code, json)
}

async fn app() -> (axum::Router, Db) {
    let db = Db::connect(":memory:").await.unwrap();
    (router(db.clone()), db)
}

#[tokio::test]
async fn create_then_redeem_happy_path() {
    let (a, _db) = app().await;
    let (st, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-a1","secret":"s","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let code = j["code"].as_str().unwrap().to_string();
    assert!(
        code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()),
        "code {code}"
    );
    assert_eq!(j["device"]["hostname"], "dev-1");
    assert_eq!(j["device"]["virtual_ipv4"], "10.77.0.2");
    // Fix round 1（controller 裁决）：create 响应带 redeem 同款运营字段。
    // 本 app() 走 Config::from_env()（测试进程无 INTRO_BOOTSTRAP_PEERS → 空数组），
    // 注入值内容断言见 redeem_returns_configured_intro_url_and_peers。
    assert_eq!(j["network_name"], "oschat-a1");
    assert_eq!(j["ctrl_port"], 7442);
    assert!(j["bootstrap_peers"].is_array(), "bootstrap_peers 必为数组：{}", j["bootstrap_peers"]);
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["network_name"], "oschat-a1");
    assert_eq!(j["secret"], "s");
    assert_eq!(j["device"]["hostname"], "dev-2");
    assert_eq!(j["device"]["virtual_ipv4"], "10.77.0.3");
    assert_eq!(j["ctrl_port"], 7442);
    // device_token：32 hex，Bearer 凭证
    let tok = j["device"]["device_token"].as_str().unwrap();
    assert!(tok.len() == 32 && tok.chars().all(|c| c.is_ascii_hexdigit()), "token {tok}");
}

#[tokio::test]
async fn code_states_not_found_vs_used_vs_expired_are_distinguishable() {
    let (a, db) = app().await;
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-b","secret":"s2","display_name":"d","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    // used
    let _ = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"x","platform":"macos"}),
        None,
    )
    .await;
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"y","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(j["error"], "code_used");
    // not_found（随机不存在码；避开真实码——多次尝试）
    let (st, j) = post(
        &a,
        "/v1/circles/000000/redeem",
        serde_json::json!({"display_name":"z","platform":"macos"}),
        None,
    )
    .await;
    if st == StatusCode::NOT_FOUND {
        assert_eq!(j["error"], "code_not_found");
    } else {
        assert!(st.is_success());
    }
    // expired：手动把到期时间调到过去（brief 旁路 UPDATE，逐字）
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-c","secret":"s3","display_name":"d","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    sqlx::query("UPDATE circles SET code_expires_at = 1 WHERE code = ?")
        .bind(&code)
        .execute(&db.pool)
        .await
        .unwrap();
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"w","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(j["error"], "code_expired");
    // controller 裁决（I1）：过期码第二次探针仍是 code_expired（不得谎报 code_used）。
    // 本测试 127.0.0.1 桶已计满 3/min（ok+404+expired#1），第二次探针换独立 XFF 首值，
    // 走全新桶道——限速豁免语义（仅 code_used 不计）保持原样。
    let req = Request::builder()
        .method("POST")
        .uri(format!("/v1/circles/{code}/redeem"))
        .header("content-type", "application/json")
        .header("x-forwarded-for", "203.0.113.77")
        .body(Body::from(
            serde_json::json!({"display_name":"w2","platform":"macos"}).to_string(),
        ))
        .unwrap();
    let resp = a.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::GONE);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(j["error"], "code_expired", "expired probe #2 must not be relabeled code_used");
}

#[tokio::test]
async fn any_member_refresh_and_revoke_with_token() {
    let (a, _db) = app().await;
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-d","secret":"s4","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    let owner_token = j["device"]["device_token"].as_str().unwrap().to_string();
    assert_eq!(j["device"]["hostname"], "dev-1");

    // 401：无 token
    let (st, j) = post(&a, &format!("/v1/circles/{code}/refresh"), serde_json::json!({}), None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");

    // 圈内非 owner 设备（redeem 得到 dev-2）
    let (st, rj) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rj["device"]["hostname"], "dev-2");
    let guest_token = rj["device"]["device_token"].as_str().unwrap().to_string();

    // I6：refresh 从「仅 dev-1」放宽为「圈内任意设备」——它拿的就是自己入圈时兑换的那个码，
    // 此刻仍是当前码，所以应当 200。放宽的动机：owner 可以被踢（I6 的另一半），
    // 若权限面钉死 hostname=="dev-1"，踢掉 owner 后这个圈子的匹配码就永久孤儿化了。
    // 跨圈仍然 401——门禁从「是不是 owner」换成「是不是这个圈子的设备」，泄露面没有变宽。
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/refresh"),
        serde_json::json!({}),
        Some(&guest_token),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "非 owner refresh 必须 200（I6）: {j}");
    let code2 = j["code"].as_str().unwrap().to_string();
    assert_ne!(code2, code);

    // N4（spec §3.3b）：跨圈 token 打这个圈的当前码 → 仍 401。上面那段注释一直声称这件事，
    // 但从来没有第二条圈子的 token 真打过——「放宽没把泄露面变宽」这条证据就只活在注释里。
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-f","secret":"s6","display_name":"Other","platform":"macos"}),
        None,
    )
    .await;
    let foreign = j["device"]["device_token"].as_str().unwrap().to_string();
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code2}/refresh"),
        serde_json::json!({}),
        Some(&foreign),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "跨圈 refresh 必须 401（`dev_net != cname` 守卫保留）: {j}");
    assert_eq!(j["error"], "unauthorized");
    // 被拒的那一跳不许已经把码换掉——拒绝要彻底，不能先改状态再报错。
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code2}/refresh"),
        serde_json::json!({}),
        Some(&guest_token),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "跨圈 401 之后当前码照旧可用: {j}");
    let code3 = j["code"].as_str().unwrap().to_string();
    assert_ne!(code3, code2, "成员这次刷是真的换到了新码");

    // owner 拿新码再刷：两条通道并存，谁先刷谁定新码
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code3}/refresh"),
        serde_json::json!({}),
        Some(&owner_token),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "owner refresh 仍然 200: {j}");
    let new_code = j["code"].as_str().unwrap().to_string();
    assert_ne!(new_code, code2);
    assert!(new_code.len() == 6 && new_code.chars().all(|c| c.is_ascii_digit()));
    assert!(j["expires_at"].as_i64().unwrap() > 0);
    // 旧码此刻已不在库中（refresh 直接换新码）→ 404 code_not_found（或 410，二选一皆合法）
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"x","platform":"macos"}),
        None,
    )
    .await;
    assert!(
        st == StatusCode::NOT_FOUND || st == StatusCode::GONE,
        "old code after refresh: {st}"
    );
    assert!(j["error"] == "code_not_found" || j["error"] == "code_used");

    // I6：revoke 同样放宽——用非 owner 的 token 吊销当前码
    let (st, j) = del(&a, &format!("/v1/circles/{new_code}"), Some(&guest_token)).await;
    assert_eq!(st, StatusCode::OK, "非 owner revoke 必须 200（I6）: {j}");

    // revoke（DELETE）：吊销后 redeem → 404 code_not_found
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-e","secret":"s5","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    let code_e = j["code"].as_str().unwrap().to_string();
    let owner_e = j["device"]["device_token"].as_str().unwrap().to_string();
    let (st, _) = del(&a, &format!("/v1/circles/{code_e}"), Some(&owner_e)).await;
    assert_eq!(st, StatusCode::OK);
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code_e}/redeem"),
        serde_json::json!({"display_name":"y","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(j["error"], "code_not_found");
    // 无 token 的 revoke 同样 401
    let (st, j) = del(&a, "/v1/circles/000000", None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");
}

#[tokio::test]
async fn redeem_rate_limit_per_ip() {
    let (a, _db) = app().await;
    // 同一 IP（oneshot 无 ConnectInfo 时以 127.0.0.1 计）连续第 4 次 redeem → 429 rate_limited
    // 每轮用不同圈子不同码，计数按 IP 不按码
    for i in 0..3 {
        let (_, j) = post(
            &a,
            "/v1/circles",
            serde_json::json!({"network_name":format!("oschat-rl-{i}"),"secret":"s","display_name":"d","platform":"macos"}),
            None,
        )
        .await;
        let code = j["code"].as_str().unwrap().to_string();
        let (st, _) = post(
            &a,
            &format!("/v1/circles/{code}/redeem"),
            serde_json::json!({"display_name":"x","platform":"macos"}),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "redeem #{} should succeed", i + 1);
    }
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-rl-3","secret":"s","display_name":"d","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"x","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(j["error"], "rate_limited");
}

#[tokio::test]
async fn circle_full_at_254() {
    let (a, db) = app().await;
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-full","secret":"s","display_name":"d","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    // 池 10.77.0.2..=10.77.0.254 → 每圈 253 槽。owner 占 dev-1(.2)；
    // 预插 dev-2..dev-253（批量 252 行）凑满 253 台，再 redeem → 409 circle_full。
    for n in 2..=253i64 {
        sqlx::query(
            "INSERT INTO devices (network_name, hostname, display_name, platform, virtual_ipv4, device_token, joined_at) VALUES (?,?,?,'macos',?,?,1)",
        )
        .bind("oschat-full")
        .bind(format!("dev-{n}"))
        .bind(format!("d{n}"))
        .bind(format!("10.77.0.{}", n + 1))
        .bind(format!("preinsert-token-{n}"))
        .execute(&db.pool)
        .await
        .unwrap();
    }
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"x","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(j["error"], "circle_full");
}

#[tokio::test]
async fn redeem_returns_configured_intro_url_and_peers() {
    // Config 注入点：bootstrap_peers / intro_url 原样回写进 redeem 响应，且（Fix round 1）
    // bootstrap_peers/ctrl_port/network_name 同样出现在 create 响应（env 缺省时为空，不影响其他断言）
    let db = Db::connect(":memory:").await.unwrap();
    let cfg = Config {
        db_path: ":memory:".to_string(),
        bootstrap_peers: vec!["tcp://10.77.0.1:11010".to_string(), "tcp://1.2.3.4:11010".to_string()],
        intro_url_pub: "https://intro.example.com".to_string(),
    };
    let a = intro_svc::router_with_config(db.clone(), cfg);
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-cfg","secret":"sc","display_name":"d","platform":"macos"}),
        None,
    )
    .await;
    // Fix round 1（controller 裁决）：create 响应与 redeem 同源回写注入的运营字段，
    // owner 侧 osctl create 由此拿到 hub 地址（bootstrap_peers 死路消除）。
    assert_eq!(j["network_name"], "oschat-cfg");
    assert_eq!(j["ctrl_port"], 7442);
    assert_eq!(j["bootstrap_peers"][0], "tcp://10.77.0.1:11010");
    assert_eq!(j["bootstrap_peers"].as_array().unwrap().len(), 2);
    let code = j["code"].as_str().unwrap().to_string();
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"x","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["intro_url"], "https://intro.example.com");
    assert_eq!(j["bootstrap_peers"][0], "tcp://10.77.0.1:11010");
    assert_eq!(j["bootstrap_peers"].as_array().unwrap().len(), 2);
}

// ---- Task 6：roster 轮询 / seen 心跳 / display_name 清洗 ----

#[tokio::test]
async fn roster_returns_devices_and_delta_semantics() {
    let (a, _db) = app().await;
    // create(A)：owner dev-1
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-r1","secret":"s","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    let tok_a = j["device"]["device_token"].as_str().unwrap().to_string();
    // redeem(B)：dev-2
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    )
    .await;
    let tok_b = j["device"]["device_token"].as_str().unwrap().to_string();

    // A token，since=0 → 全量：version≥2、devices 含 dev-1/dev-2
    let (st, j) = get(&a, "/v1/circles/oschat-r1/roster?since=0", Some(&tok_a)).await;
    assert_eq!(st, StatusCode::OK);
    let cur = j["version"].as_u64().unwrap();
    assert!(cur >= 2, "version {cur}");
    let devices = j["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 2);
    let dev1 = devices.iter().find(|d| d["hostname"] == "dev-1").unwrap();
    let dev2 = devices.iter().find(|d| d["hostname"] == "dev-2").unwrap();
    assert_eq!(dev1["display_name"], "MBA");
    assert_eq!(dev1["platform"], "macos");
    assert_eq!(dev1["virtual_ipv4"], "10.77.0.2");
    assert!(dev1["joined_at"].is_number(), "joined_at 必在行内");
    assert_eq!(dev2["virtual_ipv4"], "10.77.0.3");

    // 同 since=version 再 GET → delta 语义：devices 空数组、version 不变
    let (st, j) = get(&a, &format!("/v1/circles/oschat-r1/roster?since={cur}"), Some(&tok_a)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["version"].as_u64().unwrap(), cur);
    assert_eq!(j["devices"].as_array().unwrap().len(), 0);

    // since 缺省 → 全量（非 delta）
    let (st, j) = get(&a, "/v1/circles/oschat-r1/roster", Some(&tok_a)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["devices"].as_array().unwrap().len(), 2);

    // B token 查 A 圈子 → 正常（同圈子）
    let (st, j) = get(&a, "/v1/circles/oschat-r1/roster?since=0", Some(&tok_b)).await;
    assert_eq!(st, StatusCode::OK, "same-circle guest token: {j}");

    // 伪造 token → 401；无 token → 401
    let (st, j) = get(&a, "/v1/circles/oschat-r1/roster?since=0", Some("forged-token-xyz")).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");
    let (st, j) = get(&a, "/v1/circles/oschat-r1/roster?since=0", None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");

    // 跨圈子 token → 401（另一圈子的 owner token 查 oschat-r1）
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-r2","secret":"s2","display_name":"Other","platform":"macos"}),
        None,
    )
    .await;
    let tok_other = j["device"]["device_token"].as_str().unwrap().to_string();
    let (st, j) = get(&a, "/v1/circles/oschat-r1/roster?since=0", Some(&tok_other)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");
}

#[tokio::test]
async fn seen_updates_and_returns_version() {
    let (a, db) = app().await;
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-s1","secret":"s","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    )
    .await;
    let tok_b = j["device"]["device_token"].as_str().unwrap().to_string();
    assert_eq!(st, StatusCode::OK);

    // POST seen 200，body.version 等于当前（redeem 后 = 2）
    let (st, j) = post(&a, "/v1/devices/me/seen", serde_json::json!({}), Some(&tok_b)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["version"].as_u64().unwrap(), 2);

    // last_seen_at 已更新（dev-2 建行时为 NULL）
    let row = sqlx::query("SELECT last_seen_at FROM devices WHERE network_name = 'oschat-s1' AND hostname = 'dev-2'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    use sqlx::Row;
    let seen: Option<i64> = row.try_get("last_seen_at").unwrap();
    assert!(seen.is_some_and(|t| t > 0), "last_seen_at {seen:?}");

    // seen 不 bump roster_version（在线状态是应用层语义，名单未动）
    let (st, j) = get(&a, "/v1/circles/oschat-s1/roster?since=2", Some(&tok_b)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["version"].as_u64().unwrap(), 2);
    assert_eq!(j["devices"].as_array().unwrap().len(), 0);

    // 401：无 token / 伪造 token
    let (st, _) = post(&a, "/v1/devices/me/seen", serde_json::json!({}), None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, j) = post(&a, "/v1/devices/me/seen", serde_json::json!({}), Some("nope")).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");
}

#[tokio::test]
async fn display_name_control_chars_stripped() {
    let (a, _db) = app().await;
    // create body display_name="a\u{1}b\n" → 写库路径清洗 → roster 行 display_name=="ab"
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-sc","secret":"s","display_name":"a\u{1}b\n","platform":"macos"}),
        None,
    )
    .await;
    let tok = j["device"]["device_token"].as_str().unwrap().to_string();
    let (st, j) = get(&a, "/v1/circles/oschat-sc/roster", Some(&tok)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["devices"][0]["display_name"], "ab");
}

// ---- M4d Task 1：kick 端点——圈内对等可踢 + 三态拒绝 ----

#[tokio::test]
async fn kick_endpoint() {
    let (a, db) = app().await;
    // 圈 A：owner(dev-1) + dev-2
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k1","secret":"s","display_name":"MBA","platform":"macos"}),
        None,
    ).await;
    let code_a = j["code"].as_str().unwrap().to_string();
    let tok_a1 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code_a}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    ).await;
    let _tok_a2 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-2

    // 圈 B：用于跨圈测试
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k2","secret":"s2","display_name":"Other","platform":"macos"}),
        None,
    ).await;
    let tok_b1 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1 of B

    // (1) owner 踢 dev-2 → 200，roster 不再含 dev-2，version +1
    let v_before = sqlx::query_scalar::<_, i64>(
        "SELECT roster_version FROM circles WHERE network_name = 'oschat-k1'"
    ).fetch_one(&db.pool).await.unwrap();
    let (st, j) = del(&a, "/v1/circles/oschat-k1/devices/dev-2", Some(&tok_a1)).await;
    assert_eq!(st, StatusCode::OK, "owner kick dev-2: {j}");
    assert_eq!(j["ok"], true);
    let v_after = sqlx::query_scalar::<_, i64>(
        "SELECT roster_version FROM circles WHERE network_name = 'oschat-k1'"
    ).fetch_one(&db.pool).await.unwrap();
    assert_eq!(v_after, v_before + 1, "roster_version 必须 +1");
    let remaining: Vec<String> = sqlx::query_scalar(
        "SELECT hostname FROM devices WHERE network_name = 'oschat-k1'"
    ).fetch_all(&db.pool).await.unwrap();
    assert!(!remaining.contains(&"dev-2".to_string()), "dev-2 必须已删除");

    // (2) 非 owner 踢他机：另建一圈，dev-2（非 owner）踢 dev-3 → 200（对等可踢）
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k3","secret":"s3","display_name":"MBA","platform":"macos"}),
        None,
    ).await;
    let code_c = j["code"].as_str().unwrap().to_string();
    let tok_c1 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code_c}/redeem"),
        serde_json::json!({"display_name":"X","platform":"macos"}),
        None,
    ).await;
    let tok_c2 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-2
    // dev-3 旁路 INSERT——兑换码一次性（redeem_inner 置 code_state='used'），
    // 同一 code_c 不能二次 redeem。目标设备只需真实存在于库（与 circle_full_at_254 同款纪律）。
    sqlx::query(
        "INSERT INTO devices (network_name, hostname, display_name, platform, virtual_ipv4, device_token, joined_at) VALUES (?,?,?,'macos',?,?,1)",
    )
    .bind("oschat-k3")
    .bind("dev-3")
    .bind("Y")
    .bind("10.77.0.4")
    .bind("seed-dev-3-token")
    .execute(&db.pool)
    .await
    .unwrap();
    // dev-2（非 owner）踢 dev-3 → 200（对等可踢）
    let (st, _) = del(&a, "/v1/circles/oschat-k3/devices/dev-3", Some(&tok_c2)).await;
    assert_eq!(st, StatusCode::OK, "非 owner kick dev-3 必须成功（对等可踢）");

    // (3) 自踢：dev-1 踢自己 → 422 self_kick（I5：不能与「名字为空」共用一个 key，
    // 否则客户端只能把它折叠成「服务暂时不可用」，把用户的操作错误报成服务故障）
    let (st, j) = del(&a, "/v1/circles/oschat-k3/devices/dev-1", Some(&tok_c1)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "自踢必须 422: {j}");
    assert_eq!(j["error"], "self_kick");

    // (4) 跨圈：用圈 B 的 token 踢圈 A 的（已不存在的）dev-2 → 401（不泄露圈子存在性）
    let (st, j) = del(&a, "/v1/circles/oschat-k1/devices/dev-2", Some(&tok_b1)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "跨圈必须 401: {j}");
    assert_eq!(j["error"], "unauthorized");

    // (5) 踢不存在：踢 dev-99 → 404 device_not_found（I5：这是「设备」不存在，不是「匹配码」不存在）
    let (st, j) = del(&a, "/v1/circles/oschat-k3/devices/dev-99", Some(&tok_c1)).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "踢不存在必须 404: {j}");
    assert_eq!(j["error"], "device_not_found");

    // (6) 无 token → 401
    let (st, j) = del(&a, "/v1/circles/oschat-k3/devices/dev-2", None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");
}

// ---- M4d 终审修复（C1/I6）：踢掉 owner 合法，且被踢者凭证即刻变 401 ----

/// C1 的信号源在 HTTP 边界上的契约：kick 硬删 `devices` 行 → 受害者的 device_token 从此
/// 查不到行 → 它带的每一条鉴权请求都是 401。osnet 正是把这一码认作「我已被移出圈子」
/// （`roster.rs` 的 401→revoked watch），supervisor 才发得出 EV_KICKED。
/// 这条测试钉住的是那套感知机制唯一的外部前提——它若变成 404/403/200，前端的 banner 就永不出现。
#[tokio::test]
async fn kicked_victim_token_authenticates_as_401_everywhere() {
    let (a, db) = app().await;
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k5","secret":"s5","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    let owner = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    )
    .await;
    let guest = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-2

    // 踢之前：被踢者的 roster 是 200（否则下面那条 401 什么也没证明）
    let (st, _) = get(&a, "/v1/circles/oschat-k5/roster", Some(&guest)).await;
    assert_eq!(st, StatusCode::OK, "踢之前 dev-2 的凭证必须能用");

    // I6：dev-2（非 owner）踢 owner dev-1 → 200。owner 只是圈内一台设备，允许被移出。
    let (st, j) = del(&a, "/v1/circles/oschat-k5/devices/dev-1", Some(&guest)).await;
    assert_eq!(st, StatusCode::OK, "踢 owner 必须 200（I6）: {j}");
    let remaining: Vec<String> = sqlx::query_scalar(
        "SELECT hostname FROM devices WHERE network_name = 'oschat-k5'"
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert!(!remaining.contains(&"dev-1".to_string()), "owner 行必须已删除");

    // 被踢者的鉴权面从此全是 401：roster（osnet 的轮询主路）与 refresh（码生命周期）同码。
    // ordinal 不重发（kick 不动分配器），所以库里不会再出现一个顶着 dev-1 的新设备把这一码填平。
    let (st, j) = get(&a, "/v1/circles/oschat-k5/roster", Some(&owner)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "被踢后 roster 必须 401（C1 信号源）: {j}");
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/refresh"),
        serde_json::json!({}),
        Some(&owner),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "被踢者的 refresh 也必须 401: {j}");
}

/// N4（spec §3.3b「踢掉 owner 后剩余成员仍能 refresh/revoke」、§8 同一句）。
/// I6 放宽要治的是**孤儿化**：owner 只是圈内一台设备，允许被踢（终审裁决 I6），
/// 那么踢掉 owner 之后这个圈的匹配码生命周期必须还握在剩余成员手里——
/// 刷码与吊销两件事都用 dev-2 自己的 token 完成，一步都不碰 owner 的凭证。
#[tokio::test]
async fn owner_kicked_member_still_refreshes_and_revokes() {
    let (a, _db) = app().await;
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k6","secret":"s8","display_name":"MBA","platform":"macos"}),
        None,
    )
    .await;
    let code = j["code"].as_str().unwrap().to_string();
    // owner 的 token 一次都不读：下面三步全用 dev-2 的凭证——「不靠 owner」就写在测试本身里。
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(j["device"]["hostname"], "dev-2");
    let guest = j["device"]["device_token"].as_str().unwrap().to_string();

    let (st, j) = del(&a, "/v1/circles/oschat-k6/devices/dev-1", Some(&guest)).await;
    assert_eq!(st, StatusCode::OK, "踢 owner 必须 200（I6）: {j}");

    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code}/refresh"),
        serde_json::json!({}),
        Some(&guest),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "owner 已删，成员 refresh 仍须 200（否则匹配码永久孤儿）: {j}");
    let code2 = j["code"].as_str().unwrap().to_string();
    assert_ne!(code2, code, "刷出来的必须是新码");

    let (st, j) = del(&a, &format!("/v1/circles/{code2}"), Some(&guest)).await;
    assert_eq!(st, StatusCode::OK, "owner 已删，成员 revoke 仍须 200: {j}");

    // 「revoke 真的做了事」的旁证：吊销后的码不可兑换（404 code_not_found，与既有 revoke 口径同码）。
    let (st, j) = post(
        &a,
        &format!("/v1/circles/{code2}/redeem"),
        serde_json::json!({"display_name":"z","platform":"macos"}),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "吊销后的码必须不可兑换: {st} {j}");
    assert_eq!(j["error"], "code_not_found");
}
