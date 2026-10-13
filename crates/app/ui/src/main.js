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
store.start()
