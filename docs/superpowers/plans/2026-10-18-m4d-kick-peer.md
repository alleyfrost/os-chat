# M4d 移出圈子（Kick Peer）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让圈内任意设备能把另一台设备移出圈子——长按设备节点弹「移出圈子」，服务端 DELETE 他机行 + bump roster_version，被踢设备靠 supervisor 新增的 roster watch 感知自己消失并自动退圈。

**Architecture:** 服务端加 `DELETE /v1/circles/:nn/devices/:hostname`（Bearer 鉴权 + 跨圈/自踢/不存在三态拒绝），DB 复用 `leave_device` 非 owner 分支语义。app 的 `circle_kick` IPC 命令把「踢完 + 立即 roster poll + 回名单快照」打包，前端只调一次 IPC。被踢设备的感知走 supervisor 新 spawn 的 roster.state_watch() 任务，检测 `prev_has_self && !cur_has_self`，发专用 `EV_KICKED="circle:kicked"` 事件（**不**复用 `EV_CIRCLE`/`errorCopy`——那会污染重试环），前端 `state.kicked` 单独画一条 banner。

**Tech Stack:** Rust (axum/sqlx/tokio/tauri), Vue 3 (Composition API), node:test

**Spec:** [docs/superpowers/specs/2026-10-18-m4d-kick-peer-design.md](../specs/2026-10-18-m4d-kick-peer-design.md)

> **终审更正（以 spec 为准，此处两段的描述已作废）**：①被踢感知不走 `state_watch()` 检 `prev_has_self && !cur_has_self`——
> kick 硬删 `devices` 行后受害者鉴权即 401，`poll_once` 的 `.error_for_status()?` 把成功路径整个跳过，
> 那份 watch 永不更新。改为 osnet 命中 401 置 `revoked` watch → supervisor 订阅 → `EV_KICKED` + teardown（spec §2.4，C1）。
> ②`circle_kick` 的回包**不是**权威名单：`poll_now()` 只是 `notify_one()`，`snap()` 读到的可能仍是踢前那一帧，
> 前端因此做乐观移除而非 `applyPeers` 覆盖（spec §2.3/§2.5，I4）。
> ③错误键**要**新增变体：下方 Global Constraints 的「不新增 ApiError 变体」已被终审 I5 推翻——
> `422 invalid_request` / `404 code_not_found` 会让客户端文案表把「你点了自己」答成「服务暂时不可用」、
> 把「设备不在圈里」答成「匹配码不存在」。改为 `SelfKick`(422) / `DeviceNotFound`(404)，**状态码口径不变**。
> ④匹配码权限面放宽（I6）：`owner_for_code` → `member_for_code`，去掉 `hostname=="dev-1"` 硬门。
> 由此两处既有拒绝文案（「不是圈主」「只有圈主能邀请」）成了假话，一并改说「这台设备上没有保存匹配码」。

## Global Constraints

- **错误体一律** `{"error": "<code>"}` + `ApiError` 状态码映射；状态码与现有 roster/leave 同口径（跨圈 `Unauthorized`=401、自踢 422、踢不存在 404）。
  ~~不新增 ApiError 变体~~ → **终审 I5 改判**：新增 `SelfKick`(422) / `DeviceNotFound`(404) 两个键，状态码不变，只为让客户端文案表说出对口的话。见上方终审更正 ③。
- **文案单源**：所有面向用户的字符串走 `osshare::error::user_copy` 或前端 `state.js` 常量；**绝不**把上游 HTTP body / status / headers 拼进 IPC 返回值（spec §9）。
- **secret/device_token 不进日志**：tracing 行只记事件名与 hostname/network_name，**不**记 device_token、不记完整 roster 响应（spec §9）。
- **TDD**：每个 Task 先写失败测试，再写最小实现，再跑绿。绝不写实现先于测试。
- **cargo build/test 全绿 + 0 warnings**：新增代码不许 `unwrap()` on `Result`/`Option`（除非锁中毒后 `into_inner`，与既有口径同）。
- **frontend node --test 全绿**：新增 store/state 逻辑走纯函数 + 单测，组件层只接线不写判据。
- **Arc<Hub> 归属纪律**：roster watch 任务只持 `Arc<RosterSync>` + `AppHandle` + `AppState` clone，**不**持 `Arc<Hub>`——否则 `shutdown` 的 `try_unwrap` 合法失败（supervisor.rs:224 顶注）。
- **被踢拆除复用 leave_circle 的 teardown 逻辑**：抽出 `teardown_plane_and_osnet(state, handle) -> ()` 共用函数（见 Task 7），避免两处复制 70 行 plane+osnet 拆除代码。
- **事件名常量**：`EV_KICKED = "circle:kicked"`，前端 `ipc.js` 与 Rust `supervisor.rs` 两侧逐字对齐（与 `EV_CIRCLE` 等既有常量同款）。
- **commit 粒度**：一个 Task 一个 commit，commit message 用 `feat(m4d-tn):` 前缀，与既有 m4b/m4c 同款。

---

## File Structure

| 文件 | 改动 | 由哪个 Task 触碰 |
|------|------|------------------|
| `crates/intro-svc/src/db.rs` | 加 `kick_device(nn, hostname)` 公开方法 | T1 |
| `crates/intro-svc/src/api.rs` | 加 `kick` handler | T1 |
| `crates/intro-svc/src/lib.rs` | 在 `router_with_config` 注册 kick 路由 | T1 |
| `crates/intro-svc/tests/circles.rs` | 加 kick 端点 6 条测试 | T1 |
| `crates/osshare/src/onboard.rs` | 加 `kick(dir, hostname)` HTTP 封装 | T2 |
| `crates/app/src/commands.rs` | 加 `circle_kick` IPC 命令 + 测试 | T3 |
| `crates/app/src/lib.rs` | 注册 `circle_kick` invoke_handler | T3 |
| `crates/app/ui/src/ipc.js` | 加 `circleKick` + 导出 `EV_KICKED` | T4 |
| `crates/app/ui/src/state.js` | 加 `kicked` 字段 + `setKicked`/`clearKicked` | T4 |
| `crates/app/ui/src/store.js` | 加 `kickPeer` action + `EV_KICKED` 订阅 | T4 |
| `crates/app/ui/test/store.test.js` | 加 kickPeer/EV_KICKED 三条测试 | T4 |
| `crates/app/src/supervisor.rs` | 加 `EV_KICKED` 常量 + `teardown_plane_and_osnet` + `spawn_kicked_watch` + 装配点接线 | T5, T6 |
| `crates/app/src/commands.rs` | `leave_circle` 改调 `teardown_plane_and_osnet`（共用） | T6 |
| `crates/app/ui/src/App.vue` | 顶部 banner 加 `state.kicked` 分支 + 「我知道了」按钮 | T7 |
| `crates/app/ui/src/Scene.vue` | `onNodeMenu` 追加「移出圈子」项 | T8 |

---

### Task 1: intro-svc kick 端点（DB + handler + 路由 + 6 条测试）

**Files:**
- Modify: `crates/intro-svc/src/db.rs:168`（加 `kick_device` 方法，紧跟 `leave_device` 之后）
- Modify: `crates/intro-svc/src/api.rs:525`（加 `kick` handler，紧跟 `leave` 之后）
- Modify: `crates/intro-svc/src/lib.rs:128`（在 `.route("/devices/me", delete(api::leave))` 之后追加 kick 路由）
- Test: `crates/intro-svc/tests/circles.rs`（文件末尾追加 `kick_endpoint` 测试函数）

**Interfaces:**
- Consumes: `Db`（既有 `pool: sqlx::SqlitePool`）、`Auth` 提取器（`api.rs:408`）、`ApiError`（`lib.rs:52`，**不新增变体**）
- Produces:
  - `Db::kick_device(&self, network_name: &str, hostname: &str) -> Result<(), sqlx::Error>`
  - `pub async fn kick(State<AppState>, Auth, Path<(String, String)>) -> Result<Response, ApiError>`
  - 路由：`DELETE /v1/circles/{network_name}/devices/{hostname}`

**Context（implementer 必读）**：
- `kick_device` 与 `leave_device` 非 owner 分支逻辑相同——**但语义独立**：kick 不需要 `is_owner` 参数（自踢在 handler 层拦，见下）。
- handler 的鉴权顺序必须与 `roster` handler（api.rs:442）一致：先 `device_by_token` 返 None → 401；再跨圈 → 401；**自踢放在跨圈之后**——因为跨圈先判能避免「用别圈 token 踢他圈设备」误走自踢分支（实际上跨圈返回 401 后不会走到自踢判）。
- **自踢判定**：`hostname == dev.hostname` → `ApiError::InvalidRequest`（422，与 `rename` 空名同码）。
- **踢不存在**：`kick_device` 内部用 `DELETE ... WHERE network_name=? AND hostname=?`，rows affected=0 时返 `ApiError::CodeNotFound`（与 roster handler:458 同款「名实不符按不存在」）。

- [x] **Step 1: Write the failing test**

追加到 `crates/intro-svc/tests/circles.rs` 文件末尾（紧跟在最后一个 `#[tokio::test]` 之后）：

```rust
#[tokio::test]
async fn kick_endpoint() {
    let (a, db) = app().await;
    // 圈 A：owner(dev-1) + dev-2
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k1","secret":"s","display_name":"MBA","platform":"macos"}),
        None,
    ).await;
    let code_a = j["code"].as_str().unwrap().to_string();
    let tok_a1 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code_a}/redeem"),
        serde_json::json!({"display_name":"Studio","platform":"macos"}),
        None,
    ).await;
    let tok_a2 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-2

    // 圈 B：用于跨圈测试
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k2","secret":"s2","display_name":"Other","platform":"macos"}),
        None,
    ).await;
    let tok_b1 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1 of B

    // (1) owner 踢 dev-2 → 200，roster 不再含 dev-2，version +1
    let v_before = sqlx::query_scalar::<_, i64>(
        "SELECT roster_version FROM circles WHERE network_name = 'oschat-k1'"
    ).fetch_one(&db.pool).await.unwrap();
    let (st, j) = del(&a, "/v1/circles/oschat-k1/devices/dev-2", Some(&tok_a1)).await;
    assert_eq!(st, StatusCode::OK, "owner kick dev-2: {j}");
    assert_eq!(j["ok"], true);
    let v_after = sqlx::query_scalar::<_, i64>(
        "SELECT roster_version FROM circles WHERE network_name = 'oschat-k1'"
    ).fetch_one(&db.pool).await.unwrap();
    assert_eq!(v_after, v_before + 1, "roster_version 必须 +1");
    let remaining: Vec<String> = sqlx::query_scalar(
        "SELECT hostname FROM devices WHERE network_name = 'oschat-k1'"
    ).fetch_all(&db.pool).await.unwrap();
    assert!(!remaining.contains(&"dev-2".to_string()), "dev-2 必须已删除");

    // (2) 非 owner 踢他机：先让 dev-3 入圈，再用 dev-1 的 token 已踢不了 dev-2（已踢），
    //     重新建一圈来测对等可踢
    let (_, j) = post(
        &a,
        "/v1/circles",
        serde_json::json!({"network_name":"oschat-k3","secret":"s3","display_name":"MBA","platform":"macos"}),
        None,
    ).await;
    let code_c = j["code"].as_str().unwrap().to_string();
    let tok_c1 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-1
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code_c}/redeem"),
        serde_json::json!({"display_name":"X","platform":"macos"}),
        None,
    ).await;
    let tok_c2 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-2
    let (_, j) = post(
        &a,
        &format!("/v1/circles/{code_c}/redeem"),
        serde_json::json!({"display_name":"Y","platform":"macos"}),
        None,
    ).await;
    let tok_c3 = j["device"]["device_token"].as_str().unwrap().to_string(); // dev-3
    // dev-2（非 owner）踢 dev-3 → 200（对等可踢）
    let (st, _) = del(&a, "/v1/circles/oschat-k3/devices/dev-3", Some(&tok_c2)).await;
    assert_eq!(st, StatusCode::OK, "非 owner kick dev-3 必须成功（对等可踢）");

    // (3) 自踢：dev-1 踢自己 → 422
    let (st, j) = del(&a, "/v1/circles/oschat-k3/devices/dev-1", Some(&tok_c1)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "自踢必须 422: {j}");
    assert_eq!(j["error"], "invalid_request");

    // (4) 跨圈：用圈 B 的 token 踢圈 A 的（已不存在的）dev-2 → 401（不泄露圈子存在性）
    let (st, j) = del(&a, "/v1/circles/oschat-k1/devices/dev-2", Some(&tok_b1)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "跨圈必须 401: {j}");
    assert_eq!(j["error"], "unauthorized");

    // (5) 踢不存在：踢 dev-99 → 404
    let (st, j) = del(&a, "/v1/circles/oschat-k3/devices/dev-99", Some(&tok_c1)).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "踢不存在必须 404: {j}");
    assert_eq!(j["error"], "code_not_found");

    // (6) 无 token → 401
    let (st, j) = del(&a, "/v1/circles/oschat-k3/devices/dev-2", None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(j["error"], "unauthorized");
}
```

- [x] **Step 2: Run test to verify it fails**

Run: `cargo test -p intro-svc --test circles kick_endpoint -- --nocapture`
Expected: FAIL — 编译错误（`kick` handler 不存在，路由 404 返 `code_not_found` 而非 `ok:true`，第 1 条断言炸在 `StatusCode::OK`）。

- [x] **Step 3: Implement `kick_device` in db.rs**

在 `crates/intro-svc/src/db.rs` 的 `leave_device` 方法**之后**（line 168 `}` 之后，紧接 `}` 闭合 impl 块之前——注意 impl 块还在，加在 `leave_device` 与 impl 闭合 `}` 之间）追加：

```rust
    /// 删他机设备行并 bump roster_version（kick 端点专用）。
    /// 与 `leave_device` 非 owner 分支同构：单行 DELETE + version bump。
    /// rows affected=0 时调用方判 `CodeNotFound`——名实不符按不存在（与 roster 同口径）。
    /// **不接收 is_owner**：自踢在 handler 层拦（spec §2.1），DB 层只管删他机。
    pub(crate) async fn kick_device(
        &self,
        network_name: &str,
        hostname: &str,
    ) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query("DELETE FROM devices WHERE network_name = ? AND hostname = ?")
            .bind(network_name)
            .bind(hostname)
            .execute(&mut *tx)
            .await?;
        let rows = res.rows_affected();
        if rows == 0 {
            // 不存在不 bump version——避免「踢空气」把对端 roster 拉一遍
            tx.rollback().await?;
            return Ok(0);
        }
        sqlx::query("UPDATE circles SET roster_version = roster_version + 1 WHERE network_name = ?")
            .bind(network_name)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows)
    }
```

返回 `u64`（rows_affected）让 handler 判 0→CodeNotFound。

- [x] **Step 4: Implement `kick` handler in api.rs**

在 `crates/intro-svc/src/api.rs` 的 `leave` handler **之后**（line 525 `}` 之后）追加：

```rust
/// DELETE /v1/circles/{network_name}/devices/{hostname} —— Bearer 设备 token：
/// 圈内任意设备踢任意他机（spec §2.1 对等可踢，不验 owner 身份）。
/// 自踢 → 422 invalid_request（自退走 `/devices/me`，语义不同）；
/// 跨圈 → 401 unauthorized（不泄露圈子存在性）；
/// 踢不存在 → 404 code_not_found（与 roster handler 同口径）。
pub async fn kick(
    State(st): State<AppState>,
    auth: Auth,
    Path((nn, hostname)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let Some(dev) = st.db.device_by_token(&auth.token).await? else {
        return Err(ApiError::Unauthorized);
    };
    if dev.network_name != nn {
        return Err(ApiError::Unauthorized); // 跨圈：与 roster 同码，不泄露圈子存在性
    }
    if dev.hostname == hostname {
        return Err(ApiError::InvalidRequest); // 自踢：422，与 rename 空名同码
    }
    let rows = st.db.kick_device(&nn, &hostname).await?;
    if rows == 0 {
        return Err(ApiError::CodeNotFound); // 名实不符按不存在
    }
    Ok(Json(json!({ "ok": true })).into_response())
}
```

- [x] **Step 5: Register route in lib.rs**

在 `crates/intro-svc/src/lib.rs:128` 的 `.route("/devices/me", delete(api::leave))` 之后追加一行：

```rust
        .route("/circles/{network_name}/devices/{hostname}", delete(api::kick));
```

注意：原行尾 `;` 改成 `,` 续行——见 `lib.rs:120-128` 的既有 8 条 `.route(...)` 链式风格，每条尾随 `,`。

- [x] **Step 6: Run test to verify it passes**

Run: `cargo test -p intro-svc --test circles kick_endpoint -- --nocapture`
Expected: PASS — 6 条断言全绿。

- [x] **Step 7: Run full crate test suite to verify no regression**

Run: `cargo test -p intro-svc -- --nocapture`
Expected: 全部 PASS，0 failures。

- [x] **Step 8: Run clippy + build check**

Run: `cargo clippy -p intro-svc --all-targets -- -D warnings`
Expected: 0 warnings。

Run: `cargo build -p intro-svc`
Expected: 编译通过。

- [x] **Step 9: Commit**

```bash
git add crates/intro-svc/src/db.rs crates/intro-svc/src/api.rs crates/intro-svc/src/lib.rs crates/intro-svc/tests/circles.rs
git commit -m "feat(m4d-t1): intro-svc kick 端点——对等可踢 + 三态拒绝 + 6 条测试"
```

