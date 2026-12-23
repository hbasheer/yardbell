use super::checks::{self, Read, Verdict};
use super::definition::{MachineChoice, Outcome, Step, StepKind, END, WAIT};
use super::plans::Plans;
use super::record::{
    CommandRan, Effect, Entry, Fate, Held, HoldKind, Pause, PrRef, Question, Run, RunState, Seen,
    WaitKind, Waiting,
};
use super::tokens;
use crate::config::Pipelines as Cfg;
use crate::pulls::both;
use chrono::{DateTime, Duration, Local};
use std::cmp::Reverse;
use std::collections::HashMap;

pub const HALTED: &str = "The emergency stop ended this step.";
const OFFLINE_MINUTES: i64 = 30;
const RETRY_MINUTES: [i64; 4] = [1, 2, 4, 8];
const SCREEN_LINES: usize = 10;
const SETTLE_SECONDS: i64 = 120;
const SPACING_SECONDS: i64 = 60;
const HELD_TOO_LONG_MINUTES: i64 = 30;
const LOOK_MINUTES: i64 = 5;
const AT_ONCE_MINUTES: i64 = 5;
const AT_ONCE_MAX: u32 = 3;
const YEAR_SHOWN_AFTER_DAYS: i64 = 300;

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.trim_end().lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

fn elapsed(since: &str, now: &DateTime<Local>) -> Option<i64> {
    let since = DateTime::parse_from_rfc3339(since).ok()?;
    Some((*now - since.with_timezone(&Local)).num_minutes())
}

fn due(at: Option<&String>, now: &DateTime<Local>) -> bool {
    at.is_none_or(|at| DateTime::parse_from_rfc3339(at).is_ok_and(|at| *now >= at))
}

fn day_and_time(at: &DateTime<Local>, now: &DateTime<Local>) -> String {
    let far = (*at - *now).num_days() > YEAR_SHOWN_AFTER_DAYS;
    let shape = if far {
        "%a %-d %b %Y, %H:%M"
    } else {
        "%a %-d %b, %H:%M"
    };
    at.format(shape).to_string()
}

fn duration(minutes: i64) -> String {
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h", minutes / 60)
    }
}

pub const PERSON_CONTINUED: &str = "continued by you";
const SENT_BACK: &str = "sent back by you with follow-ups";

// Who asks to continue a waiting run: a person on the run's page, or an agent's tool call, whatever
// a rule or an approved card says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Person,
    Agent,
}

// Why this outcome may not be followed from the Command step a run waits at. A pass has to rest on
// the exact approved text having run in this attempt, so nobody can pass a command that did not
// run, and only a person can pass one that failed.
pub fn continue_refused(run: &Run, outcome: Outcome, who: Who) -> Option<String> {
    let w = run.waiting.as_ref()?;
    let step = run.definition.as_ref()?.step(&w.step)?;
    let StepKind::Command { command, approved } = &step.kind else {
        return None;
    };
    let name = &step.name;
    match outcome {
        Outcome::Fail => None,
        Outcome::NeedsYou => Some(format!(
            "{name} runs a command, which passes or fails and never needs you"
        )),
        Outcome::Pass => {
            let ran = run
                .steps
                .get(&w.step)
                .and_then(|st| st.ran.as_ref())
                .filter(|r| r.command == *command && approved == command);
            match ran {
                None => {
                    let way = if w.kind == WaitKind::ToolChanged {
                        "Accept and run"
                    } else {
                        "Retry step"
                    };
                    Some(format!(
                        "{name} cannot continue on pass because its command has not run in this attempt. {way} runs it"
                    ))
                }
                Some(r) if r.passed || who == Who::Person => None,
                Some(_) => Some(format!(
                    "{name}'s command failed, and only a person on the run's page can continue on pass after that"
                )),
            }
        }
    }
}

fn current(run: &Run) -> Option<Step> {
    run.def().step(&run.step).cloned()
}

fn name_of(run: &Run, id: &str) -> String {
    run.def()
        .step(id)
        .map_or_else(|| id.to_string(), |s| s.name.clone())
}

fn wait(
    mut run: Run,
    kind: WaitKind,
    step: &str,
    reason: String,
    screen: &str,
) -> (Run, Vec<Effect>) {
    let text = if kind == WaitKind::NoResult {
        format!("{}: {reason}", run.subject.label())
    } else if kind.answerable() {
        format!("{} needs your answer", run.subject.label())
    } else {
        format!("{} stopped: {reason}", run.subject.label())
    };
    run.state = RunState::Waiting;
    run.step = step.to_string();
    run.slot = None;
    run.held = None;
    run.waiting = Some(Waiting {
        kind,
        step: step.to_string(),
        reason,
        screen: tail(screen, SCREEN_LINES),
        tool_hash: String::new(),
    });
    (run, vec![Effect::Notify { text }])
}

fn machine_for(run: &Run, step: &Step) -> String {
    match &step.kind {
        StepKind::Agent { machine, .. } => match machine {
            MachineChoice::Name(m) => m.clone(),
            MachineChoice::SameAs(other) => run
                .steps
                .get(other)
                .map(|s| s.machine.clone())
                .unwrap_or_default(),
            MachineChoice::Pick(_) => run.place.machine.clone(),
        },
        _ => String::new(),
    }
}

// Why a run with a limit may not start another step without the person saying so.
fn held(run: &Run) -> Option<(WaitKind, String)> {
    let limit = run.tokens.limit?;
    if run.tokens.passed() {
        return Some((
            WaitKind::TokenLimit,
            tokens::over_limit(run.tokens.used(), limit),
        ));
    }
    if run.tokens.go_on_unknown {
        return None;
    }
    let why = run.tokens.unknown.values().next()?;
    Some((WaitKind::TokenUnknown, tokens::cannot_check(why, limit)))
}

// A step that uses no tokens goes through past the limit, and nothing else may then say so: the
// run could end without ever waiting.
fn enter(run: Run, id: &str, now: &DateTime<Local>, past_limit: bool) -> (Run, Vec<Effect>) {
    let free = run
        .def()
        .step(id)
        .is_some_and(|s| !tokens::uses_tokens(&s.kind));
    let (mut run, mut effects) = enter_step(run, id, now, past_limit);
    if free && run.tokens.passed() && !run.tokens.told {
        run.tokens.told = true;
        let text = format!(
            "{}: {}. Steps that use tokens wait for you",
            run.subject.label(),
            tokens::over_limit(run.tokens.used(), run.tokens.limit.unwrap_or_default())
        );
        effects.push(Effect::Notify { text });
    }
    (run, effects)
}

// Enters a step: an agent step waits for a slot on its machine, a built-in step runs at once.
fn enter_step(
    mut run: Run,
    id: &str,
    now: &DateTime<Local>,
    past_limit: bool,
) -> (Run, Vec<Effect>) {
    let Some(step) = run.def().step(id).cloned() else {
        let reason = format!("the step {id} does not exist in this version");
        return wait(run, WaitKind::Stopped, id, reason, "");
    };
    if let Some((kind, reason)) =
        held(&run).filter(|_| !past_limit && tokens::uses_tokens(&step.kind))
    {
        return wait(run, kind, id, reason, "");
    }
    // Comes ahead of the limit: a loop stopped here has not run the command since the last Fix.
    if matches!(step.kind, StepKind::Command { .. }) {
        let st = run.state_of(id);
        st.ran = None;
        st.overridden = false;
    }
    if let Some(st) = run.steps.get_mut(id).filter(|_| past_limit) {
        st.at_once = 0;
    }
    let counted = |s: &super::record::StepState| s.runs.saturating_sub(s.paused);
    let runs = run.steps.get(id).map_or(0, counted);
    if runs >= step.max_runs && !past_limit {
        let times = if runs == 1 { "time" } else { "times" };
        let reason = format!("{} ran {runs} {times}", step.name);
        return wait(run, WaitKind::RunLimit, id, reason, "");
    }
    run.step = id.to_string();
    run.step_since = now.to_rfc3339();
    run.retried = false;
    run.next_try = None;
    run.waiting = None;
    run.slot = None;
    run.held = None;
    run.history.push(Entry {
        step: id.to_string(),
        outcome: None,
        at: now.to_rfc3339(),
        ..Default::default()
    });
    let effect = match &step.kind {
        StepKind::Agent { .. } => {
            run.state = RunState::Queued;
            run.slot = Some(machine_for(&run, &step));
            return (run, vec![]);
        }
        StepKind::Wait { message } => {
            let reason = if message.trim().is_empty() {
                format!("{} waits for you to continue", step.name)
            } else {
                message.clone()
            };
            return wait(run, WaitKind::WaitStep, id, reason, "");
        }
        StepKind::Plan { .. } => Effect::Plan { step: id.into() },
        StepKind::Push => Effect::Push { step: id.into() },
        StepKind::Checks { .. } => Effect::Checks { step: id.into() },
        StepKind::Update { .. } => Effect::Linear { step: id.into() },
        StepKind::Report => Effect::Report { step: id.into() },
        StepKind::Call { .. } => Effect::Call { step: id.into() },
        StepKind::Tool { .. } => Effect::Tool { step: id.into() },
        StepKind::Command { .. } => Effect::Command { step: id.into() },
    };
    let st = run.state_of(id);
    st.runs += 1;
    st.started = now.to_rfc3339();
    run.state = RunState::Running;
    (run, vec![effect])
}

fn note_outcome(run: &mut Run, step: &str, outcome: Outcome, now: &DateTime<Local>) {
    let st = run.state_of(step);
    st.outcome = Some(outcome);
    st.ended = now.to_rfc3339();
    if let Some(last) = run.history.iter_mut().rev().find(|e| e.step == step) {
        last.outcome = Some(outcome);
    }
}

// Follows the line for an outcome from the current step.
fn follow(mut run: Run, outcome: Outcome, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let from = run.step.clone();
    let Some(step) = current(&run) else {
        let reason = format!("{from} does not exist");
        return wait(run, WaitKind::Stopped, &from, reason, "");
    };
    note_outcome(&mut run, &from, outcome, now);
    run.state_of(&from).also.clear();
    let report = run
        .steps
        .get(&from)
        .map(|s| s.report.clone())
        .unwrap_or_default();
    match step.next.of(outcome) {
        END => {
            run.state = RunState::Done;
            run.ended = now.to_rfc3339();
            run.step = String::new();
            run.slot = None;
            run.waiting = None;
            (run, vec![Effect::StopSessions])
        }
        WAIT if outcome == Outcome::NeedsYou => {
            let reason = format!("{} needs you", step.name);
            wait(run, WaitKind::NeedsYou, &from, reason, &report)
        }
        WAIT => {
            let reason = format!("{} {}", step.name, outcome.word());
            wait(run, WaitKind::Stopped, &from, reason, &report)
        }
        to => {
            let to = to.to_string();
            enter(run, &to, now, false)
        }
    }
}

fn until(pause: &Pause) -> Option<DateTime<Local>> {
    let at = DateTime::parse_from_rfc3339(&pause.until).ok()?;
    Some(at.with_timezone(&Local))
}

pub(super) fn short(what: &str) -> String {
    match PrRef::parse(what) {
        Some(pr) if pr.forge == "gitlab" => format!("{}!{}", pr.project, pr.number),
        Some(pr) => format!("{}#{}", pr.project, pr.number),
        None => what.to_string(),
    }
}

fn left(pause: &Pause) -> Vec<String> {
    let left = pause.refs.iter().filter(|r| !pause.done.contains(r));
    left.map(|r| short(r)).collect()
}

fn pause_line(pause: &Pause, now: &DateTime<Local>) -> String {
    let left = left(pause);
    let at = until(pause).map(|at| day_and_time(&at, now));
    match (left.is_empty(), at) {
        (true, at) => format!("Goes on {}", at.unwrap_or_else(|| "now".into())),
        (false, None) => format!("Waits for {}", both(&left)),
        (false, Some(at)) => format!("Waits for {}, and not before {at}", both(&left)),
    }
}

fn pause(mut run: Run, mut pause: Pause, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let id = run.step.clone();
    let own = run.subject.ticket.as_ref().map(|t| t.id.to_uppercase());
    let pull = run.pull_url().cloned();
    let named = pause.refs.clone();
    pause
        .refs
        .retain(|r| Some(r) != own.as_ref() && Some(r) != pull.as_ref());
    if pause.refs.is_empty() && pause.until.is_empty() && pause.steps.is_empty() {
        let st = run.state_of(&id);
        let waits = format!("{}\nWaits for: {}", st.report, named.join(", "));
        st.report = waits.trim_start().to_string();
        return follow(run, Outcome::NeedsYou, now);
    }
    note_outcome(&mut run, &id, Outcome::NeedsYou, now);
    let name = name_of(&run, &id);
    let label = run.subject.label();
    let st = run.state_of(&id);
    let report = st.report.clone();
    if let [first, rest @ ..] = &pause.steps[..] {
        let of = match rest.len() {
            0 => String::new(),
            more => format!(" (1 of {})", more + 1),
        };
        let text = format!("{label} needs a step from you: {first}{of}");
        let yours = if rest.is_empty() { "step" } else { "steps" };
        let reason = format!("Your {yours}: {}", pause.steps.join("; "));
        st.pause = Some(pause);
        let (run, _) = wait(run, WaitKind::YourStep, &id, reason, &report);
        return (run, vec![Effect::Notify { text }]);
    }
    let line = pause_line(&pause, now);
    if st.at_once >= AT_ONCE_MAX {
        let reason = format!(
            "{name} waited {} times in a row for something that was over already. Now: {line}",
            st.at_once
        );
        return wait(run, WaitKind::NeedsYou, &id, reason, &report);
    }
    let kind = if pause.refs.is_empty() {
        WaitKind::ContinueOn
    } else {
        WaitKind::WaitsFor
    };
    st.pause = Some(pause);
    if let Some(last) = run.history.iter_mut().rev().find(|e| e.step == id) {
        last.note.clone_from(&line);
        last.paused = true;
    }
    let (mut run, _) = wait(run, kind, &id, line, &report);
    run.next_try = None;
    (run, vec![])
}

fn tick_paused(run: Run, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let Some(pause) = run.pause().cloned() else {
        return (run, vec![]);
    };
    if left(&pause).is_empty() {
        return match until(&pause).is_some_and(|at| *now < at) {
            true => (run, vec![]),
            false => pause_over(run, pause, now),
        };
    }
    look_again(run, now)
}

fn looked(mut run: Run, found: Vec<(String, Fate)>, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let Some(mut pause) = run.pause().cloned() else {
        return (run, vec![]);
    };
    let id = run.step.clone();
    pause.problem.clear();
    let mut gone = Vec::new();
    for (what, fate) in found.into_iter().filter(|(r, _)| pause.refs.contains(r)) {
        match fate {
            Fate::Open => {}
            Fate::Done if pause.done.contains(&what) => {}
            Fate::Done => pause.done.push(what),
            Fate::Gone(why) => gone.push(why),
            Fate::Unknown(why) => pause.problem = why,
        }
    }
    if !gone.is_empty() {
        let name = name_of(&run, &id);
        let report = run.state_of(&id).report.clone();
        run.state_of(&id).pause = None;
        let reason = format!("{}, and {name} waits for it", both(&gone));
        return wait(run, WaitKind::NeedsYou, &id, reason, &report);
    }
    let line = pause_line(&pause, now);
    if let Some(w) = run.waiting.as_mut() {
        w.reason = line;
    }
    let over = left(&pause).is_empty() && until(&pause).is_none_or(|at| *now >= at);
    run.state_of(&id).pause = Some(pause.clone());
    match over {
        true => pause_over(run, pause, now),
        false => (run, vec![]),
    }
}

fn pause_over(mut run: Run, pause: Pause, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let id = run.step.clone();
    let mut happened = Vec::new();
    let done: Vec<String> = pause.refs.iter().map(|r| short(r)).collect();
    if !done.is_empty() {
        let (are, their) = match done.len() {
            1 => ("is", "its change"),
            _ => ("are", "their changes"),
        };
        happened.push(format!(
            "{} {are} done. If you need {their}, bring the newest main into your branch first.",
            both(&done)
        ));
    }
    if let Some(at) = until(&pause) {
        let at = day_and_time(&at, now);
        happened.push(format!("The time you waited for, {at}, has come."));
    }
    if !pause.then.is_empty() {
        let then = pause.then.trim_end_matches('.');
        happened.push(format!("Then you wanted to: {then}."));
    }
    let st = run.state_of(&id);
    let quick = elapsed(&st.ended, now).is_some_and(|m| m < AT_ONCE_MINUTES);
    st.at_once = if quick { st.at_once + 1 } else { 0 };
    happened.push("Go on where you stopped.".into());
    resume(run, &id, happened.join(" "), now, false)
}

fn resume(
    mut run: Run,
    id: &str,
    told: String,
    now: &DateTime<Local>,
    by_person: bool,
) -> (Run, Vec<Effect>) {
    let st = run.state_of(id);
    st.pause = None;
    st.paused += 1;
    st.again = true;
    st.resumed = told;
    enter(run, id, now, by_person)
}

fn at_a_pause(run: &Run) -> bool {
    run.waiting.as_ref().is_some_and(|w| w.kind.is_pause())
}

fn person_ends_the_pause(
    run: Run,
    note: &str,
    did: bool,
    now: &DateTime<Local>,
) -> (Run, Vec<Effect>) {
    let Some(pause) = run.pause().cloned() else {
        return (run, vec![]);
    };
    let left = left(&pause);
    let told = if !pause.steps.is_empty() {
        let said = match did {
            true => "The person did this",
            false => "The person asks you to go on without this, which is not done",
        };
        format!("{said}:\n- {}", pause.steps.join("\n- "))
    } else if !left.is_empty() {
        let are = if left.len() == 1 { "is" } else { "are" };
        format!(
            "The person asks you to go on now. {} {are} not done yet.",
            both(&left)
        )
    } else {
        let at = until(&pause).map_or_else(String::new, |at| day_and_time(&at, now));
        format!("The person asks you to go on now, before {at}.")
    };
    let told = match (note.trim(), pause.steps.is_empty()) {
        ("", true) => format!("{told} Go on where you stopped."),
        ("", false) => format!("{told}\n\nGo on where you stopped."),
        (note, _) => format!("{told}\n\nThe person adds: {note}\n\nGo on where you stopped."),
    };
    let id = run.step.clone();
    resume(run, &id, told, now, true)
}

// Nothing started yet, so this try does not count.
fn blocked(mut run: Run, by: &[String], now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let id = run.step.clone();
    let since = run
        .held
        .take()
        .filter(|h| h.kind == HoldKind::Blocked)
        .map_or_else(|| now.to_rfc3339(), |h| h.since);
    if run.state == RunState::Running {
        let st = run.state_of(&id);
        st.runs = st.runs.saturating_sub(1);
        if run.history.last().is_some_and(|e| e.step == id) {
            run.history.pop();
        }
    }
    run.state = RunState::Queued;
    run.slot = None;
    run.next_try = Some((*now + Duration::minutes(LOOK_MINUTES)).to_rfc3339());
    let reason = format!("Blocked by {} in Linear", both(by));
    run.held = Some(Held {
        since,
        ..Held::new(HoldKind::Blocked, "", reason)
    });
    (run, vec![])
}

fn look_again(mut run: Run, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    if !due(run.next_try.as_ref(), now) {
        return (run, vec![]);
    }
    run.next_try = Some((*now + Duration::minutes(LOOK_MINUTES)).to_rfc3339());
    let step = run.step.clone();
    (run, vec![Effect::Look { step }])
}

#[derive(Clone, Copy, PartialEq)]
enum Ended {
    WithoutResult,
    NotStarted,
}

// A step that ended without a usable result runs once more before the run waits. One whose
// session never started has no terminal to look at, so its wait gives the reason instead.
fn again(mut run: Run, ended: Ended, screen: &str, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let id = run.step.clone();
    let kind = current(&run).map(|s| s.kind);
    if run.retried {
        let name = name_of(&run, &id);
        let (wait_kind, reason) = match (&kind, ended) {
            (Some(StepKind::Command { .. }), _) => {
                (WaitKind::Stopped, format!("{name} could not run"))
            }
            (_, Ended::NotStarted) => (WaitKind::Stopped, format!("{name} could not start")),
            _ => (WaitKind::NoResult, format!("{name} ended without a result")),
        };
        return wait(run, wait_kind, &id, reason, screen);
    }
    let spends = current(&run).is_none_or(|s| tokens::uses_tokens(&s.kind));
    if let Some((kind, reason)) = held(&run).filter(|_| spends) {
        return wait(run, kind, &id, reason, screen);
    }
    run.retried = true;
    run.step_since = now.to_rfc3339();
    match kind {
        Some(StepKind::Plan { .. }) => return (run, vec![Effect::Plan { step: id }]),
        // Starts no agent, so it never queues for a slot or waits for memory.
        Some(StepKind::Command { .. }) => return (run, vec![Effect::Command { step: id }]),
        _ => {}
    }
    // A step whose agent died may have died of the memory the hold watches, so its second try
    // queues like any other start.
    if run.slot.is_none() {
        run.slot = run.steps.get(&id).map(|s| s.machine.clone());
    }
    run.state = RunState::Queued;
    (run, vec![])
}

fn tick(mut run: Run, cfg: &Cfg, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let id = run.step.clone();
    if run.state == RunState::Queued {
        let offline = run
            .offline_since
            .as_deref()
            .and_then(|since| elapsed(since, now))
            .is_some_and(|m| m >= OFFLINE_MINUTES);
        if offline {
            let machine = run.slot.clone().unwrap_or_default();
            return wait(
                run,
                WaitKind::Offline,
                &id,
                format!("{machine} is offline"),
                "",
            );
        }
        return held_too_long(run, now);
    }
    if run.state != RunState::Running {
        return (run, vec![]);
    }
    let watching = current(&run).is_some_and(|s| matches!(s.kind, StepKind::Checks { .. }));
    if let Some(at) = run.next_try.clone() {
        if DateTime::parse_from_rfc3339(&at).is_ok_and(|at| *now >= at) {
            run.next_try = None;
            let effect = if watching {
                Effect::Checks { step: id }
            } else {
                Effect::Plan { step: id }
            };
            return (run, vec![effect]);
        }
    }
    let Some(step) = current(&run) else {
        return (run, vec![]);
    };
    if !watching && !matches!(step.kind, StepKind::Agent { .. } | StepKind::Plan { .. }) {
        return (run, vec![]);
    }
    let limit = step.minutes.unwrap_or(cfg.minutes) as i64;
    match elapsed(&run.step_since, now).filter(|m| *m > limit) {
        Some(m) if watching => {
            let waited = duration(m);
            let reason = match run.steps.get(&id).map(|s| s.watch.status.as_str()) {
                Some(status) if !status.is_empty() => {
                    format!("{} waited {waited}: {status}", step.name)
                }
                _ => format!("{} waited {waited}", step.name),
            };
            wait(run, WaitKind::TimeLimit, &id, reason, "")
        }
        Some(m) => {
            let reason = format!("{} has run for {}", step.name, duration(m));
            wait(run, WaitKind::TimeLimit, &id, reason, "")
        }
        // A restart between a read and what came of it leaves nothing due, so the wait asks again.
        None if watching && run.next_try.is_none() => (run, vec![Effect::Checks { step: id }]),
        None => (run, vec![]),
    }
}

// The run stays queued so it starts by itself, but the person hears of it once.
fn held_too_long(mut run: Run, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let label = run.subject.label();
    let lasts = |h: &&mut Held| h.kind.is_memory() && !h.told;
    let Some(held) = run.held.as_mut().filter(lasts) else {
        return (run, vec![]);
    };
    let minutes = elapsed(&held.since, now).unwrap_or_default();
    if minutes < HELD_TOO_LONG_MINUTES {
        return (run, vec![]);
    }
    held.told = true;
    let text = format!(
        "{label} has been held for {}: {}",
        duration(minutes),
        held.reason
    );
    (run, vec![Effect::Notify { text }])
}

// A person who answers a stopped wait starts its count again, or the next commit would stop it.
fn count_again(run: &mut Run, step: &str) {
    let watches = run
        .def()
        .step(step)
        .is_some_and(|s| matches!(s.kind, StepKind::Checks { .. }));
    if watches {
        run.state_of(step).watch = checks::Watch::default();
    }
}

// The report opens with the reason, which the run page already shows above this text.
fn under_reason<'a>(report: &'a str, reason: &str) -> &'a str {
    report
        .strip_prefix(reason)
        .map_or(report, |rest| rest.trim_start_matches('.').trim_start())
}

fn waits_on_an_unsettled_check(run: &Run) -> bool {
    run.waiting
        .as_ref()
        .is_some_and(|w| w.kind == WaitKind::CiUnsettled)
}

// The person has been told, and a re-run needs nothing from them, so the wait keeps reading until
// its time limit, and then only they can move it on.
fn tick_unsettled(mut run: Run, cfg: &Cfg, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let Some(step) = current(&run) else {
        return (run, vec![]);
    };
    let limit = step.minutes.unwrap_or(cfg.minutes) as i64;
    if let Some(m) = elapsed(&run.step_since, now).filter(|m| *m > limit) {
        run.next_try = None;
        if let Some(w) = run.waiting.as_mut() {
            w.kind = WaitKind::TimeLimit;
            w.reason = format!("{} waited {}: {}", step.name, duration(m), w.reason);
        }
        return (run, vec![]);
    }
    if !due(run.next_try.as_ref(), now) {
        return (run, vec![]);
    }
    run.next_try = None;
    (run, vec![Effect::Checks { step: step.id }])
}

fn checks_read(
    mut run: Run,
    read: Read,
    every_seconds: u64,
    now: &DateTime<Local>,
) -> (Run, Vec<Effect>) {
    let id = run.step.clone();
    let Some(StepKind::Checks { require_approval }) = current(&run).map(|s| s.kind) else {
        return (run, vec![]);
    };
    let next_read = (*now + Duration::seconds(every_seconds as i64)).to_rfc3339();
    let open = waits_on_an_unsettled_check(&run);
    if open && !matches!(read, Read::Found(_)) {
        run.next_try = Some(next_read);
        return (run, vec![]);
    }
    let verdict = match read {
        Read::Found(pull) => {
            if run.pull.is_none() {
                run.pull = Some(super::record::PullRef {
                    url: pull.url.clone(),
                    number: pull.number,
                });
            }
            checks::judge(&mut run.state_of(&id).watch, &pull, require_approval, now)
        }
        Read::NoPull => {
            Verdict::Hold("No pull or merge request is open for this branch yet".into())
        }
        Read::Problem(e) => Verdict::Hold(e),
        Read::Blocked(reason) => Verdict::Stop {
            reason,
            report: String::new(),
        },
    };
    if open && !matches!(verdict, Verdict::Unsettled { .. }) {
        run.waiting = None;
        run.state = RunState::Running;
        run.step_since = now.to_rfc3339();
    }
    match verdict {
        Verdict::Hold(status) => {
            run.state_of(&id).watch.status = status;
            run.next_try = Some(next_read);
            (run, vec![])
        }
        Verdict::Unsettled { reason, report } if open => {
            run.state_of(&id).report.clone_from(&report);
            let screen = tail(under_reason(&report, &reason), SCREEN_LINES);
            if let Some(w) = run.waiting.as_mut() {
                w.reason = reason;
                w.screen = screen;
            }
            run.next_try = Some(next_read);
            (run, vec![])
        }
        Verdict::Unsettled { reason, report } => {
            run.state_of(&id).report.clone_from(&report);
            let screen = under_reason(&report, &reason).to_string();
            let (mut run, effects) = wait(run, WaitKind::CiUnsettled, &id, reason, &screen);
            run.next_try = Some(next_read);
            (run, effects)
        }
        Verdict::Pass(report) => {
            run.state_of(&id).report = report;
            follow(run, Outcome::Pass, now)
        }
        Verdict::Fail(report) => {
            run.state_of(&id).report = report;
            follow(run, Outcome::Fail, now)
        }
        Verdict::Stop { reason, report } => {
            if !report.is_empty() {
                run.state_of(&id).report = report.clone();
            }
            wait(run, WaitKind::Stopped, &id, reason, &report)
        }
    }
}

fn answer(mut run: Run, text: String, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let Some(w) = run.waiting.clone().filter(|w| w.kind.answerable()) else {
        return (run, vec![]);
    };
    match w.kind {
        WaitKind::Questions => {
            for q in run.questions.iter_mut().filter(|q| q.answer.is_empty()) {
                q.answer = text.clone();
                q.at = now.to_rfc3339();
            }
            enter(run, &w.step, now, true)
        }
        WaitKind::Asking => {
            run.waiting = None;
            run.state = RunState::Running;
            run.step_since = now.to_rfc3339();
            let machine = run.steps.get(&w.step).map(|s| s.machine.clone());
            run.slot = machine;
            (run, vec![Effect::Answer { step: w.step, text }])
        }
        _ => {
            let st = run.state_of(&w.step);
            st.answer = text;
            st.again = true;
            enter(run, &w.step, now, true)
        }
    }
}

pub fn wrote(run: &Run) -> Option<&Step> {
    let writes = |s: &&Step| {
        let ran = run.steps.get(&s.id).is_some_and(|st| st.runs > 0);
        let agent = matches!(
            s.kind,
            StepKind::Agent {
                read_only: false,
                ..
            }
        );
        ran && agent
    };
    run.definition.as_ref()?.steps.iter().find(writes)
}

// Where a run that waits for approval takes follow-ups to: the first step that wrote code, so
// every check after it runs again on the new code.
pub fn takes_more(run: &Run) -> Option<String> {
    let w = run.waiting.as_ref()?;
    if run.state != RunState::Waiting || w.kind != WaitKind::WaitStep {
        return None;
    }
    Some(wrote(run)?.id.clone())
}

fn also(mut run: Run, wanted: Vec<String>, now: &DateTime<Local>) -> (Run, Vec<Effect>) {
    let Some(step) = takes_more(&run) else {
        return (run, vec![]);
    };
    if let Some(e) = run.history.last_mut() {
        e.note = SENT_BACK.into();
    }
    let st = run.state_of(&step);
    st.also = wanted;
    st.again = true;
    enter(run, &step, now, true)
}

pub fn start(run: Run, now: DateTime<Local>) -> (Run, Vec<Effect>) {
    let first = run.def().start.clone();
    enter(run, &first, &now, false)
}

pub fn step(mut run: Run, seen: Seen, cfg: &Cfg, now: DateTime<Local>) -> (Run, Vec<Effect>) {
    let now = &now;
    if !run.tokens.raised {
        run.tokens.limit = run
            .definition
            .as_ref()
            .and_then(|def| tokens::limit_for(def, cfg));
    }
    // Teardown runs after a run has ended, so its answer comes to a run that is no longer active.
    let seen = match seen {
        Seen::TornDown(problem) => {
            run.teardown_problem = problem.unwrap_or_default();
            return (run, vec![]);
        }
        // Comes ahead of its session, which a run dropped meanwhile still stops and tears down.
        Seen::WorktreeMade { step, path, repo } => {
            let st = run.state_of(&step);
            st.made = path;
            st.repo = repo;
            return (run, vec![]);
        }
        Seen::Pinned { step, pin } => {
            let st = run.state_of(&step);
            st.pin = Some(pin);
            st.again = false;
            return (run, vec![]);
        }
        Seen::TokensRead {
            found,
            known,
            unknown,
            ending,
        } => {
            run.tokens.note(found, known);
            run.tokens.unknown.extend(unknown);
            run.tokens.read_at = now.to_rfc3339();
            // A step already going finishes, since stopping it could throw its work away. When
            // it ends the run waits, and saying so then is enough.
            let crossed = !ending
                && !run.tokens.told
                && run.tokens.passed()
                && run.state == RunState::Running;
            if !crossed {
                return (run, vec![]);
            }
            run.tokens.told = true;
            let text = format!(
                "{}: {}. This step finishes, and the next step that uses tokens waits for you",
                run.subject.label(),
                tokens::over_limit(run.tokens.used(), run.tokens.limit.unwrap_or_default())
            );
            return (run, vec![Effect::Notify { text }]);
        }
        other => other,
    };
    if !run.state.active() {
        return (run, vec![]);
    }
    let waiting = run.state == RunState::Waiting;
    let id = run.step.clone();
    let ran_command = matches!(seen, Seen::CommandDone(_));
    match seen {
        Seen::Drop => {
            run.state = RunState::Dropped;
            run.ended = now.to_rfc3339();
            run.slot = None;
            run.held = None;
            (run, vec![Effect::StopSessions])
        }
        Seen::AcceptTool if waiting => {
            let Some(w) = run.waiting.take() else {
                return (run, vec![]);
            };
            if let Some(def) = run.definition.as_mut() {
                let saved = def.steps.iter_mut().find(|s| s.id == w.step);
                match saved.map(|s| &mut s.kind) {
                    Some(StepKind::Tool { schema_hash, .. }) => {
                        schema_hash.clone_from(&w.tool_hash);
                    }
                    Some(StepKind::Command { command, approved }) => {
                        approved.clone_from(command);
                        // It waited instead of running, so that entry does not count.
                        let st = run.state_of(&w.step);
                        st.runs = st.runs.saturating_sub(1);
                    }
                    _ => {}
                }
            }
            enter(run, &w.step, now, true)
        }
        Seen::GoOn { note, did } if at_a_pause(&run) => person_ends_the_pause(run, &note, did, now),
        Seen::Retry if at_a_pause(&run) => person_ends_the_pause(run, "", false, now),
        Seen::Retry if waiting => {
            let w = run.waiting.take();
            let kind = w.as_ref().map(|w| w.kind);
            if kind == Some(WaitKind::TokenUnknown) {
                run.tokens.go_on_unknown = true;
            }
            if kind == Some(WaitKind::Outside) {
                run.trusted = true;
            }
            let at = w.map_or(id, |w| w.step);
            // Going on past a token wait says nothing about the code, so a review of code it
            // already judged still stops and asks.
            if !matches!(kind, Some(WaitKind::TokenLimit | WaitKind::TokenUnknown)) {
                run.state_of(&at).again = true;
            }
            count_again(&mut run, &at);
            enter(run, &at, now, true)
        }
        Seen::RaiseLimit(limit) if waiting => {
            run.tokens.limit = Some(limit);
            run.tokens.raised = true;
            run.tokens.told = false;
            let at = run.waiting.take().map_or(id, |w| w.step);
            enter(run, &at, now, true)
        }
        Seen::Continue(outcome) if waiting => {
            if continue_refused(&run, outcome, Who::Person).is_some() {
                return (run, vec![]);
            }
            if let Some(w) = run.waiting.take() {
                count_again(&mut run, &w.step);
                run.step = w.step;
            }
            let at = run.step.clone();
            run.state_of(&at).pause = None;
            let failed = run
                .steps
                .get(&at)
                .and_then(|st| st.ran.as_ref())
                .is_some_and(|r| !r.passed);
            if outcome == Outcome::Pass && failed {
                run.state_of(&at).overridden = true;
                let name = name_of(&run, &at);
                run.notes.push(format!(
                    "{name}'s command failed, and a person continued on pass anyway"
                ));
            }
            // The history says when a person, not the step itself, chose the line.
            let (mut run, effects) = follow(run, outcome, now);
            if let Some(e) = run
                .history
                .iter_mut()
                .rev()
                .find(|e| e.step == at && e.outcome == Some(outcome))
            {
                e.note = PERSON_CONTINUED.into();
            }
            (run, effects)
        }
        Seen::Answer(text) if waiting => answer(run, text, now),
        Seen::Also(wanted) if waiting => also(run, wanted, now),
        Seen::Tick if waits_on_an_unsettled_check(&run) => tick_unsettled(run, cfg, now),
        Seen::Tick if run.goes_on_alone() => tick_paused(run, now),
        Seen::Looked { step, found } if step == id && run.goes_on_alone() => {
            looked(run, found, now)
        }
        Seen::ChecksRead {
            step,
            read,
            every_seconds,
        } if step == id && waits_on_an_unsettled_check(&run) => {
            checks_read(run, read, every_seconds, now)
        }
        _ if waiting => (run, vec![]),
        Seen::Blocked(by) => blocked(run, &by, now),
        Seen::Tick if run.is_blocked() => look_again(run, now),
        Seen::Unblocked if run.is_blocked() => enter(run, &id, now, false),
        Seen::GoOn { .. } if run.can_start_anyway() => {
            run.anyway = true;
            if run.is_blocked() {
                return enter(run, &id, now, false);
            }
            run.held = None;
            (run, vec![])
        }
        Seen::StartNext if run.state == RunState::Queued => {
            run.front = Some(now.to_rfc3339());
            if let Some(held) = run.held.as_mut().filter(|h| h.place > 1) {
                held.place = 1;
                if let Some((_, rest)) = held.reason.split_once(IN_LINE) {
                    held.reason = format!("{}{IN_LINE}{rest}", nth(1));
                }
            }
            (run, vec![])
        }
        Seen::RunsOn { agent, why } if run.state == RunState::Queued => {
            for step in run.definition.iter_mut().flat_map(|d| &mut d.steps) {
                if let StepKind::Agent { agent: own, .. } = &mut step.kind {
                    if own.is_empty() {
                        own.clone_from(&agent);
                    }
                }
            }
            run.notes.push(why.clone());
            run.runs_on = why;
            (run, vec![])
        }
        Seen::Unsure(why) => {
            if let Some(last) = run.history.last_mut() {
                last.note = format!(
                    "Linear could not say whether another ticket has to be done first: {why}"
                );
            }
            (run, vec![])
        }
        Seen::Tick => tick(run, cfg, now),
        Seen::Offline if run.state == RunState::Queued => {
            run.offline_since.get_or_insert_with(|| now.to_rfc3339());
            (run, vec![])
        }
        Seen::Admitted if run.state == RunState::Queued => {
            run.offline_since = None;
            run.held = None;
            run.front = None;
            run.state = RunState::Running;
            run.step_since = now.to_rfc3339();
            let machine = run.slot.clone().unwrap_or_default();
            let retried = run.retried;
            let st = run.state_of(&id);
            if !retried {
                st.runs += 1;
                st.typed = false;
            }
            st.started = now.to_rfc3339();
            st.machine = machine;
            (run, vec![Effect::Agent { step: id }])
        }
        Seen::Held(hold) if run.state == RunState::Queued => {
            // Any other hold means that its machine answers, so an old offline note must not stop
            // it later.
            if hold.as_ref().is_none_or(|h| h.kind != HoldKind::Offline) {
                run.offline_since = None;
            }
            let was = run.held.take();
            run.held = hold.map(|mut held| {
                let lasts = |was: &Held| {
                    was.kind == held.kind || (was.kind.is_memory() && held.kind.is_memory())
                };
                let was = was.filter(lasts);
                held.told = was.as_ref().is_some_and(|h| h.told);
                held.since = was.map_or_else(|| now.to_rfc3339(), |h| h.since);
                held
            });
            (run, vec![])
        }
        // Nothing started, so this try does not count towards the step's limit.
        Seen::Unchanged { step, reason } => {
            let st = run.state_of(&step);
            st.runs = st.runs.saturating_sub(1);
            wait(run, WaitKind::Unchanged, &step, reason, "")
        }
        Seen::TokenBlind { step, why } => {
            run.tokens.unknown.insert(step.clone(), why.clone());
            let Some(limit) = run.tokens.limit.filter(|_| !run.tokens.go_on_unknown) else {
                return (run, vec![]);
            };
            let st = run.state_of(&step);
            st.runs = st.runs.saturating_sub(1);
            wait(
                run,
                WaitKind::TokenUnknown,
                &step,
                tokens::cannot_check(&why, limit),
                "",
            )
        }
        Seen::Closed(_) => {
            let reason = format!("{} was closed in Linear", run.subject.label());
            wait(run, WaitKind::Closed, &id, reason, "")
        }
        Seen::Refused(reason) => wait(run, WaitKind::Refused, &id, reason, ""),
        Seen::Outside(reason) => wait(run, WaitKind::Outside, &id, reason, ""),
        Seen::Halted if run.state == RunState::Running => (
            wait(run, WaitKind::Stopped, &id, HALTED.into(), "").0,
            vec![],
        ),
        Seen::ToolChanged {
            hash,
            reason,
            shown,
        } => {
            let (mut run, effects) = wait(run, WaitKind::ToolChanged, &id, reason, &shown);
            if let Some(w) = run.waiting.as_mut() {
                w.tool_hash = hash;
                // What the person accepts must show whole, not only its last lines.
                w.screen = shown;
            }
            (run, effects)
        }
        Seen::Planned(Ok(plan)) if !plan.questions.is_empty() => {
            let at = now.to_rfc3339();
            run.questions
                .extend(plan.questions.iter().map(|q| Question {
                    asked: q.clone(),
                    answer: String::new(),
                    at: at.clone(),
                }));
            let n = plan.questions.len();
            let word = if n == 1 { "question" } else { "questions" };
            let reason = format!("{} has {n} {word}", name_of(&run, &id));
            wait(run, WaitKind::Questions, &id, reason, "")
        }
        Seen::Planned(Ok(plan))
            if run
                .home()
                .is_some_and(|h| h.machine != plan.machine || h.folder != plan.folder) =>
        {
            let home = run.home().cloned().unwrap_or_default();
            let ticket = run.subject.ticket.as_ref().map_or("", |t| t.id.as_str());
            let held = match run.held_by_ai() {
                true => format!("the AI started {ticket} in"),
                false => format!("{ticket} is a To do item of"),
            };
            let reason = format!(
                "{} picked {} on {}, but {held} {} on {}",
                name_of(&run, &id),
                plan.folder,
                plan.machine,
                home.folder,
                home.machine
            );
            wait(run, WaitKind::Stopped, &id, reason, "")
        }
        Seen::Planned(Ok(plan)) => {
            run.place.machine = plan.machine;
            run.place.folder = plan.folder;
            run.place.branch = plan.branch;
            run.tries = 0;
            run.state_of(&id).report = plan.reason;
            follow(run, Outcome::Pass, now)
        }
        Seen::Planned(Err(e)) if e.starts_with("Linear") => {
            run.tries += 1;
            let at = (run.tries as usize - 1).min(RETRY_MINUTES.len() - 1);
            run.next_try = Some((*now + Duration::minutes(RETRY_MINUTES[at])).to_rfc3339());
            (run, vec![])
        }
        Seen::Planned(Err(e)) => again(run, Ended::WithoutResult, &e, now),
        Seen::Started {
            step,
            result: Ok((session, machine, path)),
        } => {
            let st = run.state_of(&step);
            st.session = session;
            st.machine = machine;
            st.path = path;
            // The try that got the task typed is the step's first, whatever it took to get there.
            if !std::mem::replace(&mut st.typed, true) {
                run.retried = false;
            }
            (run, vec![])
        }
        Seen::Started { result: Err(e), .. } => again(run, Ended::NotStarted, &e, now),
        Seen::Busy {
            step,
            at: (session, machine, path),
        } => {
            let st = run.state_of(&step);
            st.session = session;
            st.machine = machine;
            st.path = path;
            run.retried = false;
            (run, vec![])
        }
        Seen::NoResult { screen, .. } => {
            if !run.state_of(&id).typed {
                run.retried = false;
            }
            again(run, Ended::WithoutResult, &screen, now)
        }
        Seen::Sent(Err(e)) => again(run, Ended::WithoutResult, &e, now),
        Seen::PersonStopped(name) if run.steps.get(&id).is_some_and(|s| s.session == name) => wait(
            run,
            WaitKind::Stopped,
            &id,
            "You stopped the session".into(),
            "",
        ),
        Seen::Waiting { step, screen } => wait(
            run,
            WaitKind::Asking,
            &step,
            "The agent is asking something".into(),
            &screen,
        ),
        Seen::Ended { step, result } => {
            let st = run.state_of(&step);
            st.report = result.report;
            st.details = result.details;
            st.sections = result.sections;
            st.judged = st.pin.clone();
            st.again = false;
            st.resumed.clear();
            run.step = step;
            match result.pause {
                Some(waits) => pause(run, *waits, now),
                None => follow(run, result.outcome, now),
            }
        }
        // A fix pushed again goes to the pull or merge request the first push opened.
        Seen::Pushed(Ok(())) if run.pull.is_some() => follow(run, Outcome::Pass, now),
        Seen::Pushed(Ok(())) => (run, vec![Effect::OpenPull { step: id }]),
        Seen::Pushed(Err(e)) => wait(run, WaitKind::Push, &id, e, ""),
        Seen::Opened(opened) => {
            match opened {
                Ok(pull) => run.pull = Some(pull),
                Err(e) => run.notes.push(format!("The draft was not opened: {e}")),
            }
            follow(run, Outcome::Pass, now)
        }
        Seen::ChecksRead {
            step,
            read,
            every_seconds,
        } if step == id => checks_read(run, read, every_seconds, now),
        Seen::Linear(Ok(())) => follow(run, Outcome::Pass, now),
        Seen::Linear(Err(e)) => {
            run.notes.push(format!("Linear: {e}"));
            follow(run, Outcome::Fail, now)
        }
        Seen::Called(result) | Seen::ToolDone(result) | Seen::CommandDone(result) => {
            if ran_command {
                if let Some(StepKind::Command { command, .. }) = current(&run).map(|s| s.kind) {
                    run.state_of(&id).ran = Some(CommandRan {
                        command,
                        passed: result.is_ok(),
                    });
                }
            }
            let (outcome, report) = match result {
                Ok(report) => (Outcome::Pass, report),
                Err(e) => (Outcome::Fail, e),
            };
            run.state_of(&id).report = report;
            follow(run, outcome, now)
        }
        Seen::Reported(written) => {
            match written {
                Ok(text) => run.report = text,
                Err(e) => run.notes.push(format!("No report was written: {e}")),
            }
            follow(run, Outcome::Pass, now)
        }
        _ => (run, vec![]),
    }
}

// What the start gate knows of each machine's memory. The last time over the limit is kept
// between rounds, for the two minutes a machine must then stay under.
#[derive(Debug, Default)]
pub struct MemoryWatch {
    readings: HashMap<String, u64>,
    over_at: HashMap<String, DateTime<Local>>,
}

impl MemoryWatch {
    pub fn read(
        &mut self,
        readings: impl IntoIterator<Item = (String, u64)>,
        runs: &[Run],
        limit: u32,
        now: DateTime<Local>,
    ) {
        self.readings = readings.into_iter().collect();
        if limit == 0 {
            return;
        }
        for (machine, used) in &self.readings {
            if *used >= u64::from(limit) {
                self.over_at.insert(machine.clone(), now);
            }
        }
        // A restart forgets when a machine was last over, so a run held for memory starts the
        // two minutes again rather than slipping through.
        for run in runs.iter().filter(|r| r.state == RunState::Queued) {
            if let Some(h) = &run.held {
                if matches!(h.kind, HoldKind::Memory | HoldKind::Settling) {
                    self.over_at.entry(h.machine.clone()).or_insert(now);
                }
            }
        }
    }

    // A machine with no reading is not held for memory: it answers, and waiting for a figure
    // that may never come would stop its work for good. The two minutes after a reading over the
    // limit still run out first.
    pub fn hold(
        &self,
        machine: &str,
        limit: u32,
        now: &DateTime<Local>,
    ) -> Option<(HoldKind, String)> {
        if limit == 0 {
            return None;
        }
        if let Some(used) = self
            .readings
            .get(machine)
            .filter(|u| **u >= u64::from(limit))
        {
            let reason = format!(
                "{machine} is short of memory: {used}% is in use and the limit is {limit}%. This step starts once {machine} has stayed under the limit for two minutes."
            );
            return Some((HoldKind::Memory, reason));
        }
        let settling = self
            .over_at
            .get(machine)
            .is_some_and(|at| (*now - *at).num_seconds() < SETTLE_SECONDS);
        settling.then(|| {
            let reason = format!(
                "{machine} is back under its {limit}% memory limit. This step starts once it has stayed there for two minutes."
            );
            (HoldKind::Settling, reason)
        })
    }
}

fn last_starts(runs: &[Run]) -> HashMap<&str, DateTime<Local>> {
    let mut last: HashMap<&str, DateTime<Local>> = HashMap::new();
    for st in runs.iter().flat_map(|r| r.steps.values()) {
        let Ok(at) = DateTime::parse_from_rfc3339(&st.started) else {
            continue;
        };
        let at = at.with_timezone(&Local);
        if !st.machine.is_empty() && last.get(st.machine.as_str()).is_none_or(|l| *l < at) {
            last.insert(st.machine.as_str(), at);
        }
    }
    last
}

#[derive(Debug, Default, PartialEq)]
pub struct Admission {
    pub start: Vec<String>,
    pub held: HashMap<String, Held>,
    // The agent each of these runs starts on instead of the default one, and why.
    pub runs_on: HashMap<String, (String, String)>,
}

const IN_LINE: &str = " in line ";

fn nth(n: u32) -> String {
    let ending = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{ending}")
}

// The id comes last so that two looks at the same runs never differ.
fn turn(run: &Run) -> impl Ord {
    let time = |at: &str| DateTime::parse_from_rfc3339(at).ok();
    let front = run.front.as_deref().and_then(time);
    let since = time(&run.step_since);
    let ticket = run.subject.ticket.as_ref();
    let (urgency, age) = match run.under_way() {
        true => (0, since),
        false => match ticket.map_or(0, |t| t.priority) {
            0 => (u8::MAX, time(&run.started)),
            priority => (priority, time(&run.started)),
        },
    };
    (Reverse(front), urgency, age, since, run.id.clone())
}

// Which queued runs may start their agent step now, in the order of the line, and why each of the
// others does not.
pub fn admit(
    runs: &[Run],
    cfg: &Cfg,
    up: &dyn Fn(&str) -> bool,
    memory: &MemoryWatch,
    plans: &Plans,
    now: &DateTime<Local>,
) -> Admission {
    let mut busy: HashMap<&str, u32> = HashMap::new();
    for r in runs.iter().filter(|r| r.state == RunState::Running) {
        if let Some(m) = &r.slot {
            *busy.entry(m.as_str()).or_default() += 1;
        }
    }
    let mut queued: Vec<&Run> = runs
        .iter()
        .filter(|r| r.state == RunState::Queued)
        .collect();
    queued.sort_by_cached_key(|r| turn(r));
    let mut last = last_starts(runs);
    let mut line: HashMap<&str, u32> = HashMap::new();
    let mut out = Admission::default();
    for r in queued {
        let Some(m) = r.slot.as_deref() else {
            continue;
        };
        let full = plans.holding(r, cfg.usage_limit);
        let instead = match full {
            Some(_) if cfg.overflow => plans.instead(r, cfg.usage_limit),
            _ => None,
        };
        if let (true, Some((plan, window)), None) = (up(m), full, instead) {
            let reason = window.waits(&plan.plan, now);
            let held = Held::new(HoldKind::PlanLimit, m, reason);
            out.held.insert(r.id.clone(), held);
            continue;
        }
        let place = line.entry(m).or_default();
        let used = busy.entry(m).or_default();
        let hold = match up(m) {
            false => Some((HoldKind::Offline, format!("{m} is offline"))),
            true => memory.hold(m, cfg.memory_limit, now),
        }
        .or_else(|| {
            let free = cfg.per_machine.saturating_sub(*used);
            (free == 0).then(|| (HoldKind::InLine, in_line(*place + 1, m, cfg.per_machine)))
        })
        .or_else(|| {
            let spaced = cfg.memory_limit > 0
                && last
                    .get(m)
                    .is_some_and(|at| (*now - *at).num_seconds() < SPACING_SECONDS);
            spaced.then(|| {
                let reason = format!(
                    "{m} started a step less than a minute ago. Yardbell starts at most one step a minute on each machine."
                );
                (HoldKind::Spacing, reason)
            })
        });
        if let Some((kind, reason)) = hold {
            *place += 1;
            let held = Held {
                place: *place,
                ..Held::new(kind, m, reason)
            };
            out.held.insert(r.id.clone(), held);
            continue;
        }
        *used += 1;
        last.insert(m, *now);
        if let (Some((plan, window)), Some(other)) = (full, instead) {
            let why = format!(
                "Runs on {} because the {} plan is {}% used",
                other.label, plan.plan, window.used
            );
            out.runs_on.insert(r.id.clone(), (other.agent.clone(), why));
        }
        out.start.push(r.id.clone());
    }
    out
}

fn in_line(place: u32, machine: &str, places: u32) -> String {
    let full = match places {
        1 => "its only place is in use".to_string(),
        n => format!("{n} of {n} places are in use"),
    };
    format!("{}{IN_LINE}on {machine}: {full}", nth(place))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pipeline::plans::tests::plans;
    use crate::pipeline::record::{
        Fate, Pause, Plan, PullRef, RunState, StepResult, Subject, TicketRef, WaitKind,
    };
    use chrono::TimeZone;

    pub(crate) fn cfg() -> Cfg {
        Cfg::default()
    }

    fn admit(
        runs: &[Run],
        cfg: &Cfg,
        up: &dyn Fn(&str) -> bool,
        memory: &MemoryWatch,
        now: &DateTime<Local>,
    ) -> Admission {
        super::admit(runs, cfg, up, memory, &Plans::default(), now)
    }

    pub(crate) fn at(minute: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 10, 29, 9, minute, 0).unwrap()
    }

    pub(crate) fn run_of(template: &str) -> Run {
        let def = crate::pipeline::templates::all()
            .into_iter()
            .find(|d| d.name == template)
            .unwrap();
        Run {
            id: "r1".into(),
            pipeline: def.id.clone(),
            pipeline_name: def.name.clone(),
            definition: Some(def),
            subject: Subject {
                ticket: Some(TicketRef {
                    source: String::new(),
                    item_id: "u-1".into(),
                    id: "COM-1".into(),
                    title: "Fix the login".into(),
                    url: "https://linear.app/acme/issue/COM-1".into(),
                    ..Default::default()
                }),
                pr: None,
            },
            started: at(0).to_rfc3339(),
            step_since: at(0).to_rfc3339(),
            ..Run::default()
        }
    }

    fn plan() -> Plan {
        Plan {
            machine: "hp".into(),
            folder: "acme/app".into(),
            branch: "com-1-fix-the-login".into(),
            reason: "hp has acme/app".into(),
            questions: vec![],
        }
    }

    fn ended(step: &str, outcome: Outcome) -> Seen {
        Seen::Ended {
            step: step.into(),
            result: StepResult::new(outcome, format!("{step} {}", outcome.word())),
        }
    }

    fn agent(step: &str) -> Vec<Effect> {
        vec![Effect::Agent { step: step.into() }]
    }

    // Feeds each seen in turn and checks the effects and where the run is after each.
    fn walk(mut run: Run, steps: Vec<(Seen, Vec<Effect>, &str, RunState)>) -> Run {
        for (seen, effects, at_step, state) in steps {
            let label = format!("{seen:?}");
            let (next, did) = step(run, seen, &cfg(), at(5));
            assert_eq!(did, effects, "effects after {label}");
            assert_eq!(
                (next.step.as_str(), next.state),
                (at_step, state),
                "after {label}"
            );
            run = next;
        }
        run
    }

    #[test]
    fn the_implement_template_walks_to_done() {
        let (run, did) = start(run_of("Implement my tickets"), at(0));
        assert_eq!(
            did,
            vec![Effect::Plan {
                step: "plan".into()
            }]
        );
        use RunState::*;
        let run = walk(
            run,
            vec![
                (Seen::Planned(Ok(plan())), vec![], "implement", Queued),
                (Seen::Admitted, agent("implement"), "implement", Running),
                (
                    Seen::Started {
                        step: "implement".into(),
                        result: Ok(("hp-1".into(), "hp".into(), "/r/w".into())),
                    },
                    vec![],
                    "implement",
                    Running,
                ),
                (ended("implement", Outcome::Pass), vec![], "review", Queued),
                (Seen::Admitted, agent("review"), "review", Running),
                (ended("review", Outcome::Fail), vec![], "fix", Queued),
                (Seen::Admitted, agent("fix"), "fix", Running),
                (ended("fix", Outcome::Pass), vec![], "review", Queued),
                (Seen::Admitted, agent("review"), "review", Running),
                (ended("review", Outcome::Pass), vec![], "qa", Queued),
                (Seen::Admitted, agent("qa"), "qa", Running),
                (
                    ended("qa", Outcome::Pass),
                    vec![Effect::Push {
                        step: "push".into(),
                    }],
                    "push",
                    Running,
                ),
                (
                    Seen::Pushed(Ok(())),
                    vec![Effect::OpenPull {
                        step: "push".into(),
                    }],
                    "push",
                    Running,
                ),
                (
                    Seen::Opened(Ok(PullRef {
                        url: "u".into(),
                        number: 12,
                    })),
                    vec![Effect::Linear {
                        step: "linear-move".into(),
                    }],
                    "linear-move",
                    Running,
                ),
                (
                    Seen::Linear(Ok(())),
                    vec![Effect::Report {
                        step: "report".into(),
                    }],
                    "report",
                    Running,
                ),
                (
                    Seen::Reported(Ok("All good.".into())),
                    vec![Effect::StopSessions],
                    "",
                    Done,
                ),
            ],
        );
        assert_eq!(run.place.machine, "hp");
        assert_eq!(run.steps["implement"].session, "hp-1");
        assert_eq!(run.steps["review"].runs, 2);
        assert_eq!(run.steps["qa"].machine, "devbox");
        assert_eq!(run.pull.as_ref().unwrap().number, 12);
        assert_eq!(run.report, "All good.");
    }

    #[test]
    fn the_review_template_reports_a_fail() {
        let (run, _) = start(run_of("Review my merge requests"), at(0));
        use RunState::*;
        let run = walk(
            run,
            vec![
                (Seen::Planned(Ok(plan())), vec![], "understand", Queued),
                (Seen::Admitted, agent("understand"), "understand", Running),
                (
                    ended("understand", Outcome::Pass),
                    vec![],
                    "root-cause",
                    Queued,
                ),
                (Seen::Admitted, agent("root-cause"), "root-cause", Running),
                (
                    ended("root-cause", Outcome::Fail),
                    vec![Effect::Report {
                        step: "report".into(),
                    }],
                    "report",
                    Running,
                ),
            ],
        );
        assert_eq!(run.steps["root-cause"].outcome, Some(Outcome::Fail));
        assert_eq!(run.steps["root-cause"].report, "root-cause failed");
    }

    pub(crate) fn at_step(template: &str, id: &str) -> Run {
        let mut run = run_of(template);
        run.place.machine = "hp".into();
        run.step = id.into();
        run.state = RunState::Running;
        run.slot = Some("hp".into());
        run.state_of(id).runs = 1;
        run.state_of(id).machine = "hp".into();
        run.state_of(id).typed = true;
        run
    }

    fn no_result(id: &str) -> Seen {
        Seen::NoResult {
            step: id.into(),
            screen: String::new(),
        }
    }

    fn got_its_task(id: &str) -> Seen {
        Seen::Started {
            step: id.into(),
            result: Ok(("hp-main".into(), "hp".into(), "/r/main".into())),
        }
    }

    fn busy(id: &str) -> Seen {
        Seen::Busy {
            step: id.into(),
            at: ("hp-main".into(), "hp".into(), "/r/main".into()),
        }
    }

    fn feed(run: Run, seen: Seen) -> Run {
        step(run, seen, &cfg(), at(5)).0
    }

    #[test]
    fn a_session_that_stays_busy_never_uses_up_the_steps_tries() {
        let mut run = at_step("Implement my tickets", "fix");
        run.state_of("fix").typed = false;
        for _ in 0..4 {
            run = feed(run, busy("fix"));
            let st = &run.steps["fix"];
            assert_eq!(
                (st.session.as_str(), st.path.as_str()),
                ("hp-main", "/r/main")
            );
            run = feed(run, no_result("fix"));
            assert_eq!(run.state, RunState::Queued, "its task is still to be typed");
            run = feed(run, Seen::Admitted);
        }
        assert_eq!(run.steps["fix"].runs, 1, "one run of the step");
    }

    #[test]
    fn a_step_that_got_its_task_late_is_still_asked_for_its_result() {
        let mut run = at_step("Implement my tickets", "fix");
        run.state_of("fix").typed = false;
        for seen in [
            busy("fix"),
            no_result("fix"),
            Seen::Admitted,
            got_its_task("fix"),
        ] {
            run = feed(run, seen);
        }
        assert!(run.steps["fix"].typed);
        run = feed(run, no_result("fix"));
        assert_eq!((run.state, run.retried), (RunState::Queued, true));
        run = feed(feed(run, Seen::Admitted), no_result("fix"));
        assert_eq!(waiting(&run).0, WaitKind::NoResult);
    }

    #[test]
    fn a_session_that_works_again_before_it_is_asked_keeps_its_second_try() {
        let mut run = at_step("Implement my tickets", "fix");
        for seen in [
            no_result("fix"),
            Seen::Admitted,
            busy("fix"),
            no_result("fix"),
        ] {
            run = feed(run, seen);
        }
        assert_eq!(run.state, RunState::Queued);
        assert!(run.steps["fix"].typed, "it has its task already");
    }

    #[test]
    fn a_step_whose_session_cannot_start_says_so_and_why() {
        let mut run = at_step("Implement my tickets", "fix");
        run.state_of("fix").typed = false;
        let refused = || Seen::Started {
            step: "fix".into(),
            result: Err("command too long".into()),
        };
        run = feed(run, refused());
        assert_eq!(run.state, RunState::Queued, "it tries once more first");
        run = feed(feed(run, Seen::Admitted), refused());
        let (kind, step, reason) = waiting(&run);
        assert_eq!((kind, step.as_str()), (WaitKind::Stopped, "fix"));
        assert!(reason.ends_with(" could not start"), "{reason}");
        assert_eq!(run.waiting.unwrap().screen, "command too long");
    }

    #[test]
    fn a_new_run_of_a_step_needs_its_task_typed() {
        let mut run = at_step("Implement my tickets", "fix");
        run.state = RunState::Queued;
        assert!(!feed(run.clone(), Seen::Admitted).steps["fix"].typed);
        run.retried = true;
        assert!(feed(run, Seen::Admitted).steps["fix"].typed, "the same run");
    }

    fn waiting(run: &Run) -> (WaitKind, String, String) {
        assert_eq!(run.state, RunState::Waiting);
        let w = run.waiting.as_ref().unwrap();
        (w.kind, w.step.clone(), w.reason.clone())
    }

    #[test]
    fn accepting_a_changed_tool_saves_the_new_hash_and_runs_it_again() {
        let mut run = run_of("Implement my tickets");
        run.definition.as_mut().unwrap().steps.push(
            serde_json::from_value(serde_json::json!({
                "id": "tool", "name": "T", "kind": "tool", "server": "s", "tool": "x", "schema_hash": "h1",
                "next": { "pass": "qa", "fail": "report", "needs_you": "wait" },
            }))
            .unwrap(),
        );
        run.step = "tool".into();
        let seen = Seen::ToolChanged {
            hash: "h2".into(),
            reason: "x changed".into(),
            shown: "now".into(),
        };
        let (run, effects) = step(run, seen, &cfg(), at(5));
        let (kind, at_step, reason) = waiting(&run);
        assert_eq!(kind, WaitKind::ToolChanged);
        assert_eq!(at_step, "tool");
        assert!(reason.contains("x changed"));
        assert_eq!(effects.len(), 1, "one notification");
        let (run, effects) = step(run, Seen::AcceptTool, &cfg(), at(6));
        assert_eq!(
            effects,
            vec![Effect::Tool {
                step: "tool".into()
            }]
        );
        let saved = run.def().step("tool").unwrap().kind.clone();
        assert!(matches!(saved, StepKind::Tool { schema_hash, .. } if schema_hash == "h2"));
    }

    fn with_call(run: &mut Run) {
        let def = run.definition.as_mut().unwrap();
        def.steps.push(
            serde_json::from_value(serde_json::json!({
                "id": "update", "name": "Update Trello", "kind": "call",
                "connector": "trello", "call": "move", "params": { "value": "L2" },
                "next": { "pass": "qa", "fail": "report", "needs_you": "wait" },
            }))
            .unwrap(),
        );
        run.step = "update".into();
        run.state = RunState::Running;
    }

    #[test]
    fn a_call_step_passes_with_its_report() {
        let mut run = run_of("Implement my tickets");
        with_call(&mut run);
        let (run, _) = step(run, Seen::Called(Ok("moved".into())), &cfg(), at(5));
        assert_eq!(run.steps["update"].report, "moved");
        assert_eq!(run.steps["update"].outcome, Some(Outcome::Pass));
        assert_eq!(run.step, "qa");
    }

    #[test]
    fn a_failed_call_goes_down_the_fail_line() {
        let mut run = run_of("Implement my tickets");
        with_call(&mut run);
        let (run, _) = step(run, Seen::Called(Err("answered 401".into())), &cfg(), at(5));
        assert_eq!(run.steps["update"].report, "answered 401");
        assert_eq!(run.steps["update"].outcome, Some(Outcome::Fail));
        assert_eq!(run.step, "report");
    }

    #[test]
    fn entering_a_call_step_calls() {
        let mut run = run_of("Implement my tickets");
        with_call(&mut run);
        run.state_of("implement").outcome = None;
        let (_, did) = enter(run, "update", &at(5), false);
        assert_eq!(
            did,
            vec![Effect::Call {
                step: "update".into()
            }]
        );
    }

    fn with_command(run: &mut Run) {
        let def = run.definition.as_mut().unwrap();
        def.steps.push(
            serde_json::from_value(serde_json::json!({
                "id": "test", "name": "Test", "kind": "command", "command": "make test",
                "approved": "make test",
                "next": { "pass": "report", "fail": "fix", "needs_you": "wait" },
            }))
            .unwrap(),
        );
        def.steps
            .iter_mut()
            .find(|s| s.id == "fix")
            .unwrap()
            .next
            .pass = "test".into();
    }

    #[test]
    fn entering_a_command_step_runs_it_and_counts_the_run() {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        let (run, did) = enter(run, "test", &at(5), false);
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }]
        );
        assert_eq!(run.state, RunState::Running);
        assert_eq!(run.steps["test"].runs, 1);
        assert_eq!(run.slot, None, "a command starts no agent");
    }

    #[test]
    fn a_command_loops_through_fix_until_it_passes() {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        let (run, _) = enter(run, "test", &at(5), false);
        let seen = Seen::CommandDone(Err("Failed with exit code 1: make test".into()));
        let (run, did) = step(run, seen, &cfg(), at(6));
        assert_eq!((run.step.as_str(), run.state), ("fix", RunState::Queued));
        assert_eq!(did, vec![]);
        assert_eq!(run.steps["test"].outcome, Some(Outcome::Fail));
        assert!(run.steps["test"].report.contains("exit code 1"));
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(7));
        let (run, did) = step(run, ended("fix", Outcome::Pass), &cfg(), at(8));
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }]
        );
        assert_eq!(run.steps["test"].runs, 2);
        let seen = Seen::CommandDone(Ok("Passed: make test".into()));
        let (run, did) = step(run, seen, &cfg(), at(9));
        assert_eq!(run.steps["test"].outcome, Some(Outcome::Pass));
        assert_eq!(
            did,
            vec![Effect::Report {
                step: "report".into()
            }]
        );
    }

    #[test]
    fn a_failing_command_stops_at_its_run_limit() {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        let (mut run, _) = enter(run, "test", &at(5), false);
        run.state_of("test").runs = 2;
        run.state_of("fix").runs = 1;
        let (run, _) = step(run, Seen::CommandDone(Err("failed".into())), &cfg(), at(6));
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(7));
        let (run, _) = step(run, ended("fix", Outcome::Pass), &cfg(), at(8));
        assert_eq!(
            waiting(&run),
            (WaitKind::RunLimit, "test".into(), "Test ran 2 times".into())
        );
    }

    #[test]
    fn a_command_that_could_not_run_tries_once_more_then_waits() {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        let (run, _) = enter(run, "test", &at(5), false);
        let lost = || Seen::Started {
            step: "test".into(),
            result: Err("hp did not answer in time".into()),
        };
        let (run, did) = step(run, lost(), &cfg(), at(6));
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }]
        );
        assert_eq!(run.steps["test"].runs, 1, "a lost try is not a run");
        let (run, _) = step(run, lost(), &cfg(), at(7));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::Stopped,
                "test".into(),
                "Test could not run".into()
            )
        );
        assert_eq!(run.steps["test"].outcome, None, "it did not fail");
        assert!(run.waiting.unwrap().screen.contains("did not answer"));
    }

    #[test]
    fn accepting_a_command_approves_what_the_run_holds_and_shows_it_whole() {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        let long = (1..=30)
            .map(|n| format!("step{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        if let StepKind::Command { command, approved } = &mut run
            .definition
            .as_mut()
            .unwrap()
            .steps
            .last_mut()
            .unwrap()
            .kind
        {
            command.clone_from(&long);
            approved.clear();
        }
        let (run, _) = enter(run, "test", &at(5), false);
        let seen = Seen::ToolChanged {
            hash: String::new(),
            reason: "not approved".into(),
            shown: long.clone(),
        };
        let (run, _) = step(run, seen, &cfg(), at(6));
        assert_eq!(waiting(&run).0, WaitKind::ToolChanged);
        assert_eq!(run.waiting.as_ref().unwrap().screen, long);
        let (run, did) = step(run, Seen::AcceptTool, &cfg(), at(7));
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }]
        );
        assert_eq!(
            run.steps["test"].runs, 1,
            "waiting to be accepted is not a run"
        );
        assert!(
            matches!(&run.def().step("test").unwrap().kind, StepKind::Command { command, approved } if *approved == *command && *command == long)
        );
    }

    fn test_entered() -> Run {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        enter(run, "test", &at(5), false).0
    }

    fn failed_test() -> Run {
        let mut run = test_entered();
        let def = run.definition.as_mut().unwrap();
        def.steps.last_mut().unwrap().next.fail = "wait".into();
        let seen = Seen::CommandDone(Err("Failed with exit code 1: make test".into()));
        step(run, seen, &cfg(), at(6)).0
    }

    fn lost() -> Seen {
        Seen::Started {
            step: "test".into(),
            result: Err("hp did not answer in time".into()),
        }
    }

    // Nobody passes it, the engine leaves it waiting, and the other ways on still work.
    fn cannot_pass(run: Run, way: &str) {
        assert_eq!(run.state, RunState::Waiting);
        for who in [Who::Person, Who::Agent] {
            let said = continue_refused(&run, Outcome::Pass, who).expect("refused");
            assert!(said.contains("has not run in this attempt"), "{said}");
            assert!(said.contains(way), "{said}");
            assert_eq!(continue_refused(&run, Outcome::Fail, who), None);
        }
        let (still, did) = step(run.clone(), Seen::Continue(Outcome::Pass), &cfg(), at(9));
        assert_eq!(did, vec![]);
        assert_eq!(still, run, "a refused pass changes nothing");
        let (on_fail, _) = step(run.clone(), Seen::Continue(Outcome::Fail), &cfg(), at(9));
        assert_eq!(on_fail.steps["test"].outcome, Some(Outcome::Fail));
        let (dropped, _) = step(run, Seen::Drop, &cfg(), at(9));
        assert_eq!(dropped.state, RunState::Dropped);
    }

    #[test]
    fn a_command_waiting_to_be_accepted_cannot_pass() {
        let seen = Seen::ToolChanged {
            hash: String::new(),
            reason: "not approved".into(),
            shown: "make test".into(),
        };
        let (run, _) = step(test_entered(), seen, &cfg(), at(6));
        cannot_pass(run, "Accept and run");
    }

    #[test]
    fn a_command_a_rule_refused_cannot_pass() {
        let seen = Seen::Refused("Your rule".into());
        let (run, _) = step(test_entered(), seen, &cfg(), at(6));
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn a_command_that_could_not_run_cannot_pass() {
        let (run, _) = step(test_entered(), lost(), &cfg(), at(6));
        let (run, _) = step(run, lost(), &cfg(), at(7));
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn a_command_stopped_by_its_run_limit_has_not_run_again() {
        let mut run = test_entered();
        run.state_of("test").runs = 2;
        let seen = Seen::CommandDone(Err("failed".into()));
        let (run, _) = step(run, seen, &cfg(), at(6));
        assert!(run.steps["test"].ran.is_some());
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(7));
        let (run, _) = step(run, ended("fix", Outcome::Pass), &cfg(), at(8));
        assert_eq!(waiting(&run).0, WaitKind::RunLimit);
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn retrying_a_failed_command_starts_a_new_attempt() {
        let (run, did) = step(failed_test(), Seen::Retry, &cfg(), at(7));
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }]
        );
        assert_eq!(
            run.steps["test"].ran, None,
            "the old result no longer counts"
        );
        let (run, _) = step(run, lost(), &cfg(), at(8));
        let (run, _) = step(run, lost(), &cfg(), at(9));
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn accepting_a_command_does_not_count_as_running_it() {
        let seen = Seen::ToolChanged {
            hash: String::new(),
            reason: "not approved".into(),
            shown: "make test".into(),
        };
        let (run, _) = step(test_entered(), seen, &cfg(), at(6));
        let (run, _) = step(run, Seen::AcceptTool, &cfg(), at(7));
        assert_eq!(run.state, RunState::Running);
        assert_eq!(run.steps["test"].ran, None);
        let (run, _) = step(run, lost(), &cfg(), at(8));
        let (run, _) = step(run, lost(), &cfg(), at(9));
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn a_result_for_other_text_does_not_count() {
        let mut run = failed_test();
        run.state_of("test").ran = Some(CommandRan {
            command: "true".into(),
            passed: true,
        });
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn only_a_person_can_pass_a_command_that_failed_and_the_run_records_it() {
        let run = failed_test();
        assert_eq!(continue_refused(&run, Outcome::Pass, Who::Person), None);
        let said = continue_refused(&run, Outcome::Pass, Who::Agent).expect("refused");
        assert!(said.contains("only a person"), "{said}");
        assert_eq!(continue_refused(&run, Outcome::Fail, Who::Agent), None);
        let (run, did) = step(run, Seen::Continue(Outcome::Pass), &cfg(), at(7));
        assert_eq!(
            did,
            vec![Effect::Report {
                step: "report".into()
            }]
        );
        let st = &run.steps["test"];
        assert_eq!(st.outcome, Some(Outcome::Pass));
        assert!(st.overridden);
        assert_eq!(
            run.notes,
            ["Test's command failed, and a person continued on pass anyway"]
        );
    }

    #[test]
    fn an_override_is_cleared_by_a_new_attempt_but_stays_in_the_notes() {
        let (run, _) = step(failed_test(), Seen::Continue(Outcome::Pass), &cfg(), at(7));
        let (run, _) = enter(run, "test", &at(8), false);
        assert!(!run.steps["test"].overridden);
        assert_eq!(run.notes.len(), 1);
    }

    #[test]
    fn continuing_on_fail_after_a_failure_is_not_an_override() {
        let (run, _) = step(failed_test(), Seen::Continue(Outcome::Fail), &cfg(), at(7));
        assert!(!run.steps["test"].overridden);
        assert!(run.notes.is_empty());
    }

    #[test]
    fn anyone_can_continue_on_pass_once_the_command_passed() {
        let mut run = test_entered();
        let def = run.definition.as_mut().unwrap();
        def.steps.last_mut().unwrap().next.pass = "wait".into();
        let seen = Seen::CommandDone(Ok("Passed: make test".into()));
        let (run, _) = step(run, seen, &cfg(), at(6));
        assert_eq!(run.state, RunState::Waiting);
        assert_eq!(continue_refused(&run, Outcome::Pass, Who::Agent), None);
        assert_eq!(continue_refused(&run, Outcome::Pass, Who::Person), None);
        let (run, _) = step(run, Seen::Continue(Outcome::Pass), &cfg(), at(7));
        assert!(!run.steps["test"].overridden);
        assert!(run.notes.is_empty());
    }

    #[test]
    fn the_needs_you_line_is_no_way_around_the_command() {
        let mut run = failed_test();
        let def = run.definition.as_mut().unwrap();
        def.steps.last_mut().unwrap().next.needs_you = "report".into();
        for who in [Who::Person, Who::Agent] {
            assert!(continue_refused(&run, Outcome::NeedsYou, who).is_some());
        }
        let (still, did) = step(
            run.clone(),
            Seen::Continue(Outcome::NeedsYou),
            &cfg(),
            at(7),
        );
        assert_eq!((still, did), (run, vec![]));
    }

    #[test]
    fn other_steps_continue_as_they_did() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(run, ended("implement", Outcome::Fail), &cfg(), at(5));
        assert_eq!(continue_refused(&run, Outcome::Pass, Who::Agent), None);
    }

    #[test]
    fn a_command_goes_through_past_a_token_limit_and_still_has_to_run() {
        let mut run = run_of("Implement my tickets");
        with_command(&mut run);
        run.tokens.limit = Some(1000);
        run.tokens.raised = true;
        run.tokens.sources.insert(
            "hp:a.jsonl".into(),
            tokens::Tokens {
                input: 1500,
                ..tokens::Tokens::default()
            },
        );
        let (run, did) = enter(run, "test", &at(5), false);
        assert_eq!(run.state, RunState::Running, "{:?}", run.waiting);
        assert_eq!(
            did[0],
            Effect::Command {
                step: "test".into()
            }
        );
        let (run, did) = step(run, lost(), &cfg(), at(6));
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }],
            "its second try is not held by the limit"
        );
        let (run, _) = step(run, lost(), &cfg(), at(7));
        assert_eq!(waiting(&run).0, WaitKind::Stopped);
        cannot_pass(run, "Retry step");
    }

    #[test]
    fn a_commands_second_try_runs_at_once_instead_of_queueing_for_an_agent() {
        let (run, did) = step(test_entered(), lost(), &cfg(), at(6));
        assert_eq!(
            did,
            vec![Effect::Command {
                step: "test".into()
            }]
        );
        assert_eq!((run.state, run.slot.as_deref()), (RunState::Running, None));
    }

    #[test]
    fn a_running_command_is_not_counted_in_a_machines_slots_or_spacing() {
        let cfg = Cfg {
            memory_limit: 90,
            per_machine: 1,
            ..Cfg::default()
        };
        let mut command = test_entered();
        command.id = "r-command".into();
        assert_eq!(command.steps["test"].machine, "");
        let queued = Run {
            id: "r-agent".into(),
            state: RunState::Queued,
            step_since: at(5).to_rfc3339(),
            slot: Some("hp".into()),
            ..Run::default()
        };
        let out = admit(
            &[command, queued],
            &cfg,
            &|_| true,
            &MemoryWatch::default(),
            &at(5),
        );
        assert_eq!(out.start, vec!["r-agent"]);
        assert!(out.held.is_empty(), "{:?}", out.held);
    }

    #[test]
    fn a_loop_stops_at_its_run_limit() {
        let mut run = at_step("Implement my tickets", "review");
        run.state_of("fix").runs = 2;
        let (run, did) = step(run, ended("review", Outcome::Fail), &cfg(), at(5));
        assert_eq!(
            waiting(&run),
            (WaitKind::RunLimit, "fix".into(), "Fix ran 2 times".into())
        );
        assert!(matches!(&did[..], [Effect::Notify { text }] if text.contains("COM-1")));
    }

    #[test]
    fn needs_you_waits_with_the_report() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(
            run,
            Seen::Ended {
                step: "implement".into(),
                result: StepResult::new(Outcome::NeedsYou, "Which page?"),
            },
            &cfg(),
            at(5),
        );
        let (kind, step_id, _) = waiting(&run);
        assert_eq!((kind, step_id.as_str()), (WaitKind::NeedsYou, "implement"));
        assert_eq!(run.waiting.clone().unwrap().screen, "Which page?");
        assert_eq!(run.slot, None, "a waiting run gives its machine slot back");
    }

    fn paused(pause: Pause) -> Seen {
        Seen::Ended {
            step: "implement".into(),
            result: StepResult {
                pause: Some(Box::new(pause)),
                ..StepResult::new(Outcome::NeedsYou, "The API is missing.")
            },
        }
    }

    fn waits_for(refs: &[&str]) -> Pause {
        Pause {
            refs: refs.iter().map(|r| r.to_string()).collect(),
            ..Pause::default()
        }
    }

    fn until(at: DateTime<Local>) -> Pause {
        Pause {
            until: at.to_rfc3339(),
            then: "read the error rate".into(),
            ..Pause::default()
        }
    }

    fn look() -> Vec<Effect> {
        vec![Effect::Look {
            step: "implement".into(),
        }]
    }

    fn found(list: &[(&str, Fate)]) -> Seen {
        Seen::Looked {
            step: "implement".into(),
            found: list
                .iter()
                .map(|(what, fate)| (what.to_string(), fate.clone()))
                .collect(),
        }
    }

    // Implementing COM-1, with an open session and one run used.
    fn implementing() -> Run {
        let mut run = at_step("Implement my tickets", "implement");
        let st = run.state_of("implement");
        st.runs = 1;
        st.session = "hp-1".into();
        run.slot = Some("hp".into());
        run.history.push(Entry {
            step: "implement".into(),
            ..Entry::default()
        });
        run
    }

    #[test]
    fn a_step_that_waits_for_a_ticket_goes_on_when_it_is_done() {
        let pr = "https://github.com/acme/app/pull/12";
        let (run, did) = step(
            implementing(),
            paused(waits_for(&["COM-123", pr])),
            &cfg(),
            at(5),
        );
        assert!(did.is_empty(), "nobody is called for it: {did:?}");
        assert_eq!(
            waiting(&run),
            (
                WaitKind::WaitsFor,
                "implement".into(),
                "Waits for COM-123 and acme/app#12".into()
            )
        );
        assert!(!run.asks_for_person() && run.goes_on_alone());
        assert_eq!(run.slot, None, "it holds no place on its machine");
        assert_eq!(run.waiting.as_ref().unwrap().screen, "The API is missing.");
        let last = run.history.last().unwrap();
        assert_eq!(last.outcome, Some(Outcome::NeedsYou));
        assert_eq!(last.note, "Waits for COM-123 and acme/app#12");
        assert!(last.paused, "its history does not say that it needs you");

        let (run, did) = step(run, Seen::Tick, &cfg(), at(5));
        assert_eq!(did, look(), "a new wait is looked at right away");
        let (run, did) = step(
            run,
            found(&[("COM-123", Fate::Open), (pr, Fate::Done)]),
            &cfg(),
            at(6),
        );
        assert!(did.is_empty());
        assert_eq!(waiting(&run).2, "Waits for COM-123");
        let (run, did) = step(run, Seen::Tick, &cfg(), at(9));
        assert!(
            did.is_empty(),
            "looked at every few minutes, not every tick"
        );
        let (run, did) = step(run, Seen::Tick, &cfg(), at(10));
        assert_eq!(did, look());

        let (run, did) = step(run, found(&[("COM-123", Fate::Done)]), &cfg(), at(11));
        assert!(did.is_empty());
        assert_eq!(
            (run.state, run.slot.as_deref()),
            (RunState::Queued, Some("hp"))
        );
        assert_eq!(run.waiting, None);
        assert_eq!(
            run.steps["implement"].resumed,
            "COM-123 and acme/app#12 are done. If you need their changes, bring the newest main into your branch first. Go on where you stopped."
        );
        let (run, did) = step(run, Seen::Admitted, &cfg(), at(12));
        assert_eq!(did, agent("implement"));
        assert_eq!(
            run.steps["implement"].runs, 2,
            "the next result has its own number"
        );
        let (run, _) = step(run, ended("implement", Outcome::Pass), &cfg(), at(20));
        assert_eq!(run.steps["implement"].resumed, "", "told once");
        assert_eq!(run.step, "review");
    }

    #[test]
    fn waiting_does_not_use_up_the_steps_tries() {
        let mut run = at_step("Implement my tickets", "fix");
        let max = run.def().step("fix").unwrap().max_runs;
        let wait_for = |n: u32| Seen::Ended {
            step: "fix".into(),
            result: StepResult {
                pause: Some(Box::new(waits_for(&[&format!("COM-{}", n + 50)]))),
                ..StepResult::new(Outcome::NeedsYou, "")
            },
        };
        for n in 0..max + 2 {
            run = step(run, Seen::Admitted, &cfg(), at(0)).0;
            run = step(run, wait_for(n), &cfg(), at(1)).0;
            let done = Seen::Looked {
                step: "fix".into(),
                found: vec![(format!("COM-{}", n + 50), Fate::Done)],
            };
            run = step(run, done, &cfg(), at(30)).0;
            assert_eq!(run.state, RunState::Queued, "wait {n}");
        }
        assert_eq!(run.steps["fix"].paused, max + 2);
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(31));
        assert_eq!(run.steps["fix"].runs, max + 3);
    }

    #[test]
    fn a_step_that_names_what_is_done_already_again_and_again_asks_the_person() {
        let mut run = implementing();
        for n in 0..3 {
            run = step(run, paused(waits_for(&["COM-5"])), &cfg(), at(5)).0;
            assert!(run.goes_on_alone(), "wait {n}");
            run = step(run, found(&[("COM-5", Fate::Done)]), &cfg(), at(6)).0;
            assert_eq!(run.state, RunState::Queued, "wait {n}");
            run = step(run, Seen::Admitted, &cfg(), at(7)).0;
        }
        let (run, did) = step(run, paused(waits_for(&["COM-5"])), &cfg(), at(8));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::NeedsYou,
                "implement".into(),
                "Implement waited 3 times in a row for something that was over already. Now: Waits for COM-5".into()
            )
        );
        assert_eq!(did.len(), 1, "the person hears of it");
        let (run, _) = step(
            run,
            Seen::Answer("It is merged, look".into()),
            &cfg(),
            at(9),
        );
        assert_eq!(
            run.steps["implement"].at_once, 0,
            "their word starts the count again"
        );
    }

    #[test]
    fn a_ticket_that_will_never_be_done_asks_the_person() {
        let (run, _) = step(
            implementing(),
            paused(waits_for(&["COM-123", "COM-124"])),
            &cfg(),
            at(5),
        );
        let gone = Fate::Gone("COM-123 is canceled in Linear".into());
        let (run, did) = step(
            run,
            found(&[("COM-123", gone), ("COM-124", Fate::Done)]),
            &cfg(),
            at(6),
        );
        assert_eq!(
            waiting(&run),
            (
                WaitKind::NeedsYou,
                "implement".into(),
                "COM-123 is canceled in Linear, and Implement waits for it".into()
            )
        );
        assert!(run.asks_for_person());
        assert!(
            matches!(&did[..], [Effect::Notify { text }] if text.contains("needs your answer"))
        );
        let (run, _) = step(run, Seen::Answer("Do it without".into()), &cfg(), at(9));
        assert_eq!(run.state, RunState::Queued);
        assert_eq!(run.steps["implement"].answer, "Do it without");
    }

    #[test]
    fn a_look_that_fails_keeps_waiting_and_says_why() {
        let (run, _) = step(
            implementing(),
            paused(waits_for(&["COM-123"])),
            &cfg(),
            at(5),
        );
        let (run, _) = step(run, Seen::Tick, &cfg(), at(5));
        let failed = Fate::Unknown("Linear did not answer".into());
        let (run, did) = step(run, found(&[("COM-123", failed)]), &cfg(), at(6));
        assert!(did.is_empty() && run.goes_on_alone());
        assert_eq!(run.pause().unwrap().problem, "Linear did not answer");
        let (run, did) = step(run, Seen::Tick, &cfg(), at(10));
        assert_eq!(did, look());
        let (run, _) = step(run, found(&[("COM-123", Fate::Open)]), &cfg(), at(11));
        assert_eq!(run.pause().unwrap().problem, "");
    }

    #[test]
    fn a_wait_for_a_date_goes_on_at_that_time() {
        let (run, did) = step(implementing(), paused(until(at(30))), &cfg(), at(5));
        assert!(did.is_empty());
        assert_eq!(
            waiting(&run),
            (
                WaitKind::ContinueOn,
                "implement".into(),
                "Goes on Thu 29 Oct, 09:30".into()
            )
        );
        let (run, did) = step(run, Seen::Tick, &cfg(), at(29));
        assert!(
            did.is_empty() && run.goes_on_alone(),
            "there is nothing to look at"
        );
        let (run, _) = step(run, Seen::Tick, &cfg(), at(30));
        assert_eq!(run.state, RunState::Queued);
        assert_eq!(
            run.steps["implement"].resumed,
            "The time you waited for, Thu 29 Oct, 09:30, has come. Then you wanted to: read the error rate. Go on where you stopped."
        );
        let past = step(implementing(), paused(until(at(1))), &cfg(), at(5)).0;
        let (past, _) = step(past, Seen::Tick, &cfg(), at(5));
        assert_eq!(
            past.state,
            RunState::Queued,
            "a date in the past goes on at once"
        );
        let far = until(at(0) + Duration::days(400));
        let (far, _) = step(implementing(), paused(far), &cfg(), at(5));
        assert_eq!(waiting(&far).2, "Goes on Fri 3 Dec 2027, 09:00");
    }

    #[test]
    fn a_ticket_and_a_date_both_have_to_come() {
        let pause = Pause {
            until: at(30).to_rfc3339(),
            ..waits_for(&["COM-123"])
        };
        let (run, _) = step(implementing(), paused(pause), &cfg(), at(5));
        assert_eq!(
            waiting(&run).2,
            "Waits for COM-123, and not before Thu 29 Oct, 09:30"
        );
        let (run, _) = step(run, found(&[("COM-123", Fate::Done)]), &cfg(), at(6));
        assert_eq!(waiting(&run).2, "Goes on Thu 29 Oct, 09:30");
        let (run, did) = step(run, Seen::Tick, &cfg(), at(20));
        assert!(did.is_empty(), "nothing is left to look at: {did:?}");
        let (run, _) = step(run, Seen::Tick, &cfg(), at(31));
        assert_eq!(run.state, RunState::Queued);
    }

    #[test]
    fn a_step_for_the_person_calls_them_and_goes_on_when_they_did_it() {
        let steps = Pause {
            steps: vec!["Make the API key in Stripe".into(), "Save it".into()],
            ..Pause::default()
        };
        let (run, did) = step(implementing(), paused(steps), &cfg(), at(5));
        let (kind, _, reason) = waiting(&run);
        assert_eq!(kind, WaitKind::YourStep);
        assert_eq!(reason, "Your steps: Make the API key in Stripe; Save it");
        assert!(run.asks_for_person());
        assert_eq!(
            did,
            vec![Effect::Notify {
                text:
                    "COM-1 Fix the login needs a step from you: Make the API key in Stripe (1 of 2)"
                        .into()
            }]
        );
        let (waits, did) = step(run.clone(), Seen::Tick, &cfg(), at(55));
        assert!(did.is_empty() && waits.state == RunState::Waiting);

        let did_it = Seen::GoOn {
            note: "It is in 1Password".into(),
            did: true,
        };
        let (done, _) = step(run.clone(), did_it, &cfg(), at(9));
        assert_eq!(done.state, RunState::Queued);
        assert_eq!(
            done.steps["implement"].resumed,
            "The person did this:\n- Make the API key in Stripe\n- Save it\n\nThe person adds: It is in 1Password\n\nGo on where you stopped."
        );
        let without = Seen::GoOn {
            note: String::new(),
            did: false,
        };
        let (run, _) = step(run, without, &cfg(), at(9));
        assert_eq!(
            run.steps["implement"].resumed,
            "The person asks you to go on without this, which is not done:\n- Make the API key in Stripe\n- Save it\n\nGo on where you stopped."
        );
    }

    #[test]
    fn the_person_can_end_any_wait_now() {
        let now = || Seen::GoOn {
            note: String::new(),
            did: false,
        };
        let (run, _) = step(
            implementing(),
            paused(waits_for(&["COM-123"])),
            &cfg(),
            at(5),
        );
        let (on, _) = step(run.clone(), now(), &cfg(), at(6));
        assert_eq!(on.state, RunState::Queued);
        assert_eq!(
            on.steps["implement"].resumed,
            "The person asks you to go on now. COM-123 is not done yet. Go on where you stopped."
        );
        assert_eq!(on.steps["implement"].paused, 1);
        let (retried, _) = step(run.clone(), Seen::Retry, &cfg(), at(6));
        assert_eq!(retried, on, "Retry from an older app does the same");
        let (dropped, _) = step(run, Seen::Drop, &cfg(), at(6));
        assert_eq!(dropped.state, RunState::Dropped);

        let (run, _) = step(implementing(), paused(until(at(30))), &cfg(), at(5));
        let (run, _) = step(run, now(), &cfg(), at(6));
        assert_eq!(
            run.steps["implement"].resumed,
            "The person asks you to go on now, before Thu 29 Oct, 09:30. Go on where you stopped."
        );
        let (late, did) = step(
            run.clone(),
            found(&[("COM-123", Fate::Done)]),
            &cfg(),
            at(7),
        );
        assert!(
            did.is_empty() && late == run,
            "an answer that comes too late changes nothing"
        );
    }

    #[test]
    fn a_wait_for_its_own_ticket_is_a_question() {
        let (run, _) = step(implementing(), paused(waits_for(&["COM-1"])), &cfg(), at(5));
        assert_eq!(waiting(&run).0, WaitKind::NeedsYou);
        assert_eq!(
            run.waiting.as_ref().unwrap().screen,
            "The API is missing.\nWaits for: COM-1"
        );
        let (run, _) = step(
            implementing(),
            paused(waits_for(&["COM-1", "COM-2"])),
            &cfg(),
            at(5),
        );
        assert_eq!(waiting(&run).2, "Waits for COM-2");
    }

    #[test]
    fn a_run_past_its_token_limit_does_not_go_on_by_itself() {
        let (mut run, _) = step(implementing(), paused(until(at(6))), &cfg(), at(5));
        run.tokens.limit = Some(10);
        run.tokens.raised = true;
        run.tokens.sources.insert(
            "hp:a.jsonl".into(),
            tokens::Tokens {
                input: 50,
                ..Default::default()
            },
        );
        let (held, _) = step(run.clone(), Seen::Tick, &cfg(), at(7));
        assert_eq!(waiting(&held).0, WaitKind::TokenLimit);
        assert!(
            !held.steps["implement"].resumed.is_empty(),
            "still told what happened"
        );
        let go_on = Seen::GoOn {
            note: String::new(),
            did: false,
        };
        let (run, _) = step(run, go_on, &cfg(), at(7));
        assert_eq!(run.state, RunState::Queued, "the person's word is enough");
    }

    #[test]
    fn a_blocked_ticket_waits_in_the_queue_until_it_is_free() {
        let (run, _) = start(run_of("Implement my tickets"), at(0));
        let (run, did) = step(run, Seen::Blocked(vec!["COM-12".into()]), &cfg(), at(1));
        assert!(did.is_empty());
        assert_eq!((run.state, run.step.as_str()), (RunState::Queued, "plan"));
        assert!(run.is_blocked() && !run.asks_for_person());
        assert_eq!(
            run.held.as_ref().unwrap().reason,
            "Blocked by COM-12 in Linear"
        );
        assert_eq!(run.steps["plan"].runs, 0, "nothing ran");
        assert!(run.history.is_empty());

        let (run, did) = step(run, Seen::Tick, &cfg(), at(5));
        assert!(did.is_empty());
        let (run, did) = step(run, Seen::Tick, &cfg(), at(6));
        assert_eq!(
            did,
            vec![Effect::Look {
                step: "plan".into()
            }]
        );
        let again = vec!["COM-12".into(), "COM-13".into()];
        let (run, _) = step(run, Seen::Blocked(again), &cfg(), at(6));
        let held = run.held.clone().unwrap();
        assert_eq!(held.reason, "Blocked by COM-12 and COM-13 in Linear");
        assert_eq!(held.since, at(1).to_rfc3339(), "held since the first time");
        let (run, did) = step(run, Seen::Tick, &cfg(), at(50));
        assert!(
            !matches!(&did[..], [Effect::Notify { .. }]) && !run.asks_for_person(),
            "a long wait for another ticket calls nobody"
        );

        let nothing_read = Seen::Looked {
            step: "plan".into(),
            found: vec![],
        };
        let (run, _) = step(run, nothing_read, &cfg(), at(51));
        assert!(run.is_blocked(), "a read that failed changes nothing");
        let (free, did) = step(run.clone(), Seen::Unblocked, &cfg(), at(55));
        assert_eq!(
            did,
            vec![Effect::Plan {
                step: "plan".into()
            }]
        );
        assert_eq!(free.state, RunState::Running);
        assert_eq!((free.history.len(), free.steps["plan"].runs), (1, 1));
        assert!(!free.anyway);

        let go_on = Seen::GoOn {
            note: String::new(),
            did: false,
        };
        let (anyway, did) = step(run, go_on, &cfg(), at(52));
        assert_eq!(did.len(), 1);
        assert!(anyway.anyway && anyway.state == RunState::Running);
    }

    #[test]
    fn a_blocked_agent_step_gives_its_place_back() {
        let mut run = implementing();
        run.state_of("implement").session = String::new();
        let (run, _) = step(run, Seen::Blocked(vec!["COM-12".into()]), &cfg(), at(1));
        assert_eq!((run.state, run.slot.clone()), (RunState::Queued, None));
        let (run, _) = step(run, Seen::Unblocked, &cfg(), at(9));
        assert_eq!(
            (run.state, run.slot.as_deref()),
            (RunState::Queued, Some("hp"))
        );
        assert_eq!(run.held, None);
    }

    #[test]
    fn a_run_notes_that_nobody_knows_whether_it_is_blocked() {
        let (run, _) = start(run_of("Implement my tickets"), at(0));
        let unsure = Seen::Unsure("Linear answered 502".into());
        let (run, did) = step(run, unsure, &cfg(), at(1));
        assert!(did.is_empty() && run.state == RunState::Running);
        assert_eq!(
            run.history.last().unwrap().note,
            "Linear could not say whether another ticket has to be done first: Linear answered 502"
        );
    }

    #[test]
    fn no_result_does_not_say_it_needs_an_answer() {
        let mut run = at_step("Implement my tickets", "fix");
        run.retried = true;
        let (_, did) = step(
            run,
            Seen::NoResult {
                step: "fix".into(),
                screen: String::new(),
            },
            &cfg(),
            at(9),
        );
        match &did[..] {
            [Effect::Notify { text }] => {
                assert!(!text.contains("needs your answer"), "{text}");
                assert!(text.contains("without a result"), "{text}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_second_try_gets_its_own_grace() {
        let run = at_step("Implement my tickets", "fix");
        let (run, _) = step(
            run,
            Seen::NoResult {
                step: "fix".into(),
                screen: String::new(),
            },
            &cfg(),
            at(9),
        );
        assert_eq!(run.step_since, at(9).to_rfc3339());
    }

    #[test]
    fn a_person_stopping_the_session_makes_the_step_wait() {
        let mut run = at_step("Implement my tickets", "fix");
        run.state_of("fix").session = "hp-main".into();
        let (same, did) = step(
            run.clone(),
            Seen::PersonStopped("hp-old".into()),
            &cfg(),
            at(5),
        );
        assert_eq!((same.state, did), (RunState::Running, vec![]));
        let (run, _) = step(run, Seen::PersonStopped("hp-main".into()), &cfg(), at(5));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::Stopped,
                "fix".into(),
                "You stopped the session".into()
            )
        );
    }

    #[test]
    fn stop_line_waits_with_the_outcome() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(run, ended("implement", Outcome::Fail), &cfg(), at(5));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::Stopped,
                "implement".into(),
                "Implement failed".into()
            )
        );
    }

    #[test]
    fn continue_on_pass_and_fail_follow_their_lines() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(run, ended("implement", Outcome::Fail), &cfg(), at(5));
        let (on_pass, _) = step(run.clone(), Seen::Continue(Outcome::Pass), &cfg(), at(6));
        assert_eq!(
            (on_pass.step.as_str(), on_pass.state),
            ("review", RunState::Queued)
        );
        let (on_fail, _) = step(run, Seen::Continue(Outcome::Fail), &cfg(), at(6));
        assert_eq!(
            on_fail.state,
            RunState::Waiting,
            "implement's fail line goes to wait"
        );
    }

    #[test]
    fn a_person_continuing_is_written_in_the_history() {
        let mut run = at_step("Implement my tickets", "implement");
        run.history.push(Entry {
            step: "implement".into(),
            outcome: None,
            at: at(4).to_rfc3339(),
            ..Default::default()
        });
        let (run, _) = step(run, ended("implement", Outcome::Fail), &cfg(), at(5));
        let (run, _) = step(run, Seen::Continue(Outcome::Pass), &cfg(), at(6));
        let entry = run
            .history
            .iter()
            .rev()
            .find(|e| e.step == "implement" && e.outcome == Some(Outcome::Pass))
            .expect("implement's pass is in the history");
        assert_eq!(entry.note, PERSON_CONTINUED);
    }

    #[test]
    fn retry_runs_the_step_again_past_its_limit_once() {
        let mut run = at_step("Implement my tickets", "review");
        run.state_of("fix").runs = 2;
        let (run, _) = step(run, ended("review", Outcome::Fail), &cfg(), at(5));
        let (run, _) = step(run, Seen::Retry, &cfg(), at(6));
        assert_eq!((run.step.as_str(), run.state), ("fix", RunState::Queued));
        let (run, did) = step(run, Seen::Admitted, &cfg(), at(6));
        assert_eq!(did, agent("fix"));
        assert_eq!(run.steps["fix"].runs, 3);
    }

    #[test]
    fn an_answer_reenters_the_step_with_it() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(
            run,
            Seen::Ended {
                step: "implement".into(),
                result: StepResult::new(Outcome::NeedsYou, "Which page?"),
            },
            &cfg(),
            at(5),
        );
        let (run, _) = step(run, Seen::Answer("The account page".into()), &cfg(), at(6));
        assert_eq!(
            (run.step.as_str(), run.state),
            ("implement", RunState::Queued)
        );
        assert_eq!(run.steps["implement"].answer, "The account page");
    }

    #[test]
    fn an_answer_to_a_waiting_session_is_typed() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(
            run,
            Seen::Waiting {
                step: "implement".into(),
                screen: "Allow edit?".into(),
            },
            &cfg(),
            at(5),
        );
        assert_eq!(waiting(&run).0, WaitKind::Asking);
        let (run, did) = step(run, Seen::Answer("1".into()), &cfg(), at(6));
        assert_eq!(
            did,
            vec![Effect::Answer {
                step: "implement".into(),
                text: "1".into()
            }]
        );
        assert_eq!(run.state, RunState::Running);
    }

    fn a_to_do_run() -> Run {
        let mut run = run_of("Implement my tickets");
        run.subject.ticket = Some(TicketRef {
            source: crate::todos::SOURCE.into(),
            item_id: "14".into(),
            id: "TODO-14".into(),
            title: "Fix the inbox".into(),
            ..Default::default()
        });
        run.place = crate::pipeline::record::Place {
            machine: "hp".into(),
            folder: "slot2".into(),
            branch: "todo-14-fix-the-inbox".into(),
            path: "/r/slots/slot2".into(),
        };
        run
    }

    #[test]
    fn a_to_do_run_plans_only_in_its_own_project() {
        let at_home = Plan {
            folder: "slot2".into(),
            branch: "todo-14-inbox".into(),
            ..plan()
        };
        let (run, _) = start(a_to_do_run(), at(0));
        let (run, _) = step(run, Seen::Planned(Ok(at_home)), &cfg(), at(1));
        assert_eq!(run.step, "implement");
        assert_eq!(
            (run.place.machine.as_str(), run.place.folder.as_str()),
            ("hp", "slot2")
        );
        assert_eq!(run.place.path, "/r/slots/slot2");

        for (machine, folder) in [("hp", "acme/app"), ("devbox", "slot2")] {
            let away = Plan {
                machine: machine.into(),
                folder: folder.into(),
                ..plan()
            };
            let (run, did) = start(a_to_do_run(), at(0));
            assert_eq!(
                did,
                vec![Effect::Plan {
                    step: "plan".into()
                }]
            );
            let (run, did) = step(run, Seen::Planned(Ok(away)), &cfg(), at(1));
            let (kind, at_step, reason) = waiting(&run);
            assert_eq!((kind, at_step.as_str()), (WaitKind::Stopped, "plan"));
            assert_eq!(
                reason,
                format!(
                    "Plan picked {folder} on {machine}, but TODO-14 is a To do item of slot2 on hp"
                )
            );
            assert!(matches!(&did[..], [Effect::Notify { .. }]), "{did:?}");
            assert_eq!(run.place, a_to_do_run().place, "the place stays the item's");
        }

        let mut linear = run_of("Implement my tickets");
        linear.place = a_to_do_run().place;
        let (run, _) = start(linear, at(0));
        let (run, _) = step(run, Seen::Planned(Ok(plan())), &cfg(), at(1));
        assert_eq!(
            (run.step.as_str(), run.place.folder.as_str()),
            ("implement", "acme/app"),
            "only a To do run keeps its place"
        );
    }

    fn an_ai_run() -> Run {
        let mut run = run_of("Implement my tickets");
        run.subject.ticket = Some(TicketRef {
            item_id: "u-1".into(),
            id: "COM-1".into(),
            title: "Fix login".into(),
            ..Default::default()
        });
        run.started_by = crate::pipeline::record::STARTED_BY_AI.into();
        run.place = a_to_do_run().place;
        run
    }

    #[test]
    fn a_run_the_ai_started_plans_only_where_it_was_started() {
        let away = Plan {
            machine: "devbox".into(),
            folder: "slot2".into(),
            ..plan()
        };
        let (run, _) = start(an_ai_run(), at(0));
        let (run, _) = step(run, Seen::Planned(Ok(away.clone())), &cfg(), at(1));
        let (kind, _, reason) = waiting(&run);
        assert_eq!(kind, WaitKind::Stopped);
        assert_eq!(
            reason,
            "Plan picked slot2 on devbox, but the AI started COM-1 in slot2 on hp"
        );
        assert_eq!(run.place, an_ai_run().place);

        let at_home = Plan {
            folder: "slot2".into(),
            ..plan()
        };
        let (run, _) = start(an_ai_run(), at(0));
        let (run, _) = step(run, Seen::Planned(Ok(at_home)), &cfg(), at(1));
        assert_eq!(run.step, "implement");
        assert_eq!(run.place.path, "/r/slots/slot2");

        let mut yours = an_ai_run();
        yours.started_by = "you".into();
        let (run, _) = start(yours, at(0));
        let (run, _) = step(run, Seen::Planned(Ok(away)), &cfg(), at(1));
        assert_eq!(
            run.place.machine, "devbox",
            "a run you started plans where it likes, as today"
        );
    }

    #[test]
    fn plan_questions_wait_and_an_answer_plans_again() {
        let (run, _) = start(run_of("Implement my tickets"), at(0));
        let mut asks = plan();
        asks.questions = vec!["Which page?".into()];
        let (run, _) = step(run, Seen::Planned(Ok(asks)), &cfg(), at(1));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::Questions,
                "plan".into(),
                "Plan has 1 question".into()
            )
        );
        let (run, did) = step(run, Seen::Answer("The account page".into()), &cfg(), at(2));
        assert_eq!(
            did,
            vec![Effect::Plan {
                step: "plan".into()
            }]
        );
        assert_eq!(run.questions[0].answer, "The account page");
    }

    #[test]
    fn no_result_runs_once_more_then_waits() {
        let run = at_step("Implement my tickets", "implement");
        let (run, did) = step(
            run,
            Seen::NoResult {
                step: "implement".into(),
                screen: "crashed".into(),
            },
            &cfg(),
            at(5),
        );
        assert_eq!((did, run.state), (vec![], RunState::Queued));
        assert!(run.retried);
        let (run, did) = step(run, Seen::Admitted, &cfg(), at(5));
        assert_eq!((did, run.state), (agent("implement"), RunState::Running));
        assert_eq!(
            run.steps["implement"].runs, 1,
            "a second try is not a new run"
        );
        let screen: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        let (run, _) = step(
            run,
            Seen::NoResult {
                step: "implement".into(),
                screen,
            },
            &cfg(),
            at(6),
        );
        assert_eq!(waiting(&run).0, WaitKind::NoResult);
        assert!(run.waiting.unwrap().screen.starts_with("line 11"));
    }

    #[test]
    fn the_time_limit_counts_from_when_a_step_starts_working() {
        let mut run = at_step("Implement my tickets", "implement");
        run.state = RunState::Queued;
        let later = at(0) + chrono::Duration::minutes(150);
        let (run, _) = step(run, Seen::Admitted, &cfg(), later);
        let (mut run, _) = step(
            run,
            Seen::Tick,
            &cfg(),
            later + chrono::Duration::minutes(5),
        );
        assert_eq!(run.state, RunState::Running, "{:?}", run.waiting);
        run.state = RunState::Waiting;
        run.waiting = Some(crate::pipeline::record::Waiting {
            kind: WaitKind::Asking,
            step: "implement".into(),
            reason: "The agent is asking something".into(),
            screen: String::new(),
            tool_hash: String::new(),
        });
        let next_day = later + chrono::Duration::hours(20);
        let (run, _) = step(run, Seen::Answer("yes".into()), &cfg(), next_day);
        let (run, _) = step(
            run,
            Seen::Tick,
            &cfg(),
            next_day + chrono::Duration::minutes(5),
        );
        assert_eq!(run.state, RunState::Running, "{:?}", run.waiting);
    }

    #[test]
    fn a_run_keeps_when_it_ended_or_was_dropped() {
        let run = at_step("Review my merge requests", "report");
        assert_eq!(run.ended, "");
        let (done, _) = step(run.clone(), ended("report", Outcome::Pass), &cfg(), at(9));
        assert_eq!(done.ended, at(9).to_rfc3339());
        let (dropped, _) = step(run, Seen::Drop, &cfg(), at(7));
        assert_eq!(dropped.ended, at(7).to_rfc3339());
    }

    #[test]
    fn a_finished_run_stops_every_session() {
        let run = at_step("Review my merge requests", "report");
        let (run, did) = step(run, ended("report", Outcome::Pass), &cfg(), at(9));
        assert_eq!(run.state, RunState::Done);
        assert_eq!(did, vec![Effect::StopSessions]);
    }

    #[test]
    fn time_limit_waits() {
        let mut run = at_step("Implement my tickets", "implement");
        run.step_since = at(0).to_rfc3339();
        let (run, _) = step(
            run,
            Seen::Tick,
            &cfg(),
            at(0) + chrono::Duration::minutes(125),
        );
        assert_eq!(
            waiting(&run),
            (
                WaitKind::TimeLimit,
                "implement".into(),
                "Implement has run for 2 h".into()
            )
        );
    }

    fn past_tokens(limit: u64, used: u64) -> Run {
        let mut run = at_step("Implement my tickets", "implement");
        run.definition.as_mut().unwrap().token_limit = Some(limit);
        run.tokens.limit = Some(limit);
        run.tokens.sources.insert(
            "hp:a.jsonl".into(),
            tokens::Tokens {
                input: used,
                ..Default::default()
            },
        );
        run
    }

    #[test]
    fn a_run_past_its_limit_starts_no_new_step_and_waits() {
        let (run, did) = step(
            past_tokens(1000, 1500),
            ended("implement", Outcome::Pass),
            &cfg(),
            at(5),
        );
        let (kind, at_step, reason) = waiting(&run);
        assert_eq!((kind, at_step.as_str()), (WaitKind::TokenLimit, "review"));
        assert!(
            reason.contains("1,500") && reason.contains("1,000"),
            "{reason}"
        );
        assert_eq!(run.steps.get("review").map(|s| s.runs), None);
        assert!(
            matches!(&did[..], [Effect::Notify { text }] if text.contains("1,500") && text.contains("1,000")),
            "{did:?}"
        );
    }

    #[test]
    fn under_the_limit_or_with_no_limit_nothing_changes() {
        let (run, _) = step(
            past_tokens(1000, 999),
            ended("implement", Outcome::Pass),
            &cfg(),
            at(5),
        );
        assert_eq!((run.step.as_str(), run.state), ("review", RunState::Queued));
        let mut free = at_step("Implement my tickets", "implement");
        free.tokens.sources.insert(
            "hp:a.jsonl".into(),
            tokens::Tokens {
                input: u64::MAX / 4,
                ..Default::default()
            },
        );
        free.tokens
            .unknown
            .insert("implement".into(), "not read".into());
        let (free, _) = step(free, ended("implement", Outcome::Pass), &cfg(), at(5));
        assert_eq!(free.state, RunState::Queued);
        assert_eq!(free.tokens.limit, None);
    }

    #[test]
    fn the_default_limit_applies_unless_the_pipeline_sets_its_own() {
        let mut run = at_step("Implement my tickets", "implement");
        run.tokens.sources.insert(
            "hp:a.jsonl".into(),
            tokens::Tokens {
                input: 5000,
                ..Default::default()
            },
        );
        let settings = Cfg {
            token_limit: 1000,
            ..Cfg::default()
        };
        let (held, _) = step(
            run.clone(),
            ended("implement", Outcome::Pass),
            &settings,
            at(5),
        );
        assert_eq!(waiting(&held).0, WaitKind::TokenLimit);
        run.definition.as_mut().unwrap().token_limit = Some(0);
        let (free, _) = step(run, ended("implement", Outcome::Pass), &settings, at(5));
        assert_eq!(free.state, RunState::Queued);
    }

    #[test]
    fn starting_a_step_anyway_runs_one_then_the_run_waits_again() {
        let (run, _) = step(
            past_tokens(1000, 1500),
            ended("implement", Outcome::Pass),
            &cfg(),
            at(5),
        );
        let (run, _) = step(run, Seen::Retry, &cfg(), at(6));
        assert_eq!((run.step.as_str(), run.state), ("review", RunState::Queued));
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(6));
        let (run, _) = step(run, ended("review", Outcome::Pass), &cfg(), at(7));
        assert_eq!(
            (waiting(&run).0, run.step.as_str()),
            (WaitKind::TokenLimit, "qa")
        );
    }

    #[test]
    fn raising_the_limit_goes_on_and_later_settings_do_not_undo_it() {
        let (run, _) = step(
            past_tokens(1000, 1500),
            ended("implement", Outcome::Pass),
            &cfg(),
            at(5),
        );
        let (run, _) = step(run, Seen::RaiseLimit(9000), &cfg(), at(6));
        assert_eq!((run.step.as_str(), run.state), ("review", RunState::Queued));
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(6));
        assert_eq!(run.tokens.limit, Some(9000));
        let (run, _) = step(run, ended("review", Outcome::Pass), &cfg(), at(7));
        assert_eq!(run.state, RunState::Queued, "{:?}", run.waiting);
    }

    fn past_limit_at(next: serde_json::Value) -> Run {
        let mut run = past_tokens(1000, 1500);
        let def = run.definition.as_mut().unwrap();
        let step: Step = serde_json::from_value(next).unwrap();
        def.steps
            .iter_mut()
            .find(|s| s.id == "implement")
            .unwrap()
            .next
            .pass = step.id.clone();
        def.steps.push(step);
        run
    }

    #[test]
    fn steps_that_use_no_tokens_go_through_past_the_limit_and_the_next_that_does_waits() {
        let next = serde_json::json!({ "pass": "report", "fail": "wait", "needs_you": "wait" });
        let kinds = [
            (
                serde_json::json!({ "id": "x", "name": "X", "kind": "update", "action": "move", "state": "Done", "next": next }),
                "linear",
            ),
            (
                serde_json::json!({ "id": "x", "name": "X", "kind": "call", "connector": "c", "call": "go", "next": next }),
                "call",
            ),
            (
                serde_json::json!({ "id": "x", "name": "X", "kind": "tool", "server": "s", "tool": "t", "schema_hash": "h", "next": next }),
                "tool",
            ),
            (
                serde_json::json!({ "id": "x", "name": "X", "kind": "push", "next": next }),
                "push",
            ),
        ];
        for (step_json, effect) in kinds {
            let (run, did) = step(
                past_limit_at(step_json),
                ended("implement", Outcome::Pass),
                &cfg(),
                at(5),
            );
            assert_eq!(
                (run.step.as_str(), run.state),
                ("x", RunState::Running),
                "{effect}"
            );
            let name = serde_json::to_value(&did[0]).unwrap();
            assert_eq!(name["effect"], effect, "{did:?}");
            assert!(
                matches!(&did[1], Effect::Notify { text } if text.contains("1,500")),
                "the phone hears, since this run may never wait: {did:?}"
            );
            assert!(run.tokens.told);
            let done = match effect {
                "linear" => Seen::Linear(Ok(())),
                "call" => Seen::Called(Ok("ok".into())),
                "tool" => Seen::ToolDone(Ok("ok".into())),
                _ => Seen::Opened(Ok(PullRef {
                    url: "u".into(),
                    number: 1,
                })),
            };
            let (run, _) = step(run, done, &cfg(), at(6));
            assert_eq!(
                (waiting(&run).0, run.step.as_str()),
                (WaitKind::TokenLimit, "report"),
                "{effect}"
            );
        }
    }

    #[test]
    fn a_wait_step_past_the_limit_is_its_own_wait() {
        let next = serde_json::json!({ "pass": "qa", "fail": "wait", "needs_you": "wait" });
        let (run, _) = step(
            past_limit_at(
                serde_json::json!({ "id": "x", "name": "X", "kind": "wait", "message": "Look", "next": next }),
            ),
            ended("implement", Outcome::Pass),
            &cfg(),
            at(5),
        );
        assert_eq!(
            waiting(&run),
            (WaitKind::WaitStep, "x".into(), "Look".into())
        );
    }

    #[test]
    fn unknown_use_does_not_hold_a_step_that_uses_no_tokens() {
        let next = serde_json::json!({ "pass": "report", "fail": "wait", "needs_you": "wait" });
        let mut run = past_limit_at(
            serde_json::json!({ "id": "x", "name": "X", "kind": "push", "next": next }),
        );
        run.tokens.sources.clear();
        run.tokens
            .unknown
            .insert("implement".into(), "Not read".into());
        let (run, did) = step(run, ended("implement", Outcome::Pass), &cfg(), at(5));
        assert_eq!(run.state, RunState::Running);
        assert_eq!(did, vec![Effect::Push { step: "x".into() }]);
        let (run, _) = step(
            run,
            Seen::Opened(Ok(PullRef {
                url: "u".into(),
                number: 1,
            })),
            &cfg(),
            at(6),
        );
        assert_eq!(waiting(&run).0, WaitKind::TokenUnknown);
    }

    #[test]
    fn the_second_try_follows_the_same_rule() {
        let mut free = past_tokens(1000, 1500);
        free.step = "push".into();
        let (free, _) = step(free, Seen::Sent(Err("failed".into())), &cfg(), at(5));
        assert_eq!(free.waiting, None);
        let mut plan = past_tokens(1000, 1500);
        plan.step = "plan".into();
        let (plan, _) = step(plan, Seen::Planned(Err("bad".into())), &cfg(), at(5));
        assert_eq!(waiting(&plan).0, WaitKind::TokenLimit);
    }

    #[test]
    fn a_second_try_is_not_started_past_the_limit() {
        let (run, did) = step(
            past_tokens(1000, 1500),
            Seen::NoResult {
                step: "implement".into(),
                screen: "quiet".into(),
            },
            &cfg(),
            at(5),
        );
        assert_eq!(waiting(&run).0, WaitKind::TokenLimit);
        assert!(!did.contains(&Effect::Agent {
            step: "implement".into()
        }));
    }

    #[test]
    fn use_that_could_not_be_read_holds_a_limited_run_until_the_person_says() {
        let mut run = past_tokens(1000, 10);
        run.tokens
            .unknown
            .insert("implement".into(), "Could not read Implement".into());
        let (run, did) = step(run, ended("implement", Outcome::Pass), &cfg(), at(5));
        let (kind, _, reason) = waiting(&run);
        assert_eq!(kind, WaitKind::TokenUnknown);
        assert!(reason.contains("Could not read Implement") && reason.contains("1,000"));
        assert_eq!(did.len(), 1, "one notification");
        let (run, _) = step(run, Seen::Retry, &cfg(), at(6));
        assert!(run.tokens.go_on_unknown);
        assert_eq!(run.state, RunState::Queued);
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(6));
        let (run, _) = step(run, ended("review", Outcome::Pass), &cfg(), at(7));
        assert_eq!(run.state, RunState::Queued, "it does not ask twice");
        assert_eq!(run.tokens.unknown.len(), 1, "the page still says so");
    }

    #[test]
    fn an_outside_ticket_waits() {
        let why = "COM-1: It was made by Eve, who is not on your team.";
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(run, Seen::Outside(why.into()), &cfg(), at(5));
        assert_eq!(waiting(&run).0, WaitKind::Outside);
        assert_eq!(waiting(&run).2, why);
        assert!(!run.trusted);
    }

    #[test]
    fn starting_it_anyway_trusts_the_ticket() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(run, Seen::Outside("outside".into()), &cfg(), at(5));
        let (run, _) = step(run, Seen::Retry, &cfg(), at(6));
        assert!(run.trusted);
        assert!(run.waiting.is_none());
        assert_eq!(
            (run.step.as_str(), run.state),
            ("implement", RunState::Queued),
            "the step waits for its slot again"
        );
    }

    #[test]
    fn the_emergency_stop_holds_a_running_step() {
        let run = at_step("Implement my tickets", "implement");
        let (run, did) = step(run, Seen::Halted, &cfg(), at(5));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::Stopped,
                "implement".into(),
                "The emergency stop ended this step.".into()
            )
        );
        assert_eq!(did, vec![], "the person pressed it, so nobody is told");
    }

    #[test]
    fn the_emergency_stop_leaves_a_run_that_is_not_running() {
        let run = at_step("Implement my tickets", "implement");
        let (asked, _) = step(run, Seen::Outside("outside".into()), &cfg(), at(5));
        let (same, did) = step(asked.clone(), Seen::Halted, &cfg(), at(6));
        assert_eq!((same.waiting, did), (asked.waiting, vec![]));
    }

    #[test]
    fn retry_after_the_emergency_stop_starts_the_step_again() {
        let run = at_step("Implement my tickets", "implement");
        let (run, _) = step(run, Seen::Halted, &cfg(), at(5));
        let (run, _) = step(run, Seen::Retry, &cfg(), at(6));
        assert!(run.waiting.is_none());
        assert_eq!(
            (run.step.as_str(), run.state),
            ("implement", RunState::Queued)
        );
    }

    #[test]
    fn an_agent_that_cannot_report_holds_a_limited_run_and_keeps_its_try() {
        let blind = Seen::TokenBlind {
            step: "implement".into(),
            why: "Implement runs on codex, which does not report tokens".into(),
        };
        let (run, did) = step(past_tokens(1000, 10), blind.clone(), &cfg(), at(5));
        assert_eq!(waiting(&run).0, WaitKind::TokenUnknown);
        assert_eq!(run.steps["implement"].runs, 0, "it never started");
        assert_eq!(did.len(), 1);
        let mut free = at_step("Implement my tickets", "implement");
        free.tokens.limit = None;
        let (free, did) = step(free, blind, &cfg(), at(5));
        assert_eq!((free.state, did), (RunState::Running, vec![]));
        assert_eq!(free.steps["implement"].runs, 1);
        assert_eq!(
            free.tokens.unknown.len(),
            1,
            "no limit, but still not known"
        );
    }

    #[test]
    fn passing_the_limit_mid_step_tells_the_phone_once_and_the_step_goes_on() {
        let over = || Seen::TokensRead {
            found: vec![(
                "hp:a.jsonl".to_string(),
                tokens::Tokens {
                    input: 2000,
                    ..Default::default()
                },
            )],
            known: vec![],
            unknown: vec![],
            ending: false,
        };
        let (run, did) = step(past_tokens(1000, 10), over(), &cfg(), at(5));
        assert_eq!(run.state, RunState::Running);
        assert!(
            matches!(&did[..], [Effect::Notify { text }] if text.contains("2,000") && text.contains("next step that uses tokens")),
            "{did:?}"
        );
        let (run, did) = step(run, over(), &cfg(), at(6));
        assert_eq!((run.state, did), (RunState::Running, vec![]));
        assert_eq!(run.tokens.read_at, at(6).to_rfc3339());
    }

    #[test]
    fn a_figure_read_as_the_step_ends_leaves_the_telling_to_the_wait() {
        let seen = Seen::TokensRead {
            found: vec![(
                "hp:a.jsonl".to_string(),
                tokens::Tokens {
                    input: 2000,
                    ..Default::default()
                },
            )],
            known: vec![],
            unknown: vec![],
            ending: true,
        };
        let (_, did) = step(past_tokens(1000, 10), seen, &cfg(), at(5));
        assert_eq!(did, vec![]);
    }

    #[test]
    fn a_saved_run_from_before_token_limits_still_loads() {
        let run = serde_json::to_value(run_of("Implement my tickets")).unwrap();
        let mut run = run.as_object().unwrap().clone();
        run.remove("tokens");
        let run: Run = serde_json::from_value(run.into()).unwrap();
        assert_eq!(run.tokens, Default::default());
        let def = crate::pipeline::templates::all().remove(0);
        let json = serde_json::to_value(&def).unwrap();
        assert!(
            json.get("token_limit").is_none(),
            "unset stays out of saves"
        );
    }

    #[test]
    fn admit_respects_slots_per_machine() {
        let queued = |id: &str, minute: u32, machine: &str| Run {
            id: id.into(),
            state: RunState::Queued,
            step_since: at(minute).to_rfc3339(),
            slot: Some(machine.into()),
            ..Run::default()
        };
        let mut busy = queued("r0", 0, "hp");
        busy.state = RunState::Running;
        let runs = vec![
            queued("r3", 3, "hp"),
            queued("r1", 1, "hp"),
            queued("r2", 2, "hp"),
            busy,
            queued("r4", 4, "devbox"),
        ];
        let none = MemoryWatch::default();
        let starts = |up: &dyn Fn(&str) -> bool| admit(&runs, &cfg(), up, &none, &at(9)).start;
        assert_eq!(starts(&|_| true), vec!["r1", "r4"]);
        assert_eq!(starts(&|m| m == "devbox"), vec!["r4"]);
    }

    fn limited() -> Cfg {
        Cfg {
            memory_limit: 90,
            ..cfg()
        }
    }

    fn queued_on(id: &str, minute: u32, machine: &str) -> Run {
        Run {
            id: id.into(),
            state: RunState::Queued,
            step_since: at(minute).to_rfc3339(),
            slot: Some(machine.into()),
            ..Run::default()
        }
    }

    fn watching(readings: &[(&str, u64)], when: DateTime<Local>) -> MemoryWatch {
        let mut watch = MemoryWatch::default();
        let read = readings.iter().map(|(m, u)| (m.to_string(), *u));
        watch.read(read, &[], limited().memory_limit, when);
        watch
    }

    fn secs(minute: u32, second: u32) -> DateTime<Local> {
        at(minute) + Duration::seconds(i64::from(second))
    }

    #[test]
    fn a_machine_over_the_memory_limit_holds_its_steps_and_only_its_own() {
        let runs = vec![queued_on("r1", 1, "hp"), queued_on("r2", 2, "devbox")];
        let watch = watching(&[("hp", 90), ("devbox", 89)], at(5));
        let out = admit(&runs, &limited(), &|_| true, &watch, &at(5));
        assert_eq!(out.start, vec!["r2"]);
        let Held {
            kind,
            machine,
            reason,
            ..
        } = &out.held["r1"];
        assert_eq!((*kind, machine.as_str()), (HoldKind::Memory, "hp"));
        assert!(reason.contains("hp is short of memory: 90%"), "{reason}");
        assert!(reason.contains("the limit is 90%"), "{reason}");
    }

    #[test]
    fn a_machine_under_the_limit_is_released_only_after_two_minutes() {
        let runs = vec![queued_on("r1", 1, "hp")];
        let mut watch = watching(&[("hp", 95)], at(5));
        let start = |watch: &MemoryWatch, now| admit(&runs, &limited(), &|_| true, watch, &now);
        let under = || [("hp".to_string(), 40)];

        watch.read(under(), &runs, 90, secs(5, 10));
        let out = start(&watch, secs(5, 10));
        assert!(out.start.is_empty());
        assert_eq!(out.held["r1"].kind, HoldKind::Settling);
        assert!(start(&watch, secs(6, 59)).start.is_empty());
        assert_eq!(start(&watch, at(7)).start, vec!["r1"]);

        // Going over again starts the two minutes afresh.
        watch.read([("hp".to_string(), 91)], &runs, 90, secs(6, 30));
        watch.read(under(), &runs, 90, secs(6, 40));
        assert!(start(&watch, at(8)).start.is_empty());
        assert_eq!(start(&watch, secs(8, 30)).start, vec!["r1"]);
    }

    #[test]
    fn a_machine_with_no_reading_is_not_held_but_its_two_minutes_still_run() {
        let runs = vec![queued_on("r1", 1, "hp")];
        let start = |watch: &MemoryWatch, now| admit(&runs, &limited(), &|_| true, watch, &now);
        assert_eq!(
            start(&MemoryWatch::default(), at(5)).start,
            vec!["r1"],
            "never read"
        );
        let mut watch = watching(&[("hp", 95)], at(5));
        watch.read([], &runs, 90, secs(5, 10));
        assert_eq!(
            start(&watch, secs(5, 10)).held["r1"].kind,
            HoldKind::Settling
        );
        assert_eq!(start(&watch, at(7)).start, vec!["r1"]);
    }

    #[test]
    fn a_restart_does_not_let_a_held_step_slip_through() {
        let mut run = queued_on("r1", 1, "hp");
        run.held = Some(Held {
            since: at(1).to_rfc3339(),
            ..Held::new(HoldKind::Memory, "hp", "short".into())
        });
        let runs = vec![run];
        let mut fresh = MemoryWatch::default();
        fresh.read([("hp".to_string(), 40)], &runs, 90, at(5));
        let out = admit(&runs, &limited(), &|_| true, &fresh, &at(5));
        assert_eq!(out.held["r1"].kind, HoldKind::Settling);
        let later = admit(&runs, &limited(), &|_| true, &fresh, &at(7));
        assert_eq!(later.start, vec!["r1"]);
    }

    #[test]
    fn at_most_one_step_a_minute_starts_on_each_machine() {
        let mut roomy = limited();
        roomy.per_machine = 6;
        let mut started = queued_on("r0", 0, "hp");
        started.state = RunState::Running;
        started.state_of("a").machine = "hp".into();
        started.state_of("a").started = at(5).to_rfc3339();
        let runs = vec![
            started,
            queued_on("r1", 1, "hp"),
            queued_on("r2", 2, "devbox"),
            queued_on("r3", 3, "devbox"),
        ];
        let none = MemoryWatch::default();
        let out = admit(&runs, &roomy, &|_| true, &none, &secs(5, 59));
        assert_eq!(out.start, vec!["r2"], "one a round, on each machine");
        assert_eq!(out.held["r1"].kind, HoldKind::Spacing);
        assert_eq!(out.held["r3"].kind, HoldKind::Spacing);
        let out = admit(&runs, &roomy, &|_| true, &none, &at(6));
        assert_eq!(out.start, vec!["r1", "r2"]);
    }

    fn busy_on(id: &str, machine: &str) -> Run {
        let mut run = queued_on(id, 0, machine);
        run.state = RunState::Running;
        run
    }

    fn places(per_machine: u32) -> Cfg {
        Cfg {
            per_machine,
            ..cfg()
        }
    }

    #[test]
    fn a_queued_run_says_its_place_in_line() {
        let mut runs = vec![
            busy_on("b1", "hp"),
            busy_on("b2", "hp"),
            busy_on("b3", "mini"),
        ];
        runs.extend((1..=3).map(|n| queued_on(&format!("r{n}"), n, "hp")));
        runs.push(queued_on("m1", 4, "mini"));
        let none = MemoryWatch::default();
        let out = admit(&runs, &places(2), &|_| true, &none, &at(5));
        assert_eq!(out.start, vec!["m1"]);
        let says = |id: &str| (out.held[id].place, out.held[id].reason.as_str());
        assert_eq!(
            [says("r1"), says("r2"), says("r3")],
            [
                (1, "1st in line on hp: 2 of 2 places are in use"),
                (2, "2nd in line on hp: 2 of 2 places are in use"),
                (3, "3rd in line on hp: 2 of 2 places are in use"),
            ]
        );
        assert_eq!(out.held["r3"].kind, HoldKind::InLine);
        let out = admit(&runs, &places(1), &|_| true, &none, &at(5));
        assert_eq!(
            out.held["m1"].reason,
            "1st in line on mini: its only place is in use"
        );
        let words: Vec<String> = [4, 11, 12, 13, 21, 22, 103, 111].map(nth).to_vec();
        assert_eq!(
            words,
            ["4th", "11th", "12th", "13th", "21st", "22nd", "103rd", "111th"]
        );
    }

    #[test]
    fn a_run_for_a_machine_that_is_down_says_so_and_still_asks_after_a_while() {
        let runs = vec![queued_on("r1", 1, "hp")];
        let watch = watching(&[("hp", 95)], at(5));
        let out = admit(&runs, &limited(), &|_| false, &watch, &at(5));
        assert!(out.start.is_empty());
        let held = out.held["r1"].clone();
        assert_eq!(
            (held.kind, held.reason.as_str()),
            (HoldKind::Offline, "hp is offline")
        );
        let (run, _) = step(runs[0].clone(), Seen::Offline, &cfg(), at(5));
        let (run, _) = step(run, Seen::Held(Some(held)), &cfg(), at(6));
        let (gone, _) = step(run.clone(), Seen::Tick, &cfg(), at(35));
        assert_eq!(gone.waiting.map(|w| w.kind), Some(WaitKind::Offline));
        let back = Held::new(HoldKind::InLine, "hp", "1st in line on hp".into());
        let (run, _) = step(run, Seen::Held(Some(back)), &cfg(), at(20));
        let (run, _) = step(run, Seen::Tick, &cfg(), at(35));
        assert_eq!(run.state, RunState::Queued, "the machine came back");
    }

    fn going(mut run: Run) -> Run {
        run.state_of("implement").session = "hp-1".into();
        run
    }

    fn prioritized(mut run: Run, priority: u8) -> Run {
        run.subject.ticket = Some(TicketRef {
            priority,
            ..TicketRef::default()
        });
        run
    }

    fn line(runs: &[Run]) -> Vec<String> {
        let none = MemoryWatch::default();
        admit(runs, &places(20), &|_| true, &none, &at(30)).start
    }

    #[test]
    fn the_line_has_runs_under_way_first_then_new_ones_by_priority_and_age() {
        let runs = vec![
            queued_on("none", 1, "hp"),
            prioritized(queued_on("low", 2, "hp"), 4),
            prioritized(queued_on("urgent", 8, "hp"), 1),
            prioritized(queued_on("high, newer", 7, "hp"), 2),
            prioritized(queued_on("high, older", 6, "hp"), 2),
            prioritized(queued_on("medium", 3, "hp"), 3),
            going(queued_on("fix round", 9, "hp")),
            going(prioritized(queued_on("later step", 5, "hp"), 4)),
        ];
        assert_eq!(
            line(&runs),
            [
                "later step",
                "fix round",
                "urgent",
                "high, older",
                "high, newer",
                "medium",
                "low",
                "none"
            ]
        );
        let started = |id: &str, started: u32, queued: u32| Run {
            started: at(started).to_rfc3339(),
            ..queued_on(id, queued, "hp")
        };
        let planned_longer = vec![started("second", 2, 3), started("first", 1, 9)];
        assert_eq!(line(&planned_longer), ["first", "second"]);
    }

    #[test]
    fn a_run_moved_to_the_front_starts_next_and_only_once() {
        let mut runs = vec![
            going(queued_on("r1", 1, "hp")),
            queued_on("r2", 2, "hp"),
            queued_on("r3", 3, "hp"),
        ];
        let none = MemoryWatch::default();
        let full = [vec![busy_on("b1", "hp")], runs.clone()].concat();
        let out = admit(&full, &places(1), &|_| true, &none, &at(9));
        let to_front = |run: &Run, minute| step(run.clone(), Seen::StartNext, &cfg(), at(minute)).0;
        let mut third = runs[2].clone();
        third.held = Some(out.held["r3"].clone());
        let third = to_front(&third, 10);
        let held = third.held.clone().unwrap();
        assert_eq!(
            (held.place, held.reason.as_str()),
            (1, "1st in line on hp: its only place is in use"),
            "it says so before the next look"
        );
        runs[2] = third;
        assert_eq!(line(&runs), ["r3", "r1", "r2"]);
        runs[1] = to_front(&runs[1], 11);
        assert_eq!(
            line(&runs),
            ["r2", "r3", "r1"],
            "the last one moved is first"
        );

        let saved = serde_json::to_string(&runs).unwrap();
        let loaded: Vec<Run> = serde_json::from_str(&saved).unwrap();
        assert_eq!(line(&loaded), line(&runs), "a restart changes nothing");

        let (run, _) = step(runs[1].clone(), Seen::Admitted, &cfg(), at(12));
        assert_eq!(run.front, None, "its later steps have no such right");
    }

    fn with_plans(runs: &[Run], cfg: &Cfg, plans: &Plans) -> Admission {
        super::admit(runs, cfg, &|_| true, &MemoryWatch::default(), plans, &at(0))
    }

    #[test]
    fn a_nearly_full_plan_holds_new_runs_and_lets_the_others_go_on() {
        let claude = plans(&[("claude", "Claude", 94)], &["claude"]);
        let mut anyway = queued_on("anyway", 3, "hp");
        anyway.anyway = true;
        let runs = vec![
            queued_on("new", 1, "hp"),
            going(queued_on("fix", 2, "hp")),
            anyway,
        ];
        let out = with_plans(&runs, &places(1), &claude);
        assert_eq!(out.start, vec!["fix"]);
        let held = &out.held["new"];
        assert_eq!((held.kind, held.place), (HoldKind::PlanLimit, 0));
        assert_eq!(
            held.reason,
            "Waits for the Claude plan: 94% of the weekly limit is used. Resets Mon 09:00"
        );
        assert_eq!(
            out.held["anyway"].reason,
            "1st in line on hp: its only place is in use"
        );
        let off = Cfg {
            usage_limit: 0,
            ..places(6)
        };
        assert_eq!(with_plans(&runs, &off, &claude).start.len(), 3);
        let room = plans(&[("claude", "Claude", 89)], &["claude"]);
        assert_eq!(with_plans(&runs, &places(6), &room).start.len(), 3);
    }

    fn at_its_first_agent() -> Run {
        let mut run = at_step("Implement my tickets", "implement");
        run.state = RunState::Queued;
        run.steps.clear();
        run
    }

    #[test]
    fn another_agent_with_room_takes_a_new_run_only_when_that_is_on() {
        let both = plans(
            &[("claude", "Claude", 93), ("codex", "Codex", 40)],
            &["codex"],
        );
        let runs = vec![at_its_first_agent()];
        let out = with_plans(&runs, &cfg(), &both);
        assert_eq!(out.held["r1"].kind, HoldKind::PlanLimit);
        let mut on = Cfg {
            overflow: true,
            ..places(1)
        };
        let out = with_plans(&runs, &on, &both);
        assert_eq!(out.start, vec!["r1"]);
        let (agent, why) = &out.runs_on["r1"];
        assert_eq!(
            (agent.as_str(), why.as_str()),
            ("codex", "Runs on Codex because the Claude plan is 93% used")
        );
        let full = [vec![busy_on("b1", "hp")], runs.clone()].concat();
        let out = with_plans(&full, &on, &both);
        assert!(out.runs_on.is_empty(), "it is chosen when the run starts");
        assert_eq!(out.held["r1"].kind, HoldKind::InLine);
        on.usage_limit = 95;
        let out = with_plans(&runs, &on, &both);
        assert!(out.start == vec!["r1"] && out.runs_on.is_empty());
    }

    #[test]
    fn a_run_that_moved_to_another_agent_stays_there() {
        let mut run = at_its_first_agent();
        for s in &mut run.definition.as_mut().unwrap().steps {
            if let (true, StepKind::Agent { agent, .. }) = (s.id == "qa", &mut s.kind) {
                *agent = "gemini".into();
            }
        }
        let agent_of = |run: &Run, id: &str| match &run.def().step(id).unwrap().kind {
            StepKind::Agent { agent, .. } => agent.clone(),
            other => panic!("{other:?}"),
        };
        let why = "Runs on Codex because the Claude plan is 93% used";
        let moved = Seen::RunsOn {
            agent: "codex".into(),
            why: why.into(),
        };
        let (run, did) = step(run, moved, &cfg(), at(1));
        assert!(did.is_empty() && run.state == RunState::Queued);
        let agents = ["implement", "review", "fix", "qa"].map(|id| agent_of(&run, id));
        assert_eq!(agents, ["codex", "codex", "codex", "gemini"]);
        assert_eq!(run.runs_on, why);
        assert_eq!(run.notes, [why], "its report can say so too");
        let codex_full = plans(
            &[("claude", "Claude", 10), ("codex", "Codex", 99)],
            &["claude"],
        );
        let on = Cfg {
            overflow: true,
            ..cfg()
        };
        let out = with_plans(&[going(run)], &on, &codex_full);
        assert!(out.start == vec!["r1"] && out.runs_on.is_empty());
    }

    #[test]
    fn a_place_in_line_or_a_full_plan_never_calls_the_person() {
        for kind in [HoldKind::InLine, HoldKind::PlanLimit] {
            let hold = Seen::Held(Some(Held::new(kind, "hp", "why".into())));
            let (run, _) = step(queued_on("r1", 1, "hp"), hold, &cfg(), at(1));
            let (run, did) = step(run, Seen::Tick, &cfg(), at(50));
            assert!(did.is_empty() && !run.asks_for_person(), "{did:?}");
            let (run, _) = step(run, held_seen(HoldKind::Memory), &cfg(), at(50));
            assert_eq!(run.held.as_ref().unwrap().since, at(50).to_rfc3339());
            let (run, did) = step(run, Seen::Tick, &cfg(), at(59));
            assert!(did.is_empty(), "its 30 minutes start with the memory");
            assert_eq!(run.state, RunState::Queued);
        }
    }

    #[test]
    fn a_run_held_by_a_plan_starts_when_the_person_says_so() {
        let hold = Seen::Held(Some(Held::new(HoldKind::PlanLimit, "hp", "why".into())));
        let (run, _) = step(queued_on("r1", 1, "hp"), hold, &cfg(), at(1));
        assert!(run.can_go_on());
        let go_on = Seen::GoOn {
            note: String::new(),
            did: false,
        };
        let (run, did) = step(run, go_on, &cfg(), at(2));
        assert!(did.is_empty());
        assert_eq!((run.state, run.held.clone()), (RunState::Queued, None));
        let claude = plans(&[("claude", "Claude", 94)], &["claude"]);
        assert_eq!(with_plans(&[run], &cfg(), &claude).start, vec!["r1"]);
    }

    #[test]
    fn a_place_in_line_is_not_taken_for_short_memory_after_a_restart() {
        let mut run = queued_on("r1", 1, "hp");
        run.held = Some(Held::new(HoldKind::InLine, "hp", "1st in line".into()));
        let runs = vec![run];
        let mut fresh = MemoryWatch::default();
        fresh.read([("hp".to_string(), 40)], &runs, 90, at(5));
        let out = admit(&runs, &limited(), &|_| true, &fresh, &at(5));
        assert_eq!(out.start, vec!["r1"]);
    }

    #[test]
    fn the_off_setting_holds_nothing_and_spaces_nothing() {
        let mut off = cfg();
        off.memory_limit = 0;
        off.per_machine = 6;
        let mut started = queued_on("r0", 0, "hp");
        started.state = RunState::Running;
        started.state_of("a").machine = "hp".into();
        started.state_of("a").started = at(5).to_rfc3339();
        let runs = vec![started, queued_on("r1", 1, "hp"), queued_on("r2", 2, "hp")];
        let mut watch = MemoryWatch::default();
        watch.read([("hp".to_string(), 99)], &runs, 0, at(5));
        let out = admit(&runs, &off, &|_| true, &watch, &at(5));
        assert_eq!(out.start, vec!["r1", "r2"]);
        assert!(out.held.is_empty());
    }

    fn held_seen(kind: HoldKind) -> Seen {
        Seen::Held(Some(Held::new(kind, "hp", "hp is short of memory".into())))
    }

    #[test]
    fn a_held_run_keeps_its_since_and_tells_the_person_once() {
        let run = queued_on("r1", 1, "hp");
        let (run, _) = step(run, held_seen(HoldKind::Memory), &cfg(), at(1));
        let (run, _) = step(run, held_seen(HoldKind::Settling), &cfg(), at(20));
        assert_eq!(run.held.as_ref().unwrap().since, at(1).to_rfc3339());
        let (run, did) = step(run, Seen::Tick, &cfg(), at(30));
        assert_eq!(did, vec![]);
        let (run, did) = step(run, Seen::Tick, &cfg(), at(31));
        match &did[..] {
            [Effect::Notify { text }] => {
                assert!(text.contains("held for 30 min"), "{text}");
                assert!(text.contains("hp is short of memory"), "{text}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(run.state, RunState::Queued, "it still starts by itself");
        assert!(run.held.as_ref().unwrap().told);
        let (run, did) = step(run, Seen::Tick, &cfg(), at(40));
        assert_eq!(did, vec![]);
        let (run, _) = step(run, held_seen(HoldKind::Memory), &cfg(), at(41));
        assert!(run.held.as_ref().unwrap().told, "not told a second time");
        let (run, _) = step(run, Seen::Admitted, &cfg(), at(42));
        assert_eq!((run.state, run.held), (RunState::Running, None));
    }

    #[test]
    fn being_judged_clears_an_old_offline_note() {
        let mut run = queued_on("r1", 1, "hp");
        run.offline_since = Some(at(1).to_rfc3339());
        let (run, _) = step(run, held_seen(HoldKind::Memory), &cfg(), at(5));
        assert_eq!(run.offline_since, None);
        let (run, _) = step(run, Seen::Tick, &cfg(), at(40));
        assert_eq!(run.state, RunState::Queued);
    }

    #[test]
    fn a_saved_run_with_no_hold_still_loads() {
        let run: Run = serde_json::from_str(r#"{"id":"r1","state":"queued"}"#).unwrap();
        assert_eq!(run.held, None);
    }

    #[test]
    fn a_second_try_queues_on_its_machine_so_the_gate_sees_it() {
        let mut run = at_step("Implement my tickets", "implement");
        run.slot = None;
        let (run, _) = step(
            run,
            Seen::Started {
                step: "implement".into(),
                result: Err("no room".into()),
            },
            &cfg(),
            at(5),
        );
        assert_eq!(
            (run.state, run.slot.as_deref()),
            (RunState::Queued, Some("hp"))
        );
    }

    fn at_approval() -> Run {
        let mut run = run_of("Implement my tickets");
        let def = run.definition.as_mut().unwrap();
        let mut look = Step {
            kind: StepKind::Wait {
                message: "Look before pushing".into(),
            },
            id: "look".into(),
            name: "Look".into(),
            ..def.step("push").unwrap().clone()
        };
        look.next.pass = "push".into();
        def.steps.push(look);
        let qa = def.steps.iter_mut().find(|s| s.id == "qa").unwrap();
        qa.next.pass = "look".into();
        run.place.machine = "hp".into();
        run.step = "implement".into();
        run.state = RunState::Queued;
        for id in ["implement", "review", "qa"] {
            assert_eq!(run.step, id);
            run.slot = Some("hp".into());
            let (next, _) = step(run, Seen::Admitted, &cfg(), at(1));
            run = step(next, ended(id, Outcome::Pass), &cfg(), at(2)).0;
        }
        assert_eq!(waiting(&run).0, WaitKind::WaitStep);
        run
    }

    #[test]
    fn follow_ups_go_back_to_the_writer_and_the_approval_waits_again() {
        let mut run = at_approval();
        assert_eq!(takes_more(&run).as_deref(), Some("implement"));
        let wanted = vec!["the old port".to_string()];
        let did;
        (run, did) = step(run, Seen::Also(wanted.clone()), &cfg(), at(3));
        assert_eq!(did, vec![]);
        assert_eq!(
            (run.step.as_str(), run.state),
            ("implement", RunState::Queued)
        );
        assert!(run.waiting.is_none());
        assert_eq!(run.steps["implement"].also, wanted);
        assert_eq!(takes_more(&run), None, "not while it works");
        for id in ["implement", "review", "qa"] {
            assert_eq!(run.step, id, "every check runs again");
            let (next, did) = step(run, Seen::Admitted, &cfg(), at(4));
            assert_eq!(did, agent(id));
            run = step(next, ended(id, Outcome::Pass), &cfg(), at(5)).0;
            assert_eq!(run.steps["implement"].also, Vec::<String>::new());
        }
        assert_eq!(waiting(&run).0, WaitKind::WaitStep);
        assert_eq!(run.steps["implement"].runs, 2);
    }

    #[test]
    fn only_an_approval_takes_follow_ups_and_only_with_a_step_that_writes() {
        let mut asks = at_approval();
        asks.waiting.as_mut().unwrap().kind = WaitKind::NeedsYou;
        assert_eq!(takes_more(&asks), None);
        let (same, did) = step(asks.clone(), Seen::Also(vec!["x".into()]), &cfg(), at(3));
        assert_eq!((same, did), (asks, vec![]));

        let mut reads = at_approval();
        for s in &mut reads.definition.as_mut().unwrap().steps {
            if let StepKind::Agent { read_only, .. } = &mut s.kind {
                *read_only = true;
            }
        }
        assert_eq!(takes_more(&reads), None);
        let (same, did) = step(reads.clone(), Seen::Also(vec!["x".into()]), &cfg(), at(3));
        assert_eq!((same, did), (reads, vec![]));
    }

    #[test]
    fn a_wait_step_continues_on_pass() {
        let mut run = run_of("Implement my tickets");
        let def = run.definition.as_mut().unwrap();
        let look = Step {
            kind: StepKind::Wait {
                message: "Look before pushing".into(),
            },
            id: "look".into(),
            name: "Look".into(),
            ..def.step("push").unwrap().clone()
        };
        let mut look = look;
        look.next.pass = "push".into();
        def.steps.push(look);
        def.steps
            .iter_mut()
            .find(|s| s.id == "qa")
            .unwrap()
            .next
            .pass = "look".into();
        run.step = "qa".into();
        run.state = RunState::Running;
        let (run, _) = step(run, ended("qa", Outcome::Pass), &cfg(), at(5));
        assert_eq!(
            waiting(&run),
            (
                WaitKind::WaitStep,
                "look".into(),
                "Look before pushing".into()
            )
        );
        let (run, did) = step(run, Seen::Continue(Outcome::Pass), &cfg(), at(6));
        assert_eq!(
            (run.step.as_str(), did),
            (
                "push",
                vec![Effect::Push {
                    step: "push".into()
                }]
            )
        );
    }

    #[test]
    fn drop_stops_the_sessions() {
        let run = at_step("Implement my tickets", "implement");
        let (run, did) = step(run, Seen::Drop, &cfg(), at(5));
        assert_eq!(
            (run.state, did),
            (RunState::Dropped, vec![Effect::StopSessions])
        );
    }
}
