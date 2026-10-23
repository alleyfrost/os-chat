// M4g 桌面常驻与打包面的判据回归（离线静态）。
//
// 这一发为什么要存在：M4e 那次是「只改了一个平面」——LAN 面漏了 content:// 分支。桌面通知是同一个坑的
// 第二种形状（只在圈子泵发，局域网收件永远静默），而且它看不见摸不着：窗是隐藏的，dev 构建的通知
// 归属还记在终端名下（spec §5），肉眼门抓不到「少了一发」。
//
// 两条口径别混：
// ① 数的是**代码里的调用**，注释与字符串里写的函数名一律不算（第 ③ 档判据用抹过注释与字符串的文本数）。
// ② 「两个平面各有发射」不等于「总数 ≥2」。两处都塞进 spawn_pumps 时总数照样是 2，
//    漏的正是另一个平面——所以判据按函数归属各数一次（那就是 M4e 的形状）。
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { judgeDesktopResidency, SCHEMA } from '../../../../scripts/m4/desktop_residency_checks.mjs'

const SRC = new URL('../../../../crates/app/src/', import.meta.url).pathname

const DESKTOP_CFG = '#[cfg(not(target_os = "android"))]'
const ANDROID_CFG = '#[cfg(target_os = "android")]'
const MACOS_CFG = '#[cfg(target_os = "macos")]'

const files = (...f) => ({ schema: SCHEMA, files: f })

// —— 三份合成源码：绿的那份长什么样，红的那份就在它身上只改一处 ——

const libGreen = [
  // ⑰ 桌面日志的载体必须是 stderr 且不带 ANSI 转义：GUI 启动路径下 stdout 进 /dev/null，
  // 而 with_ansi 的默认只看 cargo feature 与 NO_COLOR，不看 writer 是不是终端（tracing-subscriber 0.3.23 源码）。
  `${DESKTOP_CFG}`,
  'tracing_subscriber::fmt().with_env_filter(filter).with_target(false).with_ansi(false).with_writer(std::io::stderr).init();',
  '',
  `${DESKTOP_CFG}`,
  'let builder = tauri::Builder::default()',
  '    .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| { let _ = app; }))',
  '    .plugin(tauri_plugin_notification::init())',
  '    .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))',
  '    .plugin(tauri_plugin_dialog::init())',
  '    .manage(state.clone());',
  `${ANDROID_CFG}`,
  'let builder = tauri::Builder::default()',
  '    .plugin(tauri_plugin_dialog::init())',
  '    .plugin(crate::platform::init());',
  '.invoke_handler(tauri::generate_handler![',
  '    app::commands::autostart_state,',
  '    app::commands::autostart_set,',
  '])',
  `${DESKTOP_CFG}`,
  'if let Err(e) = build_tray(app.handle()) { tracing::warn!("{e}"); }',
  '',
  `${DESKTOP_CFG}`,
  'fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {',
  '    TrayIconBuilder::with_id(app::desktop::TRAY_ID).build(app)?;',
  '    Ok(())',
  '}',
  '',
  // M4h §3.2：外部接入的交付门（深链 / 打开方式 / 拖 Dock 都从这一发进来）。
  `${MACOS_CFG}`,
  'if let tauri::RunEvent::Opened { urls } = &event {',
  '    crate::platform::deliver_intake(handle, app::desktop::intake_from_urls(urls));',
  '}',
  '',
].join('\n')

// 桌面独占依赖的**段归属**（spec §8.1 第一条）：写在 [dependencies] 里就是让 Android 也编它，
// 那三个 crate 不在手机的依赖图上，红在编译期；判据要能在字节层面区分「哪一段」。
const CARGO_DESKTOP_HEADER = "[target.'cfg(not(any(target_os = \"android\", target_os = \"ios\")))'.dependencies]"
const cargoGreen = [
  '[dependencies]',
  'tauri = { version = "2.12", features = ["tray-icon"] }',
  'tokio = "1"',
  '',
  CARGO_DESKTOP_HEADER,
  'tauri-plugin-autostart = "2.7.0"',
  'tauri-plugin-notification = "2.7.0"',
  'tauri-plugin-single-instance = "2.5.4"',
  '',
].join('\n')

// bundle 段（spec §7 那七条里，§8.1 点名判红的是这五条；其余只上屏不判）。
// macOS 那两条（⑧ 的签名半截，M4i §26.9）：signingIdentity="-" 让 bundler 走 codesign 整包重签，
// 把签名标识符落成套 bundle id；缺这一段时留在产物上的只有 linker 那枚 `<crate>-<hash>` adhoc 戳。
const confGreen = JSON.stringify(
  {
    bundle: {
      active: true,
      targets: ['app', 'dmg'],
      category: 'SocialNetworking',
      shortDescription: '局域网与 P2P 设备间的点对点分享',
      icon: ['icons/icon.png', 'icons/icon.icns'],
      macOS: { signingIdentity: '-', hardenedRuntime: false },
    },
  },
  null,
  2,
)

// capabilities 那三条权限是 M2 定版，本档一条都不许加（spec §8.1 第四条）。
const capsGreen = JSON.stringify(
  { identifier: 'default', windows: ['main'], permissions: ['core:default', 'core:window:allow-start-dragging', 'dialog:default'] },
  null,
  2,
)

// M4i §37.9(b)：macOS 那一发换到 notify_rust 的 `show_async`（`un.send().await`，全程不进
// `block_on_current`），插件那一支留在其余桌面——notify-rust 只在 macos 目标段里（Cargo.toml）。
const platformMacNotify = [
  `${MACOS_CFG}`,
  'pub fn notify_new_message(_handle: &AppHandle, dto: &InboxDto) {',
  '    let (title, body) = crate::desktop::notify_copy(&dto.from_display, &dto.kind, dto.file_name.as_deref());',
  '    tauri::async_runtime::spawn(async move {',
  '        let mut n = notify_rust::Notification::new();',
  '        n.summary(&title);',
  '        n.body(&body);',
  '        if let Err(e) = n.show_async().await {',
  '            tracing::warn!("桌面通知未起来：{e}");',
  '        }',
  '    });',
  '}',
].join('\n')

const OTHER_DESKTOP_CFG = '#[cfg(all(not(target_os = "android"), not(target_os = "macos")))]'

const platformOtherDesktopNotify = [
  `${OTHER_DESKTOP_CFG}`,
  'pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {',
  '    use tauri_plugin_notification::NotificationExt;',
  '    let (title, body) = crate::desktop::notify_copy(&dto.from_display, &dto.kind, dto.file_name.as_deref());',
  '    let h = handle.clone();',
  '    tauri::async_runtime::spawn(async move {',
  '        let _ = h.notification().builder().title(&title).body(&body).show();',
  '    });',
  '}',
].join('\n')

const platformDesktopBody = [platformMacNotify, '', platformOtherDesktopNotify].join('\n')

const platformAutostart = [
  `${DESKTOP_CFG}`,
  'pub fn autostart_enabled(handle: &AppHandle) -> bool {',
  '    use tauri_plugin_autostart::ManagerExt;',
  '    handle.autolaunch().is_enabled().unwrap_or(false)',
  '}',
  `${ANDROID_CFG}`,
  'pub fn autostart_enabled(_handle: &AppHandle) -> bool { false }',
  `${DESKTOP_CFG}`,
  'pub fn autostart_apply(handle: &AppHandle, enabled: bool) -> Result<bool, String> {',
  '    use tauri_plugin_autostart::ManagerExt;',
  '    let m = handle.autolaunch();',
  '    let _ = if enabled { m.enable() } else { m.disable() };',
  '    crate::desktop::autostart_outcome(enabled, m.is_enabled().ok())',
  '}',
  `${ANDROID_CFG}`,
  'pub fn autostart_apply(_handle: &AppHandle, enabled: bool) -> Result<bool, String> {',
  '    if enabled { Err(crate::desktop::AUTOSTART_DESKTOP_ONLY.to_string()) } else { Ok(false) }',
  '}',
].join('\n')

const platformShareIntake = [
  `${DESKTOP_CFG}`,
  'pub fn deliver_intake(handle: &AppHandle, intake: crate::desktop::Intake) {',
  '    match intake {',
  '        crate::desktop::Intake::Ignore => {',
  '            tracing::warn!("{}", crate::desktop::INTAKE_IGNORED);',
  '        }',
  '        crate::desktop::Intake::Reveal => crate::reveal_main_window(handle),',
  '        payload @ crate::desktop::Intake::Payload { .. } => {',
  '            let Some(json) = payload.share_json() else { return; };',
  '            stash_desktop_share(json.clone());',
  '            crate::supervisor::emit_event(handle, crate::supervisor::EV_SHARE, json);',
  '            crate::reveal_main_window(handle);',
  '        }',
  '    }',
  '}',
  `${DESKTOP_CFG}`,
  'pub async fn take_pending_share(handle: &AppHandle) -> Option<Value> {',
  '    let _ = handle;',
  '    take_desktop_share()',
  '}',
  '',
].join('\n')

const platformGreen = [
  `${ANDROID_CFG}`,
  'pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {',
  '    let payload = notify_payload(&dto.from_display);',
  '    tauri::async_runtime::spawn(async move {',
  '        let _ = platform.0.run_mobile_plugin_async::<Value>("notifyMessage", payload).await;',
  '    });',
  '}',
  '',
  platformDesktopBody,
  '',
  platformAutostart,
  '',
  platformShareIntake,
].join('\n')

const commandsGreen = [
  '#[tauri::command]',
  'pub fn autostart_state(app: AppHandle) -> bool {',
  '    crate::platform::autostart_enabled(&app)',
  '}',
  '',
  '#[tauri::command]',
  'pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {',
  '    crate::platform::autostart_apply(&app, enabled)',
  '}',
  '',
].join('\n')

const supervisorGreen = [
  'pub const EV_SHARE: &str = "share:arrived";',
  'fn spawn_pumps(handle: AppHandle) {',
  '    // inbox：新条目 → 上屏 + 通知',
  '    emit_event(&h, EV_INBOX, &dto);',
  '    crate::platform::notify_new_message(&h, &dto);',
  '}',
  '',
  'fn spawn_lan_pump(handle: AppHandle) {',
  '    LanEvent::InboxRow(r) => {',
  '        emit_event(&handle, EV_INBOX, &dto);',
  '        crate::platform::notify_new_message(&handle, &dto);',
  '    }',
  '}',
  '',
].join('\n')

// M4h §5.2 的三份新文件：托盘项表、声明面 plist、前端事件名镜像。
// 各配一份绿与一份「只改一处」的红，红档由下面的新判据逐条钉。
const desktopGreen = [
  'pub const INTAKE_SCHEME: &str = "oschat";',
  'pub const TRAY_OPEN_ID: &str = "oschat-tray-open";',
  'pub const TRAY_CLIPBOARD_ID: &str = "oschat-tray-clipboard";',
  'pub const TRAY_QUIT_ID: &str = "oschat-tray-quit";',
  'pub fn tray_menu_items() -> [(&\'static str, &\'static str); 3] {',
  '    [',
  '        (TRAY_OPEN_ID, "打开 oschat"),',
  '        (TRAY_CLIPBOARD_ID, "发送剪贴板文本到 oschat"),',
  '        (TRAY_QUIT_ID, "退出 oschat"),',
  '    ]',
  '}',
  '',
].join('\n')

const plistGreen = [
  '<?xml version="1.0" encoding="UTF-8"?>',
  '<plist version="1.0">',
  '<dict>',
  '\t<key>CFBundleURLTypes</key>',
  '\t<array><dict><key>CFBundleURLSchemes</key><array><string>oschat</string></array></dict></array>',
  '\t<key>CFBundleDocumentTypes</key>',
  '\t<array><dict><key>LSHandlerRank</key><string>Alternate</string></dict></array>',
  '</dict>',
  '</plist>',
  '',
].join('\n')

const ipcJsGreen = [
  "export const EV_PEERS = 'peers:changed'",
  "export const EV_SHARE = 'share:arrived'",
  '',
].join('\n')

const judgeAll = (
  lib,
  plat,
  sup,
  cmd = commandsGreen,
  cargo = cargoGreen,
  conf = confGreen,
  caps = capsGreen,
  desk = desktopGreen,
  plist = plistGreen,
  ipcjs = ipcJsGreen,
) =>
  judgeDesktopResidency(files(
    { name: 'desktop.rs', text: desk },
    { name: 'Info.plist', text: plist },
    { name: 'ipc.js', text: ipcjs },
    { name: 'lib.rs', text: lib },
    { name: 'platform.rs', text: plat },
    { name: 'supervisor.rs', text: sup },
    { name: 'commands.rs', text: cmd },
    { name: 'Cargo.toml', text: cargo },
    { name: 'tauri.conf.json', text: conf },
    { name: 'default.json', text: caps },
  ))

const failsText = (r) => r.fails.join('\n')

// —— 先钉「判据自己会红」 ——

test('十八档判据全绿时不报错，且每条都产出读数', () => {
  const r = judgeAll(libGreen, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 0, failsText(r))
  // 27 条读数：M4g 那 18 条（桌面/android 两条链各三次 + 命令名单 + 托盘 + 桌面发射 +
  // Kotlin 通道 + 桌面自启两个实现 + 命令登记 + 两个泵各一处 + Cargo 段归属 / bundle 字段 / capabilities）
  // + M4h 的九条（Opened 分支、deliver_intake 的写槽+发事件+唤窗、Ignore 一支的固定事件名、
  // take_pending_share 回槽、托盘三项、plist 的 scheme+rank、事件名两端逐字同、桌面日志载体是 stderr）。
  // 少一条就是那条判据没跑。
  assert.equal(r.readings.length, 27, `读数少了就是某条判据没跑：\n${r.readings.join('\n')}`)
})

// 交付门的第三发动作：Payload 一支唤窗。关窗即隐藏（M4g §3）之后，桌面常驻的常态就是「进程在、窗看不见」，
// 这时一条深链交付的弹层落在看不见的窗里——用户点完什么都没发生，而日志里两发动作都在、一个字都不红。
test('Payload 一支只交付不唤窗判红：关窗态下弹层落在看不见的窗里', () => {
  const plat = cutLine(platformGreen, 'crate::reveal_main_window(handle);')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /reveal_main_window/)
})

test('桌面 subscriber 不写 stderr 判红（GUI 启动路径下 stdout 会进 /dev/null）', () => {
  const lib = libGreen.replace(
    '.with_writer(std::io::stderr).init();',
    '.init();',
  )
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /stderr/)
})

test('桌面 subscriber 留着 ANSI 转义判红（日志落进文件时每一行都裹着转义码）', () => {
  const lib = libGreen.replace('.with_ansi(false)', '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /ansi/)
})

test('桌面 subscriber 整块缺席也判红（固定事件名一条都读不到）', () => {
  const lib = libGreen.replace(/^.*tracing_subscriber::fmt\(\).*\n/gm, '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /tracing_subscriber::fmt/)
})

test('桌面链没注册 notification 插件判红', () => {
  const lib = libGreen.replace('    .plugin(tauri_plugin_notification::init())\n', '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /桌面 builder 链没注册 notification 插件/)
})

test('插件只挂在 android 链上不算桌面注册', () => {
  // 只在文件里「出现过」不够：那条链根本不编进桌面，判据必须按链分段
  const lib = libGreen
    .replace('    .plugin(tauri_plugin_notification::init())\n', '')
    .replace(
      '    .plugin(tauri_plugin_dialog::init())\n    .plugin(crate::platform::init());',
      '    .plugin(tauri_plugin_notification::init())\n    .plugin(crate::platform::init());',
    )
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.ok(r.fails.some((f) => /桌面 builder 链没注册/.test(f)), failsText(r))
  assert.ok(r.fails.some((f) => /也注册了 notification/.test(f)), failsText(r))
})

test('两条链都注册判红：同一条收件会发两次通知', () => {
  const lib = libGreen.replace(
    '    .plugin(tauri_plugin_dialog::init())\n    .plugin(crate::platform::init());',
    '    .plugin(tauri_plugin_notification::init())\n    .plugin(tauri_plugin_dialog::init())\n    .plugin(crate::platform::init());',
  )
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /发两次通知/)
})

test('macOS 实现还是空 stub 判红', () => {
  const plat = platformGreen.replace(
    platformMacNotify,
    `${MACOS_CFG}\npub fn notify_new_message(_handle: &AppHandle, _dto: &InboxDto) {}`,
  )
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /空 stub/)
})

test('macOS 实现换回插件的阻塞 show 判红：那一发落在插件自己 spawn 的 worker 线程上（M4i §37.5）', () => {
  const plat = platformGreen.replace(
    platformMacNotify,
    [
      `${MACOS_CFG}`,
      'pub fn notify_new_message(handle: &AppHandle, dto: &InboxDto) {',
      '    use tauri_plugin_notification::NotificationExt;',
      '    let (title, body) = crate::desktop::notify_copy(&dto.from_display, &dto.kind, dto.file_name.as_deref());',
      '    let h = handle.clone();',
      '    tauri::async_runtime::spawn(async move {',
      '        let _ = h.notification().builder().title(&title).body(&body).show();',
      '    });',
      '}',
    ].join('\n'),
  )
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /缺：.*show_async/)
  assert.match(r.fails[0], /notification\(/)
})

test('三条 cfg 腿少一条判红：某平台的收件从此没有发射面', () => {
  const plat = platformGreen.replace(`${platformMacNotify}\n\n`, '')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 2, failsText(r))
  assert.match(r.fails[0], /三条 cfg 腿/)
  assert.match(r.fails[1], /target_os = "macos"/)
})

test('macOS 实现自己拼文案（不走 notify_copy 那张表）判红', () => {
  const plat = platformGreen.replace(
    'crate::desktop::notify_copy(&dto.from_display, &dto.kind, dto.file_name.as_deref())',
    '("Studio".to_string(), "发来了一条消息".to_string())',
  )
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /缺：.*notify_copy/)
})

test('桌面实现里出现 run_mobile_plugin 判红：桌面没有 Kotlin', () => {
  const plat = platformGreen.replace('h.notification()', 'platform.0.run_mobile_plugin::<()>("notify", payload)')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.ok(r.fails.some((f) => /run_mobile_plugin/.test(f)), failsText(r))
})

test('Android 实现被改成不发 notifyMessage 判红', () => {
  // 「把 Android 那条也换成桌面插件」看着省代码，实际是把手机通知换成了手机上报错
  const plat = platformGreen.replace('"notifyMessage"', '"notifyDesktop"')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /notifyMessage 通道/)
})

test('两处发射都塞在同一个泵里判红（M4e 的形状，总数 2 救不了）', () => {
  const sup = [
    'pub const EV_SHARE: &str = "share:arrived";',
    'fn spawn_pumps(handle: AppHandle) {',
    '    crate::platform::notify_new_message(&h, &dto);',
    '    crate::platform::notify_new_message(&h, &dto);',
    '}',
    '',
    'fn spawn_lan_pump(handle: AppHandle) {',
    '    emit_event(&handle, EV_INBOX, &dto);',
    '}',
    '',
  ].join('\n')
  const r = judgeAll(libGreen, platformGreen, sup)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /spawn_lan_pump（LAN 面）/)
})

test('注释里的函数名不算发射点', () => {
  const sup = supervisorGreen.replace(
    '        crate::platform::notify_new_message(&handle, &dto);',
    '        // 这里以前漏了 crate::platform::notify_new_message(&handle, &dto); 现在补上了',
  )
  const r = judgeAll(libGreen, platformGreen, sup)
  // 两条红一起出：平面归属判红 + 总数 <2（后者是 spec §8.1 的原话，留着当独立读数）
  assert.match(failsText(r), /spawn_lan_pump（LAN 面）里没有 notify_new_message 发射/)
})

test('字符串里的函数名不算发射点', () => {
  const sup = supervisorGreen.replace(
    '        crate::platform::notify_new_message(&handle, &dto);',
    '        tracing::warn!("notify_new_message(&handle, &dto) 挪走了");',
  )
  const r = judgeAll(libGreen, platformGreen, sup)
  assert.match(failsText(r), /spawn_lan_pump（LAN 面）里没有 notify_new_message 发射/)
})

test('泵函数改名判红：判据不猜「换了个名字也没关系」', () => {
  const sup = supervisorGreen.replace('fn spawn_lan_pump(', 'fn spawn_lan_pump_v2(')
  const r = judgeAll(libGreen, platformGreen, sup)
  assert.ok(r.fails.some((f) => /找不到 spawn_lan_pump/.test(f)), failsText(r))
})

test('少一个文件判红（十条判据分别读十份文件）', () => {
  const r = judgeDesktopResidency({ schema: SCHEMA, files: [{ name: 'lib.rs', text: libGreen }] })
  assert.equal(r.fails.length, 9, failsText(r))
  assert.ok(r.fails.every((f) => /少了要扫的文件/.test(f)), failsText(r))
})

// —— ④⑤ 自启（M4g-T4）——

test('桌面链没注册 autostart 插件判红', () => {
  const lib = libGreen.replace(/    \.plugin\(tauri_plugin_autostart::init\([^\n]*\)\)\n/, '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /桌面 builder 链没注册 autostart 插件/)
})

test('autostart 只挂在 android 链上判红：桌面那条没有、手机那条多余', () => {
  const lib = libGreen
    .replace(/    \.plugin\(tauri_plugin_autostart::init\([^\n]*\)\)\n/, '')
    .replace(
      '    .plugin(tauri_plugin_dialog::init())\n    .plugin(crate::platform::init());',
      '    .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))\n    .plugin(crate::platform::init());',
    )
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.ok(r.fails.some((f) => /桌面 builder 链没注册 autostart/.test(f)), failsText(r))
  assert.ok(r.fails.some((f) => /android builder 链里也注册了 autostart/.test(f)), failsText(r))
})

test('自启登记不读回系统状态判红（回声）', () => {
  // enable() 不报错≠plist 落盘了：直接回 Ok(enabled) 就是把「命令跑过」当成「系统改了」
  const plat = platformGreen.replace(
    '    let _ = if enabled { m.enable() } else { m.disable() };\n    crate::desktop::autostart_outcome(enabled, m.is_enabled().ok())',
    '    if enabled { let _ = m.enable(); } else { let _ = m.disable(); };\n    Ok(enabled)',
  )
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /is_enabled/)
})

test('Android 的自启 stub 里不许出现 autolaunch', () => {
  // 那个 crate 在 android 依赖图上根本不存在（Cargo.toml 的 target 段），出现即编译不过或谎报
  const plat = platformGreen.replace(
    'pub fn autostart_enabled(_handle: &AppHandle) -> bool { false }',
    'pub fn autostart_enabled(handle: &AppHandle) -> bool { use tauri_plugin_autostart::ManagerExt; handle.autolaunch().is_enabled().unwrap_or(false) }',
  )
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /Android.*autolaunch/)
})

test('两条自启命令少一条判红', () => {
  const cmd = commandsGreen.replace(/^#\[tauri::command\]\npub fn autostart_set[\s\S]*$/m, '')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, cmd)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /autostart_set/)
})

test('命令写了但没进 generate_handler 名单判红：前端调不到', () => {
  const lib = libGreen.replace('    app::commands::autostart_set,\n', '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /generate_handler/)
})

test('自启人话文案单源：命令实现里自己拼字符串判红', () => {
  // 与 notify_copy 同一条纪律——发射点/命令里现拼文案就是第二张表，两处会漂移
  const cmd = commandsGreen.replace(
    '    crate::platform::autostart_apply(&app, enabled)',
    '    if enabled { Err("开机自启登记失败".to_string()) } else { crate::platform::autostart_apply(&app, enabled) }',
  )
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, cmd)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /文案单源/)
})

// —— ⑥⑦⑧⑨ 打包面（M4g-T5）：托盘、Cargo 段归属、bundle 字段、capabilities 未放宽 ——
// （single-instance 的注册判红算 ① 那一档：它与其他两条独占插件走同一条链分段。）

test('桌面链没注册 single-instance 插件判红（常驻面第二条腿）', () => {
  const lib = libGreen.replace(/    \.plugin\(tauri_plugin_single_instance::init\([^\n]*\)\)\n/, '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /桌面 builder 链没注册 single_instance 插件/)
})

test('独占依赖写进 [dependencies] 段判红：Android 也编它，红在编译期', () => {
  const cargo = cargoGreen
    .replace('tauri-plugin-notification = "2.7.0"\n', '')
    .replace('tokio = "1"', 'tokio = "1"\ntauri-plugin-notification = "2.7.0"')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargo)
  assert.ok(r.fails.some((f) => /\[dependencies\] 段/.test(f)), failsText(r))
})

test('独占依赖整条没有判红：判据不认「链接期再说」', () => {
  const cargo = cargoGreen.replace('tauri-plugin-autostart = "2.7.0"\n', '')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargo)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /tauri-plugin-autostart/)
})

test('Cargo.toml 里找不到桌面专属段判红：段归属判不了就是判据没跑', () => {
  const cargo = cargoGreen.replace(CARGO_DESKTOP_HEADER, '[target."cfg(all())".dependencies]')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargo)
  assert.ok(r.fails.some((f) => /找不到桌面专属依赖段/.test(f)), failsText(r))
})

test('bundle.active=false 判红：cargo tauri build 会直接跳过打包', () => {
  const conf = JSON.stringify({ ...JSON.parse(confGreen), bundle: { ...JSON.parse(confGreen).bundle, active: false } }, null, 2)
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, conf)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /bundle\.active/)
})

test('bundle.targets 不含 app 判红：.app 是这一档的产物', () => {
  const conf = JSON.stringify({ ...JSON.parse(confGreen), bundle: { ...JSON.parse(confGreen).bundle, targets: ['dmg'] } }, null, 2)
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, conf)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /targets/)
})

test('bundle 缺分类或短描述判红：Info.plist 要有可抄的读数', () => {
  const b = JSON.parse(confGreen).bundle
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen,
    JSON.stringify({ bundle: { ...b, category: '', shortDescription: '   ' } }, null, 2))
  assert.equal(r.fails.length, 2, failsText(r))
  assert.match(failsText(r), /category/)
  assert.match(failsText(r), /shortDescription/)
})

test('bundle.icon 不含 icons/icon.icns 判红：macOS 那个 CFBundleIconFile 就指它', () => {
  const conf = JSON.stringify({ ...JSON.parse(confGreen), bundle: { ...JSON.parse(confGreen).bundle, icon: ['icons/icon.png'] } }, null, 2)
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, conf)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /icon\.icns/)
})

// M4i §26.9：整包没配签名身份时 bundler 一个 codesign 都不跑，产物上留在的只有链接器那枚
// `<crate>-<hash>` adhoc 戳。usernotificationsd 按签名标识符认通知归属——那一枚让它把
// requestAuthorization 当成「替别的 bundle 申请」，直接以缺私有 entitlement 拒了（台账有原文）。
// 这里判的是**配没配**；标识符最终等不等于 bundle id 由构建门在产物上量（desktop_bundle.sh）。
test('bundle.macOS 整段缺失判红：bundler 不跑 codesign，产物停在 linker 那枚 adhoc 戳上', () => {
  const b = JSON.parse(confGreen).bundle
  delete b.macOS
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen,
    JSON.stringify({ bundle: b }, null, 2))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /signingIdentity/)
})

test('bundle.macOS.signingIdentity 是空串判红：空值同样让 sign 那一段整段跳过', () => {
  const conf = JSON.stringify({
    ...JSON.parse(confGreen),
    bundle: { ...JSON.parse(confGreen).bundle, macOS: { signingIdentity: '', hardenedRuntime: false } },
  }, null, 2)
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, conf)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /signingIdentity/)
})

test('tauri.conf.json 不是合法 JSON 判红，且不许抛异常', () => {
  let r
  assert.doesNotThrow(() => { r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, '{ bundle: ') })
  assert.ok(r.fails.some((f) => /不是合法 JSON/.test(f)), failsText(r))
})

test('托盘没建判红：lib.rs 里没有 build_tray', () => {
  const lib = libGreen.replace(/#\[cfg\(not\(target_os = "android"\)\)\]\nif let Err\(e\) = build_tray\(app\.handle\(\)\)[\s\S]*$/, '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.ok(r.fails.some((f) => /build_tray/.test(f)), failsText(r))
})

test('托盘调用点没被桌面 cfg 包住判红：android 链会编不过', () => {
  const lib = libGreen.replace(
    '#[cfg(not(target_os = "android"))]\nif let Err(e) = build_tray(app.handle())',
    'if let Err(e) = build_tray(app.handle())',
  )
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /调用点/)
})

test('托盘没用自己的 id 判红：菜单与左键分发只认 desktop::TRAY_ID', () => {
  const lib = libGreen.replace('TrayIconBuilder::with_id(app::desktop::TRAY_ID)', 'TrayIconBuilder::new()')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /TRAY_ID/)
})

test('两处调用点里有一处裸写判红：漏的那处照样被 android 链编进去', () => {
  // 「有一个调用点在 cfg 下」不等于「都在」——判据得按 every 数，否则第二发裸写的就照过去了
  const lib = libGreen.replace('.manage(state.clone());', '.manage(state.clone());\nbuild_tray(app.handle());')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /调用点/)
})

test('capabilities 多加一条权限判红：顺手加个 plugin:default 就是放宽权限面', () => {
  const caps = JSON.stringify({ ...JSON.parse(capsGreen), permissions: [...JSON.parse(capsGreen).permissions, 'notification:default'] }, null, 2)
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, confGreen, caps)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /notification:default/)
})

test('capabilities 少一条也判红：口径是与 M2 定版逐字相同', () => {
  const caps = JSON.stringify({ ...JSON.parse(capsGreen), permissions: ['core:default', 'dialog:default'] }, null, 2)
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, confGreen, caps)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /core:window:allow-start-dragging/)
})

test('判据契约对不上判红', () => {
  const r = judgeDesktopResidency({ schema: 99, files: [] })
  assert.equal(r.fails.length, 1)
  assert.match(r.fails[0], /schema/)
})

test('格式串里的花括号不许参与函数体配平', () => {
  // `tracing::warn!("id={}", n.id)` 的 `{}` 若参与配平，函数体会被算短，后面的发射点就数不到
  const sup = [
    'pub const EV_SHARE: &str = "share:arrived";',
    'fn spawn_pumps(handle: AppHandle) {',
    '    tracing::warn!("收件事件找不到行 id={}", n.id);',
    '    crate::platform::notify_new_message(&h, &dto);',
    '}',
    '',
    'fn spawn_lan_pump(handle: AppHandle) {',
    '    crate::platform::notify_new_message(&handle, &dto);',
    '}',
    '',
  ].join('\n')
  const r = judgeAll(libGreen, platformGreen, sup)
  assert.equal(r.fails.length, 0, failsText(r))
})

// —— M4h §5.2：桌面分享接入面的四条判据（各自先钉「会红」） ——

// 删掉一行源码 = 造一处红。比替换整份 fixture 诚实：绿的那份与红的那份只差那一行。
const cutLine = (text, needle) => {
  const out = text.split('\n').filter((l) => !l.includes(needle))
  if (out.length === text.split('\n').length) throw new Error(`合成红档失败：源码里没有含「${needle}」的行`)
  return out.join('\n')
}
// 删掉**一整块**（含结尾的 `}`）：整块缺席那种红不能靠逐行 cutLine 造——留一个孤 `}` 在文件尾，
// 后面的花括号配平就读了假源码。正则没命中就抛，理由同 cutLine：不许造出没发生的红。
const cutBlock = (text, re) => {
  if (!re.test(text)) throw new Error(`合成红档失败：源码里没有匹配 ${re} 的块`)
  return text.replace(re, '')
}

test('Opened 分支整块缺席判红：深链与「打开方式」都到不了判据层', () => {
  const lib = cutBlock(
    libGreen,
    /#\[cfg\(target_os = "macos"\)\]\nif let tauri::RunEvent::Opened \{ urls \} = &event \{\n[\s\S]*?\n\}\n/,
  )
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /Opened/)
})

test('Opened 分支没被 #[cfg(target_os = "macos")] 包住判红：这个变体在 Linux/Windows 上不存在', () => {
  const lib = libGreen.replace(`${MACOS_CFG}\n`, '')
  const r = judgeAll(lib, platformGreen, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /macos/)
})

test('deliver_intake 只发事件不写槽判红：冷启动那一发会丢（前端还没订阅）', () => {
  const plat = cutLine(platformGreen, 'stash_desktop_share(json.clone());')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /stash_desktop_share/)
})

test('deliver_intake 只写槽不发事件判红：热启动那一发要有人推给前端', () => {
  const plat = cutLine(platformGreen, 'crate::supervisor::emit_event(handle, crate::supervisor::EV_SHARE')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /emit_event/)
})

// ⑯ 拒绝面的固定事件名。交付门对 URL 内容一个字都不打（§3.1 第一条纪律），所以 Ignore 那一支
// 那条 warn 是接入面在日志里唯一的痕迹——U117 的「界面无变化」这半截只能靠它旁证。
test('Ignore 一支不打固定事件名判红：U117 那句「日志里只有固定事件名」没有载体', () => {
  const plat = cutLine(platformGreen, 'tracing::warn!("{}", crate::desktop::INTAKE_IGNORED);')
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /INTAKE_IGNORED/)
})

test('Ignore 一支现拼文案判红：与 notify_copy 同一条纪律，两处各写一份就会漂移', () => {
  const plat = platformGreen.replace(
    'tracing::warn!("{}", crate::desktop::INTAKE_IGNORED);',
    'tracing::warn!("接入面没收下这一发");',
  )
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /INTAKE_IGNORED/)
})

test('deliver_intake 没有 Intake::Ignore 那一支判红：不认识的形状静默 return', () => {
  const plat = cutBlock(platformGreen, /crate::desktop::Intake::Ignore => \{\n[\s\S]*?\n\s*\}\n/)
  const r = judgeAll(libGreen, plat, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /Intake::Ignore/)
})

test('桌面 take_pending_share 还是恒 None 的 stub 判红：槽写了没人取', () => {
  const stub = platformGreen.replace('    take_desktop_share()', '    None }')
  const r = judgeAll(libGreen, stub, supervisorGreen)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /take_desktop_share/)
})

test('托盘项数不是三条判红：M4h 加的那一项被删掉就是回到两项', () => {
  const desk = cutLine(desktopGreen, 'TRAY_CLIPBOARD_ID, "')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, confGreen, capsGreen, desk)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /托盘/)
})

test('Info.plist 的 scheme 与 INTAKE_SCHEME 不逐字同判红：声明面与判据面各写一份就是漂移', () => {
  const desk = desktopGreen.replace('"oschat";', '"oschat-x";')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, confGreen, capsGreen, desk)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /INTAKE_SCHEME/)
})

test('Info.plist 的 LSHandlerRank 不是 Alternate 判红：Owner 会把 oschat 报成默认编辑器', () => {
  const plist = plistGreen.replace('<string>Alternate</string>', '<string>Owner</string>')
  const r = judgeAll(libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, confGreen, capsGreen, desktopGreen, plist)
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /LSHandlerRank/)
})

test('ipc.js 的 EV_SHARE 与 supervisor 不逐字同判红：错一个字符就是静默丢分享', () => {
  const ipcjs = ipcJsGreen.replace("'share:arrived'", "'share:arrived2'")
  const r = judgeAll(
    libGreen, platformGreen, supervisorGreen, commandsGreen, cargoGreen, confGreen, capsGreen,
    desktopGreen, plistGreen, ipcjs,
  )
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /EV_SHARE/)
})

// —— 真代码：这一条才是「M4g-T3/T4 + M4h-T1..T5 已落地」的判据 ——

test('仓库现状：桌面常驻面与分享接入面判据全绿', () => {
  const read = (n) => ({ name: n, text: fs.readFileSync(SRC + n, 'utf8') })
  const APP = new URL('../../../../crates/app/', import.meta.url).pathname
  const r = judgeDesktopResidency(files(
    read('lib.rs'),
    read('platform.rs'),
    read('supervisor.rs'),
    read('commands.rs'),
    read('desktop.rs'),
    { name: 'Cargo.toml', text: fs.readFileSync(APP + 'Cargo.toml', 'utf8') },
    { name: 'tauri.conf.json', text: fs.readFileSync(APP + 'tauri.conf.json', 'utf8') },
    { name: 'default.json', text: fs.readFileSync(APP + 'capabilities/default.json', 'utf8') },
    { name: 'Info.plist', text: fs.readFileSync(APP + 'Info.plist', 'utf8') },
    { name: 'ipc.js', text: fs.readFileSync(APP + 'ui/src/ipc.js', 'utf8') },
  ))
  assert.equal(r.fails.length, 0, failsText(r))
  // 不钉行号：这几份文件在本档后续任务里还要动，钉行号只制造无意义 diff。
  // 钉的是每条判据都真跑出了读数（少一条就是那条判据没执行）。
  assert.equal(r.readings.length, 27, r.readings.join('\n'))
  for (const want of [
    'notification 插件', 'Kotlin 渠道', 'notify_copy', 'notifyMessage',
    'autostart 插件', 'autostart_enabled', 'autostart_apply', 'generate_handler',
    'spawn_pumps', 'spawn_lan_pump',
    'single_instance 插件', 'build_tray', 'bundle', 'capabilities', 'Cargo.toml',
    // M4h §5.2 的九组（⑩–⑱）
    'Opened', 'deliver_intake', 'INTAKE_IGNORED', 'take_pending_share', 'tray_menu_items', 'Info.plist', 'EV_SHARE',
    '桌面 tracing writer', 'Payload 一支唤窗',
  ]) {
    assert.ok(r.readings.some((x) => x.includes(want)), `读数里没有「${want}」：\n${r.readings.join('\n')}`)
  }
})
