import test from 'node:test'
import assert from 'node:assert/strict'
import { createStore } from '../src/store.js'
import { EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE } from '../src/ipc.js'
import { ALL } from '../src/state.js'
import { CIRCLE, PEER, IN, OUT, EV } from './fixtures.js'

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
    inboxMarkRead: () => Promise.resolve(IN('i1', 'dev-2', 100, { read: true })),
    inboxDelete: () => Promise.resolve(null),
    outboxList: () => Promise.resolve([OUT('o9', 'dev-9')]),
    outboxRetry: () => Promise.resolve(null),
    saveTo: () => Promise.resolve(null),
    on: (name, handler) => {
      handlers[name] = handler
      return Promise.resolve(() => {})
    },
  }
  return { ipc: Object.assign(ipc, over), handlers }
}

test('start()：一次拉齐四张表并绑定五个事件名', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.booted, true)
  assert.equal(s.state.circle.displayName, '阿桃')
  assert.equal(s.state.peers.length, 1)
  assert.equal(s.state.inbox.length, 1)
  assert.equal(s.state.outbox.length, 1)
  assert.equal(s.state.notice, null)
  assert.deepEqual(Object.keys(handlers).sort(), [EV_INBOX, EV_OUTBOX, EV_PEERS, EV_RECOVERED, EV_CIRCLE].sort())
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
  assert.equal(onCalls, 5)
  await s.createCircle('阿桃')
  assert.equal(onCalls, 5, '重新 start 只补拉，不重复绑监听')
  assert.equal(s.state.circle.joined, true)
  assert.equal(s.state.inbox.length, 1)
  assert.equal(s.state.outbox.length, 1)
  await s.joinCircle('ABCDEF', '阿桃')
  assert.equal(onCalls, 5)
  handlers[EV_INBOX](IN('i5', 'dev-9', 500))
  assert.equal(s.state.inbox.length, 2)
})

// 五条监听必须各自独立绑定：ipc.on 是跨界调用，任何一条都可能 reject（真机上 listen 会失败）。
// 若第一条的 reject 把整个绑定块打断：后面的监听永远绑不上、booted 永远不为真
// （App.vue 就永久停在「加载中…」）、而下一次 start() 也不会再补绑——跳过判断只认「进过这个块」，
// 不认「那一条到底绑成了没有」。
// 这一条钉住三件事：start() 不 reject；五条里绑成了后面四条；booted 只取决于 circle_status。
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
  assert.deepEqual(bound, [EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE], '第一条失败不许把后面四条一起带走')
  assert.equal(s.state.notice, null, '绑定失败是后台路径，不糊错误框（裁决 K）')

  await s.start()
  assert.deepEqual(bound, [EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE, EV_PEERS], '失败的那一条在下一次 start 补绑；已绑成的四条不许出现第二次')
})

test('send 的两条路径把返回的行并进列表，markRead/remove 各自回包就地更新', async () => {
  const { ipc } = fakeIpc({ outboxList: () => Promise.resolve([]) })
  const s = createStore(ipc)
  await s.start()
  await s.sendText('all', 'hi')
  await s.sendFile('dev-2', '/tmp/a.bin')
  assert.deepEqual(s.state.outbox.map((r) => r.id), ['o1', 'o2'])
  assert.equal(s.state.outbox[0].text, 'hi', '自己发的文本要能在会话流里画出自己的气泡')
  assert.equal(s.state.inbox[0].read, false)
  await s.markRead('i1')
  assert.equal(s.state.inbox[0].read, true)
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
// boot/join/retry 之外没有别的 pull() 出口，所以切会话该走一次。
test('select 后自动 pull()：切会话触发一次列表重取（M4-1）', async () => {
  let pullCount = 0
  const inboxRows = [IN('i1', 'dev-2', 100), IN('i2', 'dev-2', 200)]
  const { ipc } = fakeIpc({
    inboxList: () => { pullCount++; return Promise.resolve(inboxRows.map(r => ({...r}))) },
  })
  const s = createStore(ipc)
  await s.start()
  const initial = pullCount
  s.select('dev-2')
  await tick()
  assert.equal(pullCount, initial + 1, '切会话触发了一次 pull')
  assert.equal(s.state.active, 'dev-2')
})

const tick = () => new Promise((r) => setTimeout(r, 0))

test('进入会话即读完它：all 视图不翻已读，重播不重发', async () => {
  const ids = []
  const { ipc, handlers } = fakeIpc({
    inboxMarkRead: (id) => { ids.push(id); return Promise.resolve(IN(id, 'dev-2', 100, { read: true })) },
  })
  const s = createStore(ipc)
  await s.start()                       // inbox 里有一条未读的 i1（dev-2）
  s.select(ALL)
  handlers[EV_INBOX](IN('n1', 'dev-2', 500))
  await tick()
  assert.deepEqual(ids, [], '全部设备视图里不自动标读——角标是给用户看的')
  s.select('dev-2')
  await tick()
  assert.deepEqual(ids, ['i1', 'n1'], '进会话把它的未读一次性标掉')
  ids.length = 0
  handlers[EV_INBOX](IN('n1', 'dev-2', 500))
  await tick()
  assert.deepEqual(ids, [], '同一条重播不再发第二次 markRead')
  handlers[EV_INBOX](IN('n2', 'dev-2', 600))
  await tick()
  assert.deepEqual(ids, ['n2'], '正看着会话时新到的一条也会被标掉')
})

test('后台标读失败：静默吞掉并把这条退回「已试集合」，下次状态变化再试', async () => {
  let calls = 0
  const { ipc } = fakeIpc({
    inboxMarkRead: () => { calls++; return Promise.reject('条目已经不在了') },
    // M4-1：select 触发 pull()，inboxList 返回的行状态要与数据库一致
    inboxList: () => Promise.resolve([IN('i1', 'dev-2', 100, { read: false })]),
  })
  const s = createStore(ipc)
  await s.start()
  s.select('dev-2')
  await tick()
  assert.equal(calls, 1)
  assert.equal(s.state.notice, null, '用户什么都没做，不该被一条后台失败糊一脸（同裁决 K 的口径）')
  assert.equal(s.state.inbox[0].read, false)
  s.select(ALL)
  s.select('dev-2')
  // M4-1：select 现在触发 pull()——需要等它的 Promise.all 落地后再看 watch
  await tick()
  await tick()
  assert.equal(calls, 2, '失败的那条允许重试，而不是永远标不上')
})

test('标读的回包就地翻转，角标由 Rust 补发的 peers:changed 收敛（裁决 F）', async () => {
  const { ipc, handlers } = fakeIpc({
    peers: () => Promise.resolve([PEER('dev-2', { unread: 1 })]),
    inboxMarkRead: (id) => Promise.resolve(IN(id, 'dev-2', 100, { read: true })),
    // M4-1：select 触发 pull()——inboxList 返回的 read 状态要与 markRead 之后一致
    inboxList: () => Promise.resolve([IN('i1', 'dev-2', 100, { read: true })]),
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.peers[0].unread, 1)
  s.select('dev-2')
  await tick()
  assert.equal(s.state.inbox[0].read, true)
  handlers[EV_PEERS]([PEER('dev-2', { unread: 0 })])
  assert.equal(s.state.peers[0].unread, 0, '前端不减计数：角标只从快照来')
})
