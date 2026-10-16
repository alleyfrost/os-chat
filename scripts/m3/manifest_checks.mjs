// M3c：merged manifest 的三条判据抽成一份，debug 门与 release 门共用同一套。
// 用法：node scripts/m3/manifest_checks.mjs <merged AndroidManifest.xml>
// 口径沿用 M3b 那两条教训：只按**元素整体**匹配（[^>] 能吃换行），不假设属性顺序、
// 不假设 `.KeepAliveService` 的相对形式（合并器可能补全成全限定名）。
// .mjs 后缀 = 不依赖任何 package.json 就是 ESM（scripts/ 下没有 package.json，crates/app/ui 那份不归它管）。
import fs from 'node:fs';

const file = process.argv[2];
if (!file) { console.error('用法：node scripts/m3/manifest_checks.mjs <merged manifest 路径>'); process.exit(2); }
const xml = fs.readFileSync(file, 'utf8');
const fail = (msg) => { console.error(msg); process.exit(1); };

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
console.log(`uses-permission 申请集（${perms.length} 条）：\n${perms.join('\n')}`);

// ② <service>：§7.3(e) 那一格。今天只断「同时含那三项的恰好一条」，
// 于是「只带两项、或三项都不带的第二条」落不进 hit，门照绿——补的就是 tags.length 这一句。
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
console.log(`service 声明 = ${svcHit[0].replace(/\s+/g, ' ')}`);

// ③ 分享的 <intent-filter>（spec §5 末）：**新增的面必须有断言**——今天这道门对分享声明一条都不数，删掉 filter 也不会红。
// 判据按内容匹配、不按位置/类名：合并器会重排，而 MAIN/LAUNCHER 那条 filter 与这一条在同一个 activity 下。
// SEND 要带尾引号：`android.intent.action.SEND` 是 SEND_MULTIPLE 的前缀，不带引号的那句恒真、等于没判。
const filters = xml.match(/<intent-filter\b[^>]*>[\s\S]*?<\/intent-filter>/g) || [];
const share = filters.filter(f => f.includes('android.intent.action.SEND"')
  && f.includes('android.intent.action.SEND_MULTIPLE"')
  && f.includes('android:mimeType="*/*"'));
if (share.length !== 1) {
  fail(`分享的 <intent-filter> 应为恰好一条（SEND + SEND_MULTIPLE + */*），实际命中 ${share.length} 条 / intent-filter 共 ${filters.length} 条`);
}
console.log(`share filter = ${share[0].replace(/\s+/g, ' ')}`);
