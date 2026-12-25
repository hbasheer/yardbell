use super::{find_machine, ApiError, AppState};
use crate::agent_mode::{self, Driver, Mode};
use crate::config::Config;
use crate::journal::mode;
use crate::pipeline::record::Run;
use crate::snapshot::Activity;
use crate::state::{SessionView, StateView};
use crate::takeover::{self, Key};
use axum::extract::{Path, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/sessions/{machine}/{name}/take-over", post(take_session))
        .route("/sessions/{machine}/{name}/hand-to-ai", post(hand_session))
        .route("/api/runs/{id}/take-over", post(take_run))
        .route("/api/runs/{id}/hand-to-ai", post(hand_run))
        .route("/api/ai/work/{conversation}/take-over", post(take_work))
        .route("/api/agent-mode", get(line).post(levels))
        .route("/api/ai-rules", get(rules).post(save_rules))
}

async fn rules(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    Ok(Json(app.config()?.ai_rules.view()).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRules {
    seen: String,
    rules: crate::ai::rules::AiRules,
}

// Behind the sign-in and the same-page check like every Settings route, and reached by no tool:
// tools come in through /mcp, and change_settings refuses this area.
async fn save_rules(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<SaveRules>,
) -> Result<Response, ApiError> {
    app.settings
        .set_ai_rules(&req.seen, req.rules.trimmed())
        .map_err(|e| match e == crate::ai::rules::CHANGED_SINCE {
            true => ApiError(StatusCode::CONFLICT, e),
            false => ApiError(StatusCode::BAD_REQUEST, e),
        })?;
    app.state.touch();
    Ok(Json(app.config()?.ai_rules.view()).into_response())
}

async fn line() -> Json<serde_json::Value> {
    use crate::ai::line::{CARD, NEVER, NOW};
    Json(json!({ "line": { "never": NEVER, "card": CARD, "now": NOW } }))
}

fn given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct LevelsReq {
    #[serde(default)]
    everywhere: Option<Mode>,
    #[serde(default)]
    machines: std::collections::BTreeMap<String, Option<Mode>>,
    #[serde(default, deserialize_with = "given")]
    linear_to: Option<Option<String>>,
    #[serde(default)]
    takes: Option<agent_mode::Takes>,
}

async fn levels(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<LevelsReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    if let Some(name) = req.machines.keys().find(|m| cfg.machine(m).is_none()) {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("there is no machine {name}"),
        ));
    }
    if let Some(Some(id)) = &req.linear_to {
        if cfg.projects.get(id).is_none() {
            return Err(ApiError(
                StatusCode::NOT_FOUND,
                "there is no such project".into(),
            ));
        }
    }
    app.keep_running_yours();
    app.settings
        .change(|cfg| {
            let am = &mut cfg.agent_mode;
            if let Some(mode) = req.everywhere {
                am.everywhere = mode;
            }
            for (name, mode) in req.machines {
                match mode {
                    Some(mode) => am.machines.insert(name, mode),
                    None => am.machines.remove(&name),
                };
            }
            if let Some(to) = req.linear_to {
                am.linear_to = to;
            }
            if let Some(mut takes) = req.takes {
                takes.states = takes.states.iter().map(|s| s.trim().to_string()).collect();
                am.takes = takes;
            }
            Ok(())
        })
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    super::ai_takes::forget_what_left(&app);
    app.state.touch();
    let kept = app.keep_running_yours();
    Ok(Json(json!({ "kept": kept })).into_response())
}

#[derive(Serialize)]
pub(super) struct AiView {
    pub projects: usize,
    pub paused: Option<crate::stop::Stopped>,
    pub everywhere: Mode,
    pub machines: std::collections::BTreeMap<String, Mode>,
    pub linear_to: Option<String>,
    pub takes: agent_mode::Takes,
    pub rules_seen: String,
}

pub(super) fn ai_view(cfg: &Config, paused: Option<crate::stop::Stopped>) -> AiView {
    let am = &cfg.agent_mode;
    let projects = usize::from(am.everywhere == Mode::Ai)
        + am.machines
            .iter()
            .filter(|(m, mode)| **mode == Mode::Ai && cfg.machine(m).is_some())
            .count()
        + cfg
            .projects
            .added
            .iter()
            .filter(|a| a.mode == Some(Mode::Ai) && cfg.machine(&a.machine).is_some())
            .count();
    AiView {
        projects,
        paused,
        everywhere: am.everywhere,
        machines: am.machines.clone(),
        linear_to: am.linear_to.clone(),
        takes: am.takes.clone(),
        rules_seen: cfg.ai_rules.seen(),
    }
}

// The line the person gave the AI comes back by session id, for the mark's title.
pub(super) fn with_drivers(
    app: &AppState,
    cfg: &Config,
    view: &mut StateView,
) -> Vec<(String, String)> {
    if !agent_mode::works_anywhere(cfg) {
        return Vec::new();
    }
    let runs = app.pipelines.runs();
    let mut lines = Vec::new();
    for s in &mut view.sessions {
        s.driver = agent_mode::session_driver(cfg, &app.hands, s, &runs);
        if s.driver != Some(Driver::Ai) {
            continue;
        }
        let key = agent_mode::key_for(&s.machine, s.tmux.as_deref().unwrap_or_default(), &runs);
        if let Some(hand) = app.hands.get(&key).filter(|h| !h.line.is_empty()) {
            lines.push((s.id.clone(), hand.line));
        }
    }
    lines
}

pub(super) fn with_lines(reply: &mut serde_json::Value, lines: &[(String, String)]) {
    for s in reply["sessions"].as_array_mut().into_iter().flatten() {
        let id = s["id"].as_str().unwrap_or_default();
        if let Some((_, line)) = lines.iter().find(|(of, _)| of == id) {
            s["line"] = json!(line);
        }
    }
}

impl AppState {
    pub fn keep_running_yours(&self) -> usize {
        let Ok(cfg) = self.config() else {
            return 0;
        };
        let seen = self.state.seen(&cfg);
        let view = self.state.view(&cfg, self.ports.as_ref(), "");
        let runs = self.pipelines.runs();
        match self.hands.keep_running_yours(
            || self.config().ok(),
            &seen,
            &view.sessions,
            &runs,
            chrono::Local::now(),
        ) {
            Ok(0) => 0,
            Ok(kept) => {
                self.state.touch();
                kept
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not keep running sessions yours");
                0
            }
        }
    }

    pub(crate) fn taken_from_the_ai(&self, key: &str) {
        self.taken.person_took(
            key.strip_prefix("session:"),
            key.strip_prefix(agent_mode::run_key("").as_str()),
        );
        self.wakes.let_go(key);
        // A session the AI only started for other work leaves that work's asks and summary open.
        let Some(id) = self
            .dispatch
            .ai_owner_of(key)
            .or_else(|| self.took_by_session(key))
        else {
            return;
        };
        if let Err(e) = self.dispatch.took_over(&id) {
            tracing::warn!(error = %e.message(), work = %key, "could not close the AI's questions on work taken over");
        }
    }

    // The session the AI started to work a ticket is that ticket's work, unlike a helper session.
    fn took_by_session(&self, key: &str) -> Option<String> {
        let session = key.strip_prefix("session:")?;
        self.taken.marks().into_values().find_map(|m| match m {
            crate::ai::takes::Mark::Took {
                conversation,
                session: Some(s),
                ..
            } if s == session => Some(conversation),
            _ => None,
        })
    }

    pub fn typed(&self, machine: &str, name: &str, keys: Vec<Key>) {
        let seen = self.state.session(machine, name);
        let agent = seen.as_ref().map(|s| s.pid);
        let asking = seen.is_some_and(|s| s.activity == Activity::Blocked);
        let sent = self
            .sessions
            .drafts
            .sent(machine, name, agent, keys, asking);
        self.sent_if(machine, name, sent);
    }

    pub fn sent_text(&self, machine: &str, name: &str, text: &str, enter: bool) {
        let keys = takeover::text_keys(text, enter);
        let sent = self
            .sessions
            .drafts
            .sent(machine, name, self.agent(machine, name), keys, false);
        self.sent_if(machine, name, sent);
    }

    pub fn answered(&self, machine: &str, name: &str, keys: &str) {
        let answers = keys.chars().map(|_| Key::Answer);
        let sent =
            self.sessions
                .drafts
                .sent(machine, name, self.agent(machine, name), answers, false);
        self.sent_if(machine, name, sent);
    }

    fn agent(&self, machine: &str, name: &str) -> Option<u32> {
        self.state.session(machine, name).map(|s| s.pid)
    }

    // Read at each message, since the project can change mode while a terminal is open.
    fn sent_if(&self, machine: &str, name: &str, sent: bool) {
        if !sent {
            return;
        }
        match self.config() {
            Ok(cfg) => self.typed_in(&cfg, machine, name),
            Err(e) => tracing::warn!(error = %e.1, session = %name, "could not read the mode"),
        }
    }

    // A message sent to a session through Yardbell takes it from the AI; one sent any other way
    // cannot be seen.
    pub fn typed_in(&self, cfg: &Config, machine: &str, name: &str) {
        let Some(cwd) = self.state.snapshot(machine).and_then(|snap| {
            snap.sessions
                .into_iter()
                .find(|s| s.tmux.as_deref() == Some(name))
                .map(|s| s.cwd)
        }) else {
            return;
        };
        let place = (!cwd.is_empty()).then_some(cwd.as_str());
        if agent_mode::mode_at(cfg, machine, place) != Mode::Ai {
            return;
        }
        let runs = self.pipelines.runs();
        let key = agent_mode::key_for(machine, name, &runs);
        if self
            .hands
            .get(&key)
            .is_some_and(|h| h.driver == Driver::You)
        {
            return;
        }
        match self.hands.take_over(&key, chrono::Local::now()) {
            Ok(true) => {
                self.taken_from_the_ai(&key);
                self.journal.record(mode::taken(machine, name, true));
                self.state.touch();
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(error = %e, session = %name, "could not take the session over")
            }
        }
    }
}

fn not_ai(name: &str) -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        format!("{name} is not where the AI works. Choose where it works in Settings, Agent mode."),
    )
}

fn failed(e: String) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, e)
}

#[derive(Deserialize, Default)]
struct HandReq {
    #[serde(default)]
    line: String,
}

struct Target {
    key: String,
    machine: String,
    name: String,
    run: Option<Run>,
}

fn session_target(app: &AppState, machine: &str, name: &str) -> Result<Target, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, machine)?;
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    let s: &SessionView = view
        .sessions
        .iter()
        .find(|s| s.machine == m.name && s.tmux.as_deref() == Some(name))
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                format!("{name} is not a session on {}", m.name),
            )
        })?;
    let runs = app.pipelines.runs();
    agent_mode::session_driver(&cfg, &app.hands, s, &runs).ok_or_else(|| not_ai(name))?;
    let key = agent_mode::key_for(&m.name, name, &runs);
    let run = key
        .strip_prefix("run:")
        .and_then(|id| runs.iter().find(|r| r.id == id).cloned());
    Ok(Target {
        key,
        machine: m.name.clone(),
        name: name.to_string(),
        run,
    })
}

fn run_target(app: &AppState, id: &str) -> Result<Target, ApiError> {
    let cfg = app.config()?;
    let run = app
        .pipelines
        .run(id)
        .filter(|r| !r.deleting && r.state.active())
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                format!("there is no run {id} going on"),
            )
        })?;
    let name = agent_mode::run_name(&run).to_string();
    agent_mode::run_driver(&cfg, &app.hands, &run).ok_or_else(|| not_ai(&name))?;
    let machine = run
        .steps
        .get(&run.step)
        .map(|st| st.machine.clone())
        .unwrap_or_else(|| run.place.machine.clone());
    Ok(Target {
        key: agent_mode::run_key(&run.id),
        machine,
        name,
        run: Some(run),
    })
}

fn noted(entry: crate::journal::Entry, run: &Option<Run>) -> crate::journal::Entry {
    match run {
        Some(r) => entry.run(&r.id, &r.pipeline_name),
        None => entry,
    }
}

fn take(app: &AppState, t: Target) -> Result<Response, ApiError> {
    let taken = app
        .hands
        .take_over(&t.key, chrono::Local::now())
        .map_err(failed)?;
    app.taken_from_the_ai(&t.key);
    if taken {
        app.journal
            .record(noted(mode::taken(&t.machine, &t.name, false), &t.run));
        app.state.touch();
    }
    Ok(Json(json!({ "driver": Driver::You })).into_response())
}

// A ticket the AI took is worked in the run or session it started, and a run in the sessions of its
// steps, which follow their own key once the run is over; all of them are taken with the work.
fn keys_of_work(app: &AppState, key: &str) -> Vec<String> {
    let mut keys = vec![key.to_string()];
    if let Some(crate::ai::takes::Mark::Took { run, session, .. }) = app.taken.marks().remove(key) {
        keys.extend(run.map(|id| agent_mode::run_key(&id)));
        keys.extend(session.map(|s| format!("session:{s}")));
    }
    let runs: Vec<Run> = keys
        .iter()
        .filter_map(|k| k.strip_prefix("run:"))
        .filter_map(|id| app.pipelines.run(id))
        .collect();
    for run in runs {
        for st in run.steps.values().filter(|st| !st.session.is_empty()) {
            let k = agent_mode::session_key(&st.machine, &st.session);
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

fn taken_line(app: &AppState, work: &crate::ai::AiWork, keys: &[String]) -> crate::journal::Entry {
    let at = |prefix: &str| {
        keys.iter()
            .find_map(|k| k.strip_prefix(prefix).map(str::to_string))
    };
    if let Some(run) = at("run:").and_then(|id| app.pipelines.run(&id)) {
        let machine = run
            .steps
            .get(&run.step)
            .map_or(run.place.machine.as_str(), |st| st.machine.as_str());
        let line = mode::taken(machine, agent_mode::run_name(&run), false);
        return noted(line, &Some(run));
    }
    match at("session:").as_deref().and_then(|s| s.split_once(':')) {
        Some((machine, name)) => mode::taken(machine, name, false),
        None => mode::taken_work(&work.title),
    }
}

async fn take_work(
    AxState(app): AxState<Arc<AppState>>,
    Path(conversation): Path<String>,
) -> Result<Response, ApiError> {
    let work = app.dispatch.ai_work(&conversation).ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "There is no such work of the AI".into(),
        )
    })?;
    let at = chrono::Local::now();
    let mut taken = false;
    let keys = keys_of_work(&app, &work.key);
    for key in &keys {
        taken |= app.hands.take_over(key, at).map_err(failed)?;
        app.taken_from_the_ai(key);
    }
    if taken {
        let line = taken_line(&app, &work, &keys).conversation(&conversation);
        app.journal.record(line);
    }
    app.state.touch();
    Ok(Json(json!({ "driver": Driver::You })).into_response())
}

const UNFENCED: &str =
    "It started without the merge fence. Start it again from Yardbell to hand it to the AI.";

fn hand(app: &AppState, t: Target, line: &str) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    if crate::mcp::with_seen(app, &cfg, |seen| crate::ai::place::unfenced(seen, &t.key)) {
        return Err(ApiError(StatusCode::CONFLICT, UNFENCED.into()));
    }
    app.hands
        .hand_to_ai(&t.key, line, chrono::Local::now())
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let line = app.hands.get(&t.key).map(|h| h.line).unwrap_or_default();
    app.journal
        .record(noted(mode::handed(&t.machine, &t.name, &line), &t.run));
    let title = match &t.run {
        Some(run) => run.subject.label(),
        None => format!("{} on {}", t.name, t.machine),
    };
    let work = crate::ai::AiWork {
        key: t.key.clone(),
        title,
    };
    app.wakes
        .push(&work, crate::ai::wake::Event::Handed { line });
    app.state.touch();
    Ok(Json(json!({ "driver": Driver::Ai })).into_response())
}

fn body(raw: Option<Json<HandReq>>) -> HandReq {
    raw.map(|Json(r)| r).unwrap_or_default()
}

async fn take_session(
    AxState(app): AxState<Arc<AppState>>,
    Path((machine, name)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let t = session_target(&app, &machine, &name)?;
    take(&app, t)
}

async fn hand_session(
    AxState(app): AxState<Arc<AppState>>,
    Path((machine, name)): Path<(String, String)>,
    req: Option<Json<HandReq>>,
) -> Result<Response, ApiError> {
    let t = session_target(&app, &machine, &name)?;
    hand(&app, t, &body(req).line)
}

async fn take_run(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let t = run_target(&app, &id)?;
    take(&app, t)
}

async fn hand_run(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    req: Option<Json<HandReq>>,
) -> Result<Response, ApiError> {
    let t = run_target(&app, &id)?;
    hand(&app, t, &body(req).line)
}
