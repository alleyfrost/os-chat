# M2 分享闭环设计（osshare + Tauri 主窗）

日期：2026-10-10
上游 spec：`2026-10-10-oschat-cross-device-sync-design.md`（总 spec，本文实现其 §5/§6/§10 的 M2 段）
前置：M1 入网闭环已合 main（VPS 次验收全绿，见 `reference-vps-deployment`）
状态：范围已与用户确认，其余细节按用户授权（"按照推荐来就好，不需要问我"）由设计方定稿

## 0. 对总 spec 的一处修订（显式记录）

总 spec §5「线协议」原文为 **HTTP/1.1 over osnet::dial/listen（axum 挂数据面 Listener）**。M2 改为
**自有帧协议**（u32 长度前缀 + JSON/二进制双 tag 帧，风格沿用 M1 的 `osshare_proto::Msg`）。

理由：M1 实测的上游硬约束——smoltcp 数据面**无 Drop-close**，一条流的读半必须持有到 decode 返回、
写半持有到 flush/shutdown 完成后才可释放，否则对端 `shutdown()` 卡 ~60s
（`crates/osnet/src/transport.rs:36-38`、`control.rs:1-11` A9 纪律）。hyper/axum 全权接管连接生命周期，
会在任意时刻 drop 我们交给它的两半，无法证明 A9 安全；大文件上传 + 断点重试场景会把风险放大成流表堆积。
自有帧协议可直接复用 ControlEngine 已跑通的写法。代价：外部工具（curl）不能直连分享端口——总 spec 无此需求。

同理，总 spec §5 的 `PUT /share/{id}/blob` + `Range` 语义改为本协议的 `ResumeFor/Resume` 消息（§4.4）。

## 1. M2 范围

### 交付物

1. `crates/osshare`（rlib，新）：分享帧协议的服务端与客户端、inbox/outbox SQLite 存储、blob 落盘与校验、重试调度。
2. `crates/app`（Tauri 2 + Vue 3，新）：macOS 优先的主窗——圈子页、设备会话收件箱、发送框。
3. `crates/osctl` 增 `send` / `inbox` 子命令（复用 osshare，给集成脚本一个无 UI 驱动）。
4. `osshare-proto` 扩 ShareItem/ShareMsg/帧 codec。
5. osnet 卫生包三项（§8，M1 复盘 parked 中与 M2 有依赖关系的部分）。

### 验收门（全部满足才算 M2 完成）

| # | 门 | 判定方式 |
|---|---|---|
| G1 | 双实例互发文本（本地 hub 脚本为门，VPS 公网实链路跑一次并归档） | 脚本断言收件箱出现对端消息 |
| G2 | 互发文件（含 **1GB** 一次实链路） | 脚本 256MB 档 + 1GB 手动档，sha256 一致 |
| G3 | 断点续传：传输中途杀接收端 → 重启 → 续传成功 | 脚本断言最终 sha256 一致且未从 0 重传（日志 offset>0） |
| G4 | 校验失配退化为整传且不入库 | 注入篡改 tmp 后断言 |
| G5 | 目标离线→排队；上线事件→自动补达 | 脚本断言补达延迟 ≤5s（事件驱动，非退避计时） |
| G6 | 「发给全部」部分送达逐设备状态如实显示 | 集成测 + UI 手测清单 |
| G7 | RSS ≤ **45MB/实例**（release，双向在线 + 一次 256MB 传输后采样） | 脚本采样，M1 基线 28MB，osshare 增量预算 7MB |
| G8 | `scripts/m2/cross_check.sh` 退出码 0，三口径全绿：① `cargo check -p osshare-proto --target x86_64-pc-windows-msvc`（宿主）② `osshare`+`osnet` × `x86_64-unknown-linux-musl` ③ × `x86_64-pc-windows-gnu`（②③ 在 docker `rust:1.96-bookworm` 内） | 本地，只 check 不链接不打包；原「osshare/osnet × msvc」口径已勘误（2026-10-11），理由见 §10 与脚本头注释 |
| G9 | osshare/osnet 单元 + 集成测试全绿，本地可重复跑 | `cargo test --workspace` |

### 明确出 M2（不因此回改上面任何一条）

系统推送通知、托盘/自启/单例、macOS 服务菜单、`oschat://` URL scheme、Android（M3）；
收件箱搜索/批量/回收站（未排期）；Windows/Linux 打包与实机适配（M4）；
M1 parked 卫生包中未列入 §8 的其余项（osctl tracing、transport 原生 io 文本 token 化、intro-svc 限速、redeem 并发测试）。

## 2. 进程与模块边界

```
crates/app (Tauri 2)
  ├─ Rust 侧 setup：Osnet::start(M1 原样) → osshare::ShareServer::bind(7443) → 共享 State
  ├─ IPC commands/events（§6）
  └─ ui/ Vue3 主窗（§7）

crates/osshare (rlib)                     crates/osshare-proto (rlib)
  config.rs   SavedConfig + data_dir()     ShareItem / ShareMsg / ShareFrame
  store.rs    SQLite + blobs/tmp 生命周期   帧 codec（encode_frame/decode_frame）
  wire.rs     一条流上的收发（A9 纪律）      ShareToken（错误 token 枚举本体）
  server.rs   accept 环 + 单传处理          MAX_CHUNK / SHARE_PORT 常量
  client.rs   dial + 上传 + 续传
  outbox.rs   状态机 + 退避 + 上线冲刷
  error.rs    ShareError 包装 + user_copy() 文案表
```

依赖方向：`app → osshare → osnet → easytier`；`osshare → osshare-proto`；`osnet` 不依赖 osshare。
唯一触碰 easytier API 的仍是 osnet（总 spec P1/P2 不变）。Tauri 依赖只出现在 `app`，
osshare/osnet 保持纯库（可在无 GUI 的集成测试与 osctl 里跑）。
crate 命名沿用总 spec §3 表格：workspace 成员 `crates/app`，package 名 `app`，
Tauri 标识 `com.oschat.app`，前端源在 `crates/app/ui/`（Vite + Vue 3，无组件库）。

**一处定向整理**：`SavedConfig` 与 `data_dir()` 现在在 osctl 里，但 app 与 osctl 都要读同一份圈子凭证
（M1 已入网的机器必须能被 app 直接认出）。把 `crates/osctl/src/store.rs` 上移到 `crates/osshare/src/config.rs`
（含 `OSCHAT_DATA_DIR` 口径与 0600/0700 权限纪律原样搬运），osctl 改为依赖 osshare。移动不改语义。

## 3. 端口与身份

- 控制面：**7442**（`osnet::CTRL_PORT`，M1 不变）。
- 分享面：**7443**（`osshare_proto::SHARE_PORT`，新常量）。
- 同实例双 bind 已源码验证：数据面按 `FlowKey{src=虚IP:端口}` 租约登记，不同端口互不冲突
  （`easytier-core/src/gateway/dataplane/mod.rs:904-920`，同端口重复 bind 返回 `AddressInUse`）。
- 两个端口各自独立握手，互不复用连接、互不干扰。

## 4. 分享线协议（v1）

### 4.1 帧格式

```
[u32 大端 总长][1 字节 tag][payload]
tag 0x0B = JSON（payload 为 UTF-8 ShareMsg）
tag 0x0D = BIN （payload 为裸字节，长度 ≤ MAX_CHUNK）
MAX_CHUNK = 64 * 1024（沿用 osshare_proto::MAX_FRAME_LEN）
```

JSON payload 首字符恒为 `{`（0x7B），与 0x0B/0x0D 均不同 → **控制面 7442 的既有编解码不受影响**，
两端口即使误连也只是协议错，不会串流。控制面 `encode/decode` 原样保留（不加 tag，避免动 M1 已验收语义）。

### 4.2 消息（`ShareMsg`，serde `tag="type"` snake_case）

```rust
Hello      { proto: u8, hostname: String, display_name: String }
ShareMeta  { id: String, item: ShareItem, total_size: u64, sha256: Option<String>, created_at: u64 }
End
ResumeFor  { id: String }
Resume     { offset: u64 }
Ack        { ok: bool, already_had: bool, error: Option<String> }  // error = ShareToken.as_str()
Bye        { reason: String }
```

`ShareToken`（§9）**定义在 osshare-proto**——它是线上可见字段，osshare::error 只做本地包装与文案表；
否则会出现 `osshare-proto → osshare` 的反向依赖。

**身份可信口径**：接收端入库的 `from_hostname` 取 **Hello 自报的 hostname**（ShareMeta 内不带发送者字段，
杜绝两处不一致）；`from_display` 优先取本设备 roster 里该 hostname 对应的显示名，roster 里没有就用 Hello 自报名。
一期虚网内的信任边界就是 network secret（总 spec §4），per-device 凭证校验是已列出的非目标，M2 不做——
因此分享面不需要反向校验来源 IP，`Listener::accept` 丢弃 peer addr 的现状不动。
`proto` 不匹配 → 回 `Ack{ok:false, error:"proto-mismatch"}` 后 `Bye`，不入库不崩。

`ShareItem`（osshare-proto，扩展口子按总 spec §5；Known/Unknown 兜底与 `Msg` 的既有写法同构）：

```rust
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KnownShareItem {
    Text { body: String },
    File { name: String, size: u64, sha256: String },
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum ShareItem {
    Known(KnownShareItem),
    Unknown(serde_json::Value), // 未知 kind：原文入收件箱，UI 显示「请升级接收端」
}
```

总 spec §5 的可选 `expires_at` **M2 不落**（收件箱一期无过期语义需求，YAGNI）；`ShareMeta.created_at`
为毫秒 UTC，仅用于 UI 排序与展示，幂等一律靠 id（uuidv7）而非时钟。

收件箱读取与「另存」**不走网络**：两者都是本机 UI 直读 osshare 本地存储，协议里没有 GetInbox/SaveTo 这类消息。

### 4.3 文本发送时序

```
发: dial(虚IP:7443) → Hello → ShareMeta(Text) → End
收: 幂等查 id → 入库 → Ack{ok,already_had}
发: 收到 Ack 即视为送达（outbox → delivered）
双方: 不调用 shutdown()，句柄随作用域 drop（A9：读半活到 decode 返回，写半活到 Ack/End 写完）
```

### 4.4 文件发送时序（含续传）

```
发: Hello → ShareMeta(File, total_size, sha256)
收: if 已知 id 且已 delivered → Ack{ok, already_had:true}，结束（不重收字节）
    else 打开/续写 tmp，回 Ack{ok, already_had:false}
发: ResumeFor{id}
收: Resume{offset}   // offset = tmp 当前长度；无 tmp 则 0
发: seek(offset) → BIN chunk * N（每 chunk ≤64KiB）→ End
收: 流式 sha256（对 **全量** 字节计算：续传路径先 hash tmp 前缀再继续累加）
    通过 → rename tmp→blobs/<id>/<name> → inbox 入库 → Ack{ok:true}
    失配 → 删 tmp + 抹掉该 id 的部分状态 → Ack{ok:false, error:"checksum"}
发: Checksum → 整文件从 offset=0 重传一次；再失败 → outbox 行标 failed(checksum)
```

诚实原则：续传只优化正常路径；校验一律全量，失配即整传，绝不让半截字节进收件箱。

### 4.5 背压与超时

- 发送侧：chunk 写出裹 `write_timeout = 10s`；连续两次超时判链路死 → 该行回 `queued` 并走退避。
- 接收侧：帧间 idle 超时 `30s` → 丢弃本传（tmp 保留供续传），不占用 accept 任务。
- accept 每流一任务；同时最多 `MAX_CONCURRENT_TRANSFERS = 8`，超出直接 `Ack{error:"busy"}`（客户端归入退避）。
- 全部超时常量集中在 `osshare::wire`，集成测试经环境变量注入快参数（沿用 `OSNET_HB_TICK_MS` 的做法）。

## 5. 存储

### 5.1 目录布局（每设备一份，`OSCHAT_DATA_DIR` 下）

```
oschat.toml        # M1 的 SavedConfig（0600）
data.sqlite
blobs/<item_id>/<filename>
tmp/<item_id>.part
```

### 5.2 表（沿用总 spec §5，补 outbox 索引与 token 列）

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
  state TEXT NOT NULL,            -- queued | sending | delivered | failed
  error_token TEXT,               -- ShareToken kebab-case，绝不存原始错误串
  attempts INTEGER NOT NULL DEFAULT 0,
  next_retry_at INTEGER NOT NULL DEFAULT 0, sent_at INTEGER,
  PRIMARY KEY (id, target_hostname)
);
CREATE INDEX idx_outbox_due ON outbox(state, next_retry_at);
CREATE INDEX idx_inbox_from ON inbox(from_hostname, received_at DESC);
```

「发给全部」在写入时展开成 per-target 行，独立状态、独立重试（总 spec §5）。

### 5.3 生命周期

- 启动：`PRAGMA integrity_check`；失败或打不开 → 旧库改名 `data.sqlite.corrupt-<ts>` → 建空库，blobs 保留，
  返回「已恢复」事实供 UI 顶部横幅（总 spec §7，app 必须能起来）。
- 写序：tmp 流式写 + 累加 hash → rename 进 blobs → 事务内 insert inbox（blob_path + meta_json）。
- 清理：`tmp/*.part` mtime 超 7 天删除；outbox `delivered` 行 30 天后回收（收件箱不受影响）。
- 删除单条 inbox：置 `deleted=1` 软删 + blob 文件保留（「另存后删」不丢原文件）；空目录不管。
- 另存：桌面走系统保存面板（`tauri-plugin-dialog`）→ `fs::copy` 到目标路径。

## 6. osshare ↔ app 接线

Rust 侧为唯一事实源；Vue 不轮询。

**commands**（`invoke`）：
`circle_status`、`create_circle(display_name)`、`join_circle(code, display_name)`、`roster_refresh`、
`peers`、`send_text(target | "all", body)`、`send_file(target | "all", path)`、
`inbox_list(peer, limit, offset)`、`inbox_mark_read(id)`、`inbox_delete(id)`、
`outbox_list`、`outbox_retry(id, target)`、`save_to(id, dest)`

**events**（`emit`）：
`peers:changed`（**全量**名单快照，不是单条 delta；实现里泵每收到一个 `PeerEvent` 就重读一次
`engine.peers()` 并连同未读计数整体下发——前端因此不需要合并语义）、`inbox:new`（新条目摘要）、
`outbox:state`（id+target+state+error_token+attempts，进度帧节流到 ≤10Hz）、`store:recovered`、
`circle:changed`（与 `circle_status` 返回体同形的 CircleDto；每轮装配收口都重推一次——
boot 的一次性拉取赢不过异步装配，`ready` 的复位只能靠这条事件通道，实现期 F-7 补）

进度来源：`ShareClient` 每写 N 个 chunk 上报一次已交字节；outbox 行的 `progress` 只存在于内存态（不落库，
重启后由 `ResumeFor` 重新问对端——重启即回 queued，UI 不显示陈旧百分比）。

## 7. UI（玻璃拟态，设计方全权）

**视觉基调**：窗口本体用 `window-vibrancy`（macOS `active`/`under-window`；Windows `acrylic`; Linux 编译掉）
拿系统原生毛玻璃作底，Tauri 2 `transparent: true`；窗口内部再叠 CSS 玻璃层（半透明面板 + 1px 高光内描边 +
柔阴影）。固定深色主题。Linux 退化路径：vibrancy 不启用 → 深灰渐变底 + 同一套 CSS 玻璃层，观感自洽不崩。

**信息架构**（聊天隐喻，总 spec §1）：
- 顶栏：圈子名 + 本地设备显示名 + 未入网时的「创建圈子 / 输入 6 位码」入口（零配置：只此两个输入框）。
- 左栏：设备列表——在线点（绿/灰）、RTT、该会话未读角标；首项「全部设备」。
- 右栏：会话流。文本气泡；文件卡片（名 + 大小 + 进度条 + 状态 chip：`排队中/发送中/已送达/失败：<人话>` + 重试按钮）；
  收件条目右侧「另存到…」。
- 界面口径（实现后补写）：**chip 是文件卡片专属**，文本条目只有气泡 + 时间戳（排队时时间戳位显示
  「待发送」）；**M2 界面没有删除入口**，`inbox_delete` 是命令面为 M4 预留的能力。
- 底部：发送框（多行文本 + 附件按钮 + 拖拽进窗）。
- 未知 kind 条目：显示原文摘要 + 「请升级接收端」，不隐藏不报错。
- 恢复事实（SQLite 重建）：顶栏下方一次性横幅，不弹窗。

**不做**：主题切换、字体设置、布局自定义——M2 无配置面（零配置原则 P0）。

**性能纪律**：收件箱分页 200/条（`LIMIT/OFFSET`），不引入组件库与虚拟列表；前端仅 `vue` 本体；
构建产物 gzip 目标 <200KB。

## 8. osnet 卫生包三项（M1 复盘 parked → M2 内做）

1. **roster 生产唤醒路径**（否则新设备最多 60s 才出现在发送选择器里，M2 主流程直接踩到）
   - `RosterSync` 增 `min_interval` 节流（默认 5s），`poll_now()` 重复调用不放大请求。
   - 本设备入网/redeem 成功 → 立即 `poll_now()`，并在控制链路建立后 `engine.send_hint()`。
   - `ControlEngine::handle_accepted`：Hello 里的 hostname **不在当前名单** → `source.refresh()`。
     这是「新设备拨我 → 我立刻知道它存在」的关键闭环。
2. **accept 侧入向 Pong 不参与存活判定**：当前 `Pong` 分支不 touch（只有 `Hello/Ping` 会）；
   M2 用一条单测把该语义钉死（非 pinger 侧靠 staleness，不许 Pong 反向续命）。
3. **`OverlayPeerSource` 转发任务随 `stop` 退出**：现在 `_forwarder` 靠 roster watch 的 sender drop 才结束，
   而 sender 被 `Arc<Self>` 持有 → 任务永不退出。改为 `Osnet::stop()` 显式 `abort()`（Android 反复起停的前置条件，
   也避免 M2 集成脚本反复起进程时的句柄堆积）。

## 9. 错误处理与文案

`ShareError`（osshare，`thiserror`，payload 一律 kebab-case token，绝不存原始上游串）。
下面的 `ShareToken` **enum 本体在 osshare-proto**（§4.2 依赖方向纪律），osshare 侧只加
`ShareError` 包装与 `as_str()`（`ProtoMismatch` → `"proto-mismatch"`，线上进 `Ack.error`、
落库进 `outbox.error_token`、出 IPC 时与 `errorCopy` 一并下发 ⇒ UI 不查表，见下条 bullet）：

```rust
#[serde(rename_all = "kebab-case")]   // 线上/落库/IPC 一律 proto-mismatch 这种形态
enum ShareToken {
  NoOverlayRoute, WriteTimeout, IdleTimeout, Busy, Checksum, ProtoMismatch,
  StorageCorrupt, StorageIo, SendClosed, UnknownPeer,
}
```

- `ShareError::osnet(e)`：osnet 三类 → token（复用 `classify_dataplane` 已确立的口径）。
- `user_copy(token) -> &'static str` 在 osshare 里维护，**并由 Rust 随 IPC 一起下发**：载荷同时带
  `errorToken`（kebab，机器读）与 `errorCopy`（中文，人读），前端只渲染 `errorCopy`，**不建第二张文案表**。
  原口径「出 IPC 给 UI 查表」只实现了一半（前端仍要一份 JS 表，两处漂移正是本节要避免的东西）。
- 三态收敛（总 spec P4）：`排队中`（自动重试，无用户动作）/ `失败：<人话>`（附重试）/ `部分送达`（逐设备）。
- 匹配码错误（沿用 intro-svc 已有区分）不存在/已过期分别文案；不暴露 HTTP 细节。
- 原始上游证据只进 tracing（app 侧 subscriber 在 dev profile 开 debug；`osctl` 仍无 subscriber，M4 再补）。

## 10. 测试策略

分工不变（总 spec §8）：实现方做单元/集成 + 脚本 + build；真机 UI 手测归用户，M2 交付手测清单。

**单元**（`cargo test --workspace`，不联网）
- 帧 codec：JSON/BIN 双 tag 往返、`MAX_CHUNK` 上限、半截头 EOF 语义、未知 kind → `Unknown` 原文保留。
- `ShareItem` serde 兼容（未知 kind 不炸）。
- outbox 状态机：queued→sending→delivered / →failed→queued（重试）；退避 30s→10min 边界；attempts 累加。
- 「发给全部」展开成 per-target 行且状态互不影响。
- 幂等：同 id 二次上传 → `already_had`，inbox 行数不变。
- tmp→blobs rename、失配删 tmp、孤儿 tmp 7 天清理（时间注入）、outbox delivered 30 天回收。
- `Resume` offset 计算与 seek 正确（含 offset=0 与 offset=total）。
- `user_copy` 覆盖全部 `ShareToken`（编译期穷举 match + 一条断言表长）。
- SQLite 打不开/integrity 失败 → 重命名重建 + blobs 保留。
- §8 三项：唤醒节流、accept Pong 不 touch、forwarder 随 stop 退出。

**集成**（`crates/osshare/tests/`，`TcpTransport` 回环，无 easytier/无网络，CI 可跑）
双实例进程内起两套 store + ShareServer，覆盖：文本互发、文件互发、中途杀接收端→重启→续传（断言 offset>0）、
校验失配→整传且只有一条 inbox 行、目标离线→排队→上线事件补达（注入 PeerEvent，断言 ≤5s）、
部分送达、Busy 与并发 8 路上限、proto 不匹配。

**验收脚本** `scripts/m2/integration_local.sh`（沿用 M1 已验证骨架）
端口预检（11010/17540/21002/7443 族）→ hub + intro-svc（临时端口+临时 SQLite）+ 双 osctl（不同 `OSCHAT_DATA_DIR`）
→ 断言链 G1/G2(256MB)/G3/G4/G5/G6 → release RSS 采样（G7，双向在线 + 一次传输后）
→ trap 只 kill 自启 PID → 收尾 `pgrep` 复核零残留。
1GB 档不进脚本（耗时），单跑一次并把原始输出归档到 `docs/superpowers/capture/m2-<date>/`。
**VPS 公网实链路**：本地脚本全绿后，按 `docs/superpowers/m1-deploy-vps.md` 的采集纪律在公网 hub 上复跑一次
G1/G2/G5（跨 NAT 真实路径），原始输出同样归档——沿用 M1「本地为门、公网为证」的双层形态。

**编译门 G8**（2026-10-11 勘误：原口径在本机不可跑，实跑口径固化在 `scripts/m2/cross_check.sh`）：
① `cargo check -p osshare-proto --target x86_64-pc-windows-msvc`（宿主；协议层零 C 依赖，msvc 语义由这条承担）；
② `cargo check -p osshare -p osnet --target x86_64-unknown-linux-musl`；
③ `cargo check -p osshare -p osnet --target x86_64-pc-windows-gnu`。
②③ 都在 docker `rust:1.96-bookworm --platform linux/amd64` 内跑，容器里装六个 apt 包（以
`scripts/m2/cross_check.sh` 的 apt 行为准）：`musl-tools`（② musl C 链：ring / kcp-sys / zstd-safe 的 cc 段）、
`gcc-mingw-w64-x86-64`（③ windows-gnu 的 C 链：同一批 cc 段换 mingw）、`protobuf-compiler`（protoc 二进制，
easytier-proto 的 prost-build 0.14）、`libprotobuf-dev`（protoc 编译时要能解析 `google/protobuf/*.proto`
well-known types——`peer_rpc.proto` import 的 `timestamp.proto`，实测 RUN1 `File not found`）、`libclang-dev`
（kcp-sys 的 bindgen 需要 libclang，实测 RUN2 `Unable to find libclang`）、`clang`（bindgen 驱动需要 clang
内建头 `stddef.h` / `mm_malloc.h`，实测 RUN3；`libclang-dev` 单独装不带内建头）。
只 check，不 link 不打包——原意一字不动。
为什么不是 `osshare`/`osnet` × msvc：`cargo check` 会真跑 build script，含 C 段的成员在 macOS 宿主
拿不到 MSVC 的 C 编译器，补 xwin 类工具链正是本条要避免的；windows 源码面由 ③ 覆盖（`cfg(windows)`
分支与 `*-sys` C 段同一份，msvc/gnu 的差异只在 `windows-targets` 内部），真正的 msvc **产物**门留 M4 打包机。
基座为什么是 1.96 不是 M1 的 1.90：easytier workspace `rust-version = "1.95"`（`EasyTier/Cargo.toml:22`），
1.90 会在解析 `easytier-core` 时被 cargo 的 MSRV 检查拒掉；M1 用 1.90 是因为它只构建 `-p intro-svc`（树里无 easytier）。

**UI 手测清单**（交用户）：创建/加入、发文本、发文件、拖拽、另存、未读角标、部分送达、离线排队、断网恢复。

## 11. 风险

| 风险 | 对策 |
|---|---|
| 首次引入 Tauri 2 工具链（node/bundler/签名） | 先跑 `cargo create-tauri-app` 骨架 + `tauri dev` 通窗，再接 IPC；骨架不碰 osshare，失败面隔离 |
| `window-vibrancy` 三平台行为不一致 | Linux 编译掉该 feature，走纯色底 + CSS 玻璃层退化路径（§7），验收只要求 macOS 观感 |
| 大文件 + smoltcp 吞吐未知 | M0 已实测 1GB 双向 + 2×256MB 并发全双工；M2 复用同拓扑，若实测吞吐不达标则 chunk 上限提到 256KiB 重测（常量单点） |
| 无 Drop-close 下并发传输堆积流表 | 每传一连接 + `MAX_CONCURRENT=8` 硬顶 + Busy 快速失败；集成测专断并发上限与释放 |
| 同机双 app 实例被 macOS 单例互斥 | 验收走 osctl headless 形态（本就是 G1-G7 的驱动）；托盘/单例明确留 M4 |
| sqlx 与交叉编译门冲突 | 一律用 sqlx 运行时 API（`sqlx::query` 手写 SQL，**不启用 `query!` 编译期宏**，
  无 DATABASE_URL 依赖），bundled SQLite 特性开启；若 G8 交叉 check 仍被 sqlx 依赖卡住，回退 rusqlite——
  替换点收敛在 `osshare::store` 一个文件内 |

## 12. 三条硬指标落点

- **性能**：G5 补达 ≤5s（事件驱动而非退避计时）；G3 续传避免整重传；进度事件节流 ≤10Hz；前端零组件库。
- **低占用**：G7 RSS ≤45MB/实例（M1 基线 28MB）；chunk ≤64KiB 流式，绝不为大文件建 Vec<u8>；分页代替全量加载。
- **功能完善**：G1-G9 全门；未知 kind 前向兼容；恢复路径与部分送达等负路径都有 UI 表达（P4）。
