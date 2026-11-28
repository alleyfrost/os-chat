//! osctl 库入口。
//!
//! M2 Task 2：本地存储层（SavedConfig/oschat.toml 0600、数据目录 0700）已上移到
//! `osshare::config`，app 与 osctl 共用同一份圈子凭证（spec §2）；
//! 本 crate 不再有 `store` 模块，tests/store.rs 亦随代码搬到 `crates/osshare/tests/config.rs`。
//! 入网 create/join/code 的 HTTP 面已上移到 osshare::onboard（Plan B Task 1）。
