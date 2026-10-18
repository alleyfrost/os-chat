//! intro-svc：圈子创建 / 匹配码兑换 / 虚IP分配器 / 码生命周期（M1 Task 5）。
//! Task 6 在 `router` 之上挂 roster/seen 端点，Task 7 的 osctl 经 HTTP 调用。

pub mod codes;
pub mod db;

pub(crate) mod api;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde_json::json;

pub use codes::Limiter;
pub use db::Db;

/// 服务配置。bootstrap_peers / intro_url_pub 来自 env（测试注入点，见
/// `router_with_config`）；db_path 由 `--db` 传入。
#[derive(Debug, Clone)]
pub struct Config {
    pub db_path: String,
    pub bootstrap_peers: Vec<String>,
    pub intro_url_pub: String,
}

impl Config {
    /// env `INTRO_BOOTSTRAP_PEERS`（逗号分隔）/ `INTRO_URL`。缺省：空列表、空 URL。
    pub fn from_env() -> Self {
        Self {
            db_path: "intro.sqlite".to_string(),
            bootstrap_peers: std::env::var("INTRO_BOOTSTRAP_PEERS")
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            intro_url_pub: std::env::var("INTRO_URL").unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AppState {
    pub(crate) db: Db,
    pub(crate) limiter: Limiter,
    pub(crate) cfg: Config,
}

/// 可区分的错误族：JSON 体 `{"error": "<variant snake_case>"}`。
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("code_not_found")]
    CodeNotFound,
    /// M4d（I5）：kick 的目标设备不在本圈——与 `CodeNotFound` 分键。同一个 404 折叠成
    /// 「匹配码不存在」会让踢人这条根本没有码的路径答非所问（客户端文案表按 key 选人话）。
    #[error("device_not_found")]
    DeviceNotFound,
    #[error("code_expired")]
    CodeExpired,
    #[error("code_used")]
    CodeUsed,
    #[error("circle_full")]
    CircleFull,
    #[error("circle_exists")]
    CircleExists,
    #[error("rate_limited")]
    RateLimited,
    #[error("unauthorized")]
    Unauthorized,
    #[error("invalid_request")]
    InvalidRequest,
    /// M4d（I5）：自踢。同样是 422，但不能与「名字为空」共用 key——
    /// 客户端表只能按 key 选人话，共用就会把用户的操作错误报成「服务暂时不可用」。
    #[error("self_kick")]
    SelfKick,
    #[error("internal")]
    Internal,
    /// 数据库错误：对外统一 `internal`，不回显驱动细节（防泄露绑定值）。
    #[error("database error")]
    Db(#[from] sqlx::Error),
}

impl ApiError {
    fn code(&self) -> &'static str {
        match self {
            ApiError::CodeNotFound => "code_not_found",
            ApiError::DeviceNotFound => "device_not_found",
            ApiError::CodeExpired => "code_expired",
            ApiError::CodeUsed => "code_used",
            ApiError::CircleFull => "circle_full",
            ApiError::CircleExists => "circle_exists",
            ApiError::RateLimited => "rate_limited",
            ApiError::Unauthorized => "unauthorized",
            ApiError::InvalidRequest => "invalid_request",
            ApiError::SelfKick => "self_kick",
            ApiError::Internal | ApiError::Db(_) => "internal",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self {
            ApiError::CodeNotFound => StatusCode::NOT_FOUND,
            ApiError::DeviceNotFound => StatusCode::NOT_FOUND,
            ApiError::CodeExpired | ApiError::CodeUsed => StatusCode::GONE,
            ApiError::CircleFull | ApiError::CircleExists => StatusCode::CONFLICT,
            ApiError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ApiError::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiError::InvalidRequest => StatusCode::UNPROCESSABLE_ENTITY,
            ApiError::SelfKick => StatusCode::UNPROCESSABLE_ENTITY,
            ApiError::Internal | ApiError::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "error": self.code() }))).into_response()
    }
}

/// `POST /v1/circles`、`POST /v1/circles/:code/redeem`、`POST /v1/circles/:code/refresh`、
/// `DELETE /v1/circles/:code`。Config 走 `Config::from_env()`。
pub fn router(db: Db) -> Router {
    router_with_config(db, Config::from_env())
}

/// Config 显式注入版（测试/部署用）。
pub fn router_with_config(db: Db, cfg: Config) -> Router {
    let state = AppState {
        db,
        limiter: Limiter::new(),
        cfg,
    };
    let routes = Router::new()
        .route("/circles", post(api::create))
        .route("/circles/{code}/redeem", post(api::redeem))
        .route("/circles/{code}/refresh", post(api::refresh))
        .route("/circles/{network_name}/roster", get(api::roster))
        .route("/circles/{code}", delete(api::revoke))
        .route("/devices/me/seen", post(api::seen))
        .route("/devices/me", patch(api::rename))
        .route("/devices/me", delete(api::leave))
        .route("/circles/{network_name}/devices/{hostname}", delete(api::kick));
    Router::new().nest("/v1", routes).with_state(state)
}
