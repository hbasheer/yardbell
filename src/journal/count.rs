use super::numbers::{merges, needs, numbers, Numbers};
use super::read::{last_of, time, Filter, KINDS};
use super::{Entry, Who};
use chrono::{DateTime, Local};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const EVERYONE: [Who; 7] = [
    Who::You,
    Who::Dispatch,
    Who::Ai,
    Who::Pipeline,
    Who::Trigger,
    Who::Yardbell,
    Who::OutsideTool,
];

const STOPPED: [&str; 6] = [
    "run_limit",
    "time_limit",
    "offline",
    "push",
    "token_limit",
    "token_unknown",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Figures {
    #[serde(flatten)]
    pub numbers: Numbers,
    pub merged_by: Vec<Group>,
    pub approved_by: Vec<Group>,
    pub rejected_by: Vec<Group>,
    pub failed_runs: usize,
    pub failed_merges: usize,
    pub failed_checks: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Counts {
    pub entries: usize,
    pub by_kind: Vec<Group>,
    pub by_who: Vec<Group>,
    pub by_machine: Vec<Group>,
    pub by_repository: Vec<Group>,
    pub by_day: Vec<Group>,
    pub figures: Figures,
}

fn word(value: impl Serialize) -> String {
    let value = serde_json::to_value(value).unwrap_or_default();
    value.as_str().unwrap_or_default().to_string()
}

fn group(name: String, count: usize) -> Group {
    Group { name, count }
}

fn most_first(counts: BTreeMap<String, usize>) -> Vec<Group> {
    let mut groups: Vec<Group> = counts.into_iter().map(|(n, c)| group(n, c)).collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.count));
    groups
}

#[derive(Default)]
struct ByWho([usize; EVERYONE.len()]);

impl ByWho {
    fn add(&mut self, who: Who) {
        if let Some(i) = EVERYONE.iter().position(|w| *w == who) {
            self.0[i] += 1;
        }
    }

    fn groups(&self) -> Vec<Group> {
        let counted = EVERYONE.iter().zip(self.0).filter(|(_, n)| *n > 0);
        counted.map(|(who, n)| group(word(who), n)).collect()
    }
}

fn failed_run(e: &Entry) -> bool {
    match (e.what.as_str(), e.why.as_str()) {
        ("run.finished", "fail") | ("step.approved", "failed") => true,
        ("run.waiting", why) => STOPPED.contains(&why),
        (what, _) => what == "step.failed" || what == "trigger.failed",
    }
}

#[derive(Default)]
struct Tally {
    entries: usize,
    kinds: [usize; KINDS.len()],
    who: ByWho,
    machines: BTreeMap<String, usize>,
    repositories: BTreeMap<String, usize>,
    folders: BTreeMap<String, usize>,
    seen: BTreeSet<String>,
    days: BTreeMap<String, usize>,
    approved: ByWho,
    rejected: ByWho,
    failed_runs: usize,
    failed_merges: usize,
    failed_checks: usize,
    kept: Vec<Entry>,
}

impl Tally {
    fn group(&mut self, e: &Entry) {
        self.entries += 1;
        for (kind, n) in KINDS.iter().zip(self.kinds.iter_mut()) {
            *n += usize::from(kind.holds(e));
        }
        self.who.add(e.who);
        if !e.machine.is_empty() {
            *self.machines.entry(e.machine.clone()).or_default() += 1;
        }
        match e.pull.as_ref().filter(|p| !p.repo.is_empty()) {
            Some(pull) => *self.repositories.entry(pull.repo.clone()).or_default() += 1,
            None if !e.folder.is_empty() => *self.folders.entry(e.folder.clone()).or_default() += 1,
            None => {}
        }
        if let Some(at) = time(&e.at) {
            let day = at.with_timezone(&Local).format("%Y-%m-%d").to_string();
            *self.days.entry(day).or_default() += 1;
        }
    }

    fn figure(&mut self, e: Entry) {
        match e.what.as_str() {
            "run.approved" | "pull.approved" | "step.approved" => self.approved.add(e.who),
            "run.rejected" | "pull.sent_back" | "step.rejected" => self.rejected.add(e.who),
            _ => {}
        }
        self.failed_runs += usize::from(failed_run(&e));
        self.failed_merges += usize::from(e.what == "pull.merge_failed");
        let red = e.what == "main.red" || e.what == "pull.checks" && e.why == "fail";
        self.failed_checks += usize::from(red);
        if needs(&e) {
            self.kept.push(e);
        }
    }

    // A folder goes under the repository it is a checkout of, as the Log's Where filter finds it,
    // and otherwise under its project.
    fn by_repository(&self) -> Vec<Group> {
        let mut counts = self.repositories.clone();
        let known: Vec<(String, &String)> = self
            .seen
            .iter()
            .map(|repo| (last_of(repo).to_lowercase(), repo))
            .filter(|(last, _)| !last.is_empty())
            .collect();
        for (folder, n) in &self.folders {
            let parts: Vec<String> = folder.split('/').map(str::to_lowercase).collect();
            let repo = known.iter().find(|(last, _)| parts.contains(last));
            let name = match repo {
                Some((_, repo)) => repo.as_str(),
                None => folder
                    .trim_start_matches('/')
                    .split('/')
                    .next()
                    .unwrap_or_default(),
            };
            if !name.is_empty() {
                *counts.entry(name.to_string()).or_default() += n;
            }
        }
        most_first(counts)
    }

    fn counts(self, from: DateTime<Local>) -> Counts {
        let mut merged_by = ByWho::default();
        for who in merges(&self.kept, from).into_values() {
            merged_by.add(who);
        }
        let by_kind = KINDS.iter().zip(self.kinds).filter(|(_, n)| *n > 0);
        Counts {
            entries: self.entries,
            by_kind: by_kind.map(|(kind, n)| group(word(kind), n)).collect(),
            by_who: self.who.groups(),
            by_repository: self.by_repository(),
            by_machine: most_first(self.machines),
            by_day: self.days.into_iter().map(|(d, n)| group(d, n)).collect(),
            figures: Figures {
                numbers: numbers(&self.kept, from),
                merged_by: merged_by.groups(),
                approved_by: self.approved.groups(),
                rejected_by: self.rejected.groups(),
                failed_runs: self.failed_runs,
                failed_merges: self.failed_merges,
                failed_checks: self.failed_checks,
            },
        }
    }
}

pub fn count(
    entries: impl IntoIterator<Item = Entry>,
    filter: &Filter,
    from: DateTime<Local>,
) -> Counts {
    let figured = Filter {
        place: filter.place.clone(),
        all: true,
        from: filter.from,
        to: filter.to,
        ..Filter::default()
    };
    let mut tally = Tally::default();
    for e in entries {
        if let Some(pull) = e.pull.as_ref().filter(|p| !p.repo.is_empty()) {
            tally.seen.insert(pull.repo.clone());
        }
        if filter.holds(&e) {
            tally.group(&e);
        }
        if figured.holds(&e) {
            tally.figure(e);
        }
    }
    tally.counts(from)
}
