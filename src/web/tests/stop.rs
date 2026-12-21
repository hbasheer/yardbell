use super::*;
use crate::snapshot::Activity;

fn stopped(r: &Rig) {
    r.app.stop.set("", chrono::Local::now()).unwrap();
}

#[tokio::test]
async fn perform_refuses_work_while_stopped() {
    let r = rig();
    stopped(&r);
    for (tool, input) in [
        (
            "send_to_session",
            json!({ "machine": "hp", "name": "hp-eng-1301", "text": "go on" }),
        ),
        ("run_trigger", json!({ "name": "Tickets" })),
        (
            "push_branch",
            json!({ "machine": "hp", "path": "/r/app", "branch": "main" }),
        ),
    ] {
        let err = crate::mcp::perform(&r.app, tool, input).await.unwrap_err();
        assert_eq!(
            (err.0, err.1.as_str()),
            (StatusCode::CONFLICT, crate::stop::REFUSED),
            "{tool}"
        );
    }
    assert!(!ran(&r, "send-keys"), "{:?}", r.fake.calls());
}

#[tokio::test]
async fn perform_still_stops_sessions_while_stopped() {
    let r = rig();
    r.fake
        .stub("kill-session", crate::shell::Output::ok_with(""));
    stopped(&r);
    crate::mcp::perform(
        &r.app,
        "stop_session",
        json!({ "machine": "hp", "name": "hp-eng-1301" }),
    )
    .await
    .unwrap();
    assert!(ran(&r, "kill-session"), "{:?}", r.fake.calls());
}

#[tokio::test]
async fn a_usage_limit_waits_out_the_stop() {
    let r = rig();
    r.fake.stub("load-buffer", Output::ok_with(""));
    set_rules(
        &r,
        "ask",
        json!([{ "action": "send_to_session", "machine": "hp", "approval": "allow" }]),
    );
    let now = chrono::Utc::now();
    limited(&r, now - chrono::Duration::minutes(1));
    stopped(&r);
    crate::web::limits::round(&r.app, now).await;
    assert!(limit_cards(&r).is_empty());
    assert!(!ran(&r, "load-buffer"));
    r.app.stop.clear().unwrap();
    crate::web::limits::round(&r.app, now).await;
    assert!(
        ran(&r, "load-buffer"),
        "it resumes the session after the stop"
    );
}

#[tokio::test]
async fn no_pull_request_is_reviewed_while_stopped() {
    let r = rig();
    review_sessions(&r, "auto");
    r.fake.stub("tmux new", Output::ok_with("hp-eng-1301-2\n"));
    let mut w = Watch::new(&r, PIN_A);
    stub_pin(&r, PIN_A, "");
    w.push(&r, PIN_A).await;
    stopped(&r);
    w.round(&r).await;
    assert!(asked_by_itself(&r).is_empty());
    r.app.stop.clear().unwrap();
    w.round(&r).await;
    assert_eq!(asked_by_itself(&r).len(), 1, "reviewed once resumed");
}

fn agent(
    machine: &str,
    pid: u32,
    tmux: Option<&str>,
    activity: Activity,
) -> crate::snapshot::Session {
    crate::snapshot::Session {
        machine: machine.into(),
        agent: "claude".into(),
        pid,
        cwd: "/r/app".into(),
        folder: "app".into(),
        branch: "main".into(),
        ticket: "-".into(),
        tmux: tmux.map(str::to_string),
        activity,
        stopped: None,
        resets: None,
    }
}

fn working(r: &Rig, machine: &str, sessions: Vec<crate::snapshot::Session>) {
    let snap = Snapshot {
        sessions,
        ..Default::default()
    };
    r.app.state.update(MachineStatus {
        name: machine.into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
}

async fn press(r: &Rig) -> (StatusCode, Value) {
    let c = cookie(&r.app).await;
    let (status, _, body) =
        post_json(&r.app, &c, "/api/stop", r#"{"why":"tests went wild"}"#).await;
    (status, serde_json::from_str(&body).unwrap_or_default())
}

#[tokio::test]
async fn stop_ends_working_agents_in_tmux_only() {
    let r = rig();
    working(
        &r,
        "hp",
        vec![
            agent("hp", 11, Some("hp-busy"), Activity::Active),
            agent("hp", 12, None, Activity::Active),
            agent("hp", 13, Some("hp-quiet"), Activity::Idle),
            agent("hp", 14, Some("hp-asking"), Activity::Blocked),
        ],
    );
    r.fake.stub("=hp-busy", Output::ok_with(""));
    let (status, body) = press(&r).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["why"], "tests went wild");
    assert_eq!(
        body["agents"],
        json!([{ "machine": "hp", "name": "hp-busy" }])
    );
    assert_eq!(body["failed"], json!([]));
    assert!(ran(&r, "kill-session"), "{:?}", r.fake.calls());
    assert!(!ran(&r, "hp-quiet") && !ran(&r, "hp-asking"));
    assert!(
        !ran(&r, "kill 12"),
        "an agent in the person's own terminal is theirs to stop"
    );
    assert!(r.app.stop.is_on());
}

#[tokio::test]
async fn stop_names_a_machine_it_cannot_reach() {
    let r = rig();
    working(
        &r,
        "hp",
        vec![agent("hp", 11, Some("hp-busy"), Activity::Active)],
    );
    working(
        &r,
        "pro",
        vec![agent("pro", 21, Some("pro-busy"), Activity::Active)],
    );
    r.fake.stub("=hp-busy", Output::ok_with(""));
    let (status, body) = press(&r).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["agents"],
        json!([{ "machine": "hp", "name": "hp-busy" }])
    );
    assert_eq!(body["failed"][0]["machine"], "pro");
    assert_eq!(body["failed"][0]["name"], "pro-busy");
    assert!(
        body["failed"][0]["error"]
            .as_str()
            .unwrap()
            .contains("unstubbed"),
        "{body}"
    );
}

#[tokio::test]
async fn the_state_says_when_stopped_and_resume_clears_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (_, state) = get_json(&r, "/state".into(), c.clone()).await;
    assert_eq!(state["stop"], Value::Null);
    let (status, _) = press(&r).await;
    assert_eq!(status, StatusCode::OK);
    let (_, state) = get_json(&r, "/state".into(), c.clone()).await;
    assert_eq!(state["stop"]["why"], "tests went wild");
    assert!(state["stop"]["since"].is_string());
    let req = Request::delete("/api/stop")
        .header(header::COOKIE, c.clone())
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(&r.app, req).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!r.app.stop.is_on());
    let (_, state) = get_json(&r, "/state".into(), c).await;
    assert_eq!(state["stop"], Value::Null);
}

#[tokio::test]
async fn stop_holds_running_pipeline_steps() {
    use crate::pipeline::record::{RunState, WaitKind};
    let r = rig();
    let mut run = crate::pipeline::engine::tests::at_step("Implement my tickets", "implement");
    run.state_of("implement").session = "hp-busy".into();
    let id = run.id.clone();
    r.app.pipelines.put(run);
    let (status, body) = press(&r).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["runs"], 1);
    let run = r.app.pipelines.run(&id).unwrap();
    assert_eq!(run.state, RunState::Waiting);
    assert_eq!(run.waiting.map(|w| w.kind), Some(WaitKind::Stopped));
}
