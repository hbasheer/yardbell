use super::checks::{self, Read};
use super::definition::{Outcome, Step, StepKind, UpdateAction, Workspace};
use super::forge::{Draft, Forge};
use super::linear::Linear;
use super::plans::Plans;
use super::prompts::{self, TicketText};
use super::record::{
    Effect, Fate, PrRef, PullRef, Run, RunState, Seen, StepResult, StepState, TicketRef,
};
use super::tokens::{self, Tokens};
use super::watch::Heard;
use crate::config::{Approval, Config, Pipelines as Cfg};
use crate::dispatch::{By, ReviewOf, ReviewPin};
use crate::journal;
use crate::phone::Push;
use crate::secrets::Secrets;
use crate::snapshot::Activity;
use crate::state::{SessionView, StateView};
use crate::triggers::LINEAR_SECRET;
use crate::turns::Turn;
use crate::web::AppState;
use futures::future::BoxFuture;
use serde_json::{json, Value};
use std::sync::Arc;

// Everything a pipeline does outside its own records goes through here: the live one uses the
// server's state, Dispatch, Linear and the forges; tests use a fake that records each call.
pub trait World: Send + Sync {
    fn view(&self) -> StateView;
    fn machines(&self) -> Vec<String>;
    fn notes(&self, folder: &str) -> String;
    fn screen<'a>(&'a self, machine: &'a str, name: &'a str) -> BoxFuture<'a, Option<String>>;
    fn turn<'a>(&'a self, machine: &'a str, name: &'a str) -> BoxFuture<'a, Option<Turn>>;
    fn events(&self, conversation: &str) -> Vec<Value>;
    fn open_conversation(&self, title: &str) -> String;
    fn record(
        &self,
        conversation: &str,
        tool: &str,
        input: Value,
        review: Option<ReviewOf>,
        outcome: &Result<Value, String>,
        run_started: &str,
    );
    fn refused(&self, tool: &str, input: &Value) -> Option<String>;
    fn perform<'a>(&'a self, tool: &'a str, input: Value) -> BoxFuture<'a, Result<Value, String>>;
    fn review_plan(&self, machine: &str, name: &str) -> Result<(Value, ReviewOf), String>;
    fn ask<'a>(
        &'a self,
        conversation: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<String, String>>;
    fn ticket<'a>(
        &'a self,
        ticket: &'a TicketRef,
    ) -> BoxFuture<'a, Result<(TicketText, bool), String>>;
    fn move_ticket<'a>(
        &'a self,
        ticket: &'a TicketRef,
        state: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn fate<'a>(&'a self, run: &'a Run, what: &'a str) -> BoxFuture<'a, Fate>;
    fn open_draft<'a>(
        &'a self,
        run: &'a Run,
        path: &'a str,
    ) -> BoxFuture<'a, Result<PullRef, String>>;
    fn notify(&self, kind: Note, text: &str, run: &Run);
    fn connector_call_kind(
        &self,
        connector: &str,
        call: &str,
    ) -> Result<crate::connectors::CallKind, String>;
    fn call_connector<'a>(
        &'a self,
        connector: &'a str,
        call: &'a str,
        vars: crate::connectors::client::Vars,
    ) -> BoxFuture<'a, Result<Value, String>>;
    fn tool_schema_hash<'a>(
        &'a self,
        server: &'a str,
        tool: &'a str,
    ) -> BoxFuture<'a, Result<(String, String), crate::mcp_client::Failure>>;
    fn call_tool<'a>(
        &'a self,
        server: &'a str,
        tool: &'a str,
        arguments: Value,
    ) -> BoxFuture<'a, Result<crate::mcp_client::ToolReply, crate::mcp_client::Failure>>;
    fn run_command<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        command: &'a str,
        seconds: u64,
    ) -> BoxFuture<'a, Result<crate::worktrees::command::CommandRun, String>>;
    fn stop_command<'a>(&'a self, machine: &'a str, path: &'a str) -> BoxFuture<'a, ()>;
    fn written_result<'a>(
        &'a self,
        machine: &'a str,
        agent: &'a str,
        path: &'a str,
        marker: &'a str,
    ) -> BoxFuture<'a, Option<String>>;
    fn saves_result_file(&self, agent: &str, read_only: bool) -> bool;
    fn asks_deploy_steps(&self) -> bool {
        false
    }
    fn result_file<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Option<String>>;
    fn remove_result_files<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        names: &'a [String],
    ) -> BoxFuture<'a, Result<(), String>>;
    fn teardown<'a>(
        &'a self,
        machine: &'a str,
        repo: &'a str,
        path: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
    fn other_runs(&self, id: &str) -> Vec<Run>;
    fn read_pin<'a>(&'a self, machine: &'a str, path: &'a str) -> BoxFuture<'a, ReviewPin>;
    fn reports_tokens(&self, agent: &str) -> bool;
    fn plans(&self, now: &chrono::DateTime<chrono::Local>) -> Plans;
    fn installed_agents<'a>(&'a self, machine: &'a str) -> BoxFuture<'a, Vec<String>>;
    fn token_use<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        markers: &'a [String],
        pids: &'a [u32],
    ) -> BoxFuture<'a, Option<tokens::TranscriptRead>>;
    fn dispatch_tokens(&self, conversation: &str) -> Option<Tokens>;
    fn read_pull<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        branch: &'a str,
    ) -> BoxFuture<'a, Read>;
    fn pull_detail<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        branch: &'a str,
        pull: crate::pulls::Pull,
    ) -> BoxFuture<'a, crate::pulls::Pull>;
    fn pull_poll_seconds(&self) -> u64;
}

// What a phone notification from a pipeline is about, for the switches in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    Waiting,
    Finished,
}

impl Note {
    pub fn allowed(self, phone: &crate::config::PhoneNotifications) -> bool {
        match self {
            Note::Waiting => phone.pipeline_waiting,
            Note::Finished => phone.pipeline_finished,
        }
    }
}

pub fn run_link(base: &str, run: &Run) -> String {
    format!("{base}/pipeline?p={}&run={}", run.pipeline, run.id)
}

enum Halt {
    Refused(String),
    Failed(String),
}

// One step the way Dispatch's own run: put to the rules, carried out, and recorded in the run's
// conversation so its card shows there.
async fn run_step(world: &dyn World, run: &Run, tool: &str, input: Value) -> Result<Value, Halt> {
    if let Some(reason) = world.refused(tool, &input) {
        return Err(Halt::Refused(reason));
    }
    let out = world.perform(tool, input.clone()).await;
    world.record(&run.conversation, tool, input, None, &out, &run.started);
    out.map_err(Halt::Failed)
}

fn session<'a>(view: &'a StateView, name: &str) -> Option<&'a SessionView> {
    (!name.is_empty())
        .then(|| {
            view.sessions
                .iter()
                .find(|s| s.tmux.as_deref() == Some(name))
        })
        .flatten()
}

pub(crate) fn branch(run: &Run) -> String {
    match &run.subject.pr {
        Some(pr) if !pr.branch.is_empty() => pr.branch.clone(),
        _ => run.place.branch.clone(),
    }
}

// The folder the work is in: the first agent step that made a worktree.
fn work_path(run: &Run) -> Option<String> {
    run.def()
        .steps
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                StepKind::Agent {
                    workspace: Workspace::NewWorktree,
                    ..
                }
            )
        })
        .filter_map(|s| run.steps.get(&s.id).map(|st| st.path.clone()))
        .find(|p| !p.is_empty())
}

// Where the work is: the machine and folder of the first agent step that made a worktree.
pub(super) fn work_place(run: &Run) -> Option<(String, String)> {
    run.def()
        .steps
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                StepKind::Agent {
                    workspace: Workspace::NewWorktree,
                    ..
                }
            )
        })
        .filter_map(|s| run.steps.get(&s.id))
        .find(|st| !st.path.is_empty())
        .map(|st| (st.machine.clone(), st.path.clone()))
}

fn can_be_blocked(run: &Run) -> bool {
    !run.anyway
        && run.subject.pr.is_none()
        && run.subject.ticket.as_ref().is_some_and(|t| t.is_linear())
        && run.steps.values().all(|st| st.session.is_empty())
}

fn unsure(run: &Run, why: &str) -> Vec<Seen> {
    match can_be_blocked(run) && !why.is_empty() {
        true => vec![Seen::Unsure(why.to_string())],
        false => vec![],
    }
}

async fn ticket_text(world: &dyn World, cfg: &Cfg, run: &Run) -> Result<TicketText, Box<Seen>> {
    let Some(t) = &run.subject.ticket else {
        return Ok(TicketText::default());
    };
    match world.ticket(t).await {
        Ok((_, true)) => Err(Box::new(Seen::Closed("closed".into()))),
        Ok((text, false)) if cfg.hold_outside && !text.outside.is_empty() && !run.trusted => {
            Err(Box::new(Seen::Outside(format!(
                "{}: {} Read it in Linear, then start it anyway or drop the run.",
                run.subject.label(),
                text.outside
            ))))
        }
        Ok((text, false)) if can_be_blocked(run) && !text.blockers.is_empty() => {
            Err(Box::new(Seen::Blocked(text.blockers)))
        }
        Ok((text, false)) => Ok(text),
        // A pull request's ticket is only a name found in its branch or title, so one Linear
        // cannot read leaves the step without the ticket's text rather than stopping it.
        Err(_) if run.subject.pr.is_some() => Ok(TicketText::default()),
        Err(e) => Err(Box::new(Seen::Started {
            step: run.step.clone(),
            result: Err(e),
        })),
    }
}

async fn started(
    world: &dyn World,
    run: &Run,
    step: &str,
    tool: &str,
    mut input: Value,
) -> Vec<Seen> {
    input["name_tag"] = json!(run.tag());
    match run_step(world, run, tool, input).await {
        Ok(v) => {
            let field = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            let name = field("name");
            if name.is_empty() {
                return vec![Seen::Started {
                    step: step.into(),
                    result: Err(format!("{tool} did not say which session it started")),
                }];
            }
            let mut seen = Vec::new();
            if v["created"] == true {
                seen.push(Seen::WorktreeMade {
                    step: step.into(),
                    path: field("path"),
                    repo: field("repo"),
                });
            }
            seen.push(Seen::Started {
                step: step.into(),
                result: Ok((name, field("machine"), field("path"))),
            });
            seen
        }
        Err(Halt::Refused(reason)) => vec![Seen::Refused(reason)],
        Err(Halt::Failed(e)) => vec![Seen::Started {
            step: step.into(),
            result: Err(e),
        }],
    }
}

fn agent_of(step: &Step) -> Option<(&str, bool)> {
    match &step.kind {
        StepKind::Agent {
            agent, read_only, ..
        } => Some((agent, *read_only)),
        _ => None,
    }
}

fn saves_result(world: &dyn World, step: &Step) -> bool {
    agent_of(step).is_some_and(|(agent, read_only)| world.saves_result_file(agent, read_only))
}

fn asking_for_file(world: &dyn World, step: &Step, marker: &str, mut text: String) -> String {
    if saves_result(world, step) {
        text.push_str(&prompts::result_file_request(marker).unwrap_or_default());
    }
    text
}

// What a quiet session, or one that is gone, can still give: the first source that holds this
// step's result, or else the agent's last words. None while the agent works.
pub async fn listen(world: &dyn World, run: &Run, view: &StateView) -> Option<Heard> {
    let st = run.steps.get(&run.step).filter(|s| !s.session.is_empty())?;
    let shown = session(view, &st.session);
    let activity = shown.map(|s| s.activity);
    if run.state != RunState::Running || activity == Some(Activity::Active) {
        return None;
    }
    let (machine, path) = shown.map_or((&st.machine, &st.path), |s| (&s.machine, &s.path));
    if activity == Some(Activity::Blocked) {
        return Some(Heard {
            text: world.screen(machine, &st.session).await,
            ..Heard::default()
        });
    }
    if !view.machines.iter().any(|m| m.name == *machine && m.up) {
        return Some(Heard::default());
    }
    let marker = prompts::marker(run, &run.step);
    let holds = |text: &String| prompts::outcome(text, &marker).is_some();
    let turn = world.turn(machine, &st.session).await;
    let said = turn.as_ref().map(|t| t.text.clone());
    let mut text = said.clone().filter(holds);
    if text.is_none() {
        text = filed_result(world, run, machine, path, &marker).await;
    }
    let mut screen = None;
    if text.is_none() && shown.is_some() {
        screen = world.screen(machine, &st.session).await;
        text = screen.clone().filter(holds);
    }
    if text.is_none() {
        let chosen = run.def().step(&run.step).and_then(agent_of);
        let agent = match (shown, chosen) {
            (Some(s), _) => s.agent.as_str(),
            (None, Some((agent, _))) if !agent.is_empty() => agent,
            _ => &view.default_agent,
        };
        text = world.written_result(machine, agent, path, &marker).await;
    }
    Some(Heard {
        text: text.or(said.filter(|t| !t.trim().is_empty())).or(screen),
        turn,
        quiet: None,
    })
}

// This try's saved result, when its agent was asked for one and it holds up.
pub async fn filed_result(
    world: &dyn World,
    run: &Run,
    machine: &str,
    path: &str,
    marker: &str,
) -> Option<String> {
    let step = run.def().step(&run.step)?;
    if !saves_result(world, step) {
        return None;
    }
    let name = prompts::result_file_name(marker)?;
    let raw = world.result_file(machine, path, name).await?;
    prompts::filed_result(&raw, marker)
}

// Every file this run's agents were asked to save, by the folder each is in. The names hold the
// run's tag and try, so they are this run's alone whoever else works in the folder.
fn result_files(world: &dyn World, run: &Run) -> Vec<((String, String), Vec<String>)> {
    let mut found: std::collections::BTreeMap<(String, String), Vec<String>> = Default::default();
    for step in run.def().steps.iter().filter(|s| saves_result(world, s)) {
        let Some(st) = run.steps.get(&step.id).filter(|st| !st.path.is_empty()) else {
            continue;
        };
        let names = (1..=st.runs)
            .map(|attempt| prompts::marker_of_try(run, &step.id, attempt))
            .filter(|m| prompts::result_file_name(m).is_some());
        found
            .entry((st.machine.clone(), st.path.clone()))
            .or_default()
            .extend(names);
    }
    found.into_iter().filter(|(_, n)| !n.is_empty()).collect()
}

// The session this step can type into instead of starting one: the run's newest live session on
// the same machine, with the same agent and the same read-only setting, which cannot change in a
// running agent. A reviewer run again never reuses its own, unless it only waited.
fn shared_session(run: &Run, view: &StateView, step: &Step, machine: &str) -> Option<StepState> {
    let wanted = agent_of(step)?;
    let def = run.def();
    run.steps
        .iter()
        .filter(|(id, st)| {
            st.machine == machine
                && session(view, &st.session).is_some()
                && !(wanted.1 && **id == step.id && st.resumed.is_empty())
                && def.step(id).and_then(agent_of) == Some(wanted)
        })
        .map(|(_, st)| st)
        .max_by_key(|st| st.started.clone())
        .cloned()
}

// Sessions of a live run that nothing needs any more: everything but the current step's and the
// newest writer's, which later steps type into. A wait for CI can last hours, so it keeps none, and
// the step after it starts a new session in the run's folder.
pub fn needless_sessions(run: &Run, view: &StateView) -> Vec<(String, String)> {
    let def = run.def();
    let watching = def
        .step(&run.step)
        .is_some_and(|s| matches!(s.kind, StepKind::Checks { .. }));
    let current = run
        .steps
        .get(&run.step)
        .filter(|_| !watching)
        .map(|s| s.session.as_str())
        .unwrap_or_default();
    let writer = run
        .steps
        .iter()
        .filter(|(id, st)| {
            !watching
                && !st.session.is_empty()
                && def
                    .step(id)
                    .and_then(agent_of)
                    .is_some_and(|(_, read_only)| !read_only)
        })
        .max_by_key(|(_, st)| st.started.clone())
        .map(|(_, st)| st.session.as_str())
        .unwrap_or_default();
    let mut out: Vec<(String, String)> = run
        .steps
        .values()
        .filter(|st| st.session != current && st.session != writer)
        .filter_map(|st| {
            session(view, &st.session)
                .filter(|s| !s.stale)
                .map(|s| (s.machine.clone(), st.session.clone()))
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn folder_on(run: &Run, machine: &str) -> Option<String> {
    run.steps
        .values()
        .filter(|st| st.machine == machine && !st.path.is_empty())
        .max_by_key(|st| st.started.clone())
        .map(|st| st.path.clone())
}

// The folder a step will work in, when it is known before the step starts.
fn folder_before_start(run: &Run, step: &Step, machine: &str) -> Option<String> {
    let StepKind::Agent { workspace, .. } = &step.kind else {
        return None;
    };
    let path = match workspace {
        Workspace::NewWorktree => folder_on(run, machine)?,
        Workspace::SameAs { step: other } => run.steps.get(other)?.path.clone(),
        Workspace::Copy { from } => {
            let theirs = run.steps.get(from)?;
            if theirs.machine != machine {
                return None;
            }
            theirs.path.clone()
        }
    };
    (!path.is_empty()).then_some(path)
}

fn nothing_new(run: &Run, step: &Step, pin: &ReviewPin) -> String {
    let before = run
        .history
        .iter()
        .rev()
        .find(|e| e.step != step.id)
        .and_then(|e| run.def().step(&e.step))
        .map_or_else(|| "The last step".to_string(), |s| s.name.clone());
    let said = run
        .steps
        .get(&step.id)
        .and_then(|s| s.outcome)
        .map_or("finished", |o| o.word());
    format!(
        "{before} made no new commit and changed no files, so {} has nothing new to read. It {said} on {}.",
        step.name,
        pin.words()
    )
}

// A read-only step reached again on the code its last result was about stops here: a second read
// of the same code could only repeat itself or flip by chance, and passing on the old verdict
// would hide that the fix did nothing. The person decides. A second try after no result is
// the same run of the step, so it keeps the pin it has.
async fn agent(world: &dyn World, cfg: &Cfg, run: &Run, step: &Step) -> Vec<Seen> {
    if !agent_of(step).is_some_and(|(_, read_only)| read_only) || run.retried {
        return start_agent(world, cfg, run, step).await;
    }
    let state = run.steps.get(&step.id).cloned().unwrap_or_default();
    let before = match folder_before_start(run, step, &state.machine) {
        Some(path) => Some(world.read_pin(&state.machine, &path).await),
        None => None,
    };
    if let Some(pin) = before.as_ref().filter(|_| !state.again) {
        if state.judged.as_ref().is_some_and(|j| j.same_code(pin)) {
            return vec![Seen::Unchanged {
                step: step.id.clone(),
                reason: nothing_new(run, step, pin),
            }];
        }
    }
    let started_seen = start_agent(world, cfg, run, step).await;
    let pin = match before {
        Some(pin) => Some(pin),
        None => {
            let place = started_seen.iter().find_map(|seen| match seen {
                Seen::Started {
                    result: Ok((_, machine, path)),
                    ..
                } => Some((machine.as_str(), path.as_str())),
                _ => None,
            });
            match place {
                Some((machine, path)) => Some(world.read_pin(machine, path).await),
                None => None,
            }
        }
    };
    pin.map(|pin| Seen::Pinned {
        step: step.id.clone(),
        pin,
    })
    .into_iter()
    .chain(started_seen)
    .collect()
}

async fn start_agent(world: &dyn World, cfg: &Cfg, run: &Run, step: &Step) -> Vec<Seen> {
    let text = match ticket_text(world, cfg, run).await {
        Ok(t) => t,
        Err(seen) => return vec![*seen],
    };
    let mut seen = unsure(run, &text.unsure);
    seen.extend(start_with(world, cfg, run, step, &text).await);
    seen
}

async fn start_with(
    world: &dyn World,
    cfg: &Cfg,
    run: &Run,
    step: &Step,
    text: &TicketText,
) -> Vec<Seen> {
    let StepKind::Agent {
        agent,
        workspace,
        read_only,
        ..
    } = &step.kind
    else {
        return vec![];
    };
    let state = run.steps.get(&step.id).cloned().unwrap_or_default();
    let notes = cfg
        .qa_notes
        .get(&run.place.folder)
        .cloned()
        .unwrap_or_else(|| world.notes(&run.place.folder));
    let answer = Some(state.answer.as_str()).filter(|a| !a.is_empty());
    let marker = prompts::marker(run, &step.id);
    let asks = world.asks_deploy_steps();
    let task = prompts::agent(run, step, text, answer, &notes, asks);
    let prompt = asking_for_file(world, step, &marker, task);
    let reminder = || prompts::result_reminder(&marker, asks && !read_only);
    let view = world.view();
    let machine = state.machine.clone();
    if let Some(shared) = shared_session(run, &view, step, &machine) {
        let live = session(&view, &shared.session);
        let live_machine = live.map_or_else(|| machine.clone(), |s| s.machine.clone());
        // Typing into an agent that is asking or working would answer its question or land in
        // its turn. The step takes the session now: the watcher asks the person, and once the
        // agent is quiet, the step types its task.
        if live.is_some_and(|s| s.activity != crate::snapshot::Activity::Idle) {
            return vec![Seen::Busy {
                step: step.id.clone(),
                at: (shared.session, live_machine, shared.path),
            }];
        }
        let has_its_task = run.retried && state.typed && shared.session == state.session;
        let text = match has_its_task {
            true => asking_for_file(world, step, &marker, reminder()),
            false => prompt,
        };
        let input = json!({ "machine": live_machine, "name": shared.session, "text": text });
        return match run_step(world, run, "send_to_session", input).await {
            Ok(_) => vec![Seen::Started {
                step: step.id.clone(),
                result: Ok((shared.session, live_machine, shared.path)),
            }],
            Err(Halt::Refused(reason)) => vec![Seen::Refused(reason)],
            Err(Halt::Failed(e)) => vec![Seen::Sent(Err(e))],
        };
    }
    // A reviewer run again starts afresh, so it reads the code rather than its earlier opinion.
    if *read_only {
        if let Some(old) = session(&view, &state.session) {
            // A second try comes from the watcher finding no result, and the reviewer may well
            // have one that never showed. A person's Retry clears `retried` and starts afresh.
            if run.retried {
                if old.activity != crate::snapshot::Activity::Idle {
                    return vec![Seen::Busy {
                        step: step.id.clone(),
                        at: (state.session, old.machine.clone(), state.path),
                    }];
                }
                let text = asking_for_file(world, step, &marker, reminder());
                let input = json!({ "machine": old.machine, "name": state.session, "text": text });
                return match run_step(world, run, "send_to_session", input).await {
                    Ok(_) => vec![Seen::Sent(Ok(()))],
                    Err(Halt::Refused(reason)) => vec![Seen::Refused(reason)],
                    Err(Halt::Failed(e)) => vec![Seen::Sent(Err(e))],
                };
            }
            let input = json!({ "machine": old.machine, "name": state.session });
            let _ = world.perform("stop_session", input).await;
        }
    }
    let mut input = match workspace {
        // The run's folder outlives a session that died, so its work is picked up there.
        Workspace::NewWorktree if folder_on(run, &machine).is_some() => {
            let path = folder_on(run, &machine).unwrap_or_default();
            json!({ "machine": machine, "path": path, "prompt": prompt, "read_only": read_only, "wait": true })
        }
        Workspace::NewWorktree => {
            let wanted = branch(run);
            json!({
                "machine": machine,
                "folder": run.place.folder,
                "branch": wanted,
                "new_branch": run.subject.pr.is_none(),
                "prompt": prompt,
                "read_only": read_only,
                "wait": true,
            })
        }
        Workspace::SameAs { step: other } => {
            let path = run
                .steps
                .get(other)
                .map(|s| s.path.clone())
                .unwrap_or_default();
            json!({ "machine": machine, "path": path, "prompt": prompt, "read_only": read_only, "wait": true })
        }
        Workspace::Copy { from } => {
            let theirs = run.steps.get(from).cloned().unwrap_or_default();
            if theirs.machine == machine {
                json!({ "machine": machine, "path": theirs.path, "prompt": prompt, "read_only": read_only, "wait": true })
            } else {
                let input = json!({
                    "machine": theirs.machine,
                    "name": theirs.session,
                    "to": machine,
                    "task": prompt,
                    "stop_original": false,
                    "read_only": read_only,
                    "path": theirs.path,
                    "agent": agent,
                });
                return started(world, run, &step.id, "move_session", input).await;
            }
        }
    };
    if !agent.is_empty() {
        input["agent"] = json!(agent);
    }
    started(world, run, &step.id, "start_session", input).await
}

async fn closed(world: &dyn World, run: &Run) -> bool {
    match &run.subject.ticket {
        Some(t) => matches!(world.ticket(t).await, Ok((_, true))),
        None => false,
    }
}

pub const WEBHOOK_SOURCE: &str = "webhook";
const CALL_REPORT_MAX: usize = 4000;
const TOOL_REPORT_MAX: usize = 20_000;
const TOOL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn call_vars(
    run: &Run,
    params: &std::collections::BTreeMap<String, String>,
) -> Result<crate::connectors::client::Vars, String> {
    let ticket = run.subject.ticket.clone().unwrap_or_default();
    let mut vars = ticket.vars();
    vars.0.extend(
        [
            ("item_id", ticket.item_id),
            ("ticket", ticket.id),
            ("title", ticket.title),
            ("url", ticket.url),
            ("branch", branch(run)),
            ("report", prompts::last_report(run)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v)),
    );
    for (name, text) in params {
        let value = crate::connectors::client::render_text(text, &vars)?;
        vars.0.insert(name.clone(), value);
    }
    Ok(vars)
}

async fn call_step(
    world: &dyn World,
    run: &Run,
    connector: &str,
    call: &str,
    params: &std::collections::BTreeMap<String, String>,
) -> Seen {
    let kind = match world.connector_call_kind(connector, call) {
        Ok(kind) => kind,
        Err(reason) => return Seen::Refused(reason),
    };
    let input = json!({ "connector": connector, "call": call, "params": params });
    if kind == crate::connectors::CallKind::Change {
        if let Some(reason) = world.refused("call_connector", &input) {
            return Seen::Refused(reason);
        }
    }
    let vars = match call_vars(run, params) {
        Ok(vars) => vars,
        Err(e) => return Seen::Called(Err(e)),
    };
    let out = world.call_connector(connector, call, vars).await;
    world.record(
        &run.conversation,
        "call_connector",
        input,
        None,
        &out,
        &run.started,
    );
    Seen::Called(out.map(|value| {
        match value {
            Value::Null => format!("{connector} {call}: done"),
            value => serde_json::to_string_pretty(&value)
                .unwrap_or_default()
                .chars()
                .take(CALL_REPORT_MAX)
                .collect(),
        }
    }))
}

fn filled(value: &Value, vars: &crate::connectors::client::Vars) -> Result<Value, String> {
    Ok(match value {
        Value::String(text) => Value::String(crate::connectors::client::render_text(text, vars)?),
        Value::Array(list) => Value::Array(
            list.iter()
                .map(|v| filled(v, vars))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| filled(v, vars).map(|v| (k.clone(), v)))
                .collect::<Result<_, String>>()?,
        ),
        other => other.clone(),
    })
}

fn capped(text: &str) -> String {
    text.chars().take(TOOL_REPORT_MAX).collect()
}

fn tool_failure(server: &str, failure: crate::mcp_client::Failure) -> Seen {
    use crate::mcp_client::Failure;
    match failure {
        Failure::NeedsSignIn(_) => Seen::Refused(format!(
            "{server}: sign in again under Settings, Connections"
        )),
        Failure::NeedsScope(challenge) => Seen::Refused(format!(
            "{server} wants more access ({}). Sign in again under Settings, Connections",
            challenge.scope.as_deref().unwrap_or("no scope named")
        )),
        Failure::NotAllowed(reason) => Seen::Refused(reason),
        Failure::Other(reason) => Seen::ToolDone(Err(capped(&reason))),
    }
}

struct ToolCall<'a> {
    server: &'a str,
    tool: &'a str,
    arguments: &'a Value,
    call_kind: crate::connectors::CallKind,
    schema_hash: &'a str,
}

async fn tool_step(world: &dyn World, run: &Run, call: ToolCall<'_>) -> Seen {
    let ToolCall {
        server,
        tool,
        arguments,
        call_kind,
        schema_hash,
    } = call;
    let input = json!({ "server": server, "tool": tool, "arguments": arguments });
    if call_kind == crate::connectors::CallKind::Change {
        if let Some(reason) = world.refused("call_tool", &input) {
            return Seen::Refused(reason);
        }
    }
    let (hash, shown) = match world.tool_schema_hash(server, tool).await {
        Ok(now) => now,
        Err(failure) => return tool_failure(server, failure),
    };
    if hash != schema_hash {
        let reason = if schema_hash.is_empty() {
            format!("{server} {tool} has not been accepted yet. Read what it does, then accept it")
        } else {
            format!("{server} changed {tool} since this step was saved. Read it, then accept it")
        };
        return Seen::ToolChanged {
            hash,
            reason,
            shown,
        };
    }
    let vars = match call_vars(run, &Default::default()) {
        Ok(vars) => vars,
        Err(e) => return Seen::ToolDone(Err(e)),
    };
    let arguments = match filled(arguments, &vars) {
        Ok(arguments) => arguments,
        Err(e) => return Seen::ToolDone(Err(e)),
    };
    let out = world.call_tool(server, tool, arguments).await;
    let recorded = match &out {
        Ok(reply) if reply.is_error => Err(capped(&reply.text)),
        Ok(reply) => Ok(json!(capped(&reply.text))),
        Err(_) => Err("the call did not finish".to_string()),
    };
    world.record(
        &run.conversation,
        "call_tool",
        input,
        None,
        &recorded,
        &run.started,
    );
    match out {
        Ok(reply) if reply.is_error => Seen::ToolDone(Err(capped(&reply.text))),
        Ok(reply) => Seen::ToolDone(Ok(capped(&reply.text))),
        Err(failure) => tool_failure(server, failure),
    }
}

fn blind_to(world: &dyn World, step: &Step) -> Option<Seen> {
    let (agent, _) = agent_of(step)?;
    (!world.reports_tokens(agent)).then(|| Seen::TokenBlind {
        step: step.id.clone(),
        why: tokens::blind_why(step, agent),
    })
}

fn command_report(
    command: &str,
    minutes: u64,
    done: &crate::worktrees::command::CommandRun,
) -> String {
    let label: String = command
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect();
    let said = match (done.timed_out, done.exit) {
        (true, _) => format!("Stopped after {} min, its time limit: {label}", minutes),
        (false, Some(0)) => format!("Passed: {label}"),
        (false, Some(code)) => format!("Failed with exit code {code}: {label}"),
        (false, None) => format!("Ended without an exit code: {label}"),
    };
    match done.output.trim() {
        "" => said,
        output => format!("{said}\n\n{output}"),
    }
}

async fn command_step(
    world: &dyn World,
    run: &Run,
    step: &Step,
    command: &str,
    approved: &str,
) -> Seen {
    let Some((machine, path)) = work_place(run) else {
        return Seen::Refused(format!(
            "no step made a worktree, so {} has no folder to run in",
            step.name
        ));
    };
    let input = json!({
        "machine": machine, "path": path, "folder": run.place.folder, "command": command,
    });
    if let Some(reason) = world.refused("run_command", &input) {
        return Seen::Refused(reason);
    }
    if command != approved {
        return Seen::ToolChanged {
            hash: String::new(),
            reason: format!(
                "{} runs a command nobody has approved in this form. Read it, then accept it",
                step.name
            ),
            shown: command.to_string(),
        };
    }
    let minutes = step.minutes.unwrap_or(super::definition::COMMAND_MINUTES);
    let done = world
        .run_command(&machine, &path, command, minutes * 60)
        .await;
    let (recorded, seen) = match done {
        Ok(done) => {
            let report = command_report(command, minutes, &done);
            if done.exit == Some(0) && !done.timed_out {
                (Ok(json!(report)), Seen::CommandDone(Ok(report)))
            } else {
                (Err(report.clone()), Seen::CommandDone(Err(report)))
            }
        }
        Err(e) => (
            Err(e.clone()),
            Seen::Started {
                step: step.id.clone(),
                result: Err(e),
            },
        ),
    };
    world.record(
        &run.conversation,
        "run_command",
        input,
        None,
        &recorded,
        &run.started,
    );
    seen
}

async fn look(world: &dyn World, cfg: &Cfg, run: &Run, step: &str) -> Vec<Seen> {
    if run.is_blocked() {
        match ticket_text(world, cfg, run).await {
            Ok(text) if text.unsure.is_empty() => return vec![Seen::Unblocked],
            Err(seen) if !matches!(*seen, Seen::Started { .. }) => return vec![*seen],
            _ => {}
        }
    }
    let waits = run.pause().cloned().unwrap_or_default();
    let mut found = Vec::new();
    for what in waits.refs.iter().filter(|r| !waits.done.contains(r)) {
        found.push((what.clone(), world.fate(run, what).await));
    }
    vec![Seen::Looked {
        step: step.to_string(),
        found,
    }]
}

// Planning and an agent's start read the run's ticket themselves.
fn begins_without_the_ticket(run: &Run, effect: &Effect) -> bool {
    let works = matches!(
        effect,
        Effect::Push { .. }
            | Effect::Checks { .. }
            | Effect::Linear { .. }
            | Effect::Report { .. }
            | Effect::Call { .. }
            | Effect::Tool { .. }
            | Effect::Command { .. }
    );
    let entered = run.history.iter().filter(|e| !e.step.is_empty());
    works && entered.count() == 1 && can_be_blocked(run)
}

pub async fn act(world: &dyn World, cfg: &Cfg, run: &Run, effect: &Effect) -> Vec<Seen> {
    let mut seen = Vec::new();
    if begins_without_the_ticket(run, effect) {
        match ticket_text(world, cfg, run).await.map_err(|seen| *seen) {
            Err(Seen::Blocked(by)) => return vec![Seen::Blocked(by)],
            Err(Seen::Started { result: Err(e), .. }) => seen = unsure(run, &e),
            Ok(text) => seen = unsure(run, &text.unsure),
            Err(_) => {}
        }
    }
    seen.extend(carry_out(world, cfg, run, effect).await);
    seen
}

async fn carry_out(world: &dyn World, cfg: &Cfg, run: &Run, effect: &Effect) -> Vec<Seen> {
    let step_of = |id: &str| run.def().step(id).cloned();
    match effect {
        Effect::Plan { step } => {
            let text = match ticket_text(world, cfg, run).await.map_err(|seen| *seen) {
                Ok(t) => t,
                Err(Seen::Started { result: Err(e), .. }) => TicketText {
                    unsure: e,
                    ..TicketText::default()
                },
                Err(seen) => return vec![seen],
            };
            let mut seen = unsure(run, &text.unsure);
            let mut machines = match step_of(step).map(|s| s.kind) {
                Some(StepKind::Plan { machines }) => machines,
                _ => vec![],
            };
            if machines.is_empty() {
                machines = world.machines();
            }
            let before = world.dispatch_tokens(&run.conversation);
            let reply = world
                .ask(&run.conversation, &prompts::plan(run, &text, &machines))
                .await;
            seen.extend([
                tokens::after_turn(world, run, step, before),
                Seen::Planned(reply.and_then(|t| prompts::parse_plan(&t, &machines, run))),
            ]);
            seen
        }
        Effect::Agent { step } => match step_of(step) {
            Some(s) => {
                let Some(blind) = blind_to(world, &s) else {
                    return agent(world, cfg, run, &s).await;
                };
                let mut seen = vec![blind];
                if run.tokens.limit.is_none() || run.tokens.go_on_unknown {
                    seen.extend(agent(world, cfg, run, &s).await);
                }
                seen
            }
            None => vec![],
        },
        Effect::Answer { step, text } => {
            let st = run.steps.get(step).cloned().unwrap_or_default();
            let input = json!({ "machine": st.machine, "name": st.session, "text": text });
            match run_step(world, run, "send_to_session", input).await {
                Ok(_) => vec![Seen::Sent(Ok(()))],
                Err(Halt::Refused(reason)) => vec![Seen::Refused(reason)],
                Err(Halt::Failed(e)) => vec![Seen::Sent(Err(e))],
            }
        }
        Effect::Push { .. } => {
            if closed(world, run).await {
                return vec![Seen::Closed("closed".into())];
            }
            let Some(path) = work_path(run) else {
                return vec![Seen::Pushed(Err(
                    "no step made a worktree, so there is no branch to push".into(),
                ))];
            };
            let input =
                json!({ "machine": run.place.machine, "path": path, "branch": branch(run) });
            match run_step(world, run, "push_branch", input).await {
                Ok(_) => vec![Seen::Pushed(Ok(()))],
                Err(Halt::Refused(e) | Halt::Failed(e)) => vec![Seen::Pushed(Err(e))],
            }
        }
        Effect::OpenPull { .. } => match work_path(run) {
            Some(path) => vec![Seen::Opened(world.open_draft(run, &path).await)],
            None => vec![Seen::Opened(Err("no step made a worktree".into()))],
        },
        Effect::Checks { step } => {
            let every_seconds = world.pull_poll_seconds();
            let Some(path) = work_path(run) else {
                let read = Read::Blocked("no step made a worktree to read the branch from".into());
                return vec![Seen::ChecksRead {
                    step: step.clone(),
                    read,
                    every_seconds,
                }];
            };
            let (machine, wanted) = (&run.place.machine, branch(run));
            let read = match world.read_pull(machine, &path, &wanted).await {
                Read::Found(pull) => {
                    let watch = run.steps.get(step).map(|s| s.watch.clone());
                    let approval = matches!(
                        step_of(step).map(|s| s.kind),
                        Some(StepKind::Checks {
                            require_approval: true
                        })
                    );
                    if checks::wants_detail(&watch.unwrap_or_default(), &pull, approval) {
                        let pull = world.pull_detail(machine, &path, &wanted, *pull).await;
                        Read::Found(Box::new(pull))
                    } else {
                        Read::Found(pull)
                    }
                }
                other => other,
            };
            vec![Seen::ChecksRead {
                step: step.clone(),
                read,
                every_seconds,
            }]
        }
        Effect::Linear { step } => {
            let Some(StepKind::Update { action, state }) = step_of(step).map(|s| s.kind) else {
                return vec![];
            };
            let Some(ticket) = &run.subject.ticket else {
                return vec![Seen::Linear(Err("this run has no ticket to update".into()))];
            };
            if ticket.source == WEBHOOK_SOURCE {
                return vec![Seen::Linear(Err(
                    "this item came from a webhook, so there is nowhere to update it".into(),
                ))];
            }
            if ticket.source == crate::todos::SOURCE {
                let said = format!(
                    "{} is a To do item; there is nothing in Linear to update.",
                    ticket.id
                );
                return vec![Seen::Ended {
                    step: step.clone(),
                    result: StepResult::new(Outcome::Pass, said),
                }];
            }
            if !ticket.is_linear() {
                let (call, value) = match action {
                    UpdateAction::Move => ("move", state),
                    UpdateAction::Comment => ("comment", "{{report}}".to_string()),
                };
                let params = std::collections::BTreeMap::from([("value".to_string(), value)]);
                return vec![call_step(world, run, &ticket.source, call, &params).await];
            }
            match action {
                UpdateAction::Move => {
                    vec![Seen::Linear(world.move_ticket(ticket, &state).await)]
                }
                UpdateAction::Comment => vec![Seen::Ended {
                    step: step.clone(),
                    result: StepResult::new(Outcome::Pass, comment(run)),
                }],
            }
        }
        Effect::Call { step } => match step_of(step).map(|s| s.kind) {
            Some(StepKind::Call {
                connector,
                call,
                params,
            }) => vec![call_step(world, run, &connector, &call, &params).await],
            _ => vec![],
        },
        Effect::Tool { step } => match step_of(step).map(|s| s.kind) {
            Some(StepKind::Tool {
                server,
                tool,
                arguments,
                call_kind,
                schema_hash,
            }) => {
                let call = ToolCall {
                    server: &server,
                    tool: &tool,
                    arguments: &arguments,
                    call_kind,
                    schema_hash: &schema_hash,
                };
                vec![tool_step(world, run, call).await]
            }
            _ => vec![],
        },
        Effect::Command { step } => match step_of(step) {
            Some(s) => match &s.kind {
                StepKind::Command { command, approved } => {
                    vec![command_step(world, run, &s, command, approved).await]
                }
                _ => vec![],
            },
            None => vec![],
        },
        Effect::Report { step } => {
            let before = world.dispatch_tokens(&run.conversation);
            let reply = world.ask(&run.conversation, &prompts::report(run)).await;
            let used = tokens::after_turn(world, run, step, before);
            let written = reply.and_then(|t| prompts::parse_report(&t));
            let line = written
                .as_ref()
                .ok()
                .and_then(|t| t.lines().next())
                .unwrap_or("its report could not be written");
            world.notify(
                Note::Finished,
                &format!("{}: {line}", run.subject.label()),
                run,
            );
            vec![used, Seen::Reported(written)]
        }
        Effect::Look { step } => look(world, cfg, run, step).await,
        Effect::Notify { text } => {
            world.notify(Note::Waiting, text, run);
            vec![]
        }
        Effect::StopSessions => {
            let view = world.view();
            let mut live: Vec<(&str, &str)> = run
                .steps
                .values()
                .filter_map(|st| {
                    session(&view, &st.session).map(|s| (s.machine.as_str(), st.session.as_str()))
                })
                .collect();
            live.sort_unstable();
            live.dedup();
            let mut problems = Vec::new();
            for (machine, name) in &live {
                let input = json!({ "machine": machine, "name": name });
                if let Err(e) = world.perform("stop_session", input).await {
                    problems.push(format!("{name} on {machine} did not stop: {e}"));
                }
            }
            for ((machine, path), names) in result_files(world, run) {
                if let Err(e) = world.remove_result_files(&machine, &path, &names).await {
                    problems.push(format!("Result files stayed in {path}: {e}"));
                }
            }
            let mut places: Vec<(&str, &str, &str)> = run
                .steps
                .values()
                .filter(|st| !st.made.is_empty())
                .map(|st| (st.machine.as_str(), st.made.as_str(), st.repo.as_str()))
                .collect();
            places.sort_unstable();
            places.dedup();
            let others = world.other_runs(&run.id);
            for (machine, path, repo) in places {
                let inside = format!("{path}/");
                let someone = view.sessions.iter().find(|s| {
                    s.machine == machine
                        && (s.path == path || s.path.starts_with(&inside))
                        && !live
                            .iter()
                            .any(|(_, name)| s.tmux.as_deref() == Some(*name))
                });
                if let Some(s) = someone {
                    let who = s.tmux.as_deref().unwrap_or(&s.agent);
                    problems.push(format!("Teardown skipped in {path}: {who} works there"));
                } else if others.iter().any(|r| {
                    r.state.active()
                        && r.steps
                            .values()
                            .any(|st| st.machine == machine && st.path == path)
                }) {
                    problems.push(format!(
                        "Teardown skipped in {path}: another run still uses it"
                    ));
                } else if let Err(e) = world.teardown(machine, repo, path).await {
                    problems.push(format!("Teardown failed: {e}"));
                }
            }
            vec![Seen::TornDown(
                (!problems.is_empty()).then(|| problems.join("; ")),
            )]
        }
    }
}

// A comment for the person to post on the ticket: what each step found, in order.
fn comment(run: &Run) -> String {
    let mut lines = vec![format!("{} ran on this ticket:", run.pipeline_name)];
    for e in run.history.iter().filter(|e| e.outcome.is_some()) {
        if let (Some(step), Some(st)) = (run.def().step(&e.step), run.steps.get(&e.step)) {
            let said = st.report.lines().next().unwrap_or("");
            lines.push(format!("- {}: {said}", step.name));
        }
    }
    if let Some(p) = &run.pull {
        lines.push(format!("Draft: {}", p.url));
    }
    lines.join("\n")
}

// Lists a connector for a trigger, and keeps what it found for Settings to show.
// Calls a tool on one of Settings' servers, with its sign-in, as a connector over MCP needs.
pub struct AppTools {
    settings: Arc<crate::settings::Settings>,
    pipelines: Arc<super::Pipelines>,
}

impl AppTools {
    pub fn of(app: &AppState) -> Arc<dyn crate::connectors::ToolCaller> {
        Arc::new(AppTools {
            settings: app.settings.clone(),
            pipelines: app.pipelines.clone(),
        })
    }
}

impl crate::connectors::ToolCaller for AppTools {
    fn call<'a>(
        &'a self,
        server: &'a str,
        tool: &'a str,
        arguments: Value,
    ) -> BoxFuture<'a, Result<crate::mcp_client::ToolReply, crate::mcp_client::Failure>> {
        Box::pin(async move {
            use crate::mcp_client::Failure;
            let cfg = self.settings.load().map_err(Failure::Other)?;
            let secrets = self.settings.secrets().map_err(Failure::Other)?;
            let found = cfg
                .mcp_servers
                .iter()
                .find(|s| s.name == server)
                .ok_or_else(|| {
                    Failure::NotAllowed(format!("{server} is not in Settings, Connections"))
                })?;
            let saved = secrets.values().map(|(_, v)| v.to_string()).collect();
            let mut client = crate::mcp_client::client_for(
                found,
                &cfg,
                &secrets,
                self.pipelines.mcp_auth(),
                &self.settings,
                saved,
                TOOL_TIMEOUT,
            )
            .await?;
            let auth = self.pipelines.mcp_auth();
            crate::mcp_client::noting_refusal(client.connect().await, found, auth, &self.settings)
                .await?;
            let reply = client.call_tool(tool, arguments).await;
            client.close().await;
            crate::mcp_client::noting_refusal(reply, found, auth, &self.settings).await
        })
    }
}

pub struct ConfigFeed<'a> {
    pub connectors: &'a [crate::connectors::Connector],
    pub secrets: &'a Result<Secrets, String>,
    pub saved: Vec<String>,
    pub tools: Option<Arc<dyn crate::connectors::ToolCaller>>,
    pub health: &'a crate::connectors::Health,
}

pub fn status_of(found: &Result<crate::connectors::Listed, String>) -> crate::connectors::Status {
    let (ok, message) = match found {
        Ok(listed) => {
            let mut said = format!("{} items", listed.items.len());
            if !listed.skipped.is_empty() {
                said = format!(
                    "{said}, {} skipped: {}",
                    listed.skipped.len(),
                    listed.skipped[0]
                );
            }
            if let Some(cut) = &listed.cut_off {
                said = format!("{said}; {cut}");
            }
            (true, said)
        }
        Err(e) => (false, e.clone()),
    };
    crate::connectors::Status {
        ok,
        at: chrono::Local::now().to_rfc3339(),
        message,
    }
}

impl super::triggers::ConnectorFeed for ConfigFeed<'_> {
    fn list<'a>(
        &'a self,
        id: &'a str,
        params: &'a std::collections::BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<crate::connectors::Listed, String>> {
        Box::pin(async move {
            let found = match crate::connectors::client_for(
                self.connectors,
                id,
                self.secrets,
                self.saved.clone(),
                self.tools.clone(),
            ) {
                Ok(client) => {
                    client
                        .list(&crate::connectors::client::Vars(params.clone()))
                        .await
                }
                Err(e) => Err(e),
            };
            self.health.set(id, status_of(&found));
            found
        })
    }
}

// The pipelines' view of the running server, built afresh each round with that round's config.
pub struct Live {
    app: Arc<AppState>,
    cfg: Config,
    secrets: Result<Secrets, String>,
    linear: Arc<Linear>,
    forge: Arc<Forge>,
}

impl Live {
    pub fn new(app: Arc<AppState>, cfg: Config, linear: Arc<Linear>, forge: Arc<Forge>) -> Live {
        let secrets = Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
        Live {
            app,
            cfg,
            secrets,
            linear,
            forge,
        }
    }

    fn key(&self) -> Result<&str, String> {
        let secrets = self.secrets.as_ref().map_err(|e| format!("Linear: {e}"))?;
        secrets.get(LINEAR_SECRET).ok_or_else(|| {
            format!(
                "Linear: the secret {LINEAR_SECRET} is not set. Add your Linear API key under Settings, MCP servers, Secrets"
            )
        })
    }
}

impl Live {
    async fn pull_state(&self, run: &Run, pr: &PrRef) -> Result<Option<String>, String> {
        let mut known = self.app.state.pulls().into_iter().map(|(_, p)| p);
        if let Some(p) = known.find(|p| p.url == pr.url) {
            return Ok(Some(p.state));
        }
        let place = work_place(run).map_or_else(|| run.place.machine.clone(), |(m, _)| m);
        let m = self
            .cfg
            .machine(&place)
            .ok_or_else(|| format!("{place} is not a machine"))?;
        let gitlab = crate::pulls::accesses_for(&self.cfg, &self.secrets);
        let github = self.github_api();
        self.forge.pull_state(m, pr, &gitlab, github.as_ref()).await
    }

    async fn pull_fate(&self, run: &Run, pr: &PrRef) -> Fate {
        match self.pull_state(run, pr).await {
            Ok(Some(state)) if state == "merged" => Fate::Done,
            Ok(Some(state)) if state == "closed" => Fate::Gone(format!(
                "{} was closed without a merge",
                super::engine::short(&pr.url)
            )),
            Ok(Some(_)) => Fate::Open,
            Ok(None) => Fate::Gone(format!("Nobody here can find {}", pr.url)),
            Err(e) => Fate::Unknown(e),
        }
    }

    async fn ticket_fate(&self, run: &Run, id: &str) -> Fate {
        if let Some(item) = crate::todos::id_of(id) {
            return match self.app.todos.get(item) {
                Some(todo) if todo.open() => Fate::Open,
                Some(_) => Fate::Done,
                None => Fate::Gone(format!("{id} is no longer in the To do list")),
            };
        }
        let pattern = self.cfg.ticket_regex();
        let named = |branch: &str, title: &str| {
            super::triggers::ticket_in(branch, title, pattern.as_ref()).as_deref() == Some(id)
        };
        let mut states: Vec<String> = self
            .app
            .state
            .pulls()
            .into_iter()
            .filter(|((_, _, branch), p)| named(branch, &p.title))
            .map(|(_, p)| p.state)
            .collect();
        let key = match self.key() {
            Ok(key) => key,
            Err(e) => return Fate::Gone(format!("{id} cannot be read. {e}")),
        };
        let ticket = match self.linear.linked(key, id).await {
            Ok(Some(ticket)) => ticket,
            Ok(None) => return Fate::Gone(format!("Linear has no ticket {id}")),
            Err(e) => return Fate::Unknown(e),
        };
        match ticket.state.as_str() {
            "completed" => return Fate::Done,
            "canceled" => return Fate::Gone(format!("{id} is canceled in Linear")),
            _ => {}
        }
        let mut unread = None;
        for pr in ticket.links.iter().filter_map(|l| PrRef::parse(l)) {
            match self.pull_state(run, &pr).await {
                Ok(state) => states.extend(state),
                Err(e) => unread = Some(e),
            }
        }
        let any = |state: &str| states.iter().any(|s| s == state);
        match unread {
            _ if any("open") => Fate::Open,
            Some(e) => Fate::Unknown(e),
            None if any("merged") => Fate::Done,
            None => Fate::Open,
        }
    }

    fn github_api(&self) -> Option<crate::pulls::github_api::GitHubApi> {
        (self.cfg.pull_requests.github_via == crate::config::GithubVia::Token).then(|| {
            let api = crate::pulls::github_api::GitHubApi::new(self.forge.remotes());
            let token = match &self.secrets {
                Ok(s) => s
                    .resolve(&self.cfg.pull_requests.github_token)
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.clone()),
            };
            api.set_token(token);
            api
        })
    }

    async fn noting<T>(
        &self,
        server: &str,
        result: Result<T, crate::mcp_client::Failure>,
    ) -> Result<T, crate::mcp_client::Failure> {
        match self.cfg.mcp_servers.iter().find(|s| s.name == server) {
            Some(found) => {
                crate::mcp_client::noting_refusal(
                    result,
                    found,
                    self.app.pipelines.mcp_auth(),
                    &self.app.settings,
                )
                .await
            }
            None => result,
        }
    }

    async fn tool_client(
        &self,
        server: &str,
    ) -> Result<crate::mcp_client::Client, crate::mcp_client::Failure> {
        use crate::mcp_client::Failure;
        let found = self
            .cfg
            .mcp_servers
            .iter()
            .find(|s| s.name == server)
            .ok_or_else(|| {
                Failure::NotAllowed(format!("{server} is not in Settings, Connections"))
            })?;
        let secrets = self
            .secrets
            .as_ref()
            .map_err(|e| Failure::Other(e.clone()))?;
        crate::mcp_client::client_for(
            found,
            &self.cfg,
            secrets,
            self.app.pipelines.mcp_auth(),
            &self.app.settings,
            crate::mcp_read::saved_values(&self.app),
            TOOL_TIMEOUT,
        )
        .await
    }
}

impl World for Live {
    fn fate<'a>(&'a self, run: &'a Run, what: &'a str) -> BoxFuture<'a, Fate> {
        Box::pin(async move {
            match PrRef::parse(what) {
                Some(pr) => self.pull_fate(run, &pr).await,
                None => self.ticket_fate(run, what).await,
            }
        })
    }

    fn read_pin<'a>(&'a self, machine: &'a str, path: &'a str) -> BoxFuture<'a, ReviewPin> {
        Box::pin(async move {
            match self.cfg.machine(machine) {
                Some(m) => crate::dispatch::read_pin(&self.app.folders, m, path).await,
                None => ReviewPin::failed(format!("{machine} is not a machine")),
            }
        })
    }

    fn other_runs(&self, id: &str) -> Vec<Run> {
        self.app
            .pipelines
            .runs()
            .into_iter()
            .filter(|r| r.id != id)
            .collect()
    }

    fn saves_result_file(&self, agent: &str, read_only: bool) -> bool {
        let name = if agent.is_empty() {
            self.cfg.default_agent()
        } else {
            agent
        };
        self.cfg
            .agent(name)
            .is_some_and(|a| a.saves_result_file(read_only))
    }

    fn asks_deploy_steps(&self) -> bool {
        self.cfg.deploy_steps.ask_agents
    }

    fn result_file<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let m = self.cfg.machine(machine)?;
            self.app.sessions.result_file(m, path, name).await
        })
    }

    fn remove_result_files<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        names: &'a [String],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let m = self
                .cfg
                .machine(machine)
                .ok_or_else(|| format!("{machine} is not a machine"))?;
            self.app.sessions.remove_result_files(m, path, names).await
        })
    }

    fn teardown<'a>(
        &'a self,
        machine: &'a str,
        repo: &'a str,
        path: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let m = self
                .cfg
                .machine(machine)
                .ok_or_else(|| format!("{machine} is not a machine"))?;
            match crate::web::worktrees_api::run_teardown(&self.app, &self.cfg, m, repo, path).await
            {
                Some(run) if !run.ok => Err(run.summary()),
                _ => Ok(()),
            }
        })
    }

    fn reports_tokens(&self, agent: &str) -> bool {
        self.cfg.agent_reports_tokens(agent)
    }

    fn plans(&self, now: &chrono::DateTime<chrono::Local>) -> Plans {
        let providers = self.app.usage.providers(&self.app.dispatch);
        Plans::read(&self.cfg, &providers, now)
    }

    fn installed_agents<'a>(&'a self, machine: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let Some(m) = self.cfg.machine(machine) else {
                return Vec::new();
            };
            let found = self.app.installed_agents(m, &self.cfg.agents()).await;
            found.unwrap_or_else(|e| {
                tracing::debug!(error = %e, machine, "its agents could not be read");
                Vec::new()
            })
        })
    }

    fn token_use<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        markers: &'a [String],
        pids: &'a [u32],
    ) -> BoxFuture<'a, Option<tokens::TranscriptRead>> {
        Box::pin(async move {
            let m = self.cfg.machine(machine)?;
            let lines = self
                .app
                .sessions
                .token_lines(m, path, markers, pids)
                .await?;
            Some(tokens::parse_lines(&lines))
        })
    }

    fn dispatch_tokens(&self, conversation: &str) -> Option<Tokens> {
        self.app.dispatch.tokens_of(conversation)
    }

    fn read_pull<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        branch: &'a str,
    ) -> BoxFuture<'a, Read> {
        Box::pin(async move {
            let Some(m) = self.cfg.machine(machine) else {
                return Read::Blocked(format!("{machine} is not a machine"));
            };
            let gitlab = crate::pulls::accesses_for(&self.cfg, &self.secrets);
            let github = self.github_api();
            self.forge
                .read_pull(m, path, branch, &gitlab, github.as_ref())
                .await
        })
    }

    fn pull_detail<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        branch: &'a str,
        pull: crate::pulls::Pull,
    ) -> BoxFuture<'a, crate::pulls::Pull> {
        Box::pin(async move {
            let Some(m) = self.cfg.machine(machine) else {
                return pull;
            };
            let gitlab = crate::pulls::accesses_for(&self.cfg, &self.secrets);
            let github = self.github_api();
            self.forge
                .pull_detail(m, path, branch, pull, &gitlab, github.as_ref())
                .await
        })
    }

    fn pull_poll_seconds(&self) -> u64 {
        self.cfg.pull_requests.poll_seconds
    }

    fn view(&self) -> StateView {
        self.app
            .state
            .view(&self.cfg, self.app.ports.as_ref(), "localhost")
    }

    fn machines(&self) -> Vec<String> {
        self.cfg.machines.iter().map(|m| m.name.clone()).collect()
    }

    fn notes(&self, folder: &str) -> String {
        self.cfg
            .pipelines
            .qa_notes
            .get(folder)
            .cloned()
            .unwrap_or_default()
    }

    fn screen<'a>(&'a self, machine: &'a str, name: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let m = self.cfg.machine(machine)?.clone();
            self.app.sessions.read(&m, name, 60).await.ok()
        })
    }

    fn turn<'a>(&'a self, machine: &'a str, name: &'a str) -> BoxFuture<'a, Option<Turn>> {
        Box::pin(async move {
            let m = self.cfg.machine(machine)?;
            self.app.sessions.turn(m, name).await
        })
    }

    fn events(&self, conversation: &str) -> Vec<Value> {
        self.app
            .dispatch
            .get(conversation)
            .and_then(|c| c["events"].as_array().cloned())
            .unwrap_or_default()
    }

    fn open_conversation(&self, title: &str) -> String {
        self.app.dispatch.open_conversation(title)
    }

    fn record(
        &self,
        conversation: &str,
        tool: &str,
        input: Value,
        review: Option<ReviewOf>,
        outcome: &Result<Value, String>,
        run_started: &str,
    ) {
        self.app.dispatch.record_as(
            conversation,
            tool,
            input,
            review,
            None,
            outcome,
            By::Pipeline,
            Some(run_started),
        );
    }

    fn refused(&self, tool: &str, input: &Value) -> Option<String> {
        let step = crate::mcp::step_of(&self.app, tool, input);
        let d = &self.cfg.dispatch;
        let verdict = crate::dispatch::decide_step(d.approval, &d.rules, &step);
        (verdict.approval == Approval::Deny).then(|| match verdict.rule {
            Some(rule) => format!("Your rule: {}", rule.describe()),
            None => "Dispatch's settings refuse every step".to_string(),
        })
    }

    fn perform<'a>(&'a self, tool: &'a str, input: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            journal::acting(
                journal::Who::Pipeline,
                crate::mcp::perform(&self.app, tool, input),
            )
            .await
            .map_err(|e| e.1)
        })
    }

    fn review_plan(&self, machine: &str, name: &str) -> Result<(Value, ReviewOf), String> {
        let (_, input, of) = crate::mcp::plan(
            &self.app,
            &self.cfg,
            "review_session",
            json!({ "machine": machine, "name": name }),
        )
        .map_err(|e| e.1)?;
        Ok((input, of.ok_or("Yardbell did not plan a reviewer")?))
    }

    // One Dispatch turn whose reply Yardbell reads. Dispatch is asked to propose nothing, and
    // anything it proposed anyway is turned down so it never waits for the person.
    fn ask<'a>(
        &'a self,
        conversation: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let (id, mut rx) = self
                .app
                .dispatch
                .ask_for_pipeline(
                    conversation,
                    text,
                    self.cfg.port,
                    &self.cfg.dispatch,
                    crate::mcp_integrations::names(&self.cfg).as_deref(),
                )
                .await?;
            while rx.recv().await.is_some() {}
            for step in self.app.dispatch.pending(&id) {
                let _ = self.app.dispatch.reject(&id, &step);
            }
            self.events(&id)
                .iter()
                .rev()
                .find(|e| e["role"] == "assistant")
                .and_then(|e| e["text"].as_str())
                .map(str::to_string)
                .ok_or_else(|| "Dispatch did not reply".to_string())
        })
    }

    fn ticket<'a>(
        &'a self,
        ticket: &'a TicketRef,
    ) -> BoxFuture<'a, Result<(TicketText, bool), String>> {
        Box::pin(async move {
            let kept = [
                WEBHOOK_SOURCE,
                crate::diagrams::SOURCE,
                crate::todos::SOURCE,
            ];
            if kept.contains(&ticket.source.as_str()) {
                let text = TicketText {
                    description: ticket.description.clone(),
                    ..TicketText::default()
                };
                return Ok((text, false));
            }
            if !ticket.is_linear() {
                let client = crate::connectors::client_for(
                    &self.cfg.connectors,
                    &ticket.source,
                    &self.secrets,
                    crate::mcp_read::saved_values(&self.app),
                    Some(AppTools::of(&self.app)),
                )?;
                let item = client.read(&ticket.vars()).await?;
                let text = TicketText {
                    description: item.description,
                    ..TicketText::default()
                };
                return Ok((text, item.closed));
            }
            self.linear
                .ticket(
                    self.key()?,
                    &ticket.item_id,
                    &self.cfg.pipelines.team_domains,
                )
                .await
        })
    }

    fn move_ticket<'a>(
        &'a self,
        ticket: &'a TicketRef,
        state: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.linear
                .move_to(self.key()?, &ticket.item_id, state)
                .await?;
            let now = chrono::Local::now().timestamp();
            let states = self.app.pipelines.linear_states();
            states.moved(&ticket.id.to_uppercase(), state, now);
            Ok(())
        })
    }

    fn open_draft<'a>(
        &'a self,
        run: &'a Run,
        path: &'a str,
    ) -> BoxFuture<'a, Result<PullRef, String>> {
        Box::pin(async move {
            let m = self
                .cfg
                .machine(&run.place.machine)
                .ok_or_else(|| format!("{} is not a machine", run.place.machine))?;
            let gitlab = crate::pulls::accesses_for(&self.cfg, &self.secrets);
            let body = if run.report.is_empty() {
                comment(run)
            } else {
                run.report.clone()
            };
            let draft = Draft {
                branch: branch(run),
                title: run.subject.label(),
                body,
            };
            let github = self.github_api();
            self.forge
                .open_draft(m, path, &draft, &gitlab, github.as_ref())
                .await
        })
    }

    fn run_command<'a>(
        &'a self,
        machine: &'a str,
        path: &'a str,
        command: &'a str,
        seconds: u64,
    ) -> BoxFuture<'a, Result<crate::worktrees::command::CommandRun, String>> {
        Box::pin(async move {
            let m = self
                .cfg
                .machine(machine)
                .ok_or_else(|| format!("{machine} is not a machine"))?;
            let mut done = self
                .app
                .worktrees
                .run_command(m, path, command, seconds)
                .await?;
            let saved = crate::mcp_read::saved_values(&self.app);
            if let Value::String(clean) = crate::mcp_read::sweep(json!(done.output), &saved) {
                done.output = clean;
            }
            Ok(done)
        })
    }

    fn stop_command<'a>(&'a self, machine: &'a str, path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Some(m) = self.cfg.machine(machine) {
                self.app.worktrees.stop_command(m, path).await;
            }
        })
    }

    // Agents draw on tmux's alternate screen, so the screen holds only what fits in the pane right
    // now. Claude Code's transcript has the whole reply whatever size or scroll position it is at.
    fn written_result<'a>(
        &'a self,
        machine: &'a str,
        agent: &'a str,
        path: &'a str,
        marker: &'a str,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            if self.cfg.agent(agent)?.process_name() != "claude" {
                return None;
            }
            let m = self.cfg.machine(machine)?;
            let lines = self.app.sessions.transcript_lines(m, path, marker).await?;
            prompts::written_result(&lines, marker)
        })
    }

    fn connector_call_kind(
        &self,
        connector: &str,
        call: &str,
    ) -> Result<crate::connectors::CallKind, String> {
        let c = self
            .cfg
            .connectors
            .iter()
            .find(|c| c.id == connector)
            .ok_or_else(|| format!("there is no connector {connector}"))?;
        if !c.enabled {
            return Err(format!("{} is switched off", c.name));
        }
        c.calls
            .get(call)
            .map(crate::connectors::Call::kind)
            .ok_or_else(|| format!("{} has no call {call}", c.name))
    }

    fn tool_schema_hash<'a>(
        &'a self,
        server: &'a str,
        tool: &'a str,
    ) -> BoxFuture<'a, Result<(String, String), crate::mcp_client::Failure>> {
        Box::pin(async move {
            let mut client = self.tool_client(server).await?;
            self.noting(server, client.connect().await).await?;
            let tools = client.list_tools().await;
            client.close().await;
            let found = tools?.into_iter().find(|t| t.name == tool).ok_or_else(|| {
                crate::mcp_client::Failure::Other(format!("{server} has no tool {tool}"))
            })?;
            let shown = format!(
                "{}\n{}",
                found.description,
                serde_json::to_string_pretty(&found.input_schema).unwrap_or_default()
            );
            Ok((crate::mcp_client::schema_hash(&found), shown))
        })
    }

    fn call_tool<'a>(
        &'a self,
        server: &'a str,
        tool: &'a str,
        arguments: Value,
    ) -> BoxFuture<'a, Result<crate::mcp_client::ToolReply, crate::mcp_client::Failure>> {
        Box::pin(async move {
            let mut client = self.tool_client(server).await?;
            self.noting(server, client.connect().await).await?;
            let reply = client.call_tool(tool, arguments).await;
            client.close().await;
            self.noting(server, reply).await
        })
    }

    fn call_connector<'a>(
        &'a self,
        connector: &'a str,
        call: &'a str,
        vars: crate::connectors::client::Vars,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let client = crate::connectors::client_for(
                &self.cfg.connectors,
                connector,
                &self.secrets,
                crate::mcp_read::saved_values(&self.app),
                Some(AppTools::of(&self.app)),
            )?;
            let reply = client.call(call, &vars).await?;
            let named = client.call_named(call)?;
            Ok(crate::connectors::client::Client::mapped_reply(
                named, &reply,
            ))
        })
    }

    fn notify(&self, kind: Note, text: &str, run: &Run) {
        if !kind.allowed(&self.cfg.phone_notifications) {
            return;
        }
        let click = crate::phone::base_url(&self.cfg).map(|base| run_link(&base, run));
        self.app.phone.inbox.add(&[Push {
            title: "Yardbell pipelines".into(),
            message: text.to_string(),
            tags: vec![],
            priority: 3,
            click,
        }]);
    }
}
