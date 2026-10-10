# M1 入网闭环 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 两台桌面设备通过 6 位匹配码完成入网闭环：创建/加入圈子、互 ping、名单互见且 app 层在线状态正确。

**Architecture:** 单 Rust workspace 四成员：`osshare-proto`（控制帧编解码）→ `osnet`（内嵌 easytier-core v2.7.0 用户态数据面 + roster 同步 + 心跳控制引擎）→ `intro-svc`（axum+SQLite 匹配码/名单服务）→ `osctl`（CLI，M2 Tauri 后端的同层替身）。上游 API 只被 osnet 触碰（P1 隔离墙）。

**Tech Stack:** Rust 2021 / tokio 1(full) / easytier + easytier-core git tag v2.7.0 features=["smoltcp"] / axum 0.8 / sqlx 0.8 (sqlite-bundled) / clap 4 / thiserror 2 / async-trait / reqwest 0.12 (rustls) / rand 0.9 / uuid 1(v4)

**Spec:** `docs/superpowers/specs/2026-10-10-m1-onboarding-design.md`（本计划从它论证）；上位 `docs/superpowers/specs/2026-10-10-oschat-cross-device-sync-design.md`；M0 输入 `docs/superpowers/probes/2026-10-10-m0-dataplane-result.md`（三条件 (a)(b)(c) 与错误映射表是硬要求）

## Global Constraints

- easytier 依赖：`git = "https://github.com/EasyTier/EasyTier.git", tag = "v2.7.0"`，仅 `crates/osnet`（与 `probe/`）允许出现；不 fork 不 vendor（P1）。osnet 需同时依赖 facade `easytier` 与 `easytier-core`（`DataPlaneError/DataPlaneTcpStream/InstanceManager` 等类型在 `easytier_core::gateway`、`easytier_core::instance::manager`；facade `native_cli_instance_manager` 在 feature `management` 默认开启下可用——M0 探针已实证同一 tag 编译通过，引用点 `probe/src/bin/node.rs:6-7,69-75`）。
- 生成的实例 TOML 必须含 `[flags] no_tun = true`（M0：非 root macOS 缺它直接启动失败）。
- `data_plane_tcp_bind` 前必须轮询 `is_ready()`/`latest_error()`，30s 未就绪硬失败（node.rs:81-88 形态）。
- 发送侧必须显式 `shutdown()` 才有 EOF（M0 条件 (c)）。
- 心跳默认参数：tick 5s、miss_limit 3（判定离线 15s）、帧写超时 2s、dial 超时 5s、重连退避 1/2/4/8/16/30s ±30% jitter；测试可用环境变量 `OSNET_HB_TICK_MS` 覆盖 tick（仅限测试/开发）。
- 不自建心跳/写超时即违反 M0 条件 (b)——控制引擎没有任何"等流自己报错"的路径。
- 错误对外只有 `OsnetError { Unreachable | Timeout | Handshake | Config }`；`NoOverlayRoute`→Unreachable 与 `DeadlineExceeded`→Timeout **不得合并**（M0 表原文）。osctl 用户面不打印上游错误原文。
- 端口常量：控制端口 7442（虚IP 上）、hub 物理监听 tcp://0.0.0.11010 写法为 `tcp://0.0.0.0:11010`、intro-svc 默认 7540（测试用 17540）。
- 匹配码：6 位纯数字、一次性、默认 24h、可刷新可吊销；redeem 限速 3/min+10/h/IP，create 5/h/IP；不锁定用户。
- 虚IP：每圈子 `10.77.0.2..254/24` 由 intro-svc 顺序分配；hostname `dev-<n>`。
- 集成验收 RSS 门禁：单实例 ≤ 40960 KB（M0 基线 27MB 量级）。
- rustc ≥ 1.95（上游 rust-version）；macOS 需 protoc（已装 libprotoc 36.2，勿重复安装）。
- 分工（master §8）：实现方负责单元/集成/脚本/build；真机与 VPS 实测、dev 服务启停归用户。
- 每步绿了立即 `git commit`；提交信息风格对齐现有 log（`feat(m1):` / `test(m1):` / `docs(m1):` / `chore(m1):`）。

---

### Task 1: workspace 脚手架 + osshare-proto 帧编解码

**Files:**
- Create: `Cargo.toml`（workspace 根）、`crates/osshare-proto/Cargo.toml`、`crates/osshare-proto/src/lib.rs`、`crates/osshare-proto/tests/codec.rs`
- Create: `crates/osnet/Cargo.toml`（空 lib 占位）、`crates/osnet/src/lib.rs`、`crates/intro-svc/Cargo.toml`+`src/lib.rs`+`src/main.rs`（空壳）、`crates/osctl/Cargo.toml`+`src/main.rs`（空壳）

**Interfaces:**
- Produces：
  - `osshare_proto::{MAX_FRAME_LEN: u32, PROTO_VERSION: u8}`
  - `osshare_proto::KnownMsg { Hello{proto:u8,hostname:String,display_name:String}, Ping{seq:u64,ts_millis:u64}, Pong{seq:u64}, RosterHint, Bye{reason:String} }`（`#[serde(tag="type", rename_all="snake_case")]`）
  - `osshare_proto::Msg { Known(KnownMsg), Unknown(serde_json::Value) }`（`#[serde(untagged)]`）
  - `pub async fn encode<W: tokio::io::AsyncWrite + Unpin>(w:&mut W, msg:&Msg) -> std::io::Result<()>`（4B BE 长度+JSON+flush，**不 shutdown**）
  - `pub async fn decode<R: tokio::io::AsyncRead + Unpin>(r:&mut R) -> std::io::Result<Option<Msg>>`（`Ok(None)`=头部干净 EOF；body 中途 EOF=Err；>64KiB=Err；未知 type→`Msg::Unknown`）

- [ ] **Step 1: workspace 根与成员占位**

写根 `Cargo.toml`：

```toml
[workspace]
resolver = "2"
members = ["crates/osshare-proto", "crates/osnet", "crates/intro-svc", "crates/osctl"]
exclude = ["probe"]
```

根 `.gitignore` 追加一行 `/target`（probe 有自己的 ignore 不动）。各成员最小占位：`osshare-proto/Cargo.toml`：

```toml
[package]
name = "osshare-proto"
version = "0.1.0"
edition = "2021"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["io-util"] }

[dev-dependencies]
tokio = { version = "1", features = ["full"] }
```

其余三 crate：`[package]` + `tokio 1 full` +（osnet 暂不放 easytier 依赖，Task 3 加）+ 各自空 `src/lib.rs`/`src/main.rs`（main 是 `fn main() {}`）。osnet 是 lib crate。跑 `cargo check --workspace` 必须通过——通过即证明成员摆对了。

- [ ] **Step 2: 写失败测试（codec）**

`crates/osshare-proto/tests/codec.rs` 全文：

```rust
use osshare_proto::{encode, decode, KnownMsg, Msg, MAX_FRAME_LEN, PROTO_VERSION};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn all() -> Vec<Msg> {
    vec![
        Msg::Known(KnownMsg::Hello { proto: PROTO_VERSION, hostname: "dev-1".into(), display_name: "MBA \"work\"".into() }),
        Msg::Known(KnownMsg::Ping { seq: 7, ts_millis: 1728000000000 }),
        Msg::Known(KnownMsg::Pong { seq: 7 }),
        Msg::Known(KnownMsg::RosterHint),
        Msg::Known(KnownMsg::Bye { reason: "leaving".into() }),
    ]
}

#[tokio::test]
async fn roundtrip_all_known_types() {
    for msg in all() {
        let (mut r, mut w) = tokio::io::duplex(4096);
        let m = msg.clone();
        let (rx, res) = tokio::join!(
            async move { decode(&mut r).await },
            async move { encode(&mut w, &m).await }
        );
        res.unwrap();
        assert_eq!(rx.unwrap().as_ref(), Some(&msg), "{msg:?}");
    }
}

#[tokio::test]
async fn clean_eof_is_none() {
    let (r, _w) = tokio::io::duplex(16);
    drop(_w);
    let mut r = r;
    assert_eq!(decode(&mut r).await.unwrap(), None);
}

#[tokio::test]
async fn truncated_body_is_err() {
    let (mut r, mut w) = tokio::io::duplex(64);
    w.write_u32(10).await.unwrap(); // 声称 10 字节
    w.write_all(b"abc").await.unwrap(); // 只给 3 字节
    w.shutdown().await.unwrap(); // 关写端 → 读侧 EOF
    assert!(decode(&mut r).await.is_err());
}

#[tokio::test]
async fn oversized_len_rejected() {
    let (mut r, mut w) = tokio::io::duplex(64);
    w.write_u32(MAX_FRAME_LEN + 1).await.unwrap();
    assert!(decode(&mut r).await.is_err());
}

#[tokio::test]
async fn unknown_type_decodes_as_unknown() {
    let (mut r, mut w) = tokio::io::duplex(4096);
    let json = br#"{"type":"clipboard_sync","x":1}"#;
    let (rx, _) = tokio::join!(
        async move { decode(&mut r).await },
        async move {
            w.write_u32(json.len() as u32).await.unwrap();
            w.write_all(json).await.unwrap();
        }
    );
    match rx.unwrap().unwrap() {
        Msg::Unknown(v) => assert_eq!(v["type"], "clipboard_sync"),
        other => panic!("expected Unknown, got {other:?}"),
    }
}

#[tokio::test]
async fn invalid_json_is_err() {
    let (mut r, mut w) = tokio::io::duplex(64);
    let bad = b"{not json";
    let (rx, _) = tokio::join!(
        async move { decode(&mut r).await },
        async move {
            w.write_u32(bad.len() as u32).await.unwrap();
            w.write_all(bad).await.unwrap();
        }
    );
    assert!(rx.is_err());
}
```

- [ ] **Step 3: 跑测试确认失败**

Run: `cargo test -p osshare-proto`
Expected: 编译失败（`could not find encode` 或未解析项），非 0 退出。

- [ ] **Step 4: 实现 lib.rs**

`crates/osshare-proto/src/lib.rs` 全文：

```rust
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const MAX_FRAME_LEN: u32 = 64 * 1024;
pub const PROTO_VERSION: u8 = 1;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KnownMsg {
    Hello { proto: u8, hostname: String, display_name: String },
    Ping { seq: u64, ts_millis: u64 },
    Pong { seq: u64 },
    RosterHint,
    Bye { reason: String },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Msg {
    Known(KnownMsg),
    Unknown(serde_json::Value),
}

pub async fn encode<W: tokio::io::AsyncWrite + Unpin>(w: &mut W, msg: &Msg) -> std::io::Result<()> {
    let json = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if json.len() as u32 > MAX_FRAME_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame too large"));
    }
    w.write_u32(json.len() as u32).await?;
    w.write_all(&json).await?;
    w.flush().await
}

pub async fn decode<R: tokio::io::AsyncRead + Unpin>(r: &mut R) -> std::io::Result<Option<Msg>> {
    let mut hdr = [0u8; 4];
    let mut off = 0;
    while off < 4 {
        let n = r.read(&mut hdr[off..]).await?;
        if n == 0 {
            // 头部未读到任何字节即 EOF → 干净关闭；读到半截是协议错误
            return if off == 0 { Ok(None) } else { Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)) };
        }
        off += n;
    }
    let len = u32::from_be_bytes(hdr);
    if len > MAX_FRAME_LEN {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame over 64KiB"));
    }
    let mut buf = vec![0u8; len as usize];
    let mut off = 0;
    while off < buf.len() {
        let n = r.read(&mut buf[off..]).await?;
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        off += n;
    }
    let v: serde_json::Value = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let msg = serde_json::from_value::<Msg>(v.clone())
        .unwrap_or(Msg::Unknown(v));
    Ok(Some(msg))
}
```

注意：`Msg` 用 `untagged`，`KnownMsg` 内部是 internally-tagged（`{"type":"ping",...}`），未知/坏 tag 落到 `Unknown(Value)`——`truncated_body_is_err` 里 body 半途 EOF 走 Err 分支，`clean_eof_is_none` 走 `Ok(None)`。

- [ ] **Step 5: 跑测试确认通过**

Run: `cargo test -p osshare-proto`
Expected: 6 passed, 0 failed。

- [ ] **Step 6: 提交**

```bash
git add Cargo.toml .gitignore crates/
git commit -m "feat(m1): workspace 脚手架 + osshare-proto 帧编解码（6 项 codec 测试）"
```

---

### Task 2: hub 预检探针（R2 决策）+ 真并发全双工补验（M0 遗留）

**Files:**
- Create: `probe/src/bin/hub.rs`、`probe/src/bin/concurrent.rs`、`scripts/m1/hub_preflight.sh`、`probe/hub-preflight.md`（运行后写结论）
- Modify: 无（`probe/Cargo.toml` 无需变化——新 bin 自动发现）

**Interfaces:**
- Consumes: M0 已验证的 facade 启动形态（`probe/src/bin/node.rs:69-91`）。
- Produces: 决策输入——「bootstrap hub 可行/不可行 → 集成测试拓扑」写入 `probe/hub-preflight.md`；后续任务引用其结论，不引用代码。

- [ ] **Step 1: 写 hub.rs（throwaway，探针风格照抄 node.rs）**

`probe/src/bin/hub.rs`：三个 role——`hub`（**无 [network_identity]**、无 ipv4、监听 tcp://0.0.0.0:11010）、`client`（`--net`、`--id 1|2`，ipv4=10.77.0.<id>/24，peer 指 hub；`--send-mb N` 连到对端 10022 传 N MB 打印 sha 与 `CLIENT-<id>-SENT`；缺省只 bind 10022 收流，EOF 后打印 `CLIENT-<id>-GOT sha256=<hex>`）、`isolate`（属于**另一个网络** `--net m1-iso`，ipv4 10.77.0.9/24，peer 指同一 hub；启动后尝试 `data_plane_tcp_connect(10.77.0.1:10022)` 5s 超时一次——**失败即打印 `ISOLATE-OK <err debug>` 退出 0；若连上/发通打印 `ISOLATE-LEAK` 退出 1**）。

配置模板（写进代码常量，format! 填 net/id）：

```rust
const CFG_HUB: &str = r#"
hostname = "hub"
instance_name = "hub"
listeners = ["tcp://0.0.0.0:11010"]

[flags]
no_tun = true
"#;

fn cfg_client(net: &str, id: u8) -> String {
    format!(r#"
hostname = "cli-{id}"
instance_name = "cli-{id}"
ipv4 = "10.77.0.{id}/24"
peer = [{{ uri = "tcp://127.0.0.1:11010" }}]

[flags]
no_tun = true

[network_identity]
network_name = "{net}"
network_secret = "preflight-secret"
"#)
}
```

其余结构（manager 创建、is_ready 轮询、sha hex32、shutdown 发 FIN）原样复制 node.rs 已验证写法；`--role isolate` 走一次性 connect 判定。hub role 就绪后 `tokio::time::sleep(Duration::from_secs(3600))` 等脚本 kill。

- [ ] **Step 2: 写 concurrent.rs（真并发全双工，同进程双实例互发不同 pattern）**

同进程起 CFG_A/CFG_B 双实例（照抄 loopback.rs 的双实例与 ready 轮询），然后**同时**跑两条独立 stream：A→B 256MB pattern 0xAB（bind 口 10023 由 A 侧 serve、B 拨入）与 B→A 256MB pattern 0xCD（A 侧 serve 口 10024? 方向自定，两条口不同），用 `tokio::try_join!` 并发。四条半（2 发 2 收）各自 sha 后硬断言：

```rust
anyhow::ensure!(sha_ab == sha_of(0xAB, 256), "A->B concurrent sha mismatch");
anyhow::ensure!(sha_ba == sha_of(0xCD, 256), "B->A concurrent sha mismatch");
println!("CONCURRENT PASS (2x256MB simultaneous)");
```

`sha_of(pattern, mb)` 现算：256 次 1MB `vec![p;1<<20]` 过 sha2（与发送侧同构造，独立于传输）。M0 只测过顺序两向——这条补「同时双向」遗留项。

- [ ] **Step 3: 写 scripts/m1/hub_preflight.sh 并跑通**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN=probe/target/debug
cargo build -p m0-probe --bin hub --bin concurrent
"$BIN/hub" --role hub & HUB=$!
trap 'kill $HUB 2>/dev/null || true' EXIT
sleep 1
"$BIN/hub" --role client --net m1-preflight --id 1 & C1=$!
"$BIN/hub" --role client --net m1-preflight --id 2 --send-mb 8 & C2=$!
wait $C2; kill $C1 2>/dev/null || true   # C2 打印 CLIENT-2-SENT 且 C1 侧收到（C2 等 EOF 后自行退出？不——C1 是接收方，见下）
# 实际等待策略：C1（接收）打印 CLIENT-1-GOT 后自然退出；C2（发送）打印 CLIENT-2-SENT 后自然退出。
wait $C1
"$BIN/hub" --role isolate --net m1-iso & I=$!
wait $I   # ISOLATE-OK 退出 0 / ISOLATE-LEAK 退出 1
"$BIN/concurrent"
echo "HUB PREFLIGHT + CONCURRENT PASS"
```

（脚本作者注意：写脚本时先跑单进程手动验证各 role 输出顺序，再定稿 wait/kill 顺序——上面是骨架，两等待语义以 CLIENT-*-SENT/GOT 均为自退出为准。）

Run: `bash scripts/m1/hub_preflight.sh`
Expected: 末行 `HUB PREFLIGHT + CONCURRENT PASS`。

- [ ] **Step 4: 写 probe/hub-preflight.md 记录结论（决策门）**

记录：hub 无网络身份是否被 client 接受、跨设备经 hub 转发数据面是否连通、异网络 isolate 是否失败（引错误原文）、并发双向 sha 是否一致。**判定**：全过 → Task 9 集成用 hub 拓扑（R2 不触发）；hub 不接受无身份 client → 记录并启用 R2 回退（bootstrap 改由 intro-svc 下发各设备物理 listener URI，集成脚本同机直连），后续任务按回退执行并在 ledger 记 Ruling。

- [ ] **Step 5: 提交**

```bash
git add probe/src/bin/hub.rs probe/src/bin/concurrent.rs probe/hub-preflight.md scripts/m1/hub_preflight.sh
git commit -m "probe(m1): hub 预检与真并发全双工补验 — R2 决策记录"
```

---

### Task 3: osnet — 配置生成、错误映射、实例生命周期、Transport 抽象

**Files:**
- Modify: `crates/osnet/Cargo.toml`、`crates/osnet/src/lib.rs`
- Create: `crates/osnet/src/{error.rs, config.rs, instance.rs, transport.rs}`、`crates/osnet/tests/toml_parse.rs`、`crates/osnet/tests/dataplane.rs`

**Interfaces:**
- Produces：
  - `osnet::OsnetError`（四元）+ `osnet::error::classify_dataplane(&DataPlaneError) -> OsnetError`
  - `osnet::OsnetConfig { network_name, network_secret, hostname, instance_name, virtual_ipv4, peer_uris: Vec<String>, physical_listener: Option<String>, intro_url, device_token }`（`Clone+Debug`）；`OsnetConfig::to_toml(&self) -> String`
  - `osnet::NetworkInstance::{start(&OsnetConfig) -> Result<Self,OsnetError>, instance() -> Arc<NativeCoreInstance>, wait_ready(Duration) -> Result<(),OsnetError>, stop(self) -> Result<(),OsnetError>}`
  - `osnet::transport::{BoxedRead, BoxedWrite, Listener, Transport}`：

```rust
pub type BoxedRead = Box<dyn tokio::io::AsyncRead + Unpin + Send>;
pub type BoxedWrite = Box<dyn tokio::io::AsyncWrite + Unpin + Send>;
pub type BoxedListener = Box<dyn Listener + Send>;
#[async_trait::async_trait]
pub trait Listener: Send {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError>;
}
#[async_trait::async_trait]
pub trait Transport: Send + Sync + 'static {
    async fn dial(&self, dst: std::net::SocketAddr, timeout: std::time::Duration)
        -> Result<(BoxedRead, BoxedWrite), OsnetError>;
    async fn bind(&self, port: u16, timeout: std::time::Duration)
        -> Result<BoxedListener, OsnetError>;
}
```

  - `osnet::Stream`（dataplane 流 newtype，实现上述两半的拆分出口）、`osnet::DataplaneTransport`
- Consumes: hub.rs 不依赖；Task 4 用 `Transport` 做控制引擎与 TCP 测试。

- [ ] **Step 1: 加依赖**

`crates/osnet/Cargo.toml`：

```toml
[package]
name = "osnet"
version = "0.1.0"
edition = "2021"

[dependencies]
easytier = { git = "https://github.com/EasyTier/EasyTier.git", tag = "v2.7.0", features = ["smoltcp"] }
easytier-core = { git = "https://github.com/EasyTier/EasyTier.git", tag = "v2.7.0", features = ["smoltcp"] }
osshare-proto = { path = "../osshare-proto" }
tokio = { version = "1", features = ["full"] }
async-trait = "0.1"
thiserror = "2"
serde = { version = "1", features = ["derive"] }
tracing = "0.1"
uuid = "1"

[dev-dependencies]
sha2 = "0.10"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
```

两个 git 依赖同 tag → cargo 共用同一 checkout（`8b7f1f01…`），无版本分裂。**执行前核实**（M0 教训：路径先对 v2.7.0 复核）：

```bash
C=$(echo ~/.cargo/git/checkouts/easytier-af9fb4bbe1f7758c/8b7f1f0)
grep -n "pub use" $C/easytier-core/src/gateway/mod.rs | grep -i dataplane
grep -n "pub fn data_plane_tcp_connect\|pub async fn data_plane_tcp_connect" $C/easytier-core/src/instance/data_plane_extension.rs
grep -n "pub async fn delete_network_instances" $C/easytier-core/src/instance/manager.rs
```

Expected: gateway 顶层 re-export dataplane 类型（探针 import `crate::gateway::{DataPlaneError, DataPlaneTcpStream}` 已证）；`data_plane_tcp_connect` 与 `delete_network_instances` 存在。任一 grep 落空 → 停下 BLOCKED，报告实际路径。

- [ ] **Step 2: 写失败测试 tests/toml_parse.rs**

```rust
use osnet::{OsnetConfig};

fn cfg() -> OsnetConfig {
    OsnetConfig {
        network_name: "oschat-ab12cd34".into(),
        network_secret: "s3cr3't\"quote".into(),
        hostname: "dev-1".into(),
        instance_name: "dev-1-4242".into(),
        virtual_ipv4: "10.77.0.2/24".into(),
        peer_uris: vec!["tcp://127.0.0.1:11010".into()],
        physical_listener: None,
        intro_url: "http://127.0.0.1:17540".into(),
        device_token: "tok".into(),
    }
}

#[test]
fn toml_contains_no_tun_and_identity() {
    let t = cfg().to_toml();
    assert!(t.contains("no_tun = true"));
    assert!(t.contains("hostname = \"dev-1\""));
    assert!(t.contains("ipv4 = \"10.77.0.2/24\""));
    assert!(t.contains("tcp://127.0.0.1:11010"));
}

#[test]
fn toml_escapes_quotes_in_secret() {
    let t = cfg().to_toml(); // secret 含单双引号
    // 用真实 loader 解析即最强断言：解析失败 panic
    easytier_core::config::toml::TomlConfigLoader::new_from_str(&t).unwrap();
}

#[test]
fn physical_listener_present_when_set() {
    let mut c = cfg();
    c.physical_listener = Some("tcp://0.0.0.0:21001".into());
    let t = c.to_toml();
    assert!(t.contains("listeners = [\"tcp://0.0.0.0:21001\"]"));
    easytier_core::config::toml::TomlConfigLoader::new_from_str(&t).unwrap();
}
```

- [ ] **Step 3: 实现 error.rs / config.rs**

`error.rs`：

```rust
use easytier_core::gateway::{DataPlaneError, DataPlaneErrorKind};
use thiserror::Error;

#[derive(Error, Debug, Clone)]
pub enum OsnetError {
    #[error("unreachable: {0}")] Unreachable(String),
    #[error("timeout: {0}")] Timeout(String),
    #[error("handshake: {0}")] Handshake(String),
    #[error("config: {0}")] Config(String),
}

/// M0 结论表落地：NoOverlayRoute=即时离线，DeadlineExceeded=卡满超时——分类不得合并。
pub fn classify_dataplane(e: &DataPlaneError) -> OsnetError {
    let msg = format!("{:?}: {}", e.kind(), e.message());
    match e.kind() {
        DataPlaneErrorKind::NoOverlayRoute => OsnetError::Unreachable(msg),
        k if matches!(k, DataPlaneErrorKind::InstanceStopped
            | DataPlaneErrorKind::HandleClosed | DataPlaneErrorKind::Cancelled) => OsnetError::Unreachable(msg),
        DataPlaneErrorKind::DeadlineExceeded | DataPlaneErrorKind::PathNotReady => OsnetError::Timeout(msg),
        // Handshake 无实测形态（M0），VPS 次验收采集后在此补分支（设计 §9 R3）。
        _ => OsnetError::Timeout(msg),
    }
}
```

`config.rs`：`OsnetConfig` 结构如 Interfaces 所示；`to_toml` 用 `format!` + `{:?}` 转义（引号安全由测试证）：

```rust
fn q(s: &str) -> String { format!("{:?}", s) }

impl OsnetConfig {
    pub fn to_toml(&self) -> String {
        let listeners = self.physical_listener.as_ref()
            .map(|l| format!("listeners = [{}]\n", q(l))).unwrap_or_default();
        let peers = if self.peer_uris.is_empty() { String::new() } else {
            let items: Vec<String> = self.peer_uris.iter().map(|u| format!("{{ uri = {} }}", q(u))).collect();
            format!("peer = [{}]\n", items.join(", "))
        };
        format!(
            "hostname = {}\ninstance_name = {}\nipv4 = {}\n{}{}\n[flags]\nno_tun = true\n\n[network_identity]\nnetwork_name = {}\nnetwork_secret = {}\n",
            q(&self.hostname), q(&self.instance_name), q(&self.virtual_ipv4), listeners, peers,
            q(&self.network_name), q(&self.network_secret)
        )
    }
}
```

Run `cargo test -p osnet --test toml_parse` → 先 FAIL（未实现）后 PASS。

- [ ] **Step 4: instance.rs + transport.rs 实现**

`instance.rs`（形态=已验证的 node.rs:69-91 + manager.stop API）：

```rust
use std::time::{Duration, Instant};
use easytier::instance::factory::{native_cli_instance_manager, NativeCoreInstance, NativeInstanceManager};
use easytier_core::common::config::{ConfigFileControl, TomlConfigLoader};
use uuid::Uuid;
use crate::config::OsnetConfig;
use crate::error::OsnetError;

pub struct NetworkInstance {
    manager: NativeInstanceManager,
    id: Uuid,
}

impl NetworkInstance {
    pub fn start(cfg: &OsnetConfig) -> Result<Self, OsnetError> {
        let manager = native_cli_instance_manager();
        let loader = TomlConfigLoader::new_from_str(&cfg.to_toml())
            .map_err(|e| OsnetError::Config(e.to_string()))?;
        let id = manager
            .run_network_instance(loader, ConfigFileControl::new(None, Default::default()))
            .map_err(|e| OsnetError::Config(e.to_string()))?;
        Ok(Self { manager, id })
    }
    pub fn instance(&self) -> std::sync::Arc<NativeCoreInstance> {
        self.manager.instance(self.id).expect("instance must exist")
    }
    pub async fn wait_ready(&self, timeout: Duration) -> Result<(), OsnetError> {
        // bind 不等 runtime ready —— M0 实测缺口，轮询形态照抄 node.rs:81-88
        let inst = self.instance();
        let t = Instant::now();
        while !inst.is_ready() {
            if let Some(e) = inst.latest_error() {
                return Err(OsnetError::Config(format!("instance failed to start: {e}")));
            }
            if t.elapsed() > timeout {
                return Err(OsnetError::Config("instance not ready in time".into()));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Ok(())
    }
    pub async fn stop(self) -> Result<(), OsnetError> {
        self.manager
            .delete_network_instances(&[self.id])
            .await
            .map_err(|e| OsnetError::Config(format!("stop failed: {e}")))?;
        Ok(())
    }
}
```

（`run_network_instance` 返回的 id 类型按 manager 源码为 `Uuid`；`delete_network_instances(&[id])` 的入参形态以 manager.rs:398 签名实测为准，不符则按签名调整并在 report 记录——M0 教训：计划代码非圣经。）

`transport.rs`：

```rust
use std::net::SocketAddr;
use std::time::Duration;
use async_trait::async_trait;
use easytier_core::gateway::{DataPlaneTcpListener, DataPlaneTcpStream};
use easytier::instance::factory::NativeCoreInstance;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use crate::error::{classify_dataplane, OsnetError};

pub type BoxedRead = Box<dyn tokio::io::AsyncRead + Unpin + Send>;
pub type BoxedWrite = Box<dyn tokio::io::AsyncWrite + Unpin + Send>;

#[async_trait]
pub trait Listener: Send {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError>;
}

#[async_trait]
pub trait Transport: Send + Sync + 'static {
    async fn dial(&self, dst: SocketAddr, timeout: Duration) -> Result<(BoxedRead, BoxedWrite), OsnetError>;
    async fn bind(&self, port: u16, timeout: Duration) -> Result<Box<dyn Listener + Send>, OsnetError>;
}

fn split_stream(s: DataPlaneTcpStream) -> (BoxedRead, BoxedWrite) {
    let (r, w) = tokio::io::split(s); // (ReadHalf, WriteHalf) —— M0 carry-over 顺序结论
    (Box::new(r), Box::new(w))
}

pub struct DataPlaneListener(DataPlaneTcpListener);
#[async_trait]
impl Listener for DataPlaneListener {
    async fn accept(&mut self) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let (s, _peer) = self.0.accept().await
            .map_err(classify_io)?;
        Ok(split_stream(s))
    }
}

fn classify_io(e: std::io::Error) -> OsnetError {
    OsnetError::Timeout(format!("io error: {e}")) // 流层 io 错多为停滞/黑洞族（M0 表 3）
}

pub struct DataplaneTransport { inst: std::sync::Arc<NativeCoreInstance> }

impl DataplaneTransport {
    pub fn new(inst: std::sync::Arc<NativeCoreInstance>) -> Self { Self { inst } }
}

#[async_trait]
impl Transport for DataplaneTransport {
    async fn dial(&self, dst: SocketAddr, timeout: Duration) -> Result<(BoxedRead, BoxedWrite), OsnetError> {
        let s = self.inst.data_plane_tcp_connect(dst, timeout).await
            .map_err(|e| classify_dataplane(&e))?;
        Ok(split_stream(s))
    }
    async fn bind(&self, port: u16, timeout: Duration) -> Result<Box<dyn Listener + Send>, OsnetError> {
        let l = self.inst.data_plane_tcp_bind(port, timeout).await
            .map_err(|e| classify_dataplane(&e))?;
        Ok(Box::new(DataPlaneListener(l)))
    }
}
```

（`DataPlaneTcpListener/DataPlaneTcpStream` 的 import 路径以 Step 1 的 gateway re-export 为准；`accept` 返回 `(stream, SocketAddr)` 由 node.rs:100 实证。）

- [ ] **Step 5: 双实例数据面集成测试 tests/dataplane.rs（同进程无 hub）**

```rust
use osnet::{config::OsnetConfig, instance::NetworkInstance, transport::{DataplaneTransport, Transport}};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn base(net: &str) -> OsnetConfig {
    OsnetConfig {
        network_name: net.into(), network_secret: "t-secret".into(),
        hostname: "h".into(), instance_name: "h".into(), virtual_ipv4: "10.77.0.1/24".into(),
        peer_uris: vec![], physical_listener: None,
        intro_url: String::new(), device_token: String::new(),
    }
}

#[tokio::test]
async fn dual_instance_dial_roundtrip() {
    let _ = tracing_subscriber::fmt().with_env_filter("warn").try_init();
    let mut a = base("m1-osnet-test");
    a.hostname = "a".into(); a.instance_name = "a-test".into();
    a.virtual_ipv4 = "10.77.0.1/24".into();
    a.physical_listener = Some("tcp://127.0.0.1:21011".into());
    let mut b = base("m1-osnet-test");
    b.hostname = "b".into(); b.instance_name = "b-test".into();
    b.virtual_ipv4 = "10.77.0.2/24".into();
    b.peer_uris = vec!["tcp://127.0.0.1:21011".into()];

    let ia = NetworkInstance::start(&a).unwrap();
    let ib = NetworkInstance::start(&b).unwrap();
    ia.wait_ready(Duration::from_secs(30)).await.unwrap();
    ib.wait_ready(Duration::from_secs(30)).await.unwrap();

    let ta = DataplaneTransport::new(ia.instance());
    let tb = DataplaneTransport::new(ib.instance());
    let mut listener = ta.bind(10022, Duration::from_secs(15)).await.unwrap();
    let (mut r, mut w) = tokio::join!(
        listener.accept(),
        tb.dial("10.77.0.1:10022".parse().unwrap(), Duration::from_secs(15))
    );
    let (ar, mut aw) = w.unwrap();
    let (mut br, bw) = r.unwrap();
    let echo = tokio::spawn(async move {
        let mut buf = vec![0u8; 5];
        br.read_exact(&mut buf).await.unwrap();
        let mut bw = bw; // 消费 ping 后写 pong 再 shutdown（EOF 定界，M0 条件 c）
        bw.write_all(b"pong").await.unwrap();
        bw.shutdown().await.unwrap();
    });
    let mut abuf = vec![0u8; 4];
    aw.write_all(b"ping").await.unwrap();
    aw.flush().await.unwrap();
    drop(aw); // 半关闭不必——读 4B 后靠 echo 端 shutdown 拿 EOF
    abuf.resize(0, 0);
    let mut acc = Vec::new();
    ar.take(4).read_to_end(&mut acc).await.unwrap();
    assert_eq!(acc, b"pong");
    echo.await.unwrap();
    ia.stop().await.unwrap();
    ib.stop().await.unwrap();
}
```

（测试里 `ar.take(4)` 若类型不合用直接 `read_exact(&mut abuf[..4])`——目标是 4 字节 pong 读通且 `stop()` 全绿；写不顺就按 tokio API 实态微调，report 记录。）

- [ ] **Step 6: 跑测试并确认 stop 干净退出**

Run: `cargo test -p osnet`
Expected: toml_parse 3 passed；dataplane 1 passed（同机 no_tun，实测秒级）。挂住/泄漏即失败——不得带红提交。

- [ ] **Step 7: 提交**

```bash
git add crates/osnet
git commit -m "feat(m1): osnet 配置生成/错误映射/实例生命周期/Transport 抽象"
```

---

### Task 4: osnet — Roster 客户端 + ControlEngine（心跳/重连/事件/ping）

**Files:**
- Create: `crates/osnet/src/{roster.rs, control.rs}`、`crates/osnet/tests/control_tcp.rs`
- Modify: `crates/osnet/src/lib.rs`（re-export + `Osnet` 组装）、`crates/osnet/Cargo.toml`（+reqwest, rand, futures）

**Interfaces:**
- Consumes: Task 1 `osshare_proto::*`；Task 3 `Transport/OsnetError/classify`。
- Produces：
  - `osnet::RosterConfig { intro_url, network_name, device_token }`；`osnet::roster::{DeviceRow{hostname,display_name,platform,virtual_ipv4}, RosterSync::{new,spawn(Arc<Self>)->JoinHandle, resolve(&str)->Option<Ipv4Addr>, devices()->Vec<DeviceRow>, version()->u64, poll_now()}}`
  - `osnet::control::{HeartbeatConfig{tick,miss_limit,write_timeout,dial_timeout,backoff}, LocalInfo{hostname,display_name}, PeerState{hostname,display_name,app_online,rtt_ms:Option<u64>,last_error:Option<String>}, PeerEvent{Online(String),Offline(String),Rtt(String,u64)}, ControlEngine}`
  - `ControlEngine::{new(Arc<dyn Transport>, Arc<RosterSync>, LocalInfo, HeartbeatConfig) -> Arc<Self>, start(&Arc<Self>), peers()->Vec<PeerState>, events()->broadcast::Receiver<PeerEvent>, ping(hostname,timeout)->Result<u64,OsnetError>, send_hint()}`
  - `osnet::Osnet`（lib.rs 组装体）：`Osnet::start(OsnetConfig, RosterConfig, LocalInfo, HeartbeatConfig) -> Result<Arc<Osnet>,OsnetError>`（内部：NetworkInstance::start→wait_ready(30s)→RosterSync→ControlEngine(transport=DataplaneTransport, 端口 `CTRL_PORT=7442`）；`peers()/ping()/stop()`）
- 心跳语义（M0 条件 b 的答卷，测试必须覆盖）：tick 周期在**pinger 侧**（`local.hostname < peer.hostname` 者为 pinger）发 Ping；任何入向帧刷新 last_alive；`elapsed > tick*miss_limit` → Offline 事件；连不上按 backoff 重拨；写帧全部裹 `timeout(write_timeout, …)`。

- [ ] **Step 1: roster.rs 实现 + 单元级 roundtrip（对 Task 5 的 mock 先行测试用 inline axum? 否——roster 客户端测试放 Task 5 之后回补；本步先写实现与纯函数测试）**

```rust
// roster.rs 核心（reqwest GET/POST + 状态）
use serde::Deserialize;
use std::net::Ipv4Addr;
use std::sync::{Arc, RwLock};
use tokio::sync::Notify;

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceRow {
    pub hostname: String, pub display_name: String, pub platform: String,
    pub virtual_ipv4: String,
}
#[derive(Deserialize)] struct RosterResp { version: u64, devices: Vec<DeviceRow> }

#[derive(Clone, Debug)]
pub struct RosterConfig { pub intro_url: String, pub network_name: String, pub device_token: String }

pub struct RosterSync {
    cfg: RosterConfig,
    state: RwLock<(u64, Vec<DeviceRow>)>,
    poll: Notify,
    http: reqwest::Client,
}

impl RosterSync {
    pub fn new(cfg: RosterConfig) -> Arc<Self> {
        Arc::new(Self { cfg, state: RwLock::new((0, vec![])), poll: Notify::new(), http: reqwest::Client::new() })
    }
    pub fn poll_now(&self) { self.poll.notify_waiters(); }
    pub fn version(&self) -> u64 { self.state.read().unwrap().0 }
    pub fn devices(&self) -> Vec<DeviceRow> { self.state.read().unwrap().1.clone() }
    pub fn resolve(&self, hostname: &str) -> Option<Ipv4Addr> {
        self.devices().into_iter().find(|d| d.hostname == hostname)
            .and_then(|d| d.virtual_ipv4.parse().ok())
    }
    pub fn spawn(self: Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut failed_rounds = 0u32;
            loop {
                match self.poll_once().await {
                    Ok(changed) => { failed_rounds = 0; if changed { self.on_change(); } }
                    Err(e) => { failed_rounds += 1; tracing::debug!("roster poll failed({failed_rounds}): {e}"); }
                }
                // 304 式增量：version 相同则 devices 为空数组（intro-svc 约定）
                let sleep = if failed_rounds > 0 { std::time::Duration::from_secs(5).min(std::time::Duration::from_secs(60)) } else { std::time::Duration::from_secs(60) };
                tokio::select! {
                    () = tokio::time::sleep(sleep) => {}
                    () = self.poll.notified() => {}
                }
            }
        })
    }
    fn on_change(&self) { /* 注入点：Task 4 Step 3 里由 ControlEngine 挂回调（watch channel） */ }
    async fn poll_once(&self) -> Result<bool, reqwest::Error> {
        let cur = self.version();
        let url = format!("{}/v1/circles/{}/roster", self.cfg.intro_url, self.cfg.network_name);
        let resp = self.http.get(url).query(&[("since", cur.to_string())])
            .bearer_auth(&self.cfg.device_token).send().await?
            .error_for_status()? .json::<RosterResp>().await?;
        let mut st = self.state.write().unwrap();
        if resp.version == st.0 && !resp.devices.is_empty() == false { return Ok(false); } // 无变化
        *st = (resp.version, if resp.devices.is_empty() { st.1.clone() } else { resp.devices });
        Ok(true)
    }
}
```

（`poll_once` 的"无变化"判断写得不绕：`since==version` 时服务端回 `{version, devices:[]}` → `if resp.devices.is_empty() && resp.version==cur {Ok(false)}`。实现时以此语义修正上面表达式；roster 变更回调用 `tokio::sync::watch<(u64, Vec<DeviceRow>)>` 替换 RwLock（更顺），ControlEngine/RosterHint 用 watch::Receiver 感知——由实现者二选一并在 report 说明理由。）

- [ ] **Step 2: 写失败测试 tests/control_tcp.rs（引擎语义，TcpTransport 走回环）**

`crates/osnet/tests/control_tcp.rs`（先在 lib.rs 加一个仅测试可见也 public 的 `TcpTransport`——`impl Transport for TcpTransport`，dial=`TcpStream::connect`+timeout，bind=`TcpListener::bind`+accept；这是控制协议自测通道，也符合 P2「传输可替换」的接口验证）：

```rust
use osnet::control::{ControlEngine, HeartbeatConfig, LocalInfo};
use osnet::transport::{BoxedRead, BoxedWrite, Listener, TcpTransport, Transport};
use std::sync::Arc;
use std::time::Duration;

// 一个进程内假 roster：两台设备互指 127.0.0.1 不同端口
struct FakeRoster { a_ctrl: u16, b_ctrl: u16 }
// ControlEngine 的 roster 依赖以 trait 注入更干净：
```

注意：ControlEngine 需要「hostname→拨号地址」与「设备显示名」两个信息源。为解耦真 roster 的 HTTP，把 Engine 的地址源抽象为：

```rust
pub trait PeerSource: Send + Sync + 'static {
    fn peers(&self) -> Vec<(String, std::net::SocketAddr)>; // (hostname, dial addr)
    fn display_name(&self, hostname: &str) -> Option<String>;
    fn watch(&self) -> tokio::sync::watch<(u64, Vec<(String, std::net::SocketAddr)>)>;
}
```

`RosterSync` 在 `Osnet::start` 里包一层 `OverlayPeerSource`（resolve→`ipv4:7442`）。测试用 `InMemoryPeerSource`。以下为测试正文：

```rust
#[tokio::test]
async fn heartbeat_online_offline_and_rtt() {
    // 快参数：tick 40ms/miss 3 → 离线判定 120ms；全测试预算 <3s
    let hb = HeartbeatConfig {
        tick: Duration::from_millis(40), miss_limit: 3,
        write_timeout: Duration::from_millis(500), dial_timeout: Duration::from_secs(2),
        backoff: vec![Duration::from_millis(50)],
    };
    // A/B 两个引擎实例，各自 bind 一个临时端口；peer source 互指
    let ta = Arc::new(TcpTransport::new());
    let tb = Arc::new(TcpTransport::new());
    let (sa, sb, ea, eb) = spawn_pair(ta.clone(), tb.clone(), hb.clone()).await;
    // dev-2 < dev-3 字典序 → dev-2 是 pinger
    // 1. 上线：两侧 3s 内看到对方 app_online
    wait_state(&ea, "dev-3", true).await;
    wait_state(&eb, "dev-2", true).await;
    // 2. RTT 只在 pinger 侧产生
    wait_state_rtt(&ea, "dev-3").await;
    // 3. ping API（pinger 与非 pinger 都能拿到 RTT）
    let rtt = eb.ping("dev-2", Duration::from_secs(2)).await.unwrap();
    assert!(rtt < 1000, "rtt {rtt}ms");
    // 4. B 下线（drop 引擎 = 停任务；用显式 stop 接口）
    eb.stop();
    wait_state(&ea, "dev-3", false).await; // 120ms 级，不应等 60s
}
```

（`spawn_pair/stop/wait_state/wait_state_rtt` 为测试辅助函数，实现者按 Engine 公共 API 现场写全：`stop()` = abort 任务句柄 + 尽力 Bye。测试语义四断言是本任务验收本体。）

Run: `cargo test -p osnet --test control_tcp` → 先 FAIL（control.rs 不存在）。

- [ ] **Step 3: control.rs 实现**

结构（完整实现约 250 行，按下列骨架逐函数填）：

```rust
pub struct HeartbeatConfig { pub tick: Duration, pub miss_limit: u32, pub write_timeout: Duration, pub dial_timeout: Duration, pub backoff: Vec<Duration> }
impl Default for HeartbeatConfig { // 生产参数（Global Constraints 钉死）
    fn default() -> Self { Self { tick: Duration::from_secs(5), miss_limit: 3, write_timeout: Duration::from_secs(2), dial_timeout: Duration::from_secs(5),
        backoff: vec![1,2,4,8,16,30].into_iter().map(Duration::from_secs).collect() } }
}
impl HeartbeatConfig { pub fn from_env() -> Self { /* 仅 OSNET_HB_TICK_MS 覆盖 tick（测试用），其余默认 */ } }

pub struct LocalInfo { pub hostname: String, pub display_name: String }

#[derive(Clone, Debug, PartialEq)]
pub struct PeerState { pub hostname: String, pub display_name: String, pub app_online: bool, pub rtt_ms: Option<u64>, pub last_error: Option<String> }
#[derive(Clone, Debug)]
pub enum PeerEvent { Online(String), Offline(String), Rtt(String, u64) }

struct LinkState { last_alive: Option<Instant>, write: Option<BoxedWrite>, rtt_ms: Option<u64>, last_error: Option<String> }

pub struct ControlEngine {
    local: LocalInfo, hb: HeartbeatConfig,
    transport: Arc<dyn Transport>, source: Arc<dyn PeerSource>,
    port: u16,
    links: Mutex<HashMap<String, LinkState>>,      // std::sync::Mutex 短持有
    events: broadcast::Sender<PeerEvent>,
    pending: Mutex<HashMap<u64, (String, std::time::Instant)>>, // seq→(peer,t0)，Pong 到达→RTT 更新+事件；ping() API 再附 oneshot
    api_pings: Mutex<HashMap<u64, oneshot::Sender<u64>>>,
    seq: AtomicU64,
    shutdown: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl ControlEngine {
    pub fn new(transport: Arc<dyn Transport>, source: Arc<dyn PeerSource>, local: LocalInfo, hb: HeartbeatConfig, port: u16) -> Arc<Self> { /* broadcast(64) */ }

    pub fn start(self: &Arc<Self>) {
        let mut rx = self.source.watch();
        {   // accept 侧
            let s = self.clone();
            s.push(s.spawn_accept());
        }
        {   // 出向：对 watch 里每个 peer 起 supervisor（去重：peer_tasks: Mutex<HashSet<String>>）
            let s = self.clone();
            s.push(tokio::spawn(async move {
                loop {
                    let peers = rx.borrow_and_update().1.clone();
                    for (host, _addr) in peers { if host != s.local.hostname { s.ensure_supervisor(host); } }
                    if rx.changed().await.is_err() { break }
                }
            }));
        }
        {   // staleness 检查器：每 tick/2 检查 last_alive 超时 → Offline 事件（去重：状态翻转才发）
            let s = self.clone();
            s.push(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(s.hb.tick / 2).await;
                    let lim = s.hb.tick * s.hb.miss_limit;
                    let mut l = s.links.lock().unwrap();
                    for (h, st) in l.iter_mut() {
                        let online = st.last_alive.map_or(false, |t| t.elapsed() < lim);
                        // 上一拍 online 且本拍 !online 且本 link 有过帧 → Offline 事件
                        ...
                    }
                }
            }));
        }
    }

    fn is_pinger(&self, peer: &str) -> bool { self.local.hostname.as_str() < peer } // 设计 §4.4 字典序

    fn ensure_supervisor(self: &Arc<Self>, hostname: String) { /* HashSet 去重后 spawn supervisor(hostname) */ }

    async fn supervisor(self: Arc<Self>, hostname: String) {
        let mut backoff_i = 0usize;
        loop {
            let Some((host, addr)) = self.source_lookup(&hostname) else { break /* 名单移除 */ };
            // 拨号 + Hello（全部写裹 timeout(write_timeout)）
            match self.transport.dial(addr, self.hb.dial_timeout).await {
                Ok((mut r, mut w)) => {
                    backoff_i = 0;
                    self.send(&mut w, &Msg::Known(KnownMsg::Hello{ proto: PROTO_VERSION, hostname: self.local.hostname.clone(), display_name: self.local.display_name.clone() })).await;
                    self.touch(&hostname);
                    if self.is_pinger(&hostname) { self.attach_write(&hostname, w); } // 保留写半给 tick/ping
                    // 读环：decode(&mut r)，Ok(None)|Err → 断连，清 attach（pinger 侧）、last_error，回到拨号循环 sleep_backoff
                    while let Some(msg) = decode(&mut r).await.unwrap_or(None) {
                        self.touch(&hostname);
                        match msg {
                            KnownMsg::Hello{display_name,..} => self.set_display(&hostname, display_name),
                            KnownMsg::Ping{seq,..} => { /* pong 只在这条任务里写——非 pinger 侧 w 在自己手里 */ 
                                if !self.is_pinger(&hostname) { /* 直接回 Pong */ } }
                            KnownMsg::Pong{seq} => self.complete_pong(&hostname, seq),
                            KnownMsg::RosterHint => self.source_refresh(),
                            KnownMsg::Bye{..} => break,
                            Msg::Unknown(_) => {} // 忽略不崩
                        }
                    }
                    if !self.is_pinger(&hostname) { /* 出向 w 随 drop 关闭 */ }
                    self.mark_broken(&hostname, "stream closed");
                }
                Err(e) => { self.set_last_error(&hostname, &e.to_string()); }
            }
            let base = self.hb.backoff[backoff_i.min(self.hb.backoff.len()-1)];
            backoff_i += 1;
            tokio::time::sleep(jitter(base)).await; // jitter ±30% 用 rand
        }
    }

    // tick 发送：pinger 侧对每个有 write 的 link 每 tick 发 Ping；RosterHint 广播在 send_hint()
    fn attach_write / take_write：写半存 LinkState.write，tick 任务 take→send→put 序列化使用（同一写半只有一个消费者：tick 与 ping 都经一个 mpsc 命令队列转给专用 writer 任务，避免锁内 await）。
    // ——实现规约（M0 教训级，写进代码注释）：写半不得跨 .await 持 std Mutex；
    // 采用 per-peer mpsc<Msg> + writer task 独占 BoxedWrite；tick/staleness/ping 全部走通道。

    pub fn peers(&self) -> Vec<PeerState> { links 合并 source 名单 → 快照 }
    pub fn events(&self) -> broadcast::Receiver<PeerEvent> { self.events.subscribe() }
    pub async fn ping(&self, hostname: &str, timeout: Duration) -> Result<u64, OsnetError> {
        // 有写通道 → 送 Ping{seq} 并注册 api_pings[seq] oneshot，await 裹 timeout → Err(Timeout)
        // 无 → Err(Unreachable)
    }
    pub fn send_hint(&self) { /* 对所有在线 link 发 RosterHint */ }
    pub fn stop(&self) { /* Bye 尽力 + abort 全部句柄 */ }
}
```

**实现约束（不得含糊）**：writer 独占模式（per-peer mpsc）是本任务对 M0 条件 (b) 的兑现方式——所有帧写出 `timeout(hb.write_timeout, encode(...))`；失败即视为 link 断、丢写半、supervisor 重拨。staleness 判定不依赖任何流错误到达。

- [ ] **Step 4: lib.rs 组装 Osnet + re-export**

```rust
pub struct Osnet { inst: NetworkInstance, pub roster: Arc<RosterSync>, pub engine: Arc<ControlEngine> }
pub const CTRL_PORT: u16 = 7442;

impl Osnet {
    pub async fn start(cfg: OsnetConfig, hb: HeartbeatConfig) -> Result<Arc<Self>, OsnetError> {
        // instance_name 唯一化：cfg.instance_name 为空时 fallback hostname-pid
        let inst = NetworkInstance::start(&cfg)?;
        inst.wait_ready(Duration::from_secs(30)).await?;
        let roster = RosterSync::new(RosterConfig { intro_url: cfg.intro_url.clone(), network_name: cfg.network_name.clone(), device_token: cfg.device_token.clone() });
        let _r = roster.clone().spawn();
        let source = OverlayPeerSource::new(roster.clone()); // ipv4:CTRL_PORT
        let transport = Arc::new(DataplaneTransport::new(inst.instance()));
        let local = LocalInfo { hostname: cfg.hostname.clone(), display_name: cfg.display_name.clone() }; // OsnetConfig +display_name 字段
        let engine = ControlEngine::new(transport, source, local, hb, CTRL_PORT);
        engine.start();
        Ok(Arc::new(Self { inst, roster, engine }))
    }
    pub fn peers(&self) -> Vec<PeerState> { self.engine.peers() }
    pub async fn ping(&self, h: &str, t: Duration) -> Result<u64, OsnetError> { self.engine.ping(h, t).await }
    pub async fn stop(self) -> Result<(), OsnetError> { self.engine.stop(); self.inst.stop().await }
}
```

（`OsnetConfig` 增 `display_name: String` 字段——Task 3 的 struct 定义同步修改并在 toml 测试不受影响。）

- [ ] **Step 5: 跑全部 osnet 测试**

Run: `cargo test -p osnet`
Expected: control_tcp 4 断言链路绿；dataplane/toml_parse 不回归。若控制测试竞态闪烁：加宽等待上限（wait_state 3s 上限合理），不得放宽离线判定语义。

- [ ] **Step 6: 提交**

```bash
git add crates/osnet
git commit -m "feat(m1): osnet Roster 客户端 + ControlEngine 心跳/退避/事件/ping（M0 条件 b）"
```

---

### Task 5: intro-svc — 圈子创建/兑换/分配器/码生命周期

**Files:**
- Modify: `crates/intro-svc/Cargo.toml`、`crates/intro-svc/src/{lib.rs, main.rs}`
- Create: `crates/intro-svc/src/{db.rs, api.rs, codes.rs}`、`crates/intro-svc/tests/circles.rs`

**Interfaces:**
- Produces：
  - `intro_svc::Config { db_path: String, bootstrap_peers: Vec<String>, intro_url_pub: String }`（bootstrap/url 来自 env `INTRO_BOOTSTRAP_PEERS`/`INTRO_URL`——测试注入点）
  - `intro_svc::router(db: Db) -> axum::Router`（`pub fn`，测试直接 oneshot）
  - `intro_svc::Db`（sqlx SqlitePool wrapper，`Db::connect(path).await` + schema 自举）
  - 端点（挂 `/v1`）：`POST /v1/circles`、`POST /v1/circles/:code/redeem`、`POST /v1/circles/:code/refresh`、`DELETE /v1/circles/:code`（Bearer device_token，仅 owner=dev-1）
  - 错误 JSON：`{"error":"code_not_found"}` 404；`{"error":"code_expired"}`/`{"error":"code_used"}` 410；`{"error":"circle_full"}` 409；`{"error":"rate_limited"}` 429；`{"error":"unauthorized"}` 401
  - create 响应（设计 §5.2 修订版）：`{"code":"482913","expires_at":<epoch_s>,"device":{"hostname":"dev-1","virtual_ipv4":"10.77.0.2","device_token":"<32hex>"}}`
  - redeem 响应：上面 device + `{"network_name","network_secret","bootstrap_peers":[...],"intro_url","ctrl_port":7442,"expires_at"}`

**数据模型（schema.sql，epoch 秒整型时间戳）**：

```sql
CREATE TABLE IF NOT EXISTS circles(
  network_name TEXT PRIMARY KEY, secret TEXT NOT NULL,
  code TEXT UNIQUE, code_state TEXT NOT NULL DEFAULT 'active', -- active|used|revoked
  code_expires_at INTEGER NOT NULL, roster_version INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS devices(
  network_name TEXT NOT NULL, hostname TEXT NOT NULL,
  display_name TEXT NOT NULL, platform TEXT NOT NULL DEFAULT '',
  virtual_ipv4 TEXT NOT NULL, device_token TEXT NOT NULL UNIQUE,
  joined_at INTEGER NOT NULL, last_seen_at INTEGER,
  PRIMARY KEY(network_name, hostname));
```

- [ ] **Step 1: 写失败测试 tests/circles.rs**

```rust
use axum::{body::Body, http::{Request, StatusCode}};
use http_body_util::BodyExt;
use intro_svc::{router, Config, Db};
use tower::ServiceExt; // oneshot

async fn post(app: &axum::Router, uri: &str, body: serde_json::Value, auth: Option<&str>) -> (StatusCode, serde_json::Value) {
    let mut b = Request::builder().method("POST").uri(uri).header("content-type","application/json");
    if let Some(t) = auth { b = b.header("authorization", format!("Bearer {t}")); }
    let resp = b.body(Body::from(body.to_string())).unwrap()
        .and_then(|r| app.oneshot(r)).await.unwrap();
    let code = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (code, json)
}

async fn app() -> axum::Router {
    let db = Db::connect(":memory:").await.unwrap();
    router(db)
}

#[tokio::test]
async fn create_then_redeem_happy_path() {
    let a = app().await;
    let (st, j) = post(&a, "/v1/circles", serde_json::json!({"network_name":"oschat-a1","secret":"s","display_name":"MBA","platform":"macos"}), None).await;
    assert_eq!(st, StatusCode::OK);
    let code = j["code"].as_str().unwrap().to_string();
    assert!(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()), "code {code}");
    assert_eq!(j["device"]["hostname"], "dev-1");
    assert_eq!(j["device"]["virtual_ipv4"], "10.77.0.2");
    let (st, j) = post(&a, &format!("/v1/circles/{code}/redeem"), serde_json::json!({"display_name":"Studio","platform":"macos"}), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(j["network_name"], "oschat-a1");
    assert_eq!(j["secret"], "s");
    assert_eq!(j["device"]["hostname"], "dev-2");
    assert_eq!(j["device"]["virtual_ipv4"], "10.77.0.3");
    assert_eq!(j["ctrl_port"], 7442);
}

#[tokio::test]
async fn code_states_not_found_vs_used_vs_expired_are_distinguishable() {
    let a = app().await;
    let (_, j) = post(&a, "/v1/circles", serde_json::json!({"network_name":"oschat-b","secret":"s2","display_name":"d","platform":"macos"}), None).await;
    let code = j["code"].as_str().unwrap().to_string();
    // used
    let _ = post(&a, &format!("/v1/circles/{code}/redeem"), serde_json::json!({"display_name":"x","platform":"macos"}), None).await;
    let (st, j) = post(&a, &format!("/v1/circles/{code}/redeem"), serde_json::json!({"display_name":"y","platform":"macos"}), None).await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(j["error"], "code_used");
    // not_found（随机不存在码；避开真实码——多次尝试）
    let (st, j) = post(&a, "/v1/circles/000000/redeem", serde_json::json!({"display_name":"z","platform":"macos"}), None).await;
    if st == StatusCode::NOT_FOUND { assert_eq!(j["error"], "code_not_found"); } else { assert!(st.is_success()); }
    // expired：手动把到期时间调到过去
    let (_, j) = post(&a, "/v1/circles", serde_json::json!({"network_name":"oschat-c","secret":"s3","display_name":"d","platform":"macos"}), None).await;
    let code = j["code"].as_str().unwrap().to_string();
    a.with_state_test(|db| async move { sqlx::query("UPDATE circles SET code_expires_at = 1 WHERE code = ?").bind(&code).execute(&db.pool).await.unwrap(); }).await; // 见 Step 3 注：Router 不提供 with_state_test 时，改为在测试中直接持有 Db 再 router(db) ——实现时以「先建 Db、传引用」重构该测试。
    let (st, j) = post(&a, &format!("/v1/circles/{code}/redeem"), serde_json::json!({"display_name":"w","platform":"macos"}), None).await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(j["error"], "code_expired");
}

#[tokio::test]
async fn owner_refresh_and_revoke_with_token() {
    // create → owner token refresh：旧码失效返回新码；revoke 后 redeem → code_not_found
    // 断言细节由实现者按 Interfaces 语义写全（401 无 token / 非 owner 401 / 成功后 body.code 变化且旧码 410/404）
}

#[tokio::test]
async fn redeem_rate_limit_per_ip() {
    // 同一 IP（oneshot 无 ConnectInfo 时以 127.0.0.1 计）连续第 4 次 redeem → 429 rate_limited
    // 每轮用不同圈子不同码，计数按 IP 不按码
}

#[tokio::test]
async fn circle_full_at_254() {
    // 预插 253 台设备（SQL 批量），redeem → 409 circle_full
}
```

（两处「实现时重构」注记是给执行者的明示：测试必须真持有 Db 引用做旁路 SQL；rate-limit 测试通过 `intro_svc::Limiter::new_for_test()` 注入小桶或对同一 router 连发 4 次——语义以「429 出现在第 4 次」为准。）

Run: `cargo test -p intro-svc` → FAIL（无 router）。

- [ ] **Step 2: 依赖与骨架**

`crates/intro-svc/Cargo.toml`：

```toml
[package]
name = "intro-svc"
version = "0.1.0"
edition = "2021"

[dependencies]
axum = "0.8"
tokio = { version = "1", features = ["full"] }
sqlx = { version = "0.8", default-features = false, features = ["runtime-tokio", "sqlite", "macros"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
rand = "0.9"
thiserror = "2"
tower = { version = "0.5", features = ["util"] }

[dev-dependencies]
http-body-util = "0.1"
tower = "0.5"
```

`main.rs`：`--bind`（默认 `127.0.0.1:7540`）、`--db`（默认 `intro.sqlite`）、env `INTRO_BOOTSTRAP_PEERS`（逗号分隔）与 `INTRO_URL`（回写进响应）→ `Db::connect` → `axum::serve` + `into_make_service_with_connect_info::<SocketAddr>()`（XFF 优先、否则 peer addr）。

- [ ] **Step 3: db.rs / codes.rs / api.rs 实现要点（函数级合同）**

- `codes.rs`：`fn gen_code<R: rand::Rng + ?Sized>(rng:&mut R) -> String`（6 位数字，重复重试≤5）；`fn gen_token(rng) -> String`（32 hex）；`struct Limiter`（`Mutex<HashMap<String,(VecDeque<SystemTime> per_min, VecDeque<SystemTime> per_hour)>>`，`fn check(ip:&str, per_min:u32, per_hour:u32) -> bool`；redeem 用 3/10，create 用 0/5——`per_min=0` 视为不限）。
- `db.rs`：`Db { pub pool: SqlitePool }`、`Db::connect(path)`（`:memory:` 直连；文件路径拼 `sqlite://{path}` url，foreign_keys off 即可）、schema 用 `include_str!("schema.sql")` 一次 execute。
- `api.rs`：
  - `create`：body 校验（network_name 非空、secret 非空、display_name sanitize：去控制字符、trim、截 64、空则报 422）→ INSERT circle（code=gen_code UNIQUE 冲突重试≤5、expires=now+86400）→ 分配 owner 设备（ordinal=1，ipv4 10.77.0.2）→ 200 响应如 Interfaces。
  - `redeem`：Limiter → SELECT circle BY code：行缺失且历史上无 used/revoked 同码 → 404；`code_state='used'` → 410 code_used；`code_expires_at < now` → 410 code_expired（并置 used）；有效 → 事务：ordinal=MAX(devices 序号)+1，>254 → 409 circle_full；INSERT device；circle.code_state='used'；roster_version+1 → 200。
  - `refresh/revoke`：Bearer → device 行（401），`hostname!='dev-1'` 401；路径 :code 必须匹配该 owner 圈子的当前或旧码之一（refresh 允许已 used 的码做再签发——owner 语义）；refresh → 新码新期 state=active + version 不变；revoke → state='revoked', code=NULL。
  - 序号解析：hostname `dev-<n>`，n 从已有行 `MAX(CAST(substr(hostname,5) AS INTEGER))`。
- `lib.rs::router(db)`：`Router::new().nest("/v1", routes).with_state(AppState{db, limiter, cfg})`。

- [ ] **Step 4: 跑测试**

Run: `cargo test -p intro-svc`
Expected: 6 tests passed（happy/三态/owner对/rate_limit/circle_full）。

- [ ] **Step 5: 提交**

```bash
git add crates/intro-svc
git commit -m "feat(m1): intro-svc 圈子/匹配码/兑换/分配器/限速（6 项端点测试）"
```

---

### Task 6: intro-svc — roster 轮询与 seen；osnet roster 客户端回补测试

**Files:**
- Modify: `crates/intro-svc/src/api.rs`（+roster/seen 两端点）、`crates/intro-svc/tests/circles.rs`（+3 测试）
- Create: `crates/osnet/tests/roster_http.rs`

**Interfaces:**
- Consumes: Task 4 `osnet::roster::RosterSync`；Task 5 intro-svc router。
- Produces：
  - `GET /v1/circles/:network_name/roster?since=<v>`（Bearer）→ `{"version":v,"devices":[{hostname,display_name,platform,virtual_ipv4,joined_at}]}`；`since==version` → devices 空数组；跨圈子 token → 401
  - `POST /v1/devices/me/seen`（Bearer）→ `{"version":v}`，更新 last_seen_at
  - `RosterSync::poll_once` 真 HTTP 集成测试（起 axum on an ephemeral port）

- [ ] **Step 1: 写失败测试（roster 端点三连）**

```rust
#[tokio::test]
async fn roster_returns_devices_and_delta_semantics() {
    // create(A) → redeem(B) → A token GET roster?since=0 → version≥2, devices 含 dev-1/dev-2
    // 同 since=version 再 GET → devices == []
    // B token 查 A 圈子 → 正常（同圈子）；伪造 token → 401
}
#[tokio::test]
async fn seen_updates_and_returns_version() { /* POST seen 200，body.version 等于当前 */ }
#[tokio::test]
async fn display_name_control_chars_stripped() { /* create body display_name="a\u{1}b\n" → roster 行 display_name=="ab" */ }
```

Run: `cargo test -p intro-svc` → FAIL（端点不存在 → 404 断言炸）。

- [ ] **Step 2: api.rs 实现两端点 + sanitize 前置到 create/redeem 写库路径**

```rust
async fn roster(State(s): State<AppState>, auth: Auth, Path(nn): Path<String>, Query(q): Query<RosterQuery>) -> Result<Json<RosterResp>, ApiError> {
    let dev = s.db.device_by_token(&auth.token).await?;           // 401
    if dev.network_name != nn { return Err(ApiError::Unauthorized); } // 跨圈
    let cur = s.db.roster_version(&nn).await?;
    if q.since == Some(cur) { return Ok(Json(RosterResp{ version: cur, devices: vec![] })); }
    Ok(Json(RosterResp{ version: cur, devices: s.db.devices(&nn).await? }))
}
```

（`Auth` 手写 extractor：header 拆 `Bearer `；`ApiError` impl IntoResponse 按 Task 5 错误表。）

- [ ] **Step 3: osnet 侧 RosterSync 真 HTTP 测试 tests/roster_http.rs**

```rust
// intro-svc router 用 axum::serve 起在 127.0.0.1 随机端口（listener.local_addr()）。
// 造圈子+redeem 两台 → RosterSync(dev-2 config).spawn() → 等 devices().len()==2（5s 内）
// resolve("dev-1") == Some(10.77.0.2)
// 再 create 第二个圈子不影响 devices（version 不变）
```

- [ ] **Step 4: 跑全部测试**

Run: `cargo test -p intro-svc -p osnet`
Expected: 全绿（含前任务回归）。

- [ ] **Step 5: 提交**

```bash
git add crates/intro-svc crates/osnet
git commit -m "feat(m1): roster 增量轮询 + seen 心跳 + RosterSync 真 HTTP 集成测试"
```

---

### Task 7: osctl — 本地存储 + create/join/code 子命令

**Files:**
- Modify: `crates/osctl/Cargo.toml`、`crates/osctl/src/main.rs`
- Create: `crates/osctl/src/store.rs`、`crates/osctl/tests/store.rs`

**Interfaces:**
- Consumes: intro-svc HTTP API（经 reqwest，osctl 直连服务而非 osnet）。
- Produces：
  - `osctl::store::{SavedConfig{network_name, secret, hostname, virtual_ipv4, display_name, platform, device_token, intro_url, bootstrap_peers:Vec<String>, current_code:Option<String>}}, SavedConfig::{load(dir)->Result<Self>, save(&self,dir)->Result<()>}`（`oschat.toml`，0600）
  - 环境变量：`OSCHAT_DATA_DIR`（测试注入）、`OSCHAT_INTRO_URL`（默认 `https://oschat.alleyfrost.cn/intro`）
  - 子命令：`osctl create --name <显示名>` / `osctl join <CODE> --name <显示名>` / `osctl code refresh|revoke`
  - `create` 输出两行：`circle created` 与 `code: <6位> (expires <RFC3339 UTC>)`；join 输出 `joined as dev-N <ipv4>`

- [ ] **Step 1: 写失败测试 tests/store.rs**

```rust
use osctl::store::SavedConfig;

#[tokio::test]
async fn roundtrip_with_perms_0600() {
    let dir = std::env::temp_dir().join(format!("oschat-store-test-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let c = SavedConfig { network_name:"n".into(), secret:"sec\"re\"t".into(), hostname:"dev-1".into(),
        virtual_ipv4:"10.77.0.2/24".into(), display_name:"MBA".into(), platform:"macos".into(),
        device_token:"t".into(), intro_url:"http://x".into(), bootstrap_peers:vec!["tcp://y".into()],
        current_code: Some("123456".into()) };
    c.save(&dir).await.unwrap();
    let m = std::fs::metadata(dir.join("oschat.toml")).unwrap();
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(SavedConfig::load(&dir).await.unwrap(), c);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn load_missing_is_clear_error() {
    let err = osctl::store::SavedConfig::load(std::path::Path::new("/nonexistent-oschat-dir-xyz")).await.unwrap_err();
    assert!(format!("{err}").contains("not joined"), "error text: {err}"); // 引导语：`not joined yet — run osctl create or osctl join <code>`
}
```

Run: `cargo test -p osctl` → FAIL。

- [ ] **Step 2: store.rs 实现**

结构体 `#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]`；save：`create_dir_all` → `toml::to_string_pretty` → 先写 `oschat.toml.tmp` 再 rename → `set_permissions(0o600)`（unix 分支）。load：文件不存在 → `anyhow!("not joined yet — run osctl create or osctl join <code>")`。路径：`OSCHAT_DATA_DIR` 或 `dirs::config_dir()/oschat`（+`dirs = "6"` 依赖；`+toml = "0.9"`；`anyhow = "1"`；`reqwest = { version="0.12", default-features=false, features=["json","rustls-tls"] }`；`clap = { version="4", features=["derive"] }`；`uuid = { version="1", features=["v4"] }`；`rand = "0.9"`）。

- [ ] **Step 3: main.rs 子命令实现（create/join/code）**

```rust
#[derive(Parser)] struct Args { #[command(subcommand)] cmd: Cmd }
#[derive(Subcommand)] enum Cmd {
    Create { #[arg(long)] name: String },
    Join { code: String, #[arg(long)] name: String },
    Code { #[command(subcommand)] action: CodeAction },
    // serve/peers/ping 在 Task 8 补：enum 预留注释行
}
#[derive(Subcommand)] enum CodeAction { Refresh, Revoke }
```

- `create`：`network_name = format!("oschat-{}", &Uuid::new_v4().simple().to_string()[..8])`；secret=rand alphanumeric 20；POST →解析 code/device/bootstrap_peers/intro_url → SavedConfig 落盘（含 current_code）。平台串：`std::env::consts::OS`。
- `join`：读 env intro → `POST /v1/circles/{code}/redeem`；错误映射输出（P4）：404→`匹配码不存在，请核对后重试`；410 expired→`匹配码已过期，请在创建设备上刷新`；410 used→`匹配码已被使用`；429→`尝试过于频繁，请稍后再试`；409→`圈子已满`。成功落盘。
- `code refresh/revoke`：load → POST/DELETE 带 Bearer；成功后更新/清空 current_code 并 save。
- stdout 只出面向用户的行；错误走 stderr + exit 1。

- [ ] **Step 4: 冒烟（真 intro-svc 进程）**

```bash
cargo build -p intro-svc -p osctl
D=$(mktemp -d); INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:11010 INTRO_URL=http://127.0.0.1:17540 \
  ./target/debug/intro-svc --bind 127.0.0.1:17540 --db $D/i.sqlite & SVC=$!
sleep 0.5
OSCHAT_DATA_DIR=$D/a OSCHAT_INTRO_URL=http://127.0.0.1:17540 ./target/debug/osctl create --name MBA | tee $D/out1
CODE=$(awk '/code:/{print $2}' $D/out1)
OSCHAT_DATA_DIR=$D/b OSCHAT_INTRO_URL=http://127.0.0.1:17540 ./target/debug/osctl join $CODE --name Studio
kill $SVC
```

Expected: join 打印 `joined as dev-2 10.77.0.3`；二次 join 同码 → stderr 「匹配码已被使用」+ exit 1。

- [ ] **Step 5: 提交**

```bash
git add crates/osctl
git commit -m "feat(m1): osctl store/create/join/code 子命令 + 错误文案三态（P4）"
```

---

### Task 8: osctl — serve / peers / ping（组装 Osnet）

**Files:**
- Modify: `crates/osctl/src/main.rs`、`crates/osnet/src/config.rs`（如需）
- Create: `crates/osctl/src/run.rs`

**Interfaces:**
- Consumes: Task 3/4 `Osnet::start/stop/peers/ping`、`HeartbeatConfig::from_env`；Task 6 RosterSync（Osnet 内部已含）。
- Produces：
  - `osctl serve`：前台常驻——`Osnet::start`，订阅 events，每次事件与每 5s 快照打一行：`EVENT <seq> <hostname> online|offline` / `STATE dev-1 MBA online rtt=4ms`；`SIGTERM` 干净退出（stop）
  - `osctl peers [--wait <secs>=45]`：起临时 Osnet，等 roster 全员 app_online 或超时，打表格后 stop 退出（退出码：全员在线 0，否则 1 + stderr 差值）
  - `osctl ping <hostname> [--timeout <secs>=5]`：临时 Osnet，等 link 上线（≤wait），`engine.ping` 打印 `pong <hostname> rtt=<n>ms`；失败打印映射类文案 exit 1
  - `run.rs: async fn with_osnet(store:&SavedConfig, hb:HeartbeatConfig) -> Result<Arc<Osnet>, OsnetError>`（组装 OsnetConfig：virtual_ipv4 存的是 `x.y.z.n/24` 全文；peer_uris=bootstrap_peers；instance_name=`{hostname}-{pid}`；physical_listener=None——hub 拓扑）

- [ ] **Step 1: 写 run.rs + 三子命令接线**

ping/peers 的临时 Osnet 与常驻 serve 不能同时同虚 IP——peers/ping 文档行为「无常驻时的一次性观测」，main.rs help 注明。`peers` 表格列：`HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR`（None 打 `-`）。

- [ ] **Step 2: serve SIGTERM 处理**

```rust
let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
tokio::select! {
    _ = osnet_run(events_rx, hb_snapshot_interval) => {},
    _ = term.recv() => {},
    _ = tokio::signal::ctrl_c() => {},
}
osnet.stop().await.unwrap();
```

- [ ] **Step 3: 本地三进程冒烟（同机直连版，不依赖 hub/intro 之外的东西）**

前置：hub 与 intro-svc 按 Task 9 方式先行拉起（或直接 `osnet::` 集成留给 Task 9——本步只做单设备冒烟）：

```bash
# A: create（Task 7 冒烟同款 svc）→ A serve（OSNET_HB_TICK_MS=200 快心跳）
# B: join → B peers --wait 30 → 断言表格里 dev-1 ONLINE 为 true
```

Expected: `peers` 输出含 `dev-1 MBA true`。若 bootstrap 只有 hub、A/B 与 hub 同机——hub 由 `probe/target/debug/hub --role hub` 承担（Task 2 产物，预检已证可行；若 Task 2 走了 R2 回退，则 `INTRO_BOOTSTRAP_PEERS` 填 A 的物理 listener 并把 `physical_listener` 在 run.rs 设为 `Some("tcp://0.0.0.0:21012")`——按 hub-preflight.md 结论分支执行，report 记录所选分支）。

- [ ] **Step 4: 提交**

```bash
git add crates/osctl crates/osnet
git commit -m "feat(m1): osctl serve/peers/ping — 组装 Osnet，事件与快照输出"
```

---

### Task 9: 本地四进程集成验收（主验收 + RSS 门禁）

**Files:**
- Create: `scripts/m1/integration_local.sh`、`docs/superpowers/plans/m1-integration-log.md`（运行结果原文归档）

**Interfaces:**
- Consumes: 全部二进制——`probe/target/debug/hub`（Task 2）、`target/debug/intro-svc`、`target/debug/osctl`、`target/debug/concurrent`（Task 2 bin）。
- Produces: `INTEGRATION PASS` 判定与逐断言日志（后续复盘与 PR 描述引用此文件）。

- [ ] **Step 1: 写脚本（骨架即验收标准，逐条断言不许口头化）**

```bash
#!/usr/bin/env bash
set -euo pipefail; cd "$(dirname "$0")/../.."
cargo build -q -p intro-svc -p osctl -p m0-probe --bin hub --bin concurrent
D=$(mktemp -d); trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

probe/target/debug/hub --role hub >$D/hub.log 2>&1 &
INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:11010 INTRO_URL=http://127.0.0.1:17540 \
  target/debug/intro-svc --bind 127.0.0.1:17540 --db $D/intro.sqlite >$D/intro.log 2>&1 &
sleep 1
E="OSCHAT_INTRO_URL=http://127.0.0.1:17540 OSNET_HB_TICK_MS=200"
env OSCHAT_DATA_DIR=$D/a OSCHAT_INTRO_URL=http://127.0.0.1:17540 target/debug/osctl create --name MBA >$D/create.log
CODE=$(awk '/code:/{print $2}' $D/create.log)
env OSCHAT_DATA_DIR=$D/b OSCHAT_INTRO_URL=http://127.0.0.1:17540 target/debug/osctl join $CODE --name Studio >$D/join.log

env OSCHAT_DATA_DIR=$D/a OSNET_HB_TICK_MS=200 target/debug/osctl serve >$D/serve_a.log 2>&1 & A=$!
env OSCHAT_DATA_DIR=$D/b OSNET_HB_TICK_MS=200 target/debug/osctl serve >$D/serve_b.log 2>&1 & B=$!

# 断言 1：双向在线（30s 上限，grep -m1 事件）
timeout 30 bash -c "until grep -q 'EVENT .* dev-2 online' $D/serve_a.log; do sleep 0.5; done"
timeout 30 bash -c "until grep -q 'EVENT .* dev-1 online' $D/serve_b.log; do sleep 0.5; done"
# 断言 2：pinger RTT 有值（dev-1<dev-2，A 是 pinger）
grep -m1 'STATE dev-2 .* rtt=' $D/serve_a.log
# 断言 3：RSS ≤40MB（ps 单位 KB）
for p in $A $B; do RSS=$(ps -o rss= -p $p | tr -d ' '); [ "$RSS" -le 40960 ] || { echo "FAIL rss $p=$RSS"; exit 1; }; done
# 断言 4：B 下线 → A 在心跳窗口内判离线（tick200×3=600ms，给 5s 裕量）
kill $B; timeout 5 bash -c "until grep -q 'EVENT .* dev-2 offline' $D/serve_a.log; do sleep 0.2; done"
# 断言 5：B 重启 → 回线
env OSCHAT_DATA_DIR=$D/b OSNET_HB_TICK_MS=200 target/debug/osctl serve >$D/serve_b2.log 2>&1 & B2=$!
timeout 30 bash -c "until grep -q 'EVENT .* dev-2 online' $D/serve_a.log | true; do sleep 0.5; done" # 注：见下"事件累计计数"
kill $A $B2
# 断言 6：一次性并发全双工（M0 遗留项）
target/debug/concurrent | grep 'CONCURRENT PASS'
echo "INTEGRATION PASS"
```

断言 5 的 grep 在旧文件上恒真——**修正**：serve_a.log 用 `grep -c ' dev-2 online'` 从 1 增到 ≥2 判定（实现时以 `before=$(grep -c ...); ... after=$(grep -c ...); [ $after -gt $before ]` 写全）。骨架内所有"注："在脚本定稿时必须已解决，不留注释。

- [ ] **Step 2: 跑脚本，把全文贴入 docs/superpowers/plans/m1-integration-log.md 并逐断言标注 PASS**

Run: `bash scripts/m1/integration_local.sh`
Expected: 末行 `INTEGRATION PASS`。**任何断言红：停下修对应 crate，不许改松门禁**（RSS 超 40MB 属真信号，按 M0 基线 27MB 排查泄漏；离线超时超窗即心跳语义破坏）。

- [ ] **Step 3: 提交**

```bash
git add scripts/m1/integration_local.sh docs/superpowers/plans/m1-integration-log.md
git commit -m "test(m1): 本地四进程集成验收全绿（含 RSS 门禁与并发补验）"
```

---

### Task 10: VPS 部署与次验收清单（文档）+ 设计状态回写

**Files:**
- Create: `docs/superpowers/m1-deploy-vps.md`
- Modify: `docs/superpowers/specs/2026-10-10-m1-onboarding-design.md`（状态行：已实现，VPS 次验收待用户执行）

**Interfaces:**
- Produces: 用户可照做的部署与次验收流程；Handshake 采集表回填位置。

- [ ] **Step 1: 写部署文档**

内容合同（缺项即计划失败）：
1. 前置：rust toolchain on VPS（或交叉编译产物上传——x86_64-unknown-linux-gnu musl 静态版命令），protoc 需求说明（easytier build 依赖；或本地交叉后 scp 二进制）。
2. hub：`easytier-core` 官方 release v2.7.0 二进制或 `cargo install --git … --tag v2.7.0`（二选一给命令）；启动 `listeners tcp://0.0.0.0:11010`（TOML 或 env 形态），systemd/ace 面板进程管理二选一。
3. intro-svc：`--bind 127.0.0.1:7540 --db /opt/ace/apps/oschat/intro.sqlite`，env `INTRO_URL=https://oschat.alleyfrost.cn/intro`、`INTRO_BOOTSTRAP_PEERS=tcp://<VPS公网IP>:11010`；进程守护。
4. nginx：`/opt/ace/sites/oschat_alleyfrost_cn/config/site/intro.conf` 追加 location 段（`/intro/` → `proxy_pass http://127.0.0.1:7540/`，含 `X-Forwarded-For` 透传与 websocket 无关头）——文件路径与 include 结构按实测 nginx.conf（`server` 块 include `site/*.conf`）；reload 命令。
5. 客户端常量：osctl 默认 `OSCHAT_INTRO_URL=https://oschat.alleyfrost.cn/intro`（编译期默认已在 Task 7 落地，文档写明）。
6. 次验收清单（用户执行，两真机）：create→code→join→peers→ping→kill 观察离线/回线；**Handshake 采集三步**：错 secret join、过期码、hub 停机时 peers——原始报错贴到文档附表格 → 回填 `osnet/error.rs` 分支并开补丁任务。
7. 回滚：intro-svc 挂了不影响已组网设备互连（缓存 roster）——验证步骤含「停 svc 后 A/B 仍互 ping」。

- [ ] **Step 2: 设计文档状态行更新 + 全 workspace 回归**

Run: `cargo test --workspace`（含 probe 不参与 workspace 则 `cargo build` 于 probe 目录）
Expected: 全绿。

- [ ] **Step 3: 提交**

```bash
git add docs/superpowers/m1-deploy-vps.md docs/superpowers/specs/2026-10-10-m1-onboarding-design.md
git commit -m "docs(m1): VPS 部署与次验收清单 + Handshake 采集表，设计状态回写"
```

---

## Plan Self-Review Notes（写计划者自查，执行者可跳过）

- 覆盖检查：设计 §3 四 crate→T1/3/4/5/6/7/8；§4 生命周期/错误/心跳→T3/T4；§5 intro-svc 全端点→T5/T6；§6 控制协议→T1/T4；§7 全流程→T7/T8/T9；§8 四类测试→T1-T9（单元）+T9（集成+并发遗留）+T10（次验收/Handshake）；§9 R1(RosterSync 取代 magic-dns：T4/T6)/R2(T2 决策门)/R3(T10 采集表)/R4/T5 限速(T5)/R6 接口无桌面假设（T3-T4 无桌面专属 API）。条件 (a) 在 M3，本计划不背。
- 类型一致性：`OsnetConfig` 增 `display_name`（T4 声明，T3 定义处执行者需同步——已在 T4 Step 4 括号注明）；`CTRL_PORT=7442` 与 redeem 响应 `ctrl_port` 一致；`PeerState/PeerEvent` 定义仅在 T4。
- 已知计划级风险（M0 教训预告）：facade re-export 路径（T3 Step1 grep 前置核实）、`delete_network_instances` 签名、axum oneshot 的 ConnectInfo 缺省行为（T5 rate-limit 测试已给两分支）、T4 writer 独占模式实现自由度。执行中出现即按 ledger Ruling 记录，不回改计划文本。
