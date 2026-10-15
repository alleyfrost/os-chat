#!/usr/bin/env bash
# M3a 开发机工具链安装（spec §2，用户已授权：命令行工具链，不装 Android Studio）。
# 幂等：已在位即跳过。跑法：bash scripts/m3/toolchain_setup.sh
set -euo pipefail
# ③b 要按 init 生成物读 compileSdk，所以本脚本也站在仓库根跑（同 android_apk.sh 开头那句 cd）。
cd "$(dirname "$0")/../.."

zshenv="$HOME/.zshenv"
SDK="$HOME/Library/Android/sdk"

echo "== ① JDK 17（brew openjdk@17）"
brew list --versions openjdk@17 >/dev/null 2>&1 || brew install openjdk@17
JH="$(brew --prefix openjdk@17)/libexec/openjdk.jdk/Contents/Home"
"$JH/bin/java" -version

echo "== ② SDK cmdline-tools"
mkdir -p "$SDK/cmdline-tools"
if [ ! -x "$SDK/cmdline-tools/latest/bin/sdkmanager" ]; then
  curl -fsSL -o /tmp/oschat-clt.zip \
    https://dl.google.com/android/repository/commandlinetools-mac-11076708_latest.zip
  unzip -q /tmp/oschat-clt.zip -d "$SDK/cmdline-tools"
  mv "$SDK/cmdline-tools/cmdline-tools" "$SDK/cmdline-tools/latest"
fi
SM="$SDK/cmdline-tools/latest/bin/sdkmanager"

echo "== ③ platform-tools + NDK（r27 取仓库内最高 27.x）"
# yes 喂许可证必然以 SIGPIPE(141) 结束：pipefail 会把这条判成失败（首跑靠运气，复跑必炸③）。
# 所以这一段单独关掉 pipefail，再取 sdkmanager 自己的退出码。
set +o pipefail
yes | "$SM" --licenses >/dev/null 2>&1
lic_rc=${PIPESTATUS[1]}
set -o pipefail
[ "$lic_rc" -eq 0 ] || { echo "sdkmanager --licenses 失败 rc=$lic_rc"; exit 1; }
"$SM" --install "platform-tools"
# NDK 主版本换版（spec §9 的 r26 退路）不能只改这里：④/④b 的守卫是「写过即跳过」，
# 且导出的全是绝对路径。换版三步：① 改正则主版本 ② 删 ~/.zshenv 里 M3a 的两个块 ③ 重跑本脚本。
# M3b 登记缺陷 ②：这条是「赋值取自管道」，`set -euo pipefail`（本文件开头）下 sdkmanager 不在位、
# 或在位但列表里没有 ndk;27.x 时，shell 死在这一行，下面那句告诉操作者该装什么的人话永远不打印。
# 补 `|| true` 把判定交回下一条显式守卫——与 android_apk.sh 里 CS=/APKSIGNER= 两段的既有写法同构。
NDK_VER=$("$SM" --list 2>/dev/null | grep -oE 'ndk;27\.[0-9]+\.[0-9]+' | sort -uV | tail -1 || true)
[ -n "$NDK_VER" ] || { echo "sdkmanager --list 里没有 ndk;27.x——人工核对列表再重跑"; exit 1; }
"$SM" --install "$NDK_VER"

echo "== ③b platforms + build-tools（M3b 登记缺陷 ④ 的第三条：以前全文只装 platform-tools 与 NDK，新机器「本脚本绿、门红」）"
# compileSdk 以 init 生成物为准（与门步骤①同一条读法）。SDK 仓库不再发布裸 `platforms;android-37`
# （实测 sdkmanager --list 给的是 platforms;android-37.0，在位目录也是 android-37.0），所以按前缀在列表里取，不硬拼包名。
CS=$(grep -oE 'compileSdk *= *[0-9]+' crates/app/gen/android/app/build.gradle.kts | grep -oE '[0-9]+' || true)
[ -n "$CS" ] || { echo "读不出 compileSdk——gen/android 的 init 生成物没入仓？先跑 cargo tauri android init"; exit 1; }
PLAT=$("$SM" --list 2>/dev/null | grep -oE "platforms;android-${CS}(\.[0-9]+)?" | sort -uV | head -1 || true)
[ -n "$PLAT" ] || { echo "sdkmanager --list 里没有 platforms;android-$CS.*（build.gradle.kts 的 compileSdk=$CS）"; exit 1; }
BT="build-tools;37.0.0"
# --list_installed 的读数取进变量再逐条子串判：`| grep -q` 首命中即退出会让 sdkmanager 收 SIGPIPE(141)。
INST=$("$SM" --list_installed 2>/dev/null || true)
for p in "$PLAT" "$BT"; do
  case "$INST" in
    *"$p"*) echo "已在位：$p" ;;
    *) "$SM" --install "$p" ;;
  esac
done

echo "== ④ 环境变量落 ~/.zshenv（bash 兼容语法：门脚本要 source 它）"
# 守卫键取本脚本自己的标记注释，不取 `^export JAVA_HOME=`——别人机器上先有任何一个 JDK 的
# JAVA_HOME 就会整块跳过，ANDROID_HOME/NDK 永不导出，脚本却照样报「就绪」（静默假绿）。
if ! grep -qF '—— M3a Android 工具链' "$zshenv" 2>/dev/null; then
  cat >> "$zshenv" <<EOF

# —— M3a Android 工具链（scripts/m3/* 依赖，勿删；bash 兼容语法） ——
export JAVA_HOME="$JH"
export PATH="\$JAVA_HOME/bin:\$PATH"
export ANDROID_HOME="$SDK"
export ANDROID_NDK_HOME="$SDK/ndk/__NDK_VER__"
export ANDROID_NDK_ROOT="\$ANDROID_NDK_HOME"
export PATH="\$ANDROID_HOME/platform-tools:\$ANDROID_HOME/cmdline-tools/latest/bin:\$PATH"
EOF
fi
sed -i '' "s|__NDK_VER__|${NDK_VER#ndk;}|" "$zshenv"

# 交叉编译 env：cargo check/build 会跑依赖的 build script——ring 的 cc-rs 要 CC/AR/LINKER，
# easytier 依赖的 kcp-sys 用 bindgen（走 libclang，不认 NDK 包装脚本），必须显式 NDK sysroot。
# 缺这一段的表现：`--target aarch64-linux-android` 报 failed to find tool "aarch64-linux-android-clang"
# 与 ikcp.h 的 'stdlib.h' file not found（M0 当时只装了 rustup target，没装 NDK，故未见此错）。
echo "== ④b 交叉编译 env（cc-rs / bindgen 走 NDK）"
TC="$SDK/ndk/${NDK_VER#ndk;}/toolchains/llvm/prebuilt/darwin-x86_64"
if ! grep -qF '—— M3a Android 交叉编译 env' "$zshenv" 2>/dev/null; then
  cat >> "$zshenv" <<EOF

# —— M3a Android 交叉编译 env（cc-rs / bindgen 走 NDK，勿删；bash 兼容语法） ——
export CC_aarch64_linux_android="$TC/bin/aarch64-linux-android24-clang"
export CXX_aarch64_linux_android="$TC/bin/aarch64-linux-android24-clang++"
export AR_aarch64_linux_android="$TC/bin/llvm-ar"
export LINKER_aarch64_linux_android="$TC/bin/aarch64-linux-android24-clang"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$TC/sysroot --target=aarch64-linux-android24"
EOF
fi

echo "== ⑤ tauri-cli ~2.12（与 Cargo.lock tauri 2.12.x 同代——conf schema 与 CLI 强耦合，肉眼门定版教训）"
. "$zshenv"
cargo tauri --version 2>/dev/null | grep -q '2\.12' \
  || cargo install --locked tauri-cli --version "~2.12"

echo "== ⑥ rustup target（M0 时装过，这里只补位）"
rustup target add aarch64-linux-android

echo
echo "工具链就绪：$(cargo tauri --version) / $("$JH/bin/java" -version 2>&1 | head -1) / $SDK / $NDK_VER"
