use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use easytier::instance::factory::NativeCoreInstance;
use easytier_core::gateway::{DataPlaneTcpListener, DataPlaneTcpStream};

use crate::error::{classify_dataplane, OsnetError};

pub type BoxedRead = Box<dyn tokio::io::AsyncRead + Unpin + Send>;
pub type BoxedWrite = Box<dyn tokio::io::AsyncWrite + Unpin + Send>;
pub type BoxedListener = Box<dyn Listener + Send>;

#[async_trait]
pub trait Listener: Send {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError>;
}

#[async_trait]
pub trait Transport: Send + Sync + 'static {
    async fn dial(
        &self,
        dst: SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedRead, BoxedWrite), OsnetError>;
    async fn bind(&self, port: u16, timeout: Duration) -> Result<BoxedListener, OsnetError>;
}

/// dataplane 流 newtype：拆分出口为 BoxedRead/BoxedWrite 两半（Interfaces 约定）。
/// ⚠️ A9 上游约束：tokio_smoltcp TcpStream 无 Drop-close——拆出的两半必须各自持有到
/// decode 返回/写侧 shutdown 完成后才可释放，否则对端 shutdown() 卡 ~60s（见 tests/dataplane.rs:55-66 实测注释）。
pub struct Stream(DataPlaneTcpStream);

impl Stream {
    pub fn new(inner: DataPlaneTcpStream) -> Self {
        Self(inner)
    }
    pub fn into_split(self) -> (BoxedRead, BoxedWrite) {
        split_stream(self.0)
    }
}

fn split_stream(s: DataPlaneTcpStream) -> (BoxedRead, BoxedWrite) {
    let (r, w) = tokio::io::split(s); // (ReadHalf, WriteHalf) —— M0 carry-over 顺序结论
    (Box::new(r), Box::new(w))
}

pub struct DataPlaneListener(DataPlaneTcpListener);

#[async_trait]
impl Listener for DataPlaneListener {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        // accept 返回 (stream, SocketAddr)：tcp.rs:76 实测（node.rs:100 实证）
        let (s, _peer) = self.0.accept().await.map_err(classify_io)?;
        Ok(split_stream(s))
    }
}

fn classify_io(e: std::io::Error) -> OsnetError {
    OsnetError::Timeout(format!("io error: {e}")) // 流层 io 错多为停滞/黑洞族（M0 表 3）
}

pub struct DataplaneTransport {
    inst: Arc<NativeCoreInstance>,
}

impl DataplaneTransport {
    pub fn new(inst: Arc<NativeCoreInstance>) -> Self {
        Self { inst }
    }
}

#[async_trait]
impl Transport for DataplaneTransport {
    async fn dial(
        &self,
        dst: SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let s = self
            .inst
            .data_plane_tcp_connect(dst, timeout)
            .await
            .map_err(|e| classify_dataplane(&e))?;
        Ok(split_stream(s))
    }
    async fn bind(&self, port: u16, timeout: Duration) -> Result<BoxedListener, OsnetError> {
        let l = self
            .inst
            .data_plane_tcp_bind(port, timeout)
            .await
            .map_err(|e| classify_dataplane(&e))?;
        Ok(Box::new(DataPlaneListener(l)))
    }
}

/// 纯 TCP 传输：控制协议自测通道（tests/control_tcp.rs 回环），
/// 同时兑现 P2「传输可替换」——Transport 接口不绑死 dataplane。
pub struct TcpTransport;

impl TcpTransport {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TcpTransport {
    fn default() -> Self {
        Self::new()
    }
}

struct TcpListener(tokio::net::TcpListener);

#[async_trait]
impl Listener for TcpListener {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let (s, _peer) = self.0.accept().await.map_err(classify_tcp_io)?;
        let (r, w) = s.into_split();
        Ok((Box::new(r), Box::new(w)))
    }
}

/// TCP 直连错误分类：拒绝/寻址失败=即时不可达（对齐 NoOverlayRoute 语义），
/// 其余按停滞族归 Timeout（M0 表 3 口径，ruling 3 不重分桶）。
fn classify_tcp_io(e: std::io::Error) -> OsnetError {
    match e.kind() {
        std::io::ErrorKind::ConnectionRefused
        | std::io::ErrorKind::AddrNotAvailable
        | std::io::ErrorKind::NetworkUnreachable
        | std::io::ErrorKind::HostUnreachable => OsnetError::Unreachable(format!("tcp io: {e}")),
        _ => OsnetError::Timeout(format!("tcp io: {e}")),
    }
}

#[async_trait]
impl Transport for TcpTransport {
    async fn dial(
        &self,
        dst: SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let s = tokio::time::timeout(timeout, tokio::net::TcpStream::connect(dst))
            .await
            .map_err(|_| OsnetError::Timeout(format!("dial {dst}: timed out")))?
            .map_err(classify_tcp_io)?;
        let (r, w) = s.into_split();
        Ok((Box::new(r), Box::new(w)))
    }
    async fn bind(&self, port: u16, timeout: Duration) -> Result<BoxedListener, OsnetError> {
        let addr = SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
        let l = tokio::time::timeout(timeout, tokio::net::TcpListener::bind(addr))
            .await
            .map_err(|_| OsnetError::Timeout(format!("bind {addr}: timed out")))?
            .map_err(classify_tcp_io)?;
        Ok(Box::new(TcpListener(l)))
    }
}
