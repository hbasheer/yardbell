use super::agent_mode::{with_levels, with_projects, SLOT};
use super::mcp_pipeline::waiting_run;
use super::*;
use crate::agent_mode::Mode;
use crate::ai::answers::{self, Scope};
use crate::ai::wake::Event;
use crate::journal::Who;
use crate::mcp::AI_PROPOSED;
use crate::pipeline::record::{StepState, WaitKind};
use chrono::Local;

const SESSION_KEY: &str = "session:hp:hp-eng-1301";

pub(super) fn text(result: &serde_json::Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

pub(super) fn ai_everywhere(r: &Rig) {
    with_levels(r, |am| am.everywhere = Mode::Ai);
    let now = Local::now();
    r.app.hands.hand_to_ai(SESSION_KEY, "", now).unwrap();
    r.app.fenced.mark("hp", SLOT, now).unwrap();
}

pub(super) fn agents_merge(r: &Rig, on: bool) {
    let yml = r._dir.path().join("yardbell.yml");
    let mut cfg = Config::load(&yml).unwrap();
    cfg.pull_requests.agents_merge = on;
    cfg.save(&yml).unwrap();
}

pub(super) fn ai_conversation_for(r: &Rig, key: &str) -> String {
    r.app.dispatch.ai_conversation(&crate::ai::AiWork {
        key: key.into(),
        title: key.into(),
    })
}

pub(super) fn ai_run(r: &Rig, kind: WaitKind) -> String {
    let id = waiting_run(r, kind, "");
    let mut run = r.app.pipelines.run(&id).unwrap();
    run.steps.insert(
        "implement".into(),
        StepState {
            session: SLOT.into(),
            machine: "hp".into(),
            path: "/r/slots/slot2".into(),
            ..StepState::default()
        },
    );
    r.app.pipelines.put(run);
    id
}

fn send() -> serde_json::Value {
    json!({ "machine": "hp", "name": SLOT, "text": "go on" })
}

#[tokio::test]
async fn the_ai_never_merges_even_when_agents_may() {
    let r = rig();
    ai_everywhere(&r);
    set_rules(&r, "allow", json!([]));
    agents_merge(&r, true);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(
        &r,
        Some(&id),
        "merge_pull",
        json!({ "machine": "hp", "name": SLOT }),
    )
    .await;
    assert!(
        text(&result).starts_with("Refused, not run: only the person merges"),
        "{result}"
    );
    assert_eq!(result["isError"], true);
    assert!(r.app.dispatch.pending(&id).is_empty());
    assert!(!ran(&r, "gh pr merge"));
    let lines = super::activity::logged(&r);
    assert!(
        lines
            .iter()
            .any(|e| e.who == Who::Ai && e.what == "step.rejected"),
        "{lines:?}"
    );
}

#[tokio::test]
async fn a_session_typed_into_mid_turn_refuses_the_ais_next_step() {
    let r = rig();
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let cfg = r.app.config().unwrap();
    r.app.typed_in(&cfg, "hp", SLOT);
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(
        text(&result).starts_with("Refused, not run: this is the person's"),
        "{result}"
    );
    assert!(!ran(&r, "send-keys"));

    let r = rig();
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let c = cookie(&r.app).await;
    let (status, _) = step_post(&r, &c, "/sessions/hp/hp-eng-1301/take-over", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(text(&result).starts_with("Refused, not run"), "{result}");
    assert!(!ran(&r, "send-keys"));
}

#[tokio::test]
async fn the_ai_answers_its_run_at_once_where_dispatch_would_ask() {
    let r = rig();
    set_rules(&r, "ask", json!([]));
    ai_everywhere(&r);
    let run = ai_run(&r, WaitKind::Asking);
    let id = ai_conversation_for(&r, &format!("run:{run}"));
    let result = dispatch_tool(
        &r,
        Some(&id),
        "answer_run",
        json!({ "id": run, "action": "answer", "text": "Use slot 2" }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(r.app.dispatch.pending(&id).is_empty());
    let step = last_event(&r, &id);
    assert_eq!(
        (&step["by"], &step["status"]),
        (&json!("ai"), &json!("auto"))
    );
    let lines = super::activity::logged(&r);
    assert!(
        lines
            .iter()
            .any(|e| e.who == Who::Ai && e.what == "ai.acted"),
        "{lines:?}"
    );
}

#[tokio::test]
async fn a_shared_setting_becomes_the_ais_card() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let yml = r._dir.path().join("yardbell.yml");
    let before = std::fs::read(&yml).unwrap();
    let checks = serde_json::to_value(&r.app.config().unwrap().health_checks).unwrap();
    let result = dispatch_tool(
        &r,
        Some(&id),
        "change_settings",
        json!({ "area": "health_checks", "value": checks }),
    )
    .await;
    assert_eq!(text(&result), AI_PROPOSED, "{result}");
    let pending = r.app.dispatch.pending(&id);
    assert_eq!(pending.len(), 1);
    assert_eq!(r.app.dispatch.step(&id, &pending[0]).unwrap()["by"], "ai");
    assert_eq!(std::fs::read(&yml).unwrap(), before);
}

#[tokio::test]
async fn the_ai_cannot_add_to_its_own_to_do_list() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(
        &r,
        Some(&id),
        "add_todo",
        json!({ "title": "Clean up", "project": "hp:/r/slots" }),
    )
    .await;
    assert_eq!(text(&result), AI_PROPOSED, "{result}");
    assert_eq!(r.app.dispatch.pending(&id).len(), 1);
    assert!(r.app.todos.list().is_empty());
}

fn a_step_before_the_merge(r: &Rig) -> String {
    use crate::deploy_steps::{Key, Origin, When, Work};
    let pull = Key::Pull {
        url: "https://github.com/acme/app/pull/12".into(),
    };
    let added = r.app.deploy_steps.add(
        &pull,
        &Work::default(),
        "Set MAIL_API_KEY in production",
        Some(When::Before),
        &Origin::You,
        Local::now(),
    );
    added.unwrap().id
}

fn still_open(r: &Rig, step: &str) {
    let (_, kept) = r.app.deploy_steps.find(step).unwrap();
    assert_eq!(kept.status, crate::deploy_steps::Status::Open);
    assert!(r
        .app
        .deploy_steps
        .holds_merge("https://github.com/acme/app/pull/12"));
}

#[tokio::test]
async fn the_ai_never_ticks_a_deploy_step_in_a_human_place() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ready_pull(&r);
    let step = a_step_before_the_merge(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "tick_deploy_step", json!({ "id": step })).await;
    assert!(
        text(&result).starts_with("Refused, not run: this is in a Human place"),
        "{result}"
    );
    assert!(r.app.dispatch.pending(&id).is_empty());
    still_open(&r, &step);
    let added = dispatch_tool(
        &r,
        Some(&id),
        "add_deploy_step",
        json!({ "machine": "hp", "name": SLOT, "text": "Run rake users:backfill" }),
    )
    .await;
    assert!(text(&added).starts_with("Refused, not run"), "{added}");
    let (list, _) = r.app.deploy_steps.find(&step).unwrap();
    assert_eq!(list.steps.len(), 1, "{list:?}");
}

#[tokio::test]
async fn the_ai_asks_before_ticking_a_deploy_step_of_its_own_work() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    ready_pull(&r);
    let step = a_step_before_the_merge(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "tick_deploy_step", json!({ "id": step })).await;
    assert_eq!(text(&result), AI_PROPOSED, "{result}");
    let pending = r.app.dispatch.pending(&id);
    assert_eq!(pending.len(), 1);
    assert_eq!(r.app.dispatch.step(&id, &pending[0]).unwrap()["by"], "ai");
    still_open(&r, &step);
}

#[tokio::test]
async fn the_ais_group_waits_for_the_person() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let child = |label: &str, branch: &str| json!({ "label": label, "machine": "hp", "path": "/r/slots/slot2", "branch": branch, "new_branch": true, "prompt": "fix the inbox" });
    let result = dispatch_tool(
        &r,
        Some(&id),
        "start_group",
        json!({ "title": "Fix the inbox two ways", "children": [child("One", "eng-1-a"), child("Two", "eng-1-b")] }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        text(&result)
            .matches("waiting for the user's approval")
            .count(),
        2,
        "{result}"
    );
    let pending = r.app.dispatch.pending(&id);
    assert_eq!(pending.len(), 2);
    assert_eq!(r.app.dispatch.step(&id, &pending[0]).unwrap()["by"], "ai");
    assert!(!ran(&r, "new-session"));
}

#[tokio::test]
async fn the_ais_group_leaves_a_human_place_out() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    with_levels(&r, |am| {
        am.machines.insert("pro".into(), Mode::Human);
    });
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(
        &r,
        Some(&id),
        "start_group",
        json!({ "title": "Fix the inbox", "children": [
            { "label": "Slot", "machine": "hp", "path": "/r/slots/slot2", "prompt": "fix the inbox" },
            { "label": "Pro", "machine": "pro", "path": "/r/app", "prompt": "fix the inbox on pro" },
        ] }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(
        text(&result).contains("2) Pro: refused, not run: this is in a Human place."),
        "{result}"
    );
    assert_eq!(r.app.dispatch.pending(&id).len(), 1);
    assert!(!ran(&r, "new-session"));
}

#[tokio::test]
async fn a_human_place_is_out_of_reach() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(
        text(&result).starts_with("Refused, not run: this is in a Human place"),
        "{result}"
    );
    assert!(!ran(&r, "send-keys"));
}

#[tokio::test]
async fn a_paused_ai_runs_nothing() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    r.app.ai_pause.set("test", Local::now()).unwrap();
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(text(&result).starts_with("The AI is paused"), "{result}");
    assert!(!ran(&r, "send-keys"));
    assert!(r.app.dispatch.pending(&id).is_empty());
}

#[tokio::test]
async fn the_ai_sends_to_its_session_at_once() {
    let r = rig();
    set_rules(&r, "ask", json!([]));
    ai_everywhere(&r);
    r.fake.stub("send-keys", Output::ok_with(""));
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(ran(&r, "send-keys"));
    assert_eq!(last_event(&r, &id)["by"], "ai");
}

#[tokio::test]
async fn the_hand_waits_for_a_fenced_start_while_agents_may_merge() {
    let r = rig();
    agents_merge(&r, true);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let c = cookie(&r.app).await;
    let url = "/sessions/hp/hp-eng-1301/hand-to-ai";
    let (status, body) = step_post(&r, &c, url, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        "It started without the merge fence. Start it again from Yardbell to hand it to the AI."
    );
    r.app.fenced.mark("hp", SLOT, Local::now()).unwrap();
    let (status, body) = step_post(&r, &c, url, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_start_that_leaves_main_open_cannot_be_handed_to_the_ai() {
    let r = rig();
    let path = "/r/slots/slot2";
    let cfg = r.app.config().unwrap();
    r.app
        .mark_fenced("hp", SLOT, r.app.fence_for(&cfg, "hp", path));
    assert!(!r.app.fenced.has("hp", SLOT), "main was open to pushes");
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let c = cookie(&r.app).await;
    let url = "/sessions/hp/hp-eng-1301/hand-to-ai";
    let (status, body) = step_post(&r, &c, url, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    with_levels(&r, |am| am.everywhere = Mode::Human);
    let mut pulls = r.app.config().unwrap().pull_requests;
    pulls.protect_main = vec!["slots/slot2".into()];
    r.app.settings.set_pull_requests(pulls).unwrap();
    let cfg = r.app.config().unwrap();
    r.app
        .mark_fenced("hp", SLOT, r.app.fence_for(&cfg, "hp", path));
    assert!(
        r.app.fenced.has("hp", SLOT),
        "a folder whose main is protected"
    );
}

#[tokio::test]
async fn dispatch_in_human_use_is_unchanged() {
    let r = rig();
    let id = r.app.dispatch.open_conversation("plain");
    set_rules(&r, "ask", json!([]));
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert_eq!(result["isError"], false, "{result}");
    let pending = r.app.dispatch.pending(&id);
    assert_eq!(pending.len(), 1);
    assert_eq!(
        r.app.dispatch.step(&id, &pending[0]).unwrap()["by"],
        "dispatch"
    );
}

#[tokio::test]
async fn the_ais_start_goes_behind_the_fence_while_agents_may_merge() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    agents_merge(&r, true);
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    r.fake.stub("yardbell/tasks", Output::ok_with(""));
    r.fake.stub(
        ".yardbell-fence",
        Output::ok_with("/home/u/.yardbell-fence\n"),
    );
    let id = ai_conversation_for(&r, SESSION_KEY);
    let start = json!({ "machine": "hp", "folder": "slot2", "prompt": "fix the inbox" });
    let result = dispatch_tool(&r, Some(&id), "start_session", start).await;
    assert_eq!(result["isError"], false, "{result}");
    let started: serde_json::Value = serde_json::from_str(&text(&result)).unwrap();
    let name = started["name"].as_str().unwrap();
    assert!(ran(&r, "YARDBELL_FENCE="), "the AI's session starts fenced");
    assert!(r.app.fenced.has("hp", name), "{name} is marked");
}

#[tokio::test]
async fn a_held_run_waits_for_the_person_unless_the_ai_drops_it() {
    for (action, carded) in [("retry", true), ("drop", false)] {
        let r = rig();
        set_rules(&r, "allow", json!([]));
        ai_everywhere(&r);
        let run = ai_run(&r, WaitKind::TokenLimit);
        let id = ai_conversation_for(&r, &format!("run:{run}"));
        let input = json!({ "id": run, "action": action });
        let result = dispatch_tool(&r, Some(&id), "answer_run", input).await;
        let pending = r.app.dispatch.pending(&id).len();
        if carded {
            assert_eq!(text(&result), AI_PROPOSED, "{action}: {result}");
            assert_eq!(pending, 1, "{action}");
        } else {
            assert_eq!(result["isError"], false, "{action}: {result}");
            assert_eq!(pending, 0, "{action}");
            assert_eq!(last_event(&r, &id)["status"], "auto", "{action}");
        }
    }
}

#[tokio::test]
async fn the_ai_cannot_change_a_human_projects_to_do_items() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    let yml = r._dir.path().join("yardbell.yml");
    let mut cfg = Config::load(&yml).unwrap();
    cfg.projects.add("hp", "/r/app");
    cfg.projects.added.last_mut().unwrap().mode = Some(Mode::Human);
    cfg.save(&yml).unwrap();
    let item = r
        .app
        .todos
        .add(
            Some("hp:/r/app"),
            "Fix the inbox",
            "",
            crate::todos::By::You,
            Local::now(),
        )
        .unwrap();
    let id = ai_conversation_for(&r, SESSION_KEY);
    for (tool, input) in [
        (
            "update_todo",
            json!({ "id": item.id, "title": "Fix the outbox" }),
        ),
        ("delete_todo", json!({ "id": item.id })),
    ] {
        let result = dispatch_tool(&r, Some(&id), tool, input).await;
        assert!(
            text(&result).starts_with("Refused, not run: this is in a Human place"),
            "{tool}: {result}"
        );
        assert!(r.app.dispatch.pending(&id).is_empty(), "{tool}");
    }
    assert_eq!(r.app.todos.get(item.id).unwrap().title, "Fix the inbox");
}

#[tokio::test]
async fn the_persons_deny_binds_the_ai() {
    let r = rig();
    set_rules(
        &r,
        "allow",
        json!([{ "action": "send_to_session", "approval": "deny" }]),
    );
    ai_everywhere(&r);
    r.fake.stub("send-keys", Output::ok_with(""));
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(
        text(&result).starts_with("Refused, not run: your Dispatch rules refuse it"),
        "{result}"
    );
    assert!(!ran(&r, "send-keys"));
    assert!(r.app.dispatch.pending(&id).is_empty());
    let rejected = super::activity::one(&r, "step.rejected");
    assert_eq!(
        (rejected.who, rejected.why.as_str()),
        (Who::Yardbell, "rule")
    );
}

#[tokio::test]
async fn the_ais_group_with_no_child_of_its_own_starts_nothing() {
    let r = rig();
    set_rules(
        &r,
        "allow",
        json!([{ "action": "start_session", "machine": "hp", "approval": "deny" }]),
    );
    ai_everywhere(&r);
    with_levels(&r, |am| {
        am.machines.insert("pro".into(), Mode::Human);
    });
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(
        &r,
        Some(&id),
        "start_group",
        json!({ "title": "Fix the inbox", "children": [
            { "label": "Slot", "machine": "hp", "path": "/r/slots/slot2", "prompt": "fix the inbox" },
            { "label": "Pro", "machine": "pro", "path": "/r/app", "prompt": "fix the inbox on pro" },
        ] }),
    )
    .await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        text(&result).starts_with("Refused, not run: no child of this group is the AI's to start."),
        "{result}"
    );
    assert!(r.app.dispatch.pending(&id).is_empty());
    assert!(!ran(&r, "new-session"));
    let mut why: Vec<(Who, String)> = super::activity::logged(&r)
        .into_iter()
        .filter(|e| e.what == "step.rejected")
        .map(|e| (e.who, e.why))
        .collect();
    why.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        why,
        [
            (Who::Ai, "line".to_string()),
            (Who::Yardbell, "rule".to_string())
        ]
    );
}

async fn now(r: &Rig, c: &str) -> serde_json::Value {
    let (status, listed) = get_json(r, "/api/now".into(), c.into()).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    listed
}

fn docker_ask() -> serde_json::Value {
    json!({ "about": "docker stack", "question": "Add a migration for refunds?", "found": "The ticket asks for it.",
            "advice": "Yes", "why": "It is additive.",
            "choices": [{ "key": "yes", "label": "Yes" }, { "key": "no", "label": "No" }] })
}

#[tokio::test]
async fn the_ai_asks_with_a_card_and_the_person_answers() {
    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        text(&result),
        "Asked. Stop here: the person's answer comes as the next message."
    );
    let listed = now(&r, &c).await;
    let card = &listed["asks"][0];
    assert_eq!(card["kind"], "ask", "{listed}");
    assert_eq!(card["title"], "Add a migration for refunds?");
    assert_eq!(card["text"], "Yes");
    assert_eq!(card["conversation"], id.as_str());
    assert_eq!(card["can_hide"], false);
    assert_eq!(card["choices"][0]["key"], "yes");
    let detail = &listed["ask"][card["id"].as_str().unwrap()];
    assert_eq!(detail["why"], "It is additive.");
    assert_eq!(detail["about"], "docker stack");
    assert_eq!(detail["found"], "The ticket asks for it.");
    let at = format!("/api/ai/asks/{id}/{}", card["about"].as_str().unwrap());
    for wrong in [
        json!({ "key": "maybe" }),
        json!({}),
        json!({ "key": "yes", "text": "Yes please" }),
        json!({ "text": "  " }),
        json!({ "text": "x".repeat(2001) }),
    ] {
        let (status, body) = step_post(&r, &c, &at, wrong.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}: {body}");
    }
    let unknown = format!("/api/ai/asks/{id}/zzzzzzzz");
    assert_eq!(
        step_post(&r, &c, &unknown, json!({ "key": "yes" })).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        step_post(&r, &c, &at, json!({ "key": "yes" })).await.0,
        StatusCode::OK
    );
    assert!(now(&r, &c).await["asks"].as_array().unwrap().is_empty());
    let (status, body) = step_post(&r, &c, &at, json!({ "key": "no" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "it was already answered");
    let asked = r
        .app
        .dispatch
        .ask_event(&id, card["about"].as_str().unwrap())
        .unwrap();
    assert_eq!(asked["status"], "answered");
    assert_eq!(
        (&asked["answer"]["key"], &asked["answer"]["label"]),
        (&json!("yes"), &json!("Yes"))
    );
    let lines = super::activity::logged(&r);
    assert!(lines
        .iter()
        .any(|e| e.who == Who::Ai && e.what == "ai.asked"));
    let answered = lines.iter().find(|e| e.what == "ai.answered").unwrap();
    assert_eq!(answered.who, Who::You);
    assert!(answered.outside.contains("Add a migration for refunds?"));
    assert!(answered.outside.contains("Yes"));
}

#[tokio::test]
async fn a_written_answer_is_kept_with_the_question() {
    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    let (_, ask) = r.app.dispatch.open_asks().pop().unwrap();
    let at = format!("/api/ai/asks/{id}/{}", ask["id"].as_str().unwrap());
    let (status, body) = step_post(&r, &c, &at, json!({ "text": " Only for refunds " })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let asked = r
        .app
        .dispatch
        .ask_event(&id, ask["id"].as_str().unwrap())
        .unwrap();
    assert_eq!(asked["answer"]["text"], "Only for refunds");
    assert!(asked["answer"].get("key").is_none(), "{asked}");
}

#[tokio::test]
async fn an_ask_rides_beside_the_cards_not_in_them() {
    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    let listed = now(&r, &c).await;
    let cards = listed["cards"].as_array().unwrap();
    assert!(cards.iter().all(|c| c["kind"] != "ask"), "{listed}");
    assert_eq!(listed["asks"].as_array().unwrap().len(), 1, "{listed}");
    let state = get_json(&r, "/state".into(), c.clone()).await.1;
    assert_eq!(state["now"], cards.len() + 1);
}

#[tokio::test]
async fn only_the_ai_asks_with_a_card() {
    let r = rig();
    let plain = r.app.dispatch.open_conversation("plain");
    let result = dispatch_tool(&r, Some(&plain), "ask_person", docker_ask()).await;
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(text(&result), "Only the AI asks with a card");
    let result = dispatch_tool(&r, None, "ask_person", docker_ask()).await;
    assert_eq!(text(&result), "Only the AI asks with a card");
    assert!(r.app.dispatch.open_asks().is_empty());
}

#[tokio::test]
async fn an_outside_client_cannot_ask_with_a_card() {
    let r = rig();
    mcp_on(&r);
    let (_, listed) = mcp(
        &r.app,
        Some("yb_secret"),
        None,
        rpc("tools/list", json!({})),
    )
    .await;
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"ask_person"), "{names:?}");
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = tool_call(&r, "ask_person", docker_ask()).await;
    assert_eq!(text(&result), "Only the AI asks with a card", "{result}");
    assert_eq!(r.app.dispatch.open_asks_in(&id), 0);
}

#[tokio::test]
async fn an_ask_needs_a_subject_a_question_and_choices() {
    let r = rig();
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let with = |key: &str, value: serde_json::Value| {
        let mut ask = docker_ask();
        ask[key] = value;
        ask
    };
    let five: Vec<_> = (0..5)
        .map(|n| json!({ "key": format!("k{n}"), "label": format!("Choice {n}") }))
        .collect();
    let same = json!([{ "key": "yes", "label": "Yes" }, { "key": "yes", "label": "Sure" }]);
    for ask in [
        with("about", json!("")),
        with("about", json!("a".repeat(81))),
        with("question", json!("q".repeat(301))),
        with("why", json!("w".repeat(601))),
        with("choices", json!([])),
        with("choices", json!(five)),
        with("choices", same),
        with("choices", json!([{ "key": "", "label": "Yes" }])),
        with(
            "choices",
            json!([{ "key": "yes", "label": "l".repeat(61) }]),
        ),
        with("choices", json!("yes or no")),
    ] {
        let result = dispatch_tool(&r, Some(&id), "ask_person", ask.clone()).await;
        assert_eq!(result["isError"], true, "{ask}: {result}");
        assert!(text(&result).starts_with("Not asked:"), "{ask}: {result}");
    }
    assert_eq!(r.app.dispatch.open_asks_in(&id), 0);
}

#[tokio::test]
async fn an_ask_waits_out_the_stop() {
    let r = rig();
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    r.app.stop.set("test", Local::now()).unwrap();
    let result = dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(text(&result), crate::stop::REFUSED);
    assert_eq!(r.app.dispatch.open_asks_in(&id), 0);
}

#[tokio::test]
async fn the_ai_asking_rings_the_phone_once() {
    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let at = std::time::Instant::now();
    let inbox = &r.app.phone.inbox;
    inbox.page(None, 0, at);
    let rung = || {
        json!(inbox.page(Some("another boot"), 0, at))
            .to_string()
            .matches("The AI asks")
            .count()
    };
    let id = ai_conversation_for(&r, SESSION_KEY);
    dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    assert_eq!(rung(), 1);
    let (status, body) = save_phone(&r, &c, json!({ "ai_asks": false })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut other = docker_ask();
    other["about"] = json!("refunds migration");
    let again = dispatch_tool(&r, Some(&id), "ask_person", other).await;
    assert_eq!(again["isError"], false, "{again}");
    assert_eq!(rung(), 1);
    assert_eq!(r.app.dispatch.open_asks_in(&id), 2);
}

#[tokio::test]
async fn an_ai_step_card_says_the_ai_proposes() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    let checks = serde_json::to_value(&r.app.config().unwrap().health_checks).unwrap();
    dispatch_tool(
        &r,
        Some(&id),
        "change_settings",
        json!({ "area": "health_checks", "value": checks }),
    )
    .await;
    let plain = r.app.dispatch.open_conversation("plain");
    set_rules(&r, "ask", json!([]));
    dispatch_tool(&r, Some(&plain), "send_to_session", send()).await;
    let listed = now(&r, &c).await;
    let steps: Vec<(&str, &str)> = listed["cards"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "step")
        .map(|c| {
            (
                c["conversation"].as_str().unwrap(),
                c["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(steps.len(), 2, "{listed}");
    for (conversation, title) in steps {
        let by = if conversation == id {
            "The AI proposes"
        } else {
            "Dispatch proposes"
        };
        assert!(title.starts_with(by), "{title}");
    }
}

#[tokio::test]
async fn handing_a_session_to_the_ai_wakes_it() {
    let r = rig();
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    r.app.fenced.mark("hp", SLOT, Local::now()).unwrap();
    let c = cookie(&r.app).await;
    let url = "/sessions/hp/hp-eng-1301/hand-to-ai";
    let (status, body) = step_post(&r, &c, url, json!({ "line": "Finish the inbox" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        r.app.wakes.queued(SESSION_KEY),
        [Event::Handed {
            line: "Finish the inbox".into()
        }]
    );
    let due = crate::web::ai_api::due_now(&r.app);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].0.title, "hp-eng-1301 on hp");
}

#[tokio::test]
async fn answering_an_ask_wakes_the_ai() {
    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    let (_, ask) = r.app.dispatch.open_asks().pop().unwrap();
    r.app.ai_pause.set("test", Local::now()).unwrap();
    let at = format!("/api/ai/asks/{id}/{}", ask["id"].as_str().unwrap());
    let (status, body) = step_post(&r, &c, &at, json!({ "key": "yes" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let answered = Event::Answered {
        question: "Add a migration for refunds?".into(),
        answer: "Yes".into(),
    };
    assert_eq!(
        r.app.wakes.queued(SESSION_KEY),
        std::slice::from_ref(&answered)
    );
    assert!(crate::web::ai_api::due_now(&r.app).is_empty());
    assert_eq!(
        r.app.wakes.queued(SESSION_KEY),
        std::slice::from_ref(&answered)
    );
    r.app.ai_pause.clear().unwrap();
    let due = crate::web::ai_api::due_now(&r.app);
    assert_eq!(due.len(), 1);
    assert_eq!(
        (due[0].0.key.as_str(), &due[0].1),
        (SESSION_KEY, &vec![answered])
    );
}

#[tokio::test]
async fn the_stop_wakes_nothing() {
    let r = rig();
    ai_everywhere(&r);
    let work = crate::ai::AiWork {
        key: SESSION_KEY.into(),
        title: "hp-eng-1301 on hp".into(),
    };
    r.app.wakes.push(&work, Event::Finished);
    r.app.stop.set("test", Local::now()).unwrap();
    assert!(crate::web::ai_api::due_now(&r.app).is_empty());
    assert_eq!(r.app.wakes.queued(SESSION_KEY), [Event::Finished]);
}

fn hand_back_of(risk: &str) -> serde_json::Value {
    json!({ "changes": "The inbox shows unread first", "tested": "cargo test and the inbox page",
            "check": "The inbox on a phone", "risk": risk, "decided": "Kept the old route" })
}

fn ready_pull(r: &Rig) {
    let view = crate::pulls::github::parse_view(&super::ready_pull_json("abc")).unwrap();
    let key = (
        "hp".into(),
        "/r/slots/slot2".into(),
        "eng-1301-inbox".into(),
    );
    let pulls = [(key, crate::pulls::PullView::from(&view))];
    r.app.state.set_pulls(pulls.into());
}

#[tokio::test]
async fn the_ais_summary_rides_on_the_ready_card() {
    let r = rig();
    ai_everywhere(&r);
    ready_pull(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(
        &r,
        Some(&id),
        "hand_back",
        hand_back_of("Low: one view changed"),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        text(&result),
        "Handed back. Stop here: the person decides on Now."
    );
    let listed = now(&r, &c).await;
    let cards = listed["cards"].as_array().unwrap();
    let card = cards
        .iter()
        .find(|c| c["name"] == SLOT && (c["kind"] == "ready" || c["kind"] == "merge"))
        .unwrap_or_else(|| panic!("no ready card: {listed}"));
    let summary = &listed["summaries"][card["id"].as_str().unwrap()];
    assert_eq!(summary["risk"], "Low: one view changed", "{listed}");
    assert_eq!(summary["conversation"], id.as_str());
    assert_eq!(summary["changes"], "The inbox shows unread first");
    let ready = last_event(&r, &id);
    assert_eq!(ready["role"], "ready");
    let lines = super::activity::logged(&r);
    let handed = lines.iter().find(|e| e.what == "ai.handed_back").unwrap();
    assert_eq!(handed.who, Who::Ai);
}

#[tokio::test]
async fn only_the_ai_hands_work_back() {
    let r = rig();
    let plain = r.app.dispatch.open_conversation("plain");
    let result = dispatch_tool(&r, Some(&plain), "hand_back", hand_back_of("Low")).await;
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(text(&result), "Only the AI hands work back");
    let result = dispatch_tool(&r, None, "hand_back", hand_back_of("Low")).await;
    assert_eq!(text(&result), "Only the AI hands work back");
    assert!(r.app.dispatch.latest_ready(&plain).is_none());
}

#[tokio::test]
async fn a_hand_back_says_all_five_things() {
    let r = rig();
    let id = ai_conversation_for(&r, SESSION_KEY);
    let mut missing = hand_back_of("Low");
    missing.as_object_mut().unwrap().remove("decided");
    let mut blank = hand_back_of("Low");
    blank["tested"] = json!("  ");
    let mut long = hand_back_of("Low");
    long["check"] = json!("x".repeat(601));
    for wrong in [missing, blank, long] {
        let result = dispatch_tool(&r, Some(&id), "hand_back", wrong.clone()).await;
        assert_eq!(result["isError"], true, "{wrong}: {result}");
        assert!(text(&result).starts_with("Not handed back:"), "{result}");
    }
    assert!(r.app.dispatch.latest_ready(&id).is_none());
}

#[tokio::test]
async fn send_back_wakes_the_ai_with_the_line() {
    let r = rig();
    ai_everywhere(&r);
    ready_pull(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    dispatch_tool(&r, Some(&id), "hand_back", hand_back_of("Low")).await;
    let at = format!("/api/ai/work/{id}/send-back");
    for wrong in [
        json!({ "line": "  " }),
        json!({ "line": "x".repeat(501) }),
        json!({}),
    ] {
        let (status, body) = step_post(&r, &c, &at, wrong.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}: {body}");
    }
    assert!(r.app.wakes.queued(SESSION_KEY).is_empty());
    let (status, body) = step_post(&r, &c, &at, json!({ "line": " Add a test " })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        r.app.wakes.queued(SESSION_KEY),
        [Event::SentBack {
            line: "Add a test".into()
        }]
    );
    let lines = super::activity::logged(&r);
    let sent = lines.iter().find(|e| e.what == "ai.sent_back").unwrap();
    assert_eq!(sent.who, Who::You);
    assert!(sent.outside.contains("Add a test"));
    let listed = now(&r, &c).await;
    assert!(
        listed["summaries"].as_object().unwrap().is_empty(),
        "{listed}"
    );
    let plain = r.app.dispatch.open_conversation("plain");
    let at = format!("/api/ai/work/{plain}/send-back");
    let (status, _) = step_post(&r, &c, &at, json!({ "line": "Add a test" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_agent_mode_page_shows_the_ais_line() {
    let r = rig();
    let (status, body) = get_json(&r, "/api/agent-mode".into(), cookie(&r.app).await).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let line = &body["line"];
    assert!(
        line["never"][0]
            .as_str()
            .unwrap()
            .starts_with("Merge, by any route"),
        "{body}"
    );
    assert_eq!(line["never"], json!(crate::ai::line::NEVER));
    assert_eq!(line["card"], json!(crate::ai::line::CARD));
    assert_eq!(line["now"], json!(crate::ai::line::NOW));
    assert_eq!(line["card"].as_array().unwrap().len(), 11);
    assert_eq!(line["now"].as_array().unwrap().len(), 8);
    assert!(
        line["now"].as_array().unwrap().iter().any(|l| l.as_str()
            == Some(
                "Takes new Linear tickets and To do items in AI places, up to Tickets at once"
            )),
        "{body}"
    );
    assert!(
        line["now"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().is_some_and(
                |l| l.starts_with("Stop sessions and remove worktrees as your AI rules allow")
            )),
        "{body}"
    );
}

fn shows(r: &Rig, activity: crate::snapshot::Activity, screen: &str) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.sessions[0].activity = activity;
    let id = snap.sessions[0].id();
    snap.seen.insert(
        id,
        crate::snapshot::Seen {
            screen: screen.into(),
            still: crate::snapshot::still(screen),
            ..Default::default()
        },
    );
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: Local::now(),
    });
}

fn change_checks(r: &Rig) -> serde_json::Value {
    let checks = serde_json::to_value(&r.app.config().unwrap().health_checks).unwrap();
    json!({ "area": "health_checks", "value": checks })
}

#[tokio::test]
async fn deciding_the_ais_card_wakes_it() {
    for (decision, said) in [("reject", "rejected"), ("approve", "approved")] {
        let r = rig();
        set_rules(&r, "allow", json!([]));
        ai_everywhere(&r);
        let c = cookie(&r.app).await;
        let id = ai_conversation_for(&r, SESSION_KEY);
        let result = dispatch_tool(&r, Some(&id), "change_settings", change_checks(&r)).await;
        assert_eq!(text(&result), AI_PROPOSED, "{result}");
        let step = r.app.dispatch.pending(&id).pop().unwrap();
        assert!(r.app.wakes.queued(SESSION_KEY).is_empty());
        let url = format!("/dispatch/conversations/{id}/actions/{step}");
        let (status, body) = step_post(&r, &c, &url, json!({ "decision": decision })).await;
        assert_eq!(status, StatusCode::OK, "{decision}: {body}");
        assert_eq!(
            r.app.wakes.queued(SESSION_KEY),
            [Event::Decided {
                step: "changing the health_checks settings".into(),
                decision: said.into(),
            }],
            "{decision}"
        );
        let due = crate::web::ai_api::due_now(&r.app);
        assert_eq!(due.len(), 1, "{decision}");
    }
    let r = rig();
    set_rules(&r, "ask", json!([]));
    let c = cookie(&r.app).await;
    let plain = r.app.dispatch.open_conversation("plain");
    dispatch_tool(&r, Some(&plain), "send_to_session", send()).await;
    let step = r.app.dispatch.pending(&plain).pop().unwrap();
    let url = format!("/dispatch/conversations/{plain}/actions/{step}");
    step_post(&r, &c, &url, json!({ "decision": "reject" })).await;
    assert!(
        r.app.wakes.queued(SESSION_KEY).is_empty(),
        "only the AI is woken"
    );
}

#[tokio::test]
async fn the_ais_group_starts_no_turn_of_its_own_and_a_paused_ai_asks_nothing() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let child = |label: &str, branch: &str| json!({ "label": label, "machine": "hp", "path": "/r/slots/slot2", "branch": branch, "new_branch": true, "prompt": "fix the inbox" });
    let group = json!({ "title": "Fix the inbox two ways", "gather": "Compare them",
                        "children": [child("One", "eng-1-a"), child("Two", "eng-1-b")] });
    let result = dispatch_tool(&r, Some(&id), "start_group", group).await;
    assert_eq!(result["isError"], false, "{result}");
    let events = r.app.dispatch.get(&id).unwrap()["events"].clone();
    let started = events
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["role"] == "group")
        .unwrap()
        .clone();
    assert_eq!(started["follow"], false, "{started}");
    let cfg = r.app.config().unwrap();
    let group = started["id"].as_str().unwrap();
    let follows = r
        .app
        .dispatch
        .follow_up(&id, group, cfg.port, &cfg.dispatch, None)
        .await;
    assert_eq!(follows, Ok(false));

    r.app.ai_pause.set("test", Local::now()).unwrap();
    let asked = dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    assert!(text(&asked).starts_with("The AI is paused"), "{asked}");
    let handed = dispatch_tool(&r, Some(&id), "hand_back", hand_back_of("Low")).await;
    assert!(text(&handed).starts_with("The AI is paused"), "{handed}");
    assert_eq!(r.app.dispatch.open_asks_in(&id), 0);
}

#[tokio::test]
async fn a_run_the_ai_drives_never_merges_from_its_own_turn() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    agents_merge(&r, true);
    ai_everywhere(&r);
    let turn = r.app.dispatch.open_conversation("COM-1 report");
    let run = ai_run(&r, WaitKind::Asking);
    let mut held = r.app.pipelines.run(&run).unwrap();
    held.conversation = turn.clone();
    r.app.pipelines.put(held);
    let merge = json!({ "machine": "hp", "name": SLOT });
    let result = dispatch_tool(&r, Some(&turn), "merge_pull", merge.clone()).await;
    assert!(
        text(&result).starts_with("Refused, not run: only the person merges"),
        "{result}"
    );
    assert!(!ran(&r, "gh pr merge"));
    let main = json!({ "machine": "hp", "path": "/r/slots/slot2", "branch": "main" });
    let pushed = dispatch_tool(&r, Some(&turn), "push_branch", main).await;
    assert!(text(&pushed).starts_with("Refused, not run"), "{pushed}");

    r.app
        .hands
        .take_over(&format!("run:{run}"), Local::now())
        .unwrap();
    let theirs = dispatch_tool(&r, Some(&turn), "merge_pull", merge).await;
    assert!(
        !text(&theirs).starts_with("Refused, not run: only the person merges"),
        "a run the person drives keeps their leave: {theirs}"
    );
}

#[tokio::test]
async fn a_held_or_failing_run_step_waits_for_the_person() {
    let held = |kind: WaitKind, reason: Option<&str>, runs: u32| {
        let r = rig();
        set_rules(&r, "allow", json!([]));
        ai_everywhere(&r);
        let run = ai_run(&r, kind);
        let mut changed = r.app.pipelines.run(&run).unwrap();
        if let Some(reason) = reason {
            changed.waiting.as_mut().unwrap().reason = reason.into();
        }
        changed.steps.get_mut("implement").unwrap().runs = runs;
        r.app.pipelines.put(changed);
        (r, run)
    };
    for (kind, reason, runs, carded) in [
        (WaitKind::RunLimit, None, 1, true),
        (WaitKind::Refused, None, 1, true),
        (
            WaitKind::Stopped,
            Some(crate::pipeline::engine::HALTED),
            1,
            true,
        ),
        (WaitKind::Stopped, None, 1, false),
        (WaitKind::NoResult, None, 2, false),
        (WaitKind::NoResult, None, 3, true),
    ] {
        let (r, run) = held(kind, reason, runs);
        let id = ai_conversation_for(&r, &format!("run:{run}"));
        let input = json!({ "id": run, "action": "retry" });
        let result = dispatch_tool(&r, Some(&id), "answer_run", input).await;
        let pending = r.app.dispatch.pending(&id).len();
        assert_eq!(
            pending,
            usize::from(carded),
            "{kind:?} {reason:?} {runs}: {result}"
        );
    }
}

#[tokio::test]
async fn taking_over_closes_the_ais_questions_and_its_summary() {
    let r = rig();
    ai_everywhere(&r);
    ready_pull(&r);
    let c = cookie(&r.app).await;
    let id = ai_conversation_for(&r, SESSION_KEY);
    dispatch_tool(&r, Some(&id), "ask_person", docker_ask()).await;
    let handed = dispatch_tool(&r, Some(&id), "hand_back", hand_back_of("Low")).await;
    assert_eq!(handed["isError"], false, "{handed}");
    let (_, ask) = r.app.dispatch.open_asks().pop().unwrap();
    let work = crate::ai::AiWork {
        key: SESSION_KEY.into(),
        title: "hp-eng-1301 on hp".into(),
    };
    r.app.wakes.push(&work, Event::Finished);
    let listed = now(&r, &c).await;
    assert_eq!(listed["asks"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(
        listed["summaries"].as_object().unwrap().len(),
        1,
        "{listed}"
    );

    let (status, _) = step_post(&r, &c, "/sessions/hp/hp-eng-1301/take-over", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let listed = now(&r, &c).await;
    assert!(listed["asks"].as_array().unwrap().is_empty(), "{listed}");
    assert!(
        listed["summaries"].as_object().unwrap().is_empty(),
        "{listed}"
    );
    let closed = r
        .app
        .dispatch
        .ask_event(&id, ask["id"].as_str().unwrap())
        .unwrap();
    assert_eq!(closed["status"], "closed");
    assert_eq!(closed["closed"]["why"], "You took this over");
    assert!(r.app.wakes.queued(SESSION_KEY).is_empty());
    let at = format!("/api/ai/asks/{id}/{}", ask["id"].as_str().unwrap());
    let (status, _) = step_post(&r, &c, &at, json!({ "key": "yes" })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let back = format!("/api/ai/work/{id}/send-back");
    let (status, body) = step_post(&r, &c, &back, json!({ "line": "Add a test" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "It is yours now. Hand it to the AI first.");
    assert!(r.app.wakes.queued(SESSION_KEY).is_empty());
}

#[tokio::test]
async fn work_with_no_ready_card_is_not_handed_back() {
    let r = rig();
    ai_everywhere(&r);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "hand_back", hand_back_of("Medium")).await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        text(&result).starts_with("Not handed back: no Ready card on Now shows this work yet"),
        "{result}"
    );
    assert!(r.app.dispatch.latest_ready(&id).is_none());
}

#[tokio::test]
async fn the_ai_answers_only_a_question_the_session_still_shows() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    ai_everywhere(&r);
    r.fake.stub("send-keys", Output::ok_with(""));
    let id = ai_conversation_for(&r, SESSION_KEY);
    let work = crate::ai::AiWork {
        key: SESSION_KEY.into(),
        title: "hp-eng-1301 on hp".into(),
    };
    let asks = "Use which slot?\n1) slot1\n2) slot2";
    shows(&r, crate::snapshot::Activity::Blocked, asks);
    r.app.wakes.push(
        &work,
        Event::Asks {
            screen: asks.into(),
        },
    );
    r.app.wakes.due(&r.app.dispatch, |_| true);
    shows(&r, crate::snapshot::Activity::Active, "Setting up slot1");
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(
        text(&result).starts_with("Not sent: the session no longer shows"),
        "{result}"
    );
    assert!(!ran(&r, "send-keys"));
    let again = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert_eq!(again["isError"], false, "once told, it may send: {again}");

    r.app.wakes.push(
        &work,
        Event::Asks {
            screen: asks.into(),
        },
    );
    r.app.wakes.due(&r.app.dispatch, |_| true);
    shows(&r, crate::snapshot::Activity::Blocked, asks);
    let answered = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert_eq!(answered["isError"], false, "{answered}");
}

#[tokio::test]
async fn an_unfenced_session_is_not_the_ais_even_when_agents_may_not_merge() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    with_levels(&r, |am| am.everywhere = Mode::Ai);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let result = dispatch_tool(&r, Some(&id), "send_to_session", send()).await;
    assert!(
        text(&result).starts_with("Refused, not run: this is the person's"),
        "{result}"
    );
    let c = cookie(&r.app).await;
    let (status, body) = step_post(&r, &c, "/sessions/hp/hp-eng-1301/hand-to-ai", json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn a_session_or_run_leads_to_the_ais_conversation() {
    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let at = "/api/ai/sessions/hp/hp-eng-1301/conversation".to_string();
    let (status, _) = get_json(&r, at.clone(), c.clone()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let id = ai_conversation_for(&r, SESSION_KEY);
    let (status, body) = get_json(&r, at, c.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], id.as_str());
    let run = ai_run(&r, WaitKind::Asking);
    let of_run = ai_conversation_for(&r, &format!("run:{run}"));
    let (_, body) = get_json(&r, format!("/api/ai/runs/{run}/conversation"), c.clone()).await;
    assert_eq!(body["id"], of_run.as_str());
    let (_, body) = get_json(&r, "/api/ai/sessions/hp/hp-eng-1301/conversation".into(), c).await;
    assert_eq!(
        body["id"],
        of_run.as_str(),
        "a session of a run leads to the run's"
    );
}

fn stack_ask(about: &str) -> serde_json::Value {
    json!({ "about": about, "question": "Which docker stack for this work?",
            "choices": [{ "key": "slot2", "label": "Slot 2 stack" }, { "key": "own", "label": "Its own stack" }] })
}

fn slots() -> Scope {
    Scope::Project {
        machine: "hp".into(),
        path: "/r/slots".into(),
    }
}

fn asks_on_now(listed: &serde_json::Value) -> usize {
    listed["asks"].as_array().unwrap().len()
}

#[tokio::test]
async fn a_second_ticket_gets_the_first_answer_instead_of_a_card() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let kept = r
        .app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let run = ai_run(&r, WaitKind::Asking);
    let id = ai_conversation_for(&r, &format!("run:{run}"));
    let said = text(&dispatch_tool(&r, Some(&id), "ask_person", stack_ask("Docker  Stack?")).await);
    assert!(
        said.starts_with(&format!(
            "Not asked: the person answered this on 22 Dec [{}]: Slot 2 stack",
            kept.id
        )),
        "{said}"
    );
    assert_eq!(asks_on_now(&now(&r, &c).await), 0);
    let used = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.used_answer")
        .unwrap();
    assert_eq!(
        (used.who, used.answer.as_str(), used.conversation.as_str()),
        (Who::Ai, kept.id.as_str(), id.as_str())
    );
    assert_eq!(used.outside, "Slot 2 stack");
}

#[tokio::test]
async fn two_tickets_asking_the_same_get_one_card() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let first = ai_conversation_for(&r, SESSION_KEY);
    let second = ai_conversation_for(&r, &format!("run:{}", ai_run(&r, WaitKind::Asking)));
    dispatch_tool(&r, Some(&first), "ask_person", stack_ask("docker stack")).await;
    let said =
        text(&dispatch_tool(&r, Some(&second), "ask_person", stack_ask("docker stack")).await);
    assert!(
        said.starts_with(&format!(
            "Not asked again: the person is already asked about docker stack for {SESSION_KEY}"
        )),
        "{said}"
    );
    assert_eq!(asks_on_now(&now(&r, &c).await), 1);
    assert_eq!(r.app.dispatch.open_asks_in(&second), 1);
    let joined = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.joined")
        .unwrap();
    assert_eq!(
        (joined.who, joined.conversation.as_str()),
        (Who::Ai, second.as_str())
    );
}

#[tokio::test]
async fn asking_again_shows_the_earlier_answer() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    r.app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let id = ai_conversation_for(&r, SESSION_KEY);
    let mut ask = stack_ask("docker stack");
    ask["again"] = json!("The ticket now needs Postgres 17");
    let said = text(&dispatch_tool(&r, Some(&id), "ask_person", ask).await);
    assert!(said.starts_with("Asked."), "{said}");
    let listed = now(&r, &c).await;
    assert_eq!(asks_on_now(&listed), 1);
    let detail = &listed["ask"][listed["asks"][0]["id"].as_str().unwrap()];
    assert_eq!(detail["earlier"]["answer"], "Slot 2 stack", "{listed}");
    assert_eq!(detail["earlier"]["day"], "22 Dec");
    assert_eq!(detail["again"], "The ticket now needs Postgres 17");
}

#[tokio::test]
async fn an_answer_asked_again_for_a_wider_place_replaces_the_earlier_one() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let earlier = r
        .app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let id = ai_conversation_for(&r, SESSION_KEY);
    let mut ask = stack_ask("docker stack");
    ask["again"] = json!("The ticket now needs Postgres 17");
    ask["scope"] = json!("everywhere");
    dispatch_tool(&r, Some(&id), "ask_person", ask).await;
    let card = now(&r, &c).await["asks"][0].clone();
    let at = format!("/api/ai/asks/{id}/{}", card["about"].as_str().unwrap());
    let (status, body) = step_post(&r, &c, &at, json!({ "key": "own" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let in_slots = answers::Where {
        machine: "hp".into(),
        path: "/r/slots/x".into(),
    };
    let found = r.app.answers.find("docker stack", Some(&in_slots)).unwrap();
    assert_eq!(found.answer, "Its own stack");
    assert_eq!(r.app.answers.list().len(), 1);
    assert_eq!(found.replaced.unwrap().id, earlier.id);
}

#[tokio::test]
async fn a_dismissed_subject_is_not_asked_again() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let mut stopped = answers::sample("docker stack", slots(), "");
    stopped.dismissed = true;
    let kept = r.app.answers.remember(stopped).unwrap();
    let id = ai_conversation_for(&r, SESSION_KEY);
    let mut again = stack_ask("docker stack");
    again["again"] = json!("The ticket now needs Postgres 17");
    for ask in [stack_ask("docker stack"), again] {
        let said = text(&dispatch_tool(&r, Some(&id), "ask_person", ask).await);
        assert!(
            said.starts_with(&format!(
                "Not asked: the person asked not to be asked about docker stack on 22 Dec [{}]",
                kept.id
            )),
            "{said}"
        );
    }
    assert_eq!(asks_on_now(&now(&r, &c).await), 0);
    let line = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.not_asked")
        .unwrap();
    assert_eq!(
        (line.who, line.answer.as_str()),
        (Who::Ai, kept.id.as_str())
    );
}

#[tokio::test]
async fn an_answer_for_a_project_is_not_used_where_the_place_is_unknown() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    r.app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let id = ai_conversation_for(&r, "session:hp:gone");
    let said = text(&dispatch_tool(&r, Some(&id), "ask_person", stack_ask("docker stack")).await);
    assert!(said.starts_with("Asked."), "{said}");
    assert_eq!(asks_on_now(&now(&r, &c).await), 1);
}

#[tokio::test]
async fn a_taken_ticket_s_answer_holds_for_its_project() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    with_levels(&r, |m| m.linear_to = Some("hp:/r/slots".into()));
    let c = cookie(&r.app).await;
    r.app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let taken = r.app.dispatch.ai_conversation(&crate::ai::AiWork {
        key: "ticket:COM-1".into(),
        title: "COM-1: Fix login".into(),
    });
    let said =
        text(&dispatch_tool(&r, Some(&taken), "ask_person", stack_ask("docker stack")).await);
    assert!(
        said.starts_with("Not asked: the person answered this on 22 Dec"),
        "{said}"
    );
    assert_eq!(asks_on_now(&now(&r, &c).await), 0);
    let gone = ai_conversation_for(&r, "ticket:todo:9");
    let said = text(&dispatch_tool(&r, Some(&gone), "ask_person", stack_ask("docker stack")).await);
    assert!(said.starts_with("Asked."), "{said}");
    assert_eq!(asks_on_now(&now(&r, &c).await), 1);
}

#[tokio::test]
async fn the_ai_reads_the_answers_for_its_work() {
    let r = rig();
    with_projects(&r, &["/r/slots", "/r/app"]);
    ai_everywhere(&r);
    let kept = r
        .app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let app = Scope::Project {
        machine: "hp".into(),
        path: "/r/app".into(),
    };
    r.app
        .answers
        .remember(answers::sample("docker stack", app, "App stack"))
        .unwrap();
    let id = ai_conversation_for(&r, SESSION_KEY);
    let said = text(&dispatch_tool(&r, Some(&id), "read_answers", json!({})).await);
    assert!(
        said.contains(&format!(
            "[{}] docker stack (slots on hp, 22 Dec): Slot 2 stack",
            kept.id
        )),
        "{said}"
    );
    assert!(!said.contains("App stack"), "{said}");
    let plain = text(
        &dispatch_tool(
            &r,
            None,
            "read_answers",
            json!({ "about": "Docker stack?" }),
        )
        .await,
    );
    assert!(
        plain.contains("App stack") && plain.contains("Slot 2 stack"),
        "{plain}"
    );
    let other =
        text(&dispatch_tool(&r, None, "read_answers", json!({ "about": "migrations" })).await);
    assert_eq!(other, "No answers are remembered for this work yet.");
    mcp_on(&r);
    let outside = tool_call(&r, "read_answers", json!({})).await;
    assert_eq!(outside["isError"], true, "{outside}");
    assert_eq!(text(&outside), "Only Dispatch reads remembered answers");
}

async fn ask_first(r: &Rig, c: &str) -> (String, serde_json::Value) {
    let id = ai_conversation_for(r, SESSION_KEY);
    dispatch_tool(r, Some(&id), "ask_person", stack_ask("docker stack")).await;
    let listed = now(r, c).await;
    (id, listed["asks"][0].clone())
}

fn stack_answered() -> Event {
    Event::Answered {
        question: "Which docker stack for this work?".into(),
        answer: "Slot 2 stack".into(),
    }
}

#[tokio::test]
async fn an_answer_is_remembered_at_once_with_an_activity_line() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let (id, card) = ask_first(&r, &c).await;
    let at = format!("/api/ai/asks/{id}/{}", card["about"].as_str().unwrap());
    let (status, body) = step_post(&r, &c, &at, json!({ "key": "slot2" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let kept = &r.app.answers.list()[0];
    assert_eq!(
        (
            kept.key.as_str(),
            kept.answer.as_str(),
            kept.choice.as_deref()
        ),
        ("docker stack", "Slot 2 stack", Some("slot2"))
    );
    assert_eq!(kept.scope, slots());
    assert_eq!(kept.conversation, id);
    let line = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.remembered")
        .unwrap();
    assert_eq!(line.who, Who::Ai);
    assert_eq!(line.answer, kept.id);
    assert_eq!(
        line.text,
        "The AI will remember your answer on docker stack for slots on hp"
    );
}

#[tokio::test]
async fn stop_asking_keeps_the_subject_off_now() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let (id, card) = ask_first(&r, &c).await;
    let at = format!(
        "/api/ai/asks/{id}/{}/dismiss",
        card["about"].as_str().unwrap()
    );
    let (status, body) = step_post(&r, &c, &at, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        step_post(&r, &c, &at, json!({})).await.0,
        StatusCode::CONFLICT
    );
    assert!(r.app.answers.list()[0].dismissed);
    assert_eq!(
        r.app.wakes.queued(SESSION_KEY),
        vec![Event::Dismissed {
            question: "Which docker stack for this work?".into()
        }]
    );
    let line = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.dismissed")
        .unwrap();
    assert_eq!(
        (line.who, line.text.as_str()),
        (
            Who::You,
            "You asked the AI not to ask about docker stack for slots on hp"
        )
    );
    let again = ai_conversation_for(&r, &format!("run:{}", ai_run(&r, WaitKind::Asking)));
    dispatch_tool(&r, Some(&again), "ask_person", stack_ask("docker stack")).await;
    assert_eq!(asks_on_now(&now(&r, &c).await), 0);
    let unknown = format!("/api/ai/asks/{id}/k9/dismiss");
    assert_eq!(
        step_post(&r, &c, &unknown, json!({})).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_card_says_where_the_answer_is_remembered() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let (_, card) = ask_first(&r, &c).await;
    let listed = now(&r, &c).await;
    let card_id = card["id"].as_str().unwrap();
    assert_eq!(listed["ask"][card_id]["remember_for"], "slots on hp");

    let r = rig();
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let (_, card) = ask_first(&r, &c).await;
    let listed = now(&r, &c).await;
    let card_id = card["id"].as_str().unwrap();
    assert_eq!(listed["ask"][card_id]["remember_for"], "hp");
}

#[tokio::test]
async fn a_written_answer_is_remembered_as_written() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let (id, card) = ask_first(&r, &c).await;
    let at = format!("/api/ai/asks/{id}/{}", card["about"].as_str().unwrap());
    let written = json!({ "text": "Use the slot 2 stack" });
    assert_eq!(step_post(&r, &c, &at, written).await.0, StatusCode::OK);
    let kept = &r.app.answers.list()[0];
    assert_eq!(
        (kept.answer.as_str(), kept.choice.as_deref()),
        ("Use the slot 2 stack", None)
    );
}

#[tokio::test]
async fn the_joined_ticket_wakes_with_the_answer() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    let (id, card) = ask_first(&r, &c).await;
    let run = ai_run(&r, WaitKind::Asking);
    let second = ai_conversation_for(&r, &format!("run:{run}"));
    dispatch_tool(&r, Some(&second), "ask_person", stack_ask("docker stack")).await;
    assert_eq!(r.app.dispatch.open_asks_in(&second), 1);
    let at = format!("/api/ai/asks/{id}/{}", card["about"].as_str().unwrap());
    assert_eq!(
        step_post(&r, &c, &at, json!({ "key": "slot2" })).await.0,
        StatusCode::OK
    );
    assert!(r
        .app
        .wakes
        .queued(&format!("run:{run}"))
        .contains(&stack_answered()));
    assert_eq!(r.app.dispatch.open_asks_in(&second), 0);
    assert_eq!(r.app.answers.list().len(), 1);
}

#[tokio::test]
async fn a_full_store_still_answers_and_says_it_did_not_remember() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    ai_everywhere(&r);
    let c = cookie(&r.app).await;
    for n in 0..answers::KEPT {
        let about = format!("s{n}");
        r.app
            .answers
            .remember(answers::sample(&about, Scope::Everywhere, "x"))
            .unwrap();
    }
    let (id, card) = ask_first(&r, &c).await;
    let at = format!("/api/ai/asks/{id}/{}", card["about"].as_str().unwrap());
    assert_eq!(
        step_post(&r, &c, &at, json!({ "key": "slot2" })).await.0,
        StatusCode::OK
    );
    assert_eq!(r.app.wakes.queued(SESSION_KEY), vec![stack_answered()]);
    let line = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.not_remembered")
        .unwrap();
    assert!(
        line.text
            .starts_with("Your answer on docker stack was used once and not remembered: "),
        "{}",
        line.text
    );
    assert!(
        line.text
            .ends_with("Delete some in Settings, Answers the AI remembers."),
        "{}",
        line.text
    );
    assert_eq!(r.app.answers.list().len(), answers::KEPT);
}

async fn call(
    r: &Rig,
    c: &str,
    method: &str,
    url: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let req = Request::builder()
        .method(method)
        .uri(url)
        .header(header::COOKIE, c)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, _, text) = super::send(&r.app, req).await;
    (
        status,
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn undo_after_an_edit_changes_nothing() {
    let r = rig();
    let c = cookie(&r.app).await;
    let kept = r
        .app
        .answers
        .remember(answers::sample(
            "docker stack",
            Scope::Everywhere,
            "Slot 2 stack",
        ))
        .unwrap();
    let edit = json!({ "answer": "Its own stack", "scope": { "level": "everywhere" } });
    assert_eq!(
        call(&r, &c, "PUT", &format!("/api/ai/answers/{}", kept.id), edit)
            .await
            .0,
        StatusCode::OK
    );
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/ai/answers/{}/undo", kept.id),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "You edited it since. Delete it in Settings if you want it gone."
    );
    assert_eq!(r.app.answers.list()[0].answer, "Its own stack");
}

#[tokio::test]
async fn settings_lists_edits_and_deletes_remembered_answers() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    let c = cookie(&r.app).await;
    let kept = r
        .app
        .answers
        .remember(answers::sample("docker stack", slots(), "Slot 2 stack"))
        .unwrap();
    let (status, listed) = call(&r, &c, "GET", "/api/ai/answers", json!(null)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["answers"][0]["where"], "slots on hp");
    assert_eq!(listed["answers"][0]["day"], "22 Dec");
    assert_eq!(listed["answers"][0]["id"], kept.id.as_str());
    assert!(listed["problem"].is_null());
    assert!(listed["scopes"]
        .as_array()
        .unwrap()
        .contains(&json!({ "scope": { "level": "everywhere" }, "words": "everywhere" })));
    let at = format!("/api/ai/answers/{}", kept.id);
    let empty = json!({ "answer": "", "scope": { "level": "everywhere" } });
    assert_eq!(
        call(&r, &c, "PUT", &at, empty).await.0,
        StatusCode::BAD_REQUEST
    );
    let edit =
        json!({ "answer": "Its own stack", "scope": { "level": "machine", "machine": "hp" } });
    let (status, edited) = call(&r, &c, "PUT", &at, edit).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (edited["answer"].as_str(), edited["where"].as_str()),
        (Some("Its own stack"), Some("hp"))
    );
    assert_eq!(
        call(&r, &c, "DELETE", &at, json!(null)).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&r, &c, "DELETE", &at, json!(null)).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(r.app.answers.list().is_empty());
    let log = super::activity::logged(&r);
    for what in ["ai.answer_edited", "ai.forgot"] {
        let line = log.iter().find(|e| e.what == what).unwrap();
        assert_eq!(
            (line.who, line.answer.as_str()),
            (Who::You, kept.id.as_str())
        );
    }
    let edited = log.iter().find(|e| e.what == "ai.answer_edited").unwrap();
    assert_eq!(
        edited.text,
        "You changed the remembered answer on docker stack for hp"
    );
    let forgot = log.iter().find(|e| e.what == "ai.forgot").unwrap();
    assert_eq!(
        forgot.text,
        "You deleted the remembered answer on docker stack"
    );
}

#[tokio::test]
async fn undo_puts_back_the_answer_it_replaced() {
    let r = rig();
    let c = cookie(&r.app).await;
    r.app
        .answers
        .remember(answers::sample(
            "docker stack",
            Scope::Everywhere,
            "Slot 2 stack",
        ))
        .unwrap();
    let newer = r
        .app
        .answers
        .remember(answers::sample(
            "docker stack",
            Scope::Everywhere,
            "Its own stack",
        ))
        .unwrap();
    let (status, body) = call(
        &r,
        &c,
        "POST",
        &format!("/api/ai/answers/{}/undo", newer.id),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["restored"]["answer"], "Slot 2 stack");
    assert_eq!(r.app.answers.list()[0].answer, "Slot 2 stack");
    let forgot = super::activity::logged(&r)
        .into_iter()
        .find(|e| e.what == "ai.forgot")
        .unwrap();
    assert_eq!(
        forgot.text,
        "You undid the remembered answer on docker stack, and the earlier answer is back"
    );
    assert_eq!(forgot.answer, newer.id);
    assert_eq!(
        call(
            &r,
            &c,
            "POST",
            &format!("/api/ai/answers/{}/undo", newer.id),
            json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn an_edit_onto_a_subject_already_answered_there_is_refused() {
    let r = rig();
    with_projects(&r, &["/r/slots"]);
    let c = cookie(&r.app).await;
    r.app
        .answers
        .remember(answers::sample(
            "docker stack",
            Scope::Everywhere,
            "Slot 2 stack",
        ))
        .unwrap();
    let project = r
        .app
        .answers
        .remember(answers::sample("docker stack", slots(), "Its own stack"))
        .unwrap();
    let edit = json!({ "answer": "Its own stack", "scope": { "level": "everywhere" } });
    let (status, body) = call(
        &r,
        &c,
        "PUT",
        &format!("/api/ai/answers/{}", project.id),
        edit,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "You already have an answer on docker stack for everywhere"
    );
    assert_eq!(r.app.answers.get(&project.id).unwrap().scope, slots());
}
