// content:// 显示名的唯一取法（M4e 抽自 SharePlugin.displayName）。
// 两条读路（分享入向的 stage、发件暂存的 stageForSend）要的是同一个名字形状，各写一遍就是两张表。
// 日志口径同 spec §3 末：只报「查询失败」这一句固定文案，uri 与异常原文都不进日志。
package com.oschat.app

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log

object ContentMeta {
  private const val TAG = "oschat-content"

  // 查得到 DISPLAY_NAME 就用它；查不到（provider 不实现该列、光标为空、抛异常）退回 lastPathSegment。
  // 返回可空：调用方（ShareRules.storedName）负责把空串/null 变成 oschat-<序号> 兜底名。
  fun displayName(resolver: ContentResolver, uri: Uri): String? {
    try {
      resolver
        .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { c ->
          val i = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
          if (c.moveToFirst() && i >= 0 && !c.isNull(i)) return c.getString(i)
        }
    } catch (e: Exception) {
      Log.w(TAG, "display name query failed")
    }
    return uri.lastPathSegment
  }
}
