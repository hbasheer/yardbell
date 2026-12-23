use crate::pipeline::record::PrRef;
use crate::pulls::risk::Level;
use crate::pulls::PullView;
use chrono::{DateTime, Local, SecondsFormat};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod ai;
pub mod count;
mod delete;
pub mod deploy_steps;
pub mod mode;
pub mod numbers;
pub mod pulls;
pub mod read;
pub mod runs;
pub mod sessions;
pub mod settings;
pub mod shipped;
pub mod steps;
#[cfg(test)]
mod tests;
pub mod tickets;

pub use delete::{Cut, Delete, Deleted};
pub use read::{Cursor, Filter, Forward, Kind, Line, Month, Page};

const KEPT_WAITING: usize = 1000;
const RETRY: Duration = Duration::from_secs(30);
const FLUSH: Duration = Duration::from_secs(2);
const MAX_TEXT: usize = 500;
const STOPPED_FOR: Duration = Duration::from_secs(600);

// True, but not worth a line of their own to somebody who looks at what happened.
const QUIET: [&str; 7] = [
    "session.idle",
    "run.resumed",
    "linear.left",
    "pull.checks",
    "pull.ready",
    "pull.shipped",
    "pull.live",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Who {
    #[serde(rename = "you")]
    You,
    #[serde(rename = "dispatch")]
    Dispatch,
    #[serde(rename = "ai")]
    Ai,
    #[serde(rename = "pipeline")]
    Pipeline,
    #[serde(rename = "trigger")]
    Trigger,
    #[default]
    #[serde(rename = "yardbell")]
    Yardbell,
    #[serde(rename = "outside tool")]
    OutsideTool,
}

// How a pull request got the yes that let it be merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    OneTap,
    Card,
    Forge,
    Automatic,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PullNote {
    pub forge: String,
    pub number: u64,
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub repo: String,
}

impl PullNote {
    pub fn at(url: &str) -> Option<PullNote> {
        PrRef::parse(url).map(|p| PullNote {
            forge: p.forge,
            number: p.number,
            url: url.to_string(),
            title: String::new(),
            repo: p.project,
        })
    }
}

impl From<&PullView> for PullNote {
    fn from(p: &PullView) -> PullNote {
        PullNote {
            forge: p.forge.clone(),
            number: p.number,
            url: p.url.clone(),
            title: p.title.clone(),
            repo: PrRef::parse(&p.url).map(|r| r.project).unwrap_or_default(),
        }
    }
}

// One line of the log. `text` is Yardbell's own sentence. What somebody else wrote, such as an
// agent's answer or an error from a machine, goes in `outside`, so a reader can tell them apart.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub at: String,
    pub who: Who,
    pub what: String,
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub outside: String,
    // The outside tool that acted or asked, by the name it gave.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    // What kind of step this was, such as start_session.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tool: String,
    // The part of the settings that changed.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub area: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub machine: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub session: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub branch: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub run: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pipeline: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub conversation: String,
    // The remembered answer this line is about, by its id in ai_answers.json.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub answer: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ticket: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullNote>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risk: Option<Level>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub how: Option<How>,
    // Seconds between the page showing what is approved and the approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<u32>,
    // Why it happened, as a word that can be counted, such as no_result.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub merged: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub release: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
}

pub fn stamp(at: DateTime<Local>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, false)
}

impl Entry {
    pub fn by(who: Who, what: &str, text: impl Into<String>) -> Entry {
        Entry {
            at: stamp(Local::now()),
            who,
            what: what.to_string(),
            text: text.into(),
            ..Entry::default()
        }
    }

    // By whoever the running work is for: the person in a request of a page, Yardbell itself in
    // the background. Inside a step the step already has its line, so this one is quiet.
    pub fn acted(what: &str, text: impl Into<String>) -> Entry {
        let acting = acting_now();
        Entry {
            quiet: acting.step,
            from: acting.from,
            ..Entry::by(acting.who, what, text)
        }
    }

    pub fn at(mut self, at: DateTime<Local>) -> Entry {
        self.at = stamp(at);
        self
    }

    pub fn outside(mut self, text: impl Into<String>) -> Entry {
        self.outside = text.into();
        self
    }

    pub fn from(mut self, tool: &str) -> Entry {
        self.from = tool.to_string();
        self
    }

    pub fn tool(mut self, tool: &str) -> Entry {
        self.tool = tool.to_string();
        self
    }

    pub fn area(mut self, area: &str) -> Entry {
        self.area = area.to_string();
        self
    }

    pub fn machine(mut self, machine: &str) -> Entry {
        self.machine = machine.to_string();
        self
    }

    pub fn session(mut self, machine: &str, name: &str) -> Entry {
        self.machine = machine.to_string();
        self.session = name.to_string();
        self
    }

    pub fn folder(mut self, folder: &str) -> Entry {
        self.folder = folder.to_string();
        self
    }

    pub fn branch(mut self, branch: &str) -> Entry {
        self.branch = branch.to_string();
        self
    }

    pub fn run(mut self, id: &str, pipeline: &str) -> Entry {
        self.run = id.to_string();
        self.pipeline = pipeline.to_string();
        self
    }

    pub fn conversation(mut self, id: &str) -> Entry {
        self.conversation = id.to_string();
        self
    }

    pub fn answer(mut self, id: &str) -> Entry {
        self.answer = id.to_string();
        self
    }

    pub fn ticket(mut self, ticket: &str) -> Entry {
        self.ticket = ticket.to_string();
        self
    }

    pub fn pull(mut self, pull: &PullView) -> Entry {
        self.pull = Some(pull.into());
        self.commit = pull.head.clone();
        self.risk = pull.risk.as_ref().map(|r| r.level);
        self
    }

    pub fn pull_at(mut self, url: &str) -> Entry {
        self.pull = PullNote::at(url);
        self
    }

    pub fn commit(mut self, commit: &str) -> Entry {
        self.commit = commit.to_string();
        self
    }

    pub fn how(mut self, how: How) -> Entry {
        self.how = Some(how);
        self
    }

    pub fn read(mut self, seconds: Option<u32>) -> Entry {
        self.read = seconds;
        self
    }

    pub fn why(mut self, why: &str) -> Entry {
        self.why = why.to_string();
        self
    }

    pub fn quiet(mut self, quiet: bool) -> Entry {
        self.quiet = quiet;
        self
    }

    pub fn is_quiet(&self) -> bool {
        self.quiet || QUIET.contains(&self.what.as_str())
    }
}

#[derive(Clone, Default)]
struct Acting {
    who: Who,
    from: String,
    step: bool,
}

tokio::task_local! {
    static ACTING: Acting;
}

fn acting_now() -> Acting {
    ACTING.try_with(Acting::clone).unwrap_or_default()
}

pub fn actor() -> Who {
    acting_now().who
}

// Says who the work inside is for. A task spawned inside forgets it, unless `inherited` wraps it.
pub async fn acting<F: Future>(who: Who, work: F) -> F::Output {
    let step = acting_now().step;
    let from = String::new();
    ACTING.scope(Acting { who, from, step }, work).await
}

pub async fn acting_for_tool<F: Future>(name: &str, work: F) -> F::Output {
    let acting = Acting {
        who: Who::OutsideTool,
        from: name.to_string(),
        step: false,
    };
    ACTING.scope(acting, work).await
}

pub async fn in_step<F: Future>(work: F) -> F::Output {
    let step = true;
    ACTING
        .scope(
            Acting {
                step,
                ..acting_now()
            },
            work,
        )
        .await
}

pub fn inherited<F: Future>(work: F) -> impl Future<Output = F::Output> {
    ACTING.scope(acting_now(), work)
}

// "2 h 10 min", or nothing for less than a minute.
fn span(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (h, m) if h <= 0 && m <= 0 => String::new(),
        (0, m) => format!("{m} min"),
        (h, _) if h >= 48 => format!("{} days", (h + 12) / 24),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

pub(crate) fn took(since: &str, now: DateTime<Local>) -> String {
    let minutes = read::time(since).map_or(0, |at| (now.fixed_offset() - at).num_minutes());
    match span(minutes).as_str() {
        "" => String::new(),
        span => format!(" after {span}"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub since: String,
    pub why: String,
    pub waiting: usize,
    pub lost: usize,
}

pub type Saved = Box<dyn Fn() -> Vec<String> + Send>;

enum Message {
    Write(Box<Entry>),
    Flush(SyncSender<()>),
    Delete(Delete, SyncSender<Result<Deleted, String>>),
}

type Stopped = HashMap<(String, String), Instant>;

struct Inner {
    dir: PathBuf,
    writer: Sender<Message>,
    problem: Arc<Mutex<Option<Problem>>>,
    stopped: Mutex<Stopped>,
    delete_number: Arc<AtomicU64>,
    deleted_merges: Arc<Mutex<delete::Merges>>,
}

// The record of what Yardbell did and what the person decided: one line of JSON per entry, one
// file per month. New entries go at the end of their month and a delete removes whole months, so
// a position in a file stays right while its month is there. A thread of its own writes, so
// recording never waits for the disk and never fails. The default one is off and records nothing.
#[derive(Clone, Default)]
pub struct Journal(Option<Arc<Inner>>);

impl Journal {
    pub fn start(dir: PathBuf, saved: Saved) -> Journal {
        let (writer, entries) = mpsc::channel();
        let problem = Arc::new(Mutex::new(None));
        let last = delete::LastDelete::load(&dir);
        let delete_number = Arc::new(AtomicU64::new(last.number));
        let deleted_merges = Arc::new(Mutex::new(delete::load_merges(&dir, Local::now())));
        let work = Writer {
            dir: dir.clone(),
            saved,
            waiting: VecDeque::new(),
            lost: BTreeMap::new(),
            problem: problem.clone(),
            keep: last.keep,
            delete_number: delete_number.clone(),
            deleted_merges: deleted_merges.clone(),
        };
        let started = std::thread::Builder::new()
            .name("journal".into())
            .spawn(move || work.run(entries));
        if let Err(e) = started {
            tracing::warn!(error = %e, "the action log is off: its writer did not start");
            return Journal(None);
        }
        Journal(Some(Arc::new(Inner {
            dir,
            writer,
            problem,
            stopped: Mutex::new(HashMap::new()),
            delete_number,
            deleted_merges,
        })))
    }

    pub fn record(&self, entry: Entry) {
        let Some(inner) = &self.0 else {
            return;
        };
        if entry.what == "session.stopped" {
            let mut stopped = inner.stopped.lock().expect("journal stopped lock");
            stopped.retain(|_, at| at.elapsed() < STOPPED_FOR);
            stopped.insert(
                (entry.machine.clone(), entry.session.clone()),
                Instant::now(),
            );
        }
        if inner.writer.send(Message::Write(Box::new(entry))).is_err() {
            tracing::warn!("an entry of the action log was lost: its writer has ended");
        }
    }

    // Waits until everything recorded so far has been written or has failed to be. It blocks, so
    // call it off the async threads.
    pub fn flush(&self) {
        let Some(inner) = &self.0 else {
            return;
        };
        let (done, wait) = mpsc::sync_channel(1);
        if inner.writer.send(Message::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(FLUSH);
        }
    }

    // Whether this session was stopped a moment ago, so that its end is not told twice.
    pub fn stopped_lately(&self, machine: &str, session: &str) -> bool {
        self.0.as_ref().is_some_and(|inner| {
            let stopped = inner.stopped.lock().expect("journal stopped lock");
            stopped
                .get(&(machine.to_string(), session.to_string()))
                .is_some_and(|at| at.elapsed() < STOPPED_FOR)
        })
    }

    pub fn problem(&self) -> Option<Problem> {
        self.0
            .as_ref()
            .and_then(|i| i.problem.lock().expect("journal problem lock").clone())
    }

    // Waits for the writer as long as the delete takes, so call it off the async threads.
    pub fn delete(&self, delete: Delete) -> Result<Deleted, String> {
        let Some(inner) = &self.0 else {
            return Err("the activity log is off".to_string());
        };
        let stopped = || "the activity log's writer has stopped".to_string();
        let (answer, wait) = mpsc::sync_channel(1);
        let asked = inner.writer.send(Message::Delete(delete, answer));
        asked.map_err(|_| stopped())?;
        wait.recv().map_err(|_| stopped())?
    }

    pub fn delete_number(&self) -> u64 {
        self.0
            .as_ref()
            .map_or(0, |i| i.delete_number.load(Ordering::SeqCst))
    }

    pub fn merge_deleted(&self, url: &str, now: DateTime<Local>) -> bool {
        self.0.as_ref().is_some_and(|i| {
            let merges = i.deleted_merges.lock().expect("journal merges lock");
            delete::remembered(&merges, url, now)
        })
    }

    pub fn months(&self) -> Vec<Month> {
        let Some(dir) = self.dir() else {
            return Vec::new();
        };
        let months = read::month_names(dir).into_iter();
        months.filter_map(|month| Month::of(dir, month)).collect()
    }

    pub fn forward(&self, from: Option<DateTime<Local>>, to: Option<DateTime<Local>>) -> Forward {
        let dir = self.dir().map(Path::to_path_buf).unwrap_or_default();
        let months = self.dir().map(read::month_names).unwrap_or_default();
        Forward::new(dir, months, from, to)
    }

    fn dir(&self) -> Option<&Path> {
        self.0.as_ref().map(|i| i.dir.as_path())
    }
}

struct Writer {
    dir: PathBuf,
    saved: Saved,
    waiting: VecDeque<Entry>,
    lost: BTreeMap<String, usize>,
    problem: Arc<Mutex<Option<Problem>>>,
    keep: String,
    delete_number: Arc<AtomicU64>,
    deleted_merges: Arc<Mutex<delete::Merges>>,
}

impl Writer {
    fn run(mut self, entries: Receiver<Message>) {
        loop {
            let first = match self.waiting.is_empty() {
                true => entries.recv().map_err(|_| RecvTimeoutError::Disconnected),
                false => entries.recv_timeout(RETRY),
            };
            let ended = matches!(first, Err(RecvTimeoutError::Disconnected));
            let mut flushed = Vec::new();
            for message in first.into_iter().chain(entries.try_iter()) {
                match message {
                    // It would bring back a month that a delete took.
                    Message::Write(entry) if month_of(&entry) < self.keep => {}
                    Message::Write(entry) => self.waiting.push_back(*entry),
                    Message::Flush(done) => flushed.push(done),
                    Message::Delete(delete, answer) => {
                        self.write();
                        let _ = answer.send(self.delete(&delete));
                    }
                }
            }
            self.write();
            for done in flushed {
                let _ = done.send(());
            }
            if ended {
                return;
            }
        }
    }

    fn write(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        match self.write_waiting() {
            Ok(()) => self.recovered(),
            Err(e) => self.failed(&e),
        }
    }

    fn write_waiting(&mut self) -> std::io::Result<()> {
        let saved = (self.saved)();
        let mut open: Option<(String, std::fs::File)> = None;
        while let Some(entry) = self.waiting.front() {
            let month = month_of(entry);
            if open.as_ref().is_none_or(|(m, _)| *m != month) {
                open = Some((month.clone(), open_month(&self.dir, &month)?));
            }
            let Some((_, file)) = open.as_mut() else {
                continue;
            };
            file.write_all(line_of(entry, &saved).as_bytes())?;
            self.waiting.pop_front();
        }
        if let Some((_, file)) = open {
            file.sync_data()?;
        }
        Ok(())
    }

    fn failed(&mut self, e: &std::io::Error) {
        while self.waiting.len() > KEPT_WAITING {
            let Some(entry) = self.waiting.pop_front() else {
                break;
            };
            *self.lost.entry(month_of(&entry)).or_default() += 1;
        }
        let mut problem = self.problem.lock().expect("journal problem lock");
        let since = match problem.as_ref() {
            Some(p) => p.since.clone(),
            None => {
                tracing::warn!(error = %e, "the action log cannot be written to {}", self.dir.display());
                stamp(Local::now())
            }
        };
        *problem = Some(Problem {
            since,
            why: e.to_string(),
            waiting: self.waiting.len(),
            lost: self.lost.values().sum(),
        });
    }

    fn recovered(&mut self) {
        let Some(was) = self.problem.lock().expect("journal problem lock").take() else {
            return;
        };
        tracing::info!("the action log is written again");
        let lost: usize = std::mem::take(&mut self.lost).into_values().sum();
        if lost > 0 {
            let text = format!(
                "{lost} entries are missing here: the log could not be written since {}",
                was.since
            );
            self.waiting
                .push_back(Entry::by(Who::Yardbell, "log.gap", text));
            self.write();
        }
    }
}

fn month_of(entry: &Entry) -> String {
    match entry.at.get(..7) {
        Some(month) if read::is_month(month) => month.to_string(),
        _ => Local::now().format("%Y-%m").to_string(),
    }
}

fn private_folder(dir: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

fn open_month(dir: &Path, month: &str) -> std::io::Result<std::fs::File> {
    private_folder(dir)?;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .open(read::month_file(dir, month))?;
    if file.seek(SeekFrom::End(0))? > 0 {
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            file.write_all(b"\n")?;
        }
    }
    Ok(file)
}

fn line_of(entry: &Entry, saved: &[String]) -> String {
    let value = serde_json::to_value(entry).unwrap_or_default();
    let value = tidied(crate::mcp_read::sweep(value, saved));
    format!("{value}\n")
}

fn tidied(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(one_line(&s)),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, tidied(v))).collect()),
        other => other,
    }
}

fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line: String = words
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    crate::pulls::clip(&line, MAX_TEXT)
}
