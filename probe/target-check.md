# M0 素材④: aarch64-linux-android 编译检查（Task 5）

判定标准：`cargo check`（API/依赖链可移植性），不要求链接产物（NDK 链接归 M3）。
日期：2026-10-10，主机 macOS（aarch64-apple-darwin），`rustup target add aarch64-linux-android` 成功。
完整日志：`/tmp/m0-android-default.log`、`/tmp/m0-android-nodefault.log`。

## 配置 ①：现配置（easytier v2.7.0，default features + smoltcp）

`probe/Cargo.toml`（基线，已回滚保持）：

```toml
easytier = { git = "https://github.com/EasyTier/EasyTier.git", tag = "v2.7.0", features = ["smoltcp"] }
```

命令与结果：

```bash
cd probe
cargo check --target aarch64-linux-android --bin node   # exit=101 (FAIL)
```

首个报错：

```
error: failed to run custom build command for `ring v0.17.14`
warning: ring@0.17.14: Compiler family detection failed due to error: ToolNotFound:
  failed to find tool "aarch64-linux-android-clang": No such file or directory (os error 2)
  CC_aarch64-linux_android = None / TARGET_CC = None / CC = None
```

ring 的引入面（`cargo tree --target aarch64-linux-android -i ring`，均经 default features）：
easytier-core（ring-crypto 后端）、rustls/tokio-rustls/rustls-platform-verifier、
quinn/quinn-proto（quic）、rcgen+tokio-websockets（websocket）、snow、boringtun-easytier（wireguard）。

## 配置 ②：最小配置（临时，检查后已回滚）

```toml
easytier = { git = "https://github.com/EasyTier/EasyTier.git", tag = "v2.7.0", default-features = false, features = ["aes-gcm", "logging", "smoltcp"] }
```

命令与结果：

```bash
cargo check --target aarch64-linux-android --bin node   # exit=101 (FAIL)
```

首个报错：同 ①，`error: failed to run custom build command for `ring v0.17.14``（同一 ToolNotFound 根因）。

最小配置下 ring 的**唯一**引入链：

```
ring v0.17.14
└── snow v0.10.0
    └── easytier-core v2.7.0
        └── easytier v2.7.0
```

即 `snow`（peer 握手 noise 协议）对 ring 的依赖不受 feature 门控，关默认 features 无法绕开。
注意：`tun` 相关依赖在最小配置下未进入图中，brief 担心的 tun-on-android 失败面并未出现；
实际失败面是 ring 的 build.rs 在 `cargo check` 阶段就需要目标平台 C 编译器（NDK clang）。

## 结论（供 Task 6 / M3）

1. 两组 `cargo check` 均 FAIL（exit=101），报错点相同：`ring` build script 找不到
   `aarch64-linux-android-clang`。这是**工具链缺失**（本机无 NDK、未设 CC），不是 API 不可移植的证据。
2. 除 ring 外，检查在失败前已 check 过大量纯 Rust 依赖（tokio、clap、prost、smoltcp 面上游等），
   未出现第二个 android 平台移植性报错——但 easytier-core/m0-probe 本身因 ring 构建失败未获 check 机会，
   API 层结论待定。
3. 后续动作归 M3：配 NDK 并设 `CC_aarch64_linux_android=<ndk>/toolchains/llvm/prebuilt/darwin-x86_64/bin/clang`
   重跑两组 check；预期两组都能推进到 easytier-core 的 check。方案 A 移动端路径不因本检查被否。
4. `probe/Cargo.toml` 已回滚到 ①（v2.7.0 + default features + smoltcp），与 HEAD 无 diff。
