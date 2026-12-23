use super::github_api::{GitHubApi, GitHubEither};
use super::{Fetched, Forge, Remotes};
use crate::config::{GithubVia, Machine, PullRequests};
use crate::connectors::tests::stub;
use crate::shell::Output;
use crate::ssh::Ssh;
use crate::testing::FakeRunner;
use serde_json::json;
use std::sync::Arc;

fn machine() -> Machine {
    serde_yaml::from_str("name: hp\nlocal: true\nroot: /r\n").unwrap()
}

fn remotes(fake: &Arc<FakeRunner>, url: &str) -> Remotes {
    fake.stub("remote get-url", Output::ok_with(url));
    Remotes::new(fake.clone(), Ssh::new(std::path::PathBuf::from("/tmp/ssh")))
}

fn api(fake: &Arc<FakeRunner>, base: &str, url: &str) -> GitHubApi {
    let api = GitHubApi::new(remotes(fake, url)).with_base(base);
    api.set_token(Ok("shh-gh-token".into()));
    api
}

fn pull(state: &str, number: u64) -> serde_json::Value {
    json!({
        "number": number, "url": format!("https://github.com/acme/app/pull/{number}"),
        "title": "Fix login", "state": state, "isDraft": false, "reviewDecision": "CHANGES_REQUESTED",
        "headRefOid": "abc", "mergeable": "CONFLICTING", "baseRefName": "main", "author": { "login": "me" }, "createdAt": "2026-10-30T10:00:00Z",
        "comments": { "nodes": [{ "id": "c1", "author": { "login": "reviewer" }, "body": "Please fix", "url": "https://github.com/c1", "viewerDidAuthor": false, "isMinimized": false }] },
        "reviews": { "nodes": [{ "id": "r1", "author": { "login": "reviewer" }, "body": "No", "state": "CHANGES_REQUESTED" }] },
        "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [
            { "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://github.com/acme/app/actions/runs/1/job/2",
              "checkSuite": { "workflowRun": { "workflow": { "name": "CI" } } } },
            { "__typename": "StatusContext", "context": "lint", "state": "SUCCESS", "targetUrl": "https://ci.example/1" },
        ] } } } }] },
    })
}

fn answer(nodes: Vec<serde_json::Value>) -> String {
    json!({ "data": { "repository": { "pullRequests": { "nodes": nodes } } } }).to_string()
}

#[tokio::test]
async fn a_token_reads_a_pull_request_as_gh_does() {
    let s = stub().await;
    s.answer("/graphql", 200, &answer(vec![pull("OPEN", 12)]));
    let fake = Arc::new(FakeRunner::default());
    let got = api(&fake, &s.base, "git@github.com:acme/app.git")
        .fetch(&machine(), "/r/app", "fix")
        .await;
    let Fetched::Found(found) = got else {
        panic!("{got:?}")
    };
    assert_eq!(found.number, 12);
    assert_eq!(found.ci, super::Ci::Failing);
    assert_eq!(found.failed[0].name, "CI / test");
    assert_eq!(found.mergeable, super::Mergeable::Conflicting);
    assert_eq!(found.base, "main");
    assert!(
        found.notes.iter().any(|n| n.id == "c1"),
        "{:?}",
        found.notes
    );
    let calls = fake.calls().concat().join(" ");
    assert!(
        !calls.contains("shh-gh-token"),
        "the token stays off every command line"
    );
    assert!(!calls.contains("gh pr"), "it needs no gh");
}

#[tokio::test]
async fn an_open_pull_request_comes_before_a_closed_one() {
    let s = stub().await;
    s.answer(
        "/graphql",
        200,
        &answer(vec![pull("CLOSED", 3), pull("OPEN", 12)]),
    );
    let fake = Arc::new(FakeRunner::default());
    let got = api(&fake, &s.base, "git@github.com:acme/app.git")
        .fetch(&machine(), "/r/app", "fix")
        .await;
    assert!(matches!(got, Fetched::Found(p) if p.number == 12));
}

#[tokio::test]
async fn a_token_reads_the_checks_of_the_base_branch() {
    let s = stub().await;
    let checks = json!([{
        "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "FAILURE",
        "checkSuite": { "workflowRun": { "workflow": { "name": "CI" } } },
    }]);
    let commit = json!({ "oid": "m1", "statusCheckRollup": { "contexts": { "nodes": checks } } });
    let body = json!({ "data": { "repository": { "ref": { "target": commit } } } });
    s.answer("/graphql", 200, &body.to_string());
    let fake = Arc::new(FakeRunner::default());
    let api = api(&fake, &s.base, "git@github.com:acme/app.git");
    let base = api.base_checks(&machine(), "/r/app", "main").await.unwrap();
    assert_eq!(
        (base.head.as_str(), base.failed, base.settled),
        ("m1", vec!["CI / test".to_string()], true)
    );
    s.answer("/graphql", 502, "");
    assert_eq!(api.base_checks(&machine(), "/r/app", "main").await, None);
}

#[tokio::test]
async fn no_pull_request_is_said_so() {
    let s = stub().await;
    s.answer("/graphql", 200, &answer(vec![]));
    let fake = Arc::new(FakeRunner::default());
    let api = api(&fake, &s.base, "git@github.com:acme/app.git");
    assert_eq!(
        api.fetch(&machine(), "/r/app", "fix").await,
        Fetched::NoPull
    );
    assert_eq!(api.problem(), None);
}

#[tokio::test]
async fn a_refused_token_is_named_and_kept_as_the_problem() {
    let s = stub().await;
    s.answer("/graphql", 401, r#"{"message":"Bad credentials"}"#);
    let fake = Arc::new(FakeRunner::default());
    let api = api(&fake, &s.base, "git@github.com:acme/app.git");
    let got = api.fetch(&machine(), "/r/app", "fix").await;
    assert!(
        matches!(&got, Fetched::Failed(e) if e.contains("refused") && !e.contains("shh-gh-token")),
        "{got:?}"
    );
    assert!(api.problem().unwrap().contains("refused"));
}

#[tokio::test]
async fn a_missing_secret_says_so_and_asks_nothing() {
    let fake = Arc::new(FakeRunner::default());
    let api = GitHubApi::new(remotes(&fake, "git@github.com:acme/app.git"))
        .with_base("http://127.0.0.1:1");
    api.set_token(Err("the secret github_pr is not set".into()));
    let got = api.fetch(&machine(), "/r/app", "fix").await;
    assert!(
        matches!(&got, Fetched::Failed(e) if e.contains("github_pr")),
        "{got:?}"
    );
}

#[tokio::test]
async fn another_host_is_not_asked_with_the_token() {
    let s = stub().await;
    s.answer("/graphql", 200, &answer(vec![pull("OPEN", 12)]));
    let fake = Arc::new(FakeRunner::default());
    let got = api(&fake, &s.base, "git@git.example.com:acme/app.git")
        .fetch(&machine(), "/r/app", "fix")
        .await;
    assert!(
        matches!(&got, Fetched::Failed(e) if e.contains("git.example.com")),
        "{got:?}"
    );
}

#[tokio::test]
async fn a_failed_job_log_is_read_with_the_token() {
    let s = stub().await;
    s.answer(
        "/repos/acme/app/actions/jobs/2/logs",
        200,
        "2026-10-28T10:01:05.1Z test login FAILED\n",
    );
    let fake = Arc::new(FakeRunner::default());
    let check = super::Check {
        name: "test".into(),
        url: "https://github.com/acme/app/actions/runs/1/job/2".into(),
        log: String::new(),
    };
    let log = api(&fake, &s.base, "git@github.com:acme/app.git")
        .failure_log(&machine(), "/r/app", &check)
        .await;
    assert!(log.contains("test login FAILED"), "{log}");
}

#[tokio::test]
async fn the_setting_picks_which_way_github_is_asked() {
    let s = stub().await;
    s.answer("/graphql", 200, &answer(vec![pull("OPEN", 12)]));
    let fake = Arc::new(FakeRunner::default());
    let either = GitHubEither::new(
        Arc::new(super::GitHub::new(
            fake.clone(),
            Ssh::new(std::path::PathBuf::from("/tmp/ssh")),
        )),
        Arc::new(GitHubApi::new(remotes(&fake, "git@github.com:acme/app.git")).with_base(&s.base)),
    );
    fake.stub(
        "gh pr view",
        Output::ok_with(include_str!("../../tests/fixtures/gh_pr_view.json")),
    );
    let mut cfg = PullRequests::default();
    either.configure(&cfg, &Err("no secrets".into()));
    assert!(matches!(
        either.fetch(&machine(), "/r/app", "fix").await,
        Fetched::Found(_)
    ));
    assert!(fake.calls().concat().join(" ").contains("gh pr view"));
    cfg.github_via = GithubVia::Token;
    cfg.github_token = "${secret:github_pr}".into();
    either.configure(&cfg, &Err("no secrets".into()));
    let got = either.fetch(&machine(), "/r/app", "fix").await;
    assert!(matches!(&got, Fetched::Failed(_)), "{got:?}");
}

#[test]
fn the_token_query_asks_whether_it_can_merge() {
    assert!(super::github_api::QUERY.contains("mergeable"));
    assert!(super::github_api::QUERY.contains("baseRefName"));
}

#[tokio::test]
async fn a_token_merges_at_the_commit_it_was_checked_at() {
    let s = stub().await;
    s.answer("/repos/acme/app/pulls/12/merge", 200, r#"{"merged":true}"#);
    let fake = Arc::new(FakeRunner::default());
    let api = api(&fake, &s.base, "git@github.com:acme/app.git");
    let mut found =
        super::github::parse_view(include_str!("../../tests/fixtures/gh_pr_view.json")).unwrap();
    found.head = "abc".into();
    api.merge(
        &machine(),
        "/r/app",
        "fix",
        &found,
        crate::config::MergeMethod::Rebase,
    )
    .await
    .unwrap();
    let asked = s.asked.lock().unwrap().clone();
    let (method, at, auth, body) = asked.last().unwrap();
    assert_eq!(
        (method.as_str(), at.as_str()),
        ("PUT", "/repos/acme/app/pulls/12/merge")
    );
    assert_eq!(auth, "Bearer shh-gh-token");
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(body, json!({ "merge_method": "rebase", "sha": "abc" }));

    s.answer(
        "/repos/acme/app/pulls/12/merge",
        409,
        r#"{"message":"Head branch was modified"}"#,
    );
    let why = api
        .merge(
            &machine(),
            "/r/app",
            "fix",
            &found,
            crate::config::MergeMethod::Merge,
        )
        .await
        .unwrap_err();
    assert_eq!(
        why,
        "the branch has new commits since Yardbell checked it, so it was not merged"
    );
    s.answer(
        "/repos/acme/app/pulls/12/merge",
        405,
        r#"{"message":"Required status check \"test\" is expected."}"#,
    );
    let why = api
        .merge(
            &machine(),
            "/r/app",
            "fix",
            &found,
            crate::config::MergeMethod::Merge,
        )
        .await
        .unwrap_err();
    assert_eq!(
        why,
        "GitHub will not merge it: Required status check \"test\" is expected."
    );
}

#[tokio::test]
async fn a_token_reads_the_changed_files_page_by_page() {
    let s = stub().await;
    let page = |range: std::ops::Range<u32>| {
        json!(range
            .map(|i| json!({ "filename": format!("app/f{i}.rb"), "additions": 1, "deletions": 1 }))
            .collect::<Vec<_>>())
        .to_string()
    };
    s.answer(
        "/repos/acme/app/pulls/12/files?per_page=100&page=1",
        200,
        &page(0..100),
    );
    s.answer(
        "/repos/acme/app/pulls/12/files?per_page=100&page=2",
        200,
        &page(100..101),
    );
    let fake = Arc::new(FakeRunner::default());
    let got = api(&fake, &s.base, "git@github.com:acme/app.git")
        .changes(&machine(), "/r/app", "fix", 12)
        .await
        .unwrap();
    assert_eq!(got.files.len(), 101);
    assert_eq!(got.files[100], ("app/f100.rb".to_string(), 2));
    assert!(!got.hidden);
    assert!(!s.urls().iter().any(|u| u.contains("page=3")));
}

#[tokio::test]
async fn a_token_lists_both_names_of_a_renamed_file() {
    let s = stub().await;
    s.answer(
        "/repos/acme/app/pulls/12/files?per_page=100&page=1",
        200,
        &json!([{ "filename": "docs/ci.yml", "previous_filename": ".github/workflows/ci.yml", "additions": 2, "deletions": 1 }])
            .to_string(),
    );
    let fake = Arc::new(FakeRunner::default());
    let got = api(&fake, &s.base, "git@github.com:acme/app.git")
        .changes(&machine(), "/r/app", "fix", 12)
        .await
        .unwrap();
    assert_eq!(
        got.files,
        [
            ("docs/ci.yml".to_string(), 3),
            (".github/workflows/ci.yml".to_string(), 0),
        ]
    );
}

#[tokio::test]
async fn a_token_reads_how_a_linked_pull_request_stands() {
    let s = stub().await;
    s.answer(
        "/repos/acme/app/pulls/12",
        200,
        r#"{"state":"closed","merged":true}"#,
    );
    s.answer(
        "/repos/acme/app/pulls/13",
        200,
        r#"{"state":"closed","merged":false}"#,
    );
    s.answer("/repos/acme/app/pulls/14", 404, "{}");
    let fake = Arc::new(FakeRunner::default());
    let api = api(&fake, &s.base, "git@github.com:acme/app.git");
    let merged = api.state_of("acme/app", 12).await;
    assert_eq!(merged, Ok(Some("merged".into())));
    let closed = api.state_of("acme/app", 13).await;
    assert_eq!(closed, Ok(Some("closed".into())));
    assert_eq!(api.state_of("acme/app", 14).await, Ok(None));
}

#[tokio::test]
async fn github_api_reads_the_change_and_the_commits_by_address() {
    use crate::deploy_steps::find::{Commit, Fact, What};
    use crate::pipeline::record::PrRef;
    let s = stub().await;
    let files = json!([{ "filename": "app/inbox.rb", "additions": 1, "deletions": 0,
        "patch": "@@ -3,0 +4 @@\n+    return split if Flipper.enabled?(:split_inbox)" }]);
    s.answer(
        "/repos/acme/app/pulls/12/files?per_page=100&page=1",
        200,
        &files.to_string(),
    );
    let commits = json!({ "data": { "repository": { "pullRequest": { "commits": { "nodes": [
        { "commit": { "oid": "4f1c2d9e7a", "message": "Split the inbox" } },
    ] } } } } });
    s.answer("/graphql", 200, &commits.to_string());
    let fake = Arc::new(FakeRunner::default());
    let api = Arc::new(api(&fake, &s.base, "git@github.com:acme/app.git"));
    let gh = super::GitHub::new(fake.clone(), Ssh::new(std::path::PathBuf::from("/tmp/ssh")));
    let either = GitHubEither::new(Arc::new(gh), api.clone());
    let cfg = PullRequests {
        github_via: GithubVia::Token,
        ..Default::default()
    };
    either.configure(&cfg, &Err("no secrets".into()));
    api.set_token(Ok("shh-gh-token".into()));
    let pr = PrRef::parse("https://github.com/acme/app/pull/12").unwrap();

    let changes = either.changes_at(&machine(), &pr).await.unwrap();
    assert_eq!(changes.files, [("app/inbox.rb".to_string(), 1)]);
    assert_eq!(
        changes.facts,
        [Fact {
            file: "app/inbox.rb".into(),
            line: 4,
            added: true,
            what: What::Flag("split_inbox".into()),
        }]
    );
    let read = either.commits_at(&machine(), &pr).await.unwrap();
    assert_eq!(
        read,
        [Commit {
            sha: "4f1c2d9e7a".into(),
            message: "Split the inbox".into(),
        }]
    );
    let asked = s.asked.lock().unwrap().clone();
    assert!(
        asked.iter().any(|a| a.3.contains("commits(last: 100)")),
        "{asked:?}"
    );
    assert!(fake.calls().is_empty(), "the address is enough");

    let elsewhere = PrRef::parse("https://git.acme.test/acme/app/pull/12").unwrap();
    let why = either.changes_at(&machine(), &elsewhere).await.unwrap_err();
    assert!(why.contains("the GitHub token is not sent there"), "{why}");
    let why = either.commits_at(&machine(), &elsewhere).await.unwrap_err();
    assert!(why.contains("the GitHub token is not sent there"), "{why}");
}
