// Reviews that run in the session that works on a branch, outside any Dispatch conversation. What
// happens to one is written down before anything is typed, so a restart never asks twice.

use crate::dispatch::{review_counted, write_private, ReviewMark, ReviewPin, ReviewedPull};
use chrono::{DateTime, Duration, Local};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;

const ID_LEN: usize = 10;
const KEEP_DAYS: i64 = 90;
const KEEP_OF_A_BRANCH: usize = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    // Yardbell would start it, and waits for the person's yes.
    Offered,
    #[default]
    Waiting,
    Reading,
    Done,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub at: String,
    pub to: String,
    pub findings: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub id: String,
    pub machine: String,
    // The session that reviews. Empty until one is started for a branch without a session.
    pub name: String,
    pub path: String,
    pub branch: String,
    pub ticket: String,
    pub stage: Stage,
    // A read-only session that was started for this review alone.
    pub fresh: bool,
    // It has to be such a session, also when one works on the branch.
    pub separate: bool,
    // Yardbell asked, because of new commits.
    pub by_itself: bool,
    pub asked: String,
    pub started: String,
    pub done: String,
    // Why it waits, or why nothing came of it.
    pub note: String,
    // The session was seen at work on it, so a report in its last reply is this review's.
    pub began: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<ReviewedPull>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<ReviewPin>,
    // The report that was already in the session's last reply when it was asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<Value>,
    // How the code stood when the review ended against the code it began with.
    pub standing: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent: Option<Sent>,
}

impl Review {
    pub fn open(&self) -> bool {
        matches!(self.stage, Stage::Offered | Stage::Waiting | Stage::Reading)
    }

    pub fn is_of(&self, machine: &str, path: &str, branch: &str) -> bool {
        self.machine == machine && self.path == path && self.branch == branch
    }

    pub fn findings(&self) -> &[Value] {
        self.report
            .as_ref()
            .and_then(|r| r["findings"].as_array())
            .map_or(&[], Vec::as_slice)
    }

    fn mark(&self) -> Option<ReviewMark> {
        let ready = || {
            self.report
                .as_ref()
                .is_some_and(|r| r["verdict"] == "ready")
        };
        let (state, at) = match self.stage {
            Stage::Offered => ("asking", &self.asked),
            Stage::Waiting => ("queued", &self.asked),
            Stage::Reading => ("reviewing", &self.started),
            Stage::Done if ready() => ("ready", &self.done),
            Stage::Done => ("changes", &self.done),
            Stage::Failed => return None,
        };
        let findings = self.findings();
        let pin = self.pin.clone().unwrap_or_default();
        let pushed = self.pull.as_ref().map(|p| p.head.clone());
        // An agent that reads its own work does not decide about a merge that nobody looks at.
        let read_whole = self.fresh && self.standing == "same" && pin.changes.is_empty();
        Some(ReviewMark {
            machine: self.machine.clone(),
            path: self.path.clone(),
            branch: self.branch.clone(),
            state,
            findings: findings.len(),
            top: findings
                .first()
                .and_then(|f| f["severity"].as_str())
                .unwrap_or_default()
                .to_string(),
            counted: review_counted(findings),
            commit: pushed
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| pin.head.clone()),
            read: if read_whole { pin.head } else { String::new() },
            conversation: String::new(),
            review: self.id.clone(),
            at: at.clone(),
        })
    }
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

pub struct Reviews {
    file: PathBuf,
    // Oldest first.
    all: Mutex<Vec<Review>>,
    // Held while reviews are asked for and read, so two rounds never type into one session.
    pub round: tokio::sync::Mutex<()>,
}

impl Reviews {
    pub fn load(file: PathBuf) -> Reviews {
        let all = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "could not read {}; it starts empty", file.display());
                let _ = std::fs::rename(&file, file.with_extension("unreadable"));
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        Reviews {
            file,
            all: Mutex::new(all),
            round: tokio::sync::Mutex::new(()),
        }
    }

    // Nothing changes when it cannot be written down.
    fn change<T>(&self, edit: impl FnOnce(&mut Vec<Review>) -> T) -> Result<T, String> {
        let mut all = self.all.lock().expect("reviews lock");
        let mut next = all.clone();
        let out = edit(&mut next);
        if next != *all {
            let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
            write_private(&self.file, &bytes)
                .map_err(|e| format!("could not save {}: {e}", self.file.display()))?;
            *all = next;
        }
        Ok(out)
    }

    pub fn all(&self) -> Vec<Review> {
        self.all.lock().expect("reviews lock").clone()
    }

    pub fn get(&self, id: &str) -> Option<Review> {
        self.all().into_iter().find(|r| r.id == id)
    }

    // The new review, or the one of that branch that is still open. One that was only offered is
    // started by asking for it, and it follows what is pushed.
    pub fn ask(&self, mut review: Review, now: DateTime<Local>) -> Result<Review, String> {
        review.id = new_id();
        review.asked = now.to_rfc3339();
        self.change(|all| {
            let same = |r: &Review| r.is_of(&review.machine, &review.path, &review.branch);
            if let Some(open) = all.iter_mut().find(|r| r.open() && same(r)) {
                if open.stage == Stage::Offered {
                    open.stage = review.stage;
                    open.asked = review.asked.clone();
                    open.pull = review.pull.clone();
                    open.by_itself = review.by_itself;
                    open.separate |= review.separate;
                }
                return open.clone();
            }
            let oldest = now - Duration::days(KEEP_DAYS);
            all.retain(|r| r.open() || when(&r.asked).is_some_and(|at| at > oldest));
            let extra =
                (all.iter().filter(|r| same(r)).count() + 1).saturating_sub(KEEP_OF_A_BRANCH);
            let mut dropped = 0;
            all.retain(|r| {
                let drop = same(r) && dropped < extra;
                dropped += usize::from(drop);
                !drop
            });
            all.push(review.clone());
            review
        })
    }

    pub fn edit(&self, id: &str, edit: impl FnOnce(&mut Review)) -> Result<Option<Review>, String> {
        self.change(|all| {
            let review = all.iter_mut().find(|r| r.id == id)?;
            edit(review);
            Some(review.clone())
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.change(|all| all.retain(|r| r.id != id))
    }

    // Whether the session exists only to review, so it is not one that works on the branch.
    pub fn is_reviewer(&self, machine: &str, name: &str) -> bool {
        let all = self.all.lock().expect("reviews lock");
        all.iter()
            .any(|r| r.fresh && r.machine == machine && !name.is_empty() && r.name == name)
    }

    pub fn marks(&self) -> Vec<ReviewMark> {
        let all = self.all.lock().expect("reviews lock");
        all.iter().filter_map(Review::mark).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(branch: &str) -> Review {
        Review {
            machine: "hp".into(),
            name: "hp-app".into(),
            path: "/r/app".into(),
            branch: branch.into(),
            ..Review::default()
        }
    }

    fn report(verdict: &str, levels: &[&str]) -> Option<Value> {
        let findings: Vec<Value> = levels.iter().map(|l| json!({ "severity": l })).collect();
        Some(json!({ "verdict": verdict, "findings": findings }))
    }

    #[test]
    fn a_branch_has_one_open_review_and_keeps_its_last_ones() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("reviews.json");
        let reviews = Reviews::load(file.clone());
        let now = Local::now();
        let first = reviews.ask(of("eng-1"), now).unwrap();
        assert_eq!(reviews.ask(of("eng-1"), now).unwrap().id, first.id);
        assert_ne!(reviews.ask(of("eng-2"), now).unwrap().id, first.id);

        for _ in 0..KEEP_OF_A_BRANCH + 3 {
            let open = reviews.ask(of("eng-1"), now).unwrap();
            let done = reviews.edit(&open.id, |r| r.stage = Stage::Done).unwrap();
            assert_eq!(done.unwrap().stage, Stage::Done);
        }
        let of_branch = |r: &Reviews| r.all().iter().filter(|r| r.branch == "eng-1").count();
        assert_eq!(of_branch(&reviews), KEEP_OF_A_BRANCH);
        assert!(reviews.get(&first.id).is_none(), "the oldest goes first");
        assert_eq!(of_branch(&Reviews::load(file)), KEEP_OF_A_BRANCH);

        reviews
            .ask(of("eng-3"), now + Duration::days(KEEP_DAYS + 1))
            .unwrap();
        let left: Vec<String> = reviews.all().into_iter().map(|r| r.branch).collect();
        assert_eq!(left, ["eng-2", "eng-3"], "an open one is never too old");
    }

    #[test]
    fn a_mark_says_where_the_review_stands_and_only_a_separate_reader_vouches_for_a_commit() {
        let mut r = Review {
            pin: Some(ReviewPin {
                head: "abc".into(),
                ..ReviewPin::default()
            }),
            standing: "same".into(),
            ..of("eng-1")
        };
        assert_eq!(r.mark().unwrap().state, "queued");
        r.stage = Stage::Reading;
        assert_eq!(r.mark().unwrap().state, "reviewing");
        r.stage = Stage::Done;
        r.report = report("changes", &["high", "low"]);
        let mark = r.mark().unwrap();
        assert_eq!((mark.state, mark.top.as_str()), ("changes", "high"));
        assert_eq!(mark.counted, "1 high, 1 low");
        r.report = report("ready", &[]);
        let mark = r.mark().unwrap();
        assert_eq!((mark.state, mark.commit.as_str()), ("ready", "abc"));
        assert_eq!(mark.read, "", "it read its own work");
        r.fresh = true;
        assert_eq!(r.mark().unwrap().read, "abc");
        r.stage = Stage::Failed;
        assert!(r.mark().is_none(), "the review before it still shows");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("reviews.json");
        std::fs::write(&file, "{").unwrap();
        assert!(Reviews::load(file.clone()).all().is_empty());
        assert!(file.with_extension("unreadable").exists());
    }
}
