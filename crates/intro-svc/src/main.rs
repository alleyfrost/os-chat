//! intro-svc 二进制入口：`--bind`（默认 127.0.0.1:7540）、`--db`（默认 intro.sqlite）、
//! env `INTRO_BOOTSTRAP_PEERS` / `INTRO_URL` 回写进 redeem 响应。
//! XFF 优先、否则 peer addr → `into_make_service_with_connect_info::<SocketAddr>()`。

use std::net::SocketAddr;
use std::str::FromStr;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bind = "127.0.0.1:7540".to_string();
    let mut cfg = intro_svc::Config::from_env();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                bind = args.next().ok_or("--bind requires a value")?;
            }
            "--db" => {
                cfg.db_path = args.next().ok_or("--db requires a value")?;
            }
            "-h" | "--help" => {
                println!("usage: intro-svc [--bind <addr>] [--db <path>] (env: INTRO_BOOTSTRAP_PEERS, INTRO_URL)");
                return Ok(());
            }
            other => {
                return Err(format!("unknown argument: {other}").into());
            }
        }
    }

    let db = intro_svc::Db::connect(&cfg.db_path).await?;
    let app = intro_svc::router_with_config(db, cfg);
    let listener = tokio::net::TcpListener::bind(SocketAddr::from_str(&bind)?).await?;
    // 只记绑定地址，不记任何 secret/token。
    println!("intro-svc listening on {bind}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
