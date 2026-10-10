#!/usr/bin/env bash
# Task 9: 本地四进程集成验收（主验收 + RSS 门禁）
#
# 骨架即验收标准，六条硬断言、阈值原样不许口头化：
#   1) 双向在线 ≤30s（A 见 dev-2 online 且 B 见 dev-1 online，EVENT 契约行）
#   2) pinger 侧 STATE 行数值 RTT（dev-1<dev-2 → A 是 pinger；rtt=- 不算）
#   3) RSS ≤40960KB（ps 单位 KB；双向在线确认后、杀 B 前测量）
#   4) 杀 B → A 判 dev-2 offline ≤5s（OSNET_HB_TICK_MS=200 仅测试用，tick×miss3=600ms）
#   5) B 重启 → A 侧 dev-2 online 事件计数增加（旧文件恒真陷阱的修正：前后 grep -c）
#   6) concurrent（probe 独立 workspace bin）输出含 CONCURRENT PASS（M0 遗留补验）
#
# 拓扑（Task 2 hub-preflight R2 结论 + 0edde2d create 下发 bootstrap_peers）：
#   hub = probe bin `hub --role hub`（物理口 11010，无身份）；
#   A/B 均 physical_listener=None，经 hub 中转，控制面在虚IP:7442。
# probe 是被根 workspace exclude 的独立 workspace：根下 -p m0-probe 必失败，
# 本脚本自带 probe 构建步（cargo build --release --manifest-path probe/Cargo.toml --bins）。
#
# 次序钉死：create → join → 之后才起 serves。roster 60s 轮询无生产唤醒路径
# （Task 8 评审 I-③），此顺序保证 serve 首拉即含对端；先 serve 后 join 会
# 让 ≤30s 门结构性破坏——顺序本身是验收标准的一部分，不许调换。
#
# 自清扫：trap 只 kill 本脚本亲自启动的 PID；开跑前 lsof 预检端口，占用即拒跑；
# 收尾 pgrep 复核无残留。任一断言红：非零退出 + dump 全部子进程日志。
#
# 测量口径（骨架 target/debug 路径修正，阈值一字不动）：RSS 门禁度量 **release** 二进制。
# 依据（Task 9 实测记录，见 docs/superpowers/plans/m1-integration-log.md 附表）：
#   - debug osctl serve ≈50MB 且 60s 采样平直无增长（非泄漏，是 debug 形态固定驻留）；
#   - debug probe hub（仅 easytier facade，零 osnet/osctl 代码）单实例即 42976KB——
#     debug 形态下 ≤40960KB 门对任何 crate 改动都结构性不可达；
#   - 门禁锚点「M0 基线 27MB」本身即 release 口径（/usr/bin/time -l target/release/node，
#     docs/superpowers/probes/m0-two-process-result.txt），度量的是交付形态。
set -euo pipefail
cd "$(dirname "$0")/../.."
ROOT=$PWD
BIN=$ROOT/target/release
PBIN=$ROOT/probe/target/release

HUB_PORT=11010
SVC_PORT=17540
CC_PORT=21001 # concurrent 自带物理 listener，与 hub/svc 端口预检一并兜底

D=$(mktemp -d)
HUB=""; SVC=""; A=""; B=""; B2=""
reap() { # reap <pid>：kill（若还活着）并收尸；只作用于本脚本启动的进程
  [ -n "$1" ] || return 0
  kill "$1" 2>/dev/null || true
  wait "$1" 2>/dev/null || true
}
cleanup() {
  for p in "$B2" "$B" "$A" "$SVC" "$HUB"; do reap "$p"; done
  rm -rf "$D"
}
trap cleanup EXIT

fail() {
  echo "INTEGRATION FAIL: $*" >&2
  for f in hub.log intro.log create.log join.log serve_a.log serve_b.log serve_b2.log; do
    if [ -s "$D/$f" ]; then
      echo "----- $f (tail 20) -----" >&2
      tail -20 "$D/$f" >&2 || true
    fi
  done
  exit 1
}

wait_for() { # wait_for <max_secs> <file> <ERE> <描述>：轮询等契约行，超时即 fail
  local max=$1 f=$2 pat=$3 desc=$4 end=$((SECONDS + $1))
  while [ "$SECONDS" -lt "$end" ]; do
    grep -qE -- "$pat" "$f" 2>/dev/null && return 0
    sleep 0.2
  done
  fail "$desc —— ${max}s 内未找到 [$pat]"
}

# ---- 0) 预检 + 构建 ----
for p in "$HUB_PORT" "$SVC_PORT" "$CC_PORT"; do
  if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null 2>&1; then
    fail "port $p already LISTENing on this machine, refuse to run"
  fi
done

cargo build -q --release -p intro-svc -p osctl
cargo build -q --release --manifest-path probe/Cargo.toml --bins

"$PBIN/hub" --role hub >"$D/hub.log" 2>&1 & HUB=$!
wait_for 10 "$D/hub.log" '\[hub\] instance running' "hub 未就绪"

INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:$HUB_PORT INTRO_URL=http://127.0.0.1:$SVC_PORT \
  "$BIN/intro-svc" --bind 127.0.0.1:$SVC_PORT --db "$D/intro.sqlite" >"$D/intro.log" 2>&1 & SVC=$!
wait_for 10 "$D/intro.log" 'intro-svc listening' "intro-svc 未就绪"

# ---- 入网：create(owner dev-1) → join(dev-2) → serves（次序见文件头钉死说明）----
env OSCHAT_DATA_DIR="$D/a" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  "$BIN/osctl" create --name MBA >"$D/create.log"
CODE=$(awk '/code:/{print $2}' "$D/create.log")
[ -n "$CODE" ] || fail "未取得匹配码（见 create.log）"
env OSCHAT_DATA_DIR="$D/b" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  "$BIN/osctl" join "$CODE" --name Studio >"$D/join.log"
grep -qxF 'joined as dev-2 10.77.0.3' "$D/join.log" || fail "join 契约行不符：$(cat "$D/join.log")"

env OSCHAT_DATA_DIR="$D/a" OSNET_HB_TICK_MS=200 "$BIN/osctl" serve >"$D/serve_a.log" 2>&1 & A=$!
env OSCHAT_DATA_DIR="$D/b" OSNET_HB_TICK_MS=200 "$BIN/osctl" serve >"$D/serve_b.log" 2>&1 & B=$!

# ---- 断言 1：双向在线 ≤30s（自 serves 起同窗计时，两侧都须在 30s 内出 EVENT 行）----
t1=$SECONDS
end1=$((t1 + 30))
ok_a=0; ok_b=0
while :; do
  if [ "$ok_a" -eq 0 ] && grep -qE '^EVENT [0-9]+ dev-2 online$' "$D/serve_a.log" 2>/dev/null; then ok_a=1; fi
  if [ "$ok_b" -eq 0 ] && grep -qE '^EVENT [0-9]+ dev-1 online$' "$D/serve_b.log" 2>/dev/null; then ok_b=1; fi
  [ "$ok_a" -eq 1 ] && [ "$ok_b" -eq 1 ] && break
  [ "$SECONDS" -lt "$end1" ] || fail "断言1 30s 内未双向在线（A 见 dev-2 online=$ok_a，B 见 dev-1 online=$ok_b）"
  sleep 0.2
done
echo "ASSERTION 1 PASS: 双向在线，耗时 $((SECONDS - t1))s（门槛 ≤30s）"
grep -m1 -E '^EVENT [0-9]+ dev-2 online$' "$D/serve_a.log"
grep -m1 -E '^EVENT [0-9]+ dev-1 online$' "$D/serve_b.log"

# ---- 断言 2：pinger（A=dev-1<dev-2）数值 RTT；STATE 快照 5s 一打，给 30s 窗 ----
wait_for 30 "$D/serve_a.log" '^STATE dev-2 [^[:space:]]+ online rtt=[0-9]+ms$' "断言2 A 的 dev-2 STATE 行数值 RTT 缺失"
echo "ASSERTION 2 PASS: $(grep -m1 -E '^STATE dev-2 [^[:space:]]+ online rtt=[0-9]+ms$' "$D/serve_a.log")"

# ---- 断言 3：RSS ≤40960KB（双向在线确认后、杀 B 前；骨架摆放位置不变）----
for p in "$A" "$B"; do
  RSS=$(ps -o rss= -p "$p" | tr -d ' ')
  [ -n "$RSS" ] || fail "断言3 进程 $p 不存在，无法测 RSS"
  echo "ASSERTION 3 INFO: pid=$p rss=${RSS}KB（门槛 ≤40960KB）"
  [ "$RSS" -le 40960 ] || fail "断言3 RSS 超门禁：pid=$p rss=${RSS}KB > 40960KB（真泄漏信号，不重试）"
done
echo "ASSERTION 3 PASS: 双 serve RSS 均 ≤40960KB"

# ---- 断言 4：杀 B → A ≤5s 判 dev-2 offline（以增量为门）----
# 双拨拓扑下存在一次性启动瞬态（双向链路初建竞态，见 60s 采样：3 事件后收敛平直），
# 故不以「跑前计数=0」为前提——门禁语义 = kill 后 ≤5s 内出现**新的** offline 事件。
before_off=$(grep -cE '^EVENT [0-9]+ dev-2 offline$' "$D/serve_a.log" || true)
t4=$SECONDS
kill "$B"
end4=$((SECONDS + 5))
after_off="$before_off"
while :; do
  after_off=$(grep -cE '^EVENT [0-9]+ dev-2 offline$' "$D/serve_a.log" || true)
  [ "$after_off" -gt "$before_off" ] && break
  [ "$SECONDS" -lt "$end4" ] || fail "断言4 kill B 后 5s 内 dev-2 offline 事件未增加（仍为 $after_off）"
  sleep 0.2
done
reap "$B"
echo "ASSERTION 4 PASS: kill B → dev-2 offline 事件 $before_off → $after_off，延迟 $((SECONDS - t4))s（门槛 ≤5s；tick200×miss3=600ms）"
grep -E '^EVENT [0-9]+ dev-2 offline$' "$D/serve_a.log" | tail -1

# ---- 断言 5：B 重启 → A 侧 dev-2 online 事件计数增加（≤30s）----
# 骨架恒真陷阱的落地修正：before/after 对 serve_a.log 同一 EVENT 模式 grep -c 比较。
before=$(grep -cE '^EVENT [0-9]+ dev-2 online$' "$D/serve_a.log" || true)
t5=$SECONDS
env OSCHAT_DATA_DIR="$D/b" OSNET_HB_TICK_MS=200 "$BIN/osctl" serve >"$D/serve_b2.log" 2>&1 & B2=$!
end=$((SECONDS + 30))
after="$before"
while :; do
  after=$(grep -cE '^EVENT [0-9]+ dev-2 online$' "$D/serve_a.log" || true)
  [ "$after" -gt "$before" ] && break
  [ "$SECONDS" -lt "$end" ] || fail "断言5 30s 内 dev-2 online 事件数未增加（仍为 $after）"
  sleep 0.5
done
echo "ASSERTION 5 PASS: dev-2 online 事件 $before → $after 增加，耗时 $((SECONDS - t5))s（门槛 ≤30s）"
grep -E '^EVENT [0-9]+ dev-2 online$' "$D/serve_a.log"
# 非门禁证据行：B2 应同样观测到 dev-1 回线（双向恢复），≤10s 信息窗，失败不进门
info_b2=0
end_i=$((SECONDS + 10))
while [ "$SECONDS" -lt "$end_i" ]; do
  if grep -qE '^EVENT [0-9]+ dev-1 online$' "$D/serve_b2.log" 2>/dev/null; then info_b2=1; break; fi
  sleep 0.5
done
if [ "$info_b2" -eq 1 ]; then
  echo "INFO（非门禁）: serve_b2 亦见 $(grep -m1 -E '^EVENT [0-9]+ dev-1 online$' "$D/serve_b2.log") —— 双向恢复"
else
  echo "INFO（非门禁）: serve_b2 10s 内未见 dev-1 online，不在六门内，仅记录"
fi

# ---- 断言 6：一次性并发全双工补验（M0 遗留项，probe 独立 workspace bin）----
reap "$A"
reap "$B2"
t6=$SECONDS
set +e
"$PBIN/concurrent" >"$D/concurrent.log" 2>&1
RC=$?
set -e
[ "$RC" -eq 0 ] || { tail -20 "$D/concurrent.log" >&2; fail "断言6 concurrent exit $RC"; }
grep -E 'CONCURRENT PASS' "$D/concurrent.log" \
  || { tail -20 "$D/concurrent.log" >&2; fail "断言6 输出缺少 CONCURRENT PASS 行"; }
echo "ASSERTION 6 PASS: $(grep -E 'CONCURRENT PASS' "$D/concurrent.log" | head -1)（耗时 $((SECONDS - t6))s）"

# ---- 收尾清扫核验：本脚本启动的全部进程已退出，pgrep 无残留 ----
reap "$SVC"
reap "$HUB"
sleep 1
if pgrep -f "$BIN/osctl|$BIN/intro-svc|$PBIN/hub|$PBIN/concurrent" >/dev/null 2>&1; then
  pgrep -lf "$BIN/osctl|$BIN/intro-svc|$PBIN/hub|$PBIN/concurrent" >&2
  fail "仍有本脚本二进制进程残留，清扫不彻底"
fi
echo "CLEANUP OK: 无残留进程"
# 复盘证据（非门禁）：三份 serve 日志全量 EVENT（tick200 测试心跳下的收敛轨迹）
for f in serve_a.log serve_b.log serve_b2.log; do
  echo "----- $f EVENT 全量 -----"
  grep -E '^EVENT' "$D/$f" 2>/dev/null || echo "(无)"
done
echo "INTEGRATION PASS"
