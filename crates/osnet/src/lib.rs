//! osnet：easytier v2.7.0 网桥——配置生成、错误映射、实例生命周期、Transport 抽象。

pub mod config;
pub mod error;
pub mod instance;
pub mod transport;

pub use config::OsnetConfig;
pub use error::{classify_dataplane, OsnetError};
pub use instance::NetworkInstance;
pub use transport::{
    BoxedListener, BoxedRead, BoxedWrite, DataPlaneListener, DataplaneTransport, Listener, Stream,
    Transport,
};
