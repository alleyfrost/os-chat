#!/usr/bin/env bash
# M4h §5.5 隐私实测：把「分享内容不进日志」（§3.1 第一条纪律）从注释变成读数。
#
# 用法（跑在仓库根）：
#   bash scripts/m4/intake_privacy_probe.sh <日志文件> <sentinel> [固定事件名…]
#
# 两类判据，缺一不可：
#   ① sentinel 命中数必须 = 0 —— 那条串是取证时唯一一次跟着深链 / 托盘剪贴板进去的内容。
#      它在日志里出现一次就是泄漏（U113 文本、U114 冷启动、U118 剪贴板都带过它）。
#   ② 每个「固定事件名」命中数必须 ≥ 1 —— 这是**正对照**。没有它，①的 0 命中毫无意义：
#      进程没起来、日志没重定向、深链根本没进来，读出来的也是 0。① 只判「内容没进去」，
#      ② 判「那一发确实跑过这一道门」，两条同跑才是 §3.1 那句纪律的读数。
#      取哪些固定事件名由取证的人按当轮跑了哪几条腿传进来（desktop.rs 里的两份表：
#      INTAKE_IGNORED=「接入面没收下这一发」、CLIPBOARD_EMPTY=「桌面剪贴板是空的」）。
#
# 成功时只打 stdout；stdout 里只有计数与行号，**永远不含 sentinel 本身，也不含日志原文的任何一行**——
# 这个脚本判的就是「内容会不会进日志」，它自己不能成为那条泄漏路径（归档里抄的是它的读数）。
# 失败时同理：给行号，让取证的人自己去本地那份日志里核对，脚本不搬运内容。
#
# 口径来源（不是猜的）：桌面 release 默认 filter 是裸 "warn"（crates/app/src/lib.rs:41），
# 两条固定事件名都是 tracing::warn!，所以不 RUST_LOG=debug 也读得到；取证时把 stderr 重定向进文件：
#   open target/release/bundle/macos/oschat.app --stderr /tmp/m4h-app.log
set -euo pipefail

if [ "$#" -lt 2 ]; then
  echo "用法：bash scripts/m4/intake_privacy_probe.sh <日志文件> <sentinel> [固定事件名…]" >&2
  exit 2
fi

LOG=$1
SENTINEL=$2
shift 2

test -f "$LOG" || { echo "日志不在位：$LOG——先按脚本头那句 open --stderr 收集，再跑这一发"; exit 1; }
LINES=$(wc -l < "$LOG" | tr -d ' ')
test "$LINES" -gt 0 || { echo "日志是空的（$LOG）：这一发没有取证载体，0 命中不代表隐私——是 app 没被跑起来"; exit 1; }

fail=0

# —— ① sentinel 必须 0 命中 ——
# grep -c 直接读文件（不经管道），所以没有 `strings | grep -q` 那类 SIGPIPE 假红；
# `|| true` 是必须的：无命中时 grep 自己非零退出，pipefail/errexit 下会先掐掉赋值那行。
SENT_HITS=$(grep -cF -- "$SENTINEL" "$LOG" || true)
if [ "${SENT_HITS:-0}" -gt 0 ]; then
  # 只报行号。行号不泄露内容，内容留在本机那份日志里。
  echo "① 红：sentinel 在日志里命中 $SENT_HITS 次，行号如下（本脚本不打印任何日志原文）："
  grep -nF -- "$SENTINEL" "$LOG" | cut -d: -f1
  fail=1
else
  echo "① sentinel 命中 0 次（日志 $LINES 行）——接入面没把内容写进日志"
fi

# —— ② 正对照：固定事件名每条至少一次 ——
if [ "$#" -eq 0 ]; then
  echo "② 没传固定事件名：本轮只判了「内容没进去」，没判「那一发确实跑过」。至少传一条（脚本头列了两条）。"
  fail=1
fi
for NAME in "$@"; do
  HITS=$(grep -cF -- "$NAME" "$LOG" || true)
  if [ "${HITS:-0}" -eq 0 ]; then
    echo "② 红：固定事件名「${NAME}」在日志里 0 命中——没有正对照，①那个 0 只能读成「那一发没跑过」"
    fail=1
  else
    echo "② 固定事件名「${NAME}」命中 $HITS 次（这一发确实过了交付门）"
  fi
done

if [ "$fail" -ne 0 ]; then
  echo "隐私实测没过——把上面的计数与行号抄进归档，再回源码找那条把内容写进日志的语句（不要 cat 日志）。"
  exit 1
fi
echo "M4h PRIVACY PROBE PASS: 内容 0 命中且每一腿都有固定事件名做正对照"
