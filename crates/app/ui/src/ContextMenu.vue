<script setup>
// M4b-T2：右键上下文菜单。纯前端浮层——不引依赖，原生 contextmenu 事件 + 定位。
// 菜单项形态：{ label, action, danger?, disabled? }。danger 加红色（删除/退出类）。
// 点外部、Esc、点任意项都收。

import { nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { floatBox } from './state.js'

const props = defineProps({
  menu: { type: Object, default: () => null }, // { x, y, items: [{label, action, danger, disabled}] }
})
const emit = defineEmits(['close'])

const PAD = 8
const el = ref(null)
const pos = ref(null)

// 盒宽随菜单项文案变（「移出圈子」比「重命名」宽），所以位置只能量完再定：
// 先按指针点点位，nextTick 拿到真实盒尺寸后夹回视口——nextTick 是微任务，跑在浏览器绘制之前，
// 那一帧未夹取的点位画不出来。
watch(
  () => props.menu,
  async (m) => {
    if (!m) {
      pos.value = null
      return
    }
    pos.value = { left: m.x, top: m.y }
    await nextTick()
    if (!el.value || !props.menu) return
    const box = el.value.getBoundingClientRect()
    pos.value = floatBox({
      x: m.x,
      y: m.y,
      width: box.width,
      height: box.height,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      pad: PAD,
    })
  },
)

function onKey(e) {
  if (e.key === 'Escape') emit('close')
}
onMounted(() => {
  window.addEventListener('keydown', onKey)
  // 下一帧加 click 监听——不加会立刻吃掉触发 contextmenu 的那同一次 click（macOS 触控板）
  setTimeout(() => window.addEventListener('click', closeOnOuter, true), 0)
})
onUnmounted(() => {
  window.removeEventListener('keydown', onKey)
  window.removeEventListener('click', closeOnOuter, true)
})
function closeOnOuter() {
  emit('close')
}
function pick(item) {
  if (item.disabled) return
  emit('close')
  if (item.action) item.action()
}
</script>

<template>
  <div
    v-if="menu"
    ref="el"
    class="ctx-menu"
    :style="{ left: (pos ? pos.left : menu.x) + 'px', top: (pos ? pos.top : menu.y) + 'px' }"
    @click.stop
    @contextmenu.prevent
  >
    <button
      v-for="(item, i) in menu.items"
      :key="i"
      class="ctx-item"
      :class="{ danger: item.danger, disabled: item.disabled }"
      :disabled="item.disabled"
      @click="pick(item)"
    >
      {{ item.label }}
    </button>
  </div>
</template>
