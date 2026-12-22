use super::*;
use crate::journal::PullNote;
use chrono::TimeZone;

fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .unwrap()
}

fn entry(who: Who, what: &str, at: DateTime<Local>) -> Entry {
    Entry::by(who, what, what).at(at)
}

fn of_pull(what: &str, number: u64, at: DateTime<Local>) -> Entry {
    let url = format!("https://github.com/acme/demo-app/pull/{number}");
    Entry {
        pull: PullNote::at(&url),
        ..entry(Who::You, what, at)
    }
}

fn of_run(what: &str, run: &str, why: &str, at: DateTime<Local>) -> Entry {
    entry(Who::Pipeline, what, at)
        .run(run, "ticket-to-pr")
        .why(why)
}

fn times(n: usize, one: impl Fn(u64) -> Entry) -> Vec<Entry> {
    (1..=n as u64).map(one).collect()
}

fn number(entries: &[Entry], id: &str) -> Option<(String, &'static str, String)> {
    let all = numbers(entries, at(1, 0, 0)).numbers;
    let found = all.into_iter().find(|n| n.id == id)?;
    Some((found.value, found.label, found.detail))
}

fn ids(entries: &[Entry]) -> Vec<&'static str> {
    suggestions(entries, false).iter().map(|s| s.id).collect()
}

fn shown(shares: Vec<Share>) -> Vec<(&'static str, usize)> {
    shares.into_iter().map(|s| (s.label, s.count)).collect()
}

#[test]
fn what_never_happened_is_not_a_zero() {
    let log = [entry(Who::You, "session.started", at(3, 9, 0))];
    assert_eq!(numbers(&log, at(1, 0, 0)), Numbers::default());
    assert_eq!(suggestions(&log, false), Vec::new());
}

#[test]
fn a_pull_request_is_merged_once_at_its_true_time() {
    let outside = |number, merged: DateTime<Local>| Entry {
        who: Who::OutsideTool,
        merged: crate::journal::stamp(merged),
        ..of_pull("pull.merged", number, at(5, 9, 0))
    };
    let mut log = vec![
        of_pull("pull.merged", 1, at(5, 8, 0)),
        of_pull("pull.merged", 1, at(5, 8, 1)),
    ];
    let one = ("1".to_string(), "pull request merged", String::new());
    assert_eq!(number(&log, "merged"), Some(one));

    log.push(of_pull("pull.auto_merged", 2, at(5, 8, 2)));
    log.push(outside(3, at(4, 18, 0)));
    log.push(outside(4, at(1, 0, 0) - chrono::Duration::days(3)));
    let (value, label, detail) = number(&log, "merged").unwrap();
    assert_eq!((value.as_str(), label), ("3", "pull requests merged"));
    assert_eq!(detail, "2 in Yardbell, 1 on GitHub or GitLab");

    let only = [outside(3, at(4, 18, 0))];
    assert_eq!(number(&only, "merged").unwrap().2, "on GitHub or GitLab");
}

#[test]
fn the_time_to_an_approval_is_a_median_from_the_last_time_it_was_ready() {
    let mut log = vec![
        of_pull("pull.ready", 1, at(5, 8, 0)),
        of_pull("pull.ready", 1, at(5, 9, 0)),
        of_pull("pull.merged", 1, at(5, 9, 10)),
        of_run("run.waiting", "r1", "wait_step", at(5, 10, 0)),
        of_run("run.approved", "r1", "wait_step", at(5, 13, 0)),
    ];
    assert_eq!(number(&log, "until_approved"), None, "two say too little");

    log.push(of_pull("pull.ready", 2, at(5, 14, 0)));
    log.push(of_pull("pull.approved", 2, at(5, 14, 30)));
    log.push(of_pull("pull.merged", 2, at(5, 20, 0)));
    let (value, label, detail) = number(&log, "until_approved").unwrap();
    assert_eq!(
        (value.as_str(), label),
        ("30 min", "from ready to approved")
    );
    assert_eq!(detail, "median of 3 approvals");

    log.push(of_pull("pull.ready", 3, at(6, 8, 0)));
    log.push(of_pull("pull.merged", 3, at(6, 9, 0)));
    assert_eq!(number(&log, "until_approved").unwrap().0, "45 min");
}

#[test]
fn only_a_wait_that_ended_in_an_approval_by_somebody_counts() {
    let waited = |what: &str, number: u64| {
        vec![
            of_pull("pull.ready", number, at(5, 8, 0)),
            of_pull(what, number, at(5, 9, 0)),
            of_pull("pull.merged", number, at(5, 10, 0)),
        ]
    };
    let mut log = waited("pull.approved", 1);
    log.extend(waited("pull.approved", 2));
    for ended in ["pull.sent_back", "pull.auto_merged", "pull.closed"] {
        let more: Vec<Entry> = log.iter().cloned().chain(waited(ended, 3)).collect();
        assert_eq!(number(&more, "until_approved"), None, "{ended}");
    }
    log.extend([
        of_run("run.waiting", "r1", "questions", at(6, 8, 0)),
        of_run("run.approved", "r1", "wait_step", at(6, 9, 0)),
        of_run("run.waiting", "r2", "wait_step", at(6, 8, 0)),
        of_run("run.rejected", "r2", "wait_step", at(6, 9, 0)),
        of_run("run.approved", "r2", "wait_step", at(6, 10, 0)),
    ]);
    assert_eq!(number(&log, "until_approved"), None);
}

#[test]
fn a_run_and_the_pull_request_it_opened_are_one_piece_of_work() {
    let opened = of_pull("pull.opened", 7, at(5, 7, 0)).run("r7", "ticket-to-pr");
    let log = [
        opened,
        of_run("run.waiting", "r7", "wait_step", at(5, 8, 0)),
        of_pull("pull.ready", 7, at(5, 8, 5)),
        of_run("run.rejected", "r7", "wait_step", at(5, 9, 0)),
        of_pull("pull.sent_back", 7, at(5, 9, 30)),
        of_pull("pull.ready", 8, at(5, 9, 40)),
    ];
    let (value, label, detail) = number(&log, "sent_back").unwrap();
    assert_eq!(
        (value.as_str(), label),
        ("1", "sent back after it was ready")
    );
    assert_eq!(detail, "of 2 that were ready");
}

#[test]
fn only_a_wait_for_the_persons_words_is_a_wait_for_an_answer() {
    let mut log = vec![
        of_run("run.waiting", "r1", "wait_step", at(5, 8, 0)),
        of_run("run.waiting", "r1", "offline", at(5, 9, 0)),
    ];
    assert_eq!(number(&log, "answers"), None);
    log.push(of_run("run.waiting", "r1", "waits_for", at(5, 9, 30)));
    assert_eq!(number(&log, "answers"), None);
    let asks = ["asking", "questions", "needs_you", "your_step"];
    for (i, why) in asks.into_iter().enumerate() {
        log.push(of_run("run.waiting", "r1", why, at(5, 10, i as u32)));
    }
    let (value, label, _) = number(&log, "answers").unwrap();
    let label = (value.as_str(), label);
    assert_eq!(label, ("4", "times a run waited for your answer"));
}

#[test]
fn a_session_that_got_stuck_twice_is_lost_once() {
    let stuck = |name: &str, minute| {
        entry(Who::Yardbell, "session.stuck", at(5, 9, minute)).session("hp", name)
    };
    let log = [stuck("a", 0), stuck("a", 40), stuck("b", 50)];
    assert_eq!(number(&log, "lost").unwrap().0, "2");
}

#[test]
fn a_session_is_lost_when_it_got_stuck_or_had_no_result() {
    let mut log = times(6, |n| {
        entry(Who::You, "session.started", at(5, 8, n as u32))
    });
    log.push(entry(Who::You, "session.stopped", at(5, 9, 0)));
    log.push(of_run("run.waiting", "r1", "closed", at(5, 9, 0)));
    assert_eq!(number(&log, "lost"), None);

    log.push(of_run("run.waiting", "r1", "no_result", at(5, 9, 0)));
    log.push(entry(Who::Yardbell, "session.stuck", at(5, 9, 1)));
    let (value, _, detail) = number(&log, "lost").unwrap();
    assert_eq!(
        (value.as_str(), detail.as_str()),
        ("2", "of 6 that were started")
    );
}

#[test]
fn a_repair_helped_when_its_pull_request_was_good_before_the_next_one() {
    let checks = |number, why, minute| of_pull("pull.checks", number, at(5, 8, minute)).why(why);
    let log = [
        of_pull("repair.sent", 1, at(5, 8, 0)),
        checks(1, "fail", 1),
        checks(2, "pass", 2),
        of_pull("repair.sent", 1, at(5, 8, 3)),
        checks(1, "pass", 4),
        of_pull("repair.sent", 2, at(5, 8, 5)),
        of_pull("repair.gave_up", 2, at(5, 8, 6)),
        of_pull("pull.ready", 2, at(5, 8, 7)),
        entry(Who::Yardbell, "repair.sent", at(5, 8, 8)),
        entry(Who::You, "stop.on", at(5, 8, 9)),
    ];
    let (value, label, detail) = number(&log, "repairs").unwrap();
    assert_eq!((value.as_str(), label), ("4", "repairs sent to sessions"));
    assert_eq!(detail, "1 helped");
}

#[test]
fn approvals_are_told_apart_by_how_they_were_given() {
    let log = [
        of_pull("pull.merged", 1, at(5, 8, 0)).how(How::OneTap),
        of_run("run.approved", "r1", "wait_step", at(5, 8, 1)).how(How::Card),
        of_run("run.approved", "r1", "wait_step", at(5, 9, 1)).how(How::Card),
        of_pull("pull.approved", 2, at(5, 8, 2)).how(How::Forge),
        of_pull("pull.merged", 2, at(5, 8, 3)).how(How::Forge),
        of_pull("pull.merged", 3, at(5, 8, 3)),
    ];
    assert_eq!(
        shown(numbers(&log, at(1, 0, 0)).approvals),
        [
            ("One tap", 1),
            ("After the card", 2),
            ("On GitHub or GitLab", 1)
        ]
    );
}

#[test]
fn followups_are_counted_by_what_was_chosen() {
    let chose = |what: &str, title: &str| entry(Who::You, what, at(5, 8, 0)).outside(title);
    let mut log = vec![
        chose("followup.dropped", "a"),
        chose("followup.ticket", "b"),
        chose("followup.later", "c"),
        chose("followup.ticket", "c"),
        chose("followup.dropped", "d"),
        chose("followup.undone", "d"),
        chose("followup.later", "e"),
        chose("followup.todo", "e"),
    ];
    let became = |log: &[Entry]| shown(numbers(log, at(1, 0, 0)).followups);
    assert_eq!(
        became(&log),
        [("Made a ticket", 2), ("Dropped", 1), ("Moved to To do", 1)]
    );
    log.push(chose("followup.ticket", "b").run("r1", "ticket-to-pr"));
    let another = "the same words in another run are another one";
    assert_eq!(became(&log)[0].1, 3, "{another}");
}

#[test]
fn numbers_need_only_the_lines_they_read() {
    let links = of_pull("run.finished", 7, at(5, 7, 0)).run("r7", "ticket-to-pr");
    let log = vec![
        links,
        entry(Who::Yardbell, "session.idle", at(5, 7, 1)),
        entry(Who::You, "settings.changed", at(5, 7, 2)),
        entry(Who::You, "session.started", at(5, 7, 3)),
        entry(Who::Yardbell, "session.stuck", at(5, 7, 4)).session("laptop", "a"),
        of_run("run.waiting", "r7", "wait_step", at(5, 8, 0)),
        of_pull("pull.ready", 7, at(5, 8, 5)),
        of_run("run.rejected", "r7", "wait_step", at(5, 9, 0)),
        of_pull("pull.sent_back", 7, at(5, 9, 30)),
        of_run("run.approved", "r7", "wait_step", at(5, 10, 0)).how(How::Card),
        of_pull("repair.sent", 7, at(5, 10, 5)),
        of_pull("repair.gave_up", 7, at(5, 10, 6)),
        of_pull("pull.merged", 7, at(5, 11, 0)).how(How::OneTap),
        entry(Who::You, "followup.ticket", at(5, 11, 1)).outside("a"),
    ];
    let dropped: Vec<&str> = log
        .iter()
        .filter(|e| !needs(e))
        .map(|e| e.what.as_str())
        .collect();
    assert_eq!(dropped, ["session.idle", "settings.changed"]);
    let kept: Vec<Entry> = log.iter().filter(|e| needs(e)).cloned().collect();
    let all = numbers(&log, at(1, 0, 0));
    assert_eq!(numbers(&kept, at(1, 0, 0)), all);
    let unlinked = numbers(&kept[1..], at(1, 0, 0));
    assert_ne!(
        unlinked, all,
        "the run and its pull request are one piece of work"
    );
}

#[test]
fn a_deleted_follow_up_counts_as_dropped_unless_it_was_decided() {
    let chose = |what: &str, title: &str| entry(Who::You, what, at(5, 8, 0)).outside(title);
    let log = vec![
        chose("followup.later", "a"),
        chose("followup.deleted", "a").why("dropped"),
        chose("followup.ticket", "b"),
        chose("followup.deleted", "b"),
        chose("followup.deleted", "c").why("dropped"),
        chose("followup.done_now", "d"),
        chose("followup.deleted", "d"),
        chose("followup.dropped", "e"),
        chose("followup.deleted", "e"),
    ];
    assert_eq!(
        shown(numbers(&log, at(1, 0, 0)).followups),
        [
            ("Done in the same change", 1),
            ("Made a ticket", 1),
            ("Dropped", 3)
        ]
    );
}

#[test]
fn deleting_one_decided_before_the_window_counts_nothing() {
    let deleted = |title: &str| entry(Who::You, "followup.deleted", at(5, 8, 0)).outside(title);
    let log = vec![deleted("a"), deleted("b").why("dropped")];
    assert_eq!(
        shown(numbers(&log, at(1, 0, 0)).followups),
        [("Dropped", 1)]
    );
}

#[test]
fn many_taps_on_low_risk_suggest_to_merge_them_by_themselves() {
    let tap = |risk| {
        move |n| Entry {
            risk: Some(risk),
            ..of_pull("pull.merged", n, at(5, 8, n as u32)).how(How::OneTap)
        }
    };
    let log = times(5, tap(Level::Low));
    assert_eq!(ids(&log[..4]), [""; 0], "four are not enough");
    let [said] = &suggestions(&log, false)[..] else {
        panic!("one suggestion");
    };
    assert_eq!(said.id, "auto_merge");
    assert!(said.text.starts_with("You merged 5 low-risk pull requests"));
    assert_eq!(said.href, "/settings#integrations");
    assert_eq!(suggestions(&log, true), [], "it is on already");
    assert_eq!(ids(&times(5, tap(Level::Medium))), [""; 0]);
}

#[test]
fn quick_approvals_of_high_risk_suggest_to_read_the_reasons() {
    let approved = |risk, seconds| {
        move |n: u64| Entry {
            risk: Some(risk),
            read: seconds,
            ..of_run(
                "run.approved",
                &format!("r{n}"),
                "wait_step",
                at(5, 8, n as u32),
            )
        }
    };
    let mut log = times(3, approved(Level::High, Some(29)));
    assert_eq!(ids(&log[..2]), [""; 0]);
    log.extend(times(4, approved(Level::High, Some(30))));
    log.extend(times(4, approved(Level::High, None)));
    log.extend(times(4, approved(Level::Low, Some(2))));
    let said = suggestions(&log, false);
    assert_eq!(said.len(), 1);
    assert!(
        said[0]
            .text
            .starts_with("You approved 3 of 11 high-risk changes"),
        "{}",
        said[0].text
    );
}

#[test]
fn much_work_sent_back_suggests_a_note_for_the_agents() {
    let ready = |n| of_pull("pull.ready", n, at(5, 8, n as u32));
    let back = |n| of_pull("pull.sent_back", n, at(5, 9, n as u32));
    let log = |all: usize, sent: usize| [times(all, ready), times(sent, back)].concat();
    assert_eq!(ids(&log(4, 4)), [""; 0], "four are not enough");
    assert_eq!(ids(&log(10, 3)), [""; 0], "three of ten is not much");
    let said = suggestions(&log(10, 4), false);
    assert_eq!((said.len(), said[0].id), (1, "sent_back"));
    assert!(said[0].text.starts_with("You sent back 4 of 10 changes"));
    assert_eq!(said[0].href, "/pipeline?view=settings");
}

#[test]
fn many_lost_sessions_suggest_to_look_at_the_machine() {
    let started = |n| entry(Who::You, "session.started", at(5, 8, n as u32));
    let stuck = |n| {
        entry(Who::Yardbell, "session.stuck", at(5, 9, n as u32)).session("hp", &format!("s{n}"))
    };
    let log = |all: usize, lost: usize| [times(all, started), times(lost, stuck)].concat();
    assert_eq!(ids(&log(4, 4)), [""; 0], "four are not enough");
    assert_eq!(ids(&log(10, 2)), [""; 0], "two of ten is not many");
    let said = suggestions(&log(10, 3), false);
    assert_eq!((said.len(), said[0].id), (1, "lost"));
    assert!(said[0].text.starts_with("3 of 10 sessions got stuck"));
}

#[test]
fn a_choice_made_for_most_followups_suggests_to_tell_the_agents() {
    let chose = |what: &'static str| {
        move |n: u64| entry(Who::You, what, at(5, 8, n as u32)).outside(format!("{what} {n}"))
    };
    let log = |dropped: usize, done: usize, later: usize| {
        [
            times(dropped, chose("followup.dropped")),
            times(done, chose("followup.done_now")),
            times(later, chose("followup.later")),
        ]
        .concat()
    };
    assert_eq!(ids(&log(4, 0, 0)), [""; 0], "four are not enough");
    assert_eq!(ids(&log(3, 3, 0)), [""; 0], "half is not most");
    assert_eq!(ids(&log(4, 1, 1)), ["followups_dropped"]);
    assert_eq!(ids(&log(1, 4, 1)), ["followups_done"]);
    let said = suggestions(&log(4, 1, 1), false);
    assert!(said[0].text.starts_with("You dropped 4 of 6 follow-ups."));
}
