use super::*;
use crate::journal::Journal;
use chrono::TimeZone;
use std::os::unix::fs::PermissionsExt;

const SECRET: &str = "before: add PAYMENTS_WEBHOOK_SECRET to production";
const BACKFILL: &str = "after: run `bin/rails orders:backfill` once";

fn at(minute: i64) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap() + Duration::minutes(minute)
}

fn file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("deploy-steps.json")
}

fn store(dir: &tempfile::TempDir) -> DeploySteps {
    DeploySteps::load(file(dir))
}

fn pull(n: u64) -> Key {
    Key::Pull {
        url: format!("https://github.com/acme/app/pull/{n}"),
    }
}

fn url(n: u64) -> String {
    format!("https://github.com/acme/app/pull/{n}")
}

fn session(name: &str) -> Origin {
    Origin::Session {
        machine: "m1".into(),
        name: name.into(),
    }
}

fn agent() -> Origin {
    session("a")
}

fn session_key(branch: &str) -> Key {
    Key::Session {
        machine: "m1".into(),
        path: "/r/app".into(),
        branch: branch.into(),
    }
}

fn work() -> Work {
    Work {
        ticket: "ENG-12".into(),
        title: "Take payments".into(),
        repo: "acme/app".into(),
        branch: "eng-12-payments".into(),
        on_default: false,
    }
}

fn said(items: &[&str]) -> Vec<Stated> {
    items.iter().map(|item| rules::stated_of(item)).collect()
}

fn state(s: &DeploySteps, key: &Key, items: &[&str], from: &Origin, minute: i64) -> Vec<Step> {
    s.stated(key, &work(), &said(items), from, at(minute))
        .unwrap()
}

fn found(text: &str, when: When, sha: &str) -> Found {
    Found {
        text: text.into(),
        when,
        from: Origin::Commit { sha: sha.into() },
    }
}

fn list(s: &DeploySteps, key: &Key) -> List {
    s.list_of(key).expect("a list")
}

fn id_of(s: &DeploySteps, key: &Key, text: &str) -> String {
    let list = list(s, key);
    let step = list.steps.iter().find(|step| step.text == text);
    step.unwrap_or_else(|| panic!("no {text}")).id.clone()
}

fn shown(list: &List) -> Vec<(&str, When, Status)> {
    list.steps
        .iter()
        .map(|s| (s.text.as_str(), s.when, s.status))
        .collect()
}

const ADD_SECRET: &str = "add PAYMENTS_WEBHOOK_SECRET to production";
const RUN_BACKFILL: &str = "run `bin/rails orders:backfill` once";

#[test]
fn a_restated_step_keeps_its_tick_and_its_drop() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    s.tick(&id_of(&s, &pull(1), RUN_BACKFILL), true, at(1))
        .unwrap();
    s.drop_step(&id_of(&s, &pull(1), ADD_SECRET), at(1))
        .unwrap();
    let before = list(&s, &pull(1));
    std::fs::remove_file(file(&dir)).unwrap();

    assert_eq!(
        state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 2),
        vec![]
    );
    assert_eq!(
        state(&s, &pull(1), &[SECRET, BACKFILL], &session("b"), 3),
        vec![]
    );

    assert_eq!(list(&s, &pull(1)), before);
    assert_eq!(
        shown(&before),
        [
            (ADD_SECRET, When::Before, Status::Dropped),
            (RUN_BACKFILL, When::After, Status::Done),
        ]
    );
    assert!(
        !file(&dir).exists(),
        "nothing changed, so nothing is written"
    );
}

#[test]
fn a_failed_write_is_taken_back_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[SECRET], &agent(), 0);
    let mode = std::fs::metadata(file(&dir)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let blocker = dir.path().join("deploy-steps.tmp");
    std::fs::create_dir(&blocker).unwrap();
    let failed = s.stated(&pull(1), &work(), &said(&[BACKFILL]), &agent(), at(1));
    let Err(Error::Unsaved(why)) = failed else {
        panic!("{failed:?}");
    };
    assert!(why.starts_with("cannot save "), "{why}");
    assert_eq!(
        shown(&list(&s, &pull(1))),
        [(ADD_SECRET, When::Before, Status::Open)]
    );
    let trouble = s.trouble().expect("the failed save is said");
    let saved_to = format!(
        "Deploy steps could not be saved to {}: ",
        file(&dir).display()
    );
    assert!(trouble.starts_with(&saved_to), "{trouble}");
    assert!(
        trouble.ends_with(". Yardbell tries again with the next change."),
        "{trouble}"
    );
    assert_eq!(store(&dir).lists().len(), 1);

    std::fs::remove_dir(&blocker).unwrap();
    state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 2);
    assert_eq!(s.trouble(), None);
    assert_eq!(list(&store(&dir), &pull(1)).steps.len(), 2);
}

#[test]
fn an_unreadable_file_is_set_aside_and_said() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(file(&dir), "not json").unwrap();
    let s = store(&dir);
    let aside = dir.path().join("deploy-steps.json.bad");
    assert!(s.lists().is_empty());
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "not json");
    let said = format!(
        "It could not be read, so it was moved to {}. The lists start empty until it is fixed \
and moved back.",
        aside.display()
    );
    assert_eq!(s.trouble().as_deref(), Some(said.as_str()));
    state(&s, &pull(1), &[SECRET], &agent(), 0);
    assert_eq!(
        s.trouble().as_deref(),
        Some(said.as_str()),
        "a read trouble stays"
    );

    std::fs::write(file(&dir), "still not json").unwrap();
    let again = store(&dir);
    assert!(again.lists().is_empty());
    let stamped: Vec<PathBuf> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("deploy-steps.json.bad."))
        .collect();
    assert_eq!(stamped.len(), 1, "{stamped:?}");
    assert_eq!(
        std::fs::read_to_string(&stamped[0]).unwrap(),
        "still not json"
    );
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "not json");
    assert!(again
        .trouble()
        .unwrap()
        .contains(&stamped[0].display().to_string()));
}

#[test]
fn a_file_that_cannot_be_read_stops_every_change() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(file(&dir)).unwrap();
    let s = store(&dir);
    let trouble = s.trouble().expect("said");
    let unread = format!("{} cannot be read: ", file(&dir).display());
    assert!(trouble.starts_with(&unread), "{trouble}");
    assert!(
        trouble.ends_with(". Nothing is saved to it until it can be."),
        "{trouble}"
    );
    let added = s.add(&pull(1), &work(), RUN_BACKFILL, None, &Origin::You, at(0));
    assert!(matches!(added, Err(Error::Unsaved(_))), "{added:?}");
    assert!(s.lists().is_empty());
    assert!(file(&dir).is_dir());
    assert_eq!(
        s.take_alerts(at(1)),
        Ok(vec![]),
        "a round that changes nothing works"
    );
}

#[test]
fn lists_outlive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    state(&store(&dir), &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    let again = store(&dir);
    assert_eq!(
        shown(&list(&again, &pull(1))),
        [
            (ADD_SECRET, When::Before, Status::Open),
            (RUN_BACKFILL, When::After, Status::Open),
        ]
    );
    assert_eq!(again.trouble(), None);
}

#[test]
fn text_is_clipped_and_its_values_are_taken_out() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let long = format!("tell support {}", "about it ".repeat(100));
    let new = state(
        &s,
        &pull(1),
        &["before: add PAYMENTS_TOKEN=abc123def to production", &long],
        &agent(),
        0,
    );
    assert_eq!(new[0].text, "add PAYMENTS_TOKEN to production");
    assert!(new[0].masked);
    assert_eq!(new[0].acts_on, "env:PAYMENTS_TOKEN");
    assert!(!new[1].masked);
    assert!(new[1].text.ends_with('…'), "{}", new[1].text);
    assert!(new[1].text.chars().count() < long.chars().count());
    let backfill = s
        .add(&pull(1), &work(), RUN_BACKFILL, None, &Origin::You, at(1))
        .unwrap();
    assert_eq!(backfill.command, "bin/rails orders:backfill");
    assert_eq!(backfill.acts_on, "task:orders:backfill");
    assert_eq!(
        s.add(&pull(1), &work(), "  ", None, &Origin::You, at(2)),
        Err(Error::Refused("Write the step first".into()))
    );
}

#[test]
fn one_step_said_another_way_is_one_step_within_its_list() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    state(
        &s,
        &pull(1),
        &["after: rake orders:backfill"],
        &session("b"),
        1,
    );
    assert_eq!(list(&s, &pull(1)).steps.len(), 1);
    state(
        &s,
        &pull(2),
        &["after: rake orders:backfill"],
        &session("b"),
        2,
    );
    assert_eq!(
        list(&s, &pull(2)).steps.len(),
        1,
        "another list is another list"
    );
}

#[test]
fn adding_uses_the_list_whose_session_has_not_ended() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let key = session_key("main");
    state(&s, &key, &[SECRET], &agent(), 0);
    let first = list(&s, &key).id;
    s.session_ended(&key, at(1)).unwrap();
    state(&s, &key, &[BACKFILL], &agent(), 2);
    let lists = s.lists();
    assert_eq!(lists.len(), 2);
    let second = list(&s, &key);
    assert_ne!(second.id, first);
    assert_eq!(shown(&second), [(RUN_BACKFILL, When::After, Status::Open)]);
    s.session_ended(&key, at(3)).unwrap();
    assert_eq!(list(&s, &key).id, second.id, "the newest when none is live");
}

#[test]
fn an_add_by_list_id_joins_that_list_even_when_its_session_ended() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::start(dir.path().join("activity"), Box::new(Vec::new));
    let s = store(&dir).with_journal(journal.clone());
    let key = session_key("main");
    let main = Work {
        on_default: true,
        ..work()
    };
    s.stated(&key, &main, &said(&[SECRET]), &agent(), at(0))
        .unwrap();
    s.session_ended(&key, at(1)).unwrap();
    let due = list(&s, &key);
    assert_eq!(due.stage(), Stage::Due);

    let step = s
        .add_to(&due.id, RUN_BACKFILL, None, &Origin::You, at(2))
        .unwrap();
    let lists = s.lists();
    assert_eq!(lists.len(), 1, "no new list: {lists:?}");
    let joined = &lists[0];
    assert_eq!(
        (joined.id.as_str(), joined.stage(), joined.work.clone()),
        (due.id.as_str(), Stage::Due, main)
    );
    assert_eq!(joined.session_ended, due.session_ended);
    assert_eq!(
        shown(joined),
        [
            (ADD_SECRET, When::Before, Status::Open),
            (RUN_BACKFILL, When::After, Status::Open)
        ]
    );
    assert_eq!(joined.steps[1].id, step.id);
    assert_eq!(step.from, Origin::You);
    let said = lines(&journal);
    let added = (
        "deploy_step.added".to_string(),
        "Added a deploy step".to_string(),
        RUN_BACKFILL.to_string(),
    );
    assert_eq!(said.last(), Some(&added), "{said:?}");
    let due_lines = said.iter().filter(|l| l.0 == "deploy_steps.due").count();
    assert_eq!(due_lines, 1, "{said:?}");

    assert_eq!(
        s.add_to("zzzz9999", RUN_BACKFILL, None, &Origin::You, at(3)),
        Err(Error::Missing(
            "This list of deploy steps is not there any more".into()
        ))
    );
    assert_eq!(
        s.add_to(&due.id, "  ", None, &Origin::You, at(3)),
        Err(Error::Refused("Write the step first".into()))
    );
}

#[test]
fn a_stated_suggestion_becomes_open_with_the_new_text_and_origin() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let commit = found(
        "After deploy, run `rake orders:backfill` once.",
        When::After,
        "4f1c2d9",
    );
    s.suggested(&pull(1), &work(), &[commit], "aaa", at(0))
        .unwrap();
    let new = state(
        &s,
        &pull(1),
        &["before: Run `bin/rails orders:backfill`"],
        &agent(),
        1,
    );
    assert_eq!(new.len(), 1);
    let step = &list(&s, &pull(1)).steps[0];
    assert_eq!(step.text, "Run `bin/rails orders:backfill`");
    assert_eq!(step.from, agent());
    assert_eq!((step.status, step.when), (Status::Open, When::Before));
}

#[test]
fn the_newest_statement_sets_before_or_after_and_a_new_step_gets_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(
        &s,
        &pull(1),
        &["add PAYMENTS_WEBHOOK_SECRET to production", "tell support"],
        &agent(),
        0,
    );
    assert_eq!(
        shown(&list(&s, &pull(1))),
        [
            (ADD_SECRET, When::Before, Status::Open),
            ("tell support", When::After, Status::Open),
        ]
    );
    state(
        &s,
        &pull(1),
        &[
            "after: add PAYMENTS_WEBHOOK_SECRET to production",
            "tell support",
        ],
        &session("b"),
        1,
    );
    assert_eq!(list(&s, &pull(1)).steps[0].when, When::After);
    state(
        &s,
        &pull(1),
        &["tell support before the deploy"],
        &session("b"),
        2,
    );
    assert_eq!(
        list(&s, &pull(1)).steps[1].when,
        When::After,
        "a different step"
    );
}

#[test]
fn a_step_left_out_turns_back_into_a_suggestion() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(
        &s,
        &pull(1),
        &[SECRET, BACKFILL, "after: tell support"],
        &agent(),
        0,
    );
    let open = s.keep(&id_of(&s, &pull(1), "tell support"), at(1)).unwrap();
    assert!(!open.kept, "only a suggestion is kept");
    state(&s, &pull(1), &["after: ping the team"], &session("b"), 1);
    state(&s, &pull(1), &[BACKFILL], &agent(), 2);
    let steps = list(&s, &pull(1)).steps;
    let marks: Vec<(&str, Status, bool)> = steps
        .iter()
        .map(|s| (s.text.as_str(), s.status, s.unlisted))
        .collect();
    assert_eq!(
        marks,
        [
            (ADD_SECRET, Status::Suggested, true),
            (RUN_BACKFILL, Status::Open, false),
            ("tell support", Status::Suggested, true),
            ("ping the team", Status::Open, false),
        ]
    );
    assert!(
        !s.holds_merge(&url(1)),
        "a step no longer listed holds nothing"
    );

    s.keep(&id_of(&s, &pull(1), "tell support"), at(3)).unwrap();
    state(&s, &pull(1), &[], &agent(), 4);
    let steps = list(&s, &pull(1)).steps;
    let marks: Vec<(&str, Status)> = steps.iter().map(|s| (s.text.as_str(), s.status)).collect();
    assert_eq!(
        marks,
        [
            (ADD_SECRET, Status::Suggested),
            (RUN_BACKFILL, Status::Suggested),
            ("tell support", Status::Open),
            ("ping the team", Status::Open),
        ],
        "none leaves out all of its own, never a kept one"
    );
    state(&s, &pull(1), &[SECRET], &agent(), 5);
    let back = &list(&s, &pull(1)).steps[0];
    assert_eq!((back.status, back.unlisted), (Status::Open, false));
}

#[test]
fn suggestions_of_another_head_go_and_a_dropped_one_stays_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let reindex = found(
        "After deploy, run `rake orders:reindex`.",
        When::After,
        "1111111",
    );
    let backfill = found(
        "After deploy, run `rake orders:backfill`.",
        When::After,
        "1111111",
    );
    let key = Origin::Change {
        file: "app/models/order.rb".into(),
        line: 3,
    };
    let env = Found {
        text: "Set MAIL_HOST in production".into(),
        when: When::Before,
        from: key,
    };
    let new = s
        .suggested(
            &pull(1),
            &work(),
            &[reindex.clone(), backfill.clone(), env.clone()],
            "aaa",
            at(0),
        )
        .unwrap();
    assert_eq!(new.len(), 3);
    assert!(new
        .iter()
        .all(|s| s.status == Status::Suggested && s.head == "aaa"));
    s.drop_step(&new[1].id, at(1)).unwrap();
    s.keep(&new[2].id, at(1)).unwrap();
    assert_eq!(
        s.suggested(
            &pull(1),
            &work(),
            std::slice::from_ref(&reindex),
            "aaa",
            at(2)
        ),
        Ok(vec![])
    );

    assert_eq!(
        s.suggested(&pull(1), &work(), &[backfill], "bbb", at(3)),
        Ok(vec![])
    );
    let steps = list(&s, &pull(1)).steps;
    let marks: Vec<(&str, Status)> = steps.iter().map(|s| (s.text.as_str(), s.status)).collect();
    assert_eq!(
        marks,
        [
            ("After deploy, run `rake orders:backfill`.", Status::Dropped),
            ("Set MAIL_HOST in production", Status::Open),
        ]
    );

    let again = s
        .suggested(&pull(1), &work(), &[reindex], "ccc", at(4))
        .unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(
        s.suggested(&pull(1), &work(), &[], "ddd", at(5)).unwrap(),
        vec![]
    );
    assert_eq!(list(&s, &pull(1)).steps.len(), 2);
}

#[test]
fn a_suggestion_that_matches_a_stated_step_folds_into_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    let commit = found(
        "After deploy, run `rake orders:backfill` once.",
        When::After,
        "4f1c2d9",
    );
    assert_eq!(
        s.suggested(&pull(1), &work(), &[commit], "aaa", at(1)),
        Ok(vec![])
    );
    assert_eq!(
        shown(&list(&s, &pull(1))),
        [(RUN_BACKFILL, When::After, Status::Open)]
    );
}

#[test]
fn a_client_adds_a_suggestion_and_you_bring_back_a_dropped_step() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let client = s
        .add(
            &pull(1),
            &work(),
            "tell support",
            None,
            &Origin::Client,
            at(0),
        )
        .unwrap();
    assert_eq!(client.status, Status::Suggested);
    let dropped = s
        .add(
            &pull(1),
            &work(),
            RUN_BACKFILL,
            None,
            &Origin::Dispatch,
            at(0),
        )
        .unwrap();
    assert_eq!((dropped.status, dropped.when), (Status::Open, When::After));
    s.drop_step(&dropped.id, at(1)).unwrap();

    let again = s
        .add(
            &pull(1),
            &work(),
            "rake orders:backfill",
            None,
            &Origin::Client,
            at(2),
        )
        .unwrap();
    assert_eq!(
        (again.id.as_str(), again.status),
        (dropped.id.as_str(), Status::Dropped)
    );
    let back = s
        .add(
            &pull(1),
            &work(),
            "rake orders:backfill",
            Some(When::Before),
            &Origin::You,
            at(3),
        )
        .unwrap();
    assert_eq!(
        (back.id.as_str(), back.status),
        (dropped.id.as_str(), Status::Open)
    );
    assert_eq!(back.when, When::Before);
    let worded = s
        .add(
            &pull(1),
            &work(),
            "rotate the key before the deploy",
            None,
            &Origin::You,
            at(4),
        )
        .unwrap();
    assert_eq!(worded.when, When::Before);
}

#[test]
fn ticking_keeping_dropping_and_undoing_say_when() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let new = state(&s, &pull(1), &[SECRET], &agent(), 0);
    let id = &new[0].id;
    let ticked = s.tick(id, true, at(1)).unwrap();
    assert_eq!(
        (ticked.status, ticked.ticked.as_str()),
        (Status::Done, at(1).to_rfc3339().as_str())
    );
    let unticked = s.tick(id, false, at(2)).unwrap();
    assert_eq!(
        (unticked.status, unticked.ticked.as_str()),
        (Status::Open, "")
    );
    let dropped = s.drop_step(id, at(3)).unwrap();
    assert_eq!(
        (dropped.status, dropped.was),
        (Status::Dropped, Some(Status::Open))
    );
    assert!(matches!(s.tick(id, true, at(4)), Err(Error::Refused(_))));
    let back = s.undo_drop(id, at(5)).unwrap();
    assert_eq!(
        (back.status, back.changed.as_str()),
        (Status::Open, at(5).to_rfc3339().as_str())
    );
    assert_eq!(
        s.tick("zzzz9999", true, at(6)),
        Err(Error::Missing(
            "This deploy step is not there any more".into()
        ))
    );
    let (found, step) = s.find(id).unwrap();
    assert_eq!((found.key, step.id), (pull(1), id.clone()));
}

#[test]
fn the_stage_of_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let working = session_key("eng-12-payments");
    let main = session_key("main");
    state(&s, &working, &[SECRET], &agent(), 0);
    s.stated(
        &main,
        &Work {
            on_default: true,
            ..work()
        },
        &said(&[BACKFILL]),
        &agent(),
        at(0),
    )
    .unwrap();
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    state(&s, &pull(2), &[BACKFILL], &agent(), 0);
    state(&s, &pull(3), &[BACKFILL], &agent(), 0);
    assert_eq!(list(&s, &working).stage(), Stage::Working);
    assert_eq!(list(&s, &main).stage(), Stage::Working);
    assert_eq!(list(&s, &pull(1)).stage(), Stage::Waiting);
    s.session_ended(&working, at(1)).unwrap();
    s.session_ended(&main, at(1)).unwrap();
    s.merged(&url(2), "", at(1)).unwrap();
    s.closed(&url(3), at(1)).unwrap();
    assert_eq!(list(&s, &working).stage(), Stage::Waiting);
    assert_eq!(list(&s, &main).stage(), Stage::Due);
    assert_eq!(list(&s, &pull(2)).stage(), Stage::Due);
    assert_eq!(list(&s, &pull(3)).stage(), Stage::SetAside);
    let words: Vec<&str> = [Stage::Working, Stage::Waiting, Stage::Due, Stage::SetAside]
        .iter()
        .map(|s| s.words())
        .collect();
    assert_eq!(
        words,
        ["working", "waiting for the merge", "due", "set aside"]
    );
    assert!(list(&s, &pull(2)).is_due());
    let due: Vec<Key> = s.due().into_iter().map(|l| l.key).collect();
    assert_eq!(due, [main, pull(2)]);
}

#[test]
fn a_step_before_the_deploy_holds_the_merge() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    assert!(!s.holds_merge(&url(1)));
    state(&s, &pull(1), &[BACKFILL, SECRET], &agent(), 1);
    assert!(s.holds_merge("https://GitHub.com/Acme/App/pull/1"));
    s.tick(&id_of(&s, &pull(1), ADD_SECRET), true, at(2))
        .unwrap();
    assert!(!s.holds_merge(&url(1)));

    let env = Found {
        text: "Set MAIL_HOST in production".into(),
        when: When::Before,
        from: Origin::Change {
            file: "config/mail.rb".into(),
            line: 2,
        },
    };
    let new = s
        .suggested(&pull(1), &work(), &[env], "aaa", at(3))
        .unwrap();
    assert!(
        s.holds_merge(&url(1)),
        "a suggestion before the deploy holds it"
    );
    s.drop_step(&new[0].id, at(4)).unwrap();
    assert!(!s.holds_merge(&url(1)));
    assert!(!s.holds_merge(&url(9)));
}

#[test]
fn due_comes_from_the_merged_state_and_alerts_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    state(&s, &pull(2), &["after: tell support"], &agent(), 0);
    s.drop_step(&id_of(&s, &pull(2), "tell support"), at(0))
        .unwrap();
    assert_eq!(s.take_alerts(at(1)), Ok(vec![]));
    s.merged(&url(1), &at(2).to_rfc3339(), at(3)).unwrap();
    s.merged(&url(1), &at(5).to_rfc3339(), at(5)).unwrap();
    s.merged(&url(2), "", at(4)).unwrap();
    assert_eq!(
        list(&s, &pull(1)).merged,
        at(2).to_rfc3339(),
        "stamped once"
    );
    assert_eq!(list(&s, &pull(2)).merged, at(4).to_rfc3339());

    let told = s.take_alerts(at(6)).unwrap();
    assert_eq!(told.len(), 1, "a due list with nothing open is not told");
    assert_eq!(told[0].key, pull(1));
    assert_eq!(told[0].counts(), (2, 1));
    assert_eq!(told[0].done_of(), (0, 2));
    assert_eq!(list(&s, &pull(2)).alerted, at(6).to_rfc3339());
    assert_eq!(s.take_alerts(at(7)), Ok(vec![]));

    let later = state(
        &s,
        &pull(1),
        &[SECRET, BACKFILL, "after: tell support"],
        &agent(),
        8,
    );
    assert_eq!(later.len(), 1);
    assert!(list(&s, &pull(1)).is_due());
    assert_eq!(
        s.take_alerts(at(9)),
        Ok(vec![]),
        "no new alert for a later step"
    );
}

#[test]
fn closed_leaves_a_merged_list_alone_and_reopened_restores_only_a_set_aside_list() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    state(&s, &pull(2), &[BACKFILL], &agent(), 0);
    s.merged(&url(1), "", at(1)).unwrap();
    s.closed(&url(1), at(2)).unwrap();
    assert_eq!(list(&s, &pull(1)).closed, "");
    s.reopened(&url(1), at(2)).unwrap();
    assert_eq!(list(&s, &pull(1)).stage(), Stage::Due);

    s.closed(&url(2), at(3)).unwrap();
    assert_eq!(list(&s, &pull(2)).stage(), Stage::SetAside);
    s.closed(&url(2), at(4)).unwrap();
    assert_eq!(list(&s, &pull(2)).closed, at(3).to_rfc3339());
    s.reopened(&url(2), at(5)).unwrap();
    assert_eq!(list(&s, &pull(2)).stage(), Stage::Waiting);
}

#[test]
fn a_live_alert_is_taken_once_while_a_step_before_the_deploy_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    s.merged(&url(1), "", at(1)).unwrap();
    assert_eq!(s.take_live_alert(&url(1), "v1.4.0", at(2)), Ok(None));
    state(&s, &pull(1), &[BACKFILL, SECRET], &agent(), 3);
    assert_eq!(s.take_live_alert(&url(1), "", at(4)), Ok(None));
    let told = s.take_live_alert(&url(1), "v1.4.0", at(4)).unwrap();
    assert_eq!(told.map(|l| l.live_alerted), Some(at(4).to_rfc3339()));
    assert_eq!(s.take_live_alert(&url(1), "v1.4.1", at(5)), Ok(None));
    assert_eq!(s.take_live_alert(&url(9), "v1.4.0", at(5)), Ok(None));
}

#[test]
fn prune_drops_old_done_steps_and_old_set_aside_lists() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(
        &s,
        &pull(1),
        &[SECRET, BACKFILL, "after: tell support"],
        &agent(),
        0,
    );
    s.tick(&id_of(&s, &pull(1), RUN_BACKFILL), true, at(1))
        .unwrap();
    s.drop_step(&id_of(&s, &pull(1), "tell support"), at(1))
        .unwrap();
    s.merged(&url(1), "", at(1)).unwrap();
    state(&s, &pull(2), &[BACKFILL], &agent(), 0);
    s.closed(&url(2), at(1)).unwrap();
    state(&s, &pull(3), &[BACKFILL], &agent(), 0);

    s.prune(at(1) + Duration::days(KEEP_DAYS - 1)).unwrap();
    assert_eq!(s.lists().len(), 3);
    s.prune(at(1) + Duration::days(KEEP_DAYS)).unwrap();
    let keys: Vec<Key> = s.lists().into_iter().map(|l| l.key).collect();
    assert_eq!(keys, [pull(1), pull(3)]);
    assert_eq!(
        shown(&list(&s, &pull(1))),
        [(ADD_SECRET, When::Before, Status::Open)],
        "an open step on a due list never goes by itself"
    );
}

#[test]
fn a_session_list_joins_its_pull_request() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let key = session_key("eng-12-payments");
    state(&s, &key, &[SECRET, BACKFILL], &agent(), 0);
    s.tick(&id_of(&s, &key, ADD_SECRET), true, at(1)).unwrap();
    state(
        &s,
        &pull(1),
        &["after: rake orders:backfill", "after: tell support"],
        &session("b"),
        1,
    );
    let id = list(&s, &key).id;
    let pulled = Work {
        title: "Take payments with the new provider".into(),
        ..Work::default()
    };
    s.joined(&key, &pull(1), &pulled, at(2)).unwrap();
    assert_eq!(s.list_of(&key), None);
    let joined = list(&s, &pull(1));
    assert_ne!(joined.id, id);
    assert_eq!(
        shown(&joined),
        [
            ("rake orders:backfill", When::After, Status::Open),
            ("tell support", When::After, Status::Open),
            (ADD_SECRET, When::Before, Status::Done),
        ]
    );
    assert_eq!(joined.work.title, "Take payments with the new provider");
    assert_eq!(joined.work.ticket, "ENG-12");

    let other = session_key("eng-12-more");
    state(&s, &other, &[BACKFILL], &agent(), 3);
    let id = list(&s, &other).id;
    s.joined(&other, &pull(2), &work(), at(4)).unwrap();
    assert_eq!(
        list(&s, &pull(2)).id,
        id,
        "a list joins as itself when it is the first"
    );
    assert_eq!(s.joined(&other, &pull(3), &work(), at(5)), Ok(()));
    assert_eq!(s.list_of(&pull(3)), None);
}

#[test]
fn a_ticket_list_joins_one_pull_request_only() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let ticket = Key::Ticket {
        id: "ENG-12".into(),
    };
    s.add(&ticket, &work(), RUN_BACKFILL, None, &Origin::You, at(0))
        .unwrap();
    s.joined(&ticket, &pull(1), &work(), at(1)).unwrap();
    s.joined(&ticket, &pull(2), &work(), at(2)).unwrap();
    assert_eq!(list(&s, &pull(1)).steps.len(), 1);
    assert_eq!(s.list_of(&pull(2)), None);
    s.add(&pull(2), &work(), "tell support", None, &Origin::You, at(3))
        .unwrap();
    assert_eq!(
        list(&s, &pull(2)).steps.len(),
        1,
        "the ticket never joins two lists"
    );
}

#[test]
fn a_set_aside_list_joins_a_new_pull_request_and_a_merged_one_stays() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[BACKFILL], &agent(), 0);
    s.closed(&url(1), at(1)).unwrap();
    s.joined(&pull(1), &pull(2), &work(), at(2)).unwrap();
    let moved = list(&s, &pull(2));
    assert_eq!((moved.closed.as_str(), moved.stage()), ("", Stage::Waiting));

    state(&s, &pull(3), &[SECRET], &agent(), 3);
    s.merged(&url(3), "", at(4)).unwrap();
    s.joined(&pull(3), &pull(4), &work(), at(5)).unwrap();
    assert!(list(&s, &pull(3)).is_due());
    assert_eq!(s.list_of(&pull(4)), None);
}

#[test]
fn a_session_list_joins_its_pull_request_after_the_session_ended() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let key = session_key("eng-12-payments");
    state(&s, &key, &[SECRET], &agent(), 0);
    s.session_ended(&key, at(1)).unwrap();
    state(&s, &key, &[BACKFILL], &session("b"), 2);
    s.session_ended(&key, at(3)).unwrap();
    s.joined(&key, &pull(1), &work(), at(4)).unwrap();
    assert_eq!(s.list_of(&key), None);
    let joined = list(&s, &pull(1));
    assert_eq!(
        shown(&joined),
        [
            (ADD_SECRET, When::Before, Status::Open),
            (RUN_BACKFILL, When::After, Status::Open),
        ]
    );
    assert_eq!(
        (joined.session_ended.as_str(), joined.stage()),
        ("", Stage::Waiting)
    );
    s.merged(&url(1), "", at(5)).unwrap();
    let due = list(&s, &pull(1));
    assert_eq!((due.stage(), due.counts()), (Stage::Due, (2, 1)));

    let main = session_key("main");
    let on_main = Work {
        on_default: true,
        ..work()
    };
    s.stated(&main, &on_main, &said(&[SECRET]), &agent(), at(6))
        .unwrap();
    s.session_ended(&main, at(7)).unwrap();
    s.joined(&main, &pull(2), &work(), at(8)).unwrap();
    assert_eq!(s.list_of(&pull(2)), None, "a due list stays due");
    assert!(list(&s, &main).is_due());
}

#[test]
fn a_set_aside_list_hands_over_only_its_open_steps() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::start(dir.path().join("activity"), Box::new(Vec::new));
    let s = store(&dir).with_journal(journal.clone());
    state(
        &s,
        &pull(1),
        &[SECRET, BACKFILL, "after: tell support"],
        &agent(),
        0,
    );
    let open = id_of(&s, &pull(1), ADD_SECRET);
    s.tick(&id_of(&s, &pull(1), RUN_BACKFILL), true, at(1))
        .unwrap();
    s.drop_step(&id_of(&s, &pull(1), "tell support"), at(1))
        .unwrap();
    s.closed(&url(1), at(2)).unwrap();
    lines(&journal);
    s.joined(&pull(1), &pull(2), &work(), at(3)).unwrap();

    let set_aside = list(&s, &pull(1));
    assert_eq!(set_aside.stage(), Stage::SetAside);
    assert_eq!(
        shown(&set_aside),
        [
            (RUN_BACKFILL, When::After, Status::Done),
            ("tell support", When::After, Status::Dropped),
        ]
    );
    let taken = list(&s, &pull(2));
    assert_ne!(taken.id, set_aside.id);
    assert_eq!(shown(&taken), [(ADD_SECRET, When::Before, Status::Open)]);
    assert_eq!(taken.steps[0].id, open);
    let said: Vec<String> = lines(&journal).into_iter().map(|l| l.0).collect();
    assert!(
        !said.iter().any(|what| what == "deploy_steps.restored"),
        "{said:?}"
    );
}

#[test]
fn a_step_settled_on_another_list_never_replaces_an_open_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    s.drop_step(&id_of(&s, &pull(1), ADD_SECRET), at(1))
        .unwrap();
    s.tick(&id_of(&s, &pull(1), RUN_BACKFILL), true, at(1))
        .unwrap();
    s.closed(&url(1), at(2)).unwrap();
    state(
        &s,
        &pull(2),
        &[SECRET, "after: run `rake orders:backfill` once"],
        &session("b"),
        3,
    );
    let before = list(&s, &pull(2));
    s.joined(&pull(1), &pull(2), &work(), at(4)).unwrap();
    assert_eq!(list(&s, &pull(2)).steps, before.steps);
    assert_eq!(list(&s, &pull(1)).steps.len(), 2);

    let key = session_key("eng-12-payments");
    state(&s, &key, &[SECRET], &agent(), 5);
    s.tick(&id_of(&s, &key, ADD_SECRET), true, at(6)).unwrap();
    state(&s, &pull(3), &[SECRET], &session("b"), 6);
    let open = id_of(&s, &pull(3), ADD_SECRET);
    s.joined(&key, &pull(3), &work(), at(7)).unwrap();
    assert_eq!(
        shown(&list(&s, &pull(3))),
        [(ADD_SECRET, When::Before, Status::Open)]
    );
    let ticked = s.tick(&open, true, at(8)).unwrap();
    assert_eq!(ticked.status, Status::Done);
}

fn lines(journal: &Journal) -> Vec<(String, String, String)> {
    journal.flush();
    journal
        .since(at(0) - Duration::days(1))
        .into_iter()
        .map(|e| (e.what, e.text, e.outside))
        .collect()
}

#[test]
fn the_journal_hears_each_change() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::start(dir.path().join("activity"), Box::new(Vec::new));
    let s = store(&dir).with_journal(journal.clone());
    state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    s.tick(&id_of(&s, &pull(1), RUN_BACKFILL), true, at(1))
        .unwrap();
    s.merged(&url(1), "", at(2)).unwrap();
    s.take_alerts(at(3)).unwrap();
    state(&s, &pull(2), &["after: tell support"], &agent(), 4);
    s.closed(&url(2), at(5)).unwrap();
    s.reopened(&url(2), at(6)).unwrap();
    let line = |what: &str, text: &str, outside: &str| {
        (what.to_string(), text.to_string(), outside.to_string())
    };
    assert_eq!(
        lines(&journal),
        [
            line("deploy_step.added", "Added a deploy step", ADD_SECRET),
            line("deploy_step.added", "Added a deploy step", RUN_BACKFILL),
            line(
                "deploy_step.ticked",
                "Ticked a deploy step as done",
                RUN_BACKFILL
            ),
            line(
                "deploy_steps.due",
                "Deploy steps are due for pull request #1 in acme/app",
                ""
            ),
            line("deploy_step.added", "Added a deploy step", "tell support"),
            line(
                "deploy_steps.restored",
                "Deploy steps are back for pull request #2 in acme/app",
                ""
            ),
        ]
    );
}

#[test]
fn a_failed_change_says_nothing_in_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::start(dir.path().join("activity"), Box::new(Vec::new));
    let s = store(&dir).with_journal(journal.clone());
    std::fs::create_dir(dir.path().join("deploy-steps.tmp")).unwrap();
    assert!(s
        .add(&pull(1), &work(), RUN_BACKFILL, None, &Origin::You, at(0))
        .is_err());
    assert_eq!(lines(&journal), vec![]);
}

fn texts(list: &List) -> Vec<&str> {
    list.steps.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn an_edit_rewords_a_step_and_keeps_its_status() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let new = state(&s, &pull(1), &[SECRET, BACKFILL], &agent(), 0);
    let id = new[0].id.clone();

    let edited = s
        .edit(&id, "run `bin/rails payments:backfill` once", None, at(1))
        .unwrap();
    assert_eq!(edited.id, id);
    assert_eq!(edited.text, "run `bin/rails payments:backfill` once");
    assert_eq!(edited.command, "bin/rails payments:backfill");
    assert_eq!(edited.acts_on, "task:payments:backfill");
    assert_eq!((edited.when, edited.status), (When::After, Status::Open));
    assert_eq!(edited.changed, at(1).to_rfc3339());
    assert!(!edited.masked);

    let moved = s
        .edit(&id, &edited.text, Some(When::Before), at(2))
        .unwrap();
    assert_eq!(moved.when, When::Before);
    let same = s.edit(&id, &moved.text, Some(When::Before), at(3)).unwrap();
    assert_eq!(same, moved, "an edit that changes nothing is no change");

    let secret = s
        .edit(
            &id,
            "add PAYMENTS_TOKEN=abc123def to production",
            None,
            at(4),
        )
        .unwrap();
    assert_eq!(secret.text, "add PAYMENTS_TOKEN to production");
    assert!(secret.masked);
    assert_eq!(secret.when, When::Before, "an ENV value goes first");
    let kept = s.edit(&id, &secret.text, Some(When::After), at(5)).unwrap();
    assert_eq!(kept.when, When::After);
    assert!(kept.masked, "a value taken out before stays taken out");

    assert_eq!(
        s.edit(&id, "  ", None, at(6)),
        Err(Error::Refused("Write the step first".into()))
    );
    assert_eq!(
        s.edit(&id, "rake orders:backfill", None, at(6)),
        Err(Error::Refused("This list has that step already".into()))
    );
    assert_eq!(
        s.edit("zzzz9999", "tell support", None, at(6)),
        Err(Error::Missing(
            "This deploy step is not there any more".into()
        ))
    );

    let client = s
        .add(
            &pull(1),
            &work(),
            "tell support",
            None,
            &Origin::Client,
            at(7),
        )
        .unwrap();
    let reworded = s
        .edit(&client.id, "tell support in the morning", None, at(8))
        .unwrap();
    assert_eq!(reworded.status, Status::Suggested);

    s.drop_step(&client.id, at(9)).unwrap();
    assert_eq!(
        s.edit(&client.id, "tell support at noon", None, at(10)),
        Err(Error::Refused(
            "This deploy step was dropped. Bring it back before you change it.".into()
        ))
    );
    assert_eq!(
        texts(&list(&store(&dir), &pull(1))),
        [
            "add PAYMENTS_TOKEN to production",
            RUN_BACKFILL,
            "tell support in the morning"
        ]
    );
}

const TELL_SUPPORT: &str = "after: tell support the new prices are out";

#[test]
fn an_edit_outlasts_the_agent_listing_its_steps_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let new = state(&s, &pull(1), &[TELL_SUPPORT, BACKFILL], &agent(), 0);
    s.edit(&new[0].id, "post the new prices in #support", None, at(1))
        .unwrap();
    s.edit(&new[1].id, RUN_BACKFILL, Some(When::Before), at(1))
        .unwrap();

    let again = state(&s, &pull(1), &[TELL_SUPPORT, BACKFILL], &agent(), 2);
    assert!(again.is_empty(), "nothing is added again");
    assert_eq!(
        shown(&list(&s, &pull(1))),
        [
            ("post the new prices in #support", When::After, Status::Open),
            (RUN_BACKFILL, When::Before, Status::Open),
        ]
    );
    assert!(list(&s, &pull(1)).steps.iter().all(|s| !s.unlisted));

    state(&s, &pull(1), &[BACKFILL], &agent(), 3);
    assert_eq!(
        shown(&list(&store(&dir), &pull(1))),
        [
            ("post the new prices in #support", When::After, Status::Open),
            (RUN_BACKFILL, When::Before, Status::Open),
        ],
        "a step you changed is yours, so the agent leaving it out does not set it aside"
    );
}

#[test]
fn a_changed_step_listed_again_while_deleted_stays_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let new = state(&s, &pull(1), &[TELL_SUPPORT], &agent(), 0);
    let id = &new[0].id;
    s.edit(id, "post the new prices in #support", None, at(1))
        .unwrap();
    s.delete(id, at(2)).unwrap();
    let again = state(&s, &pull(1), &[TELL_SUPPORT], &agent(), 3);

    assert_eq!(again, vec![]);
    assert!(list(&s, &pull(1)).steps.is_empty());
    s.restore(id, at(4)).unwrap();
    assert_eq!(
        texts(&list(&s, &pull(1))),
        ["post the new prices in #support"]
    );
}

#[test]
fn a_stated_suggestion_you_changed_keeps_your_words() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let commit = found(
        "tell support the new prices are out",
        When::After,
        "4f1c2d9",
    );
    let found = s
        .suggested(&pull(1), &work(), &[commit], "aaa", at(0))
        .unwrap();
    s.edit(&found[0].id, "post the new prices in #support", None, at(1))
        .unwrap();

    let new = state(&s, &pull(1), &[TELL_SUPPORT], &agent(), 2);
    assert_eq!(new.len(), 1);
    assert_eq!(
        shown(&list(&s, &pull(1))),
        [("post the new prices in #support", When::After, Status::Open)]
    );
}

#[test]
fn a_deleted_step_comes_back_in_its_place_within_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    state(
        &s,
        &pull(1),
        &[SECRET, BACKFILL, "after: tell support"],
        &agent(),
        0,
    );
    let id = id_of(&s, &pull(1), RUN_BACKFILL);
    s.tick(&id, true, at(1)).unwrap();

    let now = Local::now();
    let left = s.delete(&id, now).unwrap();
    assert_eq!(texts(&left), [ADD_SECRET, "tell support"]);
    assert_eq!(texts(&list(&s, &pull(1))), [ADD_SECRET, "tell support"]);
    assert_eq!(s.find(&id), None);
    assert_eq!(list(&s, &pull(1)).done_of(), (0, 2));

    let s = store(&dir);
    let back = s.restore(&id, now).unwrap();
    assert_eq!((back.id.as_str(), back.status), (id.as_str(), Status::Done));
    assert_eq!(
        texts(&list(&s, &pull(1))),
        [ADD_SECRET, RUN_BACKFILL, "tell support"]
    );
    assert_eq!(s.restore(&id, at(4)), Ok(back), "back already");

    s.delete(&id, at(5)).unwrap();
    s.prune(at(5) + Duration::days(1) - Duration::minutes(1))
        .unwrap();
    assert!(s.restore(&id, at(6)).is_ok(), "kept for a day");
    s.delete(&id, at(7)).unwrap();
    s.prune(at(7) + Duration::days(1)).unwrap();
    assert_eq!(
        s.restore(&id, at(7) + Duration::days(1)),
        Err(Error::Missing(
            "This deploy step is not there any more".into()
        ))
    );
    assert_eq!(
        s.delete(&id, at(8)),
        Err(Error::Missing(
            "This deploy step is not there any more".into()
        ))
    );
}

#[test]
fn a_list_whose_steps_are_all_deleted_holds_nothing_until_one_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let new = state(&s, &pull(1), &[SECRET], &agent(), 0);
    let id = new[0].id.clone();
    s.merged(&url(1), "", at(1)).unwrap();
    s.delete(&id, at(2)).unwrap();

    let empty = list(&s, &pull(1));
    assert!(empty.steps.is_empty());
    assert_eq!((empty.counts(), empty.needs_you()), ((0, 0), false));
    assert!(!s.holds_merge(&url(1)));
    assert_eq!(s.due(), vec![]);
    assert_eq!(s.take_alerts(at(3)), Ok(vec![]));
    assert_eq!(s.take_live_alert(&url(1), "v1.4.0", at(3)), Ok(None));

    s.restore(&id, at(4)).unwrap();
    assert!(s.holds_merge(&url(1)));
    assert_eq!(s.due().len(), 1);

    s.delete(&id, at(5)).unwrap();
    s.prune(at(5) + Duration::days(KEEP_DAYS)).unwrap();
    assert_eq!(s.lists(), vec![], "a list with nothing left goes");
}

#[test]
fn a_step_deleted_before_its_list_joins_a_pull_request_comes_back_there() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(&dir);
    let key = session_key("eng-12-payments");
    let new = state(&s, &key, &[SECRET], &agent(), 0);
    s.delete(&new[0].id, at(1)).unwrap();
    s.joined(&key, &pull(1), &work(), at(2)).unwrap();
    assert_eq!(s.list_of(&key), None);
    s.restore(&new[0].id, at(3)).unwrap();
    assert_eq!(texts(&list(&s, &pull(1))), [ADD_SECRET]);
}

#[test]
fn edits_deletes_and_restores_are_told() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::start(dir.path().join("activity"), Box::new(Vec::new));
    let s = store(&dir).with_journal(journal.clone());
    let new = state(&s, &pull(1), &["after: tell support"], &agent(), 0);
    let id = &new[0].id;
    s.edit(id, "tell support", Some(When::After), at(1))
        .unwrap();
    s.edit(id, "tell support in the morning", None, at(1))
        .unwrap();
    s.edit(id, "tell support in the morning", Some(When::Before), at(1))
        .unwrap();
    s.delete(id, at(2)).unwrap();
    s.restore(id, at(3)).unwrap();
    let line = |what: &str, text: &str, outside: &str| {
        (what.to_string(), text.to_string(), outside.to_string())
    };
    assert_eq!(
        lines(&journal),
        [
            line("deploy_step.added", "Added a deploy step", "tell support"),
            line(
                "deploy_step.edited",
                "Changed a deploy step",
                "tell support in the morning (was: tell support)"
            ),
            line(
                "deploy_step.edited",
                "Changed a deploy step",
                "tell support in the morning"
            ),
            line(
                "deploy_step.deleted",
                "Deleted a deploy step",
                "tell support in the morning"
            ),
            line(
                "deploy_step.restored",
                "Brought back a deleted deploy step",
                "tell support in the morning"
            ),
        ]
    );
}
