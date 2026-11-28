//! Task 6 回补测试：RosterSync 真 HTTP 集成——intro-svc router 经 `axum::serve`
//! 起在 127.0.0.1 临时端口（listener.local_addr()），驱动真实轮询/seen 链路。
//! 无 easytier 实例：只验证 roster 客户端 ↔ 服务端契约（shapes / Bearer / delta）。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use osnet::roster::{RosterConfig, RosterSync};
use serde_json::json;
use sqlx::Row;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn serve_intro() -> (String, intro_svc::Db) {
    let db = intro_svc::Db::connect(":memory:").await.unwrap();
    let cfg = intro_svc::Config {
        db_path: ":memory:".to_string(),
        bootstrap_peers: vec![],
        intro_url_pub: String::new(),
    };
    let app = intro_svc::router_with_config(db.clone(), cfg);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), db)
}

/// create 圈子，返回 (code, network_name, owner device_token)。
async fn create_circle(http: &reqwest::Client, base: &str, nn: &str) -> (String, String, String) {
    let resp = http
        .post(format!("{base}/v1/circles"))
        .json(&json!({"network_name": nn, "secret": "s", "display_name": "Host", "platform": "macos"}))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "create {nn}: {}", resp.status());
    let j: serde_json::Value = resp.json().await.unwrap();
    (
        j["code"].as_str().unwrap().to_string(),
        nn.to_string(),
        j["device"]["device_token"].as_str().unwrap().to_string(),
    )
}

/// redeem 一台 guest 设备，返回 device_token。
async fn redeem_device(http: &reqwest::Client, base: &str, code: &str, name: &str) -> String {
    let resp = http
        .post(format!("{base}/v1/circles/{code}/redeem"))
        .json(&json!({"display_name": name, "platform": "macos"}))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "redeem {code}: {}", resp.status());
    let j: serde_json::Value = resp.json().await.unwrap();
    j["device"]["device_token"].as_str().unwrap().to_string()
}

async fn wait_devices(rs: &RosterSync, n: usize, version: u64) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if rs.devices().len() == n && rs.version() >= version {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timeout: devices={}/v{} (want {n}/v{version})",
            rs.devices().len(),
            rs.version()
        );
        rs.poll_now();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn roster_sync_polls_real_intro_svc() {
    let (base, db) = serve_intro().await;
    let http = reqwest::Client::new();

    // 造圈子 + redeem 两台 → dev-1/dev-2
    let (code, network_name, owner_token) = create_circle(&http, &base, "oschat-rt1").await;
    let guest_token = redeem_device(&http, &base, &code, "Guest").await;

    // RosterSync(dev-2 视角) spawn → 5s 内看到两台
    // 客户端视角：节流窗口取 50ms（生产默认 5s 由 with_min_interval 的单测覆盖）
    let rs = RosterSync::with_min_interval(
        RosterConfig {
            intro_url: base.clone(),
            network_name: network_name.clone(),
            device_token: guest_token.clone(),
            device_uid: String::new(),
        },
        Duration::from_millis(50),
    );
    let task = rs.clone().spawn();
    wait_devices(&rs, 2, 2).await;
    assert_eq!(rs.version(), 2, "create(1) + redeem(+1) → v2");

    // resolve：dev-1 → 10.77.0.2（owner 固定 ordinal 1）
    assert_eq!(
        rs.resolve("dev-1"),
        Some("10.77.0.2".parse().unwrap()),
        "devices={:?}",
        rs.devices()
    );
    assert_eq!(
        rs.resolve("dev-2"),
        Some("10.77.0.3".parse().unwrap())
    );
    assert!(rs.resolve("dev-9").is_none());

    // 客户端同周期 seen 心跳确实落库：dev-2 的 last_seen_at 在 5s 内非空
    let seen_deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let row = sqlx::query(
            "SELECT last_seen_at FROM devices WHERE network_name = 'oschat-rt1' AND hostname = 'dev-2'",
        )
        .fetch_one(&db.pool)
        .await
        .unwrap();
        let seen: Option<i64> = row.try_get("last_seen_at").unwrap();
        if seen.is_some_and(|t| t > 0) {
            break;
        }
        assert!(
            std::time::Instant::now() < seen_deadline,
            "client seen heartbeat never landed"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // 再 create 第二个圈子：各自独立 roster_version，不影响本圈子名单
    let (_, nn2, tok2) = create_circle(&http, &base, "oschat-rt2").await;
    assert_eq!(tok2.len(), 32);
    wait_devices(&rs, 2, 2).await; // 立即返回：名单未动
    rs.poll_now();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(rs.version(), 2, "other circle must not bump my version");
    assert_eq!(rs.devices().len(), 2);
    assert_eq!(nn2, "oschat-rt2");

    // 本圈子新增设备 → delta 生效：owner refresh 新码 + redeem 第三台，
    // poll_now 提前唤醒（5s 内看到 3 台，证明不等 60s 周期）
    let resp = http
        .post(format!("{base}/v1/circles/{code}/refresh"))
        .bearer_auth(&owner_token)
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "refresh: {}", resp.status());
    let j: serde_json::Value = resp.json().await.unwrap();
    let new_code = j["code"].as_str().unwrap().to_string();
    let resp = http
        .post(format!("{base}/v1/circles/{new_code}/redeem"))
        .json(&json!({"display_name": "Guest2", "platform": "macos"}))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "redeem #2: {}", resp.status());
    wait_devices(&rs, 3, 3).await;
    assert_eq!(
        rs.resolve("dev-3"),
        Some("10.77.0.4".parse().unwrap())
    );

    // seen 心跳链路活着（同周期 POST，失败不炸轮询）：owner token 直连 seen 端点验证
    let resp = http
        .post(format!("{base}/v1/devices/me/seen"))
        .bearer_auth(&owner_token)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let j: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(j["version"].as_u64().unwrap(), 3);

    drop(task);
}

/// 只用来**数请求次数**的 canned HTTP 服务：`connection: close` 逼 reqwest 每请求重连，
/// 于是「一次 accept == 一次客户端请求」。响应体对 roster/seen 都合法（serde 忽略多余字段）。
async fn counting_roster_server() -> (std::net::SocketAddr, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let count = count.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 512];
                // 读到请求头结束符就够（两个端点都无需要 body 才能回 200）
                while let Ok(n) = sock.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                count.fetch_add(1, Ordering::Relaxed);
                let body = r#"{"version":1,"devices":[]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, hits)
}

/// canned 服务：始终返回给定 status（带 `connection: close`），用于验证「非 401 错误不得被读成鉴权失效」。
async fn error_roster_server(status: u16) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 512];
                while let Ok(n) = sock.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let reason = if status == 500 {
                    "Internal Server Error"
                } else {
                    "Bad Gateway"
                };
                let resp =
                    format!("HTTP/1.1 {status} {reason}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    addr
}

/// C1（终审）：被踢 = 鉴权 401。intro-svc 把 victim 行硬删后，victim token 任何后续 API 都 401
/// ——这条测的就是「kick → guest 的 roster poll 撞 401 → revoked watch 置真」这条权威感知路径。
/// 离线可钉死的跨进程前提：真机 §3.5 才是最终验收门，但这条测在 CI 里守住机制本身。
#[tokio::test]
async fn kicked_device_401_sets_revoked_watch() {
    let (base, _db) = serve_intro().await;
    let http = reqwest::Client::new();
    let (code, network_name, owner_token) = create_circle(&http, &base, "oschat-kick1").await;
    let guest_token = redeem_device(&http, &base, &code, "Guest").await;

    let rs = RosterSync::with_min_interval(
        RosterConfig {
            intro_url: base.clone(),
            network_name: network_name.clone(),
            device_token: guest_token.clone(),
            device_uid: String::new(),
        },
        Duration::from_millis(50),
    );
    let task = rs.clone().spawn();
    wait_devices(&rs, 2, 2).await;

    // 未踢时 revoked 恒 false
    assert!(
        !*rs.revoked_watch().borrow_and_update(),
        "未踢时不得已 revoked"
    );

    // owner 踢掉 dev-2（guest 的 devices 行被硬删 → guest 原 token 后续任何 API 都 401）
    let resp = http
        .delete(format!("{base}/v1/circles/{network_name}/devices/dev-2"))
        .bearer_auth(&owner_token)
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "kick dev-2: {}", resp.status());

    // guest 继续 poll（poll_now 从 60s 睡唤醒）→ 撞 401 → revoked 5s 内置真
    let mut revoked = rs.revoked_watch();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if *revoked.borrow_and_update() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "kick 后 revoked 未置真（C1 感知路径未落地）"
        );
        rs.poll_now();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(task);
}

/// C1 反向：非 401 错误（500）不得被读成「被移除」。这是 revoked 与「网络抖动」的分界线——
/// 若这里也置真，任何服务端 5xx 都会把在线设备误踢下线。
#[tokio::test]
async fn non_401_error_does_not_set_revoked() {
    let addr = error_roster_server(500).await;
    let rs = RosterSync::with_min_interval(
        RosterConfig {
            intro_url: format!("http://{addr}"),
            network_name: "oschat-err".into(),
            device_token: "tok".into(),
            device_uid: String::new(),
        },
        Duration::from_millis(50),
    );
    let task = rs.clone().spawn();
    let mut revoked = rs.revoked_watch();
    // 跑两轮失败轮（首轮 + poll_now 唤醒一次）；RETRY=5s 不进本轮窗口，300ms 足够两跳
    tokio::time::sleep(Duration::from_millis(300)).await;
    rs.poll_now();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !*revoked.borrow_and_update(),
        "500 不得被读成鉴权失效（只有 401 才是被移除信号）"
    );
    drop(task);
}

/// 卫生包 item 1：`poll_now()` 窗口内不得放大请求，但唤醒不得丢。
#[tokio::test]
async fn poll_now_is_throttled_but_wake_is_not_lost() {
    let (addr, hits) = counting_roster_server().await;
    let rs = RosterSync::with_min_interval(
        RosterConfig {
            intro_url: format!("http://{addr}"),
            network_name: "oschat-throttle".into(),
            device_token: "tok".into(),
            device_uid: String::new(),
        },
        Duration::from_secs(2), // 窗口 >> 用例内所有等待，节流态才好断言
    );
    let task = rs.clone().spawn();

    // 第一轮 = GET roster + POST seen = 2 次请求
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while hits.load(Ordering::Relaxed) < 2 {
        assert!(std::time::Instant::now() < deadline, "first round never ran");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let base = hits.load(Ordering::Relaxed);

    // 连点 10 次：300ms 内一次新请求都不该发出去（窗口 2s 未到期）
    for _ in 0..10 {
        rs.poll_now();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        hits.load(Ordering::Relaxed),
        base,
        "poll_now x10 amplified requests inside the throttle window"
    );

    // 但唤醒不丢：窗口结束必须自己补拉一次（不是等 60s 周期）
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while hits.load(Ordering::Relaxed) <= base {
        assert!(std::time::Instant::now() < deadline, "throttled wake was lost");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(task);
}
