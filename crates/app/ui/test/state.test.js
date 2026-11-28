import test from 'node:test'
import assert from 'node:assert/strict'
import {
  ALL, initialState, applyCircle, applyPeers, setInbox, upsertInbox, removeInbox,
  setOutbox, upsertOutbox, applyOutEvent, progressOf, peerUnread, unreadTotal,
  applyRecovered, dismissBanner, needsUpgrade, setActive, setNotice, timeline, composerHint,
  normalizeShare, setShare, clearShare, shareSummary, SHARE_NEED_CIRCLE, SHARE_TARGET_GONE,
  orbitDriftSeconds, drawerTitleWithRtt, rttSubtitle, cycleIndex, nodePopover, escapeTarget,
  popoverVisible, shouldSendOnEnter, setKicked, removePeer, applyKicked, topBanner, floatBox,
  offersAutostart, offersShareIntake, markPeerRead,
} from '../src/state.js'
import { CIRCLE, PEER, IN, OUT, EV } from './fixtures.js'

test('initialState：未入网设备的第一帧不欠任何字段', () => {
  const s = initialState()
  assert.equal(s.booted, false)
  assert.equal(s.notice, null)
  assert.equal(s.banner, false)
  assert.equal(s.active, null, 'M5：径向场景就是「全部」视图，起态不造伪会话——null 即面板关着')
  assert.equal(s.circle.joined, false)
  assert.equal(s.circle.networkName, '')
  assert.deepEqual([s.peers, s.inbox, s.outbox], [[], [], []])
})

test('initialState.circle 带 lanError 位（F-4：局域网降级人话的落点，起态 null）', () => {
  const s = initialState()
  assert.ok('lanError' in s.circle, 'circle 切片必须有 lanError 键——CircleDto 出界字段的前端对手')
  assert.equal(s.circle.lanError, null)
})

test('applyCircle 合并 lanError：有则显人话，缺省 null 覆盖回正常（F-4）', () => {
  const s = initialState()
  applyCircle(s, CIRCLE({ lanError: '局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试' }))
  assert.equal(s.circle.lanError, '局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试')
  applyCircle(s, CIRCLE({ lanError: null }))
  assert.equal(s.circle.lanError, null, '降级恢复后事件覆盖回 null——一处口径随 circle_status 走')
})

test('applyCircle 合并 saveMode：media/dialog/null 三态原样进状态（M3c §5.1）', () => {
  const s = initialState()
  assert.equal(s.circle.saveMode, null, '初始态没有出口（Rust 还没推）')
  applyCircle(s, CIRCLE({ saveMode: 'media' }))
  assert.equal(s.circle.saveMode, 'media')
  applyCircle(s, CIRCLE({ saveMode: 'dialog' }))
  assert.equal(s.circle.saveMode, 'dialog', '重推要把出口形态换掉，不是取或')
  applyCircle(s, CIRCLE({ saveMode: null }))
  assert.equal(s.circle.saveMode, null, '未知平台两个出口都收掉')
})

test('applyPeers 全量替换且不重排（排序是 Rust 侧唯一职责）', () => {
  const s = initialState()
  const page = [PEER('dev-9', { online: true }), PEER('dev-2', { online: false })]
  applyPeers(s, page)
  assert.deepEqual(s.peers.map((p) => p.hostname), ['dev-9', 'dev-2'])
  applyPeers(s, [PEER('dev-3')])
  assert.deepEqual(s.peers.map((p) => p.hostname), ['dev-3'], '快照不留旧成员：离线设备由在线点表达，不由残留表达')
})

test('upsertInbox 按 receivedAt 升序插入，同 id 就地覆盖不重复', () => {
  const s = initialState()
  assert.equal(upsertInbox(s, IN('b', 'dev-2', 300)), true)
  upsertInbox(s, IN('a', 'dev-2', 100))
  upsertInbox(s, IN('c', 'dev-3', 200))
  assert.deepEqual(s.inbox.map((r) => r.id), ['a', 'c', 'b'])
  assert.equal(upsertInbox(s, IN('b', 'dev-2', 300, { read: true })), false)
  assert.equal(s.inbox.length, 3)
  assert.equal(s.inbox[2].read, true, 'mark_read 的回包要能就地更新，而不是再冒一条气泡')
  removeInbox(s, 'c')
  assert.deepEqual(s.inbox.map((r) => r.id), ['a', 'b'])
})

test('setInbox 与先到事件竞态时既不抹条目也不造重复', () => {
  const s = initialState()
  upsertInbox(s, IN('z', 'dev-3', 900)) // 事件先到
  setInbox(s, [IN('a', 'dev-2', 100), IN('b', 'dev-2', 200)]) // 在途的旧页此刻才回
  assert.deepEqual(s.inbox.map((r) => r.id), ['a', 'b', 'z'])
  setInbox(s, [IN('a', 'dev-2', 100), IN('b', 'dev-2', 200), IN('z', 'dev-3', 900)])
  assert.equal(s.inbox.length, 3, '页里补上同一条之后不许变两份')
})

// M4l：进入会话改「一次 IPC 翻掉整台设备的未读」，本地翻转也要同一条规则——
// 返回值是真被翻掉的条数，0 意味着没有事可做（调用方据此不必再动别的视图）。
test('markPeerRead 只翻该设备的未读行，幂等且不动别人的行', () => {
  const s = initialState()
  upsertInbox(s, IN('a', 'dev-2', 100))
  upsertInbox(s, IN('b', 'dev-2', 200, { read: true }))
  upsertInbox(s, IN('c', 'dev-3', 300))
  assert.equal(markPeerRead(s, 'dev-2'), 1, '已读的那条不计入翻写数')
  assert.equal(s.inbox[0].read, true)
  assert.equal(s.inbox[2].read, false, '别的设备的行不受影响')
  assert.equal(markPeerRead(s, 'dev-2'), 0, '幂等：第二次没有未读可翻')
  assert.equal(markPeerRead(s, 'nobody'), 0, '没有这台设备不是错误')
  // 角标不是这条函数的职责：它的权威是服务端快照（命令补发 EV_PEERS 后由 applyPeers 收敛）。
  // 这里翻过一行后 peers.unread 仍是 2，若有人改成前端自造 0，这一行会红——那是「角标先掉、
  // 服务端快照后到又弹回去」的抖动来源。
  applyPeers(s, [PEER('dev-2', { unread: 2 })])
  markPeerRead(s, 'dev-2')
  assert.equal(peerUnread(s, 'dev-2'), 2, '本地翻转不改写 peers 快照')
})

test('applyOutEvent 只合并已有卡片，绝不凭空造行（裁决 J）', () => {
  const s = initialState()
  assert.equal(applyOutEvent(s, EV('x', 'dev-9')), false)
  assert.deepEqual(s.outbox, [])
  upsertOutbox(s, [OUT('b1', 'dev-2')])
  assert.equal(applyOutEvent(s, EV('b1', 'dev-2', { state: 'sending', sent: 40 })), true)
  assert.equal(s.outbox[0].state, 'sending')
  assert.equal(s.outbox[0].sent, 40)
  assert.equal(s.outbox[0].totalSize, 100, '进度事件不许把列表带来的分母抹掉')
})

test('queued 事件抹掉百分比：重排队或重启后不许留陈旧进度', () => {
  const s = initialState()
  upsertOutbox(s, [OUT('b1', 'dev-2')])
  applyOutEvent(s, EV('b1', 'dev-2', { state: 'sending', sent: 80 }))
  assert.equal(progressOf(s.outbox[0]), 0.8)
  applyOutEvent(s, EV('b1', 'dev-2', { state: 'queued', sent: null, attempts: 2, errorToken: 'no-overlay-route', errorCopy: '网络还没通，稍后会自动重试' }))
  assert.equal(s.outbox[0].sent, null)
  assert.equal(progressOf(s.outbox[0]), null)
  assert.equal(s.outbox[0].attempts, 2)
  assert.equal(s.outbox[0].errorCopy, '网络还没通，稍后会自动重试', '排队中也要带上人话：三态里的「自动重试」不是沉默')
})

test('progressOf：只有分母与分子都在时才画进度，且封顶 1', () => {
  assert.equal(progressOf({ totalSize: 0, sent: null }), null)
  assert.equal(progressOf({ totalSize: 100, sent: null }), null)
  assert.equal(progressOf({ totalSize: 100, sent: 0 }), 0, '0 是「刚开始」，不是「没有进度可报」')
  assert.equal(progressOf({ totalSize: 100, sent: 25 }), 0.25)
  assert.equal(progressOf({ totalSize: 100, sent: 120 }), 1, '对端 Resume 给的 offset 可能超过本地 total：封顶，不画 120%')
})

test('sentAt 只在 delivered 事件合并进来，后续事件不许抹掉它（F-2 回归）', () => {
  const s = initialState()
  upsertOutbox(s, [OUT('b1', 'dev-2')])
  applyOutEvent(s, EV('b1', 'dev-2', { state: 'sending', sent: 80 }))
  assert.equal(s.outbox[0].sentAt, null, 'sending 事件不带送达时刻')
  applyOutEvent(s, EV('b1', 'dev-2', { state: 'delivered', sent: 100, sentAt: 1791771525000 }))
  assert.equal(s.outbox[0].sentAt, 1791771525000, 'delivered 的 sentAt 必须落进行')
  applyOutEvent(s, EV('b1', 'dev-2', { state: 'queued', sent: null }))
  assert.equal(s.outbox[0].sentAt, 1791771525000, 'null 的 sentAt 是「没有新时刻」，不是「抹掉旧的」')
})

test('setOutbox 保留同键进度，新键从零开始', () => {
  const s = initialState()
  upsertOutbox(s, [OUT('b1', 'dev-2')])
  applyOutEvent(s, EV('b1', 'dev-2', { sent: 60 }))
  setOutbox(s, [OUT('b1', 'dev-2', { state: 'sending' }), OUT('b2', 'dev-3')])
  assert.equal(s.outbox[0].sent, 60)
  assert.equal(s.outbox[0].state, 'sending')
  assert.equal(s.outbox[1].sent, null)
})

test('timeline：收件升序，未送达的发件项排在最后，peer 过滤只认 hostname', () => {
  const s = initialState()
  setInbox(s, [IN('i2', 'dev-2', 200), IN('i1', 'dev-2', 100), IN('i3', 'dev-3', 300)])
  setOutbox(s, [
    OUT('o1', 'dev-2', { state: 'delivered', sentAt: 150 }),
    OUT('o2', 'dev-2'),
    OUT('o3', 'dev-3', { state: 'delivered', sentAt: 400 }),
  ])
  assert.deepEqual(
    timeline(s, 'dev-2').map((x) => x.key),
    ['in:i1', 'out:o1:dev-2', 'in:i2', 'out:o2:dev-2'],
    '没有 sentAt 的行排在最后：会话流是聊天记录，不是队列面板',
  )
  assert.deepEqual(timeline(s, ALL).map((x) => x.key), [
    'in:i1', 'out:o1:dev-2', 'in:i2', 'in:i3', 'out:o3:dev-3', 'out:o2:dev-2',
  ], '已送达的发件项按 sentAt 插进历史，只有「还在队列里」的排到最后')
  assert.deepEqual(timeline(s, 'dev-3').map((x) => x.dir), ['in', 'out'])
  assert.equal(timeline(s, 'no-such-host').length, 0)
})

test('角标只有一个源：peers 快照里的 unread', () => {
  const s = initialState()
  applyPeers(s, [PEER('dev-2', { unread: 3 }), PEER('dev-3', { unread: 1 })])
  assert.equal(peerUnread(s, 'dev-2'), 3)
  assert.equal(peerUnread(s, 'dev-9'), 0, '不在名单上的设备没有角标，也不许报错')
  assert.equal(unreadTotal(s), 4)
})

test('恢复事实取或：事件与 circle_status 字段谁先到都算（裁决 C）', () => {
  const a = initialState()
  applyRecovered(a)
  applyCircle(a, CIRCLE({ recovered: false }))
  assert.equal(a.banner, true, '事件先到的那份真相不许被后到的字段抹掉')
  assert.equal(dismissBanner(a), undefined)
  assert.equal(a.banner, false)
  const b = initialState()
  applyCircle(b, CIRCLE({ recovered: true }))
  assert.equal(b.banner, true, '事件丢了的场合还有字段兜底')
  const c = initialState()
  applyCircle(c, CIRCLE({ joined: false, ready: false, currentCode: null, errorCopy: '网络还没通，稍后会自动重试' }))
  assert.equal(c.circle.joined, false)
  assert.equal(c.circle.errorCopy, '网络还没通，稍后会自动重试')
  assert.equal(c.banner, false)
})

test('needsUpgrade：未知 kind 的条目显示原文摘要，不隐藏不报错', () => {
  assert.equal(needsUpgrade(IN('a', 'dev-2', 1, { kind: 'unknown', raw: '{"kind":"video"}' })), true)
  assert.equal(needsUpgrade(IN('b', 'dev-2', 1)), false)
  assert.equal(needsUpgrade(OUT('c', 'dev-2', { raw: 'not json' })), true)
})

test('setActive 与 setNotice 是最小的两个 setter', () => {
  const s = initialState()
  setActive(s, 'dev-2')
  assert.equal(s.active, 'dev-2')
  setActive(s, ALL)
  assert.equal(s.active, ALL)
  setNotice(s, '要发的内容是空的')
  assert.equal(s.notice, '要发的内容是空的')
  setNotice(s, null)
  assert.equal(s.notice, null)
})

test('composerHint：桌面圈子就绪给键盘+拖拽那句（现状钉测，窄屏改动不许动它）', () => {
  assert.equal(
    composerHint({ isLan: false, linkReady: true, circleReady: true, platform: 'macos' }),
    '⌘/Ctrl + Enter 发送，文件可直接拖进窗口',
  )
})

test('composerHint：Android 圈子就绪换成移动端那句——触屏上既没有 ⌘/Ctrl 也没有拖进窗口（spec §6 第 8 项同族）', () => {
  assert.equal(
    composerHint({ isLan: false, linkReady: true, circleReady: true, platform: 'android' }),
    '输入后点发送',
  )
})

test('composerHint：局域网两态与未入圈三句都不分平台——搬进纯函数后语义一字不变', () => {
  for (const platform of ['macos', 'android']) {
    assert.equal(
      composerHint({ isLan: true, linkReady: true, circleReady: false, platform }),
      '局域网直连：对方需要确认',
      platform,
    )
    assert.equal(
      composerHint({ isLan: true, linkReady: false, circleReady: true, platform }),
      '对方不在局域网里',
      platform,
    )
    assert.equal(
      composerHint({ isLan: false, linkReady: false, circleReady: false, platform }),
      '还没连上圈子',
      platform,
    )
  }
})

test('initialState 带 share: null（M3c §3：分享意图的暂存位）', () => {
  assert.equal(initialState().share, null)
})

test('normalizeShare 只认 Kotlin 那一格形状，其余一律 null', () => {
  assert.equal(normalizeShare(null), null)
  assert.equal(normalizeShare(undefined), null)
  assert.equal(normalizeShare('text'), null, '载荷必须是对象')
  assert.equal(normalizeShare({}), null, '既无文本又无文件 = 没有意图')
  assert.equal(normalizeShare({ text: null, files: [] }), null, 'Kotlin 的 JSONObject.NULL 与空数组')
  assert.equal(normalizeShare({ text: '', files: [] }), null, '空串不算内容')
  assert.deepEqual(normalizeShare({ text: 'hi' }), { text: 'hi', files: [] })
  assert.deepEqual(normalizeShare({ text: null, files: [{ name: 'a.txt', path: '/d/a.txt', size: 5 }] }),
    { text: null, files: [{ name: 'a.txt', path: '/d/a.txt', size: 5 }] })
  // files 里缺 path 的条目是 Kotlin 永远不该产出的形状——丢掉它，而不是把 undefined 递给 send_file。
  assert.deepEqual(normalizeShare({ text: null, files: [{ name: 'x' }, { path: '/d/y', size: 2 }] }),
    { text: null, files: [{ name: 'y', path: '/d/y', size: 2 }] })
  assert.deepEqual(normalizeShare({ text: null, files: [{ path: '/d/z.bin' }] }),
    { text: null, files: [{ name: 'z.bin', path: '/d/z.bin', size: 0 }] },
    'name 缺失时取路径末段，size 缺失时给 0——界面要能画出一行')
})

test('setShare / clearShare 就地改这一格', () => {
  const s = initialState()
  setShare(s, { text: 'hi', files: [] })
  assert.deepEqual(s.share, { text: 'hi', files: [] })
  clearShare(s)
  assert.equal(s.share, null)
})

test('shareSummary 一行说清意图：文本截到 60 字，文件只报条数', () => {
  assert.equal(shareSummary(null), '')
  assert.equal(shareSummary({ text: 'hi', files: [] }), 'hi')
  assert.equal(shareSummary({ text: null, files: [{ name: 'a', path: '/a', size: 1 }] }), '1 个文件')
  assert.equal(
    shareSummary({ text: 'x'.repeat(70), files: [{ name: 'a', path: '/a', size: 1 }, { name: 'b', path: '/b', size: 1 }] }),
    `${'x'.repeat(60)}… · 2 个文件`,
  )
})

test('两句分享门是成品句，不是 token', () => {
  assert.equal(SHARE_NEED_CIRCLE, '你还没加入圈子——先加入一个圈子，才能把分享的东西发出去')
  assert.equal(SHARE_TARGET_GONE, '那台设备已经不在了，请重新选一台')
})

// ---- M3h：反相层的相位来源换成「轨道自己的 computed transform」----
// 原先读的是 Element.getAnimations()（Chrome 84+）。下限机 Chrome/78 上它是 undefined，
// counterDelay 退到 -0s ⇒ 凡是在 orbit 起转之后才挂载的节点，标签永久歪着一个常量角
//（2026-10-17 真机实拍：Mac/手机/release-phone 三个标签歪 23.58°）。
test('orbitDriftSeconds：从 computed transform 反解轨道已走的秒数（无 WAAPI）', () => {
  assert.equal(orbitDriftSeconds('none', 150), 0, '还没有 transform 就是刚起转')
  assert.equal(orbitDriftSeconds('matrix(1, 0, 0, 1, 0, 0)', 150), 0)
  assert.equal(orbitDriftSeconds('matrix(0, 1, -1, 0, 0, 0)', 150), 37.5, '90° = 1/4 圈')
  assert.equal(orbitDriftSeconds('matrix(0, -1, 1, 0, 0, 0)', 150), 112.5,
    '−90° 要折成 270°：延迟必须落在 [0, period) 里，反相层才能对上轨道的同一相位')
  assert.ok(Math.abs(orbitDriftSeconds('matrix(0.7071067811865476, 0.7071067811865476, -0.7071067811865476, 0.7071067811865476, 0, 0)', 150) - 18.75) < 1e-6,
    '45° = 1/8 圈')
})

test('orbitDriftSeconds 带缩放也只看旋转角（atan2(b, a) 对等比缩放不敏感）', () => {
  const s = Math.SQRT2 * Math.cos(Math.PI / 4) // = 1，配合 b 得到 45°
  const m = `matrix(${s}, ${Math.SQRT2 * Math.sin(Math.PI / 4)}, ${-Math.SQRT2 * Math.sin(Math.PI / 4)}, ${s}, 12, -34)`
  assert.ok(Math.abs(orbitDriftSeconds(m, 150) - 18.75) < 1e-6, 'e/f 平移分量不参与旋转角')
})

test('orbitDriftSeconds 的返回值恒在 [0, period)：一圈的末尾不会溢出成下一圈', () => {
  for (let deg = 0; deg < 360; deg += 7) {
    const r = deg * Math.PI / 180
    const m = `matrix(${Math.cos(r)}, ${Math.sin(r)}, ${-Math.sin(r)}, ${Math.cos(r)}, 0, 0)`
    const d = orbitDriftSeconds(m, 150)
    assert.ok(d >= 0 && d < 150, `${deg}° 反解出 ${d}`)
  }
})

test('orbitDriftSeconds 判不了就交 NaN，由调用方退回 -0s（不猜、不抛）', () => {
  // 渲染路径上的函数：抛出等于整棵场景挂不上（Scene.vue 的 :style 直接调它）。
  assert.ok(Number.isNaN(orbitDriftSeconds(null, 150)))
  assert.ok(Number.isNaN(orbitDriftSeconds(undefined, 150)))
  assert.ok(Number.isNaN(orbitDriftSeconds('', 150)))
  assert.ok(Number.isNaN(orbitDriftSeconds('rotate(45deg)', 150)), '计算值不会是这种写法；出现就是读错了地方')
  assert.ok(Number.isNaN(orbitDriftSeconds('matrix(1, 2)', 150)), '分量不齐的 matrix 不是可用读数')
  assert.ok(Number.isNaN(orbitDriftSeconds('matrix(0, 1, -1, 0, 0, 0)', 0)), '周期为 0 反解不出秒数')
  assert.ok(Number.isNaN(orbitDriftSeconds('matrix(0, 1, -1, 0, 0, 0)', NaN)))
  assert.ok(Number.isNaN(orbitDriftSeconds('matrix3d(0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)', 150)),
    'matrix3d 本仓的 CSS 产不出（rotate() 是 2D）；真出现就退回 -0s，别按 2D 分量猜')
})

// M4c-T1：抽屉头显示当前设备的 RTT（若 PeerDto 带了）——给桌面端「这台机器现在活着」的反馈。
// LanPeerDto 没有 rttMs（局域网直连不测 RTT），所以 null/undefined 一律退回纯 label。
test('drawerTitleWithRtt：带 RTT 拼成「label · Xms」，缺/null/非有限数退回纯 label', () => {
  assert.equal(drawerTitleWithRtt('阿桃', 9), '阿桃 · 9ms')
  assert.equal(drawerTitleWithRtt('阿桃', 0), '阿桃 · 0ms', '0ms 也是有效读数——离得近不代表没测')
  assert.equal(drawerTitleWithRtt('阿桃', null), '阿桃')
  assert.equal(drawerTitleWithRtt('阿桃', undefined), '阿桃')
  assert.equal(drawerTitleWithRtt('阿桃', NaN), '阿桃', 'NaN 退回纯 label——别让屏幕出现「NaNms」')
})

// M4c-T2：径向节点的 RTT 副标题。与抽屉头同语义但独立——节点离线时即使有上次 RTT 也不显（离线就不活着）。
// PeerDto 带在线位（online:true/false）；LanPeerDto 没 rttMs，undefined 同样退回空串。
test('rttSubtitle：在线且有有限 rttMs 给「Xms」，离线/缺/NaN 一律空串', () => {
  assert.equal(rttSubtitle(9, true), '9ms')
  assert.equal(rttSubtitle(0, true), '0ms', '0ms 也是有效读数')
  assert.equal(rttSubtitle(9, false), '', '离线时不显——别让屏幕暗示一个已死设备还活着')
  assert.equal(rttSubtitle(null, true), '')
  assert.equal(rttSubtitle(undefined, true), '')
  assert.equal(rttSubtitle(NaN, true), '', 'NaN 不上屏')
})

// M4c-T3：键盘导航的循环算术。Tab/下方向键 +1，Shift+Tab/上方向键 -1，在 [0, total) 循环。
// total=0 时返回 -1（没节点可聚焦）；current=-1（没聚焦）按 +1 进到 0、按 -1 进到末尾。
test('cycleIndex：total=0 给 -1，否则在 [0,total) 循环，起态 -1 按方向进到首/末', () => {
  assert.equal(cycleIndex(-1, 0, 1), -1, '没节点就不聚焦')
  assert.equal(cycleIndex(-1, 3, 1), 0, '起态按 +1 进到首')
  assert.equal(cycleIndex(-1, 3, -1), 2, '起态按 -1 进到末')
  assert.equal(cycleIndex(0, 3, 1), 1)
  assert.equal(cycleIndex(2, 3, 1), 0, '末尾 +1 循环回首')
  assert.equal(cycleIndex(0, 3, -1), 2, '首 -1 循环回末')
  assert.equal(cycleIndex(1, 3, 0), 1, 'step=0 不动——给 Esc 那种不改聚焦的键一个出口')
})

// M4c-T4：节点悬停浮层。圈子设备显虚 IP（圈子共享同一个虚 IP，不是 peer 自己的字段），
// 局域网设备显 LAN IP（节点自带 ip 字段）。RTT 用 rttSubtitle 同一套口径（在线才显）。
// 没有任何值得显的细节时返 null——调用方据此决定要不要画浮层。
test('nodePopover：圈子设备给虚IP+RTT+未读，局域网设备给LAN IP，字段都缺时返 null', () => {
  const circlePeer = {
    hostname: 'dev-1', source: 'circle', online: true, unread: 0, rttMs: 9,
  }
  assert.deepEqual(nodePopover(circlePeer, '10.126.10.1'), {
    hostname: 'dev-1',
    ipLabel: '虚 IP',
    ipValue: '10.126.10.1',
    rtt: '9ms',
    unread: 0,
  })

  const lanDev = {
    hostname: 'lan-b', source: 'lan', online: true, unread: 2, rttMs: undefined,
    ip: '192.168.1.42',
  }
  assert.deepEqual(nodePopover(lanDev, '10.126.10.1'), {
    hostname: 'lan-b',
    ipLabel: 'LAN IP',
    ipValue: '192.168.1.42',
    rtt: '',
    unread: 2,
  })

  // 圈子设备没虚 IP（未入网时别的设备也不可能进圈，但 fixture 不破这条契约）→ 浮层没意义
  assert.equal(nodePopover({ hostname: 'x', source: 'circle', online: true, unread: 0, rttMs: null }, ''),
    null, '虚 IP 为空 = 圈子还没起，浮层不画')

  // 局域网设备没 ip 字段 → 也没意义
  assert.equal(nodePopover({ hostname: 'x', source: 'lan', online: true, unread: 0 }, '10.126.10.1'),
    null, 'LAN IP 缺失不画浮层')
})

// PC-2：Esc 键的多层收口。Scene.vue 的 onKeydown 有两种"开着的浮层"——settings 浮层（组件内 ref）
// 和抽屉（store.active）。Esc 的语义是"从最上面那层往外收一层"，所以 settings 开着时优先关它；
// settings 没开才轮到抽屉。两者都没开就返回 null，调用方据此不动 preventDefault（不抢别处的 Esc）。
// 抽出纯函数的硬动机：Scene.vue 原本 Escape 分支只在 state.active !== null 时动作，settings 浮层开着
// 且抽屉没开时 Esc 完全不响应——而且更糟的是 onKeydown 顶上 `nodes.value.length === 0` 那条早退
// 把整段 Escape 拦在节点数为 0（未入网 / 圈友全离线）时彻底走不到，settings 浮层键盘上关不掉。
test('escapeTarget：settings 开着时返 "settings"，其次 active 非空返 "drawer"，都没开返 null', () => {
  assert.equal(escapeTarget(true, null), 'settings', 'settings 开着时 Esc 优先关它，不管抽屉开没开')
  assert.equal(escapeTarget(true, 'dev-2'), 'settings', 'settings 压在抽屉上面：Esc 先关上层')
  assert.equal(escapeTarget(false, 'dev-2'), 'drawer', 'settings 没开才轮到抽屉')
  assert.equal(escapeTarget(false, null), null, '都没开 → 返 null，调用方不动 preventDefault')
  assert.equal(escapeTarget(false, undefined), null, 'undefined 与 null 都算"没开"')
})

// PC-7：节点悬停浮层的 300ms 延迟。Scene.vue 原本 onNodeEnter 第 56 行立即 `hoveredKey.value = n.key`
// 又在第 60 行 setTimeout 300ms 后再赋同一个值——即时显示，延迟成了 no-op，鼠标扫过节点一路弹浮层。
// 抽出纯函数的硬动机：让延迟判据可测（组件里直接写 `popoverVisible(pendingKey, elapsedMs)` 没法单测，
// 因为它依赖 timer 与 ref 的组合）。这里钉死「没 pending 不显；elapsedMs < 300 不显；否则显」。
test('popoverVisible：没 pending 不显；elapsedMs < 300 不显；否则显', () => {
  assert.equal(popoverVisible(null, 0), false, '没 pending = 没打算悬停，不显')
  assert.equal(popoverVisible(null, 500), false, 'elapsedMs 多大都白搭：没 pending 不显')
  assert.equal(popoverVisible('dev-2', 0), false, '刚 enter，elapsedMs=0：延迟未到，不显')
  assert.equal(popoverVisible('dev-2', 299), false, '299ms 仍 < 300：延迟未到，不显')
  assert.equal(popoverVisible('dev-2', 300), true, '300ms = 延迟到：显')
  assert.equal(popoverVisible('dev-2', 5000), true, '超过延迟后持续显示，直到 leave 清 pending')
})

// PC-9：Composer.vue 的 `@keydown.meta.enter.prevent="send"` / `@keydown.ctrl.enter.prevent="send"`
// 不查 IME 状态——中文用户用输入法时按 Enter 确认候选词，该 keydown 的 isComposing=true（或老 Chrome
// 的 keyCode=229），Vue 的 .enter 修饰符会把它当发送键，候选词还没落地、整段就飞出去了。
// 抽出 shouldSendOnEnter 纯函数：组件里 `if (shouldSendOnEnter(e)) send()` 取代 Vue 修饰符直发。
// 判据钉死：IME 组态期不发；229（老 Chrome 的 compositionstart 终态键码）不发；否则按 meta/ctrl+enter 发。
test('shouldSendOnEnter：IME 组态期不发；老 Chrome 的 229 不发；meta/ctrl+Enter 才发', () => {
  // IME 组态期（composition 仍在进行）——isComposing=true 的 keydown 一律不发
  assert.equal(shouldSendOnEnter({ isComposing: true, keyCode: 13, metaKey: true }), false, 'IME 组态期 Cmd+Enter 不发：候选词还没落地')
  assert.equal(shouldSendOnEnter({ isComposing: true, keyCode: 13, ctrlKey: true }), false, 'IME 组态期 Ctrl+Enter 不发')
  // 老 Chrome（78 系列，在 M3e 的下限里）不发 compositionstart 之后的 isComposing=true，
  // 而是用 keyCode=229 表示「键落入 IME」——也要拦
  assert.equal(shouldSendOnEnter({ keyCode: 229, metaKey: true }), false, 'keyCode=229 = IME 吃键，不发')
  assert.equal(shouldSendOnEnter({ keyCode: 229, ctrlKey: true }), false, '229 + Ctrl 也不发')
  // 非 IME 组态、正常的 Cmd/Ctrl+Enter——发
  assert.equal(shouldSendOnEnter({ isComposing: false, keyCode: 13, metaKey: true }), true, '非 IME 组态的 Cmd+Enter 发')
  assert.equal(shouldSendOnEnter({ isComposing: false, keyCode: 13, ctrlKey: true }), true, '非 IME 组态的 Ctrl+Enter 发')
  // 无修饰键的 Enter（纯换行）不发——让 textarea 自己处理
  assert.equal(shouldSendOnEnter({ isComposing: false, keyCode: 13 }), false, '纯 Enter 不发：textarea 默认换行')
  // Shift+Enter 也不发（让用户能手动换行）
  assert.equal(shouldSendOnEnter({ isComposing: false, keyCode: 13, metaKey: true, shiftKey: true }), false, 'Shift+Cmd+Enter 不发：Shift 是手动换行的信号')
})

// —— M4d 被踢感知（spec §2.5）：state.kicked 是顶栏 banner 的唯一真相位。
// 它不进 notice（notice 是用户动作失败的通道，被踢是后端主动通知，两条 UI 路径要能分开）。

test('initialState 带 kicked: null（M4d：被踢 banner 位，起态没有）', () => {
  assert.equal(initialState().kicked, null, '没被踢就是 null，banner 不占场')
})

test('setKicked 存成 { networkName } 对象，null 清位（M4d）', () => {
  const s = initialState()
  setKicked(s, 'oschat-7f3a')
  assert.deepEqual(s.kicked, { networkName: 'oschat-7f3a' }, 'EV_KICKED 的 payload 是裸 network_name 字符串，reducer 包成 banner 要的形')
  setKicked(s, null)
  assert.equal(s.kicked, null, '点「我知道了」调 setKicked(s, null) 即清——单一 mutator，不另造 clearKicked')
})

test('removePeer 按 hostname 就地移除，删不存在的也安全（M4d I4 乐观移除）', () => {
  const s = initialState()
  s.peers = [PEER('dev-2'), PEER('dev-9')]
  removePeer(s, 'dev-9')
  assert.deepEqual(s.peers.map((p) => p.hostname), ['dev-2'], '被踢那台就地从节点环消失')
  removePeer(s, 'dev-9')
  assert.deepEqual(s.peers.map((p) => p.hostname), ['dev-2'], '再删一台不在名单的：无变化、不炸（后台泵可能已先摘掉它）')
})

test('applyKicked 上屏 banner 同时清空圈子集合（M4d I3 被踢不留 phantom）', () => {
  const s = initialState()
  s.peers = [PEER('dev-2')]
  s.inbox = [IN('i1', 'dev-2', 100)]
  s.outbox = [OUT('o1', 'dev-2')]
  s.active = 'dev-2'
  applyKicked(s, 'oschat-7f3a')
  assert.deepEqual(s.kicked, { networkName: 'oschat-7f3a' }, 'banner 上屏')
  assert.deepEqual(s.peers, [], 'phantom 节点必须清空——被踢后未入网态不该残留旧名单')
  assert.deepEqual(s.inbox, [], '收件随退圈一起清')
  assert.deepEqual(s.outbox, [], '发件随退圈一起清')
  assert.equal(s.active, null, '会话面板随之关掉')
})


// —— M4d 复评 N9：顶栏只有一处 banner 位置，两条真相（记录库重建 / 被移出圈子）不许同时占场。
// 判据与文案抽进 state.js 的 topBanner——模板只做绑定，互斥这条才测得到。
test('topBanner：被踢与恢复横幅同时为真时只出被踢那条，且不许抹掉 recovered 位（N9）', () => {
  const s = initialState()
  applyRecovered(s)
  applyKicked(s, 'oschat-7f3a')
  const b = topBanner(s)
  assert.equal(b.kind, 'kicked', '被踢压住恢复横幅：这台机器已经不在圈里，比「库重建过」更该占场')
  assert.equal(b.text, '你已被移出圈子 oschat-7f3a')
  assert.equal(b.label, '我知道了', '逐字保留 M4d-T7 的按钮文案')
  assert.equal(s.banner, true, '只是被压住，不是被吞掉——ack 之后恢复横幅还要回来')
})

test('topBanner：ack 掉被踢后恢复横幅照旧出现，两条都清完即 null', () => {
  const s = initialState()
  applyRecovered(s)
  applyKicked(s, 'oschat-7f3a')
  setKicked(s, null)
  const b = topBanner(s)
  assert.equal(b.kind, 'recovered', '被踢收掉后，那条未 ack 的恢复横幅回到场上')
  assert.equal(b.text, '本机记录库损坏过，已自动重建：文件都还在，收发历史需要重新同步。')
  assert.equal(b.label, '知道了', '逐字保留 M2 的按钮文案')
  dismissBanner(s)
  assert.equal(topBanner(s), null, '两条都清完就不再占场')
})

test('applyCircle：joined=true 清掉过期的被踢 banner，joined=false 那一帧不许清（N9）', () => {
  const s = initialState()
  applyKicked(s, 'oschat-7f3a')
  applyCircle(s, CIRCLE({ joined: false, ready: false }))
  assert.deepEqual(s.kicked, { networkName: 'oschat-7f3a' }, '拆机那一帧的 circle:changed 仍是 joined=false，banner 要留着等用户 ack')
  applyCircle(s, CIRCLE({ joined: true }))
  assert.equal(s.kicked, null, '重新入圈成功 = 上一圈的被踢事实到此为止，顶栏不许继续喊')
})

// —— M4d 尾巴：浮层夹取（§14 登记的窄屏右缘溢出 ~29px 就是这一格）——
test('floatBox：窄屏长按菜单贴右缘时整盒收回视口内（left 夹到 vw-pad-width）', () => {
  const box = floatBox({ x: 340, y: 400, width: 140, height: 88, viewportWidth: 360, viewportHeight: 800, pad: 8 })
  assert.equal(box.left, 212, '360-8-140：右缘留 8px，不再出界')
  assert.equal(box.top, 400, '纵向没越界就不动')
})

test('floatBox：桌面中间那一点都别挪（夹取不是重新排版）', () => {
  const box = floatBox({ x: 400, y: 300, width: 140, height: 88, viewportWidth: 1040, viewportHeight: 720, pad: 8 })
  assert.deepEqual([box.left, box.top], [400, 300])
})

test('floatBox：贴底时向上收，盒比视口还宽时钉在 pad 而不是给个负 left', () => {
  const bottom = floatBox({ x: 40, y: 700, width: 140, height: 88, viewportWidth: 1040, viewportHeight: 720, pad: 8 })
  assert.equal(bottom.top, 624, '720-8-88：菜单最后一项要点得着')
  const tooWide = floatBox({ x: 300, y: 40, width: 140, height: 88, viewportWidth: 120, viewportHeight: 720, pad: 8 })
  assert.equal(tooWide.left, 8, '装不下时钉左内边距，负 left 会把菜单推到屏幕外')
})

// M4g §6：开机自启是桌面专属那一族（与 saveMode 的 media/dialog、composerHint 的 android 同形）。
// 判据只认平台字符串——前端不摸 navigator，也不建第二张表。
test('offersAutostart：桌面三平台给这行开关，android 与还没拿到平台时不给（M4g §6）', () => {
  for (const p of ['macos', 'windows', 'linux']) {
    assert.equal(offersAutostart(p), true, `${p} 要点得着这行开关`)
  }
  // '' 是 circle_status 还没回来的那一帧：不猜「大概是桌面」，先把开关收着。
  for (const p of ['android', '', null, undefined]) {
    assert.equal(offersAutostart(p), false, `${p} 不给——手机上这条命令永远回不了真值`)
  }
})

// M4h §5.3：冷启动那一发 pending_share 只在「有注册面才有挂起槽」的平台取。
// 白名单与 offersAutostart 同形（默认不给）：windows/linux 没有系统级的分享入口，槽永远是空的，
// 多发一发只是白跑一趟 IPC——而 android 的槽是 Kotlin 那侧、macos 的是 M4h 的 DESKTOP_SHARE。
test('offersShareIntake：android 与 macos 回 pending_share，windows/linux 与未知平台不给（M4h §5.3）', () => {
  for (const p of ['android', 'macos']) {
    assert.equal(offersShareIntake(p), true, `${p} 有挂起槽，冷启动要取这一发`)
  }
  for (const p of ['windows', 'linux', '', null, undefined]) {
    assert.equal(offersShareIntake(p), false, `${p} 没有注册面就没有槽，取它是白跑一趟 IPC`)
  }
})
