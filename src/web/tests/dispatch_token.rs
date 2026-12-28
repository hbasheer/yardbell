use super::*;
use std::net::SocketAddr;

async fn asked(
    r: &Rig,
    token: &str,
    from: Option<&str>,
    header: Option<(&str, &str)>,
    body: Value,
) -> (StatusCode, Value) {
    let mut req = Request::post("/mcp")
        .header(header::HOST, "localhost:4000")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some((name, value)) = header {
        req = req.header(name, value);
    }
    let mut req = req.body(Body::from(body.to_string())).unwrap();
    if let Some(from) = from {
        let from: SocketAddr = from.parse().unwrap();
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo(from));
    }
    let (status, _, text) = send(&r.app, req).await;
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn call(name: &str, args: Value) -> Value {
    rpc("tools/call", json!({ "name": name, "arguments": args }))
}

fn answering(r: &Rig, title: &str) -> (String, String) {
    let id = r.app.dispatch.open_conversation(title);
    r.app.dispatch.pretend_running(&id, true);
    let token = r.app.dispatch.token_of(&id).unwrap();
    (id, token)
}

#[tokio::test]
async fn a_token_ends_with_its_turn_and_the_next_turn_has_another() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    let bodies = || {
        [
            rpc("tools/list", json!({})),
            call("list_conversations", json!({})),
            call("add_todo", json!({ "title": "Late" })),
        ]
    };
    for stopped in [true, false] {
        let (id, token) = answering(&r, "plain");
        let (status, body) = asked(&r, &token, None, None, bodies()[1].clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["result"]["isError"], false, "{body}");
        match stopped {
            true => r.app.dispatch.stop(&id),
            false => r.app.dispatch.pretend_running(&id, false),
        }
        for on in [false, true] {
            if on {
                mcp_on(&r);
            }
            for body in bodies() {
                let named = Some(("x-yardbell-conversation", id.as_str()));
                for header in [None, named] {
                    let (status, said) = asked(&r, &token, None, header, body.clone()).await;
                    assert!(
                        [StatusCode::UNAUTHORIZED, StatusCode::NOT_FOUND].contains(&status),
                        "{status} {said}"
                    );
                }
            }
        }
        r.app.dispatch.pretend_running(&id, true);
        assert_ne!(r.app.dispatch.token_of(&id).unwrap(), token);
        let (status, _) = asked(&r, &token, None, None, bodies()[1].clone()).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "the next turn has its own"
        );
        assert_eq!(event_count(&r, &id), 0);
        r.app.dispatch.pretend_running(&id, false);
    }
}

#[tokio::test]
async fn a_token_acts_only_for_its_own_conversation() {
    let r = rig();
    let (mine, token) = answering(&r, "mine");
    let (other, _) = answering(&r, "other");
    let named = Some(("x-yardbell-conversation", other.as_str()));
    let stop = call("stop_session", json!({ "machine": "hp", "name": "hp-x" }));
    let (status, body) = asked(&r, &token, None, named, stop).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(r.app.dispatch.pending(&mine).len(), 1, "{body}");
    assert!(r.app.dispatch.pending(&other).is_empty());
}

#[tokio::test]
async fn a_token_works_only_from_the_machine_yardbell_runs_on() {
    let r = rig();
    let outside = mcp_on(&r);
    let (_, token) = answering(&r, "plain");
    let ping = || rpc("ping", json!({}));
    for from in ["127.0.0.1:5000", "[::1]:5000", "[::ffff:127.0.0.1]:5000"] {
        let (status, _) = asked(&r, &token, Some(from), None, ping()).await;
        assert_eq!(status, StatusCode::OK, "{from}");
    }
    let through = Some(("x-forwarded-for", "100.64.0.9"));
    for (from, header) in [
        ("100.64.0.9:5000", None),
        ("[::ffff:100.64.0.9]:5000", None),
        ("127.0.0.1:5000", through),
    ] {
        let (status, _) = asked(&r, &token, Some(from), header, ping()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{from}");
        let (status, _) = asked(&r, &outside, Some(from), header, ping()).await;
        assert_eq!(status, StatusCode::OK, "other clients may call from {from}");
    }
}

#[tokio::test]
async fn a_call_at_work_when_the_turn_ends_is_finished_and_recorded() {
    let r = rig();
    set_rules(&r, "allow", json!([]));
    r.fake.stub("tmux new", Output::ok_with("hp-eng-1301\n"));
    let (id, token) = answering(&r, "plain");
    let (app, ended) = (Arc::downgrade(&r.app), id.clone());
    r.fake.when("tmux new", move || {
        app.upgrade()
            .unwrap()
            .dispatch
            .pretend_running(&ended, false);
    });
    let start = json!({ "machine": "hp", "folder": "slot2" });
    let (status, body) = asked(&r, &token, None, None, call("start_session", start)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], false, "{body}");
    assert!(!r.app.dispatch.is_running(&id));
    let recorded = last_event(&r, &id);
    assert_eq!(
        (&recorded["role"], &recorded["tool"]),
        (&json!("action"), &json!("start_session")),
        "{recorded}"
    );
}
