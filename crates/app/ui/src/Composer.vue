<script setup>
import { computed, inject, onBeforeUnmount, onMounted, ref } from 'vue'
import { ALL } from './state.js'

const store = inject('store')
const host = inject('host')
const state = store.state

const body = ref('')
const dropping = ref(false)
let unlisten = null

const targetLabel = computed(() => {
  if (state.active === ALL) return '全部设备'
  const p = state.peers.find((x) => x.hostname === state.active)
  return p ? p.displayName || p.hostname : state.active
})

// 未 ready 时禁用发送而不是让它「排队」：Plan A 的离线排队是**对端**离线（outbox 由在跑的
// ShareServer/Outbox 驱动），本机没入网时那个驱动根本不存在，排进去的行只会等到下次装配才被冲。
const canSend = computed(() => state.circle.ready && body.value.trim().length > 0)

async function send() {
  if (!canSend.value) return
  const text = body.value
  const ok = await store.sendText(state.active, text)
  // 只在发成功时清草稿：sendText 走 attempt 咽掉 reject（人话已进 notice，组件不拼第二处文案，裁决 3），
  // 失败若照清就是丢用户输入——修复轮 1 的 Important。失败时光标/文本留在原地。
  if (ok) body.value = ''
}

async function attach() {
  if (!state.circle.ready) return
  const path = await host.pickPath()
  if (path) await store.sendFile(state.active, path)
}

onMounted(async () => {
  unlisten = await host.onDrop(async (e) => {
    if (e.phase === 'drop') {
      dropping.value = false
      if (!state.circle.ready || e.paths.length === 0) return
      // 串行：每个 sendFile 的回包就是那几张卡（裁决 F），一次一个，upsert 顺序可控。
      for (const p of e.paths) await store.sendFile(state.active, p)
      return
    }
    // enter / over 只在发得出去时才亮遮罩；leave 一定收。
    dropping.value = e.phase !== 'leave' && state.circle.ready
  })
})

onBeforeUnmount(() => {
  if (unlisten) unlisten()
})
</script>

<template>
  <div class="composer">
    <textarea
      v-model="body"
      :disabled="!state.circle.ready"
      :placeholder="`发给 ${targetLabel}`"
      @keydown.meta.enter.prevent="send"
      @keydown.ctrl.enter.prevent="send"
    ></textarea>
    <div class="row">
      <button :disabled="!state.circle.ready" @click="attach">附件…</button>
      <button class="primary" :disabled="!canSend" @click="send">发送</button>
      <span class="hint">{{ state.circle.ready ? '⌘/Ctrl + Enter 发送，文件可直接拖进窗口' : '还没连上圈子' }}</span>
    </div>
  </div>

  <!-- 遮罩是 position:fixed，挂在 fragment 根上没关系。若哪天给 .shell 加 transform/filter，
       fixed 的包含块会变成那个祖先（CSS 规范事实），届时把这段搬去 App.vue。 -->
  <div v-if="dropping" class="drop">松手，发给 {{ targetLabel }}</div>
</template>
