use crate::config::Config;
use crate::pipeline::record::Run;
use crate::projects::Added;
use crate::state::SessionView;
use chrono::{DateTime, Local};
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMode {
    #[serde(default, skip_serializing_if = "Mode::is_human")]
    pub everywhere: Mode,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub machines: BTreeMap<String, Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear_to: Option<String>,
    #[serde(default, skip_serializing_if = "Takes::is_default")]
    pub takes: Takes,
}

pub const AT_ONCE_MAX: u8 = 6;

fn todo_states() -> Vec<String> {
    vec!["Todo".to_string()]
}

fn two() -> u8 {
    2
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Takes {
    #[serde(default = "todo_states")]
    pub states: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::triggers::LinearFilter::is_empty"
    )]
    pub filter: crate::triggers::LinearFilter,
    #[serde(default = "two")]
    pub at_once: u8,
}

impl Default for Takes {
    fn default() -> Self {
        Takes {
            states: todo_states(),
            filter: Default::default(),
            at_once: two(),
        }
    }
}

impl Takes {
    pub fn is_default(&self) -> bool {
        *self == Takes::default()
    }

    pub fn in_state(&self, state: &str) -> bool {
        let state = state.trim();
        self.states
            .iter()
            .any(|s| s.trim().eq_ignore_ascii_case(state))
    }
}

impl AgentMode {
    pub fn is_default(&self) -> bool {
        *self == AgentMode::default()
    }
}

pub fn mode_at(cfg: &Config, machine: &str, path: Option<&str>) -> Mode {
    let chosen = path.and_then(|path| {
        let mut owners: Vec<&Added> = cfg
            .projects
            .added
            .iter()
            .filter(|a| a.machine == machine && crate::projects::holds(&a.path, path))
            .collect();
        owners.sort_by_key(|a| std::cmp::Reverse(a.path.len()));
        owners.into_iter().find_map(|a| a.mode)
    });
    chosen
        .or_else(|| cfg.agent_mode.machines.get(machine).copied())
        .unwrap_or(cfg.agent_mode.everywhere)
}

pub fn works_anywhere(cfg: &Config) -> bool {
    cfg.agent_mode.everywhere == Mode::Ai
        || cfg
            .agent_mode
            .machines
            .iter()
            .any(|(m, mode)| *mode == Mode::Ai && cfg.machine(m).is_some())
        || cfg
            .projects
            .added
            .iter()
            .any(|a| a.mode == Some(Mode::Ai) && cfg.machine(&a.machine).is_some())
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
const NEW_HAND_GRACE: chrono::Duration = chrono::Duration::minutes(2);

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

#[derive(Debug, Clone, PartialEq)]
struct Was {
    agent_mode: AgentMode,
    added: Vec<Added>,
}

impl Was {
    fn of(cfg: &Config) -> Was {
        Was {
            agent_mode: cfg.agent_mode.clone(),
            added: cfg.projects.added.clone(),
        }
    }

    fn applied_to(&self, cfg: &Config) -> Config {
        let mut was = cfg.clone();
        was.agent_mode = self.agent_mode.clone();
        was.projects.added = self.added.clone();
        was
    }
}

// A machine's sessions are unknown until it is reached, so a machine not reached since the start
// keeps every setting since then, the last one at the end, and its sessions are judged against all
// of them once they show. Runs are always known, so they are judged against the last look only.
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    machines: BTreeMap<String, Vec<Was>>,
}

impl Cover {
    pub fn of(cfg: &Config, before: Option<&Cover>, seen: &[String]) -> Cover {
        let now = Was::of(cfg);
        let since = |name: &String| -> Option<Vec<Was>> {
            let Some(before) = before.filter(|_| !seen.contains(name)) else {
                return Some(vec![now.clone()]);
            };
            let mut since = before.machines.get(name)?.clone();
            since.retain(|w| *w != now);
            since.push(now.clone());
            Some(since)
        };
        Cover {
            machines: cfg
                .machines
                .iter()
                .filter_map(|m| Some((m.name.clone(), since(&m.name)?)))
                .collect(),
        }
    }

    fn was_ai(&self, cfg: &Config) -> impl Fn(&str, Option<&str>, bool) -> bool {
        let was: BTreeMap<String, Vec<Config>> = self
            .machines
            .iter()
            .map(|(m, since)| (m.clone(), since.iter().map(|w| w.applied_to(cfg)).collect()))
            .collect();
        move |machine, place, since_seen| {
            was.get(machine).is_some_and(|all| {
                let judged = if since_seen {
                    all.as_slice()
                } else {
                    &all[all.len() - 1..]
                };
                judged
                    .iter()
                    .all(|c| mode_at(c, machine, place) == Mode::Ai)
            })
        }
    }
}

pub struct Hands {
    file: PathBuf,
    all: Mutex<BTreeMap<String, Hand>>,
    covered: Mutex<Option<Cover>>,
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
            covered: Mutex::new(None),
        }
    }

    pub fn get(&self, key: &str) -> Option<Hand> {
        self.all.lock().expect("hands lock").get(key).cloned()
    }

    fn save(&self, all: &BTreeMap<String, Hand>) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?;
        crate::dispatch::write_private(&self.file, &bytes)
            .map_err(|e| format!("cannot save who has each session: {e}"))
    }

    fn change(
        &self,
        edit: impl FnOnce(&mut BTreeMap<String, Hand>) -> bool,
    ) -> Result<bool, String> {
        let mut all = self.all.lock().expect("hands lock");
        let mut next = all.clone();
        if !edit(&mut next) {
            return Ok(false);
        }
        self.save(&next)?;
        *all = next;
        Ok(true)
    }

    pub fn take_over(&self, key: &str, at: DateTime<Local>) -> Result<bool, String> {
        if self.get(key).is_some_and(|h| h.driver == Driver::You) {
            return Ok(false);
        }
        self.change(|all| {
            if all.get(key).is_some_and(|h| h.driver == Driver::You) {
                return false;
            }
            all.insert(key.to_string(), yours(at));
            true
        })
    }

    // Work the person starts is theirs from that moment, so `since` is renewed even when an
    // older hand of the same name was already theirs.
    pub fn mine(&self, key: &str, at: DateTime<Local>) -> Result<(), String> {
        self.change(|all| {
            all.insert(key.to_string(), yours(at));
            true
        })
        .map(|_| ())
    }

    pub fn take_all(&self, keys: &[String], at: DateTime<Local>) -> Result<usize, String> {
        let keys: std::collections::BTreeSet<&String> = keys.iter().collect();
        self.change(|all| {
            for key in &keys {
                all.insert(key.to_string(), yours(at));
            }
            !keys.is_empty()
        })?;
        Ok(keys.len())
    }

    pub fn hand_to_ai(&self, key: &str, line: &str, at: DateTime<Local>) -> Result<(), String> {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.chars().count() > LINE_MAX {
            return Err(format!("Keep the line under {LINE_MAX} characters."));
        }
        self.change(|all| {
            all.insert(
                key.to_string(),
                Hand {
                    driver: Driver::Ai,
                    since: at.to_rfc3339(),
                    line,
                },
            );
            true
        })
        .map(|_| ())
    }

    // A session's hand goes with the session, once a machine that answers no longer lists it, so
    // a new session of the same name starts as its project says. A machine that is away keeps them.
    // A hand set in the last two minutes stays: the look may have read tmux before the session
    // was made.
    pub fn observe(
        &self,
        sessions: &[SessionView],
        up: &[&str],
        runs: &[Run],
        at: DateTime<Local>,
    ) -> Result<(), String> {
        let fresh = |hand: &Hand| {
            DateTime::parse_from_rfc3339(&hand.since)
                .is_ok_and(|since| at.signed_duration_since(since) < NEW_HAND_GRACE)
        };
        let listed = |machine: &str, name: &str| {
            sessions
                .iter()
                .any(|s| s.machine == machine && s.tmux.as_deref() == Some(name))
        };
        let active = |id: &str| runs.iter().any(|r| r.id == id && r.state.active());
        self.change(|all| {
            let before = all.len();
            all.retain(|key, hand| {
                if let Some(id) = key.strip_prefix("run:") {
                    return active(id);
                }
                let Some((machine, name)) = key
                    .strip_prefix("session:")
                    .and_then(|rest| rest.split_once(':'))
                else {
                    return true;
                };
                !up.contains(&machine) || listed(machine, name) || fresh(hand)
            });
            all.len() != before
        })
        .map(|_| ())
    }
}

impl Hands {
    // Whatever made running work the AI's (a switch, Undo, a hand-edited file), it stays the
    // person's; only what starts after the change is the AI's. The first look only remembers.
    // The config is read under the lock: one read before another look stored a newer one would
    // turn the cover back, and the next look would take work started since as the person's.
    pub fn keep_running_yours(
        &self,
        load: impl FnOnce() -> Option<Config>,
        seen: &[String],
        sessions: &[SessionView],
        runs: &[Run],
        at: DateTime<Local>,
    ) -> Result<usize, String> {
        let mut covered = self.covered.lock().expect("cover lock");
        let Some(cfg) = load() else {
            return Ok(0);
        };
        let cfg = &cfg;
        let now = Cover::of(cfg, covered.as_ref(), seen);
        let Some(before) = covered.as_ref() else {
            *covered = Some(now);
            return Ok(0);
        };
        if *before == now {
            return Ok(0);
        }
        let was_ai = before.was_ai(cfg);
        let turned = |machine: &str, place: Option<&str>, since_seen: bool| {
            mode_at(cfg, machine, place) == Mode::Ai && !was_ai(machine, place, since_seen)
        };
        let active: Vec<Run> = runs.iter().filter(|r| r.state.active()).cloned().collect();
        let mut keys: Vec<String> = sessions
            .iter()
            .filter(|s| s.tmux.is_some())
            .filter_map(|s| {
                let key = key_for(&s.machine, name_of(s), &active);
                let alone = key == session_key(&s.machine, name_of(s));
                let place = crate::projects::place(s);
                turned(&s.machine, (!place.is_empty()).then_some(place), alone).then_some(key)
            })
            .collect();
        keys.extend(
            active
                .iter()
                .filter(|r| run_place(r).is_some_and(|(m, p)| turned(m, Some(p), false)))
                .map(|r| run_key(&r.id)),
        );
        let kept = if keys.is_empty() {
            0
        } else {
            self.take_all(&keys, at)?
        };
        *covered = Some(now);
        Ok(kept)
    }
}

fn yours(at: DateTime<Local>) -> Hand {
    Hand {
        driver: Driver::You,
        since: at.to_rfc3339(),
        line: String::new(),
    }
}

pub(crate) fn name_of(s: &SessionView) -> &str {
    s.tmux.as_deref().unwrap_or(&s.id)
}

pub fn session_driver(
    cfg: &Config,
    hands: &Hands,
    s: &SessionView,
    runs: &[Run],
) -> Option<Driver> {
    let place = crate::projects::place(s);
    let place = (!place.is_empty()).then_some(place);
    let hand = hands.get(&key_for(&s.machine, name_of(s), runs));
    driver(mode_at(cfg, &s.machine, place), hand.as_ref())
}

// Where a run works: its current step's folder, else any step's, else where it was placed.
pub(crate) fn run_place(run: &Run) -> Option<(&str, &str)> {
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
    driver(
        mode_at(cfg, machine, Some(path)),
        hands.get(&run_key(&run.id)).as_ref(),
    )
}

// The session a run shows as its name: the one its current step works in.
pub fn run_name(run: &Run) -> &str {
    run.steps
        .get(&run.step)
        .map(|st| st.session.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&run.pipeline_name)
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
pub(crate) mod tests {
    use super::*;
    use crate::config::Config;
    use crate::pipeline::record::{Run, RunState, StepState};
    use crate::state::SessionView;

    pub(crate) fn cfg(projects: &[(&str, Mode)]) -> Config {
        let mut cfg: Config =
            serde_yaml::from_str("machines:\n  - name: hp\n    local: true\n    root: /r\n")
                .unwrap();
        for (path, mode) in projects {
            cfg.projects.add("hp", path);
            cfg.projects
                .set_mode(&crate::projects::id_of("hp", path), Some(*mode))
                .unwrap();
        }
        cfg
    }

    pub(crate) fn session(name: &str, cwd: &str) -> SessionView {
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

    pub(crate) fn run(id: &str, state: RunState, session: &str, path: &str) -> Run {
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

    pub(crate) fn hands() -> (tempfile::TempDir, Hands) {
        let dir = tempfile::tempdir().unwrap();
        let hands = Hands::load(dir.path().join("agent_mode.json"));
        (dir, hands)
    }

    pub(crate) fn two_machines() -> Config {
        serde_yaml::from_str(
            "machines:\n  - name: hp\n    local: true\n    root: /r\n  - name: mini\n    host: mini\n    root: /r\n",
        )
        .unwrap()
    }

    pub(crate) fn with_project(cfg: &mut Config, machine: &str, path: &str, mode: Option<Mode>) {
        cfg.projects.add(machine, path);
        cfg.projects
            .set_mode(&crate::projects::id_of(machine, path), mode)
            .unwrap();
    }

    #[test]
    fn nothing_set_is_human_everywhere() {
        let cfg = two_machines();
        assert_eq!(mode_at(&cfg, "hp", Some("/x")), Mode::Human);
        assert_eq!(mode_at(&cfg, "hp", None), Mode::Human);
    }

    #[test]
    fn a_machine_set_to_ai_covers_every_folder_on_it() {
        let mut cfg = two_machines();
        cfg.agent_mode.machines.insert("hp".into(), Mode::Ai);
        assert_eq!(mode_at(&cfg, "hp", Some("/any")), Mode::Ai);
        assert_eq!(mode_at(&cfg, "hp", None), Mode::Ai);
        assert_eq!(mode_at(&cfg, "mini", Some("/any")), Mode::Human);
    }

    #[test]
    fn a_project_choice_wins_over_its_machine() {
        let mut cfg = two_machines();
        cfg.agent_mode.machines.insert("hp".into(), Mode::Ai);
        with_project(&mut cfg, "hp", "/r/feed", Some(Mode::Human));
        assert_eq!(mode_at(&cfg, "hp", Some("/r/feed/sub")), Mode::Human);
        assert_eq!(
            mode_at(&cfg, "hp", Some("/r/feed-worktrees/b")),
            Mode::Human
        );
        assert_eq!(mode_at(&cfg, "hp", Some("/r/other")), Mode::Ai);
    }

    #[test]
    fn everywhere_ai_is_overridden_by_a_human_machine() {
        let mut cfg = two_machines();
        cfg.agent_mode.everywhere = Mode::Ai;
        cfg.agent_mode.machines.insert("mini".into(), Mode::Human);
        assert_eq!(mode_at(&cfg, "hp", Some("/x")), Mode::Ai);
        assert_eq!(mode_at(&cfg, "mini", Some("/x")), Mode::Human);
    }

    #[test]
    fn a_nested_project_without_a_choice_follows_the_one_around_it() {
        let mut cfg = two_machines();
        with_project(&mut cfg, "hp", "/r", Some(Mode::Ai));
        with_project(&mut cfg, "hp", "/r/app", None);
        assert_eq!(mode_at(&cfg, "hp", Some("/r/app/x")), Mode::Ai);
    }

    #[test]
    fn a_session_outside_any_project_follows_its_machine() {
        let (_dir, hands) = hands();
        let mut cfg = two_machines();
        let s = session("loose", "/tmp/loose");
        assert_eq!(session_driver(&cfg, &hands, &s, &[]), None);
        cfg.agent_mode.machines.insert("hp".into(), Mode::Ai);
        assert_eq!(session_driver(&cfg, &hands, &s, &[]), Some(Driver::Ai));
    }

    #[test]
    fn a_session_without_a_folder_follows_its_machine() {
        let (_dir, hands) = hands();
        let mut cfg = two_machines();
        cfg.agent_mode.machines.insert("hp".into(), Mode::Ai);
        let mut s = session("bare", "");
        s.folder = String::new();
        s.path = String::new();
        assert_eq!(session_driver(&cfg, &hands, &s, &[]), Some(Driver::Ai));
    }

    #[test]
    fn the_ai_works_anywhere_only_when_a_level_says_so() {
        let mut cfg = two_machines();
        assert!(!works_anywhere(&cfg));
        with_project(&mut cfg, "hp", "/r/web", Some(Mode::Human));
        assert!(!works_anywhere(&cfg));
        cfg.agent_mode.machines.insert("mini".into(), Mode::Ai);
        assert!(works_anywhere(&cfg));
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

    fn at(minute: u32) -> chrono::DateTime<chrono::Local> {
        use chrono::TimeZone;
        chrono::Local
            .with_ymd_and_hms(2026, 12, 21, 10, minute, 0)
            .unwrap()
    }

    fn modified(path: &std::path::Path) -> Option<std::time::SystemTime> {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    #[test]
    fn take_over_writes_once() {
        let (dir, hands) = hands();
        let file = dir.path().join("agent_mode.json");
        assert_eq!(hands.take_over("session:hp:hp-web", at(1)), Ok(true));
        let first = modified(&file).expect("the file is written");
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(hands.take_over("session:hp:hp-web", at(2)), Ok(false));
        assert_eq!(
            modified(&file),
            Some(first),
            "a second take over writes nothing"
        );
        let hand = Hands::load(file).get("session:hp:hp-web").unwrap();
        assert_eq!(hand.driver, Driver::You);
        assert_eq!(hand.since, at(1).to_rfc3339());
    }

    #[test]
    fn hand_to_ai_keeps_a_cleaned_line() {
        let (dir, hands) = hands();
        hands.take_over("run:r1", at(1)).unwrap();
        hands
            .hand_to_ai("run:r1", "  keep the\n\n tests   green ", at(2))
            .unwrap();
        let hand = Hands::load(dir.path().join("agent_mode.json"))
            .get("run:r1")
            .unwrap();
        assert_eq!(hand.driver, Driver::Ai);
        assert_eq!(hand.line, "keep the tests green");
        let long = "x".repeat(LINE_MAX + 1);
        assert_eq!(
            hands.hand_to_ai("run:r1", &long, at(3)),
            Err("Keep the line under 500 characters.".to_string())
        );
        assert_eq!(hands.get("run:r1").unwrap().line, "keep the tests green");
        hands.hand_to_ai("run:r1", "", at(4)).unwrap();
        assert_eq!(hands.get("run:r1").unwrap().line, "");
        assert_eq!(hands.take_over("run:r1", at(5)), Ok(true));
        assert_eq!(
            hands.get("run:r1").unwrap().line,
            "",
            "taking over drops the line"
        );
    }

    #[test]
    fn take_all_makes_each_yours_and_counts_them() {
        let (_dir, hands) = hands();
        let keys = vec![
            "session:hp:a".to_string(),
            "run:r1".to_string(),
            "run:r1".to_string(),
        ];
        assert_eq!(hands.take_all(&keys, at(1)), Ok(2));
        assert_eq!(hands.get("run:r1").unwrap().driver, Driver::You);
        assert_eq!(hands.take_all(&[], at(2)), Ok(0));
    }

    #[test]
    fn a_new_session_of_an_old_name_starts_fresh() {
        let cfg = cfg(&[("/r/web", Mode::Ai)]);
        let (_dir, hands) = hands();
        hands.take_over("session:hp:hp-web", at(1)).unwrap();
        hands.observe(&[], &["hp"], &[], at(5)).unwrap();
        assert_eq!(hands.get("session:hp:hp-web"), None);
        let again = session("hp-web", "/r/web");
        assert_eq!(session_driver(&cfg, &hands, &again, &[]), Some(Driver::Ai));
    }

    #[test]
    fn mine_makes_it_yours_from_now() {
        let (_dir, hands) = hands();
        hands
            .hand_to_ai("session:hp:hp-web", "go on", at(1))
            .unwrap();
        assert_eq!(hands.mine("session:hp:hp-web", at(2)), Ok(()));
        let hand = hands.get("session:hp:hp-web").unwrap();
        assert_eq!(hand.driver, Driver::You);
        assert_eq!(hand.line, "");
        hands.mine("session:hp:hp-web", at(3)).unwrap();
        assert_eq!(
            hands.get("session:hp:hp-web").unwrap().since,
            at(3).to_rfc3339(),
            "a new start of the same name is new"
        );
    }

    #[test]
    fn a_new_session_s_hand_outlasts_a_look_from_before_it_was_made() {
        let (_dir, hands) = hands();
        hands.mine("session:hp:hp-web", at(10)).unwrap();
        hands.observe(&[], &["hp"], &[], at(11)).unwrap();
        assert!(
            hands.get("session:hp:hp-web").is_some(),
            "tmux may not have listed it yet"
        );
        hands.observe(&[], &["hp"], &[], at(12)).unwrap();
        assert!(hands.get("session:hp:hp-web").is_none());
    }

    #[test]
    fn a_machine_away_keeps_its_hands() {
        let (_dir, hands) = hands();
        hands.take_over("session:hp:hp-web", at(1)).unwrap();
        hands.take_over("session:mini:mini-web", at(1)).unwrap();
        let mut last_known = session("hp-web", "/r/web");
        last_known.stale = true;
        hands.observe(&[last_known], &[], &[], at(5)).unwrap();
        hands.observe(&[], &[], &[], at(5)).unwrap();
        assert!(hands.get("session:hp:hp-web").is_some());
        assert!(hands.get("session:mini:mini-web").is_some());
        hands.observe(&[], &["hp"], &[], at(5)).unwrap();
        assert!(hands.get("session:hp:hp-web").is_none());
        assert!(hands.get("session:mini:mini-web").is_some());
    }

    #[test]
    fn a_finished_run_lets_go_of_its_hand() {
        let (dir, hands) = hands();
        let file = dir.path().join("agent_mode.json");
        hands.take_over("run:r1", at(1)).unwrap();
        hands.take_over("run:r2", at(1)).unwrap();
        let running = run("r1", RunState::Running, "hp-web", "/r/web");
        let done = run("r2", RunState::Done, "hp-old", "/r/web");
        hands
            .observe(&[], &["hp"], &[running.clone(), done], at(5))
            .unwrap();
        assert!(hands.get("run:r1").is_some());
        assert!(hands.get("run:r2").is_none());
        let first = modified(&file);
        std::thread::sleep(std::time::Duration::from_millis(20));
        hands.observe(&[], &["hp"], &[running], at(5)).unwrap();
        assert_eq!(modified(&file), first, "nothing to drop writes nothing");
        hands.observe(&[], &["hp"], &[], at(5)).unwrap();
        assert!(hands.get("run:r1").is_none());
    }

    #[test]
    fn an_unreadable_hands_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent_mode.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Hands::load(path).get("session:hp:hp-web"), None);
    }
}
