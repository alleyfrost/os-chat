# M1 — VPS 部署与次验收清单（用户执行文档）

日期：2026-10-10 · 分支 `sdd/m1-onboarding` · 依据设计 `specs/2026-10-10-m1-onboarding-design.md`（D2/D3/D6、§8.3、§9 R2/R3）
本文档是 M1 的**次验收**执行清单：本地四进程**主验收**已全绿（`plans/m1-integration-log.md`，2026-10-10）。

分工约定（沿用 SDD 全程）：agent 写脚本/文档/构建；**VPS 上的真实操作（安装、起停进程、两台真机跑 osctl）由用户执行**。本清单每一步都可直接照做，命令均为终态。

目标环境：
- VPS：`47.98.111.161`（阿里云，x86_64 Linux，AcePanel 面板，nginx 已持有 `oschat.alleyfrost.cn` 证书——设计 D3）。
- 两台真实设备（macOS）：A=创建设备（dev-1 / 10.77.0.2），B=加入设备（dev-2 / 10.77.0.3）。

系统总览（三条链路，互不串扰）：

```
设备 osctl ──https──▶ nginx :443 ──/intro/ 反代──▶ intro-svc 127.0.0.1:7540（控制/匹配码/roster）
设备 easytier 实例 ──tcp──▶ hub(easytier-core) 0.0.0.0:11010（数据面中转，密文，无身份）
设备 ↔ 设备：overlay 虚IP 10.77.0.x:7442 上的 osnet 控制流（经 hub 中转）
```

---

## 1. 前置（Prerequisites）

### 1.1 方案 A（**首选**）：VPS 上直接构建

本节产物是 `cargo build --release -p intro-svc`：intro-svc 依赖树无 easytier、无 prost-build——**不需要 protoc**（实测 `cargo tree -p intro-svc` 零命中）；`libsqlite3-sys`（sqlx bundled SQLite，构建期编译 amalgamation）需要基础 C 工具链。protoc 只在编译含 easytier 的组件时才需要——本里程碑仅出现在 §2 选项 2（源码安装上游 easytier-core，其 `easytier-proto` 用 prost-build 现场生成代码，另含 `kcp-sys` 的 C 段）。

VPS 上（root）：

```bash
# Rust toolchain
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env

# C 工具链（intro-svc 的 libsqlite3-sys bundled 编译必需）
apt-get update && apt-get install -y build-essential

# protoc：本节 -p intro-svc 不需要；仅 §2 选项 2 源码装 easytier 时再装（prost-build ≥3.6）
#   apt-get install -y protobuf-compiler && protoc --version

# 目录
mkdir -p /opt/ace/apps/oschat/bin
git clone <你的仓库> /opt/ace/apps/oschat/src && cd /opt/ace/apps/oschat/src
git checkout sdd/m1-onboarding     # 或合并后的主干 commit
cargo build --release -p intro-svc
cp target/release/intro-svc /opt/ace/apps/oschat/bin/
```

注：本节构建命令带 `-p intro-svc`，不会编译 easytier/easytier-core（osnet 不部署到 VPS——hub 用上游二进制，见 §2）；若 gcc 缺失会在 `libsqlite3-sys` 构建脚本处报错——那是前置未装，不是代码问题。

### 1.2 方案 B（备选）：macOS 交叉编译 musl 静态产物后 scp 上传

静态 musl 二进制在任意 x86_64 Linux 直接跑，VPS 不需要 toolchain。**推荐用 cargo-zigbuild 而不是裸 `--target x86_64-unknown-linux-musl`**：裸交叉要求 musl 原生 C 工具链——本节产物（`-p intro-svc`）依赖树里的 C 段是 `libsqlite3-sys`（sqlx bundled SQLite，构建期编译 amalgamation）与它的 `cc` 调用，需要 clang/musl-gcc 配合，配置繁琐且报错难读；zig 自带 musl C 编译器，一条命令解决。（最终复盘勘误：原句称 intro-svc 经「reqwest rustls-tls 链路」拖 `ring`、并点名 `kcp-sys`——不成立。intro-svc 不依赖 reqwest；`ring`（rustls 链路）只在 osnet/osctl 的依赖树里，`kcp-sys` 属 easytier（osnet）。osctl 按 §6.1 在设备宿主机构建、不在本节的 VPS 交叉产物中；仅当把本节命令扩展为连 osnet 一起交叉时，这两段 C 才进入 zig 构建链，zig 同样覆盖。）protoc 对本节 `-p intro-svc` 不需要——intro-svc 依赖树无 prost-build（实测 `cargo tree -p intro-svc` 零命中）；仅当把命令扩展为连 osnet/easytier 一起交叉时才需宿主 protoc ≥3.6。

构建机（本仓库 macOS 开发机）：

```bash
rustup target add x86_64-unknown-linux-musl
brew install zig            # 仅 -p intro-svc 无需 protobuf；扩展交叉 osnet 时再加 brew install protobuf
cargo install cargo-zigbuild
cd /Users/alleyfrost/projects/apps/os-chat
cargo zigbuild --release --target x86_64-unknown-linux-musl -p intro-svc
scp target/x86_64-unknown-linux-musl/release/intro-svc \
  root@47.98.111.161:/opt/ace/apps/oschat/bin/
```

只构建/上传 intro-svc：osctl 跑在两台 macOS 真机上（§6.1 宿主构建），VPS 上不需要它。

（hub 用上游 release 二进制或 VPS `cargo install`，见 §2，二选一即可，与本节无关。）

**诚实声明**：本节 zigbuild 交叉链本会话未实跑验证（构建机无 zig，任务约定不安装），命令按 cargo-zigbuild 上游文档写法给出——未跑通前方案 A（§1.1）仍是首选。

---

## 2. hub：上游 easytier-core v2.7.0，纯监听、**无身份**

角色定位（预检已裁决，`probe/hub-preflight.md` 结论一览第 1 行）：easytier v2.7.0 允许 hub **不带 `[network_identity]`** 运行并接受带身份 client 的接入；circle 间隔离由数据面按各 client 自身的 network_name/secret 结构性保证（异网即拒 `NoOverlayRoute`）。因此 **hub 进程与 `hub.toml` 本身不含任何 circle secret——hub 被攻破也拿不到可泄之物**（同文「Task 8/9 拓扑决定」段）。但这不等于 VPS 整机无 secret：**intro.sqlite 以明文保存全部圈子的 network secret**（create 落盘，crates/intro-svc/src/api.rs:148-152；redeem 还直接把 secret 返回给新设备，api.rs:304），故 intro.sqlite 本身与 §7 的 `.backup` 副本须**按私钥级保护**（权限 0600、不入备份同步/对象存储明文）。

hub 的监听形态 = 探针常量 `CFG_HUB`（`probe/src/bin/hub.rs:16-23`）的独立二进制等价物：`listeners = ["tcp://0.0.0.0:11010"]`，无 network_identity。

### 2.1 取二进制（二选一）

```bash
# 选项 1：官方 release v2.7.0 二进制
#   发布页 https://github.com/EasyTier/EasyTier/releases/tag/v2.7.0，
#   取 linux x86_64 压缩包（形如 easytier-linux-x86_64-v2.7.0.tar.gz，内含 easytier-core/easytier-cli；
#   资产名若与所示不符，以发布页实际列表为准）
tar xzf easytier-linux-x86_64-v2.7.0.tar.gz
install -m 0755 easytier-core /usr/local/bin/

# 选项 2：源码安装（需要 build-essential + protoc——§1.1 的可选项那行）
cargo install --git https://github.com/EasyTier/EasyTier.git --tag v2.7.0 easytier-core
```

版本必须钉 `v2.7.0`——与 osnet 依赖的 git tag 同一把 lock（crates/osnet/Cargo.toml:7,11），协议不一致会导致握手形态污染 §6.2 采集表。

### 2.2 配置与启动（systemd 或 AcePanel 面板进程管理，二选一）

TOML 落盘 `/opt/ace/apps/oschat/hub.toml`（照抄 CFG_HUB 形态，`[flags] no_tun` 对无身份监听实例无害，保留以免差异）：

```toml
hostname = "vps-hub"
instance_name = "vps-hub"
listeners = ["tcp://0.0.0.0:11010"]

[flags]
no_tun = true
```

等价纯命令行形态（不想写 TOML 时）：`easytier-core --listeners tcp://0.0.0.0:11010`（不传 `--network-name/--network-secret` 即无身份；本文所述 v2.7.0 CLI flag 名——`--listeners/-c/--network-name/--network-secret`——以 `easytier-core --help` 实际输出为准）。

systemd 单元 `/etc/systemd/system/oschat-hub.service`：

```ini
[Unit]
Description=oschat M1 hub (easytier-core v2.7.0, listener-only, no identity)
After=network-online.target

[Service]
ExecStart=/usr/local/bin/easytier-core -c /opt/ace/apps/oschat/hub.toml
Environment=RUST_LOG=info
Restart=always
RestartSec=2
User=root

[Install]
WantedBy=multi-user.target
```

```bash
systemctl daemon-reload && systemctl enable --now oschat-hub
ss -lntp | grep 11010          # 期望 tcp:LISTEN 0.0.0.0:11010 easytier-core
```

（备选：AcePanel「进程守护/计划任务」添加同名命令并注入 `RUST_LOG=info`——与 systemd 二选一，不要双管。）

**§6.2 采集需要 hub 侧日志**：`RUST_LOG=info` 必设（journald 收 stderr），`journalctl -u oschat-hub` 即原始握手拒绝日志的来源。

### 2.3 防火墙/ACL 口径（plain 版）

- 放行 **TCP 11010** 入向：阿里云安全组 + （若启用）`ufw allow 11010/tcp`。源地址可 0.0.0.0/0——hub 无身份、无 secret、无需白名单。
- 防护模型一句话：**任何能到达 11010 的人都可以尝试 peering，但没有正确 network_name/secret 就连不进任何 circle**（预检实测：异网连接被数据面即时拒绝，非超时侥幸）。不需要 nginx、不需要 TLS 卸载（内容已被 easytier 网络密钥加密，设计 D3）。
- 端口 7442 **不用开**：那是 overlay 虚IP 上的 osnet 控制端口，只在 tunnel 内部路由。

---

## 3. intro-svc：`--bind 127.0.0.1:7540 --db /opt/ace/apps/oschat/intro.sqlite`

行为事实（部署依赖，均已在码验证）：
- 参数：`--bind`（默认 `127.0.0.1:7540`）、`--db`（默认 `intro.sqlite`，文件不存在自动创建，WAL 模式，crates/intro-svc/src/main.rs:10-19、src/db.rs:35-55）。**只绑 127.0.0.1**，公网入口一律走 §4 nginx。
- env：`INTRO_BOOTSTRAP_PEERS` **逗号分隔多个 URI**（每项 trim、空项丢弃，crates/intro-svc/src/lib.rs:28-40）；`INTRO_URL` 为服务公网前缀。
- **create 与 redeem 响应都带 `bootstrap_peers` 与 `ctrl_port`**（0edde2d，crates/intro-svc/src/api.rs:192-196 与 311-315）——owner 设备 `osctl create` 落盘即得 hub 地址，组网闭环无需人工干预。
- 限速按 IP 计：create 5 次/小时、redeem 3 次/分钟 + 10 次/小时（api.rs:122-129、210-221）。IP 取 `X-Forwarded-For` **首项**（api.rs:48-60）→ **nginx 必须覆盖式写 XFF**，见 §4 硬性要求。

systemd 单元 `/etc/systemd/system/oschat-intro.service`：

```ini
[Unit]
Description=oschat M1 intro-svc
After=network-online.target

[Service]
WorkingDirectory=/opt/ace/apps/oschat
ExecStart=/opt/ace/apps/oschat/bin/intro-svc --bind 127.0.0.1:7540 --db /opt/ace/apps/oschat/intro.sqlite
Environment=INTRO_URL=https://oschat.alleyfrost.cn/intro
Environment=INTRO_BOOTSTRAP_PEERS=tcp://47.98.111.161:11010
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
```

```bash
systemctl daemon-reload && systemctl enable --now oschat-intro
# 就绪行：stdout 打印 `intro-svc listening on 127.0.0.1:7540`（main.rs:35，只记绑定地址不记 secret）
journalctl -u oschat-intro -n 5
```

（备选：AcePanel 进程守护添加同命令，环境变量须在面板 env 里同值注入。`INTRO_BOOTSTRAP_PEERS` 多出口示例：`tcp://47.98.111.161:11010,tcp://<IPv6>:11010`。）

---

## 4. nginx：`/intro/` 反代 location（AcePanel site 片段）

AcePanel 实测结构（设计 D3 依据）：站点主配置 `/opt/ace/sites/oschat_alleyfrost_cn/config/nginx.conf` 的 server 块 `include` 了 `config/site/*.conf` 自定义片段目录——**新增 location 只需在该目录放一个 .conf，面板重载时自动带入**，不动面板生成的其余文件。

新建 `/opt/ace/sites/oschat_alleyfrost_cn/config/site/intro.conf`：

```nginx
# oschat M1 intro-svc 反代（放 config/site/ 目录即被 server 块自动 include）
location /intro/ {
    # 尾斜杠语义：/intro/ 前缀 + proxy_pass 带 URI 的 http://127.0.0.1:7540/
    # → 剥掉 /intro 前缀转发：POST /intro/v1/circles → 上游 POST /v1/circles，
    #   命中 axum nest("/v1") 的六条路由（intro-svc/src/lib.rs:120-127）。
    proxy_pass http://127.0.0.1:7540/;

    proxy_set_header Host $host;

    # 【硬性要求，T5 评审 I2】覆盖式，不是追加式：
    # intro-svc 的限速取 XFF 首项（api.rs:48-60）；若用 $proxy_add_x_forwarded_for
    # （追加语义），客户端自带伪造 XFF 即恒为首项，每 IP 限速形同虚设。
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_set_header X-Real-IP $remote_addr;

    # 无 websocket 头：全部端点是一次性 HTTP 请求/响应，无 Upgrade/Connection 需求，
    # 加了反而引入无关配置。
}
```

生效（两种方式等价，任选其一）：

```bash
nginx -t && nginx -s reload        # 方式一：命令行
# 方式二：AcePanel 网站 → oschat.alleyfrost.cn → 配置/反向代理 → 保存（面板自动 reload）
```

**验收探针**（不消耗限速配额、不落库）：`curl -i -s https://oschat.alleyfrost.cn/intro/v1/circles/anyname/roster` 期望 **401 + `{"error":"unauthorized"}`**（无 Bearer 走 roster 鉴权分支）——出现 404/502 即 location 映射未生效，检查尾斜杠与 include。

设备侧 URL 拼接核对：osctl 请求 `{intro_url}/v1/circles`（crates/osctl/src/main.rs:245），`intro_url=https://oschat.alleyfrost.cn/intro`（无尾斜杠，尾斜杠也会被 osctl 剥掉，main.rs:223）→ 完整路径 `/intro/v1/circles`，与上面 location 剥前缀语义精确对合。

---

## 5. 客户端常量（设备侧零配置）

- osctl 编译期默认 `OSCHAT_INTRO_URL=https://oschat.alleyfrost.cn/intro`（Task 7 落地原文：crates/osctl/src/main.rs:25-26 `DEFAULT_INTRO_URL`；env 覆盖逻辑 main.rs:216-224）。**两台真机装好后不需要设置任何环境变量**即可 create/join；只有联调/回环测试才需要 env 覆盖。
- 数据目录：macOS 默认 `~/Library/Application Support/oschat/oschat.toml`（目录 0700、文件出生即 0600，osctl/src/store.rs；`OSCHAT_DATA_DIR` 可覆盖）。**文件内含 network secret 与 device_token，不要拷给别人**；换设备=重新 join。
- 控制端口：overlay 虚IP 上 `7442`（`osnet::CTRL_PORT`，crates/osnet/src/lib.rs:31；服务端响应 `ctrl_port` 与之对齐，intro-svc api.rs:18）。设备侧防火墙无需动作（经 hub 中转，本机不监听物理口——run.rs 模块头 R2 结论，`physical_listener = None`）。

---

## 6. 次验收清单（用户执行，两台真机）

流程与断言形态 = `scripts/m1/osctl_serve_smoke.sh` 第 3-8 步与 `scripts/m1/integration_local.sh`（主验收 6/6 全绿记录在 `plans/m1-integration-log.md`）的跨网重放；此处为可直接照做的真机版。

### 6.1 主流程：create → code → join → peers → ping → 掉线/回线观察

设备侧安装（两台各做）：`cargo build --release -p osctl` 后把 `target/release/osctl` 放进 PATH（本 workspace 无 CI 产物分发，宿主构建即唯一来源）。

```bash
# A（创建设备）
osctl create --name MBA
#   契约行：circle created
#           code: <6位数字> (expires <RFC3339>)
grep bootstrap_peers ~/Library/Application\ Support/oschat/oschat.toml
#   必须看到 ["tcp://47.98.111.161:11010"]——owner 组网闭环（0edde2d）的检查点

# B（加入设备）
osctl join <6位码> --name Studio
#   契约行：joined as dev-2 10.77.0.3

# A：常驻观测（前台即可，Ctrl-C 干净退出）
osctl serve
#   期望 EVENT 行：EVENT <seq> dev-2 online（B 起来后 ≤60s，见下方 I-③ 注）

# B：一次性观测（推荐形态）
osctl peers --wait 45
#   期望表格含：dev-1 MBA true <rtt_ms> -     且 exit 0
osctl ping dev-1 --timeout 5 --wait 45
#   期望契约行：pong dev-1 rtt=<n>ms

# 掉线观察：A 上 Ctrl-C（SIGTERM/中断→Bye 即时路径，兜底 staleness=5s tick×miss3=15s）
# B 侧：A 已停后重跑 `osctl peers --wait 30` → dev-1 ONLINE false；
#       或 B 也跑 `osctl serve` → ≤15s 出现 EVENT n dev-1 offline
# 回线观察：A 重启 `osctl serve` 后，B `osctl peers --wait 45` → dev-1 重新 true
```

**操作注意（T8 评审 I-③，必读）**：roster 是 60s 周期轮询，**当前没有生产唤醒路径**——已常驻的 serve 要等自己的下一次轮询才能认识新入网者（最长 ~60s），这会静默超出 `--wait 30/45` 窗口。因此**可靠观测形态 = 用全新进程的一次性 `osctl peers` / `osctl ping`**：新进程启动即首拉 roster（含全部已入网设备），且等待循环内对离线名单项主动短超时探测（crates/osctl/src/run.rs 模块头 adaptation），把「对端名单收敛」折叠进观测本身。常驻 serve 用于观察 EVENT/STATE 流，不用于限时断言。**同一台机器上 `peers`/`ping` 与常驻 `serve` 不能同跑**（同虚IP冲突，osctl/src/main.rs:57-65 命令文档明示）。

全部通过 = M1 次验收（跨网 NAT 场景）达成；逐条结果建议照 `m1-integration-log.md` 的表式记录。

### 6.2 Handshake 采集（三步注入 → 原始报错贴表 → osnet/error.rs 补丁任务输入）

背景：`crates/osnet/src/error.rs:42-44` 的 `classify_dataplane` 兜底分支留有注释——「Handshake 无实测形态（M0），VPS 次验收采集后在此补分支（设计 §9 R3）」。本节三行表填完，即开一个补丁任务把实测形态回填 error.rs 分支。

采集纪律：每一步先做注入，再跑观测命令，**把设备 stdout/stderr 与 hub 侧日志的原始输出原样粘贴进表**（不要转述、不要删减）。LAST_ERROR 读数纪律（最终复盘 F-2 后已变）：设备侧 `osctl peers` 的 LAST_ERROR 列现在是 osnet 自有分类 token（`classify_dataplane` 按上游 kind 一对一映射，`crates/osnet/src/error.rs:22-46`，如 `unreachable: no-overlay-route`、`timeout: deadline-exceeded`），**不再携带上游 kind debug 名与 message 原文**；raw kind+message 已降级为分类点的 `tracing::debug!`，取原始形态的来源 = **设备 osnet 侧 `RUST_LOG=debug`** 与 **hub 侧 `journalctl -u oschat-hub`**（后者仍是 raw 主来源，这就是 §2.2 强制 `RUST_LOG=info` 的原因）。注意：osctl 今日尚未装 tracing subscriber——若设备侧只见 token/中文兜底行而 debug 原文不可见，把这个「raw 被吞」现象也记进表，它同样是补丁任务的输入。表格 LAST_ERROR 列贴 token 原样（token→kind 对照即 error.rs 分支表），hub 原文按时间窗核对。过期码行的「先 refresh 再注入」步骤不变（下表第 2 行）。

```bash
# 采集前在 VPS 开一个窗口常驻日志（三段各取时间窗）：
journalctl -u oschat-hub --since -5m --no-pager > capture-hub-<n>.log
```

| # | 注入 | 复现命令 | 设备侧原始报错（粘贴） | hub 侧原始日志（粘贴） | 预判映射/备注 |
|---|------|----------|------------------------|------------------------|----------------|
| 1 | **错 secret join** | B 正常 `osctl join` 后，编辑 `~/Library/Application Support/oschat/oschat.toml` 把 `secret` 改为错误值，再 `osctl peers --wait 30`（不跑 serve）；完成后还原 | `osctl peers` 表格 LAST_ERROR 列 + stderr 差值行（若实例启动即失败则记录整行 stderr） | capture-hub-1.log：peering 认证拒绝段 | 预期链路不通 → dial 侧 `NoOverlayRoute`/超时族（LAST_ERROR 读 token：`unreachable: no-overlay-route` 或 timeout 族，error.rs:22-46）；**是否出现真正的 handshake 形态是本采集核心**。若 latest_error 令 `osctl` 报「网络实例启动失败」（Config 折叠，run.rs:55）记之 |
| 2 | **过期码** | **先在 A 上 `osctl code refresh` 重签发一张未消耗的新 active 码**（评审 I2：按文档顺序 §6.1 的旧码已被 B 的 join 置 `used`，而 redeem 先查 used 再查过期——api.rs:246-248——直接改旧码只会得 410 `code_used`，等 24h 也一样，永远采不到 code_expired）。随后在 VPS 把**新码**置过期（新码直接等 24h 自然过期亦可，但 UPDATE 立即生效）：`sqlite3 /opt/ace/apps/oschat/intro.sqlite "UPDATE circles SET code_expires_at = CAST(strftime('%s','now') AS INTEGER) - 1 WHERE code='<新码>';"`；B 执行 `osctl join <新码> --name X`，随后 `curl` 取原始体：`curl -si -X POST https://oschat.alleyfrost.cn/intro/v1/circles/<新码>/redeem -H 'content-type: application/json' -d '{"display_name":"probe","platform":"macos"}'` | osctl 中文行 + curl 原始响应（期望 `410 {"error":"code_expired"}`——active 新码首碰即置 expired，重复探测仍答 expired，api.rs:249-263） | （intro-svc 侧：journalctl -u oschat-intro，可空） | 走 HTTP 错误族非 Handshake；校验 osctl 文案表 main.rs:147 与服务端变体串对齐；限速 3/min 计入（别连打 4 次触发 429，除非顺带采 rate_limited 形态） |
| 3 | **hub 停机时 peers** | 两台 serve 均在线互见后：`systemctl stop oschat-hub`；A 侧观察 EVENT 行；B 跑 `osctl peers --wait 30`；采毕 `systemctl start oschat-hub` 并复测回线 | A 的 `EVENT n dev-2 offline` 时刻（停机→离线判定应 ≤~15s+心跳，记实测秒数）；B 的表格 LAST_ERROR + stderr（bake-in：`unreachable: no-overlay-route` 或 timeout 族 token（`timeout: deadline-exceeded` / `path-not-ready` / `unclassified`，F-2 后 LAST_ERROR 即 error.rs 分类 token，raw `NoOverlayRoute: …` 原文改看设备侧 RUST_LOG=debug 与 hub 日志）） | capture-hub-3.log：停机前连接段 + 重启后重连段 | 验证「hub=单点中转，停机→全断、恢复→自动重连」与 error.rs NoOverlayRoute→Unreachable（error.rs:25）映射；重连 backoff 1→2→4→8→16→30s（osnet/src/control.rs:44-49）记实测回线耗时 |

回填去向：表 + `capture-hub-*.log` 归档到本文件同级的采集记录（或贴进补丁任务的 brief）；补丁任务范围 = `crates/osnet/src/error.rs` 增加/收窄 Handshake 分支（现 44 行兜底 Timeout）+ `osctl/src/run.rs` 对应文案（如需第四类）。**采集完成前不动 error.rs**。

---

## 7. 回滚与「intro-svc 不影响已组网」验证

事实依据：intro-svc 只做「介绍人」（匹配码/名单/seen），**不在数据路径上**；已组网设备之间经 hub 直连中转。`RosterSync` 轮询失败**只记 debug 日志、绝不清空既有名单 watch 状态**（crates/osnet/src/roster.rs:112-115 的 Err 分支；成功轮失败后退避 5s 重试，roster.rs:126-134），已拨链路和心跳照常。

必做验证——**停 intro-svc 后 A/B 仍互 ping（缓存 roster）**：

```bash
# 前置：A/B 各自 `osctl serve` 常驻且 STATE 行互见 online rtt=<n>ms（§6.1 已完成态）
VPS：systemctl stop oschat-intro
等待 ≥90s（覆盖两个 60s 轮询周期 + 5s 重试窗）
# 判据（以常驻 serve 的 STATE 快照行为准）：
#   A/B 两侧 STATE 行持续输出且保持 online rtt=<n>ms，无新 offline EVENT
# 恢复：systemctl start oschat-intro（重启后 roster 续拉，version 单调，无迁移动作）
```

口径说明（诚实条款）：一次性 `osctl peers`/`ping` 是全新进程，**必须**联网拉 roster（无本地缓存回退，run.rs:312-330 的 `loaded` 判定与引导行），所以 intro-svc 停机期间它俩会报「设备名单拉取失败（intro 服务无响应）」——这是观测工具的形态，不是组网回滚失败。回滚判据只认常驻 serve 的 STATE/EVENT 行。

其余回滚事实：
- **数据**：全部状态在 `/opt/ace/apps/oschat/intro.sqlite`（WAL）。备份：`sqlite3 ... ".backup '/opt/ace/apps/oschat/intro.backup.sqlite'"`。schema 启动时自建（db.rs:53-55），回滚旧版二进制直接跑，无迁移脚本。**敏感注意（评审 I1）**：库内 `circles.secret` 是全部圈子的明文 network secret（api.rs:148-152、304），`devices.device_token` 同为长期凭证——intro.sqlite 与其 `.backup` 均按私钥级保护：`chmod 0600` 两个文件，备份产物不上传对象存储/同步盘、不落任何明文副本。
- **服务回滚顺序**：换 `/opt/ace/apps/oschat/bin/intro-svc` → `systemctl restart oschat-intro`。nginx/hub 不需要动（契约端点集在 M1 内不变）。
- **hub 停机 ≠ intro 停机**：hub 停 = 已组网断中转（§6.2 第 3 步实测），intro 停 = 仅新 join/新设备观测不可用。两进程互不依赖，可分别重启。
- 设备侧彻底重来：删 `oschat.toml` 即回到未入网态；圈子侧旧设备行留在 roster（M1 无移除端点，roster.rs:160 注释），换 secret 重新 create 即等效「重建圈子」。

---

## 附：本文档引用锚点速查

| 事实 | 锚点 |
|------|------|
| intro-svc `--bind/--db` 默认值与就绪行 | crates/intro-svc/src/main.rs:10-19, 35 |
| `INTRO_BOOTSTRAP_PEERS` 逗号分隔解析 | crates/intro-svc/src/lib.rs:28-40 |
| create/redeem 均回 bootstrap_peers/ctrl_port | crates/intro-svc/src/api.rs:192-196, 311-315（commit 0edde2d） |
| XFF 首项 → 限速 IP | crates/intro-svc/src/api.rs:48-60；限额 api.rs:122-129, 210-221 |
| 过期态 expired（区别于 used） | crates/intro-svc/src/api.rs:246-263；schema `code_expires_at` src/schema.sql:3-4 |
| osctl 编译期 INTRO URL | crates/osctl/src/main.rs:25-26, 216-224 |
| hub 无身份结论 / CFG_HUB 形态 | probe/hub-preflight.md 结论一览；probe/src/bin/hub.rs:16-23 |
| CTRL_PORT=7442 / 心跳默认 5s×3 | crates/osnet/src/lib.rs:31；crates/osnet/src/control.rs:38-49 |
| roster 失败保态（回滚依据） | crates/osnet/src/roster.rs:112-115, 126-134 |
| Handshake 分支占位（采集回填点） | crates/osnet/src/error.rs:42-44 |
| 一次性观测与同机互斥告诫 | crates/osctl/src/run.rs 模块头 adaptation；crates/osctl/src/main.rs:57-65 |
| 主验收全绿记录 | docs/superpowers/plans/m1-integration-log.md |
| 参考流程脚本 | scripts/m1/osctl_serve_smoke.sh、scripts/m1/integration_local.sh |
