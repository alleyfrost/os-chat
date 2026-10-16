// M3c：merged manifest 的三条判据抽成一份，debug 门与 release 门共用同一套。
// 用法：node scripts/m3/manifest_checks.mjs <merged AndroidManifest.xml>
// 口径沿用 M3b 那两条教训：只按**元素整体**匹配（[^>] 能吃换行），不假设属性顺序、
// 不假设 `.KeepAliveService` 的相对形式（合并器可能补全成全限定名）。
// .mjs 后缀 = 不依赖任何 package.json 就是 ESM（scripts/ 下没有 package.json，crates/app/ui 那份不归它管）。
//
// 出话时机是本脚本的判据之一：**三条判据全过才一次性打 stdout**，失败只走 stderr、stdout 保持 0 字节。
// 原因（Task 12 评审实测的回归）：门里那道 `CHK=$(node … || true)` 形状以前能成立，靠的是旧的
// 内联 `node -e` 失败时一个字节都不往 stdout 吐；一旦脚本边判边打，删掉 <service> 那发红会带着
// 前半截读数出去，`test -n "$CHK"` 就把红读成绿、门照 PASS。门现在改成吃 exit code，但这条纪律留着——
// 第二个调用方（release 门）拿到的还是「stdout 非空 ⇔ 三条全绿」这个不变量。
import fs from 'node:fs';

const file = process.argv[2];
if (!file) { console.error('用法：node scripts/m3/manifest_checks.mjs <merged manifest 路径>'); process.exit(2); }
const xml = fs.readFileSync(file, 'utf8');
const fail = (msg) => { console.error(msg); process.exit(1); };
const readings = [];

// ① 权限集。REQUIRED 逐条点名——「白名单只拦多、不拦少」是 M3b F-1 踩过的假绿（删掉 INTERNET 门照绿）。
const REQUIRED = [
  'android.permission.INTERNET',
  'android.permission.FOREGROUND_SERVICE',
  'android.permission.FOREGROUND_SERVICE_REMOTE_MESSAGING',
  'android.permission.POST_NOTIFICATIONS',
];
// 合并器从 androidx.core 带进来的这一格不是我们申请的：白名单认它一条，其余多出来的一律红。
const ALLOWED = [...REQUIRED, 'com.oschat.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'];
const permTags = xml.match(/<uses-permission\b[^>]*>/g) || [];
const perms = [...new Set(
  permTags.map(t => (t.match(/android:name="([^"]+)"/) || [])[1]).filter(Boolean)
)].sort();
for (const p of REQUIRED) {
  if (!perms.includes(p)) fail(`merged manifest 里没有 ${p}——网络面/前台服务/通知起不来（spec §5 那四条申请少了这一条）`);
}
const extra = perms.filter(p => !ALLOWED.includes(p));
if (extra.length) fail(`多出未申请过的权限（spec §4 红线）：${extra.join(', ')}`);
readings.push(`uses-permission 申请集（${perms.length} 条）：\n${perms.join('\n')}`);

// ② <service>：§7.3(e) 那一格。以前只断「同时含那三项的恰好一条」，
// 于是「只带两项、或三项都不带的第二条」落不进 hit，门照绿——补的就是 tags.length 这一句。
// 总量读数在**绿**的那侧也要打：spec §7 的 U67 写的是「门的输出里有 tags.length 断言」，
// 只把总量塞进失败话里，绿的那发就没有可抄的读数，那一格等于没验收。
// 诚实登记一处脆：这一句假定整个合并产物只有一个 <service>。今天成立（merged 实测 1 条），
// 将来某个依赖若合进来第二条 service，这一发会假红——那时改成点名白名单，不许把这一句删掉。
const svcTags = xml.match(/<service\b[^>]*>/g) || [];
const svcHit = svcTags.filter(t => t.includes('KeepAliveService')
  && t.includes('android:exported="false"')
  && t.includes('android:foregroundServiceType="remoteMessaging"'));
if (svcHit.length !== 1) {
  fail(`KeepAliveService 的声明应为恰好一条（含 exported=false + remoteMessaging），实际命中 ${svcHit.length} 条 / <service> 元素共 ${svcTags.length} 条`);
}
if (svcTags.length !== 1) {
  fail(`<service> 元素应恰好一条，实际 ${svcTags.length} 条——多出来那条没被断言就等于没管（§7.3(e)）`);
}
readings.push(`service 声明 = ${svcHit[0].replace(/\s+/g, ' ')}`);
readings.push(`<service> 元素总量断言：共 ${svcTags.length} 条（应为 1）`);

// ③ 分享的 <intent-filter>（spec §5 末）：**新增的面必须有断言**——以前的门对分享声明一条都不数，删掉 filter 也不会红。
// 判据按内容匹配、不按位置/类名：合并器会重排，而 MAIN/LAUNCHER 那条 filter 与这一条在同一个 activity 下。
// SEND 要带尾引号：`android.intent.action.SEND` 是 SEND_MULTIPLE 的前缀，不带引号的那句恒真、等于没判。
// 总量（filters.length）**不判**：合并器会从依赖里带进额外 filter（实测 merged 里 6 条 vs 源码 2 条），
// 判总量会假红；这一格要保的是「分享那条恰好一条」，所以只把总量作为读数打出来供 U67 抄。
const filters = xml.match(/<intent-filter\b[^>]*>[\s\S]*?<\/intent-filter>/g) || [];
const share = filters.filter(f => f.includes('android.intent.action.SEND"')
  && f.includes('android.intent.action.SEND_MULTIPLE"')
  && f.includes('android:mimeType="*/*"'));
if (share.length !== 1) {
  fail(`分享的 <intent-filter> 应为恰好一条（SEND + SEND_MULTIPLE + */*），实际命中 ${share.length} 条 / intent-filter 共 ${filters.length} 条`);
}
readings.push(`share filter = ${share[0].replace(/\s+/g, ' ')}`);
readings.push(`intent-filter 总量读数：共 ${filters.length} 条（不判，见 §7.3(e) 的合并器注）`);

console.log(readings.join('\n'));
