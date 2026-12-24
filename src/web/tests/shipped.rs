use super::*;
use crate::config::PhoneNotifications;
use crate::deploy_steps::rules::pull_key;
use crate::deploy_steps::{Key, List, Origin, Stage, When, Work};
use crate::journal::{Delete, Entry, How};
use crate::phone::steps;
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

fn on_pull(number: u64) -> Key {
    Key::Pull {
        url: pull_key(&pull(number, "open").url).unwrap(),
    }
}

const BACKFILL: &str = "run `bin/rails orders:backfill` once";
const PAYMENTS: &str = "add PAYMENTS_KEY to production";

fn watch() -> Watch {
    let r = rig();
    suggest_steps(&r, false);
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

    async fn polls(&self) {
        let app = &self.r.app;
        let cfg = app.config().unwrap();
        let secrets = crate::secrets::Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
        let now = std::time::Instant::now();
        app.pulls
            .round(&cfg, &secrets, &app.state, &app.dispatch, now)
            .await;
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

    fn step(&self, number: u64, text: &str, when: When) -> String {
        let work = Work {
            ticket: "ENG-1301".into(),
            ..Work::default()
        };
        let added = self.r.app.deploy_steps.add(
            &on_pull(number),
            &work,
            text,
            Some(when),
            &Origin::You,
            self.now,
        );
        added.unwrap().id
    }

    fn list(&self, number: u64) -> List {
        self.r.app.deploy_steps.list_of(&on_pull(number)).unwrap()
    }

    fn told(&self) -> Vec<(String, String)> {
        let page = self
            .r
            .app
            .phone
            .inbox
            .page(Some("older"), 0, std::time::Instant::now());
        page.notes
            .into_iter()
            .map(|n| (n.title, n.message))
            .collect()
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

#[tokio::test]
async fn a_pull_request_with_steps_to_do_is_asked_often_and_set_aside_while_closed() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.shows_nothing();
    w.step(12, BACKFILL, When::After);
    w.forge_says("OPEN", 0);
    w.after(5).await;
    assert_eq!(w.asked("pullRequest(number"), 1);
    w.after(5).await;
    assert_eq!(w.asked("pullRequest(number"), 2, "not once an hour");
    assert_eq!(w.list(12).stage(), Stage::Waiting);

    w.forge_says("CLOSED", 0);
    w.after(5).await;
    assert_eq!(w.list(12).stage(), Stage::SetAside);
    w.after(5).await;
    assert_eq!(w.asked("pullRequest(number"), 4, "a closed one too");

    w.forge_says("OPEN", 0);
    w.after(5).await;
    assert_eq!(w.list(12).stage(), Stage::Waiting, "reopened");
}

#[tokio::test]
async fn a_new_pull_request_from_the_same_branch_takes_the_open_steps() {
    let mut w = watch();
    w.shows_pull(12, "open");
    w.after(0).await;
    let id = w.step(12, BACKFILL, When::After);
    w.shows_pull(12, "closed");
    w.after(1).await;
    assert_eq!(w.list(12).stage(), Stage::SetAside);

    w.shows_pull(13, "open");
    w.after(1).await;
    let (list, step) = w.r.app.deploy_steps.find(&id).unwrap();
    assert_eq!(list.key, on_pull(13));
    assert_eq!(
        (list.stage(), step.text.as_str()),
        (Stage::Waiting, BACKFILL)
    );
    assert_eq!(list.work.ticket, "ENG-1301");
    assert_eq!(list.work.branch, "eng-1301-inbox");
    assert!(w.r.app.deploy_steps.list_of(&on_pull(12)).is_none());
}

#[tokio::test]
async fn a_tag_with_the_merge_alerts_once_while_a_step_before_the_deploy_is_open() {
    for done in [false, true] {
        let mut w = watch();
        w.shows("open");
        w.after(0).await;
        let id = w.step(12, PAYMENTS, When::Before);
        if done {
            w.r.app.deploy_steps.tick(&id, true, w.now).unwrap();
        }
        w.shows("merged");
        w.after(1).await;
        w.forge_says("MERGED", 1);
        w.after(1).await;
        assert!(w.list(12).is_due());
        w.released("v1.5.0", "ahead");
        w.after(11).await;
        w.after(60).await;
        assert_eq!(w.what(), ["pull.merged", "pull.shipped", "pull.live"]);
        let expected = match done {
            false => vec![(
                "Deploy steps to do".to_string(),
                "ENG-1301 is in v1.5.0 and \"add PAYMENTS_KEY to production\" is not done."
                    .to_string(),
            )],
            true => vec![],
        };
        assert_eq!(w.told(), expected, "done: {done}");
        let again = w.r.app.deploy_steps.take_live_alert(URL, "v1.6.0", w.now);
        assert_eq!(again.unwrap(), None);
    }
}

#[tokio::test]
async fn a_merge_on_the_forge_without_a_session_comes_due_and_alerts_once() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.shows_nothing();
    w.step(12, BACKFILL, When::After);
    w.forge_says("MERGED", 0);
    w.after(11).await;
    assert!(w.list(12).is_due());

    let cfg = w.r.app.config().unwrap();
    let view =
        w.r.app
            .state
            .view(&cfg, w.r.app.ports.as_ref(), "localhost");
    let store = &w.r.app.deploy_steps;
    let told = steps::to_tell(store, &view, Local::now());
    assert_eq!(told.len(), 1);
    assert_eq!(steps::to_tell(store, &view, Local::now()), vec![], "once");
    let push = steps::own(&PhoneNotifications::default(), &told[0], None).unwrap();
    assert_eq!(push.message, "ENG-1301 merged: 1 deploy step to do.");
}

#[tokio::test]
async fn a_merge_whose_line_was_deleted_still_makes_its_steps_due() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.step(12, BACKFILL, When::After);
    w.tap();
    w.shows_nothing();
    w.r.app.journal.delete(Delete::whole(Who::You)).unwrap();
    w.forge_says("MERGED", 1);
    w.after(30).await;
    assert_eq!(w.asked("pullRequest(number"), 0, "its forge is not asked");
    assert!(w.list(12).is_due());
}

#[tokio::test]
async fn a_closed_pull_request_with_steps_to_do_is_asked_after_thirty_days() {
    let mut w = watch();
    w.shows("open");
    w.after(0).await;
    w.shows_nothing();
    w.step(12, BACKFILL, When::After);
    w.forge_says("CLOSED", 0);
    w.after(44640).await;
    let asked = w.asked("pullRequest(number");
    assert_eq!(asked, 1);
    assert_eq!(w.list(12).stage(), Stage::SetAside);
    w.after(5).await;
    assert_eq!(w.asked("pullRequest(number"), asked + 1);
    w.after(5).await;
    assert_eq!(w.asked("pullRequest(number"), asked + 2);
}

#[tokio::test]
async fn a_merged_head_never_read_is_read_once_by_its_address() {
    use crate::deploy_steps::Status;
    let mut w = watch();
    suggest_steps(&w.r, true);
    let commits = json!({ "data": { "repository": { "pullRequest": { "commits": { "nodes": [
        { "commit": { "oid": "4f1c2d9e7a", "message": "Store regions\n\nAfter deploy, run `rake accounts:backfill_regions` once." } },
    ] } } } } });
    w.r.fake
        .stub("commits(last: 100)", Output::ok_with(&commits.to_string()));
    let file = json!({ "filename": "config/initializers/mailer.rb", "additions": 1, "deletions": 0,
        "patch": "@@ -0,0 +1 @@\n+key = ENV.fetch(\"MAILER_API_KEY\")" });
    w.r.fake
        .stub("pulls/12/files", Output::ok_with(&format!("{file}\n")));
    w.shows("open");
    w.after(0).await;
    w.shows_nothing();
    w.forge_says("MERGED", 0);
    w.after(11).await;

    let list = w.list(12);
    assert!(list.is_due());
    let steps: Vec<(&str, Status, &str)> = list
        .steps
        .iter()
        .map(|s| (s.text.as_str(), s.status, s.head.as_str()))
        .collect();
    assert_eq!(
        steps,
        [
            (
                "After deploy, run `rake accounts:backfill_regions` once.",
                Status::Suggested,
                HEAD
            ),
            ("Set MAILER_API_KEY in production", Status::Suggested, HEAD),
        ]
    );
    assert_eq!(list.work.branch, "eng-1301-inbox");
    let files: Vec<String> = w.r.fake.calls().iter().map(|c| c.join(" ")).collect();
    let files: Vec<&String> = files
        .iter()
        .filter(|c| c.contains("pulls/12/files"))
        .collect();
    assert_eq!(files.len(), 1);
    assert!(files[0].contains("cd '/'"), "by its address: {files:?}");
    let asks = w.asked("releases(first");
    for minutes in [11, 60, 60] {
        w.polls().await;
        w.after(minutes).await;
    }
    w.shipped = Shipped::load(w.r._dir.path().join("shipped.json"));
    w.after(60).await;
    assert_eq!(w.asked("releases(first"), asks + 4, "asked at each round");
    assert_eq!(w.asked("pulls/12/files"), 1, "once");
    assert_eq!(w.asked("commits(last: 100)"), 1);
}

fn note(repo: &str, number: u64, title: &str) -> crate::journal::PullNote {
    let url = format!("https://github.com/{repo}/pull/{number}");
    crate::journal::PullNote {
        title: title.into(),
        ..crate::journal::PullNote::at(&url).unwrap()
    }
}

fn log_shipped(r: &Rig, note: &crate::journal::PullNote, at: DateTime<Local>, says: &str) {
    let merged = crate::journal::stamp(at);
    r.app.journal.record(Entry {
        pull: Some(note.clone()),
        ..Entry::by(Who::You, "pull.merged", "Merged").at(at)
    });
    r.app.journal.record(Entry {
        pull: Some(note.clone()),
        merged: merged.clone(),
        outside: says.into(),
        ..Entry::by(Who::Yardbell, "pull.shipped", "Shipped").at(at)
    });
}

fn numbers(page: &Value) -> Vec<u64> {
    let pulls = page["pulls"].as_array().unwrap();
    pulls
        .iter()
        .map(|p| p["number"].as_u64().unwrap())
        .collect()
}

#[tokio::test]
async fn shipped_is_filtered_by_words_repository_steps_and_release() {
    let r = rig();
    let c = cookie(&r.app).await;
    let now = Local::now();
    let refunds = note("acme/site", 31, "Count refunds");
    log_shipped(&r, &refunds, now - Duration::days(9), "Refunds count.");
    let search = note("acme/site", 30, "Faster search");
    log_shipped(
        &r,
        &search,
        now - Duration::hours(2),
        "Search answers in half the time.",
    );
    let inbox = note("commslayer/app", 12, "Fix the inbox");
    log_shipped(
        &r,
        &inbox,
        now - Duration::hours(1),
        "The inbox keeps its place.",
    );
    let merged = crate::journal::stamp(now - Duration::hours(1));
    let live = crate::journal::pulls::live(&inbox, &merged, "v1.0");
    r.app.journal.record(live.at(now - Duration::minutes(30)));
    let added = r.app.deploy_steps.add(
        &Key::Pull {
            url: pull_key(&search.url).unwrap(),
        },
        &Work::default(),
        BACKFILL,
        Some(When::After),
        &Origin::You,
        now,
    );
    added.unwrap();

    let page = |query: &str| {
        let (r, c) = (&r, c.clone());
        let path = format!("/api/activity/shipped{query}");
        async move {
            let (status, body) = get_json(r, path, c).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body
        }
    };
    let all = page("").await;
    assert_eq!(numbers(&all), [12, 30]);
    assert_eq!(all["repos"], json!(["acme/site", "commslayer/app"]));
    let older = all["older"].as_str().unwrap().replace('+', "%2B");
    assert!(all["pulls"][1]["deploy_steps"].is_object(), "{all}");

    let cases: [(&str, &[u64]); 11] = [
        ("?q=%2312", &[12]),
        ("?q=30", &[30]),
        ("?q=INBOX", &[12]),
        ("?q=half%20the%20time", &[30]),
        ("?q=acme", &[30]),
        ("?q=nothing%20like%20it", &[]),
        ("?repo=acme/site", &[30]),
        ("?repo=Commslayer/App", &[12]),
        ("?steps=1", &[30]),
        ("?unreleased=1", &[30]),
        ("?repo=commslayer/app&unreleased=1", &[]),
    ];
    for (query, shown) in cases {
        let body = page(query).await;
        assert_eq!(numbers(&body), shown, "{query}");
        assert_eq!(body["older"], all["older"], "{query} still goes back");
    }

    let back = page(&format!("?before={older}&repo=acme/site&unreleased=1")).await;
    assert_eq!(numbers(&back), [31]);
    let back = page(&format!("?before={older}&steps=1")).await;
    assert_eq!(numbers(&back), Vec::<u64>::new());
    assert_eq!(back["repos"], all["repos"]);
    let unknown = page("?repo=other/thing").await;
    assert_eq!(
        unknown["repos"],
        json!(["acme/site", "commslayer/app", "other/thing"]),
        "the repository asked for is offered"
    );
}
