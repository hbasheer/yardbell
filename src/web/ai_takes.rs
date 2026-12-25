use super::{todos_api, ApiError, AppState};
use crate::agent_mode::{mode_at, run_key, works_anywhere, Mode};
use crate::ai::line::pipeline_merges;
use crate::ai::place::{of_work, pipeline_at, Place, Seen};
use crate::ai::takes::{Mark, Next, Read, Source, Work, LINEAR, UNSTARTED_COUNTS_MINUTES};
use crate::ai::wake::Event;
use crate::ai::AiWork;
use crate::config::Config;
use crate::journal;
use crate::pipeline::prompts::{quoted, TicketText};
use crate::pipeline::record::{Subject, TicketRef, STARTED_BY_AI};
use crate::projects::{id_of, Added};
use crate::todos::{By, State, Todo, Todos};
use crate::triggers::LINEAR_SECRET;
use axum::extract::State as AxState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chrono::{DateTime, Local};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const NO_LONGER: &str = "it is no longer yours in a status the AI takes";

fn no_longer(id: &str) -> String {
    format!("{id} is no longer yours in a status the AI takes")
}
const NO_PROJECT: &str = "todo:none";
const NOT_THE_AIS: &str = "This work is not the AI's any more";
const MOST_GIVEN: usize = 20;

fn works_at(cfg: &Config, home: &Added) -> bool {
    cfg.machine(&home.machine).is_some()
        && mode_at(cfg, &home.machine, Some(&home.path)) == Mode::Ai
}

fn ai_projects(cfg: &Config) -> impl Iterator<Item = &Added> {
    cfg.projects.added.iter().filter(|a| works_at(cfg, a))
}

fn ai_project<'a>(cfg: &'a Config, id: &str) -> Option<&'a Added> {
    cfg.projects.get(id).filter(|a| works_at(cfg, a))
}

fn place_of(cfg: &Config, home: &Added) -> String {
    let name = journal::mode::project_name(cfg, &id_of(&home.machine, &home.path));
    format!("{name} on {}", home.machine)
}

pub(super) fn linear_key(app: &AppState) -> Result<String, String> {
    let secrets = app.secrets().map_err(|e| e.1)?;
    secrets.get(LINEAR_SECRET).map(str::to_string).ok_or_else(|| {
        format!(
            "the secret {LINEAR_SECRET} is not set. Add your Linear API key under Settings, Connections"
        )
    })
}

async fn linear_works(
    app: &AppState,
    cfg: &Config,
    project: &str,
    home: &Added,
) -> Result<(String, Vec<Work>), String> {
    let takes = &cfg.agent_mode.takes;
    let key = linear_key(app)?;
    let tickets = app
        .pipelines
        .linear()
        .open_where(&key, &takes.filter)
        .await?;
    let filter = serde_json::to_string(&takes.filter).unwrap_or_default();
    let fingerprint = format!("{project}|{}|{filter}", takes.states.join(", "));
    let place = place_of(cfg, home);
    let works = tickets
        .into_iter()
        .filter(|t| takes.in_state(&t.state))
        .map(|t| Work {
            key: format!("ticket:{}", t.id),
            source: Source::Linear,
            id: t.id,
            item: t.linear_id,
            title: t.title,
            url: t.url,
            project: project.to_string(),
            place: place.clone(),
            priority: t.priority,
            created: t.created,
            order: 0,
            seen: String::new(),
        })
        .collect();
    Ok((fingerprint, works))
}

// Only a change the person makes to the item lets the AI propose a project for it again.
fn seen_of(t: &Todo) -> String {
    let said = format!(
        "{}\n{}\n{}",
        t.project.as_deref().unwrap_or_default(),
        t.title,
        t.notes
    );
    let hash = Sha256::digest(said.as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn todo_work(cfg: &Config, t: &Todo) -> Work {
    let place = t
        .project
        .as_deref()
        .and_then(|p| cfg.projects.get(p))
        .map(|home| place_of(cfg, home))
        .unwrap_or_default();
    Work {
        key: format!("ticket:todo:{}", t.id),
        source: Source::Todo,
        id: crate::todos::label(t.id),
        item: t.id.to_string(),
        title: t.title.clone(),
        url: String::new(),
        project: t.project.clone().unwrap_or_default(),
        place,
        priority: 0,
        created: t.at.clone(),
        order: t.order,
        seen: seen_of(t),
    }
}

async fn read(app: &AppState, cfg: &Config) -> Read {
    let linear_to = cfg.agent_mode.linear_to.as_deref();
    let linear = match linear_to.and_then(|id| Some((id, ai_project(cfg, id)?))) {
        Some((id, home)) => Some(linear_works(app, cfg, id, home).await),
        None => None,
    };
    let items = app.todos.for_ai();
    let mut todos: Vec<(String, Vec<Work>)> = ai_projects(cfg)
        .map(|home| {
            let id = id_of(&home.machine, &home.path);
            let works = items
                .iter()
                .filter(|t| t.project.as_deref() == Some(id.as_str()))
                .map(|t| todo_work(cfg, t))
                .collect();
            (todo_source(&id), works)
        })
        .collect();
    if works_anywhere(cfg) {
        let works = items
            .iter()
            .filter(|t| t.project.is_none())
            .map(|t| todo_work(cfg, t))
            .collect();
        todos.push((NO_PROJECT.to_string(), works));
    }
    let on_list = items
        .iter()
        .map(|t| format!("ticket:todo:{}", t.id))
        .collect();
    Read {
        linear,
        todos,
        on_list,
    }
}

struct Holding<'a> {
    app: &'a AppState,
    seen: &'a Seen<'a>,
    up: &'a [&'a str],
    now: DateTime<Local>,
}

impl Holding<'_> {
    // Taken work keeps its room while its run or session goes on, or, before it has either, for a
    // while and while the AI asks the person about it. With `theirs`, only while it is still the
    // AI's: work the person took over frees the room.
    fn holds(&self, mark: &Mark, theirs: bool) -> bool {
        let Mark::Took {
            at,
            conversation,
            run,
            session,
            ..
        } = mark
        else {
            return false;
        };
        let the_ais = |key: &str| !theirs || of_work(self.seen, key) == Place::Ai;
        if let Some(id) = run {
            let going = self
                .seen
                .runs
                .iter()
                .any(|r| r.id == *id && r.state.active());
            return going && the_ais(&run_key(id));
        }
        if let Some(session) = session {
            let key = format!("session:{session}");
            let (machine, name) = session.split_once(':').unwrap_or_default();
            let listed = self
                .seen
                .sessions
                .iter()
                .any(|s| s.machine == machine && s.tmux.as_deref() == Some(name));
            if !listed {
                return !self.up.contains(&machine);
            }
            return the_ais(&key);
        }
        let young = DateTime::parse_from_rfc3339(at).is_ok_and(|at| {
            self.now.signed_duration_since(at) < chrono::Duration::minutes(UNSTARTED_COUNTS_MINUTES)
        });
        young || self.app.dispatch.open_asks_in(conversation) > 0
    }
}

fn followed(marks: &BTreeMap<String, Mark>) -> HashSet<String> {
    marks
        .iter()
        .filter(|(_, m)| matches!(m, Mark::Took { .. } | Mark::Asked { .. }))
        .map(|(k, _)| k.clone())
        .collect()
}

fn sources(cfg: &Config) -> Vec<String> {
    let linear = cfg.agent_mode.linear_to.as_deref();
    let mut names: Vec<String> = linear
        .and_then(|id| ai_project(cfg, id))
        .map(|_| LINEAR.to_string())
        .into_iter()
        .collect();
    names.extend(ai_projects(cfg).map(|home| todo_source(&id_of(&home.machine, &home.path))));
    if works_anywhere(cfg) {
        names.push(NO_PROJECT.to_string());
    }
    names
}

fn todo_source(project: &str) -> String {
    format!("todo:{project}")
}

// A place switched Human and back between two looks would otherwise keep its old baseline, and
// what came while it was Human would start as new work.
pub(crate) fn forget_what_left(app: &AppState) {
    if let Ok(cfg) = app.config() {
        app.taken.keep_sources(&sources(&cfg));
    }
}

const UNSTARTED: &str = "its turn ended without starting it, so it waits in Next for the AI";
const UNPLACED: &str = "it proposed no project for it";

// Nothing is waiting for the AI's turn or for the person, so the work will not start by itself.
fn turn_over(app: &AppState, key: &str, conversation: Option<&str>) -> bool {
    !app.wakes.waits(key)
        && conversation.is_none_or(|id| {
            !app.dispatch.is_busy(id)
                && app.dispatch.pending(id).is_empty()
                && app.dispatch.open_asks_in(id) == 0
        })
}

fn let_go_of_unstarted(app: &AppState, now: DateTime<Local>) {
    for (key, mark) in app.taken.marks() {
        match mark {
            Mark::Took {
                conversation,
                run: None,
                session: None,
                ..
            } if turn_over(app, &key, Some(&conversation)) => {
                if let Some(work) = app.taken.not_started(&key, now) {
                    app.journal.record(journal::ai::left(&work.id, UNSTARTED));
                }
            }
            Mark::Asked { .. } => {
                let conversation = app.dispatch.ai_conversation_of(&key);
                if turn_over(app, &key, conversation.as_deref()) && app.taken.declined(&key, now) {
                    app.journal
                        .record(journal::ai::left(&work_id(&key), UNPLACED));
                }
            }
            _ => {}
        }
    }
}

// An item the AI started is not its to start again, whatever came of it, so its mark stays while
// the item is kept.
fn started_by_the_ai(app: &AppState, mark: &Mark) -> bool {
    let Mark::Took {
        work, run, session, ..
    } = mark
    else {
        return false;
    };
    work.source == Source::Todo
        && (run.is_some() || session.is_some())
        && item_of(app, work).is_ok_and(|t| t.last_by == Some(By::Ai))
}

pub(crate) async fn look(app: &AppState, now: DateTime<Local>, force: bool) -> Vec<String> {
    let _looking = app.taken.one_at_a_time().await;
    if app.stop.is_on() || (!force && !app.taken.due(now)) {
        return Vec::new();
    }
    let Ok(cfg) = app.config() else {
        return Vec::new();
    };
    let read = read(app, &cfg).await;
    if app.stop.is_on() {
        return Vec::new();
    }
    let paused = app.ai_pause.is_on();
    let before = app.taken.marks();
    let shown = (app.taken.next(), app.taken.problem());
    let_go_of_unstarted(app, now);
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    let runs = app.pipelines.runs();
    let up: Vec<&str> = view
        .machines
        .iter()
        .filter(|m| m.up)
        .map(|m| m.name.as_str())
        .collect();
    let seen = Seen {
        cfg: &cfg,
        hands: &app.hands,
        fenced: &app.fenced,
        sessions: &view.sessions,
        runs: &runs,
    };
    let holding = Holding {
        app,
        seen: &seen,
        up: &up,
        now,
    };
    let busy: HashSet<String> = runs
        .iter()
        .filter(|r| r.state.active())
        .map(|r| r.key.clone())
        .collect();
    let room = match paused {
        true => 0,
        false => usize::from(cfg.agent_mode.takes.at_once)
            .saturating_sub(app.taken.active(|m| holding.holds(m, true))),
    };
    let kept = |m: &Mark| holding.holds(m, false) || started_by_the_ai(app, m);
    let picked = app.taken.settle(&read, &busy, kept, room, now);
    let after = app.taken.marks();
    let still = followed(&after);
    // Declining the AI's project on a card turns Asked into Skipped outside a look, so the item is
    // let go here once the AI has heard of it.
    let declined = before
        .iter()
        .filter(|(key, m)| {
            matches!(m, Mark::Skipped { .. }) && !still.contains(*key) && !app.wakes.waits(key)
        })
        .map(|(key, _)| key.clone());
    let left: Vec<String> = followed(&before)
        .difference(&still)
        .cloned()
        .chain(declined)
        .collect();
    for key in &left {
        app.wakes.unfollow(key);
        if !after.contains_key(key) {
            app.wakes.let_go(key);
        }
    }
    let mut took = Vec::new();
    for work in &picked.start {
        match take(app, &cfg, work, now).await {
            Ok(_) => took.push(work.key.clone()),
            Err(e) => tracing::info!(work = %work.key, "the AI did not take it: {e}"),
        }
    }
    if let Some(work) = picked.place.as_ref().filter(|_| !paused) {
        if let Err(e) = take(app, &cfg, work, now).await {
            tracing::info!(work = %work.key, "the AI did not ask where it belongs: {e}");
        }
    }
    let changed = app.taken.marks() != before || (app.taken.next(), app.taken.problem()) != shown;
    if changed {
        app.state.touch();
    }
    took
}

fn source_word(source: Source) -> &'static str {
    match source {
        Source::Linear => "Linear",
        Source::Todo => "To do",
    }
}

pub(super) fn item_of(app: &AppState, work: &Work) -> Result<Todo, String> {
    work.item
        .parse()
        .ok()
        .and_then(|n| app.todos.get(n))
        .ok_or_else(|| format!("{} is no longer on the To do list", work.id))
}

async fn text_of(app: &AppState, cfg: &Config, work: &Work) -> Result<TicketText, String> {
    if work.source == Source::Todo {
        // An earlier take in this batch awaits Linear, so the person may have started it since.
        let item = item_of(app, work)?;
        let still_the_ais = item.state == State::Open
            && matches!(item.last_by, None | Some(By::Ai))
            && item.project.as_deref().unwrap_or_default() == work.project;
        if !still_the_ais {
            return Err(format!(
                "{} was started, closed or moved since the AI looked",
                work.id
            ));
        }
        return Ok(TicketText {
            description: item.notes,
            ..TicketText::default()
        });
    }
    if !stands(app, cfg, work).await? {
        return Err(no_longer(&work.id));
    }
    let (text, _) = app
        .pipelines
        .linear()
        .ticket(&linear_key(app)?, &work.item, &cfg.pipelines.team_domains)
        .await?;
    Ok(text)
}

// Linear may have moved the ticket or given it to someone else since the AI listed it. One that is
// no longer the AI's to take is left, so the next look sees it as new only if it comes back.
async fn stands(app: &AppState, cfg: &Config, work: &Work) -> Result<bool, String> {
    let standing = app
        .pipelines
        .linear()
        .standing(&linear_key(app)?, &work.item)
        .await?;
    let takes = &cfg.agent_mode.takes;
    if standing.is_some_and(|s| s.mine && takes.in_state(&s.state.name)) {
        return Ok(true);
    }
    app.journal.record(journal::ai::left(&work.id, NO_LONGER));
    app.taken.forget(&work.key);
    app.wakes.unfollow(&work.key);
    Ok(false)
}

fn pipelines_at(app: &AppState, cfg: &Config, home: &Added) -> Vec<String> {
    app.pipelines
        .library()
        .list()
        .into_iter()
        .filter(|d| !d.steps.is_empty() && !pipeline_merges(d))
        .filter(|d| pipeline_at(cfg, d, home) == Place::Ai)
        .map(|d| format!("{} ({})", d.name, d.id))
        .collect()
}

fn projects_named(cfg: &Config) -> Vec<String> {
    ai_projects(cfg)
        .map(|a| {
            let id = id_of(&a.machine, &a.path);
            format!("{} ({id})", journal::mode::project_name(cfg, &id))
        })
        .collect()
}

pub(crate) async fn take(
    app: &AppState,
    cfg: &Config,
    work: &Work,
    now: DateTime<Local>,
) -> Result<String, String> {
    let text = text_of(app, cfg, work).await?;
    let ai = AiWork {
        key: work.key.clone(),
        title: format!("{}: {}", work.id, work.title),
    };
    if work.project.is_empty() {
        let conversation = app.dispatch.ai_conversation(&ai);
        app.taken.asked(work, now);
        app.wakes.follow(&work.key);
        let event = Event::Unplaced {
            id: work.id.clone(),
            title: work.title.clone(),
            text: quoted(&text),
            projects: projects_named(cfg),
        };
        app.wakes.push(&ai, event);
        return Ok(conversation);
    }
    let home = ai_project(cfg, &work.project)
        .ok_or_else(|| format!("{} is not an AI place now", work.place))?;
    let source = source_word(work.source);
    let conversation = app.dispatch.ai_conversation(&ai);
    app.taken.took(work, &conversation, now);
    app.wakes.follow(&work.key);
    let event = Event::Picked {
        source: source.into(),
        id: work.id.clone(),
        title: work.title.clone(),
        place: format!("{}, {}", work.place, home.path),
        text: quoted(&text),
        pipelines: pipelines_at(app, cfg, home),
    };
    app.wakes.push(&ai, event);
    app.journal.record(journal::ai::took(
        &conversation,
        &work.id,
        &work.title,
        &work.place,
        source,
    ));
    Ok(conversation)
}

pub(crate) fn work_of(app: &AppState, conversation: &str) -> Option<AiWork> {
    app.dispatch
        .ai_work(conversation)
        .filter(|w| w.key.starts_with("ticket:"))
}

pub(crate) fn work_id(key: &str) -> String {
    let key = key.strip_prefix("ticket:").unwrap_or(key);
    match key.strip_prefix("todo:").map(str::parse) {
        Some(Ok(n)) => crate::todos::label(n),
        _ => key.to_string(),
    }
}

pub(crate) fn home_of(cfg: &Config, todos: &Todos, key: &str) -> Result<Added, String> {
    let id = work_id(key);
    let project = match key.strip_prefix("ticket:todo:") {
        Some(n) => n
            .parse()
            .ok()
            .and_then(|n| todos.get(n))
            .ok_or_else(|| format!("{id} is no longer on the To do list"))?
            .project
            .ok_or_else(|| format!("{id} has no project yet"))?,
        None if key.starts_with("ticket:") => cfg
            .agent_mode
            .linear_to
            .clone()
            .ok_or_else(|| "Linear tickets go to no project now".to_string())?,
        None => return Err(format!("{key} is not work the AI took")),
    };
    let name = journal::mode::project_name(cfg, &project);
    let home = cfg
        .projects
        .get(&project)
        .ok_or_else(|| format!("{name} is no longer a project"))?;
    if !works_at(cfg, home) {
        return Err(format!("{name} is not an AI place now"));
    }
    Ok(home.clone())
}

fn conflict(why: String) -> ApiError {
    ApiError(StatusCode::CONFLICT, why)
}

fn only_its_own(work: &Work, tool: &str, input: &Value) -> bool {
    if tool == "start_session" {
        return match work.source {
            Source::Todo => {
                input["todo"].is_null()
                    || input["todo"]
                        .as_u64()
                        .is_some_and(|n| n.to_string() == work.item)
            }
            Source::Linear => input["todo"].is_null(),
        };
    }
    let tickets = input["tickets"].as_array().into_iter().flatten();
    let prs = input["prs"].as_array().map_or(0, Vec::len);
    tickets
        .map(|t| t.as_str().unwrap_or_default().trim())
        .all(|t| t.eq_ignore_ascii_case(&work.id))
        && prs == 0
        && input["diagram"].is_null()
}

// A session name is used again once its session is gone, so the AI's carry a tag of their own and
// the name it keeps can never be a session the person started later.
fn session_tag() -> String {
    use rand::Rng;
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(6)
        .map(|b| char::from(b).to_ascii_lowercase())
        .collect()
}

pub(crate) async fn start_work(
    app: &AppState,
    conversation: &str,
    work: &AiWork,
    tool: &str,
    input: &Value,
) -> Result<Value, ApiError> {
    journal::in_step(starting(app, conversation, work, tool, input)).await
}

async fn starting(
    app: &AppState,
    conversation: &str,
    work: &AiWork,
    tool: &str,
    input: &Value,
) -> Result<Value, ApiError> {
    if app.stop.is_on() {
        return Err(conflict(crate::stop::REFUSED.into()));
    }
    let Some(Mark::Took {
        work: taken,
        run,
        session,
        ..
    }) = app.taken.marks().remove(&work.key)
    else {
        return Err(conflict(NOT_THE_AIS.into()));
    };
    let cfg = app.config()?;
    let home = home_of(&cfg, &app.todos, &work.key).map_err(conflict)?;
    if !only_its_own(&taken, tool, input) {
        return Err(conflict(format!(
            "This conversation follows {}. It starts only that, in {}, {}.",
            taken.id, taken.place, home.path
        )));
    }
    if let Some(going) = app.pipelines.running(&work.key) {
        return Err(conflict(format!(
            "{} is already in a run of {}",
            taken.id, going.pipeline_name
        )));
    }
    if run.is_some() || session.is_some() {
        return Err(conflict(format!(
            "{} was started by the AI already. The person starts it again from To do or Pipelines.",
            taken.id
        )));
    }
    let item = match taken.source {
        Source::Linear => {
            if !stands(app, &cfg, &taken).await.map_err(ApiError::gateway)? {
                return Err(conflict(format!(
                    "{}, so it was left",
                    no_longer(&taken.id)
                )));
            }
            None
        }
        Source::Todo => Some(
            taken
                .item
                .parse::<u64>()
                .map_err(|_| conflict(format!("{} is no longer on the To do list", taken.id)))?,
        ),
    };
    let _starting = item
        .map(|n| app.todos.hold(n))
        .transpose()
        .map_err(todos_api::refused)?;
    let theirs = item
        .and_then(|n| app.todos.get(n))
        .is_some_and(|t| !matches!(t.last_by, None | Some(By::Ai)));
    if theirs {
        app.journal.record(journal::ai::left(
            &taken.id,
            "it was started by someone else",
        ));
        app.taken.forget(&work.key);
        app.wakes.unfollow(&work.key);
        return Err(conflict(NOT_THE_AIS.into()));
    }
    let ended = item
        .map(|n| todos_api::may_start(app, n))
        .transpose()?
        .unwrap_or_default();
    let now = Local::now();
    match tool {
        "run_pipeline" => {
            let pipeline = input["id"].as_str().unwrap_or_default();
            let ticket = match item.and_then(|n| app.todos.get(n)) {
                Some(todo) => TicketRef {
                    source: crate::todos::SOURCE.into(),
                    item_id: todo.id.to_string(),
                    id: crate::todos::label(todo.id),
                    title: todo.title,
                    description: todo.notes,
                    ..TicketRef::default()
                },
                None => TicketRef {
                    source: String::new(),
                    item_id: taken.item.clone(),
                    id: taken.id.clone(),
                    title: taken.title.clone(),
                    url: taken.url.clone(),
                    priority: taken.priority,
                    ..TicketRef::default()
                },
            };
            let project = id_of(&home.machine, &home.path);
            let place = todos_api::place_in(app, &cfg, &project, &ticket.id, &ticket.title)?;
            let subject = Subject {
                ticket: Some(ticket),
                pr: None,
            };
            let run = app
                .pipelines
                .start_alone(pipeline, subject, Some(place), STARTED_BY_AI)
                .map_err(conflict)?;
            if let Some(n) = item {
                if let Err(refused) = app.todos.start_run(n, By::Ai, &run.id, ended, now) {
                    let _ = app.pipelines.drop_run(&run.id);
                    let ApiError(status, why) = todos_api::refused(refused);
                    return Err(ApiError(status, format!("{why}, so the run was dropped")));
                }
                app.pipelines.todo_linked(&run.id, now);
            }
            app.dispatch.follow(conversation, &run_key(&run.id));
            app.taken.started(&work.key, Some(&run.id), None);
            app.state.touch();
            Ok(json!({ "runs": [{ "id": run.id, "subject": run.subject.label() }] }))
        }
        "start_session" => {
            let asks = cfg.deploy_steps.ask_agents;
            let task = crate::followups::task(tool, false, input.clone(), asks);
            let asked = crate::mcp::for_conversation(tool, task, conversation);
            let mut req: super::NewSession = serde_json::from_value(asked)
                .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
            req.name_tag = session_tag();
            let machine = req.machine.clone();
            let started = super::start_session(app, req).await?;
            app.check(&machine).await;
            let name = started["name"].as_str().unwrap_or_default();
            if let Some(n) = item {
                app.todos
                    .start_session(n, By::Ai, &machine, name, ended, now)
                    .map_err(|refused| {
                        let ApiError(status, why) = todos_api::refused(refused);
                        ApiError(status, format!("{name} started, but {why}"))
                    })?;
            }
            app.taken
                .started(&work.key, None, Some(&format!("{machine}:{name}")));
            if let Some(path) = started["path"].as_str() {
                app.taken
                    .worked_in(&work.key, path, started["made"].as_str());
            }
            app.state.touch();
            Ok(started)
        }
        other => Err(ApiError(
            StatusCode::BAD_REQUEST,
            format!("{other} does not start the AI's work"),
        )),
    }
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/ai/look", post(look_now))
        .route("/api/ai/next/start", post(start_next))
        .route("/api/ai/next/skip", post(skip_next))
}

// The list is kept from the last look, so what has left an AI place, or was started, since is
// neither offered nor taken.
fn free(app: &AppState, cfg: &Config, items: &[Todo], work: &Work) -> Result<(), String> {
    let in_place = match work.source {
        Source::Todo if work.project.is_empty() => works_anywhere(cfg),
        Source::Todo => ai_project(cfg, &work.project).is_some(),
        Source::Linear => {
            cfg.agent_mode.linear_to.as_deref() == Some(work.project.as_str())
                && ai_project(cfg, &work.project).is_some()
        }
    };
    if !in_place {
        return Err(format!("{} is no longer in an AI place", work.id));
    }
    let open = |t: &Todo| {
        t.id.to_string() == work.item && t.project.as_deref().unwrap_or_default() == work.project
    };
    if work.source == Source::Todo && !items.iter().any(open) {
        return Err(format!(
            "{} was started, closed or moved since the AI looked",
            work.id
        ));
    }
    if let Some(going) = app.pipelines.running(&work.key) {
        return Err(format!(
            "{} is already in a run of {}",
            work.id, going.pipeline_name
        ));
    }
    Ok(())
}

pub(crate) fn offered(app: &AppState, cfg: &Config) -> Vec<Next> {
    let items = app.todos.for_ai();
    app.taken
        .next()
        .into_iter()
        .filter(|n| free(app, cfg, &items, &n.work).is_ok())
        .collect()
}

fn not_listed(why: String) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, why)
}

async fn look_now(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    look(&app, Local::now(), true).await;
    let cfg = app.config()?;
    Ok(
        Json(json!({ "next": offered(&app, &cfg), "problem": app.taken.problem() }))
            .into_response(),
    )
}

#[derive(Deserialize)]
struct Given {
    keys: Vec<String>,
}

async fn start_next(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Given>,
) -> Result<Response, ApiError> {
    let mut keys = req.keys;
    let mut once = HashSet::new();
    keys.retain(|k| once.insert(k.clone()));
    if keys.is_empty() || keys.len() > MOST_GIVEN {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            format!("Give the AI 1 to {MOST_GIVEN} pieces of work at a time"),
        ));
    }
    if app.stop.is_on() {
        return Err(conflict(crate::stop::REFUSED.into()));
    }
    let cfg = app.config()?;
    let _looking = app.taken.one_at_a_time().await;
    let works = app.taken.take_next(&keys).map_err(not_listed)?;
    let now = Local::now();
    let items = app.todos.for_ai();
    let mut asking = app
        .taken
        .marks()
        .values()
        .any(|m| matches!(m, Mark::Asked { .. }));
    let (mut started, mut ids, mut left) = (Vec::new(), Vec::new(), Vec::new());
    for work in &works {
        let unplaced = work.project.is_empty();
        let taken = match free(&app, &cfg, &items, work) {
            Err(why) => Err(why),
            Ok(()) if unplaced && asking => Err(format!(
                "{} has no project yet, and the AI asks where to put one item at a time. Start it after you answer the one it asks about now",
                work.id
            )),
            Ok(()) => take(&app, &cfg, work, now).await,
        };
        match taken {
            Ok(_) => {
                asking |= unplaced;
                started.push(work.key.clone());
                ids.push(work.id.clone());
            }
            Err(why) => left.push(json!({ "key": work.key, "id": work.id, "why": why })),
        }
    }
    if !ids.is_empty() {
        app.journal.record(journal::ai::next_started(&ids));
    }
    app.state.touch();
    Ok(Json(json!({ "started": started, "left": left })).into_response())
}

#[derive(Deserialize)]
struct Skipped {
    key: String,
}

async fn skip_next(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Skipped>,
) -> Result<Response, ApiError> {
    let work = app.taken.skip(&req.key, Local::now()).map_err(not_listed)?;
    app.journal.record(journal::ai::next_skipped(&work.id));
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}
