use super::super::attachments::{text_block, Kind};
use super::super::mcp_config::{yardbell_url, CONVERSATION_HEADER};
use super::super::store::write_private;
use super::{assistant, short, Backend, Launch, TurnSpec, TOOLS};
use crate::config::RunsOn;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;

const TOOL_PREFIX: &str = "yardbell_";
// opencode's own provider, which answers with free models when nobody is signed in to it.
const FREE: &str = "opencode";
// Since 1.19 opencode answers this when it finds no provider, as for any fault inside it.
const SERVER_ERROR: &str = "Unexpected server error. Check server logs for details.";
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

    fn sign_in_with(&self) -> &'static str {
        "Run opencode auth login there, or choose a model for opencode in Settings, which an organization account needs"
    }

    fn signed_out(&self, _code: Option<i32>, stderr: &str) -> bool {
        ["no providers found", "no models found"]
            .iter()
            .any(|said| stderr.contains(said))
    }

    fn unexplained<'a>(&self, line: &'a Value) -> Option<&'a str> {
        let said = line["error"]["data"]["message"].as_str()?;
        (line["type"] == "error" && said == SERVER_ERROR).then_some(said)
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
        let (config, work, home) = (own.join("config"), own.join("work"), own.join("home"));
        for dir in [&config, &work, &home] {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        // The last rule that matches a tool decides, so the refusal of everything comes first.
        let mut permission = Map::new();
        permission.insert("*".into(), json!("deny"));
        for tool in TOOLS {
            permission.insert(format!("{TOOL_PREFIX}{tool}"), json!("allow"));
        }
        let model = turn.settings.model_for(RunsOn::Opencode);
        let logins = saved_logins(|name| std::env::var(name).ok());
        let off = turned_off(model, has_own_key(&logins));
        let settings = json!({
            "share": "disabled",
            "disabled_providers": off,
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
            // The only setting that moves where opencode looks for ~/.opencode. The sign-in is in
            // the data folder and stays where it is.
            ("OPENCODE_TEST_HOME".into(), home.display().to_string()),
            // Newer versions work in PWD rather than in the folder they were started in.
            ("PWD".into(), work.display().to_string()),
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
            unset: &["OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR"],
            no_sign_in: may_lack_sign_in(model, &logins),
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

// The free models are a public service, so opencode may use them only when the person picked one,
// or has an account of their own with that provider.
fn turned_off(model: &str, signed_in: bool) -> &'static [&'static str] {
    let picked = model.split_once('/').is_some_and(|(p, _)| p == FREE);
    if picked || signed_in {
        &[]
    } else {
        &[FREE]
    }
}

// What opencode has saved for each provider, with a key from the environment in its place.
fn saved_logins(env: impl Fn(&str) -> Option<String>) -> Value {
    let set = |name: &str| env(name).filter(|value| !value.is_empty());
    let saved = set("OPENCODE_AUTH_CONTENT").or_else(|| {
        let data = set("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
        std::fs::read_to_string(data.join("opencode/auth.json")).ok()
    });
    let mut logins = saved
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    if let Some(key) = set("OPENCODE_API_KEY") {
        logins[FREE] = json!({ "type": "api", "key": key });
    }
    logins
}

// An entry opencode cannot read counts as no sign-in to it, and it then goes on with the free
// models, so only a whole one counts here. An organization account does not count: its key comes
// with a config opencode fetches at each start, and without that it goes on with the free models.
fn has_own_key(logins: &Value) -> bool {
    let entry = &logins[FREE];
    entry["type"] == "api" && entry["key"].as_str().is_some_and(|key| !key.is_empty())
}

// Only a guess: a key in the environment is one opencode may or may not use.
fn may_lack_sign_in(model: &str, logins: &Value) -> bool {
    model.is_empty()
        && !logins
            .as_object()
            .is_some_and(|all| all.values().any(usable))
}

fn usable(login: &Value) -> bool {
    let has = |key: &str| login[key].as_str().is_some_and(|value| !value.is_empty());
    match login["type"].as_str() {
        Some("api") => has("key"),
        Some("oauth") => has("refresh") || has("access"),
        Some("wellknown") => has("token"),
        _ => false,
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
    fn the_free_models_are_off_unless_picked_or_signed_in_to() {
        assert_eq!(turned_off("", false), ["opencode"]);
        assert_eq!(
            turned_off("anthropic/claude-sonnet-5-6", false),
            ["opencode"]
        );
        assert_eq!(turned_off("opencode-go/x", false), ["opencode"]);
        assert!(turned_off("opencode/big-pickle", false).is_empty());
        assert!(turned_off("", true).is_empty());
    }

    #[test]
    fn only_a_whole_sign_in_to_opencode_itself_counts() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().display().to_string();
        let with = |name: &'static str, value: &str| {
            let (home, value) = (home.clone(), value.to_string());
            has_own_key(&saved_logins(move |asked| match asked {
                "HOME" => Some(home.clone()),
                other if other == name => Some(value.clone()),
                _ => None,
            }))
        };
        assert!(!with("", ""), "no file at all");
        assert!(with("OPENCODE_API_KEY", "k"));
        assert!(!with("OPENCODE_API_KEY", ""));
        let own = r#"{"opencode":{"type":"api","key":"k"}}"#;
        assert!(with("OPENCODE_AUTH_CONTENT", own));
        let file = dir.path().join(".local/share/opencode/auth.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for (saved, counts) in [
            (own, true),
            (r#"{"anthropic":{"type":"api","key":"k"}}"#, false),
            (r#"{"opencode":{"type":"api"}}"#, false),
            ("not json", false),
        ] {
            std::fs::write(&file, saved).unwrap();
            assert_eq!(with("", ""), counts, "{saved}");
        }
    }

    #[test]
    fn a_missing_sign_in_is_only_supposed_without_a_model_or_a_usable_login() {
        let other = json!({ "anthropic": { "type": "api", "key": "k" } });
        assert!(may_lack_sign_in("", &json!({})));
        assert!(!may_lack_sign_in("anthropic/claude-sonnet-5-6", &json!({})));
        assert!(!may_lack_sign_in("opencode/big-pickle", &json!({})));
        assert!(!may_lack_sign_in("", &other));
        for unusable in [
            json!({ "anthropic": { "type": "api" } }),
            json!({ "anthropic": { "type": "api", "key": "" } }),
            json!({ "openai": { "type": "oauth" } }),
            json!({ "openai": "k" }),
        ] {
            assert!(may_lack_sign_in("", &unusable), "{unusable}");
        }
        let account = json!({ "openai": { "type": "oauth", "refresh": "r" } });
        assert!(!may_lack_sign_in("", &account));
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

        assert_eq!(
            settings["disabled_providers"],
            json!(turned_off(
                "gem-1",
                has_own_key(&saved_logins(|name| std::env::var(name).ok()))
            ))
        );
        assert_eq!(launch.unset, ["OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR"]);
        let own = dir.path().join("opencode");
        assert_eq!(env["PWD"], own.join("work").display().to_string());
        assert_eq!(launch.cwd, Some(own.join("work")));
        assert_eq!(
            env["OPENCODE_TEST_HOME"],
            own.join("home").display().to_string()
        );
        assert!(own.join("home").is_dir());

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
