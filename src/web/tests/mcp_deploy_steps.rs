use super::*;
use crate::deploy_steps::{Key, Origin, Status, Step, When, Work};
use chrono::Local;

const TEXT: &str = "Set MAIL_API_KEY in production";
const BACKFILL: &str = "Run rake users:backfill";
const SECRET: &str = "hunter2hunter2";

fn text(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn ticket() -> Key {
    Key::Ticket {
        id: "ENG-12".into(),
    }
}

fn steps(r: &Rig) -> Vec<Step> {
    let list = r.app.deploy_steps.list_of(&ticket());
    list.map(|l| l.steps).unwrap_or_default()
}

fn adding(text: &str) -> Value {
    json!({ "ticket": "eng-12", "text": text, "when": "before" })
}

fn by_you(r: &Rig, text: &str) -> String {
    let work = Work {
        ticket: "ENG-12".into(),
        ..Work::default()
    };
    let added = r.app.deploy_steps.add(
        &ticket(),
        &work,
        text,
        Some(When::After),
        &Origin::You,
        Local::now(),
    );
    added.unwrap().id
}

fn run_of(r: &Rig, conversation: &str) {
    use crate::pipeline::definition::Trigger;
    use crate::pipeline::record::{RunState, Subject};
    let cfg = r.app.config().unwrap();
    let library = r.app.pipelines.library();
    let mut def = library.copy_template("Implement my tickets", &cfg).unwrap();
    def.trigger = Trigger::Manual;
    let def = library.save(def, &cfg).unwrap();
    let started = r
        .app
        .pipelines
        .start(&def.id, vec![Subject::default()], "you");
    let mut run = started.unwrap().remove(0);
    run.state = RunState::Waiting;
    run.conversation = conversation.into();
    r.app.pipelines.put(run);
}

#[tokio::test]
async fn dispatch_adds_a_step_at_once() {
    let r = rig();
    let id = dispatch_conversation(&r).await;
    let result = dispatch_tool(&r, Some(&id), "add_deploy_step", adding(TEXT)).await;
    assert_eq!(result["isError"], false, "{result}");
    let added = steps(&r);
    assert_eq!(added.len(), 1, "{added:?}");
    let step = &added[0];
    assert_eq!(
        (step.text.as_str(), step.when, step.status, &step.from),
        (TEXT, When::Before, Status::Open, &Origin::Dispatch)
    );
    let card = last_event(&r, &id);
    assert_eq!(
        (&card["tool"], &card["status"]),
        (&json!("add_deploy_step"), &json!("auto"))
    );
    assert_eq!(card["input"]["on"], "ENG-12");

    r.app.stop.set("", Local::now()).unwrap();
    let result = dispatch_tool(&r, Some(&id), "add_deploy_step", adding(BACKFILL)).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        steps(&r).len(),
        2,
        "the emergency stop lets a reminder through"
    );
}

#[tokio::test]
async fn a_rule_can_make_adding_wait_or_refuse_it() {
    let r = rig();
    let id = dispatch_conversation(&r).await;
    set_rules(
        &r,
        "allow",
        json!([{ "action": "add_deploy_step", "approval": "prompt" }]),
    );
    let result = dispatch_tool(&r, Some(&id), "add_deploy_step", adding(TEXT)).await;
    assert_eq!(result["isError"], false, "{result}");
    assert!(text(&result).starts_with("Not run yet."), "{result}");
    let card = last_event(&r, &id);
    assert_eq!(card["status"], "pending");
    assert_eq!(
        (&card["input"]["text"], &card["input"]["on"]),
        (&json!(TEXT), &json!("ENG-12"))
    );
    assert!(steps(&r).is_empty());

    set_rules(
        &r,
        "ask",
        json!([{ "action": "add_deploy_step", "approval": "deny" }]),
    );
    let result = dispatch_tool(&r, Some(&id), "add_deploy_step", adding(TEXT)).await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).starts_with("Refused, not run"), "{result}");
    assert!(steps(&r).is_empty());
}

#[tokio::test]
async fn an_outside_client_adds_only_a_suggestion() {
    let r = rig();
    mcp_on(&r);
    let result = tool_call(&r, "add_deploy_step", adding(TEXT)).await;
    assert_eq!(result["isError"], false, "{result}");
    let added = steps(&r);
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!(
        (added[0].status, &added[0].from),
        (Status::Suggested, &Origin::Client)
    );
    assert_eq!(
        text(&result),
        format!(
            "Added as a suggestion, step {}, to the deploy steps of ENG-12. The user keeps or \
drops it in Yardbell. Do not add it again.",
            added[0].id
        )
    );
    assert_eq!(r.app.proposals.waiting(), 0, "it waits in no inbox");
}

#[tokio::test]
async fn a_deny_rule_refuses_an_outside_clients_add() {
    let r = rig();
    mcp_on(&r);
    set_rules(
        &r,
        "ask",
        json!([{ "action": "add_deploy_step", "approval": "deny" }]),
    );
    let result = tool_call(&r, "add_deploy_step", adding(TEXT)).await;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).starts_with("Refused, not run"), "{result}");
    assert!(steps(&r).is_empty());
}

#[tokio::test]
async fn an_added_step_says_a_value_was_taken_out() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = dispatch_conversation(&r).await;
    let named = |key: &str| format!("Set {key}=abc123 in production");
    let without = |key: &str| format!("Set {key} in production");
    let step_of = |r: &Rig, text: &str| {
        let found = steps(r).into_iter().find(|s| s.text == text);
        found.unwrap_or_else(|| panic!("no step {text}: {:?}", steps(r)))
    };

    let result = dispatch_tool(
        &r,
        Some(&id),
        "add_deploy_step",
        adding(&named("MAIL_API_KEY")),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let card = last_event(&r, &id);
    assert_eq!(card["input"]["text"], without("MAIL_API_KEY"), "{card}");
    assert!(!card.to_string().contains("abc123"), "{card}");
    assert!(
        step_of(&r, &without("MAIL_API_KEY")).masked,
        "added at once"
    );

    set_rules(
        &r,
        "allow",
        json!([{ "action": "add_deploy_step", "approval": "prompt" }]),
    );
    dispatch_tool(
        &r,
        Some(&id),
        "add_deploy_step",
        adding(&named("STRIPE_SECRET")),
    )
    .await;
    let card = last_event(&r, &id);
    assert_eq!(card["status"], "pending", "{card}");
    let url = format!(
        "/dispatch/conversations/{id}/actions/{}",
        card["id"].as_str().unwrap()
    );
    let (status, done) = step_post(&r, &c, &url, json!({ "decision": "approve" })).await;
    assert_eq!(
        (status, &done["result"]["ok"]),
        (StatusCode::OK, &json!(true)),
        "{done}"
    );
    assert!(
        step_of(&r, &without("STRIPE_SECRET")).masked,
        "added on approval"
    );

    mcp_on(&r);
    let result = tool_call(&r, "add_deploy_step", adding(&named("SENTRY_TOKEN"))).await;
    assert_eq!(result["isError"], false, "{result}");
    let suggested = step_of(&r, &without("SENTRY_TOKEN"));
    assert_eq!(suggested.status, Status::Suggested);
    assert!(suggested.masked, "suggested by a client");

    dispatch_tool(&r, Some(&id), "add_deploy_step", adding(BACKFILL)).await;
    let card = last_event(&r, &id);
    let (status, _) = step_post(
        &r,
        &c,
        &format!(
            "/dispatch/conversations/{id}/actions/{}",
            card["id"].as_str().unwrap()
        ),
        json!({ "decision": "approve" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!step_of(&r, BACKFILL).masked, "nothing was taken out");
}

#[tokio::test]
async fn a_runs_own_turn_cannot_add_or_tick_a_deploy_step() {
    let r = rig();
    let id = dispatch_conversation(&r).await;
    set_rules(&r, "allow", json!([]));
    run_of(&r, &id);
    let step = by_you(&r, BACKFILL);
    for (tool, args) in [
        ("add_deploy_step", adding(TEXT)),
        ("tick_deploy_step", json!({ "id": step })),
    ] {
        let result = dispatch_tool(&r, Some(&id), tool, args).await;
        assert_eq!(result["isError"], true, "{tool}: {result}");
        assert!(
            text(&result).contains(
                "pipelines, runs, deploy steps, the To do list or anything in an integration"
            ),
            "{result}"
        );
    }
    let kept = steps(&r);
    assert_eq!((kept.len(), kept[0].status), (1, Status::Open));
}

#[tokio::test]
async fn ticking_waits_for_the_person_by_default() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = dispatch_conversation(&r).await;
    let step = by_you(&r, BACKFILL);
    let result = dispatch_tool(&r, Some(&id), "tick_deploy_step", json!({ "id": step })).await;
    assert!(text(&result).starts_with("Not run yet."), "{result}");
    let card = last_event(&r, &id);
    assert_eq!(
        card["input"],
        json!({ "id": step, "done": true, "text": BACKFILL, "on": "ENG-12" })
    );
    assert_eq!(steps(&r)[0].status, Status::Open);

    let url = format!(
        "/dispatch/conversations/{id}/actions/{}",
        card["id"].as_str().unwrap()
    );
    let (status, done) = step_post(&r, &c, &url, json!({ "decision": "approve" })).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["result"]["ok"], true, "{done}");
    assert_eq!(steps(&r)[0].status, Status::Done);

    let unknown = dispatch_tool(
        &r,
        Some(&id),
        "tick_deploy_step",
        json!({ "id": "zzzz9999" }),
    )
    .await;
    assert_eq!(unknown["isError"], true, "{unknown}");
    assert!(
        text(&unknown).contains("there is no deploy step zzzz9999; deploy_steps lists them"),
        "{unknown}"
    );
}

#[tokio::test]
async fn only_dispatch_ticks() {
    let r = rig();
    mcp_on(&r);
    let step = by_you(&r, BACKFILL);
    let result = tool_call(&r, "tick_deploy_step", json!({ "id": step })).await;
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(
        text(&result),
        "only Dispatch ticks a deploy step, through a step the user approves; the user ticks it \
in Yardbell"
    );
    assert_eq!(steps(&r)[0].status, Status::Open);
}

#[tokio::test]
async fn steps_are_read_with_values_swept() {
    let r = rig();
    let id = dispatch_conversation(&r).await;
    let step = by_you(&r, &format!("door code {SECRET}"));
    let mut secrets = r.app.secrets().unwrap();
    secrets.set("door", SECRET, chrono::Utc::now()).unwrap();
    secrets.save().unwrap();
    let hidden = "door code (hidden)";
    for args in [json!({ "ticket": "ENG-12" }), json!({})] {
        let result = dispatch_tool(&r, Some(&id), "deploy_steps", args.clone()).await;
        assert_eq!(result["isError"], false, "{args}: {result}");
        assert!(!text(&result).contains(SECRET), "{result}");
        let read: Value = serde_json::from_str(&text(&result)).unwrap();
        assert_eq!(read["lists"][0]["steps"][0]["text"], hidden, "{read}");
        assert_eq!(read["more"], 0, "{read}");
    }
    dispatch_tool(&r, Some(&id), "tick_deploy_step", json!({ "id": step })).await;
    assert_eq!(last_event(&r, &id)["input"]["text"], hidden);
}

#[tokio::test]
async fn the_mcp_instructions_name_the_deploy_step_tools() {
    let r = rig();
    mcp_on(&r);
    let (_, body) = mcp(
        &r.app,
        Some("yb_secret"),
        None,
        rpc("initialize", json!({})),
    )
    .await;
    let said = body["result"]["instructions"].as_str().unwrap();
    for name in ["deploy_steps", "add_deploy_step", "tick_deploy_step"] {
        let word = regex::Regex::new(&format!(r"\b{name}\b")).unwrap();
        assert!(word.is_match(said), "{name} is not named: {said}");
    }
}
