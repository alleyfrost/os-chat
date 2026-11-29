// crates/app/ui/src/ipc.js
// Task 5 那张命令表的唯一前端镜像。这里**不** import @tauri-apps/api：
// invoke/listen 由 main.js 注入，于是 ipc.js 与 store.js 都能在 node --test 里跑（裁决 I）。
// 真实实现只剩 `makeIpc({ invoke, listen })` 的一次调用，见 main.js。

export const EV_PEERS = 'peers:changed'
export const EV_INBOX = 'inbox:new'
export const EV_OUTBOX = 'outbox:state'
export const EV_RECOVERED = 'store:recovered'
export const EV_CIRCLE = 'circle:changed'
// M5：局域网面三条（与 supervisor 的 EV_LAN* 常量逐字同）。
export const EV_LAN = 'lan:device'
export const EV_LAN_PENDING = 'lan:pending'
export const EV_LAN_INVITE = 'lan:invite'
// M4d：被踢专用通道（与 supervisor 的 EV_KICKED 逐字同）。payload = 被移出的 network_name 字符串。
export const EV_KICKED = 'circle:kicked'
// M4h：分享入向（与 supervisor 的 EV_SHARE 逐字同）。payload = { text, files:[{path,name,size}] }，
// 判据在 state.js normalizeShare。两个平面共用这一发：Android 由 Kotlin 直推，桌面由深链/托盘发。
export const EV_SHARE = 'share:arrived'

// spec §7 的分页口径。与 Rust 侧 `commands::PAGE` 同值——两边各自单源会漂移，
// 所以这条常量只被 ipc.js 导出一次，测试逐字钉住（ipc.test.js 第二条）。
export const PAGE = 200

export function makeIpc({ invoke, listen }) {
  return {
    circleStatus: () => invoke('circle_status', {}),
    createCircle: (displayName) => invoke('create_circle', { displayName }),
    joinCircle: (code, displayName) => invoke('join_circle', { code, displayName }),
    renameDevice: (displayName) => invoke('rename_device', { displayName }),
    leaveCircle: () => invoke('leave_circle', {}),
    // M4d：把圈内另一台设备移出圈子（对等可踢，I6 后圈主的设备也能踢）。
    // 回包是 `Vec<PeerDto>`（与 peers 同形），但它是**当下**快照而不是**踢后**快照：
    // 服务端摘行是即时的，本机的 roster 泵却还在下一轮——所以它可能仍带着刚踢掉那台，
    // 调用方只拿它当「踢成功了」的信号，名单由 store 乐观摘除 + 后台 peers:changed 收敛。
    circleKick: (hostname) => invoke('circle_kick', { hostname }),
    // M3b 登记项 3：刷新匹配码。门是「本机盘上有没有这串码」，不是身份——I6 后任何成员的 token
    // 都能刷/吊，只是加入方入圈时不留码，所以实际刷得动的还是创建方那台（Rust 侧 NO_LOCAL_CODE 说的就是这个）。
    // 回包 = 最新 circle_status，与 rename_device 同形。
    codeRefresh: () => invoke('code_refresh', {}),
    // 扫码加入的展示侧：6 位码 → 二维码 SVG（owner 端）。加入方入圈时不落码，故只有创建方那台调得到有效值。
    joinQrSvg: (code) => invoke('join_qr_svg', { code }),
    // 扫码加入的扫描侧（手机）：拉起相机扫码 → Rust 解析出 6 位码；桌面 stub 恒 Err。
    scanQr: () => invoke('scan_qr', {}),
    // 本机设备名：独立于圈子持久化（默认主机名）。set 会刷 LAN 名，已入圈时并走服务端改名。
    deviceName: () => invoke('device_name', {}),
    setDeviceName: (name) => invoke('set_device_name', { name }),
    rosterRefresh: () => invoke('roster_refresh', {}),
    peers: () => invoke('peers', {}),
    sendText: (target, body) => invoke('send_text', { target, body }),
    sendFile: (target, path) => invoke('send_file', { target, path }),
    inboxList: (peer = null, limit = PAGE, offset = 0) => invoke('inbox_list', { peer, limit, offset }),
    inboxMarkReadByPeer: (peer) => invoke('inbox_mark_read_by_peer', { peer }),
    inboxDelete: (id) => invoke('inbox_delete', { id }),
    // 会话内图片预览：Rust 从库里的 blob 读、编成 data URL 过界，**不产生新的磁盘副本**，
    // 也不把路径交给前端。null = 这条不适合预览（非图片/文件不在/超过 8MiB），退回文件卡片。
    inboxImage: (id) => invoke('inbox_image', { id }),
    // 历史管理：收件按会话（null = 全部）软删，返回行数；发件只清终态（已送达/失败）。
    inboxClear: (peer = null) => invoke('inbox_clear', { peer }),
    outboxClear: () => invoke('outbox_clear', {}),
    // 转发一条收到的消息到另一台设备：字节由 Rust 从库里 blob 重接，前端不持有路径。
    forwardInbox: (id, target) => invoke('forward_inbox', { id, target }),
    outboxList: () => invoke('outbox_list', {}),
    outboxRetry: (id, target) => invoke('outbox_retry', { id, target }),
    outboxCancel: (id, target) => invoke('outbox_cancel', { id, target }),
    saveTo: (id, dest) => invoke('save_to', { id, dest }),
    // M3c：手机的另存出口。回包是 Rust 表上的成品句，前端不建第二张文案表（裁决 3）。
    saveToMedia: (id) => invoke('save_to_media', { id }),
    // M3c：冷启动那一发挂起的分享，启动完成时取**一次**（spec §3 明写「一次性取用，不是轮询」）。
    pendingShare: () => invoke('pending_share', {}),
    // M4g（spec §6）：开机自启两位。读侧回**系统当下的真值**；写侧的回包同样是登记之后读回来的值
    // （落账不一致时 Rust 直接回 Err），所以调用方永远不必自己「乐观」一位。
    // 这条命令在 Android 上恒为 false / 一句人话——界面那行开关由 state.offersAutostart 收掉。
    autostartState: () => invoke('autostart_state', {}),
    autostartSet: (enabled) => invoke('autostart_set', { enabled }),
    // M4o：关于那一格的产品号。Rust 侧回的是 PackageInfo::version——与 Info.plist / APK versionName
    // 同一个源，所以前端这边**不许**再留一个数字（漂移过一次：crate 0.1.0 对 bundle 0.2.0）。
    appVersion: () => invoke('app_version', {}),
    // M6：检查更新。只问公开仓库的最新正式发布（仅版本号与下载页），下载/安装仍由用户点链接。
    // 这两条也进 ipc.test.js 的命令表与交叉门，少一条在运行期只会让那格一直空着。
    updateCheck: () => invoke('update_check', {}),
    updateOpen: (url) => invoke('update_open', { url }),
    // M5 九条（参数键 = Rust 命令形参的 camelCase 映射，ipc.test.js 逐字钉）
    lanScan: () => invoke('lan_scan', {}),
    lanPeers: () => invoke('lan_peers', {}),
    lanInterconnect: (host) => invoke('lan_interconnect', { host }),
    lanUnfriend: (host) => invoke('lan_unfriend', { host }),
    lanSendText: (host, body) => invoke('lan_send_text', { host, body }),
    lanSendFile: (host, path) => invoke('lan_send_file', { host, path }),
    lanAcceptPending: (id) => invoke('lan_accept_pending', { id }),
    lanRejectPending: (id) => invoke('lan_reject_pending', { id }),
    lanInvite: (host) => invoke('lan_invite', { host }),
    on: (event, handler) => listen(event, ({ payload }) => handler(payload)),
  }
}
