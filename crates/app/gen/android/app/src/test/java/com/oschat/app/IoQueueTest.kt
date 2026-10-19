package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

// M4f 的可测核心：队列本身。插件里那些 `contentResolver` 查询与 `copyTo` 要搬进来的就是这条队列，
// 而「搬离主线程」这件事在 JVM 单测里能钉的，是这条队列给的三条保证——
// 另一条保证（真机上不再 Skipped frames）只能装机测，登记在 m3-acceptance 的 U96。
// 这里不碰 android.util.Log：本地单测跑在 mockable android.jar 的桩上，Log 的每个方法都抛 Stub!，
// 所以失败口由构造参数注入（同 ShareSlotTest 把载荷换成匿名 Any 的那条理由）。
class IoQueueTest {
  // 三条保证的第一条：任务不在提交线程上跑。今天的全部缺陷正是「字节在主线程上搬」，
  // 提交线程（插件命令的派发线程 = UI 线程）必须立刻返回。
  @Test
  fun runsTheTaskOnItsWorkerThreadNotTheCaller() {
    val q = IoQueue { }
    val seen = CountDownLatch(1)
    val name = StringBuilder()
    q.run {
      name.append(Thread.currentThread().name)
      seen.countDown()
    }
    assertTrue(awake(seen))
    assertEquals(IoQueue.THREAD_NAME, name.toString())
    assertNotEquals(Thread.currentThread().name, name.toString())
  }

  // 第二条：按提交顺序一个接一个。重名净化（`dir.list()` 起步 → disambiguate）靠的就是这条：
  // 读名单和写文件之间不插进别人，两条同名附件才不会撞进同一个目标、把上一发的字节顶掉。
  // 并发那条写路（新池、并行提交）会把顺序打散，这里 64 发按序 append 就是它的判据。
  @Test
  fun keepsSubmissionOrderAcrossSixtyFourTasks() {
    val q = IoQueue { }
    val done = CountDownLatch(64)
    val order = CopyOnWriteArrayList<Int>()
    for (i in 0 until 64) {
      q.run {
        order.add(i)
        done.countDown()
      }
    }
    assertTrue(awake(done))
    assertEquals((0 until 64).toList(), order.toList())
  }

  // 第三条：任何时刻最多一条在跑。与上一条合起来才是「串行」——只按序开始、却允许两条同时搬字节，
  // 两条大文件会抢同一条磁盘带宽，那份内存与延迟的账就没人认了。
  @Test
  fun neverRunsTwoTasksAtTheSameTime() {
    val q = IoQueue { }
    val active = AtomicInteger(0)
    val peak = AtomicInteger(0)
    val done = CountDownLatch(32)
    repeat(32) {
      q.run {
        val now = active.incrementAndGet()
        peak.accumulateAndGet(now) { a, b -> if (a > b) a else b }
        Thread.sleep(1)
        active.decrementAndGet()
        done.countDown()
      }
    }
    assertTrue(awake(done))
    assertEquals("同时跑着 ${peak.get()} 条任务", 1, peak.get())
  }

  // 第四条是安全网：任务抛出来时必须交给 onFailure，绝不许把它送出去。
  // 子线程上的未捕获异常在 Android 走的是默认 UncaughtExceptionHandler = AndroidRuntime，
  // 那条路是**整个进程挂掉**，不是只有这一次失败。所以这条不是洁癖：一次拷贝的异常不能换成一次崩溃，
  // 而且队列得活着——后面还有别的发件等着它。
  @Test
  fun reportsTheFailureAndKeepsTheQueueAlive() {
    val got = CopyOnWriteArrayList<String>()
    val q = IoQueue { e -> got.add(e.javaClass.simpleName) }
    val after = CountDownLatch(1)
    q.run { throw IllegalStateException("boom") }
    q.run { after.countDown() }
    assertTrue(awake(after))
    assertEquals(listOf("IllegalStateException"), got.toList())
  }

  // 10 秒上限：这里等的都是微秒级的内存任务，真到上限说明队列把任务吞了，抛出来比挂住有用。
  private fun awake(latch: CountDownLatch) = latch.await(10, TimeUnit.SECONDS)
}
