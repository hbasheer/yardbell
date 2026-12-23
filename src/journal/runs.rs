use super::{Entry, How, Who};
use crate::pipeline::definition::{Outcome, Step, StepKind, UpdateAction};
use crate::pipeline::record::{HoldKind, Run, RunState, Seen, Subject, WaitKind, Waiting};
use crate::pulls::PullView;

// What the page showed when the person decided: the commit on the card and how long it was open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub head: String,
    pub seconds: Option<u32>,
}

fn about(run: &Run) -> String {
    let name = &run.pipeline_name;
    match &run.subject {
        Subject {
            ticket: Some(t), ..
        } if !t.id.is_empty() => format!("\"{name}\" for {}", t.id),
        Subject { pr: Some(p), .. } if p.forge == "gitlab" => {
            format!("\"{name}\" for !{}", p.number)
        }
        Subject { pr: Some(p), .. } => format!("\"{name}\" for #{}", p.number),
        _ => format!("\"{name}\""),
    }
}

fn of(entry: Entry, run: &Run) -> Entry {
    let place = &run.place;
    let ticket = run.subject.ticket.as_ref().map_or("", |t| t.id.as_str());
    let entry = entry
        .run(&run.id, &run.pipeline)
        .conversation(&run.conversation)
        .machine(&place.machine)
        .folder(&place.folder)
        .branch(&place.branch)
        .ticket(ticket);
    match run.pull_url() {
        Some(url) => entry.pull_at(url),
        None => entry,
    }
}

pub fn started(run: &Run) -> Entry {
    let text = format!("Started {}", about(run));
    let entry = match run.started_by.as_str() {
        "a trigger" => Entry::by(Who::Trigger, "run.started", text),
        "a webhook" => Entry::by(Who::OutsideTool, "run.started", text),
        crate::pipeline::record::STARTED_BY_AI => Entry::by(Who::Ai, "run.started", text),
        _ => Entry::acted("run.started", text),
    };
    let title = run.subject.ticket.as_ref().map_or("", |t| t.title.as_str());
    of(entry, run).outside(title).quiet(false)
}

// What a change of a run says to somebody who reads the log: what was decided, then where the run
// stands because of it.
pub fn changed(before: &Run, after: &Run, seen: &Seen) -> Vec<Entry> {
    if before == after {
        return Vec::new();
    }
    decided(before, after, seen)
        .into_iter()
        .chain(done(before, after, seen))
        .chain(resumed(before, after, seen))
        .chain(waits(before, after, seen))
        .chain(held(before, after))
        .chain(finished(before, after))
        .collect()
}

fn step_of<'a>(run: &'a Run, id: &str) -> Option<&'a Step> {
    run.definition.as_ref()?.step(id)
}

// What the run itself did outside Yardbell.
fn done(before: &Run, after: &Run, seen: &Seen) -> Option<Entry> {
    let by = |what: &str, text: String| of(Entry::by(Who::Pipeline, what, text), after);
    let at = step_of(before, &before.step).map(|s| &s.kind);
    match (seen, at) {
        (Seen::Opened(Ok(pull)), _) => {
            let text = format!("{} opened a draft pull request", about(after));
            Some(by("pull.opened", text).pull_at(&pull.url))
        }
        (
            Seen::Linear(Ok(())) | Seen::Called(Ok(_)),
            Some(StepKind::Update {
                action: UpdateAction::Move,
                state,
            }),
        ) => {
            let ticket = after.subject.ticket.as_ref()?;
            let text = format!("Moved {} to {state}", ticket.id);
            Some(by("linear.moved", text))
        }
        _ => None,
    }
}

fn decided(before: &Run, after: &Run, seen: &Seen) -> Option<Entry> {
    let about = about(before);
    let waiting = before.waiting.as_ref();
    let kind = waiting.map(|w| w.kind);
    let step = waiting.map_or(before.step.as_str(), |w| w.step.as_str());
    let at = step_of(before, step);
    let name = at.map_or(step, |s| s.name.as_str());
    let entry = match seen {
        Seen::Drop => Entry::acted("run.dropped", format!("Dropped {about}")),
        Seen::AcceptTool => {
            let (word, read) = match at.map(|s| &s.kind) {
                Some(StepKind::Command { command, .. }) => ("command", command.clone()),
                Some(StepKind::Tool { server, tool, .. }) => ("tool", format!("{server}: {tool}")),
                _ => ("tool", String::new()),
            };
            let text = format!("Accepted the {word} of the step \"{name}\" in {about}");
            Entry::acted("tool.accepted", text).outside(read)
        }
        Seen::Continue(outcome) if kind == Some(WaitKind::WaitStep) => {
            let (what, word) = match outcome {
                Outcome::Pass => ("run.approved", "Approved"),
                _ => ("run.rejected", "Sent back"),
            };
            Entry::acted(what, format!("{word} {about}")).how(How::Card)
        }
        Seen::Continue(outcome) => {
            let word = match outcome {
                Outcome::Pass => "passed",
                Outcome::Fail => "failed",
                Outcome::NeedsYou => "needing you",
            };
            let text = format!("Counted the step \"{name}\" as {word} in {about}");
            Entry::acted("run.answered", text)
        }
        Seen::Retry if kind == Some(WaitKind::Outside) => Entry::acted(
            "run.answered",
            format!("Let {about} go on although its ticket comes from outside"),
        ),
        Seen::GoOn { .. } if before.can_start_anyway() => {
            let why = before.held.as_ref().map_or("", |h| h.reason.as_str());
            let text = format!("Let {about} start although it was held back");
            Entry::acted("run.answered", text).outside(why)
        }
        Seen::GoOn { note, did } => {
            let text = match did {
                true => format!("Did the step that {about} needed"),
                false => format!("Let {about} go on at once"),
            };
            Entry::acted("run.answered", text).outside(note.as_str())
        }
        Seen::Retry if kind.is_some_and(|k| k.is_pause()) => {
            Entry::acted("run.answered", format!("Let {about} go on at once"))
        }
        Seen::Retry => Entry::acted(
            "run.answered",
            format!("Tried the step \"{name}\" again in {about}"),
        ),
        Seen::StartNext => {
            let text = format!("Moved {about} to the front of the queue");
            Entry::acted("run.answered", text)
        }
        Seen::RunsOn { why, .. } => {
            let text = format!("{about} runs on another agent");
            Entry::by(Who::Pipeline, "run.agent_changed", text).outside(why.as_str())
        }
        Seen::Answer(text) => {
            Entry::acted("run.answered", format!("Answered {about}")).outside(text.as_str())
        }
        Seen::RaiseLimit(limit) => Entry::acted(
            "run.answered",
            format!(
                "Raised the limit of {about} to {} tokens",
                crate::pipeline::tokens::group(*limit)
            ),
        ),
        _ => return None,
    };
    let entry = of(entry, after).quiet(false);
    Some(entry.why(&kind.map(word).unwrap_or_default()))
}

// The pull request as Yardbell last read it, and the commit that was approved: the one on the card,
// else the pull request's, else the one the run's last review read.
pub fn approved(entry: Entry, run: &Run, pull: Option<&PullView>, shown: &Shown) -> Entry {
    let entry = match pull {
        Some(pull) => entry.pull(pull),
        None => entry,
    };
    let reviewed = run
        .steps
        .values()
        .filter_map(|st| Some((&st.ended, st.judged.as_ref()?.head.as_str())))
        .max_by_key(|(ended, _)| *ended)
        .map_or("", |(_, head)| head);
    let commit = [shown.head.as_str(), entry.commit.as_str(), reviewed]
        .into_iter()
        .find(|c| !c.is_empty())
        .unwrap_or_default()
        .to_string();
    entry.commit(&commit).read(shown.seconds)
}

// A wait that ended because what the run waited for was there.
fn resumed(before: &Run, after: &Run, seen: &Seen) -> Option<Entry> {
    let alone = matches!(seen, Seen::Tick | Seen::Looked { .. });
    if !alone || !before.goes_on_alone() || after.state == RunState::Waiting {
        return None;
    }
    let text = format!("{} goes on by itself", about(after));
    let why = before.waiting.as_ref().map_or("", |w| w.reason.as_str());
    let entry = Entry::by(Who::Pipeline, "run.resumed", text).outside(why);
    Some(of(entry, after))
}

fn waits(before: &Run, after: &Run, seen: &Seen) -> Option<Entry> {
    let now = after.waiting.as_ref()?;
    let at = |w: &Waiting| (w.kind, w.step.clone());
    if after.state != RunState::Waiting || before.waiting.as_ref().map(at) == Some(at(now)) {
        return None;
    }
    let text = format!("{} {}", about(after), says(now.kind));
    // The stop of the session or of everything has a line of its own.
    let told = matches!(seen, Seen::Halted | Seen::PersonStopped(_));
    let entry = Entry::by(Who::Pipeline, "run.waiting", text)
        .outside(now.reason.as_str())
        .why(&word(now.kind))
        .quiet(told);
    Some(of(entry, after))
}

fn says(kind: WaitKind) -> &'static str {
    match kind {
        WaitKind::WaitStep => "waits for your approval",
        WaitKind::Asking => "has a question on its screen",
        WaitKind::Questions => "has questions for you",
        WaitKind::NeedsYou => "needs you",
        WaitKind::NoResult => "ended a step without a result",
        WaitKind::ToolChanged => "waits for you to read a tool or command that changed",
        WaitKind::Outside => "waits because its ticket comes from outside",
        WaitKind::CiUnsettled => "waits for checks that do not settle",
        WaitKind::RunLimit => "stopped: a step ran as often as it may",
        WaitKind::TimeLimit => "stopped: a step took too long",
        WaitKind::Refused => "stopped: your rules refuse its next step",
        WaitKind::Offline => "stopped: its machine is offline",
        WaitKind::Closed => "stopped: its ticket was closed",
        WaitKind::Push => "stopped: it could not push",
        WaitKind::Unchanged => "stopped: the code was already reviewed",
        WaitKind::TokenLimit => "stopped at its token limit",
        WaitKind::TokenUnknown => "stopped: its tokens cannot be counted",
        WaitKind::Stopped => "stopped",
        WaitKind::WaitsFor => "waits for other work to be done first",
        WaitKind::ContinueOn => "goes on at a later time",
        WaitKind::YourStep => "needs a step from you",
    }
}

fn word(kind: WaitKind) -> String {
    let word = serde_json::to_value(kind).unwrap_or_default();
    word.as_str().unwrap_or_default().to_string()
}

fn held(before: &Run, after: &Run) -> Option<Entry> {
    let (was, hold) = (before.held.as_ref(), after.held.as_ref()?);
    let new = was.is_none_or(|was| was.kind != hold.kind);
    let says = match hold.kind {
        HoldKind::Blocked if new => "waits for another ticket".to_string(),
        HoldKind::PlanLimit if new => "waits for room in its agent's plan".to_string(),
        _ if hold.told && !was.is_some_and(|was| was.told) => {
            format!("is held back on {}", hold.machine)
        }
        _ => return None,
    };
    let text = format!("{} {says}", about(after));
    let entry = Entry::by(Who::Pipeline, "run.held", text).outside(hold.reason.as_str());
    Some(of(entry, after).machine(&hold.machine))
}

fn finished(before: &Run, after: &Run) -> Option<Entry> {
    if after.state != RunState::Done || before.state == RunState::Done {
        return None;
    }
    let took = super::took(&after.started, chrono::Local::now());
    let (how, why) = match after.ended_on_a_fail() {
        Some(_) => ("ended on a failed step", "fail"),
        None => ("finished", "pass"),
    };
    let entry = Entry::by(
        Who::Pipeline,
        "run.finished",
        format!("{} {how}{took}", about(after)),
    )
    .outside(changes(after))
    .why(why);
    Some(of(entry, after))
}

// What the run changed, in the words of its last step that said so.
pub fn changes(run: &Run) -> String {
    run.steps
        .values()
        .filter(|st| !st.sections.changes.is_empty())
        .max_by_key(|st| st.ended.clone())
        .map(|st| st.sections.changes.clone())
        .unwrap_or_default()
}
