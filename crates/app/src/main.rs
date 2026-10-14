//! bin 只是桌面入口：装配（Builder + generate_context!）在 `app::run`（lib.rs）。
//! Android 的 JNI 入口只能出生在编进 cdylib 的那个 crate 里，所以 `run` 上挂了
//! `#[cfg_attr(mobile, tauri::mobile_entry_point)]`——桌面 bin 这边不激活那条 attr，
//! 转调 `app::run()` 的语义与搬动前逐字一致。本 bin 存在的意义只剩：桌面启动入口 +
//! `windows_subsystem` 属性（release 免弹 cmd 窗）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    app::run();
}
