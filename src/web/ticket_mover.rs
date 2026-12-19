use super::AppState;
use crate::config::Config;
use crate::journal::{Entry, Who};
use crate::linear_states::{step, Due, LinearStates, Pull, Settled, Stage, Step, Work};
use crate::pipeline::checks::Read;
use crate::pipeline::forge::Forge;
use crate::pipeline::linear::Linear;
use crate::pipeline::record::{Run, RunState};
use crate::pipeline::run::{Live, World};
use crate::pipeline::triggers::ticket_in;
use crate::pulls::{Key, PullView};
use crate::triggers::LINEAR_SECRET;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const ROUND: Duration = Duration::from_secs(30);
const TICKETS: usize = 4;
const ASKED: usize = 2;

type Shown = HashMap<Key, PullView>;

// A run that only reviews moves nobody's ticket.
fn from_runs(app: &AppState, shown: &Shown) -> Vec<Work> {
    let stage = |url: &String| {
        let pull = shown.values().find(|p| p.url == *url);
        pull.map_or(Stage::Unknown, |p| Stage::of(&p.state, p.draft))
    };
    let one = |run: Run| {
        let ticket = run.subject.ticket.as_ref().filter(|t| t.is_linear())?;
        // A run can still be held after its step began, before its agent got a session.
        let wrote = run.steps.get(&crate::pipeline::engine::wrote(&run)?.id);
        let wrote = wrote.filter(|st| !st.session.is_empty())?;
        let branch = crate::pipeline::run::branch(&run);
        // The repository is still there when the run's own folder is gone, but without a branch
        // only that folder shows which pull request it was.
        let path = match branch.is_empty() || wrote.repo.is_empty() {
            true => &wrote.path,
            false => &wrote.repo,
        };
        let place = (wrote.machine.as_str(), path.as_str(), branch.as_str());
        Some(Work {
            ticket: ticket.id.to_uppercase(),
            key: run.id.clone(),
            run: true,
            ours: true,
            over: matches!(run.state, RunState::Done | RunState::Dropped),
            pull: run.pull_url().map(|url| Pull::new(url, place, stage(url))),
        })
    };
    let mut runs = app.pipelines.runs();
    // They come in the order of their ids, which are random.
    runs.sort_by_key(|r| chrono::DateTime::parse_from_rfc3339(&r.started).ok());
    runs.into_iter().filter_map(one).collect()
}

fn from_sessions(app: &AppState, cfg: &Config, shown: &Shown, runs: &[Work]) -> Vec<Work> {
    let pattern = cfg.ticket_regex();
    let of_a_run = |url: &str| {
        let mut pulls = runs.iter().filter_map(|w| w.pull.as_ref());
        pulls.any(|p| p.url == url)
    };
    crate::pulls::targets(cfg, &app.state)
        .into_iter()
        .filter_map(|t| {
            let pull = shown.get(&t.key()).filter(|p| !of_a_run(&p.url))?;
            let started = |name: &String| app.dispatch.started(&t.machine, name);
            Some(Work {
                ticket: ticket_in(&t.branch, "", pattern.as_ref())?,
                key: pull.url.clone(),
                run: false,
                ours: t.sessions.iter().any(started),
                over: false,
                pull: Some(Pull::new(
                    &pull.url,
                    (&t.machine, &t.path, &t.branch),
                    Stage::of(&pull.state, pull.draft),
                )),
            })
        })
        .collect()
}

// None when the emergency stop came first, so it is still due after Resume.
async fn carry(
    app: &AppState,
    linear: &Linear,
    key: &str,
    due: &Due,
) -> Result<Option<Settled>, String> {
    let Some(ticket) = linear.standing(key, &due.ticket).await? else {
        return Ok(Some(Settled::Unknown));
    };
    if !due.run && !ticket.mine {
        return Ok(Some(Settled::Left));
    }
    app.pipelines
        .linear_states()
        .has(&ticket.team, &ticket.states);
    let Some(target) = ticket.states.iter().find(|s| s.is(&due.want)) else {
        return Ok(Some(Settled::Missing { team: ticket.team }));
    };
    let name = target.name.clone();
    match step(&ticket.state, target, &due.last) {
        Step::Move if app.stop.is_on() => Ok(None),
        Step::Move => {
            linear.put(key, &ticket.id, target).await?;
            tracing::info!(ticket = %due.ticket, from = %ticket.state.name, to = %name, "moved a Linear ticket");
            let text = format!("Moved {} to {name}", due.ticket);
            let entry = Entry::by(Who::Yardbell, "linear.moved", text).ticket(&due.ticket);
            app.journal.record(entry);
            Ok(Some(Settled::At(name)))
        }
        Step::There => Ok(Some(Settled::At(name))),
        Step::Further => Ok(Some(Settled::Left)),
        Step::Leave(why) => {
            tracing::info!(ticket = %due.ticket, to = %name, "left a Linear ticket where it is: {why}");
            let text = format!("Did not move {} to {name}", due.ticket);
            let entry = Entry::by(Who::Yardbell, "linear.left", text).ticket(&due.ticket);
            app.journal.record(entry.outside(why));
            Ok(Some(Settled::Left))
        }
    }
}

async fn ask_about_the_rest(
    app: &Arc<AppState>,
    cfg: &Config,
    states: &LinearStates,
    forge: &Arc<Forge>,
    shown: &Shown,
    now: i64,
) {
    let up = |machine: &str| app.state.status(machine).is_some_and(|s| s.up);
    let gone = |url: &str| !shown.values().any(|p| p.url == url);
    let rest = states.to_ask(|p| gone(&p.url) && up(&p.machine), ASKED, now);
    if rest.is_empty() {
        return;
    }
    let world = Live::new(
        app.clone(),
        cfg.clone(),
        app.pipelines.linear(),
        forge.clone(),
    );
    for (ticket, p) in rest {
        if let Read::Found(found) = world.read_pull(&p.machine, &p.path, &p.branch).await {
            if found.url == p.url {
                states.answered(&ticket, &p.url, Stage::of(&found.state, found.draft));
            }
        }
    }
}

pub async fn round(app: &Arc<AppState>, forge: &Arc<Forge>, now: i64) {
    let Ok(cfg) = app.config() else {
        return;
    };
    let states = app.pipelines.linear_states();
    if !cfg.linear.move_tickets {
        states.off();
        return;
    }
    let shown: Shown = app.state.pulls().into_iter().collect();
    let runs = from_runs(app, &shown);
    // The runs come last, oldest first, so one that starts counts as the newest work on its ticket.
    let mut works = from_sessions(app, &cfg, &shown, &runs);
    works.extend(runs);
    states.note(works, now);
    let Ok(secrets) = app.secrets() else {
        return;
    };
    let Some(key) = secrets.get(LINEAR_SECRET).filter(|_| !app.stop.is_on()) else {
        return;
    };
    ask_about_the_rest(app, &cfg, states, forge, &shown, now).await;
    let linear = app.pipelines.linear();
    for due in states.due(&cfg.linear, now).iter().take(TICKETS) {
        if app.stop.is_on() {
            return;
        }
        match carry(app, &linear, key, due).await {
            Ok(Some(how)) => states.settle(due, how, now),
            Ok(None) => return,
            Err(why) => {
                tracing::warn!(ticket = %due.ticket, "could not move a Linear ticket: {why}");
                states.settle(due, Settled::Failed(why), now);
                return;
            }
        }
    }
}

pub fn start_loop(app: Arc<AppState>, forge: Forge) -> tokio::task::JoinHandle<()> {
    let forge = Arc::new(forge);
    tokio::spawn(async move {
        let mut every = tokio::time::interval(ROUND);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app, &forge, chrono::Local::now().timestamp()).await;
        }
    })
}
