// crates/app/ui/test/lan.test.js
// M5 T8：LAN 状态切片的 reducer 全是纯函数就地改——这里逐条钉语义，
// 与 state.js 顶注的裁决 I 同口径（不 import vue，不碰全局）。
import test from 'node:test'
import assert from 'node:assert/strict'
import * as S from '../src/state.js'

const dev = (host, online = true, friend = false) => ({
  hostname: host, displayName: host.toUpperCase(), ip: '10.0.0.2', online, friend, unread: 0,
})

test('setLanSnapshot 整体换列表、不动 scanning 位', () => {
  const s = S.initialState()
  S.setLanScanning(s, true)
  S.setLanSnapshot(s, [dev('a')])
  assert.equal(s.lan.devices.length, 1)
  assert.equal(s.lan.scanning, true, '快照不改扫描位：清位是 scan promise 落定的职责')
})

test('upsertLanDevice 原位替换、新增追加尾部', () => {
  const s = S.initialState()
  S.upsertLanDevice(s, dev('a'))
  S.upsertLanDevice(s, dev('b'))
  S.upsertLanDevice(s, dev('a', false))
  assert.deepEqual(s.lan.devices.map((d) => d.hostname), ['a', 'b'], '原位替换不许挪顺序')
  assert.equal(s.lan.devices[0].online, false, '同 hostname 覆盖为最新值')
})

test('setFx 同键重放 seq 自增，clearFx 只清该键', () => {
  const s = S.initialState()
  S.setFx(s, '__self', 'ripple')
  const first = s.fx['__self'].seq
  S.setFx(s, '__self', 'ripple')
  assert.ok(s.fx['__self'].seq > first, '同帧同类动画要靠 key 变化重挂')
  S.setFx(s, 'a', 'flash')
  S.clearFx(s, '__self')
  assert.equal(s.fx['__self'], undefined)
  assert.ok(s.fx['a'])
})

test('pushPending 同 id 覆盖不重复，popPending 按 id 移除并返回移除项', () => {
  const s = S.initialState()
  const p = { id: 'p1', host: 'a', disp: 'A', kind: 'text', name: null, size: 2 }
  S.pushPending(s, p)
  S.pushPending(s, { ...p, size: 9 })
  assert.equal(s.pending.length, 1, '同 id 覆盖')
  assert.equal(s.pending[0].size, 9)
  const popped = S.popPending(s, 'p1')
  assert.equal(popped.size, 9)
  assert.equal(s.pending.length, 0)
  assert.equal(S.popPending(s, 'ghost'), undefined, '不在队里返回 undefined，不抛错')
})

test('setInvite 装/清两态', () => {
  const s = S.initialState()
  S.setInvite(s, { host: 'a', disp: 'A', network_name: 'oschat-x', code: '123456' })
  assert.equal(s.invite.code, '123456')
  S.setInvite(s, null)
  assert.equal(s.invite, null)
})

test('addDirect 打 via=lan，updateDirect 按 id 补丁', () => {
  const s = S.initialState()
  S.addDirect(s, { id: 'd1', target: 'a', kind: 'text', text: 'hi', state: 'sending', ts: 10 })
  assert.equal(s.directs[0].via, 'lan', 'via 由 reducer 盖章，调用方不手写')
  S.updateDirect(s, 'd1', { state: 'failed', errorCopy: '对方拒绝接收' })
  assert.equal(s.directs[0].state, 'failed')
  assert.equal(s.directs[0].errorCopy, '对方拒绝接收')
})

test('timeline 归并 directs：同目标按 ts 排，失败直发排最后且带 via', () => {
  const s = S.initialState()
  S.addDirect(s, { id: 'd1', target: 'a', kind: 'text', text: 'hi', state: 'failed', ts: 10 })
  S.pushPending(s, { id: 'p1', host: 'a', disp: 'A', kind: 'text', name: null, size: 2 })
  const items = S.timeline(s, 'a')
  assert.deepEqual(items.map((i) => [i.dir, i.row.id]), [['direct', 'd1']], 'pending 不进会话流——它是弹窗队列')
  assert.equal(items[0].row.via, 'lan')
})

// §25.4 ①：卡片名不许是 SAF documentId 的那一串百分号编码。
// 判据与线上名同源——线上名由 Rust 从落盘文件尾段取，前端这份只是占位。
test('directFileName：SAF documentId 解出干净文件名', () => {
  assert.equal(
    S.directFileName('content://com.android.externalstorage.documents/document/raw%3A%2Fstorage%2Femulated%2F0%2FDownload%2Fm4i-u104b.txt'),
    'm4i-u104b.txt',
  )
  assert.equal(S.directFileName('content://com.android.externalstorage.documents/tree/primary%3ADownload/document/primary%3ADownload%2Fm4i%20u104.txt'), 'm4i u104.txt')
})

test('directFileName：普通路径照旧取尾段（posix 与 windows 分隔符都认）', () => {
  assert.equal(S.directFileName('/Users/me/Desktop/report.pdf'), 'report.pdf')
  assert.equal(S.directFileName('C:\\Users\\me\\Desktop\\report.pdf'), 'report.pdf')
})

test('directFileName：坏编码与边界不抛错，回退成可读的原样', () => {
  assert.equal(S.directFileName('content://x/document/raw%3Az%zz'), 'raw%3Az%zz', '解不开的百分号保持原样，不发明一个名字')
  assert.equal(S.directFileName('/tmp/dir/'), '/tmp/dir/', '尾斜杠没有尾段可取——回退整串而不是空卡片')
  assert.equal(S.directFileName(''), '', '空串进空串出')
})

test('setActivePeer 双写 host 与 source', () => {
  const s = S.initialState()
  S.setActivePeer(s, 'lan-1', 'lan')
  assert.equal(s.active, 'lan-1')
  assert.equal(s.activeSource, 'lan')
})

test('initialState 的 M5 切片齐备', () => {
  const s = S.initialState()
  assert.deepEqual(s.lan, { devices: [], scanning: false })
  assert.deepEqual(s.pending, [])
  assert.equal(s.invite, null)
  assert.deepEqual(s.directs, [])
  assert.deepEqual(s.fx, {})
  assert.equal(s.activeSource, 'circle')
  assert.equal(s.onboardName, '')
})
