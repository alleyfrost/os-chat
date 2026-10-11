// crates/app/ui/src/store.js
// 本文件是前端唯一持有 vue 依赖的地方（reactive 只是「让状态可变并被组件追踪」）。
// ipc 从外面注入：测试给假实现，main.js 给真实现（裁决 I）。

import { reactive } from 'vue'
import { EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED } from './ipc.js'
import * as S from './state.js'

export function createStore(ipc) {
  const state = reactive(S.initialState())
  let listening = false

  // 用户点出来的动作：成功清 notice，失败把 reject 的字符串原样写进 notice。
  // 「原样」是前提——Rust 侧那四个错误源产出的已经是表驱动中文（Task 5 注意 4），
  // 前端再加工一次就是第二处文案。
  async function attempt(fn) {
    try {
      const value = await fn()
      S.setNotice(state, null)
      return { ok: true, value }
    } catch (e) {
      S.setNotice(state, String(e))
      return { ok: false, value: null }
    }
  }

  // 后台拉取：三条列表一起读，未入网时的 NET_NOT_READY 静默吞掉（裁决 K）。
  async function pull() {
    const [peers, inbox, outbox] = await Promise.all([
      ipc.peers().catch(() => null),
      ipc.inboxList().catch(() => null),
      ipc.outboxList().catch(() => null),
    ])
    if (peers) S.applyPeers(state, peers)
    if (inbox) S.setInbox(state, inbox)
    if (outbox) S.setOutbox(state, outbox)
  }

  async function start() {
    if (!listening) {
      listening = true
      await ipc.on(EV_PEERS, (p) => S.applyPeers(state, p))
      await ipc.on(EV_INBOX, (p) => S.upsertInbox(state, p))
      await ipc.on(EV_OUTBOX, (p) => S.applyOutEvent(state, p))
      await ipc.on(EV_RECOVERED, () => S.applyRecovered(state))
    }
    const r = await attempt(() => ipc.circleStatus())
    if (r.ok && r.value) {
      S.applyCircle(state, r.value)
      state.booted = true
      if (r.value.joined) await pull()
    }
  }

  // 入网两条路径的共同体：命令内部已经 bootstrap，回包就是最新 circle_status（Task 5）。
  // 返回 ready 给按钮决定要不要转圈——`ready=false` 是「正在重试」，不是失败。
  async function onboard(fn) {
    const r = await attempt(fn)
    if (!r.ok || !r.value) return false
    S.applyCircle(state, r.value)
    await pull()
    return !!r.value.ready
  }

  return {
    state,
    start,
    pull,
    createCircle: (displayName) => onboard(() => ipc.createCircle(displayName)),
    joinCircle: (code, displayName) => onboard(() => ipc.joinCircle(code, displayName)),
    async refreshPeers() {
      const r = await attempt(() => ipc.rosterRefresh())
      if (r.ok && r.value) S.applyPeers(state, r.value)
    },
    select: (peer) => S.setActive(state, peer),
    async sendText(target, body) {
      const r = await attempt(() => ipc.sendText(target, body))
      if (r.ok && r.value) S.upsertOutbox(state, r.value)
    },
    async sendFile(target, path) {
      const r = await attempt(() => ipc.sendFile(target, path))
      if (r.ok && r.value) S.upsertOutbox(state, r.value)
    },
    async markRead(id) {
      const r = await attempt(() => ipc.inboxMarkRead(id))
      if (r.ok && r.value) S.upsertInbox(state, r.value)
    },
    async remove(id) {
      const r = await attempt(() => ipc.inboxDelete(id))
      if (r.ok) S.removeInbox(state, id)
    },
    // retry 的回包是 ()。前端不猜「现在应该是 queued」，重取一次列表：
    // 一次 IPC 换「列表是行的唯一真相」这条规则不破，值。
    async retry(id, target) {
      const r = await attempt(() => ipc.outboxRetry(id, target))
      if (r.ok) await pull()
    },
    async saveTo(id, dest) {
      const r = await attempt(() => ipc.saveTo(id, dest))
      return r.ok
    },
  }
}
