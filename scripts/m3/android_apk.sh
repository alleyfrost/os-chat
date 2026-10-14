#!/usr/bin/env bash
# M3a 门（spec §7）：四步串行，任何一步红即非零退出。
#   ① 工具链预检（java 17 / ANDROID_HOME+NDK / tauri-cli ~2.12 / rustup target / init 生成物的 compileSdk）
#   ② vite build（APK 内嵌 dist，先产）
#   ③ cargo tauri android build --apk --debug --target aarch64（custom-protocol 必须开——debug 不开读 devUrl，装机即白屏）
#   ④ APK 存在 + apksigner verify + 三条产物断言（JNI 符号 / 内嵌 assets / uses-permission 集合）
# 只当移动面的自动门，不当验收：U48–U55 归 docs/superpowers/m3-acceptance.md（两台真机+肉眼）。
# 既有门（workspace 测试/node/gzip/lan_e2e/G1–G8）不并入本脚本——spec §7「全部不动」= 各自照跑。
# 断言（步骤④）跑在产物字节上、不负责新鲜度：源码未变时 cargo 报 Fresh、gradle 报 UP-TO-DATE，不会重写 APK/libapp.so，
#   增量正确性是它们的依赖追踪的职责（步骤④打印尺寸/mtime/sha256，陈旧由读数看得见）；真机 U48 的第一屏就是 dist 内容。
# 版本钉数（spec §2 决策规则，2026-10-14 Task 2 实测定）：compileSdk 37 / targetSdk 37 / minSdk 24 /
#   build-tools 37.0.0 / gradle wrapper 9.6.1 / AGP 9.3.1 / Kotlin 2.2.10；NDK r27.x 取在位最高。
# NDK 换版三步：本脚本不做选版，只验证 ANDROID_NDK_HOME 指向的目录在位可用（步骤①的 test -d）。
#   取在位最高 27.x 的正则、以及两个 M3a 块的 ~/.zshenv 导出都在 scripts/m3/toolchain_setup.sh。
#   换主版本 = ① 改 toolchain_setup.sh 里的 27 系正则 ② 删 ~/.zshenv 里 M3a 两个块 ③ 重跑 scripts/m3/toolchain_setup.sh。
#
# 跑法：bash scripts/m3/android_apk.sh（仓库根）。首次构建需联网，不许 --offline。
set -euo pipefail
cd "$(dirname "$0")/../.."

# 门不假设交互 shell：工具链环境变量都写在 ~/.zshenv（bash 兼容 export 语法）。
[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"

step() { echo; echo "== $*"; }

SO=target/aarch64-linux-android/debug/libapp.so

step "① 工具链预检"
java -version 2>&1 | head -1
java -version 2>&1 | grep -q 'version "17' || { echo "JDK 必须 17（brew openjdk@17）"; exit 1; }
: "${ANDROID_HOME:?ANDROID_HOME 未设（~/.zshenv）}"
: "${ANDROID_NDK_HOME:?ANDROID_NDK_HOME 未设（~/.zshenv）}"
test -x "$ANDROID_HOME/platform-tools/adb"
test -d "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
# 没有裸 tauri 可执行文件：cargo install tauri-cli 出的是 cargo-tauri，只能走 `cargo tauri`。
cargo tauri --version | grep -qE 'tauri-cli 2\.12' \
  || { echo "tauri-cli 必须 ~2.12（与 Cargo.lock tauri 2.12.x 同源——肉眼门定版教训）"; exit 1; }
# here-string 而不是 `cmd | grep -q`：后者首命中即退出会让上游收 SIGPIPE(141)，pipefail 下变成假红（断言 2 已踩过一次）。
RT=$(rustup target list --installed || true)
grep -Fxq aarch64-linux-android <<<"$RT" \
  || { echo "rustup 缺 aarch64-linux-android target（rustup target add aarch64-linux-android）"; exit 1; }
CS=$(grep -oE 'compileSdk *= *[0-9]+' crates/app/gen/android/app/build.gradle.kts | grep -oE '[0-9]+' || true)
test -n "$CS" || { echo "gen/android 的 compileSdk 读不出来——init 生成物没入仓？"; exit 1; }
# SDK 仓库不再发布裸 `platforms;android-37`，在位目录是 android-37.0 → 前缀 glob，不钉死小版本。
ls -d "$ANDROID_HOME"/platforms/android-${CS}* >/dev/null 2>&1 \
  || { echo "platforms;android-$CS.* 未装（以 init 生成物为准，spec §2）"; exit 1; }
APKSIGNER=$(ls "$ANDROID_HOME"/build-tools/*/apksigner 2>/dev/null | sort -V | tail -1 || true)
test -n "$APKSIGNER" || { echo "build-tools 未装（$ANDROID_HOME/build-tools 下没有 apksigner）"; exit 1; }
echo "compileSdk=$CS apksigner=$APKSIGNER"

step "② vite build（APK 内嵌 dist，先产）"
npm run build --prefix crates/app/ui

step "③ cargo tauri android build --apk --debug --target aarch64"
(cd crates/app && cargo tauri android build --apk --debug --target aarch64 --features custom-protocol)

step "④ APK 存在 + 签名验证 + 三条产物断言"
# CLI 2.12.2 的产物目录是 apk/universal/debug/（--target aarch64 也归 universal 变体）——钉实测，不钉计划正文的路径。
APK=$(find crates/app/gen/android/app/build/outputs/apk -name '*.apk' | head -1 || true)
test -n "$APK" || { echo "找不到任何 APK 产物"; exit 1; }
ls -lh "$APK"
"$APKSIGNER" verify "$APK"

# 断言 1：Android JNI 入口必须在被编进 cdylib 的 lib 里出生（Task 2 round 1 的堵点，round 2 的修法）。
# 族名来自 tao 的 android_fn!（app_tauri→com.oschat.app.Rust），不是 MainActivity——后者字面命中恒 0。
JNI=$(nm -D "$SO" | grep -c 'Java_com_oschat_app_Rust' || true)
echo "JNI 入口符号（Java_com_oschat_app_Rust*）= $JNI"
test "$JNI" -gt 0 || { echo "libapp.so 没有 Rust JNI 入口——mobile_entry_point 没编进 cdylib，装机必白屏"; exit 1; }

# 断言 2：custom-protocol 把前端 dist 嵌进 libapp.so（**不是** APK 的 assets/）——嵌不上就是白屏。
# 实修（对 brief 的唯一偏离）：grep -q 首命中即退出 → strings 收 SIGPIPE(141)，pipefail 下永远假红；
# 改计数式（grep -c 读尽输入不死管），且能在 stdout 留下命中数读数。
HITS=$(strings -a "$SO" | grep -cF '/index.html' || true)
echo "内嵌 assets：libapp.so 命中 /index.html 次数 = $HITS"
test "$HITS" -gt 0 || { echo "libapp.so 里没有内嵌的 /index.html——custom-protocol 未生效，装机即白屏"; exit 1; }

# 断言 3（C-4 口径）：只数 <uses-permission> **元素**——组件属性里的 android:permission="…DUMP" 是保护属性，不是申请。
# merged manifest 只取**单数**目录 merged_manifest/：`intermediates/` 下 merged_manifest/ 与 merged_manifests/ 各有一份
#   AndroidManifest.xml（实测 2026-10-14 两份字节相同、sha256 一致），旧模式两侧不带斜杠会同时命中、head -1 取哪份看运气——
#   钉单数是为了**取份确定**，不是因为两份内容不同（两份的语义差别没有证据，不编）。
MM=$(find crates/app/gen/android/app/build/intermediates -path '*/merged_manifest/*' -name AndroidManifest.xml | head -1 || true)
test -n "$MM" || { echo "找不到 merged manifest，权限门无法判"; exit 1; }
PERMS=$(grep -oE '<uses-permission android:name="[^"]+"' "$MM" | sed -E 's/.*name="([^"]+)".*/\1/' | sort -u || true)
echo "uses-permission 申请集："
echo "$PERMS"
# 在位侧（F-1）：BAD 只拦「多」，删掉 INTERNET 会静默假绿——网络面是 spec §4 红线，必须拦「少」。
# PERMS 已被 sed 剥成裸名字 + sort -u，所以整行精确匹配（grep -Fxq），不匹配 XML 片段；
# 走 here-string 而非 `echo | grep -q`——后者首命中即退出会让 echo 收 SIGPIPE(141)，pipefail 下是假红
# （bash 实测：4000 条权限名 / 182,920 B 时 `echo|grep -Fxq` rc=141 且 PIPESTATUS=[141 0]，同输入 here-string 绿）。
grep -Fxq 'android.permission.INTERNET' <<<"$PERMS" \
  || { echo "merged manifest 里没有 android.permission.INTERNET——网络面直接瘫，spec §4 红线"; exit 1; }
BAD=$(echo "$PERMS" | grep -vE '^(android\.permission\.INTERNET|com\.oschat\.app\.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION)$' || true)
test -z "$BAD" || { echo "多出未申请过的权限（spec §4 红线）：$BAD"; exit 1; }

# 产物指纹放在三条断言**之后**：产物缺失时先由断言给人话，`stat`/`shasum` 的工具报错不会抢在门前出结论。
# 断言跑在字节上、不负责新鲜度（顶注），陈旧至少在这儿看得见。
stat -f '%N %z B mtime=%Sm' "$APK" "$SO"
shasum -a 256 "$SO"

echo
echo "M3a APK GATE PASS: 四步全绿（真机验收 U48–U55 归 m3-acceptance.md）"
