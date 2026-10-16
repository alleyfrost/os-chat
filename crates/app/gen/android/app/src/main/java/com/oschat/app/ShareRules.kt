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
