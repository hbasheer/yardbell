use super::{refused, ApiError, AppState};
use crate::ai::Answer;
use crate::journal;
use axum::extract::{Path, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

const LONGEST_ANSWER: usize = 2000;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/api/ai/asks/{conversation}/{ask}", post(answer))
}

fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}

// What the person said, in words for the log, and the answer as it is kept.
fn said(ask: &Value, answer: Answer) -> Result<(String, Answer), ApiError> {
    match (answer.key, answer.text) {
        (Some(key), None) => {
            let choices = ask["choices"].as_array().into_iter().flatten();
            let label = choices
                .into_iter()
                .find(|c| c["key"] == key.as_str())
                .and_then(|c| c["label"].as_str())
                .ok_or_else(|| bad("That is not one of its choices"))?;
            let kept = Answer {
                key: Some(key),
                text: None,
            };
            Ok((label.to_string(), kept))
        }
        (None, Some(text)) => {
            let text = text.trim();
            if text.is_empty() || text.chars().count() > LONGEST_ANSWER {
                return Err(bad("Write an answer of 1 to 2000 characters"));
            }
            let kept = Answer {
                key: None,
                text: Some(text.to_string()),
            };
            Ok((text.to_string(), kept))
        }
        _ => Err(bad("Answer with one of its choices or in words, not both")),
    }
}

async fn answer(
    AxState(app): AxState<Arc<AppState>>,
    Path((conversation, ask)): Path<(String, String)>,
    Json(answer): Json<Answer>,
) -> Result<Response, ApiError> {
    let missing = || ApiError(StatusCode::NOT_FOUND, "There is no such question".into());
    if !app.dispatch.is_ai(&conversation) {
        return Err(missing());
    }
    let event = app
        .dispatch
        .ask_event(&conversation, &ask)
        .ok_or_else(missing)?;
    if event["status"] != "open" {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "it was already answered".into(),
        ));
    }
    let (words, kept) = said(&event, answer)?;
    let answered = app
        .dispatch
        .answer_ask(&conversation, &ask, &kept)
        .map_err(refused)?;
    let question = answered["question"].as_str().unwrap_or_default();
    app.journal
        .record(journal::ai::answered(&conversation, question, &words));
    app.state.touch();
    Ok(Json(json!({ "ok": true, "ask": answered })).into_response())
}
