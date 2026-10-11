# M2 分享闭环 · 验收证据索引

**口径**：`scripts/m2/integration_local.sh` 是 G1–G7 的**门**（本地回环 + 本地 hub，可复现、CI 可跑）；
1GB 档与 VPS 公网复跑是**证**（真实 NAT 路径、容量上限）。红的是门，绿了才算交付；证只登记读数，
不把阈值搬到公网场景上重试——公网首拨含 ~90s NAT 成本（`m1-deploy-vps.md` §6.1 实跑），
把它当成 G5 的 ≤5s 判据是口径错误，不是失败。

**分工**（master §8）：实现方 = 单元/集成/脚本/构建/本文档采集；用户 = Plan B 的真机 UI 手测清单。

## 1. 门禁 ↔ 载体 ↔ 归档四元对照

| 门 | 判据（spec §10 / Global Constraints 原文数值） | 载体 | 归档文件 |
|---|---|---|---|
| G1 文本互发 | 双向 `RESULT`+`RECV`+`INBOX` 同一 id；文本条目 `inbox --path` 非零退出 + 人话文案 | `scripts/m2/integration_local.sh` | `m2-local-run1.txt`、`m2-local-run2.txt` |
| G2 文件互发 | 脚本档 256MiB 双向 + 64MiB 反向，sha256 两侧一致，blob 落 `blobs/<id>/<name>` | 同上 | 同上 |
| G3 断点续传 | kill 接收端于 tmp≥8MiB 后重启：界后首个 `sending` 的 `sent ≥ tmp前缀−2MiB`（未从 0 重传）、sha256 一致、`RECV` 恰 1 行、tmp 已清 | 同上 | 同上 |
| G4 校验失配整传 | 篡改 tmp 并补齐到恰好 total：界后首个 `sending` 的 `sent < 1MiB`（从 0 整传）、sha256 一致、`RECV` 恰 1 行（半截没入库）、tmp 已删 | 同上 | 同上 |
| G5 上线补达 ≤5s | `dev-3 online` → `OUT … dev-3 delivered` 实测秒数 ≤5（事件驱动；0.2s 轮询粒度） | 同上 | 同上 |
| G6 部分送达（逐设备真相） | `send all` 展开含 dev-2 与 dev-3、排除 dev-1；dev-2 `delivered`、dev-3 `queued` 且离线期间绝无 `dev-3 delivered` | 同上 + `crates/osshare/tests/outbox.rs`（展开与状态互不影响） | 同上 + 单测日志 |
| G7 RSS ≤45MB/实例 | 双向在线 + 一次 256MiB 传输后，`ps -o rss=` ≤46080KB，不重试 | 同上 | 同上 |
| G8 交叉编译门 | `MSVC_EXIT=0 / MUSL_EXIT=0 / GNU_EXIT=0 / G8 PASS` | `scripts/m2/cross_check.sh`（Task 12；口径勘误已回写 spec §10） | `../m2-cross/cross_check-readings.txt` |
| G9 `cargo test --workspace` | 全绿 0 failing | Task 13 Step 3（脚本前置） | `m2-cargo-test.txt` |

**可复现要求**：本地主验收跑两遍（`m2-local-run1.txt` / `m2-local-run2.txt`），两遍都必须以
`INTEGRATION PASS` 结束且 `GATES:` 顺序一致——spec §10 的「门」不允许一次性运气。

## 2. 归档目录与命名

```bash
TODAY=$(date +%F)                                  # 执行当天，不硬编日期
CAP=docs/superpowers/capture/m2-$TODAY
mkdir -p "$CAP"
```

规则：① 文件名 = 门的载体（`m2-local-runN.txt` / `m2-cargo-test.txt` / `1gb-run.txt` / `vps-*.log`）；
② 原始输出原样入文，**不转述、不删减、不改写时间戳**；③ 单文件 >200KB 的 debug 窗口留采集机 `/tmp`，
入仓只留关键段（M1 `capture/m1-vps/` 同法）；④ **绝不把 `oschat.toml` 或任何含 network secret / device_token
的内容写进归档**——匹配码是短期凭证可以照 M1 实录，`oschat.toml` 全文一律不入仓；
⑤ 每条 PASS 行必须带实测读数（秒数/字节数/RSS），只有门名没有读数的归档等于没采。

## 3. 本地主验收（门）

```bash
cargo test --workspace >"$CAP/m2-cargo-test.txt" 2>&1; echo "EXIT=$?"        # G9
scripts/m2/integration_local.sh >"$CAP/m2-local-run1.txt" 2>&1; echo "EXIT=$?"
scripts/m2/integration_local.sh >"$CAP/m2-local-run2.txt" 2>&1; echo "EXIT=$?"
grep -hE '^GATE |^GATES:|^INTEGRATION ' "$CAP"/m2-local-run*.txt
```

期望：三个 `EXIT=0`；每个 run 文件七行 `GATE …` + `GATES: G1 G2 G7 G3 G4 G6 G5` + `INTEGRATION PASS`。
不许把命令输出接 `| tail`（pipe 吞退出码，M1 实测踩过）。

## 4. 1GB 手动档（证：容量上限，不进脚本理由是耗时）

同机双数据目录 + 本地 hub，与脚本同拓扑但手工驱动（脚本 `trap` 会带走自己的进程，不能复用）：

```bash
G=1024; M=/tmp/m2-1gb; rm -rf "$M"; mkdir -p "$M/a" "$M/b"
ROOT=$PWD; BIN=$ROOT/target/release; PBIN=$ROOT/probe/target/release
lsof -nP -iTCP:11010 -sTCP:LISTEN || lsof -nP -iTCP:17540 -sTCP:LISTEN   # 有输出=端口被占，先腾出来
df -kP . | awk 'NR==2{print $4}'                                          # 需 ≥5GiB（1GB 源 + 1GB blob + 余量）
dd if=/dev/urandom of="$M/1gb.bin" bs=1048576 count=$G >/dev/null         # 约 10–30s
"$PBIN/hub" --role hub >"$M/hub.log" 2>&1 & HUB=$!
INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:11010 INTRO_URL=http://127.0.0.1:17540 \
  "$BIN/intro-svc" --bind 127.0.0.1:17540 --db "$M/intro.sqlite" >"$M/intro.log" 2>&1 & SVC=$!
env OSCHAT_DATA_DIR="$M/a" OSCHAT_INTRO_URL=http://127.0.0.1:17540 "$BIN/osctl" create --name MBA-1GB
CODE=<上一行输出的 6 位码>
env OSCHAT_DATA_DIR="$M/b" OSCHAT_INTRO_URL=http://127.0.0.1:17540 "$BIN/osctl" join "$CODE" --name Studio-1GB
env OSCHAT_DATA_DIR="$M/a" "$BIN/osctl" serve --share >"$M/serve_a.log" 2>&1 & A=$!
env OSCHAT_DATA_DIR="$M/b" "$BIN/osctl" serve --share >"$M/serve_b.log" 2>&1 & B=$!
# 1GB 档**不注入快参数**——用的是生产默认（写 10s / idle 30s），这正是它作为「证」的价值
env OSCHAT_DATA_DIR="$M/a" "$BIN/osctl" send dev-2 --path "$M/1gb.bin" --wait 1200 >"$M/send.log" 2>&1; echo "EXIT=$?"
env OSCHAT_DATA_DIR="$M/b" "$BIN/osctl" inbox --peer dev-1
env OSCHAT_DATA_DIR="$M/b" "$BIN/osctl" inbox --path <send.log 里 QUEUED 的 id>
# sha256 两侧一致 + RSS 采样（spec G7 口径在 1GB 之后同样登记一次，但不二次门禁）
shasum -a 256 "$M/1gb.bin"; shasum -a 256 <BLOB 路径>
ps -o rss= -p "$A"; ps -o rss= -p "$B"
for p in "$A" "$B" "$SVC" "$HUB"; do kill "$p" 2>/dev/null; wait "$p" 2>/dev/null; done
pgrep -lf "$BIN/osctl|$BIN/intro-svc|$PBIN/hub" || echo "无残留"
```

期望：`EXIT=0`；`RESULT … dev-2 delivered 0 - 1073741824`；两个 sha256 逐字相同；两进程 RSS 均 ≤46080KB；
收尾 `pgrep` 空。原始输出（含耗时与 M0 吞吐对照：dialer 实测 184.5MB/s，1GB 应落在 ~6–10s 传输段）
整段贴进 `1gb-run.txt`，表 §7 第 4 行填读数。

## 5. VPS 公网复跑（证：跨 NAT 真实路径）

**前置**：`scripts/m1/deploy_vps.sh` 已把 hub + intro-svc 部署到位且 M1 次验收全绿（`m1-deploy-vps.md` §6）。
本轮只需**新构建含 osshare 的 osctl 二进制**并覆盖设备侧安装：

```bash
cargo build --release -p osctl                 # 本机 Apple Silicon 产物即可（真机就是这台 Mac）
install -m 0755 target/release/osctl /usr/local/bin/osctl
curl -i -s https://oschat.alleyfrost.cn/intro/v1/circles/anyname/roster   # 期望 401 unauthorized（探针，不耗配额）
```

> **实跑订正（2026-10-11）**：① `install … /usr/local/bin/osctl` 未执行——该路径此前根本无 M1 遗留二进制
> （`ls` No such file、`which osctl` 亦空），目录 root:wheel 755 不可写且无免密 sudo（`sudo -n` 需密码）；
> 本轮 VPS 复跑全部以绝对路径 `target/release/osctl` 进行，语义不变。探针实测：`curl` 出 `HTTP/2 401
> {"error":"unauthorized"}`，`oschat-hub`/`oschat-intro` 两 unit `active`。② §4/§5 命令块中
> `send … --path <file>` 为 brief 笔误：`osctl send` 的文件路径是**位置参数**（`Usage: osctl send [OPTIONS]
> <TARGET> [PATH]`；`integration_local.sh` 头部订正⑤同源），实跑 `--path` 形态报 Usage error exit 2
> （原始输出保留在 `1gb-run.txt` 首段），改位置参数后跑通；`inbox --path <id>` 是真实选项，未动。

**形态**：同一台 macOS 上以 `OSCHAT_DATA_DIR` 隔离的两个设备（A=dev-1、B=dev-2），走**公网 hub 中转**、非本机回环——
这正是 M1 §6 已确立的「跨网语义完整成立、第二台物理机补测不构成缺口」形态。osctl 的 intro 地址是编译期默认
`https://oschat.alleyfrost.cn/intro`，**不需要设任何 URL 环境变量**。

```bash
M=/tmp/m2vps; rm -rf "$M"; mkdir -p "$M/a" "$M/b"
env OSCHAT_DATA_DIR="$M/a" osctl create --name MBA-VPS            # → code: <6位>；grep bootstrap_peers 自检双出口
env OSCHAT_DATA_DIR="$M/b" osctl join <6位码> --name Studio-VPS   # → joined as dev-2 10.77.0.3
env OSCHAT_DATA_DIR="$M/a" osctl serve --share >"$M/serve_a.log" 2>&1 & A=$!
env OSCHAT_DATA_DIR="$M/b" osctl serve --share >"$M/serve_b.log" 2>&1 & B=$!
grep -h 'SHARE ready' "$M"/serve_*.log                             # 双侧都必须出现（分享面 bind 确认）
# —— G1 公网文本 ——
env OSCHAT_DATA_DIR="$M/a" osctl send dev-2 --text "g1-over-vps" --wait 150
# —— G2 公网 256MiB ——（首拨含 NAT 冷启动，窗口一律 1200s）
dd if=/dev/urandom of="$M/src.bin" bs=1048576 count=256 >/dev/null
env OSCHAT_DATA_DIR="$M/a" osctl send dev-2 --path "$M/src.bin" --wait 1200
env OSCHAT_DATA_DIR="$M/b" osctl inbox --peer dev-1
env OSCHAT_DATA_DIR="$M/b" osctl inbox --path <QUEUED 的 id>
shasum -a 256 "$M/src.bin"; shasum -a 256 <BLOB 路径>
# —— G5 公网补达：杀掉 B，再排队一条文本，然后重启 B ——
env OSCHAT_DATA_DIR="$M/a" osctl send dev-2 --text "g5-catchup" --wait 0     # 只入队 ⇒ OUT 行落 queued
kill -9 "$B"; wait "$B" 2>/dev/null
sleep 5; env OSCHAT_DATA_DIR="$M/a" osctl send dev-2 --text "g5-catchup-2" --wait 0
env OSCHAT_DATA_DIR="$M/b" osctl serve --share >"$M/serve_b2.log" 2>&1 & B2=$!
grep -E '^(EVENT|OUT) ' "$M/serve_a.log" | tail -20               # 上线事件 + 补达读数
kill "$A" "$B2" 2>/dev/null; wait 2>/dev/null || true
```

**读数口径**（不许含糊）：
- G1/G2 公网：`RESULT … delivered` 与 sha256 一致即成立；同时登记 `queuing→delivered` 的秒数与吞吐（VPS 带宽是真实上限，M1 只量过 RTT）。
- G5 公网：以 `A` 侧 `dev-2 online` 的 **EVENT 行为计时起点**（与本地门同一口径），登记到 `OUT … delivered` 的秒数。
  **≤5s 只由本地脚本判定**；公网读数 >5s 不是门红，但必须附 `OUT`/`EVENT` 原文并给出判读
  （是首拨 NAT/RTT 成本，还是事件链根本没触发——后者的话它是缺陷，得开修复轮）。
- 冷启动事实登记：B 第一次出现在 overlay 上、A 第一次拨通 dev-2 的实际秒数（M1 实测 ~90s 量级）。
- 采集纪律：`ssh` 命令与归档都不出现 `oschat.toml` 内容；匹配码可照 M1 实录；hub 侧日志按时间窗
  `journalctl -u oschat-hub --since -10m --no-pager > "$CAP/vps-hub.log"`（VPS 侧动作沿用 M1 授权，勿装新包）。

## 6. 交叉门 G8

读 `docs/superpowers/capture/m2-cross/cross_check-readings.txt`，四行齐（`MSVC_EXIT=0 / MUSL_EXIT=0 / GNU_EXIT=0 / G8 PASS`）
即登记为绿；任何一行非零 → 本文档 §1 的 G8 行标红并开修复轮（口径勘误只在 Task 12 内做，不许在这里改门）。

## 7. 实跑记录表（2026-10-11 回填，一格一读数；raw 均在 `capture/m2-2026-10-11/`）

| # | 载体 | 期望 | 实跑（日期/读数/判定） | 归档 |
|---|---|---|---|---|
| 1 | `cargo test --workspace` | 全绿 0 failing | 2026-10-11 19:05 新鲜实跑 HEAD `00e4fca`：`EXIT=0`，26 段 `test result: ok`，0 failing，0 warning。判定 ✅ | `m2-cargo-test.txt` |
| 2 | `integration_local.sh` 第一遍 | 七门全绿 + `INTEGRATION PASS` | 2026-10-11 归档 HEAD `00e4fca` 的 Task 13 收尾实跑（controller 裁定：脚本此后零改动，13 分钟/遍的重跑买不到新证据；raw 未转述）。七门 PASS 全带读数：G1 15B/15B；G2 256MB 送达 118s；G7 RSS 35152KB/35232KB；G3 界后 `sent=8716288B ≥ 6356992B` 续传送达 247s；G4 界后 `sent=262144B < 1MiB` 整传送达 123s；G6 dev-2 delivered / dev-3 queued；**G5 2s ≤5s**。`GATES: G1 G2 G7 G3 G4 G6 G5` + `INTEGRATION PASS` + `EXIT=0`；`OUT INFO … 在等退避 ⇒ 沉默预算` 行为合法退避证据。判定 ✅ | `m2-local-run1.txt` |
| 3 | `integration_local.sh` 第二遍 | 同上（可复现） | 同 HEAD 第二遍：七门全 PASS，G7 RSS 34976KB/35472KB；G3 234s；G4 174s；**G5 1s**；`GATES:` 顺序与第一遍一致 + `INTEGRATION PASS` + `EXIT=0`。判定 ✅ | `m2-local-run2.txt` |
| 4 | 1GB 手动档 | delivered + sha256 一致 + RSS ≤46080KB + 无残留 | 2026-10-11 19:10–19:12，生产默认参数（无快参注入）：`SEND_EXIT=0`，`RESULT … dev-2 delivered 0 - 1073741824`，**传输段 87s ≈ 12.4MB/s——读数而非阈值**（M0 基线 dialer 184.5MB/s 同栏对照：本档 ≈1/15，本机当日 IO 压力口径 harness ≈2.1–2.2MB/s；M2 本地门不门速率）；两侧 sha256 逐字相同 `4f76a557…2529`；RSS 34416KB/34704KB ≤46080KB；收尾 `pgrep` 无残留。偏差登记：brief 的 `send --path` 实测 Usage error（路径是位置参数，同脚本头部订正⑤），修正段原始输出两段皆在档。判定 ✅ | `1gb-run.txt` |
| 5 | VPS 公网 G1 | `RESULT … delivered` | 2026-10-11 19:12（公网 hub 中转、编译期默认 intro，零 URL env）：`RESULT 01a12aa9-be10-… dev-2 delivered 0 - 11`，**queuing→delivered 2s**；B 侧 `RECV`+`INBOX` 同一 id。冷首拨本轮实测 serve 起→`dev-2 online` 1s（对照 M1 ~90s，两读数并记，见 coldstart 补记）。判定 ✅ | `vps-g1.log` |
| 6 | VPS 公网 G2 | delivered + sha256 一致 | 2026-10-11 19:12–19:15，`--wait 1200`：`RESULT … delivered 0 - 268435456`，**163s ≈ 1.6MB/s**（VPS 中转带宽=真实上限，读数非阈值，对照 M0 184.5MB/s）；两侧 sha256 逐字相同 `05d9801f…5a61`；`INBOX … 268435456 … src.bin`。判定 ✅ | `vps-g2.log` |
| 7 | VPS 公网 G5 | 补达发生且事件链可判读 | 2026-10-11 19:14–19:20：id3/id4 于 B 死亡窗口 `queued 1 write-timeout`（离线期间 0 条 delivered），B 重启 3s 后回归——落在 A 的 15s 离线判定窗内，故**无第二次 online EVENT 产生**（全档仅 `EVENT 1 dev-2 online`），补达由 outbox 退避阶梯（attempts=1，30s 档）完成：两条 `delivered 1`，B2 侧 `RECV 1`/`RECV 2` 逐条对应。online→delivered 秒数：本场景事件起点不存在，界定为入队 19:15:08→19:18:2x 前已达，≤约 3 分钟含 write-timeout 探测。**判读：路径行为（检测窗未触发⇒退避兜底），非事件链缺陷**；≤5s 事件驱动证明归本地门（#2/#3 行 1s/2s）。判定 ✅（读数登记，不判红） | `vps-g5.log` + `vps-hub.log` |
| 8 | G8 交叉门 | 四行齐 | Task 12 已实跑归档：`DOCKER_EXIT=0 MUSL_EXIT=0 GNU_EXIT=0 MSVC_EXIT=0` 四行齐 + `G8 PASS: ① msvc(宿主) ② linux-musl ③ windows-gnu`。判定 ✅ | `../m2-cross/cross_check-readings.txt` |
| 9 | 收尾 `pgrep` | 零残留（本地与公网各一次） | 本地：`1gb-run.txt` 尾 `无残留`（含首段错误命令段亦自证清理）；门档尾 `CLEANUP OK: 无残留进程`；公网：`vps-g5.log` 尾 `pgrep … 无残留`，采集机 `ps` 复核 osctl/hub/intro-svc 全清。判定 ✅ | 各 run 文件尾部 |

> 表下注：#2/#3 为 Task 13 close-out 于 HEAD `00e4fca` 的两遍 raw log 原样入仓（controller 裁定，见报告）；
> #4–#7 中所有秒数/吞吐均为**读数**，M2 无公网吞吐阈值，判据仅 §1 所列各项。
