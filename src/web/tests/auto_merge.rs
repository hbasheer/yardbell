use super::*;
use std::collections::HashSet;

const HEAD: &str = "abc";

fn unapproved(head: &str) -> String {
    let mut v: Value = serde_json::from_str(&ready_pull_json(head)).unwrap();
    v["reviewDecision"] = json!("REVIEW_REQUIRED");
    v.to_string()
}

// Reading deploy steps holds every head until its commits are read, which these tests leave out.
fn set_auto(r: &Rig, on: bool) {
    let mut pr = r.app.config().unwrap().pull_requests;
    pr.auto_merge_low = on;
    r.app.settings.set_pull_requests(pr).unwrap();
    suggest_steps(r, false);
}

fn reviewed(r: &Rig, head: &str, verdict: &str) {
    reviewed_as(r, head, verdict, |_| {});
}

fn reviewed_as(r: &Rig, head: &str, verdict: &str, change: impl FnOnce(&mut Value)) {
    let mut card = json!({
        "role": "review", "machine": "hp", "name": "hp-eng-1301-2", "verdict": verdict, "findings": [],
        "of": { "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2", "branch": "eng-1301-inbox",
            "pin": { "head": head, "top": "/r/slots/slot2" }, "pull": { "head": head } },
        "read_changed": "same",
        "at": chrono::Local::now().to_rfc3339(),
    });
    change(&mut card);
    r.app
        .dispatch
        .post_pull("hp", "hp-eng-1301", "/r/slots/slot2", "Review", card);
}

fn merges(r: &Rig) -> usize {
    r.fake
        .calls()
        .iter()
        .filter(|c| c.join(" ").contains("gh pr merge"))
        .count()
}

fn auto_cards(r: &Rig) -> Vec<Value> {
    r.app
        .dispatch
        .list()
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            r.app.dispatch.get(c["id"].as_str().unwrap()).unwrap()["events"]
                .as_array()
                .unwrap()
                .clone()
        })
        .filter(|e| e["role"] == "pull" && e["kind"] == "merged")
        .collect()
}

async fn watch(r: &Rig, path: &str, lines: u32) {
    r.fake.stub(
        "gh pr view 'eng-1301-inbox'",
        Output::ok_with(&unapproved(HEAD)),
    );
    r.fake.stub(
        "pulls/12/files",
        Output::ok_with(&changed_file(path, lines)),
    );
    r.fake.stub("gh pr merge", Output::ok_with(""));
    poll(r, std::time::Instant::now()).await;
}

async fn poll(r: &Rig, now: std::time::Instant) {
    let cfg = r.app.config().unwrap();
    let secrets = crate::secrets::Secrets::for_config(&r.app.cfg_path).map_err(|e| e.to_string());
    r.app
        .pulls
        .round(&cfg, &secrets, &r.app.state, &r.app.dispatch, now)
        .await;
}

async fn auto(r: &Rig, tried: &mut HashSet<(String, String)>) {
    crate::web::auto_merge::round(&r.app, &r.app.pulls, tried).await;
}

#[tokio::test]
async fn a_low_risk_green_pull_request_with_a_clean_review_merges_by_itself_once() {
    let r = rig();
    let mut tried = HashSet::new();
    watch(&r, "app/inbox.rb", 12).await;
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "off until the person turns it on");

    set_auto(&r, true);
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 1);
    assert!(ran(&r, "gh pr merge 12 --merge --match-head-commit 'abc'"));
    let cards = auto_cards(&r);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0]["merged"], true);
    assert_eq!(cards[0]["pull"]["number"], 12);

    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 1, "a commit is tried once");

    r.app.journal.flush();
    let day = chrono::Local::now() - chrono::Duration::days(1);
    let merged: Vec<_> = r
        .app
        .journal
        .since(day)
        .into_iter()
        .filter(|e| e.what.starts_with("pull."))
        .collect();
    assert_eq!(merged.len(), 1, "{merged:?}");
    let e = &merged[0];
    assert_eq!(
        (e.who, e.what.as_str()),
        (Who::Yardbell, "pull.auto_merged")
    );
    assert_eq!(e.how, Some(crate::journal::How::Automatic));
    assert_eq!(
        (e.commit.as_str(), e.session.as_str()),
        (HEAD, "hp-eng-1301")
    );
}

#[tokio::test]
async fn nothing_merges_by_itself_without_a_clean_review_of_that_commit() {
    let r = rig();
    set_auto(&r, true);
    let mut tried = HashSet::new();
    watch(&r, "app/inbox.rb", 12).await;
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "no review yet");
    reviewed(&r, "old", "ready");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "the review read another commit");
    reviewed(&r, HEAD, "changes");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "the review asked for changes");
}

#[tokio::test]
async fn a_review_that_read_other_code_merges_nothing() {
    type Change = fn(&mut Value);
    let cases: [(&str, Change); 4] = [
        ("a commit not pushed yet", |c| {
            c["of"]["pin"]["head"] = json!("local")
        }),
        ("changes not committed", |c| {
            c["of"]["pin"]["changes"] = json!("h")
        }),
        ("the folder moved on while it read", |c| {
            c["read_changed"] = json!("moved")
        }),
        ("a review that did not say what it read", |c| {
            c["of"]["pin"] = Value::Null;
            c["read_changed"] = Value::Null;
        }),
    ];
    for (what, change) in cases {
        let r = rig();
        set_auto(&r, true);
        watch(&r, "app/inbox.rb", 12).await;
        reviewed_as(&r, HEAD, "ready", change);
        auto(&r, &mut HashSet::new()).await;
        assert_eq!(merges(&r), 0, "{what}");
    }
}

#[tokio::test]
async fn a_reviewers_own_report_on_the_pushed_commit_is_enough() {
    let r = rig();
    set_auto(&r, true);
    r.fake.stub(
        "gh pr view 'eng-1301-inbox'",
        Output::ok_with(&unapproved(PIN_A)),
    );
    watch(&r, "app/inbox.rb", 12).await;
    stub_pin(&r, PIN_A, "");
    let cfg = r.app.config().unwrap();
    let m = cfg.machine("hp").unwrap().clone();
    let pin = crate::dispatch::read_pin(&r.app.folders, &m, "/r/slots/slot2").await;
    let of: crate::dispatch::ReviewOf = serde_json::from_value(json!({
        "machine": "hp", "name": "hp-eng-1301", "path": "/r/slots/slot2", "branch": "eng-1301-inbox", "pin": pin,
        "pull": { "forge": "github", "number": 12, "url": "u", "head": PIN_A },
    }))
    .unwrap();
    let change = crate::dispatch::Change {
        conversation: dispatch_conversation(&r).await,
        machine: "hp".into(),
        name: "hp-eng-1301-2".into(),
        path: "/r/slots/slot2".into(),
        state: "idle",
        review: Some(of),
        look: false,
    };
    r.app
        .dispatch
        .report_from(
            &change,
            "YARDBELL REVIEW\nverdict: ready\nsummary: Fine.\n- none\nEND REVIEW",
            &r.app.folders,
            &m,
        )
        .await;
    auto(&r, &mut HashSet::new()).await;
    assert_eq!(merges(&r), 1);
}

#[tokio::test]
async fn a_ready_review_that_still_found_something_waits_for_the_person() {
    let r = rig();
    set_auto(&r, true);
    watch(&r, "app/inbox.rb", 12).await;
    reviewed_as(
        &r,
        HEAD,
        "ready",
        |c| {
            c["findings"] =
                json!([{ "severity": "low", "place": "app/inbox.rb:3", "text": "Unused name" }])
        },
    );
    auto(&r, &mut HashSet::new()).await;
    assert_eq!(merges(&r), 0);
}

#[tokio::test]
async fn a_pull_request_merges_only_once_the_forge_knows_it_has_no_conflicts() {
    let r = rig();
    set_auto(&r, true);
    let mut tried = HashSet::new();
    let mut unknown: Value = serde_json::from_str(&unapproved(HEAD)).unwrap();
    unknown["mergeable"] = json!("UNKNOWN");
    r.fake.stub(
        "gh pr view 'eng-1301-inbox'",
        Output::ok_with(&unknown.to_string()),
    );
    watch(&r, "app/inbox.rb", 12).await;
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "GitHub is still working it out");

    r.fake.restub(
        "gh pr view 'eng-1301-inbox'",
        Output::ok_with(&unapproved(HEAD)),
    );
    poll(
        &r,
        std::time::Instant::now() + std::time::Duration::from_secs(400),
    )
    .await;
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 1, "the wait did not use up its one try");
}

#[tokio::test]
async fn risky_or_stopped_pull_requests_wait_for_the_person() {
    let r = rig();
    set_auto(&r, true);
    let mut tried = HashSet::new();
    watch(&r, "db/migrate/1_x.rb", 4).await;
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "high risk");

    let r = rig();
    set_auto(&r, true);
    let mut pr = r.app.config().unwrap().pull_requests;
    pr.tap_merges_up_to = crate::pulls::risk::Level::High;
    r.app.settings.set_pull_requests(pr).unwrap();
    watch(&r, "db/migrate/1_x.rb", 4).await;
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut HashSet::new()).await;
    assert_eq!(merges(&r), 0, "high risk, whatever a tap may merge");

    let r = rig();
    set_auto(&r, true);
    watch(&r, "app/inbox.rb", 12).await;
    reviewed(&r, HEAD, "ready");
    r.app.stop.set("", chrono::Local::now()).unwrap();
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "the emergency stop is on");
}

#[tokio::test]
async fn a_refused_merge_says_why_in_dispatch() {
    let r = rig();
    set_auto(&r, true);
    let mut tried = HashSet::new();
    watch(&r, "app/inbox.rb", 12).await;
    r.fake.restub(
        "gh pr merge",
        Output::failed(1, "X the base branch policy prohibits the merge."),
    );
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut tried).await;
    let cards = auto_cards(&r);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0]["merged"], false);
    assert_eq!(
        cards[0]["error"],
        "gh could not merge it: X the base branch policy prohibits the merge."
    );
}

#[tokio::test]
async fn the_ais_work_never_merges_by_itself() {
    let r = rig();
    set_auto(&r, true);
    super::agent_mode::with_levels(&r, |am| am.everywhere = crate::agent_mode::Mode::Ai);
    r.app
        .fenced
        .mark("hp", "hp-eng-1301", chrono::Local::now())
        .unwrap();
    let mut tried = HashSet::new();
    watch(&r, "app/inbox.rb", 12).await;
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "the AI's work waits for the person's tap");
    r.app
        .hands
        .take_over("session:hp:hp-eng-1301", chrono::Local::now())
        .unwrap();
    auto(&r, &mut tried).await;
    assert_eq!(
        merges(&r),
        1,
        "work the person took over is theirs to merge"
    );
}

#[tokio::test]
async fn a_step_before_the_deploy_holds_the_merge_until_it_is_ticked() {
    use crate::deploy_steps::{rules::pull_key, Key, Origin, When, Work};
    let r = rig();
    set_auto(&r, true);
    let mut tried = HashSet::new();
    watch(&r, "app/inbox.rb", 12).await;
    reviewed(&r, HEAD, "ready");
    let key = Key::Pull {
        url: pull_key("https://github.com/acme/app/pull/12").unwrap(),
    };
    let now = chrono::Local::now();
    let add = |text: &str, when| {
        let added =
            r.app
                .deploy_steps
                .add(&key, &Work::default(), text, Some(when), &Origin::You, now);
        added.unwrap().id
    };
    add("run `bin/rails orders:backfill` once", When::After);
    let before = add("add PAYMENTS_KEY to production", When::Before);
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "a step before the deploy is open");
    assert!(!r.app.deploy_steps.list_of(&key).unwrap().is_due());

    r.app.deploy_steps.tick(&before, true, now).unwrap();
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 1, "ticked, so it merges on the next round");
    assert!(r.app.deploy_steps.list_of(&key).unwrap().is_due());
}

#[tokio::test]
async fn a_head_not_read_yet_waits_while_suggestions_are_on() {
    let r = rig();
    set_auto(&r, true);
    suggest_steps(&r, true);
    let mut tried = HashSet::new();
    watch(&r, "app/inbox.rb", 12).await;
    reviewed(&r, HEAD, "ready");
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 0, "its commits could not be read");

    let none =
        json!({ "data": { "repository": { "pullRequest": { "commits": { "nodes": [] } } } } });
    r.fake
        .stub("commits(last: 100)", Output::ok_with(&none.to_string()));
    let later = std::time::Instant::now() + std::time::Duration::from_secs(601);
    poll(&r, later).await;
    auto(&r, &mut tried).await;
    assert_eq!(merges(&r), 1, "read, with nothing found");
}
