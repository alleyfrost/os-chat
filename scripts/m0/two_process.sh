#!/usr/bin/env bash
# Task 3: 双进程 1GB 数据面传输 —— 编排 + sha 硬校验 + 内存基线采集
set -euo pipefail
cd "$(dirname "$0")/../../probe"

cargo build --release --bin node

# 注：macOS 的 mktemp 不替换模板中间的 XXXX（实测原样建文件），改用固定路径；
# 重复运行直接覆盖，对探针无碍。
L_OUT=/tmp/m0-two-listener.out       # node stdout（含 sha 行）
L_TIME=/tmp/m0-two-listener.time     # /usr/bin/time -l stderr（RSS）
D_OUT=/tmp/m0-two-dialer.out
D_TIME=/tmp/m0-two-dialer.time

L_PID=""
cleanup() {
    [ -n "$L_PID" ] && kill "$L_PID" 2>/dev/null || true
}
trap cleanup EXIT

# 两个进程都套 /usr/bin/time -l，各取 maximum resident set size（内存基线素材）
/usr/bin/time -l ./target/release/node --role listener >"$L_OUT" 2>"$L_TIME" &
L_PID=$!
sleep 5

/usr/bin/time -l ./target/release/node --role dialer --size-mb 1024 >"$D_OUT" 2>"$D_TIME"

# 等 listener 收到 EOF 后自行打印 sha 并退出；超时则保留 kill 兜底
for _ in $(seq 1 30); do
    kill -0 "$L_PID" 2>/dev/null || break
    sleep 1
done
if kill -0 "$L_PID" 2>/dev/null; then
    echo "ERROR: listener still alive after 30s, killing" >&2
    kill "$L_PID" 2>/dev/null || true
    exit 1
fi
wait "$L_PID" || { echo "ERROR: listener exited non-zero" >&2; exit 1; }
L_PID=""

echo "=== dialer stdout ==="
cat "$D_OUT"
echo "=== dialer /usr/bin/time -l ==="
cat "$D_TIME"
echo "=== listener stdout ==="
cat "$L_OUT"
echo "=== listener /usr/bin/time -l ==="
cat "$L_TIME"

# sha 硬校验（Task 2 审查决议）：两个进程无法互相 ensure!，在脚本层比对两行 sha256，
# 任一缺失或不相等均 exit 1。
D_SHA=$(grep -oE 'sha256=[0-9a-f]{64}' "$D_OUT" | head -n1 | cut -d= -f2 || true)
L_SHA=$(grep -oE 'sha256=[0-9a-f]{64}' "$L_OUT" | head -n1 | cut -d= -f2 || true)
if [ -z "$D_SHA" ] || [ -z "$L_SHA" ]; then
    echo "MISMATCH: sha line missing (dialer=[$D_SHA] listener=[$L_SHA])"
    exit 1
elif [ "$D_SHA" = "$L_SHA" ]; then
    echo "SHA MATCH OK: $D_SHA"
else
    echo "MISMATCH: dialer=$D_SHA listener=$L_SHA"
    exit 1
fi

echo "maximum RSS dialer:   $(grep 'maximum resident set size' "$D_TIME" || echo 'NOT FOUND')"
echo "maximum RSS listener: $(grep 'maximum resident set size' "$L_TIME" || echo 'NOT FOUND')"
echo "TWO_PROCESS PASS"
