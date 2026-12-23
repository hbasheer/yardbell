use super::agent_mode::{with_levels, with_projects};
use super::ai::text;
use super::*;
use crate::agent_mode::Mode;
use crate::ai::takes::{Mark, Why};
use crate::ai::wake::Event;
use crate::journal::Who;
use crate::pipeline::definition::Definition;
use crate::pipeline::linear::Linear;
use crate::pipeline::record::{Subject, TicketRef};
use crate::web::ai_takes::look;
use chrono::Local;
use std::sync::Mutex;

const SLOTS: &str = "hp:/r/slots";

fn answered(said: &Mutex<Value>, body: &Value) -> String {
    let mut said = said.lock().unwrap();
    let query = body["query"].as_str().unwrap_or_default().to_string();
    if !said["asked"].is_array() {
        said["asked"] = json!([]);
    }
    said["asked"].as_array_mut().unwrap().push(json!(query));
    if said["errors"].is_array() {
        return json!({ "errors": said["errors"] }).to_string();
    }
    let id = body["variables"]["id"].as_str().unwrap_or_default();
    if query.contains("assignedIssues") {
        return json!({ "data": { "viewer": { "assignedIssues": { "nodes": said["tickets"] } } } })
            .to_string();
    }
    if query.contains("viewer { id }") {
        return json!({ "data": { "viewer": { "id": "me" }, "issue": said["standing"][id] } })
            .to_string();
    }
    json!({ "data": { "issue": {
        "identifier": id, "description": "Fix it", "state": { "type": "unstarted" },
        "inverseRelations": { "nodes": [] }, "comments": { "nodes": [] },
    } } })
    .to_string()
}

async fn fake_linear(said: Arc<Mutex<Value>>) -> String {
    let app = axum::Router::new().fallback(move |Json(body): Json<Value>| {
        let said = said.clone();
        async move { answered(&said, &body) }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/graphql")
}

fn com(id: &str, state: &str) -> Value {
    json!({
        "id": format!("u-{id}"), "identifier": id, "title": format!("Fix {id}"),
        "url": format!("https://linear.app/c/issue/{id}"), "priority": 2,
        "createdAt": "2026-12-01T09:00:00.000Z", "state": { "name": state },
    })
}

fn standing(assignee: &str, state: &str) -> Value {
    let todo = json!({ "id": "s-todo", "name": "Todo", "type": "unstarted", "position": 1.0 });
    json!({
        "id": "u", "assignee": { "id": assignee },
        "state": { "id": format!("s-{state}"), "name": state, "type": "unstarted", "position": 1.0 },
        "team": { "name": "COM", "states": { "nodes": [todo] } },
    })
}

fn set_mode(r: &Rig, project: &str, mode: Mode) {
    let yml = r._dir.path().join("yardbell.yml");
    let mut cfg = Config::load(&yml).unwrap();
    cfg.projects.set_mode(project, Some(mode)).unwrap();
    cfg.save(&yml).unwrap();
}

async fn ai_project(r: &Rig, linear: &str) {
    with_projects(r, &["/r/slots"]);
    set_mode(r, SLOTS, Mode::Ai);
    with_levels(r, |am| am.linear_to = Some(SLOTS.into()));
    r.app.pipelines.use_linear(Linear::with_url(linear));
    let mut secrets = r.app.secrets().unwrap();
    secrets
        .set("linear", "lin_api_test", chrono::Utc::now())
        .unwrap();
    secrets.save().unwrap();
}

fn todo(r: &Rig, title: &str) -> u64 {
    todo_in(r, Some(SLOTS), title)
}

fn todo_in(r: &Rig, project: Option<&str>, title: &str) -> u64 {
    r.app
        .todos
        .add(project, title, "", crate::todos::By::You, Local::now())
        .unwrap()
        .id
}

fn next_of(r: &Rig) -> Vec<(String, Why)> {
    r.app
        .taken
        .next()
        .into_iter()
        .map(|n| (n.work.key, n.why))
        .collect()
}

fn said_with(tickets: Value) -> Arc<Mutex<Value>> {
    Arc::new(Mutex::new(json!({ "tickets": tickets, "standing": {} })))
}

fn copied(r: &Rig) -> Definition {
    let cfg = r.app.config().unwrap();
    r.app
        .pipelines
        .library()
        .copy_template("Implement my tickets", &cfg)
        .unwrap()
}

fn a_merging_copy(r: &Rig) -> Definition {
    let mut def = json!(copied(r));
    def["name"] = json!("Implement and merge");
    let steps = def["steps"].as_array_mut().unwrap();
    let qa = steps.iter_mut().find(|s| s["id"] == "qa").unwrap();
    let after = qa["next"]["pass"].clone();
    qa["next"]["pass"] = json!("merge");
    steps.push(json!({
        "id": "merge", "name": "Merge", "kind": "command",
        "command": "gh pr merge --squash", "approved": "gh pr merge --squash",
        "next": { "pass": after, "fail": "wait", "needs_you": "wait" },
    }));
    let def: Definition = serde_json::from_value(def).unwrap();
    let cfg = r.app.config().unwrap();
    r.app.pipelines.library().save(def, &cfg).unwrap()
}

fn linear_ticket(id: &str) -> Subject {
    Subject {
        ticket: Some(TicketRef {
            source: String::new(),
            item_id: format!("u-{id}"),
            id: id.into(),
            title: format!("Fix {id}"),
            url: format!("https://linear.app/c/issue/{id}"),
            ..TicketRef::default()
        }),
        pr: None,
    }
}

#[tokio::test]
async fn the_first_look_after_any_switch_starts_nothing_and_lists_what_waits() {
    let r = rig();
    let said = said_with(json!([com("COM-1", "Todo")]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    todo(&r, "Fix the inbox");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert_eq!(
        next_of(&r),
        [
            ("ticket:COM-1".to_string(), Why::Waiting),
            ("ticket:todo:1".to_string(), Why::Waiting)
        ]
    );
    assert!(r.app.wakes.queued("ticket:COM-1").is_empty());
    let id = todo(&r, "Clean up the logs");
    assert_eq!(
        look(&r.app, Local::now(), true).await,
        [format!("ticket:todo:{id}")]
    );
    assert!(
        matches!(&r.app.wakes.queued(&format!("ticket:todo:{id}"))[..], [Event::Picked { id, .. }] if id == "TODO-2")
    );
    assert_eq!(r.app.taken.next().len(), 2, "what waited still waits");
    assert!(
        look(&r.app, Local::now(), false).await.is_empty(),
        "not due again within 3 minutes"
    );
}

#[tokio::test]
async fn a_new_linear_ticket_wakes_the_ai_once() {
    let r = rig();
    let said = said_with(json!([com("COM-1", "Todo")]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    let fits = copied(&r);
    let merges = a_merging_copy(&r);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    {
        let mut said = said.lock().unwrap();
        said["tickets"]
            .as_array_mut()
            .unwrap()
            .push(com("COM-2", "Todo"));
        said["standing"]["u-COM-2"] = standing("me", "Todo");
    }
    assert_eq!(look(&r.app, Local::now(), true).await, ["ticket:COM-2"]);
    let queued = r.app.wakes.queued("ticket:COM-2");
    let [Event::Picked {
        source,
        id,
        place,
        text,
        pipelines,
        ..
    }] = &queued[..]
    else {
        panic!("{queued:?}");
    };
    assert_eq!((source.as_str(), id.as_str()), ("Linear", "COM-2"));
    assert_eq!(place, "slots on hp, /r/slots");
    assert!(text.contains("Fix it"), "{text}");
    assert_eq!(
        pipelines,
        &[format!("{} ({})", fits.name, fits.id)],
        "not {}",
        merges.name
    );
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert_eq!(r.app.wakes.queued("ticket:COM-2").len(), 1);
    let conversation = r.app.dispatch.ai_conversation_of("ticket:COM-2").unwrap();
    assert!(matches!(
        r.app.taken.marks().get("ticket:COM-2"),
        Some(Mark::Took { conversation: c, .. }) if *c == conversation
    ));
    let took: Vec<_> = super::activity::logged(&r)
        .into_iter()
        .filter(|e| e.what == "ai.took")
        .collect();
    assert_eq!(took.len(), 1);
    assert_eq!(took[0].who, Who::Ai);
    assert_eq!(took[0].conversation, conversation);
}

#[tokio::test]
async fn a_ticket_moved_or_reassigned_before_the_take_is_left() {
    let r = rig();
    let said = said_with(json!([]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    {
        let mut said = said.lock().unwrap();
        said["tickets"] = json!([com("COM-2", "Todo"), com("COM-3", "Todo")]);
        said["standing"]["u-COM-2"] = standing("me", "In Progress");
        said["standing"]["u-COM-3"] = standing("other", "Todo");
    }
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let marks = r.app.taken.marks();
    assert!(!marks.contains_key("ticket:COM-2"), "{marks:?}");
    assert!(!marks.contains_key("ticket:COM-3"), "{marks:?}");
    assert!(r.app.wakes.queued("ticket:COM-2").is_empty());
    let left: Vec<_> = super::activity::logged(&r)
        .into_iter()
        .filter(|e| e.what == "ai.left")
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.iter().all(|e| e.who == Who::Ai));
    assert!(left[0].text.starts_with("The AI left COM-2"), "{left:?}");
}

#[tokio::test]
async fn a_linear_error_forgets_nothing_and_says_why() {
    let r = rig();
    let said = said_with(json!([com("COM-1", "Todo")]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    *said.lock().unwrap() = json!({ "errors": [{ "message": "rate limited" }] });
    let id = todo(&r, "Fix the inbox");
    assert_eq!(
        look(&r.app, Local::now(), true).await,
        [format!("ticket:todo:{id}")],
        "the To do item is still taken"
    );
    assert_eq!(
        r.app.taken.problem().as_deref(),
        Some("Linear said: rate limited")
    );
    assert!(matches!(
        r.app.taken.marks().get("ticket:COM-1"),
        Some(Mark::Waiting { .. })
    ));
}

#[tokio::test]
async fn paused_or_stopped_the_ai_takes_nothing_and_takes_it_after_resume() {
    let r = rig();
    ai_project(&r, &fake_linear(said_with(json!([]))).await).await;
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    r.app.ai_pause.set("test", Local::now()).unwrap();
    let id = todo(&r, "Fix the inbox");
    let key = format!("ticket:todo:{id}");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert_eq!(next_of(&r), [(key.clone(), Why::Limit)]);
    r.app.ai_pause.clear().unwrap();
    assert_eq!(look(&r.app, Local::now(), true).await, [key]);
    r.app.stop.set("test", Local::now()).unwrap();
    todo(&r, "Clean up the logs");
    let before = r.app.taken.next();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert_eq!(r.app.taken.next(), before);
}

#[tokio::test]
async fn the_ai_never_takes_more_than_at_once() {
    let r = rig();
    ai_project(&r, &fake_linear(said_with(json!([]))).await).await;
    with_levels(&r, |am| am.takes.at_once = 1);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let first = todo(&r, "Fix the inbox");
    let second = todo(&r, "Clean up the logs");
    assert_eq!(
        look(&r.app, Local::now(), true).await,
        [format!("ticket:todo:{first}")]
    );
    assert_eq!(next_of(&r), [(format!("ticket:todo:{second}"), Why::Limit)]);
    assert!(
        look(&r.app, Local::now(), true).await.is_empty(),
        "the first still counts"
    );
}

#[tokio::test]
async fn a_human_project_s_items_are_never_taken() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    set_mode(&r, SLOTS, Mode::Human);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    todo(&r, "Fix the inbox");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    todo(&r, "Clean up the logs");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(r.app.taken.next().is_empty());
    assert!(r.app.taken.marks().is_empty());
}

#[tokio::test]
async fn linear_tickets_only_when_their_project_is_an_ai_place() {
    let r = rig();
    let said = said_with(json!([com("COM-1", "Todo")]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    set_mode(&r, SLOTS, Mode::Human);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(r
        .app
        .taken
        .next()
        .iter()
        .all(|n| !n.work.key.starts_with("ticket:COM-")));
    let asked = said.lock().unwrap()["asked"].clone();
    assert!(
        asked
            .as_array()
            .into_iter()
            .flatten()
            .all(|q| !q.as_str().unwrap_or_default().contains("assignedIssues")),
        "{asked}"
    );
}

#[tokio::test]
async fn a_ticket_a_pipeline_already_runs_is_never_the_ais() {
    let r = rig();
    let said = said_with(json!([]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    let def = copied(&r);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    {
        let mut said = said.lock().unwrap();
        said["tickets"] = json!([com("COM-2", "Todo")]);
        said["standing"]["u-COM-2"] = standing("me", "Todo");
    }
    let run = r
        .app
        .pipelines
        .start_alone(&def.id, linear_ticket("COM-2"), None, "a trigger")
        .unwrap();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(matches!(
        r.app.taken.marks().get("ticket:COM-2"),
        Some(Mark::Ran { .. })
    ));
    r.app.pipelines.drop_run(&run.id).unwrap();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(r.app.wakes.queued("ticket:COM-2").is_empty());
}

#[tokio::test]
async fn an_item_with_no_project_gets_one_placement_wake_at_a_time() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let first = todo_in(&r, None, "Fix the inbox");
    let second = todo_in(&r, None, "Clean up the logs");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let queued = r.app.wakes.queued(&format!("ticket:todo:{first}"));
    let [Event::Unplaced { id, projects, .. }] = &queued[..] else {
        panic!("{queued:?}");
    };
    assert_eq!(id, "TODO-1");
    assert_eq!(projects, &["slots (hp:/r/slots)".to_string()]);
    let other = format!("ticket:todo:{second}");
    assert!(r.app.wakes.queued(&other).is_empty());
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(r.app.wakes.queued(&other).is_empty());
    let due = crate::web::ai_api::due_now(&r.app);
    let keys: Vec<&str> = due.iter().map(|(w, _)| w.key.as_str()).collect();
    assert_eq!(keys, [format!("ticket:todo:{first}")]);
    assert!(matches!(&due[0].1[..], [Event::Unplaced { .. }]));
}

#[tokio::test]
async fn a_declined_placement_lets_the_next_item_be_placed() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    with_projects(&r, &["/r/slots"]);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let first = todo_in(&r, None, "Fix the inbox");
    let second = todo_in(&r, None, "Clean up the logs");
    look(&r.app, Local::now(), true).await;
    let key = format!("ticket:todo:{first}");
    let conversation = r.app.dispatch.ai_conversation(&crate::ai::AiWork {
        key: key.clone(),
        title: "TODO-1: Fix the inbox".into(),
    });
    let proposed = dispatch_tool(
        &r,
        Some(&conversation),
        "update_todo",
        json!({ "id": first, "project": SLOTS }),
    )
    .await;
    assert_eq!(text(&proposed), crate::mcp::AI_PROPOSED, "{proposed}");
    let step = r.app.dispatch.pending(&conversation).pop().unwrap();
    let c = cookie(&r.app).await;
    let url = format!("/dispatch/conversations/{conversation}/actions/{step}");
    let (status, body) = step_post(&r, &c, &url, json!({ "decision": "reject" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(matches!(
        r.app.taken.marks().get(&key),
        Some(Mark::Skipped { .. })
    ));
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(matches!(
        &r.app.wakes.queued(&format!("ticket:todo:{second}"))[..],
        [Event::Unplaced { id, .. }] if *id == format!("TODO-{second}")
    ));
}
