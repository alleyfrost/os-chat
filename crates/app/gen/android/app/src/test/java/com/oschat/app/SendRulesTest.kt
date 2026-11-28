package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SendRulesTest {
  @Test
  fun stagingDirNameIsTheProtocolWithRustSendStagingDir() {
    // Rust 侧 platform.rs 的 send_staging_dir 拼的是 data_dir.join("send")。
    // 这一串是 Kotlin↔Rust 之间又一个协议字面量（SaveRules 的 placement 是前例），两侧各拼一次就是两张表。
    assertEquals("send", SendRules.STAGING_DIR_NAME)
  }

  @Test
  fun sendStagingAcceptsExactlyTheSendChildOfTheRoot() {
    val root = "/data/user/0/com.oschat.app"
    assertTrue(SendRules.isSendStaging("$root/send", root))
    // 等值而不是前缀：根自己、以及任何更深一层都不算这条命令的落点。
    assertFalse(SendRules.isSendStaging(root, root))
    assertFalse(SendRules.isSendStaging("$root/send/nested", root))
    // 同前缀不同目录——SaveRules.isInboxBlob 里「blobs-evil 不是 blobs」那条教训的同一形状。
    assertFalse(SendRules.isSendStaging("$root/send-evil", root))
    // 别的包名下的 send：门不认别人的目录。
    assertFalse(SendRules.isSendStaging("/data/user/0/com.other.app/send", root))
  }

  @Test
  fun contentSchemeGateMirrorsTheRustPrefixCheck() {
    // 与 platform.rs 的 is_content_uri 同判据：只认小写 `content://` 前缀。
    // Rust 先用它分流，Kotlin 这道门不建立在「上游一定干净」上（saveToMedia 的 src 门同一条纪律）。
    assertTrue(SendRules.isContentUri("content://media/external/images/media/1"))
    assertFalse(SendRules.isContentUri("file:///data/user/0/com.oschat.app/oschat.toml"))
    assertFalse(SendRules.isContentUri("/data/user/0/com.oschat.app/oschat.toml"))
    // 两侧都跑在字符串上，必须逐字节一致——判据大小写敏感，不能一边放宽一边收紧。
    assertFalse(SendRules.isContentUri("Content://media/external/images/media/1"))
    assertFalse(SendRules.isContentUri("content:/media/1"))
    assertFalse(SendRules.isContentUri(""))
  }
}
