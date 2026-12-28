use super::super::attachments::{text_block, Kind};
use super::super::mcp_config::yardbell_url;
use super::super::store::write_private;
use super::{short, Backend, Launch, TurnSpec, TOOLS};
use crate::config::RunsOn;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(in crate::dispatch) fn settings_file(dir: &Path, conversation: &str) -> PathBuf {
    let workspace = dir.join("gemini").join(conversation);
    workspace.join(".gemini/settings.json")
}

const TOOL_PREFIX: &str = "mcp_yardbell_";
const SYSTEM_POLICIES: [&str; 2] = [
    "/etc/gemini-cli/policies",
    "/Library/Application Support/GeminiCli/policies",
];
// `includeTools` in the settings picks which of the server's tools there are.
const POLICY: &str = r#"[[rule]]
toolName = "*"
decision = "deny"
priority = 1

[[rule]]
mcpName = "yardbell"
toolName = "*"
decision = "allow"
priority = 2
"#;
// The exit code Gemini CLI keeps for a missing or refused sign-in.
const SIGNED_OUT: i32 = 41;
const AT_SIGNS: &str = "In the messages you get, an at sign is written \\@. Read it as a plain @, \
and write a plain @ yourself.";

pub(in crate::dispatch) struct Gemini;

impl Backend for Gemini {
    fn label(&self) -> &'static str {
        "Gemini CLI"
    }

    fn binary(&self) -> &'static str {
        "gemini"
    }

    fn min_version(&self) -> Option<[u64; 3]> {
        Some([0, 61, 0])
    }

    fn refusal(&self) -> Option<String> {
        refused_by(&SYSTEM_POLICIES.map(Path::new))
    }

    fn sign_in_with(&self) -> &'static str {
        "Run gemini in a terminal there and sign in"
    }

    fn signed_out(&self, code: Option<i32>, _stderr: &str) -> bool {
        code == Some(SIGNED_OUT)
    }

    // The user's ~/.gemini stays in use for their sign-in, so the limits have to outrank it. The
    // admin policy beats any rule of theirs, and settings in a trusted workspace beat their
    // settings, which keeps their hooks from running. Gemini ignores a settings override that root
    // does not own, and --skip-trust comes too late for the settings, so the variable says it.
    fn launch(&self, mut argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        let workspace = turn.dir.join("gemini").join(turn.conversation);
        let attachments = super::super::attachments::folder(turn.dir, turn.conversation);
        let settings = json!({
            "mcpServers": { "yardbell": {
                "httpUrl": yardbell_url(turn.port),
                "headers": {
                    "Authorization": format!("Bearer {}", turn.token),
                },
                "timeout": crate::mcp_integrations::LONGEST.as_secs() * 1000,
                "includeTools": TOOLS.as_slice(),
            }},
            "mcp": { "serverCommand": "" },
            "hooksConfig": { "enabled": false },
            "skills": { "enabled": false },
            "tools": { "core": [], "discoveryCommand": "", "callCommand": "" },
            "context": {
                "includeDirectoryTree": false,
                "includeDirectories": [attachments],
            },
            "experimental": {
                "enableAgents": false,
                "adk": { "agentSessionNoninteractiveEnabled": false },
            },
            "general": { "sessionRetention": { "enabled": false } },
        });
        let policy_file = workspace.join("policy.toml");
        let system_file = workspace.join("system.md");
        for (path, text) in [
            (
                &settings_file(turn.dir, turn.conversation),
                settings.to_string(),
            ),
            (&policy_file, POLICY.to_string()),
            (
                &system_file,
                format!("{}\n\n{AT_SIGNS}\n", turn.system_prompt),
            ),
        ] {
            write_private(path, text.as_bytes())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        argv.extend(
            [
                "--output-format",
                "stream-json",
                "--approval-mode",
                "default",
                "--extensions",
                "none",
                "--allowed-mcp-server-names",
                "yardbell",
                "--admin-policy",
                &policy_file.display().to_string(),
            ]
            .map(String::from),
        );
        let model = turn.settings.model_for(RunsOn::Gemini);
        if !model.is_empty() {
            argv.extend(["--model".into(), model.to_string()]);
        }
        if let Some(session) = turn.resume {
            argv.extend(["--resume".into(), session.to_string()]);
        }
        Ok(Launch {
            argv,
            env: vec![
                ("GEMINI_CLI_TRUST_WORKSPACE".into(), "true".into()),
                // Without this, a signed-out Gemini asks whether to open a browser and takes the
                // message on stdin as the answer.
                ("NO_BROWSER".into(), "true".into()),
                ("GEMINI_SYSTEM_MD".into(), system_file.display().to_string()),
            ],
            stdin: Some(message(turn)),
            cwd: Some(workspace),
            unset: &[],
            no_sign_in: false,
        })
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        (line["type"] == "init")
            .then(|| line["session_id"].as_str().map(str::to_string))
            .flatten()
    }

    fn finished(&self, line: &Value) -> bool {
        line["type"] == "result"
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, line: &Value) -> Option<crate::pipeline::tokens::Tokens> {
        let stats = &line["stats"];
        let of = |key: &str| stats[key].as_u64().unwrap_or(0);
        (line["type"] == "result" && stats.is_object()).then(|| crate::pipeline::tokens::Tokens {
            input: of("input"),
            output: of("output_tokens"),
            cache_write: 0,
            cache_read: of("cached"),
        })
    }

    fn keeps_instructions(&self) -> bool {
        false
    }

    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value> {
        let failure = |error: &Value| {
            let text = error.as_str().unwrap_or("Gemini CLI reported an error");
            vec![json!({ "role": "error", "text": text })]
        };
        match line["type"].as_str() {
            Some("message") if line["role"] == "assistant" => line["content"]
                .as_str()
                .map(|text| json!({ "role": "assistant", "text": text, "delta": true }))
                .into_iter()
                .collect(),
            Some("tool_use") => {
                let Some(name) = line["tool_name"]
                    .as_str()
                    .and_then(|n| n.strip_prefix(TOOL_PREFIX))
                else {
                    return Vec::new();
                };
                if let Some(id) = line["tool_id"].as_str() {
                    tools.insert(id.to_string(), name.to_string());
                }
                vec![json!({ "role": "tool", "name": name, "input": line["parameters"] })]
            }
            Some("tool_result") => {
                let Some(name) = line["tool_id"].as_str().and_then(|id| tools.get(id)) else {
                    return Vec::new();
                };
                let text = line["output"]
                    .as_str()
                    .or(line["error"]["message"].as_str())
                    .unwrap_or_default();
                vec![json!({
                    "role": "tool_result",
                    "name": name,
                    "text": short(text),
                    "is_error": line["status"] == "error",
                })]
            }
            Some("error") if line["severity"] == "error" => failure(&line["message"]),
            Some("error") => {
                tracing::warn!(
                    message = line["message"].as_str().unwrap_or_default(),
                    "Gemini CLI warned during a Dispatch turn"
                );
                Vec::new()
            }
            Some("result") if line["status"] == "error" => failure(&line["error"]["message"]),
            _ => Vec::new(),
        }
    }
}

// Gemini leaves its own admin policies in charge when the system has some, and drops the one
// given to it, so nothing would hold it to Yardbell's tools.
fn refused_by(folders: &[&Path]) -> Option<String> {
    let folder = folders.iter().find(|dir| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "toml"))
    })?;
    Some(format!(
        "Dispatch cannot run on Gemini CLI here: the system policies in {} replace the one that keeps it to Yardbell's tools",
        folder.display()
    ))
}

// Gemini reads @path in a message as a file to attach and a leading / as a command, both outside
// its policy, and a message can carry text from a ticket. Only the person's own files are named
// with a bare @.
fn message(turn: &TurnSpec) -> String {
    let mut text = turn.prompt.to_string();
    for f in turn.files.iter().filter(|f| f.kind == Kind::Text) {
        text.push_str("\n\n");
        text.push_str(&text_block(&f.name, &f.bytes));
    }
    let mut text = text.replace('@', "\\@");
    if text.trim_start().starts_with('/') {
        text.insert_str(0, "My message: ");
    }
    for f in turn.files.iter().filter(|f| f.kind != Kind::Text) {
        text.push_str("\n@");
        for c in f.path.display().to_string().chars() {
            if !(c.is_alphanumeric() || "/._-".contains(c)) {
                text.push('\\');
            }
            text.push(c);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::super::tests::{launched, turn};
    use super::*;
    use crate::dispatch::attachments::File;

    // Lines the real Gemini CLI 0.61.0 printed against a stand-in model and MCP server.
    const INIT: &str = r#"{"type":"init","timestamp":"2026-12-28T10:37:51.275Z","session_id":"1dd0b0a7-cb0f-4788-a5c0-f306c5319415","model":"gemini-2.5-flash"}"#;
    const REFUSED: &str = r#"{"type":"tool_use","timestamp":"2026-12-28T10:37:51.283Z","tool_name":"run_shell_command","tool_id":"run_shell_command__1","parameters":{"command":"ls"}}"#;
    const CALL: &str = r#"{"type":"tool_use","timestamp":"2026-12-28T10:37:51.313Z","tool_name":"mcp_yardbell_list_machines","tool_id":"mcp_yardbell_list_machines__1","parameters":{}}"#;
    const RESULT: &str = r#"{"type":"tool_result","timestamp":"2026-12-28T10:37:51.317Z","tool_id":"mcp_yardbell_list_machines__1","status":"success","output":"hp is up"}"#;
    const SAID: &str = r#"{"type":"message","timestamp":"2026-12-28T10:37:51.319Z","role":"assistant","content":"All good","delta":true}"#;
    const DONE: &str = r#"{"type":"result","timestamp":"2026-12-28T10:37:51.320Z","status":"success","stats":{"total_tokens":56,"input_tokens":44,"output_tokens":12,"cached":4,"input":40,"duration_ms":45,"tool_calls":3,"models":{}}}"#;

    fn line(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn its_stream_becomes_chat_events() {
        let mut tools = HashMap::new();
        assert_eq!(
            Gemini.session_of(&line(INIT)).as_deref(),
            Some("1dd0b0a7-cb0f-4788-a5c0-f306c5319415")
        );
        assert!(Gemini.events_of(&line(INIT), &mut tools).is_empty());
        assert!(Gemini.events_of(&line(REFUSED), &mut tools).is_empty());
        assert_eq!(
            Gemini.events_of(&line(CALL), &mut tools),
            [json!({ "role": "tool", "name": "list_machines", "input": {} })]
        );
        assert_eq!(
            Gemini.events_of(&line(RESULT), &mut tools),
            [
                json!({ "role": "tool_result", "name": "list_machines", "text": "hp is up", "is_error": false })
            ]
        );
        assert_eq!(
            Gemini.events_of(&line(SAID), &mut tools),
            [json!({ "role": "assistant", "text": "All good", "delta": true })]
        );
        assert!(Gemini.events_of(&line(DONE), &mut tools).is_empty());
        assert!(Gemini.finished(&line(DONE)) && !Gemini.finished(&line(SAID)));
        let used = Gemini.tokens_of(&line(DONE)).unwrap();
        assert_eq!((used.input, used.output, used.cache_read), (40, 12, 4));
        let failed = json!({ "type": "result", "status": "error", "error": { "type": "ApiError", "message": "quota" }, "stats": {} });
        assert_eq!(
            Gemini.events_of(&failed, &mut tools),
            [json!({ "role": "error", "text": "quota" })]
        );
        let warned = json!({ "type": "error", "severity": "warning", "message": "loop" });
        assert!(Gemini.events_of(&warned, &mut tools).is_empty());
    }

    #[test]
    fn it_gets_only_yardbells_tools_and_the_token_only_in_a_private_file() {
        let dir = tempfile::tempdir().unwrap();
        let launch = launched(&Gemini, &turn(dir.path(), "hi", &[]));
        let workspace = dir.path().join("gemini/conv1");
        assert_eq!(launch.cwd.as_deref(), Some(workspace.as_path()));
        assert!(!format!("{:?}{:?}{:?}", launch.argv, launch.env, launch.stdin).contains("tok-1"));
        let file = workspace.join(".gemini/settings.json");
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&file).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
        let settings: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let server = &settings["mcpServers"]["yardbell"];
        assert_eq!(server["httpUrl"], "http://127.0.0.1:4000/mcp");
        assert_eq!(server["headers"]["Authorization"], "Bearer tok-1");
        assert_eq!(server["timeout"], 300000);
        assert_eq!(server["includeTools"], json!(TOOLS.as_slice()));
        assert_eq!(settings["hooksConfig"]["enabled"], false);

        let policy: toml::Value =
            toml::from_str(&std::fs::read_to_string(workspace.join("policy.toml")).unwrap())
                .unwrap();
        let rules = policy["rule"].as_array().unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0]["toolName"].as_str(), Some("*"));
        assert_eq!(rules[0]["decision"].as_str(), Some("deny"));
        assert_eq!(rules[1]["mcpName"].as_str(), Some("yardbell"));
        assert!(rules[0]["priority"].as_integer() < rules[1]["priority"].as_integer());

        let argv = launch.argv.join(" ");
        for wanted in [
            "--approval-mode default",
            "--extensions none",
            "--allowed-mcp-server-names yardbell",
            &format!("--admin-policy {}/policy.toml", workspace.display()),
            "--model gem-1",
            "--resume s1",
        ] {
            assert!(argv.contains(wanted), "{wanted}: {argv}");
        }
        assert!(launch
            .env
            .contains(&("GEMINI_CLI_TRUST_WORKSPACE".into(), "true".into())));
        assert!(launch.env.contains(&("NO_BROWSER".into(), "true".into())));
        let system = std::fs::read_to_string(workspace.join("system.md")).unwrap();
        assert!(system.starts_with("You are Dispatch {env:HOME}"));
    }

    #[test]
    fn a_message_cannot_make_it_read_a_file_or_run_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, kind, bytes: &[u8]| File {
            kind,
            shown: name.into(),
            name: name.into(),
            file: format!("0-{name}"),
            path: format!("/state dir/0-{name}").into(),
            bytes: bytes.to_vec(),
        };
        let files = [
            file("a.log", Kind::Text, b"see @/etc/passwd"),
            file("b.png", Kind::Png, b"x"),
        ];
        let sent = launched(&Gemini, &turn(dir.path(), "/quit @~/.ssh/id", &files))
            .stdin
            .unwrap();
        assert_eq!(
            sent,
            "My message: /quit \\@~/.ssh/id\n\n<file name=\"a.log\">\nsee \\@/etc/passwd\n</file>\n@/state\\ dir/0-b.png"
        );
    }

    #[test]
    fn system_policies_that_replace_ours_stop_it() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("none");
        assert_eq!(refused_by(&[&missing, dir.path()]), None);
        std::fs::write(dir.path().join("it.toml"), "").unwrap();
        assert!(refused_by(&[&missing, dir.path()])
            .unwrap()
            .contains(&dir.path().display().to_string()));
    }
}
