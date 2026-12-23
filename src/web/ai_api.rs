use super::{refused, ApiError, AppState};
use crate::ai::place::{of_work, Place, Seen};
use crate::ai::wake::{self, Event, Look};
use crate::ai::{AiWork, Answer};
use crate::journal;
use crate::snapshot::Activity;
use axum::extract::{Path, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;

const LONGEST_ANSWER: usize = 2000;
const LONGEST_LINE: usize = 500;
const TICK: Duration = Duration::from_secs(10);
const HUMAN_NOW: &str = "It is in a Human place now, where the AI does not work.";

pub fn start_loop(app: Arc<AppState>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app).await;
        }
    })
}

pub(crate) fn due_now(app: &AppState) -> Vec<(AiWork, Vec<Event>)> {
    if app.stop.is_on() {
        return Vec::new();
    }
    let Ok(cfg) = app.config() else {
        return Vec::new();
    };
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    let runs = app.pipelines.runs();
    let up: Vec<&str> = view
        .machines
        .iter()
        .filter(|m| m.up)
        .map(|m| m.name.as_str())
        .collect();
    if let Err(e) = app
        .fenced
        .observe(&view.sessions, &up, chrono::Local::now())
    {
        tracing::warn!(error = %e, "could not let go of ended sessions' fence marks");
    }
    let screens: HashMap<String, String> = view
        .sessions
        .iter()
        .filter(|s| s.activity == Activity::Blocked)
        .filter_map(|s| Some((s.id.clone(), app.state.screen(&s.machine, &s.id)?)))
        .collect();
    let seen = Seen {
        cfg: &cfg,
        hands: &app.hands,
        fenced: &app.fenced,
        sessions: &view.sessions,
        runs: &runs,
    };
    app.wakes.notice(&Look {
        seen: &seen,
        screens: &screens,
        up: &up,
    });
    let (paused, stopped) = (app.ai_pause.is_on(), app.stop.is_on());
    app.wakes.due(&app.dispatch, |key| {
        app.wakes.may(&seen, key, paused, stopped)
    })
}

async fn round(app: &Arc<AppState>) {
    super::ai_takes::forget_what_left(app);
    super::ai_takes::look(app, chrono::Local::now(), false).await;
    let due = due_now(app);
    if due.is_empty() {
        return;
    }
    let Ok(cfg) = app.config() else {
        for (work, _) in due {
            app.wakes.put_back(&work.key, false);
        }
        return;
    };
    let integrations = crate::mcp_integrations::names(&cfg);
    for (work, events) in due {
        let id = app.dispatch.ai_conversation(&work);
        let started = app
            .dispatch
            .ai_turn(
                &id,
                &wake::words(&events),
                cfg.port,
                &cfg.dispatch,
                integrations.as_deref(),
            )
            .await;
        match started {
            Ok((_, mut rx)) => {
                let app = app.clone();
                tokio::spawn(async move {
                    // A turn someone stopped was meant to end.
                    let mut failed = false;
                    while let Some(event) = rx.recv().await {
                        failed |= event["role"] == "error" && event["text"] != "stopped";
                    }
                    match failed {
                        true => app.wakes.put_back(&work.key, true),
                        false => app.wakes.told(&work.key),
                    }
                    app.state.touch();
                });
            }
            Err(e) => {
                tracing::warn!(error = %e, work = %work.key, "the AI could not start a turn");
                app.wakes.put_back(&work.key, false);
            }
        }
    }
    app.state.touch();
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/ai/asks/{conversation}/{ask}", post(answer))
        .route("/api/ai/work/{conversation}/send-back", post(send_back))
        .route(
            "/api/ai/sessions/{machine}/{name}/conversation",
            get(of_session),
        )
        .route("/api/ai/runs/{id}/conversation", get(of_run))
}

fn conversation_of(app: &AppState, key: &str) -> Result<Response, ApiError> {
    let id = app.dispatch.ai_conversation_of(key).ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "The AI has no conversation for this work yet.".into(),
        )
    })?;
    Ok(Json(json!({ "id": id })).into_response())
}

async fn of_session(
    AxState(app): AxState<Arc<AppState>>,
    Path((machine, name)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let runs = app.pipelines.runs();
    conversation_of(&app, &crate::agent_mode::key_for(&machine, &name, &runs))
}

async fn of_run(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    conversation_of(&app, &crate::agent_mode::run_key(&id))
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
    if let Some(work) = app.dispatch.ai_work(&conversation) {
        let event = Event::Answered {
            question: question.to_string(),
            answer: words,
        };
        app.wakes.push(&work, event);
    }
    app.state.touch();
    Ok(Json(json!({ "ok": true, "ask": answered })).into_response())
}

#[derive(serde::Deserialize)]
struct SendBack {
    #[serde(default)]
    line: String,
}

async fn send_back(
    AxState(app): AxState<Arc<AppState>>,
    Path(conversation): Path<String>,
    Json(req): Json<SendBack>,
) -> Result<Response, ApiError> {
    let Some(work) = app.dispatch.ai_work(&conversation) else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "There is no such work of the AI".into(),
        ));
    };
    let line = req.line.trim();
    if line.is_empty() || line.chars().count() > LONGEST_LINE {
        return Err(bad("Write a line of 1 to 500 characters"));
    }
    let cfg = app.config()?;
    let place = crate::mcp::with_seen(&app, &cfg, |seen| of_work(seen, &work.key));
    let refusal = match place {
        Place::Yours => Some(crate::dispatch::YOURS_NOW),
        Place::Human => Some(HUMAN_NOW),
        Place::Ai | Place::Nowhere => None,
    };
    if let Some(why) = refusal {
        return Err(ApiError(StatusCode::CONFLICT, why.into()));
    }
    app.dispatch
        .send_back(&conversation, line)
        .map_err(refused)?;
    app.journal
        .record(journal::ai::sent_back(&conversation, line));
    let event = Event::SentBack {
        line: line.to_string(),
    };
    app.wakes.push(&work, event);
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}
