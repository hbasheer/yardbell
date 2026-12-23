use super::followups::run_lists;
use super::repairs::{starts, LOOK};
use super::*;
use crate::dispatch::By;
use crate::moment::tests::Printed;
use crate::pipeline::record::{RunState, Subject};
use crate::snapshot::{still, Activity, Seen};
use crate::web::now_api::round;
use chrono::Local;

const ASKS: &str = " Do you want to proceed?\n ❯ 1. Yes\n   2. No\n\n Esc to cancel · Tab to amend";
const SESSION: &str = "hp:hp-eng-1301";
const TYPE: &str = "send-keys";

fn session(r: &Rig, change: impl FnOnce(&mut Snapshot)) {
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

// Both the regular check and a look at the session find this screen.
fn asks(r: &Rig, screen: &str) {
    session(r, |snap| {
        let seen = Seen {
            still: still(screen),
            screen: screen.into(),
            ..Seen::default()
        };
        snap.sessions[0].activity = Activity::Blocked;
        snap.seen.insert(SESSION.into(), seen);
    });
    looks(r, screen);
}

fn looks(r: &Rig, screen: &str) {
    let look = Printed {
        turn: String::new(),
        screen: screen.into(),
        ..Printed::default()
    };
    r.fake.restub(LOOK, Output::ok_with(&look.out()));
}

async fn now(r: &Rig, c: &str) -> Value {
    read_now(r, c, "/api/now?asks=true").await
}

async fn read_now(r: &Rig, c: &str, path: &str) -> Value {
    let (status, listed) = get_json(r, path.into(), c.into()).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    listed
}

async fn count(r: &Rig, c: &str) -> Value {
    get_json(r, "/state".into(), c.into()).await.1["now"].clone()
}

fn kinds(listed: &Value) -> Vec<&str> {
    let cards = listed["cards"].as_array().unwrap();
    cards.iter().map(|c| c["kind"].as_str().unwrap()).collect()
}

async fn answer(r: &Rig, c: &str, state: &Value, key: &str) -> (StatusCode, String) {
    let body = json!({ "machine": "hp", "name": "hp-eng-1301", "state": state, "key": key });
    let (status, said) = step_post(r, c, "/api/now/answer", body).await;
    (status, said["error"].as_str().unwrap_or_default().into())
}

fn keys(r: &Rig) -> Vec<String> {
    let calls = r.fake.calls().into_iter().map(|call| call.join(" "));
    calls.filter(|call| call.contains(TYPE)).collect()
}

fn propose(r: &Rig) -> String {
    let input = json!({ "area": "phone", "value": { "wait_minutes": 7 } });
    let proposals = &r.app.proposals;
    let added = proposals.add("change_settings", input, "claude-code", Local::now());
    added["id"].as_str().unwrap().into()
}

#[tokio::test]
async fn now_lists_what_waits_and_state_counts_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    assert_eq!(
        (now(&r, &c).await["cards"].clone(), count(&r, &c).await),
        (json!([]), json!(0))
    );

    let proposal = propose(&r);
    let chat = dispatch_conversation(&r).await;
    let input = json!({ "machine": "hp", "folder": "slot2", "prompt": "Fix it" });
    let propose = r
        .app
        .dispatch
        .propose(&chat, "start_session", input, By::Dispatch, None, None);
    let step = propose.unwrap()["id"].as_str().unwrap().to_string();
    asks(&r, ASKS);

    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["question", "step", "proposal"]);
    assert_eq!(count(&r, &c).await, 3);
    let at = |i: usize, key: &str| listed["cards"][i][key].clone();
    assert_eq!(at(0, "id"), "question:hp:hp-eng-1301");
    assert_eq!(
        at(0, "choices"),
        json!([{ "key": "1", "label": "Yes" }, { "key": "2", "label": "No" }])
    );
    assert_eq!(
        listed["steps"][format!("{chat}:{step}")]["input"]["prompt"],
        "Fix it"
    );
    assert_eq!(
        (at(1, "conversation"), at(1, "about")),
        (json!(chat), json!(step))
    );
    assert_eq!(listed["proposals"][&proposal]["tool"], "change_settings");
    assert_eq!(at(2, "about"), json!(proposal));
}

#[tokio::test]
async fn now_carries_the_run_and_its_urgent_follow_ups() {
    let r = rig();
    let c = cookie(&r.app).await;
    let mut secrets = r.app.secrets().unwrap();
    secrets
        .set("linear", "lin_api_test_key", chrono::Utc::now())
        .unwrap();
    secrets.save().unwrap();
    let run = run_lists(
        &r,
        &[
            "The login page has no rate limit",
            "Urgent: lin_api_test_key is in the log",
        ],
    );
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["approval", "followup"]);
    assert_eq!(listed["cards"][0]["text"], "Look before pushing");
    assert!(
        listed["runs"][&run]["terminals"].is_array(),
        "as the Pipelines page gets it"
    );

    let card = &listed["cards"][1];
    let group = &listed["followups"][card["id"].as_str().unwrap()];
    let items = group["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "the other one is not urgent: {group}");
    for text in [&items[0]["text"], &card["text"]] {
        let text = text.as_str().unwrap();
        assert!(
            text.contains("is in the log") && !text.contains("lin_api"),
            "{text}"
        );
    }
}

#[tokio::test]
async fn an_answer_types_the_choice() {
    let r = rig();
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    r.fake.stub(TYPE, Output::ok_with(""));
    let state = now(&r, &c).await["cards"][0]["state"].clone();
    assert_eq!(answer(&r, &c, &state, "1").await.0, StatusCode::OK);
    let typed = keys(&r);
    assert_eq!(typed.len(), 1);
    assert!(
        typed[0].contains("send-keys -t '=hp-eng-1301:' -l '1'"),
        "{typed:?}"
    );
    assert_eq!(r.rechecked().await, vec![Some("hp".to_string())]);
}

#[tokio::test]
async fn an_answer_shows_on_the_card_in_dispatch_too() {
    let r = rig();
    let c = cookie(&r.app).await;
    let chat = dispatch_conversation(&r).await;
    let asked = |screen: &str| {
        let change = crate::dispatch::Change {
            conversation: chat.clone(),
            machine: "hp".into(),
            name: "hp-eng-1301".into(),
            path: "/r/slots/slot2".into(),
            state: "blocked",
            review: None,
            look: false,
        };
        r.app.dispatch.report(&change, screen);
    };
    r.fake.stub(TYPE, Output::ok_with(""));
    asked(&ASKS.replace("proceed", "push"));
    asks(&r, ASKS);
    let state = now(&r, &c).await["cards"][0]["state"].clone();
    assert_eq!(answer(&r, &c, &state, "2").await.0, StatusCode::OK);
    assert!(
        last_event(&r, &chat)["answer"].is_null(),
        "that one asked something else"
    );

    asked(ASKS);
    assert_eq!(answer(&r, &c, &state, "2").await.0, StatusCode::OK);
    assert_eq!(last_event(&r, &chat)["answer"]["label"], "No");
}

#[tokio::test]
async fn an_answer_to_another_question_types_nothing() {
    let r = rig();
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    let state = now(&r, &c).await["cards"][0]["state"].clone();
    looks(&r, &ASKS.replace("proceed", "delete the database"));
    let (status, said) = answer(&r, &c, &state, "1").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(said, "The question changed. Nothing was typed.");
    assert_eq!(keys(&r), Vec::<String>::new());
}

#[tokio::test]
async fn an_answer_to_a_session_that_asks_nothing_types_nothing() {
    let r = rig();
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    let state = now(&r, &c).await["cards"][0]["state"].clone();
    let elsewhere = Printed {
        stat: "Tl",
        turn: String::new(),
        screen: ASKS.into(),
        ..Printed::default()
    };
    for look in [Printed::default(), elsewhere] {
        r.fake.restub(LOOK, Output::ok_with(&look.out()));
        let (status, said) = answer(&r, &c, &state, "1").await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            said,
            "It does not ask anything any more. Nothing was typed."
        );
    }
    r.fake
        .restub(LOOK, Output::failed(255, "Connection timed out"));
    let (status, said) = answer(&r, &c, &state, "1").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(said, "Could not read hp-eng-1301 on hp. Nothing was typed.");
    assert_eq!(keys(&r), Vec::<String>::new());
}

#[tokio::test]
async fn a_screen_that_moves_under_the_answer_is_read_again() {
    let r = rig();
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    r.fake.stub(TYPE, Output::ok_with("moved\n"));
    let state = now(&r, &c).await["cards"][0]["state"].clone();
    let (status, said) = answer(&r, &c, &state, "1").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(said, "The question changed. Nothing was typed.");
    assert_eq!(keys(&r).len(), 3);
}

#[tokio::test]
async fn a_key_that_is_not_a_choice_is_refused() {
    let r = rig();
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    let state = now(&r, &c).await["cards"][0]["state"].clone();
    for key in ["3", "", "1; rm -rf /"] {
        let (status, said) = answer(&r, &c, &state, key).await;
        assert_eq!(
            (status, said.as_str()),
            (StatusCode::BAD_REQUEST, "not one of its choices")
        );
    }
    assert_eq!(keys(&r), Vec::<String>::new());

    let body = json!({ "machine": "hp", "name": "hp-gone", "state": state, "key": "1" });
    let (status, _) = step_post(&r, &c, "/api/now/answer", body).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_session_the_ai_asks_about_shows_only_the_ask_until_it_is_answered() {
    let r = rig();
    super::ai::ai_everywhere(&r);
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    assert_eq!(kinds(&now(&r, &c).await), ["question"]);
    let id = super::ai::ai_conversation_for(&r, "session:hp:hp-eng-1301");
    let ask = json!({ "about": "the base", "question": "Rebase on main first?", "advice": "Yes",
                      "choices": [{ "key": "yes", "label": "Yes" }, { "key": "no", "label": "No" }] });
    let asked = |r: &Rig| {
        let open = r.app.dispatch.open_asks();
        format!("/api/ai/asks/{id}/{}", open[0].1["id"].as_str().unwrap())
    };

    let result = dispatch_tool(&r, Some(&id), "ask_person", ask.clone()).await;
    assert_eq!(result["isError"], false, "{result}");
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), Vec::<&str>::new(), "{listed}");
    assert_eq!(listed["asks"].as_array().unwrap().len(), 1, "{listed}");
    assert!(listed["hidden"].as_array().unwrap().is_empty(), "{listed}");
    assert_eq!(count(&r, &c).await, 1);
    assert_eq!(
        kinds(&read_now(&r, &c, "/api/now").await),
        ["question"],
        "a phone app from before the AI's questions still shows the session's own"
    );
    let (status, body) = step_post(&r, &c, &asked(&r), json!({ "key": "yes" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(kinds(&now(&r, &c).await), ["question"]);
    assert_eq!(count(&r, &c).await, 1);

    let mut other = ask;
    other["about"] = json!("the merge order");
    dispatch_tool(&r, Some(&id), "ask_person", other).await;
    assert_eq!(kinds(&now(&r, &c).await), Vec::<&str>::new());
    let (status, _) = step_post(&r, &c, "/sessions/hp/hp-eng-1301/take-over", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let listed = now(&r, &c).await;
    assert!(listed["asks"].as_array().unwrap().is_empty(), "{listed}");
    assert_eq!(
        kinds(&listed),
        ["question"],
        "a closed ask gives the card back"
    );
    assert_eq!(count(&r, &c).await, 1);
}

#[tokio::test]
async fn an_ask_hides_nothing_of_work_that_is_no_longer_the_ais() {
    let r = rig();
    super::ai::ai_everywhere(&r);
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    let key = "session:hp:hp-eng-1301";
    let id = super::ai::ai_conversation_for(&r, key);
    let ask = json!({ "about": "the base", "question": "Rebase on main first?", "advice": "Yes",
                      "choices": [{ "key": "yes", "label": "Yes" }, { "key": "no", "label": "No" }] });
    let result = dispatch_tool(&r, Some(&id), "ask_person", ask).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(kinds(&now(&r, &c).await), Vec::<&str>::new());

    r.app.hands.mine(key, Local::now()).unwrap();
    assert_eq!(
        kinds(&now(&r, &c).await),
        ["question"],
        "a session that is yours shows its own question"
    );
    r.app.hands.hand_to_ai(key, "", Local::now()).unwrap();
    assert_eq!(kinds(&now(&r, &c).await), Vec::<&str>::new());

    super::agent_mode::with_levels(&r, |am| am.everywhere = crate::agent_mode::Mode::Human);
    assert_eq!(
        kinds(&now(&r, &c).await),
        ["question"],
        "a place switched to Human shows its own question"
    );
    assert_eq!(r.app.dispatch.open_asks().len(), 1);
}

#[tokio::test]
async fn not_now_takes_it_off_the_count() {
    let r = rig();
    let c = cookie(&r.app).await;
    asks(&r, ASKS);
    propose(&r);
    let cards = now(&r, &c).await["cards"].clone();
    let of = |i: usize| json!({ "id": cards[i]["id"], "state": cards[i]["state"] });
    let hide = |body| step_post(&r, &c, "/api/now/hide", body);

    assert_eq!(
        hide(of(1)).await.0,
        StatusCode::BAD_REQUEST,
        "a proposal has its own refusal"
    );
    let mut other = of(0);
    other["state"] = json!("an earlier question");
    assert_eq!(hide(other).await.0, StatusCode::CONFLICT);
    assert_eq!(count(&r, &c).await, 2);

    assert_eq!(hide(of(0)).await.0, StatusCode::OK);
    let listed = now(&r, &c).await;
    assert_eq!(
        (kinds(&listed), count(&r, &c).await),
        (vec!["proposal"], json!(1))
    );
    assert_eq!(listed["hidden"][0]["id"], of(0)["id"]);

    let show = json!({ "id": of(0)["id"] });
    assert_eq!(
        step_post(&r, &c, "/api/now/show", show).await.0,
        StatusCode::OK
    );
    assert_eq!(count(&r, &c).await, 2);
}

#[tokio::test]
async fn a_review_is_yours_until_you_decided_about_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    let chat = dispatch_conversation(&r).await;
    let of = serde_json::from_value(json!({
        "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2",
        "branch": "eng-1301-inbox", "pin": { "head": PIN_A, "top": "/r/slots/slot2" },
    }));
    r.app.dispatch.report(
        &crate::dispatch::Change {
            conversation: chat.clone(),
            machine: "hp".into(),
            name: "hp-eng-1301-2".into(),
            path: "/r/slots/slot2".into(),
            state: "idle",
            review: Some(of.unwrap()),
            look: false,
        },
        "YARDBELL REVIEW\nverdict: changes needed\nsummary: One.\n- high: src/inbox.rs:40: The count is wrong.\nEND REVIEW",
    );
    with_merge_request(&r, PIN_A);
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["review"]);
    let card = &listed["cards"][0];
    assert_eq!(
        (&card["conversation"], &card["text"]),
        (&json!(chat), &json!("1 high to fix"))
    );

    let events = r.app.dispatch.get(&chat).unwrap()["events"]
        .as_array()
        .unwrap()
        .len();
    let url = format!("/dispatch/conversations/{chat}/reviews/{}", events - 1);
    let (status, _) = step_post(&r, &c, &url, json!({ "decision": "dismiss" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kinds(&now(&r, &c).await), Vec::<&str>::new());
}

#[tokio::test]
async fn a_review_from_the_reviews_page_is_yours_until_you_decided_about_it() {
    let r = rig();
    let c = cookie(&r.app).await;
    let asked = crate::reviews::Review {
        machine: "hp".into(),
        name: "hp-eng-1301".into(),
        path: "/r/slots/slot2".into(),
        branch: "eng-1301-inbox".into(),
        ..Default::default()
    };
    let id = r.app.reviews.ask(asked, Local::now()).unwrap().id;
    let finding =
        json!({ "severity": "high", "place": "src/inbox.rs:40", "text": "The count is wrong." });
    let report = json!({ "verdict": "changes", "summary": "One.", "findings": [finding] });
    let pin = crate::dispatch::ReviewPin {
        head: PIN_A.into(),
        top: "/r/slots/slot2".into(),
        ..Default::default()
    };
    let done = |review: &mut crate::reviews::Review| {
        review.stage = crate::reviews::Stage::Done;
        review.done = Local::now().to_rfc3339();
        review.pin = Some(pin);
        review.report = Some(report);
    };
    r.app.reviews.edit(&id, done).unwrap();
    with_merge_request(&r, PIN_A);
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["review"]);
    let card = &listed["cards"][0];
    assert_eq!(card["text"], "1 high to fix");
    assert_eq!(card["conversation"].as_str().unwrap_or_default(), "");

    r.app
        .reviews
        .edit(&id, |review| review.dismissed = true)
        .unwrap();
    assert_eq!(kinds(&now(&r, &c).await), Vec::<&str>::new());
}

#[tokio::test]
async fn a_reader_from_the_reviews_page_has_no_review_card() {
    let r = rig();
    let c = cookie(&r.app).await;
    const READER: &str = "hp-eng-1301-review";
    session(&r, |snap| {
        let mut reader = snap.sessions[0].clone();
        reader.tmux = Some(READER.into());
        reader.pid += 100;
        snap.sessions.insert(0, reader);
    });
    let asked = crate::reviews::Review {
        machine: "hp".into(),
        name: READER.into(),
        path: "/r/slots/slot2".into(),
        branch: "eng-1301-inbox".into(),
        fresh: true,
        ..Default::default()
    };
    let id = r.app.reviews.ask(asked, Local::now()).unwrap().id;
    let finding =
        json!({ "severity": "high", "place": "src/inbox.rs:40", "text": "The count is wrong." });
    let report = json!({ "verdict": "changes", "summary": "One.", "findings": [finding] });
    let pin = crate::dispatch::ReviewPin {
        head: PIN_A.into(),
        top: "/r/slots/slot2".into(),
        ..Default::default()
    };
    let done = |review: &mut crate::reviews::Review| {
        review.stage = crate::reviews::Stage::Done;
        review.done = Local::now().to_rfc3339();
        review.pin = Some(pin);
        review.report = Some(report);
    };
    r.app.reviews.edit(&id, done).unwrap();
    with_merge_request(&r, PIN_A);
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["review"], "{listed}");
    assert_eq!(listed["cards"][0]["name"], "hp-eng-1301", "{listed}");
}

#[tokio::test]
async fn a_stuck_session_says_for_how_long_nothing_moved() {
    let r = rig();
    let c = cookie(&r.app).await;
    let key = format!("stuck:{SESSION}:1");
    r.app.automatic.stuck(SESSION, "", &key, "s").unwrap();
    let text = |listed: Value| listed["cards"][0]["text"].clone();
    assert_eq!(text(now(&r, &c).await), "Nothing has moved for a while");
    let at = Local::now() - chrono::Duration::minutes(10);
    let at = at.to_rfc3339();
    let card = json!({ "role": "pull", "kind": "stuck", "key": key, "minutes": 20, "at": at });
    r.app.dispatch.post_pull(
        "hp",
        "hp-eng-1301",
        "/r/slots/slot2",
        "slot2 is stuck",
        card,
    );
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["stuck"]);
    assert_eq!(text(listed), "Nothing has moved for 30 minutes");
}

// The checks of the session's pull request fail, and Dispatch has a card that can tell it.
fn failing(r: &Rig) -> (String, usize) {
    let failing = crate::pulls::PullView {
        ci: crate::pulls::Ci::Failing,
        ..merge_request("abc")
    };
    let key = ("hp", "/r/slots/slot2", "eng-1301-inbox");
    let key = (key.0.into(), key.1.into(), key.2.into());
    r.app.state.set_pulls([(key, failing.clone())].into());
    let card = json!({
        "role": "pull", "kind": "ci", "key": "ci:abc", "machine": "hp", "name": "hp-eng-1301",
        "pull": failing, "at": Local::now().to_rfc3339(), "instruction": "Fix the failing test.",
    });
    let dispatch = &r.app.dispatch;
    let posted = dispatch.post_pull("hp", "hp-eng-1301", "/r/slots/slot2", "", card);
    posted.unwrap()
}

#[tokio::test]
async fn what_yardbell_repairs_shows_when_it_needs_you() {
    let r = rig();
    let c = cookie(&r.app).await;
    let chat = dispatch_conversation(&r).await;
    starts(&r, &chat, "hp-eng-1301");
    let (id, index) = failing(&r);
    assert_eq!(
        kinds(&now(&r, &c).await),
        Vec::<&str>::new(),
        "Yardbell is about to send it"
    );

    let note = json!({ "state": "needs_you", "text": "The repair did not fix it. It needs you" });
    r.app.dispatch.note_repair(&id, index, note);
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["pull"]);
    let card = &listed["cards"][0];
    assert_eq!(
        (&card["conversation"], &card["event"]),
        (&json!(id), &json!(index))
    );
}

#[tokio::test]
async fn a_fix_that_waits_for_approval_is_one_card() {
    let r = rig();
    let c = cookie(&r.app).await;
    set_rules(&r, "ask", json!([]));
    let (id, index) = failing(&r);
    assert_eq!(kinds(&now(&r, &c).await), ["pull"]);

    let send = format!("/dispatch/conversations/{id}/pulls");
    let (status, sent) = step_post(&r, &c, &send, json!({ "card": index })).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["step"], "the step speaks for it");

    let step = sent["step"]["id"].as_str().unwrap();
    let step = format!("/dispatch/conversations/{id}/actions/{step}");
    step_post(&r, &c, &step, json!({ "decision": "reject" })).await;
    let listed = now(&r, &c).await;
    assert_eq!(kinds(&listed), ["pull"]);
    assert_eq!(listed["cards"][0]["event"], index, "it can be sent again");
}

#[tokio::test]
async fn open_pages_hear_of_what_changed_while_nobody_looked() {
    let r = rig();
    let mut last = None;
    round(&r.app, &mut last);
    let mut changes = r.app.state.changes();
    changes.mark_unchanged();
    round(&r.app, &mut last);
    assert!(!changes.has_changed().unwrap(), "nothing is new");
    r.app.automatic.stuck(SESSION, "", "stuck:1", "s").unwrap();
    round(&r.app, &mut last);
    assert!(changes.has_changed().unwrap());
}

#[tokio::test]
async fn now_needs_a_login() {
    let r = rig();
    let req = Request::get("/api/now")
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&r.app, req).await.0, StatusCode::UNAUTHORIZED);
    let body = json!({ "machine": "hp", "name": "hp-eng-1301", "state": "", "key": "1" });
    let (status, _) = step_post(&r, "none=1", "/api/now/answer", body).await;
    assert_ne!(status, StatusCode::OK);
    assert_eq!(keys(&r), Vec::<String>::new());
}

#[tokio::test]
async fn an_ended_run_is_told_but_does_not_wait_and_got_it_clears_it() {
    let r = rig();
    let c = cookie(&r.app).await;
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
    run.report = "Fixed the login.".into();
    r.app.pipelines.put(run.clone());

    let listed = now(&r, &c).await;
    assert_eq!(
        kinds(&listed),
        Vec::<&str>::new(),
        "a phone from before ended runs reads only cards"
    );
    let card = &listed["ended"][0];
    assert_eq!(card["kind"], "ended");
    assert_eq!(card["text"], "Fixed the login.");
    assert_eq!(card["ended"]["run"], json!(run.id));
    assert_eq!(count(&r, &c).await, 0, "an ended run waits for nobody");
    let state = get_json(&r, "/state".into(), c.clone()).await.1;
    assert_eq!(
        state["now_ended"], 1,
        "the phone still finds its way to Now"
    );

    let got_it = json!({ "id": card["id"], "state": card["state"] });
    let (status, _) = step_post(&r, &c, "/api/now/hide", got_it).await;
    assert_eq!(status, StatusCode::OK);
    let listed = now(&r, &c).await;
    assert_eq!(listed["ended"], json!([]));
    assert_eq!(
        listed["hidden"],
        json!([]),
        "Got it leaves nothing to show again"
    );
    let state = get_json(&r, "/state".into(), c.clone()).await.1;
    assert_eq!(state["now_ended"], json!(null), "none is left out");
}

#[tokio::test]
async fn next_rides_beside_the_cards_not_in_them() {
    let r = rig();
    let c = cookie(&r.app).await;
    super::ai_takes::waiting_item(&r).await;
    let listed = now(&r, &c).await;
    assert_eq!(listed["next"][0]["why"], "waiting");
    assert_eq!(listed["next"][0]["id"], "TODO-1");
    assert_eq!(listed["next"][0]["source"], "todo");
    assert_eq!(listed["next_problem"], Value::Null);
    assert!(listed["cards"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["id"] != "TODO-1" && c["kind"] != "next"));
    let old = read_now(&r, &c, "/api/now").await;
    assert_eq!(
        old["next"][0]["id"], "TODO-1",
        "a list beside the cards needs no new kind"
    );
}
