# oschat

**把消息和文件直接送到你自己的另一台设备上——没有一个替你保管内容的服务器。**

同一个 Wi-Fi 下，两台设备点一下就连上（局域网直连，不经过云端）；不在同一个网络时，
用 6 位匹配码组一个小圈子，成员的设备自动组成 overlay，消息与文件在这张网里直传。
服务器只在「你们怎么互相找到」这件事上帮忙，聊天内容与文件从不经过它。

> 状态：早期版本（0.2.x）。macOS 桌面端与 Android 已可用；Windows / iOS 尚未开始。
> 安装包见 [Releases](https://github.com/alleyfrost/os-chat/releases)。

## 能做什么

- **同一 Wi-Fi 直传**：一台打开「扫描局域网」，另一台出现在外圈；点它、开抽屉、发消息/文件。
  对方每条直发都要点一次「接收」，不做静默接收。
- **跨网络组圈**：中心球 →「创建圈子」得到一个 6 位匹配码；另一台输入/扫码加入。
  圈友在线状态与延迟直接标在节点上。
- **离线排队**：圈子里的消息进本机 SQLite outbox，对方不在线也不会丢，上线后补发；
  局域网直发遇到「不可达」也会转成排队，设备重新出现在扫描结果里时自动补发。
- **文件与文本**：拖拽、多选、收件另存；文本可复制，会话打开自动贴到最新一条。
  图片直接在会话里显示（预览读的是应用缓存，不自动另存；点图片或右键才写到你选的位置）。
- **多选与批量**：手机长按任意消息进入多选，桌面右键菜单里也有「多选」；可批量转发到圈内
  在线设备、批量保存、批量删除，BACK 键先退出多选而不是关抽屉。
- **历史管理**：抽屉头「⋯」可清本会话/全部收件（连同图片文件一起从本机删掉），
  或清掉已送达/失败的发送记录；排队中的不会被误删。
- **像系统应用一样常驻**：关窗口收进菜单栏/托盘（消息照常收），托盘菜单里才是真的退出；
  开机自启可选。
- **检查更新**：设置 → 版本 →「检查更新」，读 GitHub Releases 的 latest 与本地版本比较。

## 它是怎么工作的

三条数据面，互不代管：

| 面 | 走哪 | 用途 |
|---|---|---|
| 局域网面 | UDP 7444 发现、TCP 7445 直连 | 同 Wi-Fi 下发现、好友常驻、直发消息/文件 |
| 分享面 | overlay 虚 IP 上的 TCP 7443 | 圈子内消息与文件的可靠投递（outbox 重试） |
| 控制面 | overlay 虚 IP 上的 TCP 7442 | 成员名单、在线心跳、改名同步 |

overlay 由 [EasyTier](https://github.com/EasyTier/EasyTier) 提供（`crates/osnet` 是唯一接触上游的墙），
`no_tun = true`：不建虚拟网卡，数据面走用户态 TCP。发现服务（`crates/intro-svc`）只做建圈、
redeem、roster、seen、kick 这五件事，看不到消息内容。

## 自己构建

前置：Rust stable、Node ≥ 20、npm。桌面需要 Xcode CLT；Android 需要 JDK 17 + SDK/NDK +
`rustup target add aarch64-linux-android`。

```bash
# 前端（先构建，tauri 的 beforeBuildCommand 会复用这份产物）
npm ci --prefix crates/app/ui
npm run build --prefix crates/app/ui

# 桌面包（.app + dmg）
cd crates/app && cargo tauri build --features custom-protocol --bundles app,dmg

# Android release APK（需要 keystore；见 crates/app/gen/android/app/keystore.properties）
cd crates/app && cargo tauri android build --apk --target aarch64 --features custom-protocol
```

`--features custom-protocol` 不能省：漏掉它，产物会去加载 `devUrl`（127.0.0.1:1420），装上就是白屏。

测试与门禁：

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
npm test --prefix crates/app/ui
bash scripts/m4/desktop_bundle.sh   # 桌面：测试 + 前端预算 + 构建 + 产物断言 + dmg
bash scripts/m3/android_apk.sh      # Android debug
```

CI（`.github/workflows/release.yml`）在推送 `v*` 标签时构建 macOS dmg、Windows NSIS 安装包与免安装 zip、Android APK，并挂到 Release。

## 隐私边界

- 内容与文件不经过服务器；发现服务只知道「圈子里有哪些设备、哪些在线」。
- 局域网面默认明文（同一链路内直连）；圈子面使用 EasyTier 的加密隧道。
- 本机数据在 `~/Library/Application Support/oschat/`（macOS）与 App 私有目录（Android）：
  `data.sqlite` 存 inbox/outbox，`oschat.toml` 存设备配置（0600）。
- 公开仓库是**发布镜像**：内部设计稿、验收台账与真机日志不进公开树；开发仓是唯一事实源。

## 已知限制

- 圈子内在线设备列表按主机名合并：同一台设备换名后会短暂显示为两个节点（LAN 面已按 deviceUid 合并）。
- 局域网直发的文件不支持断点续传；超大文件在弱 Wi-Fi 下失败后需重发（圈子面走 outbox，有重试）。
- 发现服务默认指向作者自建实例；自建请改 `oschat.toml` 的 `intro_url`（或首次入圈时用的匹配码来源）。
- 未做端到端加密的局域网面；不信任同一局域网时请用圈子那条路径。

## 目录

```
crates/app          Tauri 2 桌面/Android 壳 + Vue 3 前端（ui/）
crates/osshare      分享面：inbox/outbox/server/client/onboard/store
crates/osnet        EasyTier 封装（上游唯一接触点）
crates/osshare-proto  ShareItem 与帧格式
crates/intro-svc    发现服务（axum + sqlite）
crates/osctl        CLI
docs/DEVELOPMENT.md 架构、协议、生命周期、门禁与排障
```

## 许可证

未附许可证文件；仓库用于分发构建产物与源码审阅。
