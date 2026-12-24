use super::*;
use crate::deploy_steps::{rules::pull_key, Key, Origin, Stated, When, Work};
use crate::journal::How;
use crate::pipeline::record::{PullRef, RunState, Subject};
use chrono::Local;

const HEAD: &str = "abc1230000000000000000000000000000000000";
const URL: &str = "https://git.example.com/team/app/-/merge_requests/7";
const ADD: &str = "/api/deploy-steps/add";
const SECRET: &str = "hunter2hunter2";

async fn get(r: &Rig, c: &str, path: &str) -> (StatusCode, Value) {
    get_json(r, path.into(), c.into()).await
}

async fn add(r: &Rig, c: &str, body: Value) -> Value {
    let (status, said) = step_post(r, c, ADD, body).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    said["list"].clone()
}

async fn refused(r: &Rig, c: &str, path: &str, body: Value) -> (StatusCode, String) {
    let (status, said) = step_post(r, c, path, body).await;
    (status, said["error"].as_str().unwrap_or_default().into())
}

fn on_session(text: &str, when: &str) -> Value {
    json!({ "machine": "hp", "name": "hp-eng-1301", "text": text, "when": when })
}

fn pull() -> Key {
    Key::Pull {
        url: pull_key(URL).unwrap(),
    }
}

fn suggest(r: &Rig, text: &str, when: When) -> String {
    let added = r.app.deploy_steps.add(
        &pull(),
        &Work::default(),
        text,
        Some(when),
        &Origin::Client,
        Local::now(),
    );
    added.unwrap().id
}

// The rig's own merge request names a project of one part, which no forge has, so it is no link
// to a pull request.
fn request() -> crate::pulls::PullView {
    crate::pulls::PullView {
        url: URL.into(),
        ..merge_request(HEAD)
    }
}

fn request_key() -> crate::pulls::Key {
    (
        "hp".to_string(),
        "/r/slots/slot2".to_string(),
        "eng-1301-inbox".to_string(),
    )
}

fn with_request(r: &Rig) {
    r.app.state.set_pulls([(request_key(), request())].into());
}

fn merged(r: &Rig) {
    r.app.deploy_steps.merged(URL, "", Local::now()).unwrap();
}

fn log_merge(r: &Rig) {
    let merged = crate::journal::pulls::merged(&request(), How::OneTap);
    r.app.journal.record(merged);
}

fn step_of<'a>(list: &'a Value, text: &str) -> &'a Value {
    let steps = list["steps"].as_array().unwrap();
    steps.iter().find(|s| s["text"] == text).unwrap()
}

fn texts(list: &Value) -> Vec<&str> {
    let steps = list["steps"].as_array().unwrap();
    steps.iter().map(|s| s["text"].as_str().unwrap()).collect()
}

fn tickets(tab: &Value) -> Vec<&str> {
    let groups = tab["tickets"].as_array().unwrap();
    groups
        .iter()
        .map(|g| g["ticket"].as_str().unwrap())
        .collect()
}

fn the_session(state: &Value) -> &Value {
    let sessions = state["sessions"].as_array().unwrap();
    sessions
        .iter()
        .find(|s| s["tmux"] == "hp-eng-1301")
        .unwrap()
}

fn with_snapshot(r: &Rig, change: impl FnOnce(&mut Snapshot)) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    change(&mut snap);
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: Local::now(),
    });
}

fn ends(r: &Rig) {
    r.app.state.set_pulls(Default::default());
    with_snapshot(r, |snap| {
        snap.sessions
            .retain(|s| s.tmux.as_deref() != Some("hp-eng-1301"))
    });
}

fn card_state(list: &Value) -> String {
    let steps = list["steps"].as_array().unwrap();
    let mut ids: Vec<&str> = steps.iter().map(|s| s["id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    let day = crate::now::day_of(Local::now());
    format!("{day}:{}", ids.join(","))
}

fn shown_on(listed: &Value, field: &str) -> Vec<Value> {
    let cards = listed[field].as_array().unwrap();
    let deploy = cards.iter().filter(|c| c["kind"] == "deploy");
    deploy.cloned().collect()
}

#[tokio::test]
async fn an_add_by_ticket_joins_the_list_its_work_already_has() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let list = add(&r, &c, on_session("run rake orders:backfill", "after")).await;
    ends(&r);
    let joined = add(
        &r,
        &c,
        json!({ "ticket": "eng-1301", "text": "turn on bulk_export" }),
    )
    .await;
    assert_eq!(joined["id"], list["id"]);
    assert_eq!(
        texts(&joined),
        ["run rake orders:backfill", "turn on bulk_export"]
    );

    merged(&r);
    let due = r.app.deploy_steps.due();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].steps.len(), 2);
}

#[tokio::test]
async fn the_tab_lists_what_waits_by_ticket_and_keeps_what_is_done() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let ticket = add(
        &r,
        &c,
        json!({ "ticket": "abc-9", "text": "turn on bulk_export" }),
    )
    .await;
    assert_eq!(ticket["key"], json!({ "kind": "ticket", "id": "ABC-9" }));
    assert_eq!(ticket["work"]["ticket"], "ABC-9");
    assert_eq!(
        (&ticket["stage"], &ticket["stage_label"]),
        (&json!("working"), &json!("working"))
    );
    let list = add(
        &r,
        &c,
        on_session("add FOO_API_KEY to production", "before"),
    )
    .await;
    assert_eq!(list["key"], json!({ "kind": "pull", "url": pull_key(URL) }));
    assert_eq!(list["stage_label"], "waiting for the merge");
    let (status, _) = get(&r, "", "/api/deploy-steps").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "behind the login");
    let (status, tab) = get(&r, &c, "/api/deploy-steps").await;
    assert_eq!(status, StatusCode::OK, "{tab}");
    let mut named = tickets(&tab);
    named.sort_unstable();
    assert_eq!(named, ["ABC-9", "ENG-1301"]);
    assert_eq!(tab["done"], json!([]));
    assert_eq!(tab["trouble"], Value::Null);

    merged(&r);
    super::activity::one(&r, "deploy_steps.due");
    let (_, tab) = get(&r, &c, "/api/deploy-steps").await;
    assert_eq!(tickets(&tab), ["ENG-1301", "ABC-9"], "due first");
    let due = &tab["tickets"][0]["lists"][0];
    assert_eq!(
        (&due["stage"], &due["stage_label"]),
        (&json!("due"), &json!("due"))
    );
    assert_eq!(
        (&due["open"], &due["before"], &due["all"]),
        (&json!(1), &json!(1), &json!(1))
    );

    let id = step_of(&list, "add FOO_API_KEY to production")["id"].clone();
    let (status, ticked) = step_post(
        &r,
        &c,
        "/api/deploy-steps/tick",
        json!({ "id": id, "done": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ticked}");
    assert_eq!(ticked["list"]["done"], 1);
    let (_, tab) = get(&r, &c, "/api/deploy-steps").await;
    assert_eq!(tickets(&tab), ["ABC-9"]);
    assert_eq!(tab["done"][0]["id"], list["id"]);
    assert_eq!(
        (&tab["done"][0]["done"], &tab["done"][0]["all"]),
        (&json!(1), &json!(1))
    );
    let (status, one) = get(
        &r,
        &c,
        &format!("/api/deploy-steps/{}", list["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{one}");
    assert_eq!(one["steps"][0]["status"], "done");
}

#[tokio::test]
async fn keep_drop_undo_and_untick_each_say_so() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let id = suggest(&r, "turn on bulk_export", When::After);
    let act = |path: &'static str, body: Value| {
        let (r, c) = (&r, &c);
        async move {
            let (status, said) = step_post(r, c, path, body).await;
            assert_eq!(status, StatusCode::OK, "{path}: {said}");
            said["list"]["steps"][0]["status"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let cases = [
        (
            "/api/deploy-steps/keep",
            json!({ "id": id }),
            "open",
            "deploy_step.kept",
        ),
        (
            "/api/deploy-steps/drop",
            json!({ "id": id }),
            "dropped",
            "deploy_step.dropped",
        ),
        (
            "/api/deploy-steps/undo",
            json!({ "id": id }),
            "open",
            "deploy_step.undone",
        ),
        (
            "/api/deploy-steps/tick",
            json!({ "id": id, "done": true }),
            "done",
            "deploy_step.ticked",
        ),
        (
            "/api/deploy-steps/tick",
            json!({ "id": id, "done": false }),
            "open",
            "deploy_step.unticked",
        ),
    ];
    for (path, body, status, what) in cases {
        assert_eq!(act(path, body).await, status, "{path}");
        let line = super::activity::one(&r, what);
        assert_eq!(line.outside, "turn on bulk_export");
    }

    act("/api/deploy-steps/drop", json!({ "id": id })).await;
    let ticked = json!({ "id": id, "done": true });
    let (status, error) = refused(&r, &c, "/api/deploy-steps/tick", ticked).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error,
        "This deploy step was dropped. Bring it back before you tick it."
    );
    let gone = json!({ "id": "zzzz9999" });
    let (status, error) = refused(&r, &c, "/api/deploy-steps/keep", gone).await;
    assert_eq!(
        (status, error.as_str()),
        (
            StatusCode::NOT_FOUND,
            "This deploy step is not there any more"
        )
    );
}

#[tokio::test]
async fn now_shows_a_due_list_only_to_an_app_that_knows_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let list = add(
        &r,
        &c,
        on_session("add FOO_API_KEY to production", "before"),
    )
    .await;
    merged(&r);

    let (status, plain) = get(&r, &c, "/api/now").await;
    assert_eq!(status, StatusCode::OK, "{plain}");
    assert!(shown_on(&plain, "cards").is_empty(), "{plain}");
    assert!(shown_on(&plain, "hidden").is_empty(), "{plain}");
    assert_eq!(plain["deploy_steps"], json!({}));
    let (_, state) = get(&r, &c, "/state").await;
    assert_eq!(state["now"], 0);

    let id = format!("deploy:{}", list["id"].as_str().unwrap());
    let state = card_state(&list);
    let not_now = json!({ "id": id, "state": state });
    let (status, said) = step_post(&r, &c, "/api/now/hide", not_now).await;
    assert_eq!(status, StatusCode::OK, "{said}");

    let (_, knows) = get(&r, &c, "/api/now?knows=deploy").await;
    assert!(shown_on(&knows, "cards").is_empty(), "{knows}");
    let hidden = shown_on(&knows, "hidden");
    assert_eq!(hidden.len(), 1, "{knows}");
    let card = &hidden[0];
    assert_eq!((&card["id"], &card["state"]), (&json!(id), &json!(state)));
    assert_eq!(card["title"], "ENG-1301 Inbox");
    assert_eq!(
        card["text"],
        "Before the deploy: add FOO_API_KEY to production"
    );
    assert_eq!(
        texts(&knows["deploy_steps"][&id]),
        ["add FOO_API_KEY to production"]
    );
    let (_, state) = get(&r, &c, "/state?knows=deploy").await;
    assert_eq!(state["now"], 0);

    let (status, said) = step_post(&r, &c, "/api/now/show", json!({ "id": id })).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    let (_, knows) = get(&r, &c, "/api/now?knows=deploy").await;
    let cards = shown_on(&knows, "cards");
    assert_eq!(cards.len(), 1, "{knows}");
    assert_eq!(cards[0]["id"], json!(id));
    let (_, state) = get(&r, &c, "/state?knows=deploy").await;
    assert_eq!(state["now"], 1);
    let (_, state) = get(&r, &c, "/state").await;
    assert_eq!(state["now"], 0);
}

#[tokio::test]
async fn an_add_by_list_joins_a_due_list_whose_session_ended() {
    let r = rig();
    let c = cookie(&r.app).await;
    let key = Key::Session {
        machine: "m1".into(),
        path: "/r/app".into(),
        branch: "main".into(),
    };
    let work = Work {
        repo: "app".into(),
        branch: "main".into(),
        on_default: true,
        ..Work::default()
    };
    let store = &r.app.deploy_steps;
    let first = "add FOO_API_KEY to production";
    let now = Local::now();
    store
        .add(&key, &work, first, Some(When::Before), &Origin::You, now)
        .unwrap();
    store.session_ended(&key, now).unwrap();
    let due = store.lists().remove(0);
    assert!(due.is_due(), "{due:?}");

    let backfill = "run `rake accounts:backfill` once";
    let body = json!({ "list": due.id, "text": backfill, "when": "after" });
    let list = add(&r, &c, body).await;
    assert_eq!(list["id"], json!(due.id));
    assert_eq!(list["stage"], "due");
    assert_eq!(texts(&list), [first, backfill]);
    let lists = store.lists();
    assert_eq!(lists.len(), 1, "no second list: {lists:?}");
    assert_eq!(lists[0].session_ended, due.session_ended);
    let added = super::activity::logged(&r);
    let added: Vec<&str> = added
        .iter()
        .filter(|e| e.what == "deploy_step.added")
        .map(|e| e.outside.as_str())
        .collect();
    assert_eq!(added, [first, backfill]);
    super::activity::one(&r, "deploy_steps.due");

    let (_, now) = get(&r, &c, "/api/now?knows=deploy").await;
    let cards = shown_on(&now, "cards");
    assert_eq!(cards.len(), 1, "{now}");
    let id = format!("deploy:{}", due.id);
    assert_eq!(cards[0]["id"], json!(id));
    assert_eq!(cards[0]["state"], json!(card_state(&list)));
    assert_eq!(texts(&now["deploy_steps"][&id]), [first, backfill]);
}

#[tokio::test]
async fn the_merge_question_and_the_session_hear_of_the_steps() {
    let r = rig();
    let c = cookie(&r.app).await;
    r.fake.stub("tmux new", Output::ok_with("hp-eng-1301\n"));
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    set_rules(&r, "allow", json!([]));
    let chat = dispatch_conversation(&r).await;
    let start = json!({ "machine": "hp", "folder": "slot2", "prompt": "fix the inbox" });
    let started = dispatch_tool(&r, Some(&chat), "start_session", start).await;
    assert_eq!(started["isError"], false, "{started}");

    let approved = crate::pulls::PullView {
        review: "approved".into(),
        ..request()
    };
    r.app.state.set_pulls([(request_key(), approved)].into());
    let list = add(
        &r,
        &c,
        on_session("add FOO_API_KEY to production", "before"),
    )
    .await;
    add(
        &r,
        &c,
        on_session("run `rake accounts:backfill` once", "after"),
    )
    .await;
    suggest(&r, "turn on bulk_export", When::After);
    let counts = json!({
        "list": list["id"], "open": 2, "before": 1, "suggested": 1, "done": 0,
    });

    let (_, state) = get(&r, &c, "/state").await;
    let session = the_session(&state);
    assert_eq!(
        session["pull"]["deploy_before"],
        json!(["add FOO_API_KEY to production"])
    );
    assert_eq!(session["pull"]["deploy_after"], 2);
    assert_eq!(session["deploy_steps"], counts);
    let sessions = state["sessions"].as_array().unwrap();
    let other = sessions.iter().find(|s| s["tmux"].is_null()).unwrap();
    assert_eq!(other["deploy_steps"], Value::Null);

    let (_, knows) = get(&r, &c, "/api/now?knows=deploy").await;
    let cards = knows["cards"].as_array().unwrap();
    let ready = cards
        .iter()
        .find(|c| c["id"] == format!("ready:{URL}"))
        .unwrap_or_else(|| panic!("{knows}"));
    assert_eq!(
        ready["pull"]["deploy_before"],
        json!(["add FOO_API_KEY to production"])
    );
    assert_eq!(ready["pull"]["deploy_after"], 2);

    let (_, conversation) = get(&r, &c, &format!("/dispatch/conversations/{chat}")).await;
    let mut said = counts.clone();
    said["machine"] = json!("hp");
    said["name"] = json!("hp-eng-1301");
    assert_eq!(conversation["deploy_steps"], json!([said]));

    with_snapshot(&r, |snap| {
        snap.merge_asked.insert(
            "hp:hp-eng-1301".into(),
            crate::fence::MergeAsked {
                at: 1_700_000_000,
                what: "eng-1301-inbox".into(),
                repo: String::new(),
                folder: "/r/slots/slot2".into(),
            },
        );
    });
    r.app
        .state
        .set_asked([("hp:hp-eng-1301".to_string(), Ok(request_key()))].into());
    let (_, state) = get(&r, &c, "/state").await;
    let asked = &the_session(&state)["merge_asked"]["pull"];
    assert_eq!(
        asked["deploy_before"],
        json!(["add FOO_API_KEY to production"]),
        "{state}"
    );

    let from = Origin::Session {
        machine: "hp".into(),
        name: "hp-eng-1301".into(),
    };
    let reindex = Stated {
        text: "run `rake search:reindex` once".into(),
        when: Some(When::After),
    };
    let store = &r.app.deploy_steps;
    store
        .stated(&pull(), &Work::default(), &[reindex], &from, Local::now())
        .unwrap();
    ends(&r);
    let (_, conversation) = get(&r, &c, &format!("/dispatch/conversations/{chat}")).await;
    assert_eq!(conversation["deploy_steps"][0]["open"], 3, "{conversation}");
    assert_eq!(conversation["deploy_steps"][0]["list"], list["id"]);
}

#[tokio::test]
async fn shipped_and_the_cards_count_the_steps() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let list = add(
        &r,
        &c,
        on_session("add FOO_API_KEY to production", "before"),
    )
    .await;
    add(
        &r,
        &c,
        on_session("run `rake accounts:backfill` once", "after"),
    )
    .await;
    let flag = add(&r, &c, on_session("turn on bulk_export", "after")).await;
    let id = step_of(&flag, "turn on bulk_export")["id"].clone();
    let (status, _) = step_post(
        &r,
        &c,
        "/api/deploy-steps/tick",
        json!({ "id": id, "done": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    suggest(&r, "remove the old_reports table", When::After);
    log_merge(&r);

    let (status, shipped) = get(&r, &c, "/api/activity/shipped").await;
    assert_eq!(status, StatusCode::OK, "{shipped}");
    assert_eq!(
        shipped["pulls"][0]["deploy_steps"],
        json!({
            "list": list["id"], "done": 1, "all": 3, "suggested": 1,
            "open": [
                { "text": "add FOO_API_KEY to production", "when": "before" },
                { "text": "run `rake accounts:backfill` once", "when": "after" },
            ],
        })
    );

    let cfg = r.app.config().unwrap();
    let library = r.app.pipelines.library();
    let def = library.copy_template("Implement my tickets", &cfg).unwrap();
    let mut run = r
        .app
        .pipelines
        .start(&def.id, vec![Subject::default()], "you")
        .unwrap()
        .remove(0);
    run.pending = None;
    run.state = RunState::Done;
    run.ended = Local::now().to_rfc3339();
    run.pull = Some(PullRef {
        url: URL.into(),
        number: 7,
    });
    r.app.pipelines.put(run.clone());
    let (status, shown) = get(&r, &c, &format!("/api/runs/{}", run.id)).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(
        shown["card"]["deploy_steps"],
        json!({ "list": list["id"], "open": 2, "before": 1, "suggested": 1, "done": 1 })
    );
}

#[tokio::test]
async fn a_secret_saved_after_the_step_never_leaves() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let text = format!("door code {SECRET}");
    let list = add(&r, &c, on_session(&text, "before")).await;
    assert_eq!(texts(&list), [text.as_str()], "nothing to hide yet");
    let mut secrets = r.app.secrets().unwrap();
    secrets.set("door", SECRET, chrono::Utc::now()).unwrap();
    secrets.save().unwrap();
    merged(&r);
    log_merge(&r);
    let hidden = "door code (hidden)";

    let (_, tab) = get(&r, &c, "/api/deploy-steps").await;
    assert_eq!(texts(&tab["tickets"][0]["lists"][0]), [hidden]);
    let (_, state) = get(&r, &c, "/state").await;
    assert_eq!(
        the_session(&state)["pull"]["deploy_before"],
        json!([hidden])
    );
    let (_, now) = get(&r, &c, "/api/now?knows=deploy").await;
    let card = &shown_on(&now, "cards")[0];
    assert_eq!(card["text"], format!("Before the deploy: {hidden}"));
    let (_, shipped) = get(&r, &c, "/api/activity/shipped").await;
    assert_eq!(
        shipped["pulls"][0]["deploy_steps"]["open"][0]["text"],
        hidden
    );
    let (_, log) = get(&r, &c, "/api/activity").await;
    let (_, by_ticket) = get(&r, &c, "/api/activity/tickets?days=7").await;
    for answer in [&tab, &state, &now, &shipped, &log, &by_ticket] {
        let text = answer.to_string();
        assert!(!text.contains(SECRET), "{text}");
    }
    for answer in [&log, &by_ticket] {
        assert!(answer.to_string().contains(hidden), "{answer}");
    }
}

#[tokio::test]
async fn a_step_needs_a_place_and_words() {
    let r = rig();
    let c = cookie(&r.app).await;
    let cases = [
        (
            json!({ "text": "turn on bulk_export" }),
            StatusCode::BAD_REQUEST,
            "Say where the step goes: a list, a session, a pull request or a ticket",
        ),
        (
            json!({ "machine": "hp", "name": "hp-gone", "text": "turn on bulk_export" }),
            StatusCode::NOT_FOUND,
            "hp-gone does not run on hp any more",
        ),
        (
            json!({ "ticket": "the login", "text": "turn on bulk_export" }),
            StatusCode::BAD_REQUEST,
            "Name the ticket, such as ABC-123",
        ),
        (
            json!({ "pull": "https://example.com/acme", "text": "turn on bulk_export" }),
            StatusCode::BAD_REQUEST,
            "That is not a link to a pull request or a merge request",
        ),
        (
            json!({ "pull": URL, "text": "turn on bulk_export" }),
            StatusCode::NOT_FOUND,
            "Yardbell has not seen that pull request. Add the step to its session or its ticket.",
        ),
        (
            json!({ "list": "zzzz9999", "text": "turn on bulk_export" }),
            StatusCode::NOT_FOUND,
            "This list of deploy steps is not there any more",
        ),
        (
            json!({ "ticket": "ABC-9", "text": "  " }),
            StatusCode::BAD_REQUEST,
            "Write the step first",
        ),
    ];
    for (body, status, error) in cases {
        let said = refused(&r, &c, ADD, body.clone()).await;
        assert_eq!(said, (status, error.to_string()), "{body}");
    }
    let (status, gone) = get(&r, &c, "/api/deploy-steps/zzzz9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        gone["error"],
        "This list of deploy steps is not there any more"
    );
    assert!(r.app.deploy_steps.lists().is_empty());

    with_request(&r);
    log_merge(&r);
    ends(&r);
    let list = add(
        &r,
        &c,
        json!({ "pull": URL, "text": "turn on bulk_export" }),
    )
    .await;
    assert_eq!(list["key"], json!({ "kind": "pull", "url": pull_key(URL) }));
    assert_eq!(texts(&list), ["turn on bulk_export"]);
}

#[tokio::test]
async fn a_merge_deleted_from_the_log_still_places_its_pull_request() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    log_merge(&r);
    ends(&r);
    r.app.journal.flush();
    let delete = crate::journal::Delete::whole(crate::journal::Who::You);
    r.app.journal.delete(delete).unwrap();
    let merges = super::activity::logged(&r);
    assert!(merges.iter().all(|e| e.what != "pull.merged"), "{merges:?}");

    let list = add(
        &r,
        &c,
        json!({ "pull": URL, "text": "turn on bulk_export" }),
    )
    .await;
    assert_eq!(list["key"], json!({ "kind": "pull", "url": pull_key(URL) }));
    assert_eq!(list["work"]["repo"], "team/app");
    assert_eq!(texts(&list), ["turn on bulk_export"]);
}

#[tokio::test]
async fn a_tap_merge_makes_its_deploy_steps_due() {
    let r = rig();
    let c = cookie(&r.app).await;
    r.fake.stub(
        "gh pr view 'eng-1301-inbox'",
        Output::ok_with(&ready_pull_json("abc")),
    );
    r.fake.stub("gh pr merge", Output::ok_with(""));
    let key = Key::Pull {
        url: pull_key("https://github.com/acme/app/pull/12").unwrap(),
    };
    let added = r.app.deploy_steps.add(
        &key,
        &Work::default(),
        "run `bin/rails orders:backfill` once",
        Some(When::After),
        &Origin::You,
        Local::now(),
    );
    added.unwrap();
    assert!(!r.app.deploy_steps.list_of(&key).unwrap().is_due());
    let url = "/sessions/hp/hp-eng-1301/merge";
    let (status, body) = step_post(&r, &c, url, json!({ "head": "abc" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(r.app.deploy_steps.list_of(&key).unwrap().is_due());
}

#[tokio::test]
async fn edit_delete_and_restore_each_say_so() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    add(
        &r,
        &c,
        on_session("add FOO_API_KEY to production", "before"),
    )
    .await;
    let list = add(&r, &c, on_session("turn on bulk_export", "after")).await;
    let id = step_of(&list, "turn on bulk_export")["id"].clone();
    let post = |path: &'static str, body: Value| {
        let (r, c) = (&r, &c);
        async move {
            let (status, said) = step_post(r, c, path, body).await;
            assert_eq!(status, StatusCode::OK, "{path}: {said}");
            said["list"].clone()
        }
    };

    let edit = json!({ "id": id, "text": "turn on bulk_export for everyone", "when": "before" });
    let edited = post("/api/deploy-steps/edit", edit).await;
    let step = step_of(&edited, "turn on bulk_export for everyone");
    assert_eq!((&step["id"], &step["when"]), (&id, &json!("before")));
    assert_eq!(step["status"], "open");
    let line = super::activity::one(&r, "deploy_step.edited");
    assert_eq!(
        line.outside,
        "turn on bulk_export for everyone (was: turn on bulk_export)"
    );
    let picks = json!({ "id": id, "text": "turn on bulk_export for everyone" });
    let picked = post("/api/deploy-steps/edit", picks).await;
    assert_eq!(
        step_of(&picked, "turn on bulk_export for everyone")["when"],
        "after",
        "without a when Yardbell picks it from the words"
    );

    let deleted = post("/api/deploy-steps/delete", json!({ "id": id })).await;
    assert_eq!(texts(&deleted), ["add FOO_API_KEY to production"]);
    assert_eq!(deleted["all"], 1);
    assert!(deleted.get("deleted").is_none(), "{deleted}");
    let line = super::activity::one(&r, "deploy_step.deleted");
    assert_eq!(line.outside, "turn on bulk_export for everyone");

    let back = post("/api/deploy-steps/restore", json!({ "id": id })).await;
    assert_eq!(
        texts(&back),
        [
            "add FOO_API_KEY to production",
            "turn on bulk_export for everyone"
        ]
    );
    super::activity::one(&r, "deploy_step.restored");

    let only = step_of(&back, "add FOO_API_KEY to production")["id"].clone();
    post("/api/deploy-steps/delete", json!({ "id": id })).await;
    let empty = post("/api/deploy-steps/delete", json!({ "id": only })).await;
    assert_eq!((&empty["steps"], &empty["all"]), (&json!([]), &json!(0)));
    let (_, tab) = get(&r, &c, "/api/deploy-steps").await;
    assert_eq!(tab["tickets"], json!([]), "{tab}");
    post("/api/deploy-steps/restore", json!({ "id": only })).await;

    let cases = [
        (
            "/api/deploy-steps/edit",
            json!({ "id": only, "text": "  " }),
            StatusCode::BAD_REQUEST,
            "Write the step first",
        ),
        (
            "/api/deploy-steps/edit",
            json!({ "id": "zzzz9999", "text": "tell support" }),
            StatusCode::NOT_FOUND,
            "This deploy step is not there any more",
        ),
        (
            "/api/deploy-steps/delete",
            json!({ "id": "zzzz9999" }),
            StatusCode::NOT_FOUND,
            "This deploy step is not there any more",
        ),
        (
            "/api/deploy-steps/restore",
            json!({ "id": "zzzz9999" }),
            StatusCode::NOT_FOUND,
            "This deploy step is not there any more",
        ),
    ];
    for (path, body, status, error) in cases {
        let said = refused(&r, &c, path, body.clone()).await;
        assert_eq!(said, (status, error.to_string()), "{path} {body}");
    }
}

#[tokio::test]
async fn an_edit_of_the_shown_words_keeps_a_saved_secret() {
    let r = rig();
    let c = cookie(&r.app).await;
    with_request(&r);
    let text = format!("door code {SECRET}");
    let list = add(&r, &c, on_session(&text, "before")).await;
    let id = step_of(&list, &text)["id"].clone();
    let mut secrets = r.app.secrets().unwrap();
    secrets.set("door", SECRET, chrono::Utc::now()).unwrap();
    secrets.save().unwrap();

    let edit = json!({ "id": id, "text": "door code (hidden)", "when": "after" });
    let (status, said) = step_post(&r, &c, "/api/deploy-steps/edit", edit).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said["list"]["steps"][0]["text"], "door code (hidden)");
    assert_eq!(said["list"]["steps"][0]["when"], "after");
    let (_, step) = r.app.deploy_steps.find(id.as_str().unwrap()).unwrap();
    assert_eq!(
        (step.text.as_str(), step.when),
        (text.as_str(), When::After)
    );
    assert!(!said.to_string().contains(SECRET), "{said}");
}
