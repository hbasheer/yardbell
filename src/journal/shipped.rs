use super::read::{long_before, time, SCAN};
use super::{stamp, Entry, How, Journal, PullNote, Who};
use crate::pipeline::record::PrRef;
use crate::pulls::risk::Level;
use chrono::{DateTime, Duration, Local, NaiveTime};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

const DAYS: i64 = 7;
// A release is looked for up to 30 days after the merge, and has an entry of its own then.
const ADDED_WITHIN: i64 = 31;

// A pull request that was merged, put together from its entries in the log.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Merged {
    #[serde(flatten)]
    pub pull: PullNote,
    pub merged: String,
    pub says: String,
    pub who: Who,
    pub how: Option<How>,
    pub risk: Option<Level>,
    pub commit: String,
    pub release: String,
    pub release_url: String,
}

// Newest first. `older` is there while the log has merges from before these days.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Shipped {
    pub pulls: Vec<Merged>,
    pub older: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wanted {
    pub words: String,
    pub repo: String,
    pub unreleased: bool,
}

impl Wanted {
    pub fn keeps(&self, m: &Merged) -> bool {
        let repo = self.repo.trim();
        if !repo.is_empty() && !m.pull.repo.eq_ignore_ascii_case(repo) {
            return false;
        }
        if self.unreleased && !m.release.is_empty() {
            return false;
        }
        let words = self.words.trim().to_lowercase();
        if words.is_empty() {
            return true;
        }
        // A number finds that pull request whole, so #12 never also finds #123.
        let number = words.trim_start_matches(['#', '!']);
        if number.parse::<u64>().is_ok_and(|n| n == m.pull.number) {
            return true;
        }
        let said = [&m.pull.title, &m.says, &m.pull.repo];
        said.iter().any(|t| t.to_lowercase().contains(&words))
    }
}

pub(super) fn merged_at(e: &Entry) -> Option<DateTime<Local>> {
    let at = match (e.what.as_str(), e.merged.as_str()) {
        ("pull.merged" | "pull.auto_merged", "") => &e.at,
        ("pull.merged" | "pull.auto_merged" | "pull.shipped" | "pull.live", _) => &e.merged,
        _ => return None,
    };
    time(at).map(|at| at.with_timezone(&Local))
}

// The first moment of the day that lies this many days after the day of `at`.
pub(crate) fn day_from(at: DateTime<Local>, days: i64) -> DateTime<Local> {
    let day = at.date_naive() + Duration::days(days);
    let start = day.and_time(NaiveTime::MIN).and_local_timezone(Local);
    start.earliest().unwrap_or(at + Duration::days(days))
}

impl Merged {
    fn add(&mut self, e: &Entry, at: DateTime<Local>) {
        let pull = e.pull.clone().unwrap_or_default();
        if self.pull.title.is_empty() || e.what == "pull.shipped" {
            self.pull = pull;
        }
        if self.merged.is_empty() || !e.merged.is_empty() {
            self.merged = stamp(at);
        }
        match e.what.as_str() {
            "pull.shipped" => self.says = e.outside.clone(),
            "pull.live" => {
                self.release = e.release.clone();
                self.release_url = release_url(&self.pull, &e.release);
            }
            _ => {
                self.who = e.who;
                self.how = e.how;
                self.risk = e.risk;
                self.commit = e.commit.clone();
            }
        }
    }
}

fn release_url(pull: &PullNote, release: &str) -> String {
    let Some(pr) = PrRef::parse(&pull.url) else {
        return String::new();
    };
    let place: &[&str] = match pr.forge.as_str() {
        "gitlab" => &["-", "tags"],
        _ => &["releases", "tag"],
    };
    let url = reqwest::Url::parse(&format!("https://{}/{}", pr.host, pr.project));
    url.ok()
        .and_then(|mut url| {
            let mut parts = url.path_segments_mut().ok()?;
            parts.extend(place).push(release);
            drop(parts);
            Some(url.to_string())
        })
        .unwrap_or_default()
}

impl Journal {
    // What was merged in the last days before `end`, that day included.
    pub fn shipped(&self, end: DateTime<Local>) -> Shipped {
        let from = day_from(end - Duration::seconds(1), 1 - DAYS);
        let mut found: BTreeMap<String, Merged> = BTreeMap::new();
        for e in self.between(from, Some(end + Duration::days(ADDED_WITHIN))) {
            let Some(at) = merged_at(&e).filter(|at| *at >= from && *at < end) else {
                continue;
            };
            let url = e.pull.as_ref().map_or("", |p| p.url.as_str());
            found.entry(url.to_string()).or_default().add(&e, at);
        }
        let mut pulls: Vec<Merged> = found.into_values().collect();
        pulls.sort_by_key(|p| std::cmp::Reverse(time(&p.merged)));
        Shipped {
            pulls,
            older: self.merged_before(from).map(stamp),
        }
    }

    // Only as far back as one walk for older merges reads, so a long log stays quick to answer.
    pub fn shipped_repos(&self) -> Vec<String> {
        let Some(walk) = self.walk(None) else {
            return Vec::new();
        };
        let entries = walk.take(SCAN).filter_map(|(_, entry)| entry);
        let merges = entries.filter(|e| merged_at(e).is_some());
        let repos: BTreeSet<String> = merges
            .filter_map(|e| e.pull.map(|p| p.repo).filter(|r| !r.is_empty()))
            .collect();
        repos.into_iter().collect()
    }

    // The end of the day of the newest merge before this time. A release that came weeks later
    // tells of its merge again, so the first merge found on the way back may be an older one.
    fn merged_before(&self, from: DateTime<Local>) -> Option<DateTime<Local>> {
        let walk = self.walk_before(from + Duration::days(ADDED_WITHIN))?;
        let mut newest = None;
        for (read, e) in walk.filter_map(|(_, entry)| entry).enumerate() {
            if newest.is_some_and(|at| long_before(&e, at)) {
                break;
            }
            newest = newest.max(merged_at(&e).filter(|at| *at < from));
            if read == SCAN {
                // The rest is read when the person asks for older ones again.
                newest = newest.max(time(&e.at).map(|at| at.with_timezone(&Local)));
                break;
            }
        }
        newest.map(|at| day_from(at, 1).min(from))
    }
}
