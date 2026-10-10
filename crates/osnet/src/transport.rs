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
