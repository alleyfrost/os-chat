// crates/app/ui/src/state.js
// 纯函数：不 import vue，不 import @tauri-apps/api，不碰任何全局对象（裁决 I）。
// 每个 apply*/set* 就地改传入对象（调用方给它套 reactive 代理，改动自然被追踪）。

export const ALL = 'all'

const MAX_TS = Number.MAX_SAFE_INTEGER

export function initialState() {
  return {
    booted: false,
    notice: null,
    banner: false,
    active: ALL,
    circle: {
      joined: false,
      ready: false,
      networkName: '',
      displayName: '',
      hostname: '',
      virtualIpv4: '',
      platform: '',
      currentCode: null,
      recovered: false,
      errorCopy: null,
    },
    peers: [],
    inbox: [],
    outbox: [],
  }
}

export function applyCircle(s, dto) {
  s.circle = { ...s.circle, ...dto }
  if (dto.recovered) s.banner = true // 裁决 C：事件 + 字段取或，不怕谁先到
}

export function applyPeers(s, list) {
  s.peers = list // 全量快照。排序与未读计数都在 Rust 侧算（Task 4 的 peers_snapshot）。
}

export function upsertInbox(s, row) {
  const i = s.inbox.findIndex((r) => r.id === row.id)
  if (i >= 0) {
    s.inbox[i] = row
    return false
  }
  let j = s.inbox.length
  while (j > 0 && s.inbox[j - 1].receivedAt > row.receivedAt) j--
  s.inbox.splice(j, 0, row)
  return true
}

// 列表页是主源，但事件可能比正在途中的那一页更早到（发文件的当口点刷新，真机上必现）。
// 所以整页替换时把「页里没有、本地已有」的条目按同一规则合并回来：宁可短暂多一条，
// 不可抹掉一条——被抹掉的那条再也不会发第二次事件，用户看到的是「消息丢了」。
// M4-1：同 id 行保留本地 read 值——markRead 刚翻过的 read 不被 pull 的旧页覆盖，
// 否则 watch 会看到 read 回退到 false 又触发一次 markRead（时序冲突）。
export function setInbox(s, rows) {
  const ids = new Set(rows.map((r) => r.id))
  const early = s.inbox.filter((r) => !ids.has(r.id))
  const prevMap = new Map(s.inbox.map((r) => [r.id, r]))
  s.inbox = []
  for (const r of rows) {
    const prev = prevMap.get(r.id)
    // prev 与新行同 read 态时复用旧对象：Vue 的 watch 按「对象身份」判变，
    // 新建一个 {…r} 会让 watch 误判为「又来一条未读」，触发 markOne 再跑一次。
    // M4-1：select→pull→setInbox 在同一个 tick 里，marked 已 delete 的那条会被二次拉起。
    upsertInbox(s, prev && prev.read === r.read ? prev : (prev ? { ...r, read: prev.read } : r))
  }
  for (const r of early) upsertInbox(s, r)
}

export function removeInbox(s, id) {
  const i = s.inbox.findIndex((r) => r.id === id)
  if (i >= 0) s.inbox.splice(i, 1)
}

const outKey = (r) => `${r.id}|${r.target}`

// 用户刚点发送：把回包的那几张「排队中」卡插进列表（裁决 F：返回值即这一次操作的真相）。
export function upsertOutbox(s, rows) {
  const next = [...s.outbox]
  for (const r of rows) {
    const i = next.findIndex((o) => outKey(o) === outKey(r))
    if (i >= 0) next[i] = { ...r, sent: next[i].sent ?? null }
    else next.push({ ...r, sent: null })
  }
  s.outbox = next
}

// `outbox_list` 的整页：行以库为准，进度以内存为准，两者按 id|target 对齐。
export function setOutbox(s, rows) {
  const prev = s.outbox
  s.outbox = rows.map((r) => {
    const hit = prev.find((o) => outKey(o) === outKey(r))
    return { ...r, sent: hit ? hit.sent ?? null : null }
  })
}

// `outbox:state` 的合并。找不到同键行就什么都不做（裁决 J）。
export function applyOutEvent(s, ev) {
  const i = s.outbox.findIndex((o) => outKey(o) === outKey(ev))
  if (i < 0) return false
  const row = s.outbox[i]
  row.state = ev.state
  row.errorToken = ev.errorToken ?? null
  row.errorCopy = ev.errorCopy ?? null
  row.attempts = ev.attempts
  // queued / failed 事件的 sent 恒为 null（Plan A Task 7：只有 sending 与 delivered 带进度），
  // 所以「重排队即抹掉百分比」这一条不需要额外分支，写出来反而是两处规则。
  row.sent = ev.sent ?? null
  // sentAt 只在 delivered 事件非 null（Rust 侧 dto.rs:171 顶注）；其他事件不能把它抹掉——
  // 抹掉就等于「送达时刻丢了」，界面上那行 stamp 会退回「待发送」说谎（F-2 的另一半）。
  if (ev.sentAt != null) row.sentAt = ev.sentAt
  return true
}

export function progressOf(row) {
  if (!row.totalSize || row.totalSize <= 0) return null
  if (row.sent == null) return null
  return Math.min(1, row.sent / row.totalSize)
}

export function peerUnread(s, host) {
  const p = s.peers.find((x) => x.hostname === host)
  return p ? p.unread : 0
}

export function unreadTotal(s) {
  return s.peers.reduce((n, p) => n + (p.unread || 0), 0)
}

export function applyRecovered(s) {
  s.banner = true
}

export function dismissBanner(s) {
  s.banner = false
}

// 未知 kind 与坏 meta 都露 raw（Task 4 的 entry()/Task 5 的 out_row_dto 同规则）。
// 前端据此画「原文摘要 + 请升级」，绝不因为不认识就隐藏条目（spec §7）。
export function needsUpgrade(row) {
  return row.raw != null
}

export function setActive(s, peer) {
  s.active = peer
}

export function setNotice(s, msg) {
  s.notice = msg ?? null
}

// 会话流：收件 + 发件按时间升序合成。没 sentAt 的发件项一律排到最后——
// 队列里的东西没有可信时间戳，把它按「0」插进历史是最错的画法。
// `sort` 在 V8 里稳定（ES2019 起是规范），所以同 MAX_TS 的发件项维持 outbox 自身顺序。
export function timeline(s, peer = s.active) {
  const items = []
  for (const r of s.inbox) {
    if (peer !== ALL && r.fromHostname !== peer) continue
    items.push({ key: `in:${r.id}`, dir: 'in', ts: r.receivedAt, row: r })
  }
  for (const r of s.outbox) {
    if (peer !== ALL && r.target !== peer) continue
    items.push({ key: `out:${r.id}:${r.target}`, dir: 'out', ts: r.sentAt ?? MAX_TS, row: r })
  }
  items.sort((a, b) => a.ts - b.ts)
  return items
}
