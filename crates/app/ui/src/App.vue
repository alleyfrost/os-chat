<script setup>
import { inject } from 'vue'

const store = inject('store')
</script>

<template>
  <div class="shell" :data-platform="store.state.circle.platform || 'unknown'">
    <p v-if="!store.state.booted">加载中…</p>
    <template v-else>
      <p>{{ store.state.circle.joined ? store.state.circle.networkName : '还没入网' }}</p>
      <p>{{ store.state.peers.length }} 台设备 · {{ store.state.inbox.length }} 条收件 · {{ store.state.outbox.length }} 条发件</p>
      <p v-if="store.state.notice" class="notice">{{ store.state.notice }}</p>
    </template>
  </div>
</template>

<style scoped>
.shell { height: 100%; display: grid; place-items: center; gap: 4px; font-size: 13px; }
.notice { color: var(--danger); }
</style>
