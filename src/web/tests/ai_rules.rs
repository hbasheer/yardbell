use super::agent_mode::SLOT;
use super::ai::text;
use super::ai_cleanup::{
    an_ai_item, clean, done, refused, remove, shown, started_in, stop, with, WORKTREE,
};
use super::*;
use crate::ai::rules::text_of;
use crate::journal::Who;
use crate::snapshot::Activity;
use chrono::Local;

async fn post_rules(r: &Rig, value: &serde_json::Value) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    let (status, _, body) = post_json(&r.app, &c, "/api/ai-rules", &value.to_string()).await;
    (status, serde_json::from_str(&body).unwrap_or(json!(body)))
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
        off.stop_sessions = false;
        app.settings.set_ai_rules(off).unwrap();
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
