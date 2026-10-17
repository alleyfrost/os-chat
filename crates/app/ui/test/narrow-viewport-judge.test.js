// M3d 窄屏真机门的**判据**回归测试。
// 为什么这份测试住在 UI 的 test/ 里：`npm test`（node --test test/*.test.js）是仓库唯一在跑的
// node 测试入口，判据放进别的目录就不会被任何命令跑到，等于没有测试。被测对象是
// scripts/m3/narrow_viewport_judge.mjs——它是 Mac 侧纯函数（吃页内采到的读数 JSON，出 PASS/红），
// 不碰设备，所以能离线回归。
//
// 这一批用例是 2026-10-17 两轮评审的直接产物。主线：
// ① 横轴两截都要判：归档的红读数里 `docSW 375 > visualWidth 374.22`（8 个相位里 7 个），
//    而同期 `bodySW` 是干净的 374——旧门只断言 bodySW，那一发的红是门**自己红出来的**（gate-red.txt
//    里 bodySW 也到了 382），不是靠人眼发现的。
// ② 判不了必须是红：NaN / 缺字段 / 空 samples / 扫描没生效，这些路径在旧门里会**空过**
//    （`typeof NaN === "number"`，`Math.max(...[]) === -Infinity`，两者与上界比都是 false）。
// ③ overscroll 的实测半截按**用户真能滚的那一轴**判（v3）：`overflow:hidden` 的盒有可滚的一截，
//    但 CSS Overflow 3 里它没有 UA 滚动机制，`overscroll-behavior` 写在它身上是 inert ⇒ 只点名不判红。
//    计算值 `auto|scroll` 的那一轴才必须钉——textarea 的 UA `overflow:auto` 不在任何作者规则里，
//    声明半截看不见它，所以这一半截不能废。
// ④ 计数必须能自证扫到了多少（v3）：交来的清单有 8 条上限、候选扫描可能整体退化成 0 个，
//    这两种「0」和「8」都要红，不能让门在没测的情况下说「0 个容器也全钉住」。
//
// v4（M3h，2026-10-17）换的是**定相来源**，判决这一半跟着改三处：
// ⑤ 页内不再用 `Element.getAnimations()`（Chrome 84+）——下限机 Chrome/78 实测它是 undefined，
//    于是这道门在**唯一一台需要它的手机上**结构性跑不了（U75/U82 只能「登记不判」）。
//    新来源：每条轨道各减同一个 Δ 秒的 `animation-delay`（progress = (t − start) − delay ⇒ 减 delay 加 progress）。
//    各条减**同一个** Δ 是关键：相对相位不变，整幅画面等于被转了 Δ，而不是旧负延迟写法那种各层各歪。
//    真机实测（24 相）：want 与 computed transform 反解出的 got 逐相**分毫不差**（maxAbsDiff 0）、
//    各反相层净倾角恒 0、复位后角度回到复位前（205.68°→205.68°）——所以 delay 步进当场就生效，不必等帧。
// ⑥ 保真由**逐相 want/got** 自证：判据要求 |got − want| ≤ 2°。这一条替掉了「只靠包围盒摆动猜定相生效」，
//    也让倾角那条红的话头能分清责任——want/got 过了而倾角过了 2°，坏的是**反相层自己的相对相位**
//   （各层被写成了同一个 delay），不是轨道没落到位。
// ⑦ schema 从 3 跳到 4：v3 读数没有 want/got、也没有 orbitAnimName，新判据拿它无从判 ⇒ 必须红在
//    「格式不是 v4」，不许被当成 v4 读。
import test from 'node:test'
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { mkdtemp, readFile, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { judgeOverflow, judgeOverscroll } from '../../../../scripts/m3/narrow_viewport_judge.mjs'

const execFileP = promisify(execFile)
const JUDGE = fileURLToPath(new URL('../../../../scripts/m3/narrow_viewport_judge.mjs', import.meta.url))
const PAGE = fileURLToPath(new URL('../../../../scripts/m3/narrow_viewport.sh', import.meta.url))

// 真机 CSS 视口（Huawei HBP-AL00，1260×2844，dpr 3.375）——取自归档读数，逐字。
const VW = 374.22222900390625
const VH = 843.25927734375

/// 一个相位的读数。默认值是**修好后**那份（gate-green.txt：374/374/843/843 八个相位全平）。
/// orbitRight 默认逐相位摆动，因为门的效力守卫要求「各相位真的测到不同的包围盒」——
/// 常数会让守卫红，所以干净读数也必须显式摆动它。
/// 视口逐相交（visualW/visualH）而不是全局交一次：一次同步扫描里 DOM 不动，但**装机的 WebView**
/// 会在相位之间改可视视口（归档里 innerHeight 843→846 就是这一类），拿第一相的上界去比后面各相
/// 是把「被撑大的那一相」当合法视口。判据取逐相的最小值当上界（最保守那一相）。
function sample(over = {}) {
  return {
    phase: '0/8', bodySW: 374, docSW: 374, bodySH: 843, docSH: 843,
    visualW: VW, visualH: VH, innerW: 374, innerH: 843,
    // uprightTiltMax **不给默认值**：在场节点却读不到倾角是「判不了」的一种，默认值会把它藏起来。
    // wantDeg/gotDeg 默认同为 0：那是「这一相命令它停在 0°、实测也停在 0°」——保真过了。
    // 逐相推进由 sweptClean() 给（常数在这里不红：包围盒摆动那条守卫会红）。
    orbitRight: 325, moverMaxRight: 325, tiltUnmeasured: 0, wantDeg: 0, gotDeg: 0,
    stretchableCount: 0, overflowers: [], stretchables: [], ...over,
  }
}

function sweep(samples, over = {}) {
  return {
    phases: samples.length, seek: 'delay', trackCount: 13,
    orbitFound: true, orbitAnimName: 'orbit-spin', periodMs: 150000,
    reducedMotion: false,
    // 在场盒子条数分两档交：`.dev-node` 是**场景内容**（圈里有人就有），`.node-upright` 是**反相层**。
    // 只交后者的话，反相层一改名 uprightCount 就变 0，倾角守卫自己解除武装还读起来像「圈里没人」。
    devNodeCount: 0, uprightCount: 0,
    candidateCount: 12, samples, ...over,
  }
}

/// orbitRight 在 325..378 之间摆动 8 档——修后真机上 `.orbit` 的包围盒确实出界（被 .scene 裁掉），
/// 但根上没有可滚溢出；这个摆动同时满足效力守卫。want/got 同步推进 45° 一档（=360/8）：
/// 摆动来自「命令角真的落到位」，不是页内自己猜的。
function sweptClean() {
  return Array.from({ length: 8 }, (_, i) =>
    sample({ phase: `${i}/8`, orbitRight: 325 + i * 7, moverMaxRight: 325 + i * 7,
             wantDeg: i * 45, gotDeg: i * 45 }))
}

function reading(sweepVal, cssVal) {
  return { schema: 4, sweep: sweepVal, css: cssVal }
}

function cleanCss(over = {}) {
  return {
    sheetCount: 1, ruleCount: 142, cssomBlocked: [],
    rootOverscrollX: 'none', rootOverscrollY: 'none',
    bodyOverscrollX: 'none', bodyOverscrollY: 'none',
    scrollers: [
      { sel: '.overlay', overflowY: 'auto', overscrollX: 'none', overscrollY: 'none' },
      { sel: '.share-files', overflowY: 'auto', overscrollX: 'none', overscrollY: 'none' },
      { sel: '.stream', overflowY: 'auto', overscrollX: 'none', overscrollY: 'none' },
    ],
    ...over,
  }
}

/// 一个「这一相量到可滚的一截」的盒子。默认两轴都是**用户真能滚**的计算值 auto；
/// hidden 那一档要显式传 overflowX/overflowY，见下面那条 inert 的测试。
function stretch(over = {}) {
  return { key: 'DIV.scene', overX: 3, overY: 0, overflowX: 'auto', overflowY: 'auto',
           overscrollX: 'none', overscrollY: 'none', ...over }
}

const failText = (res) => res.fails.join('\n')

// —— 判据一：根上没有可滚动溢出 ——

test('判据一：修后读数（两轴四值都 ≤ 可视）绿', () => {
  const r = reading(sweep(sweptClean()), cleanCss())
  const res = judgeOverflow(r)
  assert.deepEqual(res.fails, [], failText(res))
  assert.ok(res.passes.length > 0)
})

test('判据一：v2 读数（没有逐相视口、没有计数段）判不了，不许当 v4 读', () => {
  const r = reading(sweep(sweptClean()), cleanCss())
  r.schema = 2
  assert.equal(judgeOverflow(r).fails.length, 1)
})

test('判据一：归档红读数——bodySW 干净但 docSW 出界，必须红在横轴', () => {
  // gate-red.txt 的 samples 逐字：0..5/8 与 7/8 是 bodySW 374 / docSW 375 / docSH 846，6/8 是 382/382。
  const red = Array.from({ length: 8 }, (_, i) =>
    sample({
      phase: `${i}/8`,
      bodySW: i === 6 ? 382 : 374,
      docSW: i === 6 ? 382 : 375,
      docSH: 846, bodySH: 843, innerW: 375, innerH: 846,
      orbitRight: 325 + i * 7,
    }))
  const res = judgeOverflow(reading(sweep(red), cleanCss()))
  assert.equal(res.fails.length, 2, '要同时红在 docSW 与 docSH 两截')
  assert.match(failText(res), /docSW/)
  assert.match(failText(res), /bodySW/, '6/8 那一相 bodySW 382 也要点名')
})

test('判据一：只有 bodySH 出界（根竖向可滚）必须红——旧门没有这一轴', () => {
  const s = sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, bodySH: 850 }))
  const res = judgeOverflow(reading(sweep(s), cleanCss()))
  assert.equal(res.fails.length, 1)
  assert.match(failText(res), /bodySH/)
})

// —— 判据一：判不了必须红（旧门的空过路径）——

test('判据一：缺字段 / NaN / 非数 一律红，不许空过', () => {
  for (const key of ['bodySW', 'docSW', 'bodySH', 'docSH']) {
    const bad = sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, [key]: undefined }))
    const res = judgeOverflow(reading(sweep(bad), cleanCss()))
    assert.equal(res.fails.length, 1, `${key} 缺失要红：` + failText(res))
    assert.match(failText(res), new RegExp(key))

    const nan = sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, [key]: NaN }))
    const res2 = judgeOverflow(reading(sweep(nan), cleanCss()))
    assert.equal(res2.fails.length, 1, `${key}=NaN 要红（typeof NaN === "number" 是旧门的洞）`)
  }
})

test('判据一：逐相视口缺字段 / 非数 / 不是正数都要红', () => {
  for (const key of ['visualW', 'visualH']) {
    const bad = sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, [key]: undefined }))
    assert.match(failText(judgeOverflow(reading(sweep(bad), cleanCss()))), new RegExp(key))
    const zero = sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, [key]: 0 }))
    assert.match(failText(judgeOverflow(reading(sweep(zero), cleanCss()))), new RegExp(key))
  }
})

test('判据一：上界取逐相视口的最小值——被撑大的那一相不许当合法视口', () => {
  // 前 7 相可视 374.22、最后一相 WebView 缩页后可视 373.4，四值都还是 374。
  // 用第一相的上界比：374 <= 374.22+0.5 绿；用最小界：374 > 373.4+0.5 红。
  const s = sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, visualW: i === 7 ? 373.4 : VW }))
  const res = judgeOverflow(reading(sweep(s), cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /373\.4/, '红行要报出用的是哪一相的上界')
})

test('判据一：空 samples / 样本数与 phases 不符 / phases 太少 都红', () => {
  assert.match(failText(judgeOverflow(reading(sweep([]), cleanCss()))), /个样本/)
  const mismatch = sweep(sweptClean())
  mismatch.phases = 12
  assert.match(failText(judgeOverflow(reading(mismatch, cleanCss()))), /对不上/)
  const few = sweep(sweptClean().slice(0, 3))
  assert.match(failText(judgeOverflow(reading(few, cleanCss()))), /相位/)
})

test('判据一：Math.max(...[]) 那种 -Infinity 空过——扫到 0 个样本不能算绿', () => {
  const s = sweep(sweptClean())
  s.samples = []
  s.phases = 0
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.ok(res.fails.length >= 1, '空样本必须红')
})

// —— 判据一：扫描效力守卫（旧门把「同一活帧采 8 次」也当扫描）——

test('判据一：扫描没生效的六种形状各自要红', () => {
  const cases = [
    ['动效轨道数为 0（选择器改名后静默退化）', (s) => { s.trackCount = 0 }],
    ['找不到 .orbit', (s) => { s.orbitFound = false }],
    ['.orbit 上没有 CSS 动画名（规则没进 CSSOM / 改名）', (s) => { s.orbitAnimName = 'none' }],
    ['定相来源不是本门认的 delay 步进', (s) => { s.seek = 'none' }],
    ['周期读不出来', (s) => { s.periodMs = 0 }],
    ['周期与 Scene.vue 的 150s 差一个数量级', (s) => { s.periodMs = 1 }],
  ]
  for (const [label, mut] of cases) {
    const s = sweep(sweptClean())
    mut(s)
    const res = judgeOverflow(reading(s, cleanCss()))
    assert.equal(res.fails.length, 1, label + ' 要红：' + failText(res))
    assert.match(failText(res), /生效|扫不动/, label + ' 的红要说「扫描没生效」')
  }
})

test('判据一：旧的 spinnerCount 字段名不再被认（改名要红，不能读成轨道数够）', () => {
  const s = sweep(sweptClean())
  delete s.trackCount
  s.spinnerCount = 13
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /轨道/)
})

test('判据一：各相位 .orbit 包围盒不摆动 = 根本没跳到相位，红', () => {
  const s = sweep(sweptClean().map((x) => ({ ...x, orbitRight: 325 })))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1)
  assert.match(failText(res), /没有随相位变化/)
})

test('判据一：两相摆动但只差 0.2px（没真跳）也红', () => {
  const s = sweep(sweptClean().map((x, i) => ({ ...x, orbitRight: 325 + (i % 2) * 0.2 })))
  assert.match(failText(judgeOverflow(reading(s, cleanCss()))), /没有随相位变化/)
})

// —— 判据一（v4）：定相来源与逐相保真 ——
// 这一组的由来：这道门要在**下限机**上跑起来。Chrome/78 没有 Element.getAnimations（实测 typeof
// 是 "undefined"），旧来源在那台机上永远 seek="unreadable" ⇒ U75/U82 只能「登记不判」。
// 新来源是 animation-delay 步进；它的确切性不靠理论，靠逐相 want/got——want 是页内命令的角度，
// got 是从 computed transform 反解出来的**实测**角度（2026-10-17 真机 24 相：maxAbsDiff 0）。

test('判据一：v3 读数（没有 want/got、没有 orbitAnimName）不许当 v4 读', () => {
  const r = reading(sweep(sweptClean()), cleanCss())
  r.schema = 3
  const res = judgeOverflow(r)
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /v4/)
})

test('判据一：旧的 currentTime 定相来源不再被认——页内不许再依赖 Chrome 84+', () => {
  const s = sweep(sweptClean(), { seek: 'currentTime' })
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /seek/)
})

test('判据一：got 不跟 want（有一相差 30°）必须红——那一相量到的不是生产画面', () => {
  const s = sweep(sweptClean().map((x, i) => ({ ...x, gotDeg: x.wantDeg + (i === 5 ? 30 : 0) })))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /got/)
  assert.match(failText(res), /30/)
})

test('判据一：want/got 缺字段或非数是「判不了」，不许当成保真过了', () => {
  for (const key of ['wantDeg', 'gotDeg']) {
    const gone = sweptClean().map((x) => ({ ...x, [key]: undefined }))
    assert.match(failText(judgeOverflow(reading(sweep(gone), cleanCss()))), new RegExp(key), `${key} 缺失要红`)
    const nan = sweptClean().map((x) => ({ ...x, [key]: NaN }))
    assert.match(failText(judgeOverflow(reading(sweep(nan), cleanCss()))), new RegExp(key), `${key}=NaN 要红`)
  }
})

test('判据一：1.5° 的保真伪差不算红——delay 按 0.001s 步进本就有舍入，真实时间也在走', () => {
  const s = sweep(sweptClean().map((x) => ({ ...x, gotDeg: x.wantDeg + 1.5 })))
  assert.deepEqual(judgeOverflow(reading(s, cleanCss())).fails, [], failText(judgeOverflow(reading(s, cleanCss()))))
})

test('判据一：绿那行要交出逐相保真的最大偏差（PASS 得是证据，不是「我们用了 delay」的自称）', () => {
  const res = judgeOverflow(reading(sweep(sweptClean()), cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
  assert.match(res.passes[0], /保真/)
})

test('判据一：倾角红要怪反相层的相对相位，不怪轨道——want/got 已经证明轨道落在指令角上', () => {
  const s = sweep(sweptClean(), { devNodeCount: 3, uprightCount: 3 })
  s.samples = s.samples.map((x) => ({ ...x, uprightTiltMax: 12 }))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /反相/)
  assert.doesNotMatch(failText(res), /定相弄丢/, '旧话头把责任推给「定相丢了相位偏移」——v4 有 want/got 分账，别再这么报')
})

// —— 判据一：减弱动效是**另一条红**，不是「扫描没生效」——
// @media (prefers-reduced-motion: reduce) 里 `.orbit/.node-upright/.ring` 的 animation 是 none
//（glass.css:316-318）。这台机开了系统「减弱动效」时轨道数天然是 0：那不是选择器改名，
// 也不该报成改名。要么报出人话（去系统设置里关掉再跑），要么这扇门在这台机上永远产不出绿。

test('判据一：reducedMotion=true 要红在「这台机开了减弱动效」这一句上，不许混进「扫描没生效」', () => {
  const s = sweep(sweptClean(), { reducedMotion: true, trackCount: 0, seek: 'reducedMotion' })
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /减弱动效/)
  assert.doesNotMatch(failText(res), /改名/)
})

test('判据一：reducedMotion 段缺失或非布尔 = 页内没按 v4 交账，判不了', () => {
  for (const val of [undefined, 'yes', null]) {
    const s = sweep(sweptClean())
    s.reducedMotion = val
    assert.equal(judgeOverflow(reading(s, cleanCss())).fails.length, 1, `reducedMotion=${JSON.stringify(val)} 要红`)
  }
})

// —— 判据一：扫描不许把反相层歪掉（Scene.vue 那个每 key 缓存的负延迟是承重的）——
// 生产里 `.node-upright` 的负 animation-delay 抵消 `.orbit` 的漂移，节点标签恒正立。
// 旧写法给所有 upright 写**同一个** delay ⇒ 每个相位量到的都是一幅生产里从不存在的歪斜场景，
// 而歪过的 92×70 盒子包围盒更大 ⇒ 取到的 max 不是产品的 max。v4 的定相是「各条轨道各减同一个
// Δ 秒」——减的是**增量**不是**绝对值**，所以各自已有的相对相位原样保住；实测倾角交上来当守卫，
// 逐相 want/got 负责把「轨道落没落到指令角」与「反相层相对相位有没有丢」分成两条能各自红的话。

test('判据一：有在场节点且实测倾角小 → 绿', () => {
  const s = sweep(sweptClean(), { devNodeCount: 3, uprightCount: 3 })
  s.samples = s.samples.map((x) => ({ ...x, uprightTiltMax: 0.12 }))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
})

test('判据一：扫描把节点歪了要红（那一相量到的包围盒不属于生产）', () => {
  const s = sweep(sweptClean(), { devNodeCount: 3, uprightCount: 3 })
  s.samples = s.samples.map((x, i) => ({ ...x, uprightTiltMax: i === 6 ? 34.5 : 0.1 }))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1)
  assert.match(failText(res), /歪/)
  assert.match(failText(res), /34\.5/)
})

test('判据一：有在场 .dev-node 却量不到任何 .node-upright = 反相层改名，倾角守卫不能静默解除', () => {
  const s = sweep(sweptClean(), { devNodeCount: 4, uprightCount: 0 })
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /node-upright/)
})

test('判据一：devNodeCount 段缺失 = 页内没按 v4 交账，判不了', () => {
  const s = sweep(sweptClean())
  delete s.devNodeCount
  assert.equal(judgeOverflow(reading(s, cleanCss())).fails.length, 1)
})

test('判据一：报了在场节点却没交倾角读数 = 判不了，红', () => {
  const s = sweep(sweptClean(), { devNodeCount: 3, uprightCount: 3 })
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /倾角/)
})

test('判据一：一个节点都不在场（圈里没人）时不判倾角，也不许因此红', () => {
  const s = sweep(sweptClean(), { devNodeCount: 0, uprightCount: 0 })
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
})

test('判据一：uprightCount 这个字段本身缺失 = 页内没按 v4 交账，红', () => {
  const s = sweep(sweptClean(), { devNodeCount: 2 })
  delete s.uprightCount
  assert.equal(judgeOverflow(reading(s, cleanCss())).fails.length, 1)
})

test('判据一：倾角是 null（页内 NaN 序列化过来的）= 有层没量到盒子，红', () => {
  // 页内那条写法：`.node-upright` 底下没有可测盒子就记 NaN，JSON.stringify 把 NaN 落成 null。
  // 不许「一个盒子都没量到」被读成「倾角 0°，全绿」。
  const s = sweep(sweptClean(), { devNodeCount: 2, uprightCount: 2 })
  s.samples = s.samples.map((x) => ({ ...x, uprightTiltMax: null }))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /倾角/)
})

test('判据一：某几个盒子量不到倾角必须红，即使同相里其它盒子的读数都干净（NaN 会被后面的有限读数盖掉）', () => {
  // 页内取最大值那条 `if (!(d < max)) max = d` 挡不住 NaN 混进来**再被覆盖**：
  // 第一个盒子没子元素交 NaN、第二个盒子交 0.1，最大值就成 0.1，「量不到」这件事整个消失。
  // 所以「量不到」要按**条数**交（tiltUnmeasured），不按最大值交。
  const s = sweep(sweptClean(), { devNodeCount: 2, uprightCount: 2 })
  s.samples = s.samples.map((x) => ({ ...x, uprightTiltMax: 0.1, tiltUnmeasured: 1 }))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /量不到/)
})

test('判据一：tiltUnmeasured 非整数/负数 = 交账不可信，红', () => {
  const s = sweep(sweptClean(), { devNodeCount: 2, uprightCount: 2 })
  s.samples = s.samples.map((x) => ({ ...x, uprightTiltMax: 0.1, tiltUnmeasured: -1 }))
  assert.equal(judgeOverflow(reading(s, cleanCss())).fails.length, 1)
})

test('判据一：绿那行的 PASS 要把实测倾角与在场节点数一起交出来（归档那行得是证据不是自称）', () => {
  const s = sweep(sweptClean(), { devNodeCount: 3, uprightCount: 3 })
  s.samples = s.samples.map((x, i) => ({ ...x, uprightTiltMax: 0.03 + i * 0.01 }))
  const res = judgeOverflow(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
  assert.match(res.passes[0], /倾角/)
  assert.match(res.passes[0], /0\.1/, '要带上八相里最大的那个实测倾角')
  assert.match(res.passes[0], /3/, '要带上在场节点数')
})

// —— 判据二：overscroll 钉住 ——

test('判据二：v3 读数也判不了（这一半同样要看 schema）', () => {
  const r = reading(sweep(sweptClean()), cleanCss())
  r.schema = 3
  const res = judgeOverscroll(r)
  assert.equal(res.fails.length, 1)
  assert.match(failText(res), /v4|schema/)
})

test('判据二：PASS 行报的是**不同容器**的个数，不是相位×容器 的观察次数', () => {
  // 24 相 × 2 个盒子 = 48 条观察；读数行写 48 会把「钉住了 2 个盒」读成「钉住了 48 个盒」。
  const two = [
    stretch({ key: 'DIV.scene[3]', overX: 3 }),
    stretch({ key: 'SPAN.node-label[7]', overX: 210 }),
  ];
  const s = sweep(sweptClean().map((x, i) => sample({ ...x, phase: `${i}/8`, stretchables: two, stretchableCount: 2 })))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
  assert.match(res.passes[0], /容器 2 个/, res.passes[0])
  assert.doesNotMatch(res.passes[0], /容器 16 个/, '不许把 8 相 × 2 盒报成 16 个容器')
})

test('判据二：三条滚动容器 + 根计算值都钉住 → 绿', () => {
  const res = judgeOverscroll(reading(sweep(sweptClean()), cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
})

test('判据二：归档红读数——三条 (未写) 要逐条点名', () => {
  const css = cleanCss({
    rootOverscrollX: 'auto', rootOverscrollY: 'auto',
    bodyOverscrollX: 'auto', bodyOverscrollY: 'auto',
    scrollers: ['.overlay', '.share-files', '.stream'].map((sel) =>
      ({ sel, overflowY: 'auto', overscrollX: '(未写)', overscrollY: '(未写)' })),
  })
  const res = judgeOverscroll(reading(sweep(sweptClean()), css))
  for (const sel of ['.overlay', '.share-files', '.stream']) {
    assert.match(failText(res), new RegExp(sel.replace('.', '\\.')), sel + ' 要出现在红里')
  }
  assert.match(failText(res), /html/)
  assert.match(failText(res), /body/)
})

test('判据二：CSSOM 读不动是红，不是「空集合全绿」', () => {
  const a = judgeOverscroll(reading(sweep(sweptClean()), cleanCss({ cssomBlocked: ['inline'] })))
  assert.equal(a.fails.length, 1)
  assert.match(failText(a), /读不动/)
  const b = judgeOverscroll(reading(sweep(sweptClean()), cleanCss({ scrollers: [] })))
  assert.match(failText(b), /一条/)
  const c = judgeOverscroll(reading(sweep(sweptClean()), cleanCss({ ruleCount: 3 })))
  assert.match(failText(c), /读不动/)
})

test('判据二声明半截：只有用户真能滚的那一轴要钉，另一轴的 overscroll 是 inert 声明（与实测半截同口径）', () => {
  // 评审 Important ⑦ 给实测半截立的口径，声明半截今天还没跟上：
  // 一条只写 `overflow-y: auto` 的规则，x 轴上没有 UA 滚动机制，写在 x 上的 overscroll-behavior 不做事。
  // 要求作者为不存在的滚动机制买单，门就会把合法的 CSS 判红。
  const css = cleanCss({
    scrollers: [{ sel: '.stream', overflowX: 'visible', overflowY: 'auto', overscrollX: '(未写)', overscrollY: 'none' }],
  })
  const res = judgeOverscroll(reading(sweep(sweptClean()), css))
  assert.deepEqual(res.fails, [], failText(res))
})

test('判据二：两轴都能滚、只钉了一轴要红（旧门只比 shorthand，x 轴是洞）', () => {
  // 这条测试的标题指的是**两轴都真能滚**：以前写成「只给 overflowY、x 轴缺省」也能红，
  // 但那是声明半截的旧口径（任一轴可滚 ⇒ 两轴都得钉）。逐轴化之后那种形状是合法的 inert，
  // 所以把 x 轴补成 auto——洞在「x 可滚却钉了 auto」这一形上，判据必须抓到它。
  const css = cleanCss({
    scrollers: [{ sel: '.stream', overflowX: 'auto', overflowY: 'auto', overscrollX: 'auto', overscrollY: 'none' }],
  })
  const res = judgeOverscroll(reading(sweep(sweptClean()), css))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /x 轴没钉住/)
})

test('判据二：根只钉了 y、x 还 auto 要红', () => {
  const res = judgeOverscroll(reading(sweep(sweptClean()), cleanCss({ rootOverscrollX: 'auto' })))
  assert.equal(res.fails.length, 1)
  assert.match(failText(res), /html/)
})

// —— 判据二：实测半截的自证（计数）——

test('判据二：候选扫描 0 个盒子 = 实测半截根本没跑，不许读成「没容器要钉，绿」', () => {
  for (const val of [0, undefined, '12', -1]) {
    const s = sweep(sweptClean())
    s.candidateCount = val
    const res = judgeOverscroll(reading(s, cleanCss()))
    assert.equal(res.fails.length, 1, `candidateCount=${JSON.stringify(val)} 要红：` + failText(res))
    assert.match(failText(res), /候选/)
  }
})

test('判据二：清单被 8 条上限截断要红（第 9 个盒子没交上来，门不能拿前 8 个的绿当全体的绿）', () => {
  const eight = Array.from({ length: 8 }, (_, i) => stretch({ key: `DIV.box[${i}]` }))
  const s = sweep(sweptClean().map((x, i) => sample({
    ...x, phase: `${i}/8`, stretchables: eight, stretchableCount: 9,
  })))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /截断/)
})

test('判据二：stretchableCount 比清单短（页内自相矛盾）也要红', () => {
  const s = sweep(sweptClean().map((x, i) => sample({
    ...x, phase: `${i}/8`, stretchables: [stretch()], stretchableCount: 0,
  })))
  assert.match(failText(judgeOverscroll(reading(s, cleanCss()))), /截断|对不上/)
})

test('判据二：没溢出时 stretchableCount=0 与空清单一致 → 绿，PASS 行得报出「候选 12 个、量到可滚的一截 0 个」', () => {
  const s = sweep(sweptClean(), { candidateCount: 12 })
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
  assert.match(res.passes[0], /候选 12/, res.passes[0])
  assert.match(res.passes[0], /0/, '那个 0 必须是**量出来的** 0，且和候选数一起出现')
})

// —— 判据二：按「用户真能滚的那一轴」判 ——

test('判据二：计算值 auto 的轴有实测溢出却没钉住 → 红，即使 CSS 里根本没有这条规则', () => {
  // textarea 的形状：UA 默认 `overflow:auto`，不在任何作者规则里 ⇒ 声明半截（只枚举作者规则）看不见它，
  // 只有这一半截能接住。实测半截一旦改成「只看 hidden 之外的计算值」，这条就是那条洞。
  const s = sweep(sweptClean().map((x, i) => i === 6
    ? { ...x, stretchables: [stretch({ key: 'TEXTAREA.composer-input[5]', overY: 22, overflowX: 'visible', overflowY: 'auto',
                                        overscrollX: 'auto', overscrollY: 'auto' })], stretchableCount: 1 }
    : { ...x, stretchableCount: 0 }))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /textarea/i)
  assert.match(failText(res), /y=auto/)
})

test('判据二：竖向实测溢出同样要判（拉伸发生在滚动边界那一轴）', () => {
  const s = sweep(sweptClean().map((x, i) => i === 3
    ? { ...x, stretchables: [stretch({ key: 'TEXTAREA.composer-input[5]', overX: 0, overY: 22,
                                        overscrollX: 'auto', overscrollY: 'auto' })], stretchableCount: 1 }
    : { ...x, stretchableCount: 0 }))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1)
  assert.match(failText(res), /textarea/i)
})

test('判据二：同一个溢出但已钉住 → 绿', () => {
  const s = sweep(sweptClean().map((x, i) => i === 6
    ? { ...x, stretchables: [stretch({ overX: 4.4 })], stretchableCount: 1 }
    : { ...x, stretchableCount: 0 }))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
})

test('判据二：计算值 hidden 的那一轴有可滚的一截只是诊断，不判红——CSS Overflow 3 里它没有 UA 滚动机制', () => {
  // `.scene{overflow:hidden}`：scrollWidth>clientWidth 是真的，但用户滚不动它 ⇒ 回弹画不到这一轴上，
  // `overscroll-behavior` 写在它身上是 inert。旧版本在这里判红是**要求一条永远不生效的声明**。
  // 点名要留着（读门的人得知道溢出搬到了哪个盒），判决要撤。
  const s = sweep(sweptClean().map((x, i) => i === 6
    ? { ...x, stretchables: [stretch({ overX: 4.4, overflowX: 'hidden', overflowY: 'hidden',
                                        overscrollX: 'auto', overscrollY: 'auto' })], stretchableCount: 1 }
    : { ...x, stretchableCount: 0 }))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
  assert.match(res.passes[0], /hidden/, 'PASS 行要点名有多少个 hidden 盒带可滚的一截')
})

test('判据二：亚像素噪声（0.4px）不算溢出——不许把 float 抖动判成红', () => {
  const s = sweep(sweptClean().map((x, i) => i === 6
    ? { ...x, stretchables: [stretch({ overX: 0.4, overY: 0.3, overscrollX: 'auto', overscrollY: 'auto' })], stretchableCount: 1 }
    : { ...x, stretchableCount: 0 }))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.deepEqual(res.fails, [], failText(res))
})

test('判据二：读数缺字段要红，不许静默当「没溢出」', () => {
  const s = sweep(sweptClean().map((x) => ({
    ...x, stretchableCount: 1,
    stretchables: [{ key: 'DIV.scene[1]', overX: undefined, overY: 0, overflowX: 'auto', overflowY: 'auto',
                     overscrollX: 'auto', overscrollY: 'auto' }],
  })))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
})

test('判据二：计算值字段没交（页内还是 v2 的形状）要红，不许当「不是 auto 所以不用钉」', () => {
  const s = sweep(sweptClean().map((x, i) => ({
    ...x, stretchableCount: 1,
    stretchables: [{ key: 'DIV.scene[1]', overX: 3, overY: 0, overscrollX: 'auto', overscrollY: 'auto' }],
  })))
  const res = judgeOverscroll(reading(s, cleanCss()))
  assert.equal(res.fails.length, 1, failText(res))
  assert.match(failText(res), /overflow/)
})

// —— 页内 ↔ 判据的字段契约：改名要在这儿红，不要在真机上红成「判不了」——

test('页内交来的键必须覆盖判据读的每一个键', async () => {
  const pageSrc = await readFile(PAGE, 'utf8')
  const REQUIRED = [
    // sweep 段
    'phases', 'seek', 'trackCount', 'orbitFound', 'orbitAnimName', 'periodMs',
    'reducedMotion', 'devNodeCount', 'uprightCount', 'candidateCount', 'samples',
    // sample 段
    'phase', 'bodySW', 'docSW', 'bodySH', 'docSH', 'visualW', 'visualH',
    'innerW', 'innerH', 'orbitRight', 'moverMaxRight', 'uprightTiltMax', 'tiltUnmeasured',
    'wantDeg', 'gotDeg',
    'stretchableCount', 'stretchables', 'overflowers',
    // stretchable 段
    'key', 'overX', 'overY', 'overflowX', 'overflowY', 'overscrollX', 'overscrollY',
    // css 段
    'sheetCount', 'ruleCount', 'cssomBlocked', 'rootOverscrollX', 'rootOverscrollY',
    'bodyOverscrollX', 'bodyOverscrollY', 'scrollers',
  ]
  for (const k of REQUIRED) {
    assert.match(pageSrc, new RegExp(`\\b${k}\\s*[:,]`), `页内没交来 ${k}——判据会红成「缺字段」`)
  }
  assert.doesNotMatch(pageSrc, /spinnerCount/, '旧字段名 spinnerCount 要从页内清掉')
  assert.doesNotMatch(pageSrc, /getAnimations\(/, '页内不许再调用 Element.getAnimations()——Chrome 84+ 才有，'
    + '下限机（Chrome/78）实测是 undefined，那道门在那台机上永远 seek=unreadable；'
    + '解释性的注释提到这个名字可以，但真去调它不行')
  assert.match(pageSrc, /animationDelay/, '定相靠逐条轨道各减同一个 Δ 秒的 animation-delay，页内要真在写它')
})

// —— CLI 契约：出话时机本身是判据（Task 12 的回归教训）——

test('CLI：红只走 stderr，stdout 保持 0 字节；绿才打 stdout', async () => {
  const green = reading(sweep(sweptClean()), cleanCss())
  const red = reading(sweep(sweptClean().map((x, i) => ({ ...x, phase: `${i}/8`, docSW: 999 }))), cleanCss())
  const dir = await mkdtemp(join(tmpdir(), 'm3d-judge-'))
  await writeFile(join(dir, 'green.json'), JSON.stringify(green))
  await writeFile(join(dir, 'red.json'), JSON.stringify(red))

  const ok = await execFileP('node', [JUDGE, join(dir, 'green.json')])
  assert.match(ok.stdout, /PASS/, '绿要在 stdout 上给人话')
  assert.equal(ok.stderr.trim(), '')

  let threw = null
  try { await execFileP('node', [JUDGE, `${dir}/red.json`]) } catch (e) { threw = e }
  assert.ok(threw, '红必须非 0 退出')
  assert.equal(threw.code, 1)
  assert.equal(threw.stdout, '', '红一个字节都不许往 stdout 吐')
  assert.match(threw.stderr, /docSW/)
})
