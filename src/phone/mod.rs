pub mod devices;
pub mod inbox;
pub mod steps;

use crate::config::{Config, PhoneNotifications};
use crate::deploy_steps::{pull_url, List};
use crate::events::{self, Event, Message, PullChange, Tracker};
use crate::pulls::PullView;
use crate::snapshot::Activity;
use crate::state::StateView;
use inbox::Inbox;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const HOLD_CAP: usize = 100;
// A review that starts by itself is known a moment after the checks of a new commit passed.
const REVIEW_SHOWS_UP: Duration = Duration::from_secs(30);
const REVIEW_TAKES: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct Push {
    pub title: String,
    pub message: String,
    pub tags: Vec<String>,
    pub priority: u8,
    pub click: Option<String>,
}

// How far Yardbell's own review of a pull request's newest commit is.
#[derive(Debug, Clone, PartialEq)]
pub enum Review {
    Coming,
    Done(String),
}

// By pull request and commit. None when no review starts by itself, so none is waited for.
pub type Reviews = Option<HashMap<(String, String), Review>>;

struct Held {
    session_id: String,
    event: Event,
    due: Instant,
    wait_minutes: u64,
}

#[derive(Default)]
struct Watch {
    tracker: Tracker,
    held: Vec<Held>,
    ends: HashMap<String, Push>,
    reviews: Reviews,
    ready: Vec<(Event, Instant)>,
}

impl Watch {
    // "Ready to merge" is said once the review of that commit is there, with what it found.
    fn reviewed(&mut self, view: &StateView, base: Option<&str>, now: Instant) -> Vec<Push> {
        let mut pushes = Vec::new();
        for (event, since) in std::mem::take(&mut self.ready) {
            let Some(pull) = still_open(view, &event) else {
                continue;
            };
            let at = (pull.url.clone(), pull.head.clone());
            let review = self.reviews.as_ref().map(|all| all.get(&at));
            let waited = now.duration_since(since);
            let wait = match review {
                Some(Some(Review::Coming)) => REVIEW_TAKES,
                Some(None) => REVIEW_SHOWS_UP,
                _ => Duration::ZERO,
            };
            if waited >= wait && events::ready(pull) {
                let mut push = push_for(&event, view, base, 0);
                if let Some(Some(Review::Done(said))) = review {
                    push.message.push_str(&format!(". {said}"));
                }
                pushes.push(push);
            } else if waited < REVIEW_TAKES {
                self.ready.push((event, since));
            }
        }
        pushes
    }

    fn hold(&mut self, session_id: String, event: Event, due: Instant, wait_minutes: u64) {
        self.held.retain(|held| held.session_id != session_id);
        self.held.push(Held {
            session_id,
            event,
            due,
            wait_minutes,
        });
        if self.held.len() <= HOLD_CAP {
            return;
        }
        let earliest = self
            .held
            .iter()
            .enumerate()
            .min_by_key(|(_, held)| held.due)
            .map(|(index, _)| index);
        if let Some(index) = earliest {
            let dropped = self.held.remove(index);
            tracing::warn!(
                session = %dropped.session_id,
                "too many waiting notifications held, dropped the earliest"
            );
        }
    }

    fn release(
        &mut self,
        settings: &PhoneNotifications,
        view: &StateView,
        base: Option<&str>,
        now: Instant,
    ) -> Vec<Push> {
        let (mut due, waiting): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|held| held.due <= now);
        self.held = waiting;
        due.sort_by_key(|held| held.due);
        due.iter()
            .filter(|held| settings.agent_waiting && still_waiting(view, &held.session_id))
            .map(|held| push_for(&held.event, view, base, held.wait_minutes))
            .collect()
    }
}

pub struct Phone {
    pub inbox: Inbox,
    watch: Mutex<Watch>,
}

impl Default for Phone {
    fn default() -> Phone {
        Phone {
            inbox: Inbox::default(),
            watch: Mutex::new(Watch::default()),
        }
    }
}

impl Phone {
    pub fn observe(
        &self,
        settings: &PhoneNotifications,
        view: &StateView,
        base: Option<&str>,
        now: Instant,
        ended: &HashSet<String>,
        due: &[List],
    ) -> Vec<Push> {
        let mut watch = self.watch.lock().expect("phone lock");
        let events = watch.tracker.observe(view, now);
        if !self.inbox.listening(now) {
            watch.held.clear();
            watch.ready.clear();
            return Vec::new();
        }
        watch.held.retain(|held| !answered(view, &held.session_id));
        let mut pushes = Vec::new();
        let mut carried = HashSet::new();
        for event in events.into_iter().filter(|event| enabled(settings, event)) {
            match waiting_session(&event) {
                Some(id) if settings.wait_minutes > 0 => {
                    let id = id.to_string();
                    let due = now + Duration::from_secs(settings.wait_minutes * 60);
                    watch.hold(id, event, due, settings.wait_minutes);
                }
                _ if is_ready(&event) => watch.ready.push((event, now)),
                _ => {
                    let mut push = push_for(&event, view, base, 0);
                    if let Some(list) = merged_list(&event, due) {
                        if steps::carry(&mut push, list, base) {
                            carried.insert(list.id.as_str());
                        }
                    }
                    match ended_session(&event).filter(|id| ended.contains(*id)) {
                        Some(id) => drop(watch.ends.insert(id.to_string(), push)),
                        None => pushes.push(push),
                    }
                }
            }
        }
        let uncarried = due.iter().filter(|l| !carried.contains(l.id.as_str()));
        pushes.extend(uncarried.filter_map(|l| steps::own(settings, l, base)));
        pushes.extend(watch.reviewed(view, base, now));
        pushes.extend(watch.release(settings, view, base, now));
        pushes
    }

    pub fn set_reviews(&self, reviews: Reviews) {
        self.watch.lock().expect("phone lock").reviews = reviews;
    }

    // The notification of an end that `observe` left to whoever finds out how it came.
    pub fn end_of(&self, session_id: &str) -> Option<Push> {
        let mut watch = self.watch.lock().expect("phone lock");
        watch.ends.remove(session_id)
    }
}

pub fn push_for(event: &Event, view: &StateView, base: Option<&str>, waited_minutes: u64) -> Push {
    let Message { title, body } = events::message(event, view, waited_minutes);
    let (title, message) = if body.is_empty() {
        ("Yardbell".to_string(), title)
    } else {
        (title, body)
    };
    let (tag, priority) = match event {
        Event::AgentIdle { .. } => ("hourglass_flowing_sand", 3),
        Event::SessionEnded { .. } => ("checkered_flag", 2),
        Event::MachineDown { .. } => ("red_circle", 4),
        Event::MachineUp { .. } => ("green_circle", 3),
        Event::MemoryHigh { .. } => ("warning", 4),
        Event::Pull { change, .. } => match change {
            PullChange::CiFailed => ("x", 3),
            PullChange::Conflicts => ("twisted_rightwards_arrows", 3),
            PullChange::Ready => ("white_check_mark", 3),
            PullChange::Merged => ("tada", 2),
            PullChange::Closed => ("no_entry_sign", 2),
        },
        Event::LimitReset { .. } => ("battery", 3),
    };
    Push {
        title,
        message,
        tags: vec![tag.to_string()],
        priority,
        click: base.map(|base| link(event, base)),
    }
}

pub fn base_url(cfg: &Config) -> Option<String> {
    cfg.bind_addresses()
        .iter()
        .filter_map(|address| address.parse::<IpAddr>().ok())
        .find(|ip| !ip.is_loopback())
        .map(|ip| format!("http://{ip}:{}", cfg.port))
}

fn link(event: &Event, base: &str) -> String {
    match event {
        Event::AgentIdle {
            machine,
            tmux: Some(tmux),
            ..
        }
        | Event::Pull {
            machine,
            tmux: Some(tmux),
            ..
        }
        | Event::LimitReset {
            machine,
            tmux: Some(tmux),
            ..
        } if !tmux.is_empty() => format!("{base}/term/{}/{}", segment(machine), segment(tmux)),
        _ => format!("{base}/"),
    }
}

fn segment(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn enabled(settings: &PhoneNotifications, event: &Event) -> bool {
    match event {
        Event::AgentIdle { .. } => settings.agent_waiting,
        Event::SessionEnded { .. } => settings.session_ended,
        Event::MachineDown { .. } | Event::MachineUp { .. } => settings.machines,
        Event::MemoryHigh { .. } => settings.memory,
        Event::Pull { change, .. } => match change {
            PullChange::CiFailed => settings.pull_ci_failed,
            PullChange::Conflicts => settings.pull_conflicts,
            PullChange::Ready => settings.pull_ready,
            PullChange::Merged => settings.pull_merged,
            PullChange::Closed => settings.pull_closed,
        },
        Event::LimitReset { .. } => settings.limit_reset,
    }
}

fn waiting_session(event: &Event) -> Option<&str> {
    match event {
        Event::AgentIdle { session_id, .. } => Some(session_id),
        _ => None,
    }
}

fn is_ready(event: &Event) -> bool {
    let Event::Pull { change, .. } = event else {
        return false;
    };
    *change == PullChange::Ready
}

// The pull request of an event as it is now, while it is open and has no newer commit.
fn still_open<'a>(view: &'a StateView, event: &Event) -> Option<&'a PullView> {
    let Event::Pull { pull, .. } = event else {
        return None;
    };
    let mut there = view.sessions.iter().filter_map(|s| s.pull.as_ref());
    there.find(|p| p.url == pull.url && p.head == pull.head && p.state == "open")
}

fn merged_list<'a>(event: &Event, due: &'a [List]) -> Option<&'a List> {
    let Event::Pull {
        pull,
        change: PullChange::Merged,
        ..
    } = event
    else {
        return None;
    };
    let key = pull_url(&pull.url);
    due.iter().find(|l| l.key == key)
}

fn ended_session(event: &Event) -> Option<&str> {
    match event {
        Event::SessionEnded { session_id, .. } => Some(session_id),
        _ => None,
    }
}

fn answered(view: &StateView, session_id: &str) -> bool {
    view.sessions
        .iter()
        .any(|s| s.id == session_id && s.activity == Activity::Active)
}

fn still_waiting(view: &StateView, session_id: &str) -> bool {
    view.sessions.iter().any(|s| {
        s.id == session_id
            && !s.stale
            && matches!(s.activity, Activity::Idle | Activity::Blocked)
            && view.machines.iter().any(|m| m.name == s.machine && m.up)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HostTerminal;
    use crate::deploy_steps::rules::pull_key;
    use crate::deploy_steps::{DeploySteps, Key, Origin, When, Work};
    use crate::pulls::{Ci, Mergeable};
    use crate::snapshot::Health;
    use crate::state::{AgentView, MachineView, SessionView};
    use chrono::Local;
    use std::path::Path;

    const BASE: &str = "http://100.64.0.10:4000";

    fn machine(name: &str, up: bool) -> MachineView {
        MachineView {
            name: name.into(),
            up,
            reason: (!up).then(|| "ssh timed out".to_string()),
            last_seen: None,
            local: false,
            health: None,
            accounts: Vec::new(),
            mesh_on: None,
        }
    }

    fn with_memory(name: &str, percent: u64) -> MachineView {
        MachineView {
            health: Some(Health {
                mem_total_kb: 1000,
                mem_used_kb: percent * 10,
                agent_kb: 0,
                user_kb: 0,
                limit_kb: 0,
                limit_used_kb: 0,
                load1: 0.0,
                cpus: 4,
                disk_total_kb: 0,
                disk_used_kb: 0,
            }),
            ..machine(name, true)
        }
    }

    fn session(id: &str, activity: Activity) -> SessionView {
        SessionView {
            merge_asked: None,
            driver: None,
            cwd: String::new(),
            pull_why: None,
            id: id.into(),
            machine: "devbox".into(),
            agent: "codex".into(),
            pid: 1,
            folder: "acme/api".into(),
            ticket: String::new(),
            branch: String::new(),
            activity,
            attachable: true,
            tmux: Some(id.into()),
            stale: false,
            ports: vec![],
            pull: None,
            path: String::new(),
            worktree: false,
            setup: None,
            stopped: None,
            review: None,
            resets: None,
        }
    }

    fn view(machines: Vec<MachineView>, sessions: Vec<SessionView>) -> StateView {
        StateView {
            agents: vec![AgentView {
                name: "codex".into(),
                label: "Codex".into(),
                read_only: true,
            }],
            default_agent: "codex".into(),
            machines,
            folders: vec![],
            sessions,
            ended: vec![],
            host_terminal: HostTerminal::None,
            mesh: None,
            server: None,
            proposals: 0,
            waiting: 0,
            runs_waiting: 0,
            reviews_waiting: 0,
        }
    }

    fn devbox(sessions: Vec<SessionView>) -> StateView {
        view(vec![machine("devbox", true)], sessions)
    }

    fn active() -> StateView {
        devbox(vec![session("s1", Activity::Active)])
    }

    fn idle() -> StateView {
        devbox(vec![session("s1", Activity::Idle)])
    }

    fn crowd(idle: u64) -> StateView {
        devbox(
            (0..101)
                .map(|i| {
                    let activity = if i < idle {
                        Activity::Idle
                    } else {
                        Activity::Active
                    };
                    session(&format!("s{i}"), activity)
                })
                .collect(),
        )
    }

    fn waiting_on(machine: &str, tmux: Option<&str>) -> Event {
        Event::AgentIdle {
            machine: machine.into(),
            session_id: "s1".into(),
            tmux: tmux.map(str::to_string),
            folder: "acme/api".into(),
            agent: "codex".into(),
        }
    }

    fn waiting_event() -> Event {
        waiting_on("devbox", Some("s1"))
    }

    fn ended_event() -> Event {
        Event::SessionEnded {
            machine: "devbox".into(),
            session_id: "s1".into(),
            folder: "acme/api".into(),
            agent: "codex".into(),
        }
    }

    fn down_event(reason: Option<&str>) -> Event {
        Event::MachineDown {
            machine: "laptop".into(),
            reason: reason.map(str::to_string),
        }
    }

    fn back_event() -> Event {
        Event::MachineUp {
            machine: "laptop".into(),
        }
    }

    fn memory_event() -> Event {
        Event::MemoryHigh {
            machine: "devbox".into(),
            percent: 96,
        }
    }

    struct Rig {
        phone: Phone,
        settings: PhoneNotifications,
        base: Option<&'static str>,
        t0: Instant,
    }

    impl Rig {
        fn new() -> Rig {
            let t0 = Instant::now();
            let phone = Phone::default();
            phone.inbox.page(None, 0, t0);
            Rig {
                phone,
                settings: PhoneNotifications::default(),
                base: Some(BASE),
                t0,
            }
        }

        fn observe(&self, view: &StateView, secs: u64) -> Vec<Push> {
            self.observe_due(view, secs, &[])
        }

        fn observe_due(&self, view: &StateView, secs: u64, due: &[List]) -> Vec<Push> {
            self.phone.observe(
                &self.settings,
                view,
                self.base,
                self.t0 + Duration::from_secs(secs),
                &HashSet::new(),
                due,
            )
        }
    }

    fn holding() -> Rig {
        let rig = Rig::new();
        rig.observe(&active(), 0);
        rig.observe(&idle(), 1);
        assert_eq!(rig.observe(&idle(), 21), vec![]);
        rig
    }

    fn kinds_sent(settings: PhoneNotifications) -> Vec<String> {
        let rig = Rig {
            settings,
            ..Rig::new()
        };
        let at = |laptop_up: bool, memory: u64, sessions: Vec<SessionView>| {
            view(
                vec![with_memory("devbox", memory), machine("laptop", laptop_up)],
                sessions,
            )
        };
        let active_s1 = || vec![session("s1", Activity::Active)];
        let idle_s1 = || vec![session("s1", Activity::Idle)];
        let steps = [
            (
                0,
                at(
                    true,
                    50,
                    vec![
                        session("s1", Activity::Active),
                        session("s2", Activity::Active),
                    ],
                ),
            ),
            (1, at(false, 96, active_s1())),
            (61, at(false, 96, active_s1())),
            (62, at(true, 96, idle_s1())),
            (82, at(true, 96, idle_s1())),
            (142, at(true, 96, idle_s1())),
        ];
        steps
            .iter()
            .flat_map(|(secs, view)| rig.observe(view, *secs))
            .map(|push| push.tags[0].clone())
            .collect()
    }

    fn fixture() -> Config {
        Config::load(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/yardbell.yml"
        )))
        .unwrap()
    }

    #[test]
    fn first_observation_sends_nothing() {
        let rig = Rig::new();
        let v = view(
            vec![machine("devbox", false), with_memory("laptop", 99)],
            vec![session("s1", Activity::Idle)],
        );
        assert_eq!(rig.observe(&v, 0), vec![]);
    }

    #[test]
    fn waiting_is_held_then_sent_when_still_idle() {
        let rig = Rig::new();
        assert_eq!(rig.observe(&active(), 0), vec![]);
        assert_eq!(rig.observe(&idle(), 1), vec![]);
        assert_eq!(rig.observe(&idle(), 21), vec![]);
        assert_eq!(rig.observe(&idle(), 140), vec![]);
        assert_eq!(
            rig.observe(&idle(), 141),
            vec![Push {
                title: "acme/api is waiting".into(),
                message: "Codex on devbox has been waiting for 2 minutes".into(),
                tags: vec!["hourglass_flowing_sand".into()],
                priority: 3,
                click: Some("http://100.64.0.10:4000/term/devbox/s1".into()),
            }]
        );
        assert_eq!(rig.observe(&idle(), 142), vec![]);
    }

    #[test]
    fn waiting_is_dropped_when_answered() {
        let rig = holding();
        assert_eq!(rig.observe(&active(), 141), vec![]);
        assert_eq!(rig.observe(&idle(), 142), vec![]);
    }

    #[test]
    fn waiting_is_dropped_when_answered_then_idle_again_before_due() {
        let rig = holding();
        assert_eq!(rig.observe(&active(), 60), vec![]);
        assert_eq!(rig.observe(&idle(), 125), vec![]);
        assert_eq!(rig.observe(&idle(), 141), vec![]);
        assert_eq!(rig.observe(&idle(), 145), vec![]);
        let pushes = rig.observe(&idle(), 265);
        assert_eq!(pushes.len(), 1);
        assert_eq!(pushes[0].title, "acme/api is waiting");
        assert_eq!(rig.observe(&idle(), 266), vec![]);
    }

    #[test]
    fn waiting_is_dropped_when_the_session_is_gone_or_stale() {
        let rig = holding();
        let titles: Vec<String> = rig
            .observe(&devbox(vec![]), 141)
            .into_iter()
            .map(|push| push.title)
            .collect();
        assert_eq!(titles, ["acme/api ended"]);

        let rig = holding();
        let stale = SessionView {
            cwd: String::new(),
            stale: true,
            ..session("s1", Activity::Idle)
        };
        assert_eq!(rig.observe(&devbox(vec![stale]), 141), vec![]);
    }

    #[test]
    fn waiting_is_dropped_when_the_machine_is_down_or_removed() {
        let rig = holding();
        let down = view(
            vec![machine("devbox", false)],
            vec![session("s1", Activity::Idle)],
        );
        assert_eq!(rig.observe(&down, 141), vec![]);

        let rig = holding();
        let removed = view(vec![], vec![session("s1", Activity::Idle)]);
        assert_eq!(rig.observe(&removed, 141), vec![]);
    }

    #[test]
    fn zero_wait_sends_at_once() {
        let mut rig = Rig::new();
        rig.settings.wait_minutes = 0;
        assert_eq!(rig.observe(&active(), 0), vec![]);
        assert_eq!(rig.observe(&idle(), 1), vec![]);
        assert_eq!(
            rig.observe(&idle(), 21),
            vec![Push {
                title: "acme/api is waiting".into(),
                message: "Codex on devbox finished or needs you".into(),
                tags: vec!["hourglass_flowing_sand".into()],
                priority: 3,
                click: Some("http://100.64.0.10:4000/term/devbox/s1".into()),
            }]
        );
        assert_eq!(rig.observe(&idle(), 22), vec![]);
    }

    #[test]
    fn a_second_waiting_event_replaces_the_first() {
        let rig = holding();
        assert_eq!(rig.observe(&active(), 30), vec![]);
        assert_eq!(rig.observe(&idle(), 31), vec![]);
        assert_eq!(rig.observe(&idle(), 51), vec![]);
        assert_eq!(rig.observe(&idle(), 141), vec![]);
        assert_eq!(rig.observe(&idle(), 170), vec![]);
        assert_eq!(rig.observe(&idle(), 171).len(), 1);
        assert_eq!(rig.observe(&idle(), 172), vec![]);
    }

    #[test]
    fn the_hold_cap_drops_the_earliest() {
        let mut rig = Rig::new();
        rig.settings.wait_minutes = 5;
        assert_eq!(rig.observe(&crowd(0), 0), vec![]);
        for n in 1..=121 {
            assert_eq!(rig.observe(&crowd(n.min(101)), n), vec![], "t({n})");
        }
        let clicks: Vec<String> = rig
            .observe(&crowd(101), 500)
            .into_iter()
            .filter_map(|push| push.click)
            .collect();
        let expected: Vec<String> = (1..=100)
            .map(|i| format!("{BASE}/term/devbox/s{i}"))
            .collect();
        assert_eq!(clicks, expected);
    }

    #[test]
    fn switches_silence_each_kind() {
        for wait_minutes in [1, 0] {
            let on = || PhoneNotifications {
                wait_minutes,
                ..PhoneNotifications::default()
            };
            let cases = [
                (
                    on(),
                    vec![
                        "warning",
                        "checkered_flag",
                        "red_circle",
                        "green_circle",
                        "hourglass_flowing_sand",
                    ],
                ),
                (
                    PhoneNotifications {
                        agent_waiting: false,
                        ..on()
                    },
                    vec!["warning", "checkered_flag", "red_circle", "green_circle"],
                ),
                (
                    PhoneNotifications {
                        session_ended: false,
                        ..on()
                    },
                    vec![
                        "warning",
                        "red_circle",
                        "green_circle",
                        "hourglass_flowing_sand",
                    ],
                ),
                (
                    PhoneNotifications {
                        machines: false,
                        ..on()
                    },
                    vec!["warning", "checkered_flag", "hourglass_flowing_sand"],
                ),
                (
                    PhoneNotifications {
                        memory: false,
                        ..on()
                    },
                    vec![
                        "checkered_flag",
                        "red_circle",
                        "green_circle",
                        "hourglass_flowing_sand",
                    ],
                ),
            ];
            for (settings, expected) in cases {
                assert_eq!(
                    kinds_sent(settings),
                    expected,
                    "wait_minutes {wait_minutes}"
                );
            }
        }
    }

    fn with_pull(state: &str, ci: Ci) -> StateView {
        let pull = PullView {
            forge: "github".into(),
            number: 12,
            url: "https://github.com/acme/api/pull/12".into(),
            title: "Fix login".into(),
            state: state.into(),
            draft: false,
            review: String::new(),
            ci,
            failed: vec![],
            head: "a".into(),
            base: "main".into(),
            mergeable: Mergeable::Unknown,
            risk: None,
            risk_why: None,
            tap_approves: false,
            ..Default::default()
        };
        view(
            vec![machine("devbox", true)],
            vec![SessionView {
                cwd: String::new(),
                pull: Some(pull),
                ..session("s1", Activity::Active)
            }],
        )
    }

    #[test]
    fn a_pull_request_change_is_sent_at_once_with_the_session_link() {
        let rig = Rig::new();
        rig.observe(&with_pull("open", Ci::Pending), 0);
        let pushes = rig.observe(&with_pull("open", Ci::Failing), 5);
        assert_eq!(pushes.len(), 1, "{pushes:?}");
        assert_eq!(pushes[0].title, "acme/api: CI failed on #12");
        assert_eq!(pushes[0].tags, ["x"]);
        assert_eq!(
            pushes[0].click.as_deref(),
            Some(&*format!("{BASE}/term/devbox/s1"))
        );
    }

    #[test]
    fn each_pull_request_change_has_its_own_switch() {
        let sent = |settings: PhoneNotifications, state: &str, ci: Ci| {
            let rig = Rig {
                settings,
                ..Rig::new()
            };
            rig.observe(&with_pull("open", Ci::Pending), 0);
            rig.observe(&with_pull(state, ci), 5).len()
        };
        let all = PhoneNotifications::default();
        assert_eq!(sent(all.clone(), "open", Ci::Failing), 1);
        assert_eq!(sent(all.clone(), "merged", Ci::Passing), 1);
        assert_eq!(sent(all.clone(), "closed", Ci::Passing), 1);
        let off = PhoneNotifications {
            pull_ci_failed: false,
            pull_merged: false,
            pull_closed: false,
            ..all
        };
        assert_eq!(sent(off.clone(), "open", Ci::Failing), 0);
        assert_eq!(sent(off.clone(), "merged", Ci::Passing), 0);
        assert_eq!(sent(off, "closed", Ci::Passing), 0);
    }

    fn green(head: &str, state: &str) -> StateView {
        let mut view = with_pull(state, Ci::Passing);
        let pull = view.sessions[0].pull.as_mut().unwrap();
        pull.head = head.into();
        pull.review = "approved".into();
        pull.mergeable = Mergeable::Clean;
        view
    }

    fn reviews(head: &str, review: Option<Review>) -> Reviews {
        let url = with_pull("open", Ci::Passing).sessions[0].pull.clone();
        let at = (url.unwrap().url, head.to_string());
        Some(review.into_iter().map(|r| (at.clone(), r)).collect())
    }

    fn told(pushes: &[Push]) -> Vec<&str> {
        pushes.iter().map(|p| p.message.as_str()).collect()
    }

    #[test]
    fn ready_to_merge_waits_for_yardbells_own_review() {
        let rig = Rig::new();
        rig.phone.set_reviews(reviews("a", Some(Review::Coming)));
        rig.observe(&with_pull("open", Ci::Pending), 0);
        assert_eq!(rig.observe(&green("a", "open"), 5), vec![]);
        assert_eq!(rig.observe(&green("a", "open"), 600), vec![]);
        let done = Review::Done("Its review found nothing".into());
        rig.phone.set_reviews(reviews("a", Some(done)));
        let pushes = rig.observe(&green("a", "open"), 605);
        assert_eq!(pushes[0].title, "acme/api: #12 is ready to merge");
        assert_eq!(
            told(&pushes),
            ["Fix login, on devbox. Its review found nothing"]
        );
        assert_eq!(rig.observe(&green("a", "open"), 610), vec![], "told once");
    }

    #[test]
    fn a_review_that_takes_too_long_or_never_comes_hides_nothing() {
        for (review, seconds) in [(Some(Review::Coming), 1800), (None, 30)] {
            let rig = Rig::new();
            rig.phone.set_reviews(reviews("a", review));
            rig.observe(&with_pull("open", Ci::Pending), 0);
            assert_eq!(rig.observe(&green("a", "open"), 5), vec![]);
            let later = rig.t0 + Duration::from_secs(seconds);
            rig.phone.inbox.page(None, 0, later);
            assert_eq!(rig.observe(&green("a", "open"), 4 + seconds), vec![]);
            assert_eq!(rig.observe(&green("a", "open"), 5 + seconds).len(), 1);
        }
    }

    #[test]
    fn one_that_is_not_ready_for_a_while_rings_once_when_it_is() {
        let rig = Rig::new();
        rig.phone.set_reviews(reviews("a", Some(Review::Coming)));
        rig.observe(&with_pull("open", Ci::Pending), 0);
        assert_eq!(rig.observe(&green("a", "open"), 5), vec![]);
        let done = Review::Done("Its review found nothing".into());
        rig.phone.set_reviews(reviews("a", Some(done)));
        let again = with_pull("open", Ci::Pending);
        assert_eq!(rig.observe(&again, 10), vec![], "its checks run again");
        let pushes = rig.observe(&green("a", "open"), 15);
        assert_eq!(
            told(&pushes),
            ["Fix login, on devbox. Its review found nothing"]
        );
    }

    #[test]
    fn without_automatic_reviews_ready_to_merge_is_told_at_once() {
        let rig = Rig::new();
        rig.observe(&with_pull("open", Ci::Pending), 0);
        let pushes = rig.observe(&green("a", "open"), 5);
        assert_eq!(told(&pushes), ["Fix login, on devbox"]);
    }

    #[test]
    fn a_newer_commit_or_a_merge_takes_the_place_of_ready_to_merge() {
        for (head, state, after) in [("b", "open", 0), ("a", "merged", 1)] {
            let rig = Rig::new();
            rig.phone.set_reviews(reviews("a", Some(Review::Coming)));
            rig.observe(&with_pull("open", Ci::Pending), 0);
            assert_eq!(rig.observe(&green("a", "open"), 5), vec![]);
            rig.phone.set_reviews(reviews(head, Some(Review::Coming)));
            assert_eq!(rig.observe(&green(head, state), 10).len(), after);
            let done = Review::Done("Its review found nothing".into());
            rig.phone.set_reviews(reviews("a", Some(done)));
            assert_eq!(rig.observe(&green(head, state), 15), vec![], "{state}");
        }
    }

    #[test]
    fn the_end_of_a_followed_session_is_left_to_who_finds_out_how_it_came() {
        let rig = Rig::new();
        let gone = devbox(vec![session("s2", Activity::Idle)]);
        let both = devbox(vec![
            session("s1", Activity::Active),
            session("s2", Activity::Idle),
        ]);
        let at = |secs: u64| rig.t0 + Duration::from_secs(secs);
        let followed = HashSet::from(["s1".to_string()]);
        let see = |view: &StateView, secs: u64| {
            rig.phone
                .observe(&rig.settings, view, rig.base, at(secs), &followed, &[])
        };
        assert_eq!(see(&both, 0), vec![]);
        assert_eq!(see(&gone, 5), vec![], "not told yet");
        assert_eq!(rig.phone.end_of("s1").unwrap().title, "acme/api ended");
        assert_eq!(rig.phone.end_of("s1"), None, "taken once");
        assert_eq!(see(&devbox(vec![]), 10)[0].title, "acme/api ended");
    }

    #[test]
    fn pull_request_switches_start_on() {
        let p = PhoneNotifications::default();
        assert!(
            p.pull_ci_failed && p.pull_conflicts && p.pull_ready && p.pull_merged && p.pull_closed
        );
    }

    #[test]
    fn nothing_is_kept_while_no_app_listens() {
        let rig = Rig {
            phone: Phone::default(),
            ..Rig::new()
        };
        rig.observe(&active(), 0);
        rig.observe(&idle(), 1);
        assert_eq!(rig.observe(&idle(), 21), vec![]);
        rig.phone
            .inbox
            .page(None, 0, rig.t0 + Duration::from_secs(30));
        assert_eq!(rig.observe(&idle(), 141), vec![]);
    }

    #[test]
    fn held_waiting_follows_the_settings_at_release() {
        let mut rig = holding();
        rig.settings.agent_waiting = false;
        assert_eq!(rig.observe(&idle(), 141), vec![]);

        let mut rig = holding();
        rig.settings.agent_waiting = false;
        assert_eq!(rig.observe(&idle(), 60), vec![]);
        rig.settings.agent_waiting = true;
        assert_eq!(rig.observe(&idle(), 141).len(), 1);
    }

    #[test]
    fn held_waiting_keeps_the_minutes_it_was_held_with() {
        for changed_to in [10, 0] {
            let mut rig = holding();
            rig.settings.wait_minutes = changed_to;

            let messages: Vec<String> = rig
                .observe(&idle(), 141)
                .into_iter()
                .map(|push| push.message)
                .collect();

            assert_eq!(
                messages,
                ["Codex on devbox has been waiting for 2 minutes"],
                "wait_minutes changed to {changed_to}"
            );
        }
    }

    #[test]
    fn new_events_come_first_then_released_entries_in_due_order() {
        use Activity::{Active, Idle};
        let mut rig = Rig::new();
        let both = |laptop_up: bool, s1: Activity, s2: Activity| {
            view(
                vec![machine("devbox", true), machine("laptop", laptop_up)],
                vec![session("s1", s1), session("s2", s2)],
            )
        };
        rig.observe(&both(true, Active, Active), 0);
        rig.observe(&both(true, Idle, Active), 1);
        rig.observe(&both(true, Idle, Active), 21);
        rig.settings.wait_minutes = 1;
        rig.observe(&both(true, Idle, Idle), 30);
        rig.observe(&both(true, Idle, Idle), 50);
        rig.observe(&both(false, Idle, Idle), 51);

        let clicks: Vec<Option<String>> = rig
            .observe(&both(false, Idle, Idle), 145)
            .into_iter()
            .map(|push| push.click)
            .collect();

        assert_eq!(
            clicks,
            [
                Some(format!("{BASE}/")),
                Some(format!("{BASE}/term/devbox/s2")),
                Some(format!("{BASE}/term/devbox/s1")),
            ]
        );
    }

    #[test]
    fn push_fields_match_the_table() {
        let expect = |title: &str, message: &str, tag: &str, priority, click: &str| Push {
            title: title.into(),
            message: message.into(),
            tags: vec![tag.into()],
            priority,
            click: Some(click.into()),
        };
        let home = format!("{BASE}/");
        let cases = [
            (
                waiting_event(),
                expect(
                    "acme/api is waiting",
                    "Codex on devbox has been waiting for 2 minutes",
                    "hourglass_flowing_sand",
                    3,
                    &format!("{BASE}/term/devbox/s1"),
                ),
            ),
            (
                ended_event(),
                expect(
                    "acme/api ended",
                    "Codex on devbox",
                    "checkered_flag",
                    2,
                    &home,
                ),
            ),
            (
                down_event(Some("ssh timed out")),
                expect("laptop is down", "ssh timed out", "red_circle", 4, &home),
            ),
            (
                down_event(None),
                expect("Yardbell", "laptop is down", "red_circle", 4, &home),
            ),
            (
                back_event(),
                expect("Yardbell", "laptop is back", "green_circle", 3, &home),
            ),
            (
                memory_event(),
                expect("Yardbell", "devbox memory at 96%", "warning", 4, &home),
            ),
        ];
        let v = devbox(vec![]);
        for (event, expected) in cases {
            assert_eq!(push_for(&event, &v, Some(BASE), 2), expected);
        }
    }

    #[test]
    fn click_link_encodes_each_segment() {
        let click = |machine: &str, tmux: &str| {
            push_for(
                &waiting_on(machine, Some(tmux)),
                &devbox(vec![]),
                Some(BASE),
                2,
            )
            .click
        };
        assert_eq!(
            click("dev box", "a b/ü").as_deref(),
            Some("http://100.64.0.10:4000/term/dev%20box/a%20b%2F%C3%BC")
        );
        assert_eq!(
            click("dev-box.1", "Eng_1~x").as_deref(),
            Some("http://100.64.0.10:4000/term/dev-box.1/Eng_1~x")
        );
    }

    #[test]
    fn a_waiting_session_without_a_tmux_name_links_to_the_dashboard() {
        for tmux in [None, Some("")] {
            let push = push_for(&waiting_on("devbox", tmux), &devbox(vec![]), Some(BASE), 2);
            assert_eq!(push.click.as_deref(), Some("http://100.64.0.10:4000/"));
        }
    }

    #[test]
    fn click_is_left_out_without_a_base() {
        let v = devbox(vec![]);
        for event in [
            waiting_event(),
            ended_event(),
            down_event(None),
            back_event(),
            memory_event(),
        ] {
            assert_eq!(push_for(&event, &v, None, 2).click, None);
        }

        let mut rig = holding();
        rig.base = None;
        let pushes = rig.observe(&idle(), 141);
        assert_eq!(pushes.len(), 1);
        assert_eq!(pushes[0].click, None);
    }

    #[test]
    fn base_url_uses_the_first_non_loopback_address() {
        let mut cfg = fixture();
        assert_eq!(base_url(&cfg).as_deref(), Some("http://100.64.0.10:4000"));

        cfg.listen_ip = Some("100.64.0.99".into());
        cfg.port = 4100;
        assert_eq!(base_url(&cfg).as_deref(), Some("http://100.64.0.99:4100"));

        cfg.listen_ip = None;
        cfg.machines[0].mesh_ip = None;
        assert_eq!(base_url(&cfg), None);
    }

    const PULL: &str = "https://github.com/acme/api/pull/12";

    fn on_pull() -> Key {
        Key::Pull {
            url: pull_key(PULL).unwrap(),
        }
    }

    fn eng_12() -> Work {
        Work {
            ticket: "ENG-12".into(),
            ..Work::default()
        }
    }

    fn store(dir: &tempfile::TempDir) -> DeploySteps {
        DeploySteps::load(dir.path().join("deploy-steps.json"))
    }

    fn with_steps(
        dir: &tempfile::TempDir,
        key: &Key,
        work: &Work,
        steps: &[(&str, When)],
    ) -> DeploySteps {
        let store = store(dir);
        for (text, when) in steps {
            let added = store.add(key, work, *text, Some(*when), &Origin::You, Local::now());
            added.unwrap();
        }
        store
    }

    fn on_pull_steps(dir: &tempfile::TempDir, steps: &[(&str, When)]) -> DeploySteps {
        with_steps(dir, &on_pull(), &eng_12(), steps)
    }

    const BEFORE: (&str, When) = ("add PAYMENTS_KEY to production", When::Before);
    const AFTER: (&str, When) = ("run `bin/rails orders:backfill` once", When::After);

    fn sent(pushes: &[Push]) -> Vec<(&str, &str)> {
        pushes
            .iter()
            .map(|p| (p.title.as_str(), p.message.as_str()))
            .collect()
    }

    #[test]
    fn a_merged_alert_carries_the_deploy_steps_and_opens_now() {
        let dir = tempfile::tempdir().unwrap();
        let store = on_pull_steps(&dir, &[BEFORE, AFTER]);
        let rig = Rig::new();
        let open = with_pull("open", Ci::Passing);
        assert_eq!(rig.observe_due(&open, 0, &[]), vec![]);
        let merged = with_pull("merged", Ci::Passing);
        steps::from_view(&store, &merged, Local::now());
        let due = steps::to_tell(&store, &merged, Local::now());
        let pushes = rig.observe_due(&merged, 5, &due);
        assert_eq!(pushes.len(), 1, "{pushes:?}");
        assert_eq!(pushes[0].title, "acme/api: #12 was merged");
        assert_eq!(
            pushes[0].message,
            "Fix login, on devbox. 2 deploy steps to do (1 before the deploy)"
        );
        assert_eq!(pushes[0].click.as_deref(), Some(&*format!("{BASE}/ui/now")));
        assert_eq!(pushes[0].priority, 4);

        let due = steps::to_tell(&store, &merged, Local::now());
        assert_eq!(due, vec![], "told once");
        assert_eq!(rig.observe_due(&merged, 10, &due), vec![]);
    }

    #[test]
    fn with_merged_alerts_off_the_deploy_steps_switch_sends_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let store = on_pull_steps(&dir, &[AFTER]);
        let mut rig = Rig::new();
        rig.settings.pull_merged = false;
        rig.observe_due(&with_pull("open", Ci::Passing), 0, &[]);
        let merged = with_pull("merged", Ci::Passing);
        steps::from_view(&store, &merged, Local::now());
        let due = steps::to_tell(&store, &merged, Local::now());
        let pushes = rig.observe_due(&merged, 5, &due);
        assert_eq!(
            sent(&pushes),
            [("Deploy steps to do", "ENG-12 merged: 1 deploy step to do.")]
        );
        assert_eq!(pushes[0].tags, ["clipboard"]);
        assert_eq!(pushes[0].priority, 3, "nothing waits before the deploy");
        assert_eq!(pushes[0].click.as_deref(), Some(&*format!("{BASE}/ui/now")));

        rig.settings.deploy_steps = false;
        assert_eq!(steps::own(&rig.settings, &due[0], rig.base), None);
    }

    #[test]
    fn a_due_list_waits_while_the_view_still_shows_it_open() {
        let dir = tempfile::tempdir().unwrap();
        let store = on_pull_steps(&dir, &[AFTER]);
        store.merged(PULL, "", Local::now()).unwrap();
        let open = with_pull("open", Ci::Passing);
        assert_eq!(steps::to_tell(&store, &open, Local::now()), vec![]);
        assert_eq!(store.list_of(&on_pull()).unwrap().alerted, "");
        let merged = with_pull("merged", Ci::Passing);
        let told = steps::to_tell(&store, &merged, Local::now());
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].key, on_pull());
    }

    #[test]
    fn the_tag_alert_names_the_open_step_before_the_deploy() {
        let dir = tempfile::tempdir().unwrap();
        let secret = "opensesame42";
        let words = format!("sign in once with {secret}");
        let store = on_pull_steps(&dir, &[(&words, When::Before), AFTER]);
        let list = store.list_of(&on_pull()).unwrap();
        let saved = [secret.to_string()];
        let push = steps::live(&list, "v1.4.0", &saved, Some(BASE)).unwrap();
        assert_eq!(push.title, "Deploy steps to do");
        assert_eq!(
            push.message,
            "ENG-12 is in v1.4.0 and \"sign in once with (hidden)\" is not done."
        );
        assert_eq!((push.tags, push.priority), (vec!["warning".to_string()], 4));
        assert_eq!(push.click, Some(format!("{BASE}/ui/now")));

        store
            .add(
                &on_pull(),
                &eng_12(),
                BEFORE.0,
                Some(When::Before),
                &Origin::You,
                Local::now(),
            )
            .unwrap();
        let list = store.list_of(&on_pull()).unwrap();
        let push = steps::live(&list, "v1.4.0", &saved, Some(BASE)).unwrap();
        assert_eq!(
            push.message,
            "ENG-12 is in v1.4.0 and \"sign in once with (hidden)\" and 1 more are not done."
        );

        let dir = tempfile::tempdir().unwrap();
        let after_only = on_pull_steps(&dir, &[AFTER]);
        let list = after_only.list_of(&on_pull()).unwrap();
        assert_eq!(steps::live(&list, "v1.4.0", &saved, Some(BASE)), None);
    }

    #[test]
    fn a_default_branch_list_alerts_when_its_session_ends() {
        let dir = tempfile::tempdir().unwrap();
        let key = Key::Session {
            machine: "devbox".into(),
            path: "/r/api".into(),
            branch: "main".into(),
        };
        let work = Work {
            branch: "main".into(),
            on_default: true,
            ..Work::default()
        };
        let store = with_steps(&dir, &key, &work, &[AFTER]);
        let nobody = devbox(vec![]);
        assert_eq!(steps::to_tell(&store, &nobody, Local::now()), vec![]);
        store.session_ended(&key, Local::now()).unwrap();
        let due = steps::to_tell(&store, &nobody, Local::now());
        let rig = Rig::new();
        let pushes = rig.observe_due(&nobody, 0, &due);
        assert_eq!(
            sent(&pushes),
            [(
                "Deploy steps to do",
                "The session on main ended: 1 deploy step to do."
            )]
        );
        let pull_merged_only = PhoneNotifications {
            deploy_steps: false,
            pull_merged: true,
            ..PhoneNotifications::default()
        };
        assert_eq!(steps::own(&pull_merged_only, &due[0], Some(BASE)), None);
    }

    #[test]
    fn a_merge_the_view_shows_makes_its_list_due() {
        let dir = tempfile::tempdir().unwrap();
        let store = on_pull_steps(&dir, &[AFTER]);
        steps::from_view(&store, &with_pull("open", Ci::Passing), Local::now());
        assert!(!store.list_of(&on_pull()).unwrap().is_due());
        let merged = with_pull("merged", Ci::Passing);
        steps::from_view(&store, &merged, Local::now());
        let list = store.list_of(&on_pull()).unwrap();
        assert!(list.is_due());
        assert!(!list.merged.is_empty());
        let later = Local::now() + chrono::Duration::minutes(5);
        steps::from_view(&store, &merged, later);
        assert_eq!(store.lists(), vec![list], "a second look changes nothing");
    }
}
