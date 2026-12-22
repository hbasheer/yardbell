use super::pulls_api::refusal;
use super::{asset, decide, detached, refused, todos_api, ApiError, AppState, Decision};
use crate::config::{Approval, LinearTeam};
use crate::dispatch::{decide_step, By};
use crate::followups::{self, Choice, FollowUp, Source, Work};
use crate::journal::Entry;
use crate::mcp_read::{saved_values, scrubbed};
use crate::pipeline::engine::takes_more;
use crate::pipeline::record::RunState;
use crate::snapshot::Activity;
use crate::state::StateView;
use crate::triggers::LINEAR_SECRET;
use crate::{projects, todos};
use axum::extract::State as AxState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

const DECIDED_SHOWN: usize = 100;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/followups.js", get(|| async { asset("followups.js") }))
        .route("/api/follow-ups", get(list))
        .route("/api/follow-ups/decide", post(choose))
        .route("/api/follow-ups/undo", post(undo))
        .route("/api/follow-ups/delete", post(remove))
        .route("/api/follow-ups/clear", post(clear))
}

fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}

#[derive(Debug, Serialize)]
struct Item {
    id: String,
    text: String,
    urgent: bool,
    at: String,
    choice: Option<Choice>,
    decided: String,
    busy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    made: Option<followups::Made>,
    #[serde(skip_serializing_if = "String::is_empty")]
    note: String,
}

#[derive(Debug, Serialize)]
pub(super) struct Group {
    pub(super) from: Source,
    work: Work,
    // The agent can still take them into this change.
    now: bool,
    // The run or conversation can still be opened.
    there: bool,
    items: Vec<Item>,
}

impl Group {
    pub(super) fn words(&self) -> String {
        let words: Vec<&str> = self.items.iter().map(|i| i.text.as_str()).collect();
        words.join("\n")
    }
}

struct Origins<'a> {
    app: &'a AppState,
    view: &'a StateView,
    at: DateTime<Local>,
}

impl Origins<'_> {
    fn takes(&self, from: &Source) -> bool {
        match from {
            Source::Run { run, .. } => {
                let run = self.app.pipelines.run(run);
                run.is_some_and(|r| takes_more(&r).is_some())
            }
            Source::Session { .. } => {
                let live = self.app.dispatch.session_of(from, self.view);
                live.is_some_and(|s| s.activity != Activity::Blocked && s.stopped.is_none())
            }
        }
    }

    // The work they come from has ended, so nobody sees its card any more. A machine that does
    // not answer says nothing about its sessions.
    fn over(&self, from: &Source) -> bool {
        match from {
            Source::Run { run, .. } => {
                let run = self.app.pipelines.run(run);
                run.is_none_or(|r| matches!(r.state, RunState::Done | RunState::Dropped))
            }
            Source::Session { machine, .. } => {
                match self.app.dispatch.session_of(from, self.view) {
                    Some(s) => s.pull.as_ref().is_some_and(|p| p.state != "open"),
                    None => {
                        let up = |m: &str| self.view.machines.iter().any(|x| x.name == m && x.up);
                        !self.app.dispatch.follows(from) || up(machine)
                    }
                }
            }
        }
    }

    fn there(&self, from: &Source) -> bool {
        match from {
            Source::Run { run, .. } => self.app.pipelines.run(run).is_some_and(|r| !r.deleting),
            Source::Session { conversation, .. } => self.app.dispatch.get(conversation).is_some(),
        }
    }

    // One that was just dropped stays where it was, for its Undo.
    fn listed(&self, f: &FollowUp) -> bool {
        let choice = match f.choice {
            Some(Choice::Drop) if f.on_card(self.at) => f.was,
            choice => choice,
        };
        match choice {
            Some(Choice::Later) => true,
            None => f.urgent || self.over(&f.from),
            Some(_) => false,
        }
    }

    fn groups(&self, all: Vec<FollowUp>) -> Vec<Group> {
        let mut out: Vec<Group> = Vec::new();
        if all.is_empty() {
            return out;
        }
        let saved = saved_values(self.app);
        for f in all {
            let item = Item {
                text: scrubbed(&f.text, &saved),
                id: f.id,
                urgent: f.urgent,
                at: f.at,
                choice: f.choice,
                decided: f.decided,
                busy: f.busy,
                made: f.made,
                note: f.note,
            };
            if let Some(group) = out.iter_mut().find(|g| g.from == f.from) {
                group.work = f.work;
                group.items.push(item);
                continue;
            }
            out.push(Group {
                now: self.takes(&f.from),
                there: self.there(&f.from),
                from: f.from,
                work: f.work,
                items: vec![item],
            });
        }
        out
    }
}

pub(super) fn on_cards(
    app: &AppState,
    view: &StateView,
    wanted: impl Fn(&Source) -> bool,
) -> Vec<Group> {
    let origins = Origins {
        app,
        view,
        at: Local::now(),
    };
    let mut all = app.dispatch.follow_ups().all();
    all.retain(|f| wanted(&f.from) && f.on_card(origins.at));
    origins.groups(all)
}

pub(super) fn pressing(app: &AppState, view: &StateView) -> Vec<Group> {
    let origins = Origins {
        app,
        view,
        at: Local::now(),
    };
    let mut all = app.dispatch.follow_ups().all();
    all.retain(FollowUp::presses);
    origins.groups(all)
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Counts {
    pub(super) listed: usize,
    pub(super) urgent: usize,
}

pub(super) fn counts(app: &AppState, view: &StateView) -> Counts {
    let origins = Origins {
        app,
        view,
        at: Local::now(),
    };
    let mut open = app.dispatch.follow_ups().all();
    open.retain(FollowUp::open);
    Counts {
        listed: open.iter().filter(|f| origins.listed(f)).count(),
        urgent: open.iter().filter(|f| f.presses()).count(),
    }
}

fn state_view(app: &AppState) -> Result<StateView, ApiError> {
    Ok(app
        .state
        .view(&app.config()?, app.ports.as_ref(), "localhost"))
}

async fn list(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let view = state_view(&app)?;
    let origins = Origins {
        app: &app,
        view: &view,
        at: Local::now(),
    };
    let all = app.dispatch.follow_ups().all();
    let (open, mut decided): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| origins.listed(f));
    decided.retain(|f| !f.open());
    decided.sort_by(|a, b| b.decided.cmp(&a.decided));
    decided.truncate(DECIDED_SHOWN);
    let mut open = origins.groups(open);
    open.reverse();
    Ok(Json(json!({ "open": open, "decided": origins.groups(decided) })).into_response())
}

#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}

async fn undo(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Ids>,
) -> Result<Response, ApiError> {
    let back = app.dispatch.follow_ups().undo(&req.ids).map_err(refused)?;
    for f in &back {
        let text = "Brought back a dropped follow-up";
        app.journal.record(entry(f, "followup.undone", text));
    }
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn remove(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Ids>,
) -> Result<Response, ApiError> {
    if req.ids.is_empty() {
        return Err(bad("choose at least one follow-up"));
    }
    let store = app.dispatch.follow_ups();
    let deleted = store.delete(&req.ids, Local::now()).map_err(refused)?;
    for f in &deleted {
        app.journal.record(deletion(f));
    }
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}

// Work that still goes on keeps its decided ones: its cards show them, and one sent back to the
// agent can still come back when it is listed again.
async fn clear(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let view = state_view(&app)?;
    let origins = Origins {
        app: &app,
        view: &view,
        at: Local::now(),
    };
    let store = app.dispatch.follow_ups();
    let finished: Vec<String> = store
        .all()
        .into_iter()
        .filter(|f| !f.open() && origins.over(&f.from) && !origins.takes(&f.from))
        .map(|f| f.id)
        .collect();
    let cleared = store.clear(&finished, origins.at);
    for f in &cleared {
        app.journal.record(deletion(f));
    }
    app.state.touch();
    Ok(Json(json!({ "ok": true, "cleared": cleared.len() })).into_response())
}

// Numbers counts deleting one that nobody decided, or that was kept for later, as dropping it.
fn deletion(f: &FollowUp) -> Entry {
    let entry = entry(f, "followup.deleted", "Deleted a follow-up");
    if f.open() {
        entry.why("dropped")
    } else {
        entry
    }
}

fn entry(f: &FollowUp, what: &str, text: &str) -> Entry {
    let entry = Entry::acted(what, text)
        .outside(followups::title_of(&f.text))
        .branch(&f.work.branch)
        .ticket(&f.work.ticket);
    match &f.from {
        Source::Run { run, pipeline, .. } => entry.run(run, pipeline),
        Source::Session {
            conversation,
            machine,
            name,
            ..
        } => entry.session(machine, name).conversation(conversation),
    }
}

#[derive(Deserialize)]
struct Chosen {
    ids: Vec<String>,
    choice: Choice,
    #[serde(default)]
    team: String,
}

// Only this route decides, and only a signed-in person reaches it: no rule, model or MCP client
// can make a ticket from what an agent wrote.
async fn choose(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Chosen>,
) -> Result<Response, ApiError> {
    if req.ids.is_empty() {
        return Err(bad("choose at least one follow-up"));
    }
    let reply = match req.choice {
        Choice::Later | Choice::Drop => {
            let store = app.dispatch.follow_ups();
            let claimed = store
                .claim(&req.ids, req.choice, Local::now())
                .map_err(refused)?;
            let (what, text) = match req.choice {
                Choice::Drop => ("followup.dropped", "Dropped a follow-up"),
                _ => ("followup.later", "Kept a follow-up for later"),
            };
            for f in &claimed {
                app.journal.record(entry(f, what, text));
            }
            json!({ "ok": true })
        }
        Choice::Now => {
            let (app, ids) = (app.clone(), req.ids);
            detached(async move { do_now(&app, &ids).await }).await?
        }
        Choice::Todo => to_do(&app, &req.ids)?,
        Choice::Ticket => {
            let (app, ids, team) = (app.clone(), req.ids, req.team);
            detached(async move { make_tickets(&app, &ids, &team).await }).await?
        }
    };
    app.state.touch();
    Ok(Json(reply).into_response())
}

fn chosen(app: &AppState, ids: &[String]) -> Result<Vec<FollowUp>, ApiError> {
    app.dispatch.place_follow_ups(&state_view(app)?);
    let all = app.dispatch.follow_ups().all().into_iter();
    let chosen: Vec<FollowUp> = all.filter(|f| ids.contains(&f.id)).collect();
    if chosen.len() < ids.len() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "this follow-up is not there any more".into(),
        ));
    }
    Ok(chosen)
}

async fn do_now(app: &Arc<AppState>, ids: &[String]) -> Result<Value, ApiError> {
    let chosen = chosen(app, ids)?;
    let from = chosen[0].from.clone();
    if chosen.iter().any(|f| f.from != from) {
        return Err(bad("choose follow-ups of one run or session at a time"));
    }
    let view = state_view(app)?;
    let origins = Origins {
        app,
        view: &view,
        at: Local::now(),
    };
    if !origins.takes(&from) {
        let why = match &from {
            Source::Run { .. } => "this run does not wait for your approval any more",
            Source::Session { .. } => "this session cannot take more work now",
        };
        return Err(ApiError(StatusCode::CONFLICT, why.into()));
    }
    let store = app.dispatch.follow_ups();
    let claimed = store
        .claim(ids, Choice::Now, Local::now())
        .map_err(refused)?;
    let saved = saved_values(app);
    let clean = |f: &FollowUp| scrubbed(&f.text, &saved);
    let texts: Vec<String> = claimed.iter().map(clean).collect();
    let sent = match &from {
        Source::Run { run, .. } => app
            .pipelines
            .take_more(run, texts)
            .map(|_| ())
            .map_err(|e| ApiError(StatusCode::CONFLICT, e)),
        Source::Session {
            conversation,
            machine,
            name,
            ..
        } => send(app, conversation, machine, name, &texts).await,
    };
    if let Err(e) = sent {
        store.release(ids);
        return Err(e);
    }
    store.settle(ids, None);
    for f in &claimed {
        let text = "Had a follow-up done in the same change";
        app.journal.record(entry(f, "followup.done_now", text));
    }
    Ok(json!({ "ok": true }))
}

// The person's click is the approval, so a rule that asks does not ask again, and one that
// refuses still does.
async fn send(
    app: &Arc<AppState>,
    conversation: &str,
    machine: &str,
    name: &str,
    texts: &[String],
) -> Result<(), ApiError> {
    if app.stop.is_on() {
        return Err(ApiError(StatusCode::CONFLICT, crate::stop::REFUSED.into()));
    }
    let text = followups::do_now(texts);
    let input = json!({ "machine": machine, "name": name, "text": text });
    let cfg = app.config()?;
    crate::mcp::check(app, &cfg, "send_to_session", &input)?;
    let step = crate::mcp::step_of(app, "send_to_session", &input);
    let verdict = decide_step(cfg.dispatch.approval, &cfg.dispatch.rules, &step);
    if verdict.approval == Approval::Deny {
        return Err(ApiError(StatusCode::FORBIDDEN, refusal(verdict.rule)));
    }
    let step = app
        .dispatch
        .propose(
            conversation,
            "send_to_session",
            input,
            By::You,
            None,
            verdict.rule,
        )
        .map_err(refused)?;
    let approve = Decision {
        decision: "approve".into(),
        input: None,
        again: false,
    };
    let id = step["id"].as_str().unwrap_or_default();
    let ran = decide(app, conversation, id, &approve).await?;
    match ran["result"]["ok"].as_bool() {
        Some(true) => Ok(()),
        _ => Err(ApiError::gateway(
            ran["result"]["text"]
                .as_str()
                .unwrap_or("it was not sent")
                .to_string(),
        )),
    }
}

async fn make_tickets(app: &Arc<AppState>, ids: &[String], team: &str) -> Result<Value, ApiError> {
    let chosen = chosen(app, ids)?;
    let secrets = app.secrets()?;
    let key = secrets.get(LINEAR_SECRET).ok_or_else(|| {
        bad("Add your Linear API key in Settings, under Integrations, to make tickets")
    })?;
    let linear = app.pipelines.linear();

    let mut places: HashMap<String, Option<(LinearTeam, String)>> = HashMap::new();
    for ticket in chosen.iter().map(|f| f.work.ticket.clone()) {
        if !ticket.is_empty() && !places.contains_key(&ticket) {
            let place = linear.place(key, &ticket).await;
            places.insert(ticket, place.map_err(ApiError::gateway)?);
        }
    }
    let place_of = |f: &FollowUp| places.get(&f.work.ticket).cloned().flatten();
    let other = match chosen.iter().all(|f| place_of(f).is_some()) {
        true => None,
        false => match other_team(app, &linear, key, team).await? {
            Ok(team) => Some(team),
            Err(teams) => return Ok(json!({ "teams": teams })),
        },
    };

    let store = app.dispatch.follow_ups();
    store
        .claim(ids, Choice::Ticket, Local::now())
        .map_err(refused)?;
    let saved = saved_values(app);
    let mut made: Vec<followups::Made> = Vec::new();
    for mut f in chosen {
        let place = place_of(&f);
        let team = place.as_ref().map(|(team, _)| team).or(other.as_ref());
        let team = team.map(|t| t.id.as_str()).unwrap_or_default();
        if let Some((_, url)) = &place {
            f.work.ticket_url.clone_from(url);
        }
        let (title, text) = followups::ticket_text(&f, &scrubbed(&f.text, &saved));
        match linear.create(key, team, &title, &text).await {
            Ok(ticket) => {
                store.settle(std::slice::from_ref(&f.id), Some(ticket.clone()));
                let text = format!("Made {} from a follow-up", ticket.id);
                let entry = entry(&f, "followup.ticket", &text).ticket(&ticket.id);
                app.journal.record(entry);
                made.push(ticket);
            }
            Err(e) => {
                store.release(ids);
                app.state.touch();
                return Err(ApiError::gateway(after(&made, &e)));
            }
        }
    }
    Ok(json!({ "made": made }))
}

// Each one goes to the project its folder belongs to. One from before folders were kept, or from a
// folder in no project, has no project yet.
fn to_do(app: &AppState, ids: &[String]) -> Result<Value, ApiError> {
    let chosen = chosen(app, ids)?;
    if let Some(f) = chosen.iter().find(|f| f.choice != Some(Choice::Later)) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("\"{}\" is not kept for later", followups::title_of(&f.text)),
        ));
    }
    let cfg = app.config()?;
    let saved = saved_values(app);
    let mut items = Vec::new();
    for f in chosen {
        let (title, notes) = followups::todo_text(&f, &scrubbed(&f.text, &saved));
        app.todos
            .may_add(&title, &notes)
            .map_err(todos_api::refused)?;
        let project = projects::owner(&cfg.projects.added, &f.work.machine, &f.work.path)
            .map(|a| projects::id_of(&a.machine, &a.path));
        items.push((f, project, title, notes));
    }
    let store = app.dispatch.follow_ups();
    store
        .claim(ids, Choice::Todo, Local::now())
        .map_err(refused)?;
    let mut added: Vec<String> = Vec::new();
    for (f, project, title, notes) in items {
        let made = app.todos.add(
            project.as_deref(),
            &title,
            &notes,
            todos::By::You,
            Local::now(),
        );
        let todo = match made {
            Ok(todo) => todo,
            Err(e) => {
                store.release(ids);
                app.state.touch();
                let ApiError(status, error) = todos_api::refused(e);
                return Err(ApiError(status, added_before(&added, &error)));
            }
        };
        store.settle(std::slice::from_ref(&f.id), None);
        let label = todos::label(todo.id);
        let text = match project.as_deref() {
            Some(id) => format!(
                "Moved a follow-up to To do as {label} in {}",
                todos_api::name_of(&cfg, Some(id))
            ),
            None => format!("Moved a follow-up to To do as {label} with no project yet"),
        };
        app.journal.record(entry(&f, "followup.todo", &text));
        added.push(label);
    }
    Ok(json!({ "ok": true, "added": added }))
}

fn added_before(added: &[String], error: &str) -> String {
    match added.is_empty() {
        true => error.to_string(),
        false => format!("Added {}. Then this went wrong: {error}", added.join(", ")),
    }
}

fn after(made: &[followups::Made], error: &str) -> String {
    if made.is_empty() {
        return error.to_string();
    }
    let ids: Vec<&str> = made.iter().map(|m| m.id.as_str()).collect();
    format!("Made {}. Then this went wrong: {error}", ids.join(", "))
}

// The inner error holds the teams to ask the person about.
async fn other_team(
    app: &Arc<AppState>,
    linear: &crate::pipeline::linear::Linear,
    key: &str,
    named: &str,
) -> Result<Result<LinearTeam, Vec<LinearTeam>>, ApiError> {
    if let Some(team) = app.config()?.linear.team.filter(|_| named.is_empty()) {
        return Ok(Ok(team));
    }
    let mut teams = linear.teams(key).await.map_err(ApiError::gateway)?;
    if named.is_empty() {
        return match teams.len() {
            0 => Err(ApiError::gateway(
                "Linear shows no team for your key".into(),
            )),
            1 => Ok(Ok(teams.remove(0))),
            _ => Ok(Err(teams)),
        };
    }
    let team = teams
        .into_iter()
        .find(|t| t.id == named)
        .ok_or_else(|| bad("there is no such team in Linear"))?;
    let keep = team.clone();
    app.settings
        .change(|cfg| {
            cfg.linear.team = Some(keep);
            Ok(())
        })
        .map_err(ApiError::internal)?;
    Ok(Ok(team))
}
