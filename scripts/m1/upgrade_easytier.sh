#!/usr/bin/env bash
# ============================================================
# oschat 例行升级探针（总 spec §9「上游破坏性更新」那一行的落地：
# 「git 依赖锁 tag，osnet 单点承接，例行升级探针」）
#
# 三个模式：
#   ./scripts/m1/upgrade_easytier.sh                 # check（默认，只读，可 cron）
#   ./scripts/m1/upgrade_easytier.sh probes          # 按序跑四条真探针（重，升级后用）
#   ./scripts/m1/upgrade_easytier.sh apply v2.8.0    # 改六处钉位 + 自 check + 跑 workspace 测试
#
# 为什么要一门 + 一脚本而不是「记得一起改」：数据面两头是**不同产物**——客户端链
# Cargo.toml 钉的 tag 编出来的库，VPS 上的 hub 跑 deploy_vps.sh 按 EASYTIER_VERSION
# 下的官方二进制。两个数漂开不会有编译错误、不会有红日志，两头各自都「正常」，
# 只在用户那边表现为入不了圈。判据在 crates/osnet/tests/dep_pin.rs，本脚本是它的使用手册。
#
# 2026-10-20 摸出来的三条事实（apply 的判据就建在这上面）：
#   1) **tag 不是包名的保证书**。easytier-core / easytier-proto 是 v2.7.0 才成为 workspace
#      成员的包（v2.6.4 的 members 里没有它们，`easytier-core` 只是 easytier 包里的一个
#      [[bin]] 名）——读实：~/.cargo/git/checkouts/easytier-*/8428a89/Cargo.toml（v2.6.4）
#      与 8b7f1f0/Cargo.toml（v2.7.0）两份 checkout 的 members 列表。所以「换个 tag」
#      完全可能连解析都过不了，这一步必须由 cargo 判，不由人猜。
#   2) **解析失败不会留半截**。实测（scratch 副本把三处 tag 改 v2.6.4 再 `cargo update`）：
#      cargo 报 `no matching package named easytier-core found` 且 Cargo.lock 一字未动。
#      所以 apply 的次序是「先改 manifest，让 cargo 要么整体成功要么整体不动」，
#      失败时只需还原 manifest。
#   3) **lock 的 tag 漂不了、rev 漂得了**。把根 Cargo.lock 里一条 source 的 tag 手改成
#      v2.6.4，下一条 `cargo test` 之前 cargo 就把它修回来了（读数：改后命中 1 处 →
#      跑完 0 处）；改成合法但不同的 rev 它不修。所以 dep_pin 里真正承重的判据是
#      跨文件那四条（probe manifest、两份 lock 的 rev、部署脚本号、osnet 文档串），
#      lock 的 tag 那一格是防「评审时读到的文件」，不是防「构建出来的产物」。
#
# 诚实边界：**apply 的成功路径本档没演练过**——上游最新 tag 就是我们钉的这个（v2.7.0），
# 没有第二个可解析的 tag 可试。脚本对成功路径的处理是「不靠运气」：改完必须自己读出
# 三处 lock 都跟着动了，读不出来就还原 manifest 并红着退出。
#
# 回滚范围只有第 2 步（cargo 那一步）：走到第 3 步的 sed 计数不符、或第 4 步门/全仓测试红时，
# 六处已经改到新号，脚本红着退出而**不还原**——那种红是「钉位改歪了，停下来给人看」，
# 按 dep_pin 的六处表逐处改回再跑 check 复齐；半个回滚（manifest 回去、lock 与新号留着）反而更难归因。
#
# 卫生：全程不 echo 任何 env 值，不 set -x。跑在仓库根。
# ============================================================
set -euo pipefail
cd "$(dirname "$0")/../.."

UPSTREAM='https://github.com/EasyTier/EasyTier.git'
OSNET_MANIFEST=crates/osnet/Cargo.toml
PROBE_MANIFEST=probe/Cargo.toml
DEPLOY_SCRIPT=scripts/m1/deploy_vps.sh
OSNET_DOC=crates/osnet/src/lib.rs

die() { echo "  ❌ $*" >&2; exit 1; }

# ---------- 读数 ----------
current_tag() {
  local t
  t=$(grep -o 'tag = "v[0-9][0-9.]*"' "$OSNET_MANIFEST" | sed 's/tag = "v//;s/"//' | sort -u)
  [ "$(echo "$t" | wc -l | tr -d ' ')" = "1" ] || die "$OSNET_MANIFEST 里两条 EasyTier 依赖钉了不同的号：$t"
  echo "$t"
}

# 根 Cargo.lock 里上游三个包的 source 收敛成「tag#rev」一行；不齐就红。
lock_pin() {
  local file=$1
  local rows
  rows=$(grep -o 'EasyTier/EasyTier.git?tag=[^"]*' "$file" | sed 's/.*?tag=//')
  [ -n "$rows" ] || die "$file 里找不到 EasyTier 的 source 行——判据失效，不是没问题"
  local n
  n=$(echo "$rows" | wc -l | tr -d ' ')
  [ "$n" = "3" ] || die "$file 里 EasyTier 的 source 有 $n 条，期望 3 条（easytier / easytier-core / easytier-proto）"
  local uniq
  uniq=$(echo "$rows" | sort -u | wc -l | tr -d ' ')
  [ "$uniq" = "1" ] || die "$file 里三条上游 source 钉的不是同一个 tag#rev：$(echo "$rows" | tr '\n' ' ')"
  echo "$rows" | head -1
}

upstream_tags() { git ls-remote --tags "$UPSTREAM" 2>/dev/null \
  | awk '{print $2}' | sed 's|refs/tags/||' | grep -E '^v[0-9]+(\.[0-9]+){2}$' | sort -V; }

gate() { cargo test -p osnet --test dep_pin; }

step() { echo; echo "═════ $* ═════"; }

# ---------- check：例行那一发 ----------
check() {
  local cur tags="" latest=""
  cur=$(current_tag)
  echo "本仓钉的 tag：v$cur"
  echo "  根 lock  ：$(lock_pin Cargo.lock)"
  if [ -f probe/Cargo.lock ]; then
    echo "  probe lock：$(lock_pin probe/Cargo.lock)（不入 git，probe 构建过才有）"
  else
    echo "  probe lock：不在位（这台机没构建过 probe，rev 那一格本轮不作证）"
  fi
  echo "  部署脚本  ：EASYTIER_VERSION=\"$cur\" → VPS 上的 hub 也应是这一版"
  echo

  echo "▶ 上游 tag 列表（末 6 个）："
  if ! tags=$(upstream_tags) || [ -z "$tags" ]; then
    echo "  · 取不到（离线或上游不可达）——这一格本轮不作证，钉位一致性照判"
  else
    echo "$tags" | tail -6 | sed 's/^/    /'
    latest=$(echo "$tags" | tail -1)
    if [ "$latest" = "v$cur" ]; then
      echo "  ✓ 我们钉的就是上游最新 tag：$latest"
    else
      echo "  ⚠ 上游最新是 $latest，本仓钉的是 v$cur——可升；先读上游 release notes 再 apply"
    fi
  fi
  echo

  echo "▶ 六处钉位一致性（crates/osnet/tests/dep_pin.rs）："
  gate

  echo
  echo "▶ 散文里点名这个号的文档（**不判红**，升级时要人读一遍是不是假话）："
  # 只数「这一行在说 easytier」且「这一行有这个号」的文件——同一个 2.7.0 也属
  # tauri-plugin-autostart，光 grep 号会把无关的号也算进来。
  local hit=0
  while IFS= read -r f; do
    if grep -i "easytier" "$f" 2>/dev/null | grep -q "$cur"; then
      echo "    $f"
      hit=$((hit + 1))
    fi
  done < <(find docs -name '*.md' -o -name '*.mjs' | sort)
  [ "$hit" = "0" ] && echo "    （无）"
  echo
  if [ -n "$tags" ]; then
    echo "✅ check 结束：钉位一致，上游最新 $latest"
  else
    echo "✅ check 结束：钉位一致（上游列表本轮未取证）"
  fi
}

# ---------- apply：把六处一次改齐 ----------
# 还原用的模式与读数用的模式必须是同一个（v[0-9][0-9.]*）：写成 v[0-9][0-9]* 的话，
# 两位数小版本（v2.10.0）匹配不上，还原会静默失败——正是本档自己列在 §「坑」里那一类。
revert_manifests() {
  local old=$1
  echo "  · 还原三处 manifest 到 v$old"
  sed -i '' "s/tag = \"v[0-9][0-9.]*\"/tag = \"v$old\"/g" "$OSNET_MANIFEST" "$PROBE_MANIFEST"
}

apply() {
  local want=${1:-} tags
  [[ "$want" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "tag 形态要是 vX.Y.Z（收到「${want:-空}」）"
  local old
  old=$(current_tag)
  if [ "$want" = "v$old" ]; then
    echo "已经钉在 $want，不用升。跑 check 看六处齐不齐。"
    return 0
  fi
  tags=$(upstream_tags) || die "取不到上游 tag 列表（离线？或上游不可达）——不猜，先解决取证再谈升级"
  echo "$tags" | grep -qx "$want" || die "$want 不在上游 tag 列表里——不猜没被发布过的号"

  echo "▶ 1/4 改三处 manifest：v$old → $want"
  sed -i '' "s/tag = \"v$old\"/tag = \"$want\"/g" "$OSNET_MANIFEST" "$PROBE_MANIFEST"
  local n
  n=$(grep -c "tag = \"$want\"" "$OSNET_MANIFEST"); [ "$n" = "2" ] || { revert_manifests "$old"; die "$OSNET_MANIFEST 改到 $n 处（期望 2）——锚点变了，人已改过写法"; }
  n=$(grep -c "tag = \"$want\"" "$PROBE_MANIFEST"); [ "$n" = "1" ] || { revert_manifests "$old"; die "$PROBE_MANIFEST 改到 $n 处（期望 1）"; }

  echo "▶ 2/4 让 cargo 重解析（解析不过就整体不动，2026-10-20 实测过）"
  if ! cargo update -p easytier -p easytier-core; then
    revert_manifests "$old"
    die "cargo 解析不了 $want（多半是上游包名面变了：easytier-core/-proto 是 v2.7.0 才有的包）——manifest 已还原，Cargo.lock 未动"
  fi
  local got
  got=$(lock_pin Cargo.lock)
  case "$got" in
    "$want#"*) ;;
    *) revert_manifests "$old"; die "重解析后根 lock 仍是 $got，不是 $want#<rev>——还原 manifest，不动锁" ;;
  esac
  echo "  ✓ 根 lock：$got"

  echo "▶ 3/4 跟着改部署脚本号与 osnet 文档串"
  local bare=${want#v}
  sed -i '' "s/^EASYTIER_VERSION=\"$old\"/EASYTIER_VERSION=\"$bare\"/" "$DEPLOY_SCRIPT"
  n=$(grep -c "^EASYTIER_VERSION=\"$bare\"" "$DEPLOY_SCRIPT"); [ "$n" = "1" ] || die "$DEPLOY_SCRIPT 的号改到 $n 处（期望 1）——这一处漂了就是 hub 与客户端两个版本"
  sed -i '' "1s/v$old/v$bare/" "$OSNET_DOC"
  grep -q "$bare" <(sed -n '1p' "$OSNET_DOC") || die "$OSNET_DOC 第一行没跟着改——文档会替判据说谎"

  echo "▶ 4/4 六处钉位一致性 + workspace 测试"
  gate
  cargo test --workspace
  echo
  echo "钉位已齐（v$old → $want）。剩下四条重探针没在本脚本里跑，逐条来："
  echo "    bash scripts/m1/upgrade_easytier.sh probes   # m0 1GB / m1 四进程 / android 交叉 / 桌面 bundle"
  echo "然后是同一次上线的两半——客户端与 hub 得分开动："
  echo "    bash scripts/m1/deploy_vps.sh                # 重装 VPS 上的 easytier-core（版本从 EASYTIER_VERSION 取）"
  echo "  ⚠ hub 一换，网里旧客户端与新 hub 的互通性就是上游的兼容性承诺，不是我们的；"
  echo "    换完必须复跑 m1-deploy-vps.md §6 那条公网探针，并留一份旧 hub 二进制能回退。"
}

# ---------- probes：升级后那四条真探针 ----------
probes() {
  step "① 数据面 1GB 双进程（probe workspace，sha 硬校验）"
  bash scripts/m0/two_process.sh
  step "② 本地四进程入网闭环（双向在线 / RTT / RSS ≤40MB / 掉线判定）"
  bash scripts/m1/integration_local.sh
  step "③ Android 目标交叉编译（aarch64-linux-android 上 easytier 编不编得过）"
  bash scripts/m3/android_apk.sh
  step "④ 桌面产物门（含 workspace 全目标 clippy 与 UI 预算）"
  bash scripts/m4/desktop_bundle.sh
  echo
  echo "✅ 四条探针全绿。产物与 VPS 那一半按 apply 结尾那两行走。"
}

case ${1:-check} in
  check) check ;;
  apply) apply "${2:-}" ;;
  probes) probes ;;
  *) die "用法：upgrade_easytier.sh [check|probes|apply vX.Y.Z]" ;;
esac
