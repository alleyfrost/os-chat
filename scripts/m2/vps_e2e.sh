#!/usr/bin/env bash
# ============================================================
# M2 §5 的现网复跑采集器：一台 macOS 上两个 OSCHAT_DATA_DIR 隔离实例，
# 走**真实公网 hub**（VPS easytier-core 中转 + intro-svc），不是 localhost 回环。
#
#   A = dev-1（create，圈主）    B = dev-2（join）
#
# 为什么要有这个脚本：`scripts/m1/integration_local.sh` 与 `scripts/m2/integration_local.sh`
# 全是 localhost 拓扑（`INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:11010`、hub 用探针 bin、
# intro 用临时 SQLite），它们证明不了出厂那条路——出厂走的是编译期默认的
# `DEFAULT_INTRO_URL`（crates/osshare/src/onboard.rs:28）与盘上双出口（tcp/11010 + wss/443）。
#
# 这不是门，是**采集器**：需要 ssh 到 VPS、需要公网，不进任何 CI 与脚本链；
# 判据只有「契约行形状 + 断言不红」，数值一律当**读数**打，不当阈值判红
# （口径同 m2-share-acceptance.md §5：≤5s 只由本地脚本判定，公网读数 >5s 不是门红）。
#
# 采集纪律（违反会被 crates/osnet/tests/archive_hygiene.rs 判红）：
#   - 匹配码是活的凭证：只进 0700 的 raw 目录，绝不进 run.log，绝不归档；
#   - `oschat.toml` 绝不 cat，只按单键 grep 计数；
#   - serve/send/join 日志是契约行，可以归档。
#
# 一侧 RTT 恒为 `rtt=-` 不是坏：osnet 的 tick 心跳由字典序小者单侧发起
# （crates/osnet/src/control.rs:324 `is_pinger`），所以只有 A=dev-1 的 STATE 快照带数值；
# 非 pinger 侧要 RTT 得走 API ping（control.rs:875，app 面就是这么拿的）。
#
# 跑法：bash scripts/m2/vps_e2e.sh    （先 cargo build --release -p osctl）
# 产物：/tmp/m2-vps-e2e/run.log（掩码读数）+ 同名各步日志；raw/ 0700 不归档。
# ============================================================
set -euo pipefail

REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
OSCTL="$REPO/target/release/osctl"
W=/tmp/m2-vps-e2e
LOG="$W/run.log"
RAW="$W/raw"
VPS_HOST=47.98.111.161
INTRO_URL=https://oschat.alleyfrost.cn/intro

say() { echo "[$(date -u '+%H:%M:%S')Z] $*"; }
epoch() { date -u +%s; }
fail() {
  echo "VPS E2E FAIL: $*"
  for f in join.out serve_a.log serve_b.log serve_b2.log g1a.log g1b.log g2.log g5a.log; do
    if [ -s "$W/$f" ]; then
      echo "----- $f (tail 15) -----"
      tail -15 "$W/$f" || true
    fi
  done
  exit 1
}
wait_grep() { # wait_grep <max秒> <文件> <ERE> <描述>
  local max=$1 f=$2 pat=$3 desc=$4 end=$(( $(epoch) + $1 )) n
  while [ "$(epoch)" -lt "$end" ]; do
    n=0
    if [ -f "$f" ]; then n=$(grep -cE -- "$pat" "$f" || true); fi
    [ "${n:-0}" -gt 0 ] && return 0
    sleep 0.5
  done
  fail "$desc —— ${max}s 内未找到 [$pat]（$f）"
}
# 只吃带数字的 rtt= 段；排序后取分位。样本 0 条时打「无采样」而不是编一个 0。
# 末尾 `|| true`：非 pinger 侧整个日志一条数值 RTT 都没有，grep 的 1 会被 pipefail 放大成
# 函数非零退出（同族坑：管道里 `head -1` 掐断 grep 会得到 141）。
rtt_stats() { # rtt_stats <文件> [起行] [止行（0 或省略=到文件尾）]
  local f=$1 s=${2:-1} e=${3:-0}
  awk -v a="$s" -v b="$e" 'NR>=a && (b==0||NR<=b)' "$f" \
    | grep -oE 'rtt=[0-9]+ms' | sed 's/rtt=//;s/ms//' | sort -n \
    | awk '{t[NR]=$1} END{
        if (NR == 0) { print "无采样"; exit }
        i50 = int((NR + 1) / 2); i90 = int(NR * 0.9) + 1; if (i90 > NR) i90 = NR;
        printf "样本=%d min=%s p50=%s p90=%s max=%s", NR, t[1], t[i50], t[i90], t[NR]}' || true
}
# 取匹配行号的首/末条：`| head -1` 会让上游 grep 收到 SIGPIPE，pipefail 下变成 141 的假红，
# 所以逐条兜 `|| true`，再由调用方判空（空 = 该步没做，读数打「未取到」而不是中断整轮）。
first_line_no() { grep -n "$1" "$2" 2>/dev/null | head -1 | cut -d: -f1 || true; }
last_line_no() { grep -n "$1" "$2" 2>/dev/null | tail -1 | cut -d: -f1 || true; }

rm -rf "$W"
mkdir -p "$W/a" "$W/b" "$RAW"
chmod 700 "$RAW"
A=""; B=""; B2=""
reap() { [ -n "$1" ] || return 0; kill "$1" 2>/dev/null || true; wait "$1" 2>/dev/null || true; }
cleanup() { for p in "$B2" "$B" "$A"; do reap "$p"; done; }
trap cleanup EXIT

exec >>"$LOG" 2>&1
[ -x "$OSCTL" ] || fail "没有 $OSCTL，先 cargo build --release -p osctl"

say "=== 0) 前置：二进制、服务侧版本、intro 探针"
say "osctl --version: $("$OSCTL" --version)"
say "HEAD: $(git -C "$REPO" rev-parse --short HEAD)"
VPS=$(ssh -o BatchMode=yes -o ConnectTimeout=8 "root@$VPS_HOST" \
  'printf "%s %s " "$(systemctl is-active oschat-hub)" "$(systemctl is-active oschat-intro)"; \
   /usr/local/bin/easytier-core --version 2>/dev/null | head -1' || echo "ssh 探针失败")
say "VPS: $VPS"
echo "$VPS" | grep -q 'active active' || fail "VPS 两个服务没都在 active"
CODE401=$(curl -s -o /dev/null -w '%{http_code}' -m 15 "$INTRO_URL/v1/circles/anyname/roster" || echo "curl 失败")
say "intro 401 探针：HTTP $CODE401（期望 401，未授权且不耗配额）"
[ "$CODE401" = "401" ] || fail "intro 探针不是 401（=$CODE401）"

say "=== 1) 入网：create(owner dev-1) → join(dev-2)"
env OSCHAT_DATA_DIR="$W/a" "$OSCTL" create --name MBA-VPS >"$RAW/create.out" 2>&1 \
  || fail "create 非零退出（stderr 与 stdout 同在 raw/create.out，0700 目录，不归档）"
chmod 600 "$RAW/create.out"   # 里面躺着未掩码的匹配码：目录 0700 之外文件模式也要收紧
grep -qE '^circle created' "$RAW/create.out" || fail "create 契约行缺失（见 raw/create.out）"
CODE=$(awk '/code:/{print $2}' "$RAW/create.out" || true)
[ -n "$CODE" ] || fail "未取得匹配码"
EXP=$(awk '/code:/{print $3" "$4}' "$RAW/create.out" || true)
CIRCLE=$(grep -m1 -E '^network_name' "$W/a/oschat.toml" || true)
say "create OK：$CIRCLE（只取 network_name 这一键）、code: <6位>（已掩码，$EXP）"
# 双出口自检：只数形状，不 cat 配置内容（M1 §6：tcp/11010 + wss/443，443 是给 TUN 代理留的活路）
TCPN=$(grep -c 'tcp://' "$W/a/oschat.toml" || true)
WSSN=$(grep -c 'wss://' "$W/a/oschat.toml" || true)
say "bootstrap_peers 自检：tcp 出口行=$TCPN、wss 出口行=$WSSN（期望各 ≥1）"
[ "$TCPN" -ge 1 ] || fail "盘上配置里没有 tcp 出口"
[ "$WSSN" -ge 1 ] || fail "盘上配置里没有 wss/443 出口"

env OSCHAT_DATA_DIR="$W/b" "$OSCTL" join "$CODE" --name Studio-VPS >"$W/join.out" 2>&1 \
  || fail "join 非零退出：$(cat "$W/join.out")"
grep -qE '^joined as dev-2 10\.77\.' "$W/join.out" || fail "join 契约行不符：$(cat "$W/join.out")"
say "join OK: $(cat "$W/join.out")"

say "=== 2) 双 serve --share + 冷启动首拨读数（生产默认心跳，不注入 OSNET_HB_TICK_MS）"
T_SERVE=$(epoch)
env OSCHAT_DATA_DIR="$W/a" "$OSCTL" serve --share >"$W/serve_a.log" 2>&1 & A=$!
env OSCHAT_DATA_DIR="$W/b" "$OSCTL" serve --share >"$W/serve_b.log" 2>&1 & B=$!
wait_grep 60 "$W/serve_a.log" 'SHARE ready port=7443' "A 分享面未就绪"
wait_grep 60 "$W/serve_b.log" 'SHARE ready port=7443' "B 分享面未就绪"
say "双侧 SHARE ready，耗时 $(( $(epoch) - T_SERVE ))s"
wait_grep 300 "$W/serve_a.log" '^EVENT [0-9]+ dev-2 online$' "A 侧 300s 内未见 dev-2 online（公网首拨含 NAT 成本）"
TA=$(( $(epoch) - T_SERVE ))
wait_grep 300 "$W/serve_b.log" '^EVENT [0-9]+ dev-1 online$' "B 侧 300s 内未见 dev-1 online"
TB=$(( $(epoch) - T_SERVE ))
say "冷启动读数：serve 起→A 见 dev-2 online = ${TA}s；→B 见 dev-1 online = ${TB}s"
grep -m1 -E '^EVENT [0-9]+ dev-2 online$' "$W/serve_a.log"
grep -m1 -E '^EVENT [0-9]+ dev-1 online$' "$W/serve_b.log"

say "=== 3) G1 公网文本互发（双向）"
G1A="g1-over-vps"; G1ALEN=${#G1A}
G1B="g1-back-from-B"; G1BLEN=${#G1B}
T=$(epoch)
env OSCHAT_DATA_DIR="$W/a" "$OSCTL" send dev-2 --text "$G1A" --wait 150 >"$W/g1a.log" 2>&1 \
  || fail "G1 A→B send 非零退出：$(cat "$W/g1a.log")"
ID_G1=$(awk '$1=="QUEUED"{print $2}' "$W/g1a.log" || true)
[ -n "$ID_G1" ] || fail "G1 A→B 无 QUEUED 行"
grep -qE "^RESULT $ID_G1 dev-2 delivered 0 - $G1ALEN\$" "$W/g1a.log" \
  || fail "G1 A→B 无送达 RESULT 行（期望 ${G1ALEN}B）：$(cat "$W/g1a.log")"
say "G1 A→B delivered ${G1ALEN}B，耗时 $(( $(epoch) - T ))s：$(grep -E '^(QUEUED|RESULT) ' "$W/g1a.log" | tr '\n' ' | ')"
wait_grep 20 "$W/serve_b.log" "^RECV [0-9]+ $ID_G1 text dev-1 $G1ALEN -$" "G1 B 侧 RECV 行不符"
env OSCHAT_DATA_DIR="$W/b" "$OSCTL" inbox --peer dev-1 >"$W/g1a_inbox.log" 2>&1 \
  || fail "G1 B 侧 inbox 非零退出：$(cat "$W/g1a_inbox.log")"
grep -qE "^INBOX $ID_G1 text dev-1 $G1ALEN [0-9]+ false -$" "$W/g1a_inbox.log" || fail "G1 B 收件箱缺该条"
T=$(epoch)
env OSCHAT_DATA_DIR="$W/b" "$OSCTL" send dev-1 --text "$G1B" --wait 150 >"$W/g1b.log" 2>&1 \
  || fail "G1 B→A send 非零退出：$(cat "$W/g1b.log")"
ID_G1B=$(awk '$1=="QUEUED"{print $2}' "$W/g1b.log" || true)
[ -n "$ID_G1B" ] || fail "G1 B→A 无 QUEUED 行"
grep -qE "^RESULT $ID_G1B dev-1 delivered 0 - $G1BLEN\$" "$W/g1b.log" \
  || fail "G1 B→A 无送达 RESULT 行（期望 ${G1BLEN}B）：$(cat "$W/g1b.log")"
wait_grep 20 "$W/serve_a.log" "^RECV [0-9]+ $ID_G1B text dev-2 $G1BLEN -$" "G1 A 侧 RECV 行不符"
say "G1 B→A delivered ${G1BLEN}B，耗时 $(( $(epoch) - T ))s —— 双向文本在公网路径上成立"

say "=== 4) G2 公网 256MiB 文件（首拨已热；窗口 1200s）"
dd if=/dev/urandom of="$W/src.bin" bs=1048576 count=256 >/dev/null 2>&1 || fail "生成源文件失败"
SRC_SHA=$(shasum -a 256 "$W/src.bin" | cut -d' ' -f1)
[ -n "$SRC_SHA" ] || fail "取不到源 sha256"
T=$(epoch)
env OSCHAT_DATA_DIR="$W/a" "$OSCTL" send dev-2 "$W/src.bin" --wait 1200 >"$W/g2.log" 2>&1 \
  || fail "G2 send 非零退出：$(cat "$W/g2.log")"
ID_G2=$(awk '$1=="QUEUED"{print $2}' "$W/g2.log" || true)
[ -n "$ID_G2" ] || fail "G2 无 QUEUED 行"
grep -qE "^RESULT $ID_G2 dev-2 delivered 0 - 268435456$" "$W/g2.log" || fail "G2 无送达 RESULT 行：$(cat "$W/g2.log")"
G2S=$(( $(epoch) - T ))
# 读数口径：整除会把 256MiB/753s 打成 0MB/s——用浮点，并同时给 KiB/s 与 MiB/s。
say "G2 delivered 268435456B，耗时 ${G2S}s ⇒ $(awk -v b=268435456 -v s="$G2S" 'BEGIN{printf "%.0f B/s = %.1f KiB/s = %.2f MiB/s", b/s, b/s/1024, b/s/1048576}')"
BLOB_LINE=$(env OSCHAT_DATA_DIR="$W/b" "$OSCTL" inbox --path "$ID_G2" 2>/dev/null | awk '$1=="BLOB"{print $3}' || true)
[ -n "$BLOB_LINE" ] && [ -f "$BLOB_LINE" ] || fail "G2 取不到 blob 绝对路径（id=$ID_G2）"
case "$BLOB_LINE" in
  */blobs/"$ID_G2"/src.bin) ;;
  *) fail "G2 blob 路径不合存储布局 blobs/<id>/<name>：$BLOB_LINE" ;;
esac
BLOB_SHA=$(shasum -a 256 "$BLOB_LINE" | cut -d' ' -f1)
[ -n "$BLOB_SHA" ] || fail "取不到 blob sha256"
[ "$SRC_SHA" = "$BLOB_SHA" ] || fail "G2 sha256 不一致：src=$SRC_SHA blob=$BLOB_SHA"
PROG=$(grep -cE "^OUT $ID_G2 dev-2 sending " "$W/serve_a.log" || true)
say "G2 sha256 两侧一致；该 id 的 OUT sending 进度行数=$PROG（每 256KiB 一条，256MiB ⇒ 期望 1024）"
wait_grep 20 "$W/serve_b.log" "^RECV [0-9]+ $ID_G2 file dev-1 268435456 src\.bin$" "G2 B 侧 RECV 行不符"
# 传输窗口内的叠加态 RTT：STATE 快照 5s 一打，与 OUT sending 行同序落进同一日志，
# 所以按该 id 首末进度行切段就是传输期间的采样。这一条用来分辨「链路拥塞」与「数据面回归」——
# 只有耗时无 RTT 的旧档做不到这件事（2026-10-11 那轮就停在只有耗时）。
G2A=$(first_line_no "^OUT $ID_G2 dev-2 sending " "$W/serve_a.log")
G2B=$(last_line_no "^OUT $ID_G2 dev-2 sending " "$W/serve_a.log")
if [ -n "$G2A" ] && [ -n "$G2B" ]; then
  say "G2 窗口内 A 侧（pinger 侧）叠加态 RTT：$(rtt_stats "$W/serve_a.log" "$G2A" "$G2B")"
else
  say "G2 窗口内 RTT：未取到该 id 的进度行区间（sending 行数=$PROG），跳过窗口切片"
fi

say "=== 5) G5 公网补达：先等 offline，再排队，再重启（起点必然存在）"
# 这一步是**加强**，不是换判据：2026-10-11 那轮 B 在 A 判离线（15s）之前回归 ⇒ A 侧既无 offline
# 也无第二次 online EVENT ⇒ 「online→delivered」的起点根本不存在，只能打退化读数
# （m2-share-acceptance.md §5 读数口径 ②）。先把 offline 等到手再排队、再重启，起点必然存在。
T=$(epoch)
reap "$B"
wait_grep 60 "$W/serve_a.log" '^EVENT [0-9]+ dev-2 offline$' "G5 A 侧 60s 内未见 dev-2 offline（默认 tick5s×miss3=15s）"
say "kill B → A 判 dev-2 offline，耗时 $(( $(epoch) - T ))s"
G5T="g5-catchup"; G5TLEN=${#G5T}
env OSCHAT_DATA_DIR="$W/a" "$OSCTL" send dev-2 --text "$G5T" --wait 0 >"$W/g5a.log" 2>&1 \
  || fail "G5 排队 send 非零退出：$(cat "$W/g5a.log")"
ID_G5=$(awk '$1=="QUEUED"{print $2}' "$W/g5a.log" || true)
[ -n "$ID_G5" ] || fail "G5 无 QUEUED 行"
if grep -qE "^OUT $ID_G5 dev-2 delivered " "$W/serve_a.log"; then
  fail "G5 对端离线期间出现 delivered——离线期间不该送达"
fi
say "G5 排队 id=$ID_G5（离线期间 0 条 delivered，已断言）"
sleep 3
env OSCHAT_DATA_DIR="$W/b" "$OSCTL" serve --share >"$W/serve_b2.log" 2>&1 & B2=$!
wait_grep 60 "$W/serve_b2.log" 'SHARE ready port=7443' "G5 B 重启后分享面未就绪"
wait_grep 120 "$W/serve_a.log" '^EVENT [0-9]+ dev-2 online$' "G5 B 重启后 A 侧 120s 内没有第二次 dev-2 online"
N_ONLINE=$(grep -cE '^EVENT [0-9]+ dev-2 online$' "$W/serve_a.log" || true)
T_ONLINE=$(epoch)
say "G5 第二次 dev-2 online 到手（该模式累计 $N_ONLINE 条），开始量 online→delivered"
wait_grep 120 "$W/serve_a.log" "^OUT $ID_G5 dev-2 delivered " "G5 上线后 120s 内未补达"
D=$(( $(epoch) - T_ONLINE ))
say "G5 公网读数：online→delivered ≤ ${D}s（轮询粒度 0.5s，只会低估不会虚高；≤5s 门归本地脚本）"
wait_grep 20 "$W/serve_b2.log" "^RECV [0-9]+ $ID_G5 text dev-1 $G5TLEN -$" "G5 B2 侧无 RECV 行"
grep -E "^OUT $ID_G5 dev-2 " "$W/serve_a.log"

say "=== 6) 收尾与全量计数"
say "A 侧 EVENT 全量："; grep -E '^EVENT ' "$W/serve_a.log" || say "(无)"
say "dev-2 online 计数=$(grep -cE '^EVENT [0-9]+ dev-2 online$' "$W/serve_a.log" || true); offline 计数=$(grep -cE '^EVENT [0-9]+ dev-2 offline$' "$W/serve_a.log" || true)"
say "STATE dev-2 状态列分布："; grep '^STATE dev-2 ' "$W/serve_a.log" | awk '{print $4}' | sort | uniq -c || true
wait_grep 20 "$W/serve_a.log" '^STATE dev-2 [^[:space:]]+ online rtt=[0-9]+ms$' "A 侧没出现带数值 RTT 的 STATE 行"
say "A 侧（pinger 侧）静置 RTT 全量：$(rtt_stats "$W/serve_a.log")"
say "B 侧（非 pinger，设计内 rtt=-）数值 RTT 行数=$(grep -cE 'rtt=[0-9]' "$W/serve_b.log" || true)"
say "STORE recovered 负断言（全新目录不该有恢复）：$(grep -c 'STORE recovered' "$W"/serve_*.log | tr '\n' ' ')"
NONCONTRACT=$(grep -cvE '^(OUT|STATE|EVENT|RESULT|QUEUED|SHARE|RECV|INBOX|BLOB)' "$W/serve_a.log" || true)
say "A 侧非契约行数=$NONCONTRACT（M4n 静默预算：serve 只该打契约行）"
reap "$A"; reap "$B2"
sleep 1
LEFT=$(pgrep -lf "$OSCTL" || true)
if [ -n "$LEFT" ]; then
  say "残留进程：$LEFT"
  fail "仍有 osctl 进程残留，清扫不彻底"
fi
say "CLEANUP OK: 无残留进程"
say "VPS E2E PASS"
