#!/usr/bin/env bash
# M3b 平台面真机门（spec §6/§7）：窄屏不许有横向溢出。
# 判据：document.body.scrollWidth <= visualViewport.width（§1 完成判据 4）。
# 需要：手机插着（USB 调试）+ oschat 在跑 + debug APK（WebView 自带 devtools socket，不必重编、不装任何东西）。
# **不进** android_apk.sh——那条构建门不许依赖设备；口径同 scripts/m1/hub_preflight.sh 那种「可单跑的门」。
# 跑法：bash scripts/m3/narrow_viewport.sh（仓库根）
set -euo pipefail
cd "$(dirname "$0")/../.."
[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"

ADB="${ANDROID_HOME:?ANDROID_HOME 未设（~/.zshenv）}/platform-tools/adb"
OUT=${OUT_DIR:-docs/superpowers/capture/m3b-platform-$(date +%F)}
mkdir -p "$OUT"
TMP=$(mktemp -d)
FORWARDED=0
# 一条 EXIT 兜两件 cleanup：门红在中间一步时也不许把 forward 与临时目录留在那儿。
trap 'if [ "$FORWARDED" = 1 ]; then "$ADB" forward --remove tcp:9222 >/dev/null 2>&1 || true; fi; rm -rf "$TMP"' EXIT
step() { echo; echo "== $*"; }

step "① app 必须在跑（devtools socket 名字里带 pid）"
# `|| true` 是必需的：adb 在 app 没跑时返回 1，set -euo pipefail 会让脚本死在赋值那行、
# 根本不走到下面那句人话（同仓 pipefail 教训的一类）。
# tr -d '\r' 也是必需的：adb shell 的行尾是 CRLF，带 \r 的 pid 拼进正则永远匹配不上。
PID=$("$ADB" shell pidof com.oschat.app 2>/dev/null | tr -d '\r' | awk '{print $1}' || true)
test -n "$PID" || { echo "com.oschat.app 没在跑——先 adb shell am start -n com.oschat.app/.MainActivity"; exit 1; }
UNIX=$("$ADB" shell cat /proc/net/unix | tr -d '\r' || true)
# grep -m1（命中即自己退出）+ here-string：`grep -q` 首命中即退出会让上游收 SIGPIPE(141)，pipefail 下是假红。
SOCK=$(grep -m1 -oE "webview_devtools_remote_${PID}" <<<"$UNIX" || true)
test -n "$SOCK" || { echo "pid=$PID 的 webview devtools socket 找不到——这条 APK 不是 debug 构建？"; exit 1; }
# 先摘掉**别人留下的** tcp:9222：上一次这条门被 `kill -9` 时 EXIT trap 没跑，那条 forward 还挂在那儿——
# 下面这条 forward 会照样成功、② 从那口**旧** socket 取出一个过期 target 而不是变红（静默错位比红更坏）。
# grep 走 here-string + `-m1`（同上面 SOCK= 那条纪律）：`grep -q` 首命中即退出会让上游收 SIGPIPE(141)，pipefail 下是假红。
FWD=$("$ADB" forward --list 2>/dev/null | tr -d '\r' || true)
grep -m1 'tcp:9222 ' <<<"$FWD" >/dev/null && "$ADB" forward --remove tcp:9222 >/dev/null 2>&1 || true
"$ADB" forward tcp:9222 "localabstract:$SOCK"
FORWARDED=1
echo "socket=$SOCK pid=$PID"

step "② 取 page target 的 webSocketDebuggerUrl"
JSON=$(curl -s http://127.0.0.1:9222/json || true)
test -n "$JSON" || { echo "② 9222 上没东西——forward 没成？"; exit 1; }
WS=$(node -e '
const j = JSON.parse(process.argv[1]);
const p = j.find(t => t.type === "page");
if (!p) throw new Error("/json 里没有 type=page 的 target");
console.log(p.webSocketDebuggerUrl);
' "$JSON" || true)
test -n "$WS" || { echo "② 拿不到 webSocketDebuggerUrl（上一条 node 的报错就是原因）"; exit 1; }
echo "target=$WS"

step "③ Runtime.evaluate 读三个量"
# Node 内建 WebSocket（v24 起无需 flag）——不新增任何 npm 依赖。
cat > "$TMP/cdp.mjs" <<'EOF'
// 顶部一条 20s 硬超时：socket 连上了、`Runtime.evaluate` 却永不返回（WebView 卡死——正是这一档会出的那种失败）
// 时，没有它这条门就**无限挂着**：既不给红也不给绿。走 stderr 的一行话 + `exit 1`，
// 于是 READ 是空的，由下面 ③ 那条 guard 把人话打出来——门变成红，而不是变成悬案。
setTimeout(() => { console.error('③ CDP 超时'); process.exit(1) }, 20000);
const [wsUrl, expr] = [process.env.CDP_WS, process.env.CDP_EXPR];
const ws = new WebSocket(wsUrl);
let id = 0;
const pending = new Map();
const send = (method, params) =>
  new Promise((res, rej) => { const i = ++id; pending.set(i, { res, rej }); ws.send(JSON.stringify({ id: i, method, params })); });
ws.onopen = async () => {
  try {
    const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) console.log('THROW: ' + JSON.stringify(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text));
    else console.log(JSON.stringify(r.result.value));
  } catch (e) {
    console.log('ERR ' + e.message);
  }
  ws.close();
  process.exit(0);
};
ws.onmessage = (ev) => { const m = JSON.parse(ev.data); const p = pending.get(m.id);
  if (p) { pending.delete(m.id); m.error ? p.rej(new Error(JSON.stringify(m.error))) : p.res(m.result); } };
ws.onerror = () => { console.log('WS-ERROR (is adb forward alive?)'); process.exit(1); };
EOF
EXPR='(() => {
  const vw = visualViewport.width;
  const tb = document.querySelector(".toolbar");
  const over = [];
  for (const el of document.querySelectorAll("body *")) {
    const r = el.getBoundingClientRect();
    if (r.right > vw + 0.5) over.push(el.tagName + "." + (el.className || "-") + "@" + Math.round(r.right));
  }
  return {
    innerWidth: innerWidth,
    visualWidth: vw,
    bodyScrollWidth: document.body.scrollWidth,
    docScrollWidth: document.documentElement.scrollWidth,
    toolbarRight: tb ? tb.getBoundingClientRect().right : null,
    hint: document.querySelector(".hint") ? document.querySelector(".hint").textContent : null,
    overflowers: over.slice(0, 8),
    overflowerCount: over.length,
  };
})()'
READ=$(CDP_WS="$WS" CDP_EXPR="$EXPR" node "$TMP/cdp.mjs" || true)
# cdp.mjs 把失败打成一行话（`THROW: …` / `ERR …` / `WS-ERROR …`），不是 JSON；
# 不在这里拦的话，④ 的 JSON.parse 会抛一堆 Node 栈，把「forward 没成 / socket 断了」这种人话盖掉。
# `|| true` 是这条 guard 能生效的前提：`ws.onerror` 走 `process.exit(1)`，set -e 下失败赋值会当场终止，
# 那一行话连同 `READ` 一起被丢掉、下面这个 case 永远不执行——本脚本最可能红的路径就成了一场静默死亡。
case "$READ" in
  '{'*) ;;
  *) echo "③ CDP 没给出读数：$READ"; exit 1;;
esac
echo "$READ" | tee "$OUT/narrow-viewport.json"

step "④ 断言 scrollWidth <= visualViewport.width"
node -e '
const r = JSON.parse(process.argv[1]);
if (typeof r.bodyScrollWidth !== "number" || typeof r.visualWidth !== "number") {
  throw new Error("读数不成立，判不了：\n" + JSON.stringify(r));
}
if (r.bodyScrollWidth > r.visualWidth) {
  throw new Error("横向溢出仍在：body.scrollWidth " + r.bodyScrollWidth + " > visualViewport.width " +
                  r.visualWidth + "（布局视口 innerWidth " + r.innerWidth + "，越界元素 " +
                  r.overflowerCount + " 个：" + r.overflowers.join(" / ") + "）");
}
console.log("PASS scrollWidth " + r.bodyScrollWidth + " <= visualWidth " + r.visualWidth +
            "（innerWidth " + r.innerWidth + "，toolbar.right " + r.toolbarRight + "，hint「" + r.hint + "」）");
' "$READ"

step "⑤ 截图落盘"
"$ADB" exec-out screencap -p > "$OUT/narrow-viewport.png"
ls -l "$OUT/narrow-viewport.png"
echo
echo "NARROW VIEWPORT GATE PASS: 无横向溢出（抽屉与底栏的观感归 U59 肉眼）"
