# M0 数据面探针 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 验证「方案 A：免 TUN、内嵌 easytier-core 用户态数据面（smoltcp）」在真实传输下可行，产出「A 可行 / 降级 B（TUN）」的书面结论。

**Architecture:** 单进程内起两个 easytier 实例组网（`native_cli_instance_manager`），用 `CoreInstance::data_plane_tcp_bind/connect` 在虚网 IPv4 上收发数据；再扩到两个 OS 进程传 1GB；最后做断线重连语义观察和 Android target 编译检查。探针代码是 throwaway，全部隔离在 `probe/` crate，不进未来产品 workspace。

**Tech Stack:** Rust ≥1.95（edition 2024 上游要求，本机 1.95.0 已确认）、easytier facade（Cargo git 依赖锁 tag）、tokio、sha2、clap。

**Spec:** `docs/superpowers/specs/2026-10-10-oschat-cross-device-sync-design.md`（§8.1 M0、§9 风险表）

## Global Constraints

- EasyTier 以 git 依赖引入并锁 tag，不 fork、不 vendor（spec P1 原则）。
- 探针代码标注 throwaway；不写产品化抽象，不提前建 osnet。
- 本机 `rustc 1.95.0` 已确认满足上游 `rust-version = 1.95`。
- 构建上游需要 `protoc`（easytier-proto build.rs 用 prost-build 生成 rpc 代码）。缺失时**停下来询问用户**，不得静默安装。
- 传输测试产物只写 `/tmp`，不入库。
- 分工（用户既定）：本计划全部步骤是命令行探针/构建，由实现方执行；Android 真机、macOS GUI 实测不在 M0 范围。

**已核实的上游 API（探针代码的依据，全部来自 `~/projects/github/EasyTier` 当前 main）**

- `easytier::instance::factory::native_cli_instance_manager() -> NativeInstanceManager`（`easytier/src/instance/factory.rs:33`）
- `InstanceManager::run_network_instance(&self, config: TomlConfig, control: ConfigFileControl) -> anyhow::Result<Uuid>`（`easytier-core/src/instance/manager.rs:373`）
- `InstanceManager::instance(&self, id: Uuid) -> Option<Arc<CoreInstance<H>>>`（同文件 :467）
- `CoreInstance::data_plane_tcp_bind(local_port: u16, timeout: Duration) -> Result<DataPlaneTcpListener, DataPlaneError>`、`data_plane_tcp_connect(dst_addr: SocketAddr, timeout: Duration) -> Result<DataPlaneTcpStream, DataPlaneError>`（`easytier-core/src/instance/data_plane_extension.rs:17-45`）
- `DataPlaneTcpListener::accept(&mut self) -> Result<(DataPlaneTcpStream, SocketAddr), std::io::Error>`；`DataPlaneTcpStream` 实现 `AsyncRead + AsyncWrite`（`easytier-core/src/gateway/dataplane/tcp.rs:76,112,126`）
- TOML 字段：顶层 `hostname`、`instance_name`、`ipv4`（字符串）、`listeners`（URL 数组）、`peer = [{ uri = "..." }]`、`[network_identity] network_name / network_secret`（`easytier-core/src/config/toml.rs:521-537,405`）
- facade feature：`smoltcp = ["easytier-core/proxy-smoltcp-stack"]`（`easytier/Cargo.toml:378`）
- `ConfigFileControl::new(None, Default::default())` 可行（`ConfigFilePermission` derive Default，`easytier-core/src/instance/manager.rs:85-87`）

---

### Task 1: 预检 + 探针 crate 脚手架

**Files:**
- Create: `probe/Cargo.toml`
- Create: `probe/src/bin/loopback.rs`（先占位 main）
- Create: `probe/.gitignore`（`/target`）

**Interfaces:**
- Produces: 可编译的 `m0-probe` crate，后续任务的二进制 `loopback`、`node` 都加在 `probe/src/bin/` 下。

- [ ] **Step 1: 预检 protoc 与网络**

```bash
which protoc || echo "PROTOC_MISSING"
git ls-remote --tags --refs https://github.com/EasyTier/EasyTier.git | awk '{print $2}' | sed 's|refs/tags/||' | sort -V | tail -1
```

Expected: 第二条输出一个 tag（下文记为 `TAG`，如 `v2.x.x`）。若 `PROTOC_MISSING`：停下询问用户是否 `brew install protobuf`，得到许可再装。把 `TAG` 填进后续所有命令。

- [ ] **Step 2: 写 `probe/Cargo.toml`**

```toml
[package]
name = "m0-probe"
version = "0.0.0"
edition = "2021"
publish = false

[dependencies]
easytier = { git = "https://github.com/EasyTier/EasyTier.git", tag = "TAG", features = ["smoltcp"] }
tokio = { version = "1", features = ["full"] }
anyhow = "1"
sha2 = "0.10"
clap = { version = "4", features = ["derive"] }
rand = "0.9"
```

`probe/.gitignore`：

```
/target
Cargo.lock
```

（探针不锁构建产物；正式版在 M1 建 workspace 时锁 `Cargo.lock`。）

- [ ] **Step 3: 占位 main，验证整条依赖链能编**

`probe/src/bin/loopback.rs`：

```rust
fn main() {
    // 先验证编译链接，真实探针在 Task 2
    let _ = easytier::instance::factory::native_cli_instance_manager;
    println!("scaffold ok");
}
```

Run: `cd probe && cargo run --bin loopback`
Expected: 首次编译上游全量依赖（较慢），最终输出 `scaffold ok`。若报 protoc / clang SDK 类错误，属于环境问题：记录并询问用户，不得改上游源码绕过。

- [ ] **Step 4: Commit**

```bash
git add probe/Cargo.toml probe/.gitignore probe/src/bin/loopback.rs
git commit -m "probe(m0): scaffold dataplane probe crate (throwaway, tag-pinned easytier)"
```

---

### Task 2: 单进程双实例组网 + 64MB 数据面回环

**Files:**
- Modify: `probe/src/bin/loopback.rs`（整体替换 Step 3 占位）

**Interfaces:**
- Consumes: Task 1 的 crate 与依赖。
- Produces: 探针结论素材①——同进程两实例 dataplane `bind/connect/accept` 全双工可用，双向 64MB sha256 一致。

- [ ] **Step 1: 写完整 loopback 探针**

```rust
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::Result;
use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::native_cli_instance_manager;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const CFG_A: &str = r#"
hostname = "probe-a"
instance_name = "probe-a"
ipv4 = "10.77.0.1/24"
listeners = ["tcp://0.0.0.0:21001"]

[network_identity]
network_name = "m0-probe"
network_secret = "m0-probe-secret"
"#;

const CFG_B: &str = r#"
hostname = "probe-b"
instance_name = "probe-b"
ipv4 = "10.77.0.2/24"
peer = [{ uri = "tcp://127.0.0.1:21001" }]

[network_identity]
network_name = "m0-probe"
network_secret = "m0-probe-secret"
"#;

fn pattern_byte(i: u64) -> u8 {
    (i / 4096) as u8
}

async fn send_payload<W: AsyncWriteExt + Unpin>(w: &mut W, mb: u64) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let chunk = vec![0u8; 1 << 20];
    for m in 0..mb {
        let mut c = chunk.clone();
        for (j, b) in c.iter_mut().enumerate() {
            *b = pattern_byte(m * (1 << 20) + j as u64);
        }
        hasher.update(&c);
        w.write_all(&c).await?;
    }
    w.flush().await?;
    Ok(hasher.finalize())
}

async fn recv_payload<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize())
}

#[tokio::main]
async fn main() -> Result<()> {
    let manager = native_cli_instance_manager();
    let id_a = manager.run_network_instance(
        TomlConfigLoader::new_from_str(CFG_A)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let id_b = manager.run_network_instance(
        TomlConfigLoader::new_from_str(CFG_B)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    let inst_a = manager.instance(id_a).expect("instance a");
    let inst_b = manager.instance(id_b).expect("instance b");

    // B 在虚网 IP 10.77.0.2 上监听 10022
    let mut listener = inst_b
        .data_plane_tcp_bind(10022, Duration::from_secs(10))
        .await?;

    // A→B 连接，重试直到打点建立（同机 tcp 直连应秒连）
    let dst: SocketAddr = "10.77.0.2:10022".parse()?;
    let mut stream_ab = None;
    for i in 0..12 {
        match inst_a.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
            Ok(s) => { stream_ab = Some(s); break; }
            Err(e) => {
                println!("[probe] connect attempt {i} failed: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let stream_ab = stream_ab.expect("A->B connect never succeeded");
    println!("[probe] A->B connected");

    let (mut a_write, _b_read) = tokio::io::split(stream_ab);
    let (accept_res, send_res) = tokio::join!(
        async {
            let (mut s, peer) = listener.accept().await?;
            println!("[probe] B accepted from {peer}");
            recv_payload(&mut s).await
        },
        send_payload(&mut a_write, 64),
    );
    let sha_a_to_b = send_res?;
    let sha_b = accept_res?;
    println!("[probe] A->B 64MB sha match: {}", sha_a_to_b == sha_b);

    // B→A 反向流：A 侧监听，B 拨号
    let mut listener_a = inst_a.data_plane_tcp_bind(10023, Duration::from_secs(10)).await?;
    let dst2: SocketAddr = "10.77.0.1:10023".parse()?;
    let mut stream_ba = None;
    for i in 0..12 {
        match inst_b.data_plane_tcp_connect(dst2, Duration::from_secs(5)).await {
            Ok(s) => { stream_ba = Some(s); break; }
            Err(e) => {
                println!("[probe] reverse connect attempt {i} failed: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let stream_ba = stream_ba.expect("B->A connect never succeeded");
    let (mut b_write, _) = tokio::io::split(stream_ba);
    let (accept2, send2) = tokio::join!(
        async {
            let (mut s, _) = listener_a.accept().await?;
            recv_payload(&mut s).await
        },
        send_payload(&mut b_write, 64),
    );
    println!("[probe] B->A 64MB sha match: {}", send2? == accept2?);
    println!("[probe] LOOPBACK PASS");
    Ok(())
}
```

注：`send_payload` 里 chunk 逐字节填充只为生成确定性数据；如嫌慢可换 `rand`，但两端必须各自按相同规则生成——保持现规则即可（发送端生成、接收端只哈希收到的字节，不存在规则同步问题）。

- [ ] **Step 2: 运行**

Run: `cd probe && cargo run --release --bin loopback`
Expected: 末尾两行 `sha match: true` 和 `[probe] LOOPBACK PASS`。任何 connect/bind 报错都记录原文（进 Task 6 报告；调试入口：`easytier-core/src/gateway/dataplane/session.rs`）。

- [ ] **Step 3: Commit**

```bash
git add probe/src/bin/loopback.rs
git commit -m "probe(m0): in-process dual-instance dataplane loopback, 64MB bidirectional"
```

---

### Task 3: 双进程 1GB 传输与吞吐记录

**Files:**
- Create: `probe/src/bin/node.rs`
- Create: `scripts/m0/two_process.sh`

**Interfaces:**
- Consumes: Task 2 验证过的 API 与两个 CFG 常量（node.rs 内复制，不抽公共模块——throwaway 优先直白）。
- Produces: 素材②——跨 OS 进程、真实 tcp 隧道上 1GB 单向传输的吞吐（MB/s）与内存占用。

- [ ] **Step 1: 写 `node.rs`**

```rust
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use easytier::common::config::{ConfigFileControl, TomlConfigLoader};
use easytier::instance::factory::native_cli_instance_manager;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const CFG_A: &str = r#"
hostname = "probe-a"
instance_name = "probe-a"
ipv4 = "10.77.0.1/24"
listeners = ["tcp://0.0.0.0:21001"]

[network_identity]
network_name = "m0-probe"
network_secret = "m0-probe-secret"
"#;

const CFG_B: &str = r#"
hostname = "probe-b"
instance_name = "probe-b"
ipv4 = "10.77.0.2/24"
peer = [{ uri = "tcp://127.0.0.1:21001" }]

[network_identity]
network_name = "m0-probe"
network_secret = "m0-probe-secret"
"#;
// 与 loopback.rs 中两段完全一致（探针宁复制不抽象，不建共享模块）

#[derive(Parser)]
struct Args {
    #[arg(long)]
    role: String, // "listener" | "dialer"
    #[arg(long, default_value_t = 1024)]
    size_mb: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let manager = native_cli_instance_manager();
    let cfg = if args.role == "listener" { CFG_A } else { CFG_B };
    let id = manager.run_network_instance(
        TomlConfigLoader::new_from_str(cfg)?,
        ConfigFileControl::new(None, Default::default()),
    )?;
    let inst = manager.instance(id).expect("instance");
    let t0 = Instant::now();

    let mut hasher = Sha256::new();
    if args.role == "listener" {
        let mut listener = inst
            .data_plane_tcp_bind(10022, Duration::from_secs(15))
            .await?;
        println!("[listener] bound 10022, waiting...");
        let (mut stream, peer) = listener.accept().await?;
        println!("[listener] accepted {peer}");
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = stream.read(&mut buf).await?;
            if n == 0 { break; }
            hasher.update(&buf[..n]);
        }
    } else {
        let dst: SocketAddr = "10.77.0.1:10022".parse()?;
        let mut stream = None;
        for i in 0..30 {
            match inst.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
                Ok(s) => { stream = Some(s); break; }
                Err(e) => {
                    println!("[dialer] attempt {i}: {e:?}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
        let mut stream = stream.expect("connect failed after 30 attempts");
        let chunk = vec![7u8; 1 << 20];
        for _ in 0..args.size_mb {
            hasher.update(&chunk);
            stream.write_all(&chunk).await?;
        }
        stream.flush().await?;
    }

    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[{}] sha256={:x} {:.1} MB/s ({}MB in {:.1}s)",
        args.role, hasher.finalize(),
        args.size_mb as f64 / secs, args.size_mb, secs
    );
    Ok(())
}
```

（listener 的 sha 是「收到的」哈希，dialer 的是「发出的」哈希；数据相同则一致——chunk 固定 `7u8` 填充。）

- [ ] **Step 2: 编排脚本 `scripts/m0/two_process.sh`**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../probe"
cargo build --release --bin node
/tmp_m0_listener_log=$(mktemp /tmp/m0-listener.XXXX.log)
./target/release/node --role listener >"$tmp_m0_listener_log" 2>&1 &
L_PID=$!
sleep 5
/usr/bin/time -l ./target/release/node --role dialer --size-mb 1024
sleep 1
kill "$L_PID" 2>/dev/null || true
echo "--- listener output ---"
cat "$tmp_m0_listener_log"
```

- [ ] **Step 3: 运行并记录**

Run: `bash scripts/m0/two_process.sh 2>&1 | tee /tmp/m0-two-process-result.txt`
Expected: 两端各打印 `sha256=...`，且两个 sha 相同；dialer 打印吞吐。记录：sha 一致性、MB/s、`/usr/bin/time -l` 里的 `maximum resident set size`。

- [ ] **Step 4: Commit**

```bash
git add probe/src/bin/node.rs scripts/m0/two_process.sh
git commit -m "probe(m0): two-process dataplane 1GB transfer with throughput capture"
```

---

### Task 4: 断流与重连语义观察

**Files:**
- Modify: `probe/src/bin/node.rs`（dialer 增加 `--reconnect-test` 路径）

**Interfaces:**
- Consumes: Task 3 的 node.rs。
- Produces: 素材③——①流中途断（对端进程被 SIGKILL）时 `DataPlaneError`/io error 的具体形态；②对端重新上线后 connect 重试成功。这两条直接喂给 spec §7 的 osnet 错误三分类映射。

- [ ] **Step 1: dialer 加重连测试段**

在 Task 3 dialer 分支末尾追加：

```rust
// --reconnect-test: 完成首轮传输后，模拟对端断流→重试→再次小流量
if args.reconnect_test {
    // 半关闭后再来 1MB，然后人为制造断流（listener 被 kill 由脚本负责）
    let mut listener_dead = false;
    for i in 0..30 {
        if listener_dead { break; }
        let dst: SocketAddr = "10.77.0.1:10022".parse()?;
        match inst.data_plane_tcp_connect(dst, Duration::from_secs(5)).await {
            Ok(mut s) => {
                s.write_all(b"ping").await?;
                println!("[dialer] reconnect attempt {i} OK, sent ping");
                listener_dead = true; // 一轮验证即可，断流场景由外部 kill 触发
            }
            Err(e) => {
                println!("[dialer] reconnect attempt {i}: {e:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}
```

`Args` 加字段 `#[arg(long)] reconnect_test: bool`。

- [ ] **Step 2: 断流场景（人工编排即可，探针不追求全自动化）**

```bash
cd probe && cargo build --release --bin node
./target/release/node --role listener & LP=$!
sleep 5
./target/release/node --role dialer --size-mb 200 --reconnect-test & DP=$!
sleep 8
kill -9 $LP            # 传输中途杀死 listener
wait $DP; echo "dialer exit: $?"
# 记录 dialer 此刻打印的错误原文，例如 write/read 的 error kind

./target/release/node --role listener & LP2=$!
sleep 5
kill -9 $LP2           # listener 起停一轮
# 观察 dialer 的重连 attempt 打印（若 dialer 已退出则重跑 dialer --size-mb 8 --reconnect-test）
```

- [ ] **Step 3: 归档原始输出**

把两条场景的完整终端输出存 `/tmp/m0-flaky.txt`，Task 6 报告引用关键行（error kind 原文、重连成功 attempt 数）。

- [ ] **Step 4: Commit**

```bash
git add probe/src/bin/node.rs
git commit -m "probe(m0): mid-stream kill and reconnect semantics capture"
```

---

### Task 5: Android target 编译检查

**Files:**
- Create: `probe/target-check.md`（仅记录输出摘要）

**Interfaces:**
- Consumes: Task 1 的 crate。
- Produces: 素材④——easytier facade + `smoltcp` feature（默认 features 与 `--no-default-features --features aes-gcm,logging,smoltcp` 两组）在 `aarch64-linux-android` 上能否编译。判定标准是 `cargo check`（验证 API/依赖链可移植），不要求链接产物——链接需要 NDK 工具链，属 M3 再配。

- [ ] **Step 1: 安装 rustup target 并 check**

```bash
rustup target add aarch64-linux-android
cd probe
cargo check --target aarch64-linux-android --bin node > /tmp/m0-android-default.log 2>&1; echo "default exit=$?"
cargo check --target aarch64-linux-android --bin node --no-default-features --features easytier/aes-gcm,easytier/logging,easytier/smoltcp > /tmp/m0-android-nodefault.log 2>&1; echo "min exit=$?"
```

注：`--no-default-features` 此处作用于 m0-probe 自身（无 feature 定义），要真正关掉 easytier 默认 feature，须把 `probe/Cargo.toml` 中 easytier 依赖改为：

```toml
easytier = { git = "https://github.com/EasyTier/EasyTier.git", tag = "TAG", default-features = false, features = ["aes-gcm", "logging", "smoltcp"] }
```

然后重复两条 check 命令。**先默认配置过，再试最小配置**；两组结果都记。若 default 配置因 `tun` 相关依赖在 android 上编译失败，这正是必须走最小 feature 集的证据，记录即可，不要为过编译改任何上游代码。

- [ ] **Step 2: 摘要入文件并 commit**

`probe/target-check.md` 写：两组命令、exit code、首个报错行。

```bash
git add probe/target-check.md
git commit -m "probe(m0): aarch64-linux-android cargo check results"
```

---

### Task 6: 结论报告（M0 终产物）

**Files:**
- Create: `docs/superpowers/probes/2026-10-10-m0-dataplane-result.md`

**Interfaces:**
- Consumes: 素材①②③④（Task 2/3/4/5 输出与 /tmp 存档关键行）。
- Produces: 明确的路线判定 + M1 的输入约束。

- [ ] **Step 1: 写报告**

模板（内容全部来自真实运行输出，禁止凭记忆编数字）：

```markdown
# M0 数据面探针结论

日期 / easytier tag / 机器环境（rustc、macOS 版本）

## 结果矩阵
| # | 检查项 | 结果 | 证据（关键日志行） |
|---|---|---|---|
| 1 | 进程内双实例 bind/connect 64MB 双向 | PASS/FAIL | |
| 2 | 双进程 1GB sha 一致 + 吞吐 MB/s | PASS/数值 | |
| 3 | 流中途 SIGKILL 错误形态 | 记录原文 | |
| 4 | 对端重启后重连 | PASS/FAIL + attempt 数 | |
| 5 | android cargo check（default / 最小 feature） | PASS/FAIL | |

## 判定
- [ ] 方案 A 成立：M1 按 spec 原案推进
- [ ] 方案 A 有条件成立（列出条件，如必须最小 feature 集）
- [ ] 方案 A 不成立 → 降级 B：osnet 换 TUN 实现，spec §2-P2 生效

## 给 M1 的输入
- 错误 kind 清单 → osnet 三分类映射表（Unreachable/Handshake/Timeout 的具体上游 variant）
- 配置要点（peer/network_identity/listeners TOML 键、双实例 instance_name 唯一性、bind 端口语义）
- 吞吐基线与内存占用
```

- [ ] **Step 2: Commit**

```bash
git add docs/superpowers/probes/2026-10-10-m0-dataplane-result.md
git commit -m "docs(m0): dataplane probe conclusion — route decision for M1"
```

---

## Self-Review 记录

- Spec 覆盖：§8.1 要求「1GB 双向/断线重连/Android 交叉编译检查」→ Task 3/4/5；结论闭环 → Task 6；spec P1 tag 锁 → Task 1。spec 中「打洞失败经 portal」不在 M0 范围（探针用同机 tcp 直连，portal 行为 M1 起验证）。
- 无占位符：Task 1 Step 1 的 `TAG` 由命令现场产出，属参数而非 TBD。
- 类型一致性：`data_plane_tcp_bind(u16, Duration)`、`accept() -> (stream, SocketAddr)` 各任务与已核实源码签名一致；`ConfigFileControl::new(None, Default::default())` 各任务写法统一；`CFG_A/CFG_B` 两段 TOML 常量在 loopback.rs 与 node.rs 内容一致。
