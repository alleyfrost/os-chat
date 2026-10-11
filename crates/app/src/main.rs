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
    // setup 闭包是 `move`：先克隆一份给它，外层 `state` 留给 RunEvent::Exit（不这么做就是 E0382）。
    // 不许改成「闭包里 app.state::<AppState>()」——收尾句柄=同一个 Arc 内体这件事必须在代码里可见，
    // 否则退出路径静默降级成「只关窗口不收数据面」，单测与 cross_check 都照不出来。
    let setup_state = state.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state.clone())
        .setup(move |app| {
            let window = app.get_webview_window("main").expect("tauri.conf 里没有 main 窗");
            // Linux 两个 cfg 分支都不编译 → window 未使用。这一行比 #[allow(unused)] 诚实。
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
            // 装配在 async_runtime 上跑，setup 本身绝不阻塞（窗口必须先出来）——
            // setup 自己就跑在 tauri 的 async_runtime（多线程 Tokio）上，这里 block_on 会 panic，只许 spawn。
            let h = app.handle().clone();
            let s = setup_state.clone();
            let s2 = setup_state.clone();
            let h2 = h.clone();
            tauri::async_runtime::spawn(async move {
                app::supervisor::bootstrap(s, h).await;
            });
            tauri::async_runtime::spawn(async move {
                app::supervisor::spawn_retry_loop(s2, h2);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app::commands::circle_status,
            app::commands::create_circle,
            app::commands::join_circle,
            app::commands::roster_refresh,
            app::commands::peers,
            app::commands::send_text,
            app::commands::send_file,
            app::commands::inbox_list,
            app::commands::inbox_mark_read,
            app::commands::inbox_delete,
            app::commands::outbox_list,
            app::commands::outbox_retry,
            app::commands::save_to
        ])
        .build(tauri::generate_context!())
        .expect("oschat 构建失败");

    let exit_state = state.clone();
    app.run(move |_handle, event| {
        if let tauri::RunEvent::Exit = event {
            // 裁决 B：独立线程执行 block_on，主线程只等 3s。
            // App::run 把调用线程记为 main_thread_id——绝不能在退出回调里阻塞主线程。
            let (tx, rx) = std::sync::mpsc::channel::<()>();
            let s = exit_state.clone();
            std::thread::spawn(move || {
                tauri::async_runtime::block_on(app::supervisor::shutdown(s));
                let _ = tx.send(());
            });
            if rx
                .recv_timeout(app::supervisor::SHUTDOWN_TIMEOUT)
                .is_err()
            {
                tracing::warn!("收尾超过 3s，直接进入进程退出");
            }
        }
    });
}
