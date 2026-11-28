#!/usr/bin/env bash
# Task 2: hub 预检探针（R2 决策门）+ 真并发全双工补验（M0 遗留）
#
# wait/kill 次序以各 role 手动单跑实测定稿（brief 骨架自注为草稿）：
#   - hub 就绪约 0.2s，长驻，由本脚本 kill（唯一长驻进程）；
#   - C2（发送）打印 CLIENT-2-SENT 后自然退出；C1（接收）打印 CLIENT-1-GOT 后自然退出；
#   - isolate 一次性 connect（ready 后 3s 稳定期 + 5s 超时）自退出，0=OK/1=LEAK；
#   - isolate 判定前重新拉起 C1B 接收侧——保证 10.77.0.1:10022 真实存在，
#     拒绝只可能来自网络门禁而非「主机没起」；C1B 由脚本 kill（其余全部自退出）。
# 所有预期行以 grep 捕获输出硬校验，任一缺失即非零退出（沿用 M0 two_process.sh 判法）。
set -euo pipefail
cd "$(dirname "$0")/../.."
BIN=probe/target/debug

# probe 是独立 workspace（被根 exclude），须显式 manifest，根下 -p m0-probe 找不到包
cargo build --manifest-path probe/Cargo.toml --bin hub --bin concurrent

# 端口预检：占用即失败，绝不静默撞车（11010=hub 物理 listener；21001=concurrent 物理 listener；
# 10022-10024 为 easytier 虚拟口，不占宿主 socket，一并检查只为兜底）
for p in 11010 21001 10022 10023 10024; do
  if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "ERROR: port $p already LISTENing on this machine, refuse to run" >&2
    exit 1
  fi
done

H_OUT=/tmp/m1-preflight-hub.out
C1_OUT=/tmp/m1-preflight-c1.out
C2_OUT=/tmp/m1-preflight-c2.out
C1B_OUT=/tmp/m1-preflight-c1b.out
I_OUT=/tmp/m1-preflight-isolate.out
C_OUT=/tmp/m1-preflight-concurrent.out

HUB_PID=""; C1_PID=""; C1B_PID=""
cleanup() {
  # 只 kill 本脚本亲自启动的 PID；正常路径各进程均自然退出，这里只兜底中途失败
  for pid in "$C1B_PID" "$C1_PID" "$HUB_PID"; do
    [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
  done
}
trap cleanup EXIT

wait_for_line() { # wait_for_line <file> <pattern> <timeout_secs>
  local file=$1 pattern=$2 t=$3
  for _ in $(seq 1 "$t"); do
    grep -q -- "$pattern" "$file" 2>/dev/null && return 0
    sleep 1
  done
  echo "ERROR: pattern [$pattern] not found in $file within ${t}s" >&2
  echo "--- $file (head) ---" >&2
  head -n 20 "$file" >&2 || true
  return 1
}

# 1) hub：无 [network_identity]、无 ipv4，监听 tcp://0.0.0.0:11010
"$BIN/hub" --role hub >"$H_OUT" 2>&1 & HUB_PID=$!
wait_for_line "$H_OUT" "instance running" 30
echo "=== hub ready ==="
cat "$H_OUT"

# 2) 同网双 client 经 hub 转发：cli-1 收 10022，cli-2 发 8MB
"$BIN/hub" --role client --net m1-preflight --id 1 >"$C1_OUT" 2>&1 & C1_PID=$!
wait_for_line "$C1_OUT" "bound 10022" 30
"$BIN/hub" --role client --net m1-preflight --id 2 --send-mb 8 >"$C2_OUT" 2>&1
wait "$C1_PID"   # C1 在 CLIENT-1-GOT 后自然退出；非零 = 链路失败
C1_PID=""
echo "=== cross-client transfer via no-identity hub ==="
cat "$C2_OUT"
cat "$C1_OUT"

C2_SHA=$(grep -oE 'CLIENT-2-SENT sha256=[0-9a-f]{64}' "$C2_OUT" | head -n1 | cut -d= -f2 || true)
C1_SHA=$(grep -oE 'CLIENT-1-GOT sha256=[0-9a-f]{64}' "$C1_OUT" | head -n1 | cut -d= -f2 || true)
if [ -z "$C2_SHA" ] || [ -z "$C1_SHA" ]; then
  echo "ERROR: CLIENT-*-SENT/GOT sha line missing (SENT=[$C2_SHA] GOT=[$C1_SHA])" >&2
  exit 1
elif [ "$C2_SHA" != "$C1_SHA" ]; then
  echo "ERROR: hub-forwarded transfer sha mismatch: sent=$C2_SHA got=$C1_SHA" >&2
  exit 1
fi
echo "SHA MATCH OK (hub-forwarded): $C1_SHA"

# 3) 异网 isolate 拒绝判定：先重新拉起接收侧（10.77.0.1:10022 必须真实在监听），
#    再单次 connect——被拒只可能是网络门禁，不是超时兜底假阳性
"$BIN/hub" --role client --net m1-preflight --id 1 >"$C1B_OUT" 2>&1 & C1B_PID=$!
wait_for_line "$C1B_OUT" "bound 10022" 30
set +e
"$BIN/hub" --role isolate --net m1-iso >"$I_OUT" 2>&1
ISO_RC=$?
set -e
kill "$C1B_PID" 2>/dev/null || true
wait "$C1B_PID" 2>/dev/null || true
C1B_PID=""
echo "=== isolate (different network, same hub) ==="
cat "$I_OUT"
if [ "$ISO_RC" -ne 0 ]; then
  if grep -q "ISOLATE-LEAK" "$I_OUT"; then
    echo "ERROR: ISOLATE-LEAK — cross-network client reached the data plane" >&2
    exit 1
  fi
  echo "ERROR: isolate exited rc=$ISO_RC without ISOLATE-OK line" >&2
  exit 1
fi
grep -q "ISOLATE-OK" "$I_OUT" || { echo "ERROR: ISOLATE-OK line missing in $I_OUT" >&2; exit 1; }

# hub 使命完成，先收敛（只 kill 自己起的 PID）
kill "$HUB_PID" 2>/dev/null || true
wait "$HUB_PID" 2>/dev/null || true
HUB_PID=""

# 4) 真并发全双工补验：同进程双实例，两条 stream 同时双向各 256MB、pattern 不同
"$BIN/concurrent" >"$C_OUT" 2>&1
echo "=== concurrent full-duplex (2x256MB) ==="
cat "$C_OUT"
grep -q "CONCURRENT PASS (2x256MB simultaneous)" "$C_OUT" \
  || { echo "ERROR: CONCURRENT PASS line missing in $C_OUT" >&2; exit 1; }

echo "HUB PREFLIGHT + CONCURRENT PASS"
