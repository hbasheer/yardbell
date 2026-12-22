use super::read::time;
use super::shipped::merged_at;
use super::{span, Entry, How, Who};
use crate::pulls::risk::Level;
use chrono::{DateTime, FixedOffset, Local};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[cfg(test)]
mod tests;

// Fewer cases than this say nothing about a habit.
const ENOUGH: usize = 5;
const A_FEW: usize = 3;
const FAST_SECONDS: u32 = 30;

// One figure with the line that says what it counts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Number {
    pub id: &'static str,
    pub value: String,
    pub label: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Share {
    pub label: &'static str,
    pub count: usize,
}

// What never happened is left out, so nothing reads as a zero.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Numbers {
    pub numbers: Vec<Number>,
    pub approvals: Vec<Share>,
    pub followups: Vec<Share>,
}

// Something to change, with the cases it comes from and the setting it is about.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub id: &'static str,
    pub text: String,
    pub setting: &'static str,
    pub href: &'static str,
}

pub fn numbers(entries: &[Entry], from: DateTime<Local>) -> Numbers {
    let numbers = [
        merged(entries, from),
        until_approved(entries),
        sent_back(entries),
        answers(entries),
        lost(entries),
        repairs(entries),
    ];
    Numbers {
        numbers: numbers.into_iter().flatten().collect(),
        approvals: shares(approvals(entries)),
        followups: shares(followups(entries)),
    }
}

// The lines numbers() reads, so a long range keeps only these in memory.
pub fn needs(e: &Entry) -> bool {
    let what = e.what.as_str();
    what.starts_with("pull.")
        || what.starts_with("followup.")
        || is(
            e,
            &[
                "run.approved",
                "run.rejected",
                "run.waiting",
                "repair.sent",
                "repair.gave_up",
                "session.started",
                "session.stuck",
            ],
        )
        || !e.run.is_empty() && e.pull.is_some()
}

fn url(e: &Entry) -> &str {
    e.pull.as_ref().map_or("", |p| p.url.as_str())
}

fn is(e: &Entry, names: &[&str]) -> bool {
    names.contains(&e.what.as_str())
}

fn waits_for_approval(e: &Entry) -> bool {
    e.what == "pull.ready" || e.what == "run.waiting" && e.why == "wait_step"
}

fn count(entries: &[Entry], holds: impl Fn(&Entry) -> bool) -> usize {
    entries.iter().filter(|e| holds(e)).count()
}

fn shares<const N: usize>(all: [(&'static str, usize); N]) -> Vec<Share> {
    all.into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(label, count)| Share { label, count })
        .collect()
}

fn some(
    id: &'static str,
    n: usize,
    (one, more): (&'static str, &'static str),
    detail: String,
) -> Option<Number> {
    (n > 0).then(|| Number {
        id,
        value: n.to_string(),
        label: if n == 1 { one } else { more },
        detail,
    })
}

// A run and the pull request it opened are one piece of work.
struct Works<'a>(HashMap<&'a str, &'a str>);

impl<'a> Works<'a> {
    fn of(entries: &'a [Entry]) -> Works<'a> {
        let both = entries
            .iter()
            .filter(|e| !e.run.is_empty() && e.pull.is_some());
        Works(both.map(|e| (e.run.as_str(), url(e))).collect())
    }

    fn id(&self, e: &'a Entry) -> &'a str {
        let run = e.run.as_str();
        match url(e) {
            "" => self.0.get(run).copied().unwrap_or(run),
            url => url,
        }
    }
}

pub fn merges(entries: &[Entry], from: DateTime<Local>) -> BTreeMap<&str, Who> {
    entries
        .iter()
        .filter(|e| is(e, &["pull.merged", "pull.auto_merged"]))
        .filter(|e| merged_at(e).is_some_and(|at| at >= from))
        .map(|e| (url(e), e.who))
        .collect()
}

fn merged(entries: &[Entry], from: DateTime<Local>) -> Option<Number> {
    let by = merges(entries, from);
    let outside = by.values().filter(|who| **who == Who::OutsideTool).count();
    let detail = match (by.len() - outside, outside) {
        (_, 0) => String::new(),
        (0, _) => "on GitHub or GitLab".to_string(),
        (here, outside) => format!("{here} in Yardbell, {outside} on GitHub or GitLab"),
    };
    let words = ("pull request merged", "pull requests merged");
    some("merged", by.len(), words, detail)
}

// How many minutes each piece of work waited for its approval.
fn waits(entries: &[Entry]) -> Vec<i64> {
    let works = Works::of(entries);
    let mut ready: HashMap<&str, DateTime<FixedOffset>> = HashMap::new();
    let mut minutes = Vec::new();
    for e in entries {
        let Some(at) = time(&e.merged).or_else(|| time(&e.at)) else {
            continue;
        };
        let work = works.id(e);
        if waits_for_approval(e) {
            ready.insert(work, at);
        } else if is(e, &["run.approved", "pull.approved", "pull.merged"]) {
            let since = ready.remove(work);
            minutes.extend(since.map(|since| (at - since).num_minutes().max(0)));
        } else if is(
            e,
            &[
                "run.rejected",
                "pull.sent_back",
                "pull.auto_merged",
                "pull.closed",
            ],
        ) {
            ready.remove(work);
        }
    }
    minutes
}

fn until_approved(entries: &[Entry]) -> Option<Number> {
    let mut waits = waits(entries);
    let n = waits.len();
    if n < A_FEW {
        return None;
    }
    waits.sort_unstable();
    let median = span((waits[(n - 1) / 2] + waits[n / 2]) / 2);
    Some(Number {
        id: "until_approved",
        value: match median.is_empty() {
            true => "under 1 min".to_string(),
            false => median,
        },
        label: "from ready to approved",
        detail: format!("median of {n} approvals"),
    })
}

// How many pieces of work were ready for an approval, and how many of them were sent back.
fn rework(entries: &[Entry]) -> (usize, usize) {
    let works = Works::of(entries);
    let (mut ready, mut sent) = (HashSet::new(), HashSet::new());
    for e in entries {
        if is(e, &["run.rejected", "pull.sent_back"]) {
            sent.insert(works.id(e));
        } else if waits_for_approval(e) {
            ready.insert(works.id(e));
        }
    }
    (ready.union(&sent).count(), sent.len())
}

fn sent_back(entries: &[Entry]) -> Option<Number> {
    let (ready, sent) = rework(entries);
    let words = (
        "sent back after it was ready",
        "sent back after they were ready",
    );
    some(
        "sent_back",
        sent,
        words,
        format!("of {ready} that were ready"),
    )
}

fn answers(entries: &[Entry]) -> Option<Number> {
    let asks = |e: &Entry| {
        let why = e.why.as_str();
        ["asking", "questions", "needs_you", "your_step"].contains(&why)
    };
    let waited = count(entries, |e| e.what == "run.waiting" && asks(e));
    let words = (
        "time a run waited for your answer",
        "times a run waited for your answer",
    );
    some("answers", waited, words, String::new())
}

// How many sessions were started, and how many got stuck or ended without a result.
fn sessions(entries: &[Entry]) -> (usize, usize) {
    let stuck = entries.iter().filter(|e| e.what == "session.stuck");
    let stuck: HashSet<_> = stuck.map(|e| (&e.machine, &e.session)).collect();
    let nothing = |e: &Entry| e.what == "run.waiting" && e.why == "no_result";
    let lost = stuck.len() + count(entries, nothing);
    let started = count(entries, |e| e.what == "session.started");
    (started.max(lost), lost)
}

fn lost(entries: &[Entry]) -> Option<Number> {
    let (started, lost) = sessions(entries);
    let words = (
        "session got stuck or ended without a result",
        "sessions got stuck or ended without a result",
    );
    some(
        "lost",
        lost,
        words,
        format!("of {started} that were started"),
    )
}

// A repair helped when its pull request was good before the next repair. Checks that failed do
// not count against it: the line of the failure it was sent for may come after it.
fn repairs(entries: &[Entry]) -> Option<Number> {
    let good = |e: &Entry| {
        is(e, &["pull.ready", "pull.merged", "pull.auto_merged"])
            || e.what == "pull.checks" && e.why == "pass"
    };
    let news = |e: &Entry| good(e) || is(e, &["repair.sent", "repair.gave_up"]);
    let (mut sent, mut helped) = (0, 0);
    for (i, repair) in entries.iter().enumerate() {
        if repair.what != "repair.sent" {
            continue;
        }
        sent += 1;
        let mut later = entries[i + 1..].iter();
        let next = later.find(|e| e.pull.is_some() && url(e) == url(repair) && news(e));
        helped += usize::from(next.is_some_and(good));
    }
    let words = ("repair sent to a session", "repairs sent to sessions");
    some("repairs", sent, words, format!("{helped} helped"))
}

// A pull request that was approved on its forge and merged because of it was approved once.
fn approvals(entries: &[Entry]) -> [(&'static str, usize); 4] {
    let pulls = |how: How| -> usize {
        let of = entries
            .iter()
            .filter(|e| e.how == Some(how) && e.what.starts_with("pull."));
        of.map(url).collect::<HashSet<_>>().len()
    };
    let read = count(entries, |e| {
        e.how == Some(How::Card) && e.what == "run.approved"
    });
    [
        ("One tap", pulls(How::OneTap)),
        ("After the card", read),
        ("On GitHub or GitLab", pulls(How::Forge)),
        ("Automatic", pulls(How::Automatic)),
    ]
}

// What became of each one in the end: one that was kept for later can still become a ticket.
// Deleting a decided one only tidies the list, so it keeps its decision, and counts nothing when
// that was made before the window.
fn followups(entries: &[Entry]) -> [(&'static str, usize); 5] {
    let mut became: HashMap<_, &str> = HashMap::new();
    for e in entries.iter().filter(|e| e.what.starts_with("followup.")) {
        let key = (&e.machine, &e.session, &e.run, &e.outside);
        let what = match (e.what.as_str(), e.why.as_str(), became.get(&key)) {
            ("followup.deleted", "dropped", _) => "followup.dropped",
            ("followup.deleted", _, Some(&kept)) => kept,
            ("followup.deleted", _, None) => continue,
            (what, _, _) => what,
        };
        became.insert(key, what);
    }
    let chose = |what: &str| became.values().filter(|last| **last == what).count();
    [
        ("Done in the same change", chose("followup.done_now")),
        ("Made a ticket", chose("followup.ticket")),
        ("Kept for later", chose("followup.later")),
        ("Dropped", chose("followup.dropped")),
        ("Moved to To do", chose("followup.todo")),
    ]
}

type Setting = (&'static str, &'static str);
const AUTO_MERGE: Setting = (
    "Settings, Integrations, Merge low-risk pull requests by themselves",
    "/settings#integrations",
);
const RISK: Setting = (
    "Settings, Integrations, High-risk files",
    "/settings#integrations",
);
const HEALTH: Setting = ("Settings, Health checks", "/settings#health");
const NOTES: Setting = (
    "Pipelines, Settings, QA notes per folder",
    "/pipeline?view=settings",
);

fn suggest(id: &'static str, (setting, href): Setting, text: String) -> Suggestion {
    Suggestion {
        id,
        text,
        setting,
        href,
    }
}

// What the entries suggest to change. `merges_by_itself` is whether low-risk ones already do.
pub fn suggestions(entries: &[Entry], merges_by_itself: bool) -> Vec<Suggestion> {
    let taps = count(entries, |e| {
        e.how == Some(How::OneTap) && e.risk == Some(Level::Low)
    });
    let auto_merge = (taps >= ENOUGH && !merges_by_itself).then(|| {
        suggest("auto_merge", AUTO_MERGE, format!("You merged {taps} low-risk pull requests with one tap. Yardbell can merge such ones by itself when their checks passed and its own review found nothing."))
    });

    let high = |e: &Entry| e.what == "run.approved" && e.risk == Some(Level::High);
    let all_high = count(entries, high);
    let fast = count(entries, |e| {
        high(e) && e.read.is_some_and(|seconds| seconds < FAST_SECONDS)
    });
    let fast_high = (fast >= A_FEW).then(|| {
        suggest("fast_high", RISK, format!("You approved {fast} of {all_high} high-risk changes less than {FAST_SECONDS} seconds after their card opened. Read the reasons for the risk on the card first. If such changes are not risky for you, change the rules."))
    });

    let (ready, sent) = rework(entries);
    let sent_back = (ready >= ENOUGH && sent * 10 > ready * 3).then(|| {
        suggest("sent_back", NOTES, format!("You sent back {sent} of {ready} changes that were ready. Write what you ask for again and again into the notes of that folder, or into the project's CLAUDE.md or AGENTS.md."))
    });

    let (started, lost) = sessions(entries);
    let lost_sessions = (started >= ENOUGH && lost * 5 > started).then(|| {
        suggest("lost", HEALTH, format!("{lost} of {started} sessions got stuck or ended without a result. Look at their machine: whether the agent is signed in, the memory, and the setup of the repository."))
    });

    let [(_, done), (_, ticket), (_, later), (_, dropped), (_, todo)] = followups(entries);
    let decided = done + ticket + later + dropped + todo;
    let many_dropped = (decided >= ENOUGH && dropped * 2 > decided).then(|| {
        suggest("followups_dropped", NOTES, format!("You dropped {dropped} of {decided} follow-ups. Write into the notes of that folder which ones are not worth listing."))
    });
    let many_done = (decided >= ENOUGH && done * 2 > decided).then(|| {
        suggest("followups_done", NOTES, format!("You had {done} of {decided} follow-ups done in the same change. Write into the notes of that folder that the agent does such work at once."))
    });

    let all = [
        auto_merge,
        fast_high,
        sent_back,
        lost_sessions,
        many_dropped,
        many_done,
    ];
    all.into_iter().flatten().collect()
}
