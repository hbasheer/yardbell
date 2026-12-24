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

pub(super) async fn fake_linear(said: Arc<Mutex<Value>>) -> String {
    let app = axum::Router::new().fallback(move |Json(body): Json<Value>| {
        let said = said.clone();
        async move {
            let standing = body["query"]
                .as_str()
                .is_some_and(|q| q.contains("viewer { id }"));
            let slow = said.lock().unwrap()["slow"].as_u64();
            if let Some(ms) = slow.filter(|_| standing) {
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            }
            answered(&said, &body)
        }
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

pub(super) fn standing(assignee: &str, state: &str) -> Value {
    let todo = json!({ "id": "s-todo", "name": "Todo", "type": "unstarted", "position": 1.0 });
    json!({
        "id": "u", "assignee": { "id": assignee },
        "state": { "id": format!("s-{state}"), "name": state, "type": "unstarted", "position": 1.0 },
        "team": { "name": "COM", "states": { "nodes": [todo] } },
    })
}

pub(super) fn set_mode(r: &Rig, project: &str, mode: Mode) {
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

pub(super) fn said_with(tickets: Value) -> Arc<Mutex<Value>> {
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

fn slots_listed(r: &Rig) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.folder_paths.insert("slots".into(), "/r/slots".into());
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: Local::now(),
    });
}

fn a_pipeline(r: &Rig, id: &str, name: &str, machine: Value) -> Definition {
    let def = json!({
        "id": id, "name": name, "enabled": false, "version": 1,
        "trigger": { "kind": "manual" }, "start": "plan",
        "steps": [
            { "id": "plan", "name": "Plan", "kind": "plan", "machines": [], "next": { "pass": "build" } },
            {
                "id": "build", "name": "Build", "kind": "agent", "instructions": "Work",
                "machine": machine, "workspace": { "kind": "new_worktree" }, "session": "new",
            },
        ],
    });
    let cfg = r.app.config().unwrap();
    r.app
        .pipelines
        .library()
        .save(serde_json::from_value(def).unwrap(), &cfg)
        .unwrap()
}

fn conversation_of(r: &Rig, key: &str) -> String {
    match r.app.taken.marks().get(key) {
        Some(Mark::Took { conversation, .. }) => conversation.clone(),
        other => panic!("{key} is not taken: {other:?}"),
    }
}

pub(super) async fn taken_item(r: &Rig) -> (u64, String) {
    ai_project(r, &fake_linear(said_with(json!([]))).await).await;
    super::agent_mode::ai_slots(r).await;
    slots_listed(r);
    a_pipeline(r, "p1", "P1", json!({ "pick": [] }));
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let id = todo(r, "Fix the inbox");
    let key = format!("ticket:todo:{id}");
    assert_eq!(look(&r.app, Local::now(), true).await, [key.as_str()]);
    (id, conversation_of(r, &key))
}

pub(super) async fn taken_ticket(r: &Rig, said: &Arc<Mutex<Value>>) -> String {
    ai_project(r, &fake_linear(said.clone()).await).await;
    slots_listed(r);
    a_pipeline(r, "p1", "P1", json!({ "pick": [] }));
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    {
        let mut said = said.lock().unwrap();
        said["tickets"] = json!([com("COM-2", "Todo")]);
        said["standing"]["u-COM-2"] = standing("me", "Todo");
    }
    assert_eq!(look(&r.app, Local::now(), true).await, ["ticket:COM-2"]);
    conversation_of(r, "ticket:COM-2")
}

fn runs_of(r: &Rig, key: &str) -> Vec<crate::pipeline::record::Run> {
    r.app
        .pipelines
        .runs()
        .into_iter()
        .filter(|run| run.key == key)
        .collect()
}

#[tokio::test]
async fn the_ai_runs_its_to_do_item_in_its_project_and_it_stays_the_ais() {
    let r = rig();
    let (id, conversation) = taken_item(&r).await;
    let result = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let run = runs_of(&r, &format!("ticket:todo:{id}")).pop().unwrap();
    assert_eq!(run.started_by, crate::pipeline::record::STARTED_BY_AI);
    assert_eq!(
        (run.place.machine.as_str(), run.place.path.as_str()),
        ("hp", "/r/slots")
    );
    let key = crate::agent_mode::run_key(&run.id);
    assert!(r.app.hands.get(&key).is_none(), "no hand: the AI drives it");
    let item = r.app.todos.get(id).unwrap();
    assert_eq!(item.started.unwrap().by, crate::todos::By::Ai);
    assert_eq!(
        r.app.dispatch.ai_conversation_of(&key),
        Some(conversation.clone())
    );
    assert!(matches!(
        r.app.taken.marks().get(&format!("ticket:todo:{id}")),
        Some(Mark::Took { run: Some(taken), .. }) if *taken == run.id
    ));
    assert!(super::activity::logged(&r)
        .iter()
        .any(|e| e.who == Who::Ai && e.what == "run.started"));
    let again = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert!(text(&again).contains("is already in a run of"), "{again}");
    assert_eq!(runs_of(&r, &format!("ticket:todo:{id}")).len(), 1);
}

#[tokio::test]
async fn a_work_conversation_starts_only_its_own_work() {
    let r = rig();
    let (id, conversation) = taken_item(&r).await;
    let other = json!({ "id": "p1", "tickets": ["COM-9"] });
    let result = dispatch_tool(&r, Some(&conversation), "run_pipeline", other).await;
    assert!(
        text(&result).contains(
            "This conversation follows TODO-1. It starts only that, in slots on hp, /r/slots."
        ),
        "{result}"
    );
    assert!(r.app.pipelines.runs().is_empty());
    let own = json!({ "id": "p1", "tickets": [format!("TODO-{id}")] });
    let result = dispatch_tool(&r, Some(&conversation), "run_pipeline", own).await;
    assert_eq!(
        result["isError"], false,
        "naming its own item is fine: {result}"
    );
}

#[tokio::test]
async fn the_ai_cannot_run_a_pipeline_that_could_land_in_a_human_place() {
    let r = rig();
    let (_, conversation) = taken_item(&r).await;
    a_pipeline(&r, "p2", "On mini", json!({ "name": "mini" }));
    let result = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p2" }),
    )
    .await;
    assert!(
        text(&result).starts_with("Refused, not run: this is in a Human place"),
        "{result}"
    );
    assert!(r.app.pipelines.runs().is_empty());
}

#[tokio::test]
async fn a_session_for_its_item_must_be_in_its_project() {
    let r = rig();
    let (id, conversation) = taken_item(&r).await;
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let on_mini = json!({ "machine": "mini", "path": "/r/slots/slot2", "prompt": "Fix the inbox" });
    let result = dispatch_tool(&r, Some(&conversation), "start_session", on_mini).await;
    assert!(
        text(&result).starts_with("Refused, not run: this is in a Human place"),
        "{result}"
    );
    let elsewhere = json!({ "machine": "hp", "path": "/r/app", "prompt": "Fix the inbox" });
    let result = dispatch_tool(&r, Some(&conversation), "start_session", elsewhere).await;
    assert!(text(&result).starts_with("Refused, not run"), "{result}");
    assert!(r.app.todos.get(id).unwrap().started.is_none());
    let home = json!({ "machine": "hp", "path": "/r/slots/slot2", "prompt": "Fix the inbox" });
    let result = dispatch_tool(&r, Some(&conversation), "start_session", home).await;
    assert_eq!(result["isError"], false, "{result}");
    let started: Value = serde_json::from_str(&text(&result)).unwrap();
    let name = started["name"].as_str().unwrap();
    let item = r.app.todos.get(id).unwrap().started.unwrap();
    assert_eq!(item.by, crate::todos::By::Ai);
    assert_eq!(item.session.as_deref(), Some(name));
    let session = format!("hp:{name}");
    assert!(matches!(
        r.app.taken.marks().get(&format!("ticket:todo:{id}")),
        Some(Mark::Took { session: Some(s), .. }) if *s == session
    ));
    let hand = r.app.hands.get(&format!("session:{session}"));
    assert!(
        hand.as_ref()
            .is_none_or(|h| h.driver == crate::agent_mode::Driver::Ai),
        "no hand of yours: {hand:?}"
    );
}

#[tokio::test]
async fn a_ticket_moved_before_the_run_is_left() {
    let r = rig();
    let said = said_with(json!([]));
    let conversation = taken_ticket(&r, &said).await;
    said.lock().unwrap()["standing"]["u-COM-2"] = standing("me", "In Progress");
    let result = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert!(
        text(&result).contains("COM-2 is no longer yours in a status the AI takes, so it was left"),
        "{result}"
    );
    assert!(r.app.pipelines.runs().is_empty());
    assert!(!r.app.taken.marks().contains_key("ticket:COM-2"));
    assert!(super::activity::logged(&r)
        .iter()
        .any(|e| e.what == "ai.left" && e.text.starts_with("The AI left COM-2")));
}

#[tokio::test]
async fn a_trigger_cannot_start_what_the_ai_runs() {
    let r = rig();
    let said = said_with(json!([]));
    let conversation = taken_ticket(&r, &said).await;
    let result = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let run = runs_of(&r, "ticket:COM-2").pop().unwrap();
    assert_eq!(run.started_by, crate::pipeline::record::STARTED_BY_AI);
    assert_eq!(run.place.path, "/r/slots");
    let ticket = run.subject.ticket.unwrap();
    assert_eq!(
        (
            ticket.item_id.as_str(),
            ticket.url.as_str(),
            ticket.priority
        ),
        ("u-COM-2", "https://linear.app/c/issue/COM-2", 2)
    );
    let other = copied(&r);
    let refused = r
        .app
        .pipelines
        .start_alone(&other.id, linear_ticket("COM-2"), None, "a trigger")
        .unwrap_err();
    assert!(refused.ends_with("is already in a run of P1"), "{refused}");
}

#[tokio::test]
async fn a_run_you_take_over_frees_the_ais_room() {
    let r = rig();
    let (_, conversation) = taken_item(&r).await;
    with_levels(&r, |am| am.takes.at_once = 1);
    let result = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let run = r.app.pipelines.runs().pop().unwrap();
    let second = todo(&r, "Clean up the logs");
    assert!(
        look(&r.app, Local::now(), true).await.is_empty(),
        "the AI's run holds its room"
    );
    let c = cookie(&r.app).await;
    let url = format!("/api/runs/{}/take-over", run.id);
    let (status, body) = step_post(&r, &c, &url, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        look(&r.app, Local::now(), true).await,
        [format!("ticket:todo:{second}")]
    );
}

#[tokio::test]
async fn a_work_conversation_starts_no_group() {
    let r = rig();
    let (_, conversation) = taken_item(&r).await;
    let group = json!({ "title": "Fix the inbox two ways", "children": [
        { "label": "a", "machine": "hp", "path": "/r/slots/slot2", "branch": "eng-1-a", "new_branch": true, "prompt": "Work" },
        { "label": "b", "machine": "hp", "path": "/r/slots/slot2", "branch": "eng-1-b", "new_branch": true, "prompt": "Work" },
    ] });
    let result = dispatch_tool(&r, Some(&conversation), "start_group", group).await;
    assert!(
        text(&result).starts_with("Refused, not run: this conversation follows TODO-1 and starts only that work, with run_pipeline or start_session"),
        "{result}"
    );
    assert!(r.app.dispatch.pending(&conversation).is_empty());
    assert!(super::activity::logged(&r)
        .iter()
        .any(|e| e.who == Who::Ai && e.what == "step.rejected"));
}

#[tokio::test]
async fn the_ai_does_not_start_its_item_again_after_its_run_ended() {
    let r = rig();
    let (id, conversation) = taken_item(&r).await;
    let key = format!("ticket:todo:{id}");
    let p1 = json!({ "id": "p1" });
    let result = dispatch_tool(&r, Some(&conversation), "run_pipeline", p1.clone()).await;
    assert_eq!(result["isError"], false, "{result}");
    let run = runs_of(&r, &key).pop().unwrap();
    r.app.pipelines.drop_run(&run.id).unwrap();
    let item = r.app.todos.get(id).unwrap();
    assert_eq!(item.state, crate::todos::State::Open);
    assert_eq!(item.last_by, Some(crate::todos::By::Ai));
    let again = dispatch_tool(&r, Some(&conversation), "run_pipeline", p1).await;
    assert!(
        text(&again).contains("TODO-1 was started by the AI already"),
        "{again}"
    );
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let home = json!({ "machine": "hp", "path": "/r/slots/slot2", "prompt": "Fix the inbox" });
    let session = dispatch_tool(&r, Some(&conversation), "start_session", home).await;
    assert!(
        text(&session).contains("TODO-1 was started by the AI already"),
        "{session}"
    );
    assert_eq!(runs_of(&r, &key).len(), 1);
    assert!(r.app.todos.get(id).unwrap().started.is_none());
}

#[tokio::test]
async fn the_ai_does_not_start_its_ticket_again_after_its_run_ended() {
    let r = rig();
    let said = said_with(json!([]));
    let conversation = taken_ticket(&r, &said).await;
    let p1 = json!({ "id": "p1" });
    let result = dispatch_tool(&r, Some(&conversation), "run_pipeline", p1.clone()).await;
    assert_eq!(result["isError"], false, "{result}");
    let run = runs_of(&r, "ticket:COM-2").pop().unwrap();
    r.app.pipelines.drop_run(&run.id).unwrap();
    let again = dispatch_tool(&r, Some(&conversation), "run_pipeline", p1).await;
    assert!(
        text(&again).contains("COM-2 was started by the AI already"),
        "{again}"
    );
    assert_eq!(runs_of(&r, "ticket:COM-2").len(), 1);
}

#[tokio::test]
async fn the_ai_starts_one_session_for_its_ticket() {
    let r = rig();
    let said = said_with(json!([]));
    let conversation = taken_ticket(&r, &said).await;
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let home = json!({ "machine": "hp", "path": "/r/slots/slot2", "prompt": "Fix COM-2" });
    let first = dispatch_tool(&r, Some(&conversation), "start_session", home.clone()).await;
    assert_eq!(first["isError"], false, "{first}");
    let taken = |r: &Rig| match r.app.taken.marks().get("ticket:COM-2") {
        Some(Mark::Took { session, .. }) => session.clone(),
        other => panic!("COM-2 is not taken: {other:?}"),
    };
    let session = taken(&r);
    assert!(session.is_some());
    let second = dispatch_tool(&r, Some(&conversation), "start_session", home).await;
    assert!(
        text(&second).contains("COM-2 was started by the AI already"),
        "{second}"
    );
    assert_eq!(taken(&r), session);
    let run = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert!(
        text(&run).contains("COM-2 was started by the AI already"),
        "{run}"
    );
    assert!(runs_of(&r, "ticket:COM-2").is_empty());
}

#[tokio::test]
async fn the_ai_does_not_start_an_item_you_started_after_it_took_it() {
    let r = rig();
    let (id, conversation) = taken_item(&r).await;
    let key = format!("ticket:todo:{id}");
    let c = cookie(&r.app).await;
    let mine = json!({ "id": id, "pipeline": "p1" });
    let (status, body) = step_post(&r, &c, "/api/todos/run", mine).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let run = runs_of(&r, &key).pop().unwrap();
    r.app.pipelines.drop_run(&run.id).unwrap();
    let item = r.app.todos.get(id).unwrap();
    assert_eq!(item.state, crate::todos::State::Open);
    assert_eq!(item.last_by, Some(crate::todos::By::You));
    let result = dispatch_tool(
        &r,
        Some(&conversation),
        "run_pipeline",
        json!({ "id": "p1" }),
    )
    .await;
    assert!(
        text(&result).contains("This work is not the AI's any more"),
        "{result}"
    );
    assert_eq!(runs_of(&r, &key).len(), 1);
    assert!(r.app.todos.get(id).unwrap().started.is_none());
    assert!(!r.app.taken.marks().contains_key(&key));
}

async fn waiting(r: &Rig, titles: &[&str]) -> Vec<u64> {
    ai_project(r, &fake_linear(said_with(json!([]))).await).await;
    let ids = titles.iter().map(|title| todo(r, title)).collect();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    ids
}

pub(super) async fn waiting_item(r: &Rig) -> u64 {
    waiting(r, &["Fix the inbox"]).await[0]
}

fn lines_of(r: &Rig, what: &str) -> Vec<crate::journal::Entry> {
    super::activity::logged(r)
        .into_iter()
        .filter(|e| e.what == what)
        .collect()
}

#[tokio::test]
async fn start_with_these_starts_only_the_ticked() {
    let r = rig();
    let c = cookie(&r.app).await;
    waiting(&r, &["Fix the inbox", "Clean up the logs"]).await;
    let (status, body) = step_post(&r, &c, "/api/ai/next/start", json!({ "keys": [] })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = step_post(
        &r,
        &c,
        "/api/ai/next/start",
        json!({ "keys": ["ticket:todo:2"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["started"], json!(["ticket:todo:2"]));
    assert!(matches!(
        &r.app.wakes.queued("ticket:todo:2")[..],
        [Event::Picked { id, .. }] if id == "TODO-2"
    ));
    assert_eq!(next_of(&r), [("ticket:todo:1".to_string(), Why::Waiting)]);
    let given = lines_of(&r, "ai.next_started");
    assert_eq!(given.len(), 1, "{given:?}");
    assert_eq!(given[0].who, Who::You);
    assert_eq!(given[0].text, "You gave the AI TODO-2");
    let (status, body) = step_post(
        &r,
        &c,
        "/api/ai/next/start",
        json!({ "keys": ["ticket:todo:9"] }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.to_string()
            .contains("ticket:todo:9 is not in Next for the AI"),
        "{body}"
    );
    assert_eq!(next_of(&r).len(), 1, "nothing was taken from the list");
    r.app.stop.set("test", Local::now()).unwrap();
    let (status, body) = step_post(
        &r,
        &c,
        "/api/ai/next/start",
        json!({ "keys": ["ticket:todo:1"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains(crate::stop::REFUSED), "{body}");
    assert_eq!(next_of(&r).len(), 1);
}

#[tokio::test]
async fn start_now_goes_past_the_limit_because_you_asked() {
    let r = rig();
    let c = cookie(&r.app).await;
    ai_project(&r, &fake_linear(said_with(json!([]))).await).await;
    with_levels(&r, |am| am.takes.at_once = 1);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let first = todo(&r, "Fix the inbox");
    let second = todo(&r, "Clean up the logs");
    assert_eq!(
        look(&r.app, Local::now(), true).await,
        [format!("ticket:todo:{first}")]
    );
    let key = format!("ticket:todo:{second}");
    assert_eq!(next_of(&r), [(key.clone(), Why::Limit)]);
    let (status, body) = step_post(&r, &c, "/api/ai/next/start", json!({ "keys": [key] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(matches!(
        r.app.taken.marks().get(&key),
        Some(Mark::Took { .. })
    ));
    assert!(next_of(&r).is_empty());
}

#[tokio::test]
async fn not_this_one_hides_it_until_it_leaves_its_list() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = waiting_item(&r).await;
    let key = format!("ticket:todo:{id}");
    let (status, body) = step_post(
        &r,
        &c,
        "/api/ai/next/skip",
        json!({ "key": "ticket:todo:9" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = step_post(&r, &c, "/api/ai/next/skip", json!({ "key": key })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(next_of(&r).is_empty());
    let skipped = lines_of(&r, "ai.next_skipped");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert_eq!(skipped[0].who, Who::You);
    assert_eq!(skipped[0].text, "You told the AI not to take TODO-1");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(next_of(&r).is_empty(), "it stays out");
    assert!(matches!(
        r.app.taken.marks().get(&key),
        Some(Mark::Skipped { .. })
    ));
    r.app.todos.done(id, Local::now()).unwrap();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(
        !r.app.taken.marks().contains_key(&key),
        "its mark went with it"
    );
    r.app.todos.reopen(id).unwrap();
    assert_eq!(
        look(&r.app, Local::now(), true).await,
        [key.as_str()],
        "back, it is new"
    );
}

#[tokio::test]
async fn the_look_answers_what_waits() {
    let r = rig();
    let c = cookie(&r.app).await;
    ai_project(&r, &fake_linear(said_with(json!([]))).await).await;
    todo(&r, "Fix the inbox");
    let (status, body) = step_post(&r, &c, "/api/ai/look", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["next"][0]["why"], "waiting", "{body}");
    assert_eq!(body["next"][0]["key"], "ticket:todo:1", "{body}");
    assert_eq!(body["next"][0]["place"], "slots on hp", "{body}");
    assert!(
        r.app.wakes.queued("ticket:todo:1").is_empty(),
        "a look only lists"
    );
}

#[tokio::test]
async fn an_unplaced_item_that_waited_is_offered_and_start_now_asks_about_one() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_projects(&r, &["/r/slots"]);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let first = todo_in(&r, None, "Fix the inbox");
    let second = todo_in(&r, None, "Clean up the logs");
    let (status, body) = step_post(&r, &c, "/api/ai/look", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let keys = [
        format!("ticket:todo:{first}"),
        format!("ticket:todo:{second}"),
    ];
    let listed: Vec<(&str, &str, &str)> = body["next"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            let field = |k: &str| n[k].as_str().unwrap_or_default();
            (field("key"), field("place"), field("why"))
        })
        .collect();
    assert_eq!(
        listed,
        [
            (keys[0].as_str(), "", "waiting"),
            (keys[1].as_str(), "", "waiting")
        ],
        "{body}"
    );
    let (status, body) = step_post(&r, &c, "/api/ai/next/start", json!({ "keys": keys })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["started"], json!([keys[0]]), "{body}");
    assert_eq!(body["left"][0]["key"], keys[1], "{body}");
    assert!(
        body["left"][0]["why"]
            .as_str()
            .unwrap()
            .contains("one item at a time"),
        "{body}"
    );
    assert!(matches!(
        &r.app.wakes.queued(&keys[0])[..],
        [Event::Unplaced { id, .. }] if *id == format!("TODO-{first}")
    ));
    assert!(r.app.wakes.queued(&keys[1]).is_empty());
    assert!(matches!(
        r.app.taken.marks().get(&keys[0]),
        Some(Mark::Asked { .. })
    ));
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let (status, body) =
        step_post(&r, &c, "/api/ai/next/start", json!({ "keys": [keys[1]] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["started"], json!([]), "{body}");
    assert!(r.app.wakes.queued(&keys[1]).is_empty());
}

#[tokio::test]
async fn start_now_leaves_what_was_started_since_the_look() {
    let r = rig();
    let c = cookie(&r.app).await;
    let said = said_with(json!([com("COM-1", "Todo")]));
    said.lock().unwrap()["standing"]["u-COM-1"] = standing("me", "Todo");
    ai_project(&r, &fake_linear(said.clone()).await).await;
    let def = copied(&r);
    let id = todo(&r, "Fix the inbox");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let item = format!("ticket:todo:{id}");
    assert_eq!(
        next_of(&r),
        [
            ("ticket:COM-1".to_string(), Why::Waiting),
            (item.clone(), Why::Waiting)
        ]
    );
    r.app
        .todos
        .start_session(id, crate::todos::By::You, "hp", "mine", false, Local::now())
        .unwrap();
    r.app
        .pipelines
        .start_alone(&def.id, linear_ticket("COM-1"), None, "a trigger")
        .unwrap();
    let (status, listed) = get_json(&r, "/api/now?asks=true".into(), c.clone()).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["next"], json!([]), "{listed}");
    let (status, body) = step_post(
        &r,
        &c,
        "/api/ai/next/start",
        json!({ "keys": ["ticket:COM-1", item] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["started"], json!([]), "{body}");
    let whys: Vec<&str> = body["left"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["why"].as_str().unwrap())
        .collect();
    assert_eq!(
        whys,
        [
            "COM-1 is already in a run of Implement my tickets",
            "TODO-1 was started, closed or moved since the AI looked",
        ],
        "{body}"
    );
    for key in ["ticket:COM-1", item.as_str()] {
        assert!(
            !matches!(r.app.taken.marks().get(key), Some(Mark::Took { .. })),
            "{key}"
        );
        assert!(r.app.wakes.queued(key).is_empty(), "{key}");
    }
    assert!(lines_of(&r, "ai.took").is_empty());
    assert!(lines_of(&r, "ai.next_started").is_empty());
}

#[tokio::test]
async fn next_leaves_out_what_is_no_longer_in_an_ai_place() {
    let r = rig();
    let c = cookie(&r.app).await;
    waiting_item(&r).await;
    set_mode(&r, SLOTS, Mode::Human);
    let (status, listed) = get_json(&r, "/api/now?asks=true".into(), c.clone()).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["next"], json!([]), "{listed}");
}

fn session_gone(r: &Rig, name: &str) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions.retain(|s| s.tmux.as_deref() != Some(name));
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: Local::now(),
    });
}

#[tokio::test]
async fn an_item_the_ai_started_is_not_retaken_when_it_comes_back() {
    let r = rig();
    let (id, conversation) = taken_item(&r).await;
    let key = format!("ticket:todo:{id}");
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let home = json!({ "machine": "hp", "path": "/r/slots/slot2", "prompt": "Fix the inbox" });
    let result = dispatch_tool(&r, Some(&conversation), "start_session", home).await;
    assert_eq!(result["isError"], false, "{result}");
    let started: Value = serde_json::from_str(&text(&result)).unwrap();
    session_gone(&r, started["name"].as_str().unwrap());
    let queued = r.app.wakes.queued(&key).len();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(
        matches!(r.app.taken.marks().get(&key), Some(Mark::Took { .. })),
        "its session ended while the item is Started"
    );
    r.app.todos.reopen(id).unwrap();
    assert!(
        look(&r.app, Local::now(), true).await.is_empty(),
        "put back, it is not the AI's to start again"
    );
    r.app.todos.done(id, Local::now()).unwrap();
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    r.app.todos.reopen(id).unwrap();
    assert!(
        look(&r.app, Local::now(), true).await.is_empty(),
        "reopened, it is not the AI's to start again"
    );
    assert_eq!(r.app.wakes.queued(&key).len(), queued, "no new Picked");
    assert_eq!(lines_of(&r, "ai.took").len(), 1);
}

#[tokio::test]
async fn two_looks_at_once_take_a_ticket_once() {
    let r = rig();
    let said = said_with(json!([]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    {
        let mut said = said.lock().unwrap();
        said["tickets"] = json!([com("COM-2", "Todo")]);
        said["standing"]["u-COM-2"] = standing("me", "Todo");
        said["slow"] = json!(300);
    }
    let (a, b) = tokio::join!(
        look(&r.app, Local::now(), true),
        look(&r.app, Local::now(), true)
    );
    assert_eq!([a, b].concat(), ["ticket:COM-2"]);
    assert_eq!(r.app.wakes.queued("ticket:COM-2").len(), 1);
    assert_eq!(lines_of(&r, "ai.took").len(), 1);
}

#[tokio::test]
async fn a_conversation_that_follows_a_run_starts_no_run_for_a_ticket() {
    let r = rig();
    let said = said_with(json!([com("COM-9", "Todo")]));
    ai_project(&r, &fake_linear(said.clone()).await).await;
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let def = json!({
        "id": "p2", "name": "P2", "enabled": false, "version": 1,
        "trigger": { "kind": "manual" }, "start": "plan",
        "steps": [
            { "id": "plan", "name": "Plan", "kind": "plan", "machines": ["hp"], "next": { "pass": "build" } },
            {
                "id": "build", "name": "Build", "kind": "agent", "instructions": "Work",
                "machine": { "name": "hp" }, "workspace": { "kind": "new_worktree" }, "session": "new",
            },
        ],
    });
    let cfg = r.app.config().unwrap();
    r.app
        .pipelines
        .library()
        .save(serde_json::from_value(def).unwrap(), &cfg)
        .unwrap();
    let conversation = r.app.dispatch.ai_conversation(&crate::ai::AiWork {
        key: "run:r5".into(),
        title: "Fix COM-1".into(),
    });
    let other = json!({ "id": "p2", "tickets": ["COM-9"] });
    let result = dispatch_tool(&r, Some(&conversation), "run_pipeline", other).await;
    assert!(
        text(&result).starts_with(
            "Refused, not run: the AI starts a ticket's run only in the conversation of work it took"
        ),
        "{result}"
    );
    assert!(r.app.pipelines.runs().is_empty());
}

#[tokio::test]
async fn work_whose_turn_ended_without_a_start_waits_in_next() {
    let r = rig();
    let (id, _) = taken_item(&r).await;
    let key = format!("ticket:todo:{id}");
    let due = crate::web::ai_api::due_now(&r.app);
    assert!(due.iter().any(|(w, _)| w.key == key), "{due:?}");
    r.app.wakes.told(&key);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(matches!(
        r.app.taken.marks().get(&key),
        Some(Mark::Waiting { .. })
    ));
    assert_eq!(next_of(&r), [(key.clone(), Why::Waiting)]);
    let left = lines_of(&r, "ai.left");
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(
        left[0]
            .text
            .starts_with("The AI left TODO-1: its turn ended"),
        "{left:?}"
    );
    let c = cookie(&r.app).await;
    let (status, body) = step_post(&r, &c, "/api/ai/next/start", json!({ "keys": [key] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["started"], json!([key]), "{body}");
}

#[tokio::test]
async fn work_whose_turn_keeps_failing_stays_the_ais_and_says_so_once() {
    let r = rig();
    let (id, _) = taken_item(&r).await;
    let key = format!("ticket:todo:{id}");
    let mut conversation = String::new();
    for _ in 0..4 {
        let at = Local::now() + chrono::Duration::hours(2);
        let due = r.app.wakes.due_at(&r.app.dispatch, |_| true, at);
        let (work, _) = due.iter().find(|(w, _)| w.key == key).expect("due again");
        conversation = r.app.dispatch.ai_conversation(work);
        crate::web::ai_api::turn_failed(&r.app, &conversation, work);
    }
    assert!(!r.app.wakes.queued(&key).is_empty(), "its news is kept");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(lines_of(&r, "ai.left").is_empty(), "it is not let go");
    let stuck = lines_of(&r, "ai.stuck");
    assert_eq!(stuck.len(), 1, "{stuck:?}");
    assert_eq!(stuck[0].conversation, conversation);
}

#[tokio::test]
async fn a_placement_the_ai_did_not_propose_lets_the_next_item_be_placed() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let first = todo_in(&r, None, "Fix the inbox");
    let second = todo_in(&r, None, "Clean up the logs");
    look(&r.app, Local::now(), true).await;
    let key = format!("ticket:todo:{first}");
    let due = crate::web::ai_api::due_now(&r.app);
    assert!(due.iter().any(|(w, _)| w.key == key), "{due:?}");
    assert!(
        look(&r.app, Local::now(), true).await.is_empty(),
        "its turn goes on"
    );
    assert!(matches!(
        r.app.taken.marks().get(&key),
        Some(Mark::Asked { .. })
    ));
    r.app.wakes.told(&key);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(matches!(
        r.app.taken.marks().get(&key),
        Some(Mark::Skipped { .. })
    ));
    assert!(matches!(
        &r.app.wakes.queued(&format!("ticket:todo:{second}"))[..],
        [Event::Unplaced { id, .. }] if *id == format!("TODO-{second}")
    ));
}

#[tokio::test]
async fn a_place_switched_human_and_back_between_looks_lists_what_came_meanwhile() {
    let r = rig();
    let c = cookie(&r.app).await;
    ai_project(&r, &fake_linear(said_with(json!([]))).await).await;
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    let mode = |m: &str| json!({ "id": SLOTS, "mode": m });
    let (status, body) = step_post(&r, &c, "/api/projects/mode", mode("human")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let by_hand = todo(&r, "Fix the inbox");
    let (status, body) = step_post(&r, &c, "/api/projects/mode", mode("ai")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert_eq!(
        next_of(&r),
        [(format!("ticket:todo:{by_hand}"), Why::Waiting)]
    );

    set_mode(&r, SLOTS, Mode::Human);
    crate::web::ai_takes::forget_what_left(&r.app);
    let in_the_file = todo(&r, "Clean up the logs");
    set_mode(&r, SLOTS, Mode::Ai);
    assert!(look(&r.app, Local::now(), true).await.is_empty());
    assert!(next_of(&r).contains(&(format!("ticket:todo:{in_the_file}"), Why::Waiting)));
}
