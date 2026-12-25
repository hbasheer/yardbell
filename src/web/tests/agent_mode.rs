use super::*;
use crate::agent_mode::Mode;

async fn post(r: &Rig, url: &str, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    let (status, _, text) = post_json(&r.app, &c, url, &body.to_string()).await;
    (status, serde_json::from_str(&text).unwrap_or(json!(text)))
}

fn yml(r: &Rig) -> std::path::PathBuf {
    r._dir.path().join("yardbell.yml")
}

pub(super) fn with_projects(r: &Rig, paths: &[&str]) {
    let mut cfg = Config::load(&yml(r)).unwrap();
    for p in paths {
        cfg.projects.add("hp", p);
    }
    cfg.save(&yml(r)).unwrap();
}

fn answer(result: &serde_json::Value) -> serde_json::Value {
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    serde_json::from_str(text).unwrap_or(json!(text))
}

#[tokio::test]
async fn the_mode_is_saved_for_one_project() {
    let r = rig();
    with_projects(&r, &["/r/web", "/r/app"]);
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "ai" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["mode"], "ai");
    assert_eq!(body["kept"], 0);
    let text = std::fs::read_to_string(yml(&r)).unwrap();
    assert_eq!(text.matches("mode: ai").count(), 1, "{text}");
    let cfg = Config::load(&yml(&r)).unwrap();
    let web = cfg.projects.get("hp:/r/web").unwrap();
    assert_eq!(web.mode, Some(Mode::Ai));
    assert_eq!(cfg.projects.get("hp:/r/app").unwrap().mode, None);

    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "human" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["mode"], "human");
    assert!(std::fs::read_to_string(yml(&r))
        .unwrap()
        .contains("mode: human"));
}

#[tokio::test]
async fn an_unknown_project_or_mode_is_refused() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/none", "mode": "ai" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.to_string().contains("there is no such project"),
        "{body}"
    );
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "robot" }),
    )
    .await;
    assert!(status.is_client_error(), "{status} {body}");
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("mode:"));
}

#[tokio::test]
async fn dispatch_cannot_change_a_mode() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    for area in ["projects", "agent_mode"] {
        let value = json!({ "added": [{ "machine": "hp", "path": "/r/web", "mode": "ai" }] });
        let err = crate::mcp_change::apply(&r.app.settings, area, value, &[]).unwrap_err();
        assert!(
            err.contains("cannot be changed through tools"),
            "{area}: {err}"
        );
    }
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("mode:"));
}

#[tokio::test]
async fn dispatch_reads_the_modes() {
    let r = rig();
    with_projects(&r, &["/r/web", "/r/app"]);
    post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "ai" }),
    )
    .await;
    post(&r, "/api/agent-mode", json!({ "takes": { "at_once": 3 } })).await;
    mcp_on(&r);
    let result = tool_call(&r, "read_settings", json!({ "area": "agent_mode" })).await;
    assert_eq!(result["isError"], false, "{result}");
    let value = &answer(&result)["value"];
    let projects = value["projects"].as_array().unwrap();
    let web = projects.iter().find(|p| p["path"] == "/r/web").unwrap();
    assert_eq!(web["mode"], "ai");
    assert_eq!(web["machine"], "hp");
    assert_eq!(web["name"], "web");
    assert_eq!(web["chosen"], "ai");
    let app = projects.iter().find(|p| p["path"] == "/r/app").unwrap();
    assert_eq!(app["mode"], "human");
    assert!(app["chosen"].is_null());
    assert_eq!(value["everywhere"], "human");
    assert_eq!(value["machines"], json!({}));
    assert!(value["linear_to"].is_null());
    assert_eq!(value["takes"]["at_once"], 3);
    assert_eq!(value["takes"]["states"], json!(["Todo"]));
    assert_eq!(value["paused"], false);
    assert_eq!(
        value["change_in"],
        "Settings, Agent mode. Only the person changes it."
    );
}

#[test]
fn dispatch_has_no_tool_that_hands_over_or_pauses() {
    for tool in crate::mcp::tools() {
        let name = tool["name"].as_str().unwrap();
        // The AI's summary of finished work for the person; who drives the work does not change.
        if name == "hand_back" {
            continue;
        }
        for word in ["take_over", "hand", "pause", "mode", "resume"] {
            assert!(!name.contains(word), "{name} has {word}");
        }
    }
}

pub(super) const SLOT: &str = "hp-eng-1301";

// The session already running stays the person's after the switch, so it is handed back.
pub(super) async fn ai_slots(r: &Rig) {
    with_projects(r, &["/r/slots"]);
    let (status, body) = post(
        r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/slots", "mode": "ai" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    r.app
        .hands
        .hand_to_ai(&format!("session:hp:{SLOT}"), "", chrono::Local::now())
        .unwrap();
}

pub(super) async fn state(r: &Rig) -> serde_json::Value {
    let c = cookie(&r.app).await;
    get_json(r, "/state".into(), c).await.1
}

fn driver_of<'a>(state: &'a serde_json::Value, tmux: &str) -> &'a serde_json::Value {
    let sessions = state["sessions"].as_array().unwrap();
    &sessions
        .iter()
        .find(|s| s["tmux"] == tmux)
        .unwrap_or_else(|| panic!("no {tmux} in {state}"))["driver"]
}

fn hands_file(r: &Rig) -> std::path::PathBuf {
    r._dir.path().join("agent_mode.json")
}

fn mode_lines(r: &Rig) -> Vec<crate::journal::Entry> {
    super::activity::logged(r)
        .into_iter()
        .filter(|e| e.what.starts_with("mode.") && e.what != "mode.set")
        .collect()
}

pub(super) fn a_run(id: &str, session: &str) -> crate::pipeline::record::Run {
    use crate::pipeline::record::{Run, RunState, StepState};
    let def = crate::pipeline::templates::all().remove(0);
    let mut run = Run {
        id: id.into(),
        pipeline: def.id.clone(),
        pipeline_name: def.name.clone(),
        definition: Some(def),
        state: RunState::Running,
        step: "build".into(),
        ..Run::default()
    };
    run.steps.insert(
        "build".into(),
        StepState {
            session: session.into(),
            machine: "hp".into(),
            path: "/r/slots/slot2".into(),
            ..StepState::default()
        },
    );
    run
}

pub(super) fn with_levels(r: &Rig, edit: impl FnOnce(&mut crate::agent_mode::AgentMode)) {
    let mut cfg = Config::load(&yml(r)).unwrap();
    edit(&mut cfg.agent_mode);
    cfg.save(&yml(r)).unwrap();
}

#[tokio::test]
async fn a_machine_set_to_ai_marks_its_sessions_in_and_out_of_projects() {
    let r = rig();
    with_levels(&r, |am| {
        am.machines.insert("hp".into(), Mode::Ai);
    });
    let outside = state(&r).await;
    assert_eq!(driver_of(&outside, SLOT), "ai", "{outside}");
    assert_eq!(outside["ai"]["projects"], 1);
    with_projects(&r, &["/r/slots"]);
    let inside = state(&r).await;
    assert_eq!(driver_of(&inside, SLOT), "ai");
    assert_eq!(inside["projects"][0]["mode"], "ai");
    assert!(inside["projects"][0]["chosen"].is_null(), "{inside}");
}

#[tokio::test]
async fn the_ai_count_is_above_zero_when_only_everywhere_is_ai() {
    let r = rig();
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let s = state(&r).await;
    assert_eq!(s["ai"]["projects"], 1, "{s}");
    assert_eq!(driver_of(&s, SLOT), "ai");
}

#[tokio::test]
async fn a_sent_message_takes_over_on_an_ai_machine_outside_a_project() {
    let r = rig();
    with_levels(&r, |am| {
        am.machines.insert("hp".into(), Mode::Ai);
    });
    let c = cookie(&r.app).await;
    r.fake.stub("load-buffer", Output::ok_with(""));
    let url = format!("/sessions/hp/{SLOT}/text");
    let (status, _, body) = post_json(&r.app, &c, &url, SENT).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn the_state_says_the_levels() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    with_levels(&r, |am| {
        am.everywhere = Mode::Ai;
        am.machines.insert("hp".into(), Mode::Human);
        am.linear_to = Some("hp:/r/slots".into());
    });
    let s = state(&r).await;
    assert_eq!(s["ai"]["everywhere"], "ai", "{s}");
    assert_eq!(s["ai"]["machines"]["hp"], "human");
    assert_eq!(s["ai"]["linear_to"], "hp:/r/slots");
    assert_eq!(s["projects"][0]["mode"], "human");
    assert!(s["projects"][0]["chosen"].is_null());
}

#[tokio::test]
async fn running_sessions_stay_yours_when_a_machine_turns_ai() {
    let r = rig();
    assert_eq!(r.app.keep_running_yours(), 0);
    with_levels(&r, |am| {
        am.machines.insert("hp".into(), Mode::Ai);
    });
    assert_eq!(r.app.keep_running_yours(), 1);
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
    let later = a_run("r2", "hp-later");
    let cfg = r.app.config().unwrap();
    assert_eq!(
        crate::agent_mode::run_driver(&cfg, &r.app.hands, &later),
        Some(crate::agent_mode::Driver::Ai)
    );
}

#[tokio::test]
async fn deleting_a_human_project_on_an_ai_machine_keeps_its_sessions_yours() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/slots", "mode": "human" }),
    )
    .await;
    with_levels(&r, |am| {
        am.machines.insert("hp".into(), Mode::Ai);
    });
    assert_eq!(r.app.keep_running_yours(), 0);
    let (status, _) = post(&r, "/api/projects/delete", json!({ "id": "hp:/r/slots" })).await;
    assert_eq!(status, StatusCode::OK);
    r.app.keep_running_yours();
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn a_machine_added_while_everywhere_is_ai_keeps_its_sessions_yours() {
    let r = rig();
    let mut full = Config::load(&yml(&r)).unwrap();
    full.agent_mode.everywhere = Mode::Ai;
    let mut without = full.clone();
    without.machines.retain(|m| m.name != "hp");
    without.save(&yml(&r)).unwrap();
    assert_eq!(r.app.keep_running_yours(), 0);
    full.save(&yml(&r)).unwrap();
    assert_eq!(r.app.keep_running_yours(), 1);
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

fn seen_again(r: &Rig, snap: Snapshot) {
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
}

#[tokio::test]
async fn a_machine_whose_sessions_show_after_it_was_added_keeps_them_yours() {
    let r = rig();
    let snap = r.app.state.snapshot("hp").unwrap();
    let mut full = Config::load(&yml(&r)).unwrap();
    full.agent_mode.everywhere = Mode::Ai;
    let mut without = full.clone();
    without.machines.retain(|m| m.name != "hp");
    without.save(&yml(&r)).unwrap();
    r.app.state.remove_machine("hp");
    assert_eq!(r.app.keep_running_yours(), 0);
    full.save(&yml(&r)).unwrap();
    assert_eq!(r.app.keep_running_yours(), 0, "nothing of hp was seen yet");
    seen_again(&r, snap);
    assert_eq!(r.app.keep_running_yours(), 1);
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn a_known_machine_seen_again_keeps_the_ai_s_sessions() {
    let r = rig();
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let snap = r.app.state.snapshot("hp").unwrap();
    assert_eq!(r.app.keep_running_yours(), 0);
    r.app.state.remove_machine("hp");
    assert_eq!(r.app.keep_running_yours(), 0);
    seen_again(&r, snap);
    assert_eq!(r.app.keep_running_yours(), 0);
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

fn out_of_reach_at_the_start(r: &Rig) -> Snapshot {
    let snap = r.app.state.snapshot("hp").unwrap();
    r.app.state.remove_machine("hp");
    assert_eq!(
        r.app.keep_running_yours(),
        0,
        "the first look only remembers"
    );
    snap
}

#[tokio::test]
async fn a_machine_out_of_reach_at_the_start_keeps_its_sessions_yours_after_a_switch() {
    let r = rig();
    let snap = out_of_reach_at_the_start(&r);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert_eq!(r.app.keep_running_yours(), 0, "nothing of hp was seen yet");
    seen_again(&r, snap);
    assert_eq!(r.app.keep_running_yours(), 1);
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn a_machine_out_of_reach_that_was_human_for_a_while_keeps_its_sessions_yours() {
    let r = rig();
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let snap = out_of_reach_at_the_start(&r);
    with_levels(&r, |am| {
        am.machines.insert("hp".into(), Mode::Human);
    });
    assert_eq!(r.app.keep_running_yours(), 0);
    with_levels(&r, |am| {
        am.machines.remove("hp");
    });
    assert_eq!(r.app.keep_running_yours(), 0);
    seen_again(&r, snap);
    assert_eq!(r.app.keep_running_yours(), 1);
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn a_run_on_a_machine_out_of_reach_is_kept_yours_once() {
    let r = rig();
    r.app.pipelines.put(a_run("r1", "hp-other"));
    let snap = out_of_reach_at_the_start(&r);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert_eq!(r.app.keep_running_yours(), 1);
    with_projects(&r, &["/r/other"]);
    assert_eq!(r.app.keep_running_yours(), 0, "the run is yours already");
    seen_again(&r, snap);
    assert_eq!(r.app.keep_running_yours(), 1, "the session that shows now");
    assert_eq!(
        r.app.hands.get("run:r1").map(|h| h.driver),
        Some(crate::agent_mode::Driver::You)
    );
}

#[tokio::test]
async fn runs_the_ai_got_after_a_switch_stay_its_own_once_the_machine_shows() {
    use crate::agent_mode::Driver;
    let r = rig();
    r.app.pipelines.put(a_run("r1", "hp-other"));
    let snap = out_of_reach_at_the_start(&r);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert_eq!(r.app.keep_running_yours(), 1);
    r.app
        .hands
        .hand_to_ai("run:r1", "", chrono::Local::now())
        .unwrap();
    r.app.pipelines.put(a_run("r2", "hp-later"));
    with_projects(&r, &["/r/other"]);
    assert_eq!(r.app.keep_running_yours(), 0);
    seen_again(&r, snap);
    r.app.keep_running_yours();
    let driver = |key: &str| r.app.hands.get(key).map(|h| h.driver);
    assert_eq!(driver("run:r1"), Some(Driver::Ai), "handed to the AI");
    assert_eq!(driver("run:r2"), None, "started after the switch");
}

#[tokio::test]
async fn a_machine_out_of_reach_at_the_start_keeps_the_ai_s_sessions_when_nothing_changed() {
    let r = rig();
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let snap = out_of_reach_at_the_start(&r);
    with_projects(&r, &["/r/other"]);
    assert_eq!(r.app.keep_running_yours(), 0);
    seen_again(&r, snap);
    assert_eq!(r.app.keep_running_yours(), 0);
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

#[tokio::test]
async fn undo_that_turns_a_machine_ai_keeps_its_sessions_yours() {
    let r = rig();
    let set = |mode: Mode| {
        r.app
            .settings
            .change(|cfg| {
                cfg.agent_mode.machines.insert("hp".into(), mode);
                Ok(())
            })
            .unwrap();
        r.app.keep_running_yours()
    };
    assert_eq!(set(Mode::Ai), 0, "the first look only remembers");
    assert_eq!(set(Mode::Human), 0);
    r.app.settings.undo().unwrap();
    assert_eq!(r.app.keep_running_yours(), 1);
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn the_first_look_after_a_start_changes_nothing() {
    let r = rig();
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert_eq!(r.app.keep_running_yours(), 0);
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    assert!(!hands_file(&r).exists());
}

#[tokio::test]
async fn the_everywhere_and_machine_levels_are_saved() {
    let r = rig();
    let (status, body) = post(&r, "/api/agent-mode", json!({ "everywhere": "ai" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kept"], 1, "{body}");
    assert_eq!(
        Config::load(&yml(&r)).unwrap().agent_mode.everywhere,
        Mode::Ai
    );
    let (status, _) = post(
        &r,
        "/api/agent-mode",
        json!({ "machines": { "hp": "human" } }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cfg = Config::load(&yml(&r)).unwrap();
    assert_eq!(cfg.agent_mode.machines.get("hp"), Some(&Mode::Human));
    assert_eq!(cfg.agent_mode.everywhere, Mode::Ai, "a key left out stays");
    let (status, _) = post(&r, "/api/agent-mode", json!({ "machines": { "hp": null } })).await;
    assert_eq!(status, StatusCode::OK);
    assert!(Config::load(&yml(&r))
        .unwrap()
        .agent_mode
        .machines
        .is_empty());
    let (status, body) = post(
        &r,
        "/api/agent-mode",
        json!({ "machines": { "nope": "ai" } }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.to_string().contains("there is no machine nope"),
        "{body}"
    );
}

#[tokio::test]
async fn a_project_can_go_back_to_as_its_machine() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "ai" }),
    )
    .await;
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": null }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["mode"].is_null(), "{body}");
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("mode:"));
}

#[tokio::test]
async fn linear_tickets_go_to_one_project() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    let (status, body) = post(&r, "/api/agent-mode", json!({ "linear_to": "hp:/r/web" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        Config::load(&yml(&r))
            .unwrap()
            .agent_mode
            .linear_to
            .as_deref(),
        Some("hp:/r/web")
    );
    let (status, _) = post(&r, "/api/agent-mode", json!({ "linear_to": "hp:/r/none" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = post(&r, "/api/agent-mode", json!({ "linear_to": null })).await;
    assert_eq!(status, StatusCode::OK);
    assert!(Config::load(&yml(&r))
        .unwrap()
        .agent_mode
        .linear_to
        .is_none());
    post(&r, "/api/agent-mode", json!({ "linear_to": "hp:/r/web" })).await;
    let (status, body) = post(&r, "/api/projects/delete", json!({ "id": "hp:/r/web" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(Config::load(&yml(&r))
        .unwrap()
        .agent_mode
        .linear_to
        .is_none());
}

#[tokio::test]
async fn the_agent_mode_page_saves_what_the_ai_takes() {
    let r = rig();
    assert_eq!(
        state(&r).await["ai"]["takes"],
        json!({ "states": ["Todo"], "at_once": 2 })
    );
    let takes =
        json!({ "states": ["Todo", "Ready"], "filter": { "teams": ["COM"] }, "at_once": 3 });
    let (status, body) = post(&r, "/api/agent-mode", json!({ "takes": takes })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(state(&r).await["ai"]["takes"], takes);
    let all = super::activity::logged(&r);
    let set: Vec<&str> = all
        .iter()
        .filter(|e| e.what == "mode.set")
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(
        set,
        ["The AI takes Linear tickets in Todo, Ready, only with the team COM, 3 at once"],
        "{all:?}"
    );
    let saved = std::fs::read_to_string(yml(&r)).unwrap();
    let (status, _) = post(&r, "/api/agent-mode", json!({ "takes": { "at_once": 9 } })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_to_string(yml(&r)).unwrap(), saved);
    let (status, _) = post(&r, "/api/agent-mode", json!({ "takes": {} })).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("takes"));
}

#[tokio::test]
async fn removing_a_machine_forgets_its_mode() {
    let r = rig();
    let mut cfg = Config::load(&yml(&r)).unwrap();
    cfg.projects.add("pro", "/r/far");
    cfg.agent_mode.machines.insert("pro".into(), Mode::Ai);
    cfg.agent_mode.linear_to = Some("pro:/r/far".into());
    cfg.save(&yml(&r)).unwrap();
    let c = cookie(&r.app).await;
    let req = Request::post("/machines/pro/remove")
        .header(header::COOKIE, c)
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(&r.app, req).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("left unchanged"), "{body}");
    let cfg = Config::load(&yml(&r)).unwrap();
    assert!(cfg.machine("pro").is_none(), "{body}");
    assert!(cfg.agent_mode.machines.is_empty());
    assert!(cfg.agent_mode.linear_to.is_none());
}

#[tokio::test]
async fn a_mode_change_writes_one_line_and_no_generic_one() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "ai" }),
    )
    .await;
    post(&r, "/api/agent-mode", json!({ "machines": { "hp": "ai" } })).await;
    post(
        &r,
        "/api/agent-mode",
        json!({ "everywhere": "ai", "linear_to": "hp:/r/web" }),
    )
    .await;
    let all = super::activity::logged(&r);
    let set: Vec<&str> = all
        .iter()
        .filter(|e| e.what == "mode.set")
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(
        set,
        [
            "Set web to AI",
            "Set hp to AI",
            "Set everywhere to AI",
            "Linear tickets go to web"
        ],
        "{all:?}"
    );
    assert!(!all.iter().any(|e| e.what == "settings.changed"), "{all:?}");
    post(
        &r,
        "/api/projects/rename",
        json!({ "id": "hp:/r/web", "name": "Web" }),
    )
    .await;
    assert!(super::activity::logged(&r)
        .iter()
        .any(|e| e.what == "settings.changed"));
}

#[tokio::test]
async fn state_marks_sessions_only_in_ai_projects() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    let before = state(&r).await;
    assert!(driver_of(&before, SLOT).is_null(), "{before}");
    assert_eq!(before["ai"]["projects"], 0);
    ai_slots(&r).await;
    let after = state(&r).await;
    assert_eq!(driver_of(&after, SLOT), "ai");
    assert_eq!(after["ai"]["projects"], 1);
    let shown = after["projects"].as_array().unwrap();
    assert_eq!(shown[0]["mode"], "ai");
}

#[tokio::test]
async fn running_sessions_stay_yours_when_a_project_turns_ai() {
    let r = rig();
    r.app.pipelines.put(a_run("r9", "hp-other"));
    with_projects(&r, &["/r/slots"]);
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/slots", "mode": "ai" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kept"], 2, "the session and the run: {body}");
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
    assert_eq!(
        r.app.hands.get("run:r9").map(|h| h.driver),
        Some(crate::agent_mode::Driver::You)
    );
}

const SENT: &str = r#"{"text":"go on","enter":true}"#;

#[tokio::test]
async fn a_sent_message_takes_over_and_journals_it_once() {
    let r = rig();
    ai_slots(&r).await;
    let c = cookie(&r.app).await;
    r.fake.stub("load-buffer", Output::ok_with(""));
    let text = format!("/sessions/hp/{SLOT}/text");
    for _ in 0..3 {
        let (status, _, body) = post_json(&r.app, &c, &text, SENT).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
    let lines = mode_lines(&r);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].what, "mode.taken");
    assert_eq!(
        lines[0].text,
        format!("Took over {SLOT} by sending it a message")
    );
    assert_eq!(lines[0].who, crate::journal::Who::You);
    assert_eq!(lines[0].session, SLOT);

    r.app
        .hands
        .hand_to_ai(&format!("session:hp:{SLOT}"), "", chrono::Local::now())
        .unwrap();
    let (status, _, body) = post_json(&r.app, &c, &text, SENT).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
    assert_eq!(mode_lines(&r).len(), 2);

    r.app
        .hands
        .hand_to_ai(&format!("session:hp:{SLOT}"), "", chrono::Local::now())
        .unwrap();
    let cfg = r.app.config().unwrap();
    r.app.typed_in(&cfg, "hp", SLOT);
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "you",
        "the terminal's typing"
    );
}

#[tokio::test]
async fn typing_where_nothing_changes_writes_nothing() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    let c = cookie(&r.app).await;
    r.fake.stub("load-buffer", Output::ok_with(""));
    let url = format!("/sessions/hp/{SLOT}/text");
    post_json(&r.app, &c, &url, SENT).await;
    assert!(!hands_file(&r).exists(), "a Human project writes nothing");

    ai_slots(&r).await;
    post_json(&r.app, &c, &url, SENT).await;
    let first = std::fs::metadata(hands_file(&r))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    for _ in 0..5 {
        post_json(&r.app, &c, &url, SENT).await;
    }
    let after = std::fs::metadata(hands_file(&r))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(first, after);
    assert_eq!(mode_lines(&r).len(), 1);
}

#[tokio::test]
async fn a_dispatch_message_or_a_now_answer_does_not_take_over() {
    let r = rig();
    ai_slots(&r).await;
    let id = dispatch_conversation(&r).await;
    let send = json!({ "machine": "hp", "name": SLOT, "text": "go on" });
    dispatch_tool(&r, Some(&id), "send_to_session", send).await;
    let step = last_event(&r, &id)["id"].as_str().unwrap().to_string();
    let c = cookie(&r.app).await;
    let url = format!("/dispatch/conversations/{id}/actions/{step}");
    let (status, _) = step_post(&r, &c, &url, json!({ "decision": "approve" })).await;
    assert_eq!(status, StatusCode::OK);
    let body = json!({ "machine": "hp", "name": SLOT, "state": "x", "key": "1" });
    step_post(&r, &c, "/api/now/answer", body).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    assert!(mode_lines(&r).is_empty());
}

#[tokio::test]
async fn a_session_of_a_run_hands_over_the_run() {
    let r = rig();
    ai_slots(&r).await;
    r.app.pipelines.put(a_run("r1", SLOT));
    r.app.fenced.mark("hp", SLOT, chrono::Local::now()).unwrap();
    let c = cookie(&r.app).await;
    let take = format!("/sessions/hp/{SLOT}/take-over");
    let (status, _, body) = post_json(&r.app, &c, &take, "{}").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("\"you\""), "{body}");
    assert_eq!(
        r.app.hands.get("run:r1").map(|h| h.driver),
        Some(crate::agent_mode::Driver::You)
    );
    let line = mode_lines(&r).pop().unwrap();
    assert_eq!(line.text, format!("Took over {SLOT}"));

    let (status, _, body) = post_json(
        &r.app,
        &c,
        "/api/runs/r1/hand-to-ai",
        r#"{"line":"finish the tests"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hand = r.app.hands.get("run:r1").unwrap();
    assert_eq!(hand.driver, crate::agent_mode::Driver::Ai);
    assert_eq!(hand.line, "finish the tests");
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    let shown = state(&r).await;
    let slot = shown["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["tmux"] == SLOT)
        .unwrap()
        .clone();
    assert_eq!(slot["line"], "finish the tests", "{slot}");
    let (_, one) = get_json(&r, "/api/runs/r1".into(), c.clone()).await;
    assert_eq!(one["line"], "finish the tests", "{one}");
    let line = mode_lines(&r).pop().unwrap();
    assert_eq!(line.what, "mode.handed");
    assert_eq!(
        line.text,
        format!("Handed {SLOT} to the AI: finish the tests")
    );

    let (status, _, body) = post_json(&r.app, &c, "/api/runs/r1/take-over", "{}").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let long = json!({ "line": "x".repeat(501) }).to_string();
    let hand = format!("/sessions/hp/{SLOT}/hand-to-ai");
    let (status, _, body) = post_json(&r.app, &c, &hand, &long).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body.contains("Keep the line under 500 characters."),
        "{body}"
    );
    let (status, _, _) = post_json(&r.app, &c, "/api/runs/nope/take-over", "{}").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn hand_to_ai_where_the_ai_does_not_work_is_refused() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    let c = cookie(&r.app).await;
    for route in ["hand-to-ai", "take-over"] {
        let url = format!("/sessions/hp/{SLOT}/{route}");
        let (status, _, body) = post_json(&r.app, &c, &url, "{}").await;
        assert_eq!(status, StatusCode::CONFLICT, "{route}: {body}");
        assert!(
            body.contains(&format!(
                "{SLOT} is not where the AI works. Choose where it works in Settings, Agent mode."
            )),
            "{body}"
        );
    }
    assert!(!hands_file(&r).exists());
}

#[tokio::test]
async fn runs_and_list_sessions_say_who_drives() {
    let r = rig();
    ai_slots(&r).await;
    r.app.pipelines.put(a_run("r1", SLOT));
    let c = cookie(&r.app).await;
    let (_, runs) = get_json(&r, "/api/runs".into(), c.clone()).await;
    let run = runs["runs"]
        .as_array()
        .or(runs.as_array())
        .unwrap()
        .iter()
        .find(|x| x["id"] == "r1")
        .unwrap()
        .clone();
    assert_eq!(run["driver"], "ai", "{run}");
    mcp_on(&r);
    let listed = tool_call(&r, "list_sessions", json!({})).await;
    let listed = answer(&listed);
    let slot = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["tmux"] == SLOT)
        .unwrap();
    assert_eq!(slot["driver"], "ai", "{slot}");
}

async fn delete(r: &Rig, url: &str) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    let req = Request::delete(url)
        .header(header::COOKIE, c)
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .unwrap();
    let (status, _, text) = send(&r.app, req).await;
    (status, serde_json::from_str(&text).unwrap_or(json!(text)))
}

#[tokio::test]
async fn pause_and_resume_are_kept_and_journaled() {
    let r = rig();
    ai_slots(&r).await;
    let (status, body) = post(&r, "/api/ai-pause", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["since"].as_str().is_some_and(|s| !s.is_empty()),
        "{body}"
    );
    let shown = state(&r).await;
    assert_eq!(shown["ai"]["paused"]["since"], body["since"]);
    let file = r._dir.path().join("ai_pause.json");
    assert!(
        crate::stop::Stop::load_as(file.clone(), "the AI pause").is_on(),
        "the pause is kept on disk"
    );
    let (status, again) = post(&r, "/api/ai-pause", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        again["since"], body["since"],
        "a second pause keeps the first time"
    );

    let (status, body) = delete(&r, "/api/ai-pause").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["resumed"], true);
    assert!(state(&r).await["ai"]["paused"].is_null());
    assert!(!file.exists());
    let said: Vec<(String, String)> = mode_lines(&r)
        .into_iter()
        .map(|e| (e.what, e.text))
        .collect();
    assert_eq!(
        said,
        [
            ("mode.paused".to_string(), "Paused the AI".to_string()),
            ("mode.resumed".to_string(), "Resumed the AI".to_string()),
        ]
    );
    for e in mode_lines(&r) {
        assert_eq!(e.who, crate::journal::Who::You);
    }
    delete(&r, "/api/ai-pause").await;
    assert_eq!(
        mode_lines(&r).len(),
        2,
        "resuming what is not paused says nothing"
    );
}

#[tokio::test]
async fn the_pause_stops_no_session() {
    let r = rig();
    ai_slots(&r).await;
    let before = r.fake.calls().len();
    post(&r, "/api/ai-pause", json!({})).await;
    delete(&r, "/api/ai-pause").await;
    let after: Vec<String> = r.fake.calls()[before..]
        .iter()
        .map(|c| c.join(" "))
        .collect();
    assert!(
        !after
            .iter()
            .any(|c| c.contains("kill-session") || c.contains("send-keys") || c.contains("kill ")),
        "{after:?}"
    );
    assert!(!r.app.stop.is_on(), "the emergency stop is not the pause");
}

#[tokio::test]
async fn dispatch_reads_the_pause() {
    let r = rig();
    mcp_on(&r);
    post(&r, "/api/ai-pause", json!({})).await;
    let result = tool_call(&r, "read_settings", json!({ "area": "agent_mode" })).await;
    assert_eq!(answer(&result)["value"]["paused"], true, "{result}");
}

fn viewer(r: &Rig) -> crate::web::term::Control {
    let m = r.app.config().unwrap().machine("hp").unwrap().clone();
    crate::web::control(r.app.clone(), m, SLOT.into(), "v".into())
}

async fn typed(terminal: &crate::web::term::Control, frames: &[&str]) {
    for f in frames {
        terminal.send(crate::web::term::Job::Typed).unwrap();
        terminal
            .send(crate::web::term::Job::Input(f.as_bytes().to_vec()))
            .unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}

fn asking(r: &Rig) {
    seen_as(r, |s| s.activity = crate::snapshot::Activity::Blocked);
}

fn seen_as(r: &Rig, change: impl FnOnce(&mut crate::snapshot::Session)) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    change(&mut snap.sessions[0]);
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
}

#[tokio::test]
async fn opening_focusing_and_scrolling_a_terminal_keep_it_with_the_ai() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    terminal.send(crate::web::term::Job::View(true)).unwrap();
    terminal.send(crate::web::term::Job::Typed).unwrap();
    terminal.send(crate::web::term::Job::Lines(-3)).unwrap();
    typed(
        &terminal,
        &[
            "\x1b[?1;2c",
            "\x1b[>0;276;0c",
            "\x1b]10;rgb:1f1f/2323/2828\x1b\\",
            "\x1b]11;rgb:ffff/ffff/ffff\x1b\\",
            "\x1b[I",
            "\x1b[<0;12;5M",
            "\x1b[<0;12;5m",
            "\r",
        ],
    )
    .await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    assert!(mode_lines(&r).is_empty());
}

#[tokio::test]
async fn keys_that_act_without_a_message_keep_it_with_the_ai() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    typed(&terminal, &["\x03", "\r", "\x1b", "\r", "\x1b[B", "\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "ai",
        "Ctrl+C, Esc, arrows"
    );
    asking(&r);
    typed(&terminal, &["1", "y", "\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "a prompt's answer");
    assert!(mode_lines(&r).is_empty());
}

#[tokio::test]
async fn a_phone_answer_keeps_it_with_the_ai_and_still_reaches_the_session() {
    let r = rig();
    ai_slots(&r).await;
    let c = cookie(&r.app).await;
    r.fake.stub("send-keys", Output::ok_with(""));
    let url = format!("/sessions/hp/{SLOT}/keys");
    for keys in ["1", "y"] {
        let body = json!({ "keys": keys }).to_string();
        let (status, _, body) = post_json(&r.app, &c, &url, &body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let sent: Vec<String> = r
        .fake
        .calls()
        .iter()
        .map(|c| c.join(" "))
        .filter(|c| c.contains("send-keys"))
        .collect();
    assert!(
        sent[0].contains("-l '1'") && sent[1].contains("-l 'y'"),
        "{sent:?}"
    );
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

#[tokio::test]
async fn text_typed_and_not_sent_keeps_it_with_the_ai_until_enter() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    typed(&terminal, &["f", "i", "x", " it"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    typed(&terminal, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
    let lines = mode_lines(&r);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(
        lines[0].text,
        format!("Took over {SLOT} by sending it a message")
    );
}

#[tokio::test]
async fn text_left_in_an_ended_session_does_not_count_in_a_new_one_of_the_same_name() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    r.fake.stub("load-buffer", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    typed(&terminal, &["fix it"]).await;
    let c = cookie(&r.app).await;
    let url = format!("/sessions/hp/{SLOT}/text");
    post_json(&r.app, &c, &url, r#"{"text":"and the notes"}"#).await;
    seen_as(&r, |s| s.pid = 31);
    let again = viewer(&r);
    typed(&again, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "Enter alone");
    typed(&again, &["go\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "you",
        "a message to the new one"
    );
}

async fn keyed(terminal: &crate::web::term::Control, text: &str) {
    let keys: Vec<String> = text.chars().map(String::from).collect();
    typed(
        terminal,
        &keys.iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .await;
}

fn not_asking(r: &Rig) {
    seen_as(r, |s| s.activity = crate::snapshot::Activity::Idle);
}

async fn ai_terminal() -> (Rig, crate::web::term::Control) {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    (r, terminal)
}

#[tokio::test]
async fn unsent_text_then_enter_on_a_prompt_option_keeps_it_with_the_ai() {
    let (r, terminal) = ai_terminal().await;
    keyed(&terminal, "note").await;
    asking(&r);
    typed(&terminal, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

#[tokio::test]
async fn a_digit_pressed_just_before_the_poll_sees_the_prompt_is_no_message() {
    let (r, terminal) = ai_terminal().await;
    typed(&terminal, &["1"]).await;
    asking(&r);
    typed(&terminal, &["\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "ai",
        "Enter on the prompt"
    );
    not_asking(&r);
    typed(&terminal, &["1"]).await;
    typed(&terminal, &["2"]).await;
    typed(&terminal, &["\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "ai",
        "answers to prompts the poll never saw, then Enter"
    );
}

#[tokio::test]
async fn text_typed_key_by_key_after_tab_at_a_prompt_keeps_it_with_the_ai() {
    let (r, terminal) = ai_terminal().await;
    asking(&r);
    typed(&terminal, &["\t"]).await;
    keyed(&terminal, "use the other test").await;
    typed(&terminal, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    not_asking(&r);
    keyed(&terminal, "now fix it").await;
    typed(&terminal, &["\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "you",
        "a message once it asks no more"
    );
}

#[tokio::test]
async fn text_deleted_by_any_key_then_enter_alone_keeps_it_with_the_ai() {
    let cases: [(&str, &[&str]); 6] = [
        ("Ctrl+W", &["\x17"]),
        ("Alt+Backspace", &["\x1b\x7f"]),
        ("Left, Delete", &["\x1b[D", "\x1b[3~"]),
        ("Esc Esc", &["\x1b", "\x1b"]),
        ("Ctrl+K", &["\x1b[H", "\x0b"]),
        ("Alt+D", &["\x1b[H", "\x1bd"]),
    ];
    for (what, deleted) in cases {
        let (r, terminal) = ai_terminal().await;
        keyed(&terminal, "fix").await;
        typed(&terminal, deleted).await;
        typed(&terminal, &["\r"]).await;
        assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "{what}");
    }
    let (r, terminal) = ai_terminal().await;
    typed(
        &terminal,
        &["\x1b[200~fix the login test\x1b[201~", "\x7f", "\r"],
    )
    .await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "ai",
        "Backspace over a paste"
    );
    keyed(&terminal, "fix the tset").await;
    typed(&terminal, &["\x17"]).await;
    keyed(&terminal, "test").await;
    typed(&terminal, &["\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "you",
        "text typed after the cut"
    );
}

#[tokio::test]
async fn alt_with_a_sequence_letter_then_a_message_takes_over() {
    for intro in ["\x1b]", "\x1bP", "\x1b_", "\x1b^", "\x1bX", "\x1b["] {
        let (r, terminal) = ai_terminal().await;
        typed(&terminal, &[intro]).await;
        keyed(&terminal, "go on").await;
        typed(&terminal, &["\r"]).await;
        assert_eq!(driver_of(&state(&r).await, SLOT), "you", "{intro:?}");
    }
}

#[tokio::test]
async fn text_typed_across_a_new_sessions_first_poll_takes_over() {
    let (r, terminal) = ai_terminal().await;
    let mut snap = r.app.state.snapshot("hp").unwrap();
    let session = snap.sessions.remove(0);
    let update = |snap: crate::snapshot::Snapshot| {
        r.app.state.update(MachineStatus {
            name: "hp".into(),
            up: true,
            reason: None,
            snapshot: Some(snap),
            checked_at: chrono::Local::now(),
        })
    };
    update(snap.clone());
    keyed(&terminal, "fix it").await;
    snap.sessions.insert(0, session);
    update(snap);
    typed(&terminal, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn keys_that_clear_the_agents_input_leave_no_message() {
    for (what, key) in [
        ("Ctrl+L", "\x0c"),
        ("Ctrl+S", "\x13"),
        ("Ctrl+_", "\x1f"),
        ("Ctrl+G", "\x07"),
    ] {
        let (r, terminal) = ai_terminal().await;
        keyed(&terminal, "fix it").await;
        typed(&terminal, &[key, "\r"]).await;
        assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "{what}");
    }
}

#[tokio::test]
async fn alt_shift_tab_from_the_key_bar_counts_no_text() {
    let (r, terminal) = ai_terminal().await;
    typed(&terminal, &["\x1b\x1b[Z", "\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    typed(&terminal, &["\x1b\x1b", "\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "Alt+Esc");
}

#[tokio::test]
async fn notes_sent_from_a_message_box_take_over_at_a_prompt_too() {
    let (r, _terminal) = ai_terminal().await;
    r.fake.stub("load-buffer", Output::ok_with(""));
    asking(&r);
    let c = cookie(&r.app).await;
    let url = format!("/sessions/hp/{SLOT}/text");
    let body = r#"{"text":"use the other test","enter":true}"#;
    let (status, _, body) = post_json(&r.app, &c, &url, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn a_session_yardbell_stops_leaves_no_unsent_text_for_the_next_of_its_name() {
    let (r, terminal) = ai_terminal().await;
    r.fake.stub("kill-session", Output::ok_with(""));
    keyed(&terminal, "notes").await;
    let (status, body) = post(&r, &format!("/sessions/hp/{SLOT}/stop"), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let again = viewer(&r);
    typed(&again, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

#[tokio::test]
async fn a_session_yardbell_starts_has_no_unsent_text_of_an_older_one() {
    let (r, terminal) = ai_terminal().await;
    r.fake
        .stub("tmux new", Output::ok_with(&format!("{SLOT}\n")));
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    keyed(&terminal, "notes").await;
    let (status, body) = post(
        &r,
        "/sessions",
        json!({ "machine": "hp", "folder": "slot2", "prompt": "fix the inbox" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    r.app
        .hands
        .hand_to_ai(&format!("session:hp:{SLOT}"), "", chrono::Local::now())
        .unwrap();
    let again = viewer(&r);
    typed(&again, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

async fn end_a_terminal(r: &Rig, keys: &[&str]) {
    use axum::extract::ws::Message;
    use futures::{SinkExt, StreamExt};
    let script = format!("stty raw -echo; head -c {} >/dev/null", keys.len());
    let pty = crate::web::term::spawn(&["bash".into(), "-c".into(), script], 24, 80).unwrap();
    let (mut client, server_rx) = futures::channel::mpsc::unbounded::<Message>();
    let (server_tx, mut out) = futures::channel::mpsc::unbounded::<Message>();
    let bridge = tokio::spawn(crate::web::term::bridge(
        server_tx,
        server_rx,
        pty,
        crate::web::term::EXIT_MESSAGE,
        Some(viewer(r)),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    for key in keys {
        let frame = json!({ "t": "in", "d": key }).to_string();
        client.send(Message::Text(frame.into())).await.unwrap();
    }
    let ended = async { while !matches!(out.next().await, Some(Message::Close(_)) | None) {} };
    tokio::time::timeout(std::time::Duration::from_secs(5), ended)
        .await
        .expect("the terminal to end");
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), bridge).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
}

fn session_is(r: &Rig, has_session: Output) {
    r.fake.stub("has-session", has_session);
    r.fake.restub("tmux", Output::ok_with(""));
}

#[tokio::test]
async fn a_terminal_that_ends_with_its_session_leaves_no_unsent_text() {
    let (r, _terminal) = ai_terminal().await;
    session_is(&r, Output::ok_with("gone"));
    end_a_terminal(&r, &["n", "o", "t", "e", "s"]).await;
    let again = viewer(&r);
    typed(&again, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
}

#[tokio::test]
async fn one_terminal_ending_while_the_session_lives_keeps_what_another_typed() {
    let (r, other) = ai_terminal().await;
    keyed(&other, "fix it").await;
    end_a_terminal(&r, &[]).await;
    typed(&other, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn text_typed_before_a_reconnect_still_counts_after_it() {
    for (what, has_session) in [
        ("the session lives", Output::ok_with("")),
        (
            "the machine cannot be reached",
            Output::failed(255, "ssh: connect to host hp: timed out"),
        ),
    ] {
        let (r, _terminal) = ai_terminal().await;
        session_is(&r, has_session);
        end_a_terminal(&r, &["n", "o", "t", "e", "s"]).await;
        let again = viewer(&r);
        typed(&again, &["\r"]).await;
        assert_eq!(driver_of(&state(&r).await, SLOT), "you", "{what}");
    }
}

#[tokio::test]
async fn pasted_text_sent_with_enter_takes_over() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    typed(&terminal, &["\x1b[200~fix the\rlogin test\x1b[201~"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "a paste alone");
    typed(&terminal, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn notes_pasted_from_a_message_box_and_sent_from_the_terminal_take_over() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    r.fake.stub("load-buffer", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    let c = cookie(&r.app).await;
    let url = format!("/sessions/hp/{SLOT}/text");
    let (status, _, body) = post_json(&r.app, &c, &url, r#"{"text":"go on"}"#).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai", "pasted, not sent");
    typed(&terminal, &["\r"]).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
}

#[tokio::test]
async fn a_terminal_reads_the_mode_at_each_message() {
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let terminal = viewer(&r);
    ai_slots(&r).await;
    typed(&terminal, &["echo hi\r"]).await;
    assert_eq!(
        driver_of(&state(&r).await, SLOT),
        "you",
        "a message after the switch to AI"
    );
    assert_eq!(mode_lines(&r).len(), 1);

    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/slots", "mode": "human" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    r.app
        .hands
        .hand_to_ai(&format!("session:hp:{SLOT}"), "", chrono::Local::now())
        .unwrap();
    typed(&terminal, &["echo hi\r"]).await;
    assert_eq!(
        mode_lines(&r).len(),
        1,
        "a message in a Human project writes nothing"
    );
}

// The whole path from the page: every frame reaches the terminal byte for byte, and only the
// message takes the session over.
#[tokio::test]
async fn a_terminal_gets_every_byte_and_only_a_message_takes_over() {
    use axum::extract::ws::Message;
    use futures::SinkExt;
    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    ai_slots(&r).await;
    let frames = [
        r#"{"t":"resize","rows":30,"cols":90}"#,
        r#"{"t":"view","on":true}"#,
        r#"{"t":"focus"}"#,
        r#"{"t":"scroll","lines":-2}"#,
        r#"{"t":"in","d":"\u001b[?1;2c"}"#,
        r#"{"t":"in","d":"\u001b]11;rgb:ffff/ffff/ffff\u001b\\"}"#,
        r#"{"t":"in","d":"\u0003"}"#,
        r#"{"t":"in","d":"\u001b"}"#,
        r#"{"t":"in","d":"hi"}"#,
    ];
    let want = "\x1b[?1;2c\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x03\x1bhi\r";
    let dir = tempfile::tempdir().unwrap();
    let got = dir.path().join("got");
    let script = format!(
        "stty raw -echo; head -c {} > {}; sleep 5",
        want.len(),
        got.display()
    );
    let pty = crate::web::term::spawn(&["bash".into(), "-c".into(), script], 24, 80).unwrap();
    let (mut client, server_rx) = futures::channel::mpsc::unbounded::<Message>();
    let (server_tx, _out) = futures::channel::mpsc::unbounded::<Message>();
    let bridge = tokio::spawn(crate::web::term::bridge(
        server_tx,
        server_rx,
        pty,
        crate::web::term::EXIT_MESSAGE,
        Some(viewer(&r)),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    for f in frames {
        client.send(Message::Text(f.into())).await.unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(driver_of(&state(&r).await, SLOT), "ai");
    client
        .send(Message::Text(r#"{"t":"in","d":"\r"}"#.into()))
        .await
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::fs::metadata(&got).map_or(true, |m| m.len() < want.len() as u64)
        && std::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(std::fs::read(&got).unwrap(), want.as_bytes());
    assert_eq!(driver_of(&state(&r).await, SLOT), "you");
    drop(client);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), bridge).await;
}
