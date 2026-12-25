use super::capture::{self, session_key, Place};
use super::{parse, rules, DeploySteps, Key, List, Origin};
use crate::config::{Config, Machine};
use crate::snapshot::Activity;
use crate::state::SessionView;
use crate::web::AppState;
use chrono::{DateTime, Local};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;

const ROUND: Duration = Duration::from_secs(60);
const HEAD_WAIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
struct Watched {
    machine: String,
    name: String,
    own: Key,
    place: Place,
    // The merged pull request whose steps are left out of a list stated after the branch moved.
    after: Option<Key>,
    reads: bool,
}

#[derive(Default)]
pub struct Listen {
    // Keyed by the turn's text rather than by commit: an agent restates its list without pushing.
    heard: HashMap<String, u64>,
    seen: HashMap<String, Watched>,
}

fn hash_of(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn writes_turns(cfg: &Config, agent: &str) -> bool {
    cfg.agent(agent)
        .is_some_and(|a| crate::turns::flag(&a).is_some())
}

fn run_owns(app: &AppState, machine: &str, name: &str) -> bool {
    app.pipelines.runs().iter().any(|run| {
        let mut steps = run.steps.values();
        run.state.active() && steps.any(|st| st.machine == machine && st.session == name)
    })
}

fn is_reviewer(app: &AppState, machine: &str, name: &str) -> bool {
    app.dispatch.is_reviewer(machine, name) || app.reviews.is_reviewer(machine, name)
}

async fn head_of(app: &AppState, m: &Machine, path: &str) -> Result<String, String> {
    let cmd = format!("git -C {} rev-parse HEAD", crate::shell::quote(path));
    let out = app.sessions.script(m, &cmd, HEAD_WAIT).await?;
    let head = out.trim();
    match head.is_empty() {
        true => Err(format!("{path} on {} has no HEAD", m.name)),
        false => Ok(head.to_string()),
    }
}

fn has_list(store: &DeploySteps, watched: &Watched) -> bool {
    let ticket = &watched.place.work.ticket;
    let ticket_list = || {
        let key = Key::Ticket { id: ticket.clone() };
        !ticket.is_empty() && store.list_of(&key).is_some()
    };
    store.list_of(&watched.own).is_some() || ticket_list()
}

impl Listen {
    pub fn start_loop(mut self, app: Arc<AppState>) -> JoinHandle<()> {
        tokio::spawn(async move {
            let first = tokio::time::Instant::now() + ROUND;
            let mut every = tokio::time::interval_at(first, ROUND);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                self.round(&app, Local::now()).await;
            }
        })
    }

    pub async fn round(&mut self, app: &AppState, now: DateTime<Local>) -> usize {
        let Ok(cfg) = app.config() else {
            return 0;
        };
        let store = &app.deploy_steps;
        let view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
        let mut recorded = 0;
        let mut live = Vec::new();
        for s in view.sessions.iter().filter(|s| !s.stale) {
            let Some(name) = s.tmux.clone() else {
                continue;
            };
            let id = format!("{}:{name}", s.machine);
            live.push(id.clone());
            let Some(m) = cfg.machine(&s.machine) else {
                continue;
            };
            let reads = writes_turns(&cfg, &s.agent)
                && !run_owns(app, &s.machine, &name)
                && !is_reviewer(app, &s.machine, &name);
            let turn = match reads && s.activity == Activity::Idle {
                true => app.sessions.turn(m, &name).await,
                false => None,
            };
            let fresh = turn.and_then(|t| self.fresh(&id, &t.text));
            let watched = Watched {
                machine: s.machine.clone(),
                name: name.clone(),
                own: session_key(s),
                place: Place::of_session(s),
                after: None,
                reads,
            };
            let placed = placed(app, store, m, s, watched, fresh.is_some()).await;
            let Some(watched) = placed else {
                continue;
            };
            if let Err(e) = watched.place.join(store, now) {
                tracing::warn!("deploy steps of {id}: {}", e.message());
            }
            self.seen.insert(id.clone(), watched.clone());
            if let Some((hash, items)) = fresh {
                recorded += usize::from(self.record(store, &id, &watched, hash, &items, now));
            }
        }
        recorded += self.read_gone(app, &cfg, &live, now).await;
        self.end_lists(app, &cfg, &view.sessions, now);
        if let Err(e) = store.prune(now) {
            tracing::warn!("{}", e.message());
        }
        recorded
    }

    fn fresh(&self, id: &str, text: &str) -> Option<(u64, Vec<String>)> {
        let hash = hash_of(text);
        if self.heard.get(id) == Some(&hash) {
            return None;
        }
        let (items, _) = parse::taken(text)?;
        Some((hash, items))
    }

    fn record(
        &mut self,
        store: &DeploySteps,
        id: &str,
        watched: &Watched,
        hash: u64,
        items: &[String],
        now: DateTime<Local>,
    ) -> bool {
        let merged = watched.after.as_ref().and_then(|key| store.list_of(key));
        let on_merged = |item: &&String| {
            let text = rules::masked(&rules::stated_of(item).text).0;
            let on = |l: &List| l.steps.iter().any(|s| s.reads_as(&text)) || l.deleted_as(&text);
            merged.as_ref().is_some_and(on)
        };
        let items: Vec<String> = items.iter().filter(|i| !on_merged(i)).cloned().collect();
        let from = Origin::Session {
            machine: watched.machine.clone(),
            name: watched.name.clone(),
        };
        match capture::record(store, &watched.place, &items, &from, now) {
            Ok(_) => {
                self.heard.insert(id.to_string(), hash);
                true
            }
            Err(e) => {
                tracing::warn!("deploy steps of {id}: {}", e.message());
                false
            }
        }
    }

    // A session that is gone left its last words in its turn file, which its machine still has.
    async fn read_gone(
        &mut self,
        app: &AppState,
        cfg: &Config,
        live: &[String],
        now: DateTime<Local>,
    ) -> usize {
        let gone: Vec<(String, Watched)> = self
            .seen
            .iter()
            .filter(|(id, _)| !live.contains(id))
            .map(|(id, w)| (id.clone(), w.clone()))
            .collect();
        let mut recorded = 0;
        for (id, watched) in gone {
            let up = app.state.status(&watched.machine).is_some_and(|s| s.up);
            let Some(m) = cfg.machine(&watched.machine).filter(|_| up) else {
                continue;
            };
            if watched.reads {
                let Ok(turn) = app.sessions.last_turn(m, &watched.name).await else {
                    continue;
                };
                if let Some((hash, items)) = turn.and_then(|t| self.fresh(&id, &t.text)) {
                    let store = &app.deploy_steps;
                    if !self.record(store, &id, &watched, hash, &items, now) {
                        continue;
                    }
                    recorded += 1;
                }
            }
            self.seen.remove(&id);
            self.heard.remove(&id);
        }
        recorded
    }

    // Only a machine read since the start that answers now can say its sessions are gone, so a
    // restart or a machine that is off ends no list.
    fn end_lists(
        &self,
        app: &AppState,
        cfg: &Config,
        sessions: &[SessionView],
        now: DateTime<Local>,
    ) {
        let read = app.state.seen(cfg);
        let answers = |machine: &String| {
            read.contains(machine) && app.state.status(machine).is_some_and(|s| s.up)
        };
        let live: Vec<Key> = sessions.iter().map(session_key).collect();
        let remembered = |key: &Key| self.seen.values().any(|w| w.own == *key);
        let store = &app.deploy_steps;
        for list in store.lists() {
            let Key::Session { machine, .. } = &list.key else {
                continue;
            };
            let over = list.session_ended.is_empty()
                && answers(machine)
                && !live.contains(&list.key)
                && !remembered(&list.key);
            if !over {
                continue;
            }
            if let Err(e) = store.session_ended(&list.key, now) {
                tracing::warn!("{}", e.message());
            }
        }
    }
}

// After the merge, a list joins the merged one only while the branch is where it was merged.
// None when the folder could not be read.
async fn placed(
    app: &AppState,
    store: &DeploySteps,
    m: &Machine,
    s: &SessionView,
    mut watched: Watched,
    to_record: bool,
) -> Option<Watched> {
    let Some(pull) = s.pull.as_ref().filter(|p| p.state == "merged") else {
        return Some(watched);
    };
    if !to_record && !has_list(store, &watched) {
        return Some(watched);
    }
    let Key::Session { path, .. } = &watched.own else {
        return Some(watched);
    };
    let head = match head_of(app, m, path).await {
        Ok(head) => head,
        Err(e) => {
            tracing::debug!("the head of {path} on {} could not be read: {e}", m.name);
            return None;
        }
    };
    if head.starts_with(&pull.head) {
        watched.place.was = Some(watched.own.clone());
    } else {
        watched.after = Some(watched.place.key.clone());
        watched.place = Place::own(s);
    }
    Some(watched)
}
