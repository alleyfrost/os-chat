#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

# ============================================================
# oschat M1 VPS 部署脚本
# 本地 docker（rust:1.90-bookworm，amd64 原生 gnu 工具链）编译 intro-svc
# （glibc 动态链接，与 VPS Debian 12 同源）→ scp 上传 → systemd 托管（hub + intro）
# → nginx /intro/ 反代 + /easytier/ wss-over-443 出口 → ufw 放行 11010 → 公网探针。
# 用法：
#   ./scripts/m1/deploy_vps.sh                     # 部署到默认服务器
#   ./scripts/m1/deploy_vps.sh root@1.2.3.4        # 指定服务器
# 前置：本机 docker 可用；~/.cargo 已有本仓库依赖缓存（build/test 过即可）；
#       服务器 ssh 密钥可达。合同出处：docs/superpowers/m1-deploy-vps.md §1-§4（含 §2.4 wss）。
# ============================================================

SERVER="${1:-root@47.98.111.161}"
HOST=$(echo "$SERVER" | cut -d@ -f2)
REMOTE_APP_DIR="/opt/ace/apps/oschat"
NGINX_SITE_DIR="/opt/ace/sites/oschat_alleyfrost_cn/config/site"
INTRO_URL_PUB="https://oschat.alleyfrost.cn/intro"
HUB_WS_URL="wss://oschat.alleyfrost.cn/easytier/"
# 双出口（§2.4）：tcp 直连快但会被本机 TUN 代理（Karing 类）吞非 443；wss/443 借道 nginx 必达。
BOOTSTRAP_PEERS="tcp://${HOST}:11010,${HUB_WS_URL}"
EASYTIER_VERSION="2.7.0"
IMAGE="rust:1.90-bookworm"   # 与 VPS（Debian 12 bookworm, glibc 2.36）同源；alpine/musl 镜像在 amd64 模拟下 C 工具链不可用，勿换回
LOCAL_BIN="target/docker/release/intro-svc"

SSH_SOCKET="/tmp/ssh-oschat-deploy-$(echo "$SERVER" | tr '@:.' '_').sock"
SSH_OPTS="-o BatchMode=yes -o ConnectTimeout=10 -o ControlMaster=auto -o ControlPath=$SSH_SOCKET -o ControlPersist=1h"

echo "========================================"
echo "  oschat M1 VPS 部署"
echo "========================================"
echo "服务器:     $SERVER"
echo "hub 出口:   $BOOTSTRAP_PEERS"
echo "intro 公网: $INTRO_URL_PUB"
echo ""

echo "▶ 建立 SSH 连接..."
ssh $SSH_OPTS "$SERVER" "echo '  ✓ 连接已建立'" || { echo "  ❌ 连接失败"; exit 1; }
trap 'ssh -o ControlPath=$SSH_SOCKET -O stop "$SERVER" 2>/dev/null || true' EXIT
echo ""

# -------- 1. docker 编译 intro-svc（linux/amd64 gnu 动态） --------
echo "▶ 编译 intro-svc（docker: $IMAGE）..."
docker image inspect --format '{{.Architecture}}' "$IMAGE" >/dev/null 2>&1 \
  || docker pull --platform linux/amd64 "$IMAGE"
rm -rf target/docker
docker run --rm --platform linux/amd64 \
  -v "$PWD":/vol -w /vol \
  -v "$HOME/.cargo/registry":/usr/local/cargo/registry \
  -v "$HOME/.cargo/git":/usr/local/cargo/git \
  -e CARGO_TARGET_DIR=/vol/target/docker \
  "$IMAGE" cargo build --release --locked --offline -p intro-svc
file "$LOCAL_BIN" | grep -qE "x86-64.*dynamically linked" || { echo "  ❌ 产物不是 x86-64 动态链接（glibc）二进制"; file "$LOCAL_BIN"; exit 1; }
echo "  ✓ 构建完成：$LOCAL_BIN"
echo ""

# -------- 2. hub 二进制（幂等：版本已对则跳过） --------
echo "▶ 检查 VPS hub 二进制..."
NEED_HUB=$(ssh $SSH_OPTS "$SERVER" "command -v easytier-core >/dev/null 2>&1 && easytier-core --version 2>/dev/null | grep -q '${EASYTIER_VERSION}-' && echo no || echo yes")
if [[ "$NEED_HUB" == "yes" ]]; then
  echo "  · 安装 easytier-core v${EASYTIER_VERSION}（本地中转下载 GitHub release zip）..."
  TMPH=$(mktemp -d)
  curl -fsSL -o "$TMPH/easytier.zip" \
    "https://github.com/EasyTier/EasyTier/releases/download/v${EASYTIER_VERSION}/easytier-linux-x86_64-v${EASYTIER_VERSION}.zip"
  unzip -q -d "$TMPH" "$TMPH/easytier.zip"
  scp $SSH_OPTS "$TMPH/easytier-linux-x86_64/easytier-core" "$SERVER:$REMOTE_APP_DIR/bin/easytier-core"
  ssh $SSH_OPTS "$SERVER" "install -m 0755 $REMOTE_APP_DIR/bin/easytier-core /usr/local/bin/easytier-core && easytier-core --version"
  rm -rf "$TMPH"
else
  echo "  ✓ 已就位（$(ssh $SSH_OPTS "$SERVER" 'easytier-core --version')）"
fi
echo ""

# -------- 3. 上传 intro-svc --------
echo "▶ 上传 intro-svc..."
ssh $SSH_OPTS "$SERVER" "mkdir -p $REMOTE_APP_DIR/bin $REMOTE_APP_DIR/src"
# 落到同目录的 .new 再 rename 就位。直接写目标会在 open() 就被拒（ETXTBSY——
# M3b 首次重编实测 scp 死在这一步；VPS 上复量：`: >`/`cp` 均 rc=1，coreutils 9.1）；
# install 虽然能过，但它靠「先 unlink 目标再拷」，中间有一瞬路径不存在/半截二进制，
# rename 才是原子的，且旧 inode 被运行中的 intro 继续持有 ⇒ 不必先 stop 服务。
scp $SSH_OPTS "$LOCAL_BIN" "$SERVER:$REMOTE_APP_DIR/bin/intro-svc.new"
ssh $SSH_OPTS "$SERVER" "chmod 0755 $REMOTE_APP_DIR/bin/intro-svc.new && mv -f $REMOTE_APP_DIR/bin/intro-svc.new $REMOTE_APP_DIR/bin/intro-svc"
echo "  ✓ 上传完成"
echo ""

# -------- 4. systemd：hub.toml + oschat-hub + oschat-intro --------
echo "▶ 写入 systemd 单元（oschat-hub / oschat-intro）..."
ssh $SSH_OPTS "$SERVER" bash -s <<CMD
set -e
cat > $REMOTE_APP_DIR/hub.toml <<'EOF'
hostname = "vps-hub"
instance_name = "vps-hub"
listeners = ["tcp://0.0.0.0:11010", "ws://127.0.0.1:11013"]

[flags]
no_tun = true
EOF
cat > /etc/systemd/system/oschat-hub.service <<'EOF'
[Unit]
Description=oschat M1 hub (easytier-core v${EASYTIER_VERSION}, listener-only, no identity)
After=network-online.target

[Service]
ExecStart=/usr/local/bin/easytier-core -c $REMOTE_APP_DIR/hub.toml
Environment=RUST_LOG=info
Restart=always
RestartSec=2
User=root

[Install]
WantedBy=multi-user.target
EOF
cat > /etc/systemd/system/oschat-intro.service <<'EOF'
[Unit]
Description=oschat M1 intro-svc
After=network-online.target

[Service]
WorkingDirectory=$REMOTE_APP_DIR
ExecStart=$REMOTE_APP_DIR/bin/intro-svc --bind 127.0.0.1:7540 --db $REMOTE_APP_DIR/intro.sqlite
Environment=INTRO_URL=$INTRO_URL_PUB
Environment=INTRO_BOOTSTRAP_PEERS=$BOOTSTRAP_PEERS
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl enable oschat-hub oschat-intro >/dev/null 2>&1 || true
systemctl restart oschat-hub
systemctl restart oschat-intro
sleep 2
systemctl is-active oschat-hub oschat-intro
CMD
echo "  ✓ 服务已启动"
echo ""

# -------- 5. nginx /intro/ location（覆盖前备份） --------
echo "▶ 写入 nginx site 片段 intro.conf..."
ssh $SSH_OPTS "$SERVER" bash -s <<CMD
set -e
CONF=$NGINX_SITE_DIR/intro.conf
if [[ -f \$CONF ]] && ! grep -q "oschat M1 intro-svc" "\$CONF"; then
  cp -a "\$CONF" "\$CONF.bak-\$(date +%s)"
  echo "  · 原有同名片段已备份"
fi
cat > "\$CONF" <<'EOF'
# oschat M1 intro-svc 反代（m1-deploy-vps.md §4；XFF 覆盖式是硬性要求，勿改追加）
location /intro/ {
    proxy_pass http://127.0.0.1:7540/;
    proxy_set_header Host \$host;
    proxy_set_header X-Forwarded-For \$remote_addr;
    proxy_set_header X-Real-IP \$remote_addr;
}

# oschat M1 easytier ws-over-443（m1-deploy-vps.md §2.4；隧道/办公网友好接入）
location /easytier/ {
    # easytier-ws
    proxy_pass http://127.0.0.1:11013;
    proxy_http_version 1.1;
    proxy_set_header Upgrade \$http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host \$host;
    proxy_read_timeout 3600s;
    proxy_send_timeout 3600s;
}
EOF
nginx -t
nginx -s reload
CMD
echo "  ✓ nginx 已重载"
echo ""

# -------- 5.5 宿主防火墙：ufw 默认 DROP 时放行 hub 口（幂等） --------
echo "▶ 检查 ufw 11010 放行..."
ssh $SSH_OPTS "$SERVER" bash -s <<CMD
set -e
if command -v ufw >/dev/null 2>&1 && ufw status | grep -q '^Status: active'; then
  if ufw status | grep -qE '^11010/tcp'; then
    echo "  ✓ 规则已在"
  else
    ufw allow 11010/tcp comment 'oschat hub' >/dev/null
    echo "  ✓ 已添加 11010/tcp 放行"
  fi
else
  echo "  · ufw 未启用，跳过（云安全组仍需自行确认）"
fi
CMD
echo ""

# -------- 6. 探针 --------
echo "▶ 健康探针..."
ssh $SSH_OPTS "$SERVER" "ss -lntp | grep -E ':11010|:11013|:7540'" || { echo "  ❌ 端口未监听（11010/11013/7540）"; exit 1; }
CODE=$(curl -s -o /tmp/oschat-intro-probe.json -w "%{http_code}" "$INTRO_URL_PUB/v1/circles/anyname/roster")
BODY=$(cat /tmp/oschat-intro-probe.json)
if [[ "$CODE" == "401" && "$BODY" == *unauthorized* ]]; then
  echo "  ✓ 公网探针通过：$CODE $BODY"
else
  echo "  ❌ 公网探针异常：HTTP $CODE — $BODY（期望 401 unauthorized；404/502=location 未生效）"
  exit 1
fi
rm -f /tmp/oschat-intro-probe.json
# /easytier/ location 在位性：404=location 缺失；其余（400/426/502=非 ws 请求打到 ws 上游）均说明转发链在
WCODE=$(curl -s -o /dev/null -w "%{http_code}" --max-time 5 "https://oschat.alleyfrost.cn/easytier/" || echo 000)
if [[ "$WCODE" == "404" || "$WCODE" == "000" ]]; then
  echo "  ❌ /easytier/ 探针异常：HTTP $WCODE（404=location 未生效，000=TLS/网络失败）"
  exit 1
fi
echo "  ✓ /easytier/ 出口在位：HTTP $WCODE（ws 握手以外的请求被上游正常拒绝）"
echo ""

echo "========================================"
echo "  ✅ 部署完成"
echo "========================================"
echo "  hub:     systemctl status oschat-hub   journalctl -u oschat-hub -f"
echo "  intro:   systemctl status oschat-intro journalctl -u oschat-intro -f"
echo "  公网:    $INTRO_URL_PUB"
echo "  hub 出口: ${BOOTSTRAP_PEERS}（wss 段借道 443，见部署文档 §2.4）"
echo "  注意:    intro.sqlite 含明文 circle secret——备份按私钥级对待（部署文档 §7）"
