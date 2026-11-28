#!/usr/bin/env bash
# 公开镜像快照：把当前 HEAD 的**已跟踪**内容导出成一份脱敏树，推送到公开仓库。
#
# 为什么不是「直接把本地历史推上去」：
#   - 本地历史里有 543 个提交，其中 25 个文件带真实设备名、VPS 地址与域名（部署脚本、验收台账、
#     设计稿与计划），.superpowers/ 里还有 6 万行会话导出（gitignore 了，但历史清理一旦做错就回不去）；
#   - 本地历史是开发过程，公开仓库是**发布面**——两者的读者、检索方式与隐私边界都不同。
# 所以：本地仓库是唯一事实源，公开仓库是单向镜像。首次发布 = 一个干净快照提交；之后每次同步 =
# 在公开历史之上追加一个「sync 提交」（不是 force push），issue / PR / Actions / 更新检查都正常。
#
# 用法：
#   bash scripts/publish/public_snapshot.sh            # 导出 HEAD 并推送（首次自动 init 公开仓）
#   OSCHAT_PUBLIC_REMOTE=... 换远端；OSCHAT_PUBLIC_WORK=... 复用工作目录（调试）
#
# 排除清单（改这里就是改公开面，务必逐条想一遍）：
#   docs/superpowers/          内部设计稿、计划、验收台账、capture 日志（含真实设备名/内网读数）
#   scripts/m1/deploy_vps.sh   真实 VPS 地址 + SSH 部署路径
#   scripts/m2/vps_e2e.sh      真实 VPS 地址 + 域名
# 代码里的默认发现服务地址（crates/osshare/src/onboard.rs）**保留**：它是产品默认值，
# 删了跨网络入圈就没法用；自建服务的人会在 oschat.toml 里覆盖它。它本身不是秘密，只是一台公开 HTTPS 端点。
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

REMOTE_URL=${OSCHAT_PUBLIC_REMOTE:-https://github.com/alleyfrost/os-chat.git}
WORK=${OSCHAT_PUBLIC_WORK:-$(mktemp -d)}
VERSION=$(sed -nE 's/^version = "(.*)"/\1/p' Cargo.toml | head -1)
SHA=$(git rev-parse --short HEAD)
TREE="$WORK/tree"

echo "== 导出 HEAD ($SHA, v$VERSION) → $TREE"
rm -rf "$TREE"
mkdir -p "$TREE"
git archive HEAD | tar -x -C "$TREE"

# —— 排除：内部台账与真实主机线索 ——————————————————————————————————————
rm -rf "$TREE/docs/superpowers"
rm -f "$TREE/scripts/m1/deploy_vps.sh" "$TREE/scripts/m2/vps_e2e.sh"

# —— 占位：两条引用要能解析，否则公开仓自己的测试会红 ————————————————————————
# archive_hygiene 要求 docs/ 里有 network_secret_digest 的书写点、capture/ 下至少一个文本档；
# 两者的内容都用脱敏占位（不含数字），这样「锚点还在、取值不在」的口径在公开树上同样成立。
mkdir -p "$TREE/docs/superpowers/capture"
cat > "$TREE/docs/superpowers/README.md" <<'EOF'
# 内部设计文档（不在公开树）

公开仓库是发布镜像：设计稿、实施计划、验收台账与真机日志都在开发仓里，不随公开树发布。

留这个占位，是为了让两处引用仍然可解析：`docs/DEVELOPMENT.md` 指向 `docs/superpowers/specs/`、
`plans/` 与部署文档；`crates/osnet/tests/archive_hygiene.rs` 要求 `docs/` 里至少有一处
`network_secret_digest` 的书写点——这里用脱敏占位 `Some([摘要已脱敏])`，不含数字。
EOF
cat > "$TREE/docs/superpowers/capture/README.md" <<'EOF'
# capture 占位

真机与 VPS 的原始输出归档不进公开树。这个空目录只为让 `archive_hygiene` 的锚点检查仍然成立；
归档本身留在开发仓，并按 `docs/DEVELOPMENT.md` 的脱敏口径保存。
EOF

# —— 隐私闸：公开树里不许出现真实 IP / 个人账号 / SSH 目标 ——————————————————
# 只允许 onboard.rs 里那一条默认服务地址（产品默认值，见文件头）。命中其它位置就红，
# 因为「顺手把地址贴进了新文档」正是这类事故最常见的形状。
HITS=$(grep -RIn --exclude-dir=.git -E '47\.98\.111\.161|alleyfrost@[0-9]|root@[0-9]' "$TREE" || true)
if [ -n "$HITS" ]; then
  echo "公开树里还有真实主机线索，先清掉再推："
  echo "$HITS"
  exit 1
fi
DOMAIN_HITS=$(grep -RIn --exclude-dir=.git 'oschat\.alleyfrost\.cn' "$TREE" || true)
BAD_DOMAIN=$(grep -v 'crates/osshare/src/onboard.rs:' <<<"$DOMAIN_HITS" || true)
if [ -n "$BAD_DOMAIN" ]; then
  echo "默认服务域名只许留在 onboard.rs 这一处，下面这些位置要清："
  echo "$BAD_DOMAIN"
  exit 1
fi

# —— 在公开历史之上追加，而不是每次重建 ————————————————————————————————————
if [ -d "$WORK/repo/.git" ]; then
  echo "== 复用已有公开仓工作目录"
elif git clone -q --depth 1 "$REMOTE_URL" "$WORK/repo" 2>/dev/null; then
  echo "== 已克隆公开仓"
else
  echo "== 公开仓还没有内容（或是首次推送）：本地 init"
  mkdir -p "$WORK/repo"
  git -C "$WORK/repo" init -q -b main
  git -C "$WORK/repo" remote add origin "$REMOTE_URL"
fi

# 用导出树整体替换工作树，保证「公开仓 = 这一发 HEAD 的脱敏视图」，不残留上一次的文件。
find "$WORK/repo" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
(cd "$TREE" && tar -cf - .) | (cd "$WORK/repo" && tar -xf -)

cd "$WORK/repo"
git add -A
if git diff --cached --quiet; then
  echo "== 公开树与上一发完全一致，没有可提交的内容"
else
  git -c user.name='alleyfrost' -c user.email='alleyfrost@users.noreply.github.com' \
    commit -qm "chore: sync public tree @ $SHA (v$VERSION)"
fi

# DRY=1：只导出并提交到工作目录，不推送——用来核对隐私闸与占位文件。
if [ "${OSCHAT_PUBLIC_DRY:-0}" = "1" ]; then
  echo "== DRY：已停在工作目录 $WORK/repo（未推送）"
  exit 0
fi

# 首次推送用 -u；之后普通 push（公开仓只被这一个脚本写，不会有分叉）。
if git rev-parse --abbrev-ref '@{u}' >/dev/null 2>&1; then
  git push -q origin main
else
  git push -q -u origin main
fi
echo "== 已推送 $(git rev-parse --short HEAD) → $REMOTE_URL"
echo "   （工作目录留在 ${WORK}/repo，便于核对；不想留就 rm -rf ${WORK}）"
