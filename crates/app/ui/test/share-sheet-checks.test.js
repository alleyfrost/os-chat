import test from 'node:test'
import assert from 'node:assert/strict'
import { judgeShareSheet } from '../../../../scripts/m3/share_sheet_checks.mjs'

const SHEET = '.share-sheet{position:fixed;left:50%;width:min(520px, calc(100vw - 24px));max-width:calc(100vw - 24px)}'
const TARGETS = '.share-targets{display:flex;flex-wrap:wrap;gap:8px;max-height:32vh;overflow-y:auto;overscroll-behavior:none}'
const CHIP = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}'
const ok = [{ name: 'glass.css', text: [SHEET, TARGETS, CHIP].join('\n') }]
const judge = (css) => judgeShareSheet({ schema: 1, css })

test('合规样张全绿', () => {
  const r = judge(ok)
  assert.deepEqual(r.fails, [], r.fails.join('\n'))
  assert.equal(r.passes.length >= 3, true)
})

test('空 css 列表 = 判不了，必须是红（一条 CSS 都没交进来不许当绿）', () => {
  const r = judge([])
  assert.equal(r.fails.length >= 1, true, JSON.stringify(r))
  assert.match(r.fails.join('\n'), /判不了/)
})

test('没有 .share-sheet 块 = 判不了，必须是红', () => {
  const r = judge([{ name: 'glass.css', text: '.other{color:red}' }])
  assert.equal(r.fails.length >= 1, true, JSON.stringify(r))
})

test('.share-targets 缺 max-height 要红', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{display:flex;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('max-height: none 要红——值也得有界，不是只判在场', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:none;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('可滚那一轴没钉 overscroll 要红（与窄屏门逐轴口径同一）', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:32vh;overflow-y:auto}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /overscroll/)
})

test('chip 少了 text-overflow 要红（长 displayName 撑破盒子那条洞）', () => {
  const bad = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;white-space:nowrap}'
  const r = judge([{ name: 'g.css', text: SHEET + '\n' + TARGETS + '\n' + bad }])
  assert.match(r.fails.join('\n'), /text-overflow/)
})

test('.share-sheet 只写死 width、没有 viewport 上界要红', () => {
  const bad = '.share-sheet{position:fixed;width:520px}'
  const r = judge([{ name: 'g.css', text: bad + '\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-width/)
})

test('读数不是 v1 = 判不了，必须是红（哪怕 CSS 全合规）', () => {
  const r = judgeShareSheet({ schema: 2, css: ok })
  assert.equal(r.passes.length, 0, JSON.stringify(r.passes))
  assert.match(r.fails.join('\n'), /读数格式不是 v1/)
})

test('css 条目缺 text = 判不了，必须是红（不是当成没有 CSS 而放行）', () => {
  const r = judgeShareSheet({ schema: 1, css: [{ name: 'glass.css' }] })
  assert.equal(r.passes.length, 0, JSON.stringify(r.passes))
  assert.match(r.fails.join('\n'), /缺 name 或 text/)
})
