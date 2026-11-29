import test from 'node:test'
import assert from 'node:assert/strict'
import { createStore } from '../src/store.js'
import {
  EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE,
  EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE, EV_KICKED, EV_SHARE,
} from '../src/ipc.js'
import { CIRCLE, PEER, IN, OUT, EV, LANPEER, PENDING, INVITE } from './fixtures.js'

const ALL_EVENTS = [EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE, EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE, EV_KICKED, EV_SHARE]

function fakeIpc(over = {}) {
  const handlers = {}
  const ipc = {
    circleStatus: () => Promise.resolve(CIRCLE()),
    createCircle: () => Promise.resolve(CIRCLE()),
    joinCircle: () => Promise.resolve(CIRCLE()),
    rosterRefresh: () => Promise.resolve([PEER('dev-2', { unread: 4 })]),
    peers: () => Promise.resolve([PEER('dev-2')]),
    sendText: () => Promise.resolve([OUT('o1', 'dev-2', { kind: 'text', text: 'hi', fileName: null, totalSize: 2 })]),
    sendFile: () => Promise.resolve([OUT('o2', 'dev-2')]),
    inboxList: () => Promise.resolve([IN('i1', 'dev-2', 100)]),
    inboxMarkReadByPeer: () => Promise.resolve(0),
    inboxDelete: () => Promise.resolve(null),
    inboxImage: () => Promise.resolve(null),
    inboxClear: () => Promise.resolve(0),
    outboxClear: () => Promise.resolve(0),
    forwardInbox: () => Promise.resolve([]),
    outboxList: () => Promise.resolve([OUT('o9', 'dev-9')]),
    outboxRetry: () => Promise.resolve(null),
    saveTo: () => Promise.resolve(null),
    saveToMedia: () => Promise.resolve('已存到系统「下载」'),
    pendingShare: () => Promise.resolve(null),
    // M4g §6：自启两位的静默默认——桌面启动读到「关」，点开关就把用户那一下原样回显（成/败由各自测试覆写）。
    autostartState: () => Promise.resolve(false),
    autostartSet: (enabled) => Promise.resolve(enabled),
    // 关于那一格的版本串：默认回一个**不是**任何真实产品号的哨兵——各测试靠它证明屏上是 IPC 回的值，
    // 而不是前端某处写死的数字。
    appVersion: () => Promise.resolve('9.9.9'),
    // M6：检查更新的静默默认——各测试按需覆写回包/抛错。
    updateCheck: () => Promise.resolve({ current: '0.2.0', latest: '0.2.0', has_update: false, url: 'https://github.com/x/y/releases/tag/v0.2.0', notes: '' }),
    updateOpen: () => Promise.resolve(null),
    // —— M5：lan_* 的静默默认成功回包。返回形状逐字对齐 commands.rs 的 lan_* 签名。
    lanScan: () => Promise.resolve([]),
    lanPeers: () => Promise.resolve([]),
    lanInterconnect: (host) => Promise.resolve(LANPEER(host, { friend: true })),
    lanUnfriend: () => Promise.resolve(null),
    lanSendText: () => Promise.resolve(null),
    lanSendFile: () => Promise.resolve(null),
    lanAcceptPending: () => Promise.resolve(null),
    lanRejectPending: () => Promise.resolve(null),
    lanInvite: () => Promise.resolve(null),
    // M4d：circleKick 回包给一张「只剩 dev-2」的名单占位。I4 之后前端不信这串内容——真实回包是
    // **当下**快照，可能仍带着刚踢掉那台；名单靠 store 乐观摘除收敛。各 kick 测试按需要覆写。
    circleKick: () => Promise.resolve([PEER('dev-2')]),
    on: (name, handler) => {
      handlers[name] = handler
      return Promise.resolve(() => {})
    },
  }
  return { ipc: Object.assign(ipc, over), handlers }
}

test('start()：一次拉齐四张表并绑定十个事件名', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.booted, true)
  assert.equal(s.state.circle.displayName, '阿桃')
  assert.equal(s.state.peers.length, 1)
  assert.equal(s.state.inbox.length, 1)
  assert.equal(s.state.outbox.length, 1)
  assert.equal(s.state.notice, null)
  assert.deepEqual(Object.keys(handlers).sort(), [...ALL_EVENTS].sort())
})

// F-7 的复位通道。后端事实：circle_status 的 ready 读的是 state.has_hub()（commands.rs circle_status_of），
// 而 boot 那一次调用打在异步 bootstrap 完成之前——缓存下来的就是 ready:false，
// 真机上表现为「名单自己在动（泵活着 = hub 装好了），顶栏圆点却是灰的、发送被锁死」。
// 一次性拉取没有第二次，唯一能救它的是装配完成后的一条 circle:changed。
test('circle:changed 复位 boot 时缓存的 ready：拉取赢不过装配，事件通道才救得回（F-7）', async () => {
  const { ipc, handlers } = fakeIpc({
    circleStatus: () => Promise.resolve(CIRCLE({ joined: true, ready: false })),
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.circle.ready, false, '先复现竞态：一次拉取拿到的就是 false')
  handlers[EV_CIRCLE](CIRCLE({ joined: true, ready: true }))
  assert.equal(s.state.circle.ready, true, '装配成功推同形 DTO：顶栏圆点与发送门一起放开')
})

test('未入网时不拉列表：NET_NOT_READY 是初始态，不是错误（裁决 K）', async () => {
  let listCalls = 0
  const { ipc } = fakeIpc({
    circleStatus: () => Promise.resolve(CIRCLE({ joined: false, ready: false, currentCode: null })),
    peers: () => Promise.reject('还没连上圈子'),
    inboxList: () => { listCalls++; return Promise.reject('还没连上圈子') },
    outboxList: () => { listCalls++; return Promise.reject('还没连上圈子') },
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(listCalls, 0)
  assert.equal(s.state.notice, null, '界面上不许出现「我还没配置」这种伪错误')
  assert.equal(s.state.booted, true)
})

// 钉住裁决 K 的静默**真的覆盖了 reconnect window**，而不只是覆盖了「还没配置」。
// 后端事实：circle_status 的 joined 是配置事实、ready 才是活的 hub（commands.rs circle_status_of），
// 所以 joined:true / ready:false 是连接与重试窗口的正常形态；而 start() 正是在 joined 为真时调 pull()。
// 此刻 peers / inbox_list / outbox_list 三条必然 reject（NET_NOT_READY 的人话字符串）。
// 于是这一条要求的是「沉默」：notice 保持 null，三张表保持初始空值，一次部分写入都不许有。
// 把 pull() 里那三个 .catch(() => null) 删掉，这条就红——上面那条 joined:false 的测试删了也照样绿，
// 因为它在 store.js 的 joined 分支处就短路了，pull() 根本没跑。
test('joined 而 ready 未起：pull 的三条 reject 全被吞掉，不写 notice 也不部分写表（裁决 K 的 reconnect 窗口）', async () => {
  const tried = []
  const { ipc } = fakeIpc({
    circleStatus: () => Promise.resolve(CIRCLE({ joined: true, ready: false })),
    peers: () => { tried.push('peers'); return Promise.reject('还没连上圈子') },
    inboxList: () => { tried.push('inboxList'); return Promise.reject('还没连上圈子') },
    outboxList: () => { tried.push('outboxList'); return Promise.reject('还没连上圈子') },
  })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(tried.sort(), ['inboxList', 'outboxList', 'peers'], 'joined 为真时 start 确实拉了一次——裁决 K 要吞的就是这条路径上的错误')
  assert.equal(s.state.booted, true)
  assert.equal(s.state.notice, null, '连接中是正常空状态，不是故障：拿错误框骂它一遍就是裁决 K 拦的事')
  assert.deepEqual(s.state.peers, [])
  assert.deepEqual(s.state.inbox, [])
  assert.deepEqual(s.state.outbox, [])
})

test('事件 → 状态：四条泵各自落到该落的地方，重复条目不重播', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_INBOX](IN('i9', 'dev-3', 900))
  assert.equal(s.state.inbox.length, 2)
  handlers[EV_INBOX](IN('i9', 'dev-3', 900))
  assert.equal(s.state.inbox.length, 2, '同一条重播不等于新消息，角标与气泡都不能动')
  handlers[EV_OUTBOX](EV('o9', 'dev-9', { sent: 30 }))
  assert.equal(s.state.outbox[0].sent, 30, 'outbox_list 先给了卡片，事件才有得合并')
  handlers[EV_PEERS]([PEER('dev-3', { unread: 2 })])
  assert.deepEqual(s.state.peers.map((p) => p.hostname), ['dev-3'])
  handlers[EV_RECOVERED](null)
  assert.equal(s.state.banner, true)
})

test('新消息到达：中心球也起一圈波纹（发出/扫描之外的第三条触发），重播不重放', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.fx.__self, undefined, '启动时球上不该有待播的动效')
  handlers[EV_INBOX](IN('w1', 'dev-2', 300))
  const seq = s.state.fx.__self.seq
  assert.equal(s.state.fx.__self.kind, 'ripple')
  handlers[EV_INBOX](IN('w1', 'dev-2', 300))
  assert.equal(s.state.fx.__self.seq, seq, '同一条重播不重新起波纹')
})

test('用户动作失败：人话进 notice，状态不动；下一次成功动作清掉它', async () => {
  const { ipc } = fakeIpc({ sendText: () => Promise.reject('没有可达的组员设备') })
  const s = createStore(ipc)
  await s.start()
  await s.sendText('all', 'hi')
  assert.equal(s.state.notice, '没有可达的组员设备')
  assert.equal(s.state.outbox.length, 1, '失败不产生卡片')
  await s.refreshPeers()
  assert.equal(s.state.notice, null)
  assert.equal(s.state.peers[0].unread, 4, 'refreshPeers 用的是 roster_refresh 的回包')
})

// Task 8 修复轮 1：Composer 只在 sendText 返回 true 时清草稿，前提是返回值可判定。
// 上面那条钉的是「状态不动」，这两条钉的是「返回值可判定」——正反各一，别合并。
test('发送失败：sendText 返回 false，人话进 notice，outbox 不产生卡片', async () => {
  const { ipc } = fakeIpc({ sendText: () => Promise.reject('没有可达的组员设备') })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.sendText('all', 'hi')
  assert.equal(ok, false, '失败必须能从返回值判定，否则 Composer 会无条件清掉草稿')
  assert.equal(s.state.notice, '没有可达的组员设备', 'notice 仍由 attempt 写人话（裁决 3：不许第二处文案）')
  assert.equal(s.state.outbox.length, 1, '失败不产生卡片——清单里只剩 start 拉的 o9')
})

test('发送成功：sendText 返回 true 且回包卡片进 outbox', async () => {
  const { ipc } = fakeIpc({ outboxList: () => Promise.resolve([]) })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.sendText('all', 'hi')
  assert.equal(ok, true)
  assert.equal(s.state.outbox.length, 1, 'fakeIpc 默认的 o1 回包卡片进了列表')
  assert.equal(s.state.outbox[0].id, 'o1')
})

test('createCircle 成功后补拉三张表，事件监听只注册一次', async () => {
  let onCalls = 0
  const handlers = {}
  const { ipc } = fakeIpc({
    circleStatus: () => Promise.resolve(CIRCLE({ joined: false, ready: false, currentCode: null })),
    on: (name, h) => { handlers[name] = h; onCalls++; return Promise.resolve(() => {}) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(onCalls, 10)
  await s.createCircle('阿桃')
  assert.equal(onCalls, 10, '重新 start 只补拉，不重复绑监听')
  assert.equal(s.state.circle.joined, true)
  assert.equal(s.state.inbox.length, 1)
  assert.equal(s.state.outbox.length, 1)
  await s.joinCircle('ABCDEF', '阿桃')
  assert.equal(onCalls, 10)
  handlers[EV_INBOX](IN('i5', 'dev-9', 500))
  assert.equal(s.state.inbox.length, 2)
})

// 十条监听必须各自独立绑定：ipc.on 是跨界调用，任何一条都可能 reject（真机上 listen 会失败）。
// 若第一条的 reject 把整个绑定块打断：后面的监听永远绑不上、booted 永远不为真
// （App.vue 就永久停在「加载中…」）、而下一次 start() 也不会再补绑——跳过判断只认「进过这个块」，
// 不认「那一条到底绑成了没有」。
// 这一条钉住三件事：start() 不 reject；十条里绑成了后面九条；booted 只取决于 circle_status。
// 第二次 start() 只补那失败的一条，已绑成的不许绑第二次（注意 5：start 可重复，且监听不重播）。
// 绑定失败不写 notice——裁决 K 同一条口径：后台路径不出错误框，重试留给下一次 start。
test('监听绑定容错：第一条 reject 不带崩 start，失败的那条在下一次 start 补绑', async () => {
  const bound = []
  let rejectNext = true
  const { ipc } = fakeIpc({
    on: (name) => {
      if (rejectNext) {
        rejectNext = false
        return Promise.reject('绑定失败')
      }
      bound.push(name)
      return Promise.resolve(() => {})
    },
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.booted, true, 'booted 只认 circle_status 成功，不认监听绑定')
  assert.deepEqual(bound, [EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE, EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE, EV_KICKED, EV_SHARE], '第一条失败不许把后面九条一起带走')
  assert.equal(s.state.notice, null, '绑定失败是后台路径，不糊错误框（裁决 K）')

  await s.start()
  assert.deepEqual(bound, [EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE, EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE, EV_KICKED, EV_SHARE, EV_PEERS], '失败的那一条在下一次 start 补绑；已绑成的九条不许出现第二次')
})

test('send 的两条路径把返回的行并进列表，remove 就地摘掉', async () => {
  const { ipc } = fakeIpc({ outboxList: () => Promise.resolve([]) })
  const s = createStore(ipc)
  await s.start()
  await s.sendText('all', 'hi')
  await s.sendFile('dev-2', '/tmp/a.bin')
  assert.deepEqual(s.state.outbox.map((r) => r.id), ['o1', 'o2'])
  assert.equal(s.state.outbox[0].text, 'hi', '自己发的文本要能在会话流里画出自己的气泡')
  assert.equal(s.state.inbox[0].read, false, '面板关着时自动标读不许动它')
  await s.remove('i1')
  assert.equal(s.state.inbox.length, 0)
})

test('retry 用一次列表重取换「不在前端发明状态」', async () => {
  const rows = [OUT('o1', 'dev-2', { state: 'sending', errorToken: null, errorCopy: null })]
  let listCalls = 0
  const { ipc } = fakeIpc({
    outboxList: () => { listCalls++; return Promise.resolve(rows.map((r) => ({ ...r }))) },
  })
  const s = createStore(ipc)
  await s.start()
  await s.retry('o1', 'dev-2')
  assert.equal(listCalls, 2, '第一次是 start 的拉取，第二次是 retry 之后的重取')
  assert.equal(s.state.outbox[0].state, 'sending', '库里现在是什么就画什么，前端不猜')
})

test('saveTo 把保存面板给的绝对路径原样出界', async () => {
  const seen = []
  const { ipc } = fakeIpc({
    saveTo: (id, dest) => { seen.push([id, dest]); return Promise.resolve(null) },
  })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.saveTo('i1', '/Users/me/Downloads/x.pdf')
  assert.equal(ok, true)
  assert.equal(s.state.notice, null)
  assert.deepEqual(seen, [['i1', '/Users/me/Downloads/x.pdf']])
})

test('saveToMedia 把 Rust 的成品句交给 onPlaced，成功路径自己不再写 notice', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    saveToMedia: (id) => { calls.push(id); return Promise.resolve('已存到系统「下载」') },
  })
  const s = createStore(ipc)
  const placed = []
  const ok = await s.saveToMedia('i1', (copy) => placed.push(copy))
  assert.equal(ok, true)
  assert.deepEqual(calls, ['i1'])
  assert.deepEqual(placed, ['已存到系统「下载」'], '成品句原样交出，前端不改写（裁决 3）')
  assert.equal(s.state.notice, null, 'store.saveToMedia 自己不写 notice——写那句是调用方（Conversation）的动作')
})

test('saveToMedia 失败时 notice 是那句人话，且不叫 onPlaced', async () => {
  const { ipc } = fakeIpc({
    saveToMedia: () => Promise.reject('手机拒绝了这次保存——请重试，或先在收件箱里删除这条'),
  })
  const s = createStore(ipc)
  const placed = []
  const ok = await s.saveToMedia('i1', (copy) => placed.push(copy))
  assert.equal(ok, false)
  assert.deepEqual(placed, [], '失败不能也叫 onPlaced——那会把成功句贴在失败后面')
  assert.equal(s.state.notice, '手机拒绝了这次保存——请重试，或先在收件箱里删除这条')
})

test('dismissBanner 只关横幅，不碰别的状态', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_RECOVERED](null)
  assert.equal(s.state.banner, true)
  s.dismissBanner()
  assert.equal(s.state.banner, false)
  assert.equal(s.state.inbox.length, 1, '关闭横幅不是「重新拉一遍」')
  assert.equal(s.state.notice, null, '也不写 notice')
})

// M4-1：切会话/切设备时自动 pull()——事件泵丢一帧（Lagged）后，界面停在旧值直到下次 pull。
// M5：select 改名 selectPeer（双写 host+source），且**两面统一都 pull**：
// LAN 会话的收件行虽由 accept 事件泵维护，Lagged 兜底口径不该分面。
test('selectPeer 后自动 pull()：切会话触发一次列表重取，并双写来源面（M4-1/M5）', async () => {
  let pullCount = 0
  const inboxRows = [IN('i1', 'dev-2', 100), IN('i2', 'dev-2', 200)]
  const { ipc } = fakeIpc({
    inboxList: () => { pullCount++; return Promise.resolve(inboxRows.map(r => ({...r}))) },
  })
  const s = createStore(ipc)
  await s.start()
  const initial = pullCount
  s.selectPeer('dev-2', 'circle')
  await tick()
  assert.equal(pullCount, initial + 1, '切会话触发了一次 pull')
  assert.equal(s.state.active, 'dev-2')
  assert.equal(s.state.activeSource, 'circle')
  s.selectPeer('lan-a', 'lan')
  assert.equal(s.state.active, 'lan-a')
  assert.equal(s.state.activeSource, 'lan', 'Composer 的发送路由只认 activeSource 这一个位')
})

// M5：面板的关态。径向场景本身就是「全部」，active 从 null 起——关面板不造 'all' 伪会话。
test('closePanel 回 null：会话流不是「全部设备视图」，是关掉抽屉', async () => {
  const { ipc } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.active, null, '起态就是关面板')
  s.selectPeer('dev-2', 'circle')
  s.closePanel()
  assert.equal(s.state.active, null)
})

test('systemBack：先关抽屉/菜单，收完了才回 false（Android BACK 的 JS 半边）', async () => {
  const { ipc } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.systemBack(), false, '什么都没开：不拦，Kotlin 照旧退后台')
  s.selectPeer('dev-2', 'circle')
  s.openContextMenu(10, 10, [{ label: 'x', action: () => {} }])
  assert.equal(s.systemBack(), true, '右键菜单先收')
  assert.equal(s.state.contextMenu, null)
  assert.equal(s.state.active, 'dev-2', '菜单收掉，抽屉还在')
  assert.equal(s.systemBack(), true, '这一下才关抽屉')
  assert.equal(s.state.active, null)
  assert.equal(s.systemBack(), false)
})

const tick = () => new Promise((r) => setTimeout(r, 0))

// M4l：进入会话的自动标读从「每行一发 IPC」改成「每台设备一发」。
// 省的不止 IPC 往返——Rust 侧每次标读都补发一条 peers:changed 全量快照，N 行等于 N 次重算与广播。
test('进入会话 = 该设备一次标读 IPC；面板关着不发，重播不重发', async () => {
  const peers = []
  const { ipc, handlers } = fakeIpc({
    inboxMarkReadByPeer: (peer) => { peers.push(peer); return Promise.resolve(2) },
  })
  const s = createStore(ipc)
  await s.start()                       // inbox 里有一条未读的 i1（dev-2）；面板关着（active=null）
  handlers[EV_INBOX](IN('n1', 'dev-2', 500))
  await tick()
  assert.deepEqual(peers, [], '面板关着时不自动标读——角标是给用户看的')
  s.selectPeer('dev-2', 'circle')
  await tick()
  assert.deepEqual(peers, ['dev-2'], '两条未读只发一次 IPC')
  assert.deepEqual(s.state.inbox.map((r) => r.read), [true, true], '本地行跟着翻，不等下一次 pull')
  peers.length = 0
  handlers[EV_INBOX](IN('n1', 'dev-2', 500))
  await tick()
  assert.deepEqual(peers, [], '同一条重播不再发第二次标读')
  handlers[EV_INBOX](IN('n2', 'dev-2', 600))
  await tick()
  assert.deepEqual(peers, ['dev-2'], '正看着会话时新到的一条也要标掉')
})

test('后台标读失败：静默吞掉、本地不翻，切走再切回允许重试', async () => {
  let calls = 0
  const { ipc } = fakeIpc({
    inboxMarkReadByPeer: () => { calls++; return Promise.reject('条目已经不在了') },
    // M4-1：select 触发 pull()，inboxList 返回的行状态要与数据库一致
    inboxList: () => Promise.resolve([IN('i1', 'dev-2', 100, { read: false })]),
  })
  const s = createStore(ipc)
  await s.start()
  s.selectPeer('dev-2', 'circle')
  await tick()
  assert.equal(calls, 1)
  assert.equal(s.state.notice, null, '用户什么都没做，不该被一条后台失败糊一脸（同裁决 K 的口径）')
  assert.equal(s.state.inbox[0].read, false, '失败不许在前端发明一个已读')
  s.closePanel()
  s.selectPeer('dev-2', 'circle')
  // M4-1：select 现在触发 pull()——需要等它的 Promise.all 落地后再看 watch
  await tick()
  await tick()
  assert.equal(calls, 2, '重试的出口是 select：清掉已试集合，而不是永远标不上')
})

test('标读就地翻转，角标由 Rust 补发的 peers:changed 收敛（裁决 F）', async () => {
  const { ipc, handlers } = fakeIpc({
    peers: () => Promise.resolve([PEER('dev-2', { unread: 1 })]),
    inboxMarkReadByPeer: () => Promise.resolve(1),
    // M4-1：select 触发 pull()——inboxList 返回的 read 状态要与标读之后一致
    inboxList: () => Promise.resolve([IN('i1', 'dev-2', 100, { read: true })]),
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.peers[0].unread, 1)
  s.selectPeer('dev-2', 'circle')
  await tick()
  assert.equal(s.state.inbox[0].read, true)
  handlers[EV_PEERS]([PEER('dev-2', { unread: 0 })])
  assert.equal(s.state.peers[0].unread, 0, '前端不减计数：角标只从快照来')
})

// —— M5 T9：store 的局域网动作与 fx 接线

test('lanScan：扫描位先 true 后清、快照进位', async () => {
  const seen = []
  let s
  const { ipc } = fakeIpc({
    lanScan: () => { seen.push(s.state.lan.scanning); return Promise.resolve([LANPEER('lan-a'), LANPEER('lan-b', { online: false })]) },
  })
  s = createStore(ipc)
  await s.lanScan()
  assert.deepEqual(seen, [true], '命令在途时 scanning 必须已经是 true——波纹靠它起')
  assert.equal(s.state.lan.scanning, false, '回包落定即清位')
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-a', 'lan-b'])
})

test('lanScan 空结果：点位照样清，并给一句「没扫到设备」的下一步', async () => {
  const { ipc } = fakeIpc({ lanScan: () => Promise.resolve([]) })
  const s = createStore(ipc)
  await s.lanScan()
  assert.equal(s.state.lan.scanning, false)
  assert.match(s.state.notice, /没扫到设备/)
})

test('lanScan 失败：扫描位照样清（失败也要停波纹），人话进 notice', async () => {
  const { ipc } = fakeIpc({ lanScan: () => Promise.reject('局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试') })
  const s = createStore(ipc)
  await s.lanScan()
  assert.equal(s.state.lan.scanning, false, 'attempt 咽错不等于可以不走到清位那一步')
  assert.ok(s.state.notice, '失败的人话进 notice')
  assert.deepEqual(s.state.lan.devices, [], '失败不写快照')
})

// —— F-1（终审修复轮）：启动扫描由前端发起——spec §4.1 规则 1 + §8.2「点扫描/启动」同一格 fx。
// 后端事实：lan_scan 的 promise 落地是 scanning 位的唯一生命周期（§7 明写「不设独立扫描事件」），
// 后端 launch 里那次首扫对界面完全不可见。所以启动扫描必须由 start() 自己发。

test('F-1 启动扫描：start() 发且只发一次扫描，发出时 scanning 已为 true、命令在途不清', async () => {
  let s
  const seen = []
  let releaseScan
  const { ipc } = fakeIpc({
    lanScan: () => {
      seen.push(s.state.lan.scanning)
      return new Promise((r) => { releaseScan = () => r([LANPEER('lan-boot')]) })
    },
  })
  s = createStore(ipc)
  await s.start() // 命令还悬着 start() 就回来了：启动扫描不许挡 boot 门
  assert.equal(seen.length, 1, 'start 触发恰好一次启动扫描')
  assert.equal(seen[0], true, '命令出门那一刻 scanning 必须已 true——波纹靠它起')
  assert.equal(s.state.booted, true, '扫描在途不拦 booted')
  assert.equal(s.state.lan.scanning, true, '命令未落地：波纹不收')
  releaseScan()
  await tick()
  assert.equal(s.state.lan.scanning, false, 'promise 落地即清位（§7）')
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-boot'], '启动扫描的快照进了设备表')
  assert.equal(s.state.notice, null, '成功路径不出红字')
})

test('F-1 启动扫描失败：静默——只清位，不写 notice（裁决 K；降级人话归 circle.lanError）', async () => {
  const { ipc } = fakeIpc({ lanScan: () => Promise.reject('局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试') })
  const s = createStore(ipc)
  await s.start()
  await tick()
  assert.equal(s.state.lan.scanning, false, '失败照样收波纹')
  assert.equal(s.state.notice, null, '后台启动路径不许糊错误框——与用户点扫描（上一条测试）分面')
  assert.deepEqual(s.state.lan.devices, [], '失败不写快照')
})

// —— F-3（终审修复轮）：lan_peers 从孤儿命令变成自愈出口——事件泵丢帧（Lagged）后，
// 设备表唯一的纠正出口就是把「真相快照」整表换上（§7 快照读口径；与点扫描的终态同一条读法）。

test('F-3 pull 的第四腿：lan_peers 快照整表替换设备表——boot 与重取都走它，幽灵行被扫掉', async () => {
  let lanCalls = 0
  const truth = [LANPEER('lan-real', { unread: 2 }), LANPEER('lan-off', { online: false })]
  const { ipc, handlers } = fakeIpc({
    lanScan: () => new Promise(() => {}), // 悬起启动扫描：这一条只钉 lan_peers 这条腿
    lanPeers: () => { lanCalls++; return Promise.resolve(truth.map((d) => ({ ...d }))) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(lanCalls, 1, 'boot（joined）的 pull 顺带把第四腿拉了')
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-real', 'lan-off'])
  assert.equal(s.state.lan.devices[0].unread, 2, '快照里的角标逐字进表')
  handlers[EV_LAN](LANPEER('lan-ghost'))
  assert.equal(s.state.lan.devices.length, 3, '先让事件流的幽灵帧进表（丢帧的对称面：多帧）')
  await s.pull()
  assert.equal(lanCalls, 2, 'pull 重取再拉一次——selectPeer 走的正是这条腿')
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-real', 'lan-off'], '真相整表替换：幽灵被扫掉')
})

test('F-3 lan_peers 失败：pull 静默，设备表与前三腿都不动', async () => {
  const { ipc } = fakeIpc({
    lanScan: () => Promise.resolve([LANPEER('lan-a')]),
    lanPeers: () => Promise.reject('局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试'),
  })
  const s = createStore(ipc)
  await s.start()
  await tick()
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-a'], '启动扫描那条腿照常写快照')
  await s.pull()
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-a'], '第四腿失败不动设备表')
  assert.equal(s.state.inbox.length, 1, '前三腿照常')
  assert.equal(s.state.notice, null, '裁决 K：pull 的静默覆盖这条新腿')
})

test('局域网直发文本失败：directs 卡片转 failed 带 errorCopy，notice 只由 attempt 写一次，目标节点红脉冲', async () => {
  const { ipc } = fakeIpc({ lanSendText: () => Promise.reject('对方未在时限内确认接收') })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.lanSendText('lan-a', 'hi')
  assert.equal(ok, false, '返回值可判定——Composer 只在成功时清草稿')
  assert.equal(s.state.directs.length, 1)
  const d = s.state.directs[0]
  assert.equal(d.state, 'failed')
  assert.equal(d.via, 'lan', 'via 由 addDirect 盖章（U40 的红脉冲与失败 chip 都认它）')
  assert.ok(d.errorCopy, '卡片上的失败半句人话来自 errorCopy')
  assert.equal(s.state.notice, '对方未在时限内确认接收', 'notice 恰为这一句：updateDirect 不许再拼第二处（裁决 3）')
  assert.equal(s.state.fx['lan-a'].kind, 'fail', '发送失败即目标节点 fail 脉冲（U40）')
  assert.equal(s.state.fx['__self'].kind, 'ripple', '按下发送就从中心球起一次波纹')
})

test('局域网直发不可达：先排队不画红；设备上线后自动补发，卡片转 sent', async () => {
  let online = false
  const { ipc, handlers } = fakeIpc({
    lanSendText: () =>
      online
        ? Promise.resolve(null)
        : Promise.reject('对方设备当前不可达（离线或局域网端口被拦），请让对方保持程序打开后重试'),
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(await s.lanSendText('lan-a', 'hi'), false, '这一发没有立刻成功')
  const d = s.state.directs[0]
  assert.equal(d.state, 'queued', '不可达 = 挂起（重发一遍还有机会），不是 failed')
  assert.match(d.errorCopy, /排队/, '卡片上写清「它上线后自动重发」')
  assert.equal(s.state.fx['lan-a'], undefined, '排队不是失败：目标节点不画红脉冲')

  online = true
  handlers[EV_LAN](LANPEER('lan-a')) // 上线事件：补发只认这一个真相
  await tick()
  await tick()
  assert.equal(s.state.directs[0].state, 'sent', '同一张卡片就地转绿，不新开一行')
  assert.equal(s.state.notice, '在线的排队消息已补发', '补发成功给一句「刚才发生了什么」')
})

test('局域网直发被拒绝：不排队，直接 failed（重发是骚扰）', async () => {
  const { ipc } = fakeIpc({ lanSendText: () => Promise.reject('对方拒绝接收，或在确认等待里超时') })
  const s = createStore(ipc)
  await s.start()
  assert.equal(await s.lanSendText('lan-a', 'hi'), false)
  assert.equal(s.state.directs[0].state, 'failed')
})

test('局域网直发成功：卡片转 sent，两次发送是两个 id（seq 递增，directs 不合并同行）', async () => {
  const { ipc } = fakeIpc({ lanSendText: () => Promise.resolve(null) })
  const s = createStore(ipc)
  await s.start()
  assert.equal(await s.lanSendText('lan-a', '一'), true)
  assert.equal(await s.lanSendText('lan-a', '二'), true)
  assert.deepEqual(s.state.directs.map((d) => d.state), ['sent', 'sent'])
  assert.notEqual(s.state.directs[0].id, s.state.directs[1].id)
  assert.equal(s.state.notice, null, 'attempt 成功路径清 notice')
})

test('局域网直发文件：kind 是 file、fileName 取路径尾段（会话流的文件卡片靠它画）', async () => {
  const seen = []
  const { ipc } = fakeIpc({ lanSendFile: (host, path) => { seen.push([host, path]); return Promise.resolve(null) } })
  const s = createStore(ipc)
  await s.start()
  await s.lanSendFile('lan-a', '/Users/me/Desktop/report.pdf')
  assert.deepEqual(seen, [['lan-a', '/Users/me/Desktop/report.pdf']], '路径原样出界，与 send_file 同一口径')
  assert.equal(s.state.directs[0].kind, 'file')
  assert.equal(s.state.directs[0].fileName, 'report.pdf')
})

test('局域网直发文件失败：卡片名是解码后的占位名，不是 documentId 那串编码', async () => {
  const { ipc } = fakeIpc({
    lanSendFile: () => Promise.reject('对方未在时限内确认接收'),
  })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.lanSendFile('lan-a', 'content://com.android.externalstorage.documents/document/raw%3A%2Fstorage%2Femulated%2F0%2FDownload%2Fm4i-u104b.txt')
  assert.equal(ok, false)
  assert.equal(s.state.directs[0].fileName, 'm4i-u104b.txt', '失败卡片也得是人话名字（§25.4 ①）')
})

test('局域网直发文件成功：卡片名换成后端申报的线上名（单一源，去重改名也跟上）', async () => {
  const { ipc } = fakeIpc({ lanSendFile: () => Promise.resolve('m4i(1).u104b.txt') })
  const s = createStore(ipc)
  await s.start()
  await s.lanSendFile('lan-a', 'content://x/document/raw%3A%2FDownload%2Fm4i-u104b.txt')
  assert.equal(s.state.directs[0].state, 'sent')
  assert.equal(s.state.directs[0].fileName, 'm4i(1).u104b.txt', 'Kotlin 暂存时按已有文件去重改过名，卡片必须收后端那一份')
})

test('resolvePending(id,false)：本地先收队列，再走 lanRejectPending；accept 通道不许被碰', async () => {
  const calls = []
  const { ipc, handlers } = fakeIpc({
    lanRejectPending: (id) => { calls.push(['reject', id]); return Promise.resolve(null) },
    lanAcceptPending: (id) => { calls.push(['accept', id]); return Promise.resolve(null) },
  })
  const s = createStore(ipc)
  await s.start()
  handlers[EV_LAN_PENDING](PENDING('p1', 'lan-a'))
  assert.equal(s.state.pending.length, 1)
  await s.resolvePending('p1', false)
  assert.equal(s.state.pending.length, 0, '弹窗消费完即出队——队列是弹窗的唯一真相，不等回包')
  assert.deepEqual(calls, [['reject', 'p1']])
})

test('resolvePending(id,true)：accept 走 ipc.lanAcceptPending（收件行进会话由 EV_INBOX 泵负责，这里不再拉列表）', async () => {
  const calls = []
  const { ipc, handlers } = fakeIpc({
    lanAcceptPending: (id) => { calls.push(id); return Promise.resolve(null) },
    inboxList: () => { calls.push('inboxList'); return Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start()
  calls.length = 0 // start 的 pull 会进 inboxList——只看 resolvePending 这一步的动作
  handlers[EV_LAN_PENDING](PENDING('p2', 'lan-a', { kind: 'file', name: 'x.bin', size: 7 }))
  await s.resolvePending('p2', true)
  assert.deepEqual(calls, ['p2'], 'accept 只做「放行」一件事：行经 LanEvent::InboxRow→EV_INBOX 单通道出界（计划裁决）')
  assert.equal(s.state.pending.length, 0)
})

test('LAN 三路事件各自落位：EV_LAN 上设备、EV_LAN_PENDING 入队、EV_LAN_INVITE 装邀请、dismissInvite 清', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_LAN](LANPEER('lan-a', { friend: true }))
  assert.deepEqual(s.state.lan.devices.map((d) => d.hostname), ['lan-a'])
  handlers[EV_LAN_PENDING](PENDING('p1', 'lan-a'))
  assert.equal(s.state.pending.length, 1)
  handlers[EV_LAN_INVITE](INVITE())
  assert.equal(s.state.invite.disp, 'lan-b')
  assert.equal(s.state.invite.networkName, 'oschat-7f3a')
  s.dismissInvite()
  assert.equal(s.state.invite, null)
})

test('EV_INBOX 新行闪一次目标节点，重播不重复闪；EV_OUTBOX 失败给目标红脉冲', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_INBOX](IN('n1', 'dev-7', 900))
  assert.equal(s.state.fx['dev-7'].kind, 'flash')
  const seq = s.state.fx['dev-7'].seq
  handlers[EV_INBOX](IN('n1', 'dev-7', 900))
  assert.equal(s.state.fx['dev-7'].seq, seq, '同一条重播不重播动画——upsertInbox 返回 false 就是「不是新消息」')
  handlers[EV_OUTBOX](EV('o9', 'dev-9', { state: 'failed' }))
  assert.equal(s.state.fx['dev-9'].kind, 'fail')
})

test('clearFx 把动画位收掉（animationend 的出口）', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_INBOX](IN('n1', 'dev-7', 900))
  s.clearFx('dev-7')
  assert.equal(s.state.fx['dev-7'], undefined)
})

test('lanInterconnect 的回包就地更新设备表（friend 位翻转即界面证据）', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_LAN](LANPEER('lan-a'))
  await s.lanInterconnect('lan-a')
  assert.equal(s.state.lan.devices[0].friend, true)
  assert.equal(s.state.notice, null)
})

test('lanUnfriend 成功后本地翻 friend 位（命令回 ()，前端就地改这一位，不重拉快照）', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_LAN](LANPEER('lan-a', { friend: true }))
  await s.lanUnfriend('lan-a')
  assert.equal(s.state.lan.devices[0].friend, false)
})

// M3b 登记项 3：刷新匹配码（门是「本机有没有这串码」，不是圈主身份——I6）。
// 命令回包就是最新 circle_status（与 renameDevice 同一形态），
// 前端只合并回包、不自己拼新码——码的真相在 Rust 与盘上。
test('refreshCode 成功：回包的 currentCode 就地进圈子态，返回值可判定', async () => {
  const { ipc } = fakeIpc({ codeRefresh: () => Promise.resolve(CIRCLE({ currentCode: 'ZQ3M7K' })) })
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.circle.currentCode, 'ABCDEF', '刷新前是 start 拉到的那个码')
  const ok = await s.refreshCode()
  assert.equal(ok, true, 'Scene 的按钮 disabled 只认这个返回值')
  assert.equal(s.state.circle.currentCode, 'ZQ3M7K')
  assert.equal(s.state.notice, null)
})

// 后端两道门（未入圈 / 本机没码）reject 的是表驱动中文，前端原样进 notice（裁决 3）。
test('refreshCode 失败：人话进 notice，匹配码不动', async () => {
  const copy = '这台设备上没有保存匹配码，刷不了——请在创建这个圈子的那台设备上点「刷新匹配码」，再把新码告诉你'
  const { ipc } = fakeIpc({ codeRefresh: () => Promise.reject(copy) })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.refreshCode()
  assert.equal(ok, false)
  assert.equal(s.state.circle.currentCode, 'ABCDEF', '失败不许在前端造出一个假码')
  assert.equal(s.state.notice, copy)
})

test('setNoticeText：App 的邀请拦截写同一句 notice 通道（不另造文案位）', async () => {
  const { ipc } = fakeIpc()
  const s = createStore(ipc)
  s.setNoticeText('接受邀请前先填设备名')
  assert.equal(s.state.notice, '接受邀请前先填设备名')
  s.setNoticeText(null)
  assert.equal(s.state.notice, null)
})

test('启动时取一次 pending_share：有货就摆进 state.share，只取一次', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    // platform 必须是 android：start() 里那道一次性取用的门就认这个值，
    // 而 CIRCLE() 的默认 platform 是 'macos'（fixtures.js:9）——不覆写的话这条测试永远红在「没人调用」。
    circleStatus: () => Promise.resolve(CIRCLE({ platform: 'android' })),
    pendingShare: () => { calls.push(1); return Promise.resolve({ text: '冷启动那一发', files: [] }) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(calls, [1], '一次性取用：一次 start 只取一发，不许有轮询')
  assert.deepEqual(s.state.share, { text: '冷启动那一发', files: [] })
})

// M4h §5.3：那道门的判据从内联 `=== 'android'` 换成纯函数 offersShareIntake，白名单多了 macos。
// 正向（macos 取）与反向（windows 不取）各钉一次：只钉一边，删掉整道门或写反白名单都能活下来。
test('macos 启动回 pending_share：M4h 的 DESKTOP_SHARE 槽靠这一次取用才上屏', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    // CIRCLE() 默认就是 macos（fixtures.js:9），所以这条不必覆写 platform。
    pendingShare: () => { calls.push(1); return Promise.resolve({ text: '深链那一个', files: [] }) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(calls, [1], '桌面也取，且一次 start 只取一发')
  assert.deepEqual(s.state.share, { text: '深链那一个', files: [] })
})

test('windows/linux 启动不回 pending_share：没有注册面就没有槽', async () => {
  for (const platform of ['windows', 'linux']) {
    const calls = []
    const { ipc } = fakeIpc({
      circleStatus: () => Promise.resolve(CIRCLE({ platform })),
      pendingShare: () => { calls.push(1); return Promise.resolve(null) },
    })
    const s = createStore(ipc)
    await s.start()
    assert.deepEqual(calls, [], `${platform} 白名单外，取它是白跑一趟 IPC`)
  }
})

// M4h §5.2：桌面的深链/托盘与 Android 的 Kotlin 直推都发 share:arrived，订阅必须绑上。
// 少这一路时热启动的分享会静默丢掉（冷启动的 pending_share 反而能救回一发，测试会误绿），
// 所以这条走 handlers 通道，不碰 pendingShare。
test('EV_SHARE → shareArrived：热启动那一发从事件通道进弹层', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.share, null, '事件没来之前不许有弹层')
  await handlers[EV_SHARE]({ text: '热启动那一发', files: [] })
  assert.deepEqual(s.state.share, { text: '热启动那一发', files: [] })
})
test('未入网时的分享只出一句门，不摆弹层', async () => {
  const { ipc } = fakeIpc({ circleStatus: () => Promise.resolve(CIRCLE({ joined: false })) })
  const s = createStore(ipc)
  // 先 start()：joined 这道门的真相必须来自启动拉取。不 start 就直接调 shareArrived 的话，
  // 测试只是碰巧落在 initialState 的 joined:false 上，证明不了门认的是圈子状态。
  await s.start()
  await s.shareArrived({ text: 'hi', files: [] })
  assert.equal(s.state.share, null)
  assert.equal(s.state.notice, '你还没加入圈子——先加入一个圈子，才能把分享的东西发出去')
})

test('shareSend 先文本后文件、一条失败即停，全成才清意图', async () => {
  const sent = []
  const { ipc } = fakeIpc({
    sendText: (t, b) => { sent.push(['text', t, b]); return Promise.resolve([]) },
    // 哨兵串：断言「Rust 的成品句原样穿过 attempt」必须用 fake 自己抛的那串，
    // 不许用与期望相同的中文——否则一个「硬编码文案而不透传」的实现也能通过。
    sendFile: (t, p) => { sent.push(['file', t, p]); return p.endsWith('bad') ? Promise.reject('SENTINEL-发不出去') : Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start() // shareArrived 认 joined、shareSend 认名单——两者的真相都由这次启动拉取给出
  // /d/c 排在 /d/bad **之后**：它是「一条失败即停」那条 break 的唯一证据。
  // 三个文件都在 bad 之前时，删掉 break 的实现发出的序列一模一样，测试红不出来。
  await s.shareArrived({ text: 'hi', files: [{ name: 'a', path: '/d/a', size: 1 }, { name: 'b', path: '/d/bad', size: 1 }, { name: 'c', path: '/d/c', size: 1 }] })
  assert.equal(s.state.share !== null, true)
  const ok = await s.shareSend('dev-2')
  assert.equal(ok, false, '第二条失败 → 这一发没发完')
  assert.deepEqual(sent, [['text', 'dev-2', 'hi'], ['file', 'dev-2', '/d/a'], ['file', 'dev-2', '/d/bad']], '第三条不许再发')
  assert.equal(s.state.notice, 'SENTINEL-发不出去', '失败句原样进 notice：一次动作一处写（裁决 3）')
  assert.equal(s.state.share !== null, true, '没发完就把意图留着，让用户决定重发还是丢弃')
})

test('shareSend 文本就没发出去：一条文件都不发', async () => {
  const sent = []
  const { ipc } = fakeIpc({
    // 哨兵串同上一条的理由：这里断言的是「Rust 那句原样穿过 attempt」，不是 store 自己拼的。
    sendText: (t, b) => { sent.push(['text', t, b]); return Promise.reject('SENTINEL-文本没出去') },
    sendFile: (t, p) => { sent.push(['file', t, p]); return Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start()
  await s.shareArrived({ text: 'hi', files: [{ name: 'a', path: '/d/a', size: 1 }] })
  const ok = await s.shareSend('dev-2')
  assert.equal(ok, false)
  assert.deepEqual(sent, [['text', 'dev-2', 'hi']], '文本失败即停：文件一条都不碰')
  assert.equal(s.state.notice, 'SENTINEL-文本没出去')
  assert.equal(s.state.share !== null, true, '没发完就把意图留着')
})

test('shareSend 对着不在名单的目标：一句门，一条都不发', async () => {
  const sent = []
  const { ipc } = fakeIpc({
    sendText: (t, b) => { sent.push(['text', t, b]); return Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start() // 默认 peers() 就是 [PEER('dev-2')]：名单里有 dev-2、没有 dev-9
  await s.shareArrived({ text: 'hi', files: [] })
  const ok = await s.shareSend('dev-9')
  assert.equal(ok, false)
  assert.deepEqual(sent, [])
  assert.equal(s.state.notice, '那台设备已经不在了，请重新选一台')
})

// —— M4d 踢人（spec §2.5 / §3.4，终审 I4/I3 更正）。
// I4：circle_kick 回包是 poll_now(异步 notify) 后的**当下**快照（engine.peers()=内存 roster∪未摘 links），
// 可能仍含刚被踢那台——所以 kickPeer 成功后走**乐观移除**（removePeer），不拿回包 wholesale 覆盖、也不二次刷新。
// 权威收敛交给后台 roster poll 随后泵 peers:changed（秒级到 60s）；界面即时感由乐观移除补。
// I3：被踢（EV_KICKED）走 applyKicked——上屏 banner 同时清空 peers/inbox/outbox/active，不留 phantom 节点。

test('kickPeer 成功：乐观移除被踢节点，绝不拿可能陈旧的回包当权威（I4）', async () => {
  const seen = []
  let refreshCalls = 0
  const { ipc } = fakeIpc({
    peers: () => Promise.resolve([PEER('dev-2'), PEER('dev-9')]),
    // 回包刻意仍含 dev-9（模拟 engine.peers() 尚未摘干净）——乐观移除必须无视这份陈旧回包
    circleKick: (host) => { seen.push(host); return Promise.resolve([PEER('dev-2'), PEER('dev-9')]) },
    rosterRefresh: () => { refreshCalls++; return Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start() // 起态名单 [dev-2, dev-9]
  const ok = await s.kickPeer('dev-9')
  assert.equal(ok, true, '返回值可判定——菜单项可据此收尾')
  assert.deepEqual(seen, ['dev-9'], '被踢 hostname 原样出界')
  assert.deepEqual(
    s.state.peers.map((p) => p.hostname),
    ['dev-2'],
    '就地乐观移除 dev-9；回包里残留的 dev-9 不许留在界面（陈旧快照不是权威）',
  )
  assert.equal(refreshCalls, 0, 'kickPeer 不调 roster_refresh：即时靠乐观移除，权威靠后台泵')
  assert.equal(s.state.notice, null)
})

test('kickPeer 失败：人话进 notice，名单不动', async () => {
  const { ipc } = fakeIpc({
    circleKick: () => Promise.reject('这台设备没有把它移出的权限'),
  })
  const s = createStore(ipc)
  await s.start() // 拉到默认名单 [dev-2]
  const ok = await s.kickPeer('dev-9')
  assert.equal(ok, false)
  assert.equal(s.state.notice, '这台设备没有把它移出的权限')
  assert.deepEqual(s.state.peers.map((p) => p.hostname), ['dev-2'], '失败不动名单：拿假成功刷新界面就是撒谎')
})

test('EV_KICKED → kicked 上屏 + 清空圈子集合（I3 不留 phantom，专用通道不被 notice 串台）', async () => {
  const { ipc, handlers } = fakeIpc({
    peers: () => Promise.resolve([PEER('dev-2'), PEER('dev-9')]),
  })
  const s = createStore(ipc)
  await s.start()
  s.state.active = 'dev-2'
  assert.equal(s.state.kicked, null, '起态没有被踢')
  assert.ok(s.state.peers.length > 0 && s.state.inbox.length > 0, '先确认确有集合可清')
  handlers[EV_KICKED]('oschat-7f3a')
  assert.deepEqual(s.state.kicked, { networkName: 'oschat-7f3a' })
  assert.deepEqual(s.state.peers, [], '被踢后未入网态：phantom 节点必须清空')
  assert.deepEqual(s.state.inbox, [], '收件随退圈一起清')
  assert.deepEqual(s.state.outbox, [], '发件随退圈一起清')
  assert.equal(s.state.active, null, '会话面板随之关掉')
  assert.equal(s.state.notice, null, '被踢走 kicked，不写 notice——两条 UI 路径分得开（spec §2.4）')
})

test('dismissKicked 清位：点「我知道了」把 kicked 抹回 null', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_KICKED]('oschat-7f3a')
  assert.deepEqual(s.state.kicked, { networkName: 'oschat-7f3a' })
  s.dismissKicked()
  assert.equal(s.state.kicked, null, 'ack 后回到干净的未入网态（App.vue 的 banner 靠这一位收掉）')
})


// N9：被踢 banner 是「上一圈」的事实。重新入圈成功后顶栏不许继续喊「你已被移出圈子」——
// 收掉它的地方就是 applyCircle 看到 joined=true（EV_CIRCLE 每轮装配收口都推，不靠 ack 时序）。
test('重新入圈（joined=true）清掉被踢 banner；拆机那一帧的 joined=false 不清（N9）', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  handlers[EV_KICKED]('oschat-7f3a')
  assert.deepEqual(s.state.kicked, { networkName: 'oschat-7f3a' }, '先复现：被踢 banner 上屏')
  handlers[EV_CIRCLE](CIRCLE({ joined: false, ready: false }))
  assert.deepEqual(s.state.kicked, { networkName: 'oschat-7f3a' }, '未入网帧不收 banner：用户还没 ack')
  const ok = await s.joinCircle('ABCDEF', '阿桃')
  assert.equal(ok, true)
  assert.equal(s.state.kicked, null, '入圈回包 joined=true → 上一圈的被踢事实到此为止')
})

// —— M4g §6 开机自启：读回真值，不是回声 ——
// 这三条钉的是「界面那行开关显示的必须是系统那边的状态」：
// 命令成功但 plist 没落账时，Rust 侧回 Err（desktop::autostart_outcome），前端保持原值并红一声。

test('桌面启动读一次 autostart_state：上屏的是系统真值，不是起态的 false', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    // CIRCLE() 默认 platform='macos'（fixtures.js:9）——桌面那道门天然该开。
    autostartState: () => { calls.push(1); return Promise.resolve(true) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(calls, [1], '一次 start 只读一发：这一位没有轮询')
  assert.equal(s.state.autostart, true, '系统说开着，界面就得是开着')
})

test('Android 启动不回 autostart_state：那条命令在手机上永远回 false，读了也只是噪音', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    circleStatus: () => Promise.resolve(CIRCLE({ platform: 'android' })),
    autostartState: () => { calls.push(1); return Promise.resolve(false) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(calls, [], '删掉 start() 里 offersAutostart 那道门，这一句就会红')
  assert.equal(s.state.autostart, false)
})

// —— M4o 关于那一格：产品号只有一个源，屏上不许有第二个数字 ——
test('启动读一发 app_version：关于那格显示的是包里带的号，不是前端写死的', async () => {
  const calls = []
  const { ipc } = fakeIpc({ appVersion: () => { calls.push(1); return Promise.resolve('9.9.9') } })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(calls, [1], '一次 start 只读一发：产品号不会在运行期变，没有轮询的理由')
  assert.equal(s.state.appVersion, '9.9.9', '屏上是 IPC 的哨兵回包，证明这一格没有第二张版本号')
})

// M4q：版本号的来源是包，不是圈子。它挂在 circle_status 的成功面上，等于让「入网失败了」
// 这台设备连自己装的是哪一版都说不出口——而那正是最需要用版本号说话的一屏。
test('circle_status 读失败照样读产品号：关于那一格不跟入网状态一起消失', async () => {
  const { ipc } = fakeIpc({
    circleStatus: () => Promise.reject(new Error('hub 不在')),
    appVersion: () => Promise.resolve('9.9.9'),
    // M6：检查更新的静默默认——各测试按需覆写回包/抛错。
    updateCheck: () => Promise.resolve({ current: '0.2.0', latest: '0.2.0', has_update: false, url: 'https://github.com/x/y/releases/tag/v0.2.0', notes: '' }),
    updateOpen: () => Promise.resolve(null),
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.appVersion, '9.9.9', '把 appVersion 那两行搬回 if (r.ok) 里面，这一句就会红')
  assert.equal(s.state.booted, false, '入网失败仍是未 boot：这一发只修版本号，不改 boot 的判据')
})

test('setAutostart 落账成功：开关位写回的是回包里的真值', async () => {
  const seen = []
  const { ipc } = fakeIpc({
    autostartSet: (enabled) => { seen.push(enabled); return Promise.resolve(true) },
  })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.setAutostart(true)
  assert.deepEqual(seen, [true], '参数键走 ipc 层，这里钉的是动作把用户点的那一下原样交出去')
  assert.equal(ok, true)
  assert.equal(s.state.autostart, true)
  assert.equal(s.state.notice, null, 'attempt 成功要清 notice')
})

test('setAutostart 没落账：开关保持原样，红的是 Rust 那句人话（回声在这里被挡住）', async () => {
  const { ipc } = fakeIpc({
    autostartState: () => Promise.resolve(false),
    autostartSet: () => Promise.reject('自启开启没有落账：系统那边读回来的是「关闭」。这一行开关不按你点的显示。'),
  })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.setAutostart(true)
  assert.equal(ok, false)
  assert.equal(s.state.autostart, false, '没落账就不许把开关点亮——这是「读回真值」的界面那一半')
  assert.match(s.state.notice, /没有落账/, '人话单源在 Rust 表里，前端原样上屏')
})

// —— M5d：跨平面合并在 store 里的两条接线。
// 判据本体在 planar-merge.test.js（纯函数），这里钉的是 store **真的用了它**：
// ① fx 的键要换成环上真实存在的那一格，② 自动标读要按「一台机器的所有名字」各发一发。

const pairedLan = () => [LANPEER('lan-2', { circleHost: 'dev-2' })]

test('M5d：局域网那一格来的新消息闪在合并后的圈子节点上', async () => {
  const { ipc, handlers } = fakeIpc({ lanPeers: () => Promise.resolve(pairedLan()) })
  const s = createStore(ipc)
  await s.start() // 名单里有 dev-2，lan-2 又自己报了 dev-2 → 环上只有一格 dev-2
  handlers[EV_INBOX](IN('n1', 'lan-2', 900))
  assert.equal(s.state.fx['dev-2'].kind, 'flash', '键不换过来就是打在一格不存在的节点上，画面什么都不闪')
  assert.equal(s.state.fx['lan-2'], undefined)
})

test('M5d：没并上的机器（旧版本没报 chost）照旧闪在自己那一格', async () => {
  const { ipc, handlers } = fakeIpc({ lanPeers: () => Promise.resolve([LANPEER('lan-x')]) })
  const s = createStore(ipc)
  await s.start()
  handlers[EV_INBOX](IN('n1', 'lan-x', 900))
  assert.equal(s.state.fx['lan-x'].kind, 'flash')
})

test('M5d：进合并会话标读按名字各一发——局域网那一行的 read 圈子那一发标不到', async () => {
  const seen = []
  const { ipc, handlers } = fakeIpc({
    inboxMarkReadByPeer: (p) => { seen.push(p); return Promise.resolve(1) },
    lanPeers: () => Promise.resolve(pairedLan()),
  })
  const s = createStore(ipc)
  await s.start() // inbox 一条未读来自 dev-2（fakeIpc 默认）
  handlers[EV_INBOX](IN('n1', 'lan-2', 500))
  await tick()
  assert.deepEqual(seen, [], '面板关着时两面都不标（M4l 规则 1 不因为合并而放宽）')
  s.selectPeer('dev-2', 'circle')
  await tick()
  assert.deepEqual([...seen].sort(), ['dev-2', 'lan-2'], '一台机器两个名字 = 两发：Rust 侧按 hostname 标，少一发就留一行未读')
  assert.deepEqual(s.state.inbox.map((r) => r.read), [true, true], '两面都就地翻，不等下一次 pull')
})

test('M5d：只有局域网一面有未读时，圈子那个名字不发空标读', async () => {
  const seen = []
  const { ipc } = fakeIpc({
    inboxMarkReadByPeer: (p) => { seen.push(p); return Promise.resolve(1) },
    lanPeers: () => Promise.resolve(pairedLan()),
    inboxList: () => Promise.resolve([IN('i1', 'lan-2', 100)]),
  })
  const s = createStore(ipc)
  await s.start()
  s.selectPeer('dev-2', 'circle')
  await tick()
  assert.deepEqual(seen, ['lan-2'], '只发给真有未读行的那个名字')
  assert.equal(s.state.inbox[0].read, true)
})

test('M5d：直发失败的红脉冲落在合并后的那一格（发送走局域网，画面只有一格）', async () => {
  const { ipc } = fakeIpc({
    lanSendText: () => Promise.reject('对方拒绝接收'),
    lanPeers: () => Promise.resolve(pairedLan()),
  })
  const s = createStore(ipc)
  await s.start()
  const ok = await s.lanSendText('lan-2', 'hi')
  assert.equal(ok, false)
  assert.equal(s.state.fx['dev-2'].kind, 'fail')
  assert.equal(s.state.fx['lan-2'], undefined, '环上没有 lan-2 那一格，脉冲打在那里就是打空（U40 的画面会断）')
})


// —— M6：检查更新。三条纪律逐个钉：结果进 state.update、错误不抢全局 notice、打开下载页只认 info.url。
test('checkUpdate：有新版 → update.available，且不污染全局 notice', async () => {
  const { ipc } = fakeIpc({
    updateCheck: () => Promise.resolve({
      current: '0.2.0', latest: '0.3.0', has_update: true,
      url: 'https://github.com/alleyfrost/os-chat/releases/tag/v0.3.0', notes: '修了几处交互',
    }),
  })
  const s = createStore(ipc)
  await s.checkUpdate()
  assert.equal(s.state.update.status, 'available')
  assert.equal(s.state.update.info.latest, '0.3.0')
  assert.equal(s.state.notice, null)
})

test('checkUpdate：已是最新 → update.latest', async () => {
  const { ipc } = fakeIpc()
  const s = createStore(ipc)
  await s.checkUpdate()
  assert.equal(s.state.update.status, 'latest')
})

test('checkUpdate：网络失败 → update.error 带 Rust 的人话，notice 仍是空的', async () => {
  const { ipc } = fakeIpc({ updateCheck: () => Promise.reject('连不上 GitHub（超时）：检查网络后再试。') })
  const s = createStore(ipc)
  await s.checkUpdate()
  assert.equal(s.state.update.status, 'error')
  assert.match(s.state.update.message, /连不上 GitHub/)
  assert.equal(s.state.notice, null)
})

test('openUpdate：只把 info.url 交给 Rust，没有结果时什么都不发', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    updateCheck: () => Promise.resolve({ current: '0.2.0', latest: '0.3.0', has_update: true, url: 'https://github.com/alleyfrost/os-chat/releases/tag/v0.3.0', notes: '' }),
    updateOpen: (url) => { calls.push(url); return Promise.resolve(null) },
  })
  const s = createStore(ipc)
  await s.openUpdate()
  assert.deepEqual(calls, [])
  await s.checkUpdate()
  await s.openUpdate()
  assert.deepEqual(calls, ['https://github.com/alleyfrost/os-chat/releases/tag/v0.3.0'])
})

test('imageOf 同一个 id 只问一次 Rust，失败也缓存成 null（不反复打 IPC）', async () => {
  const seen = []
  const { ipc } = fakeIpc({
    inboxImage: (id) => { seen.push(id); return Promise.resolve(id === 'i1' ? 'data:image/png;base64,AA' : null) },
  })
  const s = createStore(ipc)
  const a = await s.imageOf('i1')
  const b = await s.imageOf('i1')
  assert.equal(a, 'data:image/png;base64,AA')
  assert.equal(b, a)
  assert.deepEqual(seen, ['i1'], '同一张图只跨一次 IPC')
  assert.equal(await s.imageOf('i2'), null)
})

test('imageOf 的 IPC 抛错折成 null：一张图没读出来不该让会话报红', async () => {
  const { ipc } = fakeIpc({ inboxImage: () => Promise.reject('读不出来') })
  const s = createStore(ipc)
  assert.equal(await s.imageOf('i1'), null)
  assert.equal(s.state.notice, null, '预览失败不是用户动作失败，不写 notice')
})

test('clearInbox 带会话清理、返回计数，并重新拉列表（行消失、图片缓存清空）', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    inboxClear: (peer) => { calls.push(peer); return Promise.resolve(3) },
    inboxImage: () => Promise.resolve('data:image/png;base64,AA'),
    // 清完 pull 一次：库里已经没有了
    inboxList: () => Promise.resolve([]),
  })
  const s = createStore(ipc)
  await s.pull()
  await s.imageOf('i1')
  const n = await s.clearInbox('dev-2')
  assert.equal(n, 3)
  assert.deepEqual(calls, ['dev-2'])
  assert.deepEqual(s.state.inbox, [], '清完以库里为准，不在前端自己摘')
  assert.equal(s.state.notice, null)
})

test('clearInbox 全部时的 peer 是显式 null；失败返回 -1 且不动列表', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    inboxClear: (peer) => { calls.push(peer); return Promise.reject('库读不出来') },
  })
  const s = createStore(ipc)
  const n = await s.clearInbox()
  assert.equal(n, -1)
  assert.deepEqual(calls, [null])
  assert.equal(s.state.notice, '库读不出来')
})

test('clearOutbox 清终态发送记录并刷新；失败 -1', async () => {
  const { ipc } = fakeIpc({ outboxClear: () => Promise.resolve(2), outboxList: () => Promise.resolve([]) })
  const s = createStore(ipc)
  assert.equal(await s.clearOutbox(), 2)
  assert.deepEqual(s.state.outbox, [])
})

test('clearOutbox 失败返回 -1，notice 走 attempt 的那一句', async () => {
  const { ipc } = fakeIpc({ outboxClear: () => Promise.reject('清不掉') })
  const s = createStore(ipc)
  assert.equal(await s.clearOutbox(), -1)
  assert.equal(s.state.notice, '清不掉')
})

test('forward 把 id 与目标原样交给 Rust，成功后拉一次列表', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    forwardInbox: (id, target) => { calls.push([id, target]); return Promise.resolve([]) },
    outboxList: () => Promise.resolve([]),
  })
  const s = createStore(ipc)
  assert.equal(await s.forward('b1', 'dev-2'), true)
  assert.deepEqual(calls, [['b1', 'dev-2']])
  assert.deepEqual(s.state.outbox, [])
})

test('forward 失败回 false，notice 走 attempt 的那一句（不回删计数）', async () => {
  const { ipc } = fakeIpc({ forwardInbox: () => Promise.reject('目标设备不在线') })
  const s = createStore(ipc)
  assert.equal(await s.forward('b1', 'dev-2'), false)
  assert.equal(s.state.notice, '目标设备不在线')
})

test('systemBack：会话多选的 BACK 钩子排在第一，返回 true 时抽屉不动', async () => {
  const { ipc } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  s.selectPeer('dev-2', 'circle')
  let called = 0
  globalThis.window = { __oschatConvBack: () => { called++; return true } }
  assert.equal(s.systemBack(), true)
  assert.equal(called, 1)
  assert.equal(s.state.active, 'dev-2', '多选先吞掉这一下 BACK，抽屉还在')
  globalThis.window.__oschatConvBack = () => false
  assert.equal(s.systemBack(), true, '钩子放行后这一下才关抽屉')
  assert.equal(s.state.active, null)
  delete globalThis.window
})
