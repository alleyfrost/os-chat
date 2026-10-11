import test from 'node:test'
import assert from 'node:assert/strict'
import { createStore } from '../src/store.js'
import { EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED } from '../src/ipc.js'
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

test('start()：一次拉齐四张表并绑定四个事件名', async () => {
  const { ipc, handlers } = fakeIpc()
  const s = createStore(ipc)
  await s.start()
  assert.equal(s.state.booted, true)
  assert.equal(s.state.circle.displayName, '阿桃')
  assert.equal(s.state.peers.length, 1)
  assert.equal(s.state.inbox.length, 1)
  assert.equal(s.state.outbox.length, 1)
  assert.equal(s.state.notice, null)
  assert.deepEqual(Object.keys(handlers).sort(), [EV_INBOX, EV_OUTBOX, EV_PEERS, EV_RECOVERED].sort())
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

test('createCircle 成功后补拉三张表，事件监听只注册一次', async () => {
  let onCalls = 0
  const handlers = {}
  const { ipc } = fakeIpc({
    circleStatus: () => Promise.resolve(CIRCLE({ joined: false, ready: false, currentCode: null })),
    on: (name, h) => { handlers[name] = h; onCalls++; return Promise.resolve(() => {}) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.equal(onCalls, 4)
  await s.createCircle('阿桃')
  assert.equal(onCalls, 4, '重新 start 只补拉，不重复绑监听')
  assert.equal(s.state.circle.joined, true)
  assert.equal(s.state.inbox.length, 1)
  assert.equal(s.state.outbox.length, 1)
  await s.joinCircle('ABCDEF', '阿桃')
  assert.equal(onCalls, 4)
  handlers[EV_INBOX](IN('i5', 'dev-9', 500))
  assert.equal(s.state.inbox.length, 2)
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
