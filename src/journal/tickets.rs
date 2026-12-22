use super::read::{long_before, same, time};
use super::{Cursor, Entry, Filter, Journal, Line};
use crate::snapshot::ticket as ticket_in;
use chrono::{DateTime, Local};
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;

pub const TRUNKS: [&str; 6] = ["", "-", "HEAD", "main", "master", "develop"];
const STEPS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stands {
    Live,
    Merged,
    Closed,
    MergeFailed,
    Approved,
    Ready,
    SentBack,
    ChecksFailed,
    ChecksPassed,
    Open,
    Reviewing,
    Reviewed,
    ReviewFailed,
    Fixing,
    NeedsYou,
    Stuck,
    Running,
    RunFinished,
    Working,
    Ended,
}

// What one entry says about its work, unless it says nothing about where the work stands.
fn said_by(e: &Entry) -> Option<Stands> {
    Some(match e.what.as_str() {
        "pull.live" => Stands::Live,
        "pull.merged" | "pull.auto_merged" | "pull.shipped" => Stands::Merged,
        "pull.closed" => Stands::Closed,
        "pull.merge_failed" => Stands::MergeFailed,
        "pull.approved" => Stands::Approved,
        "pull.ready" => Stands::Ready,
        "pull.sent_back" => Stands::SentBack,
        "pull.checks" if e.why == "fail" => Stands::ChecksFailed,
        "pull.checks" => Stands::ChecksPassed,
        "pull.opened" => Stands::Open,
        "review.started" => Stands::Reviewing,
        "review.finished" => Stands::Reviewed,
        "review.failed" => Stands::ReviewFailed,
        "repair.sent" => Stands::Fixing,
        "repair.gave_up" | "repair.failed" | "run.waiting" => Stands::NeedsYou,
        "session.stuck" => Stands::Stuck,
        "run.started" | "run.approved" | "run.answered" | "run.resumed" => Stands::Running,
        "run.finished" => Stands::RunFinished,
        "session.started" => Stands::Working,
        "session.finished" | "session.stopped" => Stands::Ended,
        _ => return None,
    })
}

// A session that starts or ends says less than the pull request or the review of its work, and
// one that went idle after it was stuck is not stuck any more.
fn stands<'a>(newest_first: impl Iterator<Item = &'a Entry>) -> Option<Stands> {
    let (mut weak, mut moved) = (None, false);
    for e in newest_first {
        moved |= e.what.starts_with("session.") && e.what != "session.stuck";
        match said_by(e) {
            Some(Stands::Stuck) if moved => {}
            Some(s @ (Stands::Working | Stands::Ended)) => {
                weak.get_or_insert(s);
            }
            Some(s) => return Some(s),
            None => {}
        }
    }
    weak
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Ticket,
    Branch,
    Folder,
    Other,
}

type Key = (Sort, String, String);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub id: String,
    pub sort: Sort,
    pub name: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stands: Option<Stands>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<super::PullNote>,
    pub machine: String,
    pub session: String,
    pub folder: String,
    pub branch: String,
    // Oldest first, the newest of them when there are too many.
    pub steps: Vec<Line>,
    pub left_out: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Tickets {
    pub groups: Vec<Group>,
    // Whether the log goes back further than what was read.
    pub older: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
}

// Many entries do not name their ticket. They are about the run, the pull request or the session
// that another entry tied to one.
#[derive(Default)]
struct Known {
    runs: HashMap<String, Key>,
    pulls: HashMap<String, Key>,
    sessions: HashMap<(String, String), Key>,
}

impl Known {
    fn key_of(&self, e: &Entry, pattern: Option<&Regex>) -> Key {
        let ticket = match e.ticket.as_str() {
            "" | "-" => ticket_in(&e.branch, pattern),
            ticket => ticket.to_string(),
        };
        if ticket != "-" {
            return (Sort::Ticket, ticket, String::new());
        }
        if !TRUNKS.contains(&e.branch.as_str()) {
            return (Sort::Branch, e.branch.clone(), e.machine.clone());
        }
        let pull = e.pull.as_ref().and_then(|p| self.pulls.get(&p.url));
        let known = self.runs.get(&e.run).or(pull);
        if let Some(key) = known {
            return key.clone();
        }
        if !e.folder.is_empty() {
            return (Sort::Folder, e.folder.clone(), e.machine.clone());
        }
        let session = (e.machine.clone(), e.session.clone());
        match self.sessions.get(&session) {
            Some(key) if !e.session.is_empty() => key.clone(),
            _ => (Sort::Other, String::new(), String::new()),
        }
    }

    fn learn(&mut self, e: &Entry, key: &Key) {
        if key.0 == Sort::Other {
            return;
        }
        if !e.session.is_empty() {
            let session = (e.machine.clone(), e.session.clone());
            self.sessions.insert(session, key.clone());
        }
        if key.0 == Sort::Folder {
            return;
        }
        if !e.run.is_empty() {
            self.runs.insert(e.run.clone(), key.clone());
        }
        if let Some(pull) = &e.pull {
            self.pulls.insert(pull.url.clone(), key.clone());
        }
    }
}

fn group((sort, name, machine): Key, all: &[(Cursor, Entry)], filter: &Filter) -> Option<Group> {
    let mut steps: Vec<Line> = Vec::new();
    for (at, entry) in all.iter().filter(|(_, e)| filter.holds(e)) {
        match steps.last_mut().filter(|line| same(&line.entry, entry)) {
            Some(line) => {
                line.count += 1;
                line.id = at.to_string();
                line.entry = entry.clone();
            }
            None => steps.push(Line {
                id: at.to_string(),
                count: 1,
                since: entry.at.clone(),
                next: at.clone(),
                entry: entry.clone(),
            }),
        }
    }
    let at = steps.last()?.entry.at.clone();
    let left_out = steps.len().saturating_sub(STEPS);
    steps.drain(..left_out);
    let newest = || all.iter().rev().map(|(_, e)| e);
    let with_session = newest().find(|e| !e.session.is_empty());
    let last = |of: fn(&Entry) -> &String| {
        let found = newest().map(of).find(|text| !text.is_empty());
        found.cloned().unwrap_or_default()
    };
    Some(Group {
        id: format!("{sort:?}:{machine}:{name}").to_lowercase(),
        stands: match sort {
            Sort::Ticket | Sort::Branch => stands(newest()),
            Sort::Folder | Sort::Other => None,
        },
        pull: match sort {
            Sort::Ticket | Sort::Branch => newest().find_map(|e| e.pull.clone()),
            Sort::Folder | Sort::Other => None,
        },
        machine: with_session.map(|e| e.machine.clone()).unwrap_or(machine),
        session: with_session.map(|e| e.session.clone()).unwrap_or_default(),
        folder: last(|e| &e.folder),
        branch: last(|e| &e.branch),
        sort,
        name,
        at,
        steps,
        left_out,
    })
}

impl Journal {
    // The work that something happened to since then, the newest first.
    pub fn tickets(
        &self,
        filter: &Filter,
        from: DateTime<Local>,
        pattern: Option<&Regex>,
    ) -> Tickets {
        let Some(mut walk) = self.walk(None) else {
            return Tickets::default();
        };
        let mut read: Vec<(Cursor, Entry)> = walk
            .by_ref()
            .filter_map(|(at, entry)| Some((at, entry?)))
            .take_while(|(_, e)| !long_before(e, from))
            .filter(|(_, e)| time(&e.at).is_some_and(|at| at >= from))
            .collect();
        read.reverse();

        let mut known = Known::default();
        for (_, e) in &read {
            let key = known.key_of(e, pattern);
            known.learn(e, &key);
        }
        let mut by_key: HashMap<Key, Vec<(Cursor, Entry)>> = HashMap::new();
        for (at, e) in read {
            let key = known.key_of(&e, pattern);
            by_key.entry(key).or_default().push((at, e));
        }
        let mut groups: Vec<Group> = by_key
            .into_iter()
            .filter_map(|(key, all)| group(key, &all, filter))
            .collect();
        groups.sort_by(|a, b| {
            let when = |g: &Group| time(&g.at);
            when(b).cmp(&when(a)).then_with(|| a.id.cmp(&b.id))
        });
        Tickets {
            groups,
            older: self.begins().is_some_and(|at| at < from),
            unread: walk.unread,
        }
    }
}
