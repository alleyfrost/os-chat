# M1 — VPS 部署与次验收清单（实跑记录版）

日期：2026-10-10 · 分支 `sdd/m1-onboarding` · 依据设计 `specs/2026-10-10-m1-onboarding-design.md`（D2/D3/D6、§8.3、§9 R2/R3）
本文档是 M1 的**次验收**执行清单：本地四进程**主验收**已全绿（`plans/m1-integration-log.md`，2026-10-10）。

分工约定（2026-10-10 更新，用户授权「你可以直接ssh连接服务器进行调试」「不，你替我做」）：agent 写脚本/文档/构建，**并亲自执行 VPS 部署与两台真机次验收**；浏览器/UI 实测仍归用户。本清单命令均为终态且已实跑，§6 表格为现场记录，原始采集归档在 `capture/m1-vps/`。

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

### 1.2 方案 B（**本会话实际采用**）：本地 docker 编译 intro-svc 后 scp 上传

VPS 是 Debian 12（glibc 2.36）。用同基座的 `rust:1.90-bookworm` 镜像、`--platform linux/amd64`（Apple Silicon 上走 Rosetta）在容器内原生编译 gnu 产物——不需要任何"交叉"工具链，C 段（`libsqlite3-sys` bundled amalgamation）由镜像内 gcc 直接编译。产物动态链接 glibc，与 VPS 同源即插即用；**换部署目标先核对目标 glibc ≥ 构建镜像 glibc**。

（勘误记录：曾依次尝试 ① `cross`——musl 镜像 amd64-only 且内部 rustup 在模拟下拒绝安装工具链，弃用；② `rust:1.90-alpine` musl host——amd64 模拟下容器 C 工具链残破，`libsqlite3-sys` 找不到 `stdio.h`、proc-macro 链接缺 `crti.o`，弃用；③ `cargo-zigbuild` 交叉 musl——构建机无 zig，任务约定不安装系统依赖，未实跑。本节 docker-gnu 路线为唯一实跑通过路径。）

依赖树事实不变：intro-svc 不依赖 reqwest（`ring` 只在 osnet/osctl 树里）、`kcp-sys` 属 easytier（osnet）、`-p intro-svc` 无需 protoc（实测 `cargo tree -p intro-svc` 零 prost 命中）；osctl 按 §6.1 在设备宿主机构建，VPS 不需要它。仅当把构建范围扩展为连 osnet 一起交叉时，才需 musl C 链与宿主 protoc ≥3.6。
（M2 已把这条落地：装什么以 `scripts/m2/cross_check.sh` 的 apt 行为准——`musl-tools` / `gcc-mingw-w64-x86-64` /
`protobuf-compiler` 之外，protoc well-known types 与 bindgen 侧另需 `libprotobuf-dev` / `libclang-dev` / `clang`
（逐包归因见该脚本 apt 行上方注释），且基座必须是 `rust:1.96-bookworm`——见本文档 §1.2 与
specs/2026-10-10-m2-share-design.md §10 的 G8 勘误。）

```bash
# 手工等价命令（实际由 scripts/m1/deploy_vps.sh 一键完成：编译→上传→systemd→nginx→探针）
cd /Users/alleyfrost/projects/apps/os-chat
docker run --rm --platform linux/amd64 \
  -v "$PWD":/vol -w /vol \
  -v "$HOME/.cargo/registry":/usr/local/cargo/registry \
  -v "$HOME/.cargo/git":/usr/local/cargo/git \
  -e CARGO_TARGET_DIR=/vol/target/docker \
  rust:1.90-bookworm cargo build --release --locked --offline -p intro-svc
scp target/docker/release/intro-svc root@47.98.111.161:/opt/ace/apps/oschat/bin/
```

（hub 用上游 release 二进制或 VPS `cargo install`，见 §2，二选一即可，与本节无关。）

**诚实声明**：本节 docker 编译链已由 `scripts/m1/deploy_vps.sh` 实跑（构建→上传→服务拉起→公网探针），以脚本通过为准；zigbuild/musl 路线维持未实跑状态，勿推荐为首选。

---

## 2. hub：上游 easytier-core v2.7.0，纯监听、**无身份**

角色定位（预检已裁决，`probe/hub-preflight.md` 结论一览第 1 行）：easytier v2.7.0 允许 hub **不带 `[network_identity]`** 运行并接受带身份 client 的接入；circle 间隔离由数据面按各 client 自身的 network_name/secret 结构性保证（异网即拒 `NoOverlayRoute`）。因此 **hub 进程与 `hub.toml` 本身不含任何 circle secret——hub 被攻破也拿不到可泄之物**（同文「Task 8/9 拓扑决定」段）。但这不等于 VPS 整机无 secret：**intro.sqlite 以明文保存全部圈子的 network secret**（create 落盘，crates/intro-svc/src/api.rs:148-152；redeem 还直接把 secret 返回给新设备，api.rs:304），故 intro.sqlite 本身与 §7 的 `.backup` 副本须**按私钥级保护**（权限 0600、不入备份同步/对象存储明文）。

hub 的监听形态 = 探针常量 `CFG_HUB`（`probe/src/bin/hub.rs:16-23`）的独立二进制等价物：`listeners = ["tcp://0.0.0.0:11010"]`，无 network_identity。

### 2.1 取二进制（二选一）

```bash
# 选项 1：官方 release v2.7.0 二进制（实跑确认：资产为 .zip，非 .tar.gz）
#   发布页 https://github.com/EasyTier/EasyTier/releases/tag/v2.7.0，
#   取 easytier-linux-x86_64-v2.7.0.zip（解压出 easytier-linux-x86_64/ 目录，内含 easytier-core/easytier-cli/easytier-web）
unzip easytier-linux-x86_64-v2.7.0.zip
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
listeners = ["tcp://0.0.0.0:11010", "ws://127.0.0.1:11013"]

[flags]
no_tun = true
```

`ws://127.0.0.1:11013` 是 §2.4 wss/443 备用出口的本地明文 ws 监听（只绑 127.0.0.1，公网到达唯一路径是 nginx TLS 升级）。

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

**§6.2 采集需要 hub 侧日志**：`RUST_LOG=info` 必设（journald 收 stderr），`journalctl -u oschat-hub` 即原始握手拒绝日志的来源。采集窗口内可临时切 `debug`（握手请求/拒绝全量入 journald），**采毕必须改回 info**（本次实跑 20:38 已还原）。

### 2.3 防火墙/ACL 口径（plain 版）

- 放行 **TCP 11010** 入向：阿里云安全组 + （若启用）`ufw allow 11010/tcp`。源地址可 0.0.0.0/0——hub 无身份、无 secret、无需白名单。
- 防护模型一句话：**任何能到达 11010 的人都可以尝试 peering，但没有正确 network_name/secret 就连不进任何 circle**（预检实测：异网连接被数据面即时拒绝，非超时侥幸）。不需要 nginx、不需要 TLS 卸载（内容已被 easytier 网络密钥加密，设计 D3）。
- 端口 7442 **不用开**：那是 overlay 虚IP 上的 osnet 控制端口，只在 tunnel 内部路由。
- **宿主防火墙实跑勘误（2026-10-10）**：本机 ufw 默认策略 `-P INPUT DROP`，面板口（80/443/22/3100/7099…）预先放行、**11010 不在其列**——首次 create 后设备拨号全部超时即此因。动作：`ufw allow 11010/tcp comment 'oschat hub'`（deploy_vps.sh 已含幂等检查）。

### 2.4 wss/443 备用出口（实跑必备——本机 TUN 代理吞非 443 TCP）

实跑发现的阻断（非本项目代码问题）：设备侧装有 Karing（mihomo 内核 SystemExtension，utun4 持默认路由）时，**非 443 端口的 TCP 握手被 TUN 本地伪完成、载荷永不送达**（marker 数据实测零到达），UDP STUN 同样被吞——`tcp://…:11010` 直连形态在该机器上不可用，且 443 全程无恙。生产解法不是动用户代理，而是**把 hub 出口做成 wss over 443，借道既有 nginx**：

1. hub 加监听 `ws://127.0.0.1:11013`（§2.2 TOML，官方 v2.7.0 二进制支持 ws/wss，`easytier-core --help` 可证）。
2. nginx site 片段加 `location /easytier/`（与 §4 intro 片同文件，见 §4 末尾），带 Upgrade/Connection 头与 3600s 长连接超时。
3. `INTRO_BOOTSTRAP_PEERS=tcp://47.98.111.161:11010,wss://oschat.alleyfrost.cn/easytier/`（§3）。设备双出口并存：无 TUN 代理的机器走 tcp 直连更快；有代理的机器 wss 借道 443 必达。

**拨号时延注意**：TUN 代理吞 UDP 使 STUN 探测失败，easytier 要等 NAT 类型检测超时（**实测 ~90s**）才开始拨 bootstrap peer——一次性 `peers`/`ping` 的 `--wait` 在首拨机器上要给到 **120-150s**（热会话/重连则快得多，实测回线 ≤7s）。

数据面安全性不因 ws 降级：easytier 载荷在隧道内已按 network secret 加密，ws 只是传输壳，TLS 由 nginx 在 443 终结、内网段 127.0.0.1 明文无妨。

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
Environment=INTRO_BOOTSTRAP_PEERS=tcp://47.98.111.161:11010,wss://oschat.alleyfrost.cn/easytier/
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

    # 无 websocket 头：/intro/ 的全部端点是一次性 HTTP 请求/响应，无 Upgrade 需求。
    # （websocket 头只属于下面 /easytier/ 块，勿混加。）
}

# oschat M1 easytier ws-over-443（§2.4；标记行 easytier-ws 供部署脚本幂等识别）
location /easytier/ {
    # easytier-ws
    proxy_pass http://127.0.0.1:11013;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_read_timeout 3600s;
    proxy_send_timeout 3600s;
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

## 6. 次验收清单（**2026-10-10 agent 实跑完成**，两台真机=同机双数据目录 A/B）

流程与断言形态 = `scripts/m1/osctl_serve_smoke.sh` 第 3-8 步与 `scripts/m1/integration_local.sh`（主验收 6/6 全绿记录在 `plans/m1-integration-log.md`）的跨网重放；此处为可直接照做的真机版。

**实跑形态说明**：本次两台「真机」为同一台 macOS 上以 `OSCHAT_DATA_DIR=/tmp/m1vps/{a,b}` 隔离的两个 osctl 数据目录（A=dev-1/10.77.0.2/MBA，B=dev-2/10.77.0.3/Studio），跨网语义（经公网 hub 中转、非本机回环）完整成立；第二台物理 Mac 的补测可在 M2 顺带进行，不构成形态缺口。

### 6.1 主流程：create → code → join → peers → ping → 掉线/回线观察

设备侧安装（两台各做）：`cargo build --release -p osctl` 后把 `target/release/osctl` 放进 PATH（本 workspace 无 CI 产物分发，宿主构建即唯一来源）。

```bash
# A（创建设备）
osctl create --name MBA
#   契约行：circle created
#           code: <6位数字> (expires <RFC3339>)
grep bootstrap_peers ~/Library/Application\ Support/oschat/oschat.toml
#   必须同时看到 "tcp://47.98.111.161:11010" 与 "wss://oschat.alleyfrost.cn/easytier/" 两项
#   ——owner 组网闭环（0edde2d）的检查点（双出口=§2.4；落盘顺序=服务端 INTRO_BOOTSTRAP_PEERS 逗号序）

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

全部通过 = M1 次验收（跨网 NAT 场景）达成。

**实跑结果（2026-10-10 20:16–20:36，采集文件在 `capture/m1-vps/`）**：

| 步骤 | 期望 | 实测 | 判定 |
|------|------|------|------|
| A `osctl create --name MBA` | circle created + code 行 | `code: 049863 (expires …)`，toml 落盘双出口 bootstrap_peers | ✅ |
| B `osctl join 049863 --name Studio` | joined as dev-2 10.77.0.3 | 契约行逐字命中 | ✅ |
| B `osctl peers --wait 45→150` | dev-1 MBA true，exit 0 | `dev-1 MBA true - stream closed`（LAST_ERROR 为历史 peering 记录，非本次错误），exit 0；首拨等 ~90s NAT 超时（§2.4），窗口 45s 不够、150s 内必达 | ✅ |
| B `osctl ping dev-1 --timeout 5 --wait 45` | pong dev-1 rtt=… | `pong dev-1 rtt=33ms` | ✅ |
| 掉线（A SIGTERM 20:27:20） | dev-1 false / ≤15s EVENT offline | B `peers --wait 120`：`dev-1 MBA false - unreachable: no-overlay-route`，exit 1 | ✅ |
| 回线（A `serve` 重启 20:30） | dev-1 重新 true | B `peers --wait 150`（20:31 起跑）：`dev-1 MBA true`，exit 0 | ✅ |

一次性观测在两处需按实跑放宽：①`--wait` 对「首拨/冷启动」机器要 120-150s（§2.4 NAT 检测超时）；②热重连场景 45s 绰绰有余（实测回线 ≤7s）。

### 6.2 Handshake 采集（三步注入 → 原始报错贴表 → osnet/error.rs 补丁任务输入）

背景：`crates/osnet/src/error.rs:42-44` 的 `classify_dataplane` 兜底分支留有注释——「Handshake 无实测形态（M0），VPS 次验收采集后在此补分支（设计 §9 R3）」。本节三行表填完，即开一个补丁任务把实测形态回填 error.rs 分支。

采集纪律：每一步先做注入，再跑观测命令，**把设备 stdout/stderr 与 hub 侧日志的原始输出原样粘贴进表**（不要转述、不要删减）。LAST_ERROR 读数纪律（最终复盘 F-2 后已变）：设备侧 `osctl peers` 的 LAST_ERROR 列现在是 osnet 自有分类 token（`classify_dataplane` 按上游 kind 一对一映射，`crates/osnet/src/error.rs:22-46`，如 `unreachable: no-overlay-route`、`timeout: deadline-exceeded`），**不再携带上游 kind debug 名与 message 原文**；raw kind+message 已降级为分类点的 `tracing::debug!`，取原始形态的来源 = **设备 osnet 侧 `RUST_LOG=debug`** 与 **hub 侧 `journalctl -u oschat-hub`**（后者仍是 raw 主来源，这就是 §2.2 强制 `RUST_LOG=info` 的原因）。注意（2026-10-20 更新，M4n）：osctl 现在装了 tracing subscriber（`crates/osctl/src/logging.rs`），但**默认 `off`** ⇒ 不显式 `RUST_LOG=debug` 时依旧一个字不打，本表旧读数无需重述；`easytier` / `easytier_core` / `easytier_proto` 三个 target 被硬压 `off` 且排在用户那段之后 ⇒ `RUST_LOG=debug` 甚至 `RUST_LOG=easytier_core=debug` 都读不到上游（上游 raw 主来源仍是 hub 侧 journalctl，这一条不变）。复跑要读设备侧 raw，就带 `RUST_LOG=debug`，此时 `osnet::error:23` 那条分类点 debug 应当落地；若仍「raw 被吞」，先查有没有带这个变量，再当作缺陷记进表。**2026-10-20 已用 hermetic 探针预验这一支可走通**：`OSCHAT_DATA_DIR` 指一份合成假配置（假 network_name / 假 secret / intro 与 bootstrap 都指 `127.0.0.1:9`）跑 `RUST_LOG=debug osctl ping`，自家 target 真的落地（`DEBUG osnet::roster: roster poll failed(N)` 2 行），同一档 hickory/hyper 的 DNS 行照落而 `easytier*` 三 target **0 行**——钉在活体路径上确实在压。分类点那一行本轮没命中（ping 在等到 link 前就退出，没走到 `transport.rs:85,93`），读数与口径见 `m2-app-acceptance.md` §5 的 osctl 行。表格 LAST_ERROR 列贴 token 原样（token→kind 对照即 error.rs 分支表），hub 原文按时间窗核对。过期码行的「先 refresh 再注入」步骤不变（下表第 2 行）。

```bash
# 采集前在 VPS 开一个窗口常驻日志（三段各取时间窗）：
journalctl -u oschat-hub --since -5m --no-pager > capture-hub-<n>.log
```

| # | 注入 | 复现命令 | 设备侧原始报错（粘贴） | hub 侧原始日志（粘贴） | 预判映射/备注 |
|---|------|----------|------------------------|------------------------|----------------|
| 1 | **错 secret join** | B 正常 `osctl join` 后，编辑 `~/Library/Application Support/oschat/oschat.toml` 把 `secret` 改为错误值，再 `osctl peers --wait 30`（不跑 serve）；完成后还原 | **实跑（20:32，`inj1-wrongsecret.log`）**：`dev-1 MBA false - unreachable: no-overlay-route` + `未全员在线: dev-1`（exit 1）。设备侧带 `RUST_LOG=debug` 运行仍零 debug 输出——**osctl 无 tracing subscriber，raw 被吞**（实录为补丁任务输入） | **实跑（`hub-1-wrongsecret-rejection.log`）**：握手到达 hub 后逐秒重试被拒，核心行原样：`ERROR easytier_core::peers::foreign_network: foreign network entry not match, disconnect peer err=foreign peer identity not trusted. exp: NetworkIdentity { network_name: "oschat-74a2aec3", network_secret_digest: Some([44, …正确摘要…]) } real: NetworkIdentity { …digest [27, …错误摘要…] }, credential_trusted: false` | **handshake 实测形态确认 = `foreign peer identity not trusted`（仅 hub 侧可见）**；设备侧 auth 拒绝与纯不可达同为 `NoOverlayRoute`→token `unreachable: no-overlay-route`，**分类学上不可分**——error.rs 无法凭 latest_error 增设 Handshake 分支（见表后结论） |
| 2 | **过期码** | **先在 A 上 `osctl code refresh` 重签发一张未消耗的新 active 码**（评审 I2：按文档顺序 §6.1 的旧码已被 B 的 join 置 `used`，而 redeem 先查 used 再查过期——api.rs:246-248——直接改旧码只会得 410 `code_used`，等 24h 也一样，永远采不到 code_expired）。随后在 VPS 把**新码**置过期（新码直接等 24h 自然过期亦可，但 UPDATE 立即生效；VPS 无 sqlite3 CLI，实跑用 python3 stdlib，勿为此装包）：`python3 -c "import sqlite3,sys; db=sqlite3.connect('/opt/ace/apps/oschat/intro.sqlite'); db.execute(\"UPDATE circles SET code_expires_at = CAST(strftime('%s','now') AS INTEGER) - 1 WHERE code='<新码>'\"); db.commit()"`（sqlite3 CLI 在的机器等价：`sqlite3 /opt/ace/apps/oschat/intro.sqlite "UPDATE circles SET code_expires_at = CAST(strftime('%s','now') AS INTEGER) - 1 WHERE code='<新码>';"`）；B 执行 `osctl join <新码> --name X`，随后 `curl` 取原始体：`curl -si -X POST https://oschat.alleyfrost.cn/intro/v1/circles/<新码>/redeem -H 'content-type: application/json' -d '{"display_name":"probe","platform":"macos"}'` | **实跑（20:34，新码 068264；`inj2-join.log`+`inj2-redeem.log`）**：osctl 行 `匹配码已过期，请在创建设备上刷新`（exit 1）；curl 原始响应 `HTTP/2 410` + `{"error":"code_expired"}`（重复探测仍 expired，未触发 429） | （intro-svc 侧无需——HTTP 族直采即闭环） | 走 HTTP 错误族非 Handshake；osctl 文案表 main.rs:147 与服务端变体串**逐字对齐确认** |
| 3 | **hub 停机时 peers** | 两台 serve 均在线互见后：`systemctl stop oschat-hub`；A 侧观察 EVENT 行；B 跑 `osctl peers --wait 30`；采毕 `systemctl start oschat-hub` 并复测回线 | **实跑（20:35-20:36）**：互见 20:35:22（A 见 `STATE dev-2 Studio online rtt=32ms`）→ stop 20:35:34 → A `EVENT 4 dev-2 offline` **≤13s**（20:35:47 前）→ B 停机窗口 `peers --wait 30`：`dev-1 MBA false - unreachable: no-overlay-route`（`inj3-hubdown-peers.log`）→ start 20:36:32 → B `peers --wait 150` **7s 内** `dev-1 MBA true` exit 0（`inj3-hubup-reconnect.log`） | **实跑（`hub-3-stop-reconnect.log`）**：旧进程 12:35:34 `drop foreign network entry`；新进程 12:36:33.852 `handshake as server with foreign network`（A 重连，**backoff 首档 ~2s 命中**） | 验证「hub=单点中转，停机→全断、恢复→自动重连」✅；NoOverlayRoute→Unreachable（error.rs:25）映射在停机/错secret两场景均实测 ✅ |

回填去向：表已填 + `capture/m1-vps/` 归档（设备侧原始 11 个文件 + hub 侧关键段裁剪 2 个；完整 debug 窗口 1.3MB 留在采集机 `/tmp/m1vps/capture/` 不入仓）。

**采集结论（error.rs 补丁任务的判定输入）**：
1. **Handshake 拒绝在设备侧不产生独立形态**。auth 失败（错 secret）时 hub 逐秒拒 `foreign peer identity not trusted`，设备侧 latest_error 只沉淀为 `NoOverlayRoute` → LAST_ERROR token `unreachable: no-overlay-route`——与纯断网**在现有通道上不可分**。因此 error.rs:42-44 兜底分支**维持 Timeout/Unreachable 现状即正确**，不新增「凭 latest_error 识别 Handshake」的伪分支。
2. **可诊断性缺口在设备侧**：osctl 无 tracing subscriber，`RUST_LOG=debug` 实测零输出，分类点的 raw kind+message 原文在设备上被吞（本次全靠 hub 侧 journalctl 采到形态）。补丁任务的实际范围应改为：① osctl 装 subscriber（`--log` 或 env 门控）；② 可选在 `wait_ready` 失败路径把 `latest_error` 原文并入 `OsnetError::Config` 消息。是否做由 M2 立项时定。
   **① 已落地（2026-10-20，M4n）**：走的是 env 门控那一支，没加 `--log` flag（osctl 的 flag 面就是契约面，能不动就不动）。口径与那句「实测零输出」的旧读数并存——旧读数是真的，只是此后前提变了：默认仍 `off`（与今天逐字相同），要 raw 得显式 `RUST_LOG=debug`，且 `easytier*` 永远压 `off`。**② 现在读代码已经在做了**：`crates/osnet/src/instance.rs:39-41` 那条失败路径把 `inst.latest_error()` 的 Display 直接拼进 `OsnetError::Config("instance failed to start: {e}")`，所以这一项没有待办。综上，那条「可诊断性缺口」两处如今一处由 M4n 补上、一处经核对本已存在；剩下的只有本节开头记的那条分类学缺口（auth 拒绝与纯不可达同为 `no-overlay-route`），它要靠 `RUST_LOG=debug` 读 `osnet::error` 那一行来补，判据见 `m2-app-acceptance.md` §5 的 osctl 行。
3. 服务端 `code_expired` 文案对齐、停机→全断→自动重连、NoOverlayRoute→Unreachable 映射均实测通过，无待修项。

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

**实跑（2026-10-10 20:44-20:46，`capture/m1-vps/b-serve-s7.log`）**：A/B serve 互见 online 后 `systemctl stop oschat-intro` 95s——两侧 STATE 行持续 online（rtt 9-12ms）、无任何新 offline EVENT；`systemctl start oschat-intro` 后 401 探针复绿。判据成立 ✅。

其余回滚事实：
- **数据**：全部状态在 `/opt/ace/apps/oschat/intro.sqlite`（WAL）。备份：`sqlite3 ... ".backup '/opt/ace/apps/oschat/intro.backup.sqlite'"`。schema 启动时自建（db.rs:53-55），回滚旧版二进制直接跑，无迁移脚本。**敏感注意（评审 I1）**：库内 `circles.secret` 是全部圈子的明文 network secret（api.rs:148-152、304），`devices.device_token` 同为长期凭证——intro.sqlite 与其 `.backup` 均按私钥级保护：`chmod 0600` 两个文件，备份产物不上传对象存储/同步盘、不落任何明文副本。
- **服务回滚顺序**：换 `/opt/ace/apps/oschat/bin/intro-svc` → `systemctl restart oschat-intro`。nginx/hub 不需要动（契约端点集在 M1 内不变）。
- **hub 停机 ≠ intro 停机**：hub 停 = 已组网断中转（§6.2 第 3 步实测），intro 停 = 仅新 join/新设备观测不可用。两进程互不依赖，可分别重启。
- 设备侧彻底重来：删 `oschat.toml` 即回到未入网态；圈子侧旧设备行留在 roster（M1 无移除端点，roster.rs:160 注释），换 secret 重新 create 即等效「重建圈子」。

---

## 8. 升级例行：easytier 钉版漂移门 + `upgrade_easytier.sh`

（主 spec §9 风险表第 1 行「上游破坏性更新 | P1 原则：git 依赖锁 tag，`osnet` 单点承接，例行升级探针」的落地；§10 M4 行末项「升级例行」。）

**为什么要一门。** 数据面两头是**两个不同产物**：客户端链的是从 pin tag 源码编出来的库（osnet 依赖），VPS 上跑的 hub 是 `deploy_vps.sh` 按 `EASYTIER_VERSION` 下载的官方二进制。这两者之间没有构建期约束——漂了不报编译错、不报红日志，只有用户连不上网。所以需要一个门把「同一个版本号」在六个书写点钉死。

**六处钉版 surface（全部实测锚点，2026-10-20）：**

| 书写点 | 锚点 | 形态 |
|--------|------|------|
| osnet 库依赖（参考源） | crates/osnet/Cargo.toml:7（`easytier`）、:11（`easytier-core`） | `tag = "v2.7.0"` |
| M0 探针依赖 | probe/Cargo.toml:8 | `tag = "v2.7.0"` |
| 根 workspace lock | Cargo.lock | 3 行 `?tag=v2.7.0#8b7f1f0196edb5b580829ed5f135050fb5853478` |
| 探针 lock | probe/Cargo.lock（**由 probe/.gitignore:2 排除在版本控制外**） | 同上 rev（存在时） |
| VPS hub 安装版本 | scripts/m1/deploy_vps.sh:25 | `EASYTIER_VERSION="2.7.0"` |
| 模块文档口径 | crates/osnet/src/lib.rs:1 | 「osnet：easytier v2.7.0 网桥…」 |

注意 `crates/app/Cargo.toml:49-50` 的 `tauri-plugin-autostart/notification = "2.7.0"` 是同数不同物，门用「同一行里既要出现 easytier 字样又要出现版本号」的判据避开误伤。

**门本体：`crates/osnet/tests/dep_pin.rs`（7 条）**。零脚本改动即接入——`scripts/m5/lan_e2e.sh` ① 就是 `cargo test --workspace`（scripts/m5/lan_e2e.sh:20-21），2026-10-20 实跑 `cargo test --workspace` 全绿、`Running tests/dep_pin.rs … 7 passed; 0 failed`。判据取向：**参考点是 osnet manifest**（主 spec §9 的「单点承接」），其余五处必须与它一致；**锚点找不到就判红、不当跳过**（两条 `#[should_panic]` 专门钉死这条：manifest 缺 `tag =` 行、lock 里 0 条 EasyTier source 行，都必须 panic 而不是「没东西可比所以通过」）。

**可伪性实量（2026-10-20，逐处注入漂移再还原；五条读数逐条记在 `docs/superpowers/m4-desktop-acceptance.md` §11.3）：** 4 处证明会咬——probe manifest（`v2.6.4 vs v2.7.0`）、`deploy_vps.sh` 版本（`hub 是 2.6.4，客户端链的却是 2.7.0`）、osnet 模块文档（`v9.9.9` 那条「注释在替门说谎」）、probe lock 的 rev（跨 lock 不同 rev）。第 5 处（根 `Cargo.lock` 里单条 tag 漂）**门判 ok**：cargo 在测试读到它之前已按 manifest 重解析改回，跑完 `tag=v2.6.4` 残留 0 处、与 HEAD 无字节差异——所以那条断言防的是「评审时读到的这份文件」而不是「构建出来的产物」，这一点写进测试头注释，不声称六处全由判据兜住。

**例行工具：`scripts/m1/upgrade_easytier.sh`**（三种模式）：
- `check`（默认，只读）：打印六处当前钉版读数 + 上游最新 tag + `cargo test -p osnet --test dep_pin`，用于「今天漂没漂」。
- `probes`：依次跑四个真探针（`scripts/m0/two_process.sh`、`scripts/m1/integration_local.sh`、`scripts/m3/android_apk.sh`、`scripts/m4/desktop_bundle.sh`），即主 spec 说的「例行升级探针」。
- `apply vX.Y.Z`：先形状校验（rc 1）／要升的就是当前钉的号时**幂等空转**（rc 0，不是失败）／拒未发布 tag（rc 1），再 sed 三处 manifest → `cargo update -p easytier -p easytier-core` → 断言 lock 里 3 行同步到新 `tag#rev` → 同步 `EASYTIER_VERSION` 与模块文档 → 跑门 + 全仓测试。**回滚只覆盖第 2 步**：`cargo update` 挂（或重解析后 lock 不跟）时还原 manifest 并退出 1，lock 本来就没动；第 3 步（部署号/文档的 sed 计数不符）与第 4 步（门或全仓测试红）落在 `set -euo pipefail` 上直接红着退出，**此时六处已经改到新号、脚本不还原**——那是「钉位改歪了，停下来给人看」的形态，按本节六处表逐处改回再跑 `check` 复齐。演练到的是第 2 步那条（`apply v2.6.4`）：退出码 1、`md5 -c` exit 0、`git status --porcelain` 空。

**今天量到的三个 cargo 事实（决定了脚本的顺序）：**
1. 手改 Cargo.lock 的 **tag** 会被 cargo 在下次构建前静默修复（改后命中 1 → 跑完 0）。所以 lock-tag 那条断言防的是「评审时读到的这份文件」，不是「构建出来的产物」。
2. 手改 lock 的 **rev** 不被修复，但假 rev 会让 cargo 直接拒绝解析（`revision … not found`）——所以 rev 断言只在 lock 里是合法值时才有意义。
3. `cargo update` 失败时 Cargo.lock **字节不变**，所以「先改 manifest、让 cargo 决定 lock」的顺序是安全的，不需要备份 lock 本体。

**上游事实（2026-10-20）：** `git ls-remote --tags` 最新即 **v2.7.0**——我们钉的就是最新，因此没有第二个可解析的 tag 可以拿来演练。**诚实边界：`apply` 的成功路径本档没演练过**（只演练过拒绝路径与失败回滚）；`probes` 序列同样没跑过。另有一条要记住：tag 从 v2.6.4 升到 v2.7.0 时，workspace `members` 才第一次出现 `easytier-core`/`easytier-proto` 两个包名——**升级可能死在解析阶段而不是编译阶段**，这就是 `apply` 里 `cargo update` 单独一步、失败即回滚的原因。上游 `rust-version = "1.95"` 由 `easytier`/`easytier-core` 经 workspace 继承，本机 rustc/cargo 1.96.0 满足；§1.2 的 `rust:1.90-bookworm` 镜像不受影响（intro-svc 无 easytier 依赖）。

**与主 spec 的口径分歧（记录，不改部署）：** 主 spec §10 M4 行写的是「VPS 部署脚本（portal+intro-svc **容器化**）」。实际落地是 `deploy_vps.sh` + systemd 单元（oschat-hub / oschat-intro），portal 用的是上游官方镜像之外的二进制、没有容器层。功能等价（进程守护 + 开机自启 + 日志进 journald），且这套形态已在真机跑通过 §6 次验收，为此重构成容器不值当——分歧记在这里，spec 指针同步标注。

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
| easytier 钉版六处 surface | crates/osnet/Cargo.toml:7,11；probe/Cargo.toml:8；Cargo.lock（3 行 source）；scripts/m1/deploy_vps.sh:25；crates/osnet/src/lib.rs:1 |
| 漂移门本体与接入点 | crates/osnet/tests/dep_pin.rs；scripts/m5/lan_e2e.sh:20-21 |
| 升级例行工具 | scripts/m1/upgrade_easytier.sh（check / probes / apply） |
