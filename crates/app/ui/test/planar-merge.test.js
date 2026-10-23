// crates/app/ui/test/planar-merge.test.js
// M5d：跨平面合并（同一台手机在圈子面与局域网面只画一个节点）。
// 一台机器两个名字：圈子面是 `dev-N`（intro-svc 发的序号），局域网面是 `lan-…`（每安装唯一）。
// 今天这两个名字永远不相等，于是 `Scene.vue` 那句 `seen.has(d.hostname)` 一次都没命中过——
// 一台手机在环上占两格、会话流分两段、未读角标也分两处。
// 合并唯一的键 = 对面自己在 ping/pong 里报上来的 `circleHost`（Rust 侧 discovery 落进 Device、
// dto.rs 出界）。前端**不猜**：不按 ip、不按显示名模糊匹配——显示名用户可撞、虚 IP 由同一个序号派生。
// 两条「不并」各有代价，都钉在这份测试里：报不上来（未入圈/版本旧）就不并，
// 报上来一个**不在本机名单里**的名字也不并（并过去等于把发送路由到一个解析不出目标的名字）。
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import * as S from '../src/state.js'
import { PEER, LANPEER, IN, OUT } from './fixtures.js'

// 一台手机的两个名字 + 两台各占一格的机器（旧版没 chost、报了个陌生 chost）。
const pairedState = () => {
  const s = S.initialState()
  S.applyPeers(s, [PEER('dev-2', { unread: 1 }), PEER('dev-3')])
  S.setLanSnapshot(s, [
    LANPEER('lan-2', { circleHost: 'dev-2', unread: 2 }),
    LANPEER('lan-x', { unread: 7 }),
    LANPEER('lan-9', { circleHost: 'dev-9', unread: 3 }),
  ])
  return s
}

// —— 唯一的键：谁并到谁身上

test('lanToCircle：只有「报了 chost 且这个 chost 在本机名单里」才并，两条不与各一条', () => {
  const m = S.lanToCircle(pairedState())
  assert.deepEqual([...m.entries()], [['lan-2', 'dev-2']], `多一条就是并错了：${JSON.stringify([...m.entries()])}`)
})

test('lanToCircle：未入网（peers 空）时一个都不并——被踢那一帧不许留下幽灵合并', () => {
  const s = S.initialState()
  S.setLanSnapshot(s, [LANPEER('lan-2', { circleHost: 'dev-2' })])
  assert.equal(S.lanToCircle(s).size, 0)
})

test('mergedLan：画不画那一格 LAN 节点的唯一问法，三条与不与各一条', () => {
  const s = pairedState()
  assert.equal(S.mergedLan(s, LANPEER('lan-2', { circleHost: 'dev-2' })), true)
  assert.equal(S.mergedLan(s, LANPEER('lan-x')), false, '对面没报 chost（未入圈或版本旧）')
  assert.equal(S.mergedLan(s, LANPEER('lan-9', { circleHost: 'dev-9' })), false, '报了个不在本机名单里的名字')
})

// —— 一台机器的所有名字（会话流与自动标读都用它）

test('peerGroup：两个方向都捞得到另一面；没并上的机器只有自己的名字', () => {
  const s = pairedState()
  assert.deepEqual([...S.peerGroup(s, 'dev-2')].sort(), ['dev-2', 'lan-2'], '从圈子那格进去，看得见局域网那一面的历史')
  assert.deepEqual([...S.peerGroup(s, 'lan-2')].sort(), ['dev-2', 'lan-2'], '反过来也一样——同一台机器不该因为从哪面点开而看到不同历史')
  assert.deepEqual([...S.peerGroup(s, 'dev-3')], ['dev-3'], '没有局域网那一格的机器照旧')
  assert.deepEqual([...S.peerGroup(s, 'lan-x')], ['lan-x'], '旧版本没报 chost ⇒ 不并（并错的代价比不并大）')
  assert.deepEqual([...S.peerGroup(s, 'lan-9')], ['lan-9'], '报了一个不在名单里的 chost ⇒ 也不并')
})

test('peerGroup：active 为 null（面板关着）时匹配不到任何 hostname', () => {
  const g = S.peerGroup(pairedState(), null)
  assert.equal(g.has('dev-2'), false)
  assert.equal(g.has('lan-2'), false)
})

// —— fx 的键：动画要落在环上真实存在的那一格

test('nodeKey：局域网那格的消息闪在合并后的圈子节点上；没并上的键就是它自己', () => {
  const s = pairedState()
  assert.equal(S.nodeKey(s, 'lan-2'), 'dev-2', '否则 EV_INBOX 的 flash 落在一个不存在的节点上，画面什么都不闪')
  assert.equal(S.nodeKey(s, 'lan-x'), 'lan-x', '没并上的机器自己占一格，动画照旧落在它身上')
  assert.equal(S.nodeKey(s, 'lan-9'), 'lan-9', '不并的那格不许被换成一个没有节点的 dev-9')
  assert.equal(S.nodeKey(s, 'dev-2'), 'dev-2', '圈子来的名字原样通过')
})

// —— 选中的那一格：active 永远指着环上真实存在的那具名字
// 合并可以发生在「已经点开那一格」之后（真实路线：先点局域网那一格 →「邀请入圈」成功 →
// 对面开始报 chost）。那一格此刻从环上消失，而 `state.active` 还指着它的旧名字：
// 抽屉头的 select 会掉到别的设备上（`:value` 找不到 option）、Composer 继续走局域网直连——
// 裁决是「发送走圈子面」，所以搬名字要连带搬来源面，而不是让每个读取点各自问一遍合并表。

test('选中发生在合并之前：名单/快照一到，active 搬到圈子那一格、来源面随之改 circle', () => {
  const s = S.initialState()
  S.setLanSnapshot(s, [LANPEER('lan-2')]) // 邀请前它还没入圈：ping 里没有 chost
  S.setActivePeer(s, 'lan-2', 'lan')
  S.applyPeers(s, [PEER('dev-2')]) // 邀请成功：roster 里出现 dev-2
  S.upsertLanDevice(s, LANPEER('lan-2', { circleHost: 'dev-2' })) // 它开始报上自己的圈子名
  assert.equal(s.active, 'dev-2', 'active 不许停在一格已经不存在的名字上')
  assert.equal(s.activeSource, 'circle', 'Composer 路由发送只认这一位')
})

test('合并由名单那一路到达时也搬（快照先到、名单后到是冷启动的真实顺序）', () => {
  const s = S.initialState()
  S.setLanSnapshot(s, [LANPEER('lan-2', { circleHost: 'dev-2' })]) // 先只有局域网帧：名单还没下来 → 不并
  S.setActivePeer(s, 'lan-2', 'lan')
  assert.equal(s.active, 'lan-2', '本机名单里查不到 dev-2 ⇒ 一条都不并')
  S.applyPeers(s, [PEER('dev-2')])
  assert.equal(s.active, 'dev-2')
  assert.equal(s.activeSource, 'circle')
})

test('没并上的机器：active 与来源面都不许动（把局域网独占的设备搬到圈子上是凭空造节点）', () => {
  const s = S.initialState()
  S.setActivePeer(s, 'lan-x', 'lan')
  S.applyPeers(s, [PEER('dev-2')])
  S.upsertLanDevice(s, LANPEER('lan-x'))
  S.upsertLanDevice(s, LANPEER('lan-9', { circleHost: 'dev-9' })) // 报了个不在名单里的名字
  assert.equal(s.active, 'lan-x')
  assert.equal(s.activeSource, 'lan')
})

test('选中的本来就是圈子那一格 ⇒ 原样不动；面板关着（null）也不动', () => {
  const s = S.initialState()
  S.setActivePeer(s, 'dev-2', 'circle')
  S.applyPeers(s, [PEER('dev-2')])
  S.setLanSnapshot(s, [LANPEER('lan-2', { circleHost: 'dev-2' })])
  assert.equal(s.active, 'dev-2', '这一格就在环上，没有要搬的东西')
  assert.equal(s.activeSource, 'circle')
  const idle = S.initialState()
  S.applyPeers(idle, [PEER('dev-2')])
  S.setLanSnapshot(idle, [LANPEER('lan-2', { circleHost: 'dev-2' })])
  assert.equal(idle.active, null, '面板关着时不许被合并「顺手打开」')
})

// —— 角标：并进来的那格未读不许随节点一起消失
test('mergedUnread：合并节点角标 = 被并进来的局域网未读之和', () => {
  const s = pairedState()
  assert.equal(S.mergedUnread(s, 'dev-2'), 2)
  assert.equal(S.mergedUnread(s, 'dev-3'), 0, '没有东西并进来的那格是 0，不是 undefined')
  assert.equal(S.mergedUnread(s, 'lan-x'), 0, '没并上来的那格自己画自己的角标，不许两处都算')
})

test('unreadTotal：并进来的局域网未读要进顶栏总数，没并上的那格照旧不算', () => {
  // 顶栏那颗角标是「圈子里还有几条没读」。局域网那一格从环上消失后，它那两条未读
  // 只挂进节点角标不够——总数若不跟着加，同一屏上会出现节点 3、顶栏 1 两个自相矛盾的数。
  // lan-x 那 7 条从来不在顶栏里（局域网独占设备不算圈子总数），合并也不许把它捞进来。
  assert.equal(S.unreadTotal(pairedState()), 3, '圈子 1 条 + 并进 dev-2 的局域网 2 条')
})

// —— 显示名：ALL 视图里同一台机器只该有一个名字
test('displayOf：局域网那一行的名字换成圈子名单里的那位，换不到才用调用方的兜底', () => {
  const s = S.initialState()
  S.applyPeers(s, [PEER('dev-2', { displayName: '华为手机' })])
  S.setLanSnapshot(s, [LANPEER('lan-2', { circleHost: 'dev-2' }), LANPEER('lan-x', { displayName: 'lan-x' })])
  assert.equal(S.displayOf(s, 'lan-2', '从帧里带来的名字'), '华为手机', '合并后 ALL 视图不许出现两个名字指同一台机器')
  assert.equal(S.displayOf(s, 'dev-2', 'x'), '华为手机')
  assert.equal(S.displayOf(s, 'lan-x', '帧里的兜底'), '帧里的兜底', '圈子名单里没有就原样交出，不发明一个名字')
})

// —— 会话流：并历史

test('timeline：合并节点把两个面的往来按时间排成一条', () => {
  const s = S.initialState()
  S.applyPeers(s, [PEER('dev-2')])
  S.setLanSnapshot(s, [LANPEER('lan-2', { circleHost: 'dev-2' })])
  S.upsertInbox(s, IN('i1', 'dev-2', 100))
  S.upsertInbox(s, IN('i2', 'lan-2', 300))
  S.upsertOutbox(s, [OUT('o1', 'dev-2', { state: 'delivered', sentAt: 200 })])
  S.addDirect(s, { id: 'd1', target: 'lan-2', kind: 'text', text: 'hi', state: 'sent', ts: 400 })
  S.upsertInbox(s, IN('i3', 'dev-3', 150))
  const keys = S.timeline(s, 'dev-2').map((i) => i.key)
  assert.deepEqual(keys, ['in:i1', 'out:o1:dev-2', 'in:i2', 'direct:d1'], '两个面一起排，别人的那台混不进来')
  assert.deepEqual(S.timeline(s, 'lan-2').map((i) => i.key), keys, '从局域网那格点进来也是同一条会话')
})

test('timeline：没并上的机器照旧只看自己，ALL 视图一行不多', () => {
  const s = S.initialState()
  S.applyPeers(s, [PEER('dev-2')])
  S.setLanSnapshot(s, [LANPEER('lan-x')])
  S.upsertInbox(s, IN('i1', 'dev-2', 100))
  S.upsertInbox(s, IN('i2', 'lan-x', 300))
  assert.deepEqual(S.timeline(s, 'lan-x').map((i) => i.key), ['in:i2'])
  assert.deepEqual(S.timeline(s, 'dev-2').map((i) => i.key), ['in:i1'])
  assert.equal(S.timeline(s, S.ALL).length, 2, 'ALL 视图的条数与合并无关')
})

// —— 组件绑定的静态判据（本仓没有组件级测试，绑定这一层的漏改只能这样钉）
// 三处各自独立：环上去重（Scene 与 App 各一条 LAN 循环）、节点角标相加（Scene 的圈子循环）、
// 会话流的名字（Conversation 的 who）。任何一处忘了问合并表，症状都只看得见在真机上。
// 判据只认真代码：取那个循环/函数自己的**体内**文本，注释与串里的假 token 不算数不在这一层管
//（这一层的形状是「整段代码块」，写错名字的 token 会编译不过——组件里没有编译器，所以靠锚点文本）。
const LAN_LOOP = 'for (const d of state.lan.devices) {'
const PEER_LOOP = 'for (const p of state.peers) {'
const WHO = 'function who(it) {'

// 从 header 起做括号配对，交出整段函数体/循环体。锚点找不到就交 null，由判据判红（不当跳过）。
function blockBody(text, header) {
  const i = text.indexOf(header)
  if (i < 0) return null
  let depth = 0
  for (let j = i + header.length - 1; j < text.length; j += 1) {
    if (text[j] === '{') depth += 1
    else if (text[j] === '}') {
      depth -= 1
      if (depth === 0) return text.slice(i, j + 1)
    }
  }
  return null
}

function judge(header, token, why) {
  return (text) => {
    const body = blockBody(text, header)
    if (!body) return [`锚点「${header}」找不到（判据的形状变了，先看这里）`]
    if (!body.includes(token)) return [why]
    return []
  }
}

const judgeLoopDedup = judge(LAN_LOOP, 'mergedLan(', '局域网循环没问合并表：同一台机器画两格')
const judgeBadge = judge(PEER_LOOP, 'mergedUnread(', '圈子节点角标没把并进来的局域网未读加起来：那几条消息随被隐掉的一格从屏幕上消失')
const judgeWho = judge(WHO, 'displayOf(', '会话流的名字没问过合并表：ALL 视图里同一台机器出现两个名字')

const SCENE = new URL('../src/Scene.vue', import.meta.url).pathname
const APP = new URL('../src/App.vue', import.meta.url).pathname
const CONVERSATION = new URL('../src/Conversation.vue', import.meta.url).pathname

test('判据自己能判红：今天那三处没问过合并表的形状各自判红', () => {
  // 改之前的真实形状（从今天的源码抄下来）必须各判一条红，否则这三条判据是空转。
  const todayLoop = 'for (const d of state.lan.devices) {\n  if (seen.has(d.hostname)) continue\n}\n'
  const todayBadge = "for (const p of state.peers) {\n  list.push({ unread: p.unread || 0 })\n}\n"
  const todayWho = 'function who(it) {\n  return names.value.get(it.row.target) || it.row.target\n}\n'
  assert.equal(judgeLoopDedup(todayLoop).length, 1)
  assert.equal(judgeBadge(todayBadge).length, 1)
  assert.equal(judgeWho(todayWho).length, 1)
  assert.equal(judgeLoopDedup('nothing here').length, 1, '锚点找不到也判红，不许当跳过')
})

test('真代码：环上去重两处、节点角标一处、会话流名字一处都过合并表', () => {
  const scene = fs.readFileSync(SCENE, 'utf8')
  const app = fs.readFileSync(APP, 'utf8')
  const conversation = fs.readFileSync(CONVERSATION, 'utf8')
  assert.deepEqual(judgeLoopDedup(scene), [], `${SCENE} 的局域网循环没问合并表`)
  assert.deepEqual(judgeLoopDedup(app), [], `${APP} 的下拉局域网循环没问合并表`)
  assert.deepEqual(judgeBadge(scene), [], `${SCENE} 的节点角标没加并进来的局域网未读`)
  assert.deepEqual(judgeWho(conversation), [], `${CONVERSATION} 的 who() 没问过合并表`)
})
