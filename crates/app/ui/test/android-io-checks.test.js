// M4f 的回归护栏（离线静态判据）：**搬字节的站点必须排在 IO 队列后面**。
//
// 为什么要有这一发：M4f 的根因不是设计错了，是**漏了一处**——四条搬字节的路（stageForSend、saveToMedia
// 的两条写路、分享入向的 stage）当时全都跑在主线程上，真机 400 MB 那一发在 logcat 里
// `command: stageForSend` 的 tid 等于 pid，同段 Choreographer「Skipped 49 frames!」+ Davey 828ms。
// 搬完之后再靠人记「下一个 @Command 别在主线程拷文件」一定守不住：判据必须自己会红。
//
// 两条口径写死在这里，别混：
// ① 站点认的是**搬字节的调用**本身（`copyTo(` / `readText(`），不是 `openInputStream(` 那种取句柄的动作
//    ——取句柄是 binder 一跳，长的是后面那次拷贝。名单要加新词得先有真机证据。
// ② 「安全」不等于**词法上**待在 `IoQueue.shared.run {` 的花括号里。真实代码三处站点都在被队列调用的
//    helper 里（writeViaMediaStore / writeViaAppDir / stage），所以判据按**调用图**算：
//    一个函数只有当它的**每一处**调用点都在队列里、或都在别的「已在队列里」的函数里，才算排进了队列。
//    同一 helper 被一处在队列外调用 ⇒ 它不算队列函数 ⇒ 它里面的站点判红（保守方向，宁可假红不可漏）。
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { judgeAndroidIo, SCHEMA } from '../../../../scripts/m3/android_io_checks.mjs'

const KOTLIN_DIR = new URL(
  '../../../../crates/app/gen/android/app/src/main/java/com/oschat/app/',
  import.meta.url,
).pathname

const judge = (name, text) => judgeAndroidIo({ schema: SCHEMA, files: [{ name, text }] })
const failsText = (r) => r.fails.join('\n')

// —— 判据自己的形状：先钉「它能判红」，再钉「真代码是绿的」 ——

test('站点直接写在主线程的命令体里判红（这就是 M4f 修之前的形状）', () => {
  const r = judge(
    'Bad.kt',
    '@Command\nfun bad(invoke: Invoke) {\n  File("a").inputStream().use { i -> i.copyTo(o) }\n}\n',
  )
  assert.equal(r.sites.length, 1, failsText(r))
  assert.equal(r.fails.length, 1, `队列外的 copyTo 必须判红：${failsText(r)}`)
  assert.match(r.fails[0], /Bad\.kt:3/)
  assert.match(r.fails[0], /copyTo/)
})

test('readText 与 copyTo 同权：长读一样判红', () => {
  const r = judge('Bad2.kt', 'fun read() {\n  val s = File("a").readText()\n}\n')
  assert.equal(r.sites.length, 1, failsText(r))
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /readText/)
})

test('站点在被队列调用的 helper 里算安全（真实代码就是这个形状）', () => {
  const src = [
    'fun intake(intent: Intent?) {',
    '  IoQueue.shared.run {',
    '    write()',
    '  }',
    '}',
    'fun write() {',
    '  input.use { i -> dest.outputStream().use { o -> i.copyTo(o) } }',
    '}',
  ].join('\n')
  const r = judge('Helper.kt', src)
  assert.equal(r.sites.length, 1, failsText(r))
  assert.equal(r.fails.length, 0, `helper 的站点该顺着调用图认下来：${failsText(r)}`)
  assert.equal(r.sites[0].fun, 'write')
})

test('helper 有一处落在队列外 ⇒ 它不算队列函数，站点判红', () => {
  const src = [
    'fun queued() {',
    '  IoQueue.shared.run {',
    '    write()',
    '  }',
    '}',
    'fun bare() {',
    '  write()',
    '}',
    'fun write() {',
    '  input.use { i -> i.copyTo(o) }',
    '}',
  ].join('\n')
  const r = judge('Split.kt', src)
  assert.equal(r.sites.length, 1, failsText(r))
  assert.equal(r.fails.length, 1, `一处漏在主线程就够毁一次真机轮：${failsText(r)}`)
})

test('注释与字符串里的 copyTo 不算站点（判据得先剥掉它们）', () => {
  const src = [
    '// 这条注释里提一句 copyTo(o) 只是说明',
    'val script = "i.copyTo(o) 出现在字符串里"',
    'fun ok() {',
    '  IoQueue.shared.run {',
    '    input.use { i -> i.copyTo(o) }',
    '  }',
    '}',
  ].join('\n')
  const r = judge('Text.kt', src)
  assert.equal(r.sites.length, 1, `只该数到代码里那一处，实际 ${r.sites.length} 处`)
  assert.equal(r.fails.length, 0, failsText(r))
})

test('没有搬字节站点的文件不报错、也不凭空造站点', () => {
  const r = judge('None.kt', '@Command\nfun ping(invoke: Invoke) { invoke.resolve(JSObject()) }\n')
  assert.equal(r.sites.length, 0)
  assert.equal(r.fails.length, 0, failsText(r))
})

// —— 真代码：这一条才是「M4f 已落地」的判据 ——

test('两个 Kotlin 插件文件里每一处搬字节站点都排在 IO 队列后面', () => {
  const files = ['PlatformPlugin.kt', 'SharePlugin.kt'].map((n) => ({
    name: n,
    text: fs.readFileSync(KOTLIN_DIR + n, 'utf8'),
  }))
  const r = judgeAndroidIo({ schema: SCHEMA, files })
  // 站点总数钉死为 5：三处在 PlatformPlugin（stageForSend 一处 + 另存两条写路）、两处在 SharePlugin
  // （stage 的拷贝 + 小文本的 readText）。多了就是新写了主线程拷贝，少了就是有人在往反方向改。
  assert.equal(r.sites.length, 5, `站点数与 M4f 落地时不符：\n${r.readings.join('\n')}`)
  assert.equal(r.fails.length, 0, failsText(r))
  assert.deepEqual(r.sites.map((s) => `${s.name}:${s.line} ${s.token} in ${s.fun}`), [
    'PlatformPlugin.kt:235 copyTo in stageForSend',
    'PlatformPlugin.kt:269 copyTo in writeViaMediaStore',
    'PlatformPlugin.kt:292 copyTo in writeViaAppDir',
    'SharePlugin.kt:109 readText in buildPayload',
    'SharePlugin.kt:175 copyTo in stage',
  ])
})
