use super::*;
use crate::snapshot::{Activity, Session};
use chrono::TimeZone;

fn at(min: i64, sec: i64) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 10, 28, 10, 0, 0).unwrap()
        + chrono::Duration::seconds(min * 60 + sec)
}

fn session(name: &str, activity: Activity) -> Session {
    Session {
        machine: "hp".into(),
        agent: "claude".into(),
        pid: 42,
        cwd: "/r/app".into(),
        folder: "app".into(),
        branch: "fix-login".into(),
        ticket: "-".into(),
        tmux: Some(name.into()),
        activity,
        stopped: None,
        resets: None,
    }
}

fn snap(sessions: Vec<Session>, screens: &[(&str, &str)]) -> Snapshot {
    let mut snap = Snapshot {
        sessions,
        ..Snapshot::default()
    };
    for (id, screen) in screens {
        snap.runs.insert(id.to_string(), runs::runs(screen));
    }
    snap
}

fn kinds(rec: &Record) -> Vec<Kind> {
    rec.marks.iter().map(|m| m.kind).collect()
}

#[test]
fn records_each_change_of_state_and_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    for (min, activity) in [
        (1, Activity::Active),
        (2, Activity::Active),
        (20, Activity::Blocked),
        (25, Activity::Active),
        (40, Activity::Idle),
    ] {
        insights.observe(
            "hp",
            &snap(vec![session("hp-app", activity)], &[]),
            at(min, 0),
        );
    }
    insights.observe("hp", &snap(vec![], &[]), at(50, 0));
    insights.observe("pro", &snap(vec![], &[]), at(51, 0));
    let rec = insights.record("hp", "hp-app").unwrap();
    assert_eq!(
        kinds(&rec),
        [
            Kind::Started,
            Kind::Active,
            Kind::Blocked,
            Kind::Active,
            Kind::Idle,
            Kind::Ended
        ],
        "a session that appears after the first check started then, and repeats are not marks"
    );
    let t = rec.timeline(at(60, 0));
    assert!(t.started);
    assert_eq!(t.since, at(1, 0).to_rfc3339());
    assert_eq!(t.ended, Some(at(50, 0).to_rfc3339()));
    let periods: Vec<(&str, i64)> = t.periods.iter().map(|p| (p.state, p.seconds)).collect();
    assert_eq!(
        periods,
        [
            ("working", 19 * 60),
            ("waiting", 5 * 60),
            ("working", 15 * 60),
            ("idle", 10 * 60)
        ]
    );
    assert_eq!(
        t.totals,
        Totals {
            working: 34 * 60,
            waiting: 5 * 60,
            idle: 10 * 60
        }
    );
}

#[test]
fn a_session_running_at_the_first_check_is_seen_and_a_reused_name_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    let live = || snap(vec![session("hp-app", Activity::Idle)], &[]);
    insights.observe("hp", &live(), at(0, 0));
    let rec = insights.record("hp", "hp-app").unwrap();
    assert_eq!(kinds(&rec), [Kind::Seen, Kind::Idle]);
    assert!(!rec.timeline(at(1, 0)).started);
    insights.observe("hp", &snap(vec![], &[]), at(5, 0));
    insights.observe("hp", &live(), at(9, 0));
    let rec = insights.record("hp", "hp-app").unwrap();
    assert_eq!(kinds(&rec), [Kind::Started, Kind::Idle]);
    assert_eq!(rec.marks[0].at, at(9, 0).to_rfc3339());
}

#[test]
fn tool_and_test_runs_are_recorded_once_while_they_stay_on_screen() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    let id = "hp:hp-app";
    let one = "⏺ Bash(cargo test)\n  ⎿  running 3 tests\n";
    let two = "⏺ Bash(cargo test)\ntest result: FAILED. 2 passed; 1 failed; 0 ignored\n";
    let three = "test result: FAILED. 2 passed; 1 failed; 0 ignored\n⏺ Update(src/lib.rs)\n";
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    let other = Session {
        agent: "opencode".into(),
        ..session("hp-app", Activity::Active)
    };
    for (min, screen) in [(1, one), (2, two), (3, three), (4, three)] {
        let s = snap(vec![other.clone()], &[(id, screen)]);
        insights.observe("hp", &s, at(min, 0));
    }
    let t = insights.record("hp", "hp-app").unwrap().timeline(at(5, 0));
    let runs: Vec<(&str, Option<bool>, String)> = t
        .runs
        .iter()
        .map(|m| (m.text.as_str(), m.ok, m.at.clone()))
        .collect();
    assert_eq!(
        runs,
        [
            ("Bash: cargo test", None, at(1, 0).to_rfc3339()),
            (
                "test result: FAILED. 2 passed; 1 failed",
                Some(false),
                at(2, 0).to_rfc3339()
            ),
            ("Update: src/lib.rs", None, at(3, 0).to_rfc3339()),
        ]
    );
    assert_eq!(t.runs[0].kind, Kind::Test);
    assert_eq!(t.runs[2].kind, Kind::Tool);
}

#[test]
fn a_claude_session_records_no_tool_lines() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    let screen = "⏺ Bash(cargo test)\n⏺ Update(src/lib.rs)\n";
    let sessions = ["claude", "opencode"].map(|agent| Session {
        agent: agent.into(),
        ..session(agent, Activity::Active)
    });
    let shown = [("hp:claude", screen), ("hp:opencode", screen)];
    insights.observe("hp", &snap(sessions.to_vec(), &shown), at(0, 0));
    let seen = |name: &str| {
        let rec = insights.record("hp", name).unwrap();
        rec.timeline(at(1, 0))
            .runs
            .into_iter()
            .map(|m| m.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        seen("claude"),
        ["Bash: cargo test"],
        "its transcript has the rest"
    );
    assert_eq!(seen("opencode"), ["Bash: cargo test", "Update: src/lib.rs"]);
}

#[test]
fn dispatchs_own_runs_are_not_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    std::fs::create_dir(home.join("state")).unwrap();
    std::os::unix::fs::symlink(home.join("state"), home.join("link")).unwrap();
    let file = home.join("link/insights.json");
    let inside = |folder: &str| home.join(folder).to_string_lossy().into_owned();
    let own = [
        ("1", inside("link/dispatch")),
        ("2", inside("state/dispatch")),
        ("3", "/Users/ana/.local/state/yardbell/dispatch".to_string()),
    ];
    let running = |name: &str, cwd: &str| Session {
        cwd: cwd.into(),
        ..session(name, Activity::Active)
    };
    let mut live: Vec<Session> = own.iter().map(|(name, cwd)| running(name, cwd)).collect();
    live.push(running("hp-app", &inside("state-of-things/yardbell")));
    let names = |insights: &Insights| -> Vec<String> {
        let seen = insights.timelines("hp", at(1, 0));
        seen.into_iter().map(|t| t.name).collect()
    };
    let insights = Insights::load(file.clone());
    insights.observe("hp", &snap(live, &[]), at(0, 0));
    assert_eq!(names(&insights), ["hp-app"]);

    let mut saved: BTreeMap<String, Record> =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for (name, cwd) in own {
        let record = Record {
            name: name.into(),
            cwd,
            ..saved["hp:hp-app"].clone()
        };
        saved.insert(format!("hp:{name}"), record);
    }
    std::fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(names(&Insights::load(file)), ["hp-app"], "saved before");
}

#[test]
fn timelines_carry_on_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("insights.json");
    let id = "hp:hp-app";
    let screen = "⏺ Bash(npm test)\n";
    {
        let insights = Insights::load(file.clone());
        insights.observe("hp", &snap(vec![], &[]), at(0, 0));
        let s = snap(vec![session("hp-app", Activity::Active)], &[(id, screen)]);
        insights.observe("hp", &s, at(1, 0));
    }
    let insights = Insights::load(file.clone());
    let s = snap(vec![session("hp-app", Activity::Blocked)], &[(id, screen)]);
    insights.observe("hp", &s, at(10, 0));
    let rec = insights.record("hp", "hp-app").unwrap();
    assert_eq!(
        kinds(&rec),
        [Kind::Started, Kind::Active, Kind::Test, Kind::Blocked],
        "the same session keeps its start, and a run still on screen is not recorded again"
    );
    let saved: BTreeMap<String, Record> =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved[id], rec);
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "screens can show secrets");
}

#[test]
fn marks_and_sessions_are_capped_keeping_the_first_mark() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    for i in 0..(MAX_MARKS as i64 + 50) {
        let activity = if i % 2 == 0 {
            Activity::Active
        } else {
            Activity::Idle
        };
        insights.observe(
            "hp",
            &snap(vec![session("hp-app", activity)], &[]),
            at(i, 0),
        );
    }
    let rec = insights.record("hp", "hp-app").unwrap();
    assert_eq!(rec.marks.len(), MAX_MARKS);
    assert_eq!(rec.marks[0].kind, Kind::Started);
    assert_eq!(rec.marks[0].at, at(0, 0).to_rfc3339());
    assert_eq!(rec.dropped, 51);
    assert_eq!(rec.timeline(at(999, 0)).dropped, 51);

    for i in 0..(MAX_SESSIONS + 5) {
        let name = format!("hp-s{i}");
        let live = snap(vec![session(&name, Activity::Idle)], &[]);
        insights.observe("hp", &live, at(1000 + i as i64, 0));
    }
    let records = insights.lock();
    assert_eq!(records.len(), MAX_SESSIONS);
    assert!(records.contains_key(&format!("hp:hp-s{}", MAX_SESSIONS + 4)));
    assert!(!records.contains_key("hp:hp-app"), "the oldest go first");
}

#[test]
fn short_blips_fold_into_the_stretch_around_them() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    for (min, sec, activity) in [
        (1, 0, Activity::Active),
        (5, 0, Activity::Idle),
        (5, 5, Activity::Active),
        (9, 0, Activity::Idle),
    ] {
        let s = snap(vec![session("hp-app", activity)], &[]);
        insights.observe("hp", &s, at(min, sec));
    }
    let t = insights.record("hp", "hp-app").unwrap().timeline(at(10, 0));
    let periods: Vec<(&str, i64, bool)> = t
        .periods
        .iter()
        .map(|p| (p.state, p.seconds, p.to.is_some()))
        .collect();
    assert_eq!(periods, [("working", 8 * 60, true), ("idle", 60, false)]);
}

#[test]
fn the_suggestion_names_the_session_its_task_and_what_happened() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    let id = "hp:hp-app";
    let failing = "test result: FAILED. 0 passed; 1 failed\n";
    for (min, activity) in [(1, Activity::Active), (30, Activity::Blocked)] {
        let s = snap(vec![session("hp-app", activity)], &[(id, failing)]);
        insights.observe("hp", &s, at(min, 0));
    }
    let t = insights.record("hp", "hp-app").unwrap().timeline(at(32, 0));
    let text = suggest_message(&Ask {
        machine: "hp",
        name: "hp-app",
        live: true,
        task: "Fix the login redirect",
        from: Some(("Fix a bug", 3)),
        timeline: Some(&t),
    });
    for part in [
        "the session hp-app on hp",
        "read_session, with lines 2000",
        "It started with this task:\n\nFix the login redirect",
        "my saved task \"Fix a bug\", version 3",
        "work for 29 minutes, wait for an answer 1 time (2 minutes in all)",
        "with 1 failing test run",
        "```prompt",
    ] {
        assert!(text.contains(part), "{part:?} missing from:\n{text}");
    }
    let ended = suggest_message(&Ask {
        machine: "hp",
        name: "hp-app",
        live: false,
        task: "",
        from: None,
        timeline: None,
    });
    assert!(ended.contains("It has ended"));
    assert!(ended.contains("does not know the task"));
    assert!(!ended.contains("saved task"));
}

#[test]
fn pull_request_entries_go_into_the_session_timeline_with_their_link() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    insights.observe(
        "hp",
        &snap(vec![session("hp-app", Activity::Active)], &[]),
        at(1, 0),
    );
    let opened = Event {
        at: Some(at(5, 0).to_rfc3339()),
        text: "Pull request #12 opened: Fix the login redirect".into(),
        early: "Pull request #12 already open: Fix the login redirect".into(),
        url: "https://github.com/acme/app/pull/12".into(),
    };
    insights.note("hp", "hp-app", &opened, at(9, 0));
    let approved = Event {
        at: None,
        text: "carol approved".into(),
        early: String::new(),
        url: "https://github.com/acme/app/pull/12".into(),
    };
    insights.note("hp", "hp-app", &approved, at(30, 0));
    insights.note("hp", "nobody", &approved, at(30, 0));
    assert!(
        insights.record("hp", "nobody").is_none(),
        "only a session Yardbell saw"
    );

    let t = insights.record("hp", "hp-app").unwrap().timeline(at(40, 0));
    let pulls: Vec<(&str, &str, &str)> = t
        .runs
        .iter()
        .filter(|m| m.kind == Kind::Pull)
        .map(|m| (m.at.as_str(), m.text.as_str(), m.url.as_str()))
        .collect();
    let (five, thirty) = (at(5, 0).to_rfc3339(), at(30, 0).to_rfc3339());
    assert_eq!(
        pulls,
        [
            (
                five.as_str(),
                "Pull request #12 opened: Fix the login redirect",
                "https://github.com/acme/app/pull/12"
            ),
            (
                thirty.as_str(),
                "carol approved",
                "https://github.com/acme/app/pull/12"
            ),
        ]
    );
    assert_eq!(
        t.totals.working,
        39 * 60,
        "an entry is not a change of state"
    );

    let reloaded = Insights::load(dir.path().join("insights.json"));
    assert_eq!(
        reloaded
            .record("hp", "hp-app")
            .unwrap()
            .timeline(at(40, 0))
            .runs
            .len(),
        2
    );
}

#[test]
fn a_pull_request_older_than_the_session_is_already_open_when_first_seen() {
    let dir = tempfile::tempdir().unwrap();
    let insights = Insights::load(dir.path().join("insights.json"));
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    insights.observe(
        "hp",
        &snap(vec![session("hp-app", Activity::Active)], &[]),
        at(10, 0),
    );
    let opened = Event {
        at: Some("2026-10-27T09:00:00Z".into()),
        text: "Pull request #12 opened: Fix".into(),
        early: "Pull request #12 already open: Fix".into(),
        url: "u".into(),
    };
    insights.note("hp", "hp-app", &opened, at(12, 0));
    let rec = insights.record("hp", "hp-app").unwrap();
    let mark = rec.marks.iter().find(|m| m.kind == Kind::Pull).unwrap();
    assert_eq!(
        (mark.at.clone(), mark.text.as_str()),
        (at(12, 0).to_rfc3339(), "Pull request #12 already open: Fix")
    );
}

fn logging(dir: &std::path::Path) -> (Insights, Journal) {
    let insights = Insights::load(dir.join("insights.json"));
    let journal = Journal::start(dir.join("activity"), Box::new(Vec::new));
    insights.log_to(journal.clone(), Box::new(|_, name| name == "hp-run"));
    (insights, journal)
}

fn told(journal: &Journal) -> Vec<(String, String, bool)> {
    journal.flush();
    journal
        .since(at(0, 0))
        .into_iter()
        .map(|e| (e.what.clone(), e.text.clone(), e.is_quiet()))
        .collect()
}

#[test]
fn the_end_of_a_session_is_logged_with_how_long_it_ran() {
    let dir = tempfile::tempdir().unwrap();
    let (insights, journal) = logging(dir.path());
    let both = |state| {
        vec![
            session("hp-app", state),
            session("hp-run", Activity::Active),
        ]
    };
    insights.observe("hp", &snap(vec![], &[]), at(0, 0));
    insights.observe("hp", &snap(both(Activity::Active), &[]), at(1, 0));
    insights.observe("hp", &snap(both(Activity::Idle), &[]), at(30, 0));
    insights.observe("hp", &snap(vec![], &[]), at(61, 0));
    insights.observe("hp", &snap(vec![], &[]), at(62, 0));
    let line = |what: &str, text: &str, quiet| (what.to_string(), text.to_string(), quiet);
    assert_eq!(
        told(&journal),
        [
            line("session.idle", "hp-app went idle on hp", true),
            line("session.finished", "hp-app ended on hp after 1 h", false),
            line("session.finished", "hp-run ended on hp after 1 h", true),
        ]
    );
}

#[test]
fn a_session_that_was_just_stopped_does_not_also_end() {
    let dir = tempfile::tempdir().unwrap();
    let (insights, journal) = logging(dir.path());
    let live = || snap(vec![session("hp-app", Activity::Active)], &[]);
    insights.observe("hp", &live(), at(0, 0));
    journal.record(lines::stopped("hp", "hp-app").at(at(1, 0)));
    insights.observe("hp", &snap(vec![], &[]), at(2, 0));
    assert_eq!(told(&journal).len(), 1, "{:?}", told(&journal));
}

#[test]
fn an_agent_in_a_plain_terminal_comes_and_goes_unlogged() {
    let dir = tempfile::tempdir().unwrap();
    let (insights, journal) = logging(dir.path());
    let loose = Session {
        tmux: None,
        ..session("", Activity::Active)
    };
    insights.observe("hp", &snap(vec![loose], &[]), at(0, 0));
    insights.observe("hp", &snap(vec![], &[]), at(2, 0));
    assert!(told(&journal).is_empty());
}
