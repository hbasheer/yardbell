use super::agent_mode::SLOT;
use super::ai::text;
use super::ai_takes::{said_with, standing, taken_item, taken_ticket};
use super::*;
use crate::ai::takes::Mark;
use crate::journal::Who;
use crate::snapshot::Activity;
use chrono::Local;
use std::sync::{Arc, Mutex};

const WORKTREE: &str = "/r/slots/slot2-worktrees/todo-work";
const ASK: &str = "ask the person with ask_person";

fn clean() -> Output {
    Output::ok_with(&format!(
        "TOP\t{WORKTREE}\nMAIN\t/r/slots/slot2\nLINKED\nBRANCH\ttodo-work\n"
    ))
}

fn with(lines: &str) -> Output {
    Output::ok_with(&format!(
        "TOP\t{WORKTREE}\nMAIN\t/r/slots/slot2\nLINKED\nBRANCH\ttodo-work\n{lines}"
    ))
}

fn shown(r: &Rig, name: &str, activity: Option<Activity>) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions.retain(|s| s.tmux.as_deref() != Some(name));
    if let Some(activity) = activity {
        snap.sessions.push(crate::snapshot::Session {
            machine: "hp".into(),
            agent: "claude".into(),
            pid: 41,
            cwd: WORKTREE.into(),
            folder: "slot2".into(),
            branch: "todo-work".into(),
            ticket: "-".into(),
            tmux: Some(name.into()),
            activity,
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

fn session_of(r: &Rig, key: &str) -> (String, Option<String>) {
    match r.app.taken.marks().get(key) {
        Some(Mark::Took {
            session: Some(session),
            path,
            ..
        }) => (session.split_once(':').unwrap().1.to_string(), path.clone()),
        other => panic!("{key} has no session: {other:?}"),
    }
}

// The AI starts its session in a new worktree, as it does for a To do item or a ticket.
async fn started(r: &Rig, conversation: &str, key: &str) -> String {
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    r.fake.stub(
        "worktree add",
        Output::ok_with(&format!("PATH\t{WORKTREE}\nCREATED\n")),
    );
    r.fake.stub("for-each-ref", Output::ok_with("CUR\tmain\n"));
    let start = json!({
        "machine": "hp", "path": "/r/slots/slot2", "branch": "todo-work",
        "new_branch": true, "base": "main", "prompt": "Fix the inbox",
    });
    let result = dispatch_tool(r, Some(conversation), "start_session", start).await;
    assert_eq!(result["isError"], false, "{result}");
    let (name, path) = session_of(r, key);
    assert_eq!(path.as_deref(), Some(WORKTREE));
    shown(r, &name, Some(Activity::Idle));
    r.fake.stub("kill-session", Output::ok_with(""));
    name
}

async fn an_ai_item(r: &Rig) -> (u64, String, String) {
    let (id, conversation) = taken_item(r).await;
    let name = started(r, &conversation, &format!("ticket:todo:{id}")).await;
    (id, conversation, name)
}

fn done(r: &Rig, id: u64) {
    r.app.todos.done(id, Local::now()).unwrap();
}

async fn stop(r: &Rig, conversation: &str, name: &str) -> Value {
    let stop = json!({ "machine": "hp", "name": name });
    dispatch_tool(r, Some(conversation), "stop_session", stop).await
}

async fn remove(r: &Rig, conversation: &str, path: &str) -> Value {
    let remove = json!({ "machine": "hp", "path": path });
    dispatch_tool(r, Some(conversation), "remove_worktree", remove).await
}

fn refused(result: &Value, why: &str) {
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        text(result).starts_with("Refused, not run:"),
        "{why}: {result}"
    );
    assert!(text(result).contains(why), "{why}: {result}");
}

fn the_ai_did(r: &Rig, tool: &str) -> Vec<crate::journal::Entry> {
    super::activity::logged(r)
        .into_iter()
        .filter(|e| e.what == "ai.acted" && e.tool == tool && e.who == Who::Ai)
        .collect()
}

#[tokio::test]
async fn the_ai_stops_its_own_idle_session_once_its_item_is_done() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    let result = stop(&r, &conversation, &name).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, &format!("kill-session -t '={name}'")));
    let acted = the_ai_did(&r, "stop_session");
    assert_eq!(acted.len(), 1, "{acted:?}");
    assert_eq!(acted[0].session, name);
}

// TODO-5: the AI started the session, the person typed in it, the item was done with no code
// changes. Typing still hands the session over for everything but its clean-up.
#[tokio::test]
async fn the_ai_stops_its_session_the_person_typed_in_once_the_item_is_done() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    let cfg = r.app.config().unwrap();
    r.app.typed_in(&cfg, "hp", &name);
    let send = json!({ "machine": "hp", "name": name, "text": "go on" });
    let sent = dispatch_tool(&r, Some(&conversation), "send_to_session", send).await;
    refused(&sent, "this is the person's");
    r.fake.stub("status --porcelain", clean());
    refused(&stop(&r, &conversation, &name).await, "not marked done");
    done(&r, id);
    let result = stop(&r, &conversation, &name).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, &format!("kill-session -t '={name}'")));
}

#[tokio::test]
async fn the_ai_never_stops_a_session_it_did_not_start_for_its_work() {
    let r = rig();
    let (id, conversation, _) = an_ai_item(&r).await;
    r.app.fenced.mark("hp", SLOT, Local::now()).unwrap();
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    refused(
        &stop(&r, &conversation, SLOT).await,
        "is not the session the AI started for",
    );
    r.app
        .hands
        .mine(&format!("session:hp:{SLOT}"), Local::now())
        .unwrap();
    refused(
        &stop(&r, &conversation, SLOT).await,
        "is not the session the AI started for",
    );
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn the_ai_never_stops_another_conversations_session() {
    let r = rig();
    let (id, _, name) = an_ai_item(&r).await;
    done(&r, id);
    r.fake.stub("status --porcelain", clean());
    let other = r.app.dispatch.ai_conversation(&crate::ai::AiWork {
        key: "ticket:todo:99".into(),
        title: "TODO-99: Something else".into(),
    });
    refused(&stop(&r, &other, &name).await, "no session the AI started");
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn a_plain_dispatch_conversation_stops_as_its_rules_say() {
    let r = rig();
    let plain = dispatch_conversation(&r).await;
    set_rules(&r, "allow", json!([]));
    r.fake.stub("kill-session", Output::ok_with(""));
    let result = stop(&r, &plain, SLOT).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, &format!("kill-session -t '={SLOT}'")));
}

#[tokio::test]
async fn the_ai_asks_before_stopping_a_session_that_works() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    done(&r, id);
    r.fake.stub("status --porcelain", clean());
    for activity in [Activity::Active, Activity::Blocked] {
        shown(&r, &name, Some(activity));
        let result = stop(&r, &conversation, &name).await;
        refused(&result, "is not idle");
        assert!(text(&result).contains(ASK), "{result}");
    }
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn the_ai_does_not_stop_a_session_whose_item_is_open() {
    let r = rig();
    let (_, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    refused(&stop(&r, &conversation, &name).await, "not marked done");
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn the_ai_asks_before_stopping_a_session_with_unsaved_work() {
    let cases = [
        ("DIRTY\t M src/inbox.rs\n", "1 uncommitted change"),
        ("DIRTY\t?? notes.txt\n", "1 uncommitted change"),
        (
            "AHEAD\tabc1234 wip\n",
            "1 commit that no remote or other branch has",
        ),
    ];
    for (lines, loss) in cases {
        let r = rig();
        let (id, conversation, name) = an_ai_item(&r).await;
        done(&r, id);
        r.fake.stub("status --porcelain", with(lines));
        let result = stop(&r, &conversation, &name).await;
        refused(&result, loss);
        assert!(text(&result).contains(ASK), "{result}");
        assert!(!ran(&r, "kill-session"), "{lines}");
    }
}

#[tokio::test]
async fn the_ai_refuses_when_it_cannot_tell() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    done(&r, id);
    r.fake.stub(
        "status --porcelain",
        Output::failed(128, "fatal: not a git repository"),
    );
    refused(&stop(&r, &conversation, &name).await, "cannot tell");
    shown(&r, &name, None);
    refused(
        &stop(&r, &conversation, &name).await,
        "is not running on hp",
    );
    shown(&r, &name, Some(Activity::Idle));
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: false,
        reason: None,
        snapshot: None,
        checked_at: Local::now(),
    });
    refused(&stop(&r, &conversation, &name).await, "hp is not reached");
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn the_ai_removes_its_worktree_after_its_own_stop() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    done(&r, id);
    r.fake.stub("status --porcelain", clean());
    refused(&remove(&r, &conversation, WORKTREE).await, "still runs");
    let stopped = stop(&r, &conversation, &name).await;
    assert_eq!(stopped["isError"], false, "{stopped}");
    shown(&r, &name, None);
    refused(
        &remove(&r, &conversation, "/r/slots/slot2").await,
        "is not the worktree of",
    );
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    let result = remove(&r, &conversation, WORKTREE).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, &format!("git worktree remove '{WORKTREE}'")));
    assert_eq!(the_ai_did(&r, "stop_session").len(), 1);
    assert_eq!(the_ai_did(&r, "remove_worktree").len(), 1);
    let removed: Vec<_> = super::activity::logged(&r)
        .into_iter()
        .filter(|e| e.what == "worktree.removed")
        .collect();
    assert_eq!(removed.len(), 1, "{removed:?}");
}

#[tokio::test]
async fn the_ai_asks_before_removing_a_worktree_with_unsaved_work() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    done(&r, id);
    r.fake.stub("status --porcelain", clean());
    let stopped = stop(&r, &conversation, &name).await;
    assert_eq!(stopped["isError"], false, "{stopped}");
    shown(&r, &name, None);
    r.fake
        .restub("status --porcelain", with("AHEAD\tabc1234 wip\n"));
    let result = remove(&r, &conversation, WORKTREE).await;
    refused(&result, "1 commit that no remote or other branch has");
    assert!(text(&result).contains(ASK), "{result}");
    assert!(!ran(&r, "worktree remove"));
}

#[tokio::test]
async fn the_ai_removes_no_worktree_of_another_conversation_or_unfinished_work() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    shown(&r, &name, None);
    refused(
        &remove(&r, &conversation, WORKTREE).await,
        "not marked done",
    );
    done(&r, id);
    let other = r.app.dispatch.ai_conversation(&crate::ai::AiWork {
        key: "ticket:todo:99".into(),
        title: "TODO-99: Something else".into(),
    });
    refused(
        &remove(&r, &other, WORKTREE).await,
        "no session the AI started",
    );
    assert!(!ran(&r, "worktree remove"));
}

fn done_in_linear(said: &Arc<Mutex<Value>>, kind: &str) {
    let mut ticket = standing("me", "Done");
    ticket["state"]["type"] = json!(kind);
    said.lock().unwrap()["standing"]["u-COM-2"] = ticket;
}

#[tokio::test]
async fn the_ai_stops_its_tickets_session_only_once_linear_says_done() {
    let r = rig();
    let said = said_with(json!([]));
    let conversation = taken_ticket(&r, &said).await;
    let name = started(&r, &conversation, "ticket:COM-2").await;
    r.fake.stub("status --porcelain", clean());
    refused(&stop(&r, &conversation, &name).await, "not done in Linear");
    said.lock().unwrap()["errors"] = json!([{ "message": "rate limited" }]);
    refused(
        &stop(&r, &conversation, &name).await,
        "Linear could not be read",
    );
    said.lock().unwrap()["errors"] = Value::Null;
    done_in_linear(&said, "canceled");
    refused(&stop(&r, &conversation, &name).await, "not done in Linear");
    assert!(!ran(&r, "kill-session"));
    done_in_linear(&said, "completed");
    let result = stop(&r, &conversation, &name).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, &format!("kill-session -t '={name}'")));
}
