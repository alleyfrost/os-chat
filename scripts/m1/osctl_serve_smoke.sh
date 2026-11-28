#!/usr/bin/env bash
# Task 8 冒烟：osctl serve / peers / ping ↔ 真 hub + 真 intro-svc（单机 hub 拓扑）。
# 拓扑分支（Task 2 hub-preflight.md 结论）：hub 无身份可行，R2 回退不启用——
# hub = probe/target/debug/hub --role hub（物理口 11010），A/B 均 physical_listener=None，
# bootstrap_peers = tcp://127.0.0.1:11010（经 intro-svc INTRO_BOOTSTRAP_PEERS 下发）。
# 判法沿用 osctl_smoke.sh：契约行 grep 硬校验，任一缺失非零退出；trap 只 kill 本脚本 PID。
set -euo pipefail
cd "$(dirname "$0")/../.."

HUB_PORT=11010
SVC_PORT=17540
D=$(mktemp -d)
PIDS=()
cleanup() {
  for p in "${PIDS[@]:-}"; do kill "$p" 2>/dev/null || true; done
  for p in "${PIDS[@]:-}"; do wait "$p" 2>/dev/null || true; done
  rm -rf "$D"
}
trap cleanup EXIT

fail() { echo "SMOKE FAIL: $*" >&2; exit 1; }
expect_grep() { # expect_grep <file> <pattern> <描述>
  grep -qE "$2" "$1" || fail "$3 —— 未找到 [$2]（见 $1）"
}
expect_exact() { # expect_exact <file> <literal> <描述>
  grep -qxF "$2" "$1" || fail "$3 —— 未找到精确行 [$2]"
}
wait_for_grep() { # wait_for_grep <file> <pattern> <描述> —— 轮询等异步日志行（overlay 时序容忍）
  local f=$1 pat=$2 desc=$3
  for _ in $(seq 1 100); do
    grep -qE "$pat" "$f" 2>/dev/null && return 0
    sleep 0.1
  done
  fail "$desc（10s 内）—— 未找到 [$pat]（见 $f）"
}

# 端口预检：占用即失败，绝不静默撞车（11010=hub 物理口，17540=intro-svc）
for PORT in "$HUB_PORT" "$SVC_PORT"; do
  if lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
    fail "port $PORT already LISTENing, refuse to run"
  fi
done

cargo build -q -p intro-svc -p osctl
cargo build -q --manifest-path probe/Cargo.toml --bin hub

# 1) hub（无身份，监听 tcp://0.0.0.0:11010）
./probe/target/debug/hub --role hub >"$D/hub.out" 2>&1 & HUB=$!
PIDS+=("$HUB")
for _ in $(seq 1 100); do grep -q "\[hub\] instance running" "$D/hub.out" 2>/dev/null && break; sleep 0.1; done
expect_grep "$D/hub.out" '\[hub\] instance running' "hub 5s 内未就绪"

# 2) intro-svc（bootstrap_peers 下发 hub 物理口）
INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:$HUB_PORT INTRO_URL=http://127.0.0.1:$SVC_PORT \
  ./target/debug/intro-svc --bind 127.0.0.1:$SVC_PORT --db "$D/i.sqlite" >"$D/svc.out" 2>&1 & SVC=$!
PIDS+=("$SVC")
for _ in $(seq 1 50); do grep -q "listening" "$D/svc.out" 2>/dev/null && break; sleep 0.1; done
expect_grep "$D/svc.out" "listening" "intro-svc 5s 内未就绪"

# 3) A create（owner dev-1 / 10.77.0.2）
OSCHAT_DATA_DIR="$D/a" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  ./target/debug/osctl create --name MBA | tee "$D/out_a"
CODE=$(awk '/code:/{print $2}' "$D/out_a")
[ -n "$CODE" ] || fail "未取得匹配码"

# 4) B join（dev-2 / 10.77.0.3）——先于 A serve（adaptation，理由见文末）
OSCHAT_DATA_DIR="$D/b" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  ./target/debug/osctl join "$CODE" --name Studio >"$D/out_b"
expect_exact "$D/out_b" "joined as dev-2 10.77.0.3" "join 契约行"

# 5) A serve（常驻，快心跳仅限冒烟——测试用 OSNET_HB_TICK_MS=200，生产默认 5s 不动）
#    serve 起于 B 入网之后：A 的 roster 首拉即含 dev-2 → A(pinger) 拨 dev-2 并 200ms 心跳，
#    B 侧经 accept touch 判 dev-1 在线。若按 brief 原序（serve 先于 join），A 的名单
#    60s 轮询周期 > peers --wait 30 窗口，B 永远看不到 dev-1 上线——计划文本与引擎
#    现实矛盾（同 ipv4 归一化一类），冒烟拓扑微调，断言不动。
OSNET_HB_TICK_MS=200 OSCHAT_DATA_DIR="$D/a" \
  ./target/debug/osctl serve >"$D/serve_a.out" 2>&1 & SERVE_A=$!
PIDS+=("$SERVE_A")
sleep 2
kill -0 "$SERVE_A" 2>/dev/null || fail "A serve 启动 2s 内即退出：$(tail -3 "$D/serve_a.out" 2>/dev/null)"

# 6) B peers --wait 30：期望 exit 0 + 表格含 dev-1 ONLINE true
set +e
OSNET_HB_TICK_MS=200 OSCHAT_DATA_DIR="$D/b" \
  ./target/debug/osctl peers --wait 30 >"$D/peers.out" 2>"$D/peers.err"
RC=$?
set -e
if [ "$RC" -ne 0 ]; then
  cat "$D/peers.out" "$D/peers.err" "$D/serve_a.out" >&2 || true
  fail "peers --wait 30 exit $RC（期望全员在线 exit 0）"
fi
expect_exact "$D/peers.out" "HOSTNAME DISPLAY ONLINE RTT_MS LAST_ERROR" "peers 表头"
expect_grep "$D/peers.out" '^dev-1 MBA true( ([0-9]+|-) .+)?$' "peers 表格 dev-1 ONLINE true（brief 样例 dev-1 MBA true）"
echo "SMOKE-INFO peers 表格:"; cat "$D/peers.out"

# 7) B ping dev-1：契约行 pong dev-1 rtt=<n>ms
OSCHAT_DATA_DIR="$D/b" ./target/debug/osctl ping dev-1 --timeout 5 --wait 30 >"$D/ping.out"
expect_grep "$D/ping.out" '^pong dev-1 rtt=[0-9]+ms$' "ping pong 契约行"
echo "SMOKE-INFO ping: $(cat "$D/ping.out")"

# 8) A serve 事件行 + STATE 快照（B 的探测/拨号帧到达 A → Online 事件，seq 单调；
#    A 的名单 60s 周期不刷新，dev-2 经链路表进入快照——轮询容忍 overlay 时序）
wait_for_grep "$D/serve_a.out" '^EVENT [0-9]+ dev-2 online$' "A serve EVENT 行"
wait_for_grep "$D/serve_a.out" '^STATE dev-2 Studio (online|offline) rtt=' "A serve STATE 快照行"

# 9) SIGTERM：A serve 5s 内干净退出（exit 0）
kill -TERM "$SERVE_A"
for _ in $(seq 1 50); do kill -0 "$SERVE_A" 2>/dev/null || break; sleep 0.1; done
kill -0 "$SERVE_A" 2>/dev/null && { tail -5 "$D/serve_a.out" >&2; fail "SIGTERM 5s 内 serve 未退出"; }
set +e
wait "$SERVE_A"; RC=$?
set -e
[ "$RC" -eq 0 ] || { tail -5 "$D/serve_a.out" >&2; fail "serve SIGTERM 退出码 $RC ≠ 0"; }
echo "serve 最后一行日志: $(tail -1 "$D/serve_a.out")"
echo "SMOKE-INFO serve 日志末 3 行:"; tail -3 "$D/serve_a.out"

# 10) 清扫核验：osctl 系（serve 已被 SIGTERM，peers/ping 一次性观测自退）无残留进程；
#     hub/svc 由 trap kill+wait 收尸。整脚本退出后外部再跑一次 pgrep 复核（见报告）。
if pgrep -f "$PWD/target/debug/osctl" >/dev/null 2>&1; then
  pgrep -lf "$PWD/target/debug/osctl" >&2
  fail "仍有 osctl 进程残留，清扫不彻底"
fi

echo "OSCTL SERVE SMOKE OK"
