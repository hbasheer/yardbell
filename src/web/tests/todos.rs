use super::activity::{logged, one};
use super::*;
use crate::todos::By;

const APP: &str = "hp:/r/app";
const SHOP: &str = "pro:/code/shop";

async fn get(r: &Rig, url: &str) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    get_json(r, url.to_string(), c).await
}

async fn post(r: &Rig, url: &str, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    let (status, _, text) = post_json(&r.app, &c, url, &body.to_string()).await;
    (status, serde_json::from_str(&text).unwrap_or(json!(text)))
}

fn projects(r: &Rig) {
    r.app
        .settings
        .change(|cfg| {
            cfg.projects.add("hp", "/r/app");
            cfg.projects.add("pro", "/code/shop");
            cfg.projects
                .set_mode(SHOP, Some(crate::agent_mode::Mode::Ai))
        })
        .unwrap();
}

async fn add(r: &Rig, project: Option<&str>, title: &str) -> u64 {
    let (status, body) = post(
        r,
        "/api/todos/add",
        json!({ "project": project, "title": title, "notes": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["item"]["id"].as_u64().unwrap()
}

async fn titles(r: &Rig) -> Vec<String> {
    let (status, body) = get(r, "/api/todos").await;
    assert_eq!(status, StatusCode::OK);
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap().to_string())
        .collect()
}

async fn item(r: &Rig, id: u64) -> serde_json::Value {
    let (_, body) = get(r, "/api/todos").await;
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .cloned()
        .unwrap_or_default()
}

async fn counted(r: &Rig) -> u64 {
    let (_, state) = get(r, "/state").await;
    state["todos"].as_u64().unwrap()
}

#[tokio::test]
async fn an_added_item_is_listed_with_its_project_counted_and_logged() {
    let r = rig();
    projects(&r);
    assert_eq!(counted(&r).await, 0, "the count is sent even at 0");
    let (status, body) = post(
        &r,
        "/api/todos/add",
        json!({ "project": APP, "title": "  Fix the flaky login spec ", "notes": "It fails on CI" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["item"]["id"], 1);
    assert_eq!(body["item"]["label"], "TODO-1");

    let (_, list) = get(&r, "/api/todos").await;
    let first = &list["items"][0];
    assert_eq!(first["title"], "Fix the flaky login spec");
    assert_eq!(first["notes"], "It fails on CI");
    assert_eq!(first["project"], APP);
    assert_eq!(first["by"], "you");
    assert_eq!(first["state"], "open");
    assert_eq!(first["gone"], false);
    assert_eq!(first["session_ended"], false);
    assert_eq!(
        list["projects"],
        json!([
            { "id": APP, "name": "app", "machine": "hp", "path": "/r/app", "mode": "human" },
            { "id": SHOP, "name": "shop", "machine": "pro", "path": "/code/shop", "mode": "ai" },
        ])
    );
    assert_eq!(list["stopped"], false);
    assert_eq!(counted(&r).await, 1);

    let line = one(&r, "todo.added");
    assert_eq!(line.who, Who::You);
    assert_eq!(line.text, "Added TODO-1 to app");
    assert_eq!(line.outside, "Fix the flaky login spec");
    assert_eq!(
        (line.machine.as_str(), line.folder.as_str()),
        ("hp", "r/app"),
        "a folder Yardbell does not list is named like a session started there"
    );
    assert!(line.ticket.is_empty(), "a to do is never a ticket");

    r.app.stop.set("", chrono::Local::now()).unwrap();
    let (_, list) = get(&r, "/api/todos").await;
    assert_eq!(list["stopped"], true);
}

#[tokio::test]
async fn a_removed_project_keeps_its_items_under_no_longer_a_project() {
    let r = rig();
    projects(&r);
    let shop = add(&r, Some(SHOP), "Shop one").await;
    add(&r, Some(APP), "App one").await;
    add(&r, None, "Loose").await;
    add(&r, Some(APP), "App two").await;
    assert_eq!(
        titles(&r).await,
        ["Loose", "App one", "App two", "Shop one"]
    );

    let (status, _) = post(&r, "/api/projects/delete", json!({ "id": SHOP })).await;
    assert_eq!(status, StatusCode::OK);
    add(&r, Some(APP), "App three").await;
    let (_, list) = get(&r, "/api/todos").await;
    let ids: Vec<&str> = list["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [APP]);
    assert_eq!(
        titles(&r).await,
        ["Loose", "App one", "App two", "App three", "Shop one"]
    );
    let gone = item(&r, shop).await;
    assert_eq!(gone["project"], SHOP, "the item keeps its project id");
    assert_eq!(gone["gone"], true);

    let (status, body) = post(
        &r,
        "/api/todos/edit",
        json!({ "id": shop, "title": "Shop renamed", "notes": "", "project": SHOP }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "words change in place: {body}");
    let (status, body) = post(
        &r,
        "/api/todos/edit",
        json!({ "id": shop, "title": "Shop renamed", "notes": "", "project": APP }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "Move to… a project: {body}");
    assert_eq!(item(&r, shop).await["gone"], false);
}

#[tokio::test]
async fn edit_move_done_reopen_and_delete_change_the_list_and_say_so() {
    let r = rig();
    projects(&r);
    let a = add(&r, Some(APP), "A").await;
    let b = add(&r, Some(APP), "B").await;
    let c = add(&r, Some(APP), "C").await;

    let (status, body) = post(
        &r,
        "/api/todos/edit",
        json!({ "id": b, "title": "B two", "notes": "more", "project": APP }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["item"]["title"], "B two");
    assert_eq!(body["item"]["notes"], "more");
    assert_eq!(one(&r, "todo.edited").text, "Changed TODO-2 in app");

    let (status, _) = post(&r, "/api/todos/move", json!({ "id": c, "index": 0 })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(titles(&r).await, ["C", "A", "B two"]);
    assert_eq!(one(&r, "todo.moved").text, "Moved TODO-3 to place 1 in app");

    let (status, body) = post(&r, "/api/todos/done", json!({ "id": a })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["item"]["state"], "done");
    assert_eq!(counted(&r).await, 2, "a done item is not counted");
    assert_eq!(
        titles(&r).await,
        ["C", "B two", "A"],
        "done items come last"
    );
    assert_eq!(one(&r, "todo.done").text, "Finished TODO-1 in app");
    let (status, _) = post(&r, "/api/todos/done", json!({ "id": a })).await;
    assert_eq!(status, StatusCode::OK);
    one(&r, "todo.done");

    let (status, body) = post(&r, "/api/todos/reopen", json!({ "id": a })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["item"]["state"], "open");
    assert_eq!(titles(&r).await, ["A", "C", "B two"], "put back at the top");
    assert_eq!(counted(&r).await, 3);
    assert_eq!(one(&r, "todo.reopened").text, "Put TODO-1 back in app");

    let (status, body) = post(&r, "/api/todos/delete", json!({ "id": c })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deleted"], c);
    assert_eq!(titles(&r).await, ["A", "B two"]);
    assert_eq!(counted(&r).await, 2);
    let line = one(&r, "todo.deleted");
    assert_eq!(line.text, "Deleted TODO-3 from app");
    assert_eq!(line.outside, "C");
    assert_eq!(line.who, Who::You);

    let (status, _) = post(
        &r,
        "/api/todos/edit",
        json!({ "id": b, "title": "B two", "notes": "more", "project": null }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries: Vec<String> = logged(&r)
        .into_iter()
        .filter(|e| e.what == "todo.edited")
        .map(|e| e.text)
        .collect();
    assert_eq!(entries.last().unwrap(), "Moved TODO-2 to No project yet");
    assert_eq!(titles(&r).await, ["B two", "A"]);
}

#[tokio::test]
async fn a_change_that_cannot_be_made_is_refused_and_says_why() {
    let r = rig();
    projects(&r);
    let a = add(&r, Some(APP), "A").await;

    let (status, body) = post(
        &r,
        "/api/todos/add",
        json!({ "project": "hp:/r/nowhere", "title": "X", "notes": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "there is no such project");
    let (status, body) = post(
        &r,
        "/api/todos/add",
        json!({ "project": APP, "title": "  ", "notes": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "A to do needs a title.");
    let (status, _) = post(
        &r,
        "/api/todos/edit",
        json!({ "id": a, "title": "A", "notes": "", "project": "hp:/r/nowhere" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = post(
        &r,
        "/api/todos/edit",
        json!({ "id": a, "title": "two\nlines", "notes": "", "project": APP }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "A title is one line.");

    post(&r, "/api/todos/done", json!({ "id": a })).await;
    let (status, _) = post(&r, "/api/todos/move", json!({ "id": a, "index": 0 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a done item has no place");

    for route in ["edit", "move", "done", "reopen", "delete"] {
        let body = json!({ "id": 99, "title": "X", "notes": "", "project": null, "index": 0 });
        let (status, answer) = post(&r, &format!("/api/todos/{route}"), body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{route}");
        assert_eq!(answer["error"], "TODO-99 is not there any more", "{route}");
    }
    assert!(
        logged(&r)
            .iter()
            .filter(|e| e.what.starts_with("todo."))
            .all(|e| e.what == "todo.added" || e.what == "todo.done"),
        "a refused change writes no line"
    );
}

#[tokio::test]
async fn a_started_session_is_known_to_have_ended_only_from_a_look_after_its_start() {
    let r = rig();
    projects(&r);
    let now = chrono::Local::now();
    let hour = chrono::Duration::hours(1);
    let start = |title: &str, machine: &str, session: &str, at| {
        let todo = r.app.todos.add(Some(APP), title, "", By::You, now).unwrap();
        r.app
            .todos
            .start_session(todo.id, By::You, machine, session, false, at)
            .unwrap()
            .id
    };
    let running = start("Running", "hp", "hp-eng-1301", now - hour);
    let ended = start("Ended", "hp", "hp-gone", now - hour);
    let fresh = start("Fresh", "hp", "hp-fresh", now + hour);
    let unread = start("Unread", "pro", "pro-gone", now - hour);

    assert_eq!(item(&r, running).await["session_ended"], false);
    let gone = item(&r, ended).await;
    assert_eq!(gone["session_ended"], true);
    assert_eq!(gone["state"], "started");
    assert_eq!(gone["started"]["by"], "you");
    assert_eq!(gone["started"]["session"], "hp-gone");
    assert_eq!(
        item(&r, fresh).await["session_ended"],
        false,
        "the machine's last look came before the start"
    );
    assert_eq!(
        item(&r, unread).await["session_ended"],
        false,
        "a machine that does not answer says nothing"
    );
    assert_eq!(counted(&r).await, 4, "started items are open");
}

#[tokio::test]
async fn a_look_that_was_under_way_at_the_start_does_not_end_the_session() {
    let r = rig();
    projects(&r);
    let now = chrono::Local::now();
    let todo = r.app.todos.add(Some(APP), "New", "", By::You, now).unwrap();
    r.app
        .todos
        .start_session(todo.id, By::You, "hp", "hp-new", false, now)
        .unwrap();
    let looked = |at| {
        r.app.state.update(MachineStatus {
            name: "hp".into(),
            up: true,
            reason: None,
            snapshot: Some(Snapshot::default()),
            checked_at: at,
        })
    };

    looked(now + chrono::Duration::seconds(1));
    assert_eq!(
        item(&r, todo.id).await["session_ended"],
        false,
        "the look may have read tmux before the session was made"
    );
    looked(now + chrono::Duration::seconds(11));
    assert_eq!(
        item(&r, todo.id).await["session_ended"],
        true,
        "a look that finished after the longest a look takes began after the start"
    );
}

#[tokio::test]
async fn an_item_dispatch_added_says_so() {
    let r = rig();
    let todo = r
        .app
        .todos
        .add(
            None,
            "From Dispatch",
            "",
            By::Dispatch,
            chrono::Local::now(),
        )
        .unwrap();
    assert_eq!(item(&r, todo.id).await["by"], "dispatch");
}

const SLOT: &str = "hp:/r/slots/slot2";

fn an_ai_slot(r: &Rig) {
    r.app
        .settings
        .change(|cfg| {
            cfg.projects.add("hp", "/r/slots/slot2");
            cfg.projects
                .set_mode(SLOT, Some(crate::agent_mode::Mode::Ai))
        })
        .unwrap();
}

async fn start(r: &Rig, todo: u64) -> (StatusCode, serde_json::Value) {
    r.fake.stub("tmux new", Output::ok_with("hp-eng-1301-2\n"));
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    post(
        r,
        "/sessions",
        json!({ "machine": "hp", "folder": "slot2", "prompt": "Fix the inbox", "todo": todo }),
    )
    .await
}

fn looked(r: &Rig, sessions: &[&str], at: chrono::DateTime<chrono::Local>) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions.retain(|s| s.tmux.is_none());
    for name in sessions {
        snap.sessions.push(crate::snapshot::Session {
            machine: "hp".into(),
            agent: "claude".into(),
            pid: 10,
            cwd: "/r/slots/slot2".into(),
            folder: "slot2".into(),
            branch: "eng-1301-inbox".into(),
            ticket: "ENG-1301".into(),
            tmux: Some(name.to_string()),
            activity: crate::snapshot::Activity::Idle,
            stopped: None,
            resets: None,
        });
    }
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: at,
    });
}

fn driver(state: &serde_json::Value, tmux: &str) -> serde_json::Value {
    state["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["tmux"] == tmux)
        .unwrap_or_else(|| panic!("no {tmux} in {state}"))["driver"]
        .clone()
}

#[tokio::test]
async fn a_session_started_from_an_item_is_yours_where_the_ai_works() {
    let r = rig();
    an_ai_slot(&r);
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "hp-eng-1301-2");

    let todo = item(&r, id).await;
    assert_eq!(todo["state"], "started");
    assert_eq!(todo["started"]["by"], "you");
    assert_eq!(todo["started"]["machine"], "hp");
    assert_eq!(todo["started"]["session"], "hp-eng-1301-2");
    assert_eq!(todo["session_ended"], false);
    let line = one(&r, "todo.started");
    assert_eq!(line.text, "Started a session for TODO-1 in slot2");
    assert_eq!(line.outside, "Fix the inbox");
    assert_eq!(
        (
            line.machine.as_str(),
            line.folder.as_str(),
            line.session.as_str()
        ),
        ("hp", "slot2", "hp-eng-1301-2")
    );
    assert!(
        logged(&r)
            .iter()
            .all(|e| !e.what.starts_with("mode.") || e.what == "mode.set"),
        "starting is not taking over"
    );

    let key = crate::agent_mode::session_key("hp", "hp-eng-1301-2");
    let cfg = r.app.config().unwrap();
    let before_tmux = r.app.state.view(&cfg, r.app.ports.as_ref(), "");
    r.app
        .hands
        .observe(&before_tmux.sessions, &["hp"], &[], chrono::Local::now())
        .unwrap();
    assert_eq!(
        r.app.hands.get(&key).map(|h| h.driver),
        Some(crate::agent_mode::Driver::You),
        "a tick from before tmux made the session keeps the hand"
    );
    looked(&r, &["hp-eng-1301-2"], chrono::Local::now());
    let (_, state) = get(&r, "/state").await;
    assert_eq!(driver(&state, "hp-eng-1301-2"), "you", "{state}");
}

#[tokio::test]
async fn an_unknown_started_or_done_item_starts_no_session() {
    let r = rig();
    an_ai_slot(&r);
    let now = chrono::Local::now();
    let (status, body) = start(&r, 99).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.to_string().contains("TODO-99 is not there any more"),
        "{body}"
    );

    let running = add(&r, Some(SLOT), "Running").await;
    r.app
        .todos
        .start_session(running, By::You, "hp", "hp-eng-1301", false, now)
        .unwrap();
    let (status, body) = start(&r, running).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains("is started already"), "{body}");

    let finished = add(&r, Some(SLOT), "Finished").await;
    r.app.todos.done(finished, now).unwrap();
    let (status, body) = start(&r, finished).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains("is done"), "{body}");

    assert!(!ran(&r, "tmux new"), "no session was started");
    assert!(r.app.hands.get("session:hp:hp-eng-1301-2").is_none());
}

#[tokio::test]
async fn an_item_being_started_starts_no_second_session_or_run() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let starting = r.app.todos.hold(id).unwrap();
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body.to_string().contains("TODO-1 is starting already"),
        "{body}"
    );
    assert!(!ran(&r, "tmux new"), "no session was started");
    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(r.app.pipelines.runs().is_empty(), "no run was started");

    drop(starting);
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn an_item_whose_session_ended_shows_it_and_can_start_again() {
    let r = rig();
    an_ai_slot(&r);
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let later = chrono::Local::now() + chrono::Duration::seconds(11);
    looked(&r, &["hp-eng-1301-2"], later);
    assert_eq!(item(&r, id).await["session_ended"], false);
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    looked(&r, &[], later);
    assert_eq!(item(&r, id).await["session_ended"], true);
    let first = item(&r, id).await["started"]["at"].clone();
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let todo = item(&r, id).await;
    assert_eq!(todo["state"], "started");
    assert_ne!(
        todo["started"]["at"], first,
        "the start again is a new start"
    );
    assert_eq!(
        logged(&r)
            .iter()
            .filter(|e| e.what == "todo.started")
            .count(),
        2
    );
}

async fn a_pipeline(r: &Rig) -> String {
    let (status, def) = post(
        r,
        "/api/pipelines",
        json!({ "template": "Implement my tickets" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{def}");
    def["id"].as_str().unwrap().to_string()
}

async fn run(r: &Rig, todo: u64, pipeline: &str) -> (StatusCode, serde_json::Value) {
    post(
        r,
        "/api/todos/run",
        json!({ "id": todo, "pipeline": pipeline }),
    )
    .await
}

#[tokio::test]
async fn a_run_from_an_item_works_in_its_project_and_is_yours() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let (_, body) = post(
        &r,
        "/api/todos/add",
        json!({ "project": SLOT, "title": "Fix the inbox", "notes": "It shows old mail" }),
    )
    .await;
    let id = body["item"]["id"].as_u64().unwrap();
    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["item"]["state"], "started");
    let run_id = body["run"]["id"].as_str().unwrap().to_string();

    let run = r.app.pipelines.run(&run_id).unwrap();
    let ticket = run.subject.ticket.clone().unwrap();
    assert_eq!(
        (
            ticket.source.as_str(),
            ticket.item_id.as_str(),
            ticket.id.as_str(),
            ticket.title.as_str(),
            ticket.description.as_str()
        ),
        ("todo", "1", "TODO-1", "Fix the inbox", "It shows old mail")
    );
    assert_eq!(
        run.place,
        crate::pipeline::record::Place {
            machine: "hp".into(),
            folder: "slot2".into(),
            branch: "todo-1-fix-the-inbox".into(),
            path: "/r/slots/slot2".into(),
        }
    );
    assert_eq!(run.started_by, "you");
    let cfg = r.app.config().unwrap();
    assert_eq!(
        crate::agent_mode::run_driver(&cfg, &r.app.hands, &run),
        Some(crate::agent_mode::Driver::You),
        "the AI works in the slot, but this run is yours"
    );

    let todo = item(&r, id).await;
    assert_eq!(todo["state"], "started");
    assert_eq!(todo["started"]["by"], "you");
    assert_eq!(todo["started"]["run"], run_id.as_str());
    let line = one(&r, "todo.started");
    assert_eq!(
        line.text,
        "Started a run of Implement my tickets for TODO-1 in slot2"
    );
    assert_eq!(line.outside, "Fix the inbox");
    assert_eq!(
        (
            line.machine.as_str(),
            line.folder.as_str(),
            line.run.as_str()
        ),
        ("hp", "slot2", run_id.as_str()),
        "the folder's name, as session lines give it"
    );
    assert!(line.ticket.is_empty());
    assert!(
        logged(&r)
            .iter()
            .all(|e| !e.what.starts_with("mode.") || e.what == "mode.set"),
        "starting is not taking over"
    );
}

#[tokio::test]
async fn a_run_is_refused_for_a_started_item_or_one_with_nowhere_to_work() {
    let r = rig();
    an_ai_slot(&r);
    projects(&r);
    let pipeline = a_pipeline(&r).await;
    let now = chrono::Local::now();
    let refused = |status: StatusCode, body: serde_json::Value, want: StatusCode, says: &str| {
        assert_eq!(status, want, "{body}");
        assert!(body.to_string().contains(says), "{says}: {body}");
    };

    let slot = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, body) = run(&r, slot, "nope").await;
    refused(
        status,
        body,
        StatusCode::NOT_FOUND,
        "there is no pipeline nope",
    );
    let (status, body) = run(&r, 99, &pipeline).await;
    refused(
        status,
        body,
        StatusCode::NOT_FOUND,
        "TODO-99 is not there any more",
    );

    let loose = add(&r, None, "Loose").await;
    let (status, body) = run(&r, loose, &pipeline).await;
    refused(
        status,
        body,
        StatusCode::BAD_REQUEST,
        "TODO-2 has no project yet. Pick its project first.",
    );
    let unlisted = add(&r, Some(APP), "App").await;
    let (status, body) = run(&r, unlisted, &pipeline).await;
    refused(
        status,
        body,
        StatusCode::CONFLICT,
        "Yardbell does not list the folder /r/app on hp",
    );
    let away = add(&r, Some(SHOP), "Shop").await;
    let (status, body) = run(&r, away, &pipeline).await;
    refused(
        status,
        body,
        StatusCode::CONFLICT,
        "pro is not reached, so the run cannot start there",
    );
    let finished = add(&r, Some(SLOT), "Finished").await;
    r.app.todos.done(finished, now).unwrap();
    let (status, body) = run(&r, finished, &pipeline).await;
    refused(status, body, StatusCode::CONFLICT, "TODO-5 is done");
    assert!(r.app.pipelines.runs().is_empty(), "nothing was started");

    let (status, body) = run(&r, slot, &pipeline).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = run(&r, slot, &pipeline).await;
    refused(
        status,
        body,
        StatusCode::CONFLICT,
        "TODO-1 is started already",
    );
    let (status, body) = post(
        &r,
        "/api/pipelines",
        json!({ "template": "Implement from a diagram" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = run(&r, slot, body["id"].as_str().unwrap()).await;
    refused(
        status,
        body,
        StatusCode::CONFLICT,
        "TODO-1 is started already",
    );
    assert_eq!(r.app.pipelines.runs().len(), 1, "one run for one item");
}

#[tokio::test]
async fn a_second_run_is_refused_while_the_first_still_works_on_the_item() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = post(&r, "/api/todos/reopen", json!({ "id": id })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(item(&r, id).await["state"], "open");

    let (status, body) = post(
        &r,
        "/api/pipelines",
        json!({ "template": "Implement from a diagram" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = run(&r, id, body["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body.to_string()
            .contains("TODO-1 is started already in a run of Implement my tickets"),
        "{body}"
    );
    assert_eq!(r.app.pipelines.runs().len(), 1, "one run for one item");
    assert_eq!(item(&r, id).await["state"], "open");
}

#[tokio::test]
async fn a_run_can_start_from_an_item_whose_session_ended() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let later = chrono::Local::now() + chrono::Duration::seconds(11);
    looked(&r, &["hp-eng-1301-2"], later);
    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::CONFLICT, "the session goes on: {body}");

    looked(&r, &[], later);
    assert_eq!(item(&r, id).await["session_ended"], true);
    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let todo = item(&r, id).await;
    assert_eq!(todo["state"], "started");
    assert_eq!(todo["started"]["run"], body["run"]["id"]);
    assert!(todo["started"].get("session").is_none(), "{todo}");
}

#[tokio::test]
async fn an_item_of_a_removed_project_starts_no_session_or_run() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, _) = post(&r, "/api/projects/delete", json!({ "id": SLOT })).await;
    assert_eq!(status, StatusCode::OK);
    let says =
        "TODO-1 is in hp:/r/slots/slot2, which is no longer a project. Move it to one first.";

    let (status, body) = start(&r, id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains(says), "{body}");
    assert!(!ran(&r, "tmux new"), "no session was started");

    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains(says), "{body}");
    assert!(r.app.pipelines.runs().is_empty(), "no run was started");
    assert_eq!(item(&r, id).await["state"], "open");
}

#[tokio::test]
async fn a_dropped_run_puts_its_item_back_first_with_a_note() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let first = add(&r, Some(SLOT), "First").await;
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    let (status, body) = run(&r, id, &pipeline).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let run_id = body["run"]["id"].as_str().unwrap().to_string();
    let (status, body) = post(&r, &format!("/api/runs/{run_id}/drop"), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let todo = item(&r, id).await;
    assert_eq!(todo["state"], "open");
    assert_eq!(todo["note"], "The run was dropped");
    assert_eq!(todo["note_run"], run_id.as_str());
    assert_eq!(todo["order"], 0);
    assert_eq!(item(&r, first).await["order"], 1);
}

#[tokio::test]
async fn an_item_s_run_is_listed_with_its_pipeline_for_the_link() {
    let r = rig();
    an_ai_slot(&r);
    let pipeline = a_pipeline(&r).await;
    let id = add(&r, Some(SLOT), "Fix the inbox").await;
    assert!(item(&r, id).await.get("pipeline").is_none());
    let (_, body) = run(&r, id, &pipeline).await;
    let run_id = body["run"]["id"].as_str().unwrap().to_string();
    assert_eq!(item(&r, id).await["pipeline"], pipeline.as_str());

    post(&r, &format!("/api/runs/{run_id}/drop"), json!({})).await;
    let todo = item(&r, id).await;
    assert_eq!(todo["note_run"], run_id.as_str());
    assert_eq!(
        todo["pipeline"],
        pipeline.as_str(),
        "the note links to the run"
    );
}
