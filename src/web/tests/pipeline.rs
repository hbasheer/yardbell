use super::*;
use crate::pipeline::record::{
    Fate, Held, HoldKind, Pause, Place, Run, RunState, Subject, WaitKind, Waiting,
};

async fn call(
    r: &Rig,
    c: &str,
    method: &str,
    url: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(url)
        .header(header::COOKIE, c);
    if body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    let req = req
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let (status, _, text) = send(&r.app, req).await;
    (status, serde_json::from_str(&text).unwrap_or(json!(text)))
}

async fn fake_linear() -> String {
    let app = axum::Router::new().fallback(|| async {
        json!({"data":{"viewer":{"assignedIssues":{"nodes":[
            {"id":"u-1","identifier":"COM-1","title":"Fix login","url":"https://linear.app/c/issue/COM-1","priority":1,"state":{"name":"Todo"}},
            {"id":"u-2","identifier":"COM-2","title":"Docs","url":"https://linear.app/c/issue/COM-2","state":{"name":"In Progress"}}
        ]}}}})
        .to_string()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/graphql")
}

async fn with_linear(r: &Rig) {
    r.app
        .pipelines
        .use_linear(crate::pipeline::linear::Linear::with_url(
            &fake_linear().await,
        ));
    with_linear_key(r);
}

fn with_linear_key(r: &Rig) {
    let mut secrets = r.app.secrets().unwrap();
    secrets
        .set("linear", "lin_api_test", chrono::Utc::now())
        .unwrap();
    secrets.save().unwrap();
}

async fn copy(r: &Rig, c: &str, template: &str) -> String {
    let (status, body) = call(
        r,
        c,
        "POST",
        "/api/pipelines",
        Some(json!({ "template": template })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().to_string()
}

const IMPLEMENT: &str = "Implement my tickets";
const REVIEW: &str = "Review my merge requests";

#[tokio::test]
async fn pipelines_list_with_counts_and_templates() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    run.state = RunState::Waiting;
    r.app.pipelines.put(run);
    let (status, body) = call(&r, &c, "GET", "/api/pipelines", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["templates"],
        json!([IMPLEMENT, REVIEW, "Implement from a diagram"])
    );
    assert_eq!(body["pipelines"][0]["definition"]["id"], id);
    assert_eq!(
        body["pipelines"][0]["runs"],
        json!({ "running": 0, "waiting": 1, "paused": 0, "held": 0, "done": 0 })
    );
    assert_eq!(body["settings"]["per_machine"], 2);
    assert_eq!(body["machines"], json!(["mini", "hp", "pro"]));
    assert!(
        body["gitlab_hosts"].is_array()
            && body["agents"].is_array()
            && body["mcp_servers"].is_array(),
        "{body}"
    );
    let (status, all) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["runs"][0]["pipeline"], id);
    assert_eq!(all["runs"][0]["state"], "waiting");
}

#[tokio::test]
async fn a_save_failing_its_checks_returns_the_problems() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let (status, mut def) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    def["steps"][1]["next"]["pass"] = json!("nowhere");
    let (status, body) = call(&r, &c, "PUT", &format!("/api/pipelines/{id}"), Some(def)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["problems"][0],
        "Implement: its pass line goes to a step that does not exist"
    );
    assert!(body["problems"]
        .as_array()
        .unwrap()
        .contains(&json!("Review is never reached")));
    let (status, body) = call(
        &r,
        &c,
        "POST",
        "/api/pipelines",
        Some(json!({ "template": "Nope" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["problems"], json!(["there is no template named Nope"]));
}

#[tokio::test]
async fn a_definition_is_created_with_a_unique_id() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let (_, mut def) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
    def["name"] = json!("My own");
    let (status, body) = call(
        &r,
        &c,
        "POST",
        "/api/pipelines",
        Some(json!({ "definition": def })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["id"].clone(), body["version"].clone()),
        (json!("my-own"), json!(1))
    );
    assert_eq!(r.app.pipelines.library().list().len(), 2);
}

#[tokio::test]
async fn history_and_restore() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let (_, mut def) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
    def["steps"][1]["name"] = json!("Build it");
    let (status, saved) = call(&r, &c, "PUT", &format!("/api/pipelines/{id}"), Some(def)).await;
    assert_eq!(
        (status, saved["version"].clone()),
        (StatusCode::OK, json!(2))
    );
    let (_, history) = call(&r, &c, "GET", &format!("/api/pipelines/{id}/history"), None).await;
    let versions: Vec<_> = history["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["version"].clone())
        .collect();
    assert_eq!(versions, vec![json!(2), json!(1)]);
    let (status, restored) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/restore"),
        Some(json!({ "version": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(
        (
            restored["version"].clone(),
            restored["steps"][1]["name"].clone()
        ),
        (json!(1), json!("Implement"))
    );
    let (_, history) = call(&r, &c, "GET", &format!("/api/pipelines/{id}/history"), None).await;
    assert_eq!(history["current"], json!(1));
    assert_eq!(
        history["history"].as_array().unwrap().len(),
        2,
        "a restore adds no version"
    );
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/history/1/delete"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap().contains("current version"),
        "{body}"
    );
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/history/2/delete"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["history"].as_array().unwrap().len(), 1);
    assert_eq!(body["current"], json!(1));
}

#[tokio::test]
async fn clearing_pipeline_history_keeps_the_current_version() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    for name in ["Build it", "Ship it"] {
        let (_, mut def) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
        def["steps"][1]["name"] = json!(name);
        call(&r, &c, "PUT", &format!("/api/pipelines/{id}"), Some(def)).await;
    }
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/history/clear"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["removed"], json!(2));
    let versions: Vec<_> = body["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["version"].clone())
        .collect();
    assert_eq!(versions, vec![json!(3)]);
    let (_, def) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(def["steps"][1]["name"], json!("Ship it"));
}

#[tokio::test]
async fn switching_on_checks_the_trigger_and_delete_waits_for_runs_to_end() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, REVIEW).await;
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/enabled"),
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["problems"], json!(["gitlab_reviewer needs a host"]));
    let mr = "https://git.commslayer.com/commslayer/app/-/merge_requests/87";
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/runs"),
        Some(json!({ "prs": [mr] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let pr = &body["runs"][0]["subject"]["pr"];
    assert_eq!(
        (
            pr["number"].clone(),
            pr["forge"].clone(),
            pr["project"].clone()
        ),
        (json!(87), json!("gitlab"), json!("commslayer/app"))
    );
    let (_, runs) = call(&r, &c, "GET", &format!("/api/pipelines/{id}/runs"), None).await;
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    let (status, body) = call(&r, &c, "DELETE", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .ends_with("has 1 run still queued, running or waiting. Drop them first"),
        "{body}"
    );
    let run = runs["runs"][0]["id"].as_str().unwrap();
    let (status, _) = call(&r, &c, "POST", &format!("/api/runs/{run}/drop"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&r, &c, "DELETE", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "still stopping: {body}");
    let mut stopped = r.app.pipelines.run(run).unwrap();
    stopped.pending = None;
    r.app.pipelines.put(stopped);
    let (status, _) = call(&r, &c, "DELETE", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(r.app.pipelines.runs().is_empty());
    let (status, _) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&r, &c, "DELETE", &format!("/api/pipelines/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_pull_request_url_that_is_not_one_is_400() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, REVIEW).await;
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{id}/runs"),
        Some(json!({ "prs": ["https://example.com/nothing"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("is not a GitHub pull request or GitLab merge request link"),
        "{body}"
    );
}

#[tokio::test]
async fn starting_by_tickets_and_a_ticket_already_running() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let (status, body) = call(&r, &c, "GET", "/api/pipelines/tickets", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("the secret linear is not set"),
        "{body}"
    );
    with_linear(&r).await;
    let runs_url = format!("/api/pipelines/{id}/runs");
    let start = |tickets: serde_json::Value| {
        call(
            &r,
            &c,
            "POST",
            &runs_url,
            Some(json!({ "tickets": tickets })),
        )
    };
    let (status, body) = start(json!(["COM-1"])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ticket = &body["runs"][0]["subject"]["ticket"];
    assert_eq!(ticket["item_id"], "u-1");
    assert_eq!(ticket["priority"], 1, "it stands in line as urgent");
    let (status, body) = start(json!(["COM-1"])).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("is already in a run of Implement my tickets"),
        "{body}"
    );
    let (status, tickets) = call(&r, &c, "GET", "/api/pipelines/tickets", None).await;
    assert_eq!(status, StatusCode::OK, "{tickets}");
    assert_eq!(tickets["tickets"][0]["running_in"], json!([id]));
    assert_eq!(tickets["tickets"][1]["running_in"], json!([]));
    let (status, body) = start(json!(["COM-9"])).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("COM-9 is not one of your open tickets"),
        "{body}"
    );
}

#[tokio::test]
async fn run_actions() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    run.state = RunState::Waiting;
    run.step = "implement".into();
    run.waiting = Some(Waiting {
        kind: WaitKind::Stopped,
        step: "implement".into(),
        reason: "Implement failed".into(),
        screen: String::new(),
        tool_hash: String::new(),
    });
    let run_id = run.id.clone();
    r.app.pipelines.put(run);
    let url = |action: &str| format!("/api/runs/{run_id}/{action}");
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &url("answer"),
        Some(json!({ "text": "go" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("is not waiting for an answer"),
        "{body}"
    );
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &url("continue"),
        Some(json!({ "outcome": "pass" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["step"], "review");
    let (status, body) = call(&r, &c, "POST", &url("drop"), None).await;
    assert_eq!(
        (status, body["state"].clone()),
        (StatusCode::OK, json!("dropped"))
    );
    let (status, _) = call(&r, &c, "POST", &url("retry"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&r, &c, "POST", "/api/runs/nope/retry", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_run_that_waits_for_something_else_goes_on_when_the_person_says_so() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    let url = format!("/api/runs/{}/go-on", run.id);
    let (status, body) = call(&r, &c, "POST", &url, Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"]
        .as_str()
        .unwrap()
        .contains("waits for nothing"));

    run.state = RunState::Waiting;
    run.step = "implement".into();
    run.waiting = Some(Waiting {
        kind: WaitKind::WaitsFor,
        step: "implement".into(),
        reason: "Waits for COM-123".into(),
        screen: String::new(),
        tool_hash: String::new(),
    });
    run.state_of("implement").pause = Some(Pause {
        refs: vec!["COM-123".into()],
        ..Pause::default()
    });
    r.app.pipelines.put(run);
    let (_, list) = call(&r, &c, "GET", "/api/pipelines", None).await;
    assert_eq!(
        list["pipelines"][0]["runs"],
        json!({ "running": 0, "waiting": 0, "paused": 1, "held": 0, "done": 0 })
    );
    let (_, state) = call(&r, &c, "GET", "/state", None).await;
    assert_eq!(state["runs_waiting"], 0, "it goes on by itself");

    let body = json!({ "note": "Merged by hand" });
    let (status, body) = call(&r, &c, "POST", &url, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "queued");
    assert_eq!(
        body["steps"]["implement"]["resumed"],
        "The person asks you to go on now. COM-123 is not done yet.\n\nThe person adds: Merged by hand\n\nGo on where you stopped."
    );
}

#[tokio::test]
async fn a_queued_run_starts_next_when_the_person_says_so() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    let url = format!("/api/runs/{}/start-next", run.id);
    run.state = RunState::Running;
    r.app.pipelines.put(run.clone());
    let (status, body) = call(&r, &c, "POST", &url, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"]
        .as_str()
        .unwrap()
        .contains("stands in no line"));

    run.state = RunState::Queued;
    run.held = Some(Held {
        place: 3,
        ..Held::new(
            HoldKind::InLine,
            "hp",
            "3rd in line on hp: 2 of 2 places are in use".into(),
        )
    });
    r.app.pipelines.put(run);
    let (status, body) = call(&r, &c, "POST", &url, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["held"]["reason"],
        "1st in line on hp: 2 of 2 places are in use"
    );
    let (status, _) = call(&r, &c, "POST", "/api/runs/nope/start-next", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn plans_and_agents_come_from_what_yardbell_reads() {
    use crate::pipeline::run::{Live, World};
    let r = rig();
    let ssh = Ssh::new(r._dir.path().join("state6"));
    let forge = Arc::new(crate::pipeline::forge::Forge::new(r.fake.clone(), ssh));
    let cfg = r.app.config().unwrap();
    let live = Live::new(r.app.clone(), cfg, r.app.pipelines.linear(), forge);
    let now = chrono::Local::now();
    assert_eq!(live.plans(&now).agents, vec![], "nothing is known yet");

    let account = r._dir.path().join("account");
    std::fs::create_dir_all(&account).unwrap();
    let sign_in = json!({ "claudeAiOauth": { "accessToken": "fixture" } });
    std::fs::write(account.join(".credentials.json"), sign_in.to_string()).unwrap();
    let resets = (now + chrono::Duration::days(2)).to_rfc3339();
    let figures = json!({
        "five_hour": { "utilization": 12.0, "resets_at": resets },
        "seven_day": { "utilization": 94.0, "resets_at": resets },
    });
    let stand_in = crate::testing::FakeHttp::json(figures).await;
    let account = crate::dispatch::ClaudeAccount {
        url: stand_in.url.clone(),
        dir: Some(account),
        keychain: None,
    };
    let http = reqwest::Client::new();
    r.app.dispatch.refresh_usage(&http, &account).await.unwrap();

    let plans = live.plans(&now);
    let run = Run::default();
    let (plan, window) = plans.holding(&run, 90).expect("the plan is nearly full");
    assert_eq!(
        (plan.agent.as_str(), plan.plan.as_str()),
        ("claude", "Claude")
    );
    assert_eq!((window.limit.as_str(), window.used), ("weekly limit", 94));

    r.fake.stub(
        "agent claude",
        Output::ok_with("agent claude\nagent codex\n"),
    );
    assert_eq!(live.installed_agents("hp").await, ["claude", "codex"]);
    let asked = r.fake.calls().len();
    live.installed_agents("hp").await;
    assert_eq!(r.fake.calls().len(), asked, "it is asked once in a while");
    assert!(live.installed_agents("gone").await.is_empty());
}

async fn linear_with_standings() -> String {
    let app = axum::Router::new().fallback(|body: String| async move {
        let asked: serde_json::Value = serde_json::from_str(&body).unwrap();
        let id = asked["variables"]["id"].as_str().unwrap().to_string();
        let (state, links) = match id.as_str() {
            "COM-5" => ("completed", json!([])),
            "COM-6" => ("canceled", json!([])),
            "COM-7" => ("started", json!([])),
            "COM-8" => ("started", json!([{ "url": "https://github.com/acme/app/pull/8" }])),
            "COM-9" => ("started", json!([{ "url": "https://github.com/acme/app/pull/9" }])),
            _ => {
                return json!({ "data": null, "errors": [{ "message": "Entity not found: Issue" }] })
                    .to_string()
            }
        };
        json!({ "data": { "issue": {
            "identifier": id, "state": { "type": state }, "attachments": { "nodes": links },
        } } })
        .to_string()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/graphql")
}

#[tokio::test]
async fn a_run_looks_at_the_tickets_and_pull_requests_it_waits_for() {
    use crate::pipeline::run::{Live, World};
    let r = rig();
    let linear = crate::pipeline::linear::Linear::with_url(&linear_with_standings().await);
    r.app.pipelines.use_linear(linear);
    let ssh = Ssh::new(r._dir.path().join("state6"));
    let forge = Arc::new(crate::pipeline::forge::Forge::new(r.fake.clone(), ssh));
    let live = || {
        let cfg = r.app.config().unwrap();
        Live::new(r.app.clone(), cfg, r.app.pipelines.linear(), forge.clone())
    };
    let run = Run {
        place: Place {
            machine: "hp".into(),
            ..Place::default()
        },
        ..crate::pipeline::engine::tests::run_of(IMPLEMENT)
    };
    let gone = |why: &str| Fate::Gone(why.to_string());
    let without = live().fate(&run, "COM-5").await;
    assert!(
        matches!(&without, Fate::Gone(why) if why.contains("the secret linear is not set")),
        "{without:?}"
    );
    with_linear_key(&r);

    let pull = |number: u64, title: &str, state: &str| -> crate::pulls::PullView {
        serde_json::from_value(json!({
            "forge": "github", "number": number, "title": title, "state": state,
            "url": format!("https://github.com/acme/app/pull/{number}"),
            "draft": false, "review": "", "ci": "passing",
        }))
        .unwrap()
    };
    let watched = |pulls: &[(&str, crate::pulls::PullView)]| {
        let keyed = |(branch, pull): &(&str, crate::pulls::PullView)| {
            let key = ("hp".to_string(), "/r/app".to_string(), branch.to_string());
            (key, pull.clone())
        };
        r.app.state.set_pulls(pulls.iter().map(keyed).collect());
    };
    let live = live();
    assert_eq!(live.fate(&run, "COM-5").await, Fate::Done);
    assert_eq!(
        live.fate(&run, "COM-6").await,
        gone("COM-6 is canceled in Linear")
    );
    assert_eq!(
        live.fate(&run, "COM-99").await,
        gone("Linear has no ticket COM-99")
    );
    assert_eq!(live.fate(&run, "COM-7").await, Fate::Open);
    watched(&[("com-7-login", pull(7, "Login", "merged"))]);
    assert_eq!(live.fate(&run, "COM-7").await, Fate::Done);
    watched(&[
        ("com-7-login", pull(7, "Login", "merged")),
        ("more", pull(17, "COM-7 the rest", "open")),
    ]);
    assert_eq!(
        live.fate(&run, "COM-7").await,
        Fate::Open,
        "one is still open"
    );
    watched(&[("com-7-login", pull(7, "Login", "closed"))]);
    assert_eq!(live.fate(&run, "COM-7").await, Fate::Open);

    r.fake.stub(
        "gh pr view 'https://github.com/acme/app/pull/8'",
        Output::ok_with(r#"{"state":"MERGED"}"#),
    );
    r.fake.stub(
        "gh pr view 'https://github.com/acme/app/pull/9'",
        Output::failed(1, "network down"),
    );
    assert_eq!(live.fate(&run, "COM-8").await, Fate::Done);
    assert_eq!(
        live.fate(&run, "COM-9").await,
        Fate::Unknown("gh on hp: network down".into())
    );
    let link = |n: u64| format!("https://github.com/acme/app/pull/{n}");
    assert_eq!(live.fate(&run, &link(8)).await, Fate::Done);
    assert_eq!(
        live.fate(&run, &link(7)).await,
        gone("acme/app#7 was closed without a merge")
    );
    let calls = r.fake.calls();
    assert!(
        !calls
            .iter()
            .flatten()
            .any(|c| c.contains("acme/app/pull/7'")),
        "a pull that is watched already costs no read"
    );
}

#[tokio::test]
async fn token_limits_save_and_a_run_says_what_it_used() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (status, _) = call(
        &r,
        &c,
        "PUT",
        "/api/pipelines/settings",
        Some(json!({ "per_machine": 2, "minutes": 120, "token_limit": 400000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(r.app.config().unwrap().pipelines.token_limit, 400000);
    let (status, body) = call(
        &r,
        &c,
        "PUT",
        "/api/pipelines/settings",
        Some(json!({ "per_machine": 2, "minutes": 120, "token_limit": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let id = copy(&r, &c, IMPLEMENT).await;
    let (_, list) = call(&r, &c, "GET", "/api/pipelines", None).await;
    assert_eq!(list["settings"]["token_limit"], 400000);
    let without = list["agents_without_tokens"].as_array().unwrap();
    assert!(without.contains(&json!("codex")), "{without:?}");
    assert!(!without.contains(&json!("claude")), "{without:?}");
    let mut def = list["pipelines"][0]["definition"].clone();
    def["token_limit"] = json!(9000);
    let (status, body) = call(&r, &c, "PUT", &format!("/api/pipelines/{id}"), Some(def)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        r.app.pipelines.library().get(&id).unwrap().token_limit,
        Some(9000)
    );

    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    run.tokens.note(
        vec![(
            "hp:a.jsonl".into(),
            crate::pipeline::tokens::Tokens {
                input: 1000,
                output: 500,
                cache_write: 0,
                cache_read: 70,
            },
        )],
        vec![],
    );
    run.tokens.limit = Some(1200);
    run.state = RunState::Waiting;
    run.step = "plan".into();
    run.waiting = Some(Waiting {
        kind: WaitKind::TokenLimit,
        step: "plan".into(),
        reason: "over".into(),
        screen: String::new(),
        tool_hash: String::new(),
    });
    let run_id = run.id.clone();
    r.app.pipelines.put(run);
    let (_, runs) = call(&r, &c, "GET", "/api/runs", None).await;
    let shown = &runs["runs"][0];
    assert_eq!(shown["tokens_used"], 1500);
    assert_eq!(shown["tokens_from_cache"], 70);
    let url = format!("/api/runs/{run_id}/token-limit");
    let (status, body) = call(&r, &c, "POST", &url, Some(json!({ "limit": 100 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.to_string().contains("1,500"), "{body}");
    let (status, body) = call(&r, &c, "POST", &url, Some(json!({ "limit": 2000 }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        r.app.pipelines.run(&run_id).unwrap().tokens.limit,
        Some(2000)
    );
}

#[tokio::test]
async fn settings_are_saved_to_yardbell_yml() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (status, body) = call(
        &r,
        &c,
        "PUT",
        "/api/pipelines/settings",
        Some(json!({ "per_machine": 3, "minutes": 90, "usage_limit": 75, "overflow": true, "qa_notes": { "acme/web": "bin/rspec" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cfg = r.app.config().unwrap();
    assert_eq!((cfg.pipelines.per_machine, cfg.pipelines.minutes), (3, 90));
    assert_eq!(
        (cfg.pipelines.usage_limit, cfg.pipelines.overflow),
        (75, true)
    );
    assert_eq!(cfg.pipelines.qa_notes["acme/web"], "bin/rspec");
    let (status, body) = call(
        &r,
        &c,
        "PUT",
        "/api/pipelines/settings",
        Some(json!({ "per_machine": 9, "minutes": 90 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("pipelines.per_machine must be from 1 to 6"),
        "{body}"
    );
}

#[tokio::test]
async fn team_domains_are_cleaned_when_saved() {
    let r = rig();
    let c = cookie(&r.app).await;
    let body = json!({
        "per_machine": 2,
        "minutes": 120,
        "hold_outside": false,
        "team_domains": [" @Acme.COM ", "", "acme.io"]
    });
    let (status, body) = call(&r, &c, "PUT", "/api/pipelines/settings", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cfg = r.app.config().unwrap();
    assert!(!cfg.pipelines.hold_outside);
    assert_eq!(cfg.pipelines.team_domains, vec!["acme.com", "acme.io"]);
}

#[tokio::test]
async fn an_empty_pipeline_is_created_and_cannot_run() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (status, body) = call(
        &r,
        &c,
        "POST",
        "/api/pipelines",
        Some(json!({ "empty": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["name"].clone(), body["steps"].clone()),
        (json!("New pipeline"), json!([]))
    );
    let (status, body) = call(
        &r,
        &c,
        "POST",
        "/api/pipelines/new-pipeline/runs",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("New pipeline has no steps yet"),
        "{body}"
    );
}

async fn hook_call(
    r: &Rig,
    method: &str,
    url: &str,
    body: Vec<u8>,
) -> (StatusCode, serde_json::Value) {
    let req = Request::builder()
        .method(method)
        .uri(url)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let (status, _, text) = send(&r.app, req).await;
    (status, serde_json::from_str(&text).unwrap_or(json!(text)))
}

async fn webhook_pipeline(r: &Rig, c: &str, map: serde_json::Value) -> (String, String) {
    let id = copy(r, c, REVIEW).await;
    let mut def = r.app.pipelines.library().get(&id).unwrap();
    def.trigger = serde_json::from_value(json!({ "kind": "webhook", "map": map })).unwrap();
    let path = format!("/api/pipelines/{id}");
    let (status, body) = call(r, c, "PUT", &path, Some(json!(def))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = format!("/api/pipelines/{id}/enabled");
    let (status, body) = call(r, c, "POST", &path, Some(json!({ "enabled": true }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let path = format!("/api/pipelines/{id}/webhook-token");
    let (status, body) = call(r, c, "POST", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["url"]
            .as_str()
            .unwrap_or_default()
            .contains("/hooks/pipeline/")
            || body["url"].is_null(),
        "{body}"
    );
    let token = body["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64, "32 random bytes");
    (id, token)
}

#[tokio::test]
async fn a_webhook_starts_a_run() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let url = format!("/hooks/pipeline/{id}/{token}");
    let body =
        json!({ "id": "T-9", "title": "Fix it", "url": "https://x/9", "description": "Long" });
    let (status, out) = hook_call(&r, "POST", &url, body.to_string().into_bytes()).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{out}");
    assert_eq!(out["started"], true);
    let runs = r.app.pipelines.runs();
    let t = runs[0].subject.ticket.as_ref().unwrap();
    assert_eq!(
        (
            t.source.as_str(),
            t.item_id.as_str(),
            t.title.as_str(),
            t.description.as_str()
        ),
        ("webhook", "T-9", "Fix it", "Long")
    );
    r.app.journal.flush();
    let day = chrono::Local::now() - chrono::Duration::days(1);
    let started = r.app.journal.since(day);
    let started = started.iter().find(|e| e.what == "run.started").unwrap();
    assert_eq!(started.who, Who::OutsideTool);
}

#[tokio::test]
async fn a_wrong_token_gets_404() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, _) = webhook_pipeline(&r, &c, json!({})).await;
    let body = json!({ "id": "1", "title": "t" }).to_string().into_bytes();
    let (status, _) = hook_call(
        &r,
        "POST",
        &format!("/hooks/pipeline/{id}/nope"),
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = hook_call(&r, "POST", "/hooks/pipeline/nothing/nope", body).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(r.app.pipelines.runs().is_empty());
}

#[tokio::test]
async fn a_switched_off_pipeline_gets_404() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let path = format!("/api/pipelines/{id}/enabled");
    call(&r, &c, "POST", &path, Some(json!({ "enabled": false }))).await;
    let body = json!({ "id": "1", "title": "t" }).to_string().into_bytes();
    let (status, _) = hook_call(&r, "POST", &format!("/hooks/pipeline/{id}/{token}"), body).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_repeated_id_starts_one_run() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let url = format!("/hooks/pipeline/{id}/{token}");
    let body = json!({ "id": "1", "title": "t" }).to_string().into_bytes();
    let (status, _) = hook_call(&r, "POST", &url, body.clone()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let mut run = r.app.pipelines.runs().remove(0);
    run.state = RunState::Done;
    run.pending = None;
    r.app.pipelines.put(run);
    let (status, out) = hook_call(&r, "POST", &url, body).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["started"], false);
    assert_eq!(r.app.pipelines.runs().len(), 1);
}

#[tokio::test]
async fn head_answers_200_only_with_the_right_token() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let (status, _) = hook_call(&r, "HEAD", &format!("/hooks/pipeline/{id}/{token}"), vec![]).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = hook_call(&r, "HEAD", &format!("/hooks/pipeline/{id}/nope"), vec![]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn too_many_requests_get_429() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let url = format!("/hooks/pipeline/{id}/{token}");
    for i in 0..30 {
        let body = json!({ "id": i.to_string(), "title": "t" })
            .to_string()
            .into_bytes();
        let (status, _) = hook_call(&r, "POST", &url, body).await;
        assert_ne!(status, StatusCode::TOO_MANY_REQUESTS, "request {i}");
    }
    let body = json!({ "id": "31", "title": "t" }).to_string().into_bytes();
    let (status, _) = hook_call(&r, "POST", &url, body).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_big_body_gets_413() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let url = format!("/hooks/pipeline/{id}/{token}");
    let (status, _) = hook_call(&r, "POST", &url, vec![b' '; 1024 * 1024 + 1]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_body_without_an_id_or_title_gets_400() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let url = format!("/hooks/pipeline/{id}/{token}");
    let (status, out) = hook_call(
        &r,
        "POST",
        &url,
        json!({ "title": "t" }).to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(out["error"].as_str().unwrap().contains("id"), "{out}");
    let (status, out) = hook_call(
        &r,
        "POST",
        &url,
        json!({ "id": "1" }).to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(out["error"].as_str().unwrap().contains("title"), "{out}");
    let (status, _) = hook_call(&r, "POST", &url, b"<xml>".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_map_reads_other_shapes() {
    let r = rig();
    let c = cookie(&r.app).await;
    let map = json!({ "id": "action.data.card.id", "title": "action.data.card.name" });
    let (id, token) = webhook_pipeline(&r, &c, map).await;
    let url = format!("/hooks/pipeline/{id}/{token}");
    let body = json!({ "action": { "data": { "card": { "id": "c1", "name": "Card" } } } });
    let (status, out) = hook_call(&r, "POST", &url, body.to_string().into_bytes()).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{out}");
    let runs = r.app.pipelines.runs();
    assert_eq!(runs[0].subject.ticket.as_ref().unwrap().title, "Card");
}

#[tokio::test]
async fn the_token_is_not_shown_by_read_settings() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, token) = webhook_pipeline(&r, &c, json!({})).await;
    let (_, shown) = call(&r, &c, "GET", &format!("/api/pipelines/{id}"), None).await;
    assert!(!shown.to_string().contains(&token), "{shown}");
    let (_, shown) = call(&r, &c, "GET", "/api/settings", None).await;
    assert!(!shown.to_string().contains(&token));
}

#[tokio::test]
async fn run_now_takes_a_connector_item() {
    let r = rig();
    let c = cookie(&r.app).await;
    let s = crate::connectors::tests::stub().await;
    s.answer(
        "/cards/abc",
        200,
        r#"{"name":"Fix it","url":"https://t/abc"}"#,
    );
    s.answer("/cards/gone", 404, r#"{"message":"gone"}"#);
    let tool = crate::connectors::tests::connector(
        &s.base,
        "  read:\n    request: { method: GET, path: '/cards/{{item_id}}' }\n    map: { title: name, url: url }\n",
    );
    let mut cfg = r.app.config().unwrap();
    let mut tool = tool;
    tool.headers.clear();
    cfg.connectors = vec![tool];
    cfg.save(&r.app.cfg_path).unwrap();
    let id = copy(&r, &c, "Review my merge requests").await;
    let mut def = r.app.pipelines.library().get(&id).unwrap();
    def.trigger = crate::pipeline::definition::Trigger::Connector {
        connector: "t".into(),
        params: Default::default(),
        states: vec![],
    };
    let path = format!("/api/pipelines/{id}");
    let (status, body) = call(&r, &c, "PUT", &path, Some(json!(def))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let runs = format!("/api/pipelines/{id}/runs");
    let (status, body) = call(&r, &c, "POST", &runs, Some(json!({ "tickets": ["gone"] }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("gone"), "{body}");
    let long = json!({ "tickets": ["https://trello.com/c/abc/12-fix-it"] });
    let (status, body) = call(&r, &c, "POST", &runs, Some(long)).await;
    assert_eq!(status, StatusCode::OK, "a link from the browser: {body}");
    assert_eq!(body["runs"][0]["subject"]["ticket"]["item_id"], "abc");
    assert_eq!(status, StatusCode::OK, "{body}");
    let t = &body["runs"][0]["subject"]["ticket"];
    assert_eq!(t["source"], "t");
    assert_eq!(t["item_id"], "abc");
    assert_eq!(t["title"], "Fix it");
}

#[tokio::test]
async fn a_run_is_deleted_only_once_it_has_ended() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    let url = format!("/api/runs/{}", run.id);
    let (status, body) = call(&r, &c, "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "a run is still running. Drop it first");
    let (_, listed) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(
        listed["runs"][0]["state"], "running",
        "it is left as it was"
    );
    let (status, _) = call(&r, &c, "POST", &format!("{url}/drop"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&r, &c, "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, listed) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(listed["runs"], json!([]));
    let (status, _) = call(&r, &c, "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a run already going");
    assert!(
        r.app.pipelines.run(&run.id).unwrap().deleting,
        "its record goes once its sessions have stopped"
    );
}

#[tokio::test]
async fn clearing_runs_deletes_the_ended_ones() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let mut ids = Vec::new();
    for state in [RunState::Done, RunState::Dropped, RunState::Waiting] {
        let mut run = r
            .app
            .pipelines
            .start(&id, vec![Subject::default()], "you")
            .unwrap()
            .remove(0);
        run.state = state;
        run.pending = None;
        ids.push(run.id.clone());
        r.app.pipelines.put(run);
    }
    let url = format!("/api/pipelines/{id}/clear-runs");
    let (status, body) = call(&r, &c, "POST", &url, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut deleted: Vec<String> = serde_json::from_value(body["deleted"].clone()).unwrap();
    deleted.sort();
    let mut ended = ids[..2].to_vec();
    ended.sort();
    assert_eq!(deleted, ended);
    let (_, listed) = call(&r, &c, "GET", "/api/runs", None).await;
    let left: Vec<&str> = listed["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(left, vec![ids[2].as_str()]);
    let (status, body) = call(&r, &c, "POST", &url, None).await;
    assert_eq!(
        (status, body["deleted"].clone()),
        (StatusCode::OK, json!([]))
    );
    let (status, _) = call(&r, &c, "POST", "/api/pipelines/nope/clear-runs", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn settings_says_which_service_each_folder_uses() {
    let r = rig();
    let c = cookie(&r.app).await;
    let folder = r
        .app
        .state
        .snapshot("hp")
        .unwrap()
        .folder_paths
        .into_iter()
        .next()
        .expect("the rig has a folder");
    r.fake.stub(
        "FOLDER",
        Output::ok_with(&format!(
            "FOLDER\t{}\thttps://me:hunter2@gitlab.com/group/app.git\n\n",
            folder.1
        )),
    );
    let (status, body) = call(&r, &c, "GET", "/api/settings/pull-requests/folders", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = &body["folders"][0];
    assert_eq!(row["machine"], "hp");
    assert_eq!(row["folder"], json!(folder.0));
    assert_eq!(row["host"], "gitlab.com");
    assert_eq!(row["project"], "group/app");
    assert_eq!(row["service"], "gitlab_unlisted");
    assert!(!body.to_string().contains("hunter2"), "{body}");
}

#[tokio::test]
async fn an_ended_run_lists_no_terminals() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let cfg = r.app.config().unwrap();
    let live = r
        .app
        .state
        .view(&cfg, r.app.ports.as_ref(), "localhost")
        .sessions
        .into_iter()
        .find_map(|s| s.tmux.map(|t| (s.machine, t)))
        .expect("the rig has a session");
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    run.state = RunState::Done;
    let st = run.state_of("review");
    st.session = live.1;
    st.machine = live.0;
    let tag = run.tag().to_string();
    r.app.pipelines.put(run);
    let (_, body) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(body["runs"][0]["terminals"], json!([]));
    assert_eq!(
        body["runs"][0]["sessions_left"],
        json!([]),
        "a name without the run's tag may be someone else's session"
    );
    let mut snap = r.app.state.snapshot("hp").unwrap();
    let mut kept = snap.sessions[0].clone();
    kept.tmux = Some(format!("hp-com-1-{tag}"));
    snap.sessions.push(kept);
    r.app.state.update(crate::probe::MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
    let mut run = r.app.pipelines.runs().remove(0);
    run.state_of("fix").session = format!("hp-com-1-{tag}");
    run.state_of("fix").machine = "hp".into();
    run.state_of("fix").started = "2026-01-01T10:00:00Z".into();
    r.app.pipelines.put(run);
    let (_, body) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(body["runs"][0]["terminals"], json!([]));
    assert_eq!(
        body["runs"][0]["sessions_left"][0]["name"],
        format!("hp-com-1-{tag}")
    );
    assert_eq!(body["runs"][0]["sessions_left"][0]["label"], "Fix");
}

#[tokio::test]
async fn stopping_a_runs_session_makes_its_step_wait() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let cfg = r.app.config().unwrap();
    let live = r
        .app
        .state
        .view(&cfg, r.app.ports.as_ref(), "localhost")
        .sessions
        .into_iter()
        .find_map(|s| s.tmux.map(|t| (s.machine, t)))
        .expect("the rig has a session");
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    let rid = run.id.clone();
    run.step = "review".into();
    run.state = RunState::Running;
    run.pending = None;
    let st = run.state_of("review");
    st.session = live.1.clone();
    st.machine = live.0.clone();
    r.app.pipelines.put(run);
    let path = format!("/api/runs/{rid}/stop-session");
    let (status, _) = call(
        &r,
        &c,
        "POST",
        &path,
        Some(json!({ "name": "someone-else" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "only a session of this run"
    );
    r.fake.stub("kill-session", Output::ok_with(""));
    let (status, body) = call(&r, &c, "POST", &path, Some(json!({ "name": live.1 }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let run = r.app.pipelines.run(&rid).unwrap();
    assert_eq!(run.state, RunState::Waiting);
    assert_eq!(run.waiting.unwrap().reason, "You stopped the session");
    assert!(r
        .fake
        .calls()
        .iter()
        .any(|c| c.join(" ").contains("kill-session")));
}

#[tokio::test]
async fn runs_list_their_live_terminals() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = copy(&r, &c, IMPLEMENT).await;
    let cfg = r.app.config().unwrap();
    let live = r
        .app
        .state
        .view(&cfg, r.app.ports.as_ref(), "localhost")
        .sessions
        .into_iter()
        .find_map(|s| s.tmux.map(|t| (s.machine, t)))
        .expect("the rig has a session");
    let mut run = r
        .app
        .pipelines
        .start(&id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    run.step = "review".into();
    run.state = RunState::Running;
    let st = run.state_of("review");
    st.session = live.1.clone();
    st.machine = live.0.clone();
    run.state_of("implement").session = "hp-gone".into();
    r.app.pipelines.put(run);
    let (status, body) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["runs"][0]["terminals"],
        json!([{ "step": "review", "name": live.1, "machine": live.0, "label": "Review", "current": true }])
    );
    let (_, body) = call(&r, &c, "GET", &format!("/api/pipelines/{id}/runs"), None).await;
    assert_eq!(body["runs"][0]["terminals"][0]["name"], live.1);
}

#[tokio::test]
async fn a_linear_preview_says_linear_filtered() {
    let r = rig();
    let c = cookie(&r.app).await;
    let at = "/api/pipelines/trigger-preview";
    let trigger = |assigned: bool, states: serde_json::Value, labels: serde_json::Value| json!({ "trigger": { "kind": "linear", "assigned": assigned, "states": states, "filter": { "labels": labels } } });
    let (status, out) = call(
        &r,
        &c,
        "POST",
        at,
        Some(trigger(true, json!([]), json!(["bug"]))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{out}");
    assert!(
        out["error"].as_str().unwrap().contains("secret linear"),
        "{out}"
    );

    with_linear(&r).await;
    let (status, out) = call(
        &r,
        &c,
        "POST",
        at,
        Some(trigger(true, json!([]), json!(["bug"]))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["count"], 2);
    assert_eq!(out["items"][0]["id"], "COM-1");
    assert!(
        out["how"]
            .as_str()
            .unwrap()
            .contains("Linear did the filtering"),
        "{out}"
    );
    let (_, out) = call(
        &r,
        &c,
        "POST",
        at,
        Some(trigger(false, json!(["todo"]), json!([]))),
    )
    .await;
    assert_eq!(
        out["count"], 1,
        "the states count as in a real check: {out}"
    );
    assert!(out["how"].as_str().unwrap().contains("No filter"), "{out}");
}

#[tokio::test]
async fn a_preview_lists_every_ticket_already_waiting() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_linear(&r).await;
    let at = "/api/pipelines/trigger-preview";
    let trigger = |states: serde_json::Value| json!({ "trigger": { "kind": "linear", "assigned": true, "states": states } });
    let ids = |out: &serde_json::Value| -> Vec<String> {
        out["waiting"]
            .as_array()
            .unwrap_or_else(|| panic!("no waiting list: {out}"))
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect()
    };
    let (status, out) = call(&r, &c, "POST", at, Some(trigger(json!(["todo"])))).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(
        ids(&out),
        ["COM-1"],
        "only the tickets in its states wait: {out}"
    );
    assert_eq!(out["waiting"][0]["title"], "Fix login");
    let (_, out) = call(&r, &c, "POST", at, Some(trigger(json!([])))).await;
    assert_eq!(
        ids(&out),
        ["COM-1", "COM-2"],
        "with no states every match waits: {out}"
    );

    let def = r
        .app
        .pipelines
        .library()
        .copy_template(IMPLEMENT, &r.app.config().unwrap())
        .unwrap();
    let (status, _) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{}/runs", def.id),
        Some(json!({ "tickets": ["COM-2"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut asked = trigger(json!([]));
    asked["pipeline"] = json!(def.id);
    let (_, out) = call(&r, &c, "POST", at, Some(asked)).await;
    assert_eq!(
        ids(&out),
        ["COM-1"],
        "a ticket this pipeline already runs does not wait: {out}"
    );
}

#[tokio::test]
async fn a_preview_does_not_offer_a_ticket_another_pipeline_runs() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_linear(&r).await;
    let first = copy(&r, &c, IMPLEMENT).await;
    let second = copy(&r, &c, REVIEW).await;
    let at = "/api/pipelines/trigger-preview";
    let asked = json!({
        "trigger": { "kind": "linear", "assigned": false, "states": ["Todo"] },
        "pipeline": second,
    });
    let (status, out) = call(&r, &c, "POST", at, Some(asked.clone())).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["waiting"][0]["id"], "COM-1", "{out}");
    assert_eq!(out["waiting"].as_array().unwrap().len(), 1, "{out}");
    let (status, out) = call(
        &r,
        &c,
        "POST",
        &format!("/api/pipelines/{first}/runs"),
        Some(json!({ "tickets": ["COM-1"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{out}");
    let (_, out) = call(&r, &c, "POST", at, Some(asked)).await;
    assert_eq!(
        out["waiting"],
        json!([]),
        "a ticket another pipeline runs does not wait here: {out}"
    );
}

fn held(told: bool) -> Held {
    Held {
        since: "2026-11-01T10:00:00+00:00".into(),
        told,
        ..Held::new(HoldKind::Memory, "hp", "short of memory".into())
    }
}

async fn runs_in_states(r: &Rig, c: &str) -> Vec<String> {
    let id = copy(r, c, IMPLEMENT).await;
    let subjects = (0..5).map(|_| Subject::default()).collect();
    let mut runs = r.app.pipelines.start(&id, subjects, "you").unwrap();
    let waiting = Waiting {
        kind: WaitKind::NeedsYou,
        step: runs[0].step.clone(),
        reason: "which one?".into(),
        screen: String::new(),
        tool_hash: String::new(),
    };
    runs[0].state = RunState::Waiting;
    runs[0].waiting = Some(waiting);
    runs[1].state = RunState::Queued;
    runs[1].held = Some(held(true));
    runs[2].state = RunState::Queued;
    runs[2].held = Some(held(false));
    runs[3].state = RunState::Running;
    runs[4].state = RunState::Done;
    let ids = runs.iter().map(|x| x.id.clone()).collect();
    for run in runs {
        r.app.pipelines.put(run);
    }
    ids
}

#[tokio::test]
async fn state_counts_runs_asking_for_the_person() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (_, before) = call(&r, &c, "GET", "/state", None).await;
    assert_eq!(before["runs_waiting"], 0);
    runs_in_states(&r, &c).await;
    let (status, state) = call(&r, &c, "GET", "/state", None).await;
    assert_eq!(status, StatusCode::OK, "{state}");
    assert_eq!(state["runs_waiting"], 2);
}

#[tokio::test]
async fn brief_runs_carry_no_definition_and_filter_by_state() {
    let r = rig();
    let c = cookie(&r.app).await;
    let ids = runs_in_states(&r, &c).await;
    let (status, body) = call(&r, &c, "GET", "/api/runs?brief=1", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let list = body["runs"].as_array().unwrap();
    assert_eq!(list.len(), 5);
    let first = list.iter().find(|x| x["id"] == ids[0]).unwrap();
    let mut keys: Vec<&str> = first
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "conversation",
            "held",
            "id",
            "pipeline",
            "pipeline_name",
            "state",
            "step",
            "step_since",
            "subject",
            "waiting"
        ]
    );
    assert_eq!(first["state"], "waiting");
    assert_eq!(first["waiting"]["reason"], "which one?");
    let held_run = list.iter().find(|x| x["id"] == ids[1]).unwrap();
    assert_eq!(held_run["held"]["told"], true);

    let (_, waiting) = call(&r, &c, "GET", "/api/runs?brief=1&state=waiting", None).await;
    assert_eq!(waiting["runs"].as_array().unwrap().len(), 1);
    assert_eq!(waiting["runs"][0]["id"], ids[0]);

    let (_, full) = call(&r, &c, "GET", "/api/runs", None).await;
    assert_eq!(full["runs"].as_array().unwrap().len(), 5);
    assert!(full["runs"][0]["definition"].is_object());
    let (_, only) = call(&r, &c, "GET", "/api/runs?state=done", None).await;
    assert_eq!(only["runs"].as_array().unwrap().len(), 1);
    assert!(only["runs"][0]["definition"].is_object());
}

#[tokio::test]
async fn one_run_matches_its_entry_in_the_pipeline_runs_list() {
    let r = rig();
    let c = cookie(&r.app).await;
    let ids = runs_in_states(&r, &c).await;
    let (status, one) = call(&r, &c, "GET", &format!("/api/runs/{}", ids[0]), None).await;
    assert_eq!(status, StatusCode::OK, "{one}");
    let pipeline = one["pipeline"].as_str().unwrap().to_string();
    let (_, listed) = call(
        &r,
        &c,
        "GET",
        &format!("/api/pipelines/{pipeline}/runs"),
        None,
    )
    .await;
    let entry = listed["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == ids[0])
        .unwrap();
    assert_eq!(&one, entry);
    assert!(one["definition"].is_object());
    assert!(one["terminals"].is_array());
    let (status, body) = call(&r, &c, "GET", "/api/runs/nope", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn an_unknown_run_state_is_refused_naming_the_valid_ones() {
    let r = rig();
    let c = cookie(&r.app).await;
    runs_in_states(&r, &c).await;
    let (status, body) = call(&r, &c, "GET", "/api/runs?state=finished", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"].as_str().unwrap_or_default().to_string() + &body.to_string();
    for word in [
        "queued", "running", "waiting", "done", "dropped", "finished",
    ] {
        assert!(msg.contains(word), "{msg}");
    }
    for state in [
        RunState::Queued,
        RunState::Running,
        RunState::Waiting,
        RunState::Done,
        RunState::Dropped,
    ] {
        let word = json!(state).as_str().unwrap().to_string();
        let (status, _) = call(&r, &c, "GET", &format!("/api/runs?state={word}"), None).await;
        assert_eq!(status, StatusCode::OK, "{word}");
    }
}

#[tokio::test]
async fn brief_is_on_only_for_1_or_true() {
    let r = rig();
    let c = cookie(&r.app).await;
    runs_in_states(&r, &c).await;
    for (value, brief) in [
        ("1", true),
        ("true", true),
        ("0", false),
        ("yes", false),
        ("", false),
        ("false", false),
    ] {
        let (status, body) = call(&r, &c, "GET", &format!("/api/runs?brief={value}"), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["runs"][0]["definition"].is_null(),
            brief,
            "brief={value}"
        );
    }
}

#[tokio::test]
async fn a_run_that_waits_for_approval_sends_its_card() {
    use crate::pipeline::record::{PullRef, RunState, Sections, WaitKind, Waiting};
    let r = rig();
    let c = cookie(&r.app).await;
    let mut run = crate::pipeline::engine::tests::run_of("Implement my tickets");
    run.state = RunState::Waiting;
    run.waiting = Some(Waiting {
        kind: WaitKind::WaitStep,
        step: "look".into(),
        reason: "Look waits for you to continue".into(),
        screen: String::new(),
        tool_hash: String::new(),
    });
    run.pull = Some(PullRef {
        url: "https://github.com/acme/app/pull/7".into(),
        number: 7,
    });
    let st = run.state_of("implement");
    st.started = "2026-12-19T10:00:00+01:00".into();
    st.ended = "2026-12-19T10:20:00+01:00".into();
    st.sections = Sections {
        check: Some(vec!["Open the orders page".into()]),
        ..Sections::default()
    };
    let url = format!("/api/runs/{}", run.id);
    r.app.pipelines.put(run.clone());

    let (status, body) = call(&r, &c, "GET", &url, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["card"]["check"],
        json!([{ "step": "Implement", "text": "Open the orders page" }])
    );
    assert!(
        body["card"]["pull"].is_null(),
        "nothing is known about it yet"
    );

    let pull: crate::pulls::PullView = serde_json::from_value(json!({
        "forge": "github", "number": 7, "url": "https://github.com/acme/app/pull/7",
        "title": "Fix the login", "state": "open", "draft": false, "review": "none", "ci": "passing",
    }))
    .unwrap();
    let key = ("hp".to_string(), "/r/app".to_string(), "fix".to_string());
    r.app.state.set_pulls([(key, pull)].into());
    let (_, body) = call(&r, &c, "GET", &url, None).await;
    assert_eq!(body["card"]["pull"]["ci"], "passing");

    run.state = RunState::Running;
    run.waiting = None;
    r.app.pipelines.put(run);
    let (_, body) = call(&r, &c, "GET", &url, None).await;
    assert!(body.get("card").is_none(), "{body}");
}
