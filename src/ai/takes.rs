use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub const LOOK_EVERY_MINUTES: i64 = 3;
pub const UNSTARTED_COUNTS_MINUTES: i64 = 30;

pub const LINEAR: &str = "linear";
const TODO_KEYS: &str = "ticket:todo:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Linear,
    Todo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub key: String,
    pub source: Source,
    pub id: String,
    pub item: String,
    pub title: String,
    pub url: String,
    pub project: String,
    pub place: String,
    pub priority: u8,
    pub created: String,
    pub order: u64,
    #[serde(default)]
    pub seen: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mark", rename_all = "snake_case")]
pub enum Mark {
    Waiting {
        at: String,
    },
    Skipped {
        at: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        seen: String,
    },
    Ran {
        at: String,
    },
    Asked {
        at: String,
        #[serde(default)]
        seen: String,
    },
    Took {
        at: String,
        conversation: String,
        work: Box<Work>,
        #[serde(default)]
        run: Option<String>,
        #[serde(default)]
        session: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        worktree_mark: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        taken_over: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Waiting,
    Limit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Next {
    #[serde(flatten)]
    pub work: Work,
    pub why: Why,
}

pub struct Read {
    pub linear: Option<Result<(String, Vec<Work>), String>>,
    pub todos: Vec<(String, Vec<Work>)>,
    // Every item still on the To do list, in AI places or not, so Not this one outlasts a look
    // while its project is Human.
    pub on_list: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub start: Vec<Work>,
    pub next: Vec<Next>,
    pub place: Option<Work>,
}

fn urgency(priority: u8) -> u8 {
    match priority {
        0 => u8::MAX,
        p => p,
    }
}

pub fn ranked(mut linear: Vec<Work>, mut todos: Vec<Work>) -> Vec<Work> {
    linear.sort_by(|a, b| {
        (urgency(a.priority), a.created.is_empty(), &a.created).cmp(&(
            urgency(b.priority),
            b.created.is_empty(),
            &b.created,
        ))
    });
    todos.sort_by(|a, b| (&a.project, a.order).cmp(&(&b.project, b.order)));
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut placed: Vec<(usize, Work)> = todos
        .into_iter()
        .map(|work| {
            let count = seen.entry(work.project.clone()).or_default();
            let rank = *count;
            *count += 1;
            (rank, work)
        })
        .collect();
    placed.sort_by(|(a_rank, a), (b_rank, b)| (a_rank, &a.project).cmp(&(b_rank, &b.project)));
    linear.extend(placed.into_iter().map(|(_, work)| work));
    linear
}

pub fn pick(
    found: &[Work],
    marks: &BTreeMap<String, Mark>,
    busy: &HashSet<String>,
    room: usize,
) -> Picked {
    let mut picked = Picked {
        start: Vec::new(),
        next: Vec::new(),
        place: None,
    };
    let asking = found
        .iter()
        .any(|w| matches!(marks.get(&w.key), Some(Mark::Asked { .. })));
    for work in found {
        if busy.contains(&work.key) {
            continue;
        }
        match marks.get(&work.key) {
            Some(Mark::Waiting { .. }) => picked.next.push(Next {
                work: work.clone(),
                why: Why::Waiting,
            }),
            Some(_) => {}
            None if work.project.is_empty() => {
                if !asking && picked.place.is_none() {
                    picked.place = Some(work.clone());
                }
            }
            None if picked.start.len() < room => picked.start.push(work.clone()),
            None => picked.next.push(Next {
                work: work.clone(),
                why: Why::Limit,
            }),
        }
    }
    picked
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    looked: BTreeMap<String, String>,
    #[serde(default)]
    marks: BTreeMap<String, Mark>,
    #[serde(default)]
    next: Vec<Next>,
    #[serde(default)]
    problem: Option<String>,
    #[serde(default)]
    last: Option<String>,
}

pub struct Taken {
    file: PathBuf,
    all: Mutex<Stored>,
    looking: tokio::sync::Mutex<()>,
}

fn not_listed(key: &str) -> String {
    format!("{key} is not in Next for the AI")
}

impl Taken {
    pub fn load(file: PathBuf) -> Taken {
        let read = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
            Err(e) => Err(e.to_string()),
        };
        let stored = read.unwrap_or_else(|e| {
            // Starting empty would take again, at the next look, what the AI already took.
            let aside = file.with_extension("json.bad");
            tracing::warn!(error = %e, "{} cannot be read; moved to {}", file.display(), aside.display());
            if let Err(e) = std::fs::rename(&file, &aside) {
                tracing::error!(error = %e, "{} could not be moved to {}", file.display(), aside.display());
            }
            Stored::default()
        });
        Taken {
            file,
            all: Mutex::new(stored),
            looking: tokio::sync::Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Stored> {
        self.all.lock().expect("ai taken lock")
    }

    // What the AI took is kept in memory even when the file cannot be written, so this run of
    // Yardbell still never takes it twice.
    fn save(&self, stored: &Stored) {
        let written = serde_json::to_vec_pretty(stored)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                crate::dispatch::write_private(&self.file, &bytes).map_err(|e| e.to_string())
            });
        if let Err(e) = written {
            tracing::warn!(error = %e, "could not save what the AI took to {}", self.file.display());
        }
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Stored) -> T) -> T {
        let mut all = self.lock();
        let before = all.clone();
        let out = edit(&mut all);
        if *all != before {
            self.save(&all);
        }
        out
    }

    // Two looks at once would each count the room and pick the same work before either marks it.
    pub async fn one_at_a_time(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.looking.lock().await
    }

    pub fn keep_sources(&self, names: &[String]) {
        self.change(|stored| stored.looked.retain(|source, _| names.contains(source)))
    }

    pub fn due(&self, now: DateTime<Local>) -> bool {
        let last = self.lock().last.clone();
        last.and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
            .is_none_or(|at| {
                now.signed_duration_since(at) >= chrono::Duration::minutes(LOOK_EVERY_MINUTES)
            })
    }

    pub fn settle(
        &self,
        read: &Read,
        busy: &HashSet<String>,
        active: impl Fn(&Mark) -> bool,
        room: usize,
        now: DateTime<Local>,
    ) -> Picked {
        let at = now.to_rfc3339();
        let mut sources: Vec<(&str, &str, &[Work])> = Vec::new();
        let mut linear: &[Work] = &[];
        let mut problem = None;
        let mut read_linear = false;
        match &read.linear {
            Some(Ok((fingerprint, works))) => {
                sources.push((LINEAR, fingerprint, works));
                linear = works;
                read_linear = true;
            }
            Some(Err(e)) => problem = Some(e.clone()),
            None => {}
        }
        for (name, works) in &read.todos {
            sources.push((name, name, works));
        }
        let todos: Vec<Work> = read.todos.iter().flat_map(|(_, w)| w.clone()).collect();
        let found = ranked(linear.to_vec(), todos);
        let listed: HashMap<&str, &Work> = found.iter().map(|w| (w.key.as_str(), w)).collect();

        self.change(|stored| {
            let failed_linear = matches!(read.linear, Some(Err(_)));
            stored.looked.retain(|source, _| {
                sources.iter().any(|(name, _, _)| name == source)
                    || (source == LINEAR && failed_linear)
            });
            for (name, fingerprint, works) in &sources {
                if stored.looked.get(*name).map(String::as_str) == Some(*fingerprint) {
                    continue;
                }
                for work in works.iter() {
                    stored
                        .marks
                        .entry(work.key.clone())
                        .or_insert_with(|| Mark::Waiting { at: at.clone() });
                }
                stored
                    .looked
                    .insert(name.to_string(), fingerprint.to_string());
            }
            stored.marks.retain(|key, mark| {
                if let Some(work) = listed.get(key.as_str()) {
                    return match mark {
                        Mark::Asked { .. } => work.project.is_empty(),
                        Mark::Skipped { seen, .. } => seen.is_empty() || *seen == work.seen,
                        _ => true,
                    };
                }
                let prunable = match key.starts_with(TODO_KEYS) {
                    true => !(matches!(mark, Mark::Skipped { .. }) && read.on_list.contains(key)),
                    false => read_linear,
                };
                !prunable || active(mark)
            });
            for work in found.iter().filter(|w| busy.contains(&w.key)) {
                if matches!(
                    stored.marks.get(&work.key),
                    None | Some(Mark::Waiting { .. })
                ) {
                    stored
                        .marks
                        .insert(work.key.clone(), Mark::Ran { at: at.clone() });
                }
            }
            let mut picked = pick(&found, &stored.marks, busy, room);
            if failed_linear {
                let still_next = |n: &&Next| {
                    let mark = stored.marks.get(&n.work.key);
                    !n.work.key.starts_with(TODO_KEYS)
                        && !busy.contains(&n.work.key)
                        && match n.why {
                            Why::Waiting => matches!(mark, Some(Mark::Waiting { .. })),
                            Why::Limit => mark.is_none(),
                        }
                };
                let kept: Vec<Next> = stored.next.iter().filter(still_next).cloned().collect();
                picked.next.splice(0..0, kept);
            }
            stored.next = picked.next.clone();
            stored.problem = problem;
            stored.last = Some(at.clone());
            picked
        })
    }

    pub fn active(&self, holds: impl Fn(&Mark) -> bool) -> usize {
        self.lock()
            .marks
            .values()
            .filter(|m| matches!(m, Mark::Took { .. }) && holds(m))
            .count()
    }

    pub fn took(&self, work: &Work, conversation: &str, now: DateTime<Local>) {
        self.change(|stored| {
            stored.next.retain(|n| n.work.key != work.key);
            stored.marks.insert(
                work.key.clone(),
                Mark::Took {
                    at: now.to_rfc3339(),
                    conversation: conversation.into(),
                    work: Box::new(work.clone()),
                    run: None,
                    session: None,
                    path: None,
                    worktree_mark: None,
                    taken_over: false,
                },
            );
        })
    }

    pub fn started(&self, key: &str, run: Option<&str>, session: Option<&str>) {
        self.change(|stored| {
            if let Some(Mark::Took {
                run: was_run,
                session: was_session,
                ..
            }) = stored.marks.get_mut(key)
            {
                if let Some(run) = run {
                    *was_run = Some(run.into());
                }
                if let Some(session) = session {
                    *was_session = Some(session.into());
                }
            }
        })
    }

    pub fn worked_in(&self, key: &str, folder: &str, made: Option<&str>) {
        self.change(|stored| {
            if let Some(Mark::Took {
                path,
                worktree_mark,
                ..
            }) = stored.marks.get_mut(key)
            {
                *path = Some(folder.into());
                *worktree_mark = made.map(str::to_string);
            }
        })
    }

    // Kept with the work and not only with the session's hand, which goes once the session ends.
    pub fn person_took(&self, session: Option<&str>, run: Option<&str>) {
        self.change(|stored| {
            for mark in stored.marks.values_mut() {
                if let Mark::Took {
                    session: s,
                    run: r,
                    taken_over,
                    ..
                } = mark
                {
                    let here = (session.is_some() && s.as_deref() == session)
                        || (run.is_some() && r.as_deref() == run);
                    *taken_over |= here;
                }
            }
        })
    }

    pub fn asked(&self, work: &Work, now: DateTime<Local>) {
        self.change(|stored| {
            stored.next.retain(|n| n.work.key != work.key);
            stored.marks.insert(
                work.key.clone(),
                Mark::Asked {
                    at: now.to_rfc3339(),
                    seen: work.seen.clone(),
                },
            );
        })
    }

    pub fn not_started(&self, key: &str, now: DateTime<Local>) -> Option<Work> {
        self.change(|stored| {
            let Some(Mark::Took {
                work,
                run: None,
                session: None,
                ..
            }) = stored.marks.get(key)
            else {
                return None;
            };
            let work = (**work).clone();
            stored.marks.insert(
                key.into(),
                Mark::Waiting {
                    at: now.to_rfc3339(),
                },
            );
            Some(work)
        })
    }

    pub fn declined(&self, key: &str, now: DateTime<Local>) -> bool {
        self.change(|stored| {
            let Some(Mark::Asked { seen, .. }) = stored.marks.get(key) else {
                return false;
            };
            let seen = seen.clone();
            stored.marks.insert(
                key.into(),
                Mark::Skipped {
                    at: now.to_rfc3339(),
                    seen,
                },
            );
            true
        })
    }

    pub fn forget(&self, key: &str) {
        self.change(|stored| {
            stored.marks.remove(key);
            stored.next.retain(|n| n.work.key != key);
        })
    }

    pub fn take_next(&self, keys: &[String]) -> Result<Vec<Work>, String> {
        self.change(|stored| {
            let mut works = Vec::new();
            for key in keys {
                let next = stored
                    .next
                    .iter()
                    .find(|n| n.work.key == *key)
                    .ok_or_else(|| not_listed(key))?;
                works.push(next.work.clone());
            }
            stored.next.retain(|n| !keys.contains(&n.work.key));
            Ok(works)
        })
    }

    pub fn skip(&self, key: &str, now: DateTime<Local>) -> Result<Work, String> {
        self.change(|stored| {
            let at = stored
                .next
                .iter()
                .position(|n| n.work.key == key)
                .ok_or_else(|| not_listed(key))?;
            let next = stored.next.remove(at);
            stored.marks.insert(
                key.into(),
                Mark::Skipped {
                    at: now.to_rfc3339(),
                    seen: String::new(),
                },
            );
            Ok(next.work)
        })
    }

    pub fn marks(&self) -> BTreeMap<String, Mark> {
        self.lock().marks.clone()
    }

    pub fn next(&self) -> Vec<Next> {
        self.lock().next.clone()
    }

    pub fn problem(&self) -> Option<String> {
        self.lock().problem.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const FINGERPRINT: &str = "hp:/r/slots|Todo";
    const SLOTS: &str = "todo:hp:/r/slots";

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 23, 10, 0, 0).unwrap()
    }

    fn ticket(id: &str, priority: u8, created: &str) -> Work {
        Work {
            key: format!("ticket:{id}"),
            source: Source::Linear,
            id: id.into(),
            item: format!("u-{id}"),
            title: format!("Fix {id}"),
            url: "u".into(),
            project: "hp:/r/slots".into(),
            place: "slots on hp".into(),
            priority,
            created: created.into(),
            order: 0,
            seen: String::new(),
        }
    }

    fn titled(n: u64, project: &str, order: u64, title: &str) -> Work {
        Work {
            key: format!("ticket:todo:{n}"),
            source: Source::Todo,
            id: format!("TODO-{n}"),
            item: n.to_string(),
            title: title.into(),
            url: String::new(),
            project: project.into(),
            place: if project.is_empty() {
                String::new()
            } else {
                "slots on hp".into()
            },
            priority: 0,
            created: String::new(),
            order,
            seen: format!("{project}|{title}|"),
        }
    }

    fn item(n: u64, project: &str, order: u64) -> Work {
        titled(n, project, order, &format!("Item {n}"))
    }

    fn read(linear: Vec<Work>, todos: Vec<Work>) -> Read {
        Read {
            linear: Some(Ok((FINGERPRINT.into(), linear))),
            todos: vec![(SLOTS.into(), todos)],
            on_list: HashSet::new(),
        }
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn ids(works: &[Work]) -> Vec<&str> {
        works.iter().map(|w| w.id.as_str()).collect()
    }

    fn whys(next: &[Next]) -> Vec<(&str, Why)> {
        next.iter().map(|n| (n.work.id.as_str(), n.why)).collect()
    }

    fn fresh(dir: &tempfile::TempDir) -> Taken {
        Taken::load(dir.path().join("ai_taken.json"))
    }

    #[test]
    fn linear_first_by_priority_then_oldest_then_to_do_tops_by_place() {
        let linear = vec![
            ticket("COM-3", 0, "2026-12-01"),
            ticket("COM-2", 3, "2026-12-02"),
            ticket("COM-1", 3, "2026-12-01"),
            ticket("COM-4", 1, "2026-12-09"),
        ];
        let todos = vec![
            item(5, "hp:/r/b", 1),
            item(6, "hp:/r/a", 0),
            item(7, "hp:/r/b", 0),
        ];
        let ids: Vec<String> = ranked(linear, todos).into_iter().map(|w| w.id).collect();
        assert_eq!(
            ids,
            ["COM-4", "COM-1", "COM-2", "COM-3", "TODO-6", "TODO-7", "TODO-5"]
        );
    }

    #[test]
    fn a_to_do_item_s_place_counts_not_its_order_number() {
        let todos = vec![
            item(1, "hp:/r/a", 10),
            item(2, "hp:/r/a", 20),
            item(3, "hp:/r/b", 15),
        ];
        let ids: Vec<String> = ranked(vec![], todos).into_iter().map(|w| w.id).collect();
        assert_eq!(ids, ["TODO-1", "TODO-3", "TODO-2"]);
        let linear = vec![ticket("COM-1", 2, ""), ticket("COM-2", 2, "2026-12-05")];
        let ids: Vec<String> = ranked(linear, vec![]).into_iter().map(|w| w.id).collect();
        assert_eq!(
            ids,
            ["COM-2", "COM-1"],
            "a ticket with no date goes after the dated ones"
        );
    }

    #[test]
    fn the_first_read_of_a_source_only_lists_and_new_work_after_it_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        let first = taken.settle(
            &read(
                vec![ticket("COM-1", 2, "2026-12-01")],
                vec![item(1, "hp:/r/slots", 0)],
            ),
            &none(),
            |_| false,
            2,
            now(),
        );
        assert!(first.start.is_empty());
        assert_eq!(
            whys(&first.next),
            [("COM-1", Why::Waiting), ("TODO-1", Why::Waiting)]
        );
        assert_eq!(first.next, taken.next());
        let both = read(
            vec![
                ticket("COM-1", 2, "2026-12-01"),
                ticket("COM-2", 2, "2026-12-02"),
            ],
            vec![item(1, "hp:/r/slots", 0), item(2, "hp:/r/slots", 1)],
        );
        let second = taken.settle(&both, &none(), |_| false, 1, now());
        assert_eq!(ids(&second.start), ["COM-2"]);
        assert!(second
            .next
            .iter()
            .any(|n| n.work.id == "TODO-2" && n.why == Why::Limit));
    }

    #[test]
    fn a_changed_fingerprint_lists_again() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(
            &read(vec![ticket("COM-1", 2, "")], vec![]),
            &none(),
            |_| false,
            2,
            now(),
        );
        let two = read(vec![ticket("COM-1", 2, ""), ticket("COM-2", 2, "")], vec![]);
        let picked = taken.settle(&two, &none(), |_| false, 2, now());
        assert_eq!(ids(&picked.start), ["COM-2"]);
        taken.took(&ticket("COM-2", 2, ""), "c1", now());
        let wider = Read {
            linear: Some(Ok((
                "hp:/r/slots|Todo, Ready".into(),
                vec![
                    ticket("COM-1", 2, ""),
                    ticket("COM-2", 2, ""),
                    ticket("COM-3", 2, ""),
                ],
            ))),
            todos: vec![(SLOTS.into(), vec![])],
            on_list: HashSet::new(),
        };
        let picked = taken.settle(&wider, &none(), |_| false, 2, now());
        assert!(picked.start.is_empty());
        assert_eq!(
            whys(&picked.next),
            [("COM-1", Why::Waiting), ("COM-3", Why::Waiting)]
        );
        assert!(matches!(
            taken.marks().get("ticket:COM-2"),
            Some(Mark::Took { conversation, .. }) if conversation == "c1"
        ));
    }

    #[test]
    fn marks_go_when_the_item_leaves_its_list_but_active_work_stays() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(&read(vec![], vec![]), &none(), |_| false, 2, now());
        taken.took(&item(1, "hp:/r/slots", 0), "c1", now());
        taken.took(&item(2, "hp:/r/slots", 1), "c2", now());
        taken.started("ticket:todo:1", Some("r1"), None);
        let holds_r1 =
            |mark: &Mark| matches!(mark, Mark::Took { run: Some(run), .. } if run == "r1");
        assert_eq!(taken.active(holds_r1), 1);
        taken.settle(&read(vec![], vec![]), &none(), holds_r1, 2, now());
        let marks = taken.marks();
        assert!(matches!(
            marks.get("ticket:todo:1"),
            Some(Mark::Took { run: Some(run), session: None, .. }) if run == "r1"
        ));
        assert!(!marks.contains_key("ticket:todo:2"));
        let again = taken.settle(
            &read(vec![], vec![item(1, "hp:/r/slots", 0)]),
            &none(),
            |_| false,
            2,
            now(),
        );
        assert!(again.start.is_empty(), "a run that failed is not retaken");
        assert!(again.next.is_empty());
        assert!(matches!(
            taken.marks().get("ticket:todo:1"),
            Some(Mark::Took { .. })
        ));
        assert_eq!(taken.active(|_| true), 1);
    }

    #[test]
    fn a_failed_linear_read_prunes_nothing_and_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(
            &read(vec![ticket("COM-1", 2, "")], vec![]),
            &none(),
            |_| false,
            2,
            now(),
        );
        assert_eq!(taken.skip("ticket:COM-1", now()).unwrap().id, "COM-1");
        let failed = Read {
            linear: Some(Err("Linear said: rate limited".into())),
            todos: vec![(SLOTS.into(), vec![])],
            on_list: HashSet::new(),
        };
        taken.settle(&failed, &none(), |_| false, 2, now());
        assert!(matches!(
            taken.marks().get("ticket:COM-1"),
            Some(Mark::Skipped { .. })
        ));
        assert_eq!(
            taken.problem().as_deref(),
            Some("Linear said: rate limited")
        );
        let picked = taken.settle(
            &read(vec![ticket("COM-5", 2, "")], vec![]),
            &none(),
            |_| false,
            2,
            now(),
        );
        assert!(!taken.marks().contains_key("ticket:COM-1"));
        assert_eq!(taken.problem(), None);
        assert_eq!(
            ids(&picked.start),
            ["COM-5"],
            "a failed read is not a new first read"
        );
    }

    #[test]
    fn busy_work_is_marked_ran_and_never_started() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(&read(vec![], vec![]), &none(), |_| false, 2, now());
        let busy: HashSet<String> = ["ticket:COM-2".to_string()].into();
        let two = read(vec![ticket("COM-2", 2, "")], vec![]);
        let picked = taken.settle(&two, &busy, |_| false, 2, now());
        assert!(picked.start.is_empty() && picked.next.is_empty());
        assert!(matches!(
            taken.marks().get("ticket:COM-2"),
            Some(Mark::Ran { .. })
        ));
        let picked = taken.settle(&two, &none(), |_| false, 2, now());
        assert!(picked.start.is_empty() && picked.next.is_empty());
        assert!(matches!(
            taken.marks().get("ticket:COM-2"),
            Some(Mark::Ran { .. })
        ));
    }

    #[test]
    fn busy_work_on_a_first_read_or_a_waiting_one_that_runs_is_ran_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        let busy: HashSet<String> = ["ticket:COM-2".to_string()].into();
        let both = read(vec![ticket("COM-1", 2, ""), ticket("COM-2", 2, "")], vec![]);
        taken.settle(&both, &busy, |_| false, 2, now());
        assert!(matches!(
            taken.marks().get("ticket:COM-2"),
            Some(Mark::Ran { .. })
        ));
        let picked = taken.settle(&both, &none(), |_| false, 2, now());
        assert!(picked.start.is_empty());
        assert_eq!(whys(&picked.next), [("COM-1", Why::Waiting)]);

        let started: HashSet<String> = ["ticket:COM-1".to_string()].into();
        taken.settle(&both, &started, |_| false, 2, now());
        let picked = taken.settle(&both, &none(), |_| false, 2, now());
        assert!(picked.start.is_empty() && picked.next.is_empty());
        assert!(matches!(
            taken.marks().get("ticket:COM-1"),
            Some(Mark::Ran { .. })
        ));
    }

    #[test]
    fn one_placement_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        let by_hand = |slots: Vec<Work>, unplaced: Vec<Work>| Read {
            linear: None,
            todos: vec![(SLOTS.into(), slots), ("todo:none".into(), unplaced)],
            on_list: HashSet::new(),
        };
        taken.settle(&by_hand(vec![], vec![]), &none(), |_| false, 2, now());
        let both = by_hand(vec![], vec![item(1, "", 0), item(2, "", 1)]);
        let picked = taken.settle(&both, &none(), |_| false, 2, now());
        assert!(picked.start.is_empty() && picked.next.is_empty());
        assert_eq!(picked.place.unwrap().id, "TODO-1");
        taken.asked(&item(1, "", 0), now());
        assert_eq!(
            taken.settle(&both, &none(), |_| false, 2, now()).place,
            None
        );

        assert!(taken.declined("ticket:todo:1", now()));
        assert!(
            !taken.declined("ticket:todo:1", now()),
            "only an asked item is declined"
        );
        assert!(!taken.declined("ticket:todo:9", now()));
        assert!(matches!(
            taken.marks().get("ticket:todo:1"),
            Some(Mark::Skipped { seen, .. }) if seen == "|Item 1|"
        ));
        let picked = taken.settle(&both, &none(), |_| false, 2, now());
        assert_eq!(picked.place.unwrap().id, "TODO-2");
        taken.asked(&item(2, "", 1), now());

        let renamed = by_hand(
            vec![],
            vec![titled(1, "", 0, "Clean the logs"), item(2, "", 1)],
        );
        let picked = taken.settle(&renamed, &none(), |_| false, 2, now());
        assert!(
            !taken.marks().contains_key("ticket:todo:1"),
            "a changed item comes back"
        );
        assert_eq!(picked.place, None, "TODO-2 is still asked about");

        let placed = by_hand(
            vec![item(2, "hp:/r/slots", 0)],
            vec![titled(1, "", 0, "Clean the logs")],
        );
        let picked = taken.settle(&placed, &none(), |_| false, 2, now());
        assert_eq!(ids(&picked.start), ["TODO-2"]);
        assert!(!taken.marks().contains_key("ticket:todo:2"));
        assert_eq!(picked.place.unwrap().id, "TODO-1");
    }

    #[test]
    fn a_plain_not_this_one_lasts_until_the_item_leaves_its_list() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(
            &read(vec![], vec![item(1, "hp:/r/slots", 0)]),
            &none(),
            |_| false,
            2,
            now(),
        );
        taken.skip("ticket:todo:1", now()).unwrap();
        let renamed = read(vec![], vec![titled(1, "hp:/r/slots", 0, "Clean the logs")]);
        let picked = taken.settle(&renamed, &none(), |_| false, 2, now());
        assert!(picked.start.is_empty());
        assert!(matches!(
            taken.marks().get("ticket:todo:1"),
            Some(Mark::Skipped { .. })
        ));
        taken.settle(&read(vec![], vec![]), &none(), |_| false, 2, now());
        let back = taken.settle(&renamed, &none(), |_| false, 2, now());
        assert_eq!(ids(&back.start), ["TODO-1"]);
    }

    #[test]
    fn a_source_that_goes_is_read_first_again_when_it_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(&read(vec![], vec![]), &none(), |_| false, 2, now());
        let off = Read {
            linear: None,
            todos: vec![],
            on_list: HashSet::new(),
        };
        taken.settle(&off, &none(), |_| false, 2, now());
        let back = taken.settle(
            &read(
                vec![ticket("COM-1", 2, "")],
                vec![item(1, "hp:/r/slots", 0)],
            ),
            &none(),
            |_| false,
            2,
            now(),
        );
        assert!(back.start.is_empty());
        assert_eq!(
            whys(&back.next),
            [("COM-1", Why::Waiting), ("TODO-1", Why::Waiting)]
        );
    }

    #[test]
    fn next_starts_and_skips_only_what_it_lists() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        taken.settle(
            &read(
                vec![ticket("COM-1", 2, "")],
                vec![item(1, "hp:/r/slots", 0)],
            ),
            &none(),
            |_| false,
            2,
            now(),
        );
        assert_eq!(
            taken
                .take_next(&["ticket:todo:1".into(), "ticket:COM-9".into()])
                .unwrap_err(),
            "ticket:COM-9 is not in Next for the AI"
        );
        assert_eq!(taken.next().len(), 2, "nothing is removed");
        assert_eq!(
            taken.skip("ticket:COM-9", now()).unwrap_err(),
            "ticket:COM-9 is not in Next for the AI"
        );
        taken.skip("ticket:COM-1", now()).unwrap();
        assert_eq!(whys(&taken.next()), [("TODO-1", Why::Waiting)]);
        let started = taken.take_next(&["ticket:todo:1".into()]).unwrap();
        assert_eq!(ids(&started), ["TODO-1"]);
        assert!(taken.next().is_empty());
    }

    #[test]
    fn taken_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let taken = fresh(&dir);
        assert!(taken.due(now()));
        taken.settle(
            &read(
                vec![ticket("COM-1", 2, "")],
                vec![item(1, "hp:/r/slots", 0)],
            ),
            &none(),
            |_| false,
            2,
            now(),
        );
        taken.took(&item(1, "hp:/r/slots", 0), "c1", now());
        taken.started("ticket:todo:1", None, Some("hp:hp-eng-1301"));
        let again = fresh(&dir);
        assert_eq!(again.marks(), taken.marks());
        assert_eq!(again.next(), taken.next());
        assert!(!again.due(now() + chrono::Duration::minutes(2)));
        assert!(again.due(now() + chrono::Duration::minutes(LOOK_EVERY_MINUTES)));
        assert!(matches!(
            again.marks().get("ticket:todo:1"),
            Some(Mark::Took { session: Some(s), .. }) if s == "hp:hp-eng-1301"
        ));
    }

    #[test]
    fn a_bad_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ai_taken.json"), "{").unwrap();
        let taken = fresh(&dir);
        assert!(taken.marks().is_empty() && taken.next().is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("ai_taken.json.bad")).unwrap(),
            "{"
        );
    }
}
