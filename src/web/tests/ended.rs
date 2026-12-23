use super::activity::{logged, one};
use super::repairs::{rang, starts};
use super::*;
use crate::dispatch::Change;
use crate::ended::{followed, Ends};
use crate::moment::tests::{said, working_screen};
use crate::snapshot::{Activity, Seen, Session};

const TURN: &str = "yardbell/turns";
const THERE: &str = "has-session";

struct End {
    r: Rig,
    chat: String,
    agent: Session,
}

impl End {
    // Dispatch started the session, its agent is in a turn, and no turn of it was ever reported.
    async fn new() -> End {
        let r = rig();
        let chat = dispatch_conversation(&r).await;
        starts(&r, &chat, "hp-eng-1301");
        r.fake.stub(TURN, Output::ok_with(""));
        r.fake
            .stub("capture-pane", Output::failed(1, "no such session"));
        r.app.phone.inbox.page(None, 0, std::time::Instant::now());
        let agent = r.app.state.snapshot("hp").unwrap().sessions[0].clone();
        let t = End { r, chat, agent };
        t.shows(|s| s.activity = Activity::Active).await;
        t
    }

    async fn shows(&self, change: impl Fn(&mut Session)) {
        let mut agent = self.agent.clone();
        change(&mut agent);
        let seen = Seen {
            screen: working_screen(""),
            ..Seen::default()
        };
        self.check(vec![agent], Some(seen)).await;
    }

    async fn goes(&self) {
        self.check(Vec::new(), None).await;
    }

    // What the regular check of the machines does with what it found.
    async fn check(&self, sessions: Vec<Session>, seen: Option<Seen>) {
        let app = &self.r.app;
        let mut snap = app.state.snapshot("hp").unwrap_or_default();
        snap.sessions = sessions;
        snap.seen = seen
            .into_iter()
            .map(|s| ("hp:hp-eng-1301".to_string(), s))
            .collect();
        app.state.update(MachineStatus {
            name: "hp".into(),
            up: true,
            reason: None,
            snapshot: Some(snap),
            checked_at: chrono::Local::now(),
        });
        let cfg = app.config().unwrap();
        let view = app.state.view(&cfg, app.ports.as_ref(), "localhost");
        let changes = app.dispatch.observe(&view);
        let now = std::time::Instant::now();
        let on = &cfg.phone_notifications;
        let pushes = app
            .phone
            .observe(on, &view, None, now, &followed(&changes), &[]);
        app.phone.inbox.add(&pushes);
        for change in changes.iter().filter(|c| c.state == "ended") {
            self.report(change).await;
        }
    }

    async fn report(&self, change: &Change) {
        let app = &self.r.app;
        let ssh = Ssh::new(self.r._dir.path().join("state9"));
        let ends = Ends {
            state: app.state.clone(),
            dispatch: app.dispatch.clone(),
            sessions: Arc::new(Sessions::new(self.r.fake.clone(), ssh)),
            phone: app.phone.clone(),
            stop: app.stop.clone(),
            journal: app.journal.clone(),
        };
        let cfg = app.config().unwrap();
        let m = cfg.machine(&change.machine).unwrap();
        ends.report(&cfg, m, change, 60).await;
    }

    fn cards(&self) -> Vec<Value> {
        let chat = self.r.app.dispatch.get(&self.chat).unwrap();
        let mut events = chat["events"].as_array().unwrap().clone();
        events.retain(|e| e["role"] == "session" && e["state"] == "ended");
        events
    }

    fn rang(&self) -> Vec<String> {
        rang(&self.r).into_iter().map(|(title, _)| title).collect()
    }

    fn is_plain(&self, what: &str) {
        assert_eq!(self.rang(), ["slot2 ended"], "{what}");
        let cards = self.cards();
        assert_eq!(cards.len(), 1, "{what}");
        assert_eq!(cards[0]["lost"], Value::Null, "{what}");
        let lost = logged(&self.r).iter().any(|e| e.what == "session.stuck");
        assert!(!lost, "{what}");
    }
}

#[tokio::test]
async fn a_session_that_ends_in_its_turn_ended_without_a_result() {
    let t = End::new().await;
    t.goes().await;
    let cards = t.cards();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0]["lost"], true);
    let screen = cards[0]["screen"].as_str().unwrap();
    assert!(screen.contains("Let me run the tests."), "{screen}");
    assert_eq!(t.rang(), ["slot2 ended without a result"], "once");
    t.goes().await;
    assert_eq!((t.cards().len(), t.rang().len()), (1, 1));
    let e = one(&t.r, "session.stuck");
    assert_eq!(
        (e.who, e.why.as_str(), e.text.as_str()),
        (
            Who::Yardbell,
            "no_result",
            "hp-eng-1301 on hp ended without a result"
        )
    );
    assert_eq!(
        (e.session.as_str(), &e.conversation),
        ("hp-eng-1301", &t.chat)
    );
}

#[tokio::test]
async fn an_end_after_its_turn_or_by_the_person_is_an_ordinary_one() {
    let t = End::new().await;
    t.r.fake.restub(TURN, Output::ok_with(&said("Done.")));
    t.goes().await;
    t.is_plain("it had finished its turn");

    let t = End::new().await;
    t.r.app.state.hand_on("hp", "hp-eng-1301");
    t.goes().await;
    t.is_plain("the person closed it");

    let t = End::new().await;
    t.r.app.stop.set("", chrono::Local::now()).unwrap();
    t.goes().await;
    t.is_plain("the emergency stop ended it");

    let t = End::new().await;
    t.r.fake
        .restub(TURN, Output::failed(255, "connection lost"));
    t.goes().await;
    t.is_plain("nobody knows how its turn went");
}

#[tokio::test]
async fn the_switch_for_the_phone_keeps_the_plain_notification() {
    let t = End::new().await;
    let quiet = json!({
        "wait_minutes": 2, "agent_waiting": true, "session_ended": true, "machines": true,
        "memory": true, "session_stuck": false,
    });
    let quiet = serde_json::from_value(quiet).unwrap();
    t.r.app.settings.update_phone(&quiet).unwrap();
    t.goes().await;
    assert_eq!(t.rang(), ["slot2 ended"]);
    assert_eq!(t.cards()[0]["lost"], true, "its card says it all the same");
}

#[tokio::test]
async fn what_ended_while_yardbell_was_off_is_not_judged() {
    let mut t = End::new().await;
    let app = Arc::get_mut(&mut t.r.app).unwrap();
    app.state = State::default();
    app.phone = Arc::new(Phone::default());
    app.phone.inbox.page(None, 0, std::time::Instant::now());
    t.goes().await;
    let cards = t.cards();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0]["lost"], Value::Null);
    assert!(t.rang().is_empty());
}

#[tokio::test]
async fn a_session_that_never_showed_up_is_looked_for_first() {
    let unanswered = Output::failed(255, "connection lost");
    for (answer, rang) in [
        (Output::ok_with(""), vec![]),
        (unanswered, vec![]),
        (
            Output::ok_with("gone\n"),
            vec!["hp-never ended without a result"],
        ),
    ] {
        let t = End::new().await;
        t.r.fake.stub(THERE, answer);
        let change = Change {
            conversation: t.chat.clone(),
            machine: "hp".into(),
            name: "hp-never".into(),
            path: "/r/slots/slot2".into(),
            state: "ended",
            review: None,
            look: true,
        };
        t.report(&change).await;
        assert_eq!(t.rang(), rang);
        let cards = t.cards();
        assert_eq!(cards.len(), rang.len());
        assert!(cards.iter().all(|c| c["lost"] == true));
    }
}

#[tokio::test]
async fn whoever_closes_or_types_into_a_session_on_a_page_knows_that_it_ended() {
    let by_hand = |r: &Rig| r.app.state.closed_by_hand("hp", "hp-eng-1301");
    for (url, body) in [
        ("/sessions/hp/hp-eng-1301/stop", json!({})),
        ("/sessions/hp/hp-eng-1301/keys", json!({ "keys": "1" })),
        (
            "/sessions/hp/hp-eng-1301/text",
            json!({ "text": "stop it" }),
        ),
    ] {
        let r = rig();
        for command in ["kill-session", "send-keys", "load-buffer"] {
            r.fake.stub(command, Output::ok_with(""));
        }
        let c = cookie(&r.app).await;
        assert!(!by_hand(&r), "{url}");
        let (status, _, body) = post_json(&r.app, &c, url, &body.to_string()).await;
        assert_eq!(status, StatusCode::OK, "{url}: {body}");
        assert!(by_hand(&r), "{url}");
    }

    let r = rig();
    r.fake.stub("tmux", Output::ok_with(""));
    let m = r.app.config().unwrap().machine("hp").unwrap().clone();
    let terminal = crate::web::control(r.app.clone(), m, "hp-eng-1301".into(), "v".into());
    terminal.send(crate::web::term::Job::View(true)).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!by_hand(&r), "to look at it is no hand");
    terminal.send(crate::web::term::Job::Typed).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(by_hand(&r));
}

#[tokio::test]
async fn a_session_that_did_its_task_says_finished_in_the_state() {
    let t = End::new().await;
    let c = cookie(&t.r.app).await;
    let finished = |r: &Rig| {
        let app = r.app.clone();
        let c = c.clone();
        async move {
            let req = Request::get("/state")
                .header(header::COOKIE, c)
                .body(Body::empty())
                .unwrap();
            let (_, _, body) = send(&app, req).await;
            let state: Value = serde_json::from_str(&body).unwrap();
            let sessions = state["sessions"].as_array().unwrap().clone();
            let mine = |s: &&Value| s["id"] == "hp:hp-eng-1301";
            sessions.iter().find(mine).unwrap()["finished"].clone()
        }
    };
    assert_eq!(finished(&t.r).await, Value::Null, "it works");
    t.shows(|s| s.activity = Activity::Idle).await;
    assert_eq!(
        finished(&t.r).await,
        Value::Null,
        "nobody heard of a result"
    );
    session_card(&t.r, &t.chat);
    assert_eq!(finished(&t.r).await, true);

    with_merge_request(&t.r, "a");
    assert_eq!(
        finished(&t.r).await,
        Value::Null,
        "its merge request says more"
    );
    t.r.app.state.set_pulls(Default::default());
    assert_eq!(finished(&t.r).await, true);

    t.shows(|s| s.stopped = Some("API Error: 529".into())).await;
    assert_eq!(finished(&t.r).await, Value::Null, "it stopped on an error");
}
