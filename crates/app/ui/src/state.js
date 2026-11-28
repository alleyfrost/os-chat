// crates/app/ui/src/state.js
// 纯函数：不 import vue，不 import @tauri-apps/api，不碰任何全局对象（裁决 I）。
// 每个 apply*/set* 就地改传入对象（调用方给它套 reactive 代理，改动自然被追踪）。

export const ALL = 'all'

// M3c（spec §3）：分享入向的两句门。文案单源在前端这一处是**例外**——
// 它们不是「上游失败的翻译」（那是 Rust 表的地盘），而是「本机意图没条件落地」的说明，
// 与 composerHint 同档。SHARE_TARGET_GONE 出现的唯一路径是名单在 sheet 打开期间变了。
export const SHARE_NEED_CIRCLE = '你还没加入圈子——先加入一个圈子，才能把分享的东西发出去'
export const SHARE_TARGET_GONE = '那台设备已经不在了，请重新选一台'

const MAX_TS = Number.MAX_SAFE_INTEGER

export function initialState() {
  return {
    booted: false,
    notice: null,
    banner: false,
    // M4d：被踢 banner 位（spec §2.5）。`{ networkName } | null`——顶栏显示「你已被移出圈子 {networkName}」。
    // 独立于 notice：被踢是后端主动通知、不是用户动作失败，两条 UI 路径要分得开（EV_KICKED → 这里）。
    kicked: null,
    // M5：径向场景本身就是「全部」视图。active 是**面板的目标**，起态 null = 抽屉关着；
    // ALL 常量只剩 timeline(ALL) 的显式调用方（测试与旧分支），没有任何界面起于它。
    active: null,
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
      // F-4（spec §9）：局域网面降级人话（表驱动一句，非上游原文）。null = 局域网可用。
      lanError: null,
      // M3c（spec §5.1）：另存出口的形态，由 Rust 下发（'media' | 'dialog' | null）。
      // 前端不判平台、不建第二张表——这个值直接决定按钮的标签与走哪条命令。
      saveMode: null,
    },
    // M4g（spec §6）：开机自启的**系统真值**。起态 false = 关（Rust 侧没登记就是关），
    // 上屏前还要被 start() 那一发 autostart_state 覆写一次；覆写与否看平台（offersAutostart）。
    autostart: false,
    // M4o：产品号。起态是空串（读不到就不占一格），真值由 start() 那一发 app_version 填，
    // 源头是 Rust 的 PackageInfo——界面上不许有第二个版本号。
    appVersion: '',
    // M6：检查更新的结果。null = 没查过；status: checking / latest / available / error。
    // info 是 Rust 回的四字段（current/latest/has_update/url/notes），message 是错误人话。
    // 只活在这次浮层会话里，不落盘：版本号是包属性，读一次就够，留到下次启动没有意义。
    update: null,
    // M3c（spec §3）：分享面板送进来的「意图」——{ text: string|null, files: [{name,path,size}] } | null。
    // 它绝不自动发：只有用户在 ShareSheet 点名某台设备后 shareSend 才动传输。
    share: null,
    peers: [],
    inbox: [],
    outbox: [],
    // —— M5 局域网面切片（LanPeerDto 原样 camelCase）
    lan: { devices: [], scanning: false },
    pending: [],           // PendingDto 队列（弹窗串行消费）
    invite: null,          // InviteDto | null
    directs: [],           // 一次性直发卡片：{id,target,kind,text?,fileName?,state,via:'lan',errorCopy?,ts}
    fx: {},                // hostname | '__self' -> {kind:'ripple'|'flash'|'fail', seq}
    activeSource: 'circle', // 'circle' | 'lan'——Composer 的发送路由就认这一个位
    deviceName: '',        // 本机设备名：设置里改、持久化（默认主机名）；入圈/邀请都用它，不再每次填
    contextMenu: null,     // M4b-T2：{ x, y, items: [{label, action, danger, disabled}] } | null
  }
}

export function applyCircle(s, dto) {
  s.circle = { ...s.circle, ...dto }
  if (dto.recovered) s.banner = true // 裁决 C：事件 + 字段取或，不怕谁先到
  // M4d N9：「你已被移出圈子」讲的是上一圈的事。joined 读的是盘上凭证（Rust 侧 circle_joined），
  // 被踢那台要让它回到 true，只有 create/join 重签一份新配置这一条路——那种场合继续挂着被踢横幅就是假话。
  // joined=false 那一帧（拆机收尾自己发的 circle:changed）不动它，等用户 ack。
  if (dto.joined === true) s.kicked = null
}

export function applyPeers(s, list) {
  s.peers = list // 全量快照。排序与未读计数都在 Rust 侧算（Task 4 的 peers_snapshot）。
  retargetActive(s) // M5d：名单里出现对面报上来的那个名字 ⇒ 这一台机器开始合并，选中位跟着搬。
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

// M4l：进入会话改「一台设备一次 IPC」，本地按同一条规则翻转该设备的全部未读行，
// 返回真被翻掉的条数（0 = 这一屏没有事可做）。
// 角标不在这里动：它的权威是服务端快照（命令补发 peers:changed → applyPeers），
// 前端自造一个 0 会先掉后弹，抖一次。
export function markPeerRead(s, peer) {
  let n = 0
  for (const r of s.inbox) {
    if (r.fromHostname === peer && !r.read) {
      r.read = true
      n += 1
    }
  }
  return n
}

// 列表页是主源，但事件可能比正在途中的那一页更早到（发文件的当口点刷新，真机上必现）。
// 所以整页替换时把「页里没有、本地已有」的条目按同一规则合并回来：宁可短暂多一条，
// 不可抹掉一条——被抹掉的那条再也不会发第二次事件，用户看到的是「消息丢了」。
// M4-1：同 id 行保留本地 read 值——markPeerRead 刚翻过的 read 不被 pull 的旧页覆盖，
// 否则 watch 会看到 read 回退到 false 又触发一次标读（时序冲突）。
export function setInbox(s, rows) {
  const ids = new Set(rows.map((r) => r.id))
  const early = s.inbox.filter((r) => !ids.has(r.id))
  const prevMap = new Map(s.inbox.map((r) => [r.id, r]))
  s.inbox = []
  for (const r of rows) {
    const prev = prevMap.get(r.id)
    // prev 与新行同 read 态时复用旧对象：Vue 的 watch 按「对象身份」判变，
    // 新建一个 {…r} 会让 watch 误判为「又来一条未读」，触发 markPeer 再跑一次。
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
  // M5d：被并进圈子那一格的局域网未读也要进这个总数（同一台机器在环上只剩一格，
  // 顶栏那颗角标不许比环上的角标之和少）。没并上的局域网设备从来不算圈子总数，这里也不捞进来。
  return s.peers.reduce((n, p) => n + (p.unread || 0) + mergedUnread(s, p.hostname), 0)
}

export function applyRecovered(s) {
  s.banner = true
}

export function dismissBanner(s) {
  s.banner = false
}

// M4d 复评 N9：顶栏只有一处 banner 位置，两条真相（记录库重建 / 被移出圈子）不许同时占场。
// 判据与文案抽到这里而不是写在 App.vue 的 v-if 里——本仓没有组件级测试，放在纯函数里互斥这条才测得到。
// 被踢优先：「这台机器已经不在圈里」比「本机库重建过」更该占场。是压住、不是吞掉——
// banner 一位不动，用户 ack 掉被踢后恢复横幅照旧回来。
export function topBanner(s) {
  if (s.kicked) {
    return { kind: 'kicked', text: `你已被移出圈子 ${s.kicked.networkName}`, label: '我知道了' }
  }
  if (s.banner) {
    return {
      kind: 'recovered',
      text: '本机记录库损坏过，已自动重建：文件都还在，收发历史需要重新同步。',
      label: '知道了',
    }
  }
  return null
}

// 未知 kind 与坏 meta 都露 raw（Task 4 的 entry()/Task 5 的 out_row_dto 同规则）。
// 前端据此画「原文摘要 + 请升级」，绝不因为不认识就隐藏条目（spec §7）。
export function needsUpgrade(row) {
  return row.raw != null
}

export function setActive(s, peer) {
  s.active = peer
}

// —— M5：局域网面 reducer（口径注释与 Rust 侧一一对应）

// 快照整体换 devices——`scanning` 位不动：清位是 scan promise 落定（store 侧 finally）的职责。
export function setLanSnapshot(s, list) {
  s.lan = { devices: list, scanning: s.lan.scanning }
  retargetActive(s) // M5d：设备表换完要重问一次合并表（名单可能早就到了，chost 才到）。
}

export function setLanScanning(s, b) {
  s.lan = { ...s.lan, scanning: !!b }
}

// 事件驱动的单机更新：同 hostname **原位替换**（顺序变了用户会以为设备跳动），新设备追加尾部。
export function upsertLanDevice(s, d) {
  const i = s.lan.devices.findIndex((x) => x.hostname === d.hostname)
  if (i >= 0) s.lan.devices[i] = d
  else s.lan.devices.push(d)
  retargetActive(s) // M5d：ping/pong 里第一次带上 chost 就是这一台机器「入圈了」的最早信号。
}

// fx 是纯视觉脉冲：同键重放 seq 自增（Vue 按 :key 重挂才重播动画）。
export function setFx(s, key, kind) {
  const prev = s.fx[key]
  s.fx[key] = { kind, seq: prev ? prev.seq + 1 : 1 }
}

export function clearFx(s, key) {
  delete s.fx[key]
}

// pending 队列：同 id 覆盖（重发的帧带新 size），不重复入队。
export function pushPending(s, p) {
  const i = s.pending.findIndex((x) => x.id === p.id)
  if (i >= 0) s.pending[i] = p
  else s.pending.push(p)
}

// 按 id 移除并返回移除项；不在队里返回 undefined（超时清理与用户点击会赛跑，谁先到谁拿走）。
export function popPending(s, id) {
  const i = s.pending.findIndex((x) => x.id === id)
  if (i < 0) return undefined
  return s.pending.splice(i, 1)[0]
}

export function setInvite(s, p) {
  s.invite = p ?? null
}

// 直发卡片：`via:'lan'` 由 reducer 盖章（会话流渲染靠它画「局域网直连」chip），调用方不手写。
export function addDirect(s, r) {
  s.directs.push({ ...r, via: 'lan' })
}

export function updateDirect(s, id, patch) {
  const i = s.directs.findIndex((r) => r.id === id)
  if (i >= 0) Object.assign(s.directs[i], patch)
}

// §25.4 ①：Android 选择器回的是 `content://…/document/raw%3A%2Fstorage%2F…` 这种串，documentId
// 整段是百分号编码，直接取尾段会把这一串编码画上卡片。所以取两次尾段：先按分隔符切出 documentId，
// 解开百分号后再切一次（`raw:/a/b.txt` 解出来就带斜杠了）。解不开就原样留着——宁可显示那串编码，
// 也不发明一个名字。这只是**发出前那一帧**的占位名；真名以成功回包为准（store 侧覆盖）。
export function directFileName(path) {
  const tail = (p) => {
    const t = p.split(/[\\/]/).pop()
    return t === '' ? p : t
  }
  const raw = tail(path)
  if (!raw.includes('%')) return raw
  let decoded
  try {
    decoded = decodeURIComponent(raw)
  } catch {
    return raw
  }
  return tail(decoded)
}

// 面板双写：目标 + 来源面。Composer 只看 activeSource 这一个位路由发送。
export function setActivePeer(s, host, source) {
  s.active = host
  s.activeSource = source
}

export function setNotice(s, msg) {
  s.notice = msg ?? null
}

// M6：检查更新那一格的唯一 mutator。整体替换而不是逐字段合并——一次检查的结果是原子的，
// 「上一次 latest 的 info 配这一次 checking」没有任何一种画面需要。
export function setUpdate(s, patch) {
  s.update = patch ?? null
}

// M4d：被踢 banner 的唯一 mutator（spec §2.5）。EV_KICKED 的 payload 是裸 network_name 字符串，
// 这里包成 banner 要的 { networkName }；传 null（点「我知道了」）即清位。单一入口，不另造 clearKicked。
export function setKicked(s, networkName) {
  s.kicked = networkName == null ? null : { networkName }
}

// M4d（I4）：踢成功后只摘掉那一个节点。circle_kick 的回包是 engine.peers() 的当下快照，
// 而它读的 roster 可能还是踢前那一帧——整表覆盖会把已踢的那台又写回来。
// 权威收敛交给后台 roster 泵（peers:changed），乐观移除只负责「点完即没」。
export function removePeer(s, hostname) {
  const i = s.peers.findIndex((p) => p.hostname === hostname)
  if (i >= 0) s.peers.splice(i, 1)
}

// M4d（I3）：被踢上屏的同时清空圈子三张表与面板——未入网态不该残留 phantom 节点。
// 与 leaveCircle 同口径；circle 本身不动，由后端的 circle:changed 收口（前端不越权改入网态）。
export function applyKicked(s, networkName) {
  setKicked(s, networkName)
  s.peers = []
  s.inbox = []
  s.outbox = []
  setActive(s, null)
}

// —— M5d：跨平面合并（同一台手机在圈子面与局域网面只画一个节点）
// 一台机器两个名字：圈子面是 `dev-N`（intro-svc 发的序号），局域网面是 `lan-…`（每安装唯一，M5c-A）。
// 这两串永不相等，所以组件里那句 `seen.has(d.hostname)` 一次也没命中过：一台手机占两格、
// 会话流分两段、未读角标分两处。唯一的键是对面自己在 ping/pong 里报上来的 `circleHost`
//（Rust 侧 discovery 落进 Device、dto.rs 出界）；前端**不猜**——虚 IP 由同一个序号派生、显示名用户可以撞。
// 两条「不并」都要保住：报不上来（对面未入圈或版本旧）不并，报上来一个**不在本机名单里**的名字也不并
//（并过去等于把发送路由到一个 outbox 解析不出目标的名字——命令直接失败）。不并 beats 并错。

// 全篇唯一的键：局域网主机名 → 圈子面主机名。
// M5l：主键换成**设备唯一码** `deviceUid`（同机在两面报同一个码，异机必不同——名字照撞也不并）；
// 任一侧无 uid（旧版本/未上报）才回退 `chost`（对面自报的圈子名）。不并 beats 并错。
export function lanToCircle(s) {
  const byUid = new Map()
  for (const p of s.peers) if (p.deviceUid) byUid.set(p.deviceUid, p.hostname)
  const inRoster = new Set(s.peers.map((p) => p.hostname))
  const m = new Map()
  for (const d of s.lan.devices) {
    if (d.deviceUid) {
      const hit = byUid.get(d.deviceUid)
      if (hit) m.set(d.hostname, hit) // 主键：uid 相等
    } else if (d.circleHost && inRoster.has(d.circleHost)) {
      m.set(d.hostname, d.circleHost) // 回退：旧对端报圈子名
    }
  }
  return m
}

// 组件里那条 LAN 去重循环的唯一问法：这一格已经被圈子面认领，别再画第二个节点。
export function mergedLan(s, d) {
  return lanToCircle(s).has(d.hostname)
}

// 「这一台机器的所有名字」：会话流与自动标读都按这一组过滤。
// 两个方向都要——从圈子那格点进来要看得见局域网那一面的往来，反过来也一样：
// 同一台机器不该因为「从哪面打开」而看到不同的历史。
export function peerGroup(s, peer) {
  const m = lanToCircle(s)
  const names = new Set([peer])
  const own = m.get(peer)
  if (own) names.add(own)
  for (const [lanHost, chost] of m) if (chost === peer) names.add(lanHost)
  return names
}

// fx 的键：局域网那一格来的消息要闪在环上真实存在的那一格上。没并上的键就是它自己（那一格自己占着节点）；
// 换了没并上的名字，动画就打在一个不存在的 key 上，画面什么都不闪。
export function nodeKey(s, host) {
  return lanToCircle(s).get(host) ?? host
}

// 选中位跟着合并表搬：合并可以发生在「已经点开那一格」之后（先点局域网那一格、随后邀请入圈成功），
// 那一格此刻从环上消失，而 `active` 还指着它的旧名字——抽屉头的 select 会掉到别的设备上
//（`:value` 在 options 里找不到），Composer 也会继续走局域网直连。
// 在这里一次性搬（名单与设备表的三条 mutator 各调一次），比让每个读取点各自问一遍合并表少一摞漂移。
// 来源面连带改 'circle'：合并后的那一格就是圈子那一格，裁决「并历史，发送走圈子面」落在这一位上。
function retargetActive(s) {
  const key = nodeKey(s, s.active)
  if (key === s.active) return
  s.active = key
  s.activeSource = 'circle'
}

// 合并后那一格的角标 = 被并进来的局域网未读之和。圈子那一格自己的计数由调用方加（Rust 快照给的权威值）。
// 同库同表、按 hostname 分挂（commands.rs 的 unread 一份口径两家共用），所以局域网那一面的计数
// 不挂上来就会随被隐掉的那一格一起消失——消息还在，屏幕上却看不见。
export function mergedUnread(s, circleHost) {
  const m = lanToCircle(s)
  let n = 0
  for (const d of s.lan.devices) if (m.get(d.hostname) === circleHost) n += d.unread || 0
  return n
}

// ALL 视图里同一台机器只该有一个名字：局域网那一行的名字先换成圈子名单里的那位，
// 换不到才交回调用方自己的兜底（行自带的 fromDisplay / 裸 hostname）——前端不发明名字。
export function displayOf(s, host, fallback) {
  const name = lanToCircle(s).get(host) ?? host
  const p = s.peers.find((x) => x.hostname === name)
  return p ? p.displayName || p.hostname : fallback
}

// 会话流：收件 + 发件按时间升序合成。没 sentAt 的发件项一律排到最后——
// 队列里的东西没有可信时间戳，把它按「0」插进历史是最错的画法。
// `sort` 在 V8 里稳定（ES2019 起是规范），所以同 MAX_TS 的发件项维持 outbox 自身顺序。
// M5d：合并节点的会话流按「这一台机器的所有名字」过滤（peerGroup）——两个面的往来排成一条。
export function timeline(s, peer = s.active) {
  const names = peer === ALL ? null : peerGroup(s, peer)
  const items = []
  for (const r of s.inbox) {
    if (names && !names.has(r.fromHostname)) continue
    items.push({ key: `in:${r.id}`, dir: 'in', ts: r.receivedAt, row: r })
  }
  for (const r of s.outbox) {
    if (names && !names.has(r.target)) continue
    items.push({ key: `out:${r.id}:${r.target}`, dir: 'out', ts: r.sentAt ?? MAX_TS, row: r })
  }
  // M5：一次性直发也进会话流（右栏语义「你和这台设备的往来」不分面）。
  // ts 是本地发送时刻——直发没有服务端送达回执的时间戳可给。
  for (const r of s.directs) {
    if (names && !names.has(r.target)) continue
    items.push({ key: `direct:${r.id}`, dir: 'direct', ts: r.ts ?? MAX_TS, row: r })
  }
  items.sort((a, b) => a.ts - b.ts)
  return items
}

// 输入框那句提示（M3b spec §6 第 8 项的同族缺陷）：触屏上既没有 ⌘/Ctrl 键也没有「拖进窗口」，
// 桌面那句在手机上就是错的。判断搬进纯函数，Composer 只调用不判断。
export function composerHint({ isLan, linkReady, circleReady, platform }) {
  if (isLan) return linkReady ? '局域网直连：对方需要确认' : '对方不在局域网里'
  if (!circleReady) return '还没连上圈子'
  if (platform === 'android') return '输入后点发送'
  return '⌘/Ctrl + Enter 发送，文件可直接拖进窗口'
}

// 开机自启这一行给不给（M4g spec §6）。白名单而不是「!= android」：这一位背后是一条会在手机上
// 恒回 false 的命令，将来多出一种平台时，默认不给才是安全的方向（漏一行开关看得见，
// 点了一动不动的开关看不见）。'' = circle_status 还没回来，那一帧连平台都不知道。
export function offersAutostart(platform) {
  return platform === 'macos' || platform === 'windows' || platform === 'linux'
}

// 冷启动那一次 pending_share 要不要取（M4h spec §5.3）。判据不是「是不是桌面」，而是
// 「这个平台有没有注册面」——没有注册面就没有挂起槽，取它是白跑一趟 IPC。
// 于是白名单是 android（Kotlin 的 SharePlugin 槽）+ macos（platform.rs 的 DESKTOP_SHARE 槽），
// windows/linux 暂不给；将来给 Windows 加注册面时，这一行加一个名字就是全部的改动面。
// 与 offersAutostart 同样是白名单而不是取反：默认不给才是安全的方向。
export function offersShareIntake(platform) {
  return platform === 'android' || platform === 'macos'
}

// —— M3c 分享入向（spec §3）。形状由 Kotlin 的 SharePlugin 决定（Task 5 的载荷约定），
// 这里做三件事：不认的形状一律 null、缺 name 用路径末段兜、空意图不产生一张空白弹层。
export function normalizeShare(payload) {
  if (!payload || typeof payload !== 'object') return null
  const files = Array.isArray(payload.files)
    ? payload.files
        .filter((f) => f && typeof f.path === 'string' && f.path.length > 0)
        .map((f) => ({
          name: typeof f.name === 'string' && f.name ? f.name : f.path.split('/').pop(),
          path: f.path,
          size: Number.isFinite(f.size) ? f.size : 0,
        }))
    : []
  const text = typeof payload.text === 'string' && payload.text.length > 0 ? payload.text : null
  if (text === null && files.length === 0) return null
  return { text, files }
}

export function setShare(s, share) {
  s.share = share
}

export function clearShare(s) {
  s.share = null
}

// 弹层上那一行摘要：文件优先显示「N 个文件」，纯文本显示前 60 字。内容不进日志（spec §3 末），
// 这只是屏幕上的一次呈现。
// 入参契约：必须是 normalizeShare 的输出（或 state.share 本身）——text 是 string|null、files 恒为数组。
// 传原始载荷进来就是调用方的错，这里不做第二遍净化。
export function shareSummary(share) {
  if (!share) return ''
  const parts = []
  if (share.text !== null) parts.push(share.text.length > 60 ? `${share.text.slice(0, 60)}…` : share.text)
  if (share.files.length > 0) parts.push(`${share.files.length} 个文件`)
  return parts.join(' · ')
}

// M4c-T1：抽屉头拼「label · Xms」。PeerDto 已带 rttMs（LanPeerDto 不带）；
// null/undefined/NaN 一律退回纯 label，别让屏幕出现「NaNms」。
export function drawerTitleWithRtt(label, rttMs) {
  if (!Number.isFinite(rttMs)) return label
  return `${label} · ${rttMs}ms`
}

// M4c-T2：径向节点 RTT 副标题。离线时即使有上次 RTT 也不显——别让屏幕暗示一个已死设备还活着。
export function rttSubtitle(rttMs, online) {
  if (!online || !Number.isFinite(rttMs)) return ''
  return `${rttMs}ms`
}

// M4c-T3：键盘导航的循环算术。Tab/下方向键 +1，Shift+Tab/上方向键 -1，在 [0, total) 循环。
// total=0 返回 -1（没节点可聚焦）；current=-1（起态没聚焦）按方向进到首/末。
export function cycleIndex(current, total, step) {
  if (total <= 0) return -1
  if (step === 0) return current < 0 || current >= total ? -1 : current
  if (current < 0) return step > 0 ? 0 : total - 1
  return ((current + step) % total + total) % total
}

// PC-2：Esc 键的多层收口。settings 浮层压在抽屉之上（DOM 层级与视觉层级都如此），
// Esc 是"从最上层往外收一层"——settings 开着就先关它，没开才轮到抽屉；都没开返 null，
// 调用方据此不动 preventDefault（别抢别处的 Esc，比如 ContextMenu 自己接的那条）。
// 抽出来是因为 onKeydown 顶上 `nodes.length === 0` 那条早退把整段 Escape 走不到：
// 未入网 / 圈友全离线时节点数是 0，settings 浮层键盘上关不掉——这是它本身的缺陷，
// 不是抽出来后由调用方绕开就够的，调用方还要把 Escape 分支挪到那条早退**之前**。
export function escapeTarget(settingsOpen, active) {
  if (settingsOpen) return 'settings'
  if (active != null) return 'drawer'
  return null
}

// M4c-T4：节点悬停浮层。圈子设备显虚 IP（圈子共享同一个虚 IP，不是 peer 自己的字段），
// 局域网设备显 LAN IP（节点自带 ip 字段）。RTT 用 rttSubtitle 同一套口径（在线才显）。
// 返回 null = 没值得显的细节（虚 IP 空 / LAN IP 缺），调用方据此决定要不要画浮层。
export function nodePopover(node, virtualIpv4) {
  const ipValue = node.source === 'circle' ? (virtualIpv4 || '') : (node.ip || '')
  if (!ipValue) return null
  return {
    hostname: node.hostname,
    ipLabel: node.source === 'circle' ? '虚 IP' : 'LAN IP',
    ipValue,
    rtt: rttSubtitle(node.rttMs, node.online),
    unread: node.unread || 0,
  }
}

// M3h：反相层的相位来源。`.orbit` 的 computed transform 就是一个旋转矩阵，θ=atan2(b,a) 直接给出
// 「这一圈已经走了多少」，θ/360*period 即已走的秒数——不需要 WAAPI（Element.getAnimations 是 Chrome 84+，
// 下限机 Chrome/78 上是 undefined）。它必须在渲染路径上不抛：抛了等于整棵场景挂不上。
// 判不了就交 NaN，由调用方退回 -0s（新挂载的节点从 0° 起转，是旧行为，不是回归）。
export function orbitDriftSeconds(transformString, periodS) {
  if (!Number.isFinite(periodS) || periodS <= 0) return NaN
  if (transformString === 'none') return 0
  const inner = /^matrix\(([^)]*)\)$/.exec(transformString || '')
  if (!inner) return NaN
  const parts = inner[1].split(',').map((x) => Number(x))
  if (parts.length !== 6 || parts.some((n) => !Number.isFinite(n))) return NaN
  let deg = (Math.atan2(parts[1], parts[0]) * 180) / Math.PI
  if (deg < 0) deg += 360 // 反相层的延迟必须落在 [0, period)，−90° 就是 270°
  return (deg / 360) * periodS
}

// PC-7：节点悬停浮层 300ms 延迟的判据。Scene.vue 原本 onNodeEnter 即时设 `hoveredKey = n.key`
// 又在 setTimeout 300ms 后再赋同一个值——延迟完全失效，鼠标扫过节点一路弹浮层。
// 抽出来是因为「延迟到才显」这条判据在组件里直接写没法单测（依赖 timer + ref 组合）。
// 入参契约：pendingKey 是「打算悬停的节点 key」，鼠标 enter 即设、leave 即清；elapsedMs 是
// 自 enter 以来经过的毫秒（由 timer 回调或真实时钟驱动）。判据钉死「没 pending 不显；elapsedMs
// < POPOVER_DELAY_MS 不显；否则显」——调用方据此决定 popoverInfo 是 null 还是计算浮层内容。
// 常量同导出：Scene.vue 与任何别处都引这一个数，不在组件里再写 300。
export const POPOVER_DELAY_MS = 300
export function popoverVisible(pendingKey, elapsedMs) {
  if (!pendingKey) return false
  return elapsedMs >= POPOVER_DELAY_MS
}

// §14 登记项（窄屏右缘溢出 ~29px）：浮层原来直接拿指针的 clientX/clientY 当 left/top，
// 手机上长按点贴右缘时整盒（min-width 140）被推到视口外。夹取放在纯函数里是因为组件里
// 量到的盒宽随内容变（「移出圈子」比「重命名」宽），写死一个偏移量迟早对不上。
// 盒比视口还宽时钉左/上内边距——负 left 会把菜单推到另一侧屏幕外。
export function floatBox({ x, y, width, height, viewportWidth, viewportHeight, pad }) {
  return {
    left: Math.max(pad, Math.min(x, viewportWidth - pad - width)),
    top: Math.max(pad, Math.min(y, viewportHeight - pad - height)),
  }
}

// PC-9：输入法（IME）组态期的 Enter 不许发送。Composer.vue 原本用 Vue 的 `.enter` 修饰符
// 直发——它不查 isComposing，中文用户按 Enter 确认候选词会把没落地的整段文本飞出去。
// 抽出纯函数的硬动机：让组态期判据可测（组件里直接写 `if (!e.isComposing && ...) send()`
// 没法单测，因为条件依赖一个动态事件对象）。入参契约：传 keydown 事件的四个位——
// isComposing（IME 组态中）、keyCode（229 是老 Chrome 的 IME 终态键码）、metaKey/ctrlKey/shiftKey。
// 判据钉死：组态期或 229 一律不发；非组态期需 (meta 或 ctrl) + Enter，且 shift 不压——
// Shift+Enter 是手动换行的信号，与「Enter=换行」的 textarea 默认对齐。
export function shouldSendOnEnter({ isComposing, keyCode, metaKey, ctrlKey, shiftKey }) {
  // IME 组态期（composition 仍在进行）：候选词还没落地，任何 Enter 都是 IME 内部确认
  if (isComposing) return false
  // 老 Chrome（78 系列在 M3e 的下限里）不发 isComposing=true，用 keyCode=229 表示「键落入 IME」
  if (keyCode === 229) return false
  // 不是 Enter 键的不是我们的事
  if (keyCode !== 13) return false
  // Shift 压着 = 手动换行的信号，让 textarea 默认处理（Cmd/Ctrl + Shift + Enter 也不发）
  if (shiftKey) return false
  // 必须 Cmd 或 Ctrl——纯 Enter 是换行
  return !!(metaKey || ctrlKey)
}
