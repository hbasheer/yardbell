use super::attachments::{text_block, File, Kind};
use super::backend::{self, short, TOOLS};
use super::output::{self, Complaint, Output, TooLong};
use super::store::{write_private, Shared};
use super::turn::{records_itself, Group};
use super::ways::{self, own_tool, Acp};
use crate::shell::Duration;
use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdout;
use tokio::sync::{mpsc, Notify};

const START_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 8 } else { 60 });
// Some agents send the last pieces of an answer just after they say it is complete.
const LATE_PIECES: Duration = Duration::from_millis(300);
const LEAVE_LIMIT: Duration = Duration::from_secs(2);
const SIGN_IN_NEEDED: i64 = -32000;
const UNKNOWN_METHOD: i64 = -32601;
// A step of one of these kinds is not one of Yardbell's tools, whatever it is called.
const NEVER: [&str; 4] = ["execute", "edit", "delete", "move"];

pub(super) struct Start {
    pub(super) label: String,
    pub(super) argv: Vec<String>,
    pub(super) acp: Acp,
    pub(super) folder: PathBuf,
    pub(super) relay: Vec<String>,
    pub(super) resume: Option<String>,
    // The message for a session the agent still knows, and for a new one, which needs the
    // instructions and what was said before.
    pub(super) again: String,
    pub(super) fresh: String,
    pub(super) files: Vec<File>,
}

enum Fault {
    Closed,
    Flood,
    Slow,
    Said { code: i64, text: String },
}

struct Call {
    title: String,
    kind: String,
    ended: bool,
}

struct Talk<'a> {
    label: &'a str,
    to: Option<mpsc::UnboundedSender<String>>,
    from: Output<ChildStdout>,
    asked: i64,
    // While an old session is loaded the agent repeats all that was said in it.
    replaying: bool,
    said: String,
    calls: HashMap<String, Call>,
    shared: &'a Shared,
    id: &'a str,
    tx: &'a mpsc::Sender<Value>,
}

pub(super) async fn run(
    start: Start,
    shared: &Shared,
    id: &str,
    tx: &mpsc::Sender<Value>,
    cancel: Arc<Notify>,
) -> Result<(), String> {
    let label = start.label.as_str();
    for (name, text) in start.acp.files {
        write_private(&start.folder.join(name), text.as_bytes())
            .map_err(|e| format!("cannot write a settings file for {label}: {e}"))?;
    }
    let mut command = tokio::process::Command::new(&start.argv[0]);
    command
        .args(&start.argv[1..])
        .envs(start.acp.env_for(id))
        .env("PWD", &start.folder)
        .current_dir(&start.folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, mut group) =
        Group::start(&mut command).map_err(|e| format!("cannot start {label}: {e}"))?;
    if let Some(c) = shared.lock().get_mut(id) {
        c.started = group.started();
    }
    let (to, mut lines) = mpsc::unbounded_channel::<String>();
    let mut stdin = child.stdin.take().expect("piped stdin");
    tokio::spawn(async move {
        while let Some(line) = lines.recv().await {
            if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                return;
            }
        }
    });
    let stderr = child.stderr.take().expect("piped stderr");
    let mut complaint = Complaint::of(stderr);
    let mut talk = Talk {
        label,
        to: Some(to),
        from: Output::new(child.stdout.take().expect("piped stdout")),
        asked: 0,
        replaying: false,
        said: String::new(),
        calls: HashMap::new(),
        shared,
        id,
        tx,
    };
    let outcome = tokio::select! {
        outcome = talk.converse(&start) => outcome,
        _ = cancel.notified() => Err("stopped".into()),
        _ = complaint.flooded() => Err(output::too_long(label)),
    };
    talk.say().await;
    if outcome.is_ok() {
        talk.leave().await;
    }
    group.end();
    let _ = child.wait().await;
    let complaint = complaint.all().await;
    outcome.map_err(|e| with_complaint(e, &complaint))?;
    if !shared.lock().get(id).is_some_and(|c| c.reached) {
        return Err(backend::unreachable(label, &complaint));
    }
    Ok(())
}

const STOPPED_EARLY: &str = "stopped before it answered";

fn with_complaint(error: String, stderr: &str) -> String {
    let said: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if said.is_empty() || !error.contains(STOPPED_EARLY) {
        return error;
    }
    let last: String = said[said.len().saturating_sub(5)..]
        .join(" ")
        .chars()
        .take(600)
        .collect();
    format!("{error}. It said: {last}")
}

impl Talk<'_> {
    async fn converse(&mut self, start: &Start) -> Result<(), String> {
        let hello = json!({
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
            },
            "clientInfo": {
                "name": "yardbell",
                "title": "Yardbell",
                "version": env!("CARGO_PKG_VERSION"),
            },
        });
        let able = self.start("initialize", hello).await?;
        if able["protocolVersion"] != 1 {
            return Err(format!(
                "{} speaks version {} of the Agent Client Protocol, and Dispatch knows version 1",
                self.label, able["protocolVersion"]
            ));
        }
        let offered = able["authMethods"].as_array().into_iter().flatten();
        let quiet = offered
            .filter_map(|m| m["id"].as_str())
            .find(|m| start.acp.auth.contains(m))
            .map(str::to_string);
        if let Some(method) = quiet {
            self.start("authenticate", json!({ "methodId": method }))
                .await?;
        }
        let able = &able["agentCapabilities"];
        let images = able["promptCapabilities"]["image"] == true;
        let content = |text: &str| {
            let text = ways::as_message(text.to_string());
            blocks(self.label, &text, &start.files, images)
        };
        let (again, fresh) = (content(&start.again)?, content(&start.fresh)?);
        let (session, resumed) = self.session(start, able).await?;
        self.keep_to_own_agent(start, &session).await?;
        let prompt = json!({ "sessionId": session, "prompt": if resumed { again } else { fresh } });
        let ended = match self.call("session/prompt", prompt).await {
            Ok(ended) => ended,
            Err(fault) => return Err(self.words(fault)),
        };
        loop {
            match tokio::time::timeout(LATE_PIECES, self.read()).await {
                Ok(Ok(message)) => self.heard(&message).await,
                Ok(Err(fault @ Fault::Flood)) => return Err(self.words(fault)),
                Ok(Err(_)) | Err(_) => break,
            }
        }
        self.count(&ended["usage"]);
        let label = self.label;
        match ended["stopReason"].as_str() {
            Some("refusal") => Err(format!("{label} refused to go on with this message")),
            Some("max_tokens") => Err(format!(
                "{label} stopped because its answer reached the longest it may be"
            )),
            Some("max_turn_requests") => Err(format!(
                "{label} stopped because it reached its limit of steps for one message"
            )),
            Some("cancelled") => Err(format!("{label} stopped this message by itself")),
            _ => Ok(()),
        }
    }

    // The session to go on in, and whether the agent still knew it.
    async fn session(&mut self, start: &Start, able: &Value) -> Result<(String, bool), String> {
        let (relay, args) = start.relay.split_first().ok_or("no relay")?;
        let place = json!({
            "cwd": start.folder,
            "mcpServers": [{ "name": "yardbell", "command": relay, "args": args, "env": [] }],
        });
        let known = match &able["sessionCapabilities"]["resume"] {
            Value::Null | Value::Bool(false) => {
                (able["loadSession"] == true).then_some("session/load")
            }
            _ => Some("session/resume"),
        };
        if let (Some(old), Some(method)) = (&start.resume, known) {
            let mut params = place.clone();
            params["sessionId"] = json!(old);
            self.replaying = true;
            let found = self.within_limit(method, params).await;
            self.replaying = false;
            match found {
                Ok(_) => return Ok((old.clone(), true)),
                Err(fault @ (Fault::Closed | Fault::Flood | Fault::Slow)) => {
                    return Err(self.words(fault))
                }
                Err(fault) if signed_out(&fault) => return Err(self.words(fault)),
                Err(Fault::Said { .. }) => {}
            }
        }
        let made = self.start("session/new", place).await?;
        let session = made["sessionId"]
            .as_str()
            .ok_or_else(|| format!("{} did not open a session", self.label))?;
        if let Some(c) = self.shared.lock().get_mut(self.id) {
            c.stored.session = Some(session.to_string());
        }
        Ok((session.to_string(), false))
    }

    // A resumed session goes on with the agent it last ran on, and an administrator can name another
    // to start with. Without Yardbell's definition nothing would deny the agent its own tools.
    async fn keep_to_own_agent(&mut self, start: &Start, session: &str) -> Result<(), String> {
        let Some(own) = start.acp.own_agent(self.id) else {
            return Ok(());
        };
        let params = json!({ "sessionId": session, "modeId": own });
        match self.within_limit("session/set_mode", params).await {
            Ok(_) => Ok(()),
            Err(fault) if signed_out(&fault) => Err(self.words(fault)),
            Err(Fault::Said { text, .. }) => Err(format!(
                "{} did not take the settings that keep it to Yardbell's tools, so your message was not sent. It said: {text}",
                self.label
            )),
            Err(fault) => Err(self.words(fault)),
        }
    }

    async fn start(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let answer = self.within_limit(method, params).await;
        answer.map_err(|fault| self.words(fault))
    }

    async fn within_limit(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        tokio::time::timeout(START_LIMIT, self.call(method, params))
            .await
            .unwrap_or(Err(Fault::Slow))
    }

    fn words(&self, fault: Fault) -> String {
        let label = self.label;
        if signed_out(&fault) {
            return backend::not_signed_in(label, "Sign in to it there");
        }
        match fault {
            Fault::Closed => format!("{label} {STOPPED_EARLY}. It may be too old for Dispatch"),
            Fault::Flood => output::too_long(label),
            Fault::Slow => format!(
                "{label} did not answer within {} seconds. It may be too old for Dispatch, or its start command may not start an ACP agent",
                START_LIMIT.as_secs()
            ),
            Fault::Said { code: UNKNOWN_METHOD, text } => {
                format!("{label} does not know what Dispatch asked of it and may be too old: {text}")
            }
            Fault::Said { text, .. } => format!("{label} reported an error: {text}"),
        }
    }

    fn send(&self, message: Value) {
        if let Some(to) = &self.to {
            let _ = to.send(format!("{message}\n"));
        }
    }

    // Anything that is not a JSON message is something the agent should have put on stderr.
    async fn read(&mut self) -> Result<Value, Fault> {
        loop {
            let line = match self.from.next().await {
                Ok(Some(line)) => line,
                Ok(None) => return Err(Fault::Closed),
                Err(TooLong) => return Err(Fault::Flood),
            };
            match serde_json::from_str::<Value>(&line) {
                Ok(message) if message.is_object() => return Ok(message),
                _ => continue,
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        self.asked += 1;
        let n = self.asked;
        self.send(json!({ "jsonrpc": "2.0", "id": n, "method": method, "params": params }));
        loop {
            let message = self.read().await?;
            if message["method"].is_string() {
                self.heard(&message).await;
                continue;
            }
            if message["id"] != n {
                continue;
            }
            let error = &message["error"];
            if error.is_null() {
                return Ok(message["result"].clone());
            }
            return Err(Fault::Said {
                code: error["code"].as_i64().unwrap_or(0),
                text: said_in(error),
            });
        }
    }

    async fn heard(&mut self, message: &Value) {
        let params = &message["params"];
        let result = match message["method"].as_str() {
            Some("session/update") => return self.update(&params["update"]).await,
            Some("session/request_permission") => json!({ "result": self.permission(params) }),
            _ => {
                json!({ "error": { "code": UNKNOWN_METHOD, "message": "Yardbell does not offer this" } })
            }
        };
        if message.get("id").is_some_and(|id| !id.is_null()) {
            let mut answer = json!({ "jsonrpc": "2.0", "id": message["id"] });
            for (key, value) in result.as_object().into_iter().flatten() {
                answer[key] = value.clone();
            }
            self.send(answer);
        }
    }

    // Yardbell's own tools hold to the approval and the rules by themselves. Everything else an
    // agent asks for is outside them, so the answer is no.
    fn permission(&self, params: &Value) -> Value {
        let asked = &params["toolCall"];
        let known = asked["toolCallId"]
            .as_str()
            .and_then(|id| self.calls.get(id));
        let title = asked["title"]
            .as_str()
            .or(known.map(|c| c.title.as_str()))
            .unwrap_or_default();
        let kinds = [
            asked["kind"].as_str().unwrap_or_default(),
            known.map_or("", |c| c.kind.as_str()),
        ];
        let ours = yardbells(title).is_some() && !kinds.iter().any(|k| NEVER.contains(k));
        let wanted = if ours { "allow_once" } else { "reject_once" };
        let options = params["options"].as_array().into_iter().flatten();
        match options
            .filter(|o| o["kind"] == wanted)
            .find_map(|o| o["optionId"].as_str())
        {
            Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option } }),
            None => json!({ "outcome": { "outcome": "cancelled" } }),
        }
    }

    async fn update(&mut self, update: &Value) {
        if self.replaying {
            return;
        }
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                let text = update["content"]["text"].as_str().unwrap_or_default();
                self.said.push_str(text);
            }
            Some("tool_call" | "tool_call_update") => self.step(update).await,
            _ => {}
        }
    }

    async fn step(&mut self, update: &Value) {
        let Some(id) = update["toolCallId"].as_str() else {
            return;
        };
        let new = !self.calls.contains_key(id);
        let call = self.calls.entry(id.to_string()).or_insert(Call {
            title: String::new(),
            kind: String::new(),
            ended: false,
        });
        if let Some(kind) = update["kind"].as_str() {
            call.kind = kind.to_string();
        }
        if let Some(title) = update["title"].as_str() {
            call.title = title.to_string();
        }
        let name = shown(&call.title);
        let ended = matches!(update["status"].as_str(), Some("completed" | "failed"));
        let ends = ended && !call.ended;
        call.ended |= ended;
        if records_itself(&name) {
            return;
        }
        if new {
            let input = match &update["rawInput"] {
                Value::Null => json!({}),
                input => input.clone(),
            };
            self.tell(json!({ "role": "tool", "name": name, "input": input }))
                .await;
        }
        if ends {
            let text = result_text(update);
            self.tell(json!({
                "role": "tool_result",
                "name": name,
                "text": short(&text),
                "is_error": update["status"] == "failed",
            }))
            .await;
        }
    }

    async fn tell(&mut self, event: Value) {
        self.say().await;
        self.shared.push(self.id, event.clone());
        let _ = self.tx.send(event).await;
    }

    async fn say(&mut self) {
        super::turn::say(self.shared, self.id, self.tx, &mut self.said).await;
    }

    fn count(&self, used: &Value) {
        if !used.is_object() {
            return;
        }
        let of = |key: &str| used[key].as_u64().unwrap_or(0);
        if let Some(c) = self.shared.lock().get_mut(self.id) {
            c.stored.tokens.get_or_insert_with(Default::default).add(
                crate::pipeline::tokens::Tokens {
                    input: of("inputTokens"),
                    output: of("outputTokens"),
                    cache_write: of("cachedWriteTokens"),
                    cache_read: of("cachedReadTokens"),
                },
            );
        }
    }

    // Closing its input is how an agent is told to end, which lets it save its session first.
    async fn leave(&mut self) {
        self.to = None;
        let _ =
            tokio::time::timeout(LEAVE_LIMIT, async { while self.read().await.is_ok() {} }).await;
    }
}

fn signed_out(fault: &Fault) -> bool {
    let Fault::Said { code, text } = fault else {
        return false;
    };
    let text = text.to_lowercase();
    (*code == SIGN_IN_NEEDED && !text.contains("mcp"))
        || [
            "authentication required",
            "not logged in",
            "not signed in",
            "not authenticated",
        ]
        .iter()
        .any(|said| text.contains(said))
}

fn said_in(error: &Value) -> String {
    let text = error["message"].as_str().unwrap_or("no reason given");
    let detail = error["data"]
        .as_str()
        .or(error["data"]["details"].as_str())
        .or(error["data"]["message"].as_str())
        .filter(|d| *d != text);
    match detail {
        Some(detail) => short(&format!("{text}: {detail}")),
        None => short(text),
    }
}

fn result_text(update: &Value) -> String {
    let parts = update["content"].as_array().into_iter().flatten();
    let text: Vec<&str> = parts
        .filter_map(|p| p["content"]["text"].as_str())
        .collect();
    match (&update["rawOutput"], text.is_empty()) {
        (_, false) => text.join("\n"),
        (Value::String(text), true) => text.clone(),
        (Value::Null, true) => String::new(),
        (other, true) => other.to_string(),
    }
}

// The ways agents write the name of a tool from the server called yardbell. A bare name is left
// out, since an agent can have a tool of its own called the same.
fn yardbells(title: &str) -> Option<&'static str> {
    let title = title.trim();
    TOOLS.into_iter().find(|tool| {
        [
            format!("mcp__yardbell__{tool}"),
            format!("mcp_yardbell_{tool}"),
            format!("yardbell__{tool}"),
            format!("yardbell_{tool}"),
            format!("yardbell-{tool}"),
            format!("yardbell.{tool}"),
            format!("yardbell/{tool}"),
            format!("yardbell:{tool}"),
            format!("yardbell: {tool}"),
            format!("yardbell - {tool}"),
            format!("{tool} (yardbell MCP Server)"),
            format!("{tool} (yardbell)"),
        ]
        .iter()
        .any(|name| name.eq_ignore_ascii_case(title))
    })
}

fn shown(title: &str) -> String {
    let bare = TOOLS.into_iter().find(|tool| *tool == title.trim());
    match yardbells(title).or(bare) {
        Some(tool) => tool.to_string(),
        None => own_tool(title),
    }
}

fn blocks(label: &str, text: &str, files: &[File], images: bool) -> Result<Vec<Value>, String> {
    let mut content = vec![json!({ "type": "text", "text": text })];
    for f in files {
        content.push(match f.kind {
            Kind::Text => json!({ "type": "text", "text": text_block(&f.name, &f.bytes) }),
            _ if images && f.kind != Kind::Pdf => json!({
                "type": "image",
                "mimeType": f.kind.mime(),
                "data": base64::engine::general_purpose::STANDARD.encode(&f.bytes),
            }),
            _ => return Err(format!("{label} cannot read {}", f.name)),
        });
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_from_the_yardbell_server_counts_as_its_tool() {
        for title in [
            "mcp__yardbell__start_session",
            "yardbell_start_session",
            "start_session (yardbell MCP Server)",
            " Yardbell: start_session ",
        ] {
            assert_eq!(yardbells(title), Some("start_session"), "{title}");
        }
        for title in [
            "start_session",
            "mcp__yardbell__start_session && rm -rf ~",
            "mcp__other__start_session",
            "bash: yardbell_start_session",
            "",
        ] {
            assert_eq!(yardbells(title), None, "{title}");
        }
        assert_eq!(shown("start_session"), "start_session");
        assert_eq!(shown("ls -la"), "Its own tool: ls -la");
    }

    #[test]
    fn a_missing_sign_in_is_told_from_other_errors() {
        let said = |code, text: &str| {
            signed_out(&Fault::Said {
                code,
                text: text.into(),
            })
        };
        assert!(said(-32000, "Authentication required"));
        assert!(said(-32603, "You are not logged in"));
        assert!(!said(-32000, "MCP server yardbell failed"));
        assert!(!said(-32603, "Internal error"));
    }
}
