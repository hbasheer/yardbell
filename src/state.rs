use crate::config::{Config, HostTerminal, Machine};
use crate::probe::MachineStatus;
use crate::snapshot::{Account, Activity, Health, Port, Seen, Session, Snapshot};
use crate::worktrees::setup::SetupRun;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

pub trait PortStatus {
    fn local_port(&self, m: &Machine, remote: u16) -> Option<u16>;
    fn status(&self, m: &Machine, port: &Port) -> String;
}

#[derive(Default)]
struct Inner {
    statuses: HashMap<String, MachineStatus>,
    last_seen: HashMap<String, DateTime<Local>>,
    snapshots: HashMap<String, Snapshot>,
    ended: BTreeMap<String, Session>,
    ended_in: HashMap<String, Place>,
    left: HashMap<String, Left>,
    // When a person last typed into a session or closed it, on any page of Yardbell.
    hands: HashMap<String, DateTime<Local>>,
    setups: HashMap<(String, String), SetupRun>,
    pulls: HashMap<crate::pulls::Key, crate::pulls::PullView>,
    pull_whys: HashMap<crate::pulls::Key, String>,
    left_pulls: Vec<crate::shipped::Left>,
    pull_fates: HashMap<String, String>,
    pull_health: crate::pulls::PullHealth,
    problems: Vec<crate::health::Problem>,
    // Where each session's asked merge was found, or why it was not, by session id.
    asked: HashMap<String, Result<crate::pulls::Key, String>>,
}

// The checkout an ended session ran in, as the last check before it ended saw it.
#[derive(Clone, Default)]
struct Place {
    path: String,
    branch: String,
    worktree: bool,
}

const BY_HAND_SECONDS: i64 = 120;
const LEFT_HOURS: i64 = 24;

// A session that is gone, as the last check before that saw it.
#[derive(Clone)]
pub struct Left {
    pub agent: String,
    pub folder: String,
    pub activity: Activity,
    pub seen: Seen,
    pub at: DateTime<Local>,
}

#[derive(Clone)]
pub struct State {
    inner: Arc<RwLock<Inner>>,
    changes: tokio::sync::watch::Sender<u64>,
}

impl Default for State {
    fn default() -> State {
        State {
            inner: Arc::default(),
            changes: tokio::sync::watch::Sender::new(0),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct MachineView {
    pub name: String,
    pub up: bool,
    pub reason: Option<String>,
    pub last_seen: Option<String>,
    pub local: bool,
    pub health: Option<Health>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    pub mesh_on: Option<bool>,
}

impl MachineView {
    // Yardbell has not asked it yet since it started, so nobody knows whether it is up.
    pub fn is_unread(&self) -> bool {
        !self.up && self.reason.is_none()
    }
}

#[derive(Serialize, Deserialize)]
pub struct FolderView {
    pub machine: String,
    pub label: String,
    pub path: String,
    pub branch: String,
    #[serde(default)]
    pub worktree: bool,
}

#[derive(Serialize, Deserialize)]
pub struct PortView {
    pub service: String,
    pub remote: u16,
    pub local: Option<u16>,
    pub status: String,
    pub url: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct SessionView {
    pub id: String,
    pub machine: String,
    pub agent: String,
    pub pid: u32,
    pub folder: String,
    pub ticket: String,
    pub branch: String,
    pub activity: Activity,
    pub attachable: bool,
    pub tmux: Option<String>,
    pub stale: bool,
    pub ports: Vec<PortView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<crate::pulls::PullView>,
    // Why there is no badge, when something is wrong rather than there being no pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_why: Option<String>,
    #[serde(default)]
    pub path: String,
    // Where the agent runs, so a session in a folder below a project belongs to it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cwd: String,
    #[serde(default)]
    pub worktree: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<SetupRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_asked: Option<AskedView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<crate::agent_mode::Driver>,
}

// What the session's agent asked to merge and was refused. The pull request is the forge's own
// read of what the agent named, and why says what stands in the way when there is none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AskedView {
    pub at: u64,
    pub what: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repo: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<crate::pulls::PullView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct EndedView {
    pub id: String,
    pub machine: String,
    pub agent: String,
    pub folder: String,
    pub ticket: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub worktree: bool,
}

#[derive(Serialize, Deserialize)]
pub struct AgentView {
    pub name: String,
    pub label: String,
    // Whether a reviewer or scanner on this agent starts unable to edit files.
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Serialize, Deserialize)]
pub struct StateView {
    pub agents: Vec<AgentView>,
    pub default_agent: String,
    pub machines: Vec<MachineView>,
    pub folders: Vec<FolderView>,
    pub sessions: Vec<SessionView>,
    pub ended: Vec<EndedView>,
    pub host_terminal: HostTerminal,
    pub mesh: Option<crate::mesh::MeshView>,
    #[serde(default)]
    pub server: Option<ServerView>,
    // Proposals from MCP clients waiting for the person, for the sidebar's badge.
    #[serde(default)]
    pub proposals: usize,
    // Dispatch steps waiting for the person, across conversations.
    #[serde(default)]
    pub waiting: usize,
    // Pipeline runs asking for the person, for the sidebar's badge.
    #[serde(default)]
    pub runs_waiting: usize,
    // Branches whose newest review wants a decision, for the badge of Reviews.
    #[serde(default)]
    pub reviews_waiting: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerView {
    pub machine: String,
    pub address: String,
    #[serde(default)]
    pub version: String,
}

impl State {
    // Open pages wait on this counter and fetch /state when it moves, instead of on a timer.
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    pub fn touch(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    pub fn update(&self, st: MachineStatus) {
        let mut inner = self.inner.write().expect("state lock");
        if let Some(snap) = &st.snapshot {
            let live: Vec<String> = snap.sessions.iter().map(Session::id).collect();
            let gone: Vec<Session> = inner
                .snapshots
                .get(&st.name)
                .map(|prev| {
                    prev.sessions
                        .iter()
                        .filter(|s| !live.contains(&s.id()))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let prev = inner.snapshots.get(&st.name).cloned().unwrap_or_default();
            let at = inner.last_seen.get(&st.name).copied();
            for s in gone.into_iter().filter(Session::attachable) {
                let left = Left {
                    agent: s.agent.clone(),
                    folder: s.folder.clone(),
                    activity: s.activity,
                    seen: prev.seen.get(&s.id()).cloned().unwrap_or_default(),
                    at: at.unwrap_or(st.checked_at),
                };
                inner.left.insert(s.id(), left);
                inner
                    .ended
                    .retain(|_, e| !(e.machine == s.machine && e.folder == s.folder));
                let place = Place {
                    path: prev
                        .folder_paths
                        .get(&s.folder)
                        .cloned()
                        .unwrap_or_else(|| s.cwd.clone()),
                    branch: s.branch.clone(),
                    worktree: prev.linked.contains(&s.folder),
                };
                inner.ended_in.insert(s.id(), place);
                inner.ended.insert(s.id(), s);
            }
            for id in &live {
                inner.ended.remove(id);
                inner.left.remove(id);
            }
            let oldest = st.checked_at - chrono::Duration::hours(LEFT_HOURS);
            inner.left.retain(|_, left| left.at > oldest);
            inner.hands.retain(|_, at| *at > oldest);
            let Inner {
                ended, ended_in, ..
            } = &mut *inner;
            ended_in.retain(|id, _| ended.contains_key(id));
            inner.snapshots.insert(st.name.clone(), snap.clone());
            inner.last_seen.insert(st.name.clone(), st.checked_at);
        }
        inner.statuses.insert(st.name.clone(), st);
        drop(inner);
        self.touch();
    }

    pub fn seen_at(&self, machine: &str) -> Option<DateTime<Local>> {
        let inner = self.inner.read().expect("state lock");
        inner.last_seen.get(machine).copied()
    }

    pub fn left(&self, machine: &str, name: &str) -> Option<Left> {
        let inner = self.inner.read().expect("state lock");
        inner.left.get(&format!("{machine}:{name}")).cloned()
    }

    // Whoever types into a session or closes it knows that it ended.
    pub fn hand_on(&self, machine: &str, name: &str) {
        let mut inner = self.inner.write().expect("state lock");
        inner
            .hands
            .insert(format!("{machine}:{name}"), Local::now());
    }

    // Closed on a page of Yardbell, or a person's keys were the last thing seen before its end.
    pub fn closed_by_hand(&self, machine: &str, name: &str) -> bool {
        let id = format!("{machine}:{name}");
        let inner = self.inner.read().expect("state lock");
        let hand = inner.hands.get(&id);
        let Some(left) = inner.left.get(&id) else {
            return hand.is_some();
        };
        let shortly_before = left.at - chrono::Duration::seconds(BY_HAND_SECONDS);
        let typed = left
            .seen
            .key_age
            .is_some_and(|age| age < BY_HAND_SECONDS as u64);
        typed || hand.is_some_and(|at| *at >= shortly_before)
    }

    pub fn pull_of(
        &self,
        machine: &str,
        folder: &str,
        branch: &str,
    ) -> Option<crate::pulls::PullView> {
        let inner = self.inner.read().expect("state lock");
        let path = inner
            .snapshots
            .get(machine)?
            .folder_paths
            .get(folder)?
            .clone();
        inner
            .pulls
            .get(&(machine.to_string(), path, branch.to_string()))
            .cloned()
    }

    pub fn pulls(&self) -> Vec<(crate::pulls::Key, crate::pulls::PullView)> {
        let inner = self.inner.read().expect("state lock");
        let mut all: Vec<_> = inner
            .pulls
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    pub fn pull_health(&self) -> crate::pulls::PullHealth {
        self.inner.read().expect("state lock").pull_health.clone()
    }

    pub fn set_pull_status(
        &self,
        whys: HashMap<crate::pulls::Key, String>,
        health: crate::pulls::PullHealth,
    ) {
        let mut inner = self.inner.write().expect("state lock");
        if inner.pull_whys == whys && inner.pull_health == health {
            return;
        }
        inner.pull_whys = whys;
        inner.pull_health = health;
        drop(inner);
        self.touch();
    }

    // Each session that asked to merge a pull request that was found, with when it asked.
    pub fn asked_pulls(&self) -> Vec<(String, u64, crate::pulls::Key)> {
        let inner = self.inner.read().expect("state lock");
        inner
            .snapshots
            .values()
            .flat_map(|snap| snap.merge_asked.iter())
            .filter_map(|(id, asked)| {
                let key = inner.asked.get(id)?.as_ref().ok()?;
                Some((id.clone(), asked.at, key.clone()))
            })
            .collect()
    }

    pub fn set_asked(&self, asked: HashMap<String, Result<crate::pulls::Key, String>>) {
        let mut inner = self.inner.write().expect("state lock");
        if inner.asked == asked {
            return;
        }
        inner.asked = asked;
        drop(inner);
        self.touch();
    }

    pub fn set_pulls(&self, pulls: HashMap<crate::pulls::Key, crate::pulls::PullView>) {
        let mut inner = self.inner.write().expect("state lock");
        if inner.pulls == pulls {
            return;
        }
        inner.pulls = pulls;
        drop(inner);
        self.touch();
    }

    pub fn left_pulls(&self) -> Vec<crate::shipped::Left> {
        self.inner.read().expect("state lock").left_pulls.clone()
    }

    pub fn set_left_pulls(&self, left: Vec<crate::shipped::Left>) {
        self.inner.write().expect("state lock").left_pulls = left;
    }

    pub fn pull_fates(&self) -> HashMap<String, String> {
        self.inner.read().expect("state lock").pull_fates.clone()
    }

    pub fn set_pull_fates(&self, fates: HashMap<String, String>) {
        self.inner.write().expect("state lock").pull_fates = fates;
    }

    pub fn unread_pulls(&self) -> Vec<crate::pulls::Key> {
        let inner = self.inner.read().expect("state lock");
        inner.pull_whys.keys().cloned().collect()
    }

    // A fingerprint of each session's screen that a timer or a spinner does not change.
    pub fn screens(&self) -> BTreeMap<String, String> {
        let inner = self.inner.read().expect("state lock");
        let seen = inner.snapshots.values().flat_map(|snap| &snap.seen);
        seen.map(|(id, s)| (id.clone(), s.still.clone())).collect()
    }

    pub fn problems(&self) -> Vec<crate::health::Problem> {
        self.inner.read().expect("state lock").problems.clone()
    }

    pub fn set_problems(&self, problems: Vec<crate::health::Problem>) {
        let mut inner = self.inner.write().expect("state lock");
        if inner.problems == problems {
            return;
        }
        inner.problems = problems;
        drop(inner);
        self.touch();
    }

    pub fn status(&self, name: &str) -> Option<MachineStatus> {
        self.inner
            .read()
            .expect("state lock")
            .statuses
            .get(name)
            .cloned()
    }

    pub fn seen(&self, cfg: &Config) -> Vec<String> {
        let inner = self.inner.read().expect("state lock");
        cfg.machines
            .iter()
            .filter(|m| inner.snapshots.contains_key(&m.name))
            .map(|m| m.name.clone())
            .collect()
    }

    pub fn snapshot(&self, name: &str) -> Option<Snapshot> {
        self.inner
            .read()
            .expect("state lock")
            .snapshots
            .get(name)
            .cloned()
    }

    pub fn session(&self, machine: &str, tmux: &str) -> Option<Session> {
        let inner = self.inner.read().expect("state lock");
        inner
            .snapshots
            .get(machine)?
            .sessions
            .iter()
            .find(|s| s.tmux.as_deref() == Some(tmux))
            .cloned()
    }

    pub fn screen(&self, machine: &str, id: &str) -> Option<String> {
        let inner = self.inner.read().expect("state lock");
        let seen = inner.snapshots.get(machine)?.seen.get(id)?;
        Some(seen.screen.clone())
    }

    pub fn forget(&self, id: &str) {
        let mut inner = self.inner.write().expect("state lock");
        inner.ended.remove(id);
        inner.ended_in.remove(id);
        drop(inner);
        self.touch();
    }

    pub fn set_setup(&self, machine: &str, run: SetupRun) {
        self.inner
            .write()
            .expect("state lock")
            .setups
            .insert((machine.to_string(), run.path.clone()), run);
        self.touch();
    }

    pub fn setup(&self, machine: &str, path: &str) -> Option<SetupRun> {
        self.inner
            .read()
            .expect("state lock")
            .setups
            .get(&(machine.to_string(), path.to_string()))
            .cloned()
    }

    // A worktree that is gone takes its setup and any ended session that ran in it along.
    pub fn worktree_removed(&self, machine: &str, path: &str) {
        let mut inner = self.inner.write().expect("state lock");
        inner
            .setups
            .remove(&(machine.to_string(), path.to_string()));
        let gone: Vec<String> = inner
            .ended_in
            .iter()
            .filter(|(id, p)| {
                p.path == path && inner.ended.get(*id).is_some_and(|s| s.machine == machine)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            inner.ended.remove(&id);
            inner.ended_in.remove(&id);
        }
        drop(inner);
        self.touch();
    }

    pub fn ended(&self) -> Vec<Session> {
        self.inner
            .read()
            .expect("state lock")
            .ended
            .values()
            .cloned()
            .collect()
    }

    pub fn ended_session(&self, id: &str) -> Option<Session> {
        self.inner
            .read()
            .expect("state lock")
            .ended
            .get(id)
            .cloned()
    }

    pub fn remove_machine(&self, name: &str) {
        let mut inner = self.inner.write().expect("state lock");
        inner.statuses.remove(name);
        inner.snapshots.remove(name);
        inner.last_seen.remove(name);
        inner.ended.retain(|_, s| s.machine != name);
        drop(inner);
        self.touch();
    }

    pub fn ports(&self, name: &str) -> Vec<Port> {
        let inner = self.inner.read().expect("state lock");
        let mut out: Vec<Port> = Vec::new();
        for port in inner
            .snapshots
            .get(name)
            .iter()
            .flat_map(|s| s.ports.values().flatten())
        {
            if !out.iter().any(|q| q.remote_port == port.remote_port) {
                out.push(port.clone());
            }
        }
        out
    }

    pub fn view(&self, cfg: &Config, ports: &dyn PortStatus, page_host: &str) -> StateView {
        let inner = self.inner.read().expect("state lock");
        let mut view = StateView {
            agents: cfg
                .agents()
                .iter()
                .map(|a| AgentView {
                    name: a.name.clone(),
                    label: a.display(),
                    read_only: a.read_only_flags().is_some(),
                })
                .collect(),
            default_agent: cfg.default_agent().to_string(),
            machines: Vec::new(),
            folders: Vec::new(),
            sessions: Vec::new(),
            ended: Vec::new(),
            host_terminal: cfg.host_terminal,
            mesh: None,
            server: None,
            proposals: 0,
            waiting: 0,
            runs_waiting: 0,
            reviews_waiting: 0,
        };
        for m in &cfg.machines {
            let status = inner.statuses.get(&m.name);
            let up = status.map(|s| s.up).unwrap_or(false);
            view.machines.push(MachineView {
                name: m.name.clone(),
                up,
                reason: status.and_then(|s| s.reason).map(|r| r.to_string()),
                last_seen: inner
                    .last_seen
                    .get(&m.name)
                    .map(|t| t.format("%H:%M").to_string()),
                local: m.is_local(),
                health: up
                    .then(|| inner.snapshots.get(&m.name).and_then(|s| s.health))
                    .flatten(),
                accounts: up
                    .then(|| inner.snapshots.get(&m.name).map(|s| s.accounts.clone()))
                    .flatten()
                    .unwrap_or_default(),
                mesh_on: up
                    .then(|| {
                        inner
                            .snapshots
                            .get(&m.name)
                            .map(|s| mesh_on(m, &s.mesh_ips))
                    })
                    .flatten(),
            });
            let Some(snap) = inner.snapshots.get(&m.name) else {
                continue;
            };
            for (label, path) in &snap.folder_paths {
                view.folders.push(FolderView {
                    machine: m.name.clone(),
                    label: label.clone(),
                    path: path.clone(),
                    branch: snap.folders.get(label).cloned().unwrap_or_default(),
                    worktree: snap.linked.contains(label),
                });
            }
            for s in &snap.sessions {
                let port_views = snap
                    .ports
                    .get(&s.folder)
                    .map(|list| {
                        list.iter()
                            .map(|p| port_view(m, p, ports, page_host))
                            .collect()
                    })
                    .unwrap_or_default();
                let path = snap
                    .folder_paths
                    .get(&s.folder)
                    .cloned()
                    .unwrap_or_default();
                view.sessions.push(SessionView {
                    id: s.id(),
                    cwd: s.cwd.clone(),
                    machine: m.name.clone(),
                    agent: s.agent.clone(),
                    pid: s.pid,
                    folder: s.folder.clone(),
                    ticket: s.ticket.clone(),
                    branch: s.branch.clone(),
                    activity: s.activity,
                    stopped: s.stopped.clone(),
                    resets: s.resets.clone(),
                    attachable: s.attachable(),
                    tmux: s.tmux.clone(),
                    stale: !up,
                    ports: port_views,
                    pull: snap.folder_paths.get(&s.folder).and_then(|path| {
                        inner
                            .pulls
                            .get(&(m.name.clone(), path.clone(), s.branch.clone()))
                            .cloned()
                    }),
                    pull_why: snap.folder_paths.get(&s.folder).and_then(|path| {
                        inner
                            .pull_whys
                            .get(&(m.name.clone(), path.clone(), s.branch.clone()))
                            .cloned()
                    }),
                    worktree: snap.linked.contains(&s.folder),
                    setup: inner.setups.get(&(m.name.clone(), path.clone())).cloned(),
                    merge_asked: asked_view(&inner, snap.merge_asked.get(&s.id()), &s.id()),
                    driver: None,
                    path,
                    review: None,
                });
            }
        }
        for s in inner.ended.values() {
            let place = inner.ended_in.get(&s.id()).cloned().unwrap_or_default();
            view.ended.push(EndedView {
                id: s.id(),
                machine: s.machine.clone(),
                agent: s.agent.clone(),
                folder: s.folder.clone(),
                ticket: s.ticket.clone(),
                path: place.path,
                branch: place.branch,
                worktree: place.worktree,
            });
        }
        view
    }
}

// A request whose pull request was merged or closed is over.
fn asked_view(
    inner: &Inner,
    asked: Option<&crate::fence::MergeAsked>,
    id: &str,
) -> Option<AskedView> {
    let asked = asked?;
    let found = inner.asked.get(id);
    let key = found.and_then(|f| f.as_ref().ok());
    let pull = key.and_then(|k| inner.pulls.get(k)).cloned();
    if pull.as_ref().is_some_and(|p| p.state != "open") {
        return None;
    }
    Some(AskedView {
        at: asked.at,
        what: asked.what.clone(),
        repo: asked.repo.clone(),
        branch: key.map(|k| k.2.clone()).unwrap_or_default(),
        pull,
        why: found.and_then(|f| f.as_ref().err()).cloned(),
    })
}

fn mesh_on(m: &Machine, ips: &[String]) -> bool {
    match &m.mesh_ip {
        Some(ip) if ip.parse::<std::net::Ipv4Addr>().is_ok() => ips.iter().any(|i| i == ip),
        _ => !ips.is_empty(),
    }
}

fn port_view(m: &Machine, p: &Port, ports: &dyn PortStatus, page_host: &str) -> PortView {
    let (local, status) = if m.is_local() {
        let status = if p.listening {
            "running"
        } else {
            "app not running"
        };
        (Some(p.remote_port), status.to_string())
    } else {
        (ports.local_port(m, p.remote_port), ports.status(m, p))
    };
    PortView {
        service: p.service.clone(),
        remote: p.remote_port,
        local,
        status,
        url: local.map(|port| format!("http://{page_host}:{port}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::probe::{MachineStatus, Reason};
    use crate::snapshot::{Activity, Port, Session, Snapshot};
    use std::path::Path;

    struct FakePorts;

    impl PortStatus for FakePorts {
        fn local_port(&self, m: &Machine, remote: u16) -> Option<u16> {
            m.port_prefix.map(|p| p as u16 * 10000 + remote)
        }
        fn status(&self, _m: &Machine, _port: &Port) -> String {
            "tunnel up".into()
        }
    }

    fn cfg() -> Config {
        Config::load(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/yardbell.yml"
        )))
        .unwrap()
    }

    fn session(machine: &str, tmux: &str, folder: &str) -> Session {
        Session {
            machine: machine.into(),
            agent: "codex".into(),
            pid: 1,
            cwd: format!("/r/{folder}"),
            folder: folder.into(),
            branch: "eng-1301-x".into(),
            ticket: "ENG-1301".into(),
            tmux: Some(tmux.into()),
            activity: Activity::Idle,
            stopped: None,
            resets: None,
        }
    }

    fn up(name: &str, sessions: Vec<Session>) -> MachineStatus {
        let mut snap = Snapshot {
            sessions,
            ..Snapshot::default()
        };
        snap.folders.insert("slot2".into(), "eng-1301-x".into());
        snap.folder_paths
            .insert("slot2".into(), "/r/slots/slot2".into());
        snap.ports.insert(
            "slot2".into(),
            vec![Port {
                service: "rails".into(),
                remote_port: 3020,
                listening: true,
                host: None,
            }],
        );
        snap.ports.insert(
            "app".into(),
            vec![Port {
                service: "rails".into(),
                remote_port: 3000,
                listening: false,
                host: None,
            }],
        );
        MachineStatus {
            name: name.into(),
            up: true,
            reason: None,
            snapshot: Some(snap),
            checked_at: chrono::Local::now(),
        }
    }

    #[test]
    fn the_desktop_app_reads_the_state_of_an_older_server() {
        let state = State::default();
        let mut view = serde_json::to_value(state.view(&cfg(), &FakePorts, "localhost")).unwrap();
        let fields = view.as_object_mut().unwrap();
        fields.remove("runs_waiting");
        fields.remove("reviews_waiting");
        let read: StateView = serde_json::from_value(view).unwrap();
        assert_eq!((read.runs_waiting, read.reviews_waiting), (0, 0));
    }

    #[test]
    fn view_reports_machine_health() {
        let state = State::default();
        let mut st = up("hp", vec![]);
        st.snapshot.as_mut().unwrap().health = Some(crate::snapshot::Health {
            mem_total_kb: 16_000_000,
            mem_used_kb: 13_000_000,
            agent_kb: 900_000,
            user_kb: 0,
            limit_kb: 0,
            limit_used_kb: 0,
            load1: 1.5,
            cpus: 8,
            disk_total_kb: 0,
            disk_used_kb: 0,
        });
        state.update(st);
        let view = serde_json::to_value(state.view(&cfg(), &FakePorts, "localhost")).unwrap();
        let hp = view["machines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "hp")
            .unwrap()
            .clone();
        assert_eq!(hp["health"]["mem_used_kb"], 13_000_000);
        assert_eq!(hp["health"]["cpus"], 8);
        let pro = view["machines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "pro")
            .unwrap()
            .clone();
        assert!(pro["health"].is_null());
    }

    #[test]
    fn view_says_what_error_a_session_stopped_on() {
        let state = State::default();
        let stopped = Session {
            stopped: Some("API Error: 529".into()),
            resets: None,
            ..session("hp", "hp-a", "slot2")
        };
        state.update(up("hp", vec![stopped, session("hp", "hp-b", "app")]));
        let view = serde_json::to_value(state.view(&cfg(), &FakePorts, "localhost")).unwrap();
        let get = |tmux: &str| {
            view["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["tmux"] == tmux)
                .unwrap()
                .clone()
        };
        assert_eq!(get("hp-a")["stopped"], "API Error: 529");
        assert!(get("hp-b").get("stopped").is_none());
    }

    #[test]
    fn view_reports_machine_mesh() {
        let state = State::default();
        let mut on = up("hp", vec![]);
        on.snapshot.as_mut().unwrap().mesh_ips = vec!["100.64.0.11".into()];
        state.update(on);
        let mut lan = up("pro", vec![]);
        lan.snapshot.as_mut().unwrap().mesh_ips = vec![];
        state.update(lan);
        let view = serde_json::to_value(state.view(&cfg(), &FakePorts, "localhost")).unwrap();
        let get = |n: &str| {
            view["machines"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["name"] == n)
                .unwrap()
                .clone()
        };
        assert_eq!(get("hp")["mesh_on"], true);
        assert_eq!(get("pro")["mesh_on"], false);
        assert!(get("mini")["mesh_on"].is_null());
    }

    #[test]
    fn processes_outside_tmux_never_become_ended() {
        let state = State::default();
        let mut loose = session("hp", "x", "yardbell");
        loose.tmux = None;
        for pid in 1..=4 {
            loose.pid = pid;
            state.update(up("hp", vec![loose.clone()]));
        }
        state.update(up("hp", vec![]));
        assert!(state.ended().is_empty(), "{:?}", state.ended());
    }

    #[test]
    fn ended_keeps_one_entry_per_folder() {
        let state = State::default();
        state.update(up("hp", vec![session("hp", "hp-a", "slot2")]));
        state.update(up("hp", vec![]));
        state.update(up("hp", vec![session("hp", "hp-b", "slot2")]));
        state.update(up("hp", vec![]));
        let ended: Vec<String> = state.ended().iter().map(|s| s.id()).collect();
        assert_eq!(ended, vec!["hp:hp-b"]);
    }

    #[test]
    fn disappearing_session_becomes_ended() {
        let state = State::default();
        state.update(up("hp", vec![session("hp", "hp-eng-1301", "slot2")]));
        state.update(up("hp", vec![]));
        let ended: Vec<String> = state.ended().iter().map(|s| s.id()).collect();
        assert_eq!(ended, vec!["hp:hp-eng-1301"]);
    }

    #[test]
    fn a_session_that_is_gone_is_remembered_as_it_was_last_seen() {
        let state = State::default();
        let seen = |key_age: Option<u64>| {
            let mut st = up(
                "hp",
                vec![session("hp", "a", "slot2"), session("hp", "b", "slot2")],
            );
            let snap = st.snapshot.as_mut().unwrap();
            for id in ["hp:a", "hp:b"] {
                let screen = format!("the screen of {id}");
                let seen = Seen {
                    screen,
                    key_age,
                    ..Seen::default()
                };
                snap.seen.insert(id.into(), seen);
            }
            st
        };
        state.update(seen(None));
        assert!(state.left("hp", "a").is_none(), "it is still there");
        state.update(up("hp", vec![]));
        assert_eq!(
            state.left("hp", "a").unwrap().seen.screen,
            "the screen of hp:a"
        );
        assert!(state.left("hp", "b").is_some(), "both were in one folder");
        assert!(!state.closed_by_hand("hp", "a"));
        state.hand_on("hp", "a");
        assert!(state.closed_by_hand("hp", "a"));
        assert!(!state.closed_by_hand("hp", "b"));

        state.update(seen(Some(60)));
        assert!(state.left("hp", "b").is_none(), "it is back");
        state.update(up("hp", vec![]));
        assert!(state.closed_by_hand("hp", "b"), "a key a minute before");
        state.update(seen(Some(600)));
        state.update(up("hp", vec![]));
        assert!(!state.closed_by_hand("hp", "b"), "a key ten minutes before");
    }

    #[test]
    fn a_screen_on_which_only_a_timer_moves_keeps_its_mark() {
        let state = State::default();
        let mark = |screen: &str| {
            let mut st = up("hp", vec![session("hp", "a", "slot2")]);
            let seen = Seen {
                still: crate::snapshot::still(screen),
                ..Seen::default()
            };
            let snap = st.snapshot.as_mut().unwrap();
            snap.seen.insert("hp:a".into(), seen);
            state.update(st);
            state.screens()["hp:a"].clone()
        };
        let before = mark("✻ Baking… (59s · ↓ 1.2k tokens)");
        assert_eq!(mark("✶ Baking… (1m 4s · ↓ 1.3k tokens)"), before);
        assert_ne!(mark("● All tests pass."), before);
    }

    #[test]
    fn a_hand_long_before_the_end_closed_nothing() {
        let state = State::default();
        state.hand_on("hp", "hp-a");
        assert!(state.closed_by_hand("hp", "hp-a"), "it was never seen");
        let mut st = up("hp", vec![session("hp", "hp-a", "slot2")]);
        st.checked_at = Local::now() + chrono::Duration::minutes(10);
        state.update(st);
        let mut gone = up("hp", vec![]);
        gone.checked_at = Local::now() + chrono::Duration::minutes(11);
        state.update(gone);
        assert!(!state.closed_by_hand("hp", "hp-a"));
    }

    #[test]
    fn forget_removes_ended() {
        let state = State::default();
        state.update(up("hp", vec![session("hp", "hp-eng-1301", "slot2")]));
        state.update(up("hp", vec![]));
        state.forget("hp:hp-eng-1301");
        assert!(state.ended().is_empty());
    }

    #[test]
    fn every_change_moves_the_counter_pages_watch() {
        let state = State::default();
        let mut changes = state.changes();
        assert!(!changes.has_changed().unwrap());
        state.update(up("hp", vec![]));
        assert!(changes.has_changed().unwrap());
        changes.borrow_and_update();
        state.forget("hp:hp-x");
        assert!(changes.has_changed().unwrap());
        changes.borrow_and_update();
        state.remove_machine("hp");
        assert!(changes.has_changed().unwrap());
    }

    #[test]
    fn reappearing_session_leaves_ended() {
        let state = State::default();
        state.update(up("hp", vec![session("hp", "hp-eng-1301", "slot2")]));
        state.update(up("hp", vec![]));
        state.update(up("hp", vec![session("hp", "hp-eng-1301", "slot2")]));
        assert!(state.ended().is_empty());
    }

    #[test]
    fn down_machine_keeps_sessions_stale_with_last_seen() {
        let state = State::default();
        let first = up("hp", vec![session("hp", "hp-eng-1301", "slot2")]);
        let seen = first.checked_at.format("%H:%M").to_string();
        state.update(first);
        state.update(MachineStatus::down("hp", Reason::SshTimeout));
        let view = serde_json::to_value(state.view(&cfg(), &FakePorts, "localhost")).unwrap();
        let hp = view["machines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "hp")
            .unwrap()
            .clone();
        assert_eq!(hp["up"], false);
        assert_eq!(hp["reason"], "ssh timeout");
        assert_eq!(hp["last_seen"], seen);
        assert_eq!(view["sessions"][0]["stale"], true);
        assert!(state.ended().is_empty());
    }

    #[test]
    fn view_urls_use_page_host() {
        let state = State::default();
        state.update(up("hp", vec![session("hp", "hp-eng-1301", "slot2")]));
        let view = serde_json::to_value(state.view(&cfg(), &FakePorts, "100.9.9.9")).unwrap();
        let port = &view["sessions"][0]["ports"][0];
        assert_eq!(port["local"], 13020);
        assert_eq!(port["url"], "http://100.9.9.9:13020");
        assert_eq!(port["status"], "tunnel up");
        assert_eq!(view["sessions"][0]["ticket"], "ENG-1301");
        assert_eq!(view["folders"][0]["path"], "/r/slots/slot2");
    }

    #[test]
    fn local_machine_ports_link_directly() {
        let state = State::default();
        state.update(up("mini", vec![session("mini", "mini-app", "app")]));
        let view = serde_json::to_value(state.view(&cfg(), &FakePorts, "localhost")).unwrap();
        let port = &view["sessions"][0]["ports"][0];
        assert_eq!(port["local"], 3000);
        assert_eq!(port["status"], "app not running");
        assert_eq!(port["url"], "http://localhost:3000");
    }

    #[test]
    fn ports_dedup_across_folders() {
        let state = State::default();
        state.update(up("hp", vec![]));
        let mut ports = state.ports("hp");
        ports.sort_by_key(|p| p.remote_port);
        assert_eq!(
            ports.iter().map(|p| p.remote_port).collect::<Vec<_>>(),
            vec![3000, 3020]
        );
    }
}
