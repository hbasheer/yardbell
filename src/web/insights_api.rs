use super::{asset, find_machine, ApiError, AppState};
use crate::config::Machine;
use crate::insights::work::{self, Work};
use crate::insights::{runs::runs, suggest_message, Ask, Mark, Record};
use crate::sessions::Ran;
use crate::snapshot::Session;
use axum::extract::{Path as UrlPath, Query, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

// How far back the scrollback is read for runs from before Yardbell recorded them.
const SCROLLBACK: u32 = 2000;
const SCREEN_END_LINES: usize = 30;
const REQUESTS_SHOWN: usize = 10;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/insights.js", get(|| async { asset("insights.js") }))
        .route("/sessions/{machine}/{name}/insights", get(insights_route))
}

fn screen_end(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let from = lines.len().saturating_sub(SCREEN_END_LINES);
    lines[from..].join("\n")
}

fn live_session(app: &AppState, machine: &str, name: &str) -> Option<Session> {
    let snap = app.state.snapshot(machine)?;
    snap.sessions.into_iter().find(|s| {
        s.tmux.as_deref() == Some(name) || (s.tmux.is_none() && s.pid.to_string() == name)
    })
}

// What a session did by its transcript, or None when Yardbell cannot read one.
pub(crate) async fn steps_of(app: &AppState, machine: &str, name: &str) -> Option<Vec<Mark>> {
    let m = find_machine(&app.config().ok()?, machine).ok()?;
    let live = live_session(app, machine, name);
    let record = app.insights.record(machine, name);
    let read = transcript_of(app, &m, live.as_ref(), record.as_ref()).await?;
    Some(read.steps())
}

// What the session's transcript says, or None when Yardbell cannot read one.
async fn transcript_of(
    app: &AppState,
    m: &Machine,
    live: Option<&Session>,
    record: Option<&Record>,
) -> Option<Work> {
    let (agent, cwd) = live
        .map(|s| (&s.agent, &s.cwd))
        .or_else(|| record.map(|r| (&r.agent, &r.cwd)))?;
    if !work::has_transcript(agent) || cwd.is_empty() {
        return None;
    }
    let now = chrono::Local::now();
    let seen = record.map(|r| r.timeline(now));
    let lag = chrono::Duration::seconds(work::LAG_SECS);
    let time = |at: &str| chrono::DateTime::parse_from_rfc3339(at).ok();
    let ended = seen.as_ref().and_then(|t| time(t.ended.as_ref()?));
    let until = ended.unwrap_or(now.fixed_offset()) + lag;
    let until_text = until.to_utc().format("%Y-%m-%dT%H:%M:%S.000Z").to_string();
    let ran = live.map_or(Ran::Until(&until_text), |s| Ran::Now(s.pid));
    let lines = app.sessions.work_lines(m, cwd, ran).await?;
    let mut found = work::of_transcript(&lines, cwd)?;
    let since = seen.filter(|t| t.started).and_then(|t| time(&t.since));
    found.keep_one_session(since.map(|at| at - lag), live.is_none().then_some(until));
    found.shared = !found.own
        && app
            .state
            .snapshot(&m.name)
            .is_some_and(|snap| snap.sessions.iter().filter(|s| &s.cwd == cwd).count() > 1);
    Some(found)
}

#[derive(Deserialize)]
struct InsightsQuery {
    all: Option<String>,
}

async fn insights_route(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((machine, name)): UrlPath<(String, String)>,
    Query(q): Query<InsightsQuery>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let live = live_session(&app, &m.name, &name);
    let record = app.insights.record(&m.name, &name);
    let mut timeline = record.as_ref().map(|r| r.timeline(chrono::Local::now()));
    if live.is_none() && timeline.is_none() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("Yardbell has seen no session {name} on {machine}"),
        ));
    }
    let attachable = live.as_ref().is_some_and(|s| s.attachable());
    let mut screen = String::new();
    let (mut earlier, scrollback) = if attachable {
        match app.sessions.read(&m, &name, SCROLLBACK).await {
            Ok(text) => {
                screen = screen_end(&text);
                let recorded: HashSet<&str> = timeline
                    .iter()
                    .flat_map(|t| t.runs.iter().map(|r| r.text.as_str()))
                    .collect();
                let mut seen = HashSet::new();
                let earlier: Vec<_> = runs(&text)
                    .into_iter()
                    .filter(|r| !recorded.contains(r.text.as_str()) && seen.insert(r.text.clone()))
                    .collect();
                (earlier, None)
            }
            Err(e) => (Vec::new(), Some(e)),
        }
    } else {
        (Vec::new(), None)
    };
    let hidden = crate::mcp_read::saved_values(&app);
    let hide = |text: &mut String| *text = crate::mcp_read::scrubbed(text, &hidden);
    earlier.iter_mut().for_each(|run| hide(&mut run.text));
    for run in timeline.iter_mut().flat_map(|t| &mut t.runs) {
        hide(&mut run.text);
    }
    let read = transcript_of(&app, &m, live.as_ref(), record.as_ref()).await;
    let readable = read.is_some();
    let mut work = read.or_else(|| {
        (!screen.trim().is_empty()).then(|| Work {
            screen,
            ..Work::default()
        })
    });
    if let Some(work) = &mut work {
        work::scrub(work, &hidden);
    }
    let (periods, marks) = timeline
        .as_ref()
        .map_or((&[][..], &[][..]), |t| (&t.periods, &t.runs));
    let mut requests = work
        .as_ref()
        .filter(|_| readable)
        .map(|w| work::requests(&w.moments, periods, marks));
    let all = q.all.as_deref().is_some_and(|a| matches!(a, "1" | "true"));
    let mut older = 0;
    if let Some(requests) = requests.as_mut().filter(|_| !all) {
        older = requests.len().saturating_sub(REQUESTS_SHOWN);
        requests.drain(..older);
    }
    let parts = match (&work, &timeline) {
        (Some(w), Some(t)) if w.screen.is_empty() => Some(work::parts(&t.periods, &w.moments)),
        _ => None,
    };
    let pull = live
        .as_ref()
        .map(|s| (s.folder.clone(), s.branch.clone()))
        .or_else(|| {
            timeline
                .as_ref()
                .map(|t| (t.folder.clone(), t.branch.clone()))
        })
        .and_then(|(folder, branch)| app.state.pull_of(&m.name, &folder, &branch));
    let origin = app.dispatch.origin(&m.name, &name);
    let task = origin
        .as_ref()
        .map(|o| o.prompt.clone())
        .filter(|p| !p.trim().is_empty())
        .or_else(|| app.task_of(&m.name, &name))
        .unwrap_or_default();
    let saved = app.dispatch.tasks();
    let from = origin
        .as_ref()
        .and_then(|o| o.task.clone())
        .and_then(|(task, version)| {
            let now = saved.iter().find(|t| t.name == task && !t.hidden)?;
            Some((task, version.unwrap_or(now.version), now.version))
        });
    let suggest = suggest_message(&Ask {
        machine: &m.name,
        name: &name,
        live: attachable,
        task: &task,
        from: from.as_ref().map(|(t, v, _)| (t.as_str(), *v)),
        timeline: timeline.as_ref(),
    });
    let mut out: Value = json!({
        "machine": m.name,
        "name": name,
        "live": live.is_some(),
        "attachable": attachable,
        "activity": live.as_ref().map(|s| s.activity),
        "work": work,
        "parts": parts,
        "requests": requests,
        "older": older,
        "timeline": timeline,
        "earlier": earlier,
        "scrollback_error": scrollback,
        "task": task,
        "conversation": origin.map(|o| o.conversation),
        "pull": pull,
        "suggest": suggest,
    });
    if let Some((task, version, current)) = from {
        out["from"] = json!({ "name": task, "version": version, "current": current });
    }
    Ok(Json(out).into_response())
}
