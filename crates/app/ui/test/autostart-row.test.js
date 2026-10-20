import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'

// 「开机自启」那一格的形状判据：它不许被入网状态的那张分支挡住。
//
// 这一格是 M4g 桌面常驻的开关，而**常驻与入圈是两件事**：一台刚装好、还没入圈（或根本不想入圈）
// 的机器，恰恰是最需要「登录后自己起来」的那台。它原先写在 <template v-else>（已入网分支）里，
// 于是未入网那一屏开不了自启——要开自启得先创建一个圈子。
// 判静态而不只靠真机：缺陷的形状是「不在」而不是「不对」，肉眼门在未入网那一屏看不见它，
// 门也不会红——分支里少一行不报错、不红日志。
const SCENE = new URL('../src/Scene.vue', import.meta.url).pathname

test('开机自启那一行在设置浮层的公共尾：未入网那一屏也开得动', () => {
  const src = fs.readFileSync(SCENE, 'utf8')
  const row = src.indexOf('<span class="muted">开机自启</span>')
  assert.ok(row > -1, 'Scene.vue 里找不到「开机自启」那一行')

  // 守卫只有一个，而且是平台判据而不是入网判据：canAutostart = offersAutostart(platform)。
  const lineStart = src.lastIndexOf('<div', row)
  const line = src.slice(lineStart, src.indexOf('\n', row))
  assert.match(line, /v-if="canAutostart"/, '自启行没有挂在 canAutostart 的守卫上')

  // 与版本行同一批锚点定「公共尾」：`退出圈子` 是 joined 分支的最后一个元素，它必须在自启行之前；
  // `errorCopy` 是浮层的收口，自启行在它之前。锚点找不到就判红——弹层结构变了，这条判据已经判不了东西。
  const leave = src.indexOf('<button class="act leave"')
  assert.ok(leave > -1, '锚点失效：找不到「退出圈子」那一行，无法判自启行的归属分支')
  assert.ok(row > leave, '自启行还在 joined 分支里面——未入网那一屏开不了自启')
  const status = src.indexOf('<p v-if="state.circle.errorCopy"')
  assert.ok(status > -1, '锚点失效：找不到 errorCopy 那行状态文案')
  assert.ok(row < status, '自启行掉到状态文案之后了，弹层尾部结构变了')

  // 公共尾内的次序钉住：开关在前、产品信息在后（版本行永远压底，出问题时最后那一句是「这是哪一版」）。
  const about = src.indexOf('<span class="muted">版本</span>')
  assert.ok(about > -1, '锚点失效：找不到版本那一行')
  assert.ok(row < about, '自启行排到版本行之后了——公共尾的次序变了')
})
