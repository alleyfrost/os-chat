// 与 Rust dto 的 camelCase 出界形态逐字对齐。少一个键、多一个键都算实现方写错了测试。
export const CIRCLE = (extra = {}) => ({
  joined: true,
  ready: true,
  networkName: 'oschat-7f3a',
  displayName: '阿桃',
  hostname: 'dev-1',
  virtualIpv4: '10.126.10.1',
  platform: 'macos',
  saveMode: 'dialog',
  currentCode: 'ABCDEF',
  recovered: false,
  errorCopy: null,
  // F-4：CircleDto.lan_error 的 camelCase 出界形态（Rust 侧 lanError 字段逐字对齐）。
  lanError: null,
  ...extra,
})

export const PEER = (hostname, extra = {}) => ({
  hostname,
  displayName: hostname,
  online: true,
  rttMs: 9,
  unread: 0,
  ...extra,
})

export const IN = (id, fromHostname, receivedAt, extra = {}) => ({
  id,
  kind: 'text',
  fromHostname,
  fromDisplay: fromHostname,
  size: 12,
  receivedAt,
  read: false,
  text: '晚上八点',
  fileName: null,
  hasBlob: false,
  raw: null,
  ...extra,
})

export const OUT = (id, target, extra = {}) => ({
  id,
  target,
  kind: 'file',
  text: null,
  fileName: 'report.pdf',
  totalSize: 100,
  state: 'queued',
  errorToken: null,
  errorCopy: null,
  attempts: 0,
  sentAt: null,
  raw: null,
  ...extra,
})

// OutEventDto：注意没有 totalSize（裁决 J 的那半分界的另一面）。
export const EV = (id, target, extra = {}) => ({
  id,
  target,
  state: 'sending',
  errorToken: null,
  errorCopy: null,
  attempts: 1,
  sent: 40,
  // F-2：Rust 侧只有 delivered 事件带非 null 的 sentAt，其余恒为 null（dto.rs）。
  sentAt: null,
  ...extra,
})

// —— M5 局域网面（LanPeerDto / PendingDto / InviteDto，dto.rs 的 camelCase 出界形态）

export const LANPEER = (hostname, extra = {}) => ({
  hostname,
  displayName: hostname,
  ip: '192.168.1.42',
  online: true,
  friend: false,
  unread: 0,
  // M5d：LanPeerDto.circle_host 的出界形态（dto.rs 逐字对齐）。null = 对面未入圈或版本旧 → 不并。
  circleHost: null,
  ...extra,
})

export const PENDING = (id, host, extra = {}) => ({
  id,
  host,
  disp: host,
  kind: 'text',
  name: null,
  size: 12,
  ...extra,
})

// 6 位匹配码只进弹窗文案这唯一一条路（spec §5.4）——fixture 也只在这里出现它。
export const INVITE = (extra = {}) => ({
  host: 'lan-b',
  disp: 'lan-b',
  networkName: 'oschat-7f3a',
  code: 'ABCDEF',
  ...extra,
})
