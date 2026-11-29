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
pub mod device;
pub mod dto;
pub mod joinqr;
pub mod lan;
pub mod logcat;
pub mod platform;
pub mod state;
pub mod supervisor;
pub mod update;

// 后续任务逐个打开：
// （Task 4 打开 commands 的第一条 circle_status；Task 5 补满 13 条——commands 已打开。）

use tauri::Manager;

/// dev 默认 filter：把上游的 DEBUG 压掉（裸 default 是 `warn`）。**它压不住下面那一行 WARN。**
/// 真实成因面按钉住的上游 checkout 复量过：打整枚 `NetworkIdentity` 的是
/// `peers/foreign_network/client.rs` 那一行 **WARN**，而 `PeerConn::get_network_identity()` 把
/// `network_secret` 写死成 `None` ⇒ 这一行没有明文，带得走的是圈子名与摘要那一格（真值）。
/// 用户级 standing rule：secret/device_token 绝不进日志；圈子名与摘要数组由
/// `crates/osnet/tests/archive_hygiene.rs` 拦在档外。要连上游 WARN 一起拦，得用 osctl
/// `filter_spec` 那三条 `easytier*=off` 钉——app 侧没有：§35 裁决不追加到这里，只在（e）那一发的显式 `RUST_LOG` 串里拼。
/// 这条字符串本身由下方 `dev_filter_hygiene` 那组和 `crates/app/tests/log_filter_hygiene.rs` 钉住。
/// release 走裸 `"warn"`，一切低于 warn 都不打；`RUST_LOG` 覆盖是用户显式 opt-in，
/// 且这里不追加任何钉，所以 `RUST_LOG=debug` 会把上面那行连同上游全部 DEBUG 一起放进来。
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
    // 桌面：默认 writer 是 stdout，而 GUI 启动路径（双击 / open / 自启）下 fd1 就是 /dev/null——
    // 日志会一条不剩，且「日志里根本没这一发」与「这一发没发生」长得一模一样（M4h §3.1 的拒绝面靠它做旁证）。
    // stderr 在同样的启动路径下仍能被 `open --stderr <文件>` 接住。
    // ANSI 也必须显式关掉：它的默认只看 feature 与 NO_COLOR、不看 writer 是不是终端，
    // 而这一档的载体是文件——实测 344/356 行裹着转义码，探针与人读到的都是噪音。
    #[cfg(not(target_os = "android"))]
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_ansi(false)
        .with_writer(std::io::stderr)
        .init();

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
    // `#[cfg]` 只能这样贴在 let 语句上——方法链的一段不接受属性（rustc 实测）。
    // M3b（spec §3）：Android 多挂一个本地插件承担前台服务与消息通知；桌面不挂它们，
    // 因为那两条命令在桌面是 no-op——挂上去只是把不存在的 Kotlin 类名塞进注册表。
    // M3c（spec §3）：再挂一个 SharePlugin——分享 intent 由框架派发到插件，桌面同样没有这个类。
    // M4g（spec §3–§4）：桌面这条链长出常驻面四件事（单实例、关窗即隐藏、托盘菜单、托盘左键）；
    // Android 这条链一字不动——那三条插件本身就是 target 专属依赖（Cargo.toml），android 根本不编译它们。
    #[cfg(not(target_os = "android"))]
    let builder = tauri::Builder::default()
        // 单实例排在其它插件**之前**——这是上游 `single_instance::Builder::build` 顶注的原话
        // （「plugins run in the order they were added and a second instance must be detected before
        // the rest of your setup runs」）。顺序在这里真正决定的是**其它插件的 setup 会不会先跑**：
        // 插件初始化在 `Builder::build`（tauri-2.12.3/src/app.rs:2607），而窗与我们的 setup 都在
        // 之后的 Ready 回调里（同文件 2687-2698），所以无论排第几，第二实例都抢不到建窗那一步——
        // 它认出同类后直接 `std::process::exit(0)`（platform_impl/macos.rs:28）。
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            // 这一发 debug 是给 U102 留读数的：回调只在**第一个**实例里跑，日志命中就证明
            // 「第二个进程把控制权交了过来」，而不是只有肉眼看得到的一次置顶。
            tracing::debug!("单实例：第二实例已交出控制权，唤回主窗");
            reveal_main_window(app);
        }))
        // 桌面通知（M4g spec §5）：发射点在 Rust 侧的事件泵（platform::notify_new_message），
        // 不在前端——常驻面成立的前提就是「窗可能是隐藏的」，通知不能依赖一个用户正要关掉的载体。
        // 只挂桌面这条链：Android 已有 Kotlin 渠道（MESSAGES_CHANNEL），两边都挂就是同一条收件发两次。
        .plugin(tauri_plugin_notification::init())
        // 开机自启（M4g spec §6）：注册就是 `autolaunch()` 的前置条件——`ManagerExt::autolaunch`
        // 内部是 `state::<AutoLaunchManager>()`，插件没挂上时那两条命令会直接 panic。
        // macOS 走默认的 LaunchAgent（写 ~/Library/LaunchAgents 的 plist）：SMAppService
        // （`MacosLauncher::MacOS`）要求真实签名，dev/ad-hoc 构建用它只会登记失败。
        // 只挂桌面这条链：tauri-plugin-autostart 本身就在 Cargo.toml 的桌面专属依赖段里。
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        // 「打开下载页」走系统浏览器；不自己起 webview，CSP 与信任边界都不用动。
        .plugin(tauri_plugin_opener::init())
        // 关窗=隐藏：✕ 不退出进程，数据面继续跑。prevent_close 是**全局**钩子，所以「哪些窗适用」
        // 必须是判据而不是无条件吞掉——否则将来多开一个窗就成了关不掉的窗（desktop::hides_on_close）。
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if app::desktop::hides_on_close(window.label()) {
                    api.prevent_close();
                    if let Err(e) = window.hide() {
                        // 隐藏失败比起不来强：窗还看得见，进程与数据面都还在。
                        tracing::warn!("关窗隐藏未生效（窗口仍在）：{e}");
                    }
                }
            }
        })
        // 托盘右键菜单。MenuEvent 是全局的（窗口菜单将来也走这一发），所以分发只认 id：
        // desktop::tray_action 认不出的 id 一律 Ignore，不猜「那大概是退出」。
        .on_menu_event(|app, event| {
            match app::desktop::tray_action(event.id().as_ref()) {
                app::desktop::TrayAction::ShowWindow => reveal_main_window(app),
                // 托盘剪贴板（M4h §3.4）：读到的文本经 `clipboard_intake` 判据后进**同一条**交付门，
                // 不新建第二条 intake。空/全空白判出来是 `Reveal`，这一发补一句人话再唤窗。
                app::desktop::TrayAction::Clipboard => {
                    let intake = app::desktop::clipboard_intake(crate::platform::clipboard_text().as_deref());
                    // `Reveal` 在这一支只可能是「剪贴板没有文本」：这一发只唤窗，界面上不出现空弹层，
                    // 但要在日志里留痕，否则用户点了没反应时没有任何一格能回答「读到了没有」。
                    if intake == app::desktop::Intake::Reveal {
                        tracing::warn!("{}", app::desktop::CLIPBOARD_EMPTY);
                    }
                    crate::platform::deliver_intake(app, intake);
                }
                // 走的是正规退出路：RunEvent::Exit 照样触发，收尾句柄那条纪律（M3a 立的）不变。
                app::desktop::TrayAction::Quit => app.exit(0),
                app::desktop::TrayAction::Ignore => {}
            }
        })
        // 托盘左键=唤窗（`show_menu_on_left_click(false)` 之后左键不再弹菜单）。
        // 判 id：`on_tray_icon_event` 给的是 AppHandle + 事件本身（不是 TrayIcon，见 Builder 的文档例），
        // 而 TrayIconEvent 是全局的——不是我们建的那个托盘不该在这里唤窗。
        .on_tray_icon_event(|app, event| {
            if let tauri::tray::TrayIconEvent::Click {
                id,
                button: tauri::tray::MouseButton::Left,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            } = event
            {
                if id.as_ref() == app::desktop::TRAY_ID {
                    reveal_main_window(app);
                }
            }
        })
        .manage(state.clone());
    #[cfg(target_os = "android")]
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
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
            // M4g spec §4：托盘在 setup 里建，图标走编译期内嵌（include_bytes）而不是 bundle 里的 Resources
            // 路径——`icons/` 在 .app 里并不存在，运行时按相对路径找图标只会依赖启动 cwd。
            // 建不出来只记 warn：托盘缺席（唤窗少一个入口），但窗口与数据面照常起来——比起不来强。
            #[cfg(not(target_os = "android"))]
            if let Err(e) = build_tray(app.handle()) {
                tracing::warn!("托盘未建立（左键唤窗与右键菜单缺席）：{e}");
            }
            // §22.4 ④：桌面通知走的是 notify-rust 的 UN 后端，而它在系统记过授权之前一条都不投递。
            // 这一发要自己打（插件与 notify-rust 都不会代问，见 platform.rs 那段），且只 spawn 不 block。
            #[cfg(target_os = "macos")]
            app::platform::request_notify_auth();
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
            app::commands::join_qr_svg,
            app::commands::scan_qr,
            app::commands::device_name,
            app::commands::set_device_name,
            app::commands::roster_refresh,
            app::commands::peers,
            app::commands::circle_kick,
            app::commands::send_text,
            app::commands::send_file,
            app::commands::inbox_list,
            app::commands::inbox_mark_read_by_peer,
            app::commands::inbox_delete,
            app::commands::outbox_list,
            app::commands::outbox_retry,
            app::commands::outbox_cancel,
            app::commands::save_to,
            app::commands::save_to_media,
            app::commands::pending_share,
            app::commands::autostart_state,
            app::commands::autostart_set,
            app::commands::app_version,
            app::commands::lan_scan,
            app::commands::lan_peers,
            app::commands::lan_interconnect,
            app::commands::lan_unfriend,
            app::commands::lan_send_text,
            app::commands::lan_send_file,
            app::commands::lan_accept_pending,
            app::commands::lan_reject_pending,
            app::commands::lan_invite,
            app::commands::inbox_image,
            app::commands::forward_inbox,
            app::commands::inbox_clear,
            app::commands::outbox_clear,
            app::commands::update_check,
            app::commands::update_open,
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
        // M4g spec §3：Dock 图标点击（AppKit 的 applicationShouldHandleReopen）唤回主窗。
        // 整块必须 cfg 到 macos——`RunEvent::Reopen` 本身就是 `#[cfg(target_os = "macos")]` 的变体
        // （tauri-2.12.3/src/app.rs:275-279），Linux/Windows 上这个变体不存在，写进去就是编译不过。
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen {
            has_visible_windows,
            ..
        } = event
        {
            // 已经有可见窗时不唤：唤窗三步会把用户手动最小化掉的窗强行弹回来，那是打断不是唤醒。
            if app::desktop::reveals_on_reopen(has_visible_windows) {
                reveal_main_window(handle);
            }
        }
        // M4h §3.2：外部接入的交付门。`RunEvent::Opened` 是 macOS 的原生深链事件——tao 0.37.1 无条件
        // 注册 `application:openURLs:`（`app_delegate.rs:65-68`），不需要 deep-link 插件（spec §2.1）。
        // 整块 cfg 到 macos：这个变体的 cfg 门是 `any(macos, ios, android)`（tauri-2.12.3/src/app.rs:256-266），
        // Linux/Windows 上不存在。
        // 绑成 `&event`：`urls` 是按值移出的绑定，写 `= event` 会把 `event` move 走，后面的 Exit 分支就没了。
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &event {
            crate::platform::deliver_intake(handle, app::desktop::intake_from_urls(urls));
        }
        if let tauri::RunEvent::Exit = event {
            // M3b（spec §3 调用点 3，裁决 R-2）：收尾开跑这一刻就撤常驻通知。
            // 落在 Exit 分支而不是 supervisor::shutdown——那个函数只有 AppState、没有 AppHandle。
            // 桌面侧是 no-op，所以这一行不分平台。
            crate::platform::set_keep_alive(handle, false);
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

/// 唤回主窗：托盘左键、Dock 图标（Reopen）、第二个实例的启动、`oschat://open` 深链、
/// 托盘剪贴板那一项读到空剪贴板，五个入口共用这一发（M4g spec §3 + M4h §3.2）。
///
/// 三步都要，少一步就是一格肉眼门红：只 `show()` 不 `unminimize()`，被最小化过的窗唤出来仍缩在 Dock 里；
/// 只 show+unminimize 不 `set_focus()`，窗在别的 app 窗口背后，用户看不出 app 已经起来。
/// 单点成一个函数而不是三处各写一遍，是因为这三步的**顺序**本身就是要保持的性质。
#[cfg(not(target_os = "android"))]
pub(crate) fn reveal_main_window(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window(app::desktop::MAIN_WINDOW) else {
        // 只有窗被真销毁过才会走到这里（关窗走的是 hide，不销毁）。记 warn 不炸：唤不出窗
        // 也比让常驻面把一个错误变成崩溃强。
        tracing::warn!("唤窗落空：没有 label={}", app::desktop::MAIN_WINDOW);
        return;
    };
    if let Err(e) = window.unminimize() {
        tracing::warn!("unminimize 未生效：{e}");
    }
    if let Err(e) = window.show() {
        tracing::warn!("show 未生效：{e}");
    }
    if let Err(e) = window.set_focus() {
        tracing::warn!("set_focus 未生效：{e}");
    }
}

/// 建托盘（M4g spec §4）。菜单条目与分发都取自 `desktop` 那张表，id 也在那里——
/// 这张表里出现一条 `tray_action` 认不出的 id，用户看到的就是「点了没反应」的菜单项。
///
/// 返回的 `TrayIcon` 句柄就地丢弃是有意的：`build_inner` 会把一份克隆注册进 app 的 resources table
/// 与 `manager.tray.icons`（tauri-2.12.3/src/tray/mod.rs:351-385），图标由 app 持有，不由这个局部句柄持有。
#[cfg(not(target_os = "android"))]
fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::TrayIconBuilder;

    // 条目从表里循环建，不再逐个解构：M4h 把菜单从 2 条长到 3 条，解构式每加一项就要改一次形状，
    // 而循环让「表里有几条」与「菜单里有几条」不可能分叉——表就是唯一的数量来源。
    let items: Vec<_> = app::desktop::tray_menu_items()
        .iter()
        .map(|(id, text)| MenuItem::with_id(app, *id, *text, true, None::<&str>))
        .collect::<Result<_, _>>()?;
    let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = items
        .iter()
        .map(|item| item as &dyn tauri::menu::IsMenuItem<tauri::Wry>)
        .collect();
    let menu = Menu::with_items(app, &refs)?;

    TrayIconBuilder::with_id(app::desktop::TRAY_ID)
        .tooltip(app::desktop::TRAY_TOOLTIP)
        .menu(&menu)
        // 左键不弹菜单：左键=唤窗（builder 上的 on_tray_icon_event），右键才是菜单。
        .show_menu_on_left_click(false)
        // 编译期内嵌：`.app` 里没有 `icons/` 这个目录，运行时按路径找图标只会依赖启动 cwd。
        .icon(tauri::image::Image::from_bytes(include_bytes!(
            "../icons/32x32.png"
        ))?)
        .build(app)?;
    Ok(())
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
