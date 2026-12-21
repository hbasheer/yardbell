// What Yardbell sent to sessions without a person asking, and what it still waits for. It is
// written down before anything is typed, so a restart never repeats a message or forgets a count.

use crate::pulls::{Ci, Mergeable, Pull};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MOST_REPAIRS: u32 = 2;
const APART_SECONDS: i64 = 60;
const STANDS_MINUTES: i64 = 10;
const KEEP_DAYS: i64 = 30;
const KEPT_KEYS: usize = 20;

// Checks that fail on the base branch too, so the pull request waits for that branch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub key: String,
    pub base: String,
    pub checks: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Repairs {
    // What had failed when each session came to the pull request, by the session's start.
    #[serde(default)]
    found: BTreeMap<String, String>,
    #[serde(default)]
    handled: Vec<String>,
    #[serde(default)]
    tries: u32,
    #[serde(default)]
    ci_failed: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    passed: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sent: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    idle_since: String,
    #[serde(default)]
    gave_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting: Option<Waiting>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    went_on: String,
    // The card whose words say what comes next, so they can be taken back when it does not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    noted: String,
    #[serde(default)]
    day: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Talk {
    #[serde(default)]
    at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quiet: Option<Quiet>,
}

// A session that stopped moving in its turn: first it is nudged, and then a person is told.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Quiet {
    // When the session was started, so a later one of the same name is another one.
    started: String,
    #[serde(default)]
    nudged: bool,
    // The card that says it is stuck, and the screen it stands on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    card: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    screen: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    // When automatic repairs were switched on: what had failed before that is not theirs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    since: String,
    #[serde(default)]
    pulls: BTreeMap<String, Repairs>,
    #[serde(default)]
    sessions: BTreeMap<String, Talk>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Nudged {
    NotYet,
    Once,
    InVain,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    Nothing,
    Repair,
    GiveUp,
    Wait(Waiting),
}

pub struct Automatic {
    file: PathBuf,
    kept: Mutex<Kept>,
}

fn at(stamp: &str) -> Option<DateTime<Local>> {
    let read = DateTime::parse_from_rfc3339(stamp).ok()?;
    Some(read.with_timezone(&Local))
}

fn apart(last: &str, now: DateTime<Local>) -> bool {
    at(last).is_none_or(|last| now - last >= chrono::Duration::seconds(APART_SECONDS))
}

fn day(now: DateTime<Local>) -> String {
    now.format("%Y-%m-%d").to_string()
}

impl Repairs {
    // No checks at all is a pass only when none had failed: right after a push the new checks
    // are not there yet.
    fn passes(&self, pull: &Pull) -> bool {
        let green = match pull.ci {
            Ci::Passing => true,
            Ci::None => !self.ci_failed,
            Ci::Pending | Ci::Failing => false,
        };
        green && pull.mergeable != Mergeable::Conflicting
    }

    fn handle(&mut self, key: &str) {
        if !self.handled.iter().any(|k| k == key) {
            self.handled.push(key.to_string());
        }
        let extra = self.handled.len().saturating_sub(KEPT_KEYS);
        self.handled.drain(..extra);
        self.ci_failed |= key.starts_with("ci:");
    }
}

impl Automatic {
    pub fn load(file: PathBuf) -> Automatic {
        let kept = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Automatic {
            file,
            kept: Mutex::new(kept),
        }
    }

    // What cannot be written down did not happen: the change is taken back, and the caller must
    // not type anything.
    fn edit<T>(&self, change: impl FnOnce(&mut Kept) -> T) -> Result<T, String> {
        let mut kept = self.kept.lock().expect("automatic lock");
        let before = kept.clone();
        let out = change(&mut kept);
        if *kept == before {
            return Ok(out);
        }
        let bytes = serde_json::to_vec(&*kept).map_err(|e| e.to_string())?;
        if let Err(e) = crate::dispatch::write_private(&self.file, &bytes) {
            *kept = before;
            return Err(format!("cannot save {}: {e}", self.file.display()));
        }
        Ok(out)
    }

    fn note<T: Default>(&self, change: impl FnOnce(&mut Kept) -> T) -> T {
        self.edit(change).unwrap_or_else(|e| {
            tracing::warn!("{e}");
            T::default()
        })
    }

    pub fn repairs_on(&self, now: DateTime<Local>) -> bool {
        let oldest = day(now - chrono::Duration::days(KEEP_DAYS));
        let on = self.edit(|kept| {
            if kept.since.is_empty() {
                kept.since = now.to_rfc3339();
            }
            kept.pulls.retain(|_, r| r.day >= oldest);
        });
        on.is_ok()
    }

    pub fn repairs_off(&self) {
        self.note(|kept| {
            kept.since.clear();
            kept.pulls.clear();
        });
    }

    // What has failed when a session comes to a pull request that was there before it is not its
    // doing, and the session may have come for something else.
    pub fn meets(&self, pull: &Pull, key: Option<&str>, started: &str) {
        self.note(|kept| {
            let opened = at(&pull.created);
            let ours = opened > at(&kept.since) && opened > at(started);
            let r = kept.pulls.entry(pull.url.clone()).or_default();
            let failed = key.filter(|_| !ours).unwrap_or_default().to_string();
            r.found.entry(started.to_string()).or_insert(failed);
            while r.found.len() > KEPT_KEYS {
                r.found.pop_first();
            }
        });
    }

    // What the session that started then is told about a pull request as it stands, where `key`
    // names its failure, if any.
    pub fn next(
        &self,
        pull: &Pull,
        key: Option<&str>,
        started: &str,
        now: DateTime<Local>,
    ) -> Next {
        let next = self.edit(|kept| {
            let r = kept.pulls.entry(pull.url.clone()).or_default();
            r.day = day(now);
            let Some(key) = key else {
                if r.passes(pull) {
                    r.passed.clone_from(&pull.head);
                    r.waiting = None;
                }
                return Next::Nothing;
            };
            if let Some(waiting) = r.waiting.as_ref().filter(|w| w.key == key) {
                return Next::Wait(waiting.clone());
            }
            let before = r.found.get(started).is_none_or(|k| k == key);
            if before || r.handled.iter().any(|k| k == key) {
                return Next::Nothing;
            }
            let passed_before = r.passed != pull.head || key.starts_with("conflict:");
            if !r.passed.is_empty() && passed_before {
                *r = Repairs {
                    found: std::mem::take(&mut r.found),
                    handled: std::mem::take(&mut r.handled),
                    noted: std::mem::take(&mut r.noted),
                    day: std::mem::take(&mut r.day),
                    ..Repairs::default()
                };
            }
            r.waiting = None;
            match r.tries < MOST_REPAIRS {
                true => Next::Repair,
                false => Next::GiveUp,
            }
        });
        next.unwrap_or(Next::Nothing)
    }

    // The failure is someone else's: the person sent it, or it cannot be sent.
    pub fn leave(&self, url: &str, key: &str) {
        self.note(|kept| kept.pulls.entry(url.into()).or_default().handle(key));
    }

    // Counts a repair that is about to be typed, and says which try it is.
    pub fn repairing(&self, url: &str, key: &str) -> Result<u32, String> {
        self.edit(|kept| {
            let r = kept.pulls.entry(url.into()).or_default();
            r.handle(key);
            r.tries += 1;
            r.sent = key.to_string();
            r.idle_since.clear();
            r.gave_up = false;
            r.tries
        })
    }

    // Nothing was typed after all, so it counts for nothing and can be tried again.
    pub fn not_repaired(&self, url: &str, key: &str) {
        self.not_sent(url, key);
        self.note(|kept| {
            let r = kept.pulls.entry(url.into()).or_default();
            r.handled.retain(|k| k != key);
            r.tries = r.tries.saturating_sub(1);
        });
    }

    // It may have reached the session all the same, so it is not typed again, and nobody is told
    // that it did not help.
    pub fn not_sent(&self, url: &str, key: &str) {
        self.note(|kept| {
            let r = kept.pulls.entry(url.into()).or_default();
            if r.sent == key {
                r.sent.clear();
            }
        });
    }

    pub fn wait_for(&self, url: &str, waiting: Waiting) {
        self.note(|kept| {
            let r = kept.pulls.entry(url.into()).or_default();
            r.handle(&waiting.key);
            r.waiting = Some(waiting);
        });
    }

    // The wait ends with a message that is about to be typed. It is no repair, so it is not
    // counted, but what comes of it is watched like one.
    pub fn going_on(&self, url: &str, key: &str) -> Result<(), String> {
        self.edit(|kept| {
            let r = kept.pulls.entry(url.into()).or_default();
            r.waiting = None;
            r.went_on = key.to_string();
            r.sent = key.to_string();
            r.idle_since.clear();
            r.gave_up = false;
        })
    }

    // One failure waits for the base branch once, however often that one fails and passes again.
    pub fn went_on(&self, url: &str, key: &str) -> bool {
        let kept = self.kept.lock().expect("automatic lock");
        kept.pulls.get(url).is_some_and(|r| r.went_on == key)
    }

    // Whether a failure still stands ten minutes after the session was done with the message
    // about it. Tells so once.
    pub fn stands(&self, url: &str, key: &str, idle: bool, now: DateTime<Local>) -> bool {
        self.note(|kept| {
            let Some(r) = kept.pulls.get_mut(url) else {
                return false;
            };
            if r.sent != key || r.gave_up || !idle {
                r.idle_since.clear();
                return false;
            }
            let Some(since) = at(&r.idle_since) else {
                r.idle_since = now.to_rfc3339();
                return false;
            };
            now - since >= chrono::Duration::minutes(STANDS_MINUTES)
        })
    }

    pub fn tries(&self, url: &str) -> u32 {
        let kept = self.kept.lock().expect("automatic lock");
        kept.pulls.get(url).map_or(0, |r| r.tries)
    }

    // True the first time, so a person is told once and not for every commit after that.
    pub fn give_up(&self, url: &str, key: &str) -> bool {
        self.note(|kept| {
            let r = kept.pulls.entry(url.into()).or_default();
            r.handle(key);
            !std::mem::replace(&mut r.gave_up, true)
        })
    }

    pub fn noted(&self, url: &str, key: &str) {
        self.note(|kept| kept.pulls.entry(url.into()).or_default().noted = key.to_string());
    }

    // The cards that say what comes next, with their pull requests.
    pub fn promises(&self) -> Vec<(String, String)> {
        let kept = self.kept.lock().expect("automatic lock");
        let noted = kept.pulls.iter().filter(|(_, r)| !r.noted.is_empty());
        noted
            .map(|(url, r)| (url.clone(), r.noted.clone()))
            .collect()
    }

    // The card that still says what comes next, although its failure is not the current one.
    pub fn outdated(&self, url: &str, key: Option<&str>) -> Option<String> {
        self.note(|kept| {
            let r = kept.pulls.get_mut(url)?;
            let old = !r.noted.is_empty() && Some(r.noted.as_str()) != key;
            old.then(|| std::mem::take(&mut r.noted))
        })
    }

    // Two messages to one session keep a minute between them, whichever rule sends them.
    pub fn rested(&self, session: &str, now: DateTime<Local>) -> bool {
        let kept = self.kept.lock().expect("automatic lock");
        let last = kept.sessions.get(session);
        last.is_none_or(|talk| apart(&talk.at, now))
    }

    // Claims the next minute of a session for one message, just before it is typed.
    pub fn typing(&self, session: &str, now: DateTime<Local>) -> Result<(), String> {
        let oldest = now - chrono::Duration::days(KEEP_DAYS);
        let claimed = self.edit(|kept| {
            kept.sessions
                .retain(|_, t| at(&t.at) > Some(oldest) || t.quiet.is_some());
            let talk = kept.sessions.entry(session.into()).or_default();
            let rested = apart(&talk.at, now);
            if rested {
                talk.at = now.to_rfc3339();
            }
            rested
        })?;
        match claimed {
            true => Ok(()),
            false => Err("a message went there less than a minute ago".into()),
        }
    }

    // How far it went with a session that does not move, since its last turn ended.
    pub fn nudged(&self, session: &str, started: &str) -> Nudged {
        let kept = self.kept.lock().expect("automatic lock");
        let talk = kept.sessions.get(session);
        let quiet = talk.and_then(|t| t.quiet.as_ref());
        match quiet.filter(|q| q.started == started) {
            Some(q) if !q.card.is_empty() => Nudged::InVain,
            Some(q) if q.nudged => Nudged::Once,
            _ => Nudged::NotYet,
        }
    }

    pub fn nudge(&self, session: &str, started: &str) -> Result<(), String> {
        self.edit(|kept| {
            let talk = kept.sessions.entry(session.into()).or_default();
            talk.quiet = Some(Quiet {
                started: started.into(),
                nudged: true,
                ..Quiet::default()
            });
        })
    }

    // The nudge was not typed after all.
    pub fn not_nudged(&self, session: &str) {
        self.note(|kept| {
            if let Some(talk) = kept.sessions.get_mut(session) {
                talk.quiet = None;
            }
        });
    }

    // Noted before the card is posted, so a restart posts no second one.
    pub fn stuck(
        &self,
        session: &str,
        started: &str,
        card: &str,
        screen: &str,
    ) -> Result<(), String> {
        self.edit(|kept| {
            let talk = kept.sessions.entry(session.into()).or_default();
            let quiet = talk.quiet.take().filter(|q| q.started == started);
            talk.quiet = Some(Quiet {
                started: started.into(),
                nudged: quiet.is_some_and(|q| q.nudged),
                card: card.into(),
                screen: screen.into(),
            });
        })
    }

    pub fn stuck_now(&self) -> Vec<(String, String)> {
        let kept = self.kept.lock().expect("automatic lock");
        let cards = kept.sessions.iter().filter_map(|(session, talk)| {
            let card = &talk.quiet.as_ref()?.card;
            (!card.is_empty()).then(|| (session.clone(), card.clone()))
        });
        cards.collect()
    }

    // The card of a session that was stuck on another screen than this one. A nudge still
    // counts, so if it stops again a person is told at once.
    pub fn moves(&self, session: &str, screen: &str) -> Option<String> {
        self.note(|kept| {
            let quiet = kept.sessions.get_mut(session)?.quiet.as_mut()?;
            let moved = !quiet.card.is_empty() && quiet.screen != screen;
            moved.then(|| std::mem::take(&mut quiet.card))
        })
    }

    // Its turn is over or it is gone, so what comes next starts anew. Returns its stuck card.
    pub fn settles(&self, session: &str) -> Option<String> {
        self.note(|kept| {
            let quiet = kept.sessions.get_mut(session)?.quiet.take()?;
            (!quiet.card.is_empty()).then_some(quiet.card)
        })
    }

    // The sessions that were nudged or are stuck.
    pub fn quiet(&self) -> Vec<String> {
        let kept = self.kept.lock().expect("automatic lock");
        let quiet = kept.sessions.iter().filter(|(_, t)| t.quiet.is_some());
        quiet.map(|(id, _)| id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn noon(minute: i64) -> DateTime<Local> {
        let noon = Local.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap();
        noon + chrono::Duration::minutes(minute)
    }

    fn pull(head: &str, ci: Ci, mergeable: Mergeable) -> Pull {
        Pull {
            forge: "github".into(),
            number: 12,
            url: "u".into(),
            title: "Fix the redirect".into(),
            state: "open".into(),
            draft: false,
            review: String::new(),
            ci,
            failed: Vec::new(),
            head: head.into(),
            author: "hb".into(),
            notes: Vec::new(),
            created: noon(1).to_rfc3339(),
            approvers: Vec::new(),
            asking: Vec::new(),
            resolved: Vec::new(),
            unsettled: Vec::new(),
            base: "main".into(),
            mergeable,
        }
    }

    struct Rig {
        dir: tempfile::TempDir,
        auto: Automatic,
    }

    impl Rig {
        fn new() -> Rig {
            let dir = tempfile::tempdir().unwrap();
            let auto = Automatic::load(dir.path().join("automatic.json"));
            assert!(auto.repairs_on(noon(0)));
            Rig { dir, auto }
        }

        fn restart(&mut self) {
            self.auto = Automatic::load(self.dir.path().join("automatic.json"));
        }

        // The session started when the pull request was not there yet.
        fn told(&self, pull: &Pull, key: Option<&str>) -> Next {
            let started = noon(0).to_rfc3339();
            self.auto.meets(pull, key, &started);
            self.auto.next(pull, key, &started, noon(5))
        }

        fn fails(&self, head: &str) -> Next {
            let failing = pull(head, Ci::Failing, Mergeable::Clean);
            self.told(&failing, Some(&format!("ci:u:{head}")))
        }

        fn conflicts(&self, head: &str) -> Next {
            let stuck = pull(head, Ci::Passing, Mergeable::Conflicting);
            self.told(&stuck, Some(&format!("conflict:u:{head}")))
        }

        fn is(&self, head: &str, ci: Ci) {
            let now = pull(head, ci, Mergeable::Clean);
            assert_eq!(self.told(&now, None), Next::Nothing);
        }

        fn repairs(&self, key: &str) -> u32 {
            self.auto.repairing("u", key).unwrap()
        }
    }

    #[test]
    fn two_repairs_in_a_row_and_then_it_gives_up() {
        let mut r = Rig::new();
        assert_eq!(r.fails("a"), Next::Repair);
        assert_eq!(r.repairs("ci:u:a"), 1);
        assert_eq!(r.fails("a"), Next::Nothing, "the same failure");
        r.restart();
        assert_eq!(r.fails("a"), Next::Nothing, "also after a restart");
        r.is("b", Ci::Pending);
        assert_eq!(r.fails("b"), Next::Repair, "a new commit that fails");
        assert_eq!(r.repairs("ci:u:b"), 2);
        r.restart();
        assert_eq!(r.fails("c"), Next::GiveUp, "the count outlives a restart");
        assert!(r.auto.give_up("u", "ci:u:c"));
        assert_eq!(r.fails("c"), Next::Nothing);
        assert_eq!(r.fails("d"), Next::GiveUp);
        assert!(!r.auto.give_up("u", "ci:u:d"), "the person is told once");
    }

    #[test]
    fn a_pass_starts_the_count_again() {
        let r = Rig::new();
        for head in ["a", "b"] {
            assert_eq!(r.fails(head), Next::Repair);
            r.repairs(&format!("ci:u:{head}"));
        }
        r.is("c", Ci::Passing);
        assert_eq!(r.fails("d"), Next::Repair);
        assert_eq!(r.repairs("ci:u:d"), 1);
    }

    #[test]
    fn checks_that_are_not_there_yet_are_no_pass() {
        let r = Rig::new();
        r.fails("a");
        r.repairs("ci:u:a");
        r.is("b", Ci::None);
        r.fails("b");
        assert_eq!(
            r.repairs("ci:u:b"),
            2,
            "the push had no checks for a moment"
        );
        r.is("c", Ci::Passing);
        assert_eq!(
            r.fails("c"),
            Next::GiveUp,
            "the first check of a commit passed and the next one failed"
        );
    }

    #[test]
    fn a_conflict_counts_with_the_checks_and_ends_without_any() {
        let r = Rig::new();
        assert_eq!(r.conflicts("a"), Next::Repair);
        assert_eq!(r.repairs("conflict:u:a"), 1);
        r.is("b", Ci::None);
        assert_eq!(r.conflicts("b"), Next::Repair, "main moved on again");
        assert_eq!(r.repairs("conflict:u:b"), 1, "no checks and no conflict");
        assert_eq!(r.fails("c"), Next::Repair);
        assert_eq!(r.repairs("ci:u:c"), 2, "the pull request is still not fine");
    }

    #[test]
    fn what_failed_before_it_was_switched_on_is_left_alone() {
        let r = Rig::new();
        let mut old = pull("a", Ci::Failing, Mergeable::Clean);
        for created in [noon(-30).to_rfc3339(), String::new()] {
            old.created = created;
            old.url = format!("old{}", old.created);
            assert_eq!(r.told(&old, Some("ci:u:a")), Next::Nothing);
            assert_eq!(r.told(&old, Some("ci:u:b")), Next::Repair);
        }
        assert_eq!(r.fails("a"), Next::Repair, "opened after that");
        r.auto.repairs_off();
        r.auto.repairs_on(noon(60));
        assert_eq!(r.fails("a"), Next::Nothing, "switched off and on again");
    }

    #[test]
    fn what_had_failed_when_a_session_came_is_not_its_to_repair() {
        let r = Rig::new();
        let (first, later) = (noon(0).to_rfc3339(), noon(3).to_rfc3339());
        assert_eq!(r.fails("a"), Next::Repair, "the session that opened it");
        let failing = pull("a", Ci::Failing, Mergeable::Clean);
        let next = |key, started: &str| r.auto.next(&failing, Some(key), started, noon(5));
        r.auto.meets(&failing, Some("ci:u:a"), &later);
        assert_eq!(next("ci:u:a", &later), Next::Nothing);
        assert_eq!(next("ci:u:a", &first), Next::Repair);
        assert_eq!(next("ci:u:b", &later), Next::Repair, "a commit after that");
        assert_eq!(next("ci:u:b", "unknown"), Next::Nothing);
    }

    #[test]
    fn a_message_that_was_not_typed_counts_for_nothing() {
        let r = Rig::new();
        r.fails("a");
        r.repairs("ci:u:a");
        r.auto.not_repaired("u", "ci:u:a");
        assert_eq!(r.fails("a"), Next::Repair);
        assert_eq!(r.repairs("ci:u:a"), 1);
    }

    #[test]
    fn a_failure_the_person_sent_is_not_sent_again() {
        let r = Rig::new();
        r.fails("a");
        r.auto.leave("u", "ci:u:a");
        assert_eq!(r.fails("a"), Next::Nothing);
        assert_eq!(r.fails("b"), Next::Repair);
        assert_eq!(r.repairs("ci:u:b"), 1, "theirs is not one of the two");
    }

    #[test]
    fn a_message_that_may_not_have_arrived_is_not_sent_again() {
        let r = Rig::new();
        r.fails("a");
        r.repairs("ci:u:a");
        r.auto.not_sent("u", "ci:u:a");
        assert_eq!(r.fails("a"), Next::Nothing);
        let stands = |minute| r.auto.stands("u", "ci:u:a", true, noon(minute));
        assert!(
            !stands(5) && !stands(60),
            "nobody is told that it did not help"
        );
    }

    #[test]
    fn a_wait_for_main_lasts_until_it_goes_on_or_a_newer_commit_fails() {
        let mut r = Rig::new();
        let waiting = Waiting {
            key: "ci:u:a".into(),
            base: "main".into(),
            checks: vec!["CI / lint".into()],
        };
        r.fails("a");
        r.auto.wait_for("u", waiting.clone());
        r.restart();
        assert_eq!(r.fails("a"), Next::Wait(waiting.clone()));
        assert!(!r.auto.went_on("u", "ci:u:a"));
        r.auto.going_on("u", "ci:u:a").unwrap();
        assert!(r.auto.went_on("u", "ci:u:a"));
        assert_eq!(r.fails("a"), Next::Nothing);
        assert_eq!(r.auto.tries("u"), 0, "that message is no repair");

        r.auto.wait_for("u", waiting.clone());
        assert_eq!(r.fails("b"), Next::Repair);
        assert_eq!(r.fails("a"), Next::Nothing, "the older wait is over");

        r.auto.wait_for("u", waiting);
        r.is("a", Ci::Passing);
        assert_eq!(r.fails("a"), Next::Nothing, "it passed by itself");
    }

    #[test]
    fn a_failure_that_stands_after_ten_idle_minutes_is_told_once() {
        let r = Rig::new();
        r.fails("a");
        let stands = |idle, minute| r.auto.stands("u", "ci:u:a", idle, noon(minute));
        assert!(!stands(true, 10), "nothing was sent about it");
        r.repairs("ci:u:a");
        assert!(!stands(false, 11));
        assert!(!stands(true, 12));
        assert!(!stands(true, 21));
        assert!(!stands(false, 22), "it works on it again");
        assert!(!stands(true, 23));
        assert!(stands(true, 33));
        assert!(r.auto.give_up("u", "ci:u:a"));
        assert!(!stands(true, 60));
        r.fails("b");
        assert_eq!(r.repairs("ci:u:b"), 2, "a new commit is tried once more");
    }

    #[test]
    fn a_card_is_outdated_when_its_failure_is_not_the_current_one() {
        let r = Rig::new();
        assert_eq!(r.auto.outdated("u", None), None);
        r.auto.noted("u", "ci:u:a");
        assert_eq!(r.auto.promises(), [("u".into(), "ci:u:a".into())]);
        assert_eq!(r.auto.outdated("u", Some("ci:u:a")), None);
        assert_eq!(r.auto.outdated("u", Some("ci:u:b")), Some("ci:u:a".into()));
        assert_eq!(r.auto.outdated("u", Some("ci:u:b")), None, "once");
    }

    #[test]
    fn two_messages_to_one_session_keep_a_minute_between_them() {
        let mut r = Rig::new();
        let second = |s| noon(5) + chrono::Duration::seconds(s);
        assert!(r.auto.rested("hp:hp-app", second(0)));
        r.auto.typing("hp:hp-app", second(0)).unwrap();
        r.restart();
        assert!(!r.auto.rested("hp:hp-app", second(59)));
        assert!(r.auto.typing("hp:hp-app", second(59)).is_err());
        assert!(r.auto.rested("hp:hp-app", second(60)));
        assert!(r.auto.typing("hp:hp-other", second(1)).is_ok());
        assert!(r.auto.typing("hp:hp-app", second(60)).is_ok());
    }

    #[test]
    fn a_session_is_nudged_once_in_a_turn_and_then_a_person_is_told_once() {
        let mut r = Rig::new();
        let of = |r: &Rig, started: &str| r.auto.nudged("hp:a", started);
        assert_eq!(of(&r, "s1"), Nudged::NotYet);
        r.auto.nudge("hp:a", "s1").unwrap();
        r.restart();
        assert_eq!(of(&r, "s1"), Nudged::Once);
        assert_eq!(of(&r, "s2"), Nudged::NotYet, "another session of that name");
        assert_eq!(r.auto.moves("hp:a", "x"), None, "it is not stuck yet");

        r.auto.stuck("hp:a", "s1", "card", "x").unwrap();
        r.restart();
        assert_eq!(of(&r, "s1"), Nudged::InVain);
        assert_eq!(r.auto.moves("hp:a", "x"), None, "nothing moved");
        assert_eq!(r.auto.moves("hp:a", "y").as_deref(), Some("card"));
        assert_eq!(r.auto.moves("hp:a", "z"), None, "told once");
        assert_eq!(of(&r, "s1"), Nudged::Once, "it can get stuck again");

        r.auto.stuck("hp:a", "s1", "card 2", "z").unwrap();
        assert_eq!(r.auto.quiet(), ["hp:a"]);
        assert_eq!(r.auto.settles("hp:a").as_deref(), Some("card 2"));
        assert_eq!(of(&r, "s1"), Nudged::NotYet, "a new turn starts anew");
        assert!(r.auto.quiet().is_empty());

        r.auto.stuck("hp:b", "s1", "card", "x").unwrap();
        r.auto.moves("hp:b", "y").unwrap();
        assert_eq!(r.auto.nudged("hp:b", "s1"), Nudged::NotYet, "it never was");
    }

    #[test]
    fn a_stuck_session_is_not_forgotten_when_another_one_gets_a_message() {
        let r = Rig::new();
        r.auto.stuck("hp:a", "s1", "card", "x").unwrap();
        r.auto.typing("hp:b", noon(0)).unwrap();
        assert_eq!(r.auto.nudged("hp:a", "s1"), Nudged::InVain);
    }

    #[test]
    fn nothing_is_sent_when_it_cannot_be_written_down() {
        let r = Rig::new();
        r.fails("a");
        let file = r.dir.path().join("automatic.json");
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(r.auto.repairing("u", "ci:u:a").is_err());
        assert!(r.auto.typing("hp:hp-app", noon(5)).is_err());
        assert_eq!(r.auto.tries("u"), 0);
        std::fs::remove_dir(&file).unwrap();
        assert_eq!(r.fails("a"), Next::Repair, "it is tried again later");
    }

    #[test]
    fn a_damaged_file_is_an_empty_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("automatic.json");
        std::fs::write(&file, "{ not json").unwrap();
        let auto = Automatic::load(file);
        auto.repairs_on(noon(0));
        let mut old = pull("a", Ci::Failing, Mergeable::Clean);
        old.created = noon(-5).to_rfc3339();
        let started = noon(-10).to_rfc3339();
        auto.meets(&old, Some("ci:u:a"), &started);
        assert_eq!(
            auto.next(&old, Some("ci:u:a"), &started, noon(1)),
            Next::Nothing,
            "it does not send what it may have sent before"
        );
    }
}
