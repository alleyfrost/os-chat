import test from 'node:test'
import assert from 'node:assert/strict'
import { initialState, lanToCircle } from '../src/state.js'

// M5l：跨平面合并按「设备唯一码」做主键（uid 相等才并）；缺 uid 回退 chost。
// 四条不变量：同机必并、异机绝不并（即便同名）、局域网侧无 uid 回退、uid 与谁都不同则不并。

function withPeersLan(peers, devices) {
  const s = initialState()
  s.peers = peers
  s.lan = { devices, scanning: false }
  return s
}

test('uid 相同（名字不同）→ 并成一具', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'Mac', deviceUid: 'uid-X' }],
    [{ hostname: 'lan-1', displayName: '别的名字', deviceUid: 'uid-X', circleHost: null }],
  )
  assert.equal(lanToCircle(s).get('lan-1'), 'dev-1')
})

test('名字相同但 uid 不同 → 绝不并', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'Mac', deviceUid: 'uid-X' }],
    [{ hostname: 'lan-1', displayName: 'Mac', deviceUid: 'uid-Y', circleHost: null }],
  )
  assert.equal(lanToCircle(s).has('lan-1'), false)
})

test('局域网无 uid、但 chost 命中 → 回退并', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'Mac', deviceUid: '' }],
    [{ hostname: 'lan-1', displayName: 'Mac', deviceUid: null, circleHost: 'dev-1' }],
  )
  assert.equal(lanToCircle(s).get('lan-1'), 'dev-1')
})

test('uid 与任何 peer 都不同 → 不并（即使 chost 命中也不并）', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'A', deviceUid: 'uid-X' }],
    [{ hostname: 'lan-1', displayName: 'B', deviceUid: 'uid-Z', circleHost: 'dev-1' }],
  )
  assert.equal(lanToCircle(s).has('lan-1'), false)
})
