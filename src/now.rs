pub mod asks;
pub mod ended;
pub mod kept;

use crate::deploy_steps::{List, Status, Step as DeployStep, When};
use crate::detect;
use crate::dispatch::{self, ReviewMark};
use crate::events;
use crate::followups::{FollowUp, Source};
use crate::pipeline::record::{Run, RunState, WaitKind};
use crate::pulls::{risk::Level, Ci, Mergeable, PullView};
use crate::snapshot::{still, Activity};
use crate::state::{SessionView, StateView};
use chrono::{DateTime, Local};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const DEPLOY_LINES: usize = 5;
const MORNING_HOUR: i64 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ask,
    Question,
    Run,
    Step,
    Approval,
    Deploy,
    Stopped,
    Stuck,
    Pull,
    Review,
    Merge,
    Ready,
    Proposal,
    Followup,
    Ended,
}

impl Kind {
    // Where it stands on the page: the lower, the more urgent.
    pub fn group(self) -> u8 {
        match self {
            Kind::Ask | Kind::Question | Kind::Run => 1,
            Kind::Step | Kind::Approval => 2,
            Kind::Deploy => 3,
            Kind::Stopped | Kind::Stuck | Kind::Pull | Kind::Review => 4,
            Kind::Merge | Kind::Ready => 5,
            Kind::Proposal => 6,
            Kind::Followup => 7,
            Kind::Ended => 8,
        }
    }

    // The others have a refusal of their own.
    fn can_hide(self) -> bool {
        matches!(self.group(), 1 | 3 | 4 | 5 | 8) && !matches!(self, Kind::Run | Kind::Ask)
    }

    // A run keeps its card when it goes from a question to its approval.
    fn id(self, about: &str) -> String {
        let word = match self {
            Kind::Ask => "ask",
            Kind::Question => "question",
            Kind::Run | Kind::Approval => "run",
            Kind::Step => "step",
            Kind::Deploy => "deploy",
            Kind::Stopped => "stopped",
            Kind::Stuck => "stuck",
            Kind::Pull => "pull",
            Kind::Review => "review",
            Kind::Merge => "merge",
            Kind::Ready => "ready",
            Kind::Proposal => "proposal",
            Kind::Followup => "followups",
            Kind::Ended => "ended",
        };
        format!("{word}:{about}")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub id: String,
    pub kind: Kind,
    // Not now lasts until this is another one.
    pub state: String,
    pub title: String,
    pub text: String,
    pub machine: String,
    pub name: String,
    pub since: String,
    pub can_hide: bool,
    pub choices: Vec<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullView>,
    pub conversation: String,
    // Which card of the conversation can be sent to the session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<usize>,
    pub about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<ended::EndedRun>,
    // Yardbell may merge it by itself, so the person is asked only when it did not.
    #[serde(skip)]
    pub waits_first: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PullCard {
    pub machine: String,
    pub name: String,
    pub conversation: String,
    pub index: usize,
    pub url: String,
    pub head: String,
    pub repairing: bool,
    // The step that would send it waits for the person, and speaks for it.
    pub asks: bool,
    pub sent: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stuck {
    pub session: String,
    pub card: String,
    pub text: String,
}

pub struct Facts<'a> {
    pub view: &'a StateView,
    pub screens: &'a HashMap<String, String>,
    pub steps: &'a [(String, Value)],
    pub runs: &'a [Run],
    pub proposals: &'a [Value],
    pub follow_ups: &'a [FollowUp],
    pub marks: &'a [ReviewMark],
    pub pull_cards: &'a [PullCard],
    pub stuck: &'a [Stuck],
    pub reviewers: &'a [String],
    // The pull requests that a pipeline run looks after, by url.
    pub owned: &'a [String],
    pub merges_alone: bool,
    // The pull requests a step before the deploy keeps from merging by themselves, by url.
    pub held: &'a [String],
    pub ended: &'a ended::Ended,
    // The work keys, as `session:<machine>:<name>` and `run:<id>`, that the AI has an open ask about.
    pub asked_by_ai: &'a [String],
    // The lists that are due and still wait for the person.
    pub deploy_steps: &'a [List],
    pub day: &'a str,
}

// What a session asks, and what tells it from another question. Moving the selection in its
// terminal does not make it another one.
pub fn asked(screen: &str) -> (String, String) {
    let text = dispatch::question(screen).0;
    let state = state_of(&text);
    (text, state)
}

pub fn state_of(question: &str) -> String {
    still(&question.replace(['❯', '›'], " "))
}

pub fn cards(facts: &Facts) -> Vec<Card> {
    let asked = taken_by_asks(facts);
    let mut all: Vec<Card> = Vec::new();
    let of_run = |run: &Run| of_run(run).filter(|card| !asked.contains(&card.id));
    all.extend(facts.runs.iter().filter_map(of_run));
    let of_ended = |run: &Run| ended::of_ended(run, facts.ended);
    all.extend(facts.runs.iter().filter_map(of_ended));
    all.extend(facts.steps.iter().map(|(id, step)| of_step(id, step)));
    let pending = |p: &&Value| p["status"] == "pending";
    all.extend(facts.proposals.iter().filter(pending).map(of_proposal));
    all.extend(of_follow_ups(facts.follow_ups));
    all.extend(facts.deploy_steps.iter().map(|l| of_deploy(l, facts.day)));
    all.extend(of_sessions(facts, asked));
    all.sort_by_key(|c| c.kind.group());
    all
}

// The cards whose wait has ended for certain, because the agent works again.
pub fn over(view: &StateView) -> Vec<String> {
    let works = |s: &&SessionView| !s.stale && s.activity == Activity::Active;
    let sessions = view.sessions.iter().filter(works);
    sessions
        .flat_map(|s| [Kind::Question, Kind::Stopped].map(|kind| kind.id(&s.id)))
        .collect()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn card(kind: Kind, about: &str, state: String, title: String, text: String) -> Card {
    Card {
        id: kind.id(about),
        kind,
        state,
        title,
        text,
        machine: String::new(),
        name: String::new(),
        since: String::new(),
        can_hide: kind.can_hide(),
        choices: Vec::new(),
        pull: None,
        conversation: String::new(),
        event: None,
        about: String::new(),
        ended: None,
        waits_first: false,
    }
}

fn of_run(run: &Run) -> Option<Card> {
    if !run.asks_for_person() {
        return None;
    }
    let waiting = run.waiting.as_ref();
    let waiting = waiting.filter(|_| run.state == RunState::Waiting);
    let held = run.held.as_ref().filter(|_| waiting.is_none());
    let kind = match waiting {
        Some(w) if w.kind == WaitKind::WaitStep => Kind::Approval,
        _ => Kind::Run,
    };
    let reason = waiting
        .map(|w| &w.reason)
        .or(held.map(|h| &h.reason))
        .cloned()
        .unwrap_or_default();
    let began = held.map_or(&run.step_since, |h| &h.since);
    let state = [&run.step, began, &reason].map(String::as_str).join(":");
    // A wait keeps no time of its own, and its step may have worked for an hour before it asked, so the keeper stamps when it first sees the wait.
    let since = held.map(|h| h.since.clone()).unwrap_or_default();
    Some(Card {
        since,
        conversation: run.conversation.clone(),
        about: run.id.clone(),
        ..card(kind, &run.id, state, run.subject.label(), reason)
    })
}

fn of_step(conversation: &str, step: &Value) -> Card {
    let id = text(step, "id");
    let about = format!("{conversation}:{id}");
    let title = format!("Dispatch proposes {}", dispatch::step_subject(step));
    Card {
        since: text(step, "at").into(),
        conversation: conversation.into(),
        about: id.into(),
        ..card(Kind::Step, &about, String::new(), title, String::new())
    }
}

fn of_proposal(proposal: &Value) -> Card {
    let id = text(proposal, "id");
    let from = match text(proposal, "from") {
        "" => "An MCP client",
        from => from,
    };
    let title = format!("{from} proposes {}", dispatch::step_subject(proposal));
    Card {
        since: text(proposal, "at").into(),
        about: id.into(),
        ..card(Kind::Proposal, id, String::new(), title, String::new())
    }
}

// Not now on a list lasts until the morning: its day turns at six, not at midnight.
pub fn day_of(now: DateTime<Local>) -> String {
    let day = now - chrono::Duration::hours(MORNING_HOUR);
    day.format("%Y-%m-%d").to_string()
}

fn waiting_rank(s: &DeployStep) -> Option<u8> {
    match (s.status, s.when) {
        (Status::Open, When::Before) => Some(0),
        (Status::Open, When::After) => Some(1),
        (Status::Suggested, When::Before) => Some(2),
        (Status::Suggested, When::After) => Some(3),
        (Status::Done | Status::Dropped, _) => None,
    }
}

fn deploy_line(s: &DeployStep) -> String {
    let mut line = match (s.status, s.when) {
        (Status::Suggested, _) => format!("Suggested: {}", s.text),
        (_, When::Before) => format!("Before the deploy: {}", s.text),
        (_, When::After) => s.text.clone(),
    };
    if s.masked {
        line.push_str(" (a value was taken out)");
    }
    if s.unlisted {
        line.push_str(" (no longer listed)");
    }
    line
}

fn of_deploy(list: &List, day: &str) -> Card {
    let work = &list.work;
    let named = [work.ticket.as_str(), work.title.as_str()];
    let named: Vec<&str> = named.into_iter().filter(|w| !w.is_empty()).collect();
    let title = match (named.is_empty(), work.branch.is_empty()) {
        (false, _) => named.join(" "),
        (true, false) => work.branch.clone(),
        (true, true) => "Deploy steps".to_string(),
    };
    let mut waiting: Vec<(u8, &DeployStep)> = list
        .steps
        .iter()
        .filter_map(|s| Some((waiting_rank(s)?, s)))
        .collect();
    waiting.sort_by_key(|(rank, _)| *rank);
    let mut lines: Vec<String> = waiting
        .iter()
        .take(DEPLOY_LINES)
        .map(|(_, s)| deploy_line(s))
        .collect();
    if waiting.len() > DEPLOY_LINES {
        lines.push(format!("and {} more", waiting.len() - DEPLOY_LINES));
    }
    let mut ids: Vec<&str> = list.steps.iter().map(|s| s.id.as_str()).collect();
    ids.sort_unstable();
    let state = format!("{day}:{}", ids.join(","));
    let since = match list.merged.is_empty() {
        true => &list.session_ended,
        false => &list.merged,
    };
    Card {
        since: since.clone(),
        about: list.id.clone(),
        ..card(Kind::Deploy, &list.id, state, title, lines.join("\n"))
    }
}

pub fn source_key(from: &Source) -> String {
    match from {
        Source::Run { run, .. } => format!("run:{run}"),
        Source::Session {
            conversation,
            machine,
            name,
            since,
        } => format!("session:{conversation}:{machine}:{name}:{since}"),
    }
}

fn of_follow_ups(all: &[FollowUp]) -> Vec<Card> {
    let mut groups: Vec<(String, Vec<&FollowUp>)> = Vec::new();
    for f in all.iter().filter(|f| f.presses()) {
        let key = source_key(&f.from);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, group)) => group.push(f),
            None => groups.push((key, vec![f])),
        }
    }
    let of_group = |(key, group): (String, Vec<&FollowUp>)| {
        let first = group[0];
        let (name, conversation) = match &first.from {
            Source::Run { name, .. } => (name, ""),
            Source::Session {
                name, conversation, ..
            } => (name, conversation.as_str()),
        };
        let from = match first.work.label.as_str() {
            "" => name,
            label => label,
        };
        let title = match group.len() {
            1 => format!("1 urgent follow-up from {from}"),
            n => format!("{n} urgent follow-ups from {from}"),
        };
        let ids: Vec<&str> = group.iter().map(|f| f.id.as_str()).collect();
        let words: Vec<&str> = group.iter().map(|f| f.text.as_str()).collect();
        Card {
            since: first.at.clone(),
            conversation: conversation.into(),
            about: key.clone(),
            ..card(Kind::Followup, &key, ids.join(" "), title, words.join("\n"))
        }
    };
    groups.into_iter().map(of_group).collect()
}

// Whom the sessions and pull requests belong to: a run speaks for its own, an agent at work has
// not finished with its pull request, and a reviewer only reads somebody else's.
struct Owners<'a> {
    facts: &'a Facts<'a>,
    runs: HashSet<(&'a str, &'a str)>,
    pulls: HashSet<&'a str>,
}

fn name_of(s: &SessionView) -> &str {
    s.tmux.as_deref().unwrap_or_default()
}

impl<'a> Owners<'a> {
    fn of(facts: &'a Facts<'a>) -> Owners<'a> {
        let active = || facts.runs.iter().filter(|r| r.state.active());
        let mut owners = Owners {
            facts,
            runs: active()
                .flat_map(|r| r.steps.values())
                .filter(|st| !st.session.is_empty())
                .map(|st| (st.machine.as_str(), st.session.as_str()))
                .collect(),
            pulls: facts.owned.iter().map(String::as_str).collect(),
        };
        owners
            .pulls
            .extend(active().filter_map(Run::pull_url).map(String::as_str));
        let busy = facts.view.sessions.iter().filter(|s| {
            owners.is_of_a_run(s)
                || (s.activity == Activity::Active && !s.stale && !owners.only_reads(s))
        });
        let busy: Vec<&str> = busy
            .filter_map(|s| s.pull.as_ref())
            .map(|p| p.url.as_str())
            .collect();
        owners.pulls.extend(busy);
        owners
    }

    fn is_of_a_run(&self, s: &SessionView) -> bool {
        self.runs.contains(&(s.machine.as_str(), name_of(s)))
    }

    fn only_reads(&self, s: &SessionView) -> bool {
        self.facts.reviewers.contains(&s.id)
    }

    fn has_pull<'s>(&self, s: &'s SessionView) -> Option<&'s PullView> {
        s.pull.as_ref().filter(|_| !self.only_reads(s))
    }

    fn is_done(&self, s: &SessionView) -> bool {
        s.activity == Activity::Idle && !self.only_reads(s)
    }

    fn told_of<'s>(&'s self, p: &'s PullView) -> impl DoubleEndedIterator<Item = &'s PullCard> {
        let about = |c: &&PullCard| c.url == p.url && c.head == p.head;
        self.facts.pull_cards.iter().filter(about)
    }

    fn free_pull<'s>(&self, s: &'s SessionView) -> Option<&'s PullView> {
        let p = self.has_pull(s).filter(|_| self.is_done(s))?;
        let spoken_for = |c: &PullCard| c.repairing || c.asks;
        let held = self.pulls.contains(p.url.as_str()) || self.told_of(p).any(spoken_for);
        (p.state == "open" && !held).then_some(p)
    }
}

type Find = fn(&Owners, &SessionView) -> Option<Card>;

// The AI's ask stands for what the session or run waits on, so the person is asked once. The
// hidden wait still holds its session and pull request, so no other card of that work shows
// beside the ask. A session with no wait keeps its pull request cards, as only the person merges.
fn taken_by_asks(facts: &Facts) -> HashSet<String> {
    let asked = |key: String| facts.asked_by_ai.contains(&key);
    let sessions = facts.view.sessions.iter();
    let sessions =
        sessions.filter(|s| asked(crate::agent_mode::session_key(&s.machine, name_of(s))));
    let waits =
        sessions.flat_map(|s| [Kind::Question, Kind::Stopped, Kind::Stuck].map(|k| k.id(&s.id)));
    let runs = facts
        .runs
        .iter()
        .filter(|r| asked(crate::agent_mode::run_key(&r.id)));
    waits.chain(runs.map(|r| Kind::Run.id(&r.id))).collect()
}

fn of_sessions(facts: &Facts, asked: HashSet<String>) -> Vec<Card> {
    let owners = Owners::of(facts);
    let alone = facts.view.sessions.iter();
    let alone: Vec<&SessionView> = alone
        .filter(|s| !s.stale && !owners.is_of_a_run(s))
        .collect();
    let mut all = Vec::new();
    let mut taken: HashSet<&str> = HashSet::new();
    let mut shown: HashSet<String> = HashSet::new();
    let finds: [(bool, Find); 6] = [
        (false, question),
        (false, stopped),
        (false, stuck),
        (true, trouble),
        (true, review),
        (true, ready),
    ];
    for (i, (about_pull, find)) in finds.into_iter().enumerate() {
        // What an agent asked to merge comes right before what is ready, and takes only its own
        // pull request, so the session's own can still be ready.
        if i == finds.len() - 1 {
            for s in &alone {
                let Some(card) = merge(&owners, s) else {
                    continue;
                };
                let asked = s.merge_asked.as_ref().and_then(|a| a.pull.as_ref());
                let url = asked.map(|p| p.url.as_str());
                if url.is_some_and(|url| taken.contains(url)) {
                    continue;
                }
                taken.extend(url);
                all.push(card);
            }
        }
        for s in &alone {
            let url = owners.has_pull(s).map(|p| p.url.as_str());
            let given = about_pull && url.is_some_and(|url| taken.contains(url));
            if given || taken.contains(s.id.as_str()) {
                continue;
            }
            let Some(card) = find(&owners, s) else {
                continue;
            };
            if shown.contains(&card.id) {
                continue;
            }
            taken.extend([Some(s.id.as_str()), url].into_iter().flatten());
            if asked.contains(&card.id) {
                continue;
            }
            shown.insert(card.id.clone());
            all.push(card);
        }
    }
    all
}

fn asked_at(at: u64) -> String {
    let at = chrono::DateTime::from_timestamp(at as i64, 0).unwrap_or_default();
    at.with_timezone(&chrono::Local).to_rfc3339()
}

// The forge's own read of what the agent named: what it is, its risk, its checks and its review.
fn merge(owners: &Owners, s: &SessionView) -> Option<Card> {
    let asked = s.merge_asked.as_ref()?;
    let name = name_of(s);
    let Some(p) = &asked.pull else {
        let why = asked.why.clone()?;
        let title = format!("{name} asks to merge {}", asked.what);
        return Some(Card {
            since: asked_at(asked.at),
            ..of_session(Kind::Merge, s, why.clone(), title, why)
        });
    };
    if p.state != "open" || owners.pulls.contains(p.url.as_str()) {
        return None;
    }
    let risk = match &p.risk {
        None => "Risk not known yet".to_string(),
        Some(r) if r.reasons.is_empty() => format!(
            "{}{} risk",
            r.level.word()[..1].to_uppercase(),
            &r.level.word()[1..]
        ),
        Some(r) => format!(
            "{}{} risk: {}",
            r.level.word()[..1].to_uppercase(),
            &r.level.word()[1..],
            r.reasons.join("; ")
        ),
    };
    let checks = match p.ci {
        Ci::None => "No checks".to_string(),
        Ci::Pending => "Checks running".to_string(),
        Ci::Passing => "Checks passed".to_string(),
        Ci::Failing => format!("Checks failed: {}", p.failed.join(", ")),
    };
    let review = match p.review.as_str() {
        "approved" => "Approved",
        "changes_requested" => "Changes requested",
        _ => "Not approved yet",
    };
    let title = format!(
        "{name} asks to merge {}: {}",
        titled(p).split_once(' ').map_or("", |(n, _)| n),
        p.title
    );
    let card = of_pull(Kind::Merge, s, p, format!("{risk}. {checks}. {review}"));
    Some(Card {
        title,
        since: asked_at(asked.at),
        ..card
    })
}

fn of_session(kind: Kind, s: &SessionView, state: String, title: String, text: String) -> Card {
    Card {
        machine: s.machine.clone(),
        name: name_of(s).into(),
        ..card(kind, &s.id, state, title, text)
    }
}

fn question(owners: &Owners, s: &SessionView) -> Option<Card> {
    if s.activity != Activity::Blocked {
        return None;
    }
    let screen = owners.facts.screens.get(&s.id);
    let screen = screen.map(String::as_str).unwrap_or_default();
    let (text, state) = asked(screen);
    let prompt = detect::prompt(&s.agent, screen);
    let choices = prompt.map(|p| p.choices).unwrap_or_default();
    let title = format!("{} asks a question", s.folder);
    Some(Card {
        choices: choices
            .into_iter()
            .map(|c| Choice {
                key: c.number.to_string(),
                label: c.label,
            })
            .collect(),
        ..of_session(Kind::Question, s, state, title, text)
    })
}

fn stopped(_: &Owners, s: &SessionView) -> Option<Card> {
    let error = s.stopped.clone().filter(|_| s.activity == Activity::Idle)?;
    let title = format!("{} stopped on an error", s.folder);
    Some(of_session(Kind::Stopped, s, error.clone(), title, error))
}

fn stuck(owners: &Owners, s: &SessionView) -> Option<Card> {
    let found = owners.facts.stuck.iter().find(|x| x.session == s.id)?;
    let title = format!("{} is stuck", s.folder);
    let (state, text) = (found.card.clone(), found.text.clone());
    Some(of_session(Kind::Stuck, s, state, title, text))
}

fn titled(p: &PullView) -> String {
    let mark = if p.forge == "gitlab" { '!' } else { '#' };
    format!("{mark}{} {}", p.number, p.title)
}

// GitHub does not know for a while whether it can merge each time the base branch moves, which
// is no news about the pull request.
fn standing(p: &PullView) -> String {
    let ci = match p.ci {
        Ci::None => "none",
        Ci::Pending => "pending",
        Ci::Passing => "passing",
        Ci::Failing => "failing",
    };
    let merge = match p.mergeable {
        Mergeable::Conflicting => "conflicting",
        Mergeable::Clean | Mergeable::Unknown => "clean",
    };
    [p.head.as_str(), ci, merge, &p.review].join(":")
}

fn of_pull(kind: Kind, s: &SessionView, p: &PullView, text: String) -> Card {
    Card {
        id: kind.id(&p.url),
        pull: Some(p.clone()),
        ..of_session(kind, s, standing(p), titled(p), text)
    }
}

fn trouble(owners: &Owners, s: &SessionView) -> Option<Card> {
    let p = owners.free_pull(s)?;
    let card = of_pull(Kind::Pull, s, p, dispatch::trouble(p)?);
    let takes = |c: &PullCard, s: &SessionView| {
        let on_it = s.pull.as_ref().is_some_and(|on| on.url == p.url);
        on_it && !s.stale && s.machine == c.machine && name_of(s) == c.name
    };
    let there = |c: &PullCard| owners.facts.view.sessions.iter().any(|s| takes(c, s));
    let Some(offer) = owners.told_of(p).rfind(|c| !c.sent && there(c)) else {
        return Some(card);
    };
    Some(Card {
        machine: offer.machine.clone(),
        name: offer.name.clone(),
        conversation: offer.conversation.clone(),
        event: Some(offer.index),
        ..card
    })
}

fn review(owners: &Owners, s: &SessionView) -> Option<Card> {
    let facts = owners.facts;
    let pull = owners.free_pull(s);
    if (s.pull.is_some() && pull.is_none()) || !owners.is_done(s) {
        return None;
    }
    let mark = dispatch::review_mark_for(facts.marks, &s.machine, &s.path, &s.branch)?;
    let current = pull.is_none_or(|p| p.head == mark.commit);
    if mark.state != "changes" || mark.commit.is_empty() || !current {
        return None;
    }
    let state = format!("{}:{}", mark.commit, mark.at);
    let title = format!("Review of {}", mark.branch);
    let text = match mark.counted.as_str() {
        "" => format!("{} to fix", mark.findings),
        counted => format!("{counted} to fix"),
    };
    Some(Card {
        id: Kind::Review.id(&format!("{}:{}:{}", s.machine, s.path, s.branch)),
        since: mark.at.clone(),
        pull: pull.cloned(),
        conversation: mark.conversation.clone(),
        ..of_session(Kind::Review, s, state, title, text)
    })
}

fn ready(owners: &Owners, s: &SessionView) -> Option<Card> {
    let p = owners.free_pull(s).filter(|p| events::ready(p))?;
    let why = match (p.review.as_str(), p.risk.as_ref().map(|r| r.level)) {
        ("approved", _) => "Approved",
        (_, Some(Level::Low)) => "Low risk",
        (_, Some(Level::Medium)) => "Medium risk, not approved",
        (_, Some(Level::High)) => "High risk, not approved",
        (_, None) => "Risk unknown, not approved",
    };
    let checks = match p.ci {
        Ci::None => "no checks",
        _ => "checks passed",
    };
    let alone = owners.facts.merges_alone && p.low_risk();
    let held = alone && owners.facts.held.contains(&p.url);
    let mut text = format!("{why}, {checks}");
    if held {
        text.push_str(". Waits for you: a step before the deploy");
    }
    Some(Card {
        waits_first: alone && !held,
        ..of_pull(Kind::Ready, s, p, text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HostTerminal;
    use crate::deploy_steps::{Key, Origin};
    use crate::followups::{Source, Work};
    use crate::pipeline::record::{
        Held, HoldKind, PrRef, RunState, StepState, Subject, WaitKind, Waiting,
    };
    use crate::pulls::risk::{Level, Risk};
    use crate::pulls::{Ci, Mergeable};
    use crate::snapshot::{still, Activity};
    use crate::state::SessionView;
    use serde_json::json;

    const URL: &str = "https://github.com/acme/app/pull/12";
    const AT: &str = "2026-12-20T10:00:00+03:00";
    const PROCEED: &str = "Do you want to proceed?\n❯ 1. Yes\n  2. No";

    struct World {
        view: StateView,
        screens: HashMap<String, String>,
        steps: Vec<(String, Value)>,
        runs: Vec<Run>,
        proposals: Vec<Value>,
        follow_ups: Vec<FollowUp>,
        marks: Vec<ReviewMark>,
        pull_cards: Vec<PullCard>,
        stuck: Vec<Stuck>,
        reviewers: Vec<String>,
        owned: Vec<String>,
        merges_alone: bool,
        asked: Vec<String>,
        held: Vec<String>,
        deploy_steps: Vec<List>,
        day: String,
    }

    impl World {
        fn cards(&self) -> Vec<Card> {
            cards(&Facts {
                view: &self.view,
                screens: &self.screens,
                steps: &self.steps,
                runs: &self.runs,
                proposals: &self.proposals,
                follow_ups: &self.follow_ups,
                marks: &self.marks,
                pull_cards: &self.pull_cards,
                stuck: &self.stuck,
                reviewers: &self.reviewers,
                owned: &self.owned,
                merges_alone: self.merges_alone,
                held: &self.held,
                asked_by_ai: &self.asked,
                ended: &ended::Ended::default(),
                deploy_steps: &self.deploy_steps,
                day: &self.day,
            })
        }

        fn kinds(&self) -> Vec<Kind> {
            self.cards().iter().map(|c| c.kind).collect()
        }

        fn only(&self) -> Card {
            let mut all = self.cards();
            assert_eq!(all.len(), 1, "{all:?}");
            all.remove(0)
        }

        fn asks(mut self, name: &str, screen: &str) -> World {
            self.screens.insert(format!("hp:{name}"), screen.into());
            self
        }
    }

    fn world(sessions: Vec<SessionView>) -> World {
        World {
            view: StateView {
                agents: vec![],
                default_agent: "claude".into(),
                machines: vec![],
                folders: vec![],
                sessions,
                ended: vec![],
                host_terminal: HostTerminal::None,
                mesh: None,
                server: None,
                proposals: 0,
                waiting: 0,
                runs_waiting: 0,
                reviews_waiting: 0,
            },
            screens: HashMap::new(),
            steps: vec![],
            runs: vec![],
            proposals: vec![],
            follow_ups: vec![],
            marks: vec![],
            pull_cards: vec![],
            stuck: vec![],
            reviewers: vec![],
            owned: vec![],
            merges_alone: false,
            asked: vec![],
            held: vec![],
            deploy_steps: vec![],
            day: "2026-12-21".into(),
        }
    }

    fn session(name: &str, activity: Activity) -> SessionView {
        SessionView {
            merge_asked: None,
            driver: None,
            id: format!("hp:{name}"),
            machine: "hp".into(),
            agent: "claude".into(),
            pid: 1,
            folder: "app".into(),
            ticket: "-".into(),
            branch: "eng-1".into(),
            activity,
            attachable: true,
            tmux: Some(name.into()),
            stale: false,
            ports: vec![],
            pull: None,
            pull_why: None,
            path: "/r/app".into(),
            cwd: String::new(),
            worktree: false,
            setup: None,
            stopped: None,
            review: None,
            resets: None,
        }
    }

    fn with_pull(name: &str, activity: Activity, pull: PullView) -> SessionView {
        SessionView {
            pull: Some(pull),
            ..session(name, activity)
        }
    }

    fn pull(ci: Ci, review: &str) -> PullView {
        PullView {
            forge: "github".into(),
            number: 12,
            url: URL.into(),
            title: "Fix the redirect".into(),
            state: "open".into(),
            draft: false,
            review: review.into(),
            ci,
            failed: if ci == Ci::Failing {
                vec!["test".into()]
            } else {
                vec![]
            },
            head: "a1".into(),
            base: "main".into(),
            mergeable: Mergeable::Clean,
            risk: None,
            risk_why: None,
            tap_approves: false,
            ..Default::default()
        }
    }

    fn low_risk(pull: PullView) -> PullView {
        PullView {
            risk: Some(Risk {
                level: Level::Low,
                reasons: vec![],
            }),
            ..pull
        }
        .with_tap(Level::Low)
    }

    fn run(kind: WaitKind, reason: &str) -> Run {
        let mut run = Run {
            id: "r1".into(),
            pipeline_name: "Implement my tickets".into(),
            subject: Subject {
                ticket: None,
                pr: PrRef::parse("https://github.com/acme/app/pull/90"),
            },
            state: RunState::Waiting,
            step: "look".into(),
            step_since: AT.into(),
            waiting: Some(Waiting {
                kind,
                step: "look".into(),
                reason: reason.into(),
                screen: String::new(),
                tool_hash: String::new(),
            }),
            ..Run::default()
        };
        run.steps.insert(
            "look".into(),
            StepState {
                session: "hp-app".into(),
                machine: "hp".into(),
                ..StepState::default()
            },
        );
        run
    }

    fn mark(commit: &str) -> ReviewMark {
        ReviewMark {
            machine: "hp".into(),
            path: "/r/app".into(),
            branch: "eng-1".into(),
            state: "changes",
            findings: 3,
            top: "high".into(),
            counted: "1 high, 2 medium".into(),
            commit: commit.into(),
            read: String::new(),
            conversation: "c9".into(),
            review: String::new(),
            at: AT.into(),
        }
    }

    fn sendable(name: &str, head: &str) -> PullCard {
        PullCard {
            machine: "hp".into(),
            name: name.into(),
            conversation: "c1".into(),
            index: 4,
            url: URL.into(),
            head: head.into(),
            repairing: false,
            asks: false,
            sent: false,
        }
    }

    fn follow_up(id: &str, urgent: bool, run: &str) -> FollowUp {
        FollowUp {
            id: id.into(),
            text: format!("Do {id}"),
            urgent,
            from: Source::Run {
                run: run.into(),
                pipeline: "implement".into(),
                name: "Implement".into(),
            },
            work: Work {
                label: "COM-1 Fix the login".into(),
                ..Work::default()
            },
            at: AT.into(),
            choice: None,
            was: None,
            decided: String::new(),
            busy: false,
            made: None,
            note: String::new(),
            deleted: String::new(),
        }
    }

    fn step(id: &str) -> (String, Value) {
        let step = json!({
            "role": "action", "id": id, "status": "pending", "tool": "start_session",
            "input": { "machine": "hp", "folder": "app", "prompt": "Fix it" }, "at": AT,
        });
        ("c1".into(), step)
    }

    fn proposal(id: &str) -> Value {
        json!({
            "role": "action", "id": id, "status": "pending", "tool": "send_to_session",
            "input": { "machine": "hp", "name": "hp-app", "text": "Go on" },
            "from": "claude-code", "at": AT,
        })
    }

    fn deploy_step(id: &str, text: &str, when: When, status: Status) -> DeployStep {
        DeployStep {
            id: id.into(),
            text: text.into(),
            command: String::new(),
            when,
            acts_on: String::new(),
            from: Origin::You,
            status,
            was: None,
            kept: false,
            unlisted: false,
            masked: false,
            head: String::new(),
            added: AT.into(),
            changed: AT.into(),
            ticked: String::new(),
            said_as: Vec::new(),
            edited: false,
        }
    }

    fn due_list(steps: Vec<DeployStep>) -> List {
        List {
            id: "l1".into(),
            key: Key::Pull { url: URL.into() },
            work: crate::deploy_steps::Work {
                ticket: "ABC-1".into(),
                title: "Fix the login".into(),
                repo: "acme/app".into(),
                branch: "abc-1-fix-the-login".into(),
                on_default: false,
            },
            session_ended: String::new(),
            merged: AT.into(),
            closed: String::new(),
            alerted: AT.into(),
            live_alerted: String::new(),
            changed: AT.into(),
            steps,
            deleted: Vec::new(),
        }
    }

    #[test]
    fn a_blocked_session_asks_with_its_choices() {
        let card = world(vec![session("hp-app", Activity::Blocked)])
            .asks("hp-app", PROCEED)
            .only();
        assert_eq!(
            (card.id.as_str(), card.kind),
            ("question:hp:hp-app", Kind::Question)
        );
        assert_eq!(card.title, "app asks a question");
        assert_eq!(card.text, PROCEED);
        assert_eq!(card.state, still(&PROCEED.replace('❯', " ")));
        assert_eq!(
            (card.machine.as_str(), card.name.as_str()),
            ("hp", "hp-app")
        );
        let choices: Vec<_> = card
            .choices
            .iter()
            .map(|c| (c.key.as_str(), c.label.as_str()))
            .collect();
        assert_eq!(choices, [("1", "Yes"), ("2", "No")]);
        assert!(card.can_hide);
    }

    #[test]
    fn a_question_without_numbers_has_no_choices() {
        let card = world(vec![session("hp-app", Activity::Blocked)])
            .asks("hp-app", "Overwrite config.yml? (y/n)")
            .only();
        assert!(card.choices.is_empty());
        assert_eq!(card.text, "Overwrite config.yml? (y/n)");
    }

    #[test]
    fn moving_the_selection_is_not_another_question() {
        let state = |screen: &str| {
            let one = world(vec![session("hp-app", Activity::Blocked)]);
            one.asks("hp-app", screen).only().state
        };
        let down = "Do you want to proceed?\n  1. Yes\n❯ 2. No";
        assert_eq!(state(PROCEED), state(down));
        assert_ne!(state(PROCEED), state(&PROCEED.replace("proceed", "delete")));
    }

    #[test]
    fn a_session_of_an_active_run_leaves_it_to_the_run() {
        let mut w = world(vec![with_pull(
            "hp-app",
            Activity::Blocked,
            pull(Ci::Failing, ""),
        )])
        .asks("hp-app", PROCEED);
        w.runs = vec![run(WaitKind::Asking, "Look asks something")];
        let card = w.only();
        assert_eq!(
            (card.kind, card.id.as_str(), card.about.as_str()),
            (Kind::Run, "run:r1", "r1")
        );
        assert_eq!(card.title, "#90");
        assert_eq!(card.text, "Look asks something");
        assert!(!card.can_hide);

        w.runs[0].state = RunState::Done;
        assert_eq!(
            w.kinds(),
            [Kind::Question],
            "a run that is over speaks for nobody"
        );
    }

    #[test]
    fn a_step_without_a_session_speaks_for_no_session() {
        let outside = SessionView {
            tmux: None,
            ..session("1", Activity::Blocked)
        };
        let mut w = world(vec![outside]);
        w.runs = vec![run(WaitKind::WaitsFor, "Waits for COM-2")];
        w.runs[0].state_of("look").session = String::new();
        assert_eq!(w.kinds(), [Kind::Question]);
    }

    #[test]
    fn a_run_at_its_approval_is_an_approval() {
        let kinds = |run: Run| {
            let mut w = world(vec![]);
            w.runs = vec![run];
            w.kinds()
        };
        let waits = |kind| kinds(run(kind, "Look waits for you to continue"));
        assert_eq!(waits(WaitKind::WaitStep), [Kind::Approval]);
        assert_eq!(waits(WaitKind::Questions), [Kind::Run]);
        assert_eq!(waits(WaitKind::YourStep), [Kind::Run]);
        assert_eq!(waits(WaitKind::WaitsFor), []);

        let held = |told| {
            let held = Held {
                since: AT.into(),
                told,
                ..Held::new(HoldKind::Memory, "hp", "hp is short of memory".into())
            };
            Run {
                state: RunState::Queued,
                waiting: None,
                held: Some(held),
                ..run(WaitKind::WaitStep, "")
            }
        };
        assert_eq!(kinds(held(true)), [Kind::Run]);
        assert_eq!(kinds(held(false)), []);
    }

    #[test]
    fn a_run_waits_from_when_it_asked_not_from_when_its_step_began() {
        let mut w = world(vec![]);
        w.runs = vec![Run {
            step_since: "2026-12-20T08:00:00+03:00".into(),
            ..run(WaitKind::Questions, "Look asks 2 questions")
        }];
        assert_eq!(
            w.only().since,
            "",
            "the keeper stamps when it first sees the wait"
        );

        let held = Held {
            since: AT.into(),
            told: true,
            ..Held::new(HoldKind::Memory, "hp", "hp is short of memory".into())
        };
        w.runs = vec![Run {
            state: RunState::Queued,
            waiting: None,
            held: Some(held),
            ..run(WaitKind::WaitStep, "")
        }];
        assert_eq!(w.only().since, AT, "a hold knows when it began");
    }

    #[test]
    fn a_session_has_one_card() {
        let stopped = |activity| SessionView {
            stopped: Some("API Error: 529 Overloaded".into()),
            ..with_pull("hp-app", activity, pull(Ci::Failing, ""))
        };
        let mut w = world(vec![stopped(Activity::Blocked)]).asks("hp-app", PROCEED);
        w.stuck = vec![Stuck {
            session: "hp:hp-app".into(),
            card: "stuck:hp:hp-app:1".into(),
            text: "Nothing has moved for 20 minutes".into(),
        }];
        assert_eq!(w.kinds(), [Kind::Question]);

        w.view.sessions = vec![stopped(Activity::Idle)];
        let card = w.only();
        assert_eq!(
            (card.kind, card.title.as_str(), card.text.as_str()),
            (
                Kind::Stopped,
                "app stopped on an error",
                "API Error: 529 Overloaded"
            )
        );

        w.view.sessions = vec![with_pull("hp-app", Activity::Active, pull(Ci::Failing, ""))];
        let card = w.only();
        assert_eq!(
            (card.kind, card.title.as_str(), card.state.as_str()),
            (Kind::Stuck, "app is stuck", "stuck:hp:hp-app:1")
        );
        assert_eq!(card.text, "Nothing has moved for 20 minutes");

        w.stuck.clear();
        w.view.sessions = vec![with_pull("hp-app", Activity::Idle, pull(Ci::Failing, ""))];
        assert_eq!(w.kinds(), [Kind::Pull]);
    }

    #[test]
    fn two_sessions_of_one_pull_request_can_both_ask() {
        let one = |name: &str| with_pull(name, Activity::Blocked, pull(Ci::Failing, ""));
        let w = world(vec![one("hp-app"), one("hp-app-2")])
            .asks("hp-app", PROCEED)
            .asks("hp-app-2", PROCEED);
        assert_eq!(w.kinds(), [Kind::Question, Kind::Question]);
    }

    #[test]
    fn sessions_that_share_a_pull_request_give_one_card() {
        let one = |name: &str| with_pull(name, Activity::Idle, pull(Ci::Failing, ""));
        let mut w = world(vec![one("hp-app"), one("hp-app-2")]);
        assert_eq!(w.only().name, "hp-app");

        w.pull_cards = vec![sendable("hp-app-2", "a1")];
        let card = w.only();
        assert_eq!(
            (card.name.as_str(), card.conversation.as_str(), card.event),
            ("hp-app-2", "c1", Some(4)),
            "the session that Yardbell would send it to"
        );
    }

    #[test]
    fn a_failed_pull_request_shows_once_its_agent_is_idle() {
        let at = |activity| world(vec![with_pull("hp-app", activity, pull(Ci::Failing, ""))]);
        assert_eq!(at(Activity::Active).kinds(), []);
        let card = at(Activity::Idle).only();
        assert_eq!(
            (card.id.clone(), card.kind),
            (format!("pull:{URL}"), Kind::Pull)
        );
        assert_eq!(card.state, "a1:failing:clean:");
        assert_eq!(
            (card.title.as_str(), card.text.as_str()),
            ("#12 Fix the redirect", "CI failed: test")
        );
        assert_eq!(card.pull.unwrap().url, URL);

        let shared = world(vec![
            with_pull("hp-app", Activity::Idle, pull(Ci::Failing, "")),
            with_pull("hp-app-2", Activity::Active, pull(Ci::Failing, "")),
        ]);
        assert_eq!(shared.kinds(), [], "another agent works on it");
    }

    #[test]
    fn a_merge_state_that_is_not_known_yet_is_no_change() {
        let at = |mergeable| {
            let pull = PullView {
                mergeable,
                ..pull(Ci::Failing, "changes_requested")
            };
            world(vec![with_pull("hp-app", Activity::Idle, pull)])
                .only()
                .state
        };
        assert_eq!(at(Mergeable::Clean), "a1:failing:clean:changes_requested");
        assert_eq!(at(Mergeable::Unknown), at(Mergeable::Clean));
        assert_eq!(
            at(Mergeable::Conflicting),
            "a1:failing:conflicting:changes_requested"
        );
    }

    #[test]
    fn what_yardbell_repairs_is_not_yours_yet() {
        let mut w = world(vec![with_pull(
            "hp-app",
            Activity::Idle,
            pull(Ci::Failing, ""),
        )]);
        w.pull_cards = vec![PullCard {
            repairing: true,
            ..sendable("hp-app", "a1")
        }];
        w.marks = vec![mark("a1")];
        assert_eq!(w.kinds(), [], "its review waits for the repair too");
        w.marks.clear();
        w.pull_cards[0].head = "older".into();
        assert_eq!(w.kinds(), [Kind::Pull], "a repair of an earlier commit");

        w.pull_cards.clear();
        w.owned = vec![URL.into()];
        assert_eq!(w.kinds(), []);

        w.owned.clear();
        w.runs = vec![Run {
            steps: Default::default(),
            subject: Subject {
                ticket: None,
                pr: PrRef::parse(URL),
            },
            ..run(WaitKind::WaitStep, "Look waits for you to continue")
        }];
        assert_eq!(
            w.kinds(),
            [Kind::Approval],
            "the run asks about the same pull request"
        );
    }

    #[test]
    fn a_sent_card_cannot_be_sent_twice() {
        let mut w = world(vec![with_pull(
            "hp-app",
            Activity::Idle,
            pull(Ci::Failing, ""),
        )]);
        w.pull_cards = vec![sendable("hp-app", "a1")];
        assert_eq!(w.only().event, Some(4));
        w.pull_cards[0].sent = true;
        assert_eq!((w.only().event, w.only().name), (None, "hp-app".into()));
        w.pull_cards = vec![sendable("hp-app", "older")];
        assert_eq!(w.only().event, None, "it is about an earlier commit");
        let other = PullView {
            url: "https://github.com/acme/app/pull/13".into(),
            ..pull(Ci::Pending, "")
        };
        w.view
            .sessions
            .push(with_pull("hp-moved", Activity::Idle, other));
        for name in ["hp-gone", "hp-moved"] {
            w.pull_cards = vec![sendable(name, "a1")];
            let card = w.only();
            assert_eq!(
                (card.event, card.name.as_str()),
                (None, "hp-app"),
                "{name} does not work on it any more"
            );
        }
    }

    #[test]
    fn a_review_with_something_to_fix_shows_for_the_current_commit() {
        let with = |ci, commit: &str| {
            let mut w = world(vec![with_pull(
                "hp-app",
                Activity::Idle,
                pull(ci, "review_required"),
            )]);
            w.marks = vec![mark(commit)];
            w
        };
        let card = with(Ci::Passing, "a1").only();
        assert_eq!(
            (card.id.clone(), card.kind, card.conversation.as_str()),
            ("review:hp:/r/app:eng-1".to_string(), Kind::Review, "c9")
        );
        assert_eq!(
            (card.title.as_str(), card.text.as_str()),
            ("Review of eng-1", "1 high, 2 medium to fix")
        );
        assert_eq!(card.since, AT);
        assert_eq!(with(Ci::Passing, "older").kinds(), []);
        assert_eq!(with(Ci::Passing, "").kinds(), []);
        assert_eq!(with(Ci::Failing, "a1").kinds(), [Kind::Pull]);

        let mut fine = with(Ci::Passing, "a1");
        fine.marks[0].state = "ready";
        assert_eq!(fine.kinds(), []);
    }

    #[test]
    fn a_review_of_a_branch_without_a_pull_request_shows_too() {
        let mut w = world(vec![session("hp-app", Activity::Idle)]);
        w.marks = vec![mark("a1")];
        assert_eq!(w.only().id, "review:hp:/r/app:eng-1");
        w.view.sessions[0].activity = Activity::Active;
        assert_eq!(w.kinds(), [], "its agent works");
    }

    #[test]
    fn a_review_keeps_its_id_when_the_pull_request_is_not_known() {
        let id = |s: SessionView| {
            let mut w = world(vec![s]);
            w.marks = vec![mark("a1")];
            let card = w.only();
            assert_eq!(card.kind, Kind::Review);
            card.id
        };
        let known = id(with_pull(
            "hp-app",
            Activity::Idle,
            pull(Ci::Passing, "review_required"),
        ));
        let unknown = id(session("hp-app", Activity::Idle));
        assert_eq!(known, unknown);
        assert_eq!(known, Kind::Review.id("hp:/r/app:eng-1"));
    }

    #[test]
    fn idle_sessions_on_one_branch_have_one_review() {
        let mut w = world(vec![
            session("hp-app", Activity::Idle),
            session("hp-app-2", Activity::Idle),
        ]);
        w.marks = vec![mark("a1")];
        assert_eq!(w.kinds(), [Kind::Review]);
    }

    #[test]
    fn ready_to_merge_follows_the_notice() {
        let at = |pull: PullView, merges_alone| {
            let mut w = world(vec![with_pull("hp-app", Activity::Idle, pull)]);
            w.merges_alone = merges_alone;
            w.cards()
        };
        let approved = || pull(Ci::Passing, "approved");
        let card = at(approved(), false).remove(0);
        assert_eq!(
            (card.id.clone(), card.kind),
            (format!("ready:{URL}"), Kind::Ready)
        );
        assert_eq!(
            (card.title.as_str(), card.text.as_str()),
            ("#12 Fix the redirect", "Approved, checks passed")
        );
        assert_eq!(
            at(low_risk(pull(Ci::None, "")), false)[0].text,
            "Low risk, no checks"
        );

        for (pull, shows) in [
            (pull(Ci::Passing, ""), false),
            (pull(Ci::Pending, "approved"), false),
            (
                PullView {
                    draft: true,
                    ..approved()
                },
                false,
            ),
            (
                PullView {
                    state: "merged".into(),
                    ..approved()
                },
                false,
            ),
            (approved(), true),
        ] {
            assert_eq!(crate::events::ready(&pull), shows);
            assert_eq!(!at(pull, false).is_empty(), shows);
        }

        let waits = |pull, alone| at(pull, alone)[0].waits_first;
        assert!(waits(low_risk(approved()), true));
        assert!(!waits(low_risk(approved()), false));
        assert!(!waits(approved(), true), "Yardbell merges only a low risk");
    }

    #[test]
    fn a_ready_card_held_by_a_step_before_the_deploy_says_so_at_once() {
        let mut w = world(vec![with_pull(
            "hp-app",
            Activity::Idle,
            low_risk(pull(Ci::Passing, "approved")),
        )]);
        w.merges_alone = true;
        w.held = vec![URL.into()];
        let card = w.only();
        assert_eq!(
            card.text,
            "Approved, checks passed. Waits for you: a step before the deploy"
        );
        assert!(!card.waits_first);

        w.merges_alone = false;
        let card = w.only();
        assert_eq!(
            card.text, "Approved, checks passed",
            "nothing merges by itself"
        );
        w.held = vec![];
        w.merges_alone = true;
        assert!(w.only().waits_first);
    }

    fn asking(mut s: SessionView, pull: Option<PullView>, why: Option<&str>) -> SessionView {
        s.merge_asked = Some(crate::state::AskedView {
            at: 1_700_000_000,
            what: "12".into(),
            repo: String::new(),
            branch: "eng-9".into(),
            pull,
            why: why.map(str::to_string),
        });
        s
    }

    #[test]
    fn an_asked_merge_is_one_card() {
        let high = PullView {
            risk: Some(Risk {
                level: Level::High,
                reasons: vec!["payments: lib/pay/charge.rb".into()],
            }),
            ..pull(Ci::Passing, "")
        };
        let own = with_pull("hp-app", Activity::Idle, pull(Ci::Passing, "approved"));
        let w = world(vec![asking(own, Some(high.clone()), None)]);
        let card = w.only();
        assert_eq!(
            (card.id.as_str(), card.kind),
            (format!("merge:{URL}").as_str(), Kind::Merge)
        );
        assert_eq!(card.title, "hp-app asks to merge #12: Fix the redirect");
        assert_eq!(
            card.text,
            "High risk: payments: lib/pay/charge.rb. Checks passed. Not approved yet"
        );
        assert_eq!(card.pull.as_ref().map(|p| p.number), Some(12));

        let mine = PullView {
            number: 11,
            url: "https://github.com/acme/app/pull/11".into(),
            ..pull(Ci::Passing, "approved")
        };
        let asker = asking(
            with_pull("hp-app", Activity::Idle, mine),
            Some(low_risk(pull(Ci::Passing, "approved"))),
            None,
        );
        let other = with_pull("hp-web", Activity::Idle, pull(Ci::Passing, "approved"));
        let w = world(vec![
            asker,
            SessionView {
                id: "hp:hp-web".into(),
                ..other
            },
        ]);
        let mut ids: Vec<String> = w.cards().into_iter().map(|c| c.id).collect();
        ids.sort();
        assert_eq!(
            ids,
            [
                format!("merge:{URL}"),
                "ready:https://github.com/acme/app/pull/11".to_string()
            ],
            "the asked one has one card, and the session's own stays ready"
        );

        let elsewhere = asking(
            session("hp-app", Activity::Idle),
            None,
            Some("It names octo/other, not acme/app, where this session works"),
        );
        let card = world(vec![elsewhere]).only();
        assert_eq!(card.title, "hp-app asks to merge 12");
        assert_eq!(
            card.text,
            "It names octo/other, not acme/app, where this session works"
        );
        assert_eq!(card.pull, None);

        let looking = asking(session("hp-app", Activity::Idle), None, None);
        assert_eq!(world(vec![looking]).kinds(), [], "not looked up yet");
        let failing = asking(
            session("hp-app", Activity::Idle),
            Some(pull(Ci::Failing, "")),
            None,
        );
        assert_eq!(
            world(vec![failing]).only().text,
            "Risk not known yet. Checks failed: test. Not approved yet"
        );
    }

    #[test]
    fn a_risky_pull_request_is_ready_when_a_tap_may_merge_it() {
        let at = |pull: PullView, merges_alone| {
            let mut w = world(vec![with_pull("hp-app", Activity::Idle, pull)]);
            w.merges_alone = merges_alone;
            w.cards()
        };
        let risky = |level, ci| PullView {
            risk: Some(Risk {
                level,
                reasons: vec!["migration: db/migrate/1_x.rb".into()],
            }),
            ..pull(ci, "")
        };
        assert!(at(risky(Level::High, Ci::Passing).with_tap(Level::Low), false).is_empty());
        assert!(at(
            risky(Level::High, Ci::Passing).with_tap(Level::Medium),
            false
        )
        .is_empty());
        let card = at(risky(Level::High, Ci::Passing).with_tap(Level::High), true).remove(0);
        assert_eq!(
            (card.kind, card.text.as_str()),
            (Kind::Ready, "High risk, not approved, checks passed")
        );
        assert!(
            !card.waits_first,
            "Yardbell merges only a low risk by itself"
        );
        assert_eq!(
            at(
                risky(Level::Medium, Ci::None).with_tap(Level::Medium),
                false
            )[0]
            .text,
            "Medium risk, not approved, no checks"
        );
        let unknown = PullView {
            risk_why: Some("the files could not be read".into()),
            ..pull(Ci::Passing, "")
        };
        assert!(at(unknown.clone().with_tap(Level::Medium), false).is_empty());
        assert_eq!(
            at(unknown.with_tap(Level::High), false)[0].text,
            "Risk unknown, not approved, checks passed"
        );
        let asked = PullView {
            review: "changes_requested".into(),
            ..risky(Level::Low, Ci::Passing)
        };
        assert!(at(asked.with_tap(Level::High), false)
            .iter()
            .all(|c| c.kind != Kind::Ready));
    }

    #[test]
    fn a_reviewer_has_no_pull_request_card() {
        let mut w = world(vec![with_pull(
            "hp-app-2",
            Activity::Idle,
            pull(Ci::Failing, ""),
        )]);
        w.reviewers = vec!["hp:hp-app-2".into()];
        assert_eq!(w.kinds(), []);

        w.view.sessions = vec![
            with_pull("hp-app-2", Activity::Blocked, pull(Ci::Failing, "")),
            with_pull("hp-app", Activity::Idle, pull(Ci::Failing, "")),
        ];
        let w = w.asks("hp-app-2", PROCEED);
        assert_eq!(
            w.kinds(),
            [Kind::Question, Kind::Pull],
            "it asks for itself, and the pull request is not its work"
        );
    }

    #[test]
    fn a_stale_session_has_no_card() {
        let away = SessionView {
            stale: true,
            ..with_pull("hp-app", Activity::Blocked, pull(Ci::Failing, ""))
        };
        assert_eq!(world(vec![away]).asks("hp-app", PROCEED).kinds(), []);
    }

    #[test]
    fn work_the_ai_asks_about_shows_only_the_ask() {
        let stopped = SessionView {
            stopped: Some("API Error: 500".into()),
            ..session("hp-api", Activity::Idle)
        };
        let mut w = world(vec![
            session("hp-eng", Activity::Blocked),
            session("hp-web", Activity::Blocked),
            stopped,
            session("hp-busy", Activity::Active),
        ])
        .asks("hp-eng", PROCEED)
        .asks("hp-web", PROCEED);
        w.runs = vec![run(WaitKind::Asking, "Which base?")];
        w.stuck = vec![Stuck {
            session: "hp:hp-busy".into(),
            card: "k1".into(),
            text: "Nothing has moved for 30 minutes".into(),
        }];
        let ids = |w: &World| -> Vec<String> { w.cards().into_iter().map(|c| c.id).collect() };
        assert_eq!(
            ids(&w),
            [
                "run:r1",
                "question:hp:hp-eng",
                "question:hp:hp-web",
                "stopped:hp:hp-api",
                "stuck:hp:hp-busy"
            ]
        );
        w.asked = [
            "run:r1",
            "session:hp:hp-eng",
            "session:hp:hp-api",
            "session:hp:hp-busy",
        ]
        .map(String::from)
        .into();
        assert_eq!(ids(&w), ["question:hp:hp-web"]);
        w.runs[0].waiting.as_mut().unwrap().kind = WaitKind::WaitStep;
        assert_eq!(ids(&w), ["question:hp:hp-web"], "its approval too");
    }

    #[test]
    fn an_ask_leaves_the_pull_request_to_the_person() {
        let mut w = world(vec![with_pull(
            "hp-eng",
            Activity::Idle,
            pull(Ci::Passing, "approved"),
        )]);
        w.asked = vec!["session:hp:hp-eng".into()];
        assert_eq!(w.kinds(), [Kind::Ready]);
    }

    #[test]
    fn an_ask_keeps_the_pull_request_of_the_wait_it_stands_for() {
        for p in [pull(Ci::Failing, ""), pull(Ci::Passing, "approved")] {
            let stopped = SessionView {
                stopped: Some("API Error: 500".into()),
                ..with_pull("hp-api", Activity::Idle, p)
            };
            let mut w = world(vec![stopped]);
            assert_eq!(w.kinds(), [Kind::Stopped]);
            w.asked = vec!["session:hp:hp-api".into()];
            assert_eq!(w.kinds(), [], "the ask is the only card for its wait");
        }
    }

    #[test]
    fn a_question_is_over_once_its_agent_works_again() {
        let w = world(vec![
            session("hp-app", Activity::Active),
            session("hp-asks", Activity::Blocked),
            session("hp-idle", Activity::Idle),
            SessionView {
                stale: true,
                ..session("hp-away", Activity::Active)
            },
        ]);
        assert_eq!(
            over(&w.view),
            ["question:hp:hp-app", "stopped:hp:hp-app"],
            "a machine that is away says nothing"
        );
    }

    #[test]
    fn a_step_and_a_proposal_wait_until_they_are_decided() {
        let mut w = world(vec![]);
        w.steps = vec![step("s1")];
        w.proposals = vec![proposal("p1")];
        w.proposals
            .push(json!({ "id": "p0", "status": "approved" }));
        let cards = w.cards();
        let of = |i: usize| {
            let c: &Card = &cards[i];
            (c.id.as_str(), c.kind, c.about.as_str(), c.since.as_str())
        };
        assert_eq!(cards.len(), 2);
        assert_eq!(of(0), ("step:c1:s1", Kind::Step, "s1", AT));
        assert_eq!(of(1), ("proposal:p1", Kind::Proposal, "p1", AT));
        assert_eq!(cards[0].conversation, "c1");
        assert!(
            cards[0].title.starts_with("Dispatch proposes starting "),
            "{}",
            cards[0].title
        );
        assert!(
            cards[1].title.starts_with("claude-code proposes "),
            "{}",
            cards[1].title
        );
        assert!(cards.iter().all(|c| !c.can_hide));
    }

    #[test]
    fn an_urgent_follow_up_shows_until_it_is_decided() {
        let mut w = world(vec![]);
        w.follow_ups = vec![
            follow_up("f1", true, "r1"),
            follow_up("f2", false, "r1"),
            follow_up("f3", true, "r1"),
            follow_up("f4", true, "r2"),
        ];
        let cards = w.cards();
        let ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["followups:run:r1", "followups:run:r2"]);
        assert_eq!(cards[0].kind, Kind::Followup);
        assert_eq!(
            (cards[0].title.as_str(), cards[0].text.as_str()),
            (
                "2 urgent follow-ups from COM-1 Fix the login",
                "Do f1\nDo f3"
            )
        );
        assert_eq!(
            cards[1].title,
            "1 urgent follow-up from COM-1 Fix the login"
        );
        assert!(!cards[0].can_hide);

        for f in &mut w.follow_ups {
            f.choice = Some(crate::followups::Choice::Later);
        }
        assert_eq!(w.kinds(), []);
    }

    #[test]
    fn the_order_is_the_order_of_the_page() {
        let mut w = world(vec![
            with_pull("hp-app", Activity::Idle, pull(Ci::Passing, "approved")),
            SessionView {
                stopped: Some("API Error".into()),
                ..session("hp-web", Activity::Idle)
            },
            session("hp-api", Activity::Blocked),
        ])
        .asks("hp-api", PROCEED);
        w.follow_ups = vec![follow_up("f1", true, "r9")];
        w.proposals = vec![proposal("p1")];
        w.steps = vec![step("s1")];
        let open = deploy_step(
            "s1",
            "add FOO_API_KEY to production",
            When::Before,
            Status::Open,
        );
        w.deploy_steps = vec![due_list(vec![open])];
        let mut done = crate::pipeline::engine::tests::run_of("Implement my tickets");
        done.state = RunState::Done;
        done.ended = (chrono::Local::now() - chrono::Duration::days(1)).to_rfc3339();
        done.report = "Fixed the redirect.".into();
        w.runs = vec![done];
        let groups: Vec<u8> = w.cards().iter().map(|c| c.kind.group()).collect();
        assert_eq!(groups, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn a_due_list_is_a_card_right_after_to_approve() {
        let before = deploy_step(
            "s1",
            "add FOO_API_KEY to production",
            When::Before,
            Status::Open,
        );
        let masked = DeployStep {
            masked: true,
            ..deploy_step(
                "s2",
                "rotate SMTP_PASSWORD in production",
                When::After,
                Status::Open,
            )
        };
        let unlisted = DeployStep {
            unlisted: true,
            ..deploy_step("s3", "Turn on bulk_export", When::After, Status::Suggested)
        };
        let done = deploy_step(
            "s4",
            "run `rake accounts:backfill`",
            When::After,
            Status::Done,
        );
        let mut w = world(vec![]);
        w.deploy_steps = vec![due_list(vec![done, unlisted, masked, before])];
        let card = w.only();
        assert_eq!(
            (card.id.as_str(), card.kind, card.kind.group()),
            ("deploy:l1", Kind::Deploy, 3)
        );
        assert!(card.can_hide);
        assert_eq!(card.title, "ABC-1 Fix the login");
        assert_eq!(
            card.text,
            "Before the deploy: add FOO_API_KEY to production\n\
rotate SMTP_PASSWORD in production (a value was taken out)\n\
Suggested: Turn on bulk_export (no longer listed)"
        );
        assert_eq!(card.state, "2026-12-21:s1,s2,s3,s4");
        assert_eq!((card.about.as_str(), card.since.as_str()), ("l1", AT));
    }

    #[test]
    fn not_now_on_deploy_steps_lasts_until_six_in_the_morning() {
        let at = |hour: u32, minute: u32| {
            let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
            let time = day.and_hms_opt(hour, minute, 0).unwrap();
            time.and_local_timezone(chrono::Local).unwrap()
        };
        assert_eq!(day_of(at(5, 59)), "2026-12-21");
        assert_eq!(day_of(at(6, 0)), "2026-12-22");
        assert_eq!(day_of(at(23, 0)), "2026-12-22");

        let steps = (1..=7)
            .map(|n| {
                deploy_step(
                    &format!("s{n}"),
                    &format!("step {n}"),
                    When::After,
                    Status::Open,
                )
            })
            .collect();
        let mut w = world(vec![]);
        w.deploy_steps = vec![due_list(steps)];
        let card = w.only();
        assert_eq!(
            card.text,
            "step 1\nstep 2\nstep 3\nstep 4\nstep 5\nand 2 more"
        );

        let dir = tempfile::tempdir().unwrap();
        let kept = kept::Kept::load(dir.path().join("now.json"));
        let sort = |w: &World, now| kept.sort(w.cards(), &[], now);
        w.day = day_of(at(5, 0));
        sort(&w, at(5, 0));
        assert_eq!(kept.hide(&card.id, &card.state), Ok(true));
        assert!(sort(&w, at(5, 59)).shown.is_empty(), "hidden for the night");
        w.day = day_of(at(6, 0));
        let morning = sort(&w, at(6, 0));
        assert_eq!(morning.shown.len(), 1, "back in the morning");
    }
}
