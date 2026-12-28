use super::super::attachments::{text_block, Kind};
use super::super::mcp_config::{yardbell_url, CONVERSATION_HEADER};
use super::super::store::write_private;
use super::{assistant, short, Backend, Launch, TurnSpec, TOOLS};
use crate::config::RunsOn;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const TOOL_PREFIX: &str = "yardbell_";
const AGENT: &str = "yardbell-dispatch";

pub(in crate::dispatch) struct Opencode;

impl Backend for Opencode {
    fn label(&self) -> &'static str {
        "opencode"
    }

    fn binary(&self) -> &'static str {
        "opencode"
    }

    fn min_version(&self) -> Option<[u64; 3]> {
        Some([1, 14, 41])
    }

    // An opencode that does not know a setting ignores it, so a new major version is not trusted
    // to keep the limits until it has been checked.
    fn checked_major(&self) -> Option<u64> {
        Some(1)
    }

    // opencode starts the MCP servers of the user's own config with its whole environment, so
    // that config is left out and the token is read from a private file. The system prompt comes
    // from a file as well, since opencode fills in {env:} and {file:} in the config itself, and a
    // memory entry could hold one.
    fn launch(&self, mut argv: Vec<String>, turn: &TurnSpec) -> Result<Launch, String> {
        let token = turn
            .dir
            .join("mcp")
            .join(format!("{}.token", turn.conversation));
        let prompt = turn
            .dir
            .join("mcp")
            .join(format!("{}.prompt", turn.conversation));
        for (path, text) in [(&token, turn.token), (&prompt, turn.system_prompt)] {
            write_private(path, text.as_bytes())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        let own = turn.dir.join("opencode");
        let (config, work) = (own.join("config"), own.join("work"));
        for dir in [&config, &work] {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        // The last rule that matches a tool decides, so the refusal of everything comes first.
        let mut permission = Map::new();
        permission.insert("*".into(), json!("deny"));
        for tool in TOOLS {
            permission.insert(format!("{TOOL_PREFIX}{tool}"), json!("allow"));
        }
        let settings = json!({
            "share": "disabled",
            "agent": { AGENT: {
                "mode": "primary",
                "prompt": format!("{{file:{}}}", prompt.display()),
                "permission": permission,
            }},
            "mcp": { "yardbell": {
                "type": "remote",
                "url": yardbell_url(turn.port),
                "oauth": false,
                "timeout": crate::mcp_integrations::LONGEST.as_secs() * 1000,
                "headers": {
                    "Authorization": format!("Bearer {{file:{}}}", token.display()),
                    CONVERSATION_HEADER: turn.conversation,
                },
            }},
        });
        argv.extend(
            [
                "run",
                "--pure",
                "--format",
                "json",
                "--agent",
                AGENT,
                "--title",
                "Yardbell Dispatch",
            ]
            .map(String::from),
        );
        let model = turn.settings.model_for(RunsOn::Opencode);
        if !model.is_empty() {
            argv.extend(["--model".into(), model.to_string()]);
        }
        if let Some(session) = turn.resume {
            argv.extend(["--session".into(), session.to_string()]);
        }
        let mut message = turn.prompt.to_string();
        for f in turn.files {
            if f.kind == Kind::Text {
                message.push_str("\n\n");
                message.push_str(&text_block(&f.name, &f.bytes));
            } else {
                argv.extend(["--file".into(), f.path.display().to_string()]);
            }
        }
        let mut env = vec![
            ("XDG_CONFIG_HOME".into(), config.display().to_string()),
            ("OPENCODE_CONFIG_CONTENT".into(), settings.to_string()),
        ];
        env.extend(
            [
                "OPENCODE_DISABLE_PROJECT_CONFIG",
                "OPENCODE_DISABLE_CLAUDE_CODE",
                "OPENCODE_DISABLE_EXTERNAL_SKILLS",
                "OPENCODE_DISABLE_AUTOUPDATE",
                "OPENCODE_DISABLE_LSP_DOWNLOAD",
            ]
            .map(|name| (name.to_string(), "1".to_string())),
        );
        Ok(Launch {
            argv,
            env,
            stdin: Some(message),
            cwd: Some(work),
        })
    }

    fn session_of(&self, line: &Value) -> Option<String> {
        line["sessionID"].as_str().map(str::to_string)
    }

    fn finished(&self, line: &Value) -> bool {
        line["type"] == "error"
            || (line["type"] == "step_finish" && line["part"]["reason"] != "tool-calls")
    }

    fn usage_of(&self, _line: &Value) -> Option<Value> {
        None
    }

    fn tokens_of(&self, line: &Value) -> Option<crate::pipeline::tokens::Tokens> {
        let used = &line["part"]["tokens"];
        let of = |count: &Value| count.as_u64().unwrap_or(0);
        (line["type"] == "step_finish" && used.is_object()).then(|| {
            crate::pipeline::tokens::Tokens {
                input: of(&used["input"]),
                output: of(&used["output"]) + of(&used["reasoning"]),
                cache_write: of(&used["cache"]["write"]),
                cache_read: of(&used["cache"]["read"]),
            }
        })
    }

    fn keeps_instructions(&self) -> bool {
        false
    }

    // opencode prints a tool call once, when it has ended.
    fn events_of(&self, line: &Value, _tools: &mut HashMap<String, String>) -> Vec<Value> {
        let part = &line["part"];
        match line["type"].as_str() {
            Some("text") => part["text"]
                .as_str()
                .and_then(assistant)
                .into_iter()
                .collect(),
            Some("tool_use") => {
                let Some(name) = part["tool"]
                    .as_str()
                    .and_then(|n| n.strip_prefix(TOOL_PREFIX))
                else {
                    return Vec::new();
                };
                let state = &part["state"];
                let failed = state["status"] == "error";
                let text = &state[if failed { "error" } else { "output" }];
                vec![
                    json!({ "role": "tool", "name": name, "input": state["input"] }),
                    json!({
                        "role": "tool_result",
                        "name": name,
                        "text": short(text.as_str().unwrap_or_default()),
                        "is_error": failed,
                    }),
                ]
            }
            Some("error") => {
                let error = &line["error"];
                let text = error["data"]["message"]
                    .as_str()
                    .or(error["name"].as_str())
                    .unwrap_or("opencode reported an error");
                vec![json!({ "role": "error", "text": text })]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{launched, turn};
    use super::*;
    use crate::dispatch::attachments::File;

    // Lines the real opencode 1.14.41 printed against a stand-in model and MCP server.
    const CALL: &str = r#"{"type":"tool_use","timestamp":1798454237547,"sessionID":"ses_1","part":{"type":"tool","tool":"yardbell_list_machines","callID":"c3","state":{"status":"completed","input":{},"output":"hp is up","metadata":{"truncated":false},"title":"","time":{"start":1798454237545,"end":1798454237546},"attachments":[]},"id":"prt_1","sessionID":"ses_1","messageID":"msg_1"}}"#;
    const REFUSED: &str = r#"{"type":"tool_use","timestamp":1798454237516,"sessionID":"ses_1","part":{"type":"tool","tool":"bash","callID":"c1","state":{"status":"error","input":{"command":"ls"},"error":"Model tried to call unavailable tool"}}}"#;
    const STEP: &str = r#"{"type":"step_finish","timestamp":1798454237547,"sessionID":"ses_1","part":{"id":"prt_2","reason":"tool-calls","type":"step-finish","tokens":{"total":14,"input":11,"output":3,"reasoning":2,"cache":{"write":5,"read":7}},"cost":0}}"#;
    const SAID: &str = r#"{"type":"text","timestamp":1798454237561,"sessionID":"ses_1","part":{"id":"prt_3","type":"text","text":"All good","time":{"start":1798454237560,"end":1798454237560}}}"#;
    const FAILED: &str = r#"{"type":"error","timestamp":1798454241828,"sessionID":"ses_1","error":{"name":"UnknownError","data":{"message":"Model not found: fake/none."}}}"#;

    fn line(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn its_stream_becomes_chat_events() {
        let mut tools = HashMap::new();
        assert_eq!(Opencode.session_of(&line(CALL)).as_deref(), Some("ses_1"));
        assert_eq!(
            Opencode.events_of(&line(CALL), &mut tools),
            [
                json!({ "role": "tool", "name": "list_machines", "input": {} }),
                json!({ "role": "tool_result", "name": "list_machines", "text": "hp is up", "is_error": false }),
            ]
        );
        assert!(Opencode.events_of(&line(REFUSED), &mut tools).is_empty());
        assert!(Opencode.events_of(&line(STEP), &mut tools).is_empty());
        assert_eq!(
            Opencode.events_of(&line(SAID), &mut tools),
            [json!({ "role": "assistant", "text": "All good" })]
        );
        assert_eq!(
            Opencode.events_of(&line(FAILED), &mut tools),
            [json!({ "role": "error", "text": "Model not found: fake/none." })]
        );
        assert!(!Opencode.finished(&line(STEP)) && Opencode.finished(&line(FAILED)));
        let used = Opencode.tokens_of(&line(STEP)).unwrap();
        assert_eq!(
            (used.input, used.output, used.cache_write, used.cache_read),
            (11, 5, 5, 7)
        );
    }

    #[test]
    fn it_gets_only_yardbells_tools_and_the_token_only_in_a_private_file() {
        let dir = tempfile::tempdir().unwrap();
        let files = [
            File {
                kind: Kind::Text,
                shown: "a.log".into(),
                name: "a.log".into(),
                file: "0-a.log".into(),
                path: "/s/0-a.log".into(),
                bytes: b"boom".to_vec(),
            },
            File {
                kind: Kind::Png,
                shown: "b.png".into(),
                name: "b.png".into(),
                file: "1-b.png".into(),
                path: "/s/1-b.png".into(),
                bytes: b"x".to_vec(),
            },
        ];
        let launch = launched(&Opencode, &turn(dir.path(), "hi", &files));
        assert!(!format!("{:?}{:?}{:?}", launch.argv, launch.env, launch.stdin).contains("tok-1"));
        assert_eq!(
            launch.stdin.as_deref(),
            Some("hi\n\n<file name=\"a.log\">\nboom\n</file>")
        );
        let env: HashMap<_, _> = launch.env.into_iter().collect();
        let given = &env["OPENCODE_CONFIG_CONTENT"];
        assert!(
            !given.contains("{env:"),
            "what the prompt holds is never filled in: {given}"
        );
        let settings: Value = serde_json::from_str(given).unwrap();
        let token = dir.path().join("mcp/conv1.token");
        assert_eq!(std::fs::read_to_string(&token).unwrap(), "tok-1");
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&token).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
        let server = &settings["mcp"]["yardbell"];
        assert_eq!(server["url"], "http://127.0.0.1:4000/mcp");
        assert_eq!(
            server["headers"]["Authorization"],
            format!("Bearer {{file:{}}}", token.display())
        );
        assert_eq!(server["headers"][CONVERSATION_HEADER], "conv1");
        assert_eq!(server["timeout"], 300000);

        let refused = given.find(r#""*":"deny""#).unwrap();
        let allowed: Vec<usize> = TOOLS
            .iter()
            .map(|t| given.find(&format!(r#""yardbell_{t}":"allow""#)).unwrap())
            .collect();
        assert!(allowed.iter().all(|at| *at > refused), "{given}");
        assert_eq!(given.matches(r#":"allow""#).count(), TOOLS.len());

        assert!(env["XDG_CONFIG_HOME"].starts_with(&dir.path().display().to_string()));
        let argv = launch.argv.join(" ");
        for wanted in [
            "run --pure --format json --agent yardbell-dispatch",
            "--model gem-1",
            "--session s1",
            "--file /s/1-b.png",
        ] {
            assert!(argv.contains(wanted), "{wanted}: {argv}");
        }
        assert!(!argv.contains("skip-permissions"));
    }
}
