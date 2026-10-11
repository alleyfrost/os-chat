#!/usr/bin/env bash
# G-UI：前端产物 gzip 预算（spec §7：构建产物 gzip 目标 <200KB）。
# 只读产物、只算字节，不改任何东西。跑在仓库根：bash scripts/m2/ui_budget.sh
set -euo pipefail

DIST=${1:-crates/app/ui/dist}
LIMIT=204800 # 200KB（spec 口径按 1024 折算）

[ -d "$DIST" ] || { echo "UI BUDGET FAIL: 没有 $DIST（先 npm --prefix crates/app/ui run build）"; exit 1; }

total=0
while IFS= read -r -d '' f; do
  n=$(gzip -c -9 "$f" | wc -c | tr -d ' ')
  total=$((total + n))
  printf '%8d  %s\n' "$n" "${f#"$DIST"/}"
done < <(find "$DIST" -type f \( -name '*.js' -o -name '*.css' -o -name '*.html' \) -print0)

# dist 存在但没算出任何字节（空目录/没 build 出 js/css/html）不得静默放行：
# 否则「什么都没构建」也能过门，Task 10 的发布门读到的就是假绿。
if [ "$total" -eq 0 ]; then
  echo "UI BUDGET FAIL: $DIST 里没有 .js/.css/.html 产物（先 npm --prefix crates/app/ui run build）"
  exit 1
fi

echo "GZIP_TOTAL=$total"
if [ "$total" -ge "$LIMIT" ]; then
  echo "UI BUDGET FAIL: ${total}B ≥ ${LIMIT}B"
  exit 1
fi
echo "UI BUDGET PASS: ${total}B < ${LIMIT}B（依赖只有 vue 本体，无组件库）"
