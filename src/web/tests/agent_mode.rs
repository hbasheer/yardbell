use super::*;
use crate::agent_mode::Mode;

async fn post(r: &Rig, url: &str, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let c = cookie(&r.app).await;
    let (status, _, text) = post_json(&r.app, &c, url, &body.to_string()).await;
    (status, serde_json::from_str(&text).unwrap_or(json!(text)))
}

fn yml(r: &Rig) -> std::path::PathBuf {
    r._dir.path().join("yardbell.yml")
}

fn with_projects(r: &Rig, paths: &[&str]) {
    let mut cfg = Config::load(&yml(r)).unwrap();
    for p in paths {
        cfg.projects.add("hp", p);
    }
    cfg.save(&yml(r)).unwrap();
}

fn answer(result: &serde_json::Value) -> serde_json::Value {
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    serde_json::from_str(text).unwrap_or(json!(text))
}

#[tokio::test]
async fn the_mode_is_saved_for_one_project() {
    let r = rig();
    with_projects(&r, &["/r/web", "/r/app"]);
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "ai" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["mode"], "ai");
    assert_eq!(body["kept"], 0);
    let text = std::fs::read_to_string(yml(&r)).unwrap();
    assert_eq!(text.matches("mode: ai").count(), 1, "{text}");
    let cfg = Config::load(&yml(&r)).unwrap();
    let web = cfg.projects.get("hp:/r/web").unwrap();
    assert_eq!(web.mode, Mode::Ai);
    assert_eq!(cfg.projects.get("hp:/r/app").unwrap().mode, Mode::Human);

    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "human" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["mode"], "human");
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("mode:"));
}

#[tokio::test]
async fn an_unknown_project_or_mode_is_refused() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/none", "mode": "ai" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body.to_string().contains("there is no such project"),
        "{body}"
    );
    let (status, body) = post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "robot" }),
    )
    .await;
    assert!(status.is_client_error(), "{status} {body}");
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("mode:"));
}

#[tokio::test]
async fn dispatch_cannot_change_a_mode() {
    let r = rig();
    with_projects(&r, &["/r/web"]);
    for area in ["projects", "agent_mode"] {
        let value = json!({ "added": [{ "machine": "hp", "path": "/r/web", "mode": "ai" }] });
        let err = crate::mcp_change::apply(&r.app.settings, area, value, &[]).unwrap_err();
        assert!(
            err.contains("cannot be changed through tools"),
            "{area}: {err}"
        );
    }
    assert!(!std::fs::read_to_string(yml(&r)).unwrap().contains("mode:"));
}

#[tokio::test]
async fn dispatch_reads_the_modes() {
    let r = rig();
    with_projects(&r, &["/r/web", "/r/app"]);
    post(
        &r,
        "/api/projects/mode",
        json!({ "id": "hp:/r/web", "mode": "ai" }),
    )
    .await;
    mcp_on(&r);
    let result = tool_call(&r, "read_settings", json!({ "area": "agent_mode" })).await;
    assert_eq!(result["isError"], false, "{result}");
    let value = &answer(&result)["value"];
    let projects = value["projects"].as_array().unwrap();
    let web = projects.iter().find(|p| p["path"] == "/r/web").unwrap();
    assert_eq!(web["mode"], "ai");
    assert_eq!(web["machine"], "hp");
    assert_eq!(web["name"], "web");
    let app = projects.iter().find(|p| p["path"] == "/r/app").unwrap();
    assert_eq!(app["mode"], "human");
    assert_eq!(value["paused"], false);
    assert_eq!(
        value["change_in"],
        "Settings, Agent mode. Only the person changes it."
    );
}

#[test]
fn dispatch_has_no_tool_that_hands_over_or_pauses() {
    for tool in crate::mcp::tools() {
        let name = tool["name"].as_str().unwrap();
        for word in ["take_over", "hand", "pause", "mode", "resume"] {
            assert!(!name.contains(word), "{name} has {word}");
        }
    }
}
