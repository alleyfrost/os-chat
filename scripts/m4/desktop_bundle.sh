#!/usr/bin/env bash
# M4g 桌面发布门 + M4h 分享接入面复量（spec §8.2 / M4h §5）：六步串行，任何一步红即非零退出。
#   ① cargo test -p app --lib —— 桌面常驻的纯判据、通知文案表、自启结果表、tray id 表、深链语法表都跑在这一发
#      外加 `cargo clippy --workspace --all-targets -- -D warnings`：口径是 --all-targets，
#      因为只跑 `--workspace` 判的是 lib/bins，测试目标里的 lint 一条也看不见（详见 ① 那段注释）
#   ② 离线判据：desktop_residency_checks.mjs 吃十份源码文件（判据 ①–⑱ 见脚本头），再加既有四判据复量，
#      外加 CSP 判据（scripts/m4/csp_checks.mjs，吃 tauri.conf.json 那句字符串）
#   ③ npm run build + ui_budget（gzip 预算）+ es_floor_judge（产物下限门，它吃 dist，所以只能排在 build 后）
#   ④ cargo tauri build --features custom-protocol --bundles app —— 产 .app
#   ⑤ 产物结构断言：Contents/MacOS/oschat 在位且可执行、Info.plist 五条（identifier/executable/icon/
#      CFBundleURLTypes 的 oschat scheme/CFBundleDocumentTypes 的 Alternate rank）、
#      二进制里内嵌前端命中 /index.html、链上 UserNotifications.framework、request_notify_auth 那句人话在字节里、
#      签名标识符等于 bundle id 且不是 linker 那枚 adhoc 戳（台账 §26.9——daemon 按这一枚认通知归属，对不上就整个拒）
#   ⑥ dmg 腿（app+dmg 一起点，理由见下）+ 产物结构复量 + 读数格：.app 体积、dmg 体积、整包 codesign 读数、
#      devUrl 字面量计数——读数那几格只抄不判红，口径同 M3c release 门的三格；
#      签名那一条的判红在 ⑤（吃的是内层可执行文件），⑥ 这一格抄的是同一发产物整包那一面
#
# ⑤ 后两条（scheme 与 document types）是 M4h §5.4 那「两格」：读的是**产物里那份** Contents/Info.plist，
# 不是仓库里的 crates/app/Info.plist。离线判据 ⑭ 已经比过「源 plist 与 desktop::INTAKE_SCHEME 逐字同」，
# 这两格判的是另一半问题——那份 plist 有没有真被 tauri-cli 合并进 .app（M4h §2.3 那条合并路径只在
# macOS 构建里走，配错了不会有任何编译期红）。
#
# 接入面的隐私判据不在本门里：M4h §5.5 那一条要跑真产物（深链 + 托盘各一发），载体是
# scripts/m4/intake_privacy_probe.sh；它在 U119 里点，与肉眼门 U100–U107 同档，不属本门职责。
#
# ②/③ 的归属与 spec §8.2 的字面分组差一步：es_floor_judge 吃的是 crates/app/ui/dist，而 dist 是 ③ 的
# npm run build 产的。把「吃产物的判据」排在产物之前等于判一份上一发的旧 dist——所以 ② 只留吃源码的五份，
# 吃 dist 的那份跟着 build 走。M3c release 门没有这个问题是因为它把 vite build 整个塞进了 ②。
#
# dmg 这一腿从 ④ 的红路挪进 ⑥，两个原因都是读源码 + 实测钉出来的：
#   (1) 它是 flaky 的。bundle_dmg.sh 末尾要发一发 AppleScript 让 Finder 给卷宗窗口排图标，
#       本机同一棵树上连跑两发都报 `AppleEvent已超时。(-1712)`、第三发才过。
#       tauri-bundler 在 CI=true 时给这个脚本加 --skip-jenkins（dmg/mod.rs:174-180 那段），跳过 AppleScript
#       这条腿就确定性了；代价是 dmg 窗口没有自定义图标位置——我们没配背景图，这个代价换确定性是赚的。
#   (2) 单独 `--bundles dmg` 会**删掉刚产出的 .app**。tauri-bundler 2.10.2 src/bundle.rs:271-293 写着
#       「Clean up .app if only building dmg or updater」：请求的 package types 不含 MacOsBundle 时，
#       bundler 打完 dmg 就把 .app remove_dir_all 掉，日志里那行 `Cleaning …/bundle/macos/oschat.app` 就是它。
#       ⑤ 断言的载体、U100 要 launch 的载体都是这个 .app——所以这一腿必须 app 与 dmg 一起点，
#       并且 ⑥ 收尾时对树上的最终产物再跑一遍 ⑤ 的判据（它重产了 .app，不是原地加个 dmg 文件）。
# .app 才是产物本体，dmg 只是它的搬运壳。
#
# mainBinaryName 是这一档新配的字段，它改的是产物里的文件名（不配则沿用 crate 的 bin 名 `app`，
# 首发 .app 实测 Contents/MacOS/app、CFBundleExecutable=app，U100 那句 `pgrep -x oschat` 就永远读不到东西）。
# 它只走桌面：tauri-cli 2.12.2 里改名发生在 interface/rust/desktop.rs 的 rename_app，
# android 那条路（mobile/mod.rs）不读这个字段，dev 走的 app_binary_path 也不读。
#
# 卫生：本门全程不 echo 任何 env 值；跑在仓库根：bash scripts/m4/desktop_bundle.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

step() { echo; echo "== $*"; }

# 载体新鲜度的字节面判据：与两扇 APK 门共用同一份判据（同一件事在三个载体上写三遍必然漂）。
# 本门已经在 `cd …/../..` 之后跑，所以按仓库根相对路径 source。
source scripts/common/carrier_fingerprint.sh

step "① cargo test -p app --lib + 通知后端漂移门 + workspace 全目标 clippy"
cargo test -p app --lib
# 通知后端那条 feature 是「不改代码也能漂」的耦合（漂了不报错、不写日志，只在前景收消息时不弹横幅），
# 所以在这扇门产 .app 之前先由 Cargo.toml/Cargo.lock 的文本判一次。判据：crates/app/tests/notify_backend.rs。
cargo test -p app --test notify_backend
# clippy 的口径必须是 --all-targets：只跑 `cargo clippy --workspace` 看不见任何测试目标。
# 本仓 2026-10-20 就这么漏过一次——那一档把 lib/bins 的 12 条清零并记账「清零」，而 tests/onboard、
# tests/share_tcp、tests/frame 里还挂着 4 条，直到下一档手跑 --all-targets 才现形。
# -D warnings 让「新增一条」与「测试目标里有一条」都红在这一发，不等下一档有人想起来手跑。
cargo clippy --workspace --all-targets -- -D warnings

step "② 离线判据：桌面常驻 + 分享接入面十文件 + 既有四判据（源码面）复量 + CSP"
node scripts/m4/desktop_residency_checks.mjs \
  crates/app/src/lib.rs \
  crates/app/src/platform.rs \
  crates/app/src/supervisor.rs \
  crates/app/src/commands.rs \
  crates/app/src/desktop.rs \
  crates/app/Cargo.toml \
  crates/app/tauri.conf.json \
  crates/app/capabilities/default.json \
  crates/app/Info.plist \
  crates/app/ui/src/ipc.js \
  || { echo "② 桌面常驻 / 分享接入面判据没过（上一条 node 的 stderr 就是原因）"; exit 1; }
# 下面四份是 Android 档立起来的门，桌面这一档复量它们：改 bundle 配置、加自启命令、动托盘，
# 都可能顺手碰到同一批源码（commands.rs 与 glass.css 两边共用）。
node scripts/m3/share_sheet_checks.mjs crates/app/ui/src/glass.css \
  || { echo "② 分享弹层的 CSS 声明没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }
node scripts/m3/android_io_checks.mjs \
  crates/app/gen/android/app/src/main/java/com/oschat/app/PlatformPlugin.kt \
  crates/app/gen/android/app/src/main/java/com/oschat/app/SharePlugin.kt \
  || { echo "② 有搬字节的调用排在主线程上（上一条 node 的 stderr 就是原因）"; exit 1; }
# 文件名单由 grep 现取、不写死；`|| true` 是必须的：grep 无命中的非零会先在赋值那行掐掉脚本。
RUST_CMDS=$(find crates/app/src -name '*.rs' -exec grep -l '#\[tauri::command\]' {} + || true)
test -n "$RUST_CMDS" || { echo "② 找不到声明 #[tauri::command] 的 Rust 源文件，content:// 门无法判"; exit 1; }
# shellcheck disable=SC2086  # 名单按空白分词是故意的：路径全在本仓控制下，不含空格。
node scripts/m3/content_uri_checks.mjs $RUST_CMDS \
  || { echo "② 有收 path: String 的命令没过 content:// 门（上一条 node 的 stderr 就是原因）"; exit 1; }
# CSP 判据：单源 scripts/m4/csp_checks.mjs（离线回归：crates/app/ui/test/csp-checks.test.js）。
# 它排在 build 之前跑得动，是因为判据吃的是 tauri.conf.json 那句字符串本身，不吃产物——
# 而那句字符串会由 codegen 编进二进制、运行时作为**响应头**贴在 HTML 资产上（tauri 2.12.3 manager/mod.rs:422-450）。
node scripts/m4/csp_checks.mjs crates/app/tauri.conf.json \
  || { echo "② CSP 没过判据（上一条 node 的 stderr 就是原因）"; exit 1; }

step "③ vite build + gzip 预算 + 前端下限门（dist 在场之后才跑得了它）"
npm run build --prefix crates/app/ui
bash scripts/m2/ui_budget.sh
node scripts/m3/es_floor_judge.mjs crates/app/ui/dist \
  || { echo "③ 前端产物没过构建下限门（上一条 node 的 stderr 就是原因）"; exit 1; }

step "④ cargo tauri build --features custom-protocol --bundles app"
# 不带 --bundles 会连 dmg 一起做（那正是 ⑥ 要挪出来的那条 flaky 腿）；
# custom-protocol 漏掉的话产物加载 devUrl，1420 没人监听就是一扇白屏。
(cd crates/app && cargo tauri build --features custom-protocol --bundles app)

step "⑤ 产物结构断言"
APP_DIR=target/release/bundle/macos
APP=$APP_DIR/oschat.app
BIN=$APP/Contents/MacOS/oschat
PLIST=$APP/Contents/Info.plist
# 这批断言抽成函数：⑥ 的 dmg 腿会把 .app 重产一遍（脚本头 (2)），所以同一批判据要在门收尾时
# 对树上最终的产物再跑一次。标签只为让日志里两处读数各自可辨。
assert_bundle_shape() {
  local tag=$1
  if [ ! -d "$APP" ]; then
    echo "$tag .app 不在位：$APP"
    echo "$tag bundle/ 下的全部产物（按这个读数改脚本，不猜）："
    find target/release/bundle -maxdepth 3 \( -name '*.app' -o -name '*.dmg' \) 2>/dev/null || echo "$tag （bundle/ 目录都不存在——第④步没出东西）"
    exit 1
  fi
  if [ ! -x "$BIN" ]; then
    echo "$tag 可执行文件不在位或不可执行：$BIN —— Contents/MacOS 下当下有什么："
    ls -l "$APP/Contents/MacOS/"
    echo "名字停在 app 上就是 tauri.conf.json 的 mainBinaryName 没了（它只改桌面产物名，见脚本头）。"
    exit 1
  fi
  test -f "$PLIST" || { echo "$tag $PLIST 不在位——identifier 与图标这两条判据没有载体"; exit 1; }
  # plutil 取不到键时非零退出并把错误打到 stderr；先收进变量再判空，
  # 不然「取不到」会一路走到「值不符」那句，把人引向「有人改了配置」而不是「这个键根本没落进 plist」。
  get_key() { plutil -extract "$1" raw -o - "$PLIST" 2>/dev/null || true; }
  BID=$(get_key CFBundleIdentifier)
  test -n "$BID" || { echo "$tag Info.plist 里没有 CFBundleIdentifier——通知归属与自启的 LaunchAgent 标签都从它取"; exit 1; }
  test "$BID" = "com.oschat.app" \
    || { echo "$tag CFBundleIdentifier 不是 com.oschat.app（当下 ${BID}）——identifier 一变，已注册自启的机器指向的就是旧包名"; exit 1; }
  BEXE=$(get_key CFBundleExecutable)
  test -n "$BEXE" || { echo "$tag Info.plist 里没有 CFBundleExecutable——LaunchServices 按它找可执行文件，缺了双击起不来"; exit 1; }
  test "$BEXE" = "oschat" \
    || { echo "$tag CFBundleExecutable=$BEXE 与目录里的文件名（oschat）不一致——双击 .app 会报找不到可执行文件"; exit 1; }
  BICON=$(get_key CFBundleIconFile)
  test -n "$BICON" || { echo "$tag Info.plist 里没有 CFBundleIconFile——Dock 与访达拿不到图标"; exit 1; }
  test -f "$APP/Contents/Resources/$BICON" \
    || { echo "$tag CFBundleIconFile 指到 ${BICON}，但 Contents/Resources 里没有这个文件（图标是个空位）"; exit 1; }
  # —— M4h §5.4 的两格：声明面（scheme / 文档类型）从产物里读回 ——
  # 数组与字典不能用 `-extract … raw`，取整棵子树为 JSON 再在里面数那两个字。
  # grep -c 而不是 grep -q：同下面 /index.html 那条的理由（SIGPIPE 在 pipefail 下是假红）。
  URL_TYPES=$(plutil -extract CFBundleURLTypes json -o - "$PLIST" 2>/dev/null || true)
  test -n "$URL_TYPES" \
    || { echo "$tag 产物 plist 里没有 CFBundleURLTypes——oschat:// 深链没落进 .app（crates/app/Info.plist 没被 tauri-cli 合并？M4h §2.3 那条路径只在 macOS 构建里走）"; exit 1; }
  SCHEME_HITS=$(printf '%s' "$URL_TYPES" | grep -cF '"oschat"' || true)
  test "$SCHEME_HITS" -gt 0 \
    || { echo "$tag CFBundleURLTypes 里没有 oschat 这个 scheme（当下 ${URL_TYPES}）——LaunchServices 收到 oschat:// 不会投给这个 .app；离线判据 ⑭ 判的是源 plist 与 desktop::INTAKE_SCHEME 逐字同，这一格判的是它有没有落进产物"; exit 1; }
  DOC_TYPES=$(plutil -extract CFBundleDocumentTypes json -o - "$PLIST" 2>/dev/null || true)
  test -n "$DOC_TYPES" \
    || { echo "$tag 产物 plist 里没有 CFBundleDocumentTypes——Finder「打开方式」与拖到 Dock 都不会列出 oschat（M4h §3.3 那一条 dict 没合并进来）"; exit 1; }
  RANK_HITS=$(printf '%s' "$DOC_TYPES" | grep -cF '"Alternate"' || true)
  test "$RANK_HITS" -gt 0 \
    || { echo "$tag CFBundleDocumentTypes 里没有 LSHandlerRank=Alternate（当下 ${DOC_TYPES}）——写成 Owner 会让 LaunchServices 把 oschat 报成这类文件的默认编辑器，而它只是「发给另一台设备」的一个出口"; exit 1; }
  # 内嵌前端命中 /index.html：spec §8.2 那句写的是「Resources 里」，实测**不在 Resources 里**——
  # Contents/Resources 只有 icon.icns，custom-protocol 把 dist 编进的是 Mach-O。
  # 所以这一条判的是二进制那份字节，口径同 M3c 的 apk_payload_checks.sh（它判的是包里那份 libapp.so）。
  # grep -c 而不是 grep -q：后者首命中即关管道，strings 收 SIGPIPE(141)，pipefail 下永远假红。
  HITS=$(strings -a "$BIN" | grep -cF '/index.html' || true)
  test "$HITS" -gt 0 \
    || { echo "$tag 二进制里没有 /index.html——前端没内嵌进产物，双击起来是白屏（--features custom-protocol 漏了？）"; exit 1; }
  # M4z：本批新增那条用户可见文案必须在这份 Mach-O 里出生。§15.2 第三点说桌面「连字符串面都取不出这一族」，
  # 取的是 `durability` 那个**符号名**；文案常量是裸 UTF-8 字面量，`grep -aF` 吃得动（判据与读数见 scripts/common/）。
  assert_carrier_fingerprint "$BIN" "$tag 桌面产物"
  # §22.4 ④：UN 后端不仅要开在 Cargo.toml 里，还要真链进这份 Mach-O。① 那扇门判的是文本，
  # 这一格判的是产物——dylib 的引用在 LC_LOAD_DYLIB 里，otool 吃得动（grep -c 而非 -q：同 /index.html 那条的 SIGPIPE 口径）。
  UN_HITS=$(otool -L "$BIN" | grep -cF 'UserNotifications.framework' || true)
  test "$UN_HITS" -gt 0 \
    || { echo "$tag 产物没链 UserNotifications.framework——notify-rust 走回了 NS 后端，「本 app 在自己前景时永远不弹横幅」这条缺陷就回来了（① 的漂移门判文本，这一格判字节）"; exit 1; }
  # UN 后端比 NS 后端多一道系统授权，而这一发必须我们自己打（插件在桌面上恒回 Granted、从不问）。
  # ① 那扇门判的是「有没有 request_auth 这行」，这一格判的是「打授权那一段有没有真编进这一发产物」。
  # 取法照 scripts/common/carrier_fingerprint.sh 那句原话：**`strings -a` 在这里不合用**——它只打 ASCII
  # 连续段，中文常量整个看不见（这一格首发就是这么红的：产物里明明有，取面取不到）。
  # 所以吃裸字节：`LC_ALL=C grep -aFc`，读的是文件不是管道（同那条 SIGPIPE 口径）。
  AUTH_HITS=$(LC_ALL=C grep -aFc '通知授权没拿到' "$BIN" 2>/dev/null || true)
  test "${AUTH_HITS:-0}" -gt 0 \
    || { echo "$tag 产物里没有 request_notify_auth 那句人话——macOS 的授权请求没进这一发：UN 后端在 NotDetermined 下不投递，桌面横幅什么时候都不出"; exit 1; }
  # —— 签名标识符：daemon 认的是这一枚，不是 Info.plist 里那条 bundle id（台账 §26.9）——
  # 链接器自动打的那枚 adhoc 戳把标识符写成 `<crate>-<hash>`（本 crate 叫 app ⇒ app-<hash>），
  # usernotificationsd 于是把 requestAuthorization 看成「替别的 bundle 申请」，直接以缺
  # com.apple.private.usernotifications.bundle-identifiers 拒掉——授权连「同意/拒绝」那一层都没走到，
  # 所以 §26.3 的两条候选成因（系统记成 Denied / Setup 没激活）都不是这一发的成因。
  # 修法在 crates/app/tauri.conf.json：bundle.macOS.signingIdentity="-" 让 bundler 整包跑 codesign
  # （tauri-bundler-2.10.2/src/bundle/macos/app.rs:115-151 → sign.rs:37-43 那段），
  # codesign 不给 --identifier 时从 CFBundleIdentifier 取标识符。
  # 配了不等于落对了：这一格读的是产物本身，配置那半截由 desktop_residency_checks.mjs ⑧ 判。
  # codesign -dvvv 把全部读数打在 stderr；先整份收进变量再解析，不在管道里 grep——
  # grep 早关管道会让 codesign 吃 SIGPIPE，pipefail 下就是一条假红（同上面 /index.html 那条口径）。
  CS_INFO=$(codesign -dvvv "$BIN" 2>&1 || true)
  CS_ID=$(printf '%s\n' "$CS_INFO" | sed -n 's/^Identifier=//p' || true)
  test -n "$CS_ID" \
    || { echo "$tag 从产物上读不到签名标识符（codesign 当下读数：${CS_INFO:-空}）——这份 Mach-O 没签名或 codesign 不可用，通知归属无从判断"; exit 1; }
  case "$CS_INFO" in
    *linker-signed*)
      echo "$tag 产物上只有链接器那枚 adhoc 戳（Identifier=${CS_ID}）——tauri 的整包 codesign 没跑：crates/app/tauri.conf.json 的 bundle.macOS.signingIdentity 空了或被删了。这一发单独指出来，是因为它和「签了但标错了名」是两种错法，修法不同"
      exit 1;;
  esac
  test "$CS_ID" = "$BID" \
    || { echo "$tag 签名标识符是 ${CS_ID}，不等于 plist 里的 $BID——daemon 按签名标识符认归属，对不上时授权请求被当成替别的 bundle 申请，回的是「缺私有 entitlement」而不是「有人点了否」（台账 §26.9）"; exit 1; }
  echo "$tag 全绿：$BIN 可执行、identifier=${BID}、CFBundleExecutable=${BEXE}、图标 $BICON 在位、scheme oschat 命中 $SCHEME_HITS 次、文档类型 Alternate 命中 $RANK_HITS 次、内嵌 assets 命中 $HITS 次、UserNotifications.framework 命中 $UN_HITS 次、授权文案命中 $AUTH_HITS 次、签名标识符 $CS_ID"
}
assert_bundle_shape ⑤

step "⑥ dmg 腿 + 产物结构复量 + 读数格"
# app 与 dmg 一起点、CI=true 各治脚本头那一条：分开点 dmg 会删掉 .app，CI 让 bundle_dmg.sh 跳过
# Finder 排版那发 AppleScript（就是 -1712 的来源）。这一腿失败仍然只登记，不判红——它是搬运壳。
echo "dmg 那一腿（app+dmg 同点、CI=true 跳过 Finder 排版；失败不判红，登记成本档读数）："
if (cd crates/app && CI=true cargo tauri bundle --features custom-protocol --bundles app,dmg > /tmp/m4g-dmg.log 2>&1); then
  assert_bundle_shape ⑥   # dmg 腿重产了 .app，所以对收尾的产物复量一遍 ⑤ 的全部断言（含 M4h 那两格）
  DMG=$(find target/release/bundle/dmg -maxdepth 1 -name '*.dmg' | sort | head -1 || true)
  if [ -n "$DMG" ]; then echo "dmg 体积：$(du -sh "$DMG" | cut -f1)（${DMG}）"
  else echo "dmg 那一步说成功，但 bundle/dmg 下没有 .dmg——把 find 读数抄进归档："; find target/release/bundle -name '*.dmg'; fi
else
  echo "本轮 dmg 没产出（环境格，不是产物判据）。bundle_dmg.sh 的尾部读数："
  tail -3 /tmp/m4g-dmg.log
  echo " CI=true 已经让这一腿跳过 Finder 排版，所以这次失败不是 -1712；把 /tmp/m4g-dmg.log 全文抄进归档再改这一腿。"
  assert_bundle_shape ⑥   # 这腿挂了也要确认 ④ 的 .app 还留在树上（U100–U107 要用它跑）
fi
echo "产物指纹："
stat -f '%N %z B mtime=%Sm' "$BIN" "$APP/Contents/Info.plist" "$APP/Contents/Resources/$BICON"
echo ".app 体积：$(du -sh "$APP" | cut -f1)"
echo "codesign 身份（自签=adhoc，分发要 Developer ID + notarize，这一档不在范围内）："
codesign -dv "$APP" 2>&1 | sed -n '1,6p'
# devUrl 的字面量计数打出来，但**不能当 U107 的判据**：tauri.conf.json 整份被内嵌进二进制，
# devUrl 是配置字段而不是加载指令，release 产物里照样数得到 127.0.0.1:1420（首发实测 1 次）。
# U107 判的是「1420 空着也能出画面」，那一条只能在运行时取证。
echo "二进制里 127.0.0.1:1420 字面量命中数 = $(strings -a "$BIN" | grep -cF '127.0.0.1:1420' || true)（只抄；它不是 U107 的判据，理由见上）"

echo
echo "M4g DESKTOP BUNDLE GATE PASS: 六步全绿（肉眼门 U100–U107 跑真 .app，另计，不在本门职责内）"
