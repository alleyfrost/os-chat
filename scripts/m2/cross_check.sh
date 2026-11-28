#!/usr/bin/env bash
# ============================================================
# M2 G8 交叉编译门：只 cargo check——不 link、不打包、不出产物。
#
# 三条口径（为什么不是「osshare/osnet × msvc」，见下面「口径裁决」）：
#   ① osshare-proto × x86_64-pc-windows-msvc  —— 宿主（纯 Rust 线协议层，无 C 段）
#   ② osshare + osnet × x86_64-unknown-linux-musl —— docker rust:1.96-bookworm, amd64
#   ③ osshare + osnet × x86_64-pc-windows-gnu —— 同一容器，C 段换 mingw
#
# 口径裁决：spec §10 原写 `cargo check -p osshare -p osnet --target x86_64-pc-windows-msvc`
# 与 `x86_64-unknown-linux-musl`。本机（Apple Silicon macOS，无 MSVC C 工具链）跑不动这条：
# cargo check 会真跑 build script，osshare/osnet 树里 ring 0.17.14、kcp-sys、zstd-safe 8.1.0
# 的 C 段要按目标平台调 C 编译器，easytier-proto 的 prost-build 0.14 要 protoc；补 xwin 一类
# 工具链正是 spec「不链接不打包（避免引 xwin 类工具链）」要避免的。故 msvc 面由 ① 承担
# ——它同时钉住「协议层零 C 依赖」这个事实；windows 源码面由 ③ 承担（cfg(windows) 分支与
# *-sys 的 C 段在 check 期就展开，msvc/gnu 的差异只落在 windows-targets 内部，本仓代码不碰
# ——不写 #[link]、不调 Win32 API）。真正的 msvc 产物门在 M4 打包机上跑。
#
# 口径裁决的工具链侧实测补充（RUN1–3 归因，fix round 1）：门实际在容器里装六个 apt 包
# （逐项归因见 apt 行上方注释）——musl-tools 与 gcc-mingw-w64-x86-64 供 ②③ 的 C 链
# （ring / zstd-safe / kcp-sys 的 cc 段分别走 musl-gcc 与 mingw），protobuf-compiler +
# libprotobuf-dev 供 prost-build 的 protoc 及其 import 的 well-known .proto，libclang-dev +
# clang 供 kcp-sys 的 bindgen（libclang.so 与 clang 内建头）。②③ 的实际门槛不是 C 编译器
# 本身而是 bindgen/protoc 的头文件面：RUN1–3 依次红在这三处（timestamp.proto File not
# found / Unable to find libclang / 'stddef.h'、'mm_malloc.h' not found），RUN4 六包齐后全绿。
#
# 镜像基座：rust:1.96-bookworm。不得回退 M1 的 1.90——easytier workspace rust-version="1.95"
# （EasyTier/Cargo.toml:22，edition 2024），1.90 会在解析 easytier-core 时被 MSRV 检查拒掉；
# M1 能用 1.90 只因为它只构建 -p intro-svc（那棵树里没有 easytier）。
#
# 读数纪律：docker 输出**一律不接管道**（pipe 把失败退出码吞成 0，M1 实测踩过）。
# 每条 check 的退出码由容器内 `echo *_EXIT=$?` 自己打出来，宿主只 sed 读数；
# 容器整体退出码单独取（20/21/22 = apt update / apt install / rustup target add 阶段）。
#
# 耗时与前置：首次 Rosetta 模拟下 ≈20-40 分钟（依赖树 ≈700 crate）。增量重跑实测 ≈19 分钟
# （RUN4 06:19:00Z–06:38:13Z；fix round 1 订正，原「3-5 分钟」为误估）：cargo 图是热的
# （target 持久化在 target/docker-xcheck，已被 /target 忽略；绿灯轮仅 44 个 Checking 单元，
# 两条 check 各 Finished 17.30s / 17.23s），但 `--rm` 容器每次重做整段 apt 事务（六包，
# clang 系列在 Rosetta 下约 13 分钟），耗时大头就在这。容器内 apt 与 rustup 需要网络——
# 跨目标独有的 crate（如 windows-targets）宿主缓存里没有，**不能加 --offline**。
# 退出码：0=三条口径全绿；非 0=有门红（读数与全量日志都留在原位）。
# ============================================================
set -uo pipefail
cd "$(dirname "$0")/../.."
ROOT=$PWD
IMAGE=${G8_IMAGE:-rust:1.96-bookworm}
LOG_DIR=${G8_LOG_DIR:-$ROOT/docs/superpowers/capture/m2-cross}
READINGS=$LOG_DIR/cross_check-readings.txt
LOG=$ROOT/target/g8-cross_check.log          # 全量输出（gitignored），失败时看这个

mkdir -p "$LOG_DIR" target
: >"$LOG"
: >"$READINGS"

note() { echo "$*" | tee -a "$LOG" "$READINGS"; }
fail() { note "G8 FAIL: $*"; exit 1; }

docker info >/dev/null 2>&1 || fail "docker 不可用（G8 的 C 工具链都在容器里）"

# ---- ① 宿主 msvc：只查纯 Rust 的线协议层 ----
rustup target list --installed 2>/dev/null | grep -qx "x86_64-pc-windows-msvc" \
  || rustup target add x86_64-pc-windows-msvc >>"$LOG" 2>&1 \
  || fail "宿主 rustup 装不上 x86_64-pc-windows-msvc（① 是 G8 的一条，不许跳过）"
cargo check -q --locked -p osshare-proto --target x86_64-pc-windows-msvc >>"$LOG" 2>&1
MSVC_EXIT=$?
note "MSVC_EXIT=$MSVC_EXIT  (osshare-proto x x86_64-pc-windows-msvc, host)"

# ---- ②③ 同一容器：一次 apt，两次 check ----
docker run --rm --platform linux/amd64 \
  -v "$ROOT":/vol -w /vol \
  -v "$HOME/.cargo/registry":/usr/local/cargo/registry \
  -v "$HOME/.cargo/git":/usr/local/cargo/git \
  -e CARGO_TARGET_DIR=/vol/target/docker-xcheck \
  "$IMAGE" bash -c '
    set -u
    apt-get update -qq || exit 20
    # 六包逐项归因（谁需要它 / 缺了是什么签名，RUN1–3 实测；删包前先读 spec §10 G8 勘误）：
    #   musl-tools            → ② 的 musl C 链：ring / zstd-safe / kcp-sys 的 cc 段走 musl-gcc
    #   gcc-mingw-w64-x86-64  → ③ 的 windows-gnu C 链：同一批 cc 段换 x86_64-w64-mingw32-gcc
    #   protobuf-compiler     → protoc 二进制：easytier-proto 的 prost-build 0.14 需要
    #   libprotobuf-dev       → google/protobuf/*.proto well-known types：peer_rpc.proto 等
    #                           import timestamp.proto，protoc 编译时要能在 /usr/include 看到
    #                           （RUN1: timestamp.proto File not found；--no-install-recommends 不自动带入）
    #   libclang-dev          → kcp-sys 的 bindgen 0.72.1 运行时需要 libclang.so
    #                           （RUN2: Unable to find libclang）
    #   clang                 → bindgen 驱动需要 clang 内建头 stddef.h / mm_malloc.h
    #                           （RUN3: ikcp.h 引 'stddef.h'、mingw malloc.h 引 'mm_malloc.h' file not found；
    #                           内建头在 bookworm 随 libclang-common-14-dev（clang 的传递依赖）落 /usr/lib/llvm-14/lib/clang/*/include，
    #                           libclang-dev 单独装不带）
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      musl-tools gcc-mingw-w64-x86-64 protobuf-compiler libprotobuf-dev libclang-dev clang || exit 21
    rustup target add x86_64-unknown-linux-musl x86_64-pc-windows-gnu || exit 22
    echo "TOOLCHAIN rustc=$(rustc -V) protoc=$(protoc --version) musl-gcc=$(command -v musl-gcc) mingw-gcc=$(command -v x86_64-w64-mingw32-gcc)"
    cargo check --locked -p osshare -p osnet --target x86_64-unknown-linux-musl; echo "MUSL_EXIT=$?"
    cargo check --locked -p osshare -p osnet --target x86_64-pc-windows-gnu;     echo "GNU_EXIT=$?"
    echo "XCHECK_DONE"
  ' >>"$LOG" 2>&1
DOCKER_EXIT=$?

MUSL_EXIT=$(sed -n 's/^MUSL_EXIT=//p' "$LOG" | tail -1)
GNU_EXIT=$(sed -n 's/^GNU_EXIT=//p' "$LOG" | tail -1)
[ -n "$MUSL_EXIT" ] && [ -n "$GNU_EXIT" ] || fail "容器里没有打出 MUSL_EXIT/GNU_EXIT 读数（DOCKER_EXIT=$DOCKER_EXIT，看 $LOG）"

[ "$DOCKER_EXIT" -eq 0 ] || fail "容器整体退出 $DOCKER_EXIT（20=apt update 21=apt install 22=rustup target add，都是网络/镜像问题，不是代码问题）"
[ "$MSVC_EXIT" -eq 0 ] || fail "① osshare-proto × msvc 非 0"
[ "$MUSL_EXIT" -eq 0 ] || fail "② osshare+osnet × linux-musl 非 0"
[ "$GNU_EXIT" -eq 0 ] || fail "③ osshare+osnet × windows-gnu 非 0"

note "TOOLCHAIN $(sed -n 's/^TOOLCHAIN //p' "$LOG" | tail -1)"
note "DOCKER_EXIT=0 MUSL_EXIT=$MUSL_EXIT GNU_EXIT=$GNU_EXIT MSVC_EXIT=$MSVC_EXIT"
note "G8 PASS: ① osshare-proto × msvc(宿主) ② osshare+osnet × linux-musl ③ osshare+osnet × windows-gnu（只 check，不链接不打包）"
note "全量日志: target/g8-cross_check.log（读数文件: $READINGS）"
exit 0
