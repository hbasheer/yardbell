use crate::agents::{self, Agent};
use crate::linear_states::Moment;
use crate::secrets::{self, Secrets, SecretsError};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const PRIVATE_FILE: u32 = 0o600;

const EXAMPLE: &str = include_str!("../yardbell.example.yml");

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}\n\nCreate it, for example:\n\n{EXAMPLE}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: String,
        source: serde_yaml::Error,
    },
    #[error("invalid config: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HostTerminal {
    Iterm2,
    Terminal,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MeshProvider {
    Nordvpn,
    Tailscale,
    Headscale,
    Netbird,
    Zerotier,
    #[default]
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_prefix: Option<u8>,
    pub root: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspaces: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshProvider>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<String>,
}

impl Machine {
    pub fn is_local(&self) -> bool {
        self.local
    }

    pub fn ssh_host(&self) -> &str {
        self.ssh.as_deref().unwrap_or(&self.name)
    }

    pub fn root_expanded(&self) -> PathBuf {
        expand_tilde(&self.root)
    }
}

pub fn expand_tilde(path: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    if path == "~" {
        return PathBuf::from(home);
    }
    match path.strip_prefix("~/") {
        Some(rest) => Path::new(&home).join(rest),
        None => PathBuf::from(path),
    }
}

fn default_port() -> u16 {
    4000
}

fn default_poll() -> u64 {
    5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneNotifications {
    pub wait_minutes: u64,
    pub agent_waiting: bool,
    pub session_ended: bool,
    pub session_stuck: bool,
    pub machines: bool,
    pub memory: bool,
    pub pipeline_waiting: bool,
    pub pipeline_finished: bool,
    pub proposals: bool,
    pub dispatch: bool,
    pub pull_ci_failed: bool,
    pub pull_conflicts: bool,
    pub pull_ready: bool,
    pub pull_merged: bool,
    pub deploy_steps: bool,
    pub pull_closed: bool,
    pub limit_reset: bool,
    pub ai_asks: bool,
}

impl Default for PhoneNotifications {
    fn default() -> Self {
        PhoneNotifications {
            wait_minutes: 2,
            agent_waiting: true,
            session_ended: true,
            session_stuck: true,
            machines: true,
            memory: true,
            pipeline_waiting: true,
            pipeline_finished: true,
            proposals: true,
            dispatch: true,
            pull_ci_failed: true,
            pull_conflicts: true,
            pull_ready: true,
            pull_merged: true,
            deploy_steps: true,
            pull_closed: true,
            limit_reset: true,
            ai_asks: true,
        }
    }
}

impl PhoneNotifications {
    pub fn is_default(&self) -> bool {
        *self == PhoneNotifications::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HealthChecks {
    pub nudge: bool,
    pub nudge_minutes: u64,
    pub run_queued: bool,
    pub run_queued_minutes: u64,
    pub run_waiting: bool,
    pub run_waiting_minutes: u64,
    pub step_quiet: bool,
    pub step_quiet_minutes: u64,
    pub ci_pending: bool,
    pub ci_pending_minutes: u64,
    pub trigger_failing: bool,
    pub trigger_failing_minutes: u64,
    pub memory_short: bool,
    pub memory_short_minutes: u64,
}

impl Default for HealthChecks {
    fn default() -> Self {
        HealthChecks {
            nudge: true,
            nudge_minutes: 20,
            run_queued: true,
            run_queued_minutes: 120,
            run_waiting: true,
            run_waiting_minutes: 240,
            step_quiet: true,
            step_quiet_minutes: 30,
            ci_pending: true,
            ci_pending_minutes: 120,
            trigger_failing: true,
            trigger_failing_minutes: 60,
            memory_short: true,
            memory_short_minutes: 60,
        }
    }
}

pub const HEALTH_MINUTES_MIN: u64 = 5;
pub const HEALTH_MINUTES_MAX: u64 = 10080;
pub const NUDGE_MINUTES_MAX: u64 = 240;

impl HealthChecks {
    pub fn is_default(&self) -> bool {
        *self == HealthChecks::default()
    }

    fn validate(&self) -> Result<(), String> {
        let most = HEALTH_MINUTES_MAX;
        let all = [
            ("nudge_minutes", self.nudge_minutes, NUDGE_MINUTES_MAX),
            ("run_queued_minutes", self.run_queued_minutes, most),
            ("run_waiting_minutes", self.run_waiting_minutes, most),
            ("step_quiet_minutes", self.step_quiet_minutes, most),
            ("ci_pending_minutes", self.ci_pending_minutes, most),
            (
                "trigger_failing_minutes",
                self.trigger_failing_minutes,
                most,
            ),
            ("memory_short_minutes", self.memory_short_minutes, most),
        ];
        match all
            .iter()
            .find(|(_, m, most)| !(HEALTH_MINUTES_MIN..=*most).contains(m))
        {
            Some((name, _, most)) => Err(format!(
                "health_checks.{name} must be from {HEALTH_MINUTES_MIN} to {most}"
            )),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivityLog {
    pub pulls: bool,
    pub runs: bool,
    pub sessions: bool,
    pub decisions: bool,
    pub settings: bool,
    pub small: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_months: Option<u32>,
}

impl Default for ActivityLog {
    fn default() -> Self {
        ActivityLog {
            pulls: true,
            runs: true,
            sessions: true,
            decisions: true,
            settings: true,
            small: false,
            keep_months: None,
        }
    }
}

impl ActivityLog {
    pub fn is_default(&self) -> bool {
        *self == ActivityLog::default()
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        match self.keep_months {
            None | Some(3 | 6 | 12) => Ok(()),
            Some(_) => Err(
                "activity_log.keep_months must be 3, 6 or 12, or left out to keep the log forever"
                    .into(),
            ),
        }
    }

    pub fn hidden(&self) -> Vec<crate::journal::Kind> {
        use crate::journal::Kind;
        let all = [
            (self.pulls, Kind::Pulls),
            (self.runs, Kind::Runs),
            (self.sessions, Kind::Sessions),
            (self.decisions, Kind::Decisions),
            (self.settings, Kind::Settings),
        ];
        let off = all.into_iter().filter(|(shown, _)| !shown);
        off.map(|(_, kind)| kind).collect()
    }
}

pub const PULL_POLL_MIN: u64 = 30;

fn is_on(on: &bool) -> bool {
    *on
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PullRequests {
    pub enabled: bool,
    pub poll_seconds: u64,
    pub cards: bool,
    #[serde(skip_serializing_if = "is_on")]
    pub use_github: bool,
    #[serde(skip_serializing_if = "is_on")]
    pub use_gitlab: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gitlab: Vec<GitLabHost>,
    #[serde(skip_serializing_if = "is_gh")]
    pub github_via: GithubVia,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub github_token: String,
    #[serde(skip_serializing_if = "is_token")]
    pub gitlab_via: GitlabVia,
    #[serde(skip_serializing_if = "is_review_off")]
    pub review_sessions: ReviewSessions,
    #[serde(skip_serializing_if = "is_merge_commit")]
    pub merge_method: MergeMethod,
    #[serde(skip_serializing_if = "is_default_risk")]
    pub risk: crate::pulls::risk::RiskRules,
    #[serde(skip_serializing_if = "is_off")]
    pub auto_merge_low: bool,
    #[serde(skip_serializing_if = "is_low")]
    pub tap_merges_up_to: crate::pulls::risk::Level,
    #[serde(skip_serializing_if = "is_on")]
    pub auto_repair: bool,
    #[serde(skip_serializing_if = "is_off")]
    pub agents_merge: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub protect_main: Vec<String>,
}

fn is_default_risk(risk: &crate::pulls::risk::RiskRules) -> bool {
    *risk == crate::pulls::risk::RiskRules::default()
}

fn is_low(level: &crate::pulls::risk::Level) -> bool {
    *level == crate::pulls::risk::Level::Low
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    #[default]
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        }
    }
}

fn is_merge_commit(method: &MergeMethod) -> bool {
    *method == MergeMethod::Merge
}

// Whether a session's pull request is reviewed when it opens or gets new commits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewSessions {
    #[default]
    Off,
    Ask,
    Auto,
}

fn is_review_off(review: &ReviewSessions) -> bool {
    *review == ReviewSessions::Off
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GithubVia {
    #[default]
    Gh,
    Token,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitlabVia {
    #[default]
    Token,
    Glab,
}

fn is_gh(via: &GithubVia) -> bool {
    *via == GithubVia::Gh
}

fn is_token(via: &GitlabVia) -> bool {
    *via == GitlabVia::Token
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitLabHost {
    #[serde(default)]
    pub host: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default)]
    pub token: String,
}

impl GitLabHost {
    pub fn api(&self) -> String {
        let base = if self.url.is_empty() {
            format!("https://{}", self.host)
        } else {
            self.url.trim_end_matches('/').to_string()
        };
        format!("{base}/api/v4")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pipelines {
    pub per_machine: u32,
    pub minutes: u64,
    // Percent of memory in use from which new agent steps wait; 0 turns the hold off.
    pub memory_limit: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub token_limit: u64,
    // Percent of an agent's plan in use from which new runs wait for its reset; 0 turns that off.
    #[serde(skip_serializing_if = "is_usage_limit")]
    pub usage_limit: u32,
    // Whether a new run takes another agent with room instead of waiting for the plan.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overflow: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub qa_notes: BTreeMap<String, String>,
    // A Linear ticket whose text may come from outside the team waits before an agent reads it.
    #[serde(skip_serializing_if = "is_true")]
    pub hold_outside: bool,
    // Email domains of the team; empty means any member of the Linear workspace who is not a guest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team_domains: Vec<String>,
    #[serde(skip_serializing_if = "is_report")]
    pub ended_on_now: EndedOnNow,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndedOnNow {
    #[default]
    Report,
    Every,
    None,
}

fn is_report(e: &EndedOnNow) -> bool {
    *e == EndedOnNow::Report
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_true(v: &bool) -> bool {
    *v
}

const USAGE_LIMIT: u32 = 90;

fn is_usage_limit(n: &u32) -> bool {
    *n == USAGE_LIMIT
}

impl Default for Pipelines {
    fn default() -> Self {
        Pipelines {
            per_machine: 2,
            minutes: 120,
            memory_limit: 0,
            token_limit: 0,
            usage_limit: USAGE_LIMIT,
            overflow: false,
            qa_notes: BTreeMap::new(),
            hold_outside: true,
            team_domains: Vec::new(),
            ended_on_now: EndedOnNow::Report,
        }
    }
}

impl Pipelines {
    pub fn is_default(&self) -> bool {
        *self == Pipelines::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearTeam {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinearTickets {
    // Where a new ticket goes when the work it comes from has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<LinearTeam>,
    // The team sees these moves, so only the person turns them on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub move_tickets: bool,
    // The state for each moment. An empty one moves nothing then.
    #[serde(skip_serializing_if = "LinearTickets::is_started")]
    pub started: String,
    #[serde(skip_serializing_if = "LinearTickets::is_review")]
    pub review: String,
    #[serde(skip_serializing_if = "LinearTickets::is_merged")]
    pub merged: String,
}

impl Default for LinearTickets {
    fn default() -> Self {
        LinearTickets {
            team: None,
            move_tickets: false,
            started: "In Progress".into(),
            review: "Ready for Review".into(),
            merged: "Ready for deploy".into(),
        }
    }
}

impl LinearTickets {
    pub fn is_default(&self) -> bool {
        *self == LinearTickets::default()
    }

    fn is_started(name: &str) -> bool {
        name == LinearTickets::default().started
    }

    fn is_review(name: &str) -> bool {
        name == LinearTickets::default().review
    }

    fn is_merged(name: &str) -> bool {
        name == LinearTickets::default().merged
    }

    pub fn state_for(&self, moment: Moment) -> &str {
        match moment {
            Moment::Started => self.started.trim(),
            Moment::Review => self.review.trim(),
            Moment::Merged => self.merged.trim(),
        }
    }

    fn validate(&self) -> Result<(), String> {
        let names = [&self.started, &self.review, &self.merged];
        let fits = |n: &&String| n.chars().count() <= 100 && !n.chars().any(char::is_control);
        match names.iter().find(|n| !fits(n)) {
            Some(name) => Err(format!(
                "{name:?} is not the name of a state in Linear: use one line of up to 100 characters"
            )),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeploySteps {
    #[serde(skip_serializing_if = "is_on")]
    pub ask_agents: bool,
    #[serde(skip_serializing_if = "is_on")]
    pub suggest: bool,
    #[serde(skip_serializing_if = "is_on")]
    pub migrations: bool,
}

impl Default for DeploySteps {
    fn default() -> Self {
        DeploySteps {
            ask_agents: true,
            suggest: true,
            migrations: true,
        }
    }
}

impl DeploySteps {
    pub fn is_default(&self) -> bool {
        *self == DeploySteps::default()
    }
}

fn plain_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    !rest.is_empty() && !rest.contains(['/', '?', '#']) && !rest.contains(char::is_whitespace)
}

impl Default for PullRequests {
    fn default() -> Self {
        PullRequests {
            enabled: true,
            poll_seconds: 120,
            cards: true,
            use_github: true,
            use_gitlab: true,
            gitlab: Vec::new(),
            github_via: GithubVia::Gh,
            github_token: String::new(),
            gitlab_via: GitlabVia::Token,
            review_sessions: ReviewSessions::Off,
            merge_method: MergeMethod::Merge,
            risk: crate::pulls::risk::RiskRules::default(),
            auto_merge_low: false,
            tap_merges_up_to: crate::pulls::risk::Level::Low,
            auto_repair: true,
            agents_merge: false,
            protect_main: Vec::new(),
        }
    }
}

impl PullRequests {
    pub fn is_default(&self) -> bool {
        *self == PullRequests::default()
    }

    fn validate_gitlab(&self) -> Result<(), String> {
        for glob in &self.protect_main {
            crate::dispatch::valid_folder_pattern(glob)
                .map_err(|e| format!("pull_requests.protect_main {glob:?}: {e}"))?;
        }
        if self.github_via == GithubVia::Token && self.github_token.trim().is_empty() {
            return Err("pull_requests.github_token is needed to read GitHub with a token".into());
        }
        let named = secrets::references(&self.github_token)
            .map_err(|e| format!("pull_requests.github_token: {e}"))?;
        if !self.github_token.trim().is_empty() && named.is_empty() {
            return Err("pull_requests.github_token must name a saved secret".into());
        }
        let mut seen = std::collections::HashSet::new();
        for (i, g) in self.gitlab.iter().enumerate() {
            let host = g.host.trim().to_ascii_lowercase();
            if host.is_empty() {
                return Err(format!("pull_requests.gitlab entry {} needs a host", i + 1));
            }
            if host.contains(['/', ':', '@']) || host.contains(char::is_whitespace) {
                return Err(format!(
                    "pull_requests.gitlab host {:?} must be a host name only, like git.example.com",
                    g.host
                ));
            }
            if !seen.insert(host.clone()) {
                return Err(format!("pull_requests.gitlab lists {host} twice"));
            }
            if self.gitlab_via == GitlabVia::Token && g.token.trim().is_empty() {
                return Err(format!("pull_requests.gitlab {host} needs a token"));
            }
            if !g.url.is_empty() && !plain_url(&g.url) {
                return Err(format!(
                    "pull_requests.gitlab {host}: url must start with https:// or http:// and have no path"
                ));
            }
            secrets::references(&g.token)
                .map_err(|e| format!("pull_requests.gitlab {host}: {e}"))?;
        }
        Ok(())
    }
}

pub const DISPATCH_MODELS: [&str; 3] = ["sonnet", "opus", "haiku"];
const DISPATCH_INSTRUCTIONS_MAX: usize = 4000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RunsOn {
    #[default]
    Claude,
    Codex,
    Gemini,
    Opencode,
    // Any other agent in the settings, by name. Yardbell has not confirmed that it keeps to
    // Yardbell's tools, so it answers only once the person turned it on.
    Other(&'static str),
}

impl RunsOn {
    // The agents whose limits were checked against the real programs.
    pub const CONFIRMED: [RunsOn; 4] = [
        RunsOn::Claude,
        RunsOn::Codex,
        RunsOn::Gemini,
        RunsOn::Opencode,
    ];

    pub fn is_default(&self) -> bool {
        *self == RunsOn::default()
    }

    pub fn confirmed(&self) -> bool {
        !matches!(self, RunsOn::Other(_))
    }

    pub fn named(name: &str) -> Option<RunsOn> {
        if let Some(known) = RunsOn::CONFIRMED.into_iter().find(|r| r.name() == name) {
            return Some(known);
        }
        let valid = (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        valid.then(|| RunsOn::Other(kept_name(name)))
    }

    pub fn name(&self) -> &'static str {
        match self {
            RunsOn::Claude => "claude",
            RunsOn::Codex => "codex",
            RunsOn::Gemini => "gemini",
            RunsOn::Opencode => "opencode",
            RunsOn::Other(name) => name,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            RunsOn::Claude => "Claude Code",
            RunsOn::Codex => "Codex",
            RunsOn::Gemini => "Gemini CLI",
            RunsOn::Opencode => "opencode",
            RunsOn::Other(name) => agents::builtin_label(name).unwrap_or(name),
        }
    }
}

// Each name is kept once for as long as Yardbell runs, so that RunsOn stays a plain value.
fn kept_name(name: &str) -> &'static str {
    static NAMES: std::sync::Mutex<std::collections::BTreeSet<&'static str>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut names = NAMES.lock().expect("agent names lock");
    if let Some(kept) = names.get(name) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(kept);
    kept
}

impl Serialize for RunsOn {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for RunsOn {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        RunsOn::named(&name).ok_or_else(|| {
            serde::de::Error::custom(format!("{name:?} is not the name of an agent"))
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Approval {
    #[serde(alias = "auto")]
    Allow,
    #[default]
    #[serde(alias = "ask")]
    Prompt,
    Deny,
}

impl Approval {
    fn is_default(&self) -> bool {
        *self == Approval::default()
    }

    // The default is written with the names 0.7.0 reads, so a config stays readable by it.
    fn write_as_before<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match self {
            Approval::Allow => "auto",
            Approval::Prompt => "ask",
            Approval::Deny => "deny",
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchSettings {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    #[serde(default, skip_serializing_if = "RunsOn::is_default")]
    pub runs_on: RunsOn,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub codex_model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gemini_model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub opencode_model: String,
    // The agents without confirmed limits that the person turned on, each with the command they
    // agreed to. Only the person changes it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub turned_on: BTreeMap<String, String>,
    #[serde(
        default,
        skip_serializing_if = "Approval::is_default",
        serialize_with = "Approval::write_as_before"
    )]
    pub approval: Approval,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<crate::dispatch::Rule>,
}

impl DispatchSettings {
    // An app from before these models were there saves the settings without them, which is not the
    // same as clearing them.
    pub fn keep_unsent(&self, sent: &mut serde_json::Value) {
        let Some(sent) = sent.as_object_mut() else {
            return;
        };
        for (field, saved) in [
            ("gemini_model", &self.gemini_model),
            ("opencode_model", &self.opencode_model),
        ] {
            sent.entry(field).or_insert_with(|| saved.as_str().into());
        }
        // Turning an agent on is a step of its own, which no save of the other settings takes.
        sent.insert("turned_on".into(), serde_json::json!(self.turned_on));
    }

    fn is_default(&self) -> bool {
        *self == DispatchSettings::default()
    }

    // Each agent keeps its own model, so switching agents never hands one a model only the other
    // knows. Empty is the agent's own default.
    pub fn model_for(&self, runs_on: RunsOn) -> &str {
        match runs_on {
            RunsOn::Claude => &self.model,
            RunsOn::Codex => &self.codex_model,
            RunsOn::Gemini => &self.gemini_model,
            RunsOn::Opencode => &self.opencode_model,
            RunsOn::Other(_) => "",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceInput {
    #[default]
    Off,
    Local,
    Api,
}

impl VoiceInput {
    fn is_off(&self) -> bool {
        *self == VoiceInput::Off
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSettings {
    #[serde(default, skip_serializing_if = "VoiceInput::is_off")]
    pub input: VoiceInput,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub whisper_command: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub whisper_model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vocabulary: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_fillers: bool,
    #[serde(default, skip_serializing_if = "DictationMode::is_auto")]
    pub mode: DictationMode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationMode {
    #[default]
    Auto,
    Hold,
    Toggle,
}

impl DictationMode {
    fn is_auto(&self) -> bool {
        *self == DictationMode::Auto
    }
}

impl VoiceSettings {
    fn is_default(&self) -> bool {
        *self == VoiceSettings::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub machines: Vec<String>,
    #[serde(default, skip_serializing_if = "is_off")]
    pub allow_private: bool,
}

fn is_off(on: &bool) -> bool {
    !*on
}

impl McpServer {
    fn entry(&self, secrets: &Secrets) -> Result<serde_json::Value, String> {
        let resolve = |text: &str| {
            secrets.resolve(text).map_err(|e| match e {
                SecretsError::Missing(name) => format!(
                    "MCP server {} needs the secret {name}, which is not set. Set it under MCP servers in Settings",
                    self.name
                ),
                other => format!("MCP server {}: {other}", self.name),
            })
        };
        let resolve_all = |pairs: &BTreeMap<String, String>| {
            pairs
                .iter()
                .map(|(k, v)| Ok((k.clone(), resolve(v)?)))
                .collect::<Result<BTreeMap<_, _>, String>>()
        };
        if !self.url.is_empty() {
            return Ok(serde_json::json!({
                "type": "http",
                "url": resolve(&self.url)?,
                "headers": resolve_all(&self.headers)?,
            }));
        }
        let mut words = self.command.split_whitespace();
        Ok(serde_json::json!({
            "command": words.next().unwrap_or_default(),
            "args": words.collect::<Vec<_>>(),
            "env": resolve_all(&self.env)?,
        }))
    }

    pub fn secret_names(&self) -> Vec<String> {
        std::iter::once(&self.url)
            .chain(self.headers.values())
            .chain(self.env.values())
            .flat_map(|text| secrets::references(text).unwrap_or_default())
            .map(str::to_string)
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InlineKind {
    Header,
    Env,
    McpToken,
    CookieKey,
}

// A value written into yardbell.yml itself that could live in the secrets file. It never carries
// the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inline {
    pub kind: InlineKind,
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub key: String,
}

impl Inline {
    // Ticked by default and enough to offer the move; GITHUB_HOST=github.com is not worth a nag.
    pub fn looks_secret(&self) -> bool {
        let re =
            Regex::new("(?i)token|key|secret|pass|auth|cred|cookie|session|private|signature|pat$")
                .expect("static regex");
        match self.kind {
            InlineKind::Header | InlineKind::Env => re.is_match(&self.key),
            InlineKind::McpToken | InlineKind::CookieKey => true,
        }
    }

    pub fn label(&self) -> String {
        match self.kind {
            InlineKind::Header => format!("{}: header {}", self.server, self.key),
            InlineKind::Env => format!("{}: {}", self.server, self.key),
            InlineKind::McpToken => "Yardbell's MCP token".into(),
            InlineKind::CookieKey => "Yardbell's login cookie key".into(),
        }
    }
}

fn is_inline(value: &Option<String>) -> bool {
    value
        .as_deref()
        .is_some_and(|v| !v.is_empty() && !secrets::has_reference(v))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_poll")]
    pub poll_seconds: u64,
    #[serde(default)]
    pub host_terminal: HostTerminal,
    #[serde(default)]
    pub mesh: MeshProvider,
    #[serde(default)]
    pub ticket_pattern: String,
    #[serde(default)]
    pub forward_services: Vec<String>,
    #[serde(default)]
    pub workspaces: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<Agent>,
    #[serde(default, skip_serializing_if = "PhoneNotifications::is_default")]
    pub phone_notifications: PhoneNotifications,
    #[serde(default, skip_serializing_if = "HealthChecks::is_default")]
    pub health_checks: HealthChecks,
    #[serde(default, skip_serializing_if = "ActivityLog::is_default")]
    pub activity_log: ActivityLog,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServer>,
    #[serde(default, skip_serializing_if = "DispatchSettings::is_default")]
    pub dispatch: DispatchSettings,
    #[serde(default, skip_serializing_if = "VoiceSettings::is_default")]
    pub voice: VoiceSettings,
    #[serde(default, skip_serializing_if = "crate::awake::Mode::is_off")]
    pub keep_awake: crate::awake::Mode,
    #[serde(default, skip_serializing_if = "PullRequests::is_default")]
    pub pull_requests: PullRequests,
    #[serde(default, skip_serializing_if = "Pipelines::is_default")]
    pub pipelines: Pipelines,
    #[serde(default, skip_serializing_if = "LinearTickets::is_default")]
    pub linear: LinearTickets,
    #[serde(default, skip_serializing_if = "DeploySteps::is_default")]
    pub deploy_steps: DeploySteps,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<crate::triggers::Trigger>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connectors: Vec<crate::connectors::Connector>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktree_setup: Vec<crate::worktrees::setup::WorktreeSetup>,
    #[serde(default, skip_serializing_if = "crate::projects::Projects::is_empty")]
    pub projects: crate::projects::Projects,
    #[serde(
        default,
        skip_serializing_if = "crate::agent_mode::AgentMode::is_default"
    )]
    pub agent_mode: crate::agent_mode::AgentMode,
    #[serde(default, skip_serializing_if = "crate::ai::rules::AiRules::is_default")]
    pub ai_rules: crate::ai::rules::AiRules,
    pub machines: Vec<Machine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passcode_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookie_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_token: Option<String>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.display().to_string(),
            source,
        })?;
        let mut cfg: Config = serde_yaml::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.display().to_string(),
            source,
        })?;
        cfg.forget_changed_agents();
        cfg.validate()?;
        Ok(cfg)
    }

    // The person agreed to one command, so an agent that would now start another is off again.
    fn forget_changed_agents(&mut self) {
        let agents = self.agents();
        self.dispatch.turned_on.retain(|name, command| {
            agents
                .iter()
                .find(|a| a.name == *name)
                .and_then(crate::dispatch::start_command)
                .is_some_and(|now| now == *command)
        });
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        self.validate()?;
        let text = serde_yaml::to_string(self).map_err(|source| ConfigError::Parse {
            path: path.display().to_string(),
            source,
        })?;
        let tmp = path.with_extension("yml.tmp");
        // It holds the cookie key, the passcode hash and MCP tokens.
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(PRIVATE_FILE)
                .open(&tmp)?;
            file.set_permissions(std::fs::Permissions::from_mode(PRIVATE_FILE))?;
            file.write_all(text.as_bytes())?;
            std::fs::rename(&tmp, path)
        };
        write().map_err(|source| ConfigError::Read {
            path: path.display().to_string(),
            source,
        })
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let invalid = |msg: String| Err(ConfigError::Invalid(msg));
        for name in self.agent_mode.machines.keys() {
            if self.machine(name).is_none() {
                return invalid(format!(
                    "agent_mode names a machine that is not in machines: {name}"
                ));
            }
        }
        if let Err(e) = self.ai_rules.validate(|m| self.machine(m).is_some()) {
            return invalid(e);
        }
        if let Some(id) = &self.agent_mode.linear_to {
            if self.projects.get(id).is_none() {
                return invalid(format!(
                    "Linear tickets go to a project that is not in the list: {id}"
                ));
            }
        }
        let takes = &self.agent_mode.takes;
        if !(1..=crate::agent_mode::AT_ONCE_MAX).contains(&takes.at_once) {
            return invalid(format!(
                "agent_mode.takes.at_once is 1 to {}",
                crate::agent_mode::AT_ONCE_MAX
            ));
        }
        if takes.states.is_empty() {
            return invalid("agent_mode.takes.states needs at least one status".into());
        }
        if takes.states.len() > 10
            || takes
                .states
                .iter()
                .any(|s| !(1..=40).contains(&s.trim().chars().count()))
        {
            return invalid(
                "agent_mode.takes.states: each status is 1 to 40 characters, at most 10".into(),
            );
        }
        let name_re = Regex::new("^[a-z0-9-]+$").expect("static regex");
        let mut names = HashSet::new();
        let mut prefixes = HashSet::new();
        let mut locals = 0;
        for m in &self.machines {
            if !name_re.is_match(&m.name) {
                return invalid(format!("machine name {:?} must match [a-z0-9-]+", m.name));
            }
            if !names.insert(m.name.as_str()) {
                return invalid(format!("machine name {:?} is used twice", m.name));
            }
            if m.local {
                locals += 1;
                continue;
            }
            let Some(prefix) = m.port_prefix else {
                return invalid(format!(
                    "machine {:?} needs a port_prefix from 1 to 6",
                    m.name
                ));
            };
            if !(1..=6).contains(&prefix) {
                return invalid(format!(
                    "machine {:?} port_prefix {prefix} is outside 1 to 6",
                    m.name
                ));
            }
            if !prefixes.insert(prefix) {
                return invalid(format!("port_prefix {prefix} is used twice"));
            }
        }
        if locals > 1 {
            return invalid("only one machine can be local: true".into());
        }
        let process_re = Regex::new("^[A-Za-z0-9._-]+$").expect("static regex");
        let mut agent_names = HashSet::new();
        for a in &self.agents {
            if !name_re.is_match(&a.name) {
                return invalid(format!("agent name {:?} must match [a-z0-9-]+", a.name));
            }
            if !agent_names.insert(a.name.as_str()) {
                return invalid(format!("agent {:?} is listed twice", a.name));
            }
            if a.command.trim().is_empty() || a.resume.trim().is_empty() {
                return invalid(format!("agent {:?} needs a command and a resume", a.name));
            }
            if let Some(why) = a.acp.as_deref().and_then(agents::acp_problem) {
                return invalid(format!("agent {:?} {why}", a.name));
            }
            if !process_re.is_match(&a.process_name()) {
                return invalid(format!(
                    "agent {:?} process {:?} must be a plain program name",
                    a.name,
                    a.process_name()
                ));
            }
        }
        if self.agent(self.default_agent()).is_none() {
            return invalid(format!(
                "default_agent {:?} is not a known agent",
                self.default_agent()
            ));
        }
        if !self.ticket_pattern.is_empty() {
            if let Err(e) = Regex::new(&self.ticket_pattern) {
                return invalid(format!("ticket_pattern does not compile: {e}"));
            }
        }
        if self.phone_notifications.wait_minutes > 60 {
            return invalid("phone_notifications.wait_minutes must be from 0 to 60".into());
        }
        self.health_checks
            .validate()
            .map_err(ConfigError::Invalid)?;
        self.activity_log.validate().map_err(ConfigError::Invalid)?;
        if self.pull_requests.poll_seconds < PULL_POLL_MIN {
            return invalid(format!(
                "pull_requests.poll_seconds must be at least {PULL_POLL_MIN}"
            ));
        }
        self.pull_requests
            .validate_gitlab()
            .map_err(ConfigError::Invalid)?;
        self.pull_requests
            .risk
            .validate()
            .map_err(ConfigError::Invalid)?;
        self.validate_mcp_servers().map_err(ConfigError::Invalid)?;
        crate::connectors::validate(&self.connectors).map_err(ConfigError::Invalid)?;
        self.validate_dispatch().map_err(ConfigError::Invalid)?;
        self.validate_voice().map_err(ConfigError::Invalid)?;
        self.linear.validate().map_err(ConfigError::Invalid)?;
        if !(1..=6).contains(&self.pipelines.per_machine) {
            return invalid("pipelines.per_machine must be from 1 to 6".into());
        }
        if !(10..=1440).contains(&self.pipelines.minutes) {
            return invalid("pipelines.minutes must be from 10 to 1440".into());
        }
        let limit = self.pipelines.memory_limit;
        if limit != 0 && !(50..=99).contains(&limit) {
            return invalid("pipelines.memory_limit must be 0 (off) or from 50 to 99".into());
        }
        let limit = self.pipelines.usage_limit;
        if limit != 0 && !(10..=100).contains(&limit) {
            return invalid("pipelines.usage_limit must be 0 (off) or from 10 to 100".into());
        }
        if let Some(d) = self.pipelines.team_domains.iter().find(|d| {
            !d.contains('.') || d.starts_with('.') || d.ends_with('.') || d.contains(['@', ' '])
        }) {
            return invalid(format!(
                "pipelines.team_domains: {d} is not an email domain like acme.com"
            ));
        }
        if !crate::pipeline::tokens::valid_limit(self.pipelines.token_limit) {
            return invalid(format!(
                "pipelines.token_limit must be 0 for none, or from {} to {}",
                crate::pipeline::tokens::LIMIT_MIN,
                crate::pipeline::tokens::LIMIT_MAX
            ));
        }
        crate::worktrees::setup::validate(&self.worktree_setup, |m| self.machine(m).is_some())
            .map_err(ConfigError::Invalid)?;
        crate::triggers::validate(&self.triggers).map_err(ConfigError::Invalid)
    }

    fn validate_dispatch(&self) -> Result<(), String> {
        let d = &self.dispatch;
        if d.instructions.chars().count() > DISPATCH_INSTRUCTIONS_MAX {
            return Err(format!(
                "dispatch.instructions must be at most {DISPATCH_INSTRUCTIONS_MAX} characters"
            ));
        }
        if !d.agent.is_empty() && self.agent(&d.agent).is_none() {
            return Err(format!(
                "dispatch.agent {:?} is not a built-in agent or one listed under agents",
                d.agent
            ));
        }
        if !d.model.is_empty() && !DISPATCH_MODELS.contains(&d.model.as_str()) {
            return Err(format!(
                "dispatch.model must be one of {}, or empty for Claude Code's default",
                DISPATCH_MODELS.join(", ")
            ));
        }
        let plain_model = Regex::new("^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").expect("static regex");
        if !d.codex_model.is_empty() && !plain_model.is_match(&d.codex_model) {
            return Err(format!(
                "dispatch.codex_model {:?} is not a Codex model name like gpt-6.1-sol: up to 64 letters, digits, dots, dashes and underscores, or empty for Codex's default",
                d.codex_model
            ));
        }
        if !d.gemini_model.is_empty() && !plain_model.is_match(&d.gemini_model) {
            return Err(format!(
                "dispatch.gemini_model {:?} is not a Gemini model name like gemini-2.5-pro: up to 64 letters, digits, dots, dashes and underscores, or empty for Gemini CLI's default",
                d.gemini_model
            ));
        }
        let opencode_model =
            Regex::new("^[A-Za-z0-9][A-Za-z0-9._-]*(/[A-Za-z0-9@][A-Za-z0-9._:@-]*)+$")
                .expect("static regex");
        if !d.opencode_model.is_empty()
            && (d.opencode_model.len() > 128 || !opencode_model.is_match(&d.opencode_model))
        {
            return Err(format!(
                "dispatch.opencode_model {:?} is not an opencode model like anthropic/claude-sonnet-5-6, a provider and a model of up to 128 characters, or empty for opencode's default",
                d.opencode_model
            ));
        }
        crate::dispatch::validate_rules(&d.rules, |m| self.machine(m).is_some())
    }

    // The key stays in secrets.yml: a raw key in voice.api_key would land in yardbell.yml and
    // every one of its backups.
    fn validate_voice(&self) -> Result<(), String> {
        let v = &self.voice;
        match v.input {
            VoiceInput::Off => Ok(()),
            VoiceInput::Local => crate::voice::ModelStore::default()
                .resolve(&v.whisper_model)
                .map(|_| ()),
            VoiceInput::Api => {
                let key = v.api_key.trim();
                let names =
                    crate::secrets::references(key).map_err(|e| format!("voice.api_key: {e}"))?;
                if names.len() != 1 || key != crate::secrets::reference(names[0]) {
                    return Err(
                        "voice.api_key must be a ${secret:name} reference. Save the key under Connections, Secrets, and refer to it here by name".into(),
                    );
                }
                // Plain http would show the key to the network, so it is kept to this machine,
                // where an OpenAI-compatible server such as speaches or LocalAI may run.
                let local = ["http://127.0.0.1:", "http://localhost:", "http://[::1]:"];
                if !v.api_url.is_empty()
                    && !v.api_url.starts_with("https://")
                    && !local.iter().any(|at| v.api_url.starts_with(at))
                {
                    return Err(format!(
                        "voice.api_url {:?} must start with https:// (or http://127.0.0.1 for a server on this machine), or be empty for OpenAI",
                        v.api_url
                    ));
                }
                Ok(())
            }
        }
    }

    fn validate_mcp_servers(&self) -> Result<(), String> {
        let name_re = Regex::new("^[A-Za-z0-9_-]+$").expect("static regex");
        let key_re = Regex::new("^[A-Za-z_][A-Za-z0-9_]*$").expect("static regex");
        let header_re = Regex::new("^[A-Za-z0-9-]+$").expect("static regex");
        let mut names = HashSet::new();
        for s in &self.mcp_servers {
            if !name_re.is_match(&s.name) {
                return Err(format!(
                    "MCP server name {:?} must use only letters, digits, - and _",
                    s.name
                ));
            }
            if !names.insert(s.name.as_str()) {
                return Err(format!("MCP server {:?} is listed twice", s.name));
            }
            match (s.command.trim().is_empty(), s.url.trim().is_empty()) {
                (true, true) | (false, false) => {
                    return Err(format!(
                        "MCP server {:?} needs either a command or a URL",
                        s.name
                    ))
                }
                (true, false)
                    if !s.url.starts_with("http://") && !s.url.starts_with("https://") =>
                {
                    return Err(format!(
                        "MCP server {:?} URL must start with http:// or https://",
                        s.name
                    ))
                }
                _ => {}
            }
            let bad_env = s.env.keys().find(|k| !key_re.is_match(k));
            let bad_header = s.headers.keys().find(|k| !header_re.is_match(k));
            if let Some(key) = bad_env.or(bad_header) {
                return Err(format!(
                    "MCP server {:?} has an invalid name {key:?}",
                    s.name
                ));
            }
            if let Some(m) = s.machines.iter().find(|m| self.machine(m).is_none()) {
                return Err(format!(
                    "MCP server {:?} lists machine {m:?}, which is not in Yardbell",
                    s.name
                ));
            }
            let values = std::iter::once(("URL".to_string(), &s.url))
                .chain(s.headers.iter().map(|(k, v)| (format!("header {k}"), v)))
                .chain(s.env.iter().map(|(k, v)| (k.clone(), v)));
            for (what, value) in values {
                secrets::references(value)
                    .map_err(|e| format!("MCP server {:?} {what}: {e}", s.name))?;
            }
        }
        for (what, value) in [
            ("mcp_token", &self.mcp_token),
            ("cookie_key", &self.cookie_key),
        ] {
            secrets::references(value.as_deref().unwrap_or_default())
                .map_err(|e| format!("{what}: {e}"))?;
        }
        Ok(())
    }

    // Secrets are filled in here, on the way to the file the session reads, and nowhere else.
    pub fn mcp_config_for(
        &self,
        machine: &str,
        secrets: &Secrets,
    ) -> Result<Option<String>, String> {
        let servers = self
            .mcp_servers
            .iter()
            .filter(|s| s.machines.is_empty() || s.machines.iter().any(|m| m == machine))
            .map(|s| Ok((s.name.clone(), s.entry(secrets)?)))
            .collect::<Result<serde_json::Map<String, serde_json::Value>, String>>()?;
        if servers.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            serde_json::json!({ "mcpServers": servers }).to_string(),
        ))
    }

    pub fn mcp_token(&self, secrets: &Secrets) -> Result<Option<String>, String> {
        self.own_secret(self.mcp_token.as_deref(), "MCP token", secrets)
    }

    pub fn cookie_key(&self, secrets: &Secrets) -> Result<Option<String>, String> {
        self.own_secret(self.cookie_key.as_deref(), "login cookie key", secrets)
    }

    fn own_secret(
        &self,
        value: Option<&str>,
        what: &str,
        secrets: &Secrets,
    ) -> Result<Option<String>, String> {
        value
            .map(|v| {
                secrets.resolve(v).map_err(|e| {
                    format!(
                        "Yardbell's {what} cannot be read from {}: {e}",
                        secrets.path().display()
                    )
                })
            })
            .transpose()
    }

    pub fn inline_values(&self) -> Vec<Inline> {
        let mut out = Vec::new();
        for s in &self.mcp_servers {
            let pairs = s
                .headers
                .iter()
                .map(|kv| (InlineKind::Header, kv))
                .chain(s.env.iter().map(|kv| (InlineKind::Env, kv)));
            for (kind, (key, value)) in pairs {
                if !value.trim().is_empty() && !secrets::has_reference(value) {
                    out.push(Inline {
                        kind,
                        server: s.name.clone(),
                        key: key.clone(),
                    });
                }
            }
        }
        for (kind, value) in [
            (InlineKind::McpToken, &self.mcp_token),
            (InlineKind::CookieKey, &self.cookie_key),
        ] {
            if is_inline(value) {
                out.push(Inline {
                    kind,
                    server: String::new(),
                    key: String::new(),
                });
            }
        }
        out
    }

    pub fn bind_addresses(&self) -> Vec<String> {
        let mut out = vec!["127.0.0.1".to_string()];
        let mesh = self
            .listen_ip
            .clone()
            .or_else(|| self.host().and_then(|m| m.mesh_ip.clone()));
        if let Some(ip) = mesh.filter(|ip| ip != "127.0.0.1") {
            out.push(ip);
        }
        out
    }

    pub fn host(&self) -> Option<&Machine> {
        self.machines.iter().find(|m| m.local)
    }

    pub fn remote_machines(&self) -> impl Iterator<Item = &Machine> {
        self.machines.iter().filter(|m| !m.local)
    }

    pub fn machine(&self, name: &str) -> Option<&Machine> {
        self.machines.iter().find(|m| m.name == name)
    }

    pub fn mesh_for(&self, m: &Machine) -> MeshProvider {
        m.mesh.unwrap_or(self.mesh)
    }

    pub fn workspaces_for<'a>(&'a self, m: &'a Machine) -> &'a [String] {
        m.workspaces.as_deref().unwrap_or(&self.workspaces)
    }

    // The workspace globs plus the projects added on this machine, which the scan takes as is.
    pub fn scan_paths(&self, m: &Machine) -> Vec<String> {
        let mut all = self.workspaces_for(m).to_vec();
        all.extend(
            self.projects
                .added
                .iter()
                .filter(|a| a.machine == m.name)
                .map(|a| a.path.clone()),
        );
        all
    }

    pub fn agents(&self) -> Vec<Agent> {
        agents::merged(&self.agents)
    }

    pub fn agent(&self, name: &str) -> Option<Agent> {
        self.agents().into_iter().find(|a| a.name == name)
    }

    // Only Claude Code's transcripts say what a session used.
    pub fn agent_reports_tokens(&self, name: &str) -> bool {
        let name = if name.is_empty() {
            self.default_agent()
        } else {
            name
        };
        self.agent(name)
            .is_some_and(|a| a.process_name() == "claude")
    }

    pub fn default_agent(&self) -> &str {
        self.default_agent.as_deref().unwrap_or("claude")
    }

    pub fn ticket_regex(&self) -> Option<Regex> {
        if self.ticket_pattern.is_empty() {
            return None;
        }
        RegexBuilder::new(&self.ticket_pattern)
            .case_insensitive(true)
            .build()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture() -> Config {
        Config::load(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/yardbell.yml"
        )))
        .unwrap()
    }

    fn load_str(yaml: &str) -> Result<Config, ConfigError> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        std::fs::write(&path, yaml).unwrap();
        Config::load(&path)
    }

    const BASE: &str = "machines:\n  - name: mini\n    local: true\n    root: /r\n";

    #[test]
    fn an_unknown_mode_names_the_two_words() {
        for mode in ["AI", "robot"] {
            let yaml = format!(
                "{BASE}projects:\n  added:\n    - machine: mini\n      path: /r/web\n      mode: {mode}\n"
            );
            let err = load_str(&yaml).unwrap_err().to_string();
            assert!(err.contains("`human`") && err.contains("`ai`"), "{err}");
        }
        let yaml = format!(
            "{BASE}projects:\n  added:\n    - machine: mini\n      path: /r/web\n      mode: ai\n"
        );
        assert_eq!(
            load_str(&yaml).unwrap().projects.added[0].mode,
            Some(crate::agent_mode::Mode::Ai)
        );
    }

    #[test]
    fn agent_mode_reads_and_writes_as_little_as_it_can() {
        use crate::agent_mode::Mode;
        let yaml = format!(
            "{BASE}agent_mode:\n  everywhere: ai\n  machines:\n    mini: human\n  linear_to: mini:/r/web\nprojects:\n  added:\n    - machine: mini\n      path: /r/web\n      mode: human\n"
        );
        let cfg = load_str(&yaml).unwrap();
        assert_eq!(cfg.agent_mode.everywhere, Mode::Ai);
        assert_eq!(cfg.agent_mode.machines.get("mini"), Some(&Mode::Human));
        assert_eq!(cfg.agent_mode.linear_to.as_deref(), Some("mini:/r/web"));
        assert_eq!(cfg.projects.added[0].mode, Some(Mode::Human));
        let written = serde_yaml::to_string(&cfg).unwrap();
        assert!(written.contains("everywhere: ai"), "{written}");
        assert!(written.contains("mode: human"), "{written}");

        let plain = load_str(BASE).unwrap();
        let written = serde_yaml::to_string(&plain).unwrap();
        assert!(!written.contains("agent_mode"), "{written}");

        let old = format!("{BASE}projects:\n  added:\n    - machine: mini\n      path: /r/web\n");
        let cfg = load_str(&old).unwrap();
        assert_eq!(cfg.projects.added[0].mode, None);
        assert!(!serde_yaml::to_string(&cfg).unwrap().contains("mode:"));
    }

    #[test]
    fn what_the_ai_takes_has_defaults_and_limits() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.agent_mode.takes, crate::agent_mode::Takes::default());
        assert_eq!(cfg.agent_mode.takes.states, ["Todo"]);
        assert_eq!(cfg.agent_mode.takes.at_once, 2);
        assert!(cfg.agent_mode.takes.in_state(" todo "));
        assert!(!cfg.agent_mode.takes.in_state("In Progress"));
        let saved = serde_yaml::to_string(&cfg.agent_mode).unwrap();
        assert!(!saved.contains("takes"), "{saved}");
        let long = "x".repeat(41);
        let many = ["\"s\""; 11].join(", ");
        for (yaml, says) in [
            (
                "agent_mode:\n  takes:\n    at_once: 7\n".to_string(),
                "at_once is 1 to 6",
            ),
            (
                "agent_mode:\n  takes:\n    at_once: 0\n".to_string(),
                "at_once is 1 to 6",
            ),
            (
                "agent_mode:\n  takes:\n    states: []\n".to_string(),
                "needs at least one status",
            ),
            (
                format!("agent_mode:\n  takes:\n    states: [\"{long}\"]\n"),
                "each status is 1 to 40 characters, at most 10",
            ),
            (
                "agent_mode:\n  takes:\n    states: [\" \"]\n".to_string(),
                "each status is 1 to 40 characters, at most 10",
            ),
            (
                format!("agent_mode:\n  takes:\n    states: [{many}]\n"),
                "each status is 1 to 40 characters, at most 10",
            ),
        ] {
            let err = load_str(&format!("{BASE}{yaml}")).unwrap_err().to_string();
            assert!(err.contains(says), "{err}");
        }
        let cfg = load_str(&format!(
            "{BASE}agent_mode:\n  takes:\n    states: [Todo, Ready]\n    filter:\n      teams: [COM]\n    at_once: 3\n"
        ))
        .unwrap();
        assert_eq!(cfg.agent_mode.takes.states, ["Todo", "Ready"]);
        assert_eq!(cfg.agent_mode.takes.filter.teams, ["COM"]);
        assert_eq!(cfg.agent_mode.takes.at_once, 3);
        let saved = serde_yaml::to_string(&cfg.agent_mode).unwrap();
        assert!(saved.contains("takes"), "{saved}");
    }

    #[test]
    fn agent_mode_names_only_known_machines_and_projects() {
        let yaml = format!("{BASE}agent_mode:\n  machines:\n    gone: ai\n");
        let err = load_str(&yaml).unwrap_err().to_string();
        assert!(err.contains("gone"), "{err}");
        let yaml = format!("{BASE}agent_mode:\n  linear_to: mini:/r/none\n");
        let err = load_str(&yaml).unwrap_err().to_string();
        assert!(err.contains("mini:/r/none"), "{err}");
    }

    #[test]
    fn loads_fixture() {
        let cfg = fixture();
        assert_eq!(cfg.machines.len(), 3);
        assert_eq!(cfg.machine("hp").unwrap().port_prefix, Some(1));
        assert_eq!(cfg.host().unwrap().name, "mini");
        let remotes: Vec<&str> = cfg.remote_machines().map(|m| m.name.as_str()).collect();
        assert_eq!(remotes, vec!["hp", "pro"]);
        assert_eq!(cfg.port, 4000);
        assert_eq!(cfg.host_terminal, HostTerminal::Iterm2);
    }

    #[test]
    fn defaults_apply() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.port, 4000);
        assert_eq!(cfg.poll_seconds, 5);
        assert_eq!(cfg.host_terminal, HostTerminal::None);
        assert!(cfg.ticket_regex().is_none());
    }

    #[test]
    fn expands_tilde() {
        let cfg = fixture();
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            cfg.machine("hp").unwrap().root_expanded(),
            Path::new(&home).join("code/acme")
        );
    }

    #[test]
    fn ssh_host_falls_back_to_name() {
        let cfg = load_str("machines:\n  - name: hp\n    port_prefix: 1\n    root: /r\n").unwrap();
        assert_eq!(cfg.machine("hp").unwrap().ssh_host(), "hp");
        assert_eq!(fixture().machine("pro").unwrap().ssh_host(), "mac_pro");
    }

    #[test]
    fn missing_file_error_shows_example() {
        let err = Config::load(Path::new("/nope/yardbell.yml")).unwrap_err();
        assert!(err.to_string().contains("machines:"), "{err}");
    }

    #[test]
    fn rejects_invalid() {
        let cases = [
            "machines:\n  - {name: a, local: true, root: /r}\n  - {name: b, local: true, root: /r}\n",
            "machines:\n  - {name: a, port_prefix: 1, root: /r}\n  - {name: b, port_prefix: 1, root: /r}\n",
            "machines:\n  - {name: a, port_prefix: 7, root: /r}\n",
            "machines:\n  - {name: a, port_prefix: 0, root: /r}\n",
            "machines:\n  - {name: a, root: /r}\n",
            "machines:\n  - {name: Hp!, local: true, root: /r}\n",
            "machines:\n  - {name: a, local: true, root: /r}\n  - {name: a, port_prefix: 1, root: /r}\n",
            "ticket_pattern: '('\nmachines:\n  - {name: a, local: true, root: /r}\n",
        ];
        for yaml in cases {
            assert!(load_str(yaml).is_err(), "accepted: {yaml}");
        }
    }

    #[test]
    fn agents_default_to_builtin_with_claude() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.default_agent(), "claude");
        assert_eq!(cfg.agents().len(), crate::agents::builtin().len());
        assert_eq!(cfg.agent("codex").unwrap().resume, "codex resume --last");
        assert!(cfg.agent("nope").is_none());
    }

    #[test]
    fn custom_agents_and_default() {
        let cfg = load_str(&format!(
            "default_agent: amp\nagents:\n  - {{name: amp, command: amp, resume: amp threads continue}}\n{BASE}"
        ))
        .unwrap();
        assert_eq!(cfg.default_agent(), "amp");
        assert_eq!(cfg.agent("amp").unwrap().command, "amp");
        let saved = serde_yaml::to_string(&load_str(BASE).unwrap()).unwrap();
        assert!(!saved.contains("agents"), "{saved}");
    }

    #[test]
    fn rejects_invalid_agents() {
        let cases = [
            "default_agent: nope\n",
            "agents:\n  - {name: Bad!, command: x, resume: x}\n",
            "agents:\n  - {name: a, command: '', resume: x}\n",
            "agents:\n  - {name: a, command: x, resume: ' '}\n",
            "agents:\n  - {name: a, command: x, resume: x, process: 'a b'}\n",
            "agents:\n  - {name: a, command: x, resume: x}\n  - {name: a, command: y, resume: y}\n",
        ];
        for head in cases {
            let yaml = format!("{head}{BASE}");
            assert!(load_str(&yaml).is_err(), "accepted: {yaml}");
        }
    }

    #[test]
    fn machine_workspaces_override() {
        let cfg = load_str(
            "workspaces: [app]\nmachines:\n  - {name: a, local: true, root: /r, workspaces: [src]}\n  - {name: b, port_prefix: 1, root: /r}\n",
        )
        .unwrap();
        assert_eq!(
            cfg.workspaces_for(cfg.machine("a").unwrap()),
            ["src".to_string()]
        );
        assert_eq!(
            cfg.workspaces_for(cfg.machine("b").unwrap()),
            ["app".to_string()]
        );
    }

    #[test]
    fn bind_addresses_use_host_mesh_ip_or_listen_ip() {
        assert_eq!(fixture().bind_addresses(), vec!["127.0.0.1", "100.64.0.10"]);
        let mut cfg = load_str("machines:\n  - {name: hp, port_prefix: 1, root: /r}\n").unwrap();
        assert_eq!(cfg.bind_addresses(), vec!["127.0.0.1"]);
        cfg.listen_ip = Some("100.64.0.99".into());
        assert_eq!(cfg.bind_addresses(), vec!["127.0.0.1", "100.64.0.99"]);
    }

    #[test]
    fn mesh_provider_defaults_and_overrides() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.mesh, MeshProvider::None);
        let cfg = load_str(
            "mesh: nordvpn\nmachines:\n  - {name: a, local: true, root: /r}\n  - {name: b, port_prefix: 1, root: /r, mesh: tailscale}\n",
        )
        .unwrap();
        assert_eq!(cfg.mesh, MeshProvider::Nordvpn);
        assert_eq!(
            cfg.mesh_for(cfg.machine("a").unwrap()),
            MeshProvider::Nordvpn
        );
        assert_eq!(
            cfg.mesh_for(cfg.machine("b").unwrap()),
            MeshProvider::Tailscale
        );
        assert!(
            load_str("mesh: wireguard-ish\nmachines:\n  - {name: a, local: true, root: /r}\n")
                .is_err()
        );
    }

    #[test]
    fn ticket_regex_case_insensitive() {
        let re = fixture().ticket_regex().unwrap();
        assert!(re.is_match("ENG-12-x"));
    }

    #[test]
    fn save_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let mut cfg = fixture();
        cfg.machines.push(Machine {
            name: "air".into(),
            ssh: Some("air".into()),
            mesh_ip: Some("100.1.1.1".into()),
            port_prefix: Some(3),
            root: "~/code/acme".into(),
            local: false,
            workspaces: None,
            mesh: None,
            recent: Vec::new(),
        });
        cfg.save(&path).unwrap();
        let back = Config::load(&path).unwrap();
        assert_eq!(back.machine("air").unwrap().port_prefix, Some(3));
        assert_eq!(back.machine("air").unwrap().root, "~/code/acme");
        assert!(!dir.path().join("yardbell.yml.tmp").exists());
    }

    #[test]
    fn save_refuses_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = fixture();
        cfg.machines[1].port_prefix = Some(9);
        assert!(cfg.save(&dir.path().join("yardbell.yml")).is_err());
    }

    #[test]
    fn save_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let cfg = fixture();
        cfg.save(&path).unwrap();
        let reader_path = path.clone();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader_stop = stop.clone();
        let reader = std::thread::spawn(move || {
            let mut reads = 0;
            while !reader_stop.load(std::sync::atomic::Ordering::Relaxed) {
                Config::load(&reader_path).expect("reader saw a broken file");
                reads += 1;
            }
            reads
        });
        for _ in 0..50 {
            cfg.save(&path).unwrap();
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(reader.join().unwrap() > 0);
    }

    #[test]
    fn phone_notifications_default_when_missing() {
        let p = fixture().phone_notifications;
        assert_eq!(p, PhoneNotifications::default());
        assert_eq!(p.wait_minutes, 2);
        assert!(p.agent_waiting && p.session_ended && p.machines && p.memory);
    }

    #[test]
    fn phone_notifications_from_the_ntfy_days_still_load() {
        let cfg = load_str(&format!(
            "{BASE}phone_notifications:\n  server: https://ntfy.sh\n  topic: abc\n  token: tk\n  wait_minutes: 5\n"
        ))
        .unwrap();
        let p = cfg.phone_notifications;
        assert_eq!(p.wait_minutes, 5);
        assert!(p.agent_waiting && p.session_ended && p.machines && p.memory);
    }

    #[test]
    fn phone_notifications_round_trip_and_default_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let mut cfg = fixture();
        cfg.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("phone_notifications"), "{text}");

        cfg.phone_notifications.wait_minutes = 0;
        cfg.phone_notifications.memory = false;
        cfg.save(&path).unwrap();
        assert_eq!(
            Config::load(&path).unwrap().phone_notifications,
            cfg.phone_notifications
        );
    }

    #[test]
    fn health_checks_default_quietly_and_a_partial_section_keeps_the_rest() {
        let cfg = fixture();
        assert_eq!(cfg.health_checks, HealthChecks::default());
        assert!(cfg.health_checks.run_queued);
        assert_eq!(cfg.health_checks.memory_short_minutes, 60);
        let some = load_str(&format!(
            "{BASE}health_checks:\n  run_queued: false\n  ci_pending_minutes: 30\n"
        ))
        .unwrap()
        .health_checks;
        assert!(!some.run_queued);
        assert_eq!(some.run_queued_minutes, 120);
        assert_eq!(some.ci_pending_minutes, 30);
        assert!(some.nudge, "a section from before it was there");
        assert_eq!(some.nudge_minutes, 20);
    }

    #[test]
    fn health_check_minutes_are_checked_and_defaults_are_not_written() {
        for minutes in [4, 10081] {
            match load_str(&format!(
                "{BASE}health_checks:\n  step_quiet_minutes: {minutes}\n"
            )) {
                Err(ConfigError::Invalid(got)) => assert_eq!(
                    got,
                    "health_checks.step_quiet_minutes must be from 5 to 10080"
                ),
                other => panic!("{other:?}"),
            }
        }
        for minutes in [5, 10080] {
            load_str(&format!(
                "{BASE}health_checks:\n  step_quiet_minutes: {minutes}\n"
            ))
            .unwrap();
        }
        let nudge = |minutes: u64| {
            load_str(&format!(
                "{BASE}health_checks:\n  nudge_minutes: {minutes}\n"
            ))
        };
        for minutes in [4, 241] {
            let got = nudge(minutes).err().map(|e| e.to_string());
            let want = "health_checks.nudge_minutes must be from 5 to 240";
            assert!(got.as_ref().is_some_and(|e| e.contains(want)), "{got:?}");
        }
        assert_eq!(nudge(240).unwrap().health_checks.nudge_minutes, 240);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("y.yml");
        let mut cfg = fixture();
        cfg.save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("health_checks"));
        cfg.health_checks.ci_pending = false;
        cfg.save(&path).unwrap();
        assert_eq!(
            Config::load(&path).unwrap().health_checks,
            cfg.health_checks
        );
    }

    #[test]
    fn the_log_is_kept_forever_unless_set_to_3_6_or_12_months() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.activity_log.keep_months, None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        cfg.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("activity_log"), "{saved}");
        let kept_for =
            |months: u32| load_str(&format!("{BASE}activity_log:\n  keep_months: {months}\n"));
        for months in [3, 6, 12] {
            let kept = ActivityLog {
                keep_months: Some(months),
                ..ActivityLog::default()
            };
            assert_eq!(kept_for(months).unwrap().activity_log, kept);
        }
        match kept_for(5) {
            Err(ConfigError::Invalid(got)) => assert_eq!(
                got,
                "activity_log.keep_months must be 3, 6 or 12, or left out to keep the log forever"
            ),
            other => panic!("5 months was not refused: {other:?}"),
        }
    }

    #[test]
    fn phone_notifications_wait_is_checked() {
        let refused = load_str(&format!("{BASE}phone_notifications:\n  wait_minutes: 61\n"));
        match refused {
            Err(ConfigError::Invalid(got)) => {
                assert_eq!(got, "phone_notifications.wait_minutes must be from 0 to 60")
            }
            other => panic!("61 minutes was not refused: {other:?}"),
        }
        for minutes in [0, 60] {
            let yaml = format!("{BASE}phone_notifications:\n  wait_minutes: {minutes}\n");
            assert!(load_str(&yaml).is_ok(), "refused: {minutes}");
        }
    }

    #[test]
    fn pull_requests_default_on_and_poll_is_checked() {
        let cfg = load_str(BASE).unwrap();
        assert!(cfg.pull_requests.enabled && cfg.pull_requests.cards);
        assert_eq!(cfg.pull_requests.poll_seconds, 120);
        let off = load_str(&format!("{BASE}pull_requests:\n  cards: false\n")).unwrap();
        assert!(off.pull_requests.enabled && !off.pull_requests.cards);
        assert_eq!(cfg.pull_requests.review_sessions, ReviewSessions::Off);
        let auto = load_str(&format!("{BASE}pull_requests:\n  review_sessions: auto\n")).unwrap();
        assert_eq!(auto.pull_requests.review_sessions, ReviewSessions::Auto);
        match load_str(&format!("{BASE}pull_requests:\n  poll_seconds: 5\n")) {
            Err(ConfigError::Invalid(got)) => {
                assert_eq!(got, "pull_requests.poll_seconds must be at least 30")
            }
            other => panic!("5 seconds was not refused: {other:?}"),
        }
    }

    #[test]
    fn ended_runs_on_now_are_those_with_a_report_unless_set() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.pipelines.ended_on_now, EndedOnNow::Report);
        let written = serde_yaml::to_string(&cfg.pipelines).unwrap();
        assert!(!written.contains("ended_on_now"), "{written}");
        let every = load_str(&format!("{BASE}pipelines:\n  ended_on_now: every\n")).unwrap();
        assert_eq!(every.pipelines.ended_on_now, EndedOnNow::Every);
        assert!(!every.pipelines.is_default());
        let wrong = load_str(&format!("{BASE}pipelines:\n  ended_on_now: always\n")).unwrap_err();
        let wrong = format!("{wrong:#}");
        assert!(
            wrong.contains("report") && wrong.contains("every") && wrong.contains("none"),
            "{wrong}"
        );
    }

    #[test]
    fn tap_merges_up_to_is_low_unless_set() {
        use crate::pulls::risk::Level;
        let cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.pull_requests.tap_merges_up_to, Level::Low);
        let written = serde_yaml::to_string(&cfg.pull_requests).unwrap();
        assert!(!written.contains("tap_merges_up_to"), "{written}");
        let own = load_str(&format!("{BASE}pull_requests:\n  tap_merges_up_to: high\n")).unwrap();
        assert_eq!(own.pull_requests.tap_merges_up_to, Level::High);
        assert!(!own.pull_requests.is_default());
    }

    #[test]
    fn pull_request_risk_rules_default_and_are_checked() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(
            cfg.pull_requests.risk,
            crate::pulls::risk::RiskRules::default()
        );
        assert!(!cfg.pull_requests.auto_merge_low);
        assert!(cfg.pull_requests.is_default());
        let own = load_str(&format!(
            "{BASE}pull_requests:\n  auto_merge_low: true\n  risk:\n    big_lines: 300\n    high:\n      - reason: payments\n        patterns: [\"lib/pay/*\"]\n"
        ))
        .unwrap();
        assert!(own.pull_requests.auto_merge_low);
        assert_eq!(own.pull_requests.risk.big_lines, 300);
        assert_eq!(own.pull_requests.risk.high.len(), 1);
        for (yaml, why) in [
            (
                "    big_lines: 0\n",
                "pull_requests.risk.big_lines must be at least 1",
            ),
            (
                "    high:\n      - reason: \"\"\n        patterns: [\"x\"]\n",
                "pull_requests.risk.high rule 1 needs a reason",
            ),
            (
                "    high:\n      - reason: payments\n        patterns: []\n",
                "pull_requests.risk.high rule 1 (payments) needs at least one pattern",
            ),
            (
                "    high:\n      - reason: payments\n        patterns: [\" \"]\n",
                "pull_requests.risk.high rule 1 (payments) has an empty pattern",
            ),
        ] {
            match load_str(&format!("{BASE}pull_requests:\n  risk:\n{yaml}")) {
                Err(ConfigError::Invalid(got)) => assert_eq!(got, why),
                other => panic!("{yaml} was not refused: {other:?}"),
            }
        }
    }

    #[test]
    fn pipelines_settings_defaults_and_ranges() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!((cfg.pipelines.per_machine, cfg.pipelines.minutes), (2, 120));
        assert_eq!(cfg.pipelines.token_limit, 0);
        assert!(cfg.pipelines.is_default());
        let limited = load_str(&format!("{BASE}pipelines:\n  token_limit: 5000\n")).unwrap();
        assert_eq!(limited.pipelines.token_limit, 5000);
        match load_str(&format!("{BASE}pipelines:\n  token_limit: 5\n")) {
            Err(ConfigError::Invalid(got)) => assert!(got.contains("token_limit"), "{got}"),
            other => panic!("5 tokens was not refused: {other:?}"),
        }
        let notes = load_str(&format!(
            "{BASE}pipelines:\n  qa_notes:\n    acme/web: Run bin/rspec\n"
        ))
        .unwrap();
        assert_eq!(notes.pipelines.qa_notes["acme/web"], "Run bin/rspec");
        for (line, says) in [
            (
                "per_machine: 0",
                "pipelines.per_machine must be from 1 to 6",
            ),
            (
                "memory_limit: 40",
                "pipelines.memory_limit must be 0 (off) or from 50 to 99",
            ),
            (
                "memory_limit: 100",
                "pipelines.memory_limit must be 0 (off) or from 50 to 99",
            ),
            (
                "usage_limit: 5",
                "pipelines.usage_limit must be 0 (off) or from 10 to 100",
            ),
            (
                "usage_limit: 101",
                "pipelines.usage_limit must be 0 (off) or from 10 to 100",
            ),
            ("minutes: 5", "pipelines.minutes must be from 10 to 1440"),
        ] {
            let err = load_str(&format!("{BASE}pipelines:\n  {line}\n"))
                .unwrap_err()
                .to_string();
            assert!(err.contains(says), "{line}: {err}");
        }
    }

    #[test]
    fn a_config_without_connectors_does_not_write_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        fixture().save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("connectors"));
    }

    #[test]
    fn gitlab_hosts_load_and_name_their_api() {
        let cfg = load_str(&format!(
            "{BASE}pull_requests:\n  gitlab:\n    - {{host: git.commslayer.com, token: '${{secret:gitlab}}'}}\n    - {{host: gl.example.com, url: 'https://gl.example.com:8443/', token: abc}}\n"
        ))
        .unwrap();
        let hosts = &cfg.pull_requests.gitlab;
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].token, "${secret:gitlab}");
        assert_eq!(hosts[0].api(), "https://git.commslayer.com/api/v4");
        assert_eq!(hosts[1].api(), "https://gl.example.com:8443/api/v4");
    }

    #[test]
    fn gitlab_hosts_are_checked() {
        let cases = [
            ("{token: x}", "pull_requests.gitlab entry 1 needs a host"),
            (
                "{host: 'https://x/y', token: x}",
                "pull_requests.gitlab host \"https://x/y\" must be a host name only, like git.example.com",
            ),
            (
                "{host: Git.Example.com, token: x}\n    - {host: git.example.com, token: y}",
                "pull_requests.gitlab lists git.example.com twice",
            ),
            ("{host: git.example.com}", "pull_requests.gitlab git.example.com needs a token"),
            (
                "{host: git.example.com, url: 'ftp://x', token: x}",
                "pull_requests.gitlab git.example.com: url must start with https:// or http:// and have no path",
            ),
            (
                "{host: git.example.com, url: 'https://x/path', token: x}",
                "pull_requests.gitlab git.example.com: url must start with https:// or http:// and have no path",
            ),
        ];
        for (entry, message) in cases {
            match load_str(&format!("{BASE}pull_requests:\n  gitlab:\n    - {entry}\n")) {
                Err(ConfigError::Invalid(got)) => assert_eq!(got, message, "{entry}"),
                other => panic!("{entry} was not refused: {other:?}"),
            }
        }
    }

    #[test]
    fn an_empty_gitlab_list_is_not_written() {
        assert!(PullRequests::default().is_default());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let mut cfg = fixture();
        cfg.pull_requests.cards = false;
        cfg.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("cards: false"), "{text}");
        assert!(!text.contains("gitlab"), "{text}");
        assert!(!text.contains("review_sessions"), "{text}");
    }

    #[test]
    fn the_team_for_new_tickets_is_kept_and_an_old_file_has_none() {
        let mut cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.linear.team, None);
        assert!(!serde_yaml::to_string(&cfg).unwrap().contains("linear"));
        cfg.linear.team = Some(LinearTeam {
            id: "t-1".into(),
            name: "Commslayer".into(),
        });
        let saved = serde_yaml::to_string(&cfg).unwrap();
        assert_eq!(load_str(&saved).unwrap().linear, cfg.linear, "{saved}");
    }

    #[test]
    fn deploy_steps_settings_are_on_and_not_written_by_default() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(
            cfg.deploy_steps,
            DeploySteps {
                ask_agents: true,
                suggest: true,
                migrations: true
            }
        );
        assert!(cfg.deploy_steps.is_default());
        assert!(cfg.phone_notifications.deploy_steps);
        let saved = serde_yaml::to_string(&cfg).unwrap();
        assert!(!saved.contains("deploy_steps"), "{saved}");

        let some = load_str(&format!("{BASE}deploy_steps:\n  suggest: false\n")).unwrap();
        assert_eq!(
            some.deploy_steps,
            DeploySteps {
                ask_agents: true,
                suggest: false,
                migrations: true
            }
        );
        let saved = serde_yaml::to_string(&some).unwrap();
        assert!(
            saved.contains("deploy_steps:\n  suggest: false\n"),
            "{saved}"
        );
        assert!(!saved.contains("ask_agents"), "{saved}");
        assert!(!saved.contains("migrations"), "{saved}");

        let off = load_str(&format!("{BASE}deploy_steps:\n  migrations: false\n")).unwrap();
        assert!(!off.deploy_steps.migrations);
        assert!(off.deploy_steps.suggest);
        let saved = serde_yaml::to_string(&off).unwrap();
        assert!(
            saved.contains("deploy_steps:\n  migrations: false\n"),
            "{saved}"
        );
    }

    #[test]
    fn linear_tickets_stay_until_it_is_turned_on_and_defaults_are_left_out() {
        let mut cfg = load_str(BASE).unwrap();
        let names = [Moment::Started, Moment::Review, Moment::Merged]
            .map(|m| cfg.linear.state_for(m).to_string());
        assert!(!cfg.linear.move_tickets);
        assert_eq!(
            names,
            ["In Progress", "Ready for Review", "Ready for deploy"]
        );
        cfg.linear.move_tickets = true;
        cfg.linear.review = String::new();
        let saved = serde_yaml::to_string(&cfg).unwrap();
        let only = "linear:\n  move_tickets: true\n  review: ''\n";
        assert!(saved.contains(only), "{saved}");
        assert_eq!(load_str(&saved).unwrap().linear, cfg.linear);
        cfg.linear.merged = "x".repeat(101);
        let refused = cfg.validate().unwrap_err().to_string();
        assert!(refused.contains("up to 100 characters"), "{refused}");
    }

    #[test]
    fn ticket_safety_holds_by_default_and_keeps_its_domains() {
        let cfg = load_str(BASE).unwrap();
        assert!(cfg.pipelines.hold_outside);
        assert!(cfg.pipelines.team_domains.is_empty());
        assert!(cfg.pipelines.is_default());
        let set = load_str(&format!(
            "{BASE}pipelines:\n  hold_outside: false\n  team_domains: [acme.com, acme.io]\n"
        ))
        .unwrap();
        assert!(!set.pipelines.hold_outside);
        assert_eq!(set.pipelines.team_domains, vec!["acme.com", "acme.io"]);
        let saved = serde_yaml::to_string(&set).unwrap();
        assert_eq!(load_str(&saved).unwrap().pipelines, set.pipelines);
        let err = load_str(&format!("{BASE}pipelines:\n  team_domains: [acme]\n"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("pipelines.team_domains: acme is not an email domain like acme.com"),
            "{err}"
        );
    }

    #[test]
    fn the_memory_limit_is_off_unless_set_and_a_set_value_is_kept() {
        assert_eq!(load_str(BASE).unwrap().pipelines.memory_limit, 0);
        let section = |body: &str| format!("{BASE}pipelines:\n  {body}\n");
        let no_limit = load_str(&section("per_machine: 3")).unwrap();
        assert_eq!(no_limit.pipelines.memory_limit, 0);
        for limit in [50, 85, 90, 99] {
            let cfg = load_str(&section(&format!("memory_limit: {limit}"))).unwrap();
            assert_eq!(cfg.pipelines.memory_limit, limit);
            let saved = serde_yaml::to_string(&cfg).unwrap();
            assert_eq!(load_str(&saved).unwrap().pipelines.memory_limit, limit);
        }
    }

    #[test]
    fn plan_limits_hold_from_90_percent_and_a_default_is_not_written() {
        let cfg = load_str(BASE).unwrap();
        assert_eq!(
            (cfg.pipelines.usage_limit, cfg.pipelines.overflow),
            (90, false)
        );
        let section = |body: &str| load_str(&format!("{BASE}pipelines:\n{body}")).unwrap();
        let old = section("  per_machine: 3\n");
        assert_eq!(old.pipelines.usage_limit, 90, "an old file holds as well");
        let saved = serde_yaml::to_string(&old).unwrap();
        assert!(!saved.contains("usage_limit"), "{saved}");
        assert!(!saved.contains("overflow"), "{saved}");
        for limit in [0, 10, 75, 100] {
            let set = section(&format!("  usage_limit: {limit}\n  overflow: true\n"));
            assert_eq!(set.pipelines.usage_limit, limit);
            let saved = serde_yaml::to_string(&set).unwrap();
            assert_eq!(load_str(&saved).unwrap().pipelines, set.pipelines);
        }
    }

    #[test]
    fn mcp_servers_build_a_config_per_machine() {
        let yaml = "mcp_servers:\n  - name: github\n    command: npx -y @modelcontextprotocol/server-github\n    env: {GITHUB_TOKEN: t}\n  - name: linear\n    url: https://mcp.linear.app/mcp\n    headers: {Authorization: Bearer x}\n    machines: [mini]\nmachines:\n  - {name: hp, local: true, root: /r}\n  - {name: mini, port_prefix: 1, root: /r}\n";
        let cfg = load_str(yaml).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let none_set = Secrets::for_config(&dir.path().join("yardbell.yml")).unwrap();
        let config = |m: &str| cfg.mcp_config_for(m, &none_set).unwrap().unwrap();
        let hp: serde_json::Value = serde_json::from_str(&config("hp")).unwrap();
        assert_eq!(
            hp,
            serde_json::json!({ "mcpServers": { "github": {
                "command": "npx",
                "args": ["-y", "@modelcontextprotocol/server-github"],
                "env": { "GITHUB_TOKEN": "t" },
            }}})
        );
        let mini: serde_json::Value = serde_json::from_str(&config("mini")).unwrap();
        assert_eq!(
            mini["mcpServers"]["linear"],
            serde_json::json!({ "type": "http", "url": "https://mcp.linear.app/mcp", "headers": { "Authorization": "Bearer x" } })
        );
        let none = load_str("machines:\n  - {name: hp, local: true, root: /r}\n").unwrap();
        assert_eq!(none.mcp_config_for("hp", &none_set), Ok(None));
    }

    const WITH_REFS: &str = "mcp_servers:\n  - name: linear\n    url: https://mcp.linear.app/mcp\n    headers: {Authorization: 'Bearer ${secret:linear}'}\n  - name: github\n    command: npx gh-mcp\n    env: {GITHUB_TOKEN: '${secret:gh}', LOG: debug}\nmachines:\n  - {name: hp, local: true, root: /r}\n";

    #[test]
    fn secret_references_resolve_only_in_the_session_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        std::fs::write(&path, WITH_REFS).unwrap();
        let cfg = Config::load(&path).unwrap();
        let mut secrets = Secrets::for_config(&path).unwrap();
        let now = chrono::Utc::now();
        secrets.set("linear", "lin_api_SECRET", now).unwrap();
        secrets.set("gh", "ghp_SECRET", now).unwrap();
        let built: serde_json::Value =
            serde_json::from_str(&cfg.mcp_config_for("hp", &secrets).unwrap().unwrap()).unwrap();
        assert_eq!(
            built["mcpServers"]["linear"]["headers"]["Authorization"],
            "Bearer lin_api_SECRET"
        );
        assert_eq!(
            built["mcpServers"]["github"]["env"]["GITHUB_TOKEN"],
            "ghp_SECRET"
        );
        assert_eq!(built["mcpServers"]["github"]["env"]["LOG"], "debug");
        cfg.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("${secret:linear}"), "{saved}");
        assert!(!saved.contains("SECRET"), "{saved}");
        assert!(!format!("{cfg:?}").contains("lin_api_SECRET"));
        assert_eq!(cfg.inline_values().len(), 1, "only LOG is written inline");
    }

    #[test]
    fn a_missing_secret_is_named_without_any_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        std::fs::write(&path, WITH_REFS).unwrap();
        let cfg = Config::load(&path).unwrap();
        let mut secrets = Secrets::for_config(&path).unwrap();
        secrets
            .set("linear", "lin_api_SECRET", chrono::Utc::now())
            .unwrap();
        let err = cfg.mcp_config_for("hp", &secrets).unwrap_err();
        assert_eq!(
            err,
            "MCP server github needs the secret gh, which is not set. Set it under MCP servers in Settings"
        );
    }

    #[test]
    fn malformed_secret_references_are_refused_on_load() {
        let cases = [
            ("{name: a, url: 'https://y', headers: {Authorization: 'Bearer ${secret:x'}}", "MCP server \"a\" header Authorization: a ${secret: reference is not closed with }"),
            ("{name: a, command: x, env: {T: '${secret:a b}'}}", "MCP server \"a\" T: in a ${secret:...} reference, secret name \"a b\" must be 1 to 64 letters, digits, - and _"),
        ];
        for (server, message) in cases {
            match load_str(&format!("mcp_servers:\n  - {server}\n{BASE}")) {
                Err(ConfigError::Invalid(got)) => assert_eq!(got, message, "{server}"),
                other => panic!("{server}: {other:?}"),
            }
        }
    }

    #[test]
    fn own_secrets_resolve_from_a_reference_or_stay_inline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let mut secrets = Secrets::for_config(&path).unwrap();
        secrets
            .set(secrets::MCP_TOKEN, "yb_FROMFILE", chrono::Utc::now())
            .unwrap();
        let mut cfg = load_str(BASE).unwrap();
        assert_eq!(cfg.mcp_token(&secrets), Ok(None));
        cfg.mcp_token = Some("yb_inline".into());
        assert_eq!(cfg.mcp_token(&secrets), Ok(Some("yb_inline".into())));
        cfg.mcp_token = Some(secrets::reference(secrets::MCP_TOKEN));
        assert_eq!(cfg.mcp_token(&secrets), Ok(Some("yb_FROMFILE".into())));
        cfg.cookie_key = Some(secrets::reference(secrets::COOKIE_KEY));
        let err = cfg.cookie_key(&secrets).unwrap_err();
        assert!(
            err.contains("the secret yardbell-cookie-key is not set"),
            "{err}"
        );
    }

    #[test]
    fn dispatch_settings_are_validated() {
        let ok = load_str(&format!(
            "dispatch:\n  instructions: Frontend work goes to codex.\n  agent: codex\n  model: haiku\n{BASE}"
        ))
        .unwrap();
        assert_eq!(ok.dispatch.agent, "codex");
        assert_eq!(
            ok.dispatch.approval,
            Approval::Prompt,
            "asking is the default"
        );
        assert_eq!(
            load_str(BASE).unwrap().dispatch,
            DispatchSettings::default()
        );
        for (value, approval) in [
            ("ask", Approval::Prompt),
            ("auto", Approval::Allow),
            ("prompt", Approval::Prompt),
            ("allow", Approval::Allow),
            ("deny", Approval::Deny),
        ] {
            let cfg = load_str(&format!("dispatch:\n  approval: {value}\n{BASE}")).unwrap();
            assert_eq!(cfg.dispatch.approval, approval, "{value}");
            assert!(cfg.dispatch.rules.is_empty());
        }
        assert!(load_str(&format!("dispatch:\n  approval: maybe\n{BASE}")).is_err());
        let cases = [
            ("agent: nope", "dispatch.agent \"nope\" is not a built-in agent or one listed under agents"),
            ("model: gpt-9", "dispatch.model must be one of sonnet, opus, haiku, or empty for Claude Code's default"),
            ("codex_model: 'gpt 6; rm -rf'", "dispatch.codex_model \"gpt 6; rm -rf\" is not a Codex model name like gpt-6.1-sol: up to 64 letters, digits, dots, dashes and underscores, or empty for Codex's default"),
            ("codex_model: -m", "dispatch.codex_model \"-m\" is not a Codex model name like gpt-6.1-sol: up to 64 letters, digits, dots, dashes and underscores, or empty for Codex's default"),
        ];
        for (setting, message) in cases {
            match load_str(&format!("dispatch:\n  {setting}\n{BASE}")) {
                Err(ConfigError::Invalid(got)) => assert_eq!(got, message, "{setting}"),
                other => panic!("{setting}: {other:?}"),
            }
        }
        let long = format!("dispatch:\n  instructions: {}\n{BASE}", "a".repeat(4001));
        assert!(load_str(&long).is_err());
    }

    #[test]
    fn voice_settings_are_checked_and_round_trip() {
        assert_eq!(load_str(BASE).unwrap().voice, VoiceSettings::default());
        let local = load_str(&format!(
            "voice:\n  input: local\n  whisper_model: ~/models/ggml-base.en.bin\n{BASE}"
        ))
        .unwrap();
        assert_eq!(local.voice.input, VoiceInput::Local);
        let saved = serde_yaml::to_string(&local).unwrap();
        assert!(saved.contains("whisper_model"), "{saved}");
        let bare = load_str(&format!("voice:\n  input: local\n{BASE}")).unwrap();
        assert_eq!(
            bare.voice.input,
            VoiceInput::Local,
            "the model has a default"
        );
        assert!(load_str(&format!(
            "voice:\n  input: local\n  whisper_model: so wrong\n{BASE}"
        ))
        .unwrap_err()
        .to_string()
        .contains("so wrong"));
        let api = load_str(&format!(
            "voice:\n  input: api\n  api_key: ${{secret:openai}}\n{BASE}"
        ))
        .unwrap();
        assert_eq!(api.voice.input, VoiceInput::Api);
        // A raw key never lands in yardbell.yml, which is backed up on every settings change.
        for key in ["sk-raw-key", "Bearer ${secret:openai}", ""] {
            let err = load_str(&format!("voice:\n  input: api\n  api_key: '{key}'\n{BASE}"))
                .unwrap_err()
                .to_string();
            assert!(err.contains("${secret:"), "{key}: {err}");
        }
        assert!(load_str(&format!(
            "voice:\n  input: api\n  api_key: ${{secret:x}}\n  api_url: http://stt.lan/v1\n{BASE}"
        ))
        .unwrap_err()
        .to_string()
        .contains("https://"));
        assert!(load_str(&format!(
            "voice:\n  input: api\n  api_key: ${{secret:x}}\n  api_url: http://127.0.0.1:9000/v1/audio/transcriptions\n{BASE}"
        ))
        .is_ok());
    }

    #[test]
    fn gemini_and_opencode_keep_models_of_their_own() {
        let with = |text: &str| load_str(&format!("dispatch:\n{text}{BASE}"));
        let cfg = with(
            "  runs_on: opencode\n  codex_model: gpt-6.1-sol\n  gemini_model: gemini-2.5-pro\n  opencode_model: openrouter/qwen/qwen3:free\n",
        )
        .unwrap();
        assert_eq!(cfg.dispatch.runs_on, RunsOn::Opencode);
        for (runs_on, model) in [
            (RunsOn::Claude, ""),
            (RunsOn::Codex, "gpt-6.1-sol"),
            (RunsOn::Gemini, "gemini-2.5-pro"),
            (RunsOn::Opencode, "openrouter/qwen/qwen3:free"),
        ] {
            assert_eq!(cfg.dispatch.model_for(runs_on), model);
        }
        for bad in [
            "gemini_model: --yolo",
            "opencode_model: sonnet",
            "opencode_model: --share/x",
            "opencode_model: 'a/b c'",
        ] {
            let field = bad.split(':').next().unwrap();
            let err = with(&format!("  {bad}\n")).unwrap_err().to_string();
            assert!(err.contains(&format!("dispatch.{field}")), "{err}");
        }
    }

    #[test]
    fn an_agent_turned_on_is_off_again_once_its_command_is_another() {
        let mine = "agents:\n  - {name: mine, command: mine, resume: mine, acp: mine --acp}\n";
        let on = |text: &str| {
            let turned_on = "dispatch:\n  runs_on: mine\n  turned_on:\n    mine: mine --acp\n    gone: x\n    qwen: qwen\n    claude: claude\n";
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("yardbell.yml");
            std::fs::write(&path, format!("{text}{turned_on}{BASE}")).unwrap();
            Config::load(&path).unwrap().dispatch
        };
        let kept = on(mine);
        assert_eq!(kept.runs_on.name(), "mine");
        assert!(!kept.runs_on.confirmed());
        assert_eq!(
            kept.turned_on.into_iter().collect::<Vec<_>>(),
            [("mine".to_string(), "mine --acp".to_string())]
        );
        assert!(on(&mine.replace("mine --acp", "mine --other"))
            .turned_on
            .is_empty());
        let removed = on("");
        assert_eq!(
            removed.runs_on.name(),
            "mine",
            "a removed agent does not break the settings"
        );
        assert!(removed.turned_on.is_empty());
        for bad in ["''", "'mine | sh'", "\"mine 'x y'\""] {
            let text = mine.replace("acp: mine --acp", &format!("acp: {bad}"));
            let err = load_str(&format!("{text}{BASE}")).unwrap_err().to_string();
            assert!(err.contains("ACP start command"), "{bad}: {err}");
        }
    }

    #[test]
    fn dispatch_can_run_on_codex_with_its_own_model() {
        let cfg = load_str(&format!(
            "dispatch:\n  runs_on: codex\n  model: haiku\n  codex_model: gpt-6.1-sol\n{BASE}"
        ))
        .unwrap();
        assert_eq!(cfg.dispatch.runs_on, RunsOn::Codex);
        assert_eq!(cfg.dispatch.model, "haiku", "the Claude model is kept");
        assert_eq!(cfg.dispatch.codex_model, "gpt-6.1-sol");
        assert_eq!(load_str(BASE).unwrap().dispatch.runs_on, RunsOn::Claude);
        match load_str(&format!("dispatch:\n  runs_on: Not A Name\n{BASE}")) {
            Err(ConfigError::Parse { source, .. }) => {
                let text = source.to_string();
                assert!(
                    text.contains("\"Not A Name\" is not the name of an agent"),
                    "{text}"
                );
            }
            other => panic!("{other:?}"),
        }

        let defaults = serde_yaml::to_string(&DispatchSettings {
            runs_on: RunsOn::Claude,
            instructions: "x".into(),
            ..DispatchSettings::default()
        })
        .unwrap();
        assert_eq!(
            defaults, "instructions: x\n",
            "the defaults are not written, so 0.7.5 reads the file"
        );
        let codex = serde_yaml::to_string(&cfg.dispatch).unwrap();
        assert_eq!(
            codex,
            "runs_on: codex\nmodel: haiku\ncodex_model: gpt-6.1-sol\n"
        );
    }

    #[test]
    fn a_config_without_rules_saves_as_0_7_0_wrote_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        for (approval, written) in [
            (Approval::Prompt, None),
            (Approval::Allow, Some("auto")),
            (Approval::Deny, Some("deny")),
        ] {
            let mut cfg = fixture();
            cfg.dispatch.model = "haiku".into();
            cfg.dispatch.approval = approval;
            cfg.save(&path).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            let expected = match written {
                Some(name) => format!("dispatch:\n  model: haiku\n  approval: {name}\n"),
                None => "dispatch:\n  model: haiku\n".to_string(),
            };
            assert!(text.contains(&expected), "{approval:?}: {text}");
            assert!(!text.contains("rules"), "{text}");
            assert_eq!(Config::load(&path).unwrap().dispatch.approval, approval);
        }
        let ask = serde_yaml::to_string(&DispatchSettings {
            approval: Approval::Prompt,
            instructions: "x".into(),
            ..DispatchSettings::default()
        })
        .unwrap();
        assert_eq!(
            ask, "instructions: x\n",
            "asking is the default and not written"
        );
    }

    #[test]
    fn an_older_file_without_ai_rules_gets_every_rule_on_and_saves_without_them() {
        let cfg = load_str(BASE).unwrap();
        assert!(cfg.ai_rules.is_default());
        for rule in crate::ai::rules::BUILT_IN {
            assert!(cfg.ai_rules.is_on(rule.key), "{}", rule.key);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        cfg.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("ai_rules"), "{text}");
    }

    #[test]
    fn ai_rules_load_save_and_are_checked() {
        let yaml = format!(
            "{BASE}ai_rules:\n  idle: false\n  added:\n    - {{action: remove_worktree, machine: mini, approval: deny}}\n"
        );
        let cfg = load_str(&yaml).unwrap();
        assert!(!cfg.ai_rules.idle);
        assert!(cfg.ai_rules.own_only);
        assert_eq!(cfg.ai_rules.added[0].machine, "mini");
        assert!(cfg.ai_rules.added[0].on);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        cfg.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap().ai_rules, cfg.ai_rules);
        let elsewhere = format!(
            "{BASE}ai_rules:\n  added:\n    - {{action: stop_session, machine: hp, approval: deny}}\n"
        );
        let err = load_str(&elsewhere).unwrap_err().to_string();
        assert!(err.contains("AI rule 1: there is no machine hp"), "{err}");
    }

    #[test]
    fn dispatch_rules_load_save_and_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let yaml = format!(
            "dispatch:\n  approval: auto\n  rules:\n    - {{action: stop_session, approval: deny}}\n    - {{action: start_session, machine: mini, folder: 'acme/*', approval: ask}}\n{BASE}"
        );
        std::fs::write(&path, yaml).unwrap();
        let cfg = Config::load(&path).unwrap();
        let rules = &cfg.dispatch.rules;
        assert_eq!(cfg.dispatch.approval, Approval::Allow);
        assert_eq!(
            (rules[0].action.as_str(), rules[0].machine.as_str()),
            ("stop_session", "any")
        );
        assert_eq!(
            (rules[1].folder.as_str(), rules[1].approval),
            ("acme/*", Approval::Prompt)
        );
        cfg.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("  approval: auto\n") && text.contains("    approval: prompt\n"),
            "{text}"
        );
        assert_eq!(Config::load(&path).unwrap().dispatch, cfg.dispatch);

        let cases = [
            (
                "{action: start_session, machine: hp, approval: deny}",
                "dispatch rule 1: machine \"hp\" is not in Yardbell",
            ),
            (
                "{approval: deny}",
                "dispatch rule 1 matches every step, set dispatch.approval to deny instead",
            ),
        ];
        for (rule, message) in cases {
            match load_str(&format!("dispatch:\n  rules:\n    - {rule}\n{BASE}")) {
                Err(ConfigError::Invalid(got)) => assert_eq!(got, message, "{rule}"),
                other => panic!("{rule}: {other:?}"),
            }
        }
        for rule in [
            "{action: stop_session}",
            "{action: stop_session, approval: never}",
            "{action: stop_session, machines: [mini], approval: deny}",
        ] {
            let yaml = format!("dispatch:\n  rules:\n    - {rule}\n{BASE}");
            assert!(
                matches!(load_str(&yaml), Err(ConfigError::Parse { .. })),
                "accepted: {rule}"
            );
        }
    }

    #[test]
    fn mcp_servers_are_validated() {
        let cases = [
            (
                "{name: a}",
                "MCP server \"a\" needs either a command or a URL",
            ),
            (
                "{name: a, command: x, url: 'https://y'}",
                "MCP server \"a\" needs either a command or a URL",
            ),
            (
                "{name: a, url: 'ftp://y'}",
                "MCP server \"a\" URL must start with http:// or https://",
            ),
            (
                "{name: 'a b', command: x}",
                "MCP server name \"a b\" must use only letters, digits, - and _",
            ),
            (
                "{name: a, command: x, machines: [nope]}",
                "MCP server \"a\" lists machine \"nope\", which is not in Yardbell",
            ),
            (
                "{name: a, command: x, env: {'1X': y}}",
                "MCP server \"a\" has an invalid name \"1X\"",
            ),
            (
                "{name: a, url: 'https://y', headers: {'a b': y}}",
                "MCP server \"a\" has an invalid name \"a b\"",
            ),
        ];
        for (server, message) in cases {
            let yaml = format!("mcp_servers:\n  - {server}\n{BASE}");
            match load_str(&yaml) {
                Err(ConfigError::Invalid(got)) => assert_eq!(got, message, "{server}"),
                other => panic!("{server}: {other:?}"),
            }
        }
    }
}
