use super::*;
use serde_json::json;

async fn progress_of(r: &Rig, c: &str, id: &str) -> serde_json::Value {
    let url = format!("/dispatch/conversations/{id}");
    let (status, body) = get_json(r, url, c.to_string()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["progress"].clone()
}

#[tokio::test]
async fn a_conversation_comes_with_the_progress_of_what_it_started() {
    let r = rig();
    let c = cookie(&r.app).await;
    let id = dispatch_conversation(&r).await;
    assert_eq!(progress_of(&r, &c, &id).await, json!([]));

    r.app.dispatch.record(
        &id,
        "start_session",
        json!({ "machine": "hp", "prompt": "Fix the inbox" }),
        None,
        None,
        &Ok(json!({ "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2" })),
    );
    let mut run = crate::pipeline::engine::tests::run_of("Implement my tickets");
    run.conversation = id.clone();
    run.state = crate::pipeline::record::RunState::Running;
    run.step = "implement".into();
    r.app.pipelines.put(run);

    let all = progress_of(&r, &c, &id).await;
    let told: Vec<_> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (&p["kind"], &p["name"], &p["title"], &p["now"], &p["open"]))
        .collect();
    assert_eq!(
        told,
        [
            (
                &json!("run"),
                &json!("Implement my tickets"),
                &json!("COM-1 Fix the login"),
                &json!("Implement"),
                &json!(true)
            ),
            (
                &json!("session"),
                &json!("hp-eng-1301"),
                &json!("Fix the inbox"),
                &json!("Idle"),
                &json!(true)
            ),
        ]
    );
    assert_eq!(
        all[0]["stages"][0],
        json!({ "name": "Implement", "state": "now" })
    );
}
