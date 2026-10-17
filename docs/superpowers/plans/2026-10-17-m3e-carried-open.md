# M3e（carried-open 收口·设备无关那批）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.
> Steps use checkbox (`- [ ]`) syntax for tracking. 本档由 controller 在同一会话内内联执行（用户裁决：「自己写计划自审自己实现」），
> 每个任务仍走 RED→GREEN→提交，判据必须当场看它红过一次。

**Goal:** 把 M3c/M3d 收口时登记给下一档的**设备无关**五条尾巴（窄屏门声明半截逐轴化、分享挂起槽 ack 竞态、
分享暂存目录孤儿文件、分享弹层自溢出与目标列表无界、logcat 单 tag 把上游凭证形状带进归档）落到代码里，
每条都配**离线可复跑**的判据。

**Architecture:** 沿用本工程已经成立的「测量/判决两半截 + 单源判据」形状：判决一律做成纯函数
（`scripts/m3/*.mjs` 或 Kotlin/Rust 里的纯对象），离线回归住在本仓（`node --test` / `cargo test -p app --lib` /
`./gradlew :app:testUniversalDebugUnitTest`），真机那一发只负责测量，不负责发明判据。

**Tech Stack:** Vite 8.3.4 + Vue 3（`crates/app/ui`）、Rust workspace（`crates/app`）、Kotlin（`crates/app/gen/android`，
AGP 9.3.1 / Gradle 9.6.1）、Node 26（`node --test`，无测试框架依赖）、bash 门脚本。

**Spec:** `docs/superpowers/specs/2026-10-16-m3c-android-distribution-design.md`（M3c 的判据与卫生口径仍然约束本档）；
本档的范围与逐条出处 = `docs/superpowers/m3-acceptance.md` §7 尾巴登记 1–9 + §8 U62–U69 那八格里的「登记给下一档」项 +
`.superpowers/sdd/2026-10-16-m3c-android-distribution/progress.md` 的 Task 185 out-of-scope 那条。

## Global Constraints

- **本档不重编 APK**：M3c/M3d 的「本档唯一一次合法重编」已花完，APK 重编要单独授权。改到 Kotlin/Rust/CSS 的落码
  一律**登记给下一次合法重编**，并在文档里写清「不在装机那份产物里」。`npm run build --prefix crates/app/ui`（只产 dist）不受此限。
- **不加真机判据**（用户 2026-10-17 裁决：「设备无关那批，不加真机判据」）：每条新判据必须能在 Mac 上离线复跑。
- **不新增运行时系统依赖**；Kotlin/Rust 依赖表不动。
- **日志卫生（spec §8，一字不放松）**：`secret` / `device_token` 绝不进 IPC 响应、绝不进日志；
  上游异常原文永不上屏；分享**内容**与文件名不进日志；归档里不许出现设备序列号；keystore 口令与 `env` 值不进读数。
- **提交直接在 `main`**（既有授权），文案沿用 `feat/fix/test/docs(m3e): …` 中文格式；**绝不 `git add .DS_Store`**；仓无 remote，不 push。
- **破坏性动作要单独授权**：本档不含 APK 卸载、不含 VPS 写（VPS 那一发 `oschat-8befe459` 已按裁定执行完毕）。
- 判据脚本的形状纪律（M3c/M3d 立下的）：**红话只上 stderr、stdout 只在全部判据过的时候打、门吃 exit code**，
  不吃「stdout 空不空」。

---

## 范围裁定表（`docs/superpowers/m3-acceptance.md` §7 尾巴 1–9 逐条对账）

| 尾巴 | 内容 | 本档 | 落点 / 不做的理由 |
|---|---|---|---|
| 1 | 「仍在名单、只是离线」那条 `rtt_ms` 显示 | **不做** | §7.3(h) 结尾那句「归用户裁定」**还没裁**；没裁的显示口径不许由本档代裁 |
| 2 | `project-oschat-design-decisions` memory 与本档 U 序列不符 | **不做（本档）** | 文件在**仓外**（`~/.qoder-cn/projects/.../memory/`），属收尾项，收尾时刷新 |
| 3 | `manifest_checks.mjs`「`<service>` 恰好 1 条」硬耦合 | **登记** | 不是缺陷，是**将来加第二条服务时必须连同判据一起改**的记账；无码可落 |
| 4 | release 门 ⑤ 旧 `grep -c` 探针口径 | **已落**（M3c 收口轮） | 本档只在 Task 7 复量时打出新读数 |
| 5 | §7.3(e)「产物重生成后闭环」未兑现 | **不做** | 要一次真动到 manifest 输入的**重编**，Task 无权重编（Global Constraints 第 1 条） |
| 6 | `.share-sheet` 374px 视口下量到 379px、`.share-targets` 无界 | **Task 5** | CSS 两处 + 离线静态判据 `share_sheet_checks.mjs` |
| 7 | U62 的 `am` 兜底给不出文件形 | **不做** | 要的是**真机那一发**（换 `content` 侧/instrumented），本档不加真机判据 |
| 8 | `oschat:` 单 tag 把上游凭证形状带进归档 | **Task 6** | logcat 出口按 target 分 tag（easytier 系 → `oschat-upstream`） |
| 9 | 「探针圈必须收干净」 | **已执行** | 用户 2026-10-17 裁定「删掉它」，`oschat-8befe459` 已删并在 §8 第 9 条记账；剩余 8 发是本档范围外 |

另三条**不在 §7 尾巴、来自 ledger/spec**：Task 185 的 out-of-scope（窄屏门声明半截未逐轴化）→ **Task 2**；
M3c spec §3 挂起槽的无条件清位 → **Task 3**；`filesDir/oschat-share/` 孤儿文件 → **Task 4**。
Task 1（es2018 下限）已完成并提交，本档不重述。

---

### Task 1: 前端构建下限 es2022 → es2018（含下限判据）

**状态：已完成**（提交 `14cb55d` 码 + `965ec7c` 文档）。判据单源 `scripts/m3/es_floor_judge.mjs`、
离线回归 `crates/app/ui/test/es-floor.test.js` 23 条、两道 APK 门步骤② 各调一次。读数与未解决项在
`docs/superpowers/m3-acceptance.md` §9 第 6 条。本档不重述。

---

### Task 2: 窄屏门判据二的**声明半截**改逐轴（与实测半截同一口径）

**出处**：`docs/superpowers/m3-acceptance.md` §7 尾巴没登记的这一条来自 M3c ledger Task 185 的 out-of-scope 记录
——`scripts/m3/narrow_viewport_judge.mjs` 的声明半截仍是「作者规则里任一 `auto|scroll` 轴 ⇒ 两轴都得钉」，
而实测半截已经按「用户真能滚的那一轴」判（评审 Important ⑦ 的结论）。同一门里两半截口径不一致。

**Files:**
- Modify: `scripts/m3/narrow_viewport_judge.mjs:216-221`（`judgeOverscroll` 的 `for (const s of scrollers)` 那段；
  `USER_SCROLLABLE` 已在同文件 `:51`，实测半截 `:262` 就是用它判 inert 的）
- Modify: `crates/app/ui/test/narrow-viewport-judge.test.js`（改写既有的「只钉了一轴要红」那条，现 `:393-400` + 新增 inert 那条）

**Interfaces:**
- Consumes: `css.scrollers` 条目形状 `{ sel, overflowX, overflowY, overscrollX, overscrollY }`
  （由 `scripts/m3/narrow_viewport.sh:254-261` 交来，**字段已经齐了**，本任务不动测量半截）。
- Produces: `judgeOverscroll(r)` 的 `fails` 文案变成「`<sel>（overflow-x:<值>）x 轴没钉住：overscroll-behavior-x=<值>`」
  与 y 轴同形；`schema` 仍是 3，**契约不升版**（旧读数喂进来照样判，判得更准）。

- [x] **Step 1（RED）：新增一条「inert 那一轴不许判红」**

加进 `crates/app/ui/test/narrow-viewport-judge.test.js`：

```js
test('判据二声明半截：只有用户真能滚的那一轴要钉，另一轴的 overscroll 是 inert 声明（与实测半截同口径）', () => {
  // 评审 Important ⑦ 给实测半截立的口径，声明半截今天还没跟上：
  // 一条只写 `overflow-y: auto` 的规则，x 轴上没有 UA 滚动机制，写在 x 上的 overscroll-behavior 不做事。
  // 要求作者为不存在的滚动机制买单，门就会把合法的 CSS 判红。
  const css = cleanCss({
    scrollers: [{ sel: '.stream', overflowX: 'visible', overflowY: 'auto', overscrollX: '(未写)', overscrollY: 'none' }],
  })
  const res = judgeOverscroll(reading(sweep(sweptClean()), css))
  assert.deepEqual(res.fails, [], failText(res))
})
```

Run: `node --test crates/app/ui/test/narrow-viewport-judge.test.js`
Expected FAIL：现在的实现会回一条 `x` 的红（`fails.length === 1`）。**当场看到这条红再往下写。**

- [x] **Step 2（GREEN）：实现半截改逐轴各查各的**

把 `judgeOverscroll` 里的

```js
  for (const s of scrollers) {
    // 逐轴点名：以前只比 shorthand，`overscroll-behavior-x: auto` 那种半钉的形状是绿的。
    if (!isNone(s.overscrollX) || !isNone(s.overscrollY)) {
      fails.push(`${s.sel}（overflow-y:${s.overflowY}）没钉住：x=${s.overscrollX} y=${s.overscrollY}`);
    }
  }
```

换成：

```js
  for (const s of scrollers) {
    // 逐轴**各查各的**（M3e：与实测半截同一口径，见文件头评审 Important ⑦ 那段）。
    // 以前是「任一轴 auto|scroll ⇒ 两轴都得钉」，那条 x 轴上根本没有 UA 滚动机制、overscroll 是 inert，
    // 拿它判红等于让作者为不存在的滚动机制买单。
    if (USER_SCROLLABLE(s.overflowX) && !isNone(s.overscrollX)) {
      fails.push(`${s.sel}（overflow-x:${s.overflowX}）x 轴没钉住：overscroll-behavior-x=${s.overscrollX}`);
    }
    if (USER_SCROLLABLE(s.overflowY) && !isNone(s.overscrollY)) {
      fails.push(`${s.sel}（overflow-y:${s.overflowY}）y 轴没钉住：overscroll-behavior-y=${s.overscrollY}`);
    }
  }
```

- [x] **Step 3：把既有那条「只钉了一轴要红」改成它本来想钉的形状**

`narrow-viewport-judge.test.js` 里那条测试（现 `:392-399`）用的是 `overflowX` 缺省的条目——按新口径那是合法的 inert 形状。
把它改成**两轴都可滚、只钉一轴**（这才是那条测试的标题所指）：

```js
test('判据二：两轴都能滚、只钉了一轴要红（旧门只比 shorthand，x 轴是洞）', () => {
  const css = cleanCss({
    scrollers: [{ sel: '.stream', overflowX: 'auto', overflowY: 'auto', overscrollX: 'auto', overscrollY: 'none' }],
  })
  const res = judgeOverscroll(reading(sweep(sweptClean()), css))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /x 轴没钉住/)
})
```

- [x] **Step 4：跑全套**

Run: `npm test --prefix crates/app/ui` → Expected **168/168 绿**（167 + 新增那条；改标题那条仍绿）。
再跑 `node --test crates/app/ui/test/narrow-viewport-judge.test.js` 单看这一族。

- [x] **Step 5：Commit**

```bash
git add scripts/m3/narrow_viewport_judge.mjs crates/app/ui/test/narrow-viewport-judge.test.js
git commit -m "fix(m3e): 窄屏门判据二的声明半截改逐轴各查——inert 那一轴的 overscroll 不再当洞判红（与实测半截同口径）"
```

---

### Task 3: 分享挂起槽的 ack 竞态（compare-and-clear）

**出处**：M3c spec §3 的挂起槽 + `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt:183-206`。
两处**无条件清槽**：`deliver()` 的 JS 回调 `if (result == "true") pending = null`——回调迟到时如果第二发 intent 已经
把槽覆盖成 B，这一句会把 B 吞掉（B 的字节已经暂存在磁盘，槽里没了 = 界面永远看不到，文件成了孤儿）；
`takePendingShare` 里 `val payload = pending` 与 `pending = null` 之间同理。

**Files:**
- Create: `crates/app/gen/android/app/src/main/java/com/oschat/app/ShareSlot.kt`
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt`（`pending` 字段换成 `ShareSlot`，两处写点改调用）
- Test: `crates/app/gen/android/app/src/test/java/com/oschat/app/ShareSlotTest.kt`

**Interfaces:**
- Produces（Kotlin，`com.oschat.app`）：
  - `class ShareSlot<T : Any>` — `fun put(payload: T)`、`fun peek(): T?`、
    `fun clearIfSame(payload: T): Boolean`、`fun take(): T?`（`SharePlugin` 用 `ShareSlot<JSONObject>`）
  - 语义：**清槽只在「槽里仍是拿走的那一发」时成立**（引用同一性 `===`，不比 `equals`——org.json 的 `JSONObject`
    没重写 `equals`，比 `equals` 会把「内容相同但不同一发」误判成同一发，反之也脆弱）。
  - **为什么带类型参数而不是直接收 `JSONObject`**：本仓的 Kotlin 单测只依赖 `junit:junit:4.13.2`
    （`app/build.gradle:115`），本地单元测试里的 `org.json.*` 来自 mockable `android.jar`，那些是**会抛 `Stub!` 的桩**——
    收 `JSONObject` 的单测要么测不了真行为，要么逼出一条 `testImplementation("org.json:json")` 新依赖
    （Global Constraints：依赖表不动）。泛型槽让测试用两个普通 `Any()` 就能钉死 CAS 语义，产线那一侧仍是 `JSONObject`。
- Consumes：`SharePlugin` 里现有的 `deliver()` / `takePendingShare(invoke)` 调用点。

- [x] **Step 1（RED）：写 ShareSlotTest（四条，全用普通对象，不碰 org.json）**

```kotlin
package com.oschat.app

import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

// 载荷用匿名 Any 实例：这条槽判的是**引用同一性**，与载荷类型无关；
// 用 JSONObject 会把测试绑到 mockable android.jar 的桩上（见计划 Interfaces 段那条理由）。
class ShareSlotTest {
  @Test fun putThenPeekReturnsTheSameInstance() {
    val slot = ShareSlot<Any>()
    val a = Any()
    slot.put(a)
    assertSame(a, slot.peek())
  }

  @Test fun clearIfSameClearsOnlyThePayloadItWasGiven() {
    val slot = ShareSlot<Any>()
    val a = Any()
    slot.put(a)
    assertTrue(slot.clearIfSame(a))
    assertNull(slot.peek())
  }

  @Test fun lateAckDoesNotSwallowTheNewerIntent() {
    // 现场：deliver(A) 的 JS 回调还没回来，第二发分享已经把槽覆盖成 B。
    // 无条件 pending = null 会把 B 吞掉——界面上永远看不到第二发，字节还躺在暂存目录。
    val slot = ShareSlot<Any>()
    val a = Any()
    val b = Any()
    slot.put(a)
    slot.put(b)
    assertFalse(slot.clearIfSame(a))
    assertSame(b, slot.peek())
  }

  @Test fun takeReturnsOnceThenEmpty() {
    val slot = ShareSlot<Any>()
    val a = Any()
    slot.put(a)
    assertSame(a, slot.take())
    assertNull(slot.peek())
    assertNull(slot.take())
  }
}
```

Run: `cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest --tests '*ShareSlotTest*' 2>&1 | tail -20`
Expected：**编译失败**（`unresolved reference: ShareSlot`）——这就是这一条的 RED。

- [x] **Step 2（GREEN）：ShareSlot.kt**

```kotlin
// 分享入向的「最后一发未消费」槽（M3c spec §3）。抽成独立类只为一件事：**清槽必须带比较**。
// deliver() 的 JS 回调与 takePendingShare 都是「先读到、后清」两步，中间可能插进第二发 intent——
// 无条件清会把更新的那一发吞掉（字节已在磁盘，槽里没了 = 界面永远看不到）。
// 引用同一性（===）而不是 equals：org.json 的 JSONObject 没重写 equals，内容比出来的「同一发」不可信。
// 载荷是类型参数：这条槽的判据与载荷无关，绑死 JSONObject 会把单测推到 mockable android.jar 的桩上。
package com.oschat.app

class ShareSlot<T : Any> {
  @Volatile private var pending: T? = null

  fun put(payload: T) { pending = payload }

  fun peek(): T? = pending

  fun clearIfSame(payload: T): Boolean {
    if (pending !== payload) return false
    pending = null
    return true
  }

  @Synchronized
  fun take(): T? {
    val payload = pending ?: return null
    return if (clearIfSame(payload)) payload else null
  }
}
```

> 注：`take()` 里读-比-清三步在 `@Synchronized` 下原子；`clearIfSame` 走的是同一条判据，回调那一侧
> 不与 `take()` 互斥也没关系——最坏结果是两次 CAS 都失败，槽留在原位，下一发覆盖它，没有丢数据。
> 这个类不配锁之外的并发保证（原注释「最坏是取到 null，下一发 intent 再给」的口径不变）。

- [x] **Step 3：SharePlugin 接线**

`SharePlugin.kt`（**写下时的现场行号**，2026-10-17 实测）：`@Volatile private var pending` 在 `:35`（注释 `:30-34`），
写入点 `:62`，`deliver()` `:183-193`（清槽在 `:191`），`takePendingShare` `:195-206`（清槽在 `:202`）。
删掉 `:30-35` 那段字段与注释（注释搬进 `ShareSlot.kt`，
不重写第二份；`JSONObject` 的 import 仍要留着——`buildPayload` 还在用它），换成
`private val slot = ShareSlot<JSONObject>()`；
`intake()` 里 `pending = payload` → `slot.put(payload)`；
`deliver()`：

```kotlin
  private fun deliver() {
    val payload = slot.peek() ?: return
    val wv = webView ?: return
    val script = "(function(){ if (window.__oschatShare) { window.__oschatShare(" + payload + "); return true } return false })()"
    wv.evaluateJavascript(script, ValueCallback { result ->
      // 只有页面确实收到了才清槽；"false"/"undefined"（冷启动、JS 还没跑）都留给 takePendingShare。
      // 带回载荷比一次：回调迟到而第二发已经覆盖槽时，这一句**不许**把新一发吞掉。
      if (result == "true") slot.clearIfSame(payload)
    })
  }
```

`takePendingShare`：

```kotlin
  @Command
  fun takePendingShare(invoke: Invoke) {
    val payload = slot.take()
    if (payload == null) {
      invoke.resolve(JSObject())
      return
    }
    val resp = JSObject()
    resp.put("payload", payload as Any)
    invoke.resolve(resp)
  }
```

- [x] **Step 4：跑 Kotlin 单测 + 编译**

```bash
cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25
```
Expected：`BUILD SUCCESSFUL`，ShareSlotTest 4 条全绿，既有 ShareRulesTest / SaveRulesTest 不红。

- [x] **Step 5：Commit**

```bash
git add crates/app/gen/android/app/src/main/java/com/oschat/app/ShareSlot.kt \
        crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
        crates/app/gen/android/app/src/test/java/com/oschat/app/ShareSlotTest.kt
git commit -m "fix(m3e): 分享挂起槽改 CAS 清位（ShareSlot）——回调迟到时第二发 intent 不再被无条件清掉"
```
**登记**：这两处 Kotlin 改动**不在装机那份**，归下一次合法重编。

---

### Task 4: 分享暂存目录的孤儿文件（有界修剪）

**出处**：M3c 收口尾巴——`filesDir/oschat-share/` 里的暂存文件只有两条出口会被删
（`SharePlugin.kt:98` 文本内联后 `staged.delete()`、`:103` kind="none" 丢弃），
进了 `files[]` 的那一份在用户取消分享、`buildPayload` 中途 `return null`、或 Task 3 那个被吞掉的第二发之后
**永远留着**；目录既无上限也无清理。

**Files:**
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt`（新增纯函数 `staleStaging`）
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt`（intake 里调用一次）
- Test: `crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt`（追加）

**Interfaces:**
- Produces：`ShareRules.staleStaging(existing: List<Pair<String, Long>>, keep: Set<String>, nowMs: Long, ttlMs: Long): List<String>`
  —— 输入是「目录里现有的 (名字, lastModified)」+「本次载荷正在引用的名字集合」+ 当前毫秒 + TTL，
  输出**该删的名字列表**。纯函数，磁盘与时间都由调用方交进来（可测的全部理由）。
- Consumes：`SharePlugin.intake()` 里 payload 建成之后、`slot.put()` 之前。

- [x] **Step 1（RED）：ShareRulesTest 追加四条**

```kotlin
  @Test fun staleStagingKeepsWhatTheCurrentPayloadReferences() {
    val existing = listOf("a.pdf" to 0L, "b.pdf" to 0L)
    assertEquals(emptyList<String>(),
      ShareRules.staleStaging(existing, setOf("a.pdf", "b.pdf"), nowMs = 10_000L, ttlMs = 60_000L))
  }

  @Test fun staleStagingDeletesUnreferencedOnlyAfterTheTtl() {
    // TTL 内**不删**：上一发还没发出去、Rust 可能正读着那两个字节（发送是异步的，删了就是一发失败）。
    assertEquals(emptyList<String>(),
      ShareRules.staleStaging(listOf("old.pdf" to 9_000L), emptySet(), nowMs = 10_000L, ttlMs = 60_000L))
    // 70_000 - 9_000 = 61_000 > 60_000 才算老过 TTL（61_000 那一发差 8_000 毫秒，仍在窗内）。
    assertEquals(listOf("old.pdf"),
      ShareRules.staleStaging(listOf("old.pdf" to 9_000L), emptySet(), nowMs = 70_000L, ttlMs = 60_000L))
  }

  @Test fun staleStagingDeletesOldUnreferencedEvenWhenSomethingElseIsKept() {
    val existing = listOf("keep.pdf" to 60_000L, "junk.pdf" to 0L)
    assertEquals(listOf("junk.pdf"),
      ShareRules.staleStaging(existing, setOf("keep.pdf"), nowMs = 61_000L, ttlMs = 60_000L))
  }

  @Test fun staleStagingTreatsUnreadableMtimeAsExpired() {
    // lastModified() 对不存在的文件返回 0——0 必须落进「比现在老」那一档，不能因为读不到就永久留着。
    assertEquals(listOf("ghost.pdf"),
      ShareRules.staleStaging(listOf("ghost.pdf" to 0L), emptySet(), nowMs = 61_000L, ttlMs = 60_000L))
  }
```

Run: `cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest --tests '*ShareRulesTest*' 2>&1 | tail -20`
Expected：编译失败 `unresolved reference: staleStaging`。

- [x] **Step 2（GREEN）：ShareRules 里加纯函数**（放在 `disambiguate` 附近，同一文件同一职责族）

```kotlin
  // 暂存目录的有界清理：只删「本次载荷不引用、且老于 TTL」的那些。
  // 为什么不立刻删非引用的：发送是异步的——上一发还躺在输入框里、Rust 可能正读同一批字节，
  // 收了新分享就把旧的清掉会直接制造一次失败发送。TTL 是这条时间窗的显式上界。
  fun staleStaging(existing: List<Pair<String, Long>>, keep: Set<String>, nowMs: Long, ttlMs: Long): List<String> =
    existing.filter { (name, mtime) -> name !in keep && nowMs - mtime > ttlMs }.map { it.first }
```

- [x] **Step 3：SharePlugin 接线（一次调用，一条计数日志）**

`intake()` 里 `slot.put(payload)` **之前**插一段（文件名不进日志，只打条数——spec §3 末的口径）：

```kotlin
    // 暂存目录的有界清理（M3e）：本次载荷引用的那些不动，其余老过 TTL 的删掉。
    pruneStaging(payload)
    slot.put(payload)
```

`SharePlugin` 里新增私有方法（`SHARE_DIR_NAME` 同一层，`File.list()` 为 null 时整段不动）：

```kotlin
  private fun pruneStaging(payload: JSONObject) {
    val dir = File(activity.filesDir, SHARE_DIR_NAME)
    val children = dir.list() ?: return
    val keep = mutableSetOf<String>()
    val files = payload.optJSONArray("files") ?: JSONArray()
    for (i in 0 until files.length()) {
      files.optJSONObject(i)?.optString("name")?.let { if (it.isNotEmpty()) keep.add(it) }
    }
    val now = System.currentTimeMillis()
    val stale = ShareRules.staleStaging(
      children.map { it to File(dir, it).lastModified() }, keep, now, STAGING_TTL_MS)
    var deleted = 0
    for (name in stale) {
      if (File(dir, name).delete()) deleted++
    }
    if (deleted > 0) Log.i(TAG, "share staging pruned=" + deleted)
  }
```

`companion object` 里加 `private const val STAGING_TTL_MS = 24L * 60 * 60 * 1000`（一天：一发未送意图的寿命上限，
远大于一次发送的秒级窗口）。

- [x] **Step 4：复跑 Kotlin 全套 + 编译**

`cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25` → BUILD SUCCESSFUL，
`ShareRulesTest` 全绿（含新增 4 条）。

- [x] **Step 5：Commit**

```bash
git add crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt \
        crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
        crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt
git commit -m "feat(m3e): 分享暂存目录有界清理（ShareRules.staleStaging 纯函数 + TTL 24h）——孤儿文件不再只增不减"
```
**登记**：同样归下一次合法重编。

---

### Task 5: 分享弹层自溢出与目标列表无界（CSS + 离线静态判据）

**出处**：`docs/superpowers/m3-acceptance.md` §7 尾巴第 6 条——`.share-sheet` 在 374px 视口下量到 379px（左右各溢 ~2.5px），
门只断言文档 `scrollWidth` 所以不红；同族的是 `.share-targets` 不设上限（设备多、或某个 `displayName` 很长时，
chip 把盒子撑破 / 弹层纵向无界）。

**Files:**
- Modify: `crates/app/ui/src/glass.css:685-700`（`.share-sheet`）与 `:767`（`.share-targets`，新增 chip 的封顶规则）
- Create: `scripts/m3/share_sheet_checks.mjs`（单源静态判据，纯函数 + CLI）
- Create: `crates/app/ui/test/share-sheet-checks.test.js`（离线回归）
- Modify: `scripts/m3/android_apk.sh`、`scripts/m3/android_apk_release.sh`（步骤② 多调一次这份判据）

**Interfaces:**
- Produces：`judgeShareSheet({ schema: 1, css: [{ name, text }] }) → { fails: string[], passes: string[] }`；
  CLI `node scripts/m3/share_sheet_checks.mjs <glass.css 路径>`（红走 stderr + exit 1；绿把点名读数走 stdout + `SHARE SHEET GATE PASS`）。
- Consumes：源码 `crates/app/ui/src/glass.css`（**不是 dist**：判的是作者声明，读源码一份，不依赖构建）。

判据四条（全部「声明在场且值合规」，不做几何推测）：
1. `.share-sheet` **本体那一条规则**（选择器列表里有整条 `.share-sheet`；`.share-sheet header` 不算本体）里，
   `width` 与 `max-width` **两条都得含 `100vw`**——前者是 `min(520px, calc(100vw - 24px))` 这一形状，
   后者是**新加的保险**（`min()` 要 Chrome 79+，下限机上整条 `width` 被丢弃时 `max-width` 仍撑得住）。
2. `.share-targets` 必须有 `max-height`（`vh` 或 `px` 的**有界**值，`none`/`auto` 不算）+ `overflow-y: auto|scroll`
   + `overscroll-behavior: none`（与窄屏门判据二的逐轴口径同一：可滚的那一轴必须钉）。
3. `.share-targets` 里的 chip 必须**可截断**：`min-width: 0` + `overflow: hidden` + `text-overflow: ellipsis`
   + `white-space: nowrap` 四条同在一条选择器命中 `.share-targets` 后代的规则里。
4. 每条红话点名「哪一条、在哪块」，不许把「找不到」写成「没有该选择器」就算过。

- [x] **Step 1（RED）：写 share-sheet-checks.test.js（8 条）**

覆盖：合规样绿；**空 css 列表 = 判不了必须红**；没有 `.share-sheet` 块红；缺 `max-height` 红；
`max-height: none` 红（**值也要判，不是只判在场**）；缺 `overscroll-behavior` 红；
缺 chip 的 `text-overflow` 红；`.share-sheet` 只写死 `width: 520px`（无 `max-width`）红。

```js
import test from 'node:test'
import assert from 'node:assert/strict'
import { judgeShareSheet } from '../../../../scripts/m3/share_sheet_checks.mjs'

const SHEET = '.share-sheet{position:fixed;left:50%;width:min(520px, calc(100vw - 24px));max-width:calc(100vw - 24px)}'
const TARGETS = '.share-targets{display:flex;flex-wrap:wrap;gap:8px;max-height:32vh;overflow-y:auto;overscroll-behavior:none}'
const CHIP = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}'
const ok = [{ name: 'glass.css', text: [SHEET, TARGETS, CHIP].join('\n') }]
const judge = (css) => judgeShareSheet({ schema: 1, css })

test('合规样张全绿', () => {
  const r = judge(ok)
  assert.deepEqual(r.fails, [], r.fails.join('\n'))
  assert.equal(r.passes.length >= 3, true)
})

test('空 css 列表 = 判不了，必须是红（一条 CSS 都没交进来不许当绿）', () => {
  const r = judge([])
  assert.equal(r.fails.length >= 1, true, JSON.stringify(r))
  assert.match(r.fails.join('\n'), /判不了/)
})

test('没有 .share-sheet 块 = 判不了，必须是红', () => {
  const r = judge([{ name: 'glass.css', text: '.other{color:red}' }])
  assert.equal(r.fails.length >= 1, true, JSON.stringify(r))
})

test('.share-targets 缺 max-height 要红', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{display:flex;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('max-height: none 要红——值也得有界，不是只判在场', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:none;overflow-y:auto;overscroll-behavior:none}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-height/)
})

test('可滚那一轴没钉 overscroll 要红（与窄屏门逐轴口径同一）', () => {
  const r = judge([{ name: 'g.css', text: SHEET + '\n.share-targets{max-height:32vh;overflow-y:auto}\n' + CHIP }])
  assert.match(r.fails.join('\n'), /overscroll/)
})

test('chip 少了 text-overflow 要红（长 displayName 撑破盒子那条洞）', () => {
  const bad = '.share-targets .act{min-width:0;max-width:100%;overflow:hidden;white-space:nowrap}'
  const r = judge([{ name: 'g.css', text: SHEET + '\n' + TARGETS + '\n' + bad }])
  assert.match(r.fails.join('\n'), /text-overflow/)
})

test('.share-sheet 只写死 width、没有 viewport 上界要红', () => {
  const bad = '.share-sheet{position:fixed;width:520px}'
  const r = judge([{ name: 'g.css', text: bad + '\n' + TARGETS + '\n' + CHIP }])
  assert.match(r.fails.join('\n'), /max-width/)
})
```

Run: `node --test crates/app/ui/test/share-sheet-checks.test.js`
Expected：`Cannot find module .../share_sheet_checks.mjs` ——文件还没有，这就是 RED。

- [x] **Step 2（GREEN）：写最小实现 `scripts/m3/share_sheet_checks.mjs`**

形状照 `es_floor_judge.mjs`：`SCHEMA = 1`、纯函数 `judgeShareSheet`、CLI 只在绿的时候打 stdout、红走 stderr + exit 1。
**按块切，不按全文子串**——子串计数在 es_floor 已经翻过车（`inset` ×16）。整份实现：

```js
#!/usr/bin/env node
// 分享弹层的 CSS 声明判据（M3e-T5）：只判决，不测量、不改 CSS。
// 读的是**源码** glass.css（作者的声明），不是 dist——dist 里这几条会被 lightningcss 重写，
// 判据跟着重写后的形状走，就会随构建器版本漂。
import { readFile } from 'node:fs/promises'
import { basename, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const SCHEMA = 1

const stripComments = (text) => String(text ?? '').replace(/\/\*[\s\S]*?\*\//g, ' ')

// 「选择器 { 声明 }」的**顶层**块。花括号配平扫描，深度 >0 的内容整块跳过：
// @media/@supports 里的嵌套本判据不看——这四条都是无条件的布局声明，将来真要按媒体查询分档，
// 判据得连这条一起改，不能让它悄悄只查外层。
// 扫不到配平的右括号（截断/损坏的 CSS）就停，剩下字节不产块 ⇒ 对应判据落回「这块不存在」= 红，不空过。
const parseBlocks = (text) => {
  const src = stripComments(text)
  const out = []
  let i = 0
  let chunkStart = 0
  while (i < src.length) {
    if (src[i] !== '{') { i++; continue }
    const sel = src.slice(chunkStart, i).trim()
    let depth = 1
    let j = i + 1
    while (j < src.length && depth > 0) {
      if (src[j] === '{') depth++
      else if (src[j] === '}') depth--
      j++
    }
    if (depth !== 0) break
    if (sel && !sel.startsWith('@')) {
      out.push({ sel, decls: parseDecls(src.slice(i + 1, j - 1)) })
    }
    i = j
    chunkStart = j
  }
  return out
}

// 一条声明 = 「属性: 值」。CSS 用分号分隔声明，值里不会有分号；calc()/min() 里只有逗号和空格，
// 所以按分号切不会把值劈开。属性名与值统一小写：CSS 这两者本就 ASCII 大小写不敏感，判据不该因大小写漂红绿。
const parseDecls = (body) => {
  const m = new Map()
  for (const raw of body.split(';')) {
    const d = raw.trim()
    if (!d) continue
    const k = d.indexOf(':')
    if (k <= 0) continue // 没冒号（或空属性名）不是声明：丢掉，不猜它是什么
    m.set(d.slice(0, k).trim().toLowerCase(), d.slice(k + 1).trim().toLowerCase())
  }
  return m
}

// 选择器命中按**选择器列表里的整条**判，不吃裸子串：子串会把 `.share-sheet` 判到 `.share-sheet-inner`
// 那种别的东西上，`.share-sheet header` 会被读成弹层本体（那条 379px 的读数就来自把它当本体）。
const parts = (sel) => sel.split(',').map((p) => p.trim()).filter(Boolean)
const isSelf = (cls, b) => parts(b.sel).some((p) => p === '.' + cls)
const isDesc = (cls, b) =>
  parts(b.sel).some((p) => p !== '.' + cls && new RegExp('^\\.' + cls + '(?=[\\s>+~])').test(p))
const boundedSize = (v) => /\d(\.\d+)?(vh|px|%)/.test(v ?? '')
const viewportBound = (v) => /100vw/.test(v ?? '')

/// 纯判决。reading = { schema, css: [{name, text}] }
export function judgeShareSheet(reading) {
  const fails = []
  const passes = []
  const bail = (msg) => ({ fails: [...fails, msg], passes })

  if (!reading || reading.schema !== SCHEMA) {
    return { fails: [`判不了：读数格式不是 v${SCHEMA}（schema=${reading && reading.schema}）`], passes }
  }
  if (!Array.isArray(reading.css) || reading.css.length === 0) {
    return bail('判不了：一份 CSS 都没交进来（空读数不算过）')
  }
  const files = []
  for (const f of reading.css) {
    if (!f || typeof f.name !== 'string' || typeof f.text !== 'string') {
      return bail('判不了：css 读数里有条目缺 name 或 text')
    }
    files.push({ name: f.name, blocks: parseBlocks(f.text) })
  }
  const where = files.map((f) => f.name).join('、')
  const find = (cls, desc) =>
    files.flatMap((f) => f.blocks.filter((b) => (desc ? isDesc(cls, b) : isSelf(cls, b))).map((b) => ({ ...b, file: f.name })))

  // ① 弹层本体的宽度必须系在 viewport 上，且同块得有 max-width 那条保险。
  //    width 里的 min() 是 Chrome 79+；下限机（CDY-AN00 = Chrome/78）会整条丢掉它，
  //    那时只剩 max-width:calc(100vw …) 撑得住——§7 尾巴第 6 条那条 379px 就是这么来的。
  const sheet = find('share-sheet', false)
  if (sheet.length === 0) fails.push(`${where} 里没有 .share-sheet 这一块——判不了就是红，不算过`)
  for (const b of sheet) {
    const w = b.decls.get('width')
    const mw = b.decls.get('max-width')
    const bad = []
    if (w === undefined) bad.push('width 未写')
    else if (!viewportBound(w)) bad.push(`width:${w} 不是 viewport 相对上界（写死 px 会自溢出）`)
    if (mw === undefined) bad.push('缺 max-width:calc(100vw …)——min() 要 Chrome 79+，下限机丢掉 width 时这条是唯一的保险')
    else if (!viewportBound(mw)) bad.push(`max-width:${mw} 没系在 100vw 上`)
    if (bad.length) fails.push(`${b.file} 的 ${b.sel}：${bad.join('；')}`)
    else passes.push(`${b.file} 的 ${b.sel} width=${w} max-width=${mw}（两条都系在 100vw 上）`)
  }

  // ② 目标列表：有界 + 自己滚 + 钉住可滚那一轴的 overscroll（与窄屏门判据二逐轴口径同一）。
  const targets = find('share-targets', false)
  if (targets.length === 0) fails.push(`${where} 里没有 .share-targets 这一块——判不了就是红，不算过`)
  for (const b of targets) {
    const mh = b.decls.get('max-height')
    const oy = b.decls.get('overflow-y')
    const ob = b.decls.get('overscroll-behavior')
    const bad = []
    // 值也要判，不是只判在场：max-height:none/auto 恰恰是「有界」的反面。
    if (mh === undefined) bad.push('缺 max-height（圈内设备一多，这张 fixed 弹层就往下长出界）')
    else if (!boundedSize(mh)) bad.push(`max-height:${mh} 不是有界值（vh/px/% 才算）`)
    if (oy !== 'auto' && oy !== 'scroll') bad.push(`overflow-y:${oy ?? '未写'} 不是 auto|scroll——有界了却滚等于砍内容`)
    if (ob !== 'none') bad.push(`overscroll-behavior:${ob ?? '未写'} 没钉住 none——滚到边界会带着整页走`)
    if (bad.length) fails.push(`${b.file} 的 ${b.sel}：${bad.join('；')}`)
    else passes.push(`${b.file} 的 ${b.sel} max-height=${mh} overflow-y=${oy} overscroll-behavior=${ob}`)
  }

  // ③ chip 必须**截得下来**：四条在同一条规则里才算。flex 子项默认 min-width:auto，
  //    缺 min-width:0 时 overflow:hidden 根本不生效——分两条规则「各自成立」不等于合起来管用。
  const CHIP = [['min-width', '0'], ['overflow', 'hidden'], ['text-overflow', 'ellipsis'], ['white-space', 'nowrap']]
  const chips = find('share-targets', true)
  if (chips.length === 0) {
    fails.push(`${where} 里没有命中 .share-targets 后代的规则——chip 的截断四条款判不了就是红`)
  } else {
    const scored = chips.map((b) => ({ b, missing: CHIP.filter(([k, v]) => b.decls.get(k) !== v) }))
    const good = scored.find((s) => s.missing.length === 0)
    if (good) {
      passes.push(`${good.b.file} 的 ${good.b.sel} 截断四条款齐（${CHIP.map(([k]) => k).join(' / ')}）`)
    } else {
      const best = scored.sort((x, y) => x.missing.length - y.missing.length)[0]
      fails.push(
        `${best.b.file} 的 ${best.b.sel} 缺 ${best.missing.map(([k, v]) => `${k}:${v}`).join(' / ')}` +
          '——长 displayName 会把这一排撑破',
      )
    }
  }
  return { fails, passes }
}

const main = async () => {
  const paths = process.argv.slice(2)
  if (paths.length === 0) {
    process.stderr.write('用法：node scripts/m3/share_sheet_checks.mjs <glass.css> [更多 .css …]\n')
    process.exit(2)
  }
  const css = []
  for (const p of paths) {
    const abs = resolve(p)
    css.push({ name: basename(abs), text: await readFile(abs, 'utf8') })
  }
  const { fails, passes } = judgeShareSheet({ schema: SCHEMA, css })
  if (fails.length) {
    for (const f of fails) process.stderr.write(`FAIL ${f}\n`)
    process.exit(1)
  }
  for (const p of passes) process.stdout.write(`${p}\n`)
  process.stdout.write('SHARE SHEET GATE PASS\n')
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main()
}
```


- [x] **Step 3：glass.css 落三处改动**

改动一是 `.share-sheet` 整块（现 `crates/app/ui/src/glass.css:685-698`）**只有 width 一条上界**，
`min()` 在 Chrome 79+ 才有，下限机（CDY-AN00 = Chrome/78）整条丢掉 ⇒ 没有别的声明兜住宽度。
**替换整块为**（除新增那两行，其余声明与顺序一字不动）：

```css
.share-sheet {
  position: fixed;
  z-index: 12;
  left: 50%;
  bottom: calc(18px + env(safe-area-inset-bottom, 0px));
  transform: translateX(-50%);
  width: min(520px, calc(100vw - 24px));
  /* M3e：min() 要 Chrome 79+，下限机会整条丢掉 ⇒ 同块再钉一条 viewport 上界，
     丢掉 min() 时这张弹层仍然不可能比视口宽。§7 尾巴第 6 条那条 379px 就是这么来的。 */
  max-width: calc(100vw - 24px);
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px 16px;
  border-radius: 18px;
  background: var(--panel-solid);
}
```

改动二是 `.share-targets` 整块（现 `:767-771`）**替换为**：

```css
.share-targets {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  /* M3e：目标列表以前无界——圈内设备一多，这张 fixed 弹层就往下长到出界。
     有界 + 自己滚 + 钉住 overscroll，与 .share-files 同一形状（窄屏门判据二逐轴口径要求后一条）。 */
  max-height: 32vh;
  overflow-y: auto;
  overscroll-behavior: none;
}

/* M3e：chip 里的 displayName 是用户自己起的，长度不可控；flex 子项默认 min-width:auto，
   一个长名字会把整排撑破。四条款一起写才截断得下来（缺 min-width:0 时 overflow 不生效）。 */
.share-targets .act {
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
```

- [x] **Step 4：真实源码过判据**

```bash
node scripts/m3/share_sheet_checks.mjs crates/app/ui/src/glass.css   # 期望 exit 0 + SHARE SHEET GATE PASS
node scripts/m3/es_floor_judge.mjs crates/app/ui/dist                # 期望仍绿（多出的 gap/… 点名不判红）
npm test --prefix crates/app/ui                                      # 期望 167 + 8 = 175 绿
```

- [x] **Step 5：两道 APK 门接线**（与 es_floor 同一位置、同一形状）

```bash
node scripts/m3/share_sheet_checks.mjs crates/app/ui/src/glass.css \
  || { echo "② 分享弹层的 CSS 声明没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }
```
脚本顶注的步骤②那一行同步改成「vite build + 前端下限门 + 分享弹层判据」。

- [x] **Step 6：Commit**

```bash
git add crates/app/ui/src/glass.css scripts/m3/share_sheet_checks.mjs \
        crates/app/ui/test/share-sheet-checks.test.js scripts/m3/android_apk.sh scripts/m3/android_apk_release.sh
git commit -m "fix(m3e): 分享弹层 viewport 上界 + 目标列表有界可滚 + chip 截断；判据单源 share_sheet_checks.mjs 接进两道门"
```
**登记**：CSS 改动**不在装机那份**，归下一次合法重编。

---

### Task 6: logcat 出口按 target 分 tag（easytier 系不再落进归档白名单）

**出处**：`docs/superpowers/m3-acceptance.md` §7 尾巴第 8 条——`crates/app/src/logcat.rs` 把所有 tracing 事件
都写进**同一个 tag `oschat`**，取证白名单 `adb logcat -s oschat:V …` 是**按 tag 过滤、不按字段过滤**，
而 easytier 的 WARN 会把整个 `NetworkIdentity` Debug-print 出来（`network_name` / `network_secret` /
`network_secret_digest` / 对端 URL 与 IP）。本轮实测无非空凭证，但这个形状一旦上游打出真 secret 就直接进归档。

**Files:**
- Modify: `crates/app/src/logcat.rs`（`TAG` 旁边加 `UPSTREAM_TAG` + 纯函数 `tag_for_target`；`LogcatGuard` 携带 tag；
  `make_writer_for(meta)` 按 `meta.target()` 选 tag；`emit` 收 tag 参数）
- Modify: `docs/superpowers/m3-acceptance.md` §8 的「取证过滤器」那一块（白名单不加 `oschat-upstream`，写明为什么）

**Interfaces:**
- Produces：`pub fn tag_for_target(target: &str) -> &'static str`（桌面也编译、也单测）；
  常量 `TAG = "oschat"`（**不变**，既有清单与门读数都钉它）、`UPSTREAM_TAG = "oschat-upstream"`。
- Consumes：`tracing_subscriber::fmt::MakeWriter::make_writer_for(&'a self, meta: &Metadata<'_>) -> Self::Writer`
  （**已核对**：tracing-subscriber 0.3.23 `src/fmt/writer.rs:208` 的 provided method，默认转调 `make_writer`；
  `src/fmt/fmt_layer.rs:1049,1059` 在事件路径上调的是 `make_writer_for(event.metadata())` ⇒ 分 tag 真的会生效）。

规则（刻意窄，只挡上游）：`target` 以 `easytier` 开头（含 `easytier_core`、`easytier_proto`）→ `UPSTREAM_TAG`；
其余一律 `TAG`。**tauri / vue / 自家 crate 不进上游档**——这条判据要挡的是「上游 Debug-print 凭证形状」，不是别人的噪声。

- [x] **Step 1（RED）：Rust 单测三条**

```rust
    #[test]
    fn upstream_targets_get_their_own_tag() {
        // 归档白名单是 `-s oschat:V …`，按 tag 过滤。easytier 的 WARN 会把整个 NetworkIdentity
        // 打在行里（network_name/network_secret/digest/对端 URL），以前它们和本机日志同一个 tag ⇒ 一旦上游
        // 打出真 secret 就整块落进归档。分流到 oschat-upstream 后，白名单**结构上**收不到它。
        assert_eq!(tag_for_target("easytier_core::connectivity::manual"), UPSTREAM_TAG);
        assert_eq!(tag_for_target("easytier_proto::transport::udp::stun"), UPSTREAM_TAG);
        assert_eq!(tag_for_target("easytier"), UPSTREAM_TAG);
    }

    #[test]
    fn own_and_third_party_targets_stay_on_the_main_tag() {
        assert_eq!(tag_for_target("app::commands"), TAG);
        assert_eq!(tag_for_target("osnet::control"), TAG);
        assert_eq!(tag_for_target("osshare::outbox"), TAG);
        assert_eq!(tag_for_target("tauri::runtime"), TAG);
        assert_eq!(tag_for_target(""), TAG);
    }

    #[test]
    fn upstream_tag_is_not_a_prefix_of_the_main_tag() {
        // adb logcat 的 tag 过滤是**全等**匹配，但这条判据依赖的是人抄的那行白名单；
        // 万一哪天把 `-s oschat*` 这种形状写进清单，前缀关系会一次把上游全捞回来。
        assert!(!UPSTREAM_TAG.starts_with(TAG), "两条 tag 不能是前缀关系");
        assert_eq!(UPSTREAM_TAG, "oschat-upstream");
    }
```
> 第三条里 `!UPSTREAM_TAG.starts_with(TAG)` 是**故意会红**的：`"oschat-upstream"` 确实以 `"oschat"` 开头。
> 它的价值是把风险写死在测试里——所以这一条改判**形状**而不是判前缀：断言「多出的那一段以 `-` 开头」，
> 并注释写清「`-s oschat:*` 是全等匹配，前缀关系只在有人改写成通配时才有害」。最终那一条写成：

```rust
    #[test]
    fn upstream_tag_differs_from_main_tag_by_a_whole_suffix() {
        // adb 的 `-s oschat:V` 是**全等**匹配 tag，前缀关系本身无害；有害的是有人把白名单写成通配。
        // 这条钉的是「两条 tag 只差一个完整后缀段」这个形状，写清它为什么可以接受。
        assert_eq!(UPSTREAM_TAG, "oschat-upstream");
        assert!(UPSTREAM_TAG.starts_with(TAG), "命名上是同族（肉眼归类好读）");
        assert!(UPSTREAM_TAG[TAG.len()..].starts_with('-'), "多出的一段必须以 - 开头，不许 `oschatupstream` 那种歧义形");
    }
```

Run: `cargo test -p app --lib logcat 2>&1 | tail -20`
Expected：`unresolved reference: tag_for_target`（以及 `UPSTREAM_TAG`）——RED。

- [x] **Step 2（GREEN）：实现**

```rust
pub const TAG: &str = "oschat";
/// easytier 系（含 `easytier_core` / `easytier_proto`）走这一条独立 tag。
/// 原因在 logcat.rs 顶注与验收档 §7.8：**tag 过滤挡不住字段**，上游 WARN 里 Debug-print 的
/// `NetworkIdentity` 带 network_name / network_secret / digest / 对端 URL。分 tag 之后，
/// 归档白名单（`-s oschat:V oschat-platform:V oschat-service:V oschat-share:V`）**结构上**收不到它；
/// 真要诊断重连那 318 条 WARN，显式往白名单里加 `oschat-upstream:V`，加的人当场知道自己捞进了什么。
pub const UPSTREAM_TAG: &str = "oschat-upstream";

/// 按 tracing target 选 logcat tag。纯函数、桌面也编译（这条判据归 `cargo test -p app --lib`）。
pub fn tag_for_target(target: &str) -> &'static str {
    if target.starts_with("easytier") { UPSTREAM_TAG } else { TAG }
}
```

`LogcatGuard` 从单元结构改成 `pub struct LogcatGuard { tag: &'static str }`；
`MakeWriter` 实现里（**签名已按 0.3.23 源码核对**，`src/fmt/writer.rs:208`）：

```rust
    fn make_writer(&'a self) -> LogcatGuard { LogcatGuard { tag: TAG } }
    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> LogcatGuard {
        LogcatGuard { tag: tag_for_target(meta.target()) }
    }
```

`write()` / `flush()` 里两处 `drain_lines(&mut v, emit)` 改成 `drain_lines(&mut v, |l| self.emit(l))`，
并把 `fn emit(line: &str)` 改成 `impl LogcatGuard { fn emit(&self, line: &str) }`（android 分支里
`CString::new(self.tag)`）。`thread_local! { LINE_BUF }` 与 `drain_lines` 一字不动。

> 核对到的事实（2026-10-17 grep `tracing-subscriber-0.3.23/src/fmt/writer.rs`）：
> `fn make_writer_for(&'a self, meta: &Metadata<'_>) -> Self::Writer` 是 `MakeWriter` 的 **provided method**
> （默认实现转调 `make_writer`），参数类型是 `tracing_core::Metadata`（`tracing::Metadata` 是同一条的 re-export，
> `tracing-0.1.44/src/lib.rs:967`），**不是** `CallsiteMetadata`；`Metadata::target()` 直接返回 `&'a str`
> （`tracing-core-0.1.*/src/metadata.rs:295`），没有 `.name()` 那一层。
> 判据不随签名漂：真要换版本，以 `cargo doc` 里的签名为准改调用点。
> 拿不到 meta（比如 fmt layer 走 `make_writer`）就停下报 BLOCKED，别把这条尾巴写成一堆没测的分支。

- [x] **Step 3：复量**

```bash
cargo test -p app --lib 2>&1 | tail -15          # 期望全绿（含新增 3 条）
cargo fmt --all && cargo test -p app --lib 2>&1 | tail -5
bash -n scripts/m3/android_apk.sh                # 本任务不动脚本，这道只是习惯
```

- [x] **Step 4：文档同步**（`docs/superpowers/m3-acceptance.md`）
- §7 尾巴第 8 条改成「已收窄（M3e-T6）：easytier 系走 `oschat-upstream`，白名单结构上收不到」；
- §8「取证过滤器」那段命令**保持不变**，紧跟一句：白名单里没有 `oschat-upstream`，
  诊断重连超时那类上游 WARN 时要显式加，加了就知道归档里从此有对端身份形状。

- [x] **Step 5：Commit**

```bash
git add crates/app/src/logcat.rs docs/superpowers/m3-acceptance.md
git commit -m "fix(m3e): logcat 出口按 target 分 tag（easytier 系→oschat-upstream）——按 tag 过滤的归档白名单结构上收不到上游凭证形状"
```
**登记**：Rust 改动归下一次合法重编（`libapp.so` 在包里那份才是装机读的字节）。

---

### Task 7: 既有门全量复量 + 文档回填（本档不重编）

**Files:**
- Modify: `docs/superpowers/m3-acceptance.md`（新增 §10 或把各条尾巴的状态戳改到「M3e 已落码，读数如下」）
- Modify: `docs/superpowers/plans/2026-10-17-m3e-carried-open.md`（本档自审与结论）

- [x] **Step 1：全套便宜门复量（当场重跑，不引用旧数）**

```bash
npm test --prefix crates/app/ui
node scripts/m3/es_floor_judge.mjs crates/app/ui/dist        # 先 npm run build，dist 新鲜
bash scripts/m2/ui_budget.sh
node scripts/m3/narrow_viewport_judge.mjs 2>&1 | head -3     # 无参数应报用法、exit≠0（契约不变）
cargo test -p app --lib
cargo test --workspace 2>&1 | tail -20
cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25
bash -n scripts/m3/android_apk.sh scripts/m3/android_apk_release.sh
```
逐条记下实测数字（测试条数、gzip 字节、gradle 的 executed/up-to-date）。

- [x] **Step 2：离线判据对真实源码/产物各跑一发**（`share_sheet_checks.mjs` 吃 `glass.css`、`es_floor_judge.mjs` 吃 `dist`）

- [x] **Step 3：文档回填**——四处尾巴状态：§7.6（弹层自溢出）、§7.8（logcat tag）、
ledger Task 185 的 out-of-scope 那条、M3c spec §3 的挂起槽段（只加「清槽改 CAS」一句勘误，不改设计叙述）。
每条都要写「落码在仓里、**不在装机那份**，归下一次合法重编」，并把本档实测数字落进去。

- [x] **Step 4：Commit**

```bash
git add docs/superpowers/m3-acceptance.md docs/superpowers/plans/2026-10-17-m3e-carried-open.md
git commit -m "docs(m3e): 五条尾巴的状态戳 + 本档复量读数（不重编，改动全归下一次合法重编）"
```

- [x] **Step 5：最终全分支评审**（`superpowers:requesting-code-review` 的最强模型，区间 `14cb55d..HEAD`）
+ 一轮修复 + 窄复评，然后按 `superpowers:finishing-a-development-branch` 收口（本仓无 remote ⇒ 选项落在「留在 main」）。
**结论 With fixes**：两条 Important 全部当场亲验为真并按 TDD 修复（`3af4023` 值判据整值锚定、`0dbaabd` 挂起槽改
`AtomicReference.compareAndSet`），五条 Minor 的裁定与两轮计数见 `m3-acceptance.md` §10 第 4 段。
**窄复评又是 With fixes**（0 Critical / 1 Important F1 / 7 Minor F2..F8）：Important-1 判已闭（复评者自建夹具量出修复前
`hits` 2–7、修复后 6/6 恒为 1），Important-2 判**样张闭、那一族没闭**——F1 是同一个坑换了一种写法（`calc(100vw*1.1)`）。
第二轮修复 `492b644`/`3b80fa6`/`0840ebd`，裁定与收口读数（judge 族 **23/23**、UI **191/191**、gradle **22** 0 红、
8 红 + 6 绿对抗扫）见 §10 **第 5 段**；F5 登记不修的理由也在那一段。

---

## 本档自审与结论（controller 内联执行，2026-10-17 晚）

**1. 范围对账**：计划列的五条尾巴全部落码，一条没漏——Task 2 `58084a8`、Task 3 `10e4561`、Task 4 `55c61a9`、
Task 5 `03b661e`、Task 6 `516ccf2`；Task 1（es2018 下限）在开工前就已完成并提交（`14cb55d` + `965ec7c`）。
Task 7 收尾自己又落了六发：`eb12e5b`（补两条 fail-closed 测试）、`d20613f`（CAS 勘误进 spec §3 + ShareSlot 机制文案）、
`1ea8cd3`（§10 状态戳 + 复量读数 + 本节自审）、终审修复轮 `3af4023`（值判据整值锚定 + 6 条测试）、
`0dbaabd`（挂起槽改 `AtomicReference.compareAndSet` + 2 条并发测试 + spec §3 二次勘误）、`d9f43db`（Minor-3 逐轴口径注释）、
`f1d8afa`（终审一轮回填）。窄复评第二轮修复又落三发：`492b644`（F1 判方向 + F2 小数 + F3 共用单位表 + F4 `!important` 上移到
`parseDecls`，judge 族 16→23）、`3b80fa6`（F7 全类只留一处 CAS + F6/F8 注释真值）、`0840ebd`（F5 头注释分清消费与交付链 +
spec 那句一次观测改成实测区间）。
每条都配了**离线可复跑**的判据，符合「不加真机判据」的裁决；**没有跑过任何 APK 重编**，
五条改动凡进包的都登记给下一次合法重编，状态戳与复量读数写在 `m3-acceptance.md` **§10**。

**2. 计划自身的四条缺陷/偏差（登记，不改写计划正文——正文是执行时的历史快照）**：
- **Step 1 那条 `narrow_viewport_judge.mjs 2>&1 | head -3` 测不出它自己声明的东西**：注释要求「无参数应报用法、exit≠0」，
  而管道后的 `$?` 读的是 `head`（我第一次照抄跑，读出来是 `exit=0` ⇒ 假绿）。去掉管道复跑得 **exit=2**，用法行照打。
  这条与 `reference-shell-gate-pipefail` 里那十三类坑同源，后续档的门命令别把 `exit code` 接在管道后面。
- **计划写的尾巴编号与实际位置不符**：正文说「§7.6 / §7.8」，而那份尾巴清单实际在 **§8 末**（§7 是平台面 U56–U60）。
  戳打在真位置（§8 尾巴第 6、8 条）+ §10 汇总，没有为了对齐编号去搬清单。
- **计划 Task 5 引用的 `crates/app/ui/src/components/ShareSheet.vue` 不存在**，实际是 `crates/app/ui/src/ShareSheet.vue`；
  计划断言的 chip class `.act` 在 `:48` **实测确认**（`<button class="act">`）后才写进判据的 `CHIP` 条款。
- **计划的 175 条前端测试基线过期**：那行写在 Task 2 加测试之前（167 + 8），Task 5 收口时实际 **176/176**；
  Task 7 复量又补了两条 fail-closed ⇒ **178/178**；终审修复轮再补 6 条骗绿值 ⇒ **184/184**；窄复评第二轮修复再补 7 条
  ⇒ 本档收口读数 **191/191**（含 judge 族 23 条）。
  不是缺口，是基线漂移；已在 ledger 记账。

**3. 一处 controller 级裁定（未落码的事）**：计划 Task 6 Step 3 让跑 `cargo fmt --all`，而这在 HEAD 上**不干净**——
一次 churn **49 个文件 / +2611 −805**，全是超长行的换行归一，与本档无关。当场只保留 `crates/app/src/logcat.rs`，
其余 49 处 `git checkout --` revert（那批字节全部由我刚跑的 fmt 产生，不含人工工作）。
**Ruling**：后续各档**不要**再跑全量 fmt，只对本档碰过的文件用 `rustfmt --check --edition 2021 <file>` 判；
要不要单发一次 `chore: cargo fmt --all` 归用户裁定，已登记为 `m3-acceptance.md` §8 尾巴第 10 条。

**4. 判据形状自检（对照 M3c/M3d 立下的纪律）**：五处判决全部做成纯函数（`judgeOverscroll` / `ShareSlot.clearIfSame` /
`ShareRules.staleStaging` / `judgeShareSheet` / `tag_for_target`），磁盘、时间、DOM、Android 都由调用方交进；
两份 `.mjs` 都守「红话只上 stderr、stdout 只在全部判据过时打、门吃 exit code」；`judgeShareSheet` **判不了即红**，
四条 fail-closed 路径（空 CSS 读数、整块找不到（花括号不配平时也落进这条）、`css` 条目缺 `name`/`text`、读数 `schema` 不是 v1）
里前两条 Task 5 就钉了测试，**后两条没钉住**——Task 7 复量时补了两条测试，并用变异检验证明它们测的正是那两个分支：
把两处 bail 注释掉 ⇒ 恰好这两条红、其余 8 条仍绿；复原后 `git diff -- scripts/m3/share_sheet_checks.mjs` 为空。
**终审轮把同一条 fail-closed 纪律挪到了「值」这一格**：`boundedSize`/`viewportBound` 从吃子串的正则改成拆 token +
整值锚定 + 白名单单位，认不出的 token 一律算野 ⇒ 红（四种实测骗绿值见 §10 第 4 段），该族 10→**16** 条；
**窄复评轮同一条纪律再往前挪半格**：「整值里含 `100vw`」仍不是「系在 `100vw` 上」——上界要判**方向**，
`+`/`*`/`/`/`max()`/`clamp()` 都能把它往宽里推 ⇒ 红，该族 16→**23** 条（四种新反例 + 三种误红正例）。
`staleStaging` 与 `capBytes` 同族：**只删调用方交进来的名字**，判据不碰文件系统。

**5. 终审一轮修复的两条 Important（都是「注释/判据说的比代码做的多」）**：
- `ShareSlot`：注释与 spec 都写「CAS」，代码是 `@Volatile var` + 先 `if` 后写 = **读—比—清三步**。`@Volatile` 只给可见性，
  `@Synchronized take()` 挡不住主线程的 `put()`/`clearIfSame()` ⇒ 两条 ack 路（WebView 线程的 `deliver()` 回调、
  插件命令线程的 `takePendingShare`）拿同一个 payload 齐进 `clearIfSame` 会**都返回 true**，同一发分享被 ack 两次。
  RED 实测 `hits = 2`，修复后恒为 1（`0dbaabd`）。并发用例的骨架换过三种写法才撞得出那个纳秒窗口，三次失败的形状记在 ledger，
  成立的那条是「八线程先在同一个 volatile 上热自旋、主线程改号发令」。
- `share_sheet_checks`：判据守的是「上界真的存在」，而子串正则的失效方式是**静默放行**——`calc(1100vw/10)` 里确有 `100vw`
  子串，值是 110vw（比视口还宽的上界等于没有上界）。改完真源码仍 **exit 0**，说明收紧只打掉野值、没打掉合规写法（`3af4023`）。
窄复评只喂修复轮那两个 commit 的 diff（`re-review-fix-round` 报告落在本档工作目录）。**结论 With fixes：0 Critical /
1 Important / 7 Minor**，Important-1 判**已闭**（复评者自建同形状夹具量出修复前 `hits` 2、3、7、5、7、5，修复后 6/6 恒为 1
且从未 0 ⇒ 那条 `assertEquals(1, hits)` 不是运气绿），Important-2 **四条样张闭、那一族没闭**（F1：`calc(100vw*1.1)`、
`calc(100vw + 1px)` 换一种写法把 110vw 那条反例重新走进来，CLI exit 0 复现）。F1..F8 的第二轮修复与逐条裁定、收口前的
**8 红 + 6 绿**对抗扫都在 `m3-acceptance.md` **§10 第 5 段**。

**6. 结论**：本档以「落码 + 离线判据 + 文档状态戳」三件齐全收口，**没有**新增任何真机判定，也**没有**宣称任何装机证据。
下一档开工条件照 §10 末段：一次合法重编（要单独授权）把进包的那一份（Kotlin `10e4561`/`55c61a9`/`0dbaabd`/`3b80fa6`/`0840ebd`、
`dist` 里的 `03b661e`、Rust `516ccf2`）带进包里，之后 U62–U70 那一族才谈得上复验；判据脚本（`58084a8`/`3af4023`/`492b644`）本来就不进 APK。
