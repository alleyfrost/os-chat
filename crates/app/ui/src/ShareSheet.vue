<script setup>
// M3c 分享面（spec §3）：分享面板进来的是「意图」，收件人必须由用户点定——这一面绝不自动发。
// 目标只列圈内在线设备（state.peers 里 online 的那些）；局域网直发是另一条线，
// 分享走的是圈子那条既有传输（send_text / send_file），所以不把 lan 设备混进来。
import { computed, inject } from 'vue'
import { shareSummary } from './state.js'
import { formatSize } from './format.js'

const store = inject('store')
const state = store.state

const targets = computed(() =>
  state.peers
    .filter((p) => p.online)
    .map((p) => ({ hostname: p.hostname, label: p.displayName || p.hostname })),
)
const summary = computed(() => shareSummary(state.share))

async function send(hostname) {
  await store.shareSend(hostname)
}
</script>

<template>
  <template v-if="state.share">
    <!-- 遮罩沿用页面既有的 .scrim 配方（同 App.vue 抽屉那对 scrim / scrim--drawer），
         只用 .scrim--share 叠一层 z-index 11，不另造近似色值。 -->
    <div class="scrim scrim--share" @click="store.dismissShare()"></div>
    <section class="panel share-sheet" aria-label="要发给谁">
      <header>
        <h2>要发给谁</h2>
        <button class="act close" @click="store.dismissShare()">取消</button>
      </header>
      <p class="share-summary">{{ summary }}</p>
      <ul v-if="state.share.files.length" class="share-files">
        <li v-for="f in state.share.files" :key="f.path">
          <span class="name">{{ f.name }}</span>
          <span class="size">{{ formatSize(f.size) }}</span>
        </li>
      </ul>
      <!-- 失败句必须在面里显示：send 没成时意图留着、弹层不关，而页面根上那条 .notice 落在
           视口底部——正好被这张带安全区的 sheet 盖住，scrim 又把它压暗。用户点完按钮
           只看到「弹层没关」，那就是界面上的静默失败。这一面只读不写：state.notice 只在
           store 一处写定（一次动作一处文案，裁决 3 的口径），这里只是同一句人话的第二个视图。 -->
      <p v-if="state.notice" class="share-notice">{{ state.notice }}</p>
      <p v-if="targets.length === 0" class="share-empty">圈里没有在线的设备——等它上线，或先取消这次分享。</p>
      <div v-else class="share-targets">
        <button v-for="t in targets" :key="t.hostname" class="act" @click="send(t.hostname)">
          {{ t.label }}
        </button>
      </div>
    </section>
  </template>
</template>
