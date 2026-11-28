package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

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

  // 终评 Important-1：`if (pending !== payload) return false; pending = null` 是**读到—比对—清位 三步**，
  // @Volatile 只给可见性、不给原子性。两条 ack 路（`SharePlugin.deliver` 的 JS 回调、
  // `SharePlugin.takePendingShare` 这条命令）与槽的写入方（M4f 起在 oschat-io 线程 put/peek）
  // 分属不同线程，拿着**同一个** payload
  // 同时进 clearIfSame/take：两边都在清位前读到 pending===payload ⇒ 两个都返回 true，同一发分享被 ack 两次。
  //
  // 为什么八条线程要先在 volatile 上热自旋再开锤：线程**启动**本身是串行的（每条几十微秒），
  // 先起来的那条早就把槽清了，后面几条进来只能读到 null——实测「八条直接开锤」连跑六次全绿，
  // 那种绿没测到任何东西。自旋等发令把八条线程钉在同一条指令上，主线程一改号它们同时冲进
  // 读—比—清，交错才打得出来。
  // 修复后 hits **恒等于 1**：compareAndSet 是原子的，第一个把 payload 换成 null 的人赢，其余全败；
  // 修复前它撞得出 >1。这条钉的是「一次交付」这个契约，不是运气。
  @Test
  fun concurrentClearIfSameDeliversThePayloadExactlyOnce() {
    val slot = ShareSlot<Any>()
    val payload = Any()
    slot.put(payload)
    val hits = AtomicInteger(0)
    val ready = AtomicInteger(0)
    val go = AtomicInteger(0)
    val ack = Runnable {
      ready.incrementAndGet()
      spinUntil({ go.get() == 1 }, "等发令")
      repeat(100_000) { if (slot.clearIfSame(payload)) hits.incrementAndGet() }
    }
    val threads = (1..8).map { Thread(ack) }
    threads.forEach { it.start() }
    spinUntil({ ready.get() == 8 }, "等八条线程都进到自旋点")
    go.set(1)
    threads.forEach { it.join() }
    assertEquals("clearIfSame 的比与清必须是原子的一步：${hits.get()} 个线程都说自己清掉了同一发", 1, hits.get())
  }

  // take() 原来靠 @Synchronized 保「不重发」。改成 AtomicReference 后这条必须继续成立：
  // 八条线程并发 take 同一发，只有一个人拿到载荷，其余拿到 null。同一套自旋发令。
  @Test
  fun concurrentTakeDeliversThePayloadExactlyOnce() {
    val slot = ShareSlot<Any>()
    slot.put(Any())
    val winners = AtomicInteger(0)
    val ready = AtomicInteger(0)
    val go = AtomicInteger(0)
    val ack = Runnable {
      ready.incrementAndGet()
      spinUntil({ go.get() == 1 }, "等发令")
      repeat(100_000) { if (slot.take() != null) winners.incrementAndGet() }
    }
    val threads = (1..8).map { Thread(ack) }
    threads.forEach { it.start() }
    spinUntil({ ready.get() == 8 }, "等八条线程都进到自旋点")
    go.set(1)
    threads.forEach { it.join() }
    assertEquals("take 把同一发交出去过 ${winners.get()} 次", 1, winners.get())
  }
}

// 自旋等条件成立——并发测试的骨架，不是被测判据：超时意味着测试自己没把线程凑齐，直接抛。
// 上限 4e9 次空转实测约 6.5 秒（窄复评 F6：原注释写「约一秒」是我没量就猜的），因为「八条线程都进到自旋点」
// 这件事本身要等 OS 把核分给它们；真到上限说明测试自己坏了，抛出来比无限等下去有用。
private fun spinUntil(passed: () -> Boolean, what: String) {
  var spins = 0L
  while (!passed()) {
    if (++spins > 4_000_000_000L) throw IllegalStateException("自旋超时：$what")
  }
}
