// 分享入向的「最后一发未消费」槽（M3c spec §3）。抽成独立类只为一件事：**清槽必须带比较**。
// deliver() 的 JS 回调与 takePendingShare 都是「先读到、后清」两步，中间可能插进第二发 intent——
// 无条件清会把更新的那一发吞掉（字节已在磁盘，槽里没了 = 界面永远看不到）。
// 引用同一性（===）而不是内容比：槽里要比的是「是不是我先前读到的那一个实例」。org.json 的 JSONObject 没重写 equals
// （android-37.0 的 android.jar 里 javap 数到 0 个 equals，==/equals 在这一格等价），而内容比（比 toString()）会把
// 连发的两发同样文本当成同一发——第一发消费完照样能对上，于是把还该展示的第二发清掉。
// 载荷是类型参数：这条槽的判据与载荷无关，绑死 JSONObject 会把单测推到 mockable android.jar 的桩上。
// @Volatile：主线程（load/onNewIntent → intake/deliver）写、插件命令线程（takePendingShare）读，
// JVM 不保证跨线程可见性，不写 volatile 可能永远读到 null。不配锁：最坏是取到 null，下一发 intent 再给。
package com.oschat.app

class ShareSlot<T : Any> {
  @Volatile private var pending: T? = null

  fun put(payload: T) { pending = payload }

  fun peek(): T? = pending

  // 比对失败就**什么都不动**：槽里那一发是别人的，清它等于把它吞掉。
  fun clearIfSame(payload: T): Boolean {
    if (pending !== payload) return false
    pending = null
    return true
  }

  @Synchronized
  fun take(): T? {
    val payload = pending ?: return null
    return if (clearIfSame(payload)) payload else null
  }
}
