// M4e 发件暂存的纯判据：不 import 任何 Android 类，因此能在 JVM 单测里跑（同 ShareRules 的口径）。
package com.oschat.app

object SendRules {
  // 与 Rust 侧 platform.rs 的 send_staging_dir(data_dir) = data_dir.join("send") 是同一个字面量。
  const val STAGING_DIR_NAME = "send"

  // dir 的门（沿用 saveToMedia 那条纪律）：@Command 从 WebView 反射派发，Tauri v2 mobile 不 ACL
  // 门控本地插件命令 ⇒ 页面 JS 能带任意 dir 调 stageForSend，把字节写到应用私有目录里任何地方——
  // 包括 oschat.toml 与存明文圈子密钥的库文件所在的那一层。
  // 等值而不是前缀：Rust 只发 <dataDir>/send 这一串，所以深一层（<root>/send/nested）、
  // 同前缀不同目录（<root>/send-evil，SaveRules.isInboxBlob 里「blobs-evil 不是 blobs」的同一教训）
  // 与别人的根下的 send 一律拒。两个入参都已 canonicalize，故 `..` 不可能出现。
  fun isSendStaging(canonicalDir: String, canonicalRoot: String): Boolean =
    canonicalDir == "$canonicalRoot/$STAGING_DIR_NAME"

  // 与 platform.rs 的 is_content_uri 同判据（只有小写 `content://` 前缀）。
  // Rust 先按它分流才会调这条命令，这道门不建立在「上游一定干净」上。
  fun isContentUri(raw: String): Boolean = raw.startsWith("content://")
}
