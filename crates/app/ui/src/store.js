// crates/app/ui/src/store.js
// 本文件是前端唯一持有 vue 依赖的地方（reactive 只是「让状态可变并被组件追踪」）。
// ipc 从外面注入：测试给假实现，main.js 给真实现（裁决 I）。

import { reactive, watch } from 'vue'
import {
  EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE,
  EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE, EV_KICKED, EV_SHARE,
} from './ipc.js'
import * as S from './state.js'

export function createStore(ipc) {
  const state = reactive(S.initialState())
  // 逐事件记账而不是单个布尔：一个布尔只能说「来过」，说不清哪一条没绑上。
  // 绑成功的事件名才进集合，于是下一次 start() 只补没绑成的那几条（注意 5：start 可重复）。
  const boundEvents = new Set()

  // 十个事件名与各自的落点，集中一处声明；绑定逻辑因此只有一份。
  const listeners = [
    [EV_PEERS, (p) => S.applyPeers(state, p)],
    [EV_INBOX, (p) => {
      // M5：只有**新行**闪一下来源节点（U39 的「落收件箱 + 闪烁」）。
      // upsertInbox 返回 false 就是重播——角标不跳、动画也不许重播，同一个「是不是一条新消息」的口径。
      // M5d：键先过合并表——局域网那一格来的行属于一台已在圈里的机器时，环上没有那一格，
      // 不换过来就是打在一个不存在的 key 上（画面什么都不闪，U39 断在这里）。
      if (S.upsertInbox(state, p)) {
        S.setFx(state, S.nodeKey(state, p.fromHostname), 'flash')
        // 中心球同时起一圈波纹：新消息进门这件事，在球上也有一下（原先是只在「发出」与「扫描」时才有）。
        S.setFx(state, '__self', 'ripple')
      }
    }],
    [EV_OUTBOX, (p) => {
      S.applyOutEvent(state, p)
      // 圈子面失败：目标节点红脉冲。直发面不经 outbox——lanSend* 的失败分支自己脉冲（U40 两面都有画面）。
      if (p.state === 'failed') S.setFx(state, p.target, 'fail')
    }],
    [EV_RECOVERED, () => S.applyRecovered(state)],
    // F-7：boot 那次 circle_status 拉在异步装配之前，ready 缓存成 false 就没人再改——
    // 装配每轮收口都重推同形 DTO，applyCircle 是覆盖合并，重复推送无害。
    [EV_CIRCLE, (p) => S.applyCircle(state, p)],
    // —— M5 局域网三路。EV_LAN 不动 fx：心跳类快照帧太密，把每帧都当「新消息」闪一遍就是频闪灯。
    [EV_LAN, (p) => {
      S.upsertLanDevice(state, p)
      // 排队的直发只认「这台设备现在在线」：上线事件到了才拨，免得对着离线设备反复重拨。
      if (p && p.online) void flushLanQueue()
    }],
    [EV_LAN_PENDING, (p) => S.pushPending(state, p)],
    [EV_LAN_INVITE, (p) => S.setInvite(state, p)],
    // M4d：被踢专用通道（payload = 裸 network_name）。落 kicked 而非 notice——后端主动通知与
    // 用户动作失败是两条 UI 路径（spec §2.4）。applyKicked 同时清圈子三张表与面板（I3）：
    // 被踢后本机已是未入网态，残留的 phantom 节点会让顶栏圆点与径向场景继续「假装还在圈里」。
    [EV_KICKED, (nn) => S.applyKicked(state, nn)],
    // M4h：桌面分享入向的事件通道（深链 / Finder 打开方式 / 托盘剪贴板都从这一发进来）。
    // 落点与 Android 的 Kotlin 直推共用 shareArrived 那一个门——joined 判据、空意图判据只有一份。
    // 与 __oschatShare 的分工是来源而不是判据：钩子那条是 Kotlin 的跨界调用，这条是 Rust 的事件泵。
    [EV_SHARE, (p) => shareArrived(p)],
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
      // M5：error 一并带出——直发卡片要把同一句人话贴在失败气泡上（errorCopy）。
      // notice 仍然只在这里写这一次：消费方拿字符串补卡片，不许再 setNotice 第二遍（裁决 3）。
      return { ok: false, value: null, error: String(e) }
    }
  }

  // 图片预览缓存：id → Promise<string|null>。只住在这个闭包里，不进 state（不参与序列化、
  // 也不进测试快照）；同一条消息重渲染多少次都只打一次 IPC。重启后进程重来，缓存自然清空，
  // 图片仍从库里 blob 重新读——**这里没有第二份磁盘副本**。
  const imageCache = new Map()
  function imageOf(id) {
    if (!imageCache.has(id)) {
      imageCache.set(id, ipc.inboxImage(id).catch(() => null))
    }
    return imageCache.get(id)
  }

  // —— M3c 分享入向（spec §3）。两条来源（Kotlin 推 + 启动一次性取）都汇进 shareArrived 这一个门。
  async function shareArrived(payload) {
    const share = S.normalizeShare(payload)
    if (!share) return false // 空意图不弹层，也不写 notice：Kotlin 已经丢掉了那一发
    if (!state.circle.joined) {
      S.setNotice(state, S.SHARE_NEED_CIRCLE)
      return false
    }
    S.setShare(state, share)
    return true
  }

  // 绝不自动发（spec §3）：目标必须由用户在 ShareSheet 上点定。名单变了就报那句门。
  // 文件逐条发、一条失败即停——剩下的不猜对方要不要；全成才清意图。
  async function shareSend(target) {
    const share = state.share
    if (!share) return false
    if (!state.peers.some((p) => p.hostname === target)) {
      S.setNotice(state, S.SHARE_TARGET_GONE)
      return false
    }
    let ok = true
    if (share.text !== null) ok = (await attempt(() => ipc.sendText(target, share.text))).ok
    if (ok) {
      for (const f of share.files) {
        const r = await attempt(() => ipc.sendFile(target, f.path))
        if (!r.ok) { ok = false; break }
      }
    }
    if (ok) S.clearShare(state)
    return ok
  }

  // 后台拉取：圈子三面 + LAN 快照一起读，未入网时的 NET_NOT_READY 静默吞掉（裁决 K）。
  // F-3：第四条腿是 lan_peers 的真相快照——EV_LAN 泵丢帧（Lagged）后，设备表唯一的
  // 纠正出口就是整表替换；失败与另三条同口径静默，不回包（null）不动表。
  async function pull() {
    const [peers, inbox, outbox, lanSnap] = await Promise.all([
      ipc.peers().catch(() => null),
      ipc.inboxList().catch(() => null),
      ipc.outboxList().catch(() => null),
      ipc.lanPeers().catch(() => null),
    ])
    if (peers) S.applyPeers(state, peers)
    if (inbox) S.setInbox(state, inbox)
    if (outbox) S.setOutbox(state, outbox)
    if (lanSnap) S.setLanSnapshot(state, lanSnap)
    if (lanSnap) void flushLanQueue()
  }

  // F-1（spec §4.1 规则 1 + §8.2「点扫描/启动」同一格）：启动扫描由前端发起。
  // lan_scan 的 promise 落地是 scanning 位的唯一生命周期（§7 明写「不设独立扫描事件」），
  // 后端 launch 里的首扫对界面不可见——所以首扫由这里发，后端那条已删（supervisor.rs launch）。
  // 发起即 true、落地即清，与点扫描同一条命；后台路径静默（裁决 K）：失败不写 notice，
  // LAN 降级的整面人话归 circle.lanError（F-4/spec §9）。不 await：启动扫描永不拦 boot 门。
  async function bootLanScan() {
    S.setLanScanning(state, true)
    try {
      const snap = await ipc.lanScan()
      if (snap) S.setLanSnapshot(state, snap)
      void flushLanQueue() // 首扫也是「设备可能刚上线」的真相源
    } catch {
      // 静默：这一条是后台路径，用户没按任何东西（裁决 K）
    }
    S.setLanScanning(state, false)
  }

  // 静默扫描：与 bootLanScan 同一条命令，但**不动 scanning 位**——波纹只在人点扫描/首帧起，
  // 每隔十几秒来一发大波纹是噪音。用于前台低频发现（见 startLanPolling）。
  let quietBusy = false
  async function quietScan() {
    if (quietBusy || state.lan.scanning) return // 上一拍未完 / 人手那一轮在途：不插队
    quietBusy = true
    try {
      const snap = await ipc.lanScan()
      if (snap) S.setLanSnapshot(state, snap)
      void flushLanQueue()
    } catch {
      // 静默：后台路径（裁决 K）
    } finally {
      quietBusy = false
    }
  }

  // 前台低频发现：不点「扫描局域网」也能看见新上线的设备，并维持在线位。
  // 只在页面可见时发（后台不发包）；每次只发一条 UDP ping，不是持续广播。
  // 回前台立刻补一发，否则熄屏回来要干等一个周期才刷新。
  let polling = false
  function startLanPolling() {
    if (polling || typeof document === 'undefined') return
    polling = true
    setInterval(() => {
      if (document.visibilityState === 'visible') void quietScan()
    }, 10_000)
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') void quietScan()
    })
  }

  // start() 因此不会 reject：监听绑定自己吞失败，circle_status 走 attempt（它也不抛）。
  // 这就是 main.js 那句 store.start() 不挂 .catch 的理由——不是漏了，是不可能走到。
  async function start() {
    await bindListeners()
    // 本机设备名（独立于圈子的持久设置，默认主机名）：入圈/邀请都用它，不必每次填。
    const dn = await attempt(() => ipc.deviceName())
    if (dn.ok && typeof dn.value === 'string') state.deviceName = dn.value
    // 监听先绑（扫描结果的 Device 事件要有家），扫描随后立即发（不等 circleStatus：
    // 波纹要在首帧就起，而 booted 不能被 3s 扫描窗拖住）。
    void bootLanScan()
    // 前台低频发现：首扫之后才开，避免两条扫描叠在一起（首扫的 scanning 位还在转波纹）。
    startLanPolling()
    const r = await attempt(() => ipc.circleStatus())
    if (r.ok && r.value) {
      // booted 只取决于 circle_status 成功，与监听绑定成不成功无关：
      // 少一条监听是「少一路推送」，界面卡住不许拿它当理由。
      S.applyCircle(state, r.value)
      state.booted = true
      if (r.value.joined) await pull()
      // M3c（spec §3）+ M4h（spec §5.3）：冷启动那一发分享，判据从内联 `=== 'android'` 换成纯函数。
      // 取不取的根据是「这个平台有没有挂起槽」：android 是 Kotlin 的 SharePlugin 槽、macos 是 M4h 的
      // DESKTOP_SHARE 槽，两边都只在钩子没注上时把那一发留在槽里，由这里取一次。
      // 热启动不经过这里——Android 走 main.js 的 window.__oschatShare，桌面走上面那条 EV_SHARE 监听。
      if (S.offersShareIntake(r.value.platform)) {
        const p = await attempt(() => ipc.pendingShare())
        if (p.ok && p.value) await shareArrived(p.value)
      }
      // M4g（spec §6）：自启那一行的初值来自系统，不来自起态。只在桌面读、只读一次——
      // 手机上那条命令恒回 false，多发一发只是把起态又写一遍；而它也不是会变的状态，没有轮询的理由。
      if (S.offersAutostart(r.value.platform)) {
        const a = await attempt(() => ipc.autostartState())
        if (a.ok) state.autostart = !!a.value
      }
    }
    // M4o：关于那一格的产品号。M4q：这一发**不挂在 circle_status 的成功面上**——版本是包自带的属性，
    // 不是圈子状态；而入网失败那一屏恰恰是最需要说得出「我装的是哪一版」的一屏。
    // 排在 if 之后而不是之前：booted 的判据不能被这发 IPC 拖晚一帧。
    // 读失败就留空串——Scene.vue 的 v-if 会把那一行收掉，界面上不出现「空着的版本号」。
    const v = await attempt(() => ipc.appVersion())
    if (v.ok && typeof v.value === 'string') state.appVersion = v.value
  }

  // spec §7 的未读角标要能自己收掉：进入某个会话 = 读完它。
  // 四条口径：
  // 1. 面板关着（active=null，M5 起态）不翻已读——角标是「哪个会话有新鲜事」的汇总，自动清零等于抹掉它。
  //    ALL 视图已随径向场景废除：peerGroup(null) 就是 {null}，不等于任何 hostname，条件天然把「关着」筛掉。
  // 2. 后台动作，失败静默（用户什么都没做，红字是噪音）。
  // 3. M4l：一个 hostname **一次** IPC。marked 只记「这一行已经请求过」，同一 tick 里几行未读合成一发；
  //    失败不退回 marked——退回后 M4-1 的 select→pull→setInbox 会在同一个 tick 里再触发一次 watch，
  //    等于立刻重试，不是设计意图。重试的出口是 select：切走再切回清掉 marked，给它们第二次机会。
  //    M5d 换了个量词：一台**合并到圈里**的机器有两个名字，Rust 那条 UPDATE 只按一个 hostname 认行，
  //    所以「一台一次」落在码上是「按名字各一次、只发给真有未读行的那个名字」（未合并的机器照旧一发）。
  // 4. M2 Task 8 注意 4 说「行的 read 永远以库的回包为准，前端不许自己置 true」——合批之后那条换了形：
  //    一条 UPDATE 翻 N 行，库不可能再回 N 个 DTO，所以权威换成**那一发 IPC 的成功回执**：
  //    resolve 之后才翻，reject 一行都不翻。它禁的是「没有确认就谎报已读」，不是「必须拿到行」。
  const marked = new Set()
  async function markPeer(peer) {
    try {
      await ipc.inboxMarkReadByPeer(peer)
      S.markPeerRead(state, peer)
    } catch {
      // 不翻本地行：后端没成事时前端不许发明一个已读。
    }
  }

  // watch 建在组件作用域之外，所以不会自动停——但它只引用本 store 自己的 state，
  // store 不可达时整张图一起回收，测试里反复 createStore 不会攒下全局监听。
  watch(
    () => {
      // M5d：会话流既然并历史，标读也必须按「这一台机器的所有名字」捞——
      // 只按 active 那一个名字过滤，局域网那一面的行会永远停在未读，抽屉里的红点收不掉。
      const names = S.peerGroup(state, state.active)
      return state.inbox.filter((r) => !r.read && names.has(r.fromHostname))
    },
    (rows) => {
      const fresh = rows.filter((r) => !marked.has(r.id))
      if (fresh.length === 0) return
      for (const r of fresh) marked.add(r.id)
      // rows 非空本身就意味着 active 是那台设备（null 匹配不到任何 hostname）。
      for (const host of new Set(fresh.map((r) => r.fromHostname))) void markPeer(host)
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

  // —— M6：检查更新。这一格**不走 attempt**：attempt 会把错误人话写进全局 notice，
  // 而「已是最新版」和「连不上 GitHub」都该留在设置浮层里——它们不是用户刚做动作撞上的失败，
  // 是一次显式中查询的结果。错误文案仍由 Rust 单源给出，前端不建第二张表。
  async function checkUpdate() {
    if (state.update && state.update.status === 'checking') return
    S.setUpdate(state, { status: 'checking', info: null, message: '' })
    try {
      const info = await ipc.updateCheck()
      S.setUpdate(state, { status: info.has_update ? 'available' : 'latest', info, message: '' })
    } catch (e) {
      S.setUpdate(state, { status: 'error', info: null, message: String(e) })
    }
  }
  async function openUpdate() {
    const url = state.update && state.update.info && state.update.info.url
    if (!url) return
    try {
      await ipc.updateOpen(url)
    } catch (e) {
      S.setNotice(state, String(e))
    }
  }

  // —— M5：局域网动作。attempt 纪律不变：错误的人话只由它写进 notice 一次，
  // 下面的 errorCopy 补卡片、fx 脉冲都是「另一个视图」，不是第二处文案（裁决 3）。

  // 直发卡片 id 的计数源：同一次会话里连点两次发送是两个独立的操作，
  // 若 id 撞车，updateDirect 会把两条都改掉。
  let directSeq = 0

  // —— 局域网直发的排队（只有这一层，且只在内存里）——
  // 圈子那条 outbox 有盘上队列（离线可排队、重启不丢）；局域网直发是一次性拨号，
  // 对方一离线就只能变红。这里补上「离线先挂起、上线自动补发」这一层语义，
  // 但不冒充持久队列：App 重启即清空（直发没有盘上事实源，也不该在会话里长出假历史）。
  // 只在「不可达」这一档挂起——拒绝/超时/损坏/超长各有各的下一步，重发一遍只是骚扰。
  const lanQueue = []
  const isRetryable = (err) => /不可达/.test(String(err ?? ''))
  const QUEUED_COPY = '对方离线，已排队；它上线后自动重发'

  let flushing = false
  async function flushLanQueue() {
    if (flushing || lanQueue.length === 0) return
    flushing = true
    let sent = 0
    try {
      for (const q of [...lanQueue]) {
        const d = state.lan.devices.find((x) => x.hostname === q.target)
        if (!d || !d.online) continue // 不在线就不拨：拨了也是再挂一次
        q.attempts += 1
        if (q.attempts > 40) { // 兜底：别让一台永不上线的设备把内存占穿
          lanQueue.splice(lanQueue.indexOf(q), 1)
          S.updateDirect(state, q.id, { state: 'failed', errorCopy: '排队太久，已放弃——请重新发送' })
          continue
        }
        const r = await attempt(q.call)
        if (r.ok) {
          lanQueue.splice(lanQueue.indexOf(q), 1)
          S.updateDirect(state, q.id, q.nameFrom
            ? { state: 'sent', errorCopy: null, fileName: q.nameFrom(r.value) }
            : { state: 'sent', errorCopy: null })
          sent += 1
        } else if (isRetryable(r.error)) {
          S.updateDirect(state, q.id, { state: 'queued', errorCopy: QUEUED_COPY })
        } else {
          lanQueue.splice(lanQueue.indexOf(q), 1)
          S.updateDirect(state, q.id, { state: 'failed', errorCopy: r.error })
        }
      }
    } finally {
      flushing = false
    }
    // 补发成功给一句：否则画面上只是卡片悄悄从「排队中」变绿，没有「刚才发生了什么」。
    // 排队里还有别的（仍离线）就等它们一起补完再说，免得一句覆盖一句。
    if (sent > 0 && lanQueue.length === 0) S.setNotice(state, '在线的排队消息已补发')
  }

  function directSend(id, base, call, nameFrom) {
    S.addDirect(state, { ...base, id, state: 'sending', ts: Date.now() })
    S.setFx(state, '__self', 'ripple') // 按下发送就从中心球起一次波纹（发出去了，看得见）
    return attempt(call).then((r) => {
      if (r.ok) {
        // `nameFrom` 把成功回包里的名字写回卡片——文件卡片显示的必须是**线上名**（接收方落盘
        // 用的那一个），占位名只是按下到回包之间那一帧（§25.4 ①）。
        if (nameFrom) S.updateDirect(state, id, { state: 'sent', fileName: nameFrom(r.value) })
        else S.updateDirect(state, id, { state: 'sent' })
      } else if (isRetryable(r.error)) {
        // 不可达 = 对方这会儿不在（扫描后离线 / 拨号超时）：挂起，不画红。
        // 红脉冲留给「对方真的拒了」那一档，否则一次网络抖动就像一条坏消息。
        S.updateDirect(state, id, { state: 'queued', errorCopy: QUEUED_COPY })
        lanQueue.push({ id, target: base.target, call, nameFrom, attempts: 0 })
      } else {
        S.updateDirect(state, id, { state: 'failed', errorCopy: r.error })
        // U40：对方拒绝/超时，发送方看目标节点红脉冲。M5d：直发的目标是局域网名字，
        // 那台机器若已并圈，环上没有独立的那一格——键不换过来，脉冲就打空。
        S.setFx(state, S.nodeKey(state, base.target), 'fail')
      }
      return r.ok
    })
  }

  // 队列先出、ipc 后走：弹窗的真相是「用户已经答过了」，回包失败（超时清理赛跑）
  // 不该让一个已答的弹窗再弹第二次。accept 的行经 LanEvent::InboxRow→EV_INBOX 单通道进会话，
  // 这里不另拉列表（计划裁决）。
  async function decidePending(id, ok) {
    S.popPending(state, id)
    const r = await attempt(() => (ok ? ipc.lanAcceptPending(id) : ipc.lanRejectPending(id)))
    return r.ok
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
    // M3b 登记项 3：刷新匹配码。回包就是最新 circle_status，所以只合并回包——
    // 新码的真相在 Rust 与盘上，前端不拼。后端同时泵 circle:changed，applyCircle 是覆盖合并，重复无害。
    async refreshCode() {
      const r = await attempt(() => ipc.codeRefresh())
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
        S.setActive(state, null) // 圈子会话的面板随之关掉（LAN 设备表与 directs 留着：U46 退圈后局域网仍可用）
      }
      return r.ok
    },
    async refreshPeers() {
      const r = await attempt(() => ipc.rosterRefresh())
      if (r.ok && r.value) S.applyPeers(state, r.value)
    },
    // M4g（spec §6）：开机自启。写侧回包就是**登记之后读回来的真值**（不一致时 Rust 直接回 Err，
    // 人话已在 notice 里），所以这里既没有乐观更新，也不需要在成功后再补一发读。
    async setAutostart(enabled) {
      const r = await attempt(() => ipc.autostartSet(enabled))
      if (r.ok) state.autostart = !!r.value
      return r.ok
    },
    // M4d：把圈内一台对等设备移出圈子。回包只是 engine.peers() 的当下快照，可能仍含被踢那台
    // （roster 摘除是异步 notify），所以不拿它整表覆盖——只乐观摘掉那一个节点，
    // 权威名单由后台 roster 泵（peers:changed）收敛。失败文案由 attempt 写进 notice（裁决 3）。
    async kickPeer(hostname) {
      const r = await attempt(() => ipc.circleKick(hostname))
      if (r.ok) S.removePeer(state, hostname)
      return r.ok
    },
    // M4d：App.vue 顶栏 kicked banner 的「我知道了」出口——ack 后清位，回到干净的未入网态。
    dismissKicked: () => S.setKicked(state, null),
    // M5：开面板 = 双写「目标 + 来源面」。两面统一都 pull——LAN 会话的收件行虽由
    // accept 事件与共泵维护，Lagged 的兜底口径不分面（一次静默重取换两面同一条规则）。
    selectPeer: (host, source) => {
      S.setActivePeer(state, host, source)
      // M4-1：切会话时重取列表——事件泵丢一帧（Lagged）后没有别的纠正出口。
      // setTimeout(0) 延后到宏任务：让自动标读的 watch 先在同一 tick 跑完，
      // pull 的 setInbox 不会与它抢着触发 watch（时序冲突会让标读多调一次）。
      // pull() 静默吞错（裁决 K），不阻塞 UI。
      // marked.clear() 给失败的那一发第二次机会——失败不退回 marked（同 tick 立刻重试不是设计意图）。
      marked.clear()
      setTimeout(() => void pull(), 0)
    },
    // 关面板：径向场景本身就是「全部」视图，抽屉只需要关掉，不需要退回伪会话。
    closePanel: () => S.setActive(state, null),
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
    // 扫码加入出码侧：把当前匹配码换成二维码 SVG；失败回空串（界面据此整块不出现）。
    async joinQr(code) {
      const r = await attempt(() => ipc.joinQrSvg(code))
      return r.ok ? (r.value || '') : ''
    },
    // 扫码加入扫描侧：成功回 6 位码，取消/失败回空串（调用方据此决定要不要继续 join）。
    async scanQr() {
      const r = await attempt(() => ipc.scanQr())
      return r.ok ? (r.value || '') : ''
    },
    // 改本机设备名：持久化 + 刷 LAN 播报名（下一帧带新名给局域网对端）+ 已入圈时服务端改名（roster 同步给圈友）。
    async setDeviceName(name) {
      const r = await attempt(() => ipc.setDeviceName(name))
      if (!r.ok) return false
      state.deviceName = r.value || name
      if (state.circle.joined) state.circle.displayName = state.deviceName
      return true
    },
    async remove(id) {
      const r = await attempt(() => ipc.inboxDelete(id))
      if (r.ok) {
        imageCache.delete(id)
        S.removeInbox(state, id)
      }
    },
    // 会话内图片预览：null/失败都交给调用方退回文件卡片（这里不写 notice——一张图没预览成
    // 不是用户动作失败）。
    imageOf,
    // 历史管理：收件按会话清（peer=null → 全部接收消息），发件清终态。
    // 清完统一重取一次列表，保住「列表是行的唯一真相」；图片缓存同时清掉，避免已删消息的图还挂着。
    // 回包是删掉的行数（失败 -1）：调用方要据此说「已删除 N 条 / 没有可删的」，
    // 而不是只拿到一个 true 再自己猜。
    async clearInbox(peer = null) {
      const r = await attempt(() => ipc.inboxClear(peer))
      if (!r.ok) return -1
      imageCache.clear()
      await pull()
      return r.value ?? 0
    },
    async clearOutbox() {
      const r = await attempt(() => ipc.outboxClear())
      if (!r.ok) return -1
      await pull()
      return r.value ?? 0
    },
    // 转发一条收到的消息：前端只给 id 与目标，字节由 Rust 从库里 blob 重新接进发送队列。
    async forward(id, target) {
      const r = await attempt(() => ipc.forwardInbox(id, target))
      if (r.ok) await pull()
      return r.ok
    },
    // retry 的回包是 ()。前端不猜「现在应该是 queued」，而是重取一次列表：
    // 代价是 pull() 的三条 IPC（peers / inbox_list / outbox_list），不是一条。
    // 换的是「列表是行的唯一真相」这条规则不破，值。
    async retry(id, target) {
      const r = await attempt(() => ipc.outboxRetry(id, target))
      if (r.ok) await pull()
    },
    // M4b-T1：取消未送达的出站。与 retry 对称——回包是 ()，重取列表以保持「列表是行的唯一真相」。
    // 只在 queued/failed 态可调（后端拒绝 sending 态），UI 按状态显示按钮。
    async cancel(id, target) {
      const r = await attempt(() => ipc.outboxCancel(id, target))
      if (r.ok) await pull()
    },
    async saveTo(id, dest) {
      const r = await attempt(() => ipc.saveTo(id, dest))
      return r.ok
    },
    // 手机的「存到手机」。成功句交给 onPlaced（Conversation 拿它写 notice），失败由 attempt 写 notice。
    // 这里**不**调 setNotice：一次动作只有一处写 notice，成功走调用方、失败走 attempt——两处都写
    // 就会出现「成功后闪一下旧错误」。
    async saveToMedia(id, onPlaced) {
      const r = await attempt(() => ipc.saveToMedia(id))
      if (r.ok && onPlaced) onPlaced(r.value)
      return r.ok
    },
    shareArrived,
    shareSend,
    dismissShare: () => S.clearShare(state),
    // M4b-T2：右键菜单——items 的 action 在点击时执行（闭包已绑好上下文），这里只管摆位与清位。
    openContextMenu(x, y, items) {
      state.contextMenu = { x, y, items }
    },
    closeContextMenu() {
      state.contextMenu = null
    },
    // —— M5 局域网面动作（九个命令的前端对手；文案单源仍在 Rust 表里）
    async lanScan() {
      S.setLanScanning(state, true)
      const r = await attempt(() => ipc.lanScan())
      if (r.ok && r.value) {
        S.setLanSnapshot(state, r.value)
        void flushLanQueue() // 人手点的那一轮同样可能让排队的设备刚上线
      }
      // 空结果是「用户点了按钮却什么都没发生」里最常见的一种；只在这一条（人点的）路径上说一句，
      // start() 里那次后台启动扫描仍静默（裁决 K：后台不弹错误框）。
      if (r.ok && r.value && r.value.length === 0) {
        S.setNotice(state, '没扫到设备：确认另一台也打开了 oschat、两台在同一 Wi-Fi 下，再点一次「扫描局域网」。')
      }
      S.setLanScanning(state, false) // 失败也要清位：波纹不能因为一条命令失败就转个不停
      return r.ok
    },
    async lanInterconnect(hostName) {
      const r = await attempt(() => ipc.lanInterconnect(hostName))
      if (r.ok && r.value) S.upsertLanDevice(state, r.value) // 回包即真相：friend/unread 位就地翻转
      return r.ok
    },
    async lanUnfriend(hostName) {
      const r = await attempt(() => ipc.lanUnfriend(hostName))
      if (r.ok) {
        const d = state.lan.devices.find((x) => x.hostname === hostName)
        if (d) S.upsertLanDevice(state, { ...d, friend: false }) // 命令回 ()：前端就地只改这一位，不重拉快照
      }
      return r.ok
    },
    lanSendText: (hostName, body) =>
      directSend(`d${++directSeq}`, { target: hostName, kind: 'text', text: body }, () => ipc.lanSendText(hostName, body)),
    // fileName 只是占位：SAF 的 documentId 要先解百分号（directFileName），真名以回包为准。
    // 路径本身不过卡片（Rust 侧同样只留名字）。
    lanSendFile: (hostName, path) => {
      const name = S.directFileName(path)
      return directSend(
        `d${++directSeq}`,
        { target: hostName, kind: 'file', fileName: name },
        () => ipc.lanSendFile(hostName, path),
        (declared) => declared || name,
      )
    },
    acceptPending: (id) => decidePending(id, true),
    rejectPending: (id) => decidePending(id, false),
    resolvePending: (id, ok) => decidePending(id, ok),
    // 邀请的 ack 只代表「对方弹窗弹出来了」（计划裁决）：被邀端拒或超时的人话由 Rust 给，
    // 这里成功也不补一句「已送达」——notice 清空本身就是「操作被接受」的画面语言。
    async lanInvite(hostName) {
      const r = await attempt(() => ipc.lanInvite(hostName))
      return r.ok
    },
    clearFx: (key) => S.clearFx(state, key),
    // Android BACK 的 JS 半边：先收「盖在场景上的东西」，一层一层退；都收完了才允许
    // Kotlin 把任务挪到后台（MainActivity.onBackPressed 会先问 window.__oschatBack）。
    // 返回 true 表示「这一下被界面吃掉了」，别再退后台——否则用户按一次返回，
    // 抽屉和 App 一起没了。
    systemBack() {
      if (state.contextMenu) { state.contextMenu = null; return true }
      // 会话里的多选排在关抽屉之前：BACK 的第一下应该退出选择模式，而不是把正在挑消息的抽屉关掉。
      // 注册方是 Conversation.vue（只在会话开着时挂；选择模式没开就返回 false 放行）。
      const conv = typeof window !== 'undefined' ? window.__oschatConvBack : null
      if (typeof conv === 'function' && conv()) return true
      // 抽屉在最上层（z10），先收；场景浮层（z8）由 Scene 注册进来，收在抽屉之后。
      if (state.active) { S.setActive(state, null); return true }
      const extra = typeof window !== 'undefined' ? window.__oschatBackScene : null
      if (typeof extra === 'function' && extra()) return true
      if (state.invite) { S.setInvite(state, null); return true }
      if (state.share) { S.clearShare(state); return true }
      return false
    },
    dismissInvite: () => S.setInvite(state, null),
    // App 的邀请拦截（未填名/已在圈）写同一根 notice 通道，不另造文案位。
    setNoticeText: (msg) => S.setNotice(state, msg),
    checkUpdate,
    openUpdate,
  }
}
