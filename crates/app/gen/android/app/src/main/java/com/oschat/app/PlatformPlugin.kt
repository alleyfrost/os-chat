// M3b 平台面（spec §3/§4）：一个本地插件同时承担前台服务开关与消息通知。
// 只用平台 API（Notification.Builder 而非 NotificationCompat）——不赌 androidx 的传递可见性；
// 唯一用到的 androidx 类是已在依赖里的 lifecycle-process（前台抑制）。
package com.oschat.app

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.Settings
import android.util.Log
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.annotation.Keep
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.atomic.AtomicInteger

@InvokeArg
class KeepAliveArgs {
  var on: Boolean = false
}

@Keep
@InvokeArg
class SaveToMediaArgs {
  // src 名义上由 Rust 侧给出（收件库 blob 绝对路径），但这条命令不建立在「调用方一定干净」上：
  // @Command 从 WebView 反射派发，页面 JS 能带任意 src 调进来——门见 saveToMedia 与 SaveRules.isInboxBlob。
  lateinit var src: String
  lateinit var name: String
}

@InvokeArg
class NotifyArgs {
  // title = 发方显示名，body = Rust 侧单源常量随载荷发过来（裁决 R-1）。
  // 消息正文、文件名、大小、时间不会出现在这里——Kotlin 侧没有构造它们的能力。
  lateinit var title: String
  lateinit var body: String
}

@InvokeArg
class StageForSendArgs {
  // 键名是跨语言协议（platform.rs 的 StageForSendArgs 钉了序列化字节）：uri = 选择器返回的
  // content:// 串，dir = Rust 侧 send_staging_dir 算出来的落盘目录。两个都不由 Kotlin 自行决定。
  lateinit var uri: String
  lateinit var dir: String
}

@Keep            // M3b spec :207 承诺的那一条，本档落实；spec §6.4 的三条按注解 keep 是主力，这一条是双保险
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
    // §7.3(d)：API 33 起 manifest 里那条 POST_NOTIFICATIONS 只是「我要用」，不弹授权框就一条通知都不出（L-4）。
    // 框架里的请求口通读六条（app/tauri/plugin 下：Plugin.kt:293/396/421/440、PluginHandle.kt:70、PluginManager.kt:162）。
    // 前五条都要一发 JS Invoke（Plugin.kt 那四条还要 @TauriPlugin(permissions=[...]) 的别名表才起得来）——
    // 这一发是 load() 里主动要的，手上没有 invoke 可传。
    // 只剩 PluginManager.requestPermissions(permissionStrings, callback)（:162）确实不要 Invoke，
    // 但它是 object 上的全局单槽回调（:166 后注册顶掉前一个），为一条**只看一次、结果不接**的请求去占那个槽不值。
    // 壳里的 PermissionHelper 通读四条是 hasPermissions / hasDefinedPermission / hasDefinedPermissions /
    // getUndefinedPermissions，全是**查**的口子，没有**要**的口子。所以走 Activity 的平台 API 直发、不接结果。
    // 装机是 API 31，这一支今天不触发 ⇒ U67 按「登记档」判，不写 PASS。
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
      activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
        PackageManager.PERMISSION_GRANTED
    ) {
      try {
        activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), NOTIFY_PERM_REQ)
      } catch (e: Exception) {
        // 固定短语，不打 e.message（spec §8）。被拒只是这一发弹不出授权框，通知路径照旧走 U58 那条抑制判断。
        Log.w(TAG, "notification permission request rejected")
      }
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

  // 另存出向（spec §5.1）。两条写路返回同一个 placement 字符串；任何失败 resolve 空对象，
  // 由 Rust 侧的 save_media_copy 判「没有 placement」→ 固定人话。这里不打异常原文（spec §8）。
  //
  // M4f：整段同样排到 IoQueue.shared（判据与安全链路见 stageForSend 那条注释，一字不重复）。
  // 这条是「我们往公共位置写」，量级与发件暂存一样——收件库里躺着的可以是 400 MB，
  // 拷它的那段时间原先也把 UI 线程钉住（真机判据登记 U99：另存大文件时界面仍要能响应）。
  // 门与 placement 判定都跟着搬：SaveRules.placementFor 是纯函数，卡不卡线程只看它外面那两次 IO。
  @Command
  fun saveToMedia(invoke: Invoke) {
    IoQueue.shared.run {
      val placement = try {
        val args = invoke.parseArgs(SaveToMediaArgs::class.java)
        // src 不可信（评审 Important #1）：先规范化一次再过门——门认的是 canonical 串，
        // `..` 在 canonicalFile 里不存在。根用 activity.dataDir（= Rust 侧 app_data_dir() =
        // Context.getDataDir() = app 根），blob 形状由 SaveRules.isInboxBlob 钉死。
        val src = File(args.src).canonicalFile
        if (!src.isAbsolute || !src.isFile ||
          !SaveRules.isInboxBlob(src.path, activity.dataDir.canonicalFile.path)
        ) throw IllegalArgumentException("src is not an inbox blob")
        // 显示名在跨语言边界前再净化一次：Rust 侧给的是库里的 blob 名，但这条命令的门不建立在「上游一定干净」上。
        // capBytes 是字节口径的第二道：safeName 的 120 是 char 数，120 个 CJK 字能到 360 字节，
        // 而文件系统给单个路径分量的上限是 255 字节——两条写路都在这个 name 上取用，所以只削一次。
        val name = ShareRules.capBytes(ShareRules.safeName(args.name).ifEmpty { "oschat-file" })
        val picked = SaveRules.placementFor(Build.VERSION.SDK_INT)
        if (picked == SaveRules.PLACEMENT_DOWNLOADS) writeViaMediaStore(name, src)
        else writeViaAppDir(name, src)
        picked
      } catch (e: Exception) {
        Log.w(TAG, "media save rejected")
        null
      }
      if (placement == null) {
        invoke.resolve(JSObject())
      } else {
        val resp = JSObject()
        resp.put("placement", placement)
        invoke.resolve(resp)
      }
    }
  }

  // 发件暂存（M4e）：Android 选择器返回的是 content:// 串，std::fs 打不开这种形状——
  // 所以先把字节流进 app 私有目录，再把真路径交回 Rust 走既有的 Job::file 流式哈希。
  // 目录由 Rust 定（platform.rs 的 send_staging_dir），Kotlin 只搬字节；名字沿用分享入向那一串净化：
  // storedName → capBytes → disambiguate，顺序不能反（`SharePlugin.buildPayload` 是这条顺序的权威注释）。
  // 成功 resolve {"path": 真路径}，任何失败 resolve 空对象 ⇒ Rust 的 staged_path 判 None ⇒ StorageIo 人话。
  // 读 content:// 不需要任何运行时权限：授权随选择器交回的那发 URI 而来。日志不打异常原文（spec §8）。
  //
  // M4f：整段搬到 IoQueue.shared，命令立刻返回。这一段里每一步都可能长到几百毫秒——displayName
  // 是一次 binder 查询，dir.list() 与 copyTo 是磁盘 IO。真机 400 MB 那一发它们原先全在主线程上
  // （logcat `command: stageForSend` 的 tid==pid，同段 Choreographer「Skipped 49 frames!」+ Davey 828ms），
  // provider 慢一点就是 ANR。
  // 回包不需要回主线程，这条链路通读到底没有一处要求主线程：Invoke.resolve 走
  // PluginManager.kt:192-201 那个闭包进 `private external fun handlePluginResponse`（:238），
  // JNI 静态方法由 ART 给调用线程备好 JNIEnv；Rust 侧 handle_android_plugin_response
  // （tauri-2.12.3 src/plugin/mobile.rs:68）只是在 PENDING_PLUGIN_CALLS 上加锁取出 handler 再调用，
  // 而 handler 的类型本身就是 `Box<dyn FnOnce(PluginResponse) + Send>`（:29）——`Send` 就是
  // 「可以在别的线程上被调用」那句声明。需要主线程的只有 WebView 那一头（SharePlugin.deliver），
  // 它自己在原处跳回 UI 线程。
  @Command
  fun stageForSend(invoke: Invoke) {
    IoQueue.shared.run {
      var dest: File? = null
      val path = try {
        val args = invoke.parseArgs(StageForSendArgs::class.java)
        if (!SendRules.isContentUri(args.uri)) throw IllegalArgumentException("not a content uri")
        // 先规范化一次再过门：门认的是 canonical 串，`..` 在 canonicalFile 里不存在（saveToMedia 同一条纪律）。
        val dir = File(args.dir).canonicalFile
        if (!SendRules.isSendStaging(dir.path, activity.dataDir.canonicalFile.path)) {
          throw IllegalArgumentException("dir is not the send staging dir")
        }
        val uri = Uri.parse(args.uri)
        // taken 从磁盘上已在的暂存名起步，不是每次从空集开始（`SharePlugin.buildPayload` 那条教训：
        // 同名覆盖会把上一发的字节顶掉，于是「附件 A」发出去的是内容 B）。
        val name = ShareRules.disambiguate(
          dir.list()?.toSet() ?: emptySet(),
          ShareRules.capBytes(ShareRules.storedName(ContentMeta.displayName(activity.contentResolver, uri), 1L))
        )
        val target = File(dir, name)
        dest = target
        val input = activity.contentResolver.openInputStream(uri)
          ?: throw IllegalStateException("no stream")
        input.use { i -> target.outputStream().use { o -> i.copyTo(o) } }
        target.absolutePath
      } catch (e: Exception) {
        // 半截文件不留：拷到一半断流的话，这份没人引用的残品会一直躺在暂存目录里
        // （writeViaMediaStore 那条「不给公共目录留半截文件」纪律的私有目录版本）。
        dest?.delete()
        Log.w(TAG, "send stage failed")
        null
      }
      if (path == null) {
        invoke.resolve(JSObject())
      } else {
        val resp = JSObject()
        resp.put("path", path)
        invoke.resolve(resp)
      }
    }
  }

  // 设备唯一码：Settings.Secure.ANDROID_ID（每安装+签名稳定，恢复出厂才变）。
  @Command
  fun deviceUid(invoke: Invoke) {
    try {
      val id = Settings.Secure.getString(activity.contentResolver, Settings.Secure.ANDROID_ID) ?: ""
      val resp = JSObject()
      resp.put("uid", id)
      invoke.resolve(resp)
    } catch (e: Exception) {
      Log.w(TAG, "deviceUid failed")
      invoke.resolve(JSObject())
    }
  }

  // 扫码加入：拉起 QrScanActivity（它自己请求 CAMERA 并解码），结果走 @ActivityCallback 回来。
  // 取消/拒绝/无码一律 resolve 空对象 ⇒ Rust 侧 scan_qr 判 None ⇒ 上屏「没扫到」。
  @Command
  fun scanQr(invoke: Invoke) {
    try {
      startActivityForResult(invoke, Intent(activity, QrScanActivity::class.java), "scanQrResult")
    } catch (e: Exception) {
      Log.w(TAG, "scan qr rejected")
      invoke.resolve(JSObject())
    }
  }

  @ActivityCallback
  fun scanQrResult(invoke: Invoke, result: ActivityResult) {
    if (result.resultCode == Activity.RESULT_OK) {
      val code = result.data?.getStringExtra(QrScanActivity.EXTRA_CODE)
      if (code != null) {
        val resp = JSObject()
        resp.put("code", code)
        invoke.resolve(resp)
        return
      }
    }
    invoke.resolve(JSObject())
  }

  // API 29+：进公共「下载」。IS_PENDING 先置 1，写完才置 0——中途失败就 delete，
  // 不给公共目录留半截文件（MediaStore 的 IS_PENDING 行在此期间对其他应用不可见，不必担心露出残品）。
  // MediaStore.Downloads 是 API 29 的类，minSdk 24 下 lint 会报 NewApi；这里的把关是运行时的
  // SaveRules.placementFor(Build.VERSION.SDK_INT) 分支，不是编译期注解，因此不加 @RequiresApi。
  private fun writeViaMediaStore(name: String, src: File) {
    val resolver = activity.contentResolver
    val values = ContentValues()
    values.put(MediaStore.Downloads.DISPLAY_NAME, name)
    values.put(MediaStore.Downloads.MIME_TYPE, "application/octet-stream")
    values.put(MediaStore.Downloads.RELATIVE_PATH, SaveRules.RELATIVE_PATH)
    values.put(MediaStore.Downloads.IS_PENDING, 1)
    val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
      ?: throw IllegalStateException("insert refused")
    try {
      val out = resolver.openOutputStream(uri) ?: throw IllegalStateException("no stream")
      out.use { o -> src.inputStream().use { i -> i.copyTo(o) } }
      values.clear()
      values.put(MediaStore.Downloads.IS_PENDING, 0)
      // update 返 0 = 行在写入中途消失（评审 minor）：抛出去让下面的 catch delete，
      // 不给公共目录留 IS_PENDING=1 的半截文件；命令照既有路径 resolve 空对象。
      if (resolver.update(uri, values, null, null) != 1) throw IllegalStateException("publish update failed")
    } catch (e: Exception) {
      resolver.delete(uri, null, null)
      throw e
    }
  }

  // API 24–28：公共目录要 WRITE_EXTERNAL_STORAGE（我们不声明），退到应用外置目录——
  // 这条路不需要任何权限，文件在「Android/data/com.oschat.app/files/Download/」里，文件管理器能到。
  private fun writeViaAppDir(name: String, src: File) {
    val dir = activity.getExternalFilesDir(android.os.Environment.DIRECTORY_DOWNLOADS)
      ?: throw IllegalStateException("no external dir")
    if (!dir.exists() && !dir.mkdirs()) throw IllegalStateException("mkdirs failed")
    // 同名不截断重写（评审 Important #2）：File(dir, name) 的 outputStream() 会把用户先前存的同名
    // 文件清空——先过 Task 1 的 disambiguate 找空位。顺序必须是 capBytes（saveToMedia 里已削）→
    // disambiguate：200 相对 255 的字节余量正是留给 -N 后缀的，反序会把后缀削掉、去重静默失效。
    val freeName = ShareRules.disambiguate(dir.list()?.toSet() ?: emptySet(), name)
    val dest = File(dir, freeName)
    dest.outputStream().use { o -> src.inputStream().use { i -> i.copyTo(o) } }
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
    private const val NOTIFY_PERM_REQ = 4_712
    const val MESSAGES_CHANNEL = "oschat_messages"
    val MSG_ID = AtomicInteger(1)
  }
}
