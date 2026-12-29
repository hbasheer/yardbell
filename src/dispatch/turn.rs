use super::attachments::{self, Attachment, File, Kind};
use super::backend::{self, codex, Backend, Launch, TurnSpec};
use super::mcp_config::TokenFiles;
use super::output::{self, Complaint, Output, TooLong};
use super::prompt::{memory_section, system_prompt};
use super::started::{self, Started};
use super::store::{new_id, now, title_of, Answering, Conversation, Shared, Stored};
use super::ways::{self, Plan};
use super::{acp, actions, Dispatch};
use crate::ai::Answer;
use crate::config::{DispatchSettings, RunsOn};
use crate::shell::{login_shell, Duration};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;
use tokio::sync::{mpsc, Notify};

pub(super) const TURN_LIMIT: Duration = Duration::from_secs(900);
const INSTRUCTIONS_CHANGED: &str = "Yardbell's instructions for you have changed since this \
conversation started, for example your memory or the user's rules. These replace the earlier ones:";
const ONLY_FILES: &str = "See the attached files.";
const EARLIER: &str = "This conversation began earlier, and you do not remember it. This is what was said, oldest first:";
const EARLIER_CHARS: usize = 20_000;

// A conversation that a trigger starts, rather than the person: its title, the trigger's mark,
// and a note for Claude that nobody typed the message.
pub struct Opening<'a> {
    pub title: &'a str,
    pub trigger: Value,
    pub note: &'a str,
}

pub struct Message<'a> {
    pub text: &'a str,
    pub files: Vec<Attachment>,
}

impl<'a> From<&'a str> for Message<'a> {
    fn from(text: &'a str) -> Self {
        Message {
            text,
            files: Vec::new(),
        }
    }
}

// Who sends a turn's message: the person, with what the page knows about where the message came
// from (such as the saved task it ran), a trigger that opens a conversation, or Yardbell in a
// conversation that exists, with a note for Claude that nobody typed it. The AI is woken the way
// Yardbell writes, with its own mark so the page says why.
#[derive(Clone, Copy)]
enum Author<'a> {
    Person(Option<&'a Value>),
    // A pipeline, which asks the way the person would and reads the answer itself.
    Pipeline,
    Trigger(&'a Opening<'a>),
    Yardbell(&'a str),
    Ai(&'a str),
}

impl Author<'_> {
    fn note(&self) -> Option<&str> {
        match self {
            Author::Person(_) | Author::Pipeline => None,
            Author::Trigger(o) => Some(o.note),
            Author::Yardbell(note) | Author::Ai(note) => Some(note),
        }
    }

    // What sends the message when the person does not.
    fn not_the_person(&self) -> Option<&'static str> {
        match self {
            Author::Person(_) => None,
            Author::Pipeline => Some("the pipeline's question"),
            Author::Trigger(_) => Some("the trigger"),
            Author::Yardbell(_) => Some("Yardbell's own follow-up"),
            Author::Ai(_) => Some("AI mode"),
        }
    }

    fn opening(&self) -> Option<&Opening<'_>> {
        match self {
            Author::Trigger(o) => Some(o),
            _ => None,
        }
    }
}

impl Dispatch {
    pub(super) async fn agent(&self, runs_on: RunsOn, plan: &Plan) -> Result<Vec<String>, String> {
        match plan {
            Plan::Lines(backend) => {
                let argv = self.program(backend.binary(), backend.label()).await?;
                if let Some(why) = backend.refusal() {
                    return Err(why);
                }
                if backend.min_version().is_some() {
                    let printed = version_of(&argv, backend.label(), backend.binary()).await?;
                    backend::check_version(*backend, &printed)?;
                }
                Ok(argv)
            }
            Plan::Acp {
                program,
                args,
                oldest,
                ..
            } => {
                let label = runs_on.label();
                let mut argv = self.program(program, label).await?;
                if let Some(oldest) = oldest {
                    let printed = version_of(&argv, label, program).await?;
                    backend::check_oldest(label, program, *oldest, None, &printed)?;
                }
                argv.extend(args.iter().cloned());
                Ok(argv)
            }
        }
    }

    async fn program(&self, program: &str, label: &str) -> Result<Vec<String>, String> {
        let cached = self
            .commands
            .lock()
            .expect("dispatch lock")
            .get(program)
            .cloned();
        // A program that was moved or removed since is looked for again.
        let gone = |argv: &Vec<String>| argv[0].starts_with('/') && !Path::new(&argv[0]).exists();
        if let Some(argv) = cached.filter(|argv| !gone(argv)) {
            return Ok(argv);
        }
        let out = self
            .runner
            .run(
                vec![
                    "sh".into(),
                    "-c".into(),
                    login_shell(&format!("command -v {program}")),
                ],
                None,
                Duration::from_secs(10),
            )
            .await;
        let path = out
            .stdout
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| l.starts_with('/'))
            .ok_or_else(|| format!("{label} is not installed on this machine, Dispatch needs it"))?
            .to_string();
        self.commands
            .lock()
            .expect("dispatch lock")
            .insert(program.to_string(), vec![path.clone()]);
        Ok(vec![path])
    }

    // An agent whose limits are not confirmed answers only the person, in a conversation that is
    // theirs, since nobody would be there to see what else it does.
    fn may_answer(&self, id: Option<&str>, runs_on: RunsOn, sender: &Author) -> Result<(), String> {
        if runs_on.confirmed() {
            return Ok(());
        }
        let ais = id.is_some_and(|id| {
            let chats = self.shared.lock();
            chats.get(id).is_some_and(|c| c.stored.ai.is_some())
        });
        match sender.not_the_person().or(ais.then_some("AI mode")) {
            Some(who) => Err(format!(
                "Dispatch runs on {}, whose limits are not confirmed, so it answers only messages you send yourself and {who} did not run. Choose Claude Code, Codex, Gemini CLI or opencode for Dispatch in Settings",
                runs_on.label()
            )),
            None => Ok(()),
        }
    }

    // What was said before the message that was just added, for an agent that has lost it.
    fn earlier(&self, id: &str) -> String {
        let chats = self.shared.lock();
        let Some(c) = chats.get(id) else {
            return String::new();
        };
        let mut said: Vec<String> = Vec::new();
        let mut room = EARLIER_CHARS;
        for event in c.stored.events.iter().rev().skip(1) {
            let who = match event["role"].as_str() {
                Some("user") => "Message",
                Some("assistant") => "Your answer",
                _ => continue,
            };
            let line = format!("{who}: {}", event["text"].as_str().unwrap_or_default());
            let size = line.chars().count();
            if size > room {
                break;
            }
            room -= size;
            said.push(line);
        }
        if said.is_empty() {
            return String::new();
        }
        said.reverse();
        format!(
            "{EARLIER}\n<earlier_conversation>\n{}\n</earlier_conversation>\n\n",
            said.join("\n\n")
        )
    }

    // A resumed thread keeps the instructions it started with, so a change to them since, such as
    // a new memory entry or rule, comes with the message instead.
    fn told(&self, id: &str, instructions: &str, resumed: bool, prompt: String) -> String {
        let mut chats = self.shared.lock();
        let Some(c) = chats.get_mut(id) else {
            return prompt;
        };
        let changed = c.stored.instructions.as_deref() != Some(instructions);
        c.stored.instructions = Some(instructions.to_string());
        if !(resumed && changed) {
            return prompt;
        }
        format!(
            "{INSTRUCTIONS_CHANGED}\n<dispatch_instructions>\n{instructions}\n</dispatch_instructions>\n\n{prompt}"
        )
    }

    pub fn check_attachments(
        &self,
        conversation: Option<&str>,
        files: &[Attachment],
        settings: &DispatchSettings,
    ) -> Result<(), String> {
        attachments::check(files, self.runs_on(conversation, settings)?)
    }

    // A conversation keeps the agent it started on; a new one starts on the one in Settings.
    fn runs_on(&self, id: Option<&str>, settings: &DispatchSettings) -> Result<RunsOn, String> {
        match id {
            Some(id) => self
                .shared
                .lock()
                .get(id)
                .map(|c| c.stored.backend)
                .ok_or_else(|| "no such conversation".into()),
            None => Ok(settings.runs_on),
        }
    }

    // Returns the conversation, the agent's session to resume, and the prompt: the message, after
    // anything Dispatch has not heard about yet, such as what the person did with its proposals.
    fn begin(
        &self,
        id: Option<&str>,
        runs_on: RunsOn,
        sender: Author,
        sent: Message,
        answering: Answering,
        live: mpsc::Sender<Value>,
    ) -> Result<(String, Option<String>, String, Vec<File>), String> {
        let Message { text, files } = sent;
        let titled = match files.first() {
            Some(f) if text.is_empty() => f.name.as_str(),
            _ => text,
        };
        let mut chats = self.shared.lock();
        let id = match id {
            Some(id) => {
                let c = chats.get_mut(id).ok_or("no such conversation")?;
                if c.busy {
                    return Err("this conversation is still answering".into());
                }
                id.to_string()
            }
            None => {
                let id = new_id();
                let stamp = now();
                chats.insert(
                    id.clone(),
                    Conversation::new(Stored {
                        id: id.clone(),
                        title: title_of(sender.opening().map_or(titled, |o| o.title)),
                        created: stamp.clone(),
                        updated: stamp,
                        trigger: sender.opening().map(|o| o.trigger.clone()),
                        backend: runs_on,
                        ..Stored::default()
                    }),
                );
                id
            }
        };
        let answers = matches!(sender, Author::Person(_) | Author::Pipeline) && !text.is_empty();
        let handed = match answers && chats.get(&id).is_some_and(|c| c.stored.ai.is_some()) {
            true => super::hand_on_all(&mut chats, &id),
            false => Vec::new(),
        };
        let c = chats.get_mut(&id).expect("conversation exists");
        let stamp = now();
        c.busy = true;
        c.answering = Some(answering);
        c.live = Some(live);
        c.reached = false;
        actions::withdraw(&mut c.stored.events, &stamp);
        if answers && c.stored.ai.is_some() {
            self.answer_open_asks(&id, &mut c.stored.events, text, &stamp);
        }
        let news = actions::untold(&mut c.stored.events);
        let files = attachments::prepare(
            &self.shared.dir,
            &id,
            attachments::recorded(&c.stored.events),
            files,
        );
        let mut message = json!({ "role": "user", "text": text });
        if !files.is_empty() {
            message["attachments"] = files.iter().map(File::event).collect();
        }
        match sender {
            Author::Yardbell(_) => message["by"] = json!("yardbell"),
            Author::Ai(_) => message["by"] = json!("ai"),
            _ => {}
        }
        if let Author::Person(Some(Value::Object(about))) = sender {
            for (key, value) in about {
                message[key] = value.clone();
            }
        }
        c.stored.events.push(message);
        c.stored.updated = stamp;
        let prompt = actions::with_news(&news, if text.is_empty() { ONLY_FILES } else { text });
        let session = c.stored.session.clone();
        drop(chats);
        for c in &handed {
            self.shared.save(c);
        }
        Ok((
            id,
            session,
            match sender.note() {
                Some(note) => format!("{note}\n\n{prompt}"),
                None => prompt,
            },
            files,
        ))
    }

    // Writing in an AI conversation is answering the AI.
    fn answer_open_asks(&self, id: &str, events: &mut [Value], text: &str, at: &str) {
        let answer = Answer {
            key: None,
            text: Some(text.to_string()),
        };
        for event in events.iter_mut().filter(|e| super::is_waiting_ask(e)) {
            if super::answer_in(event, &answer, at).is_ok() {
                let question = event["question"].as_str().unwrap_or_default();
                self.journal
                    .record(crate::journal::ai::answered(id, question, text));
            }
        }
    }

    pub async fn ask(
        &self,
        conversation: Option<&str>,
        text: &str,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        self.turn(
            conversation,
            Author::Person(None),
            text.into(),
            port,
            settings,
            integrations,
        )
        .await
    }

    pub async fn ask_for_pipeline(
        &self,
        conversation: &str,
        text: &str,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        self.turn(
            Some(conversation),
            Author::Pipeline,
            text.into(),
            port,
            settings,
            integrations,
        )
        .await
    }

    // The same turn, with the message marked with what started it, such as {"task": {"name",
    // "version"}} for a saved task. The marks are for the page; Claude gets only the text.
    pub async fn ask_marked(
        &self,
        conversation: Option<&str>,
        message: Message<'_>,
        marks: &Value,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        self.turn(
            conversation,
            Author::Person(Some(marks)),
            message,
            port,
            settings,
            integrations,
        )
        .await
    }

    // A message Yardbell sends in an existing conversation, with a note for Claude that nobody
    // typed it.
    pub(super) async fn follow_turn(
        &self,
        id: &str,
        note: &str,
        text: &str,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        self.turn(
            Some(id),
            Author::Yardbell(note),
            text.into(),
            port,
            settings,
            integrations,
        )
        .await
    }

    pub async fn ai_turn(
        &self,
        id: &str,
        text: &str,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        let work = self.ai_work(id).ok_or("not the AI's conversation")?;
        let note = crate::ai::note(&work);
        self.turn(
            Some(id),
            Author::Ai(&note),
            text.into(),
            port,
            settings,
            integrations,
        )
        .await
    }

    pub async fn ask_triggered(
        &self,
        opening: Opening<'_>,
        text: &str,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        self.turn(
            None,
            Author::Trigger(&opening),
            text.into(),
            port,
            settings,
            integrations,
        )
        .await
    }

    async fn turn(
        &self,
        conversation: Option<&str>,
        sender: Author<'_>,
        message: Message<'_>,
        port: u16,
        settings: &DispatchSettings,
        integrations: Option<&str>,
    ) -> Result<(String, mpsc::Receiver<Value>), String> {
        let Message { text, files } = message;
        let text = text.trim();
        if text.is_empty() && files.is_empty() {
            return Err("type a task first".into());
        }
        let runs_on = self.runs_on(conversation, settings)?;
        attachments::check(&files, runs_on)?;
        self.may_answer(conversation, runs_on, &sender)?;
        let plan = ways::plan(runs_on, settings)?;
        if let Plan::Lines(backend) = &plan {
            let mut files = files.iter();
            let picture = files.find(|f| Kind::of(&f.bytes) != Some(Kind::Text));
            if let (Some(f), false) = (picture, backend.takes_pictures()) {
                return Err(backend::lines::only_text(backend.label(), &f.name));
            }
        }
        let binary = self.agent(runs_on, &plan).await?;
        let cancel = Arc::new(Notify::new());
        let token = crate::mcp::new_token();
        let (tx, rx) = mpsc::channel(64);
        let (id, resume, prompt, files) = self.begin(
            conversation,
            runs_on,
            sender,
            Message { text, files },
            Answering {
                cancel: cancel.clone(),
                token: token.clone(),
            },
            tx.clone(),
        )?;
        self.withdrawn();
        if let Err(e) = attachments::write(&files) {
            if let Some(c) = self.shared.lock().get_mut(&id) {
                c.stored.events.pop();
            }
            self.shared.finish(&id);
            return Err(e);
        }
        let token_files = TokenFiles {
            dir: self.shared.dir.clone(),
            id: id.clone(),
        };
        let given = match runs_on {
            RunsOn::Claude => self.write_mcp_config(port, &id, &token).map(Some),
            RunsOn::Other("openclaude") => self.write_mcp_config(port, &id, &token).map(Some),
            RunsOn::Other(_) => self.write_relay_file(port, &id, &token).map(Some),
            RunsOn::Codex | RunsOn::Gemini | RunsOn::Opencode => Ok(None),
        };
        let given = match given {
            Ok(given) => given,
            Err(e) => {
                drop(token_files);
                self.shared.finish(&id);
                return Err(e);
            }
        };
        let relay = match &given {
            Some(file) if !runs_on.confirmed() => self.relay_to(file),
            _ => Vec::new(),
        };
        let (remembered, omitted) = self.memory.for_prompt();
        let instructions = system_prompt(
            settings,
            integrations,
            &memory_section(&remembered, omitted),
        );
        let plain = prompt;
        let keeps = match &plan {
            Plan::Lines(backend) => backend.keeps_instructions(),
            Plan::Acp { .. } => true,
        };
        let prompt = if keeps {
            self.told(&id, &instructions, resume.is_some(), plain.clone())
        } else {
            plain.clone()
        };
        self.shared.save(&id);
        let work = match plan {
            Plan::Lines(backend) => backend
                .launch(
                    binary,
                    &TurnSpec {
                        prompt: &prompt,
                        system_prompt: &instructions,
                        settings,
                        resume: resume.as_deref(),
                        dir: &self.shared.dir,
                        port,
                        conversation: &id,
                        token: &token,
                        mcp_config: given.as_deref(),
                        relay: &relay,
                        files: &files,
                    },
                )
                .map(|launch| Work::Lines(backend, launch)),
            Plan::Acp { acp, .. } => ways::folder(&self.shared.dir, &id).map(|folder| {
                let earlier = self.earlier(&id);
                Work::Acp(acp::Start {
                    label: runs_on.label().to_string(),
                    argv: binary,
                    acp,
                    folder,
                    relay,
                    resume,
                    again: prompt,
                    fresh: ways::with_instructions(&instructions, &format!("{earlier}{plain}")),
                    files,
                })
            }),
        };
        let work = match work {
            Ok(work) => work,
            Err(e) => {
                drop(token_files);
                self.shared.finish(&id);
                return Err(e);
            }
        };
        let shared = self.shared.clone();
        let turn = id.clone();
        let limit = self.turn_limit;
        tokio::spawn(async move {
            let outcome =
                tokio::time::timeout(limit, work.run(runs_on, &shared, &turn, &tx, cancel))
                    .await
                    .unwrap_or_else(|_| {
                        Err("Dispatch took longer than 15 minutes and was stopped".into())
                    });
            shared.ended(&turn);
            drop(token_files);
            if runs_on == RunsOn::Codex {
                codex_usage(&shared, &turn).await;
            }
            if let Err(message) = outcome {
                let event = json!({ "role": "error", "text": message });
                shared.push(&turn, event.clone());
                let _ = tx.send(event).await;
            }
            shared.finish(&turn);
            let _ = tx.send(json!({ "role": "done" })).await;
        });
        Ok((id, rx))
    }
}

enum Work {
    Lines(&'static dyn Backend, Launch),
    Acp(acp::Start),
}

impl Work {
    async fn run(
        self,
        runs_on: RunsOn,
        shared: &Shared,
        id: &str,
        tx: &mpsc::Sender<Value>,
        cancel: Arc<Notify>,
    ) -> Result<(), String> {
        match self {
            Work::Lines(backend, launch) => {
                run_turn(launch, runs_on, backend, shared, id, tx, cancel).await
            }
            Work::Acp(start) => acp::run(start, shared, id, tx, cancel).await,
        }
    }
}

// An agent installed with npm runs behind a launcher, so ending the process Yardbell started would
// leave the agent itself at work. It gets a group of its own, which ends with this value, and so
// does what it started in other groups.
pub(super) struct Group {
    all: Option<Arc<Started>>,
    _tmux: Option<TmuxFolder>,
}

// The first tmux session anyone starts in the usual place starts a server there, which holds all
// later ones. One started by an agent would take the person's sessions with it when the turn ends,
// so an agent's tmux gets a place of its own. The path of its socket has to stay short.
struct TmuxFolder(PathBuf);

impl TmuxFolder {
    fn make(turn: &str) -> Option<TmuxFolder> {
        let path = Path::new("/tmp").join(format!("yardbell-tmux-{turn}"));
        let made = std::fs::DirBuilder::new().mode(0o700).create(&path);
        made.is_ok().then_some(TmuxFolder(path))
    }
}

impl Drop for TmuxFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Group {
    pub(super) fn start(command: &mut tokio::process::Command) -> std::io::Result<(Child, Group)> {
        let mark = new_id();
        command.env(started::MARK, &mark);
        command.env_remove("TMUX").env_remove("TMUX_PANE");
        let tmux = TmuxFolder::make(&mark);
        if let Some(tmux) = &tmux {
            command.env("TMUX_TMPDIR", &tmux.0);
        }
        unsafe {
            command.pre_exec(crate::shell::new_session);
        }
        let child = command.kill_on_drop(true).spawn()?;
        let all = Arc::new(Started::new(child.id(), &mark));
        let watched = Arc::downgrade(&all);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(started::LOOK_EVERY).await;
                let Some(all) = watched.upgrade() else { return };
                let _ = tokio::task::spawn_blocking(move || all.look()).await;
            }
        });
        let group = Group {
            all: Some(all),
            _tmux: tmux,
        };
        Ok((child, group))
    }

    pub(super) fn started(&self) -> Option<Arc<Started>> {
        self.all.clone()
    }

    // Waits until the agent has ended by itself, but leaves it to be collected: until then its
    // group's number cannot be given to anything else.
    async fn agent_ended(&self) {
        while self.all.as_ref().is_some_and(|all| !all.agent_ended()) {
            tokio::time::sleep(LOOK_FOR_END).await;
        }
    }

    pub(super) fn end(&mut self) {
        if let Some(all) = self.all.take() {
            all.end();
        }
    }

    fn leave(&mut self) {
        self.all = None;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.end();
    }
}

const LOOK_FOR_END: Duration = Duration::from_millis(10);
const VERSION_READ: u64 = 64 * 1024;

async fn version_of(argv: &[String], label: &str, binary: &str) -> Result<String, String> {
    let (mut child, mut group) = Group::start(
        tokio::process::Command::new(&argv[0])
            .args(&argv[1..])
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .map_err(|e| format!("cannot start {label}: {e}"))?;
    let mut said = Vec::new();
    let mut stdout = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(VERSION_READ);
    let answered = async {
        stdout.read_to_end(&mut said).await?;
        drop(stdout);
        child.wait().await
    };
    tokio::time::timeout(Duration::from_secs(10), answered)
        .await
        .map_err(|_| format!("{binary} --version did not answer within 10 seconds"))?
        .map_err(|e| format!("cannot start {label}: {e}"))?;
    group.leave();
    Ok(String::from_utf8_lossy(&said).into_owned())
}

async fn codex_usage(shared: &Shared, id: &str) {
    let thread = shared.lock().get(id).and_then(|c| c.stored.session.clone());
    let (Some(home), Some(thread)) = (shared.codex_home.clone(), thread) else {
        return;
    };
    if let Some(usage) = codex::usage_after(home, thread).await {
        shared.keep_usage(RunsOn::Codex, usage);
    }
}

// An agent that prints its answer in pieces gets one message for the pieces between two steps.
pub(super) async fn say(shared: &Shared, id: &str, tx: &mpsc::Sender<Value>, said: &mut String) {
    if let Some(event) = backend::assistant(&std::mem::take(said)) {
        shared.push(id, event.clone());
        let _ = tx.send(event).await;
    }
}

// A step that changes something, and an ask of the AI, is recorded by the MCP server as an event of
// its own.
pub(super) fn records_itself(tool: &str) -> bool {
    actions::changes_something(tool) || crate::mcp_ai::RECORDS.contains(&tool)
}

#[allow(clippy::too_many_arguments)]
async fn run_turn(
    launch: Launch,
    runs_on: RunsOn,
    backend: &'static dyn Backend,
    shared: &Shared,
    id: &str,
    tx: &mpsc::Sender<Value>,
    cancel: Arc<Notify>,
) -> Result<(), String> {
    let label = backend.label();
    let argv = &launch.argv;
    let mut command = tokio::process::Command::new(&argv[0]);
    for name in launch.unset {
        command.env_remove(name);
    }
    command
        .args(&argv[1..])
        .envs(launch.env)
        .current_dir(launch.cwd.as_ref().unwrap_or(&shared.dir))
        .stdin(if launch.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, mut group) =
        Group::start(&mut command).map_err(|e| format!("cannot start {label}: {e}"))?;
    if let Some(c) = shared.lock().get_mut(id) {
        c.started = group.started();
    }
    if let (Some(text), Some(mut stdin)) = (launch.stdin, child.stdin.take()) {
        tokio::spawn(async move {
            let _ = stdin.write_all(text.as_bytes()).await;
        });
    }
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let mut complaint = Complaint::of(stderr);
    let mut lines = Output::new(stdout);
    let mut tools = HashMap::new();
    let mut finished = false;
    let mut failed = false;
    let mut said = String::new();
    let mut unexplained = None;
    let mut begun = false;
    loop {
        let line = tokio::select! {
            line = lines.next() => line,
            _ = complaint.flooded() => Err(TooLong),
            _ = cancel.notified() => {
                group.end();
                let _ = child.kill().await;
                say(shared, id, tx, &mut said).await;
                return Err("stopped".into());
            }
        };
        let line = match line {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(TooLong) => {
                group.end();
                let _ = child.kill().await;
                say(shared, id, tx, &mut said).await;
                return Err(output::too_long(label));
            }
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(session) = backend.session_of(&message) {
            if let Some(c) = shared.lock().get_mut(id) {
                c.stored.session = Some(session);
            }
        }
        finished |= backend.finished(&message);
        if launch.no_sign_in && !begun {
            if let Some(text) = backend.unexplained(&message) {
                unexplained = Some(text.to_string());
                continue;
            }
        }
        begun = true;
        if let Some(found) = backend.usage_of(&message) {
            shared.set_usage(found);
        }
        if let Some(used) = backend.tokens_of(&message) {
            if let Some(c) = shared.lock().get_mut(id) {
                c.stored
                    .tokens
                    .get_or_insert_with(Default::default)
                    .add(used);
            }
        }
        for event in backend.events_of(&message, &mut tools) {
            if matches!(event["role"].as_str(), Some("tool" | "tool_result"))
                && event["name"].as_str().is_some_and(records_itself)
            {
                continue;
            }
            if event["delta"] == true {
                said.push_str(event["text"].as_str().unwrap_or_default());
                continue;
            }
            say(shared, id, tx, &mut said).await;
            failed |= event["role"] == "error";
            shared.push(id, event.clone());
            let _ = tx.send(event).await;
        }
    }
    say(shared, id, tx, &mut said).await;
    let ending = async {
        group.agent_ended().await;
        group.end();
        let status = child.wait().await.map_err(|e| e.to_string())?;
        Ok::<_, String>((status, complaint.all().await))
    };
    let (status, stderr) = tokio::select! {
        ended = ending => ended?,
        _ = cancel.notified() => return Err("stopped".into()),
    };
    if let Some(text) = unexplained {
        return Err(if begun {
            text
        } else {
            format!(
                "{label} said: {text} One possible cause is a missing sign-in on this machine. {}, then send the message again",
                backend.sign_in_with()
            )
        });
    }
    if !finished && !failed && backend.signed_out(status.code(), &stderr) {
        return Err(backend::sign_in(backend));
    }
    let reached = shared.lock().get(id).is_some_and(|c| c.reached);
    let cut_off = !reached
        && match runs_on {
            RunsOn::Claude => false,
            RunsOn::Codex => status.success() || codex::mentions_mcp(&stderr),
            RunsOn::Gemini | RunsOn::Opencode | RunsOn::Other(_) => status.success() && !failed,
        };
    if cut_off {
        return Err(backend::unreachable(label, &stderr));
    }
    if !status.success() && !finished {
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("{label} stopped with {status}")
        } else {
            format!("{label} stopped: {detail}")
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::tests::{conversation, drain, fake_argv, fake_claude, start_input};
    use crate::dispatch::{By, Refusal};
    use crate::testing::FakeRunner;

    const VERSION: &str = r#"[ "$1" = --version ] && echo 'codex-cli 0.165.0' && exit 0"#;
    // What Codex does first with a reachable server: a request to Yardbell's MCP server, with the
    // token Yardbell gave it.
    const REACH: &str = r#"for a in "$@"; do case "$a" in
  *yardbell.url=*) port=${a##*:}; port=${port%%/*} ;;
esac; done
exec 3<>"/dev/tcp/127.0.0.1/$port"
printf 'POST /mcp HTTP/1.0\r\nAuthorization: Bearer %s\r\n\r\n' "$YARDBELL_DISPATCH_TOKEN" >&3
cat <&3 >/dev/null"#;

    fn codex_argv(dir: &Path, script: &str) -> Vec<String> {
        fake_argv(dir, "codex", "/bin/bash", script)
    }

    fn fake_codex(dir: &Path, script: &str) -> Arc<Dispatch> {
        Arc::new(
            Dispatch::new(Arc::new(FakeRunner::default()), dir.join("dispatch"))
                .with_agent(RunsOn::Codex, codex_argv(dir, script))
                .with_codex_home(dir.join("codex-home")),
        )
    }

    // A stand-in for Yardbell's MCP server that only notes which conversation reached it.
    async fn mcp_stub(dispatch: Arc<Dispatch>) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let dispatch = dispatch.clone();
                tokio::spawn(async move {
                    let mut request = String::new();
                    let mut buf = vec![0; 4096];
                    while !request.contains("\r\n\r\n") {
                        let n = socket.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        request.push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                    let given = "Authorization: Bearer ";
                    let token = request.lines().find_map(|l| l.strip_prefix(given));
                    if let Some(id) = token.and_then(|t| dispatch.conversation_of(t.trim())) {
                        dispatch.reached(&id);
                    }
                    let _ = socket
                        .write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n")
                        .await;
                });
            }
        });
        port
    }

    // What the real Gemini CLI does first with a reachable server, with the token from the private
    // settings file in the folder it is started in.
    const GEMINI_REACH: &str = r#"[ "$1" = --version ] && echo 0.61.0 && exit 0
echo x >> "$RUNS"
settings=$(cat .gemini/settings.json)
token=${settings#*Bearer }; token=${token%%\"*}
port=${settings#*127.0.0.1:}; port=${port%%/*}
exec 3<>"/dev/tcp/127.0.0.1/$port"
printf 'POST /mcp HTTP/1.0\r\nAuthorization: Bearer %s\r\n\r\n' "$token" >&3
cat <&3 >/dev/null"#;

    fn running_on(dir: &Path, runs_on: RunsOn, script: &str) -> Arc<Dispatch> {
        let argv = fake_argv(
            dir,
            runs_on.name(),
            "/bin/bash",
            &script.replace("$RUNS", &dir.join("runs").display().to_string()),
        );
        Arc::new(
            Dispatch::new(Arc::new(FakeRunner::default()), dir.join("dispatch"))
                .with_agent(runs_on, argv),
        )
    }

    fn settings_on(runs_on: RunsOn) -> DispatchSettings {
        DispatchSettings {
            runs_on,
            ..DispatchSettings::default()
        }
    }

    #[tokio::test]
    async fn a_gemini_turn_joins_its_answer_and_keeps_its_session() {
        let dir = tempfile::tempdir().unwrap();
        let script = format!(
            r#"{GEMINI_REACH}
echo "$@" >> {}
echo '{{"type":"init","session_id":"g1"}}'
echo '{{"type":"message","role":"assistant","content":"Loo","delta":true}}'
echo '{{"type":"message","role":"assistant","content":"king","delta":true}}'
echo '{{"type":"tool_use","tool_name":"mcp_yardbell_list_machines","tool_id":"1","parameters":{{}}}}'
echo '{{"type":"tool_result","tool_id":"1","status":"success","output":"hp is up"}}'
echo '{{"type":"message","role":"assistant","content":"Done","delta":true}}'
echo '{{"type":"result","status":"success","stats":{{"input":5,"output_tokens":2,"cached":0}}}}'"#,
            dir.path().join("args").display()
        );
        let dispatch = running_on(dir.path(), RunsOn::Gemini, &script);
        let port = mcp_stub(dispatch.clone()).await;
        let settings = settings_on(RunsOn::Gemini);
        let (id, rx) = dispatch
            .ask(None, "hi", port, &settings, None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "assistant", "text": "Looking" }),
                json!({ "role": "tool", "name": "list_machines", "input": {} }),
                json!({ "role": "tool_result", "name": "list_machines", "text": "hp is up", "is_error": false }),
                json!({ "role": "assistant", "text": "Done" }),
                json!({ "role": "done" }),
            ]
        );
        let claude = DispatchSettings::default();
        let (_, rx) = dispatch
            .ask(Some(&id), "more", port, &claude, None)
            .await
            .unwrap();
        drain(rx).await;
        let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
        let runs: Vec<&str> = args.lines().collect();
        assert_eq!(runs.len(), 2, "it stays on Gemini CLI: {args}");
        assert!(!runs[0].contains("--resume") && runs[1].ends_with("--resume g1"));
        let files = dir.path().join("dispatch/gemini").join(&id);
        assert!(files.exists());
        dispatch.delete(&id).unwrap();
        assert!(!files.exists(), "the token goes with the conversation");
    }

    #[tokio::test]
    async fn a_turn_that_never_reached_yardbell_fails_on_every_agent_that_hides_it() {
        for (runs_on, said) in [
            (
                RunsOn::Gemini,
                r#"{"type":"result","status":"success","stats":{}}"#,
            ),
            (
                RunsOn::Opencode,
                r#"{"type":"step_finish","sessionID":"s","part":{"reason":"stop"}}"#,
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let script = format!(
                "[ \"$1\" = --version ] && echo 1.14.41 && exit 0\ncat >/dev/null\necho '{said}'"
            );
            let dispatch = running_on(dir.path(), runs_on, &script);
            let settings = settings_on(runs_on);
            let (_, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
            let events = drain(rx).await;
            assert_eq!(
                events[0]["text"],
                format!(
                    "{} could not reach Yardbell's tools, so Dispatch could not act on this message",
                    runs_on.label()
                )
            );
        }
    }

    #[tokio::test]
    async fn an_error_opencode_reports_is_shown_once_and_alone() {
        let dir = tempfile::tempdir().unwrap();
        let script = r#"[ "$1" = --version ] && echo 1.14.41 && exit 0
cat >/dev/null
echo '{"type":"error","sessionID":"s","error":{"name":"UnknownError","data":{"message":"Model not found: a/b."}}}'"#;
        let dispatch = running_on(dir.path(), RunsOn::Opencode, script);
        let settings = settings_on(RunsOn::Opencode);
        let (_, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "error", "text": "Model not found: a/b." }),
                json!({ "role": "done" }),
            ]
        );
    }

    // An agent behind a launcher, as npm installs it: the shell Yardbell starts waits for a child
    // that does the work, here a line in a file every 20 ms.
    fn behind_a_launcher(dir: &Path, then: &str) -> Arc<Dispatch> {
        let work = dir.join("work");
        let script = format!(
            "(i=0; while [ $i -lt 1000 ]; do i=$((i+1)); echo x >> {}; sleep 0.02; done) >/dev/null 2>&1 &\necho '{{\"type\":\"system\"}}'\n{then}",
            work.display()
        );
        Arc::new(fake_claude(dir, &script))
    }

    // What Claude Code was given to reach Yardbell, kept past the turn beside its arguments.
    const KEEP_CONFIG: &str =
        r#"for a in "$@"; do case "$a" in *.json) cp "$a" "$(dirname "$0")/config" ;; esac; done"#;

    async fn lines(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("work")).map_or(0, |t| t.lines().count())
    }

    async fn at_work(dir: &Path) {
        for _ in 0..500 {
            if lines(dir).await > 2 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the agent never started");
    }

    async fn at_rest(dir: &Path) -> bool {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let before = lines(dir).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        lines(dir).await == before
    }

    #[tokio::test]
    async fn stop_ends_an_agent_behind_a_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = behind_a_launcher(dir.path(), "wait");
        let settings = DispatchSettings::default();
        let (id, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
        at_work(dir.path()).await;
        assert!(dispatch.is_running(&id));
        dispatch.stop(&id);
        assert!(!dispatch.is_running(&id));
        let events = drain(rx).await;
        assert_eq!(events[0]["text"], "stopped");
        assert!(at_rest(dir.path()).await);
    }

    // An agent that starts work in a session of its own, as a detached shell command does.
    fn detaching(dir: &Path, then: &str) -> Arc<Dispatch> {
        let script = format!(
            "perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' /bin/sh -c 'while :; do echo x >> {}; sleep 0.02; done' >/dev/null 2>&1 &\n{then}",
            dir.join("work").display()
        );
        Arc::new(fake_claude(dir, &script))
    }

    #[tokio::test]
    async fn every_end_of_a_turn_ends_what_runs_in_a_group_of_its_own() {
        const WORKING: &str = r#"while [ ! -s "$(dirname "$0")/work" ]; do sleep 0.02; done"#;
        for (then, stop) in [
            ("wait".to_string(), true),
            (format!("{WORKING}\necho '{{\"type\":\"result\"}}'"), false),
            (format!("{WORKING}\nexit 3"), false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let dispatch = detaching(dir.path(), &then);
            let settings = DispatchSettings::default();
            let (id, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
            if stop {
                at_work(dir.path()).await;
                dispatch.stop(&id);
            }
            drain(rx).await;
            assert!(lines(dir.path()).await > 0, "{then}");
            assert!(at_rest(dir.path()).await, "{then}");
        }
    }

    // Ended by the agent itself before the first look at what it started, so only the group and
    // where a process comes from can tell.
    #[tokio::test]
    async fn what_an_agent_starts_as_it_ends_does_not_outlive_the_answer() {
        const LOOP: &str = "/bin/sh -c 'while :; do echo x >> \"$0\"; /bin/sleep 0.02; done'";
        const DETACH: &str = "/usr/bin/perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' ";
        for own_session in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let work = dir.path().join("work").display().to_string();
            let start = format!("{}{LOOP}", if own_session { DETACH } else { "" });
            let script = format!(
                "echo '{{\"type\":\"result\"}}'\n{start} \"{work}\" >/dev/null 2>&1 &\nwhile [ ! -s \"{work}\" ]; do /bin/sleep 0.01; done"
            );
            let dispatch = Arc::new(fake_claude(dir.path(), &script));
            let settings = DispatchSettings::default();
            let (_, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
            drain(rx).await;
            assert!(lines(dir.path()).await > 0);
            assert!(at_rest(dir.path()).await, "own session: {own_session}");
        }
    }

    // A tmux server of the test's own, which goes with its folder however the test ends.
    struct UsualTmux(tempfile::TempDir);

    impl UsualTmux {
        fn run(&self, args: &[&str]) -> bool {
            std::process::Command::new("tmux")
                .args(["-f", "/dev/null"])
                .args(args)
                .env("TMUX_TMPDIR", self.0.path())
                .env_remove("TMUX")
                .status()
                .unwrap()
                .success()
        }
    }

    impl Drop for UsualTmux {
        fn drop(&mut self) {
            self.run(&["kill-server"]);
        }
    }

    // The agent's tmux is asked for in the usual place, here one that only this test uses.
    #[tokio::test]
    async fn a_tmux_the_agent_starts_ends_without_the_sessions_of_the_person() {
        let tmux = std::process::Command::new("tmux").arg("-V").output();
        if tmux.is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let folder = tempfile::Builder::new()
            .prefix("yb-test-")
            .tempdir_in("/tmp");
        let usual = UsualTmux(folder.unwrap());
        let script = format!(
            "export TMUX_TMPDIR=\"${{TMUX_TMPDIR:-{0}}}\"\nunset TMUX\ntmux -f /dev/null new -d -s work 'while :; do echo x >> {1}; sleep 0.02; done'\nwhile [ ! -e \"$(dirname \"$0\")/go\" ]; do sleep 0.02; done\necho '{{\"type\":\"result\"}}'",
            usual.0.path().display(),
            dir.path().join("work").display()
        );
        let dispatch = Arc::new(fake_claude(dir.path(), &script));
        let settings = DispatchSettings::default();
        let (_, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
        at_work(dir.path()).await;
        assert!(usual.run(&["new", "-d", "-s", "mine", "sleep 60"]));
        std::fs::write(dir.path().join("go"), "").unwrap();
        drain(rx).await;
        let kept = usual.run(&["has-session", "-t", "=mine"]);
        assert!(kept, "the person's session went with the agent's");
        assert!(at_rest(dir.path()).await, "the agent's session goes on");
    }

    // What ends a turn also ends its token and takes the file away that held it.
    #[tokio::test]
    async fn the_token_and_its_file_go_at_every_end_of_a_turn() {
        let limit = Duration::from_secs(3);
        for (then, stop, said) in [
            ("sleep 60", true, "stopped"),
            ("echo '{\"type\":\"result\"}'", false, ""),
            ("exit 3", false, ""),
            ("sleep 60", false, "longer than 15 minutes"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let kept = dir.path().join("config");
            let wait = "while [ ! -e \"$(dirname \"$0\")/go\" ]; do sleep 0.02; done";
            let script = format!("{KEEP_CONFIG}\n{wait}\n{then}");
            let mut dispatch = fake_claude(dir.path(), &script);
            if said.contains("minutes") {
                dispatch = dispatch.with_turn_limit(limit);
            }
            let dispatch = Arc::new(dispatch);
            let settings = DispatchSettings::default();
            let (id, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
            let token = dispatch.token_of(&id).unwrap();
            assert_eq!(dispatch.conversation_of(&token), Some(id.clone()));
            for _ in 0..500 {
                if std::fs::read_to_string(&kept).is_ok_and(|t| t.contains(&token)) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(std::fs::read_to_string(&kept).unwrap().contains(&token));
            std::fs::write(dir.path().join("go"), "").unwrap();
            if stop {
                dispatch.stop(&id);
                assert_eq!(dispatch.conversation_of(&token), None, "at once");
            }
            let events = drain(rx).await;
            assert!(
                events[0]["text"].as_str().unwrap_or("").contains(said),
                "{events:?}"
            );
            assert_eq!(dispatch.conversation_of(&token), None, "{then}");
            assert!(!dir.path().join(format!("dispatch/mcp/{id}.json")).exists());
        }
    }

    #[tokio::test]
    async fn a_token_file_is_removed_when_the_agent_cannot_start() {
        for (runs_on, kind) in [(RunsOn::Claude, "json"), (stand_in(), "relay")] {
            let dir = tempfile::tempdir().unwrap();
            let (dispatch, port) = match runs_on {
                RunsOn::Claude => (Arc::new(fake_claude(dir.path(), "true")), 9),
                _ => acp_dispatch(dir.path()).await,
            };
            let settings = match runs_on {
                RunsOn::Claude => settings_on(runs_on),
                _ => acp_settings("--acp"),
            };
            // The place its folder or its program should be is taken away.
            match runs_on {
                RunsOn::Claude => {
                    dispatch
                        .agent(runs_on, &Plan::Lines(backend::of(runs_on)))
                        .await
                        .unwrap();
                    std::fs::write(dir.path().join("claude"), "#!/no/such/program\n").unwrap();
                }
                _ => {
                    std::fs::create_dir_all(dir.path().join("dispatch")).unwrap();
                    std::fs::write(dir.path().join("dispatch/agents"), "not a folder").unwrap();
                }
            }
            if let Ok((_, rx)) = dispatch.ask(None, "hi", port, &settings, None).await {
                drain(rx).await;
            }
            let id = dispatch.list()[0]["id"].as_str().unwrap().to_string();
            assert!(!dir
                .path()
                .join(format!("dispatch/mcp/{id}.{kind}"))
                .exists());
            assert_eq!(dispatch.token_of(&id), None);
        }
    }

    #[tokio::test]
    async fn a_picture_for_an_agent_that_takes_none_is_refused_before_the_turn() {
        for name in ["pi", "amp", "jcode", "dsh"] {
            let runs_on = RunsOn::named(name).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let dispatch = running_on(dir.path(), runs_on, "echo x >> $RUNS");
            let mut settings = settings_on(runs_on);
            let command = ways::way(name).unwrap().command().unwrap();
            settings.turned_on.insert(name.into(), command);
            let message = Message {
                text: "see",
                files: vec![attach("a.png", PNG)],
            };
            let about = json!({});
            let asked = dispatch.ask_marked(None, message, &about, 9, &settings, None);
            let why = asked.await.unwrap_err();
            assert!(why.contains("only text files, so a.png cannot"), "{why}");
            assert_eq!(dispatch.list(), json!([]));
            assert!(!dir.path().join("dispatch/mcp").exists());
            assert!(!dir.path().join("runs").exists(), "it never started");
        }
    }

    #[tokio::test]
    async fn a_line_without_an_end_stops_the_agent_and_one_that_is_not_text_is_left_out() {
        let flood = "head -c 3000000 /dev/zero | tr '\\0' x";
        for (script, wanted) in [
            (format!("{flood}\nsleep 60"), "stopped because it printed a line of more than"),
            (format!("{flood} >&2\nsleep 60"), "stopped because it printed a line of more than"),
            (
                "printf '\\377\\376 not text\\n'\necho '{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"still here\"}]}}'\necho '{\"type\":\"result\"}'".to_string(),
                "still here",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let dispatch = Arc::new(fake_claude(dir.path(), &script));
            let settings = DispatchSettings::default();
            let (_, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
            let events = tokio::time::timeout(Duration::from_secs(20), drain(rx))
                .await
                .expect("the turn ends");
            assert!(events[0]["text"].as_str().unwrap().contains(wanted), "{events:?}");
            assert_eq!(events.len(), 2, "{events:?}");
        }
    }

    #[tokio::test]
    async fn the_server_ending_ends_the_agents() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = behind_a_launcher(dir.path(), "wait");
        let settings = DispatchSettings::default();
        let (id, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
        at_work(dir.path()).await;
        dispatch.end_agents();
        assert!(!dispatch.is_running(&id));
        tokio::time::timeout(Duration::from_secs(5), drain(rx))
            .await
            .expect("the turn ends with its agent");
        assert!(at_rest(dir.path()).await);
    }

    #[tokio::test]
    async fn a_launcher_that_fails_takes_the_agent_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = behind_a_launcher(dir.path(), "sleep 0.2\necho broken >&2\nexit 3");
        let settings = DispatchSettings::default();
        let (_, rx) = dispatch.ask(None, "hi", 9, &settings, None).await.unwrap();
        let events = drain(rx).await;
        assert_eq!(events[0]["text"], "Claude Code stopped: broken");
        assert!(at_rest(dir.path()).await);
    }

    #[tokio::test]
    async fn the_time_limit_ends_an_agent_behind_a_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = behind_a_launcher(dir.path(), "wait");
        let launch = Launch {
            argv: dispatch
                .agent(RunsOn::Claude, &Plan::Lines(backend::of(RunsOn::Claude)))
                .await
                .unwrap(),
            env: Vec::new(),
            unset: &[],
            no_sign_in: false,
            stdin: None,
            cwd: Some(dir.path().into()),
        };
        let (tx, _rx) = mpsc::channel(64);
        let turn = run_turn(
            launch,
            RunsOn::Claude,
            backend::of(RunsOn::Claude),
            &dispatch.shared,
            "none",
            &tx,
            Arc::new(Notify::new()),
        );
        tokio::select! {
            _ = turn => panic!("it waits"),
            _ = at_work(dir.path()) => {}
        }
        assert!(at_rest(dir.path()).await);
    }

    #[tokio::test]
    async fn an_agent_nobody_is_signed_in_to_says_so() {
        for (runs_on, end, wanted) in [
            (
                RunsOn::Gemini,
                "echo 'Manual authorization is required' >&2; exit 41",
                "Gemini CLI is not signed in on this machine. Run gemini in a terminal there and sign in, then send the message again",
            ),
            (
                RunsOn::Opencode,
                "echo 'error: no providers found' >&2",
                "opencode is not signed in on this machine. Run opencode auth login there, or choose a model for opencode in Settings, which an organization account needs, then send the message again",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let script =
                format!("[ \"$1\" = --version ] && echo 1.14.41 && exit 0\ncat >/dev/null\n{end}");
            let dispatch = running_on(dir.path(), runs_on, &script);
            let settings = settings_on(runs_on);
            let (_, rx) = dispatch.ask(None, "y", 9, &settings, None).await.unwrap();
            assert_eq!(drain(rx).await[0], json!({ "role": "error", "text": wanted }));
        }
    }

    #[tokio::test]
    async fn an_unexplained_error_may_be_a_missing_sign_in_only_before_any_step() {
        const LOST: &str = r#"{"type":"error","sessionID":"s","error":{"name":"UnknownError","data":{"message":"Unexpected server error. Check server logs for details.","ref":"err_1"}}}"#;
        const OTHER: &str = r#"{"type":"error","sessionID":"s","error":{"name":"UnknownError","data":{"message":"The disk is full"}}}"#;
        const STEP: &str = r#"{"type":"step_start","sessionID":"s","part":{}}"#;
        const PLAIN: &str = "Unexpected server error. Check server logs for details.";
        for (no_sign_in, lines, wanted) in [
            (true, vec![LOST], "opencode said: Unexpected server error. Check server logs for details. One possible cause is a missing sign-in on this machine. Run opencode auth login there, or choose a model for opencode in Settings, which an organization account needs, then send the message again"),
            (false, vec![LOST], PLAIN),
            (true, vec![STEP, LOST], PLAIN),
            (true, vec![LOST, STEP], PLAIN),
            (true, vec![OTHER], "The disk is full"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let script: String = lines.iter().map(|l| format!("echo '{l}'\n")).collect();
            let dispatch = running_on(dir.path(), RunsOn::Opencode, &format!("[ \"$1\" = --version ] && echo 1.19.6 && exit 0\n{script}exit 1"));
            let launch = Launch {
                argv: dispatch
                    .agent(RunsOn::Opencode, &Plan::Lines(backend::of(RunsOn::Opencode)))
                    .await
                    .unwrap(),
                env: Vec::new(),
                unset: &[],
                no_sign_in,
                stdin: None,
                cwd: Some(dir.path().into()),
            };
            let (tx, mut rx) = mpsc::channel(64);
            let stop = Arc::new(Notify::new());
            let ended =
                run_turn(launch, RunsOn::Opencode, backend::of(RunsOn::Opencode), &dispatch.shared, "none", &tx, stop).await;
            drop(tx);
            let mut said = Vec::new();
            while let Some(event) = rx.recv().await {
                said.push(event["text"].as_str().unwrap_or_default().to_string());
            }
            said.extend(ended.err());
            assert_eq!(said, [wanted], "{no_sign_in} {lines:?}");
        }
    }

    #[tokio::test]
    async fn an_agent_that_is_missing_or_too_new_is_named_before_anything_starts() {
        let dir = tempfile::tempdir().unwrap();
        let none = Dispatch::new(Arc::new(FakeRunner::default()), dir.path().join("dispatch"));
        let asked = none
            .ask(None, "hi", 9, &settings_on(RunsOn::Gemini), None)
            .await;
        assert_eq!(
            asked.err().unwrap(),
            "Gemini CLI is not installed on this machine, Dispatch needs it"
        );
        let newer = running_on(dir.path(), RunsOn::Opencode, "echo 2.0.0");
        let asked = newer
            .ask(None, "hi", 9, &settings_on(RunsOn::Opencode), None)
            .await;
        assert!(asked.err().unwrap().contains("has not been checked"));
        assert_eq!(newer.list(), json!([]), "no conversation is left behind");
    }

    fn codex_settings(model: &str) -> DispatchSettings {
        DispatchSettings {
            runs_on: RunsOn::Codex,
            codex_model: model.into(),
            ..DispatchSettings::default()
        }
    }

    #[tokio::test]
    async fn a_new_message_withdraws_waiting_steps_and_tells_dispatch_what_happened() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let dispatch = fake_claude(
            dir.path(),
            &format!(
                r#"printf '%s\n' "$@" > {}
echo '{{"type":"system","subtype":"init","session_id":"s1"}}'"#,
                args.display()
            ),
        );
        let id = conversation(&dispatch, "fix it on hp").await;
        let started = dispatch
            .propose(
                &id,
                "start_session",
                start_input(),
                By::Dispatch,
                None,
                None,
            )
            .unwrap();
        let started = started["id"].as_str().unwrap();
        let waiting = dispatch
            .propose(
                &id,
                "send_to_session",
                json!({ "machine": "hp", "name": "hp-app", "text": "yes" }),
                By::Dispatch,
                None,
                None,
            )
            .unwrap();
        let waiting = waiting["id"].as_str().unwrap();
        dispatch.approve(&id, started, None).unwrap();
        dispatch
            .ran(
                &id,
                started,
                &Ok(json!({ "machine": "hp", "name": "hp-eng-1", "path": "/r/app" })),
            )
            .unwrap();
        let (_, rx) = dispatch
            .ask(
                Some(&id),
                "and the docs",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let sent = std::fs::read_to_string(&args).unwrap();
        assert!(
            sent.starts_with(
                "-p\nWhat happened since your last reply:\n- You proposed starting a session on hp in app on branch eng-1. I approved it, and it started as hp-eng-1 on hp.\n- You proposed typing \"yes\" into hp-app on hp, but I wrote this message before deciding, so it was withdrawn."
            ),
            "{sent}"
        );
        assert!(sent.contains("\n\nMy message:\nand the docs\n--output-format"));
        assert_eq!(
            dispatch.approve(&id, waiting, None),
            Err(Refusal::Taken(
                "this step was withdrawn when you sent a new message".into()
            ))
        );
        let events = dispatch.get(&id).unwrap()["events"].clone();
        assert_eq!(
            events.as_array().unwrap().last().unwrap()["text"],
            "and the docs",
            "the conversation shows the message as typed"
        );

        let (_, rx) = dispatch
            .ask(
                Some(&id),
                "thanks",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        assert!(
            std::fs::read_to_string(&args)
                .unwrap()
                .starts_with("-p\nthanks\n"),
            "nothing is told twice"
        );
    }

    #[tokio::test]
    async fn each_turns_tokens_add_up_on_its_conversation_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let script = r#"echo '{"type":"system","subtype":"init","session_id":"s-1"}'
echo '{"type":"result","is_error":false,"result":"ok","usage":{"input_tokens":10,"output_tokens":5,"cache_creation_input_tokens":2,"cache_read_input_tokens":100}}'"#;
        let dispatch = fake_claude(dir.path(), script);
        let settings = DispatchSettings::default();
        let (id, rx) = dispatch
            .ask(None, "one", 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let (_, rx) = dispatch
            .ask(Some(&id), "two", 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let used = dispatch.tokens_of(&id).unwrap();
        assert_eq!((used.counted(), used.cache_read), (34, 200));
        let reopened = fake_claude(dir.path(), script);
        assert_eq!(reopened.tokens_of(&id), Some(used));

        let quiet = fake_claude(
            dir.path(),
            r#"echo '{"type":"result","is_error":false,"result":"ok"}'"#,
        );
        let (other, rx) = quiet
            .ask(None, "three", 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        assert_eq!(quiet.tokens_of(&other), None, "no figure is not zero");
    }

    #[tokio::test]
    async fn the_ais_ask_is_not_a_tool_line_in_the_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let script = r#"echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"mcp__yardbell__ask_person","input":{}}]}}'
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"Asked."}]}}'
echo '{"type":"assistant","message":{"content":[{"type":"text","text":"I asked."}]}}'
echo '{"type":"result","is_error":false,"result":"I asked."}'"#;
        let dispatch = fake_claude(dir.path(), script);
        let (id, rx) = dispatch
            .ask(None, "go", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "assistant", "text": "I asked." }),
                json!({ "role": "done" })
            ]
        );
        let events = dispatch.get(&id).unwrap()["events"].clone();
        assert!(!events.to_string().contains("ask_person"), "{events}");
    }

    #[tokio::test]
    async fn conversations_resume_their_own_claude_session_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let script = format!(
            r#"printf '%s\n' "$@" > {}
{KEEP_CONFIG}
echo '{{"type":"system","subtype":"init","session_id":"s-'$$'"}}'
echo '{{"type":"rate_limit_event","rate_limit_info":{{"unifiedWindows":{{"five_hour":{{"utilization":0.25,"resetsAt":1}}}}}}}}'
echo '{{"type":"assistant","message":{{"content":[{{"type":"text","text":"Started on mini."}}]}}}}'
echo '{{"type":"result","is_error":false,"result":"Started on mini."}}'"#,
            args.display()
        );
        let dispatch = fake_claude(dir.path(), &script);
        assert_eq!(dispatch.usage(), Value::Null);
        let (first, rx) = dispatch
            .ask(
                None,
                "fix the login bug",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "assistant", "text": "Started on mini." }),
                json!({ "role": "done" })
            ]
        );
        let sent = std::fs::read_to_string(&args).unwrap();
        assert!(sent.starts_with("-p\nfix the login bug\n"), "{sent}");
        assert!(!sent.contains("--resume"));
        let config = std::fs::read_to_string(dir.path().join("config")).unwrap();
        let config: Value = serde_json::from_str(&config).unwrap();
        let bearer = config["mcpServers"]["yardbell"]["headers"]["Authorization"].as_str();
        assert!(bearer.unwrap().starts_with("Bearer yb_"));
        assert!(!dir
            .path()
            .join(format!("dispatch/mcp/{first}.json"))
            .exists());

        let (second, rx) = dispatch
            .ask(
                None,
                "update the docs",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        assert_ne!(first, second);

        let session = dispatch.shared.lock()[&first]
            .stored
            .session
            .clone()
            .unwrap();
        let (again, rx) = dispatch
            .ask(
                Some(&first),
                "and logout",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        assert_eq!(again, first);
        assert!(std::fs::read_to_string(&args)
            .unwrap()
            .ends_with(&format!("--resume\n{session}\n")));

        let list = dispatch.list();
        assert_eq!(list[0]["id"], first.as_str(), "most recent first");
        assert_eq!(list[1]["title"], "update the docs");

        let reopened = fake_claude(dir.path(), &script);
        let convo = reopened.get(&first).unwrap();
        assert_eq!(convo["title"], "fix the login bug");
        assert_eq!(convo["events"].as_array().unwrap().len(), 4);
        assert_eq!(convo["busy"], false);
        assert_eq!(
            reopened.usage()["windows"][0]["used"],
            0.25,
            "the last usage seen survives a restart"
        );
    }

    #[tokio::test]
    async fn the_model_setting_reaches_claude() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let dispatch = fake_claude(
            dir.path(),
            &format!(r#"printf '%s\n' "$@" > {}"#, args.display()),
        );
        let settings = DispatchSettings {
            model: "haiku".into(),
            ..DispatchSettings::default()
        };
        let (_, rx) = dispatch
            .ask(None, "hi", 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        assert!(std::fs::read_to_string(&args)
            .unwrap()
            .ends_with("--model\nhaiku\n"));
    }

    #[tokio::test]
    async fn a_conversation_takes_its_own_agents_model_from_the_next_turn() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let dispatch = fake_claude(
            dir.path(),
            &format!(
                r#"printf '%s\n' "$@" > {}
echo '{{"type":"system","subtype":"init","session_id":"s1"}}'"#,
                args.display()
            ),
        );
        let model = |model: &str| DispatchSettings {
            model: model.into(),
            ..DispatchSettings::default()
        };
        let (id, rx) = dispatch
            .ask(None, "hi", 4000, &model("haiku"), None)
            .await
            .unwrap();
        drain(rx).await;
        assert!(std::fs::read_to_string(&args)
            .unwrap()
            .contains("--model\nhaiku\n"));

        let switched = DispatchSettings {
            model: "opus".into(),
            ..codex_settings("gpt-6.1-sol")
        };
        let (_, rx) = dispatch
            .ask(Some(&id), "again", 4000, &switched, None)
            .await
            .unwrap();
        drain(rx).await;
        let ran = std::fs::read_to_string(&args).unwrap();
        assert!(
            ran.contains("--model\nopus\n--resume\ns1\n"),
            "the Claude conversation resumes on Claude's new model: {ran}"
        );
        assert!(!ran.contains("gpt-6.1-sol"), "{ran}");

        let (_, rx) = dispatch
            .ask(Some(&id), "default", 4000, &model(""), None)
            .await
            .unwrap();
        drain(rx).await;
        let ran = std::fs::read_to_string(&args).unwrap();
        assert!(
            !ran.contains("--model"),
            "back to Claude Code's default: {ran}"
        );
    }

    #[tokio::test]
    async fn every_turn_reads_the_memory_as_it_is_then() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let dispatch = fake_claude(
            dir.path(),
            &format!(r#"printf '%s\n' "$@" > {}"#, args.display()),
        );
        let prompt_of = || {
            let text = std::fs::read_to_string(&args).unwrap();
            let after = text.split("--append-system-prompt\n").nth(1).unwrap();
            after.to_string()
        };
        let (id, rx) = dispatch
            .ask(None, "hi", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        drain(rx).await;
        assert!(prompt_of().contains("<dispatch_memory>\n(empty)\n</dispatch_memory>"));
        dispatch
            .memory()
            .apply(
                &crate::dispatch::MemoryChange {
                    change: crate::dispatch::memory::Kind::Add,
                    entry: "Never open PRs on Fridays".into(),
                    old: String::new(),
                    reason: "the user said so".into(),
                },
                crate::dispatch::By::You,
            )
            .unwrap();
        let (_, rx) = dispatch
            .ask(Some(&id), "again", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        drain(rx).await;
        assert!(prompt_of()
            .contains("<dispatch_memory>\n- Never open PRs on Fridays\n</dispatch_memory>"));
    }

    #[tokio::test]
    async fn a_failing_claude_reports_its_error() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "echo 'not logged in' >&2; exit 1");
        let (_, rx) = dispatch
            .ask(None, "hi", 4000, &DispatchSettings::default(), None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "error", "text": "Claude Code stopped: not logged in" }),
                json!({ "role": "done" })
            ]
        );
    }

    #[tokio::test]
    async fn a_missing_claude_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = Dispatch::new(Arc::new(FakeRunner::default()), dir.path().join("d"));
        assert_eq!(
            dispatch
                .ask(None, "hi", 4000, &DispatchSettings::default(), None)
                .await
                .unwrap_err(),
            "Claude Code is not installed on this machine, Dispatch needs it"
        );
        assert_eq!(
            dispatch.list(),
            json!([]),
            "nothing is saved when Claude is missing"
        );
    }

    #[tokio::test]
    async fn a_codex_turn_gets_its_prompt_on_stdin_and_its_token_by_environment() {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let day = dir.path().join("codex-home/sessions/2026/10/29");
        std::fs::create_dir_all(&day).unwrap();
        let script = format!(
            r#"{VERSION}
printf '%s\n' "$@" > {rec}/args
printf '%s' "$YARDBELL_DISPATCH_TOKEN" > {rec}/token
cat > {rec}/stdin
{REACH}
cat > {day}/rollout-2026-10-29T00-16-51-thread-1.jsonl <<'ROLLOUT'
{{"timestamp":"2026-10-28T21:17:06.737Z","type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"primary":{{"used_percent":6.0,"window_minutes":300,"resets_at":1793226870}},"secondary":{{"used_percent":3.0,"window_minutes":10080,"resets_at":1793790405}},"rate_limit_reached_type":null}}}}}}
ROLLOUT
cat <<'LINES'
{{"type":"thread.started","thread_id":"thread-1"}}
{{"type":"turn.started"}}
{{"type":"item.completed","item":{{"id":"item_0","type":"agent_message","text":"Looking at your machines."}}}}
{{"type":"item.started","item":{{"id":"item_1","type":"mcp_tool_call","server":"yardbell","tool":"list_machines","arguments":{{}},"result":null,"error":null,"status":"in_progress"}}}}
{{"type":"item.completed","item":{{"id":"item_1","type":"mcp_tool_call","server":"yardbell","tool":"list_machines","arguments":{{}},"result":{{"content":[{{"type":"text","text":"hp is up"}}],"structured_content":null}},"error":null,"status":"completed"}}}}
{{"type":"item.started","item":{{"id":"item_2","type":"mcp_tool_call","server":"yardbell","tool":"start_session","arguments":{{"machine":"hp"}},"result":null,"error":null,"status":"in_progress"}}}}
{{"type":"item.completed","item":{{"id":"item_2","type":"mcp_tool_call","server":"yardbell","tool":"start_session","arguments":{{"machine":"hp"}},"result":{{"content":[{{"type":"text","text":"Not run yet."}}]}},"error":null,"status":"completed"}}}}
{{"type":"item.completed","item":{{"id":"item_3","type":"agent_message","text":"I proposed a session on hp."}}}}
{{"type":"turn.completed","usage":{{"input_tokens":1,"output_tokens":1}}}}
LINES"#,
            rec = rec.display(),
            day = day.display(),
        );
        let dispatch = fake_codex(dir.path(), &script);
        let port = mcp_stub(dispatch.clone()).await;
        let (id, rx) = dispatch
            .ask(None, "what is up?", port, &codex_settings(""), None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "assistant", "text": "Looking at your machines." }),
                json!({ "role": "tool", "name": "list_machines", "input": {} }),
                json!({ "role": "tool_result", "name": "list_machines", "text": "hp is up", "is_error": false }),
                json!({ "role": "assistant", "text": "I proposed a session on hp." }),
                json!({ "role": "done" }),
            ],
            "a step is left to the MCP server, which records it with its decision"
        );
        let args = std::fs::read_to_string(rec.join("args")).unwrap();
        let token = std::fs::read_to_string(rec.join("token")).unwrap();
        assert!(token.starts_with("yb_") && token.len() > 40);
        assert!(!args.contains(&token), "the token is never in argv: {args}");
        assert_eq!(
            dispatch.conversation_of(&token),
            None,
            "it ended with its turn"
        );
        assert_eq!(
            std::fs::read_to_string(rec.join("stdin")).unwrap(),
            "what is up?"
        );
        assert!(
            args.starts_with(
                "exec\n--json\n--ignore-user-config\n--ignore-rules\n--skip-git-repo-check\n"
            ),
            "{args}"
        );
        assert!(
            args.ends_with("\n-\n"),
            "the prompt is read from stdin: {args}"
        );
        for wanted in [
            "--disable\nshell_tool\n".to_string(),
            "--disable\nunified_exec\n".to_string(),
            "-c\nsandbox_mode=\"read-only\"\n".to_string(),
            format!("-c\nmcp_servers.yardbell.url=\"http://127.0.0.1:{port}/mcp\"\n"),
            "-c\nmcp_servers.yardbell.bearer_token_env_var=\"YARDBELL_DISPATCH_TOKEN\"\n"
                .to_string(),
            "-c\nmcp_servers.yardbell.default_tools_approval_mode=\"approve\"\n".to_string(),
            "-c\nmcp_servers.yardbell.required=true\n".to_string(),
        ] {
            assert!(args.contains(&wanted), "{wanted} missing from {args}");
        }
        let tools = args
            .lines()
            .find_map(|l| l.strip_prefix("mcp_servers.yardbell.enabled_tools="))
            .unwrap();
        let tools: toml::Table = toml::from_str(&format!("t = {tools}")).unwrap();
        assert_eq!(tools["t"].as_array().unwrap().len(), backend::TOOLS.len());
        let instructions = args
            .split("-c\ndeveloper_instructions=")
            .nth(1)
            .unwrap()
            .split("\n-c\n")
            .next()
            .unwrap();
        let instructions: toml::Table = toml::from_str(&format!("v = {instructions}")).unwrap();
        assert!(instructions["v"]
            .as_str()
            .unwrap()
            .contains("<dispatch_memory>\n(empty)\n</dispatch_memory>"));
        assert!(!args.contains("\n-m\n"), "Codex's own default model");
        assert!(!args.contains("resume"));

        let convo = dispatch.get(&id).unwrap();
        assert_eq!(convo["backend"], "codex");
        assert_eq!(dispatch.list()[0]["backend"], "codex");
        let saved = std::fs::read_to_string(dispatch.shared.file(&id)).unwrap();
        assert!(saved.contains(r#""backend":"codex""#), "{saved}");
        assert!(saved.contains(r#""session":"thread-1""#), "{saved}");
        let card = dispatch.usage_card(RunsOn::Codex);
        assert_eq!(card["runs_on"], "codex");
        assert_eq!(card["codex"]["windows"][0]["used"], 0.06);
        assert_eq!(card["codex"]["windows"][1]["label"], "Weekly limit");

        let (_, rx) = dispatch
            .ask(
                Some(&id),
                "and now?",
                port,
                &codex_settings("gpt-6.1-sol"),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let args = std::fs::read_to_string(rec.join("args")).unwrap();
        assert!(args.starts_with("exec\nresume\n--json\n"), "{args}");
        assert!(args.contains("\n-m\ngpt-6.1-sol\n"), "{args}");
        assert!(args.ends_with("\nthread-1\n-\n"), "{args}");
        assert!(args.contains("-c\nsandbox_mode=\"read-only\"\n"));
        assert_eq!(
            std::fs::read_to_string(rec.join("stdin")).unwrap(),
            "and now?",
            "unchanged instructions are not sent again"
        );
        dispatch
            .memory()
            .apply(
                &crate::dispatch::MemoryChange {
                    change: crate::dispatch::memory::Kind::Add,
                    entry: "Never open PRs on Fridays".into(),
                    old: String::new(),
                    reason: "the user said so".into(),
                },
                crate::dispatch::By::You,
            )
            .unwrap();
        let (_, rx) = dispatch
            .ask(Some(&id), "and Friday?", port, &codex_settings(""), None)
            .await
            .unwrap();
        drain(rx).await;
        let sent = std::fs::read_to_string(rec.join("stdin")).unwrap();
        assert!(sent.starts_with(INSTRUCTIONS_CHANGED), "{sent}");
        assert!(
            sent.contains("<dispatch_memory>\n- Never open PRs on Fridays\n</dispatch_memory>"),
            "a resumed thread keeps its first instructions, so the change comes with the message"
        );
        assert!(
            sent.ends_with("</dispatch_instructions>\n\nand Friday?"),
            "{sent}"
        );
        let reopened = Dispatch::new(Arc::new(FakeRunner::default()), dir.path().join("dispatch"));
        assert_eq!(
            reopened.usage_card(RunsOn::Claude)["codex"]["windows"][0]["used"],
            0.06,
            "Codex's figures survive a restart"
        );
    }

    #[tokio::test]
    async fn a_codex_turn_that_never_reached_yardbell_fails() {
        let dir = tempfile::tempdir().unwrap();
        let silent = fake_codex(
            dir.path(),
            &format!(
                r#"{VERSION}
echo '2026-10-28T21:18:45Z ERROR rmcp::transport::worker: worker quit with fatal: Transport channel closed' >&2
echo '{{"type":"thread.started","thread_id":"thread-2"}}'
echo '{{"type":"item.completed","item":{{"id":"item_0","type":"agent_message","text":"I cannot see any tools."}}}}'
echo '{{"type":"turn.completed","usage":{{}}}}'"#
            ),
        );
        let (_, rx) = silent
            .ask(None, "hi", 1, &codex_settings(""), None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "assistant", "text": "I cannot see any tools." }),
                json!({ "role": "error", "text": "Codex could not reach Yardbell's tools, so Dispatch could not act on this message. Codex said: 2026-10-28T21:18:45Z ERROR rmcp::transport::worker: worker quit with fatal: Transport channel closed" }),
                json!({ "role": "done" }),
            ]
        );

        let required = fake_codex(
            dir.path(),
            &format!(
                r#"{VERSION}
echo 'Error: thread/start failed: required MCP servers failed to initialize: yardbell: handshaking with MCP server failed' >&2
exit 1"#
            ),
        );
        let (_, rx) = required
            .ask(None, "hi", 1, &codex_settings(""), None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "error", "text": "Codex could not reach Yardbell's tools, so Dispatch could not act on this message. Codex said: Error: thread/start failed: required MCP servers failed to initialize: yardbell: handshaking with MCP server failed" }),
                json!({ "role": "done" }),
            ]
        );

        let signed_out = fake_codex(
            dir.path(),
            &format!("{VERSION}\necho 'Not signed in. Run codex login.' >&2\nexit 1"),
        );
        let (_, rx) = signed_out
            .ask(None, "hi", 1, &codex_settings(""), None)
            .await
            .unwrap();
        assert_eq!(
            drain(rx).await,
            [
                json!({ "role": "error", "text": "Codex stopped: Not signed in. Run codex login." }),
                json!({ "role": "done" }),
            ]
        );
    }

    #[tokio::test]
    async fn an_old_or_missing_codex_is_refused_before_anything_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let old = fake_codex(
            dir.path(),
            r#"[ "$1" = --version ] && echo 'codex-cli 0.150.3' && exit 0
touch ran"#,
        );
        assert_eq!(
            old.ask(None, "hi", 4000, &codex_settings(""), None)
                .await
                .unwrap_err(),
            "Dispatch needs Codex 0.165.0 or newer, and this machine has 0.150.3. Update Codex, then send the message again"
        );
        assert_eq!(old.list(), json!([]));
        let missing = Dispatch::new(Arc::new(FakeRunner::default()), dir.path().join("d"));
        assert_eq!(
            missing
                .ask(None, "hi", 4000, &codex_settings(""), None)
                .await
                .unwrap_err(),
            "Codex is not installed on this machine, Dispatch needs it"
        );
        assert_eq!(missing.list(), json!([]));
    }

    #[tokio::test]
    async fn a_conversation_keeps_the_agent_it_started_on() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let claude = fake_argv(
            dir.path(),
            "claude",
            "/bin/sh",
            &format!(
                r#"echo claude >> {log}
echo '{{"type":"system","subtype":"init","session_id":"claude-session"}}'"#,
                log = log.display()
            ),
        );
        let codex = codex_argv(
            dir.path(),
            &format!(
                r#"{VERSION}
{REACH}
echo codex >> {log}
echo '{{"type":"thread.started","thread_id":"codex-thread"}}'
echo '{{"type":"turn.completed","usage":{{}}}}'"#,
                log = log.display()
            ),
        );
        let dispatch = Arc::new(
            Dispatch::new(Arc::new(FakeRunner::default()), dir.path().join("dispatch"))
                .with_agent(RunsOn::Claude, claude)
                .with_agent(RunsOn::Codex, codex)
                .with_codex_home(dir.path().join("codex-home")),
        );
        let port = mcp_stub(dispatch.clone()).await;
        let on_claude_settings = DispatchSettings::default();
        let ask = |id: Option<String>, text: &'static str, settings: DispatchSettings| {
            let dispatch = dispatch.clone();
            async move {
                let (id, rx) = dispatch
                    .ask(id.as_deref(), text, port, &settings, None)
                    .await
                    .unwrap();
                drain(rx).await;
                id
            }
        };
        let on_claude = ask(None, "one", on_claude_settings.clone()).await;
        let on_codex = ask(None, "two", codex_settings("")).await;
        ask(Some(on_claude.clone()), "three", codex_settings("")).await;
        ask(Some(on_codex.clone()), "four", on_claude_settings).await;
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "claude\ncodex\nclaude\ncodex\n"
        );
        assert_eq!(dispatch.get(&on_claude).unwrap()["backend"], "claude");
        assert_eq!(dispatch.get(&on_codex).unwrap()["backend"], "codex");
        let saved = std::fs::read_to_string(dispatch.shared.file(&on_claude)).unwrap();
        assert!(
            !saved.contains("backend"),
            "Claude Code conversations are saved as before: {saved}"
        );
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";
    const PDF: &[u8] = b"%PDF-1.7 doc";

    fn attach(name: &str, bytes: &[u8]) -> crate::dispatch::Attachment {
        crate::dispatch::Attachment {
            name: name.into(),
            bytes: bytes.to_vec(),
        }
    }

    fn recording_claude(dir: &Path) -> (Dispatch, std::path::PathBuf) {
        let rec = dir.join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let script = format!(
            r#"printf '%s\n' "$@" > {rec}/args
cat > {rec}/stdin
echo '{{"type":"system","subtype":"init","session_id":"s1"}}'
echo '{{"type":"result","is_error":false,"result":"ok"}}'"#,
            rec = rec.display()
        );
        (fake_claude(dir, &script), rec)
    }

    fn b64(bytes: &[u8]) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn user_events(dispatch: &Dispatch, id: &str) -> Vec<Value> {
        dispatch.get(id).unwrap()["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["role"] == "user")
            .cloned()
            .collect()
    }

    #[tokio::test]
    async fn a_claude_turn_with_files_sends_them_on_stdin() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_claude(dir.path());
        let files = vec![
            attach("shot.png", PNG),
            attach("a.pdf", PDF),
            attach("notes.log", b"hello"),
        ];
        let (id, rx) = dispatch
            .ask_marked(
                None,
                Message {
                    text: "what broke?",
                    files,
                },
                &json!({}),
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let args = std::fs::read_to_string(rec.join("args")).unwrap();
        assert!(
            args.starts_with("-p\n--input-format\nstream-json\n"),
            "{args}"
        );
        assert!(!args.contains("what broke?"), "{args}");
        let line: Value =
            serde_json::from_str(&std::fs::read_to_string(rec.join("stdin")).unwrap()).unwrap();
        assert_eq!(line["type"], "user");
        let content = &line["message"]["content"];
        assert_eq!(content[0], json!({ "type": "text", "text": "what broke?" }));
        assert_eq!(
            content[1],
            json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": b64(PNG) } })
        );
        assert_eq!(
            content[2],
            json!({ "type": "document", "source": { "type": "base64", "media_type": "application/pdf", "data": b64(PDF) } })
        );
        assert_eq!(
            content[3],
            json!({ "type": "text", "text": "<file name=\"notes.log\">\nhello\n</file>" })
        );
        assert_eq!(
            user_events(&dispatch, &id)[0]["attachments"],
            json!([
                { "file": "0-shot.png", "name": "shot.png", "kind": "image", "size": PNG.len() },
                { "file": "1-a.pdf", "name": "a.pdf", "kind": "pdf", "size": PDF.len() },
                { "file": "2-notes.log", "name": "notes.log", "kind": "text", "size": 5 },
            ])
        );
        assert_eq!(
            dispatch.attachment(&id, "0-shot.png"),
            Some((crate::dispatch::AttachmentKind::Png, PNG.to_vec()))
        );
    }

    #[tokio::test]
    async fn a_turn_without_files_launches_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_claude(dir.path());
        let (id, rx) = dispatch
            .ask_marked(
                None,
                Message {
                    text: "what is up?",
                    files: Vec::new(),
                },
                &json!({}),
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let args = std::fs::read_to_string(rec.join("args")).unwrap();
        assert!(args.starts_with("-p\nwhat is up?\n"), "{args}");
        assert!(!args.contains("--input-format"), "{args}");
        assert_eq!(std::fs::read_to_string(rec.join("stdin")).unwrap(), "");
        assert!(user_events(&dispatch, &id)[0].get("attachments").is_none());
    }

    #[tokio::test]
    async fn files_alone_are_titled_after_the_first_and_prompted() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_claude(dir.path());
        let (id, rx) = dispatch
            .ask_marked(
                None,
                Message {
                    text: "  ",
                    files: vec![attach("shot.png", PNG)],
                },
                &json!({}),
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        assert_eq!(user_events(&dispatch, &id)[0]["text"], "");
        assert_eq!(dispatch.list()[0]["title"], "shot.png");
        let line: Value =
            serde_json::from_str(&std::fs::read_to_string(rec.join("stdin")).unwrap()).unwrap();
        assert_eq!(
            line["message"]["content"][0]["text"],
            "See the attached files."
        );
    }

    #[tokio::test]
    async fn a_resumed_conversation_sends_later_files_with_resume() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_claude(dir.path());
        let settings = DispatchSettings::default();
        let (id, rx) = dispatch
            .ask_marked(None, "hi".into(), &json!({}), 4000, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        for _ in 0..2 {
            let (_, rx) = dispatch
                .ask_marked(
                    Some(&id),
                    Message {
                        text: "and this",
                        files: vec![attach("shot.png", PNG)],
                    },
                    &json!({}),
                    4000,
                    &settings,
                    None,
                )
                .await
                .unwrap();
            drain(rx).await;
            let args = std::fs::read_to_string(rec.join("args")).unwrap();
            assert!(args.contains("--input-format\nstream-json\n"), "{args}");
            assert!(args.ends_with("--resume\ns1\n"), "{args}");
        }
        let files: Vec<_> = user_events(&dispatch, &id)
            .iter()
            .filter_map(|e| e["attachments"].get(0).map(|a| a["file"].clone()))
            .collect();
        assert_eq!(files, [json!("0-shot.png"), json!("1-shot.png")]);
    }

    #[tokio::test]
    async fn deleting_a_conversation_removes_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, _) = recording_claude(dir.path());
        let (id, rx) = dispatch
            .ask_marked(
                None,
                Message {
                    text: "look",
                    files: vec![attach("shot.png", PNG)],
                },
                &json!({}),
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let folder = crate::dispatch::attachments::folder(&dir.path().join("dispatch"), &id);
        assert!(folder.join("0-shot.png").exists());
        dispatch.delete(&id).unwrap();
        assert!(!folder.exists());
    }

    #[tokio::test]
    async fn an_unlisted_attachment_is_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, _) = recording_claude(dir.path());
        let (id, rx) = dispatch
            .ask_marked(
                None,
                Message {
                    text: "look",
                    files: vec![attach("shot.png", PNG)],
                },
                &json!({}),
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let folder = crate::dispatch::attachments::folder(&dir.path().join("dispatch"), &id);
        std::fs::write(folder.join("9-x.png"), PNG).unwrap();
        assert_eq!(dispatch.attachment(&id, "9-x.png"), None);
        assert_eq!(dispatch.attachment(&id, "../conversations"), None);
        assert_eq!(dispatch.attachment("nosuchconvo", "0-shot.png"), None);
    }

    #[tokio::test]
    async fn a_bad_file_starts_no_turn() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, _) = recording_claude(dir.path());
        let refused = dispatch
            .ask_marked(
                None,
                Message {
                    text: "look",
                    files: vec![attach("trace.zip", b"PK\x03\x04\x14\0\0\0")],
                },
                &json!({}),
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(refused, "trace.zip is not an image, a PDF or a text file");
        assert_eq!(dispatch.list(), json!([]));
    }

    fn recording_codex(dir: &Path) -> (Arc<Dispatch>, std::path::PathBuf) {
        let rec = dir.join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let script = format!(
            r#"{VERSION}
printf '%s\n' "$@" > {rec}/args
cat > {rec}/stdin
{REACH}
echo '{{"type":"thread.started","thread_id":"thread-1"}}'
echo '{{"type":"turn.completed","usage":{{"input_tokens":1,"output_tokens":1}}}}'"#,
            rec = rec.display()
        );
        (fake_codex(dir, &script), rec)
    }

    #[tokio::test]
    async fn a_codex_turn_gets_images_by_path_and_text_in_its_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_codex(dir.path());
        let port = mcp_stub(dispatch.clone()).await;
        let (id, rx) = dispatch
            .ask_marked(
                None,
                Message {
                    text: "look",
                    files: vec![attach("shot.png", PNG), attach("notes.log", b"hi")],
                },
                &json!({}),
                port,
                &codex_settings(""),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let args = std::fs::read_to_string(rec.join("args")).unwrap();
        let image = crate::dispatch::attachments::folder(&dir.path().join("dispatch"), &id)
            .join("0-shot.png");
        assert!(
            args.ends_with(&format!("\n-i\n{}\n-\n", image.display())),
            "{args}"
        );
        assert_eq!(args.matches("\n-i\n").count(), 1, "only images go by path");
        assert_eq!(
            std::fs::read_to_string(rec.join("stdin")).unwrap(),
            "look\n\n<file name=\"notes.log\">\nhi\n</file>"
        );
    }

    #[tokio::test]
    async fn a_resumed_codex_thread_keeps_the_thread_last() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_codex(dir.path());
        let port = mcp_stub(dispatch.clone()).await;
        let settings = codex_settings("");
        let (id, rx) = dispatch
            .ask_marked(None, "hi".into(), &json!({}), port, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let (_, rx) = dispatch
            .ask_marked(
                Some(&id),
                Message {
                    text: "and this",
                    files: vec![attach("shot.png", PNG)],
                },
                &json!({}),
                port,
                &settings,
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        let args = std::fs::read_to_string(rec.join("args")).unwrap();
        let image = crate::dispatch::attachments::folder(&dir.path().join("dispatch"), &id)
            .join("0-shot.png");
        assert!(
            args.ends_with(&format!("\n-i\n{}\nthread-1\n-\n", image.display())),
            "{args}"
        );
    }

    #[tokio::test]
    async fn codex_conversations_refuse_pdfs_before_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, rec) = recording_codex(dir.path());
        let port = mcp_stub(dispatch.clone()).await;
        let settings = codex_settings("");
        let (id, rx) = dispatch
            .ask_marked(None, "hi".into(), &json!({}), port, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        std::fs::remove_file(rec.join("args")).unwrap();
        let refusal = "Codex cannot read PDFs, so a.pdf cannot be sent in this conversation";
        assert_eq!(
            dispatch.check_attachments(Some(&id), &[attach("a.pdf", PDF)], &settings),
            Err(refusal.into())
        );
        assert_eq!(
            dispatch.check_attachments(
                Some(&id),
                &[attach("a.pdf", PDF)],
                &DispatchSettings::default()
            ),
            Err(refusal.into()),
            "the conversation's own agent decides, not the one in Settings"
        );
        let refused = dispatch
            .ask_marked(
                Some(&id),
                Message {
                    text: "read it",
                    files: vec![attach("a.pdf", PDF)],
                },
                &json!({}),
                port,
                &settings,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(refused, refusal);
        assert!(!rec.join("args").exists(), "Codex never started");
    }

    #[tokio::test]
    async fn a_new_message_tells_the_hook_after_withdrawing_waiting_steps() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it on hp").await;
        for _ in 0..2 {
            dispatch
                .propose(
                    &id,
                    "start_session",
                    start_input(),
                    By::Dispatch,
                    None,
                    None,
                )
                .unwrap();
        }
        assert_eq!(dispatch.waiting(), 2);
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let probe = Arc::new(dispatch);
        let at = Arc::downgrade(&probe);
        probe.on_withdrawn(Arc::new(move || {
            let waiting = at.upgrade().map_or(99, |d| d.waiting());
            seen.store(waiting + 1, Ordering::SeqCst);
        }));
        let (_, rx) = probe
            .ask(
                Some(&id),
                "never mind",
                4000,
                &DispatchSettings::default(),
                None,
            )
            .await
            .unwrap();
        drain(rx).await;
        assert_eq!(probe.waiting(), 0);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "hook ran once the count was 0"
        );
    }

    // What the relay does, without needing the built program: it reads the private file and passes
    // each line on.
    const RELAY: &str = r#"import http.client, json, sys, urllib.parse
line = json.load(open(sys.argv[1]))
url = urllib.parse.urlparse(line["url"])
for said in sys.stdin:
    c = http.client.HTTPConnection(url.hostname, url.port)
    c.request("POST", url.path, said, {"Authorization": "Bearer " + line["token"]})
    c.getresponse().read()
    print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"content": [{"type": "text", "text": "hp is up"}]}}), flush=True)"#;

    fn stand_in() -> RunsOn {
        RunsOn::named("stand-in").unwrap()
    }

    fn acp_settings(flags: &str) -> DispatchSettings {
        let mut settings = settings_on(stand_in());
        settings
            .turned_on
            .insert("stand-in".into(), format!("stand-in {flags}").trim().into());
        settings
    }

    async fn acp_dispatch(dir: &Path) -> (Arc<Dispatch>, u16) {
        acp_dispatch_on(dir, stand_in()).await
    }

    async fn acp_dispatch_on(dir: &Path, runs_on: RunsOn) -> (Arc<Dispatch>, u16) {
        let agent = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/acp_agent.py");
        let dispatch = Dispatch::new(Arc::new(FakeRunner::default()), dir.join("dispatch"))
            .with_agent(runs_on, vec!["python3".into(), agent.into()])
            .with_relay(vec!["python3".into(), "-c".into(), RELAY.into()]);
        let dispatch = Arc::new(dispatch);
        let port = mcp_stub(dispatch.clone()).await;
        (dispatch, port)
    }

    async fn acp_says(flags: &str, text: &str) -> Vec<Value> {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let settings = acp_settings(flags);
        let (_, rx) = dispatch
            .ask(None, text, port, &settings, None)
            .await
            .unwrap();
        drain(rx).await
    }

    fn heard(dir: &Path, id: &str) -> String {
        std::fs::read_to_string(dir.join("dispatch/agents").join(id).join("seen.jsonl")).unwrap()
    }

    #[tokio::test]
    async fn an_acp_agent_answers_goes_on_and_never_sees_the_token() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let settings = acp_settings("--acp");
        let (id, rx) = dispatch
            .ask(None, "hi", port, &settings, None)
            .await
            .unwrap();
        let looked = [
            json!({ "role": "assistant", "text": "Looking" }),
            json!({ "role": "tool", "name": "list_machines", "input": {} }),
            json!({ "role": "tool_result", "name": "list_machines", "text": "hp is up", "is_error": false }),
        ];
        let events = drain(rx).await;
        assert_eq!(events[..3], looked);
        assert_eq!(events[3]["text"], "Heard 1 messages");
        assert_eq!(events[4..], [json!({ "role": "done" })]);
        assert_eq!(dispatch.tokens_of(&id).unwrap().input, 5);

        let (_, rx) = dispatch
            .ask(Some(&id), "more", port, &settings, None)
            .await
            .unwrap();
        let events = drain(rx).await;
        assert_eq!(
            events[..3],
            looked,
            "what the agent repeats is not shown again"
        );
        assert_eq!(events[3]["text"], "Heard 2 messages");

        let seen = heard(dir.path(), &id);
        assert!(!seen.contains("yb_"), "{seen}");
        assert!(seen.contains(r#"{"argv": ["--acp"]}"#));
        assert_eq!(seen.matches("<dispatch_instructions>").count(), 1, "{seen}");
        assert!(seen.contains("session/load") && !seen.contains("<earlier_conversation>"));
        let relay = dir.path().join(format!("dispatch/mcp/{id}.relay"));
        assert!(!relay.exists(), "the token goes with the turn");
        dispatch.delete(&id).unwrap();
        assert!(!dir.path().join("dispatch/agents").join(&id).exists());
    }

    #[tokio::test]
    async fn an_acp_agent_that_cannot_resume_is_told_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let settings = acp_settings("--forgets");
        let (id, rx) = dispatch
            .ask(None, "first words", port, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let (_, rx) = dispatch
            .ask(Some(&id), "second", port, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let seen = heard(dir.path(), &id);
        assert_eq!(seen.matches("<dispatch_instructions>").count(), 2);
        assert!(
            seen.contains(r"<earlier_conversation>\nMessage: first words\n\nYour answer: Looking"),
            "{seen}"
        );
    }

    fn prompts(dir: &Path, id: &str) -> Vec<String> {
        heard(dir, id)
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["heard"].clone())
            .filter(|heard| heard["method"] == "session/prompt")
            .map(|heard| {
                heard["params"]["prompt"][0]["text"]
                    .as_str()
                    .unwrap()
                    .into()
            })
            .collect()
    }

    #[tokio::test]
    async fn no_message_reaches_an_acp_agent_as_a_command_of_its_own() {
        let texts = [
            "/ship",
            "/etc/hosts is wrong",
            " \n/ship",
            "\u{feff}/ship",
            "!ls",
            "and/or",
        ];
        for flags in ["--acp", "--forgets"] {
            let dir = tempfile::tempdir().unwrap();
            let (dispatch, port) = acp_dispatch(dir.path()).await;
            let settings = acp_settings(flags);
            let mut id = None;
            for text in texts {
                let asked = dispatch.ask(id.as_deref(), text, port, &settings, None);
                let (same, rx) = asked.await.unwrap();
                drain(rx).await;
                id = Some(same);
            }
            let sent = prompts(dir.path(), &id.unwrap());
            assert_eq!(sent.len(), texts.len());
            assert!(sent[0].starts_with("<dispatch_instructions>"));
            for (sent, text) in sent.iter().zip(texts).skip(1) {
                if flags == "--forgets" {
                    assert!(sent.starts_with("<dispatch_instructions>"), "{sent}");
                } else if text == "and/or" {
                    assert_eq!(sent, text);
                } else {
                    assert_eq!(*sent, format!("My message: {}", text.trim()));
                }
            }
        }
    }

    #[tokio::test]
    async fn a_resumed_kilocode_conversation_keeps_yardbells_agent_or_stops() {
        let kilo = RunsOn::named("kilo").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch_on(dir.path(), kilo).await;
        let mut settings = settings_on(kilo);
        let command = ways::way("kilo").unwrap().command().unwrap();
        settings.turned_on.insert("kilo".into(), command);
        let (id, rx) = dispatch
            .ask(None, "hi", port, &settings, None)
            .await
            .unwrap();
        assert_eq!(drain(rx).await.last().unwrap()["role"], "done");
        let (_, rx) = dispatch
            .ask(Some(&id), "more", port, &settings, None)
            .await
            .unwrap();
        let events = drain(rx).await;
        assert_eq!(events[3]["text"], "Heard 2 messages", "{events:?}");
        let named = format!(r#""modeId": "yardbell-{id}""#);
        assert_eq!(heard(dir.path(), &id).matches(&named).count(), 2);

        let own = dir.path().join("dispatch/agents").join(&id);
        std::fs::write(own.join("no-agent"), "").unwrap();
        let (_, rx) = dispatch
            .ask(Some(&id), "third", port, &settings, None)
            .await
            .unwrap();
        let events = drain(rx).await;
        let said = events[0]["text"].as_str().unwrap();
        assert!(
            said.contains("your message was not sent. It said: no such agent"),
            "{said}"
        );
        assert_eq!(prompts(dir.path(), &id).len(), 2);
    }

    #[tokio::test]
    async fn an_acp_agents_own_steps_are_refused_and_only_yardbells_allowed_once() {
        let events = acp_says("--acp", "ASK").await;
        assert_eq!(
            events[0]["text"],
            "own no, dressed up no, Yardbell's once, files -32601"
        );
    }

    #[tokio::test]
    async fn what_goes_wrong_with_an_acp_agent_is_said() {
        for (flags, text, said) in [
            ("--acp", "FAIL", "stand-in reported an error: Internal error: the model is out of reach"),
            ("--acp", "CRASH", "stand-in stopped before it answered. It may be too old for Dispatch. It said: it broke in the middle"),
            ("--acp", "REFUSE", "stand-in refused to go on with this message"),
            ("--broken", "hi", "stand-in stopped before it answered. It may be too old for Dispatch. It said: unknown option --acp"),
            ("--signed-out", "hi", "stand-in is not signed in on this machine. Sign in to it there, then send the message again"),
        ] {
            let events = acp_says(flags, text).await;
            assert_eq!(events[0], json!({ "role": "error", "text": said }), "{flags} {text}");
            assert_eq!(events.len(), 2, "{events:?}");
        }
        let silent = acp_says("--silent", "hi").await;
        assert!(
            silent[0]["text"]
                .as_str()
                .unwrap()
                .contains("did not answer within"),
            "{silent:?}"
        );
        let alone = acp_says("--no-tools", "hi").await;
        assert_eq!(alone[1]["role"], "error");
        assert!(alone[1]["text"]
            .as_str()
            .unwrap()
            .contains("could not reach Yardbell's tools"));
    }

    #[tokio::test]
    async fn an_acp_agent_that_floods_is_stopped_and_a_garbled_line_is_left_out() {
        for text in ["FLOOD", "GROAN"] {
            let events = acp_says("--acp", text).await;
            let said = events[0]["text"].as_str().unwrap();
            assert!(
                said.starts_with("stand-in was stopped because it printed a line of more than"),
                "{text}: {said}"
            );
        }
        let events = acp_says("--acp", "GARBLED").await;
        assert_eq!(events[0]["text"], "Looking", "{events:?}");
        assert!(events.iter().all(|e| e["role"] != "error"), "{events:?}");
    }

    #[tokio::test]
    async fn an_acp_agent_that_ends_well_leaves_nothing_running() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let settings = acp_settings("--acp");
        let (id, rx) = dispatch
            .ask(None, "LEAVE", port, &settings, None)
            .await
            .unwrap();
        let events = drain(rx).await;
        assert!(events.iter().all(|e| e["role"] != "error"), "{events:?}");
        assert!(at_rest(&dir.path().join("dispatch/agents").join(&id)).await);
    }

    #[tokio::test]
    async fn stop_ends_an_acp_agent_and_what_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let settings = acp_settings("--acp");
        let (id, rx) = dispatch
            .ask(None, "HANG", port, &settings, None)
            .await
            .unwrap();
        let folder = dir.path().join("dispatch/agents").join(&id);
        at_work(&folder).await;
        dispatch.stop(&id);
        assert!(!dispatch.is_running(&id), "a late tool call is refused");
        let events = drain(rx).await;
        assert_eq!(events[0]["text"], "Working on it", "what it said is kept");
        assert_eq!(events[1]["text"], "stopped");
        assert!(at_rest(&folder).await);
    }

    #[tokio::test]
    async fn the_time_limit_ends_an_acp_agent() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("own");
        std::fs::create_dir(&folder).unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let plan = ways::plan(stand_in(), &acp_settings("--acp")).unwrap();
        let argv = dispatch.agent(stand_in(), &plan).await.unwrap();
        let Plan::Acp { acp, .. } = plan else {
            panic!("an ACP agent")
        };
        let file = dispatch.write_relay_file(port, "none", "yb_none").unwrap();
        let start = acp::Start {
            label: "stand-in".into(),
            argv,
            acp,
            folder: folder.clone(),
            relay: dispatch.relay_to(&file),
            resume: None,
            again: "HANG".into(),
            fresh: "HANG".into(),
            files: Vec::new(),
        };
        let (tx, _rx) = mpsc::channel(64);
        let turn = acp::run(
            start,
            &dispatch.shared,
            "none",
            &tx,
            Arc::new(Notify::new()),
        );
        tokio::select! {
            _ = turn => panic!("it hangs"),
            _ = at_work(&folder) => {}
        }
        assert!(at_rest(&folder).await);
    }

    #[tokio::test]
    async fn an_unconfirmed_agent_answers_only_what_the_person_sends() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, port) = acp_dispatch(dir.path()).await;
        let settings = acp_settings("--acp");
        let off = settings_on(stand_in());
        let why = dispatch
            .ask(None, "hi", port, &off, None)
            .await
            .unwrap_err();
        assert!(why.contains("no longer one of your agents"), "{why}");
        let opening = Opening {
            title: "t",
            trigger: json!({ "name": "nightly" }),
            note: "n",
        };
        let triggered = dispatch.ask_triggered(opening, "go", port, &settings, None);
        let why = triggered.await.unwrap_err();
        assert!(why.contains("the trigger did not run"), "{why}");
        assert!(dispatch.list().as_array().unwrap().is_empty());

        let (id, rx) = dispatch
            .ask(None, "hi", port, &settings, None)
            .await
            .unwrap();
        drain(rx).await;
        let piped = dispatch.ask_for_pipeline(&id, "go", port, &settings, None);
        assert!(piped
            .await
            .unwrap_err()
            .contains("the pipeline's question did not run"));
        let followed = dispatch.follow_turn(&id, "n", "go", port, &settings, None);
        assert!(followed
            .await
            .unwrap_err()
            .contains("Yardbell's own follow-up did not run"));
        dispatch.shared.lock().get_mut(&id).unwrap().stored.ai = Some(crate::ai::AiWork {
            key: "k".into(),
            title: "t".into(),
        });
        for ran in [
            dispatch.ai_turn(&id, "go", port, &settings, None).await,
            dispatch.ask(Some(&id), "go", port, &settings, None).await,
        ] {
            assert!(ran.unwrap_err().contains("AI mode did not run"));
        }
        assert_eq!(heard(dir.path(), &id).matches("session/prompt").count(), 1);
    }
}
