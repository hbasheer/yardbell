use super::*;
use crate::connectors::tests::stub;
use crate::deploy_steps::{Found, Origin, When};
use crate::pulls::github_api::{GitHubApi, GitHubEither};
use crate::pulls::gitlab_stub::{serve, Answers};
use crate::pulls::{Forge, GitHub, Remotes};
use crate::shell::Output;
use crate::ssh::Ssh;
use crate::testing::FakeRunner;
use std::sync::Arc;

const MERGED: &str = "1111111111111111111111111111111111111111";
const FIRST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SECOND: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const THIRD: &str = "cccccccccccccccccccccccccccccccccccccccc";

struct Rig {
    fake: Arc<FakeRunner>,
    pulls: Pulls,
    cfg: Config,
    m: Machine,
    _dir: tempfile::TempDir,
}

fn rig_with(github: Arc<dyn Forge>, fake: Arc<FakeRunner>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let ssh = Ssh::new(dir.path().join("ssh"));
    let cfg: Config = Config::load(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/yardbell.yml"
    )))
    .unwrap();
    Rig {
        pulls: Pulls::new(
            github,
            Arc::new(GitLab::new()),
            Remotes::new(fake.clone(), ssh),
            dir.path().join("pulls.json"),
        ),
        fake,
        cfg,
        m: serde_yaml::from_str("name: hp\nlocal: true\nroot: /r\n").unwrap(),
        _dir: dir,
    }
}

fn rig() -> Rig {
    let fake = Arc::new(FakeRunner::default());
    let ssh = Ssh::new(std::path::PathBuf::from("/tmp/ssh"));
    rig_with(Arc::new(GitHub::new(fake.clone(), ssh)), fake)
}

fn github() -> PrRef {
    PrRef::parse("https://github.com/acme/demo-app/pull/77").unwrap()
}

fn ended(state: &str) -> String {
    json!({ "data": { "repository": { "pullRequest": {
        "state": state, "title": "Count refunds", "headRefOid": "abc",
        "mergedAt": "2026-12-18T09:00:00Z", "mergeCommit": { "oid": MERGED },
    } } } })
    .to_string()
}

fn release(name: &str, at: &str, commit: &str) -> Value {
    json!({ "tagName": name, "isDraft": false, "isPrerelease": false, "publishedAt": at,
        "tagCommit": { "oid": commit } })
}

fn releases(releases: Vec<Value>, tags: Vec<Value>) -> String {
    json!({ "data": { "repository": { "releases": { "nodes": releases }, "refs": { "nodes": tags } } } })
        .to_string()
}

fn merge() -> Merge {
    Merge {
        state: "merged".into(),
        at: "2026-12-18T09:00:00Z".into(),
        commit: MERGED.into(),
        ..Merge::default()
    }
}

impl Rig {
    async fn live(&self, pr: &PrRef, looked: &str) -> Result<Live, String> {
        self.pulls
            .release_with(&self.cfg, &[], &self.m, pr, &merge(), looked)
            .await
    }

    fn compared(&self) -> usize {
        let calls = self.fake.calls();
        calls
            .iter()
            .filter(|c| c.join(" ").contains("/compare/"))
            .count()
    }

    fn answers(&self, commit: &str, status: &str) {
        self.fake.stub(
            &format!("compare/{MERGED}...{commit}"),
            Output::ok_with(&format!("{status}\n")),
        );
    }
}

#[tokio::test]
async fn gh_tells_how_a_pull_request_ended_without_its_folder() {
    let r = rig();
    r.fake.stub("graphql", Output::ok_with(&ended("MERGED")));
    let got = r.pulls.merge_of(&r.cfg, &[], &r.m, &github()).await;
    assert_eq!(
        got.unwrap(),
        Merge {
            title: "Count refunds".into(),
            head: "abc".into(),
            ..merge()
        }
    );
    let call = r.fake.calls().concat().join(" ");
    assert!(call.contains("cd '/'"), "{call}");
    assert!(
        call.contains("gh api graphql -f name='demo-app' -F number=77 -f owner='acme' -f query='"),
        "{call}"
    );
}

#[tokio::test]
async fn gh_on_another_host_is_told_which() {
    let r = rig();
    r.fake.stub("graphql", Output::ok_with(&ended("OPEN")));
    let pr = PrRef::parse("https://git.acme.test/acme/demo-app/pull/77").unwrap();
    let got = r.pulls.merge_of(&r.cfg, &[], &r.m, &pr).await.unwrap();
    assert_eq!(got.state, "open");
    let call = r.fake.calls().concat().join(" ");
    assert!(
        call.contains("gh api --hostname 'git.acme.test' graphql"),
        "{call}"
    );
}

#[tokio::test]
async fn a_forge_that_does_not_answer_says_why() {
    let r = rig();
    r.fake.stub(
        "graphql",
        Output::failed(1, "gh: Could not resolve to a Repository\n"),
    );
    let got = r.pulls.merge_of(&r.cfg, &[], &r.m, &github()).await;
    assert_eq!(
        got.unwrap_err(),
        "gh could not answer: gh: Could not resolve to a Repository"
    );
    r.fake.restub("graphql", Output::failed(127, ""));
    let got = r.pulls.merge_of(&r.cfg, &[], &r.m, &github()).await;
    assert_eq!(
        got.unwrap_err(),
        "gh is not installed or not signed in on hp"
    );
    let mut cfg = r.cfg.clone();
    cfg.pull_requests.use_github = false;
    let asked = r.fake.calls().len();
    let got = r.pulls.merge_of(&cfg, &[], &r.m, &github()).await;
    assert!(
        got.is_err() && r.fake.calls().len() == asked,
        "GitHub is off"
    );
}

#[tokio::test]
async fn the_first_release_with_the_merge_commit_is_the_one() {
    let r = rig();
    r.fake.stub(
        "graphql",
        Output::ok_with(&releases(
            vec![
                release("v1.3", "2026-12-18T12:00:00Z", THIRD),
                release("v1.2", "2026-12-18T11:00:00Z", SECOND),
                release("v1.1.9", "2026-12-18T10:00:00Z", FIRST),
                release("v1.1", "2026-12-17T10:00:00Z", "dddd"),
            ],
            vec![],
        )),
    );
    r.answers(FIRST, "diverged");
    r.answers(SECOND, "ahead");
    r.answers(THIRD, "ahead");
    assert_eq!(r.live(&github(), "").await, Ok(Live::In("v1.2".into())));
    assert_eq!(r.compared(), 2, "v1.1 is older than the merge");
}

#[tokio::test]
async fn a_release_without_the_commit_is_compared_once() {
    let r = rig();
    let first = release("v1.1.9", "2026-12-18T10:00:00Z", FIRST);
    r.fake
        .stub("graphql", Output::ok_with(&releases(vec![first], vec![])));
    r.answers(FIRST, "behind");
    let looked = "2026-12-18T10:00:00Z";
    assert_eq!(r.live(&github(), "").await, Ok(Live::NotYet(looked.into())));
    assert_eq!(
        r.live(&github(), looked).await,
        Ok(Live::NotYet(looked.into()))
    );
    assert_eq!(r.compared(), 1);
}

#[tokio::test]
async fn drafts_never_count_and_pre_releases_only_alone() {
    let r = rig();
    let mut draft = release("v2", "2026-12-18T10:00:00Z", FIRST);
    draft["isDraft"] = json!(true);
    let mut early = release("v2-rc1", "2026-12-18T11:00:00Z", SECOND);
    early["isPrerelease"] = json!(true);
    r.answers(FIRST, "ahead");
    r.answers(SECOND, "ahead");
    r.answers(THIRD, "ahead");
    let full = release("v2", "2026-12-18T12:00:00Z", THIRD);
    r.fake.stub(
        "graphql",
        Output::ok_with(&releases(vec![draft.clone(), early.clone(), full], vec![])),
    );
    assert_eq!(r.live(&github(), "").await, Ok(Live::In("v2".into())));
    assert_eq!(r.compared(), 1);
    let only_early = releases(vec![draft, early], vec![]);
    r.fake.restub("graphql", Output::ok_with(&only_early));
    assert_eq!(r.live(&github(), "").await, Ok(Live::In("v2-rc1".into())));
}

#[tokio::test]
async fn a_repository_without_releases_goes_by_its_tags() {
    let r = rig();
    let light = json!({ "name": "v7", "target": { "oid": SECOND, "committedDate": "2026-12-18T11:00:00Z" } });
    let annotated = json!({ "name": "v6", "target": { "oid": "eeee",
        "target": { "oid": MERGED, "committedDate": "2026-12-18T08:59:59Z" } } });
    r.fake.stub(
        "graphql",
        Output::ok_with(&releases(vec![], vec![light, annotated])),
    );
    r.answers(MERGED, "identical");
    r.answers(SECOND, "ahead");
    assert_eq!(
        r.live(&github(), "").await,
        Ok(Live::In("v6".into())),
        "the merge commit itself can carry the tag"
    );
    r.fake
        .restub("graphql", Output::ok_with(&releases(vec![], vec![])));
    assert_eq!(
        r.live(&github(), "").await,
        Ok(Live::NotYet(String::new())),
        "neither releases nor tags"
    );
}

#[tokio::test]
async fn a_release_that_cannot_be_compared_does_not_have_the_commit() {
    let r = rig();
    let first = release("v1.1.9", "2026-12-18T10:00:00Z", FIRST);
    r.fake
        .stub("graphql", Output::ok_with(&releases(vec![first], vec![])));
    r.fake.stub(
        "/compare/",
        Output::failed(1, "gh: No common ancestor between a and b. (HTTP 404)"),
    );
    assert!(matches!(r.live(&github(), "").await, Ok(Live::NotYet(_))));
    r.fake.restub(
        "/compare/",
        Output::failed(1, "gh: Server Error (HTTP 502)"),
    );
    assert!(r.live(&github(), "").await.is_err(), "asked again later");
}

#[tokio::test]
async fn a_token_asks_github_the_same_without_gh() {
    let s = stub().await;
    s.answer("/graphql", 200, &ended("MERGED"));
    let fake = Arc::new(FakeRunner::default());
    let remotes = Remotes::new(fake.clone(), Ssh::new(std::path::PathBuf::from("/tmp/ssh")));
    let api = Arc::new(GitHubApi::new(remotes).with_base(&s.base));
    let gh = GitHub::new(fake.clone(), Ssh::new(std::path::PathBuf::from("/tmp/ssh")));
    let either = GitHubEither::new(Arc::new(gh), api.clone());
    let cfg = crate::config::PullRequests {
        github_via: crate::config::GithubVia::Token,
        ..Default::default()
    };
    either.configure(&cfg, &Err("no secrets".into()));
    api.set_token(Ok("shh-gh-token".into()));
    let r = rig_with(Arc::new(either), fake);

    let got = r.pulls.merge_of(&r.cfg, &[], &r.m, &github()).await;
    assert_eq!(got.unwrap().commit, MERGED);
    let found = releases(
        vec![release("v1.2", "2026-12-18T11:00:00Z", SECOND)],
        vec![],
    );
    s.answer("/graphql", 200, &found);
    let compare = format!("/repos/acme/demo-app/compare/{MERGED}...{SECOND}?per_page=1");
    s.answer(&compare, 200, r#"{"status":"ahead"}"#);
    assert_eq!(r.live(&github(), "").await, Ok(Live::In("v1.2".into())));
    s.answer(&compare, 404, "{}");
    assert!(matches!(r.live(&github(), "").await, Ok(Live::NotYet(_))));
    assert!(r.fake.calls().is_empty(), "{:?}", r.fake.calls());

    let pr = PrRef::parse("https://git.acme.test/acme/demo-app/pull/77").unwrap();
    let asked = s.urls().len();
    let why = r.pulls.merge_of(&r.cfg, &[], &r.m, &pr).await.unwrap_err();
    assert!(why.contains("the GitHub token is not sent there"), "{why}");
    assert_eq!(s.urls().len(), asked);
}

#[tokio::test]
async fn gitlab_tells_the_commit_that_came_onto_the_branch() {
    let mr = |merge: Value, squash: Value| {
        json!({ "iid": 12, "state": "merged", "title": "Fix login", "sha": "abc",
            "merged_at": "2026-12-18T09:00:00.000Z", "merge_commit_sha": merge, "squash_commit_sha": squash })
        .to_string()
    };
    for (merge, squash, commit) in [
        (json!(MERGED), json!("squashed"), MERGED),
        (Value::Null, json!("squashed"), "squashed"),
        (Value::Null, Value::Null, "abc"),
    ] {
        let s = serve(Answers {
            mr: (200, mr(merge, squash)),
            ..Answers::default()
        })
        .await;
        let r = rig();
        let pr = PrRef::parse("https://git.commslayer.com/acme/app/-/merge_requests/12").unwrap();
        let hosts = [s.access("glpat-good")];
        let got = r.pulls.merge_of(&r.cfg, &hosts, &r.m, &pr).await.unwrap();
        assert_eq!(
            (got.state.as_str(), got.commit.as_str()),
            ("merged", commit)
        );
        let none = r.pulls.merge_of(&r.cfg, &[], &r.m, &pr).await;
        assert_eq!(
            none.unwrap_err(),
            "git.commslayer.com is not connected in Settings"
        );
    }
}

#[tokio::test]
async fn gitlab_names_the_oldest_tag_with_the_commit() {
    let tag = |name: &str, at: &str| json!({ "name": name, "commit": { "committed_date": at } });
    let s = serve(Answers {
        refs: json!([{ "type": "tag", "name": "v2.1" }, { "type": "tag", "name": "v2.0" }])
            .to_string(),
        tags: json!([
            tag("v2.1", "2026-12-19T10:00:00.000+02:00"),
            tag("v2.0", "2026-12-18T10:00:00.000+02:00"),
            tag("v1.9", "2026-12-01T10:00:00.000+02:00"),
        ])
        .to_string(),
        ..Answers::default()
    })
    .await;
    let r = rig();
    let pr = PrRef::parse("https://git.commslayer.com/acme/app/-/merge_requests/12").unwrap();
    let hosts = [s.access("glpat-good")];
    let merge = merge();
    let live = || r.pulls.release_with(&r.cfg, &hosts, &r.m, &pr, &merge, "");
    assert_eq!(live().await, Ok(Live::In("v2.0".into())));
    assert_eq!(
        s.asked(&format!(
            "/projects/acme%2Fapp/repository/commits/{MERGED}/refs?type=tag"
        )),
        1
    );
    s.answers.lock().unwrap().refs = "[]".into();
    assert_eq!(live().await, Ok(Live::NotYet(String::new())));
}

const MAILER: &str = "@@ -0,0 +1 @@\n+key = ENV.fetch(\"MAILER_API_KEY\")";
const REGIONS: &str = "Store regions\n\nAfter deploy, run `rake accounts:backfill_regions` once.";

fn regions_then_mailer() -> Vec<(&'static str, When)> {
    vec![
        (
            "After deploy, run `rake accounts:backfill_regions` once.",
            When::After,
        ),
        ("Set MAILER_API_KEY in production", When::Before),
    ]
}

fn said(found: &[Found]) -> Vec<(&str, When)> {
    found.iter().map(|f| (f.text.as_str(), f.when)).collect()
}

#[tokio::test]
async fn gh_reads_the_change_and_the_commits_by_address() {
    let r = rig();
    let file = json!({ "filename": "config/initializers/mailer.rb", "previous_filename": null,
        "additions": 1, "deletions": 0, "patch": MAILER });
    r.fake
        .stub("pulls/77/files", Output::ok_with(&format!("{file}\n")));
    let commits = json!({ "data": { "repository": { "pullRequest": { "commits": { "nodes": [
        { "commit": { "oid": "4f1c2d9e7a", "message": REGIONS } },
    ] } } } } });
    r.fake
        .stub("commits(last: 100)", Output::ok_with(&commits.to_string()));
    let got = r
        .pulls
        .found_at(&r.cfg, &[], &r.m, &github())
        .await
        .unwrap();
    assert_eq!(said(&got), regions_then_mailer());
    assert_eq!(
        got[0].from,
        Origin::Commit {
            sha: "4f1c2d9".into()
        }
    );
    assert_eq!(
        got[1].from,
        Origin::Change {
            file: "config/initializers/mailer.rb".into(),
            line: 1
        }
    );
    let calls: Vec<String> = r.fake.calls().iter().map(|c| c.join(" ")).collect();
    assert!(calls.iter().all(|c| c.contains("cd '/'")), "{calls:?}");
    assert!(
        calls
            .iter()
            .any(|c| c
                .contains("gh api --paginate 'repos/acme/demo-app/pulls/77/files?per_page=100'")),
        "{calls:?}"
    );
    r.fake
        .restub("pulls/77/files", Output::failed(1, "HTTP 404: Not Found"));
    let why = r.pulls.found_at(&r.cfg, &[], &r.m, &github()).await;
    assert_eq!(
        why,
        Err("gh could not list the changed files: HTTP 404: Not Found".into())
    );
}

#[tokio::test]
async fn gitlab_reads_the_change_and_the_commits_by_address() {
    let diffs = json!([{ "new_path": "config/initializers/mailer.rb",
        "old_path": "config/initializers/mailer.rb", "diff": format!("{MAILER}\n") }]);
    let newest_first = json!([
        { "id": "9b0e11aa52", "message": "Tell support\n\nBefore deploying, tell support." },
        { "id": "4f1c2d9e7a", "message": REGIONS },
    ]);
    let s = serve(Answers {
        diffs: vec![diffs.to_string()],
        commits: newest_first.to_string(),
        ..Answers::default()
    })
    .await;
    let r = rig();
    let access = s.access("glpat-good");
    let at = format!("https://{}/acme/app/-/merge_requests/12", access.host);
    let pr = PrRef::parse(&at).unwrap();
    let got = r
        .pulls
        .found_at(&r.cfg, &[access], &r.m, &pr)
        .await
        .unwrap();
    let mut wanted = regions_then_mailer();
    wanted.insert(1, ("Before deploying, tell support.", When::Before));
    assert_eq!(said(&got), wanted);
    assert_eq!(s.asked("/merge_requests/12/commits?per_page=100"), 1);
    assert_eq!(s.asked("/merge_requests/12/diffs"), 1);
    assert!(r.fake.calls().is_empty(), "{:?}", r.fake.calls());
    let none = r.pulls.found_at(&r.cfg, &[], &r.m, &pr).await;
    assert!(none.unwrap_err().ends_with("is not connected in Settings"));
}
