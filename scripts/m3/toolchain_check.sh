#!/usr/bin/env bash
# M3c：android_apk.sh 的第①步抽成一份，debug 门与 release 门共用（spec §6.1「同一工具链预检之后」）。
# 被 source，不独立跑：它依赖调用方已经 cd 到仓库根（两条门各自第 22 行就做这件事）。
# 判据、注释、踩坑记录**逐字不动**——搬一次就漂一次，所以这里的改动只有「文件换了」这一件事。
# 导出给调用方的两把：CS（compileSdk，从 gen/android 的 build.gradle.kts 读）、APKSIGNER（build-tools 里在位最高那发）。

step() { echo; echo "== $*"; }

# 门不假设交互 shell：工具链环境变量都写在 ~/.zshenv（bash 兼容 export 语法）。
[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"

step "① 工具链预检"
# `java -version 2>&1 | head -1` 是 SIGPIPE 假红的原型：OpenJDK 打三行，head 读一行就关管道，
# 写侧收 141，pipefail 下整条门死掉且不给任何消息；`| grep -q` 那半截更糟——SIGPIPE 会走进 `||` 分支，
# 把 JDK 版本没问题的人误报成版本不对（M3b 登记缺陷 ③）。改成先取进变量、再用 here-string 喂 head/grep。
JV=$(java -version 2>&1 || true)
head -1 <<<"$JV"
grep -q 'version "17' <<<"$JV" || { echo "JDK 必须 17（brew openjdk@17）"; exit 1; }
: "${ANDROID_HOME:?ANDROID_HOME 未设（~/.zshenv）}"
: "${ANDROID_NDK_HOME:?ANDROID_NDK_HOME 未设（~/.zshenv）}"
test -x "$ANDROID_HOME/platform-tools/adb"
test -d "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
# 没有裸 tauri 可执行文件：cargo install tauri-cli 出的是 cargo-tauri，只能走 `cargo tauri`。
TV=$(cargo tauri --version 2>&1 || true)
grep -qE 'tauri-cli 2\.12' <<<"$TV" \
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
