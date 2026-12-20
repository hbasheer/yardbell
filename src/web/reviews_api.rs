use super::{detached, find_machine, start_session, ApiError, AppState, NewSession};
use crate::config::{Config, Machine};
use crate::dispatch::{own_review_prompt, review_prompt, ReviewedPull};
use crate::journal::tickets::TRUNKS;
use crate::journal::{Entry, Who};
use crate::moment::Hold;
use crate::phone::Push;
use crate::pulls::{Pull, Target};
use crate::reviews::{Review, Sent, Stage};
use crate::snapshot::{Activity, Session, Snapshot};
use axum::extract::{Path as UrlPath, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

const TICK: Duration = Duration::from_secs(10);
// A session that was just asked or started can look idle until its machine is checked again.
const SETTLE: chrono::Duration = chrono::Duration::seconds(90);
// How long an agent that does not tell when its turn ends may be quiet without a report.
const SILENT: chrono::Duration = chrono::Duration::minutes(10);
const SCREEN_LINES: u32 = 400;
const NO_TICKET: &str = "-";

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/reviews", get(list).post(ask))
        .route("/api/reviews/{id}/fix", post(fix))
        .route("/api/reviews/{id}/cancel", post(cancel))
}

pub fn start(app: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app, Local::now()).await;
        }
    })
}

pub(super) async fn round(app: &Arc<AppState>, now: DateTime<Local>) {
    let _one_at_a_time = app.reviews.round.lock().await;
    let Ok(cfg) = app.config() else {
        return;
    };
    for r in app.reviews.all().into_iter().filter(Review::open) {
        let Some(m) = cfg.machine(&r.machine) else {
            continue;
        };
        let case = Case {
            app,
            cfg: &cfg,
            m,
            r: &r,
            now,
        };
        let up = app.state.status(&m.name).is_some_and(|s| s.up);
        let Some(snap) = app.state.snapshot(&m.name).filter(|_| up) else {
            case.note(&format!("{} is not connected", m.name));
            continue;
        };
        match r.stage {
            Stage::Offered => case.still_offered(&snap),
            Stage::Reading => case.hear(&snap).await,
            _ if app.stop.is_on() => {}
            _ => case.begin(&snap).await,
        }
    }
}

fn since(stamp: &str, now: DateTime<Local>) -> chrono::Duration {
    DateTime::parse_from_rfc3339(stamp).map_or(chrono::Duration::MAX, |at| {
        now.signed_duration_since(at.with_timezone(&Local))
    })
}

fn branch_of(snap: &Snapshot, path: &str) -> Option<String> {
    let (label, _) = snap.folder_paths.iter().find(|(_, p)| **p == path)?;
    snap.folders.get(label).cloned()
}

fn works_there(snap: &Snapshot, s: &Session, path: &str, branch: &str) -> bool {
    s.branch == branch && snap.folder_paths.get(&s.folder).is_some_and(|p| p == path)
}

// A session that only reads, or that a pipeline drives, is not one to ask.
fn takes_reviews(app: &AppState, machine: &str, name: &str) -> bool {
    !app.reviews.is_reviewer(machine, name)
        && !app.dispatch.is_reviewer(machine, name)
        && !app.pipelines.has_session(machine, name)
}

// The session named, or else one that works on the branch, an idle one first.
fn worker(app: &AppState, snap: &Snapshot, r: &Review) -> Option<Session> {
    let mut there: Vec<&Session> = snap
        .sessions
        .iter()
        .filter(|s| works_there(snap, s, &r.path, &r.branch))
        .filter(|s| {
            let name = s.tmux.as_deref();
            name.is_some_and(|name| takes_reviews(app, &r.machine, name))
        })
        .collect();
    there.sort_by_key(|s| {
        (
            s.tmux.as_deref() != Some(r.name.as_str()),
            s.activity != Activity::Idle,
        )
    });
    there.first().map(|s| (*s).clone())
}

fn about(r: &Review) -> String {
    match &r.pull {
        Some(p) => format!("branch {} ({})", r.branch, p.words()),
        None => format!("branch {}", r.branch),
    }
}

fn entry_of(r: &Review, entry: Entry) -> Entry {
    let entry = entry
        .session(&r.machine, &r.name)
        .branch(&r.branch)
        .ticket(match r.ticket.as_str() {
            NO_TICKET => "",
            ticket => ticket,
        })
        .commit(r.pin.as_ref().map_or("", |p| p.head.as_str()));
    match &r.pull {
        Some(p) => entry.pull_at(&p.url),
        None => entry,
    }
}

struct Case<'a> {
    app: &'a Arc<AppState>,
    cfg: &'a Config,
    m: &'a Machine,
    r: &'a Review,
    now: DateTime<Local>,
}

impl Case<'_> {
    // A review that was cancelled in the meantime stays as it is.
    fn edit(&self, change: impl FnOnce(&mut Review)) -> Option<Review> {
        let edited = self.app.reviews.edit(&self.r.id, |r| {
            if r.open() {
                change(r);
            }
        });
        match edited {
            Ok(r) => r.filter(|r| r != self.r),
            Err(e) => {
                tracing::warn!("a review was not saved: {e}");
                None
            }
        }
    }

    fn note(&self, text: &str) {
        if self.edit(|r| r.note = text.to_string()).is_some() {
            self.app.state.touch();
        }
    }

    fn held(&self, hold: &Hold) {
        self.note(&hold.why().unwrap_or_default());
    }

    fn fail(&self, why: &str) {
        let failed = self.edit(|r| {
            r.stage = Stage::Failed;
            r.done = self.now.to_rfc3339();
            r.note = why.to_string();
        });
        if let Some(r) = failed {
            let text = format!("No review of {} came: {why}", about(&r));
            let entry = Entry::by(Who::Yardbell, "review.failed", text.clone());
            self.app.journal.record(entry_of(&r, entry));
            ring(self.app, &r, text);
            self.app.state.touch();
        }
    }

    // Nothing is left to review once the request is merged or closed, or the folder moved on.
    fn still_offered(&self, snap: &Snapshot) {
        let folder = snap.folder_paths.iter().find(|(_, p)| **p == self.r.path);
        let pull = folder
            .and_then(|(folder, _)| self.app.state.pull_of(&self.m.name, folder, &self.r.branch));
        let over = pull.is_some_and(|p| p.state != "open");
        if !over && branch_of(snap, &self.r.path).as_deref() == Some(self.r.branch.as_str()) {
            return;
        }
        if let Err(e) = self.app.reviews.remove(&self.r.id) {
            tracing::warn!("an offered review was not removed: {e}");
        }
        self.app.state.touch();
    }

    async fn begin(&self, snap: &Snapshot) {
        let busy = |s: &Session| {
            s.activity != Activity::Idle && works_there(snap, s, &self.r.path, &self.r.branch)
        };
        match worker(self.app, snap, self.r) {
            Some(s) if !self.r.separate => return self.ask_session(snap, &s).await,
            Some(_) if snap.sessions.iter().any(busy) => {
                return self.note("the session is still working");
            }
            _ => {}
        }
        match branch_of(snap, &self.r.path) {
            Some(branch) if branch == self.r.branch => self.start_reader().await,
            Some(branch) => self.fail(&format!("its folder is on {branch} now")),
            None => self.fail("its folder is gone"),
        }
    }

    async fn ask_session(&self, snap: &Snapshot, s: &Session) {
        let name = s.tmux.clone().unwrap_or_default();
        let others = snap.sessions.iter().any(|o| {
            o.tmux != s.tmux
                && o.activity == Activity::Active
                && works_there(snap, o, &self.r.path, &self.r.branch)
        });
        match s.activity {
            Activity::Blocked => return self.held(&Hold::Asks),
            _ if s.stopped.is_some() => return self.held(&Hold::Stopped),
            Activity::Active => return self.note("the session is still working"),
            _ if others => return self.note("another session works on this branch"),
            _ => {}
        }
        let id = format!("{}:{name}", self.m.name);
        if !self.app.automatic.rested(&id, self.now) {
            return;
        }
        let Some(look) = self.app.sessions.look(self.m, &name, s.pid).await else {
            return;
        };
        if let Err(hold) = look.takes_what_was_asked(&s.agent) {
            return self.held(&hold);
        }
        let pin = crate::dispatch::read_pin(&self.app.folders, self.m, &self.r.path).await;
        let before = crate::dispatch::parse_review(&look.last_words()).map(|r| r.to_json());
        let claimed = self.edit(|r| {
            r.stage = Stage::Reading;
            r.name = name.clone();
            r.started = self.now.to_rfc3339();
            r.note.clear();
            r.pin = Some(pin);
            r.before = before;
        });
        if claimed.is_none() || self.app.automatic.typing(&id, self.now).is_err() {
            return self.wait_again();
        }
        let words = own_review_prompt(&self.r.branch, self.r.pull.as_ref());
        let sent = self
            .app
            .sessions
            .send_as_seen(self.m, &name, &words, &look, true)
            .await;
        match sent {
            Ok(true) => self.app.recheck(&self.m.name),
            Ok(false) => return self.wait_again(),
            // It may have arrived all the same, so it is not typed again.
            Err(e) => self.fail(&format!("Yardbell could not ask {name}: {e}")),
        }
        self.app.state.touch();
    }

    fn wait_again(&self) {
        self.edit(|r| r.stage = Stage::Waiting);
    }

    async fn start_reader(&self) {
        let pin = crate::dispatch::read_pin(&self.app.folders, self.m, &self.r.path).await;
        let claimed = self.edit(|r| {
            r.stage = Stage::Reading;
            r.fresh = true;
            r.name.clear();
            r.started = self.now.to_rfc3339();
            r.note.clear();
            r.pin = Some(pin);
        });
        if claimed.is_none() {
            return;
        }
        let agent = self.cfg.dispatch.agent.clone();
        let words = review_prompt(&self.r.branch, self.r.pull.as_ref(), "", None);
        let req = serde_json::from_value::<NewSession>(json!({
            "machine": self.m.name,
            "path": self.r.path,
            "prompt": crate::mcp::read_only_prompt(self.cfg, &agent, words),
            "read_only": true,
            "agent": agent,
        }));
        let started = match req {
            Ok(req) => start_session(self.app, req).await.map_err(|e| e.1),
            Err(e) => Err(e.to_string()),
        };
        match started {
            Ok(v) => {
                let name = v["name"].as_str().unwrap_or_default().to_string();
                self.edit(|r| r.name = name);
                self.app.recheck(&self.m.name);
            }
            Err(why) => self.fail(&format!("no session could start for it: {why}")),
        }
        self.app.state.touch();
    }

    async fn hear(&self, snap: &Snapshot) {
        let waited = since(&self.r.started, self.now);
        let name = self.r.name.as_str();
        let there = snap
            .sessions
            .iter()
            .find(|s| !name.is_empty() && s.tmux.as_deref() == Some(name));
        let Some(s) = there else {
            if waited > SETTLE {
                self.fail("the session ended before its report");
            }
            return;
        };
        if s.stopped.is_some() {
            return self.held(&Hold::Stopped);
        }
        match s.activity {
            Activity::Idle => self.read_report(name, waited).await,
            _ => {
                let asks = s.activity == Activity::Blocked;
                let note = asks.then(|| Hold::Asks.why()).flatten().unwrap_or_default();
                let changed = self.edit(|r| {
                    r.began = true;
                    r.note = note;
                });
                if changed.is_some() {
                    self.app.state.touch();
                }
            }
        }
    }

    async fn read_report(&self, name: &str, waited: chrono::Duration) {
        let Ok(turn) = self.app.sessions.last_turn(self.m, name).await else {
            return;
        };
        let said = match &turn {
            Some(turn) => turn.text.clone(),
            None => {
                let screen = self.app.sessions.read(self.m, name, SCREEN_LINES).await;
                screen.unwrap_or_default()
            }
        };
        let report = crate::dispatch::parse_review(&said)
            .map(|r| r.to_json())
            .filter(|report| self.r.began || self.r.before.as_ref() != Some(report));
        if let Some(report) = report {
            return self.finish(report).await;
        }
        let over = match &turn {
            Some(turn) if turn.paused() => return,
            Some(_) => waited > SETTLE,
            None => waited > SILENT,
        };
        if over {
            self.fail("the session ended its turn without a report");
        }
    }

    async fn finish(&self, report: Value) {
        let now = crate::dispatch::read_pin(&self.app.folders, self.m, &self.r.path).await;
        let read = self.r.pin.clone().unwrap_or_default();
        let done = self.edit(|r| {
            r.stage = Stage::Done;
            r.done = self.now.to_rfc3339();
            r.note.clear();
            r.before = None;
            r.standing = crate::dispatch::pin_standing(&read, &now).to_string();
            r.report = Some(report);
        });
        if let Some(r) = done {
            let report = r.report.as_ref().unwrap_or(&Value::Null);
            let told = json!({
                "of": { "name": r.name, "branch": r.branch, "pull": r.pull },
                "verdict": report["verdict"],
                "findings": report["findings"],
            });
            let text = crate::dispatch::review_told(&told);
            let entry = Entry::by(Who::Yardbell, "review.finished", text)
                .outside(report["summary"].as_str().unwrap_or_default());
            self.app.journal.record(entry_of(&r, entry));
            if to_fix(&r) {
                let counted = crate::dispatch::review_counted(r.findings());
                let found = match counted.is_empty() {
                    true => "asks for changes".to_string(),
                    false => format!("found {counted}"),
                };
                ring(self.app, &r, format!("The review of {} {found}", about(&r)));
            }
            self.app.state.touch();
        }
    }
}

fn shown(r: &Review) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.remove("before");
        o.remove("began");
    }
    v
}

#[derive(Debug, Serialize)]
struct Worker {
    name: String,
    agent: String,
    activity: Activity,
}

// One branch in one folder, with the sessions that work on it and its reviews, newest first.
#[derive(Debug, Serialize)]
struct Row {
    machine: String,
    path: String,
    folder: String,
    branch: String,
    ticket: String,
    // Its folder is still on the branch, so it can be reviewed.
    there: bool,
    pull: Option<crate::pulls::PullView>,
    sessions: Vec<Worker>,
    reviews: Vec<Value>,
}

type Key = (String, String, String);

fn rows(app: &AppState, cfg: &Config) -> Vec<Row> {
    let view = app.state.view(cfg, app.ports.as_ref(), "localhost");
    let pattern = cfg.ticket_regex();
    let reviews = app.reviews.all();
    let mut rows: BTreeMap<Key, Row> = BTreeMap::new();
    for m in &cfg.machines {
        let Some(snap) = app.state.snapshot(&m.name) else {
            continue;
        };
        for (folder, path) in &snap.folder_paths {
            let Some(branch) = snap.folders.get(folder).filter(|b| !b.is_empty()) else {
                continue;
            };
            let sessions: Vec<Worker> = view
                .sessions
                .iter()
                .filter(|s| s.machine == m.name && s.path == *path && s.branch == *branch)
                .filter_map(|s| {
                    Some(Worker {
                        name: s.tmux.clone()?,
                        agent: s.agent.clone(),
                        activity: s.activity,
                    })
                })
                .filter(|w| takes_reviews(app, &m.name, &w.name))
                .collect();
            let pull = app.state.pull_of(&m.name, folder, branch);
            let ticket = crate::snapshot::ticket(branch, pattern.as_ref());
            let reviewed = reviews.iter().any(|r| r.is_of(&m.name, path, branch));
            let worked_on = !sessions.is_empty() && !TRUNKS.contains(&branch.as_str());
            if !worked_on && pull.is_none() && ticket == NO_TICKET && !reviewed {
                continue;
            }
            rows.insert(
                (m.name.clone(), path.clone(), branch.clone()),
                Row {
                    machine: m.name.clone(),
                    path: path.clone(),
                    folder: folder.clone(),
                    branch: branch.clone(),
                    ticket,
                    there: true,
                    pull,
                    sessions,
                    reviews: Vec::new(),
                },
            );
        }
    }
    for r in reviews.iter().rev() {
        let key = (r.machine.clone(), r.path.clone(), r.branch.clone());
        let row = rows.entry(key).or_insert_with(|| Row {
            machine: r.machine.clone(),
            path: r.path.clone(),
            folder: String::new(),
            branch: r.branch.clone(),
            ticket: r.ticket.clone(),
            there: false,
            pull: None,
            sessions: Vec::new(),
            reviews: Vec::new(),
        });
        row.reviews.push(shown(r));
    }
    rows.into_values().collect()
}

// Branches whose newest review wants a decision. The Reviews pages put the same ones first.
pub(super) fn waiting_for_person(app: &AppState) -> usize {
    let mut seen = HashSet::new();
    let all = app.reviews.all();
    all.iter()
        .rev()
        .filter(|r| seen.insert((&r.machine, &r.path, &r.branch)))
        .filter(|r| wants_a_decision(app, r))
        .count()
}

fn wants_a_decision(app: &AppState, r: &Review) -> bool {
    let decided = match r.stage {
        Stage::Offered | Stage::Failed => false,
        Stage::Waiting | Stage::Reading => true,
        Stage::Done => {
            let verdict = r.report.as_ref().and_then(|r| r["verdict"].as_str());
            r.sent.is_some() || verdict == Some("ready")
        }
    };
    let Some(snap) = app.state.snapshot(&r.machine).filter(|_| !decided) else {
        return false;
    };
    let Some((folder, _)) = snap.folder_paths.iter().find(|(_, p)| **p == r.path) else {
        return false;
    };
    if snap.folders.get(folder) != Some(&r.branch) {
        return false;
    }
    let Some(pull) = app.state.pull_of(&r.machine, folder, &r.branch) else {
        return snap.sessions.iter().any(|s| {
            let named = |name: &String| takes_reviews(app, &r.machine, name);
            works_there(&snap, s, &r.path, &r.branch) && s.tmux.as_ref().is_some_and(named)
        });
    };
    let pushed = r.pull.as_ref().map(|p| p.head.as_str());
    let pinned = r.pin.as_ref().map(|p| p.head.as_str());
    let read = pushed.filter(|h| !h.is_empty()).or(pinned);
    let older =
        read.is_some_and(|read| !read.is_empty() && !pull.head.is_empty() && read != pull.head);
    r.stage != Stage::Done || !older
}

async fn list(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    Ok(Json(json!({ "rows": rows(&app, &cfg), "stopped": app.stop.is_on() })).into_response())
}

fn not_while_stopped(app: &AppState) -> Result<(), ApiError> {
    match app.stop.is_on() {
        true => Err(ApiError(
            StatusCode::CONFLICT,
            "everything is stopped. Resume first".into(),
        )),
        false => Ok(()),
    }
}

#[derive(Deserialize)]
struct Asked {
    machine: String,
    // A session, or the folder of a branch that has none.
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: String,
}

// A review that Yardbell asks for because of new commits, or only offers.
pub(super) fn by_itself(
    app: &Arc<AppState>,
    cfg: &Config,
    t: &Target,
    session: &str,
    pull: &Pull,
    how: ByItself,
) -> Result<(), String> {
    let review = Review {
        machine: t.machine.clone(),
        name: session.to_string(),
        path: t.path.clone(),
        branch: t.branch.clone(),
        ticket: crate::snapshot::ticket(&t.branch, cfg.ticket_regex().as_ref()),
        pull: Some(ReviewedPull {
            forge: pull.forge.clone(),
            number: pull.number,
            url: pull.url.clone(),
            base: pull.base.clone(),
            head: pull.head.clone(),
        }),
        stage: match how.offered {
            true => Stage::Offered,
            false => Stage::Waiting,
        },
        separate: how.separate,
        by_itself: true,
        ..Review::default()
    };
    let offered_before = app
        .reviews
        .all()
        .iter()
        .any(|r| r.stage == Stage::Offered && r.is_of(&t.machine, &t.path, &t.branch));
    let stored = app.reviews.ask(review, Local::now())?;
    if !how.offered {
        let text = format!(
            "Asked for a review of the new commits on {}",
            about(&stored)
        );
        let entry = Entry::by(Who::Yardbell, "review.started", text);
        app.journal.record(entry_of(&stored, entry));
        let soon = app.clone();
        tokio::spawn(async move { round(&soon, Local::now()).await });
    } else if !offered_before {
        let text = format!("A review of {} waits for you", about(&stored));
        ring(app, &stored, text);
    }
    app.state.touch();
    Ok(())
}

fn to_fix(r: &Review) -> bool {
    let verdict = r.report.as_ref().and_then(|r| r["verdict"].as_str());
    verdict != Some("ready") || r.findings().iter().any(|f| f["severity"] != "low")
}

// Only for a review that nobody asked for. Whoever asked looks for the answer.
fn ring(app: &AppState, r: &Review, message: String) {
    let Ok(cfg) = app.config() else { return };
    if !r.by_itself || !cfg.phone_notifications.dispatch {
        return;
    }
    app.phone.inbox.add(&[Push {
        title: "Reviews".into(),
        message,
        tags: vec![],
        priority: 3,
        click: crate::phone::base_url(&cfg).map(|base| format!("{base}/ui/reviews?r={}", r.id)),
    }]);
}

pub(super) struct ByItself {
    pub offered: bool,
    pub separate: bool,
}

async fn ask(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Asked>,
) -> Result<Response, ApiError> {
    not_while_stopped(&app)?;
    let cfg = app.config()?;
    let m = find_machine(&cfg, &req.machine)?;
    let snap = app.state.snapshot(&m.name).unwrap_or_default();
    let missing = |what: String| ApiError(StatusCode::NOT_FOUND, what);
    let path = match req.name.as_str() {
        "" => req.path.clone(),
        name => snap
            .sessions
            .iter()
            .find(|s| s.tmux.as_deref() == Some(name))
            .and_then(|s| snap.folder_paths.get(&s.folder).cloned())
            .ok_or_else(|| missing(format!("no session named {name} on {}", m.name)))?,
    };
    let branch = branch_of(&snap, &path)
        .filter(|b| !b.is_empty())
        .ok_or_else(|| missing(format!("{} has no branch in {path}", m.name)))?;
    let folder = snap.folder_paths.iter().find(|(_, p)| **p == path);
    let pull = folder
        .and_then(|(folder, _)| app.state.pull_of(&m.name, folder, &branch))
        .filter(|p| p.state == "open")
        .map(|p| ReviewedPull {
            forge: p.forge,
            number: p.number,
            url: p.url,
            base: p.base,
            head: p.head,
        });
    let review = Review {
        machine: m.name.clone(),
        name: req.name,
        path,
        ticket: crate::snapshot::ticket(&branch, cfg.ticket_regex().as_ref()),
        branch,
        pull,
        ..Review::default()
    };
    let now = Local::now();
    let stored = app.reviews.ask(review, now).map_err(ApiError::internal)?;
    if stored.asked == now.to_rfc3339() {
        let text = format!("Asked for a review of {}", about(&stored));
        let entry = Entry::acted("review.started", text);
        app.journal.record(entry_of(&stored, entry));
    }
    app.state.touch();
    let soon = app.clone();
    tokio::spawn(async move { round(&soon, Local::now()).await });
    Ok(Json(shown(&stored)).into_response())
}

async fn cancel(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, ApiError> {
    let review = found(&app, &id)?;
    match review.stage {
        Stage::Offered | Stage::Waiting => app.reviews.remove(&id),
        Stage::Reading => app
            .reviews
            .edit(&id, |r| {
                if r.open() {
                    r.stage = Stage::Failed;
                    r.done = Local::now().to_rfc3339();
                    r.note = "you stopped waiting for it".into();
                }
            })
            .map(|_| ()),
        _ => {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "this review is over already".into(),
            ))
        }
    }
    .map_err(ApiError::internal)?;
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}

fn found(app: &AppState, id: &str) -> Result<Review, ApiError> {
    app.reviews
        .get(id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such review".into()))
}

#[derive(Deserialize)]
struct Fix {
    findings: Vec<usize>,
}

async fn fix(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(req): Json<Fix>,
) -> Result<Response, ApiError> {
    not_while_stopped(&app)?;
    let review = found(&app, &id)?;
    let mut picked = req.findings;
    picked.sort_unstable();
    picked.dedup();
    let all = review.findings();
    if picked.is_empty() || picked.iter().any(|i| *i >= all.len()) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "pick the findings to fix".into(),
        ));
    }
    let chosen: Vec<Value> = picked.iter().map(|i| all[*i].clone()).collect();
    let words = crate::dispatch::fix_request("A review of this branch", &chosen);
    let cfg = app.config()?;
    let m = find_machine(&cfg, &review.machine)?;
    let snap = app.state.snapshot(&m.name).unwrap_or_default();
    let session = worker(&app, &snap, &review);
    if session.is_none() && branch_of(&snap, &review.path).as_ref() != Some(&review.branch) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("no folder of {} is on {} now", m.name, review.branch),
        ));
    }
    if session
        .as_ref()
        .is_some_and(|s| s.activity == Activity::Blocked)
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "the session asks you something. Answer it first".into(),
        ));
    }
    let claim = Sent {
        at: Local::now().to_rfc3339(),
        to: String::new(),
        findings: picked,
    };
    let mut taken = false;
    app.reviews
        .edit(&id, |r| {
            taken = r.sent.is_some();
            r.sent.get_or_insert(claim);
        })
        .map_err(ApiError::internal)?;
    if taken {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "these findings were sent already".into(),
        ));
    }
    let sent = detached(async move {
        let to = match session.and_then(|s| s.tmux) {
            Some(name) => {
                let sent = app.sessions.send(&m, &name, &words).await;
                sent.map(|_| name)
                    .map_err(|e| ApiError::gateway(format!("could not send the findings: {e}")))
            }
            None => {
                let new = json!({ "machine": m.name, "path": review.path, "prompt": words });
                let req =
                    serde_json::from_value(new).map_err(|e| ApiError::internal(e.to_string()))?;
                let started = start_session(&app, req).await;
                started.map(|v| v["name"].as_str().unwrap_or_default().to_string())
            }
        };
        let saved = app.reviews.edit(&id, |r| match &to {
            Ok(to) => {
                if let Some(sent) = &mut r.sent {
                    sent.to = to.clone();
                }
            }
            Err(_) => r.sent = None,
        });
        app.recheck(&m.name);
        app.state.touch();
        let to = to?;
        let r = saved.map_err(ApiError::internal)?.unwrap_or(review);
        let count = r.sent.as_ref().map_or(0, |s| s.findings.len());
        let findings = match count {
            1 => "1 finding".to_string(),
            n => format!("{n} findings"),
        };
        let text = format!("Sent {findings} of a review to {to}");
        let entry = entry_of(&r, Entry::acted("message.sent", text)).session(&m.name, &to);
        app.journal.record(entry);
        Ok(shown(&r))
    })
    .await?;
    Ok(Json(sent).into_response())
}
