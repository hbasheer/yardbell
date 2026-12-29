mod acp;
mod actions;
pub(crate) mod attachments;
mod available;
mod backend;
pub(crate) mod diff;
mod follow;
mod group;
mod lost;
mod mcp_config;
mod memory;
mod noticed;
mod output;
pub mod progress;
mod prompt;
mod pull;
pub use pull::Place as PullPlace;
mod read_only;
pub mod relay;
mod repair;
mod review;
pub(crate) mod rules;
mod started;
mod store;
mod tasks;
mod turn;
mod usage;
mod ways;

pub use actions::{changes_something, result as step_result, valid_id as valid_action_id, By};
pub(crate) use actions::{review_told, subject as step_subject};
pub use attachments::{Attachment, Kind as AttachmentKind};
pub use available::offered;
pub use diff::{Op as DiffOp, Part as DiffPart};
pub(crate) use follow::{question, tail};
pub use follow::{Change, Heard};
pub use group::{
    clash as group_clash, clash_message as group_clash_message, parse as parse_result,
    plan as plan_group, with_request as with_result_request, ChildStart, Due as GroupDue,
    Opened as GroupOpened, Outcome as GroupOutcome, Place as GroupPlace, Plan as GroupPlan,
    MAX_CHILDREN as GROUP_MAX, MAX_MINUTES as GROUP_MAX_MINUTES, MIN_CHILDREN as GROUP_MIN,
};
pub use memory::{Memory, MemoryChange};
pub(crate) use progress::trouble;
pub use repair::Own;
pub(crate) use review::{
    bare, bullet, clip, counted as review_counted, is_marker, parse as parse_review, unframed,
    value_of,
};
pub use review::{
    changed_file as review_file, changed_files as review_files, evidence_folder, file_view,
    fix_request, found_by, mark_for as review_mark_for, own_prompt as own_review_prompt,
    picked as review_picked, pin_standing, places as finding_files, prompt as review_prompt,
    read_pin, scan_prompt, valid_path as valid_review_path, Anchor as ReviewAnchor,
    Earlier as EarlierReview, Mark as ReviewMark, Pin as ReviewPin, ReviewOf, ReviewedPull,
    ScanKind, Screenshots,
};
pub(crate) use review::{
    parse_diff as parse_git_diff, Line as DiffLine, DIFF as GIT_DIFF, DIFF_BYTES as GIT_DIFF_BYTES,
    GIT,
};
pub use rules::{
    decide as decide_step, decide_always_wait, decide_at_once, decide_memory, folder_matches,
    valid_folder_pattern, validate as validate_rules, Rule, Step, Verdict,
};
pub(crate) use store::new_id as new_conversation_id;
pub use store::valid_id;
pub use store::write_private;
pub use tasks::{History as TaskHistory, SavedTask, Version as TaskVersion, MAX_VERSIONS};
pub use turn::{Message, Opening};
pub use usage::ClaudeAccount;
pub use ways::start_command;

use crate::ai::answers::{day, fold, Remembered, Scope};
use crate::ai::{AiWork, Answer, Ask};
use crate::config::RunsOn;
use crate::followups::FollowUps;
use crate::journal::{steps, Journal, Who};
use crate::shell::Runner;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use store::{load, now, Conversation, Shared, Stored};

#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub conversation: String,
    pub prompt: String,
    pub task: Option<(String, Option<u32>)>,
}

#[derive(Debug, PartialEq)]
pub enum Refusal {
    Missing(String),
    Taken(String),
}

impl Refusal {
    pub fn message(&self) -> &str {
        match self {
            Refusal::Missing(m) | Refusal::Taken(m) => m,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Asked {
    Open(Value),
    Joined { conversation: String, ask: String },
}

fn missing(what: &str) -> Refusal {
    Refusal::Missing(format!("no such {what}"))
}

pub struct Dispatch {
    runner: Arc<dyn Runner>,
    commands: Mutex<HashMap<String, Vec<String>>>,
    relay: Vec<String>,
    shared: Arc<Shared>,
    memory: Memory,
    on_waiting: Mutex<Option<WaitingHook>>,
    on_withdrawn: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    told: Mutex<HashSet<String>>,
    journal: Journal,
    followups: Arc<FollowUps>,
    turn_limit: std::time::Duration,
}

pub type WaitingHook = Arc<dyn Fn(&str, bool) + Send + Sync>;

impl Dispatch {
    // Voice transcription runs its local commands through the same runner, so tests fake it.
    pub fn runner(&self) -> Arc<dyn Runner> {
        self.runner.clone()
    }

    pub fn new(runner: Arc<dyn Runner>, dir: PathBuf) -> Dispatch {
        mcp_config::remove_left_over(&dir);
        let chats = Mutex::new(load(&dir));
        let usage = |runs_on| {
            Shared::usage_file(&dir, runs_on)
                .and_then(|file| std::fs::read(file).ok())
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        };
        let (claude_usage, codex_usage) = (usage(RunsOn::Claude), usage(RunsOn::Codex));
        Dispatch {
            runner,
            commands: Mutex::new(HashMap::new()),
            // Read now: after an update the running program's path can name another file.
            relay: vec![
                std::env::current_exe()
                    .unwrap_or_else(|_| "yardbell".into())
                    .display()
                    .to_string(),
                relay::COMMAND.into(),
            ],
            memory: Memory::new(&dir),
            on_waiting: Mutex::new(None),
            on_withdrawn: Mutex::new(None),
            told: Mutex::new(HashSet::new()),
            journal: Journal::default(),
            turn_limit: turn::TURN_LIMIT,
            followups: Arc::new(FollowUps::load(dir.with_file_name("followups.json"))),
            shared: Arc::new(Shared {
                dir,
                chats,
                usage: Mutex::new(claude_usage),
                codex_usage: Mutex::new(codex_usage),
                codex_home: backend::codex::home(),
            }),
        }
    }

    pub fn with_journal(mut self, journal: Journal) -> Dispatch {
        self.journal = journal;
        self
    }

    // Called with a conversation's id each time it gains a step that waits for the person, and
    // whether that is the first since the conversation was last opened.
    pub fn on_waiting(&self, hook: WaitingHook) {
        *self.on_waiting.lock().expect("dispatch hook lock") = Some(hook);
    }

    // Called after a new message withdrew the steps that were waiting.
    pub fn on_withdrawn(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        *self.on_withdrawn.lock().expect("dispatch hook lock") = Some(hook);
    }

    fn withdrawn(&self) {
        let hook = self
            .on_withdrawn
            .lock()
            .expect("dispatch hook lock")
            .clone();
        if let Some(hook) = hook {
            hook();
        }
    }

    pub fn opened(&self, id: &str) {
        self.told.lock().expect("dispatch told lock").remove(id);
    }

    pub fn waiting(&self) -> usize {
        self.shared
            .lock()
            .values()
            .map(|c| actions::pending(&c.stored.events).count())
            .sum()
    }

    pub fn pending_steps(&self) -> Vec<(String, Value)> {
        let chats = self.shared.lock();
        let all = chats.values().map(|c| &c.stored);
        all.flat_map(|c| actions::pending(&c.events).map(|e| (c.id.clone(), e.clone())))
            .collect()
    }

    pub fn waiting_in(&self, id: &str) -> Option<(String, usize)> {
        let chats = self.shared.lock();
        let c = chats.get(id)?;
        Some((
            c.stored.title.clone(),
            actions::pending(&c.stored.events).count(),
        ))
    }

    fn gained_waiting(&self, id: &str) {
        let hook = self.on_waiting.lock().expect("dispatch hook lock").clone();
        if let Some(hook) = hook {
            let first = self
                .told
                .lock()
                .expect("dispatch told lock")
                .insert(id.to_string());
            hook(id, first);
        }
    }

    pub fn with_command(self, argv: Vec<String>) -> Dispatch {
        self.with_agent(RunsOn::Claude, argv)
    }

    pub fn with_agent(self, runs_on: RunsOn, argv: Vec<String>) -> Dispatch {
        let program = ways::way(runs_on.name()).map_or(runs_on.name(), |w| w.program);
        self.commands
            .lock()
            .expect("dispatch lock")
            .insert(program.to_string(), argv);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_turn_limit(mut self, limit: std::time::Duration) -> Dispatch {
        self.turn_limit = limit;
        self
    }

    #[cfg(test)]
    pub(crate) fn with_relay(mut self, argv: Vec<String>) -> Dispatch {
        self.relay = argv;
        self
    }

    pub fn with_codex_home(mut self, home: PathBuf) -> Dispatch {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.codex_home = Some(home);
        }
        self
    }

    // The MCP server saw a request from this conversation's agent, so the agent reached
    // Yardbell's tools.
    pub fn reached(&self, id: &str) {
        if let Some(c) = self.shared.lock().get_mut(id) {
            c.reached = true;
        }
    }

    pub fn codex_models(&self) -> Vec<String> {
        self.shared
            .codex_home
            .as_deref()
            .map(backend::codex::models)
            .unwrap_or_default()
    }

    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    pub fn list(&self) -> Value {
        let chats = self.shared.lock();
        let mut all: Vec<&Conversation> = chats.values().collect();
        all.sort_by(|a, b| b.stored.updated.cmp(&a.stored.updated));
        json!(all
            .iter()
            .map(|c| json!({
                "id": c.stored.id,
                "title": c.stored.title,
                "updated": c.stored.updated,
                "busy": c.busy,
                "waiting": actions::pending(&c.stored.events).count(),
                "trigger": c.stored.trigger.as_ref().map(|t| &t["name"]),
                "backend": c.stored.backend,
                "ai": c.stored.ai,
            }))
            .collect::<Vec<_>>())
    }

    pub fn tokens_of(&self, id: &str) -> Option<crate::pipeline::tokens::Tokens> {
        self.shared.lock().get(id)?.stored.tokens
    }

    pub fn get(&self, id: &str) -> Option<Value> {
        let chats = self.shared.lock();
        let c = chats.get(id)?;
        Some(json!({
            "id": c.stored.id,
            "title": c.stored.title,
            "updated": c.stored.updated,
            "events": c.stored.events,
            "sessions": c.stored.sessions,
            "busy": c.busy,
            "trigger": c.stored.trigger,
            "backend": c.stored.backend,
            "ai": c.stored.ai,
        }))
    }

    pub fn progress(
        &self,
        id: &str,
        runs: &[crate::pipeline::record::Run],
        view: &crate::state::StateView,
    ) -> Vec<progress::Progress> {
        let chats = self.shared.lock();
        let Some(c) = chats.get(id) else {
            return Vec::new();
        };
        let (events, sessions) = (&c.stored.events, &c.stored.sessions);
        progress::of(id, events, sessions, runs, view, chrono::Local::now())
    }

    // Where a session Dispatch started came from: the task it was given, and the saved task
    // that the conversation ran, from its trigger or from the message that asked for it.
    pub fn origin(&self, machine: &str, name: &str) -> Option<Origin> {
        let chats = self.shared.lock();
        let mut found: Vec<(&str, usize, &Conversation)> = chats
            .values()
            .filter_map(|c| {
                let i = c.stored.events.iter().rposition(|e| {
                    e["role"] == "action"
                        && e["tool"] == "start_session"
                        && e["result"]["session"]["machine"] == machine
                        && e["result"]["session"]["name"] == name
                })?;
                Some((c.stored.updated.as_str(), i, c))
            })
            .collect();
        found.sort_by(|a, b| b.0.cmp(a.0));
        let (_, i, c) = found.into_iter().next()?;
        let events = &c.stored.events;
        let task = |mark: &Value| {
            let task = mark["name"].as_str().filter(|n| !n.is_empty())?;
            Some((
                task.to_string(),
                mark["version"].as_u64().and_then(|v| u32::try_from(v).ok()),
            ))
        };
        let asked = events[..i]
            .iter()
            .rev()
            .find(|e| e["role"] == "user" && e["by"] != "yardbell");
        let from = asked.and_then(|e| task(&e["task"])).or_else(|| {
            let t = c.stored.trigger.as_ref()?;
            task(&json!({ "name": t["task"], "version": t["version"] }))
        });
        let input = &events[i]["input"];
        Some(Origin {
            conversation: c.stored.id.clone(),
            prompt: input["prompt"].as_str().unwrap_or_default().to_string(),
            task: from,
        })
    }

    pub fn triggered_busy(&self, trigger: &str) -> bool {
        self.shared.lock().values().any(|c| {
            c.busy
                && c.stored
                    .trigger
                    .as_ref()
                    .is_some_and(|t| t["name"] == trigger)
        })
    }

    pub fn event(&self, id: &str, index: usize) -> Option<Value> {
        self.shared
            .lock()
            .get(id)?
            .stored
            .events
            .get(index)
            .cloned()
    }

    pub fn step(&self, id: &str, action: &str) -> Option<Value> {
        let mut chats = self.shared.lock();
        actions::find(&mut chats.get_mut(id)?.stored.events, action).map(|a| a.clone())
    }

    pub fn pending(&self, id: &str) -> Vec<String> {
        self.shared
            .lock()
            .get(id)
            .map(|c| {
                actions::pending(&c.stored.events)
                    .filter_map(|e| e["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    // A conversation of its own for a step the person asks for outside one, such as a scan of a
    // folder started before any message.
    pub fn open_conversation(&self, title: &str) -> String {
        let id = store::new_id();
        let stamp = now();
        self.shared.lock().insert(
            id.clone(),
            Conversation::new(Stored {
                id: id.clone(),
                title: store::title_of(title),
                created: stamp.clone(),
                updated: stamp,
                ..Stored::default()
            }),
        );
        self.shared.save(&id);
        id
    }

    pub fn ai_conversation(&self, work: &AiWork) -> String {
        let id = {
            let mut chats = self.shared.lock();
            if let Some(id) = ai_conversation_in(&chats, &work.key) {
                return id;
            }
            let id = store::new_id();
            let stamp = now();
            chats.insert(
                id.clone(),
                Conversation::new(Stored {
                    id: id.clone(),
                    title: store::title_of(&work.title),
                    created: stamp.clone(),
                    updated: stamp,
                    ai: Some(work.clone()),
                    ..Stored::default()
                }),
            );
            id
        };
        self.shared.save(&id);
        id
    }

    pub fn follow(&self, id: &str, key: &str) {
        let added = {
            let mut chats = self.shared.lock();
            let Some(c) = chats.get_mut(id) else {
                return;
            };
            let added = !c.stored.follows.iter().any(|k| k == key);
            if added {
                c.stored.follows.push(key.to_string());
            }
            added
        };
        if added {
            self.shared.save(id);
        }
    }

    pub fn ai_conversation_of(&self, key: &str) -> Option<String> {
        ai_conversation_in(&self.shared.lock(), key)
    }

    pub fn ai_owner_of(&self, key: &str) -> Option<String> {
        ai_owner_in(&self.shared.lock(), key)
    }

    pub fn ai_work(&self, id: &str) -> Option<AiWork> {
        self.shared.lock().get(id)?.stored.ai.clone()
    }

    pub fn is_ai(&self, id: &str) -> bool {
        self.shared
            .lock()
            .get(id)
            .is_some_and(|c| c.stored.ai.is_some())
    }

    pub fn is_busy(&self, id: &str) -> bool {
        self.shared.lock().get(id).is_some_and(|c| c.busy)
    }

    #[cfg(test)]
    pub(crate) fn hold(&self, id: &str, busy: bool) {
        if let Some(c) = self.shared.lock().get_mut(id) {
            c.busy = busy;
        }
    }

    pub fn propose(
        &self,
        id: &str,
        tool: &str,
        input: Value,
        by: By,
        review: Option<ReviewOf>,
        rule: Option<&Rule>,
    ) -> Result<Value, Refusal> {
        let mut event = actions::event(tool, input, by, review.as_ref(), "pending", &now());
        if let Some(rule) = rule {
            event["rule"] = json!(rule);
        }
        self.pending_event(id, by, event)
    }

    // A card that says why it was made, as its trail shows it.
    pub fn propose_because(
        &self,
        id: &str,
        tool: &str,
        input: Value,
        by: By,
        review: Option<ReviewOf>,
        why: Option<&str>,
    ) -> Result<Value, Refusal> {
        let mut event = actions::event(tool, input, by, review.as_ref(), "pending", &now());
        if let Some(why) = why {
            event["why"] = json!(why);
        }
        self.pending_event(id, by, event)
    }

    fn pending_event(&self, id: &str, by: By, event: Value) -> Result<Value, Refusal> {
        self.shared.edit(id, |s| {
            s.events.push(event.clone());
            Ok(())
        })?;
        self.shared.send_live(id, &event);
        if by != By::You {
            self.gained_waiting(id);
        }
        Ok(event)
    }

    // A step that ran without asking: Dispatch already saw its result, so it is recorded as told.
    pub fn record(
        &self,
        id: &str,
        tool: &str,
        input: Value,
        review: Option<ReviewOf>,
        rule: Option<&Rule>,
        outcome: &Result<Value, String>,
    ) {
        self.record_as(id, tool, input, review, rule, outcome, By::Dispatch, None);
    }

    // The pipeline's steps are not Dispatch's, so Dispatch hears of them at its next turn.
    #[allow(clippy::too_many_arguments)]
    pub fn record_as(
        &self,
        id: &str,
        tool: &str,
        input: Value,
        review: Option<ReviewOf>,
        rule: Option<&Rule>,
        outcome: &Result<Value, String>,
        by: By,
        run_started: Option<&str>,
    ) {
        let at = now();
        let mut event = actions::event(tool, input, by, review.as_ref(), "auto", &at);
        if let Some(rule) = rule {
            event["rule"] = json!(rule);
        }
        if let Some(started) = run_started {
            event["run_started"] = json!(started);
        }
        event["result"] = actions::result(outcome, &at);
        event["told"] = json!(by != By::Pipeline);
        let recorded = self.shared.edit(id, |s| {
            track(s, &event);
            s.events.push(event.clone());
            Ok(())
        });
        if recorded.is_ok() {
            self.shared.send_live(id, &event);
        }
        let who = match by {
            By::You => Who::You,
            By::Dispatch => Who::Dispatch,
            By::Ai => Who::Ai,
            By::Pipeline => Who::Pipeline,
            By::Yardbell => Who::Yardbell,
        };
        self.journal.record(steps::ran(who, id, &event, outcome));
    }

    fn log(&self, id: &str, action: &str, entry: fn(&str, &Value) -> crate::journal::Entry) {
        if let Some(step) = self.step(id, action) {
            self.journal.record(entry(id, &step));
        }
    }

    // Claims the step for the person who approved it, so a second click or a second device
    // cannot run it again. Returns the tool and the input to run, edited or not.
    pub fn approve(
        &self,
        id: &str,
        action: &str,
        edited: Option<Value>,
    ) -> Result<(String, Value), Refusal> {
        let claimed = self.shared.edit(id, |s| {
            let a = undecided(&mut s.events, action)?;
            Ok(claimed(a, edited))
        })?;
        self.log(id, action, steps::approved);
        Ok(claimed)
    }

    // A review of code that has one already stays waiting and says so, unless the person asked for
    // it again. The check and the claim share one lock, so two approvals cannot both pass it.
    pub fn approve_review(
        &self,
        id: &str,
        action: &str,
        edited: Option<Value>,
        pin: &ReviewPin,
        outside: Option<&EarlierReview>,
        again: bool,
    ) -> Result<Result<(String, Value), Value>, Refusal> {
        let out = {
            let mut chats = self.shared.lock();
            let c = chats.get(id).ok_or_else(|| missing("conversation"))?;
            let step = c.stored.events.iter().find(|e| e["id"] == action);
            let asked = again || step.is_some_and(|e| e["review"]["again"] == true);
            let machine = step
                .and_then(|e| e["review"]["machine"].as_str())
                .unwrap_or_default();
            let earlier = (!asked)
                .then(|| earlier_review_in(&chats, machine, pin))
                .flatten()
                .or_else(|| outside.filter(|_| !asked).map(|e| e.told(pin)));
            let c = chats.get_mut(id).ok_or_else(|| missing("conversation"))?;
            let a = undecided(&mut c.stored.events, action)?;
            let out = match earlier {
                Some(earlier) => {
                    a["already"] = earlier;
                    Err(a.clone())
                }
                None => {
                    a["review"]["pin"] = json!(pin);
                    if let Some(o) = a.as_object_mut() {
                        o.remove("already");
                    }
                    Ok(claimed(a, edited))
                }
            };
            c.stored.updated = now();
            out
        };
        self.shared.save(id);
        if out.is_ok() {
            self.log(id, action, steps::approved);
        }
        Ok(out)
    }

    // The newest review of each branch, from every conversation. alive says whether a reviewer
    // session is still there.
    pub fn review_marks(&self, alive: &dyn Fn(&str, &str) -> bool) -> Vec<ReviewMark> {
        let chats = self.shared.lock();
        review::marks(
            chats
                .values()
                .map(|c| (c.stored.id.as_str(), c.stored.events.as_slice())),
            alive,
        )
    }

    // The same marks, for what is still to decide. A review that was decided keeps its place as
    // the newest of its branch, so an earlier one does not come back.
    pub fn review_marks_open(&self, alive: &dyn Fn(&str, &str) -> bool) -> Vec<ReviewMark> {
        let mut marks = self.review_marks(alive);
        let chats = self.shared.lock();
        for mark in &mut marks {
            let Some(c) = chats.get(&mark.conversation) else {
                continue;
            };
            let is_it = |e: &&Value| e["role"] == "review" && e["at"] == mark.at.as_str();
            let decided = |e: &Value| e["outcome"].is_object();
            if c.stored.events.iter().filter(is_it).any(decided) {
                mark.state = "decided";
            }
        }
        marks
    }

    // The sessions that are done with what they were asked, by their ids.
    pub fn finished(&self) -> std::collections::HashSet<String> {
        let chats = self.shared.lock();
        let all = chats.values().map(|c| &c.stored);
        all.flat_map(|c| c.sessions.iter().map(move |t| (&c.events, t)))
            .filter(|(events, t)| progress::is_finished(events, t))
            .map(|(_, t)| format!("{}:{}", t.machine, t.name))
            .collect()
    }

    pub fn is_reviewer(&self, machine: &str, name: &str) -> bool {
        self.shared.lock().values().any(|c| {
            c.stored
                .sessions
                .iter()
                .any(|t| t.review.is_some() && t.machine == machine && t.name == name)
        })
    }

    pub fn earlier_review(&self, machine: &str, pin: &ReviewPin) -> Option<Value> {
        earlier_review_in(&self.shared.lock(), machine, pin)
    }

    pub fn note_already(&self, id: &str, action: &str, earlier: Value) -> Result<Value, Refusal> {
        self.shared.edit(id, |s| {
            let a = actions::find(&mut s.events, action).ok_or_else(|| missing("step"))?;
            a["already"] = earlier;
            Ok(a.clone())
        })
    }

    pub fn reject(&self, id: &str, action: &str) -> Result<Value, Refusal> {
        let at = now();
        let rejected = self.shared.edit(id, |s| {
            let a = undecided(&mut s.events, action)?;
            a["status"] = json!("rejected");
            a["decided"] = json!(at);
            Ok(a.clone())
        })?;
        self.journal.record(steps::refused(id, &rejected));
        Ok(rejected)
    }

    pub fn ran(
        &self,
        id: &str,
        action: &str,
        outcome: &Result<Value, String>,
    ) -> Result<Value, Refusal> {
        let at = now();
        let event = self.shared.edit(id, |s| {
            let a = actions::find(&mut s.events, action).ok_or_else(|| missing("step"))?;
            a["result"] = actions::result(outcome, &at);
            let event = a.clone();
            track(s, &event);
            Ok(event)
        })?;
        match outcome {
            // A group's child that the rules allow was never approved by anybody.
            _ if event["status"] == "auto" => {
                let ran = steps::ran(Who::Dispatch, id, &event, outcome);
                self.journal.record(ran);
            }
            Err(e) => self.journal.record(steps::failed(id, &event, e)),
            Ok(_) => {}
        }
        Ok(event)
    }

    pub fn answered(
        &self,
        id: &str,
        index: usize,
        key: &str,
        label: &str,
    ) -> Result<Value, Refusal> {
        let at = now();
        self.shared.edit(id, |s| {
            let card = s
                .events
                .get_mut(index)
                .filter(|e| e["role"] == "session")
                .ok_or_else(|| missing("question"))?;
            if let Some(earlier) = card["answer"]["label"].as_str() {
                return Err(Refusal::Taken(format!(
                    "it was already answered with {earlier}"
                )));
            }
            card["answer"] = json!({ "key": key, "label": label, "at": at });
            Ok(card.clone())
        })
    }

    pub fn open_question(
        &self,
        machine: &str,
        name: &str,
        is_it: &dyn Fn(&str) -> bool,
    ) -> Option<(String, usize)> {
        let of = |e: &Value| e["role"] == "session" && e["machine"] == machine && e["name"] == name;
        self.shared.lock().values().find_map(|c| {
            let mut events = c.stored.events.iter();
            let index = events.rposition(of)?;
            let card = &c.stored.events[index];
            let open = card["state"] == "blocked" && !card["answer"].is_object();
            (open && is_it(card["screen"].as_str()?)).then(|| (c.stored.id.clone(), index))
        })
    }

    pub fn ask_person(
        &self,
        id: &str,
        ask: &Ask,
        scope: Option<&Scope>,
        earlier: Option<&Remembered>,
    ) -> Result<Asked, Refusal> {
        let key = fold(&ask.about);
        let scope = scope.map_or(Value::Null, |s| json!(s));
        let at = now();
        let (asked, event) = {
            let mut chats = self.shared.lock();
            if !chats.contains_key(id) {
                return Err(missing("conversation"));
            }
            let open = match scope.is_null() {
                true => None,
                false => open_ask_on(&chats, &key, &scope),
            };
            let event = match &open {
                Some((conversation, _)) if conversation == id => None,
                Some((conversation, open)) if !joins(&chats[id], conversation, open) => None,
                Some((conversation, open)) => Some(json!({
                    "role": "ask",
                    "id": actions::new_id(),
                    "about": ask.about.trim(),
                    "key": key,
                    "scope": scope,
                    "question": ask.question.trim(),
                    "status": "joined",
                    "with": { "conversation": conversation, "ask": open },
                    "at": at,
                })),
                None => Some(open_event(ask, &key, scope, earlier, &at)),
            };
            if let Some(event) = &event {
                let c = chats.get_mut(id).expect("conversation exists");
                c.stored.events.push(event.clone());
                c.stored.updated = at;
            }
            let asked = match open {
                Some((conversation, ask)) => Asked::Joined { conversation, ask },
                None => Asked::Open(event.clone().expect("an open ask")),
            };
            (asked, event)
        };
        if let Some(event) = event {
            self.shared.save(id);
            self.shared.send_live(id, &event);
        }
        Ok(asked)
    }

    // Answering or dismissing the card answers every ticket that waits on it.
    pub fn settle_joined(&self, id: &str, ask: &str, settled: &Value) -> Vec<String> {
        let changed: Vec<String> = {
            let mut chats = self.shared.lock();
            let at = now();
            chats
                .values_mut()
                .filter(|c| c.stored.id != id)
                .filter_map(|c| {
                    let mut settles = false;
                    for e in c.stored.events.iter_mut().filter(|e| waits_on(e, id, ask)) {
                        e["status"] = settled["status"].clone();
                        if let Some(answer) = settled.get("answer") {
                            e["answer"] = answer.clone();
                        }
                        settles = true;
                    }
                    settles.then(|| {
                        c.stored.updated = at.clone();
                        c.stored.id.clone()
                    })
                })
                .collect()
        };
        for c in &changed {
            self.shared.save(c);
        }
        changed
    }

    pub fn dismiss_ask(&self, id: &str, ask: &str) -> Result<Value, Refusal> {
        let at = now();
        self.shared.edit(id, |s| {
            let event = s
                .events
                .iter_mut()
                .find(|e| e["role"] == "ask" && e["id"] == ask)
                .ok_or_else(|| missing("question"))?;
            if !is_open_ask(event) {
                return Err(Refusal::Taken("it was already answered".into()));
            }
            event["status"] = json!("dismissed");
            event["dismissed_at"] = json!(at);
            Ok(event.clone())
        })
    }

    pub fn open_asks(&self) -> Vec<(String, Value)> {
        let chats = self.shared.lock();
        let mut open: Vec<(String, Value)> = chats
            .values()
            .flat_map(|c| {
                let asks = c.stored.events.iter().filter(|e| is_open_ask(e));
                asks.map(|e| (c.stored.id.clone(), e.clone()))
            })
            .collect();
        open.sort_by(|a, b| a.1["at"].as_str().cmp(&b.1["at"].as_str()));
        open
    }

    // A session the AI started is part of the work it asks about.
    pub fn asked_by_ai(&self) -> Vec<String> {
        let chats = self.shared.lock();
        let asking = chats
            .values()
            .filter(|c| c.stored.events.iter().any(is_waiting_ask));
        asking
            .filter_map(|c| Some((c.stored.ai.as_ref()?, &c.stored)))
            .flat_map(|(work, stored)| {
                let started = stored
                    .sessions
                    .iter()
                    .map(|t| crate::agent_mode::session_key(&t.machine, &t.name));
                std::iter::once(work.key.clone())
                    .chain(stored.follows.iter().cloned())
                    .chain(started)
            })
            .collect()
    }

    pub fn open_asks_in(&self, id: &str) -> usize {
        let chats = self.shared.lock();
        chats.get(id).map_or(0, |c| {
            c.stored.events.iter().filter(|e| is_waiting_ask(e)).count()
        })
    }

    pub fn ask_event(&self, id: &str, ask: &str) -> Option<Value> {
        let chats = self.shared.lock();
        let mut events = chats.get(id)?.stored.events.iter();
        events
            .find(|e| e["role"] == "ask" && e["id"] == ask)
            .cloned()
    }

    pub fn answer_ask(&self, id: &str, ask: &str, answer: &Answer) -> Result<Value, Refusal> {
        let at = now();
        self.shared.edit(id, |s| {
            let event = s
                .events
                .iter_mut()
                .find(|e| e["role"] == "ask" && e["id"] == ask)
                .ok_or_else(|| missing("question"))?;
            answer_in(event, answer, &at)
        })
    }

    pub fn hand_back(&self, id: &str, summary: &Value) -> Result<Value, Refusal> {
        let text = |field: &str| {
            summary[field]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let event = json!({
            "role": "ready",
            "changes": text("changes"),
            "tested": text("tested"),
            "check": text("check"),
            "risk": text("risk"),
            "decided": text("decided"),
            "at": now(),
        });
        self.shared.edit(id, |s| {
            if s.ai.is_none() {
                return Err(Refusal::Missing("not the AI's conversation".into()));
            }
            s.events.push(event.clone());
            Ok(())
        })?;
        self.shared.send_live(id, &event);
        Ok(event)
    }

    pub fn latest_ready(&self, id: &str) -> Option<Value> {
        let chats = self.shared.lock();
        let mut events = chats.get(id)?.stored.events.iter();
        let ready = events.rfind(|e| e["role"] == "ready")?;
        let waits = ready.get("sent_back").is_none() && ready.get("taken").is_none();
        waits.then(|| ready.clone())
    }

    // Work the person takes over is theirs: the AI's questions about it close, and its summary
    // no longer waits for them, so nothing on Now offers to send it back to the AI.
    pub fn took_over(&self, id: &str) -> Result<Vec<Value>, Refusal> {
        if self.open_asks_in(id) == 0 && self.latest_ready(id).is_none() {
            return Ok(Vec::new());
        }
        let at = now();
        let (changed, handed) = {
            let mut chats = self.shared.lock();
            if !chats.contains_key(id) {
                return Err(missing("conversation"));
            }
            let handed = hand_on_all(&mut chats, id);
            let s = &mut chats.get_mut(id).expect("conversation exists").stored;
            let mut changed = Vec::new();
            for ask in s.events.iter_mut().filter(|e| is_waiting_ask(e)) {
                ask["status"] = json!("closed");
                ask["closed"] = json!({ "why": TAKEN_OVER, "at": at });
                changed.push(ask.clone());
            }
            let ready = s.events.iter_mut().rfind(|e| e["role"] == "ready");
            if let Some(ready) = ready.filter(|r| r.get("sent_back").is_none()) {
                if ready.get("taken").is_none() {
                    ready["taken"] = json!({ "at": at });
                    changed.push(ready.clone());
                }
            }
            s.updated = at.clone();
            (changed, handed)
        };
        self.shared.save(id);
        for c in &handed {
            self.shared.save(c);
        }
        Ok(changed)
    }

    // Sent back, the summary is no longer what waits for the person, so Now stops showing it.
    pub fn send_back(&self, id: &str, line: &str) -> Result<Option<Value>, Refusal> {
        let at = now();
        self.shared.edit(id, |s| {
            let mut events = s.events.iter_mut();
            let Some(ready) = events.rfind(|e| e["role"] == "ready") else {
                return Ok(None);
            };
            if ready.get("taken").is_some() {
                return Err(Refusal::Taken(YOURS_NOW.into()));
            }
            if ready.get("sent_back").is_some() {
                return Ok(None);
            }
            ready["sent_back"] = json!({ "line": line, "at": at });
            Ok(Some(ready.clone()))
        })
    }

    pub fn review_outcome(&self, id: &str, index: usize, outcome: Value) -> Result<Value, Refusal> {
        let at = now();
        let review = self.shared.edit(id, |s| {
            let review = s
                .events
                .get_mut(index)
                .filter(|e| e["role"] == "review")
                .ok_or_else(|| missing("review"))?;
            if review["outcome"].is_object() {
                return Err(Refusal::Taken("this review was already handled".into()));
            }
            review["outcome"] = outcome;
            review["outcome"]["at"] = json!(at);
            Ok(review.clone())
        })?;
        self.journal.record(steps::settled(id, &review));
        Ok(review)
    }

    pub fn observe(&self, view: &crate::state::StateView) -> Vec<Change> {
        self.observe_at(view, chrono::Local::now())
    }

    pub fn observe_at(
        &self,
        view: &crate::state::StateView,
        at: chrono::DateTime<chrono::Local>,
    ) -> Vec<Change> {
        let mut found = Vec::new();
        let mut touched = Vec::new();
        {
            let mut chats = self.shared.lock();
            for c in chats.values_mut() {
                let before = c.stored.sessions.clone();
                found.extend(follow::changes(
                    &c.stored.id,
                    &mut c.stored.sessions,
                    view,
                    at,
                ));
                if c.stored.sessions != before {
                    touched.push(c.stored.id.clone());
                }
            }
        }
        for id in touched {
            self.shared.save(&id);
        }
        found
    }

    // A session whose agent only waits for a command it left running is not done, so it gets no
    // card yet. A report that is already written counts whatever still runs.
    fn is_news(&self, change: &Change, heard: &Heard) -> bool {
        let news = {
            let mut chats = self.shared.lock();
            let Some(c) = chats.get_mut(&change.conversation) else {
                return true;
            };
            let said = heard.turn.as_ref().map_or("", |t| t.text.as_str());
            let finished = match &change.review {
                Some(of) if of.scan_kind().is_some() => review::parse_scan(said).is_some(),
                Some(_) => review::parse(said).is_some(),
                None => group::finished(&c.stored.events, &change.machine, &change.name, said),
            };
            let followed = &mut c.stored.sessions;
            let Some(t) = followed
                .iter_mut()
                .find(|t| t.is(&change.machine, &change.name))
            else {
                return true;
            };
            t.heard(change, heard.turn.as_ref(), finished, chrono::Local::now())
        };
        self.shared.save(&change.conversation);
        news
    }

    pub fn report(&self, change: &Change, heard: impl Into<Heard>) {
        let heard = heard.into();
        if !self.is_news(change, &heard) {
            return;
        }
        let heard = &self.take_follow_ups(change, heard);
        if self.group_report(change, heard) {
            return;
        }
        let event = self
            .review_result(change, heard)
            .unwrap_or_else(|| follow::event(change, heard));
        self.tell(change, event);
    }

    fn tell(&self, change: &Change, event: Value) {
        if event["role"] == "review" {
            let reviewed = steps::reviewed(&change.conversation, &event);
            self.journal.record(reviewed);
        }
        self.shared.push(&change.conversation, event);
        self.shared.save(&change.conversation);
    }

    // A review's card also gets its screenshots and the start of its diff, read from the
    // reviewer's machine before the card is shown. A scan has neither.
    pub async fn report_from(
        &self,
        change: &Change,
        heard: impl Into<Heard>,
        folders: &crate::folders::Folders,
        m: &crate::config::Machine,
    ) {
        let heard = heard.into();
        if !self.is_news(change, &heard) {
            return;
        }
        let heard = &self.take_follow_ups(change, heard);
        if self.group_report(change, heard) {
            return;
        }
        let event = match self.review_result(change, heard) {
            Some(scan) if scan["of"]["scan"].is_string() => scan,
            Some(review) => {
                let store = self.evidence_dir(&change.conversation);
                let mut card = review::gather(review, &store, folders, m).await;
                if let Some(read) = change.review.as_ref().and_then(|of| of.pin.as_ref()) {
                    let path = change.review.as_ref().map_or("", |of| of.path.as_str());
                    let now = review::read_pin(folders, m, path).await;
                    card["read_changed"] = json!(review::pin_standing(read, &now));
                }
                card
            }
            None => follow::event(change, heard),
        };
        self.tell(change, event);
    }

    // The result of a review that the Reviews page keeps too, for the conversation that asked.
    pub async fn post_review(
        &self,
        id: &str,
        card: Value,
        folders: &crate::folders::Folders,
        m: &crate::config::Machine,
    ) {
        if !self.shared.lock().contains_key(id) {
            return;
        }
        let card = review::gather(card, &self.evidence_dir(id), folders, m).await;
        self.shared.push(id, card);
        self.shared.save(id);
    }

    // Nothing came of a review, so the step that asked for it failed after all.
    pub fn review_failed(&self, id: &str, review: &str, why: &str) {
        let at = now();
        let failed = self.shared.edit(id, |s| {
            let asked = |e: &&mut Value| e["role"] == "action" && e["result"]["review"] == review;
            for step in s.events.iter_mut().filter(asked) {
                step["result"] = actions::result(&Err(format!("no review came: {why}")), &at);
                step["result"]["review"] = json!(review);
                step["told"] = json!(false);
            }
            Ok(())
        });
        if let Err(e) = failed {
            tracing::debug!("a failed review has no conversation left: {}", e.message());
        }
    }

    // The same decision, made on the Reviews page.
    pub fn review_settled(&self, id: &str, review: &str, outcome: &Value) {
        let card = self.shared.lock().get(id).and_then(|c| {
            let is_open = |e: &Value| {
                e["role"] == "review" && e["review"] == review && e["outcome"].is_null()
            };
            c.stored.events.iter().position(is_open)
        });
        if let Some(card) = card {
            let _ = self.review_outcome(id, card, outcome.clone());
        }
    }

    fn evidence_dir(&self, id: &str) -> PathBuf {
        self.shared.dir.join("evidence").join(id)
    }

    pub fn attachment(&self, id: &str, file: &str) -> Option<(AttachmentKind, Vec<u8>)> {
        let listed = self
            .shared
            .lock()
            .get(id)?
            .stored
            .events
            .iter()
            .filter(|e| e["role"] == "user")
            .filter_map(|e| e["attachments"].as_array())
            .flatten()
            .any(|a| a["file"] == file);
        listed
            .then(|| attachments::read(&self.shared.dir, id, file))
            .flatten()
    }

    pub fn evidence(&self, id: &str, card: usize, file: &str) -> Option<Vec<u8>> {
        let review = self.event(id, card).filter(|e| e["role"] == "review")?;
        let listed = review["evidence"]
            .as_array()?
            .iter()
            .any(|e| e["file"] == file);
        (listed && review::valid_evidence_file(file))
            .then(|| std::fs::read(self.evidence_dir(id).join(file)).ok())
            .flatten()
    }

    // A reviewer that finished with its report gives a review result instead of a session card,
    // once: the same report seen again, after the person typed into the reviewer, is a card.
    // A scanner's report is read the same way, from its own block.
    fn review_result(&self, change: &Change, heard: &Heard) -> Option<Value> {
        let of = change.review.as_ref().filter(|_| change.state == "idle")?;
        let report = match of.scan_kind() {
            Some(_) => heard.find(review::parse_scan)?.to_scan_json(),
            None => heard.find(review::parse)?.to_json(),
        };
        let chats = self.shared.lock();
        let earlier = chats
            .get(&change.conversation)?
            .stored
            .events
            .iter()
            .rev()
            .find(|e| {
                e["role"] == "review" && e["machine"] == change.machine && e["name"] == change.name
            });
        let same = |e: &Value| {
            ["verdict", "summary", "findings"]
                .iter()
                .all(|k| e[k] == report[k])
        };
        if earlier.is_some_and(same) {
            return None;
        }
        let mut event = json!({
            "role": "review",
            "machine": change.machine,
            "name": change.name,
            "path": change.path,
            "of": of,
            "at": now(),
        });
        for key in ["verdict", "summary", "findings"] {
            event[key] = report[key].clone();
        }
        if report["change"].is_object() {
            event["change"] = report["change"].clone();
        }
        Some(event)
    }

    pub fn stop_all(&self) -> usize {
        let answering: Vec<_> = self
            .shared
            .lock()
            .values_mut()
            .filter_map(|c| c.answering.take())
            .collect();
        for turn in &answering {
            turn.cancel.notify_one();
        }
        answering.len()
    }

    pub fn stop(&self, id: &str) {
        let turn = self
            .shared
            .lock()
            .get_mut(id)
            .and_then(|c| c.answering.take());
        if let Some(turn) = turn {
            turn.cancel.notify_one();
        }
    }

    // The conversation whose agent holds this token: it is answering, and nobody pressed Stop.
    pub fn conversation_of(&self, token: &str) -> Option<String> {
        self.shared
            .lock()
            .iter()
            .find(|(_, c)| {
                let turn = c.answering.as_ref();
                turn.is_some_and(|t| crate::mcp::token_matches(&t.token, token))
            })
            .map(|(id, _)| id.clone())
    }

    #[cfg(test)]
    pub(crate) fn token_of(&self, id: &str) -> Option<String> {
        let chats = self.shared.lock();
        chats.get(id)?.answering.as_ref().map(|t| t.token.clone())
    }

    #[cfg(test)]
    pub(crate) fn is_running(&self, id: &str) -> bool {
        self.token_of(id).is_some()
    }

    // Agents run in sessions of their own, so nothing else ends them with the server.
    pub fn end_agents(&self) {
        let mut answering = Vec::new();
        for (id, c) in self.shared.lock().iter_mut() {
            c.answering = None;
            if c.busy {
                answering.push((id.clone(), c.started.take()));
            }
        }
        for (id, started) in answering {
            if let Some(started) = started {
                started.end();
            }
            mcp_config::forget_token(&self.shared.dir, &id);
        }
    }

    // Lets a test call a tool as a conversation whose turn has ended.
    #[cfg(test)]
    pub(crate) fn pretend_running(&self, id: &str, running: bool) {
        if let Some(c) = self.shared.lock().get_mut(id) {
            c.answering = running.then(|| store::Answering {
                cancel: Arc::new(tokio::sync::Notify::new()),
                token: crate::mcp::new_token(),
            });
        }
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let handed = {
            let mut chats = self.shared.lock();
            match chats.get(id) {
                None => return Err("no such conversation".into()),
                Some(c) if c.busy => {
                    return Err("this conversation is still answering, stop it first".into())
                }
                Some(_) => {
                    let handed = hand_on_all(&mut chats, id);
                    chats.remove(id);
                    handed
                }
            }
        };
        for c in &handed {
            self.shared.save(c);
        }
        self.opened(id);
        self.forget_turn_files(id);
        let _ = std::fs::remove_dir_all(self.evidence_dir(id));
        let _ = std::fs::remove_dir_all(attachments::folder(&self.shared.dir, id));
        match std::fs::remove_file(self.shared.file(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("could not delete the conversation: {e}"))
            }
            _ => Ok(()),
        }
    }

    pub fn clear(&self) -> Result<usize, String> {
        let idle: Vec<String> = self
            .shared
            .lock()
            .values()
            .filter(|c| !c.busy)
            .map(|c| c.stored.id.clone())
            .collect();
        for id in &idle {
            self.delete(id)?;
        }
        Ok(self.shared.lock().len())
    }
}

fn claimed(a: &mut Value, edited: Option<Value>) -> (String, Value) {
    match edited.filter(|input| *input != a["input"]) {
        Some(input) => {
            a["original"] = a["input"].take();
            a["input"] = input;
            a["status"] = json!("edited");
        }
        None => a["status"] = json!("approved"),
    }
    a["decided"] = json!(now());
    (
        a["tool"].as_str().unwrap_or_default().to_string(),
        a["input"].clone(),
    )
}

// A reviewer that went quiet or ended without a report is not running, so it blocks nothing.
fn earlier_review_in(
    chats: &HashMap<String, store::Conversation>,
    machine: &str,
    pin: &ReviewPin,
) -> Option<Value> {
    chats.values().find_map(|c| {
        let running = c.stored.sessions.iter().filter_map(|t| {
            let of = t.review.as_ref()?;
            matches!(t.last.as_str(), "" | "working" | "blocked")
                .then(|| (t.name.clone(), json!(of)))
        });
        review::earlier_in(&c.stored.id, &c.stored.events, running, machine, pin)
    })
}

fn ai_owner_in(chats: &HashMap<String, Conversation>, key: &str) -> Option<String> {
    let ai = || chats.values().filter(|c| c.stored.ai.is_some());
    if let Some(c) = ai().find(|c| c.stored.ai.as_ref().is_some_and(|w| w.key == key)) {
        return Some(c.stored.id.clone());
    }
    ai().find(|c| c.stored.follows.iter().any(|k| k == key))
        .map(|c| c.stored.id.clone())
}

// A session the AI started belongs to the conversation that started it, so it never gets a second.
fn ai_conversation_in(chats: &HashMap<String, Conversation>, key: &str) -> Option<String> {
    if let Some(id) = ai_owner_in(chats, key) {
        return Some(id);
    }
    if !key.starts_with("session:") {
        return None;
    }
    let ai = || chats.values().filter(|c| c.stored.ai.is_some());
    ai().filter(|c| {
        c.stored
            .sessions
            .iter()
            .any(|t| crate::agent_mode::session_key(&t.machine, &t.name) == key)
    })
    .max_by(|a, b| a.stored.updated.cmp(&b.stored.updated))
    .map(|c| c.stored.id.clone())
}

fn undecided<'a>(events: &'a mut [Value], action: &str) -> Result<&'a mut Value, Refusal> {
    let a = actions::find(events, action).ok_or_else(|| missing("step"))?;
    match a["status"].as_str().unwrap_or_default() {
        "pending" => Ok(a),
        "withdrawn" => Err(Refusal::Taken(
            "this step was withdrawn when you sent a new message".into(),
        )),
        decided => Err(Refusal::Taken(format!("this step was already {decided}"))),
    }
}

// A session started by an approved step is followed like one Dispatch started itself, and a
// reviewer keeps what it reviews.
fn track(stored: &mut Stored, action: &Value) {
    if action["tool"] != "start_session" {
        return;
    }
    let Some(mut t) = follow::started(&action["result"]["session"]) else {
        return;
    };
    t.review = serde_json::from_value(action["review"].clone()).ok();
    t.since = now();
    let known = stored
        .sessions
        .iter_mut()
        .find(|s| s.is(&t.machine, &t.name));
    match known {
        Some(earlier) => *earlier = t,
        None => stored.sessions.push(t),
    }
}

const TAKEN_OVER: &str = "You took this over";
pub const YOURS_NOW: &str = "It is yours now. Hand it to the AI first.";

fn is_open_ask(event: &Value) -> bool {
    event["role"] == "ask" && event["status"] == "open"
}

fn is_waiting_ask(event: &Value) -> bool {
    event["role"] == "ask" && matches!(event["status"].as_str(), Some("open" | "joined"))
}

fn waits_on(event: &Value, conversation: &str, ask: &str) -> bool {
    event["role"] == "ask"
        && event["status"] == "joined"
        && event["with"]["conversation"] == conversation
        && event["with"]["ask"] == ask
}

fn open_event(ask: &Ask, key: &str, scope: Value, earlier: Option<&Remembered>, at: &str) -> Value {
    let mut event = json!({
        "role": "ask",
        "id": actions::new_id(),
        "about": ask.about.trim(),
        "key": key,
        "scope": scope,
        "question": ask.question.trim(),
        "found": ask.found.trim(),
        "advice": ask.advice.trim(),
        "why": ask.why.trim(),
        "choices": ask.choices,
        "status": "open",
        "at": at,
    });
    if !ask.again.trim().is_empty() {
        event["again"] = json!(ask.again.trim());
    }
    if let Some(r) = earlier {
        event["earlier"] = json!({
            "id": r.id,
            "answer": r.answer,
            "dismissed": r.dismissed,
            "day": day(&r.at),
        });
    }
    event
}

fn open_ask_on(
    chats: &HashMap<String, Conversation>,
    key: &str,
    scope: &Value,
) -> Option<(String, String)> {
    chats.values().find_map(|c| {
        let mut events = c.stored.events.iter();
        let open = events.find(|e| is_open_ask(e) && e["key"] == key && e["scope"] == *scope)?;
        Some((c.stored.id.clone(), open["id"].as_str()?.to_string()))
    })
}

fn joins(asking: &Conversation, conversation: &str, ask: &str) -> bool {
    !asking
        .stored
        .events
        .iter()
        .any(|e| waits_on(e, conversation, ask))
}

// The card belongs to the ask, not the conversation: when the asking conversation stops waiting,
// the oldest ticket joined to it takes the card over and the rest wait on that one.
fn hand_on(chats: &mut HashMap<String, Conversation>, id: &str, ask: &str) -> Vec<String> {
    let Some(open) = chats.get(id).and_then(|c| {
        let mut events = c.stored.events.iter();
        events
            .find(|e| e["role"] == "ask" && e["id"] == ask)
            .cloned()
    }) else {
        return Vec::new();
    };
    let mut waiting: Vec<(String, String, String)> = chats
        .values()
        .filter(|c| c.stored.id != id)
        .flat_map(|c| {
            let events = c.stored.events.iter().filter(|e| waits_on(e, id, ask));
            events.map(|e| {
                let at = e["at"].as_str().unwrap_or_default().to_string();
                let ask = e["id"].as_str().unwrap_or_default().to_string();
                (at, c.stored.id.clone(), ask)
            })
        })
        .collect();
    waiting.sort();
    let Some((_, heir, heir_ask)) = waiting.first().cloned() else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    for (_, conversation, joined) in &waiting {
        let Some(c) = chats.get_mut(conversation) else {
            continue;
        };
        let mut events = c.stored.events.iter_mut();
        let Some(event) = events.find(|e| e["role"] == "ask" && e["id"] == joined.as_str()) else {
            continue;
        };
        if *conversation == heir {
            event["status"] = json!("open");
            if let Some(fields) = event.as_object_mut() {
                fields.remove("with");
            }
            for field in ["found", "advice", "why", "choices", "earlier", "again"] {
                if let Some(value) = open.get(field) {
                    event[field] = value.clone();
                }
            }
        } else {
            event["with"] = json!({ "conversation": heir, "ask": heir_ask });
        }
        changed.push(conversation.clone());
    }
    changed
}

fn hand_on_all(chats: &mut HashMap<String, Conversation>, id: &str) -> Vec<String> {
    let open: Vec<String> = chats.get(id).map_or_else(Vec::new, |c| {
        let asks = c.stored.events.iter().filter(|e| is_open_ask(e));
        asks.filter_map(|e| Some(e["id"].as_str()?.to_string()))
            .collect()
    });
    let mut changed: Vec<String> = open
        .iter()
        .flat_map(|ask| hand_on(chats, id, ask))
        .collect();
    changed.sort();
    changed.dedup();
    changed
}

fn answer_in(event: &mut Value, answer: &Answer, at: &str) -> Result<Value, Refusal> {
    if !is_waiting_ask(event) {
        return Err(Refusal::Taken("it was already answered".into()));
    }
    let mut given = json!({ "at": at });
    if let Some(key) = &answer.key {
        let choices = event["choices"].as_array().cloned().unwrap_or_default();
        let choice = choices
            .iter()
            .find(|c| c["key"] == key.as_str())
            .ok_or_else(|| missing("choice"))?;
        given["key"] = json!(key);
        given["label"] = choice["label"].clone();
    }
    if let Some(text) = &answer.text {
        given["text"] = json!(text.trim());
    }
    event["status"] = json!("answered");
    event["answer"] = given;
    Ok(event.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::config::DispatchSettings;
    use crate::testing::FakeRunner;
    use std::path::Path;
    use tokio::sync::mpsc;

    fn fake_script(dir: &Path, name: &str, shell: &str, script: &str) -> String {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("{name}-{n}"));
        std::fs::write(&path, format!("#!{shell}\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        path.display().to_string()
    }

    // Run by a shell rather than exec'd, since a script written a moment ago can still be open in
    // a process another test is forking ("Text file busy").
    pub(super) fn fake_argv(dir: &Path, name: &str, shell: &str, script: &str) -> Vec<String> {
        vec![shell.into(), fake_script(dir, name, shell, script)]
    }

    pub(crate) fn fake_claude(dir: &Path, script: &str) -> Dispatch {
        Dispatch::new(Arc::new(FakeRunner::default()), dir.join("dispatch"))
            .with_command(fake_argv(dir, "claude", "/bin/sh", script))
    }

    pub(crate) async fn drain(mut rx: mpsc::Receiver<Value>) -> Vec<Value> {
        let mut all = Vec::new();
        while let Some(event) = rx.recv().await {
            all.push(event);
        }
        all
    }

    fn view(activity: Option<crate::snapshot::Activity>, name: &str) -> crate::state::StateView {
        use crate::state::{MachineView, SessionView, StateView};
        StateView {
            agents: vec![],
            default_agent: "claude".into(),
            machines: vec![MachineView {
                name: "hp".into(),
                up: true,
                reason: None,
                last_seen: None,
                local: true,
                health: None,
                accounts: Vec::new(),
                mesh_on: None,
            }],
            folders: vec![],
            sessions: activity
                .into_iter()
                .map(|activity| SessionView {
                    merge_asked: None,
                    driver: None,
                    cwd: String::new(),
                    pull_why: None,
                    id: "x".into(),
                    machine: "hp".into(),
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
                    path: String::new(),
                    worktree: false,
                    setup: None,
                    stopped: None,
                    review: None,
                    resets: None,
                })
                .collect(),
            ended: vec![],
            host_terminal: crate::config::HostTerminal::None,
            mesh: None,
            server: None,
            proposals: 0,
            waiting: 0,
            runs_waiting: 0,
            reviews_waiting: 0,
        }
    }

    pub(super) async fn conversation(dispatch: &Dispatch, text: &str) -> String {
        let (id, rx) = dispatch
            .ask(None, text, 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        drain(rx).await;
        id
    }

    pub(crate) fn start_input() -> Value {
        json!({ "machine": "hp", "folder": "app", "branch": "eng-1", "prompt": "fix it" })
    }

    #[test]
    fn keys_an_earlier_yardbell_left_in_files_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = dir.path().join("dispatch");
        let kept = dispatch.join("memory.json");
        let left = [dispatch.join("mcp.json"), dispatch.join("mcp/abc.json")];
        std::fs::create_dir_all(dispatch.join("mcp")).unwrap();
        for file in left.iter().chain([&kept]) {
            std::fs::write(file, "{}").unwrap();
        }
        Dispatch::new(Arc::new(FakeRunner::default()), dispatch.clone());
        assert!(left.iter().all(|f| !f.exists()));
        assert!(kept.exists());
    }

    #[tokio::test]
    async fn approved_sessions_are_followed_into_the_conversation() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let script = format!(
            r#"printf '%s\n' "$@" > {}
echo '{{"type":"system","subtype":"init","session_id":"s1"}}'
echo '{{"type":"result","is_error":false,"result":"ok"}}'"#,
            args.display()
        );
        let dispatch = fake_claude(dir.path(), &script);
        let (id, rx) = dispatch
            .ask(None, "fix it", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        drain(rx).await;
        let step = dispatch
            .propose(
                &id,
                "start_session",
                start_input(),
                By::Dispatch,
                None,
                None,
            )
            .unwrap();
        let step_id = step["id"].as_str().unwrap();
        assert_eq!(step["status"], "pending");
        assert_eq!(dispatch.list()[0]["waiting"], 1);
        assert!(dispatch.get(&id).unwrap()["sessions"]
            .as_array()
            .unwrap()
            .is_empty());
        let (tool, input) = dispatch.approve(&id, step_id, None).unwrap();
        assert_eq!((tool.as_str(), input), ("start_session", start_input()));
        let done = dispatch
            .ran(
                &id,
                step_id,
                &Ok(json!({ "machine": "hp", "name": "hp-app", "path": "/r/app" })),
            )
            .unwrap();
        assert_eq!(done["status"], "approved");
        assert_eq!(done["result"]["session"]["name"], "hp-app");
        assert_eq!(dispatch.list()[0]["waiting"], 0);
        assert_eq!(dispatch.get(&id).unwrap()["sessions"][0]["name"], "hp-app");

        assert!(dispatch
            .observe(&view(Some(Activity::Active), "hp-app"))
            .is_empty());
        let changes = dispatch.observe(&view(Some(Activity::Blocked), "hp-app"));
        assert_eq!(changes.len(), 1);
        dispatch.report(&changes[0], "Run the migration?\n ❯ 1. Yes\n   2. No");
        let events = dispatch.get(&id).unwrap()["events"].clone();
        let index = events.as_array().unwrap().len() - 1;
        let card = &events[index];
        assert_eq!(card["role"], "session");
        assert_eq!(card["state"], "blocked");
        assert_eq!(card["options"][1]["label"], "No");
        assert!(card.get("review").is_none());

        let answered = dispatch.answered(&id, index, "2", "No").unwrap();
        assert_eq!(answered["answer"]["label"], "No");
        assert_eq!(
            dispatch.answered(&id, index, "1", "Yes"),
            Err(Refusal::Taken("it was already answered with No".into()))
        );
        assert_eq!(
            dispatch.answered(&id, 0, "1", "Yes"),
            Err(Refusal::Missing("no such question".into())),
            "the first event is the message"
        );
    }

    #[tokio::test]
    async fn a_step_is_decided_once() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "stop the old ones").await;
        let stop = json!({ "machine": "hp", "name": "hp-old" });
        let first = dispatch
            .propose(&id, "stop_session", stop.clone(), By::Dispatch, None, None)
            .unwrap();
        let second = dispatch
            .propose(&id, "stop_session", stop, By::Dispatch, None, None)
            .unwrap();
        let (first, second) = (
            first["id"].as_str().unwrap(),
            second["id"].as_str().unwrap(),
        );
        assert_eq!(dispatch.pending(&id), [first, second]);
        dispatch.approve(&id, first, None).unwrap();
        assert_eq!(
            dispatch.approve(&id, first, None),
            Err(Refusal::Taken("this step was already approved".into()))
        );
        assert_eq!(dispatch.reject(&id, second).unwrap()["status"], "rejected");
        assert_eq!(
            dispatch.reject(&id, second),
            Err(Refusal::Taken("this step was already rejected".into()))
        );
        assert_eq!(
            dispatch.approve(&id, "zzzzzzzz", None),
            Err(Refusal::Missing("no such step".into()))
        );
        assert_eq!(
            dispatch.approve("aaaaaaaaaaaaaaaa", first, None),
            Err(Refusal::Missing("no such conversation".into()))
        );
        assert!(dispatch.pending(&id).is_empty());
    }

    #[tokio::test]
    async fn an_edited_step_keeps_what_was_proposed() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        let step = dispatch
            .propose(
                &id,
                "start_session",
                start_input(),
                By::Dispatch,
                None,
                None,
            )
            .unwrap();
        let mut edited = start_input();
        edited["prompt"] = json!("fix it, and add a test");
        let (_, input) = dispatch
            .approve(&id, step["id"].as_str().unwrap(), Some(edited.clone()))
            .unwrap();
        assert_eq!(input, edited);
        let stored = dispatch.step(&id, step["id"].as_str().unwrap()).unwrap();
        assert_eq!(stored["status"], "edited");
        assert_eq!(stored["original"], start_input());
        let same = dispatch
            .propose(
                &id,
                "start_session",
                start_input(),
                By::Dispatch,
                None,
                None,
            )
            .unwrap();
        dispatch
            .approve(&id, same["id"].as_str().unwrap(), Some(start_input()))
            .unwrap();
        assert_eq!(
            dispatch.step(&id, same["id"].as_str().unwrap()).unwrap()["status"],
            "approved",
            "approving the proposal as it was is not an edit"
        );
    }

    #[tokio::test]
    async fn a_step_proposed_during_a_turn_reaches_the_page_streaming_it() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(
            dir.path(),
            r#"sleep 1; echo '{"type":"result","is_error":false,"result":"ok"}'"#,
        );
        let (id, rx) = dispatch
            .ask(None, "fix it", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        let step = dispatch
            .propose(
                &id,
                "start_session",
                start_input(),
                By::Dispatch,
                None,
                None,
            )
            .unwrap();
        let streamed = drain(rx).await;
        assert_eq!(streamed[0], step);
        assert_eq!(streamed.last().unwrap()["role"], "done");
    }

    #[tokio::test]
    async fn a_step_that_ran_without_asking_is_recorded_as_told() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        dispatch.record(
            &id,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(json!({ "machine": "hp", "name": "hp-eng-1", "path": "/r/app" })),
        );
        dispatch.record(
            &id,
            "stop_session",
            json!({ "machine": "hp", "name": "gone" }),
            None,
            None,
            &Err("can't find session: gone".into()),
        );
        let convo = dispatch.get(&id).unwrap();
        let events = convo["events"].as_array().unwrap();
        let (ran, failed) = (&events[events.len() - 2], &events[events.len() - 1]);
        assert_eq!(
            (&ran["status"], &ran["told"], &ran["result"]["ok"]),
            (&json!("auto"), &json!(true), &json!(true))
        );
        assert_eq!(failed["result"]["text"], "can't find session: gone");
        assert_eq!(convo["sessions"][0]["name"], "hp-eng-1");
        assert_eq!(dispatch.list()[0]["waiting"], 0);
    }

    #[tokio::test]
    async fn a_pipeline_step_is_recorded_as_the_pipelines() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.open_conversation("COM-1: Fix the login");
        dispatch.record_as(
            &id,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(json!({ "machine": "hp", "name": "hp-com-1", "path": "/r/app" })),
            By::Pipeline,
            Some("2026-10-29T09:40:00+03:00"),
        );
        let convo = dispatch.get(&id).unwrap();
        let step = convo["events"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(step["by"], "pipeline");
        assert_eq!(step["status"], "auto");
        assert_eq!(step["run_started"], "2026-10-29T09:40:00+03:00");
        assert_eq!(step["result"]["ok"], true);
        assert_eq!(convo["sessions"][0]["name"], "hp-com-1");
    }

    #[tokio::test]
    async fn a_finished_reviewer_reports_a_review_once() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "review hp-app").await;
        let of = ReviewOf {
            machine: "hp".into(),
            name: "hp-app".into(),
            path: "/r/app".into(),
            branch: "eng-1".into(),
            evidence: String::new(),
            scan: String::new(),
            pin: None,
            again: false,
            pull: None,
        };
        let step = dispatch
            .propose(
                &id,
                "start_session",
                json!({ "machine": "hp", "path": "/r/app", "prompt": review_prompt("eng-1", None, "", None) }),
                By::You,
                Some(of.clone()),
                None,
            )
            .unwrap();
        let step = step["id"].as_str().unwrap();
        dispatch.approve(&id, step, None).unwrap();
        dispatch
            .ran(
                &id,
                step,
                &Ok(json!({ "machine": "hp", "name": "hp-app-2", "path": "/r/app" })),
            )
            .unwrap();
        assert_eq!(
            dispatch.get(&id).unwrap()["sessions"][0]["review"]["name"],
            "hp-app"
        );
        let screen = "⏺ YARDBELL REVIEW\n  verdict: changes needed\n  summary: One bug.\n  now: Totals add up.\n  - high: src/a.rs:3: Off by one.\n  END REVIEW";
        let finish = |activity: Activity| {
            assert!(dispatch
                .observe(&view(Some(activity), "hp-app-2"))
                .is_empty());
            let changes = dispatch.observe(&view(Some(Activity::Idle), "hp-app-2"));
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].review.as_ref(), Some(&of));
            dispatch.report(&changes[0], screen);
            dispatch.get(&id).unwrap()["events"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()
                .clone()
        };
        let review = finish(Activity::Active);
        assert_eq!(review["role"], "review");
        assert_eq!(review["name"], "hp-app-2");
        assert_eq!(review["of"]["branch"], "eng-1");
        assert_eq!(review["verdict"], "changes");
        assert_eq!(review["findings"][0]["place"], "src/a.rs:3");
        assert_eq!(review["change"], json!({ "now": "Totals add up." }));
        let again = finish(Activity::Active);
        assert_eq!(
            again["role"], "session",
            "the same report is not a new review"
        );
        assert_eq!(again["review"], true);

        let index = dispatch.get(&id).unwrap()["events"]
            .as_array()
            .unwrap()
            .iter()
            .position(|e| e["role"] == "review")
            .unwrap();
        let decided = dispatch
            .review_outcome(&id, index, json!({ "decision": "dismissed" }))
            .unwrap();
        assert_eq!(decided["outcome"]["decision"], "dismissed");
        assert!(dispatch
            .review_outcome(&id, index, json!({ "decision": "dismissed" }))
            .is_err());
    }

    #[tokio::test]
    async fn a_finished_scanner_reports_a_scan_without_a_diff() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.open_conversation("security scan of app");
        assert_eq!(dispatch.get(&id).unwrap()["title"], "security scan of app");
        let of = ReviewOf {
            machine: "hp".into(),
            name: String::new(),
            path: "/r/app".into(),
            branch: String::new(),
            evidence: String::new(),
            scan: "security".into(),
            pin: None,
            again: false,
            pull: None,
        };
        let input = json!({ "machine": "hp", "path": "/r/app", "prompt": scan_prompt(ScanKind::Security, "") });
        let step = dispatch
            .propose(&id, "start_session", input, By::You, Some(of.clone()), None)
            .unwrap();
        let step = step["id"].as_str().unwrap();
        dispatch.approve(&id, step, None).unwrap();
        dispatch
            .ran(
                &id,
                step,
                &Ok(json!({ "machine": "hp", "name": "hp-app-2", "path": "/r/app" })),
            )
            .unwrap();
        dispatch.observe(&view(Some(Activity::Active), "hp-app-2"));
        let changes = dispatch.observe(&view(Some(Activity::Idle), "hp-app-2"));
        let review_screen = "YARDBELL REVIEW\nverdict: ready\nsummary: x\nEND REVIEW";
        dispatch.report(&changes[0], review_screen);
        let card = dispatch.get(&id).unwrap()["events"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(card["role"], "session", "a review's report is not a scan's");
        dispatch.observe(&view(Some(Activity::Active), "hp-app-2"));
        let changes = dispatch.observe(&view(Some(Activity::Idle), "hp-app-2"));
        let folders = crate::folders::Folders::new(
            Arc::new(FakeRunner::default()),
            crate::ssh::Ssh::new(dir.path().join("ssh")),
        );
        let m: crate::config::Machine =
            serde_yaml::from_str("name: hp\nlocal: true\nroot: /r").unwrap();
        dispatch
            .report_from(
                &changes[0],
                "YARDBELL SCAN\nverdict: clean\nsummary: Nothing found.\n- none\nEND SCAN",
                &folders,
                &m,
            )
            .await;
        let card = dispatch.get(&id).unwrap()["events"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(card["role"], "review");
        assert_eq!(
            (&card["verdict"], &card["of"]["scan"]),
            (&json!("clean"), &json!("security"))
        );
        assert!(
            card.get("diff").is_none() && card.get("evidence").is_none(),
            "{card}"
        );
    }

    #[tokio::test]
    async fn busy_conversations_refuse_delete_and_survive_clear() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "sleep 30");
        let (busy, rx) = dispatch
            .ask(None, "long task", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        assert_eq!(
            dispatch
                .ask(
                    Some(&busy),
                    "again",
                    4000,
                    &DispatchSettings::default(),
                    None
                )
                .await
                .unwrap_err(),
            "this conversation is still answering"
        );
        assert!(dispatch.delete(&busy).is_err());

        let quick = fake_claude(dir.path(), "true");
        let (idle, rx2) = quick
            .ask(None, "short task", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        drain(rx2).await;
        assert!(dir
            .path()
            .join(format!("dispatch/conversations/{idle}.json"))
            .exists());
        quick.delete(&idle).unwrap();
        assert!(!dir
            .path()
            .join(format!("dispatch/conversations/{idle}.json"))
            .exists());
        assert_eq!(quick.delete(&idle).unwrap_err(), "no such conversation");

        assert_eq!(dispatch.clear().unwrap(), 1, "the busy one is kept");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        dispatch.stop(&busy);
        let events = drain(rx).await;
        assert_eq!(events[0], json!({ "role": "error", "text": "stopped" }));
        assert_eq!(dispatch.clear().unwrap(), 0);
        assert_eq!(dispatch.list(), json!([]));
    }

    #[tokio::test]
    async fn stop_all_ends_every_answering_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "sleep 30");
        let mut answering = Vec::new();
        for text in ["one", "two"] {
            answering.push(
                dispatch
                    .ask(None, text, 4000, &DispatchSettings::default(), None)
                    .await
                    .unwrap()
                    .1,
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(dispatch.stop_all(), 2);
        for rx in answering {
            assert_eq!(
                drain(rx).await[0],
                json!({ "role": "error", "text": "stopped" })
            );
        }
        assert_eq!(dispatch.stop_all(), 0);
    }

    fn started(name: &str) -> Value {
        json!({
            "role": "action", "id": format!("act-{name}"), "tool": "start_session",
            "input": { "machine": "hp", "folder": "app", "prompt": format!("work on {name}") },
            "status": "approved",
            "result": { "ok": true, "session": { "machine": "hp", "name": name, "path": "/r/app" } },
        })
    }

    #[test]
    fn a_session_knows_its_task_and_the_saved_task_it_came_from() {
        let dir = tempfile::tempdir().unwrap();
        let chats = dir.path().join("dispatch/conversations");
        std::fs::create_dir_all(&chats).unwrap();
        let write = |id: &str, updated: &str, trigger: Value, events: Vec<Value>| {
            let mut c = json!({ "id": id, "title": id, "created": updated, "updated": updated, "events": events });
            if !trigger.is_null() {
                c["trigger"] = trigger;
            }
            std::fs::write(chats.join(format!("{id}.json")), c.to_string()).unwrap();
        };
        write(
            "chatfromtask0001",
            "2026-10-28T10:00:00+00:00",
            Value::Null,
            vec![
                json!({ "role": "user", "text": "Fix bugs", "task": { "name": "Fix bugs", "version": 3 } }),
                started("hp-a"),
                json!({ "role": "user", "text": "and another" }),
                started("hp-b"),
            ],
        );
        write(
            "chattriggered001",
            "2026-10-28T11:00:00+00:00",
            json!({ "name": "Morning", "task": "Plan my day", "version": 2 }),
            vec![json!({ "role": "user", "text": "plan" }), started("hp-c")],
        );
        write(
            "chatoldtrigger01",
            "2026-10-28T09:00:00+00:00",
            json!({ "name": "Morning", "task": "Plan my day" }),
            vec![json!({ "role": "user", "text": "plan" }), started("hp-d")],
        );
        let d = Dispatch::new(Arc::new(FakeRunner::default()), dir.path().join("dispatch"));
        let a = d.origin("hp", "hp-a").unwrap();
        assert_eq!(a.conversation, "chatfromtask0001");
        assert_eq!(a.prompt, "work on hp-a");
        assert_eq!(a.task, Some(("Fix bugs".into(), Some(3))));
        assert_eq!(
            d.origin("hp", "hp-b").unwrap().task,
            None,
            "only the message that asked for it counts"
        );
        assert_eq!(
            d.origin("hp", "hp-c").unwrap().task,
            Some(("Plan my day".into(), Some(2)))
        );
        assert_eq!(
            d.origin("hp", "hp-d").unwrap().task,
            Some(("Plan my day".into(), None)),
            "a trigger from before versions names no version"
        );
        assert!(d.origin("pro", "hp-a").is_none());
        assert!(d.origin("hp", "hp-z").is_none());
    }

    #[tokio::test]
    async fn a_marked_message_keeps_its_marks_and_claude_gets_only_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let dispatch = fake_claude(
            dir.path(),
            &format!("printf '%s\\n' \"$@\" > {}", args.display()),
        );
        let marks = json!({ "task": { "name": "Fix bugs", "version": 4 } });
        let (id, rx) = dispatch
            .ask_marked(
                None,
                "Fix the bugs".into(),
                &marks,
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let events = dispatch.get(&id).unwrap()["events"].clone();
        assert_eq!(
            events[0],
            json!({ "role": "user", "text": "Fix the bugs", "task": { "name": "Fix bugs", "version": 4 } })
        );
        let argv = std::fs::read_to_string(&args).unwrap();
        assert!(argv.contains("Fix the bugs"));
        assert!(!argv.contains("version"), "{argv}");
    }

    // A conversation that started one session, which is at work.
    async fn following(dir: &Path, review: Option<ReviewOf>) -> (Dispatch, String) {
        use crate::snapshot::Activity;
        let dispatch = fake_claude(dir, "true");
        let id = conversation(&dispatch, "fix it").await;
        let step = dispatch
            .propose(&id, "start_session", start_input(), By::You, review, None)
            .unwrap();
        let step = step["id"].as_str().unwrap();
        dispatch.approve(&id, step, None).unwrap();
        let place = json!({ "machine": "hp", "name": "hp-app", "path": "/r/app" });
        dispatch.ran(&id, step, &Ok(place)).unwrap();
        let working = view(Some(Activity::Active), "hp-app");
        assert!(dispatch.observe(&working).is_empty());
        (dispatch, id)
    }

    fn said(text: &str, running: &[&str], screen: &str) -> Heard {
        Heard {
            turn: Some(crate::turns::Turn {
                text: text.into(),
                running: running.iter().map(|r| r.to_string()).collect(),
                resumes: false,
            }),
            screen: screen.into(),
        }
    }

    fn events(dispatch: &Dispatch, id: &str) -> Vec<Value> {
        let all = dispatch.get(id).unwrap()["events"].clone();
        all.as_array().unwrap().clone()
    }

    #[tokio::test]
    async fn a_session_that_waits_for_its_tests_posts_no_card_until_it_ends() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, id) = following(dir.path(), None).await;
        let before = events(&dispatch, &id).len();
        let idle = view(Some(Activity::Idle), "hp-app");
        let now = chrono::Local::now();
        let change = dispatch.observe_at(&idle, now).pop().unwrap();
        dispatch.report(&change, said("Running the tests.", &["cargo test"], "❯"));
        assert_eq!(events(&dispatch, &id).len(), before, "a pause is no news");
        let followed = dispatch.get(&id).unwrap()["sessions"][0].clone();
        assert_eq!(followed["paused"]["on"], json!(["cargo test"]));

        let look = dispatch
            .observe_at(&idle, now + chrono::Duration::seconds(40))
            .pop()
            .expect("it is looked at again");
        dispatch.report(&look, said("All green.", &[], "❯"));
        let events = events(&dispatch, &id);
        assert_eq!(events.len(), before + 1);
        let card = events.last().unwrap();
        assert_eq!(
            (&card["state"], &card["said"]),
            (&json!("idle"), &json!("All green."))
        );
    }

    const NOTICED: &str = "Done.\n\nFollow-ups:\n- Urgent: the key is in the log";

    #[tokio::test]
    async fn a_sessions_task_asks_for_follow_ups_and_its_step_keeps_the_task() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        let run = |tool: &str, input: Value, review: Option<ReviewOf>, asks: bool| {
            let step = dispatch
                .propose(&id, tool, input.clone(), By::Dispatch, review, None)
                .unwrap();
            dispatch.run_input(&id, step["id"].as_str().unwrap(), input, asks)
        };
        let prompt = run("start_session", start_input(), None, false)["prompt"].clone();
        let prompt = prompt.as_str().unwrap();
        assert!(
            prompt.starts_with("fix it\n\n") && prompt.contains("\"Follow-ups:\""),
            "{prompt}"
        );
        assert!(!prompt.contains("\"Deploy steps:\""), "{prompt}");
        let asked = run("start_session", start_input(), None, true)["prompt"].clone();
        let asked = asked.as_str().unwrap();
        assert_eq!(
            asked,
            format!("{prompt}\n\n{}", crate::deploy_steps::parse::ASK)
        );
        let of: ReviewOf =
            serde_json::from_value(json!({ "machine": "hp", "name": "hp-x", "path": "/r/app" }))
                .unwrap();
        assert_eq!(
            run("start_session", start_input(), Some(of), true),
            start_input()
        );
        let typed = json!({ "machine": "hp", "name": "hp-x", "text": "go on" });
        assert_eq!(run("send_to_session", typed.clone(), None, true), typed);
    }

    #[tokio::test]
    async fn what_a_session_noticed_is_kept_and_leaves_its_card() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, id) = following(dir.path(), None).await;
        let idle = view(Some(Activity::Idle), "hp-app");
        let change = dispatch.observe(&idle).pop().unwrap();
        dispatch.report(
            &change,
            said("Testing. Follow-ups: none", &["cargo test"], "❯"),
        );
        assert!(dispatch.follow_ups().all().is_empty());
        dispatch.report(&change, said(NOTICED, &[], "❯"));
        let kept = dispatch.follow_ups().all();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (kept[0].text.as_str(), kept[0].urgent),
            ("the key is in the log", true)
        );
        let since = dispatch.get(&id).unwrap()["sessions"][0]["since"].clone();
        assert_eq!(
            kept[0].from,
            crate::followups::Source::Session {
                conversation: id.clone(),
                machine: "hp".into(),
                name: "hp-app".into(),
                since: since.as_str().unwrap().into(),
            }
        );
        let card = events(&dispatch, &id).pop().unwrap();
        assert_eq!(card["said"], "Done.", "they have a place of their own");
        dispatch.report(&change, said("Pushed.", &[], "❯"));
        assert_eq!(
            dispatch.follow_ups().all().len(),
            1,
            "a short answer is no list"
        );
    }

    #[tokio::test]
    async fn a_sessions_deploy_steps_leave_its_card() {
        use crate::snapshot::Activity;
        let steps = "Deploy steps:\n- before: add PAYMENTS_WEBHOOK_SECRET to production";
        for (said_text, kept) in [
            (format!("{NOTICED}\n\n{steps}"), 1),
            (format!("Done.\n\n{steps}"), 0),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (dispatch, id) = following(dir.path(), None).await;
            let idle = view(Some(Activity::Idle), "hp-app");
            let change = dispatch.observe(&idle).pop().unwrap();
            dispatch.report(&change, said(&said_text, &[], "❯"));
            let card = events(&dispatch, &id).pop().unwrap();
            assert_eq!(card["said"], "Done.", "{said_text}");
            assert_eq!(dispatch.follow_ups().all().len(), kept, "{said_text}");
        }
    }

    #[tokio::test]
    async fn follow_ups_come_only_from_the_words_of_a_session_that_dispatch_started() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let (working, idle) = (Activity::Active, Activity::Idle);
        let (dispatch, _) = following(dir.path(), None).await;
        let change = dispatch.observe(&view(Some(idle), "hp-app")).pop().unwrap();
        dispatch.report(&change, NOTICED);
        assert!(dispatch.follow_ups().all().is_empty(), "read off a screen");

        let dir = tempfile::tempdir().unwrap();
        let (asking, _) = following(dir.path(), None).await;
        let blocked = view(Some(Activity::Blocked), "hp-app");
        let change = asking.observe(&blocked).pop().unwrap();
        assert_eq!(change.state, "blocked");
        asking.report(&change, said(NOTICED, &[], "1. Yes"));
        assert!(asking.follow_ups().all().is_empty(), "its turn goes on");

        let of: ReviewOf =
            serde_json::from_value(json!({ "machine": "hp", "name": "hp-x", "path": "/r/app" }))
                .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (reviewing, _) = following(dir.path(), Some(of)).await;
        let change = reviewing
            .observe(&view(Some(idle), "hp-app"))
            .pop()
            .unwrap();
        reviewing.report(&change, said(NOTICED, &[], "❯"));
        assert!(reviewing.follow_ups().all().is_empty(), "a reviewer's");

        let dir = tempfile::tempdir().unwrap();
        let piped = fake_claude(dir.path(), "true");
        let id = piped.open_conversation("COM-1: Fix the login");
        let place = json!({ "machine": "hp", "name": "hp-com-1", "path": "/r/app" });
        piped.record_as(
            &id,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(place),
            By::Pipeline,
            Some("2026-10-29T09:40:00+03:00"),
        );
        assert!(piped.observe(&view(Some(working), "hp-com-1")).is_empty());
        let change = piped.observe(&view(Some(idle), "hp-com-1")).pop().unwrap();
        piped.report(&change, said(NOTICED, &[], "❯"));
        assert!(piped.follow_ups().all().is_empty(), "its run has them");
        let card = events(&piped, &id).pop().unwrap();
        assert_eq!(card["said"], NOTICED);
    }

    #[tokio::test]
    async fn a_reviewers_report_is_taken_from_its_own_words_before_its_screen() {
        use crate::snapshot::Activity;
        let dir = tempfile::tempdir().unwrap();
        let of: ReviewOf =
            serde_json::from_value(json!({ "machine": "hp", "name": "hp-x", "path": "/r/app" }))
                .unwrap();
        let (dispatch, id) = following(dir.path(), Some(of)).await;
        let idle = view(Some(Activity::Idle), "hp-app");
        let change = dispatch.observe(&idle).pop().unwrap();
        let report = "YARDBELL REVIEW\nverdict: ready\nsummary: Reads well.\n- none\nEND REVIEW";
        let cut_off = "summary: Reads w\nEND REVIEW";
        dispatch.report(&change, said(report, &["npm run dev"], cut_off));
        let card = events(&dispatch, &id).pop().unwrap();
        assert_eq!(
            (&card["role"], &card["summary"]),
            (&json!("review"), &json!("Reads well.")),
            "its report is there, whatever it left running"
        );
    }

    #[tokio::test]
    async fn each_piece_of_work_has_one_ai_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1: Fix the login".into(),
        };
        let id = dispatch.ai_conversation(&work);
        assert_eq!(dispatch.ai_conversation(&work), id);
        assert!(dispatch.is_ai(&id));
        assert_eq!(dispatch.get(&id).unwrap()["ai"]["key"], "run:r1");
        assert_eq!(dispatch.list()[0]["ai"]["title"], "COM-1: Fix the login");
        let other = dispatch.ai_conversation(&AiWork {
            key: "run:r2".into(),
            title: "COM-2".into(),
        });
        assert_ne!(other, id);
        let again = fake_claude(dir.path(), "true");
        assert_eq!(
            again.ai_work(&id).unwrap().key,
            "run:r1",
            "the mark is saved"
        );
        let plain = again.open_conversation("plain");
        assert!(!again.is_ai(&plain));
        assert_eq!(again.get(&plain).unwrap()["ai"], Value::Null);
    }

    #[tokio::test]
    async fn a_session_the_ai_started_belongs_to_its_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        let started = json!({ "machine": "hp", "name": "hp-web-2", "path": "/r/web" });
        dispatch.record_as(
            &id,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(started),
            By::Ai,
            None,
        );
        assert_eq!(
            dispatch.ai_conversation_of("session:hp:hp-web-2"),
            Some(id.clone())
        );
        assert_eq!(dispatch.ai_conversation_of("session:hp:hp-other"), None);
        let session = AiWork {
            key: "session:hp:hp-web-2".into(),
            title: "hp-web-2 on hp".into(),
        };
        assert_eq!(dispatch.ai_conversation(&session), id);
    }

    #[tokio::test]
    async fn a_run_the_ai_started_wakes_its_tickets_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "ticket:todo:1".into(),
            title: "TODO-1: Fix the inbox".into(),
        });
        assert_eq!(dispatch.ai_conversation_of("run:r9"), None);
        dispatch.follow(&id, "run:r9");
        dispatch.follow(&id, "run:r9");
        assert_eq!(dispatch.ai_conversation_of("run:r9"), Some(id.clone()));
        let run = AiWork {
            key: "run:r9".into(),
            title: "TODO-1 Fix the inbox".into(),
        };
        assert_eq!(dispatch.ai_conversation(&run), id, "no second conversation");
        let again = fake_claude(dir.path(), "true");
        assert_eq!(
            again.ai_conversation_of("run:r9"),
            Some(id.clone()),
            "saved"
        );
        assert_eq!(again.ai_work(&id).unwrap().key, "ticket:todo:1");
        assert!(!dispatch.asked_by_ai().contains(&"run:r9".to_string()));
        let ask: crate::ai::Ask = serde_json::from_value(json!({
            "about": "TODO-1", "question": "Which pipeline?",
            "choices": [{ "key": "p1", "label": "P1" }],
        }))
        .unwrap();
        dispatch.ask_person(&id, &ask, None, None).unwrap();
        let asked = dispatch.asked_by_ai();
        assert!(asked.contains(&"ticket:todo:1".to_string()), "{asked:?}");
        assert!(asked.contains(&"run:r9".to_string()), "{asked:?}");
    }

    #[tokio::test]
    async fn a_plain_conversations_sessions_are_not_the_ais() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let plain = dispatch.open_conversation("plain");
        let started = json!({ "machine": "hp", "name": "hp-web-2", "path": "/r/web" });
        dispatch.record(
            &plain,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(started),
        );
        assert_eq!(dispatch.ai_conversation_of("session:hp:hp-web-2"), None);
    }

    #[tokio::test]
    async fn a_held_conversation_is_busy() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        assert!(!dispatch.is_busy(&id));
        dispatch.hold(&id, true);
        assert!(dispatch.is_busy(&id));
        dispatch.hold(&id, false);
        assert!(!dispatch.is_busy(&id));
        assert!(!dispatch.is_busy("nope"));
    }

    #[tokio::test]
    async fn an_ai_turn_is_marked_as_the_ais() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        let settings = DispatchSettings::default();
        let woke = "The session finished and is idle.";
        let (_, rx) = dispatch
            .ai_turn(&id, woke, 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let events = dispatch.get(&id).unwrap()["events"].clone();
        let sent = events
            .as_array()
            .unwrap()
            .iter()
            .rfind(|e| e["role"] == "user")
            .unwrap()
            .clone();
        assert_eq!((&sent["by"], &sent["text"]), (&json!("ai"), &json!(woke)));
        let plain = dispatch.open_conversation("plain");
        let refused = dispatch.ai_turn(&plain, woke, 4000, &settings, None).await;
        assert_eq!(refused.err().as_deref(), Some("not the AI's conversation"));
    }

    fn migration() -> crate::ai::Ask {
        serde_json::from_value(json!({
            "about": "docker stack",
            "question": "Add a migration for refunds?",
            "choices": [{ "key": "yes", "label": "Yes" }, { "key": "no", "label": "No" }],
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn the_ai_asks_and_one_answer_closes_it() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        let asked = opened(dispatch.ask_person(&id, &migration(), None, None).unwrap());
        let ask = asked["id"].as_str().unwrap();
        assert_eq!(
            (&asked["role"], &asked["status"], &asked["about"]),
            (&json!("ask"), &json!("open"), &json!("docker stack"))
        );
        assert_eq!(dispatch.open_asks_in(&id), 1);
        assert_eq!(dispatch.open_asks()[0].0, id);
        let yes = crate::ai::Answer {
            key: Some("yes".into()),
            text: None,
        };
        let answered = dispatch.answer_ask(&id, ask, &yes).unwrap();
        assert_eq!(answered["status"], "answered");
        assert_eq!(answered["answer"]["label"], "Yes");
        assert!(dispatch.open_asks().is_empty());
        assert_eq!(
            dispatch.answer_ask(&id, ask, &yes),
            Err(Refusal::Taken("it was already answered".into()))
        );
        assert!(matches!(
            dispatch.answer_ask(&id, "zzzzzzzz", &yes),
            Err(Refusal::Missing(_))
        ));
        let again = fake_claude(dir.path(), "true");
        assert_eq!(again.ask_event(&id, ask).unwrap()["status"], "answered");
    }

    #[tokio::test]
    async fn the_ai_asks_about_its_work_and_the_sessions_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        let started = json!({ "machine": "hp", "name": "hp-web-2", "path": "/r/web" });
        dispatch.record_as(
            &id,
            "start_session",
            start_input(),
            None,
            None,
            &Ok(started),
            By::Ai,
            None,
        );
        let quiet = dispatch.ai_conversation(&AiWork {
            key: "run:r2".into(),
            title: "COM-2".into(),
        });
        assert!(dispatch.asked_by_ai().is_empty());
        let asked = opened(dispatch.ask_person(&id, &migration(), None, None).unwrap());
        assert_eq!(dispatch.asked_by_ai(), ["run:r1", "session:hp:hp-web-2"]);
        assert_eq!(dispatch.open_asks_in(&quiet), 0);
        let yes = crate::ai::Answer {
            key: Some("yes".into()),
            text: None,
        };
        dispatch
            .answer_ask(&id, asked["id"].as_str().unwrap(), &yes)
            .unwrap();
        assert!(dispatch.asked_by_ai().is_empty());
    }

    #[tokio::test]
    async fn writing_in_an_ai_conversation_answers_its_ask() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        let asked = opened(dispatch.ask_person(&id, &migration(), None, None).unwrap());
        let (_, rx) = dispatch
            .ask(
                Some(&id),
                "Use slot 2",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        assert!(dispatch.open_asks().is_empty());
        let ask = dispatch
            .ask_event(&id, asked["id"].as_str().unwrap())
            .unwrap();
        assert_eq!(ask["answer"]["text"], "Use slot 2");
    }

    #[tokio::test]
    async fn writing_in_a_plain_conversation_answers_no_ask_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch.ai_conversation(&AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        });
        dispatch.ask_person(&id, &migration(), None, None).unwrap();
        conversation(&dispatch, "hello").await;
        assert_eq!(dispatch.open_asks_in(&id), 1);
    }

    fn stack(about: &str) -> crate::ai::Ask {
        serde_json::from_value(json!({
            "about": about,
            "question": "Which docker stack for this work?",
            "choices": [{ "key": "slot2", "label": "Slot 2 stack" }, { "key": "own", "label": "Its own stack" }],
        }))
        .unwrap()
    }

    fn work(dispatch: &Dispatch, n: usize) -> String {
        dispatch.ai_conversation(&AiWork {
            key: format!("run:r{n}"),
            title: format!("COM-{n}"),
        })
    }

    fn last_ask(dispatch: &Dispatch, id: &str) -> Value {
        let events = dispatch.get(id).unwrap()["events"].clone();
        let mut events = events.as_array().unwrap().clone().into_iter();
        events.rfind(|e| e["role"] == "ask").unwrap()
    }

    fn opened(asked: Asked) -> Value {
        match asked {
            Asked::Open(event) => event,
            joined => panic!("not opened: {joined:?}"),
        }
    }

    #[tokio::test]
    async fn one_open_ask_per_subject_and_place() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let first = work(&dispatch, 1);
        let second = work(&dispatch, 2);
        let slots = Scope::Project {
            machine: "hp".into(),
            path: "/r/slots".into(),
        };
        let asked = opened(
            dispatch
                .ask_person(&first, &stack("docker stack"), Some(&slots), None)
                .unwrap(),
        );
        let joined = dispatch
            .ask_person(&second, &stack("Docker Stack?"), Some(&slots), None)
            .unwrap();
        assert_eq!(
            joined,
            Asked::Joined {
                conversation: first.clone(),
                ask: asked["id"].as_str().unwrap().into()
            }
        );
        assert_eq!(dispatch.open_asks().len(), 1);
        assert_eq!(dispatch.open_asks_in(&second), 1);
        assert!(matches!(
            dispatch
                .ask_person(
                    &second,
                    &stack("docker stack"),
                    Some(&Scope::Everywhere),
                    None
                )
                .unwrap(),
            Asked::Open(_)
        ));
        let third = work(&dispatch, 3);
        dispatch
            .ask_person(&third, &stack("migrations"), None, None)
            .unwrap();
        assert!(matches!(
            dispatch
                .ask_person(&first, &stack("migrations"), None, None)
                .unwrap(),
            Asked::Open(_)
        ));
    }

    #[tokio::test]
    async fn deleting_the_asking_conversation_hands_its_card_to_a_joined_one() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let ids: Vec<String> = (1..=3).map(|n| work(&dispatch, n)).collect();
        for id in &ids {
            dispatch
                .ask_person(id, &stack("docker stack"), Some(&Scope::Everywhere), None)
                .unwrap();
        }
        dispatch.delete(&ids[0]).unwrap();
        let open = dispatch.open_asks();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, ids[1]);
        assert_eq!(open[0].1["choices"][0]["key"], "slot2");
        let waiting = last_ask(&dispatch, &ids[2]);
        assert_eq!(
            (
                waiting["status"].as_str(),
                waiting["with"]["conversation"].as_str()
            ),
            (Some("joined"), Some(ids[1].as_str()))
        );
        assert_eq!(waiting["with"]["ask"], open[0].1["id"]);
        let again = fake_claude(dir.path(), "true");
        assert_eq!(again.open_asks()[0].0, ids[1], "saved");
    }

    #[tokio::test]
    async fn answering_settles_the_joined_asks() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let first = work(&dispatch, 1);
        let second = work(&dispatch, 2);
        let asked = opened(
            dispatch
                .ask_person(
                    &first,
                    &stack("docker stack"),
                    Some(&Scope::Everywhere),
                    None,
                )
                .unwrap(),
        );
        dispatch
            .ask_person(
                &second,
                &stack("docker stack"),
                Some(&Scope::Everywhere),
                None,
            )
            .unwrap();
        let ask = asked["id"].as_str().unwrap();
        let settled = json!({ "status": "answered", "answer": { "label": "Slot 2 stack" } });
        assert_eq!(
            dispatch.settle_joined(&first, ask, &settled),
            vec![second.clone()]
        );
        assert_eq!(dispatch.open_asks_in(&second), 0);
        let joined = last_ask(&dispatch, &second);
        assert_eq!(
            (&joined["status"], &joined["answer"]["label"]),
            (&json!("answered"), &json!("Slot 2 stack"))
        );
    }

    #[tokio::test]
    async fn dismissing_closes_an_ask_once() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = work(&dispatch, 1);
        let asked = opened(
            dispatch
                .ask_person(&id, &stack("docker stack"), None, None)
                .unwrap(),
        );
        let ask = asked["id"].as_str().unwrap();
        let dismissed = dispatch.dismiss_ask(&id, ask).unwrap();
        assert_eq!(dismissed["status"], "dismissed");
        assert!(dismissed["dismissed_at"].is_string());
        assert_eq!(
            dispatch.dismiss_ask(&id, ask),
            Err(Refusal::Taken("it was already answered".into()))
        );
        assert!(matches!(
            dispatch.dismiss_ask(&id, "zzzzzzzz"),
            Err(Refusal::Missing(_))
        ));
        assert_eq!(dispatch.open_asks_in(&id), 0);
    }

    #[tokio::test]
    async fn writing_in_a_joined_conversation_answers_only_its_own_ask() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let first = work(&dispatch, 1);
        let second = work(&dispatch, 2);
        for id in [&first, &second] {
            dispatch
                .ask_person(id, &stack("docker stack"), Some(&Scope::Everywhere), None)
                .unwrap();
        }
        let settings = DispatchSettings::default();
        let (_, rx) = dispatch
            .ask(Some(&second), "Use slot 3", 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let joined = last_ask(&dispatch, &second);
        assert_eq!(
            (&joined["status"], &joined["answer"]["text"]),
            (&json!("answered"), &json!("Use slot 3"))
        );
        assert_eq!(dispatch.open_asks().len(), 1);
        assert_eq!(dispatch.open_asks()[0].0, first);
    }

    #[tokio::test]
    async fn writing_in_the_asking_conversation_hands_the_card_on() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let first = work(&dispatch, 1);
        let second = work(&dispatch, 2);
        for id in [&first, &second] {
            dispatch
                .ask_person(id, &stack("docker stack"), Some(&Scope::Everywhere), None)
                .unwrap();
        }
        let settings = DispatchSettings::default();
        let (_, rx) = dispatch
            .ask(Some(&first), "Use slot 3", 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let answered = last_ask(&dispatch, &first);
        assert_eq!(
            (&answered["status"], &answered["answer"]["text"]),
            (&json!("answered"), &json!("Use slot 3"))
        );
        let open = dispatch.open_asks();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, second);
        assert_eq!(open[0].1["choices"][0]["key"], "slot2");
        assert_eq!(dispatch.open_asks_in(&second), 1);
    }

    #[tokio::test]
    async fn an_ask_carries_its_subject_key_and_the_earlier_answer() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = work(&dispatch, 1);
        let mut ask = stack("Docker Stack?");
        ask.again = "Postgres 17 now".into();
        let mut earlier =
            crate::ai::answers::sample("docker stack", Scope::Everywhere, "Slot 2 stack");
        earlier.id = "a1".into();
        let event = opened(
            dispatch
                .ask_person(&id, &ask, Some(&Scope::Everywhere), Some(&earlier))
                .unwrap(),
        );
        assert_eq!(event["key"], "docker stack");
        assert_eq!(event["scope"], json!({ "level": "everywhere" }));
        assert_eq!(
            event["earlier"],
            json!({ "id": "a1", "answer": "Slot 2 stack", "dismissed": false, "day": "22 Dec" })
        );
        assert_eq!(event["again"], "Postgres 17 now");
        let plain = opened(
            dispatch
                .ask_person(&id, &stack("migrations"), None, None)
                .unwrap(),
        );
        assert!(plain["scope"].is_null());
        assert!(plain.get("again").is_none() && plain.get("earlier").is_none());
    }

    #[tokio::test]
    async fn taking_over_the_asking_work_hands_the_card_on() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let ids: Vec<String> = (1..=3).map(|n| work(&dispatch, n)).collect();
        for id in &ids {
            dispatch
                .ask_person(id, &stack("docker stack"), Some(&Scope::Everywhere), None)
                .unwrap();
        }
        dispatch.took_over(&ids[0]).unwrap();
        let open = dispatch.open_asks();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, ids[1]);
        assert_eq!(last_ask(&dispatch, &ids[2])["with"]["ask"], open[0].1["id"]);
        assert_eq!(last_ask(&dispatch, &ids[0])["status"], "closed");
        dispatch.took_over(&ids[2]).unwrap();
        assert_eq!(last_ask(&dispatch, &ids[2])["status"], "closed");
        assert_eq!(dispatch.open_asks_in(&ids[2]), 0);
        assert_eq!(dispatch.open_asks().len(), 1);
    }

    #[tokio::test]
    async fn asking_twice_in_one_conversation_joins_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let first = work(&dispatch, 1);
        let asked = opened(
            dispatch
                .ask_person(
                    &first,
                    &stack("docker stack"),
                    Some(&Scope::Everywhere),
                    None,
                )
                .unwrap(),
        );
        let events = dispatch.get(&first).unwrap()["events"]
            .as_array()
            .unwrap()
            .len();
        let again = dispatch
            .ask_person(
                &first,
                &stack("docker stack"),
                Some(&Scope::Everywhere),
                None,
            )
            .unwrap();
        assert_eq!(
            again,
            Asked::Joined {
                conversation: first.clone(),
                ask: asked["id"].as_str().unwrap().into()
            }
        );
        assert_eq!(
            dispatch.get(&first).unwrap()["events"]
                .as_array()
                .unwrap()
                .len(),
            events
        );
        let second = work(&dispatch, 2);
        for _ in 0..2 {
            dispatch
                .ask_person(
                    &second,
                    &stack("docker stack"),
                    Some(&Scope::Everywhere),
                    None,
                )
                .unwrap();
        }
        let joined = dispatch.get(&second).unwrap()["events"].clone();
        let joined = joined
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["role"] == "ask")
            .count();
        assert_eq!(joined, 1, "one joined ask, however often it asks");
    }

    #[tokio::test]
    async fn a_joined_ask_holds_its_work_off_now() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let first = work(&dispatch, 1);
        let second = work(&dispatch, 2);
        for id in [&first, &second] {
            dispatch
                .ask_person(id, &stack("docker stack"), Some(&Scope::Everywhere), None)
                .unwrap();
        }
        assert!(dispatch.asked_by_ai().contains(&"run:r2".to_string()));
    }
}
