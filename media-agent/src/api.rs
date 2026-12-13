use axum::extract::{Path, State};
use axum::http::{header, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::sync::Arc;

use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::manager::{Manager, StreamStatus};
use crate::provider::StartRequest;

#[derive(Clone)]
pub struct AppState {
    pub manager: Arc<Manager>,
    pub config: Arc<Config>,
}

pub fn router(state: AppState) -> Router {
    // 控制接口（Go 调用）需要 shared token；HLS 静态资源与 /healthz 公开。
    let control = Router::new()
        .route("/streams/start", post(start_stream))
        .route("/streams", get(list_streams))
        .route("/streams/{id}", get(get_stream).delete(stop_stream))
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state.clone());

    let hls_root = crate::config::resolve(
        &std::env::current_dir().unwrap_or_default(),
        &state.config.hls_root,
    );
    // 路径已在 main 里按 config 文件目录解析过；这里再次用 base_dir 更准确，
    // 但 main 会把 hls_root 写成绝对路径，因此 resolve 会原样返回。
    let static_files = Router::new()
        .nest_service("/hls", tower_http::services::ServeDir::new(hls_root))
        .layer(middleware::from_fn_with_state(state.clone(), touch_stream));

    control
        .merge(static_files)
        .route("/healthz", get(healthz))
        .layer(middleware::from_fn(add_cors_headers))
        .with_state(state)
}

/// HLS 地址是 9001 端口，页面来自 8080/5173 —— hls.js 要发跨域请求，
/// 必须带 CORS 响应头，否则播放器拿不到 m3u8/ts。
async fn add_cors_headers(req: Request<axum::body::Body>, next: Next) -> Response {
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("*"),
    );
    resp
}

async fn healthz(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "service": "media-agent",
        "token_required": !state.config.server.token.is_empty(),
    }))
}

async fn start_stream(
    State(state): State<AppState>,
    Json(req): Json<StartRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let resp = state.manager.start(req).await?;
    Ok(Json(serde_json::to_value(resp).unwrap_or_default()))
}

async fn list_streams(State(state): State<AppState>) -> Json<Vec<StreamStatus>> {
    Json(state.manager.list().await)
}

async fn get_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<StreamStatus>> {
    Ok(Json(state.manager.get(&id).await?))
}

async fn stop_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    if state.manager.stop(&id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound(format!("stream '{id}' not found")))
    }
}

/// 控制接口鉴权：Authorization: Bearer <token>。
/// HLS 播放鉴权后期加（签发短时效 URL），目前只保护起停流接口。
async fn require_token(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, AppError> {
    let expected = state.config.server.token.trim();
    if expected.is_empty() {
        return Ok(next.run(req).await);
    }
    let provided = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if provided == format!("Bearer {expected}") {
        Ok(next.run(req).await)
    } else {
        Err(AppError::Unauthorized("invalid media service token".to_string()))
    }
}

/// 浏览器请求 /hls/<stream_id>/... 时刷新活跃时间，避免观看中被 idle 回收。
async fn touch_stream(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if let Some(rest) = req.uri().path().strip_prefix("/hls/") {
        let id = rest.split('/').next().unwrap_or("");
        if !id.is_empty() {
            state.manager.touch(id).await;
        }
    }
    next.run(req).await
}
