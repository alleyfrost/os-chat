//! app：Tauri 主窗的 Rust 侧。逻辑全在 lib（bin 只装 Builder），理由见计划「裁决 1」：
//! `tauri::generate_context!` 在编译期读 frontendDist，把逻辑放 lib 才能让
//! `cargo test -p app --lib` 不依赖前端产物。
//!
//! 依赖方向（spec §2）：app → osshare → osnet → easytier。Tauri 依赖只出现在本 crate。
//! IPC 契约（spec §6）：13 条命令 + 4 类事件；Rust 侧是唯一事实源，Vue 不轮询。

pub mod commands;
pub mod dto;
pub mod lan;
pub mod state;
pub mod supervisor;

// 后续任务逐个打开：
// （Task 4 打开 commands 的第一条 circle_status；Task 5 补满 13 条——commands 已打开。）
