import test from 'node:test'
import assert from 'node:assert/strict'
import { makeHost } from '../src/host.js'

/// M4f：附件改多选。两条纪律钉在这里——
/// ① `multiple: true` 必须**显式**下传：Android 侧 `DialogPlugin.kt:80` 把它直接喂给
///    `Intent.EXTRA_ALLOW_MULTIPLE`，不传就是单选，前端这里没有第二次机会。
/// ② 返回值形状按平台分叉：`plugin-dialog` 的 `open` 在 multiple 时回 `OpenResponse::Files`
///    （数组），但兜住单串是因为这条命令的回包形状由 Rust 的 enum 决定、不由本文件决定——
///    认不出的形状一律当「没选」，绝不把 `undefined` 喂给 sendFile。
test('pickPaths：多选回数组、单选形状兜成一条、取消回空串数组', async () => {
  const seen = []
  const h = makeHost({ openDialog: async (o) => { seen.push(o); return ['/a.pdf', '/b.pdf'] } })
  assert.deepEqual(await h.pickPaths(), ['/a.pdf', '/b.pdf'])
  assert.deepEqual(seen, [{ multiple: true, directory: false }])
  assert.deepEqual(await makeHost({ openDialog: async () => '/a.pdf' }).pickPaths(), ['/a.pdf'], '单串兜成一条')
  assert.deepEqual(await makeHost({ openDialog: async () => null }).pickPaths(), [])
  assert.deepEqual(await makeHost({ openDialog: async () => [] }).pickPaths(), [])
  assert.deepEqual(
    await makeHost({ openDialog: async () => ['/a.pdf', '', 7, null] }).pickPaths(),
    ['/a.pdf'],
    '空串与非串不是路径',
  )
})

/// M4f 收尾抓到的一条：取消面板在**两个平台上是两种形状**。桌面（rfd）回 `null`，
/// Android 的 `DialogPlugin.kt:98` 走的是 `invoke.reject("File picker cancelled")`——
/// 那是 reject，不是 null。本文件是「形状随平台、前端不猜」那条纪律的唯一归一化点，
/// 所以这一支必须在这里被收成「没选」，而不是变成一个没人接的 rejection。
test('pickPaths：Android 取消是 reject("File picker cancelled")，也归一成空数组', async () => {
  const h = makeHost({ openDialog: async () => { throw new Error('File picker cancelled') } })
  assert.deepEqual(await h.pickPaths(), [])
})

test('chooseDest：建议名交给 save 的 defaultPath，取消给 null', async () => {
  const seen = []
  const h = makeHost({ saveDialog: async (o) => { seen.push(o); return '/Users/me/Downloads/report.pdf' } })
  assert.equal(await h.chooseDest('report.pdf'), '/Users/me/Downloads/report.pdf')
  assert.deepEqual(seen, [{ defaultPath: 'report.pdf' }])
  assert.equal(await makeHost({ saveDialog: async () => null }).chooseDest('x'), null)
})

/// 同一支缺陷的另一半：Android 的 `saveFileDialogResult`（`DialogPlugin.kt:237`）取消时走的也是
/// `invoke.reject("File picker cancelled")`，而 `Conversation.vue:58 saveAs` 同样没有 try/catch——
/// 于是「另存」在手机上点取消也会甩出一个没人接的 rejection。归一化点只有一个，两支一起收。
test('chooseDest：Android 取消是 reject，也归一成 null', async () => {
  const h = makeHost({ saveDialog: async () => { throw new Error('File picker cancelled') } })
  assert.equal(await h.chooseDest('report.pdf'), null)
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

// M5e：匹配码 / 虚 IP / 文本气泡共用的剪贴板出口。三条纪律钉在这里——
// ① 空串不发：调用点都在按钮上，点了「成熟文案」不该发生，但也绝不把空串写进系统剪贴板；
// ② 有注入走注入：组件不直接碰 navigator，node --test 里能验成功/失败两条路径；
// ③ 失败吞成 false：权限拒绝 / 非安全上下文是设备差异，由调用方决定说哪句人话，不在这里抛。
test('copyText：空串直接 false，不碰写入口', async () => {
  const seen = []
  const h = makeHost({ writeClipboard: async (s) => { seen.push(s) } })
  assert.equal(await h.copyText(''), false)
  assert.equal(await h.copyText(null), false)
  assert.deepEqual(seen, [])
})

test('copyText：注入成功回 true；抛错回 false，不把 rejection 漏给按钮', async () => {
  const seen = []
  const ok = makeHost({ writeClipboard: async (s) => { seen.push(s) } })
  assert.equal(await ok.copyText('482913'), true)
  assert.deepEqual(seen, ['482913'])
  const bad = makeHost({ writeClipboard: async () => { throw new Error('denied') } })
  assert.equal(await bad.copyText('482913'), false)
})

test('copyText：没有注入、环境也没有 navigator.clipboard 时回 false（不抛）', async () => {
  assert.equal(await makeHost({}).copyText('x'), false)
})
