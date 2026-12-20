use super::{find_machine, ApiError, AppState};
use crate::journal::{self, Entry};
use crate::snapshot::Activity;
use axum::extract::State as AxState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

// A machine that stopped answering would hold the reply for minutes; the others are done long
// before this.
const PER_AGENT: Duration = Duration::from_secs(20);

pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/api/stop", post(stop).delete(resume))
}

#[derive(Deserialize, Default)]
struct StopReq {
    #[serde(default)]
    why: String,
}

async fn end(app: &AppState, machine: &str, name: &str) -> Result<(), String> {
    let cfg = app.config().map_err(|e| e.1)?;
    let m = find_machine(&cfg, machine).map_err(|e| e.1)?;
    app.state.hand_on(&m.name, name);
    tokio::time::timeout(PER_AGENT, app.sessions.stop(&m, name))
        .await
        .unwrap_or_else(|_| Err(format!("{machine} did not answer in time")))
}

// The flag goes up first, so nothing Yardbell starts from here on gets past it; then what is
// already moving is ended.
async fn stop(
    AxState(app): AxState<Arc<AppState>>,
    body: Option<Json<StopReq>>,
) -> Result<Response, ApiError> {
    let why = body.map(|b| b.0.why).unwrap_or_default();
    let stopped = app
        .stop
        .set(&why, chrono::Local::now())
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let dispatch = app.dispatch.stop_all();
    let runs = app.pipelines.halt();
    let cfg = app.config()?;
    let view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
    // Everything Yardbell starts runs in tmux. An agent outside it was started in the person's
    // own terminal, which may be the very one they are reading, so it is theirs to stop.
    let working: Vec<(&str, &str)> = view
        .sessions
        .iter()
        .filter(|s| !s.stale && s.activity == Activity::Active)
        .filter_map(|s| {
            Some((
                s.machine.as_str(),
                s.tmux.as_deref().filter(|t| !t.is_empty())?,
            ))
        })
        .collect();
    let ended = working.iter().map(|(m, name)| end(&app, m, name));
    let ended = journal::in_step(futures::future::join_all(ended)).await;
    let (mut agents, mut failed) = (Vec::new(), Vec::new());
    for ((machine, name), outcome) in working.iter().zip(ended) {
        match outcome {
            Ok(()) => agents.push(json!({ "machine": machine, "name": name })),
            Err(error) => failed.push(json!({ "machine": machine, "name": name, "error": error })),
        }
    }
    for m in &view.machines {
        app.recheck(&m.name);
    }
    app.state.touch();
    let text = format!(
        "Stopped everything: {}, {}, {}",
        count(agents.len(), "agent"),
        count(runs, "run"),
        count(dispatch, "answer of Dispatch"),
    );
    app.journal
        .record(Entry::acted("stop.on", text).outside(stopped.why.as_str()));
    Ok(Json(json!({
        "since": stopped.since,
        "why": stopped.why,
        "agents": agents,
        "failed": failed,
        "runs": runs,
        "dispatch": dispatch,
    }))
    .into_response())
}

fn count(n: usize, what: &str) -> String {
    match (n, what) {
        (1, what) => format!("1 {what}"),
        (n, "answer of Dispatch") => format!("{n} answers of Dispatch"),
        (n, what) => format!("{n} {what}s"),
    }
}

async fn resume(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let was_on = app.stop.is_on();
    app.stop
        .clear()
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if was_on {
        app.journal
            .record(Entry::acted("stop.off", "Resumed after the emergency stop"));
    }
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}
