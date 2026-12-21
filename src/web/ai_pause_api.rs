use super::{ApiError, AppState};
use crate::journal::mode;
use axum::extract::State as AxState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::json;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/api/ai-pause", post(pause).delete(resume))
}

// Only the AI's own decisions wait; no session is stopped and nothing is typed.
async fn pause(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let was_on = app.ai_pause.is_on();
    let paused = app
        .ai_pause
        .set("", chrono::Local::now())
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !was_on {
        app.journal.record(mode::paused());
    }
    app.state.touch();
    Ok(Json(paused).into_response())
}

async fn resume(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let was_on = app.ai_pause.is_on();
    app.ai_pause
        .clear()
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if was_on {
        app.journal.record(mode::resumed());
    }
    app.state.touch();
    Ok(Json(json!({ "resumed": true })).into_response())
}
