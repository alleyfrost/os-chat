#!/usr/bin/env bash
# M3c：APK **包里那份** libapp.so 的两条字节断言，debug 门与 release 门共用一份（spec §6.2 的「两处各写一遍必然漂」同一条理由）。
# 被 source，不独立跑：调用方先把 $APK 钉好自己的产物路径，本文件用 $APK 解包、判两条，并导出 PKG_SO
# （临时目录里那份解包副本）给调用方的指纹/新鲜度读数用。TMP 的 EXIT trap 由本文件持有——
# 调用方**之后不要再设 EXIT trap**（bash 的 EXIT trap 后来者覆盖前者，设了就把这份的清理顶掉了）。
# 判据、注释、踩坑记录逐字不动：搬自 scripts/m3/android_apk.sh 的 debug ④ 段（M3b 登记缺陷 ① 的现场就在注释里）。

# 两条字节断言跑**包里那份** libapp.so，不跑 target/ 下的散装 cdylib（M3b 登记缺陷 ①）。
# 归档那一轮就是错位现场：APK mtime 18:14:23 vs SO mtime 18:38:04——PASS 断言的字节在 APK 封板后
# 23 分 41 秒被重链过，门守的从来不是装到手机上的那一份。
# nm/strings 只吃文件参数（BSD nm 不吃 stdin），所以 unzip -p 落进临时目录，门退出时删。
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
# abi 目录必须恰好一个 arm64-v8a：今天成立（实测），但没有东西让它继续成立——
# 一旦多出一个 abi，下面按名字取条目就不再是「唯一那一份」，两条断言会静默跑错字节。
ABIS=$(unzip -Z1 "$APK" 'lib/*' | sed -nE 's#^lib/([^/]+)/.*#\1#p' | sort -u || true)
test "$ABIS" = "arm64-v8a" || { echo "APK 里的 abi 目录不是恰好一个 arm64-v8a：[$ABIS]"; exit 1; }
ENTRY=lib/arm64-v8a/libapp.so
# 单条 listing 精确比对，不写 `unzip -Z1 … | grep -q`：grep -q 首命中即退出会让 unzip 收 SIGPIPE(141)。
ENT=$(unzip -Z1 "$APK" "$ENTRY" || true)
test "$ENT" = "$ENTRY" || { echo "APK 里没有 $ENTRY 这一条目"; exit 1; }
PKG_SO="$TMP/libapp.so"
unzip -p "$APK" "$ENTRY" > "$PKG_SO"

# 断言 1：Android JNI 入口必须在被编进 cdylib 的 lib 里出生（Task 2 round 1 的堵点，round 2 的修法）。
# 族名来自 tao 的 android_fn!（app_tauri→com.oschat.app.Rust），不是 MainActivity——后者字面命中恒 0。
JNI=$(nm -D "$PKG_SO" | grep -c 'Java_com_oschat_app_Rust' || true)
echo "JNI 入口符号（Java_com_oschat_app_Rust*）= $JNI"
test "$JNI" -gt 0 || { echo "APK 里的 $ENTRY 没有 Rust JNI 入口——mobile_entry_point 没编进 cdylib，装机必白屏"; exit 1; }

# 断言 2：custom-protocol 把前端 dist 嵌进 libapp.so（**不是** APK 的 assets/）——嵌不上就是白屏。
# 实修（对 brief 的唯一偏离）：grep -q 首命中即退出 → strings 收 SIGPIPE(141)，pipefail 下永远假红；
# 改计数式（grep -c 读尽输入不死管），且能在 stdout 留下命中数读数。
HITS=$(strings -a "$PKG_SO" | grep -cF '/index.html' || true)
echo "内嵌 assets：APK 里的 libapp.so 命中 /index.html 次数 = $HITS"
test "$HITS" -gt 0 || { echo "APK 里的 $ENTRY 没有内嵌的 /index.html——custom-protocol 未生效，装机即白屏"; exit 1; }

# 断言 5（M4z，字节面，debug 与 release **两扇门都上**）：本批新增的那条用户可见文案必须在包里那份字节上出生。
# 这一条补的是 §15.4 登记的 U144——`nm` 符号面只属 debug（release 自 6a6d138 起 strip、桌面 Mach-O 取不出那一族），
# 而文案常量是裸 UTF-8 字面量，strip 动不到它，所以 release 与桌面第一次有了能判红的载体新鲜度判据。
# 判据本体在 scripts/common/carrier_fingerprint.sh（三枚载体共用一份，两处各写一遍必然漂）。
source "$(dirname "${BASH_SOURCE[0]}")/../common/carrier_fingerprint.sh"
assert_carrier_fingerprint "$PKG_SO" "APK 包内 $ENTRY"
