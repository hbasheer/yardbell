use super::{refused, ApiError, AppState};
use crate::ai::answers::{self, Refused, Remembered, Scope};
use crate::ai::place::{of_work, Place, Seen};
use crate::ai::wake::{self, Event, Look};
use crate::ai::{AiWork, Answer};
use crate::config::Config;
use crate::journal::{self, Entry};
use crate::snapshot::Activity;
use axum::extract::{Path, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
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
    if !crate::agent_mode::works_anywhere(&cfg) && app.wakes.holds_nothing() {
        app.wakes.rest();
        return Vec::new();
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
    for work in app.wakes.stuck_at_start() {
        let conversation = app
            .dispatch
            .ai_conversation_of(&work.key)
            .unwrap_or_default();
        app.journal
            .record(journal::ai::stuck(&conversation, &work.title));
    }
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
                        true => turn_failed(&app, &id, &work),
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

pub(crate) fn turn_failed(app: &AppState, conversation: &str, work: &AiWork) {
    if app.wakes.put_back(&work.key, true) {
        app.journal
            .record(journal::ai::stuck(conversation, &work.title));
    }
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/ai/asks/{conversation}/{ask}", post(answer))
        .route("/api/ai/asks/{conversation}/{ask}/dismiss", post(dismiss))
        .route("/api/ai/work/{conversation}/send-back", post(send_back))
        .route(
            "/api/ai/sessions/{machine}/{name}/conversation",
            get(of_session),
        )
        .route("/api/ai/runs/{id}/conversation", get(of_run))
        .route("/api/ai/answers", get(list_answers))
        .route(
            "/api/ai/answers/{id}",
            put(edit_answer).delete(delete_answer),
        )
        .route("/api/ai/answers/{id}/undo", post(undo_answer))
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

fn open_ask(app: &AppState, conversation: &str, ask: &str) -> Result<Value, ApiError> {
    let missing = || ApiError(StatusCode::NOT_FOUND, "There is no such question".into());
    if !app.dispatch.is_ai(conversation) {
        return Err(missing());
    }
    let event = app
        .dispatch
        .ask_event(conversation, ask)
        .ok_or_else(missing)?;
    if event["status"] != "open" {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "it was already answered".into(),
        ));
    }
    Ok(event)
}

fn remember_from(
    app: &AppState,
    cfg: &Config,
    conversation: &str,
    ask: &Value,
    answer: &str,
    choice: Option<String>,
    dismissed: bool,
) -> Option<Entry> {
    let question = ask["question"].as_str().unwrap_or_default();
    let Some(key) = ask["key"].as_str().filter(|k| !k.is_empty()) else {
        let why = "it was asked before Yardbell remembered answers";
        let about = ask["about"]
            .as_str()
            .filter(|a| !a.is_empty())
            .unwrap_or(question);
        return dismissed.then(|| journal::ai::not_remembered(conversation, about, why, true));
    };
    let about = ask["about"].as_str().unwrap_or(key);
    let Ok(scope) = serde_json::from_value::<Scope>(ask["scope"].clone()) else {
        let why = "Yardbell could not tell where this work is";
        return Some(journal::ai::not_remembered(
            conversation,
            about,
            why,
            dismissed,
        ));
    };
    let words = scope.words(cfg);
    let given = Remembered {
        id: String::new(),
        about: about.to_string(),
        key: key.to_string(),
        scope,
        question: question.to_string(),
        answer: answer.to_string(),
        choice,
        dismissed,
        conversation: conversation.to_string(),
        ask: ask["id"].as_str().unwrap_or_default().to_string(),
        at: chrono::Local::now().to_rfc3339(),
        edited: None,
        replaced: None,
    };
    Some(match app.answers.remember(given) {
        Ok(r) if dismissed => journal::ai::dismissed(&r, &words),
        Ok(r) => journal::ai::remembered(&r, &words),
        Err(refused) => {
            journal::ai::not_remembered(conversation, about, &refused.message(), dismissed)
        }
    })
}

// News held for work that left the AI would wake it once that work is over, on work that was
// never its own again. Work that is over already has no place, so its answer still goes on.
pub(crate) fn wake_if_the_ais(app: &AppState, work: &AiWork, event: Event) {
    if let Ok(cfg) = app.config() {
        let place = crate::mcp::with_seen(app, &cfg, |seen| of_work(seen, &work.key));
        if matches!(place, Place::Yours | Place::Human) {
            return;
        }
    }
    app.wakes.push(work, event);
}

// The card answers every ticket that joined it, so each of their works wakes too.
fn wake_all(app: &AppState, conversation: &str, joined: &[String], event: &Event) {
    let works = std::iter::once(conversation)
        .chain(joined.iter().map(String::as_str))
        .filter_map(|c| app.dispatch.ai_work(c));
    for work in works {
        wake_if_the_ais(app, &work, event.clone());
    }
}

async fn answer(
    AxState(app): AxState<Arc<AppState>>,
    Path((conversation, ask)): Path<(String, String)>,
    Json(answer): Json<Answer>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let event = open_ask(&app, &conversation, &ask)?;
    let (words, kept) = said(&event, answer)?;
    let choice = kept.key.clone();
    let answered = app
        .dispatch
        .answer_ask(&conversation, &ask, &kept)
        .map_err(refused)?;
    let question = answered["question"].as_str().unwrap_or_default();
    app.journal
        .record(journal::ai::answered(&conversation, question, &words));
    // Stored before the card's joined asks settle and the AI wakes, so an ask on the same subject
    // finds the answer instead of opening a second card.
    if let Some(entry) = remember_from(&app, &cfg, &conversation, &answered, &words, choice, false)
    {
        app.journal.record(entry);
    }
    let settled = json!({ "status": answered["status"], "answer": answered["answer"] });
    let joined = app.dispatch.settle_joined(&conversation, &ask, &settled);
    let woken = Event::Answered {
        question: question.to_string(),
        answer: words.clone(),
    };
    wake_all(&app, &conversation, &joined, &woken);
    app.state.touch();
    Ok(Json(json!({ "ok": true, "ask": answered })).into_response())
}

async fn dismiss(
    AxState(app): AxState<Arc<AppState>>,
    Path((conversation, ask)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    open_ask(&app, &conversation, &ask)?;
    let dismissed = app
        .dispatch
        .dismiss_ask(&conversation, &ask)
        .map_err(refused)?;
    let joined = app
        .dispatch
        .settle_joined(&conversation, &ask, &json!({ "status": "dismissed" }));
    if let Some(entry) = remember_from(&app, &cfg, &conversation, &dismissed, "", None, true) {
        app.journal.record(entry);
    }
    let question = dismissed["question"].as_str().unwrap_or_default();
    let woken = Event::Dismissed {
        question: question.to_string(),
    };
    wake_all(&app, &conversation, &joined, &woken);
    app.state.touch();
    Ok(Json(json!({ "ok": true, "ask": dismissed })).into_response())
}

fn refused_answer(r: Refused) -> ApiError {
    let status = match r {
        Refused::Missing => StatusCode::NOT_FOUND,
        Refused::Taken(_) => StatusCode::CONFLICT,
        Refused::Bad(_) => StatusCode::BAD_REQUEST,
    };
    ApiError(status, r.message())
}

fn listed(cfg: &Config, r: &Remembered) -> Value {
    let mut v = json!(r);
    v["where"] = json!(r.scope.words(cfg));
    v["day"] = json!(answers::day(&r.at));
    v
}

async fn list_answers(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let kept: Vec<Value> = app.answers.list().iter().map(|r| listed(&cfg, r)).collect();
    let scopes: Vec<Value> = answers::scopes(&cfg)
        .into_iter()
        .map(|(scope, words)| json!({ "scope": scope, "words": words }))
        .collect();
    Ok(Json(json!({
        "answers": kept,
        "scopes": scopes,
        "problem": app.answers.problem(),
    }))
    .into_response())
}

#[derive(serde::Deserialize)]
struct Edited {
    answer: String,
    scope: Scope,
}

async fn edit_answer(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<Edited>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let words = req.scope.words(&cfg);
    let r = app
        .answers
        .edit(&id, &req.answer, req.scope, &words, chrono::Local::now())
        .map_err(refused_answer)?;
    app.journal.record(journal::ai::answer_edited(&r, &words));
    Ok(Json(listed(&cfg, &r)).into_response())
}

async fn delete_answer(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let r = app.answers.delete(&id).map_err(refused_answer)?;
    app.journal.record(journal::ai::forgot(&r, false, None));
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn undo_answer(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let undone = app
        .answers
        .get(&id)
        .ok_or_else(|| refused_answer(Refused::Missing))?;
    let restored = app.answers.undo(&id).map_err(refused_answer)?;
    app.journal
        .record(journal::ai::forgot(&undone, true, restored.as_ref()));
    let restored = restored.map(|r| listed(&cfg, &r));
    Ok(Json(json!({ "restored": restored })).into_response())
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
        .map_err(refused)?
        .ok_or_else(|| ApiError(StatusCode::CONFLICT, "It was already sent back.".into()))?;
    app.journal
        .record(journal::ai::sent_back(&conversation, line));
    let event = Event::SentBack {
        line: line.to_string(),
    };
    app.wakes.push(&work, event);
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}
