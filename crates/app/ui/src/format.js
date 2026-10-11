// crates/app/ui/src/format.js
// 界面上所有「把数字变成人看的串」都在这一个文件里（Task 8 的三个组件不许各写一套）。
// 全是纯函数：不读时钟（formatStamp 的 now 靠注入，默认值只在运行时取）、不碰全局对象，
// 因此能在 node --test 里跑（裁决 I）。
// 时区口径：本地时区。Rust 侧出的是 epoch 毫秒（spec §6），换算是展示层的事。

const KB = 1024

const pad = (n) => String(n).padStart(2, '0')

const midnight = (t) => {
  const d = new Date(t)
  d.setHours(0, 0, 0, 0)
  return d.getTime()
}

export function formatSize(n) {
  if (n == null || !Number.isFinite(n) || n < 0) return '0 B'
  if (n < KB) return `${Math.round(n)} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let v = n / KB
  let i = 0
  while (v >= KB && i < units.length - 1) {
    v /= KB
    i += 1
  }
  return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`
}

export function formatTime(ts) {
  if (ts == null || !Number.isFinite(ts)) return ''
  const d = new Date(ts)
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`
}

export function formatStamp(ts, now = Date.now()) {
  if (ts == null || !Number.isFinite(ts)) return ''
  const a = new Date(ts)
  const b = new Date(now)
  const days = Math.round((midnight(now) - midnight(ts)) / 86400000)
  const hm = formatTime(ts)
  if (days === 0) return `今天 ${hm}`
  if (days === 1) return `昨天 ${hm}`
  const md = `${pad(a.getMonth() + 1)}-${pad(a.getDate())}`
  return a.getFullYear() === b.getFullYear() ? `${md} ${hm}` : `${a.getFullYear()}-${md} ${hm}`
}

export function formatRtt(ms) {
  if (ms == null || !Number.isFinite(ms)) return '—'
  return `${Math.round(ms)} ms`
}

export function formatProgress(p) {
  if (p == null || !Number.isFinite(p)) return ''
  return `${Math.round(Math.min(1, Math.max(0, p)) * 100)}%`
}
