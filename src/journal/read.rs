use super::{Entry, Journal, Who};
use chrono::{DateTime, Duration, FixedOffset, Local};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Split};
use std::path::{Path, PathBuf};

pub(super) const BLOCK: u64 = 64 * 1024;
const PLACES_READ: usize = 10_000;
const PLACES_SHOWN: usize = 30;
// Lines read for one page at most, so a search for a rare word answers and can be continued.
pub(super) const SCAN: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Pulls,
    Runs,
    Sessions,
    Decisions,
    Settings,
}

pub(super) const KINDS: [Kind; 5] = [
    Kind::Pulls,
    Kind::Runs,
    Kind::Sessions,
    Kind::Decisions,
    Kind::Settings,
];

impl Kind {
    pub fn holds(self, e: &Entry) -> bool {
        let starts = |names: &[&str]| names.iter().any(|n| e.what.starts_with(n));
        let is = |names: &[&str]| names.contains(&e.what.as_str());
        let step = |tools: &[&str]| tools.contains(&e.tool.as_str());
        match self {
            Kind::Pulls => e.pull.is_some() || starts(&["pull.", "main.", "repair."]),
            Kind::Runs => {
                !e.run.is_empty()
                    || starts(&["run.", "trigger.", "linear."])
                    || step(&["run_pipeline", "answer_run", "run_trigger"])
            }
            Kind::Sessions => {
                starts(&["session.", "message.", "review.", "branch.", "worktree."])
                    || starts(&["step.", "ai."]) && !e.session.is_empty()
                    || step(&["start_session", "review_session", "scan_folder"])
            }
            Kind::Decisions => {
                starts(&["step.", "stop.", "followup.", "mode.", "todo.", "ai."])
                    || starts(&["deploy_step.", "deploy_steps."])
                    || is(&[
                        "pull.approved",
                        "run.approved",
                        "run.rejected",
                        "run.answered",
                        "review.settled",
                        "tool.accepted",
                        "log.deleted",
                    ])
                    || is(&["pull.merged"]) && e.who == Who::You
            }
            Kind::Settings => {
                starts(&["settings."])
                    || step(&[
                        "change_settings",
                        "save_pipeline",
                        "set_pipeline_enabled",
                        "save_connector",
                        "save_task",
                        "remember",
                    ])
                    || is(&["log.expired"])
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub who: Option<Who>,
    pub kind: Option<Kind>,
    // A machine, a repository or a folder.
    pub place: String,
    pub text: String,
    // Also what says little.
    pub all: bool,
    // The kinds that are left out by the settings.
    pub without: Vec<Kind>,
    pub from: Option<DateTime<Local>>,
    pub to: Option<DateTime<Local>>,
}

impl Filter {
    pub(crate) fn holds(&self, e: &Entry) -> bool {
        (self.all || !e.is_quiet())
            && !self.leaves_out(e)
            && self.who.is_none_or(|who| e.who == who)
            && self.kind.is_none_or(|kind| kind.holds(e))
            && (self.place.is_empty() || at_place(e, &self.place.to_lowercase()))
            && in_time(e, self.from, self.to)
            && says(e, &self.text)
    }

    // An entry of two kinds stays while one of them is shown. Who deleted what always stays, as
    // the person was promised a line of it.
    fn leaves_out(&self, e: &Entry) -> bool {
        if matches!(e.what.as_str(), "log.deleted" | "log.expired") {
            return false;
        }
        let mut kinds = KINDS.iter().filter(|kind| kind.holds(e)).peekable();
        kinds.peek().is_some() && kinds.all(|kind| self.without.contains(kind))
    }
}

fn in_time(e: &Entry, from: Option<DateTime<Local>>, to: Option<DateTime<Local>>) -> bool {
    if from.is_none() && to.is_none() {
        return true;
    }
    let Some(at) = time(&e.at) else {
        return false;
    };
    from.is_none_or(|from| at >= from) && to.is_none_or(|to| at < to)
}

pub(super) fn last_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

// A checkout's folder carries the name of its repository, so acme/demo-app also finds what
// happened in work/demo-app and in the worktrees below it.
fn at_place(e: &Entry, place: &str) -> bool {
    let repo = e.pull.as_ref().map(|p| p.repo.to_lowercase());
    let repo = repo.unwrap_or_default();
    let folder = e.folder.to_lowercase();
    e.machine.to_lowercase() == place
        || folder == place
        || folder.split('/').any(|part| part == last_of(place))
        || repo == place
        || last_of(&repo) == place
}

fn says(e: &Entry, text: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let pull = e.pull.clone().unwrap_or_default();
    let number = match pull.forge.as_str() {
        "" => String::new(),
        "gitlab" => format!("!{}", pull.number),
        _ => format!("#{}", pull.number),
    };
    let all = [
        &e.text,
        &e.outside,
        &e.from,
        &e.machine,
        &e.session,
        &e.folder,
        &e.branch,
        &e.run,
        &e.ticket,
        &e.commit,
        &e.release,
        &pull.title,
        &pull.repo,
        &pull.url,
        &number,
    ]
    .map(|s| s.to_lowercase())
    .join("\n");
    text.to_lowercase()
        .split_whitespace()
        .all(|word| all.contains(word))
}

pub fn time(at: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(at).ok()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: String,
    #[serde(flatten)]
    pub entry: Entry,
    // How many equal entries in a row this line stands for, and when the first of them was.
    pub count: usize,
    pub since: String,
    // Where to read on after this line and every entry folded into it.
    #[serde(skip)]
    pub next: Cursor,
}

// Newest first. The cursor is there while there may be more to read.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Page {
    pub entries: Vec<Line>,
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
}

pub(super) fn same(a: &Entry, b: &Entry) -> bool {
    let day = |e: &Entry| e.at.get(..10).map(str::to_string);
    let url = |e: &Entry| e.pull.as_ref().map(|p| p.url.clone());
    (a.who, &a.what, &a.text, a.how) == (b.who, &b.what, &b.text, b.how)
        && (&a.machine, &a.session, &a.run) == (&b.machine, &b.session, &b.run)
        && (&a.conversation, &a.ticket, &a.commit) == (&b.conversation, &b.ticket, &b.commit)
        && a.answer == b.answer
        && url(a) == url(b)
        && day(a) == day(b)
}

// Where a line starts: its month's file and the byte in it. New entries go at the end of their
// month and a delete removes whole months, so this stays right while its month is there.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    month: String,
    at: u64,
}

impl Cursor {
    pub fn parse(text: &str) -> Option<Cursor> {
        let (month, at) = text.split_once(':')?;
        Some(Cursor {
            month: is_month(month).then(|| month.to_string())?,
            at: at.parse().ok()?,
        })
    }
}

impl std::fmt::Display for Cursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.month, self.at)
    }
}

pub(crate) fn is_month(text: &str) -> bool {
    text.len() == 7
        && text.char_indices().all(|(i, c)| match i {
            4 => c == '-',
            _ => c.is_ascii_digit(),
        })
}

impl Journal {
    pub fn page(&self, filter: &Filter, after: Option<&Cursor>, limit: usize) -> Page {
        let mut page = Page::default();
        let walk = match (after, filter.to) {
            (None, Some(to)) => self.walk_before(to),
            _ => self.walk(after),
        };
        let Some(mut walk) = walk else {
            return page;
        };
        let mut last: Option<Cursor> = None;
        let mut read = 0;
        let over = |e: &Entry| filter.from.is_some_and(|from| long_before(e, from));
        for (at, entry) in walk.by_ref() {
            if entry.as_ref().is_some_and(over) {
                break;
            }
            if let Some(entry) = entry.filter(|e| filter.holds(e)) {
                let equal = page.entries.last_mut();
                let equal = equal.filter(|line| same(&line.entry, &entry));
                if let Some(line) = equal {
                    line.count += 1;
                    line.since = entry.at;
                    line.next = at.clone();
                } else if page.entries.len() == limit {
                    page.cursor = last.map(|c| c.to_string());
                    break;
                } else {
                    page.entries.push(Line {
                        id: at.to_string(),
                        count: 1,
                        since: entry.at.clone(),
                        next: at.clone(),
                        entry,
                    });
                }
            }
            read += 1;
            if read == SCAN {
                page.cursor = Some(at.to_string());
                break;
            }
            last = Some(at);
        }
        page.unread = walk.unread;
        page
    }

    // The repositories that the newest entries are about, by name. A folder that is not a checkout
    // of one of them goes by the project it is in.
    pub fn places(&self) -> Vec<String> {
        let Some(walk) = self.walk(None) else {
            return Vec::new();
        };
        let (mut repos, mut folders) = (BTreeMap::new(), BTreeMap::new());
        for (_, entry) in walk.take(PLACES_READ) {
            let Some(entry) = entry else {
                continue;
            };
            if let Some(pull) = entry.pull.filter(|p| !p.repo.is_empty()) {
                *repos.entry(pull.repo).or_insert(0) += 1;
            }
            if !entry.folder.is_empty() {
                *folders.entry(entry.folder).or_insert(0) += 1;
            }
        }
        let known: Vec<String> = repos.keys().map(|r| last_of(r).to_lowercase()).collect();
        for (folder, count) in folders {
            let of_a_repo = |part: &str| known.contains(&part.to_lowercase());
            let project = folder.trim_start_matches('/').split('/').next();
            if folder.split('/').any(of_a_repo) {
                continue;
            }
            *repos
                .entry(project.unwrap_or_default().to_string())
                .or_insert(0) += count;
        }
        let mut places: Vec<(String, usize)> = repos.into_iter().collect();
        places.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        places.truncate(PLACES_SHOWN);
        let mut names: Vec<String> = places.into_iter().map(|(name, _)| name).collect();
        names.sort();
        names
    }

    // Everything since then, oldest first.
    pub fn since(&self, from: DateTime<Local>) -> Vec<Entry> {
        self.between(from, None)
    }

    pub(super) fn between(&self, from: DateTime<Local>, to: Option<DateTime<Local>>) -> Vec<Entry> {
        let walk = match to {
            Some(to) => self.walk_before(to),
            None => self.walk(None),
        };
        let mut entries: Vec<Entry> = walk
            .into_iter()
            .flatten()
            .filter_map(|(_, entry)| entry)
            .take_while(|e| !long_before(e, from))
            .filter(|e| time(&e.at).is_some_and(|at| at >= from && to.is_none_or(|to| at < to)))
            .collect();
        entries.reverse();
        entries
    }

    // When the log begins.
    pub fn begins(&self) -> Option<DateTime<Local>> {
        let entry = self.forward(None, None).next()?;
        time(&entry.at).map(|at| at.with_timezone(&Local))
    }

    // From the end of the month that this time is in.
    pub(super) fn walk_before(&self, to: DateTime<Local>) -> Option<Walk> {
        self.walk(Some(&Cursor {
            month: to.format("%Y-%m").to_string(),
            at: u64::MAX,
        }))
    }

    pub(super) fn walk(&self, after: Option<&Cursor>) -> Option<Walk> {
        let dir = self.dir()?.to_path_buf();
        let mut months = month_names(&dir);
        months.retain(|month| after.is_none_or(|c| *month <= c.month));
        Some(Walk {
            dir,
            months,
            after: after.cloned(),
            open: None,
            unread: Vec::new(),
        })
    }
}

pub(super) fn month_names(dir: &Path) -> Vec<String> {
    let mut months: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let month = name.strip_suffix(".jsonl")?;
            is_month(month).then(|| month.to_string())
        })
        .collect();
    months.sort();
    months
}

pub(super) fn month_file(dir: &Path, month: &str) -> PathBuf {
    dir.join(format!("{month}.jsonl"))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Month {
    pub month: String,
    pub bytes: u64,
    pub unread: bool,
}

impl Month {
    pub(super) fn of(dir: &Path, month: String) -> Option<Month> {
        let path = month_file(dir, &month);
        let file = match std::fs::metadata(&path) {
            Ok(file) if file.is_file() => file,
            // A delete took it after the months were listed.
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            _ => {
                return Some(Month {
                    month,
                    bytes: 0,
                    unread: true,
                })
            }
        };
        let unread = match File::open(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            opened => opened.is_err(),
        };
        Some(Month {
            month,
            bytes: file.len(),
            unread,
        })
    }
}

// Entries are written in the order they happen, give or take one that waited for the disk.
pub(super) fn long_before(e: &Entry, from: DateTime<Local>) -> bool {
    time(&e.at).is_some_and(|at| at < from - Duration::hours(1))
}

pub(super) struct Walk {
    dir: PathBuf,
    months: Vec<String>,
    after: Option<Cursor>,
    open: Option<(String, Backward)>,
    pub(super) unread: Vec<String>,
}

impl Iterator for Walk {
    type Item = (Cursor, Option<Entry>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some((month, lines)) = &mut self.open {
                match lines.back() {
                    Ok(Some((at, line))) => {
                        let month = month.clone();
                        return Some((Cursor { month, at }, parsed(&line)));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, "the action log of {month} cannot be read");
                        self.unread.push(month.clone());
                    }
                }
            }
            let month = self.months.pop()?;
            let until = self
                .after
                .as_ref()
                .filter(|c| c.month == month)
                .map(|c| c.at);
            match Backward::open(&month_file(&self.dir, &month), until) {
                Ok(lines) => self.open = Some((month, lines)),
                // A delete took it after the months were listed.
                Err(e) if e.kind() == ErrorKind::NotFound => self.open = None,
                Err(e) => {
                    tracing::warn!(error = %e, "the action log of {month} cannot be read");
                    self.open = None;
                    self.unread.push(month);
                }
            }
        }
    }
}

pub struct Forward {
    dir: PathBuf,
    months: std::vec::IntoIter<String>,
    from: Option<DateTime<Local>>,
    to: Option<DateTime<Local>>,
    open: Option<(String, Split<BufReader<File>>)>,
    pub unread: Vec<String>,
}

impl Forward {
    pub(super) fn new(
        dir: PathBuf,
        mut months: Vec<String>,
        from: Option<DateTime<Local>>,
        to: Option<DateTime<Local>>,
    ) -> Forward {
        let month = |at: DateTime<Local>| at.format("%Y-%m").to_string();
        let (first, last) = (from.map(month), to.map(month));
        months.retain(|m| {
            first.as_ref().is_none_or(|first| m >= first)
                && last.as_ref().is_none_or(|last| m <= last)
        });
        Forward {
            dir,
            months: months.into_iter(),
            from,
            to,
            open: None,
            unread: Vec::new(),
        }
    }
}

impl Iterator for Forward {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            if let Some((month, lines)) = &mut self.open {
                match lines.next() {
                    Some(Ok(line)) => match parsed(&line) {
                        Some(e) if in_time(&e, self.from, self.to) => return Some(e),
                        _ => continue,
                    },
                    Some(Err(e)) => {
                        tracing::warn!(error = %e, "the action log of {month} cannot be read");
                        self.unread.push(month.clone());
                    }
                    None => {}
                }
            }
            self.open = None;
            let month = self.months.next()?;
            match File::open(month_file(&self.dir, &month)) {
                Ok(file) => {
                    let lines = BufReader::with_capacity(BLOCK as usize, file).split(b'\n');
                    self.open = Some((month, lines));
                }
                // A delete took it after the months were listed.
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    tracing::warn!(error = %e, "the action log of {month} cannot be read");
                    self.unread.push(month);
                }
            }
        }
    }
}

fn parsed(line: &[u8]) -> Option<Entry> {
    serde_json::from_slice::<Entry>(line)
        .ok()
        .filter(|e| !e.what.is_empty() && time(&e.at).is_some())
}

// The lines of a file from the last to the first, without holding the file in memory.
struct Backward {
    file: File,
    start: u64,
    held: Vec<u8>,
}

impl Backward {
    fn open(path: &Path, until: Option<u64>) -> std::io::Result<Backward> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Backward {
            file,
            start: until.map_or(len, |until| until.min(len)),
            held: Vec::new(),
        })
    }

    fn back(&mut self) -> std::io::Result<Option<(u64, Vec<u8>)>> {
        loop {
            let body = self.held.strip_suffix(b"\n").unwrap_or(&self.held);
            if let Some(end) = body.iter().rposition(|b| *b == b'\n') {
                let line = body[end + 1..].to_vec();
                self.held.truncate(end + 1);
                return Ok(Some((self.start + end as u64 + 1, line)));
            }
            if self.start == 0 {
                let line = body.to_vec();
                let more = !self.held.is_empty();
                self.held.clear();
                return Ok(more.then_some((0, line)));
            }
            let size = self.start.min(BLOCK);
            let mut block = vec![0; size as usize];
            self.file.seek(SeekFrom::Start(self.start - size))?;
            self.file.read_exact(&mut block)?;
            self.start -= size;
            block.append(&mut self.held);
            self.held = block;
        }
    }
}
