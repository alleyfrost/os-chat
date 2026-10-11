//! 13 条 #[tauri::command]（spec §6）。命令一律：读状态 → 干活 → 出错返回固定中文。
//! 本任务只落地 `circle_status`；其余 12 条在 Task 5。

use tauri::State;

use crate::dto::{circle_dto, CircleDto};
use crate::state::AppState;
use crate::supervisor::{load_config, LoadOutcome};

/// 顶栏与恢复横幅的唯一读法：一次调用拿到 joined/ready/recovered/errorCopy。
/// 它**不**是错误源——未入网也返回 Ok（`joined=false`），因为那是初始态而不是故障。
#[tauri::command]
pub async fn circle_status(state: State<'_, AppState>) -> Result<CircleDto, String> {
    let dir = state.dir();
    let loaded = load_config(&dir).await;
    let cfg = match &loaded {
        LoadOutcome::Ok(c) => Some(c),
        _ => None,
    };
    let joined = matches!(loaded, LoadOutcome::Ok(_));
    Ok(circle_dto(
        cfg,
        joined,
        state.has_hub(),
        state.recovered(),
        state.error(),
    ))
}
