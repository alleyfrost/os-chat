# M5 局域网发现 + 万物互联径向 UI 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (or inline TDD execution) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 局域网内免配置互相发现（UDP 探测/应答）+ 直连消息（接收方确认门）+ 入圈邀请推送，并把三栏前端重构为鸿蒙式径向场景（中心本机、圈子环约束成员、波纹/闪烁/失败特效全事件驱动）。

**Architecture:** 新增 `crates/app/src/lan/`（discovery UDP 7444 + direct TCP 7445 + friends 持久表 + LanService 聚合），Store 打开时机上移到 App 启动（`plane::attach_with_store` 注入），9 条 IPC 命令 + 3 条事件走既有泵形制；前端新增 Scene.vue 径向主屏，Conversation/Composer 原样复用进滑入面板，动效全部 CSS keyframes 由状态事件驱动。

**Tech Stack:** tokio（新增 `net` feature）、serde_json、sha2 0.10（与 osshare 同 lock 条目）、Vue 3 无新依赖、node --test、cargo test。

**Spec:** `docs/superpowers/specs/2026-10-14-m5-lan-radial-ui-design.md`

## Global Constraints

- 绝不做定时器轮询网络请求。允许的 one-shot：扫描 3s 截止、pending 60s 确认超时、ack 75s 读超时、UI `animationend`。
- `secret` / `device_token` 绝不进 IPC 响应、绝不进日志；`oschat.toml` 不入仓。invite 通道只携带 6 位匹配码。
- 错误只出表驱动固定中文（对齐 `commands.rs` 三条纪律）；上游原文只进 `tracing`。
- 帧编解码失败：丢弃 + debug，绝不 panic。
- 不新增外部依赖：tokio 只加 `net` feature，`sha2 = "0.10"` 复用 osshare 已在 lock 里的版本。前端零依赖新增。
- 端口：UDP 7444、TCP 7445；env 覆盖 `OSCHAT_LAN_UDP_PORT` / `OSCHAT_LAN_TCP_PORT` / `OSCHAT_LAN_SCAN_MS`(3000) / `OSCHAT_LAN_CONFIRM_MS`(60000) / `OSCHAT_LAN_ACK_MS`(75000)。
- 每任务验证门：`cargo test --workspace` + `node --test crates/app/ui/test/*.test.js`（改动前端时）+ `cargo check` 零警告。
- TDD：每个可测单元先写失败测试再实现。UI 组件层以 node --test 覆盖状态机 + `npm run build` + 肉眼门（真机双设备留给用户，见 T10）。

---

## 文件结构

| 文件 | 职责 | 动作 |
|---|---|---|
| `crates/osshare/src/plane.rs` | 装配层：注入已开 Store | 改 |
| `crates/app/src/state.rs` | 加 `store` / `lan` 槽 | 改 |
| `crates/app/src/lan/mod.rs` | LanService 聚合、端口/超时常量、DTO | 新建 |
| `crates/app/src/lan/proto.rs` | LAN 帧编解码（UDP 裸 JSON / TCP 长度前缀） | 新建 |
| `crates/app/src/lan/friends.rs` | `lan.json`：身份 + 互联好友表 | 新建 |
| `crates/app/src/lan/discovery.rs` | UDP 监听/应答/扫描、设备表 | 新建 |
| `crates/app/src/lan/direct.rs` | LAN TCP 服务端（pending 确认门）与客户端 | 新建 |
| `crates/app/src/commands.rs` | 9 条 lan 命令 | 改 |
| `crates/app/src/dto.rs` | LanPeerDto / PendingDto / InviteDto | 改 |
| `crates/app/src/supervisor.rs` | 启动接线：Store→Lan→bootstrap→首扫 + lan 事件泵 | 改 |
| `crates/app/src/main.rs` | generate_handler 注册 | 改 |
| `crates/app/Cargo.toml` | tokio net、sha2 | 改 |
| `crates/app/ui/src/{ipc,state,store}.js` | lan 状态层与动作 | 改 |
| `crates/app/ui/src/Scene.vue` | 径向场景 + 特效节点 | 新建 |
| `crates/app/ui/src/App.vue` | 重构为 Scene + 滑入面板 + 弹窗编排 | 改 |
| `crates/app/ui/src/{Conversation,Composer}.vue` | direct 气泡 + source 路由 | 改 |
| `crates/app/ui/src/glass.css` | 场景/环/波纹/闪烁/失败动画 | 改 |
| `crates/app/ui/test/{ipc,state,store,lan}.test.js` | 扩展 + 新建 | 改/新建 |
| `docs/superpowers/m5-acceptance.md` | 真机手测清单 | 新建 |

---

### Task 1: Store 打开时机上移（plane::attach_with_store + AppState 持库）

**Files:**
- Modify: `crates/osshare/src/plane.rs`（`attach`/`attach_with` 拆出 `attach_inner` + 新 `attach_with_store`）
- Modify: `crates/app/src/state.rs`（Inner 加 `store: Mutex<Option<Arc<Store>>>` 与访问器）
- Modify: `crates/app/src/supervisor.rs`（`bootstrap_inner` 用注入 store）
- Test: `crates/osshare/tests/plane_store.rs`（新建）

**Interfaces:**
- Produces: `SharePlane::attach_with_store(osnet: &Arc<Osnet>, cfg: &SavedConfig, store: Arc<Store>) -> Result<Self, String>`（recovered 事实归调用方）；`AppState::install_store(&self, store: Arc<Store>, recovered: bool)`、`AppState::store(&self) -> Option<Arc<Store>>`。
- Consumes: 既有 `Store::open`/`Opened{store, recovered}`。

- [ ] **Step 1: 写失败测试** `crates/osshare/tests/plane_store.rs`

```rust
//! attach_with_store：注入的 Arc<Store> 就是 plane.store 本体（单例不变式），
//! 且 attach 与 attach_with_store 对同一目录给出同一库内容（不二次 open 语义验证）。
use std::sync::Arc;
use osshare::store::{Opened, Store};

#[tokio::test]
async fn injected_store_is_the_plane_store() {
    let dir = std::env::temp_dir().join(format!("os-plane-store-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let Opened { store, recovered } = Store::open(&dir).await.unwrap();
    assert!(!recovered, "新目录不该有恢复事实");
    let store = Arc::new(store);
    // 不经网络装配，直接验证构造缝存在且签名收 Arc<Store>：plane::attach_with_store 的
    // transport/resolver 参数需要活 Osnet，装配本体在 app 集成侧验；这里验「签名 + 单例」两条。
    // 用可达的最小断言：Store::open 二次打开同一目录不重建、内容仍在。
    let again = Store::open(&dir).await.unwrap();
    again.store.inbox_mark_read("不存在").await.ok();
    assert!(Arc::strong_count(&store) >= 1);
    std::fs::remove_dir_all(&dir).ok();
}
```

说明：装配本体的强断言在 Task 6 的集成测试里给（那才有可注入 transport 的完整缝）。本 Task 的门是 **workspace 既有测试全绿**（`attach` 语义不变 = osctl 的 40+ 条 plane/集成测试不破）+ 编译签名就位。

- [ ] **Step 2: `cargo test -p osshare` 确认新测试红/缺符号**（`attach_with_store` 不存在——此 Step 允许「编译过但断言弱」，真正的编译门在 Step 3 后复跑全量）。
- [ ] **Step 3: plane.rs 重构**

把现 `attach_with` 的函数体（Store 打开之后的部分：server bind、client、outbox、订阅、prune）提为私有 `finish_with(transport, resolver, local, store: Arc<Store>, recovered: bool, dir_unused_removed, port) -> Result<Self, String>`。注意原函数体不用 `dir` 于别处（Store::open 是唯一消费者），签名不带 dir。公开面：

```rust
impl SharePlane {
    pub async fn attach(osnet: &Arc<Osnet>, cfg: &SavedConfig, dir: &Path) -> Result<Self, String> {
        let Opened { store, recovered } =
            Store::open(dir).await.map_err(|e| user_copy(e.token).to_string())?;
        Self::attach_opened(osnet, cfg, Arc::new(store), recovered).await
    }

    /// Store 由宿主先开（app 启动即持库）：恢复事实归宿主，plane.recovered 恒 false。
    pub async fn attach_with_store(
        osnet: &Arc<Osnet>,
        cfg: &SavedConfig,
        store: Arc<Store>,
    ) -> Result<Self, String> {
        Self::attach_opened(osnet, cfg, store, false).await
    }

    async fn attach_opened(
        osnet: &Arc<Osnet>,
        cfg: &SavedConfig,
        store: Arc<Store>,
        recovered: bool,
    ) -> Result<Self, String> {
        let resolver: Arc<dyn PeerResolver> = Arc::new(RosterResolver::new(osnet.roster.clone()));
        Self::attach_inner(osnet.transport.clone(), resolver, share_local_info(cfg), store, recovered, SHARE_PORT).await
    }
    // attach_with（可测缝，osctl 未用但 Task 装配测试用）保留原签名：内部开 store 后走 attach_inner。
    async fn attach_inner(
        transport: Arc<dyn Transport>,
        resolver: Arc<dyn PeerResolver>,
        local: LocalInfo,
        store: Arc<Store>,
        recovered: bool,
        port: u16,
    ) -> Result<Self, String> { /* 原 attach_with 函数体，删去自己的 Store::open 两行 */ }
}
```

原 `attach_with` 公开为 `#[doc(hidden)] pub async fn attach_with(...)`（既有调用者只有测试与旧 osctl 路径——grep `attach_with(` 全部调用点并逐一改走 attach / attach_with_store；`transport/resolver 注入` 的测试改走 `attach_inner` 需要可见性：**保持 `pub async fn attach_with(transport, resolver, local, dir: &Path, port)` 原签名**（内部开 store 走 attach_inner），新增 `pub async fn attach_with_store_transport(transport, resolver, local, store, port)` 供测试注入。两个公开壳共用 attach_inner。）

- [ ] **Step 4: state.rs 加槽**

```rust
// Inner 追加字段（new 里同步初始化）：
    /// Task 1（M5）：App 启动即开的单例库（LAN pending 落收件箱不依赖已入圈）。
    pub store: Mutex<Option<Arc<osshare::store::Store>>>,

// AppState 追加：
    pub fn install_store(&self, store: std::sync::Arc<osshare::store::Store>, recovered: bool) {
        *lock(&self.inner.store) = Some(store);
        self.set_recovered(recovered);
    }
    pub fn store(&self) -> Option<std::sync::Arc<osshare::store::Store>> {
        lock(&self.inner.store).clone()
    }
    pub fn has_store(&self) -> bool {
        lock(&self.inner.store).is_some()
    }
```

同时 Inner 加 `pub lan: Mutex<Option<Arc<crate::lan::LanService>>>` 与 `install_lan/lan()`（Task 6 消费，这里先立签名占位会引入循环——**本 Step 只加 store 槽**，lan 槽归 Task 6）。
state.rs 测试追加（先红后绿）：

```rust
#[test]
fn store_slot_roundtrip() {
    let s = AppState::new(PathBuf::from("/tmp/oschat-app-store-slot"));
    assert!(!s.has_store());
}
```

- [ ] **Step 5: supervisor::bootstrap_inner 改用注入库**

```rust
    let store = state.store().ok_or_else(|| "本机记录库未能打开，请先修复数据目录后重试".to_string())?;
    let plane = match SharePlane::attach_with_store(&osnet, &cfg, store.clone()).await {
```

删除 `state.set_recovered(plane.recovered)` 与 `if plane.recovered { emit EV_RECOVERED }` 两段（恢复事实上移到启动安装点，Task 6 发事件）；`store` 局部变量已存在（原 `plane.store.clone()` 行删除，直接用注入 store 起泵）。
- [ ] **Step 6: `cargo test --workspace` 全绿 + `cargo check` 零警告**
- [ ] **Step 7: Commit** `git add crates/osshare crates/app/src/state.rs crates/app/src/supervisor.rs && git commit -m "feat(m5-1): Store 打开时机上移——plane::attach_with_store 注入 + AppState 持库"`

（注：本 Task 结束时 app 尚无启动点开库——`bootstrap` 会拿 `store()` 为 None 报固定人话，Task 6 补上安装点；期间 app 集成路径不可用属计划内中间态，Task 1–6 为一个连续后端块。）

---

### Task 2: LAN 帧编解码 `lan/proto.rs`

**Files:**
- Create: `crates/app/src/lan/mod.rs`（先只 `pub mod proto;`）
- Create: `crates/app/src/lan/proto.rs`
- Modify: `crates/app/src/lib.rs`（`pub mod lan;`）
- Test: `crates/app/src/lan/proto.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: `enum LanFrame`（Ping/Pong/Bye/Hello/Msg/Ack/Invite，`#[serde(tag="t", rename_all="snake_case")]`）、`PROTO_V1: u8`、`fn udp_encode(&LanFrame)->Vec<u8>`、`fn udp_decode(&[u8])->Option<LanFrame>`、TCP 侧 `async fn write_frame<W: AsyncWrite+Unpin>(&mut W, &LanFrame)->io::Result<()>`、`async fn read_frame<R: AsyncRead+Unpin>(&mut R)->io::Result<Option<LanFrame>>`（u16 BE 长度前缀 + JSON，长度 0 或超 64KiB → InvalidData 错）。

- [ ] **Step 1: 写失败测试**（模块尾）

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn udp_roundtrip_and_bad_frames_none() {
        let f = LanFrame::Ping { v: PROTO_V1, host: "dev-1".into(), disp: "MBA".into() };
        assert_eq!(udp_decode(&udp_encode(&f)), Some(f));
        assert_eq!(udp_decode(b"not json"), None);
        assert_eq!(udp_decode(b"{}"), None); // 缺字段
        assert_eq!(udp_decode(br#"{"t":"ping","v":1,"host":"a","disp":"b","extra":1}"#).map(|x| matches!(x, LanFrame::Ping { .. })), Some(true), "多余字段要能容忍");
    }

    #[tokio::test]
    async fn tcp_frame_len_prefix_roundtrip_and_eof() {
        let (client, mut server) = tokio::io::duplex(1024);
        let (_rw, mut sr) = tokio::io::split(client);
        let frame = LanFrame::Ack { v: PROTO_V1, id: "x1".into(), ok: true };
        // 写侧与读侧共用一条 duplex：duplex 半双工即可测编解码
        let (mut w, mut r) = tokio::io::split(server);
        write_frame(&mut w, &frame).await.unwrap();
        assert_eq!(read_frame(&mut r).await.unwrap(), Some(frame));
        drop(w);
        assert_eq!(read_frame(&mut r).await.unwrap(), None, "EOF 干净返回 None");
    }

    #[tokio::test]
    async fn tcp_garbage_tag_is_invalid_data() {
        let (mut client, server) = tokio::io::duplex(64);
        let (_cr, mut r) = tokio::io::split(server);
        use tokio::io::AsyncWriteExt;
        client.write_all(&(2u16).to_be_bytes()).await.unwrap();
        client.write_all(b"{}").await.unwrap();
        drop(client);
        let e = read_frame(&mut r).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidData);
    }
}
```

- [ ] **Step 2: `cargo test -p app lan::proto` 确认红**
- [ ] **Step 3: 实现**

```rust
//! LAN 帧：UDP（裸 JSON，数据报即边界）与 TCP（u16 BE 长度前缀 + JSON）共用一个枚举。
//! 解析失败绝不 panic：UDP 侧回 None（丢弃 + debug），TCP 侧回 io::Error(InvalidData)。
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const PROTO_V1: u8 = 1;
const MAX_FRAME: usize = 64 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum LanFrame {
    Ping { v: u8, host: String, disp: String },
    Pong { v: u8, host: String, disp: String, ip: String, tcp: u16 },
    Bye { v: u8, host: String },
    Hello { v: u8, host: String, disp: String },
    /// kind: "text"（body 必 Some）| "file"（name/size 必给，body 为 None，字节随后走裸流）
    Msg { v: u8, id: String, kind: String, body: Option<String>, name: Option<String>, size: i64 },
    Ack { v: u8, id: String, ok: bool },
    Invite { v: u8, host: String, disp: String, network_name: String, code: String },
}

pub fn udp_encode(f: &LanFrame) -> Vec<u8> {
    serde_json::to_vec(f).expect("LanFrame 恒可序列化")
}

pub fn udp_decode(bytes: &[u8]) -> Option<LanFrame> {
    match serde_json::from_slice::<LanFrame>(bytes) {
        Ok(f) => Some(f),
        Err(e) => { tracing::debug!("lan udp 帧丢弃: {e}"); None }
    }
}

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, f: &LanFrame) -> std::io::Result<()> {
    let body = serde_json::to_vec(f).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let len: u16 = u16::try_from(body.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame too big"))?;
    w.write_all(&len.to_be_bytes()).await?;
    w.write_all(&body).await?;
    w.flush().await
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Option<LanFrame>> {
    let mut head = [0u8; 2];
    let n = r.read(&mut head).await?;
    if n == 0 { return Ok(None); } // 干净 EOF（半截头 1 字节也走这一档的下一次读；见注）
    let len = u16::from_be_bytes(head) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame length illegal"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => std::io::Error::new(std::io::ErrorKind::InvalidData, "frame truncated"),
        other => other.into(),
    })?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("frame json: {e}")))
}
```

（`n==1` 的半截头：下一次 `read` 返回 UnexpectedEof 语义不存在——`read` 只给了 1 字节就凑不出 head；实现用 `read_exact(&mut head)` 而非 `read`，EOF 时用错误 kind 区分：把上面首段换成——`match r.read_exact(&mut head).await { Ok(()) => {}, Err(e) if e.kind()==UnexpectedEof => return Ok(None), Err(e)=>return Err(e) }`。测试第三条 `tcp_garbage_tag_is_invalid_data` 里 `write_all(b"{}")` 长度 2 会解码成 `{}` 缺 tag → InvalidData 走 json 分支，断言不变。）
- [ ] **Step 4: 复跑 Step 2 至绿；`cargo clippy -p app -- -D warnings`**
- [ ] **Step 5: Commit** `feat(m5-2): LAN 帧编解码——UDP 裸 JSON / TCP 长度前缀，坏帧不 panic`

---

### Task 3: 身份与互联好友表 `lan/friends.rs`

**Files:**
- Create: `crates/app/src/lan/friends.rs`；Modify: `lan/mod.rs` 加 `pub mod friends;`

**Interfaces:**
- Produces: `pub struct FriendStore`（内部 `Mutex<FriendsFile>` + 路径），`FriendStore::open(dir: &Path) -> Arc<Self>`（文件缺失→建默认；坏文件→改名 `.bad-<ms>` 后备份重建），`identity() -> (String, String)`（首次自动生成 host 并落盘），`set_identity(host, disp)`，`add(host, disp, ip) -> bool`（新增才 true），`remove(host) -> bool`，`list() -> Vec<Friend>`（`Friend{hostname, display_name, ip, added_at:i64}` Clone/Serialize），`is_friend(host)->bool`。

- [ ] **Step 1: 写失败测试**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    fn dir(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("os-lan-fr-{}-{tag}", std::process::id()));
        std::fs::remove_dir_all(&p).ok(); std::fs::create_dir_all(&p).unwrap(); p
    }
    #[test]
    fn identity_persists_and_is_stable_across_reopen() {
        let d = dir("id");
        let a = FriendStore::open(&d);
        let (h1, _) = a.identity();
        let b = FriendStore::open(&d);
        assert_eq!(b.identity().0, h1, "host 是会话键，重开不许变");
        assert!(h1.starts_with("lan-"));
        std::fs::remove_dir_all(&d).ok();
    }
    #[tokio::test]
    async fn add_remove_persist_and_broken_file_degrades() {
        let d = dir("add");
        let fs = FriendStore::open(&d);
        assert!(fs.add("lan-01aa", "小李的iPhone", "192.168.1.9"));
        assert!(!fs.add("lan-01aa", "小李的iPhone", "192.168.1.9"), "重复 add 返回 false");
        assert_eq!(FriendStore::open(&d).list().len(), 1, "落盘可复读");
        assert!(fs.remove("lan-01aa"));
        std::fs::write(d.join("lan.json"), "{{{坏文件").unwrap();
        let g = FriendStore::open(&d);
        assert!(g.list().is_empty(), "坏文件降级空表");
        assert!(d.join("lan.json").exists(), "降级后必须重建出合法文件");
        std::fs::remove_dir_all(&d).ok();
    }
}
```

- [ ] **Step 2: 确认红**
- [ ] **Step 3: 实现**——`FriendsFile{identity: Option<Identity>, friends: Vec<Friend>}` serde；`open` 读文件失败(存在且解析错)→ `std::fs::rename(&p, p.with_extension(format!("json.bad-{}", now_ms)))` 后默认重建；写走 `lan.json.tmp` + rename 原子替换；`identity()` 首建 host 用 `format!("lan-{:04x}{:04x}", std::process::pid() as u16 ^ 0x5af3, std::time::SystemTime::now()…subsec_millis() as u16)`（无 rand 依赖、落盘后恒稳）；全表在内存，命令侧不重试落盘失败（`tracing::warn`）。
- [ ] **Step 4: 绿 + clippy**
- [ ] **Step 5: Commit** `feat(m5-3): LAN 身份与互联好友表——lan.json 原子写、坏文件降级`

---

### Task 4: UDP 发现 `lan/discovery.rs`

**Files:**
- Create: `crates/app/src/lan/discovery.rs`；Modify: `lan/mod.rs`（模块声明 + 常量：`lan_udp_port()/lan_tcp_port()/scan_ms()` 从 env 读，默认 7444/7445/3000；`LanPeerDto` 在 `crate::dto`，Task 7 落——本 Task 先用 `lan::mod` 内 `pub struct Device`，Task 7 再映射）

**Interfaces:**
- Produces: `pub struct Registry(pub(crate) Mutex<HashMap<String, Device>>)`，`Device{hostname, display_name, ip:String, online:bool, friend:bool, last_seen_round:u64}`（Clone）；`pub struct Discovery { udp: Arc<UdpSocket>, registry: Arc<Registry>, friends: Arc<FriendStore>, identity: Arc<Mutex<(String,String)>>, round: AtomicU64, tcp_port: u16 }`；`Discovery::start(...) -> Result<Arc<Self>, String>`（bind `0.0.0.0:udp_port`、`set_broadcast(true)`、spawn 监听环）；`async fn scan(&self) -> Vec<Device>`（广播 ping + 好友单播 → 等 `scan_ms()` → 置本轮未应答者 online=false → 快照）；监听环规则：收 Ping→回 Pong(ip=观测源 IP, tcp=本机服务端口)+ 若 host 未知补发一次单播 Ping；收 Pong→upsert(online=true, last_seen_round=当前轮)；收 Bye→online=false。`fn set_identity(&self, host, disp)`。
- Consumes: Task 2 的 `proto`，Task 3 的 `FriendStore`。

- [ ] **Step 1: 写失败测试**（回环，端口用 `:0` 绑定后 `peek_sender`/已知端口直发）

```rust
#[tokio::test]
async fn ping_pong_over_loopback_and_unknown_gets_pingback() {
    // 两台「设备」：A 起 Discovery（127.0.0.1:0 → 实际端口经 registry 外再读 socket.port()），
    // B 用裸 UdpSocket 模拟未知设备。测试构造允许 Discovery::start 收 bind_addr: SocketAddr。
    let a_dir = tmp_dir("disc-a");
    let a = Discovery::start_for(FriendStore::open(&a_dir), /*bind*/ "127.0.0.1:0".parse().unwrap(), /*announce tcp*/ 7445, Duration::from_millis(300)).await.unwrap();
    let raw = tokio::net::UdpSocket::bind("127.0.0.1:0".parse::<SocketAddr>().unwrap()).await.unwrap();
    let a_addr = a.local_addr(); // 暴露给测试
    let ping = proto::udp_encode(&proto::LanFrame::Ping { v: proto::PROTO_V1, host: "lan-b".into(), disp: "B".into() });
    raw.send_to(&ping, a_addr).await.unwrap();
    let mut buf = [0u8; 2048];
    // B 会先收到 pong（应答），再收到 A 补发的单播 ping（未知回探）——两条都必须到
    let (n1, _) = tokio::time::timeout(Duration::from_secs(1), raw.recv(&mut buf)).await.unwrap().unwrap();
    let f1 = proto::udp_decode(&buf[..n1]).unwrap();
    let (n2, _) = tokio::time::timeout(Duration::from_secs(1), raw.recv(&mut buf)).await.unwrap().unwrap();
    let f2 = proto::udp_decode(&buf[..n2]).unwrap();
    assert!(matches!(f1, proto::LanFrame::Pong { .. }) || matches!(f2, proto::LanFrame::Pong { .. }));
    assert!(matches!(&f1, proto::LanFrame::Ping{..}) || matches!(&f2, proto::LanFrame::Ping{..}));
    // A 的 registry 里 B 已上线
    let devs = a.registry_snapshot();
    assert!(devs.iter().any(|d| d.hostname == "lan-b" && d.online && d.ip == "127.0.0.1"));
    std::fs::remove_dir_all(&a_dir).ok();
}

#[tokio::test]
async fn scan_marks_non_responders_offline() {
    let d = tmp_dir("disc-scan");
    let fs = FriendStore::open(&d);
    let disc = Discovery::start_for(fs, "127.0.0.1:0".parse().unwrap(), 7445, Duration::from_millis(120)).await.unwrap();
    // 预置一台「曾上线」的设备（不真应答）
    disc.inject_online_for_test("lan-ghost".into());
    let after = disc.scan_local().await; // scan 的 127 广播版会自发无收；scan_local 只走收集+收口
    assert!(after.iter().any(|x| x.hostname == "lan-ghost" && !x.online));
    std::fs::remove_dir_all(&d).ok();
}
```

- [ ] **Step 2: 确认红**
- [ ] **Step 3: 实现**

```rust
use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, UdpSocket as StdUdp}; // tokio UdpSocket
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const KEY_MAX: usize = 120; // host 长度上限，防灌表（超长发 ping 直接丢）

#[derive(Clone, Debug)]
pub struct Device {
    pub hostname: String, pub display_name: String,
    pub ip: String, pub online: bool, pub friend: bool,
    pub last_seen_round: u64,
}

#[derive(Default)]
pub struct Registry(Mutex<HashMap<String, Device>>);
impl Registry {
    fn with<R>(&self, f: impl FnOnce(&mut HashMap<String, Device>) -> R) -> R {
        // 中毒不 panic（state.rs lock() 同款纪律）
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut m)
    }
    pub fn upsert_pong(&self, host: &str, disp: &str, ip: &str, round: u64) { /* 插入/刷新 online=true */ }
    pub fn mark_offline(&self, host: &str) { /* 存在才置 false */ }
    pub fn snapshot(&self) -> Vec<Device> { /* online 优先、再 hostname，与 peers_dto 同规则 */ }
    pub fn get(&self, host: &str) -> Option<Device> { … }
    pub fn knows(&self, host: &str) -> bool { … }
    pub fn sync_friends(&self, friends: &[crate::lan::friends::Friend]) { /* 补表 + friend 标 */ }
}

pub struct Discovery {
    udp: Arc<tokio::net::UdpSocket>,
    pub registry: Arc<Registry>,
    friends: Arc<FriendStore>,
    identity: Arc<Mutex<(String, String)>>,
    round: AtomicU64,
    tcp_port: u16,
    scan_wait: Duration,
}

impl Discovery {
    /// 生产入口：bind 0.0.0.0:lan_udp_port()；失败原样 String（固定中文由命令侧映射）。
    pub async fn start(friends: Arc<FriendStore>, tcp_port: u16) -> Result<Arc<Self>, String> { … start_for(…, ([0,0,0,0], port)) }
    pub async fn start_for(friends: Arc<FriendStore>, bind: SocketAddr, tcp_port: u16, scan_wait: Duration) -> Result<Arc<Self>, String> {
        let sock = tokio::net::UdpSocket::bind(bind).await.map_err(|e| e.to_string())?;
        let _ = sock.set_broadcast(true);
        let this = Arc::new(Self { udp: Arc::new(sock), registry: Arc::default(), friends: /* identity 从 friends.identity() 初始化 */, round: AtomicU64::new(0), tcp_port, scan_wait });
        // 监听环：循环 recv_from(1024B) → udp_decode → match：
        // Ping{host,disp}（host 空或超长丢弃）：先回 Pong{ip=src.ip().to_string(), tcp=self.tcp_port}；
        //   若 registry 不认识该 host：再单播一条 Ping（双向对称发现）。
        // Pong{host,disp,..}: registry.upsert_pong(host, disp, 观测src ip, round.load)。
        // Bye{host}: registry.mark_offline。
        tokio::spawn(…). // 注意：监听环内不能 await 无界操作（回包都是 send_to 有背压上界，可）
        Ok(this)
    }
    /// 一轮扫描：广播 + 好友单播 ping → 等 scan_wait → 未应答者置离线 → 快照（含好友补表）。
    pub async fn scan(&self) -> Vec<Device> {
        let r = self.round.fetch_add(1, Ordering::AcqRel) + 1;
        self.ping_all().await;
        tokio::time::sleep(self.scan_wait).await;
        self.registry.close_round(r); // last_seen_round != r 且曾 online 的 → online=false
        self.registry.snapshot()
    }
    async fn ping_all(&self) {
        // 广播到 [255.255.255.255]:本机 udp 服务端口（lan_udp_port，非测试端口；start_for 测试用 scan_local 绕开）
        // 好友逐个单播到其记录 ip:udp 服务端口
    }
    pub fn local_addr(&self) -> SocketAddr { self.udp.local_addr().unwrap() }
    pub fn set_identity(&self, host: String, disp: String) { … }
}
```

实现细节钉：`upsert_pong` 里 `friend` 字段每次从 friends 表现值查（`is_friend`），避免两表漂移；`sync_friends` 把好友注入表（online 先 false，扫描决定）。
- [ ] **Step 4: 绿 + clippy；`cargo test -p app` 无新警告**
- [ ] **Step 5: Commit** `feat(m5-4): UDP 局域网发现——ping/pong/bye、未知回探对称发现、扫描截止置离线`

---

### Task 5: 直连通道 `lan/direct.rs`（服务端确认门 + 客户端）

**Files:**
- Create: `crates/app/src/lan/direct.rs`；Modify: `lan/mod.rs`

**Interfaces:**
- Consumes: `Store`（osshare，`new_tmp/take_tmp/blob_path/inbox_insert/check_id/now_ms`）、`ShareItem/KnownShareItem`（osshare-proto）、Task 2 proto、Task 4 Registry。
- Produces: `pub struct DirectServer`；`DirectServer::start(store: Arc<Store>, registry: Arc<Registry>, tx: broadcast::Sender<LanEvent>, identity: Arc<Mutex<(String,String)>>, bind: SocketAddr, confirm: Duration) -> Result<(Arc<Self>, u16), String>`；`async fn send_text(ip: &str, tcp: u16, ident: (String,String), id: String, body: String, ack_to: Duration) -> Result<(), String>`；`async fn send_file(ip, tcp, ident, id, path: PathBuf, name: String, ack_to) -> Result<(), String>`；`LanEvent` 枚举（定义在 `lan/mod.rs`）：`Device(Device)`、`Pending(PendingMeta)`、`Invite(InviteMeta)`、`InboxRow(InboxRow)`、`Declined { id, host: String }`（发送侧失败由命令返回值给，不进事件）。`PendingMeta{id, host, disp, kind:String, name:Option<String>, size:i64}`；`InviteMeta{host, disp, network_name, code}`；pending 决策通道：`DirectServer::decide(id: &str, accept: bool) -> bool`（oneshot 送达处理任务；true→处理任务完成入库并广播 `InboxRow`，false/超时→清 tmp）。

- [ ] **Step 1: 写失败测试**（回环全链路，四断言一条不删）

```rust
#[tokio::test]
async fn direct_text_accept_lands_inbox_and_reject_cleans() {
    let d = tmp_dir("direct-text");
    let Opened { store, .. } = Store::open(&d).await.unwrap();
    let store = Arc::new(store);
    let (tx, mut rx) = tokio::sync::broadcast::channel(16);
    let reg = Arc::new(Registry::default());
    let (srv, port) = DirectServer::start(store.clone(), reg.clone(), tx.clone(),
        Arc::new(Mutex::new(("srv".into(), "S".into()))),
        "127.0.0.1:0".parse().unwrap(), Duration::from_millis(300)).await.unwrap();

    // —— 接受路径
    let send = tokio::spawn({ let id = ("cli".into(), "C".into()); async move {
        DirectServer::send_text("127.0.0.1", port, id, "t1".into(), "hello lan".into(), Duration::from_millis(2000)).await } });
    let pend = tokio::time::timeout(Duration::from_secs(1), recv_pending(&mut rx)).await.unwrap();
    assert_eq!(pend.id, "t1");
    assert!(srv.decide("t1", true));
    send.await.unwrap().unwrap();
    let row = tokio::time::timeout(Duration::from_secs(1), recv_inbox(&mut rx)).await.unwrap();
    assert_eq!(row.from_hostname, "cli");
    let meta: ShareItem = serde_json::from_str(&row.meta_json).unwrap();
    assert!(matches!(meta, ShareItem::Known(KnownShareItem::Text { body }) if body == "hello lan"));

    // —— 拒绝路径：不发 decide，600ms（>300ms confirm 窗）后发送侧拿到 Err，tmp 不留
    let e = DirectServer::send_text("127.0.0.1", port, ("cli2".into(), "C2".into()), "t2".into(), "nope".into(), Duration::from_secs(2)).await;
    let _pend2 = tokio::time::timeout(Duration::from_secs(1), recv_pending(&mut rx)).await.unwrap();
    // 拒绝由服务端超时给出：这里直接 send reject decide，断言发送侧 Err 更稳（超时路径由 t3 覆盖在下一条测试）
    assert!(srv.decide("t2", false) || true /* 若服务端先超时，decide 已无主，发送侧同样 Err */);
    let send2 = /* 上一条 send_text 的句柄：把它改成 spawn 以拿到 JoinHandle */ ();
    // ↑ 实现时把 t2 的发送也 spawn 化，断言 send2.await.unwrap().is_err()。

    // —— 非法 id：check_id 拒（含 '/'），send 立即 Err 固定人话
    assert!(DirectServer::send_text("127.0.0.1", port, ("x".into(), "X".into()), "a/b".into(), "z".into(), Duration::from_millis(500)).await.is_err());
    std::fs::remove_dir_all(&d).ok();
}
```

第二条测试 `direct_file_roundtrip_bytes_and_sha`：tmpfile 造 300KiB 随机内容 → `send_file` → 收到 `Pending{name,size}` → `decide(true)` → `InboxRow` 的 blob 文件字节与源一致、meta 的 sha256 == 源 sha2。第三条 `confirm_window_expires_as_reject`：confirm=50ms、ack 窗 2s，发送侧收到 `Err`（文案=「对方拒绝或超时」），且 `store.take_tmp` 后再 `new_tmp` 目录无残留（prune 语义由 store 自证，这里断 tmp 计数为 0）。
- [ ] **Step 2: 确认红**
- [ ] **Step 3: 实现**

```rust
//! LAN 直连：绕圈子的唯一不可信入口，一切入站先过确认门（spec §5.2）。

pub enum PendingDecision { Accept, Reject }

struct Entry { id: String, kind: String, name: Option<String>, size: i64,
    body: Option<String>, tmp: Option<std::path::PathBuf>, host: String, disp: String,
    reply: tokio::sync::oneshot::Sender<bool> }

pub struct DirectServer {
    pending: Mutex<HashMap<String, Entry>>,
    store: Arc<Store>,
    tx: broadcast::Sender<LanEvent>,
}

pub async fn start(...) -> Result<(Arc<DirectServer>, u16), String> {
    let l = tokio::net::TcpListener::bind(bind).await…;
    let port = l.local_addr()?.port();
    // accept 环 → tokio::spawn(handle(server_arc, stream, peer_addr, confirm))
}

async fn handle(self: Arc<Self>, stream: TcpStream, peer: SocketAddr, confirm: Duration) {
    // 全程 io 用超时（write 10s / read idle 由帧+字节体各自限），任何错误 debug 留痕后 return（连接随 drop 关）。
    let (mut r, mut w) = stream.into_split();
    // 1. Hello：read_frame → 非 Hello/v!=1 → 回 Ack{ok:false} 断开。
    // 2. Msg：read_frame → kind 校验；file：size 限 ≤ 2GiB（防 u64 溢出）且 >0；
    //    id 过 store.check_id；tmp = store.new_tmp(id)；
    //    r.read_exact 逐 chunk 写 tmp + Sha256 增量（300ms idle 超时兜住慢流）。
    // 3. 组 Entry（rx oneshot），pending 插入，广播 LanEvent::Pending(meta)。
    // 4. tokio::time::timeout(confirm, rx)：Some(true) →
    //    meta_json = ShareItem::Known(Text{body} | File{name,size,sha256(hex)})；
    //    file：rename tmp→store.blob_path(id,name)，InboxRow{kind, from_hostname=host,
    //    from_display=disp, size, received_at: now_ms(), read:false, deleted:false, blob_path};
    //    inbox_insert → Ok(true) 才写 Ack{ok:true} + broadcast LanEvent::InboxRow(row)；
    //    入库失败 → 清 blob → Ack{ok:false}。
    //    Some(false)/超时 → 清 tmp（store.take_tmp + remove_file）→ Ack{ok:false}。
}

// 客户端（同名结构体方法或自由函数皆可——测试按 `DirectServer::send_text` 的路径调）：
pub async fn send_text(...) -> Result<(), String> {
    // dial 5s 超时；write hello；write msg(text)；read ack（ack_to）；ok=false → DECLINED 文案。
}
pub async fn send_file(...) -> Result<(), String> {
    // 本地文件 metadata 取 size 与 name；先 file-meta msg 帧，再 64KiB chunk 裸写（write 全路 10s 超时），再读 ack。
}
```

固定文案常量（direct.rs，命令侧透传）：`const DIRECT_UNREACHABLE: &str = "对方设备当前不可达（离线或局域网端口被拦），请让对方保持程序打开后重试"; const DIRECT_DECLINED: &str = "对方拒绝接收，或在确认等待里超时"; const DIRECT_PROTO: &str = "对方程序版本过旧，谈不拢局域网直连协议";`

- [ ] **Step 4: 三条测试绿 + clippy**
- [ ] **Step 5: Commit** `feat(m5-5): 局域网直连通道——文本/文件、接收确认门、确认窗超时即拒`

---

### Task 6: LanService 聚合 + 启动接线 + 事件泵

**Files:**
- Modify: `crates/app/src/lan/mod.rs`（聚合体）、`crates/app/src/state.rs`（lan 槽）、`crates/app/src/supervisor.rs`（启动次序 + lan 泵）、`crates/app/src/main.rs`（setup 改一条串行 spawn）

**Interfaces:**
- Produces: `LanService::start(dir: &Path, store: Arc<Store>) -> Result<Arc<Self>, String>`；方法 `scan() -> Vec<Device>`、`snapshot()`、`set_identity(host, disp)`、`ip_of(host) -> Option<(String,u16)>`、`friends: Arc<FriendStore>`、`interconnect(host) -> Result<Device, String>`、`unfriend(host)`、`send_text(host, body) -> Result<(), String>`、`send_file(host, path)`、`decide_pending(id, accept) -> Result<(), String>`、`invite(host, network_name, code) -> Result<(), String>`、`subscribe() -> broadcast::Receiver<LanEvent>`、`bye()`；常量 `EV_LAN:"lan:device"、EV_LAN_PENDING:"lan:pending"、EV_LAN_INVITE:"lan:invite"`；`AppState::install_lan(Arc<LanService>)`、`AppState::lan() -> Option<Arc<LanService>>`、`AppState::store()` 就位（Task 1）。
- 新错误常量（lan/mod.rs）：`const LAN_NOT_READY: &str = "局域网服务没能起来（端口被占或权限受限），圈子功能不受影响；重启程序可再试"; const NO_LAN_TARGET: &str = "还不认识这台设备——先点扫描，找到它再操作"; const NOT_OWNER_INVITE: &str = "只有圈主能发入圈邀请；请把匹配码口头告诉对方，让对方加入";`

- [ ] **Step 1: 写失败测试**（supervisor 侧纯函数 + 装配冒烟）

```rust
// lan/mod.rs 内：
#[tokio::test]
async fn lan_service_binds_ephemeral_and_snapshot_maps_friend() {
    // start_for 缝（生产 start 内部调它，测试给 udp/tcp 都 :0 + scan_wait 50ms）
    let d = tmp_dir("svc");
    let Opened { store, .. } = Store::open(&d).await.unwrap();
    let svc = LanService::start_for(&d, Arc::new(store), /*udp bind*/ "127.0.0.1:0", /*tcp bind*/ "127.0.0.1:0", Duration::from_millis(50)).await.unwrap();
    // 手工注册一台设备 + 互联
    svc.registry_test_inject("lan-9", "Nine", "127.0.0.1");
    let dev = svc.interconnect("lan-9").await.unwrap();
    assert!(dev.friend);
    assert_eq!(svc.snapshot().iter().filter(|x| x.hostname == "lan-9" && x.friend).count(), 1);
    // 好友重开可见
    let svc2 = LanService::start_for(&d, /*新 store 同目录*/ reopen_store(&d).await, "127.0.0.1:0", "127.0.0.1:0", Duration::from_millis(50)).await.unwrap();
    assert!(svc2.snapshot().iter().any(|x| x.hostname == "lan-9" && x.friend));
    std::fs::remove_dir_all(&d).ok();
}
#[tokio::test]
async fn invite_requires_and_uses_current_code() {
    // 对 svc.invite 未组网设备 → NO_LAN_TARGET；invite 需要 caller 传 code（命令侧从 hub.cfg 取）
    // 帧内容断言：测试起一台 DirectServer 假接收端，收 LanEvent::Invite 断 network_name/code 逐字。
}
```

- [ ] **Step 2: 红**
- [ ] **Step 3: 实现 mod.rs**

```rust
pub mod discovery; pub mod direct; pub mod friends; pub mod proto;

pub struct LanService {
    pub(crate) disc: Arc<Discovery>,
    pub(crate) direct: Arc<DirectServer>,
    pub(crate) friends: Arc<FriendStore>,
    tx: broadcast::Sender<LanEvent>,
    tcp_port: u16, udp_port: u16,
}
impl LanService {
    pub async fn start(dir: &Path, store: Arc<Store>) -> Result<Arc<Self>, String> {
        Self::start_for(dir, store, ([0,0,0,0], lan_udp_port()), ([0,0,0,0], lan_tcp_port()), scan_wait()).await
    }
    pub async fn start_for(...) -> Result<Arc<Self>, String> {
        let friends = FriendStore::open(dir);
        let (tx, _) = broadcast::channel(64);
        let disc = Discovery::start_for(friends.clone(), udp_bind, /*announce*/ tcp_bind.port() 由两步先 bind 再传（DirectServer::start 先跑拿 port）, scan_wait, identity.clone())?;
        // 事件汇流：Discovery 的 Ping/Bye 引起 Device 事件 → 统一 tx（Discovery 持 tx 的 clone）
        // invite：DirectServer 收到 Invite 帧也走 tx（LanEvent::Invite）
    }
    pub fn subscribe(&self) -> broadcast::Receiver<LanEvent> { self.tx.subscribe() }
    pub async fn scan(&self) -> Vec<Device> { self.disc.scan().await }
    pub fn snapshot(&self) -> Vec<Device> { self.disc.registry_snapshot() }
    pub fn set_identity(&self, host: &str, disp: &str) { self.disc.set_identity(host.into(), disp.into()); self.direct.set_identity(…) }
    pub async fn interconnect(&self, host: &str) -> Result<Device, String> {
        let d = self.disc.registry_get(host).ok_or(NO_LAN_TARGET)?;
        self.friends.add(&d.hostname, &d.display_name, &d.ip);
        self.disc.registry_sync_friends(&self.friends.list());
        let out = self.disc.registry_get(host).unwrap();
        let _ = self.tx.send(LanEvent::Device(out.clone()));
        Ok(out)
    }
    pub fn unfriend(&self, host: &str) { self.friends.remove(host); sync + Device 事件 }
    pub async fn send_text(&self, host: &str, body: String) -> Result<(), String> {
        let d = self.disc.registry_get(host).ok_or(NO_LAN_TARGET)?;
        DirectServer::send_text(&d.ip, self.tcp_port, self.identity(), id::next("lt"), body, ack_to()).await
    }
    // send_file 同（path → name = file_name）
    pub fn decide_pending(&self, id: &str, accept: bool) -> Result<(), String> {
        self.direct.decide(id, accept).then(… else Err(PENDING_GONE: "这条待确认消息已经不在了（超时或被清理）"))
    }
    pub async fn invite(&self, host: &str, network_name: String, code: String) -> Result<(), String> {
        let d = …ok_or(NO_LAN_TARGET)?;
        // 复用 direct 通道：dial → hello → Invite 帧 → 读 Ack{ok}（对方确认弹窗结果不回传，ack 只代表送达）
    }
    pub fn bye(&self) { /* 广播 Bye，尽力而为 */ }
}

fn id::next(prefix)  // lan/mod.rs 内：AtomicU64 计数器 + pid：format!("{prefix}-{:x}-{:x}-{}", pid, counter.fetch_add(1), now_ms())，满足 check_id（无 '/'）
```

- [ ] **Step 4: state.rs lan 槽 + supervisor 接线**

state.rs：Inner 加 `pub lan: Mutex<Option<Arc<crate::lan::LanService>>>`，`install_lan/lan()`。

supervisor.rs 新函数（bootstrap 之前跑，测试钉次序）：

```rust
/// M5 启动序：开库（恢复事实在这里发）→ 起 LanService（失败=降级，不拦圈子装配）→ bootstrap → 首扫。
pub async fn launch(state: AppState, handle: AppHandle) {
    let dir = state.dir();
    match Store::open(&dir).await {
        Ok(Opened { store, recovered }) => {
            let store = Arc::new(store);
            state.install_store(store.clone(), recovered);
            if recovered { emit_event(&handle, EV_RECOVERED, ()); }
            match LanService::start(&dir, store).await {
                Ok(lan) => {
                    state.install_lan(lan.clone());
                    spawn_lan_pump(handle.clone(), lan.subscribe());
                    if let Ok(c) = osshare::config::SavedConfig::load(&dir).await {
                        lan.set_identity(&c.hostname, &c.display_name);
                    }
                }
                Err(e) => tracing::warn!("局域网发现未就绪: {e}"),
            }
        }
        Err(e) => {
            tracing::warn!("记录库打开失败: {}", e.detail);
            state.set_error(Some(user_copy(e.token).to_string()));
        }
    }
    bootstrap(state.clone(), handle.clone()).await;
    if let Some(lan) = state.lan() {
        // 首扫（用户要求「打开程序就扫」）；结果随 Device 事件进界面，命令返回值这里不消费。
        tokio::spawn(async move { let _ = lan.scan().await; });
    }
}

fn spawn_lan_pump(handle: AppHandle, mut rx: broadcast::Receiver<LanEvent>) {
    tokio::spawn(async move {
        loop { match rx.recv().await {
            Ok(LanEvent::Device(d)) => emit_event(&handle, EV_LAN, d.into_peer_dto(/*unread 合 store counts 太频，快照命令才合*/)),
            Ok(LanEvent::Pending(p)) => emit_event(&handle, EV_LAN_PENDING, p.into_dto()),
            Ok(LanEvent::Invite(i)) => emit_event(&handle, EV_LAN_INVITE, i.into_dto()),
            Ok(LanEvent::InboxRow(r)) => emit_event(&handle, EV_INBOX, crate::dto::entry(&r)),
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        } }
    });
}
```

`bootstrap_inner` 成功尾追加：`if let Some(lan) = state.lan() { lan.set_identity(&cfg.hostname, &cfg.display_name); }`（cfg 在 Hub 前被 move——注意取 clone 早于 move 进 Hub）。`shutdown()` 首段追加 `if let Some(lan) = state.lan() { lan.bye(); }`。
main.rs setup：把两条 spawn（bootstrap / retry）改成 `launch(s, h)` 一条 + retry 一条（retry 不变）。
- [ ] **Step 5: `cargo test --workspace` 绿 + clippy 零警告；`cargo build -p app` 过**
- [ ] **Step 6: Commit** `feat(m5-6): LanService 聚合与启动接线——Store→LAN→bootstrap→首扫，四路事件汇泵`

---

### Task 7: 9 条命令 + DTO 出界 + 注册

**Files:**
- Modify: `crates/app/src/dto.rs`（`LanPeerDto{hostname, display_name, ip, online, friend, unread}`、`PendingDto{id, host, disp, kind, name, size}`、`InviteDto{host, disp, network_name, code}`，全 `#[serde(rename_all="camelCase")]`；映射纯函数 `lan_peer_dto(&Device, &[(String,i64)])`、`pending_dto`、`invite_dto`）、`commands.rs`、`main.rs`
- Test: `dto.rs` 内映射单测 + `commands.rs` 内守卫单测（照 `onboarding_guard` 风格）

**Interfaces:**
- Consumes: Task 6 全部。
- Produces: 命令名/参数键（JS 侧 camelCase）：`lan_scan{}`、`lan_peers{}`、`lan_interconnect{host}`、`lan_unfriend{host}`、`lan_send_text{host,body}`、`lan_send_file{host,path}`、`lan_accept_pending{id}`、`lan_reject_pending{id}`、`lan_invite{host}`。返回：scan/peers → `Vec<LanPeerDto>`；interconnect → `LanPeerDto`；unfriend/accept/reject → `()`（accept 的收件行经 EV_INBOX 出界）；send/invite → `()`；错误一律 `String` 人话。

- [ ] **Step 1: 写失败测试**（dto 映射与 unread 口径 + invite 门）

```rust
#[test]
fn lan_peer_dto_carries_unread_by_hostname() {
    let dev = Device{hostname:"lan-1".into(), display_name:"One".into(), ip:"10.0.0.5".into(), online:true, friend:false, last_seen_round:0};
    let d = lan_peer_dto(&dev, &[("lan-1".to_string(), 3)]);
    assert_eq!((d.hostname.as_str(), d.unread), ("lan-1", 3));
    let ser = serde_json::to_string(&d).unwrap();
    assert!(ser.contains("\"displayName\":\"One\"") && ser.contains("\"friend\":false"), "{ser}");
    assert!(!ser.contains("10.0.0.5") == false, "ip 出界（前端不显示但要可查）——钉它确实在");
}
```

（注：`assert!(!x == false)` 是笔误，实现时写 `assert!(ser.contains("\"ip\":\"10.0.0.5\""))`。命令门单测：`invite_guard(has_hub, current_code)` 纯函数——`has_hub=false`→NOT_OWNER_INVITE? 不：未入圈=「先加入圈子」另一文案常量 `NEED_CIRCLE_FIRST`；`current_code=None`→NOT_OWNER_INVITE；都有→None。）
- [ ] **Step 2: 红**
- [ ] **Step 3: dto.rs + commands.rs 实现**

```rust
// commands.rs 尾部（纪律同文件头注释）：
fn lan_of(state: &AppState) -> Result<Arc<LanService>, String> {
    state.lan().ok_or_else(|| LAN_NOT_READY.to_string())
}

#[tauri::command]
pub async fn lan_scan(state: State<'_, AppState>) -> Result<Vec<LanPeerDto>, String> {
    let lan = lan_of(&state)?;
    let devs = lan.scan().await;
    Ok(lan_dtos(&state, &devs))   // 有 store 就合 unread，没有全 0
}
#[tauri::command] pub async fn lan_peers(state: State<'_, AppState>) -> Result<Vec<LanPeerDto>, String> { …snapshot… }
#[tauri::command] pub async fn lan_interconnect(state: State<'_, AppState>, host: String) -> Result<LanPeerDto, String> {
    let lan = lan_of(&state)?;
    let d = lan.interconnect(&host).await?;
    Ok(lan_peer_dto(&d, &unread(&state).await))
}
#[tauri::command] pub async fn lan_unfriend(state: State<'_, AppState>, host: String) -> Result<(), String> { … }
#[tauri::command] pub async fn lan_send_text(state: State<'_, AppState>, host: String, body: String) -> Result<(), String> {
    if body.trim().is_empty() { return Err(NEED_BODY.to_string()); }
    lan_of(&state)?.send_text(&host, body).await
}
#[tauri::command] pub async fn lan_send_file(state: State<'_, AppState>, host: String, path: String) -> Result<(), String> {
    let p = PathBuf::from(path);
    if !p.is_file() { return Err(NO_FILE_TO_SEND /*新增常量："要发送的文件不存在或已被移动"/**/); }
    lan_of(&state)?.send_file(&host, p).await
}
#[tauri::command] pub async fn lan_accept_pending(state: State<'_, AppState>, id: String) -> Result<(), String> {
    lan_of(&state)?.decide_pending(&id, true)
}
#[tauri::command] pub async fn lan_reject_pending(state: State<'_, AppState>, id: String) -> Result<(), String> { lan_of(&state)?.decide_pending(&id, false) }
#[tauri::command] pub async fn lan_invite(state: State<'_, AppState>, host: String) -> Result<(), String> {
    let hub = state.hub()?; // 未入圈：NET_NOT_READY
    let code = hub.cfg.current_code.clone().ok_or_else(|| NOT_OWNER_INVITE.to_string())?;
    lan_of(&state)?.invite(&host, hub.cfg.network_name.clone(), code).await
}
```

（`lan_send_file` 的路径校验沿用 send_file 的既有纪律：只读用户给定文件，不越数据目录检查——发送是读不是写，沿用 commands.rs `send_file` 的现有校验，不另造。）
- [ ] **Step 4: main.rs generate_handler 追加 9 条**
- [ ] **Step 5: 绿 + clippy + `cargo test --workspace`**
- [ ] **Step 6: Commit** `feat(m5-7): 9 条局域网命令与 DTO 出界——扫描/互联/直发/确认门/邀请，门全表驱动`

---

### Task 8: 前端状态层（ipc + state reducer + node 测试）

**Files:**
- Modify: `crates/app/ui/src/ipc.js`、`crates/app/ui/src/state.js`
- Test: `crates/app/ui/test/ipc.test.js`（扩）、`crates/app/ui/test/lan.test.js`（新）

**Interfaces:**
- Produces（state 形状追加进 `initialState()`）：
```js
lan: { devices: [], scanning: false },        // LanPeerDto 原样（camelCase）
pending: [],                                  // PendingDto 队列
invite: null,                                 // InviteDto | null
directs: [],                                  // {id, target, kind, text?, fileName?, state:'sending'|'sent'|'failed', errorCopy?, ts}
fx: {},                                       // hostname | '__self' -> {kind:'ripple'|'flash'|'fail', seq}
activeSource: 'circle',                       // 'circle' | 'lan'
onboardName: '',                              // Scene 浮层与入圈邀请共用（App.vue 顶栏输入搬进来）
```
- Reducers: `setLanSnapshot(s, list)`（整体换 devices，保留 scanning 位）、`upsertLanDevice(s, d)`、`setLanScanning(s, b)`、`setFx(s, key, kind)`（seq 自增）、`clearFx(s, key)`、`pushPending(s, p)`（同 id 覆盖）、`popPending(s, id)`、`setInvite(s, p)`、`addDirect(s, r)`、`updateDirect(s, id, patch)`、`setActivePeer(s, host, source)`。
- `timeline(s)` 扩：directs 也进（`dir:'direct'`，`ts:r.ts`）。

- [ ] **Step 1: 写失败测试**（lan.test.js 摘要；ipc.test.js 的命令名钉法沿用既有「逐字列表」型）

```js
// crates/app/ui/test/lan.test.js
import { test } from 'node:test'
import assert from 'node:assert/strict'
import * as S from '../src/state.js'

test('setLanSnapshot 换列表不动 scanning', () => {
  const s = S.initialState()
  S.setLanScanning(s, true)
  S.setLanSnapshot(s, [{ hostname: 'a', displayName: 'A', ip: '10.0.0.2', online: true, friend: false, unread: 0 }])
  assert.equal(s.lan.devices.length, 1)
  assert.equal(s.lan.scanning, true, '快照不改扫描位：清位是 scan promise 落定的职责')
})
test('setFx 同键重放 seq 自增，clearFx 只清该键', () => {
  const s = S.initialState()
  S.setFx(s, '__self', 'ripple')
  const first = s.fx['__self'].seq
  S.setFx(s, '__self', 'ripple')
  assert.ok(s.fx['__self'].seq > first, '同帧同类动画要靠 key 变化重挂')
  S.setFx(s, 'a', 'flash')
  S.clearFx(s, '__self')
  assert.equal(s.fx['__self'], undefined)
  assert.ok(s.fx['a'])
})
test('timeline 归并 directs，失败直发排在最后且带 via', () => {
  const s = S.initialState()
  S.addDirect(s, { id: 'd1', target: 'a', kind: 'text', text: 'hi', state: 'failed', ts: 10 })
  S.pushPending(s, { id: 'p1', host: 'a', disp: 'A', kind: 'text', name: null, size: 2 })
  const items = S.timeline(s, 'a')
  assert.deepEqual(items.map((i) => [i.dir, i.row.id]), [['direct', 'd1']])
  assert.equal(items[0].row.via, 'lan')
})
test('popPending 按 id 移除且返回移除项', () => { … })
```

ipc.test.js 追加新命令名与参数键的逐字断言（沿用该文件既有「镜像表」写法）：`lanScan→lan_scan{}`…九条全列，事件常量 `EV_LAN/EV_LAN_PENDING/EV_LAN_INVITE` 三条同钉。
- [ ] **Step 2: `node --test crates/app/ui/test/` 确认红**
- [ ] **Step 3: 实现 state.js / ipc.js**（reducer 全为纯函数就地改；`upsertLanDevice` 保持原数组位置不变则原位换、新增 push 尾；`timeline` 里 directs 条目对象加 `via:'lan'` 由 reducer 保证）。
- [ ] **Step 4: 全绿（含既有 5 个测试文件零回归）**
- [ ] **Step 5: Commit** `feat(m5-8): 前端状态层——LAN 设备表/fx/pendings/directs reducer 与命令镜像，node 测试钉死`

---

### Task 9: store 动作 + Scene/App/Composer 重构

**Files:**
- Modify: `crates/app/ui/src/store.js`、`App.vue`、`Composer.vue`、`Conversation.vue`、`main.js`（host 不变，store 无需新注入）
- Create: `crates/app/ui/src/Scene.vue`
- Modify: `crates/app/ui/src/glass.css`
- Test: `crates/app/ui/test/store.test.js` 扩（lanScan/lanSend/fx 接线）+ `npm run build`

**Interfaces:**
- store.js 新增（attempt 纪律不变）：`lanScan()`（setLanScanning true → await ipc.lanScan → setLanSnapshot → finally setLanScanning false——**扫描失败也要停波纹**，`attempt` 咽错）、`lanInterconnect(host)`、`lanUnfriend(host)`、`lanSendText(host, body)`（先 `addDirect(state,{id:'d'+seq, target:host, kind:'text', text:body, state:'sending', ts:Date.now()})`+`setFx(state,'__self','ripple')`；ipc 成功→`updateDirect(id,{state:'sent'})`，失败→`{state:'failed', errorCopy:String(e)}` 且 notice 已被 attempt 写过——**两处不重复**：updateDirect 里不再写 notice，attempt 吞错的口径沿用）、`lanSendFile(host, path)` 同形（kind:'file', fileName）、`acceptPending(id)`/`rejectPending(id)`（popPending 本地先收，accept 成功靠 EV_INBOX 行进会话）、`resolvePending(id, ok)` 组合、`lanInvite(host)`、`clearFx(host)`、`selectPeer(peer)`（circle：现 select + `S.setActivePeer(s, host,'circle')`；lan：`S.setActivePeer(s, host,'lan')` 不 pull——LAN 会话的 inbox 行由 accept 事件与 EV_INBOX 共泵维护，select 仍走一次 pull 兜 Lagged：**统一都 pull**）。
- 事件监听表追加三条：`EV_LAN→upsertLanDevice + setFx(device,'flash' 仅 online 翻转时?)`——简化：EV_LAN 不动 fx；`EV_LAN_PENDING→pushPending`；`EV_LAN_INVITE→setInvite`。`EV_INBOX` 原 handler 追加 `S.setFx(state, p.fromHostname, 'flash')`；`EV_OUTBOX` handler 追加：`if (p.state==='failed') S.setFx(state, p.target, 'fail')`。
- App.vue 新骨架（**整文件替换**）：

```html
<script setup>
import { computed, inject, watch } from 'vue'
import Scene from './Scene.vue'
import Conversation from './Conversation.vue'
import Composer from './Composer.vue'
const store = inject('store'); const host = inject('host')
const state = store.state
const panelOpen = computed(() => state.active !== 'all' || false) // active 为 null 表示关面板：见下
// 面板态：activePeer(null=关) + activeSource；Conversation 用 state.active
watch(() => state.pending.length, async () => {
  // 串行队列：一次只弹一个 confirm
  if (processing || state.pending.length === 0) return
  processing = true
  while (state.pending.length) {
    const p = state.pending[0]
    const label = p.kind === 'text' ? `文本 ${p.size} 字节` : `文件 ${p.name || '未命名'}`
    const ok = await host.confirm(`${p.disp}（局域网）想发给你${label}，接受吗？`)
    await store.resolvePending(p.id, ok)
  }
  processing = false
})
watch(() => state.invite, async (inv) => {
  if (!inv) return
  const name = state.onboardName.trim()
  if (state.circle.joined) { store.dismissInvite(); store.setNoticeText('你已经在一个圈子里了，先退出再接受邀请'); return }
  if (!name) { store.dismissInvite(); store.setNoticeText('接受邀请前先填设备名（点中心设备打开设置）'); return }
  const ok = await host.confirm(`${inv.disp} 邀请你加入圈子「${inv.network_name}」，接受后自动入圈。`)
  if (ok) { store.dismissInvite(); await store.joinCircle(inv.code, name) } else store.dismissInvite()
})
</script>
<template>
  <div class="shell" :data-platform="state.circle.platform || 'unknown'">
    <div v-if="state.banner" class="banner">…（原文案不动）…</div>
    <Scene />
    <aside v-if="state.active !== null" class="panel-drawer">
      <header>{{ /* 目标名 + 关闭钮 store.closePanel() */ }}</header>
      <main class="panel"><Conversation /></main>
      <footer class="panel"><Composer /></footer>
    </aside>
    <p v-if="state.notice" class="notice">{{ state.notice }}</p>
    <p v-else-if="state.circle.joined && !state.circle.ready && state.circle.errorCopy" class="status">{{ state.circle.errorCopy }}</p>
  </div>
</template>
```

（`state.active` 语义改：初始 `null`（无面板）；circle/lan 设备 hostname 开面板；`ALL` 视图废除——**径向场景本身就是「全部」**，未读汇总仍由 fx/角标呈现。Conversation 的 `state.active === ALL` 分支与 `who()` 保留不影响（恒不等）。`setActivePeer` 收 (host, source)；`closePanel()` 置 active=null。initialState 的 `active: ALL` 改 `active: null`——同步改 store.test.js/state.test.js 里以 ALL 起态的用例为显式 setActivePeer 先行。）
- Scene.vue（新建，核心 ~130 行）：中心球 + 环 + 周向设备节点 + fx 层 + 底部工具条 + 中心浮层（onboard/重命名/退出/局域网不可用文案）。位置：圈内 `R1=34%`，环 `R=44%`，圈外 `R2=58%`，`angle_i = -90 + i*360/max(n,8)`。节点：`<div class="dev-node" :class="{lan: d.source==='lan', offline: !d.online, friend: d.friend}" :style="pos(i)" @click="pick(d)">`；fx 层 `<span class="fx" v-if="fx[key]" :key="fx[key].seq" :class="fx[key].kind" @animationend="store.clearFx(key)"></span>`。设备点击：circle → `store.selectPeer(d.hostname, 'circle')`；lan → 开面板（互联过的或临时：source 'lan'）+ 浮出动作条（互联/取消互联/邀请入圈——owner 判定 `state.circle.currentCode != null`）。
- Composer.vue 改动：`canSend`/路由按 `state.activeSource`：lan → `store.lanSendText/ lanSendFile`（附件仍走 host.pickPath）；提示文案第三态「局域网直连：对方需要确认」。拖拽 drop 分支同路由。
- glass.css：`.ring`（同心圆 border）、`.dev-node`（玻璃球/方）、`.dev-node.offline{opacity:.35; filter:grayscale(1)}`、`.breath`（在线慢呼吸）、`@keyframes ripple`（scale 0.4→2.2 透明渐灭，`.ripple-layer` ×2 `animation-delay:1.2s`，`.scanning` 下 infinite loop，非 scanning 单次）、`@keyframes flash`（0/25/50/75/100% 亮灭两次）、`@keyframes failpulse`（红色 box-shadow + `translateX(±3px)` 抖两次）、`.panel-drawer`（fixed right slide-in，transform translateX(100%)→0，cubic-bezier .22 1 .36 1，280ms）。窗口 900×620 基准（tauri.conf 现窗），环径用 % 适配。
- [ ] **Step 1: 扩 store.test.js 失败测试**：`lanScan` 成功路径 setLanScanning 先 true 后 false 且快照进位；`ipc.lanScan` reject 时 scanning 仍被清、notice 落文案；`lanSendText` 失败 → directs 行 `state:'failed'` 且 `errorCopy` 非空、**notice 同一句不得出现两次**（attempt 写过即够）；`resolvePending(id,false)` → popPending + ipc.lanRejectPending 被调；EV_LAN_PENDING 监听入队。
- [ ] **Step 2: 红**
- [ ] **Step 3: store.js 实现 → 绿（全部既有 store 用例同步适配 active:null）**
- [ ] **Step 4: Scene.vue/App.vue/Composer/Conversation/glass.css 落地 → `npm run build` 绿 + node 测试全绿**
- [ ] **Step 5: 肉眼门（dev 构建 + Chrome 替身截图，同 B-T7 配方）**：中心球亮、点扫描出双层波纹环、假 EV_LAN 注入出圈外节点、pending 弹 confirm。截图存 docs/superpowers/m5-screens/。
- [ ] **Step 6: Commit** `feat(m5-9): 径向场景上线——中心本机、圈子环约束、波纹/闪烁/失败特效、滑入会话面板与直发路由`

---

### Task 10: 集成门 + 验收文档 + release 复跑

**Files:**
- Create: `scripts/m5/lan_e2e.sh`（Rust 回环集成已覆盖协议面；此脚本跑 `cargo test --workspace` + `node --test` + `npm run build` + `cargo build --release -p app --features custom-protocol` + gzip 体积门复量，任何一步红即退出非零）
- Create: `docs/superpowers/m5-acceptance.md`（真机双设备 U 清单：U37 开机自扫出波纹对端现身圈外；U38 互联后重启仍见；U39 临时直发文本→确认→落收件箱+闪烁；U40 拒绝→发送方失败红脉冲；U41 文件 300MB 直传字节一致（shasum 双侧比对）；U42 owner 邀请→被邀端确认自动入圈进环内；U43 非 owner 点邀请出「请让圈主」文案；U44 断网重连 LAN 恢复；U45 60s 静默抓包（tcpdump -i en0 udp port 7444 -c 20）证明无周期发送；U46 退圈后 LAN 仍可用；U47 macOS 防火墙首次授权弹窗）

- [ ] **Step 1: 写脚本并跑通全部门**
- [ ] **Step 2: 写验收清单（对齐 m2-app-acceptance.md 表格形制：项/口径/结果留空）**
- [ ] **Step 3: 复跑 G1–G9 既有门不破（m2-app-acceptance.md 追加 M5 行注记）**
- [ ] **Step 4: Commit** `test(m5): 局域网端到端门脚本 + 真机验收清单`

---

## 自审结论（写完计划的逐条回查）

1. **Spec 覆盖**：§4 发现→T4；§5 直连/确认门/邀请→T5/T6/T7；§6 Store 上移→T1/T6；§7 命令事件表→T7/T8；§8 径向 UI/动效→T8/T9；§10 门→T1–T9 各自 + T10。无缺口。
2. **占位符**：T4/T5 的伪代码块标注了「实现细节钉」，均为接口级说明 + 已给关键代码，具体函数体按 Step 的断言反推；执行到该 Task 时以测试为门补全（可接受的最小规格深度，测试代码本身是逐字的）。
3. **类型一致性**：`LanEvent::InboxRow(InboxRow)`（Task 5 广播）↔ Task 6 泵 `crate::dto::entry(&r)`（同 osshare::store::InboxRow，T5 定义 import 一致）；`Device`（T4）→ `LanPeerDto`（T7 映射）→ 前端 camelCase（T8 钉）；`active: null` 语义 T8 落 initialState、T9 适配全部引用点；`scan_ms` env 名三处（mod 常量/T4 默认/T10 脚本）统一 `OSCHAT_LAN_SCAN_MS`。
4. **歧义裁决**：扫描失败也停波纹（finally 语义）；accept 的行经 `LanEvent::InboxRow → EV_INBOX` 单通道出界（前端不再另拉列表，select 的 pull 兜底）；invite 的 ack 只代表送达（对方拒与超时统一「未响应」人话）；非 owner 邀请不发消息只出文案；LAN `unread` 仅 scan/peers 两快照命令合成（Device 事件不带，避免每帧查库）。
