package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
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
    // 期望值是 4 个点：safeName 只删不增，"../../passwd" 里的 2 个斜杠没了、4 个点留下（brief 原文写 8 个是笔误，见 ledger 裁定）。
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
    // */* 是 buildPayload 的 else 分支唯一的真实入口，那一支今天零覆盖（Task 1 评审裁定）。
    assertEquals("none", ShareRules.kindOf("*/*", true))
  }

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

  @Test
  fun capBytesTrimsByUtf8BytesNotCharsAndKeepsTheExtension() {
    // MAX_NAME 数的是 UTF-16 char，文件系统数的是 UTF-8 字节（单个路径分量上限 255）。
    // 120 个 CJK 字能到 360 字节，disambiguate 追加 "-N" 只会更长 ⇒ 写侧落盘前按字节再削一次。
    assertEquals(200, ShareRules.MAX_NAME_BYTES)
    val cjk = "报告文件".repeat(ShareRules.MAX_NAME / 4) + ".txt"
    assertEquals(364, cjk.toByteArray(Charsets.UTF_8).size)
    val capped = ShareRules.capBytes(cjk)
    assertTrue(capped.toByteArray(Charsets.UTF_8).size <= ShareRules.MAX_NAME_BYTES)
    // 削的是茎名不是扩展名。
    assertTrue(capped.endsWith(".txt"))
    // 只删不增：削完的茎名仍是原茎名的前缀，且字母数字没被削没。
    assertTrue(cjk.startsWith(capped.removeSuffix(".txt")))
    assertTrue(capped.any { it.isLetterOrDigit() })
    // 无扩展名的超长名同样封顶（ASCII 下字节数 == char 数）。
    val plain = ShareRules.capBytes("x".repeat(300))
    assertEquals(ShareRules.MAX_NAME_BYTES, plain.toByteArray(Charsets.UTF_8).size)
    // 代理对不许劈开：削完剩下的必须是完整 emoji，不是半个字符。
    assertEquals("🙂".repeat(ShareRules.MAX_NAME_BYTES / 4), ShareRules.capBytes("🙂".repeat(100)))
    // 本来就在上限内的名字原样通过。
    assertEquals("报告.txt", ShareRules.capBytes("报告.txt"))
  }

  @Test
  fun staleStagingKeepsWhatTheCurrentPayloadReferences() {
    val existing = listOf("a.pdf" to 0L, "b.pdf" to 0L)
    assertEquals(emptyList<String>(),
      ShareRules.staleStaging(existing, setOf("a.pdf", "b.pdf"), nowMs = 10_000L, ttlMs = 60_000L))
  }

  @Test
  fun staleStagingDeletesUnreferencedOnlyAfterTheTtl() {
    // TTL 内**不删**：上一发还没发出去、Rust 可能正读着那两个字节（发送是异步的，删了就是一发失败）。
    assertEquals(emptyList<String>(),
      ShareRules.staleStaging(listOf("old.pdf" to 9_000L), emptySet(), nowMs = 10_000L, ttlMs = 60_000L))
    // 70_000 - 9_000 = 61_000 > 60_000 才算老过 TTL（10_000 那一发差 1_000 毫秒，仍在窗内）。
    assertEquals(listOf("old.pdf"),
      ShareRules.staleStaging(listOf("old.pdf" to 9_000L), emptySet(), nowMs = 70_000L, ttlMs = 60_000L))
  }

  @Test
  fun staleStagingDeletesOldUnreferencedEvenWhenSomethingElseIsKept() {
    val existing = listOf("keep.pdf" to 60_000L, "junk.pdf" to 0L)
    assertEquals(listOf("junk.pdf"),
      ShareRules.staleStaging(existing, setOf("keep.pdf"), nowMs = 61_000L, ttlMs = 60_000L))
  }

  @Test
  fun staleStagingTreatsUnreadableMtimeAsExpired() {
    // lastModified() 对不存在的文件返回 0——0 必须落进「比现在老」那一档，不能因为读不到就永久留着。
    assertEquals(listOf("ghost.pdf"),
      ShareRules.staleStaging(listOf("ghost.pdf" to 0L), emptySet(), nowMs = 61_000L, ttlMs = 60_000L))
  }
}
