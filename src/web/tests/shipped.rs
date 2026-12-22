use super::*;
use crate::journal::{Delete, Entry, How};
use crate::pulls::PullView;
use crate::shipped::Shipped;
use chrono::{DateTime, Duration, Local};

const URL: &str = "https://github.com/commslayer/app/pull/12";
const HEAD: &str = "abc1230000000000000000000000000000000000";
const MERGED: &str = "fed4560000000000000000000000000000000000";
const TAGGED: &str = "aaa4560000000000000000000000000000000000";

struct Watch {
    r: Rig,
    shipped: Shipped,
    now: DateTime<Local>,
}

fn pull(number: u64, state: &str) -> PullView {
    let (pulls, _) = URL.rsplit_once('/').unwrap();
    let url = format!("{pulls}/{number}");
    serde_json::from_value(json!({
        "forge": "github", "number": number, "url": url, "title": "Fix the inbox", "state": state,
        "draft": false, "review": "approved", "ci": "passing", "head": HEAD, "mergeable": "clean",
        "risk": { "level": "low" },
    }))
    .unwrap()
}

fn watch() -> Watch {
    let r = rig();
    let shipped = Shipped::load(r._dir.path().join("shipped.json"));
    Watch {
        r,
        shipped,
        now: Local::now(),
    }
}

impl Watch {
    fn shows(&self, state: &str) {
        self.shows_pull(12, state);
    }

    fn shows_pull(&self, number: u64, state: &str) {
        let key = (
            "hp".to_string(),
            "/r/slots/slot2".to_string(),
            "eng-1301-inbox".to_string(),
        );
        self.r
            .app
            .state
            .set_pulls([(key, pull(number, state))].into());
    }

    fn tap(&self) {
        let tapped = crate::journal::pulls::merged(&pull(12, "open"), How::OneTap);
        self.r.app.journal.record(Entry {
            who: Who::You,
            ..tapped
        });
    }

    fn shows_nothing(&self) {
        self.r.app.state.set_pulls(Default::default());
    }

    async fn after(&mut self, minutes: i64) {
        self.now += Duration::minutes(minutes);
        self.shipped.round(&self.r.app, self.now).await;
    }

    // The forge's clock says the merge was this many minutes ago.
    fn forge_says(&self, state: &str, minutes: i64) {
        let at = (self.now - Duration::minutes(minutes)).to_rfc3339();
        let answer = json!({ "data": { "repository": { "pullRequest": {
            "state": state, "title": "Fix the inbox", "headRefOid": HEAD,
            "mergedAt": at, "mergeCommit": { "oid": MERGED },
        } } } });
        self.r
            .fake
            .restub("pullRequest(number", Output::ok_with(&answer.to_string()));
    }

    fn released(&self, name: &str, status: &str) {
        let at = (self.now + Duration::minutes(5)).to_rfc3339();
        let answer = json!({ "data": { "repository": { "refs": { "nodes": [] }, "releases": { "nodes": [
            { "tagName": name, "isDraft": false, "isPrerelease": false, "publishedAt": at, "tagCommit": { "oid": TAGGED } },
        ] } } } });
        self.r
            .fake
            .restub("releases(first", Output::ok_with(&answer.to_string()));
        self.r.fake.restub("/compare/", Output::ok_with(status));
    }

    fn says(&self, text: &str) {
        let turn = json!({ "hook_event_name": "Stop", "last_assistant_message": text });
        self.r.fake.restub(
            "turns\"/'hp-eng-1301.json'",
            Output::ok_with(&turn.to_string()),
        );
    }

    fn pulls(&self) -> Vec<Entry> {
        self.r.app.journal.flush();
        self.r
            .app
            .journal
            .since(Local::now() - Duration::days(1))
            .into_iter()
            .filter(|e| e.what.starts_with("pull."))
            .collect()
    }

    fn what(&self) -> Vec<String> {
        self.pulls().into_iter().map(|e| e.what).collect()
    }

    fn asked(&self, part: &str) -> usize {
        let calls = self.r.fake.calls();
        calls.iter().filter(|c| c.join(" ").contains(part)).count()
    }

    async fn tab(&self) -> Value {
        let c = cookie(&self.r.app).await;
        let (status, body) = get_json(&self.r, "/api/activity/shipped".into(), c).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
}

#[tokio::test]
async fn a_merge_on_the_forge_is_found_with_its_sentence_and_its_release() {
    let mut w = watch();
    w.says("Done.\n\nThe inbox keeps its place when you come back.");
    w.shows("open");
    w.after(0).await;
    assert!(w.what().is_empty(), "it was there before");

    w.shows("merged");
    w.after(1).await;
    assert!(w.what().is_empty(), "a tap may still be writing its line");
    w.forge_says("MERGED", 1);
    w.after(1).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
    let e = &w.pulls()[0];
    assert_eq!((e.who, e.from.as_str()), (Who::OutsideTool, "GitHub"));
    assert_eq!(
        e.text,
        "Pull request #12 in commslayer/app was merged on GitHub"
    );
    assert_eq!((e.commit.as_str(), e.how), (HEAD, Some(How::Forge)));
    assert!(!e.is_quiet() && w.pulls()[1].is_quiet());

    w.released("v1.4.0", "behind");
    w.after(11).await;
    w.after(30).await;
    assert_eq!(w.what().len(), 2, "not in that one");
    assert_eq!(
        w.asked("releases(first"),
        1,
        "asked again only after an hour"
    );
    w.released("v1.5.0", "ahead");
    w.after(31).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped", "pull.live"]);
    w.after(600).await;
    assert_eq!(w.asked("releases(first"), 2, "found, so never asked again");

    let tab = w.tab().await;
    let shown = &tab["pulls"][0];
    assert_eq!(tab["pulls"].as_array().unwrap().len(), 1);
    assert_eq!(shown["number"], 12);
    assert_eq!(shown["repo"], "commslayer/app");
    assert_eq!(
        shown["says"],
        "The inbox keeps its place when you come back."
    );
    assert_eq!(shown["release"], "v1.5.0");
    assert_eq!(
        shown["release_url"],
        "https://github.com/commslayer/app/releases/tag/v1.5.0"
    );
    assert_eq!(tab["older"], Value::Null);
}

#[tokio::test]
async fn a_merge_after_the_session_was_closed_is_still_found() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.shows_nothing();
    w.forge_says("OPEN", 0);
    w.after(5).await;
    assert_eq!(w.asked("pullRequest(number"), 0);
    w.after(6).await;
    w.after(10).await;
    assert_eq!(w.asked("pullRequest(number"), 1, "then once an hour");
    w.forge_says("MERGED", 200);
    let mut again = Shipped::load(w.r._dir.path().join("shipped.json"));
    std::mem::swap(&mut w.shipped, &mut again);
    w.after(60).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
    let text = &w.pulls()[0].text;
    assert_eq!(
        text,
        "Pull request #12 in commslayer/app was merged on GitHub 4 h ago"
    );
}

#[tokio::test]
async fn a_merge_by_a_tap_is_not_told_twice() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.tap();
    w.shows("merged");
    w.after(1).await;
    w.forge_says("MERGED", 1);
    w.after(1).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
    let tab = w.tab().await;
    assert_eq!(tab["pulls"].as_array().unwrap().len(), 1);
    assert_eq!(tab["pulls"][0]["who"], "you");
    assert_eq!(tab["pulls"][0]["how"], "one_tap");
    assert_eq!(tab["pulls"][0]["commit"], HEAD);
}

#[tokio::test]
async fn a_merge_whose_line_was_deleted_is_not_logged_again() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.tap();
    w.r.app.journal.delete(Delete::whole(Who::You)).unwrap();
    w.shows("merged");
    w.after(1).await;
    w.forge_says("MERGED", 1);
    w.released("v1.5.0", "ahead");
    w.after(1).await;
    w.after(1).await;
    w.after(1).await;
    assert!(w.what().is_empty(), "{:?}", w.pulls());
    assert_eq!(w.asked("pullRequest(number"), 0, "its forge is not asked");
    assert_eq!(w.tab().await["pulls"], json!([]));
}

#[tokio::test]
async fn a_merge_without_a_line_is_still_logged_after_a_delete() {
    let mut w = watch();
    w.shows_pull(13, "open");
    w.after(0).await;
    let session = Entry::by(Who::You, "session.started", "Started").pull(&pull(13, "open"));
    w.r.app.journal.record(session);
    let deleted = w.r.app.journal.delete(Delete::whole(Who::You)).unwrap();
    assert_eq!(deleted.entries, 1, "only the session line went");
    w.shows_pull(13, "merged");
    w.after(1).await;
    w.forge_says("MERGED", 1);
    w.after(1).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
    let e = &w.pulls()[0];
    assert_eq!((e.who, e.from.as_str()), (Who::OutsideTool, "GitHub"));
    assert_eq!(e.pull.as_ref().map(|p| p.number), Some(13));
}

#[tokio::test]
async fn a_deleted_merge_is_not_listed_as_open() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.tap();
    w.shows_nothing();
    w.r.app.journal.delete(Delete::whole(Who::You)).unwrap();
    w.forge_says("MERGED", 1);
    w.after(30).await;
    assert!(w.what().is_empty(), "{:?}", w.pulls());
    let c = cookie(&w.r.app).await;
    let (_, body) = get_json(&w.r, "/api/activity/open".into(), c).await;
    assert_eq!(body["left"], json!([]), "{body}");
    assert_eq!(w.r.app.state.pull_fates()[URL], "merged");
}

#[tokio::test]
async fn a_merge_is_logged_even_when_its_forge_says_nothing_more() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.shows("merged");
    w.after(1).await;
    w.after(1).await;
    w.after(60).await;
    w.after(60).await;
    assert_eq!(w.asked("pullRequest(number"), 3);
    assert_eq!(w.what(), ["pull.merged"], "once, without the forge's facts");
    w.forge_says("MERGED", 121);
    w.after(60).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
}

#[tokio::test]
async fn one_that_was_merged_long_before_is_not_news() {
    let mut w = watch();
    w.shows("merged");
    w.forge_says("MERGED", 3 * 24 * 60);
    w.after(0).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
    assert!(w.pulls()[0].is_quiet(), "three days old");
    assert_eq!(w.tab().await["pulls"].as_array().unwrap().len(), 1);

    let mut w = watch();
    w.shows("merged");
    w.forge_says("MERGED", 31 * 24 * 60);
    w.after(0).await;
    w.after(60).await;
    assert!(w.what().is_empty());
    assert_eq!(w.asked("pullRequest(number"), 1);
    assert_eq!(w.asked("releases(first"), 0);
}

#[tokio::test]
async fn the_emergency_stop_asks_no_forge_and_no_session() {
    let mut w = watch();
    w.shows("open");
    w.r.app.stop.set("", w.now).unwrap();
    w.after(0).await;
    w.shows("merged");
    w.after(1).await;
    w.after(60).await;
    assert!(w.r.fake.calls().is_empty(), "{:?}", w.r.fake.calls());
    w.r.app.stop.clear().unwrap();
    w.forge_says("MERGED", 61);
    w.after(1).await;
    assert_eq!(w.what(), ["pull.merged", "pull.shipped"]);
}

#[tokio::test]
async fn a_pull_request_a_run_opened_is_followed_without_a_session() {
    use crate::pipeline::record::{PullRef, RunState, StepState};
    let mut w = watch();
    let mut run = crate::pipeline::record::Run {
        id: "run-1".into(),
        pipeline: "fix".into(),
        pipeline_name: "Fix".into(),
        state: RunState::Done,
        started: w.now.to_rfc3339(),
        pull: Some(PullRef {
            url: URL.into(),
            number: 12,
        }),
        ..Default::default()
    };
    let mut step = StepState::default();
    step.sections.changes = "The inbox opens twice as fast. It also sorts.".into();
    run.steps.insert("code".into(), step);
    w.r.app.pipelines.put(run);
    w.after(0).await;
    w.forge_says("MERGED", 0);
    w.after(11).await;
    let shipped = w.pulls().pop().unwrap();
    assert_eq!(shipped.what, "pull.shipped");
    assert_eq!(
        (shipped.run.as_str(), shipped.pipeline.as_str()),
        ("run-1", "fix")
    );
    assert_eq!(shipped.outside, "The inbox opens twice as fast.");
}

#[tokio::test]
async fn a_session_is_read_once_for_each_commit_and_only_when_idle() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.after(1).await;
    assert_eq!(w.asked("hp-eng-1301.json"), 1);
}

#[tokio::test]
async fn a_day_that_is_not_one_is_refused() {
    let r = rig();
    let c = cookie(&r.app).await;
    let (status, body) = get_json(&r, "/api/activity/shipped?before=soon".into(), c.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "\"soon\" is not a time");
    let (status, _) = get_json(
        &r,
        "/api/activity/shipped?before=2026-12-19T00:00:00%2B03:00".into(),
        c,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn open_requests_are_listed_also_after_their_session_ended() {
    let mut w = watch();
    let c = cookie(&w.r.app).await;
    let open = || get_json(&w.r, "/api/activity/open".into(), c.clone());
    let (status, body) = open().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["pulls"], json!([]));
    assert_eq!(body["without"][0]["branch"], "eng-1301-inbox", "{body}");
    assert_eq!(body["without"][0]["ticket"], "ENG-1301");

    w.shows("open");
    w.after(0).await;
    let open = || get_json(&w.r, "/api/activity/open".into(), c.clone());
    let (_, body) = open().await;
    assert_eq!(body["pulls"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["pulls"][0]["pull"]["number"], 12);
    assert_eq!(body["pulls"][0]["session"], "hp-eng-1301");
    assert_eq!((&body["left"], &body["without"]), (&json!([]), &json!([])));

    w.shows_nothing();
    let mut quiet = w.r.app.state.status("hp").unwrap();
    quiet.snapshot.as_mut().unwrap().sessions.clear();
    w.r.app.state.update(quiet);
    let (_, body) = open().await;
    assert_eq!(body["pulls"], json!([]));
    assert_eq!(body["left"][0]["pull"]["number"], 12, "{body}");
    assert_eq!(body["left"][0]["ticket"], "ENG-1301");

    w.forge_says("MERGED", 1);
    w.after(30).await;
    let open = || get_json(&w.r, "/api/activity/open".into(), c.clone());
    let (_, body) = open().await;
    assert_eq!(body["left"], json!([]), "a merged one is not open");
}
