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
