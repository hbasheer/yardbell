use super::merged::{commits_in, compare_path, holds, owner_and_name, COMMITS_QUERY};
use super::risk::Changes;
use super::{
    BaseChecks, Check, Ci, Fetched, Forge, Mergeable, Note, Pull, Unsettled, UnsettledCheck,
};
use crate::config::{Machine, MergeMethod};
use crate::deploy_steps::find::{self, Commit};
use crate::pipeline::record::PrRef;
use crate::shell::{quote, Duration, Output, Runner};
use crate::ssh::Ssh;
use futures::future::BoxFuture;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const FIELDS: &str = "number,url,title,state,isDraft,reviewDecision,headRefOid,author,statusCheckRollup,comments,reviews,createdAt,mergeable,baseRefName";
const VIEW_TIMEOUT: Duration = Duration::from_secs(20);
const LOG_TIMEOUT: Duration = Duration::from_secs(30);
const NO_GH: i32 = 127;
const NOT_LOGGED_IN: i32 = 4;
const LOG_TAIL: usize = 400;
const INLINE_MAX: usize = 20;

// gh must never wait for an answer or a pager, and its colors and update notices are noise.
const QUIET: &str = "GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1 GH_PAGER=cat NO_COLOR=1; \
export GH_PROMPT_DISABLED GH_NO_UPDATE_NOTIFIER GH_PAGER NO_COLOR; ";

pub struct GitHub {
    runner: Arc<dyn Runner>,
    ssh: Ssh,
}

impl GitHub {
    pub fn new(runner: Arc<dyn Runner>, ssh: Ssh) -> GitHub {
        GitHub { runner, ssh }
    }

    async fn gh(&self, m: &Machine, path: &str, cmd: &str, timeout: Duration) -> Output {
        self.runner
            .run(self.ssh.command(m, &in_folder(path, cmd)), None, timeout)
            .await
    }
}

fn in_folder(path: &str, cmd: &str) -> String {
    format!(
        "{QUIET}cd {} 2>/dev/null || exit 1; command -v gh >/dev/null 2>&1 || exit {NO_GH}; {cmd}",
        quote(path)
    )
}

const MERGE_TIMEOUT: Duration = Duration::from_secs(60);

// --match-head-commit makes GitHub refuse the merge when the branch moved on since it was checked.
pub fn merge_command(pull: &Pull, method: MergeMethod) -> String {
    format!(
        "gh pr merge {} --{} --match-head-commit {}",
        pull.number,
        method.as_str(),
        quote(&pull.head)
    )
}

pub fn merge_error(out: &Output, machine: &str) -> String {
    if out.status == Some(NO_GH) {
        return super::no_gh(machine);
    }
    if out.timed_out {
        return format!("gh did not finish merging on {machine}");
    }
    let said = out
        .stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("no reason given");
    format!("gh could not merge it: {said}")
}

// GitHub lists at most 3000 files of a pull request; past that the rest go unseen.
const FILES_MAX: usize = 3000;
const FILES_TIMEOUT: Duration = Duration::from_secs(60);

const FILES_JQ: &str = ".[] | {filename, previous_filename, additions, deletions, patch}";

pub fn files_command(number: u64) -> String {
    format!(
        "gh api --paginate 'repos/{{owner}}/{{repo}}/pulls/{number}/files?per_page=100' --jq '{FILES_JQ}'"
    )
}

pub fn files_at_command(pr: &PrRef) -> Result<String, String> {
    let (owner, name) = owner_and_name(pr)?;
    let path = format!(
        "repos/{owner}/{name}/pulls/{}/files?per_page=100",
        pr.number
    );
    Ok(format!(
        "{} --paginate {} --jq '{FILES_JQ}'",
        api_command(&pr.host),
        quote(&path)
    ))
}

#[derive(Deserialize)]
pub(super) struct ChangedFile {
    filename: String,
    previous_filename: Option<String>,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    // GitHub leaves it out for a file too large to show.
    patch: Option<String>,
}

impl ChangedFile {
    pub(super) fn add_to(self, changes: &mut Changes) {
        if let Some(patch) = &self.patch {
            changes.facts.extend(find::facts(&self.filename, patch));
        }
        let lines = self.additions.saturating_add(self.deletions);
        changes.add(self.filename, self.previous_filename, lines);
    }
}

// gh prints one file per line, all pages after each other.
pub fn parse_files(printed: &str) -> Result<Changes, String> {
    let mut changes = Changes::default();
    let mut count = 0;
    for file in serde_json::Deserializer::from_str(printed).into_iter::<ChangedFile>() {
        let file =
            file.map_err(|_| "gh printed a list of files Yardbell cannot read".to_string())?;
        file.add_to(&mut changes);
        count += 1;
    }
    changes.hidden = count >= FILES_MAX;
    Ok(changes)
}

pub fn view_command(branch: &str) -> String {
    format!("gh pr view {} --json {FIELDS}", quote(branch))
}

// With the whole address in the call, gh needs no checkout of the repository.
const ANYWHERE: &str = "/";

fn api_command(host: &str) -> String {
    match host {
        "github.com" => "gh api".into(),
        host => format!("gh api --hostname {}", quote(host)),
    }
}

pub fn query_command(host: &str, query: &str, with: &Value) -> String {
    let given: String = with
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| match value {
            Value::String(text) => format!(" -f {key}={}", quote(text)),
            other => format!(" -F {key}={other}"),
        })
        .collect();
    format!(
        "{} graphql{given} -f query={}",
        api_command(host),
        quote(query)
    )
}

pub fn compare_command(host: &str, path: &str) -> String {
    format!("{} {} --jq .status", api_command(host), quote(path))
}

fn files_of(out: &Output, m: &Machine) -> Result<Changes, String> {
    if out.ok() {
        return parse_files(&out.stdout);
    }
    if out.status == Some(NO_GH) {
        return Err(super::no_gh(&m.name));
    }
    if out.timed_out {
        return Err(format!(
            "gh did not list the changed files in time on {}",
            m.name
        ));
    }
    let said = out
        .stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("no reason given");
    Err(format!("gh could not list the changed files: {said}"))
}

fn refused(out: &Output, m: &Machine) -> String {
    if matches!(out.status, Some(NO_GH | NOT_LOGGED_IN)) {
        return super::no_gh(&m.name);
    }
    if out.timed_out {
        return format!("gh did not answer in time on {}", m.name);
    }
    let said = out.stderr.lines().map(str::trim).find(|l| !l.is_empty());
    format!("gh could not answer: {}", said.unwrap_or("no reason given"))
}

impl Forge for GitHub {
    fn branch_of<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        _branch: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let cmd = format!(
                "gh pr view {} --json headRefName",
                quote(&number.to_string())
            );
            let out = self.gh(m, path, &cmd, VIEW_TIMEOUT).await;
            if !out.ok() {
                return Err(refused(&out, m));
            }
            serde_json::from_str::<Value>(&out.stdout)
                .ok()
                .and_then(|v| v["headRefName"].as_str().map(str::to_string))
                .filter(|b| !b.is_empty())
                .ok_or_else(|| format!("GitHub did not say the branch of pull request #{number}"))
        })
    }

    fn fetch<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        branch: &'a str,
    ) -> BoxFuture<'a, Fetched> {
        Box::pin(async move {
            let out = self.gh(m, path, &view_command(branch), VIEW_TIMEOUT).await;
            classify(&out)
        })
    }

    fn changes<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        _branch: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Result<Changes, String>> {
        Box::pin(async move {
            let out = self
                .gh(m, path, &files_command(number), FILES_TIMEOUT)
                .await;
            files_of(&out, m)
        })
    }

    fn changes_at<'a>(
        &'a self,
        m: &'a Machine,
        pr: &'a PrRef,
    ) -> BoxFuture<'a, Result<Changes, String>> {
        Box::pin(async move {
            let command = files_at_command(pr)?;
            let out = self.gh(m, ANYWHERE, &command, FILES_TIMEOUT).await;
            files_of(&out, m)
        })
    }

    fn commits_at<'a>(
        &'a self,
        m: &'a Machine,
        pr: &'a PrRef,
    ) -> BoxFuture<'a, Result<Vec<Commit>, String>> {
        Box::pin(async move {
            let (owner, name) = owner_and_name(pr)?;
            let with = serde_json::json!({ "owner": owner, "name": name, "number": pr.number });
            let answer = self.query(m, &pr.host, COMMITS_QUERY, with).await?;
            commits_in(&answer, pr)
        })
    }

    fn merge<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        _branch: &'a str,
        pull: &'a Pull,
        method: MergeMethod,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let out = self
                .gh(m, path, &merge_command(pull, method), MERGE_TIMEOUT)
                .await;
            match out.ok() {
                true => Ok(()),
                false => Err(merge_error(&out, &m.name)),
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
            let Some(cmd) = log_command(&check.url) else {
                return String::new();
            };
            let out = self.gh(m, path, &cmd, LOG_TIMEOUT).await;
            if !out.ok() {
                return String::new();
            }
            excerpt(&out.stdout)
        })
    }

    fn review_comments<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        review: &'a Note,
    ) -> BoxFuture<'a, Vec<Note>> {
        Box::pin(async move {
            let out = self
                .gh(m, path, &review_comments_command(&review.id), VIEW_TIMEOUT)
                .await;
            if !out.ok() {
                return Vec::new();
            }
            parse_review_comments(&out.stdout, &review.author)
        })
    }

    fn resolved_comments<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        number: u64,
    ) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let out = self
                .gh(m, path, &resolved_command(number), VIEW_TIMEOUT)
                .await;
            if !out.ok() {
                return Vec::new();
            }
            parse_resolved(&out.stdout)
        })
    }

    fn query<'a>(
        &'a self,
        m: &'a Machine,
        host: &'a str,
        query: &'a str,
        with: Value,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let command = query_command(host, query, &with);
            let out = self.gh(m, ANYWHERE, &command, VIEW_TIMEOUT).await;
            if !out.ok() {
                return Err(refused(&out, m));
            }
            serde_json::from_str(&out.stdout).map_err(|e| format!("unexpected gh output: {e}"))
        })
    }

    fn holds<'a>(
        &'a self,
        m: &'a Machine,
        pr: &'a PrRef,
        release: &'a str,
        commit: &'a str,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            let path = compare_path(pr, release, commit)?;
            let command = compare_command(&pr.host, &path);
            let out = self.gh(m, ANYWHERE, &command, VIEW_TIMEOUT).await;
            if !out.ok() && !out.stderr.contains("HTTP 404") {
                return Err(refused(&out, m));
            }
            Ok(out.ok() && holds(out.stdout.trim()))
        })
    }

    fn base_checks<'a>(
        &'a self,
        m: &'a Machine,
        path: &'a str,
        base: &'a str,
    ) -> BoxFuture<'a, Option<BaseChecks>> {
        Box::pin(async move {
            let out = self.gh(m, path, &base_command(base), VIEW_TIMEOUT).await;
            out.ok().then(|| parse_base(&out.stdout)).flatten()
        })
    }
}

pub fn classify(out: &Output) -> Fetched {
    if out.timed_out {
        return Fetched::Failed("gh timed out".into());
    }
    match out.status {
        Some(0) => match parse_view(&out.stdout) {
            Ok(pull) => Fetched::Found(Box::new(pull)),
            Err(e) => Fetched::Failed(format!("unexpected gh output: {e}")),
        },
        Some(NO_GH) | Some(NOT_LOGGED_IN) => Fetched::NoTool,
        _ if out.stderr.contains("no pull requests found") => Fetched::NoPull,
        _ => Fetched::Failed(
            out.stderr
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("gh failed")
                .to_string(),
        ),
    }
}

#[derive(Deserialize)]
struct Login {
    #[serde(default)]
    login: Option<String>,
}

fn login(author: &Option<Login>) -> String {
    author
        .as_ref()
        .and_then(|a| a.login.clone())
        .unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCheck {
    #[serde(rename = "__typename", default)]
    typename: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    workflow_name: Option<String>,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    details_url: Option<String>,
    #[serde(default)]
    target_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComment {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    author: Option<Login>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    viewer_did_author: bool,
    #[serde(default)]
    is_minimized: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReview {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    author: Option<Login>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPull {
    number: u64,
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    head_ref_oid: Option<String>,
    #[serde(default)]
    author: Option<Login>,
    #[serde(default)]
    status_check_rollup: Option<Vec<RawCheck>>,
    #[serde(default)]
    comments: Option<Vec<RawComment>>,
    #[serde(default)]
    reviews: Option<Vec<RawReview>>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    mergeable: Option<String>,
    #[serde(default)]
    base_ref_name: Option<String>,
}

#[derive(PartialEq)]
enum Outcome {
    Pass,
    Pending,
    Fail,
}

// A cancelled or stale run is usually one a newer push replaced, and a run waiting for a
// maintainer's approval is nothing the agent can fix, so neither counts as a failure.
fn outcome(c: &RawCheck) -> Outcome {
    let word = |v: &Option<String>| v.as_deref().unwrap_or_default().to_ascii_uppercase();
    if c.typename.as_deref() == Some("StatusContext") || c.context.is_some() {
        return match word(&c.state).as_str() {
            "FAILURE" | "ERROR" => Outcome::Fail,
            "PENDING" | "EXPECTED" | "" => Outcome::Pending,
            _ => Outcome::Pass,
        };
    }
    if word(&c.status) != "COMPLETED" {
        return Outcome::Pending;
    }
    match word(&c.conclusion).as_str() {
        "FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" => Outcome::Fail,
        _ => Outcome::Pass,
    }
}

fn unsettled(c: &RawCheck) -> Option<Unsettled> {
    let check_run = c.typename.as_deref() != Some("StatusContext") && c.context.is_none();
    if !check_run || c.status.as_deref() != Some("COMPLETED") {
        return None;
    }
    match c.conclusion.as_deref() {
        Some("CANCELLED") => Some(Unsettled::Cancelled),
        Some("STALE") => Some(Unsettled::Stale),
        Some("ACTION_REQUIRED") => Some(Unsettled::ActionRequired),
        _ => None,
    }
}

fn check_name(c: &RawCheck) -> String {
    let name = c.name.clone().or(c.context.clone()).unwrap_or_default();
    match c.workflow_name.as_deref() {
        Some(flow) if !flow.is_empty() && flow != name => format!("{flow} / {name}"),
        _ => name,
    }
}

pub fn parse_view(json: &str) -> Result<Pull, String> {
    let raw: RawPull = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let author = login(&raw.author);
    let checks = raw.status_check_rollup.unwrap_or_default();
    let outcomes: Vec<Outcome> = checks.iter().map(outcome).collect();
    let ci = if outcomes.is_empty() {
        Ci::None
    } else if outcomes.contains(&Outcome::Fail) {
        Ci::Failing
    } else if outcomes.contains(&Outcome::Pending) {
        Ci::Pending
    } else {
        Ci::Passing
    };
    let failed = checks
        .iter()
        .zip(&outcomes)
        .filter(|(_, o)| **o == Outcome::Fail)
        .map(|(c, _)| Check {
            name: check_name(c),
            url: c
                .details_url
                .clone()
                .or(c.target_url.clone())
                .unwrap_or_default(),
            log: String::new(),
        })
        .collect();
    // A check run again can sit in the list beside its earlier try, and then that try is not how
    // it was left.
    let mut ended: Vec<UnsettledCheck> = Vec::new();
    for c in &checks {
        let name = check_name(c);
        let Some(how) = unsettled(c) else {
            continue;
        };
        let again = checks
            .iter()
            .any(|o| unsettled(o).is_none() && check_name(o) == name);
        if !again && !ended.iter().any(|e| e.check.name == name) {
            ended.push(UnsettledCheck {
                check: Check {
                    name,
                    url: c.details_url.clone().unwrap_or_default(),
                    log: String::new(),
                },
                how,
            });
        }
    }
    let theirs = |who: &str| !who.is_empty() && who != author;
    let mut notes = Vec::new();
    for c in raw.comments.unwrap_or_default() {
        let who = login(&c.author);
        if c.viewer_did_author || c.is_minimized || !theirs(&who) {
            continue;
        }
        let Some(id) = c.id.filter(|id| !id.is_empty()) else {
            continue;
        };
        notes.push(Note {
            id,
            kind: "comment".into(),
            author: who,
            body: c.body.unwrap_or_default(),
            url: c.url.unwrap_or_else(|| raw.url.clone()),
            place: String::new(),
        });
    }
    let mut approvers: Vec<String> = Vec::new();
    let mut standing: HashMap<String, String> = HashMap::new();
    for r in raw.reviews.unwrap_or_default() {
        let who = login(&r.author);
        let kind = match r.state.as_deref().unwrap_or_default() {
            "APPROVED" => {
                standing.remove(&who);
                if theirs(&who) && !approvers.contains(&who) {
                    approvers.push(who);
                }
                continue;
            }
            "DISMISSED" => {
                standing.remove(&who);
                continue;
            }
            "CHANGES_REQUESTED" => "changes_requested",
            "COMMENTED" => "review",
            _ => continue,
        };
        let Some(id) = r.id.filter(|id| !id.is_empty()) else {
            continue;
        };
        if !theirs(&who) {
            continue;
        }
        if kind == "changes_requested" {
            standing.insert(who.clone(), id.clone());
        }
        notes.push(Note {
            id,
            kind: kind.into(),
            author: who,
            body: r.body.unwrap_or_default(),
            url: raw.url.clone(),
            place: String::new(),
        });
    }
    Ok(Pull {
        forge: "github".into(),
        number: raw.number,
        title: raw.title.unwrap_or_default(),
        state: raw.state.unwrap_or_default().to_ascii_lowercase(),
        draft: raw.is_draft,
        review: raw.review_decision.unwrap_or_default().to_ascii_lowercase(),
        ci,
        failed,
        head: raw.head_ref_oid.unwrap_or_default(),
        author,
        notes,
        url: raw.url,
        created: raw.created_at.unwrap_or_default(),
        approvers,
        asking: standing.into_values().collect(),
        resolved: Vec::new(),
        unsettled: ended,
        base: raw.base_ref_name.unwrap_or_default(),
        mergeable: match raw.mergeable.as_deref() {
            Some("CONFLICTING") => Mergeable::Conflicting,
            Some("MERGEABLE") => Mergeable::Clean,
            _ => Mergeable::Unknown,
        },
    })
}

pub(crate) fn actions_url() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/actions/runs/(\d+)(?:/jobs?/(\d+))?").expect("static regex"))
}

// Only GitHub Actions keeps its logs where gh can read them; other CI services link elsewhere.
pub fn log_command(url: &str) -> Option<String> {
    let found = actions_url().captures(url)?;
    let target = match found.get(2) {
        Some(job) => format!("--job {}", job.as_str()),
        None => found[1].to_string(),
    };
    Some(format!(
        "gh run view {target} --log-failed 2>/dev/null | tail -n {LOG_TAIL}"
    ))
}

fn noise() -> &'static (Regex, Regex) {
    static RE: OnceLock<(Regex, Regex)> = OnceLock::new();
    RE.get_or_init(|| {
        (
            Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("static regex"),
            Regex::new(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ?").expect("static regex"),
        )
    })
}

// gh prints each line of a failed step as job, step and the line, each line stamped with the
// time, and the log can open with a byte order mark. Only the line is worth reading.
pub fn excerpt(log: &str) -> String {
    let (ansi, stamp) = noise();
    let lines: Vec<String> = log
        .lines()
        .map(|l| l.rsplit('\t').next().unwrap_or(l))
        .map(|l| l.trim_start_matches('\u{feff}'))
        .map(|l| ansi.replace_all(l, "").to_string())
        .map(|l| stamp.replace(&l, "").trim_end().to_string())
        .filter(|l| !l.trim().is_empty())
        .filter(|l| !l.starts_with("##[group]") && !l.starts_with("##[endgroup]"))
        .map(|l| l.strip_prefix("##[error]").map(str::to_string).unwrap_or(l))
        .collect();
    super::last_lines(&lines, super::LOG_LINES, super::LOG_BYTES)
}

pub(crate) fn review_comments_query() -> String {
    format!(
        "query($id: ID!) {{ node(id: $id) {{ ... on PullRequestReview {{ comments(first: {INLINE_MAX}) {{ nodes {{ id path line originalLine body url author {{ login }} }} }} }} }} }}"
    )
}

pub(crate) const RESOLVED_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { reviewThreads(first: 100) { nodes { isResolved comments(first: 50) { nodes { id } } } } } } }";

pub fn resolved_command(number: u64) -> String {
    format!(
        "gh api graphql -F owner='{{owner}}' -F name='{{repo}}' -F number={number} -f query={}",
        quote(RESOLVED_QUERY)
    )
}

pub(crate) const BASE_QUERY: &str = "query($owner: String!, $name: String!, $ref: String!) { repository(owner: $owner, name: $name) { ref(qualifiedName: $ref) { target { ... on Commit { oid statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion checkSuite { workflowRun { workflow { name } } } } ... on StatusContext { context state } } } } } } } } }";

pub fn base_ref(base: &str) -> String {
    format!("refs/heads/{base}")
}

pub fn base_command(base: &str) -> String {
    format!(
        "gh api graphql -F owner='{{owner}}' -F name='{{repo}}' -f ref={} -f query={}",
        quote(&base_ref(base)),
        quote(BASE_QUERY)
    )
}

pub(super) fn with_workflow(check: &serde_json::Value) -> serde_json::Value {
    let mut named = check.clone();
    named["workflowName"] = check["checkSuite"]["workflowRun"]["workflow"]["name"].clone();
    named
}

// A check that was run again can be there with its earlier try, and one pass is enough.
pub fn parse_base(json: &str) -> Option<BaseChecks> {
    let answer: serde_json::Value = serde_json::from_str(json).ok()?;
    let commit = &answer["data"]["repository"]["ref"]["target"];
    let mut base = BaseChecks {
        head: commit["oid"].as_str()?.to_string(),
        ..BaseChecks::default()
    };
    let mut pending = false;
    let contexts = commit["statusCheckRollup"]["contexts"]["nodes"].as_array();
    for check in contexts.into_iter().flatten() {
        let Ok(check) = serde_json::from_value::<RawCheck>(with_workflow(check)) else {
            continue;
        };
        match outcome(&check) {
            Outcome::Pass => base.passed.push(check_name(&check)),
            Outcome::Fail => base.failed.push(check_name(&check)),
            Outcome::Pending => pending = true,
        }
    }
    let passed = base.passed.clone();
    base.failed.retain(|name| !passed.contains(name));
    base.settled = !pending && !(base.passed.is_empty() && base.failed.is_empty());
    Some(base)
}

pub fn parse_resolved(json: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let threads = &value["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"];
    threads
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["isResolved"] == true)
        .flat_map(|t| {
            t["comments"]["nodes"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|c| c["id"].as_str().map(str::to_string))
        .collect()
}

pub fn review_comments_command(review: &str) -> String {
    let query = review_comments_query();
    format!(
        "gh api graphql -f query={} -f id={}",
        quote(&query),
        quote(review)
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawInline {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    line: Option<u64>,
    #[serde(default)]
    original_line: Option<u64>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    author: Option<Login>,
}

pub fn parse_review_comments(json: &str, reviewer: &str) -> Vec<Note> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let nodes = value["data"]["node"]["comments"]["nodes"].clone();
    let Ok(raw) = serde_json::from_value::<Vec<RawInline>>(nodes) else {
        return Vec::new();
    };
    raw.into_iter()
        .filter_map(|c| {
            let path = c.path.unwrap_or_default();
            let place = match c.line.or(c.original_line) {
                Some(line) if !path.is_empty() => format!("{path}:{line}"),
                _ => path,
            };
            let author = login(&c.author);
            Some(Note {
                id: c.id?,
                kind: "inline".into(),
                author: if author.is_empty() {
                    reviewer.to_string()
                } else {
                    author
                },
                body: c.body.unwrap_or_default(),
                url: c.url.unwrap_or_default(),
                place,
            })
        })
        .collect()
}
