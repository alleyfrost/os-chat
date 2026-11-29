import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { makeIpc, EV_PEERS, EV_INBOX, EV_OUTBOX, EV_RECOVERED, EV_CIRCLE, EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE, EV_KICKED, EV_SHARE, PAGE } from '../src/ipc.js'

// Task 5 那张表的前端镜像：命令名 + JS 键逐字钉死。
// 这条测试是整个前端的契约门——键名拼错在运行期只会变成「参数缺失」，
// 而 Rust 侧 `Option` 收下 null，症状是「列表莫名其妙是空的」，那是最难查的一类 bug。
test('命令表的命令名与入参键逐字对齐 commands.rs', async () => {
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
  await ipc.inboxMarkReadByPeer('dev-2')
  await ipc.inboxDelete('b1')
  await ipc.inboxImage('b1')
  await ipc.inboxClear()
  await ipc.inboxClear('dev-2')
  await ipc.outboxClear()
  await ipc.forwardInbox('b1', 'dev-2')
  await ipc.outboxList()
  await ipc.outboxRetry('b1', 'dev-2')
  await ipc.saveTo('b1', '/tmp/out.bin')
  await ipc.saveToMedia('b1')
  await ipc.pendingShare()
  await ipc.autostartState()
  await ipc.autostartSet(true)
  await ipc.appVersion()
  await ipc.updateCheck()
  await ipc.updateOpen('https://github.com/alleyfrost/os-chat/releases/tag/v0.3.0')

  assert.deepEqual(
    calls.map(([cmd]) => cmd),
    [
      'circle_status', 'create_circle', 'join_circle', 'roster_refresh', 'peers',
      'send_text', 'send_file', 'inbox_list', 'inbox_list', 'inbox_mark_read_by_peer',
      'inbox_delete', 'inbox_image', 'inbox_clear', 'inbox_clear', 'outbox_clear',
      'forward_inbox', 'outbox_list', 'outbox_retry', 'save_to', 'save_to_media',
      'pending_share', 'autostart_state', 'autostart_set', 'app_version',
      'update_check', 'update_open',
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
    { peer: 'dev-2' },
    { id: 'b1' },
    { id: 'b1' },
    { peer: null },
    { peer: 'dev-2' },
    {},
    { id: 'b1', target: 'dev-2' },
    {},
    { id: 'b1', target: 'dev-2' },
    { id: 'b1', dest: '/tmp/out.bin' },
    { id: 'b1' },
    {},
    {},
    { enabled: true },
    {},
    {},
    { url: 'https://github.com/alleyfrost/os-chat/releases/tag/v0.3.0' },
  ])
})

// 交叉门：ipc.js 里每一条 `invoke('x')` 的 x 都必须出现在 lib.rs 的 generate_handler! 名单里。
// 上面那条钉的是「前端叫得出什么名字」，这一条钉的是「Rust 那头有没有人接」——两边各自为证时，
// 漏登记在运行期只会让那一格界面永远空白，不报错、不红日志（M4g 判据⑤对 autostart 两条做的同一件事，这里扩到整张表）。
test('ipc.js 的每条命令都在 lib.rs 的 generate_handler! 名单里', () => {
  const js = fs.readFileSync(new URL('../src/ipc.js', import.meta.url), 'utf8')
  const rs = fs.readFileSync(new URL('../../src/lib.rs', import.meta.url), 'utf8')
  const names = [...js.matchAll(/invoke\('([a-z_]+)'/g)].map((m) => m[1])
  // 门自己失效的两种形状都要判红：正则没命中（扫出 0 条）与只扫出一小截。
  assert.ok(names.length >= 30, `只扫到 ${names.length} 条 invoke：要么命令表被删空，要么这条正则失效了`)
  const missing = names.filter((n) => !new RegExp(`app::commands::${n}\\s*,`).test(rs))
  assert.deepEqual(missing, [], '这些前端命令在 Rust 的登记名单里找不到')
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

// M5 T8：九条局域网命令的名字与参数键逐字钉（镜像 Rust commands.rs 的 snake_case 参数名）。
test('9 条 lan_* 命令的命令名与入参键逐字对齐 Task 7', async () => {
  const calls = []
  const ipc = makeIpc({
    invoke: (cmd, args) => { calls.push([cmd, args]); return Promise.resolve([]) },
    listen: () => Promise.resolve(() => {}),
  })
  await ipc.lanScan()
  await ipc.lanPeers()
  await ipc.lanInterconnect('lan-1')
  await ipc.lanUnfriend('lan-1')
  await ipc.lanSendText('lan-1', 'hi')
  await ipc.lanSendFile('lan-1', '/tmp/a.bin')
  await ipc.lanAcceptPending('lt-1')
  await ipc.lanRejectPending('lt-1')
  await ipc.lanInvite('lan-1')
  assert.deepEqual(calls.map(([c]) => c), [
    'lan_scan', 'lan_peers', 'lan_interconnect', 'lan_unfriend',
    'lan_send_text', 'lan_send_file', 'lan_accept_pending', 'lan_reject_pending', 'lan_invite',
  ])
  assert.deepEqual(calls.map(([, a]) => a), [
    {}, {}, { host: 'lan-1' }, { host: 'lan-1' },
    { host: 'lan-1', body: 'hi' }, { host: 'lan-1', path: '/tmp/a.bin' },
    { id: 'lt-1' }, { id: 'lt-1' }, { host: 'lan-1' },
  ])
})

// 三条局域网事件名与 supervisor 的 EV_LAN* 常量逐字同。
test('LAN 三事件名逐字对齐 supervisor', () => {
  assert.deepEqual([EV_LAN, EV_LAN_PENDING, EV_LAN_INVITE], ['lan:device', 'lan:pending', 'lan:invite'])
})

// M3b 登记项 3：命令名逐字对齐 commands.rs 的 code_refresh（无参命令的出界形态就是 {}）。
test('codeRefresh 的命令名与入参键逐字对齐', async () => {
  const calls = []
  const ipc = makeIpc({
    invoke: (cmd, args) => { calls.push([cmd, args]); return Promise.resolve({}) },
    listen: () => Promise.resolve(() => {}),
  })
  await ipc.codeRefresh()
  assert.deepEqual(calls, [['code_refresh', {}]])
})

// M4d：踢人命令名与入参键逐字对齐 commands.rs 的 circle_kick（参数 hostname；回包 = 最新名单 Vec<PeerDto>）。
// 键拼错的后果同第一条评论：Rust 侧 hostname 非 Option，缺键直接是 IPC 报错，但拼成 host 这类近义
// 才会静默——这条把它钉成 { hostname }，与 lan_* 那族的 { host } 区分开（踢的是圈子 roster，不是局域网好友）。
test('circleKick 的命令名与入参键逐字对齐', async () => {
  const calls = []
  const ipc = makeIpc({
    invoke: (cmd, args) => { calls.push([cmd, args]); return Promise.resolve([]) },
    listen: () => Promise.resolve(() => {}),
  })
  await ipc.circleKick('dev-2')
  assert.deepEqual(calls, [['circle_kick', { hostname: 'dev-2' }]])
})

// M4d：被踢专用事件名逐字对齐 supervisor 的 EV_KICKED（'circle:kicked'）。
test('EV_KICKED 事件名逐字对齐 supervisor', () => {
  assert.equal(EV_KICKED, 'circle:kicked')
})

// M4h §5.2：分享入向的事件名与 supervisor 的 EV_SHARE（'share:arrived'）逐字同。
// 两个平面（Android 的 Kotlin 直推、桌面的深链/托盘）都发这一发，名字错一个字符就是静默丢分享。
test('EV_SHARE 事件名逐字对齐 supervisor', () => {
  assert.equal(EV_SHARE, 'share:arrived')
})
