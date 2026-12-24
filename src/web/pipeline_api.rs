use super::{followups_api, ApiError, AppState};
use crate::followups::Source;
use crate::journal::runs::Shown;
use crate::pipeline::definition::{Definition, Outcome, Trigger};
use crate::pipeline::engine::Who;
use crate::pipeline::linear::Ticket;
use crate::pipeline::record::{PrRef, Run, RunState, Subject, TicketRef};
use crate::pipeline::Refusal;
use crate::triggers::LINEAR_SECRET;
use axum::extract::{Path, Query, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/pipelines", get(list).post(create))
        .route("/api/pipelines/tickets", get(tickets))
        .route("/api/pipelines/trigger-preview", post(trigger_preview))
        .route("/api/pipelines/settings", put(settings))
        .route("/api/pipelines/{id}", get(show).put(save).delete(delete))
        .route("/api/pipelines/{id}/enabled", post(enabled))
        .route("/api/pipelines/{id}/history", get(history))
        .route("/api/pipelines/{id}/restore", post(restore))
        .route(
            "/api/pipelines/{id}/history/{version}/delete",
            post(delete_version),
        )
        .route("/api/pipelines/{id}/history/clear", post(clear_history))
        .route("/api/pipelines/{id}/runs", get(runs).post(start))
        .route("/api/pipelines/{id}/clear-runs", post(clear_runs))
        .route("/api/pipelines/{id}/webhook-token", post(webhook_token))
        .route("/hooks/pipeline/{id}/{token}", post(hook).head(hook_head))
        .route("/api/runs", get(all_runs))
        .route("/api/runs/{id}", get(one_run).delete(delete_run))
        .route("/api/runs/{id}/answer", post(answer))
        .route("/api/runs/{id}/retry", post(retry))
        .route("/api/runs/{id}/accept-tool", post(accept_tool))
        .route("/api/runs/{id}/token-limit", post(token_limit))
        .route("/api/runs/{id}/continue", post(continue_on))
        .route("/api/runs/{id}/go-on", post(go_on))
        .route("/api/runs/{id}/start-next", post(start_next))
        .route("/api/runs/{id}/drop", post(drop_run))
        .route("/api/runs/{id}/stop-session", post(stop_session))
        .route(
            "/api/runs/{id}/steps/{step}/transcript",
            get(super::transcript_api::transcript),
        )
}

fn bad(msg: String) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}

fn refused(e: Refusal) -> ApiError {
    match e {
        Refusal::Missing(e) => ApiError(StatusCode::NOT_FOUND, e),
        Refusal::Going(e) => ApiError(StatusCode::CONFLICT, e),
        Refusal::Failed(e) => ApiError::internal(e),
    }
}

fn problems(list: Vec<String>) -> Response {
    let error = list.join("; ");
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": error, "problems": list })),
    )
        .into_response()
}

fn saved(
    app: &AppState,
    did: &str,
    out: Result<Definition, Vec<String>>,
) -> Result<Response, ApiError> {
    Ok(match out {
        Ok(def) => {
            let text = format!("{did} the pipeline \"{}\"", def.name);
            let note = crate::journal::settings::note("pipelines", &text);
            app.journal.record(note.run("", &def.id));
            app.state.touch();
            Json(json!(def)).into_response()
        }
        Err(list) => problems(list),
    })
}

fn found(app: &AppState, id: &str) -> Result<Definition, ApiError> {
    app.pipelines
        .library()
        .get(id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("there is no pipeline {id}")))
}

fn newest_first(mut runs: Vec<Run>) -> Vec<Run> {
    runs.sort_by(|a, b| b.started.cmp(&a.started));
    runs
}

async fn list(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let runs = app.pipelines.runs();
    let pipelines: Vec<Value> = app
        .pipelines
        .library()
        .list()
        .into_iter()
        .map(|def| {
            let mine: Vec<&Run> = runs.iter().filter(|r| r.pipeline == def.id).collect();
            let count = |s: &[RunState]| mine.iter().filter(|r| s.contains(&r.state)).count();
            let problem = app.pipelines.watch().kept(&def.id).problem;
            json!({
                "definition": def,
                "runs": {
                    "running": count(&[RunState::Queued, RunState::Running]),
                    "waiting": mine.iter().filter(|r| r.waits_for_person()).count(),
                    "paused": mine.iter().filter(|r| r.goes_on_alone()).count(),
                    "held": mine.iter().filter(|r| r.held.as_ref().is_some_and(|h| h.told)).count(),
                    "done": count(&[RunState::Done]),
                },
                "problem": problem,
            })
        })
        .collect();
    let templates: Vec<String> = crate::pipeline::templates::all()
        .into_iter()
        .map(|t| t.name)
        .collect();
    let machines: Vec<&str> = cfg.machines.iter().map(|m| m.name.as_str()).collect();
    let agents: Vec<String> = cfg.agents().into_iter().map(|a| a.name).collect();
    let no_tokens: Vec<&String> = agents
        .iter()
        .filter(|a| !cfg.agent_reports_tokens(a))
        .collect();
    let mcp_servers: Vec<&str> = cfg.mcp_servers.iter().map(|m| m.name.as_str()).collect();
    let gitlab_hosts: Vec<&str> = cfg
        .pull_requests
        .gitlab
        .iter()
        .map(|g| g.host.as_str())
        .collect();
    Ok(Json(json!({
        "pipelines": pipelines,
        "templates": templates,
        "settings": cfg.pipelines,
        "machines": machines,
        "agents": agents,
        "agents_without_tokens": no_tokens,
        "default_agent": cfg.default_agent(),
        "mcp_servers": mcp_servers,
        "gitlab_hosts": gitlab_hosts,
        "connectors": cfg.connectors.iter().map(|c| json!({
            "id": c.id,
            "name": c.name,
            "enabled": c.enabled,
            "params": c.params,
            "filters": c.params.iter().filter(|p| p.filter).map(|p| (p.name.clone(), json!(c.filter_by(&p.name)))).collect::<BTreeMap<_, _>>(),
            "calls": c.calls.iter().map(|(name, call)| json!({
                "name": name,
                "kind": call.kind(),
                "needs": crate::connectors::client::needs_of(call),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
    .into_response())
}

#[derive(Deserialize)]
struct CreateReq {
    #[serde(default)]
    empty: bool,
    template: Option<String>,
    definition: Option<Definition>,
}

async fn create(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<CreateReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let library = app.pipelines.library();
    let out = match (req.template, req.definition) {
        (None, None) if req.empty => library.create_empty(&cfg),
        (Some(name), None) => library.copy_template(&name, &cfg),
        (None, Some(mut def)) => {
            let taken: Vec<String> = library.list().into_iter().map(|d| d.id).collect();
            def.id = crate::pipeline::definition::slug(&def.name, &taken);
            def.version = 0;
            library.save(def, &cfg)
        }
        _ => return Err(bad("send empty, a template name or a definition".into())),
    };
    saved(&app, "Made", out)
}

async fn show(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    Ok(Json(json!(found(&app, &id)?)).into_response())
}

async fn save(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(mut def): Json<Definition>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    def.id = id;
    let cfg = app.config()?;
    saved(&app, "Changed", app.pipelines.library().save(def, &cfg))
}

async fn delete(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let name = app.pipelines.library().get(&id).map(|d| d.name);
    app.pipelines.delete(&id).map_err(refused)?;
    let text = format!("Deleted the pipeline \"{}\"", name.unwrap_or_default());
    app.settings.log("pipelines", &text);
    app.state.touch();
    Ok(Json(json!({ "deleted": id })).into_response())
}

#[derive(Deserialize)]
struct EnabledReq {
    enabled: bool,
}

async fn enabled(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<EnabledReq>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    let cfg = app.config()?;
    let did = match req.enabled {
        true => "Turned on",
        false => "Turned off",
    };
    saved(
        &app,
        did,
        app.pipelines.library().set_enabled(&id, req.enabled, &cfg),
    )
}

fn history_json(app: &AppState, id: &str) -> Value {
    let library = app.pipelines.library();
    let history: Vec<Value> = library
        .history(id)
        .into_iter()
        .map(|(version, saved, definition)| {
            json!({ "version": version, "saved": saved, "definition": definition })
        })
        .collect();
    json!({ "history": history, "current": library.current_version(id) })
}

async fn history(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    Ok(Json(history_json(&app, &id)).into_response())
}

async fn delete_version(
    AxState(app): AxState<Arc<AppState>>,
    Path((id, version)): Path<(String, u32)>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    app.pipelines
        .library()
        .delete_version(&id, version)
        .map_err(bad)?;
    Ok(Json(history_json(&app, &id)).into_response())
}

async fn clear_history(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    let removed = app.pipelines.library().clear_history(&id).map_err(bad)?;
    let mut body = history_json(&app, &id);
    body["removed"] = json!(removed);
    Ok(Json(body).into_response())
}

#[derive(Deserialize)]
struct RestoreReq {
    version: u32,
}

async fn restore(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<RestoreReq>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    let cfg = app.config()?;
    saved(
        &app,
        "Restored an earlier version of",
        app.pipelines.library().restore(&id, req.version, &cfg),
    )
}

// Each run with its live sessions, newest first, for the terminal on the run page. Steps sharing
// a session are named by the newest of them. An ended run shows no terminal; a session that
// outlived it is listed apart, so deleting the run can say it stays. Only a name carrying the
// run's tag counts, since older runs named sessions that someone may have started again since.
pub(super) fn with_terminals(app: &AppState, runs: Vec<Run>) -> Result<Vec<Value>, ApiError> {
    let cfg = app.config()?;
    let view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
    let pulls = app.state.pulls();
    let noticed = followups_api::on_cards(app, &view, |from| matches!(from, Source::Run { .. }));
    Ok(runs
        .into_iter()
        .map(|run| {
            let def = run.def();
            let mut steps: Vec<_> = run.steps.iter().collect();
            steps.sort_by_key(|(_, st)| std::cmp::Reverse(st.started.clone()));
            let current = run.steps.get(&run.step).map(|st| st.session.as_str());
            let mut seen = Vec::new();
            let mut terminals = Vec::new();
            for (id, st) in steps {
                if st.session.is_empty() || seen.contains(&st.session.as_str()) {
                    continue;
                }
                let live = view
                    .sessions
                    .iter()
                    .find(|s| s.tmux.as_deref() == Some(st.session.as_str()));
                if let Some(live) = live {
                    seen.push(st.session.as_str());
                    terminals.push(json!({
                        "step": id,
                        "name": st.session,
                        "machine": live.machine,
                        "label": def.step(id).map_or(id.as_str(), |s| s.name.as_str()),
                        "current": current == Some(st.session.as_str()),
                    }));
                }
            }
            let (terminals, left): (Vec<Value>, Vec<Value>) =
                terminals.into_iter().partition(|_| run.state.active());
            let left: Vec<Value> = left
                .into_iter()
                .filter(|t| t["name"].as_str().is_some_and(|n| n.contains(run.tag())))
                .collect();
            let mut out = json!(run);
            let driver = crate::agent_mode::run_driver(&cfg, &app.hands, &run);
            out["driver"] = json!(driver);
            if driver == Some(crate::agent_mode::Driver::Ai) {
                let hand = app.hands.get(&crate::agent_mode::run_key(&run.id));
                if let Some(hand) = hand.filter(|h| !h.line.is_empty()) {
                    out["line"] = json!(hand.line);
                }
            }
            out["terminals"] = json!(terminals);
            out["sessions_left"] = json!(left);
            out["tokens_used"] = json!(run.tokens.used());
            out["tokens_from_cache"] = json!(run.tokens.cache_read());
            let url = run.pull_url();
            let pull = pulls.iter().map(|(_, p)| p).find(|p| Some(&p.url) == url);
            let mut card = crate::pipeline::card::card(&run, pull);
            let noticed = noticed
                .iter()
                .find(|g| matches!(&g.from, Source::Run { run: id, .. } if *id == run.id));
            let steps = super::deploy_steps_api::of_run(app, &run);
            let says = noticed.is_some() || steps.is_some();
            if says && run.state == RunState::Done {
                card.get_or_insert_default();
            }
            if let Some(card) = card {
                out["card"] = json!(card);
                if let Some(noticed) = noticed {
                    out["card"]["followups"] = json!(noticed);
                }
                if let Some(steps) = steps {
                    out["card"]["deploy_steps"] = json!(steps);
                }
            }
            out
        })
        .collect())
}

async fn runs(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    let runs: Vec<Run> = app
        .pipelines
        .runs()
        .into_iter()
        .filter(|r| r.pipeline == id)
        .collect();
    Ok(Json(json!({ "runs": with_terminals(&app, newest_first(runs))? })).into_response())
}

async fn one_run(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let run = app
        .pipelines
        .run(&id)
        .filter(|r| !r.deleting)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("there is no run {id}")))?;
    let mut shown = with_terminals(&app, vec![run])?;
    Ok(Json(shown.remove(0)).into_response())
}

const RUN_STATES: [&str; 5] = ["queued", "running", "waiting", "done", "dropped"];

#[derive(Deserialize)]
struct RunsQuery {
    brief: Option<String>,
    state: Option<String>,
}

fn brief(run: &Run) -> Value {
    json!({
        "id": run.id,
        "pipeline": run.pipeline,
        "pipeline_name": run.pipeline_name,
        "state": run.state,
        "step": run.step,
        "step_since": run.step_since,
        "waiting": run.waiting,
        "held": run.held,
        "subject": run.subject,
        "conversation": run.conversation,
    })
}

async fn all_runs(
    AxState(app): AxState<Arc<AppState>>,
    Query(q): Query<RunsQuery>,
) -> Result<Response, ApiError> {
    let mut runs = newest_first(app.pipelines.runs());
    if let Some(word) = q.state.as_deref().filter(|w| !w.is_empty()) {
        if !RUN_STATES.contains(&word) {
            return Err(bad(format!(
                "there is no run state {word}. The states are {}",
                RUN_STATES.join(", ")
            )));
        }
        runs.retain(|r| json!(r.state) == json!(word));
    }
    if q.brief
        .as_deref()
        .is_some_and(|b| matches!(b, "1" | "true"))
    {
        let runs: Vec<Value> = runs.iter().map(brief).collect();
        return Ok(Json(json!({ "runs": runs })).into_response());
    }
    Ok(Json(json!({ "runs": with_terminals(&app, runs)? })).into_response())
}

async fn open(app: &AppState) -> Result<Vec<Ticket>, ApiError> {
    let secrets = app.secrets()?;
    let key = secrets.get(LINEAR_SECRET).ok_or_else(|| {
        bad(format!(
            "the secret {LINEAR_SECRET} is not set. Add your Linear API key under Settings, MCP servers, Secrets"
        ))
    })?;
    app.pipelines
        .linear()
        .open(key)
        .await
        .map_err(ApiError::gateway)
}

#[derive(Deserialize)]
struct PreviewReq {
    trigger: Trigger,
    #[serde(default)]
    pipeline: Option<String>,
}

const PREVIEW_SHOWN: usize = 5;
const LINEAR_READS: usize = 100;

fn preview_reply(
    found: Vec<Value>,
    waiting: Vec<Value>,
    read: usize,
    how: String,
    note: Option<String>,
) -> Value {
    json!({
        "count": found.len(),
        "read": read,
        "items": found.into_iter().take(PREVIEW_SHOWN).collect::<Vec<_>>(),
        "waiting": waiting,
        "how": how,
        "note": note,
    })
}

async fn linear_preview(
    app: &AppState,
    assigned: bool,
    states: &[String],
    filter: &crate::triggers::LinearFilter,
) -> Result<Value, ApiError> {
    let secrets = app.secrets()?;
    let key = secrets.get(LINEAR_SECRET).ok_or_else(|| {
        bad(format!(
            "the secret {LINEAR_SECRET} is not set. Add your Linear API key under Settings, Connections"
        ))
    })?;
    let tickets = app
        .pipelines
        .linear()
        .open_where(key, filter)
        .await
        .map_err(ApiError::gateway)?;
    let read = tickets.len();
    let in_states = |state: &str| crate::pipeline::triggers::in_a_state(states, state);
    let shown = |t: &crate::pipeline::linear::Ticket| json!({ "id": t.id, "title": t.title, "url": t.url, "state": t.state });
    let found: Vec<Value> = tickets
        .iter()
        .filter(|t| assigned || in_states(&t.state))
        .map(shown)
        .collect();
    let waiting = tickets
        .iter()
        .filter(|t| {
            if states.is_empty() {
                assigned
            } else {
                in_states(&t.state)
            }
        })
        .map(shown)
        .collect();
    let how = if filter.is_empty() {
        "No filter is set, so this is every open ticket assigned to you."
    } else {
        "Linear did the filtering, among the open tickets assigned to you."
    };
    let note = (read >= LINEAR_READS).then(|| {
        format!("Linear gives Yardbell the {LINEAR_READS} most recently updated tickets.")
    });
    Ok(preview_reply(found, waiting, read, how.to_string(), note))
}

async fn connector_preview(
    app: &AppState,
    connector: &str,
    params: &BTreeMap<String, String>,
    states: &[String],
) -> Result<Value, ApiError> {
    use crate::connectors::FilterBy;
    let cfg = app.config()?;
    let c = cfg
        .connectors
        .iter()
        .find(|c| c.id == connector)
        .ok_or_else(|| bad(format!("there is no connector {connector}")))?;
    let secrets = crate::secrets::Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
    let client = crate::connectors::client_for(
        &cfg.connectors,
        connector,
        &secrets,
        crate::mcp_read::saved_values(app),
        Some(crate::pipeline::run::AppTools::of(app)),
    )
    .map_err(bad)?;
    if client.call_named("list").map_err(bad)?.kind() == crate::connectors::CallKind::Change {
        return Err(bad(format!(
            "{} cannot be previewed: its list call is not marked as only reading",
            c.name
        )));
    }
    let listed = client
        .list(&crate::connectors::client::Vars(params.clone()))
        .await
        .map_err(ApiError::gateway)?;
    let read = listed.items.len();
    let found: Vec<Value> = listed
        .items
        .iter()
        .filter(|i| crate::pipeline::triggers::item_matches(i, params))
        .filter(|i| states.is_empty() || crate::pipeline::triggers::in_a_state(states, &i.state))
        .map(|i| json!({ "id": i.id, "item_id": i.item_id, "title": i.title, "url": i.url, "state": i.state }))
        .collect();
    let chosen: Vec<_> = c
        .params
        .iter()
        .filter(|p| p.filter && params.get(&p.name).is_some_and(|v| !v.is_empty()))
        .filter_map(|p| c.filter_by(&p.name))
        .collect();
    let name = &c.name;
    let how = if chosen.is_empty() {
        format!("No filter is set, so this is every item {name} lists.")
    } else if chosen.iter().all(|by| *by == FilterBy::Source) {
        format!("{name} did the filtering.")
    } else {
        format!("{name} cannot do all of this filtering, so Yardbell read {read} items and kept the matches.")
    };
    Ok(preview_reply(
        found.clone(),
        found,
        read,
        how,
        listed.cut_off,
    ))
}

// Only reads, and never touches what a trigger has noted.
async fn trigger_preview(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<PreviewReq>,
) -> Result<Response, ApiError> {
    let reply = match &req.trigger {
        Trigger::Linear {
            assigned,
            states,
            filter,
        } => linear_preview(&app, *assigned, states, filter).await?,
        Trigger::Connector {
            connector,
            params,
            states,
        } => connector_preview(&app, connector, params, states).await?,
        _ => return Err(bad("Only a ticket trigger has tickets to preview".into())),
    };
    let source = match &req.trigger {
        Trigger::Connector { connector, .. } => Some(connector.as_str()),
        _ => None,
    };
    let reply = if req.pipeline.is_some() {
        without_running(&app, reply, source)
    } else {
        reply
    };
    Ok(Json(reply).into_response())
}

// A trigger never starts a ticket another pipeline already runs, so it does not wait for one.
fn without_running(app: &AppState, mut reply: Value, source: Option<&str>) -> Value {
    let running: HashSet<String> = app
        .pipelines
        .runs()
        .into_iter()
        .filter(|r| r.state.active())
        .map(|r| r.key)
        .collect();
    let key_of = |t: &Value| match source {
        None => format!("ticket:{}", t["id"].as_str().unwrap_or_default()),
        Some(source) => format!(
            "ticket:{source}:{}",
            t["item_id"].as_str().unwrap_or_default()
        ),
    };
    if let Some(waiting) = reply["waiting"].as_array_mut() {
        waiting.retain(|t| !running.contains(&key_of(t)));
    }
    reply
}

async fn tickets(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let runs = app.pipelines.runs();
    let tickets: Vec<Value> = open(&app)
        .await?
        .into_iter()
        .map(|t| {
            let key = format!("ticket:{}", t.id);
            let mut running_in: Vec<&str> = runs
                .iter()
                .filter(|r| r.key == key && r.state.active())
                .map(|r| r.pipeline.as_str())
                .collect();
            running_in.dedup();
            let mut v = json!(t);
            v["running_in"] = json!(running_in);
            v
        })
        .collect();
    Ok(Json(json!({ "tickets": tickets })).into_response())
}

#[derive(Deserialize)]
struct StartReq {
    #[serde(default)]
    tickets: Vec<String>,
    #[serde(default)]
    prs: Vec<String>,
    #[serde(default)]
    diagram: Option<super::diagrams_api::DiagramRef>,
}

async fn connector_subjects(
    app: &AppState,
    connector: &str,
    params: &BTreeMap<String, String>,
    tickets: &[String],
) -> Result<Vec<Subject>, ApiError> {
    let cfg = app.config()?;
    let secrets = crate::secrets::Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
    let client = crate::connectors::client_for(
        &cfg.connectors,
        connector,
        &secrets,
        crate::mcp_read::saved_values(app),
        Some(crate::pipeline::run::AppTools::of(app)),
    )
    .map_err(bad)?;
    let mut out = Vec::new();
    for given in tickets {
        let given = given.trim().trim_end_matches('/');
        // A link copied from a browser can end in a readable name after the id.
        let mut tries = given
            .rsplit('/')
            .take(if given.contains("://") { 2 } else { 1 });
        let first = tries.next().unwrap_or(given);
        let read = |id: &str| {
            let mut vars = params.clone();
            vars.insert("item_id".to_string(), id.to_string());
            let vars = crate::connectors::client::Vars(vars);
            let client = &client;
            async move { client.read(&vars).await }
        };
        let item = match (read(first).await, tries.next()) {
            (Ok(item), _) => item,
            (Err(e), None) => return Err(bad(format!("{given}: {e}"))),
            (Err(e), Some(id)) => read(id).await.map_err(|_| bad(format!("{given}: {e}")))?,
        };
        out.push(crate::pipeline::triggers::item_subject(
            connector, &item, params,
        ));
    }
    Ok(out)
}

pub(crate) async fn subjects(
    app: &AppState,
    def: &Definition,
    tickets: &[String],
    prs: &[String],
) -> Result<Vec<Subject>, ApiError> {
    let connector = match &def.trigger {
        Trigger::Connector {
            connector, params, ..
        } => Some((connector, params)),
        Trigger::Schedule {
            connector, params, ..
        } if !connector.is_empty() => Some((connector, params)),
        _ => None,
    };
    let mut out = Vec::new();
    if let (Some((connector, params)), false) = (connector, tickets.is_empty()) {
        out = connector_subjects(app, connector, params, tickets).await?;
    } else if !tickets.is_empty() {
        let open = open(app).await?;
        for id in tickets {
            let t = open
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(id.trim()))
                .ok_or_else(|| bad(format!("{id} is not one of your open tickets in Linear")))?;
            out.push(Subject {
                ticket: Some(TicketRef {
                    source: String::new(),
                    item_id: t.linear_id.clone(),
                    id: t.id.clone(),
                    title: t.title.clone(),
                    url: t.url.clone(),
                    priority: t.priority,
                    ..Default::default()
                }),
                pr: None,
            });
        }
    }
    for url in prs {
        let pr = PrRef::parse(url).ok_or_else(|| {
            bad(format!(
                "{url} is not a GitHub pull request or GitLab merge request link"
            ))
        })?;
        out.push(Subject {
            ticket: None,
            pr: Some(pr),
        });
    }
    if out.is_empty() {
        out.push(Subject::default());
    }
    Ok(out)
}

async fn start(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    body: Option<Json<StartReq>>,
) -> Result<Response, ApiError> {
    let def = found(&app, &id)?;
    if def.steps.is_empty() {
        return Err(bad(format!("{} has no steps yet", def.name)));
    }
    let req = body.map(|Json(r)| r).unwrap_or(StartReq {
        tickets: Vec::new(),
        prs: Vec::new(),
        diagram: None,
    });
    let subjects = match &req.diagram {
        Some(d) => vec![super::diagrams_api::subject(&app, d).await?],
        None => subjects(&app, &def, &req.tickets, &req.prs).await?,
    };
    let runs = app
        .pipelines
        .start(&id, subjects, "you")
        .map_err(|e| ApiError(StatusCode::CONFLICT, e))?;
    app.state.touch();
    Ok(Json(json!({ "runs": runs })).into_response())
}

fn acted(app: &AppState, out: Result<Run, String>) -> Result<Response, ApiError> {
    let run = out.map_err(|e| {
        let status = if e.ends_with("is not a run") {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::BAD_REQUEST
        };
        ApiError(status, e)
    })?;
    app.state.touch();
    Ok(Json(json!(run)).into_response())
}

#[derive(Deserialize)]
struct AnswerReq {
    text: String,
}

async fn answer(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<AnswerReq>,
) -> Result<Response, ApiError> {
    acted(&app, app.pipelines.answer(&id, &req.text))
}

#[derive(Deserialize)]
struct TokenLimitReq {
    limit: u64,
}

async fn token_limit(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<TokenLimitReq>,
) -> Result<Response, ApiError> {
    acted(&app, app.pipelines.raise_limit(&id, req.limit))
}

async fn accept_tool(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let waiting = app.pipelines.run(&id).and_then(|r| r.waiting);
    let result = app.pipelines.accept_tool(&id);
    if let (Ok(run), Some(w)) = (&result, waiting) {
        keep_accepted_hash(&app, run, &w)?;
    }
    acted(&app, result)
}

fn keep_accepted_hash(
    app: &AppState,
    run: &crate::pipeline::record::Run,
    w: &crate::pipeline::record::Waiting,
) -> Result<(), ApiError> {
    use crate::pipeline::definition::StepKind;
    let Some(mut def) = app.pipelines.library().get(&run.def().id) else {
        return Ok(());
    };
    let ran = run.def().step(&w.step).map(|s| s.kind.clone());
    let saved = def
        .steps
        .iter_mut()
        .find(|s| s.id == w.step)
        .map(|s| &mut s.kind);
    let changed = match (ran, saved) {
        (
            Some(StepKind::Tool {
                server: s, tool: t, ..
            }),
            Some(StepKind::Tool {
                server,
                tool,
                schema_hash,
                ..
            }),
        ) if *server == s && *tool == t => {
            schema_hash.clone_from(&w.tool_hash);
            true
        }
        // The saved step may have been edited since; only the text the person read is approved.
        (
            Some(StepKind::Command { command: read, .. }),
            Some(StepKind::Command { command, approved }),
        ) if *command == read => {
            approved.clone_from(&read);
            true
        }
        _ => false,
    };
    if changed {
        let cfg = app.config()?;
        app.pipelines
            .library()
            .save(def, &cfg)
            .map_err(|e| bad(e.join("; ")))?;
    }
    Ok(())
}

async fn retry(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    acted(&app, app.pipelines.retry(&id))
}

#[derive(Deserialize)]
struct ContinueReq {
    outcome: Outcome,
    // The commit on the card and how many seconds it was on the screen, kept in the action log.
    #[serde(default)]
    head: String,
    #[serde(default)]
    read: Option<u32>,
}

async fn continue_on(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<ContinueReq>,
) -> Result<Response, ApiError> {
    let head = req.head.trim();
    if head.len() > 64 || !head.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad("head is not a commit".into()));
    }
    let shown = Shown {
        head: head.to_string(),
        seconds: req.read,
    };
    let run = app.pipelines.run(&id);
    let url = run.as_ref().and_then(|r| r.pull_url());
    let pulls = app.state.pulls();
    let pull = pulls.iter().map(|(_, p)| p).find(|p| Some(&p.url) == url);
    acted(
        &app,
        app.pipelines
            .decide(&id, req.outcome, Who::Person, pull, &shown),
    )
}

#[derive(Deserialize)]
struct GoOnReq {
    #[serde(default)]
    note: String,
    #[serde(default)]
    did: bool,
}

async fn go_on(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<GoOnReq>,
) -> Result<Response, ApiError> {
    acted(&app, app.pipelines.go_on(&id, &req.note, req.did))
}

async fn start_next(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    acted(&app, app.pipelines.start_next(&id))
}

async fn delete_run(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    app.pipelines.delete_run(&id).map_err(refused)?;
    app.state.touch();
    Ok(Json(json!({ "deleted": id })).into_response())
}

async fn clear_runs(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    found(&app, &id)?;
    let deleted = app.pipelines.clear_ended(&id);
    if !deleted.is_empty() {
        app.state.touch();
    }
    Ok(Json(json!({ "deleted": deleted })).into_response())
}

async fn drop_run(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    acted(&app, app.pipelines.drop_run(&id))
}

#[derive(Deserialize)]
struct StopSessionReq {
    name: String,
}

async fn stop_session(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<StopSessionReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let run = app.pipelines.session_stopped(&id, &req.name).map_err(bad)?;
    let machine = run
        .steps
        .values()
        .find(|s| s.session == req.name)
        .map(|s| s.machine.clone())
        .unwrap_or_default();
    let m = super::find_machine(&cfg, &machine)?;
    app.sessions
        .stop(&m, &req.name)
        .await
        .map_err(ApiError::gateway)?;
    app.recheck(&m.name);
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}

const HOOK_BODY_MAX: usize = 1024 * 1024;

fn hook_secret(id: &str) -> String {
    format!("pipeline_hook_{id}")
}

async fn webhook_token(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let def = found(&app, &id)?;
    use rand::Rng;
    let bytes: [u8; 32] = rand::thread_rng().gen();
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    app.settings
        .set_reserved_secrets(&[(hook_secret(&def.id), token.clone())])
        .map_err(bad)?;
    let text = format!(
        "Made a new webhook address for the pipeline \"{}\"",
        def.name
    );
    app.settings.log("pipelines", &text);
    let cfg = app.config()?;
    let url = crate::phone::base_url(&cfg)
        .map(|base| format!("{base}/hooks/pipeline/{}/{token}", def.id));
    Ok(Json(json!({ "url": url, "token": token })).into_response())
}

fn hook_error(status: StatusCode, error: String) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

// One answer for every way in that is not allowed, so a wrong token says nothing about a pipeline.
fn hook_pipeline(app: &AppState, id: &str, token: &str) -> Option<Definition> {
    let def = app.pipelines.library().get(id)?;
    if !def.enabled || !matches!(def.trigger, Trigger::Webhook { .. }) {
        return None;
    }
    let store = app.secrets().ok()?;
    let saved = store.get(&hook_secret(id))?;
    crate::connectors::net::same(saved, token).then_some(def)
}

async fn hook_head(
    AxState(app): AxState<Arc<AppState>>,
    Path((id, token)): Path<(String, String)>,
) -> StatusCode {
    match hook_pipeline(&app, &id, &token) {
        Some(_) => StatusCode::OK,
        None => StatusCode::NOT_FOUND,
    }
}

fn hook_subject(def: &Definition, body: &Value) -> Result<Subject, String> {
    let Trigger::Webhook { map } = &def.trigger else {
        return Err("this pipeline does not take webhooks".into());
    };
    let field = |name: &str| {
        let at = map.get(name).map_or(name, String::as_str);
        crate::connectors::map::path(body, at)
            .map(|v| crate::connectors::map::text_of(&v))
            .unwrap_or_default()
    };
    let (id, title) = (field("id"), field("title"));
    if id.trim().is_empty() {
        return Err("the body has no id".into());
    }
    if title.trim().is_empty() {
        return Err("the body has no title".into());
    }
    Ok(Subject {
        ticket: Some(TicketRef {
            source: crate::pipeline::run::WEBHOOK_SOURCE.to_string(),
            item_id: crate::pipeline::prompts::one_line(&id),
            id: crate::pipeline::prompts::one_line(&id),
            title: crate::pipeline::prompts::one_line(&title),
            url: crate::connectors::map::clean_url(&field("url")),
            description: field("description"),
            ..Default::default()
        }),
        pr: None,
    })
}

async fn hook(
    AxState(app): AxState<Arc<AppState>>,
    Path((id, token)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Response {
    let Some(def) = hook_pipeline(&app, &id, &token) else {
        return hook_error(StatusCode::NOT_FOUND, "there is no such address".into());
    };
    if !app.pipelines.hook_allowed(&id, chrono::Local::now()) {
        return hook_error(StatusCode::TOO_MANY_REQUESTS, "too many requests".into());
    }
    if body.len() > HOOK_BODY_MAX {
        return hook_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "the body is over 1 MB".into(),
        );
    }
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        return hook_error(StatusCode::BAD_REQUEST, "the body is not JSON".into());
    };
    let subject = match hook_subject(&def, &value) {
        Ok(subject) => subject,
        Err(e) => return hook_error(StatusCode::BAD_REQUEST, e),
    };
    if app.pipelines.has_run_for(&id, &subject.key()) {
        return Json(json!({ "started": false })).into_response();
    }
    match app.pipelines.start(&id, vec![subject], "a webhook") {
        Ok(_) => {
            app.state.touch();
            (StatusCode::ACCEPTED, Json(json!({ "started": true }))).into_response()
        }
        Err(e) => hook_error(StatusCode::CONFLICT, e),
    }
}

async fn settings(
    AxState(app): AxState<Arc<AppState>>,
    Json(mut req): Json<crate::config::Pipelines>,
) -> Result<Response, ApiError> {
    req.team_domains = req
        .team_domains
        .iter()
        .map(|d| d.trim().trim_start_matches('@').to_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    app.settings.set_pipelines(req.clone()).map_err(bad)?;
    app.state.touch();
    Ok(Json(json!(req)).into_response())
}
