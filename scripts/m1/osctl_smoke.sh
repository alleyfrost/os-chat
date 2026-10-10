#!/usr/bin/env bash
# Task 7 冒烟：osctl create/join/code ↔ 真 intro-svc 进程（127.0.0.1:17540）。
# 判法沿用 scripts/m1/hub_preflight.sh：所有契约行以 grep 硬校验，任一缺失即非零退出；
# trap 只 kill 本脚本启动的 PID，temp 目录必清。
# redeem 限速 3/min/IP：本脚本恰好 3 次 redeem 请求（2 成功 + 1 次 404 尝试计入配额，
# code_used 重试不烧配额），不触碰 429。
set -euo pipefail
cd "$(dirname "$0")/../.."

PORT=17540
D=$(mktemp -d)
SVC=""
cleanup() {
  [ -n "$SVC" ] && kill "$SVC" 2>/dev/null || true
  rm -rf "$D"
}
trap cleanup EXIT

fail() { echo "SMOKE FAIL: $*" >&2; exit 1; }
expect_grep() { # expect_grep <file> <pattern> <描述>
  grep -qE "$2" "$1" || fail "$3 —— 未找到 [$2]"
}
expect_exact() { # expect_exact <file> <literal> <描述>
  grep -qxF "$2" "$1" || fail "$3 —— 未找到精确行 [$2]"
}

# 端口预检：占用即失败，绝不静默撞车
if lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
  fail "port $PORT already LISTENing, refuse to run"
fi

cargo build -q -p intro-svc -p osctl

# 起真 intro-svc（osnet/hub 不经手：本冒烟只测 osctl ↔ intro-svc HTTP 契约）
INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:11010 INTRO_URL=http://127.0.0.1:$PORT \
  ./target/debug/intro-svc --bind 127.0.0.1:$PORT --db "$D/i.sqlite" >"$D/svc.out" 2>&1 & SVC=$!
for _ in $(seq 1 50); do
  grep -q "listening" "$D/svc.out" 2>/dev/null && break
  sleep 0.1
done
grep -q "listening" "$D/svc.out" || fail "intro-svc 未在 5s 内就绪"

file_mode() { # macOS/Linux 兼容的八进制权限
  if [ "$(uname)" = "Darwin" ]; then stat -f '%A' "$1"; else stat -c '%a' "$1"; fi
}

# 1) create：两行契约 + 落盘 0600 + current_code
OSCHAT_DATA_DIR="$D/a" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl create --name MBA | tee "$D/out1"
expect_exact "$D/out1" "circle created" "create 第一行契约"
expect_grep "$D/out1" '^code: [0-9]{6} \(expires [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\)$' "create code 行契约"
CODE=$(awk '/code:/{print $2}' "$D/out1")
CFG_A="$D/a/oschat.toml"
[ -f "$CFG_A" ] || fail "create 未落盘 oschat.toml"
[ "$(file_mode "$CFG_A")" = "600" ] || fail "oschat.toml 权限非 0600"
expect_grep "$CFG_A" '^hostname = "dev-1"' "owner 设备分配 dev-1"
expect_grep "$CFG_A" "^current_code = \"$CODE\"" "create 落盘 current_code"
# Fix round 1（controller 裁决）：create 响应带 bootstrap_peers → owner 落盘非空 peers
expect_grep "$CFG_A" 'tcp://127\.0\.0\.1:11010' "create 落盘 bootstrap_peers（env 注入的 hub URI，owner 组网闭环）"

# 2) join：契约行 + redeem 响应字段落盘（secret / bootstrap_peers 来自 portal 响应）
OSCHAT_DATA_DIR="$D/b" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl join "$CODE" --name Studio >"$D/out2"
expect_exact "$D/out2" "joined as dev-2 10.77.0.3" "join 契约行"
CFG_B="$D/b/oschat.toml"
[ -f "$CFG_B" ] || fail "join 未落盘 oschat.toml"
[ "$(file_mode "$CFG_B")" = "600" ] || fail "join oschat.toml 权限非 0600"
expect_grep "$CFG_B" '^secret = "' "join 落盘 secret（JSON key secret 映射）"
expect_grep "$CFG_B" 'tcp://127.0.0.1:11010' "join 落盘 bootstrap_peers"

# 3) 二次 join 同码：exit 1 + stderr「匹配码已被使用」+ P4 不回显上游 error key
set +e
ERR3=$(OSCHAT_DATA_DIR="$D/b3" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl join "$CODE" --name Dup 2>&1 >/dev/null); RC=$?
set -e
[ "$RC" -eq 1 ] || fail "重复 join 应 exit 1，实际 $RC"
expect_exact /dev/stdin "匹配码已被使用" "410 code_used 文案" <<<"$ERR3"
echo "$ERR3" | grep -q 'code_used' && fail "P4：stderr 泄露上游 error key"

# 4) code refresh：新码契约 + 落盘 current_code 更新
OSCHAT_DATA_DIR="$D/a" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl code refresh | tee "$D/out4"
expect_grep "$D/out4" '^code: [0-9]{6} \(expires [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\)$' "refresh code 行契约"
CODE2=$(awk '/code:/{print $2}' "$D/out4")
[ "$CODE2" != "$CODE" ] || fail "refresh 返回了旧码"
expect_grep "$CFG_A" "^current_code = \"$CODE2\"" "refresh 更新落盘 current_code"

# 5) 新码可继续 join（ordinal 递增：dev-3）
OSCHAT_DATA_DIR="$D/c" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl join "$CODE2" --name Third >"$D/out5"
expect_exact "$D/out5" "joined as dev-3 10.77.0.4" "refresh 后新码 join 契约行"

# 6) revoke：契约行 + current_code 清空 + 旧码即刻 404 文案
OSCHAT_DATA_DIR="$D/a" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl code revoke | tee "$D/out6"
expect_exact "$D/out6" "code revoked" "revoke 契约行"
grep -q 'current_code' "$CFG_A" && fail "revoke 后 current_code 未清空"
set +e
ERR7=$(OSCHAT_DATA_DIR="$D/b7" OSCHAT_INTRO_URL="http://127.0.0.1:$PORT" \
  ./target/debug/osctl join "$CODE2" --name Zombie 2>&1 >/dev/null); RC=$?
set -e
[ "$RC" -eq 1 ] || fail "吊销后 join 应 exit 1，实际 $RC"
expect_exact /dev/stdin "匹配码不存在，请核对后重试" "404 code_not_found 文案" <<<"$ERR7"
echo "$ERR7" | grep -q 'code_not_found' && fail "P4：stderr 泄露上游 error key"

echo "OSCTL SMOKE OK"
