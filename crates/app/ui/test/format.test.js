import test from 'node:test'
import assert from 'node:assert/strict'
import { formatSize, formatTime, formatStamp, formatRtt, formatProgress } from '../src/format.js'

/// 单位按 1024 折算（与 Plan A 的 `total_size` 字节口径一致），一档小数、>=10 收起小数。
/// `null` 也要画得出串：文本条目的 totalSize 是 0，缺字段是 null，界面不许出现 NaN。
test('formatSize：B/KB/MB/GB，小数只在 <10 时出现', () => {
  assert.equal(formatSize(0), '0 B')
  assert.equal(formatSize(512), '512 B')
  assert.equal(formatSize(1024), '1.0 KB')
  assert.equal(formatSize(1536), '1.5 KB')
  assert.equal(formatSize(1024 * 1024), '1.0 MB')
  assert.equal(formatSize(1536 * 1024 * 1024), '1.5 GB')
  assert.equal(formatSize(40 * 1024 * 1024 * 1024), '40 GB')
  assert.equal(formatSize(null), '0 B')
})

test('formatTime：本地时区的 HH:MM，补零', () => {
  assert.equal(formatTime(new Date(2026, 9, 11, 9, 5).getTime()), '09:05')
  assert.equal(formatTime(new Date(2026, 9, 11, 23, 59).getTime()), '23:59')
  assert.equal(formatTime(null), '')
})

/// 「今天/昨天」靠注入的 now 判定，所以这条测试不读真机时钟、与时区无关。
/// 天数差用本地零点相减再 round：跨夏令时的 23/25 小时也照样算 1 天。
test('formatStamp：今天 / 昨天 / 当年 MM-DD / 跨年带年份', () => {
  const now = new Date(2026, 9, 11, 14, 30).getTime()
  assert.equal(formatStamp(new Date(2026, 9, 11, 9, 5).getTime(), now), '今天 09:05')
  assert.equal(formatStamp(new Date(2026, 9, 10, 23, 59).getTime(), now), '昨天 23:59')
  assert.equal(formatStamp(new Date(2026, 3, 1, 8, 0).getTime(), now), '04-01 08:00')
  assert.equal(formatStamp(new Date(2025, 11, 31, 23, 59).getTime(), now), '2025-12-31 23:59')
  assert.equal(formatStamp(null, now), '')
})

/// 离线项的 rttMs 恒为 null（Task 4 的 PeerDto），画 '—' 而不是 '0 ms'——
/// 0 ms 是在谎报链路健康。
test('formatRtt：null 是「测不到」，不是 0', () => {
  assert.equal(formatRtt(null), '—')
  assert.equal(formatRtt(0), '0 ms')
  assert.equal(formatRtt(3.6), '4 ms')
  assert.equal(formatRtt(1234), '1234 ms')
})

test('formatProgress：夹在 0..1，null 是「没有进度可报」→ 空串', () => {
  assert.equal(formatProgress(null), '')
  assert.equal(formatProgress(0), '0%')
  assert.equal(formatProgress(0.426), '43%')
  assert.equal(formatProgress(0.5), '50%')
  assert.equal(formatProgress(1.7), '100%', '对端给的 sent 大于 total 时不许画出 170%')
})
