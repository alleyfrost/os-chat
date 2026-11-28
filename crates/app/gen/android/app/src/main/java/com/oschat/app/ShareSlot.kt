// 分享入向的「最后一发未消费」槽（M3c spec §3）。抽成独立类只为一件事：**清槽必须带比较，且比较与清位得是一步**。
// 步数按两层数清楚，别说成一种：**调用方**是两步（先 peek 读到、后 clearIfSame 清位），这两步之间可能插进
// 第二发 intent——无条件清会把更新的那一发吞掉（字节已在磁盘，槽里没了 = 界面永远看不到）。
// **槽内部**如果把「比」和「清」分开写，就变成三步（读到—比对—清位）。只带比较还不够：
// 两条 ack 路各自拿着同一发都能在读到 pending===payload 之后才清，于是同一发被 ack 两次
// （deliver 的回调在 WebView 线程、takePendingShare 在插件命令线程）。CAS 才是把那三步压成一步的东西。
// CAS 管的是**这一发的消费**（谁清位、清几次），不是整条交付链：deliver() 的「peek 读到 → 推 JS」两步之间
// 另一个人可能先 take() 走同一发，于是**界面收到两次同样的 payload**。那一格由前端 setShare 覆盖兜住
// （重复的是显示，不是丢货），与这里的清位原子性是两件事，别说成一件。
// 引用同一性（===）而不是内容比：槽里要比的是「是不是我先前读到的那一个实例」。org.json 的 JSONObject 没重写 equals
// （android-37.0 的 android.jar 里 javap 数到 0 个 equals，==/equals 在这一格等价），而内容比（比 toString()）会把
// 连发的两发同样文本当成同一发——第一发消费完照样能对上，于是把还该展示的第二发清掉。
// 载荷是类型参数：这条槽的判据与载荷无关，绑死 JSONObject 会把单测推到 mockable android.jar 的桩上。
// 线程模型：主线程（load/onNewIntent → intake/deliver）写、插件命令线程（takePendingShare）读。
// AtomicReference 的 get/set 自带 volatile 语义（跨线程可见性不用再标 @Volatile），compareAndSet 给原子性
// （@Volatile 只给可见性——@Volatile + 先 if 后写 = 两步，不算 CAS）。不配锁：最坏是取到 null，下一发 intent 再给。
package com.oschat.app

import java.util.concurrent.atomic.AtomicReference

class ShareSlot<T : Any> {
  private val pending = AtomicReference<T?>(null)

  fun put(payload: T) { pending.set(payload) }

  fun peek(): T? = pending.get()

  // 比对失败就**什么都不动**：槽里那一发是别人的，清它等于把它吞掉。
  // 比对与清位合成一步由 compareAndSet 提供——只有把 payload 换成 null 的那一个人拿到 true。
  fun clearIfSame(payload: T): Boolean = pending.compareAndSet(payload, null)

  // 取用 = 读到 + 那一步 CAS。CAS 只写在 clearIfSame 里一处，take 复用它（窄复评 F7：
  // 把 compareAndSet 在第二个地方再抄一遍，将来有人改其中一处就把原子性改没了）。
  fun take(): T? {
    val payload = pending.get() ?: return null
    return if (clearIfSame(payload)) payload else null
  }
}
