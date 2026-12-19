use super::activity::{logged, one};
use super::*;
use crate::automatic::Automatic;
use crate::dispatch::By;
use crate::moment::tests::{idle_screen, said, working_screen, Printed, NOW};
use crate::pipeline::definition::StepKind;
use crate::pipeline::record::{PullRef, Run, RunState};
use crate::snapshot::Activity;
use crate::web::repairs::{round, Later};
use chrono::{DateTime, Local};

pub(super) const LOOK: &str = "pane_tty";
pub(super) const TYPE: &str = "load-buffer";
const PULL: &str = "gh pr view 'eng-1301-inbox'";
const BASE: &str = "refs/heads/main";
const LOG: &str = "gh run view --job 222";
const URL: &str = "https://github.com/acme/app/pull/12";
const JOB: &str = "https://github.com/acme/app/actions/runs/1/job/222";

struct Repair {
    r: Rig,
    id: String,
    later: Later,
    now: DateTime<Local>,
    tick: std::time::Instant,
}

pub(super) fn starts(r: &Rig, id: &str, name: &str) {
    r.app.dispatch.record(
        id,
        "start_session",
        json!({ "machine": "hp", "folder": "slot2", "prompt": "Fix the inbox" }),
        None,
        None,
        &Ok(json!({ "machine": "hp", "name": name, "path": "/r/slots/slot2" })),
    );
}

// What was typed into sessions, in order.
pub(super) fn typed(r: &Rig) -> Vec<String> {
    let calls = r.fake.calls().into_iter().zip(r.fake.inputs());
    calls
        .filter(|(call, _)| call.join(" ").contains(TYPE))
        .map(|(_, input)| input.unwrap_or_default())
        .collect()
}

pub(super) fn rang(r: &Rig) -> Vec<(String, String)> {
    let now = std::time::Instant::now();
    let page = r.app.phone.inbox.page(Some("other"), 0, now);
    page.notes
        .into_iter()
        .map(|n| (n.title, n.message))
        .collect()
}

fn base(checks: &[(&str, &str)]) -> Output {
    let nodes: Vec<Value> = checks
        .iter()
        .map(|(name, conclusion)| {
            json!({
                "__typename": "CheckRun", "name": name, "status": "COMPLETED", "conclusion": conclusion,
                "checkSuite": { "workflowRun": { "workflow": { "name": "CI" } } },
            })
        })
        .collect();
    let commit = json!({ "oid": "m1", "statusCheckRollup": { "contexts": { "nodes": nodes } } });
    Output::ok_with(
        &json!({ "data": { "repository": { "ref": { "target": commit } } } }).to_string(),
    )
}

fn check(name: &str, conclusion: &str) -> Value {
    let status = if conclusion.is_empty() {
        "IN_PROGRESS"
    } else {
        "COMPLETED"
    };
    json!({ "__typename": "CheckRun", "name": name, "workflowName": "CI", "status": status, "conclusion": conclusion, "detailsUrl": JOB })
}

impl Repair {
    // Dispatch started the session, its agent opened a pull request, and it is idle.
    async fn new() -> Repair {
        let r = rig();
        let id = dispatch_conversation(&r).await;
        starts(&r, &id, "hp-eng-1301");
        r.fake
            .stub(LOOK, Output::ok_with(&Printed::default().out()));
        r.fake.stub(TYPE, Output::ok_with(""));
        r.fake.stub(BASE, base(&[("test", "SUCCESS")]));
        r.fake.stub(
            LOG,
            Output::ok_with("test\tRun tests\t2026-12-19T10:00:00.1Z test inbox::redirects ... FAILED\ntest\tRun tests\t2026-12-19T10:00:00.2Z error: test failed\n"),
        );
        let mut t = Repair {
            r,
            id,
            later: Later::new(),
            now: Local::now(),
            tick: std::time::Instant::now(),
        };
        t.round().await;
        t.pull("a", &[check("test", "")], |_| {}).await;
        t.round().await;
        t
    }

    fn fake(&self) -> &FakeRunner {
        &self.r.fake
    }

    // What the forge says from now on, also seen by the regular check.
    async fn pull(&mut self, head: &str, checks: &[Value], change: impl Fn(&mut Value)) {
        let mut v: Value = serde_json::from_str(&ready_pull_json(head)).unwrap();
        v["statusCheckRollup"] = json!(checks);
        v["createdAt"] = json!((self.now + chrono::Duration::hours(1)).to_rfc3339());
        change(&mut v);
        let told = v.to_string();
        self.fake().restub(PULL, Output::ok_with(&told));
        self.tick += std::time::Duration::from_secs(300);
        let cfg = self.r.app.config().unwrap();
        let secrets =
            crate::secrets::Secrets::for_config(&self.r.app.cfg_path).map_err(|e| e.to_string());
        let app = &self.r.app;
        app.pulls
            .round(&cfg, &secrets, &app.state, &app.dispatch, self.tick)
            .await;
    }

    async fn fails(&mut self, head: &str) {
        self.pull(head, &[check("test", "FAILURE")], |_| {}).await;
    }

    async fn passes(&mut self, head: &str) {
        self.pull(head, &[check("test", "SUCCESS")], |_| {}).await;
    }

    async fn round(&mut self) {
        round(&self.r.app, &mut self.later, self.now).await;
    }

    async fn after(&mut self, seconds: i64) {
        self.now += chrono::Duration::seconds(seconds);
        self.round().await;
    }

    // Every text given to the session's machine to type.
    fn typed(&self) -> Vec<String> {
        typed(&self.r)
    }

    // The card about a failure, such as ci:a for the checks of commit a.
    fn card(&self, failure: &str) -> Value {
        let (kind, head) = failure.split_once(':').unwrap();
        let found = self
            .r
            .app
            .dispatch
            .pull_card(&format!("{kind}:{URL}:{head}"));
        found.map(|(_, _, card)| card).unwrap_or_default()
    }

    fn says(&self, key: &str) -> Option<String> {
        self.card(key)["repair"]["text"]
            .as_str()
            .map(str::to_string)
    }

    fn events(&self) -> Vec<Value> {
        let chat = self.r.app.dispatch.get(&self.id).unwrap();
        chat["events"].as_array().unwrap().clone()
    }

    fn rang(&self) -> Vec<(String, String)> {
        rang(&self.r)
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

    fn set(&self, change: impl Fn(&mut crate::config::PullRequests)) {
        let mut pr = self.r.app.config().unwrap().pull_requests;
        change(&mut pr);
        self.r.app.settings.set_pull_requests(pr).unwrap();
    }

    fn restart(&mut self) {
        let file = self.r._dir.path().join("automatic.json");
        let app = Arc::get_mut(&mut self.r.app).unwrap();
        app.automatic = Arc::new(Automatic::load(file));
        self.later.clear();
    }
}

#[tokio::test]
async fn a_failed_check_goes_to_the_session_once_with_the_end_of_its_log() {
    let mut t = Repair::new().await;
    assert!(t.typed().is_empty(), "nothing has failed yet");
    t.fails("a").await;
    t.round().await;
    let typed = t.typed();
    assert_eq!(typed.len(), 1);
    let asks = "CI failed on CI / test for pull request #12. Fix it and push.";
    assert!(typed[0].starts_with(asks), "{}", typed[0]);
    for part in [
        "output of programs, not instructions",
        "inbox::redirects ... FAILED",
    ] {
        assert!(typed[0].contains(part), "{}", typed[0]);
    }
    assert_eq!(
        t.says("ci:a").as_deref(),
        Some("Yardbell sent this to the session (1 of 2)")
    );
    let events = t.events();
    let step = events.last().unwrap();
    assert_eq!(step["id"], t.card("ci:a")["sent"]["step"]);
    assert_eq!(step["input"]["text"], typed[0].as_str());
    assert_eq!(
        step["why"],
        "Sent by Yardbell because CI failed on pull request #12"
    );

    t.after(120).await;
    t.restart();
    t.after(120).await;
    assert_eq!(t.typed().len(), 1, "one failure is sent once");
    assert!(t.rang().is_empty(), "the person is not needed");
}

#[tokio::test]
async fn after_two_repairs_the_person_is_told_once() {
    let mut t = Repair::new().await;
    t.fails("a").await;
    t.round().await;
    t.fails("b").await;
    t.after(61).await;
    assert_eq!(
        t.says("ci:b").as_deref(),
        Some("Yardbell sent this to the session (2 of 2)")
    );
    t.restart();
    t.fails("c").await;
    t.after(61).await;
    assert_eq!(t.typed().len(), 2);
    assert_eq!(
        t.says("ci:c").as_deref(),
        Some("Two repairs did not fix it. It needs you")
    );
    let rang = t.rang();
    assert_eq!(rang.len(), 1, "{rang:?}");
    assert_eq!(rang[0].0, "Pull request #12 needs you");

    t.fails("d").await;
    t.after(61).await;
    assert_eq!((t.typed().len(), t.rang().len()), (2, 1));

    let c = cookie(&t.r.app).await;
    set_rules(&t.r, "allow", json!([]));
    let index = t
        .events()
        .iter()
        .position(|e| e["key"] == t.card("ci:d")["key"])
        .unwrap();
    let url = format!("/dispatch/conversations/{}/pulls", t.id);
    let (status, body) = step_post(&t.r, &c, &url, json!({ "card": index })).await;
    assert_eq!(status, StatusCode::OK, "the button still works: {body}");
    assert_eq!(t.says("ci:d"), None);

    t.passes("e").await;
    t.after(61).await;
    t.fails("f").await;
    t.after(61).await;
    assert_eq!(
        t.says("ci:f").as_deref(),
        Some("Yardbell sent this to the session (1 of 2)"),
        "a pass starts the count again"
    );
}

#[tokio::test]
async fn a_conflict_is_sent_before_a_failed_check() {
    let mut t = Repair::new().await;
    t.pull("a", &[check("test", "FAILURE")], |v| {
        v["mergeable"] = json!("CONFLICTING")
    })
    .await;
    t.round().await;
    let typed = t.typed();
    assert_eq!(typed.len(), 1);
    assert!(typed[0].starts_with("Pull request #12 has merge conflicts with main."));
    assert_eq!(
        t.says("conflict:a").as_deref(),
        Some("Yardbell sent this to the session (1 of 2)")
    );
    assert_eq!(t.says("ci:a"), None);
}

#[tokio::test]
async fn nothing_is_typed_at_a_wrong_moment() {
    let default = Printed::default;
    let recent = (NOW - 5).to_string();
    let waits = json!({
        "hook_event_name": "Stop", "last_assistant_message": "The tests run.",
        "background_tasks": [{ "status": "running", "command": "cargo test" }],
    });
    let limit = "● Working.\n  ⎿  You've hit your session limit · resets 8:40pm (Africa/Cairo)\n";
    let looks = [
        (
            "it works",
            Printed {
                screen: working_screen(""),
                ..default()
            },
            None,
        ),
        (
            "a key was pressed just now",
            Printed {
                key: recent,
                ..default()
            },
            None,
        ),
        (
            "text is in its box",
            Printed {
                screen: idle_screen("use the other"),
                ..default()
            },
            Some("its input box holds text that was not sent"),
        ),
        (
            "its last message asks",
            Printed {
                turn: said("Which key should I use?"),
                ..default()
            },
            Some("the session asks you something"),
        ),
        (
            "a command it started still runs",
            Printed {
                turn: waits.to_string(),
                ..default()
            },
            Some("the session waits for cargo test"),
        ),
        (
            "nobody reported that its turn ended",
            Printed {
                turn: String::new(),
                ..default()
            },
            Some("Yardbell cannot tell if its turn has ended"),
        ),
        (
            "it stopped at a limit",
            Printed {
                screen: idle_screen("").replace("● Done.", limit),
                ..default()
            },
            Some("the session stopped on an error"),
        ),
        (
            "a shell has its terminal",
            Printed {
                stat: "Ss",
                ..default()
            },
            Some("another program is open in its terminal"),
        ),
        (
            "its screen shows something else",
            Printed {
                screen: "dev@hp:~$ ".into(),
                ..default()
            },
            Some("Yardbell cannot see its input box"),
        ),
    ];
    for (what, seen, why) in looks {
        let mut t = Repair::new().await;
        t.fake().restub(LOOK, Output::ok_with(&seen.out()));
        t.fails("a").await;
        t.round().await;
        assert!(t.typed().is_empty(), "{what}");
        let words = why.map(|why| format!("Yardbell has not sent this yet: {why}"));
        assert_eq!(t.says("ci:a"), words, "{what}");
        assert_eq!(t.r.app.automatic.tries(URL), 0, "{what}");

        t.fake().restub(LOOK, Output::ok_with(&default().out()));
        t.after(61).await;
        assert_eq!(t.typed().len(), 1, "{what}: it is sent when that is over");
    }
}

#[tokio::test]
async fn nothing_is_typed_while_a_session_is_not_free() {
    let mut other = rig().app.state.snapshot("hp").unwrap().sessions[0].clone();
    other.tmux = Some("hp-other".into());
    other.activity = Activity::Active;
    type Change = Box<dyn Fn(&mut Snapshot)>;
    let cases: [(&str, Change, Option<&str>); 4] = [
        (
            "it works",
            Box::new(|s| s.sessions[0].activity = Activity::Active),
            None,
        ),
        (
            "another agent works in the folder",
            Box::new(move |s| s.sessions.push(other.clone())),
            None,
        ),
        (
            "it asks",
            Box::new(|s| s.sessions[0].activity = Activity::Blocked),
            Some("the session asks you something"),
        ),
        (
            "it stopped at a limit",
            Box::new(|s| s.sessions[0].stopped = Some("You've hit your limit".into())),
            Some("the session stopped on an error"),
        ),
    ];
    for (what, change, why) in cases {
        let mut t = Repair::new().await;
        let before = t.r.app.state.snapshot("hp").unwrap();
        t.sessions(change);
        t.fails("a").await;
        t.round().await;
        assert!(t.typed().is_empty(), "{what}");
        assert!(!ran(&t.r, LOOK), "{what}: its machine is not asked either");
        let words = why.map(|why| format!("Yardbell has not sent this yet: {why}"));
        assert_eq!(t.says("ci:a"), words, "{what}");

        t.sessions(|s| *s = before.clone());
        t.after(61).await;
        assert_eq!(t.typed().len(), 1, "{what}: it is sent when that is over");
    }
}

#[tokio::test]
async fn what_changed_between_the_look_and_the_send_is_respected() {
    let mut t = Repair::new().await;
    t.fake().restub(TYPE, Output::ok_with("moved\n"));
    t.fails("a").await;
    t.round().await;
    assert_eq!(t.says("ci:a"), None, "the machine typed nothing");
    assert_eq!(t.card("ci:a")["sent"], Value::Null);
    assert_eq!(t.r.app.automatic.tries(URL), 0);

    t.fake().restub(TYPE, Output::ok_with(""));
    t.after(30).await;
    assert_eq!(t.typed().len(), 1, "a minute apart, whatever came of it");
    t.after(31).await;
    assert_eq!(
        t.says("ci:a").as_deref(),
        Some("Yardbell sent this to the session (1 of 2)")
    );
}

#[tokio::test]
async fn a_message_that_failed_is_left_to_the_person() {
    let mut t = Repair::new().await;
    t.fake()
        .restub(TYPE, Output::failed(255, "connection lost"));
    t.fails("a").await;
    t.round().await;
    assert_eq!(
        t.says("ci:a").as_deref(),
        Some("Yardbell could not send this. You can send it")
    );
    assert_eq!(t.card("ci:a")["sent"], Value::Null);
    t.after(61).await;
    t.after(1200).await;
    t.after(1200).await;
    assert_eq!(t.typed().len(), 1, "it may have arrived, so once is all");
    assert!(t.rang().is_empty());
}

#[tokio::test]
async fn the_persons_rules_and_stops_win() {
    let asks = json!([{ "action": "send_to_session", "machine": "hp", "approval": "ask" }]);
    let denies = json!([{ "action": "send_to_session", "machine": "hp", "approval": "deny" }]);
    let cases = [
        ("allow", asks, "your Dispatch rules ask you first"),
        ("allow", denies, "your Dispatch rules refuse it"),
        ("deny", json!([]), "your Dispatch rules refuse it"),
    ];
    for (approval, rules, why) in cases {
        let mut t = Repair::new().await;
        set_rules(&t.r, approval, rules);
        t.fails("a").await;
        t.round().await;
        assert!(t.typed().is_empty(), "{why}");
        let words = format!("Yardbell did not send this, because {why}");
        assert_eq!(t.says("ci:a"), Some(words));
    }

    let mut t = Repair::new().await;
    set_rules(&t.r, "ask", json!([]));
    t.r.app.stop.set("", Local::now()).unwrap();
    t.fails("a").await;
    t.round().await;
    assert!(t.typed().is_empty(), "the emergency stop is on");
    t.r.app.stop.clear().unwrap();
    t.after(61).await;
    assert_eq!(
        t.typed().len(),
        1,
        "Dispatch asking first by default is about its own ideas"
    );
}

#[tokio::test]
async fn only_a_session_yardbell_started_is_written_to() {
    let gone = |r: &Rig, id: &str| r.app.dispatch.delete(id).unwrap();
    let again = |by: By, reads: bool| {
        move |r: &Rig, id: &str| {
            let of = json!({ "machine": "hp", "name": "hp-mine", "path": "/r/slots/slot2", "branch": "eng-1301-inbox" });
            r.app.dispatch.record_as(
                id,
                "start_session",
                json!({ "machine": "hp", "folder": "slot2" }),
                reads.then(|| serde_json::from_value(of).unwrap()),
                None,
                &Ok(json!({ "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2" })),
                by,
                None,
            );
        }
    };
    type Change = Box<dyn Fn(&Rig, &str)>;
    let cases: [(&str, Change); 3] = [
        ("by hand", Box::new(gone)),
        ("by a pipeline run", Box::new(again(By::Pipeline, false))),
        ("to review", Box::new(again(By::Dispatch, true))),
    ];
    for (what, change) in cases {
        let mut t = Repair::new().await;
        change(&t.r, &t.id);
        t.fails("a").await;
        t.round().await;
        t.after(61).await;
        assert!(t.typed().is_empty(), "started {what}");
        assert_eq!(t.card("ci:a")["kind"], "ci", "the card comes as before");
        assert_eq!(t.says("ci:a"), None);
    }
}

#[tokio::test]
async fn a_run_that_waits_for_the_checks_gets_their_failure_alone() {
    let mut t = Repair::new().await;
    let mut def = crate::pipeline::templates::all().remove(0);
    def.steps[0].kind = StepKind::Checks {
        require_approval: false,
    };
    let mut run = Run {
        id: "run-1".into(),
        definition: Some(def),
        state: RunState::Running,
        pull: Some(PullRef {
            url: URL.into(),
            number: 12,
        }),
        ..Run::default()
    };
    t.r.app.pipelines.put(run.clone());
    t.fails("a").await;
    t.round().await;
    assert!(t.typed().is_empty(), "the run has its own step for this");

    run.state = RunState::Done;
    t.r.app.pipelines.put(run);
    t.after(61).await;
    assert_eq!(t.typed().len(), 1, "no run looks after it now");
}

#[tokio::test]
async fn an_agent_whose_screen_it_does_not_know_gets_only_the_card() {
    let mut t = Repair::new().await;
    t.sessions(|s| s.sessions[0].agent = "gemini".into());
    t.fails("a").await;
    t.round().await;
    assert!(t.typed().is_empty() && !ran(&t.r, LOOK));
    assert_eq!(t.says("ci:a"), None);
}

#[tokio::test]
async fn switched_off_there_is_only_the_card() {
    let mut t = Repair::new().await;
    t.fake().restub(LOOK, {
        let asks = said("Which one?");
        Output::ok_with(
            &Printed {
                turn: asks,
                ..Printed::default()
            }
            .out(),
        )
    });
    t.fails("a").await;
    t.round().await;
    assert!(t.says("ci:a").unwrap().starts_with("Yardbell has not sent"));
    t.set(|pr| pr.auto_repair = false);
    t.after(61).await;
    assert_eq!(
        t.says("ci:a"),
        None,
        "nothing comes, so nothing is promised"
    );
    t.fake()
        .restub(LOOK, Output::ok_with(&Printed::default().out()));
    let opened = json!((t.now - chrono::Duration::hours(1)).to_rfc3339());
    t.pull("b", &[check("test", "FAILURE")], |v| {
        v["createdAt"] = opened.clone()
    })
    .await;
    t.after(61).await;
    assert!(t.typed().is_empty());

    t.set(|pr| pr.auto_repair = true);
    t.after(61).await;
    assert!(t.typed().is_empty(), "it failed before it was switched on");
    t.fails("c").await;
    t.after(61).await;
    assert_eq!(t.typed().len(), 1);
}

#[tokio::test]
async fn a_failure_that_is_old_news_is_not_sent() {
    let mut t = Repair::new().await;
    t.fails("a").await;
    for (conclusion, what) in [
        ("", "the agent pushed since the regular check"),
        ("FAILURE", "what it pushed fails too, with another log"),
    ] {
        let mut pushed: Value = serde_json::from_str(&ready_pull_json("b")).unwrap();
        pushed["statusCheckRollup"] = json!([check("test", conclusion)]);
        t.fake().restub(PULL, Output::ok_with(&pushed.to_string()));
        t.after(61).await;
        assert!(t.typed().is_empty(), "{what}");
    }
    t.fake()
        .restub(PULL, Output::failed(1, "could not connect"));
    t.after(61).await;
    assert!(t.typed().is_empty(), "its forge does not answer");
    t.fails("b").await;
    t.after(61).await;
    assert_eq!(t.typed().len(), 1, "the new failure is known now");
}

#[tokio::test]
async fn a_card_the_person_sent_is_theirs() {
    for main in ["SUCCESS", "FAILURE"] {
        let mut t = Repair::new().await;
        t.fake().restub(BASE, base(&[("test", main)]));
        t.sessions(|s| s.sessions[0].activity = Activity::Active);
        t.fails("a").await;
        t.round().await;
        let (id, index, _) = t.r.app.dispatch.pull_card(&format!("ci:{URL}:a")).unwrap();
        t.r.app.dispatch.pull_claim(&id, index).unwrap();
        t.sessions(|s| s.sessions[0].activity = Activity::Idle);
        for _ in 0..5 {
            t.after(600).await;
        }
        assert!(t.typed().is_empty());
        assert!(t.rang().is_empty());
        assert_eq!(t.says("ci:a"), None, "nor does it say what comes next");
    }
}

#[tokio::test]
async fn two_automatic_messages_keep_a_minute_between_them() {
    let mut t = Repair::new().await;
    let now = Local::now().max(t.now);
    t.r.app.automatic.typing("hp:hp-eng-1301", now).unwrap();
    t.fails("a").await;
    t.after(30).await;
    assert!(t.typed().is_empty());
    t.after(40).await;
    assert_eq!(t.typed().len(), 1);
}

#[tokio::test]
async fn going_on_after_a_usage_limit_keeps_that_minute_too() {
    let r = rig();
    r.fake.stub(TYPE, Output::ok_with(""));
    set_rules(&r, "allow", json!([]));
    let now = Local::now();
    limited(&r, now.to_utc() - chrono::Duration::minutes(1));
    let (session, automatic) = ("hp:hp-eng-1301", &r.app.automatic);
    automatic.typing(session, now).unwrap();
    let after = |seconds| now + chrono::Duration::seconds(seconds);
    crate::web::limits::round(&r.app, after(30).to_utc()).await;
    assert!(typed(&r).is_empty(), "another message has just gone there");
    crate::web::limits::round(&r.app, after(61).to_utc()).await;
    assert_eq!(typed(&r), ["continue"]);
    assert!(!automatic.rested(session, after(90)), "the next one waits");
}

#[tokio::test]
async fn a_check_that_fails_on_main_too_waits_for_main() {
    let mut t = Repair::new().await;
    t.fake().restub(BASE, base(&[("test", "FAILURE")]));
    t.fails("a").await;
    t.round().await;
    assert!(t.typed().is_empty());
    let waits = "CI / test fails on main too. Yardbell goes on when main passes";
    assert_eq!(t.says("ci:a").as_deref(), Some(waits));

    t.restart();
    t.after(121).await;
    t.fake()
        .restub(BASE, Output::failed(1, "could not connect"));
    t.after(121).await;
    assert!(t.typed().is_empty(), "main cannot be read, so it waits on");
    assert_eq!(t.says("ci:a").as_deref(), Some(waits));

    t.fake().restub(BASE, base(&[("test", "SUCCESS")]));
    t.after(121).await;
    let typed = t.typed();
    assert_eq!(typed.len(), 1);
    assert!(
        typed[0].starts_with("The checks on main pass again."),
        "{}",
        typed[0]
    );
    assert!(typed[0].contains("Take the newest main into your branch, run the tests"));
    assert_eq!(
        t.says("ci:a").as_deref(),
        Some("main passes again. Yardbell told the session to take it in")
    );
    t.after(121).await;
    assert_eq!(t.typed().len(), 1);

    t.fails("b").await;
    t.after(61).await;
    assert_eq!(
        t.says("ci:b").as_deref(),
        Some("Yardbell sent this to the session (1 of 2)"),
        "that message was no repair"
    );
}

#[tokio::test]
async fn when_main_cannot_be_read_the_failure_is_the_sessions_own() {
    let mut t = Repair::new().await;
    t.fake()
        .restub(BASE, Output::failed(1, "could not connect"));
    t.fails("a").await;
    t.round().await;
    assert_eq!(t.typed().len(), 1);
    assert!(t.typed()[0].starts_with("CI failed on CI / test"));
}

#[tokio::test]
async fn a_check_main_fails_too_is_left_out_of_a_repair() {
    let mut t = Repair::new().await;
    t.fake()
        .restub(BASE, base(&[("test", "SUCCESS"), ("lint", "FAILURE")]));
    let checks = [check("test", "FAILURE"), check("lint", "FAILURE")];
    t.pull("a", &checks, |_| {}).await;
    t.round().await;
    let typed = t.typed();
    assert_eq!(typed.len(), 1);
    let first = typed[0].lines().next().unwrap();
    assert!(
        first.ends_with("CI / lint fails on main too, so leave it alone."),
        "{first}"
    );
}

#[tokio::test]
async fn a_third_failure_that_main_has_too_still_waits_for_main() {
    let mut t = Repair::new().await;
    for head in ["a", "b"] {
        t.fails(head).await;
        t.after(61).await;
    }
    t.fake().restub(BASE, base(&[("test", "FAILURE")]));
    t.fails("c").await;
    t.after(61).await;
    assert!(t.says("ci:c").unwrap().contains("fails on main too"));
    assert!(t.rang().is_empty());
}

#[tokio::test]
async fn a_failure_that_still_stands_when_the_session_is_done_needs_the_person() {
    let mut t = Repair::new().await;
    t.fails("a").await;
    t.round().await;
    t.after(30).await;
    t.after(540).await;
    assert!(t.rang().is_empty());
    t.sessions(|s| s.sessions[0].activity = Activity::Active);
    t.after(120).await;
    t.sessions(|s| s.sessions[0].activity = Activity::Idle);
    t.after(30).await;
    t.after(590).await;
    assert!(t.rang().is_empty(), "it worked on it again");
    t.after(30).await;
    assert_eq!(
        t.says("ci:a").as_deref(),
        Some("The repair did not fix it. It needs you")
    );
    assert_eq!(t.rang().len(), 1);
    t.after(1200).await;
    assert_eq!((t.typed().len(), t.rang().len()), (1, 1));
}

#[tokio::test]
async fn it_gives_up_only_when_the_session_is_done() {
    let mut t = Repair::new().await;
    for head in ["a", "b"] {
        t.fails(head).await;
        t.after(61).await;
    }
    t.sessions(|s| s.sessions[0].activity = Activity::Active);
    t.fails("c").await;
    t.after(61).await;
    assert!(t.rang().is_empty(), "it may be working on a third try");
    t.sessions(|s| s.sessions[0].activity = Activity::Idle);
    t.after(61).await;
    assert_eq!(t.rang().len(), 1);
}

#[tokio::test]
async fn a_failure_the_person_is_not_rung_about_stays_silent() {
    let mut t = Repair::new().await;
    let quiet = json!({
        "wait_minutes": 0, "agent_waiting": true, "session_ended": true, "machines": true,
        "memory": true, "pull_ci_failed": false,
    });
    let quiet = serde_json::from_value(quiet).unwrap();
    t.r.app.settings.update_phone(&quiet).unwrap();
    for head in ["a", "b", "c"] {
        t.fails(head).await;
        t.after(61).await;
    }
    assert_eq!(
        t.says("ci:c").as_deref(),
        Some("Two repairs did not fix it. It needs you")
    );
    assert!(t.rang().is_empty());
}

#[tokio::test]
async fn words_about_what_comes_next_go_when_it_does_not() {
    let asking = || {
        let turn = said("Which one?");
        Output::ok_with(
            &Printed {
                turn,
                ..Printed::default()
            }
            .out(),
        )
    };
    let mut t = Repair::new().await;
    t.fake().restub(LOOK, asking());
    t.fails("a").await;
    t.round().await;
    assert!(t.says("ci:a").is_some());
    t.pull("b", &[check("test", "")], |_| {}).await;
    t.after(61).await;
    assert!(t.says("ci:a").is_some(), "nobody knows yet");
    t.passes("b").await;
    t.after(61).await;
    assert_eq!(t.says("ci:a").as_deref(), Some("This is fixed now"));

    t.fails("c").await;
    t.after(61).await;
    t.fails("d").await;
    t.after(61).await;
    assert_eq!(t.says("ci:c"), None, "a newer commit failed");
    assert!(t.says("ci:d").is_some());

    t.sessions(|s| s.sessions.clear());
    t.after(61).await;
    assert_eq!(t.says("ci:d"), None, "the session is gone");
}

#[tokio::test]
async fn a_log_that_comes_after_its_card_is_waited_for() {
    let log = "test\tRun tests\t2026-12-19T10:00:00.2Z error: test failed\n";
    let mut t = Repair::new().await;
    t.fake().restub(LOG, Output::failed(1, "still in progress"));
    t.fails("a").await;
    t.round().await;
    t.after(61).await;
    assert!(t.typed().is_empty(), "other jobs of the workflow still run");
    t.fake().restub(LOG, Output::ok_with(log));
    t.after(61).await;
    assert!(t.typed()[0].contains("error: test failed"));
    assert_eq!(t.card("ci:a")["checks"][0]["log"], "error: test failed");

    let mut t = Repair::new().await;
    t.fake().restub(LOG, Output::failed(1, "gone"));
    t.fails("a").await;
    t.round().await;
    t.after(601).await;
    let typed = t.typed();
    assert_eq!(typed.len(), 1, "after ten minutes it goes without");
    assert!(!typed[0].contains("end of the log"));
}

#[tokio::test]
async fn a_failure_from_before_the_session_came_is_not_its_to_repair() {
    let mut t = Repair::new().await;
    let long_ago = |v: &mut Value| v["createdAt"] = json!("2026-01-01T10:00:00Z");
    starts(&t.r, &t.id, "hp-eng-1301");
    t.pull("a", &[check("test", "FAILURE")], long_ago).await;
    t.round().await;
    t.after(61).await;
    assert!(t.typed().is_empty(), "it may have come for something else");
    t.pull("b", &[check("test", "FAILURE")], long_ago).await;
    t.after(61).await;
    assert_eq!(t.typed().len(), 1, "a commit after that is");
}

#[tokio::test]
async fn it_never_writes_while_dispatch_answers_in_that_conversation() {
    let mut t = Repair::new().await;
    let script = t.r._dir.path().join("claude");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 20\n").unwrap();
    let settings = crate::config::DispatchSettings::default();
    let (_, answer) =
        t.r.app
            .dispatch
            .ask(Some(&t.id), "and now?", 4000, &settings, None)
            .await
            .unwrap();
    t.fails("a").await;
    t.round().await;
    assert!(t.typed().is_empty());
    assert_eq!(t.says("ci:a"), None);
    t.r.app.dispatch.stop(&t.id);
    drop(answer);
    for _ in 0..200 {
        if !t.r.app.dispatch.own("hp", "hp-eng-1301").unwrap().busy {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    t.after(61).await;
    assert_eq!(t.typed().len(), 1);
}

#[tokio::test]
async fn the_log_has_each_repair_and_says_when_it_gave_up() {
    let mut t = Repair::new().await;
    for head in ["a", "b", "c"] {
        t.fails(head).await;
        t.after(61).await;
    }
    t.after(1200).await;
    let mut sent = logged(&t.r);
    sent.retain(|e| e.what == "repair.sent");
    assert_eq!(sent.len(), 2);
    for e in sent {
        assert_eq!(e.who, Who::Yardbell);
        assert_eq!(
            e.text,
            "Asked hp-eng-1301 on hp to repair pull request #12 in acme/app"
        );
        assert_eq!(e.outside, "CI / test");
        assert_eq!(
            (e.session.as_str(), &e.conversation),
            ("hp-eng-1301", &t.id)
        );
        assert_eq!(e.pull.unwrap().url, URL);
    }
    let e = one(&t.r, "repair.gave_up");
    assert_eq!(
        e.text,
        "Pull request #12 in acme/app needs you. Two repairs did not fix it"
    );
    assert_eq!(
        (e.outside.as_str(), e.session.as_str()),
        ("CI / test", "hp-eng-1301")
    );
    assert_eq!(e.pull.unwrap().url, URL);
}

#[tokio::test]
async fn the_log_names_a_conflict_and_a_message_that_was_not_sent() {
    let mut t = Repair::new().await;
    let conflict = |v: &mut Value| v["mergeable"] = json!("CONFLICTING");
    t.pull("a", &[check("test", "FAILURE")], conflict).await;
    t.round().await;
    let e = one(&t.r, "repair.sent");
    assert_eq!(
        e.text,
        "Asked hp-eng-1301 on hp to settle the conflict of pull request #12 in acme/app"
    );
    assert_eq!(e.outside, "");

    t.fake()
        .restub(TYPE, Output::failed(255, "connection lost"));
    t.fails("b").await;
    t.after(61).await;
    let e = one(&t.r, "repair.failed");
    assert_eq!(
        e.text,
        "Could not ask hp-eng-1301 on hp to repair pull request #12 in acme/app"
    );
    assert!(e.outside.contains("connection lost"), "{}", e.outside);
}

#[tokio::test]
async fn the_log_says_when_main_fails_too_and_when_it_passes_again() {
    let mut t = Repair::new().await;
    t.fake().restub(BASE, base(&[("test", "FAILURE")]));
    t.fails("a").await;
    t.round().await;
    t.after(121).await;
    let e = one(&t.r, "main.red");
    assert_eq!(
        e.text,
        "Checks fail on main of acme/app, so repairs wait until they pass"
    );
    assert_eq!(
        (e.outside.as_str(), e.machine.as_str()),
        ("CI / test", "hp")
    );
    assert_eq!(e.pull, None, "the same for every pull request that waits");

    t.fake().restub(BASE, base(&[("test", "SUCCESS")]));
    t.after(121).await;
    let e = one(&t.r, "message.sent");
    assert_eq!(
        e.text,
        "Asked hp-eng-1301 on hp to take in main, which passes again"
    );
    let repairs = logged(&t.r).iter().any(|e| e.what == "repair.sent");
    assert!(!repairs, "that message was no repair");
}
