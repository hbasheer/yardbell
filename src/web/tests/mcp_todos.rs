use super::activity::one;
use super::*;
use crate::todos::{By, State};

const APP: &str = "hp:/r/app";
const SHOP: &str = "pro:/code/shop";

fn text(result: &serde_json::Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn answer(result: &serde_json::Value) -> serde_json::Value {
    serde_json::from_str(&text(result)).unwrap_or(json!(text(result)))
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

fn mine(r: &Rig, project: Option<&str>, title: &str) -> u64 {
    r.app
        .todos
        .add(project, title, "", By::You, chrono::Local::now())
        .unwrap()
        .id
}

fn titles(r: &Rig) -> Vec<String> {
    r.app.todos.list().into_iter().map(|t| t.title).collect()
}

async fn approve(r: &Rig, id: &str, step: &serde_json::Value) -> serde_json::Value {
    let c = cookie(&r.app).await;
    let url = format!(
        "/dispatch/conversations/{id}/actions/{}",
        step["id"].as_str().unwrap()
    );
    let (status, done) = step_post(r, &c, &url, json!({ "decision": "approve" })).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    done
}

fn waits(result: &serde_json::Value) {
    assert_eq!(result["isError"], false, "{result}");
    assert!(text(result).starts_with("Not run yet"), "{result}");
}

#[tokio::test]
async fn dispatch_and_clients_read_the_list_with_its_projects() {
    let r = rig();
    projects(&r);
    mine(&r, Some(SHOP), "Ship the cart");
    mine(&r, None, "Loose end");
    let id = dispatch_conversation(&r).await;
    let result = dispatch_tool(&r, Some(&id), "list_todos", json!({})).await;
    assert_eq!(result["isError"], false, "{result}");
    let list = answer(&result);
    let items: Vec<(&str, &str)> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["label"].as_str().unwrap(), t["title"].as_str().unwrap()))
        .collect();
    assert_eq!(
        items,
        [("TODO-2", "Loose end"), ("TODO-1", "Ship the cart")]
    );
    let shop = list["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == SHOP)
        .unwrap();
    assert_eq!(shop["mode"], "ai");

    mcp_on(&r);
    let result = tool_call(&r, "list_todos", json!({})).await;
    assert_eq!(answer(&result)["items"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_list_says_who_last_started_an_item_after_its_run_came_back() {
    let r = rig();
    projects(&r);
    let mine = mine(&r, Some(APP), "Fix the flaky login spec");
    let now = chrono::Local::now();
    r.app
        .todos
        .start_run(mine, By::You, "r1", false, now)
        .unwrap();
    r.app
        .todos
        .run_ended("r1", crate::todos::RunEnd::Dropped, now)
        .unwrap();
    let id = dispatch_conversation(&r).await;
    let result = dispatch_tool(&r, Some(&id), "list_todos", json!({})).await;
    let item = &answer(&result)["items"][0];
    assert_eq!(
        (&item["state"], &item["last_by"]),
        (&json!("open"), &json!("you")),
        "{item}"
    );
    assert!(item.get("started").is_none(), "{item}");
}

#[tokio::test]
async fn dispatch_adds_changes_and_deletes_items_as_dispatch() {
    let r = rig();
    projects(&r);
    set_rules(&r, "allow", json!([]));
    let id = dispatch_conversation(&r).await;
    let result = dispatch_tool(
        &r,
        Some(&id),
        "add_todo",
        json!({ "title": "Fix the flaky login spec", "notes": "It fails on CI", "project": APP }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let added = &answer(&result)["item"];
    assert_eq!(added["label"], "TODO-1");
    assert_eq!(added["by"], "dispatch");
    assert_eq!(added["project"], APP);
    let line = one(&r, "todo.added");
    assert_eq!(line.text, "Added TODO-1 to app");
    assert_eq!(line.who, Who::Dispatch);
    assert!(line.ticket.is_empty());

    let other = mine(&r, Some(APP), "Mine first");
    assert_eq!(r.app.todos.get(other).unwrap().order, 1);
    let result = dispatch_tool(
        &r,
        Some(&id),
        "update_todo",
        json!({ "id": other, "title": "Mine, reworded", "order": 0 }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let changed = r.app.todos.get(other).unwrap();
    assert_eq!(
        (changed.title.as_str(), changed.order, changed.by),
        ("Mine, reworded", 0, By::Dispatch),
        "a change Dispatch made says it was Dispatch"
    );
    assert_eq!(one(&r, "todo.edited").text, "Changed TODO-2 in app");

    let result = dispatch_tool(
        &r,
        Some(&id),
        "update_todo",
        json!({ "id": "TODO-1", "project": "", "done": true }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let first = r.app.todos.get(1).unwrap();
    assert_eq!((first.project, first.state), (None, State::Done));
    assert_eq!(
        one(&r, "todo.done").text,
        "Finished TODO-1 in No project yet"
    );
    let result = dispatch_tool(
        &r,
        Some(&id),
        "update_todo",
        json!({ "id": 1, "done": false }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(r.app.todos.get(1).unwrap().state, State::Open);
    assert_eq!(
        one(&r, "todo.reopened").text,
        "Put TODO-1 back in No project yet"
    );

    let result = dispatch_tool(&r, Some(&id), "delete_todo", json!({ "id": other })).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(answer(&result)["deleted"], other);
    assert_eq!(titles(&r), ["Fix the flaky login spec"]);
    assert_eq!(one(&r, "todo.deleted").text, "Deleted TODO-2 from app");
}

#[tokio::test]
async fn where_the_ai_works_a_change_always_waits_for_the_tap() {
    let r = rig();
    projects(&r);
    set_rules(
        &r,
        "allow",
        json!([{ "action": "add_todo", "approval": "allow" }]),
    );
    let id = dispatch_conversation(&r).await;
    let result = dispatch_tool(
        &r,
        Some(&id),
        "add_todo",
        json!({ "title": "Work for the AI", "project": SHOP }),
    )
    .await;
    waits(&result);
    assert!(titles(&r).is_empty(), "nothing is added before the tap");
    let step = last_event(&r, &id);
    assert_eq!(step["input"]["ai"], true, "{step}");
    approve(&r, &id, &step).await;
    let added = &r.app.todos.list()[0];
    assert_eq!(
        (added.title.as_str(), added.by),
        ("Work for the AI", By::Dispatch)
    );

    let app_item = mine(&r, Some(APP), "Human work");
    let result = dispatch_tool(
        &r,
        Some(&id),
        "update_todo",
        json!({ "id": app_item, "project": SHOP }),
    )
    .await;
    waits(&result);
    assert_eq!(
        r.app.todos.get(app_item).unwrap().project.as_deref(),
        Some(APP)
    );
    for (tool, args) in [
        ("update_todo", json!({ "id": added.id, "done": true })),
        ("delete_todo", json!({ "id": added.id })),
    ] {
        waits(&dispatch_tool(&r, Some(&id), tool, args).await);
    }
    assert_eq!(r.app.todos.list().len(), 2);

    set_rules(
        &r,
        "allow",
        json!([{ "action": "add_todo", "approval": "deny" }]),
    );
    let result = dispatch_tool(
        &r,
        Some(&id),
        "add_todo",
        json!({ "title": "Refused", "project": SHOP }),
    )
    .await;
    assert!(text(&result).starts_with("Refused, not run"), "{result}");
}

#[tokio::test]
async fn elsewhere_the_tools_follow_approval_and_the_rules() {
    let r = rig();
    projects(&r);
    let id = dispatch_conversation(&r).await;
    set_rules(&r, "ask", json!([]));
    waits(
        &dispatch_tool(
            &r,
            Some(&id),
            "add_todo",
            json!({ "title": "Asked", "project": APP }),
        )
        .await,
    );
    assert!(titles(&r).is_empty());

    set_rules(
        &r,
        "ask",
        json!([{ "action": "add_todo", "approval": "allow" }]),
    );
    let result = dispatch_tool(&r, Some(&id), "add_todo", json!({ "title": "Allowed" })).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(answer(&result)["item"]["project"], json!(null));
    assert_eq!(titles(&r), ["Allowed"]);
    assert_eq!(
        one(&r, "todo.added").text,
        "Added TODO-1 with no project yet"
    );

    set_rules(
        &r,
        "allow",
        json!([{ "action": "delete_todo", "approval": "deny" }]),
    );
    let result = dispatch_tool(&r, Some(&id), "delete_todo", json!({ "id": 1 })).await;
    assert!(text(&result).starts_with("Refused, not run"), "{result}");
    assert_eq!(titles(&r), ["Allowed"]);
}

#[tokio::test]
async fn a_change_that_cannot_be_made_comes_back_without_a_card() {
    let r = rig();
    projects(&r);
    let id = dispatch_conversation(&r).await;
    let item = mine(&r, Some(APP), "Mine");
    for (tool, args, says) in [
        ("add_todo", json!({ "title": "  " }), "needs a title"),
        (
            "add_todo",
            json!({ "title": "Somewhere", "project": "hp:/nowhere" }),
            "there is no project hp:/nowhere",
        ),
        ("update_todo", json!({ "id": 99 }), "TODO-99 is not there"),
        ("update_todo", json!({ "id": item }), "nothing to change"),
        (
            "update_todo",
            json!({ "id": item, "title": "Two\nlines" }),
            "A title is one line",
        ),
        (
            "delete_todo",
            json!({ "id": "TODO-42" }),
            "TODO-42 is not there",
        ),
    ] {
        let result = dispatch_tool(&r, Some(&id), tool, args).await;
        assert_eq!(result["isError"], true, "{tool}: {result}");
        assert!(text(&result).contains(says), "{tool}: {result}");
    }
    assert!(r.app.dispatch.pending(&id).is_empty());
}

#[tokio::test]
async fn outside_clients_propose_to_do_changes() {
    let r = rig();
    projects(&r);
    mcp_on(&r);
    set_rules(&r, "allow", json!([]));
    let (_, listed) = mcp(
        &r.app,
        Some("yb_secret"),
        None,
        rpc("tools/list", json!({})),
    )
    .await;
    for tool in crate::mcp_todos::TOOLS.into_iter().chain(["list_todos"]) {
        assert!(listed.to_string().contains(tool), "{tool} is not listed");
    }
    let result = tool_call(
        &r,
        "add_todo",
        json!({ "title": "From outside", "project": APP }),
    )
    .await;
    assert!(text(&result).contains("Proposals inbox"), "{result}");
    assert!(titles(&r).is_empty());

    let proposal = r.app.proposals.list()[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let c = cookie(&r.app).await;
    let (status, body) = step_post(
        &r,
        &c,
        &format!("/api/proposals/{proposal}"),
        json!({ "decision": "approve" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let added = &r.app.todos.list()[0];
    assert_eq!(
        (added.title.as_str(), added.by),
        ("From outside", By::Dispatch)
    );
}

#[tokio::test]
async fn a_runs_own_turn_cannot_change_the_list() {
    let r = rig();
    projects(&r);
    set_rules(&r, "allow", json!([]));
    let id = dispatch_conversation(&r).await;
    let cfg = r.app.config().unwrap();
    let library = r.app.pipelines.library();
    let mut def = library.copy_template("Implement my tickets", &cfg).unwrap();
    def.trigger = crate::pipeline::definition::Trigger::Manual;
    let def = library.save(def, &cfg).unwrap();
    let mut run = r
        .app
        .pipelines
        .start(
            &def.id,
            vec![crate::pipeline::record::Subject::default()],
            "you",
        )
        .unwrap()
        .remove(0);
    run.conversation = id.clone();
    r.app.pipelines.put(run);
    let item = mine(&r, Some(APP), "Mine");
    for (tool, args) in [
        ("add_todo", json!({ "title": "More work", "project": APP })),
        ("update_todo", json!({ "id": item, "done": true })),
        ("delete_todo", json!({ "id": item })),
    ] {
        let result = dispatch_tool(&r, Some(&id), tool, args).await;
        assert_eq!(result["isError"], true, "{tool}: {result}");
        assert!(text(&result).contains("the To do list"), "{tool}: {result}");
    }
    assert_eq!(titles(&r), ["Mine"]);
}

#[tokio::test]
async fn the_stop_refuses_changes_when_proposed_and_when_run() {
    let r = rig();
    projects(&r);
    mcp_on(&r);
    set_rules(&r, "allow", json!([]));
    let id = dispatch_conversation(&r).await;
    let item = mine(&r, Some(APP), "Mine");
    r.app.stop.set("", chrono::Local::now()).unwrap();
    for (tool, args) in [
        ("add_todo", json!({ "title": "More work", "project": APP })),
        ("update_todo", json!({ "id": item, "title": "Changed" })),
        ("delete_todo", json!({ "id": item })),
    ] {
        let result = dispatch_tool(&r, Some(&id), tool, args.clone()).await;
        assert_eq!(result["isError"], true, "{tool}: {result}");
        assert_eq!(text(&result), crate::stop::REFUSED, "{tool}");
        let result = tool_call(&r, tool, args.clone()).await;
        assert_eq!(text(&result), crate::stop::REFUSED, "{tool} from a client");
        let err = crate::mcp::perform(&r.app, tool, args).await.unwrap_err();
        assert_eq!(
            (err.0, err.1.as_str()),
            (StatusCode::CONFLICT, crate::stop::REFUSED),
            "{tool} approved before the stop"
        );
    }
    assert!(r.app.dispatch.pending(&id).is_empty());
    assert!(r.app.proposals.list().is_empty());
    assert_eq!(titles(&r), ["Mine"]);
}
