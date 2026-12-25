use super::agent_mode::SLOT;
use super::ai::text;
use super::ai_cleanup::{
    an_ai_item, clean, done, refused, remove, show_at, shown, started_in, stop, with, WORKTREE,
};
use super::*;
use crate::ai::rules::text_of;
use crate::journal::Who;
use crate::snapshot::Activity;
use chrono::Local;

async fn post_body(r: &Rig, body: &serde_json::Value) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    let (status, _, body) = post_json(&r.app, &c, "/api/ai-rules", &body.to_string()).await;
    (status, serde_json::from_str(&body).unwrap_or(json!(body)))
}

// As Settings saves them: with the rules it showed before the change.
async fn post_rules(r: &Rig, value: &serde_json::Value) -> (StatusCode, serde_json::Value) {
    let seen = listed(r).await["seen"].clone();
    post_body(r, &json!({ "seen": seen, "rules": value })).await
}

async fn rules(r: &Rig, value: serde_json::Value) {
    let (status, body) = post_rules(r, &value).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn listed(r: &Rig) -> serde_json::Value {
    let c = cookie(&r.app).await;
    let req = Request::get("/api/ai-rules")
        .header(header::COOKIE, c)
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(&r.app, req).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn by_rule(result: &serde_json::Value, key: &str) {
    refused(result, &format!("the AI rule \"{}\"", text_of(key)));
}

fn went(result: &serde_json::Value) {
    assert_eq!(result["isError"], false, "{result}");
    assert!(!text(result).starts_with("Not run yet"), "{result}");
}

fn saved(r: &Rig) -> crate::ai::rules::AiRules {
    r.app.config().unwrap().ai_rules
}

#[tokio::test]
async fn settings_list_every_rule_on_with_a_warning_at_the_two_that_can_lose_work() {
    let r = rig();
    let shown = listed(&r).await;
    let built_in = shown["built_in"].as_array().unwrap();
    assert_eq!(built_in.len(), 7, "{shown}");
    for rule in built_in {
        assert_eq!(rule["on"], true, "{rule}");
        let warned = !rule["warning"].as_str().unwrap().is_empty();
        let key = rule["key"].as_str().unwrap();
        assert_eq!(
            warned,
            ["own_only", "nothing_unsaved"].contains(&key),
            "{rule}"
        );
        assert_eq!(rule["text"], text_of(key));
    }
    assert_eq!(shown["added"], json!([]));
}

#[tokio::test]
async fn the_ai_stops_no_session_while_its_rule_is_off() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "stop_sessions": false })).await;
    by_rule(&stop(&r, &conversation, &name).await, "stop_sessions");
    assert!(!ran(&r, "kill-session"));
    rules(&r, json!({})).await;
    went(&stop(&r, &conversation, &name).await);
    assert!(ran(&r, &format!("kill-session -t '={name}'")));
}

#[tokio::test]
async fn the_ai_removes_no_worktree_while_its_rule_is_off() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    went(&stop(&r, &conversation, &name).await);
    shown(&r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    rules(&r, json!({ "remove_worktrees": false })).await;
    by_rule(
        &remove(&r, &conversation, WORKTREE).await,
        "remove_worktrees",
    );
    assert!(!ran(&r, "git worktree remove"));
    rules(&r, json!({})).await;
    went(&remove(&r, &conversation, WORKTREE).await);
    assert!(ran(&r, &format!("git worktree remove '{WORKTREE}'")));
}

#[tokio::test]
async fn with_typing_off_the_ai_still_stops_a_session_nobody_typed_in() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "after_typing": false })).await;
    went(&stop(&r, &conversation, &name).await);
}

#[tokio::test]
async fn with_typing_off_the_ai_leaves_a_session_and_worktree_the_person_typed_in() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    let cfg = r.app.config().unwrap();
    r.app.typed_in(&cfg, "hp", &name);
    rules(&r, json!({ "after_typing": false })).await;
    by_rule(&stop(&r, &conversation, &name).await, "after_typing");
    assert!(!ran(&r, "kill-session"));
    shown(&r, &name, None);
    r.app.state.touch();
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    by_rule(&remove(&r, &conversation, WORKTREE).await, "after_typing");
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn with_ownership_off_the_ai_may_stop_a_session_it_did_not_start() {
    let r = rig();
    let (id, conversation, _) = an_ai_item(&r).await;
    r.app.fenced.mark("hp", SLOT, Local::now()).unwrap();
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "own_only": false })).await;
    went(&stop(&r, &conversation, SLOT).await);
    assert!(ran(&r, &format!("kill-session -t '={SLOT}'")));
}

#[tokio::test]
async fn with_ownership_off_a_session_the_person_has_is_left_while_typing_is_off() {
    let r = rig();
    let (id, conversation, _) = an_ai_item(&r).await;
    r.app.fenced.mark("hp", SLOT, Local::now()).unwrap();
    r.app
        .hands
        .mine(&format!("session:hp:{SLOT}"), Local::now())
        .unwrap();
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "own_only": false, "after_typing": false })).await;
    by_rule(&stop(&r, &conversation, SLOT).await, "after_typing");
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn with_ownership_on_the_ai_stops_no_session_it_did_not_start_and_names_the_rule() {
    let r = rig();
    let (id, conversation, _) = an_ai_item(&r).await;
    r.app.fenced.mark("hp", SLOT, Local::now()).unwrap();
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    by_rule(&stop(&r, &conversation, SLOT).await, "own_only");
}

#[tokio::test]
async fn with_ownership_off_the_ai_may_remove_a_worktree_that_was_there_before() {
    let r = rig();
    let (id, conversation) = super::ai_takes::taken_item(&r).await;
    let name = started_in(&r, &conversation, &format!("ticket:todo:{id}"), false).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    went(&stop(&r, &conversation, &name).await);
    shown(&r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    by_rule(&remove(&r, &conversation, WORKTREE).await, "own_only");
    rules(&r, json!({ "own_only": false })).await;
    went(&remove(&r, &conversation, WORKTREE).await);
    assert!(ran(&r, &format!("git worktree remove '{WORKTREE}'")));
}

#[tokio::test]
async fn with_finished_off_the_ai_stops_before_the_item_is_done() {
    let r = rig();
    let (_, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    by_rule(&stop(&r, &conversation, &name).await, "finished");
    rules(&r, json!({ "finished": false })).await;
    went(&stop(&r, &conversation, &name).await);
}

// remove_worktree itself keeps a worktree a session runs in, for every tool.
#[tokio::test]
async fn with_idle_off_the_ai_stops_a_working_session_but_no_tool_removes_its_worktree() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    shown(&r, &name, Some(Activity::Active));
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    by_rule(&stop(&r, &conversation, &name).await, "idle");
    by_rule(&remove(&r, &conversation, WORKTREE).await, "idle");
    rules(&r, json!({ "idle": false })).await;
    let kept = remove(&r, &conversation, WORKTREE).await;
    assert_eq!(kept["isError"], true, "{kept}");
    assert!(text(&kept).contains("still runs"), "{kept}");
    assert!(!text(&kept).contains("AI rule"), "{kept}");
    assert!(!ran(&r, "git worktree remove"));
    went(&stop(&r, &conversation, &name).await);
}

// remove_worktree itself keeps a worktree with unsaved work, for every tool.
#[tokio::test]
async fn with_unsaved_off_the_ai_stops_with_changes_left_but_no_tool_removes_them() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake
        .stub("status --porcelain", with("DIRTY\t M src/inbox.rs\n"));
    done(&r, id);
    by_rule(&stop(&r, &conversation, &name).await, "nothing_unsaved");
    rules(&r, json!({ "nothing_unsaved": false })).await;
    went(&stop(&r, &conversation, &name).await);
    shown(&r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    let kept = remove(&r, &conversation, WORKTREE).await;
    assert_eq!(kept["isError"], true, "{kept}");
    assert!(text(&kept).contains("1 uncommitted change"), "{kept}");
    assert!(!text(&kept).contains("AI rule"), "{kept}");
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn a_rule_that_is_on_refuses_what_it_cannot_check() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    done(&r, id);
    r.fake.stub(
        "status --porcelain",
        Output::failed(128, "fatal: not a git repository"),
    );
    rules(&r, json!({ "own_only": false })).await;
    by_rule(&stop(&r, &conversation, &name).await, "nothing_unsaved");
    rules(&r, json!({ "nothing_unsaved": false })).await;
    went(&stop(&r, &conversation, &name).await);
    shown(&r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    by_rule(&remove(&r, &conversation, WORKTREE).await, "own_only");
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn with_ownership_off_the_ai_cannot_tell_who_typed_in_a_worktree_not_its_own() {
    let r = rig();
    let (id, conversation, _) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "own_only": false, "after_typing": false })).await;
    let other = "/r/slots/slot2-worktrees/other";
    by_rule(&remove(&r, &conversation, other).await, "after_typing");
    assert!(!ran(&r, "worktree remove"));
}

#[tokio::test]
async fn the_rules_are_read_again_at_the_end_of_the_check() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    let app = r.app.clone();
    r.fake.when("status --porcelain", move || {
        let mut off = app.config().unwrap().ai_rules;
        let seen = off.seen();
        off.stop_sessions = false;
        app.settings.set_ai_rules(&seen, off).unwrap();
    });
    by_rule(&stop(&r, &conversation, &name).await, "stop_sessions");
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn an_added_rule_refuses_asks_and_can_be_switched_off_edited_and_deleted() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    let rule = |on: bool, approval: &str| json!({ "added": [{ "on": on, "action": "stop_session", "machine": "hp", "approval": approval }] });
    rules(&r, rule(true, "deny")).await;
    refused(
        &stop(&r, &conversation, &name).await,
        "the AI rule \"The AI never stops a session on hp\"",
    );
    rules(&r, rule(true, "ask")).await;
    let asked = stop(&r, &conversation, &name).await;
    assert_eq!(asked["isError"], false, "{asked}");
    assert!(text(&asked).starts_with("Not run yet"), "{asked}");
    assert_eq!(r.app.dispatch.pending(&conversation).len(), 1);
    assert!(!ran(&r, "kill-session"));
    rules(&r, rule(false, "deny")).await;
    assert_eq!(listed(&r).await["added"][0]["on"], false);
    went(&stop(&r, &conversation, &name).await);
    rules(&r, json!({})).await;
    assert_eq!(listed(&r).await["added"], json!([]));
}

#[tokio::test]
async fn an_added_rule_for_a_folder_binds_the_removal_there() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    went(&stop(&r, &conversation, &name).await);
    shown(&r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    let added = json!({ "added": [{ "action": "remove_worktree", "folder": "/r/slots/slot2-worktrees", "approval": "deny" }] });
    rules(&r, added).await;
    refused(
        &remove(&r, &conversation, WORKTREE).await,
        "the AI rule \"The AI never removes a worktree in /r/slots/slot2-worktrees\"",
    );
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn settings_refuse_an_added_rule_the_server_could_not_keep() {
    let r = rig();
    for bad in [
        json!({ "added": [{ "action": "stop_session", "approval": "allow" }] }),
        json!({ "added": [{ "action": "merge_pull", "approval": "deny" }] }),
        json!({ "added": [{ "machine": "nowhere", "approval": "deny" }] }),
        json!({ "added": [{ "approval": "deny", "text": "be careful" }] }),
        json!({ "own": false }),
    ] {
        let (status, body) = post_rules(&r, &bad).await;
        assert_ne!(status, StatusCode::OK, "{bad}: {body}");
    }
    assert!(saved(&r).is_default());
}

#[tokio::test]
async fn each_change_the_person_makes_is_in_the_activity_log() {
    let r = rig();
    rules(
        &r,
        json!({ "own_only": false, "added": [{ "action": "remove_worktree", "approval": "deny" }] }),
    )
    .await;
    let lines: Vec<String> = super::activity::logged(&r)
        .into_iter()
        .filter(|e| e.what == "settings.changed" && e.area == "ai_rules")
        .inspect(|e| assert_eq!(e.who, Who::You, "{e:?}"))
        .map(|e| e.text)
        .collect();
    assert_eq!(
        lines,
        [
            format!("Turned off the AI rule \"{}\"", text_of("own_only")),
            "Added the AI rule \"The AI never removes a worktree\"".to_string(),
        ]
    );
}

#[tokio::test]
async fn no_dispatch_conversation_changes_the_ai_rules_even_as_a_card() {
    let r = rig();
    let id = dispatch_conversation(&r).await;
    for approval in ["allow", "ask"] {
        set_rules(
            &r,
            "allow",
            json!([{ "action": "change_settings", "approval": approval }]),
        );
        let change = json!({ "area": "ai_rules", "value": { "nothing_unsaved": false } });
        let result = dispatch_tool(&r, Some(&id), "change_settings", change).await;
        assert_eq!(result["isError"], true, "{result}");
        assert!(text(&result).contains("only the person"), "{result}");
        assert!(r.app.dispatch.pending(&id).is_empty());
    }
    assert!(saved(&r).is_default());
}

#[tokio::test]
async fn the_ai_cannot_change_its_own_rules() {
    let r = rig();
    let (_, conversation, _) = an_ai_item(&r).await;
    let change = json!({ "area": "ai_rules", "value": { "own_only": false } });
    let result = dispatch_tool(&r, Some(&conversation), "change_settings", change).await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("only the person"), "{result}");
    assert!(r.app.dispatch.pending(&conversation).is_empty());
    assert!(saved(&r).is_default());
}

#[tokio::test]
async fn an_outside_tool_cannot_change_the_ai_rules() {
    let r = rig();
    mcp_on(&r);
    let change = json!({ "area": "ai_rules", "value": { "idle": false } });
    let result = tool_call(&r, "change_settings", change).await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("only the person"), "{result}");
    assert!(saved(&r).is_default());
}

#[tokio::test]
async fn every_tool_may_read_the_ai_rules() {
    let r = rig();
    rules(&r, json!({ "idle": false })).await;
    mcp_on(&r);
    let id = dispatch_conversation(&r).await;
    let outside = tool_call(&r, "read_settings", json!({ "area": "ai_rules" })).await;
    let inside = dispatch_tool(
        &r,
        Some(&id),
        "read_settings",
        json!({ "area": "ai_rules" }),
    )
    .await;
    for read in [outside, inside] {
        assert_eq!(read["isError"], false, "{read}");
        let value: serde_json::Value = serde_json::from_str(&text(&read)).unwrap();
        let idle = value["value"]["built_in"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["key"] == "idle")
            .cloned()
            .unwrap();
        assert_eq!(idle["on"], false, "{value}");
        assert!(value["value"]["change_in"]
            .as_str()
            .unwrap()
            .contains("Only the person"));
    }
}

#[tokio::test]
async fn the_settings_route_takes_no_token_of_a_tool_and_no_other_site() {
    let r = rig();
    let token = mcp_on(&r);
    let body = json!({ "own_only": false }).to_string();
    for bearer in [token, r.app.dispatch.token().to_string()] {
        let req = Request::post("/api/ai-rules")
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.clone()))
            .unwrap();
        let (status, _, text) = send(&r.app, req).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{text}");
    }
    let c = cookie(&r.app).await;
    let req = Request::post("/api/ai-rules")
        .header(header::COOKIE, c)
        .header(header::ORIGIN, "http://evil.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let (status, _, text) = send(&r.app, req).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{text}");
    assert!(saved(&r).is_default());
}

#[tokio::test]
async fn no_other_save_of_the_settings_can_change_the_ai_rules() {
    let r = rig();
    let err = r
        .app
        .settings
        .change(|cfg| {
            cfg.ai_rules.own_only = false;
            Ok(())
        })
        .unwrap_err();
    assert!(err.contains("only the person"), "{err}");
    rules(&r, json!({ "idle": false })).await;
    r.app.settings.set_triggers(Vec::new()).unwrap();
    assert!(!saved(&r).idle, "another save keeps the rules as they are");
}

#[tokio::test]
async fn a_save_from_a_tab_that_missed_a_change_or_an_undo_is_refused() {
    let r = rig();
    let first = listed(&r).await["seen"].clone();
    assert_eq!(
        super::agent_mode::state(&r).await["ai"]["rules_seen"],
        first
    );
    let (status, body) = post_body(&r, &json!({ "seen": first, "rules": { "idle": false } })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after = body["seen"].clone();
    assert_ne!(after, first);
    assert_eq!(
        super::agent_mode::state(&r).await["ai"]["rules_seen"],
        after
    );

    // A second tab opened before that change still shows every rule on.
    let stale = json!({ "seen": first, "rules": { "stop_sessions": false } });
    let (status, body) = post_body(&r, &stale).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains("changed since"), "{body}");
    assert!(!saved(&r).idle && saved(&r).stop_sessions);

    let c = cookie(&r.app).await;
    let (status, _, body) = post_json(&r.app, &c, "/api/settings/undo", "{}").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(saved(&r).is_default());
    assert_eq!(
        super::agent_mode::state(&r).await["ai"]["rules_seen"],
        first
    );
    let missed_undo = json!({ "seen": after, "rules": { "idle": false, "finished": false } });
    let (status, body) = post_body(&r, &missed_undo).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(saved(&r).is_default());

    let (status, body) = post_body(&r, &json!({ "rules": { "idle": false } })).await;
    assert_ne!(status, StatusCode::OK, "{body}");
    assert!(saved(&r).is_default());
}

#[tokio::test]
async fn undoing_a_change_logs_each_ai_rule_it_put_back() {
    let r = rig();
    rules(
        &r,
        json!({ "stop_sessions": false, "added": [{ "action": "remove_worktree", "approval": "deny" }] }),
    )
    .await;
    let c = cookie(&r.app).await;
    let (status, _, body) = post_json(&r.app, &c, "/api/settings/undo", "{}").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines: Vec<String> = super::activity::logged(&r)
        .into_iter()
        .filter(|e| e.what == "settings.changed" && e.area == "ai_rules")
        .map(|e| e.text)
        .collect();
    assert_eq!(
        lines[2..],
        [
            format!(
                "Undo turned on the AI rule \"{}\"",
                text_of("stop_sessions")
            ),
            "Undo deleted the AI rule \"The AI never removes a worktree\"".to_string(),
        ],
        "{lines:?}"
    );
}

fn refusals(r: &Rig, tool: &str) -> Vec<crate::journal::Entry> {
    super::activity::logged(r)
        .into_iter()
        .filter(|e| e.what == "step.rejected" && e.tool == tool)
        .collect()
}

#[tokio::test]
async fn the_activity_log_names_the_ai_rule_that_refused() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "stop_sessions": false })).await;
    by_rule(&stop(&r, &conversation, &name).await, "stop_sessions");
    let added =
        json!({ "added": [{ "action": "stop_session", "machine": "hp", "approval": "deny" }] });
    rules(&r, added).await;
    refused(&stop(&r, &conversation, &name).await, "never stops");
    let logged = refusals(&r, "stop_session");
    assert_eq!(logged.len(), 2, "{logged:?}");
    for (entry, rule) in logged.iter().zip([
        text_of("stop_sessions").to_string(),
        "The AI never stops a session on hp".to_string(),
    ]) {
        assert_eq!(
            (entry.who, entry.why.as_str()),
            (Who::Ai, "ai_rule"),
            "{entry:?}"
        );
        assert!(
            entry
                .text
                .starts_with(&format!("The AI rule \"{rule}\" refused")),
            "{entry:?}"
        );
    }
}

#[tokio::test]
async fn the_card_an_ask_rule_makes_names_the_rule() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    let added =
        json!({ "added": [{ "action": "stop_session", "machine": "hp", "approval": "ask" }] });
    rules(&r, added).await;
    let asked = stop(&r, &conversation, &name).await;
    assert!(text(&asked).starts_with("Not run yet"), "{asked}");
    let pending: Vec<_> = r
        .app
        .dispatch
        .pending_steps()
        .into_iter()
        .filter(|(c, _)| *c == conversation)
        .collect();
    assert_eq!(pending.len(), 1);
    let why = pending[0].1["why"].as_str().unwrap_or_default();
    assert!(
        why.contains("your AI rule \"The AI asks you before it may stop a session on hp\""),
        "{:?}",
        pending[0]
    );
}

// The AI's own worktree, once its session is gone, with the ownership rule off so that a path
// written another way is not refused as not its own.
async fn a_worktree_left_to_remove(r: &Rig) -> String {
    let (id, conversation, name) = an_ai_item(r).await;
    r.fake.stub("status --porcelain", clean());
    done(r, id);
    went(&stop(r, &conversation, &name).await);
    shown(r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    rules(r, json!({ "own_only": false })).await;
    conversation
}

const WRITTEN: [&str; 4] = [
    "/r/slots/./slot2-worktrees/todo-work",
    "/r/slots/slot2-worktrees/other/../todo-work",
    "/r/slots/slot2-worktrees/todo-work/",
    "/r/slots/link-to-todo-work",
];

#[tokio::test]
async fn an_added_rule_binds_the_worktree_git_finds_however_the_path_is_written() {
    let r = rig();
    let conversation = a_worktree_left_to_remove(&r).await;
    let added = json!({ "own_only": false, "added": [{ "action": "remove_worktree", "folder": WORKTREE, "approval": "deny" }] });
    rules(&r, added).await;
    for path in WRITTEN {
        refused(
            &remove(&r, &conversation, path).await,
            &format!("the AI rule \"The AI never removes a worktree in {WORKTREE}\""),
        );
    }
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn a_human_place_keeps_the_worktree_git_finds_however_the_path_is_written() {
    let r = rig();
    let conversation = a_worktree_left_to_remove(&r).await;
    super::agent_mode::with_projects(&r, &[WORKTREE]);
    super::ai_takes::set_mode(
        &r,
        &format!("hp:{WORKTREE}"),
        crate::agent_mode::Mode::Human,
    );
    for path in WRITTEN {
        refused(&remove(&r, &conversation, path).await, "Human place");
    }
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn the_ai_removes_nothing_git_cannot_find() {
    let r = rig();
    let conversation = a_worktree_left_to_remove(&r).await;
    rules(&r, json!({ "own_only": false, "nothing_unsaved": false })).await;
    r.fake.restub(
        "status --porcelain",
        Output::ok_with("ERR not a folder: /r/slots/gone\n"),
    );
    refused(
        &remove(&r, &conversation, "/r/slots/gone").await,
        "Yardbell cannot tell which worktree /r/slots/gone is",
    );
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn a_human_place_keeps_a_session_whose_folder_is_elsewhere_than_kept() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    super::agent_mode::with_projects(&r, &["/r/elsewhere"]);
    super::ai_takes::set_mode(&r, "hp:/r/elsewhere", crate::agent_mode::Mode::Human);
    // The kept path is a link, and the system reports the session in the folder it points to.
    show_at(
        &r.app.state,
        &name,
        Some(Activity::Idle),
        "/r/elsewhere/todo-work",
        "todo-work",
    );
    refused(&stop(&r, &conversation, &name).await, "Human place");
    let added = json!({ "added": [{ "action": "stop_session", "folder": "/r/elsewhere", "approval": "deny" }] });
    rules(&r, added).await;
    super::ai_takes::set_mode(&r, "hp:/r/elsewhere", crate::agent_mode::Mode::Ai);
    refused(
        &stop(&r, &conversation, &name).await,
        "the AI rule \"The AI never stops a session in /r/elsewhere\"",
    );
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn the_ai_stops_no_session_whose_folder_it_cannot_see() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    rules(&r, json!({ "idle": false })).await;
    shown(&r, &name, None);
    refused(
        &stop(&r, &conversation, &name).await,
        &format!("Yardbell cannot tell where {name} works"),
    );
    assert!(!ran(&r, "kill-session"));
}

#[tokio::test]
async fn a_rule_for_a_repository_folder_covers_its_worktrees() {
    for folder in ["slot2", "/r/slots/slot2"] {
        let r = rig();
        let (id, conversation, name) = an_ai_item(&r).await;
        r.fake.stub("status --porcelain", clean());
        done(&r, id);
        show_at(
            &r.app.state,
            &name,
            Some(Activity::Idle),
            WORKTREE,
            "slot2-worktrees/todo-work",
        );
        let added = json!({ "added": [{ "folder": folder, "approval": "deny" }] });
        rules(&r, added).await;
        let rule = format!(
            "the AI rule \"The AI never stops a session or removes a worktree in {folder}\""
        );
        refused(&stop(&r, &conversation, &name).await, &rule);
        rules(&r, json!({})).await;
        went(&stop(&r, &conversation, &name).await);
        shown(&r, &name, None);
        rules(
            &r,
            json!({ "added": [{ "folder": folder, "approval": "deny" }] }),
        )
        .await;
        refused(&remove(&r, &conversation, WORKTREE).await, &rule);
        assert!(!ran(&r, "git worktree remove"), "{folder}");
    }
}

#[tokio::test]
async fn the_ai_removes_nothing_when_its_path_points_elsewhere_by_the_time_of_the_removal() {
    let r = rig();
    let (id, conversation, name) = an_ai_item(&r).await;
    r.fake.stub("status --porcelain", clean());
    done(&r, id);
    went(&stop(&r, &conversation, &name).await);
    shown(&r, &name, None);
    r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
    // A link at the path is pointed at another worktree once the AI's check has looked at it.
    let looked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (fake, seen) = (r.fake.clone(), looked.clone());
    r.fake.when("status --porcelain", move || {
        if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
            fake.restub(
                "status --porcelain",
                Output::ok_with(
                    "TOP\t/r/slots/slot2-worktrees/other\nMAIN\t/r/slots/slot2\nLINKED\nBRANCH\tother\n",
                ),
            );
        }
    });
    let result = remove(&r, &conversation, WORKTREE).await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        text(&result).contains(&format!("/r/slots/slot2-worktrees/other, not {WORKTREE}")),
        "{result}"
    );
    assert_eq!(looked.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert!(!ran(&r, "git worktree remove"));
}

#[tokio::test]
async fn a_rule_for_a_repository_folder_leaves_a_folder_that_only_starts_the_same() {
    const OTHER: &str = "/r/slots/slot20-worktrees/x";
    for folder in ["slot2", "/r/slots/slot2"] {
        let r = rig();
        let (id, conversation, _) = an_ai_item(&r).await;
        r.fake.stub("status --porcelain", clean());
        done(&r, id);
        let added =
            json!({ "own_only": false, "added": [{ "folder": folder, "approval": "deny" }] });
        rules(&r, added).await;
        // A session that works in slot20's worktree, not the AI's own in slot2's.
        show_at(
            &r.app.state,
            "hp-slot20-x",
            Some(Activity::Idle),
            OTHER,
            "slot20-worktrees/x",
        );
        went(&stop(&r, &conversation, "hp-slot20-x").await);
        show_at(
            &r.app.state,
            "hp-slot20-x",
            None,
            OTHER,
            "slot20-worktrees/x",
        );
        r.fake.restub(
            "status --porcelain",
            Output::ok_with(&format!(
                "TOP\t{OTHER}\nMAIN\t/r/slots/slot20\nLINKED\nBRANCH\tx\n"
            )),
        );
        r.fake.stub("worktree remove", Output::ok_with("REMOVED\n"));
        went(&remove(&r, &conversation, OTHER).await);
        assert!(
            ran(&r, &format!("git worktree remove '{OTHER}'")),
            "{folder}"
        );
    }
}
