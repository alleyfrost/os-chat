//! 分享面服务端：accept 环 + 单传处理（spec §4.3/§4.4/§4.5）。
//!
//! A9：一条流一个任务，两半由 `handle_stream` 的作用域持有——`recv_frame` 返回前不 drop 读半，
//! 最后一个 Ack 写完后才 drop 写半；全程不调用 `shutdown()`。
//!
//! 写超时纪律（Task 4 评审裁决 2）：`wire::send_msg`/`send_bin` 都是先写头再写 body，
//! 写超时会留下**半截帧**——此后在同一条 `w` 上再发任何帧都会破坏帧同步，让对端在非协议层
//! 看到 garbage。所以本文件凡 `send_msg` 报 `write-timeout` 的路径一律直接结束本次连接
//! （该 token 非终结，outbox 会退避重拨），绝不「再发一个 Ack 补救」。
//!
//! 超限 BIN（Task 4 评审裁决 3）：`send_bin` 对 > MAX_CHUNK 的 payload 映射成 `storage-io`，
//! 那是误导——实为调用方编程错误。服务端只发 Ack/Resume 这类小 JSON 帧，从不构造 send_bin
//! 调用；分片是发送侧（Task 6 client）的职责，按其自己的 MAX_CHUNK 上限切，别指望这里兜底。
//!
//! 两道独立的闸（评审修复轮 finding 2）：
//! 1. `MAX_CONCURRENT_TRANSFERS` 全局 permit——超出直接 `busy` 快速失败；
//! 2. 每 id 的在传登记 `in_flight`——同一个 `tmp/<id>.part` 只许一条连接在写。Task 7 的
//!    outbox 在写超时后重拨时，上一条 server 任务可能还 park 在 `recv_frame` 里等满
//!    `IDLE_TIMEOUT`，没有这道闸两条连接会互相截断对方的 tmp 槽。
//!
//! permit 的持有范围（§39.5）：它买的是**本连接的工作**（该 id 的 store 读、tmp/blob 落盘、
//! 分片缓冲、入库），不是这条连接的结束。凡「结果已定、后面只剩尽力而为的尾帧写」的退出点，
//! 一律先 `drop(permit)` 再落笔——反过来等于把「对端不收字节」这个纯网络故障放大成
//! 「本机停止接收」：一笔 Ack 写挂起占满 `WRITE_TIMEOUT`（生产 10 s），8 格占满就关门。
//! 仍然决定「要不要接着干活」的写（文件臂的 ack1、协商的 Resume）留在闸内：它们成功之后
//! 才是真传输，此刻还属于工作本身。
//! 失败出口（§40 登记、§42 结掉）：`receive_file` 里那三笔终结 Ack（超声明总长、传输中期错序帧、
//! 校验失配）原先写在闸内，`Err` 又要负责把结果一路交回上层，所以格子要等 `handle_stream` 收到
//! Err 才还得掉。现在 `Err` 自带「该不该回 Ack」的判据（`FileFailure`），落笔搬到调用方、
//! 排在 `drop(permit)` 之后——与文本臂、文件臂末帧同一个次序。三笔都在协议异常路径上，
//! 不是 §39.5 实测那一波（正常收件 + 对端不收字节）会走到的分支。
//!
//! 握手层拒绝（finding 1）：首帧不是 Hello、或 ShareMeta 读不出/形状不对时，流仍可写，
//! 必须给一个终结回答（`Ack{ok:false,error:<token>}` + `Bye`）——误连方（例如控制面拨到
//! `SHARE_PORT`，`wire.rs` 点名的形态）不该挂到自己的 idle 超时上才知道走错门。
//! 「失败本身就是读失败」的路径（传输中期断流、`recv_frame` 自己报错）不补写：对端已经不在了，
//! 只关流——但来了一个**位置不对的帧**是另一回事，那时流仍可写，回一帧终结 Ack。
//! 终端原因一律 warn 起跳，不许按 debug 当常态。

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

// 订正：brief 原文 import 了 `Listener`——`dyn Listener` trait object 的方法解析不需要
// trait 进作用域，该 import 实为 unused（零 warning 约束下删除）。
use osnet::transport::{BoxedRead, BoxedWrite, Transport};
use osshare_proto::{
    KnownShareItem, ShareFrame, ShareItem, ShareMsg, ShareToken, PROTO_VERSION, SHARE_PORT,
};
use crate::error::ShareError;
use crate::store::{now_ms, InboxRow, Store};
use crate::wire::{chunk_buf, recv_frame, send_msg, Timeouts, MAX_CONCURRENT_TRANSFERS};

/// 新收件条目事实（app `inbox:new` 事件、osctl 契约行的同源结构）。
#[derive(Clone, Debug)]
pub struct InboxNew {
    pub id: String,
    pub kind: String,
    pub from_hostname: String,
    pub from_display: String,
    pub size: i64,
    pub blob_path: Option<String>,
}

/// 同 id 在传登记的 RAII 守卫（评审修复轮 finding 2）。
///
/// `tmp/<id>.part` 是**按 id 唯一**的槽位：两条同 id 并发连接会互相截断/交错写同一个文件，
/// 且 `File::create` 会把另一条在传的进度清零。触发路径无需恶意——Task 7 的 outbox 在写超时
/// 后重拨时，上一条 server 任务可能还 park 在 `recv_frame` 里等 `IDLE_TIMEOUT`。
/// claim 在**任何**该 id 的 store 读/tmp/FS 动作之前建立，Drop 在任何退出路径（含 panic、
/// 含 `stop()` 的 abort-drop）释放，故不存在「提前 return 泄漏 claim」的形态。
struct IdClaim {
    id: String,
    registry: Arc<Mutex<HashSet<String>>>,
}

impl Drop for IdClaim {
    fn drop(&mut self) {
        // 临界区只有 HashSet 操作； poison 形态下取 inner 而非 panic（Drop 里 panic 会连坐
        // 正在 unwinding 的任务）。stop() 已清空登记时这里是幂等 no-op。
        ShareServer::lock_registry(&self.registry).remove(&self.id);
    }
}

pub struct ShareServer {
    store: Arc<Store>,
    to: Timeouts,
    events: broadcast::Sender<InboxNew>,
    permits: Arc<tokio::sync::Semaphore>,
    /// 正在传输的 id 集合（finding 2 的第二道闸，与全局 permit 相互独立）。
    in_flight: Arc<Mutex<HashSet<String>>>,
    stopped: Arc<AtomicBool>,
    /// bind 成功过一次即为 true——装配方（osctl / app）据此把 `SHARE ready` 契约行变成事实。
    /// 不做「失听清零」：重 bind 间隙的不可达会由发送路径的 token 如实反映，
    /// 装配门只关心「首个 listener 立起来过没有」。
    ready: Arc<AtomicBool>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl ShareServer {
    /// 诊断：当前在传登记占用的 id 数（不属于 Produces 契约，供测试与运维观察）。
    pub fn in_flight_count(&self) -> usize {
        Self::lock_registry(&self.in_flight).len()
    }

    fn lock_registry(m: &Mutex<HashSet<String>>) -> MutexGuard<'_, HashSet<String>> {
        // 临界区只有 HashSet 操作、不会 panic；即便被恐慌污染也不许在 Drop 里二次 panic
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 认领 id 的在传槽：已被占用 → None（调用方回 `busy`，其余动作一个都不做）。
    /// 登记表规模由 permit 闸天然约束在 `MAX_CONCURRENT_TRANSFERS` 以内（claim 只在
    /// 拿到 permit 的连接里发生）。
    fn try_claim_id(&self, id: &str) -> Option<IdClaim> {
        let mut g = Self::lock_registry(&self.in_flight);
        if g.contains(id) {
            return None;
        }
        g.insert(id.to_string());
        Some(IdClaim { id: id.to_string(), registry: self.in_flight.clone() })
    }

    /// 生产入口：超时经 env 注入口（脚本可加快参数）。
    pub fn start(transport: Arc<dyn Transport>, store: Arc<Store>, port: u16) -> Arc<Self> {
        Self::start_with(transport, store, port, Timeouts::from_env())
    }

    pub fn start_with(
        transport: Arc<dyn Transport>,
        store: Arc<Store>,
        port: u16,
        to: Timeouts,
    ) -> Arc<Self> {
        let (events, _rx) = broadcast::channel(256);
        let this = Arc::new(Self {
            store,
            to,
            events,
            permits: Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_TRANSFERS)),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            stopped: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(AtomicBool::new(false)),
            handles: Mutex::new(Vec::new()),
        });
        let s = this.clone();
        let ready = this.ready.clone();
        let h = tokio::spawn(async move { s.accept_loop(transport, port, ready).await });
        this.push_handle(h);
        this
    }

    pub fn subscribe(&self) -> broadcast::Receiver<InboxNew> {
        self.events.subscribe()
    }

    /// 等到 bind 确认（或 `max` 超时）。true=分享面真的在听。
    pub async fn wait_ready(&self, max: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + max;
        while !self.ready.load(Ordering::Relaxed) {
            if tokio::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        true
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        // 在传登记（finding 2 的生命周期半）：`JoinHandle::abort()` 只是**请求**取消，被 abort
        // 的任务要到未来某次 poll 才被 drop，纯靠 RAII 无法保证「stop() 返回前已释放」。
        // 这里显式清空：此后不可能再有新 claim（accept 环同样已 abort），仍在跑的守卫
        // Drop 时是幂等 no-op。permit 表无需释放：任务 abort 后 permit 随 Arc<Semaphore>
        // 存活至下一轮 start。
        Self::lock_registry(&self.in_flight).clear();
        for h in self.handles.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            h.abort();
        }
    }

    /// 记录任务句柄：push 前先剪掉已完成的——评审 finding 3，`handles` 否则只增不减
    /// （`stop()` 需要这张表，故保留 Vec 形状，只在插入点做一次 retain）。
    fn push_handle(&self, h: JoinHandle<()>) {
        let mut g = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|x| !x.is_finished());
        g.push(h);
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    async fn accept_loop(
        self: Arc<Self>,
        transport: Arc<dyn Transport>,
        port: u16,
        ready: Arc<AtomicBool>,
    ) {
        loop {
            if self.stopped() {
                return;
            }
            // bind 失败（实例未就绪/端口占用）按 **dial** 为节律重试（评审 finding 8 订正：
            // 原注释写「按 idle」，代码 sleep 的一直是 self.to.dial——超时预算与节拍同源，
            // 与 osnet 控制面的重拨节律同形）。
            let listener = match transport.bind(port, self.to.dial).await {
                Ok(l) => l,
                Err(e) => {
                    tracing::warn!("share bind {port}: {e}");
                    tokio::time::sleep(self.to.dial).await;
                    continue;
                }
            };
            ready.store(true, Ordering::Relaxed);
            let mut listener = listener;
            loop {
                if self.stopped() {
                    return;
                }
                match listener.accept().await {
                    Ok((r, w)) => {
                        let s = self.clone();
                        let h = tokio::spawn(async move { s.handle_stream(r, w).await });
                        self.push_handle(h);
                    }
                    Err(e) => {
                        tracing::debug!("share accept: {e}");
                        break; // listener 失效 → 外层重建
                    }
                }
            }
        }
    }

    async fn handle_stream(self: Arc<Self>, mut r: BoxedRead, mut w: BoxedWrite) {
        // 闸一（全局并发上限）：超出 8 路直接 busy 快速失败，不排队不占内存。
        let Ok(permit) = self.permits.clone().try_acquire_owned() else {
            let _ = self.ack(&mut w, false, false, Some(ShareToken::Busy)).await;
            return;
        };
        // 握手
        let hostname;
        let display;
        match recv_frame(&mut r, self.to.idle).await {
            Ok(Some(ShareFrame::Msg(ShareMsg::Hello { proto, hostname: h, display_name: d }))) => {
                // 评审 finding 4：proto 先判。版本不符的对端**永远**配不上，必须是终态
                // proto-mismatch；原实现把空 hostname 与版本判断塞进同一个守卫的三元式，
                // proto=99 + 空 hostname 会回非终态 send-closed，outbox 于是无限退避重拨一个
                // 永不匹配的版本。版本正确而 hostname 为空仍沿用既有 send-closed（不改契约）。
                let reject_token = if proto != PROTO_VERSION {
                    Some(ShareToken::ProtoMismatch)
                } else if h.is_empty() {
                    Some(ShareToken::SendClosed)
                } else {
                    None
                };
                if let Some(token) = reject_token {
                    tracing::warn!("share hello rejected: {}", token.as_str());
                    drop(permit);
                    self.reject(&mut w, token).await;
                    return;
                }
                hostname = h;
                display = d;
            }
            // 评审 finding 1：首帧不是 Hello（控制面误拨到 SHARE_PORT 就是这一形态，
            // wire.rs 对帧头的分桶正是为此立的）。流仍可写 → 给一个终结回答，别让对方
            // 挂到自己的 idle 超时上。帧序错误归终态 proto-mismatch：非终态 token 会让
            // outbox 无限重拨一个永远会重演同一错误的对端。
            Ok(Some(other)) => {
                tracing::warn!(
                    "share handshake: first frame is {}, not hello",
                    frame_tag(&other)
                );
                drop(permit);
                self.reject(&mut w, ShareToken::ProtoMismatch).await;
                return;
            }
            // 干净 EOF：对端多半已经走了，best-effort 写完自然失败（reject 内只记日志）。
            Ok(None) => {
                tracing::debug!("share handshake: eof before hello");
                drop(permit);
                self.reject(&mut w, ShareToken::SendClosed).await;
                return;
            }
            Err(e) => {
                tracing::warn!("share handshake: {e}: {}", e.detail);
                drop(permit);
                self.reject(&mut w, e.token).await;
                return;
            }
        }
        // ShareMeta：同 finding 1——读失败/形状不对都是握手层拒绝，流仍可写就给 Ack + Bye。
        let (id, item, total_size, sha256, created_at) = match recv_frame(&mut r, self.to.idle).await {
            Ok(Some(ShareFrame::Msg(ShareMsg::ShareMeta { id, item, total_size, sha256, created_at }))) => {
                (id, item, total_size, sha256, created_at)
            }
            Ok(Some(other)) => {
                tracing::warn!("share meta: expected share-meta, got {}", frame_tag(&other));
                drop(permit);
                self.reject(&mut w, ShareToken::ProtoMismatch).await;
                return;
            }
            Ok(None) => {
                tracing::debug!("share meta: eof before share-meta");
                drop(permit);
                self.reject(&mut w, ShareToken::SendClosed).await;
                return;
            }
            Err(e) => {
                tracing::warn!("share meta: {e}: {}", e.detail);
                drop(permit);
                self.reject(&mut w, e.token).await;
                return;
            }
        };
        let _ = created_at; // 幂等靠 id，时钟只用于 UI 排序（spec §4.2）

        // 裁决 1：id 是 peer 可控的存储路径组件（`{id}.part`、`blobs/<id>/<name>`），
        // 消毒唯一收口在 Store::check_id。拿到 ShareMeta 就先过闸：非法 id 走既有错误路径
        // Ack{ok:false,error:<token>}（复用既有词表，这里 Store 报 StorageIo），
        // 不入库、不碰任何文件系统路径、不崩。原始 id 只进 tracing（P4）。
        if let Err(e) = Store::check_id(&id) {
            tracing::warn!("share meta id rejected: {e:?}");
            drop(permit);
            let _ = self.ack(&mut w, false, false, Some(e.token)).await;
            return;
        }

        let kind = item.kind().unwrap_or("unknown").to_string();

        match &item {
            ShareItem::Known(KnownShareItem::Text { .. }) | ShareItem::Unknown(_) => {
                let body_len = match &item {
                    ShareItem::Known(KnownShareItem::Text { body }) => body.len() as i64,
                    _ => total_size as i64,
                };
                // 闸二（finding 2）：claim 覆盖「本 id 的 store 读 + 入库」，并在这个作用域
                // 结束、也就是**最后一帧 Ack 写出之前**释放——释放点先于 Ack 字节对对方可见，
                // 故同 id 的顺序重传（幂等 `already_had` 契约）必然拿得到闸，只有真正并发的
                // 同 id 才会撞 busy。
                // finding 5：inbox_has 出错绝不 `.unwrap_or(false)` 当作「从没见过」然后重跑
                // 一整轮传输——传播出去，回真实 token。
                let ack_params = {
                    let Some(_claim) = self.try_claim_id(&id) else {
                        tracing::debug!("share {}: already in flight, busy", id);
                        drop(permit);
                        let _ = self.ack(&mut w, false, false, Some(ShareToken::Busy)).await;
                        return;
                    };
                    // 文本/未知 kind：等 End（协议规定 ShareMeta 后即结束帧）。读失败/错序
                    // 属「失败本身就是读失败」——对端已不可达，只关流（见 expect_end 的 warn）。
                    if !self.expect_end(&mut r).await {
                        drop(permit);
                        return;
                    }
                    match self.store.inbox_has(&id).await {
                        Ok(true) => (true, true, None),
                        Ok(false) => match self
                            .insert_json(&id, &kind, &hostname, &display, &item, body_len, None)
                            .await
                        {
                            Ok(true) => (true, false, None),
                            Ok(false) => (true, true, None),
                            Err(e) => {
                                tracing::warn!("share insert {id}: {e}: {}", e.detail);
                                (false, false, Some(e.token))
                            }
                        },
                        Err(e) => {
                            tracing::warn!("share inbox_has {id}: {e}: {}", e.detail);
                            (false, false, Some(e.token))
                        }
                    }
                };
                let (ok, already_had, error) = ack_params;
                // F-8 真机取证：ack 写回超时 10s，期间 publish_new 被阻塞——消息入库后
                // 前端 10s 才收到事件。收件事实（入库）已原子成立，与文件臂同构：
                // 先发事件让前端即时显示，ack 是网络尾段的尽力而为。
                if ok && !already_had {
                    self.publish_new(&id, &kind, &hostname, &display, body_len, None);
                }
                // §39.5 同一格的第二半：F-8 治的是「前端等 10s 才见事件」，事件腿不再等 ack；
                // 但 ack 那笔写原先还**占着 permit**——对端不收字节时一格卡满 `WRITE_TIMEOUT`，
                // 一波十发的读数就是 8 枚入库、第 9/10 枚撞闸一回 `busy`（非终态）→ +30s 退避重发。
                // 此刻本连接的工作已经做完（入库即事实），先把格子还回去，再写那帧尽力而为的 Ack。
                drop(permit);
                let _ = self.ack(&mut w, ok, already_had, error).await;
            }
            ShareItem::Known(KnownShareItem::File { name, .. }) => {
                // 闸二（finding 2，与 permit 相互独立的第二道闸）：同一个 id 只许一条连接
                // 在传。claim 早于该 id 的任何 store 读/tmp/blob 动作；守卫随作用域退出释放
                // （含 panic 与 stop() 的 abort-drop）。
                let Some(_claim) = self.try_claim_id(&id) else {
                    tracing::debug!("share {}: already in flight, busy", id);
                    drop(permit);
                    let _ = self.ack(&mut w, false, false, Some(ShareToken::Busy)).await;
                    return;
                };
                // finding 5：store 读失败回真实 token（旧 `.unwrap_or(false)` 会把一次
                // SQLite 故障当成「没见过这个 id」，随后跑完整轮传输再入库）。
                let already = match self.store.inbox_has(&id).await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!("share inbox_has {id}: {e}: {}", e.detail);
                        drop(permit);
                        let _ = self.ack(&mut w, false, false, Some(e.token)).await;
                        return;
                    }
                };
                if already {
                    drop(permit);
                    let _ = self.ack(&mut w, true, true, None).await;
                    return; // 已 delivered：不再收字节（spec §4.4）
                }
                if sha256.is_none() {
                    drop(permit);
                    let _ = self.ack(&mut w, false, false, Some(ShareToken::Checksum)).await;
                    return;
                }
                let want = sha256.clone().unwrap();
                let want_size = total_size;
                let name = name.clone();
                if let Err(e) = self.ack(&mut w, true, false, None).await {
                    tracing::debug!("share ack1 lost: {e}");
                    drop(permit);
                    return;
                }
                // 续传协商
                let offset = match recv_frame(&mut r, self.to.idle).await {
                    Ok(Some(ShareFrame::Msg(ShareMsg::ResumeFor { id: rid }))) if rid == id => {
                        // check_id 已过闸，tmp_path 这里不会再 Err；Err → 视为无 tmp（offset 0）
                        let off = self.store.tmp_path(&id)
                            .ok()
                            .and_then(|p| std::fs::metadata(p).ok())
                            .map(|m| m.len())
                            .unwrap_or(0);
                        if send_msg(&mut w, self.to.write, &ShareMsg::Resume { offset: off }).await.is_err() {
                            drop(permit);
                            return;
                        }
                        off
                    }
                    // 协商失败本身就是读失败/错序：对端不可达，写完 Resume 之后没有可写的
                    // 落点，只关流（finding 1 裁决：不补 Ack/Bye），但终端错误不许按 debug
                    // 当常态记一笔。
                    Ok(Some(other)) => {
                        tracing::warn!(
                            "share resume negotiation: expected resume-for, got {}",
                            frame_tag(&other)
                        );
                        drop(permit);
                        return;
                    }
                    Ok(None) => {
                        tracing::warn!("share resume negotiation: eof");
                        drop(permit);
                        return;
                    }
                    Err(e) => {
                        tracing::warn!("share resume negotiation: {e}: {}", e.detail);
                        drop(permit);
                        return;
                    }
                };
                let out = self
                    .receive_file(&mut r, &id, &name, &hostname, &display, &want, want_size, offset, offset == 0)
                    .await;
                // §39.5 的文件臂：与文本臂同一个次序——入库即事实，先发布事件、把格子还回去，
                // 再写那帧尽力而为的末帧 Ack。反过来做等于让「对端不收字节」这个纯网络尾段
                // 同时压住前端显示（F-8 同形）和 8 格 permit 之一整个 `WRITE_TIMEOUT`。
                let inserted = match out {
                    Ok((size, path, inserted)) => {
                        self.publish_new(&id, "file", &hostname, &display, size, Some(path));
                        inserted
                    }
                    Err(f) => {
                        tracing::warn!("share transfer {id}: {}: {}", f.err, f.err.detail);
                        // 失败出口走同一条纪律（§40 登记、本节结掉）：本次调用的结果在 `Err`
                        // 交回来的那一刻已经定了，剩下那帧终结 Ack 是尽力而为的尾段写——先还格子，
                        // 再落笔。写失败不再上抛，也不换日志：终端原因永远是那个协议 token。
                        drop(permit);
                        if let Some(token) = f.ack {
                            let _ = self.ack(&mut w, false, false, Some(token)).await;
                        }
                        return;
                    }
                };
                drop(permit);
                let acked = if inserted {
                    self.ack(&mut w, true, false, None).await
                } else {
                    self.ack(&mut w, true, true, None).await
                };
                if let Err(e) = acked {
                    tracing::warn!("share ack tail {id}: {e}: {}", e.detail);
                }
            }
        }
    }

    /// 握手层的 best-effort 终结回答：`Ack{ok:false,error:<token>}` 然后 `Bye`。
    /// 只在「失败不是读失败本身、流仍可写」的位置调用（即握手拒绝）。两次写都是尽力而为：
    /// 写失败只记 tracing、直接返回——绝不外传、绝不 panic，也不在非终态 token 上补发第二帧
    /// （裁决 2：`send_msg` 先写头再写 body，超时留下的半截帧之后不能再往里写）。
    /// `Bye.reason` 用 token 字面量，peer 原文一律留在 tracing（P4）。
    async fn reject(&self, w: &mut BoxedWrite, token: ShareToken) {
        if self.ack(w, false, false, Some(token)).await.is_err() {
            tracing::debug!("share reject ack ({}) not delivered", token.as_str());
            return;
        }
        let bye = ShareMsg::Bye { reason: token.as_str().to_string() };
        if send_msg(w, self.to.write, &bye).await.is_err() {
            tracing::debug!("share reject bye ({}) not delivered", token.as_str());
        }
    }

    /// End 帧确认。读失败/错序的处置不变（只关流，不发 Ack——对端已收不到），但终端原因
    /// 不能按 debug 当常态记（评审 finding 1 的附带要求）。
    async fn expect_end(&self, r: &mut BoxedRead) -> bool {
        match recv_frame(r, self.to.idle).await {
            Ok(Some(ShareFrame::Msg(ShareMsg::End))) => true,
            Ok(Some(other)) => {
                tracing::warn!("share end expected, got {}", frame_tag(&other));
                false
            }
            Ok(None) => {
                tracing::warn!("share end expected, got eof");
                false
            }
            Err(e) => {
                tracing::warn!("share end read: {e}: {}", e.detail);
                false
            }
        }
    }

    async fn ack(
        &self,
        w: &mut BoxedWrite,
        ok: bool,
        already_had: bool,
        error: Option<ShareToken>,
    ) -> Result<(), ShareError> {
        send_msg(w, self.to.write, &ShareMsg::Ack { ok, already_had, error }).await
    }

    /// 文本/未知 kind 入库（blob 为 None）。
    #[allow(clippy::too_many_arguments)]
    async fn insert_json(
        &self,
        id: &str,
        kind: &str,
        from: &str,
        display: &str,
        item: &ShareItem,
        size: i64,
        blob: Option<String>,
    ) -> Result<bool, ShareError> {
        let meta_json = serde_json::to_string(item)
            .map_err(|e| ShareError::storage(format!("item json: {e}")))?;
        let row = InboxRow {
            id: id.to_string(),
            kind: kind.to_string(),
            from_hostname: from.to_string(),
            from_display: display.to_string(),
            meta_json,
            blob_path: blob,
            size,
            received_at: now_ms(),
            read: false,
            deleted: false,
        };
        self.store.inbox_insert(&row).await
    }

    fn publish_new(&self, id: &str, kind: &str, from: &str, display: &str, size: i64, blob: Option<String>) {
        // F-8 诊断：收讫落库时刻留痕（id/kind 不是凭证，spec §9 允许）。
        // 与 app `事件出界 inbox:new` 的 debug 时间差 = 泵+读回+emit 的 Rust 段延迟。
        tracing::debug!("share inbox commit {id} kind={kind} from={from} size={size}");
        let _ = self.events.send(InboxNew {
            id: id.to_string(),
            kind: kind.to_string(),
            from_hostname: from.to_string(),
            from_display: display.to_string(),
            size,
            blob_path: blob,
        });
    }

    /// BIN 流收完 → 全量 sha256 校验 → tmp rename 进 blobs → 入库。
    /// 失配：删 tmp + Ack{checksum}；idle 超时：tmp 原地保留（续传素材）。
    /// 成功返回 `(size, blob 路径, 是不是新入库)`：末帧 Ack **不在这里写**，交回调用方在
    /// `publish_new` + `drop(permit)` 之后落笔（§39.5 的文件臂那一半）。失败也一样：`Err` 带的是
    /// 「该不该补那帧终结 Ack」的判据，落笔同样搬到调用方、排在 `drop(permit)` 之后——本函数
    /// 一个字节都不往 `w` 上写，签名里因此没有写半。
    #[allow(clippy::too_many_arguments)]
    async fn receive_file(
        &self,
        r: &mut BoxedRead,
        id: &str,
        name: &str,
        from: &str,
        display: &str,
        want_sha: &str,
        want_size: u64,
        offset: u64,
        fresh: bool,
    ) -> Result<(i64, String, bool), FileFailure> {
        // finding 6：fresh 分支落盘走 Store::new_tmp——doc 上写明的就是这个「先写 tmp →
        // 全量 hash 通过 → rename 进 blobs」的接缝，它负责 create_dir_all(tmp/) 与 truncate
        // 同 id 残留；原实现手搓 File::create，实际依赖 Store::open 预建过 tmp/。
        // 续传分支保持 open-append（绝不截断既有前缀）。
        let tmp = if fresh { self.store.new_tmp(id)? } else { self.store.tmp_path(id)? };
        let mut file = if fresh {
            std::fs::OpenOptions::new().write(true).open(&tmp)
        } else {
            std::fs::OpenOptions::new().append(true).open(&tmp)
        }
        .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        // 全量校验：续传路径先把 tmp 前缀喂进 hasher，再累加后续 chunk（spec §4.4「诚实原则」）。
        // finding 7：前缀**分块流式**进 hasher（单块 64 KiB，缓冲形状取 wire::chunk_buf 单点），
        // 不再 std::fs::read 整读——GB 级续传不该等于 GB 级内存分配（G7 内存门）。
        // 改造这里的阻塞 IO（spawn_blocking 之类）时同样不许退回整读：G7 的 RSS ≤46080KB
        // 是在不整读的形状下拿到的，改回去等于把已经付过的内存预算重新花掉。
        let mut hasher = Sha256::new();
        if offset > 0 {
            let mut src =
                std::fs::File::open(&tmp).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
            let mut buf = chunk_buf();
            let mut left = offset;
            let mut hashed = 0u64;
            while left > 0 {
                let want = std::cmp::min(left, buf.len() as u64) as usize;
                let n = std::io::Read::read(&mut src, &mut buf[..want])
                    .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
                if n == 0 {
                    break; // tmp 在我们脚下变短了
                }
                hasher.update(&buf[..n]);
                hashed += n as u64;
                left -= n as u64;
            }
            // 取代原 debug_assert_eq!(prefix.len(), offset)（release 下等于不设防）：实际
            // 读到的长度必须等于协商的 offset，短了就报 storage token，绝不拿残缺前缀继续校验。
            if hashed != offset {
                return Err(ShareError::storage(format!("tmp prefix short: {hashed} < {offset}")).into());
            }
        }
        let mut received = offset;
        loop {
            match recv_frame(r, self.to.idle).await? {
                Some(ShareFrame::Bin(chunk)) => {
                    received += chunk.len() as u64;
                    if received > want_size {
                        // 超出声明总长：立刻判失配，绝不写进 tmp（防止磁盘浪费与错位）
                        let _ = std::fs::remove_file(&tmp);
                        return Err(FileFailure {
                            err: ShareError::token(ShareToken::Checksum, "stream over total_size"),
                            ack: Some(ShareToken::Checksum),
                        });
                    }
                    hasher.update(&chunk);
                    std::io::Write::write_all(&mut file, &chunk)
                        .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
                }
                Some(ShareFrame::Msg(ShareMsg::End)) => break,
                Some(other) => {
                    // 传输中期的协议错是终端原因，不按 debug 当常态记（finding 1 附带要求）；
                    // 处置不变：删 tmp、回一帧终结 Ack。落笔不在这里（§42）——本函数没有写半，
                    // token 交给调用方在 `drop(permit)` 之后尽力而为地写。
                    tracing::warn!("share unexpected frame mid-transfer: {}", frame_tag(&other));
                    let _ = std::fs::remove_file(&tmp);
                    return Err(FileFailure {
                        err: ShareError::token(ShareToken::SendClosed, "frame out of order"),
                        ack: Some(ShareToken::SendClosed),
                    });
                }
                None => {
                    // 干净 EOF：本传中断，tmp 保留供续传，不发 Ack（对端已收不到）
                    tracing::warn!("share stream ended mid-transfer, tmp kept for resume");
                    return Err(
                        ShareError::token(ShareToken::SendClosed, "stream ended mid-transfer").into()
                    );
                }
            }
        }
        std::io::Write::flush(&mut file).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        drop(file);
        let got = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        if got != want_sha || received != want_size {
            let _ = std::fs::remove_file(&tmp);
            return Err(FileFailure {
                err: ShareError::token(
                    ShareToken::Checksum,
                    format!("sha {got} != {want_sha} (size {received}/{want_size})"),
                ),
                ack: Some(ShareToken::Checksum),
            });
        }
        let blob = self.store.blob_path(id, name)?;
        if let Some(parent) = blob.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        }
        // U140：rename 两侧各一步 fsync。SQLite 那侧每次 commit 自己落盘（WAL + 默认
        // synchronous=FULL），数据块这侧不补就留下「行在、块没了」——而且修不了：重发在
        // server.rs:399 的 inbox_has 判重（纯按 DB 行）就短路了，字节根本不再收一遍。
        crate::durability::sync_file(&tmp).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        std::fs::rename(&tmp, &blob).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        // 目录项没落成就回滚：此刻 insert 还没跑，删掉刚改名的块是干净的——留下块而没有行
        // 才是下一轮对账要处理的孤儿。
        if let Err(e) = crate::durability::sync_dir_of(&blob) {
            let _ = std::fs::remove_file(&blob);
            return Err(ShareError::io(e.kind(), e.to_string()).into());
        }
        let path = blob.to_string_lossy().to_string();
        let inserted = self
            .insert_json(id, "file", from, display,
                &ShareItem::Known(KnownShareItem::File {
                    name: name.to_string(),
                    size: received,
                    sha256: want_sha.to_string(),
                }),
                received as i64,
                Some(path.clone()))
            .await?;
        // Task 13 实跑发现：末帧 Ack 与文本臂同构，都是**尽力而为的写**——此刻收件事实
        // 已原子成立（校验通过 + rename 入库 + inbox_insert 成功），Ack 写超时/断连是
        // 网络尾段故障，不得反向吞掉收件事件（RECV 契约行的唯一来源）。发送端读不到
        // Ack 时按 spec §4.4 走幂等重传拿 already_had 补确认，这条恢复路径与发布无关。
        // §39.5 把「同构」补全：文本臂是「发布 → 还格子 → 写 Ack」，这里原先只走到
        // 「写 Ack」才返回——那 10 秒同时压住前端显示（F-8 同形）和 8 格 permit 之一。
        // 现在把 `inserted` 交回调用方，由它按同一个次序收尾。
        Ok((received as i64, path, inserted))
    }
}

/// `receive_file` 的失败出口。`err` 是要交回上层的错误本身，`ack` 是「该不该给对端补一帧
/// 终结 Ack、补哪枚 token」的判据——原先这两件事捆在同一个 `Err(ShareError)` 里，写 Ack 又排在
/// `?` 前面，格子只能等错误穿过 `handle_stream` 才还得掉（§40 登记的那条边界）。
/// 现在落笔搬到调用方、排在 `drop(permit)` 之后；`None` 表示此刻没有可写的 Ack（对端已收不到、
/// 或本来就是本机存储错），保持原「不补写」的处置不变。
struct FileFailure {
    err: ShareError,
    ack: Option<ShareToken>,
}

impl From<ShareError> for FileFailure {
    fn from(err: ShareError) -> Self {
        Self { err, ack: None }
    }
}

/// 日志用的简短帧标签：只出结构名，不打 peer 原文、不打 bin 字节（64 KiB 的 Debug 转储
/// 对排障无价值，原始串一律只该以 detail 形态进 tracing，P4）。
fn frame_tag(f: &ShareFrame) -> &'static str {
    match f {
        ShareFrame::Bin(_) => "bin-frame",
        ShareFrame::Unknown(_) => "unknown-json-frame",
        ShareFrame::Msg(m) => msg_tag(m),
    }
}

fn msg_tag(m: &ShareMsg) -> &'static str {
    match m {
        ShareMsg::Hello { .. } => "hello",
        ShareMsg::ShareMeta { .. } => "share-meta",
        ShareMsg::End => "end",
        ShareMsg::ResumeFor { .. } => "resume-for",
        ShareMsg::Resume { .. } => "resume",
        ShareMsg::Ack { .. } => "ack",
        ShareMsg::Bye { .. } => "bye",
    }
}

/// 分享面默认端口常量再导出（app/osctl 组地址用，避免各处写 7443）。
pub const PORT: u16 = SHARE_PORT;
