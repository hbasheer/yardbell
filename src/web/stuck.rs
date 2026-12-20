use super::repairs::{rule, ASKS_FIRST, REFUSES};
use super::AppState;
use crate::automatic::Nudged;
use crate::config::{Approval, Config, Machine};
use crate::dispatch::Own;
use crate::journal::{Entry, Who};
use crate::moment::{Hold, Look};
use crate::phone::Push;
use crate::snapshot::{Activity, Seen, Session};
use chrono::{DateTime, Local};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const TICK: Duration = Duration::from_secs(15);
// A computer that slept did not watch, so one round counts no more than this.
const MOST_SECONDS: i64 = 60;
const LOOK_AGAIN: i64 = 60;
const COMMAND_MINUTES: u64 = 60;
const SCREEN_LINES: usize = 14;
const GO_ON: &str = "Go on where you stopped. If you wait for something, say what it is.";

// For how long each session has not moved, as far as it was watched.
#[derive(Default)]
pub struct Watch {
    at: Option<DateTime<Local>>,
    sessions: HashMap<String, Still>,
}

#[derive(Default)]
struct Still {
    started: String,
    screen: String,
    seconds: i64,
    look_at: i64,
    // What kept a nudge back.
    why: Option<String>,
}

pub fn start(app: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut watch = Watch::default();
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app, &mut watch, Local::now()).await;
        }
    })
}

// A session that Yardbell started, that counts as working and whose screen says nothing new is
// nudged once, and then a person is told. A pipeline run looks after its own sessions.
pub(super) async fn round(app: &Arc<AppState>, watch: &mut Watch, now: DateTime<Local>) {
    let before = watch.at.replace(now);
    let passed = before.map_or(0, |at| (now - at).num_seconds().clamp(0, MOST_SECONDS));
    let Ok(cfg) = app.config() else {
        return;
    };
    if app.stop.is_on() {
        watch.sessions.clear();
        return;
    }
    for m in &cfg.machines {
        if !app.state.status(&m.name).is_some_and(|s| s.up) {
            continue;
        }
        let snap = app.state.snapshot(&m.name).unwrap_or_default();
        let is_gone = |id: &str| {
            let on = id.split_once(':').map(|(machine, _)| machine);
            on == Some(m.name.as_str()) && !snap.sessions.iter().any(|s| s.id() == id)
        };
        watch.sessions.retain(|id, _| !is_gone(id));
        for id in app.automatic.quiet().iter().filter(|id| is_gone(id)) {
            over(app, app.automatic.settles(id), "It ended");
        }
        for s in &snap.sessions {
            let id = s.id();
            let (Some(name), Some(seen)) = (s.tmux.as_deref(), snap.seen.get(&id)) else {
                continue;
            };
            let Some(own) = app.dispatch.own(&m.name, name) else {
                continue;
            };
            let one = One {
                app,
                cfg: &cfg,
                m,
                s,
                name,
                path: snap.folder_paths.get(&s.folder).unwrap_or(&s.cwd),
                id: &id,
                seen,
                own,
                now,
            };
            let still = watch.sessions.entry(id.clone()).or_default();
            one.watch(still, passed).await;
        }
    }
}

fn over(app: &AppState, card: Option<String>, said: &str) {
    let Some((id, index, _)) = card.and_then(|key| app.dispatch.pull_card(&key)) else {
        return;
    };
    let note = json!({ "state": "over", "text": said });
    if app.dispatch.note_repair(&id, index, note) {
        app.state.touch();
    }
}

struct One<'a> {
    app: &'a Arc<AppState>,
    cfg: &'a Config,
    m: &'a Machine,
    s: &'a Session,
    name: &'a str,
    path: &'a str,
    id: &'a str,
    seen: &'a Seen,
    own: Own,
    now: DateTime<Local>,
}

enum Nudge {
    Sent,
    Later(Option<String>),
    Never(&'static str),
}

impl One<'_> {
    async fn watch(&self, still: &mut Still, passed: i64) {
        let automatic = &self.app.automatic;
        if self.s.activity == Activity::Idle {
            over(self.app, automatic.settles(self.id), "Its turn has ended");
        }
        let screen = &self.seen.still;
        over(self.app, automatic.moves(self.id, screen), "It moves again");
        let works = self.s.activity == Activity::Active;
        if !works || still.started != self.own.since || still.screen != *screen {
            *still = Still {
                started: self.own.since.clone(),
                screen: screen.clone(),
                ..Still::default()
            };
            return;
        }
        still.seconds += passed;
        let set = &self.cfg.health_checks;
        let limit = 60
            * match self.seen.runs {
                true => set.nudge_minutes.max(COMMAND_MINUTES),
                false => set.nudge_minutes,
            } as i64;
        let nudged = automatic.nudged(self.id, &self.own.since);
        if still.seconds < limit.max(still.look_at) || nudged == Nudged::InVain {
            return;
        }
        still.look_at = still.seconds + LOOK_AGAIN;
        let look = self.app.sessions.look(self.m, self.name, self.s.pid).await;
        let Some(look) = look else {
            return;
        };
        let hold = look.takes_a_nudge(&self.s.agent).err();
        let moves = matches!(hold, Some(Hold::Idle | Hold::Asks | Hold::Hands));
        if moves || crate::snapshot::still(&look.plain()) != *screen {
            *still = Still::default();
            return;
        }
        let minutes = still.seconds / 60;
        if nudged == Nudged::NotYet && set.nudge {
            match self.nudge(&look, hold, minutes).await {
                Nudge::Sent => {
                    *still = Still::default();
                    return;
                }
                Nudge::Later(why) => {
                    still.why = why.or(still.why.take());
                    if still.seconds < 2 * limit {
                        return;
                    }
                }
                Nudge::Never(why) => still.why = Some(why.into()),
            }
        }
        self.tell(still, minutes, nudged == Nudged::Once);
    }

    async fn nudge(&self, look: &Look, hold: Option<Hold>, minutes: i64) -> Nudge {
        match rule(self.app, self.cfg, &self.m.name, self.name) {
            Some(Approval::Allow) => {}
            Some(Approval::Prompt) => return Nudge::Never(ASKS_FIRST),
            Some(Approval::Deny) => return Nudge::Never(REFUSES),
            None => return Nudge::Later(None),
        }
        if !crate::detect::knows_input(&self.s.agent) {
            return Nudge::Never("Yardbell cannot read this agent's input box");
        }
        if let Some(hold) = hold {
            return Nudge::Later(hold.why());
        }
        let own = self.app.dispatch.own(&self.m.name, self.name);
        if self.app.stop.is_on() || own.is_none_or(|own| own.busy) {
            return Nudge::Later(None);
        }
        let automatic = &self.app.automatic;
        let noted = automatic
            .typing(self.id, self.now.max(Local::now()))
            .and_then(|()| automatic.nudge(self.id, &self.own.since));
        if let Err(why) = noted {
            tracing::debug!(session = %self.id, "a nudge waits: {why}");
            return Nudge::Later(None);
        }
        let words = format!("Nothing has moved here for {minutes} minutes. {GO_ON}");
        let sessions = &self.app.sessions;
        let sent = sessions
            .send_as_seen(self.m, self.name, &words, look, false)
            .await;
        if sent == Ok(false) {
            automatic.not_nudged(self.id);
            return Nudge::Later(None);
        }
        if let Err(e) = &sent {
            tracing::warn!(session = %self.id, "a nudge was not sent: {e}");
        }
        let input = json!({ "machine": self.m.name, "name": self.name, "text": words });
        let why = format!("Sent by Yardbell because nothing moved for {minutes} minutes");
        let after = format!("after {minutes} minutes without any movement");
        let to = format!("{} on {}", self.name, self.m.name);
        self.app.journal.record(match &sent {
            Ok(_) => self.entry("session.nudged", format!("Nudged {to} {after}")),
            Err(e) => {
                let text = format!("Could not nudge {to} {after}");
                self.entry("message.failed", text).outside(e.as_str())
            }
        });
        let outcome = sent.map(|_| json!({ "sent": true }));
        let dispatch = &self.app.dispatch;
        dispatch.record_nudge(&self.own.conversation, input, &why, &outcome);
        self.app.recheck(&self.m.name);
        self.app.state.touch();
        Nudge::Sent
    }

    fn entry(&self, what: &str, text: String) -> Entry {
        Entry::by(Who::Yardbell, what, text)
            .session(&self.m.name, self.name)
            .folder(&self.s.folder)
            .branch(&self.s.branch)
            .conversation(&self.own.conversation)
    }

    // Noted first, so a restart in between costs a card and never makes a second one.
    fn tell(&self, still: &Still, minutes: i64, nudged: bool) {
        let key = format!("stuck:{}:{}", self.id, self.now.to_rfc3339());
        let automatic = &self.app.automatic;
        if let Err(e) = automatic.stuck(self.id, &self.own.since, &key, &still.screen) {
            tracing::warn!(session = %self.id, "nobody is told that it is stuck: {e}");
            return;
        }
        let card = json!({
            "role": "pull",
            "kind": "stuck",
            "key": key,
            "machine": self.m.name,
            "name": self.name,
            "path": self.path,
            "branch": self.s.branch,
            "folder": self.s.folder,
            "minutes": minutes,
            "nudged": nudged,
            "why": still.why.as_deref().filter(|_| !nudged),
            "screen": crate::dispatch::tail(&self.seen.screen, SCREEN_LINES),
            "checks": [],
            "notes": [],
            "instruction": GO_ON,
            "at": Local::now().to_rfc3339(),
        });
        let text = format!(
            "{} on {} has not moved for {minutes} minutes",
            self.name, self.m.name
        );
        let entry = self.entry("session.stuck", text).why("stuck");
        self.app.journal.record(entry);
        let title = format!("{} is stuck", self.s.folder);
        let dispatch = &self.app.dispatch;
        let posted = dispatch.post_pull(&self.m.name, self.name, self.path, &title, card);
        self.app.state.touch();
        if !self.cfg.phone_notifications.session_stuck {
            return;
        }
        let at = posted.map_or("/".to_string(), |(id, _)| format!("/dispatch?c={id}"));
        self.app.phone.inbox.add(&[Push {
            title,
            message: format!(
                "Nothing has moved for {minutes} minutes, on {}",
                self.m.name
            ),
            tags: vec!["warning".into()],
            priority: 4,
            click: crate::phone::base_url(self.cfg).map(|base| format!("{base}{at}")),
        }]);
    }
}
