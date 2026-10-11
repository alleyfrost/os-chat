<script setup>
import { onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'

const phase = ref('加载中…')

onMounted(async () => {
  try {
    phase.value = await invoke('circle_status_placeholder')
  } catch (e) {
    phase.value = String(e)
  }
})
</script>

<template>
  <div class="shell">{{ phase }}</div>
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
