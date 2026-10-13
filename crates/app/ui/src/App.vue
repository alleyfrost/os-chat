<script setup>
import { computed, inject, ref } from 'vue'
import { unreadTotal } from './state.js'
import DeviceList from './DeviceList.vue'
import Conversation from './Conversation.vue'
import Composer from './Composer.vue'

const store = inject('store')
const state = store.state

// 顶栏的两个输入框是 P0 的「两个」（显示名 / 匹配码）。发送框的 textarea 是内容输入，不是配置面。
const name = ref('')
const code = ref('')
const busy = ref(false)

// 改名就地编辑：点 displayName 切成 input，回车提交，Esc 取消。
const editingName = ref(false)
const nameDraft = ref('')

const online = computed(() => state.peers.filter((p) => p.online).length)
const total = computed(() => state.peers.length)
const unread = computed(() => unreadTotal(state))

// 成功与否都不在这里判：命令的回包就是最新 circle_status（Task 5），失败的人话已经进 notice（Task 6 的 attempt）。
// busy 只是防连点——真正防重复装配的是 Rust 侧的 booting/has_hub（裁决 E）。
async function create() {
  busy.value = true
  await store.createCircle(name.value)
  busy.value = false
  name.value = ''
}

async function join() {
  busy.value = true
  await store.joinCircle(code.value, name.value)
  busy.value = false
  code.value = ''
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

function cancelRename() {
  editingName.value = false
}

async function leave() {
  if (!confirm('确定退出圈子？退出后本机不再收发消息，可重新创建或加入圈子。')) return
  busy.value = true
  await store.leaveCircle()
  busy.value = false
}
</script>

<template>
  <div class="shell" :data-platform="state.circle.platform || 'unknown'">
    <div v-if="state.banner" class="banner">
      <span>本机记录库损坏过，已自动重建：文件都还在，收发历史需要重新同步。</span>
      <button @click="store.dismissBanner()">知道了</button>
    </div>

    <div class="topbar">
      <template v-if="state.circle.joined">
        <span class="brand">{{ state.circle.networkName }}</span>
        <span class="meta">
          <span v-if="!editingName" class="rename-target" @click="startRename">{{ state.circle.displayName }}</span>
          <input
            v-else
            v-model="nameDraft"
            class="name-edit"
            @keyup.enter="commitRename"
            @keyup.esc="cancelRename"
            @blur="commitRename"
            ref="nameEditInput"
            autofocus
          />
          <span class="dot" :class="{ on: state.circle.ready }"></span>
          <span>在线 {{ online }}/{{ total }}</span>
          <span v-if="unread > 0" class="badge">{{ unread }}</span>
          <span v-if="state.circle.currentCode" class="code">{{ state.circle.currentCode }}</span>
        </span>
      </template>
      <template v-else>
        <span class="brand">oschat</span>
        <div class="onboard">
          <input v-model="name" class="name-input" placeholder="这台设备的名字" :disabled="busy" />
          <button class="primary" :disabled="busy || !name.trim()" @click="create">创建圈子</button>
          <input
            v-model="code"
            class="code-input"
            placeholder="6 位匹配码"
            :disabled="busy || !name.trim()"
            @keyup.enter="join"
          />
          <button :disabled="busy || !name.trim() || !code.trim()" @click="join">加入圈子</button>
        </div>
      </template>
      <div class="dragfill" data-tauri-drag-region></div>
      <button
        class="act"
        :disabled="!state.circle.ready || busy"
        @click="store.refreshPeers()"
      >刷新名单</button>
      <button
        v-if="state.circle.joined"
        class="act leave"
        :disabled="busy"
        @click="leave"
      >退出圈子</button>
    </div>

    <p v-if="state.notice" class="notice">{{ state.notice }}</p>
    <p
      v-else-if="state.circle.joined && !state.circle.ready && state.circle.errorCopy"
      class="status"
    >{{ state.circle.errorCopy }}</p>

    <div class="cols">
      <aside class="panel col-left"><DeviceList /></aside>
      <main class="panel col-main"><Conversation /></main>
      <footer class="panel col-composer"><Composer /></footer>
    </div>
  </div>
</template>
