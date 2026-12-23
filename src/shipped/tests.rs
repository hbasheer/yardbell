use super::*;
use crate::journal::{How, Who};
use chrono::TimeZone;
use serde_json::{json, Value};

const URL: &str = "https://github.com/acme/demo-app/pull/77";

fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .unwrap()
}

fn pull(change: Value) -> PullView {
    let mut v = json!({
        "forge": "github", "number": 77, "url": URL, "title": "Count refunds", "state": "open",
        "draft": false, "review": "none", "ci": "pending", "head": "abc", "mergeable": "clean",
        "risk": { "level": "low" },
    });
    for (key, value) in change.as_object().unwrap() {
        v[key] = value.clone();
    }
    serde_json::from_value(v).unwrap()
}

fn sight() -> Sight {
    Sight {
        machine: "hp".into(),
        session: "hp-refunds".into(),
        branch: "refunds".into(),
        idle: true,
        approvers: vec!["mona".into(), "sam".into()],
        ..Sight::default()
    }
}

fn open_known() -> Known {
    let mut known = Known::default();
    known.see(&pull(json!({})), &sight(), at(18, 9, 0));
    known
}

fn what(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|e| e.what.as_str()).collect()
}

#[test]
fn a_pull_request_opened_just_now_is_told_and_an_old_one_is_not() {
    let mut fresh = sight();
    fresh.created = stamp(at(18, 8, 30));
    let mut known = Known::default();
    let told = known.see(&pull(json!({ "ci": "none" })), &fresh, at(18, 9, 0));
    assert_eq!(what(&told), ["pull.opened", "pull.ready"]);
    let e = &told[0];
    assert_eq!((e.who, e.from.as_str()), (Who::OutsideTool, "GitHub"));
    assert_eq!(e.text, "Pull request #77 in acme/demo-app was opened");
    assert_eq!(
        (e.session.as_str(), e.branch.as_str()),
        ("hp-refunds", "refunds")
    );

    let mut known = Known::default();
    let mut old = sight();
    old.created = stamp(at(10, 9, 0));
    let passing = pull(json!({ "ci": "passing", "review": "approved" }));
    assert!(known.see(&passing, &old, at(18, 9, 0)).is_empty());
    assert!(known.see(&passing, &old, at(18, 9, 1)).is_empty());
}

#[test]
fn checks_and_readiness_are_told_once_for_each_commit() {
    let mut known = open_known();
    let failing = pull(json!({ "ci": "failing" }));
    let told = known.see(&failing, &sight(), at(18, 9, 1));
    assert_eq!(what(&told), ["pull.checks"]);
    assert_eq!(
        told[0].text,
        "The checks of pull request #77 in acme/demo-app failed"
    );
    assert_eq!(told[0].why, "fail");
    assert!(known.see(&failing, &sight(), at(18, 9, 2)).is_empty());

    let passing = pull(json!({ "ci": "passing" }));
    let told = known.see(&passing, &sight(), at(18, 9, 3));
    assert_eq!(what(&told), ["pull.checks", "pull.ready"]);
    assert!(told.iter().all(Entry::is_quiet));
    assert!(known.see(&passing, &sight(), at(18, 9, 4)).is_empty());

    let pushed = pull(json!({ "ci": "passing", "head": "def" }));
    let told = known.see(&pushed, &sight(), at(18, 9, 5));
    assert_eq!(what(&told), ["pull.checks", "pull.ready"]);
    assert_eq!(told[1].commit, "def");
}

#[test]
fn a_draft_a_conflict_or_a_request_for_changes_is_not_ready() {
    for change in [
        json!({ "draft": true }),
        json!({ "mergeable": "conflicting" }),
        json!({ "review": "changes_requested" }),
        json!({ "ci": "failing" }),
        json!({ "ci": "pending" }),
        json!({ "state": "closed" }),
    ] {
        let mut p = json!({ "ci": "passing" });
        for (k, v) in change.as_object().unwrap() {
            p[k] = v.clone();
        }
        assert!(!ready(&pull(p)), "{change}");
    }
    assert!(ready(&pull(json!({ "ci": "passing" }))));
}

#[test]
fn an_approval_on_the_forge_names_the_commit_the_risk_and_who_approved() {
    let mut known = open_known();
    let approved = pull(json!({ "review": "approved" }));
    let told = known.see(&approved, &sight(), at(18, 9, 1));
    assert_eq!(what(&told), ["pull.approved"]);
    let e = &told[0];
    assert_eq!(
        e.text,
        "Pull request #77 in acme/demo-app was approved on GitHub"
    );
    assert_eq!(e.outside, "Approved by mona and sam");
    assert_eq!((e.commit.as_str(), e.how), ("abc", Some(How::Forge)));
    assert_eq!(e.risk, Some(Level::Low));
    assert!(!e.is_quiet());

    let asked = pull(json!({ "review": "changes_requested" }));
    let told = known.see(&asked, &sight(), at(18, 9, 2));
    assert_eq!(what(&told), ["pull.sent_back"]);
    assert!(known
        .see(&pull(json!({})), &sight(), at(18, 9, 3))
        .is_empty());
}

#[test]
fn one_that_is_closed_is_told_and_one_that_is_merged_waits_for_its_forge() {
    let mut known = open_known();
    let told = known.see(&pull(json!({ "state": "closed" })), &sight(), at(18, 9, 1));
    assert_eq!(what(&told), ["pull.closed"]);
    assert_eq!(known.asks(true, at(19, 9, 0)), None);

    let mut known = open_known();
    let merged = pull(json!({ "state": "merged" }));
    assert!(known.see(&merged, &sight(), at(18, 9, 1)).is_empty());
    assert_eq!(
        known.asks(true, at(18, 9, 1)),
        None,
        "a tap may still be logging it"
    );
    assert_eq!(known.asks(true, at(18, 9, 2)), Some(Ask::Merge));
    known.see(&merged, &sight(), at(18, 9, 2));
    assert_eq!(known.asks(true, at(18, 9, 2)), Some(Ask::Merge));
}

#[test]
fn the_forge_is_asked_soon_then_rarely() {
    let since = stamp(at(18, 9, 0));
    let first = Duration::minutes(10);
    let due = |asked: &str, now| due(asked, &since, first, now);
    assert!(!due("", at(18, 9, 9)));
    assert!(due("", at(18, 9, 10)));
    let before = stamp(at(18, 8, 59));
    assert!(due(&before, at(18, 9, 10)), "asked before it began");
    let asked = stamp(at(18, 9, 10));
    assert!(!due(&asked, at(18, 10, 9)));
    assert!(due(&asked, at(18, 10, 10)));
    let asked = stamp(at(19, 9, 0));
    assert!(
        !due(&asked, at(19, 14, 59)),
        "after a day only every six hours"
    );
    assert!(due(&asked, at(19, 15, 0)));
}

#[test]
fn one_without_a_session_is_looked_for_and_given_up_after_thirty_days() {
    let known = open_known();
    assert_eq!(
        known.asks(true, at(18, 10, 0)),
        None,
        "the poller looks at it"
    );
    assert_eq!(known.asks(false, at(18, 9, 9)), None);
    assert_eq!(known.asks(false, at(18, 9, 10)), Some(Ask::Merge));
    let days = |n| at(18, 9, 0) + Duration::days(n);
    assert!(known.still_wanted(days(29)));
    assert!(!known.still_wanted(days(30)));
}

#[test]
fn a_release_is_looked_for_until_it_is_found_or_thirty_days_old() {
    let mut known = open_known();
    known.learned(Merge {
        state: "merged".into(),
        at: stamp(at(18, 9, 30)),
        commit: "fed".into(),
        ..Merge::default()
    });
    assert_eq!(known.asks(true, at(18, 9, 39)), None);
    assert_eq!(known.asks(true, at(18, 9, 40)), Some(Ask::Live));
    let late = at(18, 9, 30) + Duration::days(30);
    assert_eq!(known.asks(true, late), None);
    known.release = "v1".into();
    assert_eq!(known.asks(true, at(18, 9, 40)), None);
}

#[test]
fn what_is_known_outlives_a_restart_and_a_broken_file_starts_afresh() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("shipped.json");
    let mut shipped = Shipped::load(file.clone());
    shipped.known.insert(URL.into(), open_known());
    shipped.save();
    assert_eq!(Shipped::load(file.clone()).known[URL], open_known());
    std::fs::write(&file, "{").unwrap();
    assert!(Shipped::load(file).known.is_empty());
}

#[test]
fn with_deploy_steps_to_do_the_forge_is_asked_every_five_minutes() {
    let to_do = Steps {
        to_do: true,
        before: false,
    };
    let mut known = open_known();
    assert_eq!(known.asks_with(false, to_do, at(18, 9, 4)), None);
    assert_eq!(
        known.asks_with(false, to_do, at(18, 9, 5)),
        Some(Ask::Merge)
    );
    known.asked = stamp(at(18, 9, 5));
    assert_eq!(known.asks_with(false, to_do, at(18, 9, 9)), None);
    assert_eq!(
        known.asks_with(false, to_do, at(18, 9, 10)),
        Some(Ask::Merge)
    );
    assert_eq!(
        known.asks(false, at(18, 9, 10)),
        None,
        "once an hour without steps"
    );
    assert_eq!(
        known.asks_with(true, to_do, at(18, 9, 10)),
        None,
        "the poller looks at it"
    );

    let day_40 = at(18, 9, 0) + Duration::days(40);
    let mut closed = open_known();
    closed.see(&pull(json!({ "state": "closed" })), &sight(), at(18, 9, 1));
    assert_eq!(closed.asks(false, day_40), None);
    assert_eq!(closed.asks_with(false, to_do, day_40), Some(Ask::Merge));

    let mut merged = open_known();
    merged.learned(Merge {
        state: "merged".into(),
        at: stamp(at(18, 9, 30)),
        commit: "fed".into(),
        ..Merge::default()
    });
    assert_eq!(
        merged.asks_with(true, to_do, day_40),
        None,
        "only steps after the deploy"
    );
    let before = Steps {
        to_do: true,
        before: true,
    };
    assert_eq!(merged.asks_with(true, before, day_40), Some(Ask::Live));
}
