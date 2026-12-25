use crate::dispatch::{clip, write_private};
use crate::journal::deploy_steps::{self as lines, Change};
use crate::journal::{Entry, Journal};
use chrono::{DateTime, Duration, Local};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub mod capture;
pub mod find;
pub mod listen;
pub mod parse;
pub mod rules;
#[cfg(test)]
mod tests;

pub const KEEP_DAYS: i64 = 90;
const DELETED_DAYS: i64 = 1;
const ID_LEN: usize = 8;
pub const GONE: &str = "This deploy step is not there any more";
pub const GONE_LIST: &str = "This list of deploy steps is not there any more";
const NO_WORDS: &str = "Write the step first";
const TWICE: &str = "This list has that step already";
const DELETED: &str = "The user deleted this deploy step from this list. Do not add it again.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Before,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Suggested,
    Open,
    Done,
    Dropped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    Session { machine: String, name: String },
    Run { id: String, step: String },
    Commit { sha: String },
    Change { file: String, line: u32 },
    Dispatch,
    You,
    Client,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Key {
    Pull {
        url: String,
    },
    Session {
        machine: String,
        path: String,
        branch: String,
    },
    Run {
        id: String,
    },
    Ticket {
        id: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub ticket: String,
    pub title: String,
    pub repo: String,
    pub branch: String,
    pub on_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub text: String,
    pub command: String,
    pub when: When,
    pub acts_on: String,
    pub from: Origin,
    pub status: Status,
    pub was: Option<Status>,
    pub kept: bool,
    pub unlisted: bool,
    pub masked: bool,
    pub head: String,
    pub added: String,
    pub changed: String,
    pub ticked: String,
    // Earlier words of a step you edited, so the agent listing it again still finds that step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub said_as: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub id: String,
    pub key: Key,
    pub work: Work,
    pub session_ended: String,
    pub merged: String,
    pub closed: String,
    pub alerted: String,
    pub live_alerted: String,
    pub changed: String,
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted: Vec<Deleted>,
}

// A deleted step is kept with its place, so an undo can put it back for a day and the agent
// listing it again does not bring it back for as long as steps are kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Deleted {
    pub step: Step,
    pub at: usize,
    pub deleted: String,
}

impl Deleted {
    pub fn restorable(&self, now: DateTime<Local>) -> bool {
        when(&self.deleted).is_some_and(|at| now - at < Duration::days(DELETED_DAYS))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Working,
    Waiting,
    Due,
    SetAside,
}

impl Stage {
    pub fn words(self) -> &'static str {
        match self {
            Stage::Working => "working",
            Stage::Waiting => "waiting for the merge",
            Stage::Due => "due",
            Stage::SetAside => "set aside",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stated {
    pub text: String,
    pub when: Option<When>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub text: String,
    pub when: When,
    pub from: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Missing(String),
    Refused(String),
    Unsaved(String),
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Error::Missing(m) | Error::Refused(m) | Error::Unsaved(m) => m,
        }
    }
}

fn stamp(now: DateTime<Local>) -> String {
    now.to_rfc3339()
}

fn when(stamp: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|at| at.with_timezone(&Local))
}

fn new_id() -> String {
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(ID_LEN)
        .map(|b| char::from(b).to_ascii_lowercase())
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct Said<'a> {
    pub text: &'a str,
    pub masked: bool,
}

impl<'a> From<&'a str> for Said<'a> {
    fn from(text: &'a str) -> Said<'a> {
        Said {
            text,
            masked: false,
        }
    }
}

impl<'a> From<&'a String> for Said<'a> {
    fn from(text: &'a String) -> Said<'a> {
        Said::from(text.as_str())
    }
}

// The whole text is masked before it is clipped, so a cut never leaves part of a value behind.
// Text masked earlier carries its flag in, as a named value leaves no trace to find again.
fn cleaned<'a>(said: impl Into<Said<'a>>) -> Option<(String, bool)> {
    let said = said.into();
    let text = said.text.trim();
    if text.is_empty() {
        return None;
    }
    let (text, masked) = rules::masked(text);
    Some((clip(&text), masked || said.masked))
}

pub(crate) fn pull_url(pull: &str) -> Key {
    Key::Pull {
        url: rules::pull_key(pull).unwrap_or_else(|| pull.to_string()),
    }
}

fn filled(new: &Work, old: &Work) -> Work {
    let pick = |new: &String, old: &String| match new.is_empty() {
        true => old.clone(),
        false => new.clone(),
    };
    Work {
        ticket: pick(&new.ticket, &old.ticket),
        title: pick(&new.title, &old.title),
        repo: pick(&new.repo, &old.repo),
        branch: pick(&new.branch, &old.branch),
        on_default: new.on_default,
    }
}

struct Wording {
    text: String,
    masked: bool,
    when: When,
}

impl Step {
    fn new(words: Wording, from: &Origin, status: Status, now: DateTime<Local>) -> Step {
        let mut step = Step {
            id: new_id(),
            text: String::new(),
            command: String::new(),
            when: words.when,
            acts_on: String::new(),
            from: from.clone(),
            status,
            was: None,
            kept: false,
            unlisted: false,
            masked: false,
            head: String::new(),
            added: stamp(now),
            changed: stamp(now),
            ticked: String::new(),
            said_as: Vec::new(),
            edited: false,
        };
        step.reword(words.text, words.masked);
        step
    }

    fn reword(&mut self, text: String, masked: bool) {
        self.command = rules::command_of(&text).unwrap_or_default();
        self.acts_on = rules::acts_on(&text).unwrap_or_default();
        self.text = text;
        self.masked = masked;
    }

    fn reads_as(&self, text: &str) -> bool {
        rules::same_step(&self.text, text) || self.said_as.iter().any(|t| rules::same_step(t, text))
    }

    fn set(&mut self, status: Status, now: DateTime<Local>) {
        self.was = Some(self.status);
        self.status = status;
        self.changed = stamp(now);
    }

    // A suggestion you edited is yours, so the next push does not take it away.
    fn undecided(&self) -> bool {
        let found = matches!(self.from, Origin::Commit { .. } | Origin::Change { .. });
        found && self.status == Status::Suggested && !self.edited
    }

    fn open_before(&self) -> bool {
        self.status == Status::Open && self.when == When::Before
    }
}

impl List {
    fn new(key: &Key, work: &Work) -> List {
        List {
            id: new_id(),
            key: key.clone(),
            work: work.clone(),
            session_ended: String::new(),
            merged: String::new(),
            closed: String::new(),
            alerted: String::new(),
            live_alerted: String::new(),
            changed: String::new(),
            steps: Vec::new(),
            deleted: Vec::new(),
        }
    }

    pub fn stage(&self) -> Stage {
        let ended = !self.session_ended.is_empty();
        if !self.closed.is_empty() && self.merged.is_empty() {
            Stage::SetAside
        } else if !self.merged.is_empty() || self.work.on_default && ended {
            Stage::Due
        } else if matches!(self.key, Key::Pull { .. }) || ended {
            Stage::Waiting
        } else {
            Stage::Working
        }
    }

    pub fn is_due(&self) -> bool {
        self.stage() == Stage::Due
    }

    pub fn needs_you(&self) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s.status, Status::Open | Status::Suggested))
    }

    pub fn counts(&self) -> (usize, usize) {
        let open = self.steps.iter().filter(|s| s.status == Status::Open);
        let before = open.clone().filter(|s| s.when == When::Before).count();
        (open.count(), before)
    }

    pub fn done_of(&self) -> (usize, usize) {
        let count = |status| self.steps.iter().filter(|s| s.status == status).count();
        let done = count(Status::Done);
        (done, count(Status::Open) + done)
    }

    // A suggestion the agent no longer lists was left behind by it, so it holds nothing.
    fn holds_merge(&self) -> bool {
        self.steps.iter().any(|s| {
            let suggested = s.status == Status::Suggested && !s.unlisted;
            s.when == When::Before && (s.status == Status::Open || suggested)
        })
    }

    fn kept(&self) -> bool {
        !self.steps.is_empty() || !self.deleted.is_empty()
    }

    fn position(&self, text: &str) -> Option<usize> {
        self.steps.iter().position(|s| s.reads_as(text))
    }

    fn deleted_as(&self, text: &str) -> bool {
        self.deleted.iter().any(|d| d.step.reads_as(text))
    }

    // Only a suggestion gives way. A step settled on another list never replaces one still open
    // here, so the open step keeps its id and a tick by that id still finds it.
    fn fold(&mut self, step: Step) {
        let decided = step.status != Status::Suggested;
        match self.position(&step.text) {
            Some(i) if decided && self.steps[i].status == Status::Suggested => self.steps[i] = step,
            Some(_) => {}
            None => self.steps.push(step),
        }
    }
}

fn live_at(lists: &[List], key: &Key) -> Option<usize> {
    lists
        .iter()
        .position(|l| l.key == *key && l.session_ended.is_empty())
}

fn live_or_new<'a>(lists: &'a mut Vec<List>, key: &Key, work: &Work) -> &'a mut List {
    let i = live_at(lists, key).unwrap_or_else(|| {
        lists.push(List::new(key, work));
        lists.len() - 1
    });
    let list = &mut lists[i];
    list.work = filled(work, &list.work);
    list
}

fn put(
    list: &mut List,
    said: &mut Vec<Entry>,
    (text, masked): (String, bool),
    when: Option<When>,
    from: &Origin,
    now: DateTime<Local>,
) -> Result<Step, Error> {
    let person = matches!(from, Origin::You | Origin::Dispatch);
    let Some(i) = list.position(&text) else {
        if *from == Origin::Client && list.deleted_as(&text) {
            return Err(Error::Refused(DELETED.into()));
        }
        let when = when
            .or_else(|| rules::when_in(&text))
            .unwrap_or_else(|| rules::default_when(&text));
        let status = match from {
            Origin::Client => Status::Suggested,
            _ => Status::Open,
        };
        let step = Step::new(Wording { text, masked, when }, from, status, now);
        list.steps.push(step.clone());
        said.push(lines::step(Change::Added, list, &step));
        return Ok(step);
    };
    let step = &mut list.steps[i];
    let change = match step.status {
        Status::Dropped if person => {
            step.unlisted = false;
            step.set(Status::Open, now);
            Some(Change::Undone)
        }
        Status::Suggested if person => {
            step.reword(text, masked);
            step.from = from.clone();
            step.unlisted = false;
            step.set(Status::Open, now);
            Some(Change::Added)
        }
        _ => None,
    };
    if person && step.status == Status::Open {
        step.when = when.unwrap_or(step.when);
    }
    let step = step.clone();
    if let Some(change) = change {
        said.push(lines::step(change, list, &step));
    }
    Ok(step)
}

fn locate(lists: &[List], id: &str) -> Option<(usize, usize)> {
    lists.iter().enumerate().find_map(|(l, list)| {
        let s = list.steps.iter().position(|s| s.id == id)?;
        Some((l, s))
    })
}

fn mark_changed(lists: &mut [List], before: &[List], now: DateTime<Local>) {
    for list in lists.iter_mut() {
        if !before.contains(list) {
            list.changed = stamp(now);
        }
    }
}

fn stage_lines(lists: &[List], before: &[List]) -> Vec<Entry> {
    let mut said = Vec::new();
    for list in lists {
        let was = before.iter().find(|b| b.id == list.id).map(List::stage);
        let stage = list.stage();
        if stage == Stage::Due && was != Some(Stage::Due) {
            said.push(lines::due(list));
        }
        if was == Some(Stage::SetAside) && stage != Stage::SetAside {
            said.push(lines::restored(list));
        }
    }
    said
}

#[derive(Default)]
struct Kept {
    lists: Vec<List>,
    // A later save does not make the file that was set aside readable, so this stays.
    unread: Option<String>,
    // The file is there but could not be read, so a save would overwrite it.
    locked: bool,
    unsaved: Option<String>,
}

// Kept in a file of their own, so a step outlives the session, the worktree, the merge and a
// restart.
pub struct DeploySteps {
    file: PathBuf,
    kept: Mutex<Kept>,
    journal: Journal,
}

impl DeploySteps {
    pub fn load(file: PathBuf) -> DeploySteps {
        let mut kept = Kept::default();
        match std::fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(lists) => kept.lists = lists,
                Err(e) => set_aside(&file, &e.to_string(), &mut kept),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                kept.unread = Some(unreadable(&file, &e.to_string()));
                kept.locked = true;
            }
        }
        if let Some(why) = &kept.unread {
            tracing::warn!("deploy steps: {why}");
        }
        let store = DeploySteps {
            file,
            kept: Mutex::new(kept),
            journal: Journal::default(),
        };
        if let Err(e) = store.prune(Local::now()) {
            tracing::warn!("{}", e.message());
        }
        store
    }

    pub fn with_journal(mut self, journal: Journal) -> DeploySteps {
        self.journal = journal;
        self
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().expect("deploy steps lock")
    }

    pub fn trouble(&self) -> Option<String> {
        let kept = self.lock();
        let parts: Vec<&str> = [kept.unread.as_deref(), kept.unsaved.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    fn save(&self, lists: &[List]) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(lists).map_err(std::io::Error::other)?;
        write_private(&self.file, &bytes)
    }

    // The lock is held until the file is written, so a later save can never land first. A change
    // that cannot be saved is taken back, so what is shown is what is on disk.
    fn apply<T>(
        &self,
        now: DateTime<Local>,
        f: impl FnOnce(&mut Vec<List>, &mut Vec<Entry>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut kept = self.lock();
        let before = kept.lists.clone();
        let mut said = Vec::new();
        let out = match f(&mut kept.lists, &mut said) {
            Ok(out) => out,
            Err(e) => {
                kept.lists = before;
                return Err(e);
            }
        };
        kept.lists.retain(List::kept);
        if kept.lists == before {
            return Ok(out);
        }
        if kept.locked {
            kept.lists = before;
            return Err(Error::Unsaved(kept.unread.clone().unwrap_or_default()));
        }
        mark_changed(&mut kept.lists, &before, now);
        said.extend(stage_lines(&kept.lists, &before));
        if let Err(e) = self.save(&kept.lists) {
            kept.lists = before;
            let file = self.file.display();
            kept.unsaved = Some(format!(
                "Deploy steps could not be saved to {file}: {e}. Yardbell tries again with the \
next change."
            ));
            return Err(Error::Unsaved(format!("cannot save {file}: {e}")));
        }
        kept.unsaved = None;
        for entry in said {
            self.journal.record(entry.at(now));
        }
        Ok(out)
    }

    pub fn lists(&self) -> Vec<List> {
        self.lock().lists.clone()
    }

    pub fn list_of(&self, key: &Key) -> Option<List> {
        let kept = self.lock();
        let newest = || kept.lists.iter().rposition(|l| l.key == *key);
        let i = live_at(&kept.lists, key).or_else(newest)?;
        Some(kept.lists[i].clone())
    }

    pub fn find(&self, id: &str) -> Option<(List, Step)> {
        let kept = self.lock();
        let (l, s) = locate(&kept.lists, id)?;
        let list = kept.lists[l].clone();
        let step = list.steps[s].clone();
        Some((list, step))
    }

    pub fn due(&self) -> Vec<List> {
        let kept = self.lock();
        let due = kept.lists.iter().filter(|l| l.is_due() && l.needs_you());
        due.cloned().collect()
    }

    pub fn holds_merge(&self, pull: &str) -> bool {
        let key = pull_url(pull);
        let kept = self.lock();
        kept.lists.iter().any(|l| l.key == key && l.holds_merge())
    }

    pub fn stated(
        &self,
        key: &Key,
        work: &Work,
        items: &[Stated],
        from: &Origin,
        now: DateTime<Local>,
    ) -> Result<Vec<Step>, Error> {
        self.apply(now, |lists, said| {
            let list = live_or_new(lists, key, work);
            let mut added = Vec::new();
            let mut named = Vec::new();
            for item in items {
                let Some((text, masked)) = cleaned(&item.text) else {
                    continue;
                };
                named.push(text.clone());
                let Some(i) = list.position(&text) else {
                    if list.deleted_as(&text) {
                        continue;
                    }
                    let when = item.when.unwrap_or_else(|| rules::default_when(&text));
                    let words = Wording { text, masked, when };
                    let step = Step::new(words, from, Status::Open, now);
                    list.steps.push(step.clone());
                    added.push(step);
                    continue;
                };
                let step = &mut list.steps[i];
                match step.status {
                    Status::Suggested => {
                        if !step.edited {
                            step.reword(text, masked);
                            step.when = item.when.unwrap_or(step.when);
                        }
                        step.from = from.clone();
                        step.unlisted = false;
                        step.set(Status::Open, now);
                        added.push(step.clone());
                    }
                    Status::Open if !step.edited => step.when = item.when.unwrap_or(step.when),
                    Status::Open => {}
                    Status::Done | Status::Dropped => {}
                }
            }
            for step in list.steps.iter_mut() {
                let left_out = step.from == *from
                    && step.status == Status::Open
                    && !step.kept
                    && !named.iter().any(|t| step.reads_as(t));
                if left_out {
                    step.unlisted = true;
                    step.set(Status::Suggested, now);
                }
            }
            for step in &added {
                said.push(lines::step(Change::Added, list, step));
            }
            Ok(added)
        })
    }

    pub fn suggested(
        &self,
        key: &Key,
        work: &Work,
        found: &[Found],
        head: &str,
        now: DateTime<Local>,
    ) -> Result<Vec<Step>, Error> {
        self.apply(now, |lists, said| {
            let list = live_or_new(lists, key, work);
            let mut added = Vec::new();
            for found in found {
                let Some((text, masked)) = cleaned(&found.text) else {
                    continue;
                };
                match list.position(&text) {
                    Some(i) if list.steps[i].undecided() => list.steps[i].head = head.to_string(),
                    Some(_) => {}
                    None if list.deleted_as(&text) => {}
                    None => {
                        let when = found.when;
                        let words = Wording { text, masked, when };
                        let step = Step {
                            head: head.to_string(),
                            ..Step::new(words, &found.from, Status::Suggested, now)
                        };
                        list.steps.push(step.clone());
                        added.push(step);
                    }
                }
            }
            list.steps.retain(|s| !s.undecided() || s.head == head);
            for step in &added {
                said.push(lines::step(Change::Added, list, step));
            }
            Ok(added)
        })
    }

    pub fn add<'a>(
        &self,
        key: &Key,
        work: &Work,
        text: impl Into<Said<'a>>,
        when: Option<When>,
        from: &Origin,
        now: DateTime<Local>,
    ) -> Result<Step, Error> {
        let words = cleaned(text).ok_or_else(|| Error::Refused(NO_WORDS.into()))?;
        self.apply(now, |lists, said| {
            let list = live_or_new(lists, key, work);
            put(list, said, words, when, from, now)
        })
    }

    // By id the step joins that very list, even one whose session ended, where an add by its key
    // would start a new list.
    pub fn add_to<'a>(
        &self,
        id: &str,
        text: impl Into<Said<'a>>,
        when: Option<When>,
        from: &Origin,
        now: DateTime<Local>,
    ) -> Result<Step, Error> {
        let words = cleaned(text).ok_or_else(|| Error::Refused(NO_WORDS.into()))?;
        self.apply(now, |lists, said| {
            let list = lists.iter_mut().find(|l| l.id == id);
            let list = list.ok_or_else(|| Error::Missing(GONE_LIST.into()))?;
            put(list, said, words, when, from, now)
        })
    }

    fn change_step(
        &self,
        id: &str,
        now: DateTime<Local>,
        f: impl FnOnce(&mut Step) -> Result<Option<Change>, Error>,
    ) -> Result<Step, Error> {
        self.apply(now, |lists, said| {
            let (l, s) = locate(lists, id).ok_or_else(|| Error::Missing(GONE.into()))?;
            let change = f(&mut lists[l].steps[s])?;
            let step = lists[l].steps[s].clone();
            if let Some(change) = change {
                said.push(lines::step(change, &lists[l], &step));
            }
            Ok(step)
        })
    }

    pub fn tick(&self, id: &str, done: bool, now: DateTime<Local>) -> Result<Step, Error> {
        self.change_step(id, now, |step| match (done, step.status) {
            (true, Status::Done) | (false, Status::Open | Status::Suggested | Status::Dropped) => {
                Ok(None)
            }
            (true, Status::Dropped) => Err(Error::Refused(
                "This deploy step was dropped. Bring it back before you tick it.".into(),
            )),
            (true, Status::Open | Status::Suggested) => {
                step.unlisted = false;
                step.set(Status::Done, now);
                step.ticked = stamp(now);
                Ok(Some(Change::Ticked))
            }
            (false, Status::Done) => {
                step.set(Status::Open, now);
                step.ticked.clear();
                Ok(Some(Change::Unticked))
            }
        })
    }

    pub fn keep(&self, id: &str, now: DateTime<Local>) -> Result<Step, Error> {
        self.change_step(id, now, |step| match step.status {
            Status::Suggested => {
                step.kept = true;
                step.unlisted = false;
                step.set(Status::Open, now);
                Ok(Some(Change::Kept))
            }
            Status::Open | Status::Done => Ok(None),
            Status::Dropped => Err(Error::Refused(
                "This deploy step was dropped. Bring it back before you keep it.".into(),
            )),
        })
    }

    pub fn drop_step(&self, id: &str, now: DateTime<Local>) -> Result<Step, Error> {
        self.change_step(id, now, |step| match step.status {
            Status::Dropped => Ok(None),
            _ => {
                step.set(Status::Dropped, now);
                Ok(Some(Change::Dropped))
            }
        })
    }

    pub fn undo_drop(&self, id: &str, now: DateTime<Local>) -> Result<Step, Error> {
        self.change_step(id, now, |step| match step.status {
            Status::Dropped => {
                let back = step.was.filter(|s| *s != Status::Dropped);
                step.set(back.unwrap_or(Status::Open), now);
                Ok(Some(Change::Undone))
            }
            _ => Ok(None),
        })
    }

    // Without a when it is worked out from the new words, as for a step that is added.
    pub fn edit<'a>(
        &self,
        id: &str,
        text: impl Into<Said<'a>>,
        when: Option<When>,
        now: DateTime<Local>,
    ) -> Result<Step, Error> {
        let (text, masked) = cleaned(text).ok_or_else(|| Error::Refused(NO_WORDS.into()))?;
        let when = when
            .or_else(|| rules::when_in(&text))
            .unwrap_or_else(|| rules::default_when(&text));
        self.apply(now, |lists, said| {
            let (l, s) = locate(lists, id).ok_or_else(|| Error::Missing(GONE.into()))?;
            let list = &mut lists[l];
            if list.steps[s].status == Status::Dropped {
                return Err(Error::Refused(
                    "This deploy step was dropped. Bring it back before you change it.".into(),
                ));
            }
            let mut others = list.steps.iter().enumerate().filter(|(i, _)| *i != s);
            if others.any(|(_, other)| rules::same_step(&other.text, &text)) {
                return Err(Error::Refused(TWICE.into()));
            }
            let step = &mut list.steps[s];
            if step.text == text && step.when == when {
                return Ok(step.clone());
            }
            let was = step.text.clone();
            if step.text != text {
                if !step.said_as.contains(&was) {
                    step.said_as.push(was.clone());
                }
                step.reword(text, masked);
            }
            step.when = when;
            step.kept = true;
            step.edited = true;
            step.changed = stamp(now);
            let step = step.clone();
            said.push(lines::edited(list, &was, &step));
            Ok(step)
        })
    }

    pub fn delete(&self, id: &str, now: DateTime<Local>) -> Result<List, Error> {
        let of = self.apply(now, |lists, said| {
            let (l, s) = locate(lists, id).ok_or_else(|| Error::Missing(GONE.into()))?;
            let list = &mut lists[l];
            let step = list.steps.remove(s);
            said.push(lines::step(Change::Deleted, list, &step));
            list.deleted.push(Deleted {
                step,
                at: s,
                deleted: stamp(now),
            });
            Ok(list.id.clone())
        })?;
        let list = self.lock().lists.iter().find(|l| l.id == of).cloned();
        list.ok_or_else(|| Error::Missing(GONE_LIST.into()))
    }

    // A step said again since it was deleted is on its list already, so that one stays.
    pub fn restore(&self, id: &str, now: DateTime<Local>) -> Result<Step, Error> {
        self.apply(now, |lists, said| {
            let gone = lists.iter().enumerate().find_map(|(l, list)| {
                let mut deleted = list.deleted.iter();
                let d = deleted.position(|d| d.step.id == id && d.restorable(now))?;
                Some((l, d))
            });
            let Some((l, d)) = gone else {
                let (l, s) = locate(lists, id).ok_or_else(|| Error::Missing(GONE.into()))?;
                return Ok(lists[l].steps[s].clone());
            };
            let list = &mut lists[l];
            let Deleted { step, at, .. } = list.deleted.remove(d);
            let again = |s: &Step| {
                step.said_as
                    .iter()
                    .chain([&step.text])
                    .any(|t| s.reads_as(t))
            };
            if let Some(i) = list.steps.iter().position(again) {
                return Ok(list.steps[i].clone());
            }
            list.steps.insert(at.min(list.steps.len()), step.clone());
            said.push(lines::step(Change::Restored, list, &step));
            Ok(step)
        })
    }

    // A due list stays where it is, so its steps come due there. A set-aside list stays set aside
    // with its settled steps and hands over only those still to decide. Any other list keyed
    // `from` joins, its session ended or not; the first becomes the new key's list when it has
    // none.
    pub fn joined(
        &self,
        from: &Key,
        to: &Key,
        work: &Work,
        now: DateTime<Local>,
    ) -> Result<(), Error> {
        if from == to {
            return Ok(());
        }
        self.apply(now, |lists, _| {
            let mut whole: Option<List> = None;
            let mut set_aside_work: Option<Work> = None;
            let mut steps = Vec::new();
            let mut gone = Vec::new();
            let mut i = 0;
            while i < lists.len() {
                let list = &mut lists[i];
                if list.key != *from || list.is_due() {
                    i += 1;
                } else if list.stage() == Stage::SetAside {
                    let (open, settled): (Vec<Step>, Vec<Step>) = std::mem::take(&mut list.steps)
                        .into_iter()
                        .partition(|s| matches!(s.status, Status::Open | Status::Suggested));
                    list.steps = settled;
                    steps.extend(open);
                    set_aside_work.get_or_insert_with(|| list.work.clone());
                    i += 1;
                } else {
                    let mut moving = lists.remove(i);
                    steps.append(&mut moving.steps);
                    gone.append(&mut moving.deleted);
                    whole.get_or_insert(moving);
                }
            }
            if steps.is_empty() && gone.is_empty() {
                return Ok(());
            }
            let j = live_at(lists, to).unwrap_or_else(|| {
                let base =
                    whole.unwrap_or_else(|| List::new(to, &set_aside_work.unwrap_or_default()));
                lists.push(List {
                    key: to.clone(),
                    session_ended: String::new(),
                    closed: String::new(),
                    alerted: String::new(),
                    live_alerted: String::new(),
                    ..base
                });
                lists.len() - 1
            });
            let target = &mut lists[j];
            target.work = filled(work, &target.work);
            for step in steps {
                target.fold(step);
            }
            target.deleted.append(&mut gone);
            Ok(())
        })
    }

    pub fn session_ended(&self, key: &Key, now: DateTime<Local>) -> Result<(), Error> {
        self.apply(now, |lists, _| {
            if let Some(i) = live_at(lists, key) {
                lists[i].session_ended = stamp(now);
            }
            Ok(())
        })
    }

    // `at` is when the forge says it merged, or empty for now.
    pub fn merged(&self, pull: &str, at: &str, now: DateTime<Local>) -> Result<(), Error> {
        let key = pull_url(pull);
        let at = match at {
            "" => stamp(now),
            at => at.to_string(),
        };
        self.apply(now, |lists, _| {
            for list in lists
                .iter_mut()
                .filter(|l| l.key == key && l.merged.is_empty())
            {
                list.merged.clone_from(&at);
            }
            Ok(())
        })
    }

    pub fn closed(&self, pull: &str, now: DateTime<Local>) -> Result<(), Error> {
        let key = pull_url(pull);
        self.apply(now, |lists, _| {
            let open = lists
                .iter_mut()
                .filter(|l| l.key == key && l.merged.is_empty() && l.closed.is_empty());
            for list in open {
                list.closed = stamp(now);
            }
            Ok(())
        })
    }

    pub fn reopened(&self, pull: &str, now: DateTime<Local>) -> Result<(), Error> {
        let key = pull_url(pull);
        self.apply(now, |lists, _| {
            let aside = lists
                .iter_mut()
                .filter(|l| l.key == key && l.stage() == Stage::SetAside);
            for list in aside {
                list.closed.clear();
            }
            Ok(())
        })
    }

    pub fn prune(&self, now: DateTime<Local>) -> Result<(), Error> {
        let old = |stamp: &str| when(stamp).is_some_and(|at| now - at >= Duration::days(KEEP_DAYS));
        self.apply(now, |lists, _| {
            for list in lists.iter_mut() {
                list.deleted.retain(|d| !old(&d.deleted));
                list.steps.retain(|s| {
                    let settled = matches!(s.status, Status::Done | Status::Dropped);
                    !settled || !old(&s.changed)
                });
            }
            lists.retain(|l| l.stage() != Stage::SetAside || !old(&l.changed));
            Ok(())
        })
    }

    // Every due list is stamped, also one with nothing open yet, so a step stated after the
    // merge shows on its card without an alert of its own.
    pub fn take_alerts(&self, now: DateTime<Local>) -> Result<Vec<List>, Error> {
        self.apply(now, |lists, _| {
            let mut told = Vec::new();
            for list in lists
                .iter_mut()
                .filter(|l| l.is_due() && l.alerted.is_empty())
            {
                list.alerted = stamp(now);
                if list.counts().0 > 0 {
                    told.push(list.clone());
                }
            }
            Ok(told)
        })
    }

    pub fn take_live_alert(
        &self,
        pull: &str,
        tag: &str,
        now: DateTime<Local>,
    ) -> Result<Option<List>, Error> {
        if tag.trim().is_empty() {
            return Ok(None);
        }
        let key = pull_url(pull);
        self.apply(now, |lists, _| {
            let Some(list) = lists.iter_mut().find(|l| l.key == key) else {
                return Ok(None);
            };
            if !list.live_alerted.is_empty() || !list.steps.iter().any(Step::open_before) {
                return Ok(None);
            }
            list.live_alerted = stamp(now);
            Ok(Some(list.clone()))
        })
    }
}

fn unreadable(file: &Path, e: &str) -> String {
    format!(
        "{} cannot be read: {e}. Nothing is saved to it until it can be.",
        file.display()
    )
}

// Starting empty over it would lose every step at the next save, so it is moved out of the way.
fn set_aside(file: &Path, e: &str, kept: &mut Kept) {
    let mut aside = file.with_extension("json.bad");
    if aside.exists() {
        aside = file.with_extension(format!("json.bad.{}", Local::now().timestamp()));
    }
    match std::fs::rename(file, &aside) {
        Ok(()) => {
            kept.unread = Some(format!(
                "It could not be read, so it was moved to {}. The lists start empty until it is \
fixed and moved back.",
                aside.display()
            ));
        }
        Err(moved) => {
            let why = format!("{e}, and it could not be moved aside: {moved}");
            kept.unread = Some(unreadable(file, &why));
            kept.locked = true;
        }
    }
}
