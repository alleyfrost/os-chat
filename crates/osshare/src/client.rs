//! 拨号侧发送（spec §4.3）。一连接一 attempt；checksum 只允许一次整传重传。

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use osnet::control::LocalInfo;
use osnet::transport::{BoxedRead, BoxedWrite, Transport};
use osshare_proto::{
    KnownShareItem, ShareFrame, ShareItem, ShareMsg, ShareToken, MAX_CHUNK, PROTO_VERSION,
};

use crate::error::ShareError;
use crate::store::now_ms;
use crate::wire::{chunk_buf, recv_frame, send_bin, send_msg, Timeouts};

/// 进度回调节律：每 4 片（≈256KiB）一次，配合 outbox 的 100ms 节流满足 ≤10Hz（spec §6）。
pub const PROGRESS_EVERY_CHUNKS: u64 = 4;

/// 全 crate id 单点：uuidv7（幂等键，spec §4.2）。
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 一次流式读同时拿 size 与 sha256：入队时算一次，退避重发不再重算（spec §5.2）。
/// 改造这里的阻塞 IO（spawn_blocking 之类）时保持流式、不许退回整读——G7 内存门与
/// `server.rs` 的续传前缀哈希、本文件 `stream_file` 是同一条预算，只改一处等于没改。
pub async fn hash_file(path: &Path) -> Result<(u64, String), ShareError> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| ShareError::io(e.kind(), format!("open {}: {e}", path.display())))?;
    let mut buf = chunk_buf();
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    loop {
        let n = std::io::Read::read(&mut file, &mut buf)
            .map_err(|e| ShareError::io(e.kind(), format!("read {}: {e}", path.display())))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex(&hasher.finalize())))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Text { id: String, body: String },
    File { id: String, name: String, path: String, total_size: u64, sha256: String },
}

impl Job {
    pub fn text(body: impl Into<String>) -> Self {
        Job::Text { id: new_id(), body: body.into() }
    }

    /// 从本机路径建文件任务（入队即哈希）。
    pub async fn file(path: &Path) -> Result<Self, ShareError> {
        let (size, sha256) = hash_file(path).await?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "unnamed".to_string());
        Ok(Job::File {
            id: new_id(),
            name,
            path: path.to_string_lossy().to_string(),
            total_size: size,
            sha256,
        })
    }

    pub fn id(&self) -> &str {
        match self {
            Job::Text { id, .. } | Job::File { id, .. } => id,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Job::Text { .. } => "text",
            Job::File { .. } => "file",
        }
    }

    pub fn item(&self) -> ShareItem {
        match self {
            Job::Text { body, .. } => {
                ShareItem::Known(KnownShareItem::Text { body: body.clone() })
            }
            Job::File { name, total_size, sha256, .. } => ShareItem::Known(KnownShareItem::File {
                name: name.clone(),
                size: *total_size,
                sha256: sha256.clone(),
            }),
        }
    }

    pub fn total_size(&self) -> u64 {
        match self {
            Job::Text { body, .. } => body.len() as u64,
            Job::File { total_size, .. } => *total_size,
        }
    }

    pub fn sha256_opt(&self) -> Option<String> {
        match self {
            Job::Text { .. } => None,
            Job::File { sha256, .. } => Some(sha256.clone()),
        }
    }
}

/// 服务端 Ack 的本地快照（不跨 IPC，仅 client → outbox 传话）。
#[derive(Clone, Copy, Debug)]
struct Ack {
    ok: bool,
    already_had: bool,
    token: Option<ShareToken>,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub id: String,
    pub ok: bool,
    pub already_had: bool,
    pub token: Option<ShareToken>,
    /// 本次 attempt 协商到的续传起点（0 = 整传）。
    pub resumed_from: u64,
    /// 本次 attempt 实际发出的字节（文本 = body 长度）。
    pub bytes_sent: u64,
}

impl Report {
    fn acked(id: &str, a: Ack, resumed_from: u64, bytes_sent: u64) -> Self {
        Self {
            id: id.to_string(),
            ok: a.ok,
            already_had: a.already_had,
            token: a.token,
            resumed_from,
            bytes_sent,
        }
    }
}

pub struct ShareClient {
    transport: Arc<dyn Transport>,
    local: LocalInfo,
    to: Timeouts,
}

impl ShareClient {
    pub fn new(transport: Arc<dyn Transport>, local: LocalInfo, to: Timeouts) -> Self {
        Self { transport, local, to }
    }

    pub async fn send(&self, dst: SocketAddr, job: &Job) -> Result<Report, ShareError> {
        self.send_with(dst, job, |_| {}).await
    }

    /// checksum 失配 → 接收端已删 tmp → 换新连接整传重传一次，再失败就认（spec §4.4）。
    pub async fn send_with<F: FnMut(u64) + Send>(
        &self,
        dst: SocketAddr,
        job: &Job,
        mut progress: F,
    ) -> Result<Report, ShareError> {
        let mut out = self.attempt(dst, job, &mut progress).await;
        if rejected_checksum(&out) {
            out = self.attempt(dst, job, &mut progress).await;
        }
        out
    }

    /// 订正（Task 7）：brief 原样在 `attempt`/`stream_file` 里把进度类型写成
    /// `&mut dyn FnMut(u64)`——trait object 不是 `Send`，`send_with` 的 future 因此整体
    /// 不 `Send`，outbox 无法把一次传输 `tokio::spawn` 进 Send 任务（future cannot be sent）。
    /// 改回泛型 + `Send` 约束；`send_with` 对外签名本来就是泛型，call site 无一受影响。
    async fn attempt<F: FnMut(u64) + Send>(
        &self,
        dst: SocketAddr,
        job: &Job,
        progress: &mut F,
    ) -> Result<Report, ShareError> {
        // 两半持有到本函数末尾：A9 禁止提前 drop 写半，也绝不 shutdown。
        let (mut r, mut w) = self
            .transport
            .dial(dst, self.to.dial)
            .await
            .map_err(|e| ShareError::osnet(&e))?;
        send_msg(
            &mut w,
            self.to.write,
            &ShareMsg::Hello {
                proto: PROTO_VERSION,
                hostname: self.local.hostname.clone(),
                display_name: self.local.display_name.clone(),
            },
        )
        .await?;
        send_msg(
            &mut w,
            self.to.write,
            &ShareMsg::ShareMeta {
                id: job.id().to_string(),
                item: job.item(),
                total_size: job.total_size(),
                sha256: job.sha256_opt(),
                created_at: now_ms() as u64,
            },
        )
        .await?;

        match job {
            Job::Text { .. } => {
                send_msg(&mut w, self.to.write, &ShareMsg::End).await?;
                let ack = self.read_ack(&mut r).await?;
                progress(job.total_size());
                Ok(Report::acked(job.id(), ack, 0, job.total_size()))
            }
            Job::File { id, path, total_size, .. } => {
                let first = self.read_ack(&mut r).await?;
                if first.already_had || !first.ok {
                    return Ok(Report::acked(job.id(), first, 0, 0));
                }
                send_msg(&mut w, self.to.write, &ShareMsg::ResumeFor { id: id.clone() }).await?;
                let offset = match recv_frame(&mut r, self.to.idle).await? {
                    Some(ShareFrame::Msg(ShareMsg::Resume { offset })) => offset,
                    other => {
                        return Err(ShareError::token(
                            ShareToken::SendClosed,
                            format!("resume negotiation on {id}: {other:?}"),
                        ))
                    }
                };
                if offset > *total_size {
                    return Err(ShareError::token(
                        ShareToken::StorageIo,
                        format!("offset {offset} over total {}", total_size),
                    ));
                }
                let sent = self
                    .stream_file(&mut w, Path::new(path), *total_size, offset, progress)
                    .await?;
                send_msg(&mut w, self.to.write, &ShareMsg::End).await?;
                let ack = self.read_ack(&mut r).await?;
                Ok(Report::acked(job.id(), ack, offset, sent))
            }
        }
    }

    /// 从 offset 起把剩余字节按 ≤MAX_CHUNK 分片推出去。
    /// 分片即内存预算：改造这里的阻塞 IO 时同样保持逐片读，不许一次整读源文件
    /// （与 `hash_file`、`server.rs` 的前缀哈希三处同源）。
    async fn stream_file<F: FnMut(u64) + Send>(
        &self,
        w: &mut BoxedWrite,
        path: &Path,
        total_size: u64,
        offset: u64,
        progress: &mut F,
    ) -> Result<u64, ShareError> {
        let mut file = std::fs::File::open(path)
            .map_err(|e| ShareError::io(e.kind(), format!("open {path:?}: {e}")))?;
        if offset > 0 {
            use std::io::Seek;
            file.seek(std::io::SeekFrom::Start(offset))
                .map_err(|e| ShareError::io(e.kind(), format!("seek {offset} on {path:?}: {e}")))?;
        }
        let mut buf = chunk_buf();
        let mut left = total_size - offset;
        let mut sent = 0u64;
        let mut since = 0u64;
        while left > 0 {
            let want = left.min(MAX_CHUNK as u64) as usize;
            std::io::Read::read_exact(&mut file, &mut buf[..want]).map_err(|e| {
                // 源文件在入队后被改小：绝不送半个文件出去，直接判本机存储错
                ShareError::io(e.kind(), format!("source shrank: {path:?} needs {want} more"))
            })?;
            send_bin(w, self.to.write, &buf[..want]).await?;
            left -= want as u64;
            sent += want as u64;
            since += 1;
            if since >= PROGRESS_EVERY_CHUNKS || left == 0 {
                progress(offset + sent);
                since = 0;
            }
        }
        Ok(sent)
    }

    async fn read_ack(&self, r: &mut BoxedRead) -> Result<Ack, ShareError> {
        match recv_frame(r, self.to.idle).await? {
            Some(ShareFrame::Msg(ShareMsg::Ack { ok, already_had, error })) => {
                Ok(Ack { ok, already_had, token: error })
            }
            Some(other) => Err(ShareError::token(
                ShareToken::SendClosed,
                format!("expected Ack, got {other:?}"),
            )),
            None => Err(ShareError::token(ShareToken::SendClosed, "peer closed before Ack")),
        }
    }
}

fn rejected_checksum(out: &Result<Report, ShareError>) -> bool {
    match out {
        Ok(rep) => !rep.ok && rep.token == Some(ShareToken::Checksum),
        Err(e) => e.token == ShareToken::Checksum,
    }
}
