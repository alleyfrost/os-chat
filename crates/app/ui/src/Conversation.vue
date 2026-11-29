<script setup>
import { computed, inject, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { ALL, timeline, progressOf, needsUpgrade, displayOf } from './state.js'
import { formatSize, formatStamp, formatProgress } from './format.js'

const store = inject('store')
const host = inject('host')
const state = store.state

const items = computed(() => timeline(state))

// 状态词是**界面标签**（spec §9 的三态），不是 ShareToken 那张错误文案表；
// 失败那半句的人话只来自 Rust 下发的 errorCopy（裁决 3），这里不翻译 token。
const LABEL = { queued: '排队中', sending: '发送中', delivered: '已送达', failed: '失败' }
// M5 直发卡片（dir 'direct'）：'sent' 是对端确认门的 ack，不是 outbox 的 delivered——画面上共用绿色。
// 'queued' 是前端补的一层（对方离线、挂起等它上线），与 outbox 的排队同一个词，用户不必学两套说法。
const DLABEL = { sending: '发送中', queued: '排队中', sent: '已送达', failed: '失败' }
const chipText = (row, dir) => {
  if (row.state === 'failed' && row.errorCopy) return `失败：${row.errorCopy}`
  const table = dir === 'direct' ? DLABEL : LABEL
  return table[row.state] ?? row.state
}
// 绿色那档两个面都归到 .chip.delivered：CSS 不认 'sent' 这个词，界面上也不该认。
const chipClass = (row) => (row.state === 'sent' || row.state === 'delivered' ? 'delivered' : row.state)

const sizeOf = (it) => (it.dir === 'in' ? it.row.size : it.row.totalSize)
// 百分比串只住 format.js：这里要的是 CSS 宽度，所以直接取它的产物（同一个单源）。
const barWidth = (row) => formatProgress(progressOf(row) ?? 0)

// 图片预览：只对「收到且是图片且还有缓存文件」的行发起一次请求。值三种状态——
// undefined 没问过、null 正在读、'' 读不出来/超上限（退回文件卡片）。
// 数据来自 store 的 imageOf（Rust 从库里 blob 现读、编成 data URL），**不产生第二份磁盘副本**；
// 点图片或右键「另存到…」才真正写用户选的磁盘位置。
const images = reactive({})
function ensureImage(it) {
  const row = it.row
  if (it.dir !== 'in' || !row.isImage || !row.hasBlob) return
  if (images[row.id] !== undefined) return
  images[row.id] = null
  store.imageOf(row.id).then((src) => {
    images[row.id] = src || ''
  })
}
watch(items, (list) => { for (const it of list) ensureImage(it) }, { immediate: true })
const imageOfRow = (it) => images[it.row.id]
const imageReady = (it) => typeof imageOfRow(it) === 'string' && imageOfRow(it) !== ''
const imageLoading = (it) => imageOfRow(it) === null

// 同一台机器有两个名字（圈子那具与局域网那具），ALL 视图里要显成同一个：先过 state.js 的合并表
// 换成圈子名单里的那位，换不到才交回行自己带的名字——前端不发明名字。
function who(it) {
  const r = it.row
  if (it.dir === 'in') return displayOf(state, r.fromHostname, r.fromDisplay)
  return displayOf(state, r.target, r.target)
}

// 队列里的发件项没有 sentAt（Task 6 的 timeline 把它排到最后），所以「待发送」而不是时间。
// 直发卡片只有本地发送时刻（ts）——直发没有服务端送达回执的时间戳可给。
function stampOf(it) {
  if (it.dir === 'in') return formatStamp(it.row.receivedAt)
  if (it.dir === 'direct') return formatStamp(it.row.ts)
  return it.row.sentAt ? formatStamp(it.row.sentAt) : '待发送'
}

// raw 只给摘要：整段 meta_json 可能很长，会话流不是十六进制查看器（spec §7「显示原文摘要」）。
function snippet(raw) {
  const s = String(raw ?? '')
  return s.length > 160 ? `${s.slice(0, 160)}…` : s
}

async function saveAs(row) {
  // M3c（spec §5.1）：出口形态由 Rust 的 saveMode 决定，前端不判平台、不写文案（裁决 3）。
  // media → save_to_media（成品句上屏）；dialog → 保存面板 + save_to；null → 一句兜底。
  if (state.circle.saveMode === 'media') {
    await store.saveToMedia(row.id, (copy) => store.setNoticeText(copy))
    return
  }
  if (state.circle.saveMode === 'dialog') {
    const dest = await host.chooseDest(row.fileName || row.id)
    if (dest) await store.saveTo(row.id, dest)
    return
  }
  store.setNoticeText('这台设备没有可用的另存出口')
}

async function removeOne(it) {
  if (await host.confirm('删除这条消息？', '删除', '取消')) await store.remove(it.row.id)
}
// M4b-T1：取消/删除出站。queued/failed=「取消」（不发了），delivered=「删除」（记录也不要了）。
// 后端都是 outbox_cancel——删行。确认框只在 delivered 态弹（已送达的删了就没了），queued/failed 直接执行。
async function cancelOut(row) {
  if (row.state === 'delivered') {
    if (!(await host.confirm('删除这条已送达的消息记录？', '删除', '取消'))) return
  }
  await store.cancel(row.id, row.target)
}

// M5e：切会话/来新消息时贴底。只在用户本来就在底部附近时才滚——正在上翻历史时不抢视口
// （80px 阈值：接近底部的人多半还想跟新消息，已经翻上去的人多半在读旧消息）。
const streamEl = ref(null)
const stick = ref(true)
function scrollToBottom() {
  const el = streamEl.value
  if (el) el.scrollTop = el.scrollHeight
}
function onScroll() {
  const el = streamEl.value
  if (!el) return
  stick.value = el.scrollHeight - el.scrollTop - el.clientHeight < 80
}
const lastKey = computed(() => (items.value.length ? items.value[items.value.length - 1].key : ''))
// 贴底要做三次，不是不信任 nextTick，而是三种时机的竞速：
//   ① nextTick：这一帧的 DOM 补丁落完之后，读 scrollHeight 才是新内容的；
//   ② rAF：WebView 的布局在下一帧才定稿（长会话首批气泡一次挂上来时尤其明显）；
//   ③ 300ms：抽屉还有 280ms 的滑入动画，动画期间个别引擎量到的滚动高度会差一截。
// 后两次都加 `stick` 守卫：用户在这 300ms 里自己往上翻了，就不许再把他拽回底部。
function settleBottom() {
  scrollToBottom()
  requestAnimationFrame(() => { if (stick.value) scrollToBottom() })
  setTimeout(() => { if (stick.value) scrollToBottom() }, 300)
}
// 切会话：这是「换一页」，必须从最新一条开始，所以无条件贴底并重置亲底位。
watch(
  () => state.active,
  async () => {
    stick.value = true
    await nextTick()
    settleBottom()
  },
  { flush: 'post' },
)
// 同一会话里来新消息/发出新消息：只在你本来就贴着底部时跟过去，上翻读历史时不抢视口。
watch(lastKey, async () => {
  await nextTick()
  if (stick.value) scrollToBottom()
})
onMounted(async () => {
  await nextTick()
  settleBottom()
  // Android BACK 的 JS 半边：多选优先于关抽屉。注册在 window 上是因为 systemBack 活在 store 里，
  // 而选择状态只属于这个组件——不想为了一个布尔把选择状态搬进全局 state。
  window.__oschatConvBack = () => {
    if (!selecting.value) return false
    exitSelect()
    return true
  }
})
onBeforeUnmount(() => {
  delete window.__oschatConvBack
})
// 换会话时把选择模式收掉：旧会话的 key 不在新列表里，留着只会让「已选 N 条」说假话。
watch(() => state.active, () => { if (selecting.value) exitSelect() })

// M5e：文本气泡的复制。改走 host.copyText（与匹配码、虚 IP 同一条出口），失败给一句人话。
async function copyText(row) {
  const ok = await host.copyText(row.text)
  store.setNoticeText(ok ? '文本已复制' : '没复制成：这台设备的剪贴板不可用')
}

// —— 手机端多选（长按 450ms 进选择模式）——
// 桌面没有长按手势：右键菜单第一项也放「多选」，同一套状态两处入口。
// 选中集合用 Set 而非数组：气泡的 key 唯一，toggle 就是 O(1)，全选也不会出现重复。
const selecting = ref(false)
const selected = reactive(new Set())
let pressTimer = null
let suppressTap = false

function enterSelect(it) {
  selecting.value = true
  selected.add(it.key)
}
function toggleSelect(it) {
  if (selected.has(it.key)) selected.delete(it.key)
  else selected.add(it.key)
  if (selected.size === 0) exitSelect()
}
function exitSelect() {
  selecting.value = false
  selected.clear()
}
function selectAll() {
  selecting.value = true
  for (const it of items.value) selected.add(it.key)
}
const selectedItems = computed(() => items.value.filter((it) => selected.has(it.key)))

function onTouchStart(it) {
  if (selecting.value) return
  clearTimeout(pressTimer)
  pressTimer = setTimeout(() => {
    pressTimer = null
    suppressTap = true // 长按之后那一次 click 是手势的尾巴，不能再当成「选中/取消」
    enterSelect(it)
  }, 450)
}
function onTouchEnd() {
  if (pressTimer) {
    clearTimeout(pressTimer)
    pressTimer = null
  }
}
function onTap(it) {
  if (suppressTap) {
    suppressTap = false
    return
  }
  if (selecting.value) toggleSelect(it)
}

// 批量删除：一次 confirm 全包，然后逐条走既有的收/发两条删除路径。
// 出站行复用 store.cancel（排队/失败/已送达都能撤），入站行走 store.remove（删行 + 删 blob）。
async function deleteSelected() {
  const list = selectedItems.value
  if (!list.length) return
  if (!(await host.confirm(`删除选中的 ${list.length} 条消息？收到的图片和文件会一并从本机删掉。`, '删除', '取消'))) return
  for (const it of list) {
    if (it.dir === 'in') await store.remove(it.row.id)
    else await store.cancel(it.row.id, it.row.target)
  }
  exitSelect()
}

// 批量保存：只对「收到的、还有 blob」的行生效；出口仍是 saveAs（media 模式一次存一张，dialog 模式逐张选位置）。
async function saveSelected() {
  const list = selectedItems.value.filter((it) => it.dir === 'in' && it.row.hasBlob)
  for (const it of list) await saveAs(it.row)
  exitSelect()
}

// 转发：只转收到的（发出的是自己的副本，转发它没有意义）。
// 目标列表 = 圈子里的在线设备；送达不走 LAN 直发——转发要经过 outbox 的排队/重试，才不用重新点一次。
const canForward = computed(() => selectedItems.value.some((it) => it.dir === 'in'))
const canSaveSelected = computed(() => selectedItems.value.some((it) => it.dir === 'in' && it.row.hasBlob))
function openForward(e) {
  const rect = e.currentTarget.getBoundingClientRect()
  const targets = state.peers.filter((p) => p.online)
  const items = targets.length
    ? targets.map((p) => ({ label: p.displayName || p.hostname, action: () => forwardTo(p) }))
    : [{ label: '圈里没有在线设备', disabled: true }]
  store.openContextMenu(rect.left, rect.bottom + 6, items)
}
async function forwardTo(p) {
  const list = selectedItems.value.filter((it) => it.dir === 'in')
  let ok = 0
  for (const it of list) {
    if (await store.forward(it.row.id, p.hostname)) ok++
  }
  store.setNoticeText(ok ? `已转发 ${ok} 条给 ${p.displayName || p.hostname}` : '没转发成功：目标设备不在线，或文件已被清理')
  exitSelect()
}

// M4b-T2：气泡右键菜单。收件 → 删除/另存；出站 queued/failed → 取消/重试（failed）；出站 delivered → 删除。
function onBubbleMenu(e, it) {
  if (selecting.value) return
  const items = []
  if (it.row.kind === 'text' && it.row.text) {
    items.push({ label: '复制文本', action: () => copyText(it.row) })
  }
  if (it.dir === 'in') {
    items.push({ label: '删除', danger: true, action: () => removeOne(it) })
    if (it.row.hasBlob) {
      items.push({ label: state.circle.saveMode === 'media' ? '存到手机' : '另存到…', action: () => saveAs(it.row) })
    }
  } else {
    if (it.row.state === 'failed') {
      items.push({ label: '重试', action: () => store.retry(it.row.id, it.row.target) })
    }
    const cancelLabel = it.row.state === 'delivered' ? '删除' : '取消'
    const danger = it.row.state === 'delivered'
    items.push({ label: cancelLabel, danger, action: () => cancelOut(it.row) })
  }
  items.push({ label: '多选', action: () => enterSelect(it) })
  store.openContextMenu(e.clientX, e.clientY, items)
}
</script>

<template>
  <div class="stream" ref="streamEl" @scroll="onScroll">
    <p v-if="items.length === 0" class="empty">还没有消息。发一条试试。</p>

    <div v-for="it in items" :key="it.key" class="bubble" :class="[it.dir, { selected: selected.has(it.key) }]"
      @contextmenu.prevent="onBubbleMenu($event, it)"
      @touchstart.passive="onTouchStart(it)"
      @touchend="onTouchEnd"
      @touchmove.passive="onTouchEnd"
      @click="onTap(it)"
    >
      <span v-if="selecting" class="pick" :class="{ on: selected.has(it.key) }" aria-hidden="true"></span>
      <span v-if="state.active === ALL" class="who">{{ who(it) }}</span>

      <!-- 未知 kind / meta 坏掉：原文摘要 + 升级提示，不隐藏不报错（spec §7）。
           这一支必须在 kind 分支**之前**，否则「读不懂」会被画成「一个已送达的文件」。 -->
      <template v-if="needsUpgrade(it.row)">
        <p class="upgrade">不认识的条目类型，这条要更新版本才能读。</p>
        <p class="raw">{{ snippet(it.row.raw) }}</p>
      </template>

      <template v-else-if="it.row.kind === 'text'">
        <span class="text-body">{{ it.row.text }}</span>
        <span v-if="it.dir !== 'in'" :class="`chip ${chipClass(it.row)}`">{{ chipText(it.row, it.dir) }}</span>
        <button
          v-if="!selecting && it.dir === 'out' && it.row.state === 'failed'"
          class="act"
          @click="store.retry(it.row.id, it.row.target)"
        >重试</button>
        <button
          v-if="!selecting && it.dir === 'out' && (it.row.state === 'queued' || it.row.state === 'failed' || it.row.state === 'delivered')"
          class="act delete"
          @click="cancelOut(it.row)"
        >{{ it.row.state === 'delivered' ? '删除' : '取消' }}</button>
      </template>

      <template v-else>
        <div class="filecard" :class="{ 'filecard--img': imageReady(it) }">
          <img
            v-if="imageReady(it)"
            class="bubble-img"
            :src="imageOfRow(it)"
            :alt="it.row.fileName || '图片'"
            title="点一下保存到磁盘（预览来自应用缓存，不自动另存）"
            @click.stop="selecting ? onTap(it) : saveAs(it.row)"
          />
          <div v-else-if="imageLoading(it)" class="img-wait" aria-label="图片读取中"></div>
          <span class="file-name">{{ it.row.fileName || '（未命名文件）' }}</span>
          <!-- 直发的文件卡片没有 size 可报（前端只给了名字）：占位空 span 保住显式定列的格子序。 -->
          <span v-if="sizeOf(it) != null" class="file-size">{{ formatSize(sizeOf(it)) }}</span>
          <span v-else></span>

          <div v-if="it.dir === 'out' && progressOf(it.row) != null" class="bar">
            <i :style="{ width: barWidth(it.row) }"></i>
          </div>

          <span v-if="it.dir !== 'in'" :class="`chip ${chipClass(it.row)}`">{{ chipText(it.row, it.dir) }}</span>
          <button v-else-if="it.row.hasBlob && !selecting" class="act" @click="saveAs(it.row)">{{ state.circle.saveMode === 'media' ? '存到手机' : '另存到…' }}</button>
          <span v-else></span>

          <button
            v-if="!selecting && it.dir === 'out' && it.row.state === 'failed'"
            class="act"
            @click="store.retry(it.row.id, it.row.target)"
          >重试</button>
          <button
            v-if="!selecting && it.dir === 'out' && (it.row.state === 'queued' || it.row.state === 'failed' || it.row.state === 'delivered')"
            class="act delete"
            @click="cancelOut(it.row)"
          >{{ it.row.state === 'delivered' ? '删除' : '取消' }}</button>
        </div>
      </template>

      <span class="stamp">{{ stampOf(it) }}</span>
      <button v-if="it.dir === 'in' && !selecting" class="act delete" @click="removeOne(it)">删除</button>
    </div>

    <div v-if="selecting" class="select-bar">
      <span class="select-count">已选 {{ selected.size }} 条</span>
      <button class="act" @click="selectAll">全选</button>
      <button class="act" :disabled="!canForward" @click="openForward($event)">转发</button>
      <button class="act" :disabled="!canSaveSelected" @click="saveSelected">保存</button>
      <button class="act delete" @click="deleteSelected">删除</button>
      <button class="act" @click="exitSelect">取消</button>
    </div>
  </div>
</template>
