// M3c 分享入向的纯判据（spec §5.2）：不 import 任何 Android 类，因此能在 JVM 单测里跑。
// safeName 的策略是白名单丢弃，不是拒绝——净化后不可能含路径分隔符，拼接即安全。
package com.oschat.app

object ShareRules {
  const val MAX_NAME = 120

  // 字节口径的上限（Task 1 评审裁定）：MAX_NAME 数的是 UTF-16 char，而文件系统给单个路径分量的
  // 上限是 255 UTF-8 字节——120 个 CJK 字能到 360 字节，disambiguate 追加 "-N" 只会更长。
  // 200 = 255 减去 "-N" 后缀与扩展名的余量。净化归 safeName，字节封顶归写侧（两条写路 + Task 5 共用）。
  const val MAX_NAME_BYTES = 200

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

  // 暂存目录的有界清理：只删「本次载荷不引用、且老于 TTL」的那些。
  // 为什么不立刻删非引用的：发送是异步的——上一发还躺在输入框里、Rust 可能正读同一批字节，
  // 收了新分享就把旧的清掉会直接制造一次失败发送。TTL 是这条时间窗的显式上界。
  // 磁盘与时间都由调用方交进来：这条判据要能在 JVM 单测里跑（同本文件头部那条口径）。
  fun staleStaging(existing: List<Pair<String, Long>>, keep: Set<String>, nowMs: Long, ttlMs: Long): List<String> =
    existing.filter { (name, mtime) -> name !in keep && nowMs - mtime > ttlMs }.map { it.first }

  // 按 UTF-8 字节封顶：只删不增、从头保留，逐个码点走（所以绝不让代理对劈成半个字符）。
  // 尾扩展名要保住——削的是茎名，不是 ".txt"；扩展名自己就超上限（或吃掉整个预算）时退化成整串截断。
  // 保留的是名字的头部，所以原名头部的字母数字不会因封顶而丢（safeName 已把内容放在最前）。
  fun capBytes(name: String, limit: Int = MAX_NAME_BYTES): String {
    if (utf8Length(name) <= limit) return name
    val dot = name.lastIndexOf('.')
    val ext = if (dot > 0) name.substring(dot) else ""
    val extBytes = utf8Length(ext)
    if (ext.isNotEmpty() && extBytes < limit) {
      return bytePrefix(name.substring(0, dot), limit - extBytes) + ext
    }
    return bytePrefix(name, limit)
  }

  // 码点累加而不是 char 累加：多字节字符要么整留要么整去，不留半个字符（劈开的代理对）在名字里。
  private fun bytePrefix(value: String, limit: Int): String {
    val out = StringBuilder()
    var used = 0
    var i = 0
    while (i < value.length) {
      val codePoint = value.codePointAt(i)
      val size = utf8Size(codePoint)
      if (used + size > limit) break
      out.appendCodePoint(codePoint)
      used += size
      i += Character.charCount(codePoint)
    }
    return out.toString()
  }

  // 与 bytePrefix 共用同一张 utf8Size 表：两处「多少字节」的口径必须一致，否则封顶判据会漂。
  private fun utf8Length(value: String): Int {
    var total = 0
    var i = 0
    while (i < value.length) {
      val codePoint = value.codePointAt(i)
      total += utf8Size(codePoint)
      i += Character.charCount(codePoint)
    }
    return total
  }

  private fun utf8Size(codePoint: Int): Int = when {
    codePoint < 0x80 -> 1
    codePoint < 0x800 -> 2
    codePoint < 0x10000 -> 3
    else -> 4
  }

  // EXTRA_TEXT（无流）与 EXTRA_STREAM（有流）的分工：
  // 有流时 mime 缺失或 `*/*` 一律判 none（不猜，整批丢弃）；text/* 归 text，其余归 files。
  // 无流时只可能是文本；给了非文本 mime 说明调用方传错了，判 none 而不是假装能发。
  // 返回值集合钉死为 "text" | "files" | "none"——跨语言契约（Task 5 的 buildPayload 按字面量分支），不能只由注释暗示。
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
}
