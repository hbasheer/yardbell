use super::{ApiError, AppState};
use crate::agent_mode::Mode;
use crate::config::Config;
use crate::journal::Entry;
use crate::pipeline::record::{Place, Run, Subject, TicketRef};
use crate::probe::SNAPSHOT_TIMEOUT;
use crate::state::StateView;
use crate::todos::{label, By, Refusal, State, Todo, SOURCE};
use axum::extract::State as AxState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/todos", get(list))
        .route("/api/todos/add", post(add))
        .route("/api/todos/edit", post(edit))
        .route("/api/todos/move", post(move_to))
        .route("/api/todos/done", post(done))
        .route("/api/todos/reopen", post(reopen))
        .route("/api/todos/delete", post(delete))
        .route("/api/todos/run", post(run))
}

#[derive(Serialize)]
struct Heading {
    id: String,
    name: String,
    machine: String,
    path: String,
    mode: Mode,
}

#[derive(Serialize)]
struct Item {
    #[serde(flatten)]
    todo: Todo,
    label: String,
    gone: bool,
    session_ended: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pipeline: Option<String>,
}

// Every configured project, whether or not its machine is still configured, so an item is
// under No longer a project only when its project itself was removed.
fn headings(cfg: &Config) -> Vec<Heading> {
    let machines: Vec<&str> = cfg
        .projects
        .added
        .iter()
        .map(|a| a.machine.as_str())
        .collect();
    crate::projects::group(&[], &machines, &cfg.projects)
        .into_iter()
        .map(|p| Heading {
            mode: crate::agent_mode::mode_at(cfg, &p.machine, Some(&p.path)),
            id: p.id,
            name: p.name,
            machine: p.machine,
            path: p.path,
        })
        .collect()
}

fn missing_project() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "there is no such project".into())
}

pub(crate) fn refused(r: Refusal) -> ApiError {
    match r {
        Refusal::Missing(m) => ApiError(StatusCode::NOT_FOUND, m),
        Refusal::Taken(m) => ApiError(StatusCode::CONFLICT, m),
        Refusal::Bad(m) => ApiError(StatusCode::BAD_REQUEST, m),
        Refusal::Unsaved(m) => ApiError::internal(m),
    }
}

// An item of a removed project can still be edited where it is; only a move needs a real project.
fn checked<'a>(
    cfg: &Config,
    project: Option<&'a str>,
    kept: Option<&str>,
) -> Result<Option<&'a str>, ApiError> {
    match project.map(str::trim).filter(|p| !p.is_empty()) {
        Some(id) if cfg.projects.get(id).is_none() && Some(id) != kept => Err(missing_project()),
        project => Ok(project),
    }
}

fn session_ended(app: &AppState, view: &StateView, todo: &Todo) -> bool {
    let Some(started) = todo
        .started
        .as_ref()
        .filter(|_| todo.state == State::Started)
    else {
        return false;
    };
    let (Some(machine), Some(session)) = (started.machine.as_deref(), started.session.as_deref())
    else {
        return false;
    };
    let answers = view.machines.iter().any(|m| m.name == machine && m.up);
    // seen_at is when a look finished, and it may have read tmux up to a whole snapshot
    // timeout earlier, so only a look that finished that long after the start has seen it.
    let longest_look = chrono::Duration::from_std(SNAPSHOT_TIMEOUT).unwrap_or_default();
    let looked_since = match (
        app.state.seen_at(machine),
        DateTime::parse_from_rfc3339(&started.at),
    ) {
        (Some(seen), Ok(at)) => seen >= at.with_timezone(&Local) + longest_look,
        _ => false,
    };
    let listed = view
        .sessions
        .iter()
        .any(|s| s.machine == machine && s.tmux.as_deref() == Some(session));
    answers && looked_since && !listed
}

fn no_longer_a_project(id: &str, project: &str) -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        format!("{id} is in {project}, which is no longer a project. Move it to one first."),
    )
}

pub(super) fn may_start(app: &AppState, id: u64) -> Result<bool, ApiError> {
    let cfg = app.config()?;
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    let todo = app.todos.get(id);
    let ended = todo
        .as_ref()
        .is_some_and(|todo| session_ended(app, &view, todo));
    app.todos.may_start(id, ended).map_err(refused)?;
    match todo.as_ref().and_then(|t| t.project.as_deref()) {
        Some(project) if cfg.projects.get(project).is_none() => {
            Err(no_longer_a_project(&label(id), project))
        }
        _ => Ok(ended),
    }
}

// The hand comes first: a session the AI could drive matters more than the item's line.
pub(super) fn session_started(
    app: &AppState,
    id: u64,
    ended: bool,
    machine: &str,
    name: &str,
) -> Result<(), ApiError> {
    let now = Local::now();
    let but =
        |ApiError(status, why): ApiError| ApiError(status, format!("{name} started, but {why}"));
    app.hands
        .mine(&crate::agent_mode::session_key(machine, name), now)
        .map_err(|e| but(ApiError::internal(e)))?;
    let todo = app
        .todos
        .start_session(id, By::You, machine, name, ended, now)
        .map_err(|r| but(refused(r)))?;
    let cfg = app.config()?;
    let line = entry(app, &cfg, &todo, "todo.started", |id, place| {
        format!("Started a session for {id} in {place}")
    });
    app.journal.record(line.session(machine, name));
    app.state.touch();
    Ok(())
}

fn items(app: &AppState, cfg: &Config, view: &StateView, headings: &[Heading]) -> Vec<Item> {
    let rank = |todo: &Todo| match todo.project.as_deref() {
        None => (0, String::new()),
        Some(id) => match headings.iter().position(|h| h.id == id) {
            Some(at) => (1 + at, String::new()),
            None => (1 + headings.len(), id.to_string()),
        },
    };
    let mut todos = app.todos.list();
    todos.sort_by_key(|t| {
        (
            rank(t),
            !t.open(),
            if t.open() { t.order } else { 0 },
            Reverse(t.done_at.clone()),
            t.id,
        )
    });
    todos
        .into_iter()
        .map(|todo| shown(app, cfg, view, todo))
        .collect()
}

fn run_of(todo: &Todo) -> Option<&str> {
    let started = todo.started.as_ref().and_then(|s| s.run.as_deref());
    started.or(todo.note_run.as_deref())
}

fn shown(app: &AppState, cfg: &Config, view: &StateView, todo: Todo) -> Item {
    Item {
        label: label(todo.id),
        gone: todo
            .project
            .as_deref()
            .is_some_and(|id| cfg.projects.get(id).is_none()),
        session_ended: session_ended(app, view, &todo),
        pipeline: run_of(&todo)
            .and_then(|id| app.pipelines.run(id))
            .map(|run| run.pipeline),
        todo,
    }
}

pub(crate) fn listed(app: &AppState) -> Result<Value, ApiError> {
    let cfg = app.config()?;
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    let headings = headings(&cfg);
    let items = items(app, &cfg, &view, &headings);
    Ok(json!({
        "items": items,
        "projects": headings,
        "stopped": app.stop.is_on(),
    }))
}

async fn list(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    Ok(Json(listed(&app)?).into_response())
}

pub(crate) fn item(app: &AppState, cfg: &Config, todo: Todo) -> Value {
    let view = app.state.view(cfg, app.ports.as_ref(), "");
    json!(shown(app, cfg, &view, todo))
}

pub(crate) fn name_of(cfg: &Config, project: Option<&str>) -> String {
    let Some(id) = project else {
        return "No project yet".into();
    };
    headings(cfg)
        .into_iter()
        .find(|h| h.id == id)
        .map(|h| h.name)
        .unwrap_or_else(|| id.to_string())
}

fn listed_folder(app: &AppState, machine: &str, path: &str) -> Option<String> {
    app.state
        .snapshot(machine)
        .and_then(|snap| snap.folder_paths.into_iter().find(|(_, p)| p == path))
        .map(|(folder, _)| folder)
}

pub(crate) fn entry(
    app: &AppState,
    cfg: &Config,
    todo: &Todo,
    what: &str,
    text: impl FnOnce(&str, String) -> String,
) -> Entry {
    let text = text(&label(todo.id), name_of(cfg, todo.project.as_deref()));
    let entry = Entry::acted(what, text).outside(&todo.title);
    let Some((machine, path)) = todo.project.as_deref().and_then(|id| id.split_once(':')) else {
        return entry;
    };
    let folder = listed_folder(app, machine, path).unwrap_or_else(|| super::label_of(path));
    entry.machine(machine).folder(&folder)
}

fn saved(app: &AppState, cfg: &Config, before: Option<Todo>, entry: Entry, todo: Todo) -> Response {
    if before.as_ref() != Some(&todo) {
        app.journal.record(entry);
        app.state.touch();
    }
    Json(json!({ "item": item(app, cfg, todo) })).into_response()
}

#[derive(Deserialize)]
struct AddReq {
    #[serde(default)]
    project: Option<String>,
    title: String,
    #[serde(default)]
    notes: String,
}

async fn add(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<AddReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let project = checked(&cfg, req.project.as_deref(), None)?;
    let todo = app
        .todos
        .add(project, &req.title, &req.notes, By::You, Local::now())
        .map_err(refused)?;
    let line = entry(&app, &cfg, &todo, "todo.added", |id, place| {
        match &todo.project {
            Some(_) => format!("Added {id} to {place}"),
            None => format!("Added {id} with no project yet"),
        }
    });
    Ok(saved(&app, &cfg, None, line, todo))
}

#[derive(Deserialize)]
struct EditReq {
    id: u64,
    title: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    project: Option<String>,
}

async fn edit(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<EditReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let before = app.todos.get(req.id);
    let kept = before.as_ref().and_then(|t| t.project.as_deref());
    let project = checked(&cfg, req.project.as_deref(), kept)?;
    let todo = app
        .todos
        .edit(req.id, &req.title, &req.notes, project)
        .map_err(refused)?;
    let moved = before.as_ref().is_some_and(|b| b.project != todo.project);
    let line = entry(&app, &cfg, &todo, "todo.edited", |id, place| match moved {
        true => format!("Moved {id} to {place}"),
        false => format!("Changed {id} in {place}"),
    });
    Ok(saved(&app, &cfg, before, line, todo))
}

#[derive(Deserialize)]
struct MoveReq {
    id: u64,
    index: usize,
}

async fn move_to(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<MoveReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let before = app.todos.get(req.id);
    let todo = app.todos.move_to(req.id, req.index).map_err(refused)?;
    let line = entry(&app, &cfg, &todo, "todo.moved", |id, place| {
        format!("Moved {id} to place {} in {place}", todo.order + 1)
    });
    Ok(saved(&app, &cfg, before, line, todo))
}

#[derive(Deserialize)]
struct IdReq {
    id: u64,
}

async fn done(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<IdReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let before = app.todos.get(req.id);
    let todo = app.todos.done(req.id, Local::now()).map_err(refused)?;
    let line = entry(&app, &cfg, &todo, "todo.done", |id, place| {
        format!("Finished {id} in {place}")
    });
    Ok(saved(&app, &cfg, before, line, todo))
}

async fn reopen(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<IdReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let before = app.todos.get(req.id);
    let todo = app.todos.reopen(req.id).map_err(refused)?;
    let line = entry(&app, &cfg, &todo, "todo.reopened", |id, place| {
        format!("Put {id} back in {place}")
    });
    Ok(saved(&app, &cfg, before, line, todo))
}

async fn delete(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<IdReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let todo = app.todos.delete(req.id).map_err(refused)?;
    let line = entry(&app, &cfg, &todo, "todo.deleted", |id, place| {
        format!("Deleted {id} from {place}")
    });
    app.journal.record(line);
    app.state.touch();
    Ok(Json(json!({ "deleted": todo.id })).into_response())
}

fn place_of(app: &AppState, cfg: &Config, todo: &Todo) -> Result<Place, ApiError> {
    let id = label(todo.id);
    let Some(project) = todo.project.as_deref() else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            format!("{id} has no project yet. Pick its project first."),
        ));
    };
    place_in(app, cfg, project, &id, &todo.title)
}

pub(crate) fn place_in(
    app: &AppState,
    cfg: &Config,
    project: &str,
    id: &str,
    title: &str,
) -> Result<Place, ApiError> {
    let refused = |why: String| ApiError(StatusCode::CONFLICT, why);
    let Some(added) = cfg.projects.get(project) else {
        return Err(no_longer_a_project(id, project));
    };
    let (machine, path) = (&added.machine, &added.path);
    let view = app.state.view(cfg, app.ports.as_ref(), "");
    if !view.machines.iter().any(|m| &m.name == machine && m.up) {
        return Err(refused(format!(
            "{machine} is not reached, so the run cannot start there"
        )));
    }
    let folder = listed_folder(app, machine, path).ok_or_else(|| {
        refused(format!(
            "Yardbell does not list the folder {path} on {machine}, so the run cannot start there"
        ))
    })?;
    Ok(Place {
        machine: machine.clone(),
        folder,
        branch: crate::pipeline::prompts::branch_for(id, title),
        path: path.clone(),
    })
}

fn run_for(app: &AppState, id: u64) -> Option<Run> {
    let item = id.to_string();
    app.pipelines.runs().into_iter().find(|run| {
        run.state.active()
            && run
                .subject
                .ticket
                .as_ref()
                .is_some_and(|t| t.source == SOURCE && t.item_id == item)
    })
}

#[derive(Deserialize)]
struct RunReq {
    id: u64,
    pipeline: String,
}

async fn run(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<RunReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let def = app.pipelines.library().get(&req.pipeline).ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            format!("there is no pipeline {}", req.pipeline),
        )
    })?;
    if def.steps.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            format!("{} has no steps yet", def.name),
        ));
    }
    let _starting = app.todos.hold(req.id).map_err(refused)?;
    let ended = may_start(&app, req.id)?;
    let todo = app.todos.get(req.id).ok_or_else(|| {
        refused(Refusal::Missing(format!(
            "{} is not there any more",
            label(req.id)
        )))
    })?;
    if let Some(going) = run_for(&app, todo.id) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!(
                "{} is started already in a run of {}",
                label(todo.id),
                going.pipeline_name
            ),
        ));
    }
    let place = place_of(&app, &cfg, &todo)?;
    let ticket = TicketRef {
        source: SOURCE.into(),
        item_id: todo.id.to_string(),
        id: label(todo.id),
        title: todo.title.clone(),
        description: todo.notes.clone(),
        ..Default::default()
    };
    let subject = Subject {
        ticket: Some(ticket),
        pr: None,
    };
    let run = app
        .pipelines
        .start_in(&def.id, subject, place, "you")
        .map_err(|e| ApiError(StatusCode::CONFLICT, e))?;
    let now = Local::now();
    let started = app
        .hands
        .mine(&crate::agent_mode::run_key(&run.id), now)
        .map_err(ApiError::internal)
        .and_then(|()| {
            app.todos
                .start_run(todo.id, By::You, &run.id, ended, now)
                .map_err(refused)
        });
    // A run nobody's item points to, or that the AI could drive, is not left going.
    let todo = match started {
        Ok(todo) => todo,
        Err(ApiError(status, why)) => {
            let _ = app.pipelines.drop_run(&run.id);
            return Err(ApiError(status, format!("{why}, so the run was dropped")));
        }
    };
    let line = entry(&app, &cfg, &todo, "todo.started", |id, place| {
        format!("Started a run of {} for {id} in {place}", def.name)
    });
    app.journal.record(line.run(&run.id, &run.pipeline));
    app.pipelines.todo_linked(&run.id, now);
    let todo = app.todos.get(todo.id).unwrap_or(todo);
    app.state.touch();
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    Ok(Json(json!({ "item": shown(&app, &cfg, &view, todo), "run": run })).into_response())
}
