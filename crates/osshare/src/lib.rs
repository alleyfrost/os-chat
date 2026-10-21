//! osshare：分享闭环纯库——帧协议落地、inbox/outbox 存储、服务端/客户端、退避冲刷。
//! 依赖方向：osshare → osnet → easytier；本 crate 不得出现 axum / Tauri（spec §2）。

pub mod client;
pub mod config;
pub mod durability;
pub mod error;
pub mod onboard;
pub mod outbox;
pub mod plane;
pub mod server;
pub mod store;
pub mod wire;

pub use client::{hash_file, new_id, Job, Report, ShareClient};
pub use config::{data_dir, SavedConfig, CONFIG_FILE};
pub use error::{user_copy, ShareError};
pub use onboard::{create, join, refresh_code, revoke_code, Created};
pub use outbox::{
    is_terminal, job_from_row, Outbox, PeerResolver, RosterResolver, StateEvent, Target,
};
pub use plane::{friendly_osnet, net_parts, normalize_ipv4, share_local_info, NetParts, SharePlane};
pub use store::{now_ms, InboxRow, Opened, OutRow, OutState, Store};
pub use wire::{chunk_buf, recv_frame, send_bin, send_msg, Timeouts, MAX_CONCURRENT_TRANSFERS};
