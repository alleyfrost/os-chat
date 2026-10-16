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
  }
}
