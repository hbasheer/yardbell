use super::activity::{logged, one};
use super::*;
use crate::followups::{Choice, Listed, Source, Work};
use crate::pipeline::record::{Run, RunState, Subject, TicketRef, WaitKind, Waiting};
use crate::snapshot::Activity;
use std::sync::Mutex;

const A: &str = "The login page has no rate limit";
const B: &str = "Urgent: the API key is in the debug log";
const KEY: &str = "lin_api_test_key";

async fn post(r: &Rig, c: &str, url: &str, body: serde_json::Value) -> (StatusCode, Value) {
    step_post(r, c, url, body).await
}

async fn decide(r: &Rig, c: &str, ids: &[String], choice: &str) -> (StatusCode, Value) {
    let body = json!({ "ids": ids, "choice": choice });
    post(r, c, "/api/follow-ups/decide", body).await
}

async fn get(r: &Rig, c: &str, url: &str) -> Value {
    let req = Request::get(url)
        .header(header::COOKIE, c)
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .unwrap();
    let (status, _, text) = send(&r.app, req).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    serde_json::from_str(&text).unwrap()
}

// A conversation that started the session hp-eng-1301, whose agent listed these.
async fn session_lists(r: &Rig, texts: &[&str]) -> (String, Source) {
    let id = dispatch_conversation(r).await;
    let place = json!({ "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2" });
    let input = json!({ "machine": "hp", "path": "/r/slots/slot2", "prompt": "Fix the inbox" });
    r.app
        .dispatch
        .record(&id, "start_session", input, None, None, &Ok(place));
    let since = r.app.dispatch.get(&id).unwrap()["sessions"][0]["since"].clone();
    let from = Source::Session {
        conversation: id.clone(),
        machine: "hp".into(),
        name: "hp-eng-1301".into(),
        since: since.as_str().unwrap().into(),
    };
    note(r, &from, None, texts);
    (id, from)
}

fn note(r: &Rig, from: &Source, work: Option<&Work>, texts: &[&str]) {
    let at = chrono::Local::now();
    let listed: Vec<Listed> = texts
        .iter()
        .map(|t| Listed {
            text: t.to_string(),
            at: at.to_rfc3339(),
        })
        .collect();
    r.app.dispatch.follow_ups().note(from, work, &listed, at);
}

fn ids(r: &Rig) -> Vec<String> {
    let all = r.app.dispatch.follow_ups().all();
    all.into_iter().map(|f| f.id).collect()
}

fn choices(r: &Rig) -> Vec<Value> {
    let all = r.app.dispatch.follow_ups().all();
    all.iter().map(|f| json!(f.choice)).collect()
}

// A run that waits for approval after its step Implement listed these.
pub(super) fn run_lists(r: &Rig, texts: &[&str]) -> String {
    let run = linear_run(r, texts);
    let id = run.id.clone();
    let from = from_run(&run);
    let work = Work {
        label: run.subject.label(),
        ticket: "COM-12".into(),
        ticket_url: "https://linear.app/c/issue/COM-12".into(),
        branch: "com-12".into(),
        ..Work::default()
    };
    r.app.pipelines.put(run);
    note(r, &from, Some(&work), texts);
    id
}

fn from_run(run: &Run) -> Source {
    Source::Run {
        run: run.id.clone(),
        pipeline: run.pipeline.clone(),
        name: run.pipeline_name.clone(),
    }
}

fn linear_run(r: &Rig, texts: &[&str]) -> Run {
    let cfg = r.app.config().unwrap();
    let def = r
        .app
        .pipelines
        .library()
        .copy_template("Implement my tickets", &cfg)
        .unwrap();
    let subject = Subject {
        ticket: Some(TicketRef {
            item_id: "u-12".into(),
            id: "COM-12".into(),
            title: "Fix the login".into(),
            url: "https://linear.app/c/issue/COM-12".into(),
            ..TicketRef::default()
        }),
        pr: None,
    };
    let mut run = r
        .app
        .pipelines
        .start(&def.id, vec![subject], "you")
        .unwrap()
        .remove(0);
    run.pending = None;
    let st = run.state_of("implement");
    st.runs = 1;
    st.started = "2026-12-19T10:00:00+01:00".into();
    st.ended = "2026-12-19T10:20:00+01:00".into();
    st.sections.followups = texts.iter().map(|t| t.to_string()).collect();
    run.state = RunState::Waiting;
    run.waiting = Some(Waiting {
        kind: WaitKind::WaitStep,
        step: "qa".into(),
        reason: "Look before pushing".into(),
        screen: String::new(),
        tool_hash: String::new(),
    });
    run
}

fn activity(r: &Rig, change: impl FnOnce(&mut crate::snapshot::Session)) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    change(&mut snap.sessions[0]);
    hp(r, true, snap);
}

fn hp(r: &Rig, up: bool, snap: Snapshot) {
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up,
        reason: None,
        snapshot: up.then_some(snap),
        checked_at: chrono::Local::now(),
    });
}

type Writes = Arc<Mutex<Vec<Value>>>;

// Stands in for Linear: COM-12 and ENG-1301 are in the team Commslayer, nothing else is known.
async fn linear(r: &Rig, teams: usize, fail_at: usize) -> Writes {
    let writes: Writes = Arc::default();
    let kept = writes.clone();
    let answer = move |body: Value| {
        let query = body["query"].as_str().unwrap_or_default();
        if query.contains("issueCreate") {
            let mut all = kept.lock().unwrap();
            if all.len() + 1 == fail_at {
                return json!({ "errors": [{ "message": "try again later" }] });
            }
            all.push(body["variables"]["input"].clone());
            let id = format!("COM-{}", 40 + all.len());
            let issue =
                json!({ "identifier": id, "url": format!("https://linear.app/c/issue/{id}") });
            return json!({ "data": { "issueCreate": { "success": true, "issue": issue } } });
        }
        if query.contains("teams(") {
            let all = [("t-1", "Commslayer"), ("t-2", "Design")];
            let nodes: Vec<Value> = all[..teams]
                .iter()
                .map(|(id, name)| json!({ "id": id, "name": name }))
                .collect();
            return json!({ "data": { "teams": { "nodes": nodes } } });
        }
        match body["variables"]["id"].as_str() {
            Some(id @ ("COM-12" | "ENG-1301")) => {
                let team = json!({ "id": "t-1", "name": "Commslayer" });
                let url = format!("https://linear.app/c/issue/{id}");
                json!({ "data": { "issue": { "url": url, "team": team } } })
            }
            _ => json!({ "errors": [{ "message": "Entity not found: Issue" }] }),
        }
    };
    let app = axum::Router::new().fallback(move |Json(body): Json<Value>| {
        let reply = answer(body).to_string();
        async move { reply }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let url = format!("http://{addr}/graphql");
    r.app
        .pipelines
        .use_linear(crate::pipeline::linear::Linear::with_url(&url));
    let mut secrets = r.app.secrets().unwrap();
    secrets.set("linear", KEY, chrono::Utc::now()).unwrap();
    secrets.save().unwrap();
    writes
}

#[tokio::test]
async fn a_run_takes_chosen_follow_ups_back_before_its_approval() {
    let r = rig();
    let c = cookie(&r.app).await;
    let run = run_lists(&r, &[A, B]);
    let shown = get(&r, &c, &format!("/api/runs/{run}")).await;
    let group = &shown["card"]["followups"];
    assert_eq!(group["now"], true, "{shown}");
    assert_eq!(group["items"][0]["text"], A);
    assert_eq!(
        (&group["items"][1]["text"], &group["items"][1]["urgent"]),
        (&json!("the API key is in the debug log"), &json!(true))
    );
    let (status, body) = decide(&r, &c, &ids(&r)[..1], "now").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after = r.app.pipelines.run(&run).unwrap();
    assert_eq!(
        (after.state, after.step.as_str()),
        (RunState::Queued, "implement")
    );
    assert_eq!(after.steps["implement"].also, vec![A]);
    assert_eq!(choices(&r), vec![json!("now"), json!(null)]);
    let (status, body) = decide(&r, &c, &ids(&r)[1..], "now").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(choices(&r)[1], json!(null), "it is still there to decide");
}

#[tokio::test]
async fn do_it_now_types_into_the_same_session_once() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, _) = session_lists(&r, &[A, B, "The README names the old port"]).await;
    let shown = get(&r, &c, &format!("/dispatch/conversations/{id}")).await;
    let group = &shown["followups"][0];
    assert_eq!(group["now"], true, "{shown}");
    assert_eq!(group["from"]["name"], "hp-eng-1301");
    assert_eq!(group["items"].as_array().unwrap().len(), 3);

    r.fake.stub("load-buffer", Output::ok_with(""));
    set_rules(&r, "ask", json!([]));
    let two = ids(&r)[..2].to_vec();
    let (status, body) = decide(&r, &c, &two, "now").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sent = typed(&r);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].contains(&format!("- {A}\n- the API key is in the debug log")),
        "{}",
        sent[0]
    );
    assert!(sent[0].contains("commit and push"), "{}", sent[0]);
    assert!(!sent[0].contains("README"), "{}", sent[0]);
    assert_eq!(choices(&r), vec![json!("now"), json!("now"), json!(null)]);
    let step = events_of(&r, &id).pop().unwrap();
    assert_eq!(
        (&step["tool"], &step["by"], &step["status"]),
        (&json!("send_to_session"), &json!("you"), &json!("approved")),
        "a rule that asks does not ask again after the click"
    );
    let (status, _) = decide(&r, &c, &two, "now").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(typed(&r).len(), 1, "a second click");
}

fn typed(r: &Rig) -> Vec<String> {
    let calls = r.fake.calls().into_iter().zip(r.fake.inputs());
    calls
        .filter(|(call, _)| call.join(" ").contains("load-buffer"))
        .filter_map(|(_, typed)| typed)
        .collect()
}

fn events_of(r: &Rig, id: &str) -> Vec<Value> {
    let found = r.app.dispatch.get(id).unwrap();
    found["events"].as_array().unwrap().clone()
}

#[tokio::test]
async fn a_saved_secret_that_an_agent_wrote_down_is_not_sent_back_to_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    linear(&r, 1, 0).await;
    session_lists(&r, &[&format!("The key {KEY} is in the log")]).await;
    r.fake.stub("load-buffer", Output::ok_with(""));
    set_rules(&r, "ask", json!([]));
    let (status, body) = decide(&r, &c, &ids(&r), "now").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sent = typed(&r).remove(0);
    assert!(sent.contains("is in the log"), "{sent}");
    assert!(!sent.contains(KEY), "{sent}");
}

#[tokio::test]
async fn do_it_now_that_cannot_be_sent_leaves_them_undecided() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, _) = session_lists(&r, &[A]).await;
    let count = events_of(&r, &id).len();

    let rule = json!([{ "action": "send_to_session", "approval": "deny" }]);
    set_rules(&r, "ask", rule);
    let (status, body) = decide(&r, &c, &ids(&r), "now").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    set_rules(&r, "ask", json!([]));

    r.app.stop.set("", chrono::Local::now()).unwrap();
    let (status, body) = decide(&r, &c, &ids(&r), "now").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], crate::stop::REFUSED);
    r.app.stop.clear().unwrap();
    assert_eq!(events_of(&r, &id).len(), count, "no step was made");

    let (status, body) = decide(&r, &c, &ids(&r), "now").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "tmux failed: {body}");
    assert_eq!(choices(&r), vec![json!(null)]);
    assert!(!r.app.dispatch.follow_ups().all()[0].busy);

    for change in [
        (|s: &mut crate::snapshot::Session| s.activity = Activity::Blocked) as fn(&mut _),
        |s| s.stopped = Some("usage limit reached".into()),
        |s| s.tmux = Some("hp-other".into()),
    ] {
        activity(&r, change);
        let shown = get(&r, &c, &format!("/dispatch/conversations/{id}")).await;
        assert_eq!(shown["followups"][0]["now"], false, "{shown}");
        let (status, body) = decide(&r, &c, &ids(&r), "now").await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        activity(&r, |s| {
            s.activity = Activity::Idle;
            s.stopped = None;
            s.tmux = Some("hp-eng-1301".into());
        });
    }
}

#[tokio::test]
async fn one_click_gives_work_to_one_agent() {
    let r = rig();
    let c = cookie(&r.app).await;
    run_lists(&r, &[A]);
    session_lists(&r, &[B]).await;
    let (status, body) = decide(&r, &c, &ids(&r), "now").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _) = decide(&r, &c, &[], "later").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = decide(&r, &c, &["nope".into()], "now").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(choices(&r), vec![json!(null), json!(null)]);
}

#[tokio::test]
async fn a_ticket_goes_to_the_team_of_the_work_and_is_made_once() {
    let r = rig();
    let c = cookie(&r.app).await;
    let writes = linear(&r, 2, 0).await;
    let said = format!("Ask @carol: the key {KEY} is in the log");
    run_lists(&r, &[&format!("Urgent: {said}"), B]);
    let first = ids(&r)[..1].to_vec();
    let (status, body) = decide(&r, &c, &first, "ticket").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["made"],
        json!([{ "id": "COM-41", "url": "https://linear.app/c/issue/COM-41" }])
    );
    {
        let writes = writes.lock().unwrap();
        assert_eq!(writes.len(), 1);
        let keys: Vec<&String> = writes[0].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["description", "teamId", "title"], "nobody is on it");
        assert_eq!(writes[0]["teamId"], "t-1");
        assert_eq!(writes[0]["title"], "Ask carol");
        let text = writes[0]["description"].as_str().unwrap();
        assert!(text.contains("https://linear.app/c/issue/COM-12"), "{text}");
        assert!(text.contains("urgent"), "{text}");
        let unescaped = text.replace('\\', "");
        assert!(!unescaped.contains(KEY) && !text.contains('@'), "{text}");
    }
    let (status, _) = decide(&r, &c, &first, "ticket").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(writes.lock().unwrap().len(), 1);
    let list = get(&r, &c, "/api/follow-ups").await;
    let item = &list["decided"][0]["items"][0];
    assert_eq!(item["made"]["id"], "COM-41");
    assert!(!item["text"].as_str().unwrap().contains(KEY), "{item}");
}

#[tokio::test]
async fn a_sessions_ticket_is_read_from_its_branch() {
    let r = rig();
    let c = cookie(&r.app).await;
    let writes = linear(&r, 2, 0).await;
    session_lists(&r, &[A]).await;
    let (status, body) = decide(&r, &c, &ids(&r), "ticket").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let text = writes.lock().unwrap()[0]["description"].to_string();
    assert!(
        text.contains("ENG-1301: https://linear.app/c/issue/ENG-1301"),
        "{text}"
    );
}

#[tokio::test]
async fn work_without_a_ticket_asks_for_the_team_once() {
    let r = rig();
    let c = cookie(&r.app).await;
    let writes = linear(&r, 2, 0).await;
    activity(&r, |s| {
        s.ticket = "FIX-2".into();
        s.branch = "fix-2".into();
    });
    let (_, from) = session_lists(&r, &[A, B]).await;
    let all = ids(&r);
    let (status, body) = decide(&r, &c, &all, "ticket").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["teams"],
        json!([{ "id": "t-1", "name": "Commslayer" }, { "id": "t-2", "name": "Design" }])
    );
    assert_eq!(choices(&r), vec![json!(null), json!(null)]);
    assert!(writes.lock().unwrap().is_empty(), "nothing is made yet");

    let pick = |team: &str| json!({ "ids": all, "choice": "ticket", "team": team });
    let (status, _) = post(&r, &c, "/api/follow-ups/decide", pick("t-9")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = post(&r, &c, "/api/follow-ups/decide", pick("t-2")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["made"].as_array().unwrap().len(), 2);
    assert_eq!(r.app.config().unwrap().linear.team.unwrap().name, "Design");

    note(&r, &from, None, &["The README names the old port"]);
    let next = ids(&r).pop().unwrap();
    let (_, body) = decide(&r, &c, &[next], "ticket").await;
    assert_eq!(body["made"].as_array().map(Vec::len), Some(1), "{body}");
    let teams: Vec<Value> = writes
        .lock()
        .unwrap()
        .iter()
        .map(|w| w["teamId"].clone())
        .collect();
    assert_eq!(teams, vec!["t-2", "t-2", "t-2"]);

    let settings = get(&r, &c, "/api/settings").await;
    assert_eq!(settings["linear"]["team"]["name"], "Design");
    let forget = json!({ "forget_team": true });
    let (status, _) = post(&r, &c, "/api/settings/linear", forget).await;
    assert_eq!(status, StatusCode::OK);
    note(&r, &from, None, &["The cache never empties"]);
    let next = ids(&r).pop().unwrap();
    let (_, body) = decide(&r, &c, &[next], "ticket").await;
    assert_eq!(body["teams"].as_array().map(Vec::len), Some(2), "{body}");
}

#[tokio::test]
async fn the_only_team_is_not_asked_about() {
    let r = rig();
    let c = cookie(&r.app).await;
    let writes = linear(&r, 1, 0).await;
    activity(&r, |s| s.ticket = "-".into());
    session_lists(&r, &[A]).await;
    let (status, body) = decide(&r, &c, &ids(&r), "ticket").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(writes.lock().unwrap()[0]["teamId"], "t-1");
}

#[tokio::test]
async fn without_a_key_it_says_where_to_add_one() {
    let r = rig();
    let c = cookie(&r.app).await;
    run_lists(&r, &[A]);
    let (status, body) = decide(&r, &c, &ids(&r), "ticket").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let said = body["error"].as_str().unwrap();
    assert!(said.contains("Linear API key in Settings"), "{said}");
    assert_eq!(choices(&r), vec![json!(null)]);
}

#[tokio::test]
async fn tickets_made_before_an_error_stay_and_the_rest_can_be_tried_again() {
    let r = rig();
    let c = cookie(&r.app).await;
    let writes = linear(&r, 2, 2).await;
    run_lists(&r, &[A, B, "The README names the old port"]);
    let (status, body) = decide(&r, &c, &ids(&r), "ticket").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(
        body["error"],
        "Made COM-41. Then this went wrong: Linear said: try again later"
    );
    assert_eq!(choices(&r), vec![json!("ticket"), json!(null), json!(null)]);
    assert_eq!(writes.lock().unwrap().len(), 1);
}

async fn listed(r: &Rig, c: &str) -> Vec<String> {
    let list = get(r, c, "/api/follow-ups").await;
    let groups = list["open"].as_array().unwrap().clone();
    let items = groups
        .iter()
        .flat_map(|g| g["items"].as_array().unwrap().clone());
    items
        .map(|i| i["text"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn what_is_left_when_the_work_is_over_goes_to_the_list() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (_, from) = session_lists(&r, &[A, "The README names the old port"]).await;
    assert!(listed(&r, &c).await.is_empty(), "its card still shows them");
    let first = ids(&r)[..1].to_vec();
    decide(&r, &c, &first, "later").await;
    assert_eq!(listed(&r, &c).await, vec![A]);

    let snap = r.app.state.snapshot("hp").unwrap();
    hp(&r, false, snap.clone());
    assert_eq!(listed(&r, &c).await, vec![A], "its machine does not answer");
    let mut gone = snap;
    gone.sessions.remove(0);
    hp(&r, true, gone);
    assert_eq!(listed(&r, &c).await.len(), 2, "the session ended");
    let state = get(&r, &c, "/state").await;
    assert_eq!(
        (&state["follow_ups"], &state["proposals"]),
        (&json!(2), &json!(0))
    );

    decide(&r, &c, &first, "drop").await;
    assert_eq!(listed(&r, &c).await.len(), 2, "with its Undo, for a moment");
    assert_eq!(get(&r, &c, "/state").await["follow_ups"], 1);
    let (status, _) = post(&r, &c, "/api/follow-ups/undo", json!({ "ids": first })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(get(&r, &c, "/state").await["follow_ups"], 2);

    note(&r, &from, None, &[B]);
    let state = get(&r, &c, "/state").await;
    assert_eq!(
        (&state["follow_ups"], &state["proposals"]),
        (&json!(2), &json!(1)),
        "only an urgent one counts on the badge, and the one nobody lists any more is gone"
    );
}

#[tokio::test]
async fn an_urgent_one_is_in_the_list_at_once_and_on_the_badge_until_it_is_decided() {
    let r = rig();
    let c = cookie(&r.app).await;
    session_lists(&r, &[A, B]).await;
    assert_eq!(
        listed(&r, &c).await,
        vec!["the API key is in the debug log"],
        "the work still goes on"
    );
    let state = get(&r, &c, "/state").await;
    assert_eq!(
        (&state["follow_ups"], &state["proposals"]),
        (&json!(1), &json!(1))
    );
    decide(&r, &c, &ids(&r)[1..], "later").await;
    let state = get(&r, &c, "/state").await;
    assert_eq!(
        (&state["follow_ups"], &state["proposals"]),
        (&json!(1), &json!(0)),
        "one kept for later does not wait for an answer"
    );
}

#[tokio::test]
async fn the_work_of_a_session_is_over_when_its_pull_request_is_merged() {
    let r = rig();
    let c = cookie(&r.app).await;
    session_lists(&r, &[A]).await;
    with_merge_request(&r, "abc");
    assert!(listed(&r, &c).await.is_empty(), "it is open");
    let merged = crate::pulls::PullView {
        state: "merged".into(),
        ..merge_request("abc")
    };
    let key = ("hp", "/r/slots/slot2", "eng-1301-inbox");
    let key = (key.0.into(), key.1.into(), key.2.into());
    r.app.state.set_pulls([(key, merged)].into());
    assert_eq!(listed(&r, &c).await, vec![A]);
}

#[tokio::test]
async fn only_a_session_that_a_conversation_starts_is_asked_for_follow_ups() {
    let r = rig();
    mcp_on(&r);
    set_rules(&r, "allow", json!([]));
    r.fake.stub("tmux new", Output::ok_with("hp-eng-1301\n"));
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let start = json!({ "machine": "hp", "folder": "slot2", "prompt": "fix the inbox" });
    for result in [
        tool_call(&r, "start_session", start.clone()).await,
        dispatch_tool(&r, None, "start_session", start.clone()).await,
    ] {
        assert_eq!(result["isError"], false, "{result}");
    }
    assert!(ran(&r, "fix the inbox"));
    assert!(!ran(&r, "Follow-ups:"), "nobody would see them");
    let id = dispatch_conversation(&r).await;
    let result = dispatch_tool(&r, Some(&id), "start_session", start).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, "Follow-ups:"));
}

#[tokio::test]
async fn a_finished_or_deleted_run_leaves_its_follow_ups_in_the_list() {
    let r = rig();
    let c = cookie(&r.app).await;
    let run = run_lists(&r, &[A]);
    assert!(listed(&r, &c).await.is_empty());
    let mut done = r.app.pipelines.run(&run).unwrap();
    done.state = RunState::Done;
    done.waiting = None;
    done.steps.get_mut("implement").unwrap().sections = Default::default();
    r.app.pipelines.put(done);
    assert_eq!(listed(&r, &c).await, vec![A]);
    let shown = get(&r, &c, &format!("/api/runs/{run}")).await;
    let group = &shown["card"]["followups"];
    assert_eq!(
        group["items"][0]["text"], A,
        "also when they are all it says"
    );
    assert_eq!(group["now"], false);
    r.app.pipelines.delete_run(&run).unwrap();
    assert_eq!(group["there"], true);
    let list = get(&r, &c, "/api/follow-ups").await;
    assert_eq!(list["open"][0]["work"]["label"], "COM-12 Fix the login");
    assert_eq!(list["open"][0]["now"], false);
    assert_eq!(list["open"][0]["there"], false, "nothing to open any more");
}

#[tokio::test]
async fn only_a_signed_in_person_decides() {
    let r = rig();
    run_lists(&r, &[A]);
    let req = Request::post("/api/follow-ups/decide")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .body(Body::from(
            json!({ "ids": ids(&r), "choice": "ticket" }).to_string(),
        ))
        .unwrap();
    let (status, _, _) = send(&r.app, req).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for (url, body) in [
        ("/api/follow-ups/delete", json!({ "ids": ids(&r) })),
        ("/api/follow-ups/clear", json!({})),
    ] {
        let req = Request::post(url)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, _, _) = send(&r.app, req).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{url}");
    }
    assert_eq!(ids(&r).len(), 1);
    mcp_on(&r);
    let ask = rpc("tools/list", json!({}));
    let (_, tools) = mcp(&r.app, Some("yb_secret"), None, ask).await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"send_to_session"), "{names:?}");
    let decides = |n: &&str| n.contains("follow") || n.contains("ticket");
    assert!(!names.iter().any(decides), "{names:?}");
}

#[tokio::test]
async fn the_log_says_what_became_of_each_follow_up() {
    let r = rig();
    let c = cookie(&r.app).await;
    linear(&r, 1, 0).await;
    let run = run_lists(
        &r,
        &[A, B, "The README names the old port", "The tests are slow"],
    );
    for (i, choice) in ["later", "ticket", "drop", "now"].into_iter().enumerate() {
        let (status, body) = decide(&r, &c, &ids(&r)[i..=i], choice).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let made = "Made COM-41 from a follow-up";
    for (what, text, title) in [
        ("followup.later", "Kept a follow-up for later", A),
        ("followup.ticket", made, "the API key is in the debug log"),
        (
            "followup.dropped",
            "Dropped a follow-up",
            "The README names the old port",
        ),
        (
            "followup.done_now",
            "Had a follow-up done in the same change",
            "The tests are slow",
        ),
    ] {
        let e = one(&r, what);
        assert_eq!((e.who, e.text.as_str()), (Who::You, text));
        assert_eq!((e.outside.as_str(), &e.run), (title, &run));
    }
    assert_eq!(one(&r, "followup.ticket").ticket, "COM-41");

    let dropped = ids(&r)[2..=2].to_vec();
    post(&r, &c, "/api/follow-ups/undo", json!({ "ids": dropped })).await;
    let e = one(&r, "followup.undone");
    assert_eq!(e.text, "Brought back a dropped follow-up");
    assert_eq!(e.outside, "The README names the old port");
}

#[tokio::test]
async fn the_log_has_only_the_follow_ups_that_were_really_done() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (id, _) = session_lists(&r, &[A, B]).await;
    r.fake
        .stub("load-buffer", Output::failed(1, "no server running"));
    set_rules(&r, "ask", json!([]));
    let (status, _) = decide(&r, &c, &ids(&r)[..1], "now").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let said = |r: &Rig| logged(r).iter().any(|e| e.what.starts_with("followup."));
    assert!(!said(&r), "it was not sent");

    r.fake.restub("load-buffer", Output::ok_with(""));
    let (status, body) = decide(&r, &c, &ids(&r)[..1], "now").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let e = one(&r, "followup.done_now");
    assert_eq!(
        (e.machine.as_str(), e.session.as_str(), &e.conversation),
        ("hp", "hp-eng-1301", &id)
    );
}

#[tokio::test]
async fn a_deleted_follow_up_is_gone_from_every_list_count_and_card() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (_, from) = session_lists(&r, &[A, B]).await;
    let urgent = ids(&r)[1..].to_vec();
    let body = json!({ "ids": urgent });
    let (status, body) = post(&r, &c, "/api/follow-ups/delete", body).await;
    assert_eq!((status, body), (StatusCode::OK, json!({ "ok": true })));
    assert!(listed(&r, &c).await.is_empty());
    let state = get(&r, &c, "/state").await;
    assert_eq!(
        (&state["follow_ups"], &state["proposals"]),
        (&json!(0), &json!(0))
    );
    let now = get(&r, &c, "/api/now").await;
    let cards = now["cards"].as_array().unwrap();
    let urgent_card = |x: &Value| x["id"].as_str().unwrap().starts_with("followups:");
    assert!(!cards.iter().any(urgent_card), "{now}");
    let e = one(&r, "followup.deleted");
    assert_eq!(
        (e.who, e.text.as_str(), e.outside.as_str()),
        (
            Who::You,
            "Deleted a follow-up",
            "the API key is in the debug log"
        )
    );
    assert_eq!(e.why, "dropped", "deleting one nobody decided drops it");
    note(&r, &from, None, &[A, B]);
    assert_eq!(
        ids(&r).len(),
        1,
        "the agent lists it again, and it stays deleted"
    );
}

#[tokio::test]
async fn a_delete_says_why_it_cannot_be_done() {
    let r = rig();
    let c = cookie(&r.app).await;
    session_lists(&r, &[A, B]).await;
    let url = "/api/follow-ups/delete";
    let (status, body) = post(&r, &c, url, json!({ "ids": [] })).await;
    assert_eq!(
        (status, &body["error"]),
        (
            StatusCode::BAD_REQUEST,
            &json!("choose at least one follow-up")
        )
    );
    let (status, _) = post(&r, &c, url, json!({ "ids": ["nothere1"] })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let first = ids(&r)[..1].to_vec();
    let store = r.app.dispatch.follow_ups();
    store
        .claim(&first, Choice::Ticket, chrono::Local::now())
        .unwrap();
    let (status, body) = post(&r, &c, url, json!({ "ids": ids(&r) })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(ids(&r).len(), 2, "nothing was deleted");
}

#[tokio::test]
async fn clear_takes_decided_follow_ups_of_finished_work_only() {
    let r = rig();
    let c = cookie(&r.app).await;
    const README: &str = "The README names the old port";
    run_lists(&r, &[A]);
    session_lists(&r, &[README, "The tests are slow"]).await;
    let mut gone = r.app.state.snapshot("hp").unwrap();
    gone.sessions.remove(0);
    hp(&r, true, gone);
    let store = r.app.dispatch.follow_ups();
    let earlier = chrono::Local::now() - chrono::Duration::minutes(5);
    let id = |t: &str| vec![store.all().into_iter().find(|f| f.text == t).unwrap().id];
    store.claim(&id(A), Choice::Drop, earlier).unwrap();
    store.claim(&id(README), Choice::Drop, earlier).unwrap();
    let (status, body) = post(&r, &c, "/api/follow-ups/clear", json!({})).await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({ "ok": true, "cleared": 1 }))
    );
    let left: Vec<String> = store.all().into_iter().map(|f| f.text).collect();
    assert_eq!(
        left,
        vec![A.to_string(), "The tests are slow".to_string()],
        "its run still goes on, and one nobody decided stays"
    );
    let e = one(&r, "followup.deleted");
    assert_eq!((e.outside.as_str(), e.why.as_str()), (README, ""));
}

#[tokio::test]
async fn clear_leaves_the_decided_ones_of_a_session_that_can_still_be_sent_work() {
    let r = rig();
    let c = cookie(&r.app).await;
    session_lists(&r, &[A]).await;
    with_merge_request(&r, "abc");
    let merged = crate::pulls::PullView {
        state: "merged".into(),
        ..merge_request("abc")
    };
    let key = ("hp", "/r/slots/slot2", "eng-1301-inbox");
    let key = (key.0.into(), key.1.into(), key.2.into());
    r.app.state.set_pulls([(key, merged)].into());
    let store = r.app.dispatch.follow_ups();
    let earlier = chrono::Local::now() - chrono::Duration::minutes(5);
    store
        .claim(&[store.all()[0].id.clone()], Choice::Drop, earlier)
        .unwrap();
    let (status, body) = post(&r, &c, "/api/follow-ups/clear", json!({})).await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({ "ok": true, "cleared": 0 }))
    );
    assert_eq!(store.all().len(), 1, "its session still takes Do it now");
}

fn slots_project(r: &Rig) {
    r.app
        .settings
        .change(|cfg| {
            cfg.projects.add("hp", "/r/slots");
            Ok(())
        })
        .unwrap();
}

fn tick(r: &Rig) {
    let cfg = r.app.config().unwrap();
    let view = r.app.state.view(&cfg, r.app.ports.as_ref(), "localhost");
    r.app.dispatch.place_follow_ups(&view);
}

fn folder(r: &Rig) -> (String, String) {
    let work = r.app.dispatch.follow_ups().all().remove(0).work;
    (work.machine, work.path)
}

async fn to_do(r: &Rig, c: &str) -> Vec<Value> {
    get(r, c, "/api/todos").await["items"]
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_session_s_follow_up_keeps_its_folder_after_the_session_is_gone() {
    let r = rig();
    session_lists(&r, &[A]).await;
    tick(&r);
    let there = ("hp".to_string(), "/r/slots/slot2".to_string());
    assert_eq!(folder(&r), there);
    let mut gone = r.app.state.snapshot("hp").unwrap();
    gone.sessions.remove(0);
    hp(&r, true, gone);
    tick(&r);
    assert_eq!(folder(&r), there, "the next tick keeps it");
}

#[tokio::test]
async fn one_kept_for_later_moves_to_the_to_do_list_of_its_project() {
    let r = rig();
    let c = cookie(&r.app).await;
    slots_project(&r);
    session_lists(&r, &[A, "The README names the old port"]).await;
    let all = ids(&r);
    let (status, body) = decide(&r, &c, &all[..1], "todo").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("not kept for later"),
        "{body}"
    );
    assert!(to_do(&r, &c).await.is_empty(), "nothing undecided moves");

    decide(&r, &c, &all, "later").await;
    assert_eq!(get(&r, &c, "/state").await["follow_ups"], 2);
    let (status, body) = decide(&r, &c, &all[..1], "todo").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["added"], json!(["TODO-1"]));
    let items = to_do(&r, &c).await;
    assert_eq!(items.len(), 1);
    assert_eq!(
        (&items[0]["title"], &items[0]["project"], &items[0]["by"]),
        (&json!(A), &json!("hp:/r/slots"), &json!("you"))
    );
    assert_eq!(choices(&r), [json!("todo"), json!("later")]);
    assert_eq!(
        get(&r, &c, "/state").await["follow_ups"],
        1,
        "one moved to To do is not counted open"
    );
    assert_eq!(listed(&r, &c).await, ["The README names the old port"]);
    let e = one(&r, "followup.todo");
    assert_eq!(
        (e.who, e.text.as_str(), e.outside.as_str()),
        (Who::You, "Moved a follow-up to To do as TODO-1 in slots", A)
    );

    let (status, _) = decide(&r, &c, &all[..1], "todo").await;
    assert_eq!(status, StatusCode::CONFLICT, "only once");
    assert_eq!(to_do(&r, &c).await.len(), 1);
}

#[tokio::test]
async fn a_run_s_follow_up_moves_to_the_to_do_list_of_the_project_its_code_was_written_in() {
    let r = rig();
    let c = cookie(&r.app).await;
    r.app
        .settings
        .change(|cfg| {
            cfg.projects.add("hp", "/r/app");
            Ok(())
        })
        .unwrap();
    let mut run = linear_run(&r, &[A]);
    let st = run.state_of("implement");
    st.machine = "hp".into();
    st.path = "/r/app-worktrees/com-12".into();
    st.repo = "/r/app".into();
    note(
        &r,
        &from_run(&run),
        Some(&crate::pipeline::work_of(&run)),
        &[A],
    );
    r.app.pipelines.put(run);
    decide(&r, &c, &ids(&r), "later").await;
    let (status, body) = decide(&r, &c, &ids(&r), "todo").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = to_do(&r, &c).await;
    assert_eq!(
        (&items[0]["title"], &items[0]["project"]),
        (&json!(A), &json!("hp:/r/app"))
    );
    let e = one(&r, "followup.todo");
    assert_eq!(e.text, "Moved a follow-up to To do as TODO-1 in app");
}

#[tokio::test]
async fn an_older_follow_up_or_one_outside_every_project_has_no_project_yet() {
    let r = rig();
    let c = cookie(&r.app).await;
    run_lists(&r, &[A]);
    session_lists(&r, &[B]).await;
    let all = ids(&r);
    decide(&r, &c, &all, "later").await;
    let (status, body) = decide(&r, &c, &all, "todo").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = to_do(&r, &c).await;
    let shown: Vec<(&Value, &Value)> = items.iter().map(|t| (&t["title"], &t["project"])).collect();
    assert_eq!(
        shown,
        [
            (&json!(A), &Value::Null),
            (&json!("the API key is in the debug log"), &Value::Null)
        ]
    );
    let notes = items[0]["notes"].as_str().unwrap();
    assert!(
        notes.contains("Found by an agent while it worked on COM-12"),
        "{notes}"
    );
    let moved: Vec<String> = logged(&r)
        .into_iter()
        .filter(|e| e.what == "followup.todo")
        .map(|e| e.text)
        .collect();
    assert_eq!(
        moved,
        [
            "Moved a follow-up to To do as TODO-1 with no project yet",
            "Moved a follow-up to To do as TODO-2 with no project yet"
        ]
    );
}

#[tokio::test]
async fn a_full_to_do_list_keeps_it_for_later() {
    let r = rig();
    let c = cookie(&r.app).await;
    session_lists(&r, &[A, "The README names the old port"]).await;
    decide(&r, &c, &ids(&r), "later").await;
    for n in 0..199 {
        let at = chrono::Local::now();
        let by = crate::todos::By::You;
        r.app
            .todos
            .add(None, &format!("Item {n}"), "", by, at)
            .unwrap();
    }
    let (status, body) = decide(&r, &c, &ids(&r), "todo").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let said = body["error"].as_str().unwrap();
    assert!(
        said.starts_with("Added TODO-200. Then this went wrong: There are 200 open items"),
        "{said}"
    );
    assert_eq!(
        choices(&r),
        [json!("todo"), json!("later")],
        "the one that did not fit stays"
    );

    let (status, body) = decide(&r, &c, &ids(&r)[1..], "todo").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("There are 200 open items"),
        "{body}"
    );
    let left = r.app.dispatch.follow_ups().all().remove(1);
    assert!((left.open(), left.busy) == (true, false), "{left:?}");
}
