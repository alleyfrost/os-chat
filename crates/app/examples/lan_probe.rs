//! 真机一次性探针（非产品代码）：在真实网络拓扑上测局域网广播腿——发得出去吗、对端答不答。
//! 跑法：先关掉正在运行的 app（7444/7445 只有一个实例能用），再
//! `cargo run -p app --example lan_probe`。临时数据目录，不碰默认数据目录。

use std::time::Duration;

use app::lan::{broadcast, LanService};
use osshare::store::{Opened, Store};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(app::DEV_DEFAULT_FILTER)
        .with_target(false)
        .init();

    let dir = std::env::temp_dir().join(format!("os-lan-probe-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let Opened { store, .. } = Store::open(&dir).await.unwrap();

    let ifaces = broadcast::list_ifaces();
    println!("PROBE ifaces = {} 条", ifaces.len());
    for i in &ifaces {
        println!(
            "  {:<10} {:<16} mask {:<16} bcast={}",
            i.name,
            i.addr.to_string(),
            i.netmask,
            if i.link_broadcast { "Y" } else { "N" }
        );
    }
    let port = app::lan::lan_udp_port();
    println!("PROBE legs(port={port}) = {:?}", broadcast::legs(port));

    let svc = LanService::start(&dir, std::sync::Arc::new(store))
        .await
        .expect("探针起不来局域网面（端口被占？先关 app）");
    svc.set_display_name("mac-probe");

    for round in 1..=3 {
        let devs = svc.scan().await;
        println!("PROBE 第 {round} 轮扫描后登记表：{} 台", devs.len());
        for d in &devs {
            println!(
                "  host={} disp={} ip={} tcp={} online={} friend={}",
                d.hostname, d.display_name, d.ip, d.tcp, d.online, d.friend
            );
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    svc.bye();
    std::fs::remove_dir_all(&dir).ok();
}
