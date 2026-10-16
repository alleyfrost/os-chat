package com.oschat.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SaveRulesTest {
  @Test
  fun placementFollowsSdkFloorAtApi29() {
    // 29 = Android 10（MediaStore.Downloads 从这里起）。28 及以下只能进应用外置目录。
    assertEquals(SaveRules.PLACEMENT_DOWNLOADS, SaveRules.placementFor(29))
    assertEquals(SaveRules.PLACEMENT_DOWNLOADS, SaveRules.placementFor(37))
    assertEquals(SaveRules.PLACEMENT_APP_DIR, SaveRules.placementFor(28))
    assertEquals(SaveRules.PLACEMENT_APP_DIR, SaveRules.placementFor(24))
  }

  @Test
  fun relativePathIsThePublicDownloadsFolderOurs() {
    // 这一串是 MediaStore 的 RELATIVE_PATH，也是门与验收文档里唯一写给人看的落点。
    assertEquals("Download/oschat", SaveRules.RELATIVE_PATH)
    assertEquals("downloads", SaveRules.PLACEMENT_DOWNLOADS)
    assertEquals("app_dir", SaveRules.PLACEMENT_APP_DIR)
  }

  @Test
  fun inboxBlobGateAcceptsOnlyTheThreeComponentBlobShape() {
    // 门只认收件库 blob 的唯一拼接形状 <root>/blobs/<id>/<name>（crates/osshare/src/store.rs:224
    // blob_path 是全仓唯一拼这串的地方）。入参已是 canonical 串，故这里不出现 `..`。
    val root = "/data/user/0/com.oschat.app"
    // 收：三段的 blob 路径（id/name 各一层，全在 blobs/ 之下）。
    assertTrue(SaveRules.isInboxBlob("$root/blobs/share-42/report.pdf", root))
    // 拒：根上的配置文件与数据库——oschat.toml 与存明文圈子密钥的库文件都在这一层。
    assertFalse(SaveRules.isInboxBlob("$root/oschat.toml", root))
    assertFalse(SaveRules.isInboxBlob("$root/intro.sqlite", root))
    // 拒：同前缀不同目录（本仓 commands.rs:673「同前缀不同目录不能被误杀」的教训反过来用——
    // blobs-evil 不是 blobs，前缀匹配必须以整分量 `blobs/` 为界）。
    assertFalse(SaveRules.isInboxBlob("$root/blobs-evil/share-42/report.pdf", root))
    // 拒：浅于三段（blobs 根、blobs/<id> 目录本身）与深于三段（再多一层目录）。
    assertFalse(SaveRules.isInboxBlob("$root/blobs", root))
    assertFalse(SaveRules.isInboxBlob("$root/blobs/", root))
    assertFalse(SaveRules.isInboxBlob("$root/blobs/share-42", root))
    assertFalse(SaveRules.isInboxBlob("$root/blobs/share-42/nested/report.pdf", root))
    // 拒：空分量（// 拼出来的假形状）与缺名。
    assertFalse(SaveRules.isInboxBlob("$root/blobs//report.pdf", root))
    assertFalse(SaveRules.isInboxBlob("$root/blobs/share-42/", root))
  }
}
