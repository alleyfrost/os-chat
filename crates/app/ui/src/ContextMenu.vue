<script setup>
// M4b-T2：右键上下文菜单。纯前端浮层——不引依赖，原生 contextmenu 事件 + 定位。
// 菜单项形态：{ label, action, danger?, disabled? }。danger 加红色（删除/退出类）。
// 点外部、Esc、点任意项都收。

import { onMounted, onUnmounted } from 'vue'

const props = defineProps({
  menu: { type: Object, default: () => null }, // { x, y, items: [{label, action, danger, disabled}] }
})
const emit = defineEmits(['close'])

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
    class="ctx-menu"
    :style="{ left: menu.x + 'px', top: menu.y + 'px' }"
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
