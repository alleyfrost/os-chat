# M1 Task 2 — hub 预检结论（R2 决策门）

日期：2026-10-10 · 环境：macOS (aarch64, 非 root, `no_tun=true`) · easytier git tag v2.7.0（与 M0 同一把 lock）
复现：`bash scripts/m1/hub_preflight.sh` → 末行 `HUB PREFLIGHT + CONCURRENT PASS`（本次实测全程通过，无失败分支触发）。

## 结论一览

| 判定项 | 结果 | 证据 |
|---|---|---|
| hub 无 `[network_identity]` 能否启动并作为 peer 被接入 | **YES** | hub 实例 0.2s 就绪（`[hub] instance running`），两个带身份 client `peer = tcp://127.0.0.1:11010` 均正常入网组网 |
| 同网双 client 经 hub 的数据面连通 | **YES** | cli-2→cli-1 8MB 经 hub 转发，`CLIENT-2-SENT sha256=4c17898c47e67206e412a8092e4a8d33f29ae6bf775a58072cb483428049cf21` == `CLIENT-1-GOT sha256=<同值>`（脚本层 grep 硬比对） |
| 异网 client（同 hub、`m1-iso`）访问 `10.77.0.1:10022` 是否被拒 | **YES（被拒）** | `ISOLATE-OK DataPlaneError { kind: NoOverlayRoute, message: "destination has no EasyTier overlay route" }`，隔离退出码 0 |
| 真并发全双工（M0 遗留补验） | **PASS** | 同进程双实例、两 stream（虚拟口 10023/10024）**同时**双向各 256MB、pattern 不同：A→B `0xAB` sha256=`82b3976ee70d376108706cae05c4a18885db315b278d3f8f318f2536533bcb28`，B→A `0xCD` sha256=`65fdbcd7cd5eaceb364edabc53408f1058b104179648ce7679b40bdf79d46563`；四条半（2 发 2 收）send==recv==独立现算 `sha_of(pattern,256)` 全等，打印 `CONCURRENT PASS (2x256MB simultaneous)` |

## 关键判定细节

1. **R2 不触发。** easytier v2.7.0 的 hub 实例允许**不带网络身份**运行并接受带身份 client 的 peer 接入；跨 client 数据面转发按「client 各自持有的 network_name/secret」做门禁，hub 本身无需身份。
2. **隔离是网络级、即时拒绝**：异网 client 的 `data_plane_tcp_connect` 直接返回 `NoOverlayRoute`（"destination has no EasyTier overlay route"），不是 5s 超时——拒绝判定为结构性而非运气。测试时接收侧 `10.77.0.1:10022` 真实在监听（脚本重新拉起 C1B 后才跑 isolate），排除了「主机没起」假阳性。
3. **并发全双工成立**：双向 256MB 同时跑、口不同（10023/10024）、pattern 不同，四条半 sha 全等且与独立于传输的现算 sha 一致。M0「只测过顺序两向」的遗留项就此关闭。

## Task 8/9 拓扑决定（照此执行，无需读探针代码）

- **集成测试采用 hub 拓扑**：四进程 = 1×hub（无身份，仅监听物理 TCP 口）+ 3×设备（各自带同一 circle 身份、peer 指 hub）。R2 回退（intro-svc 下发物理 listener URI、同机直连）**不启用**，仅当后续升级 easytier 版本导致 hub 预检脚本失败时重新评估。
- **circle 隔离语义由 easytier 网络身份原生保证**：intro-svc 分配「一 circle 一 network_name/secret」即可，不同 circle 的设备互相拿不到数据面路由（NoOverlayRoute），无需在 osnet/osctl 层自建访问控制来防跨圈直连。
- **虚拟端口分配须避开已占用口**：探针用过 10022（hub 转发测试）与 10023/10024（并发测试）；Task 8/9 的 serve 口请从其他号段选取并在集成脚本里做 `lsof` 预检（本脚本同款做法）。
- **物理 listener 端口（本机 11010）在真实部署 = hub/VPS 公开口**；Task 10 VPS 清单按「hub 无身份、secret 只在设备侧」设计，hub 泄露不构成 circle 内容泄露。
- **并发方向性**：同机双工无吞吐/正确性问题，Task 9 全双工 ping-pong 验收可直接依赖该性质。

## 运行注意事项（脚本已内置，人读版）

- 非 root macOS 下所有 TOML 必须 `[flags] no_tun = true`（M0 已验证，缺则实例起不来）。
- `data_plane_tcp_bind/connect` 前必须轮询 `is_ready()`/`latest_error()`（30s 硬失败）。
- 接收侧 EOF 依赖发送侧显式 `shutdown()`（只 flush 永不结束读）。
- 进程退出时 stderr 出现的 `quinn::endpoint: I/O error: socket closed` 为拆除期噪声，不影响判定（结论只 grep stdout 标记行）。
