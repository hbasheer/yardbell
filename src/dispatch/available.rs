use super::Dispatch;
use crate::agents::Agent;
use crate::config::RunsOn;
use crate::sessions::installed_script;
use crate::shell::{login_shell, Duration};
use serde_json::{json, Value};

impl Dispatch {
    // The agents Dispatch can run on, each with what keeps it from answering on this machine, and
    // the other agents installed here, which it cannot run on.
    pub async fn agents(&self, known: &[Agent]) -> Value {
        let label = |runs_on: RunsOn| {
            known
                .iter()
                .find(|a| a.name == runs_on.name())
                .map(Agent::display)
                .unwrap_or_else(|| runs_on.label().to_string())
        };
        let [claude, codex, gemini, opencode] = RunsOn::ALL;
        let (claude, codex, gemini, opencode, others) = tokio::join!(
            self.agent(claude),
            self.agent(codex),
            self.agent(gemini),
            self.agent(opencode),
            self.others(known),
        );
        let agents: Vec<Value> = RunsOn::ALL
            .into_iter()
            .zip([claude, codex, gemini, opencode])
            .map(|(runs_on, found)| {
                json!({
                    "name": runs_on.name(),
                    "label": label(runs_on),
                    "ready": found.is_ok(),
                    "problem": found.err(),
                })
            })
            .collect();
        json!({ "agents": agents, "others": others })
    }

    async fn others(&self, known: &[Agent]) -> Vec<Value> {
        let others: Vec<Agent> = known
            .iter()
            .filter(|a| RunsOn::ALL.iter().all(|r| r.name() != a.name))
            .cloned()
            .collect();
        let script = login_shell(&installed_script(&others));
        let out = self
            .runner
            .run(
                vec!["sh".into(), "-c".into(), script],
                None,
                Duration::from_secs(10),
            )
            .await;
        let found: Vec<&str> = out
            .stdout
            .lines()
            .filter_map(|line| line.trim().strip_prefix("agent "))
            .collect();
        others
            .iter()
            .filter(|a| found.contains(&a.name.as_str()))
            .map(|a| json!({ "name": a.name, "label": a.display() }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::tests::fake_argv;
    use crate::shell::Output;
    use crate::testing::FakeRunner;
    use std::sync::Arc;

    fn known() -> Vec<Agent> {
        crate::agents::builtin()
    }

    fn of<'a>(found: &'a Value, name: &str) -> &'a Value {
        let agents = found["agents"].as_array().unwrap();
        agents.iter().find(|a| a["name"] == name).unwrap()
    }

    #[tokio::test]
    async fn each_agent_says_whether_it_can_answer_here() {
        let dir = tempfile::tempdir().unwrap();
        let prints = |name: &str, version: &str| {
            fake_argv(dir.path(), name, "/bin/sh", &format!("echo {version}"))
        };
        let runner = Arc::new(FakeRunner::default());
        runner.stub("agent freebuff", Output::ok_with("agent freebuff\n"));
        let dispatch = Dispatch::new(runner, dir.path().join("dispatch"))
            .with_command(prints("claude", "2.1.319"))
            .with_agent(RunsOn::Codex, prints("codex", "codex-cli 0.150.0"))
            .with_agent(RunsOn::Gemini, prints("gemini", "0.61.0"));
        let found = dispatch.agents(&known()).await;
        assert_eq!(
            *of(&found, "claude"),
            json!({ "name": "claude", "label": "Claude Code", "ready": true, "problem": null })
        );
        assert_eq!(of(&found, "gemini")["ready"], true);
        assert_eq!(of(&found, "codex")["ready"], false);
        assert_eq!(
            of(&found, "codex")["problem"],
            "Dispatch needs Codex 0.165.0 or newer, and this machine has 0.150.0. Update Codex, then send the message again"
        );
        assert_eq!(of(&found, "opencode")["ready"], false);
        assert_eq!(
            of(&found, "opencode")["problem"],
            "opencode is not installed on this machine, Dispatch needs it"
        );
        assert_eq!(
            found["others"],
            json!([{ "name": "freebuff", "label": "Freebuff" }]),
            "an installed agent Dispatch cannot run on is named apart"
        );
    }

    #[tokio::test]
    async fn an_agent_removed_since_is_no_longer_ready() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, "").unwrap();
        let runner = Arc::new(FakeRunner::default());
        runner.stub(
            "command -v claude",
            Output::ok_with(&format!("{}\n", program.display())),
        );
        let dispatch = Dispatch::new(runner.clone(), dir.path().join("dispatch"));
        assert_eq!(
            of(&dispatch.agents(&known()).await, "claude")["ready"],
            true
        );
        std::fs::remove_file(&program).unwrap();
        runner.restub("command -v claude", Output::failed(1, ""));
        assert_eq!(
            of(&dispatch.agents(&known()).await, "claude")["problem"],
            "Claude Code is not installed on this machine, Dispatch needs it"
        );
    }
}
