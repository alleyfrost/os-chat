#!/usr/bin/env bash
# M2 本地主验收：七条硬门 G1–G7。
#   G8 = scripts/m2/cross_check.sh（Task 12）；G9 = cargo test --workspace（本任务 Step 3 先跑）；
#   1GB 手动档 + VPS 公网复跑 = Task 14 的验收文档，不在本脚本里。
#
# 拓扑：hub(probe bin, 宿主 11010) + intro-svc(宿主 17540, 临时 SQLite) + 三台设备。
#   A=dev-1/MBA、B=dev-2/Studio 常驻 serve --share；C=dev-3/Box 只 join，直到 G5 才 serve——
#   它就是 spec 里那台离线陪衬，G6 的部分送达与 G5 的上线补达全靠它成立。
#   A/B/C 均经 hub 中转（physical_listener=None，同 M1）；控制面 7442、分享面 7443 都 bind 在虚 IP 上。
#
# 宿主端口预检只管 11010/17540：**绝不 lsof 预检 7442/7443**——同机三实例各自绑 10.77.0.x:7442/7443，
#   宿主从来没占用过，预检它们等于把本脚本自己拒跑。
#
# 次序钉死（顺序本身是验收标准，不许调换）：create(A) → join(B) → refresh → join(C) → 起 A/B serve。
#   serve 首拉名单即含 dev-2/dev-3（roster 60s 轮询无生产唤醒路径，M1 Task 8 评审 I-③）；
#   若 C 在 A serve 之后才 join，G6 的 `send all` 当轮展不出 dev-3 行 → G6/G5 结构性做不到。
#
# 判据机制（G3/G4 为什么读 OUT 行第 7 列）：
#   `OUT <id> <target> <state> <attempts> <token|-> <sent|->` 的 sent 是**绝对文件偏移**——
#   Task 6 stream_file 打 progress(offset + sent)，Task 7 publish_progress 原样广播，Task 10 原样落行。
#   取 kill 前 serve_a.log 的行号为界，只看界之后的 sending 行的最小 sent：
#     G3 续传 ⇒ 该值 ≈ tmp 前缀（远大于 1MiB）；G4 整传 ⇒ 该值 = 4×64KiB = 256KiB。
#   G4 的确定性来自「篡改后把 tmp 补齐到恰好等于 total」：offset==total ⇒ 那次 attempt 一字节不发
#   （也就没有任何进度回调）⇒ 直接 checksum 失配删 tmp ⇒ 整传重传的第一个回调必然在 256KiB。
#   不靠轮询采样、不靠吞吐——这是它能当门而不是当 INFO 的前提。
#
# 快参数注入（只注入超时，常量单点不动）：OSNET_HB_TICK_MS=200（tick×miss3=600ms，M1 同法）
#   + OSSHARE_WRITE_TIMEOUT_MS=2000 / OSSHARE_IDLE_TIMEOUT_MS=2000。生产默认 10s/30s/5s 由 Task 4 单测钉死；
#   DIAL 不注入（回环 5s 足够，且它不是任何门的瓶颈）。
#
# 自清扫：trap 只 kill 本脚本亲自启动的 PID；开跑前 lsof 预检宿主口 + df 预检磁盘 ≥3.5GiB；
#   收尾 pgrep 复核零残留。任一断言红：非零退出 + dump 全部子进程日志尾部 + 每个已入队 id 的 OUT 行。
#
# 相对 plan brief 的十处订正（都是装配/时序/口径修正，门序与判据一字未动；唯一动过的阈值是
#   ⑩ 的 G3/G4 送达时间窗，为什么它算「诚实预算」而非「放宽门」见 ⑩ 段）：
#   ① 磁盘预检测 df -kP "$D" 而不是 df -kP . —— 本轮 1.8GB 源文件/blob/tmp 全落在 mktemp 目录，
#      量仓库卷的可用量会的的确确量错文件系统（阈值与文案不变）。
#   ② cleanup 的 rm -rf 加 [ -n "$D" ] && [ -d "$D" ] 守卫 —— mktemp 万一失败，空串绝不能当路径；
#      M1 在这里踩过未加引号的 rm -rf $D。
#   ③ 每处 sha256 比对（G2/G2rev/G3/G4）先断言源哈希非空 —— hash_file 按契约「只在命令替换里用、
#      自身不 fail」，hash 工具缺失时两个哈希都是空串，[ "$SRC" = "$BLOB" ] 会空过＝门不存在。
#   ④ G5 的 pass 行指针指向代码而不是 plan 小节：crates/osctl/src/run.rs 的 PeerEvent::Online 分支
#      （首冲 + 2s 二次冲刷）。错指针比没指针更坏。
#   ⑤ osctl send 的文件路径是**位置参数**（main.rs Send.path 无 #[arg(long)]，Usage: send [OPTIONS]
#      <TARGET> [PATH]），brief 原文的 `--path` 会被 clap 以「unexpected argument」拒收；
#      带 --path 的是 inbox。此处按实际 CLI 面传位置参数。
#   ⑥ 入网加一步 owner `osctl code refresh`：匹配码是一次性的（首次 redeem 置 code_state='used'，
#      crates/intro-svc/src/api.rs:246，由 tests/circles.rs:150 钉死），brief 原文「B、C 共用一张码」
#      实跑必然 410 code_used。refresh 是 owner 重签发（api.rs:319 明确无状态门禁，M1 VPS 文档 §6.2
#      第 2 行同法），次序不变量「C 在任何 serve 之前进名单」原样保留。
#   ⑦ create/join/refresh 三行补 `|| fail`：第一遍实跑里 join 非零退出被 set -e 直接吞掉，
#      现象是「脚本自己没了」而不是「哪条门红」——正是 brief 注意 3 要避免的形态。纯诊断加固，
#      不改变任何判据；三条命令的 stdout 重定向与契约行断言逐字保留。
#
# 竞态订正（⑧，第一遍实跑 G1 红的真因，不是缺陷）：接收端**当时**先写 Ack 再 publish_new——
#   文本臂 ack → publish_new；文件臂在 receive_file 里写成功 ack、调用方才 publish_new（两臂现均已
#   改成「入库 → 发布 → 还格子 → 尽力而为写 Ack」，见 server.rs 模块头 §39.5）。于是发送端的
#   `RESULT/OUT delivered`（由 Ack 触发）**仍可能早于**接收端 serve 的 `RECV` 契约行。
#   brief 把 RECV 写成即刻 grep 的断言 = 拿一次瞬时读去断一个
#   跨进程的异步行，实跑必红（第二遍复跑同样红）。修法是把 brief 自己已有的有界等待
#   （wait_for/wait_out，本来就用在同一份脚本的 OUT 行上）用到 RECV 行上：
#   判据、列格式、正则、门序一字不改，只把「瞬时读」换成「≤20s 内读到」。
#   反面同治：G3/G4 的 recv_lines 跨三世代求和之前先等 ≥1 行落地，再留 2s 落定期复核 ==1
#   ——落定期只可能让「重复入库」更容易被抓到，不会放过它。
#
# 列位订正（⑨，发现 C 产品修复后的复跑在 blob_of 红的真因）：brief 的 blob_of 取 awk 第 2 列，
#   但产品契约行是 `BLOB <id> <绝对路径>`——share.rs:334 blob_line 的 format!("BLOB {id} {}")，
#   模块头 :17 与单测 :531 都钉死这一形状，第 2 列是 id、第 3 列才是路径。取 $2 后
#   `[ -f "$BLOB_PATH" ]` 拿 id 当路径，必然恒假 ⇒ G2/G2rev/G3/G4 的 blob 断言全体做不到。
#   改为取 $3；判据（在盘、blobs/<id>/<name> 布局、sha256）一字未动。
#
# 送达窗订正（⑩，两次整脚本实跑同点红的真因——G3 的 180s 窗被 ≈2.2MB/s 的整程速率击穿）：
#   红点不在判据链上。界后 OUT 序列自证续传正确（首个 sending sent = tmp 前缀+256KiB，此后单调不回卷），
#   红的只有时间预算：180s 内推进 ~399MB。同形态的干净双实例最小复跑（fresh 目录、无 G1/G2 前序 bulk IO）
#   504MB 续传 3.05s（≈165MB/s，与 M0 双进程基线 184.5MB/s 同量级）⇒ 差异在「本轮此前已写过
#   G2 的 320MB + G3 自己的 512MB dd」这台机器的脏页回写/索引负载上，不在续传机制上。
#   brief 自带的每字节预算本就不一致：G2 是 256MB/600s（2.34s/MB），G3 是 504MB/180s（0.36s/MB），
#   相差 6.5×。修法=把 G3/G4 的送达窗按每 MB 单一常数（`DELIVERY_SEC_PER_MB`）算，取 G2 口径的 ~1.7×
#   余量；判据三件套（界后 min sent、sha256 全量一致、RECV 单行 + tmp 已删）**一字未动**，
#   文件 MB 数一字未动。窗只是「诚实的预算」，慢这件事由新增的 `G3/G4 INFO: 送达耗时…` 行如实进 stdout，
#   而不是靠一个刚好卡在临界值的窗把它变成红——门住机制，读数暴露速率。
#   反面约束：窗不作用于 G4 的整传判据（min < 1MiB 是位置判据，与速率无关）。
set -euo pipefail
cd "$(dirname "$0")/../.."
ROOT=$PWD
BIN=$ROOT/target/release
PBIN=$ROOT/probe/target/release

HUB_PORT=11010
SVC_PORT=17540

RSS_LIMIT_KB=46080          # G7 ≤45MB/实例（ps -o rss= 单位 KB）
KILL_AT_KB=8192             # G3/G4：B 侧 tmp 过 8MiB 才 kill——「半截」必须是真实存在的字节
FLUSH_SLACK=2097152         # G3 下界余量：A 的 sent 是「已写入 socket」，可能领先对端落盘的 tmp 一截缓冲
WHOLE_RESTART_MAX=1048576   # 1MiB：整传第一个 sending 行=256KiB、续传第一个≥8MiB，两侧各留 4× 余量
G2_MB=256
G2REV_MB=64
G3_MB=512
G4_MB=64
# ⑩：G3/G4 送达窗 = 文件 MB × DELIVERY_SEC_PER_MB。取 4 的依据=同脚本 G2 的每 MB 口径
#   （600s/256MB=2.34s/MB）乘 ~1.7× 余量，覆盖两次整程实跑实测的最慢速率（≈2.2MB/s ⇒ 0.45s/MB）
#   约 8.8×；干净双实例复跑的 165MB/s 用不完它的 1%。G4 另含失配后那次整传（同量字节），4× 余量照样够。
DELIVERY_SEC_PER_MB=4
G3_WINDOW=$(( G3_MB * DELIVERY_SEC_PER_MB ))   # 2048s
G4_WINDOW=$(( G4_MB * DELIVERY_SEC_PER_MB ))   # 256s
# I-2：长窗（G3 的 2048s）光靠窗本身判不出「卡死」——真卡死的传输要烧满整个窗才红。
#   加一条**有界沉默**判据：`OUT` 进度行每 256KiB 一条（Task 6 PROGRESS_EVERY_CHUNKS=4 ×
#   MAX_CHUNK=64KiB），本机实测最慢 ≈2.1MB/s ⇒ 一条 ≈0.12s；重启路径含 wait_for 30 SHARE ready
#   且退避兜底 30s（实测 kill→重启后首条进度 1.28s）。90s 覆盖 30s+30s 还有 30× 余量，
#   90s 内一行新进度都没有只能是卡死，不是窗不够。判据是「有没有在动」，与速率无关。
PROGRESS_SILENT_SEC=90
DISK_MIN_KB=3670016         # 3.5GiB：896MiB 源文件 + 同量 blob + tmp 余量
# 反向指路：下面注入的 2000/2000ms 只为本脚本的三门服务（窗短才测得到超时分支），
#   1GB 档与 VPS 公网复跑档必须用生产默认（写 10s / idle 30s），见
#   docs/superpowers/m2-share-acceptance.md §4/§5——把这里放宽等于让 G3/G4 空转。
SERVE_ENV=(OSNET_HB_TICK_MS=200 OSSHARE_WRITE_TIMEOUT_MS=2000 OSSHARE_IDLE_TIMEOUT_MS=2000)

D=$(mktemp -d)
HUB=""; SVC=""; A=""; B=""; B2=""; B3=""; C=""
IDS=""; GATES=""; ID=""; BLOB_PATH=""; MIN_SENT=""
reap() { [ -n "$1" ] || return 0; kill "$1" 2>/dev/null || true; wait "$1" 2>/dev/null || true; }
# 订正②：$D 为空或不存在时绝不 rm -rf（mktemp 失败 ⇒ 空串不是路径）。
cleanup() {
  for p in "$C" "$B3" "$B2" "$B" "$A" "$SVC" "$HUB"; do reap "$p"; done
  [ -n "$D" ] && [ -d "$D" ] && rm -rf "$D"
}
trap cleanup EXIT

fail() {
  echo "INTEGRATION FAIL: $*" >&2
  # create.log / refresh.log 故意不 dump——里面是未兑换的匹配码，归档的是原始 stdout。
  for f in hub.log intro.log join_b.log join_c.log \
           serve_a.log serve_b.log serve_b2.log serve_b3.log serve_c.log \
           g1a.log g1a.err g1b.log g1b.err g1a_inbox.log g1a_path.log \
           g2.log g2rev.log g3.log g4.log g6.log g5_inbox.log; do
    if [ -s "$D/$f" ]; then
      echo "----- $f (tail 20) -----" >&2
      tail -20 "$D/$f" >&2 || true
    fi
  done
  for id in $IDS; do
    echo "----- OUT 行全量（id=$id）-----" >&2
    grep -h -- "^OUT $id " "$D"/serve_*.log >&2 || true
  done
  exit 1
}

wait_for() { # wait_for <max秒> <文件名> <ERE> <描述>：轮询等契约行，超时即 fail
  local max=$1 f=$2 pat=$3 desc=$4 end=$((SECONDS + $1))
  while [ "$SECONDS" -lt "$end" ]; do
    grep -qE -- "$pat" "$D/$f" 2>/dev/null && return 0
    sleep 0.2
  done
  fail "$desc —— ${max}s 内未找到 [$pat]"
}

wait_out() { # wait_out <serve日志> <id> <target> <state> <max秒> <描述>
  local log=$1 id=$2 tg=$3 st=$4 max=$5 desc=$6
  wait_for "$max" "$log" "^OUT $id $tg $st " "$desc"
}

# I-2：长窗版的 wait_out——多一条「进度沉默即卡死」的有界判据。
#   判据是「这条 id target 的 OUT 行数还在不在动」，与速率无关：
#     · 进度行每 256KiB 一条（PROGRESS_EVERY_CHUNKS=4 × MAX_CHUNK=64KiB，Task 6），
#       本机实测最慢 ≈2.1MB/s ⇒ 一条 ≈0.12s；
#     · 从 kill -9 到重启后首条进度行实测 1.28s，而重启路径含 wait_for 30 SHARE ready，
#       拨号失败后的退避兜底是 30s（backoff() 首轮 = 30×2^0）；
#   ⇒ 在传（最后一行是 sending）时 90s 没有新的 id/target 行只可能是传输卡死，不是窗不够。
#   不许改成时间戳判据或吞吐阈值——那会把「在不在动」换成「快不快」，等于换判据。
#
# I-2 修订（run3/run4 的 G4 假红逼出；判据与送达窗一字未动）：沉默预算必须跟着
#   「下一次 OUT 行的合法间隔」走，否则就是把调度器的正常退避判成卡死。
#     · 最后一行是 sending ⇒ 传输在飞，进度回调每 256KiB 一条，SILENT 无新行＝真卡死；
#     · 最后一行是 queued N ⇒ 该 id/target 刚失败，下一次事件要等 outbox.rs:77
#       backoff(N)=min(30×2^(N-1),600) 秒（N=3 是 120s、N=4 是 240s）才会再来一行。
#   用固定的 90s 去断第二种，任何失败三次以上的传输都会被抢跑判红——run3/run4 的 G4
#   正是死在这里（界后 `queued 1 write-timeout` → `queued 2 busy` → `queued 3 busy`，
#   第 4 次按退避要等 120s，而 90s 沉默规则先判了「卡死」）。
#   本轮抬的只是「什么算异常沉默」；送达窗 max、判据三件套、文件大小、门序都不动，
#   失败与慢仍由窗和 `OUT INFO` / `G* INFO` 行如实暴露。
silence_budget() { # silence_budget <serve日志> <id> <target> <默认沉默秒> → 允许的最大沉默秒
  local log=$1 id=$2 tg=$3 def=$4 last state tries gap
  last=$(grep -E -- "^OUT $id $tg " "$D/$log" 2>/dev/null | tail -1 || true)
  [ -n "$last" ] || { echo "$def"; return 0; }
  read -r _ _ _ state tries _ <<<"$last" || true
  [ "$state" = "queued" ] || { echo "$def"; return 0; }
  case "$tries" in ''|*[!0-9]*) echo "$def"; return 0 ;; esac
  [ "$tries" -ge 1 ] || { echo "$def"; return 0; }
  if [ "$tries" -gt 6 ]; then tries=6; fi     # 30×2^5=960 已被 600 封顶，防左移溢出
  gap=$(( 30 * (1 << (tries - 1)) ))          # 与 crates/osshare/src/outbox.rs:77 backoff() 同式
  if [ "$gap" -gt 600 ]; then gap=600; fi
  echo $(( gap + def ))
  return 0
}
wait_out_live() { # wait_out_live <serve日志> <id> <target> <state> <max秒> <沉默秒> <描述>
  local log=$1 id=$2 tg=$3 st=$4 max=$5 SILENT=$6 desc=$7
  local pat="^OUT $id $tg $st " end=$((SECONDS + max))
  local n prev=-1 last_change=$SECONDS budget=$SILENT last
  while [ "$SECONDS" -lt "$end" ]; do
    # state 行出现即成功，与 wait_out 同一条 ERE、同一个语义。
    grep -qE -- "$pat" "$D/$log" 2>/dev/null && return 0
    n=$(grep -cE -- "^OUT $id $tg " "$D/$log" 2>/dev/null || true)
    n=${n:-0}
    if [ "$n" != "$prev" ]; then
      prev=$n; last_change=$SECONDS
      budget=$(silence_budget "$log" "$id" "$tg" "$SILENT")
      if [ "$budget" != "$SILENT" ]; then
        echo "OUT INFO: $id $tg 在等退避 ⇒ 沉默预算 ${budget}s（送达窗 ${max}s 不变）"
      fi
    fi
    # 末行只在判死的那一刻取——每次循环都 tail 一遍日志是白送的开销，而这条路径一轮最多走一次。
    if ! [ "$((SECONDS - last_change))" -lt "$budget" ]; then
      last=$(grep -E -- "^OUT $id $tg " "$D/$log" 2>/dev/null | tail -1 || true)
      fail "$desc —— 该 id/target 的 OUT 行沉默 ${budget}s（最后读数 ${n} 行，末行：${last:-无}）：卡死或退避阶梯超出诚实预算，不是窗不够"
    fi
    sleep 0.2
  done
  fail "$desc —— ${max}s 内未找到 [$pat]"
}

# I-1：G5 判别窗干净性（两处检查点共用一条文案，避免漂移）。
#   原点是 T_Q（dev-3 首次拨号失败落 queued 行的时刻＝next_retry_at 的起算点，退避 30s）。
#   取 25 的理由：退避是 30s，留 5s 抖动余量 ⇒ 距 T_Q 25s 之内送达**只可能**是事件驱动
#   （PeerEvent::Online → wake_host → outbox_list 绕过 next_retry_at，见 outbox.rs:299-310）。
#   ≥25s 时窗与退避到期重叠，delivered 无法区分两者——门拒绝判定（不是判红），复跑即可。
g5_window_clean() { # g5_window_clean <距 T_Q 的秒读数>
  [ "$1" -lt 25 ] || fail "G5 判别窗不干净：距首次拨号失败已 $1s（≥25s，退避 30s 已逼近/到期），此时 delivered 无法区分事件驱动与退避——门拒绝判定，请复跑"
}

# 订正⑧：RECV 行是**接收端 serve** 的 stdout，而发送端的 delivered 由 Ack 触发，
# 当时两臂都是 Ack 先于 publish_new（§39.5 已改成「发布 → 还格子 → 尽力而为写 Ack」），
# 而 RECV 行落在另一个进程的 stdout 上 ⇒ delivered 与 RECV 不作序判，只用有界等待读。
# 用与本脚本 OUT 行同一套有界等待读它；20s 相对真实的亚毫秒级竞态是 4 个数量级的余量。
RECV_WAIT=20
wait_recv() { # wait_recv <serve日志> <ERE> <描述>
  wait_for "$RECV_WAIT" "$1" "$2" "$3"
}

wait_recv_landed() { # wait_recv_landed <id> <门名>：跨三个 B 世代等到 ≥1 条 RECV，再留 2s 落定期
  local id=$1 gate=$2 n=0 end=$((SECONDS + RECV_WAIT))
  while :; do
    n=$(recv_lines "$id")
    [ "$n" -ge 1 ] && break
    [ "$SECONDS" -lt "$end" ] \
      || fail "$gate ${RECV_WAIT}s 内 B 侧没有任何 RECV 行——Ack 已回而事件未落地，Task 10 的订阅链断了"
    sleep 0.2
  done
  sleep 2   # 落定期：第二条（重复入库的）RECV 只会在这之后到，等它只会让 ==1 更严不会更松
}

pass() { # pass <门> <读数>：进收尾清单 + 立即可 grep 的 PASS 行
  GATES="$GATES $1"
  echo "GATE $1 PASS: $2"
}

do_send() { # do_send <日志名> <数据目录> <target> <等待秒> <来源参数…> → 全局 ID
  local log=$1 dir=$2 target=$3 wait=$4; shift 4
  OSCHAT_DATA_DIR="$dir" "$BIN/osctl" send "$target" "$@" --wait "$wait" \
    >"$D/$log" 2>"$D/$log.err" \
    || fail "send $* → $target 非零退出：$(cat "$D/$log" "$D/$log.err" 2>/dev/null)"
  ID=$(awk '$1=="QUEUED"{print $2}' "$D/$log")
  [ -n "$ID" ] || fail "$log 没有 QUEUED 行，id 无从取得"
  IDS="$IDS $ID"
}

tmp_kb() { # tmp_kb <数据目录> <id> → tmp .part 的 KiB（不存在=0）
  local f="$1/tmp/$2.part" n=0
  # I-3：[ -f ] 与 wc 之间有竞态——接收端刚 rename 走时 wc -c 读不到文件会非零退出，
  #   set -euo pipefail 下这条赋值行会当场无声终止脚本（brief 注意 3 / 报告发现 A 同一形态）。
  #   补 || true 让读数留空（下面按 0 算），判据仍由调用方的有界轮询来判。
  [ -f "$f" ] && n=$(wc -c <"$f" | tr -d ' ' || true)
  echo "$((n / 1024))"
}

hash_file() { # hash_file <path> → sha256 hex（GNU/BSD 两形态；只允许在命令替换里调用，自身不 fail）
  if command -v sha256sum >/dev/null 2>&1; then sha256sum -- "$1" | cut -d' ' -f1
  else shasum -a 256 -- "$1" | cut -d' ' -f1; fi
}

# 订正③：比对之前必须确认「真的取到了哈希」——空串==空串会让门静默恒真。
require_sha() { # require_sha <门名> <hash>
  [ -n "$2" ] || fail "$1 取不到 sha256——hash 工具缺失，比对无从成立"
}

blob_of() { # blob_of <数据目录> <id> <门名> → 全局 BLOB_PATH（`inbox --path` 的 BLOB 行；顺带证明 blob 存在）
  local dir=$1 id=$2 gate=$3
  BLOB_PATH=$(OSCHAT_DATA_DIR="$dir" "$BIN/osctl" inbox --path "$id" 2>/dev/null \
    | awk '$1=="BLOB"{print $3}' || true)
  [ -n "$BLOB_PATH" ] && [ -f "$BLOB_PATH" ] || fail "$gate 取不到 blob 绝对路径（id=$id dir=$dir）"
}

recv_lines() { # recv_lines <id> → 三个 B 世代的 RECV 行数（G3/G4 断言=1：半截没入库、整传重发没重复入库）
  local n=0 f
  for f in serve_b.log serve_b2.log serve_b3.log; do
    if [ -s "$D/$f" ]; then n=$((n + $(grep -cE "^RECV [0-9]+ $1 " "$D/$f" || true))); fi
  done
  echo "$n"
}

min_sent_after() { # min_sent_after <serve日志> <id> <target> <界行号> → 界之后 sending 行的最小 sent（无则空串）
  awk -v id="$2" -v tg="$3" -v n="$4" '
    FNR <= n { next }
    # $7 != "-" 是必需守卫：awk 把 "-" 当 0 参与数值比较，会凭空造出「从 0 重传」的读数
    $1 == "OUT" && $2 == id && $3 == tg && $4 == "sending" && $7 != "-" {
      if (m == "" || $7 + 0 < m) m = $7 + 0
    }
    END { print m }
  ' "$D/$1" || true
}

# ---- 0) 预检 + 构建 ----
for p in "$HUB_PORT" "$SVC_PORT"; do
  if lsof -nP -iTCP:"$p" -sTCP:LISTEN >/dev/null 2>&1; then
    fail "宿主端口 $p 已 LISTEN，拒绝开跑（7442/7443 故意不预检，理由见文件头）"
  fi
done
FREE_KB=$(df -kP "$D" | awk 'NR==2{print $4}')   # 订正①：用量错文件系统的 `df .` 换成本轮真正落盘的 $D
[ "${FREE_KB:-0}" -ge "$DISK_MIN_KB" ] || fail "磁盘可用不足 3.5GiB（${FREE_KB}KB）——本轮源文件 896MiB 加同量 blob"

cargo build -q --release -p intro-svc -p osctl
cargo build -q --release --manifest-path probe/Cargo.toml --bins

"$PBIN/hub" --role hub >"$D/hub.log" 2>&1 & HUB=$!
wait_for 10 hub.log '\[hub\] instance running' "hub 未就绪"
INTRO_BOOTSTRAP_PEERS=tcp://127.0.0.1:$HUB_PORT INTRO_URL=http://127.0.0.1:$SVC_PORT \
  "$BIN/intro-svc" --bind 127.0.0.1:$SVC_PORT --db "$D/intro.sqlite" >"$D/intro.log" 2>&1 & SVC=$!
wait_for 10 intro.log 'intro-svc listening' "intro-svc 未就绪"

# ---- 入网：create(A) → join(B) → code refresh(A) → join(C)（次序见文件头）----
# 订正⑥（装配真相）：匹配码是**一次性**的——首次 redeem 就把 code_state 置 'used'
# （crates/intro-svc/src/api.rs:246，语义由 tests/circles.rs:150 钉死），所以 brief 原文的
# 「B、C 共用同一张码」在实装上必然是 410 code_used（第一遍实跑就是这么死的，见报告）。
# 加设备的正解是 owner 重签发：`osctl code refresh` 明确允许从 used/expired 再武装
# （api.rs:319-321 owner_for_code 不带状态门禁），docs/superpowers/m1-deploy-vps.md §6.2 第 2 行
# 早在 M1 就用过同一条路径。次序不变量（C 在任何 serve 之前入名单）一个字没动。
env OSCHAT_DATA_DIR="$D/a" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  "$BIN/osctl" create --name MBA >"$D/create.log" \
  || fail "create 非零退出（stderr 见上方）：$(cat "$D/create.log")"
CODE=$(awk '/code:/{print $2}' "$D/create.log")
[ -n "$CODE" ] || fail "未取得匹配码（见 create.log）"
env OSCHAT_DATA_DIR="$D/b" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  "$BIN/osctl" join "$CODE" --name Studio >"$D/join_b.log" \
  || fail "join B 非零退出：$(cat "$D/join_b.log")"
grep -qE '^joined as dev-2 10\.77\.' "$D/join_b.log" || fail "join B 契约行不符：$(cat "$D/join_b.log")"
# 匹配码是加入凭据：fail 文案只指文件名，不把新码 echo 进 stdout/stderr（Task 14 归档的是原始 stdout）。
env OSCHAT_DATA_DIR="$D/a" "$BIN/osctl" code refresh >"$D/refresh.log" \
  || fail "code refresh 非零退出（第二张码无从签出，C 进不了名单）——refresh 只有 owner dev-1 的 token 能调，且 intro-svc 必须可达；新码按卫生口径不落日志"
CODE=$(awk '/code:/{print $2}' "$D/refresh.log")
[ -n "$CODE" ] || fail "refresh 未给出新码——refresh 只有 owner dev-1 的 token 能调，且 intro-svc 必须可达；新码按卫生口径不落日志"
env OSCHAT_DATA_DIR="$D/c" OSCHAT_INTRO_URL="http://127.0.0.1:$SVC_PORT" \
  "$BIN/osctl" join "$CODE" --name Box >"$D/join_c.log" \
  || fail "join C 非零退出：$(cat "$D/join_c.log")"
grep -qE '^joined as dev-3 10\.77\.' "$D/join_c.log" || fail "join C 契约行不符：$(cat "$D/join_c.log")"

env "${SERVE_ENV[@]}" OSCHAT_DATA_DIR="$D/a" "$BIN/osctl" serve --share >"$D/serve_a.log" 2>&1 & A=$!
env "${SERVE_ENV[@]}" OSCHAT_DATA_DIR="$D/b" "$BIN/osctl" serve --share >"$D/serve_b.log" 2>&1 & B=$!
wait_for 30 serve_a.log 'SHARE ready port=7443' "A 的分享面未就绪（Task 10 的 wait_ready 没起作用？）"
wait_for 30 serve_b.log 'SHARE ready port=7443' "B 的分享面未就绪"
# M-4：这里原来还查 serve_c.log——那段循环跑在 C 还没起的时候，文件恒不存在＝死码。
#   删掉空转的那一项，C 侧同形断言搬到 G5 里 SHARE ready 之后（判据与文案未动）。
for f in serve_a.log serve_b.log; do
  if grep -q 'STORE recovered' "$D/$f" 2>/dev/null; then
    fail "$f 出现 STORE recovered——全新临时目录不该有恢复，先查 Task 3 的 Store::open"
  fi
done

# ---- 前置：双向在线 ≤30s（同 M1 断言 1，是 G1 的起跑线而不是独立门）----
t=$SECONDS; ok_a=0; ok_b=0
while :; do
  if [ "$ok_a" -eq 0 ] && grep -qE '^EVENT [0-9]+ dev-2 online$' "$D/serve_a.log"; then ok_a=1; fi
  if [ "$ok_b" -eq 0 ] && grep -qE '^EVENT [0-9]+ dev-1 online$' "$D/serve_b.log"; then ok_b=1; fi
  [ "$ok_a" -eq 1 ] && [ "$ok_b" -eq 1 ] && break
  [ "$SECONDS" -lt $((t + 30)) ] || fail "前置：30s 内未双向在线（A 见 dev-2=$ok_a，B 见 dev-1=$ok_b）"
  sleep 0.2
done
echo "前置 OK: 双向在线 $((SECONDS - t))s + 双侧 SHARE ready"

# ---- G1 文本互发（双向；RESULT / RECV / inbox 三处同一 id）----
G1_TXT="g1-hello-from-A"; G1_LEN=${#G1_TXT}
do_send g1a.log "$D/a" dev-2 30 --text "$G1_TXT"
ID_G1=$ID
grep -qE "^RESULT $ID_G1 dev-2 delivered 0 - $G1_LEN\$" "$D/g1a.log" \
  || fail "G1 A→B 无送达 RESULT 行（期望 sent=${G1_LEN}B）：$(cat "$D/g1a.log" "$D/g1a.err")"
wait_recv serve_b.log "^RECV [0-9]+ $ID_G1 text dev-1 $G1_LEN -\$" "G1 B 侧 RECV 行不符"
OSCHAT_DATA_DIR="$D/b" "$BIN/osctl" inbox --peer dev-1 >"$D/g1a_inbox.log" 2>&1 \
  || fail "G1 B 侧 inbox --peer dev-1 非零退出：$(cat "$D/g1a_inbox.log")"
grep -qE "^INBOX $ID_G1 text dev-1 $G1_LEN [0-9]+ false -\$" "$D/g1a_inbox.log" \
  || fail "G1 inbox 缺该文本行（NAME 列应为 -）：$(cat "$D/g1a_inbox.log")"
if OSCHAT_DATA_DIR="$D/b" "$BIN/osctl" inbox --path "$ID_G1" >"$D/g1a_path.log" 2>&1; then
  fail "G1 文本条目查附件路径本该非零退出，却返回 0"
fi
grep -qE '文本|没有附件' "$D/g1a_path.log" || fail "G1 文本条目查附件的人话文案缺失：$(cat "$D/g1a_path.log")"
G1B_TXT="g1-hello-from-B"; G1B_LEN=${#G1B_TXT}
do_send g1b.log "$D/b" dev-1 30 --text "$G1B_TXT"
grep -qE "^RESULT $ID dev-1 delivered 0 - $G1B_LEN\$" "$D/g1b.log" || fail "G1 B→A 无送达 RESULT 行"
wait_recv serve_a.log "^RECV [0-9]+ $ID text dev-2 $G1B_LEN -\$" "G1 A 侧 RECV 行不符"
pass G1 "双向文本互发：RESULT+RECV+inbox 同一 id，size ${G1_LEN}B/${G1B_LEN}B；文本 --path 非零退出且有人话文案"

# ---- G2 文件互发（脚本档 256MB；1GB 档在 Task 14 单跑，不进脚本理由=耗时）----
dd if=/dev/urandom of="$D/src_g2.bin" bs=1048576 count="$G2_MB" >/dev/null 2>&1 || fail "生成 G2 源文件失败"
G2_BYTES=$(( G2_MB * 1048576 ))
do_send g2.log "$D/a" dev-2 0 "$D/src_g2.bin"          # 订正⑤：send 的文件路径是位置参数
ID_G2=$ID
t2=$SECONDS
wait_out_live serve_a.log "$ID_G2" dev-2 delivered 600 "$PROGRESS_SILENT_SEC" "G2 A→B ${G2_MB}MB 未在 600s 内送达"
echo "G2 INFO: ${G2_MB}MB 送达耗时 $(( SECONDS - t2 ))s（窗 600s）——与 G3/G4 的 INFO 同批给 Task 14 做速率对照"
wait_recv serve_b.log "^RECV [0-9]+ $ID_G2 file dev-1 $G2_BYTES src_g2\.bin$" "G2 B 侧 RECV 行不符"
blob_of "$D/b" "$ID_G2" G2
case "$BLOB_PATH" in
  */blobs/"$ID_G2"/src_g2.bin) ;;
  *) fail "G2 blob 路径不合存储布局 blobs/<id>/<name>：$BLOB_PATH" ;;
esac
SRC_SHA=$(hash_file "$D/src_g2.bin"); BLOB_SHA=$(hash_file "$BLOB_PATH")
require_sha G2 "$SRC_SHA"; require_sha G2 "$BLOB_SHA"
[ "$SRC_SHA" = "$BLOB_SHA" ] || fail "G2 sha256 不一致：src=$SRC_SHA blob=$BLOB_SHA"
dd if=/dev/urandom of="$D/src_g2rev.bin" bs=1048576 count="$G2REV_MB" >/dev/null 2>&1 || fail "生成 G2 反向源文件失败"
do_send g2rev.log "$D/b" dev-1 0 "$D/src_g2rev.bin"    # 订正⑤
wait_out serve_b.log "$ID" dev-1 delivered 300 "G2 B→A ${G2REV_MB}MB 未在 300s 内送达"
blob_of "$D/a" "$ID" G2rev
SRC_SHA=$(hash_file "$D/src_g2rev.bin"); BLOB_SHA=$(hash_file "$BLOB_PATH")
require_sha G2rev "$SRC_SHA"; require_sha G2rev "$BLOB_SHA"
[ "$SRC_SHA" = "$BLOB_SHA" ] || fail "G2 反向 sha256 不一致：src=$SRC_SHA blob=$BLOB_SHA"
pass G2 "双向文件互发 ${G2_MB}MB/${G2REV_MB}MB，两侧 sha256 一致，blob 落 blobs/<id>/<name>"

# ---- G7 RSS（spec 采样点：双向在线 + 一次 256MB 传输之后；度量 release 二进制）----
for p in "$A" "$B"; do
  # I-3：ps 对已消失的 PID 非零退出——pipefail 下这条赋值行会当场无声杀掉脚本，
  #   紧跟的 [ -n "$RSS" ] || fail 就永远是死码。补 || true，把「进程不在了」交给断言判。
  RSS=$(ps -o rss= -p "$p" | tr -d ' ' || true)
  [ -n "$RSS" ] || fail "G7 进程 $p 不存在，无法测 RSS"
  echo "G7 INFO: pid=$p rss=${RSS}KB（门槛 ≤${RSS_LIMIT_KB}KB）"
  [ "$RSS" -le "$RSS_LIMIT_KB" ] || fail "G7 RSS 超门禁：pid=$p rss=${RSS}KB > ${RSS_LIMIT_KB}KB（真泄漏信号，不重试）"
done
pass G7 "双 serve（含分享面）RSS 均 ≤45MB/实例"

# ---- G3 断点续传（512MB：mid-flight 杀接收端 → 重启 → 从 tmp 前缀续起）----
dd if=/dev/urandom of="$D/src_g3.bin" bs=1048576 count="$G3_MB" >/dev/null 2>&1 || fail "生成 G3 源文件失败"
do_send g3.log "$D/a" dev-2 0 "$D/src_g3.bin"          # 订正⑤
ID_G3=$ID
end=$((SECONDS + 120)); KB=0
while :; do
  KB=$(tmp_kb "$D/b" "$ID_G3")
  [ "$KB" -ge "$KILL_AT_KB" ] && break
  [ "$SECONDS" -lt "$end" ] || fail "G3 120s 内 B 侧 tmp 未达 ${KILL_AT_KB}KB（最后 ${KB}KB）——「半截」必须真实存在"
  sleep 0.05
done
PREFIX_KB=$KB
BOUNDARY=$(wc -l <"$D/serve_a.log" | tr -d ' ')   # 界之前是断开前的 attempt，其进度不参与 min
kill -9 "$B"; reap "$B"
env "${SERVE_ENV[@]}" OSCHAT_DATA_DIR="$D/b" "$BIN/osctl" serve --share >"$D/serve_b2.log" 2>&1 & B2=$!
wait_for 30 serve_b2.log 'SHARE ready port=7443' "G3 B 重启后分享面未就绪"
t3=$SECONDS
wait_out_live serve_a.log "$ID_G3" dev-2 delivered "$G3_WINDOW" "$PROGRESS_SILENT_SEC" \
  "G3 续传未在 ${G3_WINDOW}s 内送达（$(( G3_MB - PREFIX_KB / 1024 ))MB 待续，窗按 ⑩ 的每 MB 口径算）"
G3_SECS=$(( SECONDS - t3 ))
echo "G3 INFO: 送达耗时 ${G3_SECS}s（窗 ${G3_WINDOW}s；前缀 ${PREFIX_KB}KB 后续传 ≈$(( G3_MB - PREFIX_KB / 1024 ))MB）"
MIN_SENT=$(min_sent_after serve_a.log "$ID_G3" dev-2 "$BOUNDARY")
[ -n "$MIN_SENT" ] || fail "G3 界之后没有任何 sending 进度行——判据链断了，直接看 serve_a.log 的 OUT 行"
MIN_OK=$(( PREFIX_KB * 1024 - FLUSH_SLACK ))
if [ "$MIN_OK" -lt "$WHOLE_RESTART_MAX" ]; then MIN_OK=$WHOLE_RESTART_MAX; fi
[ "$MIN_SENT" -ge "$MIN_OK" ] || fail "G3 从 0 重传了：界后最小 sent=${MIN_SENT}B < ${MIN_OK}B（tmp 前缀 ${PREFIX_KB}KB）"
blob_of "$D/b" "$ID_G3" G3
SRC_SHA=$(hash_file "$D/src_g3.bin"); BLOB_SHA=$(hash_file "$BLOB_PATH")
require_sha G3 "$SRC_SHA"; require_sha G3 "$BLOB_SHA"
[ "$SRC_SHA" = "$BLOB_SHA" ] || fail "G3 续传后 sha256 不一致：src=$SRC_SHA blob=$BLOB_SHA"
wait_recv_landed "$ID_G3" G3
N=$(recv_lines "$ID_G3"); [ "$N" -eq 1 ] || fail "G3 RECV 行数=$N，应为 1（半截入库或重复入库）"
[ ! -e "$D/b/tmp/$ID_G3.part" ] || fail "G3 成功后 tmp 未清理"
pass G3 "kill 后未从 0 重传：界后首个 sending sent=${MIN_SENT}B ≥ ${MIN_OK}B（tmp 前缀 ${PREFIX_KB}KB），全量校验一致，收件箱单行；续传送达 ${G3_SECS}s"

# ---- G4 校验失配 → 整传且只入库一次（篡改 tmp 并补齐到恰好 total，理由见文件头判据机制）----
dd if=/dev/urandom of="$D/src_g4.bin" bs=1048576 count="$G4_MB" >/dev/null 2>&1 || fail "生成 G4 源文件失败"
do_send g4.log "$D/a" dev-2 0 "$D/src_g4.bin"          # 订正⑤
ID_G4=$ID
end=$((SECONDS + 120)); KB=0
while :; do
  KB=$(tmp_kb "$D/b" "$ID_G4")
  [ "$KB" -ge "$KILL_AT_KB" ] && break
  [ "$SECONDS" -lt "$end" ] || fail "G4 120s 内 B 侧 tmp 未达 ${KILL_AT_KB}KB（最后 ${KB}KB）"
  sleep 0.05
done
BOUNDARY=$(wc -l <"$D/serve_a.log" | tr -d ' ')
kill -9 "$B2"; reap "$B2"
TMP_G4="$D/b/tmp/$ID_G4.part"
TOTAL_G4=$(( G4_MB * 1048576 ))
[ -f "$TMP_G4" ] || fail "G4 需要真实的半截 tmp 作为篡改对象（$TMP_G4 不存在）"
printf 'M2TAMPER' | dd bs=1 count=8 conv=notrunc of="$TMP_G4" >/dev/null 2>&1 || fail "G4 篡改首 8 字节失败"
printf 'Z' | dd bs=1 seek=$(( TOTAL_G4 - 1 )) count=1 conv=notrunc of="$TMP_G4" >/dev/null 2>&1 \
  || fail "G4 把 tmp 补齐到 total 失败"
LEN=$(wc -c <"$TMP_G4" | tr -d ' ')
[ "$LEN" -eq "$TOTAL_G4" ] || fail "G4 篡改后 tmp 长度必须恰等于 total（期望 ${TOTAL_G4}B，实为 ${LEN}B）——否则 offset<total，整传读数不再确定性成立"
env "${SERVE_ENV[@]}" OSCHAT_DATA_DIR="$D/b" "$BIN/osctl" serve --share >"$D/serve_b3.log" 2>&1 & B3=$!
wait_for 30 serve_b3.log 'SHARE ready port=7443' "G4 B 重启后分享面未就绪"
t4=$SECONDS
wait_out_live serve_a.log "$ID_G4" dev-2 delivered "$G4_WINDOW" "$PROGRESS_SILENT_SEC" \
  "G4 失配整传未在 ${G4_WINDOW}s 内送达（整传 ${G4_MB}MB，窗按 ⑩ 的每 MB 口径算）"
G4_SECS=$(( SECONDS - t4 ))
echo "G4 INFO: 失配整传送达耗时 ${G4_SECS}s（窗 ${G4_WINDOW}s；${G4_MB}MB 整传）"
MIN_SENT=$(min_sent_after serve_a.log "$ID_G4" dev-2 "$BOUNDARY")
[ -n "$MIN_SENT" ] || fail "G4 界之后没有任何 sending 进度行——整传没发生或 OUT 行断了"
[ "$MIN_SENT" -lt "$WHOLE_RESTART_MAX" ] \
  || fail "G4 未退化为整传：界后最小 sent=${MIN_SENT}B ≥ ${WHOLE_RESTART_MAX}B（说明失配前缀被接着用——半截入库风险）"
blob_of "$D/b" "$ID_G4" G4
SRC_SHA=$(hash_file "$D/src_g4.bin"); BLOB_SHA=$(hash_file "$BLOB_PATH")
require_sha G4 "$SRC_SHA"; require_sha G4 "$BLOB_SHA"
[ "$SRC_SHA" = "$BLOB_SHA" ] || fail "G4 整传后 sha256 不一致：src=$SRC_SHA blob=$BLOB_SHA"
wait_recv_landed "$ID_G4" G4
N=$(recv_lines "$ID_G4"); [ "$N" -eq 1 ] || fail "G4 RECV 行数=$N，应为 1（整传重发不得重复入库）"
[ ! -e "$TMP_G4" ] || fail "G4 校验失配后 tmp 未删除"
pass G4 "篡改 tmp 并补齐到 total → 界后首个 sending sent=${MIN_SENT}B < ${WHOLE_RESTART_MAX}B（确证从 0 整传）→ sha256 一致、收件箱单行、tmp 已删；整传送达 ${G4_SECS}s"

# ---- G6 发给全部 → 逐设备真相（dev-2 送达 / dev-3 离线排队）----
before3=$(grep -cE '^EVENT [0-9]+ dev-3 online$' "$D/serve_a.log" || true)
[ "$before3" -eq 0 ] || fail "G6 前置不成立：C 还没 serve，A 已见 dev-3 online $before3 条——离线陪衬失效"
G6_TXT="g6-to-everyone"; G6_LEN=${#G6_TXT}
do_send g6.log "$D/a" all 0 --text "$G6_TXT"
ID_G6=$ID
TARGETS=$(awk '$1=="QUEUED"{print $4}' "$D/g6.log")
echo ",$TARGETS," | grep -q ",dev-2," || fail "G6 all 未展开出 dev-2 行（targets=$TARGETS）"
echo ",$TARGETS," | grep -q ",dev-3," || fail "G6 all 未展开出 dev-3 行（targets=$TARGETS）——C 的 join 是否在 serve 之前？"
echo ",$TARGETS," | grep -q ",dev-1," && fail "G6 all 把本机也当目标（Target::All 必须排除自己）：$TARGETS"
wait_out serve_a.log "$ID_G6" dev-2 delivered 60 "G6 dev-2 未送达"
wait_out serve_a.log "$ID_G6" dev-3 queued 60 "G6 dev-3 未落到 queued（离线排队）"
# I-1：T_Q = 这条 queued 行的落行时刻，它就是 next_retry_at 的起算点（+30s）。
#   enqueue 只 wake() 不 publish（outbox.rs:202-261），所以 A 侧这条 dev-3 queued 行必然是
#   **第一次拨号失败**之后 finish(Retry) 打的（outbox.rs:428-444：attempts→1、
#   next_retry_at = now + backoff(1) = now + min(30×2^0, 600) = now+30s，backoff() 见 :77-81；
#   实跑读数正是 `OUT … dev-3 queued 1 no-overlay-route -`——attempts=1 自证这是第 1 次失败）。
#   此后送达有两条路：①事件驱动（Online → wake_host → outbox_list 绕过 next_retry_at，
#   outbox.rs:299-310）②退避到期由 outbox_due 自派发（store.rs:365-373 的 next_retry_at<=now）。
#   G5 要门的是①，所以判别窗必须以 T_Q 为原点做干净性检查（见 g5_window_clean）。
T_Q=$SECONDS
if grep -qE "^OUT $ID_G6 dev-3 delivered " "$D/serve_a.log"; then
  fail "G6 dev-3 在离线状态下被判送达——逐设备状态失真，部分送达无从谈起"
fi
echo "G6 INFO: $(grep -E "^OUT $ID_G6 " "$D/serve_a.log" | tail -3)"
pass G6 "all 展开为 dev-2/dev-3（排除自己）：dev-2 delivered、dev-3 queued —— 部分送达是逐设备真相，不是聚合结论"

# ---- G5 上线补达 ≤5s（事件驱动，不靠退避计时）----
env "${SERVE_ENV[@]}" OSCHAT_DATA_DIR="$D/c" "$BIN/osctl" serve --share >"$D/serve_c.log" 2>&1 & C=$!
wait_for 30 serve_c.log 'SHARE ready port=7443' "G5 C 分享面未就绪"
# M-4：C 侧的 STORE recovered 负断言。前置那段循环原本查 serve_c.log，而那时 C 还没起、
#   文件恒不存在＝死码；判据一字不变地搬到 C 真起来之后（同一句文案、同一个方向）。
grep -q 'STORE recovered' "$D/serve_c.log" && fail "serve_c.log 出现 STORE recovered——全新临时目录不该有恢复，先查 Task 3 的 Store::open"
wait_for 60 serve_a.log '^EVENT [0-9]+ dev-3 online$' "G5 60s 内 A 未见 dev-3 online"
# I-1 检查点 1（online 到手时）：窗必须还在退避（30s）之前，否则「上线补达」与「退避到期自派发」
#   不可区分，这条门就不成立——拒绝判定而不是判红，复跑即可（见 g5_window_clean）。
FROM_Q=$(( SECONDS - T_Q ))
g5_window_clean "$FROM_Q"
t5=$SECONDS   # 读数含 0.2s 轮询粒度且只会低估不会虚高，所以 ≤5s 是保守口径
end5=$((SECONDS + 5)); ok5=0
while [ "$SECONDS" -lt "$end5" ]; do
  if grep -qE "^OUT $ID_G6 dev-3 delivered " "$D/serve_a.log"; then
    # I-1 检查点 2（delivered 到手时）：online 与 delivered 之间也可能跨过退避到期点，同一条判据顺带再判一次。
    FROM_Q=$(( SECONDS - T_Q ))
    g5_window_clean "$FROM_Q"
    ok5=1; break
  fi
  sleep 0.2
done
[ "$ok5" -eq 1 ] || fail "G5 上线后 5s 内 dev-3 未补达（OUT 行无 delivered）——退避计时在替代事件驱动"
G5_SECS=$((SECONDS - t5))
wait_recv serve_c.log "^RECV [0-9]+ $ID_G6 text dev-1 $G6_LEN -\$" "G5 C 侧无 RECV 行"
OSCHAT_DATA_DIR="$D/c" "$BIN/osctl" inbox --peer dev-1 >"$D/g5_inbox.log" 2>&1 \
  || fail "G5 C 侧 inbox 非零退出：$(cat "$D/g5_inbox.log")"
grep -qE "^INBOX $ID_G6 text dev-1 $G6_LEN [0-9]+ false -\$" "$D/g5_inbox.log" || fail "G5 C 收件箱没有该条"
# 订正④：指针指向代码而不是 plan 小节（brief 原文的「见 Task 10 注意 4」指向一个不存在的段落）。
pass G5 "dev-3 上线 → 补达实测 ${G5_SECS}s（门槛 ≤5s；判别窗 ${FROM_Q}s<25s（退避 30s）；上线冲刷见 crates/osctl/src/run.rs 的 PeerEvent::Online 分支：首冲 + 2s 二次冲刷）"

# ---- 收尾清扫核验 ----
for p in "$C" "$B3" "$B2" "$B" "$A" "$SVC" "$HUB"; do reap "$p"; done
sleep 1
if pgrep -f "$BIN/osctl|$BIN/intro-svc|$PBIN/hub" >/dev/null 2>&1; then
  pgrep -lf "$BIN/osctl|$BIN/intro-svc|$PBIN/hub" >&2
  fail "仍有本脚本二进制进程残留，清扫不彻底"
fi
echo "GATES:$GATES"
echo "CLEANUP OK: 无残留进程"
echo "INTEGRATION PASS"
