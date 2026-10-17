package com.oschat.app

import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

// 载荷用匿名 Any 实例：这条槽判的是**引用同一性**，与载荷类型无关；
// 用 JSONObject 会把测试绑到 mockable android.jar 的桩上（本地单元测试里 org.json 全是会抛 Stub! 的桩）。
class ShareSlotTest {
  @Test
  fun putThenPeekReturnsTheSameInstance() {
    val slot = ShareSlot<Any>()
    val a = Any()
    slot.put(a)
    assertSame(a, slot.peek())
  }

  @Test
  fun clearIfSameClearsOnlyThePayloadItWasGiven() {
    val slot = ShareSlot<Any>()
    val a = Any()
    slot.put(a)
    assertTrue(slot.clearIfSame(a))
    assertNull(slot.peek())
  }

  @Test
  fun lateAckDoesNotSwallowTheNewerIntent() {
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

  @Test
  fun takeReturnsOnceThenEmpty() {
    val slot = ShareSlot<Any>()
    val a = Any()
    slot.put(a)
    assertSame(a, slot.take())
    assertNull(slot.peek())
    assertNull(slot.take())
  }
}
