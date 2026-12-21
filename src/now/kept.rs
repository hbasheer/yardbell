use super::{Card, Kind};
use chrono::{DateTime, Duration, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

const MERGE_MINUTES: i64 = 5;
const KEEP_HOURS: i64 = 24;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    state: String,
    since: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
    // Since when it is missing. A machine that is away takes its cards with it, and they come
    // back as they were.
    #[serde(skip_serializing_if = "String::is_empty")]
    gone: String,
}

type Entries = BTreeMap<String, Entry>;

#[derive(Debug, Default)]
pub struct Sorted {
    pub shown: Vec<Card>,
    pub hidden: Vec<Card>,
}

pub struct Kept {
    file: PathBuf,
    all: Mutex<Entries>,
}

fn when(stamp: &str) -> Option<DateTime<Local>> {
    let read = DateTime::parse_from_rfc3339(stamp).ok()?;
    Some(read.with_timezone(&Local))
}

fn passed(stamp: &str, long: Duration, now: DateTime<Local>) -> bool {
    when(stamp).is_some_and(|at| now - at >= long)
}

impl Kept {
    pub fn load(file: PathBuf) -> Kept {
        let all = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Kept {
            file,
            all: Mutex::new(all),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Entries> {
        self.all.lock().expect("now lock")
    }

    fn save(&self, all: &Entries) -> Result<(), String> {
        let bytes = serde_json::to_vec(all).map_err(|e| e.to_string())?;
        crate::dispatch::write_private(&self.file, &bytes)
            .map_err(|e| format!("cannot save {}: {e}", self.file.display()))
    }

    // `over` names the cards whose wait has ended, so the same question later is a new one.
    pub fn sort(&self, cards: Vec<Card>, over: &[String], now: DateTime<Local>) -> Sorted {
        let mut all = self.lock();
        let before = all.clone();
        let here: HashSet<String> = cards.iter().map(|c| c.id.clone()).collect();
        all.retain(|id, e| {
            let ended = over.contains(id) || passed(&e.gone, Duration::hours(KEEP_HOURS), now);
            here.contains(id) || !ended
        });
        for (id, e) in all.iter_mut() {
            if !here.contains(id) && e.gone.is_empty() {
                e.gone = now.to_rfc3339();
            }
        }
        let mut sorted = Sorted::default();
        for mut card in cards {
            let e = all.entry(card.id.clone()).or_default();
            if e.state != card.state || e.since.is_empty() {
                *e = Entry {
                    state: card.state.clone(),
                    since: now.to_rfc3339(),
                    ..Entry::default()
                };
            }
            e.gone.clear();
            if card.since.is_empty() {
                card.since.clone_from(&e.since);
            }
            let late = passed(&card.since, Duration::minutes(MERGE_MINUTES), now);
            match e.hidden {
                true if card.kind == Kind::Ended => {}
                true => sorted.hidden.push(card),
                false if card.waits_first && !late => {}
                false => sorted.shown.push(card),
            }
        }
        if *all != before {
            if let Err(e) = self.save(&all) {
                tracing::warn!("{e}");
            }
        }
        let place = |c: &Card| (c.kind.group(), when(&c.since).unwrap_or(now));
        sorted.shown.sort_by_key(place);
        sorted.hidden.sort_by_key(place);
        sorted
    }

    pub fn hide(&self, id: &str, state: &str) -> Result<bool, String> {
        let mut all = self.lock();
        let found = all
            .get_mut(id)
            .filter(|e| e.state == state && e.gone.is_empty());
        let Some(e) = found else {
            return Ok(false);
        };
        let was = std::mem::replace(&mut e.hidden, true);
        self.keep(all, id, was).map(|()| true)
    }

    pub fn show(&self, id: &str) -> Result<(), String> {
        let mut all = self.lock();
        let Some(e) = all.get_mut(id) else {
            return Ok(());
        };
        let was = std::mem::take(&mut e.hidden);
        self.keep(all, id, was)
    }

    // What cannot be written down is taken back, so nobody counts on it after a restart.
    fn keep(&self, mut all: MutexGuard<'_, Entries>, id: &str, was: bool) -> Result<(), String> {
        let saved = self.save(&all);
        if saved.is_err() {
            if let Some(e) = all.get_mut(id) {
                e.hidden = was;
            }
        }
        saved
    }
}

#[cfg(test)]
mod tests {
    use super::super::{card, Card, Kind};
    use super::*;
    use chrono::{DateTime, Duration, Local, TimeZone};

    fn at(minute: i64) -> DateTime<Local> {
        let ten = Local.with_ymd_and_hms(2026, 12, 20, 10, 0, 0).unwrap();
        ten + Duration::minutes(minute)
    }

    fn one(kind: Kind, about: &str, state: &str) -> Card {
        card(kind, about, state.into(), String::new(), String::new())
    }

    fn asks(about: &str, state: &str) -> Card {
        one(Kind::Question, about, state)
    }

    struct Rig {
        dir: tempfile::TempDir,
        kept: Kept,
    }

    impl Rig {
        fn new() -> Rig {
            let dir = tempfile::tempdir().unwrap();
            let kept = Kept::load(dir.path().join("now.json"));
            Rig { dir, kept }
        }

        fn file(&self) -> std::path::PathBuf {
            self.dir.path().join("now.json")
        }

        fn sort(&self, cards: Vec<Card>, minute: i64) -> Sorted {
            self.kept.sort(cards, &[], at(minute))
        }

        fn ids(&self, cards: Vec<Card>, minute: i64) -> (Vec<String>, Vec<String>) {
            let sorted = self.sort(cards, minute);
            let of = |cards: Vec<Card>| cards.into_iter().map(|c| c.id).collect();
            (of(sorted.shown), of(sorted.hidden))
        }
    }

    fn only(sorted: Sorted) -> Card {
        assert_eq!((sorted.shown.len(), sorted.hidden.len()), (1, 0));
        sorted.shown.into_iter().next().unwrap()
    }

    #[test]
    fn a_card_keeps_its_age() {
        let r = Rig::new();
        assert_eq!(
            only(r.sort(vec![asks("a", "q1")], 0)).since,
            at(0).to_rfc3339()
        );
        assert_eq!(
            only(r.sort(vec![asks("a", "q1")], 10)).since,
            at(0).to_rfc3339()
        );
        let known = Card {
            since: at(-60).to_rfc3339(),
            ..one(Kind::Step, "c1:s1", "")
        };
        assert_eq!(
            only(r.sort(vec![known], 10)).since,
            at(-60).to_rfc3339(),
            "what its source knows is right"
        );
    }

    #[test]
    fn a_new_question_starts_a_new_wait() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q1")], 0);
        assert_eq!(
            only(r.sort(vec![asks("a", "q2")], 10)).since,
            at(10).to_rfc3339()
        );
    }

    #[test]
    fn the_same_question_after_an_answer_is_a_new_one() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q1")], 0);
        r.kept.hide("question:a", "q1").unwrap();
        r.kept.sort(vec![], &["question:a".into()], at(1));
        assert_eq!(
            only(r.sort(vec![asks("a", "q1")], 5)).since,
            at(5).to_rfc3339()
        );
    }

    #[test]
    fn the_one_that_waits_longest_comes_first_in_its_group() {
        let r = Rig::new();
        let ready = || one(Kind::Ready, "u1", "a1");
        r.sort(vec![ready(), asks("b", "q")], 0);
        let utc = Card {
            since: at(-5).to_utc().to_rfc3339(),
            ..one(Kind::Run, "r1", "")
        };
        let (shown, _) = r.ids(vec![ready(), asks("a", "q"), asks("b", "q"), utc], 10);
        assert_eq!(shown, ["run:r1", "question:b", "question:a", "ready:u1"]);
    }

    #[test]
    fn hidden_until_its_state_changes() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q1"), asks("b", "q1")], 0);
        r.kept.hide("question:a", "q1").unwrap();
        let both = |state| vec![asks("a", state), asks("b", "q1")];
        assert_eq!(
            r.ids(both("q1"), 1),
            (vec!["question:b".into()], vec!["question:a".into()])
        );
        assert_eq!(
            r.ids(both("q2"), 2),
            (vec!["question:b".into(), "question:a".into()], vec![])
        );
    }

    #[test]
    fn a_card_that_changed_cannot_be_hidden_unseen() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q2")], 0);
        assert_eq!(r.kept.hide("question:a", "q1"), Ok(false));
        assert_eq!(r.kept.hide("question:b", "q1"), Ok(false));
        only(r.sort(vec![asks("a", "q2")], 1));
    }

    #[test]
    fn shown_again_when_asked() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q1")], 0);
        r.kept.hide("question:a", "q1").unwrap();
        r.kept.show("question:a").unwrap();
        assert_eq!(
            only(r.sort(vec![asks("a", "q1")], 9)).since,
            at(0).to_rfc3339()
        );
        r.kept.show("question:gone").unwrap();
    }

    #[test]
    fn a_card_that_was_away_for_an_hour_is_still_hidden() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q1")], 0);
        r.kept.hide("question:a", "q1").unwrap();
        for minute in [5, 30, 60] {
            assert_eq!(r.ids(vec![], minute), (vec![], vec![]));
        }
        let sorted = r.sort(vec![asks("a", "q1")], 65);
        assert_eq!((sorted.shown.len(), sorted.hidden.len()), (0, 1));
        assert_eq!(sorted.hidden[0].since, at(0).to_rfc3339());
    }

    #[test]
    fn a_card_gone_for_a_day_is_forgotten() {
        let r = Rig::new();
        let day = 24 * 60;
        r.sort(vec![asks("a", "q1")], 0);
        r.kept.hide("question:a", "q1").unwrap();
        r.sort(vec![asks("a", "q1")], 2 * day);
        r.sort(vec![], 2 * day + 1);
        r.sort(vec![], 3 * day);
        assert_eq!(r.ids(vec![asks("a", "q1")], 3 * day).1.len(), 1);
        r.sort(vec![], 3 * day + 1);
        r.sort(vec![], 4 * day + 1);
        let back = only(r.sort(vec![asks("a", "q1")], 4 * day + 2));
        assert_eq!(back.since, at(4 * day + 2).to_rfc3339());
    }

    #[test]
    fn it_survives_a_restart() {
        let r = Rig::new();
        r.sort(vec![asks("a", "q1"), asks("b", "q1")], 0);
        r.kept.hide("question:a", "q1").unwrap();
        let again = Kept::load(r.file());
        let sorted = again.sort(vec![asks("a", "q1"), asks("b", "q1")], &[], at(5));
        assert_eq!(sorted.hidden[0].id, "question:a");
        assert_eq!(sorted.shown[0].since, at(0).to_rfc3339());

        std::fs::write(r.file(), "not json").unwrap();
        only(Kept::load(r.file()).sort(vec![asks("a", "q1")], &[], at(6)));
    }

    #[test]
    fn it_writes_only_what_is_new() {
        let r = Rig::new();
        let all = || vec![asks("a", "q1")];
        r.sort(all(), 0);
        assert!(r.file().exists());
        std::fs::remove_file(r.file()).unwrap();
        r.sort(all(), 1);
        assert!(!r.file().exists(), "nothing changed");
        r.sort(vec![], 2);
        assert!(r.file().exists(), "it went away");
        std::fs::remove_file(r.file()).unwrap();
        r.sort(vec![], 3);
        assert!(!r.file().exists(), "it is still away");
    }

    #[test]
    fn a_merge_yardbell_may_do_shows_after_five_minutes() {
        let r = Rig::new();
        let ready = || Card {
            waits_first: true,
            ..one(Kind::Ready, "u1", "a1")
        };
        for minute in [0, 4] {
            assert_eq!(r.ids(vec![ready()], minute), (vec![], vec![]));
        }
        assert_eq!(only(r.sort(vec![ready()], 5)).id, "ready:u1");
    }
}
