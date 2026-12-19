use super::activity::one;
use super::repairs::{rang, starts, typed, LOOK, TYPE};
use super::*;
use crate::automatic::Automatic;
use crate::dispatch::By;
use crate::moment::tests::{idle_screen, said, working_screen, Printed, NOW};
use crate::snapshot::{still, Activity, Seen};
use crate::web::stuck::{round, Watch};
use chrono::{DateTime, Local};

const ID: &str = "hp:hp-eng-1301";

struct Quiet {
    r: Rig,
    chat: String,
    watch: Watch,
    now: DateTime<Local>,
}

// What the look finds when the session is in the middle of a turn.
fn at_work(screen: &str) -> Printed {
    Printed {
        turn: String::new(),
        screen: screen.into(),
        ..Printed::default()
    }
}

impl Quiet {
    // Dispatch started the session, and its agent works on a screen that says nothing new.
    async fn new() -> Quiet {
        let r = rig();
        let chat = dispatch_conversation(&r).await;
        starts(&r, &chat, "hp-eng-1301");
        r.fake.stub(LOOK, Output::ok_with(""));
        r.fake.stub(TYPE, Output::ok_with(""));
        let t = Quiet {
            r,
            chat,
            watch: Watch::default(),
            now: Local::now(),
        };
        t.works_on(&working_screen(""));
        t
    }

    fn sessions(&self, change: impl Fn(&mut Snapshot)) {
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

    // Both the regular check and a look at the session find this screen.
    fn works_on(&self, screen: &str) {
        self.shows(Activity::Active, screen, false);
        let look = at_work(screen).out();
        self.r.fake.restub(LOOK, Output::ok_with(&look));
    }

    fn shows(&self, activity: Activity, screen: &str, runs: bool) {
        let screen = crate::detect::plain(screen);
        let seen = Seen {
            still: still(&screen),
            screen,
            runs,
            key_age: None,
        };
        self.sessions(|snap| {
            snap.sessions[0].activity = activity;
            snap.seen.insert(ID.into(), seen.clone());
        });
    }

    async fn round(&mut self) {
        round(&self.r.app, &mut self.watch, self.now).await;
    }

    async fn minutes(&mut self, minutes: i64) {
        for _ in 0..minutes {
            self.now += chrono::Duration::minutes(1);
            self.round().await;
        }
    }

    fn typed(&self) -> Vec<String> {
        typed(&self.r)
    }

    fn rang(&self) -> Vec<(String, String)> {
        rang(&self.r)
    }

    fn events(&self) -> Vec<Value> {
        let chat = self.r.app.dispatch.get(&self.chat).unwrap();
        chat["events"].as_array().unwrap().clone()
    }

    fn cards(&self) -> Vec<Value> {
        let mut events = self.events();
        events.retain(|e| e["kind"] == "stuck");
        events
    }

    fn set(&self, change: impl Fn(&mut crate::config::HealthChecks)) {
        let mut checks = self.r.app.config().unwrap().health_checks;
        change(&mut checks);
        self.r.app.settings.update_health(&checks).unwrap();
    }

    fn restart(&mut self) {
        let file = self.r._dir.path().join("automatic.json");
        let app = Arc::get_mut(&mut self.r.app).unwrap();
        app.automatic = Arc::new(Automatic::load(file));
        self.watch = Watch::default();
    }
}

#[tokio::test]
async fn it_is_nudged_once_and_then_a_person_is_told_once() {
    let mut t = Quiet::new().await;
    t.round().await;
    t.minutes(19).await;
    assert!(t.typed().is_empty());
    t.minutes(1).await;
    let nudge = "Nothing has moved here for 20 minutes. Go on where you stopped. If you wait for something, say what it is.";
    assert_eq!(t.typed(), [nudge]);
    let step = t.events().pop().unwrap();
    assert_eq!(
        (&step["tool"], &step["by"], &step["nudge"]),
        (&json!("send_to_session"), &json!("yardbell"), &json!(true))
    );
    assert_eq!(
        step["why"],
        "Sent by Yardbell because nothing moved for 20 minutes"
    );

    t.round().await;
    t.minutes(19).await;
    assert!(t.cards().is_empty() && t.rang().is_empty());
    t.minutes(1).await;
    let cards = t.cards();
    assert_eq!(cards.len(), 1);
    assert_eq!(
        (&cards[0]["minutes"], &cards[0]["nudged"]),
        (&json!(20), &json!(true))
    );
    assert!(cards[0]["screen"]
        .as_str()
        .unwrap()
        .contains("Let me run the tests."));
    assert_eq!(cards[0]["why"], Value::Null);
    let rang = t.rang();
    assert_eq!(rang.len(), 1, "{rang:?}");
    assert_eq!(rang[0].0, "slot2 is stuck");
    assert_eq!(rang[0].1, "Nothing has moved for 20 minutes, on hp");

    t.minutes(90).await;
    assert_eq!(
        (t.typed().len(), t.cards().len(), t.rang().len()),
        (1, 1, 1)
    );
}

#[tokio::test]
async fn a_restart_repeats_no_nudge_and_no_card() {
    let mut t = Quiet::new().await;
    t.minutes(21).await;
    assert_eq!(t.typed().len(), 1);
    t.restart();
    t.minutes(19).await;
    assert!(t.cards().is_empty(), "it watches anew");
    t.minutes(2).await;
    assert_eq!((t.typed().len(), t.cards().len()), (1, 1));
    t.restart();
    t.minutes(60).await;
    assert_eq!(
        (t.typed().len(), t.cards().len(), t.rang().len()),
        (1, 1, 1)
    );
}

#[tokio::test]
async fn a_timer_is_no_movement_and_a_printed_line_is() {
    let mut t = Quiet::new().await;
    for second in 0..21 {
        t.works_on(
            &working_screen("").replace("12s · ↓ 1.2k", &format!("{second}m 4s · ↓ {second}.3k")),
        );
        t.minutes(1).await;
    }
    assert_eq!(t.typed().len(), 1, "only its timer went on");

    let mut t = Quiet::new().await;
    for line in 0..6 {
        t.works_on(&format!(
            "test number_{line} ... ok\n{}",
            working_screen("")
        ));
        t.minutes(15).await;
    }
    assert!(t.typed().is_empty() && t.cards().is_empty());
}

#[tokio::test]
async fn only_the_time_it_watched_counts() {
    let mut t = Quiet::new().await;
    t.round().await;
    t.minutes(10).await;
    t.now += chrono::Duration::hours(9);
    t.minutes(8).await;
    assert!(t.typed().is_empty(), "the computer slept for nine hours");

    let away = |t: &Quiet, up: bool| {
        t.r.app.state.update(MachineStatus {
            name: "hp".into(),
            up,
            reason: None,
            snapshot: up.then(|| t.r.app.state.snapshot("hp").unwrap()),
            checked_at: Local::now(),
        })
    };
    away(&t, false);
    t.minutes(40).await;
    assert!(
        t.typed().is_empty() && t.cards().is_empty(),
        "it is offline"
    );
    away(&t, true);
    t.minutes(2).await;
    assert_eq!(t.typed().len(), 1);
}

#[tokio::test]
async fn only_a_session_dispatch_started_is_watched() {
    let mut t = Quiet::new().await;
    t.sessions(|snap| snap.sessions[0].tmux = Some("hp-mine".into()));
    let seen = Seen {
        still: "same".into(),
        ..Seen::default()
    };
    t.sessions(|snap| {
        snap.seen.insert("hp:hp-mine".into(), seen.clone());
    });
    t.minutes(70).await;
    assert!(
        t.typed().is_empty() && t.cards().is_empty(),
        "a person's own"
    );

    let mut t = Quiet::new().await;
    let session = json!({ "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2" });
    t.r.app.dispatch.record_as(
        &t.chat,
        "start_session",
        json!({ "machine": "hp", "folder": "slot2" }),
        None,
        None,
        &Ok(session),
        By::Pipeline,
        None,
    );
    t.minutes(70).await;
    assert!(t.typed().is_empty() && t.cards().is_empty(), "a pipeline's");
}

#[tokio::test]
async fn one_that_waits_for_the_person_or_is_idle_is_not_stuck() {
    let question = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel\n";
    for (what, activity) in [("asks", Activity::Blocked), ("idle", Activity::Idle)] {
        let mut t = Quiet::new().await;
        t.shows(activity, &working_screen(""), false);
        t.minutes(70).await;
        assert!(t.typed().is_empty() && t.cards().is_empty(), "{what}");
    }
    let looks = [
        ("it asks by now", at_work(question)),
        (
            "its turn just ended",
            Printed {
                turn: said("Done."),
                ..at_work(&working_screen(""))
            },
        ),
        ("it is idle by now", at_work(&idle_screen(""))),
        (
            "a person types there",
            Printed {
                key: (NOW - 5).to_string(),
                ..at_work(&working_screen(""))
            },
        ),
        (
            "it went on",
            at_work(&working_screen("").replace("Thinking", "Writing")),
        ),
    ];
    for (what, look) in looks {
        let mut t = Quiet::new().await;
        t.r.fake.restub(LOOK, Output::ok_with(&look.out()));
        t.minutes(70).await;
        assert!(t.typed().is_empty() && t.cards().is_empty(), "{what}");
    }
}

#[tokio::test]
async fn a_command_that_runs_gets_an_hour() {
    let mut t = Quiet::new().await;
    t.shows(Activity::Active, &working_screen(""), true);
    t.minutes(59).await;
    assert!(t.typed().is_empty());
    t.minutes(2).await;
    assert!(t.typed()[0].starts_with("Nothing has moved here for 60 minutes."));
}

#[tokio::test]
async fn nothing_happens_while_the_emergency_stop_is_on() {
    let mut t = Quiet::new().await;
    t.minutes(19).await;
    t.r.app.stop.set("", t.now).unwrap();
    t.minutes(70).await;
    assert!(t.typed().is_empty() && t.cards().is_empty());
    t.r.app.stop.clear().unwrap();
    t.minutes(19).await;
    assert!(t.typed().is_empty(), "it counts anew");
    t.minutes(2).await;
    assert_eq!(t.typed().len(), 1);
}

#[tokio::test]
async fn without_a_nudge_the_card_comes_and_says_why() {
    let asks = json!([{ "action": "send_to_session", "machine": "hp", "approval": "ask" }]);
    let denies = json!([{ "action": "send_to_session", "machine": "hp", "approval": "deny" }]);
    for (rules, why) in [
        (asks, "your Dispatch rules ask you first"),
        (denies, "your Dispatch rules refuse it"),
    ] {
        let mut t = Quiet::new().await;
        set_rules(&t.r, "allow", rules);
        t.minutes(21).await;
        assert!(t.typed().is_empty(), "{why}");
        let card = t.cards().pop().expect(why);
        assert_eq!(
            (&card["why"], &card["nudged"]),
            (&json!(why), &json!(false))
        );
    }

    let mut t = Quiet::new().await;
    t.set(|checks| checks.nudge = false);
    t.minutes(21).await;
    let card = t.cards().pop().unwrap();
    assert_eq!(
        (&card["why"], &card["nudged"]),
        (&Value::Null, &json!(false))
    );
    assert!(t.typed().is_empty());
    t.minutes(70).await;
    assert_eq!(t.cards().len(), 1);

    let mut t = Quiet::new().await;
    t.works_on(&working_screen("wait, use the other"));
    t.minutes(39).await;
    assert!(
        t.typed().is_empty() && t.cards().is_empty(),
        "it tries again"
    );
    t.minutes(2).await;
    let card = t.cards().pop().unwrap();
    assert_eq!(card["why"], "its input box holds text that was not sent");
    assert_eq!(card["minutes"], 40);
    assert!(t.typed().is_empty());
}

#[tokio::test]
async fn a_nudge_waits_for_another_message_and_for_dispatch() {
    let mut t = Quiet::new().await;
    t.minutes(19).await;
    t.r.app
        .automatic
        .typing(ID, t.now + chrono::Duration::seconds(50))
        .unwrap();
    t.minutes(1).await;
    assert!(
        t.typed().is_empty(),
        "a repair went there ten seconds before"
    );
    t.minutes(1).await;
    assert_eq!(t.typed().len(), 1);

    let mut t = Quiet::new().await;
    t.r.fake.restub(TYPE, Output::ok_with("moved\n"));
    t.minutes(20).await;
    assert!(
        t.events().iter().all(|e| e["nudge"] != true),
        "nothing was typed"
    );
    t.r.fake.restub(TYPE, Output::ok_with(""));
    t.minutes(2).await;
    assert_eq!(t.events().iter().filter(|e| e["nudge"] == true).count(), 1);
}

#[tokio::test]
async fn once_it_moves_its_card_is_over_and_it_can_get_stuck_again() {
    let mut t = Quiet::new().await;
    t.minutes(42).await;
    assert_eq!(t.cards().len(), 1);
    t.works_on(&format!("● Found it.\n{}", working_screen("")));
    t.minutes(1).await;
    assert_eq!(t.cards()[0]["repair"]["text"], "It moves again");
    t.minutes(21).await;
    assert_eq!(
        t.cards().len(),
        2,
        "a person is told again, without a nudge"
    );
    assert_eq!((t.typed().len(), t.rang().len()), (1, 2));

    t.shows(Activity::Idle, &idle_screen(""), false);
    t.minutes(1).await;
    assert_eq!(t.cards()[1]["repair"]["text"], "Its turn has ended");
    t.works_on(&working_screen(""));
    t.minutes(21).await;
    assert_eq!(t.typed().len(), 2, "its next task is a new one");
}

#[tokio::test]
async fn the_card_of_a_session_that_is_gone_is_over() {
    let mut t = Quiet::new().await;
    t.minutes(42).await;
    t.sessions(|snap| snap.sessions.clear());
    t.minutes(1).await;
    assert_eq!(t.cards()[0]["repair"]["text"], "It ended");
}

#[tokio::test]
async fn the_minutes_and_the_phone_follow_the_settings() {
    let mut t = Quiet::new().await;
    t.set(|checks| checks.nudge_minutes = 5);
    let phone = json!({
        "wait_minutes": 2, "agent_waiting": true, "session_ended": true, "machines": true,
        "memory": true, "session_stuck": false,
    });
    let phone = serde_json::from_value(phone).unwrap();
    t.r.app.settings.update_phone(&phone).unwrap();
    t.minutes(6).await;
    assert!(t.typed()[0].starts_with("Nothing has moved here for 5 minutes."));
    t.minutes(6).await;
    assert_eq!((t.cards().len(), t.rang().len()), (1, 0));
}

#[tokio::test]
async fn the_person_can_answer_on_the_card() {
    let mut t = Quiet::new().await;
    t.minutes(42).await;
    let index = t
        .events()
        .iter()
        .position(|e| e["kind"] == "stuck")
        .unwrap();
    let c = cookie(&t.r.app).await;
    set_rules(&t.r, "allow", json!([]));
    let url = format!("/dispatch/conversations/{}/pulls", t.chat);
    let body = json!({ "card": index, "text": "Stop the tests and tell me what hangs." });
    let (status, out) = step_post(&t.r, &c, &url, body).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(
        out["step"]["input"]["text"],
        "Stop the tests and tell me what hangs."
    );
    assert!(t.cards()[0]["sent"]["step"].is_string());
}

#[tokio::test]
async fn the_log_has_the_nudge_and_that_it_did_not_help() {
    let mut t = Quiet::new().await;
    t.round().await;
    t.minutes(20).await;
    let e = one(&t.r, "session.nudged");
    assert_eq!(e.who, Who::Yardbell);
    assert_eq!(
        e.text,
        "Nudged hp-eng-1301 on hp after 20 minutes without any movement"
    );
    assert_eq!(
        (e.session.as_str(), &e.conversation),
        ("hp-eng-1301", &t.chat)
    );

    t.round().await;
    t.minutes(20).await;
    let e = one(&t.r, "session.stuck");
    assert_eq!(
        (e.why.as_str(), e.text.as_str()),
        ("stuck", "hp-eng-1301 on hp has not moved for 20 minutes")
    );
    assert_eq!((e.folder.as_str(), &e.conversation), ("slot2", &t.chat));
}
