package com.oschat.app

import org.junit.Assert.assertEquals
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
}
