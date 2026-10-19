// M4f 的搬字节出口：所有可能长时间占着线程的磁盘与 provider IO 都排到这一条线程上。
// 根因不是猜的——真机 400 MB 那一发在 logcat 里 `command: stageForSend` 的 tid 等于 pid（主线程），
// 同一段里 `Choreographer: Skipped 49 frames!` 与 `Davey! duration=828ms` 一起出现。
// 队列的三条保证（换线程、按序、一次一条）与那条安全网都由 IoQueueTest 钉着。
package com.oschat.app

import android.util.Log
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

// logcat tag（M3e-T6 那条口径：一个出口一个 tag）。与线程名撞成同一串只是巧合——
// 前者给人读，后者给 `ps -T` 取证找线程用，两条各自的判据不许互相绑定。
private const val TAG = "oschat-io"

// onFailure 是构造参数而不是内部直接 `Log.w`：本地单测跑在 mockable android.jar 的桩上，
// `android.util.Log` 的每个方法都抛 Stub!，把失败口注入进来才能测到第四条保证。
class IoQueue(private val onFailure: (Exception) -> Unit) {

  // 单线程，不是池。三个理由按分量排：
  // ① 重名净化要串行——`dir.list()` 读到「a.bin 已在」与 `File(dir, "a.bin(1)")` 写下去之间
  //    不能插进别人，否则两条同名附件撞进同一个目标，上一发的字节被顶掉（M3c Task 5 评审那条教训）。
  // ② 顺序即用户体验——同一次多选串行发，出站列表的先后跟点击的先后一致。
  // ③ 两条大文件并发拷只是在同一条闪存带宽上打架，赢不了时间，只会把 ANR 的账变得更难算。
  // 线程名固定：真机取证按 `tid` 找这条线程（`adb shell ps -T`），名字换了那条判据就失效。
  private val worker: ExecutorService =
    Executors.newSingleThreadExecutor { r -> Thread(r, THREAD_NAME) }

  fun run(task: () -> Unit) {
    // 安全网：任务抛出来必须留在这里，绝不许送到线程外面去。子线程的未捕获异常在 Android 走
    // 默认 UncaughtExceptionHandler = AndroidRuntime，那条路是**整个进程挂掉**——一次拷贝的失败
    // 不配换一次崩溃。队列因此也保持存活，后面排着的发件照旧能走。
    worker.execute {
      try {
        task()
      } catch (e: Exception) {
        onFailure(e)
      }
    }
  }

  companion object {
    const val THREAD_NAME = "oschat-io"

    // 进程内唯一的那条队列：`PlatformPlugin` 与 `SharePlugin` 共用它，而不是各起一条。
    // 各起一条就把上面第①条保证废了——两个插件都往暂存目录写，各自的 list-then-write
    // 只在各自队列里串行，跨插件照样能撞名。
    // 日志口径同 spec §8：只留事件名，异常原文、文件名、uri 都不进日志。
    val shared: IoQueue = IoQueue { _ -> Log.w(TAG, "io task failed") }
  }
}
