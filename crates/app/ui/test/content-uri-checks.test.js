// M4f 的回归护栏（离线静态判据）：**收 `path: String` 的 IPC 命令必须过 content:// 那道门**。
//
// 为什么要有这一发：Android 的选择器交出来的不是路径而是 `content://…`，`PathBuf::from(..).is_file()`
// 对这种串恒假，症状是一句假话「要发送的文件不存在或已被移动」。M4e 把圈子面（`send_file`）修好了，
// **局域网面（`lan_send_file`）漏了**——同一个缺陷在两个平面上各活了一次，而补它的那一发（M4f-E）
// 在离线环境里根本测不到：要一条真 URI + 一条 Kotlin 通道 + 一个同 L2 广播可达的对端。
// 测不到的机制就用判据钉住：任何新加的、收 `path: String` 的 `#[tauri::command]`，
// 少了这道门就判红，不靠人记得「另一个平面也要改」。
//
// 两条口径写死在这里：
// ① 判据只看**函数体**里两个 token 是否都在（`is_content_uri(` 与 `stage_content_uri(`）。
//    只查一个不行：判据在、不调用＝没落地；调用、不判据＝桌面路径也被送去暂存。
// ② 名单只认参数表里出现 `path: String` 的函数——那是「路径由系统面板给」的形状。
//    `retry` 那种收 row id 的不算（它重发的是已经落过盘的那一发，再暂存一次反而是错的）。
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { judgeContentUri, SCHEMA } from '../../../../scripts/m3/content_uri_checks.mjs'

const COMMANDS = new URL('../../../../crates/app/src/commands.rs', import.meta.url).pathname

const judge = (text) => judgeContentUri({ schema: SCHEMA, files: [{ name: 'commands.rs', text }] })
const failsText = (r) => r.fails.join('\n')

// —— 先钉「它能判红」，再钉「真代码是绿的」 ——

test('收 path: String 而体内没有 content:// 门 ⇒ 判红（这就是 M4e 漏 lan_send_file 那一发的形状）', () => {
  const r = judge('#[tauri::command]\npub async fn lan_send_file(path: String) -> Result<(), String> {\n    let p = PathBuf::from(&path);\n    if !p.is_file() { return Err(NO_FILE_TO_SEND.to_string()); }\n    Ok(())\n}\n')
  assert.equal(r.sites.length, 1, `站点该数到 1：${failsText(r)}`)
  assert.equal(r.fails.length, 1, `少了门必须判红：${failsText(r)}`)
  assert.match(r.fails[0], /commands\.rs:2/)
  assert.match(r.fails[0], /lan_send_file/)
  assert.match(r.fails[0], /is_content_uri/)
  assert.match(r.fails[0], /stage_content_uri/)
})

test('只有判据、没有落地调用 ⇒ 判红（认了形状却把 URI 原样递给 File::open）', () => {
  const r = judge('async fn half(path: String) {\n    if crate::platform::is_content_uri(&path) {}\n}\n')
  assert.equal(r.fails.length, 1, failsText(r))
  assert.match(r.fails[0], /half/)
})

test('两半都在 ⇒ 绿，且读数把命令名与行号都打出来', () => {
  const r = judge('async fn ok(path: String) {\n    let src = if crate::platform::is_content_uri(&path) { stage_content_uri(&path).await } else { path };\n    send(src).await\n}\n')
  assert.equal(r.fails.length, 0, failsText(r))
  assert.equal(r.sites.length, 1)
  assert.equal(r.readings.length, 1)
  assert.match(r.readings[0], /ok/)
})

test('不收 path: String 的函数一律不算站点（retry 重发已落盘的那一发，再暂存反而是错的）', () => {
  const r = judge('async fn retry(id: String, target: String) {\n    requeue(&id);\n}\nasync fn pick_path(path: &str) {\n    open(path);\n}\n')
  assert.deepEqual(r.sites, [])
  assert.deepEqual(r.fails, [])
})

test('注释与字符串里的假 token 不算数（判据只认真代码）', () => {
  const r = judge('// stage_content_uri 与 is_content_uri 只是注释里提了一句\nasync fn commented(path: String) {\n    let msg = "is_content_uri( 与 stage_content_uri( 在串里";\n    print(msg);\n}\n')
  assert.equal(r.sites.length, 1, failsText(r))
  assert.equal(r.fails.length, 1, `体内只有注释与串里的 token ⇒ 仍要判红：${failsText(r)}`)
})

test('真代码：两条收 path: String 的命令都过门（send_file 与 lan_send_file 一个都不能少）', () => {
  const r = judge(fs.readFileSync(COMMANDS, 'utf8'))
  assert.deepEqual(r.fails, [], failsText(r))
  assert.deepEqual(r.sites.map((s) => s.fn).sort(), ['lan_send_file', 'send_file'], `站点花名册就是这两条：${JSON.stringify(r.sites)}`)
})
