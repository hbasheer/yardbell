use super::definition::{Definition, Outcome};
use crate::dispatch::ReviewPin;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STARTED_BY_AI: &str = "the AI";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TicketRef {
    pub source: String,
    #[serde(alias = "linear_id")]
    pub item_id: String,
    pub id: String,
    pub title: String,
    pub url: String,
    // Only a source with nothing to read it back from, such as a webhook, keeps it here.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    // What a later call on this item needs, such as the repository it was found in.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    // Linear's own: 1 is urgent, 4 is low, and 0 is none.
    #[serde(skip_serializing_if = "no_priority")]
    pub priority: u8,
}

fn no_priority(n: &u8) -> bool {
    *n == 0
}

impl TicketRef {
    pub fn vars(&self) -> crate::connectors::client::Vars {
        let mut vars = self.fields.clone();
        vars.insert("item_id".to_string(), self.item_id.clone());
        crate::connectors::client::Vars(vars)
    }

    pub fn is_linear(&self) -> bool {
        self.source.is_empty() || self.source == "linear"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PrRef {
    pub url: String,
    pub number: u64,
    pub branch: String,
    pub host: String,
    pub project: String,
    pub forge: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Subject {
    pub ticket: Option<TicketRef>,
    pub pr: Option<PrRef>,
}

impl PrRef {
    // A GitHub pull request or GitLab merge request link, as pasted from the browser.
    pub fn parse(url: &str) -> Option<PrRef> {
        let rest = url.trim().strip_prefix("https://")?;
        let (host, path) = rest.split_once('/')?;
        let (project, number, forge, mark) = match path.split_once("/-/merge_requests/") {
            Some((project, tail)) => (project, tail, "gitlab", "/-/merge_requests/"),
            None => {
                let (project, tail) = path.split_once("/pull/")?;
                (project, tail, "github", "/pull/")
            }
        };
        let number: u64 = number.split(['/', '?', '#']).next()?.parse().ok()?;
        if project.split('/').filter(|p| !p.is_empty()).count() < 2 {
            return None;
        }
        Some(PrRef {
            url: format!("https://{host}/{project}{mark}{number}"),
            number,
            branch: String::new(),
            host: host.to_string(),
            project: project.to_string(),
            forge: forge.into(),
        })
    }
}

impl Subject {
    // One run of a pipeline per item: a pull or merge request when there is one, else the ticket.
    pub fn key(&self) -> String {
        match (&self.pr, &self.ticket) {
            (Some(pr), _) => format!("pr:{}", pr.url),
            (None, Some(t)) if t.is_linear() => format!("ticket:{}", t.id),
            (None, Some(t)) => format!("ticket:{}:{}", t.source, t.item_id),
            (None, None) => "none".into(),
        }
    }

    pub fn label(&self) -> String {
        let pr = self.pr.as_ref().map(|p| {
            if p.forge == "gitlab" {
                format!("!{}", p.number)
            } else {
                format!("#{}", p.number)
            }
        });
        let ticket = self
            .ticket
            .as_ref()
            .map(|t| format!("{} {}", t.id, t.title).trim().to_string());
        match (pr, ticket) {
            (Some(p), Some(t)) => format!("{p} {t}"),
            (Some(p), None) => p,
            (None, Some(t)) => t,
            (None, None) => "a run".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Place {
    pub machine: String,
    pub folder: String,
    pub branch: String,
    pub path: String,
}

// A command that really ran to its end in this attempt, and the text it ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandRan {
    pub command: String,
    pub passed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Sections {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub changes: String,
    // None when the agent did not say, an empty list when it said there is nothing to check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<Vec<String>>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tested: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub followups: Vec<String>,
    // None when the agent did not say, an empty list when it said there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deploy_steps: Option<Vec<String>>,
}

impl Sections {
    pub fn is_empty(&self) -> bool {
        *self == Sections::default()
    }
}

// What a step that cannot go on waits for, from its own result block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Pause {
    // Ticket ids and links to pull or merge requests, and those that are done already.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub done: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub until: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub then: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    // Why the last look could not tell whether it is over.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StepResult {
    pub outcome: Outcome,
    pub report: String,
    pub details: Vec<String>,
    pub sections: Sections,
    pub pause: Option<Box<Pause>>,
}

impl StepResult {
    pub fn new(outcome: Outcome, report: impl Into<String>) -> StepResult {
        StepResult {
            outcome,
            report: report.into(),
            details: Vec::new(),
            sections: Sections::default(),
            pause: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StepState {
    pub runs: u32,
    pub session: String,
    pub machine: String,
    pub path: String,
    // The worktree this step's start made, and the repository it belongs to. A run only tears
    // down what it made.
    pub made: String,
    pub repo: String,
    pub outcome: Option<Outcome>,
    pub report: String,
    pub details: Vec<String>,
    #[serde(skip_serializing_if = "Sections::is_empty")]
    pub sections: Sections,
    pub started: String,
    pub ended: String,
    pub answer: String,
    // Follow-ups the person wants in this change too, until the step's next result.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    // This run of the step got its task typed, so a second try only asks for its result.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub typed: bool,
    // A read-only step's code: what this run of it read, what its last result was about, and
    // whether the person asked for the same code to be read again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<ReviewPin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub judged: Option<ReviewPin>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ran: Option<CommandRan>,
    // A person passed this step although its command failed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overridden: bool,
    #[serde(skip_serializing_if = "super::checks::Watch::is_empty")]
    pub watch: super::checks::Watch,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause: Option<Pause>,
    // Runs that ended in a wait, which its limit does not count, and how many of the last ones
    // in a row were over at once.
    #[serde(skip_serializing_if = "is_zero")]
    pub paused: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub at_once: u32,
    // What its next run is told about the wait that is over.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub resumed: String,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    #[default]
    Queued,
    Running,
    Waiting,
    Done,
    Dropped,
}

impl RunState {
    pub fn active(&self) -> bool {
        !matches!(self, RunState::Done | RunState::Dropped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitKind {
    Asking,
    NeedsYou,
    Stopped,
    RunLimit,
    TimeLimit,
    NoResult,
    Refused,
    Offline,
    Closed,
    WaitStep,
    Questions,
    Push,
    ToolChanged,
    Unchanged,
    TokenLimit,
    TokenUnknown,
    CiUnsettled,
    Outside,
    WaitsFor,
    ContinueOn,
    YourStep,
}

impl WaitKind {
    pub fn goes_on_alone(&self) -> bool {
        matches!(self, WaitKind::WaitsFor | WaitKind::ContinueOn)
    }

    // A step's own wait, which ends by running the step again.
    pub fn is_pause(&self) -> bool {
        self.goes_on_alone() || *self == WaitKind::YourStep
    }

    pub fn answerable(&self) -> bool {
        matches!(
            self,
            WaitKind::NeedsYou | WaitKind::Asking | WaitKind::Questions | WaitKind::NoResult
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub kind: WaitKind,
    pub step: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub screen: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldKind {
    Memory,
    Settling,
    Spacing,
    Blocked,
    InLine,
    PlanLimit,
    Offline,
}

impl HoldKind {
    pub fn is_memory(&self) -> bool {
        matches!(
            self,
            HoldKind::Memory | HoldKind::Settling | HoldKind::Spacing
        )
    }
}

// Why a queued agent step is not starting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub kind: HoldKind,
    pub machine: String,
    pub reason: String,
    pub since: String,
    #[serde(default)]
    pub told: bool,
    // Its place in the line on its machine, or 0 when it stands in none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub place: u32,
}

impl Held {
    pub fn new(kind: HoldKind, machine: &str, reason: String) -> Held {
        Held {
            kind,
            machine: machine.to_string(),
            reason,
            since: String::new(),
            told: false,
            place: 0,
        }
    }

    pub fn says(&self, other: &Held) -> bool {
        let said = |h: &Held| (h.kind, h.machine.clone(), h.reason.clone(), h.place);
        said(self) == said(other)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    pub step: String,
    pub outcome: Option<Outcome>,
    pub at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Question {
    pub asked: String,
    pub answer: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRef {
    pub url: String,
    pub number: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Run {
    pub id: String,
    pub pipeline: String,
    pub pipeline_name: String,
    pub version: u32,
    pub definition: Option<Definition>,
    pub subject: Subject,
    pub key: String,
    pub started_by: String,
    pub started: String,
    pub place: Place,
    pub state: RunState,
    pub step: String,
    pub step_since: String,
    pub steps: BTreeMap<String, StepState>,
    pub history: Vec<Entry>,
    pub waiting: Option<Waiting>,
    pub pending: Option<Effect>,
    pub conversation: String,
    pub retried: bool,
    pub tries: u32,
    pub next_try: Option<String>,
    pub slot: Option<String>,
    pub offline_since: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<Held>,
    pub teardown_problem: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ended: String,
    pub deleting: bool,
    pub questions: Vec<Question>,
    pub pull: Option<PullRef>,
    pub notes: Vec<String>,
    pub report: String,
    pub tokens: super::tokens::TokenUse,
    // The person read a ticket from outside the team and started it anyway.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub trusted: bool,
    // The person started it although another ticket or the agent's plan holds it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anyway: bool,
    // When the person moved it to the front of the line, until it starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front: Option<String>,
    // Why it runs on another agent than the default one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub runs_on: String,
}

impl Run {
    pub fn def(&self) -> &Definition {
        self.definition
            .as_ref()
            .expect("a run carries its definition")
    }

    fn is_todo(&self) -> bool {
        self.subject
            .ticket
            .as_ref()
            .is_some_and(|t| t.source == crate::todos::SOURCE)
    }

    pub fn held_by_ai(&self) -> bool {
        self.started_by == STARTED_BY_AI && !self.is_todo()
    }

    pub fn home(&self) -> Option<&Place> {
        let held = self.is_todo() || self.started_by == STARTED_BY_AI;
        (held && !self.place.machine.is_empty() && !self.place.folder.is_empty())
            .then_some(&self.place)
    }

    pub fn ended_on_a_fail(&self) -> Option<&str> {
        let last = self.history.last()?;
        let failed = self.state == RunState::Done && last.outcome == Some(Outcome::Fail);
        failed.then_some(last.step.as_str())
    }

    pub fn waits_for_person(&self) -> bool {
        self.state == RunState::Waiting && !self.goes_on_alone()
    }

    pub fn asks_for_person(&self) -> bool {
        self.waits_for_person()
            || (self.state == RunState::Queued && self.held.as_ref().is_some_and(|h| h.told))
    }

    pub fn goes_on_alone(&self) -> bool {
        self.state == RunState::Waiting
            && self
                .waiting
                .as_ref()
                .is_some_and(|w| w.kind.goes_on_alone())
    }

    pub fn is_blocked(&self) -> bool {
        self.state == RunState::Queued
            && self
                .held
                .as_ref()
                .is_some_and(|h| h.kind == HoldKind::Blocked)
    }

    pub fn can_start_anyway(&self) -> bool {
        let passes = |h: &Held| matches!(h.kind, HoldKind::Blocked | HoldKind::PlanLimit);
        self.state == RunState::Queued && self.held.as_ref().is_some_and(passes)
    }

    pub fn is_in_line(&self) -> bool {
        self.state == RunState::Queued && !self.is_blocked()
    }

    pub fn can_go_on(&self) -> bool {
        self.pause().is_some() || self.can_start_anyway()
    }

    pub fn under_way(&self) -> bool {
        self.steps.values().any(|st| !st.session.is_empty())
    }

    pub fn pause(&self) -> Option<&Pause> {
        let w = self.waiting.as_ref().filter(|w| w.kind.is_pause())?;
        self.steps.get(&w.step)?.pause.as_ref()
    }

    // The end of the run's id, which its session names and result markers carry.
    pub fn tag(&self) -> &str {
        &self.id[self.id.len().saturating_sub(6)..]
    }

    // The pull or merge request it opened, or else the one it was started for.
    pub fn pull_url(&self) -> Option<&String> {
        let own = self.pull.as_ref().map(|p| &p.url);
        own.or(self.subject.pr.as_ref().map(|p| &p.url))
    }

    pub fn state_of(&mut self, step: &str) -> &mut StepState {
        self.steps.entry(step.to_string()).or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub machine: String,
    pub folder: String,
    pub branch: String,
    pub reason: String,
    pub questions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case")]
pub enum Effect {
    Plan {
        step: String,
    },
    Agent {
        step: String,
    },
    Answer {
        step: String,
        text: String,
    },
    Push {
        step: String,
    },
    OpenPull {
        step: String,
    },
    Checks {
        step: String,
    },
    Linear {
        step: String,
    },
    Report {
        step: String,
    },
    Call {
        step: String,
    },
    Tool {
        step: String,
    },
    Command {
        step: String,
    },
    // Reads again what a run waits for.
    Look {
        step: String,
    },
    Notify {
        text: String,
    },
    #[serde(alias = "stop_read_only")]
    StopSessions,
}

// How a ticket or pull request that a run waits for stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Fate {
    Open,
    Done,
    // It will never be done, and why.
    Gone(String),
    // Why it could not be read this time.
    Unknown(String),
}

// What the watcher, the runner or the person saw happen to one run.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    TornDown(Option<String>),
    WorktreeMade {
        step: String,
        path: String,
        repo: String,
    },
    PersonStopped(String),
    Tick,
    Admitted,
    Held(Option<Held>),
    StartNext,
    RunsOn {
        agent: String,
        why: String,
    },
    Offline,
    Closed(String),
    Outside(String),
    // The tickets that Linear says have to be done first.
    Blocked(Vec<String>),
    Unblocked,
    // Why Linear could not say whether another ticket has to be done first.
    Unsure(String),
    Looked {
        step: String,
        found: Vec<(String, Fate)>,
    },
    // The person lets a wait end: with what it asked for done, or without.
    GoOn {
        note: String,
        did: bool,
    },
    Halted,
    Refused(String),
    Planned(Result<Plan, String>),
    Pinned {
        step: String,
        pin: ReviewPin,
    },
    Unchanged {
        step: String,
        reason: String,
    },
    Started {
        step: String,
        result: Result<(String, String, String), String>,
    },
    // Its session was working or asking, so nothing was typed into it.
    Busy {
        step: String,
        at: (String, String, String),
    },
    Ended {
        step: String,
        result: StepResult,
    },
    NoResult {
        step: String,
        screen: String,
    },
    Waiting {
        step: String,
        screen: String,
    },
    Sent(Result<(), String>),
    Pushed(Result<(), String>),
    Opened(Result<PullRef, String>),
    ChecksRead {
        step: String,
        read: super::checks::Read,
        every_seconds: u64,
    },
    Linear(Result<(), String>),
    Reported(Result<String, String>),
    Called(Result<String, String>),
    ToolDone(Result<String, String>),
    ToolChanged {
        hash: String,
        reason: String,
        shown: String,
    },
    TokensRead {
        found: Vec<(String, super::tokens::Tokens)>,
        known: Vec<String>,
        unknown: Vec<(String, String)>,
        ending: bool,
    },
    TokenBlind {
        step: String,
        why: String,
    },
    RaiseLimit(u64),
    AcceptTool,
    CommandDone(Result<String, String>),
    Answer(String),
    // Follow-ups the person wants in the change that waits for their approval.
    Also(Vec<String>),
    Retry,
    Continue(Outcome),
    Drop,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(source: &str, item_id: &str, id: &str) -> Subject {
        Subject {
            ticket: Some(TicketRef {
                source: source.into(),
                item_id: item_id.into(),
                id: id.into(),
                ..TicketRef::default()
            }),
            pr: None,
        }
    }

    #[test]
    fn a_run_ended_on_a_fail_only_when_it_is_done_after_a_failed_step() {
        let entry = |step: &str, outcome| Entry {
            step: step.into(),
            outcome: Some(outcome),
            at: String::new(),
            note: String::new(),
            paused: false,
        };
        let mut run = Run {
            state: RunState::Done,
            history: vec![entry("plan", Outcome::Fail), entry("review", Outcome::Pass)],
            ..Run::default()
        };
        assert_eq!(run.ended_on_a_fail(), None);
        run.history.push(entry("qa", Outcome::Fail));
        assert_eq!(run.ended_on_a_fail(), Some("qa"));
        for state in [RunState::Running, RunState::Waiting, RunState::Dropped] {
            run.state = state;
            assert_eq!(run.ended_on_a_fail(), None, "{state:?}");
        }
        run.state = RunState::Done;
        run.history.last_mut().unwrap().outcome = None;
        assert_eq!(run.ended_on_a_fail(), None);
    }

    #[test]
    fn a_saved_ticket_with_linear_id_still_loads() {
        let t: TicketRef =
            serde_json::from_str(r#"{"linear_id":"u-1","id":"COM-1","title":"t","url":"u"}"#)
                .unwrap();
        assert_eq!(t.item_id, "u-1");
        assert!(t.is_linear());
    }

    #[test]
    fn a_run_saved_before_sections_loads() {
        let old = r#"{"id":"r-1","steps":{"implement":{"runs":1,"report":"Done.","details":["12 passed"]}}}"#;
        let run: Run = serde_json::from_str(old).unwrap();
        let st = &run.steps["implement"];
        assert!(st.sections.is_empty());
        assert!(!serde_json::to_string(st).unwrap().contains("sections"));

        let mut now = run.clone();
        now.state_of("implement").sections = Sections {
            check: Some(vec![]),
            ..Sections::default()
        };
        let text = serde_json::to_string(&now).unwrap();
        assert!(text.contains(r#""sections":{"check":[]}"#), "{text}");
        assert_eq!(serde_json::from_str::<Run>(&text).unwrap(), now);
    }

    #[test]
    fn a_linear_ticket_keeps_its_key() {
        assert_eq!(item("", "u-1", "COM-1").key(), "ticket:COM-1");
        assert_eq!(item("linear", "u-1", "COM-1").key(), "ticket:COM-1");
    }

    #[test]
    fn another_sources_key_names_the_source() {
        assert_eq!(item("trello", "abc", "12").key(), "ticket:trello:abc");
    }

    #[test]
    fn pull_request_links_are_read() {
        let mr =
            PrRef::parse("https://git.commslayer.com/commslayer/app/-/merge_requests/87/diffs")
                .unwrap();
        assert_eq!(
            (
                mr.host.as_str(),
                mr.project.as_str(),
                mr.number,
                mr.forge.as_str()
            ),
            ("git.commslayer.com", "commslayer/app", 87, "gitlab")
        );
        assert_eq!(
            mr.url,
            "https://git.commslayer.com/commslayer/app/-/merge_requests/87"
        );
        let pr = PrRef::parse(" https://github.com/acme/api/pull/9 ").unwrap();
        assert_eq!(
            (
                pr.host.as_str(),
                pr.project.as_str(),
                pr.number,
                pr.forge.as_str()
            ),
            ("github.com", "acme/api", 9, "github")
        );
        assert_eq!(PrRef::parse("https://example.com/nothing"), None);
        assert_eq!(PrRef::parse("https://github.com/acme/pull/x"), None);
    }
}
