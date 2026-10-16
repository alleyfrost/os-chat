// M3c 另存出向的纯判据（spec §5.1）：placement 的字面值是 Kotlin↔Rust 之间的协议，
// Rust 侧 save_media_copy 拿它查文案表——两侧各有一份拼法就是第二张表，必须逐字相同。
package com.oschat.app

object SaveRules {
  const val PLACEMENT_DOWNLOADS = "downloads"
  const val PLACEMENT_APP_DIR = "app_dir"

  // MediaStore 的 RELATIVE_PATH 是「主目录相对路径」，不带外部存储根。
  const val RELATIVE_PATH = "Download/oschat"

  // 29 = Build.VERSION_CODES.Q。写死字面量而不是引用 android.os.Build：
  // 单测跑在 JVM 上，android.jar 的方法会抛「not mocked」，常量引用虽能内联但没必要赌。
  fun placementFor(sdkInt: Int): String =
    if (sdkInt >= 29) PLACEMENT_DOWNLOADS else PLACEMENT_APP_DIR
}
