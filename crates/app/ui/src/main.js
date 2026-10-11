import { createApp } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import App from './App.vue'
import './glass.css'
import { makeIpc } from './ipc.js'
import { createStore } from './store.js'

// @tauri-apps/api 只在这一行进前端（裁决 I）：store.js 因此能在 Node 里被测，
// 而组件因此拿不到裸 invoke——所有跨界调用都得经过 store 的动作。
const store = createStore(makeIpc({ invoke, listen }))

const app = createApp(App)
app.provide('store', store)
app.mount('#root')
store.start()
