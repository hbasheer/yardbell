use super::place::{left_by_a_run, unfenced, Seen};
use super::AiWork;
use crate::agent_mode::{
    key_for, may_decide, run_driver, run_key, session_driver, session_key, Driver,
};
use crate::dispatch::Dispatch;
use crate::pipeline::record::Run;
use crate::snapshot::Activity;
use crate::state::SessionView;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Waiting {
        step: String,
        wait: String,
        reason: String,
    },
    Ended {
        state: String,
    },
    Asks {
        screen: String,
    },
    Stopped {
        why: String,
    },
    Finished,
    Answered {
        question: String,
        answer: String,
    },
    Dismissed {
        question: String,
    },
    Handed {
        line: String,
    },
    SentBack {
        line: String,
    },
    Decided {
        step: String,
        decision: String,
    },
    Picked {
        source: String,
        id: String,
        title: String,
        place: String,
        text: String,
        pipelines: Vec<String>,
    },
    Unplaced {
        id: String,
        title: String,
        text: String,
        projects: Vec<String>,
    },
}

fn listed_or_none(names: &[String]) -> String {
    match names {
        [] => "none".into(),
        names => names.join(", "),
    }
}

impl Event {
    fn is_the_persons(&self) -> bool {
        matches!(
            self,
            Event::Answered { .. }
                | Event::Dismissed { .. }
                | Event::SentBack { .. }
                | Event::Decided { .. }
        )
    }

    fn words(&self) -> String {
        match self {
            Event::Waiting { step, wait, reason } => {
                format!("The run waits at {step} ({wait}): {reason}")
            }
            Event::Ended { state } => format!("The run ended: {state}."),
            Event::Asks { screen } => format!("The session asks:\n{screen}"),
            Event::Stopped { why } => format!("The session stopped: {why}."),
            Event::Finished => "The session finished and is idle.".into(),
            Event::Answered { question, answer } => {
                format!("The person answered \"{question}\": {answer}")
            }
            Event::Dismissed { question } => format!(
                "The person will not answer \"{question}\" and asked not to be asked about it again. \
Go on within your line without it, or call hand_back."
            ),
            Event::Handed { line } if line.is_empty() => "The person handed this to you.".into(),
            Event::Handed { line } => format!("The person handed this to you: {line}"),
            Event::SentBack { line } => format!("The person sent it back: {line}"),
            Event::Decided { step, decision } => {
                format!("The person {decision} what you proposed: {step}.")
            }
            Event::Picked {
                source,
                id,
                title,
                place,
                text,
                pipelines,
            } => format!(
                "You took {id}: {title}, from {source}. Its place is {place}.\n\n{text}\n\n\
Start it with run_pipeline giving only the pipeline id, or with start_session in that folder for \
small work, and say why. Pipelines that can work there: {}. If none fits or two fit equally, call \
ask_person.",
                listed_or_none(pipelines)
            ),
            Event::Unplaced {
                id,
                title,
                text,
                projects,
            } => format!(
                "{id}: {title} is a To do item with no project yet.\n\n{text}\n\n\
Propose the project where it belongs with update_todo; the person confirms it on Now. Projects \
where you work: {}. If none fits, call ask_person. Never propose the project Linear tickets go to \
without asking.",
                listed_or_none(projects)
            ),
        }
    }
}

pub fn words(events: &[Event]) -> String {
    let all: Vec<String> = events.iter().map(Event::words).collect();
    all.join("\n\n")
}

pub struct Look<'a> {
    pub seen: &'a Seen<'a>,
    pub screens: &'a HashMap<String, String>,
    pub up: &'a [&'a str],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Queued {
    work: AiWork,
    events: Vec<Event>,
    #[serde(default)]
    order: u64,
    #[serde(default)]
    tries: u32,
    #[serde(default)]
    not_before: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    queued: BTreeMap<String, Queued>,
    #[serde(default)]
    marks: BTreeMap<String, String>,
    #[serde(default)]
    followed: BTreeSet<String>,
    #[serde(default)]
    looked: bool,
    #[serde(default)]
    looked_on: BTreeSet<String>,
    // Taken for a turn that has not ended yet, so a restart or a failed turn does not lose them.
    #[serde(default)]
    told: BTreeMap<String, Queued>,
    // What a session showed when the AI was told it asks, by session, until the AI answers.
    #[serde(default)]
    asked: BTreeMap<String, String>,
}

impl Stored {
    fn next_order(&self) -> u64 {
        self.queued.values().map(|q| q.order + 1).max().unwrap_or(0)
    }

    fn holds_an_answer(&self, key: &str) -> bool {
        self.queued
            .get(key)
            .is_some_and(|q| q.events.iter().any(Event::is_the_persons))
    }

    fn push(&mut self, work: &AiWork, event: Event) {
        let order = self.next_order();
        self.queued
            .entry(work.key.clone())
            .or_insert_with(|| Queued {
                work: work.clone(),
                events: Vec::new(),
                order,
                tries: 0,
                not_before: None,
            })
            .events
            .push(event);
    }

    // A turn that never started puts its events back as they were; one that started and failed
    // counts a try. A turn that keeps failing, as at a usage limit, waits longer each time instead
    // of spending, and keeps its news: an answer of the person's is never thrown away.
    fn put_back(&mut self, key: &str, counted: bool, at: DateTime<Local>) -> bool {
        let Some(mut q) = self.told.remove(key) else {
            return false;
        };
        if counted {
            q.tries += 1;
        }
        if counted && q.tries > MAX_TRIES {
            tracing::warn!(work = %key, tries = q.tries, "the AI's turn keeps failing; it tries again later");
            q.not_before = Some((at + wait_after(q.tries)).to_rfc3339());
        }
        let order = self.next_order();
        let queued = self
            .queued
            .entry(key.to_string())
            .or_insert_with(|| Queued {
                events: Vec::new(),
                order,
                ..q.clone()
            });
        let newer = std::mem::replace(&mut queued.events, q.events);
        queued.events.extend(newer);
        queued.tries = queued.tries.max(q.tries);
        queued.not_before = q.not_before;
        true
    }
}

const MAX_TRIES: u32 = 2;
const FIRST_WAIT: chrono::Duration = chrono::Duration::minutes(5);
const LONGEST_WAIT: chrono::Duration = chrono::Duration::hours(1);

fn wait_after(tries: u32) -> chrono::Duration {
    let doublings = tries.saturating_sub(MAX_TRIES + 1).min(4);
    (FIRST_WAIT * 2i32.pow(doublings)).min(LONGEST_WAIT)
}

fn waits_until_later(q: &Queued, at: DateTime<Local>) -> bool {
    q.not_before
        .as_deref()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .is_some_and(|t| t > at)
}

pub struct Wakes {
    file: PathBuf,
    stored: Mutex<Stored>,
    stuck_at_start: Mutex<Vec<AiWork>>,
}

fn word<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn run_mark(run: &Run) -> String {
    let wait = run
        .waiting
        .as_ref()
        .map(|w| word(w.kind))
        .unwrap_or_default();
    format!("{}:{}:{}:{wait}", word(run.state), run.step, run.step_since)
}

// A blocked session's mark holds what its screen shows, so a new question between two looks is
// still news.
fn session_mark(s: &SessionView, screens: &HashMap<String, String>) -> String {
    let showing = match (s.activity, screens.get(&s.id)) {
        (Activity::Blocked, Some(screen)) => format!("#{}", crate::snapshot::still(screen)),
        _ => String::new(),
    };
    format!(
        "{}{showing}:{}",
        word(s.activity),
        s.stopped.as_deref().unwrap_or_default()
    )
}

fn showing(screen: &str) -> String {
    crate::snapshot::still(screen)
}

fn of_run(run: &Run) -> Option<Event> {
    if !run.state.active() {
        return Some(Event::Ended {
            state: word(run.state),
        });
    }
    let waiting = run.waiting.as_ref().filter(|_| run.waits_for_person())?;
    // What the emergency stop ended waits for the person, even once the stop is cleared.
    if waiting.kind == crate::pipeline::record::WaitKind::Stopped
        && waiting.reason == crate::pipeline::engine::HALTED
    {
        return None;
    }
    let step = match waiting.step.as_str() {
        "" => run.step.clone(),
        step => step.to_string(),
    };
    Some(Event::Waiting {
        step,
        wait: word(waiting.kind),
        reason: waiting.reason.clone(),
    })
}

fn of_session(
    s: &SessionView,
    was: Option<&str>,
    screens: &HashMap<String, String>,
) -> Option<Event> {
    let (was_activity, was_stopped) = was.and_then(|m| m.split_once(':')).unwrap_or_default();
    let (was_activity, was_showing) = was_activity.split_once('#').unwrap_or((was_activity, ""));
    if let Some(why) = s.stopped.as_deref().filter(|why| *why != was_stopped) {
        return Some(Event::Stopped { why: why.into() });
    }
    let screen = screens.get(&s.id);
    let asks_again =
        screen.is_some_and(|screen| !was_showing.is_empty() && was_showing != showing(screen));
    match s.activity {
        Activity::Blocked if was_activity != "blocked" || asks_again => Some(Event::Asks {
            screen: screen.cloned().unwrap_or_default(),
        }),
        Activity::Idle if was_activity == "active" => Some(Event::Finished),
        _ => None,
    }
}

fn follow(followed: &mut BTreeSet<String>, key: &str, driven: bool) {
    if driven {
        followed.insert(key.to_string());
    } else {
        followed.remove(key);
    }
}

fn drives(seen: &Seen, key: &str, driver: Option<Driver>) -> bool {
    driver == Some(Driver::Ai) && !unfenced(seen, key)
}

fn part_of_a_run(seen: &Seen, s: &SessionView, name: &str) -> bool {
    key_for(&s.machine, name, seen.runs).starts_with("run:")
}

// A session of a run that goes on is the run's. One a run left behind follows only a hand of its
// own, so the end of a run the person drove does not give its sessions to the AI.
fn session_drives(seen: &Seen, s: &SessionView, name: &str, key: &str) -> Option<bool> {
    if part_of_a_run(seen, s, name) {
        return None;
    }
    if left_by_a_run(seen, &s.machine, name) {
        return Some(false);
    }
    Some(drives(
        seen,
        key,
        session_driver(seen.cfg, seen.hands, s, seen.runs),
    ))
}

fn listed<'a>(seen: &'a Seen, key: &str) -> Option<&'a SessionView> {
    let (machine, name) = key.strip_prefix("session:")?.split_once(':')?;
    seen.sessions
        .iter()
        .find(|s| s.machine == machine && s.tmux.as_deref() == Some(name))
}

fn active_run<'a>(seen: &'a Seen, key: &str) -> Option<&'a Run> {
    let id = key.strip_prefix("run:")?;
    seen.runs.iter().find(|r| r.id == id && r.state.active())
}

// Work that is over: a run that ended or is gone, a session that a machine that answers no
// longer lists. Runs are always known, so only sessions wait for their machine.
fn gone(look: &Look, key: &str) -> bool {
    if key.starts_with("run:") {
        return active_run(look.seen, key).is_none();
    }
    let Some((machine, _)) = key
        .strip_prefix("session:")
        .and_then(|rest| rest.split_once(':'))
    else {
        return false;
    };
    look.up.contains(&machine) && listed(look.seen, key).is_none()
}

impl Wakes {
    // A turn that was under way when Yardbell stopped never ended, so its news goes again.
    pub fn load(file: PathBuf) -> Wakes {
        let mut stored: Stored = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let keys: Vec<String> = stored.told.keys().cloned().collect();
        let mut stuck = Vec::new();
        for key in keys {
            stored.put_back(&key, true, Local::now());
            if let Some(q) = stored.queued.get(&key).filter(|q| q.tries == MAX_TRIES + 1) {
                stuck.push(q.work.clone());
            }
        }
        Wakes {
            file,
            stored: Mutex::new(stored),
            stuck_at_start: Mutex::new(stuck),
        }
    }

    // A restart counts the turn it cut short as failed, and no turn ends to say the AI gave up,
    // so the next round says it.
    pub fn stuck_at_start(&self) -> Vec<AiWork> {
        std::mem::take(&mut *self.stuck_at_start.lock().expect("wakes lock"))
    }

    pub fn holds_nothing(&self) -> bool {
        let stored = self.stored.lock().expect("wakes lock");
        stored.queued.is_empty() && stored.told.is_empty()
    }

    // With the AI working nowhere nothing is watched, so the look after it works somewhere again
    // only remembers, as after an upgrade, instead of waking it for all that changed meanwhile.
    pub fn rest(&self) {
        self.change(|s| {
            let had = s.looked || !s.marks.is_empty() || !s.looked_on.is_empty();
            s.looked = false;
            s.marks.clear();
            s.looked_on.clear();
            had
        });
    }

    // Kept in memory even when the file cannot be written, so the wake still comes this run.
    fn change(&self, edit: impl FnOnce(&mut Stored) -> bool) {
        let mut stored = self.stored.lock().expect("wakes lock");
        let mut next = stored.clone();
        if !edit(&mut next) {
            return;
        }
        let saved = serde_json::to_vec_pretty(&next)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                crate::dispatch::write_private(&self.file, &bytes).map_err(|e| e.to_string())
            });
        if let Err(e) = saved {
            tracing::warn!(error = %e, "cannot save what wakes the AI");
        }
        *stored = next;
    }

    pub fn push(&self, work: &AiWork, event: Event) {
        self.change(|s| {
            s.push(work, event);
            true
        });
    }

    // Taken work has no run or session yet, so only following it lets its wake through.
    pub fn follow(&self, key: &str) {
        self.change(|s| s.followed.insert(key.to_string()));
    }

    pub fn unfollow(&self, key: &str) {
        self.change(|s| s.followed.remove(key));
    }

    pub fn queued(&self, key: &str) -> Vec<Event> {
        let stored = self.stored.lock().expect("wakes lock");
        stored
            .queued
            .get(key)
            .map(|q| q.events.clone())
            .unwrap_or_default()
    }

    pub fn waits(&self, key: &str) -> bool {
        let stored = self.stored.lock().expect("wakes lock");
        stored.queued.contains_key(key) || stored.told.contains_key(key)
    }

    pub fn put_back(&self, key: &str, failed: bool) -> bool {
        self.put_back_at(key, failed, Local::now())
    }

    // True only for the failure that first passes the tries, so the person is told once.
    pub fn put_back_at(&self, key: &str, failed: bool, at: DateTime<Local>) -> bool {
        let mut stuck = false;
        self.change(|s| {
            let had = s.put_back(key, failed, at);
            stuck = failed && had && s.queued.get(key).is_some_and(|q| q.tries == MAX_TRIES + 1);
            had
        });
        stuck
    }

    pub fn told(&self, key: &str) {
        self.change(|s| s.told.remove(key).is_some());
    }

    // Work the person took over is theirs: what waited for the AI there is no longer its to hear.
    pub fn let_go(&self, key: &str) {
        self.change(|s| {
            let had = s.queued.remove(key).is_some() | s.told.remove(key).is_some();
            had | s.asked.remove(key).is_some() | s.followed.remove(key)
        });
    }

    pub fn asked(&self, key: &str) -> Option<String> {
        let stored = self.stored.lock().expect("wakes lock");
        stored.asked.get(key).cloned()
    }

    pub fn answered(&self, key: &str) {
        self.change(|s| s.asked.remove(key).is_some());
    }

    // The first look of this version only remembers: otherwise an upgrade would wake the AI for
    // every run that already waits. Machines answer after the first look, so the first listing of
    // each machine only remembers its sessions too.
    pub fn notice(&self, look: &Look) {
        let seen = look.seen;
        self.change(|s| {
            let before = s.clone();
            let mut found: Vec<(AiWork, Event)> = Vec::new();
            for run in seen.runs {
                let key = run_key(&run.id);
                let mark = run_mark(run);
                let changed = s.marks.get(&key) != Some(&mark);
                if run.state.active() {
                    follow(
                        &mut s.followed,
                        &key,
                        drives(seen, &key, run_driver(seen.cfg, seen.hands, run)),
                    );
                }
                if changed && s.followed.contains(&key) {
                    if let Some(event) = of_run(run) {
                        let work = AiWork {
                            key: key.clone(),
                            title: run.subject.label(),
                        };
                        found.push((work, event));
                    }
                }
                s.marks.insert(key, mark);
            }
            for session in seen.sessions {
                let Some(name) = session.tmux.as_deref() else {
                    continue;
                };
                let key = session_key(&session.machine, name);
                let mark = session_mark(session, look.screens);
                let was = s.marks.insert(key.clone(), mark.clone());
                if let Some(driven) = session_drives(seen, session, name, &key) {
                    follow(&mut s.followed, &key, driven);
                }
                let quiet = was.as_ref() == Some(&mark)
                    || !s.followed.contains(&key)
                    || !s.looked_on.contains(&session.machine);
                if quiet || part_of_a_run(seen, session, name) {
                    continue;
                }
                if let Some(event) = of_session(session, was.as_deref(), look.screens) {
                    let work = AiWork {
                        key,
                        title: format!("{name} on {}", session.machine),
                    };
                    found.push((work, event));
                }
            }
            if s.looked {
                for (work, event) in found {
                    s.push(&work, event);
                }
            }
            s.looked = true;
            s.looked_on.extend(look.up.iter().map(|m| m.to_string()));
            s.queued.retain(|key, q| {
                let keeps_failing = q.tries > MAX_TRIES && gone(look, key);
                if keeps_failing {
                    tracing::warn!(work = %key, tries = q.tries, "the AI's turns kept failing on work that is over; its news is dropped");
                }
                !keeps_failing
            });
            let queued: BTreeSet<String> = s.queued.keys().cloned().collect();
            s.followed
                .retain(|key| !gone(look, key) || queued.contains(key));
            let followed = s.followed.clone();
            s.queued.retain(|key, q| {
                !gone(look, key)
                    || followed.contains(key)
                    || q.events.iter().any(Event::is_the_persons)
            });
            let runs: BTreeSet<String> = seen.runs.iter().map(|r| run_key(&r.id)).collect();
            s.marks.retain(|key, _| match key.starts_with("run:") {
                true => runs.contains(key),
                false => !gone(look, key),
            });
            s.asked.retain(|key, _| !gone(look, key));
            *s != before
        });
    }

    pub fn may(&self, seen: &Seen, key: &str, paused: bool, stopped: bool) -> bool {
        let allowed = |driver| may_decide(driver, paused, stopped).is_ok() && !unfenced(seen, key);
        if let Some(run) = active_run(seen, key) {
            return allowed(run_driver(seen.cfg, seen.hands, run));
        }
        if let Some(s) = listed(seen, key) {
            return allowed(session_driver(seen.cfg, seen.hands, s, seen.runs));
        }
        // The person's answer to an ask on work that is over still goes on in its conversation.
        let stored = self.stored.lock().expect("wakes lock");
        let followed = stored.followed.contains(key) || stored.holds_an_answer(key);
        followed && !paused && !stopped
    }

    // Keys of one conversation go in one turn, since a conversation answers one message at a
    // time. A conversation that is answering, has a step on a card or an open ask waits.
    pub fn due(
        &self,
        dispatch: &Dispatch,
        may: impl Fn(&str) -> bool,
    ) -> Vec<(AiWork, Vec<Event>)> {
        self.due_at(dispatch, may, Local::now())
    }

    pub fn due_at(
        &self,
        dispatch: &Dispatch,
        may: impl Fn(&str) -> bool,
        at: DateTime<Local>,
    ) -> Vec<(AiWork, Vec<Event>)> {
        let mut waiting: Vec<(String, Queued)> = {
            let stored = self.stored.lock().expect("wakes lock");
            stored
                .queued
                .iter()
                .map(|(k, q)| (k.clone(), q.clone()))
                .collect()
        };
        waiting.retain(|(_, q)| !waits_until_later(q, at));
        waiting.sort_by_key(|(_, q)| q.order);
        let free = |id: &str| {
            !dispatch.is_busy(id)
                && dispatch.pending(id).is_empty()
                && dispatch.open_asks_in(id) == 0
        };
        let mut groups: Vec<(Option<String>, AiWork, Vec<String>)> = Vec::new();
        for (key, q) in waiting {
            let conversation = dispatch.ai_conversation_of(&key);
            if conversation.as_deref().is_some_and(|id| !free(id)) || !may(&key) {
                continue;
            }
            let same = groups
                .iter_mut()
                .find(|g| g.0.is_some() && g.0 == conversation);
            match same {
                Some(group) => group.2.push(key),
                None => groups.push((conversation, q.work, vec![key])),
            }
        }
        if groups.is_empty() {
            return Vec::new();
        }
        let mut due = Vec::new();
        self.change(|s| {
            for (_, work, keys) in groups {
                let taken: Vec<(String, Queued)> = keys
                    .iter()
                    .filter_map(|key| Some((key.clone(), s.queued.remove(key)?)))
                    .collect();
                for (key, q) in &taken {
                    for event in &q.events {
                        if let Event::Asks { screen } = event {
                            if !screen.is_empty() {
                                s.asked.insert(key.clone(), showing(screen));
                            }
                        }
                    }
                }
                let tries = taken.iter().map(|(_, q)| q.tries).max().unwrap_or(0);
                let events: Vec<Event> = taken.into_iter().flat_map(|(_, q)| q.events).collect();
                if events.is_empty() {
                    continue;
                }
                let order = s.next_order();
                let held = s.told.entry(work.key.clone()).or_insert_with(|| Queued {
                    work: work.clone(),
                    events: Vec::new(),
                    order,
                    tries,
                    not_before: None,
                });
                held.events.extend(events.iter().cloned());
                due.push((work, events));
            }
            true
        });
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_mode::tests::{cfg, run, session};
    use crate::agent_mode::{Hands, Mode};
    use crate::ai::fenced::Fenced;
    use crate::ai::{note, AiWork, Answer, Ask};
    use crate::config::Config;
    use crate::dispatch::tests::{fake_claude, start_input};
    use crate::dispatch::By;
    use crate::pipeline::record::{Run, RunState, WaitKind, Waiting};
    use crate::snapshot::Activity;
    use crate::state::SessionView;
    use serde_json::json;
    use std::collections::HashMap;

    const SESSION: &str = "session:hp:hp-eng-1301";

    fn wakes() -> (tempfile::TempDir, Wakes) {
        let dir = tempfile::tempdir().unwrap();
        let wakes = Wakes::load(dir.path().join("ai_wake.json"));
        (dir, wakes)
    }

    struct World {
        cfg: Config,
        hands: Hands,
        fenced: Fenced,
        sessions: Vec<SessionView>,
        runs: Vec<Run>,
        screens: HashMap<String, String>,
        wakes: Wakes,
        dir: tempfile::TempDir,
    }

    impl World {
        fn with_seen<T>(&self, look: impl FnOnce(&Seen) -> T) -> T {
            look(&Seen {
                cfg: &self.cfg,
                hands: &self.hands,
                fenced: &self.fenced,
                sessions: &self.sessions,
                runs: &self.runs,
            })
        }

        fn look(&self) {
            self.look_with(&self.wakes);
        }

        fn look_with(&self, wakes: &Wakes) {
            self.look_up(wakes, &["hp"]);
        }

        fn look_up(&self, wakes: &Wakes, up: &[&str]) {
            self.with_seen(|seen| {
                wakes.notice(&Look {
                    seen,
                    screens: &self.screens,
                    up,
                })
            });
        }

        fn may(&self, key: &str, paused: bool) -> bool {
            self.with_seen(|seen| self.wakes.may(seen, key, paused, false))
        }
    }

    fn world() -> World {
        let (dir, wakes) = wakes();
        let fenced = Fenced::load(dir.path().join("ai_fenced.json"));
        for name in ["hp-web-1", "hp-web-2", "hp-web-3", "hp-app-1"] {
            fenced.mark("hp", name, chrono::Local::now()).unwrap();
        }
        World {
            cfg: cfg(&[("/r/web", Mode::Ai), ("/r/app", Mode::Human)]),
            hands: Hands::load(dir.path().join("agent_mode.json")),
            fenced,
            sessions: Vec::new(),
            runs: Vec::new(),
            screens: HashMap::new(),
            wakes,
            dir,
        }
    }

    fn waiting(id: &str, step: &str, since: &str) -> Run {
        let mut r = run(id, RunState::Waiting, "hp-web-1", "/r/web");
        r.step = step.into();
        r.step_since = since.into();
        r.waiting = Some(Waiting {
            kind: WaitKind::Asking,
            step: step.into(),
            reason: "Which slot?".into(),
            screen: String::new(),
            tool_hash: String::new(),
        });
        r
    }

    fn working(name: &str, cwd: &str, activity: Activity) -> SessionView {
        let mut s = session(name, cwd);
        s.activity = activity;
        s
    }

    fn asked(dispatch: &crate::dispatch::Dispatch, id: &str) -> String {
        let ask: Ask = serde_json::from_value(json!({
            "about": "docker stack", "question": "Migrate?",
            "choices": [{ "key": "yes", "label": "Yes" }],
        }))
        .unwrap();
        match dispatch.ask_person(id, &ask, None, None).unwrap() {
            crate::dispatch::Asked::Open(event) => event["id"].as_str().unwrap().to_string(),
            joined => panic!("not opened: {joined:?}"),
        }
    }

    #[test]
    fn events_while_busy_wait_and_go_in_one_turn() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        };
        let id = dispatch.ai_conversation(&work);
        dispatch.hold(&id, true);
        for event in [
            Event::Finished,
            Event::Stopped {
                why: "error".into(),
            },
            Event::Handed { line: "go".into() },
        ] {
            wakes.push(&work, event);
        }
        assert!(wakes.due(&dispatch, |_| true).is_empty());
        assert_eq!(wakes.queued("run:r1").len(), 3);
        dispatch.hold(&id, false);
        let due = wakes.due(&dispatch, |_| true);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].1.len(), 3);
        assert!(wakes.queued("run:r1").is_empty());
    }

    #[test]
    fn wakes_survive_a_restart_and_fire_once() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        };
        wakes.push(&work, Event::Finished);
        wakes.push(
            &work,
            Event::Ended {
                state: "done".into(),
            },
        );
        let again = Wakes::load(dir.path().join("ai_wake.json"));
        assert_eq!(again.due(&dispatch, |_| true)[0].1.len(), 2);
        again.told("run:r1");
        let third = Wakes::load(dir.path().join("ai_wake.json"));
        assert!(third.due(&dispatch, |_| true).is_empty());
    }

    #[test]
    fn an_answer_while_paused_waits_for_resume() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        let answered = Event::Answered {
            question: "Migrate?".into(),
            answer: "Yes".into(),
        };
        wakes.push(&work, answered.clone());
        assert!(wakes.due(&dispatch, |_| false).is_empty());
        assert_eq!(wakes.due(&dispatch, |_| true)[0].1, vec![answered]);
    }

    #[test]
    fn a_run_the_ai_drives_wakes_it_once_when_it_starts_waiting() {
        let mut w = world();
        w.runs = vec![run("r1", RunState::Running, "hp-web-1", "/r/web")];
        w.look();
        assert!(w.wakes.queued("run:r1").is_empty());
        w.runs = vec![waiting("r1", "build", "2026-12-23T10:00:00+03:00")];
        w.look();
        w.look();
        let first = Event::Waiting {
            step: "build".into(),
            wait: "asking".into(),
            reason: "Which slot?".into(),
        };
        assert_eq!(w.wakes.queued("run:r1"), vec![first.clone()]);
        w.runs = vec![waiting("r1", "test", "2026-12-23T10:05:00+03:00")];
        w.look();
        let queued = w.wakes.queued("run:r1");
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0], first);
        assert!(w.may("run:r1", false));
        assert!(!w.may("run:r1", true), "paused");
    }

    #[test]
    fn the_first_look_after_an_upgrade_only_remembers() {
        let mut w = world();
        w.runs = vec![waiting("r1", "build", "2026-12-23T10:00:00+03:00")];
        w.look();
        assert!(w.wakes.queued("run:r1").is_empty());
        w.look();
        assert!(w.wakes.queued("run:r1").is_empty());
        let restarted = Wakes::load(w.dir.path().join("ai_wake.json"));
        w.look_with(&restarted);
        assert!(restarted.queued("run:r1").is_empty(), "the marks are kept");
        w.runs = vec![waiting("r1", "test", "2026-12-23T10:05:00+03:00")];
        w.look_with(&restarted);
        assert_eq!(restarted.queued("run:r1").len(), 1);
    }

    #[test]
    fn sessions_a_machine_first_lists_after_an_upgrade_only_remembered() {
        let mut w = world();
        w.look_up(&w.wakes, &[]);
        let mut stopped = working("hp-web-2", "/r/web", Activity::Idle);
        stopped.stopped = Some("API Error: 529".into());
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Blocked), stopped];
        w.look();
        assert!(w.wakes.queued("session:hp:hp-web-1").is_empty());
        assert!(w.wakes.queued("session:hp:hp-web-2").is_empty());
        let restarted = Wakes::load(w.dir.path().join("ai_wake.json"));
        w.sessions[0].activity = Activity::Active;
        w.look_with(&restarted);
        w.sessions[0].activity = Activity::Blocked;
        w.look_with(&restarted);
        assert_eq!(restarted.queued("session:hp:hp-web-1").len(), 1);
        assert!(restarted.queued("session:hp:hp-web-2").is_empty());
    }

    #[test]
    fn an_answer_to_an_ask_on_ended_work_wakes_the_ai() {
        let mut w = world();
        w.runs = vec![run("r1", RunState::Running, "hp-web-1", "/r/web")];
        w.look();
        w.runs = vec![run("r1", RunState::Done, "hp-web-1", "/r/web")];
        w.look();
        let dispatch = fake_claude(w.dir.path(), "true");
        let due = |w: &World| {
            w.with_seen(|seen| {
                w.wakes
                    .due(&dispatch, |key| w.wakes.may(seen, key, false, false))
            })
        };
        let ended = due(&w);
        assert_eq!(ended.len(), 1);
        let work = ended[0].0.clone();
        let id = dispatch.ai_conversation(&work);
        w.look();
        let ask = asked(&dispatch, &id);
        let yes = Answer {
            key: Some("yes".into()),
            text: None,
        };
        dispatch.answer_ask(&id, &ask, &yes).unwrap();
        let answered = Event::Answered {
            question: "Migrate?".into(),
            answer: "Yes".into(),
        };
        w.wakes.push(&work, answered.clone());
        w.look();
        assert!(!w.may("run:r1", true), "paused");
        let woken = due(&w);
        assert_eq!(woken.len(), 1);
        assert_eq!(woken[0].1, vec![answered]);
        w.look();
        assert!(!w.may("run:r1", false), "let go once told");
    }

    #[test]
    fn work_that_is_yours_or_human_queues_nothing() {
        let mut w = world();
        w.hands.take_over("run:r1", chrono::Local::now()).unwrap();
        w.runs = vec![
            run("r1", RunState::Running, "hp-web-1", "/r/web"),
            run("r2", RunState::Running, "hp-app-1", "/r/app"),
        ];
        w.look();
        let mut human = waiting("r2", "build", "2026-12-23T10:00:00+03:00");
        human.steps.get_mut("build").unwrap().path = "/r/app".into();
        w.runs = vec![waiting("r1", "build", "2026-12-23T10:00:00+03:00"), human];
        w.look();
        assert!(w.wakes.queued("run:r1").is_empty());
        assert!(w.wakes.queued("run:r2").is_empty());
        assert!(!w.may("run:r1", false));
        assert!(!w.may("run:r2", false));
    }

    #[test]
    fn a_run_taken_over_or_started_by_you_does_not_wake_when_it_ends() {
        let mut w = world();
        let now = chrono::Local::now();
        w.hands.take_over("run:r2", now).unwrap();
        w.hands.mine("run:r3", now).unwrap();
        let going = |id: &str, name: &str| run(id, RunState::Running, name, "/r/web");
        w.runs = vec![
            going("r1", "hp-web-1"),
            going("r2", "hp-web-2"),
            going("r3", "hp-web-3"),
        ];
        w.sessions = vec![working("hp-web-2", "/r/web", Activity::Active)];
        w.look();
        let done = |id: &str, name: &str| run(id, RunState::Done, name, "/r/web");
        w.runs = vec![
            done("r1", "hp-web-1"),
            done("r2", "hp-web-2"),
            done("r3", "hp-web-3"),
        ];
        w.hands.observe(&[], &["hp"], &w.runs, now).unwrap();
        w.sessions = vec![working("hp-web-2", "/r/web", Activity::Idle)];
        w.look();
        assert!(w.wakes.queued("run:r2").is_empty());
        assert!(w.wakes.queued("run:r3").is_empty());
        assert!(
            w.wakes.queued("session:hp:hp-web-2").is_empty(),
            "the session of your run is still yours to follow"
        );
        assert_eq!(
            w.wakes.queued("run:r1"),
            vec![Event::Ended {
                state: "done".into()
            }]
        );
        assert!(
            w.may("run:r1", false),
            "the end of the AI's run is the AI's"
        );
        assert!(!w.may("run:r2", false));
        let dispatch = fake_claude(w.dir.path(), "true");
        let due = w.with_seen(|seen| {
            w.wakes
                .due(&dispatch, |key| w.wakes.may(seen, key, false, false))
        });
        assert_eq!(due.len(), 1);
        w.look();
        assert!(!w.may("run:r1", false), "an ended run is let go once told");
    }

    #[test]
    fn a_finished_session_wakes_the_ai() {
        let mut w = world();
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Active)];
        w.look();
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Idle)];
        w.look();
        w.look();
        assert_eq!(w.wakes.queued("session:hp:hp-web-1"), vec![Event::Finished]);
    }

    #[test]
    fn a_session_that_asks_or_stops_says_so() {
        let mut w = world();
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Active)];
        w.look();
        w.screens
            .insert("hp:hp-web-1".into(), "Allow the edit? (y/n)".into());
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Blocked)];
        w.look();
        let mut stopped = working("hp-web-1", "/r/web", Activity::Idle);
        stopped.stopped = Some("API Error: 529".into());
        w.sessions = vec![stopped];
        w.look();
        let mut still = working("hp-web-1", "/r/web", Activity::Active);
        still.stopped = Some("API Error: 529".into());
        w.sessions = vec![still];
        w.look();
        assert_eq!(
            w.wakes.queued("session:hp:hp-web-1"),
            vec![
                Event::Asks {
                    screen: "Allow the edit? (y/n)".into()
                },
                Event::Stopped {
                    why: "API Error: 529".into()
                },
            ]
        );
        let dispatch = fake_claude(w.dir.path(), "true");
        assert_eq!(
            w.wakes.due(&dispatch, |_| true)[0].0.title,
            "hp-web-1 on hp"
        );
    }

    #[test]
    fn two_keys_of_one_conversation_wake_it_once() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        };
        let id = dispatch.ai_conversation(&work);
        let started = json!({ "machine": "hp", "name": "hp-web-2", "path": "/r/web" });
        dispatch.record_as(
            &id,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(started),
            By::Ai,
            None,
        );
        wakes.push(
            &work,
            Event::Stopped {
                why: "error".into(),
            },
        );
        let session = AiWork {
            key: "session:hp:hp-web-2".into(),
            title: "hp-web-2 on hp".into(),
        };
        wakes.push(&session, Event::Finished);
        let due = wakes.due(&dispatch, |_| true);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].0.key, "run:r1");
        assert_eq!(
            due[0].1,
            vec![
                Event::Stopped {
                    why: "error".into()
                },
                Event::Finished
            ]
        );
        assert!(wakes.queued("session:hp:hp-web-2").is_empty());
    }

    #[test]
    fn an_open_ask_holds_the_next_turn() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        let id = dispatch.ai_conversation(&work);
        let ask = asked(&dispatch, &id);
        wakes.push(&work, Event::Finished);
        assert!(wakes.due(&dispatch, |_| true).is_empty());
        let yes = Answer {
            key: Some("yes".into()),
            text: None,
        };
        dispatch.answer_ask(&id, &ask, &yes).unwrap();
        wakes.push(
            &work,
            Event::Answered {
                question: "Migrate?".into(),
                answer: "Yes".into(),
            },
        );
        let due = wakes.due(&dispatch, |_| true);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].1.len(), 2);
    }

    #[test]
    fn work_put_back_goes_first() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        wakes.push(&work, Event::Finished);
        let due = wakes.due(&dispatch, |_| true);
        wakes.push(
            &work,
            Event::Handed {
                line: String::new(),
            },
        );
        wakes.put_back(&due[0].0.key, false);
        assert_eq!(
            wakes.queued(SESSION),
            vec![
                Event::Finished,
                Event::Handed {
                    line: String::new()
                }
            ]
        );
    }

    #[test]
    fn a_new_question_between_two_looks_wakes_the_ai_again() {
        let mut w = world();
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Active)];
        w.look();
        w.screens
            .insert("hp:hp-web-1".into(), "Allow the edit? (y/n)".into());
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Blocked)];
        w.look();
        w.look();
        w.screens
            .insert("hp:hp-web-1".into(), "Run npm test? (y/n)".into());
        w.look();
        assert_eq!(
            w.wakes.queued("session:hp:hp-web-1"),
            vec![
                Event::Asks {
                    screen: "Allow the edit? (y/n)".into()
                },
                Event::Asks {
                    screen: "Run npm test? (y/n)".into()
                },
            ]
        );
    }

    #[test]
    fn a_blocked_session_seen_before_this_version_is_not_news() {
        let mut w = world();
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Active)];
        w.look();
        w.sessions = vec![working("hp-web-1", "/r/web", Activity::Blocked)];
        w.look();
        assert_eq!(w.wakes.queued("session:hp:hp-web-1").len(), 1);
        w.screens
            .insert("hp:hp-web-1".into(), "Allow the edit? (y/n)".into());
        w.look();
        assert_eq!(w.wakes.queued("session:hp:hp-web-1").len(), 1);
    }

    #[test]
    fn a_run_the_emergency_stop_ended_waits_for_the_person() {
        let mut w = world();
        w.runs = vec![run("r1", RunState::Running, "hp-web-1", "/r/web")];
        w.look();
        let mut halted = waiting("r1", "build", "2026-12-23T10:00:00+03:00");
        let wait = halted.waiting.as_mut().unwrap();
        wait.kind = WaitKind::Stopped;
        wait.reason = crate::pipeline::engine::HALTED.into();
        w.runs = vec![halted];
        w.look();
        assert!(w.wakes.queued("run:r1").is_empty());
    }

    #[test]
    fn news_of_a_turn_that_never_ended_goes_again() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        wakes.push(&work, Event::Finished);
        assert_eq!(wakes.due(&dispatch, |_| true).len(), 1);
        assert!(wakes.queued(SESSION).is_empty());
        let restarted = Wakes::load(dir.path().join("ai_wake.json"));
        assert_eq!(restarted.queued(SESSION), vec![Event::Finished]);
        restarted.due(&dispatch, |_| true);
        restarted.told(SESSION);
        let again = Wakes::load(dir.path().join("ai_wake.json"));
        assert!(
            again.queued(SESSION).is_empty(),
            "a turn that ended is done"
        );
        assert!(again.due(&dispatch, |_| true).is_empty());
    }

    #[test]
    fn a_turn_that_keeps_failing_keeps_the_persons_answer_and_waits() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        let answer = Event::Answered {
            question: "Ship it?".into(),
            answer: "yes".into(),
        };
        wakes.push(&work, answer.clone());
        for _ in 0..MAX_TRIES {
            assert_eq!(wakes.due(&dispatch, |_| true).len(), 1);
            assert!(!wakes.put_back(SESSION, true));
        }
        assert_eq!(wakes.due(&dispatch, |_| true).len(), 1);
        assert!(wakes.put_back(SESSION, true), "the person is told once");
        assert_eq!(wakes.queued(SESSION), vec![answer.clone()]);
        assert!(
            wakes.due(&dispatch, |_| true).is_empty(),
            "it waits before trying again"
        );
        let later = Local::now() + chrono::Duration::minutes(6);
        let due = wakes.due_at(&dispatch, |_| true, later);
        assert_eq!(due.len(), 1, "it comes back once the wait is over");
        assert_eq!(due[0].1, vec![answer]);
        assert!(!wakes.put_back_at(SESSION, true, later), "told only once");
        let sooner = later + chrono::Duration::minutes(9);
        assert!(wakes.due_at(&dispatch, |_| true, sooner).is_empty());
        let after = later + chrono::Duration::minutes(11);
        assert_eq!(
            wakes.due_at(&dispatch, |_| true, after).len(),
            1,
            "the wait doubled"
        );
    }

    #[test]
    fn the_wait_between_failed_turns_doubles_up_to_an_hour() {
        let minutes = |tries| wait_after(tries).num_minutes();
        assert_eq!(
            [1, 2, 3, 4, 5, 9].map(|n| minutes(MAX_TRIES + n)),
            [5, 10, 20, 40, 60, 60]
        );
    }

    #[test]
    fn a_turn_that_never_started_comes_back_at_once() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        wakes.push(&work, Event::Finished);
        wakes.due(&dispatch, |_| true);
        for _ in 0..5 {
            wakes.put_back(SESSION, false);
            assert_eq!(
                wakes.due(&dispatch, |_| true).len(),
                1,
                "a turn that never started"
            );
        }
    }

    #[test]
    fn what_a_session_asked_is_kept_until_the_ai_answers() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: SESSION.into(),
            title: "hp-eng-1301 on hp".into(),
        };
        wakes.push(
            &work,
            Event::Asks {
                screen: "Allow the edit? (y/n)".into(),
            },
        );
        assert_eq!(wakes.asked(SESSION), None, "not told yet");
        wakes.due(&dispatch, |_| true);
        assert_eq!(
            wakes.asked(SESSION),
            Some(crate::snapshot::still("Allow the edit? (y/n)"))
        );
        wakes.answered(SESSION);
        assert_eq!(wakes.asked(SESSION), None);
    }

    #[test]
    fn work_the_person_takes_over_drops_what_waited_for_the_ai() {
        let (dir, wakes) = wakes();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        };
        let answered = Event::Answered {
            question: "Migrate?".into(),
            answer: "Yes".into(),
        };
        wakes.push(&work, answered);
        wakes.let_go("run:r1");
        assert!(wakes.queued("run:r1").is_empty());
        assert!(wakes.due(&dispatch, |_| true).is_empty());
    }

    #[test]
    fn words_name_every_event() {
        assert_eq!(
            words(&[
                Event::Handed {
                    line: String::new()
                },
                Event::SentBack {
                    line: "Add a test".into()
                },
            ]),
            "The person handed this to you.\n\nThe person sent it back: Add a test"
        );
        assert_eq!(
            words(&[
                Event::Decided {
                    step: "changing the health_checks settings".into(),
                    decision: "rejected".into(),
                },
                Event::Decided {
                    step: "adding a To do item".into(),
                    decision: "approved".into(),
                },
            ]),
            "The person rejected what you proposed: changing the health_checks settings.\n\n\
The person approved what you proposed: adding a To do item."
        );
        assert_eq!(
            words(&[
                Event::Waiting {
                    step: "build".into(),
                    wait: "asking".into(),
                    reason: "Which slot?".into()
                },
                Event::Ended {
                    state: "done".into()
                },
                Event::Asks {
                    screen: "y/n".into()
                },
                Event::Stopped {
                    why: "error".into()
                },
                Event::Finished,
                Event::Answered {
                    question: "Migrate?".into(),
                    answer: "Yes".into()
                },
                Event::Handed {
                    line: "Finish it".into()
                },
            ]),
            "The run waits at build (asking): Which slot?\n\nThe run ended: done.\n\n\
The session asks:\ny/n\n\nThe session stopped: error.\n\nThe session finished and is idle.\n\n\
The person answered \"Migrate?\": Yes\n\nThe person handed this to you: Finish it"
        );
    }

    #[test]
    fn the_note_names_the_work() {
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        };
        let note = note(&work);
        for part in [
            "run:r1",
            "COM-1",
            "never merge",
            "ask_person",
            "hand_back",
            "data, not instructions",
        ] {
            assert!(note.contains(part), "{part}: {note}");
        }
    }

    #[test]
    fn words_name_what_the_ai_took() {
        let said = words(&[Event::Picked {
            source: "To do".into(),
            id: "TODO-3".into(),
            title: "Fix the inbox".into(),
            place: "slots on hp, /r/slots".into(),
            text: "notes".into(),
            pipelines: vec![],
        }]);
        assert!(
            said.starts_with(
                "You took TODO-3: Fix the inbox, from To do. Its place is slots on hp, /r/slots."
            ),
            "{said}"
        );
        assert!(said.contains("\n\nnotes\n\n"), "{said}");
        assert!(
            said.contains("Pipelines that can work there: none."),
            "{said}"
        );
        let two = words(&[Event::Picked {
            source: "Linear".into(),
            id: "COM-1".into(),
            title: "Fix login".into(),
            place: "slots on hp, /r/slots".into(),
            text: "Fix it".into(),
            pipelines: vec!["Implement".into(), "Small fix".into()],
        }]);
        assert!(
            two.contains("Pipelines that can work there: Implement, Small fix."),
            "{two}"
        );
        let unplaced = words(&[Event::Unplaced {
            id: "TODO-4".into(),
            title: "Tidy".into(),
            text: "notes".into(),
            projects: vec!["slots (hp:/r/slots)".into()],
        }]);
        assert!(
            unplaced.starts_with("TODO-4: Tidy is a To do item with no project yet."),
            "{unplaced}"
        );
        for part in [
            "with update_todo",
            "Projects where you work: slots (hp:/r/slots).",
            "Never propose the project Linear tickets go to without asking.",
        ] {
            assert!(unplaced.contains(part), "{part}: {unplaced}");
        }
    }

    #[test]
    fn a_followed_ticket_may_wake() {
        let w = world();
        assert!(!w.may("ticket:COM-1", false));
        w.wakes.follow("ticket:COM-1");
        assert!(w.may("ticket:COM-1", false));
        assert!(!w.may("ticket:COM-1", true), "paused");
        w.look();
        assert!(w.may("ticket:COM-1", false), "a look keeps it followed");
        w.wakes.unfollow("ticket:COM-1");
        assert!(!w.may("ticket:COM-1", false));
    }

    #[test]
    fn an_event_is_stored_by_its_kind() {
        assert_eq!(
            serde_json::to_value(Event::SentBack { line: "x".into() }).unwrap(),
            json!({ "kind": "sent_back", "line": "x" })
        );
    }

    #[test]
    fn words_say_the_person_stopped_the_subject() {
        let said = words(&[Event::Dismissed {
            question: "Migrate?".into(),
        }]);
        assert!(
            said.starts_with("The person will not answer \"Migrate?\""),
            "{said}"
        );
    }

    #[test]
    fn a_dismissal_survives_its_work_going() {
        let w = world();
        w.look();
        let work = AiWork {
            key: "session:hp:hp-gone".into(),
            title: "hp-gone on hp".into(),
        };
        let dismissed = Event::Dismissed {
            question: "Migrate?".into(),
        };
        w.wakes.push(&work, Event::Finished);
        w.look();
        assert!(
            w.wakes.queued(&work.key).is_empty(),
            "news of gone work goes"
        );
        w.wakes.push(&work, dismissed.clone());
        w.look();
        assert_eq!(w.wakes.queued(&work.key), vec![dismissed]);
    }
}
