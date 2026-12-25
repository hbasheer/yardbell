use super::{
    deploy_steps_api, detached, find_machine, followups_api, pipeline_api, ApiError, AppState,
};
use crate::ai::place::{of_work, Place, Seen};
use crate::config::{Config, Machine};
use crate::detect;
use crate::moment::Look;
use crate::now::{self, kept::Sorted, Card, Facts, Kind, Stuck};
use crate::pipeline::{self, record::Run};
use crate::snapshot::{Activity, Session};
use crate::state::{SessionView, StateView};
use axum::extract::{Query, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

const ROUND: Duration = Duration::from_secs(30);
// A screen can move between the look and the keys without the question being another one.
const TRIES: usize = 3;
const CHANGED: &str = "The question changed. Nothing was typed.";
const ASKS_NOTHING: &str = "It does not ask anything any more. Nothing was typed.";

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/now", get(list))
        .route("/api/now/answer", post(answer))
        .route("/api/now/hide", post(hide))
        .route("/api/now/show", post(show))
}

fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}

fn conflict(message: &str) -> ApiError {
    ApiError(StatusCode::CONFLICT, message.into())
}

fn named<'a>(view: &'a StateView, machine: &str, name: &str) -> Option<&'a SessionView> {
    let mut sessions = view.sessions.iter();
    sessions.find(|s| s.machine == machine && s.tmux.as_deref() == Some(name))
}

struct Waiting {
    steps: Vec<(String, Value)>,
    runs: Vec<Run>,
    proposals: Vec<Value>,
}

impl Waiting {
    fn read(app: &AppState) -> Waiting {
        Waiting {
            steps: app.dispatch.pending_steps(),
            runs: app.pipelines.runs(),
            proposals: app.proposals.list(),
        }
    }

    fn sort(&self, app: &AppState, cfg: &Config, view: &StateView, draws_asks: bool) -> Sorted {
        let now = Local::now();
        let pulls = &cfg.pull_requests;
        let works = pulls.enabled && !app.stop.is_on();
        let repairs = |machine: &str, name: &str| {
            let session = named(view, machine, name);
            works
                && pulls.cards
                && pulls.auto_repair
                && session.is_some_and(|s| detect::knows_input(&s.agent))
        };
        let blocked = |s: &&SessionView| s.activity == Activity::Blocked;
        let screen = |s: &SessionView| Some((s.id.clone(), app.state.screen(&s.machine, &s.id)?));
        let reads = |s: &&SessionView| {
            let name = s.tmux.as_deref();
            name.is_some_and(|name| {
                app.dispatch.is_reviewer(&s.machine, name)
                    || app.reviews.is_reviewer(&s.machine, name)
            })
        };
        let owned = |s: &SessionView| {
            let url = &s.pull.as_ref()?.url;
            pipeline::owns_pull(&self.runs, url, &s.machine, &s.path).then(|| url.clone())
        };
        let sessions = || view.sessions.iter();
        let facts = Facts {
            view,
            screens: &sessions().filter(blocked).filter_map(screen).collect(),
            steps: &self.steps,
            runs: &self.runs,
            proposals: &self.proposals,
            follow_ups: &app.dispatch.follow_ups().all(),
            marks: &[
                app.dispatch
                    .review_marks_open(&|machine, name| named(view, machine, name).is_some()),
                app.reviews.marks_open(),
            ]
            .concat(),
            pull_cards: &app.dispatch.pull_cards(&repairs),
            stuck: &stuck(app, now),
            reviewers: &sessions()
                .filter(reads)
                .map(|s| s.id.clone())
                .collect::<Vec<_>>(),
            owned: &sessions().filter_map(owned).collect::<Vec<_>>(),
            merges_alone: works && pulls.auto_merge_low,
            held: &sessions()
                .filter_map(|s| s.pull.as_ref())
                .filter(|p| crate::web::auto_merge::held_by_steps(app, p))
                .map(|p| p.url.clone())
                .collect::<Vec<_>>(),
            ended: &ended(app, cfg, now),
            asked_by_ai: &if draws_asks {
                self.still_the_ais(app, cfg, view)
            } else {
                Vec::new()
            },
            deploy_steps: &app.deploy_steps.due(),
            day: &now::day_of(now),
        };
        app.now.sort(now::cards(&facts), &now::over(view), now)
    }

    // An ask stays open after the person takes the work or its place turns Human, and then the
    // work's own cards are the person's to answer.
    fn still_the_ais(&self, app: &AppState, cfg: &Config, view: &StateView) -> Vec<String> {
        let seen = Seen {
            cfg,
            hands: &app.hands,
            fenced: &app.fenced,
            sessions: &view.sessions,
            runs: &self.runs,
        };
        let mut asked = app.dispatch.asked_by_ai();
        asked.retain(|key| of_work(&seen, key) == Place::Ai);
        asked
    }
}

fn ended(app: &AppState, cfg: &Config, now: DateTime<Local>) -> now::ended::Ended {
    let defs = app.pipelines.library().list();
    let chosen = defs
        .into_iter()
        .filter_map(|d| Some((d.id, d.ended_on_now?)));
    let pulls = app
        .state
        .pulls()
        .into_iter()
        .map(|(_, p)| (p.url.clone(), p));
    now::ended::Ended {
        now,
        default: cfg.pipelines.ended_on_now,
        chosen: chosen.collect(),
        pulls: pulls.collect(),
        fates: app.state.pull_fates(),
    }
}

fn stuck(app: &AppState, now: DateTime<Local>) -> Vec<Stuck> {
    let all = app.automatic.stuck_now().into_iter();
    all.map(|(session, card)| Stuck {
        text: unmoved(app, &card, now),
        session,
        card,
    })
    .collect()
}

// The card counts the minutes until it was made, and nothing has moved since.
fn unmoved(app: &AppState, key: &str, now: DateTime<Local>) -> String {
    let card = app.dispatch.pull_card(key).map(|(_, _, card)| card);
    let card = card.unwrap_or_default();
    let Some(minutes) = card["minutes"].as_i64() else {
        return "Nothing has moved for a while".into();
    };
    let at = DateTime::parse_from_rfc3339(card["at"].as_str().unwrap_or_default());
    let since = at.map_or(0, |at| now.signed_duration_since(at).num_minutes());
    format!("Nothing has moved for {} minutes", minutes + since.max(0))
}

fn sorted(app: &AppState) -> Result<Sorted, ApiError> {
    let cfg = app.config()?;
    let mut view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
    deploy_steps_api::with_steps(app, &mut view);
    Ok(Waiting::read(app).sort(app, &cfg, &view, true))
}

// Whether a card on Now would carry the AI's summary of this conversation's work.
pub(crate) fn shows_summary_of(app: &AppState, conversation: &str) -> Result<bool, ApiError> {
    let Sorted { shown, .. } = sorted(app)?;
    let runs = app.pipelines.runs();
    let its = |key: &String| app.dispatch.ai_conversation_of(key).as_deref() == Some(conversation);
    Ok(shown
        .iter()
        .any(|card| crate::ai::ready::keys_of(card, &runs).iter().any(its)))
}

// An app from before deploy steps cannot draw their card, so it is told of it only when it says it
// knows it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Knows {
    knows: String,
}

impl Knows {
    pub(super) fn deploy(&self) -> bool {
        self.knows.split(',').any(|k| k.trim() == "deploy")
    }

    fn keep(&self, cards: &mut Vec<Card>) {
        if !self.deploy() {
            cards.retain(|c| c.kind != Kind::Deploy);
        }
    }
}

pub(super) fn count(
    app: &AppState,
    cfg: &Config,
    view: &StateView,
    knows: &Knows,
) -> (usize, usize) {
    let mut shown = Waiting::read(app).sort(app, cfg, view, true).shown;
    knows.keep(&mut shown);
    let ended = shown.iter().filter(|c| c.kind == Kind::Ended).count();
    let asks = app.dispatch.open_asks().len();
    (shown.len() - ended + asks, ended)
}

#[derive(Serialize)]
struct Listed {
    cards: Vec<Card>,
    // The AI's asks never go through Not now, and an old phone app never meets their kind.
    asks: Vec<Card>,
    ask: HashMap<String, Value>,
    summaries: HashMap<String, Value>,
    // Apart from cards, so a phone app from before them never meets a kind it cannot draw.
    ended: Vec<Card>,
    // Beside the cards for the same reason: what the AI may take next is not a card.
    next: Vec<crate::ai::takes::Next>,
    next_problem: Option<String>,
    hidden: Vec<Card>,
    steps: HashMap<String, Value>,
    runs: HashMap<String, Value>,
    proposals: HashMap<String, Value>,
    followups: HashMap<String, followups_api::Group>,
    deploy_steps: HashMap<String, deploy_steps_api::ListView>,
}

// A phone app from before the AI's asks never draws them, so it keeps the cards they stand for.
#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    asks: bool,
}

async fn list(
    AxState(app): AxState<Arc<AppState>>,
    Query(query): Query<ListQuery>,
    Query(knows): Query<Knows>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let mut view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
    deploy_steps_api::with_steps(&app, &mut view);
    let waiting = Waiting::read(&app);
    let Sorted {
        mut shown,
        mut hidden,
    } = waiting.sort(&app, &cfg, &view, query.asks);
    knows.keep(&mut shown);
    knows.keep(&mut hidden);
    let deploy_steps = deploy_steps_api::on_cards(&app, shown.iter_mut().chain(hidden.iter_mut()));
    let (ended, mut shown): (Vec<Card>, Vec<Card>) =
        shown.into_iter().partition(|c| c.kind == Kind::Ended);
    let about = |kinds: &[Kind]| -> HashSet<String> {
        let of = shown.iter().filter(|c| kinds.contains(&c.kind));
        of.map(|c| c.about.clone()).collect()
    };
    let asking = about(&[Kind::Run, Kind::Approval]);
    let proposed = about(&[Kind::Proposal]);
    let mut runs = waiting.runs;
    runs.retain(|r| asking.contains(&r.id));
    let ids: Vec<String> = runs.iter().map(|r| r.id.clone()).collect();
    let id_of = |p: &Value| p["id"].as_str().unwrap_or_default().to_string();
    let mut followups = HashMap::new();
    for group in followups_api::pressing(&app, &view) {
        let key = now::source_key(&group.from);
        let is_it = |c: &&mut Card| c.kind == Kind::Followup && c.about == key;
        if let Some(card) = shown.iter_mut().find(is_it) {
            card.text = group.words();
            followups.insert(card.id.clone(), group);
        }
    }
    for card in shown.iter_mut().filter(|c| c.kind == Kind::Step) {
        let of =
            |(c, step): &&(String, Value)| *c == card.conversation && id_of(step) == card.about;
        if let Some((_, step)) = waiting.steps.iter().find(of) {
            now::asks::by_the_ai(card, step);
        }
    }
    let open = app.dispatch.open_asks();
    let asks: Vec<Card> = open
        .iter()
        .map(|(c, ask)| now::asks::of_ask(c, ask))
        .collect();
    let ask = asks
        .iter()
        .zip(&open)
        .map(|(card, (_, event))| (card.id.clone(), now::asks::detail(event, &cfg)))
        .collect();
    let all_runs = app.pipelines.runs();
    let mut summaries = crate::ai::ready::summaries(&app.dispatch, &shown, &all_runs);
    summaries.extend(crate::ai::ready::summaries(
        &app.dispatch,
        &ended,
        &all_runs,
    ));
    let seen = Seen {
        cfg: &cfg,
        hands: &app.hands,
        fenced: &app.fenced,
        sessions: &view.sessions,
        runs: &all_runs,
    };
    // Send back and Take over can only fail once the work is no longer the AI's.
    summaries.retain(|_, summary| {
        let work = summary["conversation"]
            .as_str()
            .and_then(|c| app.dispatch.ai_work(c));
        work.is_some_and(|w| matches!(of_work(&seen, &w.key), Place::Ai | Place::Nowhere))
    });
    let listed = Listed {
        asks,
        ask,
        summaries,
        steps: waiting
            .steps
            .into_iter()
            .map(|(conversation, step)| (format!("{conversation}:{}", id_of(&step)), step))
            .collect(),
        runs: ids
            .into_iter()
            .zip(pipeline_api::with_terminals(&app, runs)?)
            .collect(),
        proposals: waiting
            .proposals
            .into_iter()
            .map(|p| (id_of(&p), p))
            .filter(|(id, _)| proposed.contains(id))
            .collect(),
        followups,
        deploy_steps,
        ended,
        next: super::ai_takes::offered(&app, &cfg),
        next_problem: app.taken.problem(),
        cards: shown,
        hidden,
    };
    Ok(Json(listed).into_response())
}

fn done(app: &AppState) -> Response {
    app.state.touch();
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct Answer {
    machine: String,
    name: String,
    state: String,
    key: String,
}

async fn answer(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Answer>,
) -> Result<Response, ApiError> {
    let m = find_machine(&app.config()?, &req.machine)?;
    let mut sessions = app
        .state
        .snapshot(&m.name)
        .unwrap_or_default()
        .sessions
        .into_iter();
    let session = sessions.find(|s| s.tmux.as_deref() == Some(req.name.as_str()));
    let Some(session) = session else {
        let why = format!("{} does not run on {} any more", req.name, m.name);
        return Err(ApiError(StatusCode::NOT_FOUND, why));
    };
    detached(async move {
        for _ in 0..TRIES {
            let look = app.sessions.look(&m, &req.name, session.pid).await;
            let look = look.ok_or_else(|| {
                let why = format!(
                    "Could not read {} on {}. Nothing was typed.",
                    req.name, m.name
                );
                ApiError::gateway(why)
            })?;
            if type_choice(&app, &m, &session, &req, &look).await? {
                return Ok(done(&app));
            }
        }
        Err(conflict(CHANGED))
    })
    .await
}

async fn type_choice(
    app: &AppState,
    m: &Machine,
    session: &Session,
    req: &Answer,
    look: &Look,
) -> Result<bool, ApiError> {
    if !look.is_asking(&session.agent) {
        return Err(conflict(ASKS_NOTHING));
    }
    let screen = look.plain();
    if now::asked(&screen).1 != req.state {
        return Err(conflict(CHANGED));
    }
    let choices = detect::prompt(&session.agent, &screen).map(|p| p.choices);
    let mut choices = choices.unwrap_or_default().into_iter();
    let choice = choices
        .find(|c| c.number.to_string() == req.key)
        .ok_or_else(|| bad("not one of its choices"))?;
    app.state.hand_on(&m.name, &req.name);
    let typed = app
        .sessions
        .keys_as_seen(m, &req.name, &choice.keys, look)
        .await
        .map_err(|e| ApiError::gateway(format!("could not send to {}: {e}", req.name)))?;
    if typed {
        let is_it = |question: &str| now::state_of(question) == req.state;
        if let Some((id, card)) = app.dispatch.open_question(&m.name, &req.name, &is_it) {
            let _ = app
                .dispatch
                .answered(&id, card, &choice.keys, &choice.label);
        }
        app.recheck(&m.name);
    }
    Ok(typed)
}

#[derive(Deserialize)]
struct Hide {
    id: String,
    state: String,
}

async fn hide(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Hide>,
) -> Result<Response, ApiError> {
    let now = sorted(&app)?;
    let card = now.shown.iter().find(|c| c.id == req.id);
    if card.is_some_and(|c| !c.can_hide) {
        return Err(bad("this one has a refusal of its own"));
    }
    let hidden = app.now.hide(&req.id, &req.state);
    match hidden.map_err(ApiError::internal)? {
        true => Ok(done(&app)),
        false => Err(conflict("It changed since, so look at it again")),
    }
}

#[derive(Deserialize)]
struct Show {
    id: String,
}

async fn show(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<Show>,
) -> Result<Response, ApiError> {
    app.now.show(&req.id).map_err(ApiError::internal)?;
    Ok(done(&app))
}

type Shown = Vec<(String, String)>;

// A card can begin to show, or go, when only time passed, and no check tells the pages of that.
pub(super) fn round(app: &AppState, last: &mut Option<Shown>) {
    let Ok(now) = sorted(app) else {
        return;
    };
    let shown: Shown = now.shown.into_iter().map(|c| (c.id, c.state)).collect();
    if last.as_ref() != Some(&shown) {
        *last = Some(shown);
        app.state.touch();
    }
}

pub fn start_loop(app: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last = None;
        let mut every = tokio::time::interval(ROUND);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app, &mut last);
        }
    })
}
