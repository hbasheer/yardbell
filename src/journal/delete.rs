use super::read::{self, month_file, time, Forward};
use super::shipped::merged_at;
use super::{month_of, private_folder, stamp, Entry, Problem, Who, Writer};
use chrono::{DateTime, Datelike, Duration, Local, Months};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::Ordering;

const DELETED: &str = "deleted.json";
const DELETED_MERGES: &str = "deleted-merges.json";
// Shipped looks for a release up to 30 days after its merge, so a merge it must not log again is
// remembered a day longer.
const MERGES_KEPT: i64 = 31;
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Cut {
    Before(String),
    Whole,
}

impl Cut {
    fn takes(&self, month: &str) -> bool {
        match self {
            Cut::Before(first_kept) => month < first_kept.as_str(),
            Cut::Whole => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Delete {
    pub cut: Cut,
    pub who: Who,
    pub kept_for: Option<u32>,
}

impl Delete {
    pub fn before(month: impl Into<String>, who: Who) -> Delete {
        Delete {
            cut: Cut::Before(month.into()),
            who,
            kept_for: None,
        }
    }

    pub fn whole(who: Who) -> Delete {
        Delete {
            cut: Cut::Whole,
            who,
            kept_for: None,
        }
    }

    // A month goes once all of it is older than the time the log is kept for.
    pub fn kept_for(months: u32, now: DateTime<Local>, who: Who) -> Delete {
        let first = now.date_naive().with_day(1);
        let kept = first.and_then(|first| first.checked_sub_months(Months::new(months)));
        let kept = kept.map(|day| day.format("%Y-%m").to_string());
        Delete {
            cut: Cut::Before(kept.unwrap_or_default()),
            who,
            kept_for: Some(months),
        }
    }
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Deleted {
    pub entries: u64,
    pub months: usize,
    pub unread: Vec<String>,
    pub delete_number: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LastDelete {
    pub(super) keep: String,
    pub(super) number: u64,
}

impl LastDelete {
    pub(super) fn load(dir: &Path) -> LastDelete {
        loaded(&dir.join(DELETED)).unwrap_or_default()
    }
}

pub(super) type Merges = BTreeMap<String, String>;

pub(super) fn load_merges(dir: &Path, now: DateTime<Local>) -> Merges {
    let mut merges: Merges = loaded(&dir.join(DELETED_MERGES)).unwrap_or_default();
    merges.retain(|_, at| recent(at, now));
    merges
}

pub(super) fn remembered(merges: &Merges, url: &str, now: DateTime<Local>) -> bool {
    merges.get(url).is_some_and(|at| recent(at, now))
}

fn remembered_since(now: DateTime<Local>) -> DateTime<Local> {
    now - Duration::days(MERGES_KEPT)
}

fn recent(at: &str, now: DateTime<Local>) -> bool {
    time(at).is_some_and(|at| at >= remembered_since(now))
}

fn remember(merges: &mut Merges, e: &Entry, now: DateTime<Local>) {
    let (Some(at), Some(pull)) = (merged_at(e), &e.pull) else {
        return;
    };
    if pull.url.is_empty() || at < remembered_since(now) {
        return;
    }
    let known = merges.get(&pull.url).and_then(|known| time(known));
    if known.is_none_or(|known| at > known) {
        merges.insert(pull.url.clone(), stamp(at));
    }
}

fn loaded<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!(error = %e, "could not read {}", path.display());
            return None;
        }
    };
    let value = serde_json::from_slice(&bytes);
    value
        .inspect_err(|e| tracing::warn!(error = %e, "could not read {}", path.display()))
        .ok()
}

fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let saved = serde_json::to_vec(value)
        .map_err(std::io::Error::from)
        .and_then(|bytes| {
            if let Some(dir) = path.parent() {
                private_folder(dir)?;
            }
            crate::dispatch::write_private(path, &bytes)
        });
    saved.map_err(|e| format!("could not save {}: {e}", path.display()))
}

fn month_number(month: &str) -> Option<usize> {
    if !read::is_month(month) {
        return None;
    }
    let number: usize = month[5..].parse().ok()?;
    (1..=12).contains(&number).then_some(number)
}

fn named(month: &str) -> String {
    match month_number(month) {
        Some(number) => format!("{} {}", MONTH_NAMES[number - 1], &month[..4]),
        None => month.to_string(),
    }
}

fn first_kept(cut: &Cut, now: DateTime<Local>) -> Result<String, String> {
    let this_month = now.format("%Y-%m").to_string();
    let Cut::Before(month) = cut else {
        return Ok(this_month);
    };
    if month_number(month).is_none() {
        return Err(format!("{month:?} is not a month, write it like 2026-12"));
    }
    if *month > this_month {
        let name = named(month);
        return Err(format!("deleting before {name} would take this month too"));
    }
    Ok(month.clone())
}

fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn counted(entries: u64) -> String {
    match entries {
        1 => "1 entry".to_string(),
        n => format!("{} entries", grouped(n)),
    }
}

pub(super) fn deleted_line(delete: &Delete, entries: u64) -> Entry {
    let what = match &delete.cut {
        Cut::Before(month) => format!("the log before {}", named(month)),
        Cut::Whole => "the whole log".to_string(),
    };
    let kept = match delete.kept_for {
        Some(months) => format!(", kept for {months} months"),
        None => String::new(),
    };
    let text = format!("Deleted {what}{kept}: {}", counted(entries));
    match delete.kept_for {
        Some(_) => Entry::by(delete.who, "log.expired", text).area("activity_log"),
        None => Entry::by(delete.who, "log.deleted", text),
    }
}

impl Writer {
    pub(super) fn delete(&mut self, delete: &Delete) -> Result<Deleted, String> {
        let now = Local::now();
        let keep = first_kept(&delete.cut, now)?;
        let mut going = read::month_names(&self.dir);
        going.retain(|month| delete.cut.takes(month));
        let waits = self.waiting.iter().any(|e| delete.cut.takes(&month_of(e)));
        if going.is_empty() && !waits {
            return Ok(Deleted {
                delete_number: self.delete_number.load(Ordering::SeqCst),
                ..Deleted::default()
            });
        }
        let (entries, unread, merges) = self.read_going(&delete.cut, &going, now);
        let millis = u64::try_from(now.timestamp_millis()).unwrap_or_default();
        let number = millis.max(self.delete_number.load(Ordering::SeqCst) + 1);
        self.save_delete(merges, LastDelete { keep, number })?;
        let removed = self.remove(&going);
        self.forget(&delete.cut);
        self.delete_number.store(number, Ordering::SeqCst);
        removed?;
        self.waiting.push_back(deleted_line(delete, entries));
        self.write();
        Ok(Deleted {
            entries,
            months: going.len(),
            unread,
            delete_number: number,
        })
    }

    fn read_going(
        &self,
        cut: &Cut,
        going: &[String],
        now: DateTime<Local>,
    ) -> (u64, Vec<String>, Merges) {
        let mut merges = self
            .deleted_merges
            .lock()
            .expect("journal merges lock")
            .clone();
        let mut files = Forward::new(self.dir.clone(), going.to_vec(), None, None);
        let waiting = self.waiting.iter().filter(|e| cut.takes(&month_of(e)));
        let mut entries = 0;
        for e in files.by_ref().chain(waiting.cloned()) {
            entries += 1;
            remember(&mut merges, &e, now);
        }
        merges.retain(|_, at| recent(at, now));
        (entries, files.unread, merges)
    }

    fn save_delete(&mut self, merges: Merges, last: LastDelete) -> Result<(), String> {
        let merges_file = self.dir.join(DELETED_MERGES);
        save(&merges_file, &merges)?;
        if let Err(e) = save(&self.dir.join(DELETED), &last) {
            // Nothing is removed, so a restart must not count this delete's merges as deleted.
            let was = self
                .deleted_merges
                .lock()
                .expect("journal merges lock")
                .clone();
            if let Err(back) = save(&merges_file, &was) {
                tracing::warn!(
                    error = %back,
                    "{DELETED_MERGES} still holds the merges of a delete that failed"
                );
            }
            return Err(e);
        }
        *self.deleted_merges.lock().expect("journal merges lock") = merges;
        self.keep = last.keep;
        Ok(())
    }

    fn remove(&self, going: &[String]) -> Result<(), String> {
        for month in going {
            match std::fs::remove_file(month_file(&self.dir, month)) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    let name = named(month);
                    return Err(format!("the log of {name} could not be deleted: {e}"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn forget(&mut self, cut: &Cut) {
        self.waiting.retain(|e| !cut.takes(&month_of(e)));
        self.lost.retain(|month, _| !cut.takes(month));
        let lost = self.lost.values().sum();
        let left = lost > 0 || !self.waiting.is_empty();
        let mut problem = self.problem.lock().expect("journal problem lock");
        *problem = problem.take().filter(|_| left).map(|was| Problem {
            waiting: self.waiting.len(),
            lost,
            ..was
        });
    }
}
