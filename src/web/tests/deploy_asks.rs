use super::*;
use crate::deploy_steps::listen::Listen;
use crate::deploy_steps::{Key, List, Origin, Stage, Status, Work};
use chrono::Local;

const HEAD: &str = "abc1230000000000000000000000000000000000";
const PULL: &str = "https://git.example.com/team/app/-/merge_requests/7";
const A: &str = "before: add PAYMENTS_WEBHOOK_SECRET to production";
const B: &str = "after: run `bin/rails orders:backfill` once";
const C: &str = "after: run `bin/rails orders:reindex` once";
const ASKED: &str = "Write \"Deploy steps: none\" when there are none.";

fn asks(r: &Rig, on: bool) {
    let mut cfg = r.app.config().unwrap();
    cfg.deploy_steps.ask_agents = on;
    cfg.save(&r.app.cfg_path).unwrap();
}

fn says(r: &Rig, text: &str) {
    says_as(r, "hp-eng-1301", text);
}

fn says_as(r: &Rig, name: &str, text: &str) {
    let turn = json!({ "hook_event_name": "Stop", "last_assistant_message": text });
    r.fake.restub(
        &format!("turns\"/'{name}.json'"),
        Output::ok_with(&turn.to_string()),
    );
}

fn listed(items: &[&str]) -> String {
    let lines: Vec<String> = items.iter().map(|i| format!("- {i}")).collect();
    format!("Done.\n\nDeploy steps:\n{}", lines.join("\n"))
}

fn shows(r: &Rig, state: &str) {
    let pull = crate::pulls::PullView {
        url: PULL.into(),
        state: state.into(),
        ..merge_request(HEAD)
    };
    let key = (
        "hp".to_string(),
        "/r/slots/slot2".to_string(),
        "eng-1301-inbox".to_string(),
    );
    r.app.state.set_pulls([(key, pull)].into());
}

fn open(r: &Rig) {
    shows(r, "open");
}

fn merged(r: &Rig) -> Vec<List> {
    shows(r, "merged");
    let now = Local::now();
    r.app.deploy_steps.merged(PULL, "", now).unwrap();
    r.app.deploy_steps.take_alerts(now).unwrap()
}

fn head(r: &Rig, sha: &str) {
    r.fake
        .restub("rev-parse HEAD", Output::ok_with(&format!("{sha}\n")));
}

fn pull_key() -> Key {
    Key::Pull { url: PULL.into() }
}

fn own_key() -> Key {
    Key::Session {
        machine: "hp".into(),
        path: "/r/slots/slot2".into(),
        branch: "eng-1301-inbox".into(),
    }
}

fn texts(list: &List) -> Vec<&str> {
    list.steps.iter().map(|s| s.text.as_str()).collect()
}

async fn round(r: &Rig, listen: &mut Listen) -> usize {
    listen.round(&r.app, Local::now()).await
}

#[tokio::test]
async fn new_session_asks_for_deploy_steps_only_when_on() {
    for on in [true, false] {
        let r = rig();
        asks(&r, on);
        r.fake.stub("tmux new", Output::ok_with(""));
        r.fake.stub("yardbell/tasks", Output::ok_with(""));
        let (status, body) = post_session(
            &r,
            r#"{"machine":"hp","folder":"slot2","prompt":"fix the inbox"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(ran(&r, "fix the inbox"));
        assert_eq!(ran(&r, ASKED), on);
        let line = super::activity::one(&r, "session.started");
        assert_eq!(
            line.outside, "fix the inbox",
            "Activity keeps the task as typed"
        );
    }
    let r = rig();
    r.fake.stub("tmux new", Output::ok_with(""));
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    let (status, body) = post_session(
        &r,
        r#"{"machine":"hp","folder":"slot2","prompt":"read the inbox","read_only":true}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(ran(&r, "read the inbox"));
    assert!(!ran(&r, ASKED), "a reviewer writes no code");
}

#[tokio::test]
async fn dispatch_asks_its_sessions_for_deploy_steps_only_when_on() {
    let start = json!({ "machine": "hp", "folder": "slot2", "prompt": "fix the inbox" });
    for on in [true, false] {
        let r = rig();
        asks(&r, on);
        r.fake.stub("tmux new", Output::ok_with("hp-eng-1301\n"));
        r.fake.stub("yardbell/tasks", Output::ok_with(""));
        set_rules(&r, "allow", json!([]));
        let id = dispatch_conversation(&r).await;
        let result = dispatch_tool(&r, Some(&id), "start_session", start.clone()).await;
        assert_eq!(result["isError"], false, "{result}");
        assert!(ran(&r, "fix the inbox"));
        assert_eq!(ran(&r, ASKED), on, "allowed at once");

        let r = rig();
        asks(&r, on);
        let c = cookie(&r.app).await;
        let id = dispatch_conversation(&r).await;
        dispatch_tool(&r, Some(&id), "start_session", start.clone()).await;
        let step = r.app.dispatch.pending(&id).pop().unwrap();
        r.fake.stub("tmux new", Output::ok_with("hp-eng-1301\n"));
        r.fake.stub("yardbell/tasks", Output::ok_with(""));
        let url = format!("/dispatch/conversations/{id}/actions/{step}");
        let (status, done) = step_post(&r, &c, &url, json!({ "decision": "approve" })).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        assert!(ran(&r, "fix the inbox"));
        assert_eq!(ran(&r, ASKED), on, "approved by the person");
    }
}

#[tokio::test]
async fn an_idle_sessions_list_is_read_once_for_each_turn() {
    for on in [true, false] {
        let r = rig();
        asks(&r, on);
        let mut listen = Listen::default();
        says(&r, &listed(&[A, B]));
        assert_eq!(round(&r, &mut listen).await, 1);
        assert_eq!(round(&r, &mut listen).await, 0, "the same turn");
        let list = r.app.deploy_steps.list_of(&own_key()).unwrap();
        assert_eq!(
            texts(&list),
            [
                "add PAYMENTS_WEBHOOK_SECRET to production",
                "run `bin/rails orders:backfill` once"
            ]
        );
        assert_eq!(
            list.steps[0].from,
            Origin::Session {
                machine: "hp".into(),
                name: "hp-eng-1301".into()
            }
        );
        assert_eq!(
            (list.work.ticket.as_str(), list.work.branch.as_str()),
            ("ENG-1301", "eng-1301-inbox")
        );
        says(&r, &listed(&[A, B, C]));
        assert_eq!(round(&r, &mut listen).await, 1, "a new turn");
        let list = r.app.deploy_steps.list_of(&own_key()).unwrap();
        assert_eq!(list.steps.len(), 3);
    }
}

#[tokio::test]
async fn a_ticket_list_joins_the_first_pull_request_of_its_ticket() {
    let r = rig();
    let ticket = Key::Ticket {
        id: "ENG-1301".into(),
    };
    let step = r
        .app
        .deploy_steps
        .add(
            &ticket,
            &Work::default(),
            B,
            None,
            &Origin::You,
            Local::now(),
        )
        .unwrap();
    let mut listen = Listen::default();
    round(&r, &mut listen).await;
    assert!(
        r.app.deploy_steps.list_of(&ticket).is_some(),
        "no pull request yet"
    );
    open(&r);
    round(&r, &mut listen).await;
    assert_eq!(r.app.deploy_steps.list_of(&ticket), None);
    let list = r.app.deploy_steps.list_of(&pull_key()).unwrap();
    assert_eq!(list.steps[0].id, step.id);
    assert_eq!(list.stage(), Stage::Waiting);
    assert_eq!(list.work.repo, "team/app");
    let alerts = merged(&r);
    assert_eq!(alerts.len(), 1);
    assert!(r.app.deploy_steps.list_of(&pull_key()).unwrap().is_due());
}

#[tokio::test]
async fn a_list_stated_after_the_merge_waits_only_when_the_branch_moved() {
    let r = rig();
    let mut listen = Listen::default();
    open(&r);
    says(&r, &listed(&[A]));
    assert_eq!(round(&r, &mut listen).await, 1);
    assert_eq!(merged(&r).len(), 1);

    head(&r, HEAD);
    says(&r, &listed(&[A, B]));
    assert_eq!(round(&r, &mut listen).await, 1);
    let list = r.app.deploy_steps.list_of(&pull_key()).unwrap();
    assert_eq!(
        texts(&list),
        [
            "add PAYMENTS_WEBHOOK_SECRET to production",
            "run `bin/rails orders:backfill` once"
        ]
    );
    assert!(list.is_due());
    let now = Local::now();
    assert!(r.app.deploy_steps.take_alerts(now).unwrap().is_empty());

    head(&r, "f00");
    says(&r, &listed(&[A, B, C]));
    assert_eq!(round(&r, &mut listen).await, 1);
    let waits = r.app.deploy_steps.list_of(&own_key()).unwrap();
    assert_eq!(texts(&waits), ["run `bin/rails orders:reindex` once"]);
    assert_eq!(waits.stage(), Stage::Working);
    let list = r.app.deploy_steps.list_of(&pull_key()).unwrap();
    assert_eq!(list.steps.len(), 2);
    assert!(list.steps.iter().all(|s| s.status == Status::Open));
}

fn with_main_session(r: &Rig, live: bool) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions
        .retain(|s| s.tmux.as_deref() != Some("hp-app3"));
    snap.folder_paths.insert("app3".into(), "/r/app3".into());
    if live {
        snap.sessions.push(crate::snapshot::Session {
            machine: "hp".into(),
            agent: "claude".into(),
            pid: 31,
            cwd: "/r/app3".into(),
            folder: "app3".into(),
            branch: "main".into(),
            ticket: "-".into(),
            tmux: Some("hp-app3".into()),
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
        checked_at: Local::now(),
    });
}

#[tokio::test]
async fn a_session_that_ends_is_read_once_more_and_its_default_branch_list_comes_due() {
    let r = rig();
    let mut listen = Listen::default();
    let main = Key::Session {
        machine: "hp".into(),
        path: "/r/app3".into(),
        branch: "main".into(),
    };
    with_main_session(&r, true);
    says_as(&r, "hp-app3", &listed(&[A]));
    assert_eq!(round(&r, &mut listen).await, 1);
    let list = r.app.deploy_steps.list_of(&main).unwrap();
    assert!(list.work.on_default);
    assert_eq!(list.stage(), Stage::Working);

    with_main_session(&r, false);
    says_as(&r, "hp-app3", &listed(&[A, B]));
    assert_eq!(round(&r, &mut listen).await, 1, "its last words");
    assert_eq!(round(&r, &mut listen).await, 0, "once");
    let list = r.app.deploy_steps.list_of(&main).unwrap();
    assert_eq!(list.steps.len(), 2);
    assert!(!list.session_ended.is_empty());
    assert!(list.is_due());
    assert_eq!(
        r.app.deploy_steps.take_alerts(Local::now()).unwrap().len(),
        1
    );
}

#[tokio::test]
async fn a_session_list_on_a_machine_not_seen_yet_is_not_ended() {
    let r = rig();
    let unseen = Key::Session {
        machine: "pro".into(),
        path: "/r/app".into(),
        branch: "main".into(),
    };
    let ended = Key::Session {
        machine: "hp".into(),
        path: "/r/gone".into(),
        branch: "eng-1302-gone".into(),
    };
    let from = Origin::Session {
        machine: "pro".into(),
        name: "pro-app".into(),
    };
    for key in [&unseen, &ended] {
        r.app
            .deploy_steps
            .add(key, &Work::default(), A, None, &from, Local::now())
            .unwrap();
    }
    let mut listen = Listen::default();
    round(&r, &mut listen).await;
    let list = |key: &Key| r.app.deploy_steps.list_of(key).unwrap();
    assert!(list(&unseen).session_ended.is_empty());
    assert!(!list(&ended).session_ended.is_empty());
}
