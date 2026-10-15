#!/usr/bin/env bash
# M3a 门（spec §7）：五步串行，任何一步红即非零退出。
#   ① 工具链预检（java 17 / ANDROID_HOME+NDK / tauri-cli ~2.12 / rustup target / init 生成物的 compileSdk）
#   ② vite build（APK 内嵌 dist，先产）
#   ③ cargo tauri android build --apk --debug --target aarch64（custom-protocol 必须开——debug 不开读 devUrl，装机即白屏）
#   ④ APK 存在 + apksigner verify + 三条产物断言（JNI 符号 / 内嵌 assets / uses-permission 集合）
#      —— 前两条断言跑在 `unzip -p "$APK" lib/arm64-v8a/libapp.so` 导出的副本上（M3b 登记缺陷 ①：装机的字节是包里那份），
#      外加「APK 里只有 arm64-v8a 一个 abi 目录」这条不变量。
#   ⑤ 桌面 dev hook 的静态断言（M3b：门以前不覆盖 `cargo tauri dev` 那条路径；只读配置，不起 dev server）
# 只当移动面的自动门，不当验收：U48–U55 归 docs/superpowers/m3-acceptance.md（两台真机+肉眼）。
# 既有门（workspace 测试/node/gzip/lan_e2e/G1–G8）不并入本脚本——spec §7「全部不动」= 各自照跑。
# 断言（步骤④）跑在产物字节上、不负责新鲜度：源码未变时 cargo 报 Fresh、gradle 报 UP-TO-DATE，不会重写 APK/libapp.so，
#   增量正确性是它们的依赖追踪的职责（步骤④打印尺寸/mtime/两份 sha256，陈旧由读数看得见——包里与 target/ 两份并排）。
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

step "② vite build（APK 内嵌 dist，先产）"
npm run build --prefix crates/app/ui

step "③ cargo tauri android build --apk --debug --target aarch64"
(cd crates/app && cargo tauri android build --apk --debug --target aarch64 --features custom-protocol)

step "④ APK 存在 + 签名验证 + 三条产物断言"
# CLI 2.12.2 的产物目录是 apk/universal/debug/（--target aarch64 也归 universal 变体）——钉实测，不钉计划正文的路径。
# M3b 登记缺陷 ④ 的第二条：以前是 `find -name '*.apk' | head -1`，将来多出一份（release、别的 abi、gradle 换名）就会拿错那去签名与断言。
APK=crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
test -f "$APK" || { echo "没有产物 APK：$APK（步骤③没出东西，或 gradle 改了输出路径）"; exit 1; }
ls -lh "$APK"
"$APKSIGNER" verify "$APK"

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

# 断言 3（C-4 口径）：只数 <uses-permission> **元素**——组件属性里的 android:permission="…DUMP" 是保护属性，不是申请。
# merged manifest 只取**单数**目录 merged_manifest/：`intermediates/` 下 merged_manifest/ 与 merged_manifests/ 各有一份
#   AndroidManifest.xml（实测 2026-10-14 两份字节相同、sha256 一致），旧模式两侧不带斜杠会同时命中、head -1 取哪份看运气——
#   钉单数是为了**取份确定**，不是因为两份内容不同（两份的语义差别没有证据，不编）。
# M3b 登记缺陷 ④ 的第一条：再钉 variant=universalDebug——步骤③只产 universal 变体，以前 head -1 在 variant 之间任选，
#   将来出别的 variant 目录（如 release）就会拿错那份去数权限。
MM=$(find crates/app/gen/android/app/build/intermediates/merged_manifest/universalDebug -name AndroidManifest.xml | head -1 || true)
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
# M3b 平台面（spec §7）：三条新申请逐条断言（不拼一条正则）——漏哪条就说哪条。
# here-string 而不是 `echo "$PERMS" | grep -q`：后者首命中即退出会让 echo 收 SIGPIPE(141)，pipefail 下是假红。
for P in android.permission.FOREGROUND_SERVICE \
         android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING \
         android.permission.POST_NOTIFICATIONS; do
  grep -Fxq "$P" <<<"$PERMS" \
    || { echo "merged manifest 里没有 $P——前台服务/通知起不来（spec §5 那三条申请少了这一条）"; exit 1; }
done
BAD=$(echo "$PERMS" | grep -vE '^(android\.permission\.(INTERNET|FOREGROUND_SERVICE|FOREGROUND_SERVICE_REMOTE_MESSAGING|POST_NOTIFICATIONS)|com\.oschat\.app\.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION)$' || true)
test -z "$BAD" || { echo "多出未申请过的权限（spec §4 红线）：$BAD"; exit 1; }

# M3b 平台面（spec §7）：`<service>` 必须**一个元素里**同时含服务名、exported="false"、remoteMessaging。
# 按元素整体匹配（`<service\b[^>]*>`，[^>] 能吃换行）而不是按行——合并器可能重排属性换行，
# 也可能把 `.KeepAliveService` 补全成 `com.oschat.app.KeepAliveService`，所以只按子串判、不假设相对形式。
# 「恰好一条」数的是**同时含这三项的那个 `<service>` 元素恰好一条**（下面 `hit.length !== 1` 那条）：
# 少一条即红（声明没了），第二条**同样带这三项**也红（有人又加了一条一样的）。
# 口径边界照实说，别把它读成「多任何一条服务都红」：只带其中两项、或三项都不带的第二个 `<service>`
# 落不进 hit，`tags.length` 今天**没有**被断言——那样的多一条门是绿的。
# 补那条断言、以及把末行 PASS 的「U48–U55」括注改成平台面口径，两件事都要重跑这条门才验得，
# 而本档唯一一次合法重编已花在 `ac8a8e3`——两条一起登记给下一个合法重编
# （`docs/superpowers/m3-acceptance.md` §7.3 的 (e)/(f) 位），此处只改注释。
SVC=$(node -e '
const fs = require("fs");
const xml = fs.readFileSync(process.argv[1], "utf8");
const tags = xml.match(/<service\b[^>]*>/g) || [];
const hit = tags.filter(t => t.includes("KeepAliveService")
  && t.includes("android:exported=\"false\"")
  && t.includes("android:foregroundServiceType=\"remoteMessaging\""));
if (hit.length !== 1) {
  throw new Error("KeepAliveService 的声明应为恰好一条（含 exported=false + remoteMessaging），" +
                  "实际命中 " + hit.length + " 条 / <service> 元素共 " + tags.length + " 条");
}
console.log("service 声明 = " + hit[0].replace(/\s+/g, " "));
' "$MM" || true)
test -n "$SVC" || { echo "④ 没能确认 KeepAliveService 声明（上一条 node 的报错就是原因）"; exit 1; }
echo "$SVC"

# 产物指纹放在三条断言**之后**：产物缺失时先由断言给人话，`stat`/`shasum` 的工具报错不会抢在门前出结论。
# 断言跑在字节上、不负责新鲜度（顶注），陈旧至少在这儿看得见。
# M3b 登记缺陷 ①：两份 shasum 并排打——上面两条断言守的是包里那份，target/ 那份只是构建中间物；
# 两者不同 = APK 封板后又重链过（归档那一轮就是 23 分 41 秒），装机的是包里的字节，不是散装的那份。
stat -f '%N %z B mtime=%Sm' "$APK" "$SO" "$PKG_SO"
shasum -a 256 "$PKG_SO" "$SO"

step "⑤ 桌面 dev hook 静态断言（不起 dev server）"
# m2-app-acceptance.md §9 的 dev 项：`cargo tauri dev` 这条路径以前没有任何门覆盖——
# 实测那一轮的读数在 capture/m3b-2026-10-15/desktop-dev.txt（改之前 A/B 红、改之后 C/D 绿）。
# 这里只钉**静态事实**，不真起 dev server：它会开一个窗口并占 UDP 7444（局域网发现端口），
# 门一旦并跑就与真机抢那一格，而这条断言要防的其实是「hook 退回字符串形」那个配置事实。
# 语义锚点（tauri-cli 2.12.2）：dev.rs:148 先 `set_current_dir(dirs.tauri)`，:158 取 `cwd`，
# :181 `Command::current_dir(cwd)`——相对 cwd 因此是**相对 crates/app** 解析的。
DEV_HOOK=$(node -e '
const fs = require("fs"), path = require("path");
const cfg = JSON.parse(fs.readFileSync("crates/app/tauri.conf.json", "utf8"));
const d = cfg.build && cfg.build.beforeDevCommand;
if (!d || typeof d !== "object" || !d.cwd) {
  throw new Error("beforeDevCommand 必须是 {script, cwd} 对象形：字符串形会让 CLI 按 app_paths 猜前端目录，" +
                  "仓根那条路径在 crates/package.json 上 ENOENT（desktop-dev.txt 的 A/B 两发）");
}
const dir = path.resolve("crates/app", d.cwd);
const pkg = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
if (!pkg.scripts || !pkg.scripts.dev) throw new Error(dir + " 的 package.json 里没有 dev 脚本");
console.log("dev hook = `" + d.script + "` @ " + dir + "（dev 脚本：" + pkg.scripts.dev + "）");
' || true)
test -n "$DEV_HOOK" || { echo "⑤ 没能确认 dev hook 的对象形与解析目标（上一条 node 的报错就是原因）"; exit 1; }
echo "$DEV_HOOK"

echo
echo "M3a APK GATE PASS: 五步全绿（真机验收 U48–U55 归 m3-acceptance.md）"
