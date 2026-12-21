use crate::agents::Agent;
use crate::shell::quote;
use serde_json::{json, Value};

const MAX: usize = 256 * 1024;
const LABEL_MAX: usize = 80;
// Not under XDG_CACHE_HOME: the hook runs in the session's shell and the reader over ssh, where
// that variable can differ.
const FOLDER: &str = "$HOME/.cache/yardbell/turns";

// What an agent itself reported when its last turn ended. Its screen looks the same when it is
// finished as when it only waits for a command it left running.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turn {
    pub text: String,
    pub running: Vec<String>,
    pub resumes: bool,
}

impl Turn {
    pub fn paused(&self) -> bool {
        self.resumes || !self.running.is_empty()
    }

    pub fn waits_for(&self) -> Vec<String> {
        let wakes = self.resumes.then(|| "its next scheduled run".to_string());
        self.running.iter().cloned().chain(wakes).collect()
    }
}

fn in_session(then: &str) -> String {
    format!(
        "[ -n \"$TMUX_PANE\" ] || exit 0; \
         n=$(tmux display -p -t \"$TMUX_PANE\" '#{{session_name}}' 2>/dev/null); \
         [ -n \"$n\" ] || exit 0; d=\"{FOLDER}\"; {then}; exit 0"
    )
}

fn save(message: &str) -> String {
    format!(
        "umask 077; mkdir -p \"$d\" && {message} >\"$d/$n.$$\" && mv -f \"$d/$n.$$\" \"$d/$n.json\""
    )
}

fn hook(then: &str) -> Value {
    json!([{ "hooks": [{ "type": "command", "command": in_session(then), "timeout": 10 }] }])
}

// Codex also tells about its helpers, such as the one that names the session. Only the person's
// own session has a file that says it was started from the terminal.
fn codex_script() -> String {
    let own = r#"t=${1#*\"thread-id\":\"}; t=${t%%\"*}; case $t in ''|*[!0-9a-f-]*) exit 0;; esac; s=$(find "${CODEX_HOME:-$HOME/.codex}/sessions" -name "rollout-*-$t.jsonl" 2>/dev/null | head -n 1); [ -n "$s" ] && head -n 1 "$s" | grep -q '"source":"cli"' || exit 0"#;
    in_session(&format!("{own}; {}", save("printf %s \"$1\"")))
}

// Claude Code's own shell can read a profile that puts Homebrew or macOS's path helper in front of
// the merge fence again, so the fence goes first once more for each command.
const FENCE_FIRST: &str = "[ -n \"$YARDBELL_FENCE\" ] && [ -n \"$CLAUDE_ENV_FILE\" ] || exit 0; \
case $YARDBELL_FENCE in *\\'*) exit 0 ;; esac; \
printf \"export PATH='%s':\\\"\\$PATH\\\"\\n\" \"$YARDBELL_FENCE\" >>\"$CLAUDE_ENV_FILE\"; exit 0";

const MERGE_TOOLS: &str = "^mcp__.+__(merge_pull_request|merge_merge_request|accept_merge_request|enable_pull_request_auto_merge)$";

// The fence's own copy writes down what was asked, so the person gets a card. Without it the
// call is still refused.
fn refuse_merge_tool() -> String {
    format!(
        "[ -n \"$YARDBELL_FENCE\" ] || exit 0; \
         [ -x \"$YARDBELL_FENCE/merge-tool\" ] && exec \"$YARDBELL_FENCE/merge-tool\"; \
         echo {} >&2; exit 2",
        quote(crate::fence::REFUSED)
    )
}

fn plain_hook(command: &str) -> Value {
    json!([{ "hooks": [{ "type": "command", "command": command, "timeout": 10 }] }])
}

// Claude Code's hooks or Codex's notify program for this one session. A second --settings or
// notify would replace the one in the person's command, so such a command stays as it is.
pub fn flag(agent: &Agent) -> Option<String> {
    let sets = |option: &str| agent.command.contains(option);
    match agent.process_name().as_str() {
        "claude" if !sets("--settings") => {
            let settings = json!({ "hooks": {
                "Stop": hook(&save("cat")),
                "UserPromptSubmit": hook("rm -f \"$d/$n.json\""),
                "SessionStart": plain_hook(FENCE_FIRST),
                "PreToolUse": [{
                    "matcher": MERGE_TOOLS,
                    "hooks": [{ "type": "command", "command": refuse_merge_tool(), "timeout": 10 }],
                }],
            }});
            Some(format!("--settings {}", quote(&settings.to_string())))
        }
        "codex" if !sets("notify") => {
            let program = json!(["sh", "-c", codex_script(), "yardbell"]);
            Some(format!("-c {}", quote(&format!("notify={program}"))))
        }
        _ => None,
    }
}

// The command that starts an agent, as one word for the shell that runs tmux. Codex has room for
// one notify program, and only its own machine knows whether the person set one.
pub fn start_word(agent: &Agent, run: &str) -> String {
    match flag(agent) {
        Some(flag) if agent.process_name() == "codex" => format!(
            "\"$(printf %s {}; \
             grep -qs '^[[:space:]]*notify[[:space:]]*=' \"${{CODEX_HOME:-$HOME/.codex}}/config.toml\" \
             || printf %s {})\"",
            quote(run),
            quote(&format!(" {flag}"))
        ),
        Some(flag) => quote(&format!("{run} {flag}")),
        None => quote(run),
    }
}

// One byte over the limit comes back, so a file that is too long does not parse.
pub fn read_command(name: &str) -> String {
    format!(
        "f=\"{FOLDER}\"/{}; [ -f \"$f\" ] && [ ! -L \"$f\" ] && head -c {} -- \"$f\"; true",
        quote(&format!("{name}.json")),
        MAX + 1
    )
}

// Runs where a session is about to start, with its name in $n, so a turn left by an earlier
// session of that name is never taken for the new one's.
pub fn clear_script() -> String {
    format!(
        "rm -f \"{FOLDER}/$n.json\"; \
         [ ! -d \"{FOLDER}\" ] || find \"{FOLDER}\" -type f -mtime +30 -exec rm -f '{{}}' + 2>/dev/null"
    )
}

pub fn parse(out: &str) -> Option<Turn> {
    if out.len() > MAX {
        return None;
    }
    let said: Value = serde_json::from_str(out.trim()).ok()?;
    if said["type"] == "agent-turn-complete" {
        return Some(Turn {
            text: said["last-assistant-message"].as_str()?.to_string(),
            ..Turn::default()
        });
    }
    if said["hook_event_name"] != "Stop" {
        return None;
    }
    Some(Turn {
        text: said["last_assistant_message"].as_str()?.to_string(),
        running: said["background_tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| !over(t["status"].as_str().unwrap_or_default()))
            .map(label)
            .collect(),
        resumes: said["session_crons"]
            .as_array()
            .is_some_and(|c| !c.is_empty()),
    })
}

fn over(status: &str) -> bool {
    matches!(
        status,
        "completed" | "failed" | "killed" | "stopped" | "cancelled"
    )
}

fn label(task: &Value) -> String {
    ["command", "description", "type"]
        .iter()
        .filter_map(|key| task[*key].as_str())
        .filter_map(|text| text.lines().map(str::trim).find(|l| !l.is_empty()))
        .map(|line| line.chars().take(LABEL_MAX).collect())
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::Write;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    fn agent(name: &str, command: &str) -> Agent {
        Agent {
            command: command.into(),
            ..crate::agents::builtin()
                .into_iter()
                .find(|a| a.name == name)
                .unwrap()
        }
    }

    // Only answers for the pane the agent runs in, the way tmux does.
    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let tmux = home.path().join("tmux");
        std::fs::write(
            &tmux,
            "#!/bin/sh\n[ \"$*\" = \"display -p -t %7 #{session_name}\" ] && echo hp-app\n",
        )
        .unwrap();
        std::fs::set_permissions(&tmux, std::fs::Permissions::from_mode(0o755)).unwrap();
        home
    }

    fn sh(home: &Path, pane: Option<&str>, script: &str, input: &str) -> String {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script])
            .env_clear()
            .env("HOME", home)
            .env("PATH", format!("{}:/usr/bin:/bin", home.display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(pane) = pane {
            cmd.env("TMUX_PANE", pane);
        }
        let mut child = cmd.spawn().unwrap();
        // A hook that exits without reading closes the pipe, which is fine.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{script}: {out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{script}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn settings() -> Value {
        let flag = flag(&agent("claude", "claude")).expect("Claude Code gets the signal");
        let dir = tempfile::tempdir().unwrap();
        let json = sh(
            dir.path(),
            None,
            &format!("set -- {flag}; [ \"$1\" = --settings ] && printf %s \"$2\""),
            "",
        );
        serde_json::from_str(&json).unwrap()
    }

    fn hook(event: &str) -> String {
        let hook = &settings()["hooks"][event][0]["hooks"][0];
        assert_eq!(hook["type"], "command");
        hook["command"].as_str().unwrap().to_string()
    }

    fn stop(text: &str) -> String {
        json!({
            "hook_event_name": "Stop",
            "last_assistant_message": text,
            "background_tasks": [],
            "session_crons": [],
        })
        .to_string()
    }

    fn file(home: &Path) -> PathBuf {
        home.join(".cache/yardbell/turns/hp-app.json")
    }

    fn read(home: &Path) -> Option<Turn> {
        parse(&sh(home, None, &read_command("hp-app"), ""))
    }

    #[test]
    fn the_hook_saves_what_the_agent_said_under_its_sessions_name() {
        let home = home();
        let said = "Done, it's \"fixed\".\n\nYARDBELL RESULT\nstatus: pass\nEND RESULT";
        let out = sh(home.path(), Some("%7"), &hook("Stop"), &stop(said));
        assert_eq!(out, "", "what a hook prints can reach the agent");
        assert_eq!(read(home.path()).unwrap().text, said);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file(home.path())), 0o600);
        assert_eq!(mode(file(home.path()).parent().unwrap()), 0o700);
        let saved = std::fs::read_dir(file(home.path()).parent().unwrap()).unwrap();
        assert_eq!(saved.count(), 1, "no half-written file stays");
    }

    #[test]
    fn claude_keeps_the_block_first_in_its_own_shell() {
        let home = home();
        let env = home.path().join("claude-env");
        let start = hook("SessionStart");
        let script = format!(
            "export CLAUDE_ENV_FILE={f}; ( {start} ); [ -e {f} ] || echo nothing",
            f = quote(&env.display().to_string())
        );
        assert_eq!(sh(home.path(), Some("%7"), &script, "{}"), "nothing\n");
        let script = format!(
            "export CLAUDE_ENV_FILE={f} YARDBELL_FENCE='/h/.cache/yardbell/bin-1'; ( {start} ); \
             PATH=/opt/homebrew/bin:/usr/bin; . {f}; printf %s \"$PATH\"",
            f = quote(&env.display().to_string())
        );
        assert_eq!(
            sh(home.path(), Some("%7"), &script, "{}"),
            "/h/.cache/yardbell/bin-1:/opt/homebrew/bin:/usr/bin"
        );
    }

    fn pre_tool_use() -> (regex::Regex, String) {
        let pre = &settings()["hooks"]["PreToolUse"][0];
        let matcher = regex::Regex::new(pre["matcher"].as_str().unwrap()).unwrap();
        (
            matcher,
            pre["hooks"][0]["command"].as_str().unwrap().to_string(),
        )
    }

    #[test]
    fn merge_tools_of_other_servers_are_refused() {
        let (matcher, command) = pre_tool_use();
        for tool in [
            "mcp__github__merge_pull_request",
            "mcp__plugin_github_github__merge_pull_request",
            "mcp__gitlab__merge_merge_request",
            "mcp__gitlab__accept_merge_request",
            "mcp__github__enable_pull_request_auto_merge",
        ] {
            assert!(matcher.is_match(tool), "{tool}");
        }
        for tool in [
            "Bash",
            "mcp__github__list_pull_requests",
            "mcp__github__merge_pull_request_status",
            "merge_pull_request",
        ] {
            assert!(!matcher.is_match(tool), "{tool}");
        }

        let home = home();
        let install = Command::new("sh")
            .args(["-c", &crate::fence::install_script()])
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = install
            .stdin
            .as_ref()
            .unwrap()
            .write_all(crate::fence::SCRIPT.as_bytes());
        let fence = String::from_utf8(install.wait_with_output().unwrap().stdout).unwrap();
        let call = json!({
            "tool_name": "mcp__github__merge_pull_request",
            "tool_input": { "owner": "octo", "repo": "app", "pullNumber": 12, "merge_method": "squash" },
        })
        .to_string();
        let refused = "Yardbell: agents do not merge. The person was asked to merge it, so stop here and say that it is ready.\n";
        let run = |fence: Option<&str>| {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", &command])
                .env_clear()
                .env("HOME", home.path())
                .env("PATH", format!("{}:/usr/bin:/bin", home.path().display()))
                .env("TMUX_PANE", "%7")
                .current_dir(home.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if let Some(fence) = fence {
                cmd.env("YARDBELL_FENCE", fence);
            }
            let mut child = cmd.spawn().unwrap();
            let _ = child.stdin.take().unwrap().write_all(call.as_bytes());
            child.wait_with_output().unwrap()
        };
        let out = run(None);
        assert_eq!(
            (out.status.code(), out.stderr.len()),
            (Some(0), 0),
            "{out:?}"
        );
        let out = run(Some(fence.trim()));
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), refused);
        let asked =
            std::fs::read_to_string(home.path().join(".cache/yardbell/merges/hp-app")).unwrap();
        let asked = crate::fence::parse(&asked).unwrap();
        assert_eq!(
            (asked.what.as_str(), asked.repo.as_str()),
            ("12", "octo/app")
        );
        let out = run(Some("/gone/bin-1"));
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), refused);
    }

    #[test]
    fn a_new_prompt_clears_the_last_turn() {
        let home = home();
        sh(home.path(), Some("%7"), &hook("Stop"), &stop("Done."));
        let out = sh(
            home.path(),
            Some("%7"),
            &hook("UserPromptSubmit"),
            "{\"prompt\":\"more\"}",
        );
        assert_eq!(out, "");
        assert_eq!(read(home.path()), None);
        assert!(!file(home.path()).exists());
    }

    #[test]
    fn an_agent_outside_tmux_saves_nothing() {
        let home = home();
        for pane in [None, Some("%9")] {
            sh(home.path(), pane, &hook("Stop"), &stop("Done."));
            sh(home.path(), pane, &hook("UserPromptSubmit"), "{}");
        }
        assert!(!home.path().join(".cache").exists());
    }

    #[test]
    fn a_link_or_a_file_that_is_too_long_is_not_read() {
        let home = home();
        sh(home.path(), Some("%7"), &hook("Stop"), &stop("Done."));
        let long = stop(&"x".repeat(MAX));
        std::fs::write(file(home.path()), long).unwrap();
        assert_eq!(read(home.path()), None);
        let elsewhere = home.path().join("other.json");
        std::fs::write(&elsewhere, stop("Not its own.")).unwrap();
        std::fs::remove_file(file(home.path())).unwrap();
        symlink(&elsewhere, file(home.path())).unwrap();
        assert_eq!(read(home.path()), None);
    }

    #[test]
    fn a_new_session_starts_without_the_last_ones_turn() {
        let home = home();
        sh(home.path(), Some("%7"), &hook("Stop"), &stop("Done."));
        sh(
            home.path(),
            None,
            &format!("n=hp-app; {}", clear_script()),
            "",
        );
        assert_eq!(read(home.path()), None);
        let empty = tempfile::tempdir().unwrap();
        sh(
            empty.path(),
            None,
            &format!("n=hp-app; {}", clear_script()),
            "",
        );
    }

    const OWN: &str = "01a28f05-2ed1-7e20-942e-a7a130e2af0c";
    const HELPER: &str = "01a28f05-4c18-7a53-9b0f-3ad1e4f7606b";

    // Runs the program Codex is told to notify, with what Codex gives it when a turn ends.
    fn notify(home: &Path, pane: Option<&str>, thread: &str, text: &str) -> String {
        let flag = flag(&agent("codex", "codex")).expect("Codex gets the signal");
        let script = format!("set -- {flag}; [ \"$1\" = -c ] && printf %s \"$2\"");
        let setting = sh(home, None, &script, "");
        let program: Vec<String> =
            serde_json::from_str(setting.strip_prefix("notify=").unwrap()).unwrap();
        let message = json!({
            "type": "agent-turn-complete",
            "thread-id": thread,
            "turn-id": "01a28f05-2faf-7282-b641-5812c74ae34c",
            "cwd": "/r/app",
            "client": "codex-tui",
            "input-messages": ["Fix the redirect."],
            "last-assistant-message": text,
        });
        let words: Vec<String> = program.iter().map(|w| quote(w)).collect();
        let run = format!("{} {}", words.join(" "), quote(&message.to_string()));
        sh(home, pane, &run, "")
    }

    fn codex_session(home: &Path, thread: &str, source: Value) {
        let day = home.join(".codex/sessions/2026/12/19");
        std::fs::create_dir_all(&day).unwrap();
        let meta = json!({ "type": "session_meta", "payload": { "id": thread, "source": source } });
        let file = day.join(format!("rollout-2026-12-19T18-56-51-{thread}.jsonl"));
        std::fs::write(file, format!("{meta}\n{{\"type\":\"event_msg\"}}\n")).unwrap();
    }

    #[test]
    fn codex_reports_the_last_answer_of_its_session() {
        let home = home();
        codex_session(home.path(), OWN, json!("cli"));
        let said = "It's `done` for $5.\n\nYARDBELL RESULT\nstatus: done\nEND RESULT";
        assert_eq!(notify(home.path(), Some("%7"), OWN, said), "");
        let turn = read(home.path()).unwrap();
        assert_eq!((turn.text.as_str(), turn.paused()), (said, false));
        let mode = std::fs::metadata(file(home.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        notify(home.path(), None, OWN, "Outside tmux.");
        assert_eq!(read(home.path()).unwrap().text, said);
    }

    #[test]
    fn what_codex_asks_a_helper_is_not_its_answer() {
        let home = home();
        codex_session(home.path(), OWN, json!("cli"));
        notify(home.path(), Some("%7"), OWN, "Done.");
        notify(
            home.path(),
            Some("%7"),
            HELPER,
            "{\"title\":\"Fix the redirect\"}",
        );
        assert_eq!(read(home.path()).unwrap().text, "Done.");
        codex_session(home.path(), HELPER, json!({ "subagent": "review" }));
        notify(home.path(), Some("%7"), HELPER, "I read the docs.");
        notify(home.path(), Some("%7"), "*", "No thread of its own.");
        assert_eq!(read(home.path()).unwrap().text, "Done.");
    }

    #[test]
    fn a_notify_program_the_person_set_is_kept() {
        let home = home();
        let codex = agent("codex", "codex");
        let run = "codex 'it'\\''s a task'";
        let starts = || {
            let word = start_word(&codex, run);
            sh(home.path(), None, &format!("printf %s {word}"), "")
        };
        let with = format!("{run} {}", flag(&codex).expect("Codex gets the signal"));
        assert_eq!(starts(), with);
        let config = home.path().join(".codex/config.toml");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, "# notify = []\n[tui]\nnotifications = true\n").unwrap();
        assert_eq!(starts(), with);
        std::fs::write(&config, "model = \"x\"\nnotify = [\"mine\"]\n").unwrap();
        assert_eq!(starts(), run);
    }

    #[test]
    fn only_agents_without_such_a_setting_of_their_own_get_the_signal() {
        assert!(flag(&agent("claude", "/opt/claude --model opus")).is_some());
        assert!(flag(&agent("codex", "/opt/codex --full-auto")).is_some());
        for (name, command) in [
            ("claude", "claude --settings mine.json"),
            ("claude", "claude --settings=mine.json"),
            ("codex", "codex -c 'notify=[\"mine\"]'"),
            ("gemini", "gemini"),
        ] {
            assert_eq!(flag(&agent(name, command)), None, "{command}");
        }
    }

    #[test]
    fn a_turn_tells_what_still_runs() {
        let turn = |tasks: Value, crons: Value| {
            parse(
                &json!({
                    "hook_event_name": "Stop",
                    "last_assistant_message": "Waiting for the tests.",
                    "background_tasks": tasks,
                    "session_crons": crons,
                })
                .to_string(),
            )
            .unwrap()
        };
        let waits = turn(
            json!([
                { "type": "shell", "status": "running", "description": "Run the tests", "command": "cargo test\n--all" },
                { "type": "subagent", "status": "running", "description": "Read the docs" },
                { "type": "shell", "status": "completed", "command": "ls" },
            ]),
            json!([]),
        );
        assert_eq!(waits.running, vec!["cargo test", "Read the docs"]);
        assert!(waits.paused());
        assert!(!turn(json!([]), json!([])).paused());
        let wakes = turn(json!([]), json!([{ "id": "c-1", "schedule": "0 9 * * *" }]));
        assert!(wakes.resumes && wakes.paused(), "it goes on by itself");
    }

    #[test]
    fn anything_but_the_end_of_a_turn_is_no_turn() {
        for text in [
            "",
            "{",
            "null",
            "{\"hook_event_name\":\"SubagentStop\",\"last_assistant_message\":\"x\"}",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        let older = parse("{\"hook_event_name\":\"Stop\"}");
        assert_eq!(older, None, "a version that does not say what was answered");
    }

    #[test]
    fn an_agent_that_wakes_itself_waits_for_its_next_run() {
        let turn = Turn {
            running: vec!["cargo test".into()],
            resumes: true,
            ..Turn::default()
        };
        assert_eq!(turn.waits_for(), ["cargo test", "its next scheduled run"]);
        assert!(Turn::default().waits_for().is_empty());
    }
}
