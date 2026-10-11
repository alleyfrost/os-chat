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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
use crate::wire::{recv_frame, send_msg, Timeouts, MAX_CONCURRENT_TRANSFERS};

/// 新收件条目事实（app `inbox#new` 事件、osctl 契约行的同源结构）。
#[derive(Clone, Debug)]
pub struct InboxNew {
    pub id: String,
    pub kind: String,
    pub from_hostname: String,
    pub from_display: String,
    pub size: i64,
    pub blob_path: Option<String>,
}

pub struct ShareServer {
    store: Arc<Store>,
    to: Timeouts,
    events: broadcast::Sender<InboxNew>,
    permits: Arc<tokio::sync::Semaphore>,
    stopped: Arc<AtomicBool>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl ShareServer {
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
            stopped: Arc::new(AtomicBool::new(false)),
            handles: Mutex::new(Vec::new()),
        });
        let s = this.clone();
        let h = tokio::spawn(async move { s.accept_loop(transport, port).await });
        this.handles.lock().unwrap().push(h);
        this
    }

    pub fn subscribe(&self) -> broadcast::Receiver<InboxNew> {
        self.events.subscribe()
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        // permit 表无需释放：任务 abort 后 permit 随 Arc<Semaphore> 存活至下一轮 start。
        for h in self.handles.lock().unwrap().drain(..) {
            h.abort();
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    async fn accept_loop(self: Arc<Self>, transport: Arc<dyn Transport>, port: u16) {
        loop {
            if self.stopped() {
                return;
            }
            // bind 失败（实例未就绪/端口占用）按 idle 为节律重试——与 osnet 控制面同形。
            let listener = match transport.bind(port, self.to.dial).await {
                Ok(l) => l,
                Err(e) => {
                    tracing::warn!("share bind {port}: {e}");
                    tokio::time::sleep(self.to.dial).await;
                    continue;
                }
            };
            let mut listener = listener;
            loop {
                if self.stopped() {
                    return;
                }
                match listener.accept().await {
                    Ok((r, w)) => {
                        let s = self.clone();
                        let h = tokio::spawn(async move { s.handle_stream(r, w).await });
                        self.handles.lock().unwrap().push(h);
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
        // 许可：超出 8 路直接 busy 快速失败，不排队不占内存。
        let Ok(permit) = self.permits.clone().try_acquire_owned() else {
            let _ = self.ack(&mut w, false, false, Some(ShareToken::Busy)).await;
            return;
        };
        // 握手
        let hostname;
        let display;
        match recv_frame(&mut r, self.to.idle).await {
            Ok(Some(ShareFrame::Msg(ShareMsg::Hello { proto, hostname: h, display_name: d }))) => {
                if proto != PROTO_VERSION || h.is_empty() {
                    let token = if h.is_empty() { ShareToken::SendClosed } else { ShareToken::ProtoMismatch };
                    // 裁决 2：send_msg 先写头后写 body，write-timeout 会留半截帧——
                    // Ack 本身写成功才允许接着发 Bye；Ack 超时则直接结束连接（不再补发任何帧）。
                    if self.ack(&mut w, false, false, Some(token)).await.is_ok() {
                        let _ = send_msg(&mut w, self.to.write, &ShareMsg::Bye { reason: "proto".into() }).await;
                    }
                    drop(permit);
                    return;
                }
                hostname = h;
                display = d;
            }
            other => {
                tracing::debug!("share handshake: {other:?}");
                drop(permit);
                return; // 首帧不是 Hello：通道不可信，直接释放两半
            }
        }
        // ShareMeta
        let meta = match recv_frame(&mut r, self.to.idle).await {
            Ok(Some(ShareFrame::Msg(ShareMsg::ShareMeta { id, item, total_size, sha256, created_at }))) => {
                (id, item, total_size, sha256, created_at)
            }
            other => {
                tracing::debug!("share meta: {other:?}");
                drop(permit);
                return;
            }
        };
        let (id, item, total_size, sha256, created_at) = meta;
        let _ = created_at; // 幂等靠 id，时钟只用于 UI 排序（spec §4.2）

        // 裁决 1：id 是 peer 可控的存储路径组件（`{id}.part`、`blobs/<id>/<name>`），
        // 消毒唯一收口在 Store::check_id。拿到 ShareMeta 就先过闸：非法 id 走既有错误路径
        // Ack{ok:false,error:<token>}（复用既有词表，这里 Store 报 StorageIo），
        // 不入库、不碰任何文件系统路径、不崩。原始 id 只进 tracing（P4）。
        if let Err(e) = Store::check_id(&id) {
            tracing::debug!("share meta id rejected: {e:?}");
            let _ = self.ack(&mut w, false, false, Some(e.token)).await;
            drop(permit);
            return;
        }

        let kind = item.kind().unwrap_or("unknown").to_string();
        let already = self.store.inbox_has(&id).await.unwrap_or(false);

        match &item {
            ShareItem::Known(KnownShareItem::Text { .. }) | ShareItem::Unknown(_) => {
                // 文本/未知 kind：等 End（协议规定 ShareMeta 后即结束帧）
                if !self.expect_end(&mut r).await {
                    drop(permit);
                    return;
                }
                if already {
                    let _ = self.ack(&mut w, true, true, None).await;
                    drop(permit);
                    return;
                }
                let body_len = match &item {
                    ShareItem::Known(KnownShareItem::Text { body }) => body.len() as i64,
                    _ => total_size as i64,
                };
                match self.insert_json(&id, &kind, &hostname, &display, &item, body_len, None).await {
                    Ok(true) => {
                        let _ = self.ack(&mut w, true, false, None).await;
                        self.publish_new(&id, &kind, &hostname, &display, body_len, None);
                    }
                    Ok(false) => {
                        let _ = self.ack(&mut w, true, true, None).await;
                    }
                    Err(e) => {
                        let _ = self.ack(&mut w, false, false, Some(e.token)).await;
                    }
                }
                drop(permit);
                return;
            }
            ShareItem::Known(KnownShareItem::File { name, .. }) => {
                if already {
                    let _ = self.ack(&mut w, true, true, None).await;
                    drop(permit);
                    return; // 已 delivered：不再收字节（spec §4.4）
                }
                if sha256.is_none() {
                    let _ = self.ack(&mut w, false, false, Some(ShareToken::Checksum)).await;
                    drop(permit);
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
                    other => {
                        tracing::debug!("share resume negotiation: {other:?}");
                        drop(permit);
                        return;
                    }
                };
                let out = self
                    .receive_file(&mut r, &mut w, &id, &name, &hostname, &display, &want, want_size, offset, offset == 0)
                    .await;
                match out {
                    Ok((size, path)) => self.publish_new(&id, "file", &hostname, &display, size, Some(path)),
                    Err(e) => tracing::debug!("share transfer {id}: {e}"),
                }
                drop(permit);
                return;
            }
        }
    }

    async fn expect_end(&self, r: &mut BoxedRead) -> bool {
        matches!(recv_frame(r, self.to.idle).await, Ok(Some(ShareFrame::Msg(ShareMsg::End))))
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
        let _ = self.events.send(InboxNew {
            id: id.to_string(),
            kind: kind.to_string(),
            from_hostname: from.to_string(),
            from_display: display.to_string(),
            size,
            blob_path: blob,
        });
    }

    /// BIN 流收完 → 全量 sha256 校验 → tmp rename 进 blobs → 入库 → Ack。
    /// 失配：删 tmp + Ack{checksum}；idle 超时：tmp 原地保留（续传素材）。
    async fn receive_file(
        &self,
        r: &mut BoxedRead,
        w: &mut BoxedWrite,
        id: &str,
        name: &str,
        from: &str,
        display: &str,
        want_sha: &str,
        want_size: u64,
        offset: u64,
        fresh: bool,
    ) -> Result<(i64, String), ShareError> {
        let tmp = self.store.tmp_path(id)?; // id 已过 check_id；Err 只会是更深层装配问题
        let mut file = if fresh {
            std::fs::File::create(&tmp).map_err(|e| ShareError::io(e.kind(), e.to_string()))?
        } else {
            std::fs::OpenOptions::new()
                .append(true)
                .open(&tmp)
                .map_err(|e| ShareError::io(e.kind(), e.to_string()))?
        };
        // 全量校验：续传路径先把 tmp 前缀喂进 hasher，再累加后续 chunk（spec §4.4「诚实原则」）
        let mut hasher = Sha256::new();
        if offset > 0 {
            let prefix = std::fs::read(&tmp).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
            debug_assert_eq!(prefix.len() as u64, offset);
            hasher.update(&prefix);
        }
        let mut received = offset;
        loop {
            match recv_frame(r, self.to.idle).await? {
                Some(ShareFrame::Bin(chunk)) => {
                    received += chunk.len() as u64;
                    if received > want_size {
                        // 超出声明总长：立刻判失配，绝不写进 tmp（防止磁盘浪费与错位）
                        let _ = std::fs::remove_file(&tmp);
                        self.ack(w, false, false, Some(ShareToken::Checksum)).await?;
                        return Err(ShareError::token(ShareToken::Checksum, "stream over total_size"));
                    }
                    hasher.update(&chunk);
                    std::io::Write::write_all(&mut file, &chunk)
                        .map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
                }
                Some(ShareFrame::Msg(ShareMsg::End)) => break,
                Some(other) => {
                    tracing::debug!("unexpected frame mid-transfer: {other:?}");
                    let _ = std::fs::remove_file(&tmp);
                    self.ack(w, false, false, Some(ShareToken::SendClosed)).await?;
                    return Err(ShareError::token(ShareToken::SendClosed, "frame out of order"));
                }
                None => {
                    // 干净 EOF：本传中断，tmp 保留供续传，不发 Ack（对端已收不到）
                    return Err(ShareError::token(ShareToken::SendClosed, "stream ended mid-transfer"));
                }
            }
        }
        std::io::Write::flush(&mut file).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        drop(file);
        let got = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        if got != want_sha || received != want_size {
            let _ = std::fs::remove_file(&tmp);
            self.ack(w, false, false, Some(ShareToken::Checksum)).await?;
            return Err(ShareError::token(
                ShareToken::Checksum,
                format!("sha {got} != {want_sha} (size {received}/{want_size})"),
            ));
        }
        let blob = self.store.blob_path(id, name)?;
        if let Some(parent) = blob.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
        }
        std::fs::rename(&tmp, &blob).map_err(|e| ShareError::io(e.kind(), e.to_string()))?;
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
        if inserted {
            self.ack(w, true, false, None).await?;
        } else {
            self.ack(w, true, true, None).await?;
        }
        Ok((received as i64, path))
    }
}

/// 分享面默认端口常量再导出（app/osctl 组地址用，避免各处写 7443）。
pub const PORT: u16 = SHARE_PORT;
