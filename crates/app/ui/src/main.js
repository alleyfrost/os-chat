import { createApp } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open, save, confirm } from '@tauri-apps/plugin-dialog'
import App from './App.vue'
import './glass.css'
import { makeIpc } from './ipc.js'
import { makeHost } from './host.js'
import { createStore } from './store.js'

// @tauri-apps/api 只在这四行进前端（裁决 I）：ipc.js / host.js 收注入，store.js 与三个组件
// 因此都跟运行时解了耦——状态与归一化逻辑能在 node --test 里跑，窗口里的真调用只有这一处。
const store = createStore(makeIpc({ invoke, listen }))
const host = makeHost({
  openDialog: open,
  saveDialog: save,
  confirmDialog: confirm,
  onDragDrop: (handler) => getCurrentWebview().onDragDropEvent(handler),
})

const app = createApp(App)
app.provide('store', store)
app.provide('host', host)
app.mount('#root')
// M3c（spec §3）：分享入向的唯一 JS 入口，只注这一个（host.js 的注入缝纪律不变）。
// Kotlin 那一发脚本是 `(function(){ if (window.__oschatShare) { window.__oschatShare(payload); return true } return false })()`
// ——**ack 的判据是「钩子存在」，由 Kotlin 自己 return true**，不是本函数的返回值：
// 回 false、回 undefined 都不影响它清槽，所以这里不装成 ACK。收到 true 才清挂起槽；
// 钩子还没注上（冷启动）时那一发留在槽里，由 store.start() 里的 pending_share 取一次。
window.__oschatShare = (payload) => {
  void store.shareArrived(payload)
}

// Android BACK：MainActivity 先 evaluate 这一钩子；true = 界面自己吃掉了（关抽屉/浮层），
// 不 true 才 moveTaskToBack。钩子未注上（冷启动页面还没跑）时 Kotlin 当 false 处理。
window.__oschatBack = () => store.systemBack()

store.start()
