<script setup>
// 径向场景：中心是本机，圈子在环内侧、局域网设备按关系远近落在更内圈或环外。
// 几何（Task 9 钉）：stage 边长 72vmin、中心在 44% 高（计划 47% 会把 6 点方向圈外节点压进工具条）；
// 半径按 stage 边长的百分比——环（圈子的边界）固定在 44%，谁在哪一侧一眼可辨：
// 互联局域网设备 R1=22%（内圈，比圈友更近），圈友 R=34%（环内侧，与环留 10% 空隙不被穿过），
// 临时局域网设备 R2=54%（环外）。
// angle_i = i*360/max(n,8)（12 点方向起头顺时针，最少按 8 个槽位铺开，节点少也不挤成一坨）。
// 漂移：整层 .orbit 以 150s/圈慢转（纯 CSS，无定时器）；每个节点挂一层反向同速的 .node-upright
// 把标签转回水平。反相层的负 animation-delay = orbit 此刻已走的秒数（从 .orbit 自己的 computed
// transform 反解，见 counterDelay），每个节点只在首渲染对表一次，之后不再改（见下）。
// 悬停任一节点时全场停转方便点选：M3g 起这是**绑出来的类**（.stage.is-paused），不是 `:has()`——
// :has() 要 Chrome 105+，下限机（Chrome/78）实测整条规则不进 CSSOM，写在那里等于没写。
import { computed, inject, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { orbitDriftSeconds, rttSubtitle, cycleIndex, nodePopover, escapeTarget, offersAutostart, POPOVER_DELAY_MS, mergedLan, mergedUnread, unreadTotal } from './state.js'

const store = inject('store')
const host = inject('host')
const state = store.state

const STAGE = 72 // vmin
const R_IN = 22
const R_RING = 34
const R_OUT = 54
const ORBIT_S = 150 // 一圈的秒数——够慢，是「漂移」不是「旋转木马」

const orbitEl = ref(null)

// 悬停任一设备 = 全场停转。M3g 起这一判在 JS 里（原先是 CSS 的 `.stage:has(.dev-node:hover)`，
// 而 :has() 在下限机 Chrome/78 上实测整条规则不进 CSSOM ⇒ 那条规则根本不存在）。
// 用 mouseover 而不是 mouseenter：它会从子元素冒上来，一次绑定就覆盖「球/标签/动作条」整列，
// 命中判定交给 closest；mouseleave 一定复位，否则节点在光标底下被名单刷新摘掉时会卡在暂停态。
const hovered = ref(false)
function stageOver(e) {
  hovered.value = !!(e.target && e.target.closest && e.target.closest('.dev-node'))
}

const settings = ref(false)      // 齿轮：设备设置（设备名 / 自启 / 版本）
const help = ref(false)          // 「怎么用」：从设置里打开（三条通道 + 匹配码 + 关窗语义的一次性说明）
const circlePanel = ref(false)   // 中心球：圈子面板（创建 / 加入 / 扫码 / 退圈 / 匹配码）
const codeDraft = ref('')
const busy = ref(false)
const qrSvg = ref('')

// M4c-T3：键盘导航。焦点不在输入框（Composer 的 textarea / 设置面板的 input）上时，
// Tab/↓/↑/方向键在节点间循环，Enter 选中，Esc 关抽屉。聚焦用 tabindex=0 + :class(focused)
// 挂在 .dev-node 上——浏览器原生焦点环与场景焦点态复用同一个位。
// 节点数变动（peers/lan.devices 变化）时，focusedIndex 落到合法范围由 watcher 兜回 -1。
const focusedIndex = ref(-1)
// M4c-T4：悬停浮层。orbit 在转，mouseenter/mouseleave 按 key 跟踪——位置随节点漂走，
// 但浮层是 .stage 的子元素、用 :fixed 定位绑到光标附近（popX/popY），不随 orbit 旋转。
// PC-7：300ms 延迟显示——避免鼠标扫过节点时一路弹浮层。原先 onNodeEnter 第 56 行**立即**设
// `hoveredKey = n.key` 又在 setTimeout 里再赋同一个值（no-op），延迟完全失效。拆成两个 ref：
// `pendingKey` 在 enter 即设、`hoveredKey` 只在 timer 回调里设——timer 到 300ms 才把 pending
// 升级为 visible。leave 清两个 + 取消 timer。判据本身（`popoverVisible`）抽到 state.js 可单测。
// 鼠标移动期间的位置更新不受延迟影响：`onNodeMove` 只看 pendingKey != null（只要还打算悬停就跟着走）。
const pendingKey = ref(null)
const hoveredKey = ref(null)
const popX = ref(0)
const popY = ref(0)
let popTimer = null
function onNodeEnter(e, n) {
  pendingKey.value = n.key
  popX.value = e.clientX
  popY.value = e.clientY
  if (popTimer) clearTimeout(popTimer)
  popTimer = setTimeout(() => {
    // timer 到才把 pending 升级为 visible——300ms 延迟判据在 state.js 的 popoverVisible。
    // 离开可能在 timer 触发前到达，那一次清了 pendingKey，这里升级前判一次避免复活一个已离开的节点。
    if (pendingKey.value === n.key) hoveredKey.value = n.key
  }, POPOVER_DELAY_MS)
}
function onNodeMove(e) {
  if (pendingKey.value === null) return
  popX.value = e.clientX
  popY.value = e.clientY
}
function onNodeLeave(n) {
  clearPopover()
}
// #1：开抽屉/右键菜单时把悬停浮层收掉。节点可能仍在光标下（抽屉从侧边滑出、环上那一格没被完全盖住），
// 于是 mouseleave 不会来，那一格 IP 浮层会像被「置顶」一样吊在新开的会话框上——离开事件不是唯一收口。
function clearPopover() {
  if (popTimer) { clearTimeout(popTimer); popTimer = null }
  pendingKey.value = null
  hoveredKey.value = null
}
const popoverInfo = computed(() => {
  if (hoveredKey.value === null) return null
  const n = nodes.value.find((x) => x.key === hoveredKey.value)
  if (!n) return null
  return nodePopover(n, state.circle.virtualIpv4)
})
function onKeydown(e) {
  // 输入元素正写时不动导航——让键盘用户能正常打字。
  const t = e.target
  if (t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName)) return
  if (state.contextMenu) return // ContextMenu 自己接 Esc
  // PC-2：Esc 的多层收口要走在 `n === 0` 早退**之前**——未入网 / 圈友全离线时节点数为 0，
  // settings 浮层开着却关不掉（settings 里那行输入框会先吃掉 Esc，但点开浮层后点别处使 input
  // 失焦、或没入圈时压根没有 input 焦点，Esc 就落到 onKeydown 这一层）。settings 压在抽屉上面：
  // 开着就先关它，没开才轮到抽屉；都没开就不动 preventDefault。
  if (e.key === 'Escape') {
    const target = escapeTarget(settings.value, state.active)
    if (target === 'settings') {
      e.preventDefault()
      settings.value = false
    } else if (target === 'drawer') {
      e.preventDefault()
      store.closePanel()
    }
    return
  }
  const n = nodes.value.length
  if (n === 0) return
  let step = 0
  switch (e.key) {
    case 'Tab':
      step = e.shiftKey ? -1 : 1
      break
    case 'ArrowDown':
    case 'ArrowRight':
      step = 1
      break
    case 'ArrowUp':
    case 'ArrowLeft':
      step = -1
      break
    case 'Enter':
      if (focusedIndex.value >= 0 && focusedIndex.value < n) {
        e.preventDefault()
        pick(nodes.value[focusedIndex.value])
      }
      return
    default:
      return
  }
  if (step !== 0) {
    e.preventDefault()
    focusedIndex.value = cycleIndex(focusedIndex.value, n, step)
  }
}

// 同 hostname 以圈子面为准：入圈是比「局域网里见过」更强的事实，一个设备只画一个节点。
// LAN 动作（互联/邀请）只对圈外设备有意义，去重不丢任何出口。
// M4c-T2：PeerDto 带 rttMs，带进节点供副标题显示。LanPeerDto 不带（undefined → rttSubtitle 退回空串）。
// M4c-T4：LanPeerDto 带 ip 字段，带进节点供悬停浮层显示；圈子设备共享同一个虚 IP（不进节点对象）。
// M5d：上面那句「同 hostname」的去重从来一次都没命中过——圈子面是 `dev-N`、局域网面是 `lan-…`，
// 两个名字不可能相等。合并的键换成对面在 ping/pong 里自己报上来的 `circleHost`（判据与两条「不并」
// 都在 state.js 的 lanToCircle），被并掉的那一格不画，它的未读加进圈子这一格（同库同表按 hostname 分挂，
// 不加就等于消息还在、屏幕上看不见）。代价记台账：合并后的机器点不到 LAN 动作条（互联/取消互联/邀请入圈），
// 与上面「LAN 动作只对圈外设备有意义」是同一条口径。
const nodes = computed(() => {
  const seen = new Set()
  const list = []
  for (const p of state.peers) {
    seen.add(p.hostname)
    list.push({
      key: p.hostname, source: 'circle', hostname: p.hostname,
      label: p.displayName || p.hostname, online: p.online, unread: (p.unread || 0) + mergedUnread(state, p.hostname), friend: false,
      rttMs: p.rttMs,
    })
  }
  for (const d of state.lan.devices) {
    if (seen.has(d.hostname) || mergedLan(state, d)) continue
    list.push({
      key: d.hostname, source: 'lan', hostname: d.hostname,
      label: d.displayName || d.hostname, online: d.online, unread: d.unread || 0, friend: d.friend,
      rttMs: undefined, ip: d.ip,
    })
  }
  return list
})

const radiusOf = (n) => (n.source === 'circle' ? R_RING : n.friend ? R_IN : R_OUT)

const slotDeg = (i) => (i * 360) / Math.max(nodes.value.length, 8)

// 静态落位：cos/sin 把槽位角化成 stage 内的 left/top（不带 rotate——旋转只留给两层动画，
// 反相层的负延迟就只需抵消全局漂移这一件事，节点自己的槽位角与相位无关）。
function pos(i) {
  const n = nodes.value[i]
  const a = ((-90 + slotDeg(i)) * Math.PI) / 180
  const r = ((radiusOf(n) / 100) * STAGE).toFixed(2)
  return {
    left: `calc(50% + ${(Math.cos(a) * Number(r)).toFixed(2)}vmin)`,
    top: `calc(50% + ${(Math.sin(a) * Number(r)).toFixed(2)}vmin)`,
  }
}

// 反相层（.node-upright）与 .orbit 同速反向；负延迟 = orbit 已转的秒数。
// 相位只从轨道自己读：`getComputedStyle(orbit).transform` 是浏览器维护的当前值（动画进行中就是动画值），
// 反解出角度就得到秒数。原先读的是 Element.getAnimations()——那是 Chrome 84+，下限机（Chrome/78）
// 实测是 undefined（M3f 第 5 节），于是凡在轨道起转之后才挂载的节点都拿到 -0s，标签永久歪着一个常量角
//（2026-10-17 真机实拍：三个标签歪 23.58°）。computed transform 在 78 上是有的，两边都对表。
// 关键不变式：每个 key 的延迟只在首渲染算一次并缓存。CSS 里改运行中动画的 animation-delay
// 会立刻重定相位（progress = t - start + delay）——每次渲染重算会把已挂载节点整体歪掉，
// 所以已缓存的 key 永不重算，只有新节点从当前相位对表。初挂载时 orbitEl 还没 ref，
// 取 0 恰好正确：orbit 与节点在同一帧启动。
const counterDelays = new Map()
function counterDelay(key) {
  const cached = counterDelays.get(key)
  if (cached !== undefined) return cached
  // 这一句在渲染路径上（模板里的 :style 调它），所以反解函数判不了只交 NaN、绝不抛。
  // 退回 -0s：那恰好是「orbit 与节点同帧启动」的正确相位，首渲染仍然对；代价只有读不到相位时
  // 「名单后来才出现的节点」不对表，不影响点击与布局。
  const el = orbitEl.value
  const drift = orbitDriftSeconds(el ? getComputedStyle(el).transform : null, ORBIT_S)
  const delay = `-${(Number.isFinite(drift) ? drift : 0).toFixed(2)}s`
  counterDelays.set(key, delay)
  return delay
}

function pick(n) {
  clearPopover()
  store.selectPeer(n.hostname, n.source)
}

// M4b-T2：设备节点右键菜单。圈子设备 = 选中/复制虚IP/重命名（本机）/退出圈子（本机）/移出圈子（他机）；
// 局域网设备 = 选中/互联/取消互联/邀请入圈（与左键后弹出的动作条同款，右键给一条捷径）。
function onNodeMenu(e, n) {
  clearPopover()
  const items = []
  items.push({ label: '选中对话', action: () => pick(n) })
  if (n.source === 'circle') {
    items.push({ label: '复制虚 IP', action: () => copyText(state.circle.virtualIpv4) })
    if (n.hostname === state.circle.hostname) {
      items.push({ label: '设置设备名', action: () => { settings.value = true } })
      items.push({ label: '退出圈子', danger: true, action: leave })
    } else {
      // M4d（spec §2.5）：圈内对等可踢——非本机节点给「移出圈子」。成功不弹提示（回包刷新名单后
      // 该节点自己从环上消失就是反馈）；失败由 attempt 写 notice，这里不拼第二处文案。
      // 踢人跨设备且不可撤销，先弹一次确认；确认框没有「可撤回」，所以这是唯一一道闸。
      items.push({ label: '移出圈子', danger: true, action: async () => {
        if (!(await host.confirm(`把 ${n.label} 移出圈子？移除后对方不能再收发这个圈的消息。`, '移出', '取消'))) return
        store.kickPeer(n.hostname)
      } })
    }
  } else {
    items.push({ label: n.friend ? '取消互联' : '互联', disabled: busy, action: () => n.friend ? store.lanUnfriend(n.hostname) : store.lanInterconnect(n.hostname) })
    items.push({ label: '邀请入圈', disabled: busy, action: () => store.lanInvite(n.hostname) })
  }
  store.openContextMenu(e.clientX, e.clientY, items)
}
async function copyText(text, done = '') {
  if (await host.copyText(text)) {
    if (done) store.setNoticeText(done)
    return true
  }
  store.setNoticeText('没复制成：这台设备的剪贴板不可用')
  return false
}
async function copyCode() {
  await copyText(state.circle.currentCode, '匹配码已复制')
}
// M6：检查更新。结果只留在这个浮层里（latest / available / error），关掉设置就回到未查过。
async function checkUpdate() {
  await store.checkUpdate()
}
async function openUpdate() {
  await store.openUpdate()
}
// 发布说明是 Markdown，浮层里不渲染富文本（一处 HTML 注入面换不来几行字），
// 只把换行留住、超长截断；要全文去下载页。
const updateNotes = computed(() => {
  const n = state.update && state.update.info && state.update.info.notes
  if (!n) return ''
  return n.length > 280 ? `${n.slice(0, 280).trimEnd()}…` : n
})
// 帮助从设置里进：同一条点击里收设置再开帮助，两个浮层不会叠在一起。
function openHelp() {
  settings.value = false
  help.value = true
}

const selfLabel = computed(() => {
  if (state.circle.joined) return state.circle.displayName || state.circle.hostname
  return state.deviceName.trim() || 'oschat'
})
const online = computed(() => state.peers.filter((p) => p.online).length)
// M5d：这一格不再自己拼一遍求和——顶栏总数与环上角标是同一条口径（含并进来的局域网未读），
// 两处各写一遍必然漂移（节点 3、顶栏 1 那种自相矛盾的数字就是同一屏两个真相）。
const totalUnread = computed(() => unreadTotal(state))
// 波纹只在「扫描中」或「刚按了直发」时存在；scanning 的 infinite 动画永远不会发 animationend，
// 所以扫描位一清、动画自然收——不需要任何定时器来补刀。
const rippleOn = computed(() => state.lan.scanning || state.fx.__self?.kind === 'ripple')
// F-5：自我波纹必须「每按一次响一次」——两层按 fx.__self 的 seq 重挂，与节点 fx 同一纪律
// （不 keyed 时第二次 setFx 只自增数字、DOM 纹丝不动：第一段一次性动画早已结束，
// 之后的每次直发都静悄悄——U37 的「发出去了，看得见」就断了）。
// 收口挂在 delay 层（两片里后结束的那片）的 animationend 上：fx 位清掉，v-if 才撤得动层。
// scanning 占场时不收：infinite 态根本到不了 animationend，这一层是防御，不是第二套时钟。
const selfSeq = computed(() => state.fx.__self?.seq ?? 0)
function selfRippleEnd() {
  if (state.lan.scanning) return
  if (state.fx.__self?.kind === 'ripple') store.clearFx('__self')
}

// 设备名在「设置」里改：输入框 v-model=state.deviceName，失焦/回车保存
// （持久化 + 刷 LAN 播报名 + 已入圈时服务端改名 → 圈友/局域网对端都会更新它们显示的本机名）。
async function saveDeviceName() {
  const n = state.deviceName.trim()
  if (!n) return
  busy.value = true
  await store.setDeviceName(n)
  busy.value = false
}
// M3b 登记项 3：刷新匹配码（只对存着码的那台设备出现，见下面的 v-if）。成败与人话都由 store 的 attempt 单源，这里只管按钮的忙态。
async function refreshCode() {
  busy.value = true
  await store.refreshCode()
  busy.value = false
}
// 扫码加入（出码侧）：owner 端把当前匹配码编成 QR 展示；组员盘上无码（current_code=None），不出。
async function loadQr() {
  const code = state.circle.currentCode
  qrSvg.value = code ? ((await store.joinQr(code)) || '') : ''
}
watch(() => state.circle.currentCode, () => { if (circlePanel.value) void loadQr() })
watch(circlePanel, (v) => { if (v) void loadQr() })
// M4g（spec §6）：开机自启这一行只在桌面出现——判据与 start() 里那一发读的是同一个 offersAutostart，
// 界面不另建第二张平台表。位由 store 写（成功时写的是 Rust 读回来的真值），这里只管忙态。
const canAutostart = computed(() => offersAutostart(state.circle.platform))
async function toggleAutostart() {
  busy.value = true
  await store.setAutostart(!state.autostart)
  busy.value = false
}
async function create() {
  busy.value = true
  await store.createCircle(state.deviceName)
  busy.value = false
  if (state.circle.joined) circlePanel.value = false
}
async function join() {
  busy.value = true
  await store.joinCircle(codeDraft.value, state.deviceName)
  busy.value = false
  if (state.circle.joined) circlePanel.value = false
}
// 扫码加入：扫到 6 位码就直接用已存设备名入圈（名字在设置里，不在这里填）。
async function scanJoin() {
  busy.value = true
  const code = await store.scanQr()
  busy.value = false
  if (!code) return
  busy.value = true
  await store.joinCircle(code, state.deviceName)
  busy.value = false
  if (state.circle.joined) circlePanel.value = false
}
async function leave() {
  const ok = await host.confirm('确定退出圈子？退出后本机不再收发消息，可重新创建或加入圈子。', '退出', '取消')
  if (!ok) return
  busy.value = true
  await store.leaveCircle()
  busy.value = false
}

// Android BACK 的 Scene 半边：store.systemBack 先问这里，把场景自己的浮层收掉。
// 抽屉在最上层（z10），先由 store 收；这里处理同层里「后开的先收」。
function onSceneBack() {
  if (circlePanel.value) { circlePanel.value = false; return true }
  if (settings.value) { settings.value = false; return true }
  if (help.value) { help.value = false; return true }
  return false
}

// M4c-T3：键盘导航挂全局——输入框（Composer/设置）自己接 keydown，这里只在没输入在写时跑。
// 列表变动时把越界焦点拉回 -1：节点从 3 变 2 时 focusedIndex=2 不再有效，watch 兜成 -1。
onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  window.__oschatBackScene = onSceneBack
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  if (window.__oschatBackScene === onSceneBack) delete window.__oschatBackScene
})
watch(nodes, (list) => {
  if (focusedIndex.value >= list.length) focusedIndex.value = -1
})
</script>

<template>
  <section class="scene">
    <div class="dragstrip" data-tauri-drag-region></div>
    <!-- 背景极光：两张纯径向渐变慢漂移，给静止的径向布局一点「活气」。纯装饰（aria-hidden、不吃指针）。 -->
    <div class="aurora aurora-a" aria-hidden="true"></div>
    <div class="aurora aurora-b" aria-hidden="true"></div>

    <div class="stage" :class="{ 'is-paused': hovered }" @mouseover="stageOver" @mouseleave="hovered = false">
      <div class="ring"></div>

      <div ref="orbitEl" class="orbit" :style="{ animationDuration: ORBIT_S + 's' }">
        <div v-for="(n, i) in nodes" :key="n.key" class="node-arm" :style="pos(i)">
          <div class="node-upright" :style="{ animationDuration: ORBIT_S + 's', animationDelay: counterDelay(n.key) }">
            <div
              class="dev-node"
              :class="[n.source, { offline: !n.online, friend: n.friend, active: state.active === n.key, focused: i === focusedIndex }]"
              :tabindex="i === focusedIndex ? 0 : -1"
              @click="pick(n)"
              @contextmenu.prevent="onNodeMenu($event, n)"
              @mouseenter="onNodeEnter($event, n)"
              @mousemove="onNodeMove($event)"
              @mouseleave="onNodeLeave(n)"
              @focus="focusedIndex = i"
              @blur="() => { if (focusedIndex === i) focusedIndex = -1 }"
            >
              <span class="fx-slot">
                <span
                  v-if="state.fx[n.key]"
                  :key="state.fx[n.key].seq"
                  class="fx"
                  :class="state.fx[n.key].kind"
                  @animationend="store.clearFx(n.key)"
                ></span>
              </span>
              <span class="node-ball" :class="{ breath: n.online }"></span>
              <span class="node-label">{{ n.label }}</span>
              <span v-if="rttSubtitle(n.rttMs, n.online)" class="node-rtt">{{ rttSubtitle(n.rttMs, n.online) }}</span>
              <span v-if="n.unread > 0" class="badge">{{ n.unread }}</span>
            </div>
          </div>
        </div>
      </div>

      <div class="core-wrap">
        <div class="ripple" :class="{ scanning: state.lan.scanning }">
          <template v-if="rippleOn">
            <i class="ripple-layer" :key="'a' + selfSeq"></i>
            <i class="ripple-layer delay" :key="'b' + selfSeq" @animationend="selfRippleEnd"></i>
          </template>
        </div>
        <button class="core" :class="{ on: state.circle.ready }" @click="circlePanel = !circlePanel">
          <span class="core-name">{{ selfLabel }}</span>
          <span class="core-sub">{{ state.circle.joined ? (state.circle.ready ? '圈子在线' : '连接中…') : '未加入圈子' }}</span>
        </button>
      </div>
    </div>

    <!-- M4c-T4：节点悬停浮层。position: fixed 跟光标走，不随 orbit 旋转——
         按节点 key 跟踪悬停意图，避免节点从光标底下转走时误判「离开」。
         浮层本身的指针事件 pointer-events: none——光标透过浮层还在节点上，
         onNodeMove 持续更新位置、onNodeLeave 按节点生命周期收口。 -->
    <div
      v-if="popoverInfo"
      class="node-popover"
      :style="{ left: popX + 'px', top: popY + 'px' }"
    >
      <div class="row">{{ popoverInfo.hostname }}</div>
      <div class="row"><span class="muted">{{ popoverInfo.ipLabel }}</span> {{ popoverInfo.ipValue }}</div>
      <div v-if="popoverInfo.rtt" class="row"><span class="muted">RTT</span> {{ popoverInfo.rtt }}</div>
      <div v-if="popoverInfo.unread > 0" class="row"><span class="muted">未读</span> {{ popoverInfo.unread }} 条</div>
    </div>

    <div class="toolbar panel">
      <span class="brand">oschat</span>
      <template v-if="state.circle.joined">
        <span class="meta">
          <span class="dot" :class="{ on: state.circle.ready }"></span>
          <span>{{ state.circle.networkName }}</span>
          <span :title="`共 ${state.peers.length} 台设备`">{{ online }} 台在线</span>
          <span v-if="totalUnread > 0" class="badge">{{ totalUnread }}</span>
          <button v-if="state.circle.currentCode" class="code" type="button" title="点击复制匹配码" @click="copyCode">{{ state.circle.currentCode }}</button>
        </span>
      </template>
      <div class="dragfill" data-tauri-drag-region></div>
      <button :disabled="!state.circle.ready || busy" @click="store.refreshPeers()">刷新名单</button>
      <button class="primary" :disabled="state.lan.scanning" @click="store.lanScan()">
        {{ state.lan.scanning ? '扫描中…' : '扫描局域网' }}
      </button>
      <!-- M4b-T3：齿轮入口——与核心球同一条 settings 浮层，但位置在底栏右端更直觉。
           核心球保留点击开浮层（它是状态指示兼入口，两个入口指向同一个浮层不冲突）。 -->
      <button class="gear" @click="settings = !settings" :class="{ active: settings }" title="设置" aria-label="设置">
        <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="12" cy="12" r="3"></circle>
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"></path>
        </svg>
      </button>
    </div>

    <!-- 圈子面板（点中心球打开）：创建/加入/扫码（未入圈）与 圈子信息/匹配码/二维码/退圈（已入圈）。
         设置（设备名/自启/版本）在齿轮那张浮层里，与圈子动作分开。 -->
    <div v-if="circlePanel" class="scrim" @click="circlePanel = false"></div>
    <div v-if="circlePanel" class="overlay panel">
      <header>
        <span class="brand">{{ state.circle.joined ? state.circle.networkName : '圈子' }}</span>
        <button class="act" @click="circlePanel = false">收起</button>
      </header>

      <template v-if="!state.circle.joined">
        <p class="muted">创建自己的圈子，或凭另一台设备给的 6 位匹配码 / 二维码加入。设备名在「设置」里改（当前：{{ selfLabel }}）。</p>
        <p class="muted">同一个 Wi-Fi 下也能直接传，不必建圈子：在另一台上打开 oschat，点底部「扫描局域网」，再点它。</p>
        <button class="primary" :disabled="busy" @click="create">创建圈子</button>
        <div class="join-row">
          <input v-model="codeDraft" class="code-input" placeholder="6 位匹配码" :disabled="busy" @keyup.enter="join" />
          <button :disabled="busy || !codeDraft.trim()" @click="join">加入圈子</button>
        </div>
        <!-- 扫码加入：只有 Android 有相机（Kotlin 那条扫码命令）；桌面没有相机，命令是 stub，
             点了只会说「没扫到」——所以按钮按平台出现，不让桌面用户点一个注定失败的入口。 -->
        <button v-if="state.circle.platform === 'android'" :disabled="busy" @click="scanJoin">扫码加入</button>
      </template>

      <template v-else>
        <div class="kv"><span class="muted">设备名</span><span>{{ state.circle.displayName }}</span></div>
        <div class="kv"><span class="muted">主机名</span><span>{{ state.circle.hostname }}</span></div>
        <div class="kv"><span class="muted">虚 IP</span><span>{{ state.circle.virtualIpv4 }}</span></div>
        <!-- v-if 的门是「本机盘上有没有 current_code」，不是身份：M4d I6 后服务端只验 token 归属圈 + 码有效性，
     任何一台有码的设备都能刷；组员看不见这行是因为 redeem 不给它们落盘（R1）。 -->
        <div v-if="state.circle.currentCode" class="kv">
          <span class="muted">匹配码</span>
          <span class="code-row">
            <span class="code">{{ state.circle.currentCode }}</span>
            <button class="act" :disabled="busy" @click="copyCode">复制</button>
            <button class="act" :disabled="busy" @click="refreshCode">刷新匹配码</button>
          </span>
        </div>
        <!-- 扫码加入（出码侧）：SVG 由 Rust 生成（只可能来自 6 位数字，注入面为零），v-html 挂上来 -->
        <div v-if="qrSvg" style="display:flex;justify-content:center;margin:10px 0">
          <div v-html="qrSvg" style="background:#fff;border-radius:10px;padding:12px;line-height:0"></div>
        </div>
        <p v-if="qrSvg" class="muted" style="text-align:center">让要加入的设备扫这个码即可入圈。</p>
        <p class="muted">局域网设备不在圈子里也能直传：点外圈设备打开面板，头部有「互联」和「邀请入圈」。</p>
        <button class="act leave" :disabled="busy" @click="leave">退出圈子</button>
      </template>

      <p v-if="state.circle.errorCopy" class="status">{{ state.circle.errorCopy }}</p>
      <!-- F-4（spec §9）：局域网降级人话在圈状态卡片的常驻一行——circle_status.lanError 单源。 -->
      <p v-if="state.circle.lanError" class="status">{{ state.circle.lanError }}</p>
    </div>

    <!-- 怎么用（设置 → 使用说明打开）：把界面上没有文字的六个概念讲一遍，按「同网络 / 跨网络 / 门钥匙 / 关窗」分组。
         文案只说产品事实，不写平台分支——平台差异由按钮出现与否表达（如扫码只在 Android 出现）。 -->
    <div v-if="help" class="scrim" @click="help = false"></div>
    <div v-if="help" class="overlay panel help">
      <header>
        <span class="brand">怎么用</span>
        <button class="act" @click="help = false">收起</button>
      </header>

      <p class="muted">同一 Wi-Fi 下（局域网直传）</p>
      <p>两台设备都打开 oschat，在其中一台上点底部的「扫描局域网」。另一台会出现在外圈——点它、打开会话，就能发消息和文件。对方会先看到确认，同意后才收。</p>
      <p>想让它常驻内圈，在会话里点「互联」；之后不用每次扫描都重新找。点「邀请入圈」会把这台设备拉进同一个圈子。</p>

      <p class="muted">不在同一网络（圈子）</p>
      <p>一台点中间的状态球 →「创建圈子」，得到 6 位匹配码或二维码；另一台输入同一串码即可加入。圈里的设备即使暂时离线，发出去的消息也会排队，等它上线再送。</p>

      <p class="muted">匹配码</p>
      <p>匹配码是这个圈子的门钥匙。点工具栏或圈子面板里的码可复制给别人；退出圈子后，这台设备就收不到该圈的消息了。</p>

      <p class="muted">关窗口不等于退出</p>
      <p>桌面版关窗只是收进菜单栏/托盘，消息照常收；要完全退出，用托盘菜单里的「退出」。</p>
    </div>

    <!-- 设置浮层（齿轮打开）：设备名（持久、独立于圈子）/ 开机自启 / 版本。与创建/加入等圈子动作分开。
         设备名是这台机器的身份，存本地（默认主机名）；改它 = 已入圈时顺带改名，圈友与局域网对端都会更新显示名。 -->
    <div v-if="settings" class="scrim" @click="settings = false"></div>
    <div v-if="settings" class="overlay panel">
      <header>
        <span class="brand">设置</span>
        <button class="act" @click="settings = false">收起</button>
      </header>

      <div class="kv">
        <span class="muted">设备名</span>
        <span class="code-row">
          <input v-model="state.deviceName" class="name-edit" placeholder="这台设备的名字" :disabled="busy" @keyup.enter="saveDeviceName" @blur="saveDeviceName" />
        </span>
      </div>

      <!-- 开机自启：显示系统那边的真值（start() 读回来那一发），落账失败时这一位不会跟着用户点的那一下走。 -->
      <div v-if="canAutostart" class="kv">
        <span class="muted">开机自启</span>
        <span class="code-row">
          <span>{{ state.autostart ? '已开启' : '已关闭' }}</span>
          <button class="act" :disabled="busy" @click="toggleAutostart">{{ state.autostart ? '关闭' : '开启' }}</button>
        </span>
      </div>

      <!-- M4o：产品号单源（start() 那一发 app_version 回的是 Rust 的 PackageInfo）；读不到就整行不出现。
           M6：同一行右侧是检查更新——版本号与「有没有新版」是同一个问题的两半，不拆两处。 -->
      <div v-if="state.appVersion" class="kv">
        <span class="muted">版本</span>
        <span class="code-row">
          <span>{{ state.appVersion }}</span>
          <button class="act" :disabled="state.update && state.update.status === 'checking'" @click="checkUpdate">
            {{ state.update && state.update.status === 'checking' ? '检查中…' : '检查更新' }}
          </button>
        </span>
      </div>
      <p v-if="state.update && state.update.status === 'latest'" class="muted">已是最新版。</p>
      <template v-else-if="state.update && state.update.status === 'available'">
        <p class="muted">有新版本 {{ state.update.info.latest }}（当前 {{ state.update.info.current }}）。</p>
        <div class="kv">
          <span class="muted">下载</span>
          <span class="code-row"><button class="act" @click="openUpdate">打开下载页</button></span>
        </div>
        <p v-if="updateNotes" class="muted update-notes">{{ updateNotes }}</p>
      </template>
      <p v-else-if="state.update && state.update.status === 'error'" class="muted">{{ state.update.message }}</p>

      <!-- 关窗行为的说明来自 Rust：CloseRequested 里 hide 而不退出（lib.rs + desktop::hides_on_close）。
           不说这一句，第一次点 ✕ 的人以为程序没退干净、第二次点的人以为它还在跑却没入口。 -->
      <p v-if="canAutostart" class="muted">关窗口只是收进菜单栏/托盘，消息照常收；要完全退出，用托盘菜单里的「退出」。</p>

      <!-- M5e：帮助入口放回设置里。工具条上那枚「?」在径向场景外单独站着显得像多余的按钮；
           六个概念（圈子/局域网/互联/邀请/匹配码/扫描）仍需要一页文字来解释。 -->
      <div class="kv">
        <span class="muted">使用说明</span>
        <span class="code-row">
          <button class="act" @click="openHelp">怎么用</button>
        </span>
      </div>
    </div>
  </section>
</template>
