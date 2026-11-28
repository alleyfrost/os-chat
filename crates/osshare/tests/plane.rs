//! osshare::plane 测试。
//!
//! 搬运纪律：normalize/friendly 两条断言逐字不动——它们是「上移不改语义」的机器可读证据。
//! 新增三条只钉装配层的三个事实：拓扑（纯函数）、bind 失败的文案、Store 单源。
//! 不测真实 easytier 实例（那是 Plan A Task 9/13 的门），也不测 stop 次序：
//! stop 的价值在「长跑期间不对已销毁数据面刷错误」，600ms 内的单测断不出来，
//! Plan A Task 13 的收尾 pgrep 核验才是它的门（与 Plan A Task 10 注意 3 同一口径）。

mod common;

use std::sync::Arc;

use osnet::control::LocalInfo;
use osnet::transport::TcpTransport;
use osnet::OsnetError;
use osshare::client::Job;
use osshare::config::SavedConfig;
use osshare::outbox::Target;
use osshare::plane::{friendly_osnet, net_parts, normalize_ipv4, share_local_info, SharePlane};
use osshare::store::OutState;

#[test]
fn ipv4_normalization_appends_only_when_missing_mask() {
    assert_eq!(normalize_ipv4("10.77.0.3"), "10.77.0.3/24");
    assert_eq!(normalize_ipv4("10.77.0.3/24"), "10.77.0.3/24");
    assert_eq!(normalize_ipv4("10.77.0.3/16"), "10.77.0.3/16");
}

/// P4：四类 OsnetError 全映射中文，且绝不回显上游原文。
#[test]
fn friendly_osnet_never_leaks_upstream() {
    let upstream = "DataPlaneError { kind: NoOverlayRoute, message: \"destination ...\" }";
    let cases = [
        OsnetError::Unreachable(upstream.into()),
        OsnetError::Timeout(upstream.into()),
        OsnetError::Handshake(upstream.into()),
        OsnetError::Config(upstream.into()),
    ];
    for e in cases {
        let m = friendly_osnet(&e, "dev-1");
        assert!(m.starts_with("设备 dev-1") || m.starts_with("网络实例启动失败"), "{m}");
        assert!(!m.contains("DataPlaneError"), "{m}");
        assert!(!m.contains("NoOverlayRoute"), "{m}");
    }
    // Config 与设备无关（start/stop 失败），不带 hostname。
    assert_eq!(
        friendly_osnet(&OsnetError::Config("x".into()), "dev-9"),
        "网络实例启动失败，请检查本机配置与网络后重试"
    );
}

/// 拓扑三项都是**决策**而非实现细节：hub 不监听物理口（R2）、虚IP 必带掩码、
/// instance_name 带 pid（同机双实例已证并存）。它们在纯函数里钉，比在 Osnet::start 里钉便宜三个数量级。
#[test]
fn net_parts_pins_hub_topology_and_cidr_and_instance_name() {
    let cfg = saved("10.77.0.3", "https://intro.example/");
    let p = net_parts(&cfg);
    assert_eq!(p.cfg.virtual_ipv4, "10.77.0.3/24", "easytier 要 CIDR，intro 下发裸 IP");
    assert!(p.cfg.physical_listener.is_none(), "hub 拓扑：本机不开物理监听（hub-preflight R2）");
    assert_eq!(p.cfg.peer_uris, cfg.bootstrap_peers, "peer_uris 只能是下发的 hub 地址");
    assert!(p.cfg.instance_name.starts_with("dev-1-"), "{}", p.cfg.instance_name);
    assert_eq!(p.cfg.instance_name, format!("dev-1-{}", std::process::id()));
    // 尾斜杠必须在进 roster 之前剪掉：拼出来的 URL 会双斜杠，intro-svc 404。
    assert_eq!(p.cfg.intro_url, "https://intro.example");
    assert_eq!(p.roster.intro_url, "https://intro.example");
    assert_eq!(p.roster.network_name, cfg.network_name);
    assert_eq!(p.roster.device_token, cfg.device_token);
    assert_eq!((p.local.hostname.as_str(), p.local.display_name.as_str()), ("dev-1", "MBA"));
    assert_eq!(share_local_info(&cfg), p.local);
}

/// bind 未确认成功时，Err 必须是本模块那句固定中文——osctl 与 app 都直接把它透出去。
/// 端口占用是这条路径唯一能在单元测试里造出来的失败，也是零配置用户最常撞上的那个（7443 被别的进程占了）。
#[tokio::test]
async fn attach_reports_bind_failure_as_fixed_user_copy() {
    let d = common::temp_dir("plane-busy");
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    let e = SharePlane::attach_with(
        Arc::new(TcpTransport::new()),
        common::FakeResolver::new(&[]),
        local(),
        &d,
        port,
    )
    .await
    .unwrap_err();
    assert_eq!(e, format!("分享端口 {port} 未能就绪（数据面未起或端口被占），请稍后重试"));
    assert!(!e.contains("DataPlaneError") && !e.contains("AddressInUse"), "{e}");
    drop(busy);
    std::fs::remove_dir_all(&d).ok();
}

/// Store 单源（裁决 2 的机器可读面）：交出来的 Arc<Store> 必须就是 server 与 outbox
/// 正在用的那一个。若装配体各自再 open 一次，这里会是 1（两条独立连接池 + 恢复路径跑两遍）。
/// enqueue 行走的正是 outbox 手里那份 store，plane.store 读得到 ⇒ 三者同源。
#[tokio::test]
async fn attach_shares_one_store_between_server_outbox_and_caller() {
    let d = common::temp_dir("plane-store");
    let port = common::reserve_port();
    let p = SharePlane::attach_with(
        Arc::new(TcpTransport::new()),
        // dev-2 在名单但不可达（resolve→None）：enqueue 具名设备要求「在名单」，
        // 冲刷拨不通只会 bump_attempts，行一定还在——brief 空 resolver 的注释描述错了机制，
        // 断言文本不动，只改种子数据。
        common::FakeResolver::new(&[("dev-2", None)]),
        local(),
        &d,
        port,
    )
    .await
    .unwrap();
    assert!(!p.recovered, "空目录首开不是恢复");
    assert!(
        Arc::strong_count(&p.store) >= 2,
        "plane.store 必须是共享的那份，不是第二次 open 的副本"
    );

    // Enqueue 返回的是展开后的目标 hostname（非 id，Plan A Task 7 已钉签名）；行的身份用 job.id() 钉。
    let job = Job::text("hello-plane");
    let hosts = p.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    assert_eq!(hosts, vec!["dev-2".to_string()]);
    let rows = p.store.outbox_list().await.unwrap();
    assert_eq!(rows.len(), 1, "enqueue 的行必须能从 plane.store 读到");
    assert_eq!(rows[0].id, job.id());
    assert_eq!(rows[0].target_hostname, "dev-2");
    assert!(rows[0].meta_json.contains("hello-plane"), "{}", rows[0].meta_json);
    assert_eq!(OutState::parse(&rows[0].state), Some(OutState::Queued));
    p.stop();
    std::fs::remove_dir_all(&d).ok();
}

// ---- 测试脚手架 ----

fn local() -> LocalInfo {
    LocalInfo { hostname: "dev-1".into(), display_name: "MBA".into() }
}

/// SavedConfig 的测试种子：virtual_ipv4/intro_url 两个参数是各测试真正在变的东西。
fn saved(ipv4: &str, intro_url: &str) -> SavedConfig {
    SavedConfig {
        network_name: "oschat-plane00".into(),
        secret: "PLANEPANEPANEPANEPAN11".into(),
        hostname: "dev-1".into(),
        virtual_ipv4: ipv4.into(),
        display_name: "MBA".into(),
        platform: std::env::consts::OS.into(),
        device_token: "tok-plane".into(),
        intro_url: intro_url.into(),
        bootstrap_peers: vec!["tcp://127.0.0.1:11010".into()],
        current_code: None,
        revoked: false,
    }
}
