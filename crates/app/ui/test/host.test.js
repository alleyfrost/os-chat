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
test('onDrop：四类 DragDropEvent 归一，卸载函数原样透出', async () => {
  const got = []
  let cb = null
  const h = makeHost({ onDragDrop: async (fn) => { cb = fn; return () => 'unlistened' } })
  const unlisten = await h.onDrop((e) => got.push(e))
  assert.equal(typeof unlisten, 'function', 'Composer 的 onBeforeUnmount 要用它')
  cb({ type: 'enter', paths: ['/a.bin'], position: { x: 1, y: 2 } })
  cb({ type: 'over', position: { x: 3, y: 4 } })
  cb({ type: 'drop', paths: ['/a.bin', '/b.bin'], position: { x: 5, y: 6 } })
  cb({ type: 'leave' })
  assert.deepEqual(got, [
    { phase: 'enter', paths: ['/a.bin'] },
    { phase: 'over', paths: [] },
    { phase: 'drop', paths: ['/a.bin', '/b.bin'] },
    { phase: 'leave', paths: [] },
  ])
})

test('事件残缺时不炸：paths 缺失或非数组给空数组，认不出的 type 按 leave 收', async () => {
  const got = []
  let cb = null
  await makeHost({ onDragDrop: async (fn) => { cb = fn; return () => {} } }).onDrop((e) => got.push(e))
  cb({ type: 'drop' })
  cb({ type: 'drop', paths: 'not-an-array' })
  cb({})
  cb(null)
  assert.deepEqual(got, [
    { phase: 'drop', paths: [] },
    { phase: 'drop', paths: [] },
    { phase: 'leave', paths: [] },
    { phase: 'leave', paths: [] },
  ])
})
