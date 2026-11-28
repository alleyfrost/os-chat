package com.oschat.app

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  // 手边留一份 WebView 引用：只用来在 BACK 时问一句「界面吃不吃这一下」。
  // WryActivity 的 mWebView 是 private，`onWebViewCreate` 是它留下的唯一公开挂点。
  private var webView: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  // §7.3(i) BACK→SIGABRT 真根因修复（M3i-T2，2026-10-18）：
  // tao 0.37.1（Cargo.lock 钉版，crates.io 截至 2026-10-18 最新）在
  // `onFirstActivityCreate`（ndk_glue.rs:340-355）起 pump 线程读 pipe 转发 stdout/stderr 到
  // logcat；JoinHandle 丢掉，Activity destroy 后 pipe 写端被关、pump 还在 `read_line`
  // ⇒ EBADF ⇒ Rust `panic_or_abort` ⇒ SIGABRT。上游无修：tao 0.35.3 与 0.37.1 这段字节一致，
  // tauri-apps/tao 仓库无相关 issue/PR；JoinHandle 在 tao 内部，Rust 侧 `RunEvent::Exit` 触不到。
  // 修在 Activity 层：BACK 不让 Activity destroy，走 `moveTaskToBack(true)`——
  // 系统把任务移到后台、Activity 不 finish、pump 不触发析构链。
  //
  // **不走 `OnBackPressedDispatcher.addCallback`**：首发实测（09:32:15）在 Android 10
  // （API 29）上 `OnBackPressedCallback` 没派发，`ActivityRecord.finishing=true` 直接出现
  // （logcat 第 163 行），BACK 落到系统默认 `onBackPressed()` → `finish()` → 崩。API 29 上
  // AppCompat 1.7.1 的 dispatcher 是否真把系统 BACK 事件接到 callback，存在证据冲突
  // （Android 13+ 才是 ahead-of-time 模型的强制度；API 29 那一发的实证就是它没接住）。
  // 直接 override `onBackPressed()` 在所有 API 级别上都成立，不依赖 dispatcher 的派发时机。
  //
  // TauriActivity.kt:15 `handleBackNavigation = false` ⇒ WryActivity 自己不注册 callback；
  // 本 override 不与上游 callback 链冲突。不调 `super.onBackPressed()`——那会 `finish()`。
  //
  // 残余风险（照登）：系统起 Activity destroy（内存压力、用户划走）仍走 tao pump 析构链，
  // 那一支没有 BACK 这一格可控；修它要等上游 tao patch。manifest 已带
  // `configChanges=orientation|...|uiMode` ⇒ 不重挡转屏 destroy；`launchMode=singleTask`
  // ⇒ 不会有第二个 MainActivity 实例。
  //
  // 2026-11-28：BACK 现在先问界面。此前一律 moveTaskToBack——抽屉/浮层开着时按返回，
  // 整个 App 一起退到后台，用户得再切回来才能继续刚才的事。改成先 evaluate
  // `window.__oschatBack()`（main.js 注入，store.systemBack 逐层收：右键菜单→抽屉→
  // 场景浮层→邀请→分享面板）：返回 true 说明界面自己吃掉了，不退后台；
  // 否则维持原行为 moveTaskToBack。JS 桥还没就绪（冷启动）或抛错都按 false 处理。
  override fun onBackPressed() {
    val w = webView
    if (w == null) {
      moveTaskToBack(true)
      return
    }
    w.evaluateJavascript(
      "(function(){try{return window.__oschatBack && window.__oschatBack() === true}catch(e){return false}})()"
    ) { result ->
      if (result != "true") moveTaskToBack(true)
    }
  }
}
