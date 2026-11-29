# oschat 开发文档

本文是仓库的完整开发事实源：架构、协议、数据模型、构建门禁、部署方式、历史决策与已知坑。
设计文档（spec）与实施计划在 `docs/superpowers/`，本文负责把它们与**当前代码**对齐。

- 产品版本：`0.2.0`（`Cargo.toml` 的 `workspace.package.version` 是唯一来源）
- 本文最后校准：2026-11-28，对应当前 `main`（deviceUid 贯穿两平面 + 改名直连）

> 阅读顺序建议：先读 §1–§3 建立整体图，再按你要改的面（Rust / 前端 / Android / macOS / 部署）跳到对应章节。

---

## 1. 项目是什么

oschat 是一个**去中心化的跨设备消息与文件传输工具**：

- 设备通过 **6 位匹配码 / 二维码**加入同一个「圈子」，圈子身份由中心服务 `intro-svc` 完成分配。**intro-svc 只做发现**：发设备凭证、分配虚拟 IP、维护名单；消息与文件不经过它。
- 数据面有两条路：
  1. **局域网直连**：同一广播域内 UDP 发现（7444）+ TCP 直连（7445），不依赖公网。
  2. **跨网虚拟局域网**：基于 EasyTier 的 overlay，设备在虚拟网段 `10.77.0.0/24` 上互拨，必要时经自建 hub 中转。
- 客户端**不建 TUN**（`no_tun = true`）：应用自带虚拟网卡不可行时，走「应用内拨号 + 虚拟 IP 路由」而不是改系统路由表。这是「免 TUN / 零配置」方案的前提。
- 载体：macOS 桌面应用（菜单栏常驻）+ Android APK + 命令行 `osctl`（同一套库，用于联调和验收）。

---

## 2. 术语

| 术语 | 含义 |
|---|---|
| 圈子（circle） | 一次创建产生的网络，用 `network_name`（`oschat-<8hex>`）标识 |
| 匹配码 | 6 位 ASCII 数字，默认 24h 有效；入圈凭证，一次性 |
| hostname（圈子面） | 服务端分配的 `dev-N`，圈内唯一 |
| LAN 主机名 | `lan-<hex>`，**每安装唯一**，入圈/改名都不变 |
| deviceUid | 硬件派生设备码，`uid-<32hex>`；跨平面、跨改名的稳定身份 |
| 控制面 | 虚 IP 上的 TCP 7442，控制帧（Hello/Ping/…） |
| 分享面 | 虚 IP 上的 TCP 7443，文本/文件帧 |
| LAN 面 | UDP 7444 发现 + TCP 7445 直连 |
| 平面合并 | 同一台设备在「圈子面」与「LAN 面」只画一个节点 |

---

## 3. 总体架构

```
                    ┌─────────────────────────────┐
                    │        intro-svc (VPS)      │
                    │  create/redeem/roster/...   │
                    │  SQLite: circles + devices  │
                    └──────────────▲──────────────┘
                                   │ HTTPS /intro/
        ┌──────────────────────────┼──────────────────────────┐
        │                          │                          │
   ┌────┴─────┐              ┌─────┴────┐               ┌─────┴────┐
   │  Mac     │              │ Android  │               │  osctl   │
   │ Tauri    │              │ Tauri    │               │  CLI     │
   └────┬─────┘              └────┬─────┘               └────┬─────┘
        │  EasyTier overlay (10.77.x.x, no_tun)              │
        └───────────────┬───────────────────┬───────────────┘
                        │                   │
                 ┌──────▼─────┐      ┌──────▼──────┐
                 │ 自建 hub    │      │ 同 LAN 直连 │
                 │ tcp 11010   │      │ UDP 7444    │
                 │ wss 443     │      │ TCP 7445    │
                 └────────────┘      └─────────────┘
```

要点：

- **发现与数据分离**：intro-svc 不在任何消息路径上；它挂了不影响已建立的数据面（但新入圈/名单刷新会失败）。
- **双出口**：客户端 bootstrap 同时给 `tcp://hub:11010` 与 `wss://domain/easytier/`。tcp 快，但本机 VPN/代理（Karing 类）可能吞非 443 流量，wss 走 443 必达。
- **中继是被动能力**：hub 只做 listener（无身份、无 TUN），设备之间优先打洞直连。
- **LAN 优先**：同一广播域内可以完全不联网、不走 hub 地互传。

---

## 4. 技术栈与版本钉

| 层 | 选型 | 备注 |
|---|---|---|
| 语言 | Rust（edition 2021/2024 按 crate） | 6 个 workspace crate |
| 桌面/移动壳 | Tauri 2 | `custom-protocol` 是发布形态前提 |
| 前端 | Vue 3 + Vite | 纯函数状态层用 `node --test`，无框架测试依赖 |
| 服务端 | axum 0.8 + sqlx 0.8 (SQLite) | `intro-svc` |
| overlay | EasyTier **v2.7.0**（git tag） | 6 处书写点由 `crates/osnet/tests/dep_pin.rs` 钉住 |
| Android | minSdk 24 / compileSdk 37 / targetSdk 37 | Kotlin 插件 + CameraX + ZXing |
| 数据库 | SQLite（WAL、busy_timeout） | 设备侧 `data.sqlite`；服务端 `intro.sqlite` |

**Cargo.lock 是源文件，不是产物**：tauri 的 Linux 依赖树会把 `glib-macros` 拉进来，而部分 `proc-macro-crate` 版本硬 pin `toml_datetime`，会与 easytier 的 `rust-i18n/toml` 冲突。删 lock 重解析或裸 `cargo update` 会选出一组编不过的宏依赖。升级只准 `cargo update -p <单个>` 并跑全测试。

---

## 5. 仓库结构

```
crates/
  osshare-proto/   线上协议：控制帧 KnownMsg、分享帧 ShareMsg/ShareToken/编解码
  osshare/         设备侧核心库：config/store/outbox/server/client/plane/onboard/error
  osnet/           EasyTier 封装：配置生成、实例生命周期、roster、控制面 ControlEngine、Transport
  intro-svc/       中心服务：HTTP API + SQLite + 匹配码 + 虚 IP 分配
  osctl/           命令行：create/join/code/serve/send/inbox/peers/ping
  app/             Tauri 应用（桌面 + Android）+ Vue 前端（crates/app/ui）
probe/             M0 数据面探针（workspace 排除，历史证据）
scripts/           构建门与验收脚本（m0/m1/m2/m3/m4/m5）
docs/superpowers/  spec、plan、验收清单与部署文档
```

`crates/app` 内部分层：

```
src/lib.rs        启动入口、日志出口（桌面 stderr / Android logcat）、窗口与插件装配
src/supervisor.rs launch/bootstrap/三条事件泵/重试与收尾（最重要的编排文件）
src/state.rs      AppState：Arc<Inner>，Hub/SharePlane/LanService 槽位与启动闸
src/commands.rs   37 条 #[tauri::command] IPC
src/device.rs     deviceUid 派生与持久化
src/platform.rs   平台面（Android 插件调用 / 桌面通知/自启/托盘）
src/lan/          LAN 面：proto / discovery / direct / friends / mod
ui/src/           Vue 组件 + state.js（纯函数）/ store.js（IPC 编排）/ ipc.js
```

---

## 6. 运行时生命周期

### 6.1 启动顺序（`supervisor::launch`）

1. 解析数据目录（`OSCHAT_DATA_DIR` 或系统配置目录 `/oschat`），拿不到直接退出。
2. `device::resolve_uid` 解析本机 deviceUid 并写入 `AppState`。
3. `Store::open` 打开 `data.sqlite`；损坏则重命名重建并发 `store:recovered`。
4. `LanService::start`：UDP/TCP 绑定、发现环、好友表。**失败只降级 LAN**（`circle_status.lanError` 出人话），圈子照装。
5. 若盘上有配置，把 `display_name` / 圈子 hostname 注入 LAN 面（冷启动即可被合并）。
6. `bootstrap`：读配置 → `start_osnet` → `SharePlane::attach` → 装 `Hub` + 起三条泵。
   任一步失败都会把上一步收干净，避免半装配留下活的 EasyTier 实例。
7. 发 `circle:changed`（无论成功失败），刷新前端状态。

### 6.2 常驻组件

| 组件 | 职责 | 关键约束 |
|---|---|---|
| `Osnet` | EasyTier 实例 + `ControlEngine` + `RosterSync` | **只有 Hub 持有**；泵只拿 `Arc<Store/Outbox>`，否则 `stop()` 的 `Arc::try_unwrap` 失败 |
| `SharePlane` | 分享面 server + outbox 冲刷 + 清理 | 收尾固定次序 **outbox → server → prune** |
| `LanService` | UDP 发现 / TCP 直连 / 好友与邀请 | 无周期广播：帧只在 scan、回 pong、未知来源回探时出现 |
| 三条泵 | Peer 事件、Inbox、Outbox 状态 → Tauri 事件 | 事件名见 §6.3 |

### 6.3 前端事件（`supervisor.rs` 常量）

| 事件 | 触发 |
|---|---|
| `peers:changed` | 名单/链路/改名（Identity 帧或 roster 提示）变化 |
| `inbox:new` | 新收件（两平面） |
| `outbox:state` | 出站状态迁移 |
| `store:recovered` | 本机库损坏后重建 |
| `circle:changed` | 装配状态/错误变化 |
| `circle:kicked` | 被移出圈子（401 权威信号） |
| `lan:device` / `lan:pending` / `lan:invite` | LAN 面变化/待确认/邀请 |
| `share:arrived` | 系统分享面板带入内容 |

### 6.4 收尾

`AppState` 置 `shutting_down` 后，`bootstrap` 永久拒入；按 plane/outbox → osnet → LAN 的顺序停止并 join 泵。Android 退到后台不等于收尾；BACK 键被 `moveTaskToBack` 接管（见 §14）。

---

## 7. 本地持久化

### 7.1 数据目录

- 路径：`$OSCHAT_DATA_DIR`，否则 `dirs::config_dir()/oschat`
- 目录权限 0700；配置文件出生即 0600
- app 与 osctl 共用同一份凭证（同一台机器任一端都能认出圈子）

### 7.2 `oschat.toml`（`osshare::config::SavedConfig`）

| 字段 | 说明 |
|---|---|
| `network_name` / `secret` | 圈子标识与网络密钥 |
| `hostname` / `virtual_ipv4` | 圈子面身份（`dev-N` / `10.77.0.x`） |
| `display_name` / `platform` | 用户设备名与平台 |
| `device_token` | 服务端 Bearer 凭证 |
| `intro_url` | 本机使用的 intro 地址 |
| `bootstrap_peers` | hub 出口列表（tcp/wss） |
| `current_code` | 本机持有的匹配码（joiner 为 `None`） |
| `revoked` | 服务端已撤销（401）；**标记不删文件**，便于事故恢复 |

保存流程：写 `oschat.toml.tmp`（0600）→ `fsync` 文件 → `rename` → 尽力 `fsync` 目录。rename 之后不再报「保存失败」，因为服务端副作用（建圈/烧码）已经发生。

### 7.3 `data.sqlite`（`osshare::store`）

```sql
CREATE TABLE inbox (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, from_hostname TEXT NOT NULL,
  from_display TEXT NOT NULL, meta_json TEXT NOT NULL, blob_path TEXT,
  size INTEGER NOT NULL DEFAULT 0, received_at INTEGER NOT NULL,
  read INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE outbox (
  id TEXT NOT NULL, target_hostname TEXT NOT NULL, kind TEXT NOT NULL,
  meta_json TEXT NOT NULL, blob_path TEXT, total_size INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL, error_token TEXT, attempts INTEGER NOT NULL DEFAULT 0,
  next_retry_at INTEGER NOT NULL DEFAULT 0, sent_at INTEGER,
  PRIMARY KEY (id, target_hostname)
);
CREATE INDEX idx_outbox_due ON outbox(state, next_retry_at);
CREATE INDEX idx_inbox_from ON inbox(from_hostname, received_at DESC);
```

- `outbox.state`：`queued` → `sending` → `delivered` / `failed`
- 附件落在 `blobs/<uuid>/<file>`；暂存在 `tmp/`；每小时清理孤儿与过期行
- 只允许一个 `Arc<Store>`（`SharePlane::attach_with_store` 是注入缝，宿主先开、plane 只收）

服务端 `intro.sqlite`（`intro-svc/src/schema.sql`）：

```sql
circles(network_name PK, secret, code UNIQUE, code_state, code_expires_at,
        roster_version, created_at)
devices(network_name, hostname, display_name, platform, virtual_ipv4,
        device_token UNIQUE, joined_at, last_seen_at, device_uid,
        PRIMARY KEY(network_name, hostname))
```

> 服务端库里是**明文圈子 secret**——备份按私钥级对待。

---

## 8. 协议

### 8.1 控制面（虚 IP TCP 7442，`osshare-proto`）

帧格式：`[u32 BE JSON 长度][JSON]`，单帧上限 64 KiB。

```rust
enum KnownMsg {
    Hello { proto: u8, hostname: String, display_name: String },
    Ping { seq: u64, ts_millis: u64 },
    Pong { seq: u64 },
    RosterHint,
    Identity { display_name: String },   // 改名直连通知
    Bye { reason: String },
}
```

- 未知 `type` 解成 `Msg::Unknown(Value)`，**不崩不丢**（前向兼容）。
- 读环只把**干净 EOF（一字节未读到）**当正常关闭；半截头/半截体是 `UnexpectedEof`。
- 改名：本机 `announce_display()` 向所有在线 peer 发 `Identity`；对端收到即刷新缓存并推 `PeerEvent::Renamed`。
- 名字优先级：**对端自报名** > roster 显示名 > hostname。这样改名无需重启、无需等名单轮询。
- 心跳/重连由 `ControlEngine` 管理；`PeerState` 给前端 RTT 与在线态。

### 8.2 分享面（虚 IP TCP 7443，`osshare-proto`）

帧格式：`[u32 BE payload 长度][tag][payload]`，payload ≤ 64 KiB：

- `TAG_JSON = 0x0B`：UTF-8 JSON
- `TAG_BIN = 0x0D`：文件字节块

**tag 必须在读 body 之前判定**：遇到未知 tag 立刻拒绝，否则老旧对端（`[u32][JSON]` 无 tag）会让读端少 1 字节而吊死，把终态 `proto-mismatch` 退化成无限重拨。

消息：

| `type` | 作用 |
|---|---|
| `hello` | 协议版本与显示名 |
| `share_meta` | `id` + `item`（text/file）+ `total_size` + 可选 `sha256` + `created_at` |
| `resume_for` / `resume` | 断点续传（偏移） |
| `ack` | `ok` / `already_had` / 可选 `error: ShareToken` |
| `end` / `bye` | 结束与退出 |

线上错误 token（`ShareToken`，kebab-case，唯一的词表定义点）：
`no-overlay-route`、`write-timeout`、`idle-timeout`、`busy`、`checksum`、`proto-mismatch`、`storage-corrupt`、`storage-io`、`send-closed`、`unknown-peer`。
UI 文案只在 `osshare::error::user_copy` 一处映射；未知 token 不原样透给用户。

语义：

- **outbox 是唯一拨号者**；没有常驻 `serve` 时只入队不派发。
- 收件按 `id` 幂等去重；`already_had` 表示对端已有。
- 文件先发 `share_meta`（含声明摘要），再发 BIN 块；接收侧必须校验。
- 失败分类决定下一步：路由未就绪（等待恢复冲刷）、写超时（重试）、校验失败（重发）、存储失败（修磁盘/权限）、对端忙（退避）。

### 8.3 LAN 面（UDP 7444 / TCP 7445）

UDP 是裸 JSON 数据报（一包一帧）；TCP 是 `[u16 BE 长度][JSON]`。坏帧：UDP 丢弃并 debug 留痕；TCP 直接终止连接。

```rust
enum LanFrame {
    Ping { v, host, disp, chost?, uid? },
    Pong { v, host, disp, ip, tcp, chost?, uid? },
    Bye  { v, host },
    Hello{ v, host, disp },
    Msg  { v, id, kind, body?, name?, size, sha256? },
    Ack  { v, id, ok, why? },
    Invite { v, host, disp, network_name, code },
}
```

- **对称发现、零轮询**：广播 ping → 老设备回 pong，并对「不认识的新来源」补一发单播 ping；先查后插保证不成环。
- **离线判定的唯一时钟是扫描轮**；监听环只置 online，`scan()` 收口时才把本轮未应答者置 offline。
- `chost`（圈子面 hostname）与 `uid`（deviceUid）让前端跨平面合并；`None` 表示未入圈/旧版本，前端**不合并**（并错的代价比不并大）。
- `Msg.sha256` 是**发送侧声明**；接收侧把收到的字节增量哈希与它比对，不一致回 `Ack{ok:false, why:corrupt}`。
- `AckWhy` 三档：`corrupt`（重发可能成）、`storage`（先腾空间/权限）、`interrupted`（连接断了）。用户主动拒绝与确认超时不拆档（隐私）。
- 好友/互联：LAN 发现后需显式建立「互联」关系才能直连发送；`Invite` 可携带圈子名+匹配码让对方入圈。
- 端口可用 `OSCHAT_LAN_UDP_PORT` / `OSCHAT_LAN_TCP_PORT` 覆盖（测试/双实例）。

### 8.4 intro-svc HTTP（axum）

| 方法 | 路径 | 鉴权 | 作用 |
|---|---|---|---|
| POST | `/v1/circles` | 无 | 建圈；返回首张码 + 设备凭证 + 虚 IP + bootstrap_peers |
| POST | `/v1/circles/{code}/redeem` | 无 | 兑换入圈；返回圈子 secret、设备凭证、虚 IP |
| POST | `/v1/circles/{code}/refresh` | Bearer | 重签发匹配码（新 24h） |
| DELETE | `/v1/circles/{code}` | Bearer | 吊销匹配码 |
| GET | `/v1/circles/{network_name}/roster?since=N` | Bearer | 名单；`since == version` 时回空数组（304 式） |
| POST | `/v1/devices/me/seen` | Bearer | 心跳，回当前 roster version |
| PATCH | `/v1/devices/me` | Bearer | 改 display_name，bump roster_version |
| DELETE | `/v1/devices/me` | Bearer | 退圈；owner 退圈整圈删除 |
| DELETE | `/v1/circles/{network_name}/devices/{hostname}` | Bearer | 把另一台移出圈子（圈内对等） |

- 错误体固定 `{"error": "<code>"}`；客户端 `friendly_error(status, key)` 映射成中文，绝不回显上游细节。
- 匹配码：6 位数字，TTL 24h（86400s）；形态先于请求在客户端校验。
- 虚 IP 池：`10.77.0.2–10.77.0.254`（253 槽）；服务端存裸 IP，客户端按需补 `/24`。
- 401 = 服务端不再认这枚 token（被踢/整圈解散）。设备侧把它当**权威撤销信号**（`revoked_watch`），不靠名单里自己消失。
- 客户端超时 15s、禁 3xx；`OSCHAT_INTRO_URL` 可覆盖默认地址（测试注入点）。

### 8.5 设备身份与合并

**deviceUid 派生**（`app/src/device.rs`）：

1. 数据目录下 `device_uid` 文件（缓存）优先；
2. 否则平台稳定码：macOS `IOPlatformUUID`（ioreg）、Linux `machine-id`、Android `Settings.Secure.ANDROID_ID`（经 Tauri mobile plugin）；
3. 都拿不到 → 随机 UUID 兜底。

落盘值 = `uid-` + SHA-256(平台值) 的前 32 hex；形态固定 36 字符。文件只是缓存：平台值稳定时删文件重算仍然相同。

**跨平面合并规则**（`ui/src/state.js`，`test/merge-uid.test.js` 四条判据）：

- 有 `deviceUid`：以 uid 为主键合并；
- 无 uid：仅当 LAN 的 `chost` 命中 roster 时才合并；
- **不同 uid 绝不合并**（同名也不行）——这是「两台不同名却并成一台」事故的根治点。

---

## 9. 前端（`crates/app/ui`）

- 入口 `main.js` → `App.vue`；主场景 `Scene.vue`（径向节点 + 中心球圈子面板 + 齿轮设置浮层）；会话 `Conversation.vue`、输入 `Composer.vue`、右键菜单 `ContextMenu.vue`、分享弹层 `ShareSheet.vue`。
- `state.js`：**纯函数**状态层（reduce 事件、合并平面、格式化），全部由 `node --test` 覆盖；`store.js` 负责 IPC 调用与事件订阅；`ipc.js` 包 `invoke`。
- 事件订阅在 `store` 初始化时建立；`peers:changed` 等事件直接驱动状态更新。
- 样式 `glass.css`：玻璃拟态定稿。两条硬下限：
  - 构建目标 **es2018**（Android WebView 兼容），`scripts/m3/es_floor_judge.mjs` 判 dist；
  - CSS 下限契约 v4（无 `:has()` 等新特性、无 `color-mix()` 等），`scripts/m3/css_floor_checks.mjs` 判。
- 预算：前端产物 **gzip < 200KB**（`scripts/m2/ui_budget.sh`）。
- 打包态 CSP 是收紧的（`tauri.conf.json`），不再为 `null`；`scripts/m4/csp_checks.mjs` 判。
- 焦点环：`button:focus` 不画 outline，仅 `focus-visible` 画环（Android WebView 的 UA 焦点框不会自己消退）。

---

## 10. 平台集成

### 10.1 Android

- 应用 ID `com.oschat.app`；`minSdk 24`，`compileSdk/targetSdk 37`。
- Kotlin 插件：
  - `PlatformPlugin`：`deviceUid`（ANDROID_ID）、`stageForSend`（content:// → 暂存文件，复用 ShareRules 净化）、`saveToMedia`（MediaStore 两条写路）、扫码（CameraX + ZXing）。
  - `SharePlugin`：接收系统分享面板 intent，搬离主线程后回 UI 线程投递。
- manifest：分享 intent-filter、`dataSync` 前台服务、CAMERA 权限、通知渠道。
- `logcat.rs` 按 tracing target 选 logcat tag（stderr 在 Android 是黑洞）。
- release 签名：`signingConfigs` + 仓外 keystore；指纹 fixture 在 `scripts/m3/release-signer-fixture.txt`，门逐字比对。
- R8/keep：三条按注解的 keep 规则在场（门会查 mapping.txt 与规则）。

### 10.2 macOS 桌面

- 关窗即隐藏（托盘常驻）；`Reopen` 唤回；**单实例**（新实例会激活已有实例）。
- 开机自启开关（设置浮层）；失败文案从 `productName` 推导。
- 收件通知走 UserNotifications（`show_async`），通知里带声音；通知权限被拒时静默降级。
- 深链 `oschat://join?code=<6位>`：Info.plist 声明 + `Opened` 处理 + 托盘剪贴板落码。
- 桌面日志走 **stderr**（GUI 启动时 stdout 是 /dev/null）；调试用 `open --stderr <file>`。

---

## 11. 构建、运行与门禁

### 11.1 前置

- Rust stable + `cargo`；Node ≥ 20；npm
- Android：JDK 17、`ANDROID_HOME` + NDK、`tauri-cli` 2.12.x、`rustup target add aarch64-linux-android`
- macOS 桌面：Xcode CLT
- 工具链预检统一走 `scripts/m3/toolchain_check.sh`

### 11.2 常用命令

```bash
# 全仓测试与 lint
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 前端
npm test --prefix crates/app/ui        # node --test 纯状态层
npm run build --prefix crates/app/ui   # 产物到 crates/app/ui/dist

# 开发运行（桌面）
cd crates/app && cargo tauri dev

# 桌面发布包
bash scripts/m4/desktop_bundle.sh      # 门 + .app + dmg

# Android debug APK（门 + 构建）
bash scripts/m3/android_apk.sh

# Android release APK（签名门 + 构建）
bash scripts/m3/android_apk_release.sh

# 全量集成（Rust + 前端 + 构建 + 预算 + release 编译）
bash scripts/m5/lan_e2e.sh
```

### 11.3 发布 profile（体积）

`[profile.release]` 在 workspace 根（crate 级 profile 会被 cargo 忽略并告警）：

```toml
opt-level = "s"   # 体积优先，速度损失在交互型负载上量不出来
lto = "fat"
codegen-units = 1
strip = true
```

2026-11-28 实测（同一台 aarch64 Mac、同一份 `Cargo.lock`、`cargo tauri build --features custom-protocol`）：

| 档 | 二进制 | .app | dmg |
|---|---|---|---|
| 原 `lto="thin"`、无 `opt-level` | 32,243,520 B | 31M | 13.6M |
| 现 `opt-level="s"` + `lto="fat"` | 21,736,768 B | 21M | 9.5M |

- 体积主体是 `easytier-core` + `tokio` + `rustls/quinn/hickory`（`cargo bloat` 读数：std 3.9MiB、
  easytier_core 3.7MiB、tokio 2.6MiB、tauri 1.2MiB）。再往下压要裁 EasyTier 特性，属独立工程。
- **没有**启用 `panic = "abort"`：它能再省约 5MB（实验读数 .app 15.3M / dmg 7.4M），但会把任何
  后台线程 panic 从「任务退出」变成「进程中止」；正式采用前要干净重编重测并复核 §7.3(i) 那类崩法。
- 构建时间代价：fat LTO 干净重编约 4.5 分钟（thin 约 2 分钟）；增量只重链 app 自身。

### 11.4 门禁一览

| 脚本 | 证明什么 |
|---|---|
| `scripts/m3/toolchain_check.sh` | JDK/NDK/tauri-cli/rust target/compileSdk |
| `scripts/m2/ui_budget.sh` | 前端 gzip < 200KB |
| `scripts/m3/es_floor_judge.mjs` | dist 语法下限 es2018 |
| `scripts/m3/css_floor_checks.mjs` | CSS 下限契约 |
| `scripts/m3/share_sheet_checks.mjs` | 分享弹层结构/样式 |
| `scripts/m3/android_io_checks.mjs` | 搬字节调用不在主线程（IoQueue） |
| `scripts/m3/content_uri_checks.mjs` | content:// 入口 |
| `scripts/m4/csp_checks.mjs` | CSP 收紧 |
| `scripts/m4/desktop_residency_checks.mjs` | 托盘/隐藏/单实例/通知/自启/深链 |
| `scripts/m3/manifest_checks.mjs` | Android merged manifest 权限/service/filter |
| `scripts/m3/apk_payload_checks.sh` | APK 内 libapp.so 的 JNI/内嵌断言 |
| `scripts/m1/integration_local.sh` | 控制面四进程 + RSS 门 |
| `scripts/m2/integration_local.sh` | 分享面 G1–G7（离线补达、断点等） |
| `scripts/m5/lan_e2e.sh` | LAN 面 + 全仓/前端/构建/预算 |
| `crates/osnet/tests/dep_pin.rs` | easytier 版本书写点一致 |

**纪律：一次改动窗口只允许一次「合法重编」**。改源码后先把离线门全跑绿，再重编载体，避免门没绿就烧构建。

### 11.5 真机验收

验收清单按 U 编号写在：
`m1-deploy-vps.md`、`m2-share-acceptance.md`、`m2-app-acceptance.md`、`m2-ui-checklist.md`、`m4-desktop-acceptance.md`、`m5-acceptance.md`。
真机取证卫生：CDP 只信前台可见页；桌面 WKWebView 无 CDP，只能读 AX；不要用会 activate 的点击探针测横幅。

### 11.6 公开发布与检查更新

公开仓库 `alleyfrost/os-chat` 是**发布镜像**，不是开发历史：本地仓仍是唯一事实源。发一版的流程：

```bash
bash scripts/publish/public_snapshot.sh   # 导出 HEAD → 脱敏 → 追加一个 sync 提交 → push
```

- 首次为干净快照（单提交）；之后每次同步都在公开历史之上**追加**提交，不 force push，
  所以 issue / PR / Actions / 更新检查都按普通仓库工作。
- 公开树排除：`docs/superpowers/`（台账、计划、真机日志）、`scripts/m1/deploy_vps.sh`、
  `scripts/m2/vps_e2e.sh`；脚本里另有一条隐私闸（真实 IP / `root@` / 个人账号一律红，
  默认服务地址只许留在 `crates/osshare/src/onboard.rs`）。
- 标签 `v*` 触发 `.github/workflows/release.yml`：macOS 出 dmg，Windows 出 NSIS 安装包与免安装 zip
  （同一个 `oschat.exe`，解压即用；WebView2 是 Win10/11 自带运行时），Ubuntu 出 aarch64 release APK，
  汇总挂到该标签的 Release。Android 签名材料走 secrets
  （`OSCHAT_KEYSTORE_B64`、`OSCHAT_KEYSTORE_PW`），公开树里只有 `keystore.properties` 的
  `env:` 引用；tauri 起 gradle 时不透传自定义 env，所以工作流会把真值临时写进那份文件（仅 runner 内）。

应用内「检查更新」（`crates/app/src/update.rs`）：主路径读 `github.com/<repo>/releases/latest`
的 302 跳转拿 tag（不受 api.github.com 的 60 次/小时/IP 匿名配额影响），发布说明才补一刀 API，
与 `package_info().version` 段比较；只做**提示 + 打开下载页**，不做静默下载——签名自举
（tauri-plugin-updater）等有了稳定签名链再谈。

版本号唯一书写点仍是 workspace 的 `workspace.package.version`；发版时改它，再打 `v<同号>` 标签。

---

## 12. 部署（intro-svc + hub）

`scripts/m1/deploy_vps.sh` 是唯一入口（默认目标在脚本里）：

1. 本机 Docker `rust:1.90-bookworm --platform linux/amd64` 编译 `intro-svc`（glibc，与 Debian 12 同源）。
2. 上传到同目录 `.new` 后 `rename` 原子替换（运行中的旧 inode 继续可用，避免 ETXTBSY）。
3. systemd：`oschat-hub`（easytier-core listener-only、`no_tun`）+ `oschat-intro`（`--bind 127.0.0.1:7540 --db ...`，env `INTRO_URL`/`INTRO_BOOTSTRAP_PEERS`）。
4. nginx：`/intro/` 反代 + `/easytier/` ws-over-443（Upgrade/Connection + 长超时）。
5. ufw 放行 11010/tcp（云安全组需另行确认）。
6. 探针：`/intro/v1/circles/anyname/roster` 期望 **401**；`/easytier/` 期望非 404/000。

例行升级 EasyTier 用 `scripts/m1/upgrade_easytier.sh`（与 `dep_pin` 同步）。

> 部署脚本里的服务器地址/域名属于个人部署配置；公开分发前应参数化。

---

## 13. 里程碑与关键决策

| 里程碑 | 内容 | 设计文档 |
|---|---|---|
| M0 | 数据面探针（单进程双实例、双进程、断流重连、Android 编译） | `plans/2026-10-10-m0-dataplane-probe.md` |
| M1 | 入网：intro-svc、osnet、osctl、VPS 部署与验收 | `specs/2026-10-10-m1-onboarding-design.md` |
| M2 | 分享面 + Tauri 玻璃拟态主窗 | `specs/2026-10-10-m2-share-design.md` |
| M3 | Android 平台面（分享面板/前台服务/通知/MediaStore/签名） | `specs/2026-10-14-m3-android-design.md` 等 |
| M4 | 桌面常驻、移出圈子、深链、稳定性修复 | `m4d-kick-peer`、`m4g-desktop-residency`、`m4h-macos-share-intake` |
| M5 | LAN 面 + 径向 UI + 跨平面合并 + 扫码入圈 | `specs/2026-10-14-m5-lan-radial-ui-design.md` |
| 2026-11-28 | deviceUid 贯穿两平面 + 改名直连 | `specs/2026-11-28-device-uid-design.md` |

反复出现、已经固化的决策：

- **intro-svc 只做发现**，不转发消息/文件；数据面直连、hub 仅中继兜底。
- **免 TUN**：不碰系统路由；EasyTier 以 `no_tun` 运行。
- **对等权限**：圈内成员可踢人、可刷新/吊销本机码（不设 owner 身份门）。
- **未知即兼容**：所有协议枚举都有 `Unknown` 旁路；新增字段一律 `#[serde(default)]` + 追加在末尾。
- **单一事实源**：错误 token 词表只在 `osshare-proto`；人话只在 `user_copy`；版本号只在 `workspace.package`。
- **合并必须按稳定身份**：deviceUid；没有 uid 时宁可两个节点也不猜。

---

## 14. 已知限制与待办

1. **T9 真机三格未全证**：同机必并已证（2026-11-28 用户真机截图：手机环上只剩一具 Mac）；「改名仍是一具」待手机复验（新桌面载体已换上、Identity 直连帧已进产物），「第三台设备不并」缺第三台设备。
2. **release APK 已产出、未装机**（避免卸载清数据）；需要真机 release 验收时再装。
3. **桌面通知「有声」听感**欠一次人类耳朵确认（机制与产物断言已过）。
4. **BACK 键**：Activity 层会吞 BACK 导致 SIGABRT，现由 `onBackPressed → moveTaskToBack` 接管。
5. **单帧 64 KiB**：大文件靠分块，不改上限。
6. **LAN 直连是明文**（同广播域信任）；跨网 overlay 由网络密钥保护。不要把 LAN 面当安全通道。
7. **单实例约束**：桌面新载体启动前必须先停旧实例（否则新实例只是激活旧的）。
8. **Cargo.lock 不能随手重生成**（见 §4）。
9. `sqlx` 的 `VACUUM INTO` 在 0.8.6 会静默不落盘，备份/压缩用系统 `sqlite3`。

---

## 15. 开发约定与常见坑

### 15.1 约定

- **TDD**：先写判红的测试/门，再写实现；真机行为类改动补离线静态判据。
- **注释写「为什么」**：隐藏约束、踩过的坑、反直觉行为才写；不复述代码。
- **不要在注释/提交信息里说假话**：本仓历史上多次因「注释描述与代码不符」返工；改行为必须同步改注释。
- **文案单源**：不要在前端/命令层自己 match 错误字符串。
- **不把 secret/token 写进日志或归档**；设备名与圈子名可以进日志，凭证不行。
- 测试里引用行号做锚点时，改动 Kotlin/Rust 文件后必须同步刷新（例如 `android-io-checks.test.js`）。

### 15.2 高频坑

| 现象 | 原因/处理 |
|---|---|
| 桌面包双击启动白屏 | 构建没带 `custom-protocol`（读 devUrl） |
| 装机后日志里什么都没有 | Android stderr 是黑洞；看 logcat tag |
| 桌面日志为空 | GUI 启动 stdout=/dev/null；用 `open --stderr` |
| 新桌面实例起不来 | 单实例：先停旧进程 |
| scp 覆盖二进制失败（ETXTBSY） | 落 `.new` 再 `rename` |
| 列表/名单不刷新 | 名字优先级是「对端自报名」；改名走 Identity 帧；旧对端忽略该帧属预期 |
| 两个节点其实是同一台 | 检查 `deviceUid` 是否在两侧都非空；缺 uid 时前端故意不并 |
| 前端构建炸在语法 | es2018 下限；不要用可选链之外的现代语法/新 CSS |
| 测试时区日界 | 时窗聚合基准别落 UTC 午夜（北京 08:00） |
| 本机 Gradle/Maven 403 | 用 `~/.gradle/init.gradle` 加阿里云镜像；别动 `pluginManagement` |
| Docker 镜像拉取 403 | 换可用镜像前缀；`deploy_vps.sh` 已做基座回退 |
| `grep -q` 让管道早退 | `pipefail` 下把上游 SIGPIPE 判成失败；改用计数/落文件 |

---

## 16. 排障速查

| 症状 | 先看 |
|---|---|
| 入圈失败 | `circle_status.errorCopy`；intro 探针是否 401；匹配码形态/过期/已用 |
| 在线但发不出去 | `no-overlay-route` = 虚拟路由未就绪；`write-timeout` = 对端写阻塞；`busy` = 对端并发上限 |
| 被踢后仍显示在线 | 检查 401 → `revoked` → supervisor 拆机；前端 `circle:kicked` 是否到达 |
| 文件损坏 | 发送侧 `sha256` 声明 vs 接收侧增量哈希；`Ack{why:corrupt}` |
| Android 发文件报存储错 | content:// 是否经 `stageForSend`；IoQueue 是否在主线程外 |
| 通知不响/不弹 | 权限、前台服务、通知渠道、`sound_name` |
| 远端改名不同步 | 两端是否都是本版本（Identity 帧）；LAN announce 是否被防火墙拦 |

---

## 17. 附录

### 17.1 端口与环境变量

| 项 | 值 |
|---|---|
| 控制面 | 7442/tcp（虚 IP） |
| 分享面 | 7443/tcp（虚 IP） |
| LAN 发现 | 7444/udp（`OSCHAT_LAN_UDP_PORT`） |
| LAN 直连 | 7445/tcp（`OSCHAT_LAN_TCP_PORT`） |
| intro 默认 bind | 127.0.0.1:7540（`--bind`） |
| hub listener | 11010/tcp + 11013/ws（部署配置） |
| `OSCHAT_DATA_DIR` | 覆盖数据目录（测试注入） |
| `OSCHAT_INTRO_URL` | 覆盖 intro 地址（测试注入） |
| `RUST_LOG` | 覆盖日志过滤；release 默认 `warn`，debug 默认 `warn,osnet=debug,osshare=debug,app=debug` |

### 17.2 IPC 命令分组

- 圈子：`circle_status`、`create_circle`、`join_circle`、`roster_refresh`、`peers`、`circle_kick`、`leave_circle`、`code_refresh`、`rename_device`、`set_device_name`、`device_name`
- 分享：`send_text`、`send_file`、`inbox_list`、`inbox_mark_read_by_peer`、`inbox_delete`、`outbox_list`、`outbox_retry`、`outbox_cancel`、`save_to`、`save_to_media`、`pending_share`
- LAN：`lan_scan`、`lan_peers`、`lan_interconnect`、`lan_unfriend`、`lan_send_text`、`lan_send_file`、`lan_accept_pending`、`lan_reject_pending`、`lan_invite`
- 平台：`app_version`、`autostart_state`、`autostart_set`、`join_qr_svg`、`scan_qr`

### 17.3 新增一个 LAN 帧字段的清单

1. `lan/proto.rs` 加字段（末尾 + `#[serde(default)]`，能省则 `skip_serializing_if`）；
2. 发送侧填值；接收侧按「缺省=旧对端」处理；
3. `LanPeerDto` 若需出界，补 DTO 与前端状态；
4. `lan` 单测：旧帧可解、新帧可解、语义断言；
5. 前端 `node --test` 覆盖合并/展示；
6. 跑 `cargo test --workspace` + `npm test`，再合法重编载体。

### 17.4 新增一个 IPC 命令的清单

1. `commands.rs` 加 `#[tauri::command]`，错误只出词表人话；
2. `lib.rs` 的 `invoke_handler` 注册；
3. `ipc.js` / `store.js` 暴露动作；
4. `state.js` 纯函数可测的放纯函数，补 `node --test`；
5. 桌面/Android 双载体各复量一次（搬字节类必须过 IoQueue 判据）。

---

## 参考

- 设计文档与计划：`docs/superpowers/specs/`、`docs/superpowers/plans/`
- 验收清单：`docs/superpowers/*acceptance*.md`、`m2-ui-checklist.md`
- 部署细节：`docs/superpowers/m1-deploy-vps.md`、`scripts/m1/deploy_vps.sh`
- 协议代码：`crates/osshare-proto/src/lib.rs`、`crates/app/src/lan/proto.rs`
