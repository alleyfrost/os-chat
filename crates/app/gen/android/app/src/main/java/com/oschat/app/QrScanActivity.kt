// 扫码加入（M5k）：一台独立的扫码 Activity。相机预览 + ZXing 解码，解出第一枚 QR 立刻 setResult 并关闭。
// 为什么独立 Activity：CameraX 要一个 LifecycleOwner 与一块可预览的 Surface；塞进 Tauri 主窗的 WebView 之上
// 会跟既有布局抢生命周期。结果经 `startActivityForResult` 交回 PlatformPlugin 的 @ActivityCallback。
// 权限自包含：Activity 自己请求 CAMERA（manifest 已声明），拒了就以 RESULT_CANCELED 结束，由上层按「取消」处理。
// 华为无 GMS 也可用：只用 CameraX + zxing core，不碰 Google Play Services。
package com.oschat.app

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import androidx.annotation.OptIn
import androidx.appcompat.app.AppCompatActivity
import androidx.camera.core.CameraSelector
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import java.util.concurrent.Executors

class QrScanActivity : AppCompatActivity() {
  private lateinit var previewView: PreviewView
  private val executor = Executors.newSingleThreadExecutor()
  private val reader = MultiFormatReader().apply {
    setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE)))
  }
  @Volatile private var done = false

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    previewView = PreviewView(this).apply { layoutParams = android.view.ViewGroup.LayoutParams(-1, -1) }
    setContentView(previewView)
    if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
      startCamera()
    } else {
      requestPermissions(arrayOf(Manifest.permission.CAMERA), CAM_REQ)
    }
  }

  override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
    super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    if (requestCode == CAM_REQ && grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
      startCamera()
    } else {
      finishCanceled()
    }
  }

  private fun startCamera() {
    val future = ProcessCameraProvider.getInstance(this)
    future.addListener({
      try {
        val provider = future.get()
        val preview = Preview.Builder().build().also { it.setSurfaceProvider(previewView.surfaceProvider) }
        val analysis = ImageAnalysis.Builder()
          .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
          .build()
          .also { it.setAnalyzer(executor, ::analyze) }
        provider.unbindAll()
        provider.bindToLifecycle(this, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
      } catch (e: Exception) {
        // 打不开相机（无权限/无设备）就按取消收场，不打异常原文。
        finishCanceled()
      }
    }, ContextCompat.getMainExecutor(this))
  }

  @OptIn(ExperimentalGetImage::class)
  private fun analyze(proxy: ImageProxy) {
    if (done) { proxy.close(); return }
    try {
      val image = proxy.image
      if (image == null || image.planes.isEmpty()) { proxy.close(); return }
      val plane = image.planes[0]
      val w = image.width
      val h = image.height
      // Y 平面可能有行对齐填充：按 rowStride 逐行只取前 w 字节，拼成紧凑 w*h。
      val buf = plane.buffer
      val rowStride = plane.rowStride
      val compact = ByteArray(w * h)
      var src = 0
      for (y in 0 until h) {
        buf.position(y * rowStride)
        buf.get(compact, y * w, minOf(w, buf.remaining()))
        src += w
      }
      val rot = rotateLuma(compact, w, h, proxy.imageInfo.rotationDegrees)
      val source = PlanarYUVLuminanceSource(rot.data, rot.width, rot.height, 0, 0, rot.width, rot.height, false)
      val bitmap = BinaryBitmap(HybridBinarizer(source))
      val text = try { reader.decodeWithState(bitmap)?.text } catch (e: Exception) { null }
      if (text != null && !done) {
        done = true
        runOnUiThread { finishOk(text) }
      }
    } finally {
      proxy.close()
    }
  }

  private fun finishOk(code: String) {
    setResult(Activity.RESULT_OK, Intent().putExtra(EXTRA_CODE, code))
    finish()
  }

  private fun finishCanceled() {
    setResult(Activity.RESULT_CANCELED)
    finish()
  }

  override fun onDestroy() {
    super.onDestroy()
    executor.shutdown()
  }

  private class Rotated(val data: ByteArray, val width: Int, val height: Int)

  private fun rotateLuma(src: ByteArray, w: Int, h: Int, deg: Int): Rotated {
    val d = ((deg % 360) + 360) % 360
    if (d == 0) return Rotated(src, w, h)
    if (d == 180) {
      val out = ByteArray(w * h)
      for (y in 0 until h) for (x in 0 until w) out[(h - 1 - y) * w + (w - 1 - x)] = src[y * w + x]
      return Rotated(out, w, h)
    }
    // 90 / 270：宽高互换
    val out = ByteArray(w * h)
    for (y in 0 until h) for (x in 0 until w) {
      if (d == 90) out[x * h + (h - 1 - y)] = src[y * w + x]
      else out[(w - 1 - x) * h + y] = src[y * w + x]
    }
    return Rotated(out, h, w)
  }

  companion object {
    const val EXTRA_CODE = "code"
    private const val CAM_REQ = 4_713
  }
}
