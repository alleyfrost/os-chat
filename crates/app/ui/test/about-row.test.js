import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'

// 「关于那一格」的形状判据：它不许被入网状态挡住。
//
// 为什么静态判而不只靠真机：这一格唯一的用途是在出问题时答「这台设备是哪一版」，
// 而未入网那一屏与 circle_status 读失败那一屏**正是**出问题的那两屏。分支里少一行不会报错、
// 不会红日志，只会在最需要它的时候什么都不显示——这类缺陷肉眼门抓不住（它是「不在」而非「不对」）。
//
// M5l：入圈动作（创建/加入/扫码/退圈）与设备设置分成了两张浮层——版本这一行住在「设置」浮层里，
// 齿轮入口与入圈状态无关（未入网也点得开）。判据因此从「公共尾 + 退出圈子锚点」改成
// 「落在设置浮层里、且该浮层从开头到这一行之间不出现 joined 分支」：只要这一行不被入网状态挡住，它就还在。
const SCENE = new URL('../src/Scene.vue', import.meta.url).pathname

test('版本那一行在设置浮层里：未入网那一屏也看得见', () => {
  const src = fs.readFileSync(SCENE, 'utf8')
  const row = src.indexOf('<span class="muted">版本</span>')
  assert.ok(row > -1, 'Scene.vue 里找不到「版本」那一行')
  // 整行只许有一个守卫：读不到就不占一格，界面上不出现空着的版本号。
  const lineStart = src.lastIndexOf('<div', row)
  const line = src.slice(lineStart, src.indexOf('\n', row))
  assert.match(line, /v-if="state\.appVersion"/, '版本行没有挂在 state.appVersion 的守卫上')

  // 唯一锚点定归属：设置浮层（v-if="settings"）与圈子面板（v-if="circlePanel"）是两张不同的浮层，
  // 版本行必须在设置那张里；找不到设置浮层就判红——那说明弹层结构变了，这条判据已经判不了东西。
  const panel = src.indexOf('v-if="settings" class="overlay panel"')
  assert.ok(panel > -1, '锚点失效：找不到设置浮层，无法判版本行的归属')
  assert.ok(row > panel, '版本行不在设置浮层里——未入网那一屏读不到自己的版本号')
  assert.ok(
    !src.slice(panel, row).includes('state.circle.joined'),
    '版本行被 joined 分支挡住——未入网那一屏读不到自己的版本号',
  )
})
