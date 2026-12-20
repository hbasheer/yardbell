use super::{with_reviews, ApiError, AppState};
use crate::journal::tickets::TRUNKS;
use crate::pulls::PullView;
use crate::shipped::Left;
use axum::extract::State as AxState;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Debug, Serialize)]
struct Open {
    pull: PullView,
    machine: String,
    branch: String,
    ticket: String,
    session: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<serde_json::Value>,
}

// A branch that a session works on and that no pull request was found for.
#[derive(Debug, Serialize)]
struct Without {
    machine: String,
    branch: String,
    ticket: String,
    session: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

pub(super) async fn open(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let mut view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
    with_reviews(&app, &mut view);
    let reviews = |machine: &str, name: &str| {
        app.reviews.is_reviewer(machine, name) || app.dispatch.is_reviewer(machine, name)
    };
    let mut seen = BTreeSet::new();
    let mut branches = BTreeSet::new();
    let (mut pulls, mut without) = (Vec::new(), Vec::new());
    for s in view.sessions {
        let Some(session) = s.tmux.filter(|name| !reviews(&s.machine, name)) else {
            continue;
        };
        match s.pull {
            Some(pull) => {
                let new = seen.insert(pull.url.clone());
                if new && pull.state == "open" {
                    pulls.push(Open {
                        pull,
                        machine: s.machine,
                        branch: s.branch,
                        ticket: s.ticket,
                        session,
                        review: s.review,
                    });
                }
            }
            None if !TRUNKS.contains(&s.branch.as_str()) => {
                if branches.insert((s.machine.clone(), s.branch.clone())) {
                    without.push(Without {
                        machine: s.machine,
                        branch: s.branch,
                        ticket: s.ticket,
                        session,
                        why: s.pull_why,
                    });
                }
            }
            None => {}
        }
    }
    let pattern = cfg.ticket_regex();
    let ticket_of = |branch: &str| crate::snapshot::ticket(branch, pattern.as_ref());
    let left: Vec<serde_json::Value> = app
        .state
        .left_pulls()
        .into_iter()
        .filter(|l| !seen.contains(&l.pull.url))
        .map(|l: Left| {
            let ticket = ticket_of(&l.branch);
            json!({ "pull": l.pull, "machine": l.machine, "branch": l.branch, "ticket": ticket, "seen": l.seen })
        })
        .collect();
    Ok(Json(json!({
        "pulls": pulls,
        "left": left,
        "without": without,
        "enabled": cfg.pull_requests.enabled,
    }))
    .into_response())
}
