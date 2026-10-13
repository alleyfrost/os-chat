// crates/app/ui/src/store.js
// 本文件是前端唯一持有 vue 依赖的地方（reactive 只是「让状态可变并被组件追踪」）。
// ipc 从外面注入：测试给假实现，main.js 给真实现（裁决 I）。

import { reactive, watch } from 'vue'
import { EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE } from './ipc.js'
import * as S from './state.js'

export function createStore(ipc) {
  const state = reactive(S.initialState())
  // 逐事件记账而不是单个布尔：一个布尔只能说「来过」，说不清哪一条没绑上。
  // 绑成功的事件名才进集合，于是下一次 start() 只补没绑成的那几条（注意 5：start 可重复）。
  const boundEvents = new Set()

  // 五个事件名与各自的落点，集中一处声明；绑定逻辑因此只有一份。
  const listeners = [
    [EV_PEERS, (p) => S.applyPeers(state, p)],
    [EV_INBOX, (p) => S.upsertInbox(state, p)],
    [EV_OUTBOX, (p) => S.applyOutEvent(state, p)],
    [EV_RECOVERED, () => S.applyRecovered(state)],
    // F-7：boot 那次 circle_status 拉在异步装配之前，ready 缓存成 false 就没人再改——
    // 装配每轮收口都重推同形 DTO，applyCircle 是覆盖合并，重复推送无害。
    [EV_CIRCLE, (p) => S.applyCircle(state, p)],
  ]

  // 每条监听独立 try/catch：ipc.on 是跨界调用，任何一条都可能 reject。
  // 一条 reject 若打断整个绑定块，后果是三头一起坏：后面的监听永远绑不上（事件从此不再进来）、
  // 下一次 start() 也不会再补绑（跳过判断只认「进过这个块」，不认那一条到底绑成了没有）、
  // 而 main.js 的 store.start() 不挂 .catch（理由见下面 start() 的注释），界面就无限期停在「加载中…」。
  // 绑定失败同样不写 notice——裁决 K 的口径：后台路径不出错误框，重试留给下一次 start()。
  async function bindListeners() {
    for (const [name, handler] of listeners) {
      if (boundEvents.has(name)) continue
      try {
        await ipc.on(name, handler)
        boundEvents.add(name)
      } catch {
        // 没绑上就不记账：这一条留到下一次 start() 重试。
      }
    }
  }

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

  // start() 因此不会 reject：监听绑定自己吞失败，circle_status 走 attempt（它也不抛）。
  // 这就是 main.js 那句 store.start() 不挂 .catch 的理由——不是漏了，是不可能走到。
  async function start() {
    await bindListeners()
    const r = await attempt(() => ipc.circleStatus())
    if (r.ok && r.value) {
      // booted 只取决于 circle_status 成功，与监听绑定成不成功无关：
      // 少一条监听是「少一路推送」，界面卡住不许拿它当理由。
      S.applyCircle(state, r.value)
      state.booted = true
      if (r.value.joined) await pull()
    }
  }

  // spec §7 的未读角标要能自己收掉：进入某个会话 = 读完它。
  // 三条口径：
  // 1. `all` 视图不翻已读——那里的角标是「几个会话有新鲜事」的汇总，自动清零等于抹掉左栏唯一的信息。
  // 2. 后台动作，失败静默（用户什么都没做，红字是噪音）。
  // 3. marked 防同一会话内的重复请求；失败不退回——退回后 M4-1 的 select→pull→setInbox
  //    会在同一个 tick 里再触发一次 watch，等于立刻重试，不是测试意图的「下次状态变化再试」。
  //    重试的出口是 select：切走再切回清掉 marked，给失败的那条第二次机会。
  const marked = new Set()
  async function markOne(id) {
    try {
      const row = await ipc.inboxMarkRead(id)
      if (row) S.upsertInbox(state, row)
    } catch {
      // 不退回 marked：重试由下一次 select 清掉 marked 后自然发生。
    }
  }

  // watch 建在组件作用域之外，所以不会自动停——但它只引用本 store 自己的 state，
  // store 不可达时整张图一起回收，测试里反复 createStore 不会攒下全局监听。
  watch(
    () => state.inbox.filter((r) => !r.read && state.active !== S.ALL && r.fromHostname === state.active),
    (rows) => {
      for (const r of rows) {
        if (marked.has(r.id)) continue
        marked.add(r.id)
        void markOne(r.id)
      }
    },
  )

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
    async renameDevice(displayName) {
      const r = await attempt(() => ipc.renameDevice(displayName))
      if (r.ok && r.value) S.applyCircle(state, r.value)
      return r.ok
    },
    async leaveCircle() {
      const r = await attempt(() => ipc.leaveCircle())
      if (r.ok && r.value) S.applyCircle(state, r.value)
      // 退圈后清空 peers/inbox/outbox——未入网态不该残留旧数据
      if (r.ok && r.value && !r.value.joined) {
        S.applyPeers(state, [])
        state.inbox = []
        state.outbox = []
        S.setActive(state, S.ALL)
      }
      return r.ok
    },
    async refreshPeers() {
      const r = await attempt(() => ipc.rosterRefresh())
      if (r.ok && r.value) S.applyPeers(state, r.value)
    },
    select: (peer) => {
      S.setActive(state, peer)
      // M4-1：切会话时重取列表——事件泵丢一帧（Lagged）后没有别的纠正出口。
      // setTimeout(0) 延后到宏任务：让 markRead 的 watch 先在同一 tick 跑完，
      // pull 的 setInbox 不会与它抢着触发 watch（时序冲突会让 markRead 多调一次）。
      // pull() 静默吞错（裁决 K），不阻塞 UI。
      // marked.clear() 给失败的那条第二次机会——markOne 失败不再退回 marked（同 tick 立刻重试不是设计意图）。
      marked.clear()
      setTimeout(() => void pull(), 0)
    },
    // spec §7：恢复事实是「一次性横幅」，不是弹窗、也不是每次读取都重提的常驻状态。
    // 关掉就地写 banner=false；重启后又从 circle_status.recovered 读到 true 是 Plan A 的语义
    // （Task 4 的 recovered 是 AtomicBool，进程活着期间不回落），横幅只在首帧出现一次即可。
    dismissBanner: () => S.dismissBanner(state),
    async sendText(target, body) {
      const r = await attempt(() => ipc.sendText(target, body))
      if (r.ok && r.value) S.upsertOutbox(state, r.value)
      // 返回值可判定：Composer 拿它决定清不清草稿——失败清草稿就是丢用户的输入。
      // notice 已由 attempt 写好（裁决 3：组件不拼第二处文案），这里只出成败。
      return r.ok
    },
    async sendFile(target, path) {
      const r = await attempt(() => ipc.sendFile(target, path))
      if (r.ok && r.value) S.upsertOutbox(state, r.value)
      return r.ok
    },
    async markRead(id) {
      const r = await attempt(() => ipc.inboxMarkRead(id))
      if (r.ok && r.value) S.upsertInbox(state, r.value)
    },
    async remove(id) {
      const r = await attempt(() => ipc.inboxDelete(id))
      if (r.ok) S.removeInbox(state, id)
    },
    // retry 的回包是 ()。前端不猜「现在应该是 queued」，而是重取一次列表：
    // 代价是 pull() 的三条 IPC（peers / inbox_list / outbox_list），不是一条。
    // 换的是「列表是行的唯一真相」这条规则不破，值。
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
