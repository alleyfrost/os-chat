// M3b 平台面（spec §3/§4）：一个本地插件同时承担前台服务开关与消息通知。
// 只用平台 API（Notification.Builder 而非 NotificationCompat）——不赌 androidx 的传递可见性；
// 唯一用到的 androidx 类是已在依赖里的 lifecycle-process（前台抑制）。
package com.oschat.app

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import android.webkit.WebView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.concurrent.atomic.AtomicInteger

@InvokeArg
class KeepAliveArgs {
  var on: Boolean = false
}

@InvokeArg
class NotifyArgs {
  // title = 发方显示名，body = Rust 侧单源常量随载荷发过来（裁决 R-1）。
  // 消息正文、文件名、大小、时间不会出现在这里——Kotlin 侧没有构造它们的能力。
  lateinit var title: String
  lateinit var body: String
}

@TauriPlugin
class PlatformPlugin(private val activity: Activity) : Plugin(activity) {

  override fun load(webView: WebView) {
    // NotificationChannel 是 API 26 才有的类，minSdk 24 必须分支。
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      notifications().createNotificationChannel(
        NotificationChannel(MESSAGES_CHANNEL, "oschat 消息", NotificationManager.IMPORTANCE_DEFAULT)
          .apply { lockscreenVisibility = Notification.VISIBILITY_PRIVATE }
      )
    }
  }

  @Command
  fun setKeepAlive(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(KeepAliveArgs::class.java)
      val intent = Intent(activity, KeepAliveService::class.java)
      if (args.on) {
        // API < 26 没有 startForegroundService；那条路上服务只是普通后台服务，24/25 也活得住几天。
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          activity.startForegroundService(intent)
        } else {
          activity.startService(intent)
        }
      } else {
        activity.stopService(intent)
      }
    } catch (e: Exception) {
      // 固定短语，不打 e.message（spec §8：上游原文不上日志）。被拒时服务多半本就在跑，保留即可（spec §9）。
      Log.w(TAG, "keepalive start rejected")
    }
    // 返回值本档不带语义（Rust 侧只在 Err 时记 warn）。
    invoke.resolve(JSObject())
  }

  @Command
  fun notifyMessage(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(NotifyArgs::class.java)
      // 前台抑制（U58）：app 正在自己前面时不再多弹一条，会话流照旧出现。
      val inForeground =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
      if (!inForeground) {
        val builder = baseBuilder()
        val notification = builder
          .setSmallIcon(R.drawable.ic_stat_oschat)
          .setContentTitle(args.title)
          .setContentText(args.body)
          .setVisibility(Notification.VISIBILITY_PRIVATE)
          .setAutoCancel(true)
          .setContentIntent(
            PendingIntent.getActivity(
              activity,
              0,
              Intent(activity, MainActivity::class.java),
              PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
          )
          .build()
        // 递增 id：多条消息各留一条，不互相顶掉。
        notifications().notify(MSG_ID.getAndIncrement(), notification)
      }
    } catch (e: Exception) {
      Log.w(TAG, "message notify rejected")
    }
    invoke.resolve(JSObject())
  }

  // Notification.Builder 的渠道形是 API 26 才有的构造，minSdk 24 必须分支（spec §4）。
  // 注解整条挂在函数上：块表达式末尾的注解不是 Kotlin 的稳定写法。
  @Suppress("DEPRECATION")
  private fun baseBuilder(): Notification.Builder =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) Notification.Builder(activity, MESSAGES_CHANNEL)
    else Notification.Builder(activity)

  private fun notifications(): NotificationManager =
    activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  companion object {
    private const val TAG = "oschat-platform"
    const val MESSAGES_CHANNEL = "oschat_messages"
    val MSG_ID = AtomicInteger(1)
  }
}
