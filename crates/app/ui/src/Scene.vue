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

const settings = ref(false)
const codeDraft = ref('')
const editingName = ref(false)
const nameDraft = ref('')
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
  store.selectPeer(n.hostname, n.source)
}

// M4b-T2：设备节点右键菜单。圈子设备 = 选中/复制虚IP/重命名（本机）/退出圈子（本机）/移出圈子（他机）；
// 局域网设备 = 选中/互联/取消互联/邀请入圈（与左键后弹出的动作条同款，右键给一条捷径）。
function onNodeMenu(e, n) {
  const items = []
  items.push({ label: '选中对话', action: () => pick(n) })
  if (n.source === 'circle') {
    items.push({ label: '复制虚 IP', action: () => copyText(state.circle.virtualIpv4) })
    if (n.hostname === state.circle.hostname) {
      items.push({ label: '重命名本机', action: startRename })
      items.push({ label: '退出圈子', danger: true, action: leave })
    } else {
      // M4d（spec §2.5）：圈内对等可踢——非本机节点给「移出圈子」。成功不弹提示（回包刷新名单后
      // 该节点自己从环上消失就是反馈）；失败由 attempt 写 notice，这里不拼第二处文案。
      items.push({ label: '移出圈子', danger: true, action: () => store.kickPeer(n.hostname) })
    }
  } else {
    items.push({ label: n.friend ? '取消互联' : '互联', disabled: busy, action: () => n.friend ? store.lanUnfriend(n.hostname) : store.lanInterconnect(n.hostname) })
    items.push({ label: '邀请入圈', disabled: busy, action: () => store.lanInvite(n.hostname) })
  }
  store.openContextMenu(e.clientX, e.clientY, items)
}
async function copyText(text) {
  try { await navigator.clipboard.writeText(text) } catch (e) { /* 忽略：非安全上下文或无权限 */ }
}

const selfLabel = computed(() => {
  if (state.circle.joined) return state.circle.displayName || state.circle.hostname
  return state.onboardName.trim() || 'oschat'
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

function startRename() {
  nameDraft.value = state.circle.displayName
  editingName.value = true
}
async function commitRename() {
  editingName.value = false
  const draft = nameDraft.value.trim()
  if (draft && draft !== state.circle.displayName) {
    busy.value = true
    await store.renameDevice(draft)
    busy.value = false
  }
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
watch(() => state.circle.currentCode, () => { if (settings.value) void loadQr() })
watch(settings, (v) => { if (v) void loadQr() })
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
  await store.createCircle(state.onboardName)
  busy.value = false
  if (state.circle.joined) settings.value = false
}
async function join() {
  busy.value = true
  await store.joinCircle(codeDraft.value, state.onboardName)
  busy.value = false
  if (state.circle.joined) settings.value = false
}
// 扫码加入：先扫码拿 6 位码（取消/非加入码则空串）。扫码本身不依赖设备名——
// 若还没填名字，扫到后把码填进手输框、光标落到名字框（填完名字点「加入圈子」即可），避免「点扫码没反应」。
async function scanJoin() {
  busy.value = true
  const code = await store.scanQr()
  busy.value = false
  if (!code) return
  if (!state.onboardName.trim()) {
    codeDraft.value = code
    const el = document.querySelector('.name-input')
    if (el) el.focus()
    return
  }
  busy.value = true
  await store.joinCircle(code, state.onboardName)
  busy.value = false
  if (state.circle.joined) settings.value = false
}
async function leave() {
  const ok = await host.confirm('确定退出圈子？退出后本机不再收发消息，可重新创建或加入圈子。', '退出', '取消')
  if (!ok) return
  busy.value = true
  await store.leaveCircle()
  busy.value = false
}

// M4c-T3：键盘导航挂全局——输入框（Composer/设置）自己接 keydown，这里只在没输入在写时跑。
// 列表变动时把越界焦点拉回 -1：节点从 3 变 2 时 focusedIndex=2 不再有效，watch 兜成 -1。
onMounted(() => { window.addEventListener('keydown', onKeydown) })
onBeforeUnmount(() => { window.removeEventListener('keydown', onKeydown) })
watch(nodes, (list) => {
  if (focusedIndex.value >= list.length) focusedIndex.value = -1
})
</script>

<template>
  <section class="scene">
    <div class="dragstrip" data-tauri-drag-region></div>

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

              <div v-if="n.source === 'lan' && state.active === n.key && state.activeSource === 'lan'" class="node-acts" @click.stop>
                <button v-if="!n.friend" :disabled="busy" @click="store.lanInterconnect(n.hostname)">互联</button>
                <button v-else :disabled="busy" @click="store.lanUnfriend(n.hostname)">取消互联</button>
                <button :disabled="busy" @click="store.lanInvite(n.hostname)">邀请入圈</button>
              </div>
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
        <button class="core" :class="{ on: state.circle.ready }" @click="settings = !settings">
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
          <span>在线 {{ online }}/{{ state.peers.length }}</span>
          <span v-if="totalUnread > 0" class="badge">{{ totalUnread }}</span>
          <span v-if="state.circle.currentCode" class="code">{{ state.circle.currentCode }}</span>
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

    <!-- 点外部收起：遮罩只在这张浮层开着时存在，点击即关（原生 AlertDialog 本来就有这条，DOM 浮层补齐）。 -->
    <div v-if="settings" class="scrim" @click="settings = false"></div>
    <div v-if="settings" class="overlay panel">
      <header>
        <span class="brand">{{ state.circle.joined ? state.circle.networkName : 'oschat' }}</span>
        <button class="act" @click="settings = false">收起</button>
      </header>

      <template v-if="!state.circle.joined">
        <p class="muted">给这台设备起个名字，然后创建自己的圈子，或凭另一台设备给的 6 位匹配码加入它的圈子。</p>
        <input v-model="state.onboardName" class="name-input" placeholder="这台设备的名字" :disabled="busy" />
        <button class="primary" :disabled="busy || !state.onboardName.trim()" @click="create">创建圈子</button>
        <div class="join-row">
          <input v-model="codeDraft" class="code-input" placeholder="6 位匹配码" :disabled="busy || !state.onboardName.trim()" @keyup.enter="join" />
          <button :disabled="busy || !state.onboardName.trim() || !codeDraft.trim()" @click="join">加入圈子</button>
        </div>
        <!-- 扫码加入：手机拉起相机扫另一台设备的二维码；桌面无相机（命令走 stub，点了会提示没扫到）。
             与名字解耦：没填名字也能扫，扫到后把码填进上面的手输框并把光标落到名字框。 -->
        <button :disabled="busy" @click="scanJoin">扫码加入</button>
      </template>

      <template v-else>
        <div class="kv">
          <span class="muted">显示名</span>
          <template v-if="!editingName">
            <span class="rename-target" @click="startRename">{{ state.circle.displayName }}</span>
          </template>
          <input v-else v-model="nameDraft" class="name-edit" @keyup.enter="commitRename" @keyup.esc="editingName = false" @blur="commitRename" autofocus />
        </div>
        <div class="kv"><span class="muted">主机名</span><span>{{ state.circle.hostname }}</span></div>
        <div class="kv"><span class="muted">虚 IP</span><span>{{ state.circle.virtualIpv4 }}</span></div>
        <!-- v-if 的门是「本机盘上有没有 current_code」，不是身份：M4d I6 后服务端只验 token 归属圈 + 码有效性，
     任何一台有码的设备都能刷；组员看不见这行是因为 redeem 不给它们落盘（R1）。 -->
        <div v-if="state.circle.currentCode" class="kv">
          <span class="muted">匹配码</span>
          <span class="code-row">
            <span class="code">{{ state.circle.currentCode }}</span>
            <button class="act" :disabled="busy" @click="refreshCode">刷新匹配码</button>
          </span>
        </div>
        <!-- 扫码加入（出码侧）：SVG 由 Rust 生成（只可能来自 6 位数字，注入面为零），v-html 挂上来 -->
        <div v-if="qrSvg" style="display:flex;justify-content:center;margin:10px 0">
          <div v-html="qrSvg" style="background:#fff;border-radius:10px;padding:12px;line-height:0"></div>
        </div>
        <p v-if="qrSvg" class="muted" style="text-align:center">让要加入的设备扫这个码即可入圈。</p>
        <p class="muted">局域网设备不在圈子里也能直传：点外圈的设备开面板，那里有「互联」和「邀请入圈」。</p>
        <button class="act leave" :disabled="busy" @click="leave">退出圈子</button>
      </template>

      <!-- M4g（spec §6）：开机自启。显示的是系统那边的真值（start() 读回来那一发），
           按钮文字是「点下去会做什么」——落账失败时这一位不会跟着用户点的那一下走。
           M4r：这一行原先在 joined 分支里，于是「要开自启得先入圈」。常驻与入圈是两件事，
           刚装好还没入圈的那台机器恰恰是要登录后自己起来的那台。守卫仍是 canAutostart（平台判据），
           而 platform 在 circle_status 里取的是编译目标、joined=false 时同样有值（dto.rs:115），
           所以搬出来就够，不需要给平台串另开一条 IPC。 -->
      <div v-if="canAutostart" class="kv">
        <span class="muted">开机自启</span>
        <span class="code-row">
          <span>{{ state.autostart ? '已开启' : '已关闭' }}</span>
          <button class="act" :disabled="busy" @click="toggleAutostart">{{ state.autostart ? '关闭' : '开启' }}</button>
        </span>
      </div>

      <!-- M4o：产品号只有一处源——start() 那一发 app_version 回的是 Rust 的 PackageInfo，
           与 Info.plist / APK 的 versionName 同一个数；读不到就整行不出现，界面上不留空的版本号。
           M4q：这一行在浮层的**公共尾**，不在 joined 分支里。版本号是包自带的属性，跟这台设备
           有没有入网无关；而未入网 / 入网失败恰恰是最需要说得出「我装的是哪一版」的那两屏。 -->
      <div v-if="state.appVersion" class="kv"><span class="muted">版本</span><span>{{ state.appVersion }}</span></div>

      <p v-if="state.circle.errorCopy" class="status">{{ state.circle.errorCopy }}</p>
      <!-- F-4（spec §9）：局域网降级人话在圈状态卡片的常驻一行——circle_status.lanError 单源。 -->
      <p v-if="state.circle.lanError" class="status">{{ state.circle.lanError }}</p>
    </div>
  </section>
</template>
