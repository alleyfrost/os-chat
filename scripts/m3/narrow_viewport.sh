#!/usr/bin/env bash
# M3 平台面真机门（spec §6/§7）：两条判据，都读**装在这台机上的那份产物**。
# ① 根上不许有可滚动溢出（横竖两轴）：max(body.scrollWidth) <= visualViewport.width 且
#    max(documentElement.scrollHeight) <= visualViewport.height（§1 完成判据 4 的两轴）。
#    取 N 个相位的最大值而不是单帧：径向场景 150s 转一圈，`.orbit` 这个转动正方形的轴对齐包围盒
#    随相位变宽（修前实测峰值 scrollWidth 382 > 可视 374.22、scrollHeight 846 > 843.26）——
#    单帧采样等于抛硬币（2026-10-17 同一份产物两次跑出 374 与 377 两个数）。
# ② 滚动容器必须钉住 overscroll：shipped CSS 里每条 `overflow-y: auto|scroll` 的规则都要写
#    `overscroll-behavior: none`，且 html/body 的**计算值**为 none。
#    为什么钉这条：Android 12+ 的 WebView 在滚动边界上会画「拉伸回弹」——整页被拽变形、
#    半透明面板后面露出白色窗口底。症状是 2026-10-17 用户口报（「背景没固定…出现白边」），
#    两条机制的前提都在真机量到了；`adb shell input swipe` 的合成拖拽没能把它画进截图，
#    读数与这条局限见 capture/m3d-overscroll-2026-10-17/readouts.txt。拉伸只由 overscroll 触发，钉住即无。
#    判在 CSSOM 规则上而不是判在场元素上：抽屉/分享弹层要人点开才有 DOM，门不许依赖界面态。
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

step "③ Runtime.evaluate 读两组量（横向溢出 + shipped CSS 的 overscroll）"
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
# CDP 那发带 `awaitPromise:true`，所以表达式可以是 async IIFE（扫相位要 await 两帧落定）。
EXPR='(async () => {
  // 径向场景在转：`.orbit` 是转动的正方形，它的轴对齐包围盒随相位变化（45° 时最宽，比视口还宽几 px），
  // 所以**按时间采样会把「有没有溢出」变成抛硬币**（150s 一圈，1.4s 窗口只走 0.3%）。
  // 办法：给 `.orbit` 与反向自转的 `.node-upright` 打**负 animation-delay** 直接跳到指定相位，
  // 配 `paused` 钉住，一圈扫 8 个相位取最大值——判据不靠运气，也不靠多等两分钟。
  const spinners = [...document.querySelectorAll(".orbit, .node-upright")];
  const saved = spinners.map((el) => ({ el, delay: el.style.animationDelay, state: el.style.animationPlayState }));
  const PERIOD = 150, PHASES = 8;
  const samples = [];
  try {
    for (let i = 0; i < PHASES; i++) {
      for (const el of spinners) { el.style.animationPlayState = "paused"; el.style.animationDelay = "-" + (PERIOD * i / PHASES) + "s"; }
      await new Promise((res) => requestAnimationFrame(() => requestAnimationFrame(res)));
      const de = document.documentElement;
      samples.push({ phase: i + "/" + PHASES, bodySW: document.body.scrollWidth, docSW: de.scrollWidth,
                     docSH: de.scrollHeight, cw: de.clientWidth, ch: de.clientHeight,
                     iw: innerWidth, ih: innerHeight });
    }
  } finally {
    for (const s of saved) { s.el.style.animationDelay = s.delay; s.el.style.animationPlayState = s.state; }
  }
  const max = (k) => Math.max(...samples.map((s) => s[k]));
  const vw = visualViewport.width, vh = visualViewport.height;
  const tb = document.querySelector(".toolbar");
  const over = [];
  for (const el of document.querySelectorAll("body *")) {
    const r = el.getBoundingClientRect();
    if (r.right > vw + 0.5) over.push(el.tagName + "." + (el.className || "-") + "@" + Math.round(r.right));
  }
  // shipped CSS 里每一条**真正的竖向滚动容器**（overflow-y: auto|scroll）都必须钉 overscroll-behavior。
  // 递归一层 @media：漏进嵌套块的选择器会变成「门绿、真机白边还在」那种静默假绿。
  const scrollers = [];
  let ruleCount = 0;
  const blocked = [];
  const walk = (rs) => {
    for (const r of rs) {
      if (r.cssRules && !r.selectorText) { walk(r.cssRules); continue }
      if (!r.selectorText || !r.style) continue;
      ruleCount++;
      const oy = r.style.overflowY;
      if (oy === "auto" || oy === "scroll") {
        scrollers.push({ sel: r.selectorText, overscroll: r.style.overscrollBehavior || "(未写)",
                         overscrollY: r.style.overscrollBehaviorY || "(未写)" });
      }
    }
  };
  for (const sh of document.styleSheets) {
    try { walk(sh.cssRules) } catch (e) { blocked.push(sh.href || "inline") }
  }
  return {
    phaseCount: PHASES,
    visualWidth: vw,
    visualHeight: vh,
    maxBodyScrollWidth: max("bodySW"),
    maxDocScrollWidth: max("docSW"),
    maxDocScrollHeight: max("docSH"),
    docClientWidth: max("cw"),
    docClientHeight: max("ch"),
    maxInnerWidth: max("iw"),
    maxInnerHeight: max("ih"),
    samples: samples,
    toolbarRight: tb ? tb.getBoundingClientRect().right : null,
    hint: document.querySelector(".hint") ? document.querySelector(".hint").textContent : null,
    overflowers: over.slice(0, 8),
    overflowerCount: over.length,
    sheetCount: document.styleSheets.length,
    ruleCount: ruleCount,
    cssomBlocked: blocked,
    rootOverscroll: getComputedStyle(document.documentElement).overscrollBehavior,
    bodyOverscroll: getComputedStyle(document.body).overscrollBehavior,
    scrollerCount: scrollers.length,
    scrollers: scrollers,
    unpinned: scrollers.filter(s => s.overscroll !== "none").map(s => s.sel + "=" + s.overscroll),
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

step "④ 断言根上没有可滚动溢出（横竖两轴，取 N 帧最大值）"
node -e '
const r = JSON.parse(process.argv[1]);
if (typeof r.maxBodyScrollWidth !== "number" || typeof r.visualWidth !== "number") {
  throw new Error("读数不成立，判不了：\n" + JSON.stringify(r));
}
if (r.phaseCount < 4) throw new Error("④ 只扫了 " + r.phaseCount + " 个相位——场景在转，少帧判不了");
const bad = [];
// 横轴：§6 第 8 项原判据（§1 完成判据 4）。
if (r.maxBodyScrollWidth > r.visualWidth) {
  bad.push("横向：body.scrollWidth 峰值 " + r.maxBodyScrollWidth + " > visualViewport.width " + r.visualWidth +
           "（越界元素 " + r.overflowerCount + " 个：" + r.overflowers.join(" / ") + "）");
}
// 竖轴：同一条判据的另一轴。根上多出的一截会被 WebView 拿去撑大布局视口
// （`innerHeight` 从 843 涨到 862 那一发），半透明面板后面就露出白色窗口底。
if (r.maxDocScrollHeight > r.visualHeight) {
  bad.push("竖向：documentElement.scrollHeight 峰值 " + r.maxDocScrollHeight +
           " > visualViewport.height " + r.visualHeight +
           "（布局视口 innerHeight 峰值 " + r.maxInnerHeight + "）");
}
if (bad.length) throw new Error("④ 根上仍有可滚动溢出：\n  - " + bad.join("\n  - "));
console.log("PASS 根上无可滚动溢出：scrollWidth 峰值 " + r.maxBodyScrollWidth + " <= " + r.visualWidth +
            "，scrollHeight 峰值 " + r.maxDocScrollHeight + " <= " + r.visualHeight +
            "（一圈扫 " + r.phaseCount + " 个相位，innerWidth/Height 峰值 " + r.maxInnerWidth + "/" + r.maxInnerHeight +
            "，toolbar.right " + r.toolbarRight + "，hint「" + r.hint + "」）");
' "$READ"

step "⑤ 断言 overscroll 已钉住（shipped CSS 的每条滚动容器 + 根计算值）"
node -e '
const r = JSON.parse(process.argv[1]);
// 读不动 CSSOM 就判不了——判不了必须是红，不能因为 scrollers 是空数组而「全绿」。
if (r.cssomBlocked.length || r.sheetCount < 1 || r.ruleCount < 20) {
  throw new Error("⑤ shipped CSS 读不动（sheetCount=" + r.sheetCount + " ruleCount=" + r.ruleCount +
                  " blocked=" + JSON.stringify(r.cssomBlocked) + "）——判不了，不算绿");
}
if (r.scrollerCount < 1) throw new Error("⑤ shipped CSS 里一条 overflow-y:auto|scroll 都没有？判不了，不算绿");
const bad = [];
if (r.rootOverscroll !== "none") bad.push("html=" + r.rootOverscroll);
if (r.bodyOverscroll !== "none") bad.push("body=" + r.bodyOverscroll);
for (const u of r.unpinned) bad.push(u);
if (bad.length) {
  throw new Error("⑤ overscroll 没钉住：" + bad.join(" / ") +
                  "（滚动容器共 " + r.scrollerCount + " 条：" + r.scrollers.map(s => s.sel).join(", ") + "）");
}
console.log("PASS overscroll " + r.scrollerCount + " 条滚动容器全钉 none（html=" + r.rootOverscroll +
            " body=" + r.bodyOverscroll + "，规则 " + r.ruleCount + " 条）");
' "$READ"

step "⑥ 截图落盘"
"$ADB" exec-out screencap -p > "$OUT/narrow-viewport.png"
ls -l "$OUT/narrow-viewport.png"
echo
echo "NARROW VIEWPORT GATE PASS: 无横向溢出 + 滚动容器钉住 overscroll（抽屉与底栏的观感归 U59 肉眼）"
