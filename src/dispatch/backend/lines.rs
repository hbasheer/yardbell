use super::super::attachments::{text_block, Kind};
use super::super::store::write_private;
use super::super::ways;
use super::claude::{self, Claude};
use super::{assistant, short, tool_text, Backend, Launch, TurnSpec};
use crate::pipeline::tokens::Tokens;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;

const TOOL_PREFIX: &str = "mcp__yardbell__";

// The agents that print one JSON object for each step and that Yardbell only knows from their
// documentation and source.
pub(in crate::dispatch) struct OpenClaude;
pub(in crate::dispatch) struct Amp;
pub(in crate::dispatch) struct Pi;
pub(in crate::dispatch) struct Jcode;
pub(in crate::dispatch) struct Dsh;

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}

fn relay(turn: &TurnSpec) -> Value {
    let (command, args) = turn
        .relay
        .split_first()
        .map_or(("", &[][..]), |(c, a)| (c, a));
    json!({ "yardbell": { "command": command, "args": args } })
}

fn own_file(turn: &TurnSpec, name: &str, value: &Value) -> Result<PathBuf, String> {
    let path = ways::folder(turn.dir, turn.conversation)?.join(name);
    write_private(&path, value.to_string().as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

pub(in crate::dispatch) fn only_text(label: &str, name: &str) -> String {
    format!(
        "Dispatch can give {label} only text files, so {name} cannot be sent in this conversation"
    )
}

fn message(label: &str, turn: &TurnSpec) -> Result<String, String> {
    let mut text = turn.prompt.to_string();
    for f in turn.files {
        if f.kind != Kind::Text {
            return Err(only_text(label, &f.name));
        }
        text.push_str("\n\n");
        text.push_str(&text_block(&f.name, &f.bytes));
    }
    Ok(ways::as_message(text))
}

// For an agent that takes no system prompt: the instructions open its session, and turn.rs sends
// a changed set with a later message.
fn opening(label: &str, turn: &TurnSpec) -> Result<String, String> {
    let text = message(label, turn)?;
    Ok(match turn.resume {
        Some(_) => text,
        None => ways::with_instructions(turn.system_prompt, &text),
    })
}

fn launch_in(turn: &TurnSpec, argv: Vec<String>, stdin: Option<String>) -> Result<Launch, String> {
    Ok(Launch {
        argv,
        env: Vec::new(),
        unset: &[],
        no_sign_in: false,
        stdin,
        cwd: Some(ways::folder(turn.dir, turn.conversation)?),
    })
}

// Its guide names the records but not every field in them.
fn first<'a>(line: &'a Value, keys: &[&str]) -> &'a Value {
    keys.iter()
        .map(|key| &line[*key])
        .find(|v| !v.is_null())
        .unwrap_or(&Value::Null)
}

fn yardbells(name: &str) -> Option<&str> {
    name.strip_prefix(TOOL_PREFIX)
}

fn call(id: &Value, name: &str, input: &Value, tools: &mut HashMap<String, String>) -> Value {
    let shown = yardbells(name).map_or_else(|| ways::own_tool(name), str::to_string);
    if let Some(id) = id.as_str() {
        tools.insert(id.to_string(), shown.clone());
    }
    json!({ "role": "tool", "name": shown, "input": input })
}

fn answer(id: &Value, text: &str, failed: bool, tools: &HashMap<String, String>) -> Option<Value> {
    let name = tools.get(id.as_str()?)?;
    Some(json!({
        "role": "tool_result",
        "name": name,
        "text": short(text),
        "is_error": failed,
    }))
}

fn error(text: &Value, label: &str) -> Vec<Value> {
    let text = text
        .as_str()
        .map_or_else(|| format!("{label} reported an error"), str::to_string);
    vec![json!({ "role": "error", "text": text })]
}

impl Backend for OpenClaude {
    fn label(&self) -> &'static str {
        "OpenClaude"
    }

    fn binary(&self) -> &'static str {
        "openclaude"
    }

    fn launch(&self, argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        let prompt = ways::as_message(turn.prompt.to_string());
        let turn = &TurnSpec {
            prompt: &prompt,
            ..*turn
        };
        let mut launch = claude::launch(argv, turn, "")?;
        launch.argv.extend(words(&["--tools", ""]));
        launch.cwd = Some(ways::folder(turn.dir, turn.conversation)?);
        Ok(launch)
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        Claude.session_of(line)
    }

    fn finished(&self, line: &Value) -> bool {
        Claude.finished(line)
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, line: &Value) -> Option<Tokens> {
        Claude.tokens_of(line)
    }

    fn keeps_instructions(&self) -> bool {
        false
    }

    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value> {
        like_claude(line, tools, self.label())
    }
}

fn like_claude(line: &Value, tools: &mut HashMap<String, String>, label: &str) -> Vec<Value> {
    let parts = line["message"]["content"].as_array().into_iter().flatten();
    match line["type"].as_str() {
        Some("assistant") => parts
            .filter_map(|p| match p["type"].as_str() {
                Some("text") => p["text"].as_str().and_then(assistant),
                Some("tool_use") => Some(call(
                    &p["id"],
                    p["name"].as_str().unwrap_or_default(),
                    &p["input"],
                    tools,
                )),
                _ => None,
            })
            .collect(),
        Some("user") => parts
            .filter(|p| p["type"] == "tool_result")
            .filter_map(|p| {
                let failed = p["is_error"] == true;
                answer(&p["tool_use_id"], &tool_text(&p["content"]), failed, tools)
            })
            .collect(),
        Some("result") if line["is_error"] == true => {
            let text = [&line["result"], &line["error"]];
            error(
                text.into_iter()
                    .find(|t| t.is_string())
                    .unwrap_or(&Value::Null),
                label,
            )
        }
        _ => Vec::new(),
    }
}

impl Backend for Amp {
    fn label(&self) -> &'static str {
        "Amp"
    }

    fn binary(&self) -> &'static str {
        "amp"
    }

    fn takes_pictures(&self) -> bool {
        false
    }

    fn launch(&self, mut argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        let settings = own_file(
            turn,
            "settings.json",
            &json!({ "amp.tools.disable": ["builtin:*"] }),
        )?;
        if let Some(thread) = turn.resume {
            argv.extend(words(&["threads", "continue", thread]));
        }
        argv.extend(words(&[
            "--execute",
            "--stream-json",
            "--settings-file",
            &settings.display().to_string(),
            "--mcp-config",
            &relay(turn).to_string(),
        ]));
        launch_in(turn, argv, Some(opening(self.label(), turn)?))
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        Claude.session_of(line)
    }

    fn finished(&self, line: &Value) -> bool {
        Claude.finished(line)
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, line: &Value) -> Option<Tokens> {
        Claude.tokens_of(line)
    }

    fn keeps_instructions(&self) -> bool {
        true
    }

    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value> {
        like_claude(line, tools, self.label())
    }
}

impl Backend for Pi {
    fn label(&self) -> &'static str {
        "Pi"
    }

    fn binary(&self) -> &'static str {
        "pi"
    }

    fn takes_pictures(&self) -> bool {
        false
    }

    fn launch(&self, mut argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        let mut servers = relay(turn);
        servers["yardbell"]["exposure"] = json!("direct");
        own_file(turn, ".pi/mcp.json", &json!({ "mcpServers": servers }))?;
        argv.extend(words(&[
            "--mode",
            "json",
            "--session-id",
            turn.conversation,
            "--no-builtin-tools",
            "--no-extensions",
            // Its support for tool servers is one of the extensions that go with that.
            "-e",
            "builtin:mcp",
            "--no-skills",
            "--no-context-files",
            // It reads the tool server from its own folder only once that is trusted. Yardbell
            // made the folder and nothing else is in it.
            "--approve",
            "--append-system-prompt",
            turn.system_prompt,
            &message(self.label(), turn)?,
        ]));
        launch_in(turn, argv, None)
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        let id = (line["type"] == "session").then(|| line["id"].as_str())?;
        id.map(str::to_string)
    }

    fn finished(&self, line: &Value) -> bool {
        line["type"] == "agent_settled"
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, line: &Value) -> Option<Tokens> {
        let used = &line["message"]["usage"];
        let of = |key: &str| used[key].as_u64().unwrap_or(0);
        (line["type"] == "message_end" && used.is_object()).then(|| Tokens {
            input: of("input"),
            output: of("output"),
            cache_write: of("cacheWrite"),
            cache_read: of("cacheRead"),
        })
    }

    fn keeps_instructions(&self) -> bool {
        false
    }

    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value> {
        let message = &line["message"];
        match line["type"].as_str() {
            Some("message_end") if message["role"] == "assistant" => {
                if message["stopReason"] == "error" {
                    return error(&message["errorMessage"], self.label());
                }
                let parts = message["content"].as_array().into_iter().flatten();
                parts
                    .filter(|p| p["type"] == "text")
                    .filter_map(|p| p["text"].as_str().and_then(assistant))
                    .collect()
            }
            Some("tool_execution_start") => vec![call(
                &line["toolCallId"],
                line["toolName"].as_str().unwrap_or_default(),
                &line["args"],
                tools,
            )],
            Some("tool_execution_end") => {
                let text = tool_text(&line["result"]["content"]);
                answer(&line["toolCallId"], &text, line["isError"] == true, tools)
                    .into_iter()
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

impl Backend for Jcode {
    fn label(&self) -> &'static str {
        "Jcode"
    }

    fn binary(&self) -> &'static str {
        "jcode"
    }

    fn takes_pictures(&self) -> bool {
        false
    }

    fn launch(&self, mut argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        own_file(turn, ".mcp.json", &json!({ "mcpServers": relay(turn) }))?;
        argv.extend(words(&["run", "--ndjson"]));
        if let Some(session) = turn.resume {
            argv.extend(words(&["--resume", session]));
        }
        argv.extend(["--".into(), opening(self.label(), turn)?]);
        let mut launch = launch_in(turn, argv, None)?;
        launch
            .env
            .push(("JCODE_DISABLE_BASE_TOOLS".into(), "1".into()));
        Ok(launch)
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        line["session_id"].as_str().map(str::to_string)
    }

    fn finished(&self, line: &Value) -> bool {
        line["type"] == "done"
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, line: &Value) -> Option<Tokens> {
        let of = |key: &str| line[key].as_u64().unwrap_or(0);
        (line["type"] == "tokens").then(|| Tokens {
            input: of("input"),
            output: of("output"),
            cache_write: of("cache_creation_input"),
            cache_read: of("cache_read_input"),
        })
    }

    fn keeps_instructions(&self) -> bool {
        true
    }

    // The input of a call comes in pieces of text, so the page shows the call without it.
    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value> {
        match line["type"].as_str() {
            Some("text_delta") => line["text"]
                .as_str()
                .map(|text| json!({ "role": "assistant", "text": text, "delta": true }))
                .into_iter()
                .collect(),
            Some("tool_exec") => vec![call(
                &line["id"],
                line["name"].as_str().unwrap_or_default(),
                &json!({}),
                tools,
            )],
            Some("tool_done") => {
                let failed = !matches!(line["error"], Value::Null | Value::Bool(false));
                let text = line["output"].as_str().unwrap_or_default();
                answer(&line["id"], text, failed, tools)
                    .into_iter()
                    .collect()
            }
            Some("error") => error(&line["message"], self.label()),
            _ => Vec::new(),
        }
    }
}

impl Backend for Dsh {
    fn label(&self) -> &'static str {
        "DeepSeek Harness"
    }

    fn binary(&self) -> &'static str {
        "dst"
    }

    fn takes_pictures(&self) -> bool {
        false
    }

    fn launch(&self, mut argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        let (command, args) = turn.relay.split_first().ok_or("no relay")?;
        let patch = own_file(
            turn,
            "yardbell.patch.json",
            &json!([{ "insert": [{
                "id": "mcp-yardbell",
                "name": "@deepseek-ai/dsh-mcp-client",
                "config": {
                    "transport": "stdio",
                    "serverName": "yardbell",
                    "command": command,
                    "args": args,
                },
            }] }]),
        )?;
        argv.extend(words(&[
            "run",
            "--output-format",
            "stream-json",
            "--permission-mode",
            "read-only",
            "--patch",
            &patch.display().to_string(),
        ]));
        if let Some(session) = turn.resume {
            argv.extend(words(&["--session-id", session]));
        }
        argv.push("-".into());
        launch_in(turn, argv, Some(opening(self.label(), turn)?))
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        line["sessionId"].as_str().map(str::to_string)
    }

    fn finished(&self, line: &Value) -> bool {
        line["type"] == "result"
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, _line: &Value) -> Option<Tokens> {
        None
    }

    fn keeps_instructions(&self) -> bool {
        true
    }

    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value> {
        match line["type"].as_str() {
            Some("text") => line["text"]
                .as_str()
                .and_then(assistant)
                .into_iter()
                .collect(),
            Some("tool_call") => vec![call(
                first(line, &["id", "callId", "toolCallId"]),
                first(line, &["name", "toolName", "tool"])
                    .as_str()
                    .unwrap_or_default(),
                first(line, &["input", "args", "arguments"]),
                tools,
            )],
            Some("tool_result") => {
                let text = match first(line, &["output", "result", "content", "text"]) {
                    Value::String(text) => text.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                let id = first(line, &["id", "callId", "toolCallId"]);
                answer(id, &text, line["isError"] == true, tools)
                    .into_iter()
                    .collect()
            }
            Some("error") => error(&line["message"], self.label()),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::attachments::File;
    use super::super::tests::turn;
    use super::*;

    const ALL: [&dyn Backend; 5] = [&OpenClaude, &Amp, &Pi, &Jcode, &Dsh];

    // The lines below are written from each agent's documentation or source. None was printed by
    // the agent itself.
    fn events(backend: &dyn Backend, lines: Value) -> Vec<Value> {
        let mut tools = HashMap::new();
        let lines = lines.as_array().unwrap().iter();
        lines
            .flat_map(|l| backend.events_of(l, &mut tools))
            .collect()
    }

    #[test]
    fn each_is_started_in_its_own_folder_and_the_token_stays_out_of_what_others_read() {
        let dir = tempfile::tempdir().unwrap();
        let relay = ["yardbell", "mcp-relay", "/private/c.relay"].map(String::from);
        for backend in ALL {
            for resume in [None, Some("s1")] {
                let spec = TurnSpec {
                    dir: dir.path(),
                    relay: &relay,
                    prompt: "--help me",
                    resume,
                    ..turn(dir.path(), "--help me", &[])
                };
                let launch = backend
                    .launch(vec![backend.binary().into()], &spec)
                    .unwrap();
                let label = backend.label();
                let argv = launch.argv.join(" ");
                assert!(!argv.contains(spec.token), "{label}: {argv}");
                if label == "Pi" {
                    assert!(argv.contains("--no-extensions -e builtin:mcp"), "{argv}");
                }
                assert!(
                    launch.env.iter().all(|(_, v)| !v.contains(spec.token)),
                    "{label}"
                );
                let folder = ways::folder(dir.path(), spec.conversation).unwrap();
                assert_eq!(launch.cwd.as_deref(), Some(folder.as_path()), "{label}");
                let said = format!("{argv}{}", launch.stdin.unwrap_or_default());
                assert!(said.contains("My message: --help me"), "{label}: {said}");
                if resume.is_some() && label != "Pi" {
                    assert!(argv.contains("s1"), "{label} goes on: {argv}");
                }
            }
        }
        let files = ways::folder(dir.path(), turn(dir.path(), "", &[]).conversation).unwrap();
        let held: String = [
            "settings.json",
            ".pi/mcp.json",
            ".mcp.json",
            "yardbell.patch.json",
        ]
        .map(|name| std::fs::read_to_string(files.join(name)).unwrap())
        .concat();
        assert!(
            held.contains("mcp-relay") && held.contains("builtin:*"),
            "{held}"
        );
        assert!(!held.contains(turn(dir.path(), "", &[]).token), "{held}");
    }

    #[test]
    fn openclaude_never_reads_a_message_as_a_command_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let file = [File {
            kind: Kind::Text,
            shown: "ci.log".into(),
            name: "ci.log".into(),
            file: "1.txt".into(),
            path: dir.path().join("1.txt"),
            bytes: b"red".to_vec(),
        }];
        for resume in [None, Some("s1")] {
            let spec = |files| TurnSpec {
                resume,
                ..turn(dir.path(), "/ship", files)
            };
            let launch = |files| {
                OpenClaude
                    .launch(vec!["openclaude".into()], &spec(files))
                    .unwrap()
            };
            let argv = launch(&[]).argv;
            assert!(argv.contains(&"My message: /ship".into()), "{argv:?}");
            assert!(!argv.contains(&"/ship".into()), "{argv:?}");
            assert_eq!(argv.contains(&"--resume".into()), resume.is_some());

            let sent: Value = serde_json::from_str(&launch(&file).stdin.unwrap()).unwrap();
            let content = &sent["message"]["content"];
            assert_eq!(content[0]["text"], "My message: /ship");
            assert_eq!(content[1]["text"], text_block("ci.log", b"red"));

            let claude = Claude.launch(vec!["claude".into()], &spec(&[])).unwrap();
            assert!(claude.argv.contains(&"/ship".into()), "as the person's own");
        }
    }

    #[test]
    fn a_step_of_their_own_is_never_shown_as_yardbells() {
        let message =
            |content: Value| json!({ "type": "assistant", "message": { "content": content } });
        let used = |id: &str, name: &str| json!({ "type": "tool_use", "id": id, "name": name, "input": {} });
        for backend in [ALL[0], ALL[1]] {
            let said = events(
                backend,
                json!([
                    message(json!([{ "type": "text", "text": "Hi" }, used("1", "mcp__yardbell__list_machines"), used("2", "Bash")])),
                    { "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "1", "content": "hp is up" }] } },
                    { "type": "result", "is_error": true, "result": "out of credit" }
                ]),
            );
            assert_eq!(said[1]["name"], "list_machines");
            assert_eq!(said[2]["name"], ways::own_tool("Bash"));
            assert_eq!(said[3]["text"], "hp is up");
            assert_eq!(said[4], json!({ "role": "error", "text": "out of credit" }));
        }
        let pi = events(
            &Pi,
            json!([
                { "type": "session", "id": "p" },
                { "type": "tool_execution_start", "toolCallId": "1", "toolName": "mcp__yardbell__list_machines", "args": {} },
                { "type": "tool_execution_end", "toolCallId": "1", "result": { "content": [{ "type": "text", "text": "up" }] }, "isError": false },
                { "type": "message_end", "message": { "role": "assistant", "content": [{ "type": "text", "text": "Hi" }] } },
                { "type": "message_end", "message": { "role": "assistant", "stopReason": "error", "errorMessage": "no key" } }
            ]),
        );
        assert_eq!(pi[0]["name"], "list_machines");
        assert_eq!(
            (&pi[1]["text"], &pi[2]["text"], &pi[3]["text"]),
            (&json!("up"), &json!("Hi"), &json!("no key"))
        );
        let jcode = events(
            &Jcode,
            json!([
                { "type": "text_delta", "text": "Hi" },
                { "type": "tool_exec", "id": "1", "name": "bash" },
                { "type": "tool_done", "id": "1", "output": "x", "error": "refused" },
                { "type": "error", "message": "no key" }
            ]),
        );
        assert_eq!(jcode[0]["delta"], true);
        assert_eq!(jcode[1]["name"], ways::own_tool("bash"));
        assert_eq!(
            (&jcode[2]["is_error"], &jcode[3]["text"]),
            (&json!(true), &json!("no key"))
        );
        let dsh = events(
            &Dsh,
            json!([
                { "type": "tool_call", "callId": "1", "toolName": "mcp__yardbell__list_machines", "args": {} },
                { "type": "tool_result", "callId": "1", "output": "up" },
                { "type": "text", "text": "Hi" }
            ]),
        );
        assert_eq!(
            (&dsh[0]["name"], &dsh[1]["text"], &dsh[2]["text"]),
            (&json!("list_machines"), &json!("up"), &json!("Hi"))
        );
    }

    #[test]
    fn only_text_files_go_to_them() {
        let dir = tempfile::tempdir().unwrap();
        let picture = super::super::super::attachments::File {
            kind: Kind::Pdf,
            shown: "a.png".into(),
            name: "a.png".into(),
            file: "a.png".into(),
            path: dir.path().join("a.png"),
            bytes: vec![1],
        };
        let files = [picture];
        let spec = turn(dir.path(), "hi", &files);
        assert!(Amp
            .launch(vec!["amp".into()], &spec)
            .is_err_and(|e| e.contains("only text files")));
    }
}
