use super::*;
use crate::journal::pulls;
use chrono::TimeZone;

fn at(month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, month, day, hour, minute, 0)
        .unwrap()
}

fn log(entries: Vec<Entry>) -> (tempfile::TempDir, Journal) {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::start(dir.path().join("activity"), Box::new(Vec::new));
    entries.into_iter().for_each(|e| journal.record(e));
    journal.flush();
    (dir, journal)
}

fn note(number: u64) -> PullNote {
    let url = format!("https://github.com/acme/demo-app/pull/{number}");
    PullNote::at(&url).unwrap()
}

fn merge(number: u64, at: DateTime<Local>) -> Entry {
    Entry {
        pull: Some(note(number)),
        ..Entry::by(Who::You, "pull.merged", "Merged").at(at)
    }
}

fn live(number: u64, merged: DateTime<Local>, at: DateTime<Local>) -> Entry {
    pulls::live(&note(number), &stamp(merged), "v1.3").at(at)
}

fn numbers(shipped: &Shipped) -> Vec<u64> {
    shipped.pulls.iter().map(|p| p.pull.number).collect()
}

#[test]
fn a_merge_is_put_together_from_all_that_the_log_has_of_it() {
    let pull = PullNote {
        title: "Count refunds".into(),
        ..note(7)
    };
    let truly = stamp(at(12, 10, 8, 59));
    let tap = Entry {
        how: Some(How::OneTap),
        risk: Some(Level::Low),
        ..merge(7, at(12, 10, 9, 0)).commit("5ee0")
    };
    let landed = pulls::landed(&pull, &truly, "c0ffee")
        .outside("Refunds count.")
        .at(at(12, 10, 9, 2));
    let (_dir, journal) = log(vec![
        tap,
        landed,
        live(7, at(12, 10, 8, 59), at(12, 14, 8, 0)),
    ]);
    let shipped = journal.shipped(at(12, 15, 12, 0));
    let whole = Merged {
        pull,
        merged: truly,
        says: "Refunds count.".into(),
        who: Who::You,
        how: Some(How::OneTap),
        risk: Some(Level::Low),
        commit: "5ee0".into(),
        release: "v1.3".into(),
        release_url: "https://github.com/acme/demo-app/releases/tag/v1.3".into(),
    };
    assert_eq!(shipped.pulls, [whole]);
    assert_eq!(shipped.older, None);
}

#[test]
fn the_last_seven_days_come_first_and_a_quiet_week_is_passed_over() {
    let (_dir, journal) = log(vec![
        merge(1, at(11, 20, 9, 0)),
        merge(2, at(12, 11, 23, 59)),
        merge(3, at(12, 12, 0, 0)),
        merge(4, at(12, 18, 9, 0)),
    ]);
    let first = journal.shipped(at(12, 18, 12, 0));
    assert_eq!(numbers(&first), [4, 3]);
    assert_eq!(first.older, Some(stamp(at(12, 12, 0, 0))));

    let second = journal.shipped(at(12, 12, 0, 0));
    assert_eq!(numbers(&second), [2], "none of the first days again");
    assert_eq!(second.older, Some(stamp(at(11, 21, 0, 0))));

    let third = journal.shipped(at(11, 21, 0, 0));
    assert_eq!((numbers(&third), third.older), (vec![1], None));
}

#[test]
fn a_merge_counts_for_the_day_it_happened_and_not_for_when_it_was_found() {
    let found_late = Entry {
        merged: stamp(at(12, 2, 15, 0)),
        ..merge(1, at(12, 17, 9, 0))
    };
    let (_dir, journal) = log(vec![found_late]);
    let now = journal.shipped(at(12, 18, 12, 0));
    assert_eq!(numbers(&now), [] as [u64; 0]);
    let older = journal.shipped(at(12, 3, 0, 0));
    assert_eq!(numbers(&older), [1]);
    assert_eq!(older.pulls[0].merged, stamp(at(12, 2, 15, 0)));
}

#[test]
fn a_release_of_an_old_merge_hides_none_of_the_merges_after_it() {
    let old = at(11, 20, 9, 0);
    let (_dir, journal) = log(vec![
        merge(1, old),
        merge(2, at(12, 3, 9, 0)),
        live(1, old, at(12, 10, 9, 0)),
    ]);
    let first = journal.shipped(at(12, 12, 12, 0));
    assert_eq!(numbers(&first), [] as [u64; 0]);
    assert_eq!(first.older, Some(stamp(at(12, 4, 0, 0))), "the newer one");
    let second = journal.shipped(at(12, 4, 0, 0));
    assert_eq!(numbers(&second), [2]);
    let third = journal.shipped(at(11, 21, 0, 0));
    assert_eq!(third.pulls[0].release, "v1.3", "told three weeks later");
}

#[test]
fn a_long_log_is_read_in_parts_and_never_ends_too_early() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("activity");
    std::fs::create_dir_all(&folder).unwrap();
    let line = |e: &Entry| format!("{}\n", serde_json::to_string(e).unwrap());
    let hay = line(&Entry::by(Who::You, "x", "x").at(at(12, 14, 9, 0)));
    let text = line(&merge(1, at(12, 1, 9, 0))) + &hay.repeat(SCAN);
    std::fs::write(folder.join("2026-12.jsonl"), text).unwrap();
    let journal = Journal::start(folder, Box::new(Vec::new));

    let mut end = at(12, 18, 12, 0);
    let mut seen = Vec::new();
    for _ in 0..5 {
        let shipped = journal.shipped(end);
        seen.extend(numbers(&shipped));
        let Some(older) = shipped.older else { break };
        let next = time(&older).unwrap().with_timezone(&Local);
        assert!(next < end, "{next} is not before {end}");
        end = next;
    }
    assert_eq!(seen, [1]);
}

#[test]
fn the_address_of_a_release_is_the_one_of_its_forge() {
    let of = |url: &str, release: &str| release_url(&PullNote::at(url).unwrap(), release);
    assert_eq!(
        of("https://github.com/acme/demo-app/pull/7", "app/v2 rc"),
        "https://github.com/acme/demo-app/releases/tag/app%2Fv2%20rc"
    );
    assert_eq!(
        of(
            "https://gitlab.example.com/acme/tools/app/-/merge_requests/7",
            "v2"
        ),
        "https://gitlab.example.com/acme/tools/app/-/tags/v2"
    );
    assert_eq!(release_url(&PullNote::default(), "v2"), "");
}
