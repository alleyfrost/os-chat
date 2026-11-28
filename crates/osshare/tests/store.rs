use osshare::store::{now_ms, InboxRow, Opened, OutRow, OutState, Store, DB_FILE};
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("oschat-store-{}-{tag}", std::process::id()));
    std::fs::remove_dir_all(&p).ok();
    std::fs::create_dir_all(&p).unwrap();
    p
}

async fn open(tag: &str) -> (Store, PathBuf, bool) {
    let d = dir(tag);
    let Opened { store, recovered } = Store::open(&d).await.unwrap();
    (store, d, recovered)
}

fn inbox(id: &str, from: &str) -> InboxRow {
    InboxRow {
        id: id.into(), kind: "text".into(), from_hostname: from.into(),
        from_display: from.into(), meta_json: "{\"type\":\"x\"}".into(),
        blob_path: None, size: 2, received_at: now_ms(), read: false, deleted: false,
    }
}

fn out(id: &str, target: &str) -> OutRow {
    OutRow {
        id: id.into(), target_hostname: target.into(), kind: "text".into(),
        meta_json: "{}".into(), blob_path: None, total_size: 0,
        state: OutState::Queued.as_str().into(), error_token: None,
        attempts: 0, next_retry_at: 0, sent_at: None,
    }
}

#[tokio::test]
async fn open_creates_layout_and_tables() {
    let (s, d, recovered) = open("layout").await;
    assert!(!recovered, "空目录首开不算恢复");
    assert!(d.join(DB_FILE).exists());
    assert!(d.join("blobs").is_dir() && d.join("tmp").is_dir());
    assert!(s.inbox_list(None, 10, 0).await.unwrap().is_empty());
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn corrupt_db_is_renamed_and_rebuilt_blobs_kept() {
    let d = dir("corrupt");
    std::fs::write(d.join(DB_FILE), b"definitely not a sqlite file").unwrap();
    std::fs::create_dir_all(d.join("blobs")).unwrap();
    std::fs::write(d.join("blobs/keep.txt"), b"blob").unwrap();
    let Opened { store, recovered } = Store::open(&d).await.unwrap();
    assert!(recovered, "损坏库必须报恢复事实（app 顶部横幅依赖它）");
    assert!(d.join("blobs/keep.txt").exists(), "恢复不得动 blobs");
    let renamed = std::fs::read_dir(&d)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().to_string()))
        .any(|n| n.starts_with("data.sqlite.corrupt-"));
    assert!(renamed, "旧库必须改名保留：{:?}", std::fs::read_dir(&d));
    // 重建后可正常写
    store.inbox_insert(&inbox("id-1", "dev-2")).await.unwrap();
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn inbox_insert_is_idempotent_by_id() {
    let (s, d, _) = open("idem").await;
    assert!(s.inbox_insert(&inbox("dup", "dev-2")).await.unwrap());
    assert!(!s.inbox_insert(&inbox("dup", "dev-2")).await.unwrap(), "同 id 二次插入必须返回 false");
    assert_eq!(s.inbox_list(None, 50, 0).await.unwrap().len(), 1);
    assert!(s.inbox_has("dup").await.unwrap());
    assert!(!s.inbox_has("other").await.unwrap());
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn inbox_list_filters_peer_and_paging_and_skips_deleted() {
    let (s, d, _) = open("list").await;
    for i in 0..5 {
        let mut r = inbox(&format!("a{i}"), "dev-2");
        r.received_at = i; // 排序靠它：DESC → a4 在前
        s.inbox_insert(&r).await.unwrap();
    }
    let mut r = inbox("b0", "dev-3");
    r.received_at = 99;
    s.inbox_insert(&r).await.unwrap();
    let page = s.inbox_list(Some("dev-2"), 2, 1).await.unwrap();
    // 订正：brief 期望 vec!["a2","a1"]，与 brief 自身 SQL（LIMIT ? OFFSET ? 直绑 offset）
    // 及其注释「DESC → a4 在前」矛盾：[a4,a3,a2,a1,a0] skip 1 take 2 = [a3,a2]。
    assert_eq!(page.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["a3", "a2"]);
    assert_eq!(s.inbox_list(None, 100, 0).await.unwrap().len(), 6);
    s.inbox_soft_delete("b0").await.unwrap();
    let after = s.inbox_list(None, 100, 0).await.unwrap();
    assert_eq!(after.len(), 5, "软删条目不得出现在列表");
    assert!(s.inbox_get("b0").await.unwrap().is_some(), "软删行仍在库（blob 保留语义）");
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn mark_read_by_peer_flips_only_live_unread_rows() {
    let (s, d, _) = open("peer_read").await;
    s.inbox_insert(&inbox("p1", "dev-2")).await.unwrap();
    s.inbox_insert(&inbox("p2", "dev-2")).await.unwrap();
    s.inbox_insert(&inbox("p3", "dev-3")).await.unwrap();
    s.inbox_insert(&inbox("p4", "dev-2")).await.unwrap();
    s.inbox_soft_delete("p4").await.unwrap();

    assert_eq!(
        s.inbox_mark_read_by_peer("dev-2").await.unwrap(),
        2,
        "只翻 dev-2 的未读行：p3 属于别的设备、p4 已软删"
    );
    assert_eq!(s.inbox_unread_counts().await.unwrap(), vec![("dev-3".to_string(), 1i64)]);
    assert!(!s.inbox_get("p4").await.unwrap().unwrap().read, "软删行不得被翻写");
    assert_eq!(s.inbox_mark_read_by_peer("dev-2").await.unwrap(), 0, "幂等：第二次没有可翻的行");
    assert_eq!(s.inbox_mark_read_by_peer("nobody").await.unwrap(), 0, "没有该设备时返回 0，不是错误");
    // 逐行 mark_read 退役后，「部分未读」的角标语义由这里接手：翻完之后新到一条，计数只算新那条。
    s.inbox_insert(&inbox("p5", "dev-2")).await.unwrap();
    let mut counts = s.inbox_unread_counts().await.unwrap();
    counts.sort();
    assert_eq!(counts, vec![("dev-2".to_string(), 1i64), ("dev-3".to_string(), 1i64)]);
    assert_eq!(s.inbox_mark_read_by_peer("dev-2").await.unwrap(), 1, "再来一次只翻新到的那条");
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn outbox_expand_per_target_and_independent_state() {
    let (s, d, _) = open("expand").await;
    // 「发给全部」= 写入时展开两行，状态互不影响（G6 真相）
    s.outbox_enqueue(&[out("x", "dev-2"), out("x", "dev-3")]).await.unwrap();
    s.outbox_set_state("x", "dev-2", OutState::Delivered, None, Some(7))
        .await.unwrap();
    s.outbox_set_state("x", "dev-3", OutState::Failed, Some("no-overlay-route"), None)
        .await.unwrap();
    let a = s.outbox_get("x", "dev-2").await.unwrap().unwrap();
    let b = s.outbox_get("x", "dev-3").await.unwrap().unwrap();
    assert_eq!((a.state.as_str(), a.sent_at), ("delivered", Some(7)));
    assert_eq!((b.state.as_str(), b.error_token.as_deref()), ("failed", Some("no-overlay-route")));
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn outbox_due_respects_next_retry_at_and_state() {
    let (s, d, _) = open("due").await;
    let now = now_ms();
    s.outbox_enqueue(&[out("due-now", "dev-2"), out("due-later", "dev-2")])
        .await
        .unwrap();
    s.outbox_bump_attempts("due-later", "dev-2", now + 60_000).await.unwrap();
    s.outbox_enqueue(&[out("done", "dev-2")]).await.unwrap();
    s.outbox_set_state("done", "dev-2", OutState::Delivered, None, None).await.unwrap();
    let due = s.outbox_due(now, 10).await.unwrap();
    assert_eq!(due.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["due-now"]);
    // bump_attempts 同时把 attempts +1 且 state 回 queued
    let later = s.outbox_get("due-later", "dev-2").await.unwrap().unwrap();
    assert_eq!((later.attempts, later.state.as_str()), (1, "queued"));
    std::fs::remove_dir_all(&d).ok();
}

#[tokio::test]
async fn retry_now_rearms_failed_row() {
    let (s, d, _) = open("retry").await;
    s.outbox_enqueue(&[out("r", "dev-2")]).await.unwrap();
    s.outbox_set_state("r", "dev-2", OutState::Failed, Some("checksum"), None).await.unwrap();
    s.outbox_retry_now("r", "dev-2").await.unwrap();
    let row = s.outbox_get("r", "dev-2").await.unwrap().unwrap();
    assert_eq!((row.state.as_str(), row.attempts, row.next_retry_at, row.error_token.as_deref()),
        ("queued", 0, 0, None), "用户点重试 = 清零退避与 token");
    std::fs::remove_dir_all(&d).ok();
}

/// 7 天判定纯函数（时间注入，不起真文件等待）。
#[tokio::test]
async fn tmp_lifecycle_and_prune_window() {
    assert!(Store::tmp_should_drop(0, 7 * 86_400_000), "整 7 天即清");
    assert!(!Store::tmp_should_drop(1, 7 * 86_400_000));
    assert!(Store::tmp_should_drop(0, 7 * 86_400_000 + 1));
    let (s, d, _) = open("prune").await;
    // 订正（裁决 1 的签名波及）：tmp_path 现返回 Result——id 消毒收口在 Store，
    // 合法 id 的既有断言逐处 .unwrap()，语义不变。
    let fresh = s.tmp_path("t-fresh").unwrap();
    std::fs::write(&fresh, b"x").map_err(|e| e.to_string()).unwrap();
    assert_eq!(s.prune_tmp(now_ms()).await.unwrap(), 0, "刚写的 tmp 不得被清");
    assert!(s.tmp_path("t-fresh").unwrap().exists());
    std::fs::remove_dir_all(&d).ok();
}

/// new_tmp/take_tmp：tmp 槽位生命周期（先写 tmp → rename 进 blobs 的接缝，spec §5.1）。
/// 订正：brief Produces 列出 new_tmp(id)/take_tmp(id) 且 Step 4 声称 12 条全绿，
/// 但 brief 测试正体只有 11 例且未覆盖这两个方法——按计数与契约补第 12 例。
#[tokio::test]
async fn new_tmp_resets_slot_and_take_tmp_claims_it() {
    let (s, d, _) = open("tmpslot").await;
    assert!(s.take_tmp("t1").is_none(), "未建过的 tmp 槽不得被认领");
    let p = s.new_tmp("t1").unwrap();
    assert_eq!(p, s.tmp_path("t1").unwrap());
    assert!(p.exists(), "new_tmp 必须建出可写空文件");
    std::fs::write(&p, b"partial").unwrap();
    let p2 = s.new_tmp("t1").unwrap();
    assert_eq!(std::fs::metadata(&p2).unwrap().len(), 0, "重开槽必须清残留半截数据");
    assert_eq!(s.take_tmp("t1").as_deref(), Some(p.as_path()), "take_tmp 不得删文件");
    assert!(p.exists(), "take_tmp 不得删文件");
    std::fs::remove_dir_all(&d).ok();
}

/// delivered 行 30 天后回收；收件箱行不受影响。
#[tokio::test]
async fn prune_delivered_only_after_30_days() {
    let (s, d, _) = open("pruneout").await;
    let now = now_ms();
    s.outbox_enqueue(&[out("p1", "dev-2"), out("p2", "dev-2")]).await.unwrap();
    s.outbox_set_state("p1", "dev-2", OutState::Delivered, None, Some(now)).await.unwrap();
    s.outbox_set_state("p2", "dev-2", OutState::Delivered, None, Some(now - 31 * 86_400_000))
        .await.unwrap();
    assert_eq!(s.prune_delivered(now).await.unwrap(), 1);
    assert!(s.outbox_get("p1", "dev-2").await.unwrap().is_some());
    assert!(s.outbox_get("p2", "dev-2").await.unwrap().is_none());
    std::fs::remove_dir_all(&d).ok();
}

/// blob/tmp 路径约定：blobs/<id>/<name>、tmp/<id>.part（spec §5.1）
#[tokio::test]
async fn paths_follow_layout() {
    let (s, d, _) = open("paths").await;
    assert_eq!(s.tmp_path("i1").unwrap().file_name().unwrap(), "i1.part");
    let b = s.blob_path("i1", "photo.png").unwrap();
    assert_eq!(b, d.join("blobs").join("i1").join("photo.png"));
    std::fs::remove_dir_all(&d).ok();
}

/// 控制器裁决 1（Task 3 评审 deferred minor，Task 5 落地）：`ShareMeta.id` 由 peer 控制，
/// id 的消毒必须收口在 Store——tmp_path/blob_path/new_tmp 是 `{id}.part` 与
/// `blobs/<id>/<name>` 的唯一拼接点，非法 id（含 `/`、`\`、`\0`、`.`/`..`、空）
/// 一律 ShareError，绝不静默改写（id 是幂等键）。take_tmp 拒收非法槽位。
/// token 复用既有 StorageIo——P4 词表冻结 10 个，不得为此新增。
#[tokio::test]
async fn illegal_ids_are_rejected_at_store() {
    let (s, d, _) = open("idcheck").await;
    for bad in ["../../x", "a/b", "a\\b", "evil\0name", "", "..", ".", "/abs", "x/../y"] {
        assert!(s.tmp_path(bad).is_err(), "tmp_path 必须拒绝 {bad:?}");
        assert!(s.blob_path(bad, "n").is_err(), "blob_path 必须拒绝 {bad:?}");
        assert!(s.new_tmp(bad).is_err(), "new_tmp 必须拒绝 {bad:?}");
        assert!(s.take_tmp(bad).is_none(), "take_tmp 不得认领非法槽位 {bad:?}");
    }
    // 合法 id 不误伤：uuid v7 / 点 / 连字符都是单层末段形态
    assert!(s.tmp_path("0198abcd-5678-7def-8a9b-0c1d2e3f4a5b").is_ok());
    assert!(s.tmp_path("ok.id-1").is_ok());
    assert!(s.blob_path("ok.id-1", "pho/to.png").is_ok(), "name 仍走既有消毒，不因 id 校验收紧而回归");
    std::fs::remove_dir_all(&d).ok();
}

/// busy_timeout 必须对池内「每一条」连接生效（G7 采样期不许出现 SQLITE_BUSY）。
/// 池 max_connections(4) 且连接懒创建：一次性 `PRAGMA busy_timeout … execute(&pool)`
/// 只覆盖执行它的那一条连接，其余连接只能靠 sqlx 内置默认值兜底——保证必须显式、
/// 逐连接（SqliteConnectOptions::busy_timeout），不得靠隐式默认或一条偏斜的 pragma。
/// 本例构造确定性场景：外部写者占住 WAL 写锁期间，并发发起两条 inbox_insert——
/// 一条占住池连接 1 并阻塞持锁，另一条迫使池新建连接 2（懒创建的第二条物理连接，
/// 用 TEMP TABLE 隔离取证确认其独立，见修复报告）。连接 2 必须以 5000ms 等锁
/// （本例 200ms 后放锁 → 成功），而非立刻 SQLITE_BUSY。
#[tokio::test]
async fn all_pooled_write_connections_honor_busy_timeout() {
    let (s, d, _) = open("busy").await;
    // 外部独立连接池先取走 WAL 唯一写位且不放（busy_timeout 只影响自己的等待行为）
    let ext = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(d.join(DB_FILE))
                .busy_timeout(std::time::Duration::from_millis(5000)),
        )
        .await
        .unwrap();
    let mut tx = ext.begin().await.unwrap();
    sqlx::query("INSERT INTO inbox (id,kind,from_hostname,from_display,meta_json,size,received_at) VALUES ('lock','text','p','p','{}',0,0)")
        .execute(&mut *tx)
        .await
        .unwrap();
    // 200ms 后放锁：远小于 5000ms——busy_timeout 真正生效的等待连接必然成功
    let releaser = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        tx.commit().await.unwrap();
    });
    let ra = inbox("busy-a", "dev-2");
    let rb = inbox("busy-b", "dev-2");
    let (a, b) = tokio::join!(s.inbox_insert(&ra), s.inbox_insert(&rb));
    releaser.await.unwrap();
    assert!(
        a.is_ok() && b.is_ok(),
        "池内新建连接必须按 busy_timeout=5000ms 等锁（200ms 后放锁即成功），不得立刻 SQLITE_BUSY: a={a:?} b={b:?}"
    );
    // 3 = busy-a + busy-b + 外部写者提交的 'lock' 行
    assert_eq!(s.inbox_list(None, 10, 0).await.unwrap().len(), 3);
    ext.close().await;
    std::fs::remove_dir_all(&d).ok();
}

