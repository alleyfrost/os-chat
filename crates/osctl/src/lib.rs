//! osctl 库入口：仅暴露 `store`（tests/store.rs 集成测试消费）；
//! create/join/code 子命令在 main.rs（Task 8 的 serve/peers/ping 亦归此 crate）。

pub mod store;
