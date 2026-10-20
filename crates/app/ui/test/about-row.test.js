import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'

// 「关于那一格」的形状判据：它不许被任何一张状态分支挡住。
//
// 为什么静态判而不只靠真机：这一格唯一的用途是在出问题时答「这台设备是哪一版」，
// 而未入网那一屏与 circle_status 读失败那一屏**正是**出问题的那两屏。分支里少一行不会报错、
// 不会红日志，只会在最需要它的时候什么都不显示——这类缺陷肉眼门抓不住（它是「不在」而非「不对」）。
const SCENE = new URL('../src/Scene.vue', import.meta.url).pathname

test('版本那一行在设置浮层的公共尾：未入网那一屏也看得见', () => {
  const src = fs.readFileSync(SCENE, 'utf8')
  const row = src.indexOf('<span class="muted">版本</span>')
  assert.ok(row > -1, 'Scene.vue 里找不到「版本」那一行')
  // 整行只许有一个守卫：读不到就不占一格，界面上不出现空着的版本号。
  const lineStart = src.lastIndexOf('<div', row)
  const line = src.slice(lineStart, src.indexOf('\n', row))
  assert.match(line, /v-if="state\.appVersion"/, '版本行没有挂在 state.appVersion 的守卫上')

  // 两个唯一锚点定「公共尾」：`退出圈子` 是 joined 分支的最后一个元素，它必须在版本行**之前**，
  // 才证明这一行排在 </template> 之外，而不是落在某一张分支里；`errorCopy` 是浮层的收口，
  // 版本行必须在它之前。锚点找不到就判红——那说明弹层结构变了，这条判据已经判不了东西。
  const leave = src.indexOf('<button class="act leave"')
  assert.ok(leave > -1, '锚点失效：找不到「退出圈子」那一行，无法判版本行的归属分支')
  assert.ok(row > leave, '版本行还在 joined 分支里面——未入网那一屏读不到自己的版本号')
  const status = src.indexOf('<p v-if="state.circle.errorCopy"')
  assert.ok(status > -1, '锚点失效：找不到 errorCopy 那行状态文案')
  assert.ok(row < status, '版本行掉到状态文案之后了，弹层尾部结构变了')
})
