use super::gitlab::{GitLab, GitLabAccess, Problem};
use super::Pulls;
use crate::config::{Config, Machine};
use crate::deploy_steps::find::{self, Commit};
use crate::deploy_steps::Found;
use crate::pipeline::record::PrRef;
use chrono::{DateTime, Duration, FixedOffset};
use serde_json::{json, Value};

// One check compares at most this many releases; the next one goes on from there.
const COMPARED: usize = 5;

pub(crate) const MERGE_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { state title headRefOid mergedAt mergeCommit { oid } } } }";
pub(crate) const COMMITS_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { commits(last: 100) { nodes { commit { oid message } } } } } }";
pub(crate) const RELEASES_QUERY: &str = "query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { releases(first: 100, orderBy: { field: CREATED_AT, direction: DESC }) { nodes { tagName isDraft isPrerelease publishedAt tagCommit { oid } } } refs(refPrefix: \"refs/tags/\", first: 100, orderBy: { field: TAG_COMMIT_DATE, direction: DESC }) { nodes { name target { oid ... on Commit { committedDate } ... on Tag { target { oid ... on Commit { committedDate } } } } } } } }";

// How a pull request ended, as its forge tells it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Merge {
    pub state: String,
    pub title: String,
    pub head: String,
    pub at: String,
    // The commit that came onto the base branch.
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Live {
    In(String),
    // Not in any release so far. The time is that of the newest one that was compared.
    NotYet(String),
}

#[derive(Debug, Clone, PartialEq)]
struct Release {
    name: String,
    at: String,
    commit: String,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn time(at: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(at).ok()
}

fn github_merge(answer: &Value) -> Option<Merge> {
    let pull = &answer["data"]["repository"]["pullRequest"];
    pull.is_object().then(|| Merge {
        state: text(&pull["state"]).to_lowercase(),
        title: text(&pull["title"]),
        head: text(&pull["headRefOid"]),
        at: text(&pull["mergedAt"]),
        commit: text(&pull["mergeCommit"]["oid"]),
    })
}

// A fast-forward has no merge commit of its own, then the last commit of the branch is the one.
fn gitlab_merge(mr: &Value) -> Merge {
    let commit = ["merge_commit_sha", "squash_commit_sha", "sha"]
        .iter()
        .map(|key| text(&mr[*key]))
        .find(|sha| !sha.is_empty());
    let state = match text(&mr["state"]).as_str() {
        "opened" | "locked" => "open".to_string(),
        state => state.to_string(),
    };
    Merge {
        state,
        title: text(&mr["title"]),
        head: text(&mr["sha"]),
        at: text(&mr["merged_at"]),
        commit: commit.unwrap_or_default(),
    }
}

// Oldest first. Drafts are not out yet, and a pre-release counts only where nothing else is
// released. A repository without releases goes by its tags.
fn github_releases(answer: &Value) -> Vec<Release> {
    let repository = &answer["data"]["repository"];
    let nodes = |of: &str| {
        let nodes = repository[of]["nodes"].as_array();
        nodes.cloned().unwrap_or_default()
    };
    let out: Vec<Value> = nodes("releases")
        .into_iter()
        .filter(|r| r["isDraft"] != true)
        .collect();
    let any_full = out.iter().any(|r| r["isPrerelease"] != true);
    let mut releases: Vec<Release> = match out.is_empty() {
        false => out
            .iter()
            .filter(|r| !any_full || r["isPrerelease"] != true)
            .map(|r| Release {
                name: text(&r["tagName"]),
                at: text(&r["publishedAt"]),
                commit: text(&r["tagCommit"]["oid"]),
            })
            .collect(),
        true => nodes("refs").iter().map(tag).collect(),
    };
    releases.retain(|r| !r.commit.is_empty() && time(&r.at).is_some());
    releases.sort_by_key(|r| time(&r.at));
    releases
}

// An annotated tag points at a tag object, and that one at the commit.
fn tag(node: &Value) -> Release {
    let target = &node["target"];
    let commit = match target["target"].is_object() {
        true => &target["target"],
        false => target,
    };
    Release {
        name: text(&node["name"]),
        at: text(&commit["committedDate"]),
        commit: text(&commit["oid"]),
    }
}

// A merge commit that is tagged itself is as old as the merge, so a little before it counts too.
fn candidates(releases: Vec<Release>, merged: &str, looked: &str) -> Vec<Release> {
    let merged = time(merged).map(|at| at - Duration::hours(1));
    let looked = time(looked);
    releases
        .into_iter()
        .filter(|r| time(&r.at) >= merged && time(&r.at) > looked)
        .take(COMPARED)
        .collect()
}

pub(super) fn owner_and_name(pr: &PrRef) -> Result<(String, String), String> {
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    pr.project
        .split_once('/')
        .filter(|(owner, name)| plain(owner) && plain(name))
        .map(|(owner, name)| (owner.to_string(), name.to_string()))
        .ok_or_else(|| format!("{} is not an owner and a repository", pr.project))
}

pub(super) fn commits_in(answer: &Value, pr: &PrRef) -> Result<Vec<Commit>, String> {
    let pull = &answer["data"]["repository"]["pullRequest"];
    if !pull.is_object() {
        return Err(format!("GitHub has no {}", pr.url));
    }
    let nodes = pull["commits"]["nodes"].as_array().into_iter().flatten();
    Ok(nodes
        .map(|node| Commit {
            sha: text(&node["commit"]["oid"]),
            message: text(&node["commit"]["message"]),
        })
        .filter(|c| !c.sha.is_empty())
        .collect())
}

// Where GitHub compares two commits, the older one first.
pub(super) fn compare_path(pr: &PrRef, release: &str, commit: &str) -> Result<String, String> {
    let (owner, name) = owner_and_name(pr)?;
    let is_commit = |sha: &str| !sha.is_empty() && sha.chars().all(|c| c.is_ascii_hexdigit());
    if !is_commit(release) || !is_commit(commit) {
        return Err(format!("{commit} and {release} are not two commits"));
    }
    Ok(format!(
        "repos/{owner}/{name}/compare/{commit}...{release}?per_page=1"
    ))
}

// What GitHub's compare says when the first commit is part of the second one's history.
pub(super) fn holds(status: &str) -> bool {
    matches!(status, "ahead" | "identical")
}

impl Pulls {
    // Asked by its address, so also after its folder and its session are gone.
    pub async fn merge_of(
        &self,
        cfg: &Config,
        hosts: &[GitLabAccess],
        m: &Machine,
        pr: &PrRef,
    ) -> Result<Merge, String> {
        if pr.forge == "gitlab" {
            let access = access_to(hosts, &pr.host)?.on(m);
            return self.gitlab.merge_of(&access, &pr.project, pr.number).await;
        }
        github_on(cfg)?;
        let (owner, name) = owner_and_name(pr)?;
        let with = json!({ "owner": owner, "name": name, "number": pr.number });
        let answer = self.github.query(m, &pr.host, MERGE_QUERY, with).await?;
        github_merge(&answer).ok_or_else(|| format!("GitHub has no {}", pr.url))
    }

    pub async fn commits_of(
        &self,
        cfg: &Config,
        hosts: &[GitLabAccess],
        m: &Machine,
        pr: &PrRef,
    ) -> Result<Vec<Commit>, String> {
        if pr.forge == "gitlab" {
            let access = access_to(hosts, &pr.host)?.on(m);
            return self.gitlab.commits(&access, &pr.project, pr.number).await;
        }
        github_on(cfg)?;
        self.github.commits_at(m, pr).await
    }

    // Read by its address, so also after its folder and its session are gone.
    pub async fn found_at(
        &self,
        cfg: &Config,
        hosts: &[GitLabAccess],
        m: &Machine,
        pr: &PrRef,
    ) -> Result<Vec<Found>, String> {
        let changes = if pr.forge == "gitlab" {
            let access = access_to(hosts, &pr.host)?.on(m);
            self.gitlab.changes(&access, &pr.project, pr.number).await?
        } else {
            github_on(cfg)?;
            self.github.changes_at(m, pr).await?
        };
        let commits = self.commits_of(cfg, hosts, m, pr).await?;
        Ok(find::found(
            &changes.facts,
            &commits,
            cfg.deploy_steps.migrations,
        ))
    }

    // The first release that has this commit, by comparing the two, never by their dates alone.
    pub async fn release_with(
        &self,
        cfg: &Config,
        hosts: &[GitLabAccess],
        m: &Machine,
        pr: &PrRef,
        merge: &Merge,
        looked: &str,
    ) -> Result<Live, String> {
        if pr.forge == "gitlab" {
            let access = access_to(hosts, &pr.host)?.on(m);
            let tag = self
                .gitlab
                .tag_with(&access, &pr.project, &merge.commit)
                .await?;
            return Ok(tag.map_or_else(|| Live::NotYet(looked.to_string()), Live::In));
        }
        github_on(cfg)?;
        let (owner, name) = owner_and_name(pr)?;
        let with = json!({ "owner": owner, "name": name });
        let answer = self.github.query(m, &pr.host, RELEASES_QUERY, with).await?;
        let mut looked = looked.to_string();
        for release in candidates(github_releases(&answer), &merge.at, &looked) {
            if self
                .github
                .holds(m, pr, &release.commit, &merge.commit)
                .await?
            {
                return Ok(Live::In(release.name));
            }
            looked = release.at;
        }
        Ok(Live::NotYet(looked))
    }
}

fn github_on(cfg: &Config) -> Result<(), String> {
    match cfg.pull_requests.use_github {
        true => Ok(()),
        false => Err("GitHub is off in Settings".into()),
    }
}

fn access_to<'a>(hosts: &'a [GitLabAccess], host: &str) -> Result<&'a GitLabAccess, String> {
    hosts
        .iter()
        .find(|a| a.host.eq_ignore_ascii_case(host))
        .ok_or_else(|| format!("{host} is not connected in Settings"))
}

fn said(problem: Problem) -> String {
    match problem {
        Problem::Refused(why) | Problem::Failed(why) => why,
        Problem::Forbidden => "GitLab answered 403".into(),
        Problem::NotFound => "GitLab answered 404".into(),
    }
}

impl GitLab {
    async fn read(
        &self,
        access: &GitLabAccess,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Value, String> {
        let body = self.text(access, segments, query).await.map_err(said)?;
        serde_json::from_str(&body)
            .map_err(|_| "GitLab sent an answer Yardbell cannot read".to_string())
    }

    async fn merge_of(
        &self,
        access: &GitLabAccess,
        project: &str,
        number: u64,
    ) -> Result<Merge, String> {
        let number = number.to_string();
        let at = ["projects", project, "merge_requests", &number];
        self.read(access, &at, &[])
            .await
            .map(|mr| gitlab_merge(&mr))
    }

    // Oldest first, as GitHub lists them; GitLab lists the newest first.
    async fn commits(
        &self,
        access: &GitLabAccess,
        project: &str,
        number: u64,
    ) -> Result<Vec<Commit>, String> {
        let number = number.to_string();
        let at = ["projects", project, "merge_requests", &number, "commits"];
        let listed = self.read(access, &at, &[("per_page", "100")]).await?;
        let listed = listed.as_array().into_iter().flatten().rev();
        Ok(listed
            .map(|c| Commit {
                sha: text(&c["id"]),
                message: text(&c["message"]),
            })
            .filter(|c| !c.sha.is_empty())
            .collect())
    }

    // The oldest of the tags that have this commit in their history.
    async fn tag_with(
        &self,
        access: &GitLabAccess,
        project: &str,
        commit: &str,
    ) -> Result<Option<String>, String> {
        let of_commit = ["projects", project, "repository", "commits", commit, "refs"];
        let only = [("type", "tag"), ("per_page", "100")];
        let holding = self.read(access, &of_commit, &only).await?;
        let holding: Vec<String> = named(&holding).map(|(name, _)| name).collect();
        if holding.len() < 2 {
            return Ok(holding.into_iter().next());
        }
        let tags = ["projects", project, "repository", "tags"];
        let newest = [
            ("order_by", "updated"),
            ("sort", "desc"),
            ("per_page", "100"),
        ];
        let tags = self.read(access, &tags, &newest).await?;
        Ok(named(&tags)
            .filter(|(name, _)| holding.contains(name))
            .filter_map(|(name, tag)| Some((time(&text(&tag["commit"]["committed_date"]))?, name)))
            .min()
            .map(|(_, name)| name))
    }
}

fn named(tags: &Value) -> impl Iterator<Item = (String, &Value)> {
    let tags = tags.as_array().into_iter().flatten();
    tags.map(|tag| (text(&tag["name"]), tag))
        .filter(|(name, _)| !name.is_empty())
}

#[cfg(test)]
mod tests;
