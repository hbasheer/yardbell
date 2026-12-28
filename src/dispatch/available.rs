use super::ways::{self, How};
use super::Dispatch;
use crate::agents::Agent;
use crate::config::{DispatchSettings, RunsOn};
use crate::sessions::installed_script;
use crate::shell::{login_shell, Duration};
use serde_json::{json, Value};
use std::collections::HashSet;

impl Dispatch {
    // The agents installed on this machine that Dispatch can run on, the one in the settings even
    // when it is gone, and the installed ones it cannot run on, each with the reason.
    pub async fn agents(
        &self,
        known: &[Agent],
        settings: &DispatchSettings,
    ) -> Result<Value, String> {
        let installed = self.installed(known).await?;
        let here = |a: &&Agent| installed.contains(&a.name);
        let looked = known.iter().filter(here).filter_map(|a| {
            let runs_on = RunsOn::named(&a.name)?;
            can_run(a).then(|| self.one(a, runs_on, settings))
        });
        let mut agents = futures::future::join_all(looked).await;
        let others: Vec<Value> = known
            .iter()
            .filter(here)
            .filter(|a| !can_run(a))
            .map(|a| {
                let custom = crate::agents::builtin_label(&a.name).is_none();
                json!({ "name": a.name, "label": a.display(), "reason": reason(a), "custom": custom })
            })
            .collect();
        let saved = settings.runs_on.name();
        if !agents.iter().any(|a| a["name"] == saved) {
            agents.push(match known.iter().find(|a| a.name == saved) {
                Some(a) if can_run(a) => {
                    let label = a.display();
                    let gone =
                        format!("{label} is not installed on this machine, Dispatch needs it");
                    entry(a, settings.runs_on, settings, false, Some(gone))
                }
                Some(a) => {
                    let why = format!("Dispatch cannot run on {}: {}", a.display(), reason(a));
                    entry(
                        a,
                        settings.runs_on,
                        settings,
                        installed.contains(saved),
                        Some(why),
                    )
                }
                None => json!({
                    "name": saved,
                    "label": settings.runs_on.label(),
                    "installed": false,
                    "ready": false,
                    "problem": format!("{saved} is no longer one of your agents"),
                    "confirmed": false,
                    "on": false,
                }),
            });
        }
        Ok(json!({ "agents": agents, "others": others }))
    }

    async fn one(&self, a: &Agent, runs_on: RunsOn, settings: &DispatchSettings) -> Value {
        let problem = match ways::plan(runs_on, settings) {
            Ok(plan) => self.agent(runs_on, &plan).await.err(),
            Err(_) => Some(ways::not_turned_on(&a.display())),
        };
        entry(a, runs_on, settings, true, problem)
    }

    async fn installed(&self, known: &[Agent]) -> Result<HashSet<String>, String> {
        let looked: Vec<Agent> = known
            .iter()
            .map(|a| Agent {
                command: program(a),
                ..a.clone()
            })
            .collect();
        let script = login_shell(&installed_script(&looked));
        let argv = vec!["sh".into(), "-c".into(), script];
        let out = self.runner.run(argv, None, Duration::from_secs(10)).await;
        if out.timed_out {
            return Err("this machine did not say which agents it has within 10 seconds".into());
        }
        let found = out
            .stdout
            .lines()
            .filter_map(|l| l.trim().strip_prefix("agent "));
        let mut found: HashSet<String> = found.map(str::to_string).collect();
        let given = self.commands.lock().expect("dispatch lock");
        let there = |argv: &Vec<String>| std::path::Path::new(&argv[0]).exists();
        found.extend(
            looked
                .iter()
                .filter(|a| given.get(&a.command).is_some_and(there))
                .map(|a| a.name.clone()),
        );
        Ok(found)
    }
}

fn first_word(command: &str) -> String {
    let word = command.split_whitespace().next();
    word.unwrap_or_default().to_string()
}

// What has to be on the machine for Dispatch, which is not always what a session starts.
fn program(a: &Agent) -> String {
    match (&a.acp, ways::way(&a.name)) {
        (_, Some(w)) if matches!(w.how, How::Confirmed) => w.program.into(),
        (Some(own), _) => first_word(own),
        (None, Some(w)) if !w.program.is_empty() => w.program.into(),
        _ => first_word(&a.command),
    }
}

fn can_run(a: &Agent) -> bool {
    RunsOn::named(&a.name).is_some_and(|r| r.confirmed()) || ways::start_command(a).is_some()
}

fn reason(a: &Agent) -> &'static str {
    match ways::way(&a.name).map(|w| &w.how) {
        Some(How::No(why)) => why,
        _ => "it has no ACP start command. You can give it one in Settings, Agents",
    }
}

fn entry(
    a: &Agent,
    runs_on: RunsOn,
    settings: &DispatchSettings,
    installed: bool,
    problem: Option<String>,
) -> Value {
    let way = ways::way(&a.name).filter(|_| a.acp.is_none());
    json!({
        "name": a.name,
        "label": a.display(),
        "installed": installed,
        "ready": installed && problem.is_none(),
        "problem": problem,
        "confirmed": runs_on.confirmed(),
        "on": runs_on.confirmed() || settings.turned_on.contains_key(&a.name),
        "command": ways::start_command(a),
        "limits": way.map(|w| w.limits),
        "read": way.map(|w| w.read),
    })
}

// The names an app that asks no machine may offer: what is confirmed, what the person turned on
// and what is saved.
pub fn offered(settings: &DispatchSettings) -> Vec<&str> {
    let mut names: Vec<&str> = RunsOn::CONFIRMED.iter().map(|r| r.name()).collect();
    names.extend(settings.turned_on.keys().map(String::as_str));
    if !names.contains(&settings.runs_on.name()) {
        names.push(settings.runs_on.name());
    }
    names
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

    fn turned_on(names: &[&str]) -> DispatchSettings {
        let commands = names.iter().map(|name| {
            let agent = known().into_iter().find(|a| a.name == *name).unwrap();
            (name.to_string(), ways::start_command(&agent).unwrap())
        });
        DispatchSettings {
            turned_on: commands.collect(),
            ..DispatchSettings::default()
        }
    }

    fn names(list: &Value) -> Vec<&str> {
        let list = list.as_array().unwrap().iter();
        list.map(|a| a["name"].as_str().unwrap()).collect()
    }

    #[tokio::test]
    async fn only_installed_agents_are_offered_each_with_what_keeps_it_from_answering() {
        let dir = tempfile::tempdir().unwrap();
        let prints = |name: &str, version: &str| {
            fake_argv(dir.path(), name, "/bin/sh", &format!("echo {version}"))
        };
        let runner = Arc::new(FakeRunner::default());
        runner.stub(
            "agent freebuff",
            Output::ok_with("agent freebuff\nagent qwen\nagent kiro\nagent cline\n"),
        );
        let kiro = RunsOn::named("kiro").unwrap();
        let dispatch = Dispatch::new(runner, dir.path().join("dispatch"))
            .with_command(prints("claude", "2.1.319"))
            .with_agent(RunsOn::Codex, prints("codex", "codex-cli 0.150.0"))
            .with_agent(kiro, prints("kiro-cli", "kiro-cli 3.8.0"))
            .with_agent(RunsOn::named("cline").unwrap(), prints("cline", "3"));
        let settings = turned_on(&["kiro", "cline"]);
        let found = dispatch.agents(&known(), &settings).await.unwrap();
        assert_eq!(
            names(&found["agents"]),
            ["claude", "codex", "qwen", "kiro", "cline"]
        );
        assert_eq!(of(&found, "claude")["ready"], true);
        assert_eq!(of(&found, "claude")["confirmed"], true);
        assert_eq!(
            of(&found, "codex")["problem"],
            "Dispatch needs Codex 0.165.0 or newer, and this machine has 0.150.0. Update Codex, then send the message again"
        );
        let qwen = of(&found, "qwen");
        assert_eq!(
            (&qwen["ready"], &qwen["on"]),
            (&json!(false), &json!(false))
        );
        assert!(
            qwen["command"].as_str().unwrap().ends_with(" --acp"),
            "{qwen}"
        );
        assert!(of(&found, "kiro")["problem"]
            .as_str()
            .unwrap()
            .contains("3.9.0 or newer"));
        assert_eq!(of(&found, "cline")["ready"], true);
        assert_eq!(of(&found, "cline")["confirmed"], false);
        assert_eq!(
            found["others"],
            json!([{ "name": "freebuff", "label": "Freebuff", "reason": "it takes messages only on its own screen", "custom": false }]),
        );
    }

    #[tokio::test]
    async fn the_saved_agent_stays_in_the_list_when_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = Dispatch::new(Arc::new(FakeRunner::default()), dir.path().into());
        for (name, why) in [
            (
                "claude",
                "Claude Code is not installed on this machine, Dispatch needs it",
            ),
            (
                "qwen",
                "Qwen Code is not installed on this machine, Dispatch needs it",
            ),
            ("mine", "mine is no longer one of your agents"),
        ] {
            let settings = DispatchSettings {
                runs_on: RunsOn::named(name).unwrap(),
                ..DispatchSettings::default()
            };
            let found = dispatch.agents(&known(), &settings).await.unwrap();
            assert_eq!(names(&found["agents"]), [name]);
            assert_eq!(of(&found, name)["installed"], false);
            assert_eq!(of(&found, name)["problem"], why);
        }
    }

    #[tokio::test]
    async fn an_agent_of_ones_own_needs_an_acp_command() {
        let dir = tempfile::tempdir().unwrap();
        let runner = Arc::new(FakeRunner::default());
        runner.stub("agent mine", Output::ok_with("agent mine\n"));
        let dispatch = Dispatch::new(runner, dir.path().into());
        let mut mine = known().remove(0);
        (mine.name, mine.label) = ("mine".into(), Some("My agent".into()));
        let settings = DispatchSettings::default();
        let found = dispatch.agents(&[mine.clone()], &settings).await.unwrap();
        assert_eq!(names(&found["others"]), ["mine"]);
        mine.acp = Some("my-agent  --acp".into());
        let found = dispatch.agents(&[mine], &settings).await.unwrap();
        assert_eq!(of(&found, "mine")["command"], "my-agent --acp");
        assert_eq!(of(&found, "mine")["on"], false);
    }
}
