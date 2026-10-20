#!/usr/bin/env bash
# M5 集成门：五步串行，任何一步红即非零退出（顺序即口径，先测试后构建、先 debug 后 release）。
#   ① cargo test --workspace      —— Rust 全仓（LAN 协议回环在 lan:: 的 32 条里已覆盖；
#                                    M4s 起还含钉版漂移门 tests/dep_pin.rs 的 7 条——六处 easytier 书写点必须同数）
#   ② npm test --prefix crates/app/ui —— node --test 纯状态层（361 条）
#   ③ npm run build               —— Vite 产物落 dist/
#   ④ bash scripts/m2/ui_budget.sh —— gzip 体积门复量（<200KB，M2 同口径同脚本，不另立预算）
#   ⑤ cargo build --release -p app --features custom-protocol —— 发布形态编译
#      （custom-protocol 是肉眼门定版前提：不带它 dist 走 dev 路径，release 起来读不到前端）
#
# 为什么没有「双设备真机 LAN 回环」这一步：发现/直发要两台同网段实机，CI 与本机单进程都造不出
# 那个拓扑——它归 docs/superpowers/m5-acceptance.md 的 U37–U47 人工清单（tcpdump 静默门 U45 也在里
# 面）。本脚本只当「红得快」的自动门，不当验收。
#
# 跑法：bash scripts/m5/lan_e2e.sh（仓库根）
set -euo pipefail
cd "$(dirname "$0")/../.."

step() { echo; echo "== $*"; }

step "① cargo test --workspace"
cargo test --workspace

step "② node --test（前端纯状态层）"
npm test --prefix crates/app/ui

step "③ vite build"
npm run build --prefix crates/app/ui

step "④ gzip 体积门（复用 M2 的 G-UI）"
bash scripts/m2/ui_budget.sh

step "⑤ release 构建（custom-protocol）"
cargo build --release -p app --features custom-protocol

echo
echo "M5 LAN_E2E PASS: 五步全绿"
