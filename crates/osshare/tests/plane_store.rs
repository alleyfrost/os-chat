//! M5 Task 1：Store 打开时机上移的可测缝。
//!
//! 搬运纪律：`attach` 的签名与语义逐字不动（osctl 是唯一生产调用方）；不变式 1 的
//! 「交出来的 Arc<Store> 就是 server/outbox 正在用的那一个」由 tests/plane.rs 钉着，
//! 注入路径共用同一条 attach_inner，那条断言因此也覆盖本 Task 的缝——这里不复制它，
//! 只新增注入路径独有的两个事实：**恢复事实归宿主**（注入路径恒 false）、
//! **签名收 Arc<Store> 且不二次 open**（注入句柄读得到 enqueue 的行）。

mod common;

use std::sync::Arc;

use osnet::control::LocalInfo;
use osnet::transport::TcpTransport;
use osshare::client::Job;
use osshare::outbox::Target;
use osshare::plane::SharePlane;
use osshare::store::{Opened, Store};

#[tokio::test]
async fn injected_store_is_the_plane_store() {
    let d = common::temp_dir("plane-store-inject");
    let port = common::reserve_port();
    let Opened { store, recovered } = Store::open(&d).await.unwrap();
    assert!(!recovered, "空目录首开不该有恢复事实");
    let store = Arc::new(store);

    let p = SharePlane::attach_with_store_transport(
        Arc::new(TcpTransport::new()),
        common::FakeResolver::new(&[("dev-2", None)]),
        LocalInfo { hostname: "dev-1".into(), display_name: "MBA".into() },
        store.clone(),
        port,
    )
    .await
    .unwrap();
    assert!(Arc::ptr_eq(&p.store, &store), "plane.store 必须是注入的那一份，不是二次 open 的副本");
    assert!(!p.recovered, "注入路径不自持恢复事实——它归宿主（打开库的那一方）");

    // enqueue 行走 outbox 手里那份库；用**注入句柄**（不经 p）读回，行的存在即同源证据。
    let job = Job::text("hello-inject");
    let hosts = p.outbox.enqueue(&job, &Target::One("dev-2".into())).await.unwrap();
    assert_eq!(hosts, vec!["dev-2".to_string()]);
    let rows = store.outbox_list().await.unwrap();
    assert_eq!(rows.len(), 1, "注入句柄必须读得到 outbox 写的行");
    assert_eq!(rows[0].id, job.id());
    p.stop();
    std::fs::remove_dir_all(&d).ok();
}
