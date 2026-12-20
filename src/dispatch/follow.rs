use super::review::ReviewOf;
use crate::config::Machine;
use crate::sessions::Sessions;
use crate::snapshot::Activity;
use crate::state::StateView;
use crate::turns::Turn;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SCREEN_LINES: usize = 14;
pub(super) const SAID_CHARS: usize = 4000;
const LOOK_SECONDS: i64 = 30;
const PAUSE_SECONDS: i64 = 600;
const START_SECONDS: i64 = 120;
const OPTION_LINES: usize = 25;
const RULE_WIDTH: usize = 20;

// A session Dispatch started, and the state it was last seen in, so a change can be reported in
// the conversation that started it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tracked {
    pub machine: String,
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub last: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ReviewOf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<Pause>,
    // When Dispatch started it. Empty for one that was there before.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub since: String,
}

// Its agent ended a turn and waits for something it left running, such as a test suite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pause {
    pub since: String,
    pub looked: String,
    pub on: Vec<String>,
    // It waited so long that its card came anyway.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
}

// What was read of a session: what its agent itself reported last, and its screen.
#[derive(Debug, Clone, Default)]
pub struct Heard {
    pub turn: Option<Turn>,
    pub screen: String,
}

impl Heard {
    pub async fn of(sessions: &Sessions, m: &Machine, name: &str, lines: u32) -> Heard {
        Heard {
            turn: sessions.turn(m, name).await,
            screen: sessions.read(m, name, lines).await.unwrap_or_default(),
        }
    }

    // The agent's own words come first: a long answer does not fit on its screen.
    pub(super) fn find<T>(&self, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        let own = self.turn.as_ref().and_then(|t| parse(&t.text));
        own.or_else(|| parse(&self.screen))
    }

    // The review its agent reported last, not one that is only still on its screen.
    pub fn review(&self) -> Option<Value> {
        let text = &self.turn.as_ref()?.text;
        super::review::parse(text).map(|report| report.to_json())
    }

    pub(super) fn said(&self) -> Option<String> {
        let text = self.turn.as_ref()?.text.trim();
        (!text.is_empty()).then(|| crate::pulls::clip(text, SAID_CHARS))
    }
}

impl From<&str> for Heard {
    fn from(screen: &str) -> Heard {
        Heard {
            turn: None,
            screen: screen.into(),
        }
    }
}

fn older(stamp: &str, at: DateTime<Local>, seconds: i64) -> bool {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .is_none_or(|then| at.signed_duration_since(then).num_seconds() >= seconds)
}

impl Tracked {
    pub(super) fn is(&self, machine: &str, name: &str) -> bool {
        self.machine == machine && self.name == name
    }

    // A session can take a while to show up after its start, which does not mean that it is over.
    pub(super) fn starting(&self, at: DateTime<Local>) -> bool {
        self.last.is_empty() && !older(&self.since, at, START_SECONDS)
    }

    // An agent that left a command running goes on by itself when it ends, so it is waited for.
    // A server never ends, so that wait has a limit.
    pub(super) fn waits(
        &mut self,
        turn: Option<&Turn>,
        finished: bool,
        at: DateTime<Local>,
    ) -> bool {
        let before = self.paused.take();
        let on = match (turn, &before) {
            (Some(turn), _) if turn.paused() && !finished => turn.waits_for(),
            (None, Some(before)) => before.on.clone(),
            _ => return false,
        };
        let same = before.filter(|p| p.on == on);
        let since = same
            .as_ref()
            .map_or_else(|| at.to_rfc3339(), |p| p.since.clone());
        let told = same.is_some_and(|p| p.told) || older(&since, at, PAUSE_SECONDS);
        self.paused = Some(Pause {
            since,
            looked: at.to_rfc3339(),
            on,
            told,
        });
        !told
    }

    pub(super) fn heard(
        &mut self,
        change: &Change,
        turn: Option<&Turn>,
        finished: bool,
        at: DateTime<Local>,
    ) -> bool {
        if change.state != "idle" {
            self.paused = None;
            return true;
        }
        let reported = turn.is_some() || self.paused.is_some();
        !self.waits(turn, finished, at) && (reported || !change.look)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub conversation: String,
    pub machine: String,
    pub name: String,
    pub path: String,
    pub state: &'static str,
    pub review: Option<ReviewOf>,
    // Nothing on its screen changed, so only a report from the agent itself is news. An ended
    // session with it was never seen, so it has to be looked for first.
    pub look: bool,
}

pub fn started(v: &Value) -> Option<Tracked> {
    Some(Tracked {
        machine: v["machine"].as_str()?.to_string(),
        name: v["name"].as_str()?.to_string(),
        path: v["path"].as_str().unwrap_or_default().to_string(),
        last: String::new(),
        review: None,
        paused: None,
        since: String::new(),
    })
}

pub(super) fn state_now(t: &Tracked, view: &StateView) -> Option<&'static str> {
    let session = view
        .sessions
        .iter()
        .find(|s| !s.stale && s.machine == t.machine && s.tmux.as_deref() == Some(t.name.as_str()));
    if let Some(s) = session {
        return Some(match s.activity {
            Activity::Blocked => "blocked",
            Activity::Active => "working",
            Activity::Idle => "idle",
        });
    }
    let up = view.machines.iter().any(|m| m.name == t.machine && m.up);
    up.then_some("ended")
}

// A session is worth a message when it starts waiting for an answer, goes quiet after working
// (it finished, or wants the next instruction), or ends. The first sighting only sets the state,
// except a session that is already waiting. One that is first seen quiet, or whose agent waits for
// its own command, is looked at again, because only its agent can say whether it is done.
pub fn changes(
    conversation: &str,
    tracked: &mut [Tracked],
    view: &StateView,
    at: DateTime<Local>,
) -> Vec<Change> {
    let mut out = Vec::new();
    for t in tracked.iter_mut() {
        if t.last == "ended" {
            continue;
        }
        let Some(now) = state_now(t, view) else {
            continue;
        };
        if now == "ended" && t.starting(at) {
            continue;
        }
        let never_seen = now == "ended" && t.last.is_empty() && !t.since.is_empty();
        let report = match now {
            "blocked" => t.last != "blocked",
            "idle" => t.last == "working" || t.last == "blocked",
            "ended" => !t.last.is_empty(),
            _ => false,
        };
        if now != "idle" {
            t.paused = None;
        }
        let look = never_seen
            || now == "idle"
                && !report
                && match &mut t.paused {
                    Some(p) if p.told || !older(&p.looked, at, LOOK_SECONDS) => false,
                    Some(p) => {
                        p.looked = at.to_rfc3339();
                        true
                    }
                    None => t.last.is_empty(),
                };
        if report || look {
            out.push(Change {
                conversation: conversation.to_string(),
                machine: t.machine.clone(),
                name: t.name.clone(),
                path: t.path.clone(),
                state: now,
                review: t.review.clone(),
                look,
            });
        }
        t.last = now.to_string();
    }
    out
}

fn written(screen: &str) -> Vec<&str> {
    screen
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect()
}

pub fn tail(screen: &str, lines: usize) -> String {
    let kept = written(screen);
    kept[kept.len().saturating_sub(lines)..].join("\n")
}

// A numbered choice an agent shows when it asks for permission, such as "❯ 1. Yes".
fn choice(line: &str) -> Option<(&str, &str)> {
    let text = line.trim().trim_start_matches(['❯', '>', '›']).trim();
    let (key, label) = text.split_once(". ")?;
    let label = beside_preview(label);
    let numbered = key.len() == 1 && key.chars().all(|c| c.is_ascii_digit());
    (numbered && !label.is_empty()).then_some((key, label))
}

fn options(lines: &[&str]) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (key, label) in lines.iter().copied().filter_map(choice) {
        found.retain(|(k, _)| k != key);
        found.push((key.to_string(), label.to_string()));
    }
    found.sort();
    found
}

// Claude draws a line across the terminal above what it asks.
fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.chars().count() >= RULE_WIDTH && line.chars().all(|c| c == '─')
}

// What an agent asks, whole, with its choices. A list of steps further up is not among them.
pub(crate) fn question(screen: &str) -> (String, Vec<(String, String)>) {
    let lines = written(screen);
    let end = |count: usize| lines.len().saturating_sub(count);
    let is_first = |l: &&str| choice(l).is_some_and(|(key, _)| key == "1");
    let last = lines.iter().rposition(|l| choice(l).is_some());
    let first = last
        .filter(|at| *at >= end(OPTION_LINES))
        .and_then(|at| lines[..=at].iter().rposition(is_first));
    let Some(first) = first else {
        return (
            tail(screen, SCREEN_LINES),
            options(&lines[end(OPTION_LINES)..]),
        );
    };
    let from = match lines[..first].iter().rposition(|l| is_rule(l)) {
        Some(rule) => rule + 1,
        None => first.saturating_sub(SCREEN_LINES),
    };
    (
        lines[from.min(end(SCREEN_LINES))..].join("\n"),
        options(&lines[first..]),
    )
}

// A question with a preview draws the preview box to the right of the choices, on the same lines.
fn beside_preview(label: &str) -> &str {
    let gap = label.find("   ").unwrap_or(label.len());
    let label = &label[..gap];
    let border = label
        .find(|c| ('\u{2500}'..='\u{257f}').contains(&c))
        .unwrap_or(label.len());
    label[..border].trim()
}

pub fn event(change: &Change, heard: &Heard) -> Value {
    let (screen, options) = match change.state {
        "blocked" => question(&heard.screen),
        _ => (tail(&heard.screen, SCREEN_LINES), Vec::new()),
    };
    let options: Vec<Value> = options
        .into_iter()
        .map(|(key, label)| json!({ "key": key, "label": label }))
        .collect();
    let mut card = json!({
        "role": "session",
        "machine": change.machine,
        "name": change.name,
        "path": change.path,
        "state": change.state,
        "screen": screen,
        "options": options,
        "at": chrono::Local::now().to_rfc3339(),
    });
    if change.review.is_some() {
        card["review"] = json!(true);
    }
    if change.state != "blocked" {
        if let Some(said) = heard.said() {
            card["said"] = json!(said);
        }
    }
    if let Some(turn) = heard
        .turn
        .as_ref()
        .filter(|t| change.state == "idle" && t.paused())
    {
        card["running"] = json!(turn.waits_for());
    }
    card
}

#[cfg(test)]
mod tests {
    use super::{changes as changes_at, *};
    use crate::config::HostTerminal;
    use crate::state::{MachineView, SessionView};

    fn changes(conversation: &str, tracked: &mut [Tracked], view: &StateView) -> Vec<Change> {
        changes_at(conversation, tracked, view, Local::now())
    }

    fn view(sessions: Vec<(&str, Activity)>, up: bool) -> StateView {
        StateView {
            agents: vec![],
            default_agent: "claude".into(),
            machines: vec![MachineView {
                name: "hp".into(),
                up,
                reason: None,
                last_seen: None,
                local: true,
                health: None,
                accounts: Vec::new(),
                mesh_on: None,
            }],
            folders: vec![],
            sessions: sessions
                .into_iter()
                .map(|(name, activity)| SessionView {
                    merge_asked: None,
                    driver: None,
                    cwd: String::new(),
                    pull_why: None,
                    id: name.into(),
                    machine: "hp".into(),
                    agent: "claude".into(),
                    pid: 1,
                    folder: "app".into(),
                    ticket: "-".into(),
                    branch: "main".into(),
                    activity,
                    attachable: true,
                    tmux: Some(name.into()),
                    stale: false,
                    ports: vec![],
                    pull: None,
                    path: String::new(),
                    worktree: false,
                    setup: None,
                    stopped: None,
                    review: None,
                    resets: None,
                })
                .collect(),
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

    fn tracked() -> Vec<Tracked> {
        vec![Tracked {
            machine: "hp".into(),
            name: "hp-app".into(),
            path: "/r/app".into(),
            last: String::new(),
            review: None,
            paused: None,
            since: String::new(),
        }]
    }

    fn states(list: &[Change]) -> Vec<&str> {
        list.iter().map(|c| c.state).collect()
    }

    #[test]
    fn a_start_result_is_tracked() {
        let t = started(&json!({ "machine": "hp", "name": "hp-app", "path": "/r/app" })).unwrap();
        assert_eq!(
            (t.machine.as_str(), t.name.as_str(), t.path.as_str()),
            ("hp", "hp-app", "/r/app")
        );
        assert_eq!(started(&Value::Null), None);
        assert_eq!(started(&json!({ "error": "x" })), None);
    }

    #[test]
    fn finishing_waiting_and_ending_are_reported_once() {
        let mut t = tracked();
        assert!(changes("c", &mut t, &view(vec![("hp-app", Activity::Active)], true)).is_empty());
        assert!(changes("c", &mut t, &view(vec![("hp-app", Activity::Active)], true)).is_empty());
        assert_eq!(
            states(&changes(
                "c",
                &mut t,
                &view(vec![("hp-app", Activity::Blocked)], true)
            )),
            ["blocked"]
        );
        assert!(changes(
            "c",
            &mut t,
            &view(vec![("hp-app", Activity::Blocked)], true)
        )
        .is_empty());
        assert_eq!(
            states(&changes(
                "c",
                &mut t,
                &view(vec![("hp-app", Activity::Idle)], true)
            )),
            ["idle"]
        );
        assert!(changes("c", &mut t, &view(vec![("hp-app", Activity::Idle)], true)).is_empty());
        assert!(
            changes("c", &mut t, &view(vec![], false)).is_empty(),
            "a machine that is down says nothing"
        );
        assert_eq!(
            states(&changes("c", &mut t, &view(vec![], true))),
            ["ended"]
        );
        assert!(changes("c", &mut t, &view(vec![], true)).is_empty());
    }

    #[test]
    fn a_session_already_waiting_is_reported_at_first_sight() {
        let mut t = tracked();
        assert_eq!(
            states(&changes(
                "c",
                &mut t,
                &view(vec![("hp-app", Activity::Blocked)], true)
            )),
            ["blocked"]
        );
        let mut quiet = tracked();
        let seen = changes(
            "c",
            &mut quiet,
            &view(vec![("hp-app", Activity::Idle)], true),
        );
        assert!(seen.iter().all(|c| c.look), "no news by itself");
    }

    #[test]
    fn permission_choices_are_read_from_the_screen() {
        let screen = " Do you want to proceed?\n ❯ 1. Yes\n   2. Yes, and don't ask again for rm\n   3. No, and tell Claude what to do differently (esc)\n\n Esc to cancel";
        assert_eq!(
            options(&written(screen)),
            [
                ("1".to_string(), "Yes".to_string()),
                (
                    "2".to_string(),
                    "Yes, and don't ask again for rm".to_string()
                ),
                (
                    "3".to_string(),
                    "No, and tell Claude what to do differently (esc)".to_string()
                ),
            ]
        );
        assert!(options(&written("1. step one in a plan\nsome text")).len() == 1);
        assert!(options(&["nothing to pick"]).is_empty());
    }

    #[test]
    fn choices_stop_where_a_preview_box_beside_them_starts() {
        let screen = "❯ 1. Allow bin/dev up here        ┌──────────────────┐\n  2. Run on hp over ssh           │ Running now:     │\n  3. You run them, I wait         │   rails-1        │\n  4. Reuse the shared             │   vite-1         │\n    container                     └──────────────────┘\n  5. Two words│ tight border";
        let labels: Vec<String> = options(&written(screen))
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            labels,
            [
                "Allow bin/dev up here",
                "Run on hp over ssh",
                "You run them, I wait",
                "Reuse the shared",
                "Two words"
            ]
        );
    }

    fn asked(screen: &str) -> (String, Vec<String>) {
        let mut one = [followed("working")];
        let blocked = view(vec![("hp-app", Activity::Blocked)], true);
        let change = changes_at("c", &mut one, &blocked, after(0)).pop().unwrap();
        let card = event(&change, &screen.into());
        let labels = card["options"].as_array().unwrap().iter();
        (
            card["screen"].as_str().unwrap().to_string(),
            labels
                .map(|o| o["label"].as_str().unwrap().into())
                .collect(),
        )
    }

    fn long_question(above: &str) -> String {
        let choices: String = ["Postgres", "SQLite", "MySQL", "Type something.", "Chat"]
            .iter()
            .enumerate()
            .map(|(i, name)| format!("  {}. {name}\n{}", i + 1, "     Why it fits.\n".repeat(6)))
            .collect();
        format!("● The plan:\n  1. Add the table\n  2. Fill it\n  6. Ship it\n{above} Database\n\nWhich one should the app use?\n\n{choices}\nEnter to select")
    }

    #[test]
    fn a_long_question_is_kept_whole_with_every_choice() {
        let (screen, choices) = asked(&long_question(&format!("\n{}\n", "─".repeat(60))));
        assert!(screen.starts_with(" Database\nWhich one should the app use?\n  1. Postgres"));
        assert!(screen.ends_with("Enter to select"));
        assert_eq!(
            choices,
            ["Postgres", "SQLite", "MySQL", "Type something.", "Chat"],
            "and none of the plan above it"
        );
    }

    #[test]
    fn a_question_without_a_line_above_it_keeps_a_screenful_before_its_choices() {
        let (screen, choices) = asked(&long_question(""));
        assert!(screen.contains("Which one should the app use?"));
        assert_eq!(choices.len(), 5);
        let far = format!("{}{}", "older output\n".repeat(30), long_question(""));
        assert_eq!(asked(&far).0.matches("older output").count(), 8);
    }

    #[test]
    fn a_short_question_keeps_as_much_of_the_screen_as_any_card() {
        let rule = "─".repeat(60);
        let ask = " Bash command\n rm -rf build\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n Esc to cancel";
        let screen = format!("{}{rule}\n{ask}", "older output\n".repeat(30));
        let (shown, choices) = asked(&screen);
        assert_eq!(shown.lines().count(), SCREEN_LINES);
        assert!(shown.ends_with(ask));
        assert_eq!(choices, ["Yes", "No"]);
        let tall = format!("{screen}{}", "\n".repeat(40));
        assert_eq!(asked(&tall), (shown, choices), "empty rows below it");
    }

    #[test]
    fn the_tail_keeps_the_last_lines_with_text() {
        assert_eq!(tail("a\n\nb\nc\n\n", 2), "b\nc");
    }

    fn turn(text: &str, running: &[&str]) -> Turn {
        Turn {
            text: text.into(),
            running: running.iter().map(|r| r.to_string()).collect(),
            resumes: false,
        }
    }

    fn followed(last: &str) -> Tracked {
        Tracked {
            last: last.into(),
            ..started(&json!({ "machine": "hp", "name": "hp-app" })).unwrap()
        }
    }

    fn idle() -> StateView {
        view(vec![("hp-app", Activity::Idle)], true)
    }

    fn after(seconds: i64) -> DateTime<Local> {
        DateTime::parse_from_rfc3339("2026-12-19T12:00:00+00:00")
            .unwrap()
            .with_timezone(&Local)
            + chrono::Duration::seconds(seconds)
    }

    // What one quiet session gives on a round, and whether it is news.
    fn round(t: &mut Tracked, turn: Option<&Turn>, at: DateTime<Local>) -> Option<bool> {
        let mut one = [t.clone()];
        let change = changes_at("c", &mut one, &idle(), at).pop();
        let news = change.map(|c| one[0].heard(&c, turn, false, at));
        let [seen] = one;
        *t = seen;
        news
    }

    #[test]
    fn a_session_that_is_not_there_yet_is_not_over() {
        let begun = || Tracked {
            since: after(0).to_rfc3339(),
            ..followed("")
        };
        let none = view(vec![], true);
        let working = view(vec![("hp-app", Activity::Active)], true);
        let mut late = [begun()];
        assert!(changes_at("c", &mut late, &none, after(60)).is_empty());
        assert!(changes_at("c", &mut late, &working, after(65)).is_empty());
        assert_eq!(
            states(&changes_at("c", &mut late, &idle(), after(70))),
            ["idle"]
        );

        let mut never = [begun()];
        let missing = changes_at("c", &mut never, &none, after(120));
        assert_eq!(states(&missing), ["ended"]);
        assert!(missing[0].look, "it may run where nobody sees it");
        assert_eq!(never[0].last, "ended");
        let mut unknown = [followed("")];
        assert!(changes_at("c", &mut unknown, &none, after(120)).is_empty());
    }

    #[test]
    fn a_session_that_waits_for_a_command_is_news_only_when_it_ends() {
        let mut t = followed("working");
        let tests = turn("Waiting for the tests.", &["cargo test"]);
        assert_eq!(round(&mut t, Some(&tests), after(0)), Some(false));
        let paused = t.paused.clone().expect("what it waits for is kept");
        assert_eq!(paused.on, ["cargo test"]);
        assert_eq!(round(&mut t, Some(&tests), after(20)), None, "too soon");
        assert_eq!(round(&mut t, Some(&tests), after(30)), Some(false));
        assert_eq!(round(&mut t, None, after(60)), Some(false), "at work again");
        let ended = turn("All green.", &[]);
        assert_eq!(round(&mut t, Some(&ended), after(90)), Some(true));
        assert_eq!(t.paused, None);
        assert_eq!(round(&mut t, Some(&ended), after(120)), None, "told once");
    }

    #[test]
    fn a_command_that_never_ends_does_not_hide_the_session_for_ever() {
        let server = turn("The page is up.", &["npm run dev"]);
        for last_look in [Some(&server), None] {
            let mut t = followed("working");
            assert_eq!(round(&mut t, Some(&server), after(0)), Some(false));
            assert_eq!(round(&mut t, Some(&server), after(599)), Some(false));
            assert_eq!(round(&mut t, last_look, after(629)), Some(true));
            let paused = t.paused.as_ref().expect("it still says what runs");
            assert_eq!(paused.on, ["npm run dev"]);
            assert_eq!(round(&mut t, Some(&server), after(900)), None);
        }
    }

    #[test]
    fn waiting_for_another_command_is_a_new_wait() {
        let mut t = followed("working");
        round(&mut t, Some(&turn("Tests.", &["cargo test"])), after(0));
        let lint = turn("Lint.", &["cargo clippy"]);
        assert_eq!(round(&mut t, Some(&lint), after(590)), Some(false));
        assert_eq!(round(&mut t, Some(&lint), after(700)), Some(false));
        assert_eq!(t.paused.unwrap().on, ["cargo clippy"]);
    }

    #[test]
    fn a_finished_session_is_news_whatever_it_left_running() {
        let mut one = [followed("working")];
        let change = changes_at("c", &mut one, &idle(), after(0)).pop().unwrap();
        let server = turn("Done.", &["npm run dev"]);
        assert!(one[0].heard(&change, Some(&server), true, after(0)));
        assert_eq!(one[0].paused, None);
    }

    #[test]
    fn a_session_that_finished_before_it_was_first_seen_is_news() {
        let mut t = followed("");
        assert_eq!(round(&mut t, None, after(0)), Some(false), "not begun yet");
        let mut quick = followed("");
        let ended = turn("Done already.", &[]);
        assert_eq!(round(&mut quick, Some(&ended), after(0)), Some(true));
    }

    #[test]
    fn working_again_ends_the_wait() {
        let mut one = [followed("working")];
        let change = changes_at("c", &mut one, &idle(), after(0)).pop().unwrap();
        one[0].heard(
            &change,
            Some(&turn("Tests.", &["cargo test"])),
            false,
            after(0),
        );
        let busy = view(vec![("hp-app", Activity::Active)], true);
        assert!(changes_at("c", &mut one, &busy, after(5)).is_empty());
        assert_eq!(one[0].paused, None);
        assert!(!changes_at("c", &mut one, &idle(), after(10))[0].look);
    }

    #[test]
    fn the_card_has_the_agents_last_words_and_what_still_runs() {
        let mut one = [followed("working")];
        let change = changes_at("c", &mut one, &idle(), after(0)).pop().unwrap();
        let heard = Heard {
            turn: Some(turn("Fixed the **redirect**.", &["npm run dev"])),
            screen: "❯".into(),
        };
        let card = event(&change, &heard);
        assert_eq!(card["said"], "Fixed the **redirect**.");
        assert_eq!(card["running"], json!(["npm run dev"]));
        let plain = event(&change, &"❯".into());
        assert!(plain.get("said").is_none() && plain.get("running").is_none());
        let long = Heard {
            turn: Some(turn(&"word ".repeat(5000), &[])),
            screen: String::new(),
        };
        let said = event(&change, &long)["said"].as_str().unwrap().to_string();
        assert!(said.chars().count() < 4100 && said.ends_with('…'));
    }

    #[tokio::test]
    async fn what_a_session_said_is_read_with_its_screen() {
        use crate::shell::Output;
        let fake = std::sync::Arc::new(crate::testing::FakeRunner::default());
        fake.stub(
            "yardbell/turns\"/'hp-app.json'",
            Output::ok_with("{\"hook_event_name\":\"Stop\",\"last_assistant_message\":\"Done.\"}"),
        );
        fake.stub("capture-pane", Output::ok_with("❯"));
        let ssh = crate::ssh::Ssh::new(tempfile::tempdir().unwrap().keep());
        let sessions = Sessions::new(fake, ssh);
        let hp: Machine =
            serde_json::from_value(json!({ "name": "hp", "ssh": "hp", "root": "/r" })).unwrap();
        let heard = Heard::of(&sessions, &hp, "hp-app", 60).await;
        assert_eq!(
            (heard.said().as_deref(), heard.screen.as_str()),
            (Some("Done."), "❯")
        );
        let silent = Heard::of(&sessions, &hp, "hp-other", 60).await;
        assert_eq!((silent.said(), silent.screen.as_str()), (None, "❯"));
    }
}
