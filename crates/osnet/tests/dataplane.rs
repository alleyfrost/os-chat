use osnet::{config::OsnetConfig, instance::NetworkInstance, transport::{DataplaneTransport, Transport}};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn base(net: &str) -> OsnetConfig {
    OsnetConfig {
        network_name: net.into(), network_secret: "t-secret".into(),
        hostname: "h".into(), display_name: "H".into(), instance_name: "h".into(), virtual_ipv4: "10.77.0.1/24".into(),
        peer_uris: vec![], physical_listener: None,
        intro_url: String::new(), device_token: String::new(),
    }
}

#[tokio::test]
async fn dual_instance_dial_roundtrip() {
    let _ = tracing_subscriber::fmt().with_env_filter("warn").try_init();
    let mut a = base("m1-osnet-test");
    a.hostname = "a".into(); a.instance_name = "a-test".into();
    a.virtual_ipv4 = "10.77.0.1/24".into();
    a.physical_listener = Some("tcp://127.0.0.1:21011".into());
    let mut b = base("m1-osnet-test");
    b.hostname = "b".into(); b.instance_name = "b-test".into();
    b.virtual_ipv4 = "10.77.0.2/24".into();
    b.peer_uris = vec!["tcp://127.0.0.1:21011".into()];

    let ia = NetworkInstance::start(&a).unwrap();
    let ib = NetworkInstance::start(&b).unwrap();
    ia.wait_ready(Duration::from_secs(30)).await.unwrap();
    ib.wait_ready(Duration::from_secs(30)).await.unwrap();

    let ta = DataplaneTransport::new(ia.instance());
    let tb = DataplaneTransport::new(ib.instance());
    let mut listener = ta.bind(10022, Duration::from_secs(15)).await.unwrap();
    // 适配：brief 的 `let (mut r, mut w)` 中 mut 未被使用（两半直接 unwrap 消费），
    // 保留会触发 unused_mut 警告（0-warning 门禁），去掉。
    let (r, w) = tokio::join!(
        listener.accept(),
        tb.dial("10.77.0.1:10022".parse().unwrap(), Duration::from_secs(15))
    );
    let (ar, mut aw) = w.unwrap();
    let (mut br, bw) = r.unwrap();
    let echo = tokio::spawn(async move {
        // 适配：brief 原文 buf=[0u8;5]——dialer 只写 4B "ping"，read_exact(5) 永远凑不满，
        // 与 dialer 侧 take(4) 互等直接死锁（首跑实测挂起 >8min、端口 21011 被占）。改为 4。
        let mut buf = vec![0u8; 4];
        br.read_exact(&mut buf).await.unwrap();
        assert_eq!(buf, b"ping");
        let mut bw = bw; // 消费 ping 后写 pong 再 shutdown（EOF 定界，M0 条件 c）
        bw.write_all(b"pong").await.unwrap();
        bw.shutdown().await.unwrap();
    });
    let mut abuf = vec![0u8; 4];
    aw.write_all(b"ping").await.unwrap();
    aw.flush().await.unwrap();
    // 适配（实测定位）：brief 原文在 flush 后立即 drop(aw)——dialer 两半（aw + take 消耗的 ar）
    // 全部先释放后，b 侧 DataPlaneTcpStream 连同 flow lease 一起销毁（上游 tokio_smoltcp
    // TcpStream 无 Drop close 语义，socket.rs:93-160），echo 侧 bw.shutdown() 的 FIN
    // 无人应答 → poll_shutdown（socket.rs:199 状态必须到 FinWait2/TimeWait/Closed）
    // 卡满内部重传超时，实测整测 60.46s。保持 aw 存活至 echo 完成，b 侧栈 socket 存活并
    // ACK FIN，shutdown 毫秒级返回；shutdown→EOF 语义（M0 条件 c）仍然由 echo 验证。
    abuf.resize(0, 0);
    let mut acc = Vec::new();
    ar.take(4).read_to_end(&mut acc).await.unwrap();
    assert_eq!(acc, b"pong");
    echo.await.unwrap();
    drop(aw);
    ia.stop().await.unwrap();
    ib.stop().await.unwrap();
}
