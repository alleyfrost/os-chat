// M3b 平台面（spec §3）：remoteMessaging 类型的常驻前台服务。
// 为什么不是 dataSync：那条对 targetSdk ≥ 35（Android 15）有「24 小时内累计 6 小时」的硬时限，超时不调 stopSelf 就抛
// RemoteServiceException；remoteMessaging 无时限、不需要任何 runtime 权限，官方定义就是「设备间传文本消息」。
// 文案静态 = 零轮询：本服务不读状态、不计数、不定时刷新通知（用户的 standing rule 在这里同样成立）。
package com.oschat.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log

class KeepAliveService : Service() {

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // §7.3(a)：intent == null 是系统回收进程之后**自己**把服务拉起的那一发——此刻连接并不在（Rust 侧没跑起来）。
    // 无条件 asForeground() 会把「正在维持圈子连接」那条常驻通知凭空建回来，那就是谎报状态。
    // 空 intent 这一发不起前台、直接停自己；拉起是正当的（Rust 装配那一发带 intent），由下一次装配重走。
    if (intent == null) {
      Log.w(TAG, "system restart without an intent, standing down")
      stopSelf()
      return START_NOT_STICKY
    }
    // 必须在 startForegroundService 之后 5s 内起前台，否则系统 ANR/崩——这里放在开跑第一行。
    // §7.3(a) 的第二半截：起前台失败不许崩在 service 里，所以捕获之后**必须**停自己，不能只是 return。
    // 为什么超时不再响：setServiceForegroundInnerLocked 跑过参数与 manifest 类型那几道校验之后，第一件事就是
    // 清 fgRequired 并撤掉那条 SERVICE_FOREGROUND_TIMEOUT_MSG，撤完才去判「允许不允许」、抛 ForegroundServiceStartNotAllowedException。
    // 不是 stopSelf() 取消了它——fgRequired 还挂着的时候 stopSelf() 走的是另一条：bringDownServiceLocked
    // 见到 fgRequired 为真会改发 SERVICE_FOREGROUND_CRASH_MSG。
    // 残口（诚实登记）：校验段本身也抛（notification 为 null、startForeground 传的类型不是 manifest
    // foregroundServiceType 的子集——AndroidManifest.xml 里那个 service 元素今天写的是 remoteMessaging，
    // 与 R-4 传的类型一致所以不响），加上渠道/通知那几步在 startForeground 之前——这些抛都发生在义务被清**之前**，
    // 这一发 stopSelf() 就正好落进那条崩支。窗口只有真机能验 ⇒ U67 取那一发 logcat，不在这里假设它不会发生。
    try {
      asForeground()
    } catch (e: Exception) {
      Log.w(TAG, "start foreground rejected")
      stopSelf()
      return START_NOT_STICKY
    }
    Log.i(TAG, "foreground up")
    return START_STICKY
  }

  private fun asForeground() {
    val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      // 渠道在 service 里自建：服务可能被系统单独复活（START_STICKY），那时 load() 未必跑过。
      nm.createNotificationChannel(
        NotificationChannel(
          KEEPALIVE_CHANNEL,
          "oschat 圈子连接",
          NotificationManager.IMPORTANCE_LOW, // 不响、不弹 heads-up（spec §9 观感那条）
        )
      )
    }
    val notification = baseBuilder()
      .setSmallIcon(R.drawable.ic_stat_oschat)
      .setContentTitle("oschat")
      .setContentText("正在维持圈子连接")
      .setOngoing(true)
      .setContentIntent(
        PendingIntent.getActivity(
          this,
          1,
          Intent(this, MainActivity::class.java),
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      )
      .build()
    // 裁决 R-4：三参重载只在 API ≥ 34 用。remoteMessaging 这个类型位是 API 34 才进 framework 枚举，
    // 在 29–33 上 manifest 里那个值解析成 0，把常量传进去走的是「类型未声明」的校验分支——那是崩，不是忽略。
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      startForeground(NOTIF_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
    } else {
      startForeground(NOTIF_ID, notification)
    }
  }

  // 同上：渠道形构造是 API 26 才有，minSdk 24 必须分支；注解挂函数上。
  @Suppress("DEPRECATION")
  private fun baseBuilder(): Notification.Builder =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) Notification.Builder(this, KEEPALIVE_CHANNEL)
    else Notification.Builder(this)

  companion object {
    const val KEEPALIVE_CHANNEL = "oschat_keepalive"
    private const val NOTIF_ID = 4_711
    // §7.3(g)：这个 tag 在 `m3-acceptance.md` §7.1 的 logcat 过滤器里已经加宽了，加宽之前这个文件一条 Log 都没有，
    // 那一格恒 0 行——0 行不等于抓到干净。上面三条分支就是它的 call site。
    private const val TAG = "oschat-service"
  }
}
