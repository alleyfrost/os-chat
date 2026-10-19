// M3c 分享入向（spec §2.1 路线 B、§3）。框架已经把 intent 送到插件手里
// （TauriActivity.onNewIntent → PluginManager.onNewIntent → Plugin.onNewIntent），
// 所以这里不碰 MainActivity；load(webView) 给的是活的 WebView，冷启动那一发读 activity.intent。
// 日志口径（spec §3 末）：只打条数与字节数——文件名、文本内容、上游异常原文一概不进日志。
package com.oschat.app

import android.app.Activity
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.util.Log
import android.webkit.ValueCallback
import android.webkit.WebView
import androidx.annotation.Keep
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

@Keep
@TauriPlugin
class SharePlugin(private val activity: Activity) : Plugin(activity) {
  private var webView: WebView? = null

  // 「最后一发未消费」槽（spec §3）：页面还没准备好（冷启动、或 JS 钩子还没注上）时留在这里，
  // 由 Rust 在启动完成时经 takePendingShare 取一次——一次性取用，不是轮询。
  // 为什么清槽必须带比较、为什么比较与清位得合成原子一步：判据在 ShareSlot.kt，这里不写第二份。
  private val slot = ShareSlot<JSONObject>()

  override fun load(webView: WebView) {
    this.webView = webView
    intake(activity.intent)
  }

  override fun onNewIntent(intent: Intent) {
    intake(intent)
  }

  // 框架的两个派发点（PluginManager.onNewIntent:102-104、onWebViewCreated:171-174）都没有 try/catch，
  // 插件抛出去就是整个 app 崩——冷启动那一发（load → intake）尤其要包。这里只留一句固定文案的告警：
  // 异常原文、文件名、uri 一概不进日志（spec §3 末的日志口径）。
  //
  // M4f：分享入向同样是搬字节的那一头（stage 里一发 400 MB 就是一次长拷贝），原先整段压在 UI 线程上。
  // 拆成两截：主线程只读 intent 的形状（Bundle 的解包不是线程安全的，而且这一步没有 IO），
  // 剩下的名字查询、落盘、修剪、readText 全排到 IoQueue.shared——判据与安全链路见
  // PlatformPlugin.stageForSend 那条注释，不重复。deliver() 自己跳回 UI 线程，因为
  // WebView.evaluateJavascript 是唯一一处真需要主线程的动作。
  //
  // 搬走之后冷启动那一发的两条来源仍必有一条命中（登记在此，改这段前先读）：
  // 设 T_hook=页面挂 __oschatShare、T_put=队列任务里的 slot.put、T_take=启动那次取槽、T_deliver=
  // 那一发任务里的投递。已知 T_hook < T_take（同一段 JS 的顺序）与 T_put < T_deliver（同一条任务）。
  // 取槽扑空要求 T_take < T_put；投递扑空要求 T_deliver < T_hook。把四条串起来就是
  // T_take < T_put < T_deliver < T_hook < T_take——闭合即矛盾，所以两路不可能同时扑空。
  private fun intake(intent: Intent?) {
    val action = intent?.action ?: return
    if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return
    val uris = collectStreams(intent)
    val extraText = try { intent.getStringExtra(Intent.EXTRA_TEXT) } catch (e: Exception) { null }
    IoQueue.shared.run {
      val payload = try {
        buildPayload(uris, extraText)
      } catch (e: Exception) {
        Log.w(TAG, "share intake failed")
        null
      }
      if (payload == null) {
        Log.i(TAG, "share intake dropped")
        return@run
      }
      // 暂存目录的有界清理（M3e）：本次载荷引用的那些不动，其余老过 TTL 的删掉。
      pruneStaging(payload)
      slot.put(payload)
      deliver()
    }
  }

  private fun buildPayload(uris: List<Uri>, extraText: String?): JSONObject? {
    val files = JSONArray()
    val texts = mutableListOf<String>()
    var totalBytes = 0L
    // taken 从**磁盘上已在的暂存名**起步，不是每次从空集开始（Task 5 评审 Important，正文原缺陷）：
    // 上一发分享的成品可能还躺在输入框里没发出去，同名再暂存会把它的字节直接覆盖掉——
    // 于是「附件 A」发出去的是内容 B。本壳在另一条写路上已经钉过同一条不变式
    // （`PlatformPlugin.writeViaAppDir` 的「同名不截断重写」也是从 `dir.list()` 起步）。
    // `list()` 返回 null（目录还不存在，即首次分享）时退化成空集：第一条名字反正撞不上。
    val taken: MutableSet<String> =
      File(activity.filesDir, SHARE_DIR_NAME).list()?.toMutableSet() ?: mutableSetOf()
    for ((index, uri) in uris.withIndex()) {
      val rawName = ContentMeta.displayName(activity.contentResolver, uri)
      // 顺序钉死：storedName → capBytes → disambiguate，绝不反过来、也不在 disambiguate 之后再 cap。
      // capBytes 是必需的：safeName 的 MAX_NAME=120 数的是 UTF-16 char，120 个汉字是 360 字节，
      // ext4/f2fs 的单个路径组件上限是 255 字节——不截字节就会在 stage() 的 FileOutputStream 上炸。
      val name = ShareRules.disambiguate(
        taken,
        ShareRules.capBytes(ShareRules.storedName(rawName, (index + 1).toLong()))
      )
      val staged = stage(uri, name) ?: return null
      taken.add(name)
      val size = staged.length()
      val mime = activity.contentResolver.getType(uri)
      when (ShareRules.kindOf(mime, true)) {
        // 小文本流内联成消息；大文本流和非文本流都当文件发。readText 之前先按字节数判，
        // 所以这条路上永远不会把 500 MB 读进内存。
        "text" -> if (size <= ShareRules.TEXT_CAP) {
          val body = try { staged.readText() } catch (e: Exception) { null }
          if (body == null) return null
          texts.add(body)
          staged.delete()
        } else {
          files.put(item(name, staged.absolutePath, size))
        }
        "files" -> files.put(item(name, staged.absolutePath, size))
        else -> staged.delete() // "none"：mime 缺失或 */*，不猜它是什么，整条丢掉
      }
      totalBytes += size
    }
    val text = ShareRules.joinedText(extraText, texts)
    if (text == null && files.length() == 0) return null
    val payload = JSONObject()
    payload.put("text", text ?: JSONObject.NULL)
    payload.put("files", files)
    // 只有计数：这一行是这条档里唯一允许出现的 intake 日志。
    Log.i(TAG, "share intake files=" + files.length() + " bytes=" + totalBytes)
    return payload
  }

  private fun item(name: String, path: String, size: Long): JSONObject {
    val o = JSONObject()
    o.put("name", name)
    o.put("path", path)
    o.put("size", size)
    return o
  }

  // intent 里的流有两个来源：clipData（多发时的权威形状）与 EXTRA_STREAM。EXTRA_STREAM 的形状
  // 跟着 action 变：ACTION_SEND 是单个 Uri，ACTION_SEND_MULTIPLE 是 ArrayList<Uri>。
  // getParcelableExtra(EXTRA_STREAM, Uri::class.java) 在多发 intent 上会抛 ClassCastException，
  // 而框架派发点不接异常（见 intake 的注释）——所以这里按 extra 的**实际类型**分流：
  // 既不按 action 猜，也不需要 SDK 版本分支，两条 action 走同一段代码。
  private fun collectStreams(intent: Intent): List<Uri> {
    val out = mutableListOf<Uri>()
    val clip: ClipData? = intent.clipData
    if (clip != null) {
      for (i in 0 until clip.itemCount) {
        clip.getItemAt(i).uri?.let { out.add(it) }
      }
    }
    // Bundle.get(String) 的 deprecation 说的正是「不做类型检查」，而这里要的恰恰就是拿到原始对象
    // 再自己判类型，所以这条 suppression 是这条路形的必然，不是遗漏。
    @Suppress("DEPRECATION")
    val raw: Any? = try { intent.extras?.get(Intent.EXTRA_STREAM) } catch (e: Exception) { null }
    val extra: List<Uri> = when (raw) {
      is Uri -> listOf(raw)
      is ArrayList<*> -> raw.filterIsInstance<Uri>()
      else -> emptyList() // null、字符串、别的 Parcelable：不是收得进来的形状，整条当没有
    }
    for (uri in extra) {
      if (uri !in out) out.add(uri)
    }
    return out
  }

  // content:// 流式拷进 app 私有目录。名字已经过 ShareRules 净化，所以 File(dir, name) 拼不出穿越。
  private fun stage(uri: Uri, name: String): File? {
    return try {
      val dir = File(activity.filesDir, SHARE_DIR_NAME)
      if (!dir.exists() && !dir.mkdirs()) throw IllegalStateException("mkdirs failed")
      val dest = File(dir, name)
      val input = activity.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("no stream")
      input.use { i -> dest.outputStream().use { o -> i.copyTo(o) } }
      dest
    } catch (e: Exception) {
      Log.w(TAG, "share stage failed")
      null
    }
  }

  // 暂存目录的有界清理：判据在 ShareRules.staleStaging（纯函数，可单测），这里只做磁盘那一侧。
  // 名字不进日志——只打删了几条（spec §3 末的口径：文件名、文本内容、上游异常原文一概不进日志）。
  private fun pruneStaging(payload: JSONObject) {
    val dir = File(activity.filesDir, SHARE_DIR_NAME)
    val children = dir.list() ?: return
    val keep = mutableSetOf<String>()
    val files = payload.optJSONArray("files") ?: JSONArray()
    for (i in 0 until files.length()) {
      files.optJSONObject(i)?.optString("name")?.let { if (it.isNotEmpty()) keep.add(it) }
    }
    val stale = ShareRules.staleStaging(
      children.map { it to File(dir, it).lastModified() }, keep, System.currentTimeMillis(), STAGING_TTL_MS)
    var deleted = 0
    for (name in stale) {
      if (File(dir, name).delete()) deleted++
    }
    if (deleted > 0) Log.i(TAG, "share staging pruned=" + deleted)
  }

  // M4f：intake 已经排到 IoQueue.shared，而 WebView.evaluateJavascript 只能在页面所在的线程上调——
  // 这是全 app 唯一真需要回 UI 线程的动作，就在这里跳。
  // 载荷必须在跳之前拿着（put 与 peek 同处一条队列任务里，串行保证读到的就是这一发自己放进去的那条）：
  // 等到 UI 回合再 peek，两次连发时读到的可能已经是后一发的载荷，于是前一发永远上不了屏。
  // 换来的代价是一个极小的双投窗口——takePendingShare 恰好插在 peek 与 evaluate 之间时，同一发
  // 既被取走又被推一次。两条来源都进 store 的 shareArrived，那里是 setShare 不是 append，
  // 同一发弹两次看不出区别；比起「丢一发」，这条便宜得多，登记在此备查。
  private fun deliver() {
    val payload = slot.peek() ?: return
    activity.runOnUiThread {
      val wv = webView ?: return@runOnUiThread
      // org.json 的 toString 会转义引号与控制字符，所以任意 EXTRA_TEXT 放进 JS 字符串是安全的
      // （ES2019 起 U+2028/2029 在字符串字面量里也合法，WebView 是现代 Chrome）。
      val script = "(function(){ if (window.__oschatShare) { window.__oschatShare(" + payload + "); return true } return false })()"
      wv.evaluateJavascript(script, ValueCallback { result ->
        // 只有页面确实收到了才清槽；"false"/"undefined"（冷启动、JS 还没跑）都留给 takePendingShare。
        // 带回载荷比一次：回调迟到而第二发已经覆盖槽时，这一句**不许**把新一发吞掉。
        if (result == "true") slot.clearIfSame(payload)
      })
    }
  }

  @Command
  fun takePendingShare(invoke: Invoke) {
    val payload = slot.take()
    if (payload == null) {
      invoke.resolve(JSObject())
      return
    }
    val resp = JSObject()
    resp.put("payload", payload as Any)
    invoke.resolve(resp)
  }

  companion object {
    private const val TAG = "oschat-share"
    const val SHARE_DIR_NAME = "oschat-share"

    // 暂存文件的老化窗口：一天。一发未送意图的寿命上限，远大于一次发送的秒级窗口——
    // 窗内的旧文件可能还被输入框里的上一发引用着，删它就是制造一次失败发送。
    private const val STAGING_TTL_MS = 24L * 60 * 60 * 1000
  }
}
