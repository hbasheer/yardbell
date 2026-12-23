use super::follow::Tracked;
use super::group;
use super::lost::NO_RESULT;
use crate::automatic::MOST_REPAIRS;
use crate::pipeline::definition::Outcome;
use crate::pipeline::record::{Run, RunState};
use crate::pulls::{clip, Ci, Mergeable, PullView};
use crate::snapshot::Activity;
use crate::state::{SessionView, StateView};
use chrono::{DateTime, Local};
use serde::Serialize;
use serde_json::Value;

const TITLE_CHARS: usize = 80;
const NOW_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    Blocked,
    Failed,
    Working,
    Waiting,
    Offline,
    Done,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Done,
    Now,
    Failed,
    Next,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stage {
    pub name: String,
    pub state: Mark,
}

// One line for each session or pipeline run a conversation started, from facts only.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub kind: &'static str,
    pub machine: String,
    pub name: String,
    pub title: String,
    pub state: Standing,
    pub now: String,
    pub stages: Vec<Stage>,
    pub open: bool,
    pub since: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub run: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pipeline: String,
}

pub fn of(
    conversation: &str,
    events: &[Value],
    tracked: &[Tracked],
    runs: &[Run],
    view: &StateView,
    at: DateTime<Local>,
) -> Vec<Progress> {
    let started = started_runs(events);
    let runs: Vec<&Run> = runs
        .iter()
        .filter(|r| r.conversation == conversation || started.contains(&r.id))
        .collect();
    let of_a_run = |t: &Tracked| {
        runs.iter()
            .flat_map(|r| r.steps.values())
            .any(|s| t.is(&s.machine, &s.session))
    };
    let mut all: Vec<Progress> = runs.iter().filter_map(|r| run_line(r)).collect();
    all.extend(
        tracked
            .iter()
            .filter(|t| !of_a_run(t))
            .map(|t| session_line(events, t, view, at)),
    );
    all.sort_by_key(|p| p.state);
    all
}

fn started_runs(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter(|e| e["tool"] == "run_pipeline" && e["result"]["ok"] == true)
        .filter_map(|e| serde_json::from_str::<Value>(text(&e["result"], "text")).ok())
        .flat_map(|said| said["runs"].as_array().cloned().unwrap_or_default())
        .filter_map(|run| run["id"].as_str().map(str::to_string))
        .collect()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn stages(names: [&str; 3], marks: [Mark; 3]) -> Vec<Stage> {
    names.into_iter().zip(marks).map(stage).collect()
}

fn stage((name, state): (&str, Mark)) -> Stage {
    Stage {
        name: name.to_string(),
        state,
    }
}

// What is known of a session right now. On a machine that is away, that is what was last known.
enum Doing {
    Starting,
    Asking,
    Working,
    Paused(String),
    Stopped(String),
    Quiet,
    Closed,
}

impl Doing {
    fn busy(&self) -> bool {
        matches!(self, Doing::Asking | Doing::Working | Doing::Paused(_))
    }
}

fn doing(t: &Tracked, live: Option<&SessionView>, up: bool, at: DateTime<Local>) -> Doing {
    let quiet = || match &t.paused {
        Some(p) => Doing::Paused(first_of("Waiting for", &p.on)),
        None => Doing::Quiet,
    };
    match (live, t.last.as_str()) {
        (Some(s), _) => match (s.activity, &s.stopped) {
            (Activity::Blocked, _) => Doing::Asking,
            (Activity::Active, _) => Doing::Working,
            (Activity::Idle, Some(why)) => Doing::Stopped(format!("Stopped: {why}")),
            (Activity::Idle, None) => quiet(),
        },
        (None, _) if up && t.starting(at) => Doing::Starting,
        (None, _) if up => Doing::Closed,
        (None, "") => Doing::Starting,
        (None, "blocked") => Doing::Asking,
        (None, "working") => Doing::Working,
        (None, "ended") => Doing::Closed,
        (None, _) => quiet(),
    }
}

fn first_of(what: &str, list: &[String]) -> String {
    match list {
        [] => what.to_string(),
        [one] => format!("{what} {one}"),
        [one, more @ ..] => format!("{what} {one} and {} more", more.len()),
    }
}

// What the conversation itself holds about a session: its cards, its review, its group's result.
struct Told<'a> {
    seen: bool,
    finished: bool,
    said: String,
    review: Option<&'a Value>,
    pull: Option<PullView>,
    repair: Option<&'a Value>,
    title: String,
    lost: bool,
    nudged: bool,
    stuck: Option<&'a Value>,
}

impl Told<'_> {
    fn of<'a>(events: &'a [Value], t: &Tracked) -> Told<'a> {
        let about = |role: &'static str| {
            events
                .iter()
                .rev()
                .filter(move |e| e["role"] == role && t.is(text(e, "machine"), text(e, "name")))
        };
        let state = about("session")
            .map(|e| text(e, "state"))
            .find(|s| *s != "ended");
        let child = group::told_of(events, &t.machine, &t.name);
        let said = about("session")
            .map(|e| text(e, "said"))
            .find(|said| !said.trim().is_empty())
            .map(headline)
            .or_else(|| child.as_ref().map(|c| headline(&c.said)))
            .unwrap_or_default();
        let is_stuck = |e: &&&Value| e["kind"] == "stuck";
        let heard = events.iter().rev().find(|e| {
            let nudge =
                e["nudge"] == true && t.is(text(&e["input"], "machine"), text(&e["input"], "name"));
            nudge || (e["role"] == "session" && t.is(text(e, "machine"), text(e, "name")))
        });
        Told {
            lost: about("session").next().is_some_and(|e| e["lost"] == true) || said == NO_RESULT,
            nudged: heard.is_some_and(|e| e["nudge"] == true),
            stuck: about("pull")
                .find(|e| is_stuck(&e))
                .filter(|e| e["repair"]["state"] != "over"),
            seen: about("session").next().is_some() || child.as_ref().is_some_and(|c| c.seen),
            finished: state == Some("idle") || child.is_some_and(|c| c.finished),
            said,
            review: about("review").next(),
            pull: about("pull").find_map(|e| serde_json::from_value(e["pull"].clone()).ok()),
            repair: about("pull").find(|e| e["repair"].is_object() && !is_stuck(&e)),
            title: task_of(events, t),
        }
    }
}

fn task_of(events: &[Value], t: &Tracked) -> String {
    let start = events.iter().rev().find(|e| {
        let session = &e["result"]["session"];
        e["tool"] == "start_session" && t.is(text(session, "machine"), text(session, "name"))
    });
    let Some(start) = start else {
        return String::new();
    };
    let task = text(&start["input"], "prompt")
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty());
    let label = start["label"].as_str().filter(|l| !l.is_empty());
    clip(label.or(task).unwrap_or_default(), TITLE_CHARS)
}

// Whether an idle session is done with what it was asked. One that ended its turn with a question
// or waits for a command is not.
pub(super) fn is_finished(events: &[Value], t: &Tracked) -> bool {
    if t.last != "idle" || t.paused.is_some() || t.review.is_some() {
        return false;
    }
    let cards = events.iter().rev().filter(|e| e["role"] == "session");
    let said = cards
        .filter(|e| t.is(text(e, "machine"), text(e, "name")))
        .find_map(|e| e["said"].as_str());
    !said.is_some_and(crate::moment::asks) && Told::of(events, t).finished
}

// The first words of an agent's last message, without its marks for bold text, code and lists.
fn headline(said: &str) -> String {
    let summary = group::parse(said)
        .map(|o| o.summary)
        .filter(|s| !s.is_empty());
    let first = || {
        said.lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("```"))
            .unwrap_or_default()
            .trim_start_matches(['-', '*', '>', ' '])
            .to_string()
    };
    let words = summary.unwrap_or_else(first);
    clip(&words.replace("**", "").replace('`', ""), NOW_CHARS)
}

fn session_line(events: &[Value], t: &Tracked, view: &StateView, at: DateTime<Local>) -> Progress {
    let live = view
        .sessions
        .iter()
        .find(|s| s.machine == t.machine && s.tmux.as_deref() == Some(t.name.as_str()));
    let up =
        view.machines.iter().any(|m| m.name == t.machine && m.up) && !live.is_some_and(|s| s.stale);
    let doing = doing(t, live, up, at);
    let told = Told::of(events, t);
    let pull = pull_of(t, live, &told, &doing, up);
    let (mut state, mut now, stages) = match (&t.review, &pull) {
        (Some(_), _) => reviewing(&doing, &told),
        (None, Some(pull)) => with_pull(&doing, pull, told.repair),
        (None, None) => plain(&doing, &told, t),
    };
    match &told.stuck {
        _ if !matches!(doing, Doing::Working) => {}
        Some(card) => {
            state = Standing::Failed;
            now = format!("Nothing has moved for {} minutes", card["minutes"]);
        }
        None if told.nudged => now = "Yardbell asked it to go on".into(),
        None => {}
    }
    if !up && !over(state) {
        state = Standing::Offline;
        now = format!("{} is offline", t.machine);
    }
    let gone = told.lost && matches!(doing, Doing::Closed);
    let title = match (&t.review, &pull) {
        (Some(of), _) => {
            let what = if of.scan.is_empty() { "Review" } else { "Scan" };
            let branch = Some(&of.branch).filter(|b| !b.is_empty());
            format!("{what} of {}", branch.unwrap_or(&of.name))
        }
        (None, Some(p)) => {
            let mark = if p.forge == "gitlab" { '!' } else { '#' };
            clip(&format!("{mark}{} {}", p.number, p.title), TITLE_CHARS)
        }
        (None, None) => told.title,
    };
    Progress {
        kind: "session",
        machine: t.machine.clone(),
        name: t.name.clone(),
        title,
        state,
        now,
        stages,
        open: !over(state) && !gone,
        since: t.since.clone(),
        run: String::new(),
        pipeline: String::new(),
    }
}

fn over(state: Standing) -> bool {
    matches!(state, Standing::Done | Standing::Ended)
}

// Nobody looks at the pull request of a closed session, so only what is final about it still
// counts. A session that went on to other work after its pull request is not told by the old one.
fn pull_of(
    t: &Tracked,
    live: Option<&SessionView>,
    told: &Told,
    doing: &Doing,
    up: bool,
) -> Option<PullView> {
    if t.review.is_some() {
        return None;
    }
    let shown = live.and_then(|s| s.pull.clone());
    let last = || told.pull.clone().filter(|p| !up || p.state != "open");
    let pull = shown.or_else(last)?;
    (pull.state == "open" || !doing.busy()).then_some(pull)
}

type Line = (Standing, String, Vec<Stage>);

const PLAIN: [&str; 3] = ["Started", "Working", "Finished"];
const READING: [&str; 3] = ["Started", "Reading", "Report"];

// The lines that say the same whatever the session is for.
fn common(doing: &Doing, names: [&str; 3]) -> Option<Line> {
    use Mark::*;
    let (state, now, marks) = match doing {
        Doing::Starting => (Standing::Working, "Starting", [Now, Next, Next]),
        Doing::Asking => (
            Standing::Blocked,
            "It asks you something",
            [Done, Now, Next],
        ),
        Doing::Working => (Standing::Working, "Working", [Done, Now, Next]),
        Doing::Paused(on) => (Standing::Waiting, on.as_str(), [Done, Now, Next]),
        Doing::Stopped(why) => (Standing::Failed, why.as_str(), [Done, Failed, Next]),
        Doing::Quiet | Doing::Closed => return None,
    };
    Some((state, now.to_string(), stages(names, marks)))
}

fn plain(doing: &Doing, told: &Told, t: &Tracked) -> Line {
    use Mark::*;
    if let Some(line) = common(doing, PLAIN) {
        return line;
    }
    let closed = matches!(doing, Doing::Closed);
    let (state, now, marks) = match () {
        _ if closed && told.lost => (Standing::Failed, NO_RESULT, [Done, Failed, Next]),
        _ if told.finished && told.said.is_empty() => (Standing::Done, "Finished", [Done; 3]),
        _ if told.finished => (Standing::Done, told.said.as_str(), [Done; 3]),
        _ if !closed => (Standing::Waiting, "Idle", [Done, Now, Next]),
        _ if told.seen => (
            Standing::Ended,
            "Closed before it finished",
            [Done, Failed, Next],
        ),
        _ if t.since.is_empty() => (Standing::Ended, "Closed", [Done, Done, Next]),
        _ => (Standing::Ended, "It did not start", [Failed, Next, Next]),
    };
    (state, now.to_string(), stages(PLAIN, marks))
}

fn reviewing(doing: &Doing, told: &Told) -> Line {
    use Mark::*;
    if let Some(report) = told.review.filter(|_| !doing.busy()) {
        return (Standing::Done, verdict(report), stages(READING, [Done; 3]));
    }
    if let Some(line) = common(doing, READING) {
        return line;
    }
    let closed = matches!(doing, Doing::Closed);
    let (state, now, marks) = match told.seen {
        true if closed => (
            Standing::Ended,
            "Closed without a report",
            [Done, Failed, Next],
        ),
        true => (Standing::Failed, "No report", [Done, Done, Failed]),
        false if closed => (Standing::Ended, "It did not start", [Failed, Next, Next]),
        false => (Standing::Waiting, "Idle", [Done, Now, Next]),
    };
    (state, now.to_string(), stages(READING, marks))
}

fn verdict(report: &Value) -> String {
    let found = super::review::counted(report["findings"].as_array().map_or(&[], Vec::as_slice));
    let word = match text(report, "verdict") {
        "ready" => "Ready",
        "clean" => "Clean",
        _ if found.is_empty() => "Changes needed",
        _ => return found,
    };
    match found.is_empty() {
        true => word.into(),
        false => format!("{word}, {found}"),
    }
}

// What Yardbell does by itself about the commit that is there now.
fn repair<'a>(card: Option<&'a Value>, pull: &PullView) -> Option<(&'a str, String)> {
    let card = card.filter(|card| {
        let at = &card["pull"];
        pull.state == "open" && text(at, "url") == pull.url && text(at, "head") == pull.head
    })?;
    let what = match text(card, "kind") {
        "conflict" => "solve the conflict",
        _ => "fix CI",
    };
    let done = &card["repair"];
    let state = text(done, "state");
    let now = match state {
        "sent" => format!(
            "Yardbell asked it to {what} ({} of {MOST_REPAIRS})",
            done["tries"]
        ),
        "resumed" => format!("Yardbell asked it to take in the newest {}", pull.base),
        "waits" | "needs_you" => clip(text(done, "text"), NOW_CHARS),
        _ => return None,
    };
    Some((state, now))
}

fn with_pull(doing: &Doing, pull: &PullView, card: Option<&Value>) -> Line {
    let line = common(doing, PLAIN);
    let repair = repair(card, pull);
    let asked = repair
        .clone()
        .filter(|(state, _)| matches!(*state, "sent" | "resumed"))
        .map(|(_, now)| now);
    let (state, now, mut stages) = match line {
        Some((state, _, stages)) if asked.is_some() && matches!(doing, Doing::Working) => {
            (state, asked.unwrap_or_default(), stages)
        }
        Some((state, now, stages)) => {
            let trouble = asked.or_else(|| trouble(pull)).filter(|_| doing.busy());
            let asks = matches!(doing, Doing::Asking);
            let now = match trouble.filter(|_| !asks) {
                Some(trouble) => format!("{now}. {trouble}"),
                None => now,
            };
            (state, now, stages)
        }
        None => {
            let (state, now) = match repair {
                Some(("needs_you", now)) => (Standing::Blocked, now),
                Some((_, now)) => (Standing::Waiting, now),
                None => standing_of(pull),
            };
            (state, now, self::stages(PLAIN, [Mark::Done; 3]))
        }
    };
    stages.truncate(2);
    let alone = !doing.busy() && !matches!(doing, Doing::Stopped(_) | Doing::Starting);
    stages.extend(pull_stages(pull, alone));
    (state, now, stages)
}

fn request(pull: &PullView) -> &'static str {
    match pull.forge.as_str() {
        "gitlab" => "Merge request",
        _ => "Pull request",
    }
}

// Only what its agent has finished with can wait for a review or for the merge.
fn pull_stages(pull: &PullView, alone: bool) -> Vec<Stage> {
    use Mark::*;
    let open = pull.state == "open";
    let ready = alone
        && open
        && !pull.draft
        && matches!(pull.ci, Ci::None | Ci::Passing)
        && pull.mergeable != Mergeable::Conflicting;
    let waits = if ready { Now } else { Next };
    let review = match pull.review.as_str() {
        "approved" => Done,
        "changes_requested" => Failed,
        _ => waits,
    };
    let merged = match pull.state.as_str() {
        "merged" => Done,
        "open" if pull.mergeable == Mergeable::Conflicting => Failed,
        "open" if review == Done => waits,
        "open" => Next,
        _ => Failed,
    };
    let ci = match pull.ci {
        Ci::Passing => Some(Done),
        Ci::Failing => Some(Failed),
        Ci::Pending if open => Some(Now),
        Ci::Pending | Ci::None => None,
    };
    let mut all = vec![(request(pull), if open && pull.draft { Now } else { Done })];
    all.extend(ci.map(|mark| ("CI", mark)));
    if open || matches!(review, Done | Failed) {
        all.push(("Review", review));
    }
    all.push(("Merged", merged));
    all.into_iter().map(stage).collect()
}

pub(crate) fn trouble(pull: &PullView) -> Option<String> {
    match pull {
        p if p.state != "open" => None,
        p if p.ci == Ci::Failing && p.failed.is_empty() => Some("CI failed".into()),
        p if p.ci == Ci::Failing => Some(first_of("CI failed:", &p.failed)),
        p if p.review == "changes_requested" => Some("Changes requested".into()),
        p if p.mergeable == Mergeable::Conflicting => Some("Merge conflicts".into()),
        _ => None,
    }
}

fn standing_of(pull: &PullView) -> (Standing, String) {
    if let Some(trouble) = trouble(pull) {
        return (Standing::Failed, trouble);
    }
    let (state, now) = match pull.state.as_str() {
        "merged" => (Standing::Done, "Merged"),
        "open" if pull.draft && pull.forge == "gitlab" => {
            (Standing::Waiting, "Draft merge request")
        }
        "open" if pull.draft => (Standing::Waiting, "Draft pull request"),
        "open" if pull.ci == Ci::Pending => (Standing::Waiting, "CI running"),
        "open" if pull.review == "approved" => (Standing::Waiting, "Approved"),
        "open" => (Standing::Waiting, "Waiting for a review"),
        _ => (Standing::Ended, "Closed without merging"),
    };
    (state, now.to_string())
}

// The steps a run went through, the one it is at, and those that follow when each one passes. A
// step that only repairs shows once the run took it.
fn run_line(run: &Run) -> Option<Progress> {
    let def = run.definition.as_ref()?;
    let active = run.state.active();
    let mut ahead: Vec<&str> = Vec::new();
    let mut next = run.step.as_str();
    while let Some(step) = def
        .step(next)
        .filter(|s| active && !ahead.contains(&s.id.as_str()))
    {
        ahead.push(&step.id);
        next = &step.next.pass;
    }
    let took = |id: &str| run.step == id || run.history.iter().any(|h| h.step == id);
    let mark = |id: &str| match run.steps.get(id).and_then(|s| s.outcome) {
        _ if active && run.step == id => Mark::Now,
        Some(Outcome::Pass) => Mark::Done,
        Some(Outcome::Fail | Outcome::NeedsYou) => Mark::Failed,
        None if run.step == id => Mark::Failed,
        None if took(id) => Mark::Done,
        None => Mark::Next,
    };
    let stages = def
        .steps
        .iter()
        .filter(|s| took(&s.id) || ahead.contains(&s.id.as_str()))
        .map(|s| stage((&s.name, mark(&s.id))))
        .collect();
    let machine = [run.step.as_str()]
        .into_iter()
        .chain(run.history.iter().rev().map(|h| h.step.as_str()))
        .filter_map(|id| run.steps.get(id))
        .map(|s| s.machine.clone())
        .find(|m| !m.is_empty())
        .unwrap_or_else(|| run.place.machine.clone());
    let (state, now) = run_now(run, &machine);
    Some(Progress {
        kind: "run",
        machine,
        name: run.pipeline_name.clone(),
        title: clip(&run.subject.label(), TITLE_CHARS),
        state,
        now,
        stages,
        open: !over(state),
        since: run.started.clone(),
        run: run.id.clone(),
        pipeline: run.pipeline.clone(),
    })
}

fn run_now(run: &Run, machine: &str) -> (Standing, String) {
    let step = run
        .definition
        .as_ref()
        .and_then(|d| d.step(&run.step))
        .map_or(run.step.as_str(), |s| s.name.as_str());
    let checks = run
        .steps
        .get(&run.step)
        .map(|s| s.watch.status.as_str())
        .filter(|s| !s.is_empty());
    match run.state {
        RunState::Done => (Standing::Done, "Done".into()),
        RunState::Dropped => (Standing::Ended, "Dropped".into()),
        RunState::Waiting => (
            match run.goes_on_alone() {
                true => Standing::Waiting,
                false => Standing::Blocked,
            },
            run.waiting
                .as_ref()
                .map_or_else(|| format!("{step} waits for you"), |w| w.reason.clone()),
        ),
        _ if run.offline_since.is_some() => (Standing::Offline, format!("{machine} is offline")),
        RunState::Queued => (
            Standing::Waiting,
            match &run.held {
                Some(h) => first_sentence(&h.reason).to_string(),
                None => format!("{step} is queued"),
            },
        ),
        RunState::Running => (Standing::Working, checks.unwrap_or(step).to_string()),
    }
}

fn first_sentence(reason: &str) -> &str {
    reason.split_once(". ").map_or(reason, |(first, _)| first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HostTerminal;
    use crate::dispatch::follow::{started, Pause};
    use crate::pipeline::definition::Outcome;
    use crate::pipeline::engine::tests::run_of;
    use crate::pipeline::record::{Entry, Held, HoldKind, RunState, WaitKind, Waiting};
    use crate::pulls::{Ci, Mergeable, PullView};
    use crate::snapshot::Activity;
    use crate::state::{MachineView, SessionView};
    use serde_json::json;

    fn at(seconds: i64) -> DateTime<Local> {
        DateTime::parse_from_rfc3339("2026-12-19T12:00:00+00:00")
            .unwrap()
            .with_timezone(&Local)
            + chrono::Duration::seconds(seconds)
    }

    fn followed(machine: &str, name: &str, last: &str) -> Tracked {
        Tracked {
            last: last.into(),
            since: at(0).to_rfc3339(),
            ..started(&json!({ "machine": machine, "name": name, "path": "/r/app" })).unwrap()
        }
    }

    fn session(machine: &str, name: &str, activity: Activity) -> SessionView {
        SessionView {
            merge_asked: None,
            driver: None,
            id: name.into(),
            machine: machine.into(),
            agent: "claude".into(),
            pid: 1,
            folder: "app".into(),
            ticket: "-".into(),
            branch: "main".into(),
            activity,
            attachable: true,
            tmux: Some(name.into()),
            stale: false,
            ports: vec![],
            pull: None,
            pull_why: None,
            path: String::new(),
            cwd: String::new(),
            worktree: false,
            setup: None,
            stopped: None,
            review: None,
            resets: None,
        }
    }

    fn view(sessions: Vec<SessionView>, up: bool) -> StateView {
        let machine = |name: &str| MachineView {
            name: name.into(),
            up,
            reason: None,
            last_seen: None,
            local: true,
            health: None,
            accounts: Vec::new(),
            mesh_on: None,
        };
        StateView {
            agents: vec![],
            default_agent: "claude".into(),
            machines: vec![machine("hp"), machine("mini")],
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
        }
    }

    fn card(state: &str, said: &str) -> Value {
        json!({ "role": "session", "machine": "hp", "name": "hp-app", "state": state, "said": said })
    }

    fn pull() -> PullView {
        PullView {
            forge: "github".into(),
            number: 7,
            url: "https://github.com/o/r/pull/7".into(),
            title: "Fix the login".into(),
            state: "open".into(),
            draft: false,
            review: String::new(),
            ci: Ci::Passing,
            failed: vec![],
            head: String::new(),
            base: String::new(),
            mergeable: Mergeable::Clean,
            risk: None,
            risk_why: None,
            tap_approves: false,
            ..Default::default()
        }
    }

    fn bar(p: &Progress) -> String {
        let mark = |m: Mark| match m {
            Mark::Done => "✓",
            Mark::Now => "•",
            Mark::Failed => "✗",
            Mark::Next => "·",
        };
        let stages = p
            .stages
            .iter()
            .map(|s| format!("{}{}", mark(s.state), s.name));
        stages.collect::<Vec<_>>().join(" ")
    }

    fn line(p: &Progress) -> (Standing, &str, String, bool) {
        (p.state, p.now.as_str(), bar(p), p.open)
    }

    fn alone(t: Tracked, events: &[Value], view: &StateView, at: DateTime<Local>) -> Progress {
        let mut all = of("c", events, &[t], &[], view, at);
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    fn with(activity: Activity, change: impl Fn(&mut SessionView)) -> StateView {
        let mut s = session("hp", "hp-app", activity);
        change(&mut s);
        view(vec![s], true)
    }

    const WORKING: &str = "✓Started •Working ·Finished";

    #[test]
    fn a_session_goes_from_started_to_finished() {
        let none = view(vec![], true);
        let p = alone(followed("hp", "hp-app", ""), &[], &none, at(30));
        let starting = "•Started ·Working ·Finished".to_string();
        assert_eq!(line(&p), (Standing::Working, "Starting", starting, true));
        assert_eq!(
            (p.kind, p.machine.as_str(), p.name.as_str(), p.run.as_str()),
            ("session", "hp", "hp-app", "")
        );
        assert_eq!(p.since, at(0).to_rfc3339());

        let busy = with(Activity::Active, |_| {});
        let p = alone(followed("hp", "hp-app", "working"), &[], &busy, at(60));
        assert_eq!(
            line(&p),
            (Standing::Working, "Working", WORKING.into(), true)
        );

        let quiet = with(Activity::Idle, |_| {});
        let said = card(
            "idle",
            "## Summary\n\n**Done.** The redirect keeps `next`.\nMore.",
        );
        let p = alone(followed("hp", "hp-app", "idle"), &[said], &quiet, at(90));
        let all = "✓Started ✓Working ✓Finished".to_string();
        assert_eq!(
            line(&p),
            (
                Standing::Done,
                "Done. The redirect keeps next.",
                all.clone(),
                false
            )
        );
        let silent = card("idle", "");
        let p = alone(followed("hp", "hp-app", "idle"), &[silent], &quiet, at(90));
        assert_eq!(line(&p), (Standing::Done, "Finished", all, false));
    }

    #[test]
    fn a_result_block_is_told_by_its_summary() {
        let said = "YARDBELL RESULT\nstatus: done\nsummary: Fixed the router.\nEND RESULT";
        let quiet = with(Activity::Idle, |_| {});
        let events = [card("idle", said)];
        let p = alone(followed("hp", "hp-app", "idle"), &events, &quiet, at(90));
        assert_eq!(p.now, "Fixed the router.");
    }

    #[test]
    fn a_child_of_a_group_is_told_by_its_result() {
        let quiet = with(Activity::Idle, |_| {});
        let step = json!({
            "role": "action", "id": "s1", "group": "g", "tool": "start_session", "label": "Guard",
            "input": { "prompt": "Fix it." },
            "result": { "ok": true, "session": { "machine": "hp", "name": "hp-app" } },
        });
        let group = |child: Value| json!({ "role": "group", "id": "g", "children": [child] });
        let child = |state: &str, waits: Value| json!({ "label": "Guard", "step": "s1", "state": state, "worked": true, "waits": waits });
        let told = |events: &[Value]| {
            let p = alone(followed("hp", "hp-app", "idle"), events, &quiet, at(90));
            (p.state, p.now.clone(), p.title.clone())
        };
        let results = json!({
            "role": "results", "group": "g",
            "children": [{ "label": "Guard", "result": { "status": "done", "summary": "Fixed the guard." } }],
        });
        assert_eq!(
            told(&[step.clone(), group(child("idle", Value::Null)), results]),
            (Standing::Done, "Fixed the guard.".into(), "Guard".into())
        );
        assert_eq!(
            told(&[step, group(child("idle", Value::Null))]),
            (Standing::Done, "Finished".into(), "Guard".into())
        );
    }

    #[test]
    fn work_after_a_merge_is_not_shown_as_merged() {
        let busy = with(Activity::Active, |s| {
            s.pull = Some(PullView {
                state: "merged".into(),
                ..pull()
            })
        });
        let p = alone(followed("hp", "hp-app", "working"), &[], &busy, at(60));
        assert_eq!(
            line(&p),
            (Standing::Working, "Working", WORKING.into(), true)
        );
    }

    #[test]
    fn a_session_that_never_worked_is_not_called_finished() {
        let quiet = with(Activity::Idle, |_| {});
        let p = alone(followed("hp", "hp-app", "idle"), &[], &quiet, at(60));
        assert_eq!(
            line(&p),
            (Standing::Waiting, "Idle", WORKING.into(), true),
            "no one has heard from it yet"
        );
        let none = view(vec![], true);
        let p = alone(followed("hp", "hp-app", "ended"), &[], &none, at(300));
        assert_eq!(
            line(&p),
            (
                Standing::Ended,
                "It did not start",
                "✗Started ·Working ·Finished".into(),
                false
            )
        );
    }

    #[test]
    fn what_it_waits_for_is_named() {
        let quiet = with(Activity::Idle, |_| {});
        let waits = |on: &[&str]| {
            let mut t = followed("hp", "hp-app", "idle");
            t.paused = Some(Pause {
                since: at(0).to_rfc3339(),
                looked: at(0).to_rfc3339(),
                on: on.iter().map(|o| o.to_string()).collect(),
                told: false,
            });
            alone(t, &[card("idle", "Earlier words.")], &quiet, at(60))
        };
        let p = waits(&["cargo test"]);
        assert_eq!(
            line(&p),
            (
                Standing::Waiting,
                "Waiting for cargo test",
                WORKING.into(),
                true
            )
        );
        let p = waits(&["cargo test", "npm test", "its next scheduled run"]);
        assert_eq!(p.now, "Waiting for cargo test and 2 more");
    }

    #[test]
    fn a_question_comes_before_everything() {
        let asks = with(Activity::Blocked, |s| {
            s.pull = Some(PullView {
                ci: Ci::Failing,
                ..pull()
            })
        });
        let p = alone(followed("hp", "hp-app", "blocked"), &[], &asks, at(60));
        assert_eq!(
            line(&p),
            (
                Standing::Blocked,
                "It asks you something",
                "✓Started •Working ✓Pull request ✗CI ·Review ·Merged".into(),
                true
            )
        );
    }

    #[test]
    fn an_offline_machine_keeps_the_last_known_stages() {
        let mut gone = session("hp", "hp-app", Activity::Active);
        gone.stale = true;
        let offline = (Standing::Offline, "hp is offline", WORKING.into(), true);
        for (sessions, last) in [(vec![gone], "working"), (vec![], "working")] {
            let p = alone(
                followed("hp", "hp-app", last),
                &[],
                &view(sessions, false),
                at(60),
            );
            assert_eq!(line(&p), offline);
        }
        let done = [card("idle", "Done.")];
        let p = alone(
            followed("hp", "hp-app", "idle"),
            &done,
            &view(vec![], false),
            at(60),
        );
        assert_eq!(
            (p.state, p.now.as_str()),
            (Standing::Done, "Done."),
            "a result stays true while the machine is away"
        );
        let merged = PullView {
            state: "merged".into(),
            ..pull()
        };
        let mut gone = session("hp", "hp-app", Activity::Idle);
        (gone.stale, gone.pull) = (true, Some(merged));
        let p = alone(
            followed("hp", "hp-app", "idle"),
            &done,
            &view(vec![gone], false),
            at(60),
        );
        assert_eq!((p.state, p.now.as_str()), (Standing::Done, "Merged"));
    }

    #[test]
    fn a_closed_session_keeps_its_result() {
        let none = view(vec![], true);
        let events = [card("idle", "Fixed it."), card("ended", "")];
        let p = alone(followed("hp", "hp-app", "ended"), &events, &none, at(60));
        let all = "✓Started ✓Working ✓Finished".to_string();
        assert_eq!(line(&p), (Standing::Done, "Fixed it.", all, false));

        let events = [card("blocked", ""), card("ended", "")];
        let p = alone(followed("hp", "hp-app", "ended"), &events, &none, at(60));
        assert_eq!(
            line(&p),
            (
                Standing::Ended,
                "Closed before it finished",
                "✓Started ✗Working ·Finished".into(),
                false
            )
        );
    }

    #[test]
    fn a_closed_session_still_shows_that_its_pull_request_merged() {
        let none = view(vec![], true);
        let told = |state: &str| {
            let pull = PullView {
                state: state.into(),
                ..pull()
            };
            let events = [
                card("idle", "Opened it."),
                json!({ "role": "pull", "machine": "hp", "name": "hp-app", "pull": pull }),
                card("ended", ""),
            ];
            alone(followed("hp", "hp-app", "ended"), &events, &none, at(60))
        };
        let p = told("merged");
        assert_eq!((p.state, p.now.as_str()), (Standing::Done, "Merged"));
        assert_eq!(bar(&p), "✓Started ✓Working ✓Pull request ✓CI ✓Merged");
        let p = told("open");
        assert_eq!(
            (p.now.as_str(), bar(&p).as_str()),
            ("Opened it.", "✓Started ✓Working ✓Finished"),
            "nobody looks at that pull request any more, so nothing is claimed about it"
        );
    }

    #[test]
    fn an_agent_that_gave_up_on_an_error_says_so() {
        let stopped = with(Activity::Idle, |s| {
            s.stopped = Some("You've hit your limit · resets 3pm".into())
        });
        let events = [card("idle", "")];
        let p = alone(followed("hp", "hp-app", "idle"), &events, &stopped, at(60));
        assert_eq!(
            line(&p),
            (
                Standing::Failed,
                "Stopped: You've hit your limit · resets 3pm",
                "✓Started ✗Working ·Finished".into(),
                true
            )
        );
    }

    #[test]
    fn a_pull_request_adds_its_own_stages() {
        let state = |activity, change: &dyn Fn(&mut PullView)| {
            let mut pull = pull();
            change(&mut pull);
            let v = with(activity, |s| s.pull = Some(pull.clone()));
            let events = [card("idle", "Opened the pull request.")];
            let p = alone(followed("hp", "hp-app", "idle"), &events, &v, at(60));
            assert_eq!(p.title, "#7 Fix the login");
            (p.state, p.now.clone(), bar(&p), p.open)
        };
        let idle = |change: &dyn Fn(&mut PullView)| state(Activity::Idle, change);
        let is =
            |got: (Standing, String, String, bool), standing, now: &str, stages: &str, open| {
                assert_eq!(
                    got,
                    (
                        standing,
                        now.into(),
                        format!("✓Started ✓Working {stages}"),
                        open
                    )
                );
            };
        use Standing::*;
        is(
            idle(&|p| p.ci = Ci::Pending),
            Waiting,
            "CI running",
            "✓Pull request •CI ·Review ·Merged",
            true,
        );
        is(
            idle(&|p| {
                p.ci = Ci::Failing;
                p.failed = vec!["lint".into()];
            }),
            Failed,
            "CI failed: lint",
            "✓Pull request ✗CI ·Review ·Merged",
            true,
        );
        is(
            idle(&|p| {
                p.ci = Ci::Failing;
                p.failed = vec!["lint".into(), "test".into(), "e2e".into()];
            }),
            Failed,
            "CI failed: lint and 2 more",
            "✓Pull request ✗CI ·Review ·Merged",
            true,
        );
        is(
            idle(&|p| p.ci = Ci::None),
            Waiting,
            "Waiting for a review",
            "✓Pull request •Review ·Merged",
            true,
        );
        is(
            idle(&|_| {}),
            Waiting,
            "Waiting for a review",
            "✓Pull request ✓CI •Review ·Merged",
            true,
        );
        is(
            idle(&|p| p.review = "changes_requested".into()),
            Failed,
            "Changes requested",
            "✓Pull request ✓CI ✗Review ·Merged",
            true,
        );
        is(
            idle(&|p| p.review = "approved".into()),
            Waiting,
            "Approved",
            "✓Pull request ✓CI ✓Review •Merged",
            true,
        );
        is(
            idle(&|p| p.mergeable = Mergeable::Conflicting),
            Failed,
            "Merge conflicts",
            "✓Pull request ✓CI ·Review ✗Merged",
            true,
        );
        is(
            idle(&|p| p.draft = true),
            Waiting,
            "Draft pull request",
            "•Pull request ✓CI ·Review ·Merged",
            true,
        );
        is(
            idle(&|p| p.state = "merged".into()),
            Done,
            "Merged",
            "✓Pull request ✓CI ✓Merged",
            false,
        );
        is(
            idle(&|p| {
                p.state = "closed".into();
                p.ci = Ci::Pending;
            }),
            Ended,
            "Closed without merging",
            "✓Pull request ✗Merged",
            false,
        );
        assert_eq!(
            state(Activity::Active, &|p| {
                p.ci = Ci::Failing;
                p.failed = vec!["lint".into()];
            }),
            (
                Working,
                "Working. CI failed: lint".into(),
                "✓Started •Working ✓Pull request ✗CI ·Review ·Merged".into(),
                true
            )
        );
    }

    #[test]
    fn what_yardbell_does_about_a_failure_is_told() {
        let failing = |pull: PullView| PullView {
            ci: Ci::Failing,
            failed: vec!["lint".into()],
            head: "abc".into(),
            base: "main".into(),
            ..pull
        };
        let told = |activity, kind: &str, repair: Value, head: &str| {
            let mut card = json!({
                "role": "pull", "machine": "hp", "name": "hp-app", "kind": kind,
                "pull": failing(pull()), "repair": repair,
            });
            card["pull"]["head"] = json!(head);
            let v = with(activity, |s| s.pull = Some(failing(pull())));
            let p = alone(followed("hp", "hp-app", "idle"), &[card], &v, at(60));
            (p.state, p.now.clone())
        };
        let sent = json!({ "state": "sent", "text": "Yardbell sent this to the session (1 of 2)", "tries": 1 });
        use Activity::{Active, Blocked, Idle};
        assert_eq!(
            told(Active, "ci", sent.clone(), "abc"),
            (
                Standing::Working,
                "Yardbell asked it to fix CI (1 of 2)".into()
            )
        );
        assert_eq!(
            told(Idle, "conflict", sent.clone(), "abc"),
            (
                Standing::Waiting,
                "Yardbell asked it to solve the conflict (1 of 2)".into()
            )
        );
        assert_eq!(
            told(Blocked, "ci", sent.clone(), "abc").1,
            "It asks you something"
        );
        assert_eq!(
            told(Active, "ci", sent, "older"),
            (Standing::Working, "Working. CI failed: lint".into()),
            "a newer commit is there"
        );
        let waits = "CI / lint fails on main too. Yardbell goes on when main passes";
        let note = |state: &str, text: &str| json!({ "state": state, "text": text });
        assert_eq!(
            told(Idle, "ci", note("waits", waits), "abc"),
            (Standing::Waiting, waits.into())
        );
        assert_eq!(
            told(Active, "ci", note("resumed", "main passes again"), "abc").1,
            "Yardbell asked it to take in the newest main"
        );
        let gave_up = note("needs_you", "Two repairs did not fix it. It needs you");
        assert_eq!(
            told(Idle, "ci", gave_up.clone(), "abc"),
            (
                Standing::Blocked,
                "Two repairs did not fix it. It needs you".into()
            )
        );
        assert_eq!(
            told(Active, "ci", gave_up, "abc").1,
            "Working. CI failed: lint",
            "someone gave it something to do"
        );
        assert_eq!(
            told(Idle, "ci", note("held", "Not yet"), "abc"),
            (Standing::Failed, "CI failed: lint".into())
        );
    }

    #[test]
    fn a_merge_request_is_named_the_way_gitlab_does() {
        let v = with(Activity::Active, |s| {
            s.pull = Some(PullView {
                forge: "gitlab".into(),
                ..pull()
            })
        });
        let p = alone(followed("hp", "hp-app", "working"), &[], &v, at(60));
        assert_eq!(p.title, "!7 Fix the login");
        assert_eq!(
            bar(&p),
            "✓Started •Working ✓Merge request ✓CI ·Review ·Merged"
        );
    }

    #[test]
    fn without_a_pull_request_the_title_is_the_task() {
        let start = |prompt: &str, label: Option<&str>| {
            json!({
                "role": "action", "tool": "start_session", "label": label,
                "input": { "prompt": prompt },
                "result": { "ok": true, "session": { "machine": "hp", "name": "hp-app" } },
            })
        };
        let busy = with(Activity::Active, |_| {});
        let title = |event: Value| {
            alone(followed("hp", "hp-app", "working"), &[event], &busy, at(60)).title
        };
        assert_eq!(
            title(start(
                "\n\nFix the login (COM-12)\nThe redirect drops next.",
                None
            )),
            "Fix the login (COM-12)"
        );
        assert_eq!(
            title(start("Fix it.", Some("In the guard"))),
            "In the guard"
        );
        assert_eq!(title(start(&"x".repeat(200), None)).chars().count(), 81);
    }

    #[test]
    fn a_session_that_stopped_moving_needs_a_look_until_it_moves() {
        let t = followed("hp", "hp-app", "working");
        let at_work = with(Activity::Active, |_| {});
        let nudge = json!({ "role": "action", "tool": "send_to_session", "nudge": true,
            "input": { "machine": "hp", "name": "hp-app" } });
        let stuck = |repair: Value| {
            json!({ "role": "pull", "kind": "stuck", "machine": "hp",
            "name": "hp-app", "minutes": 20, "repair": repair })
        };
        let over = json!({ "state": "over", "text": "It moves again" });
        let says = |events: &[Value]| {
            let p = alone(t.clone(), events, &at_work, at(0));
            (p.state, p.now)
        };
        assert_eq!(
            says(std::slice::from_ref(&nudge)),
            (Standing::Working, "Yardbell asked it to go on".into())
        );
        let news = card("idle", "Done.");
        assert_eq!(says(&[nudge.clone(), news]).1, "Working", "a task since");
        assert_eq!(
            says(&[nudge.clone(), stuck(Value::Null)]),
            (Standing::Failed, "Nothing has moved for 20 minutes".into())
        );
        assert_eq!(says(&[nudge, stuck(over)]).0, Standing::Working);
    }

    #[test]
    fn a_session_that_ended_without_a_result_is_not_called_finished() {
        let t = followed("hp", "hp-app", "ended");
        let gone = view(vec![], true);
        let mut end = card("ended", "");
        end["lost"] = json!(true);
        let p = alone(
            t,
            &[card("idle", "The first part is done."), end],
            &gone,
            at(0),
        );
        assert_eq!((p.state, p.open), (Standing::Failed, false));
        assert_eq!(p.now, "It ended without a result");
    }

    #[test]
    fn a_session_is_finished_when_its_turn_ended_without_a_question() {
        let t = followed("hp", "hp-app", "idle");
        let is = |events: &[Value]| is_finished(events, &t);
        assert!(!is(&[]), "nobody heard that it ended a turn");
        assert!(is(&[card("idle", "Done. The tests pass.")]));
        assert!(!is(&[card("idle", "Which database should it use?")]));
        assert!(!is(&[card("blocked", "")]));
        let waits = Tracked {
            paused: Some(Pause {
                since: String::new(),
                looked: String::new(),
                on: vec!["cargo test".into()],
                told: true,
            }),
            ..t.clone()
        };
        assert!(!is_finished(&[card("idle", "The tests run.")], &waits));
        let works = followed("hp", "hp-app", "working");
        assert!(!is_finished(&[card("idle", "Done.")], &works));
    }

    #[test]
    fn a_reviewer_has_its_own_stages() {
        let reviewer = |last: &str, scan: &str| {
            let mut t = followed("hp", "hp-app", last);
            t.review = serde_json::from_value(
                json!({ "machine": "hp", "name": "hp-main", "branch": "login", "scan": scan }),
            )
            .ok();
            assert!(t.review.is_some());
            t
        };
        let report = |verdict: &str, findings: &[&str]| {
            let findings: Vec<Value> = findings.iter().map(|f| json!({ "severity": f })).collect();
            json!({
                "role": "review", "machine": "hp", "name": "hp-app",
                "verdict": verdict, "summary": "s", "findings": findings,
            })
        };
        // The reviewer sits in the reviewed folder, so the branch's pull request shows on it too.
        let see = |activity| with(activity, |s| s.pull = Some(pull()));
        let p = alone(reviewer("working", ""), &[], &see(Activity::Active), at(60));
        assert_eq!(
            line(&p),
            (
                Standing::Working,
                "Working",
                "✓Started •Reading ·Report".into(),
                true
            )
        );
        assert_eq!(p.title, "Review of login");
        let all = "✓Started ✓Reading ✓Report";
        for (verdict, findings, now) in [
            ("ready", &[][..], "Ready"),
            ("ready", &["low"], "Ready, 1 low"),
            ("changes", &["medium", "high", "medium"], "1 high, 2 medium"),
            ("changes", &[], "Changes needed"),
            ("clean", &[], "Clean"),
            ("issues", &["high", "low"], "1 high, 1 low"),
        ] {
            for v in [see(Activity::Idle), view(vec![], true)] {
                let events = [report(verdict, findings)];
                let p = alone(reviewer("idle", "security"), &events, &v, at(60));
                assert_eq!(line(&p), (Standing::Done, now, all.into(), false));
            }
        }
        let mut silent = card("idle", "I could not read it.");
        silent["review"] = json!(true);
        let p = alone(
            reviewer("idle", ""),
            &[silent],
            &see(Activity::Idle),
            at(60),
        );
        assert_eq!(
            line(&p),
            (
                Standing::Failed,
                "No report",
                "✓Started ✓Reading ✗Report".into(),
                true
            )
        );
        let p = alone(
            reviewer("ended", ""),
            &[card("ended", "")],
            &view(vec![], true),
            at(60),
        );
        assert_eq!(
            line(&p),
            (
                Standing::Ended,
                "Closed without a report",
                "✓Started ✗Reading ·Report".into(),
                false
            )
        );
    }

    fn run(state: RunState, step: &str, history: &[(&str, Outcome)]) -> Run {
        let mut run = run_of("Implement my tickets");
        run.conversation = "c".into();
        run.state = state;
        run.step = step.into();
        for (id, outcome) in history {
            run.state_of(id).outcome = Some(*outcome);
            run.history.push(Entry {
                step: id.to_string(),
                outcome: Some(*outcome),
                ..Entry::default()
            });
        }
        if !step.is_empty() {
            let st = run.state_of(step);
            (st.machine, st.session) = ("hp".into(), "hp-app".into());
        }
        run
    }

    fn of_run(run: &Run) -> Progress {
        let mut all = of(
            "c",
            &[],
            &[],
            std::slice::from_ref(run),
            &view(vec![], true),
            at(60),
        );
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    #[test]
    fn a_run_shows_the_steps_it_takes() {
        let p = of_run(&run(
            RunState::Running,
            "implement",
            &[("plan", Outcome::Pass)],
        ));
        assert_eq!(
            (p.kind, p.run.as_str(), p.name.as_str(), p.title.as_str()),
            ("run", "r1", "Implement my tickets", "COM-1 Fix the login")
        );
        assert_eq!((p.state, p.now.as_str()), (Standing::Working, "Implement"));
        assert_eq!((p.machine.as_str(), p.open), ("hp", true));
        assert_eq!(p.pipeline, "implement-my-tickets");
        assert!(
            bar(&p).starts_with("✓Plan •Implement ·Review ·QA ·"),
            "{}",
            bar(&p)
        );
        assert!(!bar(&p).contains("Fix"), "{}", bar(&p));

        let p = of_run(&run(
            RunState::Running,
            "fix",
            &[
                ("plan", Outcome::Pass),
                ("implement", Outcome::Pass),
                ("review", Outcome::Fail),
            ],
        ));
        assert!(
            bar(&p).starts_with("✓Plan ✓Implement ✗Review •Fix ·QA ·"),
            "{}",
            bar(&p)
        );
    }

    #[test]
    fn a_run_says_what_it_waits_for() {
        let mut waits = run(RunState::Waiting, "implement", &[]);
        waits.waiting = Some(Waiting {
            kind: WaitKind::NeedsYou,
            step: "implement".into(),
            reason: "Implement needs you".into(),
            screen: String::new(),
            tool_hash: String::new(),
        });
        let p = of_run(&waits);
        assert_eq!(
            (p.state, p.now.as_str(), p.open),
            (Standing::Blocked, "Implement needs you", true)
        );

        let waiting = waits.waiting.as_mut().unwrap();
        waiting.kind = WaitKind::WaitsFor;
        waiting.reason = "Waits for COM-123".into();
        let p = of_run(&waits);
        assert_eq!(
            (p.state, p.now.as_str(), p.open),
            (Standing::Waiting, "Waits for COM-123", true)
        );

        let mut queued = run(RunState::Queued, "implement", &[]);
        let p = of_run(&queued);
        assert_eq!(
            (p.state, p.now.as_str()),
            (Standing::Waiting, "Implement is queued")
        );
        let reason = "hp is short of memory: 92% is in use. This step starts later.";
        queued.held = Some(Held::new(HoldKind::Memory, "hp", reason.into()));
        assert_eq!(of_run(&queued).now, "hp is short of memory: 92% is in use");
        let reason = "Waits for the Claude plan: 94% of the weekly limit is used. Resets Mon 09:00";
        queued.held = Some(Held::new(HoldKind::PlanLimit, "hp", reason.into()));
        let p = of_run(&queued);
        assert_eq!(
            (p.state, p.now.as_str()),
            (
                Standing::Waiting,
                "Waits for the Claude plan: 94% of the weekly limit is used"
            )
        );

        let mut checks = run(RunState::Running, "implement", &[]);
        checks.state_of("implement").watch.status = "3 of 5 checks passed".into();
        assert_eq!(of_run(&checks).now, "3 of 5 checks passed");

        let mut away = run(RunState::Running, "implement", &[]);
        away.offline_since = Some(at(0).to_rfc3339());
        let p = of_run(&away);
        assert_eq!(
            (p.state, p.now.as_str()),
            (Standing::Offline, "hp is offline")
        );
    }

    #[test]
    fn a_run_that_ended_shows_only_what_it_did() {
        let did = [("plan", Outcome::Pass), ("implement", Outcome::Pass)];
        let p = of_run(&run(RunState::Done, "", &did));
        assert_eq!(
            line(&p),
            (Standing::Done, "Done", "✓Plan ✓Implement".into(), false)
        );
        let p = of_run(&run(RunState::Dropped, "implement", &did[..1]));
        assert_eq!(
            line(&p),
            (Standing::Ended, "Dropped", "✓Plan ✗Implement".into(), false)
        );
    }

    #[test]
    fn a_run_stands_for_its_own_sessions() {
        let run = run(RunState::Running, "implement", &[]);
        let busy = view(
            vec![
                session("hp", "hp-app", Activity::Active),
                session("hp", "hp-other", Activity::Active),
            ],
            true,
        );
        let tracked = [
            followed("hp", "hp-app", "working"),
            followed("hp", "hp-other", "working"),
        ];
        let names = |conversation: &str, events: &[Value]| {
            of(
                conversation,
                events,
                &tracked,
                std::slice::from_ref(&run),
                &busy,
                at(60),
            )
            .into_iter()
            .map(|p| p.name)
            .collect::<Vec<_>>()
        };
        assert_eq!(names("c", &[]), ["Implement my tickets", "hp-other"]);
        assert_eq!(names("other", &[]), ["hp-app", "hp-other"]);
        let started = json!({
            "role": "action", "tool": "run_pipeline",
            "result": { "ok": true, "text": r#"{ "runs": [{ "id": "r1", "subject": "COM-1" }] }"# },
        });
        assert_eq!(
            names("other", &[started]),
            ["Implement my tickets", "hp-other"],
            "a run started from here is told here"
        );
    }

    #[test]
    fn the_same_name_on_two_machines_is_two_lines() {
        let busy = view(
            vec![
                session("hp", "app", Activity::Active),
                session("mini", "app", Activity::Idle),
            ],
            true,
        );
        let tracked = [
            followed("hp", "app", "working"),
            followed("mini", "app", "idle"),
        ];
        let events = [
            json!({ "role": "session", "machine": "mini", "name": "app", "state": "idle", "said": "Done on mini." }),
        ];
        let all = of("c", &events, &tracked, &[], &busy, at(60));
        let told: Vec<_> = all
            .iter()
            .map(|p| (p.machine.as_str(), p.now.as_str()))
            .collect();
        assert_eq!(told, [("hp", "Working"), ("mini", "Done on mini.")]);
    }

    #[test]
    fn what_needs_the_person_comes_first() {
        let names = ["a", "b", "c", "d"];
        let states = [
            Activity::Idle,
            Activity::Active,
            Activity::Blocked,
            Activity::Active,
        ];
        let sessions = names
            .iter()
            .zip(states)
            .map(|(n, a)| session("hp", n, a))
            .collect();
        let tracked: Vec<Tracked> = names.iter().map(|n| followed("hp", n, "idle")).collect();
        let events = [json!({ "role": "session", "machine": "hp", "name": "a", "state": "idle" })];
        let all = of("c", &events, &tracked, &[], &view(sessions, true), at(60));
        let order: Vec<_> = all.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(order, ["c", "b", "d", "a"]);
    }
}
