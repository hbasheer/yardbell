use crate::agents::Agent;
use crate::config::Machine;
use crate::detect::ScreenState;
use crate::shell::quote;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SCRIPT: &str = include_str!("snapshot.sh");

#[derive(Debug, thiserror::Error)]
#[error("bad snapshot: {0}")]
pub struct SnapshotError(String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Port {
    pub service: String,
    pub remote_port: u16,
    pub listening: bool,
    pub host: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    Active,
    Idle,
    Blocked,
}

impl Activity {
    pub fn from_cpu(cpu: f64) -> Activity {
        if cpu > 2.0 {
            Activity::Active
        } else {
            Activity::Idle
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    pub machine: String,
    pub agent: String,
    pub pid: u32,
    pub cwd: String,
    pub folder: String,
    pub branch: String,
    pub ticket: String,
    pub tmux: Option<String>,
    pub activity: Activity,
    // The error line an idle agent's last turn ended on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    // When the usage limit that error line names resets, in the machine's time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets: Option<String>,
}

impl Session {
    pub fn id(&self) -> String {
        match &self.tmux {
            Some(name) => format!("{}:{}", self.machine, name),
            None => format!("{}:{}", self.machine, self.pid),
        }
    }

    pub fn attachable(&self) -> bool {
        self.tmux.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub mem_total_kb: u64,
    pub mem_used_kb: u64,
    #[serde(default)]
    pub agent_kb: u64,
    #[serde(default)]
    pub user_kb: u64,
    #[serde(default)]
    pub limit_kb: u64,
    #[serde(default)]
    pub limit_used_kb: u64,
    #[serde(default)]
    pub load1: f64,
    #[serde(default)]
    pub cpus: u32,
    #[serde(default)]
    pub disk_total_kb: u64,
    #[serde(default)]
    pub disk_used_kb: u64,
}

impl Health {
    // Either one running out stops agents: the machine's memory, or the account's own limit.
    pub fn pressure(&self) -> Option<u64> {
        let share = |used: u64, total: u64| (total > 0).then(|| used * 100 / total);
        share(self.mem_used_kb, self.mem_total_kb).max(share(self.limit_used_kb, self.limit_kb))
    }

    pub fn room_kb(&self) -> u64 {
        let free = self.mem_total_kb.saturating_sub(self.mem_used_kb);
        if self.limit_kb == 0 {
            return free;
        }
        free.min(self.limit_kb.saturating_sub(self.limit_used_kb))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub kb: u64,
    #[serde(default)]
    pub containers_kb: u64,
    #[serde(default)]
    pub you: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub health: Option<Health>,
    pub accounts: Vec<Account>,
    pub mesh_ips: Vec<String>,
    pub sessions: Vec<Session>,
    pub folders: BTreeMap<String, String>,
    pub folder_paths: BTreeMap<String, String>,
    // Folders whose .git is a file: worktrees, by their label.
    pub linked: std::collections::BTreeSet<String>,
    pub ports: BTreeMap<String, Vec<Port>>,
    // The tool calls and test runs each session's screen shows, by session id.
    pub runs: BTreeMap<String, Vec<crate::insights::runs::Run>>,
    // A fingerprint of each session's screen, by session id.
    pub screens: BTreeMap<String, String>,
    // What tells whether a session still moves, by session id.
    pub seen: BTreeMap<String, Seen>,
    // The choices each waiting session's screen offers, by session id.
    pub prompts: BTreeMap<String, crate::detect::Prompt>,
    // What each session's agent asked to merge and was refused, by session id.
    pub merge_asked: BTreeMap<String, crate::fence::MergeAsked>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub screen: String,
    // A fingerprint of the screen without the parts that move while nothing happens.
    pub still: String,
    // A command that the agent started runs.
    pub runs: bool,
    // How many seconds before the check a person last pressed a key in a terminal that shows it.
    pub key_age: Option<u64>,
}

#[derive(Deserialize)]
struct RawAgent {
    agent: String,
    pid: u32,
    cwd: String,
    cpu: f64,
    tmux: Option<String>,
    #[serde(default)]
    screen: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    runs: bool,
    #[serde(default)]
    key_age: Option<i64>,
    #[serde(default)]
    merge_asked: Option<String>,
}

// The screen is the agent's own word on what it is doing, so it wins. CPU use stays the estimate
// for agents without screen rules and for screens that say nothing either way.
fn activity(c: &RawAgent) -> Activity {
    let screen = c.screen.as_deref().map(|screen| {
        crate::detect::detect(&c.agent, screen, c.title.as_deref().unwrap_or("").trim())
    });
    match screen.flatten() {
        Some(ScreenState::Working) => Activity::Active,
        Some(ScreenState::Blocked) => Activity::Blocked,
        Some(ScreenState::Idle) => Activity::Idle,
        None => Activity::from_cpu(c.cpu),
    }
}

#[derive(Deserialize)]
struct RawFolder {
    path: String,
    branch: String,
    #[serde(default)]
    linked: bool,
}

#[derive(Deserialize)]
struct RawPort {
    workdir: String,
    service: String,
    host_port: u16,
    #[serde(default = "yes")]
    listening: bool,
    #[serde(default)]
    host: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    tz: Option<String>,
    #[serde(default)]
    health: Option<Health>,
    #[serde(default)]
    accounts: Vec<Account>,
    #[serde(default)]
    mesh_ips: Vec<String>,
    agents: Vec<RawAgent>,
    folders: Vec<RawFolder>,
    ports: Vec<RawPort>,
}

pub fn script_args(
    root: &str,
    workspaces: &[String],
    services: &[String],
    agents: &[Agent],
) -> String {
    let mut parts = vec!["bash -s --".to_string(), quote(root)];
    parts.extend(workspaces.iter().map(|w| quote(w)));
    parts.push("--".into());
    parts.extend(services.iter().map(|s| quote(s)));
    parts.push("--".into());
    parts.extend(
        agents
            .iter()
            .map(|a| quote(&format!("{}={}", a.name, a.process_name()))),
    );
    parts.join(" ")
}

fn fingerprint(screen: &str) -> String {
    let digest = Sha256::digest(screen.as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

// Equal for two screens of an agent on which nothing happened between them.
pub fn still(screen: &str) -> String {
    fingerprint(&crate::detect::steady(screen))
}

pub fn ticket(branch: &str, re: Option<&Regex>) -> String {
    re.and_then(|re| re.find(branch))
        .map(|m| m.as_str().to_uppercase())
        .unwrap_or_else(|| "-".into())
}

pub fn folder_label(path: &Path, root: &Path, workspace_dirs: &[PathBuf]) -> String {
    let owner = workspace_dirs
        .iter()
        .filter(|dir| path.starts_with(dir))
        .max_by_key(|dir| dir.components().count());
    let path = owner.map(PathBuf::as_path).unwrap_or(path);
    match path.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        _ => path.display().to_string(),
    }
}

// date +%z, like +0300 or -0430.
fn offset(tz: &str) -> Option<chrono::FixedOffset> {
    let tz = tz.trim();
    let (sign, digits) = match tz.split_at_checked(1)? {
        ("+", d) => (1, d),
        ("-", d) => (-1, d),
        _ => return None,
    };
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[..2].parse().ok()?;
    let minutes: i32 = digits[2..].parse().ok()?;
    chrono::FixedOffset::east_opt(sign * (hours * 3600 + minutes * 60))
}

pub fn parse(
    json: &str,
    machine: &Machine,
    root: &Path,
    ticket_re: Option<&Regex>,
) -> Result<Snapshot, SnapshotError> {
    let raw: Raw = serde_json::from_str(json).map_err(|e| SnapshotError(e.to_string()))?;
    let root = raw.root.as_deref().map(Path::new).unwrap_or(root);
    let dirs: Vec<PathBuf> = raw.folders.iter().map(|f| PathBuf::from(&f.path)).collect();
    let label = |path: &str| folder_label(Path::new(path), root, &dirs);
    let now = raw
        .tz
        .as_deref()
        .and_then(offset)
        .map(|zone| chrono::Utc::now().with_timezone(&zone));

    let mut snap = Snapshot {
        health: raw.health,
        accounts: raw.accounts,
        mesh_ips: raw.mesh_ips,
        ..Snapshot::default()
    };
    for f in &raw.folders {
        snap.folders.insert(label(&f.path), f.branch.clone());
        snap.folder_paths.insert(label(&f.path), f.path.clone());
        if f.linked {
            snap.linked.insert(label(&f.path));
        }
    }
    for p in &raw.ports {
        let key = label(&p.workdir);
        if !snap.folders.contains_key(&key) {
            continue;
        }
        let port = Port {
            service: p.service.clone(),
            remote_port: p.host_port,
            listening: p.listening,
            host: p.host.clone(),
        };
        let list = snap.ports.entry(key).or_default();
        if !list.iter().any(|q| q.remote_port == port.remote_port) {
            list.push(port);
        }
    }
    for c in raw.agents {
        let activity = activity(&c);
        let stopped = match (activity, c.screen.as_deref()) {
            (Activity::Idle, Some(screen)) => crate::detect::stopped(&c.agent, screen),
            _ => None,
        };
        let resets = stopped
            .as_deref()
            .zip(now)
            .and_then(|(line, now)| crate::detect::resets(line, now))
            .map(|at| at.to_rfc3339());
        let folder = label(&c.cwd);
        let branch = snap.folders.get(&folder).cloned().unwrap_or_default();
        let runs = c
            .screen
            .as_deref()
            .map(crate::insights::runs::runs)
            .unwrap_or_default();
        let prompt = match (activity, c.screen.as_deref()) {
            (Activity::Blocked, Some(screen)) => crate::detect::prompt(&c.agent, screen),
            _ => None,
        };
        let screen = c.screen.as_deref().map(fingerprint);
        let merge_asked = c.merge_asked;
        let seen = c.screen.map(|screen| Seen {
            still: still(&screen),
            screen,
            runs: c.runs,
            key_age: c.key_age.map(|age| age.max(0) as u64),
        });
        let session = Session {
            machine: machine.name.clone(),
            agent: c.agent,
            pid: c.pid,
            cwd: c.cwd,
            ticket: ticket(&branch, ticket_re),
            folder,
            branch,
            tmux: c.tmux,
            activity,
            stopped,
            resets,
        };
        if !runs.is_empty() {
            snap.runs.insert(session.id(), runs);
        }
        if let Some(screen) = screen {
            snap.screens.insert(session.id(), screen);
        }
        if let Some(seen) = seen {
            snap.seen.insert(session.id(), seen);
        }
        if let Some(prompt) = prompt {
            snap.prompts.insert(session.id(), prompt);
        }
        let asked = merge_asked.as_deref().and_then(crate::fence::parse);
        if let Some(asked) = asked.filter(|_| session.tmux.is_some()) {
            snap.merge_asked.insert(session.id(), asked);
        }
        snap.sessions.push(session);
    }
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Machine;
    use regex::RegexBuilder;
    use std::path::{Path, PathBuf};

    fn re() -> Regex {
        RegexBuilder::new(r"^(eng|ops)-(\d+)")
            .case_insensitive(true)
            .build()
            .unwrap()
    }

    fn machine(name: &str, root: &str) -> Machine {
        Machine {
            name: name.into(),
            ssh: None,
            mesh_ip: None,
            port_prefix: Some(1),
            root: root.into(),
            local: false,
            workspaces: None,
            mesh: None,
            recent: Vec::new(),
        }
    }

    fn linux() -> Snapshot {
        let json = include_str!("../tests/fixtures/snapshot_linux.json");
        parse(
            json,
            &machine("hp", "/home/u/code/acme"),
            Path::new("/home/u/code/acme"),
            Some(&re()),
        )
        .unwrap()
    }

    fn mac() -> Snapshot {
        let json = include_str!("../tests/fixtures/snapshot_mac.json");
        parse(
            json,
            &machine("mini", "/Users/u/code/acme"),
            Path::new("/Users/u/code/acme"),
            Some(&re()),
        )
        .unwrap()
    }

    #[test]
    fn ticket_cases() {
        assert_eq!(ticket("eng-1301-inbox-filter", Some(&re())), "ENG-1301");
        assert_eq!(ticket("OPS-7-x", Some(&re())), "OPS-7");
        assert_eq!(ticket("main", Some(&re())), "-");
        assert_eq!(ticket("", Some(&re())), "-");
        assert_eq!(ticket("eng-1301", None), "-");
    }

    #[test]
    fn folder_label_cases() {
        let root = Path::new("/r");
        let dirs: Vec<PathBuf> = [
            "/r/app",
            "/r/app3",
            "/r/slots/slot2",
            "/r/shop/app",
            "/r/acme/app",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(folder_label(Path::new("/r/app"), root, &dirs), "app");
        assert_eq!(folder_label(Path::new("/r/app3"), root, &dirs), "app3");
        assert_eq!(
            folder_label(Path::new("/r/slots/slot2/app/models"), root, &dirs),
            "slots/slot2"
        );
        assert_eq!(
            folder_label(Path::new("/r/shop/app/lib"), root, &dirs),
            "shop/app"
        );
        assert_eq!(
            folder_label(Path::new("/r/acme/app"), root, &dirs),
            "acme/app"
        );
        assert_eq!(
            folder_label(Path::new("/r/other/x"), root, &dirs),
            "other/x"
        );
        assert_eq!(
            folder_label(Path::new("/elsewhere"), root, &dirs),
            "/elsewhere"
        );
    }

    #[test]
    fn parse_linux_fixture() {
        let snap = linux();
        assert_eq!(snap.sessions.len(), 3);
        assert!(snap.sessions.iter().all(|s| s.machine == "hp"));
        assert_eq!(
            snap.folders.get("slots/slot2").unwrap(),
            "eng-1301-inbox-filter"
        );
        let slot2 = snap.ports.get("slots/slot2").unwrap();
        assert!(slot2.contains(&Port {
            service: "rails".into(),
            remote_port: 3020,
            listening: true,
            host: None
        }));
        assert!(slot2.contains(&Port {
            service: "mailpit".into(),
            remote_port: 8225,
            listening: false,
            host: None
        }));
        let s = snap.sessions.iter().find(|s| s.pid == 1900001).unwrap();
        assert_eq!(s.folder, "slots/slot2");
        assert_eq!(s.ticket, "ENG-1301");
        assert_eq!(s.branch, "eng-1301-inbox-filter");
        assert_eq!(s.id(), "hp:hp-eng-1301");
        assert!(s.attachable());
        assert_eq!(s.agent, "claude");
        let codex = snap.sessions.iter().find(|s| s.pid == 1872032).unwrap();
        assert_eq!(codex.agent, "codex");
    }

    #[test]
    fn activity_threshold() {
        assert_eq!(Activity::from_cpu(2.0), Activity::Idle);
        assert_eq!(Activity::from_cpu(2.1), Activity::Active);
        let snap = linux();
        let busy = snap.sessions.iter().find(|s| s.pid == 1900001).unwrap();
        assert_eq!(busy.activity, Activity::Active);
    }

    #[test]
    fn outside_workspace_has_no_ports() {
        let snap = linux();
        let s = snap.sessions.iter().find(|s| s.pid == 824335).unwrap();
        assert_eq!(s.folder, "/home/u/Projects");
        assert_eq!(s.ticket, "-");
        assert!(!snap.ports.contains_key(&s.folder));
    }

    #[test]
    fn detached_head_ticket_dash() {
        let snap = mac();
        assert_eq!(snap.folders.get("app3").unwrap(), "");
        assert!(snap.sessions.iter().all(|s| s.ticket == "-"));
    }

    #[test]
    fn two_sessions_same_folder() {
        let snap = mac();
        assert_eq!(snap.sessions.len(), 2);
        assert_ne!(snap.sessions[0].id(), snap.sessions[1].id());
        assert!(snap.sessions.iter().all(|s| s.folder == "app3"));
        assert_eq!(snap.ports.get("app3").unwrap().len(), 1);
    }

    #[test]
    fn mac_fixture_session_without_tmux_not_attachable() {
        let snap = mac();
        let s = snap.sessions.iter().find(|s| s.pid == 501).unwrap();
        assert!(!s.attachable());
        assert_eq!(s.id(), "mini:501");
    }

    #[test]
    fn parse_uses_reported_root() {
        let json = r#"{"root":"/home/u/P","agents":[{"agent":"claude","pid":1,"cwd":"/home/u/P/other/x","cpu":0,"tmux":null}],"folders":[],"ports":[]}"#;
        let snap = parse(json, &machine("hp", "~/P"), Path::new("~/P"), None).unwrap();
        assert_eq!(snap.sessions[0].folder, "other/x");
    }

    #[test]
    fn parses_machine_health() {
        let json = r#"{"root":"/r","health":{"mem_total_kb":16252928,"mem_used_kb":10276044,"agent_kb":2293760,"user_kb":3145728,"limit_kb":8388608,"limit_used_kb":4194304,"load1":2.41,"cpus":10,"disk_total_kb":500000000,"disk_used_kb":125000000},"accounts":[{"name":"risal","kb":26100000,"containers_kb":7020000},{"name":"hasan","kb":5033164,"you":true}],"agents":[],"folders":[],"ports":[]}"#;
        let snap = parse(json, &machine("hp", "/r"), Path::new("/r"), None).unwrap();
        assert_eq!(snap.accounts.len(), 2);
        assert_eq!(snap.accounts[0].name, "risal");
        assert_eq!(snap.accounts[0].containers_kb, 7020000);
        assert_eq!(snap.accounts[1].containers_kb, 0);
        assert!(!snap.accounts[0].you && snap.accounts[1].you);
        let h = snap.health.unwrap();
        assert_eq!((h.limit_kb, h.limit_used_kb), (8388608, 4194304));
        assert_eq!(h.mem_total_kb, 16252928);
        assert_eq!(h.mem_used_kb, 10276044);
        assert_eq!(h.agent_kb, 2293760);
        assert_eq!(h.user_kb, 3145728);
        assert_eq!(h.cpus, 10);
        assert_eq!(h.disk_total_kb, 500000000);
        assert_eq!(h.disk_used_kb, 125000000);
        assert!((h.load1 - 2.41).abs() < 1e-9);
    }

    #[test]
    fn pressure_and_room_take_the_fuller_of_the_machine_and_the_account_limit() {
        let mut h = Health {
            mem_total_kb: 1000,
            mem_used_kb: 250,
            agent_kb: 0,
            user_kb: 0,
            limit_kb: 0,
            limit_used_kb: 0,
            load1: 0.0,
            cpus: 1,
            disk_total_kb: 0,
            disk_used_kb: 0,
        };
        assert_eq!((h.pressure(), h.room_kb()), (Some(25), 750));
        h.limit_kb = 400;
        h.limit_used_kb = 380;
        assert_eq!((h.pressure(), h.room_kb()), (Some(95), 20));
        h.mem_total_kb = 0;
        assert_eq!(h.pressure(), Some(95));
    }

    #[test]
    fn parses_mesh_addresses() {
        let json =
            r#"{"root":"/r","mesh_ips":["100.96.1.16"],"agents":[],"folders":[],"ports":[]}"#;
        let snap = parse(json, &machine("hp", "/r"), Path::new("/r"), None).unwrap();
        assert_eq!(snap.mesh_ips, vec!["100.96.1.16"]);
        assert!(linux().mesh_ips.is_empty());
    }

    #[test]
    fn health_is_optional() {
        assert!(linux().health.is_none());
    }

    #[test]
    fn bad_json_errors() {
        let m = machine("hp", "/r");
        assert!(parse("{", &m, Path::new("/r"), None).is_err());
        assert!(parse("{}", &m, Path::new("/r"), None).is_err());
    }

    #[test]
    fn script_args_quotes_values() {
        let agents = vec![
            crate::agents::builtin().remove(0),
            crate::agents::builtin().pop().unwrap(),
        ];
        let args = script_args(
            "/home/u/My Projects",
            &["slots/slot*".into()],
            &["rails".into()],
            &agents,
        );
        assert_eq!(
            args,
            "bash -s -- '/home/u/My Projects' 'slots/slot*' -- 'rails' -- 'claude=claude' 'interpreter=interpreter'"
        );
    }

    #[test]
    fn a_screen_is_kept_as_a_fingerprint_that_follows_its_text() {
        let screens = |screen: &str| {
            let json = serde_json::json!({
                "agents": [{"agent": "claude", "pid": 1, "cwd": "/w/a", "cpu": 0.0, "tmux": "s", "screen": screen},
                           {"agent": "claude", "pid": 2, "cwd": "/w/a", "cpu": 0.0, "tmux": null}],
                "folders": [],
                "ports": [],
            });
            parse(
                &json.to_string(),
                &machine("hp", "/w"),
                Path::new("/w"),
                None,
            )
            .unwrap()
            .screens
        };
        let first = screens("thinking");
        assert_eq!(first.len(), 1);
        assert_eq!(first, screens("thinking"));
        assert_ne!(first["hp:s"], screens("done")["hp:s"]);
    }

    #[test]
    fn what_tells_if_a_session_moves_is_kept_beside_its_screen() {
        let agent = |tmux: &str, seconds: u32| {
            serde_json::json!({
                "agent": "claude", "pid": seconds, "cwd": "/w", "cpu": 0.0, "tmux": tmux,
                "screen": format!("✻ Baking… ({seconds}s)"),
            })
        };
        let mut busy = agent("busy", 12);
        busy["runs"] = true.into();
        busy["key_age"] = (-1).into();
        let json = serde_json::json!({
            "agents": [busy, agent("quiet", 59)], "tmux": [], "folders": [], "ports": [],
        });
        let hp = machine("hp", "/w");
        let seen = parse(&json.to_string(), &hp, Path::new("/w"), None)
            .unwrap()
            .seen;
        let (busy, quiet) = (&seen["hp:busy"], &seen["hp:quiet"]);
        assert_eq!((busy.runs, busy.key_age), (true, Some(0)));
        assert_eq!((quiet.runs, quiet.key_age), (false, None));
        assert_eq!(busy.screen, "✻ Baking… (12s)");
        assert_eq!(busy.still, quiet.still, "only the timer is another");
    }

    #[test]
    fn the_snapshot_brings_a_merge_request() {
        let there = std::process::Command::new("sh")
            .args(["-c", "command -v tmux"])
            .output()
            .unwrap();
        let tmux = String::from_utf8(there.stdout).unwrap().trim().to_string();
        if tmux.is_empty() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).display().to_string();
        let program = |name: &str, line: &str| {
            std::fs::write(at(name), format!("#!/bin/sh\n{line}\n")).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(at(name), mode).unwrap();
        };
        program("tmux", &format!("exec {tmux} -S {} \"$@\"", at("inner")));
        program("askingagent", "sleep 30");
        let merges = dir.path().join("home/.cache/yardbell/merges");
        std::fs::create_dir_all(&merges).unwrap();
        std::fs::write(merges.join("asks"), "1700000000\n12\nocto/app\n/w/app\n").unwrap();
        std::fs::write(dir.path().join("elsewhere"), "1700000000\n13\n\n/w/app\n").unwrap();
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), merges.join("linked")).unwrap();
        let on = |args: &[&str]| {
            std::process::Command::new(&tmux)
                .args(["-S", &at("inner"), "-f", "/dev/null"])
                .args(args)
                .env_remove("TMUX")
                .env_remove("TMUX_PANE")
                .output()
                .unwrap()
        };
        for name in ["asks", "linked", "quiet"] {
            on(&["new", "-d", "-s", name, &at("askingagent")]);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        let path = std::env::var("PATH").unwrap_or_default();
        let mut script = std::process::Command::new("bash")
            .args(["-s", "--", "/w", "--", "--", "asking=askingagent"])
            .env("PATH", format!("{}:{path}", dir.path().display()))
            .env("HOME", dir.path().join("home"))
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        let mut input = script.stdin.take().unwrap();
        input.write_all(SCRIPT.as_bytes()).unwrap();
        drop(input);
        let out = script.wait_with_output().unwrap();
        on(&["kill-server"]);
        let json = String::from_utf8(out.stdout).unwrap();
        let snap = parse(&json, &machine("hp", "/w"), Path::new("/w"), None).unwrap();
        assert_eq!(snap.sessions.len(), 3, "{json}");
        assert_eq!(
            snap.merge_asked.into_iter().collect::<Vec<_>>(),
            vec![(
                "hp:asks".to_string(),
                crate::fence::MergeAsked {
                    at: 1_700_000_000,
                    what: "12".into(),
                    repo: "octo/app".into(),
                    folder: "/w/app".into(),
                }
            )]
        );
    }

    #[test]
    fn script_tells_if_an_agent_runs_a_command_and_when_a_key_was_pressed() {
        let there = std::process::Command::new("sh")
            .args(["-c", "command -v tmux"])
            .output()
            .unwrap();
        let tmux = String::from_utf8(there.stdout).unwrap().trim().to_string();
        if tmux.is_empty() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).display().to_string();
        let program = |name: &str, line: &str| {
            std::fs::write(at(name), format!("#!/bin/sh\n{line}\n")).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(at(name), mode).unwrap();
        };
        program("tmux", &format!("exec {tmux} -S {} \"$@\"", at("inner")));
        program("busyagent", "sh -c 'sleep 30; true'");
        program("quietagent", "sleep 30");
        let on = |socket: &str, args: &[&str]| {
            std::process::Command::new(&tmux)
                .args(["-S", &at(socket), "-f", "/dev/null"])
                .args(args)
                .env_remove("TMUX")
                .env_remove("TMUX_PANE")
                .output()
                .unwrap()
        };
        on("inner", &["new", "-d", "-s", "busy", &at("busyagent")]);
        on("inner", &["new", "-d", "-s", "quiet", &at("quietagent")]);
        let attach = format!("env -u TMUX {} attach -t quiet", at("tmux"));
        on("outer", &["new", "-d", "-s", "person", &attach]);
        std::thread::sleep(std::time::Duration::from_millis(700));
        on("outer", &["send-keys", "-t", "person", "x"]);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let path = std::env::var("PATH").unwrap_or_default();
        let mut script = std::process::Command::new("bash")
            .args(["-s", "--", "/tmp", "--", "--"])
            .args(["busy=busyagent", "quiet=quietagent"])
            .env("PATH", format!("{}:{path}", dir.path().display()))
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        let mut input = script.stdin.take().unwrap();
        input.write_all(SCRIPT.as_bytes()).unwrap();
        drop(input);
        let out = script.wait_with_output().unwrap();
        on("outer", &["kill-server"]);
        on("inner", &["kill-server"]);
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let find = |name: &str| {
            let agents = json["agents"].as_array().unwrap();
            agents.iter().find(|a| a["agent"] == name).unwrap().clone()
        };
        let (busy, quiet) = (find("busy"), find("quiet"));
        assert_eq!(busy["runs"], true, "{busy}");
        assert!(busy["key_age"].is_null(), "nobody looks at it: {busy}");
        assert!(quiet["runs"].is_null(), "{quiet}");
        assert!(quiet["key_age"].as_i64().unwrap() < 10, "{quiet}");
    }

    #[test]
    fn screen_decides_activity_before_cpu() {
        let json = |agent: &str, cpu: f64, screen: &str| {
            serde_json::json!({
                "agents": [{"agent": agent, "pid": 1, "cwd": "/w", "cpu": cpu, "tmux": "t", "title": "", "screen": screen}],
                "tmux": [], "folders": [], "ports": []
            })
            .to_string()
        };
        let activity = |agent: &str, cpu: f64, screen: &str| {
            parse(
                &json(agent, cpu, screen),
                &machine("hp", "/w"),
                Path::new("/w"),
                None,
            )
            .unwrap()
            .sessions[0]
                .activity
        };
        let prompt =
            " Do you want to proceed?\n ❯ 1. Yes\n   2. No\n\n Esc to cancel · Tab to amend";
        assert_eq!(activity("claude", 0.0, prompt), Activity::Blocked);
        assert_eq!(activity("claude", 40.0, "❯ \n"), Activity::Idle);
        assert_eq!(activity("aider", 40.0, prompt), Activity::Active);
        assert_eq!(activity("aider", 0.0, prompt), Activity::Idle);
    }

    #[test]
    fn a_waiting_session_keeps_the_choices_its_screen_offers() {
        let snap = |agent: &str, screen: &str| {
            let json = serde_json::json!({
                "agents": [{"agent": agent, "pid": 1, "cwd": "/w", "cpu": 0.0, "tmux": "t", "title": "", "screen": screen}],
                "tmux": [], "folders": [], "ports": []
            });
            parse(
                &json.to_string(),
                &machine("hp", "/w"),
                Path::new("/w"),
                None,
            )
            .unwrap()
        };
        let asking =
            " Do you want to proceed?\n ❯ 1. Yes\n   2. No\n\n Esc to cancel · Tab to amend";
        let got = snap("claude", asking);
        let prompt = &got.prompts["hp:t"];
        assert_eq!(prompt.kind, crate::detect::PromptKind::Permission);
        assert_eq!(prompt.choices.len(), 2);
        assert!(
            snap("claude", "❯ \n").prompts.is_empty(),
            "an idle prompt offers nothing"
        );
        assert!(
            snap("aider", asking).prompts.is_empty(),
            "an agent without rules offers nothing"
        );
    }

    #[test]
    fn an_idle_agent_says_the_error_its_turn_ended_on() {
        let session = |screen: &str| {
            let json = serde_json::json!({
                "agents": [{"agent": "claude", "pid": 1, "cwd": "/w", "cpu": 0.0, "tmux": "t", "title": "", "screen": screen}],
                "tmux": [], "folders": [], "ports": []
            });
            parse(
                &json.to_string(),
                &machine("hp", "/w"),
                Path::new("/w"),
                None,
            )
            .unwrap()
            .sessions
            .remove(0)
        };
        let idle = session("  ⎿  API Error: 500 Internal server error\n\n❯ \n");
        assert_eq!(idle.activity, Activity::Idle);
        assert_eq!(
            idle.stopped.as_deref(),
            Some("API Error: 500 Internal server error")
        );
        let working = session("  ⎿  API Error: 500\n✻ Thinking… (3s · esc to interrupt)\n❯ \n");
        assert_eq!(working.activity, Activity::Active);
        assert_eq!(working.stopped, None, "an agent at work has not stopped");
        assert_eq!(session("● Done.\n❯ \n").stopped, None);
    }

    #[test]
    fn a_usage_limit_stop_says_when_it_resets_in_the_machines_zone() {
        let json = serde_json::json!({
            "tz": "+0300",
            "agents": [{"agent": "claude", "pid": 1, "cwd": "/w", "cpu": 0.0, "tmux": "t", "title": "",
                "screen": "  ⎿  You've hit your limit · resets 3pm\n\n❯ \n"}],
            "tmux": [], "folders": [], "ports": []
        });
        let s = parse(
            &json.to_string(),
            &machine("hp", "/w"),
            Path::new("/w"),
            None,
        )
        .unwrap()
        .sessions
        .remove(0);
        let at = chrono::DateTime::parse_from_rfc3339(s.resets.as_deref().unwrap()).unwrap();
        assert_eq!(at.offset().local_minus_utc(), 3 * 3600);
        assert_eq!(at.format("%H:%M").to_string(), "15:00");
        let mut without = json.clone();
        without["tz"] = serde_json::Value::Null;
        let s = parse(
            &without.to_string(),
            &machine("hp", "/w"),
            Path::new("/w"),
            None,
        )
        .unwrap();
        assert_eq!(
            s.sessions[0].resets, None,
            "without the machine's zone the time means nothing"
        );
    }

    #[test]
    fn the_zone_is_read_from_date() {
        assert_eq!(offset("+0300").unwrap().local_minus_utc(), 10800);
        assert_eq!(offset("-0430\n").unwrap().local_minus_utc(), -16200);
        assert_eq!(offset("0300"), None);
        assert_eq!(offset("+3"), None);
    }

    fn run_script(args: &[String], path: Option<String>) -> serde_json::Value {
        let mut cmd = std::process::Command::new("bash");
        cmd.args(["-s", "--"]).args(args);
        if let Some(path) = path {
            cmd.env("PATH", path);
        }
        let mut script = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        script
            .stdin
            .take()
            .unwrap()
            .write_all(SCRIPT.as_bytes())
            .unwrap();
        let out = script.wait_with_output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn agent_pids(json: &serde_json::Value, name: &str) -> Vec<u64> {
        json["agents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["agent"] == name)
            .map(|a| a["pid"].as_u64().unwrap())
            .collect()
    }

    // Each pgrep or ps reads the whole process table, which on a shared machine with 1,500
    // processes cost about 0.07 s apiece: one per agent name and per pid ran past the check's
    // time limit.
    #[test]
    fn the_script_reads_the_process_list_once_however_many_agents_it_looks_for() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls");
        for tool in ["ps", "pgrep"] {
            let found = std::process::Command::new("sh")
                .args(["-c", &format!("command -v {tool}")])
                .output()
                .unwrap();
            let real = String::from_utf8(found.stdout).unwrap().trim().to_string();
            if real.is_empty() {
                continue;
            }
            let wrapper = dir.path().join(tool);
            std::fs::write(
                &wrapper,
                format!(
                    "#!/bin/sh\necho {tool} >> '{}'\nexec '{real}' \"$@\"\n",
                    log.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(
                &wrapper,
                std::os::unix::fs::PermissionsExt::from_mode(0o755),
            )
            .unwrap();
        }
        let agent = dir.path().join("countedagent");
        std::fs::write(&agent, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&agent, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let mut running = std::process::Command::new(&agent)
            .current_dir(dir.path())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut args: Vec<String> = ["/tmp", "--", "--"].map(String::from).to_vec();
        args.extend((1..=50).map(|n| format!("absent{n}=absentagent{n}")));
        args.push("counted=countedagent".into());
        let path = format!(
            "{}:{}",
            dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let json = run_script(&args, Some(path));
        let _ = running.kill();
        let _ = running.wait();
        assert_eq!(
            agent_pids(&json, "counted"),
            vec![running.id() as u64],
            "{json}"
        );
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        let pgreps = calls.lines().filter(|l| *l == "pgrep").count();
        let pss = calls.lines().filter(|l| *l == "ps").count();
        assert_eq!(pgreps, 0, "{calls}");
        assert!(pss <= 3, "{pss} ps runs");
    }

    // pgrep -x compares the process name, and only when no process has that name does pgrep -f
    // look for the program in the command line. A name may have spaces in it.
    #[test]
    fn the_script_matches_names_and_command_lines_as_pgrep_does() {
        if !Path::new("/proc/self/comm").exists() {
            return;
        }
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let named = dir.path().join("dualagent");
        std::fs::write(&named, "#!/bin/sh\nread -r _\n").unwrap();
        std::fs::set_permissions(&named, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let mut by_name = std::process::Command::new(&named)
            .current_dir(dir.path())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut by_line = std::process::Command::new("bash")
            .arg0("/opt/dualagent")
            .args(["-c", "read -r _"])
            .current_dir(dir.path())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut spaced = std::process::Command::new("bash")
            .arg0("oddagent")
            .args(["-c", "printf 'odd name' > /proc/$$/comm; read -r _"])
            .current_dir(dir.path())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let comm = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap();
        assert_eq!(comm(by_name.id()).trim(), "dualagent");
        assert_eq!(comm(by_line.id()).trim(), "bash");
        assert_eq!(comm(spaced.id()).trim(), "odd name");
        let args = ["/tmp", "--", "--", "dual=dualagent", "odd=oddagent"].map(String::from);
        let json = run_script(&args, None);
        for child in [&mut by_name, &mut by_line, &mut spaced] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!(
            agent_pids(&json, "dual"),
            vec![by_name.id() as u64],
            "{json}"
        );
        assert_eq!(agent_pids(&json, "odd"), vec![spaced.id() as u64], "{json}");
    }

    #[test]
    fn script_reports_each_agent_once_and_skips_agents_started_by_agents() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("fakeagent");
        let helper = dir.path().join("helperagent");
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\nif [ -z \"$CHILD\" ]; then CHILD=1 \"$0\"; else sh -c '{}; true'; fi\n",
                helper.display()
            ),
        )
        .unwrap();
        std::fs::write(&helper, "#!/bin/sh\nsleep 30\n").unwrap();
        for f in [&bin, &helper] {
            std::fs::set_permissions(f, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
        }
        let mut agent = std::process::Command::new(&bin)
            .current_dir(dir.path())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let mut script = std::process::Command::new("bash")
            .args([
                "-s",
                "--",
                "/tmp",
                "--",
                "--",
                "fake=fakeagent",
                "helper=helperagent",
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        script
            .stdin
            .take()
            .unwrap()
            .write_all(SCRIPT.as_bytes())
            .unwrap();
        let out = script.wait_with_output().unwrap();
        for f in [&bin, &helper] {
            let _ = std::process::Command::new("pkill")
                .args(["-f", &f.display().to_string()])
                .status();
        }
        let _ = agent.wait();
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let found: Vec<&serde_json::Value> = json["agents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["agent"] == "fake")
            .collect();
        assert_eq!(found.len(), 1, "{json}");
        assert!(
            !json["agents"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["agent"] == "helper"),
            "{json}"
        );
        assert_eq!(found[0]["pid"], agent.id());
        let cwd = std::fs::canonicalize(dir.path()).unwrap();
        assert_eq!(
            std::fs::canonicalize(found[0]["cwd"].as_str().unwrap()).unwrap(),
            cwd
        );
    }

    #[test]
    fn a_hung_docker_only_costs_three_seconds() {
        let dir = tempfile::tempdir().unwrap();
        let docker = dir.path().join("docker");
        std::fs::write(&docker, "#!/bin/sh\nsleep 60\n").unwrap();
        std::fs::set_permissions(&docker, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let path = format!(
            "{}:{}",
            dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let started = std::time::Instant::now();
        let mut script = std::process::Command::new("bash")
            .args(["-s", "--", "/tmp", "--", "web", "--"])
            .env("PATH", path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        script
            .stdin
            .take()
            .unwrap()
            .write_all(SCRIPT.as_bytes())
            .unwrap();
        let out = script.wait_with_output().unwrap();
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(6), "took {took:?}");
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["ports"], serde_json::json!([]));
        assert!(json["health"].is_object(), "{json}");
    }

    #[test]
    fn script_takes_the_workdir_label_and_the_bound_address() {
        let dir = tempfile::tempdir().unwrap();
        let docker = dir.path().join("docker");
        std::fs::write(
            &docker,
            "#!/bin/sh\n\
             echo '/w/app|/shared|rails|127.0.1.3:3230->3000/tcp'\n\
             echo '/w/app|/shared|vite|3000/tcp, 127.0.1.3:5330->5173/tcp'\n\
             echo '|/w/other|web|0.0.0.0:3000->3000/tcp, [::]:3000->3000/tcp'\n",
        )
        .unwrap();
        std::fs::set_permissions(&docker, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let path = format!(
            "{}:{}",
            dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut script = std::process::Command::new("bash")
            .args(["-s", "--", "/tmp", "--", "rails", "vite", "web", "--"])
            .env("PATH", path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        script
            .stdin
            .take()
            .unwrap()
            .write_all(SCRIPT.as_bytes())
            .unwrap();
        let out = script.wait_with_output().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let ports = json["ports"].as_array().unwrap();
        let summary: Vec<(String, String, u64, Option<String>)> = ports
            .iter()
            .map(|p| {
                (
                    p["workdir"].as_str().unwrap().to_string(),
                    p["service"].as_str().unwrap().to_string(),
                    p["host_port"].as_u64().unwrap(),
                    p["host"].as_str().map(String::from),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "/w/app".into(),
                    "rails".into(),
                    3230,
                    Some("127.0.1.3".into())
                ),
                (
                    "/w/app".into(),
                    "vite".into(),
                    5330,
                    Some("127.0.1.3".into())
                ),
                ("/w/other".into(), "web".into(), 3000, None),
            ],
            "{json}"
        );
    }

    #[test]
    fn parse_keeps_the_bound_address() {
        let json = r#"{"agents":[],"folders":[{"path":"/w/app","branch":"main"}],"ports":[
            {"workdir":"/w/app","service":"rails","host_port":3230,"listening":true,"host":"127.0.1.3"},
            {"workdir":"/w/app","service":"web","host_port":3000,"listening":true}]}"#;
        let snap = parse(json, &machine("devbox1", "/w"), Path::new("/w"), None).unwrap();
        let ports = snap.ports.get("app").unwrap();
        assert_eq!(ports[0].host.as_deref(), Some("127.0.1.3"));
        assert_eq!(ports[1].host, None);
    }

    #[test]
    fn script_lists_added_folders_by_their_full_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let repo = root.join("app");
        let plain = dir.path().join("elsewhere");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        let root_arg = root.display().to_string();
        let plain_arg = plain.display().to_string();
        let mut script = std::process::Command::new("bash")
            .args(["-s", "--", &root_arg, "*", &plain_arg, "--", "--"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        script
            .stdin
            .take()
            .unwrap()
            .write_all(SCRIPT.as_bytes())
            .unwrap();
        let out = script.wait_with_output().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let folders: Vec<String> = json["folders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            folders,
            vec![repo.display().to_string(), plain_arg],
            "{json}"
        );
    }
}
