//! osshare::onboard 测试。
//!
//! 搬来的 4 条 = osctl 原 main.rs 的测试，断言逐字不动（搬运不改语义的可证部分）。
//! 新增 5 条 = 假 intro-svc：一条手写的 HTTP/1.1 TcpListener。不用 axum/reqwest-test——
//! osshare 不许出现 web 框架（spec §2），也不该为测试往生产依赖里塞东西。

use osshare::config::SavedConfig;
use osshare::onboard::{
    code_shape_ok, create_at, epoch_to_rfc3339, friendly_error, gen_network_name, gen_secret,
    join_at, kick, refresh_code, revoke_code,
};
use osshare::user_copy;
use osshare_proto::ShareToken;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

// ---- 搬来的 4 条（逐字）----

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

#[test]
fn error_table_generic_fallback_never_leaks() {
    let g = friendly_error(400, None);
    assert_eq!(g, "服务暂时不可用，请稍后重试");
    assert_eq!(friendly_error(500, Some("internal")), "服务暂时不可用，请稍后重试");
    assert!(!friendly_error(410, None).contains("internal"));
}

/// M4k：`invalid_request` 是服务端**认下了请求、拒了内容**。服务端四处发它，三处落在设备名上
/// （create 与 redeem 各一条 `sanitize_display_name`、PATCH rename 一条），第四处是 create 的
/// body 缺 `network_name`/`secret`——那两个字段由 `gen_network_name`/`gen_secret` 生成，恒非空，
/// 本客户端走不到。所以人话点名设备名。
/// 折叠进「服务暂时不可用」是把用户的输入错报成服务故障，与 M4d（I5）给自踢单开一句是同一条规矩。
#[test]
fn error_table_maps_invalid_request_as_input_error() {
    assert_eq!(
        friendly_error(422, Some("invalid_request")),
        "设备名不能是空的或只有空格与不可见字符，请换一个名字再试",
        "输入错不许折叠成「服务暂时不可用」"
    );
}

/// M4d（I5）：kick 的两条失败要说**这个动作自己的**人话。404 原本落到 `code_not_found` 那句
/// 「匹配码不存在」——踢人这条路上根本没有匹配码，屏幕上是句答非所问；422 自踢原本落到
/// catch-all「服务暂时不可用」——把用户的操作错误报成服务故障。
/// 单源断言：「设备不在圈里」与发送路径共用 `user_copy(UnknownPeer)` 那一句，两处不许漂移。
#[test]
fn error_table_maps_kick_variants() {
    assert_eq!(
        friendly_error(404, Some("device_not_found")),
        user_copy(ShareToken::UnknownPeer),
        "踢不存在的设备与发给不在圈里的设备必须是同一句人话（一处文案表，两处不漂移）"
    );
    assert_eq!(
        friendly_error(422, Some("self_kick")),
        "不能把自己移出圈子，要离开请用「退出圈子」",
        "自踢是用户动作错，不许折叠成「服务暂时不可用」"
    );
    // 404 的匹配码原文案仍归 redeem 路径所有——kick 走专属 key，不动它。
    assert_eq!(friendly_error(404, Some("code_not_found")), "匹配码不存在，请核对后重试");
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

// ---- 假 intro-svc ----

/// 一次请求的记账：方法、路径、全部请求头（小写名→值拼成的 Vec）、体。
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<String>,
    body: String,
}

/// 路由表项：(方法, 路径) → (状态码, 体)。
type Route = (String, String, u16, String);

/// 起一条假 intro：命中路由回固定响应，未命中回 500。返回 base URL 与记账表句柄。
/// accept 环无限循环，测试末尾 abort 即可（每个测试各自一个端口，互不串）。
async fn fake_intro(routes: Vec<Route>) -> (String, Arc<Mutex<Vec<Seen>>>, JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::new(Mutex::new(Vec::new()));
    let table = Arc::new(routes);
    let sink = seen.clone();
    let h = tokio::spawn(async move {
        loop {
            let (sock, _) = l.accept().await.unwrap();
            let table = table.clone();
            let sink = sink.clone();
            tokio::spawn(async move { serve_conn(sock, table, sink).await });
        }
    });
    (format!("http://127.0.0.1:{port}"), seen, h)
}

/// 一条连接上连续处理请求（reqwest 会复用连接，必须循环读；对端关闭即 read 到 0 → 退出）。
async fn serve_conn(mut sock: TcpStream, table: Arc<Vec<Route>>, sink: Arc<Mutex<Vec<Seen>>>) {
    loop {
        let Some(seen) = read_one(&mut sock).await else { return };
        let status_body = table
            .iter()
            .find(|(m, p, _, _)| *m == seen.method && *p == seen.path)
            .map(|(_, _, s, b)| (*s, b.clone()))
            .unwrap_or((500, "{\"error\":\"unhandled\"}".to_string()));
        sink.lock().unwrap().push(seen);
        let head = format!(
            "HTTP/1.1 {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: keep-alive\r\n\r\n",
            status_body.0,
            status_body.1.len()
        );
        if sock.write_all(head.as_bytes()).await.is_err() {
            return;
        }
        if sock.write_all(status_body.1.as_bytes()).await.is_err() {
            return;
        }
    }
}

/// 读请求行 + 头（到空行）+ content-length 体。半截/EOF → None（连接结束）。
async fn read_one(sock: &mut TcpStream) -> Option<Seen> {
    let start = read_line(sock).await?;
    let mut parts = start.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut len = 0usize;
    loop {
        let h = read_line(sock).await?;
        if h.trim_end().is_empty() {
            break;
        }
        if let Some(v) = h
            .to_ascii_lowercase()
            .strip_prefix("content-length:")
            .map(str::trim)
        {
            len = v.parse().unwrap_or(0);
        } else {
            headers.push(h.trim_end().to_string());
        }
    }
    let mut body = vec![0u8; len];
    if len > 0 {
        sock.read_exact(&mut body).await.ok()?;
    }
    Some(Seen {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

async fn read_line(sock: &mut TcpStream) -> Option<String> {
    let mut bytes = Vec::new();
    let mut b = [0u8; 1];
    loop {
        match sock.read(&mut b).await.ok()? {
            0 => return if bytes.is_empty() { None } else { Some(finish(bytes)) },
            _ => {
                if b[0] == b'\n' {
                    return Some(finish(bytes));
                }
                bytes.push(b[0]);
            }
        }
    }
}

fn finish(mut bytes: Vec<u8>) -> String {
    bytes.push(b'\n');
    String::from_utf8_lossy(&bytes).trim_end().to_string()
}

fn dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("oschat-onboard-{}-{tag}", std::process::id()));
    std::fs::remove_dir_all(&p).ok();
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// refresh/revoke 只认**本机盘上那串码**（I6 后不是身份门）：必须先从已落盘的配置认出 code 与 device_token。
/// 这两个测试测的就是「认得出 + 带得上 + 落得回」，所以种子用 osshare 自己的 save 写，
/// 而不是手搓 TOML 文件（手搓会把字段名拼错的失败伪装成被测行为）。
async fn seed_into(d: &Path, base: &str, code: &str) {
    SavedConfig {
        network_name: "oschat-seed0000".into(),
        secret: "SEEDSEEDSEEDSEEDSEED11".into(),
        hostname: "dev-1".into(),
        virtual_ipv4: "10.77.0.2".into(),
        display_name: "MBA".into(),
        platform: std::env::consts::OS.into(),
        device_token: "tok-1".into(),
        intro_url: base.into(),
        bootstrap_peers: vec!["tcp://127.0.0.1:11010".into()],
        current_code: Some(code.into()),
        revoked: false,
    }
    .save(d)
    .await
    .unwrap();
}

/// create 的种子响应（intro-svc 的 wire 事实：expires_at 为 epoch 秒，T5 起钉死）。
const CREATED: &str = "{\"code\":\"123456\",\"expires_at\":1700000000,\
\"device\":{\"hostname\":\"dev-1\",\"virtual_ipv4\":\"10.77.0.2\",\"device_token\":\"tok-1\"},\
\"bootstrap_peers\":[\"tcp://127.0.0.1:11010\"]}";

const REDEEMED: &str = "{\"network_name\":\"oschat-abcd1234\",\"secret\":\"S3cr3tS3cr3tS3cr3t\",\
\"device\":{\"hostname\":\"dev-2\",\"virtual_ipv4\":\"10.77.0.3\",\"device_token\":\"tok-2\"},\
\"bootstrap_peers\":[\"tcp://127.0.0.1:11010\"],\"intro_url\":\"\"}";

#[tokio::test]
async fn create_posts_local_identity_and_saves_config() {
    let (base, seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles".into(),
        201,
        CREATED.into(),
    )])
    .await;
    let d = dir("create");
    let o = create_at(&base, &d, "MBA").await.unwrap();
    srv.abort();

    // 出界形态：契约行需要的三项
    assert_eq!(o.code, "123456");
    assert_eq!(o.expires_at, 1_700_000_000);
    assert_eq!(o.cfg.hostname, "dev-1");
    assert_eq!(o.cfg.display_name, "MBA");
    assert_eq!(o.cfg.platform, std::env::consts::OS);
    assert_eq!(o.cfg.intro_url, base);
    assert_eq!(o.cfg.bootstrap_peers, vec!["tcp://127.0.0.1:11010".to_string()]);
    assert_eq!(o.cfg.current_code.as_deref(), Some("123456"));

    // 落盘 = 返回的同一份（app 与 osctl 之后都靠它认出圈子）
    let loaded = SavedConfig::load(&d).await.unwrap();
    assert_eq!(loaded.hostname, o.cfg.hostname);
    assert_eq!(loaded.device_token, o.cfg.device_token);
    assert_eq!(loaded.current_code, o.cfg.current_code);

    // 请求体是本地生成的身份四元组（network_name/secret 随机，只钉形态）
    let s = &seen.lock().unwrap()[0];
    assert_eq!((s.method.as_str(), s.path.as_str()), ("POST", "/v1/circles"));
    let j: serde_json::Value = serde_json::from_str(&s.body).unwrap();
    assert!(j["network_name"].as_str().unwrap().starts_with("oschat-"));
    assert_eq!(j["secret"].as_str().unwrap().len(), 20);
    assert_eq!(j["display_name"], "MBA");
    std::fs::remove_dir_all(&d).ok();
}

/// F-4 的 create 半边：`join_at` 有目录预检、`create_at` 没有，于是本地目录建不出来时
/// POST 照样发出去——服务端圈子已建、`device_token` 与首张匹配码已签发，然后 `cfg.save` 才报错，
/// 凭证随错误一起丢。那台圈子在服务端留着，客户端既列不出也删不掉，重试只会再生一个随机名、
/// 再造一个孤儿。判据不是错误文案（`save` 与预检同源、两句一样），是**一条请求都不许发**。
#[tokio::test]
async fn create_does_not_post_when_data_dir_unwritable() {
    let (base, seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles".into(),
        201,
        CREATED.into(),
    )])
    .await;
    let parent = dir("create-burn");
    let blocked = parent.join("app2");
    std::fs::File::create(&blocked).unwrap(); // 文件占住目录该在的位置 ⇒ create_dir_all 必失败
    let err = match create_at(&base, &blocked, "MBA").await {
        Ok(_) => panic!("目录建不出来时 create 必须判红，不许回 Created"),
        Err(e) => e.to_string(),
    };
    srv.abort();
    assert!(err.contains("无法创建数据目录"), "{err}");
    assert!(
        seen.lock().unwrap().is_empty(),
        "本地前提不成立时 create 一次都不许发——不能让服务端留下一个本机记不住的圈子"
    );
    std::fs::remove_dir_all(&parent).ok();
}

/// M4j-T2：服务端只会发恰好 6 位 ASCII 数字（`intro-svc/src/codes.rs::gen_code` 的 `{:06}`），
/// 而 `join_at` 把用户手输的任意串直接拼进 URL 路径。今天一位 typo（7 位/含空格）报的是
/// catch-all「服务暂时不可用，请稍后重试」——那是句假话，故障在输入不在服务；
/// 含 `#` 的那一类更会把请求打到别的端点上。判据在发请求之前，且只能在客户端做
/// （服务端对形态错的码没有任何专属响应，它只会说「不存在」）。
#[test]
fn code_shape_judge_is_six_ascii_digits() {
    assert!(code_shape_ok("123456"));
    assert!(code_shape_ok("000000"), "前导零合法：gen_code 均匀覆盖 000000..999999");
    assert!(!code_shape_ok("12345"), "少一位不合法");
    assert!(!code_shape_ok("1234567"), "多一位不合法——这就是用户最常敲错的那一位");
    assert!(!code_shape_ok(""));
    assert!(!code_shape_ok("12 3456"), "空格会把 URL 折成两截");
    assert!(!code_shape_ok("12345a"), "非数字");
    assert!(!code_shape_ok("12345_"), "非 ASCII 数字");
    assert!(!code_shape_ok("123456/"), "路径分隔符");
    assert!(!code_shape_ok("１２３４５６"), "全角数字不是 ASCII 数字");
}

/// 判据里那句「含 `#` 的输入会把请求打到 URL 上的别处」不是推测，是 reqwest 背后 URL 解析的实测：
/// `format!` 拼出的整串里 `#` 之后一律进 fragment，path 只剩到 `#` 之前——
/// 也就是说 `join_at` 原先那句 `format!("{base}/v1/circles/{code}/redeem")` 会**换一个端点**发出去。
/// 这条钉的是上游语义：哪天 reqwest 改了它的行为，这一条会红，而那正是需要知道的时候。
#[test]
fn unencoded_hash_in_path_segment_moves_the_request_off_the_intended_path() {
    let base = "http://127.0.0.1:59999";
    let code = "12#34";
    let u = reqwest::Url::parse(&format!("{base}/v1/circles/{code}/redeem")).unwrap();
    assert_eq!(u.path(), "/v1/circles/12", "redeem 那一段整个掉进 fragment 了");
    assert_eq!(u.fragment(), Some("34/redeem"));
}

#[tokio::test]
async fn join_rejects_bad_code_shape_without_request() {
    let (base, seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles/1234567/redeem".into(),
        200,
        REDEEMED.into(),
    )])
    .await;
    let d = dir("join-shape");
    let err = join_at(&base, &d, "1234567", "Air").await.unwrap_err().to_string();
    srv.abort();
    assert_eq!(err, "匹配码要正好 6 位数字，请核对后重试", "{err}");
    assert!(
        seen.lock().unwrap().is_empty(),
        "形态就不对时一次 redeem 都不许发——连「不存在」都不该替它背"
    );
    std::fs::remove_dir_all(&d).ok();
}

/// 同一判据也守**盘上**那串码（refresh/revoke 的咽喉 `require_code`）：`oschat.toml` 是用户能编辑的文件，
/// 一串被改坏的码今天会读成「服务暂时不可用」。两句必须同一句——文案表只留一处事实。
#[tokio::test]
async fn refresh_rejects_bad_saved_code_shape() {
    let (base, seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles/1234/refresh".into(),
        200,
        "{\"code\":\"222222\",\"expires_at\":1700003600}".into(),
    )])
    .await;
    let d = dir("refresh-shape");
    seed_into(&d, &base, "1234").await;
    let err = refresh_code(&d).await.unwrap_err().to_string();
    srv.abort();
    assert_eq!(err, "匹配码要正好 6 位数字，请核对后重试", "{err}");
    assert!(seen.lock().unwrap().is_empty(), "盘上的码形态不对时不许发 refresh");
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn join_falls_back_to_called_base_when_intro_url_empty() {
    let (base, _seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles/654321/redeem".into(),
        200,
        REDEEMED.into(),
    )])
    .await;
    let d = dir("join-fallback");
    let cfg = join_at(&base, &d, "654321", "Air").await.unwrap();
    srv.abort();

    assert_eq!(cfg.hostname, "dev-2");
    assert_eq!(cfg.virtual_ipv4, "10.77.0.3");
    // intro_url 为空（部署未配 INTRO_URL）→ 回落实际调用的 base（M1 的既有语义）
    assert_eq!(cfg.intro_url, base);
    // 兑换码已消耗：joiner 不持有 current_code（刷/吊要用本机盘上的码，不是身份门——I6）
    assert_eq!(cfg.current_code, None);
    assert!(SavedConfig::load(&d).await.is_ok(), "join 必须落盘");
    std::fs::remove_dir_all(&d).ok();
}

/// U88 盘上的那一半：被踢后 `revoked = true` 与旧凭证是**故意留着**的（`mark_revoked` 只标记不删），
/// 所以「不重装、不清数据、只用新匹配码重新入圈」能否回到可用态，全靠 join 整份覆盖配置文件。
/// 若哪天 join 改成读旧写差量，旧标记会活过重新入圈 → `supervisor.rs:91` 的 `circle_joined`
/// 恒读成未入网，顶栏卡在「你已被移出圈子」、入圈表单点不动（N2 死路复发）。
#[tokio::test]
async fn rejoin_after_kick_overwrites_revoked_flag() {
    let (base, _seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles/987654/redeem".into(),
        200,
        REDEEMED.into(),
    )])
    .await;
    let d = dir("rejoin-cleared");
    seed_into(&d, &base, "123456").await;
    osshare::config::mark_revoked(&d).await.unwrap();
    assert!(
        SavedConfig::load(&d).await.unwrap().revoked,
        "种子没造出被踢态：后面的判据无从谈起"
    );

    let cfg = join_at(&base, &d, "987654", "Air").await.unwrap();
    srv.abort();
    assert!(!cfg.revoked, "join 回包仍带 revoked——重新入圈没清标记");

    let after = SavedConfig::load(&d).await.unwrap();
    assert!(
        !after.revoked,
        "盘上 revoked 必须被重新入圈覆盖成 false，否则本机永远读成未入网"
    );
    assert_eq!(after.hostname, "dev-2", "重新入圈必须换成新设备身份");
    assert_eq!(after.device_token, "tok-2", "旧 token 不许残留");
    assert_eq!(after.current_code, None);
    std::fs::remove_dir_all(&d).ok();
}

/// P4：404 与 410/used 必须是两条不同的中文，且库里不能留下半个凭证。
#[tokio::test]
async fn join_maps_status_and_variant_to_distinct_lines() {
    let (base, _seen, srv) = fake_intro(vec![
        (
            "POST".into(),
            "/v1/circles/000000/redeem".into(),
            404,
            "{\"error\":\"code_not_found\"}".into(),
        ),
        (
            "POST".into(),
            "/v1/circles/111111/redeem".into(),
            410,
            "{\"error\":\"code_used\"}".into(),
        ),
    ])
    .await;
    let d = dir("join-err");
    let a = join_at(&base, &d, "000000", "Air").await.unwrap_err().to_string();
    let b = join_at(&base, &d, "111111", "Air").await.unwrap_err().to_string();
    srv.abort();
    assert_eq!(a, "匹配码不存在，请核对后重试");
    assert_eq!(b, "匹配码已被使用");
    assert_ne!(a, b, "两条必须不同：spec §9 要用户能分辨「核对」还是「刷新」");
    assert!(SavedConfig::load(&d).await.is_err(), "失败路径不得落盘");
    std::fs::remove_dir_all(&d).ok();
}

/// F-4：一次性匹配码不许被**本地**失败烧掉。真机现场：第二窗终端没设 `$M`
/// ⇒ `OSCHAT_DATA_DIR="/app2"` ⇒ redeem 先烧码、随后 cfg.save 报「无法创建数据目录」，
/// 用户拿正确码重试只剩「匹配码已被使用」，只能回 owner 端重签发。
#[tokio::test]
async fn join_does_not_redeem_when_data_dir_unwritable() {
    let (base, seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles/333333/redeem".into(),
        200,
        REDEEMED.into(),
    )])
    .await;
    let parent = dir("join-burn");
    let blocked = parent.join("app2");
    std::fs::File::create(&blocked).unwrap(); // 文件占住目录该在的位置 ⇒ create_dir_all 必失败
    let err = join_at(&base, &blocked, "333333", "Air").await.unwrap_err().to_string();
    srv.abort();
    assert!(err.contains("无法创建数据目录"), "{err}");
    assert!(
        seen.lock().unwrap().is_empty(),
        "本地前提不成立时 redeem 一次都不许发——码不能被烧掉"
    );
    std::fs::remove_dir_all(&parent).ok();
}

#[tokio::test]
async fn refresh_updates_saved_code_and_sends_bearer() {
    let d = dir("refresh");
    let (base, seen, srv) = fake_intro(vec![(
        "POST".into(),
        "/v1/circles/111111/refresh".into(),
        200,
        "{\"code\":\"222222\",\"expires_at\":1700003600}".into(),
    )])
    .await;
    seed_into(&d, &base, "111111").await;

    let (code, exp) = refresh_code(&d).await.unwrap();
    srv.abort();
    assert_eq!(code, "222222");
    assert_eq!(epoch_to_rfc3339(exp), "2023-11-14T23:13:20Z");
    assert_eq!(
        SavedConfig::load(&d).await.unwrap().current_code.as_deref(),
        Some("222222"),
        "刷新必须落盘，否则下次 refresh 打在旧码上"
    );
    let s = &seen.lock().unwrap()[0];
    assert_eq!((s.method.as_str(), s.path.as_str()), ("POST", "/v1/circles/111111/refresh"));
    assert!(
        s.headers
            .iter()
            .any(|h| h.to_ascii_lowercase() == "authorization: bearer tok-1"),
        "refresh 必须带 device_token：{:?}",
        s.headers
    );
    std::fs::remove_dir_all(&d).ok();
}

/// M4d-T2：kick 他机——DELETE /v1/circles/{nn}/devices/{hostname} 带 Bearer，
/// 成功回 `{"ok":true}`。**绝不删本地 oschat.toml**（那是 `leave` 自退的语义，踢人方仍在圈里）。
#[tokio::test]
async fn kick_deletes_peer_and_keeps_local_config() {
    let d = dir("kick");
    let (base, seen, srv) = fake_intro(vec![
        (
            "DELETE".into(),
            "/v1/circles/oschat-seed0000/devices/dev-2".into(),
            200,
            "{\"ok\":true}".into(),
        ),
        // 404（踢不存在的设备）折叠成表上的中文，且不得删本地配置
        (
            "DELETE".into(),
            "/v1/circles/oschat-seed0000/devices/dev-99".into(),
            404,
            "{\"error\":\"device_not_found\"}".into(),
        ),
    ])
    .await;
    seed_into(&d, &base, "123456").await;

    kick(&d, "dev-2").await.unwrap();
    let s = {
        let g = seen.lock().unwrap();
        g[0].clone()
    };
    assert_eq!(
        (s.method.as_str(), s.path.as_str()),
        ("DELETE", "/v1/circles/oschat-seed0000/devices/dev-2"),
    );
    assert!(
        s.headers
            .iter()
            .any(|h| h.to_ascii_lowercase() == "authorization: bearer tok-1"),
        "kick 必须带 device_token：{:?}",
        s.headers
    );
    assert!(
        SavedConfig::load(&d).await.is_ok(),
        "kick 是踢别人，本机凭证必须原样留着（只有 leave 才删 oschat.toml）"
    );

    // 失败路径：404 的人话来自共享文案表，且同样不得删本地配置
    let e = kick(&d, "dev-99").await.unwrap_err().to_string();
    srv.abort();
    assert_eq!(
        e,
        user_copy(ShareToken::UnknownPeer),
        "kick 的 404 要说「设备不在圈里」，不是 redeem 的「匹配码不存在」（I5）"
    );
    assert!(SavedConfig::load(&d).await.is_ok(), "kick 失败同样不得删本地配置");
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn revoke_clears_code_and_non_json_error_collapses() {
    let d = dir("revoke");
    let (base, seen, srv) = fake_intro(vec![
        ("DELETE".into(), "/v1/circles/333333".into(), 200, "{}".into()),
        // axum 的 400 默认是纯文本：不是 JSON → key=None → 通用兜底行
        (
            "POST".into(),
            "/v1/circles/404040/refresh".into(),
            400,
            "Invalid HTTP request received.".into(),
        ),
    ])
    .await;
    seed_into(&d, &base, "333333").await;

    revoke_code(&d).await.unwrap();
    assert_eq!(SavedConfig::load(&d).await.unwrap().current_code, None);
    // 计划原文此处是 `let del = &seen.lock().unwrap()[0];`——edition 2021 的 let 语句
    // 临时量（含 MutexGuard）存活到块末，锁会一直握着：下一处 `seen.lock()` 与假服务
    // 的记账锁全部自死锁（实测挂死）。收窄到显式块、取 clone；断言文本一字未动。
    let del = {
        let g = seen.lock().unwrap();
        g[0].clone()
    };
    assert_eq!((del.method.as_str(), del.path.as_str()), ("DELETE", "/v1/circles/333333"));

    // 吊销后没有码：refresh 必须**直接报错且不发请求**。拒绝理由是「本机盘上没这串码」这个数据缺口，
    // 不是身份门——终审 I6 放宽后服务端「token 属该圈即可」，任何成员的 token 都能刷/吊（N6）。
    // 老文案「仅创建设备可刷新/吊销」把放宽前的权限面写成现状，而这个测试曾把它钉成契约。
    let e = refresh_code(&d).await.unwrap_err().to_string();
    assert_eq!(e, "这台设备上没有保存匹配码——刷新/吊销要用本机盘上的那串码（加入圈子的那台不留这串码）");
    assert!(!e.contains("仅创建设备"), "拒绝句不许再拿身份当理由: {e}");
    assert_eq!(seen.lock().unwrap().len(), 1, "无码时不得发请求");

    // 非 JSON 的 400 → 折叠成通用行，不含上游原文
    seed_into(&d, &base, "404040").await;
    let late = refresh_code(&d).await.unwrap_err().to_string();
    srv.abort();
    assert_eq!(late, "服务暂时不可用，请稍后重试");
    assert!(!late.contains("Invalid HTTP"));
    std::fs::remove_dir_all(&d).ok();
}
