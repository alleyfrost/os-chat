import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 1420 是 Tauri 约定端口；strictPort 让「端口被占」直接失败，而不是悄悄换端口
// 对不上 devUrl（那是最难查的一类白屏）。
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: { host: '127.0.0.1', port: 1420, strictPort: true },
  build: { target: 'es2022', outDir: 'dist', emptyOutDir: true },
})
