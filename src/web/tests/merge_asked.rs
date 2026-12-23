use super::*;

const MERGE: &str = "/sessions/hp/hp-eng-1301/merge";
const SESSION: &str = "hp:hp-eng-1301";
const PATH: &str = "/r/slots/slot2";

fn pull_json(number: u64, review: &str) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&ready_pull_json("abc")).unwrap();
    v["number"] = json!(number);
    v["url"] = json!(format!("https://github.com/acme/app/pull/{number}"));
    v["reviewDecision"] = json!(review);
    v.to_string()
}

fn view_of(json: &str) -> crate::pulls::PullView {
    crate::pulls::PullView::from(&crate::pulls::github::parse_view(json).unwrap())
}

// What the pull requests' poll leaves in the state when the session's agent asked to merge the
// pull request of a branch.
fn asked(r: &Rig, what: &str, branch: &str, pull: &str) {
    let mut snap = r.app.state.snapshot("hp").unwrap();
    snap.merge_asked.insert(
        SESSION.into(),
        crate::fence::MergeAsked {
            at: 1_700_000_000,
            what: what.into(),
            repo: String::new(),
            folder: PATH.into(),
        },
    );
    r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
    let key = ("hp".to_string(), PATH.to_string(), branch.to_string());
    r.app
        .state
        .set_asked([(SESSION.to_string(), Ok(key.clone()))].into());
    r.app.state.set_pulls([(key, view_of(pull))].into());
}

fn high_risk(r: &Rig) {
    r.fake.stub(
        "gh pr view 'eng-1301-inbox'",
        Output::ok_with(&pull_json(12, "REVIEW_REQUIRED")),
    );
    r.fake.stub(
        "pulls/12/files",
        Output::ok_with(&changed_file("db/migrate/20261221_add_payments.rb", 12)),
    );
    r.fake.stub("gh pr merge", Output::ok_with(""));
}

#[tokio::test]
async fn a_second_tap_merges_a_high_risk_pull() {
    let r = rig();
    let c = cookie(&r.app).await;
    high_risk(&r);
    let (status, body) = step_post(&r, &c, MERGE, json!({ "head": "abc" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["risk"]["level"], "high", "{body}");
    assert!(
        body["risk"]["reasons"][0]
            .as_str()
            .unwrap()
            .starts_with("migration"),
        "{body}"
    );
    assert!(body["error"]
        .as_str()
        .unwrap()
        .contains("needs an approval"));
    assert!(!ran(&r, "gh pr merge"));

    let (status, body) = step_post(&r, &c, MERGE, json!({ "head": "abc", "sure": true })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(ran(&r, "gh pr merge 12"));
}

#[tokio::test]
async fn a_tool_cannot_be_sure() {
    let r = rig();
    high_risk(&r);
    let asked =
        json!({ "machine": "hp", "name": "hp-eng-1301", "head": "abc", "sure": true, "tap": true });
    let read: crate::web::worktrees_api::MergePull = serde_json::from_value(asked.clone()).unwrap();
    assert!(!read.sure && !read.tap, "only the route sets them");
    let refused = crate::web::worktrees_api::run_tool(&r.app, "merge_pull", asked)
        .await
        .unwrap_err();
    assert_eq!(refused.1, "The pull request #12 is not approved");
    assert!(!ran(&r, "gh pr merge"));
}

#[tokio::test]
async fn an_asked_merge_of_another_branch_merges_that_one() {
    let r = rig();
    let c = cookie(&r.app).await;
    let other = pull_json(13, "APPROVED");
    asked(&r, "13", "eng-9", &other);
    r.fake.stub("gh pr view 'eng-9'", Output::ok_with(&other));
    r.fake.stub("gh pr merge", Output::ok_with(""));
    r.fake.stub("tmux", Output::ok_with(""));
    let (status, body) = step_post(&r, &c, MERGE, json!({ "head": "abc", "number": 13 })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["branch"], "eng-9");
    assert!(ran(&r, "gh pr merge 13"));
    assert!(
        !ran(&r, "gh pr view 'eng-1301-inbox'"),
        "its own is left alone"
    );

    let (status, body) = step_post(&r, &c, MERGE, json!({ "head": "abc", "number": 14 })).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn the_session_hears_that_it_was_merged() {
    let r = rig();
    let c = cookie(&r.app).await;
    let own = pull_json(12, "APPROVED");
    asked(&r, "", "eng-1301-inbox", &own);
    r.fake
        .stub("gh pr view 'eng-1301-inbox'", Output::ok_with(&own));
    r.fake.stub("gh pr merge", Output::ok_with(""));
    r.fake.stub("tmux", Output::ok_with(""));
    let (status, body) = step_post(&r, &c, MERGE, json!({ "head": "abc" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        r.fake
            .inputs()
            .contains(&Some("Pull request #12 is merged.".to_string())),
        "{:?}",
        r.fake.inputs()
    );
}
