use super::*;
use crate::snapshot::Activity;

async fn get_json(r: &Rig, c: &str, url: &str) -> (StatusCode, serde_json::Value) {
    let req = Request::get(url)
        .header(header::COOKIE, c)
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(&r.app, req).await;
    (status, serde_json::from_str(&body).unwrap_or(json!(body)))
}

fn observe(r: &Rig, activity: Activity, screen: &str, minutes_ago: i64) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    for s in snap.sessions.iter_mut() {
        s.activity = activity;
    }
    snap.runs
        .insert("hp:hp-eng-1301".into(), crate::insights::runs::runs(screen));
    let at = chrono::Local::now() - chrono::Duration::minutes(minutes_ago);
    r.app.insights.observe("hp", &snap, at);
}

#[tokio::test]
async fn insights_show_the_timeline_runs_from_the_scrollback_and_a_suggestion() {
    let r = rig();
    let c = cookie(&r.app).await;
    observe(&r, Activity::Active, "⏺ Bash(cargo test)\n", 30);
    observe(
        &r,
        Activity::Blocked,
        "test result: FAILED. 1 passed; 1 failed; 0 ignored\n",
        10,
    );
    r.app
        .remember_task("hp", "hp-eng-1301", "fix the inbox filter");
    r.fake.stub(
        "capture-pane",
        Output::ok_with(
            "⏺ Read(src/inbox.rs)\n⏺ Bash(cargo test)\ntest result: FAILED. 1 passed; 1 failed; 0 ignored\n⏺ Read(src/inbox.rs)\n",
        ),
    );
    let (status, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["live"], true);
    assert_eq!(body["activity"], "idle");
    let t = &body["timeline"];
    assert_eq!(t["started"], false, "it ran before Yardbell watched it");
    let states: Vec<&str> = t["periods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["working", "waiting"]);
    assert_eq!(t["periods"][0]["seconds"], 20 * 60);
    assert!(t["periods"][1]["to"].is_null());
    assert_eq!(t["runs"].as_array().unwrap().len(), 2);
    assert_eq!(t["runs"][1]["ok"], false);
    assert_eq!(
        body["earlier"],
        json!([{ "kind": "tool", "text": "Read: src/inbox.rs" }]),
        "runs Yardbell recorded are not repeated, and the scrollback lists each once"
    );
    let reads = r
        .fake
        .calls()
        .iter()
        .filter(|c| c.join(" ").contains("capture-pane"))
        .map(|c| c.join(" "))
        .collect::<Vec<_>>();
    assert!(reads.iter().all(|c| c.contains("-S -2000")), "{reads:?}");
    assert_eq!(body["task"], "fix the inbox filter");
    let suggest = body["suggest"].as_str().unwrap();
    assert!(suggest.contains("hp-eng-1301 on hp"), "{suggest}");
    assert!(suggest.contains("fix the inbox filter"), "{suggest}");
    assert!(suggest.contains("1 failing test run"), "{suggest}");
    assert!(body.get("from").is_none());

    let (status, body) = get_json(&r, &c, "/sessions/hp/hp-nope/insights").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, _) = get_json(&r, &c, "/sessions/nowhere/hp-eng-1301/insights").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_ended_session_still_has_its_timeline_without_reading_tmux() {
    let r = rig();
    let c = cookie(&r.app).await;
    observe(&r, Activity::Active, "", 5);
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions
        .retain(|s| s.tmux.as_deref() != Some("hp-eng-1301"));
    r.app.insights.observe(
        "hp",
        &snap,
        chrono::Local::now() - chrono::Duration::minutes(1),
    );
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
    let (status, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["live"], false);
    assert!(body["timeline"]["ended"].is_string());
    assert!(!r
        .fake
        .calls()
        .iter()
        .any(|c| c.join(" ").contains("capture-pane")));
    assert!(body["suggest"].as_str().unwrap().contains("It has ended"));
}

#[tokio::test]
async fn task_history_diff_and_restore_over_http() {
    let r = rig();
    let c = cookie(&r.app).await;
    for (text, replacing) in [("run the tests", "null"), ("run all tests", "\"Tests\"")] {
        let body = format!(r#"{{"name":"Tests","text":"{text}","replacing":{replacing}}}"#);
        let (status, _, out) = post_json(&r.app, &c, "/dispatch/tasks", &body).await;
        assert_eq!(status, StatusCode::OK, "{out}");
    }
    let (status, h) = get_json(&r, &c, "/dispatch/tasks/history?name=Tests").await;
    assert_eq!(status, StatusCode::OK, "{h}");
    assert_eq!(h["current"], 2);
    assert_eq!(h["versions"][0]["text"], "run the tests");
    let (status, d) = get_json(&r, &c, "/dispatch/tasks/diff?name=Tests&from=1&to=2").await;
    assert_eq!(status, StatusCode::OK, "{d}");
    assert_eq!(
        d["parts"],
        json!([
            { "op": "same", "text": "run " },
            { "op": "del", "text": "the" },
            { "op": "add", "text": "all" },
            { "op": "same", "text": " tests" },
        ])
    );
    let (status, _, out) = post_json(
        &r.app,
        &c,
        "/dispatch/tasks/versions/restore",
        r#"{"name":"Tests","version":1}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{out}");
    let out: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(out["history"]["current"], 3);
    assert_eq!(out["history"]["versions"][2]["restored"], 1);
    let task = out["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Tests")
        .unwrap();
    assert_eq!(
        (&task["text"], &task["version"]),
        (&json!("run the tests"), &json!(3))
    );
    let (status, _, _) = post_json(
        &r.app,
        &c,
        "/dispatch/tasks/versions/restore",
        r#"{"name":"Tests","version":1}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get_json(&r, &c, "/dispatch/tasks/history?name=Nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn insights_carry_the_sessions_pull_request() {
    let r = rig();
    let c = cookie(&r.app).await;
    observe(&r, Activity::Active, "", 5);
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert!(body["pull"].is_null(), "no pull request known: {body}");

    let snap = r.app.state.snapshot("hp").unwrap();
    let s = snap
        .sessions
        .iter()
        .find(|s| s.tmux.as_deref() == Some("hp-eng-1301"))
        .unwrap();
    let path = snap.folder_paths[&s.folder].clone();
    let view = crate::pulls::PullView {
        forge: "gitlab".into(),
        number: 12,
        url: "https://git.example.com/acme/app/-/merge_requests/12".into(),
        title: "Fix the inbox filter".into(),
        state: "open".into(),
        draft: false,
        review: "approved".into(),
        ci: crate::pulls::Ci::Passing,
        failed: Vec::new(),
        head: String::new(),
        base: String::new(),
        mergeable: crate::pulls::Mergeable::Unknown,
        risk: None,
        risk_why: None,
        tap_approves: false,
        ..Default::default()
    };
    r.app.state.set_pulls(
        [(("hp".to_string(), path, s.branch.clone()), view)]
            .into_iter()
            .collect(),
    );
    let (status, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["pull"]["number"], 12);
    assert_eq!(body["pull"]["forge"], "gitlab");
    assert_eq!(body["pull"]["review"], "approved");
}

fn transcript(prompt: &str, command: &str) -> String {
    let now = chrono::Local::now().to_rfc3339();
    let user = json!({ "type": "user", "timestamp": now, "message": { "content": prompt } });
    let tool = json!({ "type": "assistant", "timestamp": now, "message": { "content": [
        { "type": "tool_use", "name": "Bash", "input": { "command": command } },
        { "type": "tool_use", "name": "Edit", "input": { "file_path": "/r/src/inbox.rs" } },
        { "type": "text", "text": "Working on the inbox filter." },
    ] } });
    format!("100\n{user}\n{tool}\n")
}

fn many_requests(count: usize) -> String {
    let mut lines = vec!["100".to_string()];
    for n in 1..=count {
        let at = chrono::Local::now() - chrono::Duration::minutes(60 - n as i64);
        let at = at.to_rfc3339();
        lines.push(
            json!({ "type": "user", "timestamp": at, "message": { "content": format!("Request {n}") } })
                .to_string(),
        );
        lines.push(
            json!({ "type": "assistant", "timestamp": at, "message": { "content": [{ "type": "text", "text": format!("Answer {n}") }] } })
                .to_string(),
        );
    }
    format!("{}\n", lines.join("\n"))
}

fn asked_in(body: &serde_json::Value) -> Vec<String> {
    let requests = body["requests"].as_array().expect("a list of requests");
    requests
        .iter()
        .map(|r| r["asked"][0].as_str().unwrap().to_string())
        .collect()
}

fn stub_screen(r: &Rig) {
    r.fake.stub(
        "capture-pane",
        Output::ok_with("line one\n\nlast line on screen\n"),
    );
}

fn set_agent(r: &Rig, agent: &str) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    for s in snap.sessions.iter_mut() {
        s.agent = agent.to_string();
    }
    set_snapshot(r, snap);
}

fn set_snapshot(r: &Rig, snap: crate::snapshot::Snapshot) {
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
}

#[tokio::test]
async fn a_request_says_what_happened_in_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    r.fake
        .stub("capture-pane", Output::ok_with("⏺ Read(src/inbox.rs)\n"));
    observe(&r, Activity::Active, "", 5);
    r.fake.stub(
        "/projects/",
        Output::ok_with(&transcript("Fix the inbox filter", "cargo test")),
    );
    let (status, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["work"].get("moments").is_none());
    let request = &body["requests"][0];
    assert_eq!(request["asked"], json!(["Fix the inbox filter"]));
    assert_eq!(request["answer"], "Working on the inbox filter.");
    assert_eq!(request["did"][0]["what"], "Ran cargo test");
    assert_eq!(request["summary"], "1 command, 1 file");
    assert_eq!(request["open"], true);
    assert_eq!(body["work"]["screen"], "⏺ Read(src/inbox.rs)");
    assert_eq!(body["earlier"], json!([]), "the steps have it");
}

#[tokio::test]
async fn insights_send_the_last_ten_requests_and_say_how_many_are_older() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    stub_screen(&r);
    observe(&r, Activity::Idle, "", 5);
    r.fake
        .stub("/projects/", Output::ok_with(&many_requests(12)));
    let url = "/sessions/hp/hp-eng-1301/insights";
    let (status, body) = get_json(&r, &c, url).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let last: Vec<String> = (3..=12).map(|n| format!("Request {n}")).collect();
    assert_eq!(asked_in(&body), last);
    assert_eq!(body["older"], 2);
    assert_eq!(body["requests"][9]["answer"], "Answer 12");
    let (_, body) = get_json(&r, &c, &format!("{url}?all=1")).await;
    assert_eq!(asked_in(&body).len(), 12);
    assert_eq!(body["older"], 0);
}

#[tokio::test]
async fn a_session_with_no_request_yet_is_not_one_that_cannot_be_read() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    stub_screen(&r);
    r.fake.stub("/projects/", Output::ok_with("0 own\n"));
    let url = "/sessions/hp/hp-eng-1301/insights";
    let (_, body) = get_json(&r, &c, url).await;
    assert_eq!(body["requests"], json!([]), "{body}");
    r.fake.restub("/projects/", Output::failed(1, "no route"));
    let (_, body) = get_json(&r, &c, url).await;
    assert!(body["requests"].is_null(), "{body}");
    assert_eq!(body["work"]["screen"], "line one\n\nlast line on screen");
}

#[tokio::test]
async fn an_ended_session_leaves_out_what_came_after_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    observe(&r, Activity::Active, "", 59);
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions.clear();
    set_snapshot(&r, snap.clone());
    let ended = chrono::Local::now() - chrono::Duration::seconds(55 * 60 + 30);
    r.app.insights.observe("hp", &snap, ended);
    r.fake
        .stub("/projects/", Output::ok_with(&many_requests(12)));
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(
        asked_in(&body).last().unwrap(),
        "Request 5",
        "the same transcript went on in a later session"
    );
    let until = ended.with_timezone(&chrono::Utc) + chrono::Duration::minutes(1);
    let until = until.format("%Y-%m-%dT%H:%M").to_string();
    let asked = r.fake.calls().iter().any(|c| c.join(" ").contains(&until));
    assert!(asked, "it asks for the transcript of that time");
}

#[tokio::test]
async fn a_session_that_never_had_a_request_does_not_show_those_of_an_older_one() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    stub_screen(&r);
    let nobody = crate::snapshot::Snapshot::default();
    let now = chrono::Local::now();
    r.app
        .insights
        .observe("hp", &nobody, now - chrono::Duration::minutes(9));
    observe(&r, Activity::Idle, "", 8);
    let older = many_requests(5);
    r.fake.stub("/projects/", Output::ok_with(&older));
    let url = "/sessions/hp/hp-eng-1301/insights";
    let (_, body) = get_json(&r, &c, url).await;
    assert_eq!(body["requests"], json!([]), "{body}");
    r.fake.restub(
        "/projects/",
        Output::ok_with(&older.replacen("100", "100 own", 1)),
    );
    let (_, body) = get_json(&r, &c, url).await;
    assert_eq!(asked_in(&body).len(), 5, "a resumed session keeps them");
}

#[tokio::test]
async fn saved_secrets_stay_out_of_what_it_is_working_on() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    stub_screen(&r);
    observe(&r, Activity::Active, "", 5);
    let shown = "⏺ Bash(npm test -- --token shh-secret-1)\n";
    observe(&r, Activity::Active, shown, 0);
    r.app.settings.set_secret("tok", "shh-secret-1").unwrap();
    r.app
        .remember_task("hp", "hp-eng-1301", "Log in with shh-secret-1");
    r.fake.stub(
        "/projects/",
        Output::ok_with(&transcript("Use shh-secret-1", "curl shh-secret-1")),
    );
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    let request = &body["requests"][0];
    assert_eq!(request["asked"][0], "Use (hidden)");
    assert_eq!(request["did"][0]["what"], "Ran curl (hidden)");
    let tests = &body["timeline"]["runs"];
    assert!(tests[0]["text"].as_str().unwrap().contains("(hidden)"));
    assert_eq!(body["task"], "Log in with (hidden)");
    assert!(!body.to_string().contains("shh-secret-1"), "{body}");
}

#[tokio::test]
async fn another_agent_shows_the_end_of_its_terminal() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "codex");
    stub_screen(&r);
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(body["work"]["screen"], "line one\n\nlast line on screen");
    assert!(body["requests"].is_null());
    let asked = r
        .fake
        .calls()
        .iter()
        .any(|c| c.join(" ").contains("/projects/"));
    assert!(!asked, "it has no Claude transcript to read");
}

#[tokio::test]
async fn claude_with_no_transcript_falls_back_to_its_terminal() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    stub_screen(&r);
    r.fake.stub("/projects/", Output::ok_with(""));
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(body["work"]["screen"], "line one\n\nlast line on screen");
}

#[tokio::test]
async fn sessions_sharing_a_folder_say_so() {
    let r = rig();
    let c = cookie(&r.app).await;
    let mut snap = r.app.state.snapshot("hp").unwrap();
    let mut other = snap.sessions[0].clone();
    other.tmux = Some("hp-other".into());
    other.pid += 1;
    snap.sessions.push(other);
    for s in snap.sessions.iter_mut() {
        s.agent = "claude".into();
    }
    set_snapshot(&r, snap);
    stub_screen(&r);
    let lines = transcript("Go", "ls");
    r.fake.stub("/projects/", Output::ok_with(&lines));
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(body["work"]["shared"], true);
    r.fake.restub(
        "/projects/",
        Output::ok_with(&lines.replacen("100", "100 own", 1)),
    );
    let (_, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(body["work"]["shared"], false, "it is certainly this one's");
}

#[tokio::test]
async fn an_ended_session_still_finds_its_transcript() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_agent(&r, "claude");
    observe(&r, Activity::Active, "", 30);
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions.clear();
    set_snapshot(&r, snap.clone());
    r.app.insights.observe("hp", &snap, chrono::Local::now());
    r.fake.stub(
        "/projects/",
        Output::ok_with(&transcript("Fix the inbox filter", "ls")),
    );
    let (status, body) = get_json(&r, &c, "/sessions/hp/hp-eng-1301/insights").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["live"], false);
    assert_eq!(asked_in(&body), ["Fix the inbox filter"]);
}
