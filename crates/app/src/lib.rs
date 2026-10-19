//! app：Tauri 主窗的 Rust 侧。装配也在 lib（Builder + `tauri::generate_context!` 都在 `run()` 里，
//! bin 只转调它）——Android 的 JNI 入口必须由**被编进 cdylib 的那个 crate** 出生，
//! 装配留在 bin 时 `libapp.so` 一个 `Java_*` 符号都没有（M3a Task 2 round 1 的堵点）。
//! 计划「裁决 1」的理由仍然成立：`tauri::generate_context!` 只在开了 `custom-protocol` 时才读
//! frontendDist，`cargo test -p app --lib` 不开该 feature，所以 lib 测试不依赖前端产物。
//!
//! 依赖方向（spec §2）：app → osshare → osnet → easytier。Tauri 依赖只出现在本 crate。
//! IPC 契约（spec §6）：13 条命令 + 4 类事件；Rust 侧是唯一事实源，Vue 不轮询。

// 搬自 main.rs 的装配体里的 `app::state::…` / `app::commands::…` / `app::supervisor::…` 这类路径，
// 在 bin 时代指的是外部 `app` lib crate；搬进 lib 之后它们指自身，需要 self 别名——这一行是 MOVE 的
// 唯一新增，函数体一字未改。
extern crate self as app;

pub mod commands;
pub mod desktop;
pub mod dto;
pub mod lan;
pub mod logcat;
pub mod platform;
pub mod state;
pub mod supervisor;

// 后续任务逐个打开：
// （Task 4 打开 commands 的第一条 circle_status；Task 5 补满 13 条——commands 已打开。）

use tauri::Manager;

/// dev 默认 filter：**必须**把 easytier 压到 warn（或不出现）。
/// easytier 2.7 的 `sync_route_info` DEBUG 行 Debug-print 整个 `NetworkIdentity`，
/// 里面 `network_secret: Some("…")` 就是 oschat.toml 里那份 circle secret 的明文。
/// 用户级 standing rule：secret/device_token 绝不进日志。测试钉这条字符串的口径（`dev_filter_hygiene`）。
/// release 走裸 `"warn"`，一切低于 warn 都不打；`RUST_LOG` 覆盖是用户显式 opt-in，注释里写清风险。
pub const DEV_DEFAULT_FILTER: &str = "warn,osnet=debug,osshare=debug,app=debug";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 见 DEV_DEFAULT_FILTER 顶注——那条注释是这条日志门的全部原因，改这里之前先读它。
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| {
            tracing_subscriber::EnvFilter::new(if cfg!(debug_assertions) { DEV_DEFAULT_FILTER } else { "warn" })
        });
    // Android：stderr 是黑洞，logcat 取不到证据——同一 filter 挂 logcat writer（spec §3.2）。
    // EnvFilter 是唯一闸，F-3 卫生口径跨平台不变（dev_filter_hygiene 钉的字符串两条分支共用）。
    // registry() + .with(layer) 需要 Subscriber trait 在 scope——use 只能落在块里。
    #[cfg(target_os = "android")]
    {
        use tracing_subscriber::prelude::*;
        tracing_subscriber::registry()
            .with(filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_target(true)
                    .with_writer(app::logcat::LogcatMakeWriter::default()),
            )
            .init();
    }
    #[cfg(not(target_os = "android"))]
    tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();

    // —— 数据目录与 AppState（M3a spec §3.1）。桌面语句文本逐字保留，只是各贴了一条 cfg 属性（C-7 的语法代价）——
    // 数据目录拿不到就直接退出：回落 cwd 会把 oschat.toml 写进「碰巧的当前目录」，
    // 用户下次换目录启动就变成「我明明建过圈子怎么没了」。这属于不可恢复的启动前提。
    #[cfg(not(target_os = "android"))]
    let dir = match osshare::config::data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("无法确定数据目录，app 无法启动：{e}");
            std::process::exit(1);
        }
    };
    #[cfg(not(target_os = "android"))]
    let state = app::state::AppState::new(dir);
    // setup 闭包是 `move`：先克隆一份给它，外层 `state` 留给 RunEvent::Exit（不这么做就是 E0382）。
    // 不许改成「闭包里 app.state::<AppState>()」——收尾句柄=同一个 Arc 内体这件事必须在代码里可见，
    // 否则退出路径静默降级成「只关窗口不收数据面」，单测与 cross_check 都照不出来。
    #[cfg(not(target_os = "android"))]
    let setup_state = state.clone();

    // Android：AppHandle 之前没有数据目录可用（dirs::config_dir()==None，path resolver 又要
    // Activity 上下文），AppState 的创建因此入 setup。可见性纪律**换形态不换内容**：
    // setup 把句柄显式克隆进 exit_slot，run 闭包从槽里取出它做收尾句柄——不是 app.state::<AppState>() 二次查表。
    #[cfg(target_os = "android")]
    let exit_slot: std::sync::Arc<std::sync::Mutex<Option<app::state::AppState>>> =
        Default::default();
    #[cfg(target_os = "android")]
    let slot_for_run = exit_slot.clone();

    // Android 在 builder 之前没有 state 可 manage（句柄在 setup 里才出生）；桌面照旧。
    // 桌面链逐字不动；`#[cfg]` 只能这样贴在 let 语句上——方法链的一段不接受属性（rustc 实测）。
    // M3b（spec §3）：Android 多挂一个本地插件承担前台服务与消息通知；桌面 builder 一字不动，
    // 因为那两条命令在桌面是 no-op——挂上去只是把不存在的 Kotlin 类名塞进注册表。
    // M3c（spec §3）：再挂一个 SharePlugin——分享 intent 由框架派发到插件，桌面同样没有这个类。
    #[cfg(not(target_os = "android"))]
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state.clone());
    #[cfg(target_os = "android")]
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(crate::platform::init())
        .plugin(crate::platform::share_init());

    let app = builder
        .setup(move |app| {
            #[cfg(target_os = "android")]
            let state = {
                let dir = match app.path().app_data_dir() {
                    Ok(d) => d,
                    Err(e) => {
                        tracing::error!("无法确定数据目录，app 无法启动：{e}");
                        std::process::exit(1);
                    }
                };
                // app_data_dir() 不建目录；桌面 data_dir() 也只拼路径（Store::open 按需建）。
                // Android 目录在 /data/data 下，预建零成本；建不出来同样按启动前提炸处理。
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    tracing::error!("数据目录建不出来，app 无法启动：{e}");
                    std::process::exit(1);
                }
                let s = app::state::AppState::new(dir);
                app.manage(s.clone());
                *exit_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
                s
            };
            #[cfg(not(target_os = "android"))]
            let state = setup_state.clone();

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
            let s = state.clone();
            let s2 = state.clone();
            let h2 = h.clone();
            tauri::async_runtime::spawn(async move {
                // M5 Task 6：启动序收敛进 launch（开库→LAN 面→bootstrap→首扫），
                // 重试环独立保留——它只依赖 state 的门，与 launch 串行段无交叉。
                app::supervisor::launch(s, h).await;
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
            app::commands::rename_device,
            app::commands::leave_circle,
            app::commands::code_refresh,
            app::commands::roster_refresh,
            app::commands::peers,
            app::commands::circle_kick,
            app::commands::send_text,
            app::commands::send_file,
            app::commands::inbox_list,
            app::commands::inbox_mark_read,
            app::commands::inbox_delete,
            app::commands::outbox_list,
            app::commands::outbox_retry,
            app::commands::outbox_cancel,
            app::commands::save_to,
            app::commands::save_to_media,
            app::commands::pending_share,
            app::commands::lan_scan,
            app::commands::lan_peers,
            app::commands::lan_interconnect,
            app::commands::lan_unfriend,
            app::commands::lan_send_text,
            app::commands::lan_send_file,
            app::commands::lan_accept_pending,
            app::commands::lan_reject_pending,
            app::commands::lan_invite,
        ])
        .build(tauri::generate_context!())
        .expect("oschat 构建失败");

    #[cfg(not(target_os = "android"))]
    let exit_state = state.clone();
    app.run(move |handle, event| {
        // §7.3(b)：set_keep_alive 的既有三个调用点（装配轮 supervisor::bootstrap、退圈 commands::leave_circle、
        // 退出 RunEvent::Exit）没有一个是「回到前台」。系统把服务停掉之后（低内存、用户在通知里划掉、
        // 厂商的后台管控），只有用户重新打开 app 这一刻才有第二次机会——缺这一格，常驻通知与数据面的
        // 前台优先级就永久缺席，而界面上没有任何一格会红。
        // 用 WindowEvent::Resumed 而不是 RunEvent::Resumed：后者由 StartCause::Poll 那条控制流驱动
        // （tauri-runtime-wry 把 Poll 直接映射成 RunEvent::Resumed），也就是事件循环被唤醒就发一次，
        // 与在不在前台无关、桌面同样会发——那是轮询不是回前台（本档红线）。
        // 整块必须 cfg：WindowEvent::Resumed 是 #[cfg(mobile)] 的变体，桌面没有这一支。
        #[cfg(target_os = "android")]
        if let tauri::RunEvent::WindowEvent {
            event: tauri::WindowEvent::Resumed,
            ..
        } = event
        {
            // setup 没跑完（槽空）就没有状态可判，跳过这一发——它是防御，不是竞态出口。
            let slot = slot_for_run.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(state) = (*slot).clone() {
                drop(slot);
                crate::platform::set_keep_alive(
                    handle,
                    crate::platform::keep_alive_desired(state.has_hub(), &state.error()),
                );
            }
        }
        if let tauri::RunEvent::Exit = event {
            // M3b（spec §3 调用点 3，裁决 R-2）：收尾开跑这一刻就撤常驻通知。
            // 落在 Exit 分支而不是 supervisor::shutdown——那个函数只有 AppState、没有 AppHandle。
            // 桌面侧是 no-op，所以这一行不分平台。
            crate::platform::set_keep_alive(&handle, false);
            #[cfg(not(target_os = "android"))]
            let s = exit_state.clone();
            // Android：setup 没走完（槽空）就没有装配可收尾——直接 return，不许拿空句柄跑 shutdown。
            // 槽为空只可能是 setup 在写槽之前就 exit(1) 或 panic，所以这条 return 是防御不是竞态出口：
            // 真走到这里，进程要么已经死了，要么压根没有 plane 可收。
            #[cfg(target_os = "android")]
            let s = {
                let slot = slot_for_run.lock().unwrap_or_else(|e| e.into_inner());
                let Some(s) = (*slot).clone() else { return };
                s
            };
            // 裁决 B：独立线程执行 block_on，主线程只等 3s。
            // App::run 把调用线程记为 main_thread_id——绝不能在退出回调里阻塞主线程。
            //
            // §7.3(i) BACK→SIGABRT：JoinHandle 不许丢。原先 `std::thread::spawn` 直接扔掉 handle，
            // 超时即返回 ⇒ run_return 接着返回 ⇒ `__cxa_finalize` 跑静态析构，而 spawn 线程的
            // tokio runtime 仍活着 ⇒ 并发销毁 ⇒ `pthread_mutex_lock on a destroyed mutex` ⇒ SIGABRT。
            // `spawn_blocking_shutdown` 超时后仍 `join()` 等线程收尾——主线程多阻塞一会，换进程不崩。
            let _ = app::supervisor::spawn_blocking_shutdown(
                || tauri::async_runtime::block_on(app::supervisor::shutdown(s)),
                app::supervisor::SHUTDOWN_TIMEOUT,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::DEV_DEFAULT_FILTER;

    /// F-3 的自动门：dev 默认 filter 不许给 easytier 留 debug/info 路径。
    /// 这条 test 钉的是**字符串**——不是运行时行为——因为「`cargo run` 冒烟之后 grep 日志」
    /// 需要一台已入网的真机、SQLite 库、Hub 与 easytier 会话，不适合塞进 CI；
    /// 字符串层面挡住「有人把 default 换回裸 debug」这一类回归，与运行时行为**同源**：
    /// EnvFilter 的解析规则是「target=level，缺 target 就是 default level」，
    /// 所以只要 default ≤ warn 且没有 easytier=debug|info 的显式指令，easytier 的 DEBUG 就进不了日志。
    /// 断言拆成三条，任何一条挂都能立刻指回「改了哪一行」。
    #[test]
    fn dev_filter_hygiene_default_is_not_bare_debug() {
        let bare = DEV_DEFAULT_FILTER
            .split(',')
            .map(str::trim)
            .filter(|d| !d.contains('='))
            .collect::<Vec<_>>();
        assert_eq!(bare.as_slice(), ["warn"], "裸 default 必须是 warn，不能是 debug/info");
    }

    #[test]
    fn dev_filter_hygiene_does_not_lift_easytier() {
        for d in DEV_DEFAULT_FILTER.split(',').map(str::trim) {
            let target = d.split('=').next().unwrap_or("");
            assert!(
                !(target.starts_with("easytier") || target.starts_with("easytier_core") || target.starts_with("easytier_proto")),
                "easytier 系 crate 出现在 dev 默认 filter 里 → {d}"
            );
        }
    }

    #[test]
    fn dev_filter_hygiene_keeps_our_crates_debuggable() {
        // 反过来说：自家三条 crate 必须留在 debug——不然「装配失败/泵的存活」这一类现场诊断都没了。
        // 若哪天 osnet 也被压 warn，U28/U30 的取证就要重新走一遍 F-3 那种「手 grep 才发现」的路。
        for want in ["osnet=debug", "osshare=debug", "app=debug"] {
            assert!(
                DEV_DEFAULT_FILTER.split(',').map(str::trim).any(|d| d == want),
                "dev 默认 filter 少了一条自家 crate 的 debug：{want}"
            );
        }
    }
}
