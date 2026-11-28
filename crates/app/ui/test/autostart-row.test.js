import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'

// 「开机自启」那一格的形状判据：它不许被入网状态挡住。
//
// 这一格是 M4g 桌面常驻的开关，而**常驻与入圈是两件事**：一台刚装好、还没入圈（或根本不想入圈）
// 的机器，恰恰是最需要「登录后自己起来」的那台。它原先写在 <template v-else>（已入网分支）里，
// 于是未入网那一屏开不了自启——要开自启得先创建一个圈子。
// 判静态而不只靠真机：缺陷的形状是「不在」而不是「不对」，肉眼门在未入网那一屏看不见它，
// 门也不会红——分支里少一行不报错、不红日志。
//
// M5l：入圈动作与设备设置分成了两张浮层——自启住在「设置」浮层里（齿轮入口与入圈状态无关）。
// 判据从「公共尾 + 退出圈子锚点」改成「落在设置浮层里、且该浮层从开头到这一行之间不出现 joined 分支」。
const SCENE = new URL('../src/Scene.vue', import.meta.url).pathname

test('开机自启那一行在设置浮层里：未入网那一屏也开得动', () => {
  const src = fs.readFileSync(SCENE, 'utf8')
  const row = src.indexOf('<span class="muted">开机自启</span>')
  assert.ok(row > -1, 'Scene.vue 里找不到「开机自启」那一行')

  // 守卫只有一个，而且是平台判据而不是入网判据：canAutostart = offersAutostart(platform)。
  const lineStart = src.lastIndexOf('<div', row)
  const line = src.slice(lineStart, src.indexOf('\n', row))
  assert.match(line, /v-if="canAutostart"/, '自启行没有挂在 canAutostart 的守卫上')

  // 唯一锚点定归属：自启行必须在设置浮层（v-if="settings"）里，且从浮层开头到这一行之间不许出现
  // joined 分支——否则未入网那一屏又开不了自启。锚点找不到就判红。
  const panel = src.indexOf('v-if="settings" class="overlay panel"')
  assert.ok(panel > -1, '锚点失效：找不到设置浮层，无法判自启行的归属')
  assert.ok(row > panel, '自启行不在设置浮层里——未入网那一屏开不了自启')
  assert.ok(
    !src.slice(panel, row).includes('state.circle.joined'),
    '自启行被 joined 分支挡住——未入网那一屏开不了自启',
  )

  // 设置浮层内的次序钉住：开关在前、产品信息在后（版本行永远压底，出问题时最后那一句是「这是哪一版」）。
  const about = src.indexOf('<span class="muted">版本</span>')
  assert.ok(about > -1, '锚点失效：找不到版本那一行')
  assert.ok(row < about, '自启行排到版本行之后了——设置浮层的次序变了')
})
