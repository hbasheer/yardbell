use crate::config::Config;
use crate::pipeline::record::Run;
use crate::state::SessionView;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Human,
    Ai,
}

impl Mode {
    pub fn is_human(&self) -> bool {
        *self == Mode::Human
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Driver {
    Ai,
    You,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hand {
    pub driver: Driver,
    pub since: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
}

pub const LINE_MAX: usize = 500;

pub fn session_key(machine: &str, name: &str) -> String {
    format!("session:{machine}:{name}")
}

pub fn run_key(id: &str) -> String {
    format!("run:{id}")
}

// A session that works for an active run is the run's, so handing over either hands over both.
pub fn key_for(machine: &str, name: &str, runs: &[Run]) -> String {
    runs.iter()
        .filter(|r| r.state.active())
        .find(|r| {
            r.steps
                .values()
                .any(|st| st.machine == machine && st.session == name)
        })
        .map_or_else(|| session_key(machine, name), |r| run_key(&r.id))
}

pub fn driver(mode: Mode, hand: Option<&Hand>) -> Option<Driver> {
    match mode {
        Mode::Human => None,
        Mode::Ai => Some(hand.map_or(Driver::Ai, |h| h.driver)),
    }
}

pub struct Hands {
    file: PathBuf,
    all: Mutex<BTreeMap<String, Hand>>,
}

impl Hands {
    pub fn load(file: PathBuf) -> Hands {
        let all = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Hands {
            file,
            all: Mutex::new(all),
        }
    }

    pub fn get(&self, key: &str) -> Option<Hand> {
        self.all.lock().expect("hands lock").get(key).cloned()
    }
}

fn name_of(s: &SessionView) -> &str {
    s.tmux.as_deref().unwrap_or(&s.id)
}

pub fn session_driver(
    cfg: &Config,
    hands: &Hands,
    s: &SessionView,
    runs: &[Run],
) -> Option<Driver> {
    let project = crate::projects::of_session(&cfg.projects.added, s)?;
    let hand = hands.get(&key_for(&s.machine, name_of(s), runs));
    driver(project.mode, hand.as_ref())
}

// Where a run works: its current step's folder, else any step's, else where it was placed.
fn run_place(run: &Run) -> Option<(&str, &str)> {
    fn at(st: &crate::pipeline::record::StepState) -> Option<(&str, &str)> {
        (!st.machine.is_empty() && st.path.starts_with('/'))
            .then_some((st.machine.as_str(), st.path.as_str()))
    }
    run.steps
        .get(&run.step)
        .and_then(at)
        .or_else(|| run.steps.values().find_map(at))
        .or_else(|| {
            (!run.place.machine.is_empty() && run.place.path.starts_with('/'))
                .then_some((run.place.machine.as_str(), run.place.path.as_str()))
        })
}

pub fn run_driver(cfg: &Config, hands: &Hands, run: &Run) -> Option<Driver> {
    let (machine, path) = run_place(run)?;
    let project = crate::projects::owner(&cfg.projects.added, machine, path)?;
    driver(project.mode, hands.get(&run_key(&run.id)).as_ref())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotNow {
    Human,
    Yours,
    Paused,
    Stopped,
}

pub fn may_decide(driver: Option<Driver>, paused: bool, stopped: bool) -> Result<(), NotNow> {
    if stopped {
        return Err(NotNow::Stopped);
    }
    if paused {
        return Err(NotNow::Paused);
    }
    match driver {
        None => Err(NotNow::Human),
        Some(Driver::You) => Err(NotNow::Yours),
        Some(Driver::Ai) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::pipeline::record::{Run, RunState, StepState};
    use crate::state::SessionView;

    fn cfg(projects: &[(&str, Mode)]) -> Config {
        let mut cfg: Config =
            serde_yaml::from_str("machines:\n  - name: hp\n    local: true\n    root: /r\n")
                .unwrap();
        for (path, mode) in projects {
            cfg.projects.add("hp", path);
            cfg.projects
                .set_mode(&crate::projects::id_of("hp", path), *mode)
                .unwrap();
        }
        cfg
    }

    fn session(name: &str, cwd: &str) -> SessionView {
        serde_json::from_value(serde_json::json!({
            "id": format!("hp:{name}"),
            "machine": "hp",
            "agent": "claude",
            "pid": 1,
            "folder": cwd,
            "ticket": "-",
            "branch": "main",
            "activity": "idle",
            "attachable": true,
            "tmux": name,
            "stale": false,
            "ports": [],
            "cwd": cwd,
        }))
        .unwrap()
    }

    fn run(id: &str, state: RunState, session: &str, path: &str) -> Run {
        let mut run = Run {
            id: id.into(),
            state,
            step: "build".into(),
            ..Run::default()
        };
        run.steps.insert(
            "build".into(),
            StepState {
                session: session.into(),
                machine: "hp".into(),
                path: path.into(),
                ..StepState::default()
            },
        );
        run
    }

    fn hands() -> (tempfile::TempDir, Hands) {
        let dir = tempfile::tempdir().unwrap();
        let hands = Hands::load(dir.path().join("agent_mode.json"));
        (dir, hands)
    }

    fn yours(hands: &Hands, key: &str) {
        let mut all = hands.all.lock().unwrap();
        all.insert(
            key.to_string(),
            Hand {
                driver: Driver::You,
                since: "2026-12-21T10:00:00+03:00".into(),
                line: String::new(),
            },
        );
    }

    #[test]
    fn an_ai_project_drives_its_sessions_unless_a_hand_says_you() {
        let cfg = cfg(&[("/r/web", Mode::Ai), ("/r/app", Mode::Human)]);
        let (_dir, hands) = hands();
        let web = session("hp-web", "/r/web");
        let app = session("hp-app", "/r/app");
        assert_eq!(session_driver(&cfg, &hands, &web, &[]), Some(Driver::Ai));
        assert_eq!(session_driver(&cfg, &hands, &app, &[]), None);
        yours(&hands, "session:hp:hp-web");
        assert_eq!(session_driver(&cfg, &hands, &web, &[]), Some(Driver::You));
        yours(&hands, "session:hp:hp-app");
        assert_eq!(
            session_driver(&cfg, &hands, &app, &[]),
            None,
            "a hand means nothing in a Human project"
        );
        assert_eq!(driver(Mode::Human, None), None);
        assert_eq!(driver(Mode::Ai, None), Some(Driver::Ai));
    }

    #[test]
    fn a_session_in_a_run_follows_the_run() {
        let active = run("r1", RunState::Running, "hp-web", "/r/web");
        let done = run("r2", RunState::Done, "hp-old", "/r/web");
        let runs = [active.clone(), done];
        assert_eq!(key_for("hp", "hp-web", &runs), "run:r1");
        assert_eq!(key_for("hp", "hp-old", &runs), "session:hp:hp-old");
        assert_eq!(key_for("mini", "hp-web", &runs), "session:mini:hp-web");
        assert_eq!(session_key("hp", "hp-app"), "session:hp:hp-app");
        assert_eq!(run_key("r1"), "run:r1");

        let cfg = cfg(&[("/r/web", Mode::Ai)]);
        let (_dir, hands) = hands();
        yours(&hands, "run:r1");
        let web = session("hp-web", "/r/web");
        assert_eq!(session_driver(&cfg, &hands, &web, &runs), Some(Driver::You));
        assert_eq!(run_driver(&cfg, &hands, &active), Some(Driver::You));
        let elsewhere = run("r3", RunState::Running, "hp-x", "/r/other");
        assert_eq!(run_driver(&cfg, &hands, &elsewhere), None);
    }

    #[test]
    fn the_deepest_project_and_its_worktrees_decide() {
        let cfg = cfg(&[("/r/web", Mode::Ai), ("/r/web/docs", Mode::Human)]);
        let (_dir, hands) = hands();
        let at = |cwd: &str| session_driver(&cfg, &hands, &session("s", cwd), &[]);
        assert_eq!(at("/r/web"), Some(Driver::Ai));
        assert_eq!(at("/r/web/src"), Some(Driver::Ai));
        assert_eq!(at("/r/web/docs"), None);
        assert_eq!(at("/r/web/docs/guide"), None);
        assert_eq!(at("/r/web-worktrees/eng-1"), Some(Driver::Ai));
    }

    #[test]
    fn a_session_outside_any_project_has_no_driver() {
        let cfg = cfg(&[("/r/web", Mode::Ai)]);
        let (_dir, hands) = hands();
        assert_eq!(
            session_driver(&cfg, &hands, &session("hp-x", "/r/website"), &[]),
            None
        );
        assert_eq!(
            session_driver(&cfg, &hands, &session("hp-x", "/srv/other"), &[]),
            None
        );
    }

    #[test]
    fn may_decide_says_why_not() {
        assert_eq!(may_decide(Some(Driver::Ai), false, false), Ok(()));
        assert_eq!(may_decide(None, false, false), Err(NotNow::Human));
        assert_eq!(
            may_decide(Some(Driver::You), false, false),
            Err(NotNow::Yours)
        );
        assert_eq!(
            may_decide(Some(Driver::Ai), true, false),
            Err(NotNow::Paused)
        );
        assert_eq!(
            may_decide(Some(Driver::Ai), true, true),
            Err(NotNow::Stopped)
        );
        assert_eq!(may_decide(None, true, true), Err(NotNow::Stopped));
        assert_eq!(
            may_decide(Some(Driver::You), true, false),
            Err(NotNow::Paused)
        );
    }

    #[test]
    fn an_unreadable_hands_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent_mode.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Hands::load(path).get("session:hp:hp-web"), None);
    }
}
