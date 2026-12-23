pub mod card;
pub mod checks;
pub mod definition;
pub mod engine;
pub mod forge;
pub mod library;
pub mod linear;
pub mod plans;
pub mod prompts;
pub mod record;
pub mod run;
pub mod store;
pub mod templates;
pub mod tokens;
pub mod transcript;
pub mod triggers;
pub mod trust;
pub mod watch;

#[cfg(test)]
mod tests;

use definition::Outcome;
use library::Library;
use record::{Effect, Run, RunState, Seen, Subject};
use run::World;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use store::Store;
use tokio::task::JoinHandle;

use crate::deploy_steps::{capture, DeploySteps};
use crate::followups::{FollowUps, Listed, Source, Work};
use crate::journal::{self, runs::Shown, Journal};
use crate::linear_states::LinearStates;
use crate::pulls::PullView;
use crate::todos::{RunEnd, Todos};
use crate::turns::Turn;

const HOOKS_PER_MINUTE: u32 = 30;
// A connector can take minutes to give up, and pipelines keep stepping only after this round's
// triggers are read. What was not reached is asked again on the next round.
const DUE_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
const TICK: std::time::Duration = std::time::Duration::from_secs(10);
const COMMAND_WATCH: std::time::Duration = std::time::Duration::from_secs(2);
pub const KEEP_FINISHED: usize = 50;

#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    Missing(String),
    Going(String),
    Failed(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Missing(e) | Refusal::Going(e) | Refusal::Failed(e) => f.write_str(e),
        }
    }
}

fn state_word(state: RunState) -> &'static str {
    match state {
        RunState::Queued => "queued",
        RunState::Running => "running",
        RunState::Waiting => "waiting",
        RunState::Done => "done",
        RunState::Dropped => "dropped",
    }
}

// Since when a run's session is quiet. A new report from its agent means it worked in between.
struct Quiet {
    marker: String,
    turn: Option<Turn>,
    since: chrono::DateTime<chrono::Local>,
}

pub struct Pipelines {
    library: Library,
    store: Store,
    watch: triggers::Watch,
    // Runs with a step being carried out; the tick leaves them alone until it ends.
    busy: Mutex<HashSet<String>>,
    cfg: Mutex<crate::config::Pipelines>,
    memory: Mutex<engine::MemoryWatch>,
    quiet: Mutex<std::collections::HashMap<String, Quiet>>,
    ticking: tokio::sync::Mutex<()>,
    linear: Mutex<Arc<linear::Linear>>,
    connector_health: crate::connectors::Health,
    mcp_auth: crate::mcp_client::oauth::Auth,
    due_limit: Mutex<std::time::Duration>,
    hook_window: Mutex<std::collections::HashMap<String, (chrono::DateTime<chrono::Local>, u32)>>,
    stop: Arc<crate::stop::Stop>,
    journal: Journal,
    followups: Arc<FollowUps>,
    deploy_steps: Arc<DeploySteps>,
    todos: Arc<Todos>,
    linear_states: LinearStates,
}

fn first_step(effects: Vec<Effect>) -> (Option<Effect>, Vec<String>) {
    let mut step = None;
    let mut notes = Vec::new();
    for e in effects {
        match e {
            Effect::Notify { text } => notes.push(text),
            other if step.is_none() => step = Some(other),
            _ => {}
        }
    }
    (step, notes)
}

// A run with a wait for CI takes the failures and comments of its own pull or merge request,
// so the same failure does not also become a card with Send to session.
pub fn owns_pull(runs: &[Run], url: &str, machine: &str, path: &str) -> bool {
    runs.iter().any(|run| {
        let waits = run.definition.as_ref().is_some_and(|d| {
            d.steps
                .iter()
                .any(|s| matches!(s.kind, definition::StepKind::Checks { .. }))
        });
        waits && run.state.active() && pull_of_run(run, url, machine, path)
    })
}

fn pull_of_run(run: &Run, url: &str, machine: &str, path: &str) -> bool {
    run.pull.as_ref().is_some_and(|p| p.url == url)
        || run.subject.pr.as_ref().is_some_and(|p| p.url == url)
        || run
            .steps
            .values()
            .any(|st| st.machine == machine && st.path == path)
}

fn source_of(run: &Run) -> Source {
    Source::Run {
        run: run.id.clone(),
        pipeline: run.pipeline.clone(),
        name: run.pipeline_name.clone(),
    }
}

pub(crate) fn work_of(run: &Run) -> Work {
    let ticket = run.subject.ticket.clone().unwrap_or_default();
    let in_linear = ticket.is_linear();
    let (machine, path) = folder_of(run);
    Work {
        label: run.subject.label(),
        ticket: if in_linear { ticket.id } else { String::new() },
        ticket_url: ticket.url,
        branch: run.place.branch.clone(),
        pull: run.pull_url().cloned().unwrap_or_default(),
        machine,
        path,
    }
}

// Only a run started from To do has its project's folder in its place, so any other run is
// known by the folder its code was written in.
fn folder_of(run: &Run) -> (String, String) {
    let wrote = engine::wrote(run).and_then(|s| run.steps.get(&s.id));
    match wrote.filter(|_| run.place.path.is_empty()) {
        Some(st) if !st.repo.is_empty() => (st.machine.clone(), st.repo.clone()),
        Some(st) => (st.machine.clone(), st.path.clone()),
        None => (run.place.machine.clone(), run.place.path.clone()),
    }
}

fn noticed(run: &Run) -> Vec<Listed> {
    let steps = run.definition.iter().flat_map(|d| &d.steps);
    steps
        .filter_map(|s| run.steps.get(&s.id))
        .flat_map(|st| {
            st.sections.followups.iter().map(|text| Listed {
                text: text.clone(),
                at: st.ended.clone(),
            })
        })
        .collect()
}

impl Pipelines {
    pub fn new(dir: PathBuf) -> Pipelines {
        Pipelines {
            library: Library::load(dir.join("pipelines")),
            store: Store::load(dir.join("runs.json")),
            watch: triggers::Watch::load(dir.join("watch.json")),
            busy: Mutex::new(HashSet::new()),
            cfg: Mutex::new(crate::config::Pipelines::default()),
            memory: Mutex::new(Default::default()),
            quiet: Mutex::new(Default::default()),
            ticking: tokio::sync::Mutex::new(()),
            linear: Mutex::new(Arc::new(linear::Linear::new())),
            connector_health: Default::default(),
            mcp_auth: Default::default(),
            due_limit: Mutex::new(DUE_LIMIT),
            hook_window: Mutex::new(Default::default()),
            stop: Arc::new(crate::stop::Stop::load(dir.join("stop.json"))),
            journal: Journal::default(),
            followups: Arc::new(FollowUps::load(dir.join("followups.json"))),
            deploy_steps: Arc::new(DeploySteps::load(dir.join("deploy-steps.json"))),
            todos: Arc::new(Todos::load(dir.join("todos.json"))),
            linear_states: LinearStates::load(dir.join("linear-states.json")),
        }
    }

    pub fn with_follow_ups(mut self, followups: Arc<FollowUps>) -> Pipelines {
        self.followups = followups;
        self
    }

    pub fn with_deploy_steps(mut self, deploy_steps: Arc<DeploySteps>) -> Pipelines {
        self.deploy_steps = deploy_steps;
        self
    }

    pub fn with_todos(mut self, todos: Arc<Todos>) -> Pipelines {
        self.todos = todos;
        self
    }

    pub fn with_stop(mut self, stop: Arc<crate::stop::Stop>) -> Pipelines {
        self.stop = stop;
        self
    }

    pub fn stop(&self) -> &Arc<crate::stop::Stop> {
        &self.stop
    }

    pub fn with_journal(mut self, journal: Journal) -> Pipelines {
        self.journal = journal;
        self
    }

    // Steps in other states have no agent at work: a queued one waits for the resume, and a
    // built-in one in progress finishes and starts nothing after it.
    pub fn halt(&self) -> usize {
        let working: Vec<String> = self
            .store
            .all()
            .into_iter()
            .filter(|r| r.state == RunState::Running)
            .filter(|r| {
                let agent = r
                    .def()
                    .step(&r.step)
                    .is_some_and(|s| matches!(s.kind, definition::StepKind::Agent { .. }));
                agent && r.steps.get(&r.step).is_some_and(|s| !s.session.is_empty())
            })
            .map(|r| r.id)
            .collect();
        for id in &working {
            self.person(id, Seen::Halted, |_| Ok(())).ok();
        }
        working.len()
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    // At most HOOKS_PER_MINUTE requests a pipeline, counted over a fixed minute.
    pub fn hook_allowed(&self, id: &str, now: chrono::DateTime<chrono::Local>) -> bool {
        let mut all = self.hook_window.lock().expect("pipelines hooks");
        let entry = all.entry(id.to_string()).or_insert((now, 0));
        if (now - entry.0).num_seconds() >= 60 {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= HOOKS_PER_MINUTE
    }

    pub fn has_run_for(&self, pipeline: &str, key: &str) -> bool {
        self.store
            .all()
            .iter()
            .any(|r| r.pipeline == pipeline && r.key == key)
    }

    #[cfg(test)]
    pub fn set_due_limit(&self, limit: std::time::Duration) {
        *self.due_limit.lock().expect("pipelines due limit") = limit;
    }

    pub fn mcp_auth(&self) -> &crate::mcp_client::oauth::Auth {
        &self.mcp_auth
    }

    pub fn connector_health(&self) -> &crate::connectors::Health {
        &self.connector_health
    }

    pub fn watch(&self) -> &triggers::Watch {
        &self.watch
    }

    pub fn runs(&self) -> Vec<Run> {
        self.store
            .all()
            .into_iter()
            .filter(|r| !r.deleting)
            .collect()
    }

    pub fn waiting_for_person(&self) -> usize {
        self.runs().iter().filter(|r| r.asks_for_person()).count()
    }

    fn touch_when_asking_changes(&self, state: &crate::state::State, last: &mut usize) {
        let now = self.waiting_for_person();
        if now != *last {
            *last = now;
            state.touch();
        }
    }

    pub fn run(&self, id: &str) -> Option<Run> {
        self.store.get(id)
    }

    pub fn owns_pull(&self, url: &str, machine: &str, path: &str) -> bool {
        owns_pull(&self.store.all(), url, machine, path)
    }

    // A run at its wait has its own time limit and says so itself, so a health check on the same
    // pull request would only be a second alert.
    pub fn waits_on_pull(&self, url: &str, machine: &str, path: &str) -> bool {
        self.store.all().iter().any(|run| {
            let at_wait = run
                .definition
                .as_ref()
                .and_then(|d| d.step(&run.step))
                .is_some_and(|s| matches!(s.kind, definition::StepKind::Checks { .. }));
            at_wait && run.state.active() && pull_of_run(run, url, machine, path)
        })
    }

    pub fn has_session(&self, machine: &str, name: &str) -> bool {
        let mine = |st: &record::StepState| st.session == name && st.machine == machine;
        self.store
            .all()
            .iter()
            .any(|run| run.steps.values().any(mine))
    }

    pub fn linear_states(&self) -> &LinearStates {
        &self.linear_states
    }

    pub fn linear(&self) -> Arc<linear::Linear> {
        self.linear.lock().expect("pipelines linear").clone()
    }

    #[cfg(test)]
    pub fn use_linear(&self, linear: linear::Linear) {
        *self.linear.lock().expect("pipelines linear") = Arc::new(linear);
    }

    #[cfg(test)]
    pub fn put(&self, run: Run) {
        self.store.put(run);
    }

    // A run still going holds sessions and maybe a worktree, so it is dropped first, by the person.
    // One dropped a moment ago still has its sessions to stop, which its record carries.
    pub fn delete(&self, pipeline: &str) -> Result<(), Refusal> {
        let def = self
            .library
            .get(pipeline)
            .ok_or_else(|| Refusal::Missing(format!("there is no pipeline {pipeline}")))?;
        let mine: Vec<Run> = self
            .store
            .all()
            .into_iter()
            .filter(|r| r.pipeline == pipeline)
            .collect();
        let runs = |n: usize| if n == 1 { "run" } else { "runs" };
        let going = mine.iter().filter(|r| r.state.active()).count();
        if going > 0 {
            return Err(Refusal::Going(format!(
                "{} has {going} {} still queued, running or waiting. Drop them first",
                def.name,
                runs(going)
            )));
        }
        let stopping = mine.iter().filter(|r| r.pending.is_some()).count();
        if stopping > 0 {
            return Err(Refusal::Going(format!(
                "{} is still stopping {stopping} {}. Try again in a moment",
                def.name,
                runs(stopping)
            )));
        }
        self.library.delete(pipeline).map_err(Refusal::Failed)?;
        self.store.remove_pipeline(pipeline);
        Ok(())
    }

    // Starts a run for each subject; one already running in this pipeline is refused.
    pub fn start(
        &self,
        pipeline: &str,
        subjects: Vec<Subject>,
        by: &str,
    ) -> Result<Vec<Run>, String> {
        let def = self.definition(pipeline)?;
        let mut started = Vec::new();
        let mut refused = Vec::new();
        for subject in subjects {
            match self.begin(&def, subject, None, by, false) {
                Ok(run) => started.push(run),
                Err(e) => refused.push(e),
            }
        }
        if started.is_empty() && !refused.is_empty() {
            return Err(refused.join("; "));
        }
        Ok(started)
    }

    pub fn start_in(
        &self,
        pipeline: &str,
        subject: Subject,
        place: record::Place,
        by: &str,
    ) -> Result<Run, String> {
        self.begin(&self.definition(pipeline)?, subject, Some(place), by, false)
    }

    // Triggers and the AI start alone; the person may still run one ticket in two pipelines.
    pub fn start_alone(
        &self,
        pipeline: &str,
        subject: Subject,
        place: Option<record::Place>,
        by: &str,
    ) -> Result<Run, String> {
        self.begin(&self.definition(pipeline)?, subject, place, by, true)
    }

    pub fn running(&self, key: &str) -> Option<Run> {
        self.store.running(key)
    }

    fn definition(&self, pipeline: &str) -> Result<definition::Definition, String> {
        self.library
            .get(pipeline)
            .ok_or_else(|| format!("there is no pipeline {pipeline}"))
    }

    fn begin(
        &self,
        def: &definition::Definition,
        subject: Subject,
        place: Option<record::Place>,
        by: &str,
        alone: bool,
    ) -> Result<Run, String> {
        let now = chrono::Local::now();
        let at = now.to_rfc3339();
        let mut run = if alone {
            self.store.add_alone(def, subject, by, &at)?
        } else {
            self.store.add(def, subject, by, &at)?
        };
        if let Some(place) = place {
            run.place = place;
        }
        let (mut run, effects) = engine::start(run, now);
        run.pending = first_step(effects).0;
        self.store.put(run.clone());
        self.journal.record(journal::runs::started(&run));
        Ok(run)
    }

    fn busy(&self, id: &str) -> bool {
        self.busy.lock().expect("pipelines busy").contains(id)
    }

    async fn hear(
        &self,
        world: &dyn World,
        run: &Run,
        view: &crate::state::StateView,
        now: chrono::DateTime<chrono::Local>,
    ) -> watch::Heard {
        let heard = run::listen(world, run, view).await;
        let mut quiet = self.quiet.lock().expect("pipelines quiet");
        let before = quiet.remove(&run.id);
        let Some(mut heard) = heard else {
            return watch::Heard::default();
        };
        let marker = prompts::marker(run, &run.step);
        let since = before
            .filter(|q| q.marker == marker && q.turn == heard.turn)
            .map_or(now, |q| q.since);
        heard.quiet = Some(since);
        let turn = heard.turn.clone();
        quiet.insert(
            run.id.clone(),
            Quiet {
                marker,
                turn,
                since,
            },
        );
        heard
    }

    // Feeds what was seen to the engine and saves the result. The next step to carry out is
    // kept on the run, so a restart picks it up; notifications go out at once.
    fn apply(&self, world: &dyn World, id: &str, seen: Seen, now: chrono::DateTime<chrono::Local>) {
        let cfg = self.cfg.lock().expect("pipelines cfg").clone();
        let notes = self.store.update(id, |run| {
            // A session that started after the run was dropped is still stopped.
            if let (
                false,
                Seen::Started {
                    step,
                    result: Ok((session, machine, path)),
                },
            ) = (run.state.active(), &seen)
            {
                let st = run.state_of(step);
                st.session = session.clone();
                st.machine = machine.clone();
                st.path = path.clone();
                run.pending = Some(Effect::StopSessions);
                return Vec::new();
            }
            let before = run.clone();
            let (next, effects) = engine::step(run.clone(), seen.clone(), &cfg, now);
            *run = next;
            for entry in journal::runs::changed(&before, run, &seen) {
                self.journal.record(entry);
            }
            self.todo_ended(&before, run, now);
            let (step, notes) = first_step(effects);
            if step.is_some() {
                run.pending = step;
            }
            notes
        });
        let Some(run) = self.store.get(id) else {
            return;
        };
        self.followups
            .note(&source_of(&run), Some(&work_of(&run)), &noticed(&run), now);
        self.keep_deploy_steps(&run, now);
        for note in notes.unwrap_or_default() {
            world.notify(run::Note::Waiting, &note, &run);
        }
    }

    fn keep_deploy_steps(&self, run: &Run, now: chrono::DateTime<chrono::Local>) {
        let place = capture::Place::of_run(run);
        let joined = place.join(&self.deploy_steps, now);
        let recorded = capture::run_lists(run).into_iter().map(|(from, items)| {
            capture::record(&self.deploy_steps, &place, &items, &from, now).map(drop)
        });
        for e in std::iter::once(joined)
            .chain(recorded)
            .filter_map(Result::err)
        {
            tracing::warn!("deploy steps of run {}: {}", run.id, e.message());
        }
    }

    fn todo_ended(&self, before: &Run, run: &Run, now: chrono::DateTime<chrono::Local>) {
        let todo = run
            .subject
            .ticket
            .as_ref()
            .is_some_and(|t| t.source == crate::todos::SOURCE);
        if !todo || !before.state.active() || run.state.active() {
            return;
        }
        self.end_todo(run, now);
    }

    // The item is linked after the run is stored, and a run can end in between, before
    // todo_ended has an item to find.
    pub fn todo_linked(&self, id: &str, now: chrono::DateTime<chrono::Local>) {
        if let Some(run) = self.run(id).filter(|r| !r.state.active()) {
            self.end_todo(&run, now);
        }
    }

    fn end_todo(&self, run: &Run, now: chrono::DateTime<chrono::Local>) {
        let end = match (run.state, run.ended_on_a_fail()) {
            (RunState::Dropped, _) => RunEnd::Dropped,
            (_, Some(step)) => {
                let name = run.def().step(step).map_or(step, |s| s.name.as_str());
                RunEnd::FailedAt(name.to_string())
            }
            (_, None) => RunEnd::Well,
        };
        if let Err(e) = self.todos.run_ended(&run.id, end, now) {
            tracing::warn!(run = %run.id, error = e.message(), "the To do item of an ended run was not changed");
        }
    }

    fn person(
        &self,
        id: &str,
        seen: Seen,
        allowed: impl Fn(&Run) -> Result<(), String>,
    ) -> Result<Run, String> {
        self.shown(id, seen, allowed, |entry, _| entry)
    }

    // `told` completes the entry of the log with what only the caller knows.
    fn shown(
        &self,
        id: &str,
        seen: Seen,
        allowed: impl Fn(&Run) -> Result<(), String>,
        told: impl Fn(journal::Entry, &Run) -> journal::Entry,
    ) -> Result<Run, String> {
        let cfg = self.cfg.lock().expect("pipelines cfg").clone();
        self.store
            .update(id, |run| {
                allowed(run)?;
                let before = run.clone();
                let now = chrono::Local::now();
                let (next, effects) = engine::step(run.clone(), seen.clone(), &cfg, now);
                *run = next;
                for entry in journal::runs::changed(&before, run, &seen) {
                    self.journal.record(told(entry, run));
                }
                self.todo_ended(&before, run, now);
                if let Some(step) = first_step(effects).0 {
                    run.pending = Some(step);
                }
                Ok(run.clone())
            })
            .ok_or_else(|| format!("{id} is not a run"))?
    }

    fn waiting(run: &Run) -> Result<(), String> {
        match run.state {
            RunState::Waiting => Ok(()),
            _ => Err(format!("{} is not waiting for you", run.subject.label())),
        }
    }

    pub fn answer(&self, id: &str, text: &str) -> Result<Run, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("type an answer first".into());
        }
        self.person(id, Seen::Answer(text.to_string()), |r| match &r.waiting {
            Some(w) if r.state == RunState::Waiting && w.kind.answerable() => Ok(()),
            _ => Err(format!(
                "{} is not waiting for an answer",
                r.subject.label()
            )),
        })
    }

    pub fn take_more(&self, id: &str, texts: Vec<String>) -> Result<Run, String> {
        self.person(id, Seen::Also(texts), |r| match engine::takes_more(r) {
            Some(_) => Ok(()),
            None => Err(format!(
                "{} does not wait for your approval",
                r.subject.label()
            )),
        })
    }

    pub fn retry(&self, id: &str) -> Result<Run, String> {
        self.person(id, Seen::Retry, Self::waiting)
    }

    pub fn go_on(&self, id: &str, note: &str, did: bool) -> Result<Run, String> {
        let seen = Seen::GoOn {
            note: note.trim().to_string(),
            did,
        };
        self.person(id, seen, |r| match r.can_go_on() {
            true => Ok(()),
            false => Err(format!(
                "{} waits for nothing that you can pass",
                r.subject.label()
            )),
        })
    }

    pub fn start_next(&self, id: &str) -> Result<Run, String> {
        self.person(id, Seen::StartNext, |r| match r.is_in_line() {
            true => Ok(()),
            false => Err(format!("{} stands in no line", r.subject.label())),
        })
    }

    pub fn raise_limit(&self, id: &str, limit: u64) -> Result<Run, String> {
        if limit > tokens::LIMIT_MAX {
            return Err(format!(
                "a limit can be at most {} tokens",
                tokens::group(tokens::LIMIT_MAX)
            ));
        }
        let allowed = |r: &Run| match &r.waiting {
            Some(w) if r.state == RunState::Waiting && w.kind == record::WaitKind::TokenLimit => {
                match r.tokens.used() < limit {
                    true => Ok(()),
                    false => Err(format!(
                        "Set a limit above the {} tokens this run has used",
                        tokens::group(r.tokens.used())
                    )),
                }
            }
            _ => Err(format!("{} is not waiting on its limit", r.subject.label())),
        };
        self.person(id, Seen::RaiseLimit(limit), allowed)
    }

    pub fn accept_tool(&self, id: &str) -> Result<Run, String> {
        let at_tool = |r: &Run| match &r.waiting {
            Some(w) if r.state == RunState::Waiting && w.kind == record::WaitKind::ToolChanged => {
                Ok(())
            }
            _ => Err(format!(
                "{} is not waiting on a changed tool",
                r.subject.label()
            )),
        };
        self.person(id, Seen::AcceptTool, at_tool)
    }

    pub fn continue_on(&self, id: &str, outcome: Outcome, who: engine::Who) -> Result<Run, String> {
        self.decide(id, outcome, who, None, &Shown::default())
    }

    // Continues a run, and keeps in the log which commit was approved or sent back and how long
    // the card of it was open.
    pub fn decide(
        &self,
        id: &str,
        outcome: Outcome,
        who: engine::Who,
        pull: Option<&PullView>,
        shown: &Shown,
    ) -> Result<Run, String> {
        self.shown(
            id,
            Seen::Continue(outcome),
            |r| {
                Self::waiting(r)?;
                engine::continue_refused(r, outcome, who).map_or(Ok(()), Err)
            },
            |entry, run| match entry.what.as_str() {
                "run.approved" | "run.rejected" => journal::runs::approved(entry, run, pull, shown),
                _ => entry,
            },
        )
    }

    // Only the record goes: sessions, worktrees, branches and pull requests stay. A run whose
    // teardown is still under way leaves the lists at once and its record goes when that is done.
    pub fn delete_run(&self, id: &str) -> Result<(), Refusal> {
        let run = self
            .store
            .get(id)
            .filter(|r| !r.deleting)
            .ok_or_else(|| Refusal::Missing(format!("{id} is not a run")))?;
        if run.state.active() {
            return Err(Refusal::Going(format!(
                "{} is still {}. Drop it first",
                run.subject.label(),
                state_word(run.state)
            )));
        }
        self.store.update(id, |r| r.deleting = true);
        self.finish_deleting(id);
        Ok(())
    }

    pub fn clear_ended(&self, pipeline: &str) -> Vec<String> {
        let ended: Vec<String> = self
            .runs()
            .into_iter()
            .filter(|r| r.pipeline == pipeline && !r.state.active())
            .map(|r| r.id)
            .collect();
        ended
            .into_iter()
            .filter(|id| self.delete_run(id).is_ok())
            .collect()
    }

    fn finish_deleting(&self, id: &str) {
        let done = self
            .store
            .get(id)
            .is_some_and(|r| r.deleting && !r.state.active() && r.pending.is_none());
        if done && !self.busy(id) {
            self.store.remove(id);
        }
    }

    // Told before the session goes, so the watcher never sees it missing and starts it again.
    pub fn session_stopped(&self, id: &str, name: &str) -> Result<Run, String> {
        self.person(id, Seen::PersonStopped(name.to_string()), |r| {
            match r.steps.values().any(|s| s.session == name) {
                true => Ok(()),
                false => Err(format!("{name} is not a session of this run")),
            }
        })
    }

    pub fn drop_run(&self, id: &str) -> Result<Run, String> {
        self.person(id, Seen::Drop, |r| match r.state.active() {
            true => Ok(()),
            false => Err(format!("{} has already ended", r.subject.label())),
        })
    }

    // One round: start runs for what the triggers found, admit queued agent steps, read what
    // changed for running steps, and carry out each run's pending step in a task of its own, so
    // a long one (a move, a Dispatch turn) never holds up the others.
    pub async fn tick(
        self: &Arc<Self>,
        world: &Arc<dyn World>,
        cfg: &crate::config::Pipelines,
        sources: Option<&triggers::Sources<'_>>,
        now: chrono::DateTime<chrono::Local>,
    ) -> Vec<JoinHandle<()>> {
        let Ok(_round) = self.ticking.try_lock() else {
            return Vec::new();
        };
        if self.stop.is_on() {
            return Vec::new();
        }
        *self.cfg.lock().expect("pipelines cfg") = cfg.clone();
        if let Some(src) = sources {
            let limit = *self.due_limit.lock().expect("pipelines due limit");
            let defs = self.library.list();
            let found = self.watch.due(&defs, src, now);
            let found = tokio::time::timeout(limit, found)
                .await
                .unwrap_or_else(|_| {
                    tracing::warn!("reading the pipeline triggers took too long; carrying on");
                    Vec::new()
                });
            for (pipeline, subject) in found {
                if let Err(e) = self.start_alone(&pipeline, subject, None, "a trigger") {
                    tracing::debug!(error = %e, "a trigger found an item already in a run");
                }
            }
        }
        let view = world.view();
        self.store.prune(KEEP_FINISHED);
        for run in self.store.all().into_iter().filter(|r| r.deleting) {
            self.finish_deleting(&run.id);
        }
        let up = |m: &str| view.machines.iter().any(|x| x.name == m && x.up);
        let all = self.store.all();
        let readings = view
            .machines
            .iter()
            .filter_map(|m| Some((m.name.clone(), m.health?.pressure()?)));
        let plans = self.plans(world.as_ref(), cfg, &all, &up, &now).await;
        let mut admission = {
            let mut memory = self.memory.lock().expect("pipelines memory");
            memory.read(readings, &all, cfg.memory_limit, now);
            engine::admit(&all, cfg, &up, &memory, &plans, &now)
        };
        for id in admission.start {
            if self.busy(&id) {
                continue;
            }
            if let Some((agent, why)) = admission.runs_on.remove(&id) {
                self.apply(world.as_ref(), &id, Seen::RunsOn { agent, why }, now);
            }
            self.apply(world.as_ref(), &id, Seen::Admitted, now);
        }
        let unread = |m: &str| view.machines.iter().any(|x| x.name == m && x.is_unread());
        for run in all.iter().filter(|r| r.state == RunState::Queued) {
            let unknown = run.slot.as_deref().is_some_and(unread);
            if unknown || run.is_blocked() || self.busy(&run.id) {
                continue;
            }
            let wanted = admission.held.get(&run.id);
            let same = match (&run.held, wanted) {
                (None, None) => true,
                (Some(was), Some(now)) => was.says(now),
                _ => false,
            };
            if !same {
                self.apply(world.as_ref(), &run.id, Seen::Held(wanted.cloned()), now);
            }
        }
        self.quiet.lock().expect("pipelines quiet").retain(|id, _| {
            all.iter()
                .any(|r| r.id == *id && r.state == RunState::Running)
        });
        let mut handles = Vec::new();
        for run in self.store.all() {
            if matches!(run.state, RunState::Running | RunState::Waiting)
                && !self.busy(&run.id)
                && run.pending.is_none()
            {
                let needless = run::needless_sessions(&run, &view);
                // A machine that stopped answering takes seconds per stop, so each sweep is a
                // task of its own and holds up only its run.
                if !needless.is_empty() {
                    self.busy
                        .lock()
                        .expect("pipelines busy")
                        .insert(run.id.clone());
                    let (me, world) = (self.clone(), world.clone());
                    handles.push(tokio::spawn(async move {
                        for (machine, name) in needless {
                            let input = serde_json::json!({ "machine": machine, "name": name });
                            let _ = world.perform("stop_session", input).await;
                        }
                        me.busy.lock().expect("pipelines busy").remove(&run.id);
                    }));
                    continue;
                }
            }
            if run.state.active()
                && !self.busy(&run.id)
                && run.pending.is_none()
                && tokens::due(&run, now)
            {
                if let Some(seen) = tokens::read(world.as_ref(), &run, &view, false).await {
                    self.apply(world.as_ref(), &run.id, seen, now);
                }
            }
            let watched = matches!(run.state, RunState::Running | RunState::Queued)
                || run.goes_on_alone()
                || run
                    .waiting
                    .as_ref()
                    .is_some_and(|w| w.kind == record::WaitKind::CiUnsettled);
            if !watched || self.busy(&run.id) || run.pending.is_some() {
                continue;
            }
            let heard = self.hear(world.as_ref(), &run, &view, now).await;
            if let Some(seen) = watch::seen(&run, &view, &heard, now) {
                if matches!(seen, Seen::Ended { .. }) {
                    if let Some(used) = tokens::read(world.as_ref(), &run, &view, true).await {
                        self.apply(world.as_ref(), &run.id, used, now);
                    }
                }
                self.apply(world.as_ref(), &run.id, seen, now);
            }
            if self.store.get(&run.id).is_some_and(|r| r.pending.is_none()) {
                self.apply(world.as_ref(), &run.id, Seen::Tick, now);
            }
        }
        for run in self.store.all() {
            let claimed = run.pending.is_some()
                && self
                    .busy
                    .lock()
                    .expect("pipelines busy")
                    .insert(run.id.clone());
            if !claimed {
                continue;
            }
            let (me, world, cfg) = (self.clone(), world.clone(), cfg.clone());
            handles.push(tokio::spawn(
                async move { me.chain(world, cfg, run.id).await },
            ));
        }
        handles
    }

    // Which agents a machine has is asked only while a plan holds a run that may take another one.
    async fn plans(
        &self,
        world: &dyn World,
        cfg: &crate::config::Pipelines,
        runs: &[Run],
        up: &impl Fn(&str) -> bool,
        now: &chrono::DateTime<chrono::Local>,
    ) -> plans::Plans {
        if cfg.usage_limit == 0 {
            return Default::default();
        }
        let mut plans = world.plans(now);
        if cfg.overflow {
            let queued = runs.iter().filter(|r| r.state == RunState::Queued);
            for machine in plans.to_ask(&queued.collect::<Vec<_>>(), cfg.usage_limit) {
                if up(&machine) {
                    let agents = world.installed_agents(&machine).await;
                    plans.installed.insert(machine, agents);
                }
            }
        }
        plans
    }

    // A command can run for a long time, and a run dropped meanwhile must not wait for it. It is
    // told to stop rather than abandoned, so the machine ends what it started.
    async fn stoppable(
        &self,
        world: &dyn World,
        cfg: &crate::config::Pipelines,
        run: &Run,
        effect: &Effect,
    ) -> Vec<Seen> {
        let work = run::act(world, cfg, run, effect);
        tokio::pin!(work);
        let mut told = false;
        let mut halted = false;
        loop {
            tokio::select! {
                seen = &mut work => return if halted { vec![Seen::Halted] } else { seen },
                () = tokio::time::sleep(COMMAND_WATCH), if !told => {
                    halted = self.stop.is_on();
                    if halted || self.store.get(&run.id).is_none_or(|r| !r.state.active()) {
                        told = true;
                        if let Some((machine, path)) = run::work_place(run) {
                            world.stop_command(&machine, &path).await;
                        }
                    }
                }
            }
        }
    }

    async fn chain(
        self: Arc<Self>,
        world: Arc<dyn World>,
        cfg: crate::config::Pipelines,
        id: String,
    ) {
        while let Some(mut run) = self.store.get(&id) {
            let Some(effect) = run.pending.clone() else {
                break;
            };
            if self.stop.is_on() {
                break;
            }
            if run.conversation.is_empty() {
                let title = format!("{}: {}", run.pipeline_name, run.subject.label());
                run.conversation = world.open_conversation(&title);
                self.store.put(run.clone());
            }
            let seen = match &effect {
                Effect::Command { .. } => self.stoppable(world.as_ref(), &cfg, &run, &effect).await,
                _ => run::act(world.as_ref(), &cfg, &run, &effect).await,
            };
            // A person may have dropped the run meanwhile and left a step of their own.
            self.store.update(&id, |now| {
                if now.pending.as_ref() == Some(&effect) {
                    now.pending = None;
                }
            });
            for s in seen {
                self.apply(world.as_ref(), &id, s, chrono::Local::now());
            }
        }
        self.busy.lock().expect("pipelines busy").remove(&id);
        self.finish_deleting(&id);
    }

    pub fn start_loop(
        self: Arc<Self>,
        app: Arc<crate::web::AppState>,
        forge: forge::Forge,
        feeds: Arc<dyn crate::triggers::Feeds>,
    ) -> JoinHandle<()> {
        let forge = Arc::new(forge);
        let gitlab = crate::pulls::GitLab::new();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(TICK);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut asking = self.waiting_for_person();
            loop {
                every.tick().await;
                let Ok(cfg) = app.config() else {
                    continue;
                };
                let secrets =
                    crate::secrets::Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
                let connectors = cfg.connectors.clone();
                let feed = run::ConfigFeed {
                    connectors: &connectors,
                    secrets: &secrets,
                    saved: crate::mcp_read::saved_values(&app),
                    tools: Some(run::AppTools::of(&app)),
                    health: self.connector_health(),
                };
                let sources = triggers::Sources {
                    feeds: feeds.as_ref(),
                    gitlab: &gitlab,
                    connectors: &feed,
                    accesses: crate::pulls::accesses_for(&cfg, &secrets),
                    linear_key: secrets.as_ref().map_err(Clone::clone).and_then(|s| {
                        s.get(crate::triggers::LINEAR_SECRET)
                            .map(str::to_string)
                            .ok_or_else(|| "the secret linear is not set".to_string())
                    }),
                    pattern: cfg.ticket_regex(),
                };
                let settings = cfg.pipelines.clone();
                let world: Arc<dyn World> = Arc::new(run::Live::new(
                    app.clone(),
                    cfg,
                    self.linear(),
                    forge.clone(),
                ));
                if !self
                    .tick(&world, &settings, Some(&sources), chrono::Local::now())
                    .await
                    .is_empty()
                {
                    app.state.touch();
                }
                self.touch_when_asking_changes(&app.state, &mut asking);
            }
        })
    }
}
