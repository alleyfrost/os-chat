//! LAN 直连：绕圈子的唯一不可信入口，一切入站先过确认门（spec §5.2）。
//!
//! 连接序列 hello → msg(+字节体) → ack（终结回答）。发送侧的固定文案一一对应失败面
//! （不可达 / 拒绝或超时 / 对方拒收的理由 / 协议谈不拢 / 本地前置校验不过）。拒收理由走 ack 帧
//! 的 `why` 类别（U145）：线上跑的是**类别**，人话由本机文案表生成——收件侧不把原始 io 错误
//! 发出去，发送侧也不把对端递来的任何文字显示出来。
//! 服务端确认窗用 one-shot `tokio::time::timeout`——没有周期定时器，
//! 每条连接的寿命由帧与决策推动。

use std::collections::HashMap;
use std::io::Write as _; // std File 的 write_all（tokio 流走 AsyncWriteExt，两颗 trait 不同路）
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use osshare::store::{now_ms, InboxRow, Store};
use osshare_proto::{KnownShareItem, ShareItem};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, oneshot};
use tokio::time::timeout;

use super::proto::{self, AckWhy, LanFrame, PROTO_V1};
use super::{InviteMeta, LanEvent, PendingMeta};
use crate::state::lock;

// —— 固定文案（命令侧原样透传；原始 io 错误只进 tracing，绝不上界面）
pub const DIRECT_UNREACHABLE: &str =
    "对方设备当前不可达（离线或局域网端口被拦），请让对方保持程序打开后重试";
pub const DIRECT_DECLINED: &str = "对方拒绝接收，或在确认等待里超时";
/// U145：拒收理由三档，各自对应发送侧**下一步不同的动作**——重发 / 让对方腾磁盘 / 重试连接。
/// 「对方点了拒绝」与「对方没来得及点」合并在 `DIRECT_DECLINED` 里，是确认门要留给收件人的隐私。
pub const DIRECT_CORRUPT: &str = "文件在传输途中损坏，对方已拒收——请重新发送";
pub const DIRECT_STORAGE: &str = "对方本机存不下这个文件（磁盘已满或目录没有权限），未接收";
pub const DIRECT_INTERRUPTED: &str = "传输中断，对方没有收全，未接收——请重试";
pub const DIRECT_PROTO: &str = "对方程序版本过旧，谈不拢局域网直连协议";
pub const DIRECT_BAD_ID: &str = "消息标识不合法，未能发送";
pub const DIRECT_NO_FILE: &str = "源文件读不到（已被删除或没有权限），请重新选择后再试";
/// F-8：超帧文本（编码后 ≥64KiB，u16 长度前缀装不下）在本地写帧就被拒。
/// 这不能算「对方不可达」——连接还活着，是我们的内容发不出去（spec §5.2 四类固定文案之外补这一面）。
pub const DIRECT_TOO_LONG: &str = "消息过长，发不出去——请缩短内容或改发文件";

/// 文件字节体上限 2GiB：size 在帧里是 i64，不设限累加/换算会溢出（计划 Task 5 钉）。
const MAX_BODY: i64 = 2 * 1024 * 1024 * 1024;
/// 控制帧读上限：握手/帧不到就断，恶意连接占不了坑。
const FRAME_IO: Duration = Duration::from_secs(10);
/// 字节体 idle：64KiB 一块，300ms 读不到一块即死流。
const BODY_IDLE: Duration = Duration::from_millis(300);
const CHUNK: usize = 64 * 1024;
/// 拨号超时。
const DIAL: Duration = Duration::from_secs(5);

pub struct DirectServer {
    store: Arc<Store>,
    tx: broadcast::Sender<LanEvent>,
    /// id → 决策通道。内存表，App 重启即失效，tmp 由既有 prune 清理（spec §5.2 尾注）。
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    confirm: Duration,
}

impl DirectServer {
    /// 绑定直连口并起 accept 环。返回的 u16 是实际端口（`:0` 场景下由 pong 播报给对端）。
    /// 身份不存这里：出站帧的 ident 由命令侧作参数传入，入站连接根本不需要本机身份。
    pub async fn start(
        store: Arc<Store>,
        tx: broadcast::Sender<LanEvent>,
        bind: SocketAddr,
        confirm: Duration,
    ) -> Result<(Arc<Self>, u16), String> {
        let l = TcpListener::bind(bind).await.map_err(|e| e.to_string())?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        let srv = Arc::new(Self { store, tx, pending: Mutex::new(HashMap::new()), confirm });
        // accept 环持自己的 Arc：每连接 clone；调用方拿到的 srv 与它是同一条生命的两个把手
        let loop_srv = srv.clone();
        tokio::spawn(async move {
            loop {
                match l.accept().await {
                    Ok((stream, _peer)) => {
                        let s = loop_srv.clone();
                        tokio::spawn(handle(s, stream));
                    }
                    // accept 失败多半是 fd 耗尽级别的系统压力：留痕后继续，一条连接进不来不等于面没了
                    Err(e) => tracing::warn!("局域网直连 accept 失败: {e}"),
                }
            }
        });
        Ok((srv, port))
    }

    /// UI 弹窗的出口：true → 处理任务完成入库并广播 InboxRow；false → 清 tmp 回拒。
    /// 返回 false = 这条 pending 已经不在了（超时/被清理）——命令侧映射「已经不在了」文案。
    pub fn decide(&self, id: &str, accept: bool) -> bool {
        lock(&self.pending)
            .remove(id)
            .and_then(|s| s.send(accept).ok())
            .is_some()
    }

    // —— 客户端三式（测试按 `DirectServer::send_text` 路径调，故挂在同名 impl 上）

    pub async fn send_text(
        ip: &str,
        tcp: u16,
        ident: (String, String),
        id: String,
        body: String,
        ack_to: Duration,
    ) -> Result<(), String> {
        Store::check_id(&id).map_err(|_| DIRECT_BAD_ID.to_string())?;
        let msg =
            LanFrame::Msg { v: PROTO_V1, id, kind: "text".into(), body: Some(body), name: None, size: 0, sha256: None };
        client_send(ip, tcp, ident, msg, None, ack_to).await
    }

    pub async fn send_file(
        ip: &str,
        tcp: u16,
        ident: (String, String),
        id: String,
        path: PathBuf,
        name: String,
        ack_to: Duration,
    ) -> Result<(), String> {
        Store::check_id(&id).map_err(|_| DIRECT_BAD_ID.to_string())?;
        // U141：入队即哈希——size 与 sha 来自同一次流式读（口径同覆盖层 `Job::file`），
        // 声明先于字节到达，收件方才有「比对」这回事。整读一遍的代价记在验收台账。
        let (len, sha256) = osshare::hash_file(&path).await.map_err(|_| DIRECT_NO_FILE.to_string())?;
        let size = len as i64;
        if size <= 0 || size > MAX_BODY {
            return Err(DIRECT_NO_FILE.to_string());
        }
        let msg = LanFrame::Msg {
            v: PROTO_V1,
            id,
            kind: "file".into(),
            body: None,
            name: Some(name),
            size,
            sha256: Some(sha256),
        };
        client_send(ip, tcp, ident, msg, Some(path), ack_to).await
    }

    /// 入圈邀请（T6 的 lan_invite 走这条）：ack 只代表「送达、弹窗已弹」，对方点没点不回传（spec §5.4）。
    pub async fn send_invite(
        ip: &str,
        tcp: u16,
        ident: (String, String),
        network_name: String,
        code: String,
        ack_to: Duration,
    ) -> Result<(), String> {
        let msg = LanFrame::Invite {
            v: PROTO_V1,
            host: ident.0.clone(),
            disp: ident.1.clone(),
            network_name,
            code,
        };
        client_send(ip, tcp, ident, msg, None, ack_to).await
    }
}

fn ack(id: &str, ok: bool) -> LanFrame {
    LanFrame::Ack { v: PROTO_V1, id: id.to_string(), ok, why: None }
}

/// 拒收 ack：入站校验的每条失败路径都走这一个出口。
/// `why=None` 用于「原因落在对面那个人身上或根本无法归因」那一档——发送侧退回合并文案。
async fn reject<W: AsyncWrite + Unpin>(w: &mut W, id: &str) {
    reject_with(w, id, None).await;
}

/// U145：带理由的拒收出口。线上只走 `AckWhy` 封闭枚举，绝不把本机的 io 错误原文发出去。
async fn reject_with<W: AsyncWrite + Unpin>(w: &mut W, id: &str, why: Option<AckWhy>) {
    let frame = LanFrame::Ack { v: PROTO_V1, id: id.to_string(), ok: false, why };
    let _ = timeout(FRAME_IO, proto::write_frame(w, &frame)).await;
}

/// 一条入站连接的完整寿命。任何错误 debug 留痕后 return（连接随 split  halves drop 关闭）。
async fn handle(srv: Arc<DirectServer>, stream: TcpStream) {
    let (mut r, mut w) = stream.into_split();
    // 1. hello 必须是首帧；不符就一枚全假 ack 送走（发送侧把「读不到 ack 帧」归到协议不拢）
    let hello = match timeout(FRAME_IO, proto::read_frame(&mut r)).await {
        Ok(Ok(Some(LanFrame::Hello { v, host, disp, chost: _ }))) if v == PROTO_V1 && !host.is_empty() => {
            (host, disp)
        }
        _ => {
            let _ = timeout(FRAME_IO, proto::write_frame(&mut w, &ack("", false))).await;
            return;
        }
    };
    // 2. 第二帧：msg（进确认门）或 invite（转发弹窗即止）
    let frame = match timeout(FRAME_IO, proto::read_frame(&mut r)).await {
        Ok(Ok(Some(f))) => f,
        _ => return,
    };
    match frame {
        LanFrame::Invite { v, network_name, code, .. } => {
            if v != PROTO_V1 || network_name.is_empty() || code.is_empty() {
                return;
            }
            // 身份以 Hello 申报为准：Invite 帧里重复的 host/disp 不是权威源（防两帧不一致）
            let (host, disp) = hello;
            let _ = srv.tx.send(LanEvent::Invite(InviteMeta { host, disp, network_name, code }));
            let _ = timeout(FRAME_IO, proto::write_frame(&mut w, &ack("", true))).await;
        }
        LanFrame::Msg { v, id, kind, body, name, size, sha256 } if v == PROTO_V1 => {
            ingest(&srv, &mut r, &mut w, hello, id, kind, body, name, size, sha256).await;
        }
        _ => {}
    }
}

/// 确认门全流程：校验 → 字节体落 tmp → 比对声明摘要 → Pending 事件 → 等决策 → 入库或清理 → ack。
#[allow(clippy::too_many_arguments)]
async fn ingest<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    srv: &DirectServer,
    r: &mut R,
    w: &mut W,
    (host, disp): (String, String),
    id: String,
    kind: String,
    body: Option<String>,
    name: Option<String>,
    size: i64,
    declared: Option<String>,
) {
    let is_file = kind == "file";
    if kind != "text" && !is_file {
        reject(w, &id).await;
        return;
    }
    // text 必须有 body；file 的 body 字段恒 None（字节走裸流），不许被误拒
    let text_body = if is_file {
        String::new()
    } else {
        match body {
            Some(b) => b,
            None => {
                reject(w, &id).await;
                return;
            }
        }
    };
    if is_file && (size <= 0 || size > MAX_BODY) {
        reject(w, &id).await;
        return;
    }
    // id 消毒单点在 Store::check_id（裁决 1）：非法 id 到不了 new_tmp/blob_path 的拼路径
    if Store::check_id(&id).is_err() {
        reject(w, &id).await;
        return;
    }

    // 文件字节先落 tmp（spec §5.2 顺序 1）：60s 确认窗里用户没点之前，字节必须有归宿，
    // 但不能进收件箱语义——tmp 治理沿用 Store 既有 prune。
    let mut tmp: Option<PathBuf> = None;
    let mut sha_hex = String::new();
    if is_file {
        let p = match srv.store.new_tmp(&id) {
            Ok(p) => p,
            Err(_) => {
                reject_with(w, &id, Some(AckWhy::Storage)).await;
                return;
            }
        };
        let mut f = match std::fs::File::options().write(true).open(&p) {
            Ok(f) => f,
            Err(_) => {
                let _ = std::fs::remove_file(&p);
                reject_with(w, &id, Some(AckWhy::Storage)).await;
                return;
            }
        };
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; CHUNK];
        let mut written: i64 = 0;
        // 两半分别归因（U145）：读侧断流是「这条连接没了」，写侧失败是「这台机器存不下」——
        // 合成一个 bool 就只能对发送侧说一句含混的话，而那句话会让人去做错事。
        let mut why: Option<AckWhy> = None;
        while written < size {
            let want = std::cmp::min(CHUNK as i64, size - written) as usize;
            match timeout(BODY_IDLE, r.read(&mut buf[..want])).await {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => {
                    why = Some(AckWhy::Interrupted);
                    break;
                }
                Ok(Ok(n)) => {
                    if f.write_all(&buf[..n]).is_err() {
                        why = Some(AckWhy::Storage);
                        break;
                    }
                    hasher.update(&buf[..n]);
                    written += n as i64;
                }
            }
        }
        // 任何 break 都必然留下 written < size（增量只在写成功之后发生），所以这一格同时兜住
        // 两半：why 有值即归因，没值（读不满却从没报错）也只能是断流。
        if written != size {
            drop(f);
            let _ = std::fs::remove_file(&p);
            reject_with(w, &id, Some(why.unwrap_or(AckWhy::Interrupted))).await;
            return;
        }
        sha_hex = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        tmp = Some(p);
        // U141：比对声明摘要，位置在弹窗**之前**——坏字节不该先占用用户 60 秒的注意力再被拒。
        // 严格相等、不做大小写归一（与覆盖层 server.rs 的 `got != want_sha` 同一口径；两侧都出自
        // 同一套 hex 生成）。`declared` 为 None = 旧对端没声明 → 原样放行，存自证摘要。
        if let Some(want) = declared.as_deref() {
            if want != sha_hex {
                tracing::debug!("局域网直连声明摘要不符，拒收");
                let p = tmp.take().expect("刚置过 tmp");
                let _ = std::fs::remove_file(p);
                reject_with(w, &id, Some(AckWhy::Corrupt)).await;
                return;
            }
        }
    }

    // 确认门：oneshot 送达处理任务；超时壳自清（之后的 decide 无主返回 false）
    let (tx_d, mut rx_d) = oneshot::channel();
    lock(&srv.pending).insert(id.clone(), tx_d);
    let _ = srv.tx.send(LanEvent::Pending(PendingMeta {
        id: id.clone(),
        host: host.clone(),
        disp: disp.clone(),
        kind: kind.clone(),
        name: name.clone(),
        size,
    }));
    let accept = matches!(timeout(srv.confirm, &mut rx_d).await, Ok(Ok(true)));
    if !accept {
        lock(&srv.pending).remove(&id);
        if let Some(p) = tmp {
            let _ = std::fs::remove_file(p);
        }
        // 理由刻意留 `None`：用户点拒与确认窗超时合并成一句发送侧文案——
        // 对面那个人不该知道自己「被知道了没理」（U145 裁决，spec §5.2 的隐私半）。
        reject(w, &id).await;
        return;
    }

    // 入库：文本进 meta，文件 tmp→rename blobs（先 tmp 后 rename = spec §5.1 原子序）
    let meta_json = if is_file {
        let nm = name.clone().unwrap_or_else(|| "unnamed".into());
        ShareItem::Known(KnownShareItem::File { name: nm, size: size as u64, sha256: sha_hex })
    } else {
        ShareItem::Known(KnownShareItem::Text { body: text_body })
    };
    let meta_json = serde_json::to_string(&meta_json).expect("ShareItem 恒可序列化");
    // 入库这一段的失败全是 U145 的 `Storage`：用户已经点了收，剩下的每条腿都是「本机写不下去」，
    // 说成「对方拒绝接收」会让发送侧去求一个刚刚同意了的人。
    let blob = if is_file {
        let p = tmp.expect("is_file 路径里 tmp 必已置");
        let blob = match srv.store.blob_path(&id, name.as_deref().unwrap_or("unnamed")) {
            Ok(b) => b,
            Err(_) => {
                let _ = std::fs::remove_file(&p);
                reject_with(w, &id, Some(AckWhy::Storage)).await;
                return;
            }
        };
        if let Some(par) = blob.parent() {
            let _ = std::fs::create_dir_all(par);
        }
        // U140：rename 两侧各一步 fsync——行是 fsync 过的（SQLite WAL + 默认 FULL），块不补
        // 就会留下「行在、块没了」。源数据没落成就按既有失败路径退出：此刻还没改名、也没入库。
        if osshare::durability::sync_file(&p).is_err() {
            let _ = std::fs::remove_file(&p);
            reject_with(w, &id, Some(AckWhy::Storage)).await;
            return;
        }
        if std::fs::rename(&p, &blob).is_err() {
            let _ = std::fs::remove_file(&p);
            reject_with(w, &id, Some(AckWhy::Storage)).await;
            return;
        }
        // 目录项那一腿**不回滚**：局域网臂没有覆盖层那道 `inbox_has` 前置短路，同名重发时
        // 这个路径正是现行行指向的文件，删掉等于毁掉对方已经收到的一条消息。所以这里只把
        // 这一条判失败、字节留着：要么它本来就是现行行的文件（不是孤儿），要么留下一个
        // 「块在、行不在」的孤儿——仓里还没有 blob↔行的对账出口，这一格记在验收台账 §14.6。
        if osshare::durability::sync_dir_of(&blob).is_err() {
            reject_with(w, &id, Some(AckWhy::Storage)).await;
            return;
        }
        Some(blob.to_string_lossy().into_owned())
    } else {
        None
    };
    let row = InboxRow {
        id: id.clone(),
        kind,
        from_hostname: host,
        from_display: disp,
        meta_json,
        blob_path: blob,
        size,
        received_at: now_ms(),
        read: false,
        deleted: false,
    };
    match srv.store.inbox_insert(&row).await {
        // Ok(false) = 重复 id（对端重发同一行）：行已在收件箱，算接受，但不推第二条事件。
        // F-9：重发的文件已 rename 进 blobs 却没被入库认领——孤儿即刻清；
        // 唯一例外是同名重发（rename 覆写的正是现行行指向的路径，删了=毁掉原消息的文件）。
        // 清必须在写 ack **之前**：ack 一出口发送侧就落地，测试/调用方不许看见没扫完的现场。
        Ok(inserted) => {
            if !inserted {
                if let Some(new_blob) = &row.blob_path {
                    let shared_with_live = srv
                        .store
                        .inbox_get(&row.id)
                        .await
                        .ok()
                        .flatten()
                        .and_then(|old| old.blob_path)
                        .is_some_and(|old_p| old_p == *new_blob);
                    if !shared_with_live {
                        let _ = std::fs::remove_file(new_blob);
                    }
                }
            }
            let _ = timeout(FRAME_IO, proto::write_frame(w, &ack(&id, true))).await;
            if inserted {
                let _ = srv.tx.send(LanEvent::InboxRow(row));
            }
        }
        Err(e) => {
            tracing::debug!("局域网直连入库失败: {e:?}");
            if let Some(b) = &row.blob_path {
                let _ = std::fs::remove_file(b);
            }
            reject_with(w, &id, Some(AckWhy::Storage)).await;
        }
    }
}

/// 客户端公共骨架：dial → hello → msg(+裸字节体) → 读 ack。错误只落在上面的固定文案表里。
async fn client_send(
    ip: &str,
    tcp: u16,
    ident: (String, String),
    msg: LanFrame,
    body_path: Option<PathBuf>,
    ack_to: Duration,
) -> Result<(), String> {
    let stream = match timeout(DIAL, TcpStream::connect(format!("{ip}:{tcp}"))).await {
        Ok(Ok(s)) => s,
        Ok(Err(_)) | Err(_) => return Err(DIRECT_UNREACHABLE.to_string()),
    };
    let (mut r, mut w) = stream.into_split();
    let (host, disp) = ident;
    let hello = LanFrame::Hello { v: PROTO_V1, host, disp, chost: None };
    for f in [hello, msg] {
        let wr = timeout(FRAME_IO, proto::write_frame(&mut w, &f)).await;
        match wr {
            Ok(Ok(())) => {}
            // F-8：本地前置校验不过（InvalidInput=超帧）≠ 网络死了——归专属文案。
            // 上游原文（e.to_string()）只进 tracing，绝不上界面。
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::InvalidInput => {
                tracing::debug!("局域网直连帧被本地拒发: {e}");
                return Err(DIRECT_TOO_LONG.to_string());
            }
            other => {
                tracing::debug!("局域网直连写帧未成: {other:?}");
                return Err(DIRECT_UNREACHABLE.to_string());
            }
        }
    }
    if let Some(p) = body_path {
        let wr = timeout(
            FRAME_IO,
            async {
                let mut f = tokio::fs::File::open(&p).await.map_err(|_| ())?;
                let mut buf = vec![0u8; CHUNK];
                loop {
                    let n = f.read(&mut buf).await.map_err(|_| ())?;
                    if n == 0 {
                        break;
                    }
                    w.write_all(&buf[..n]).await.map_err(|_| ())?;
                }
                w.flush().await.map_err(|_| ())
            },
        )
        .await;
        if !matches!(wr, Ok(Ok(()))) {
            return Err(DIRECT_UNREACHABLE.to_string());
        }
    }
    match timeout(ack_to, proto::read_frame(&mut r)).await {
        // ack 窗（默认 75s）到顶还没终结回答 = 对端确认流失效/连接已死——与拒绝同面文案
        Err(_) => Err(DIRECT_DECLINED.to_string()),
        Ok(Err(_)) => Err(DIRECT_PROTO.to_string()),
        Ok(Ok(None)) => Err(DIRECT_PROTO.to_string()),
        Ok(Ok(Some(LanFrame::Ack { ok: true, .. }))) => Ok(()),
        // U145：对端只给类别，人话在这张表里生成——对面写什么都进不了本机的界面。
        // `why=None`（含旧对端根本没这一格）退回合并文案，与本改动之前的字节逐字同形。
        Ok(Ok(Some(LanFrame::Ack { ok: false, why, .. }))) => Err(match why {
            Some(AckWhy::Corrupt) => DIRECT_CORRUPT,
            Some(AckWhy::Storage) => DIRECT_STORAGE,
            Some(AckWhy::Interrupted) => DIRECT_INTERRUPTED,
            None => DIRECT_DECLINED,
        }
        .to_string()),
        Ok(Ok(Some(_))) => Err(DIRECT_PROTO.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::DirectServer;
    use super::{client_send, LanFrame, PROTO_V1};
    use crate::lan::{LanEvent, PendingMeta};
    use osshare::store::{InboxRow, Opened, Store};
    use osshare_proto::{KnownShareItem, ShareItem};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::net::TcpStream;
    use tokio::sync::broadcast;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("os-lan-direct-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    async fn recv_pending(rx: &mut broadcast::Receiver<LanEvent>) -> PendingMeta {
        loop {
            match rx.recv().await.expect("事件流不该断") {
                LanEvent::Pending(p) => return p,
                other => {
                    // Device/Invite 可能交错（同一条通道），只挑 Pending
                    let _ = other;
                }
            }
        }
    }

    async fn recv_inbox(rx: &mut broadcast::Receiver<LanEvent>) -> InboxRow {
        loop {
            if let LanEvent::InboxRow(row) = rx.recv().await.expect("事件流不该断") {
                return row;
            }
        }
    }

    fn sha_hex(bytes: &[u8]) -> String {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(bytes);
        h.finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[tokio::test]
    async fn direct_text_accept_lands_inbox_and_reject_cleans() {
        let d = tmp_dir("text");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, mut rx) = broadcast::channel(16);
        let (srv, port) = DirectServer::start(
            store.clone(),
            tx.clone(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        // —— 接受路径：pending 弹出 → decide(true) → 发送侧 Ok → InboxRow 落事件 + 落库
        let send = tokio::spawn({
            let id = ("cli".into(), "C".into());
            async move {
                DirectServer::send_text(
                    "127.0.0.1",
                    port,
                    id,
                    "t1".into(),
                    "hello lan".into(),
                    Duration::from_secs(10),
                )
                .await
            }
        });
        let pend = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert_eq!(pend.id, "t1");
        assert_eq!(pend.host, "cli", "弹窗要认识发件人");
        assert_eq!(pend.kind, "text");
        assert!(srv.decide("t1", true), "在场的 pending 必须决策成功");
        send.await.unwrap().unwrap();
        let row = tokio::time::timeout(Duration::from_secs(2), recv_inbox(&mut rx))
            .await
            .unwrap();
        assert_eq!(row.from_hostname, "cli");
        let meta: ShareItem = serde_json::from_str(&row.meta_json).unwrap();
        assert!(matches!(&meta, ShareItem::Known(KnownShareItem::Text { body }) if body == "hello lan"));
        assert!(store.inbox_get("t1").await.unwrap().is_some());

        // —— 拒绝路径：decide(false) → 发送侧 Err(拒绝文案)，行不落库
        let send2 = tokio::spawn({
            let id = ("cli2".into(), "C2".into());
            async move {
                DirectServer::send_text(
                    "127.0.0.1",
                    port,
                    id,
                    "t2".into(),
                    "nope".into(),
                    Duration::from_secs(10),
                )
                .await
            }
        });
        let _ = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert!(srv.decide("t2", false));
        assert_eq!(send2.await.unwrap().unwrap_err(), super::DIRECT_DECLINED);
        assert!(store.inbox_get("t2").await.unwrap().is_none());

        // —— 非法 id（含 '/'）：不出门就 Err，固定人话
        let e = DirectServer::send_text(
            "127.0.0.1",
            port,
            ("x".into(), "X".into()),
            "a/b".into(),
            "z".into(),
            Duration::from_millis(500),
        )
        .await
        .unwrap_err();
        assert_eq!(e, super::DIRECT_BAD_ID);

        // —— 无主 decide：超时窗内没这条 pending → false（命令侧映射「已经不在了」文案）
        assert!(!srv.decide("ghost-id", true));
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn direct_file_roundtrip_bytes_and_sha() {
        let d = tmp_dir("file");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, mut rx) = broadcast::channel(16);
        let (srv, port) = DirectServer::start(
            store.clone(),
            tx.clone(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        // 300KiB 伪随机源（确定性字节，断言可复算）
        let bytes: Vec<u8> = (0..300 * 1024)
            .map(|i| ((i as u64 * 37 + 11) % 251) as u8)
            .collect();
        let src = d.join("src.bin");
        std::fs::write(&src, &bytes).unwrap();
        let want = sha_hex(&bytes);

        let send = tokio::spawn(async move {
            DirectServer::send_file(
                "127.0.0.1",
                port,
                ("cli".into(), "C".into()),
                "f1".into(),
                src,
                "src.bin".into(),
                Duration::from_secs(20),
            )
            .await
        });
        let pend = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert_eq!(pend.kind, "file");
        assert_eq!(pend.name.as_deref(), Some("src.bin"));
        assert_eq!(pend.size, 300 * 1024);
        assert!(srv.decide("f1", true));
        send.await.unwrap().unwrap();

        let row = tokio::time::timeout(Duration::from_secs(2), recv_inbox(&mut rx))
            .await
            .unwrap();
        let blob = std::path::PathBuf::from(row.blob_path.clone().unwrap());
        assert_eq!(blob, store.blob_path("f1", "src.bin").unwrap());
        assert_eq!(std::fs::read(&blob).unwrap(), bytes, "落盘字节必须逐字节等于源");
        let meta: ShareItem = serde_json::from_str(&row.meta_json).unwrap();
        match meta {
            ShareItem::Known(KnownShareItem::File { size, sha256, .. }) => {
                assert_eq!(size, 300 * 1024);
                assert_eq!(sha256, want, "增量哈希要等于源哈希");
            }
            _ => panic!("file 行落成了别的 meta: {row:?}"),
        }
        // tmp 槽被 rename 消费，不留残留
        assert!(store.take_tmp("f1").is_none());
        std::fs::remove_dir_all(&d).ok();
    }

    /// U141 钉（发送侧）：`send_file` 必须真的把源文件摘要声明在帧里。
    /// 这里不起收件服务，直接拿一枚裸监听口读前两帧——断言的是发出去的字节，
    /// 不是任何内部状态：收件方比对得再对，发送侧填了 `None` 就全是空谈。
    #[tokio::test]
    async fn send_file_declares_source_sha_on_the_wire() {
        let d = tmp_dir("declare");
        let bytes: Vec<u8> = (0..4096).map(|i| ((i as u64 * 31 + 7) % 251) as u8).collect();
        let src = d.join("w.bin");
        std::fs::write(&src, &bytes).unwrap();
        let want = sha_hex(&bytes);

        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let probe = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let hello = super::proto::read_frame(&mut s).await.unwrap();
            let msg = super::proto::read_frame(&mut s).await.unwrap();
            // 假对端按协议终结回答，让发送侧走完整条腿（否则断言的是一半截流上的帧）
            let _ = super::proto::write_frame(
                &mut s,
                &LanFrame::Ack { v: PROTO_V1, id: "w1".into(), ok: true, why: None },
            )
            .await;
            (hello, msg)
        });

        DirectServer::send_file(
            "127.0.0.1",
            port,
            ("cli".into(), "C".into()),
            "w1".into(),
            src,
            "w.bin".into(),
            Duration::from_secs(10),
        )
        .await
        .unwrap();
        let (hello, msg) = probe.await.unwrap();
        assert!(matches!(hello, Some(LanFrame::Hello { .. })), "首帧仍是 hello");
        match msg {
            Some(LanFrame::Msg { id, kind, size, sha256, name, .. }) => {
                assert_eq!(id, "w1");
                assert_eq!(kind, "file");
                assert_eq!(name.as_deref(), Some("w.bin"));
                assert_eq!(size, 4096, "声明的 length 要与源文件一致");
                assert_eq!(sha256.as_deref(), Some(want.as_str()), "帧里要带源文件的摘要");
            }
            other => panic!("第二帧不是文件 Msg: {other:?}"),
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// U141 钉（收件侧）：声明摘要与实收字节不符 → 在确认门**之前**判死。
    /// 三条都得成立：不发 Pending（用户不该被问「要不要收一条已经坏的消息」）、不入库、
    /// tmp 不留残留。发送侧看到的是拒收文案，不是超时。
    #[tokio::test]
    async fn declared_sha_mismatch_rejects_before_the_confirm_gate() {
        let d = tmp_dir("sha_bad");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, mut rx) = broadcast::channel(16);
        let (_srv, port) = DirectServer::start(
            store.clone(),
            tx,
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let bytes: Vec<u8> = (0..8192).map(|i| (i % 251) as u8).collect();
        let src = d.join("bad.bin");
        std::fs::write(&src, &bytes).unwrap();
        let wrong = sha_hex(b"another payload entirely, not the source");

        let e = client_send(
            "127.0.0.1",
            port,
            ("cli".into(), "C".into()),
            LanFrame::Msg {
                v: PROTO_V1,
                id: "b1".into(),
                kind: "file".into(),
                body: None,
                name: Some("bad.bin".into()),
                size: bytes.len() as i64,
                sha256: Some(wrong),
            },
            Some(src),
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert_eq!(
            e,
            super::DIRECT_CORRUPT,
            "摘要不符要回拒收、不许占着确认窗等用户，而且**不许冒充「对方拒绝接收」**（U145）"
        );
        // 短窗内不该冒出 Pending：坏消息在问人之前就已经判死了
        let gate = tokio::time::timeout(Duration::from_millis(300), recv_pending(&mut rx)).await;
        assert!(gate.is_err(), "比对发生在弹窗之前，Pending 一次都不许发");
        assert!(store.inbox_get("b1").await.unwrap().is_none(), "不符的字节不许入库");
        assert!(store.take_tmp("b1").is_none(), "拒收要把 tmp 清干净");
        std::fs::remove_dir_all(&d).ok();
    }

    /// U145 钉（字节流断在声明长度之前）：这类拒收的原因在**连接**上，不在对面那个人身上。
    /// 裸客户端按协议发到一半 shut_down(Write)，读回收件方那枚 ack——断言的是线上理由，
    /// 不是内部状态：把它记成「对方拒绝接收」会让发送侧去做一件没用的事（等对方同意）。
    #[tokio::test]
    async fn stream_cut_short_refuses_with_interrupted_not_a_refusal() {
        use tokio::io::AsyncWriteExt;
        let d = tmp_dir("cut");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, _rx) = broadcast::channel(16);
        let (_srv, port) = DirectServer::start(
            store.clone(),
            tx,
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let (mut r, mut w) = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap()
            .into_split();
        super::proto::write_frame(&mut w, &LanFrame::Hello { v: PROTO_V1, host: "cli".into(), disp: "C".into(), chost: None })
            .await
            .unwrap();
        super::proto::write_frame(
            &mut w,
            &LanFrame::Msg {
                v: PROTO_V1,
                id: "c1".into(),
                kind: "file".into(),
                body: None,
                name: Some("half.bin".into()),
                size: 4096,
                sha256: None,
            },
        )
        .await
        .unwrap();
        // 只喂 1024 字节（声明 4096）就关写半——收件方的读环必须认出「流提前没了」
        w.write_all(&vec![7u8; 1024]).await.unwrap();
        w.flush().await.unwrap();
        w.shutdown().await.unwrap();

        let ack = tokio::time::timeout(Duration::from_secs(3), super::proto::read_frame(&mut r))
            .await
            .expect("拒收 ack 要在 3s 内出现")
            .unwrap();
        match ack {
            Some(LanFrame::Ack { ok: false, why, id, .. }) => {
                assert_eq!(id, "c1");
                assert_eq!(why, Some(super::AckWhy::Interrupted), "断流要说成断流");
            }
            other => panic!("断流之后收回的不是拒收 ack: {other:?}"),
        }
        assert!(store.inbox_get("c1").await.unwrap().is_none(), "没收全的不许入库");
        assert!(store.take_tmp("c1").is_none(), "断流要把 tmp 清干净");
        std::fs::remove_dir_all(&d).ok();
    }

    /// U145 钉（收件方本机写不下去）：tmp 目录被 chmod 成只读之后，这条拒收的原因在**收件方的磁盘**上。
    /// 记成「对方拒绝接收」是让发送侧去求一个不存在的人；正确的人话是「对方存不下」。
    /// 只读靠 unix 权限造（仓内 config.rs / friends.rs 的既有先例同形），跑完恢复权限再删档。
    #[tokio::test]
    async fn unwritable_tmp_dir_refuses_with_storage_not_a_refusal() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp_dir("ro_tmp");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, _rx) = broadcast::channel(16);
        let (_srv, port) = DirectServer::start(
            store.clone(),
            tx,
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let tmp = d.join("tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o500)).unwrap();

        let (mut r, mut w) = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap()
            .into_split();
        super::proto::write_frame(&mut w, &LanFrame::Hello { v: PROTO_V1, host: "cli".into(), disp: "C".into(), chost: None })
            .await
            .unwrap();
        super::proto::write_frame(
            &mut w,
            &LanFrame::Msg {
                v: PROTO_V1,
                id: "s1".into(),
                kind: "file".into(),
                body: None,
                name: Some("ro.bin".into()),
                size: 10,
                sha256: None,
            },
        )
        .await
        .unwrap();

        let ack = tokio::time::timeout(Duration::from_secs(3), super::proto::read_frame(&mut r))
            .await
            .expect("拒收 ack 要在 3s 内出现")
            .unwrap();
        // 权限先恢复，别让断言失败把只读目录留在盘上
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700));
        match ack {
            Some(LanFrame::Ack { ok: false, why, id, .. }) => {
                assert_eq!(id, "s1");
                assert_eq!(why, Some(super::AckWhy::Storage), "写不下去要说成存储，不许记成对面按了拒绝");
            }
            other => panic!("建 tmp 失败之后收回的不是拒收 ack: {other:?}"),
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// U141 钉（兼容腿）：旧对端不声明摘要（帧里 `None`）→ 收件方退回原来的自证行为：
    /// 照样弹窗、照样入库，存的 sha 就是我对自己收到的字节算的那一份。
    /// 这条是给比对逻辑上的反向锁——顺手把「没声明」当「声明错了」判死，就是升级即断流。
    #[tokio::test]
    async fn undeclared_sha_still_ingests_self_attested() {
        let d = tmp_dir("sha_none");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, mut rx) = broadcast::channel(16);
        let (srv, port) = DirectServer::start(
            store.clone(),
            tx.clone(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let bytes: Vec<u8> = (0..6000).map(|i| ((i as u64 * 13 + 5) % 251) as u8).collect();
        let src = d.join("old.bin");
        std::fs::write(&src, &bytes).unwrap();
        let want = sha_hex(&bytes);

        let send = tokio::spawn(async move {
            client_send(
                "127.0.0.1",
                port,
                ("old".into(), "O".into()),
                LanFrame::Msg {
                    v: PROTO_V1,
                    id: "n1".into(),
                    kind: "file".into(),
                    body: None,
                    name: Some("old.bin".into()),
                    size: 6000,
                    sha256: None,
                },
                Some(src),
                Duration::from_secs(10),
            )
            .await
        });
        let pend = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert_eq!(pend.id, "n1", "没声明也要照常弹窗");
        assert!(srv.decide("n1", true));
        send.await.unwrap().unwrap();

        let row = tokio::time::timeout(Duration::from_secs(2), recv_inbox(&mut rx))
            .await
            .unwrap();
        let meta: ShareItem = serde_json::from_str(&row.meta_json).unwrap();
        match meta {
            ShareItem::Known(KnownShareItem::File { sha256, size, .. }) => {
                assert_eq!(sha256, want, "旧对端的行仍存自证摘要（收件方自己算的那份）");
                assert_eq!(size, 6000);
            }
            other => panic!("file 行落成了别的 meta: {other:?}"),
        }
        assert!(store.take_tmp("n1").is_none());
        std::fs::remove_dir_all(&d).ok();
    }

    /// F-8 钉：超帧文本（≥64KiB 编码后）在本地写帧就被拒（InvalidInput），
    /// 归因必须是专属人话——「对方不在局域网」是撒谎：连接明明还活着，是我们的内容太长。
    #[tokio::test]
    async fn oversized_text_maps_to_its_own_copy_not_unreachable() {
        let d = tmp_dir("toolong");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, _rx) = broadcast::channel(16);
        let (_srv, port) = DirectServer::start(
            store.clone(),
            tx,
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let body = "长".repeat(40 * 1024); // UTF-8 每字 3 字节，编码后稳超 u16 帧长上限
        let e = DirectServer::send_text(
            "127.0.0.1",
            port,
            ("cli".into(), "C".into()),
            "big1".into(),
            body,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert_eq!(e, super::DIRECT_TOO_LONG, "超帧要有自己的文案，不许冒充不可达");
        assert!(store.inbox_get("big1").await.unwrap().is_none(), "没发出去就不许落库");
        std::fs::remove_dir_all(&d).ok();
    }

    /// F-9 钉：重复 id 的重发——rename 进 blobs 成功、inbox_insert 幂等拒收（Ok(false)）后，
    /// 刚落的孤儿 blob 必须清掉；但现行消息的 blob（同路径覆写情形）一颗都不许伤。
    #[tokio::test]
    async fn duplicate_id_file_frame_leaves_no_orphan_blob() {
        let d = tmp_dir("dupid");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, mut rx) = broadcast::channel(16);
        let (srv, port) = DirectServer::start(
            store.clone(),
            tx.clone(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

        let bytes: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        let src = d.join("v1.bin");
        std::fs::write(&src, &bytes).unwrap();

        // 第一颗：id=dup1 / a.bin → 接受入库，blob 落在 a.bin 路径
        let send = tokio::spawn({
            let store = store.clone();
            async move {
                DirectServer::send_file(
                    "127.0.0.1",
                    port,
                    ("cli".into(), "C".into()),
                    "dup1".into(),
                    src,
                    "a.bin".into(),
                    Duration::from_secs(10),
                )
                .await
                .map(|_| store)
            }
        });
        let _ = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert!(srv.decide("dup1", true));
        let store = send.await.unwrap().unwrap();
        let row1 = tokio::time::timeout(Duration::from_secs(2), recv_inbox(&mut rx))
            .await
            .unwrap();
        let live_blob = std::path::PathBuf::from(row1.blob_path.clone().unwrap());
        assert_eq!(live_blob, store.blob_path("dup1", "a.bin").unwrap());

        // 第二颗：同 id、**不同名**（b.bin）→ 幂等拒收，ack 仍是接受
        let src2 = d.join("v2.bin");
        std::fs::write(&src2, &bytes).unwrap();
        let send2 = tokio::spawn(async move {
            DirectServer::send_file(
                "127.0.0.1",
                port,
                ("cli".into(), "C".into()),
                "dup1".into(),
                src2,
                "b.bin".into(),
                Duration::from_secs(10),
            )
            .await
        });
        let _ = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert!(srv.decide("dup1", true), "重复 id 仍走确认门，决策照给");
        send2.await.unwrap().unwrap();

        let orphan = store.blob_path("dup1", "b.bin").unwrap();
        assert!(
            std::fs::metadata(&orphan).is_err(),
            "重复 id 刚 rename 的孤儿 blob 不许留在 disks 里"
        );
        // 且不许误伤：现行行的 blob 原样在、行内容没被覆盖
        let cur = store.inbox_get("dup1").await.unwrap().expect("dup1 一直在库");
        assert_eq!(cur.blob_path.as_deref(), Some(live_blob.to_str().unwrap()));
        assert!(std::fs::metadata(&live_blob).is_ok(), "原消息的文件一颗不许动");

        // 同名重发：rename 覆写的就是现行路径——shared 判定必须护住它（不许删成空文件引用）
        let src3 = d.join("v3.bin");
        std::fs::write(&src3, &bytes).unwrap();
        let send3 = tokio::spawn(async move {
            DirectServer::send_file(
                "127.0.0.1",
                port,
                ("cli".into(), "C".into()),
                "dup1".into(),
                src3,
                "a.bin".into(),
                Duration::from_secs(10),
            )
            .await
        });
        let _ = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        assert!(srv.decide("dup1", true));
        send3.await.unwrap().unwrap();
        assert!(std::fs::metadata(&live_blob).is_ok(), "同名重发后现行 blob 仍在原位");
        // 第二颗不许推重复事件（既有裁决）：此刻通道里不该再有 InboxRow
        assert!(
            tokio::time::timeout(Duration::from_millis(150), async {
                loop {
                    if let LanEvent::InboxRow(_) = rx.recv().await.unwrap() {
                        return true;
                    }
                }
            })
            .await
            .is_err(),
            "重复 id 不推第二条 InboxRow",
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[tokio::test]
    async fn confirm_window_expires_as_reject() {
        let d = tmp_dir("expire");
        let Opened { store, .. } = Store::open(&d).await.unwrap();
        let store = Arc::new(store);
        let (tx, mut rx) = broadcast::channel(16);
        let (srv, port) = DirectServer::start(
            store.clone(),
            tx.clone(),
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_millis(50),
        )
        .await
        .unwrap();

        let bytes: Vec<u8> = (0..1024).map(|i| i as u8).collect();
        let src = d.join("small.bin");
        std::fs::write(&src, &bytes).unwrap();

        let send = tokio::spawn(async move {
            DirectServer::send_file(
                "127.0.0.1",
                port,
                ("cli".into(), "C".into()),
                "t3".into(),
                src,
                "small.bin".into(),
                Duration::from_secs(5),
            )
            .await
        });
        let _ = tokio::time::timeout(Duration::from_secs(2), recv_pending(&mut rx))
            .await
            .unwrap();
        // 不发 decide：50ms 确认窗过 → 服务端即拒 → 发送侧同一条拒绝文案
        assert_eq!(send.await.unwrap().unwrap_err(), super::DIRECT_DECLINED);
        assert!(store.inbox_get("t3").await.unwrap().is_none());
        assert!(store.take_tmp("t3").is_none(), "超时即清 tmp，不留幽灵槽");
        let tmp_dir = d.join(osshare::store::TMP_DIR);
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0, "tmp 目录整体归零");
        // 过期后无主 decide 必须 false（壳也被清了）
        assert!(!srv.decide("t3", true));
        std::fs::remove_dir_all(&d).ok();
    }
}
