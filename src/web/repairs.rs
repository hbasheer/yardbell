use super::AppState;
use crate::automatic::{Next, Waiting, MOST_REPAIRS};
use crate::config::{Approval, Config, Machine};
use crate::dispatch::{decide_step, Own};
use crate::journal::{self, Entry, PullNote, Who};
use crate::moment::{Hold, Look};
use crate::phone::Push;
use crate::pulls::{
    both, keeps_log, noun, titled, trouble, BaseChecks, Change, Check, Ci, Notice, Pull, Target,
};
use crate::secrets::Secrets;
use crate::snapshot::{Activity, Session};
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const TICK: Duration = Duration::from_secs(15);
const LOOK_AGAIN: chrono::Duration = chrono::Duration::seconds(60);
const LOG_WAIT: chrono::Duration = chrono::Duration::minutes(10);

// Until when each pull request is left alone, so one that has to wait does not cost a call to
// its machine or to its forge in every round.
pub type Later = HashMap<String, DateTime<Local>>;

pub fn start(app: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut later = Later::new();
        let mut every = tokio::time::interval(TICK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            round(&app, &mut later, Local::now()).await;
        }
    })
}

pub(super) async fn round(app: &Arc<AppState>, later: &mut Later, now: DateTime<Local>) {
    let Ok(cfg) = app.config() else {
        return;
    };
    let on = &cfg.pull_requests;
    if !on.enabled || !on.cards || !on.auto_repair {
        for (_, key) in app.automatic.promises() {
            take_back(app, &key);
        }
        app.automatic.repairs_off();
        later.clear();
        return;
    }
    if app.stop.is_on() || !app.automatic.repairs_on(now) {
        return;
    }
    later.retain(|_, until| *until > now);
    let secrets = Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
    for t in crate::pulls::targets(&cfg, &app.state) {
        let Some(pull) = app.pulls.pull(&t.key()) else {
            continue;
        };
        if app.pipelines.owns_pull(&pull.url, &t.machine, &t.path) {
            continue;
        }
        let case = Case {
            app,
            cfg: &cfg,
            secrets: &secrets,
            t: &t,
            now,
        };
        case.see(&pull, later).await;
    }
    for (url, key) in app.automatic.promises() {
        if is_gone(app, &key) {
            app.automatic.outdated(&url, None);
            take_back(app, &key);
        }
    }
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

// Nothing comes of a card whose session ended or went on to another branch.
fn is_gone(app: &AppState, key: &str) -> bool {
    let Some((_, _, card)) = app.dispatch.pull_card(key) else {
        return true;
    };
    let machine = text(&card, "machine");
    let there = app.state.snapshot(machine).is_some_and(|snap| {
        snap.sessions.iter().any(|s| {
            s.tmux.as_deref() == Some(text(&card, "name")) && s.branch == text(&card, "branch")
        })
    });
    !there && app.state.status(machine).is_some_and(|s| s.up)
}

// Words about what comes next do not stay when it does not come.
fn take_back(app: &AppState, key: &str) {
    let Some((id, index, card)) = app.dispatch.pull_card(key) else {
        return;
    };
    let promised = matches!(text(&card["repair"], "state"), "held" | "waits");
    if promised && app.dispatch.clear_repair(&id, index) {
        app.state.touch();
    }
}

struct Case<'a> {
    app: &'a Arc<AppState>,
    cfg: &'a Config,
    secrets: &'a Result<Secrets, String>,
    t: &'a Target,
    now: DateTime<Local>,
}

// The session that takes the message, as one look at its machine found it.
struct Ready<'a> {
    m: &'a Machine,
    look: Look,
}

pub(super) const ASKS_FIRST: &str = "your Dispatch rules ask you first";
pub(super) const REFUSES: &str = "your Dispatch rules refuse it";

// A rule the person wrote about sending there wins, and so does a Dispatch that refuses every
// step. Dispatch asking first by default is about its own ideas, not about what Yardbell sends by
// itself. None when the session cannot be typed into at all.
pub(super) fn rule(app: &AppState, cfg: &Config, machine: &str, name: &str) -> Option<Approval> {
    let input = json!({ "machine": machine, "name": name, "text": "-" });
    crate::mcp::check(app, cfg, "send_to_session", &input).ok()?;
    let default = match cfg.dispatch.approval {
        Approval::Deny => Approval::Deny,
        _ => Approval::Allow,
    };
    let step = crate::mcp::step_of(app, "send_to_session", &input);
    Some(decide_step(default, &cfg.dispatch.rules, &step).approval)
}

enum Wait {
    // It ends by itself in a moment, so nobody has to hear of it.
    Short,
    Long(String),
    Rules(&'static str),
}

impl From<Hold> for Wait {
    fn from(hold: Hold) -> Wait {
        hold.why().map_or(Wait::Short, Wait::Long)
    }
}

enum Typed {
    Yes,
    No(String),
    Failed(String),
}

impl Case<'_> {
    async fn see(&self, pull: &Pull, later: &mut Later) {
        let found = trouble(pull).map(|change| self.notice(pull.clone(), change));
        let key = found.as_ref().map(Notice::key);
        for own in self.t.sessions.iter().filter_map(|name| self.own(name)) {
            let automatic = &self.app.automatic;
            automatic.meets(pull, key.as_deref(), &own.since);
        }
        let Some((name, own)) = self.worker(key.as_deref()) else {
            return;
        };
        self.settle_old(pull, key.as_deref());
        let next = self
            .app
            .automatic
            .next(pull, key.as_deref(), &own.since, self.now);
        let (Some(mut n), Some(key)) = (found, key) else {
            return;
        };
        n.session = name;
        if self.sent_by_hand(&key) {
            self.app.automatic.leave(&pull.url, &key);
            return;
        }
        let idle = !own.waits && self.idle(&n.session);
        let stands =
            next == Next::Nothing && self.app.automatic.stands(&pull.url, &key, idle, self.now);
        if later.contains_key(&pull.url) {
            return;
        }
        let again = match next {
            Next::Repair => self.repair(&n, &key, &own).await,
            Next::Wait(waiting) => self.go_on(&n, &waiting, &own).await,
            Next::GiveUp if idle => self.give_up(&n, &key).await,
            Next::Nothing if stands => self.give_up(&n, &key).await,
            Next::GiveUp | Next::Nothing => None,
        };
        if let Some(wait) = again {
            later.insert(pull.url.clone(), self.now + wait);
        }
    }

    fn notice(&self, pull: Pull, change: Change) -> Notice {
        Notice {
            machine: self.t.machine.clone(),
            session: String::new(),
            path: self.t.path.clone(),
            branch: self.t.branch.clone(),
            pull,
            change,
        }
    }

    fn own(&self, name: &str) -> Option<Own> {
        let own = self.app.dispatch.own(&self.t.machine, name)?;
        (!own.reads).then_some(own)
    }

    // The session that the card of this failure names, or else the one Dispatch started last on
    // the branch. A card of the person's own session stays theirs.
    fn worker(&self, key: Option<&str>) -> Option<(String, Own)> {
        let card = key.and_then(|key| self.app.dispatch.pull_card(key));
        let name = match &card {
            Some((_, _, card)) => {
                let named = text(card, "name");
                self.t.sessions.iter().find(|name| *name == named)?.clone()
            }
            None => {
                let mut names = self.t.sessions.clone();
                self.app.dispatch.own_first(&self.t.machine, &mut names);
                names.into_iter().next()?
            }
        };
        let own = self.own(&name)?;
        crate::detect::knows_input(&self.session(&name)?.agent).then_some((name, own))
    }

    fn sent_by_hand(&self, key: &str) -> bool {
        let card = self.app.dispatch.pull_card(key);
        card.is_some_and(|(_, _, c)| c["sent"].is_object() && !c["repair"].is_object())
    }

    fn settle_old(&self, pull: &Pull, key: Option<&str>) {
        let open = pull.state == "open";
        if open && key.is_none() && pull.ci == Ci::Pending {
            return;
        }
        let Some(old) = self.app.automatic.outdated(&pull.url, key) else {
            return;
        };
        let Some((id, index, _)) = self.app.dispatch.pull_card(&old) else {
            return;
        };
        let changed = match open && key.is_none() {
            true => self.say(&id, index, "over", "This is fixed now"),
            false => self.app.dispatch.clear_repair(&id, index),
        };
        if changed {
            self.app.state.touch();
        }
    }

    fn say(&self, id: &str, index: usize, state: &str, text: &str) -> bool {
        let note = json!({ "state": state, "text": text });
        self.app.dispatch.note_repair(id, index, note)
    }

    fn session(&self, name: &str) -> Option<Session> {
        let snap = self.app.state.snapshot(&self.t.machine)?;
        snap.sessions
            .into_iter()
            .find(|s| s.tmux.as_deref() == Some(name))
    }

    // Every agent on the branch works in the same folder, so one at work is enough to wait.
    fn others_work(&self, name: &str) -> bool {
        let Some(snap) = self.app.state.snapshot(&self.t.machine) else {
            return true;
        };
        snap.sessions.iter().any(|s| {
            s.tmux.as_deref() != Some(name)
                && s.activity == Activity::Active
                && snap.folder_paths.get(&s.folder) == Some(&self.t.path)
        })
    }

    fn idle(&self, name: &str) -> bool {
        self.session(name)
            .is_some_and(|s| s.activity == Activity::Idle && s.stopped.is_none())
            && !self.others_work(name)
    }

    fn id(&self, name: &str) -> String {
        format!("{}:{name}", self.t.machine)
    }

    fn allowed(&self, name: &str) -> Result<(), Wait> {
        match rule(self.app, self.cfg, &self.t.machine, name) {
            Some(Approval::Allow) => Ok(()),
            Some(Approval::Prompt) => Err(Wait::Rules(ASKS_FIRST)),
            Some(Approval::Deny) => Err(Wait::Rules(REFUSES)),
            None => Err(Wait::Short),
        }
    }

    async fn ready(&self, name: &str, own: &Own) -> Result<Ready<'_>, Wait> {
        let Some(s) = self.session(name) else {
            return Err(Wait::Short);
        };
        let rested = self.app.automatic.rested(&self.id(name), self.now);
        if own.busy || s.activity == Activity::Active || self.others_work(name) || !rested {
            return Err(Wait::Short);
        }
        self.allowed(name)?;
        if s.activity == Activity::Blocked {
            return Err(Hold::Asks.into());
        }
        if s.stopped.is_some() {
            return Err(Hold::Stopped.into());
        }
        let Some(m) = self.cfg.machine(&self.t.machine) else {
            return Err(Wait::Short);
        };
        let Some(look) = self.app.sessions.look(m, name, s.pid).await else {
            return Err(Wait::Short);
        };
        look.takes_a_task(&s.agent)?;
        Ok(Ready { m, look })
    }

    // The agent may have pushed since the regular check, and then this failure is old news.
    async fn still_so(&self, n: &Notice, key: &str) -> Option<Notice> {
        let m = self.cfg.machine(&self.t.machine)?;
        let pull = self
            .app
            .pulls
            .fresh(self.cfg, self.secrets, m, self.t)
            .await;
        let now = pull.and_then(|pull| {
            let change = trouble(&pull)?;
            Some(Notice {
                session: n.session.clone(),
                ..self.notice(pull, change)
            })
        });
        let same = now.filter(|now| now.key() == key);
        if same.is_none() {
            self.app.pulls.ask_soon(&self.t.key());
        }
        same
    }

    async fn base_checks(&self, base: &str) -> Option<BaseChecks> {
        let m = self.cfg.machine(&self.t.machine)?;
        self.app
            .pulls
            .base_checks(self.cfg, self.secrets, m, self.t, base)
            .await
    }

    // The failed checks that fail on the newest commit of the base branch too.
    async fn shared(&self, n: &Notice) -> Vec<String> {
        let failed = failed_checks(n);
        if failed.is_empty() {
            return Vec::new();
        }
        let base = self.base_checks(&n.pull.base).await;
        base.map(|base| base.shares(failed)).unwrap_or_default()
    }

    async fn repair(&self, n: &Notice, key: &str, own: &Own) -> Option<chrono::Duration> {
        let ready = match self.ready(&n.session, own).await {
            Ok(ready) => ready,
            Err(wait) => {
                return self
                    .held(n, key, wait, "Yardbell has not sent this yet")
                    .await
            }
        };
        let Some(n) = self.still_so(n, key).await else {
            return Some(LOOK_AGAIN);
        };
        let shared = self.shared(&n).await;
        if fails_as_a_whole(&n, &shared) {
            return self.wait_for_base(&n, key, shared).await;
        }
        let Some((id, index, card)) = self.card_with_log(&n, key).await else {
            return Some(LOOK_AGAIN);
        };
        let mut words = text(&card, "instruction").to_string();
        if !shared.is_empty() {
            words = leaving_out(&words, &shared, &n.pull.base);
        }
        if self.app.dispatch.pull_claim(&id, index).is_err() {
            self.app.automatic.leave(&n.pull.url, key);
            return None;
        }
        let automatic = &self.app.automatic;
        let (tries, typed) = match automatic.repairing(&n.pull.url, key) {
            Ok(tries) => (tries, self.type_in(&ready, &n.session, &words).await),
            Err(e) => (0, Typed::No(e)),
        };
        if let Typed::No(why) = &typed {
            tracing::debug!(pull = %n.pull.url, "a repair waits: {why}");
            automatic.not_repaired(&n.pull.url, key);
            let _ = self.app.dispatch.pull_sent(&id, index, None);
            return Some(LOOK_AGAIN);
        }
        let named = named(&n);
        let (why, asks) = match &n.change {
            Change::Conflicted => (
                format!("{} has a conflict", noun(&n.pull)),
                format!("settle the conflict of {named}"),
            ),
            _ => (
                format!("CI failed on {}", noun(&n.pull)),
                format!("repair {named}"),
            ),
        };
        let note = json!({
            "state": "sent",
            "text": format!("Yardbell sent this to the session ({tries} of {MOST_REPAIRS})"),
            "tries": tries,
        });
        let sent = self.show(&n, (&id, index), &words, &why, typed, note);
        self.log_sent(&n, &id, "repair", &asks, sent);
        None
    }

    async fn wait_for_base(
        &self,
        n: &Notice,
        key: &str,
        checks: Vec<String>,
    ) -> Option<chrono::Duration> {
        let waiting = Waiting {
            key: key.to_string(),
            base: n.pull.base.clone(),
            checks,
        };
        self.note(n, key, "waits", &waits_for(&waiting)).await;
        let of = PullNote::at(&n.pull.url).map_or_else(String::new, |p| format!(" of {}", p.repo));
        let text = format!(
            "Checks fail on {}{of}, so repairs wait until they pass",
            waiting.base
        );
        let entry = Entry::by(Who::Yardbell, "main.red", text)
            .machine(&self.t.machine)
            .outside(both(&waiting.checks));
        self.app.journal.record(entry);
        self.app.automatic.wait_for(&n.pull.url, waiting);
        Some(self.base_again())
    }

    fn base_again(&self) -> chrono::Duration {
        chrono::Duration::seconds(self.cfg.pull_requests.poll_seconds as i64)
    }

    async fn go_on(&self, n: &Notice, waiting: &Waiting, own: &Own) -> Option<chrono::Duration> {
        let (key, base) = (waiting.key.as_str(), waiting.base.as_str());
        let checks = self.base_checks(base).await;
        if !checks.is_some_and(|b| b.passes(&waiting.checks)) {
            self.note(n, key, "waits", &waits_for(waiting)).await;
            return Some(self.base_again());
        }
        let ready = match self.ready(&n.session, own).await {
            Ok(ready) => ready,
            Err(wait) => {
                let said =
                    format!("{base} passes again, but Yardbell has not told the session yet");
                return self.held(n, key, wait, &said).await;
            }
        };
        let Some(n) = self.still_so(n, key).await else {
            return Some(LOOK_AGAIN);
        };
        let Some((id, index, _)) = self.card(&n, key).await else {
            return Some(LOOK_AGAIN);
        };
        if self.app.dispatch.pull_claim(&id, index).is_err() {
            self.app.automatic.leave(&n.pull.url, key);
            return None;
        }
        let words = go_on_words(waiting);
        let automatic = &self.app.automatic;
        let typed = match automatic.going_on(&n.pull.url, key) {
            Ok(()) => self.type_in(&ready, &n.session, &words).await,
            Err(e) => Typed::No(e),
        };
        if let Typed::No(why) = &typed {
            tracing::debug!(pull = %n.pull.url, "the session is not told yet: {why}");
            automatic.wait_for(&n.pull.url, waiting.clone());
            let _ = self.app.dispatch.pull_sent(&id, index, None);
            return Some(LOOK_AGAIN);
        }
        let note = json!({
            "state": "resumed",
            "text": format!("{base} passes again. Yardbell told the session to take it in"),
        });
        let why = format!("{base} passes again");
        let sent = self.show(&n, (&id, index), &words, &why, typed, note);
        let asks = format!("take in {base}, which passes again");
        self.log_sent(&n, &id, "message", &asks, sent);
        None
    }

    async fn type_in(&self, ready: &Ready<'_>, name: &str, words: &str) -> Typed {
        let own = self.app.dispatch.own(&self.t.machine, name);
        if self.app.stop.is_on() || own.is_none_or(|own| own.busy) {
            return Typed::No("Yardbell stopped or Dispatch is answering".into());
        }
        let now = self.now.max(Local::now());
        if let Err(e) = self.app.automatic.typing(&self.id(name), now) {
            return Typed::No(e);
        }
        let sessions = &self.app.sessions;
        match sessions
            .send_as_seen(ready.m, name, words, &ready.look, true)
            .await
        {
            Ok(true) => Typed::Yes,
            Ok(false) => Typed::No("the session changed since the look".into()),
            Err(e) => Typed::Failed(e),
        }
    }

    // A message that failed may have arrived all the same, so it is not typed again. The card
    // offers it to the person.
    fn show(
        &self,
        n: &Notice,
        (id, index): (&str, usize),
        words: &str,
        why: &str,
        typed: Typed,
        note: Value,
    ) -> Result<(), String> {
        let dispatch = &self.app.dispatch;
        let outcome = match typed {
            Typed::Failed(e) => Err(e),
            _ => Ok(json!({ "sent": true })),
        };
        let input = json!({ "machine": self.t.machine, "name": n.session, "text": words });
        let why = format!("Sent by Yardbell because {why}");
        let step = dispatch.record_sent(id, input, &why, &outcome);
        let step = step.as_deref().filter(|_| outcome.is_ok());
        let _ = dispatch.pull_sent(id, index, step);
        match &outcome {
            Ok(_) => {
                dispatch.note_repair(id, index, note);
            }
            Err(e) => {
                tracing::warn!(machine = %self.t.machine, session = %n.session, "a repair was not sent: {e}");
                self.app.automatic.not_sent(&n.pull.url, &n.key());
                self.say(
                    id,
                    index,
                    "failed",
                    "Yardbell could not send this. You can send it",
                );
            }
        }
        self.app.recheck(&self.t.machine);
        self.app.state.touch();
        outcome.map(|_| ())
    }

    fn entry(&self, n: &Notice, conversation: &str, what: &str, text: String) -> Entry {
        let checks: Vec<String> = failed_checks(n).iter().map(|c| c.name.clone()).collect();
        Entry::by(Who::Yardbell, what, text)
            .session(&self.t.machine, &n.session)
            .conversation(conversation)
            .pull_at(&n.pull.url)
            .outside(both(&checks))
    }

    fn log_sent(&self, n: &Notice, id: &str, kind: &str, asks: &str, sent: Result<(), String>) {
        let to = format!("{} on {}", n.session, self.t.machine);
        let entry = match sent {
            Ok(()) => {
                let text = format!("Asked {to} to {asks}");
                self.entry(n, id, &format!("{kind}.sent"), text)
            }
            Err(e) => {
                let text = format!("Could not ask {to} to {asks}");
                self.entry(n, id, &format!("{kind}.failed"), text)
                    .outside(e)
            }
        };
        self.app.journal.record(entry);
    }

    async fn card(&self, n: &Notice, key: &str) -> Option<(String, usize, Value)> {
        let dispatch = &self.app.dispatch;
        if dispatch.pull_card(key).is_none() {
            let pulls = &self.app.pulls;
            pulls.post(self.cfg, self.secrets, dispatch, n).await;
            self.app.state.touch();
        }
        dispatch.pull_card(key)
    }

    // gh has no log of a failed job until every job of its workflow has ended, so a card can be
    // older than its log. None means that the log can still come.
    async fn card_with_log(&self, n: &Notice, key: &str) -> Option<(String, usize, Value)> {
        let has_log = |card: &Value| {
            let checks = card["checks"].as_array();
            checks.is_some_and(|all| all.iter().any(|c| !text(c, "log").is_empty()))
        };
        let (id, index, card) = self.card(n, key).await?;
        if has_log(&card) || !failed_checks(n).iter().any(keeps_log) {
            return Some((id, index, card));
        }
        let pulls = &self.app.pulls;
        let newer = pulls.card_for(self.cfg, self.secrets, n).await;
        if let Some(newer) = newer.filter(has_log) {
            let card = self.app.dispatch.renew_pull(&id, index, &newer).ok()?;
            return Some((id, index, card));
        }
        let posted = DateTime::parse_from_rfc3339(text(&card, "at"));
        let new = posted.is_ok_and(|at| self.now.signed_duration_since(at) < LOG_WAIT);
        (!new).then_some((id, index, card))
    }

    async fn note(&self, n: &Notice, key: &str, state: &str, said: &str) -> Option<String> {
        let (id, index, _) = self.card(n, key).await?;
        if self.say(&id, index, state, said) {
            self.app.state.touch();
        }
        self.app.automatic.noted(&n.pull.url, key);
        Some(id)
    }

    async fn held(
        &self,
        n: &Notice,
        key: &str,
        wait: Wait,
        said: &str,
    ) -> Option<chrono::Duration> {
        let said = match wait {
            Wait::Long(why) => format!("{said}: {why}"),
            Wait::Rules(why) => format!("Yardbell did not send this, because {why}"),
            Wait::Short => {
                let card = self.app.dispatch.pull_card(key);
                if card.is_some_and(|(_, _, c)| c["repair"]["state"] == "held") {
                    take_back(self.app, key);
                }
                return None;
            }
        };
        self.note(n, key, "held", &said).await;
        Some(LOOK_AGAIN)
    }

    async fn give_up(&self, n: &Notice, key: &str) -> Option<chrono::Duration> {
        let Some(n) = self.still_so(n, key).await else {
            return Some(LOOK_AGAIN);
        };
        let automatic = &self.app.automatic;
        if !automatic.went_on(&n.pull.url, key) {
            let shared = self.shared(&n).await;
            if fails_as_a_whole(&n, &shared) {
                return self.wait_for_base(&n, key, shared).await;
            }
        }
        let said = match automatic.tries(&n.pull.url) {
            0 => format!("The newest {} did not fix it", n.pull.base),
            1 => "The repair did not fix it".to_string(),
            _ => "Two repairs did not fix it".to_string(),
        };
        let first = automatic.give_up(&n.pull.url, key);
        let card = self
            .note(&n, key, "needs_you", &format!("{said}. It needs you"))
            .await;
        if first {
            let named = named(&n);
            let text = format!(
                "{}{} needs you. {said}",
                named[..1].to_uppercase(),
                &named[1..]
            );
            let at = card.as_deref().unwrap_or_default();
            let entry = self.entry(&n, at, "repair.gave_up", text);
            self.app.journal.record(entry);
        }
        let rings = match n.change {
            Change::Conflicted => self.cfg.phone_notifications.pull_conflicts,
            _ => self.cfg.phone_notifications.pull_ci_failed,
        };
        if !first || !rings {
            return None;
        }
        let at = card.map_or("/".to_string(), |id| format!("/dispatch?c={id}"));
        self.app.phone.inbox.add(&[Push {
            title: format!("{} needs you", titled(&n.pull)),
            message: format!("{said}: {}, on {}", n.pull.title, self.t.machine),
            tags: vec!["warning".into()],
            priority: 4,
            click: crate::phone::base_url(self.cfg).map(|base| format!("{base}{at}")),
        }]);
        None
    }
}

fn named(n: &Notice) -> String {
    PullNote::at(&n.pull.url).map_or_else(|| noun(&n.pull), |p| journal::pulls::named(&p))
}

fn failed_checks(n: &Notice) -> &[Check] {
    match &n.change {
        Change::Failed(checks) => checks,
        _ => &[],
    }
}

fn fails_as_a_whole(n: &Notice, shared: &[String]) -> bool {
    !shared.is_empty() && shared.len() == failed_checks(n).len()
}

fn waits_for(waiting: &Waiting) -> String {
    let base = &waiting.base;
    let fail = match waiting.checks.len() {
        1 => "fails",
        _ => "fail",
    };
    format!(
        "{} {fail} on {base} too. Yardbell goes on when {base} passes",
        both(&waiting.checks)
    )
}

// The sentence goes after those that ask, before any log.
fn leaving_out(words: &str, shared: &[String], base: &str) -> String {
    let (asks, log) = words.split_at(words.find("\n\n").unwrap_or(words.len()));
    let (fail, them) = match shared.len() {
        1 => ("fails", "it"),
        _ => ("fail", "them"),
    };
    format!(
        "{asks} {} {fail} on {base} too, so leave {them} alone.{log}",
        both(shared)
    )
}

fn go_on_words(waiting: &Waiting) -> String {
    let base = &waiting.base;
    format!(
        "The checks on {base} pass again. {} failed there too, so your change was probably not the cause. Take the newest {base} into your branch, run the tests that your change touches, and push.",
        both(&waiting.checks)
    )
}
