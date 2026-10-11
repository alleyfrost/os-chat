<script setup>
import { onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'

const joined = ref(false)
const ready = ref(false)
const errorCopy = ref('')

onMounted(async () => {
  try {
    const d = await invoke('circle_status')
    joined.value = d.joined
    ready.value = d.ready
    errorCopy.value = d.errorCopy ?? ''
  } catch (e) {
    errorCopy.value = String(e)
  }
})
</script>

<template>
  <div class="shell">
    {{ errorCopy || (ready ? '已连上圈子' : joined ? '正在连接…' : '还没有圈子') }}
  </div>
</template>

<style scoped>
.shell {
  height: 100%;
  display: grid;
  place-items: center;
  font-size: 13px;
  letter-spacing: 0.04em;
}
</style>
