use super::activity::{logged, one};
use super::repairs::{typed, LOOK, TYPE};
use super::*;
use crate::moment::tests::{idle_screen, said, Printed};
use crate::reviews::{Review, Stage};
use crate::snapshot::Activity;
use crate::web::reviews_api::round;
use chrono::{Duration, Local};

const TURN: &str = "turns\"/'hp-eng-1301.json'";
const PATH: &str = "/r/slots/slot2";
const BRANCH: &str = "eng-1301-inbox";
const REPORT: &str =
    "Read it all.\n\nYARDBELL REVIEW\nverdict: changes needed\nbase: origin/main\n\
summary: It works, but a link can break.\nproblem: Links were lost.\nnow: Links are kept.\n\
how: The address is stored.\n- low: docs/a.md:3: Old name.\n\
- high: src/login.rs:42: An old link signs in. Problem: It is read too late. Fix: Read it first.\n\
END REVIEW";

struct Desk {
    r: Rig,
    c: String,
}

async fn desk() -> Desk {
    let r = rig();
    r.fake
        .stub(LOOK, Output::ok_with(&Printed::default().out()));
    r.fake.stub(TYPE, Output::ok_with(""));
    stub_pin(&r, PIN_A, "");
    let c = cookie(&r.app).await;
    Desk { r, c }
}

impl Desk {
    async fn post(&self, url: &str, body: Value) -> (StatusCode, Value) {
        let (status, _, body) = post_json(&self.r.app, &self.c, url, &body.to_string()).await;
        (status, serde_json::from_str(&body).unwrap_or_default())
    }

    async fn ask(&self, body: Value) -> String {
        let (status, review) = self.post("/api/reviews", body).await;
        assert_eq!(status, StatusCode::OK, "{review}");
        review["id"].as_str().unwrap().to_string()
    }

    async fn ask_session(&self) -> String {
        self.ask(json!({ "machine": "hp", "name": "hp-eng-1301" }))
            .await
    }

    async fn round_after(&self, minutes: i64) {
        round(&self.r.app, Local::now() + Duration::minutes(minutes)).await;
    }

    fn review(&self, id: &str) -> Review {
        self.r.app.reviews.get(id).unwrap()
    }

    fn session(&self, change: impl Fn(&mut Snapshot)) {
        let mut snap = self.r.app.state.snapshot("hp").unwrap();
        change(&mut snap);
        self.r.app.state.update(MachineStatus {
            name: "hp".into(),
            up: true,
            reason: None,
            snapshot: Some(snap),
            checked_at: Local::now(),
        });
    }

    fn is(&self, activity: Activity) {
        self.session(|snap| snap.sessions[0].activity = activity);
    }

    fn says(&self, text: &str) {
        self.r.fake.restub(TURN, Output::ok_with(&said(text)));
    }

    async fn rows(&self) -> Vec<Value> {
        let (status, body) = get_json(&self.r, "/api/reviews".into(), self.c.clone()).await;
        assert_eq!(status, StatusCode::OK);
        body["rows"].as_array().unwrap().clone()
    }

    fn mark(&self) -> Value {
        let marks = self.r.app.reviews.marks();
        let mark = crate::dispatch::review_mark_for(&marks, "hp", PATH, BRANCH);
        json!(mark)
    }
}

#[tokio::test]
async fn the_session_at_work_on_a_branch_reviews_it_and_fixes_what_was_picked() {
    let d = desk().await;
    d.is(Activity::Active);
    let id = d.ask_session().await;
    d.round_after(0).await;
    assert_eq!(d.review(&id).stage, Stage::Waiting);
    assert_eq!(d.review(&id).note, "the session is still working");
    assert!(typed(&d.r).is_empty(), "not in the middle of its turn");
    assert_eq!(d.ask_session().await, id, "a branch has one open review");

    d.is(Activity::Idle);
    d.round_after(0).await;
    let asked = typed(&d.r);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("Review the work on branch eng-1301-inbox"));
    assert!(asked[0].contains("helper agent with a fresh context"));
    assert_eq!(d.review(&id).stage, Stage::Reading);
    assert_eq!(d.mark()["state"], "reviewing");
    assert_eq!(d.mark()["review"], id.as_str());
    assert!(d.r.app.dispatch.list().as_array().unwrap().is_empty());

    d.is(Activity::Active);
    d.round_after(2).await;
    d.is(Activity::Idle);
    d.says(REPORT);
    d.round_after(4).await;
    let done = d.review(&id);
    assert_eq!((done.stage, done.standing.as_str()), (Stage::Done, "same"));
    assert_eq!(typed(&d.r).len(), 1, "it is asked once");
    assert_eq!(d.mark()["counted"], "1 high, 1 low");
    let told = one(&d.r, "review.finished");
    assert!(told.text.ends_with("changes needed, 1 high, 1 low"));
    assert_eq!(
        (told.ticket.as_str(), told.session.as_str()),
        ("ENG-1301", "hp-eng-1301")
    );
    assert_eq!(one(&d.r, "review.started").branch, BRANCH);

    let rows = d.rows().await;
    assert_eq!(rows.len(), 1, "main without a pull request is not listed");
    assert_eq!(rows[0]["ticket"], "ENG-1301");
    assert_eq!(rows[0]["sessions"][0]["name"], "hp-eng-1301");
    let report = &rows[0]["reviews"][0]["report"];
    assert_eq!(report["change"]["now"], "Links are kept.");
    assert_eq!(report["findings"][0]["fix"], "Read it first.");

    let url = format!("/api/reviews/{id}/fix");
    for bad in [json!([]), json!([2])] {
        let (status, _) = d.post(&url, json!({ "findings": bad })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, sent) = d.post(&url, json!({ "findings": [0] })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sent["sent"]["to"], "hp-eng-1301");
    let last = typed(&d.r).pop().unwrap();
    assert!(last.contains("src/login.rs:42") && !last.contains("docs/a.md"));
    let (status, _) = d.post(&url, json!({ "findings": [1] })).await;
    assert_eq!(status, StatusCode::CONFLICT, "they are sent once");
}

#[tokio::test]
async fn a_branch_offers_first_the_session_that_did_its_last_review() {
    let d = desk().await;
    d.is(Activity::Idle);
    let id = d.ask_session().await;
    d.round_after(0).await;
    d.is(Activity::Active);
    d.round_after(2).await;
    d.is(Activity::Idle);
    d.says(REPORT);
    d.round_after(4).await;
    assert_eq!(d.review(&id).stage, Stage::Done);

    d.session(|snap| {
        let mut other = snap.sessions[0].clone();
        other.tmux = Some("hp-a-shell".into());
        other.pid += 1;
        snap.sessions.insert(0, other);
    });
    let rows = d.rows().await;
    let names: Vec<&Value> = rows[0]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["name"])
        .collect();
    assert_eq!(names, [&json!("hp-eng-1301"), &json!("hp-a-shell")]);
}

#[tokio::test]
async fn an_older_report_in_the_last_reply_is_not_taken_for_the_new_one() {
    let d = desk().await;
    d.r.fake.restub(
        LOOK,
        Output::ok_with(
            &Printed {
                turn: said(REPORT),
                ..Printed::default()
            }
            .out(),
        ),
    );
    let id = d.ask_session().await;
    d.round_after(0).await;
    d.says(REPORT);
    d.round_after(1).await;
    assert_eq!(d.review(&id).stage, Stage::Reading, "that one was there");
    d.is(Activity::Active);
    d.round_after(1).await;
    d.is(Activity::Idle);
    d.round_after(2).await;
    assert_eq!(d.review(&id).stage, Stage::Done, "it found the same again");
}

#[tokio::test]
async fn a_review_is_never_typed_over_what_a_person_wrote() {
    let d = desk().await;
    d.r.fake.restub(
        LOOK,
        Output::ok_with(
            &Printed {
                screen: idle_screen("half a sentence"),
                ..Printed::default()
            }
            .out(),
        ),
    );
    let id = d.ask_session().await;
    d.round_after(0).await;
    assert!(typed(&d.r).is_empty());
    assert_eq!(
        d.review(&id).note,
        "its input box holds text that was not sent"
    );

    let (status, _) = d
        .post(&format!("/api/reviews/{id}/cancel"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(d.r.app.reviews.all().is_empty(), "nothing came of it");
}

#[tokio::test]
async fn a_session_that_ends_its_turn_or_itself_without_a_report_says_so() {
    let d = desk().await;
    let id = d.ask_session().await;
    d.round_after(0).await;
    d.says("I could not run the tests.");
    d.round_after(1).await;
    assert_eq!(
        d.review(&id).stage,
        Stage::Reading,
        "it may just have begun"
    );
    d.round_after(3).await;
    assert_eq!(d.review(&id).stage, Stage::Failed);
    assert_eq!(
        d.review(&id).note,
        "the session ended its turn without a report"
    );
    assert_eq!(d.mark(), Value::Null);
    assert!(logged(&d.r).iter().any(|e| e.what == "review.failed"));

    let d = desk().await;
    let id = d.ask_session().await;
    d.round_after(0).await;
    d.session(|snap| snap.sessions.clear());
    d.round_after(3).await;
    assert_eq!(d.review(&id).note, "the session ended before its report");
}

#[tokio::test]
async fn a_branch_without_a_session_gets_a_read_only_one() {
    let d = desk().await;
    d.session(|snap| snap.sessions.clear());
    assert_eq!(d.rows().await.len(), 1, "its ticket is still listed");
    d.r.fake
        .stub("tmux new", Output::ok_with("hp-eng-1301-2\n"));
    d.r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let id = d.ask(json!({ "machine": "hp", "path": PATH })).await;
    d.round_after(0).await;
    let r = d.review(&id);
    assert_eq!((r.stage, r.fresh), (Stage::Reading, true));
    assert!(!r.name.is_empty());
    assert!(typed(&d.r).is_empty(), "nothing is typed into a session");
    assert!(d.r.app.reviews.is_reviewer("hp", &r.name));
    let started = d.r.fake.calls().into_iter().map(|c| c.join(" "));
    let started: Vec<String> = started.filter(|c| c.contains("tmux new")).collect();
    assert_eq!(started.len(), 1);

    let (status, _) = d
        .post(
            "/api/reviews",
            json!({ "machine": "hp", "path": "/r/other" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn nothing_is_asked_while_everything_is_stopped() {
    let d = desk().await;
    d.is(Activity::Active);
    let id = d.ask_session().await;
    d.round_after(0).await;
    let (status, _) = d.post("/api/stop", json!({ "on": true })).await;
    assert!(status.is_success());
    d.is(Activity::Idle);
    d.round_after(0).await;
    assert_eq!(d.review(&id).stage, Stage::Waiting);
    assert!(typed(&d.r).is_empty());
    let again = json!({ "machine": "hp", "name": "hp-eng-1301" });
    let (status, _) = d.post("/api/reviews", again).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn only_a_review_that_nobody_asked_for_rings_when_there_is_something_to_fix() {
    for (by_itself, rang) in [
        (
            true,
            vec!["The review of branch eng-1301-inbox found 1 high, 1 low"],
        ),
        (false, vec![]),
    ] {
        let d = desk().await;
        d.is(Activity::Idle);
        let id = d.ask_session().await;
        d.r.app
            .reviews
            .edit(&id, |r| r.by_itself = by_itself)
            .unwrap();
        d.round_after(0).await;
        d.is(Activity::Active);
        d.round_after(2).await;
        d.is(Activity::Idle);
        d.says(REPORT);
        d.round_after(4).await;
        assert_eq!(d.review(&id).stage, Stage::Done);
        let now = std::time::Instant::now();
        let page = d.r.app.phone.inbox.page(Some("another boot"), 0, now);
        let told: Vec<&str> = page.notes.iter().map(|n| n.message.as_str()).collect();
        assert_eq!(told, rang);
    }
}

#[tokio::test]
async fn the_state_counts_the_branches_whose_review_wants_a_decision() {
    let d = desk().await;
    let waiting = || crate::web::reviews_api::waiting_for_person(&d.r.app);
    let set = |id: &str, change: fn(&mut Review)| {
        d.r.app.reviews.edit(id, change).unwrap();
    };
    d.is(Activity::Idle);
    let id = d.ask_session().await;
    assert_eq!(waiting(), 0, "it waits for the session, not for the person");
    set(&id, |r| r.stage = Stage::Offered);
    assert_eq!(waiting(), 1);
    set(&id, |r| {
        r.stage = Stage::Done;
        r.report = Some(json!({ "verdict": "changes", "findings": [] }));
    });
    assert_eq!(waiting(), 1);

    let (status, state) = get_json(&d.r, "/state".into(), d.c.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["reviews_waiting"], 1);

    set(&id, |r| r.report = Some(json!({ "verdict": "ready" })));
    assert_eq!(waiting(), 0);
    set(&id, |r| r.stage = Stage::Failed);
    assert_eq!(waiting(), 1);
    d.session(|snap| {
        for branch in snap.folders.values_mut() {
            *branch = "main".into();
        }
    });
    assert_eq!(waiting(), 0, "the folder moved on");
}

// A conversation that asked for a review of the branch, as the person approved it.
async fn asked_by_dispatch(d: &Desk, more: Value) -> (String, String) {
    let conversation = dispatch_conversation(&d.r).await;
    let mut args = json!({ "machine": "hp", "name": "hp-eng-1301" });
    for (key, value) in more.as_object().unwrap() {
        args[key] = value.clone();
    }
    let told = dispatch_tool(&d.r, Some(&conversation), "review_session", args).await;
    assert_eq!(told["isError"], false, "{told}");
    let step = last_event(&d.r, &conversation);
    let url = format!(
        "/dispatch/conversations/{conversation}/actions/{}",
        step["id"].as_str().unwrap()
    );
    let (status, done) = d.post(&url, json!({ "decision": "approve" })).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let review = done["result"]["review"].as_str().unwrap().to_string();
    (conversation, review)
}

async fn reported(d: &Desk) {
    d.is(Activity::Idle);
    d.round_after(0).await;
    d.is(Activity::Active);
    d.round_after(2).await;
    d.is(Activity::Idle);
    d.says(REPORT);
    d.round_after(4).await;
}

fn step_of(d: &Desk, conversation: &str) -> Value {
    let all = d.r.app.dispatch.get(conversation).unwrap()["events"].clone();
    let mut steps = all.as_array().unwrap().iter().rev();
    steps.find(|e| e["role"] == "action").unwrap().clone()
}

#[tokio::test]
async fn what_dispatch_asks_for_is_read_by_the_session_and_told_in_the_conversation() {
    let d = desk().await;
    let (c, id) = asked_by_dispatch(&d, json!({ "focus": "the unread count" })).await;
    reported(&d).await;
    let asked = typed(&d.r);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("Pay special attention to this: the unread count"));
    assert!(asked[0].contains("helper agent with a fresh context"));
    let shots = d.review(&id).evidence;
    assert_eq!(shots.len(), 12, "slot2 has a running app to look at");
    assert!(asked[0].contains(&format!("yardbell-review/{shots}")));

    let card = last_event(&d.r, &c);
    assert_eq!(
        (&card["role"], &card["review"]),
        (&json!("review"), &json!(id))
    );
    assert_eq!(
        (&card["name"], &card["of"]["name"]),
        (&json!("hp-eng-1301"), &json!("hp-eng-1301"))
    );
    assert_eq!(card["findings"][0]["fix"], "Read it first.");
    assert_eq!(
        (&card["base"], &card["read_changed"]),
        (&json!("origin/main"), &json!("same"))
    );
    assert!(
        d.r.app.dispatch.review_marks(&|_, _| false).is_empty(),
        "the Reviews page knows that it read its own work"
    );

    let at = event_count(&d.r, &c) - 1;
    let url = format!("/dispatch/conversations/{c}/reviews/{at}");
    let (status, sent) = d
        .post(&url, json!({ "decision": "send", "findings": [0] }))
        .await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["outcome"]["to"], "hp-eng-1301");
    assert_eq!(d.review(&id).sent.unwrap().findings, [0]);
    assert!(typed(&d.r).pop().unwrap().contains("src/login.rs:42"));
    let (status, _) = d.post(&url, json!({ "decision": "dismiss" })).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_decision_on_one_page_is_the_decision_on_the_other() {
    let waiting = |d: &Desk| crate::web::reviews_api::waiting_for_person(&d.r.app);
    let d = desk().await;
    let (c, id) = asked_by_dispatch(&d, json!({})).await;
    reported(&d).await;
    assert_eq!(waiting(&d), 1);
    let fix = format!("/api/reviews/{id}/fix");
    let (status, _) = d.post(&fix, json!({ "findings": [1] })).await;
    assert_eq!(status, StatusCode::OK);
    let outcome = &last_event(&d.r, &c)["outcome"];
    assert_eq!(
        (&outcome["decision"], &outcome["findings"]),
        (&json!("sent"), &json!([1]))
    );

    let d = desk().await;
    let (c, id) = asked_by_dispatch(&d, json!({})).await;
    reported(&d).await;
    let at = event_count(&d.r, &c) - 1;
    let url = format!("/dispatch/conversations/{c}/reviews/{at}");
    let (status, card) = d.post(&url, json!({ "decision": "dismiss" })).await;
    assert_eq!(status, StatusCode::OK, "{card}");
    assert_eq!(card["outcome"]["decision"], "dismissed");
    assert!(d.review(&id).dismissed);
    assert_eq!(waiting(&d), 0);
}

#[tokio::test]
async fn a_review_that_does_not_come_fails_the_step_that_asked() {
    let d = desk().await;
    let (c, _) = asked_by_dispatch(&d, json!({})).await;
    d.is(Activity::Idle);
    d.round_after(0).await;
    d.session(|snap| snap.sessions.clear());
    d.round_after(3).await;
    let step = step_of(&d, &c);
    assert_eq!(step["result"]["ok"], false);
    assert_eq!(
        step["result"]["text"],
        "no review came: the session ended before its report"
    );

    let d = desk().await;
    let (c, id) = asked_by_dispatch(&d, json!({})).await;
    let (status, _) = d
        .post(&format!("/api/reviews/{id}/cancel"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    let why = step_of(&d, &c)["result"]["text"].clone();
    assert_eq!(why, "no review came: you cancelled it on the Reviews page");
}

#[tokio::test]
async fn a_named_agent_reads_it_in_a_session_of_its_own() {
    let d = desk().await;
    let codex = |cmd: &str| cmd.contains("tmux new") && cmd.contains("--sandbox read-only");
    let (c, id) = asked_by_dispatch(&d, json!({ "agent": "codex" })).await;
    d.r.fake.stub("tmux new", Output::ok_with("hp-x\n"));
    d.r.fake.stub("yardbell/tasks", Output::ok_with(""));
    d.is(Activity::Idle);
    d.round_after(0).await;
    let r = d.review(&id);
    assert_eq!((r.stage, r.fresh), (Stage::Reading, true));
    assert!(typed(&d.r).is_empty(), "the session at work is left alone");
    assert!(d.r.fake.calls().iter().any(|c| codex(&c.join(" "))));
    assert_eq!(step_of(&d, &c)["input"]["agent"], "codex");

    let args = json!({ "machine": "hp", "name": "hp-eng-1301", "agent": "nobody" });
    let refused = dispatch_tool(&d.r, Some(&c), "review_session", args).await;
    assert_eq!(refused["content"][0]["text"], "no agent named nobody");
}

#[tokio::test]
async fn who_reviews_and_what_to_look_at_can_be_changed_before_it_is_asked() {
    let d = desk().await;
    let c = dispatch_conversation(&d.r).await;
    let args = json!({ "machine": "hp", "name": "hp-eng-1301" });
    dispatch_tool(&d.r, Some(&c), "review_session", args).await;
    let step = last_event(&d.r, &c);
    let url = format!(
        "/dispatch/conversations/{c}/actions/{}",
        step["id"].as_str().unwrap()
    );
    let mut input = step["input"].clone();
    input["agent"] = json!("nobody");
    let edited = json!({ "decision": "approve", "input": input });
    let (status, refused) = d.post(&url, edited).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    input["agent"] = json!("codex");
    input["focus"] = json!("the login");
    let edited = json!({ "decision": "approve", "input": input });
    let (status, done) = d.post(&url, edited).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["status"], "edited");
    let r = d.review(done["result"]["review"].as_str().unwrap());
    assert_eq!((r.agent.as_str(), r.focus.as_str()), ("codex", "the login"));
    assert!(r.separate);
}

fn finished(d: &Desk, branch: &str, path: &str) -> String {
    let review = Review {
        machine: "hp".into(),
        path: path.into(),
        branch: branch.into(),
        ticket: "-".into(),
        ..Review::default()
    };
    let id = d.r.app.reviews.ask(review, Local::now()).unwrap().id;
    d.r.app
        .reviews
        .edit(&id, |r| {
            r.stage = Stage::Done;
            r.done = Local::now().to_rfc3339();
        })
        .unwrap();
    id
}

#[tokio::test]
async fn deleting_a_branch_takes_all_its_reviews_and_says_so() {
    let d = desk().await;
    finished(&d, BRANCH, PATH);
    finished(&d, BRANCH, PATH);
    let other = finished(&d, "eng-9-other", "/r/other");
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2);
    let left: Vec<String> = d.r.app.reviews.all().into_iter().map(|r| r.id).collect();
    assert_eq!(left, [other]);
    let line = one(&d.r, "review.deleted");
    assert_eq!(line.text, "Deleted 2 reviews of eng-1301-inbox");
    assert_eq!(line.who, Who::You);
}

#[tokio::test]
async fn deleting_a_branch_cancels_its_queued_review() {
    let d = desk().await;
    finished(&d, BRANCH, PATH);
    d.is(Activity::Active);
    let (c, id) = asked_by_dispatch(&d, json!({})).await;
    d.round_after(0).await;
    assert_eq!(d.review(&id).stage, Stage::Waiting);
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2);
    assert!(d.r.app.reviews.all().is_empty());
    let line = one(&d.r, "review.deleted");
    assert_eq!(
        line.text,
        "Deleted 2 reviews of eng-1301-inbox and cancelled the queued one"
    );
    let why = step_of(&d, &c)["result"]["text"].clone();
    assert_eq!(why, "no review came: you cancelled it on the Reviews page");

    d.is(Activity::Idle);
    d.round_after(1).await;
    assert!(typed(&d.r).is_empty(), "the queued review is never typed");
    assert!(d.r.app.reviews.all().is_empty());
}

#[tokio::test]
async fn deleting_only_a_queued_review_says_it_was_cancelled() {
    let d = desk().await;
    d.is(Activity::Active);
    d.ask_session().await;
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let line = one(&d.r, "review.deleted");
    assert_eq!(line.text, "Cancelled the queued review of eng-1301-inbox");
}

#[tokio::test]
async fn a_branch_with_a_review_going_on_keeps_its_reviews() {
    let d = desk().await;
    finished(&d, BRANCH, PATH);
    let id = d.ask_session().await;
    d.round_after(0).await;
    assert_eq!(d.review(&id).stage, Stage::Reading);
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body.to_string()
            .contains("A review of eng-1301-inbox is being read. Stop waiting for it first."),
        "{body}"
    );
    assert_eq!(d.r.app.reviews.all().len(), 2);
}

#[tokio::test]
async fn an_offered_review_goes_with_the_others() {
    let d = desk().await;
    finished(&d, BRANCH, PATH);
    let offered = d.ask_session().await;
    d.r.app
        .reviews
        .edit(&offered, |r| r.stage = Stage::Offered)
        .unwrap();
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2);
    assert!(d.r.app.reviews.all().is_empty());
}

#[tokio::test]
async fn deleting_a_branch_without_reviews_is_refused() {
    let d = desk().await;
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.to_string().contains("eng-1301-inbox has no reviews"),
        "{body}"
    );
}

fn read_by(d: &Desk, reader: &str) {
    let id = finished(d, BRANCH, PATH);
    d.r.app
        .reviews
        .edit(&id, |r| {
            r.fresh = true;
            r.name = reader.into();
        })
        .unwrap();
}

#[tokio::test]
async fn a_branch_whose_reader_is_still_open_keeps_its_reviews() {
    let d = desk().await;
    read_by(&d, "hp-eng-1301");
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(
        body.to_string().contains(
            "hp-eng-1301 read a review of eng-1301-inbox and is still open. Close it first."
        ),
        "{body}"
    );
    assert!(d.r.app.reviews.is_reviewer("hp", "hp-eng-1301"));
}

#[tokio::test]
async fn a_reader_that_was_closed_lets_the_reviews_go() {
    let d = desk().await;
    read_by(&d, "hp-reader-gone");
    let where_ = json!({ "machine": "hp", "path": PATH, "branch": BRANCH });
    let (status, body) = d.post("/api/reviews/delete", where_).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(d.r.app.reviews.all().is_empty());
}
