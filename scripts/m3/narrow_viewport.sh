#!/usr/bin/env bash
# M3 平台面真机门（spec §6/§7）：两条判据，都读**装在这台机上的那份产物**。判决在
# scripts/m3/narrow_viewport_judge.mjs 一份里（本脚本只测量、只交读数，不判）。
#
# 判据一「根上没有可滚动溢出」：body 与 documentElement 两个元素 × 横竖两轴，四个 scroll 尺寸都
#   不许超过**逐相视口里最小的那一档**。要扫 N 个相位而不是单帧：径向场景 150s 转一圈，`.orbit` 这个转动
#   正方形的轴对齐包围盒随相位变宽，**危险角窗口按 CSS 几何反解只有 |θ−45°| < 10.03°**（全窗 20.06°；
#   按 s=72vmin、374.22 CSS 视口反解 TOL 0.5 那一条——这数是**算出来的**，不是量出来的），单帧采样等于抛硬币。
#   相位用**逐条轨道各减同一个 Δ 秒的 `animation-delay`** 定相（progress = (t − start) − delay，
#   各条减同一个 Δ ⇒ 相对相位不变 ⇒ 整场像被转了 Δ 秒，反相层不会歪——这正是不用 WAAPI 的原因）：
#   不用 `Animation.currentTime`——`Element.getAnimations` 是 Chrome 84+，下限机（本门判的那台机
#   Huawei Chrome/78）实测是 `undefined`，在那台机上 `currentTime` 这条路结构性地走不通。改用
#   `getComputedStyle(el).animationDelay`（Chrome 78 就有），改写 `el.style.animationDelay` 后
#   `void document.body.offsetHeight` 强制一次同步 layout 即读到新相位。真机 24 相复量 want/got
#   最大偏差 0.000°、最大净倾角 0.00°、复位 == a0——证完「Δ 减得不破坏相对相位」与「逐字复位安全」。
#   24 相 ⇒ 15° 间隔落得进 20.06° 的窗口 ⇒ **保证检出**；但离峰值最远可差 7.5°，采到的最大值 376.00 比真峰值
#   377.63 低 1.63px ⇒ **不保证峰值本身**（归档引用这个数时要带这句限定，别说成「峰值必被采到」）。
#   定相把各动画各自的起点当偏移保留，所以节点的反相层不会歪（`.node-upright` 那个每 key 缓存的负延迟
#   在生产里是承重的，不能覆盖它）。这条保真不是自称的：页内复合「根→`.dev-node`」整条 transform 链量出
#   实测倾角，逐相交来由判据一判（> 2° 即红——歪了的相位量到的是生产里不存在的场景，它取到的 max 就不是
#   产品的 max）。「量不到」按**条数**交（逐相 tiltUnmeasured）、场景内容与反相层按**两档计数**交
#  （devNodeCount / uprightCount）：改名或 NaN 都不许把这条守卫静默解除。
#   逐相 want/got 保真：want = (a0 + 360·i/PH) % 360，got = 从 `.orbit` 自己的 computed transform
#   反解（DOMMatrixReadOnly，atan2(b,a)）。want==got ⇒ Δ 减得确实把相位落到了命令角上；差 > 2° 即红——
#   没落到指令角的扫描量到的 max 不是产品的 max（这条守卫之前缺，是评审 Important ⑦ 的收窄）。
#   圈里没节点 ⇒ 两档都是 0 ⇒ 不判倾角；这台机开着系统减弱动效 ⇒ reducedMotion=true ⇒ 单独红一句人话，
#   不混进「扫描没生效」（那条红的话头会把人支使去查选择器）。
#   为什么以前只判 body：`body.scrollWidth` 是**内容**溢出，`documentElement.scrollWidth` 才是根这一档
#   可滚的那一截；归档的红读数里出界的正是后者（docSW 375 > 374.22，同期 bodySW 干净的 374）。
# 判据二「滚动容器钉住 overscroll」：Android 12+ 的 WebView 在滚动边界画「拉伸回弹」——整页被拽变形、
#   半透明面板后面露出白色窗口底。症状是 2026-10-17 用户口报（「背景没固定…出现白边」），机制的两条
#   前提都在真机量到了，但 `adb shell input swipe` 的合成拖拽没能把它画进截图（读数与这条局限见
#   capture/m3d-overscroll-2026-10-17/readouts.txt）——**所以本门判的是声明与实测状态，不是「不再画回弹」这个观感**。
#   两半：不依赖界面态的那半判 shipped CSS 里每条 `overflow-x|y: auto|scroll` 规则，**逐轴各查各的**
#   （M3e：声明值 auto|scroll 的那一轴必须钉住该轴的 overscroll-behavior，另一轴没写/写 hidden 的是 inert 声明，不强求）；
#   依赖在场元素的那半只判**用户真能滚的那一轴**（计算值 auto|scroll）——hidden/clip 的盒按 CSS Overflow 3
#   没有 UA 滚动机制，回弹画不到它身上，量到可滚的一截也只点名不判红（以前在这儿判红是要求一条永不生效的
#   声明）。实测这一半不能撤：textarea 的 `overflow:auto` 是 UA 样式、不在任何作者规则里，声明半截看不见它。
#   计数自证：候选扫描数到几个盒（candidateCount）、截断前数到几个有可滚的一截（逐相 stretchableCount）
#   都要交上来——候选 0 个或清单被 8 条上限截断，都读起来像「没容器要钉，绿」，那是门没测。
#
# 需要：手机插着（USB 调试）+ oschat 在跑 + **debug** APK（WebView 自带 devtools socket，不必重编、不装任何东西）。
#   release 包不暴露 `webview_devtools_remote_<pid>`（实测 socket 数 0）⇒ 这条门对 release 装机**结构性跑不了**，
#   GREEN 只 certify debug 那一份产物；两者共用同一个 ui/dist，残余风险登记在验收台账里。
# 不进 android_apk.sh——那条构建门不许依赖设备；口径同 scripts/m1/hub_preflight.sh 那种「可单跑的门」。
# 跑法：bash scripts/m3/narrow_viewport.sh（仓库根）
set -euo pipefail
cd "$(dirname "$0")/../.."
[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"

ADB="${ANDROID_HOME:?ANDROID_HOME 未设（~/.zshenv）}/platform-tools/adb"
OUT=${OUT_DIR:-docs/superpowers/capture/m3d-overscroll-$(date +%F)}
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

step "③ 页内采样：扫 24 个相位取四轴 scroll 尺寸 + 可滚容器实测 + shipped CSS 声明"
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
# 页内**只测量、只交原始读数**：最大值、判定、门槛全在 narrow_viewport_judge.mjs 里——
# 那样判决才能离线回归（那份 .mjs 由 crates/app/ui/test/narrow-viewport-judge.test.js 的 node --test 钉着，
# 含「旧门会空过」的每一种形状——条数不写在这儿，写死的数一定会过期，以 `node --test` 为准）。
EXPR='(() => {
  const PHASES = 24;          // 15° 间隔落得进危险角窗口（按 s=72vmin、374.22 视口反解出 |θ−45°| < 10.03°）
                              // ⇒ 保证**检出**；离峰值最远可差 7.5°，采到的最大值比真峰值低约 1.6px
                              // ⇒ 不保证峰值本身那句话别说（归档里引这个数时要带这句限定）
  const TOL = 0.5;            // 亚像素余量
  const de = document.documentElement;
  const orbit = document.querySelector(".orbit");
  // vw 只喂下面那次**静态**诊断扫描。判决用的视口逐相交（samples 里的 visualW/visualH）：一次同步
  // 扫描里 DOM 不动，但 WebView 在相位之间会改可视视口（归档里 innerHeight 843→846 是同一类），
  // 全局读一次再拿去比后面各相，等于把「被撑大的那一相」当合法视口。
  const vw = visualViewport.width;
  // 减弱动效：glass.css 的 @media (prefers-reduced-motion: reduce) 把 .orbit/.node-upright/.ring 的
  // animation 设成 none。开着这台机的这个设置时轨道数天然为 0——那是**设备设置**，不是选择器改名，
  // 必须单独交出去让判据红在人话上（不然永远查不到为什么这扇门在这台机上产不出绿）。
  const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // 要定相的是「会转的那些盒子」上的 CSS 动画：.orbit 的 orbit-spin 与各 .node-upright 的 orbit-counter。
  // 按 computed animationName 取（不调 getAnimations——那是 Chrome 84+，下限机 Chrome/78 是 undefined）。
  // 相位来源 = 逐条轨道各减同一个 Δ 秒的 animation-delay（progress = (t-start)-delay，各条减同一个 Δ
  // ⇒ 相对相位不变 ⇒ 反相层不歪）。改写 el.style.animationDelay 后 void offsetHeight 强制同步 layout
  // 即读到新相位；finally 逐字复位 el.style.animationDelay（Vue 只 diff 自己的 binding 对象，不在意 DOM
  // 上暂存了什么，所以保存 + 恢复那串 inline 值是安全的）。
  const orbitAnimName = orbit ? getComputedStyle(orbit).animationName : "none";
  const tracks = [];
  for (const el of document.querySelectorAll(".orbit, .node-upright")) {
    const nm = getComputedStyle(el).animationName;
    if (nm !== "orbit-spin" && nm !== "orbit-counter") continue;
    tracks.push({ el: el, name: nm,
                  base: parseFloat(getComputedStyle(el).animationDelay) || 0,
                  saved: el.style.animationDelay });
  }
  const orbitAnim = orbit ? tracks.find((t) => t.name === "orbit-spin") : null;
  const periodMs = orbitAnim ? parseFloat(getComputedStyle(orbit).animationDuration) * 1000 : NaN;

  // 反相层保真的实测：`.dev-node` 在生产里恒正立（orbit/upright 同速反向，每个 key 的负延迟保住
  // 挂载时的对表——Scene.vue:70-85 那条缓存不变式）。倾角要复合**从根到该元素的整条 transform 链**：
  // 只读 `.node-upright` 自己的 computed transform 只含反相那一半，正相在 `.orbit` 上，看不见的。
  // 两档计数分开交（devNodeCount = 场景内容、uprightCount = 反相层）：只交后者的话 `.node-upright`
  // 一改名它就变 0，倾角守卫自己解除武装还读起来像「圈里没人」。
  // 层里没有可测盒子 ⇒ 计入 tiltUnmeasured（**条数**），不靠最大值传话：NaN 进了最大值会被同相里
  // 后面那个有限读数盖掉，「没量到」这件事整个消失，那正是「量了 0 个盒子」读成「倾角 0°，全绿」。
  const devNodeCount = document.querySelectorAll(".dev-node").length;
  const uprightEls = [...document.querySelectorAll(".node-upright")];
  // `.orbit` 此刻的绝对相位角（deg, [0,360))——want/got 里 got 的来源。
  // DOMMatrixReadOnly Chrome 78 就有；computed transform 在跑着的 CSS 动画上是**实时值**。
  const degOf = (el) => {
    const t = getComputedStyle(el).transform;
    if (!t || t === "none") return 0;
    const m = new DOMMatrixReadOnly(t);
    let d = Math.atan2(m.b, m.a) * 180 / Math.PI;
    if (d < 0) d += 360;
    return d;
  };
  // 反相层保真的实测：`.dev-node` 在生产里恒正立（orbit/upright 同速反向，每个 key 的负延迟保住
  // 挂载时的对表——Scene.vue 那条 counterDelay 缓存不变式）。倾角要复合**从根到该元素的整条 transform 链**：
  // 只读 `.node-upright` 自己的 computed transform 只含反相那一半，正相在 `.orbit` 上，看不见的。
  // 两档计数分开交（devNodeCount = 场景内容、uprightCount = 反相层）：只交后者的话 `.node-upright`
  // 一改名它就变 0，倾角守卫自己解除武装还读起来像「圈里没人」。
  // 层里没有可测盒子 ⇒ 计入 tiltUnmeasured（**条数**），不靠最大值传话：NaN 进了最大值会被同相里
  // 后面那个有限读数盖掉，「没量到」这件事整个消失，那正是「量了 0 个盒子」读成「倾角 0°，全绿」。
  const tiltDegOf = (el) => {
    const own = [];
    for (let n = el; n && n !== de; n = n.parentElement) own.push(getComputedStyle(n).transform);
    let m = new DOMMatrixReadOnly();
    for (let i = own.length - 1; i >= 0; i--) {
      const t = own[i];
      if (t && t !== "none") m = m.multiply(new DOMMatrixReadOnly(t));
    }
    return Math.abs(Math.atan2(m.b, m.a) * 180 / Math.PI);
  };

  // 可拉伸容器候选：计算值 overflow-x/y 非 visible 的元素。同步扫描期间 DOM 不动，读一次算候选与计算值。
  // 交**计算值 overflow** 而不是只交 overscroll：判据二实测那一半要按「用户真能滚的那一轴」判
  //（auto|scroll 才要求钉；hidden/clip 没有 UA 滚动机制，写在它身上的 overscroll-behavior 是 inert，
  // 只能点名不能判红）。这个区分门自己做不了，只能由页内把计算值交上来。
  // key 带候选序号角标：两个同类名元素（两个 .dev-node、两个 .node-label）以前会撞成同一个 key，
  // 判据按 key 聚合就把「两个盒都钉住了」读成「一个盒钉住了」。DOM 在同步扫描里不动 ⇒ 同一个盒各相同号。
  const candidates = [];
  for (const el of document.querySelectorAll("*")) {
    const cs = getComputedStyle(el);
    if (cs.overflowX === "visible" && cs.overflowY === "visible") continue;
    const cls = (typeof el.className === "string" && el.className.trim()) ? "." + el.className.trim().split(/\s+/)[0] : "";
    candidates.push({ el, key: el.tagName.toLowerCase() + cls + "[" + candidates.length + "]",
                      overflowX: cs.overflowX, overflowY: cs.overflowY,
                      overscrollX: cs.overscrollBehaviorX, overscrollY: cs.overscrollBehaviorY });
  }

  // 元素 rect 出界是**诊断**不是判据：修好后 `.orbit` 的包围盒照样超过视口，只是被 `.scene` 裁掉了。
  // 所以它只在红的时候用来点名，绝不参与判决。随相位动的只有 .orbit 那一族，静态的测一次就够。
  const movers = orbit ? [orbit, ...orbit.querySelectorAll("*")] : [];
  const statics = [...document.querySelectorAll("body *")].filter((el) => !orbit || !orbit.contains(el));
  const rightOf = (el) => el.getBoundingClientRect().right;
  let staticMaxRight = -Infinity; const staticOverflowers = [];
  for (const el of statics) {
    const rr = rightOf(el);
    if (rr > staticMaxRight) staticMaxRight = rr;
    if (rr > vw + TOL && staticOverflowers.length < 8) staticOverflowers.push(el.tagName.toLowerCase() + "@" + Math.round(rr));
  }

  const samples = [];
  let seek = "delay";
  const periodS = Number.isFinite(periodMs) ? periodMs / 1000 : NaN;
  if (reducedMotion) {
    seek = "reducedMotion";  // 这台机的设置：轨道数为 0 是**应该**的，判据红在「关掉减弱动效再跑」那一句
  } else if (!orbit || !orbitAnim || !Number.isFinite(periodS) || periodS <= 0) {
    seek = "unreadable";   // 判不了——交空样本，由判据红成「扫描没生效」，绝不交一份看起来绿的读数
  } else {
    const a0 = degOf(orbit);
    try {
      for (let i = 0; i < PHASES; i++) {
        const ds = periodS * i / PHASES;
        // 每条轨道各减**同一个** Δ 秒的 animation-delay ⇒ 相对相位不变 ⇒ 整场像被转了 Δ 秒，
        // 反相层不歪（Δ 减得对不对由逐相 want/got 守卫钉死，不由这条注释自称）。
        for (const t of tracks) t.el.style.animationDelay = (t.base - ds).toFixed(3) + "s";
        void document.body.offsetHeight;  // 强制一次同步 layout，立刻读到新相位（不靠 rAF）
        const body = document.body;
        let moverMaxRight = -Infinity; const overflowers = [];
        for (const el of movers) {
          const rr = rightOf(el);
          if (rr > moverMaxRight) moverMaxRight = rr;
          if (rr > vw + TOL && overflowers.length < 4) overflowers.push(el.tagName.toLowerCase() + "@" + Math.round(rr));
        }
        // 清单有 8 条上限（读数文件要能给人看），但**计数取截断前的条数**：判据发现计数比清单长就红，
        // 不会再拿前 8 个盒的绿当第 9 个盒的绿。
        const stretchables = []; let stretchableCount = 0;
        for (const c of candidates) {
          const overX = c.el.scrollWidth - c.el.clientWidth;
          const overY = c.el.scrollHeight - c.el.clientHeight;
          if (overX > TOL || overY > TOL) {
            stretchableCount++;
            if (stretchables.length < 8) stretchables.push({ key: c.key, overX: +overX.toFixed(2), overY: +overY.toFixed(2),
                                                             overflowX: c.overflowX, overflowY: c.overflowY,
                                                             overscrollX: c.overscrollX, overscrollY: c.overscrollY });
          }
        }
        let uprightTiltMax = 0; let tiltUnmeasured = 0;
        for (const u of uprightEls) {
          const box = u.firstElementChild;
          const d = box ? tiltDegOf(box) : NaN;
          if (!Number.isFinite(d)) { tiltUnmeasured++; continue; }
          if (!(d < uprightTiltMax)) uprightTiltMax = d;
        }
        // 逐相 want/got：want = (a0 + 360·i/PH) % 360（命令角），got = .orbit 当下 computed transform 反解。
        // want==got ⇒ delay 步进真的落到了指令角上；差 > 2° 即红——没落到的扫描量到的 max 不是产品的 max。
        const wantDeg = (a0 + 360 * i / PHASES) % 360;
        const gotDeg = degOf(orbit);
        samples.push({ phase: i + "/" + PHASES,
                       bodySW: body.scrollWidth, docSW: de.scrollWidth,
                       bodySH: body.scrollHeight, docSH: de.scrollHeight,
                       visualW: visualViewport.width, visualH: visualViewport.height,
                       innerW: innerWidth, innerH: innerHeight,
                       orbitRight: +rightOf(orbit).toFixed(2), moverMaxRight: +moverMaxRight.toFixed(2),
                       uprightTiltMax: +uprightTiltMax.toFixed(2), tiltUnmeasured,
                       wantDeg: +wantDeg.toFixed(2), gotDeg: +gotDeg.toFixed(2),
                       stretchableCount, overflowers, stretchables, });
      }
    } finally {
      // 复位必须在**同步**路径上：同步抛错也走 finally，装机那份产物不会被留在错相位的状态
      //（旧写法要等两帧落定，页面一冻结 finally 就不执行，⑥ 再截一张失败现场留下的图）。
      // 逐字复位：el.style.animationDelay = t.saved。Vue 只 diff 自己的 binding 对象，不读 DOM，
      // 所以暂存 + 恢复那串 inline 值不会和 Vue 的 patch 打架（Scene.vue 绑的就是 animationDelay）。
      for (const t of tracks) {
        try { t.el.style.animationDelay = t.saved; } catch (e) {}
      }
      void document.body.offsetHeight;
    }
  }

  // shipped CSS 的声明半截：递归一层 @media（漏进嵌套块的选择器会变成「门绿、真机白边还在」那种静默假绿）。
  const scrollers = []; let ruleCount = 0; const blocked = [];
  const walk = (rs) => {
    for (const r of rs) {
      if (r.cssRules && !r.selectorText) { walk(r.cssRules); continue }
      if (!r.selectorText || !r.style) continue;
      ruleCount++;
      const ox = r.style.overflowX || "(未写)", oy = r.style.overflowY || "(未写)";
      if (ox !== "auto" && ox !== "scroll" && oy !== "auto" && oy !== "scroll") continue;
      // 长手优先（`overscroll-behavior-x: auto` 这种半钉的形状只有长手看得出来）；长手取不到值时
      // 才认 shorthand 的 none——否则 `overscroll-behavior: none` 会被读成 (未写)，是假红。
      const sb = r.style.overscrollBehavior || "";
      const px = r.style.overscrollBehaviorX || (sb === "none" ? "none" : "(未写)");
      const py = r.style.overscrollBehaviorY || (sb === "none" ? "none" : "(未写)");
      scrollers.push({ sel: r.selectorText, overflowX: ox, overflowY: oy, overscrollX: px, overscrollY: py });
    }
  };
  for (const sh of document.styleSheets) {
    try { walk(sh.cssRules) } catch (e) { blocked.push(sh.href || "inline") }
  }
  const root = getComputedStyle(de), bodyCs = getComputedStyle(document.body);

  return {
    schema: 4,
    sweep: { phases: PHASES, seek, trackCount: tracks.length, orbitFound: !!orbit,
             orbitAnimName, periodMs,
             reducedMotion, devNodeCount, uprightCount: uprightEls.length,
             candidateCount: candidates.length, samples, },
    // 诊断段（不参与判决）：谁把 rect 顶出界、顶到哪。
    diagnostics: { staticMaxRight: +staticMaxRight.toFixed(2), staticOverflowers,
                   moverMaxRightMax: samples.length ? Math.max(...samples.map((s) => s.moverMaxRight)) : null,
                   innerWMax: samples.length ? Math.max(...samples.map((s) => s.innerW)) : null,
                   innerHMax: samples.length ? Math.max(...samples.map((s) => s.innerH)) : null },
    css: { sheetCount: document.styleSheets.length, ruleCount, cssomBlocked: blocked,
           rootOverscrollX: root.overscrollBehaviorX, rootOverscrollY: root.overscrollBehaviorY,
           bodyOverscrollX: bodyCs.overscrollBehaviorX, bodyOverscrollY: bodyCs.overscrollBehaviorY,
           scrollers,
    },
  };
})()'
READ=$(CDP_WS="$WS" CDP_EXPR="$EXPR" node "$TMP/cdp.mjs" || true)
# cdp.mjs 把失败打成一行话（`THROW: …` / `ERR …` / `WS-ERROR …`），不是 JSON；
# 不在这里拦的话，判据的 JSON.parse 会抛一堆 Node 栈，把「forward 没成 / socket 断了」这种人话盖掉。
# `|| true` 是这条 guard 能生效的前提：`ws.onerror` 走 `process.exit(1)`，set -e 下失败赋值会当场终止，
# 那一行话连同 `READ` 一起被丢掉、下面这个 case 永远不执行——本脚本最可能红的路径就成了一场静默死亡。
case "$READ" in
  '{'*) ;;
  *) echo "③ CDP 没给出读数：$READ"; exit 1;;
esac
printf '%s\n' "$READ" > "$OUT/narrow-viewport.json"
echo "读数落盘 $OUT/narrow-viewport.json"

step "④ 判决（判据单源：scripts/m3/narrow_viewport_judge.mjs）"
# 门吃 exit code；红的时候原因已经由判据打在 stderr 上，这里只补一句是哪个调用点。
node scripts/m3/narrow_viewport_judge.mjs "$OUT/narrow-viewport.json" \
  || { echo "④ 两条判据没过（上一条判据的 stderr 就是原因）"; exit 1; }

step "⑤ 截图落盘（只在成功路径上截——失败时界面停在哪儿是未知的，截了反而像证据）"
"$ADB" exec-out screencap -p > "$OUT/narrow-viewport.png"
ls -l "$OUT/narrow-viewport.png"
echo
echo "NARROW VIEWPORT GATE PASS: 根上无可滚动溢出（两轴 × body/documentElement）+ 滚动容器钉住 overscroll（抽屉与底栏的观感归 U70 肉眼）"
