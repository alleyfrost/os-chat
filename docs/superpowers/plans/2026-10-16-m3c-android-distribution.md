# M3c — Android 分享面板 / MediaStore 另存 / release 签名分发 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让手机上「分享进 oschat」和「把收到的文件存到公开位置」两条路真的走得通，并产出一条用我们自己的 keystore 签好名的 release APK——同时把 `docs/superpowers/m3-acceptance.md` §7.3 的八格清单整份带进同一辆车。

**Architecture:** 分享入向走 route B：Kotlin 侧本地 `SharePlugin` 实现框架已经存在的 `load(webView)` 钩子并在 `onNewIntent` 里接 `ACTION_SEND`，把 `content://` 流式拷进 `filesDir/oschat-share/`，再用 `evaluateJavascript` 推给页面；发出去复用既有的 `send_text` / `send_file`，不新造传输。MediaStore 另存走 Kotlin `PlatformPlugin.saveToMedia`（API ≥ 29 用 `MediaStore.Downloads` + `IS_PENDING`，24–28 退到 `getExternalFilesDir`），Rust 侧只管句柄、拷贝与文案单源。release 签名是纯 gradle `signingConfigs`（tauri-cli 2.12.2 里没有任何 release 签名逻辑），keystore 与口令全在仓外/git-ignored。

**Tech Stack:** Kotlin 1.9 / AGP（compileSdk 37、minSdk 24、targetSdk 37）、tauri-android `app.tauri.plugin.Plugin`、Rust + tauri 2.12.3 + `run_mobile_plugin_async`、Vue 3 + 自建 store（无 pinia）、node:test、bash + node 门脚本、gradle `signingConfigs` 与 `Properties()` 配置期读取（照 `tauri.properties` 那块的现存形状）。

**Spec:** `docs/superpowers/specs/2026-10-16-m3c-android-distribution-design.md`（提交 `949c7b8`，265 行）——本计划从它论证，执行时两份一起读。

## Global Constraints

- **TDD**：每个新逻辑单元先写会失败的测试、看过失败、再写最小实现。纯判据（Kotlin `ShareRules`、Rust `save_media_copy` / `extract_pending` / `save_mode_for`、JS `normalizeShare`）都有单元测试；跨进程/真机部分以门脚本 + 装机 U 项验收。
- **`secret` / `device_token` 绝不进 IPC 响应、绝不进日志**（logcat 与 stderr 同闸）。
- **`oschat.toml` 取值一律不进日志**；`secret`/`device_token`/任何私钥形态不入仓、不入日志、不入截图。
- **keystore 本体、`keystore.properties`、口令三者不入仓、不入 argv**（文件里只允许 `env:VARNAME` 形态的取值，gradle 侧解析成 env 读取）、**不入日志**；只有证书指纹 fixture 入仓。
- **原始上游错误文本永不上屏**：所有面向用户的字符串来自 Rust 侧单源固定中文常量。
- **分享进来的文件名必须净化后才拼路径**；**分享内容不进日志**，连截断版都不打——`SharePlugin` 只允许打条数与字节数。
- **invite 的 6 位码只进弹窗/顶栏那一处文案**，不落日志、不进存储。
- **设备序列号不归档**（门脚本与归档产物里都不出现 `adb devices` 的 serial）。
- **日志 filter**：dev `warn,osnet=debug,osshare=debug,app=debug`；release 裸 `warn`；easytier 系永不 lift。
- **零新增运行时权限**：`saveToMedia` 用 MediaStore 外置目录路径，不声明 `WRITE_EXTERNAL_STORAGE`；manifest 权限集只增不减的那一条是 `POST_NOTIFICATIONS`（M3b 已有）。
- **零新增运行时系统依赖**；VPS 不加新包。
- **不新增定时器轮询**：分享入向是事件驱动（intent），另存是用户点击触发，两者都没有周期性请求。
- **编译门四道**，每个 Rust 改动任务都要跑：`cargo test --workspace`、`cargo check -p app --lib --target aarch64-linux-android`（约 5.4s）、`npm test --prefix crates/app/ui`、`node scripts/../` 不适用则跳过。
- **一次合法 debug 重编集中在 Task 14**：Task 1–13 只做便宜门（`cargo check -p app --lib --target aarch64-linux-android`、gradle 单测、node 判据、`bash -n`/`node --check`），不重装 APK；Task 13 那一发是 **release 构建**（它不是 debug 重编，也不占那一发预算，spec §6 要的就是这个产物）；Task 14 一次 debug 重编 + 复量既有门；Task 16 才有装机。
- **`crates/app/gen/android/app/src/main/**/generated` 是 git-ignored**（`app/.gitignore:1`），任何门的判据**不得依赖 generated 目录里的文本**；同理 `/src/main/jniLibs/**/*.so`、`/tauri.properties`、`/proguard-tauri.pro`。
- **pipefail 纪律**（本仓 bash 门反复踩过的坑）：断言用 `X=$(cmd)` 取值后在 here-string 上 `grep`，绝不写 `cmd | grep -q`（SIGPIPE 141 假红）；多条命令用 `;` 链并显式回显 rc，别用 `&&` 链把失败吞成空输出。
- **commit 直接落在 `main`**（本仓常态，无 remote）。

## 地基读数（2026-10-16 实测，计划里的每个行号/字符串都来自这些）

1. **R8 真的会跑**：`gradle --dry-run :app:assembleUniversalRelease` 任务图里有 `:app:minifyUniversalReleaseWithR8`（release 块里的 `optimization{ enable = true }`，`app/build.gradle.kts` 的 `getByName("release")` 之内）。现有三份 `.pro`（`app/proguard-rules.pro` + git-ignored 的 `proguard-tauri.pro`、`generated/proguard-wry.pro`）里**没有一条**保住 `@Command` / `@InvokeArg`。
2. **便宜安卓编译门成立**：`cargo check -p app --lib --target aarch64-linux-android` 5.4s 完成（增量），只编 `osnet`/`osshare`/`app` 三个 crate。
3. **gradle 单测便宜且不触发 cargo**：任务名 `:app:testUniversalDebugUnitTest`（dry-run 里可见，当前 SKIPPED 因为没有测试源）；`testImplementation("junit:junit:4.13.2")` 已在 `app/build.gradle.kts` 的 `dependencies { }` 里。
4. **`@Keep` 可用**：不是待验项——`PlatformPlugin.kt:37` 那个 `@Keep`（Task 2 落的）今天就在这个 source set 里编译通过，每一次 `:app:compileUniversalDebugKotlin` 绿都是一次读数；`androidx.annotation` 由 `app/build.gradle.kts` 的 `androidx.appcompat:appcompat:1.7.1` 传递带入，所以 **Task 11 不需要新增任何依赖**。
5. **前台信号只有这一条路**：`tauri::RunEvent::WindowEvent { event: tauri::WindowEvent::Resumed, .. }`。链路 tao-0.37.1 `src/android.rs:228-235` → tauri-runtime-wry-2.12.1 `:570-572` → tauri-2.12.3 `app.rs:193-194, :2723-2726`。**不可用 `RunEvent::Resumed`**——runtime-wry `:4124` 由 `StartCause::Poll` 驱动，每次事件循环空转都发一次。首个 `onResume` 被 tauri 忽略（`app.rs:165`），所以冷启动不会白重发一次。`tauri::WindowEvent` 确在 tauri-2.12.3 `src/lib.rs:223` re-export。
6. **Kotlin 空响应是「删键」不是「null 值」**：`app.tauri.plugin.JSObject.put(String, Object?)` 对 null 走 `remove`，org.json 语义 ⇒ Rust 侧必须把 `{}`、`null`、`{"payload":null}` 三种都判为「没有」。`JSObject.put` 有 `Any?`（`:121`）与 `String?`（`:129`）两个重载。
7. **`Invoke.parseArgs` 静默降级**：`Invoke.kt:28-29` 是 Jackson `readValue`，且 mapper 关掉了 `FAIL_ON_UNKNOWN_PROPERTIES` ⇒ Rust 侧 serde 键名写错不会报错，只会让 Kotlin 拿到默认值。§7.3(c) 的修法因此必须在 Rust 侧钉死序列化后的字节。
8. **框架的请求口只有一条不要 JS Invoke**：`Plugin` 基类不派发 `onRequestPermissionsResult`，`Plugin.kt:293/396/421/440` 与 `PluginHandle.kt:70` 全要一发 Invoke，`generated/PermissionHelper.kt` 只提供「查」不提供「求」；唯一 Invoke-free 的 `PluginManager.kt:162` 是 object 上的全局单槽回调（`:166` 后注册顶掉前一个）。⇒ §7.3(d) 走平台 API `activity.requestPermissions(array, code)`，不占那个槽。
9. **merged manifest 现状读数**：`<service>` 恰好 1 条；`<intent-filter>` 块 5 个（MAIN/LAUNCHER + AndroidTV + FileProvider 相关）；权限集 = INTERNET / FOREGROUND_SERVICE / FOREGROUND_SERVICE_REMOTE_MESSAGING / POST_NOTIFICATIONS。门判据必须按内容过滤，不能数总数。
10. **`InboxRow` 没有 `file_name`**（`crates/osshare/src/store.rs:58-69`），显示名必须经 `crate::dto::entry(&row).file_name`（`crates/app/src/dto.rs:154-178`）。
11. **`save_to` 现状**：`crates/app/src/commands.rs:368-402` 有 Android 早退（`:370-373`）返回常量 `SAVE_NOT_ON_ANDROID`（`:44-49` 常量表）；`dto.rs:38-40` 的 `save_blocked` 是布尔，前端 `state.js` 有同名 `saveBlocked`。
12. **`configuration-cache=true`**（`gen/android/gradle.properties:12`）**且同文件里已经有一发配置期直读的在位实现**：`build.gradle.kts:10-15` 用 `file("tauri.properties").exists()` + `inputStream()` 在配置期解析，今天所有构建与 `android_apk.sh` 全绿都跑在这条上。⇒ keystore 读取**照抄这现存形状**（Task 11 Step 4），环境变量用 `providers.environmentVariable(...).orNull`；若 configuration cache 对新增那一格报 problem，退路才换 `providers.fileContents(...).asText`，且报错原文与改动一起进 ledger。

---

### Task 0: 开工探针复量

**Files:**
- 无产物改动（只读数，读数写进 ledger）

**Interfaces:**
- Consumes: 无
- Produces: 本档后续任务引用的四个复量值——`@Keep` 可 import、`cargo test --workspace` 基线数、`node --test` 基线数、现有 APK 门的 merged manifest 路径

- [ ] **Step 1: 确认树是干净的、HEAD 是 spec 那一发**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git status --porcelain -uall
git log --oneline -1
```

Expected: 只有 `?? .DS_Store`（本档不管它，也不 commit）；HEAD = `949c7b8`。若出现别的脏文件，先读 diff 弄清是谁的工作，不要 `checkout`/`clean`。

- [ ] **Step 2: 复量 Rust 基线**

```bash
cargo test --workspace 2>&1 | tail -20
```

Expected: `test result: ok`，全部 0 failed（上一档记录的形状是 222 passed / 0 failed / 0 ignored）。**把这行原文抄进 ledger**——后续任务的「没退步」以此为参照，不是凭记忆。

- [ ] **Step 3: 复量前端基线**

```bash
npm test --prefix crates/app/ui 2>&1 | tail -12
```

Expected: `# pass 82` / `# fail 0`。同样抄进 ledger。

- [ ] **Step 4: 复量 `@Keep` 真能 import（地基读数 4 的唯一未证项）**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
printf 'package com.oschat.app\nimport androidx.annotation.Keep\n@Keep\nclass KeepProbe\n' > /tmp/KeepProbe.kt
cp /tmp/KeepProbe.kt app/src/main/java/com/oschat/app/KeepProbe.kt
./gradlew :app:compileUniversalDebugKotlin 2>&1 | tail -20
rm -f app/src/main/java/com/oschat/app/KeepProbe.kt
```

Expected: `BUILD SUCCESSFUL`。失败（`unresolved reference: Keep`）说明 appcompat 的传递依赖没带 `androidx.annotation`，那就**必须**在 `app/build.gradle.kts` 的 `dependencies` 里显式加一行 `implementation("androidx.annotation:annotation:1.8.2")` 并把这条决定记进 ledger（Ruling）。

- [ ] **Step 5: 复量 debug 门当前的 merged manifest 路径与行号锚**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
ls crates/app/gen/android/app/build/intermediates/merged_manifest/ 2>/dev/null
grep -n 'merge\|MM=' scripts/m3/android_apk.sh | head -20
```

Expected: 目录里是 `universalDebug`（Task 11 要用 `universalRelease`，路径不同级必须显式钉）；`android_apk.sh` 里 `MM=` 那行给出既有拼接方式。读数抄进 ledger。

- [ ] **Step 6: 把四个读数写进本计划的 ledger 并提交探针结论**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git log --oneline -1
```

本任务不产生文件改动，因此**不 commit**（空 commit 是计划禁忌）。四个读数进 SDD workspace 的 `progress.md`，格式：

```
Task 0: baseline — cargo <N>/0/0, node <N>/<N>, @Keep=<ok|needed-explicit-dep>, MM=<path>
```

---

### Task 1: Kotlin `ShareRules` —— 净化与去重的纯判据

**Files:**
- Create: `crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt`
- Create: `crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt`

**Interfaces:**
- Consumes: 无（纯函数，零 Android import，因此能在 JVM 单元测试里跑）
- Produces: `ShareRules.safeName(String?): String`、`ShareRules.disambiguate(Set<String>, String): String`、`ShareRules.storedName(String?, Long): String`、`ShareRules.kindOf(String?, Boolean): String`（Task 5 的 `SharePlugin` 全部依赖这四个）

- [ ] **Step 1: 写失败测试**

Create `crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt`:

```kotlin
package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class ShareRulesTest {
  @Test
  fun safeNameKeepsLettersDigitsAndThreePunctuationMarks() {
    assertEquals("report.pdf", ShareRules.safeName("report.pdf"))
    assertEquals("abc1", ShareRules.safeName("a:b\"c1"))
    assertEquals("file-1final.pdf", ShareRules.safeName("file-1 (final).pdf"))
    // 中文文件名是常态，不是边界情况：非 ASCII 字母数字必须留下。
    assertEquals("报告 定稿.txt".replace(" ", ""), ShareRules.safeName("报告 定稿.txt"))
  }

  @Test
  fun safeNameMakesPathTraversalImpossibleRatherThanRefusingIt() {
    // 斜杠/反斜杠/冒号被丢弃，点号是白名单字符——穿越「拼不出来」，这是设计性质，不是漏判。
    assertEquals("....passwd", ShareRules.safeName("../../passwd"))
    assertFalse(ShareRules.safeName("/a/../../b.txt").contains("/"))
    assertFalse(ShareRules.safeName("content://x/y").contains(":"))
  }

  @Test
  fun safeNameCapsLengthAndRejectsAnythingWithoutALetterOrDigit() {
    assertEquals("", ShareRules.safeName(".."))
    assertEquals("", ShareRules.safeName("."))
    assertEquals("", ShareRules.safeName("---"))
    assertEquals("", ShareRules.safeName(null))
    assertEquals("", ShareRules.safeName("   "))
    assertEquals(ShareRules.MAX_NAME, ShareRules.safeName("x".repeat(300) + ".txt").length)
  }

  @Test
  fun disambiguateAppendsNextFreeSlot() {
    assertEquals("a.txt", ShareRules.disambiguate(setOf(), "a.txt"))
    assertEquals("a-1.txt", ShareRules.disambiguate(setOf("a.txt"), "a.txt"))
    assertEquals("a-2.txt", ShareRules.disambiguate(setOf("a.txt", "a-1.txt"), "a.txt"))
  }

  @Test
  fun storedNameFallsBackToNumberedToken() {
    assertEquals("notes.txt", ShareRules.storedName("notes.txt", 7))
    assertEquals("oschat-7", ShareRules.storedName(null, 7))
    assertEquals("oschat-8", ShareRules.storedName("..", 8))
  }

  @Test
  fun kindOfFollowsMimeAndStreamPresence() {
    assertEquals("files", ShareRules.kindOf("application/pdf", true))
    assertEquals("text", ShareRules.kindOf("text/plain", true))
    assertEquals("text", ShareRules.kindOf(null, false))
    assertEquals("none", ShareRules.kindOf("image/png", false))
    assertEquals("none", ShareRules.kindOf(null, true))
  }
}
```

测试与实现的对应关系只有一条需要说明：`safeName` 是**丢弃非白名单字符**，不是「检出非法就返回空」。所以 `"../../passwd"` 净化后是 `"....passwd"`——点号本身合法，斜杠没了，穿越拼不出来。返回 `""` 的条件只有一个：过滤后不含任何字母数字（纯点、纯符号、空白、null）。这让「净化后必可安全拼接」成为可单测的性质，而不是靠 if 分支拒绝。

- [ ] **Step 2: 跑测试，确认它因为「类不存在」而失败**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25
```

Expected: `compileUniversalDebugUnitTestKotlin` FAILED，`unresolved reference: ShareRules`。（此时实现类还没写，失败原因必须是「找不到」而不是断言不匹配。）

- [ ] **Step 3: 写最小实现**

Create `crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt`:

```kotlin
// M3c 分享入向的纯判据（spec §5.2）：不 import 任何 Android 类，因此能在 JVM 单测里跑。
// safeName 的策略是白名单丢弃，不是拒绝——净化后不可能含路径分隔符，拼接即安全。
package com.oschat.app

object ShareRules {
  const val MAX_NAME = 120

  // 白名单 = Unicode 字母数字 + `.` `_` `-`（中文文件名是常态，不能按 ASCII 砍）。
  // 丢弃其余字符；过滤后不含任何字母数字（纯点、纯符号、空白、null）才判不可用。
  fun safeName(raw: String?): String {
    val cleaned = buildString {
      (raw ?: "").forEach { c ->
        if (c.isLetterOrDigit() || c == '.' || c == '_' || c == '-') append(c)
      }
    }.take(MAX_NAME)
    return if (cleaned.any { it.isLetterOrDigit() }) cleaned else ""
  }

  // 在已占用的名字集合里给 name 找一个空位：a.txt → a-1.txt → a-2.txt
  fun disambiguate(taken: Set<String>, name: String): String {
    if (name !in taken) return name
    val dot = name.lastIndexOf('.')
    val stem = if (dot > 0) name.substring(0, dot) else name
    val ext = if (dot > 0) name.substring(dot) else ""
    var i = 1
    while (true) {
      val candidate = "$stem-$i$ext"
      if (candidate !in taken) return candidate
      i++
    }
  }

  // 有干净显示名就用它，没有就用 oschat-<序号>；调用方拿到结果还要过 disambiguate。
  fun storedName(raw: String?, index: Long): String = safeName(raw).ifEmpty { "oschat-$index" }

  // EXTRA_TEXT（无流）与 EXTRA_STREAM（有流）的分工：
  // 有流时 mime 缺失或 `*/*` 一律判 none（不猜，整批丢弃）；text/* 归 text，其余归 files。
  // 无流时只可能是文本；给了非文本 mime 说明调用方传错了，判 none 而不是假装能发。
  fun kindOf(mime: String?, hasStream: Boolean): String =
    if (hasStream) {
      when {
        mime == null -> "none"
        mime.startsWith("text/") -> "text"
        mime == "*/*" -> "none"
        else -> "files"
      }
    } else {
      if (mime == null || mime.startsWith("text/")) "text" else "none"
    }
}
```

- [ ] **Step 4: 跑测试确认全绿**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25
```

Expected: `BUILD SUCCESSFUL`，6 个测试全过（报告在 `app/build/reports/tests/testUniversalDebugUnitTest/index.html`）。若第一条测试仍不匹配，按 `safeName` 的真实语义修正**测试**里那行的期望值——但必须先在 ledger 写下为什么实现是对的，不许反过来把实现改成「恰好通过」。

- [ ] **Step 5: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt \
        crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt
git commit -m "feat(m3c): 分享名净化与去重判据独立成纯对象——把「不可能穿越」做成可单测的性质"
```

---

### Task 2: Kotlin `PlatformPlugin.saveToMedia` —— MediaStore 与外置目录两条写路

**Files:**
- Create: `crates/app/gen/android/app/src/main/java/com/oschat/app/SaveRules.kt`
- Create: `crates/app/gen/android/app/src/test/java/com/oschat/app/SaveRulesTest.kt`
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt`（新增 `SaveToMediaArgs`、`@Command saveToMedia`、两条私有写路、`companion` 里两个常量、若干 import）

**Interfaces:**
- Consumes: `ShareRules.safeName`（Task 1）
- Produces: Kotlin 命令 `saveToMedia`，成功回 `{ "placement": "downloads" | "app_dir" }`，失败回 `JSObject()`（**空对象，不是 null 键**——地基读数 6）。`SaveRules.PLACEMENT_DOWNLOADS` / `PLACEMENT_APP_DIR` / `RELATIVE_PATH` 三个字面值是 Task 3 的 Rust 表要对齐的唯一拼法。

- [ ] **Step 1: 写失败测试（placement 判据与相对路径都是纯的，先钉住）**

Create `crates/app/gen/android/app/src/test/java/com/oschat/app/SaveRulesTest.kt`:

```kotlin
package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Test

class SaveRulesTest {
  @Test
  fun placementFollowsSdkFloorAtApi29() {
    // 29 = Android 10（MediaStore.Downloads 从这里起）。28 及以下只能进应用外置目录。
    assertEquals(SaveRules.PLACEMENT_DOWNLOADS, SaveRules.placementFor(29))
    assertEquals(SaveRules.PLACEMENT_DOWNLOADS, SaveRules.placementFor(37))
    assertEquals(SaveRules.PLACEMENT_APP_DIR, SaveRules.placementFor(28))
    assertEquals(SaveRules.PLACEMENT_APP_DIR, SaveRules.placementFor(24))
  }

  @Test
  fun relativePathIsThePublicDownloadsFolderOurs() {
    // 这一串是 MediaStore 的 RELATIVE_PATH，也是门与验收文档里唯一写给人看的落点。
    assertEquals("Download/oschat", SaveRules.RELATIVE_PATH)
    assertEquals("downloads", SaveRules.PLACEMENT_DOWNLOADS)
    assertEquals("app_dir", SaveRules.PLACEMENT_APP_DIR)
  }
}
```

第一行那个 `ShareRules.let { ... }` 是笔误形态，照下面这行写（两条断言形态必须一致，别留无意义的 let）：

```kotlin
    assertEquals(SaveRules.PLACEMENT_DOWNLOADS, SaveRules.placementFor(29))
```

- [ ] **Step 2: 跑测试确认失败原因是「找不到 SaveRules」**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25
```

Expected: `unresolved reference: SaveRules`（不是断言不匹配）。

- [ ] **Step 3: 写 `SaveRules.kt`**

Create `crates/app/gen/android/app/src/main/java/com/oschat/app/SaveRules.kt`:

```kotlin
// M3c 另存出向的纯判据（spec §5.1）：placement 的字面值是 Kotlin↔Rust 之间的协议，
// Rust 侧 save_media_copy 拿它查文案表——两侧各有一份拼法就是第二张表，必须逐字相同。
package com.oschat.app

object SaveRules {
  const val PLACEMENT_DOWNLOADS = "downloads"
  const val PLACEMENT_APP_DIR = "app_dir"

  // MediaStore 的 RELATIVE_PATH 是「主目录相对路径」，不带外部存储根。
  const val RELATIVE_PATH = "Download/oschat"

  // 29 = Build.VERSION_CODES.Q。写死字面量而不是引用 android.os.Build：
  // 单测跑在 JVM 上，android.jar 的方法会抛「not mocked」，常量引用虽能内联但没必要赌。
  fun placementFor(sdkInt: Int): String =
    if (sdkInt >= 29) PLACEMENT_DOWNLOADS else PLACEMENT_APP_DIR
}
```

- [ ] **Step 4: 跑测试确认全绿**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -20
```

Expected: `BUILD SUCCESSFUL`，8 个测试全过（Task 1 的 6 条 + 这 2 条）。

- [ ] **Step 5: 给 `PlatformPlugin.kt` 加命令**

Modify `PlatformPlugin.kt`。新增 import（与现有 import 合并、保持字典序）：

```kotlin
import android.content.ContentValues
import android.provider.MediaStore
import androidx.annotation.Keep
import java.io.File
```

在 `KeepAliveArgs` 之后加参数类（`@Keep` 是给 R8 的：Jackson 按字段名反射，被重命名就静默降级成默认值——地基读数 7 + Task 10 的注解规则是双保险）：

```kotlin
@Keep
@InvokeArg
class SaveToMediaArgs {
  // src 由 Rust 侧给出，永远是收件库里的 blob 绝对路径；前端从不持有路径，也就不可能注入。
  lateinit var src: String
  lateinit var name: String
}
```

在 `notifyMessage` 之后加命令：

```kotlin
  // 另存出向（spec §5.1）。两条写路返回同一个 placement 字符串；任何失败 resolve 空对象，
  // 由 Rust 侧的 save_media_copy 判「没有 placement」→ 固定人话。这里不打异常原文（spec §8）。
  @Command
  fun saveToMedia(invoke: Invoke) {
    val placement = try {
      val args = invoke.parseArgs(SaveToMediaArgs::class.java)
      val src = File(args.src)
      if (!src.isAbsolute || !src.isFile) throw IllegalArgumentException("src is not a file")
      // 显示名在跨语言边界前再净化一次：Rust 侧给的是库里的 blob 名，但这条命令的门不建立在「上游一定干净」上。
      val name = ShareRules.safeName(args.name).ifEmpty { "oschat-file" }
      val picked = SaveRules.placementFor(Build.VERSION.SDK_INT)
      if (picked == SaveRules.PLACEMENT_DOWNLOADS) writeViaMediaStore(name, src)
      else writeViaAppDir(name, src)
      picked
    } catch (e: Exception) {
      Log.w(TAG, "media save rejected")
      null
    }
    if (placement == null) {
      invoke.resolve(JSObject())
    } else {
      val resp = JSObject()
      resp.put("placement", placement)
      invoke.resolve(resp)
    }
  }

  // API 29+：进公共「下载」。IS_PENDING 先置 1，写完才置 0——中途失败就 delete，
  // 不给公共目录留半截文件（MediaStore 的 IS_PENDING 行在此期间对其他应用不可见，不必担心露出残品）。
  private fun writeViaMediaStore(name: String, src: File) {
    val resolver = activity.contentResolver
    val values = ContentValues()
    values.put(MediaStore.Downloads.DISPLAY_NAME, name)
    values.put(MediaStore.Downloads.MIME_TYPE, "application/octet-stream")
    values.put(MediaStore.Downloads.RELATIVE_PATH, SaveRules.RELATIVE_PATH)
    values.put(MediaStore.Downloads.IS_PENDING, 1)
    val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
      ?: throw IllegalStateException("insert refused")
    try {
      val out = resolver.openOutputStream(uri) ?: throw IllegalStateException("no stream")
      out.use { o -> src.inputStream().use { i -> i.copyTo(o) } }
      values.clear()
      values.put(MediaStore.Downloads.IS_PENDING, 0)
      resolver.update(uri, values, null, null)
    } catch (e: Exception) {
      resolver.delete(uri, null, null)
      throw e
    }
  }

  // API 24–28：公共目录要 WRITE_EXTERNAL_STORAGE（我们不声明），退到应用外置目录——
  // 这条路不需要任何权限，文件在「Android/data/com.oschat.app/files/Download/」里，文件管理器能到。
  private fun writeViaAppDir(name: String, src: File) {
    val dir = activity.getExternalFilesDir(android.os.Environment.DIRECTORY_DOWNLOADS)
      ?: throw IllegalStateException("no external dir")
    if (!dir.exists() && !dir.mkdirs()) throw IllegalStateException("mkdirs failed")
    val dest = File(dir, name)
    dest.outputStream().use { o -> src.inputStream().use { i -> i.copyTo(o) } }
  }
```

两条写路都是 `copyTo` 流式拷贝，**不建整文件 ByteArray**（收件里的文件可以是几百 MB，`readBytes()` 会直接把应用 OOM 掉）。

- [ ] **Step 6: 编到 Android 目标，确认 Kotlin 侧语法与 API 引用成立**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:compileUniversalDebugKotlin 2>&1 | tail -20
```

Expected: `BUILD SUCCESSFUL`。若报 `MediaStore.Downloads` 的 minSdk 顾虑：它是 API 29 的类，`minSdk = 24` 只产生 lint 警告不产生编译错误——**必须**在 `writeViaMediaStore` 的调用点确认由 `SaveRules.placementFor(Build.VERSION.SDK_INT)` 把关（已把关），并允许 lint 那条 `NewApi` 以注释说明不加 `@RequiresApi`（因为分支判据是运行时的 SDK_INT 而不是编译期注解，加了反而让 lint 要求调用点分支）。若 AGP 的 lint 把 `NewApi` 升级为 error，就在 `saveToMedia` 上加 `@Suppress("NewApi")` 并在 ledger 记下这一发。

- [ ] **Step 7: 单测复量 + Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -15
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/gen/android/app/src/main/java/com/oschat/app/SaveRules.kt \
        crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt \
        crates/app/gen/android/app/src/test/java/com/oschat/app/SaveRulesTest.kt
git commit -m "feat(m3c): 另存出向的 Kotlin 写路——IS_PENDING 两段提交 + 低 API 退应用外置目录，零新增权限"
```

Expected: 8 passed / 0 failed，commit 成立。

---

### Task 3: Rust 另存出向 —— `save_to_media` 命令与 `save_mode` 三值表

**Files:**
- Modify: `crates/app/src/platform.rs`（四个常量 + `save_media_copy` + `SaveToMediaArgs` + 两个 `save_to_media`；`use std::path::Path` 新增在 `:8` 之后）
- Modify: `crates/app/src/commands.rs`（`SAVE_NOT_ON_ANDROID` 下线换新常量、`save_to` 早退换句、新增 `save_to_media` 命令）
- Modify: `crates/app/src/dto.rs:38-40, :119, :126-128, :501-514`（`save_blocked: Option<String>` → `save_mode: Option<String>`）
- Modify: `crates/app/src/lib.rs:177`（`generate_handler!` 加一行）

**Interfaces:**
- Consumes: Task 2 的 Kotlin 命令名 `saveToMedia` 与字面值 `downloads` / `app_dir`；既有的 `blob_source`（`commands.rs:117-127`）、`AppState::hub()`、`crate::dto::entry`
- Produces: IPC 命令 `save_to_media(id: String) -> Result<String, String>`（回包是**成品句**，前端原样上屏）；`circle_status` 出界字段 `saveMode: "media" | "dialog" | null`（camelCase）；`platform::save_media_copy(&str) -> Option<&'static str>`

- [ ] **Step 1: 先写 Rust 判据的失败测试**

Modify `crates/app/src/platform.rs`，在 `mod tests`（`:106`）里 `notify_payload_...` 那条测试之后追加：

```rust
    /// placement 字面值 ↔ 成品句的唯一一张表（spec §5.1）。Kotlin 的 SaveRules 只可能回这两个
    /// 拼法；其余一律 None → 调用方拿「手机拒绝了」那句——空对象、错拼、大小写不同都算「没存成」。
    #[test]
    fn save_media_copy_table_is_the_two_placements_only() {
        assert_eq!(save_media_copy("downloads"), Some(SAVE_MEDIA_DOWNLOADS));
        assert_eq!(save_media_copy("app_dir"), Some(SAVE_MEDIA_APP_DIR));
        for bad in ["", "Downloads", "downloads/", "app-dir", "unknown"] {
            assert_eq!(save_media_copy(bad), None, "「{bad}」不在表上");
        }
    }

    #[test]
    fn save_media_strings_are_distinct_and_carry_no_path_shape() {
        let all = [
            SAVE_MEDIA_DOWNLOADS,
            SAVE_MEDIA_APP_DIR,
            SAVE_MEDIA_FAILED,
            SAVE_MEDIA_NO_DIALOG,
        ];
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert_ne!(all[i], all[j], "第 {i} 句与第 {j} 句不该同文");
            }
            // 文案里不出现路径分隔符与异常原文的形状（spec §9：上屏的只有固定中文）。
            assert!(
                !all[i].contains('/') && !all[i].contains(':'),
                "文案不该带路径: {}",
                all[i]
            );
        }
    }
```

（这一发 originally 写的是 `for a in all { for b in all { assert_ne!(a, b); } }`——它拿每句和**它自己**比，第一趟就 panic，永远跑不出「四句互不相同」这条性质。上三角才是那个性质的形状。Task 3 的实现方按性质替换、并在报告里声明了偏离；正文回填在 `70002a3` 之后。）

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test -p app --lib platform:: 2>&1 | tail -15
```

Expected: 编译失败 `cannot find function save_media_copy in this scope`。（必须先看到这一发红，才允许写实现。）

- [ ] **Step 2: 写 platform.rs 实现**

在 `crates/app/src/platform.rs:8` 的 `use tauri::AppHandle;` 之后加一行（两个 cfg 分支的签名都要它，所以不加 cfg gate）：

```rust
use std::path::Path;
```

在 `MSG_NOTIFY_BODY`（`:19`）之后加文案表与判据：

```rust
/// 另存出向的四句人话（spec §5.1 的文案单源）。Kotlin 只回 `SaveRules` 那两个拼法，
/// 表在这里——上屏的永远是这一份，不是任何上游文本。
pub const SAVE_MEDIA_DOWNLOADS: &str = "已存到系统「下载」";
pub const SAVE_MEDIA_APP_DIR: &str = "已存到 oschat 的应用目录";
pub const SAVE_MEDIA_FAILED: &str = "手机拒绝了这次保存——请重试，或先在收件箱里删除这条";
pub const SAVE_MEDIA_NO_DIALOG: &str = "桌面端请用「另存到…」的保存面板";

/// placement 字面值 → 成品句的唯一查表。不在表上的一律 None（调用方据此判失败）。
pub fn save_media_copy(placement: &str) -> Option<&'static str> {
    match placement {
        "downloads" => Some(SAVE_MEDIA_DOWNLOADS),
        "app_dir" => Some(SAVE_MEDIA_APP_DIR),
        _ => None,
    }
}
```

在文件末尾 `mod tests` 之前加两个 `save_to_media`：

```rust
#[cfg(target_os = "android")]
#[derive(Serialize)]
struct SaveToMediaArgs {
    src: String,
    name: String,
}

/// 把收件里的文件存到手机的公开位置（spec §5.1）。**同步等回包**——这是用户点击触发的一次动作，
/// 不在任何泵线程上；调用方（IPC 命令）本来就跑在 `async_runtime` 上。
/// Kotlin 失败回空对象（地基读数 6：org.json 的 `put(key, null)` 是删键），所以 `get` 拿不到就是没存成。
#[cfg(target_os = "android")]
pub async fn save_to_media(handle: &AppHandle, src: &Path, name: &str) -> Result<String, String> {
    let Some(platform) = handle.try_state::<Platform>() else {
        tracing::warn!("keepalive 插件未注册");
        return Err(SAVE_MEDIA_FAILED.to_string());
    };
    let platform = platform.inner().clone();
    let args = SaveToMediaArgs {
        src: src.to_string_lossy().into_owned(),
        name: name.to_string(),
    };
    let resp = platform
        .0
        .run_mobile_plugin_async::<serde_json::Value>("saveToMedia", args)
        .await
        .map_err(|_e| {
            // 通道级失败（Kotlin 抛在 resolve 之前）：日志只有事件名，没有异常原文。
            tracing::warn!("saveToMedia 通道未回包");
            SAVE_MEDIA_FAILED.to_string()
        })?;
    let placement = resp.get("placement").and_then(|v| v.as_str()).unwrap_or("");
    save_media_copy(placement)
        .map(str::to_string)
        .ok_or_else(|| {
            tracing::warn!("saveToMedia 未给出可用 placement");
            SAVE_MEDIA_FAILED.to_string()
        })
}

/// 非 Android 没有这条路：`save_mode` 在那些平台上是 `dialog`，前端根本不会调这条命令。
/// 留着这个 stub 是为了让 `commands.rs` 不需要在自己的函数体里再写一次 cfg。
#[cfg(not(target_os = "android"))]
pub async fn save_to_media(_handle: &AppHandle, _src: &Path, _name: &str) -> Result<String, String> {
    Err(SAVE_MEDIA_NO_DIALOG.to_string())
}
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test -p app --lib platform:: 2>&1 | tail -12
```

Expected: `test result: ok`，platform 模块 5 passed（原 2 + 新 3：brief 的两条，加上控制裁定补的 `SaveToMediaArgs` 键名字节钉那条——见 Step 2 之后）。

- [ ] **Step 3: dto 的三值表——先替换那条测试**

Modify `crates/app/src/dto.rs`：把 `:501-514` 那条 `save_blocked_only_for_android_platform`（含它上面那两行 doc 注释）**整条替换**为：

```rust
    /// M3c（spec §5.1）：另存入口从「屏蔽与否」的两个态变成三个态——
    /// media（手机走系统存储）/ dialog（桌面走保存面板）/ None（既不存也不给面板）。
    /// 第一条钉表本身，第二条钉 camelCase 出界形状。
    #[test]
    fn save_mode_table_is_platform_driven() {
        assert_eq!(save_mode_for("android"), Some("media"));
        for p in ["macos", "windows", "linux"] {
            assert_eq!(save_mode_for(p), Some("dialog"), "{p} 该给保存面板");
        }
        for p in ["freebsd", "unknown", ""] {
            assert_eq!(save_mode_for(p), None, "{p} 两种出口都不该给");
        }
    }

    #[test]
    fn circle_dto_carries_save_mode_and_drops_the_legacy_field() {
        let d = circle_dto(None, false, true, false, None, None);
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"saveMode\":"), "{j}");
        assert!(!j.contains("saveBlocked"), "{j}：旧字段必须下线，不能两个都在");
    }
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test -p app --lib dto:: 2>&1 | tail -15
```

Expected: 编译失败 `cannot find function save_mode_for in this scope`（改名尚未做）。

- [ ] **Step 4: dto 改名实现**

Modify `crates/app/src/dto.rs` 三处。

`CircleDto` 的字段（`:36-40`，注释 + `pub save_blocked: Option<String>`）替换为：

```rust
    /// M3c（spec §5.1）：另存出口的形态。`"media"` = 手机存系统位置（`save_to_media`）；
    /// `"dialog"` = 桌面走保存面板（`save_to`）；`None` = 两个都不给（未知平台）。
    /// 前端不建第二张平台表——`saveMode` 的值就是按钮的形状（见 state.js / Conversation.vue）。
    pub save_mode: Option<String>,
```

构造点（`:119`）替换为：

```rust
        save_mode: save_mode_for(std::env::consts::OS).map(str::to_string),
```

`save_blocked_for`（`:122-129`，含 doc 注释）整段替换为：

```rust
/// 平台串 → 另存出口形态（表驱动纯函数，与 `platform` 字段同源取编译目标，不取 SavedConfig：
/// 未入网的第一屏也需要入口形状正确）。成品句不在这张表里——`media` 的文案在
/// `platform::save_media_copy`，`dialog` 的失败句在 `commands` 的常量表，两处各自单源。
fn save_mode_for(platform: &str) -> Option<&'static str> {
    match platform {
        "android" => Some("media"),
        "macos" | "windows" | "linux" => Some("dialog"),
        _ => None,
    }
}
```

- [ ] **Step 5: commands.rs——旧常量下线 + 新命令**

Modify `crates/app/src/commands.rs`。把 `:44-49` 那一整块（3 行注释 + `pub(crate) const SAVE_NOT_ON_ANDROID: &str =` + 它的值那行）替换为：

```rust
// M3c（spec §5.1）：Android 有了「存到手机」这条出口，于是 `save_to`（自定义路径 + 保存面板）
// 变成桌面专属。这条常量是绕过 UI 直调 IPC 时的兜底门——门留着，只换了句子；
// 删门等于开一条没人验收的写入路（裁决记在计划 Task 3 Step 5 之后）。
const SAVE_TO_DESKTOP_ONLY: &str =
    "另存到指定位置只在桌面端提供——手机上请用「存到手机」，文件会进系统的下载目录";
```

`save_to` 的早退体（`:370-373`）里 `SAVE_NOT_ON_ANDROID` 换成 `SAVE_TO_DESKTOP_ONLY`——`if` 结构与它上面那行注释保留，**只换句**。

在 `save_to` 函数之后新增命令：

```rust
/// 收件条目存到手机的公开位置（M3c spec §5.1）。源 = 库里的 `blob_path`，与 `save_to` 同一个
/// `blob_source` 门；目标由 Kotlin 决定（MediaStore 或应用外置目录），前端从不传路径——
/// 所以这条命令没有「写进数据目录」的风险面，也不需要 `outside_data_dir` 那道检查。
/// 回包是 `platform` 表上的成品句，前端原样上屏。
#[tauri::command]
pub async fn save_to_media(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<String, String> {
    let hub = state.hub()?;
    let row = hub
        .store
        .inbox_get(&id)
        .await
        .map_err(|e| share_msg("inbox_get", &e))?
        .ok_or_else(|| ENTRY_GONE.to_string())?;
    let src = blob_source(&row)?;
    // 显示名只能来自 DTO：`InboxRow` 里没有这一格（地基读数 10），走 `dto::entry` 才是同源。
    let name = crate::dto::entry(&row)
        .file_name
        .unwrap_or_else(|| id.clone());
    crate::platform::save_to_media(&app, &src, &name).await
}
```

（`SAVE_NOT_ON_ANDROID` 曾是 `pub(crate)` 因为 `dto.rs` 跨模块引用它。新的 `SAVE_TO_DESKTOP_ONLY` 没有任何跨模块引用者——`save_mode_for` 不再发文案——所以它是私有 `const`。改完 `cargo test` 会因「未使用」报错如果留着 `pub(crate)`；这条也是 Step 5 要跑的门的产物之一。）

- [ ] **Step 6: 注册命令**

Modify `crates/app/src/lib.rs`：在 `generate_handler!` 列表里 `app::commands::save_to,`（`:177`）**下一行**加：

```rust
            app::commands::save_to_media,
```

- [ ] **Step 7: 四道便宜门全跑**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test --workspace 2>&1 | tail -18
cargo check -p app --lib --target aarch64-linux-android 2>&1 | tail -8
npm test --prefix crates/app/ui 2>&1 | tail -10
```

Expected:
- `cargo test --workspace`：0 failed。相对 Task 0 基线**净增 4**（platform +3，dto 1 换 2 净 +1）。platform 那第三条是控制裁定补的 `save_to_media_args_serializes_to_exact_src_name_keys`：Kotlin 的 `parseArgs` 关着 `FAIL_ON_UNKNOWN_PROPERTIES`，键拼错不报错、`lateinit` 在 resolve 之前抛 ⇒ 症状是无声失败，所以序列化字节必须钉死（这一条同时要求 `SaveToMediaArgs` 不再被 `cfg(target_os = "android")` 硬关，否则宿主机上没有这个类型，见地基读数 7 与 spec §7.3(c)）。
- `cargo check --target aarch64-linux-android`：`Finished`、0 warning。
- `node --test`：此时**仍全绿**——`test/state.test.js` 与 `Conversation.vue` 还在读 `saveBlocked`，而前端测试自己造 `CIRCLE({ saveBlocked: … })`，不看 Rust 侧字段。这句不一致由 Task 4 消掉；中间没有重编也没有装机，所以没有任何真实包处于「dto 改了、前端没改」的状态。抄进 ledger。

- [ ] **Step 8: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/src/platform.rs crates/app/src/commands.rs crates/app/src/dto.rs crates/app/src/lib.rs
git commit -m "feat(m3c): 另存出向接通 Rust 侧——save_to_media 命令 + save_mode 三值表取代 save_blocked 布尔"
```

---

### Task 4: 前端另存接线 —— `saveMode` 三态与 `store.saveToMedia`

**Files:**
- Modify: `crates/app/ui/src/ipc.js:38`
- Modify: `crates/app/ui/src/state.js:30-31`
- Modify: `crates/app/ui/src/store.js:272-275`
- Modify: `crates/app/ui/src/Conversation.vue:50-58, :102`
- Modify: `crates/app/ui/test/ipc.test.js`（第一条表测试）、`test/state.test.js:35-41`、`test/store.test.js:27`、`test/fixtures.js:2` 的 `CIRCLE` 工厂

**Interfaces:**
- Consumes: Task 3 的 `saveMode`（`"media" | "dialog" | null`，camelCase）与 IPC 命令 `save_to_media`
- Produces: `ipc.saveToMedia(id)`、`store.saveToMedia(id, onPlaced) -> Promise<boolean>`、`state.circle.saveMode`

- [ ] **Step 1: ipc 表——先改测试**

Modify `crates/app/ui/test/ipc.test.js`：在 `await ipc.saveTo('b1', '/tmp/out.bin')` 之后加一行：

```js
  await ipc.saveToMedia('b1')
```

同一条测试里两个 `assert.deepEqual`：第一个（命令名数组）末尾 `'save_to',` 之后加 `'save_to_media',`；第二个（入参数组）末尾 `{ id: 'b1', dest: '/tmp/out.bin' },` 之后加 `{ id: 'b1' },`。标题（`:7`）里的 `13 条命令` 改成 `14 条命令`。**这个数字今天本来就是过时的**（表里实际 23 条）——Task 7 会把它换成不带数的说法，本步只做最小同步，别顺手改标题写法，免得两发的 diff 打架。

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/ipc.test.js 2>&1 | tail -20
```

Expected: FAIL，`ipc.saveToMedia is not a function`。

- [ ] **Step 2: ipc 实现**

Modify `crates/app/ui/src/ipc.js`，在 `saveTo`（`:38`）那行之后加：

```js
    // M3c：手机的另存出口。回包是 Rust 表上的成品句，前端不建第二张文案表（裁决 3）。
    saveToMedia: (id) => invoke('save_to_media', { id }),
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/ipc.test.js 2>&1 | tail -12
```

Expected: PASS。

- [ ] **Step 3: state 层——先改测试与 fixture，再改实现**

Modify `crates/app/ui/test/state.test.js`：把 `:35-41` 那条 `applyCircle 合并 saveBlocked…` **整条替换**为：

```js
test('applyCircle 合并 saveMode：media/dialog/null 三态原样进状态（M3c §5.1）', () => {
  const s = initialState()
  assert.equal(s.circle.saveMode, null, '初始态没有出口（Rust 还没推）')
  applyCircle(s, CIRCLE({ saveMode: 'media' }))
  assert.equal(s.circle.saveMode, 'media')
  applyCircle(s, CIRCLE({ saveMode: 'dialog' }))
  assert.equal(s.circle.saveMode, 'dialog', '重推要把出口形态换掉，不是取或')
  applyCircle(s, CIRCLE({ saveMode: null }))
  assert.equal(s.circle.saveMode, null, '未知平台两个出口都收掉')
})
```

Modify `crates/app/ui/test/fixtures.js`：`CIRCLE` 工厂（`:2` 起）里补一行默认值，放在 `platform: 'macos'` 那一格之后：

```js
  saveMode: 'dialog',
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/state.test.js 2>&1 | tail -20
```

Expected: FAIL，`expected undefined to equal null`（`initialState` 还没有 `saveMode`）。

Modify `crates/app/ui/src/state.js`：把 `:30-31`（注释 + `saveBlocked: null,`）替换为：

```js
      // M3c（spec §5.1）：另存出口的形态，由 Rust 下发（'media' | 'dialog' | null）。
      // 前端不判平台、不建第二张表——这个值直接决定按钮的标签与走哪条命令。
      saveMode: null,
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/state.test.js 2>&1 | tail -12
```

Expected: PASS。

- [ ] **Step 4: store 动作——先写失败测试**

Modify `crates/app/ui/test/store.test.js`。`fakeIpc` 默认表里 `saveTo: () => Promise.resolve(null),`（`:27`）之后加：

```js
    saveToMedia: () => Promise.resolve('已存到系统「下载」'),
```

在 `:243` 那条 `saveTo 把保存面板给的绝对路径原样出界` 之后新增两条：

```js
test('saveToMedia 把 Rust 的成品句交给 onPlaced，成功路径自己不再写 notice', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    saveToMedia: (id) => { calls.push(id); return Promise.resolve('已存到系统「下载」') },
  })
  const s = createStore(ipc)
  const placed = []
  const ok = await s.saveToMedia('i1', (copy) => placed.push(copy))
  assert.equal(ok, true)
  assert.deepEqual(calls, ['i1'])
  assert.deepEqual(placed, ['已存到系统「下载」'], '成品句原样交出，前端不改写（裁决 3）')
  assert.equal(s.state.notice, null, 'store.saveToMedia 自己不写 notice——写那句是调用方（Conversation）的动作')
})

test('saveToMedia 失败时 notice 是那句人话，且不叫 onPlaced', async () => {
  const { ipc } = fakeIpc({
    saveToMedia: () => Promise.reject('手机拒绝了这次保存——请重试，或先在收件箱里删除这条'),
  })
  const s = createStore(ipc)
  const placed = []
  const ok = await s.saveToMedia('i1', (copy) => placed.push(copy))
  assert.equal(ok, false)
  assert.deepEqual(placed, [], '失败不能也叫 onPlaced——那会把成功句贴在失败后面')
  assert.equal(s.state.notice, '手机拒绝了这次保存——请重试，或先在收件箱里删除这条')
})
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/store.test.js 2>&1 | tail -20
```

Expected: 两条新测试 FAIL，`s.saveToMedia is not a function`。

（回填：正文原本这两条写的是 `const ipc = fakeIpc({…})`。`fakeIpc` 返回的是 `{ ipc, handlers }`（`test/store.test.js:12` 起、结尾 `return { ipc: Object.assign(ipc, over), handlers }`），不取解构就没有命令表，这条测试永远红不在它该红的地方。Task 4 实现方按仓库既有写法 `const { ipc } = fakeIpc({…})`（同文件 `:77`、`:99`、`:132` 都是这个形状）改正、其余逐字保留。Task 7 的四处同形缺陷一并回填。）

Modify `crates/app/ui/src/store.js`：在 `saveTo`（`:272-275`）之后加：

```js
    // 手机的「存到手机」。成功句交给 onPlaced（Conversation 拿它写 notice），失败由 attempt 写 notice。
    // 这里**不**调 setNotice：一次动作只有一处写 notice，成功走调用方、失败走 attempt——两处都写
    // 就会出现「成功后闪一下旧错误」。
    async saveToMedia(id, onPlaced) {
      const r = await attempt(() => ipc.saveToMedia(id))
      if (r.ok && onPlaced) onPlaced(r.value)
      return r.ok
    },
```

- [ ] **Step 5: Conversation.vue 三分支 + 按钮标签**

Modify `crates/app/ui/src/Conversation.vue`。`saveAs`（`:50-58`）整段替换为：

```js
async function saveAs(row) {
  // M3c（spec §5.1）：出口形态由 Rust 的 saveMode 决定，前端不判平台、不写文案（裁决 3）。
  // media → save_to_media（成品句上屏）；dialog → 保存面板 + save_to；null → 一句兜底。
  if (state.circle.saveMode === 'media') {
    await store.saveToMedia(row.id, (copy) => store.setNoticeText(copy))
    return
  }
  if (state.circle.saveMode === 'dialog') {
    const dest = await host.chooseDest(row.fileName || row.id)
    if (dest) await store.saveTo(row.id, dest)
    return
  }
  store.setNoticeText('这台设备没有可用的另存出口')
}
```

模板 `:102` 那行按钮：

```html
          <button v-else-if="it.row.hasBlob" class="act" @click="saveAs(it.row)">另存到…</button>
```

替换为（`v-else-if="it.row.hasBlob"` 与 `class="act"` 逐字保留——本任务**不**改门条件）：

```html
          <button v-else-if="it.row.hasBlob" class="act" @click="saveAs(it.row)">{{ state.circle.saveMode === 'media' ? '存到手机' : '另存到…' }}</button>
```

`saveMode === null` 时标签落回「另存到…」、点击出兜底句：这是有意的取舍——未知平台不该出现一个看着能用其实不能用的按钮名，也不该出现一个死掉的灰按钮（按钮今天本来就没有 `disabled`）。裁决抄进 ledger。

- [ ] **Step 6: 全绿复量 + 旧字段清零**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test 2>&1 | tail -14
HIT=$(grep -rn 'saveBlocked' src test)
printf 'saveBlocked 命中：%s\n' "${HIT:-零}"
```

Expected: `# pass` 相对 Task 0 基线**净增 2**（store 两条新测试；ipc/state 是改不是增）、`# fail 0`；`saveBlocked 命中：零`（有命中就是漏改，补到零再 commit）。

（回填两条复量口径，Task 14 判定要用：① node 24 的默认 reporter 打的是 `ℹ pass N`，不是正文写的 `# pass N`。② **两种跑法差 1**：`npm test` 的脚本是 `node --test test/*.test.js`（`package.json:10`）＝只跑 6 个 `.test.js`；裸 `node --test` 会把 `test/fixtures.js` 也当一个文件级测试，多 1。实测：Task 0 基线 npm 口径 **85**；Task 4 落地后 npm **87** / 裸 **88**（净增都是 +2）。**全程只用 npm 口径**，中途换方法会凭空多一条。正文 Task 14 那行的「净增 9」把 Task 4 的 ipc 那条按「+1」算，实际是改表不新增 ⇒ 累计应以 **87 + Task 7 实测净增** 判，不是 94。）

- [ ] **Step 7: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/ui
git commit -m "feat(m3c): 前端另存改成 saveMode 三态——手机「存到手机」吃成品句，桌面保留保存面板"
```

---

### Task 5: Kotlin `SharePlugin` —— intent 收流、净化落盘、推给 WebView

**Files:**
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt`（加 `TEXT_CAP` 与 `joinedText`）
- Modify: `crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt`（加 `joinedText` 一条）
- Create: `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt`

**Interfaces:**
- Consumes: `ShareRules`（Task 1）；框架钩子 `Plugin.load(webView)`（`tauri-2.12.3/mobile/android/.../Plugin.kt:49`，派发点 `PluginManager.kt:171-174`）与 `Plugin.onNewIntent(intent)`（`Plugin.kt:62`，派发点 `PluginManager.kt:102-104`，调用点壳里 `generated/TauriActivity.kt:26-28`）
- Produces: Kotlin 命令 `takePendingShare`（Task 6 的 Rust 调它），载荷 JSON 形状 `{ "payload": { "text": string|null, "files": [ { "name": string, "path": string, "size": number } ] } }`，空槽回 `JSObject()`；JS 侧全局钩子 `window.__oschatShare(<payload 字面量>)`（Task 7 注进 main.js）

**载荷形状是全档唯一的跨语言约定**，Task 5（Kotlin 产出）、Task 6（Rust 透传）、Task 7（JS 消费）三处必须逐字一致；改形状要同时改三处，ledger 里记为一条依赖。

- [ ] **Step 1: 先写 `joinedText` 的失败测试**

Modify `ShareRulesTest.kt`，在 `kindOfFollowsMimeAndStreamPresence` 之后加：

```kotlin
  @Test
  fun joinedTextPutsExtraFirstThenItemsAndNullWhenNothing() {
    // EXTRA_TEXT 与文本流同时到场时：extra 在前，流按到达顺序拼在后面。
    assertEquals("a", ShareRules.joinedText("a", listOf()))
    assertEquals("x\ny", ShareRules.joinedText(null, listOf("x", "y")))
    assertEquals("a\nb", ShareRules.joinedText("a", listOf("b")))
    // 空串与 null 都不算「有内容」：一条都没有时返回 null，让调用方判「这发没东西可发」。
    assertNull(ShareRules.joinedText(null, listOf()))
    assertNull(ShareRules.joinedText("", listOf("")))
    assertEquals("x", ShareRules.joinedText("", listOf("x")))
    assertEquals("x", ShareRules.joinedText(null, listOf("x", "")))
  }

  @Test
  fun textCapIsSixtyFourKiB() {
    assertEquals(65536, ShareRules.TEXT_CAP)
  }
```

需要的 import 补一行：`import org.junit.Assert.assertNull`。

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -25
```

Expected: `unresolved reference: joinedText`。

同车带走 Task 1 评审的两条裁定（都落在这一步，别另开一次 gradle 周期）：

1. 在既有的 `kindOfFollowsMimeAndStreamPresence`（`ShareRulesTest.kt:52`）里补一条 `assertEquals("none", ShareRules.kindOf("*/*", true))` —— `*/*` 那一支今天零覆盖，而它是 `buildPayload` 的 `else` 分支唯一的真实入口。
2. Step 2 在 `kindOf` 上方那行注释里写死返回值集合：`"text" | "files" | "none"`。跨语言契约不能只由注释暗示。

- [ ] **Step 2: 实现 `joinedText` 与 `TEXT_CAP`**

Modify `ShareRules.kt`，在 `kindOf` 之后（`}` 之前）加：

```kotlin
  // 文本流内联成聊天文本的上限：超过就当文件发。64 KiB 是「一条消息不该是论文」的口径，
  // 也是这条档里唯一的容量常数——改动它必须同时改上面那条钉它的测试。
  const val TEXT_CAP = 65536

  // 把 EXTRA_TEXT 与若干文本流拼成一条消息：extra 在前，items 按到达顺序在后；全空返回 null。
  fun joinedText(extra: String?, items: List<String>): String? {
    val parts = mutableListOf<String>()
    if (!extra.isNullOrEmpty()) parts.add(extra)
    parts.addAll(items.filter { it.isNotEmpty() })
    return if (parts.isEmpty()) null else parts.joinToString("\n")
  }
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -15
```

Expected: 12 passed / 0 failed（`ShareRulesTest` 9 条 = 原 7 + `joinedText` + `TEXT_CAP`；`SaveRulesTest` 3 条。Step 1 补的 `*/*` 断言长在已有方法里，不计数）。

- [ ] **Step 3: 写 `SharePlugin.kt`**

Create `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt`:

```kotlin
// M3c 分享入向（spec §2.1 路线 B、§3）。框架已经把 intent 送到插件手里
// （TauriActivity.onNewIntent → PluginManager.onNewIntent → Plugin.onNewIntent），
// 所以这里不碰 MainActivity；load(webView) 给的是活的 WebView，冷启动那一发读 activity.intent。
// 日志口径（spec §3 末）：只打条数与字节数——文件名、文本内容、上游异常原文一概不进日志。
package com.oschat.app

import android.app.Activity
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.ValueCallback
import android.webkit.WebView
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

@TauriPlugin
class SharePlugin(private val activity: Activity) : Plugin(activity) {
  private var webView: WebView? = null

  // 「最后一发未消费」槽（spec §3）：页面还没准备好（冷启动、或 JS 钩子还没注上）时留在这里，
  // 由 Rust 在启动完成时经 takePendingShare 取一次。这是**一次性取用**，不是轮询。
  // @Volatile 是因为这个槽有两个线程：主线程（load/onNewIntent → intake/deliver）写，
  // 插件命令线程（takePendingShare）读——JVM 不保证跨线程可见性，不写 volatile 可能永远读到 null。
  // 不配锁：这条槽最坏情况是「取到 null，下一发 intent 再给」，不是数据损坏。
  @Volatile private var pending: JSONObject? = null

  override fun load(webView: WebView) {
    this.webView = webView
    intake(activity.intent)
  }

  override fun onNewIntent(intent: Intent) {
    intake(intent)
  }

  // 框架的两个派发点（PluginManager.onNewIntent:102-104、onWebViewCreated:171-174）都没有 try/catch，
  // 插件抛出去就是整个 app 崩——冷启动那一发（load → intake）尤其要包。这里只留一句固定文案的告警：
  // 异常原文、文件名、uri 一概不进日志（spec §3 末的日志口径）。
  private fun intake(intent: Intent?) {
    val action = intent?.action ?: return
    if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return
    val payload = try {
      buildPayload(intent)
    } catch (e: Exception) {
      Log.w(TAG, "share intake failed")
      null
    }
    if (payload == null) {
      Log.i(TAG, "share intake dropped")
      return
    }
    pending = payload
    deliver()
  }

  private fun buildPayload(intent: Intent): JSONObject? {
    val uris = collectStreams(intent)
    val files = JSONArray()
    val texts = mutableListOf<String>()
    var totalBytes = 0L
    // taken 从**磁盘上已在的暂存名**起步，不是每次从空集开始（Task 5 评审 Important，正文原缺陷）：
    // 上一发分享的成品可能还躺在输入框里没发出去，同名再暂存会把它的字节直接覆盖掉——
    // 于是「附件 A」发出去的是内容 B。本壳在另一条写路上已经钉过同一条不变式
    // （`PlatformPlugin.kt:188`「同名不截断重写」也是从 `dir.list()` 起步）。
    // `list()` 返回 null（目录还不存在，即首次分享）时退化成空集：第一条名字反正撞不上。
    val taken: MutableSet<String> =
      File(activity.filesDir, SHARE_DIR_NAME).list()?.toMutableSet() ?: mutableSetOf()
    for ((index, uri) in uris.withIndex()) {
      val rawName = displayName(uri)
      // 顺序钉死：storedName → capBytes → disambiguate，绝不反过来、也不在 disambiguate 之后再 cap。
      // capBytes 是必需的：safeName 的 MAX_NAME=120 数的是 UTF-16 char，120 个汉字是 360 字节，
      // ext4/f2fs 的单个路径组件上限是 255 字节——不截字节就会在 stage() 的 FileOutputStream 上炸。
      val name = ShareRules.disambiguate(
        taken,
        ShareRules.capBytes(ShareRules.storedName(rawName, (index + 1).toLong()))
      )
      val staged = stage(uri, name) ?: return null
      taken.add(name)
      val size = staged.length()
      val mime = activity.contentResolver.getType(uri)
      when (ShareRules.kindOf(mime, true)) {
        // 小文本流内联成消息；大文本流和非文本流都当文件发。readText 之前先按字节数判，
        // 所以这条路上永远不会把 500 MB 读进内存。
        "text" -> if (size <= ShareRules.TEXT_CAP) {
          val body = try { staged.readText() } catch (e: Exception) { null }
          if (body == null) return null
          texts.add(body)
          staged.delete()
        } else {
          files.put(item(name, staged.absolutePath, size))
        }
        "files" -> files.put(item(name, staged.absolutePath, size))
        else -> staged.delete() // "none"：mime 缺失或 */*，不猜它是什么，整条丢掉
      }
      totalBytes += size
    }
    val text = ShareRules.joinedText(intent.getStringExtra(Intent.EXTRA_TEXT), texts)
    if (text == null && files.length() == 0) return null
    val payload = JSONObject()
    payload.put("text", text ?: JSONObject.NULL)
    payload.put("files", files)
    // 只有计数：这一行是这条档里唯一允许出现的 intake 日志。
    Log.i(TAG, "share intake files=" + files.length() + " bytes=" + totalBytes)
    return payload
  }

  private fun item(name: String, path: String, size: Long): JSONObject {
    val o = JSONObject()
    o.put("name", name)
    o.put("path", path)
    o.put("size", size)
    return o
  }

  // intent 里的流有两个来源：clipData（多发时的权威形状）与 EXTRA_STREAM。EXTRA_STREAM 的形状
  // 跟着 action 变：ACTION_SEND 是单个 Uri，ACTION_SEND_MULTIPLE 是 ArrayList<Uri>。
  // getParcelableExtra(EXTRA_STREAM, Uri::class.java) 在多发 intent 上会抛 ClassCastException，
  // 而框架派发点不接异常（见 intake 的注释）——所以这里按 extra 的**实际类型**分流：
  // 既不按 action 猜，也不需要 SDK 版本分支，两条 action 走同一段代码。
  private fun collectStreams(intent: Intent): List<Uri> {
    val out = mutableListOf<Uri>()
    val clip: ClipData? = intent.clipData
    if (clip != null) {
      for (i in 0 until clip.itemCount) {
        clip.getItemAt(i).uri?.let { out.add(it) }
      }
    }
    // Bundle.get(String) 的 deprecation 说的正是「不做类型检查」，而这里要的恰恰就是拿到原始对象
    // 再自己判类型，所以这条 suppression 是这条路形的必然，不是遗漏。
    @Suppress("DEPRECATION")
    val raw: Any? = try { intent.extras?.get(Intent.EXTRA_STREAM) } catch (e: Exception) { null }
    val extra: List<Uri> = when (raw) {
      is Uri -> listOf(raw)
      is ArrayList<*> -> raw.filterIsInstance<Uri>()
      else -> emptyList() // null、字符串、别的 Parcelable：不是收得进来的形状，整条当没有
    }
    for (uri in extra) {
      if (uri !in out) out.add(uri)
    }
    return out
  }

  private fun displayName(uri: Uri): String? {
    try {
      activity.contentResolver
        .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { c ->
          val i = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
          if (c.moveToFirst() && i >= 0 && !c.isNull(i)) return c.getString(i)
        }
    } catch (e: Exception) {
      Log.w(TAG, "share name query failed")
    }
    return uri.lastPathSegment
  }

  // content:// 流式拷进 app 私有目录。名字已经过 ShareRules 净化，所以 File(dir, name) 拼不出穿越。
  private fun stage(uri: Uri, name: String): File? {
    return try {
      val dir = File(activity.filesDir, SHARE_DIR_NAME)
      if (!dir.exists() && !dir.mkdirs()) throw IllegalStateException("mkdirs failed")
      val dest = File(dir, name)
      val input = activity.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("no stream")
      input.use { i -> dest.outputStream().use { o -> i.copyTo(o) } }
      dest
    } catch (e: Exception) {
      Log.w(TAG, "share stage failed")
      null
    }
  }

  private fun deliver() {
    val payload = pending ?: return
    val wv = webView ?: return
    // org.json 的 toString 会转义引号与控制字符，所以任意 EXTRA_TEXT 放进 JS 字符串是安全的
    // （ES2019 起 U+2028/2029 在字符串字面量里也合法，WebView 是现代 Chrome）。
    val script = "(function(){ if (window.__oschatShare) { window.__oschatShare(" + payload + "); return true } return false })()"
    wv.evaluateJavascript(script, ValueCallback { result ->
      // 只有页面确实收到了才清槽；"false"/"undefined"（冷启动、JS 还没跑）都保留给 takePendingShare。
      if (result == "true") pending = null
    })
  }

  @Command
  fun takePendingShare(invoke: Invoke) {
    val payload = pending
    if (payload == null) {
      invoke.resolve(JSObject())
      return
    }
    pending = null
    val resp = JSObject()
    resp.put("payload", payload as Any)
    invoke.resolve(resp)
  }

  companion object {
    private const val TAG = "oschat-share"
    const val SHARE_DIR_NAME = "oschat-share"
  }
}
```

`resp.put("payload", payload as Any)` 的显式 `as Any` 是必需的：`JSObject.put` 有 `Any?`（`JSObject.kt:121`）与 `String?`（`:129`）两个重载，`JSONObject` 同时匹配 `Any?`——不写死时 Kotlin 选哪一个取决于版本，写 `as Any` 把选择钉住。

- [ ] **Step 4: 编译门 + 单测复量**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:compileUniversalDebugKotlin 2>&1 | tail -20
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -12
```

Expected: 两条都 `BUILD SUCCESSFUL`；单测 12 passed / 0 failed；编译输出无 unused import 警告（`collectStreams` 改成按类型分流后 `android.os.Build` 在本文件已无用处，所以 import 表里没有它）。若 `compileUniversalDebugKotlin` 报 `@TauriPlugin` 需要的构造签名不匹配，照 `PlatformPlugin.kt` 的形状对齐（`private val activity: Activity) : Plugin(activity)`）——那是这个壳里唯一验证过的插件构造形态。

- [ ] **Step 5: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
        crates/app/gen/android/app/src/main/java/com/oschat/app/ShareRules.kt \
        crates/app/gen/android/app/src/test/java/com/oschat/app/ShareRulesTest.kt
git commit -m "feat(m3c): 分享入向的 Kotlin 收流——intent 净化落盘 + __oschatShare 推 + 挂起槽带 ack 清位"
```

---

### Task 6: Rust 分享通道 + manifest 一条 `<intent-filter>`

**Files:**
- Modify: `crates/app/src/platform.rs`（`Share` 句柄 + `share_init` + `extract_pending` + 两个 `take_pending_share`）
- Modify: `crates/app/src/commands.rs`（`pending_share` 命令）
- Modify: `crates/app/src/lib.rs:99-100, :161-...`（Android builder 多挂一个插件 + handler 加一行）
- Modify: `crates/app/gen/android/app/src/main/AndroidManifest.xml`（`.MainActivity` 加**一条** filter，含两个 `<action>`）

**Interfaces:**
- Consumes: Task 5 的 Kotlin 命令名 `takePendingShare` 与载荷形状
- Produces: IPC 命令 `pending_share() -> Result<Option<serde_json::Value>, String>`；`platform::extract_pending(&serde_json::Value) -> Option<serde_json::Value>`；manifest 里那条 filter（**Task 12** 的 `manifest_checks.mjs` 按它判据；Task 11 只管 keep 规则与签名）

- [ ] **Step 1: 先写 `extract_pending` 的失败测试**

Modify `crates/app/src/platform.rs`，在 `save_media_strings_are_distinct...` 之后加：

```rust
    /// Kotlin 的空槽回包是 `{}`（org.json 的 `put(key, null)` 是删键，不是写 null——地基读数 6），
    /// 而「有载荷」回 `{"payload":{…}}`。这四种形状都必须判对：把空对象当成有货，
    /// 前端就会弹出一张空白的「要发给谁」。
    #[test]
    fn extract_pending_treats_every_empty_shape_as_none() {
        assert!(extract_pending(&serde_json::json!({})).is_none());
        assert!(extract_pending(&serde_json::Value::Null).is_none());
        assert!(extract_pending(&serde_json::json!({ "payload": null })).is_none());
        let got = extract_pending(&serde_json::json!({ "payload": { "text": "hi", "files": [] } }));
        let got = got.expect("有 payload 就必须取到");
        assert_eq!(got["text"].as_str(), Some("hi"));
        assert_eq!(got["files"].as_array().map(|a| a.len()), Some(0));
    }
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test -p app --lib platform:: 2>&1 | tail -12
```

Expected: 编译失败 `cannot find function extract_pending in this scope`。

- [ ] **Step 2: platform.rs 实现**

在 Task 3 加的两个 `save_to_media` 之后加：

```rust
/// Kotlin 侧 `com.oschat.app.SharePlugin` 的 Rust 句柄（spec §2.1 路线 B）。
/// 它与 `Platform` 是两个插件、两个类：一个管「我们往 Kotlin 发」（另存、前台、通知），
/// 一个管「Kotlin 往我们这里存」（分享到达）。合在一起会让注册失败的影响面变大。
#[cfg(target_os = "android")]
#[derive(Clone)]
struct Share(tauri::plugin::PluginHandle<tauri::Wry>);

/// 分享插件本体。identifier `oschat_share`（spec §3）只在 `register_android_plugin` 里出现一次。
#[cfg(target_os = "android")]
pub fn share_init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("oschat_share")
        .setup(|app, api| {
            app.manage(Share(api.register_android_plugin(
                "com.oschat.app",
                "SharePlugin",
            )?));
            Ok(())
        })
        .build()
}

/// 从 `takePendingShare` 的回包里取载荷。空对象 / null / `payload: null` 三种都判 None。
/// 不带 cfg——这条判据在哪个平台都该成立，桌面 stub 也走它（见下面那条 not(android)）。
pub fn extract_pending(resp: &serde_json::Value) -> Option<serde_json::Value> {
    let payload = resp.get("payload")?;
    if payload.is_null() {
        return None;
    }
    Some(payload.clone())
}

/// 启动完成时取一次挂起的分享（spec §3：一次性取用，不是轮询）。
/// 取到即清槽由 Kotlin 负责（`takePendingShare` 里那一行）。
#[cfg(target_os = "android")]
pub async fn take_pending_share(handle: &AppHandle) -> Option<serde_json::Value> {
    let Some(share) = handle.try_state::<Share>() else {
        tracing::warn!("oschat_share 插件未注册");
        return None;
    };
    let share = share.inner().clone();
    // 通道级失败（Kotlin 抛在 resolve 之前、插件未注册成功、方法名不匹配）只留固定事件名：
    // 与同模块 `save_to_media` 的口径一致——异常原文绝不进日志，但静默 `.ok()?` 吞掉更不许。
    let Ok(resp) = share
        .0
        .run_mobile_plugin_async::<serde_json::Value>("takePendingShare", serde_json::json!({}))
        .await
    else {
        tracing::warn!("takePendingShare 通道未回包");
        return None;
    };
    extract_pending(&resp)
}

#[cfg(not(target_os = "android"))]
pub async fn take_pending_share(_handle: &AppHandle) -> Option<serde_json::Value> {
    None
}
```

（`run_mobile_plugin_async` 的第二参是 `impl Serialize`，空对象 `json!({})` 即可——Kotlin 侧 `takePendingShare` 不 `parseArgs`，所以载荷内容无语义。**不要**传 `()`：`()` 序列化成 `null`，Jackson 读 `null` 到 `Map` 会抛。）

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test -p app --lib platform:: 2>&1 | tail -12
```

Expected: 6 passed / 0 failed（Task 3 落地后 `platform::` 是 **5** 条：`keep_alive_desired_table`、`notify_payload_has_exactly_title_and_the_single_source_body`、`save_media_copy_table_is_the_two_placements_only`、`save_media_strings_are_distinct_and_carry_no_path_shape`、`save_to_media_args_serializes_to_exact_src_name_keys`；本任务加 `extract_pending_treats_every_empty_shape_as_none` 一条。正文原先写的 5 是 Task 3 之前的陈旧复量）。

- [ ] **Step 3: commands.rs 命令**

在 Task 3 新增的 `save_to_media` 之后加：

```rust
/// 取那一发挂起的分享（M3c spec §3）。回包是 Kotlin 的载荷原样透传——
/// 前端 `normalizeShare` 才是它的判据处，Rust 不解释内容、也不落日志（分享内容不进日志）。
#[tauri::command]
pub async fn pending_share(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    Ok(crate::platform::take_pending_share(&app).await)
}
```

- [ ] **Step 4: lib.rs 注册两处**

Modify `crates/app/src/lib.rs`：Android builder（`:99-100`）加一行插件，注释同步：

```rust
    // M3b（spec §3）：Android 多挂一个本地插件承担前台服务与消息通知；桌面 builder 一字不动，
    // 因为那两条命令在桌面是 no-op——挂上去只是把不存在的 Kotlin 类名塞进注册表。
    // M3c（spec §3）：再挂一个 SharePlugin——分享 intent 由框架派发到插件，桌面同样没有这个类。
    #[cfg(target_os = "android")]
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(crate::platform::init())
        .plugin(crate::platform::share_init());
```

`generate_handler!` 里 `app::commands::pending_share,` 加在 Task 3 那行 `app::commands::save_to_media,` 之后。

- [ ] **Step 5: manifest 加那条 filter**

Modify `crates/app/gen/android/app/src/main/AndroidManifest.xml`：在 `.MainActivity` 那个 `<activity>` 里，`MAIN`/`LAUNCHER` 那条 `</intent-filter>` 之后加：

```xml
            <!-- M3c spec §3/§5：分享面板入向。**一条** filter 带两个 action——`*/*` 已经吞了
                 text/plain，不照抄官方样例的第二条（那是把同一个匹配写两遍）。
                 不接 SENDTO/VIEW：那是「用 oschat 打开这个文件」，语义是另一条产品线。
                 零条 uses-permission。 -->
            <intent-filter>
                <action android:name="android.intent.action.SEND" />
                <action android:name="android.intent.action.SEND_MULTIPLE" />
                <category android:name="android.intent.category.DEFAULT" />
                <data android:mimeType="*/*" />
            </intent-filter>
```

- [ ] **Step 6: 便宜门全跑（含 Android 目标）**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test --workspace 2>&1 | tail -18
cargo check -p app --lib --target aarch64-linux-android 2>&1 | tail -8
cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -12
```

Expected: `cargo test --workspace` 净增 1（extract_pending 那条）0 failed；android target check `Finished` 0 warning；Kotlin 单测仍 12 passed（Task 5 后的数）。

- [ ] **Step 7: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/src/platform.rs crates/app/src/commands.rs crates/app/src/lib.rs \
        crates/app/gen/android/app/src/main/AndroidManifest.xml
git commit -m "feat(m3c): 分享通道接通——SharePlugin 注册 + pending_share 一次性取用 + manifest 一条 SEND/SEND_MULTIPLE filter"
```

---

### Task 7: 前端分享状态层 —— `normalizeShare` 判据 + `store` 三个动作

**Files:**
- Modify: `crates/app/ui/src/ipc.js`（`pendingShare` 一行）
- Modify: `crates/app/ui/src/state.js`（`share: null` + 两个常量 + 四个纯函数）
- Modify: `crates/app/ui/src/store.js`（三个动作 + `start()` 里的一次性取用）
- Modify: `crates/app/ui/test/ipc.test.js`、`test/state.test.js`、`test/store.test.js`

**Interfaces:**
- Consumes: Task 6 的 `pending_share`（回包 `{ text, files } | null`）与 Task 5 的载荷形状；既有 `ipc.sendText` / `ipc.sendFile`
- Produces: `S.normalizeShare(payload)`、`S.setShare`、`S.clearShare`、`S.SHARE_NEED_CIRCLE`、`S.SHARE_TARGET_GONE`、`state.share`、`store.shareArrived(payload)` / `store.dismissShare()` / `store.shareSend(target)`（Task 8 的 `ShareSheet.vue` 全部依赖这些名字）

- [ ] **Step 1: ipc 表——先改测试**

Modify `crates/app/ui/test/ipc.test.js`：在 Task 4 加的 `await ipc.saveToMedia('b1')` 之后加：

```js
  await ipc.pendingShare()
```

两个 `assert.deepEqual` 数组末尾分别加 `'pending_share',` 与 `{}`。标题（Task 4 里改成 `14 条命令` 的那条）**这次换成不带计数的说法**：

```js
test('命令表的命令名与入参键逐字对齐 commands.rs', async () => {
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/ipc.test.js 2>&1 | tail -18
```

Expected: FAIL，`ipc.pendingShare is not a function`。

- [ ] **Step 2: ipc 实现**

Modify `crates/app/ui/src/ipc.js`，在 Task 4 的 `saveToMedia` 那行之后加：

```js
    // M3c：冷启动那一发挂起的分享，启动完成时取**一次**（spec §3 明写「一次性取用，不是轮询」）。
    pendingShare: () => invoke('pending_share', {}),
```

- [ ] **Step 3: state 层——先写失败测试**

Modify `crates/app/ui/test/state.test.js`，在文件末尾追加：

```js
test('initialState 带 share: null（M3c §3：分享意图的暂存位）', () => {
  assert.equal(initialState().share, null)
})

test('normalizeShare 只认 Kotlin 那一格形状，其余一律 null', () => {
  assert.equal(normalizeShare(null), null)
  assert.equal(normalizeShare(undefined), null)
  assert.equal(normalizeShare('text'), null, '载荷必须是对象')
  assert.equal(normalizeShare({}), null, '既无文本又无文件 = 没有意图')
  assert.equal(normalizeShare({ text: null, files: [] }), null, 'Kotlin 的 JSONObject.NULL 与空数组')
  assert.equal(normalizeShare({ text: '', files: [] }), null, '空串不算内容')
  assert.deepEqual(normalizeShare({ text: 'hi' }), { text: 'hi', files: [] })
  assert.deepEqual(normalizeShare({ text: null, files: [{ name: 'a.txt', path: '/d/a.txt', size: 5 }] }),
    { text: null, files: [{ name: 'a.txt', path: '/d/a.txt', size: 5 }] })
  // files 里缺 path 的条目是 Kotlin 永远不该产出的形状——丢掉它，而不是把 undefined 递给 send_file。
  assert.deepEqual(normalizeShare({ text: null, files: [{ name: 'x' }, { path: '/d/y', size: 2 }] }),
    { text: null, files: [{ name: 'y', path: '/d/y', size: 2 }] })
  assert.deepEqual(normalizeShare({ text: null, files: [{ path: '/d/z.bin' }] }),
    { text: null, files: [{ name: 'z.bin', path: '/d/z.bin', size: 0 }] },
    'name 缺失时取路径末段，size 缺失时给 0——界面要能画出一行')
})

test('setShare / clearShare 就地改这一格', () => {
  const s = initialState()
  setShare(s, { text: 'hi', files: [] })
  assert.deepEqual(s.share, { text: 'hi', files: [] })
  clearShare(s)
  assert.equal(s.share, null)
})

test('两句分享门是成品句，不是 token', () => {
  assert.equal(SHARE_NEED_CIRCLE, '你还没加入圈子——先加入一个圈子，才能把分享的东西发出去')
  assert.equal(SHARE_TARGET_GONE, '那台设备已经不在了，请重新选一台')
})
```

那条测试的 import 行（`state.test.js` 顶部 `import { … } from '../src/state.js'`）要补上 `normalizeShare, setShare, clearShare, SHARE_NEED_CIRCLE, SHARE_TARGET_GONE`（`setShare`/`clearShare` 若已在 import 列表里就不重复）。

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/state.test.js 2>&1 | tail -18
```

Expected: FAIL，`The requested module '../src/state.js' does not provide an export named 'normalizeShare'`。

- [ ] **Step 4: state.js 实现**

Modify `crates/app/ui/src/state.js`。在 `export const ALL = 'all'`（`:5`）之后加两个常量：

```js
// M3c（spec §3）：分享入向的两句门。文案单源在前端这一处是**例外**——
// 它们不是「上游失败的翻译」（那是 Rust 表的地盘），而是「本机意图没条件落地」的说明，
// 与 composerHint 同档。SHARE_TARGET_GONE 出现的唯一路径是名单在 sheet 打开期间变了。
export const SHARE_NEED_CIRCLE = '你还没加入圈子——先加入一个圈子，才能把分享的东西发出去'
export const SHARE_TARGET_GONE = '那台设备已经不在了，请重新选一台'
```

在 `initialState` 的 `circle: { … },` 之后（`peers: []` 之前）加：

```js
    // M3c（spec §3）：分享面板送进来的「意图」——{ text: string|null, files: [{name,path,size}] } | null。
    // 它绝不自动发：只有用户在 ShareSheet 点名某台设备后 shareSend 才动传输。
    share: null,
```

在文件末尾（`setNotice` 之后）加四个纯函数：

```js
// —— M3c 分享入向（spec §3）。形状由 Kotlin 的 SharePlugin 决定（Task 5 的载荷约定），
// 这里做三件事：不认的形状一律 null、缺 name 用路径末段兜、空意图不产生一张空白弹层。
export function normalizeShare(payload) {
  if (!payload || typeof payload !== 'object') return null
  const files = Array.isArray(payload.files)
    ? payload.files
        .filter((f) => f && typeof f.path === 'string' && f.path.length > 0)
        .map((f) => ({
          name: typeof f.name === 'string' && f.name ? f.name : f.path.split('/').pop(),
          path: f.path,
          size: Number.isFinite(f.size) ? f.size : 0,
        }))
    : []
  const text = typeof payload.text === 'string' && payload.text.length > 0 ? payload.text : null
  if (text === null && files.length === 0) return null
  return { text, files }
}

export function setShare(s, share) {
  s.share = share
}

export function clearShare(s) {
  s.share = null
}

// 弹层上那一行摘要：文件优先显示「N 个文件」，纯文本显示前 60 字。内容不进日志（spec §3 末），
// 这只是屏幕上的一次呈现。
export function shareSummary(share) {
  if (!share) return ''
  const parts = []
  if (share.text !== null) parts.push(share.text.length > 60 ? `${share.text.slice(0, 60)}…` : share.text)
  if (share.files.length > 0) parts.push(`${share.files.length} 个文件`)
  return parts.join(' · ')
}
```

`shareSummary` 也要加一条测试（放在 `setShare / clearShare` 那条之后）：

```js
test('shareSummary 一行说清意图：文本截到 60 字，文件只报条数', () => {
  assert.equal(shareSummary(null), '')
  assert.equal(shareSummary({ text: 'hi', files: [] }), 'hi')
  assert.equal(shareSummary({ text: null, files: [{ name: 'a', path: '/a', size: 1 }] }), '1 个文件')
  assert.equal(
    shareSummary({ text: 'x'.repeat(70), files: [{ name: 'a', path: '/a', size: 1 }, { name: 'b', path: '/b', size: 1 }] }),
    `${'x'.repeat(60)}… · 2 个文件`,
  )
})
```

（`shareSummary` 记得同步加进 `state.test.js` 顶部的 import 列表。）

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/state.test.js 2>&1 | tail -12
```

Expected: PASS（相对 Step 3 之前净增 **5** 条：Step 3 的四条 + Step 4 补的 `shareSummary`）。

- [ ] **Step 5: store 动作——先写失败测试**

Modify `crates/app/ui/test/store.test.js`。`fakeIpc` 默认表里 Task 4 加的那行 `saveToMedia` 之后加：

```js
    pendingShare: () => Promise.resolve(null),
```

在文件末尾追加四条：

```js
test('启动时取一次 pending_share：有货就摆进 state.share，只取一次', async () => {
  const calls = []
  const { ipc } = fakeIpc({
    // platform 必须是 android：start() 里那道一次性取用的门就认这个值，
    // 而 CIRCLE() 的默认 platform 是 'macos'（fixtures.js:9）——不覆写的话这条测试永远红在「没人调用」。
    circleStatus: () => Promise.resolve(CIRCLE({ platform: 'android' })),
    pendingShare: () => { calls.push(1); return Promise.resolve({ text: '冷启动那一发', files: [] }) },
  })
  const s = createStore(ipc)
  await s.start()
  assert.deepEqual(calls, [1], '一次性取用：一次 start 只取一发，不许有轮询')
  assert.deepEqual(s.state.share, { text: '冷启动那一发', files: [] })
})

test('未入网时的分享只出一句门，不摆弹层', async () => {
  const { ipc } = fakeIpc({ circleStatus: () => Promise.resolve(CIRCLE({ joined: false })) })
  const s = createStore(ipc)
  // 先 start()：joined 这道门的真相必须来自启动拉取。不 start 就直接调 shareArrived 的话，
  // 测试只是碰巧落在 initialState 的 joined:false 上，证明不了门认的是圈子状态。
  await s.start()
  await s.shareArrived({ text: 'hi', files: [] })
  assert.equal(s.state.share, null)
  assert.equal(s.state.notice, '你还没加入圈子——先加入一个圈子，才能把分享的东西发出去')
})

test('shareSend 先文本后文件、一条失败即停，全成才清意图', async () => {
  const sent = []
  const { ipc } = fakeIpc({
    sendText: (t, b) => { sent.push(['text', t, b]); return Promise.resolve([]) },
    // 哨兵串：断言「Rust 的成品句原样穿过 attempt」必须用 fake 自己抛的那串，
    // 不许用与期望相同的中文——否则一个「硬编码文案而不透传」的实现也能通过。
    sendFile: (t, p) => { sent.push(['file', t, p]); return p.endsWith('bad') ? Promise.reject('SENTINEL-发不出去') : Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start() // shareArrived 认 joined、shareSend 认名单——两者的真相都由这次启动拉取给出
  await s.shareArrived({ text: 'hi', files: [{ name: 'a', path: '/d/a', size: 1 }, { name: 'b', path: '/d/bad', size: 1 }] })
  assert.equal(s.state.share !== null, true)
  const ok = await s.shareSend('dev-2')
  assert.equal(ok, false, '第二条失败 → 这一发没发完')
  assert.deepEqual(sent, [['text', 'dev-2', 'hi'], ['file', 'dev-2', '/d/a'], ['file', 'dev-2', '/d/bad']])
  assert.equal(s.state.notice, 'SENTINEL-发不出去', '失败句原样进 notice：一次动作一处写（裁决 3）')
  assert.equal(s.state.share !== null, true, '没发完就把意图留着，让用户决定重发还是丢弃')
})

test('shareSend 对着不在名单的目标：一句门，一条都不发', async () => {
  const sent = []
  const { ipc } = fakeIpc({
    sendText: (t, b) => { sent.push(['text', t, b]); return Promise.resolve([]) },
  })
  const s = createStore(ipc)
  await s.start() // 默认 peers() 就是 [PEER('dev-2')]：名单里有 dev-2、没有 dev-9
  await s.shareArrived({ text: 'hi', files: [] })
  const ok = await s.shareSend('dev-9')
  assert.equal(ok, false)
  assert.deepEqual(sent, [])
  assert.equal(s.state.notice, '那台设备已经不在了，请重新选一台')
})
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
node --test test/store.test.js 2>&1 | tail -22
```

Expected: 四条 FAIL。第一条红在 `calls` 为空（`start()` 里还没人取 `pendingShare`），另三条红在 `s.shareArrived is not a function`。

- [ ] **Step 6: store.js 实现**

Modify `crates/app/ui/src/store.js`。三个动作里 `shareArrived` 被 `start()` 直接调用，所以它们定义成 **`attempt`（`:61-72`）之后的本地函数**，再由 `return { … }` 里的对象以简写引用——写在对象字面量里 `start()` 就拿不到它。

在 `attempt` 函数之后加（缩进照 `createStore` 内部既有函数那一层）：

```js
    // —— M3c 分享入向（spec §3）。两条来源（Kotlin 推 + 启动一次性取）都汇进 shareArrived 这一个门。
    async function shareArrived(payload) {
      const share = S.normalizeShare(payload)
      if (!share) return false // 空意图不弹层，也不写 notice：Kotlin 已经丢掉了那一发
      if (!state.circle.joined) {
        S.setNotice(state, S.SHARE_NEED_CIRCLE)
        return false
      }
      S.setShare(state, share)
      return true
    }

    // 绝不自动发（spec §3）：目标必须由用户在 ShareSheet 上点定。名单变了就报那句门。
    // 文件逐条发、一条失败即停——剩下的不猜对方要不要；全成才清意图。
    async function shareSend(target) {
      const share = state.share
      if (!share) return false
      if (!state.peers.some((p) => p.hostname === target)) {
        S.setNotice(state, S.SHARE_TARGET_GONE)
        return false
      }
      let ok = true
      if (share.text !== null) ok = (await attempt(() => ipc.sendText(target, share.text))).ok
      if (ok) {
        for (const f of share.files) {
          const r = await attempt(() => ipc.sendFile(target, f.path))
          if (!r.ok) { ok = false; break }
        }
      }
      if (ok) S.clearShare(state)
      return ok
    }
```

然后在 `createStore` 的 `return { … }` 对象里，`saveToMedia` 那个方法之后加三行简写：

```js
      shareArrived,
      shareSend,
      dismissShare: () => S.clearShare(state),
```

最后 `start()`（`:108-122`）里，`if (r.value.joined) await pull()` 之后加：

```js
      // M3c（spec §3）：冷启动那一发分享。只在 Android 取，且只取这一次——
      // 热启动的那一发由 Kotlin 直接 evaluateJavascript 推给 window.__oschatShare（Task 8）。
      if (r.value.platform === 'android') {
        const p = await attempt(() => ipc.pendingShare())
        if (p.ok && p.value) await shareArrived(p.value)
      }
```

- [ ] **Step 7: 全绿 + Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
npm test --prefix crates/app/ui 2>&1 | tail -8
git add crates/app/ui
git commit -m "feat(m3c): 分享意图进前端状态层——normalizeShare 判据 + shareSend 绝不自动发 + 启动一次性取用"
```

Expected: `ℹ fail 0`；**node 判据 = 87 + 9 = 96**（Task 4 落地后 `npm test` 实测 87，本任务净增 9：state 5 条 + store 4 条，ipc 那条只换标题不计数）。只用 npm 口径——`npm test` 的脚本是 `node --test test/*.test.js`，裸 `node --test` 会把 `test/fixtures.js` 多算成一条文件级测试（Task 4 已裁定），中途换方法会凭空多一条。node 24 打的是 `ℹ pass N`，不是 `# pass N`。**把实际 `ℹ pass` 数字抄进 ledger**——之后每次复量都对照它，不是凭记忆。

---

### Task 8: 分享面 —— `ShareSheet.vue` + `window.__oschatShare` + 玻璃层

**Files:**
- Create: `crates/app/ui/src/ShareSheet.vue`
- Modify: `crates/app/ui/src/main.js`（注一个全局钩子）
- Modify: `crates/app/ui/src/App.vue`（import + 挂载）
- Modify: `crates/app/ui/src/glass.css`（两条类，z 11 / 12）

**Interfaces:**
- Consumes: Task 7 的 `store.shareArrived` / `store.shareSend` / `store.dismissShare`、`S.shareSummary`、`state.share`、`state.peers`（`{hostname, displayName, online}`）
- Produces: `window.__oschatShare(payload)`（Task 5 的 Kotlin 脚本逐字对应：它只判「这个钩子在不在」，ack 由 Kotlin 那段 IIFE 自己 `return true`，与本函数返回值无关）

本任务没有 node 单测可写（这个仓不测 `.vue`，界面证据归 `narrow_viewport.sh` 与装机 U 项）。它的「红→绿」证据是 **vite 模板编译**：`npm run build` 在引用了还不存在的组件时必须失败。

- [ ] **Step 1: 先在 App.vue 里引用尚未创建的组件，确认构建红**

Modify `crates/app/ui/src/App.vue`：`import Composer from './Composer.vue'`（当前在 `:6`）之后加：

```js
import ShareSheet from './ShareSheet.vue'
```

模板里 `<Scene />` 之后、那张 `.scrim--drawer` 之前加：

```html
    <!-- M3c：分享意图的「要发给谁」。z 11/12 压在抽屉(10)之上、既有浮层(20)之下。 -->
    <ShareSheet />
```

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
npm run build 2>&1 | tail -12
```

Expected: `Could not resolve "./ShareSheet.vue"` 之类的 vite 解析失败。（这一发红就是本任务的 RED——它证明 App.vue 真的在渲染这个组件。）

- [ ] **Step 2: 写 `ShareSheet.vue`**

Create `crates/app/ui/src/ShareSheet.vue`:

```vue
<script setup>
// M3c 分享面（spec §3）：分享面板进来的是「意图」，收件人必须由用户点定——这一面绝不自动发。
// 目标只列圈内在线设备（state.peers 里 online 的那些）；局域网直发是另一条线，
// 分享走的是圈子那条既有传输（send_text / send_file），所以不把 lan 设备混进来。
import { computed, inject } from 'vue'
import { shareSummary } from './state.js'
import { formatSize } from './format.js'

const store = inject('store')
const state = store.state

const targets = computed(() =>
  state.peers
    .filter((p) => p.online)
    .map((p) => ({ hostname: p.hostname, label: p.displayName || p.hostname })),
)
const summary = computed(() => shareSummary(state.share))

async function send(hostname) {
  await store.shareSend(hostname)
}
</script>

<template>
  <template v-if="state.share">
    <!-- 遮罩沿用页面既有的 .scrim 配方（同 App.vue 抽屉那对 scrim / scrim--drawer），
         只用 .scrim--share 叠一层 z-index 11，不另造近似色值。 -->
    <div class="scrim scrim--share" @click="store.dismissShare()"></div>
    <section class="panel share-sheet" aria-label="要发给谁">
      <header>
        <h2>要发给谁</h2>
        <button class="act close" @click="store.dismissShare()">取消</button>
      </header>
      <p class="share-summary">{{ summary }}</p>
      <ul v-if="state.share.files.length" class="share-files">
        <li v-for="f in state.share.files" :key="f.path">
          <span class="name">{{ f.name }}</span>
          <span class="size">{{ formatSize(f.size) }}</span>
        </li>
      </ul>
      <!-- 失败句必须在面里显示：send 没成时意图留着、弹层不关，而页面根上那条 .notice 落在
           视口底部——正好被这张带安全区的 sheet 盖住，scrim 又把它压暗。用户点完按钮
           只看到「弹层没关」，那就是界面上的静默失败。这一面只读不写：state.notice 只在
           store 一处写定（一次动作一处文案，裁决 3 的口径），这里只是同一句人话的第二个视图。 -->
      <p v-if="state.notice" class="share-notice">{{ state.notice }}</p>
      <p v-if="targets.length === 0" class="share-empty">圈里没有在线的设备——等它上线，或先取消这次分享。</p>
      <div v-else class="share-targets">
        <button v-for="t in targets" :key="t.hostname" class="act" @click="send(t.hostname)">
          {{ t.label }}
        </button>
      </div>
    </section>
  </template>
</template>
```

这一段不写 `picked` 之类的「以后可能用」的 computed（YAGNI）：模板没引用的东西不进这一版。

- [ ] **Step 3: 注全局钩子**

Modify `crates/app/ui/src/main.js`：把末尾的 `store.start()` 替换为：

```js
// M3c（spec §3）：分享入向的唯一 JS 入口，只注这一个（host.js 的注入缝纪律不变）。
// Kotlin 那一发脚本是 `(function(){ if (window.__oschatShare) { window.__oschatShare(payload); return true } return false })()`
// ——**ack 的判据是「钩子存在」，由 Kotlin 自己 return true**，不是本函数的返回值：
// 回 false、回 undefined 都不影响它清槽，所以这里不装成 ACK。收到 true 才清挂起槽；
// 钩子还没注上（冷启动）时那一发留在槽里，由 store.start() 里的 pending_share 取一次。
window.__oschatShare = (payload) => {
  void store.shareArrived(payload)
}
store.start()
```

- [ ] **Step 4: 玻璃层两条类**

Modify `crates/app/ui/src/glass.css`：在 `.scrim--drawer`（`:479` 那一行）之后加：

```css
/* M3c 分享面的 scrim：沿用本文件唯一的 scrim 配方（.scrim），只叠一层 z-index 11——
   与 .scrim--drawer 给同一张 scrim 加层的既有写法一致，不另造近似色值。 */
.scrim--share { z-index: 11; }
```

然后在 `.drawer-body, .drawer-foot { background: var(--panel-deep); }` 那一组之后加 sheet 那一组：

```css
/* sheet 12——压在抽屉(10)之上、拖放遮罩(20)之下，与 drawer 那对（9/10）同一层差规则。
   表面（半透明底 + 高光内描边 + 柔阴影）由模板里的 `class="panel share-sheet"` 提供，
   这里**只覆盖底色**：--panel-solid（0.86）而不是 --panel（0.66）——浮在上层的东西要挡住下面的
   会话流，半透明玻璃在这种时候是读不清（spec §7 钉的是配方，alpha 是数值，同 F-6 那条口径）。
   同特异度下本条在 .panel 之后，覆盖成立；radius 18 同理。
   bottom 带 safe-area：Android 壳是 edge-to-edge，写死 18px 会把「发给谁」那排按钮的一部分
   落进系统手势条里——本文件对底边的既有写法就是 calc(<缝> + env(safe-area-inset-bottom, 0px))，
   桌面 env() 取 0，读数不变。 */
.share-sheet {
  position: fixed;
  z-index: 12;
  left: 50%;
  bottom: calc(18px + env(safe-area-inset-bottom, 0px));
  transform: translateX(-50%);
  width: min(520px, calc(100vw - 24px));
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px 16px;
  border-radius: 18px;
  background: var(--panel-solid);
}

.share-sheet header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.share-sheet h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
}

.share-summary {
  margin: 0;
  font-size: 13px;
  opacity: 0.82;
  word-break: break-word;
}

/* 与页面根上那条 .notice 同一句人话（同一个 state.notice，只在 store 一处写定，裁决 3），
   颜色口径也与它一致。 */
.share-notice {
  margin: 0;
  color: var(--danger);
  font-size: 12px;
  word-break: break-word;
}

.share-files {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 30vh;
  overflow-y: auto;
}

.share-files li {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  font-size: 13px;
}

.share-files .name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.share-files .size {
  flex: none;
  opacity: 0.7;
  font-variant-numeric: tabular-nums;
}

.share-empty {
  margin: 0;
  font-size: 13px;
  opacity: 0.75;
}

.share-targets {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
```

三处已由控制器现场确认（照抄即可，不必再猜；一律用**选择器名**定位，行号会随每次 CSS 增删漂移，不作依据）：`:root` 里 `--panel-solid`（rgba(14,16,20,0.86)）、`--stroke`、`--shadow` 三个 token 名逐字存在；`.act` 是**裸类**（只有 padding/radius/font-size）且全局 `button` 复位也在本文件，所以 sheet 里的按钮不需要再补一层 `.share-sheet .act`；`.panel` 给的是 background + border + radius + **inset 高光** + shadow，模板把 `panel` 与 `share-sheet` 两个类并写即可拿到配方；遮罩**不自己写底色**，模板叠 `class="scrim scrim--share"`，本文件只给 `.scrim--share` 一条 z-index——与 `.scrim--drawer` 同一既有写法（`.scrim` 的淡入动画与底色因此自动继承）。仍要**肉眼过一遍构建后的界面**：`width: min(520px, 100vw - 24px)` 与 `max-height: 30vh` 的文件列表在窄屏是否折得好看，属装机 U 项（Task 16），不在本任务判。

- [ ] **Step 5: 构建 + 既有门复量**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/ui
npm run build 2>&1 | tail -12
npm test 2>&1 | tail -8
```

Expected: `✓ built`（无 `Could not resolve`）；`npm test` 与 Task 7 落地后的实测一致——**`ℹ pass 98 / ℹ fail 0`**（本任务不加测试；`dist/` 已被根 `.gitignore:4` 忽略，构建不脏工作树）。**这一步不重编 APK**——构建产物 `dist/` 只服务于 vite 的模板编译门，真正进包在 Task 14。

- [ ] **Step 6: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/ui/src/ShareSheet.vue crates/app/ui/src/App.vue crates/app/ui/src/main.js crates/app/ui/src/glass.css
git commit -m "feat(m3c): 分享面 ShareSheet 上线——只列圈内在线设备、__oschatShare 只注钩子、玻璃层压到抽屉之上"
```

（回填：这句文案按评审轮的 ack 事实改过——钩子不返回值，ack 由 Kotlin 自己的 `return true` 决定。`1cc15bb` 那发 commit message 是计划原文写的「带回 ack」，历史不动，以本条为准。）

---

### Task 9: Kotlin 同车修复 —— §7.3 (a) 服务不自建通知 / (d) 通知权限运行时申请 / (g) 服务有日志

**Files:**
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/KeepAliveService.kt`（文件头 `:2` 那句口径、`onStartCommand`（现 `:22-26`）、`companion object`（现 `:69-72`））
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt`（`load`（现 `:55-63`）、`companion object`（现 `:206-210`））

**Interfaces:**
- Consumes: 无（这一格不改任何跨语言键名；`setKeepAlive` 的入参键仍是 `on`，Task 10 才钉它）。
- Produces: `KeepAliveService` 的 tag 常量 `oschat-service`（U67 真机档取 logcat 的锚）、`PlatformPlugin` 在 API ≥ 33 上弹一次 `POST_NOTIFICATIONS` 授权框。

**这一格为什么没有 JVM 单测（先说清楚，别拿「编译过了」冒充「测过了」）**：`Service.onStartCommand` 的 `intent == null` 那一发、`startForeground` 的抛与不抛、`Activity.checkSelfPermission`/`requestPermissions` 这三样**只存在于真机的系统回调里**——Robolectric 不在依赖里，也不为这一格引进（spec §2 零新增依赖那条）。所以本任务的自动读数只有 `:app:compileUniversalDebugKotlin` 与 `:app:testUniversalDebugUnitTest`（Task 1/2 的纯函数照跑，不许因为动了这个文件就红），**判据本身落在 U67 的真机档**（spec §7 表：`(a)(b)(c)(g)` 四条），Task 16 取那一发的 logcat 与 `dumpsys`。

- [ ] **Step 1: `(a)` + `(g)` —— `KeepAliveService.onStartCommand` 的空 intent 分支、`startForeground` 的捕获、以及 TAG**

把 `onStartCommand` 那**一个函数**（`:22-26`，`class` 声明在 `:18`、`onBind` 在 `:20`，**两条都不许动**——计划初稿把这段写成 `:18-26` 是错的复量，照它替换会把类头和 `onBind` 一起换掉）整段换成：

```kotlin
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // §7.3(a)：intent == null 是系统回收进程之后**自己**把服务拉起的那一发——此刻连接并不在（Rust 侧没跑起来）。
    // 无条件 asForeground() 会把「正在维持圈子连接」那条常驻通知凭空建回来，那就是谎报状态。
    // 空 intent 这一发不起前台、直接停自己；拉起是正当的（Rust 装配那一发带 intent），由下一次装配重走。
    if (intent == null) {
      Log.w(TAG, "system restart without an intent, standing down")
      stopSelf()
      return START_NOT_STICKY
    }
    // 必须在 startForegroundService 之后 5s 内起前台，否则系统 ANR/崩——这里放在开跑第一行。
    // §7.3(a) 的第二半截：起前台失败不许崩在 service 里，所以捕获之后**必须**停自己，不能只是 return。
    // 为什么超时不再响：setServiceForegroundInnerLocked 跑过参数与 manifest 类型那几道校验之后，第一件事就是
    // 清 fgRequired 并撤掉那条 SERVICE_FOREGROUND_TIMEOUT_MSG，撤完才去判「允许不允许」、抛 ForegroundServiceStartNotAllowedException。
    // 不是 stopSelf() 取消了它——fgRequired 还挂着的时候 stopSelf() 走的是另一条：bringDownServiceLocked
    // 见到 fgRequired 为真会改发 SERVICE_FOREGROUND_CRASH_MSG。
    // 残口（诚实登记）：校验段本身也抛（notification 为 null、startForeground 传的类型不是 manifest
    // foregroundServiceType 的子集——AndroidManifest.xml 里那个 service 元素今天写的是 remoteMessaging，
    // 与 R-4 传的类型一致所以不响），加上渠道/通知那几步在 startForeground 之前——这些抛都发生在义务被清**之前**，
    // 这一发 stopSelf() 就正好落进那条崩支。窗口只有真机能验 ⇒ U67 取那一发 logcat，不在这里假设它不会发生。
    try {
      asForeground()
    } catch (e: Exception) {
      Log.w(TAG, "start foreground rejected")
      stopSelf()
      return START_NOT_STICKY
    }
    Log.i(TAG, "foreground up")
    return START_STICKY
  }
```

`companion`（`:69-72`）里加 tag，并补 `import android.util.Log`（放在 `android.os.IBinder` 之后，与 `PlatformPlugin.kt` 的 import 序同一形态）：

```kotlin
  companion object {
    const val KEEPALIVE_CHANNEL = "oschat_keepalive"
    private const val NOTIF_ID = 4_711
    // §7.3(g)：这个 tag 在 `m3-acceptance.md` §7.1 的 logcat 过滤器里已经加宽了，但文件里一条 Log 都没有，
    // 那一格恒 0 行——0 行不等于抓到干净。上面三条分支就是它的 call site。
    private const val TAG = "oschat-service"
  }
```

- [ ] **Step 2: 顺手把那行注释的口径钉对（只动注释，不动语义）**

`:2` 现在写「那条对 targetSdk ≥ 15 有……的硬时限」——`targetSdk` 的取值是 API 级别，Android 15 是 **35**。改成：

```kotlin
// 为什么不是 dataSync：那条对 targetSdk ≥ 35（Android 15）有「24 小时内累计 6 小时」的硬时限，超时不调 stopSelf 就抛
```

后半句一字不动。

- [ ] **Step 3: `(d)` —— `PlatformPlugin.load` 里申请 `POST_NOTIFICATIONS`**

`PlatformPlugin.kt` 补两条 import（按本文件的 ASCII 序：`android.Manifest` 放在 `android.app.Activity` **之前**，`android.content.pm.PackageManager` 放在 `android.content.Intent` 与 `android.os.Build` 之间），`load`（`:55-63`）在渠道块**之后**加：

```kotlin
    // §7.3(d)：API 33 起 manifest 里那条 POST_NOTIFICATIONS 只是「我要用」，不弹授权框就一条通知都不出（L-4）。
    // 框架里的请求口通读六条（app/tauri/plugin 下：Plugin.kt:293/396/421/440、PluginHandle.kt:70、PluginManager.kt:162）。
    // 前五条都要一发 JS Invoke（Plugin.kt 那四条还要 @TauriPlugin(permissions=[...]) 的别名表才起得来）——
    // 这一发是 load() 里主动要的，手上没有 invoke 可传。
    // 只剩 PluginManager.requestPermissions(permissionStrings, callback)（:162）确实不要 Invoke，
    // 但它是 object 上的全局单槽回调（:166 后注册顶掉前一个），为一条**只看一次、结果不接**的请求去占那个槽不值。
    // 壳里的 PermissionHelper 通读四条是 hasPermissions / hasDefinedPermission / hasDefinedPermissions /
    // getUndefinedPermissions，全是**查**的口子，没有**要**的口子。所以走 Activity 的平台 API 直发、不接结果。
    // 装机是 API 31，这一支今天不触发 ⇒ U67 按「登记档」判，不写 PASS。
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
      activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
        PackageManager.PERMISSION_GRANTED
    ) {
      try {
        activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTIFY_PERM_REQ)
      } catch (e: Exception) {
        // 固定短语，不打 e.message（spec §8）。被拒只是这一发弹不出授权框，通知路径照旧走 U58 那条抑制判断。
        Log.w(TAG, "notification permission request rejected")
      }
    }
```

`companion object`（`:206-210`）加一行：

```kotlin
    private const val NOTIFY_PERM_REQ = 4_712
```

（请求码只要不与壳里别的请求撞号即可；今天壳里只有我们这一个插件在用 `Activity.requestPermissions`。）

- [ ] **Step 4: 编译门 + 既有 Kotlin 单测复量**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
./gradlew :app:compileUniversalDebugKotlin 2>&1 | tail -8
./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -8
```

Expected: 两条 `BUILD SUCCESSFUL`；单测条数与 Task 5 之后的**实测**读数一致（本档计划形状：Task 2 后 10 = `ShareRulesTest` 7 + `SaveRulesTest` 3，Task 5 加 `joinedText` + `TEXT_CAP` 两条 ⇒ 12；Task 9 本身不加测试，所以这条门只验「没弄坏」）。抄 ledger 里 Task 5 的实测数，别按这条凑数。**这一步不重编 APK**（集中在 Task 14）。

- [ ] **Step 5: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add crates/app/gen/android/app/src/main/java/com/oschat/app/KeepAliveService.kt crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt
git commit -m "fix(m3c): §7.3(a)(d)(g) 落码——空 intent 不再自建常驻通知、startForeground 有捕获、API 33+ 申请通知权限、oschat-service 真有 call site"
```

---

### Task 10: Rust 同车修复 —— §7.3 (b) 回前台重发 / (c) `on` 键的字节钉测

**Files:**
- Modify: `crates/app/src/lib.rs`（`:197` 那个 `app.run(move |handle, event| {` 闭包的开头）
- Modify: `crates/app/src/platform.rs`（`KeepAliveArgs` 的 cfg 形状 + `#[cfg(test)]` 新增一条字节断言）

**Interfaces:**
- Consumes: `app::state::AppState` 的 `has_hub()` / `error()`（`supervisor.rs:147-150` 已在用这一对）、`platform::keep_alive_desired` / `platform::set_keep_alive`、android 分支已有的 `slot_for_run`（`lib.rs:87`）。
- Produces: 无新接口——这一格只是把**已有**的 `set_keep_alive(desired)` 多接一个生命周期事件，并给已有的键名加一条钉测。

**为什么是 `RunEvent::WindowEvent { event: WindowEvent::Resumed }` 而不是 `RunEvent::Resumed`（这一格最容易踩空，先把证据摆全）**：`tauri-2.12.3/src/app.rs`（lock 版本，本轮逐行复量）里两个 `Resumed` 是**不同的事件**——
- `RunEvent::Resumed`（`app.rs:252`）的文档是「Sent if the event loop is being resumed」，它由 `StartCause::Poll` 驱动（`app.rs:2750` 那一支从 `RuntimeRunEvent::Resumed` 映射），也就是**事件循环每轮空转都会发一次**。挂上去就是本档红线的那条「不要定时器轮询」，而且它在桌面也发。
- `WindowEvent::Resumed`（`app.rs:169`）的文档逐字写着：**「Android: This is triggered by `onResume` method of the Activity. The first `onResume()` is ignored to match the iOS implementation, since that is called on activity creation.」** ⇒ 它只在**真正回到前台**时发，且冷启动那一发被框架自己吞掉了——这正好与 `supervisor.rs:147` 那次 bootstrap 调用互补（装配那一发负责首启，这一发负责回前台），不会重复发。
- 它是 `#[cfg(mobile)]` 的变体（`app.rs:168` 那行注解），桌面**根本不存在这个变体** ⇒ 整块必须 `#[cfg(target_os = "android")]`，不许裸写。

- [ ] **Step 1: `(c)` 先 RED —— 把 `on` 键钉成线上字节**

`platform.rs` 现在 `KeepAliveArgs` 是 `#[cfg(target_os = "android")]` 的（`:43-46`），所以桌面上这个结构体**不存在**、测试写不出来。先把它改成不分平台的形状（属性从 `#[cfg(...)]` 换成 `#[cfg_attr(not(...), allow(dead_code))]`——桌面上它只是没人用，不是不该存在）：

```rust
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Serialize)]
struct KeepAliveArgs {
    on: bool,
}
```

`use serde::Serialize;` **今天已经不带 cfg**（`platform.rs:12`，本轮复量：文件顶部唯一带 cfg 的是 `:13-14` 那条 `use tauri::Manager;`）——所以这一格什么都不用改，只要别把它「顺手」加上 cfg：结构体一旦不分平台，`Serialize` 就必须跟着不分平台，否则桌面编译缺 trait。`tauri::Manager` 那条保持带 cfg（它只在 android 那两只函数里用）。

然后写测试（RED 的读数：现在跑的是绿，因为键名今天就叫 `on`——**这条测试不是要抓今天的错，是抓「改天改名就静默降级」那一格**，所以它的 RED 用「把字段临时改成 `on2` 看它红不红」验一次，改回来再交）：

```rust
    /// §7.3(c)：`Invoke.parseArgs` 用的 Jackson 关掉了未知键报错
    /// （`tauri-2.12.3/.../plugin/PluginManager.kt:53-54` 的 `.disable(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES)`），
    /// 所以 Rust 侧一改键名，Kotlin 的 `var on: Boolean = false` 就**静默**停在 false——服务被关掉，两边都不报错。
    /// 唯一的防线是把线上字节钉死：这一条断言的是**序列化结果**，不是结构体形状。
    #[test]
    fn keep_alive_args_wire_key_is_exactly_on() {
        assert_eq!(
            serde_json::to_vec(&KeepAliveArgs { on: true }).unwrap(),
            br#"{"on":true}"#,
            "on 这个键名是 Rust↔Kotlin 的唯一接头，改名必须同时改 Kotlin 并让这条测试红"
        );
        assert_eq!(
            serde_json::to_vec(&KeepAliveArgs { on: false }).unwrap(),
            br#"{"on":false}"#
        );
    }
```

跑一次「临时改名」的取证：

```bash
cd /Users/alleyfrost/projects/apps/os-chat
sed -i '' 's/^    on: bool,$/    on_changed_probe: bool,/' crates/app/src/platform.rs
cargo test -p app --lib platform::tests 2>&1 | tail -14   # 预期编译错（struct 字段名与测试里的字面量不符）——那就是 RED
sed -i '' 's/^    on_changed_probe: bool,$/    on: bool,/' crates/app/src/platform.rs
grep -c 'on_changed_probe' crates/app/src/platform.rs     # 必须 0
```

（**不许**把改坏的中间态 commit。**还原用反向 `sed`，不用 `git checkout --`**——那一发会把 Step 1 刚写进去、还没 commit 的 `cfg_attr` 与测试一起冲掉，本档实测踩过：还原后必须复量 `cargo test -p app --lib` 仍是 GREEN 的 72 条。锚点用 `^    on: bool,$` 整行匹配：`platform.rs` 里这一形只出现一次（`:46`），`set_keep_alive` 的形参是 `on: bool)`，不会被误伤。）

- [ ] **Step 2: `(c)` GREEN**

```bash
cargo test -p app --lib 2>&1 | tail -10
```

Expected: 全绿、0 warning；相对 Task 0 基线**净增 1**（`keep_alive_args_wire_key_is_exactly_on`）。

- [ ] **Step 3: `(b)` —— run 闭包里加回前台那一发**

`lib.rs:197` 那一行之后、`if let tauri::RunEvent::Exit = event {`（`:198`）**之前**插入整块：

```rust
        // §7.3(b)：set_keep_alive 的三个调用点（装配轮 supervisor.rs:147、退圈 commands.rs:471、
        // 退出 RunEvent::Exit）没有一个是「回到前台」。系统把服务停掉之后（低内存、用户在通知里划掉、
        // 厂商的后台管控），只有用户重新打开 app 这一刻才有第二次机会——缺这一格，常驻通知与数据面的
        // 前台优先级就永久缺席，而界面上没有任何一格会红。
        // 用 WindowEvent::Resumed 而不是 RunEvent::Resumed：后者由 StartCause::Poll 驱动，
        // 事件循环每轮空转都发一次，那是轮询不是回前台（本档红线）。
        // 整块必须 cfg：WindowEvent::Resumed 是 #[cfg(mobile)] 的变体，桌面没有这一支。
        #[cfg(target_os = "android")]
        if let tauri::RunEvent::WindowEvent {
            event: tauri::WindowEvent::Resumed,
            ..
        } = event
        {
            // setup 没跑完（槽空）就没有状态可判，跳过这一发——它是防御，不是竞态出口。
            let slot = slot_for_run.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(state) = (*slot).clone() {
                drop(slot);
                crate::platform::set_keep_alive(
                    handle,
                    crate::platform::keep_alive_desired(state.has_hub(), &state.error()),
                );
            }
        }
```

三点都是踩过坑的形状，逐条钉住：
1. **`slot_for_run` 已经在闭包里**（`:87` 克隆、`:210` 的 Exit 分支用它）——不要新造句柄、不要改成 `handle.state::<AppState>()` 二次查表（`lib.rs:79-81` 那段可见性纪律原话）。
2. **`drop(slot)` 必须在 `set_keep_alive` 之前**：那只函数内部 `tauri::async_runtime::spawn`，不阻塞，但持锁跨一次 IPC 投递是没必要的暴露面。
3. **`handle` 直接传**，不写 `&handle`（闭包参数已经是 `&AppHandle`；`:202` 那句写 `&handle` 是 deref  coercion 侥幸过，本档新代码不留这个歧义形状——既有那一行**不改**，改了会让 Exit 分支的 diff 与这一格混在一起）。

- [ ] **Step 4: 双平台编译门**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
cargo test -p app --lib 2>&1 | tail -8
cargo check -p app --lib --target aarch64-linux-android 2>&1 | tail -8
```

Expected: 桌面全绿 0 warning；android `Finished`（读数约 5.4s，地基读数 2）。**android 那一发才是这段 cfg 代码真被编译过一次**——桌面跑不到，不许只看桌面就交。

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/lib.rs crates/app/src/platform.rs
git commit -m "fix(m3c): §7.3(b)(c) 落码——WindowEvent::Resumed 重发 set_keep_alive(desired)、on 键钉成线上字节"
```

---

### Task 11: release 侧配置 —— 按注解的 keep 规则 + `signingConfigs` + 仓外 keystore 与指纹 fixture

**Files:**
- Modify: `crates/app/gen/android/app/proguard-rules.pro`（现在通篇是 AGP 模板注释、**零条规则**（`grep -c '^-keep\|^-ignore\|^-optim'` = 0）；实测该文件 20 个换行 + 末尾一行**无换行**的注释，追加前先补换行）
- Modify: `crates/app/gen/android/app/build.gradle.kts`（`tauriProperties` 那块（`:10-15`）之后加 properties 读取块、`buildTypes` 里 release 那块（`:41-51`）加 `signingConfig`、`android { … }` 里 `buildTypes`（`:28`）**之前**加 `signingConfigs`）
- Modify: `crates/app/gen/android/app/.gitignore`（**实测六条**且末尾无换行：`/src/main/**/generated`、`/src/main/jniLibs/**/*.so`、`/src/main/assets/tauri.conf.json`、`/tauri.build.gradle.kts`、`/proguard-tauri.pro`、`/tauri.properties` ⇒ 这一发加完是**第七条**）
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt`（Step 1b 的类级 `@Keep`——**只加注解，import 已在 `:20`**）
- Modify: `crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt`（import + 类级 `@Keep` 两条都要，这个文件今天 `Keep` 出现 0 次）
- Create（**仓外**，不入 git）：`/Users/alleyfrost/oschat-release.keystore`、`~/.zshenv` 里新增的两条 export
- Create（git-ignored）：`crates/app/gen/android/app/keystore.properties`
- Create（入仓）：`scripts/m3/release-signer-fixture.txt`

**Interfaces:**
- Consumes: 无代码接口。
- Produces: Task 13 的 release 门要读的四样东西——`keystore.properties` 的存在性、`outputs/apk/universal/release/` 这一格产物、`scripts/m3/release-signer-fixture.txt` 里那一行小写十六进制指纹、以及 release 的 merged manifest 目录名（`merged_manifest/universalRelease`，Task 13 显式钉它）。

**红线（本任务的每一步都在它下面）**：keystore 本体、`keystore.properties`、任何口令——**不入仓、不入 argv、不入日志与截图**。文件里只允许 `env:VARNAME` 形态的取值；口令本体只经 heredoc 的 stdin 进 `~/.zshenv`，绝不出现在任何命令行参数上。唯一入仓的是**证书指纹**（公开信息）。

- [ ] **Step 1: `proguard-rules.pro` —— 按注解保，不按类名枚举**

追加 spec §6.4 那块修法。**注意 `proguard-rules.pro` 当前末尾没有换行**（实测：最后一行是 `#-renamesourcefileattribute SourceFile`，20 个换行、该行无尾换行），所以第一发 `cat >>` 前要先补一个空行，否则新内容会粘在那行注释尾巴上。

两条既有事实，省掉本步的两项疑似前置工作（实测过，不是推测）：
- **不需要动 gradle 把规则接上**：`build.gradle.kts` 的 release 块今天就是 `proguardFiles(*fileTree(".") { include("**/*.pro") exclude("build/**") }.files.toTypedArray())`——`app/` 目录下任何 `.pro` 都自动进列表，`proguard-rules.pro` 与生成物 `proguard-tauri.pro` 都在内。
- **R8 确实在跑**：release 块里的 `optimization { enable = true }`（`:42-44`，AGP 9.3.1 的新 DSL，取代旧的 `isMinifyEnabled`）就是混淆开关；debug 块显式 `isMinifyEnabled = false`。所以这四条规则只在 release 起作用，改它不影响 debug 那条路。

要追加的内容（四条；第四条与前三条**不是前提关系**，是「收缩期怎么匹配」与「运行时能不能读到注解」两回事）：

```pro
# M3c（spec §6.4）：Rust→Kotlin 的插件派发面全靠反射按名字找——
# PluginHandle.kt:38 用 getAnnotation(TauriPlugin::class)、:163-173 用 isAnnotationPresent(Command::class) 逐个方法筛
# （PluginManager.kt 自己零次注解读取），Invoke.parseArgs 则用 Jackson 按 @InvokeArg 载荷类的字段名绑
# （KeepAliveArgs.on、NotifyArgs.title/body、SaveToMediaArgs.src/name）。
# R8 一旦改名或裁掉，编译不报错、门不报错，症状是前台服务与通知在 release 装机上静默失效。
# 所以按注解保，不枚举类名——枚举会在加第三个插件那天漏掉一条。
#
# 注解在 keep 规则里**写在哪一位**决定它筛什么：写在 `class` 之前筛**类注解**，写在成员类型之前筛**成员注解**。
# 放错位的规则不报错，只是静默匹配空集——本档第一版就错了两位：@InvokeArg 只能挂类（InvokeArg.kt:8 的
# @Target(AnnotationTarget.CLASS)）却被写在成员位，@Command 挂在方法上（PluginMethod.kt:8 声明的
# annotation class Command 无 @Target）却被写在 class 位。2026-10-16 用 SDK 自带的 r8.jar 喂 app+tauri 两份真实
# class 输入复量：错位的两条各自报 `Proguard configuration rule does not match anything`，下面这三条一条都不报。
#
# 框架自己带了一份规则（tauri-2.12.3/mobile/android/consumer-rules.pro:19-25 保 @TauriPlugin 类的 @Command 方法、
# :27-29 保 @InvokeArg 类的全部成员，经同目录 build.gradle.kts:16 的 consumerProguardFiles 挂上）。它是否真的进到
# app 这一侧的 R8 配置**今天没有读数**：:tauri-android 是 tauri.settings.gradle 里的**源码 project 依赖**，
# AGP 对源码依赖是否传播 consumer 规则未验。下面这几条不押在那份文件上——它在仓外的 cargo registry 里，
# 版本一动就变，而这一格要的是自己看得见、且 R8 亲口说匹配得上的保证。
#
# 1) 插件类本身 + 它的全部成员（本档两个插件的 @Command 方法名由这一条保住）。
-keep @app.tauri.annotation.TauriPlugin class * { *; }
# 2) @InvokeArg 的载荷类 + 全部成员。载荷类由 Jackson 反射实例化，没有静态可达的 new，所以用 -keep
#    连类本身一起保住；-keepclassmembers 只在类已被别处保住时才起作用，对它们是空转。
-keep @app.tauri.annotation.InvokeArg class * { *; }
# 3) 这一条**承重**，不是冗余：规则 1 只覆盖带 @TauriPlugin 的类，而框架基类 app.tauri.plugin.Plugin
#    （Plugin.kt:45，没有 @TauriPlugin）自己挂了 4 个 @Command——registerListener/removeListener/
#    checkPermissions/requestPermissions（:233/:247/:267/:292），同样走反射派发。同一次 A/B 读数：
#    去掉本条 mapping 出 `app.tauri.plugin.Plugin -> app.tauri.plugin.e`，留着出 `-> app.tauri.plugin.Plugin`。
#    形状抄 androidx 随包带的那份（annotation-jvm-1.9.1 的 META-INF/proguard/androidx-annotations.pro:4-6）。
-keepclasseswithmembers class * { @app.tauri.annotation.Command <methods>; }
# 4) 上面三条管**收缩期怎么匹配**，这一条管**运行时反射能不能在 dex 里读到注解**，两回事：
#    缺了它前三条在收缩期照样生效，装机后 PluginHandle 的 getAnnotation/isAnnotationPresent 却扫到空集。
#    AGP 9.3.1 的默认配置里是否已经带同名规则，今天同样没有读数（release 还没构建过），按双保险留着——
#    Task 13 首次 release 构建时和上面那段一起取证：读 mapping/universalRelease/configuration.txt。
-keepattributes *Annotation*
```

**这一格是本档评审轮改过的计划缺陷（Task 11 首轮照计划抄了死规则），而且第一版修法自己又错了两处**：
计划第一版的 `-keepclassmembers class * { @InvokeArg *; }`（成员位筛类注解）与 `-keepclassmembers @Command class * { *; }`（class 位筛方法注解）
**两条都匹配空集**——依据不只是 `@Target` 读数，SDK 自带的 `r8.jar` 就能当场判（见下面那发探针）。评审抛回源码后控制器改成了上面这四条，
但注释里跟着写了两句新的假话，第二轮评审才发现：
- **「规则 3 今天是冗余的」——假**。规则 1 只覆盖 `@TauriPlugin` 类，而框架基类 `app.tauri.plugin.Plugin`（`Plugin.kt:45`，无 `@TauriPlugin`）
  带 4 个 `@Command` 方法，`consumer-rules.pro:19-25` 那条同样只筛 `@TauriPlugin`，所以它今天**只由规则 3 保着**。A/B：去掉规则 3 → `Plugin -> app.tauri.plugin.e`。
- **「载荷类当时没有任何规则保」——也不成立**。框架自带的 `consumer-rules.pro:27-29` 就是 `-keep @InvokeArg public class * { *; }`。
  但 `:tauri-android` 是**源码 project 依赖**，AGP 是否把它的 consumer 规则喂进 app 的 R8 配置**没有读数**——所以正确说法不是「没人保」，
  而是「保不保押在一份仓外、随版本漂移的文件上」，本档的规则把这一格改成自己看得见、且 R8 亲口说匹配得上的。

**探针（2026-10-16 实测，本档第一个能读 `.pro` 的门）**：`~/Library/Android/sdk/cmdline-tools/latest/lib/r8.jar`（R8 8.2.33）在，
`~/.gradle/caches` 里反而没有独立的 r8 jar。喂真实 class 输入才有意义——只喂配置、不给输入时**每条**规则都会报 `does not match anything`，
那读数是空的、不能当判据：

```bash
CP=$HOME/Library/Android/sdk/cmdline-tools/latest/lib/r8.jar
LIB=$HOME/Library/Android/sdk/platforms/android-37.0/android.jar
APP=$PWD/crates/app/gen/android/app/build/tmp/kotlin-classes/universalDebug   # 需要先有一次 debug 编译
TAURI=$(echo $HOME/.cargo/registry/src/index.crates.io-*/tauri-2.12.3/mobile/android/build/intermediates/runtime_library_classes_dir/debug/bundleLibRuntimeToDirDebug)
mkdir -p /tmp/r8probe/out
# 目录不能直接当 program input（R8 报 Unsupported source file type），必须先各自 zip：
(cd "$APP" && zip -qr /tmp/r8probe/app.jar .) && (cd "$TAURI" && zip -qr /tmp/r8probe/tauri.jar .)
# 只喂规则行 + `-dontwarn **`：androidx/jackson/kotlin-stdlib 不在 program 里，缺类警告会让编译中止；这条不影响匹配读数。
sed 's/#.*//' crates/app/gen/android/app/proguard-rules.pro | grep -v '^[[:space:]]*$' > /tmp/r8probe/probe.pro
printf '%s\n' '-dontwarn **' >> /tmp/r8probe/probe.pro
java -cp "$CP" com.android.tools.r8.R8 --output /tmp/r8probe/out --lib "$LIB" \
  --pg-conf /tmp/r8probe/probe.pro /tmp/r8probe/app.jar /tmp/r8probe/tauri.jar 2>&1 \
  | grep -E 'does not match anything|^Error'
```

要读 A/B（规则 3 到底承不承重）就再加一发带 `--pg-map-output` 的对照，两份配置只差那一行：

```bash
printf '%s\n' '-keep @app.tauri.annotation.TauriPlugin class * { *; }' \
  '-keep @app.tauri.annotation.InvokeArg class * { *; }' \
  '-keepattributes *Annotation*' '-dontwarn **' > /tmp/r8probe/no3.pro
mkdir -p /tmp/r8probe/out_n3
java -cp "$CP" com.android.tools.r8.R8 --classfile --output /tmp/r8probe/out_n3 --lib "$LIB" \
  --pg-conf /tmp/r8probe/no3.pro --pg-map-output /tmp/r8probe/map_no3.txt \
  /tmp/r8probe/app.jar /tmp/r8probe/tauri.jar >/dev/null 2>&1
grep -n '^app\.tauri\.plugin\.Plugin ->' /tmp/r8probe/map_no3.txt
```

注意 `--classfile` 与 `--min-api` **不能同时给**（R8 直接报 `does not support --min-api when compiling to class files`），
且 `--output` 必须是**已存在的目录**（否则 `Invalid output`）——这两发都是今天踩出来的读数，不是推测。

Expected（今天实测的读数）：当前四条 **零行 `does not match anything`、零 `Error`**；把规则 2/3 换回计划第一版的错位写法 →
**恰好两条**报错（`-keepclassmembers @app.tauri.annotation.Command class *` 与 `-keepclassmembers class * { @…InvokeArg *; }`）。
判据口径写清楚：这发探针证的是**语法有效 + 这四条在 debug 变体的 class 集合上确实匹配得上**，
它**不**证 release 的最终配置合并（AGP 的 `default_proguard_files`、consumer 规则传播、完整 classpath 都不在里面）——那一格仍归 Task 13。
登记给 **Task 13** 的两格取证因此变成三条：`mapping/universalRelease/configuration.txt` 里 (a) AGP 默认配置带不带 `*Annotation*`、
(b) tauri 的 `consumer-rules.pro` 有没有出现在合并列表里；`mapping.txt` 里 (c) `KeepAliveArgs.on` 与 `app.tauri.plugin.Plugin` 必须不出现改名。

- [ ] **Step 1b: 类上的 `@Keep` —— 把 M3b spec `:207` 那句超前于实现的话落实**

**这一格的现场读数（2026-10-16 预检复量，spec §6.4 末段那句「`PlatformPlugin.kt` 全文无 `Keep` 注解」已经过期——那是本档 Task 2 之前的状态）**：
- `PlatformPlugin.kt`：`import androidx.annotation.Keep` 已在 `:20`，`@Keep` 已在 `:37`——但它挂的是 `SaveToMediaArgs`（`@InvokeArg` 载荷类），**不是插件类**。插件类在 `:54-55`，今天只有 `@TauriPlugin`。⇒ **这一发只加类上那一行注解，import 决不能再加一遍**（Kotlin 允许重复 import 不报错，但那是一条没人会感谢的 diff）。
- `SharePlugin.kt`：`Keep` 全文出现 **0 次**，import 与注解两条都要补。
- `androidx.annotation` 在位可用**不是待验项**：`PlatformPlugin.kt:37` 那个 `@Keep` 今天就在这个 source set 里编译通过（Task 2 起每次 `:app:compileUniversalDebugKotlin` 绿都算一次读数）。所以「编不过就显式加 `androidx.annotation:annotation:1.8.2`」那条退路**今天不需要**——真红了再来加，别预先加依赖（spec §2 零新增依赖）。

两个插件类各补一条类级注解：

```kotlin
// 仅 SharePlugin.kt 需要这一行；PlatformPlugin.kt:20 已经有了，别重复加。
// 位置（实测的 ASCII 序，与 PlatformPlugin.kt 一致：`android.webkit.WebView`:19 → `androidx.annotation.Keep`:20 → `app.tauri.annotation.Command`:23）：
// 落在 SharePlugin.kt 的 `import android.webkit.WebView`（:14）之后、`import app.tauri.annotation.Command`（:15）之前。
import androidx.annotation.Keep
```

```kotlin
@Keep            // M3b spec :207 承诺的那一条，本档落实；spec §6.4 的三条按注解 keep 是主力，这一条是双保险
@TauriPlugin
class PlatformPlugin(private val activity: Activity) : Plugin(activity) {
```

```kotlin
@Keep
@TauriPlugin
class SharePlugin(private val activity: Activity) : Plugin(activity) {
```

`@InvokeArg` 的四个载荷类（`KeepAliveArgs`、`NotifyArgs`、`SaveToMediaArgs`）**不加** `@Keep`：它们的字段由 Step 1 第三条 `-keepclassmembers class * { @app.tauri.annotation.InvokeArg *; }` 按注解保，比类级 `@Keep` 更准——`@Keep` 只保类与它的成员名，不承诺 Jackson 要读的字段在 R8 裁字段时留下。这一点在提交信息里说明，别让人以为漏了。

- [ ] **Step 2: 生成仓外 keystore（一次性；已存在就**绝不**重新生成）**

先验它在不在——重跑这一发会换掉指纹，老装机全断（spec §9 风险表第 4 行）：

```bash
test -e /Users/alleyfrost/oschat-release.keystore \
  && { echo "keystore 已存在，本步整块跳过（重新生成 = 换指纹 = 老装机升不了级）"; } \
  || {
    umask 077
    export OSCHAT_KEYSTORE_PW=$(/usr/bin/openssl rand -hex 16)
    keytool -genkeypair -v \
      -keystore /Users/alleyfrost/oschat-release.keystore -storetype PKCS12 \
      -alias oschat-release -keyalg RSA -keysize 2048 -sigalg SHA256withRSA -validity 3650 \
      -storepass:env OSCHAT_KEYSTORE_PW -keypass:env OSCHAT_KEYSTORE_PW \
      -dname "CN=oschat, OU=apps, O=oschat, C=CN"
    echo "生成完毕。口令此刻只在环境变量与下面 Step 3 写进 ~/.zshenv 的那两行里。"
  }
```

（`-storepass:env` / `-keypass:env` 是 keytool 自带的「从环境变量读」形态——**不许**写 `-storepass "$OSCHAT_KEYSTORE_PW"`，那是把口令放进 argv，`ps` 与 shell 历史都看得见。）

**这一发的形式已在预检实测**（2026-10-16，本机 `openjdk 17.0.20.1` Homebrew）：在 `/tmp` 造一发一次性 PKCS12 探针 keystore，`-storepass:env` / `-keypass:env` 两个参数都成立、`keytool -list -v` 用同一形态能解开、探针已删。`/usr/bin/openssl` 在位（LibreSSL 3.3.6，`rand -hex 16` 可用）。`/Users/alleyfrost/oschat-release.keystore` **今天不存在** ⇒ 这一发是首建，`test -e` 那道守卫会走 `||` 那一支。

把口令与路径落到 `~/.zshenv`（门与脚本都 source 它，`android_apk.sh:25` 就是这条通道），值经 stdin 进去、不进 argv：

```bash
cat >> "$HOME/.zshenv" <<EOF
# M3c release 签名（口令只在本机 shell 环境里；不入仓、不入 argv、门里 set +x 那一段不外打）
export OSCHAT_KEYSTORE_FILE=/Users/alleyfrost/oschat-release.keystore
export OSCHAT_KEYSTORE_PW=$OSCHAT_KEYSTORE_PW
EOF
chmod 600 "$HOME/.zshenv"
. "$HOME/.zshenv" && test -n "$OSCHAT_KEYSTORE_PW" && echo "env ok"
```

- [ ] **Step 3: `keystore.properties`（git-ignored）与 `.gitignore` 那一行**

先加 ignore。**现场读数（预检复量，计划原文的「四条」是旧的）**：`app/.gitignore` 今天是**六条**（`/src/main/**/generated`、`/src/main/jniLibs/**/*.so`、`/src/main/assets/tauri.conf.json`、`/tauri.build.gradle.kts`、`/proguard-tauri.pro`、`/tauri.properties`）且末尾**没有换行**，所以 `printf` 要先补一个换行——加完这一发是**第七条**（`app/.gitignore:7`）。

还有一格必须先说明，否则 Step 3 的验收会被读成「没生效」：**`keystore.properties` 今天已经被 ignore 了**——命中在上一层的 `crates/app/gen/android/.gitignore:17:keystore.properties`（AGP/tauri 模板自带，随 `49540a0` 入仓）。这一发往 `app/.gitignore` 加 `/keystore.properties` 是**把保证收到文件自己所在的这一层**（git 的跨目录优先级规则：更深层的 .gitignore 赢——2026-10-16 在 /tmp 的一次性仓库里实测过：加之前 `check-ignore -v` 报浅层那条，加之后报深层那条）。验收读数以「深层那条赢」为准，不是「从不被忽略变成被忽略」。

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android/app
printf '\n/keystore.properties\n' >> .gitignore
```

再写文件——四格，取值一律 `env:` 形态（文件里没有一句口令）：

```bash
cat > keystore.properties <<'EOF'
# M3c release 签名配置。本体不入库（app/.gitignore 第七条；上一层 android/.gitignore:17 也忽略它），
# 取值一律写成 env:VARNAME，gradle 侧解析成环境变量读取——所以这个文件即便被截图、被贴进 issue 也不含任何秘密。
storeFile=env:OSCHAT_KEYSTORE_FILE
storePassword=env:OSCHAT_KEYSTORE_PW
keyAlias=oschat-release
keyPassword=env:OSCHAT_KEYSTORE_PW
EOF
cd /Users/alleyfrost/projects/apps/os-chat
git check-ignore -v crates/app/gen/android/app/keystore.properties
```

Expected: `crates/app/gen/android/app/.gitignore:7:/keystore.properties`——**这条是 Step 3 的验收**，不是 gradle。若报的还是 `android/.gitignore:17`，说明 `printf` 那发没落地（多半是尾换行没补，新内容粘在了 `/tauri.properties` 那行尾巴上）——`grep -n '' app/.gitignore` 复量一次再重做。

- [ ] **Step 4: `build.gradle.kts` 的读取块与 `signingConfigs`**

读取块照抄同文件 `:10-15` 那块 `tauriProperties` 的形状。选它的理由是**今天的读数**，不是「理论上更干净」：`org.gradle.configuration-cache=true`（`android/gradle.properties:10`）开着，而这块 `file("tauri.properties").inputStream()` 的配置期读法今天与本档每一次 gradle 门一起绿——预检刚跑过一次 `./gradlew :app:signingReport`，`BUILD SUCCESSFUL` + `Configuration cache entry stored.`。所以不引入 `providers.fileContents` 那套新形状去换一个没人验过的写法。

两条省事的现场事实：
- **`Properties` 不用再 import**：`build.gradle.kts:1` 已有 `import java.util.Properties`（`tauriProperties` 那块用的就是它）。
- **`android {}` 的位置**：`signingConfigs` 要插在 `buildTypes`（`:28`）**之前**，也就是 `defaultConfig { … }` 的收尾 `}` 与 `buildTypes {` 之间。

紧跟 `tauriProperties` 之后加：

```kotlin
// M3c（spec §2.3）：release 签名配置。文件不在仓里也不该在（app/.gitignore 第七条）。
// 缺失时**不抛异常**——抛了就把 debug 那条路一起堵死（gradle 配置期任何一抛，所有变体一起红）。
// 只打一条 error：release 门会在跑之前单独钉「文件必须存在」，红话由那道门给人话。
val releaseKeystore = Properties().apply {
    val propFile = file("keystore.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// 取值允许 env:VARNAME 形态（口令不进文件、不进 argv 的唯一办法）。providers 是 configuration-cache
// 认可的环境变量读法；直接 System.getenv 留作 Step 5 报 problem 时的退路（同文件 :10-15 那格同理）。
fun ksValue(key: String): String? {
    val raw = releaseKeystore.getProperty(key) ?: return null
    if (!raw.startsWith("env:")) return raw
    return providers.environmentVariable(raw.removePrefix("env:")).orNull
}

val ksReady = ksValue("storeFile")?.isNotBlank() == true
```

`android { … }` 块里，`buildTypes` **之前**插入 `signingConfigs`：

```kotlin
    signingConfigs {
        if (ksReady) {
            create("release") {
                // 配置期求值：signingConfig 的字段就是配置期的值，不是 Provider。
                storeFile = file(ksValue("storeFile")!!)
                storePassword = ksValue("storePassword")
                keyAlias = ksValue("keyAlias")
                keyPassword = ksValue("keyPassword")
            }
        } else {
            logger.error(
                "release 签名配置缺失：keystore.properties 不存在或 OSCHAT_KEYSTORE_FILE/OSCHAT_KEYSTORE_PW 为空。" +
                    "debug 产物不受影响；scripts/m3/android_apk_release.sh 会在自己那一步红。"
            )
        }
    }
```

release 块（`:41-51`）里，`optimization { … }` 之后、`proguardFiles(…)` 之前加一行（**带 if**：没有 config 就别引用不存在的名字）：

```kotlin
            if (ksReady) signingConfig = signingConfigs.getByName("release")
```

- [ ] **Step 5: 便宜的配置期读数（不碰 cargo）**

```bash
cd /Users/alleyfrost/projects/apps/os-chat/crates/app/gen/android
. "$HOME/.zshenv"          # 读的是 env:OSCHAT_KEYSTORE_*，这两条不在就等于没做 Step 2/3
./gradlew :app:signingReport 2>&1 | grep -A3 -E '^Variant: universal(Debug|Release)$'
```

（**不要用 `tail -24` 读这一发**：预检实测 `signingReport` 把 `universalRelease` 排在中间、后面还跟着四个 `*DebugAndroidTest` 段，`tail` 会把要看的那一段截掉。上面这条 `grep -A3` 是预检在**未改动的 build.gradle.kts** 上跑过的形状，读数为 `universalDebug / Config: debug` 与 `universalRelease / Config: none`。）

Expected（三格都是预检在本机量过的形状，改完之后只有 `universalRelease` 那两行会变）：
- `universalRelease | Config: release`、`Store: /Users/alleyfrost/oschat-release.keystore`、`Alias: oschat-release`
- `universalDebug | Config: debug` —— 注意是 **debug 不是 none**：基线读数（2026-10-16，未改 build.gradle.kts 之前）就是 `universalDebug -> debug`（挂 `~/.android/debug.keystore` / `AndroidDebugKey`）、`universalRelease -> none`。本档不动 debug 那一格，所以它前后必须**逐字相同**。
- gradle 输出的 `BUILD SUCCESSFUL` 且没有 configuration-cache problem 指向 `file("keystore.properties")`。
若 gradle 报 configuration-cache problem 并指向 `file("keystore.properties")` 那一格 → 记下报错原文，把整段换成 `providers.fileContents(layout.projectDirectory.file("keystore.properties")).asText` 的形态再复量一次，**读数与改动一起写进 ledger**（不许「先关掉 configuration-cache」，那是把仓库的构建纪律改了）。

- [ ] **Step 6: 指纹 fixture（唯一入仓的那一格）**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
keytool -list -v \
  -keystore /Users/alleyfrost/oschat-release.keystore -storetype PKCS12 \
  -alias oschat-release -storepass:env OSCHAT_KEYSTORE_PW \
  | sed -nE 's/^[[:space:]]*SHA256:[[:space:]]*//p' | tr -d ':' | tr 'A-Z' 'a-z' \
  > scripts/m3/release-signer-fixture.txt
cat scripts/m3/release-signer-fixture.txt
```

Expected: 一行 64 个小写十六进制字符（`wc -c` = 65，多的那一发是行尾换行）。

**这条管线预检已实测**（2026-10-16，`/tmp` 的一次性探针 keystore，跑完即删）：本机 keytool 输出是**中文本地化**的，但指纹那两行的前缀保持英文——`证书指纹:` 之后是 TAB + `SHA1: …` / `SHA256: …`。所以 `sed -nE 's/^[[:space:]]*SHA256:[[:space:]]*//p'` 抓得到；`^[[:space:]]*` 覆盖的正是那个 TAB。
两个「会不会误抓」的读数，一并钉住：
- 同段里 `签名算法名称: SHA256withRSA` **不会**被抓住——模式要的是 `SHA256:` 这个紧接冒号的形状，`SHA256withRSA` 后面没有冒号。
- `SHA1:` 行也不会——模式锚定在行首（允许前导空白），`SHA1` 不等于 `SHA256`。

**口径**：fixture 取的是 `keytool` 那侧的 `SHA256:` 行，release 门（Task 13）比的是 `apksigner verify --print-certs` 那侧的 `certificate SHA-256 digest:` 行——**两份工具对同一张证书给同一串字节**这一点今天没有读数，所以 Task 13 那扇 release 门的 ④ 段第一发就是把这两行并排打出来核对（`指纹并排：apksigner=… fixture=…` 那一行）；不一致就以 apksigner 的形态重写 fixture，并把这个差别写进 m3-acceptance（不留在计划正文里当断言）。

- [ ] **Step 7: 卫生复量 + Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git status --porcelain -uall
```

Expected: 未跟踪/改动里**只有** `app/.gitignore`、`app/build.gradle.kts`、`app/proguard-rules.pro`、`app/src/main/java/com/oschat/app/{PlatformPlugin,SharePlugin}.kt`、`scripts/m3/release-signer-fixture.txt` 这五组——**没有** `keystore.properties`、没有 `oschat-release.keystore`。看见任何一条含 keystore 字样的文件进 staging 就停下重做 Step 3。
（唯一的例外是仓库根那条既有的 `?? .DS_Store`——它从 M3a 起就故意不跟踪，本任务既不动它也不 `git add` 它，别把它读成卫生门红。）

```bash
git add crates/app/gen/android/app/.gitignore crates/app/gen/android/app/build.gradle.kts \
        crates/app/gen/android/app/proguard-rules.pro \
        crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt \
        crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
        scripts/m3/release-signer-fixture.txt
git commit -m "build(m3c): release 签名与 R8 反射面配置——按注解的四条 keep、env: 形态的 keystore.properties、入仓只有指纹"
```

---

### Task 12: 门的判据抽成一份 node 脚本 —— spec §5 那条新断言 + §7.3(e) 总量格 + §7.3(f) 两处括注

**Files:**
- Create: `scripts/m3/manifest_checks.mjs`
- Modify: `scripts/m3/android_apk.sh`（`:103-155` 那两大块注释+判据换成一次 node 调用；`:10` 与 `:188` 两处「U48–U55」括注）

**Interfaces:**
- Consumes: 一个 merged manifest 路径（debug 侧由 `MM=` 那行给出——**计划写下时它在 `:109`，Task 12 落码后实测在 `:110`，node 调用在 `:115`，PASS 行在 `:148`**；本档所有行号默认是写下时的现场，改动后以实测为准。release 侧 Task 13 自己钉 `merged_manifest/universalRelease` 那一份）。
- Produces: `node scripts/m3/manifest_checks.mjs <MM>`——任一判据不成立即 stderr 一句人话 + exit 1；**三条判据全过才一次性打 stdout**，失败那发 stdout 必须 0 字节（边判边打会把红读成绿，见 Step 2 末的门级复现）。绿 stdout 是五条读数：权限集 / service 声明 / `<service>` 元素总量 / share filter / intent-filter 总量。**Task 13 的 release 门调的就是这一个脚本、同一套判据**（spec §6.2 第 4 条：两处各写一遍必然漂，这就是 §7.3(e) 那格活到今天的成因）。

- [ ] **Step 1: 写 `scripts/m3/manifest_checks.mjs`（全文）**

```js
// M3c：merged manifest 的三条判据抽成一份，debug 门与 release 门共用同一套。
// 用法：node scripts/m3/manifest_checks.mjs <merged AndroidManifest.xml>
// 口径沿用 M3b 那两条教训：只按**元素整体**匹配（[^>] 能吃换行），不假设属性顺序、
// 不假设 `.KeepAliveService` 的相对形式（合并器可能补全成全限定名）。
// .mjs 后缀 = 不依赖任何 package.json 就是 ESM（scripts/ 下没有 package.json，crates/app/ui 那份不归它管）。
//
// 出话时机是本脚本的判据之一：**三条判据全过才一次性打 stdout**，失败只走 stderr、stdout 保持 0 字节。
// 原因（Task 12 评审实测的回归）：门里那道 `CHK=$(node … || true)` 形状以前能成立，靠的是旧的
// 内联 `node -e` 失败时一个字节都不往 stdout 吐；一旦脚本边判边打，删掉 <service> 那发红会带着
// 前半截读数出去，`test -n "$CHK"` 就把红读成绿、门照 PASS。门现在改成吃 exit code，但这条纪律留着——
// 第二个调用方（release 门）拿到的还是「stdout 非空 ⇔ 三条全绿」这个不变量。
import fs from 'node:fs';

const file = process.argv[2];
if (!file) { console.error('用法：node scripts/m3/manifest_checks.mjs <merged manifest 路径>'); process.exit(2); }
const xml = fs.readFileSync(file, 'utf8');
const fail = (msg) => { console.error(msg); process.exit(1); };
const readings = [];

// ① 权限集。REQUIRED 逐条点名——「白名单只拦多、不拦少」是 M3b F-1 踩过的假绿（删掉 INTERNET 门照绿）。
const REQUIRED = [
  'android.permission.INTERNET',
  'android.permission.FOREGROUND_SERVICE',
  'android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING',
  'android.permission.POST_NOTIFICATIONS',
];
// 合并器从 androidx.core 带进来的这一格不是我们申请的：白名单认它一条，其余多出来的一律红。
const ALLOWED = [...REQUIRED, 'com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'];
const permTags = xml.match(/<uses-permission\b[^>]*>/g) || [];
const perms = [...new Set(
  permTags.map(t => (t.match(/android:name="([^"]+)"/) || [])[1]).filter(Boolean)
)].sort();
for (const p of REQUIRED) {
  if (!perms.includes(p)) fail(`merged manifest 里没有 ${p}——网络面/前台服务/通知起不来（spec §5 那四条申请少了这一条）`);
}
const extra = perms.filter(p => !ALLOWED.includes(p));
if (extra.length) fail(`多出未申请过的权限（spec §4 红线）：${extra.join(', ')}`);
readings.push(`uses-permission 申请集（${perms.length} 条）：\n${perms.join('\n')}`);

// ② <service>：§7.3(e) 那一格。以前只断「同时含那三项的恰好一条」，
// 于是「只带两项、或三项都不带的第二条」落不进 hit，门照绿——补的就是 tags.length 这一句。
// 总量读数在**绿**的那侧也要打：spec §7 的 U67 写的是「门的输出里有 tags.length 断言」，
// 只把总量塞进失败话里，绿的那发就没有可抄的读数，那一格等于没验收。
// 诚实登记一处脆：这一句假定整个合并产物只有一个 <service>。今天成立（merged 实测 1 条），
// 将来某个依赖若合进来第二条 service，这一发会假红——那时改成点名白名单，不许把这一句删掉。
const svcTags = xml.match(/<service\b[^>]*>/g) || [];
const svcHit = svcTags.filter(t => t.includes('KeepAliveService')
  && t.includes('android:exported="false"')
  && t.includes('android:foregroundServiceType="remoteMessaging"'));
if (svcHit.length !== 1) {
  fail(`KeepAliveService 的声明应为恰好一条（含 exported=false + remoteMessaging），实际命中 ${svcHit.length} 条 / <service> 元素共 ${svcTags.length} 条`);
}
if (svcTags.length !== 1) {
  fail(`<service> 元素应恰好一条，实际 ${svcTags.length} 条——多出来那条没被断言就等于没管（§7.3(e)）`);
}
readings.push(`service 声明 = ${svcHit[0].replace(/\s+/g, ' ')}`);
readings.push(`<service> 元素总量断言：共 ${svcTags.length} 条（应为 1）`);

// ③ 分享的 <intent-filter>（spec §5 末）：**新增的面必须有断言**——以前的门对分享声明一条都不数，删掉 filter 也不会红。
// 判据按内容匹配、不按位置/类名：合并器会重排，而 MAIN/LAUNCHER 那条 filter 与这一条在同一个 activity 下。
// SEND 要带尾引号：`android.intent.action.SEND` 是 SEND_MULTIPLE 的前缀，不带引号的那句恒真、等于没判。
// 总量（filters.length）**不判**：合并器会从依赖里带进额外 filter（实测 merged 里 6 条 vs 源码 2 条），
// 判总量会假红；这一格要保的是「分享那条恰好一条」，所以只把总量作为读数打出来供 U67 抄。
const filters = xml.match(/<intent-filter\b[^>]*>[\s\S]*?<\/intent-filter>/g) || [];
const share = filters.filter(f => f.includes('android.intent.action.SEND"')
  && f.includes('android.intent.action.SEND_MULTIPLE"')
  && f.includes('android:mimeType="*/*"'));
if (share.length !== 1) {
  fail(`分享的 <intent-filter> 应为恰好一条（SEND + SEND_MULTIPLE + */*），实际命中 ${share.length} 条 / intent-filter 共 ${filters.length} 条`);
}
readings.push(`share filter = ${share[0].replace(/\s+/g, ' ')}`);
readings.push(`intent-filter 总量读数：共 ${filters.length} 条（不判，见 §7.3(e) 的合并器注）`);

console.log(readings.join('\n'));
```

- [ ] **Step 2: 读数——两份绿的、三发红（本任务的 RED/GREEN 靠变异副本，不靠陈旧产物）**

**先作废我原来那条预期**：计划第一版写着「磁盘上那份 merged manifest 是 Task 6 之前的产物，所以分享断言会红」。
**实测是假的**（2026-10-16 预检）：`merged_manifest/universalDebug/processUniversalDebugMainManifest/AndroidManifest.xml` 的 mtime 是**今天 19:28**，
里面 `android.intent.action.SEND`/`SEND_MULTIPLE`/`<data android:mimeType="*/*" />` 三条俱在（`:54-:60`）——因为 `compileUniversalDebugKotlin` 这类
gradle 编译门就会跑 `processUniversalDebugMainManifest`，merged 那份**跟着源码走**，不需要等 Task 14 的重编。
所以「拿一份陈旧产物当 RED」这条路根本不成立，本任务的 RED 改成**变异副本**：判据要能红，就得亲手把它依赖的那一格拆掉，而且拆法必须实测会命中
（一条不命中的 `sed` 会让实现者以为断言坏了）。

```bash
cd /Users/alleyfrost/projects/apps/os-chat
MM=$(find crates/app/gen/android/app/build/intermediates/merged_manifest/universalDebug -name AndroidManifest.xml | head -1)
node scripts/m3/manifest_checks.mjs crates/app/gen/android/app/src/main/AndroidManifest.xml; echo "① 源码 rc=$?"
node scripts/m3/manifest_checks.mjs "$MM"; echo "② merged rc=$?"
```

Expected（**两条都是 rc=0**，这是判据在真实两份产物上的绿基线）：
- ① 源码：五条读数齐（实测 9 行 / 726 字节：权限 4 行 + `service 声明 =` + `<service> 元素总量断言：共 1 条（应为 1）` + `share filter =` + `intent-filter 总量读数：共 2 条`）。底数 = `uses-permission` **4** 条、`<service>` **1** 条、`<intent-filter>` **2** 条（MAIN/LAUNCHER + Task 6 的分享）。
- ② merged：同样 rc=0，但读数不同——`uses-permission` **5** 条（多出来的是 androidx 的 `com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`，
  白名单认它一条）、`<service>` **1** 条、`<intent-filter>` **6** 条（androidx.profileinstaller 带进 4 条）。实测 10 行 / 796 字节；
  `service 声明 =` 那行读作全限定名 `com.oschat.app.KeepAliveService`，正是脚本头「不假设 `.KeepAliveService` 的相对形式」那句的现场依据。
  **这格就是 `filters.length` 不能当判据的原因**：合并器会带进库的 filter，只有「按内容匹配分享那一条恰好一条」站得住；service 那两条今天恰好都是 1，
  但计划不押它——`svcTags.length` 的断言只在本仓源码今天为 1 这件事上成立，库若带进 service 就会假红，**这是登记给 Task 15 的一条已知脆弱位**。

下面三发都打在 `$MM` 的 `/tmp` 副本上（原件与仓内字节不动），每发都必须 `rc=1`：

```bash
# RED-1（§7.3(e) 那一格）：插一条**三项都不全**的 service（dataSync、无 remoteMessaging、名字也不是 KeepAliveService）
#   ⇒ 旧的命中数判据 hit 仍是 1、照绿；新脚本必须因 svcTags.length!==1 而红。这一发就是「只数命中不数总量」那个洞的实测复现。
sed 's#</application>#<service android:name="com.oschat.app.Dummy" android:exported="false" android:foregroundServiceType="dataSync" />\n    </application>#' "$MM" > /tmp/red1.xml
grep -c '<service' /tmp/red1.xml                    # 预检实测：2（命中数 1 不变）
node scripts/m3/manifest_checks.mjs /tmp/red1.xml; echo "RED-1 rc=$?"
# 期望 stderr：`<service> 元素应恰好一条，实际 2 条——多出来那条没被断言就等于没管（§7.3(e)）`

# RED-2（分享面，M3c 新加的那半截判据）：删掉 SEND_MULTIPLE 那一行
sed '/android.intent.action.SEND_MULTIPLE/d' "$MM" > /tmp/red2.xml
grep -c 'SEND_MULTIPLE' /tmp/red2.xml               # 预检实测：0（sed 确实命中，不是空操作）
node scripts/m3/manifest_checks.mjs /tmp/red2.xml; echo "RED-2 rc=$?"
# 期望 stderr：`分享的 <intent-filter> 应为恰好一条（SEND + SEND_MULTIPLE + */*），实际命中 0 条 / intent-filter 共 6 条`

# RED-3（拦少，M3b F-1 那条教训的形状）：删掉 POST_NOTIFICATIONS 那一行
sed '/android.permission.POST_NOTIFICATIONS/d' "$MM" > /tmp/red3.xml
grep -c 'POST_NOTIFICATIONS' /tmp/red3.xml          # 预检实测：0
node scripts/m3/manifest_checks.mjs /tmp/red3.xml; echo "RED-3 rc=$?"
# 期望 stderr：`merged manifest 里没有 android.permission.POST_NOTIFICATIONS——网络面/前台服务/通知起不来（spec §5 那四条申请少了这一条）`
# 三份副本**先不删**：下面那发门级复量还要用。
```

三发里任何一发**绿**了，就是脚本没写对（或者那条 `sed` 没命中——先看上面的 `grep -c` 复核数，再怀疑判据）。不许把红的期望调低。

**第四发复量打在门上，不打在脚本上**（Task 12 评审轮的 Critical，计划第一版漏了它）：脚本 `rc=1` 不等于门红——
门以前那对 `CHK=$(node … || true)` + `test -n "$CHK"` 判的是「stdout 空不空」，而这个脚本一过①就打印权限读数，
于是②③的红会带着前半截读数出去、被门读成绿。**这是回归**：旧的 `node -e` 失败时吐 0 字节（实测 rc=1 / stdout 0 B），所以 service 那条判据在门里是活的。
评审实测的旧形状读数：RED-1 那族（删 service / 去掉 remoteMessaging）stdout 255 字节、RED-2 族 404 字节 → 门 `rc=0` 一路走到 PASS 行；只有 RED-3（权限，死在第一条 console.log 之前）真的红。

```bash
cd /Users/alleyfrost/projects/apps/os-chat
run_gate() { ( set -euo pipefail
  node scripts/m3/manifest_checks.mjs "$1" || { echo "④ merged manifest 的三条判据没过（上一条 node 的 stderr 就是原因）"; exit 1; }
  echo "GATE WOULD CONTINUE TO PASS LINE" ) ; }
for f in "$MM" /tmp/red1.xml /tmp/red2.xml /tmp/red3.xml; do
  out=$(run_gate "$f" 2>&1); rc=$?            # rc 必须**立刻**存进变量：echo 里先写 $(basename "$f") 会把 $? 洗成 basename 的 0
  echo "门级 $f rc=$rc 末行：$(echo "$out" | tail -1)"
done
rm -f /tmp/red1.xml /tmp/red2.xml /tmp/red3.xml
```

Expected：`$MM`（绿基线）那发 `rc=0` 且末行是 `GATE WOULD CONTINUE TO PASS LINE`；`red1`/`red2`/`red3` 三发**都必须 `rc=1` 且末行是「三条判据没过」那句**，
出现 `GATE WOULD CONTINUE` 就是门在吞红——修门的形状（Step 3），不许改脚本把读数咽回去凑绿。
顺带把脚本那侧的不变量也读一遍：`node scripts/m3/manifest_checks.mjs /tmp/red1.xml >/tmp/o 2>/tmp/e; echo $? $(wc -c </tmp/o)` 必须是 `1 0`。

- [ ] **Step 3: `android_apk.sh` 换判据（`:103-155` 整段替换）**

替换范围**确实包含取份那两行**（`MM=` 在 `:109`、`test -n "$MM"` 在 `:110`）——原计划在这里自相矛盾：一边说「`:103-155` 整段换掉」，
一边在纪律里说「`$MM=` 那两行留在原地不动」。整段换就得把取份**连同它的来历注释一起重写进新段**，下面这份就是重写后的全文（`:103-155` 换成它）：

```bash
# 断言 3（M3c）：权限集 / <service> 恰好一条（含 §7.3(e) 的 tags.length 那一格）/ 分享 <intent-filter> 恰好一条。
# 三条判据搬到 scripts/m3/manifest_checks.mjs 一份里，debug 与 release 两道门共用同一套——
# 以前它们是脚本内联的两段（权限的 bash 逐条 grep + service 的 node -e），同一个判据在两条门上各写一遍一定会漂，
# 而 §7.3(e) 那种「只数命中不数总量」的洞正是这么活到今天的。
# 取份口径一字未动（M3b 登记缺陷 ④ 的两条）：merged_manifest **单数**目录 + variant 显式钉死 universalDebug。
#   钉单数是因为 intermediates/ 下 merged_manifest/ 与 merged_manifests/ 各有一份（2026-10-14 实测两份字节相同、内容差别无证据），
#   两侧不带斜杠会同时命中、head -1 取哪份看运气；步骤③只产 universal 变体，将来出别的 variant 目录就会拿错那份去数。
MM=$(find crates/app/gen/android/app/build/intermediates/merged_manifest/universalDebug -name AndroidManifest.xml | head -1 || true)
test -n "$MM" || { echo "找不到 merged manifest，三条判据无法判"; exit 1; }
# 这一道吃 node 的 **exit code**，不吃「stdout 空不空」：脚本过了①就会把权限读数打到 stdout，
# 拿 `|| true` + `test -n "$CHK"` 的老形状判它，删掉 <service> 那发红也会因 stdout 非空而被读成绿、门一路走到 PASS 行
# （Task 12 评审实测的回归；旧的 `node -e` 失败时吐 0 字节，所以那个形状以前是活的）。
node scripts/m3/manifest_checks.mjs "$MM" || { echo "④ merged manifest 的三条判据没过（上一条 node 的 stderr 就是原因）"; exit 1; }
```

三条纪律：门的**人话形状**还在（红话来自 node 的 stderr、门只补一句「没过」），但判的是 exit code 而不是 stdout 长度——
`⑤` 段 `DEV_HOOK` 那种 `|| true` + `test -n` 只适用于「失败即 0 字节」的 `node -e`，搬到有真实 exit code 的脚本上就是吞红；
`BAD`/`PERMS`/`SVC` 三个变量连同 `for` 循环与两段 node -e 一起消失——**别在脚本里再留第二份权限判据**；
被删掉的 `:131-140` 那段注释里有一句「把末行 PASS 的『U48–U55』括注改成平台面口径」——那是 §7.3(f) 的**第三个**「U48–U55」现场，它随本段一起消失，
所以 Step 4 只剩 `:10` 与 `:188` 两处，别再去找第三处。

- [ ] **Step 4: `(f)` —— 两处「U48–U55」括注换成平台面口径**

`:10` 那行改成：

```bash
# 只当移动面的自动门，不当验收：真机清单 U48–U69 归 docs/superpowers/m3-acceptance.md（两台真机+肉眼）。
```

`:188` 那行改成：

```bash
echo "M3 APK GATE PASS: 五步全绿（真机验收 U48–U69 归 m3-acceptance.md）"
```

（两句的**语义**改动是：读数没错，但「U48–U55」会让人以为这道门没管平台面与分发面。PASS 那句属门的**输出面**，改它同样要复跑这道门才验得——正是 §7.3(f) 与 (e) 一起登记给本次重跑的理由。）

- [ ] **Step 5: 便宜的语法复量（不跑门）**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
bash -n scripts/m3/android_apk.sh && echo "bash 语法 ok"
node --check scripts/m3/manifest_checks.mjs && echo "node 语法 ok"
git diff --stat scripts/m3/
```

Expected: 两条 ok。`bash -n` 只保证脚本能解析，**不保证五步绿**——那句要在 Task 14 真跑门时才算数，本任务不许在计划或 commit 里写「门已绿」。

- [ ] **Step 6: Commit**

```bash
git add scripts/m3/manifest_checks.mjs scripts/m3/android_apk.sh
git commit -m "test(m3c): merged manifest 三条判据抽成 manifest_checks.mjs——补 tags.length 与分享 filter 断言，(e)(f) 同车"
```

---

### Task 13: 工具链预检与包内字节断言各抽成一份 + 新建 `scripts/m3/android_apk_release.sh` + 首次 release 构建

**Files:**
- Create: `scripts/m3/toolchain_check.sh`（从 `android_apk.sh:24-57` **逐字**搬，不改判据）
- Create: `scripts/m3/apk_payload_checks.sh`（从 `android_apk.sh:73-101` **逐字**搬：abi 取份 + JNI + 内嵌 `/index.html`）
- Create: `scripts/m3/android_apk_release.sh`
- Modify: `scripts/m3/android_apk.sh`（`:24-25`、`:27`、`:31-57` 换成一次 `source`；`:73-101` 换成另一次 `source`）

**Interfaces:**
- Consumes: `manifest_checks.mjs`（Task 12）、`scripts/m3/release-signer-fixture.txt` 与 `keystore.properties` 的存在性（Task 11）。
- Consumes(2): `toolchain_check.sh` 与 `apk_payload_checks.sh` 是**被 source** 的两份，本任务把它们交给 debug 门与 release 门共用——
  后者吃调用方钉好的 `$APK`，导出 `$PKG_SO`（解包副本），调用方的指纹/shasum 读数要用它。
- Produces: release APK 的路径与指纹读数、`merged_manifest/universalRelease` 的三条判据读数、R8 到底跑没跑的读数（`mapping.txt` 在场与否）——这四样是 Task 15 回填 spec §6.4 那一格「必须先复量」的事实来源。

- [ ] **Step 1: `scripts/m3/toolchain_check.sh`（逐字搬，只动「谁拥有它」）**

```bash
#!/usr/bin/env bash
# M3c：android_apk.sh 的第①步抽成一份，debug 门与 release 门共用（spec §6.1「同一工具链预检之后」）。
# 被 source，不独立跑：它依赖调用方已经 cd 到仓库根（两条门各自第 22 行就做这件事）。
# 判据、注释、踩坑记录**逐字不动**——搬一次就漂一次，所以这里的改动只有「文件换了」这一件事。
# 导出给调用方的两把：CS（compileSdk，从 gen/android 的 build.gradle.kts 读）、APKSIGNER（build-tools 里在位最高那发）。

step() { echo; echo "== $*"; }

# 门不假设交互 shell：工具链环境变量都写在 ~/.zshenv（bash 兼容 export 语法）。
[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"

step "① 工具链预检"
# `java -version 2>&1 | head -1` 是 SIGPIPE 假红的原型：OpenJDK 打三行，head 读一行就关管道，
# 写侧收 141，pipefail 下整条门死掉且不给任何消息；`| grep -q` 那半截更糟——SIGPIPE 会走进 `||` 分支，
# 把 JDK 版本没问题的人误报成版本不对（M3b 登记缺陷 ③）。改成先取进变量、再用 here-string 喂 head/grep。
JV=$(java -version 2>&1 || true)
head -1 <<<"$JV"
grep -q 'version "17' <<<"$JV" || { echo "JDK 必须 17（brew openjdk@17）"; exit 1; }
: "${ANDROID_HOME:?ANDROID_HOME 未设（~/.zshenv）}"
: "${ANDROID_NDK_HOME:?ANDROID_NDK_HOME 未设（~/.zshenv）}"
test -x "$ANDROID_HOME/platform-tools/adb"
test -d "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
# 没有裸 tauri 可执行文件：cargo install tauri-cli 出的是 cargo-tauri，只能走 `cargo tauri`。
TV=$(cargo tauri --version 2>&1 || true)
grep -qE 'tauri-cli 2\.12' <<<"$TV" \
  || { echo "tauri-cli 必须 ~2.12（与 Cargo.lock tauri 2.12.x 同源——肉眼门定版教训）"; exit 1; }
# here-string 而不是 `cmd | grep -q`：后者首命中即退出会让上游收 SIGPIPE(141)，pipefail 下变成假红（断言 2 已踩过一次）。
RT=$(rustup target list --installed || true)
grep -Fxq aarch64-linux-android <<<"$RT" \
  || { echo "rustup 缺 aarch64-linux-android target（rustup target add aarch64-linux-android）"; exit 1; }
CS=$(grep -oE 'compileSdk *= *[0-9]+' crates/app/gen/android/app/build.gradle.kts | grep -oE '[0-9]+' || true)
test -n "$CS" || { echo "gen/android 的 compileSdk 读不出来——init 生成物没入仓？"; exit 1; }
# SDK 仓库不再发布裸 `platforms;android-37`，在位目录是 android-37.0 → 前缀 glob，不钉死小版本。
ls -d "$ANDROID_HOME"/platforms/android-${CS}* >/dev/null 2>&1 \
  || { echo "platforms;android-$CS.* 未装（以 init 生成物为准，spec §2）"; exit 1; }
APKSIGNER=$(ls "$ANDROID_HOME"/build-tools/*/apksigner 2>/dev/null | sort -V | tail -1 || true)
test -n "$APKSIGNER" || { echo "build-tools 未装（$ANDROID_HOME/build-tools 下没有 apksigner）"; exit 1; }
echo "compileSdk=$CS apksigner=$APKSIGNER"
```

`android_apk.sh` 侧：删掉 `:24-25`（那两行 zshenv 注释+source）、`:27`（`step() { … }`）、`:31-57`（整段第①步），在原 `:31` 的位置放一行：

```bash
source "$(dirname "$0")/toolchain_check.sh"
```

（`SO=`（`:29`）留着——它是 debug 门自己的产物读数路径，不属于预检。删完复量 `grep -n 'ANDROID_HOME\|APKSIGNER\|step()' scripts/m3/android_apk.sh` 应当**只剩注释里的字**，判据一处不留。）

便宜验一次（不跑整道门）：

```bash
cd /Users/alleyfrost/projects/apps/os-chat
bash -n scripts/m3/toolchain_check.sh && bash -n scripts/m3/android_apk.sh && echo "两份 bash 语法 ok"
bash -c 'set -euo pipefail; cd /Users/alleyfrost/projects/apps/os-chat; source scripts/m3/toolchain_check.sh; echo "CS=$CS"; echo "APKSIGNER=$APKSIGNER"'
```

Expected: 预检那一段自己就能跑完并打 `compileSdk=37 apksigner=…`——**这是抽脚本前后唯一的等价性证据**，读数抄进 ledger 与 `android_apk.sh` 上一次真跑门时①段 stdout 对照。

- [ ] **Step 2: `scripts/m3/apk_payload_checks.sh` —— 包内字节那份判据也只留一份（Task 12 刚立的规矩，当场用上）**

**为什么这一发在同车清单里，不是节外生枝**：spec §6.2 第 4 条那句「两处各写一遍必然漂」管的不只是 manifest 判据。
计划第一版让 release 门的 ⑥ 段把 `android_apk.sh:73-101` 那三条（abi 恰好一个 / JNI 入口 / 内嵌 `/index.html`）**再抄一遍**——
同一份判据从此在两道门上各活各的，正是 §7.3(e) 那格活到今天的成因。所以先抽成一份，两道门各自 `source`。
**这一步有现成的等价性证据**（不必等 Task 14 重编）：磁盘上有上一次构建的 debug APK，抽完直接对它跑共享脚本，
读数和门里 ④ 段上一次真跑的数应当一字不差（2026-10-16 预检实跑：JNI 22 / index.html 6 / 解包 631,909,456 B）。

```bash
#!/usr/bin/env bash
# M3c：APK **包里那份** libapp.so 的两条字节断言，debug 门与 release 门共用一份（spec §6.2 的「两处各写一遍必然漂」同一条理由）。
# 被 source，不独立跑：调用方先把 $APK 钉好自己的产物路径，本文件用 $APK 解包、判两条，并导出 PKG_SO
# （临时目录里那份解包副本）给调用方的指纹/新鲜度读数用。TMP 的 EXIT trap 由本文件持有——
# 调用方**之后不要再设 EXIT trap**（bash 的 EXIT trap 后来者覆盖前者，设了就把这份的清理顶掉了）。
# 判据、注释、踩坑记录逐字不动：搬自 scripts/m3/android_apk.sh 的 debug ④ 段（M3b 登记缺陷 ① 的现场就在注释里）。

# 两条字节断言跑**包里那份** libapp.so，不跑 target/ 下的散装 cdylib（M3b 登记缺陷 ①）。
# 归档那一轮就是错位现场：APK mtime 18:14:23 vs SO mtime 18:38:04——PASS 断言的字节在 APK 封板后
# 23 分 41 秒被重链过，门守的从来不是装到手机上的那一份。
# nm/strings 只吃文件参数（BSD nm 不吃 stdin），所以 unzip -p 落进临时目录，门退出时删。
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
# abi 目录必须恰好一个 arm64-v8a：今天成立（实测），但没有东西让它继续成立——
# 一旦多出一个 abi，下面按名字取条目就不再是「唯一那一份」，两条断言会静默跑错字节。
ABIS=$(unzip -Z1 "$APK" 'lib/*' | sed -nE 's#^lib/([^/]+)/.*#\1#p' | sort -u || true)
test "$ABIS" = "arm64-v8a" || { echo "APK 里的 abi 目录不是恰好一个 arm64-v8a：[$ABIS]"; exit 1; }
ENTRY=lib/arm64-v8a/libapp.so
# 单条 listing 精确比对，不写 `unzip -Z1 … | grep -q`：grep -q 首命中即退出会让 unzip 收 SIGPIPE(141)。
ENT=$(unzip -Z1 "$APK" "$ENTRY" || true)
test "$ENT" = "$ENTRY" || { echo "APK 里没有 $ENTRY 这一条目"; exit 1; }
PKG_SO="$TMP/libapp.so"
unzip -p "$APK" "$ENTRY" > "$PKG_SO"

# 断言 1：Android JNI 入口必须在被编进 cdylib 的 lib 里出生（Task 2 round 1 的堵点，round 2 的修法）。
# 族名来自 tao 的 android_fn!（app_tauri→com.oschat.app.Rust），不是 MainActivity——后者字面命中恒 0。
JNI=$(nm -D "$PKG_SO" | grep -c 'Java_com_oschat_app_Rust' || true)
echo "JNI 入口符号（Java_com_oschat_app_Rust*）= $JNI"
test "$JNI" -gt 0 || { echo "APK 里的 $ENTRY 没有 Rust JNI 入口——mobile_entry_point 没编进 cdylib，装机必白屏"; exit 1; }

# 断言 2：custom-protocol 把前端 dist 嵌进 libapp.so（**不是** APK 的 assets/）——嵌不上就是白屏。
# 实修（对 brief 的唯一偏离）：grep -q 首命中即退出 → strings 收 SIGPIPE(141)，pipefail 下永远假红；
# 改计数式（grep -c 读尽输入不死管），且能在 stdout 留下命中数读数。
HITS=$(strings -a "$PKG_SO" | grep -cF '/index.html' || true)
echo "内嵌 assets：APK 里的 libapp.so 命中 /index.html 次数 = $HITS"
test "$HITS" -gt 0 || { echo "APK 里的 $ENTRY 没有内嵌的 /index.html——custom-protocol 未生效，装机即白屏"; exit 1; }
```

`android_apk.sh` 侧：把 `:73-101` 整段换成一次 source（`APK=` 在 `:69`、`ls -lh`/`apksigner verify` 在 `:70-71`，都在那段的**上面**，不动；`:103` 起的 manifest 三条判据与 `:141` 起的指纹读数在它的**下面**，也不动）：

```bash
# 两条字节断言 + abi/条目的取份判据在 scripts/m3/apk_payload_checks.sh 一份里（debug 与 release 共用）。
# 它导出 PKG_SO 给下面的指纹/shasum 读数；TMP 与它的 EXIT trap 由那份文件自己持有。
source "$(dirname "$0")/apk_payload_checks.sh"
```

等价性复量（不重编、不跑整道门）：

```bash
cd /Users/alleyfrost/projects/apps/os-chat
bash -n scripts/m3/apk_payload_checks.sh && bash -n scripts/m3/android_apk.sh && echo "两份 bash 语法 ok"
( set -euo pipefail
  APK=crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
  source scripts/m3/apk_payload_checks.sh
  echo "PKG_SO 字节 = $(wc -c <"$PKG_SO" | tr -d ' ')" )
```

Expected：`JNI 入口符号（Java_com_oschat_app_Rust*）= 22`、`内嵌 assets：APK 里的 libapp.so 命中 /index.html 次数 = 6`、`PKG_SO 字节 = 631909456`。
**这两个计数与 debug 门上一次真跑 ④ 段打出来的同源**——Task 14 复跑门时再对一次；本步不许为了「再对一次」去重编。

- [ ] **Step 3: `scripts/m3/android_apk_release.sh`（全文）**

```bash
#!/usr/bin/env bash
# M3c release 门（spec §6）：六步串行，任何一步红即非零退出。
#   ① 工具链预检（与 debug 门同一份 scripts/m3/toolchain_check.sh，含 step() 与 CS/APKSIGNER 两把）
#   ② vite build（APK 内嵌 dist，先产）
#   ③ cargo tauri android build --apk --target aarch64 --features custom-protocol —— **不带 --debug**
#   ④ 签名配置在场 + 产物恰好一个 + 非 -unsigned + apksigner verify + 指纹逐字等于 fixture + release 的 merged manifest 三条判据
#   ⑤ R8 到底跑没跑（mapping.txt 的在场读数）+ 按注解的三条 keep 规则在场
#   ⑥ 包内字节的两条断言（JNI 入口 / 内嵌 /index.html）——与 debug 门同口径，跑的是**包里那份** libapp.so
# 不复用 debug 门的第③步：那道门钉的是 debug 产物路径与 debug 签名（android_apk.sh 里「钉实测，不钉计划正文的路径」那句就是它的口径）。
# 卫生（spec §6.3）：本脚本全程不 echo 任何口令；keystore.properties 只判在不在、不 cat 内容。
#   本来就没开 set -x；开跑前也别加——第④步任何一句人话都不许带出 env 值。
# 设备序列号不进读数（本脚本不碰 adb，纯本机产物面）。
# 跑法：bash scripts/m3/android_apk_release.sh（仓库根）。需联网，不许 --offline。
set -euo pipefail
cd "$(dirname "$0")/../.."

source "$(dirname "$0")/toolchain_check.sh"

step "② vite build（APK 内嵌 dist，先产）"
npm run build --prefix crates/app/ui

step "③ cargo tauri android build --apk --target aarch64（release：不带 --debug）"
(cd crates/app && cargo tauri android build --apk --target aarch64 --features custom-protocol)

step "④ 签名配置在场 + 产物 + 签名 + 指纹 + manifest 三条判据"
test -f crates/app/gen/android/app/keystore.properties \
  || { echo "release 门需要签名配置，仓里没有也不该有：crates/app/gen/android/app/keystore.properties 不存在（本机没配好——见计划 Task 11 Step 3）"; exit 1; }
# 产物目录**钉实测**：debug 侧是 outputs/apk/universal/debug/（CLI 2.12.2，--target aarch64 也归 universal 变体），
# release 侧那一条没有读数——照抄常识就是把「不存在」写成断言。目录不存在时脚本先把全量 find 打出来，
# 那条读数就是下一步该钉的路径（这一发的第一次运行本身就是 spec §6.1 要的那发探针）。
REL_DIR=crates/app/gen/android/app/build/outputs/apk/universal/release
if [ ! -d "$REL_DIR" ]; then
  echo "release 产物目录不在位：$REL_DIR"
  echo "outputs/apk 下的全部 APK（按这个读数改脚本，不猜）："
  find crates/app/gen/android/app/build/outputs/apk -name '*.apk' 2>/dev/null || echo "（一发都没有——第③步没出东西）"
  exit 1
fi
APKS=$(find "$REL_DIR" -maxdepth 1 -name '*.apk' | sort || true)
N=$(grep -c '' <<<"$APKS" || true)
test "$N" = 1 || { echo "release 产物目录里应有恰好一个 APK，实际 $N 个（多一条就是有人加了 abi/flavor，取哪份要重新判）：$APKS"; exit 1; }
APK=$(head -1 <<<"$APKS")
ls -lh "$APK"
case "$APK" in
  *-unsigned*) echo "产物是未签名包：$APK —— signingConfig 没接上（看 build.gradle.kts 的 ksReady 与 gradle 那句 error）"; exit 1;;
esac
"$APKSIGNER" verify "$APK"
# 指纹（spec §6.2 断言 3）。**实测标签带签名方案前缀**：build-tools 37.0.0 打的是
#   `V2 Signer: certificate SHA-256 digest: <hex>`
# 行首直接是 `certificate` 的那个形状今天不存在（首发 release 实跑读到的就是带前缀这一种）。
# fixture 那侧是 keytool 的 SHA256: 行归一化来的小写无冒号十六进制；**并排复量的结果是两边逐字相同**
# （2026-10-16 首发实跑，同一串 64 位十六进制），所以放宽的只是抽取式的前缀，**值一位都没放宽**。
# 前缀写成 `.*` 而不是钉死 `V2 Signer:`：真实那截里带一个冒号（`V2 Signer:`），`[^:]*` 吃不过去——
# 抽取式实测错过一次就是这个原因。若多方案各打一行（V2+V3）就交给下面的「恰好一行」计数红给人话，
# 那时取哪一份要重新判，不许静默选第一行。
PRINCERTS=$("$APKSIGNER" verify --print-certs "$APK" || true)
test -n "$PRINCERTS" || { echo "apksigner --print-certs 没出东西，签名读数无法判"; exit 1; }
FP=$(sed -nE 's/^.*certificate SHA-256 digest:[[:space:]]*([0-9a-fA-F:]+)[[:space:]]*$/\1/p' <<<"$PRINCERTS" | tr -d ':' | tr 'A-Z' 'a-z')
# 空串必须单独红：`grep -c '' <<<""` 数出 1 行，只看行数的话抽取失败会一路走到「指纹不符」那句，
# 把人引向「有人换了 keystore」——而真实原因可能是标签又变了（首发实跑就是这么错的，别让它再骗一次）。
test -n "$FP" || { echo "apksigner 的输出里一行 certificate SHA-256 digest 都没读到——标签形状变了，原始输出照抄如下："; echo "$PRINCERTS"; exit 1; }
test "$(grep -c '' <<<"$FP" || true)" = 1 \
  || { echo "apksigner 的输出里 certificate SHA-256 digest 恰好只能有一行（多签名方案各打一行时取哪份要重新判），实际读到：" ; echo "$PRINCERTS"; exit 1; }
WANT=$(tr -d '[:space:]' < scripts/m3/release-signer-fixture.txt)
echo "指纹并排：apksigner=$FP fixture=$WANT"
test "$FP" = "$WANT" \
  || { echo "签名指纹与 fixture 不符——有人换了 keystore，已装机的手机升不了级（spec §6.2 断言 3）"; exit 1; }
# variant 显式钉死：debug 门钉 merged_manifest/universalDebug，这一侧钉 universalRelease。
# 两份都要**指名**，不许 head -1 在 variant 目录之间任选（spec §6.2 断言 4，正是 §7.3(e) 同族缺陷）。
MM=$(find crates/app/gen/android/app/build/intermediates/merged_manifest/universalRelease -name AndroidManifest.xml | head -1 || true)
test -n "$MM" || { echo "找不到 release 的 merged manifest（钉的是 merged_manifest/universalRelease 那一格；目录名变了就照读数改，别放宽成 merged_manifest*）"; exit 1; }
echo "MM=$MM"
# 与 debug 门（`android_apk.sh:115`）同形：吃 node 的 exit code，不吃 stdout 长度。
# 这一发以前抄的是 `|| true` + `test -n "$CHK"`，那个形状对**会先打出前半截读数**的脚本等于吞红（Task 12 评审实测）。
node scripts/m3/manifest_checks.mjs "$MM" || { echo "④ release 的 merged manifest 三条判据没过（上一条 node 的 stderr 就是原因）"; exit 1; }

step "⑤ R8 跑没跑 + 按注解的 keep 规则在场"
# spec §6.4 那一格「必须先复量」的事实：今天 release 块写的是 optimization{enable=true}（AGP 9 的形状），
# 它等不等于旧的 isMinifyEnabled=true、proguardFiles 是否随之生效，没有证据。mapping.txt 在场就是跑了。
MAP=$(find crates/app/gen/android/app/build/outputs/mapping -name mapping.txt 2>/dev/null | sort | head -1 || true)
KEEP=$(grep -c 'app\.tauri\.annotation' crates/app/gen/android/app/proguard-rules.pro || true)
echo "proguard-rules.pro 里按注解的 keep 规则命中数 = $KEEP"
test "$KEEP" -ge 3 || { echo "三条按注解的 keep 规则不在场——反射派发面在 R8 下裸奔（spec §6.4）"; exit 1; }
if [ -n "$MAP" ]; then
  echo "R8 跑过：$(stat -f '%N %z B mtime=%Sm' "$MAP")"
else
  echo "R8 没有产出 mapping.txt：release 今天不混淆。keep 规则照落（按注解保不依赖混淆开着），这一格登记成事实不是假设。"
fi

# ⑤ 的三格取证（Task 11 评审轮登记，spec §6.4 末段）：AGP 默认配置带不带 *Annotation*、
# tauri 的 consumer-rules.pro 对**源码 project 依赖**是否真的传播进 app 的合并配置、mapping 里那三个反射按名字找的名字还在不在。
# 这三格**今天都没有读数**（release 从没构建过，连 configuration.txt 是不是这个文件名都没验），所以只报读数、不判红——
# 读到什么就往 m3-acceptance 的 U68 那一行抄什么；抄不满就不许在本档写「已确认」。
CFG=$(find crates/app/gen/android/app/build/outputs/mapping -name 'configuration.txt' 2>/dev/null | sort | head -1 || true)
if [ -n "$CFG" ]; then
  echo "合并配置：$(stat -f '%N %z B' "$CFG")"
  echo "  keepattributes 含 Annotation 的行数 = $(grep -c 'keepattributes.*Annotation' "$CFG" || true)"
  echo "  tauri-android 传播进来的 consumer 段头数 = $(grep -cF 'following section is Local project :::tauri-android' "$CFG" || true)（应为 1）"
  echo "  该段特有的 TauriPlugin public keep 行数 = $(grep -cF 'TauriPlugin public class' "$CFG" || true)（应为 1；app 自己那份写作 `TauriPlugin class * { *; }`，不含 public）"
else
  echo "configuration.txt 读不到（AGP 9.3.1 是否产出这份文件没有读数；只报读不到，不判红）"
  find crates/app/gen/android/app/build/outputs/mapping -maxdepth 3 -type f 2>/dev/null | head -10
fi
if [ -n "$MAP" ]; then
  # **单引号**：双引号串里的反引号是命令替换，第一跑那句 `` `on -> a` `` 真被当成命令执行了
  # （stderr 打「on: command not found」，读数本身没坏——R8 的判据靠的是上面 mapping.txt 的在场，不是这一行文案）。
  echo 'mapping.txt 里反射按名字找的那三段原文（名字被改即反射失联，on -> a 这种就是坏了）：'
  grep -A6 -E '^(com\.oschat\.app\.(KeepAliveArgs|NotifyArgs)|app\.tauri\.plugin\.Plugin) ->' "$MAP" || echo "  三个类头一条都没命中——把 mapping.txt 的头 50 行抄进 acceptance 再判"
fi

step "⑥ 包内字节两条断言（跑包里那份，不跑 target/ 的散装 cdylib）"
# 判据在 scripts/m3/apk_payload_checks.sh 一份里，与 debug 门共用（Step 2 抽的就是它）。
# 它吃 $APK、导出 $PKG_SO（下面指纹/shasum 的读数要用），自己持有 TMP 与 EXIT trap。
source "$(dirname "$0")/apk_payload_checks.sh"
# 指纹与新鲜度读数（断言之后才打，理由同 debug 门：产物缺失时先由断言给人话）。
# release 的 cdylib 路径**不作断言**：target/<triple>/release/ 这一格今天没有读数，读不到就只报读不到。
SO=$(find target/aarch64-linux-android/release -maxdepth 1 -name libapp.so 2>/dev/null | head -1 || true)
if [ -n "$SO" ]; then stat -f '%N %z B mtime=%Sm' "$APK" "$SO" "$PKG_SO"; shasum -a 256 "$PKG_SO" "$SO"
else echo "target/aarch64-linux-android/release/libapp.so 读不到（只报读数，不判红）"; stat -f '%N %z B mtime=%Sm' "$APK" "$PKG_SO"; fi

echo
echo "M3c RELEASE GATE PASS: 六步全绿（真机验收 U66/U68 归 m3-acceptance.md，release APK 装机那一发另计）"
```

- [ ] **Step 4: 首次 release 构建 = 这一发的探针**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
bash scripts/m3/android_apk_release.sh 2>&1 | tee /tmp/m3c-release-1.txt | tail -40
```

Expected: 第一次跑**允许**红在④的产物目录那一格（`release 产物目录不在位` + 紧跟的 `outputs/apk 下的全部 APK` 全量读数）。那时：**照那行读数改 `REL_DIR`（以及 variant 名若与 `universalRelease` 不符）后重跑**，不许放宽成通配。构建本身耗时明显长于 debug（R8 + release profile 的 cargo），红在④之前都属正常路径。
其余每一格的红各归自己那一格：⑤ 报 keep 规则不在场 → 回 Task 11 Step 1；④ 报指纹不符 → 回 Task 11 Step 6 复量并排那两行；`分享的 <intent-filter> 应为恰好一条…0 条` → 说明第③步用的还是 Task 6 之前的壳配置，先复量 `AndroidManifest.xml` 在不在工作树里再重跑。

**首发实跑的结局（2026-10-16/17，`/tmp/m3c-release-1.txt` 695 行 rc=1 → 修抽取式 → `/tmp/m3c-release-3.txt` 120 行 rc=0）**：
- ②③ 一次跑通；④ 的产物目录**没有红**——`outputs/apk/universal/release/` 与 `merged_manifest/universalRelease/processUniversalReleaseMainManifest/AndroidManifest.xml` 都就是脚本钉的那两条，一字未改。
- 真正红的是④的**指纹抽取式**（`指纹并排：apksigner=` 空 + 「与 fixture 不符」），原因不是换 keystore：`--print-certs` 实测打 **`V2 Signer: certificate SHA-256 digest: …`**，带前缀那截里含冒号。按旁路实测（同一发 APK、同一把 apksigner）两边字节**逐字相同**，于是只放宽抽取式前缀、并补 `test -n "$FP"` 那条独立红（`grep -c '' <<<""` 数 1 的假过就是那句误报的成因）。变异复量四条：真输出→等于 fixture；标签换成 SHA-1→FP 空且新判据红；V2+V3 双行→计数 2 红；`1234:5678:ABCD`→归一化 `12345678abcd`。

- [ ] **Step 5: 全绿 + 读数归档（临时，正式归档在 Task 16）**

```bash
grep -nE 'R8|指纹并排|service 声明|share filter|uses-permission|MM=|PASS' /tmp/m3c-release-3.txt | tail -20
```

Expected: 六行判据齐、末行 `M3c RELEASE GATE PASS`。**`R8 跑过` 还是 `没有产出 mapping.txt` 这一条是 spec §6.4 「必须先复量」那一格的答案**——当场抄进 ledger，Task 15 回填 spec 时用它，不许回头改脚本凑成想要的那一边。

**实跑读数（第三发，全绿那一发；Task 15 回填与 Task 16 的 U68 就以这几行为事实）**：
- ④ `指纹并排：apksigner=ce61cf57…ebcd fixture=ce61cf57…ebcd`（64 位逐字相等）；`uses-permission 申请集（5 条）`；`service 声明 = <service android:name="com.oschat.app.KeepAliveService" android:exported="false" android:foregroundServiceType="remoteMessaging" />`；`share filter = …SEND…SEND_MULTIPLE…*/*…`；`intent-filter 总量读数：共 6 条`。
- ⑤ **`R8 跑过`**：`outputs/mapping/universalRelease/mapping.txt` **13,249,889 B**（mtime 2026-10-16 23:27:13，第一发起的，后两发 gradle up-to-date 没重跑）⇒ `optimization{enable=true}` 等价于旧 `isMinifyEnabled=true` 这一格的答案是**跑**。`configuration.txt` 也在场（**45,572 B**），`keepattributes` 含 Annotation 的行数 **6**、`consumer-rules` 进合并列表的行数 **1**（tauri 那份 consumer-rules 确实传播进了 app 的合并配置）。
- ⑤ mapping 里三个反射按名字找的类头**都没被改名**：`app.tauri.plugin.Plugin -> app.tauri.plugin.Plugin:`、`com.oschat.app.KeepAliveArgs -> com.oschat.app.KeepAliveArgs:`（`getOn`/`setOn` 原样）、`com.oschat.app.NotifyArgs -> com.oschat.app.NotifyArgs:`（`getTitle`/`getBody`/`setTitle`/`setBody` 原样）。`proguard-rules.pro` 按注解的 keep 命中数 **3**。
- ⑥ `JNI 入口符号（Java_com_oschat_app_Rust*）= 22`、`内嵌 assets：APK 里的 libapp.so 命中 /index.html 次数 = 6`（与 debug 门同源同数）；`app-universal-release.apk` **59,101,138 B**、`target/aarch64-linux-android/release/libapp.so` **57,395,160 B**，包内那份与 target 那份 **sha256 相同**（`8d99e37f…b8d618`）——M3b 登记缺陷 ① 那个「APK 与断言字节错位」的现场在 release 侧不存在。

- [ ] **Step 6: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add scripts/m3/toolchain_check.sh scripts/m3/apk_payload_checks.sh scripts/m3/android_apk_release.sh scripts/m3/android_apk.sh
git commit -m "test(m3c): 工具链预检抽成 toolchain_check.sh + 新建 release 门——签名配置/恰好一个 APK/非 unsigned/指纹逐字/variant 显式钉/R8 读数"
```

---

### Task 14: 本档唯一一次合法 debug 重编 + 既有门全量复量

**Files:**
- 不改任何源码（这一发的产物是 APK 与读数）。读数写进 ledger；**归档目录在 Task 16 建**（那一发才有真机侧的东西可归档）。

**Interfaces:**
- Consumes: Task 1–13 全部落码。
- Produces: debug APK（Task 16 装机那一发用的就是它）、`merged_manifest/universalDebug` 里含分享 filter 的**新鲜那一份**（把 Task 12 Step 2 那条预期红转绿）、以及全部门的复量数字（对照 Task 0 基线）。

**为什么重编集中在这一发**：`android_apk.sh` 的第③步是一次完整交叉构建（cargo aarch64 + gradle + R8 关着的 debug + 1.2 GB 产物面），Task 1–10 每一格都动的是**进这个包**的代码（Kotlin、Rust、以及嵌进 `libapp.so` 的 `dist/`），而 §7.3 的同车清单要求八格**一起**进包——分开跑就是八次重编，本档预算只有一发（spec §6.5「一次合法重编集中在下一档」那条口径的来源）。

- [ ] **Step 1: 便宜的先跑，红就不许动那发重的**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git status --porcelain -uall            # 应当只余 .DS_Store 一类与本档无关的条目
cargo test --workspace 2>&1 | tail -14
npm test --prefix crates/app/ui 2>&1 | tail -14
(cd crates/app/gen/android && ./gradlew :app:testUniversalDebugUnitTest 2>&1 | tail -10)
bash scripts/m2/ui_budget.sh 2>&1 | tail -6
```

Expected（每条都对照 Task 0 抄进 ledger 的基线，**不许写「大致一样”**）：
- `cargo test --workspace`：相对基线净增 **6**（Task 3 实测 +4：platform 3 条〔两条 brief 的 + `SaveToMediaArgs` 键名那条裁定〕+ dto 净 +1；Task 6 的 `extract_pending` 那一条表测 +1；Task 10 的 `keep_alive_args_wire_key_is_exactly_on` +1），0 failed，0 warning。基线 222 ⇒ **228**。
- `npm test --prefix crates/app/ui`：判定用 **87 + Task 7 的实测净增**（Task 4 落地实测 npm 口径 85→87；Task 7 的计划投影是 +9 ⇒ 94，其中 ipc 那条是改表不新增）。**这条算式在 Task 7 落地时抄一次实测数字，到这一步只核对总账**——不等于 87+实测 就回 Task 7 复量，不在这里调测试凑数。基线 85（复量值，不是正文原先写的 82）⇒ 计划投影 **94**。只用 npm 口径跑（裸 `node --test` 多算 `fixtures.js` 一条，换方法会凭空多 1）。
- gradle 单测：全过，条数 = **Task 5 落地后的实测**（Task 9/10 不加 Kotlin 测试）。计划投影 12：Task 2 后 10 = `ShareRulesTest` 7 + `SaveRulesTest` 3，Task 5 加 `joinedText` + `TEXT_CAP` 两条。正文原先写的「`ShareRulesTest` 8 + `SaveRulesTest` 2」和「Task 5 +3 ⇒ 13」两处配平都是错的复量，已按实测改定。
- `ui_budget.sh`：仍 `<200KB`；新加的 `ShareSheet.vue` + 玻璃层进了预算，把这一次的 gzip 读数记进 ledger（超预算就是红线，回 Task 8 削样式，不加依赖）。

- [ ] **Step 2: 那一发重编（debug 门全跑）**

```bash
bash scripts/m3/android_apk.sh 2>&1 | tee /tmp/m3c-debug-gate.txt | tail -30
```

Expected: 末行 `M3 APK GATE PASS: 五步全绿（真机验收 U48–U69 归 m3-acceptance.md）`（Task 12 换的那句 (f) 输出面**在这一发才验得**——这正是 §7.3(f) 与 (e) 一起登记给本次重跑的理由）。④ 段的 stdout 里必须出现：
- `uses-permission 申请集（5 条）`——4 条我们的 + 合并器那条 `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`；**若还是 4 条说明合并器行为变了**，照读数判，不放宽白名单；
- `<service> 元素总量断言：共 1 条（应为 1）`（Task 12 补的 (e) 总量格，**绿 stdout 里的这一行就是 U67 要抄的读数**）；
- `intent-filter 总量读数：共 6 条（不判…）`（合并器带进库的 filter，所以它只报数不判——U67 同格的另一半读数）；
- `share filter = <intent-filter … SEND … SEND_MULTIPLE … */* …>` 一行；
- 重编前后 merged 的两份读数并排抄进 ledger：Task 12 的绿基线打在**当时**那份 merged 上（它会跟着 gradle 编译门走，不是陈旧产物），
  这一发打在重编后的那份上——两次都绿、且 `uses-permission`/`<service>`/filter 三条计数一致，§7.3(e) 那一格才算在新鲜产物上闭环。

红在任何一步：先读那一步给的人话，按它回对应任务；**不许**为了过门改判据（Task 12/13 的判据是本轮要交付的断言，不是障碍）。

- [ ] **Step 3: 集成门复量（都依赖刚重编的这份码）**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
bash scripts/m2/cross_check.sh > /tmp/m3c-t14-s3-cross.txt 2>&1; echo "rc=$?"
bash scripts/m2/integration_local.sh > /tmp/m3c-t14-s3-integration.txt 2>&1; echo "rc=$?"
bash scripts/m5/lan_e2e.sh > /tmp/m3c-t14-s3-lan.txt 2>&1; echo "rc=$?"
```

（**实跑勘误**：原写 `bash <门> 2>&1 | tail -12` 三条串跑 + 一个 `echo "wrapped rc=$?"`——那个 rc 测的是包装 `echo`、`tail` 又把门的退出码吃掉，**不构成 exit code 证据**；终稿形态是每条门各自落一份日志、紧随其后各自取 `$?`。三行读数：`cross_check rc=0` / `integration_local rc=0` / `lan_e2e rc=0`。）

Expected: 三条各自 PASS，数字与 Task 0 基线一致。**这句「本轮没有可测面变化」按字面读不成立**（评审 F-6，已登记）：`scripts/m5/lan_e2e.sh:3-6`（五步清单注释）与 `:20-36`（①/② 的命令体、④ `ui_budget.sh`、末行 PASS）里 ① 就是 `cargo test --workspace`、② 是 `npm test`、④ 是 `ui_budget.sh`——本档 Task 1–12 恰好动了这三处（cargo **222→228**、node **85→98**），所以它们**是**会变的可测面。判据的终口径限定在**门判据面**：G1–G8 的判据、cross 的三目标、gzip 预算都没有新增失败面、且 ①② 的新数与 Step 1 的独立复量一字不差；`save_to_media`/`pending_share` 是 app 的 IPC 命令，不进 osctl/lan/cross 的任何一条路——**这半句是断言，读数不成立就回 Task 3/6 查接线**。

- [ ] **Step 4: ledger 收账**

把这几样写进 `<workspace>/progress.md`：debug 门五步的 stdout 关键行（含 (e)/(f) 那两处）、release 门的 R8 答案（Task 13 Step 5 归档的那一发）、四组净增数字、`ui_budget` 的 gzip 读数、APK 的 size/mtime/两份 sha256。**不写设备序列号、不写任何 env 值**。

- [ ] **Step 5: 若有回填则 Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git status --porcelain -uall
# 只在工作树确有本档改动时提交；门读数本身进 ledger 不进仓（归档在 Task 16 那一发才有可归档的东西）
```

---

### Task 15: 文档回填 —— spec 两处口径 + §7.3 八格状态 + U62–U69 清单成文

**Files:**
- Modify: `docs/superpowers/specs/2026-10-16-m3c-android-distribution-design.md`（§6.2 断言 3 的标签名、§6.4 末那一格「必须先复量」的答案）
- Modify: `docs/superpowers/m3-acceptance.md`（§7.3 抬头那句 + 八格逐条状态、新增 §8）

**Interfaces:**
- Consumes: Task 13/14 的实测读数（R8 那一格的答案、门 stdout 的两处新判据行）。
- Produces: Task 16 装机那一发要逐行填的判定栏。

- [ ] **Step 1: spec §6.2 断言 3 —— 把标签名换成实测那串**

`docs/superpowers/specs/2026-10-16-m3c-android-distribution-design.md` §6.2 第 3 条现在写的是「`apksigner verify --print-certs` 里 `SHA-256 certificate fingerprint` 必须逐字等于…」。**实测标签不是这两个词**：build-tools 打的是 `certificate SHA-256 digest:`。把那一行改成：

```markdown
3. **证书指纹**：`apksigner verify --print-certs` 里 `certificate SHA-256 digest:` 那一行（标签名以实测为准，
   M3c 首次 release 构建复量到的是这一串词，不是 spec 起草时写的 `SHA-256 certificate fingerprint`）
   归一化成小写无冒号后必须逐字等于 `scripts/m3/release-signer-fixture.txt`（入仓，只有指纹，不含私钥信息）
   ——不等就是有人换了 keystore，已装机的手机将升不了级；
```

同时在那一句后面补一行 fixture 的**来源侧**口径（它是 `keytool` 的 `SHA256:` 行归一化来的；两侧同字节这件事由 release 门第④步的「指纹并排」那一行读数担保，不是先验）：

```markdown
   （fixture 取自 `keytool -list -v` 的 `SHA256:` 行；两把工具对同一张证书给同一串字节**不是先验**，
   所以门里 Step ④ 把两行并排打出来再比——第一次跑的并排读数就是这条等价性的证据。）
```

- [ ] **Step 2: spec §6.4 —— 「必须先复量的一格」换成答案**

§6.4 末段那句「**必须先复量的一格**：……`mapping.txt`（或 `usage.txt`）**存不存在**」留着当历史（那是 spec 起草时的开放问题），在它后面紧跟一行实测答案，二选一地按 Task 13 Step 5 抄进 ledger 的那一发写：

```markdown
  **M3c 实测答案**：`build/outputs/mapping/**/mapping.txt` <在位 / 不在位>（读数见 `m3-acceptance.md` §8 的 U68 那一行）
  ⇒ release 侧 R8 <跑过 / 没跑>，本节那三条按注解的 keep 规则 <是承重 / 是零成本的保险>。
```

（尖括号二选一，**填了才交**；交出去的文档里不许留尖括号。）

- [ ] **Step 3: §7.3 八格逐条状态回填**

`m3-acceptance.md:951-954` 那段（「这一节的用途是：下一个动 Android 的平台档开工时，照单全带」）之后补一行总账，并把 (a)–(h) 每条**句末**加一个状态戳（不重写条目正文——那些是取证，改了就不是同一份记录了）：

```markdown
**M3c（`docs/superpowers/plans/2026-10-16-m3c-android-distribution.md`）落码总账**：(a) Task 9、(b) Task 10、
(c) Task 10、(d) Task 9、(e) Task 12、(f) Task 12、(g) Task 9、(h) 码在 `f0bdff7`、包在 Task 14 那一发。
八格随**同一次**合法重编（Task 14）进包；复验落点是 §8 的 U67（(a)(b)(c)(g) 真机档 + (e)(f) 门读数档 + (d) 登记档）与 U69（(h)）。
```

逐条句末加的状态戳（照这个形状写进每一条最后一行）：`**〔M3c Task N 落码，待 U67/U69 复验〕**`；(d) 那条加 `**〔M3c Task 9 落码；装机 API 31 不触发，U67 登记档不判〕**`；(h) 那条把结尾「动 `crates/osnet` ⇒ 进 APK ⇒ 重编」改成「动 `crates/osnet` ⇒ 进 APK ⇒ **M3c Task 14 已重编，待 U69 复验**」。

- [ ] **Step 4: 新增 §8「分发面（U62–U69）」**

在 `m3-acceptance.md` 末尾追加（判据列**逐字抄自 spec §7 那张表**，本节的增量只有「判定」栏与取法侧的现场口径）：

```markdown
## 8. 分发面（U62–U69）：M3c 分享入向 / MediaStore 另存 / release 签名 + §7.3 同车复验

**本轮口径**（沿用 §7.0 那两条）：装机那一发的程序逐字抄自计划对应 Task；判定栏在真机复跑前一律留 `（待填）`，
**不许**写 FAIL 也不许写 PASS（spec §9 风险表第 5 行）。设备序列号不进本节，任何读数都不带它。

| 编号 | 判据（spec §7 逐字） | 取法 | 判定 |
|---|---|---|---|
| U62 | 别的 app（系统「文件」）分享一个 PDF → oschat 出现「要发给谁」，点 Mac 后 Mac 收件箱出现该文件且字节数一致 | 人工分享面板为正跑；`am start -a android.intent.action.SEND -t application/pdf --es android.intent.extra_stream <uri>` 只作兜底复现；Mac 侧 `osctl inbox` 与界面上的 size 并排 | （待填） |
| U63 | 热启动（oschat 已在后台）分享一段文本 → 同样进「要发给谁」，不重启 app | 前后台各一发；`dumpsys activity` 佐证 pid 不变 | （待填） |
| U64 | 冷启动分享：app 已划掉，从分享面板进来后那一条意图仍在 | `am force-stop` 后走一发（走的是 Kotlin 挂起槽 + JS 侧 `pending_share()`，不是轮询） | （待填） |
| U65 | 收件箱点一条文件 → 手机提示「已存到系统「下载」」，`content query --uri content://media/external/downloads`（或 `run-as` 列目录）能指到那一格 | 两条 API 分支各按设备实际档位判；读数三列「目录 + 文件名 + size」进归档 | （待填） |
| U66 | release APK 装得上、签名与 debug 不同、且旧 debug 版**被拒覆盖安装** | `apksigner verify --print-certs` 两份并排 + `adb install -r` 的报错文案（签名不符属**判据**不是故障） | （待填） |
| U67 | §7.3 同车清单复验，三档：**真机档** (a)(b)(c)(g)、**登记档** (d)、**门读数档** (e)(f) | 各自的真机判据沿用 §7.2/§7.3 原文不重述；(e)(f) 直接取 `android_apk.sh` 的 stdout（Task 14 那一发的 `/tmp/m3c-debug-gate.txt`） | （待填） |
| U68 | release 产物上混淆没有打断反射派发：**四条同绿**才算过——前台服务在、新消息通知出得来、「另存」能用、分享进来能用；任一静默失效即红 | release APK 装机，四条各取一发读数；判据与 U56/U57 同源不重述 | （待填） |
| U69 | §7.3(h)「进包」复验：手机退圈后 Mac 侧名单里那条**消失**，不再是「仍在圈内·不在线」 | Mac 界面 + `osctl peers` 各一发（`osctl peers` 会起临时 Osnet，**不与常驻 serve 同跑**）；两份读数并排进归档 | （待填） |

**取证过滤器（§7.1 那张表的增列）**：本轮多两个 tag——`oschat-share`（`SharePlugin` 的 intake 与拒收）与
`oschat-service`（§7.3(g) 落码后它**第一次**有 call site，今天以前恒 0 行）。所以装机那一发是四条：

```bash
adb logcat -c
adb logcat -s oschat:V oschat-platform:V oschat-service:V oschat-share:V \
  > docs/superpowers/capture/m3c-android-distribution-<日期>/logcat.txt &
```

**红线复述**（spec §8，本轮无一放松）：分享的**内容**不进日志——`oschat-share` 那一格里只有 `files=<条数> bytes=<总数>`；
文件名净化后才拼路径（`ShareRules.safeName`），原始 `displayName` 不落日志；MediaStore 与另存的两条路都不带原文异常；
keystore 口令、`keystore.properties` 内容、`env` 值一律不进读数与截图。
```

- [ ] **Step 5: 尾巴登记（不修，只记账）**

在同一次提交的信息里、或 §8 末尾一行，把这两条登记给**下一档**（都不值得为它们多开一次重编）：
1. `crates/osnet` 里「仍在名单、只是离线不答」那条成员的 `rtt_ms` 要不要改成 `rtt=-`——§7.3(h) 结尾那句「归用户裁定」还没裁；
2. `project-oschat-design-decisions` 那条 memory 仍写「M3b 只剩 U57」，与本档之后的 U 序列不符，收尾时刷新。

- [ ] **Step 6: Commit**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
git add docs/superpowers/specs/2026-10-16-m3c-android-distribution-design.md docs/superpowers/m3-acceptance.md
git commit -m "docs(m3c): 分发面 U62–U69 成文 + §7.3 八格逐条状态 + spec 两处口径按实测复量（apksigner 标签、R8 那一格的答案）"
```

---

### Task 16: 装机与真机回归 —— U62–U69 逐条判定 + 归档

**Files:**
- Create: `docs/superpowers/capture/m3c-android-distribution-<日期>/`（`gate.txt`、`release-gate.txt`、`logcat.txt`、`device-round-readouts.txt`、若干 png）
- Modify: `docs/superpowers/m3-acceptance.md` §8 的判定栏（`（待填）` → 判定或「装机顺延」）

**Interfaces:**
- Consumes: Task 14 的 debug APK、Task 13 的 release APK、Task 15 成文的 §8 判据表。
- Produces: 本档的最终验收事实。回填之后没有下一格欠账——欠的一律进 §9 新登记，不留在判定栏里空着。

**这一发的两条纪律（先读，它们决定每一步的形状）**：
1. **设备不在手就登记「装机顺延」，不写 FAIL、也不写 PASS**（§7.2 的口径，用户 2026-10-16 那句「优先 usb 调试，电脑端的可以慢慢跑」不改变这条）。USB 断了就把已取到的读数落盘、把剩下的步骤留成清单，不许凭记忆补。
2. **归档里不写设备序列号**（本轮红线）。`adb devices` 的输出**不进**任何归档文件——要证明「装着」就写 `adb shell settings get secure …` 之外的、不含序列号的读数；需要指代设备时写「本机（序列号不归档）」。

- [ ] **Step 1: 建归档目录 + 先落两份门读数**

```bash
cd /Users/alleyfrost/projects/apps/os-chat
OUT=docs/superpowers/capture/m3c-android-distribution-$(date +%F)
mkdir -p "$OUT"
cp /tmp/m3c-debug-gate.txt "$OUT/gate.txt"
cp /tmp/m3c-release-1.txt "$OUT/release-gate.txt" 2>/dev/null || echo "（release 门读数没落在 /tmp——从 ledger 里那几行手抄，别重跑门）"
grep -c $'\n' "$OUT/gate.txt" >/dev/null 2>&1 || true
grep -nE 'ANDROID_SERIAL|emulator|序列号' "$OUT/gate.txt" "$OUT/release-gate.txt" || echo "两份门读数里没有序列号字样 ok"
```

（门本身不打 `adb devices`，这一格是**复核**不是假设——`grep` 有命中就把那一行删掉再往下走。）

- [ ] **Step 2: 装机（debug 那发；程序沿用 §7.0 的形状）**

```bash
adb devices            # 输出只用来判「在不在」，绝不写进归档
adb install -r crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
adb shell am start -n com.oschat.app/.MainActivity
```

Expected: `Success`；`am start` 把 app 拉回前台。`INSTALL_FAILED_*` 把全文贴进判定栏（1.2G 整文件传输一两分钟起步，慢不等于卡死）。

- [ ] **Step 3: 取证窗口（四条 tag，§8 那张增列表）**

```bash
adb logcat -c
adb logcat -s oschat:V oschat-platform:V oschat-service:V oschat-share:V > "$OUT/logcat.txt" &
```

**把这个后台 pid 记进 ledger**，Step 8 收探针时 kill 它——logcat 缓冲在设备上只留 ~78s（§7.0 U56 那发的教训），**先起窗口再操作**，事后 `-d` 取不到就是一发无效。

- [ ] **Step 4: U62 / U63 / U64 —— 分享入向的三发（人要出场）**

- **U62（正跑要人）**：手机上打开系统「文件」，选一个 PDF → 分享 → oschat → 界面上出现「要发给谁」→ 点 Mac 那一格 → Mac 侧核收：

  ```bash
  ./target/debug/osctl inbox        # 收件条目出现，size 与手机侧那发 oschat-share 日志的 bytes 对得上
  ```

  手机侧取证锚：`$OUT/logcat.txt` 里那一行 `oschat-share: share intake files=1 bytes=<N>`——**只有条数与总字节，没有文件名也没有内容**（spec §8 红线；这条本身就是 U62 判据的一部分，看到了文件名/正文就是红）。
  兜底复现（人不便时，`am start` 那一发带的是真 URI，读得到才判）：

  ```bash
  adb shell am start -a android.intent.action.SEND -t application/pdf \
    --esa android.intent.extra_stream <content:// URI> -n com.oschat.app/.MainActivity
  ```

  （**注**：`--es android.intent.extra_stream <uri>` 那一发 spec §7 表里写的是单值形；`EXTRA_STREAM` 实际是 `Parcelable[]`，`am` 侧要 `--esa`。这一格以真机读数为准，两形都试一次并把成立那形写进判定栏。）

- **U63（热启动）**：oschat 已在后台（不划掉）→ 分享一段文本 → 同样出现「要发给谁」。佐证进程没换：

  ```bash
  adb shell pidof com.oschat.app     # 前后同一个 pid
  ```

- **U64（冷启动）**：`adb shell am force-stop com.oschat.app` → 从分享面板走一发 → 意图**仍在**（走的是 Kotlin 挂起槽 + JS 起来后那一次 `pending_share()`，不是轮询）。
  这一发的判据形状是「app 从零起到面板出现，那一条分享在」；若面板出现但**内容空**，先查 `main.js` 里 `window.__oschatShare` 的注入是否早于 `store.start()`（Task 8 Step 4 那一条），再判红。

- [ ] **Step 5: U65 —— MediaStore 另存两条写路**

手机上收件箱点一条文件 → 「存到手机」→ 提示「已存到系统「下载」」。取落点（这台是 API 31 ⇒ `placementFor` 走 `downloads` 那一支）：

```bash
adb shell content query --uri content://media/external/downloads --projection _display_name:_size:_data 2>&1 | grep -i oschat | tail -5
adb shell ls -l /storage/emulated/0/Download/oschat/
```

Expected: 「目录 + 文件名 + size」三列齐，进 `$OUT/device-round-readouts.txt`。
若 `content query` 在厂商 ROM 上不给读（华为这台有过先例）：退到 `adb shell ls -l /storage/emulated/0/Download/oschat/` 那一发为准，把「query 不可用」登记成读数限制，**不判 FAIL**（spec §9 风险表第 3 行同族）。

- [ ] **Step 6: U66 / U68 —— release APK 那一发**

```bash
REL_APK=$(ls crates/app/gen/android/app/build/outputs/apk/universal/release/*.apk)
APKSIGNER=$(ls "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
. "$HOME/.zshenv"
"$APKSIGNER" verify --print-certs "$REL_APK" | grep -i 'SHA-256' | tail -2
"$APKSIGNER" verify --print-certs crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk | grep -i 'SHA-256' | tail -2
adb install -r "$REL_APK"      # 预期：**被拒**，报签名不符——这一发拒了才是 U66 绿
```

- **U66 判据**：两份指纹**不同**（release 用我们的 keystore、debug 用 Android 默认 debug keystore）+ `adb install -r` 那条报错文案（预期 `INSTALL_FAILED_UPDATE_INCOMPATIBLE`）+ 卸掉 debug 版后 `adb install "$REL_APK"` 装得上。
  **先跟用户确认再卸载生产装机**（`adb uninstall` 会把圈与收件箱一起带走，那是真丢数据）——这一格是本轮唯一一处**破坏性动作**，不许自动做。
- **U68 判据（四条同绿才算过，spec §6.4）**：release 装机后各取一发——
  ```bash
  adb shell dumpsys activity services com.oschat.app | grep -c KeepAliveService   # 1：前台服务在（setKeepAlive 活着）
  ```
  ② 新消息通知出得来（Mac 侧 `osctl send` 一条，`dumpsys notification | grep -c oschat` 加一）；
  ③「存到手机」能用（Step 5 那一发在 release 包上重走）；④ 分享进来能用（Step 4 的 U62 在 release 包上重走一发）。
  **任一静默失效 = 反射派发被 R8 打断**（编译与门都不会报），修法是把 `proguard-rules.pro` 那四条按报错调细（spec §6.4「不假设语法有效」那句），调完重跑 release 门——**那一发不叫重编 debug 门**，release 侧可以重跑，debug 那发预算已经花在 Task 14。

- [ ] **Step 7: U67 / U69 —— §7.3 同车与幽灵成员的复验**

- **U67 真机档 (a)(b)(c)(g)**：
  ```bash
  adb shell am force-stop com.oschat.app
  adb shell am start-foreground-service -n com.oschat.app/.KeepAliveService   # 空 intent 那一发的模拟：不许建通知、自己停
  adb shell dumpsys notification | grep -c 正在维持圈子连接                     # 期望 0（谎报没了）
  adb shell dumpsys activity services com.oschat.app | grep -c KeepAliveService # 期望 0
  ```
  (b) 那一发：把 app 划到后台再回前台，`$OUT/logcat.txt` 里应出现 `oschat-service: foreground up` 这一发（第二次起）——它是回前台重发 `set_keep_alive(desired)` 的落点证据。(c) 无独立真机读数（服务在跑就等于键名对），由 Task 10 的字节钉测担保。(g) 就是 `oschat-service` 那两行**真的存在**——这一格在 M3b 是恒 0 行，本档第一次有 call site。
  **⚠ 这一发的 `start-foreground-service` 在 API 31 上可能被拒**（Android 12 起后台起前台服务受限）；拒的话读数记成「拒」，(a) 的 null-intent 分支由**代码形状 + 门内不崩**担保，别硬凑一条绿。
- **U67 门读数档 (e)(f)**：直接取 `"$OUT/gate.txt"` 的三行——④ 段的 `<service> 元素总量断言：共 1 条（应为 1）` 与 `intent-filter 总量读数：共 N 条`（(e) 的 `tags.length` 断言在场，且总量读数在**绿**的那侧看得见），加末行 `M3 APK GATE PASS: 五步全绿（真机验收 U48–U69 …）`（(f) 两处括注已换口径）。
- **U67 登记档 (d)**：装机是 API 31，`POST_NOTIFICATIONS` 那一支不触发 ⇒ **按 §7.2 的 L-4 口径登记为「不判」**，不许写 PASS。
- **U69（幽灵成员进包）**：手机点「退出圈子」→ Mac 侧两条读数并排：
  ```bash
  ./target/debug/osctl peers --wait 15     # 表头之下不该再有那条 dev-2
  ```
  加上 Mac 界面成员列表与顶栏「在线 x/y」的分母。取证卫生（沿用 M3b 那一轮）：**`osctl peers` 与常驻 serve 不同跑**，探针圈收干净。

- [ ] **Step 8: 收探针 + 读数落盘**

```bash
kill %1 2>/dev/null || true          # Step 3 那条 logcat 后台行（pid 在 ledger 里，按它 kill）
adb forward --remove tcp:9222 2>/dev/null || true
bash scripts/m3/narrow_viewport.sh OUT_DIR="$OUT" 2>&1 | tail -8   # M3b §6 第 8 项那格的回归读数，本轮同车带上
grep -nE 'oschat-share|oschat-service' "$OUT/logcat.txt" | tail -20
```

Expected: 窄屏门绿（本轮改了 `glass.css`，这一发就是它的真机复量）；`logcat.txt` 里 `oschat-share` / `oschat-service` **各有命中行**（恒 0 行不等于抓到干净——本档的 (g) 就是这么登记的）。读数全文进 `$OUT/device-round-readouts.txt`，含探针圈的收尾记录（「探针圈必须收干净」这条）。

- [ ] **Step 9: 回填 §8 判定栏 + Commit**

每格只写三种之一：**通过**（带读数与归档文件名）/ **不通过**（带全文报错，不缩写）/ **装机顺延（USB 不在手，已取读数见 …）**。
不许留空、不许写 FAIL/PASS 之外的第四种。

```bash
cd /Users/alleyfrost/projects/apps/os-chat
grep -rn 'emulator\|ANDROID_SERIAL' "$OUT" || echo "归档里没有序列号字样 ok"
git add docs/superpowers/capture/m3c-android-distribution-$(date +%F) docs/superpowers/m3-acceptance.md
git commit -m "test(m3c): 装机 U62–U69 判定与归档——分享入向三发、MediaStore 落点、release 签名与 R8 四条同绿、§7.3 八格复验"
```

---

## Self-review（写完全文之后跑的那一遍，逐条给答案，不许空跑）

- [ ] **Spec 覆盖**：spec §2.1/§3（分享入向）→ Task 5、6、7、8；§4（另存出向）→ Task 2、3、4；§5（manifest 与权限净增量 = 一条 filter、零条权限）→ Task 6、12；§6.1–6.4（release 构建与混淆）→ Task 11、13、16 的 U66/U68；§6.5（§7.3 八格同车）→ Task 9、10、12、14、16；§7（门的同步与验收）→ Task 12、13、14、15、16；§8（安全）→ Global Constraints 逐条 + Task 11 的红线块 + Task 16 纪律 2；§9（风险）→ Task 6（挂起槽）、5（读不到即固定人话）、2/16（厂商 ROM 落点读数）、11（换 keystore 的门）、16（装机顺延那条纪律）、5/§9 末（`filesDir/oschat-share/` 不清理 = 登记为限制，**本档不修**）；§10（文件清单）→ 逐行对得上，两处**形状偏离**已各在自己的任务里写明理由：`SharePluginTest.kt` 拆成 `ShareRules.kt`+`ShareRulesTest.kt`（Task 1），`PlatformPlugin.kt` 的 `@Keep` 落在 Task 11 而非 Task 10。
- [ ] **占位符扫描**：`grep -nE 'TBD|TODO|待定|类似 Task|适当的|酌情|（此处）|<#|xx#' docs/superpowers/plans/2026-10-16-m3c-android-distribution.md` → 应当只命中「不承诺自动清理」那一类**登记**句与 spec 引文里的字样；命中在实现步就当场补内容。
- [ ] **类型一致性**：`normalizeShare` / `shareArrived` / `shareSend` / `dismissShare`（Task 7 定义 ↔ Task 8 的 `store.shareArrived` 调用）；`saveToMedia` 三处（Task 4 `ipc.js` 的方法名 ↔ `store.saveToMedia(id, onPlaced)` ↔ `Conversation.vue` 的调用）；`save_media_*` 四个常量（Task 3 ↔ Task 6 的 `take_pending_share` 失败文案）；Kotlin 侧 `ShareRules.safeName/storedName/disambiguate/kindOf/joinedText`（Task 1 定义 ↔ Task 2/5 调用）与 `SaveRules.placementFor/PLACEMENT_*`（Task 2 ↔ Task 3 的查表文案）；Rust 侧 `platform::share_init/take_pending_share/save_to_media`（Task 3/6 ↔ Task 6 的 builder 接线）。
- [ ] **重编预算自洽**：Task 1→14、2→14、5→14、9→14、10→14、12→14 六处动进包代码的任务都明写「本步不重编 APK」，只有 Task 14 一发 debug 重编 + Task 13 一发 release 构建。Global Constraints 那条已按这个编号写成「一次合法 debug 重编集中在 Task 14」，并明写 Task 13 的 release 构建**不占**那一发预算（spec §6 要的正是那个产物）。
- [ ] **门依赖自洽**：没有任何一步在构建之前读 `build/intermediates/**` 的产物（Task 12 Step 2 读的是**上一档留下的陈旧那一份**，并且它的红被明写为「不在本任务修」）。

## Execution handoff

计划已成文。**两种执行方式**：

1. **Subagent-Driven（推荐）**——每个任务派一发新的子代理实现、任务之间做评审门，迭代快。
2. **Inline Execution**——在本会话里按 `superpowers:executing-plans` 逐批执行，带检查点自审。

（用户 2026-10-16 的 standing 指令是「自己写计划自审自己实现」⇒ 本轮按 **1** 走，且不再回来问；
只有四类事停下来问：不可逆/破坏性动作（Task 16 Step 6 那处 `adb uninstall` 就是这一类）、安全敏感动作、
越过本 worktree 副作用、计划烂到所有前路都是猜。）
