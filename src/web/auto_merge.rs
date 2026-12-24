use super::AppState;
use crate::journal::{pulls as lines, How};
use crate::pulls::risk::Level;
use crate::pulls::{noun_of, Ci, MergeAt, Mergeable, PullView, Pulls, Target};
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;

// Only what the person would merge with one look: low risk, green, nothing in the way, and a
// review by Yardbell that read this very commit and found nothing. Each commit is tried once.
pub async fn round(app: &Arc<AppState>, pulls: &Pulls, tried: &mut HashSet<(String, String)>) {
    let Ok(cfg) = app.config() else {
        return;
    };
    if !cfg.pull_requests.enabled || !cfg.pull_requests.auto_merge_low || app.stop.is_on() {
        return;
    }
    let views = pulls.views(&cfg.pull_requests);
    tried.retain(|(url, _)| views.values().any(|p| &p.url == url));
    let state = app.state.view(&cfg, app.ports.as_ref(), "localhost");
    let running: HashSet<(String, String)> = state
        .sessions
        .iter()
        .filter_map(|s| Some((s.machine.clone(), s.tmux.clone()?)))
        .collect();
    let alive = |m: &str, name: &str| running.contains(&(m.to_string(), name.to_string()));
    let mut marks = app.dispatch.review_marks(&alive);
    marks.extend(app.reviews.marks());
    for t in crate::pulls::targets(&cfg, &app.state) {
        let Some(p) = views
            .get(&t.key())
            .filter(|_| pulls.pull(&t.key()).is_some())
        else {
            continue;
        };
        let clean = crate::dispatch::review_mark_for(&marks, &t.machine, &t.path, &t.branch)
            .is_some_and(|m| m.state == "ready" && m.findings == 0 && m.read == p.head);
        let owned = app.pipelines.owns_pull(&p.url, &t.machine, &t.path);
        let unread = pulls.steps_unread(&cfg, &p.url, &p.head);
        if !clean
            || !alone(p)
            || owned
            || held_by_steps(app, p)
            || unread
            || the_ais(app, &cfg, &state, &t)
        {
            continue;
        }
        if !tried.insert((p.url.clone(), p.head.clone())) {
            continue;
        }
        let Some(m) = cfg.machine(&t.machine) else {
            continue;
        };
        let secrets = crate::secrets::Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
        let merged = pulls
            .merge(
                &cfg,
                &secrets,
                m,
                MergeAt {
                    path: &t.path,
                    branch: &t.branch,
                    head: &p.head,
                    tap: Some(Level::Low),
                    sure: false,
                },
            )
            .await;
        match &merged {
            Ok(pull) => {
                if let Err(e) = app.deploy_steps.merged(&pull.url, "", chrono::Local::now()) {
                    tracing::warn!("{}", e.message());
                }
            }
            Err(why) => {
                tracing::warn!(machine = %t.machine, branch = %t.branch, "{} did not merge by itself: {why}", p.url);
            }
        }
        let entry = match &merged {
            Ok(pull) => lines::merged(pull, How::Automatic),
            Err(why) => lines::not_merged(p, why),
        };
        let session = t.sessions.first().map_or("", String::as_str);
        app.journal
            .record(entry.session(&t.machine, session).branch(&t.branch));
        post(app, &t, p, merged);
    }
}

// The AI never merges, and a clean review it asked for itself is no tap of the person's: in an
// AI place only work the person took over merges by itself.
fn the_ais(
    app: &AppState,
    cfg: &crate::config::Config,
    state: &crate::state::StateView,
    t: &Target,
) -> bool {
    use crate::agent_mode::{mode_at, session_driver, session_key, Driver, Mode};
    use crate::ai::place::{unfenced, Seen};
    if mode_at(cfg, &t.machine, Some(&t.path)) != Mode::Ai {
        return false;
    }
    let runs = app.pipelines.runs();
    let seen = Seen {
        cfg,
        hands: &app.hands,
        fenced: &app.fenced,
        sessions: &state.sessions,
        runs: &runs,
    };
    // A session started without the fence was never the AI's, so it stays the person's here too.
    let yours = state
        .sessions
        .iter()
        .filter(|s| {
            s.machine == t.machine && s.tmux.as_ref().is_some_and(|n| t.sessions.contains(n))
        })
        .any(|s| match session_driver(cfg, &app.hands, s, &runs) {
            Some(Driver::You) => true,
            Some(Driver::Ai) => {
                let name = s.tmux.as_deref().unwrap_or_default();
                unfenced(&seen, &session_key(&s.machine, name))
            }
            None => false,
        });
    !yours
}

pub fn held_by_steps(app: &AppState, p: &PullView) -> bool {
    app.deploy_steps.holds_merge(&p.url)
}

fn alone(p: &PullView) -> bool {
    p.state == "open"
        && !p.draft
        && !p.head.is_empty()
        && p.ci == Ci::Passing
        && p.mergeable == Mergeable::Clean
        && p.review != "changes_requested"
        && p.risk.as_ref().is_some_and(|r| r.level == Level::Low)
}

fn post(app: &AppState, t: &Target, p: &PullView, merged: Result<PullView, String>) {
    let Some(session) = t.sessions.first() else {
        return;
    };
    let (pull, error) = match merged {
        Ok(pull) => (pull, None),
        Err(why) => (p.clone(), Some(why)),
    };
    let named = noun_of(&p.forge, p.number);
    let title = format!("{}{}: {}", named[..1].to_uppercase(), &named[1..], p.title);
    let card = json!({
        "role": "pull",
        "kind": "merged",
        "key": format!("merged:{}:{}", p.url, p.head),
        "machine": t.machine,
        "name": session,
        "path": t.path,
        "branch": t.branch,
        "pull": pull,
        "merged": error.is_none(),
        "error": error,
        "checks": [],
        "notes": [],
        "more": 0,
        "instruction": "",
        "at": chrono::Local::now().to_rfc3339(),
    });
    if app
        .dispatch
        .post_pull(&t.machine, session, &t.path, &title, card)
        .is_some()
    {
        app.state.touch();
    }
}
