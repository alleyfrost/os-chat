//! M5 局域网面：发现（UDP）+ 直连（TCP）+ 互联好友表。
//! 与圈子数据面（osnet/easytier）物理隔离：自己的 0.0.0.0 套接字，不经 Transport 抽象
//! （osnet TcpTransport 只绑 localhost，语义也不同——这里对端是局域网上的陌生机器）。

pub mod proto;
pub mod friends;
