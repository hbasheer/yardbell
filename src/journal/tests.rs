use super::*;
use chrono::{Duration as Span, TimeZone};
use serde_json::json;

fn at(month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, month, day, hour, minute, 0)
        .unwrap()
}

struct Rig {
    dir: tempfile::TempDir,
    journal: Journal,
}

fn rig_with(saved: &'static [&'static str]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let saved = Box::new(move || saved.iter().map(|s| s.to_string()).collect());
    let journal = Journal::start(dir.path().join("activity"), saved);
    Rig { dir, journal }
}

fn rig() -> Rig {
    rig_with(&[])
}

impl Rig {
    fn file(&self, month: &str) -> PathBuf {
        self.dir
            .path()
            .join("activity")
            .join(format!("{month}.jsonl"))
    }

    fn lines(&self, month: &str) -> Vec<Value> {
        self.journal.flush();
        std::fs::read_to_string(self.file(month))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or(Value::Null))
            .collect()
    }

    fn put(&self, entry: Entry) {
        self.journal.record(entry);
        self.journal.flush();
    }

    fn texts(&self, filter: &Filter) -> Vec<String> {
        self.journal
            .page(filter, None, 50)
            .entries
            .into_iter()
            .map(|l| l.entry.text)
            .collect()
    }
}

fn note(text: &str, at: DateTime<Local>) -> Entry {
    Entry::by(Who::You, "session.started", text).at(at)
}

fn view(number: u64) -> PullView {
    serde_json::from_value(json!({
        "forge": "github",
        "number": number,
        "url": format!("https://github.com/acme/demo-app/pull/{number}"),
        "title": "Fix the inbox",
        "state": "open",
        "draft": false,
        "review": "approved",
        "ci": "passing",
        "head": "0123456789abcdef0123456789abcdef01234567",
        "risk": { "level": "medium" }
    }))
    .unwrap()
}

#[test]
fn an_entry_is_one_line_in_the_file_of_its_month() {
    let r = rig();
    r.put(note("one", at(11, 30, 23, 59)));
    r.put(note("two", at(12, 1, 0, 0)));
    r.put(note("three", at(12, 1, 0, 1)));
    let november = r.lines("2026-11");
    let december = r.lines("2026-12");
    assert_eq!(november.len(), 1);
    assert_eq!(november[0]["text"], "one");
    assert_eq!(november[0]["who"], "you");
    assert_eq!(november[0]["at"], stamp(at(11, 30, 23, 59)));
    assert_eq!(december.len(), 2);
    assert!(november[0].get("machine").is_none(), "{}", november[0]);
}

#[test]
fn a_restart_only_adds_to_the_file() {
    let r = rig();
    r.put(note("before", at(12, 1, 9, 0)));
    let before = std::fs::read(r.file("2026-12")).unwrap();
    let again = Journal::start(r.dir.path().join("activity"), Box::new(Vec::new));
    again.record(note("after", at(12, 1, 9, 1)));
    again.flush();
    let after = std::fs::read(r.file("2026-12")).unwrap();
    assert!(after.starts_with(&before) && after.len() > before.len());
    assert_eq!(r.texts(&Filter::default()), ["after", "before"]);
}

#[test]
fn the_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig();
    r.put(note("one", at(12, 1, 9, 0)));
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&r.file("2026-12")), 0o600);
    assert_eq!(mode(&r.dir.path().join("activity")), 0o700);
}

#[test]
fn a_line_that_cannot_be_read_is_skipped() {
    let r = rig();
    r.put(note("one", at(12, 1, 9, 0)));
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(r.file("2026-12"))
        .unwrap();
    file.write_all(b"not json\n{}\n{\"at\":\"soon\",\"what\":\"x\"}\n\n\xff\xfe\n")
        .unwrap();
    r.put(note("two", at(12, 1, 9, 1)));
    assert_eq!(r.texts(&Filter::default()), ["two", "one"]);
}

#[test]
fn a_half_line_left_by_a_crash_does_not_swallow_the_next_one() {
    let r = rig();
    r.put(note("one", at(12, 1, 9, 0)));
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(r.file("2026-12"))
        .unwrap();
    file.write_all(b"{\"at\":\"2026-12-01T09:00:30+02:00\",\"wh")
        .unwrap();
    r.put(note("two", at(12, 1, 9, 1)));
    assert_eq!(r.texts(&Filter::default()), ["two", "one"]);
}

#[test]
fn an_entry_waits_while_the_log_cannot_be_written() {
    let r = rig();
    let folder = r.dir.path().join("activity");
    std::fs::write(&folder, "in the way").unwrap();
    r.put(note("one", at(12, 1, 9, 0)));
    let first = r.journal.problem().expect("the problem is told");
    assert_eq!((first.waiting, first.lost), (1, 0));
    assert!(!first.why.is_empty());
    r.put(note("two", at(12, 1, 9, 1)));
    let second = r.journal.problem().unwrap();
    assert_eq!((second.waiting, &second.since), (2, &first.since));

    std::fs::remove_file(&folder).unwrap();
    r.put(note("three", at(12, 1, 9, 2)));
    assert_eq!(r.journal.problem(), None);
    assert_eq!(r.texts(&Filter::default()), ["three", "two", "one"]);
}

#[test]
fn a_log_that_lost_entries_says_so() {
    let r = rig();
    let folder = r.dir.path().join("activity");
    std::fs::write(&folder, "in the way").unwrap();
    for i in 0..KEPT_WAITING + 3 {
        r.journal.record(note(&format!("{i}"), at(12, 1, 9, 0)));
    }
    r.journal.flush();
    assert_eq!(r.journal.problem().unwrap().lost, 3);
    std::fs::remove_file(&folder).unwrap();
    r.put(note("last", at(12, 1, 9, 1)));
    let gap = r.journal.page(&Filter::default(), None, 5).entries;
    assert_eq!(gap[0].entry.what, "log.gap");
    assert!(
        gap[0].entry.text.starts_with("3 entries"),
        "{}",
        gap[0].entry.text
    );
}

#[test]
fn a_saved_secret_never_reaches_the_file() {
    let r = rig_with(&["hunter2hunter2"]);
    r.put(
        Entry::by(Who::You, "step.approved", "Sent hunter2hunter2 to hp-app")
            .outside("token ghp_0123456789012345678901234567890123456789")
            .branch("fix-hunter2hunter2"),
    );
    let month = Local::now().format("%Y-%m").to_string();
    let text = std::fs::read_to_string(r.file(&month)).unwrap();
    assert!(!text.contains("hunter2"), "{text}");
    assert!(!text.contains("ghp_0123"), "{text}");
    assert!(text.contains("Sent (hidden) to hp-app"), "{text}");
}

#[test]
fn long_and_broken_text_becomes_one_short_line() {
    let r = rig();
    r.put(note("first\n\n  second\tthird\u{1b}[31m", at(12, 1, 9, 0)));
    r.put(note(&"x".repeat(5000), at(12, 1, 9, 1)));
    let lines = r.lines("2026-12");
    assert_eq!(lines[0]["text"], "first second third[31m");
    assert_eq!(
        lines[1]["text"].as_str().unwrap().chars().count(),
        MAX_TEXT + 1
    );
}

#[test]
fn a_journal_that_is_off_takes_and_gives_nothing() {
    let journal = Journal::default();
    journal.record(note("one", at(12, 1, 9, 0)));
    journal.flush();
    assert_eq!(journal.problem(), None);
    assert_eq!(journal.page(&Filter::default(), None, 50), Page::default());
    assert!(journal.since(at(1, 1, 0, 0)).is_empty());
}

#[test]
fn a_merge_names_the_pull_request_the_whole_commit_and_the_risk() {
    let entry = Entry::by(Who::You, "pull.merged", "Merged #34")
        .pull(&view(34))
        .how(How::OneTap);
    let saved = serde_json::to_value(&entry).unwrap();
    assert_eq!(saved["pull"]["repo"], "acme/demo-app");
    assert_eq!(saved["pull"]["number"], 34);
    assert_eq!(saved["commit"], "0123456789abcdef0123456789abcdef01234567");
    assert_eq!(saved["risk"], "medium");
    assert_eq!(saved["how"], "one_tap");
    assert_eq!(serde_json::from_value::<Entry>(saved).unwrap(), entry);
}

#[tokio::test]
async fn an_entry_is_by_whoever_the_work_is_for() {
    let here = || Entry::acted("session.started", "Started");
    let by = |e: Entry| (e.who, e.from, e.quiet);
    let none = String::new;
    assert_eq!(by(here()), (Who::Yardbell, none(), false));
    let you = acting(Who::You, async { here() }).await;
    assert_eq!(by(you), (Who::You, none(), false));
    let tool = acting_for_tool("codex", async { here() }).await;
    assert_eq!(by(tool), (Who::OutsideTool, "codex".into(), false));
    let step = acting(Who::Dispatch, in_step(async { here() })).await;
    assert_eq!(by(step), (Who::Dispatch, none(), true));
    let inside = in_step(acting(Who::Pipeline, async { here() })).await;
    assert_eq!(by(inside), (Who::Pipeline, none(), true));
}

#[tokio::test]
async fn spawned_work_is_for_the_same_one_when_it_is_told() {
    let here = || Entry::acted("session.started", "Started").who;
    let lost = acting(Who::You, async {
        tokio::spawn(async move { here() }).await
    });
    assert_eq!(lost.await.unwrap(), Who::Yardbell);
    let kept = acting(Who::You, async {
        tokio::spawn(inherited(async move { here() })).await
    });
    assert_eq!(kept.await.unwrap(), Who::You);
}

#[test]
fn how_long_it_took_is_said_in_words() {
    let since = stamp(at(12, 1, 9, 0));
    let after = |span: Span| took(&since, at(12, 1, 9, 0) + span);
    assert_eq!(after(Span::seconds(30)), "");
    assert_eq!(after(Span::minutes(12)), " after 12 min");
    assert_eq!(after(Span::hours(2)), " after 2 h");
    assert_eq!(after(Span::minutes(130)), " after 2 h 10 min");
    assert_eq!(after(Span::hours(50)), " after 2 days");
    assert_eq!(took("", at(12, 1, 9, 0)), "");
    assert_eq!(took(&stamp(at(12, 1, 10, 0)), at(12, 1, 9, 0)), "");
}

#[test]
fn pages_go_back_fifty_at_a_time_across_months() {
    let r = rig();
    let start = at(11, 30, 22, 0);
    for i in 0..120 {
        r.journal
            .record(note(&format!("{i}"), start + Span::minutes(i)));
    }
    r.journal.flush();
    let mut seen = Vec::new();
    let mut cursor = None;
    let mut sizes = Vec::new();
    loop {
        let page = r.journal.page(&Filter::default(), cursor.as_ref(), 50);
        sizes.push(page.entries.len());
        seen.extend(page.entries.into_iter().map(|l| l.entry.text));
        r.put(note("new", start + Span::days(1)));
        match page.cursor {
            Some(c) => cursor = Some(Cursor::parse(&c).unwrap()),
            None => break,
        }
    }
    let expected: Vec<String> = (0..120).rev().map(|i| i.to_string()).collect();
    assert_eq!(sizes, [50, 50, 20]);
    assert_eq!(seen, expected);
}

#[test]
fn a_line_longer_than_a_block_is_read_whole() {
    let r = rig();
    std::fs::create_dir_all(r.dir.path().join("activity")).unwrap();
    let entry = |text: &str| json!({ "at": stamp(at(12, 1, 9, 0)), "what": "x", "text": text });
    let long = "y".repeat(200_000);
    let text = format!("{}\n{}\n{}\n", entry("a"), entry(&long), entry("b"));
    std::fs::write(r.file("2026-12"), text).unwrap();
    assert_eq!(r.texts(&Filter::default()), ["b", &long, "a"]);
}

#[test]
fn a_search_stops_after_so_many_lines_and_goes_on_from_there() {
    let r = rig();
    std::fs::create_dir_all(r.dir.path().join("activity")).unwrap();
    let line = |text: &str| json!({ "at": stamp(at(12, 1, 9, 0)), "what": "x", "text": text });
    let mut text = format!("{}\n", line("needle"));
    for _ in 0..read::SCAN {
        text.push_str(&format!("{}\n", line("hay")));
    }
    std::fs::write(r.file("2026-12"), text).unwrap();
    let wanted = Filter {
        text: "needle".into(),
        ..Filter::default()
    };
    let first = r.journal.page(&wanted, None, 50);
    assert!(first.entries.is_empty());
    let cursor = Cursor::parse(&first.cursor.expect("there is more to read")).unwrap();
    let second = r.journal.page(&wanted, Some(&cursor), 50);
    assert_eq!(second.entries.len(), 1);
    assert_eq!(second.cursor, None);
}

#[test]
fn equal_entries_in_a_row_are_one_line_with_a_count() {
    let r = rig();
    r.put(note("other", at(12, 1, 8, 0)));
    for minute in 0..3 {
        r.put(note("same", at(12, 1, 9, minute)));
    }
    r.put(note("same", at(12, 2, 9, 0)));
    r.put(note("same", at(12, 2, 9, 1)).session("hp", "hp-app"));
    let page = r.journal.page(&Filter::default(), None, 50);
    let shown: Vec<(&str, usize, &str)> = page
        .entries
        .iter()
        .map(|l| (l.entry.text.as_str(), l.count, l.since.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("same", 1, stamp(at(12, 2, 9, 1)).as_str()),
            ("same", 1, stamp(at(12, 2, 9, 0)).as_str()),
            ("same", 3, stamp(at(12, 1, 9, 0)).as_str()),
            ("other", 1, stamp(at(12, 1, 8, 0)).as_str()),
        ]
    );
}

#[test]
fn equal_entries_at_the_edge_of_a_page_stay_together() {
    let r = rig();
    for minute in 0..4 {
        r.put(note("same", at(12, 1, 9, minute)));
    }
    r.put(note("newest", at(12, 1, 9, 5)));
    let first = r.journal.page(&Filter::default(), None, 2);
    assert_eq!(first.entries[1].count, 4);
    assert_eq!(first.cursor, None);
}

#[test]
fn each_line_says_where_to_go_on_after_it() {
    let r = rig();
    r.put(note("first", at(12, 1, 8, 0)));
    for minute in 0..3 {
        r.put(note("same", at(12, 1, 9, minute)));
    }
    r.put(note("between", at(12, 1, 10, 0)));
    for minute in 0..2 {
        r.put(note("same", at(12, 1, 11, minute)));
    }
    r.put(note("last", at(12, 1, 12, 0)));
    let shown = |lines: &[Line]| -> Vec<(String, usize)> {
        lines
            .iter()
            .map(|l| (l.entry.text.clone(), l.count))
            .collect()
    };
    let lines = r.journal.page(&Filter::default(), None, 50).entries;
    let all = [
        ("last", 1),
        ("same", 2),
        ("between", 1),
        ("same", 3),
        ("first", 1),
    ];
    assert_eq!(shown(&lines), all.map(|(text, n)| (text.to_string(), n)));
    for (i, line) in lines.iter().enumerate() {
        let rest = r.journal.page(&Filter::default(), Some(&line.next), 50);
        assert_eq!(shown(&rest.entries), shown(&lines[i + 1..]), "after {i}");
    }

    let by_ticket = r.journal.tickets(&Filter::default(), at(11, 1, 0, 0), None);
    let mut steps = by_ticket.groups[0].steps.clone();
    steps.reverse();
    assert_eq!(steps, lines);
}

#[test]
fn merges_of_two_commits_never_fold() {
    let r = rig();
    let merge = |commit: &str| {
        Entry::by(Who::You, "pull.merged", "Merged")
            .commit(commit)
            .at(at(12, 1, 9, 0))
    };
    r.put(merge("aaa"));
    r.put(merge("bbb"));
    assert_eq!(
        r.journal.page(&Filter::default(), None, 50).entries.len(),
        2
    );
}

#[test]
fn remembered_answers_of_two_ids_never_fold() {
    let r = rig();
    let remembered = |answer: &str| {
        Entry::by(Who::Ai, "ai.remembered", "The AI will remember your answer")
            .conversation("c1")
            .answer(answer)
            .at(at(12, 1, 9, 0))
    };
    r.put(remembered("a1"));
    r.put(remembered("a2"));
    let lines = r.journal.page(&Filter::default(), None, 50).entries;
    assert_eq!(lines.len(), 2);
}

#[test]
fn what_says_little_is_left_out_until_it_is_asked_for() {
    let r = rig();
    r.put(Entry::by(Who::Yardbell, "session.idle", "idle").at(at(12, 1, 9, 0)));
    r.put(note("step", at(12, 1, 9, 1)).quiet(true));
    r.put(note("loud", at(12, 1, 9, 2)));
    assert_eq!(r.texts(&Filter::default()), ["loud"]);
    let all = Filter {
        all: true,
        ..Filter::default()
    };
    assert_eq!(r.texts(&all), ["loud", "step", "idle"]);
}

#[test]
fn every_filter_keeps_what_it_names() {
    let r = rig();
    let when = at(12, 1, 9, 0);
    r.put(
        Entry::by(Who::You, "pull.merged", "merge")
            .pull(&view(34))
            .session("hp", "hp-app")
            .folder("slot2")
            .at(when),
    );
    r.put(
        Entry::by(Who::Pipeline, "run.finished", "run")
            .run("r1", "p1")
            .ticket("ENG-1301")
            .at(when + Span::hours(1)),
    );
    r.put(
        Entry::by(Who::Dispatch, "step.approved", "step")
            .tool("send_to_session")
            .session("mini", "app")
            .outside("the tests were red")
            .at(when + Span::hours(2)),
    );
    r.put(
        Entry::by(Who::Dispatch, "step.approved", "memory")
            .tool("remember")
            .at(when + Span::hours(3)),
    );
    r.put(Entry::by(Who::You, "settings.changed", "settings").at(when + Span::hours(4)));
    r.put(Entry::by(Who::Ai, "ai.acted", "ai").at(when + Span::hours(5)));

    let who = |who| Filter {
        who: Some(who),
        ..Filter::default()
    };
    assert_eq!(r.texts(&who(Who::Pipeline)), ["run"]);
    assert_eq!(r.texts(&who(Who::You)), ["settings", "merge"]);
    assert_eq!(r.texts(&who(Who::Ai)), ["ai"]);

    let kind = |kind| Filter {
        kind: Some(kind),
        ..Filter::default()
    };
    assert_eq!(r.texts(&kind(Kind::Pulls)), ["merge"]);
    assert_eq!(r.texts(&kind(Kind::Runs)), ["run"]);
    assert_eq!(r.texts(&kind(Kind::Sessions)), ["step"]);
    assert_eq!(
        r.texts(&kind(Kind::Decisions)),
        ["ai", "memory", "step", "merge"]
    );
    assert_eq!(r.texts(&kind(Kind::Settings)), ["settings", "memory"]);

    let place = |place: &str| Filter {
        place: place.into(),
        ..Filter::default()
    };
    assert_eq!(r.texts(&place("mini")), ["step"]);
    assert_eq!(r.texts(&place("acme/demo-app")), ["merge"]);
    assert_eq!(r.texts(&place("Demo-App")), ["merge"]);
    assert_eq!(r.texts(&place("slot2")), ["merge"]);

    let text = |text: &str| Filter {
        text: text.into(),
        ..Filter::default()
    };
    assert_eq!(r.texts(&text("INBOX fix")), ["merge"]);
    assert_eq!(r.texts(&text("#34")), ["merge"]);
    assert_eq!(r.texts(&text("0123456789abc")), ["merge"]);
    assert_eq!(r.texts(&text("eng-1301")), ["run"]);
    assert_eq!(r.texts(&text("tests red")), ["step"]);
    assert!(r.texts(&text("inbox nowhere")).is_empty());

    let time = |from: i64, to: i64| Filter {
        from: Some(when + Span::hours(from)),
        to: Some(when + Span::hours(to)),
        ..Filter::default()
    };
    assert_eq!(r.texts(&time(1, 3)), ["step", "run"]);
    assert_eq!(r.texts(&time(0, 1)), ["merge"]);
}

#[test]
fn a_time_range_ends_the_reading() {
    let r = rig();
    r.put(note("old", at(10, 1, 9, 0)));
    r.put(note("new", at(12, 1, 9, 0)));
    let page = r.journal.page(
        &Filter {
            from: Some(at(11, 30, 0, 0)),
            ..Filter::default()
        },
        None,
        1,
    );
    assert_eq!((page.entries.len(), page.cursor), (1, None));
    let since = r.journal.since(at(9, 1, 0, 0));
    let texts: Vec<&str> = since.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["old", "new"]);
    assert_eq!(r.journal.since(at(11, 1, 0, 0)).len(), 1);
}

#[test]
fn a_time_range_far_back_starts_at_its_month() {
    let r = rig();
    r.put(note("january", at(1, 15, 9, 0)));
    let newer = json!({ "at": stamp(at(2, 1, 9, 0)), "what": "session.started", "text": "newer" });
    let newer = format!("{newer}\n").repeat(read::SCAN + 10_000);
    std::fs::write(r.file("2026-02"), newer).unwrap();
    let january = Filter {
        from: Some(at(1, 1, 0, 0)),
        to: Some(at(1, 31, 0, 0)),
        ..Filter::default()
    };
    let page = r.journal.page(&january, None, 50);
    let texts: Vec<&str> = page.entries.iter().map(|l| l.entry.text.as_str()).collect();
    assert_eq!((texts, page.cursor), (vec!["january"], None));
}

#[test]
fn a_cursor_is_a_month_and_a_place_in_it() {
    let cursor = Cursor::parse("2026-12:345").unwrap();
    assert_eq!(cursor.to_string(), "2026-12:345");
    for bad in ["", "2026-12", "../etc:3", "2026-12:x", "2026/12:1"] {
        assert_eq!(Cursor::parse(bad), None, "{bad}");
    }
}

#[test]
fn a_month_that_cannot_be_read_is_named() {
    let r = rig();
    r.put(note("one", at(12, 1, 9, 0)));
    std::fs::create_dir(r.file("2026-11")).unwrap();
    let page = r.journal.page(&Filter::default(), None, 50);
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.unread, ["2026-11"]);
}

mod of_runs {
    use super::super::runs::{approved, changed, Shown};
    use super::*;
    use crate::dispatch::ReviewPin;
    use crate::pipeline::definition::Outcome;
    use crate::pipeline::record::{
        Entry as Past, Held, HoldKind, PullRef, Run, RunState, Seen, WaitKind, Waiting,
    };

    fn run() -> Run {
        let mut run = crate::pipeline::engine::tests::run_of("Implement my tickets");
        run.state = RunState::Running;
        run.step = "implement".into();
        run
    }

    fn with(change: impl FnOnce(&mut Run)) -> Run {
        let mut run = run();
        change(&mut run);
        run
    }

    fn waits(kind: WaitKind) -> Run {
        with(|run| {
            run.state = RunState::Waiting;
            run.waiting = Some(Waiting {
                kind,
                step: run.step.clone(),
                reason: "which one?".into(),
                screen: String::new(),
                tool_hash: String::new(),
            });
        })
    }

    fn only(before: &Run, after: &Run, seen: Seen) -> Entry {
        let mut told = changed(before, after, &seen);
        assert_eq!(told.len(), 1, "{told:?}");
        told.remove(0)
    }

    #[test]
    fn a_run_that_waits_says_why_in_a_word_that_can_be_counted() {
        for (kind, why) in [
            (WaitKind::WaitStep, "wait_step"),
            (WaitKind::Asking, "asking"),
            (WaitKind::NoResult, "no_result"),
            (WaitKind::WaitsFor, "waits_for"),
            (WaitKind::ContinueOn, "continue_on"),
            (WaitKind::YourStep, "your_step"),
        ] {
            let e = only(&run(), &waits(kind), Seen::Tick);
            assert_eq!((e.who, e.what.as_str()), (Who::Pipeline, "run.waiting"));
            assert_eq!(e.why, why);
            assert_eq!(e.outside, "which one?");
            assert_eq!((e.run.as_str(), e.ticket.as_str()), ("r1", "COM-1"));
        }
        let still = waits(WaitKind::Asking);
        let mut later = still.clone();
        later.tries += 1;
        assert!(changed(&still, &later, &Seen::Tick).is_empty());
    }

    #[tokio::test]
    async fn a_run_the_ai_started_is_the_ais() {
        use super::super::runs::started;
        let by_ai = with(|run| run.started_by = crate::pipeline::record::STARTED_BY_AI.into());
        let by_you = with(|run| run.started_by = "you".into());
        let (ai, you) = acting(
            Who::You,
            in_step(async { (started(&by_ai), started(&by_you)) }),
        )
        .await;
        assert_eq!(
            (ai.who, ai.what.as_str(), ai.quiet),
            (Who::Ai, "run.started", false)
        );
        assert_eq!(ai.text, "Started \"Implement my tickets\" for COM-1");
        assert_eq!(ai.run, "r1");
        assert_eq!((you.who, you.what.as_str()), (Who::You, "run.started"));
        assert_eq!(started(&by_you).who, Who::Yardbell);
    }

    #[test]
    fn what_the_stop_does_to_a_run_is_told_by_the_stop() {
        assert!(only(&run(), &waits(WaitKind::Stopped), Seen::Halted).quiet);
    }

    #[test]
    fn a_run_that_ends_says_how_it_ended_and_how_long_it_took() {
        let ended = |outcome| {
            with(|run| {
                run.state = RunState::Done;
                run.started = stamp(Local::now() - Span::minutes(130));
                run.history.push(Past {
                    outcome: Some(outcome),
                    ..Past::default()
                });
                run.state_of("implement").sections.changes = "The login works again.".into();
            })
        };
        let before = with(|run| run.started = ended(Outcome::Pass).started);
        let e = only(&before, &ended(Outcome::Pass), Seen::Tick);
        assert_eq!((e.what.as_str(), e.why.as_str()), ("run.finished", "pass"));
        assert_eq!(
            e.text,
            "\"Implement my tickets\" for COM-1 finished after 2 h 10 min"
        );
        assert_eq!(e.outside, "The login works again.");
        let e = only(&before, &ended(Outcome::Fail), Seen::Tick);
        assert_eq!(e.why, "fail");
        assert!(e.text.contains("ended on a failed step"), "{}", e.text);
    }

    #[test]
    fn a_ticket_a_run_moves_and_a_draft_it_opens_are_logged_with_the_run() {
        let moving = |step: &str| with(|run| run.step = step.into());
        let def = run().def().clone();
        let step = def
            .steps
            .iter()
            .find(|s| json!(s)["action"] == "move")
            .expect("the template moves the ticket");
        let state = json!(step)["state"].as_str().unwrap().to_string();
        let e = only(&moving(&step.id), &moving("report"), Seen::Linear(Ok(())));
        assert_eq!((e.who, e.what.as_str()), (Who::Pipeline, "linear.moved"));
        assert_eq!(e.text, format!("Moved COM-1 to {state}"));
        let refused = Seen::Linear(Err("no such state".into()));
        assert!(changed(&moving(&step.id), &moving("report"), &refused).is_empty());

        let pull = PullRef {
            url: "https://github.com/acme/app/pull/7".into(),
            number: 7,
        };
        let after = with(|run| run.pull = Some(pull.clone()));
        let e = only(&run(), &after, Seen::Opened(Ok(pull)));
        assert_eq!(e.what, "pull.opened");
        assert_eq!(e.pull.unwrap().number, 7);
    }

    #[tokio::test]
    async fn an_answer_is_by_whoever_gave_it_and_is_not_hidden_by_its_step() {
        let (asks, goes_on) = (waits(WaitKind::Questions), run());
        let answer = Seen::Answer("the second one".into());
        let told = acting(
            Who::Dispatch,
            in_step(async { only(&asks, &goes_on, answer) }),
        );
        let e = told.await;
        assert_eq!((e.who, e.what.as_str()), (Who::Dispatch, "run.answered"));
        assert_eq!(e.outside, "the second one");
        assert!(!e.quiet);
    }

    fn queued() -> Run {
        with(|run| run.state = RunState::Queued)
    }

    fn held(kind: HoldKind, reason: &str) -> Run {
        Run {
            held: Some(Held::new(kind, "hp", reason.into())),
            ..queued()
        }
    }

    fn go_on(note: &str, did: bool) -> Seen {
        let note = note.to_string();
        Seen::GoOn { note, did }
    }

    #[test]
    fn a_wait_that_ends_by_itself_says_what_it_waited_for() {
        let looked = Seen::Looked {
            step: "implement".into(),
            found: Vec::new(),
        };
        for (kind, seen) in [
            (WaitKind::ContinueOn, Seen::Tick),
            (WaitKind::WaitsFor, looked),
        ] {
            let e = only(&waits(kind), &run(), seen);
            assert_eq!((e.who, e.what.as_str()), (Who::Pipeline, "run.resumed"));
            assert_eq!(
                e.text,
                "\"Implement my tickets\" for COM-1 goes on by itself"
            );
            assert_eq!(e.outside, "which one?");
        }
    }

    #[test]
    fn going_on_early_and_a_step_that_was_done_are_answers() {
        let says = |kind, seen| {
            let e = only(&waits(kind), &run(), seen);
            assert_eq!(e.what, "run.answered");
            (e.text, e.outside)
        };
        let about = "\"Implement my tickets\" for COM-1";
        assert_eq!(
            says(WaitKind::YourStep, go_on("the key is in the vault", true)),
            (
                format!("Did the step that {about} needed"),
                "the key is in the vault".to_string()
            )
        );
        let at_once = (format!("Let {about} go on at once"), String::new());
        assert_eq!(says(WaitKind::WaitsFor, go_on("", false)), at_once);
        assert_eq!(says(WaitKind::ContinueOn, Seen::Retry), at_once);
    }

    #[test]
    fn a_run_that_is_held_back_says_so_once_and_who_let_it_start() {
        let about = "\"Implement my tickets\" for COM-1";
        for (kind, says) in [
            (HoldKind::Blocked, "waits for another ticket"),
            (HoldKind::PlanLimit, "waits for room in its agent's plan"),
        ] {
            let waits = held(kind, "why");
            let e = only(&queued(), &waits, Seen::Tick);
            assert_eq!((e.who, e.what.as_str()), (Who::Pipeline, "run.held"));
            assert_eq!(e.text, format!("{about} {says}"));
            assert_eq!(e.outside, "why");
            assert!(changed(&waits, &held(kind, "other"), &Seen::Tick).is_empty());

            let e = only(&waits, &run(), go_on("", false));
            assert_eq!(e.what, "run.answered");
            assert_eq!(
                e.text,
                format!("Let {about} start although it was held back")
            );
            assert_eq!(e.outside, "why");
        }
        for kind in [HoldKind::InLine, HoldKind::Offline, HoldKind::Memory] {
            assert!(changed(&queued(), &held(kind, "why"), &Seen::Tick).is_empty());
        }
    }

    #[test]
    fn a_run_that_gets_another_place_or_another_agent_says_so() {
        let moved = Run {
            front: Some("2026-12-20T08:00:00Z".into()),
            ..queued()
        };
        let e = only(&queued(), &moved, Seen::StartNext);
        assert_eq!(e.what, "run.answered");
        assert_eq!(
            e.text,
            "Moved \"Implement my tickets\" for COM-1 to the front of the queue"
        );
        let runs_on = Run {
            runs_on: "Runs on Codex".into(),
            ..queued()
        };
        let seen = Seen::RunsOn {
            agent: "codex".into(),
            why: "Runs on Codex because Claude's week is 95% used".into(),
        };
        let e = only(&queued(), &runs_on, seen);
        assert_eq!(
            (e.who, e.what.as_str()),
            (Who::Pipeline, "run.agent_changed")
        );
        assert_eq!(
            e.text,
            "\"Implement my tickets\" for COM-1 runs on another agent"
        );
        assert_eq!(e.outside, "Runs on Codex because Claude's week is 95% used");
    }

    #[test]
    fn the_approved_commit_is_the_one_shown_then_the_pull_requests_then_the_reviewed_one() {
        let pin = |head: &str| ReviewPin {
            head: head.into(),
            ..ReviewPin::default()
        };
        let run = with(|run| {
            for (step, ended, head) in [("review", "2026-12-01", "r1"), ("qa", "2026-12-02", "r2")]
            {
                let st = run.state_of(step);
                st.ended = ended.into();
                st.judged = Some(pin(head));
            }
        });
        let entry = || Entry::by(Who::You, "run.approved", "Approved");
        let shown = Shown {
            head: "shown".into(),
            seconds: Some(40),
        };
        let pull = view(34);
        let e = approved(entry(), &run, Some(&pull), &shown);
        assert_eq!((e.commit.as_str(), e.read), ("shown", Some(40)));
        let e = approved(entry(), &run, Some(&pull), &Shown::default());
        assert_eq!(e.commit, pull.head);
        let e = approved(entry(), &run, None, &Shown::default());
        assert_eq!(e.commit, "r2", "the newest review's");
    }
}

mod of_steps {
    use super::super::steps;
    use super::*;

    fn step(tool: &str, input: Value) -> Value {
        json!({ "tool": tool, "input": input })
    }

    #[test]
    fn the_ai_is_its_own_who() {
        assert_eq!(serde_json::to_value(Who::Ai).unwrap(), "ai");
        let e: Entry = serde_json::from_value(json!({ "at": "2026-12-22T10:00:00+03:00", "who": "ai", "what": "ai.asked", "text": "x" })).unwrap();
        assert_eq!(e.who, Who::Ai);
        assert!(Kind::Decisions.holds(&e));
        assert!(!Kind::Settings.holds(&e));
    }

    #[test]
    fn the_ais_steps_say_the_ai() {
        let send = json!({ "machine": "hp", "name": "hp-eng-1301", "text": "yes" });
        let ran = steps::ran(
            Who::Ai,
            "c1",
            &step("send_to_session", send),
            &Ok(json!({})),
        );
        assert_eq!((ran.who, ran.what.as_str()), (Who::Ai, "ai.acted"));
        assert!(ran.text.starts_with("The AI did:"), "{}", ran.text);
        let merge = json!({ "machine": "hp", "name": "hp-eng-1301" });
        let refused = steps::refused_by_line("c1", "merge_pull", &merge, None);
        assert_eq!(
            (refused.who, refused.what.as_str()),
            (Who::Ai, "step.rejected")
        );
        assert!(
            refused.text.starts_with("The AI may not"),
            "{}",
            refused.text
        );
        assert_eq!(refused.why, "line");
        assert!(!refused.is_quiet(), "a refused merge has no other line");
    }

    #[test]
    fn the_ais_session_steps_are_sessions_and_decisions() {
        let send = json!({ "machine": "hp", "name": "hp-eng-1301", "text": "yes" });
        let send = step("send_to_session", send);
        let ran = steps::ran(Who::Ai, "c1", &send, &Ok(json!({})));
        assert!(Kind::Sessions.holds(&ran));
        assert!(Kind::Decisions.holds(&ran));
    }

    #[test]
    fn a_runs_own_steps_are_quiet_until_one_fails() {
        let stop = step("stop_session", json!({ "machine": "hp", "name": "hp-x" }));
        let ran = |outcome| steps::ran(Who::Pipeline, "c1", &stop, &outcome);
        assert!(ran(Ok(Value::Null)).quiet);
        let failed = ran(Err("no server running".into()));
        assert!(!failed.quiet);
        assert_eq!(failed.outside, "no server running");
        assert_eq!(failed.conversation, "c1");
    }

    #[test]
    fn a_message_yardbell_sends_by_itself_is_not_an_approval() {
        let send = step(
            "send_to_session",
            json!({ "machine": "hp", "name": "hp-x", "text": "continue" }),
        );
        let e = steps::approved("c1", &send);
        assert_eq!((e.who, e.what.as_str()), (Who::Yardbell, "message.sent"));
        assert_eq!(e.text, "Sent a message to hp-x on hp");
        assert_eq!(e.outside, "continue", "what it says is not in the sentence");
    }

    #[tokio::test]
    async fn an_edited_step_is_logged_as_it_ran() {
        let mut stop = step("stop_session", json!({ "machine": "hp", "name": "hp-new" }));
        stop["original"] = json!({ "machine": "hp", "name": "hp-old" });
        let e = acting(Who::You, async { steps::approved("c1", &stop) }).await;
        assert_eq!(e.text, "Edited and approved stopping hp-new on hp");
        assert_eq!((e.who, e.session.as_str()), (Who::You, "hp-new"));
    }

    #[tokio::test]
    async fn a_deploy_step_line_quotes_the_step() {
        let tick = step(
            "tick_deploy_step",
            json!({ "id": "abcd1234", "done": true, "text": "Run rake users:backfill", "on": "ENG-12" }),
        );
        let e = acting(Who::You, async { steps::approved("c1", &tick) }).await;
        assert_eq!(e.text, "Approved ticking a deploy step of ENG-12");
        assert_eq!(e.outside, "Run rake users:backfill");
        let add = step(
            "add_deploy_step",
            json!({ "text": "Set MAIL_API_KEY in production", "on": "ENG-12" }),
        );
        let e = steps::ran(Who::Dispatch, "c1", &add, &Ok(Value::Null));
        assert_eq!(
            e.text,
            "Allowed by your rules: adding a deploy step to ENG-12"
        );
        assert_eq!(e.outside, "Set MAIL_API_KEY in production");
    }

    #[test]
    fn a_finished_review_names_the_commit_it_read() {
        let review = json!({
            "role": "review", "machine": "hp", "name": "hp-x-2", "verdict": "changes",
            "summary": "One thing is off.",
            "findings": [{ "severity": "high", "place": "a.rs:1", "text": "wrong" }],
            "of": {
                "machine": "hp", "name": "hp-x", "branch": "eng-1",
                "pin": { "head": "cafe42" },
                "pull": { "forge": "github", "number": 7, "url": "https://github.com/acme/app/pull/7" },
            },
        });
        let e = steps::reviewed("c1", &review);
        assert_eq!((e.who, e.what.as_str()), (Who::Dispatch, "review.finished"));
        assert_eq!((e.commit.as_str(), e.branch.as_str()), ("cafe42", "eng-1"));
        assert_eq!(e.pull.unwrap().number, 7);
        assert_eq!(e.outside, "One thing is off.");
        assert!(e.text.ends_with("changes needed, 1 high"), "{}", e.text);
    }
}

mod of_deletes {
    use super::super::delete::deleted_line;
    use super::super::pulls;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn this_month() -> String {
        Local::now().format("%Y-%m").to_string()
    }

    fn month_files(r: &Rig) -> Vec<String> {
        let folder = std::fs::read_dir(r.dir.path().join("activity")).unwrap();
        let mut names: Vec<String> = folder
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".jsonl"))
            .collect();
        names.sort();
        names
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    // Writing to the month fails, as its file is a link to a folder.
    fn unwritable(r: &Rig, month: &str) {
        let folder = r.dir.path().join(format!("folder-{month}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(r.dir.path().join("activity")).unwrap();
        std::os::unix::fs::symlink(&folder, r.file(month)).unwrap();
    }

    fn deletes(r: &Rig) -> Vec<Value> {
        let lines = r.lines(&this_month()).into_iter();
        lines.filter(|l| l["what"] == "log.deleted").collect()
    }

    #[test]
    fn deleting_old_months_leaves_every_kept_line_where_it_was() {
        let r = rig();
        r.put(note("september", at(9, 15, 9, 0)));
        r.put(note("october", at(10, 15, 9, 0)));
        r.put(note("november", at(11, 15, 9, 0)));
        let kept = |r: &Rig| -> Vec<(String, String)> {
            let page = r.journal.page(&Filter::default(), None, 50);
            let lines = page.entries.into_iter();
            let lines = lines.filter(|l| l.entry.what != "log.deleted");
            lines.map(|l| (l.id, l.entry.text)).collect()
        };
        let before = kept(&r);
        assert_eq!(before.len(), 3);

        let deleted = r
            .journal
            .delete(Delete::before("2026-10", Who::You))
            .unwrap();
        assert_eq!((deleted.entries, deleted.months), (1, 1));
        assert!(deleted.unread.is_empty());
        assert!(!r.file("2026-09").exists());
        assert_eq!(kept(&r), before[..2].to_vec());
        let lines = deletes(&r);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["who"], "you");
        assert_eq!(
            lines[0]["text"],
            "Deleted the log before October 2026: 1 entry"
        );

        let again = r.journal.delete(Delete::before("2026-10", Who::You));
        let nothing = Deleted {
            delete_number: deleted.delete_number,
            ..Deleted::default()
        };
        assert_eq!(again, Ok(nothing));
        assert_eq!(deletes(&r).len(), 1);

        for (month, refusal) in [
            (
                "2999-01",
                "deleting before January 2999 would take this month too",
            ),
            (
                "2026-13",
                "\"2026-13\" is not a month, write it like 2026-12",
            ),
            (
                "2026-00",
                "\"2026-00\" is not a month, write it like 2026-12",
            ),
        ] {
            let refused = r.journal.delete(Delete::before(month, Who::You));
            assert_eq!(refused, Err(refusal.to_string()));
        }
        assert_eq!(kept(&r), before[..2].to_vec());
        assert_eq!(r.journal.delete_number(), deleted.delete_number);
        assert_eq!(deletes(&r).len(), 1);
    }

    #[test]
    fn deleting_the_whole_log_leaves_one_line_and_no_month_comes_back() {
        let r = rig();
        r.put(note("older", at(10, 15, 9, 0)));
        r.put(note("newer", Local::now()));
        assert_eq!(r.journal.delete_number(), 0);

        let deleted = r.journal.delete(Delete::whole(Who::You)).unwrap();
        assert_eq!((deleted.entries, deleted.months), (2, 2));
        assert!(deleted.delete_number > 0);
        assert_eq!(r.journal.delete_number(), deleted.delete_number);
        let restarted = Journal::start(r.dir.path().join("activity"), Box::new(Vec::new));
        assert_eq!(restarted.delete_number(), deleted.delete_number);

        assert_eq!(month_files(&r), [format!("{}.jsonl", this_month())]);
        let lines = r.lines(&this_month());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["what"], "log.deleted");
        assert_eq!(lines[0]["who"], "you");
        assert_eq!(lines[0]["text"], "Deleted the whole log: 2 entries");

        r.put(note("too old", at(1, 15, 9, 0)));
        restarted.record(note("too old", at(1, 15, 9, 0)));
        restarted.flush();
        assert!(!r.file("2026-01").exists());
        assert_eq!(r.journal.problem(), None);
        let saved = r.dir.path().join("activity").join("deleted.json");
        assert_eq!(mode(&saved), 0o600);

        let off = Journal::default().delete(Delete::whole(Who::You));
        assert_eq!(off, Err("the activity log is off".to_string()));
    }

    #[test]
    fn what_waits_for_a_deleted_month_goes_with_it_and_no_gap_tells_of_it() {
        let r = rig();
        unwritable(&r, "2026-11");
        for i in 0..KEPT_WAITING + 3 {
            r.journal.record(note(&format!("{i}"), at(11, 15, 9, 0)));
        }
        r.journal.flush();
        let problem = r.journal.problem().expect("the month cannot be written");
        assert_eq!((problem.waiting, problem.lost), (KEPT_WAITING, 3));

        let deleted = r
            .journal
            .delete(Delete::before("2026-12", Who::You))
            .unwrap();
        assert_eq!((deleted.entries, deleted.months), (KEPT_WAITING as u64, 1));
        assert_eq!(deleted.unread, ["2026-11"]);
        assert_eq!(r.journal.problem(), None);
        assert!(std::fs::symlink_metadata(r.file("2026-11")).is_err());
        let whats: Vec<Value> = r
            .lines(&this_month())
            .into_iter()
            .map(|l| l["what"].clone())
            .collect();
        assert_eq!(whats, ["log.deleted"]);
    }

    #[test]
    fn a_deleted_merge_is_remembered_for_31_days() {
        let r = rig();
        let now = Local::now();
        let url = |n: u64| format!("https://github.com/acme/demo-app/pull/{n}");
        for (n, days) in [(1, 20), (2, 40)] {
            let pull = PullNote::at(&url(n)).unwrap();
            let merged = stamp(now - Span::days(days));
            r.put(pulls::merged_outside(&pull, false, &merged, now));
        }
        r.journal.delete(Delete::whole(Who::You)).unwrap();
        assert!(r.journal.merge_deleted(&url(1), now));
        assert!(!r.journal.merge_deleted(&url(2), now));
        assert!(!r.journal.merge_deleted(&url(1), now + Span::days(12)));
        let restarted = Journal::start(r.dir.path().join("activity"), Box::new(Vec::new));
        assert!(restarted.merge_deleted(&url(1), now));
        let saved = r.dir.path().join("activity").join("deleted-merges.json");
        assert_eq!(mode(&saved), 0o600);
    }

    #[test]
    fn a_merge_still_waiting_is_remembered_too() {
        let r = rig();
        unwritable(&r, &this_month());
        let url = "https://github.com/acme/demo-app/pull/3";
        r.put(Entry::by(Who::You, "pull.merged", "Merged pull request #3").pull_at(url));
        assert_eq!(r.journal.problem().map(|p| p.waiting), Some(1));
        r.journal.delete(Delete::whole(Who::You)).unwrap();
        assert!(r.journal.merge_deleted(url, Local::now()));
    }

    #[test]
    fn a_delete_that_cannot_be_saved_removes_nothing_and_remembers_no_merge() {
        let r = rig();
        let now = Local::now();
        let folder = r.dir.path().join("activity");
        let url = |n: u64| format!("https://github.com/acme/demo-app/pull/{n}");
        let merge = |n: u64, month: u32| {
            let pull = PullNote::at(&url(n)).unwrap();
            let merged = stamp(now - Span::days(10));
            let line = pulls::merged_outside(&pull, false, &merged, now);
            r.put(line.at(at(month, 15, 9, 0)));
        };
        let held = || -> Value {
            let text = std::fs::read_to_string(folder.join("deleted-merges.json"));
            text.map_or(json!({}), |text| serde_json::from_str(&text).unwrap())
        };
        // Saving deleted.json fails, as its temporary file is a folder.
        let blocked = folder.join("deleted.tmp");
        let refused = |before: &str| {
            let files = month_files(&r);
            let lines = deletes(&r).len();
            let number = r.journal.delete_number();
            let answer = r.journal.delete(Delete::before(before, Who::You));
            let saving = format!("could not save {}: ", folder.join("deleted.json").display());
            assert!(
                answer.as_ref().is_err_and(|e| e.starts_with(&saving)),
                "{answer:?}"
            );
            assert_eq!(month_files(&r), files);
            assert_eq!(deletes(&r).len(), lines);
            assert_eq!(r.journal.delete_number(), number);
        };

        merge(1, 9);
        std::fs::create_dir(&blocked).unwrap();
        refused("2026-10");
        assert_eq!(held(), json!({}));
        assert!(!r.journal.merge_deleted(&url(1), now));

        std::fs::remove_dir(&blocked).unwrap();
        r.journal
            .delete(Delete::before("2026-10", Who::You))
            .unwrap();
        let before = held();
        assert!(before.get(url(1)).is_some(), "{before}");
        merge(2, 10);
        std::fs::create_dir(&blocked).unwrap();
        refused("2026-11");
        assert_eq!(held(), before);
        let restarted = Journal::start(folder.clone(), Box::new(Vec::new));
        for journal in [&r.journal, &restarted] {
            assert!(journal.merge_deleted(&url(1), now));
            assert!(!journal.merge_deleted(&url(2), now));
        }
    }

    #[test]
    fn the_readers_list_months_read_forward_and_pass_over_a_month_that_is_gone() {
        let r = rig();
        r.put(note("locked", at(8, 15, 9, 0)));
        r.put(note("first", at(9, 15, 9, 0)));
        r.put(Entry::by(Who::Yardbell, "session.idle", "idle").at(at(9, 15, 9, 1)));
        r.put(note("same", at(9, 15, 9, 2)));
        r.put(note("same", at(9, 15, 9, 3)));
        r.put(note("gone", at(11, 15, 9, 0)));
        let size = |month: &str| std::fs::metadata(r.file(month)).unwrap().len();
        let listed = |month: &str, unread: bool| Month {
            month: month.to_string(),
            bytes: size(month),
            unread,
        };
        let locked = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(r.file("2026-08"), locked).unwrap();
        assert_eq!(
            r.journal.months(),
            [
                listed("2026-08", true),
                listed("2026-09", false),
                listed("2026-11", false)
            ]
        );

        let mut forward = r.journal.forward(None, None);
        std::fs::remove_file(r.file("2026-11")).unwrap();
        let texts: Vec<String> = forward.by_ref().map(|e| e.text).collect();
        assert_eq!(texts, ["first", "idle", "same", "same"]);
        assert_eq!(forward.unread, ["2026-08"]);

        std::os::unix::fs::symlink(r.dir.path().join("nowhere"), r.file("2026-10")).unwrap();
        r.put(note("after", at(11, 15, 9, 0)));
        assert_eq!(r.texts(&Filter::default()), ["after", "same", "first"]);
        let page = r.journal.page(&Filter::default(), None, 50);
        assert_eq!(page.unread, ["2026-08"]);

        std::fs::create_dir(r.file("2026-07")).unwrap();
        let folder = Month {
            month: "2026-07".to_string(),
            bytes: 0,
            unread: true,
        };
        assert_eq!(
            r.journal.months(),
            [
                folder,
                listed("2026-08", true),
                listed("2026-09", false),
                listed("2026-11", false)
            ]
        );
    }

    #[test]
    fn the_delete_line_says_what_went_and_how_many() {
        let before = Delete::before("2026-12", Who::You);
        let one = deleted_line(&before, 1);
        assert_eq!(one.text, "Deleted the log before December 2026: 1 entry");
        assert_eq!(
            deleted_line(&before, 1_234_567).text,
            "Deleted the log before December 2026: 1,234,567 entries"
        );
        let whole = deleted_line(&Delete::whole(Who::You), 5678);
        assert_eq!(whole.text, "Deleted the whole log: 5,678 entries");
        assert_eq!((one.who, one.what.as_str()), (Who::You, "log.deleted"));
        assert!(!one.is_quiet());

        let kept = Delete::kept_for(3, at(12, 21, 9, 0), Who::Yardbell);
        let cut = Cut::Before("2026-09".to_string());
        assert_eq!(
            (&kept.cut, kept.who, kept.kept_for),
            (&cut, Who::Yardbell, Some(3))
        );
        let expired = deleted_line(&kept, 1234);
        assert_eq!(
            expired.text,
            "Deleted the log before September 2026, kept for 3 months: 1,234 entries"
        );
        let said = (expired.who, expired.what.as_str(), expired.area.as_str());
        assert_eq!(said, (Who::Yardbell, "log.expired", "activity_log"));
        assert!(!expired.is_quiet());

        assert!(Kind::Decisions.holds(&one) && !Kind::Settings.holds(&one));
        assert!(Kind::Settings.holds(&expired) && !Kind::Decisions.holds(&expired));
        let hidden = Filter {
            without: vec![Kind::Decisions, Kind::Settings],
            ..Filter::default()
        };
        assert!(hidden.holds(&one) && hidden.holds(&expired));
        let runs = Filter {
            kind: Some(Kind::Runs),
            ..Filter::default()
        };
        assert!(!runs.holds(&one) && !runs.holds(&expired));

        let may = Delete::kept_for(3, at(5, 31, 9, 0), Who::Yardbell);
        assert_eq!(may.cut, Cut::Before("2026-02".to_string()));
    }

    #[test]
    fn a_forward_read_goes_on_when_months_are_deleted_under_it() {
        let r = rig();
        let september = |i: i64| at(9, 1, 0, 0) + Span::minutes(i);
        for i in 0..1000 {
            r.journal
                .record(note(&format!("september {i}"), september(i)));
        }
        for (month, name) in [(10, "october"), (11, "november")] {
            for i in 0..2 {
                r.journal
                    .record(note(&format!("{name} {i}"), at(month, 15, 9, i)));
            }
        }
        r.journal.flush();
        assert!(std::fs::metadata(r.file("2026-09")).unwrap().len() > read::BLOCK);

        let mut forward = r.journal.forward(None, Some(at(12, 1, 0, 0)));
        let first = forward.next().map(|e| e.text);
        assert_eq!(first.as_deref(), Some("september 0"));
        r.journal
            .delete(Delete::before("2026-11", Who::You))
            .unwrap();
        assert!(!r.file("2026-09").exists() && !r.file("2026-10").exists());

        let rest: Vec<String> = forward.by_ref().map(|e| e.text).collect();
        let mut expected: Vec<String> = (1..1000).map(|i| format!("september {i}")).collect();
        expected.extend(["november 0".to_string(), "november 1".to_string()]);
        assert_eq!(rest, expected);
        assert!(forward.unread.is_empty(), "{:?}", forward.unread);
    }

    #[test]
    fn a_forward_read_skips_a_broken_line_and_reads_on() {
        let r = rig();
        r.put(note("one", at(12, 1, 9, 0)));
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(r.file("2026-12"))
            .unwrap();
        file.write_all(b"{\"at\":\"2026-12-01T09:00:30+02:00\",\"wh")
            .unwrap();
        r.put(note("two", at(12, 1, 9, 1)));
        let texts: Vec<String> = r.journal.forward(None, None).map(|e| e.text).collect();
        assert_eq!(texts, ["one", "two"]);
    }
}

mod by_ticket {
    use super::*;
    use crate::journal::tickets::{Group, Sort, Stands, Tickets};

    fn pattern() -> regex::Regex {
        regex::RegexBuilder::new(r"com-\d+")
            .case_insensitive(true)
            .build()
            .unwrap()
    }

    fn by(what: &str, branch: &str, minute: u32) -> Entry {
        Entry::by(Who::Yardbell, what, format!("{what} {branch}"))
            .at(at(7, 1, 10, minute))
            .session("devbox1", "devbox1-a")
            .branch(branch)
    }

    fn read(r: &Rig, filter: &Filter) -> Tickets {
        r.journal.tickets(filter, at(6, 24, 0, 0), Some(&pattern()))
    }

    fn named<'a>(t: &'a Tickets, name: &str) -> &'a Group {
        let found = t.groups.iter().find(|g| g.name == name);
        found.unwrap_or_else(|| panic!("no {name} in {t:?}"))
    }

    fn whats(g: &Group) -> Vec<&str> {
        g.steps.iter().map(|s| s.entry.what.as_str()).collect()
    }

    #[test]
    fn a_ticket_has_its_steps_in_order_and_the_newest_ticket_is_first() {
        let r = rig();
        r.put(by("session.started", "com-8042-invites", 0));
        r.put(by("session.started", "com-8039-inbox", 1));
        r.put(by("review.started", "com-8042-invites", 2).ticket("COM-8042"));
        r.put(by("review.finished", "com-8042-invites", 3));
        let t = read(&r, &Filter::default());
        let names: Vec<&str> = t.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["COM-8042", "COM-8039"]);
        assert_eq!(t.groups[0].sort, Sort::Ticket);
        assert_eq!(
            whats(&t.groups[0]),
            ["session.started", "review.started", "review.finished"]
        );
        assert_eq!(t.groups[0].stands, Some(Stands::Reviewed));
        assert_eq!(t.groups[1].stands, Some(Stands::Working));
        assert!(!t.older);
    }

    #[test]
    fn where_it_stands_also_comes_from_what_the_log_leaves_out() {
        let r = rig();
        let pull = PullNote::from(&view(8));
        let ready = Entry {
            pull: Some(pull),
            ..by("pull.ready", "com-8042-invites", 1)
        };
        r.put(by("session.started", "com-8042-invites", 0));
        r.put(ready);
        r.put(by("session.idle", "com-8042-invites", 2));
        r.put(by("session.finished", "com-8042-invites", 3));
        r.put(by("session.idle", "com-8039-inbox", 4));
        let t = read(&r, &Filter::default());
        assert_eq!(t.groups.len(), 1, "only idle is nothing to show: {t:?}");
        assert_eq!(whats(&t.groups[0]), ["session.started", "session.finished"]);
        assert_eq!(t.groups[0].stands, Some(Stands::Ready));
        assert_eq!(t.groups[0].pull.as_ref().unwrap().number, 8);
    }

    #[test]
    fn a_session_that_moved_again_is_not_stuck() {
        let r = rig();
        r.put(by("session.stuck", "com-1-a", 0));
        r.put(by("session.stuck", "com-2-b", 1));
        r.put(by("session.idle", "com-2-b", 2));
        let t = read(&r, &Filter::default());
        assert_eq!(named(&t, "COM-1").stands, Some(Stands::Stuck));
        assert_eq!(named(&t, "COM-2").stands, None);
    }

    #[test]
    fn an_entry_without_a_branch_goes_with_its_run_pull_request_or_session() {
        let r = rig();
        let bare = |what: &str, minute| {
            Entry::by(Who::You, what, what.to_string()).at(at(7, 1, 10, minute))
        };
        r.put(by("run.started", "com-7-x", 0).run("run-1", "fix"));
        r.put(by("session.started", "com-8-y", 1).pull(&view(9)));
        r.put(bare("run.answered", 2).run("run-1", "fix"));
        r.put(bare("pull.merged", 3).pull(&view(9)));
        r.put(bare("message.sent", 4).session("devbox1", "devbox1-a"));
        r.put(bare("settings.changed", 5).area("phone"));
        let t = read(&r, &Filter::default());
        assert_eq!(whats(named(&t, "COM-7")), ["run.started", "run.answered"]);
        assert_eq!(
            whats(named(&t, "COM-8")),
            ["session.started", "pull.merged", "message.sent"]
        );
        assert_eq!(named(&t, "COM-8").stands, Some(Stands::Merged));
        assert_eq!(whats(named(&t, "")), ["settings.changed"]);
        assert_eq!(named(&t, "").sort, Sort::Other);
    }

    #[test]
    fn a_branch_without_a_ticket_and_work_on_main_have_their_own_groups() {
        let r = rig();
        r.put(by("session.started", "fix-login", 0).folder("web"));
        r.put(by("session.started", "main", 1).folder("web"));
        r.put(by("session.started", "main", 2).folder("api"));
        let t = read(&r, &Filter::default());
        assert_eq!(named(&t, "fix-login").sort, Sort::Branch);
        assert_eq!(named(&t, "web").sort, Sort::Folder);
        assert_eq!(named(&t, "api").sort, Sort::Folder);
        assert_eq!(t.groups.len(), 3);
    }

    #[test]
    fn equal_steps_are_one_and_only_the_newest_hundred_are_sent() {
        let r = rig();
        for minute in 0..3 {
            r.put(Entry {
                text: "Asked again".into(),
                ..by("message.sent", "com-5-z", minute)
            });
        }
        for n in 0..105 {
            let mut e = by("message.sent", "com-6-z", 10);
            e.text = format!("Message {n}");
            r.put(e);
        }
        let t = read(&r, &Filter::default());
        assert_eq!(named(&t, "COM-5").steps.len(), 1);
        assert_eq!(named(&t, "COM-5").steps[0].count, 3);
        let long = named(&t, "COM-6");
        assert_eq!((long.steps.len(), long.left_out), (100, 5));
        assert_eq!(long.steps[99].entry.text, "Message 104");
    }

    #[test]
    fn what_is_older_is_not_read_but_said() {
        let r = rig();
        r.put(note("long ago", at(5, 1, 9, 0)).branch("com-3-old"));
        r.put(by("session.started", "com-4-new", 0));
        let t = read(&r, &Filter::default());
        assert_eq!(t.groups.len(), 1);
        assert!(t.older);
    }

    #[test]
    fn a_kind_turned_off_is_left_out_unless_the_entry_is_of_another_kind_too() {
        let r = rig();
        r.put(by("session.started", "com-1-a", 0));
        r.put(by("pull.merged", "com-1-a", 1));
        let merged_by_you = Entry {
            who: Who::You,
            ..by("pull.merged", "com-1-a", 2)
        };
        r.put(merged_by_you);
        let filter = Filter {
            without: vec![Kind::Sessions, Kind::Pulls],
            ..Filter::default()
        };
        let t = read(&r, &filter);
        assert_eq!(whats(&t.groups[0]), ["pull.merged"]);
        assert_eq!(t.groups[0].steps[0].entry.who, Who::You);
    }
}
