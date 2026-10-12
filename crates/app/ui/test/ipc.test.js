import test from 'node:test'
import assert from 'node:assert/strict'
import { makeIpc, EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE, PAGE } from '../src/ipc.js'

// Task 5 那张表的前端镜像：命令名 + JS 键逐字钉死。
// 这条测试是整个前端的契约门——键名拼错在运行期只会变成「参数缺失」，
// 而 Rust 侧 `Option` 收下 null，症状是「列表莫名其妙是空的」，那是最难查的一类 bug。
test('13 条命令的命令名与入参键逐字对齐 Task 5', async () => {
  const calls = []
  const ipc = makeIpc({
    invoke: (cmd, args) => {
      calls.push([cmd, args])
      return Promise.resolve([])
    },
    listen: () => Promise.resolve(() => {}),
  })
  await ipc.circleStatus()
  await ipc.createCircle('阿桃')
  await ipc.joinCircle('ABCDEF', '阿桃')
  await ipc.rosterRefresh()
  await ipc.peers()
  await ipc.sendText('all', 'hi')
  await ipc.sendFile('dev-2', '/tmp/a.bin')
  await ipc.inboxList()
  await ipc.inboxList('dev-2', 50, 200)
  await ipc.inboxMarkRead('b1')
  await ipc.inboxDelete('b1')
  await ipc.outboxList()
  await ipc.outboxRetry('b1', 'dev-2')
  await ipc.saveTo('b1', '/tmp/out.bin')

  assert.deepEqual(
    calls.map(([cmd]) => cmd),
    [
      'circle_status', 'create_circle', 'join_circle', 'roster_refresh', 'peers',
      'send_text', 'send_file', 'inbox_list', 'inbox_list', 'inbox_mark_read',
      'inbox_delete', 'outbox_list', 'outbox_retry', 'save_to',
    ],
  )
  assert.deepEqual(calls.map(([, a]) => a), [
    {},
    { displayName: '阿桃' },
    { code: 'ABCDEF', displayName: '阿桃' },
    {}, {},
    { target: 'all', body: 'hi' },
    { target: 'dev-2', path: '/tmp/a.bin' },
    { peer: null, limit: PAGE, offset: 0 },
    { peer: 'dev-2', limit: 50, offset: 200 },
    { id: 'b1' },
    { id: 'b1' },
    {},
    { id: 'b1', target: 'dev-2' },
    { id: 'b1', dest: '/tmp/out.bin' },
  ])
})

// `Option` 参数一律显式给值：`null` 走 serde 的 None，缺键则依赖 Tauri 的默认处理——
// 两者行为在版本间最容易漂移，所以这里把「显式」钉成断言。
test('inbox_list 的可选参数永远显式出现', async () => {
  const seen = []
  const ipc = makeIpc({ invoke: (c, a) => { seen.push(a); return Promise.resolve([]) }, listen: () => Promise.resolve(() => {}) })
  await ipc.inboxList()
  await ipc.inboxList(null, undefined, undefined)
  for (const a of seen) {
    assert.deepEqual(Object.keys(a).sort(), ['limit', 'offset', 'peer'])
    assert.equal(a.peer, null)
    assert.equal(a.limit, 200)
    assert.equal(a.offset, 0)
  }
})

// 泵发的是 `emit(name, payload)`；前端 `listen` 拿到的是 `{ event, payload, id }`。
// 解包发生在 ipc 层一次，store/state 从此只看见 payload——两处解包就会有「有时是包、有时是芯」。
test('on 解包 payload，五个事件名与 Task 4 的 Rust 常量逐字相同', async () => {
  const bound = []
  const ipc = makeIpc({
    invoke: () => Promise.resolve([]),
    listen: (name, handler) => {
      bound.push([name, handler])
      return Promise.resolve(() => {})
    },
  })
  let got = null
  await ipc.on(EV_INBOX, (p) => { got = p })
  assert.equal(bound.length, 1)
  assert.equal(bound[0][0], 'inbox:new')
  await bound[0][1]({ event: 'inbox:new', id: 7, payload: { id: 'i1' } })
  assert.deepEqual(got, { id: 'i1' })
  assert.deepEqual(
    [EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE],
    ['peers:changed', 'inbox:new', 'outbox:state', 'store:recovered', 'circle:changed'],
  )
})
