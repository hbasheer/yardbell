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
