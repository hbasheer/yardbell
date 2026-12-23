use super::github::{
    actions_url, base_ref, excerpt, parse_base, parse_resolved, parse_review_comments, parse_view,
    review_comments_query, with_workflow, ChangedFile, BASE_QUERY, RESOLVED_QUERY,
};
use super::merged::{commits_in, compare_path, holds, owner_and_name, COMMITS_QUERY};
use super::risk::{self, Changes};
use super::{BaseChecks, Check, Fetched, Forge, Note, Pull, Remotes};
use crate::config::{GithubVia, Machine, MergeMethod, PullRequests};
use crate::deploy_steps::find::Commit;
use crate::pipeline::record::PrRef;
use crate::secrets::Secrets;
use futures::future::BoxFuture;
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const BASE: &str = "https://api.github.com";
pub(crate) const HOST: &str = "github.com";
const TIMEOUT: Duration = Duration::from_secs(20);
const USER_AGENT: &str = "yardbell";
pub(crate) const QUERY: &str = "query($owner: String!, $name: String!, $branch: String!) { repository(owner: $owner, name: $name) { pullRequests(headRefName: $branch, first: 5, orderBy: { field: UPDATED_AT, direction: DESC }) { nodes { number url title state isDraft reviewDecision headRefOid createdAt mergeable baseRefName author { login } comments(last: 50) { nodes { id author { login } body url viewerDidAuthor isMinimized } } reviews(last: 50) { nodes { id author { login } body state } } commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion detailsUrl checkSuite { workflowRun { workflow { name } } } } ... on StatusContext { context state targetUrl } } } } } } } } } } }";

fn nodes(value: &Value) -> Value {
    value["nodes"].clone()
}

fn as_gh_prints(pull: &Value) -> Value {
    let contexts = &pull["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"];
    let checks: Vec<Value> = contexts
        .as_array()
        .into_iter()
        .flatten()
        .map(with_workflow)
        .collect();
    let mut out = pull.clone();
    out["comments"] = nodes(&pull["comments"]);
    out["reviews"] = nodes(&pull["reviews"]);
    out["statusCheckRollup"] = json!(checks);
    out
}

fn only_here(host: &str) -> Result<(), String> {
    match host {
        HOST => Ok(()),
        _ => Err(format!(
            "{host} is not github.com, so the GitHub token is not sent there"
        )),
    }
}

pub struct GitHubApi {
    http: reqwest::Client,
    base: String,
    remotes: Remotes,
    token: Mutex<Result<String, String>>,
    problem: Mutex<Option<String>>,
    checked: AtomicBool,
}

impl GitHubApi {
    pub fn new(remotes: Remotes) -> GitHubApi {
        GitHubApi {
            http: reqwest::Client::builder()
                .timeout(TIMEOUT)
                .user_agent(USER_AGENT)
                .build()
                .expect("an HTTP client"),
            base: BASE.to_string(),
            remotes,
            token: Mutex::new(Err("no GitHub token is set".into())),
            problem: Mutex::new(None),
            checked: AtomicBool::new(false),
        }
    }

    pub fn with_base(mut self, base: &str) -> GitHubApi {
        self.base = base.trim_end_matches('/').to_string();
        self
    }

    pub fn set_token(&self, token: Result<String, String>) {
        *self.token.lock().expect("github token") = token;
    }

    fn token(&self) -> Result<String, String> {
        self.token.lock().expect("github token").clone()
    }

    fn note(&self, problem: Option<String>) {
        self.checked.store(true, Ordering::Relaxed);
        *self.problem.lock().expect("github problem") = problem;
    }

    fn refused(status: StatusCode) -> String {
        match status {
            StatusCode::UNAUTHORIZED => "GitHub refused the token".to_string(),
            StatusCode::FORBIDDEN => "GitHub does not let the token read this".to_string(),
            s => format!("GitHub answered {s}"),
        }
    }

    async fn repo_of(
        &self,
        m: &Machine,
        path: &str,
        branch: &str,
    ) -> Result<(String, String), String> {
        let repo = self
            .remotes
            .read(m, path, branch)
            .await
            .ok_or_else(|| format!("the branch {branch} has no remote Yardbell can read"))?;
        only_here(&repo.host)?;
        repo.project
            .split_once('/')
            .map(|(owner, name)| (owner.to_string(), name.to_string()))
            .ok_or_else(|| format!("{} is not an owner and a repository", repo.project))
    }

    async fn graphql(&self, query: &str, variables: Value) -> Result<Value, String> {
        let token = self.token()?;
        let res = self
            .http
            .post(format!("{}/graphql", self.base))
            .bearer_auth(&token)
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await
            .map_err(|e| format!("GitHub did not answer: {}", e.without_url()))?;
        if !res.status().is_success() {
            return Err(Self::refused(res.status()));
        }
        let answer: Value = res
            .json()
            .await
            .map_err(|_| "GitHub sent an answer Yardbell cannot read".to_string())?;
        if let Some(said) = answer["errors"][0]["message"].as_str() {
            return Err(format!("GitHub said: {said}"));
        }
        Ok(answer)
    }

    async fn rest(&self, path: &str) -> Result<reqwest::Response, String> {
        let token = self.token()?;
        let res = self
            .http
            .get(format!("{}{path}", self.base))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("GitHub did not answer: {}", e.without_url()))?;
        if res.status().is_success() {
            Ok(res)
        } else {
            Err(Self::refused(res.status()))
        }
    }

    pub async fn state_of(&self, project: &str, number: u64) -> Result<Option<String>, String> {
        let path = format!("/repos/{project}/pulls/{number}");
        let res = match self.rest(&path).await {
            Err(e) if e == Self::refused(StatusCode::NOT_FOUND) => return Ok(None),
            read => read?,
        };
        let pull: Value = res
            .json()
            .await
            .map_err(|_| "GitHub sent an answer Yardbell cannot read".to_string())?;
        let state = match pull["merged"].as_bool() {
            Some(true) => "merged",
            _ => pull["state"].as_str().unwrap_or_default(),
        };
        Ok(Some(state.to_string()))
    }

    pub async fn create_draft(
        &self,
        m: &Machine,
        path: &str,
        branch: &str,
        title: &str,
        body: &str,
    ) -> Result<(String, u64), String> {
        let (owner, name) = self.repo_of(m, path, branch).await?;
        let about: Value = self
            .rest(&format!("/repos/{owner}/{name}"))
            .await?
            .json()
            .await
            .map_err(|_| "GitHub sent an answer Yardbell cannot read".to_string())?;
        let token = self.token()?;
        let res = self
            .http
            .post(format!("{}/repos/{owner}/{name}/pulls", self.base))
            .bearer_auth(&token)
            .json(&json!({
                "head": branch,
                "base": about["default_branch"].as_str().unwrap_or("main"),
                "title": title,
                "body": body,
                "draft": true,
            }))
            .send()
            .await
            .map_err(|e| format!("GitHub did not answer: {}", e.without_url()))?;
        match res.status() {
            s if s.is_success() => {}
            StatusCode::UNPROCESSABLE_ENTITY => {
                return Err(format!(
                    "a pull request for {branch} is already open, or the branch was not pushed"
                ))
            }
            s => return Err(Self::refused(s)),
        }
        let made: Value = res
            .json()
            .await
            .map_err(|_| "GitHub sent an answer Yardbell cannot read".to_string())?;
        Ok((
            made["html_url"].as_str().unwrap_or_default().to_string(),
            made["number"].as_u64().unwrap_or_default(),
        ))
    }

    async fn files(&self, owner: &str, name: &str, number: u64) -> Result<Changes, String> {
        let mut changes = Changes::default();
        for page in 1..=risk::PAGES {
            let list: Vec<ChangedFile> = self
                .rest(&format!(
                    "/repos/{owner}/{name}/pulls/{number}/files?per_page={}&page={page}",
                    risk::PER_PAGE
                ))
                .await?
                .json()
                .await
                .map_err(|_| "GitHub sent a list of files Yardbell cannot read".to_string())?;
            let full = list.len() >= risk::PER_PAGE;
            for file in list {
                file.add_to(&mut changes);
            }
            if !full {
                return Ok(changes);
            }
        }
        changes.hidden = true;
        Ok(changes)
    }

    async fn job_of_run(&self, owner: &str, name: &str, run: &str) -> Option<String> {
        let jobs: Value = self
            .rest(&format!(
                "/repos/{owner}/{name}/actions/runs/{run}/jobs?filter=latest"
            ))
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        jobs["jobs"]
            .as_array()?
            .iter()
            .find(|j| j["conclusion"] == "failure")
            .and_then(|j| j["id"].as_u64())
            .map(|id| id.to_string())
    }
}

impl Forge for GitHubApi {
    fn branch_of<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let (owner, name) = self.repo_of(m, path, branch).await?;
            let pull: Value = self
                .rest(&format!("/repos/{owner}/{name}/pulls/{number}"))
                .await?
                .json()
                .await
                .map_err(|_| "GitHub sent a pull request Yardbell cannot read".to_string())?;
            pull["head"]["ref"]
                .as_str()
                .filter(|b| !b.is_empty())
                .map(str::to_string)
                .ok_or_else(|| format!("GitHub did not say the branch of pull request #{number}"))
        })
    }

    fn changes<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Result<Changes, String>> {
        Box::pin(async move {
            let (owner, name) = self.repo_of(m, path, branch).await?;
            self.files(&owner, &name, number).await
        })
    }

    fn changes_at<'a>(
        &'a self,
        _m: &'a Machine,
        pr: &'a PrRef,
    ) -> BoxFuture<'a, Result<Changes, String>> {
        Box::pin(async move {
            only_here(&pr.host)?;
            let (owner, name) = owner_and_name(pr)?;
            self.files(&owner, &name, pr.number).await
        })
    }

    fn commits_at<'a>(
        &'a self,
        _m: &'a Machine,
        pr: &'a PrRef,
    ) -> BoxFuture<'a, Result<Vec<Commit>, String>> {
        Box::pin(async move {
            only_here(&pr.host)?;
            let (owner, name) = owner_and_name(pr)?;
            let with = json!({ "owner": owner, "name": name, "number": pr.number });
            let answer = self.graphql(COMMITS_QUERY, with).await?;
            commits_in(&answer, pr)
        })
    }

    // The sha makes GitHub refuse the merge when the branch moved on since it was checked.
    fn merge<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
        pull: &'a Pull,
        method: MergeMethod,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let (owner, name) = self.repo_of(m, path, branch).await?;
            let token = self.token()?;
            let res = self
                .http
                .put(format!(
                    "{}/repos/{owner}/{name}/pulls/{}/merge",
                    self.base, pull.number
                ))
                .bearer_auth(&token)
                .json(&json!({ "merge_method": method.as_str(), "sha": pull.head }))
                .send()
                .await
                .map_err(|e| format!("GitHub did not answer: {}", e.without_url()))?;
            let status = res.status();
            if status.is_success() {
                return Ok(());
            }
            let said: Value = res.json().await.unwrap_or_default();
            let said = said["message"].as_str().unwrap_or_default();
            Err(match status {
                StatusCode::CONFLICT => {
                    "the branch has new commits since Yardbell checked it, so it was not merged"
                        .to_string()
                }
                StatusCode::METHOD_NOT_ALLOWED if !said.is_empty() => {
                    format!("GitHub will not merge it: {said}")
                }
                s => Self::refused(s),
            })
        })
    }

    fn fetch<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
    ) -> BoxFuture<'a, Fetched> {
        Box::pin(async move {
            let answer = async {
                let (owner, name) = self.repo_of(m, path, branch).await?;
                self.graphql(
                    QUERY,
                    json!({ "owner": owner, "name": name, "branch": branch }),
                )
                .await
            }
            .await;
            let answer = match answer {
                Ok(answer) => answer,
                Err(why) => {
                    self.note(Some(why.clone()));
                    return Fetched::Failed(why);
                }
            };
            self.note(None);
            let list = &answer["data"]["repository"]["pullRequests"]["nodes"];
            let all = list.as_array().map(Vec::as_slice).unwrap_or_default();
            let Some(pull) = all.iter().find(|p| p["state"] == "OPEN").or(all.first()) else {
                return Fetched::NoPull;
            };
            match parse_view(&as_gh_prints(pull).to_string()) {
                Ok(found) => Fetched::Found(Box::new(found)),
                Err(e) => Fetched::Failed(format!("unexpected answer from GitHub: {e}")),
            }
        })
    }

    fn failure_log<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        check: &'a Check,
    ) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let Some(found) = actions_url().captures(&check.url) else {
                return String::new();
            };
            let Ok((owner, name)) = self.repo_of(m, path, "HEAD").await else {
                return String::new();
            };
            let job = match found.get(2) {
                Some(job) => Some(job.as_str().to_string()),
                None => self.job_of_run(&owner, &name, &found[1]).await,
            };
            let Some(job) = job else {
                return String::new();
            };
            match self
                .rest(&format!("/repos/{owner}/{name}/actions/jobs/{job}/logs"))
                .await
            {
                Ok(res) => excerpt(&res.text().await.unwrap_or_default()),
                Err(_) => String::new(),
            }
        })
    }

    fn review_comments<'a>(
        &'a self,
        _m: &'a Machine,
        _path: &'a str,
        review: &'a Note,
    ) -> BoxFuture<'a, Vec<Note>> {
        Box::pin(async move {
            match self
                .graphql(&review_comments_query(), json!({ "id": review.id }))
                .await
            {
                Ok(answer) => parse_review_comments(&answer.to_string(), &review.author),
                Err(_) => Vec::new(),
            }
        })
    }

    fn resolved_comments<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let Ok((owner, name)) = self.repo_of(m, path, "HEAD").await else {
                return Vec::new();
            };
            let variables = json!({ "owner": owner, "name": name, "number": number });
            match self.graphql(RESOLVED_QUERY, variables).await {
                Ok(answer) => parse_resolved(&answer.to_string()),
                Err(_) => Vec::new(),
            }
        })
    }

    fn query<'a>(
        &'a self,
        _m: &'a Machine,
        host: &'a str,
        query: &'a str,
        with: Value,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            only_here(host)?;
            self.graphql(query, with).await
        })
    }

    fn holds<'a>(
        &'a self,
        _m: &'a Machine,
        pr: &'a PrRef,
        release: &'a str,
        commit: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            only_here(&pr.host)?;
            let path = compare_path(pr, release, commit)?;
            let compared: Value = match self.rest(&format!("/{path}")).await {
                Ok(answer) => answer
                    .json()
                    .await
                    .map_err(|_| "GitHub sent an answer Yardbell cannot read".to_string())?,
                Err(why) if why == Self::refused(StatusCode::NOT_FOUND) => return Ok(false),
                Err(why) => return Err(why),
            };
            Ok(holds(compared["status"].as_str().unwrap_or_default()))
        })
    }

    fn base_checks<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        base: &'a str,
    ) -> BoxFuture<'a, Option<BaseChecks>> {
        Box::pin(async move {
            let (owner, name) = self.repo_of(m, path, "HEAD").await.ok()?;
            let variables = json!({ "owner": owner, "name": name, "ref": base_ref(base) });
            let answer = self.graphql(BASE_QUERY, variables).await.ok()?;
            parse_base(&answer.to_string())
        })
    }

    fn problem(&self) -> Option<String> {
        self.problem.lock().expect("github problem").clone()
    }

    fn checked(&self) -> bool {
        self.checked.load(Ordering::Relaxed)
    }
}

// GitHub through gh on each machine, or with a token from here, as the settings say.
pub struct GitHubEither {
    gh: Arc<dyn Forge>,
    api: Arc<GitHubApi>,
    use_token: AtomicBool,
}

impl GitHubEither {
    pub fn new(gh: Arc<dyn Forge>, api: Arc<GitHubApi>) -> GitHubEither {
        GitHubEither {
            gh,
            api,
            use_token: AtomicBool::new(false),
        }
    }

    fn current(&self) -> &dyn Forge {
        if self.use_token.load(Ordering::Relaxed) {
            self.api.as_ref()
        } else {
            self.gh.as_ref()
        }
    }
}

impl Forge for GitHubEither {
    fn branch_of<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        self.current().branch_of(m, path, branch, number)
    }

    fn fetch<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
    ) -> BoxFuture<'a, Fetched> {
        self.current().fetch(m, path, branch)
    }

    fn merge<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
        pull: &'a Pull,
        method: MergeMethod,
    ) -> BoxFuture<'a, Result<(), String>> {
        self.current().merge(m, path, branch, pull, method)
    }

    fn changes<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Result<Changes, String>> {
        self.current().changes(m, path, branch, number)
    }

    fn changes_at<'a>(
        &'a self,
        m: &'a Machine,
        pr: &'a PrRef,
    ) -> BoxFuture<'a, Result<Changes, String>> {
        self.current().changes_at(m, pr)
    }

    fn commits_at<'a>(
        &'a self,
        m: &'a Machine,
        pr: &'a PrRef,
    ) -> BoxFuture<'a, Result<Vec<Commit>, String>> {
        self.current().commits_at(m, pr)
    }

    fn failure_log<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        check: &'a Check,
    ) -> BoxFuture<'a, String> {
        self.current().failure_log(m, path, check)
    }

    fn review_comments<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        review: &'a Note,
    ) -> BoxFuture<'a, Vec<Note>> {
        self.current().review_comments(m, path, review)
    }

    fn resolved_comments<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Vec<String>> {
        self.current().resolved_comments(m, path, number)
    }

    fn query<'a>(
        &'a self,
        m: &'a Machine,
        host: &'a str,
        query: &'a str,
        with: Value,
    ) -> BoxFuture<'a, Result<Value, String>> {
        self.current().query(m, host, query, with)
    }

    fn holds<'a>(
        &'a self,
        m: &'a Machine,
        pr: &'a PrRef,
        release: &'a str,
        commit: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>> {
        self.current().holds(m, pr, release, commit)
    }

    fn base_checks<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        base: &'a str,
    ) -> BoxFuture<'a, Option<BaseChecks>> {
        self.current().base_checks(m, path, base)
    }

    fn configure(&self, cfg: &PullRequests, secrets: &Result<Secrets, String>) {
        let token = cfg.github_via == GithubVia::Token;
        self.use_token.store(token, Ordering::Relaxed);
        if token {
            self.api.set_token(match secrets {
                Ok(s) => s.resolve(&cfg.github_token).map_err(|e| e.to_string()),
                Err(e) => Err(e.clone()),
            });
        }
    }

    fn problem(&self) -> Option<String> {
        self.current().problem()
    }

    fn checked(&self) -> bool {
        self.current().checked()
    }
}
