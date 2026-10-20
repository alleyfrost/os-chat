#!/usr/bin/env bash
# M3c release 门（spec §6）：六步串行，任何一步红即非零退出。
#   ① 工具链预检（与 debug 门同一份 scripts/m3/toolchain_check.sh，含 step() 与 CS/APKSIGNER 两把）
#   ② vite build + 前端下限门 es2018 + 分享弹层判据 + content:// 门判据 + CSP 判据（APK 内嵌 dist，先产；判据 scripts/m3/es_floor_judge.mjs 与 scripts/m3/share_sheet_checks.mjs 与 scripts/m3/android_io_checks.mjs 与 scripts/m3/content_uri_checks.mjs 与 scripts/m4/csp_checks.mjs 各一份）
#   ③ cargo tauri android build --apk --target aarch64 --features custom-protocol —— **不带 --debug**
#   ④ 签名配置在场 + 产物恰好一个 + 非 -unsigned + apksigner verify + 指纹逐字等于 fixture + release 的 merged manifest 三条判据
#   ⑤ R8 到底跑没跑（mapping.txt 的在场读数）+ 按注解的三条 keep 规则在场
#   ⑥ 包内字节的两条断言（JNI 入口 / 内嵌 /index.html）——与 debug 门同口径，跑的是**包里那份** libapp.so
# 不复用 debug 门的第③步：那道门钉的是 debug 产物路径与 debug 签名（android_apk.sh 里「钉实测，不钉计划正文的路径」那句就是它的口径）。
# 卫生（spec §6.3）：本脚本全程不 echo 任何口令；keystore.properties 只判在不在、不 cat 内容。
#   本来就没开 set -x；开跑前也别加——第④步任何一句人话都不许带出 env 值。
# 设备序列号不进读数（本脚本不碰 adb，纯本机产物面）。
# 跑法：bash scripts/m3/android_apk_release.sh（仓库根）。需联网，不许 --offline。
set -euo pipefail
cd "$(dirname "$0")/../.."

source "$(dirname "$0")/toolchain_check.sh"

step "② vite build + 前端下限门 + 分享弹层判据 + 搬字节线程面判据（APK 内嵌 dist，先产）"
npm run build --prefix crates/app/ui
# 判据单源在 scripts/m3/es_floor_judge.mjs（离线回归：crates/app/ui/test/es-floor.test.js），与 debug 门同一份。
# 它吃三条：① JS 语法下限 es2018（判红）② CSS 写法下限（判红名单三族，单源 scripts/m3/css_floor_checks.mjs，
# 离线回归 crates/app/ui/test/css-floor-checks.test.js）③ 运行时 API 暴露面（只点名）。
node scripts/m3/es_floor_judge.mjs crates/app/ui/dist \
  || { echo "② 前端产物没过构建下限门（上一条 node 的 stderr 就是原因）"; exit 1; }
# 分享弹层的 CSS 声明判据：单源 scripts/m3/share_sheet_checks.mjs（离线回归：crates/app/ui/test/share-sheet-checks.test.js），与 debug 门同一份。
# 吃的是**源码** glass.css（作者的声明），不是 dist——lightningcss 重写后的形状会随构建器版本漂。
node scripts/m3/share_sheet_checks.mjs crates/app/ui/src/glass.css \
  || { echo "② 分享弹层的 CSS 声明没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }
# 搬字节站点必须在 IO 队列后面：单源 scripts/m3/android_io_checks.mjs（离线回归：crates/app/ui/test/android-io-checks.test.js），与 debug 门同一份。
# 判的是同一批源码 Kotlin——release 变体编译的也是它们，主线程那一发 400 MB 的拷贝不会因为换 build type 就变短。
node scripts/m3/android_io_checks.mjs \
  crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt \
  crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
  || { echo "② 有搬字节的调用排在主线程上（上一条 node 的 stderr 就是原因）"; exit 1; }
# 收 `path: String` 的 IPC 命令必须过 content:// 那道门：单源 scripts/m3/content_uri_checks.mjs
# （离线回归：crates/app/ui/test/content-uri-checks.test.js），与 debug 门同一份。
# 判的是同一批 Rust 源码——release 变体编译的也是它们，content:// 进 File::open 不会因为换 build type 就成功。
# 文件名单由 grep 现取、不写死：今天声明 #[tauri::command] 的只有 commands.rs 一份，将来新开一份名单自己长出来。
# `|| true` 是必须的：find 因 grep 无命中而返非零时，set -e 会在赋值那一行掐掉脚本，下面那句人话永远读不到。
RUST_CMDS=$(find crates/app/src -name '*.rs' -exec grep -l '#\[tauri::command\]' {} + || true)
test -n "$RUST_CMDS" || { echo "② 找不到声明 #[tauri::command] 的 Rust 源文件，content:// 门无法判"; exit 1; }
# shellcheck disable=SC2086  # 名单按空白分词是故意的：路径全在本仓控制下，不含空格。
node scripts/m3/content_uri_checks.mjs $RUST_CMDS \
  || { echo "② 有收 path: String 的命令没过 content:// 门（上一条 node 的 stderr 就是原因）"; exit 1; }
# CSP 判据：单源 scripts/m4/csp_checks.mjs（离线回归：crates/app/ui/test/csp-checks.test.js），与 debug 门同一份。
# release 变体同样带 --features custom-protocol，HTML 响应上贴的就是这一条头；判据吃源码 tauri.conf.json 那串。
node scripts/m4/csp_checks.mjs crates/app/tauri.conf.json \
  || { echo "② CSP 没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }

step "③ cargo tauri android build --apk --target aarch64（release：不带 --debug）"
(cd crates/app && cargo tauri android build --apk --target aarch64 --features custom-protocol)

step "④ 签名配置在场 + 产物 + 签名 + 指纹 + manifest 三条判据"
test -f crates/app/gen/android/app/keystore.properties \
  || { echo "release 门需要签名配置，仓里没有也不该有：crates/app/gen/android/app/keystore.properties 不存在（本机没配好——见计划 Task 11 Step 3）"; exit 1; }
# 产物目录**钉实测**：debug 侧是 outputs/apk/universal/debug/（CLI 2.12.2，--target aarch64 也归 universal 变体），
# release 侧那一条没有读数——照抄常识就是把「不存在」写成断言。目录不存在时脚本先把全量 find 打出来，
# 那条读数就是下一步该钉的路径（这一发的第一次运行本身就是 spec §6.1 要的那发探针）。
REL_DIR=crates/app/gen/android/app/build/outputs/apk/universal/release
if [ ! -d "$REL_DIR" ]; then
  echo "release 产物目录不在位：$REL_DIR"
  echo "outputs/apk 下的全部 APK（按这个读数改脚本，不猜）："
  find crates/app/gen/android/app/build/outputs/apk -name '*.apk' 2>/dev/null || echo "（一发都没有——第③步没出东西）"
  exit 1
fi
APKS=$(find "$REL_DIR" -maxdepth 1 -name '*.apk' | sort || true)
N=$(grep -c '' <<<"$APKS" || true)
test "$N" = 1 || { echo "release 产物目录里应有恰好一个 APK，实际 $N 个（多一条就是有人加了 abi/flavor，取哪份要重新判）：$APKS"; exit 1; }
APK=$(head -1 <<<"$APKS")
ls -lh "$APK"
case "$APK" in
  *-unsigned*) echo "产物是未签名包：$APK —— signingConfig 没接上（看 build.gradle.kts 的 ksReady 与 gradle 那句 error）"; exit 1;;
esac
"$APKSIGNER" verify "$APK"
# 指纹（spec §6.2 断言 3）。**实测标签带签名方案前缀**：build-tools 37.0.0 打的是
#   `V2 Signer: certificate SHA-256 digest: <hex>`
# 行首直接是 `certificate` 的那个形状今天不存在（首发 release 实跑读到的就是带前缀这一种）。
# fixture 那侧是 keytool 的 SHA256: 行归一化来的小写无冒号十六进制；**并排复量的结果是两边逐字相同**
# （2026-10-16 首发实跑，同一串 64 位十六进制），所以放宽的只是抽取式的前缀，**值一位都没放宽**。
# 前缀写成 `.*` 而不是钉死 `V2 Signer:`：真实那截里带一个冒号（`V2 Signer:`），`[^:]*` 吃不过去——
# 抽取式实测错过一次就是这个原因。若多方案各打一行（V2+V3）就交给下面的「恰好一行」计数红给人话，
# 那时取哪一份要重新判，不许静默选第一行。
PRINCERTS=$("$APKSIGNER" verify --print-certs "$APK" || true)
test -n "$PRINCERTS" || { echo "apksigner --print-certs 没出东西，签名读数无法判"; exit 1; }
FP=$(sed -nE 's/^.*certificate SHA-256 digest:[[:space:]]*([0-9a-fA-F:]+)[[:space:]]*$/\1/p' <<<"$PRINCERTS" | tr -d ':' | tr 'A-Z' 'a-z')
# 空串必须单独红：`grep -c '' <<<""` 数出 1 行，只看行数的话抽取失败会一路走到「指纹不符」那句，
# 把人引向「有人换了 keystore」——而真实原因可能是标签又变了（首发实跑就是这么错的，别让它再骗一次）。
test -n "$FP" || { echo "apksigner 的输出里一行 certificate SHA-256 digest 都没读到——标签形状变了，原始输出照抄如下："; echo "$PRINCERTS"; exit 1; }
test "$(grep -c '' <<<"$FP" || true)" = 1 \
  || { echo "apksigner 的输出里 certificate SHA-256 digest 恰好只能有一行（多签名方案各打一行时取哪份要重新判），实际读到：" ; echo "$PRINCERTS"; exit 1; }
WANT=$(tr -d '[:space:]' < scripts/m3/release-signer-fixture.txt)
echo "指纹并排：apksigner=$FP fixture=$WANT"
test "$FP" = "$WANT" \
  || { echo "签名指纹与 fixture 不符——有人换了 keystore，已装机的手机升不了级（spec §6.2 断言 3）"; exit 1; }
# variant 显式钉死：debug 门钉 merged_manifest/universalDebug，这一侧钉 universalRelease。
# 两份都要**指名**，不许 head -1 在 variant 目录之间任选（spec §6.2 断言 4，正是 §7.3(e) 同族缺陷）。
MM=$(find crates/app/gen/android/app/build/intermediates/merged_manifest/universalRelease -name AndroidManifest.xml | head -1 || true)
test -n "$MM" || { echo "找不到 release 的 merged manifest（钉的是 merged_manifest/universalRelease 那一格；目录名变了就照读数改，别放宽成 merged_manifest*）"; exit 1; }
echo "MM=$MM"
# 与 debug 门（`android_apk.sh:115`）同形：吃 node 的 exit code，不吃 stdout 长度。
# 这一发以前抄的是 `|| true` + `test -n "$CHK"`，那个形状对**会先打出前半截读数**的脚本等于吞红（Task 12 评审实测）。
node scripts/m3/manifest_checks.mjs "$MM" || { echo "④ release 的 merged manifest 三条判据没过（上一条 node 的 stderr 就是原因）"; exit 1; }

step "⑤ R8 跑没跑 + 按注解的 keep 规则在场"
# spec §6.4 那一格「必须先复量」的事实：今天 release 块写的是 optimization{enable=true}（AGP 9 的形状），
# 它等不等于旧的 isMinifyEnabled=true、proguardFiles 是否随之生效，没有证据。mapping.txt 在场就是跑了。
MAP=$(find crates/app/gen/android/app/build/outputs/mapping -name mapping.txt 2>/dev/null | sort | head -1 || true)
KEEP=$(grep -c 'app\.tauri\.annotation' crates/app/gen/android/app/proguard-rules.pro || true)
echo "proguard-rules.pro 里按注解的 keep 规则命中数 = $KEEP"
test "$KEEP" -ge 3 || { echo "三条按注解的 keep 规则不在场——反射派发面在 R8 下裸奔（spec §6.4）"; exit 1; }
if [ -n "$MAP" ]; then
  echo "R8 跑过：$(stat -f '%N %z B mtime=%Sm' "$MAP")"
else
  echo "R8 没有产出 mapping.txt：release 今天不混淆。keep 规则照落（按注解保不依赖混淆开着），这一格登记成事实不是假设。"
fi

# ⑤ 的三格取证（Task 11 评审轮登记，spec §6.4 末段）：AGP 默认配置带不带 *Annotation*、
# tauri 的 consumer-rules.pro 对**源码 project 依赖**是否真的传播进 app 的合并配置、mapping 里那三个反射按名字找的名字还在不在。
# 这三格是**读数格、不判红**（Task 11 立这格时 release 从没构建过；2026-10-16 首发后有了读数）——
# 读到什么就往当轮记录里抄什么；三格抄不满就不许写「已确认」。
CFG=$(find crates/app/gen/android/app/build/outputs/mapping -name 'configuration.txt' 2>/dev/null | sort | head -1 || true)
if [ -n "$CFG" ]; then
  echo "合并配置：$(stat -f '%N %z B' "$CFG")"
  echo "  keepattributes 含 Annotation 的行数 = $(grep -c 'keepattributes.*Annotation' "$CFG" || true)"
  # 旧形是 `grep -c 'consumer-rules'`，Task 15 评审 I-3 复量证它数到的那一行（实测 :129）是 **app 自己
  # proguard-rules.pro 里提到 consumer-rules 的注释**被 R8 原样抄进合并配置，不是传播记录（真路径里的词是
  # `consumer_proguard_dir`，不含连字符）。改成按真实段头 + 该段特有的 keep 行各取一发，两者都应为 1。
  echo "  tauri-android 传播进来的 consumer 段头数 = $(grep -cF 'following section is Local project :::tauri-android' "$CFG" || true)（应为 1）"
  echo "  该段特有的 TauriPlugin public keep 行数 = $(grep -cF 'TauriPlugin public class' "$CFG" || true)（应为 1；app 自己那份写作「TauriPlugin class * { *; }」，不含 public）"
else
  echo "configuration.txt 读不到（AGP 9.3.1 是否产出这份文件没有读数；只报读不到，不判红）"
  find crates/app/gen/android/app/build/outputs/mapping -maxdepth 3 -type f 2>/dev/null | head -10
fi
if [ -n "$MAP" ]; then
  # **单引号**：双引号串里的反引号是命令替换，第一跑那句 `` `on -> a` `` 真被当成命令执行了
  # （stderr 打「on: command not found」，读数本身没坏——R8 的判据靠的是上面 mapping.txt 的在场，不是这一行文案）。
  echo 'mapping.txt 里反射按名字找的那三段原文（名字被改即反射失联，on -> a 这种就是坏了）：'
  grep -A6 -E '^(com\.oschat\.app\.(KeepAliveArgs|NotifyArgs)|app\.tauri\.plugin\.Plugin) ->' "$MAP" || echo "  三个类头一条都没命中——把 mapping.txt 的头 50 行抄进 acceptance 再判"
fi

step "⑥ 包内字节两条断言（跑包里那份，不跑 target/ 的散装 cdylib）"
# 判据在 scripts/m3/apk_payload_checks.sh 一份里，与 debug 门共用（Step 2 抽的就是它）。
# 它吃 $APK、导出 $PKG_SO（下面指纹/shasum 的读数要用），自己持有 TMP 与 EXIT trap。
source "$(dirname "$0")/apk_payload_checks.sh"
# 指纹与新鲜度读数（断言之后才打，理由同 debug 门：产物缺失时先由断言给人话）。
# release 的 cdylib 路径**不作断言**：target/<triple>/release/ 这一格今天没有读数，读不到就只报读不到。
SO=$(find target/aarch64-linux-android/release -maxdepth 1 -name libapp.so 2>/dev/null | head -1 || true)
if [ -n "$SO" ]; then stat -f '%N %z B mtime=%Sm' "$APK" "$SO" "$PKG_SO"; shasum -a 256 "$PKG_SO" "$SO"
else echo "target/aarch64-linux-android/release/libapp.so 读不到（只报读数，不判红）"; stat -f '%N %z B mtime=%Sm' "$APK" "$PKG_SO"; fi

echo
echo "M3c RELEASE GATE PASS: 六步全绿（release APK 装机那一发另计，不在本门职责内）"
