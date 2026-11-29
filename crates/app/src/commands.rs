//! 本模块的 `#[tauri::command]` 分两面：圈子面与 M5 局域网面（条数会随任务变，所以这里不记数——
//! 权威的清单是 `lib.rs` 的 `generate_handler!`，两边必须逐条对上）。三条统一纪律：
//! 1. **出错只返回固定中文**：`user_copy(token)` / `onboard` 的 `friendly_error` 产物 / 本模块常量。
//!    `ShareError.detail`、reqwest 错误、文件路径统统只进 tracing（spec §9）。
//! 2. **未就绪 = `state.hub()?`**，即 `NET_NOT_READY` 一句；不是 panic，也不是空列表。
//! 3. **载荷只走 dto**：返回类型一律 `Result<XxxDto | Vec<XxxDto> | (), String>`。
//!
//! 参数命名：Rust 侧 `snake_case`，JS 侧键 `camelCase`（tauri-macros 用 heck::ToLowerCamelCase）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use osshare::client::Job;
use osshare::error::{user_copy, ShareError};
use osshare::outbox::Target;
use osshare::store::InboxRow;
use tauri::{AppHandle, Emitter, State};

use crate::dto::{
    circle_dto, entry, lan_peer_dto, out_row_dto, CircleDto, InboxDto, LanPeerDto, OutDto, PeerDto,
};
use crate::lan::{LanService, LAN_NOT_READY, NO_LOCAL_CODE_INVITE};
use crate::state::{AppState, Hub};
use crate::supervisor::{self, peers_snapshot, LoadOutcome};

/// spec §7 的分页口径：收件箱一次 200 条，**不引入虚拟列表**就靠这个上限兜住。
pub const PAGE: u32 = 200;

const ALREADY_LIVE: &str = "本机已经连上圈子了。要换一个圈子请先退出本程序，再用 osctl 重新加入";
const NEED_DISPLAY_NAME: &str = "请先填一个显示名";
const NEED_BODY: &str = "要发的内容是空的";
const NO_FILE_TO_SAVE: &str = "这条记录没有可保存的文件（可能已被清理）";
const ENTRY_GONE: &str = "这条记录已经不在了";
const SAVE_INTO_DATA_DIR: &str = "不能保存到 oschat 自己的数据目录里";
// 写入侧（建父目录 / copy 失败）与「没有源文件」是两回事：源在、目标写不进去时，
// 说「可能已被清理」会把用户支去翻收件箱。Fix round 1（F2）经控制方授权新增第七常量；
// 同 ALREADY_LIVE 的口径：固定中文、给出出路、无路径无上游原文无内部术语，原始 IO 证据只进 tracing。
const SAVE_WRITE_FAILED: &str = "没能保存到这个位置，目标位置写不进去——请换一个位置或清理后重试";
// M5 局域网面两句：邀请门（未入圈 ≠ 无匹配码，出路不同）与直发文件源校验。
const NEED_CIRCLE_FIRST: &str = "你还没加入圈子——先创建或加入一个圈子，才能邀请别人进来";
const NO_FILE_TO_SEND: &str = "要发送的文件不存在或已被移动，请重新选择";
// M3b 刷新匹配码的门：成员机拿不到码是产品面缺口登记来的（M3b 平台面第 3 项）。
// 缺口是「盘上没有这串码」，不是「身份不够」——M4d I6 后服务端只验 token 归属圈 + 码有效性，
// 任何一台存着码的设备都能刷；出路因此只能指向另一台设备，而不是本机的某个按钮。
const NEED_CIRCLE_CODE: &str = "你还没加入圈子——先创建一个圈子，才有匹配码可以给别人";
const NO_LOCAL_CODE: &str = "这台设备上没有保存匹配码，刷不了——请在创建这个圈子的那台设备上点「刷新匹配码」，再把新码告诉你";
// M3c（spec §5.1）：Android 有了「存到手机」这条出口，于是 `save_to`（自定义路径 + 保存面板）
// 变成桌面专属。这条常量是绕过 UI 直调 IPC 时的兜底门——门留着，只换了句子；
// 删门等于开一条没人验收的写入路（裁决记在计划 Task 3 Step 5 之后）。
const SAVE_TO_DESKTOP_ONLY: &str =
    "另存到指定位置只在桌面端提供——手机上请用「存到手机」，文件会进系统的下载目录";

/// `ShareError` → 人话：只用 token，`detail`（上游原文）进日志（spec §9）。
fn share_msg(ctx: &str, e: &ShareError) -> String {
    tracing::warn!("{ctx} 失败 token={} detail={}", e.token.as_str(), e.detail);
    user_copy(e.token).to_string()
}

/// `anyhow`（来自 `osshare::onboard`）→ 人话：那条路径上 `to_string()` 已经是表驱动中文，
/// 原样透出即可；这里只做一件事——把它同时写进日志，便于归档取证。
fn onboard_msg(ctx: &str, e: anyhow::Error) -> String {
    let m = e.to_string();
    tracing::warn!("{ctx} 失败: {m}");
    m
}

/// 裁决 E 的判据（纯函数，Step 1 有表）。
fn onboarding_guard(has_hub: bool) -> Option<&'static str> {
    has_hub.then_some(ALREADY_LIVE)
}

/// 分页折回合法区间（Step 1 有表）。
fn page(limit: Option<u32>) -> u32 {
    match limit {
        Some(n) if (1..=PAGE).contains(&n) => n,
        _ => PAGE,
    }
}

/// 把路径锚到它**最近的存在祖先**上再解析：从末尾逐段剥掉不存在的分量、`canonicalize`
/// 剩下的前缀（这一步顺带消掉 `..` 与符号链接）、然后把剥掉的分量原样接回去。
/// 目标文件此刻通常还不存在（那是保存面板要写的位置），所以不能直接 canonicalize 整条路径。
/// `canonicalize` 失败就退回未解析的祖先——至多退化成词法比较，不比现状更差，绝不 panic。
fn resolve_anchored(p: &Path) -> PathBuf {
    let mut trailing: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = p;
    // 循环必然终止：剥到根（`/` 或盘符）必然存在；`file_name()`/`parent()` 给 None 时也停。
    while !cursor.exists() {
        let Some(name) = cursor.file_name() else { break };
        trailing.push(name.to_os_string());
        let Some(parent) = cursor.parent() else { break };
        cursor = parent;
    }
    let mut resolved = cursor.canonicalize().unwrap_or_else(|_| cursor.to_path_buf());
    for name in trailing.iter().rev() {
        resolved.push(name);
    }
    resolved
}

/// 裁决 H：目标在数据目录**之外**才允许写。
/// 两侧都先过 `resolve_anchored`（解析后再比）：纯词法的 `starts_with` 会被
/// `/tmp/../<data_dir>/oschat.toml` 这类拼接与「词法在外、解析后在内」的符号链接绕过——
/// 而这条检查要堵的恰恰是被注入的 webview 覆盖自己凭证文件，所以它**读文件系统**（这正是目的，
/// 不是疏漏；brief 里「两道检查都是纯函数」对本函数不再成立）。
/// 比较仍走 `Path::starts_with`（按分量不比字符串），`/tmp/oschat` 与 `/tmp/oschat-2` 不混为一谈。
/// 另有一条 fail-closed 前置：含 `..` 的 dest 一律判「不许写」（见函数内注释）。
fn outside_data_dir(dir: &Path, dest: &Path) -> bool {
    // `..` 一律拒：resolve_anchored 的剥尾循环在「`..` 挂在还不存在的目录后面」时会退化成词法比较，
    // 而 save_to 自己的 create_dir_all 随后就把那个目录建出来——词法放行等于把凭证交给内核去解析。
    // 保存面板给出的路径永远不含 `..`，所以这条 fail-closed 不会误伤真实用户操作。
    if dest.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return false;
    }
    let dir = resolve_anchored(dir);
    let dest = resolve_anchored(dest);
    !dest.starts_with(&dir)
}

/// 「另存」的源：只认库里的 `blob_path`，且此刻必须还是个文件（spec §5.3 的 7 天清理可能已经抹掉它）。
fn blob_source(row: &InboxRow) -> Result<PathBuf, String> {
    let Some(p) = row.blob_path.as_ref() else {
        return Err(NO_FILE_TO_SAVE.to_string());
    };
    let path = PathBuf::from(p);
    if !path.is_file() {
        return Err(NO_FILE_TO_SAVE.to_string());
    }
    Ok(path)
}

/// 命令侧的快照读法。`Hub` 的字段是私有的组合，这里只把 `osnet.engine` 与 `store` 两个内层 Arc
/// 交给 `supervisor::peers_snapshot`——那才是「名单 + 未读计数」的唯一实现。
async fn snap(hub: &Arc<Hub>) -> Vec<PeerDto> {
    peers_snapshot(&hub.osnet.engine, &hub.store).await
}

/// `circle_status` 的内核：Task 4 的命令与 create/join 的返回都走它（同一份读法，两个入口）。
/// supervisor 的 `circle:changed`（F-7）也走它——事件 payload 与命令返回体必须同形，
/// 于是这里只有一份读法。
pub(crate) async fn circle_status_of(state: &AppState) -> CircleDto {
    let dir = state.dir();
    let loaded = supervisor::load_config(&dir).await;
    let cfg = match &loaded {
        LoadOutcome::Ok(c) => Some(c),
        _ => None,
    };
    circle_dto(
        cfg,
        supervisor::circle_joined(&loaded),
        state.has_hub(),
        state.recovered(),
        state.error(),
        // F-4（spec §9）：LAN 面降级人话与圈状态同一条出界通道——前端顶栏状态区一次读齐。
        state.lan_error(),
    )
}

/// 顶栏与恢复横幅的唯一读法：一次调用拿到 joined/ready/recovered/errorCopy。
/// 它**不**是错误源——未入网也返回 Ok（`joined=false`），因为那是初始态而不是故障。
#[tauri::command]
pub async fn circle_status(state: State<'_, AppState>) -> Result<CircleDto, String> {
    Ok(circle_status_of(&state).await)
}

/// 创建圈子：`osshare::onboard::create`（落盘凭证 + 首张匹配码）→ 立即装配 → 回 `circle_status` 同形结果。
/// 装配失败不回错误：`circle_status_of` 的 `ready=false` + `errorCopy` 已经把失败说清楚了，
/// 「入网成功但组网还在重试」是真实且常见的中间态，把它报成错误会让用户以为入网本身失败了。
#[tauri::command]
pub async fn create_circle(
    state: State<'_, AppState>,
    handle: AppHandle,
    display_name: String,
) -> Result<CircleDto, String> {
    if let Some(msg) = onboarding_guard(state.has_hub()) {
        return Err(msg.to_string());
    }
    let name = display_name.trim().to_string();
    if name.is_empty() {
        return Err(NEED_DISPLAY_NAME.to_string());
    }
    let dir = state.dir();
    osshare::onboard::create_uid(&dir, &name, &state.uid())
        .await
        .map_err(|e| onboard_msg("create_circle", e))?;
    // 名字独立于圈子持久化：退圈/重入都还用它（默认=主机名）。
    let _ = crate::device::save(&dir, &name);
    supervisor::bootstrap((*state).clone(), handle).await;
    Ok(circle_status_of(&state).await)
}

/// 用匹配码入网：redeem（落盘）→ 立即装配。
/// 匹配码的「不存在/已过期/已被使用」分别由 `onboard::friendly_error` 给固定中文（spec §9），
/// app 侧**不**再判一次长度——服务端已经是唯一权威，客户端多一条规则就多一处会漂移的地方。
#[tauri::command]
pub async fn join_circle(
    state: State<'_, AppState>,
    handle: AppHandle,
    code: String,
    display_name: String,
) -> Result<CircleDto, String> {
    if let Some(msg) = onboarding_guard(state.has_hub()) {
        return Err(msg.to_string());
    }
    let name = display_name.trim().to_string();
    if name.is_empty() {
        return Err(NEED_DISPLAY_NAME.to_string());
    }
    let dir = state.dir();
    osshare::onboard::join_uid(&dir, code.trim(), &name, &state.uid())
        .await
        .map_err(|e| onboard_msg("join_circle", e))?;
    let _ = crate::device::save(&dir, &name);
    supervisor::bootstrap((*state).clone(), handle).await;
    Ok(circle_status_of(&state).await)
}

/// 手动刷新名单（spec §8.1 的用户面出口）：踢一次 roster 轮询 + 给已建链路发 hint，然后**立即回当下快照**。
/// 不 await 那次 HTTP：`poll_now()` 是节流唤醒（窗口内不放大请求），拉取在后台循环里完成，
/// 拉到之后泵会自己发 `peers:changed`。所以这条命令返回的是「已踢 + 当前」，不是「拉完之后」。
#[tauri::command]
pub async fn roster_refresh(state: State<'_, AppState>) -> Result<Vec<PeerDto>, String> {
    let hub = state.hub()?;
    hub.osnet.roster.poll_now();
    hub.osnet.engine.send_hint();
    Ok(snap(&hub).await)
}

#[tauri::command]
pub async fn peers(state: State<'_, AppState>) -> Result<Vec<PeerDto>, String> {
    let hub = state.hub()?;
    Ok(snap(&hub).await)
}

/// M4d-T3：把另一台设备移出圈子（圈内对等可踢，服务端只验 token 归属圈）。
/// 三步与 `roster_refresh` 同构：`onboard::kick`（DELETE，成功即服务端 bump roster_version）
/// → `poll_now()` 踢一次名单轮询 + `send_hint()` → 立即回当下快照。
/// **回包是「当下」快照，不是「踢后」快照**（I4）：`poll_now()` 只 `notify_one()`，真正的轮询跑在
/// spawn 出去的任务上；engine 又读同一份尚未更新的 roster 与还没摘掉的 link（control.rs `peers()`），
/// 所以这里极可能仍带着被踢那台。前端据此做乐观移除（store `kickPeer` → `removePeer`），
/// 权威名单由 `peers:changed` 泵收敛——把回包当整表覆盖会把刚踢掉的那台又写回来。
/// `onboard::kick` 失败直接 `Err`（不 poll、不动本地）：本机凭证 `oschat.toml` 本就由 kick 保留，无需回滚。
/// 与 `leave_circle` 的区别：`leave_circle` 是自退（调 `/devices/me` + 拆本机 plane，返 `CircleDto`）；
/// `circle_kick` 是踢他机（调 `/devices/:hostname`，不拆本机 plane，返 `Vec<PeerDto>`）。
#[tauri::command]
pub async fn circle_kick(
    state: State<'_, AppState>,
    hostname: String,
) -> Result<Vec<PeerDto>, String> {
    let hub = state.hub()?;
    let dir = state.dir();
    osshare::onboard::kick(&dir, &hostname)
        .await
        .map_err(|e| onboard_msg("circle_kick", e))?;
    hub.osnet.roster.poll_now();
    hub.osnet.engine.send_hint();
    Ok(snap(&hub).await)
}

/// 发文本：`Job::text` → `enqueue` 展开 per-target 行 → 回那些行（裁决 F：返回值即这一次操作的真相）。
/// 名单里没人 / 目标不在名单 → `enqueue` 返回 `UnknownPeer`，`user_copy` 那句「该设备不在当前圈子里，
/// 或已被移出」原样成为 IPC 错误。这里**不**替它换文案：那张表是 osctl 与 app 共用的单源。
#[tauri::command]
pub async fn send_text(
    state: State<'_, AppState>,
    target: String,
    body: String,
) -> Result<Vec<OutDto>, String> {
    let hub = state.hub()?;
    if body.trim().is_empty() {
        return Err(NEED_BODY.to_string());
    }
    let job = Job::text(body);
    send_job(&hub, &job, &target).await
}

/// 发文件。`path` 来自系统选择面板（`tauri-plugin-dialog`），`Job::file` 会流式算 sha256+size
/// （Plan A Task 6，绝不为大文件建 `Vec<u8>`）。**源路径只进 `OutRow.blob_path` 列，不过 IPC**
/// （Step 3 的 `out_row_dto` 就是这条的钉）。
/// Android 的 `path` 不是路径而是 `content://` URI：那种串进 `File::open` 永远失败，
/// 症状是 `StorageIo` 那句「检查磁盘空间与目录权限」的假话。所以那种形状先落一个真路径（M4e）。
#[tauri::command]
pub async fn send_file(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    path: String,
) -> Result<Vec<OutDto>, String> {
    let hub = state.hub()?;
    let data_dir = state.dir();
    let src = if crate::platform::is_content_uri(&path) {
        stage_content_uri(Some(hub.store.as_ref()), &app, &data_dir, &path)
            .await
            .ok_or_else(|| {
                // 落不了盘就归 `StorageIo` 这一桶：失败确实发生在「往自己的目录写」上，归类诚实。
                // 不新造 token、也不改文案——那十个 token 由 spec P4 冻住，那张人话表与 osctl 共用。
                share_msg("stage_for_send", &ShareError::storage("content uri 未落盘"))
            })?
    } else {
        path
    };
    let job = Job::file(Path::new(&src))
        .await
        .map_err(|e| share_msg("send_file", &e))?;
    send_job(&hub, &job, &target).await
}

/// 转发一条**收到的**消息到指定目标：文本重建 `Job::text`，文件从库里的 blob 路径重新入队。
/// 前端拿不到 blob 路径（那是 IPC 契约之外的），所以「转发」只能在 Rust 侧把字节再接一次——
/// 这不是复制文件，`Job::file` 只算 sha/大小，发送时按流读原 blob。
#[tauri::command]
pub async fn forward_inbox(
    state: State<'_, AppState>,
    id: String,
    target: String,
) -> Result<Vec<OutDto>, String> {
    let hub = state.hub()?;
    let row = hub
        .store
        .inbox_get(&id)
        .await
        .map_err(|e| share_msg("forward_inbox", &e))?
        .ok_or_else(|| ENTRY_GONE.to_string())?;
    let dto = entry(&row);
    let job = if let Some(text) = dto.text {
        Job::text(text)
    } else if dto.has_blob {
        let Some(p) = row.blob_path.as_deref() else {
            return Err(NO_FILE_TO_SAVE.to_string());
        };
        Job::file(Path::new(p))
            .await
            .map_err(|e| share_msg("forward_inbox", &e))?
    } else {
        return Err(NO_FILE_TO_SAVE.to_string());
    };
    send_job(&hub, &job, &target).await
}

/// `content://` → 应用私有目录里的一个真文件，回那条路径；`None` = 没能落地（Kotlin 拒了、
/// 插件没起来、URI 已失效）。目录策略在 Rust（`send_staging_dir`），Kotlin 只搬字节。
/// 抄之前先回收上一批：`live` 由 outbox 现成的 `blob_path` 列凑出来（`Job::File.path` 逐字进那列，
/// 见 `outbox::enqueue`），不为这条新开查询。**名单读不到就一个都不删**——
/// 空名单会让判据把整个目录判成可回收，那正是「删掉正等着退避重发的文件」的事故。
async fn stage_content_uri(
    store: Option<&osshare::store::Store>,
    app: &AppHandle,
    data_dir: &Path,
    uri: &str,
) -> Option<String> {
    let dir = crate::platform::send_staging_dir(data_dir);
    if std::fs::create_dir_all(&dir).is_err() {
        // 目录都建不起来就别往下走：Kotlin 也写不进一个不存在的目录。
        tracing::warn!("send 暂存目录建不起来");
        return None;
    }
    // 回收名单来自 outbox。store 只是「凑回收名单」的来源，缺席（启动竞态、或局域网直发时根本没圈子 hub）
    // 就跳过这一轮回收——暂存与回收是两件事，后者缺席不许挡前者，否则未入圈的直发会被误判成「没连上圈子」。
    if let Some(store) = store {
        match store.outbox_list().await {
            Ok(rows) => {
                let live: HashSet<String> =
                    rows.iter().filter_map(|r| r.blob_path.clone()).collect();
                let dropped = crate::platform::prune_staging_dir(&dir, &live);
                if dropped > 0 {
                    tracing::debug!("send 暂存回收 {dropped} 份");
                }
            }
            Err(_) => tracing::warn!("outbox_list 失败，本轮跳过暂存回收"),
        }
    }
    crate::platform::stage_for_send(app, uri, &dir).await
}

/// 两条发送命令的共同后半段。
async fn send_job(hub: &Arc<Hub>, job: &Job, target: &str) -> Result<Vec<OutDto>, String> {
    let targets = hub
        .outbox
        .enqueue(job, &Target::parse(target))
        .await
        .map_err(|e| share_msg("enqueue", &e))?;
    let mut rows = Vec::with_capacity(targets.len());
    for t in &targets {
        let row = hub
            .store
            .outbox_get(job.id(), t)
            .await
            .map_err(|e| share_msg("outbox_get", &e))?;
        if let Some(r) = row {
            rows.push(out_row_dto(&r));
        }
    }
    Ok(rows)
}

/// 所有者端出码（扫码加入的展示侧）：6 位码 → 二维码 SVG。前端 `v-html` 渲染；
/// 码只可能是 6 位数字（`joinqr::is_join_code` 先验），注入面为零。
#[tauri::command]
pub fn join_qr_svg(code: String) -> Result<String, String> {
    crate::joinqr::qr_svg(&code).ok_or_else(|| "匹配码形状不对，生成不了二维码".to_string())
}

/// 扫码加入（加入端）：拉起相机扫码，把扫到的文本按 join 载荷解析成 6 位码。
/// 没扫到 / 扫到的不是加入二维码 都回固定人话；桌面无相机走 stub → 「没扫到二维码」。
#[tauri::command]
pub async fn scan_qr(handle: AppHandle) -> Result<String, String> {
    let raw = crate::platform::scan_qr(&handle)
        .await
        .ok_or_else(|| "没扫到二维码".to_string())?;
    crate::joinqr::parse_join_code(&raw).ok_or_else(|| "扫到的不是加入二维码".to_string())
}

#[tauri::command]
pub async fn inbox_list(
    state: State<'_, AppState>,
    peer: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<InboxDto>, String> {
    let hub = state.hub()?;
    let rows = hub
        .store
        .inbox_list(peer.as_deref(), page(limit), offset.unwrap_or(0))
        .await
        .map_err(|e| share_msg("inbox_list", &e))?;
    Ok(rows.iter().map(entry).collect())
}

/// M4l：进入一个会话 = **一次**翻掉该设备的全部未读行，返回被翻掉的行数（前端不拿它算角标）。
/// 照裁决 F 仍要补发 `peers:changed`：左栏角标是另一个视图，不补发就得等下一次轮询——
/// 逐行标读时这里是 N 次重算加 N 次广播，现在一次。
#[tauri::command]
pub async fn inbox_mark_read_by_peer(
    state: State<'_, AppState>,
    handle: AppHandle,
    peer: String,
) -> Result<u64, String> {
    let hub = state.hub()?;
    let n = hub
        .store
        .inbox_mark_read_by_peer(&peer)
        .await
        .map_err(|e| share_msg("inbox_mark_read_by_peer", &e))?;
    let _ = handle.emit(crate::supervisor::EV_PEERS, snap(&hub).await);
    Ok(n)
}

/// 软删（`deleted=1`，blob 文件保留——「另存后删」不丢原文件，spec §5.3）。同样补发角标快照。
#[tauri::command]
pub async fn inbox_delete(
    state: State<'_, AppState>,
    handle: AppHandle,
    id: String,
) -> Result<(), String> {
    let hub = state.hub()?;
    hub.store
        .inbox_soft_delete(&id)
        .await
        .map_err(|e| share_msg("inbox_delete", &e))?;
    let _ = handle.emit(crate::supervisor::EV_PEERS, snap(&hub).await);
    Ok(())
}

/// 会话内图片预览的原始字节上限：超过就不走 IPC（base64 会把体积再放大约 4/3），
/// 退回文件卡片——「另存」仍可用，用户想看图可以先存下来。
const MAX_PREVIEW_BYTES: u64 = 8 * 1024 * 1024;
const IMAGE_UNREADABLE: &str = "这张图读不出来（可能已被清理）";

fn image_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    }
}

/// 会话里就地预览一张图：从库里 `blob_path` 读缓存、编成 data URL 过界。
/// **不产生新的磁盘副本**，也不把路径交给前端（路径出界等于给前端拼本机路径的能力）。
/// `Ok(None)` 是「这条不适合预览」（非图片 / 文件不在 / 超上限），前端退回文件卡片；
/// `Err` 只留给「记录不在了」这类该响一声的情况。
#[tauri::command]
pub async fn inbox_image(state: State<'_, AppState>, id: String) -> Result<Option<String>, String> {
    let hub = state.hub()?;
    let row = hub
        .store
        .inbox_get(&id)
        .await
        .map_err(|e| share_msg("inbox_image", &e))?
        .ok_or_else(|| ENTRY_GONE.to_string())?;
    let Some(p) = row.blob_path.as_deref() else {
        return Ok(None);
    };
    if !crate::dto::is_image_name(p) {
        return Ok(None);
    }
    let meta = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("inbox_image 读元数据失败: {e}");
            return Ok(None);
        }
    };
    if meta.len() > MAX_PREVIEW_BYTES {
        return Ok(None);
    }
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("inbox_image 读文件失败: {e}");
            return Err(IMAGE_UNREADABLE.to_string());
        }
    };
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(Some(format!("data:{};base64,{b64}", image_mime(Path::new(p)))))
}

/// 清空收件历史：`peer=None` 是全部，`Some` 是单个会话。只软删（blob 留给清理任务），
/// 返回被移除的行数，由前端决定要不要再拉一次列表。
#[tauri::command]
pub async fn inbox_clear(
    state: State<'_, AppState>,
    handle: AppHandle,
    peer: Option<String>,
) -> Result<u64, String> {
    let hub = state.hub()?;
    let n = hub
        .store
        .inbox_soft_delete_all(peer.as_deref())
        .await
        .map_err(|e| share_msg("inbox_clear", &e))?;
    let _ = handle.emit(crate::supervisor::EV_PEERS, snap(&hub).await);
    Ok(n)
}

/// 清掉发送侧的终态记录（已送达/失败），排队与发送中不在此列（见 store 里的注释）。
#[tauri::command]
pub async fn outbox_clear(state: State<'_, AppState>) -> Result<u64, String> {
    let hub = state.hub()?;
    hub.store
        .outbox_delete_terminal()
        .await
        .map_err(|e| share_msg("outbox_clear", &e))
}

#[tauri::command]
pub async fn outbox_list(state: State<'_, AppState>) -> Result<Vec<OutDto>, String> {
    let hub = state.hub()?;
    let rows = hub
        .store
        .outbox_list()
        .await
        .map_err(|e| share_msg("outbox_list", &e))?;
    Ok(rows.iter().map(out_row_dto).collect())
}

/// 手动重发一行：清零退避与 attempts（Plan A `outbox_retry_now`），并立刻冲这台。
/// 只动被点的那一行——「发给全部」的其它设备各行其是（spec §5.2）。
#[tauri::command]
pub async fn outbox_retry(
    state: State<'_, AppState>,
    id: String,
    target: String,
) -> Result<(), String> {
    let hub = state.hub()?;
    hub.outbox
        .retry(&id, &target)
        .await
        .map_err(|e| share_msg("outbox_retry", &e))?;
    Ok(())
}

/// M4b-T1：取消并删除一行出站。只接受 queued/failed 态——sending 态在飞任务不可中断。
/// 与 outbox_retry 对称的 `(id, target)` 签名，前端在同一气泡上按状态显示「重试」或「取消」。
#[tauri::command]
pub async fn outbox_cancel(
    state: State<'_, AppState>,
    id: String,
    target: String,
) -> Result<(), String> {
    let hub = state.hub()?;
    hub.outbox
        .cancel(&id, &target)
        .await
        .map_err(|e| share_msg("outbox_cancel", &e))?;
    Ok(())
}

/// 另存收件里的文件。源 = 库里的 `blob_path`（前端从不持有路径），目标 = 前端给的保存面板路径。
/// 检查两道：`blob_source`（纯函数）+ `outside_data_dir`（解析后再比，要读文件系统，见其注释）；Step 1 各有表。
#[tauri::command]
pub async fn save_to(state: State<'_, AppState>, id: String, dest: String) -> Result<(), String> {
    // M3c spec §5.1：Android 的另存出口换成了 `save_to_media`（写系统位置），这条只剩桌面保存面板那条路。
    // 门留着是为了绕过界面的直接调用拿到同一句话，不是为了把手机用户挡在外面。
    if std::env::consts::OS == "android" {
        return Err(SAVE_TO_DESKTOP_ONLY.to_string());
    }
    let hub = state.hub()?;
    let row = hub
        .store
        .inbox_get(&id)
        .await
        .map_err(|e| share_msg("inbox_get", &e))?
        .ok_or_else(|| ENTRY_GONE.to_string())?;
    let src = blob_source(&row)?;
    let to = PathBuf::from(&dest);
    let dir = state.dir();
    if !outside_data_dir(&dir, &to) {
        return Err(SAVE_INTO_DATA_DIR.to_string());
    }
    if let Some(parent) = to.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| {
                // 原始 IO 证据只进日志；给用户的是「存不下来」这一句可操作的话（F2 起有专属常量）。
                tracing::warn!("save_to 建父目录失败: {e}");
                SAVE_WRITE_FAILED.to_string()
            })?;
    }
    tokio::fs::copy(&src, &to).await.map_err(|e| {
        // 源文件此刻是存在的（`blob_source` 刚验过）——失败原因是目标写不进去，别说「可能已被清理」。
        tracing::warn!("save_to copy 失败: {e}");
        SAVE_WRITE_FAILED.to_string()
    })?;
    Ok(())
}

/// 收件条目存到手机的公开位置（M3c spec §5.1）。源 = 库里的 `blob_path`，与 `save_to` 同一个
/// `blob_source` 门；目标由 Kotlin 决定（MediaStore 或应用外置目录），前端从不传路径——
/// 所以这条命令没有「写进数据目录」的风险面，也不需要 `outside_data_dir` 那道检查。
/// 回包是 `platform` 表上的成品句，前端原样上屏。
#[tauri::command]
pub async fn save_to_media(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<String, String> {
    let hub = state.hub()?;
    let row = hub
        .store
        .inbox_get(&id)
        .await
        .map_err(|e| share_msg("inbox_get", &e))?
        .ok_or_else(|| ENTRY_GONE.to_string())?;
    let src = blob_source(&row)?;
    // 显示名只能来自 DTO：`InboxRow` 里没有这一格（地基读数 10），走 `dto::entry` 才是同源。
    let name = crate::dto::entry(&row)
        .file_name
        .unwrap_or_else(|| id.clone());
    crate::platform::save_to_media(&app, &src, &name).await
}

/// 取那一发挂起的分享（M3c spec §3 + M4h §3.2）。两个平面各有各的槽（Android 是 Kotlin 的挂起槽，
/// 桌面是 `platform::DESKTOP_SHARE` 那个进程级 static），回包都是载荷原样透传——
/// 前端 `normalizeShare` 才是它唯一的判据处，Rust 不解释内容、也不落日志（分享内容不进日志）。
#[tauri::command]
pub async fn pending_share(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    Ok(crate::platform::take_pending_share(&app).await)
}

/// 桌面开机自启的当下状态（M4g spec §6）。回**系统那边的真值**，不是前端上一次点了什么。
#[tauri::command]
pub fn autostart_state(app: AppHandle) -> bool {
    crate::platform::autostart_enabled(&app)
}

/// 登记/注销开机自启。成败由平台层读回真值判，这里不解释、也不现拼文案（人话单源在 desktop.rs）。
#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {
    crate::platform::autostart_apply(&app, enabled)
}

/// 关于那一格的产品号。值取自 `PackageInfo::version`——codegen 从 tauri.conf.json 的 `version` 生成它
/// （缺那一格才落到 `env!("CARGO_PKG_VERSION")`，tauri-codegen 2.7.2 `context.rs:255`），
/// 与 macOS 的 Info.plist、APK 的 versionName 同一个源。这里既不写死数字，也不拿 crate 版本当产品号。
#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// 问 GitHub Releases 有没有新版本。
///
/// 网络失败也是一条正常结果：这里把「连不上 / 限流 / 还没有发布」都翻成人话交给界面，
/// 命令本身只对「参数都不成立」返回 Err——版本比较在 `crate::update` 里有自己的单测。
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<crate::update::UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    crate::update::check(&current).await
}

/// 用系统浏览器打开 Release 页。
///
/// 白名单只放 GitHub：这个字符串来自远端 JSON，不能当成任意 URL 的入口——
/// 否则一个被篡改的 releases 响应就能让「点一下」变成打开任意站点。
#[tauri::command]
pub fn update_open(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/") {
        return Err("只打开 GitHub 上的发布页。".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| format!("打不开下载页：{e}"))
}

/// 读本机设备名：盘上有就用，否则回落系统主机名（未入圈也有值）。
#[tauri::command]
pub fn device_name(state: State<'_, AppState>) -> String {
    crate::device::load(&state.dir())
}

/// 改本机设备名，一处收口三个面：
/// ① 持久化（独立于圈子，退圈/重入都还用它）；
/// ② 局域网面：刷 `display_name`——LAN 帧的 `disp` 取这里，**下一次 ping/pong/hello 就把新名带给已知的局域网对端**；
/// ③ 圈子面：已入圈才 PATCH 服务端（`onboard::rename`）→ roster 同步，圈友那边更新它们显示的本机名。
/// 未入圈时只做 ①②（没有服务端身份可改）。
#[tauri::command]
pub async fn set_device_name(
    state: State<'_, AppState>,
    handle: AppHandle,
    name: String,
) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(NEED_DISPLAY_NAME.to_string());
    }
    let dir = state.dir();
    crate::device::save(&dir, &name).map_err(|_| "设备名保存失败".to_string())?;
    if let Some(lan) = state.lan() {
        lan.set_display_name(&name);
    }
    if state.has_hub() {
        let new_name = osshare::onboard::rename(&dir, &name)
            .await
            .map_err(|e| onboard_msg("set_device_name", e))?;
        tracing::info!("设备改名: {new_name}");
        if let Ok(hub) = state.hub() {
            // 直连改名：更新本机播报名并向当前直连对端广播 Identity（对端即时刷新，不依赖服务端轮询）。
            hub.osnet.engine.set_local_display(new_name.clone());
            hub.osnet.engine.announce_display();
        }
        let dto = circle_status_of(&state).await;
        let _ = handle.emit(crate::supervisor::EV_CIRCLE, &dto);
    }
    // LAN 直连面也即时公告（不依赖圈子/服务端；未入圈同样生效）。
    if let Some(lan) = state.lan() {
        lan.announce().await;
    }
    Ok(name)
}

/// 改设备显示名：PATCH intro-svc /v1/devices/me → 更新 config → 更新 Hub.cfg 内存值。
/// 不停 plane/osnet——改名是数据层变更，不触碰组网拓扑。对端下次 roster poll 自然拉到新名。
#[tauri::command]
pub async fn rename_device(
    state: State<'_, AppState>,
    handle: AppHandle,
    display_name: String,
) -> Result<CircleDto, String> {
    let _hub = state.hub()?;
    let name = display_name.trim().to_string();
    if name.is_empty() {
        return Err(NEED_DISPLAY_NAME.to_string());
    }
    let dir = state.dir();
    let new_name = osshare::onboard::rename(&dir, &name)
        .await
        .map_err(|e| onboard_msg("rename_device", e))?;
    // 更新 Hub.cfg 的内存值——Arc<Hub> 拿不到 &mut，但 Hub.cfg 是 Clone 的 SavedConfig；
    // 直接整体替换不安全（Arc 不可变）。改走 ControlEngine 的 local display_name：
    // control.rs 的 Hello 帧用 self.local.display_name，rename 后下一轮重连自然上报新名。
    // 内存里 CircleDto 的 displayName 从 config 读，config 已落盘——circle_status_of 自带新名。
    // 用 tracing 留痕：roster poll 到对端更新是异步的，这里只确认本端已改。
    tracing::info!("设备改名: {new_name}");
    let dto = circle_status_of(&state).await;
    // 发 circle:changed 让顶栏立即更新显示名
    let _ = handle.emit(crate::supervisor::EV_CIRCLE, &dto);
    Ok(dto)
}

/// 退出圈子：DELETE intro-svc /v1/devices/me（`onboard::leave` 成功即删 oschat.toml）→ 拆 plane + osnet。
/// 拆机走 `supervisor::teardown_plane_and_osnet`（与被踢路径共用同一拆解次序），它内部
/// 清 last_error + 撤常驻通知 + 发 `circle:changed`；本命令再取一次同形 DTO 回给前端就地更新顶栏。
/// **不**调 `supervisor::shutdown`（那置 shutting_down 永久关门，退圈后还要能重新入网）。
#[tauri::command]
pub async fn leave_circle(
    state: State<'_, AppState>,
    handle: AppHandle,
) -> Result<CircleDto, String> {
    // 先调 API 删服务端设备行——网络通的时候删，断网时留着也无害（对端 poll 不到就自然超时）
    let dir = state.dir();
    if let Err(e) = osshare::onboard::leave(&dir).await {
        let msg = onboard_msg("leave_circle", e);
        // API 失败仍然继续拆除本地——用户要退圈的意图明确，不能因为网络不通就拦住
        tracing::warn!("退圈 API 失败，继续拆除本地: {msg}");
    }
    supervisor::teardown_plane_and_osnet(&state, &handle).await;
    Ok(circle_status_of(&state).await)
}

/// 刷新匹配码（M4d I6：圈内任何一台存着码的设备都能刷）：`osshare::onboard::refresh_code`
/// （POST 当前码/refresh → 新码落盘）
/// → 回 `circle_status` 同形结果并泵 `circle:changed`，面板上那串码当场换新的。
/// 门在前的理由与 `lan_invite` 同一条：成员机点了才知道「这台设备没这个能力」，
/// 比转圈后弹一句 401 人话要便宜。
#[tauri::command]
pub async fn code_refresh(
    state: State<'_, AppState>,
    handle: AppHandle,
) -> Result<CircleDto, String> {
    let dir = state.dir();
    // 码从磁盘那份读，不看 Hub 的开机快照：`Hub.cfg` 在 Arc 里不可变，刷新过的码只在盘上。
    let loaded = supervisor::load_config(&dir).await;
    let boot = state.hub().ok().and_then(|h| h.cfg.current_code.clone());
    let code = code_now(&loaded, boot.as_ref());
    if let Some(msg) = code_refresh_guard(state.has_hub(), code.as_ref()) {
        return Err(msg.to_string());
    }
    osshare::onboard::refresh_code(&dir)
        .await
        .map(|_| ())
        .map_err(|e| onboard_msg("code_refresh", e))?;
    // 取值不落日志（spec §8 三档清单：匹配码只进界面文案）——这里只记「刷新成了」这件事。
    tracing::info!("匹配码已刷新");
    let dto = circle_status_of(&state).await;
    let _ = handle.emit(crate::supervisor::EV_CIRCLE, &dto);
    Ok(dto)
}

// —— M5：局域网面 9 条（纪律同上：出错只返回固定中文，载荷只走 dto）

/// LAN 面没起来 = 一句人话（降级态，槽为 None——见 state.rs 的 lan 字段注释）。
fn lan_of(state: &AppState) -> Result<Arc<LanService>, String> {
    state.lan().ok_or_else(|| LAN_NOT_READY.to_string())
}

/// 未读计数：LAN 收件与圈子收件同库同表，`inbox_unread_counts` 一份口径两家共用。
/// 库没开（启动竞态窗口）就当全 0——快照命令是读视图，不是错误源。
async fn unread(state: &AppState) -> Vec<(String, i64)> {
    match state.store() {
        Some(s) => s.inbox_unread_counts().await.unwrap_or_default(),
        None => Vec::new(),
    }
}

async fn lan_dtos(state: &AppState, devs: &[crate::lan::discovery::Device]) -> Vec<LanPeerDto> {
    let counts = unread(state).await;
    devs.iter().map(|d| lan_peer_dto(d, &counts)).collect()
}

/// 邀请门（表驱动，Step 1 有表）：未入圈与无匹配码是两种缺口——前者的出路是入圈，
/// 后者的出路是口头转告匹配码，合并成一句就等于给其中一半人指错路。
fn invite_guard(has_hub: bool, current_code: Option<&String>) -> Option<&'static str> {
    if !has_hub {
        return Some(NEED_CIRCLE_FIRST);
    }
    current_code.is_none().then_some(NO_LOCAL_CODE_INVITE)
}

/// 刷新匹配码的门，与 `invite_guard` 同形但两句不同的话：邀请那半句的出路是「等那台有码的设备把码告诉你」，
/// 刷新这半句得说清「本机没有这个按钮」。合并成一句就给其中一半人指错了路。
fn code_refresh_guard(has_hub: bool, current_code: Option<&String>) -> Option<&'static str> {
    if !has_hub {
        return Some(NEED_CIRCLE_CODE);
    }
    current_code.is_none().then_some(NO_LOCAL_CODE)
}

/// 匹配码的当下值（邀请帧与刷新门共用）：盘上那份优先，盘读不出来（缺/坏）才退回 Hub 的开机快照。
/// 盘优先是因为 `code_refresh` 只写盘——`Hub.cfg` 在 `Arc` 里不可变，
/// 本机刚刷新过时快照里那个已经是服务端作废的码，发出去对方必撞 404。
fn code_now(loaded: &LoadOutcome, boot: Option<&String>) -> Option<String> {
    match loaded {
        LoadOutcome::Ok(c) => c.current_code.clone(),
        _ => boot.cloned(),
    }
}

/// 手动扫描：await 到即收口完成，返回终态快照（scanning 位的清除归前端 promise）。
#[tauri::command]
pub async fn lan_scan(state: State<'_, AppState>) -> Result<Vec<LanPeerDto>, String> {
    let lan = lan_of(&state)?;
    let devs = lan.scan().await;
    Ok(lan_dtos(&state, &devs).await)
}

/// 不发包的快照读（外圈首帧与 Lagged 后的按需补真相）。
#[tauri::command]
pub async fn lan_peers(state: State<'_, AppState>) -> Result<Vec<LanPeerDto>, String> {
    let lan = lan_of(&state)?;
    Ok(lan_dtos(&state, &lan.snapshot()).await)
}

#[tauri::command]
pub async fn lan_interconnect(state: State<'_, AppState>, host: String) -> Result<LanPeerDto, String> {
    let lan = lan_of(&state)?;
    let d = lan.interconnect(&host)?;
    Ok(lan_peer_dto(&d, &unread(&state).await))
}

#[tauri::command]
pub async fn lan_unfriend(state: State<'_, AppState>, host: String) -> Result<(), String> {
    lan_of(&state)?.unfriend(&host);
    Ok(())
}

#[tauri::command]
pub async fn lan_send_text(
    state: State<'_, AppState>,
    host: String,
    body: String,
) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err(NEED_BODY.to_string());
    }
    lan_of(&state)?.send_text(&host, body).await
}

/// 直发文件：路径校验沿用 `send_file` 的既有纪律——只读用户给定文件，发送是读不是写，
/// 不做数据目录检查；文件不在就是「不存在或已被移动」，不另造。
/// M4f：补上 `content://` 那一支（M4e 只修了圈子面，局域网面漏了）。Android 的选择器回的就是
/// 这种串，`PathBuf::from(..).is_file()` 对它恒假，症状是同一发附件在圈子面发得出去、
/// 在直连面撞出一句「要发送的文件不存在或已被移动」的假话。暂存复用同一个 `stage_content_uri`：
/// 目录策略与回收判据都只有一份，这里不建第二套。
/// §25.4 ①：成功回包是**上线申报的那个名字**（暂存净化与去重改名都发生在拿名字之前），
/// 卡片拿它覆盖前端从路径推的占位名——否则安卓那一发显示的是 documentId 的百分号编码串。
#[tauri::command]
pub async fn lan_send_file(
    app: AppHandle,
    state: State<'_, AppState>,
    host: String,
    path: String,
) -> Result<String, String> {
    // 直连面不要求入圈：这里**不**取 hub。store 只用来凑暂存回收名单，缺席（未入圈 / 启动竞态）
    // 就跳过回收、照常暂存——否则「对方和我都在局域网、都没入圈」这一发会被误报成「没连上圈子」。
    let data_dir = state.dir();
    let src = if crate::platform::is_content_uri(&path) {
        let store = state.store();
        stage_content_uri(store.as_deref(), &app, &data_dir, &path)
            .await
            .ok_or_else(|| {
                // 归类与圈子面同一条：失败确实发生在「往自己的目录写」上，不新造 token。
                share_msg("stage_for_send", &ShareError::storage("content uri 未落盘"))
            })?
    } else {
        path
    };
    let p = PathBuf::from(&src);
    if !p.is_file() {
        return Err(NO_FILE_TO_SEND.to_string());
    }
    lan_of(&state)?.send_file(&host, p).await
}

/// 确认门的两个出口。accept 的收件行**不**从这里返回——它经 `inbox:new` 出界
/// （与圈子收件同一个事件、同一个 InboxDto，前端一条会话流收两面）。
#[tauri::command]
pub async fn lan_accept_pending(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lan_of(&state)?.decide_pending(&id, true)
}

#[tauri::command]
pub async fn lan_reject_pending(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lan_of(&state)?.decide_pending(&id, false)
}

/// 入圈邀请：门在前（未入圈/无码各回各的人话），帧内容取自 Hub 的 cfg。
/// `state.hub()?` 第二次读是竞态兜底（门与拨号之间用户可能恰好退圈）——那句 NET_NOT_READY 成立。
#[tauri::command]
pub async fn lan_invite(state: State<'_, AppState>, host: String) -> Result<(), String> {
    // 码走 `code_now` 而不是快照：在 app 里刷新过之后，快照那个已被服务端作废。
    let dir = state.dir();
    let loaded = supervisor::load_config(&dir).await;
    let boot = state.hub().ok().and_then(|h| h.cfg.current_code.clone());
    let code = code_now(&loaded, boot.as_ref());
    if let Some(msg) = invite_guard(state.has_hub(), code.as_ref()) {
        return Err(msg.to_string());
    }
    let hub = state.hub()?;
    let code = code.ok_or_else(|| NO_LOCAL_CODE_INVITE.to_string())?;
    lan_of(&state)?.invite(&host, hub.cfg.network_name.clone(), code).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 产品版本只有一个源：tauri.conf.json 的 `version`。CLI 打包与 Android 的 `tauri.properties`
    /// 都读它（tauri-cli 2.12.2 `mobile/android/mod.rs:1156` 那条 `if let Some(version)`——
    /// 缺这一格时 gradle 会静默落到 `"1.0"`），`PackageInfo::version` 也读它
    /// （tauri-codegen 2.7.2 `context.rs:255`）。crate 版本走 workspace 继承，
    /// 而 `osctl --version` 打印的正是 crate 版本：两条分开漂，用户读到的就是两个产品号。
    #[test]
    fn crate_version_matches_the_bundle_config() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("tauri.conf.json 得能解析");
        let bundle = conf["version"].as_str().expect("tauri.conf.json 必须有 version 那一格");
        assert_eq!(
            env!("CARGO_PKG_VERSION"),
            bundle,
            "crate 版本与 bundle 版本漂了：bundle 侧是 {bundle}"
        );
    }

    /// 裁决 E：已就绪时入网命令一律拒绝，且 copy 里必须给出「退进程 + osctl」这条路。
    /// 只说「不行」而不说怎么办，是 P4 三态收敛要避免的那类死胡同。
    #[test]
    fn onboarding_guard_only_rejects_when_live() {
        assert_eq!(onboarding_guard(true), Some(ALREADY_LIVE));
        assert_eq!(onboarding_guard(false), None);
        assert!(ALREADY_LIVE.contains("退出"), "拒绝必须带上出路：{ALREADY_LIVE}");
        assert!(ALREADY_LIVE.contains("osctl"), "出路要指明工具：{ALREADY_LIVE}");
        // 这句 copy 里不许出现任何内部术语或上游原文
        for bad in ["DataPlaneError", "oschat.toml", "reqwest", "no-overlay-route"] {
            assert!(!ALREADY_LIVE.contains(bad), "{ALREADY_LIVE}");
        }
    }

    /// 分页口径：默认 200、上限 200（spec §7 的「不引入虚拟列表」靠它兜住），
    /// 0 与超界都折回合法区间而不是原样传给 SQL——`LIMIT 0` 会让右栏变成空白且没有任何错误。
    #[test]
    fn page_limit_clamps_to_the_contracted_window() {
        assert_eq!(page(None), PAGE);
        assert_eq!(page(Some(50)), 50);
        assert_eq!(page(Some(0)), PAGE, "0 不是「一条不要」，是「没说」");
        assert_eq!(page(Some(100_000)), PAGE, "超界折回 200：一次拉十万条会直接把窗口卡死");
    }

    /// 裁决 H：另存目标不许落在自己的数据目录里（那里住着 oschat.toml 与 data.sqlite）。
    /// 用 `starts_with` 而不是字符串前缀匹配：`/tmp/os` 与 `/tmp/oschat` 是两回事。
    #[test]
    fn save_target_must_stay_out_of_the_data_dir() {
        let dir = Path::new("/tmp/oschat-data");
        assert!(!outside_data_dir(dir, Path::new("/tmp/oschat-data/oschat.toml")));
        assert!(!outside_data_dir(dir, Path::new("/tmp/oschat-data/nested/x.pdf")));
        assert!(outside_data_dir(dir, Path::new("/tmp/oschat-data-2/x.pdf")), "同前缀不同目录不能被误杀");
        assert!(outside_data_dir(dir, Path::new("/Users/me/Desktop/report.pdf")));
        // 词法比较的绕过路径：`..` 拼在数据目录前面，starts_with 判「目录外」，解析后却在目录内。
        assert!(
            !outside_data_dir(dir, Path::new("/tmp/../tmp/oschat-data/oschat.toml")),
            "词法 `..` 不许绕过裁决 H"
        );
        // 符号链接绕行同理：`escape` 是指向数据目录的软链，dest 词法在外、解析后在内。
        // 只在 unix 下建软链（Windows 没有 std 的 symlink 等价物，且 canonicalize 按构造堵住这一类）。
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let base = std::env::temp_dir().join(format!("oschat-h-guard-{}", std::process::id()));
            std::fs::remove_dir_all(&base).ok();
            std::fs::create_dir_all(&base).unwrap();
            let data = base.join("data");
            std::fs::create_dir_all(&data).unwrap();
            let escape = base.join("escape");
            symlink(&data, &escape).unwrap();
            assert!(
                !outside_data_dir(&data, &escape.join("oschat.toml")),
                "符号链接不许绕过裁决 H"
            );
            std::fs::remove_dir_all(&base).ok();
        }
        // `..` 挂在**还不存在**的目录后面（Fix round 2 的 PoC）：剥尾循环走到 `<base>/missing/..` 时
        // `file_name()` 给 None 而 break，那截前缀的 `canonicalize()` 又因 `missing` 不存在而 ENOENT 失败，
        // 于是 resolve_anchored 退化成词法结果；词法上 `missing` 这一列与数据目录对不上 → 判「外」→ 放行，
        // 而 save_to 自己的 `create_dir_all` 紧接着把 `missing` 建出来，内核在 open 时解析 `..`，
        // 写入就落在数据目录里的凭证文件上。这一步不需要竞态，也不需要本机写权限。
        {
            let base = std::env::temp_dir().join(format!("oschat-h-dotdot-{}", std::process::id()));
            std::fs::remove_dir_all(&base).ok();
            std::fs::create_dir_all(&base).unwrap();
            let data = base.join("data");
            std::fs::create_dir_all(&data).unwrap();
            // `missing` 故意不建——它正是由 save_to 的 create_dir_all 建出来的那一级。
            let dest = base.join("missing").join("..").join("data").join("oschat.toml");
            assert!(
                !outside_data_dir(&data, &dest),
                "`..` 拼在尚不存在的目录后面不许绕过裁决 H"
            );
            std::fs::remove_dir_all(&base).ok();
        }
    }

    /// 「另存」的源只认库里的 `blob_path`，而且此刻必须真的存在。
    /// 文本行、以及 blob 已被 7 天清理抹掉的行，给同一句 copy——用户能做的动作一模一样。
    #[test]
    fn blob_source_requires_an_existing_file() {
        let mut r = InboxRow {
            id: "b0".into(), kind: "file".into(), from_hostname: "dev-2".into(),
            from_display: "Studio".into(), meta_json: "{}".into(), blob_path: None,
            size: 1, received_at: 0, read: false, deleted: false,
        };
        assert_eq!(blob_source(&r).unwrap_err(), NO_FILE_TO_SAVE);
        r.blob_path = Some("/definitely/not/here.pdf".into());
        assert_eq!(blob_source(&r).unwrap_err(), NO_FILE_TO_SAVE);
        let here = std::env::temp_dir().join(format!("oschat-save-{}", std::process::id()));
        std::fs::write(&here, b"x").unwrap();
        r.blob_path = Some(here.to_string_lossy().to_string());
        assert_eq!(blob_source(&r).unwrap(), here);
        std::fs::remove_file(&here).ok();
    }

    /// F-4 接线钉：LanService 起不来的降级人话必须经 AppState 进 `circle_status` 的
    /// `lanError` 字段（spec §9）——launch 的 Err 分支写槽，circle_status_of 是唯一的读路径，
    /// 事件 `circle:changed` 与命令返回体因此同形。未写槽时恒 None（局域网正常）。
    #[tokio::test]
    async fn lan_error_flows_into_circle_status() {
        let d = std::env::temp_dir().join(format!("oschat-f4-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        let s = AppState::new(d.clone());
        assert_eq!(circle_status_of(&s).await.lan_error, None, "没降级就是 None");
        s.set_lan_error(Some(LAN_NOT_READY.to_string()));
        let dto = circle_status_of(&s).await;
        assert_eq!(dto.lan_error.as_deref(), Some(LAN_NOT_READY), "降级人话进圈状态");
        let j = serde_json::to_string(&dto).unwrap();
        assert!(j.contains("\"lanError\":"), "{j}");
        std::fs::remove_dir_all(&d).ok();
    }

    /// M5 T7 邀请门（表驱动，照 onboarding_guard 的钉法）：
    /// 未入圈=「先加入」另一句（NEED_CIRCLE_FIRST），入圈但无匹配码=NO_LOCAL_CODE_INVITE，都有=放行。
    #[test]
    fn invite_guard_table() {
        assert_eq!(invite_guard(false, Some(&"123456".to_string())), Some(NEED_CIRCLE_FIRST));
        assert_eq!(invite_guard(false, None), Some(NEED_CIRCLE_FIRST), "未入圈先看未入圈——两种缺口的出路不同");
        assert_eq!(invite_guard(true, None), Some(NO_LOCAL_CODE_INVITE));
        assert_eq!(invite_guard(true, Some(&"123456".to_string())), None);
        // 三句 copy 都不许带内部术语；NO_LOCAL_CODE_INVITE 必须给出出路（口头告知匹配码）
        for copy in [NEED_CIRCLE_FIRST, NO_LOCAL_CODE_INVITE] {
            for bad in ["intro", "token", "secret", "oschat.toml", "reqwest"] {
                assert!(!copy.to_lowercase().contains(bad), "{copy}");
            }
        }
        assert!(NO_LOCAL_CODE_INVITE.contains("匹配码"), "拒绝要带上出路：{NO_LOCAL_CODE_INVITE}");
        // M4d（I6）：服务端已不再按「是不是圈主」放行，缺口只是本机盘上没存匹配码。
        // 理由说成身份就是假话——被踢掉圈主之后，任何拿着码的设备都能邀。
        assert!(
            !NO_LOCAL_CODE_INVITE.contains("只有圈主"),
            "邀请门的理由是「本机没码」不是「身份不够」：{NO_LOCAL_CODE_INVITE}"
        );
    }

    /// M3b 刷新匹配码的门（照 invite_guard 的钉法）：两种缺口的出路不同——
    /// 未入圈要先去创建/加入，入圈但无码的是成员机，出路在另一台存着码的设备上。
    #[test]
    fn code_refresh_guard_splits_no_circle_from_no_local_code() {
        assert_eq!(code_refresh_guard(false, Some(&"123456".to_string())), Some(NEED_CIRCLE_CODE));
        assert_eq!(
            code_refresh_guard(false, None),
            Some(NEED_CIRCLE_CODE),
            "未入圈优先——它连本机是不是成员都还没定，谈不上圈主"
        );
        assert_eq!(code_refresh_guard(true, None), Some(NO_LOCAL_CODE));
        assert_eq!(code_refresh_guard(true, Some(&"123456".to_string())), None);
        for copy in [NEED_CIRCLE_CODE, NO_LOCAL_CODE] {
            for bad in ["intro", "token", "secret", "oschat.toml", "reqwest", "current_code"] {
                assert!(!copy.to_lowercase().contains(bad), "{copy}");
            }
        }
        // 拒绝必须给成员机一条出路，且那句出路指向另一台设备而不是本机的某个按钮。
        assert!(
            NO_LOCAL_CODE.contains("那台设备"),
            "拒绝要带上出路，且出路在别的设备上：{NO_LOCAL_CODE}"
        );
        // M4d（I6）：刷新门只看手里有没有码——服务端已经不再按 owner 身份放行
        // （`member_for_code`），所以理由不能写成「你不是圈主所以刷不了」。
        // 出路仍然指向创建圈子的那台设备：实践上只有它把码落在了盘上。
        assert!(
            !NO_LOCAL_CODE.contains("不是圈主"),
            "刷新门的理由是「本机没码」不是「身份不够」：{NO_LOCAL_CODE}"
        );
        assert!(NEED_CIRCLE_CODE.contains("创建"), "未入圈的出路是创建或加入：{NEED_CIRCLE_CODE}");
    }

    /// 邀请帧里那个码取哪一份：盘优先。理由是新长出来的入口 `code_refresh` 只写盘
    /// （`Hub.cfg` 在 `Arc` 里改不动），照开机快照发出去的会是服务端已经作废的码。
    /// 只有盘读不出来（缺/坏）才退回快照——退回而不是报错，因为邀请面本来就跑得起来。
    #[test]
    fn code_now_prefers_the_disk_copy_and_falls_back_only_when_disk_is_unreadable() {
        fn cfg_with(code: Option<&str>) -> LoadOutcome {
            LoadOutcome::Ok(osshare::config::SavedConfig {
                network_name: "oschat-abcd1234".into(),
                secret: "S".into(),
                hostname: "dev-1".into(),
                virtual_ipv4: "10.77.0.2".into(),
                display_name: "MBA".into(),
                platform: "macos".into(),
                device_token: "T".into(),
                intro_url: "https://intro.example".into(),
                bootstrap_peers: vec![],
                current_code: code.map(str::to_string),
                revoked: false,
            })
        }
        let boot = Some("111111".to_string());
        assert_eq!(
            code_now(&cfg_with(Some("654321")), boot.as_ref()),
            Some("654321".to_string()),
            "刷新过的码在盘上，快照那个已经作废"
        );
        assert_eq!(
            code_now(&cfg_with(None), boot.as_ref()),
            None,
            "盘上没码就别拿快照顶上——成员机发邀请本该被门拦下，而不是带着旧码拨出去"
        );
        assert_eq!(code_now(&LoadOutcome::Missing, boot.as_ref()), Some("111111".to_string()));
        assert_eq!(code_now(&LoadOutcome::Broken, None), None);
    }

    /// 直连面不要求入圈：`lan_send_file` 曾经一进门就 `state.hub()?`，于是「两边都在局域网、
    /// 都没入圈」这一发文件会在拨号之前被误报成「还没有连上圈子」（文本那一路没有这道门，所以只有文件坏）。
    /// 静态判形状：函数体里不许再出现 `state.hub()`，且暂存走可选 store（缺席就跳过回收）。
    /// 这是「不在」类缺陷，肉眼门与真机回归都容易漏，所以钉在源码上。
    #[test]
    fn lan_send_file_does_not_require_a_circle_hub() {
        let src = include_str!("commands.rs");
        let start = src.find("pub async fn lan_send_file").expect("找不到 lan_send_file");
        let tail = &src[start..];
        let end = tail
            .find("/// 确认门的两个出口")
            .expect("找不到 lan_send_file 的结束锚点（确认门注释）");
        let body = &tail[..end];
        assert!(
            !body.contains("state.hub()"),
            "lan_send_file 又挂回了圈子 hub——未入圈的局域网文件发送会被误报成「没连上圈子」"
        );
        assert!(
            body.contains("state.store()"),
            "lan_send_file 应当用可选 store 暂存（缺席即跳过回收），而不是要求圈子 hub"
        );
    }
}
