// crates/app/ui/src/ipc.js
// Task 5 那张命令表的唯一前端镜像。这里**不** import @tauri-apps/api：
// invoke/listen 由 main.js 注入，于是 ipc.js 与 store.js 都能在 node --test 里跑（裁决 I）。
// 真实实现只剩 `makeIpc({ invoke, listen })` 的一次调用，见 main.js。

export const EV_PEERS = 'peers:changed'
export const EV_INBOX = 'inbox:new'
export const EV_OUTBOX = 'outbox:state'
export const EV_RECOVERED = 'store:recovered'
export const EV_CIRCLE = 'circle:changed'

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
    rosterRefresh: () => invoke('roster_refresh', {}),
    peers: () => invoke('peers', {}),
    sendText: (target, body) => invoke('send_text', { target, body }),
    sendFile: (target, path) => invoke('send_file', { target, path }),
    inboxList: (peer = null, limit = PAGE, offset = 0) => invoke('inbox_list', { peer, limit, offset }),
    inboxMarkRead: (id) => invoke('inbox_mark_read', { id }),
    inboxDelete: (id) => invoke('inbox_delete', { id }),
    outboxList: () => invoke('outbox_list', {}),
    outboxRetry: (id, target) => invoke('outbox_retry', { id, target }),
    saveTo: (id, dest) => invoke('save_to', { id, dest }),
    on: (event, handler) => listen(event, ({ payload }) => handler(payload)),
  }
}
