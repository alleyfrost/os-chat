<script setup>
import { computed, inject } from 'vue'
import { ALL, unreadTotal } from './state.js'
import { formatRtt } from './format.js'

const store = inject('store')
const state = store.state

// 首项「全部设备」（spec §7）。它的「在线」是「组里有没有活的设备」，不是自己的状态——
// 绿点在这一行上表示「现在发得出」，这才是 all 视图里该说的话。
const rows = computed(() => [
  {
    peer: ALL,
    label: '全部设备',
    online: state.peers.some((p) => p.online),
    rtt: null,
    unread: unreadTotal(state),
  },
  ...state.peers.map((p) => ({
    peer: p.hostname,
    label: p.displayName || p.hostname,
    online: p.online,
    rtt: p.rttMs,
    unread: p.unread,
  })),
])

const emptyCopy = computed(() => {
  if (!state.circle.joined) return '还没有圈子。在上方起个名字，或填另一台设备的匹配码。'
  if (!state.circle.ready) return '正在连接圈子…'
  return '圈子里还没有别的设备。新设备入网后几秒内就会出现在这里，也可以点「刷新名单」。'
})
</script>

<template>
  <div v-if="state.circle.joined && state.peers.length > 0" class="devs">
    <button
      v-for="r in rows"
      :key="r.peer"
      class="dev"
      :class="{ active: state.active === r.peer }"
      @click="store.select(r.peer)"
    >
      <span class="dot" :class="{ on: r.online }"></span>
      <span class="dev-name">{{ r.label }}</span>
      <span class="dev-rtt">{{ r.rtt == null ? '' : formatRtt(r.rtt) }}</span>
      <span v-if="r.unread > 0" class="badge">{{ r.unread }}</span>
      <span v-else></span>
    </button>
  </div>
  <p v-else class="empty">{{ emptyCopy }}</p>
</template>
