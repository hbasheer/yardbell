use crate::config::LinearTickets;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

// Times here are Unix seconds.
const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;
const KEEP: i64 = 90 * DAY;
const PAUSE: i64 = 10 * 60;
const ASK_FOR: i64 = 30 * DAY;
// The way work goes through the types that Linear gives a state.
const WAY: [&str; 5] = ["triage", "backlog", "unstarted", "started", "completed"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    Started,
    Review,
    Merged,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct State {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub position: f64,
}

impl State {
    fn closed(&self) -> bool {
        matches!(self.kind.as_str(), "completed" | "canceled" | "duplicate")
    }

    pub fn is(&self, name: &str) -> bool {
        self.name.trim().to_lowercase() == name.trim().to_lowercase()
    }

    fn comes_before(&self, other: &State) -> bool {
        let at = |s: &State| WAY.iter().position(|kind| *kind == s.kind);
        (at(self).unwrap_or(WAY.len()), self.position)
            < (at(other).unwrap_or(WAY.len()), other.position)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Move,
    There,
    Further,
    Leave(String),
}

// Only forward, and never after someone else moved the ticket: `last` is where Yardbell put it.
pub fn step(now: &State, target: &State, last: &str) -> Step {
    if now.closed() {
        return Step::Leave(format!("it is {}", now.name));
    }
    if now.id == target.id {
        return Step::There;
    }
    if !last.is_empty() && !now.is(last) {
        return Step::Leave(format!("someone moved it to {}", now.name));
    }
    if last.is_empty() && target.closed() {
        return Step::Leave("Yardbell did not move it before".into());
    }
    match now.comes_before(target) {
        true => Step::Move,
        false => Step::Further,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Unknown,
    Draft,
    Ready,
    Merged,
    Closed,
}

impl Stage {
    pub fn of(state: &str, draft: bool) -> Stage {
        match state {
            "merged" => Stage::Merged,
            "closed" => Stage::Closed,
            _ if draft => Stage::Draft,
            _ => Stage::Ready,
        }
    }

    fn over(self) -> bool {
        matches!(self, Stage::Merged | Stage::Closed)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pull {
    pub url: String,
    pub machine: String,
    pub path: String,
    pub branch: String,
    pub stage: Stage,
    // From before the switch was turned on, so the first stage it shows is not news.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    old: bool,
    // When it was first and last asked about in this stage.
    #[serde(skip_serializing_if = "Option::is_none")]
    asked: Option<(i64, i64)>,
}

impl Pull {
    pub fn new(url: &str, (machine, path, branch): (&str, &str, &str), stage: Stage) -> Pull {
        Pull {
            url: url.into(),
            machine: machine.into(),
            path: path.into(),
            branch: branch.into(),
            stage,
            ..Pull::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub ticket: String,
    pub key: String,
    pub run: bool,
    // Yardbell started it.
    pub ours: bool,
    pub over: bool,
    pub pull: Option<Pull>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Ticket {
    // Where Yardbell put it. Empty when it did not, or when its newest work began after that.
    last: String,
    // What happened to its work that Linear was not told yet.
    news: Option<Moment>,
    works: BTreeSet<String>,
    run: bool,
    pulls: Vec<Pull>,
    // The name that its team has no state for.
    #[serde(skip_serializing_if = "String::is_empty")]
    missing: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unknown: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    failed: Option<i64>,
    at: i64,
}

impl Ticket {
    fn begins_anew(&mut self) {
        self.last.clear();
        self.news = None;
        self.missing.clear();
        self.unknown = false;
        self.failed = None;
        // The run of an earlier merge still shows it, so it stays known, as one that is over.
        for pull in self.pulls.iter_mut().filter(|p| p.stage.over()) {
            pull.stage = Stage::Closed;
        }
    }

    fn tell(&mut self, moment: Moment) {
        self.news = self.news.max(Some(moment));
    }

    fn take(&mut self, pull: Pull, run: bool) {
        let stage = pull.stage;
        let Some(known) = self.pulls.iter_mut().find(|p| p.url == pull.url) else {
            // One that a session shows for the first time when it is merged already was merged
            // at some earlier time, which says nothing about the ticket now.
            let late = stage.over() && !run;
            let before = if late { Stage::Closed } else { Stage::Unknown };
            self.pulls.push(Pull {
                stage: before,
                ..pull
            });
            self.turns(self.pulls.len() - 1, stage);
            if stage == Stage::Draft && !run {
                self.tell(Moment::Started);
            }
            return;
        };
        let url = pull.url.clone();
        *known = Pull {
            stage: known.stage,
            old: known.old,
            asked: known.asked,
            ..pull
        };
        self.shows(&url, stage);
    }

    fn shows(&mut self, url: &str, stage: Stage) {
        if let Some(at) = self.pulls.iter().position(|p| p.url == url) {
            self.turns(at, stage);
        }
    }

    fn turns(&mut self, at: usize, stage: Stage) {
        let pull = &mut self.pulls[at];
        let both_over = pull.stage.over() && stage.over();
        if stage == Stage::Unknown || stage == pull.stage || both_over {
            return;
        }
        pull.stage = stage;
        pull.asked = None;
        if std::mem::take(&mut pull.old) {
            return;
        }
        if stage == Stage::Ready {
            self.tell(Moment::Review);
        }
        let any = |of: fn(Stage) -> bool| self.pulls.iter().any(|p| of(p.stage));
        let open = any(|s| matches!(s, Stage::Draft | Stage::Ready));
        if stage.over() && !open && any(|s| s == Stage::Merged) {
            self.tell(Moment::Merged);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub ticket: String,
    pub want: String,
    pub last: String,
    pub run: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Settled {
    At(String),
    Left,
    Unknown,
    Missing { team: String },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Missing {
    pub team: String,
    pub state: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    on: bool,
    tickets: BTreeMap<String, Ticket>,
    missing: Vec<Missing>,
    #[serde(skip)]
    problem: String,
}

impl Kept {
    fn forget(&mut self, now: i64) {
        self.tickets.retain(|_, t| now - t.at < KEEP);
    }
}

pub struct LinearStates {
    file: PathBuf,
    kept: Mutex<Kept>,
}

impl LinearStates {
    pub fn load(file: PathBuf) -> LinearStates {
        let kept = match std::fs::read(&file).map(|bytes| serde_json::from_slice(&bytes)) {
            Ok(Ok(kept)) => kept,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "{} cannot be read, so Yardbell forgets which Linear tickets it moved", file.display());
                Kept::default()
            }
            Err(_) => Kept::default(),
        };
        LinearStates {
            file,
            kept: Mutex::new(kept),
        }
    }

    fn edit<T>(&self, f: impl FnOnce(&mut Kept) -> T) -> T {
        let mut kept = self.kept.lock().expect("linear states lock");
        let before = kept.clone();
        let out = f(&mut kept);
        if *kept == before {
            return out;
        }
        let saved = serde_json::to_vec_pretty(&*kept)
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::dispatch::write_private(&self.file, &bytes));
        if let Err(e) = saved {
            tracing::warn!(error = %e, "could not save {}", self.file.display());
        }
        out
    }

    pub fn off(&self) {
        self.edit(|kept| {
            kept.on = false;
            kept.missing.clear();
            kept.problem.clear();
        })
    }

    // What was there before the switch was turned on is no news, so turning it on moves nothing.
    pub fn note(&self, works: Vec<Work>, now: i64) {
        self.edit(|kept| {
            let first = !kept.on;
            kept.on = true;
            for work in works {
                let known = kept.tickets.get(&work.ticket);
                let new = known.is_none_or(|t| !t.works.contains(&work.key));
                if new && work.over && !first {
                    continue;
                }
                let t = kept.tickets.entry(work.ticket).or_default();
                if new {
                    if work.ours && !first {
                        t.begins_anew();
                    }
                    if work.run {
                        t.tell(Moment::Started);
                    }
                    t.works.insert(work.key);
                }
                t.run |= work.run;
                if let Some(pull) = work.pull {
                    t.take(pull, work.run);
                }
                if now - t.at >= DAY {
                    t.at = now;
                }
            }
            if first {
                for t in kept.tickets.values_mut() {
                    t.news = None;
                    for p in t.pulls.iter_mut() {
                        p.old = p.stage == Stage::Unknown;
                    }
                }
            }
            kept.forget(now);
        })
    }

    // A ticket that went wrong comes after the others, so it never keeps them waiting.
    pub fn due(&self, names: &LinearTickets, now: i64) -> Vec<Due> {
        self.edit(|kept| {
            let mut due: Vec<(Option<i64>, Due)> = Vec::new();
            for (id, t) in kept.tickets.iter_mut() {
                let Some(want) = t.news.map(|news| names.state_for(news)) else {
                    continue;
                };
                if want.is_empty() || t.unknown {
                    t.news = None;
                    continue;
                }
                let resting = t.failed.is_some_and(|at| now - at < PAUSE);
                if resting || t.missing == want {
                    continue;
                }
                let one = Due {
                    ticket: id.clone(),
                    want: want.to_string(),
                    last: t.last.clone(),
                    run: t.run,
                };
                due.push((t.failed, one));
            }
            due.sort_by_key(|(failed, _)| *failed);
            due.into_iter().map(|(_, one)| one).collect()
        })
    }

    pub fn settle(&self, due: &Due, how: Settled, now: i64) {
        self.edit(|kept| {
            let Some(t) = kept.tickets.get_mut(&due.ticket) else {
                return;
            };
            t.failed = None;
            t.missing.clear();
            kept.problem.clear();
            match how {
                Settled::Failed(why) => {
                    t.failed = Some(now);
                    kept.problem = why;
                    return;
                }
                Settled::Missing { team } => {
                    t.missing.clone_from(&due.want);
                    let missing = Missing {
                        team,
                        state: due.want.clone(),
                    };
                    if !kept.missing.contains(&missing) {
                        kept.missing.push(missing);
                    }
                    return;
                }
                Settled::Unknown => t.unknown = true,
                Settled::At(state) => t.last = state,
                Settled::Left => {}
            }
            t.news = None;
        })
    }

    // A team's states were read, so what it was said to miss and has goes.
    pub fn has(&self, team: &str, states: &[State]) {
        self.edit(|kept| {
            kept.missing
                .retain(|m| m.team != team || !states.iter().any(|s| s.is(&m.state)))
        })
    }

    // A pipeline's own step moved it, which counts as Yardbell's move.
    pub fn moved(&self, ticket: &str, state: &str, now: i64) {
        self.edit(|kept| {
            let t = kept.tickets.entry(ticket.to_string()).or_default();
            t.last = state.trim().to_string();
            t.at = now;
            kept.forget(now);
        })
    }

    // Pull requests that are not over and that nothing shows any more, with their ticket. Each is
    // asked about once an hour, until it stayed the same for a month.
    pub fn to_ask(
        &self,
        can_ask: impl Fn(&Pull) -> bool,
        most: usize,
        now: i64,
    ) -> Vec<(String, Pull)> {
        let rests = |p: &Pull| {
            p.asked
                .is_some_and(|(first, last)| now - last < HOUR || now - first >= ASK_FOR)
        };
        self.edit(|kept| {
            let mut out = Vec::new();
            for (id, t) in kept.tickets.iter_mut() {
                for p in t.pulls.iter_mut() {
                    if out.len() == most || p.stage.over() || rests(p) || !can_ask(p) {
                        continue;
                    }
                    let first = p.asked.map_or(now, |(first, _)| first);
                    p.asked = Some((first, now));
                    out.push((id.clone(), p.clone()));
                }
            }
            out
        })
    }

    pub fn answered(&self, ticket: &str, url: &str, stage: Stage) {
        self.edit(|kept| {
            if let Some(t) = kept.tickets.get_mut(ticket) {
                t.shows(url, stage);
            }
        })
    }

    pub fn trouble(&self, names: &LinearTickets) -> (Vec<Missing>, String) {
        let kept = self.kept.lock().expect("linear states lock");
        let used = [Moment::Started, Moment::Review, Moment::Merged].map(|m| names.state_for(m));
        let mut missing = kept.missing.clone();
        missing.retain(|m| used.contains(&m.state.as_str()));
        (missing, kept.problem.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str, kind: &str, position: f64) -> State {
        State {
            id: name.to_lowercase(),
            name: name.into(),
            kind: kind.into(),
            position,
        }
    }

    fn workflow() -> Vec<State> {
        vec![
            state("Triage", "triage", 900.0),
            state("Backlog", "backlog", 800.0),
            state("Todo", "unstarted", 700.0),
            state("In Progress", "started", 1.0),
            state("Ready for Review", "started", 2.0),
            state("Ready For Deploy", "started", 3.0),
            state("Deployed", "started", 4.0),
            state("Done", "completed", 1.0),
            state("Canceled", "canceled", 0.0),
            state("Duplicate", "duplicate", 0.0),
        ]
    }

    fn named(name: &str) -> State {
        workflow().into_iter().find(|s| s.is(name)).unwrap()
    }

    // Where the ticket is, what the moment wants, where Yardbell put it before, what happens.
    const CASES: &str = "\
Todo | In Progress | | moves
Triage | In Progress | | moves
Backlog | Ready for Review | | moves
In Progress | In Progress | | is there
Ready for Deploy | Deployed | Ready for deploy | moves
Ready for Review | In Progress | Ready for Review | is further
Ready for Review | In Progress | | is further
In Progress | Done | Deployed | someone moved it to In Progress
Deployed | Ready for Deploy | In Progress | someone moved it to Deployed
Ready for Review | Ready for Review | In Progress | is there
In Progress | Done | | Yardbell did not move it before
In Progress | Done | In Progress | moves
Canceled | In Progress | | it is Canceled
Done | Deployed | Ready for deploy | it is Done
Duplicate | In Progress | | it is Duplicate";

    fn said(step: Step) -> String {
        match step {
            Step::Move => "moves".into(),
            Step::There => "is there".into(),
            Step::Further => "is further".into(),
            Step::Leave(why) => why,
        }
    }

    #[test]
    fn a_ticket_only_moves_forward() {
        for case in CASES.lines() {
            let parts: Vec<&str> = case.split('|').map(str::trim).collect();
            let got = step(&named(parts[0]), &named(parts[1]), parts[2]);
            assert_eq!(said(got), parts[3], "{case}");
        }
    }

    #[test]
    fn the_order_is_the_teams_own_and_not_that_of_the_names() {
        let review = state("Ready for Review", "started", 5.0);
        let deploy = state("Ready for deploy", "started", 2.0);
        assert_eq!(step(&review, &deploy, ""), Step::Further);
        assert_eq!(step(&deploy, &review, ""), Step::Move);
        let flag = state("Feature flag", "started", 3.0);
        let got = step(&flag, &review, "Ready for deploy");
        assert_eq!(said(got), "someone moved it to Feature flag");
    }

    fn at(minute: i64) -> i64 {
        1_800_000_000 + minute * 60
    }

    fn run(key: &str) -> Work {
        Work {
            ticket: "COM-1".into(),
            key: key.into(),
            run: true,
            ours: true,
            over: false,
            pull: None,
        }
    }

    fn pull(url: &str, stage: Stage) -> Pull {
        Pull::new(url, ("hp", "/r/app", "com-1-x"), stage)
    }

    fn session(url: &str, stage: Stage) -> Work {
        Work {
            key: url.into(),
            run: false,
            ours: false,
            pull: Some(pull(url, stage)),
            ..run("")
        }
    }

    fn with(work: Work, stage: Stage) -> Work {
        Work {
            pull: Some(pull("u1", stage)),
            ..work
        }
    }

    struct Rig {
        dir: tempfile::TempDir,
        states: LinearStates,
        names: LinearTickets,
    }

    fn rig() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let states = LinearStates::load(dir.path().join("linear-states.json"));
        states.note(vec![], at(0));
        Rig {
            dir,
            states,
            names: LinearTickets::default(),
        }
    }

    impl Rig {
        fn wants(&self, now: i64) -> Vec<String> {
            let due = self.states.due(&self.names, now);
            due.into_iter().map(|d| d.want).collect()
        }

        fn settle(&self, how: Settled, now: i64) {
            let due = self.states.due(&self.names, now).remove(0);
            self.states.settle(&due, how, now);
        }

        fn file(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("linear-states.json")).unwrap()
        }
    }

    #[test]
    fn each_moment_is_due_once_also_after_a_restart() {
        let r = rig();
        for (stage, want) in [
            (Stage::Unknown, "In Progress"),
            (Stage::Draft, ""),
            (Stage::Ready, "Ready for Review"),
            (Stage::Merged, "Ready for deploy"),
        ] {
            r.states.note(vec![with(run("r1"), stage)], at(1));
            if want.is_empty() {
                assert!(r.wants(at(1)).is_empty(), "{stage:?}");
                continue;
            }
            assert_eq!(r.wants(at(1)), [want], "{stage:?}");
            r.settle(Settled::At(want.into()), at(1));
            assert!(r.wants(at(1)).is_empty(), "{stage:?}");
        }
        let again = LinearStates::load(r.dir.path().join("linear-states.json"));
        again.note(vec![with(run("r1"), Stage::Merged)], at(2));
        assert!(again.due(&r.names, at(2)).is_empty());
        assert!(r.file().contains("Ready for deploy"));
    }

    #[test]
    fn what_was_there_before_it_was_turned_on_moves_nothing() {
        let r = rig();
        let other = |stage| Work {
            ticket: "COM-9".into(),
            ..with(run("r9"), stage)
        };
        r.states.off();
        r.states.note(
            vec![with(run("r1"), Stage::Draft), other(Stage::Unknown)],
            at(1),
        );
        assert!(r.wants(at(1)).is_empty());
        r.states.note(vec![other(Stage::Merged)], at(2));
        assert!(r.wants(at(2)).is_empty(), "nobody knows when that was");
        r.states.note(vec![with(run("r1"), Stage::Ready)], at(3));
        assert_eq!(r.wants(at(3)), ["Ready for Review"]);
    }

    #[test]
    fn a_pull_request_that_was_merged_when_it_is_first_seen_says_nothing() {
        let r = rig();
        for minute in 1..3 {
            r.states
                .note(vec![session("u1", Stage::Merged)], at(minute));
            assert!(r.wants(at(minute)).is_empty());
        }
        r.states.note(vec![session("u2", Stage::Ready)], at(2));
        r.states.note(vec![session("u2", Stage::Merged)], at(3));
        assert_eq!(r.wants(at(3)), ["Ready for deploy"]);
    }

    #[test]
    fn merged_waits_for_the_other_pull_request_of_the_ticket() {
        let r = rig();
        let both = |one, two| vec![session("u1", one), session("u2", two)];
        r.states.note(both(Stage::Ready, Stage::Ready), at(1));
        r.settle(Settled::At("Ready for Review".into()), at(1));
        r.states.note(both(Stage::Merged, Stage::Ready), at(2));
        assert!(r.wants(at(2)).is_empty());
        r.states.note(both(Stage::Merged, Stage::Closed), at(3));
        assert_eq!(r.wants(at(3)), ["Ready for deploy"]);
    }

    #[test]
    fn new_work_that_yardbell_starts_begins_anew() {
        let r = rig();
        r.states.note(vec![with(run("r1"), Stage::Ready)], at(1));
        r.settle(Settled::At("Ready for Review".into()), at(1));
        r.states.note(vec![with(run("r1"), Stage::Merged)], at(2));
        r.settle(Settled::Left, at(2));
        let next = |r: &Rig, minute| {
            let due = r.states.due(&r.names, at(minute)).remove(0);
            (due.want, due.last)
        };
        let is = |want: &str, last: &str| (want.to_string(), last.to_string());
        r.states.note(vec![session("u2", Stage::Draft)], at(3));
        let by_hand = is("In Progress", "Ready for Review");
        assert_eq!(next(&r, 3), by_hand, "a person started that one");
        r.states
            .note(vec![session("u2", Stage::Ready), run("r2")], at(4));
        assert_eq!(next(&r, 4), is("In Progress", ""));
    }

    #[test]
    fn a_merge_from_before_says_nothing_about_new_work() {
        let r = rig();
        r.states.note(vec![with(run("r1"), Stage::Merged)], at(1));
        r.settle(Settled::At("Ready for deploy".into()), at(1));
        let second = |pull: Option<Pull>| {
            let first = with(run("r1"), Stage::Merged);
            vec![first, Work { pull, ..run("r2") }]
        };
        r.states.note(second(None), at(2));
        assert_eq!(r.wants(at(2)), ["In Progress"]);
        r.settle(Settled::At("In Progress".into()), at(2));
        r.states.note(second(None), at(3));
        assert!(r.wants(at(3)).is_empty(), "its run still shows it");
        r.states.note(second(Some(pull("u2", Stage::Ready))), at(4));
        r.settle(Settled::At("Ready for Review".into()), at(4));
        r.states
            .note(second(Some(pull("u2", Stage::Closed))), at(5));
        assert!(r.wants(at(5)).is_empty(), "the new work was not merged");
    }

    #[test]
    fn work_that_goes_on_is_no_news_when_other_work_begins() {
        let r = rig();
        r.states.note(vec![session("u1", Stage::Ready)], at(1));
        r.settle(Settled::At("Ready for Review".into()), at(1));
        r.states
            .note(vec![session("u1", Stage::Ready), run("r2")], at(2));
        assert_eq!(r.wants(at(2)), ["In Progress"]);
    }

    #[test]
    fn a_run_that_was_over_before_it_is_seen_begins_nothing() {
        let r = rig();
        let over = Work {
            over: true,
            ..with(run("r1"), Stage::Merged)
        };
        r.states.note(vec![over], at(1));
        assert!(r.wants(at(1)).is_empty());
    }

    #[test]
    fn a_moment_without_a_name_is_skipped_for_good() {
        let mut r = rig();
        r.names.started = " ".into();
        r.states.note(vec![run("r1")], at(1));
        assert!(r.wants(at(1)).is_empty());
        r.names.started = "In Progress".into();
        assert!(r.wants(at(2)).is_empty());
    }

    #[test]
    fn after_an_error_a_ticket_rests_and_then_goes_last() {
        let r = rig();
        r.states.note(vec![run("r1")], at(1));
        r.settle(Settled::Failed("Linear did not answer".into()), at(1));
        assert!(r.wants(at(10)).is_empty());
        assert_eq!(r.states.trouble(&r.names).1, "Linear did not answer");
        let other = Work {
            ticket: "COM-9".into(),
            ..run("r9")
        };
        r.states.note(vec![other], at(11));
        let due = r.states.due(&r.names, at(11));
        let order: Vec<&str> = due.iter().map(|d| d.ticket.as_str()).collect();
        assert_eq!(order, ["COM-9", "COM-1"]);
        r.states.settle(&due[0], Settled::Left, at(11));
        assert_eq!(r.states.trouble(&r.names).1, "");
    }

    #[test]
    fn a_name_that_the_team_does_not_have_is_said_once_and_tried_again_with_another() {
        let mut r = rig();
        let team = "Commslayer".to_string();
        let other = Work {
            ticket: "COM-9".into(),
            ..run("r9")
        };
        r.states.note(vec![run("r1"), other], at(1));
        for _ in 0..2 {
            r.settle(Settled::Missing { team: team.clone() }, at(1));
        }
        assert!(r.wants(at(60)).is_empty());
        let missing = Missing {
            team: team.clone(),
            state: "In Progress".into(),
        };
        assert_eq!(r.states.trouble(&r.names).0, vec![missing]);
        r.names.started = "Doing".into();
        assert!(r.states.trouble(&r.names).0.is_empty());
        assert_eq!(r.wants(at(61)), ["Doing", "Doing"]);
        r.names.started = "In Progress".into();
        r.states.has("Design", &workflow());
        assert_eq!(r.states.trouble(&r.names).0.len(), 1);
        r.states.has(&team, &workflow());
        assert!(r.states.trouble(&r.names).0.is_empty());
    }

    #[test]
    fn a_name_that_is_no_ticket_is_not_asked_about_again() {
        let r = rig();
        r.states.note(vec![session("u1", Stage::Draft)], at(1));
        r.settle(Settled::Unknown, at(1));
        r.states.note(vec![session("u1", Stage::Ready)], at(2));
        assert!(r.wants(at(2)).is_empty());
    }

    #[test]
    fn a_pull_request_that_no_session_shows_is_asked_about_once_an_hour() {
        let r = rig();
        r.states.note(vec![with(run("r1"), Stage::Ready)], at(1));
        r.settle(Settled::Left, at(1));
        let ask = |shown: &str, now| r.states.to_ask(|p| p.url != shown, 2, now).len();
        assert_eq!(ask("u1", at(2)), 0);
        assert_eq!(
            (ask("", at(2)), ask("", at(30)), ask("", at(62))),
            (1, 0, 1)
        );
        let day = 24 * 60;
        assert_eq!((ask("", at(29 * day)), ask("", at(31 * day))), (1, 0));
        r.states.answered("COM-1", "u1", Stage::Draft);
        assert_eq!(ask("", at(32 * day)), 1, "it goes on");
        r.states.answered("COM-1", "u1", Stage::Merged);
        assert_eq!(r.wants(at(32 * day)), ["Ready for deploy"]);
        assert_eq!(ask("", at(33 * day)), 0);
    }

    #[test]
    fn a_pipelines_own_move_is_yardbells() {
        let r = rig();
        r.states.moved("COM-1", "In Review ", at(1));
        r.states.note(vec![session("u1", Stage::Ready)], at(2));
        assert_eq!(r.states.due(&r.names, at(2))[0].last, "In Review");
    }

    #[test]
    fn a_ticket_that_nothing_works_on_any_more_is_forgotten() {
        let r = rig();
        let day = 24 * 60;
        r.states
            .note(vec![run("r1"), session("u1", Stage::Closed)], at(1));
        r.states.note(vec![run("r1")], at(80 * day));
        r.states.note(vec![run("r1")], at(160 * day));
        assert!(r.file().contains("COM-1"));
        r.states.note(vec![], at(251 * day));
        assert!(!r.file().contains("COM-1"));
    }
}
