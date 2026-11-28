# deviceUid 贯穿两平面 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **执行状态（2026-11-28 归档回填）**：T1–T8 全部完成（逐任务提交与门读数见本地执行台账
> `.superpowers/sdd/2026-11-28-device-uid/progress.md`，该目录 gitignore、不入库）；T9 的 Step 1–3 完成
> （离线门全绿、`scripts/m1/deploy_vps.sh` 部署成功且 roster 已下发 `device_uid`、三载体重编：debug 已装机 /
> release 已产未装 / 桌面已换载），Step 4 只证了第①格、第②③格待复验，Step 5 未按原文执行。
> 复选框按这些事实回填，未完成的两步保持未勾。实际实现与原计划有两处差异：① 前端判据文件是
> `test/merge-uid.test.js`（计划里写作 `test/merge.test.js`），四条判据内容不变；② onboard 用**增量 API**
> （新增 `create_uid` / `create_at_uid` / `join_uid` / `join_at_uid`，旧名委托空串）而非给旧签名加参，
> 目的是让 `osctl` 与既有 9 处测试零改动（见执行台账里的同名 Ruling）。

**Goal:** 给每台设备一个稳定的硬件派生唯一码 `deviceUid`，同时贯穿圈子 roster 与局域网帧，前端按 uid 合并——同一物理机必并、不同物理机绝不并。

**Architecture:** 启动时 `supervisor::launch` 一次性异步解析 uid（Android 经插件读 `ANDROID_ID`，桌面读 `IOPlatformUUID`/machine-id），哈希成 `uid-<hex32>` 缓存进 `AppState`；uid 从 `AppState` 注入 LAN `Discovery` 与 osnet `RosterConfig`；intro-svc `devices` 表存 uid 并随 roster 下发、`seen` 可选体回填老成员；两平面 DTO 均透出 `deviceUid`；前端 `lanToCircle` 以 uid 相等为主键，缺 uid 回退 `chost`。

**Tech Stack:** Rust（tauri 2 / axum 0.8 / sqlx / serde / sha2）、Kotlin（PlatformPlugin）、Vue 3 + node:test。

**Spec:** `docs/superpowers/specs/2026-11-28-device-uid-design.md`

## Global Constraints

- uid 字符串形态：`uid-` + 小写 hex 32 位；入服务端前 trim、限长 64、只允许 `[A-Za-z0-9_-]`，非法视为空串（不并，不拒入圈）。
- 线上只传哈希后的 uid，**绝不**传原始 `IOPlatformUUID` / `ANDROID_ID`。
- 合并键优先级：`deviceUid` 相等（主键）→ 缺 uid 才回退 `circleHost`。不同 uid 永不合并。
- 协议向后兼容：LAN 帧新字段一律 `#[serde(default, skip_serializing_if="Option::is_none")]`；服务端 `seen` 用 `Option<Json<…>>` 容忍无体旧客户端；注册请求新字段服务端 `#[serde(default)]`。
- uid 解析只在 `supervisor::launch` 顶部一次；深模块（osnet/discovery）不得自行读 Android API。
- 不改自影判据（按 `host`）；不改发送路由（仍按 hostname 走圈子面/局域网面）。
- 既有门（`cargo test`/`clippy --all-targets -D warnings`/`npm test`/`npm run build`/`es_floor_judge`/`ui_budget`）每任务后照跑。

---

## File Structure

- `crates/app/src/device.rs` — 新增 `derive_uid` / `resolve_uid`（uid 生成、持久化、平台采集入口）。
- `crates/app/src/platform.rs` — 新增 `device_uid(handle).await -> Option<String>`（android 走插件 / 桌面 stub）。
- `crates/app/gen/android/.../PlatformPlugin.kt` — 新增 `@Command deviceUid`。
- `crates/app/src/state.rs` — `AppState` 增 uid 槽 + `install_uid`/`uid`。
- `crates/intro-svc/src/schema.sql` / `db.rs` / `api.rs` — devices 列、注册写 uid、roster 下发、seen 回填、迁移。
- `crates/osshare/src/onboard.rs` — create/join 增 uid 参。
- `crates/osnet/src/roster.rs` / `lib.rs` / `control.rs` — DeviceRow/PeerSource/PeerState/RosterConfig/report_seen。
- `crates/app/src/dto.rs` — PeerDto/LanPeerDto 增 device_uid。
- `crates/app/src/lan/proto.rs` / `discovery.rs` — 帧 uid 字段、Device.uid、start_for、upsert、ping/pong。
- `crates/app/src/commands.rs` / `supervisor.rs` — 接线（uid 注入、注册传 uid）。
- `crates/app/ui/src/state.js` — `lanToCircle` 按 uid。
- `crates/app/ui/test/*.test.js` — 前端四条判据。

---

### Task 1: app 侧 uid 生成与解析

**Files:**
- Modify: `crates/app/src/device.rs`
- Test: `crates/app/src/device.rs`（`#[cfg(test)] mod tests` 追加）

**Interfaces:**
- Produces:
  - `pub fn derive_uid(platform_value: Option<&str>, dir: &Path) -> String` — 纯/可测：文件存在即返回其内容；否则用 `platform_value` 或随机 UUID 派生 `uid-<hex32>` 并写文件。
  - （`resolve_uid` 依赖 Task 7 才建的 `platform::device_uid`，**放到 Task 7 添加**；本任务只落 `derive_uid` 与 `platform_uid_sync`，保证本任务即可编译。）

- [x] **Step 1: 写失败测试**（`device.rs` tests 内）

```rust
#[test]
fn derive_uid_is_stable_from_platform_value() {
    let d = std::env::temp_dir().join(format!("oschat-duid-{}-a", std::process::id()));
    let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
    let a = super::derive_uid(Some("PLATFORM-UUID-1"), &d);
    assert!(a.starts_with("uid-") && a.len() == 36, "形态 uid-<32hex>: {a}");
    // 同平台值 + 文件已存在 → 返回文件里的（不重算）
    let b = super::derive_uid(Some("PLATFORM-UUID-1"), &d);
    assert_eq!(a, b);
    // 不同平台值但文件已存在 → 仍用文件（持久化优先）
    let c = super::derive_uid(Some("OTHER"), &d);
    assert_eq!(a, c);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn derive_uid_falls_back_to_random_and_persists() {
    let d = std::env::temp_dir().join(format!("oschat-duid-{}-b", std::process::id()));
    let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
    let a = super::derive_uid(None, &d);
    assert!(a.starts_with("uid-"), "{a}");
    let b = super::derive_uid(None, &d);
    assert_eq!(a, b, "无平台值时随机后必须持久化稳定");
    let _ = std::fs::remove_dir_all(&d);
}
```

- [x] **Step 2: 跑测试确认失败**

Run: `cargo test -p app derive_uid -- --nocapture`
Expected: FAIL（`derive_uid` 未定义）

- [x] **Step 3: 实现**

在 `device.rs` 顶部加 `use sha2::{Digest, Sha256};`，并新增：

```rust
fn uid_file(dir: &Path) -> PathBuf { dir.join("device_uid") }

fn hash_uid(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("uid-{}", &hex[..32])
}

/// 纯/可测：文件优先，其次平台值，再次随机；结果落盘。
pub fn derive_uid(platform_value: Option<&str>, dir: &Path) -> String {
    if let Ok(s) = std::fs::read_to_string(uid_file(dir)) {
        let s = s.trim().to_string();
        if !s.is_empty() { return s; }
    }
    let raw = platform_value
        .map(|s| s.to_string())
        .unwrap_or_else(|| uuid_like());
    let uid = hash_uid(&raw);
    let _ = std::fs::write(uid_file(dir), &uid);
    uid
}

fn uuid_like() -> String {
    // 无 uuid crate：用系统随机源拼 16 字节
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}
```

`platform_uid_sync`（桌面平台读取；`resolve_uid` 在 Task 7 才加，避免本任务引用尚不存在的 `platform::device_uid`）：

```rust
fn platform_uid_sync() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("ioreg")
            .args(["-rd1", "-c", "IOPlatformExpertDevice"]).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout);
        let line = s.lines().find(|l| l.contains("IOPlatformUUID"))?;
        return line.split('"').nth(3).map(|v| v.to_string());
    }
    #[cfg(target_os = "linux")]
    {
        for p in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Ok(s) = std::fs::read_to_string(p) {
                let s = s.trim();
                if !s.is_empty() { return Some(s.to_string()); }
            }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        None // Windows 走 machine-guid 采集留后续；本档 target 为 macOS/Android
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    { None }
}
```

- [x] **Step 4: 跑测试确认通过**

Run: `cargo test -p app derive_uid -- --nocapture`
Expected: PASS（2 passed）

- [x] **Step 5: 提交**

```bash
git add crates/app/src/device.rs
git commit -m "feat(device): deviceUid 生成与持久化（derive_uid/resolve_uid）"
```

---

### Task 2: intro-svc 存/发 uid + seen 回填 + 迁移

**Files:**
- Modify: `crates/intro-svc/src/schema.sql`
- Modify: `crates/intro-svc/src/db.rs`
- Modify: `crates/intro-svc/src/api.rs`
- Test: `crates/intro-svc/src/api.rs` 与 `db.rs` 的 `#[cfg(test)]`（既有测试风格：内存库 + handler 直调）

**Interfaces:**
- Produces:
  - 表列 `devices.device_uid TEXT NOT NULL DEFAULT ''`
  - `RosterDevice { …, device_uid: String }`（JSON 键 `device_uid`）
  - `Db::set_device_uid_if_empty(&self, net: &str, host: &str, uid: &str) -> Result<bool, sqlx::Error>`（返回是否改动，改动时 bump roster_version）
  - `SeenReq { #[serde(default)] device_uid: String }`；`seen(..., body: Option<Json<SeenReq>>)`

- [x] **Step 1: 写失败测试**（放 `db.rs` 的 tests 模组；自包含，不依赖外部夹具）

```rust
#[tokio::test]
async fn db_backfills_device_uid_only_when_empty_and_roster_carries_it() {
    let db = Db::connect(":memory:").await.unwrap();
    sqlx::raw_sql("INSERT INTO circles (network_name, secret, code, code_state, code_expires_at, roster_version, created_at) VALUES ('net-x','s','111111','active',0,1,0);").execute(&db.pool).await.unwrap();
    sqlx::raw_sql("INSERT INTO devices (network_name, hostname, display_name, platform, virtual_ipv4, device_token, joined_at) VALUES ('net-x','dev-1','A','macos','10.77.0.2','tok',0);").execute(&db.pool).await.unwrap();

    assert_eq!(db.device_uid_of("net-x","dev-1").await.unwrap().as_deref(), Some(""), "默认空");
    assert!(db.set_device_uid_if_empty("net-x","dev-1","uid-abc").await.unwrap(), "空→非空须 true");
    assert_eq!(db.device_uid_of("net-x","dev-1").await.unwrap().as_deref(), Some("uid-abc"));
    assert!(!db.set_device_uid_if_empty("net-x","dev-1","uid-zzz").await.unwrap(), "非空不覆盖");
    assert_eq!(db.device_uid_of("net-x","dev-1").await.unwrap().as_deref(), Some("uid-abc"));
    let rows = db.devices("net-x").await.unwrap();
    assert_eq!(rows[0].device_uid, "uid-abc", "roster 行带 uid");
}

#[tokio::test]
async fn connect_adds_device_uid_column_to_legacy_db() {
    let path = std::env::temp_dir().join(format!("intro-legacy-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    // 造一个旧库（无 device_uid 列）
    let url = format!("sqlite://{}", path.display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::raw_sql("CREATE TABLE devices(network_name TEXT, hostname TEXT, display_name TEXT, platform TEXT, virtual_ipv4 TEXT, device_token TEXT, joined_at INTEGER, last_seen_at INTEGER, PRIMARY KEY(network_name,hostname));").execute(&pool).await.unwrap();
    pool.close().await;
    // 新 connect 应补列
    let db = Db::connect(&url).await.unwrap();
    let cols: Vec<String> = sqlx::query("PRAGMA table_info(devices)").fetch_all(&db.pool).await.unwrap()
        .into_iter().map(|r| r.get::<String,_>("name")).collect();
    assert!(cols.iter().any(|c| c == "device_uid"), "迁移必须补 device_uid 列: {cols:?}");
    let _ = std::fs::remove_file(&path);
}
```

> 迁移测（下一个）用文件库造旧表；两条测都放 `db.rs` tests。`seen` handler 的 `Option<Json>` 接线由 T9 e2e 兜。

- [x] **Step 2: 跑测试确认失败**

Run: `cargo test -p intro-svc db_backfills_device_uid connect_adds_device_uid -- --nocapture`
Expected: FAIL（列/方法/夹具缺失）

- [x] **Step 3: 实现**

`schema.sql`：`devices` 行尾加 `device_uid TEXT NOT NULL DEFAULT ''`。

`db.rs`：
- `connect`：在 `raw_sql(schema)` 之后：
```rust
let has: Option<(String,)> = sqlx::query_as("SELECT name FROM pragma_table_info('devices') WHERE name='device_uid'")
    .fetch_optional(&pool).await?;
if has.is_none() {
    sqlx::raw_sql("ALTER TABLE devices ADD COLUMN device_uid TEXT NOT NULL DEFAULT ''").execute(&pool).await?;
}
```
- `RosterDevice` 加 `pub(crate) device_uid: String,`；`devices()` 的 SELECT 加 `device_uid`，并 `device_uid: r.get("device_uid")`。
- 新方法：
```rust
pub(crate) async fn device_uid_of(&self, net: &str, host: &str) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query("SELECT device_uid FROM devices WHERE network_name=? AND hostname=?")
        .bind(net).bind(host).fetch_optional(&self.pool).await?;
    Ok(row.map(|r| r.get::<String,_>("device_uid")))
}
pub(crate) async fn set_device_uid_if_empty(&self, net: &str, host: &str, uid: &str) -> Result<bool, sqlx::Error> {
    let mut tx = self.pool.begin().await?;
    let cur: Option<(String,)> = sqlx::query_as("SELECT device_uid FROM devices WHERE network_name=? AND hostname=?")
        .bind(net).bind(host).fetch_optional(&mut *tx).await?;
    let empty = matches!(&cur, Some((s,)) if s.is_empty());
    if !empty || uid.is_empty() { return Ok(false); }
    sqlx::query("UPDATE devices SET device_uid=? WHERE network_name=? AND hostname=?")
        .bind(uid).bind(net).bind(host).execute(&mut *tx).await?;
    sqlx::query("UPDATE circles SET roster_version = roster_version + 1 WHERE network_name=?")
        .bind(net).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}
```

`api.rs`：
- `CreateReq` / `RedeemReq` 加 `#[serde(default)] device_uid: String`。
- `sanitize_uid(&str) -> String`：trim、截 64、只留 `[A-Za-z0-9_-]`，否则空串。
- create 的 `INSERT INTO devices (...)` 列表加 `device_uid` 列与 `.bind(sanitize_uid(&body.device_uid))`；redeem 的 INSERT 同改。
- `SeenReq { #[serde(default)] device_uid: String }`；`seen` 签名改：
```rust
pub async fn seen(State(st): State<AppState>, auth: Auth, body: Option<Json<SeenReq>>) -> Result<Response, ApiError> { … }
```
在 `mark_seen` 前：
```rust
if let Some(Json(b)) = body {
    let uid = sanitize_uid(&b.device_uid);
    if !uid.is_empty() { let _ = st.db.set_device_uid_if_empty(&dev.network_name, &dev.hostname, &uid).await?; }
}
let cur = st.db.roster_version(...).await?...; // 回包用最新 version
```

- [x] **Step 4: 跑测试确认通过**

Run: `cargo test -p intro-svc -- --nocapture`
Expected: PASS（既有 + 新增全绿）

- [x] **Step 5: 提交**

```bash
git add crates/intro-svc
git commit -m "feat(intro-svc): devices 加 device_uid、注册写入、roster 下发、seen 可选体回填、旧库迁移"
```

---

### Task 3: osshare::onboard 注册带 uid + osctl 调用点

**Files:**
- Modify: `crates/osshare/src/onboard.rs`
- Modify: `crates/osctl/src/main.rs`（create/join 调用点）
- Test: `crates/osshare/src/onboard.rs` tests（既有 http mock/断言风格）

**Interfaces:**
- Produces:
  - `pub async fn create(dir, display_name, device_uid: &str) -> Result<Created>`
  - `pub async fn create_at(base, dir, display_name, device_uid: &str)`
  - `pub async fn join(dir, code, display_name, device_uid: &str)`
  - `pub async fn join_at(base, dir, code, display_name, device_uid: &str)`

- [x] **Step 1: 写失败测试**：断言请求体含 `device_uid` 键（沿用 onboard 既有测试里捕获请求的方式；若无捕获器，则对序列化函数单测）

```rust
#[test]
fn create_request_includes_device_uid() {
    let r = crate::onboard::CreateReq { network_name: "n", secret: "s", display_name: "d", platform: "macos", device_uid: "uid-x" };
    let j = serde_json::to_value(&r).unwrap();
    assert_eq!(j["device_uid"], "uid-x");
}
```

- [x] **Step 2: 跑确认失败**：`cargo test -p osshare create_request_includes_device_uid`
Expected: FAIL（字段/结构缺失）

- [x] **Step 3: 实现**：`CreateReq`/`RedeemReq` 加 `device_uid: &'a str`；两处 `.json(&…)` 自动带上；`create/create_at/join/join_at` 增参并透传；`osctl` 调用点传 `""`（下一步接线时 app 传真实 uid）。

- [x] **Step 4: 跑确认通过**：`cargo test -p osshare`（或本 crate）

- [x] **Step 5: 提交**

```bash
git add crates/osshare/src/onboard.rs crates/osctl/src
git commit -m "feat(onboard): 注册请求携带 device_uid（osctl 传空）"
```

---

### Task 4: osnet 透传 uid 到 PeerState + seen 带体

**Files:**
- Modify: `crates/osnet/src/roster.rs`（`DeviceRow`、`RosterConfig`、`report_seen`）
- Modify: `crates/osnet/src/lib.rs`（`OverlayPeerSource` 实现 `device_uid`）
- Modify: `crates/osnet/src/control.rs`（`PeerSource` trait、`PeerState`、`peers()`）
- Test: `crates/osnet/src/lib.rs` 与 `control.rs` 现有 tests 追加

**Interfaces:**
- Produces:
  - `DeviceRow { …, device_uid: String }`（`#[serde(default)]`）
  - `RosterConfig { …, device_uid: String }`（**涟漪**：加字段会破坏所有 `RosterConfig { … }` 字面量，含 osnet 自身 tests 与 app 装配点——`grep -rn "RosterConfig {" crates/` 逐处补 `device_uid`。）
  - `PeerSource::device_uid(&self, hostname: &str) -> Option<String> { None }`
  - `PeerState { …, device_uid: Option<String> }`

- [x] **Step 1: 写失败测试**

```rust
// roster.rs：DeviceRow 解出 device_uid（含缺省容错）
#[test]
fn device_row_deserializes_device_uid_with_default() {
    let j = r#"{"hostname":"dev-1","display_name":"A","platform":"macos","virtual_ipv4":"10.77.0.2","device_uid":"uid-x"}"#;
    let d: super::DeviceRow = serde_json::from_str(j).unwrap();
    assert_eq!(d.device_uid, "uid-x");
    let j2 = r#"{"hostname":"dev-2","display_name":"B","platform":"macos","virtual_ipv4":"10.77.0.3"}"#;
    let d2: super::DeviceRow = serde_json::from_str(j2).unwrap();
    assert_eq!(d2.device_uid, "", "缺省容错");
}

// lib.rs：OverlayPeerSource.device_uid 从 roster 行取
#[tokio::test]
async fn overlay_source_exposes_device_uid() { /* 复用现有 map_state/journal 夹具，断言 device_uid(host)==Some("uid-x") */ }
```

- [x] **Step 2: 跑确认失败**

Run: `cargo test -p osnet device_row_deserializes_device_uid overlay_source_exposes_device_uid`
Expected: FAIL

- [x] **Step 3: 实现**
- `DeviceRow` 加 `#[serde(default)] pub device_uid: String,`。
- `RosterConfig` 加 `pub device_uid: String,`（构造点随后由 app 传；此处先加字段，`RosterSync::new` 不变签名）。
- `report_seen`：`.json(&serde_json::json!({ "device_uid": self.cfg.device_uid }))`（原来无体，现带体——服务端 `Option<Json>` 兼容旧无体）。
- `PeerSource` trait 加默认方法：
```rust
fn device_uid(&self, _hostname: &str) -> Option<String> { None }
```
- `OverlayPeerSource` impl：仿 `display_name`：
```rust
fn device_uid(&self, hostname: &str) -> Option<String> {
    self.roster.devices().into_iter().find(|d| d.hostname == hostname)
        .and_then(|d| (!d.device_uid.is_empty()).then_some(d.device_uid))
}
```
- `PeerState` 加 `pub device_uid: Option<String>,`；`peers()` 构造处加 `device_uid: self.source.device_uid(&h),`。
- **涟漪（必做，否则编译全红）**：加字段会破坏所有 `PeerState { … }` 字面量——逐处补 `device_uid`：`control.rs` 的 tests、`crates/app/src/dto.rs` 测试里的 `peer()` helper、以及任何其它构造点（`grep -rn "PeerState {" crates/`）。

- [x] **Step 4: 跑确认通过**：`cargo test -p osnet`
- [x] **Step 5: 提交**

```bash
git add crates/osnet/src
git commit -m "feat(osnet): roster DeviceRow/PeerState 透传 device_uid；seen 请求带体"
```

---

### Task 5: app DTO 透出 deviceUid

**Files:**
- Modify: `crates/app/src/dto.rs`
- Test: `crates/app/src/dto.rs` tests

**Interfaces:**
- Produces: `PeerDto { …, device_uid: Option<String> }`（JSON `deviceUid`）、`LanPeerDto { …, device_uid: Option<String> }`（JSON `deviceUid`）。

- [x] **Step 1: 写失败测试**

```rust
#[test]
fn peers_dto_carries_device_uid() {
    let ps = vec![osnet::PeerState { hostname:"dev-1".into(), display_name:"A".into(), app_online:true, rtt_ms:None, last_error:None, device_uid: Some("uid-x".into()) }];
    let v = crate::dto::peers_dto(&ps, &[]);
    assert_eq!(v[0].device_uid.as_deref(), Some("uid-x"));
}
#[test]
fn lan_peer_dto_carries_device_uid() {
    let d = crate::lan::discovery::Device { hostname:"lan-1".into(), display_name:"A".into(), ip:"1.2.3.4".into(), tcp:7445, online:true, friend:false, last_seen_round:0, circle_host:None, device_uid: Some("uid-x".into()) };
    let v = crate::dto::lan_peer_dto(&d, &[]);
    assert_eq!(v.device_uid.as_deref(), Some("uid-x"));
}
```

> 顺序：**先 Task 6（Device 加 `device_uid`）再 Task 5**，否则上面的 `Device { … }` 与 `PeerState { … }` 字面量编译不过。`dto.rs` 顶部是 `use osnet::PeerState;`（测试里写 `osnet::PeerState` 或以 `use super::*` 为准）。

- [x] **Step 2: 跑确认失败**：`cargo test -p app peers_dto_carries_device_uid lan_peer_dto_carries_device_uid`
- [x] **Step 3: 实现**：两 DTO 加 `pub device_uid: Option<String>,`；`peers_dto` 映射 `device_uid: p.device_uid.clone()`；`lan_peer_dto` 映射 `device_uid: d.device_uid.clone()`。
- [x] **Step 4: 跑确认通过**：`cargo test -p app`
- [x] **Step 5: 提交**

```bash
git add crates/app/src/dto.rs
git commit -m "feat(dto): PeerDto/LanPeerDto 透出 deviceUid"
```

---

### Task 6: LAN 帧 uid + discovery 收发 + Device.uid

**Files:**
- Modify: `crates/app/src/lan/proto.rs`
- Modify: `crates/app/src/lan/discovery.rs`
- Test: 两个文件 tests

**Interfaces:**
- Produces:
  - `LanFrame::Ping/Pong` 加 `#[serde(default, skip_serializing_if="Option::is_none")] uid: Option<String>`
  - `Device { …, device_uid: Option<String> }`
  - `Discovery::start_for(friends, bind, tcp_port, scan_wait, identity, circle_host, uid: String, tx)`
  - `Registry::upsert(host, disp, ip, tcp, friend, chost, uid: Option<String>)`

- [x] **Step 1: 写失败测试**

```rust
// proto.rs：uid 往返 + None 不上线 + 旧帧可解
#[test]
fn ping_uid_roundtrips_and_is_omitted_when_none() {
    let f = LanFrame::Ping { v: PROTO_V1, host:"h".into(), disp:"d".into(), chost:None, uid: Some("uid-x".into()) };
    let b = udp_encode(&f);
    let back = udp_decode(&b).unwrap();
    match back { LanFrame::Ping { uid, .. } => assert_eq!(uid.as_deref(), Some("uid-x")), _ => panic!() }
    let f2 = LanFrame::Ping { v: PROTO_V1, host:"h".into(), disp:"d".into(), chost:None, uid: None };
    assert!(!String::from_utf8(udp_encode(&f2)).unwrap().contains("uid"), "None 不上线");
    // 旧帧无 uid 字段可解
    let old = r#"{"t":"ping","v":1,"host":"h","disp":"d"}"#;
    assert!(matches!(udp_decode(old.as_bytes()), Some(LanFrame::Ping { uid: None, .. })));
}

// discovery.rs：uid 变化要上报一次
#[test]
fn upsert_reports_uid_change() {
    let reg = Registry::default();
    assert!(reg.upsert("h","H","1.2.3.4",None,false,None,None).is_some());
    let d = reg.upsert("h","H","1.2.3.4",None,false,None,Some("uid-x".into())).expect("uid 变化须上报");
    assert_eq!(d.device_uid.as_deref(), Some("uid-x"));
}
```

- [x] **Step 2: 跑确认失败**：`cargo test -p app ping_uid_roundtrips upsert_reports_uid_change`
- [x] **Step 3: 实现**
  - `proto.rs`：Ping/Pong 加字段（含 `#[serde(default)]`）。
  - `discovery.rs`：
    - `Device` 加 `pub device_uid: Option<String>,`。
    - `Registry::upsert(..., uid: Option<String>)`：新建设 `device_uid: uid.clone()`；已有分支 `let uid_changed = d.device_uid != uid; d.device_uid = uid;` 上报条件 `(flip || chost_changed || uid_changed)`。
    - `sync_friends` 补行 `device_uid: None`；`upsert_test` 传 `None`。
    - `Discovery` 加字段 `uid: String`；`start_for` 增参 `uid: String`；`ping_frame` 填 `uid: Some(self.uid.clone())`；监听臂 `Ping`/`Pong` 解构取 `uid` 传入 `upsert`；pong 回包填 `uid: Some(self.uid.clone())`。
    - 所有 `upsert(...)` 调用点补 uid 实参。

- [x] **Step 4: 跑确认通过**：`cargo test -p app`（lan 相关）
- [x] **Step 5: 提交**

```bash
git add crates/app/src/lan/proto.rs crates/app/src/lan/discovery.rs
git commit -m "feat(lan): 帧带 deviceUid、discovery 收发与 Device.uid"
```

---

### Task 7: app 接线（AppState uid 槽 + launch 解析 + 注入 + 注册传 uid）

**Files:**
- Modify: `crates/app/src/state.rs`（uid 槽 + getter/installer）
- Modify: `crates/app/src/supervisor.rs`（launch 顶部解析、`Discovery::start_for` 与 `RosterConfig` 带 uid）
- Modify: `crates/app/src/commands.rs`（create_circle/join_circle 传 `state.uid()`）
- Modify: `crates/app/src/platform.rs`（`device_uid(handle).await`：android 插件 / 桌面 stub）
- Modify: `crates/app/gen/android/.../PlatformPlugin.kt`
- Test: `state.rs`（槽往返）+ `supervisor.rs` 不新增重测（launch 无 AppHandle 不可单测，靠 T9 e2e）

**Interfaces:**
- Consumes: `device::resolve_uid`（Task 1）、`Discovery::start_for(..., uid, ...)`（Task 6）、`RosterConfig.device_uid`（Task 4）、`onboard::create/join(.., uid)`（Task 3）。
- Produces: `AppState::install_uid(&self, uid: String)`、`AppState::uid(&self) -> String`。

- [x] **Step 1: 写失败测试**（state.rs）

```rust
#[test]
fn uid_slot_roundtrip() {
    let s = AppState::new(std::path::PathBuf::from("/tmp/oschat-uid-slot"));
    assert_eq!(s.uid(), "");
    s.install_uid("uid-x".into());
    assert_eq!(s.uid(), "uid-x");
}
```

- [x] **Step 2: 跑确认失败**：`cargo test -p app uid_slot_roundtrip`
- [x] **Step 3: 实现**
  - `state.rs`：`inner` 加 `uid: Mutex<String>`；`install_uid`/`uid`（clone）。
  - `platform.rs`：仿 `stage_for_send` 的 cfg 分支：
    ```rust
    #[cfg(target_os = "android")]
    pub async fn device_uid(handle: &AppHandle) -> Option<String> {
        use tauri::plugin::PluginHandle;
        let p: PluginHandle<...> = handle.plugin("oschat-platform")?...; // 照 stage_for_send 取 handle 的写法
        let v = p.run_mobile_plugin_async::<serde_json::Value>("deviceUid", serde_json::json!({})).await.ok()?;
        v.get("uid").and_then(|x| x.as_str()).map(|s| s.to_string())
    }
    #[cfg(not(target_os = "android"))]
    pub async fn device_uid(_h: &AppHandle) -> Option<String> { None }
    ```
    （插件句柄获取与返回值读取**逐字照 `stage_for_send`**，勿新造范式。）
  - `PlatformPlugin.kt`：
    ```kotlin
    @Command
    fun deviceUid(invoke: Invoke) {
        val id = Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID) ?: ""
        invoke.resolve(JSONObject().put("uid", id))
    }
    ```
    （`context`/`Settings` 的取法照本文件既有 `@Command` 的写法。）
  - `device.rs` 增加 `resolve_uid`（此处才引用 `platform::device_uid`）：
    ```rust
    pub async fn resolve_uid(handle: &tauri::AppHandle, dir: &Path) -> String {
        let platform = crate::platform::device_uid(handle).await.or_else(platform_uid_sync);
        derive_uid(platform.as_deref(), dir)
    }
    ```
  - `supervisor::launch` 顶部（取 dir 后、开库前）：
    ```rust
    let uid = crate::device::resolve_uid(&handle, &dir).await;
    state.install_uid(uid.clone());
    ```
  - LAN 启动：`LanService::start(dir, store)` → 加参 `LanService::start(dir, store, uid: String)`；内部 `Self::start_for(dir, store, udp_bind, tcp_bind, wait)` 同样加 `uid: String`，再传给 `Discovery::start_for(..., circle_host, uid, tx)`。**涟漪**：`crates/app/src/lan/mod.rs` 的 tests 里所有 `start_for(...)` 调用补 uid 实参（`grep -rn "start_for(" crates/app/src/lan`）。
  - osnet 装配（bootstrap）：构造 `RosterConfig { …, device_uid: uid }`。
  - `commands.rs` `create_circle`/`join_circle`：`osshare::onboard::create(&dir, &name, &state.uid())` / `join(&dir, &code, &name, &state.uid())`。

- [x] **Step 4: 跑确认通过**：`cargo test -p app uid_slot_roundtrip` + `cargo check -p app`
- [x] **Step 5: 提交**

```bash
git add crates/app/src/state.rs crates/app/src/supervisor.rs crates/app/src/commands.rs crates/app/src/platform.rs crates/app/gen/android
git commit -m "feat(app): launch 解析 uid 并注入 LAN/osnet/注册；AppState uid 槽"
```

---

### Task 8: 前端按 uid 合并（四条判据）

**Files:**
- Modify: `crates/app/ui/src/state.js`（`lanToCircle`）
- Test: `crates/app/ui/test/merge.test.js`（新建）

**Interfaces:**
- Consumes: `state.peers[].deviceUid`、`state.lan.devices[].deviceUid`（无则 `undefined`）。
- Produces: `lanToCircle(s)` 仍返回 `Map<lanHostname, circleHostname>`。

- [x] **Step 1: 写失败测试**（新建 `test/merge.test.js`）

```js
import test from 'node:test'
import assert from 'node:assert/strict'
import { initialState, lanToCircle } from '../src/state.js'

function withPeersLan(peers, devices) {
  const s = initialState()
  s.peers = peers
  s.lan = { devices, scanning: false }
  return s
}

test('uid 相同（名字不同）→ 并成一具', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'Mac', deviceUid: 'uid-X' }],
    [{ hostname: 'lan-1', displayName: '别的名字', deviceUid: 'uid-X', circleHost: null }],
  )
  assert.equal(lanToCircle(s).get('lan-1'), 'dev-1')
})

test('名字相同但 uid 不同 → 绝不并 (I2)', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'Mac', deviceUid: 'uid-X' }],
    [{ hostname: 'lan-1', displayName: 'Mac', deviceUid: 'uid-Y', circleHost: null }],
  )
  assert.equal(lanToCircle(s).has('lan-1'), false)
})

test('局域网无 uid、但 chost 命中 → 回退并 (I3)', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'Mac', deviceUid: '' }],
    [{ hostname: 'lan-1', displayName: 'Mac', deviceUid: null, circleHost: 'dev-1' }],
  )
  assert.equal(lanToCircle(s).get('lan-1'), 'dev-1')
})

test('uid 与任何 peer 都不同 → 不并', () => {
  const s = withPeersLan(
    [{ hostname: 'dev-1', displayName: 'A', deviceUid: 'uid-X' }],
    [{ hostname: 'lan-1', displayName: 'B', deviceUid: 'uid-Z', circleHost: 'dev-1' }],
  )
  // 有 uid 时以 uid 为准，不因 chost 命中而并
  assert.equal(lanToCircle(s).has('lan-1'), false)
})
```

- [x] **Step 2: 跑确认失败**：`cd crates/app/ui && npm test -- test/merge.test.js`（或 `node --test test/merge.test.js`）
Expected: FAIL（`lanToCircle` 仍按 chost 旧判据）

- [x] **Step 3: 实现** `state.js::lanToCircle`

```js
export function lanToCircle(s) {
  const byUid = new Map()
  for (const p of s.peers) if (p.deviceUid) byUid.set(p.deviceUid, p.hostname)
  const inRoster = new Set(s.peers.map((p) => p.hostname))
  const m = new Map()
  for (const d of s.lan.devices) {
    if (d.deviceUid) {
      const hit = byUid.get(d.deviceUid)
      if (hit) m.set(d.hostname, hit)          // 主键：uid 相等
    } else if (d.circleHost && inRoster.has(d.circleHost)) {
      m.set(d.hostname, d.circleHost)          // 回退：旧对端报圈子名
    }
  }
  return m
}
```

- [x] **Step 4: 跑确认通过**：`cd crates/app/ui && npm test`
Expected: 既有 392 + 新增 4 全绿

- [x] **Step 5: 提交**

```bash
git add crates/app/ui/src/state.js crates/app/ui/test/merge.test.js
git commit -m "feat(ui): lanToCircle 按 deviceUid 合并（缺 uid 回退 chost）+ 四条判据"
```

---

### Task 9: 门全量复量 + 部署 + 三载体 + 真机三格

**Files:** 无源码改动（不改代码）；仅门与载体。

- [x] **Step 1: 全量离线门**

```bash
cargo test -p app -p osnet -p intro-svc -p osshare
cargo clippy --workspace --all-targets -- -D warnings
cd crates/app/ui && npm test && npm run build
cd /Users/alleyfrost/projects/apps/os-chat
node scripts/m3/es_floor_judge.mjs crates/app/ui/dist
bash scripts/m2/ui_budget.sh
```
Expected: 全绿。

- [x] **Step 2: intro-svc 重新部署到 VPS**（roster 才会下发 uid）。
  - 走既有 `deploy_vps.sh`/发布流程；部署前后各拉一次 `/health` 与一名成员 roster，确认含 `device_uid` 键。**此步需与用户确认窗口，不擅自操作线上。**

- [x] **Step 3: 三载体重编（各自「一档一次合法重编」）**
  - debug APK：`bash scripts/m3/android_apk.sh` → `adb install -r …`。
  - release APK：`bash scripts/m3/android_apk_release.sh`（注意与 debug 签名不同，装需卸载；不强求本次）。
  - 桌面 `.app`：`bash scripts/m4/desktop_bundle.sh`。

- [ ] **Step 4: 真机三格**
  1. 手机 + Mac 同圈同网 → 环上一具 Mac（并）。【2026-11-28 已证：用户真机截图里手机环上只剩一具 Mac】
  2. 改 Mac 显示名 → 仍一具（uid 稳定）。【待复验（新桌面载体已换、Identity 直连帧已进产物）】
  3. 第三台设备加入 → 各自独立（uid 不同不并）。【待第三台设备】
  记录读数；环境阻塞 ≠ PASS ≠ FAIL。

- [ ] **Step 5: 台账 + 提交**
  【未按原文执行：仓内验收记录改由 `docs/DEVELOPMENT.md` §14 承载；执行台账落在本地 `.superpowers/sdd/2026-11-28-device-uid/progress.md`（gitignore，不入库）】

```bash
git add docs/superpowers/
git commit -m "docs: deviceUid 验收台账（三载体 + 真机三格）"
```

---

## Self-Review（作者自查）

- **Spec 覆盖**：§3→T1/T7；§4.1→T2；§4.2→T3；§4.3→T4；§4.4→T5；§5→T6；§6→T8；§7 回退→T8 判据③；§9 验收→T9。§4.1 的 seen 回填→T2（`Option<Json>` 兼容旧无体，axum 0.8.9 支持）。
- **顺序依赖**：T5（dto）引用 `Device.device_uid`，故 **先 T6 再 T5**；或 T5 仅加 DTO 字段、测试延到 T6 后。执行者按依赖调序。
- **类型一致性**：uid 串 `uid-<32hex>` 全程一致；`device_uid` 字段名（snake）在 Rust/JSON、`deviceUid`（camel）在前端——`#[serde(rename_all="camelCase")]` 已在 PeerDto/LanPeerDto 上，故 Rust `device_uid` → JSON `deviceUid`。
- **已知简化**：Windows machine-id 采集留空（本档 target=macOS/Android）；`device::resolve_uid` 的 Android 分支按 `stage_for_send` 范式实现。
