import test from 'node:test'
import assert from 'node:assert/strict'
import { makeHost } from '../src/host.js'

/// open 的选项必须**显式**写 false：`{}` 在 Tauri 侧同样是单选文件，但这条测试钉的是
/// 「前端传下去的选项长什么样」，将来有人加 `directory: true` 会立刻在这里失败。
test('pickPath：选中给绝对路径，取消给 null，不抛', async () => {
  const seen = []
  const h = makeHost({ openDialog: async (o) => { seen.push(o); return '/Users/me/Desktop/a.pdf' } })
  assert.equal(await h.pickPath(), '/Users/me/Desktop/a.pdf')
  assert.deepEqual(seen, [{ multiple: false, directory: false }])
  assert.equal(await makeHost({ openDialog: async () => null }).pickPath(), null)
  assert.equal(await makeHost({ openDialog: async () => '' }).pickPath(), null, '空串不是路径')
})

test('chooseDest：建议名交给 save 的 defaultPath，取消给 null', async () => {
  const seen = []
  const h = makeHost({ saveDialog: async (o) => { seen.push(o); return '/Users/me/Downloads/report.pdf' } })
  assert.equal(await h.chooseDest('report.pdf'), '/Users/me/Downloads/report.pdf')
  assert.deepEqual(seen, [{ defaultPath: 'report.pdf' }])
  assert.equal(await makeHost({ saveDialog: async () => null }).chooseDest('x'), null)
})

/// 归一化的价值全在这里：组件只面对 `{phase, paths}`，`over`/`leave` 没有 paths 也不会 undefined。
///
/// **fixture 形状必须按真包 rewrap 之后的形状造**（`@tauri-apps/api@2.12.2` 的
/// `onDragDropEvent`：`e({...t, payload:{type:'enter', paths:t.payload.paths, position: new PhysicalPosition(...)}})`），
/// 也就是 `type`/`paths` 都挂在 `ev.payload`，**不在 `ev` 顶层**。
/// 上一版 fixture 把它们放在了顶层，于是 host.js 跟着按顶层读、测试全绿而真机全崩（F-1：遮罩不亮、松手不发送）。
/// 这条纪律：替身必须按消费方实际收到的形状造，不是按生产方 emit 的形状造。
test('onDrop：四类 DragDropEvent 归一（真包 rewrap 之后的 payload 形状），卸载函数原样透出', async () => {
  const got = []
  let cb = null
  const h = makeHost({ onDragDrop: async (fn) => { cb = fn; return () => 'unlistened' } })
  const unlisten = await h.onDrop((e) => got.push(e))
  assert.equal(typeof unlisten, 'function', 'Composer 的 onBeforeUnmount 要用它')
  cb({ event: 'tauri://drag-enter', id: 1, payload: { type: 'enter', paths: ['/a.bin'], position: { x: 1, y: 2 } } })
  cb({ event: 'tauri://drag-over',  id: 2, payload: { type: 'over',  position: { x: 3, y: 4 } } })
  cb({ event: 'tauri://drag-drop',  id: 3, payload: { type: 'drop',  paths: ['/a.bin', '/b.bin'], position: { x: 5, y: 6 } } })
  cb({ event: 'tauri://drag-leave', id: 4, payload: { type: 'leave' } })
  assert.deepEqual(got, [
    { phase: 'enter', paths: ['/a.bin'] },
    { phase: 'over', paths: [] },
    { phase: 'drop', paths: ['/a.bin', '/b.bin'] },
    { phase: 'leave', paths: [] },
  ])
})

test('事件残缺时不炸：payload 缺失/paths 非数组给空数组，认不出的 type 按 leave 收', async () => {
  const got = []
  let cb = null
  await makeHost({ onDragDrop: async (fn) => { cb = fn; return () => {} } }).onDrop((e) => got.push(e))
  cb({ payload: { type: 'drop' } })
  cb({ payload: { type: 'drop', paths: 'not-an-array' } })
  cb({}) // 没有 payload
  cb({ payload: {} }) // payload 里没 type
  cb(null)
  assert.deepEqual(got, [
    { phase: 'drop', paths: [] },
    { phase: 'drop', paths: [] },
    { phase: 'leave', paths: [] },
    { phase: 'leave', paths: [] },
    { phase: 'leave', paths: [] },
  ])
})

/// F-1 的回归钉：把 `type` 放回 ev 顶层（旧 fixture 的形状）必须按 leave 收，
/// 而不是按 enter/over/drop 收——否则 host.js 又被改回顶层读取时这条不会红。
test('F-1 回归：顶层 type 不算数，只有 payload.type 才算 phase', async () => {
  const got = []
  let cb = null
  await makeHost({ onDragDrop: async (fn) => { cb = fn; return () => {} } }).onDrop((e) => got.push(e))
  cb({ type: 'enter', paths: ['/a.bin'], position: { x: 1, y: 2 } })
  cb({ type: 'drop',  paths: ['/a.bin'], position: { x: 1, y: 2 } })
  assert.deepEqual(got, [
    { phase: 'leave', paths: [] },
    { phase: 'leave', paths: [] },
  ])
})

/// M4-3：删除前弹一次系统确认。confirmDialog 注入时把消息透下去、回 boolean；
/// 没注入时默认 true（测试环境不弹窗也允许删除——删了就删了，后端是唯一真相）。
test('confirm：消息透传给 confirmDialog，返回 boolean', async () => {
  const seen = []
  const h = makeHost({ confirmDialog: async (msg) => { seen.push(msg); return true } })
  assert.equal(await h.confirm('删除这条消息？'), true)
  assert.deepEqual(seen, ['删除这条消息？'])
  assert.equal(await makeHost({ confirmDialog: async () => false }).confirm('x'), false)
  assert.equal(await makeHost({}).confirm('x'), true, '没注入 confirmDialog 时默认放行')
})

// M3b 登记项 4：真机上 AlertDialog 的正文是中文、按钮渲染成英文 `Ok` / `Cancel`
// （`u48`/`u49` 截图；文案来自 tauri-plugin-dialog 未传 okLabel/cancelLabel 时的系统默认）。
// 于是按钮必须由调用方给中文，缺省「确定/取消」——不赌设备系统语言。
test('confirm：按钮中文文案随 options 下传，缺省是「确定/取消」', async () => {
  const seen = []
  const h = makeHost({ confirmDialog: async (msg, opts) => { seen.push([msg, opts]); return true } })
  assert.equal(await h.confirm('确定退出圈子？', '退出', '取消'), true)
  assert.deepEqual(seen[0], ['确定退出圈子？', { okLabel: '退出', cancelLabel: '取消' }])
  await h.confirm('删除这条消息？')
  assert.deepEqual(seen[1], ['删除这条消息？', { okLabel: '确定', cancelLabel: '取消' }], '不传就是确定/取消，绝不漏给系统默认')
})
