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

  // src 的门（Task 2 评审 Important #1）：@Command 从 WebView 反射派发，Tauri v2 mobile 不 ACL
  // 门控本地插件命令 ⇒ 页面 JS 能带任意路径调 saveToMedia。门只认收件库 blob 的唯一形状
  // <root>/blobs/<id>/<name>（ossshare store.rs:224 blob_path 是全仓唯一拼这串的地方），
  // 其余一律拒——oschat.toml 与存明文圈子密钥的库文件都住在根上，不能被拷进公共 Download 目录。
  // 纯谓词：两个入参都已 canonicalize（故 `..` 不可能出现），函数内不碰文件系统、只用 `/` 分隔
  // （Android only）。前缀必须带尾斜杠按整分量切割——`blobs-evil/` 共享 `blobs` 前缀但不是 blobs
  // （commands.rs:673「同前缀不同目录不能被误杀」的反向教训）。
  fun isInboxBlob(canonicalPath: String, canonicalRoot: String): Boolean {
    val prefix = "$canonicalRoot/blobs/"
    if (!canonicalPath.startsWith(prefix)) return false
    // blobs/ 之后必须恰好剩 <id>/<name> 两个非空分量（相对根共三段），不深不浅。
    val components = canonicalPath.substring(prefix.length).split('/')
    return components.size == 2 && components.all { it.isNotEmpty() }
  }
}
