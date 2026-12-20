use super::reviews_api::{by_itself, ByItself};
use super::AppState;
use crate::config::{Approval, Config, ReviewSessions};
use crate::dispatch::{decide_step, ReviewMark};
use crate::phone::Review;
use crate::pulls::risk::Level;
use crate::pulls::{Key, Pull, Pulls, Target};
use crate::reviews::Stage;
use crate::snapshot::Activity;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(15);
// Reading a folder's commit is an ssh call, so a branch that is not ready yet is asked at most
// this often.
const RECHECK: Duration = Duration::from_secs(60);

pub fn start(app: Arc<AppState>, pulls: Arc<Pulls>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut checked = HashMap::new();
        let mut tried = std::collections::HashSet::new();
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app, &pulls, &mut checked, Instant::now()).await;
            super::auto_merge::round(&app, &pulls, &mut tried).await;
        }
    })
}

// A session's pull request is reviewed once per head commit, when that head is new and the
// session is done with it: every agent on the branch is idle and the folder has that commit
// checked out, so the reviewer reads what was pushed.
pub(super) async fn round(
    app: &Arc<AppState>,
    pulls: &Pulls,
    checked: &mut HashMap<Key, Instant>,
    now: Instant,
) {
    let Ok(cfg) = app.config() else {
        return;
    };
    let mode = cfg.pull_requests.review_sessions;
    if !cfg.pull_requests.enabled || mode == ReviewSessions::Off {
        pulls.forget_reviews();
        checked.clear();
        app.phone.set_reviews(None);
        withdraw(app);
        return;
    }
    if app.stop.is_on() {
        return;
    }
    checked.retain(|_, at| now.duration_since(*at) < RECHECK);
    for t in crate::pulls::targets(&cfg, &app.state) {
        let key = t.key();
        let Some(pull) = pulls.pull(&key) else {
            continue;
        };
        if pull.state != "open" || pull.head.is_empty() || !pulls.review_due(&pull.url, &pull.head)
        {
            continue;
        }
        if app.pipelines.owns_pull(&pull.url, &t.machine, &t.path) {
            pulls.reviewed(&pull.url, &pull.head);
            continue;
        }
        if checked.contains_key(&key) {
            continue;
        }
        let separate = could_merge_alone(app, &cfg, &key);
        let own = own_review(app, &t, &pull.head, separate);
        if matches!(own, Own::Open) {
            continue;
        }
        let Some(session) = done_with_it(app, &t) else {
            continue;
        };
        checked.insert(key, now);
        let Some(m) = cfg.machine(&t.machine) else {
            continue;
        };
        let pin = crate::dispatch::read_pin(&app.folders, m, &t.path).await;
        if pin.head != pull.head {
            continue;
        }
        if matches!(own, Own::Read) || app.dispatch.earlier_review(&m.name, &pin).is_some() {
            pulls.reviewed(&pull.url, &pull.head);
            continue;
        }
        match propose(app, &cfg, &t, &session, &pull, separate) {
            Ok(()) => pulls.reviewed(&pull.url, &pull.head),
            Err(why) => {
                tracing::warn!(machine = %t.machine, branch = %t.branch, "no review of {}: {why}", pull.url);
            }
        }
        app.state.touch();
    }
    let starts_itself = mode == ReviewSessions::Auto;
    app.phone
        .set_reviews(starts_itself.then(|| reviews(app, &cfg, pulls)));
}

// What the phone waits for before it says that a pull request is ready to merge.
pub(super) fn reviews(
    app: &AppState,
    cfg: &Config,
    pulls: &Pulls,
) -> HashMap<(String, String), Review> {
    let mut found = HashMap::new();
    let targets = crate::pulls::targets(cfg, &app.state);
    let alive = |machine: &str, name: &str| {
        let snap = app.state.snapshot(machine).unwrap_or_default();
        snap.sessions
            .iter()
            .any(|s| s.tmux.as_deref() == Some(name))
    };
    let mut marks = app.dispatch.review_marks(&alive);
    marks.extend(app.reviews.marks());
    for t in targets {
        let pull = pulls.pull(&t.key());
        let Some(pull) = pull.filter(|p| p.state == "open" && !p.head.is_empty()) else {
            continue;
        };
        let mark = crate::dispatch::review_mark_for(&marks, &t.machine, &t.path, &t.branch)
            .filter(|m| m.commit == pull.head);
        let review = match mark {
            Some(m) if matches!(m.state, "queued" | "reviewing") => Review::Coming,
            Some(m) if matches!(m.state, "ready" | "changes") => Review::Done(said(m)),
            _ if pulls.review_due(&pull.url, &pull.head) => Review::Coming,
            _ => continue,
        };
        found.insert((pull.url, pull.head), review);
    }
    found
}

fn said(m: &ReviewMark) -> String {
    match m.findings {
        0 if m.state == "ready" => "Yardbell's review found nothing".into(),
        0 => "Yardbell's review asks for changes".into(),
        1 => format!("Yardbell's review has 1 {} finding", m.top),
        _ => format!("Yardbell's review has {} findings", m.counted),
    }
}

// The session to review, when every agent working on the branch in that folder is idle. A
// reviewer in the same folder is not one of them.
fn done_with_it(app: &AppState, t: &Target) -> Option<String> {
    let snap = app.state.snapshot(&t.machine)?;
    let mut workers = snap.sessions.iter().filter(|s| {
        s.branch == t.branch
            && snap.folder_paths.get(&s.folder) == Some(&t.path)
            && !s.tmux.as_deref().is_some_and(|name| {
                app.dispatch.is_reviewer(&t.machine, name)
                    || app.reviews.is_reviewer(&t.machine, name)
            })
    });
    let mut first = None;
    for s in workers.by_ref() {
        if s.activity != Activity::Idle {
            return None;
        }
        if first.is_none() {
            first = s.tmux.clone();
        }
    }
    first
}

// A request that may merge by itself once its review is clean. The session that wrote it does not
// decide that, so somebody else reads it.
fn could_merge_alone(app: &AppState, cfg: &Config, key: &Key) -> bool {
    let known = app.state.pulls().into_iter().find(|(k, _)| k == key);
    let risk = known.and_then(|(_, p)| p.risk);
    cfg.pull_requests.auto_merge_low && risk.is_none_or(|r| r.level == Level::Low)
}

enum Own {
    // One is open, so the new commits wait until it is over.
    Open,
    Read,
    Nothing,
}

fn own_review(app: &AppState, t: &Target, head: &str, separate: bool) -> Own {
    let all = app.reviews.all();
    let mut here = all
        .iter()
        .filter(|r| r.is_of(&t.machine, &t.path, &t.branch));
    if here
        .clone()
        .any(|r| matches!(r.stage, Stage::Waiting | Stage::Reading))
    {
        return Own::Open;
    }
    let read = here.any(|r| {
        let pin = r.pin.as_ref();
        r.stage == Stage::Done
            && (r.fresh || !separate)
            && pin.is_some_and(|p| p.head == head && p.changes.is_empty())
    });
    match read {
        true => Own::Read,
        false => Own::Nothing,
    }
}

// Ask waits for the person whatever the rules say, unless one refuses reviews there.
// Automatically starts it, unless a rule refuses it or asks first.
fn propose(
    app: &Arc<AppState>,
    cfg: &Config,
    t: &Target,
    session: &str,
    pull: &Pull,
    separate: bool,
) -> Result<(), String> {
    let mode = cfg.pull_requests.review_sessions;
    let (input, _) =
        crate::mcp::review_plan(app, cfg, &t.machine, session, &t.path, "", "").map_err(|e| e.1)?;
    let step = crate::mcp::step_of(app, "review_session", &input);
    let default = match mode {
        ReviewSessions::Auto => Approval::Allow,
        _ => Approval::Prompt,
    };
    let approval = decide_step(default, &cfg.dispatch.rules, &step).approval;
    if approval == Approval::Deny {
        tracing::info!(machine = %t.machine, branch = %t.branch, "a Dispatch rule refuses reviews there, so {} is not reviewed", pull.url);
        return Ok(());
    }
    let offered = mode != ReviewSessions::Auto || approval != Approval::Allow;
    let how = ByItself { offered, separate };
    by_itself(app, cfg, t, session, pull, how)
}

// What was offered goes away with the setting. Nobody asked for it.
fn withdraw(app: &AppState) {
    for r in app.reviews.all() {
        if r.stage == Stage::Offered {
            if let Err(e) = app.reviews.remove(&r.id) {
                tracing::warn!("an offered review was not removed: {e}");
            }
            app.state.touch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_to_merge_names_the_priorities_of_the_findings() {
        let mark = |state, findings, top: &str, counted: &str| ReviewMark {
            machine: String::new(),
            path: String::new(),
            branch: String::new(),
            state,
            findings,
            top: top.into(),
            counted: counted.into(),
            commit: String::new(),
            read: String::new(),
            conversation: String::new(),
            review: String::new(),
            at: String::new(),
        };
        for (mark, words) in [
            (mark("ready", 0, "", ""), "found nothing"),
            (mark("changes", 0, "", ""), "asks for changes"),
            (mark("changes", 1, "high", "1 high"), "has 1 high finding"),
            (mark("ready", 2, "low", "2 low"), "has 2 low findings"),
            (
                mark("changes", 3, "high", "1 high, 2 medium"),
                "has 1 high, 2 medium findings",
            ),
        ] {
            assert_eq!(said(&mark), format!("Yardbell's review {words}"));
        }
    }
}
