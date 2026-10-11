//! bin 只装 Builder：窗口、插件、capability、退出收尾。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

fn main() {
    // 原始上游证据只进 tracing（spec §9）：dev profile 开 debug，release 走 EnvFilter 默认 warn。
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(if cfg!(debug_assertions) { "debug" } else { "warn" }));
    tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();

    // 数据目录拿不到就直接退出：回落 cwd 会把 oschat.toml 写进「碰巧的当前目录」，
    // 用户下次换目录启动就变成「我明明建过圈子怎么没了」。这属于不可恢复的启动前提。
    let dir = match osshare::config::data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("无法确定数据目录，app 无法启动：{e}");
            std::process::exit(1);
        }
    };
    let state = app::state::AppState::new(dir);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state.clone())
        .setup(move |app| {
            let window = app.get_webview_window("main").expect("tauri.conf 里没有 main 窗");
            // Linux 两个 cfg 分支都不编译 → window 未使用。这一行比 #[allow(unused)] 诚实：
            // 骨架期 window 确实只在 macos/windows 用，Task 4 起 setup 整段会被替换。
            let _ = &window;
            // 玻璃底座：macOS 系统 vibrancy（spec §7）。失败只记 tracing，不弹错误框——
            // 观感退化比起不来强。Linux 走 CSS 深灰渐变（glass.css 的 data-platform 分支）。
            #[cfg(target_os = "macos")]
            if let Err(e) = window_vibrancy::apply_vibrancy(
                &window,
                window_vibrancy::NSVisualEffectMaterial::UnderWindowBackground,
                Some(window_vibrancy::NSVisualEffectState::Active),
                Some(18.0),
            ) {
                tracing::warn!("vibrancy 未生效（窗口仍可用）：{e}");
            }
            #[cfg(target_os = "windows")]
            if let Err(e) = window_vibrancy::apply_acrylic(&window, Some((18, 18, 18, 125))) {
                tracing::warn!("acrylic 未生效：{e}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![circle_status_placeholder])
        .build(tauri::generate_context!())
        .expect("oschat 构建失败");

    app.run(|_handle, event| {
        if let tauri::RunEvent::Exit = event {
            // Task 4 换成 supervisor::shutdown（收尾次序：outbox → server → prune → osnet）。
            tracing::info!("窗口关闭，进程退出");
        }
    });
}

/// Task 2 的占位命令：只为证明「前端 → IPC → Rust」这条链通了。Task 4 删除。
#[tauri::command]
fn circle_status_placeholder() -> Result<String, String> {
    Ok("skeleton".to_string())
}
