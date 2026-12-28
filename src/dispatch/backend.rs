mod claude;
pub(super) mod codex;
pub(super) mod gemini;
pub(super) mod lines;
mod opencode;

use crate::config::{DispatchSettings, RunsOn};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const RESULT_PREVIEW: usize = 4000;
pub(super) const TOOLS: [&str; 56] = [
    "save_connector",
    "list_machines",
    "list_sessions",
    "list_folders",
    "start_session",
    "read_session",
    "send_to_session",
    "stop_session",
    "review_session",
    "scan_folder",
    "draw_diagram",
    "list_diagrams",
    "read_diagram",
    "start_group",
    "remove_worktree",
    "integrate_branches",
    "push_branch",
    "merge_pull",
    "move_session",
    "remember",
    "read_settings",
    "list_conversations",
    "read_conversation",
    "list_tasks",
    "read_task",
    "list_pipelines",
    "read_pipeline",
    "list_runs",
    "read_run",
    "read_insights",
    "read_activity",
    "count_activity",
    "read_numbers",
    "list_pulls",
    "read_usage",
    "change_settings",
    "save_task",
    "run_trigger",
    "save_pipeline",
    "set_pipeline_enabled",
    "run_pipeline",
    "answer_run",
    "list_todos",
    "add_todo",
    "update_todo",
    "delete_todo",
    "list_integrations",
    "list_integration_tools",
    "read_integration",
    "call_tool",
    "ask_person",
    "hand_back",
    "read_answers",
    "deploy_steps",
    "add_deploy_step",
    "tick_deploy_step",
];

pub(super) struct TurnSpec<'a> {
    pub(super) prompt: &'a str,
    pub(super) system_prompt: &'a str,
    pub(super) settings: &'a DispatchSettings,
    pub(super) resume: Option<&'a str>,
    pub(super) dir: &'a Path,
    pub(super) port: u16,
    pub(super) conversation: &'a str,
    pub(super) token: &'a str,
    pub(super) mcp_config: Option<&'a Path>,
    // What an agent starts to reach Yardbell's tools without being told the token.
    pub(super) relay: &'a [String],
    pub(super) files: &'a [super::attachments::File],
}

pub(super) struct Launch {
    pub(super) argv: Vec<String>,
    pub(super) env: Vec<(String, String)>,
    pub(super) unset: &'static [&'static str],
    // Whether an error without a cause may come from a missing sign-in.
    pub(super) no_sign_in: bool,
    pub(super) stdin: Option<String>,
    // Where it runs, when that is not Dispatch's own folder.
    pub(super) cwd: Option<PathBuf>,
}

pub(super) trait Backend: Sync {
    fn label(&self) -> &'static str;
    fn binary(&self) -> &'static str;
    // The oldest version the flags, settings and output were checked against.
    fn min_version(&self) -> Option<[u64; 3]> {
        None
    }
    fn checked_major(&self) -> Option<u64> {
        None
    }
    // Why this machine's setup keeps the agent from running Dispatch within its limits.
    fn refusal(&self) -> Option<String> {
        None
    }
    fn sign_in_with(&self) -> &'static str {
        "Sign in to it there"
    }
    // Whether the agent stopped because nobody is signed in to it here, from how it exited.
    fn signed_out(&self, _code: Option<i32>, _stderr: &str) -> bool {
        false
    }
    // The text of an error that says nothing of its cause, which a missing sign-in also gives.
    fn unexplained<'a>(&self, _line: &'a Value) -> Option<&'a str> {
        None
    }
    fn takes_pictures(&self) -> bool {
        true
    }
    fn launch(&self, binary: Vec<String>, turn: &TurnSpec) -> Result<Launch, String>;
    fn session_of(&self, line: &Value) -> Option<String>;
    fn finished(&self, line: &Value) -> bool;
    fn usage_of(&self, line: &Value) -> Option<Value>;
    fn tokens_of(&self, line: &Value) -> Option<crate::pipeline::tokens::Tokens>;
    // Whether a resumed session keeps the system prompt it started with instead of taking the
    // one given with each turn.
    fn keeps_instructions(&self) -> bool;
    // Translates one line of the agent's output into chat events. The shared loop drops the
    // steps that the MCP server records itself.
    fn events_of(&self, line: &Value, tools: &mut HashMap<String, String>) -> Vec<Value>;
}

pub(super) fn of(runs_on: RunsOn) -> &'static dyn Backend {
    match runs_on {
        RunsOn::Claude => &claude::Claude,
        RunsOn::Codex => &codex::Codex,
        RunsOn::Gemini => &gemini::Gemini,
        RunsOn::Opencode => &opencode::Opencode,
        RunsOn::Other(_) => unreachable!("ways::plan names the backend of the others"),
    }
}

pub(super) fn check_version(backend: &dyn Backend, printed: &str) -> Result<(), String> {
    let Some(min) = backend.min_version() else {
        return Ok(());
    };
    check_oldest(
        backend.label(),
        backend.binary(),
        min,
        backend.checked_major(),
        printed,
    )
}

pub(super) fn check_oldest(
    label: &str,
    binary: &str,
    min: [u64; 3],
    checked_major: Option<u64>,
    printed: &str,
) -> Result<(), String> {
    let wanted = min.map(|n| n.to_string()).join(".");
    let found = printed.split_whitespace().last().unwrap_or_default();
    let parts: Vec<u64> = found
        .split('.')
        .map_while(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect();
    if parts.len() < 3 {
        return Err(format!(
            "Dispatch needs {label} {wanted} or newer, and cannot tell which version this machine has ({binary} --version printed {:?})",
            printed.trim()
        ));
    }
    if parts[..3] < min[..] {
        return Err(format!(
            "Dispatch needs {label} {wanted} or newer, and this machine has {found}. Update {label}, then send the message again"
        ));
    }
    if let Some(major) = checked_major.filter(|major| parts[0] > *major) {
        return Err(format!(
            "Dispatch works with {label} {major}, and this machine has {found}, which has not been checked to keep to Yardbell's tools"
        ));
    }
    Ok(())
}

pub(super) fn sign_in(backend: &dyn Backend) -> String {
    not_signed_in(backend.label(), backend.sign_in_with())
}

pub(super) fn not_signed_in(label: &str, how: &str) -> String {
    format!("{label} is not signed in on this machine. {how}, then send the message again")
}

// An agent runs on without a server it cannot reach, and only says so on stderr.
pub(super) fn unreachable(label: &str, stderr: &str) -> String {
    let said = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.to_lowercase().contains("mcp"))
        .map(|line| line.chars().take(300).collect::<String>());
    let base = format!(
        "{label} could not reach Yardbell's tools, so Dispatch could not act on this message"
    );
    match said {
        Some(said) => format!("{base}. {label} said: {said}"),
        None => base,
    }
}

pub(super) fn short(text: &str) -> String {
    if text.chars().count() <= RESULT_PREVIEW {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(RESULT_PREVIEW).collect();
    cut.push_str("\n…");
    cut
}

pub(super) fn tool_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub(super) fn assistant(text: &str) -> Option<Value> {
    (!text.trim().is_empty()).then(|| json!({ "role": "assistant", "text": text }))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn turn<'a>(
        dir: &'a Path,
        prompt: &'a str,
        files: &'a [super::super::attachments::File],
    ) -> TurnSpec<'a> {
        static SETTINGS: std::sync::LazyLock<DispatchSettings> =
            std::sync::LazyLock::new(|| DispatchSettings {
                gemini_model: "gem-1".into(),
                opencode_model: "gem-1".into(),
                ..DispatchSettings::default()
            });
        TurnSpec {
            prompt,
            system_prompt: "You are Dispatch {env:HOME}",
            settings: &SETTINGS,
            resume: Some("s1"),
            dir,
            port: 4000,
            conversation: "conv1",
            token: "tok-1",
            mcp_config: None,
            relay: &[],
            files,
        }
    }

    pub(super) fn launched(backend: &dyn Backend, turn: &TurnSpec) -> Launch {
        match backend.launch(Vec::new(), turn) {
            Ok(launch) => launch,
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn a_version_outside_the_checked_ones_is_refused() {
        let check = |runs_on, printed| check_version(of(runs_on), printed);
        assert_eq!(check(RunsOn::Claude, "whatever"), Ok(()));
        assert_eq!(check(RunsOn::Gemini, "0.61.0\n"), Ok(()));
        assert_eq!(
            check(RunsOn::Gemini, "0.60.9"),
            Err("Dispatch needs Gemini CLI 0.61.0 or newer, and this machine has 0.60.9. Update Gemini CLI, then send the message again".into())
        );
        assert_eq!(check(RunsOn::Opencode, "1.15.0"), Ok(()));
        assert!(check(RunsOn::Opencode, "1.14.40").is_err());
        assert_eq!(
            check(RunsOn::Opencode, "2.0.1"),
            Err("Dispatch works with opencode 1, and this machine has 2.0.1, which has not been checked to keep to Yardbell's tools".into())
        );
    }
}
