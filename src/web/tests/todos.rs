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
        ("hp", "/r/app")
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
            .start_session(todo.id, By::You, machine, session, at)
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
        .start_session(todo.id, By::You, "hp", "hp-new", now)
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
