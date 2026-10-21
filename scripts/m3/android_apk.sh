#!/usr/bin/env bash
# M3a 门（spec §7）：五步串行，任何一步红即非零退出。
#   ① 工具链预检（java 17 / ANDROID_HOME+NDK / tauri-cli ~2.12 / rustup target / init 生成物的 compileSdk）
#   ② vite build + 前端下限门 es2018 + 分享弹层判据 + 搬字节线程面判据 + content:// 门判据 + CSP 判据（APK 内嵌 dist，先产；判据 scripts/m3/es_floor_judge.mjs 与 scripts/m3/share_sheet_checks.mjs 与 scripts/m3/android_io_checks.mjs 与 scripts/m3/content_uri_checks.mjs 与 scripts/m4/csp_checks.mjs 各一份）
#   ③ cargo tauri android build --apk --debug --target aarch64（custom-protocol 必须开——debug 不开读 devUrl，装机即白屏）
#   ④ APK 存在 + apksigner verify + 四条产物断言（JNI 符号 / 内嵌 assets / 落盘腿符号（M4w，只属 debug）/ merged manifest 的三条判据：权限集 + <service> 总量 + 分享 filter）
#      —— 前两条断言跑在 `unzip -p "$APK" lib/arm64-v8a/libapp.so` 导出的副本上（M3b 登记缺陷 ①：装机的字节是包里那份），
#      外加「APK 里只有 arm64-v8a 一个 abi 目录」这条不变量。
#   ⑤ 桌面 dev hook 的静态断言（M3b：门以前不覆盖 `cargo tauri dev` 那条路径；只读配置，不起 dev server）
# 只当移动面的自动门，不当验收：真机那一半（两台真机+肉眼）不在这个脚本的职责里。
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

SO=target/aarch64-linux-android/debug/libapp.so

source "$(dirname "$0")/toolchain_check.sh"

step "② vite build + 前端下限门 + 分享弹层判据 + 搬字节线程面判据（APK 内嵌 dist，先产）"
npm run build --prefix crates/app/ui
# 判据单源在 scripts/m3/es_floor_judge.mjs（离线回归：crates/app/ui/test/es-floor.test.js）。
# 它吃三条：① JS 语法下限 es2018（判红）② CSS 写法下限（判红名单三族，单源 scripts/m3/css_floor_checks.mjs，
# 离线回归 crates/app/ui/test/css-floor-checks.test.js）③ 运行时 API 暴露面（只点名）。
# 吃 exit code 不吃 stdout——与 ④ 的 manifest 门同一口径。
node scripts/m3/es_floor_judge.mjs crates/app/ui/dist \
  || { echo "② 前端产物没过构建下限门（上一条 node 的 stderr 就是原因）"; exit 1; }
# 分享弹层的 CSS 声明判据：单源 scripts/m3/share_sheet_checks.mjs（离线回归：crates/app/ui/test/share-sheet-checks.test.js）。
# 吃的是**源码** glass.css（作者的声明），不是 dist——同一步里跑，是因为它和前端的产物一起进 APK。
node scripts/m3/share_sheet_checks.mjs crates/app/ui/src/glass.css \
  || { echo "② 分享弹层的 CSS 声明没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }
# 搬字节站点必须在 IO 队列后面：单源 scripts/m3/android_io_checks.mjs（离线回归：crates/app/ui/test/android-io-checks.test.js）。
# 吃的也是**源码** Kotlin（两个插件文件），理由与 glass.css 那格一样——它们编译进这一发 APK。
# 跑在第③步**之前**：这一判红意味着有一发 400 MB 的拷贝压在 UI 线程上（M4f 的真机根因），
# 而那要重编十分钟 + 装机 + 真机轮才看得见；离线先判掉，别把 ANR 留到设备上取证。
node scripts/m3/android_io_checks.mjs \
  crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt \
  crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
  || { echo "② 有搬字节的调用排在主线程上（上一条 node 的 stderr 就是原因）"; exit 1; }
# 收 `path: String` 的 IPC 命令必须过 content:// 那道门：单源 scripts/m3/content_uri_checks.mjs
# （离线回归：crates/app/ui/test/content-uri-checks.test.js）。判的是 Rust 源码，编译进这一发 APK，理由同上两格。
# 文件名单由 grep 现取、不写死：今天声明 #[tauri::command] 的只有 commands.rs 一份，将来新开一份名单自己长出来，
# 不会出现「门只看老那份、新那份没人管」。`|| true` 是必须的——find 因 grep 无命中而返非零时，
# set -e 会在赋值那一行就把脚本掐掉，下面那句人话永远读不到（bash 3.2 实测 EXIT=1、零输出）。
RUST_CMDS=$(find crates/app/src -name '*.rs' -exec grep -l '#\[tauri::command\]' {} + || true)
test -n "$RUST_CMDS" || { echo "② 找不到声明 #[tauri::command] 的 Rust 源文件，content:// 门无法判"; exit 1; }
# 这一判红意味着 Android 选择器交回的 content:// 串会直接进 File::open，症状是一句假话「要发送的文件不存在或已被移动」。
# M4e 就是这么漏了局域网面那一发（lan_send_file 修在 6665a70），而那个缺陷在离线环境里测不到
# （要一条真 URI + 一条 Kotlin 通道 + 一个同 L2 的对端；U98 本轮就被网络挡住）——测不到的机制就用判据钉住。
# shellcheck disable=SC2086  # 名单按空白分词是故意的：路径全在本仓控制下，不含空格。
node scripts/m3/content_uri_checks.mjs $RUST_CMDS \
  || { echo "② 有收 path: String 的命令没过 content:// 门（上一条 node 的 stderr 就是原因）"; exit 1; }
# CSP 判据：单源 scripts/m4/csp_checks.mjs（离线回归：crates/app/ui/test/csp-checks.test.js）。
# 手机这一档也要跑，是因为第③步带了 --features custom-protocol：tauri-build 2.7.2 src/lib.rs:593-611 把
# is_dev() 定义为「编译时没有 custom-protocol」，manager/mod.rs:361-370 的 fn csp() 只在 !is_dev() 时读 security.csp，
# 于是这一发 APK 加载的是打包资产、HTML 响应上真贴了这一条头（dev 面一条都没有）。
# 判的是源码 tauri.conf.json 那串——它由 codegen 编进这一发二进制，与上面几格同吃源码的形状。
node scripts/m4/csp_checks.mjs crates/app/tauri.conf.json \
  || { echo "② CSP 没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }

step "③ cargo tauri android build --apk --debug --target aarch64"
(cd crates/app && cargo tauri android build --apk --debug --target aarch64 --features custom-protocol)

step "④ APK 存在 + 签名验证 + 四条产物断言"
# CLI 2.12.2 的产物目录是 apk/universal/debug/（--target aarch64 也归 universal 变体）——钉实测，不钉计划正文的路径。
# M3b 登记缺陷 ④ 的第二条：以前是 `find -name '*.apk' | head -1`，将来多出一份（release、别的 abi、gradle 换名）就会拿错那去签名与断言。
APK=crates/app/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
test -f "$APK" || { echo "没有产物 APK：$APK（步骤③没出东西，或 gradle 改了输出路径）"; exit 1; }
ls -lh "$APK"
"$APKSIGNER" verify "$APK"

# 两条字节断言 + abi/条目的取份判据在 scripts/m3/apk_payload_checks.sh 一份里（debug 与 release 共用）。
# 它导出 PKG_SO 给下面的指纹/shasum 读数；TMP 与它的 EXIT trap 由那份文件自己持有。
source "$(dirname "$0")/apk_payload_checks.sh"

# 断言 4（M4w，字节面，**只属 debug 门**）：落盘那两条 fsync 函数必须在包里那份字节上出生。
# 判的是 U142 那一格——`crates/osshare/tests/durability.rs` 判源码形状，形状对了不代表封进 APK 的
# 是这一批字节；「源码修了、载体没修」在 2026-10-21 就是活现场（载体是 10-20 15:37 那枚）。
# 前对照实测（同一枚探针，台账 §15.2）：修前 debug `.so` 两个计数 0/0、修后包内那份 1/3——它不会永久绿。
# 为什么不上 release 门：release 那份自 `[profile.release] strip = true`（6a6d138，2026-10-20）之后
# 本地符号全剥，`nm` 全文只有一行、两个计数恒 0（本轮新 release 包内实测），同一条判据在 release 门上必假红。
DUR_FILE=$(nm "$PKG_SO" 2>/dev/null | grep -c 'osshare10durability9sync_file' || true)
DUR_DIR=$(nm "$PKG_SO" 2>/dev/null | grep -c 'osshare10durability11sync_dir_of' || true)
echo "落盘腿符号（osshare::durability）：sync_file=$DUR_FILE sync_dir_of=$DUR_DIR"
test "$DUR_FILE" -gt 0 -a "$DUR_DIR" -gt 0 || {
  echo "APK 里的 $ENTRY 没有 osshare::durability 的两条腿——包里封的是 U140 落盘修复之前的字节（重编这一发没带上它）"
  exit 1; }

# 断言 3（M3c）：权限集 / <service> 恰好一条（含 §7.3(e) 的 tags.length 那一格）/ 分享 <intent-filter> 恰好一条。
# 三条判据搬到 scripts/m3/manifest_checks.mjs 一份里，debug 与 release 两道门共用同一套——
# 以前它们是脚本内联的两段（权限的 bash 逐条 grep + service 的 node -e），同一个判据在两条门上各写一遍一定会漂，
# 而 §7.3(e) 那种「只数命中不数总量」的洞正是这么活到今天的。
# 取份口径一字未动（M3b 登记缺陷 ④ 的两条）：merged_manifest **单数**目录 + variant 显式钉死 universalDebug。
#   钉单数是因为 intermediates/ 下 merged_manifest/ 与 merged_manifests/ 各有一份（2026-10-14 实测两份字节相同、内容差别无证据），
#   两侧不带斜杠会同时命中、head -1 取哪份看运气；步骤③只产 universal 变体，将来出别的 variant 目录就会拿错那份去数。
MM=$(find crates/app/gen/android/app/build/intermediates/merged_manifest/universalDebug -name AndroidManifest.xml | head -1 || true)
test -n "$MM" || { echo "找不到 merged manifest，三条判据无法判"; exit 1; }
# 这一道吃 node 的 **exit code**，不吃「stdout 空不空」：脚本过了①就会把权限读数打到 stdout，
# 拿 `|| true` + `test -n "$CHK"` 的老形状判它，删掉 <service> 那发红也会因 stdout 非空而被读成绿、门一路走到 PASS 行
# （Task 12 评审实测的回归；旧的 `node -e` 失败时吐 0 字节，所以那个形状以前是活的）。
node scripts/m3/manifest_checks.mjs "$MM" || { echo "④ merged manifest 的三条判据没过（上一条 node 的 stderr 就是原因）"; exit 1; }

# 产物指纹放在三条断言**之后**：产物缺失时先由断言给人话，`stat`/`shasum` 的工具报错不会抢在门前出结论。
# 断言跑在字节上、不负责新鲜度（顶注），陈旧至少在这儿看得见。
# M3b 登记缺陷 ①：两份 shasum 并排打——上面两条断言守的是包里那份，target/ 那份只是构建中间物；
# 两者不同 = APK 封板后又重链过（归档那一轮就是 23 分 41 秒），装机的是包里的字节，不是散装的那份。
stat -f '%N %z B mtime=%Sm' "$APK" "$SO" "$PKG_SO"
shasum -a 256 "$PKG_SO" "$SO"

step "⑤ 桌面 dev hook 静态断言（不起 dev server）"
# m2-app-acceptance.md §9 的 dev 项：`cargo tauri dev` 这条路径以前没有任何门覆盖——
# 那一轮的结论是「改之前 A/B 红、改之后 C/D 绿」（真机轮归档已不随仓库保留）——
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
echo "M3 APK GATE PASS: 五步全绿（真机验收那一半不在本门职责内）"
