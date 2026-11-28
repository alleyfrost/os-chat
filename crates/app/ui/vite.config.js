import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 1420 是 Tauri 约定端口；strictPort 让「端口被占」直接失败，而不是悄悄换端口
// 对不上 devUrl（那是最难查的一类白屏）。
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: { host: '127.0.0.1', port: 1420, strictPort: true },
  // es2018 是被 scripts/m3/es_floor_judge.mjs 逐字钉住的下限（改动要连那条门与 es-floor.test.js 一起改）。
  // 降它的原因：调试机 Chrome/78 解析不了 es2022 产物里的 ?. / ?? / ??=，前端整块不挂载。
  build: { target: 'es2018', outDir: 'dist', emptyOutDir: true },
})
