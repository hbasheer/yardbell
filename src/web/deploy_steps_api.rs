use super::activity_api::reading;
use super::{ApiError, AppState};
use crate::deploy_steps::capture::{pull_work, session_key, Place};
use crate::deploy_steps::{
    rules, DeploySteps, Error, Key, List, Origin, Said, Stage, Status, Step, When, Work, GONE,
    GONE_LIST,
};
use crate::mcp_read::{saved_values, scrubbed};
use crate::now::{Card, Kind};
use crate::pipeline::record::Run;
use crate::pulls::PullView;
use crate::state::{SessionView, StateView};
use axum::extract::{Path, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, Local};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

const NOWHERE: &str = "Say where the step goes: a list, a session, a pull request or a ticket";
const NO_TICKET: &str = "Name the ticket, such as ABC-123";
const NOT_A_PULL: &str = "That is not a link to a pull request or a merge request";
const UNSEEN: &str =
    "Yardbell has not seen that pull request. Add the step to its session or its ticket.";
const SEEN_DAYS: i64 = 30;

static TICKET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^[A-Z][A-Z0-9]+-[0-9]+$").expect("static regex"));

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/deploy-steps", get(tab))
        .route("/api/deploy-steps/{id}", get(one))
        .route("/api/deploy-steps/add", post(add))
        .route("/api/deploy-steps/tick", post(tick))
        .route("/api/deploy-steps/keep", post(keep))
        .route("/api/deploy-steps/drop", post(drop_step))
        .route("/api/deploy-steps/undo", post(undo))
        .route("/api/deploy-steps/edit", post(edit))
        .route("/api/deploy-steps/delete", post(delete))
        .route("/api/deploy-steps/restore", post(restore))
}

fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}

fn missing(message: String) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, message)
}

pub(crate) fn refused(e: Error) -> ApiError {
    match e {
        Error::Missing(m) => missing(m),
        Error::Refused(m) => ApiError(StatusCode::BAD_REQUEST, m),
        Error::Unsaved(m) => ApiError::internal(m),
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ListView {
    #[serde(flatten)]
    pub(crate) list: List,
    stage: Stage,
    stage_label: &'static str,
    open: usize,
    before: usize,
    suggested: usize,
    done: usize,
    all: usize,
}

fn rank(s: &Step) -> u8 {
    match (s.status, s.when) {
        (Status::Open | Status::Done, When::Before) => 0,
        (Status::Open | Status::Done, When::After) => 1,
        (Status::Suggested, _) => 2,
        (Status::Dropped, _) => 3,
    }
}

fn suggested(list: &List) -> usize {
    let steps = list.steps.iter();
    steps.filter(|s| s.status == Status::Suggested).count()
}

pub(crate) fn view(mut list: List, saved: &[String]) -> ListView {
    list.deleted.clear();
    list.steps.sort_by_key(rank);
    for step in &mut list.steps {
        step.text = scrubbed(&step.text, saved);
        step.command = scrubbed(&step.command, saved);
    }
    let (open, before) = list.counts();
    let (done, all) = list.done_of();
    let stage = list.stage();
    ListView {
        stage,
        stage_label: stage.words(),
        open,
        before,
        suggested: suggested(&list),
        done,
        all,
        list,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Counts {
    list: String,
    open: usize,
    before: usize,
    suggested: usize,
    done: usize,
}

fn counts(list: &List) -> Option<Counts> {
    if list.steps.iter().all(|s| s.status == Status::Dropped) {
        return None;
    }
    let (open, before) = list.counts();
    Some(Counts {
        list: list.id.clone(),
        open,
        before,
        suggested: suggested(list),
        done: list.done_of().0,
    })
}

fn first_counted(store: &DeploySteps, keys: &[Key]) -> Option<Counts> {
    keys.iter()
        .filter_map(|key| store.list_of(key))
        .find_map(|list| counts(&list))
}

fn of_session(store: &DeploySteps, s: &SessionView) -> Option<Counts> {
    first_counted(store, &[Place::of_session(s).key, session_key(s)])
}

pub(crate) fn of_run(app: &AppState, run: &Run) -> Option<Counts> {
    let place = Place::of_run(run);
    let keys: Vec<Key> = std::iter::once(place.key).chain(place.was).collect();
    first_counted(&app.deploy_steps, &keys)
}

pub(crate) fn of_sessions(app: &AppState, view: &StateView) -> Vec<(String, Counts)> {
    let sessions = view.sessions.iter();
    let counted = sessions.filter_map(|s| Some((s.id.clone(), of_session(&app.deploy_steps, s)?)));
    counted.collect()
}

pub(crate) fn on_sessions(reply: &mut Value, counted: &[(String, Counts)]) {
    for s in reply["sessions"].as_array_mut().into_iter().flatten() {
        let found = counted.iter().find(|(id, _)| s["id"] == id.as_str());
        if let Some((_, counts)) = found {
            s["deploy_steps"] = json!(counts);
        }
    }
}

#[derive(Serialize)]
struct SessionCounts {
    machine: String,
    name: String,
    #[serde(flatten)]
    counts: Counts,
}

// A session that ended leaves its steps on whatever list they went to since.
pub(crate) fn of_conversation(app: &AppState, view: &StateView, tracked: &Value) -> Vec<Value> {
    let store = &app.deploy_steps;
    let lists = OnceCell::new();
    let mut out = Vec::new();
    for t in tracked.as_array().into_iter().flatten() {
        let (Some(machine), Some(name)) = (t["machine"].as_str(), t["name"].as_str()) else {
            continue;
        };
        let running = view
            .sessions
            .iter()
            .find(|s| !s.stale && s.machine == machine && s.tmux.as_deref() == Some(name));
        let counted = match running {
            Some(s) => of_session(store, s),
            None => {
                let from = Origin::Session {
                    machine: machine.into(),
                    name: name.into(),
                };
                let lists: &Vec<List> = lists.get_or_init(|| store.lists());
                let said = lists
                    .iter()
                    .filter(|l| l.needs_you() && l.steps.iter().any(|s| s.from == from));
                said.max_by(|a, b| a.changed.cmp(&b.changed))
                    .and_then(counts)
            }
        };
        if let Some(counts) = counted {
            let said = SessionCounts {
                machine: machine.into(),
                name: name.into(),
                counts,
            };
            out.push(json!(said));
        }
    }
    out
}

fn waits(s: &Step) -> bool {
    s.status == Status::Open || s.status == Status::Suggested && !s.unlisted
}

fn mark_pull(app: &AppState, pull: &mut PullView, saved: &OnceCell<Vec<String>>) {
    pull.deploy_before.clear();
    pull.deploy_after = 0;
    let Some(url) = rules::pull_key(&pull.url) else {
        return;
    };
    let Some(mut list) = app.deploy_steps.list_of(&Key::Pull { url }) else {
        return;
    };
    list.steps.sort_by_key(rank);
    let waiting = list.steps.iter().filter(|s| waits(s));
    let (before, after): (Vec<&Step>, Vec<&Step>) = waiting.partition(|s| s.when == When::Before);
    if before.is_empty() && after.is_empty() {
        return;
    }
    let saved = saved.get_or_init(|| saved_values(app));
    pull.deploy_before = before.iter().map(|s| scrubbed(&s.text, saved)).collect();
    pull.deploy_after = after.len() as u64;
}

pub(crate) fn with_steps(app: &AppState, view: &mut StateView) {
    let saved = OnceCell::new();
    for s in &mut view.sessions {
        let asked = s.merge_asked.as_mut().and_then(|a| a.pull.as_mut());
        for pull in s.pull.iter_mut().chain(asked) {
            mark_pull(app, pull, &saved);
        }
    }
}

// The cards are made from the lists without the saved secrets, so they are swept on the way out.
pub(crate) fn on_cards<'a>(
    app: &AppState,
    cards: impl Iterator<Item = &'a mut Card>,
) -> HashMap<String, ListView> {
    let mut views = HashMap::new();
    let deploy: Vec<&mut Card> = cards.filter(|c| c.kind == Kind::Deploy).collect();
    if deploy.is_empty() {
        return views;
    }
    let saved = saved_values(app);
    let lists = app.deploy_steps.lists();
    for card in deploy {
        card.title = scrubbed(&card.title, &saved);
        card.text = scrubbed(&card.text, &saved);
        if let Some(list) = lists.iter().find(|l| l.id == card.about) {
            views.insert(card.id.clone(), view(list.clone(), &saved));
        }
    }
    views
}

#[derive(Serialize)]
struct Shown {
    text: String,
    when: When,
}

fn shipped_list(app: &AppState, url: &str) -> Option<List> {
    let url = rules::pull_key(url)?;
    let list = app.deploy_steps.list_of(&Key::Pull { url })?;
    counts(&list).is_some().then_some(list)
}

pub(crate) fn has_steps(app: &AppState, url: &str) -> bool {
    shipped_list(app, url).is_some()
}

pub(crate) fn on_shipped(app: &AppState, answer: &mut Value) {
    let saved = OnceCell::new();
    for pull in answer["pulls"].as_array_mut().into_iter().flatten() {
        let url = pull["url"].as_str().unwrap_or_default();
        let Some(list) = shipped_list(app, url) else {
            continue;
        };
        let saved = saved.get_or_init(|| saved_values(app));
        let shown = view(list, saved);
        let open: Vec<Shown> = shown
            .list
            .steps
            .iter()
            .filter(|s| s.status == Status::Open)
            .map(|s| Shown {
                text: s.text.clone(),
                when: s.when,
            })
            .collect();
        pull["deploy_steps"] = json!({
            "list": shown.list.id,
            "done": shown.done,
            "all": shown.all,
            "suggested": shown.suggested,
            "open": open,
        });
    }
}

fn ticket_of(list: &List) -> &str {
    match (&list.key, list.work.ticket.as_str()) {
        (Key::Ticket { id }, "") => id,
        (_, ticket) => ticket,
    }
}

#[derive(Serialize)]
struct Ticket {
    ticket: String,
    lists: Vec<ListView>,
}

#[derive(Serialize)]
struct Gone {
    id: String,
    text: String,
    when: When,
    deleted: String,
    list: String,
    work: Work,
}

fn restorable(lists: &[List], saved: &[String]) -> Vec<Gone> {
    let now = Local::now();
    let mut gone: Vec<Gone> = lists
        .iter()
        .flat_map(|l| l.deleted.iter().map(move |d| (l, d)))
        .filter(|(_, d)| d.restorable(now))
        .map(|(l, d)| Gone {
            id: d.step.id.clone(),
            text: scrubbed(&d.step.text, saved),
            when: d.step.when,
            deleted: d.deleted.clone(),
            list: l.id.clone(),
            work: l.work.clone(),
        })
        .collect();
    gone.sort_by(|a, b| b.deleted.cmp(&a.deleted));
    gone
}

async fn tab(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let saved = saved_values(&app);
    let mut lists = app.deploy_steps.lists();
    let deleted = restorable(&lists, &saved);
    lists.retain(|l| !l.steps.is_empty());
    lists.sort_by(|a, b| b.changed.cmp(&a.changed));
    let (mut waiting, done): (Vec<List>, Vec<List>) = lists.into_iter().partition(List::needs_you);
    waiting.sort_by_key(|l| !l.is_due());
    let mut tickets: Vec<Ticket> = Vec::new();
    for list in waiting {
        let ticket = ticket_of(&list).to_string();
        let shown = view(list, &saved);
        match tickets.iter_mut().find(|t| t.ticket == ticket) {
            Some(t) => t.lists.push(shown),
            None => tickets.push(Ticket {
                ticket,
                lists: vec![shown],
            }),
        }
    }
    let done: Vec<ListView> = done.into_iter().map(|l| view(l, &saved)).collect();
    Ok(Json(json!({
        "tickets": tickets,
        "done": done,
        "deleted": deleted,
        "trouble": app.deploy_steps.trouble(),
    }))
    .into_response())
}

async fn one(
    AxState(app): AxState<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let list = app.deploy_steps.lists().into_iter().find(|l| l.id == id);
    let list = list.ok_or_else(|| missing(GONE_LIST.into()))?;
    Ok(Json(view(list, &saved_values(&app))).into_response())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Target {
    pub(crate) list: Option<String>,
    pub(crate) machine: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) pull: Option<String>,
    pub(crate) ticket: Option<String>,
}

fn given(field: &Option<String>) -> Option<&str> {
    field.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

pub(crate) async fn place_of(app: &AppState, target: &Target) -> Result<Place, ApiError> {
    if let Some(id) = given(&target.list) {
        let lists = app.deploy_steps.lists();
        let list = lists.into_iter().find(|l| l.id == id);
        let list = list.ok_or_else(|| missing(GONE_LIST.into()))?;
        return Ok(Place {
            key: list.key,
            was: None,
            work: list.work,
            list: Some(list.id),
        });
    }
    if let (Some(machine), Some(name)) = (given(&target.machine), given(&target.name)) {
        let cfg = app.config()?;
        let view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
        let mut sessions = view.sessions.iter();
        let found =
            sessions.find(|s| !s.stale && s.machine == machine && s.tmux.as_deref() == Some(name));
        let s =
            found.ok_or_else(|| missing(format!("{name} does not run on {machine} any more")))?;
        return Ok(Place::of_session(s));
    }
    if let Some(pull) = given(&target.pull) {
        return pull_place(app, pull).await;
    }
    if let Some(ticket) = given(&target.ticket) {
        let id = ticket.to_uppercase();
        if !TICKET.is_match(&id) {
            return Err(bad(NO_TICKET));
        }
        if let Some(list) = work_list_of(app, &id) {
            return Ok(Place {
                key: list.key,
                was: None,
                work: list.work,
                list: Some(list.id),
            });
        }
        return Ok(Place {
            key: Key::Ticket { id: id.clone() },
            was: None,
            work: Work {
                ticket: id,
                ..Work::default()
            },
            list: None,
        });
    }
    Err(bad(NOWHERE))
}

// A ticket whose work already has a list of its own puts the step there, so it comes due with
// the merge; a list just for the ticket never does.
fn work_list_of(app: &AppState, ticket: &str) -> Option<List> {
    let lists = app.deploy_steps.lists().into_iter();
    let theirs = lists.filter(|l| {
        !matches!(l.key, Key::Ticket { .. })
            && l.stage() != Stage::SetAside
            && ticket_of(l).eq_ignore_ascii_case(ticket)
    });
    theirs.max_by(|a, b| a.changed.cmp(&b.changed))
}

async fn pull_place(app: &AppState, pull: &str) -> Result<Place, ApiError> {
    let key = rules::pull_key(pull).ok_or_else(|| bad(NOT_A_PULL))?;
    let work = seen(app, pull, &key)
        .await?
        .ok_or_else(|| missing(UNSEEN.into()))?;
    Ok(Place {
        key: Key::Pull { url: key },
        was: None,
        work,
        list: None,
    })
}

async fn seen(app: &AppState, pull: &str, key: &str) -> Result<Option<Work>, ApiError> {
    let is_it = |url: &str| rules::pull_key(url).as_deref() == Some(key);
    let tickets = app.config()?.ticket_regex();
    let polled = app.state.pulls().into_iter().find(|(_, p)| is_it(&p.url));
    if let Some(((_, _, branch), p)) = polled {
        return Ok(Some(pull_work(&p.url, &p.title, &branch, tickets.as_ref())));
    }
    let runs = app.pipelines.runs();
    if let Some(run) = runs.iter().find(|r| r.pull_url().is_some_and(|u| is_it(u))) {
        return Ok(Some(Place::of_run(run).work));
    }
    let lists = app.deploy_steps.lists();
    let kept = Key::Pull { url: key.into() };
    if let Some(list) = lists.into_iter().find(|l| l.key == kept) {
        return Ok(Some(list.work));
    }
    let (journal, wanted) = (app.journal.clone(), key.to_string());
    let logged = reading(move || {
        journal.flush();
        let from = Local::now() - Duration::days(SEEN_DAYS);
        journal.since(from).into_iter().rev().find_map(|e| {
            let p = e.pull.as_ref()?;
            let same = rules::pull_key(&p.url).as_deref() == Some(wanted.as_str());
            same.then(|| (p.url.clone(), p.title.clone(), e.branch.clone()))
        })
    })
    .await?;
    if let Some((url, title, branch)) = logged {
        return Ok(Some(pull_work(&url, &title, &branch, tickets.as_ref())));
    }
    let now = Local::now();
    let deleted = [pull, key]
        .iter()
        .any(|url| app.journal.merge_deleted(url, now));
    Ok(deleted.then(|| pull_work(pull, "", "", None)))
}

fn answer(app: &AppState, step: &Step) -> Result<Response, ApiError> {
    let (list, _) = app
        .deploy_steps
        .find(&step.id)
        .ok_or_else(|| missing(GONE_LIST.into()))?;
    answer_list(app, list)
}

fn answer_list(app: &AppState, list: List) -> Result<Response, ApiError> {
    app.state.touch();
    Ok(Json(json!({ "list": view(list, &saved_values(app)) })).into_response())
}

#[derive(Deserialize)]
struct Add {
    #[serde(flatten)]
    target: Target,
    #[serde(default)]
    text: String,
    #[serde(default)]
    when: Option<When>,
}

async fn add(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Add>,
) -> Result<Response, ApiError> {
    let place = place_of(&app, &req.target).await?;
    let added = place.add(
        &app.deploy_steps,
        &req.text,
        req.when,
        &Origin::You,
        Local::now(),
    );
    answer(&app, &added.map_err(refused)?)
}

#[derive(Deserialize)]
struct Tick {
    id: String,
    done: bool,
}

async fn tick(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Tick>,
) -> Result<Response, ApiError> {
    let ticked = app.deploy_steps.tick(&req.id, req.done, Local::now());
    answer(&app, &ticked.map_err(refused)?)
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

async fn keep(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Id>,
) -> Result<Response, ApiError> {
    let kept = app.deploy_steps.keep(&req.id, Local::now());
    answer(&app, &kept.map_err(refused)?)
}

async fn drop_step(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Id>,
) -> Result<Response, ApiError> {
    let dropped = app.deploy_steps.drop_step(&req.id, Local::now());
    answer(&app, &dropped.map_err(refused)?)
}

async fn undo(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Id>,
) -> Result<Response, ApiError> {
    let back = app.deploy_steps.undo_drop(&req.id, Local::now());
    answer(&app, &back.map_err(refused)?)
}

#[derive(Deserialize)]
struct Edit {
    id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    when: Option<When>,
}

// The page shows the words with the saved secrets swept out, so words sent back unchanged keep
// the step's own.
async fn edit(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Edit>,
) -> Result<Response, ApiError> {
    let store = &app.deploy_steps;
    let (_, step) = store.find(&req.id).ok_or_else(|| missing(GONE.into()))?;
    let shown = scrubbed(&step.text, &saved_values(&app));
    let said = match req.text.trim() == shown.trim() {
        true => Said {
            text: &step.text,
            masked: step.masked,
        },
        false => Said::from(&req.text),
    };
    let edited = store.edit(&req.id, said, req.when, Local::now());
    answer(&app, &edited.map_err(refused)?)
}

async fn delete(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Id>,
) -> Result<Response, ApiError> {
    let left = app.deploy_steps.delete(&req.id, Local::now());
    answer_list(&app, left.map_err(refused)?)
}

async fn restore(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Id>,
) -> Result<Response, ApiError> {
    let back = app.deploy_steps.restore(&req.id, Local::now());
    answer(&app, &back.map_err(refused)?)
}
