use super::fenced::Fenced;
use crate::agent_mode::{
    key_for, mode_at, run_driver, session_driver, session_key, Driver, Hands, Mode,
};
use crate::config::Config;
use crate::deploy_steps::Key;
use crate::dispatch::Step;
use crate::pipeline::definition::{Definition, MachineChoice, StepKind};
use crate::pipeline::record::Run;
use crate::projects::Added;
use crate::state::SessionView;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Ai,
    Yours,
    Human,
    Nowhere,
}

pub struct Seen<'a> {
    pub cfg: &'a Config,
    pub hands: &'a Hands,
    pub fenced: &'a Fenced,
    pub sessions: &'a [SessionView],
    pub runs: &'a [Run],
}

fn of_mode(mode: Mode) -> Place {
    match mode {
        Mode::Ai => Place::Ai,
        Mode::Human => Place::Human,
    }
}

fn of_driver(driver: Option<Driver>, unfenced: impl FnOnce() -> bool) -> Place {
    match driver {
        None => Place::Human,
        Some(Driver::You) => Place::Yours,
        Some(Driver::Ai) if unfenced() => Place::Yours,
        Some(Driver::Ai) => Place::Ai,
    }
}

fn listed<'a>(seen: &'a Seen, machine: &str, name: &str) -> Option<&'a SessionView> {
    seen.sessions
        .iter()
        .find(|s| s.machine == machine && s.tmux.as_deref() == Some(name))
}

// A session a run worked in that outlives the run. The run's hand went with the run, so only a
// hand of the session's own says the AI may have it: the person may have taken the run over.
pub fn left_by_a_run(seen: &Seen, machine: &str, name: &str) -> bool {
    let key = session_key(machine, name);
    key_for(machine, name, seen.runs) == key
        && seen.hands.get(&key).is_none()
        && seen.runs.iter().any(|r| {
            r.steps
                .values()
                .any(|st| st.machine == machine && st.session == name)
        })
}

pub fn of_session(seen: &Seen, machine: &str, name: &str) -> Place {
    let Some(s) = listed(seen, machine, name) else {
        return Place::Human;
    };
    let driver = session_driver(seen.cfg, seen.hands, s, seen.runs);
    if driver.is_some() && left_by_a_run(seen, machine, name) {
        return Place::Yours;
    }
    of_driver(driver, || unfenced(seen, &session_key(machine, name)))
}

// Only a session launched behind the fence is safe to leave to the AI. The fence is set at launch,
// so a session started by hand, while agents might merge, or with main open to pushes stays
// without it.
pub fn unfenced(seen: &Seen, key: &str) -> bool {
    if let Some((machine, name)) = key
        .strip_prefix("session:")
        .and_then(|rest| rest.split_once(':'))
    {
        return !seen.fenced.has(machine, name);
    }
    let Some(id) = key.strip_prefix("run:") else {
        return false;
    };
    seen.runs
        .iter()
        .filter(|r| r.id == id)
        .flat_map(|r| r.steps.values())
        .filter(|st| listed(seen, &st.machine, &st.session).is_some())
        .any(|st| !seen.fenced.has(&st.machine, &st.session))
}

// A machine is the AI's only when nothing on it is Human, since work there may land in any folder.
fn ai_machine(cfg: &Config, machine: &str) -> bool {
    cfg.machine(machine).is_some()
        && mode_at(cfg, machine, None) == Mode::Ai
        && !cfg
            .projects
            .added
            .iter()
            .any(|a| a.machine == machine && a.mode == Some(Mode::Human))
}

fn every_machine(cfg: &Config) -> Vec<String> {
    cfg.machines.iter().map(|m| m.name.clone()).collect()
}

fn machines_of(cfg: &Config, def: &Definition, id: &str, depth: usize) -> Option<Vec<String>> {
    let step = def.step(id)?;
    let all_if_empty = |list: &Vec<String>| {
        if list.is_empty() {
            every_machine(cfg)
        } else {
            list.clone()
        }
    };
    match &step.kind {
        StepKind::Agent { machine, .. } => match machine {
            MachineChoice::Name(m) => Some(vec![m.clone()]),
            MachineChoice::Pick(list) => Some(all_if_empty(list)),
            MachineChoice::SameAs(other) if depth < def.steps.len() => {
                machines_of(cfg, def, other, depth + 1)
            }
            MachineChoice::SameAs(_) => None,
        },
        StepKind::Plan { machines } => Some(all_if_empty(machines)),
        _ => Some(Vec::new()),
    }
}

fn of_pipeline(cfg: &Config, defs: &[Definition], input: &Value) -> Place {
    let Some(def) = defs
        .iter()
        .find(|d| Some(d.id.as_str()) == input["id"].as_str())
    else {
        return Place::Human;
    };
    let mut machines = Vec::new();
    for step in &def.steps {
        if !matches!(step.kind, StepKind::Agent { .. } | StepKind::Plan { .. }) {
            continue;
        }
        let Some(found) = machines_of(cfg, def, &step.id, 0) else {
            return Place::Human;
        };
        machines.extend(found);
    }
    if let Some(m) = input["diagram"]["machine"]
        .as_str()
        .filter(|m| !m.is_empty())
    {
        machines.push(m.to_string());
    }
    if !machines.is_empty() && machines.iter().all(|m| ai_machine(cfg, m)) {
        Place::Ai
    } else {
        Place::Human
    }
}

enum Lands {
    Home,
    On(String),
}

// A run held to its home works where it was started wherever Plan or a pick would choose.
fn lands(def: &Definition, id: &str, depth: usize) -> Option<Lands> {
    match &def.step(id)?.kind {
        StepKind::Plan { .. } => Some(Lands::Home),
        StepKind::Agent { machine, .. } => match machine {
            MachineChoice::Pick(_) => Some(Lands::Home),
            MachineChoice::Name(m) => Some(Lands::On(m.clone())),
            MachineChoice::SameAs(other) if depth < def.steps.len() => lands(def, other, depth + 1),
            MachineChoice::SameAs(_) => None,
        },
        _ => None,
    }
}

pub fn pipeline_at(cfg: &Config, def: &Definition, home: &Added) -> Place {
    if mode_at(cfg, &home.machine, Some(&home.path)) != Mode::Ai {
        return Place::Human;
    }
    let mut works = false;
    for step in &def.steps {
        if !matches!(step.kind, StepKind::Agent { .. } | StepKind::Plan { .. }) {
            continue;
        }
        works = true;
        match lands(def, &step.id, 0) {
            Some(Lands::Home) => {}
            Some(Lands::On(m)) if m == home.machine || ai_machine(cfg, &m) => {}
            _ => return Place::Human,
        }
    }
    if works {
        Place::Ai
    } else {
        Place::Human
    }
}

fn of_run(seen: &Seen, id: &str) -> Place {
    let Some(run) = seen.runs.iter().find(|r| r.id == id) else {
        return Place::Human;
    };
    of_driver(run_driver(seen.cfg, seen.hands, run), || {
        unfenced(seen, &crate::agent_mode::run_key(id))
    })
}

fn project(p: Option<&str>) -> Option<&str> {
    p.map(str::trim).filter(|p| !p.is_empty())
}

// An item moved into a Human project, or out of one, touches the person's list there.
fn of_todo(cfg: &Config, item: Option<&str>, tool: &str, input: &Value) -> Place {
    let target = input["project"].as_str();
    let projects: Vec<&str> = match tool {
        "add_todo" => vec![target],
        "update_todo" => vec![item, target],
        _ => vec![item],
    }
    .into_iter()
    .filter_map(project)
    .collect();
    let places: Vec<Place> = projects
        .into_iter()
        .map(|p| {
            if crate::mcp_todos::ai_at(cfg, Some(p)) {
                Place::Ai
            } else {
                Place::Human
            }
        })
        .collect();
    if places.contains(&Place::Human) {
        Place::Human
    } else if places.contains(&Place::Ai) {
        Place::Ai
    } else {
        Place::Nowhere
    }
}

fn holds(key: &Key, s: &SessionView) -> bool {
    match key {
        Key::Pull { url } => s
            .pull
            .as_ref()
            .is_some_and(|p| crate::deploy_steps::rules::pull_key(&p.url).as_ref() == Some(url)),
        Key::Session { .. } => crate::deploy_steps::capture::session_key(s) == *key,
        Key::Run { .. } => false,
        Key::Ticket { id } => s.ticket.eq_ignore_ascii_case(id),
    }
}

fn run_holds(key: &Key, run: &Run) -> bool {
    match key {
        Key::Pull { url } => run
            .pull_url()
            .is_some_and(|u| crate::deploy_steps::rules::pull_key(u).as_ref() == Some(url)),
        Key::Session { .. } => false,
        Key::Run { id } => run.id == *id,
        Key::Ticket { id } => run
            .subject
            .ticket
            .as_ref()
            .is_some_and(|t| t.id.eq_ignore_ascii_case(id)),
    }
}

// A deploy step belongs to the work its list is for. A tick can lift a hold on its merge, so a list
// no session or run still has is the person's. A ticket nobody works on yet has no place.
fn of_list(seen: &Seen, key: Option<Key>) -> Place {
    let Some(key) = key else {
        return Place::Human;
    };
    let sessions = seen
        .sessions
        .iter()
        .filter(|s| holds(&key, s))
        .filter_map(|s| Some(of_session(seen, &s.machine, s.tmux.as_deref()?)));
    let runs = seen
        .runs
        .iter()
        .filter(|r| r.state.active() && run_holds(&key, r))
        .map(|r| of_run(seen, &r.id));
    let places: Vec<Place> = sessions.chain(runs).collect();
    if places.contains(&Place::Human) {
        Place::Human
    } else if places.contains(&Place::Yours) {
        Place::Yours
    } else if places.contains(&Place::Ai) {
        Place::Ai
    } else if matches!(key, Key::Ticket { .. }) {
        Place::Nowhere
    } else {
        Place::Human
    }
}

// Where work stands that is still going on; work that is over has no place.
pub fn of_work(seen: &Seen, key: &str) -> Place {
    if let Some((machine, name)) = key
        .strip_prefix("session:")
        .and_then(|rest| rest.split_once(':'))
    {
        return match listed(seen, machine, name) {
            Some(_) => of_session(seen, machine, name),
            None => Place::Nowhere,
        };
    }
    match key.strip_prefix("run:") {
        Some(id) if seen.runs.iter().any(|r| r.id == id && r.state.active()) => of_run(seen, id),
        _ => Place::Nowhere,
    }
}

// The machine resolves `..` through any symlink, so where such a path lands is not known here.
pub(crate) fn plain(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            part => parts.push(part),
        }
    }
    Some(format!("/{}", parts.join("/")))
}

pub fn of_call(
    seen: &Seen,
    defs: &[Definition],
    item: Option<&str>,
    tool: &str,
    input: &Value,
    step: &Step,
) -> Place {
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    match tool {
        "send_to_session" | "stop_session" | "review_session" | "merge_pull" => {
            of_session(seen, text("machine"), text("name"))
        }
        "move_session" => match of_session(seen, text("machine"), text("name")) {
            Place::Ai => {
                let onto = match text("to").trim() {
                    "" => every_machine(seen.cfg),
                    to => vec![to.to_string()],
                };
                if !onto.is_empty() && onto.iter().all(|m| ai_machine(seen.cfg, m)) {
                    Place::Ai
                } else {
                    Place::Human
                }
            }
            other => other,
        },
        "start_session" | "scan_folder" | "draw_diagram" | "remove_worktree"
        | "integrate_branches" | "push_branch" => {
            let folder = step
                .folders
                .iter()
                .flatten()
                .rev()
                .find(|f| f.starts_with('/'));
            let relative = step.folders.as_ref().is_some_and(|f| !f.is_empty());
            match folder.map(|f| plain(f)) {
                Some(None) => Place::Human,
                Some(Some(f)) => of_mode(mode_at(seen.cfg, &step.machine, Some(&f))),
                // tmux starts a relative path from a folder Yardbell cannot see.
                None if relative => Place::Human,
                None => of_mode(mode_at(seen.cfg, &step.machine, None)),
            }
        }
        "answer_run" => of_run(seen, text("id")),
        "run_pipeline" => of_pipeline(seen.cfg, defs, input),
        "add_todo" | "update_todo" | "delete_todo" => of_todo(seen.cfg, item, tool, input),
        "add_deploy_step" | "tick_deploy_step" => {
            of_list(seen, serde_json::from_value(input["key"].clone()).ok())
        }
        _ => Place::Nowhere,
    }
}

// A conversation that follows taken work starts sessions only inside that work's project, and a
// path Yardbell cannot place there is not the AI's.
fn in_home(seen: &Seen, home: &Added, step: &Step) -> Place {
    let folder = step
        .folders
        .iter()
        .flatten()
        .rev()
        .find(|f| f.starts_with('/'));
    let (Some(folder), Some(root)) = (folder.and_then(|f| plain(f)), plain(&home.path)) else {
        return Place::Human;
    };
    let inside = folder == root || folder.starts_with(&format!("{root}/"));
    if step.machine != home.machine || !inside {
        return Place::Human;
    }
    of_mode(mode_at(seen.cfg, &step.machine, Some(&folder)))
}

pub fn of_work_call(
    seen: &Seen,
    defs: &[Definition],
    home: &Added,
    item: Option<&str>,
    tool: &str,
    input: &Value,
    step: &Step,
) -> Place {
    match tool {
        "run_pipeline" => defs
            .iter()
            .find(|d| Some(d.id.as_str()) == input["id"].as_str())
            .map_or(Place::Human, |def| pipeline_at(seen.cfg, def, home)),
        "start_session" | "scan_folder" => in_home(seen, home, step),
        _ => of_call(seen, defs, item, tool, input, step),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_mode::tests::{run, session, two_machines, with_project};
    use crate::pipeline::record::RunState;
    use chrono::Local;
    use serde_json::json;

    struct World {
        cfg: Config,
        hands: Hands,
        fenced: Fenced,
        sessions: Vec<SessionView>,
        runs: Vec<Run>,
        _dir: tempfile::TempDir,
    }

    impl World {
        fn seen(&self) -> Seen<'_> {
            Seen {
                cfg: &self.cfg,
                hands: &self.hands,
                fenced: &self.fenced,
                sessions: &self.sessions,
                runs: &self.runs,
            }
        }

        fn call(&self, defs: &[Definition], item: Option<&str>, tool: &str, input: Value) -> Place {
            let step = Step {
                action: tool.into(),
                machine: input["machine"].as_str().unwrap_or_default().into(),
                folders: Some(Vec::new()),
            };
            of_call(&self.seen(), defs, item, tool, &input, &step)
        }
    }

    fn world() -> World {
        let mut cfg = two_machines();
        cfg.agent_mode.machines.insert("hp".into(), Mode::Ai);
        cfg.agent_mode.machines.insert("mini".into(), Mode::Human);
        let dir = tempfile::tempdir().unwrap();
        let mut on_mini = session("mini-web-1", "/r/web");
        on_mini.machine = "mini".into();
        let fenced = Fenced::load(dir.path().join("ai_fenced.json"));
        fenced.mark("hp", "hp-eng-1301", Local::now()).unwrap();
        fenced.mark("mini", "mini-web-1", Local::now()).unwrap();
        World {
            cfg,
            hands: Hands::load(dir.path().join("agent_mode.json")),
            fenced,
            sessions: vec![session("hp-eng-1301", "/r/slots/slot2"), on_mini],
            runs: Vec::new(),
            _dir: dir,
        }
    }

    fn pipeline(steps: Value) -> Definition {
        let start = steps[0]["id"].clone();
        serde_json::from_value(json!({
            "id": "p1", "name": "P", "enabled": true, "version": 1,
            "trigger": { "kind": "manual" }, "start": start, "steps": steps,
        }))
        .unwrap()
    }

    fn agent(id: &str, machine: Value) -> Value {
        json!({
            "id": id, "name": id, "kind": "agent", "instructions": "Work",
            "machine": machine, "workspace": { "kind": "new_worktree" }, "session": "new",
        })
    }

    fn started(w: &World, def: &Definition) -> Place {
        w.call(
            std::slice::from_ref(def),
            None,
            "run_pipeline",
            json!({ "id": "p1" }),
        )
    }

    #[test]
    fn a_pipeline_that_may_pick_a_human_machine_is_not_the_ais() {
        let mut w = world();
        let def = pipeline(json!([agent("a", json!({ "pick": ["hp", "mini"] }))]));
        assert_eq!(started(&w, &def), Place::Human);
        w.cfg.agent_mode.machines.insert("mini".into(), Mode::Ai);
        assert_eq!(started(&w, &def), Place::Ai);
    }

    #[test]
    fn an_empty_pick_means_every_machine() {
        let mut w = world();
        let def = pipeline(json!([agent("a", json!({ "pick": [] }))]));
        assert_eq!(started(&w, &def), Place::Human);
        w.cfg.agent_mode.machines.insert("mini".into(), Mode::Ai);
        assert_eq!(started(&w, &def), Place::Ai);
        let plan =
            pipeline(json!([{ "id": "plan", "name": "Plan", "kind": "plan", "machines": [] }]));
        w.cfg.agent_mode.machines.insert("mini".into(), Mode::Human);
        assert_eq!(started(&w, &plan), Place::Human);
    }

    #[test]
    fn a_human_project_on_an_ai_machine_keeps_a_pipeline_out() {
        let mut w = world();
        let def = pipeline(json!([agent("a", json!({ "name": "hp" }))]));
        assert_eq!(started(&w, &def), Place::Ai);
        with_project(&mut w.cfg, "hp", "/r/web", Some(Mode::Human));
        assert_eq!(started(&w, &def), Place::Human);
    }

    #[test]
    fn a_step_on_the_same_machine_as_another_follows_it() {
        let w = world();
        let on_hp = pipeline(json!([
            agent("a", json!({ "name": "hp" })),
            agent("b", json!({ "same_as": "a" })),
        ]));
        assert_eq!(started(&w, &on_hp), Place::Ai);
        let on_mini = pipeline(json!([
            agent("a", json!({ "name": "hp" })),
            { "id": "plan", "name": "Plan", "kind": "plan", "machines": ["mini"] },
            agent("b", json!({ "same_as": "plan" })),
        ]));
        assert_eq!(started(&w, &on_mini), Place::Human);
        let lost = pipeline(json!([agent("a", json!({ "same_as": "nowhere" }))]));
        assert_eq!(started(&w, &lost), Place::Human);
    }

    #[test]
    fn a_pipeline_with_no_machine_is_human() {
        let w = world();
        let report = pipeline(json!([{ "id": "r", "name": "Report", "kind": "report" }]));
        assert_eq!(started(&w, &report), Place::Human);
        assert_eq!(
            w.call(&[], None, "run_pipeline", json!({ "id": "p1" })),
            Place::Human
        );
    }

    #[test]
    fn a_diagram_adds_its_machine() {
        let w = world();
        let def = pipeline(json!([agent("a", json!({ "name": "hp" }))]));
        let with = |machine: &str| {
            w.call(
                std::slice::from_ref(&def),
                None,
                "run_pipeline",
                json!({ "id": "p1", "diagram": { "machine": machine, "folder": "web", "dir": "" } }),
            )
        };
        assert_eq!(with("hp"), Place::Ai);
        assert_eq!(with("mini"), Place::Human);
    }

    #[test]
    fn a_held_run_counts_plan_and_pick_as_its_home() {
        let mut w = world();
        with_project(&mut w.cfg, "hp", "/r/slots", Some(Mode::Ai));
        let home = w.cfg.projects.get("hp:/r/slots").unwrap().clone();
        let at = |w: &World, def: &Definition| pipeline_at(&w.cfg, def, &home);
        let held = pipeline(json!([
            { "id": "plan", "name": "Plan", "kind": "plan", "machines": [] },
            agent("a", json!({ "pick": [] })),
            agent("b", json!({ "name": "hp" })),
            agent("c", json!({ "same_as": "plan" })),
        ]));
        assert_eq!(at(&w, &held), Place::Ai);
        assert_eq!(
            of_pipeline(&w.cfg, std::slice::from_ref(&held), &json!({ "id": "p1" })),
            Place::Human,
            "anywhere else, Plan and pick may land on mini"
        );
        let on_mini = pipeline(json!([agent("a", json!({ "name": "mini" }))]));
        assert_eq!(at(&w, &on_mini), Place::Human);
        let after_mini = pipeline(json!([
            agent("a", json!({ "name": "mini" })),
            agent("b", json!({ "same_as": "a" })),
        ]));
        assert_eq!(at(&w, &after_mini), Place::Human);
        let lost = pipeline(json!([agent("a", json!({ "same_as": "nowhere" }))]));
        assert_eq!(at(&w, &lost), Place::Human);
        let report = pipeline(json!([{ "id": "r", "name": "Report", "kind": "report" }]));
        assert_eq!(at(&w, &report), Place::Human, "no step works anywhere");
        w.cfg.agent_mode.machines.insert("mini".into(), Mode::Ai);
        assert_eq!(at(&w, &on_mini), Place::Ai, "another AI machine");
        with_project(&mut w.cfg, "hp", "/r/slots", Some(Mode::Human));
        assert_eq!(at(&w, &held), Place::Human, "the home itself is Human");
    }

    #[test]
    fn a_taken_over_session_is_yours() {
        let w = world();
        assert_eq!(of_session(&w.seen(), "hp", "hp-eng-1301"), Place::Ai);
        w.hands
            .take_over("session:hp:hp-eng-1301", Local::now())
            .unwrap();
        assert_eq!(of_session(&w.seen(), "hp", "hp-eng-1301"), Place::Yours);
    }

    #[test]
    fn a_session_not_listed_or_on_a_human_machine_is_human() {
        let w = world();
        assert_eq!(of_session(&w.seen(), "hp", "hp-gone"), Place::Human);
        assert_eq!(of_session(&w.seen(), "mini", "mini-web-1"), Place::Human);
        let send = json!({ "machine": "mini", "name": "mini-web-1", "text": "yes" });
        assert_eq!(w.call(&[], None, "send_to_session", send), Place::Human);
    }

    #[test]
    fn an_unfenced_session_is_yours_whether_agents_may_merge_or_not() {
        let mut w = world();
        let fresh = Fenced::load(w._dir.path().join("other.json"));
        for merge in [true, false] {
            w.cfg.pull_requests.agents_merge = merge;
            let seen = Seen {
                fenced: &fresh,
                ..w.seen()
            };
            assert!(unfenced(&seen, "session:hp:hp-eng-1301"), "{merge}");
            assert_eq!(of_session(&seen, "hp", "hp-eng-1301"), Place::Yours);
            assert!(!unfenced(&w.seen(), "session:hp:hp-eng-1301"));
            assert_eq!(of_session(&w.seen(), "hp", "hp-eng-1301"), Place::Ai);
        }
    }

    #[test]
    fn a_session_a_run_left_behind_is_yours_until_handed_to_the_ai() {
        let mut w = world();
        w.runs.push(run(
            "r1",
            RunState::Running,
            "hp-eng-1301",
            "/r/slots/slot2",
        ));
        let now = Local::now();
        w.hands.take_over("run:r1", now).unwrap();
        assert_eq!(of_session(&w.seen(), "hp", "hp-eng-1301"), Place::Yours);
        w.runs[0].state = RunState::Done;
        w.hands.observe(&w.sessions, &["hp"], &w.runs, now).unwrap();
        assert!(
            w.hands.get("run:r1").is_none(),
            "the run's hand went with it"
        );
        assert_eq!(of_session(&w.seen(), "hp", "hp-eng-1301"), Place::Yours);
        let send = json!({ "machine": "hp", "name": "hp-eng-1301", "text": "yes" });
        assert_eq!(w.call(&[], None, "send_to_session", send), Place::Yours);
        w.hands
            .hand_to_ai("session:hp:hp-eng-1301", "", now)
            .unwrap();
        assert_eq!(of_session(&w.seen(), "hp", "hp-eng-1301"), Place::Ai);
        w.sessions[1].tmux = Some("mini-web-1".into());
        w.runs[0].steps.get_mut("build").unwrap().machine = "mini".into();
        w.runs[0].steps.get_mut("build").unwrap().session = "mini-web-1".into();
        assert_eq!(of_session(&w.seen(), "mini", "mini-web-1"), Place::Human);
    }

    #[test]
    fn a_run_is_placed_by_its_driver_and_its_sessions_marks() {
        let mut w = world();
        w.runs.push(run(
            "r1",
            RunState::Waiting,
            "hp-eng-1301",
            "/r/slots/slot2",
        ));
        let answer = json!({ "id": "r1", "action": "answer", "text": "slot 2" });
        assert_eq!(w.call(&[], None, "answer_run", answer.clone()), Place::Ai);
        assert_eq!(
            w.call(
                &[],
                None,
                "answer_run",
                json!({ "id": "r9", "action": "drop" })
            ),
            Place::Human
        );
        let fresh = Fenced::load(w._dir.path().join("other.json"));
        let seen = Seen {
            fenced: &fresh,
            ..w.seen()
        };
        assert!(unfenced(&seen, "run:r1"));
        let step = Step {
            action: "answer_run".into(),
            machine: String::new(),
            folders: Some(Vec::new()),
        };
        assert_eq!(
            of_call(&seen, &[], None, "answer_run", &answer, &step),
            Place::Yours
        );
        assert!(!unfenced(&w.seen(), "run:r1"));
        w.hands.take_over("run:r1", Local::now()).unwrap();
        assert_eq!(w.call(&[], None, "answer_run", answer), Place::Yours);
    }

    #[test]
    fn a_start_lands_where_its_folder_is() {
        let mut w = world();
        with_project(&mut w.cfg, "hp", "/r/web", Some(Mode::Human));
        let at = |folders: Option<Vec<String>>, machine: &str| {
            let step = Step {
                action: "start_session".into(),
                machine: machine.into(),
                folders,
            };
            let input = json!({ "machine": machine });
            of_call(&w.seen(), &[], None, "start_session", &input, &step)
        };
        let web = Some(vec!["web".to_string(), "/r/web/src".to_string()]);
        assert_eq!(at(web, "hp"), Place::Human);
        assert_eq!(at(Some(vec!["/r/slots/slot2".into()]), "hp"), Place::Ai);
        assert_eq!(at(None, "hp"), Place::Ai);
        assert_eq!(at(None, "mini"), Place::Human);
        for path in [
            "/r/slots/../web",
            "//r/web",
            "/r/./web/",
            "/r/slots/../slots/slot2",
        ] {
            assert_eq!(at(Some(vec![path.into()]), "hp"), Place::Human, "{path}");
        }
        assert_eq!(at(Some(vec!["/r/slots//./slot2/".into()]), "hp"), Place::Ai);
    }

    #[test]
    fn a_move_is_the_ais_only_onto_an_ai_machine() {
        let mut w = world();
        let to = |w: &World, to: &str| {
            w.call(
                &[],
                None,
                "move_session",
                json!({ "machine": "hp", "name": "hp-eng-1301", "to": to }),
            )
        };
        assert_eq!(to(&w, "mini"), Place::Human);
        assert_eq!(to(&w, ""), Place::Human, "an empty to may pick any machine");
        w.cfg.agent_mode.machines.insert("mini".into(), Mode::Ai);
        assert_eq!(to(&w, "mini"), Place::Ai);
        assert_eq!(to(&w, ""), Place::Ai);
        assert_eq!(
            to(&w, "devbox"),
            Place::Human,
            "a machine Yardbell does not know"
        );
    }

    #[test]
    fn settings_have_no_place() {
        let w = world();
        let change = json!({ "area": "health_checks", "value": {} });
        assert_eq!(w.call(&[], None, "change_settings", change), Place::Nowhere);
        assert_eq!(w.call(&[], None, "remember", json!({})), Place::Nowhere);
    }

    #[test]
    fn a_to_do_item_in_a_human_project_is_human() {
        let mut w = world();
        with_project(&mut w.cfg, "hp", "/r/web", Some(Mode::Human));
        with_project(&mut w.cfg, "hp", "/r/slots", None);
        let add = |w: &World, project: Value| {
            w.call(
                &[],
                None,
                "add_todo",
                json!({ "title": "Clean up", "project": project }),
            )
        };
        assert_eq!(add(&w, json!("hp:/r/web")), Place::Human);
        assert_eq!(add(&w, json!("hp:/r/slots")), Place::Ai);
        assert_eq!(add(&w, json!(" ")), Place::Nowhere);
        assert_eq!(add(&w, Value::Null), Place::Nowhere);
        let moved = json!({ "id": 1, "project": "hp:/r/slots" });
        assert_eq!(
            w.call(&[], Some("hp:/r/web"), "update_todo", moved),
            Place::Human
        );
        let renamed = json!({ "id": 1, "title": "Tidy" });
        assert_eq!(
            w.call(&[], Some("hp:/r/slots"), "update_todo", renamed.clone()),
            Place::Ai
        );
        assert_eq!(w.call(&[], None, "update_todo", renamed), Place::Nowhere);
        let out = json!({ "id": 1, "project": "hp:/r/web" });
        assert_eq!(
            w.call(&[], Some("hp:/r/slots"), "update_todo", out),
            Place::Human
        );
        assert_eq!(
            w.call(&[], Some("hp:/r/web"), "delete_todo", json!({ "id": 1 })),
            Place::Human
        );
        assert_eq!(
            w.call(&[], Some("hp:/r/slots"), "delete_todo", json!({ "id": 1 })),
            Place::Ai
        );
    }

    #[test]
    fn a_work_session_lands_in_its_home_or_nowhere() {
        let mut w = world();
        with_project(&mut w.cfg, "hp", "/r/slots", Some(Mode::Ai));
        with_project(&mut w.cfg, "hp", "/r/slots/web", Some(Mode::Human));
        let home = w.cfg.projects.get("hp:/r/slots").unwrap().clone();
        let at = |tool: &str, machine: &str, folders: Option<Vec<String>>| {
            let step = Step {
                action: tool.into(),
                machine: machine.into(),
                folders,
            };
            let input = json!({ "machine": machine });
            of_work_call(&w.seen(), &[], &home, None, tool, &input, &step)
        };
        let path = |p: &str| Some(vec!["slot2".to_string(), p.to_string()]);
        for tool in ["start_session", "scan_folder"] {
            assert_eq!(at(tool, "hp", path("/r/slots/slot2")), Place::Ai, "{tool}");
            assert_eq!(at(tool, "hp", path("/r/slots")), Place::Ai, "{tool}");
            assert_eq!(
                at(tool, "hp", path("/r/slots//slot2/")),
                Place::Ai,
                "{tool}"
            );
            assert_eq!(at(tool, "hp", path("/r/app")), Place::Human, "{tool}");
            assert_eq!(at(tool, "hp", path("/r/slotsx")), Place::Human, "{tool}");
            assert_eq!(
                at(tool, "hp", path("/r/slots/../app")),
                Place::Human,
                "{tool}"
            );
            assert_eq!(
                at(tool, "hp", path("/r/slots/web")),
                Place::Human,
                "{tool}: a Human project inside"
            );
            assert_eq!(
                at(tool, "mini", path("/r/slots/slot2")),
                Place::Human,
                "{tool}"
            );
            assert_eq!(
                at(tool, "hp", None),
                Place::Human,
                "{tool}: no folder, no home"
            );
        }
        let defs = [pipeline(json!([agent("a", json!({ "pick": [] }))]))];
        let run = |defs: &[Definition], id: &str| {
            let step = Step {
                action: "run_pipeline".into(),
                machine: String::new(),
                folders: Some(Vec::new()),
            };
            let input = json!({ "id": id });
            of_work_call(&w.seen(), defs, &home, None, "run_pipeline", &input, &step)
        };
        assert_eq!(run(&defs, "p1"), Place::Ai, "a pick lands at home");
        assert_eq!(run(&defs, "p9"), Place::Human, "an unknown pipeline");
        let send = json!({ "machine": "hp", "name": "hp-eng-1301", "text": "yes" });
        let step = Step {
            action: "send_to_session".into(),
            machine: "hp".into(),
            folders: Some(Vec::new()),
        };
        assert_eq!(
            of_work_call(&w.seen(), &[], &home, None, "send_to_session", &send, &step),
            Place::Ai,
            "other tools are placed as before"
        );
    }

    #[test]
    fn a_deploy_step_lands_where_its_work_is() {
        let mut w = world();
        let pull = |url: &str| crate::pulls::PullView {
            url: url.into(),
            state: "open".into(),
            ..crate::pulls::PullView::default()
        };
        w.sessions[0].pull = Some(pull("https://github.com/acme/app/pull/12"));
        w.sessions[1].pull = Some(pull("https://github.com/acme/web/pull/3"));
        w.sessions[1].ticket = "ENG-7".into();
        let on = |w: &World, tool: &str, key: Value| w.call(&[], None, tool, json!({ "key": key }));
        let pull_key = |url: &str| json!({ "kind": "pull", "url": url });
        let ai = pull_key("https://github.com/acme/app/pull/12");
        let human = pull_key("https://github.com/acme/web/pull/3");
        assert_eq!(on(&w, "tick_deploy_step", ai.clone()), Place::Ai);
        assert_eq!(on(&w, "tick_deploy_step", human.clone()), Place::Human);
        assert_eq!(on(&w, "add_deploy_step", human), Place::Human);
        let gone = pull_key("https://github.com/acme/app/pull/99");
        assert_eq!(on(&w, "tick_deploy_step", gone), Place::Human);
        assert_eq!(on(&w, "tick_deploy_step", Value::Null), Place::Human);
        let branch = |machine: &str, path: &str| json!({ "kind": "session", "machine": machine, "path": path, "branch": "main" });
        assert_eq!(
            on(&w, "add_deploy_step", branch("hp", "/r/slots/slot2")),
            Place::Ai
        );
        assert_eq!(
            on(&w, "add_deploy_step", branch("mini", "/r/web")),
            Place::Human
        );
        let ticket = |id: &str| json!({ "kind": "ticket", "id": id });
        assert_eq!(on(&w, "add_deploy_step", ticket("ENG-7")), Place::Human);
        assert_eq!(on(&w, "add_deploy_step", ticket("ENG-8")), Place::Nowhere);
        w.hands
            .take_over("session:hp:hp-eng-1301", Local::now())
            .unwrap();
        assert_eq!(on(&w, "tick_deploy_step", ai), Place::Yours);
    }
}
