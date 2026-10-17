// M3d 窄屏真机门的**判据**单源。页内只测量、这里只判决——两半分开，判决才能离线回归。
// 用法：node scripts/m3/narrow_viewport_judge.mjs <readings.json>
//       或 import { judgeOverflow, judgeOverscroll }（crates/app/ui/test/narrow-viewport-judge.test.js 就这么用）
//
// 为什么判据要从 narrow_viewport.sh 里抽出来（2026-10-17 评审的三条 Critical 全落在判决这一半）：
// ① 横轴以前只断言 `body.scrollWidth`，而归档的红读数里出界的是**根自己**——`docSW 375 > 可视 374.22`
//    在 8 个相位里有 7 个，同期 `bodySW` 是干净的 374。含块是 ICB 的那一类溢出（fixed 子元素、
//    `100vw`、`.drop inset`）门从来看不见。现在两轴各判两个元素（body 与 documentElement）。
// ② 以前 `max*` 由页内算、脚本直接拿来跟上界比：`typeof NaN === "number"` 成立、`Math.max(...[])`
//    是 -Infinity，两者与上界比都是 false ⇒ 采样键打错一个字、或 samples 空数组，门**空过变绿**。
//    现在页内只交原始 per-phase 读数，最大值在这份判据里算；非数/缺字段/样本数对不上/扫描没生效
//    一律先红。「判不了 ⇒ 绿」这条路被逐条堵死，而且每条都有测试钉着。
// ③ 扫描效力：`.orbit`/`.node-upright` 一旦改名，选择器空转，八个采样就退化成「同一个活帧采八次」——
//    正是这次重写要杀死的抛硬币，且零信号。现在要求动效轨道数/orbitAnimations/seek/periodMs 都成立，
//    并要求 `.orbit` 的包围盒**确实随相位摆动**（不摆动＝根本没跳相位）。
// ④ 定相保真：摆动只证明**轨道**跳了相位，不证明每个 `.node-upright` 自己的负延迟还在对表上。若把
//    各层写成同一个 delay，量到的是一幅生产里从不存在的歪斜场景，歪过的盒子包围盒更大 ⇒ max 不是
//    产品的 max。页内现在逐相复合「根→`.dev-node`」的 transform 链交来实测倾角，> 2° 即红。
//
// v3（2026-10-17 第二轮评审的四条 Critical 全在这一版的契约上）改了四件事，所以 schema 从 2 跳到 3，
// 旧读数一律红成「格式不是 v3」而不是被当成 v3 读：
// A. **计数自证**：清单有 8 条上限、候选扫描可能整体退化成 0 个盒。以前这两种情况都读起来像绿——
//    「实测有可滚溢出的容器 0 个也全钉住」可以在门根本没测的情况下成立。现在页内必须交
//    `candidateCount`（候选扫描数到几个盒）与逐相 `stretchableCount`（截断前数到几个有可滚的一截），
//    候选为 0 / 清单比计数短 ⇒ 红。
// B. **倾角的 NaN 不靠最大值传话**：`if (!(d < max)) max = d` 让第一个盒子的 NaN 被第二个盒子的 0.1 盖掉，
//    「量不到」这件事整个消失。现在量不到按**条数**交（逐相 `tiltUnmeasured`），>0 即红。
// C. **倾角守卫不能被改名解除**：只交 `uprightCount` 的话，`.node-upright` 一改名它就变 0，
//    守卫自己解除武装还读起来像「圈里没人」。现在另交独立的场景内容计数 `devNodeCount`，
//    `devNodeCount>0 && uprightCount===0` = 改名，红。
// D. **减弱动效是另一条红**：`@media (prefers-reduced-motion: reduce)` 里 `.orbit` 的 animation 是 none，
//    轨道数天然是 0。那是这台机的设置，不是选择器改名，报成改名会把人支使去查 CSS。现在页内交
//    `reducedMotion`，这一条单独红、红在人话上（去系统设置里关掉再跑）。
//
// 判据二的实测半截也随 v3 收窄了一格（评审 Important ⑦）：只有**用户真能滚的那一轴**（计算值
// `auto|scroll`）才要求钉住。`overflow:hidden` 的盒有可滚的一截（scrollWidth>clientWidth 是真的），
// 但 CSS Overflow 3 里它没有 UA 滚动机制，回弹画不到它身上，`overscroll-behavior` 写在它身上是 inert
//——以前在这里判红是在**要求一条永远不生效的声明**。它仍然点名（溢出从根搬到了哪个盒，读门的人要知道）。
// 撤掉这一半截不行：textarea 的 `overflow:auto` 是 UA 样式、不在任何作者规则里，声明半截枚举看不见它。
//
// 出话时机沿用 manifest_checks.mjs 那条纪律（Task 12 实测的回归）：**两条判据全过才一次性打 stdout**，
// 失败只走 stderr、stdout 保持 0 字节。门现在吃 exit code，但这条纪律留着——「stdout 非空 ⇔ 全绿」。
import fs from 'node:fs';
import { pathToFileURL } from 'node:url';

const TOL = 0.5; // 亚像素余量：scroll 尺寸是整数、visualViewport 是小数，0.4px 的抖动不算溢出。

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);
const isCount = (v) => Number.isInteger(v) && v >= 0; // 条数：小数/负数/字符串都不是交账
// 「用户能滚的那一轴」= 计算值是这两个之一。hidden/clip/visible 都没有 UA 滚动机制。
const USER_SCROLLABLE = (v) => v === 'auto' || v === 'scroll';

/// 页内扫描必须真的跳到各个相位。返回失效原因（一条），没失效返回 null。
function sweepIneffective(sw) {
  if (!sw || typeof sw !== 'object') return '没有 sweep 段——页内根本没交来扫描读数';
  if (sw.seek !== 'currentTime') return `seek=${JSON.stringify(sw.seek)}，不是确定性 seek`;
  if (!sw.orbitFound) return '页内找不到 `.orbit`';
  if (!isCount(sw.trackCount) || sw.trackCount === 0) {
    return '动效轨道数（trackCount）是 0——`.orbit`/`.node-upright` 改名后扫描会静默退化成同一个活帧采 N 次';
  }
  if (!isNum(sw.orbitAnimations) || sw.orbitAnimations <= 0) return '.orbit 上取不到动画，currentTime 无从可设';
  if (!isNum(sw.periodMs) || sw.periodMs < 1000 || sw.periodMs > 600000) return `周期读数不合理：periodMs=${sw.periodMs}`;
  return null;
}

const schemaBail = (r, judge) => {
  if (!r || r.schema !== 3) return `${judge}：读数格式不是 v3（schema=${r && r.schema}）——判不了`;
  return null;
};

/// 判据一：根上没有可滚动溢出（横竖两轴 × body/documentElement 两个元素）。
export function judgeOverflow(r) {
  const fails = [];
  const passes = [];
  const bail = (msg) => { fails.push(msg); return { fails, passes }; };

  const bad = schemaBail(r, '判据一');
  if (bad) return bail(bad);

  const sw = r.sweep;
  // 减弱动效要在「扫描没生效」那一串之前判：这台机上 `.orbit` 的 animation 是 none（glass.css 的
  // prefers-reduced-motion 块），轨道数天然为 0，红成「选择器改名」会把人支使去查 CSS。
  if (!sw || typeof sw.reducedMotion !== 'boolean') {
    return bail(`判据一：reducedMotion 段缺失或不是布尔（${sw && sw.reducedMotion}）——页内没按 v3 交账，判不了`);
  }
  if (sw.reducedMotion) {
    return bail('判据一：这台机开着系统「减弱动效」（prefers-reduced-motion: reduce）——玻璃场景在减弱动效下'
      + '根本不转，`.orbit` 没有可定相的动画 ⇒ 这条门在这台机上产不出绿。要么去系统设置里关掉减弱动效再跑，'
      + '要么这一发交给另一台机。**这不是页面结构的问题**，别顺着「扫描没生效」那句去查选择器。');
  }

  const badSweep = sweepIneffective(sw);
  if (badSweep) return bail(`判据一：扫描没生效，判不了——${badSweep}`);

  const samples = Array.isArray(sw.samples) ? sw.samples : [];
  if (samples.length === 0) return bail('判据一：扫描只有 0 个样本——判不了，不算绿（空数组的 Math.max 是 -Infinity，会空过）');
  if (samples.length !== sw.phases) return bail(`判据一：样本数与相位对不上（samples ${samples.length} vs phases ${sw.phases}）`);
  if (sw.phases < 4) return bail(`判据一：只扫了 ${sw.phases} 个相位——场景在转，少相位判不了`);

  // 逐样本非数检查聚成**一条**：一个键打错会让 8 个样本同时缺，逐条报会淹掉人话，
  // 而调用方（和测试）要的是「哪个字段不可用」这一个结论。
  // visualW/visualH 在这张表里：视口逐相交而不是全局一次——装机的 WebView 会在相位之间改可视视口，
  // 只读一次就把「被撑大的那一相」当合法视口了。
  const KEYS = ['bodySW', 'docSW', 'bodySH', 'docSH', 'visualW', 'visualH'];
  const missing = new Set();
  for (const s of samples) for (const k of KEYS) if (!isNum(s && s[k])) missing.add(k);
  if (missing.size) return bail(`判据一：样本里有非数/缺字段：${[...missing].join(', ')}——判不了，不算绿`);
  // 视口还得是**正数**：0 或负数是量坏了，不是「溢出到 0 宽」。
  for (const k of ['visualW', 'visualH']) {
    if (samples.some((s) => s[k] <= 0)) return bail(`判据一：${k} 不是正数（逐相视口量坏了）——判不了，不算绿`);
  }

  // 效力：包围盒得真的动起来。N 个相位读同一个 rect = 根本没跳到位。
  const rights = samples.map((s) => s.orbitRight);
  const spread = isNum(rights[0]) ? Math.max(...rights) - Math.min(...rights) : NaN;
  if (!isNum(spread) || spread < 4 || new Set(rights).size < Math.min(4, sw.phases)) {
    return bail(`判据一：各相位 .orbit 的包围盒没有随相位变化（span ${isNum(spread) ? spread.toFixed(1) : spread}px）——`
      + '扫描落在同一个角度上，判不了');
  }

  // 反相层保真：定相必须保住每个 .node-upright 自己的相位偏移，节点标签在生产里恒正立
  //（Scene.vue 那个「每个 key 的负延迟只算一次并缓存」是承重的）。页内按各动画自身 t0 加同一增量，
  // 这里判实测倾角。歪了的那一相量到的是**生产里从不存在的场景**（歪过的 92×70 盒子包围盒更大），
  // 取到的 max 就不是产品的 max——所以这条不是洁癖，是判据一的成立条件。
  if (!isCount(sw.devNodeCount) || !isCount(sw.uprightCount)) {
    return bail(`判据一：在场盒子的两档计数不可信（devNodeCount=${sw.devNodeCount} uprightCount=${sw.uprightCount}）`
      + '——页内没按 v3 交账，判不了');
  }
  // 两个计数分开的唯一理由：`.node-upright` 改名后只剩一个数，那个数会变成 0，倾角守卫就自己走开了。
  if (sw.devNodeCount > 0 && sw.uprightCount === 0) {
    return bail(`判据一：有 ${sw.devNodeCount} 个 .dev-node 在场却量不到任何 .node-upright——反相层改名/换结构，`
      + '倾角守卫会静默失效，这一发的「没歪」不作数');
  }
  let worstTilt = null;
  if (sw.uprightCount > 0) {
    const unmeasured = samples.map((s) => s.tiltUnmeasured);
    if (!unmeasured.every(isCount)) {
      return bail('判据一：tiltUnmeasured 不是非负整数——页内没按 v3 交账，判不了');
    }
    // 「量不到」按条数传话，不按最大值：NaN 进最大值会被同相里后面那个有限读数盖掉。
    const anyUnmeasured = unmeasured.reduce((a, b) => a + b, 0);
    if (anyUnmeasured > 0) {
      return bail(`判据一：有 ${anyUnmeasured} 个相位×盒子量不到倾角（在场 ${sw.uprightCount} 个 .node-upright 里没有可测盒子）`
        + '——判不了，不算绿');
    }
    const tilts = samples.map((s) => s.uprightTiltMax);
    if (tilts.some((t) => !isNum(t))) return bail('判据一：有在场节点却没交来实测倾角（uprightTiltMax）——判不了，不算绿');
    worstTilt = Math.max(...tilts);
    if (worstTilt > 2) {
      return bail(`判据一：扫描把节点歪了（实测倾角最大 ${worstTilt.toFixed(1)}°，在场 ${sw.uprightCount} 个）——`
        + '定相弄丢了各反相层自己的相位偏移，量到的包围盒不属于生产');
    }
  }

  // 上界用逐相视口里的**最小值**：最保守那一相。某一相可视宽被缩小时，其它相的绿不能替它担保。
  const visW = Math.min(...samples.map((s) => s.visualW));
  const visH = Math.min(...samples.map((s) => s.visualH));
  const max = (k) => Math.max(...samples.map((s) => s[k]));
  const worst = (k) => samples.reduce((a, s) => (s[k] > a[k] ? s : a), samples[0]).phase;

  // 每条红都带上**采样键名**（docSW 这种）：PASS/FAIL 要能和 readings.json 里的字段对上，
  // 否则下一个改门的人又得重新猜是哪一截。
  const hover = [];
  if (max('bodySW') > visW + TOL) hover.push(`body.scrollWidth(bodySW) 峰值 ${max('bodySW')}（相位 ${worst('bodySW')}）`);
  if (max('docSW') > visW + TOL) hover.push(`documentElement.scrollWidth(docSW) 峰值 ${max('docSW')}（相位 ${worst('docSW')}）`);
  if (hover.length) fails.push(`判据一：横向有可滚动溢出 > 逐相最小可视宽 ${visW.toFixed(2)}：${hover.join(' / ')}`);

  const vhover = [];
  if (max('bodySH') > visH + TOL) vhover.push(`body.scrollHeight(bodySH) 峰值 ${max('bodySH')}`);
  if (max('docSH') > visH + TOL) vhover.push(`documentElement.scrollHeight(docSH) 峰值 ${max('docSH')}（相位 ${worst('docSH')}）`);
  // 竖向在 2026-10-17 那发里是**下游症状**不是独立前提：横向溢出撑大 IUCV → WebView 缩页 → 可视 CSS 高度变 846；
  // 归档读数里 846 在八个相位上都相同，而相位相关的只有横轴。判它仍然值得（根竖向可滚本身就该红），
  // 但别把它读成「两条独立机制」。见 readouts.txt §2。
  if (vhover.length) fails.push(`判据一：竖向有可滚动溢出 > 逐相最小可视高 ${visH.toFixed(2)}：${vhover.join(' / ')}`);

  if (fails.length) return { fails, passes };
  passes.push(`PASS 判据一 根上无可滚动溢出：bodySW ${max('bodySW')} / docSW ${max('docSW')} <= ${visW.toFixed(2)}，`
    + `bodySH ${max('bodySH')} / docSH ${max('docSH')} <= ${visH.toFixed(2)}`
    + `（${sw.phases} 个相位，.orbit 右缘 ${Math.min(...rights).toFixed(1)}..${Math.max(...rights).toFixed(1)}px，`
    // 在场节点与实测倾角一起交出来：归档那行要能证明定相没把反相层歪掉，而不是自称没歪。
    + (worstTilt === null ? '在场节点 0 个，倾角无从判' : `在场节点 ${sw.uprightCount} 个，实测倾角最大 ${worstTilt.toFixed(2)}°`) + '）');
  return { fails, passes };
}

/// 判据二：overscroll 钉住。两半——
/// 声明半截（不依赖界面态）：每条规则里**用户真能滚的那一轴**（声明值 auto|scroll）必须钉住该轴的
/// overscroll-behavior；另一轴没写或写 hidden/clip 的是 inert 声明，不强求（M3e 把这一半改成逐轴，与实测半截同口径）。
/// 实测半截（只判在场的元素）：每个**用户真能滚且量到可滚的一截**的盒子，计算值那一轴得是 none。
/// 为什么要实测那一半（评审 Critical ③）：声明式枚举只看**作者规则**，而 textarea 的 `overflow:auto`
/// 是 UA 样式、不在任何作者规则里 ⇒ 只有实测这一半能接住它。
/// 为什么两半都只看用户能滚的轴（评审 Important ⑦）：见文件头 D 之后的那段。
export function judgeOverscroll(r) {
  const fails = [];
  const passes = [];
  const bail = (msg) => { fails.push(msg); return { fails, passes }; };

  const bad = schemaBail(r, '判据二');
  if (bad) return bail(bad);

  const css = r.css;
  if (!css || typeof css !== 'object') return bail('判据二：没有 css 段——判不了');
  // 读不动 CSSOM 就判不了——判不了必须是红，不能因为 scrollers 是空数组而「全绿」。
  if (!isNum(css.sheetCount) || css.sheetCount < 1 || !isNum(css.ruleCount) || css.ruleCount < 20
    || (Array.isArray(css.cssomBlocked) && css.cssomBlocked.length)) {
    return bail(`判据二：shipped CSS 读不动（sheetCount=${css.sheetCount} ruleCount=${css.ruleCount} `
      + `blocked=${JSON.stringify(css.cssomBlocked || [])}）——判不了，不算绿`);
  }

  const isNone = (v) => v === 'none';
  for (const [label, x, y] of [['html', css.rootOverscrollX, css.rootOverscrollY],
    ['body', css.bodyOverscrollX, css.bodyOverscrollY]]) {
    if (!isNone(x) || !isNone(y)) fails.push(`${label} 计算值没钉住：x=${x} y=${y}`);
  }

  const scrollers = Array.isArray(css.scrollers) ? css.scrollers : [];
  if (scrollers.length === 0) return bail('判据二：shipped CSS 里一条 overflow-y:auto|scroll 都没有？判不了，不算绿');
  let checkedAxes = 0; // 读数用：这一半到底要求了几根轴钉住——逐轴口径下它不等于「规则数 × 2」
  for (const s of scrollers) {
    // 逐轴**各查各的**（M3e：与实测半截同一口径，见文件头评审 Important ⑦ 那段）。
    // 以前是「任一轴 auto|scroll ⇒ 两轴都得钉」，那条 x 轴上根本没有 UA 滚动机制、overscroll 是 inert，
    // 拿它判红等于让作者为不存在的滚动机制买单。
    // 缺字段（overflowX/overflowY 不是字符串）在这条口径下同样算「没有用户可滚机制」⇒ 那一轴**不检查**：
    // 判决这半截不猜采集侧漏了什么，轴名单是实测半截交给它的。终审 Minor-3 登记的就是这一点。
    if (USER_SCROLLABLE(s.overflowX)) {
      checkedAxes++;
      if (!isNone(s.overscrollX)) {
        fails.push(`${s.sel}（overflow-x:${s.overflowX}）x 轴没钉住：overscroll-behavior-x=${s.overscrollX}`);
      }
    }
    if (USER_SCROLLABLE(s.overflowY)) {
      checkedAxes++;
      if (!isNone(s.overscrollY)) {
        fails.push(`${s.sel}（overflow-y:${s.overflowY}）y 轴没钉住：overscroll-behavior-y=${s.overscrollY}`);
      }
    }
  }

  // 实测那一半：按 key 聚合各相位的越界容器，一个盒子一条红（取溢出最大的那一相）。
  const sw = r.sweep;
  const samples = sw && Array.isArray(sw.samples) ? sw.samples : [];
  if (!samples.length) return bail('判据二：没有扫描样本，实测半截无从判起——判不了');
  // 候选计数是这一半的**自证**：0 个候选 = 同步扫描整体退化（选择器/文档结构变了），
  // 那时 stretchables 全是空数组，旧版会绿写成「0 个容器也全钉住」。
  if (!isCount(sw.candidateCount) || sw.candidateCount <= 0) {
    return bail(`判据二：可滚容器候选数是 ${JSON.stringify(sw.candidateCount)}——0 或不可信意味着实测半截根本没扫到盒子，`
      + '「没容器要钉」这句不算绿');
  }
  const bad_ = new Map();
  const pinned = new Set(); // 按**盒子**去重：24 相 × 2 盒是 2 个容器，不是 48 个
  const inert = new Set();  // hidden/clip 那一档：量到可滚的一截，但用户滚不动 ⇒ 只点名
  const truncated = new Set();
  for (const s of samples) {
    const list = s && s.stretchables;
    if (!Array.isArray(list)) return bail(`判据二：相位 ${s && s.phase} 没交来 stretchables——判不了`);
    // 页内清单有 8 条上限。计数比清单长 = 第 9 个盒没交上来；计数比清单短 = 页内自己矛盾。两种都不能
    // 拿交上来的那几条的绿当全体的绿。
    if (!isCount(s.stretchableCount)) return bail(`判据二：相位 ${s.phase} 的 stretchableCount 不是非负整数`
      + `（${JSON.stringify(s.stretchableCount)}）——判不了`);
    if (s.stretchableCount !== list.length) {
      truncated.add(`相位 ${s.phase}：计数 ${s.stretchableCount} 与清单 ${list.length} 对不上`
        + (s.stretchableCount > list.length ? '（清单被 8 条上限截断，没交的那几个盒无从判）' : '（页内交账自相矛盾）'));
      continue;
    }
    for (const t of list) {
      if (!t || !isNum(t.overX) || !isNum(t.overY)) {
        return bail(`判据二：stretchable ${t && t.key} 的溢出量不是数（overX=${t && t.overX} overY=${t && t.overY}）`);
      }
      // 计算值 overflow 决定「这一轴用户滚不滚得动」；缺了它就无法区分该钉的和 inert 的，
      // 不许悄悄当成「不是 auto 所以不用钉」。
      if (!t || typeof t.overflowX !== 'string' || typeof t.overflowY !== 'string') {
        return bail(`判据二：stretchable ${t && t.key} 没交来计算值 overflow（overflowX=${t && t.overflowX}`
          + ` overflowY=${t && t.overflowY}）——分不清用户可滚还是 inert，判不了`);
      }
      const axes = [['x', t.overX, t.overflowX, t.overscrollX], ['y', t.overY, t.overflowY, t.overscrollY]];
      for (const [name, over, ov, sb] of axes) {
        if (over <= TOL) continue;                     // 亚像素：没有可拖的一截
        if (!USER_SCROLLABLE(ov)) { inert.add(t.key); continue; }  // 非 auto|scroll（hidden/clip/visible）：inert，只点名
        if (!isNone(sb)) {
          const prev = bad_.get(t.key);
          if (!prev || over > prev.worst) bad_.set(t.key, { ...t, worst: over, axis: name, axisOverflow: ov });
        } else pinned.add(t.key);
      }
    }
  }
  if (truncated.size) return bail(`判据二：${[...truncated].join('；')}`);
  for (const [key, t] of bad_) {
    fails.push(`实测用户可滚但没钉住：${key}（overflow-${t.axis}=${t.axisOverflow} 的那一轴量到 ${t.worst.toFixed(1)}px 可滚的一截，`
      + `overscroll-${t.axis}=${t.axis === 'x' ? t.overscrollX : t.overscrollY}）`);
  }

  if (fails.length) return { fails, passes };
  passes.push(`PASS 判据二 overscroll 钉住：${scrollers.length} 条 auto|scroll 规则里用户真能滚的 ${checkedAxes} 根轴全 none，`
    + `html/body 计算值 none，候选 ${sw.candidateCount} 个盒里实测用户可滚的容器 ${pinned.size} 个也全钉住`
    + (inert.size ? `；另有 ${inert.size} 个盒带可滚的一截、但那一轴用户滚不动（计算值不是 auto|scroll，`
      + '是 hidden/clip/visible 这类——没有 UA 滚动机制，回弹画不到它身上，只点名不判红）' : '')
    + `（规则 ${css.ruleCount} 条）`);
  return { fails, passes };
}

export function judgeAll(r) {
  const a = judgeOverflow(r);
  const b = judgeOverscroll(r);
  return { fails: [...a.fails, ...b.fails], passes: [...a.passes, ...b.passes] };
}

// 只有被当命令跑时才碰 argv/FS——测试 import 进来不该触发 IO。
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const file = process.argv[2];
  if (!file) { console.error('用法：node scripts/m3/narrow_viewport_judge.mjs <readings.json>'); process.exit(2); }
  let reading;
  try {
    reading = JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch (e) {
    console.error(`读数文件读不了或不是 JSON：${e.message}`);
    process.exit(1);
  }
  const { fails, passes } = judgeAll(reading);
  if (fails.length) {
    for (const f of fails) console.error('FAIL ' + f);
    process.exit(1);
  }
  for (const p of passes) console.log(p);
}
