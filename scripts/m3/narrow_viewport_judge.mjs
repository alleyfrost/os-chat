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
//    正是这次重写要杀死的抛硬币，且零信号。现在要求 spinnerCount/orbitAnimations/seek/periodMs 都成立，
//    并要求 `.orbit` 的包围盒**确实随相位摆动**（不摆动＝根本没跳相位）。
// ④ 定相保真：摆动只证明**轨道**跳了相位，不证明每个 `.node-upright` 自己的负延迟还在对表上。若把
//    各层写成同一个 delay，量到的是一幅生产里从不存在的歪斜场景，歪过的盒子包围盒更大 ⇒ max 不是
//    产品的 max。页内现在逐相复合「根→`.dev-node`」的 transform 链交来实测倾角，> 2° 即红。
//
// 出话时机沿用 manifest_checks.mjs 那条纪律（Task 12 实测的回归）：**两条判据全过才一次性打 stdout**，
// 失败只走 stderr、stdout 保持 0 字节。门现在吃 exit code，但这条纪律留着——「stdout 非空 ⇔ 全绿」。
import fs from 'node:fs';
import { pathToFileURL } from 'node:url';

const TOL = 0.5; // 亚像素余量：scroll 尺寸是整数、visualViewport 是小数，0.4px 的抖动不算溢出。

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);

/// 页内扫描必须真的跳到各个相位。返回失效原因（一条），没失效返回 null。
function sweepIneffective(sw) {
  if (!sw || typeof sw !== 'object') return '没有 sweep 段——页内根本没交来扫描读数';
  if (sw.seek !== 'currentTime') return `seek=${JSON.stringify(sw.seek)}，不是确定性 seek`;
  if (!sw.orbitFound) return '页内找不到 `.orbit`';
  if (!(isNum(sw.spinnerCount) && sw.spinnerCount > 0)) return 'spinnerCount 是 0——选择器改名后扫描会静默退化成同一个活帧采 N 次';
  if (!(isNum(sw.orbitAnimations) && sw.orbitAnimations > 0)) return '.orbit 上取不到动画，currentTime 无从可设';
  if (!isNum(sw.periodMs) || sw.periodMs < 1000 || sw.periodMs > 600000) return `周期读数不合理：periodMs=${sw.periodMs}`;
  return null;
}

/// 判据一：根上没有可滚动溢出（横竖两轴 × body/documentElement 两个元素）。
export function judgeOverflow(r) {
  const fails = [];
  const passes = [];
  const bail = (msg) => { fails.push(msg); return { fails, passes }; };

  if (!r || r.schema !== 2) return bail(`判据一：读数格式不是 v2（schema=${r && r.schema}）——判不了`);
  if (!isNum(r.visualWidth) || r.visualWidth <= 0) return bail(`判据一：visualWidth 不是正数（${r.visualWidth}）`);
  if (!isNum(r.visualHeight) || r.visualHeight <= 0) return bail(`判据一：visualHeight 不是正数（${r.visualHeight}）`);

  const badSweep = sweepIneffective(r.sweep);
  if (badSweep) return bail(`判据一：扫描没生效，判不了——${badSweep}`);
  const sw = r.sweep;

  const samples = Array.isArray(sw.samples) ? sw.samples : [];
  if (samples.length === 0) return bail('判据一：扫描只有 0 个样本——判不了，不算绿（空数组的 Math.max 是 -Infinity，会空过）');
  if (samples.length !== sw.phases) return bail(`判据一：样本数与相位对不上（samples ${samples.length} vs phases ${sw.phases}）`);
  if (sw.phases < 4) return bail(`判据一：只扫了 ${sw.phases} 个相位——场景在转，少相位判不了`);

  // 逐样本非数检查聚成**一条**：一个键打错会让 8 个样本同时缺，逐条报会淹掉人话，
  // 而调用方（和测试）要的是「哪个字段不可用」这一个结论。
  const KEYS = ['bodySW', 'docSW', 'bodySH', 'docSH'];
  const missing = new Set();
  for (const s of samples) for (const k of KEYS) if (!isNum(s && s[k])) missing.add(k);
  if (missing.size) return bail(`判据一：样本里有非数/缺字段：${[...missing].join(', ')}——判不了，不算绿`);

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
  if (!Number.isInteger(sw.uprightCount) || sw.uprightCount < 0) {
    return bail(`判据一：uprightCount 不是非负整数（${sw.uprightCount}）——页内没按 v2 交账，判不了`);
  }
  let worstTilt = null;
  if (sw.uprightCount > 0) {
    const tilts = samples.map((s) => s.uprightTiltMax);
    if (tilts.some((t) => !isNum(t))) return bail('判据一：有在场节点却没交来实测倾角（uprightTiltMax）——判不了，不算绿');
    worstTilt = Math.max(...tilts);
    if (worstTilt > 2) {
      return bail(`判据一：扫描把节点歪了（实测倾角最大 ${worstTilt.toFixed(1)}°，在场 ${sw.uprightCount} 个）——`
        + '定相弄丢了各反相层自己的相位偏移，量到的包围盒不属于生产');
    }
  }

  const max = (k) => Math.max(...samples.map((s) => s[k]));
  const worst = (k) => samples.reduce((a, s) => (s[k] > a[k] ? s : a), samples[0]).phase;

  // 每条红都带上**采样键名**（docSW 这种）：PASS/FAIL 要能和 readings.json 里的字段对上，
  // 否则下一个改门的人又得重新猜是哪一截。
  const hover = [];
  if (max('bodySW') > r.visualWidth + TOL) hover.push(`body.scrollWidth(bodySW) 峰值 ${max('bodySW')}（相位 ${worst('bodySW')}）`);
  if (max('docSW') > r.visualWidth + TOL) hover.push(`documentElement.scrollWidth(docSW) 峰值 ${max('docSW')}（相位 ${worst('docSW')}）`);
  if (hover.length) fails.push(`判据一：横向有可滚动溢出 > visualWidth ${r.visualWidth.toFixed(2)}：${hover.join(' / ')}`);

  const vhover = [];
  if (max('bodySH') > r.visualHeight + TOL) vhover.push(`body.scrollHeight(bodySH) 峰值 ${max('bodySH')}`);
  if (max('docSH') > r.visualHeight + TOL) vhover.push(`documentElement.scrollHeight(docSH) 峰值 ${max('docSH')}（相位 ${worst('docSH')}）`);
  // 竖向在 2026-10-17 那发里是**下游症状**不是独立前提：横向溢出撑大 IUCV → WebView 缩页 → 可视 CSS 高度变 846；
  // 归档读数里 846 在八个相位上都相同，而相位相关的只有横轴。判它仍然值得（根竖向可滚本身就该红），
  // 但别把它读成「两条独立机制」。见 readouts.txt §2。
  if (vhover.length) fails.push(`判据一：竖向有可滚动溢出 > visualHeight ${r.visualHeight.toFixed(2)}：${vhover.join(' / ')}`);

  if (fails.length) return { fails, passes };
  passes.push(`PASS 判据一 根上无可滚动溢出：bodySW ${max('bodySW')} / docSW ${max('docSW')} <= ${r.visualWidth.toFixed(2)}，`
    + `bodySH ${max('bodySH')} / docSH ${max('docSH')} <= ${r.visualHeight.toFixed(2)}`
    + `（${sw.phases} 个相位，.orbit 右缘 ${Math.min(...rights).toFixed(1)}..${Math.max(...rights).toFixed(1)}px，`
    // 在场节点与实测倾角一起交出来：归档那行要能证明定相没把反相层歪掉，而不是自称没歪。
    + (worstTilt === null ? '在场节点 0 个，倾角无从判' : `在场节点 ${sw.uprightCount} 个，实测倾角最大 ${worstTilt.toFixed(2)}°`) + '）');
  return { fails, passes };
}

/// 判据二：overscroll 钉住。两半——
/// 声明半截（不依赖界面态）：每条把 overflow-y 设成 auto|scroll 的规则，x 与 y **两个轴**都得钉；
/// 实测半截（只判在场的元素）：每个**测到真有可滚溢出**的盒子，计算值两个轴都得是 none。
/// 为什么要实测那一半（评审 Critical ③）：`.scene{overflow:hidden}` 不删溢出，只是把父主从根换成 `.scene`，
/// 而声明式枚举只看 `overflow-y:auto|scroll`——它看不见 `.scene`。反过来，若 `hidden` 在这台机的 WebView
/// 里根本不能成为触摸滚动的靶，那一钉只是装饰。实测这条让两种答案都被盖住：**有可拖的一截 ⇒ 必须钉住**。
export function judgeOverscroll(r) {
  const fails = [];
  const passes = [];
  const bail = (msg) => { fails.push(msg); return { fails, passes }; };

  const css = r && r.css;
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
  for (const s of scrollers) {
    // 逐轴点名：以前只比 shorthand，`overscroll-behavior-x: auto` 那种半钉的形状是绿的。
    if (!isNone(s.overscrollX) || !isNone(s.overscrollY)) {
      fails.push(`${s.sel}（overflow-y:${s.overflowY}）没钉住：x=${s.overscrollX} y=${s.overscrollY}`);
    }
  }

  // 实测那一半：按 key 聚合各相位的越界容器，一个盒子一条红（取溢出最大的那一相）。
  const samples = r.sweep && Array.isArray(r.sweep.samples) ? r.sweep.samples : [];
  if (!samples.length) return bail('判据二：没有扫描样本，实测半截无从判起——判不了');
  const bad = new Map();
  const pinned = new Set(); // 按**盒子**去重：24 相 × 2 盒是 2 个容器，不是 48 个
  for (const s of samples) {
    const list = s && s.stretchables;
    if (!Array.isArray(list)) return bail(`判据二：相位 ${s && s.phase} 没交来 stretchables——判不了`);
    for (const t of list) {
      if (!t || !isNum(t.overX) || !isNum(t.overY)) {
        return bail(`判据二：stretchable ${t && t.key} 的溢出量不是数（overX=${t && t.overX} overY=${t && t.overY}）`);
      }
      if (t.overX <= TOL && t.overY <= TOL) continue; // 亚像素：没有可拖的一截
      if (isNone(t.overscrollX) && isNone(t.overscrollY)) { pinned.add(t.key); continue; }
      const prev = bad.get(t.key);
      if (!prev || Math.max(t.overX, t.overY) > Math.max(prev.overX, prev.overY)) bad.set(t.key, t);
    }
  }
  for (const [key, t] of bad) {
    fails.push(`实测可滚溢出但没钉住：${key}（横 ${t.overX.toFixed(1)}px / 竖 ${t.overY.toFixed(1)}px，x=${t.overscrollX} y=${t.overscrollY}）`);
  }

  if (fails.length) return { fails, passes };
  passes.push(`PASS 判据二 overscroll 钉住：${scrollers.length} 条 auto|scroll 规则 x/y 两轴都 none，`
    + `html/body 计算值 none，实测有可滚溢出的容器 ${pinned.size} 个也全钉住（规则 ${css.ruleCount} 条）`);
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
