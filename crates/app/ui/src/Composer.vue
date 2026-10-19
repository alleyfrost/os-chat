<script setup>
import { computed, inject, onBeforeUnmount, onMounted, ref } from 'vue'
import { composerHint, shouldSendOnEnter } from './state.js'

const store = inject('store')
const host = inject('host')
const state = store.state

const body = ref('')
const dropping = ref(false)
let unlisten = null

// 面板永远开在某一台设备上（M5：ALL 视图随径向场景废除），发送路由只认 activeSource 这一个位。
const isLan = computed(() => state.activeSource === 'lan')
const lanDev = computed(() => state.lan.devices.find((d) => d.hostname === state.active))
const circleReady = computed(() => state.circle.ready)

// 局域网直连的发送条件是「对方在」——离线时 dial 必然失败，与其收一条错误人话，
// 不如让按钮灰着：灰色就是「现在够不着它」，与 circle 面「没入网就灰」同一个语言。
const linkReady = computed(() => (isLan.value ? !!lanDev.value?.online : circleReady.value))

const targetLabel = computed(() => {
  const src = isLan.value ? lanDev.value : state.peers.find((p) => p.hostname === state.active)
  return src && (src.displayName || src.hostname) || state.active
})

const canSend = computed(() => linkReady.value && body.value.trim().length > 0)

// PC-9：Vue 的 `.enter` 修饰符不查 IME 状态——中文用户按 Enter 确认候选词会把没落地的
// 整段文本飞出去。改成原生 keydown，用 shouldSendOnEnter（state.js 的纯函数，判 isComposing
// 与老 Chrome 的 keyCode=229）决定是否真的发送。.prevent 也改在这条显式路径里——只在真发
// 时拦默认 Enter（换行），组态期的 Enter 不动 textarea 的任何默认行为。
function onEnterKey(e) {
  if (!shouldSendOnEnter(e)) return
  e.preventDefault()
  send()
}

async function send() {
  if (!canSend.value) return
  const text = body.value
  // 只在发成功时清草稿：失败若照清就是丢用户输入（修复轮 1 的 Important）。
  // 人话已由 attempt 进 notice（裁决 3），组件不拼第二处文案。
  const ok = isLan.value
    ? await store.lanSendText(state.active, text)
    : await store.sendText(state.active, text)
  if (ok) body.value = ''
}

async function attach() {
  if (!linkReady.value) return
  const paths = await host.pickPaths()
  if (paths.length === 0) return
  // Android 的 content:// 要先落一个真路径（M4e/M4f 的暂存），那一步在 outbox 建行**之前**，
  // 期间画面什么都不出现——大文件能空好几百毫秒，所以先给一句进行中。
  // 只在全部成功时清：失败那句人话由 attempt 写进同一个 notice，覆盖它就是盖掉报错。
  store.setNoticeText('正在准备附件…')
  let allOk = true
  // 串行，与拖拽那条循环同一裁决（F）：每个回包就是一张卡，顺序可控。
  for (const p of paths) {
    const ok = isLan.value
      ? await store.lanSendFile(state.active, p)
      : await store.sendFile(state.active, p)
    if (!ok) allOk = false
  }
  if (allOk) store.setNoticeText(null)
}

// 文案表在 state.js 的 composerHint 里（单源），组件只把四个当下状态递进去。
const hintText = computed(() =>
  composerHint({
    isLan: isLan.value,
    linkReady: linkReady.value,
    circleReady: circleReady.value,
    platform: state.circle.platform,
  }),
)

onMounted(async () => {
  unlisten = await host.onDrop(async (e) => {
    if (e.phase === 'drop') {
      dropping.value = false
      if (!linkReady.value || e.paths.length === 0) return
      // 串行：每个回包就是那一张卡（裁决 F），一次一个，upsert 顺序可控。
      for (const p of e.paths) {
        if (isLan.value) await store.lanSendFile(state.active, p)
        else await store.sendFile(state.active, p)
      }
      return
    }
    // enter / over 只在发得出去时才亮遮罩；leave 一定收。
    dropping.value = e.phase !== 'leave' && linkReady.value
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
      :disabled="!linkReady"
      :placeholder="`发给 ${targetLabel}`"
      @keydown.enter="onEnterKey"
    ></textarea>
    <div class="row">
      <button :disabled="!linkReady" @click="attach">附件…</button>
      <button class="primary" :disabled="!canSend" @click="send">发送</button>
      <span class="hint">{{ hintText }}</span>
    </div>
  </div>

  <!-- 遮罩是 position:fixed，挂在 fragment 根上没关系。若哪天给 .shell 加 transform/filter，
       fixed 的包含块会变成那个祖先（CSS 规范事实），届时把这段搬去 App.vue。 -->
  <div v-if="dropping" class="drop">松手，发给 {{ targetLabel }}</div>
</template>
