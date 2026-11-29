<script setup>
// M5 骨架：径向场景是主视图，会话是滑入抽屉。顶栏搬进了 Scene（中心浮层 + 底部工具条）。
import { computed, inject, ref, watch } from 'vue'
import { ALL, drawerTitleWithRtt, topBanner, mergedLan } from './state.js'
import Scene from './Scene.vue'
import Conversation from './Conversation.vue'
import Composer from './Composer.vue'
import ShareSheet from './ShareSheet.vue'
import ContextMenu from './ContextMenu.vue'

const store = inject('store')
const host = inject('host')
const state = store.state

// M4d 复评 N9：顶栏只有一处 banner 位置。「被移出圈子」与「记录库重建过」同时为真时只出前者，
// 判据与文案在 state.js 的 topBanner（纯函数，有 node --test 钉着），模板只做绑定。
const banner = computed(() => topBanner(state))

// M4c-T1：抽屉头给「这台机器现在活着」的反馈——把 PeerDto 的 rttMs 拼进 label。
// LanPeerDto 没有 rttMs（局域网直连不测 RTT），undefined 在 drawerTitleWithRtt 里退回纯 label。
const drawerTitle = computed(() => {
  const p = state.peers.find((x) => x.hostname === state.active)
  if (p) return drawerTitleWithRtt(p.displayName || p.hostname, p.rttMs)
  const d = state.lan.devices.find((x) => x.hostname === state.active)
  if (d) return d.displayName || d.hostname
  return state.active || ''
})

// 抽屉头部的终端下拉：不关抽屉就能切到另一台在线设备。
// 去重口径与 Scene 一致（同 hostname 以圈子面为准）；当前设备即使离线也留在列表里，
// 否则 select 的显示值会掉到别的设备上。
// M4c-T1：下拉里就把每台设备的 RTT 拼到 label——用户切之前能看见谁活着。
// M5d：一台手机的两个名字（`dev-N` 与 `lan-…`）由 state.js 的合并表收成一行——那一格不画节点，
// 下拉里也不该出现第二行；`state.active` 已经由 reducer 搬到圈子那具名字，所以这里不必再换算。
const switchOptions = computed(() => {
  const seen = new Set()
  const list = []
  for (const p of state.peers) {
    seen.add(p.hostname)
    if (p.online || p.hostname === state.active) {
      list.push({ hostname: p.hostname, source: 'circle', label: drawerTitleWithRtt(p.displayName || p.hostname, p.rttMs) })
    }
  }
  for (const d of state.lan.devices) {
    if (seen.has(d.hostname) || mergedLan(state, d)) continue
    if (d.online || d.hostname === state.active) {
      list.push({ hostname: d.hostname, source: 'lan', label: d.displayName || d.hostname })
    }
  }
  if (state.active !== null && !list.some((o) => o.hostname === state.active)) {
    list.unshift({ hostname: state.active, source: state.activeSource, label: drawerTitle.value })
  }
  return list
})

function switchTo(hostname) {
  const opt = switchOptions.value.find((o) => o.hostname === hostname)
  if (opt) store.selectPeer(opt.hostname, opt.source)
}

// M5e：局域网动作（互联/取消互联/邀请入圈）从「节点上浮出的动作条」搬进抽屉。
// 原因：那条动作条要求 state.active===n.key，而抽屉打开时 scrim 整屏盖在它的 z 下面——永远点不到；
// 右键菜单在触屏上又不可靠。抽屉头与「打开会话」是同一次点击的结果，这里放动作才真的可达。
const activeLan = computed(() => {
  if (state.activeSource !== 'lan') return null
  return state.lan.devices.find((d) => d.hostname === state.active) || null
})
// 会话顶部那格「对方现在在不在」：打开会话时最该知道的一件事，原来只藏在名字后面的灰字里。
// 圈子面用 peers 快照（带 rttMs），直连面用 lan.devices（没有 RTT，只报在线/离线）；
// active 不在任何一边（刚被踢/刚掉线且快照已清）时按离线画，别留一格空白。
const activeOnline = computed(() => {
  if (activeLan.value) return !!activeLan.value.online
  const p = state.peers.find((x) => x.hostname === state.active)
  return !!(p && p.online)
})
const activeStatus = computed(() => {
  if (activeLan.value) return activeLan.value.online ? '直连 · 在线' : '直连 · 离线'
  const p = state.peers.find((x) => x.hostname === state.active)
  if (!p) return '离线'
  if (!p.online) return '离线'
  return p.rttMs == null ? '在线' : `在线 · ${p.rttMs}ms`
})
const lanBusy = ref(false)
async function toggleFriend(d) {
  if (lanBusy.value) return
  lanBusy.value = true
  try {
    if (d.friend) await store.lanUnfriend(d.hostname)
    else await store.lanInterconnect(d.hostname)
  } finally {
    lanBusy.value = false
  }
}
async function inviteLan(d) {
  if (lanBusy.value) return
  lanBusy.value = true
  try {
    await store.lanInvite(d.hostname)
  } finally {
    lanBusy.value = false
  }
}

// 历史记录管理：入口放在抽屉头（会话内最常想「清掉这些」的地方）。
// 三条动作都先 confirm；删除是软删行 + 删 blob（store 层做），所以提示里把「不可恢复」说死。
async function clearInboxFor(peer) {
  const where = peer ? '这个会话收到的消息' : '全部收到的消息'
  if (!(await host.confirm(`删除${where}？图片和文件也会从本机缓存删掉，之后不能再另存。`, '删除', '取消'))) return
  const n = await store.clearInbox(peer)
  if (n >= 0) store.setNoticeText(n > 0 ? `已删除 ${n} 条消息` : '没有可删除的消息')
}

async function clearSentHistory() {
  if (!(await host.confirm('清除已送达和失败的发送记录？排队中和发送中的不受影响。', '清除', '取消'))) return
  const n = await store.clearOutbox()
  if (n >= 0) store.setNoticeText(n > 0 ? `已清除 ${n} 条发送记录` : '没有可清除的发送记录')
}

// 菜单挂在按钮下方：用点击点而不是鼠标位置，键盘触发时也有落点。
function onHistoryMenu(e) {
  const rect = e.currentTarget.getBoundingClientRect()
  const items = []
  if (state.active !== ALL) {
    items.push({ label: '删除本会话收到的消息', danger: true, action: () => clearInboxFor(state.active) })
  }
  items.push({ label: '删除全部收到的消息', danger: true, action: () => clearInboxFor(null) })
  items.push({ label: '清除已送达/失败的发送记录', action: clearSentHistory })
  store.openContextMenu(rect.left, rect.bottom + 6, items)
}

// 确认门的串行队列：一次只弹一个系统 confirm。
// 只 watch length 会漏：a 弹窗开着时 b 进来，这轮 watch 被 draining 闸挡掉；
// 而外层 while 在答完 a 后还会复查队列，b 会被同一轮接住——复查与清闸在同一个同步段里，
// JS 单线程保证中间插不进第三个入口。
let draining = false
async function drainPending() {
  if (draining) return
  draining = true
  while (state.pending.length) {
    const p = state.pending[0]
    const label = p.kind === 'text' ? `文本 ${p.size} 字节` : `文件 ${p.name || '未命名'}`
    const ok = await host.confirm(`${p.disp}（局域网）想发给你${label}，接受吗？`, '接受', '拒绝')
    await store.resolvePending(p.id, ok)
  }
  draining = false
}
watch(() => state.pending.length, (n) => { if (n > 0) void drainPending() })

// 邀请的两个前置拦截都用本地事实（在不在圈、填没填名），各给一条出路；
// 只有那句 confirm 本体让 6 位码第二次（也是唯一一次）跨 IPC——不落日志、不进存储（spec §5.4）。
watch(
  () => state.invite,
  async (inv) => {
    if (!inv) return
    if (state.circle.joined) {
      store.dismissInvite()
      store.setNoticeText('你已经在一个圈子里了，先退出再接受邀请')
      return
    }
    const name = state.deviceName.trim()
    if (!name) {
      store.dismissInvite()
      store.setNoticeText('先到设置里设个设备名再接受邀请')
      return
    }
    const ok = await host.confirm(`${inv.disp} 邀请你加入圈子「${inv.networkName}」，接受后自动入圈。`, '接受', '拒绝')
    store.dismissInvite()
    if (ok) await store.joinCircle(inv.code, name)
  },
)
</script>

<template>
  <!-- drawer-open 与下面那张 scrim / 那个 aside 用的是同一个位（state.active !== null），不是第二个状态。
       M3g：窄屏「抽屉开着就收掉底栏」原先写在 CSS 里（.shell:has(.panel-drawer)），:has() 在下限机
       整条规则不进 CSSOM ⇒ 改成绑类，glass.css 那条 @media 读 .shell.drawer-open。 -->
  <div class="shell" :class="{ 'drawer-open': state.active !== null }" :data-platform="state.circle.platform || 'unknown'">
    <!-- M4d：一条 banner 位置，两种真相（spec §2.5 + 复评 N9）。被踢 banner 需要用户 ack
         （点「我知道了」清位），不是会自动消退的瞬态提示；EV_KICKED 走 kicked 而非 notice，
         与后端主动通知/用户动作失败的 UI 路径分开。 -->
    <div v-if="banner" class="banner">
      <span>{{ banner.text }}</span>
      <button @click="banner.kind === 'kicked' ? store.dismissKicked() : store.dismissBanner()">{{ banner.label }}</button>
    </div>

    <Scene />

    <!-- M3c：分享意图的「要发给谁」。z 11/12 压在抽屉(10)之上、既有浮层(20)之下。 -->
    <ShareSheet />

    <!-- 点外部关抽屉：窄屏那 30px 场景边就是这条出口（z 9 在抽屉 10 之下、浮层 8 之上）。 -->
    <div v-if="state.active !== null" class="scrim scrim--drawer" @click="store.closePanel()"></div>
    <aside v-if="state.active !== null" class="panel-drawer">
      <header class="drawer-head">
        <select class="drawer-switch" :value="state.active" @change="switchTo($event.target.value)">
          <option v-for="o in switchOptions" :key="o.hostname" :value="o.hostname">
            {{ o.label }}{{ o.source === 'lan' ? '（局域网）' : '' }}
          </option>
        </select>
        <span
          class="chip state-chip"
          :class="activeOnline ? 'on' : 'off'"
          :title="state.activeSource === 'lan' ? '局域网直连' : '圈子连接'"
        ><i class="dot"></i>{{ activeStatus }}</span>
        <button class="act more" title="历史记录" aria-label="历史记录" @click="onHistoryMenu($event)">⋯</button>
        <button class="act close" @click="store.closePanel()">关闭</button>
      </header>
      <!-- LAN 的两个动作：独立一行放在头下，而不是塞进头部——窄屏 88vw 的头部已有
           下拉(55%) + chip + 关闭，再塞两枚按钮会横向挤爆。 -->
      <div v-if="activeLan" class="drawer-acts">
        <button class="act" :disabled="lanBusy" @click="toggleFriend(activeLan)">{{ activeLan.friend ? '取消互联' : '互联' }}</button>
        <button class="act" :disabled="lanBusy" @click="inviteLan(activeLan)">邀请入圈</button>
      </div>
      <main class="panel drawer-body"><Conversation /></main>
      <footer class="panel drawer-foot"><Composer /></footer>
    </aside>

    <p v-if="state.notice" class="notice">{{ state.notice }}</p>
    <p
      v-else-if="state.circle.joined && !state.circle.ready && state.circle.errorCopy"
      class="status"
    >{{ state.circle.errorCopy }}</p>
    <!-- F-4（spec §9）：局域网面降级的人话常驻状态区——circle_status 的 lanError 是它的唯一出界通道。
         notice 与装配错误各占前一位，都不在场时才轮到它（同一时刻只说一句最该说的话）。 -->
    <p v-else-if="state.circle.lanError" class="status">{{ state.circle.lanError }}</p>

    <!-- M4b-T2：全局右键菜单浮层。z 30 压在所有面板之上。 -->
    <ContextMenu :menu="state.contextMenu" @close="store.closeContextMenu()" />
  </div>
</template>
