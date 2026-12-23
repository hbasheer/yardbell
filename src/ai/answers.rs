use crate::agent_mode::{name_of, run_place};
use crate::config::Config;
use crate::pipeline::record::Run;
use crate::projects::{holds, owner, place};
use crate::state::SessionView;
use chrono::{DateTime, Local};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

pub const KEPT: usize = 200;
pub const ANSWER_MAX: usize = 2000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Everywhere,
    Machine,
    #[default]
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "level", rename_all = "lowercase")]
pub enum Scope {
    Everywhere,
    Machine { machine: String },
    Project { machine: String, path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Where {
    pub machine: String,
    pub path: String,
}

impl Scope {
    pub fn covers(&self, at: Option<&Where>) -> bool {
        match (self, at) {
            (Scope::Everywhere, _) => true,
            (Scope::Machine { machine }, Some(at)) => *machine == at.machine,
            (Scope::Project { machine, path }, Some(at)) => {
                *machine == at.machine && holds(path, &at.path)
            }
            (_, None) => false,
        }
    }

    pub fn words(&self, cfg: &Config) -> String {
        match self {
            Scope::Everywhere => "everywhere".into(),
            Scope::Machine { machine } => machine.clone(),
            Scope::Project { machine, path } => {
                let named = cfg
                    .projects
                    .added
                    .iter()
                    .find(|a| a.machine == *machine && a.path == *path && !a.name.is_empty());
                let name = named.map_or_else(
                    || path.rsplit('/').find(|p| !p.is_empty()).unwrap_or(path),
                    |a| a.name.as_str(),
                );
                format!("{name} on {machine}")
            }
        }
    }

    // Nearer scopes sort first: a project before its machine before everywhere, a deeper project first.
    fn distance(&self) -> (u8, usize) {
        match self {
            Scope::Project { path, .. } => (0, usize::MAX - path.len()),
            Scope::Machine { .. } => (1, 0),
            Scope::Everywhere => (2, 0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Remembered {
    pub id: String,
    pub about: String,
    pub key: String,
    pub scope: Scope,
    pub question: String,
    #[serde(default)]
    pub answer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dismissed: bool,
    pub conversation: String,
    pub ask: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Box<Remembered>>,
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    Missing,
    Taken(String),
    Bad(String),
}

impl Refused {
    pub fn message(&self) -> String {
        match self {
            Refused::Missing => "no such answer".into(),
            Refused::Taken(why) | Refused::Bad(why) => why.clone(),
        }
    }
}

pub fn fold(about: &str) -> String {
    let spaced = about.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = spaced.to_lowercase();
    match lower.strip_suffix(['.', '?', '!', ':', ';']) {
        Some(cut) => cut.trim_end().to_string(),
        None => lower,
    }
}

pub fn day(at: &str) -> String {
    DateTime::parse_from_rfc3339(at)
        .map_or_else(|_| at.to_string(), |t| t.format("%-d %b").to_string())
}

pub fn where_of(key: &str, sessions: &[SessionView], runs: &[Run]) -> Option<Where> {
    if let Some(rest) = key.strip_prefix("session:") {
        let (machine, name) = rest.split_once(':')?;
        let s = sessions
            .iter()
            .find(|s| s.machine == machine && name_of(s) == name)?;
        let path = place(s);
        return (!path.is_empty()).then(|| Where {
            machine: machine.to_string(),
            path: path.to_string(),
        });
    }
    let id = key.strip_prefix("run:")?;
    let (machine, path) = runs.iter().find(|r| r.id == id).and_then(run_place)?;
    Some(Where {
        machine: machine.to_string(),
        path: path.to_string(),
    })
}

pub fn scope_for(cfg: &Config, level: Level, at: Option<&Where>) -> Option<Scope> {
    if level == Level::Everywhere {
        return Some(Scope::Everywhere);
    }
    let at = at?;
    let machine = Scope::Machine {
        machine: at.machine.clone(),
    };
    if level == Level::Machine {
        return Some(machine);
    }
    Some(
        owner(&cfg.projects.added, &at.machine, &at.path).map_or(machine, |a| Scope::Project {
            machine: a.machine.clone(),
            path: a.path.clone(),
        }),
    )
}

pub fn scopes(cfg: &Config) -> Vec<(Scope, String)> {
    let machines = cfg.machines.iter().map(|m| Scope::Machine {
        machine: m.name.clone(),
    });
    let projects = cfg.projects.added.iter().map(|a| Scope::Project {
        machine: a.machine.clone(),
        path: a.path.clone(),
    });
    std::iter::once(Scope::Everywhere)
        .chain(machines)
        .chain(projects)
        .map(|s| {
            let words = s.words(cfg);
            (s, words)
        })
        .collect()
}

// Asked again, the answer has to land where the earlier one is or nearer, or find keeps the earlier one.
pub fn nearer(asked: Option<Scope>, earlier: Option<&Remembered>) -> Option<Scope> {
    match (asked, earlier) {
        (Some(asked), Some(r)) if asked.distance() > r.scope.distance() => Some(r.scope.clone()),
        (None, Some(r)) => Some(r.scope.clone()),
        (asked, _) => asked,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    answers: Vec<Remembered>,
}

// Activity lines keep an answer's id after the file is gone, so a counter that restarts would hand
// an old line's Undo to a new answer.
fn new_id() -> String {
    let tail: String = rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(12)
        .map(|b| char::from(b).to_ascii_lowercase())
        .collect();
    format!("a{tail}")
}

pub struct Answers {
    file: PathBuf,
    kept: Mutex<Kept>,
    problem: Option<String>,
}

impl Answers {
    pub fn load(file: PathBuf) -> Answers {
        let read = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice::<Kept>(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
            Err(e) => Err(e.to_string()),
        };
        let (kept, problem) = match read {
            Ok(kept) => (kept, None),
            Err(e) => (
                Kept::default(),
                Some(format!(
                    "Yardbell could not read {}: {e}. Fix or remove it.",
                    file.display()
                )),
            ),
        };
        Answers {
            file,
            kept: Mutex::new(kept),
            problem,
        }
    }

    pub fn problem(&self) -> Option<String> {
        self.problem.clone()
    }

    fn all(&self) -> Vec<Remembered> {
        self.kept.lock().expect("answers lock").answers.clone()
    }

    pub fn list(&self) -> Vec<Remembered> {
        let mut all = self.all();
        all.reverse();
        all
    }

    pub fn get(&self, id: &str) -> Option<Remembered> {
        self.all().into_iter().find(|r| r.id == id)
    }

    pub fn find(&self, about: &str, at: Option<&Where>) -> Option<Remembered> {
        let key = fold(about);
        self.list()
            .into_iter()
            .filter(|r| r.key == key && r.scope.covers(at))
            .min_by_key(|r| r.scope.distance())
    }

    pub fn covering(&self, at: Option<&Where>) -> Vec<Remembered> {
        self.list()
            .into_iter()
            .filter(|r| r.scope.covers(at))
            .collect()
    }

    // The file is written before memory changes, so a failed write leaves both as they were.
    fn change<T>(&self, edit: impl FnOnce(&mut Kept) -> Result<T, Refused>) -> Result<T, Refused> {
        if let Some(problem) = &self.problem {
            return Err(Refused::Bad(problem.clone()));
        }
        let mut kept = self.kept.lock().expect("answers lock");
        let mut next = kept.clone();
        let done = edit(&mut next)?;
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| Refused::Bad(e.to_string()))?;
        crate::dispatch::write_private(&self.file, &bytes).map_err(|e| {
            Refused::Bad(format!(
                "Yardbell could not save {}: {e}",
                self.file.display()
            ))
        })?;
        *kept = next;
        Ok(done)
    }

    pub fn remember(&self, mut r: Remembered) -> Result<Remembered, Refused> {
        if r.answer.chars().count() > ANSWER_MAX {
            return Err(too_long());
        }
        r.key = fold(&r.about);
        self.change(|kept| {
            let same = kept
                .answers
                .iter()
                .position(|o| o.key == r.key && o.scope == r.scope);
            r.replaced = match same {
                Some(i) => {
                    let mut old = kept.answers.remove(i);
                    old.replaced = None;
                    Some(Box::new(old))
                }
                None if kept.answers.len() >= KEPT => {
                    return Err(Refused::Bad(format!(
                        "{KEPT} answers are kept already. Delete some in Settings, Answers the AI remembers."
                    )))
                }
                None => None,
            };
            r.id = new_id();
            kept.answers.push(r.clone());
            Ok(r)
        })
    }

    pub fn edit(
        &self,
        id: &str,
        answer: &str,
        scope: Scope,
        words: &str,
        at: DateTime<Local>,
    ) -> Result<Remembered, Refused> {
        let answer = answer.trim();
        if answer.chars().count() > ANSWER_MAX {
            return Err(too_long());
        }
        self.change(|kept| {
            let i = kept
                .answers
                .iter()
                .position(|r| r.id == id)
                .ok_or(Refused::Missing)?;
            let r = &kept.answers[i];
            if answer.is_empty() && !r.dismissed {
                return Err(Refused::Bad("Write the answer the AI should use".into()));
            }
            if kept
                .answers
                .iter()
                .any(|o| o.id != id && o.key == r.key && o.scope == scope)
            {
                return Err(Refused::Taken(format!(
                    "You already have an answer on {} for {words}",
                    r.about
                )));
            }
            let r = &mut kept.answers[i];
            if r.answer != answer {
                r.choice = None;
            }
            r.answer = answer.to_string();
            if !answer.is_empty() {
                r.dismissed = false;
            }
            r.scope = scope;
            r.edited = Some(at.to_rfc3339());
            Ok(r.clone())
        })
    }

    pub fn delete(&self, id: &str) -> Result<Remembered, Refused> {
        self.change(|kept| {
            let i = kept
                .answers
                .iter()
                .position(|r| r.id == id)
                .ok_or(Refused::Missing)?;
            Ok(kept.answers.remove(i))
        })
    }

    pub fn undo(&self, id: &str) -> Result<Option<Remembered>, Refused> {
        self.change(|kept| {
            let i = kept
                .answers
                .iter()
                .position(|r| r.id == id)
                .ok_or(Refused::Missing)?;
            if kept.answers[i].edited.is_some() {
                return Err(Refused::Taken(
                    "You edited it since. Delete it in Settings if you want it gone.".into(),
                ));
            }
            let restored = kept.answers.remove(i).replaced.map(|old| *old);
            if let Some(old) = &restored {
                kept.answers.push(old.clone());
            }
            Ok(restored)
        })
    }
}

fn too_long() -> Refused {
    Refused::Bad(format!("An answer is at most {ANSWER_MAX} characters"))
}

#[cfg(test)]
pub(crate) fn sample(about: &str, scope: Scope, answer: &str) -> Remembered {
    Remembered {
        id: String::new(),
        about: about.into(),
        key: fold(about),
        scope,
        question: "Which docker stack for this work?".into(),
        answer: answer.into(),
        choice: None,
        dismissed: false,
        conversation: "c1".into(),
        ask: "k1".into(),
        at: "2026-12-22T10:00:00+03:00".into(),
        edited: None,
        replaced: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_mode::tests::{run, session, two_machines, with_project};
    use crate::pipeline::record::RunState;

    fn store() -> (tempfile::TempDir, Answers) {
        let dir = tempfile::tempdir().unwrap();
        let answers = Answers::load(dir.path().join("ai_answers.json"));
        (dir, answers)
    }

    fn at(machine: &str, path: &str) -> Where {
        Where {
            machine: machine.into(),
            path: path.into(),
        }
    }

    #[test]
    fn subjects_fold_case_spaces_and_a_last_mark() {
        assert_eq!(fold("  Docker  Stack? "), "docker stack");
        assert_eq!(fold("Where COM tickets go."), "where com tickets go");
        assert_eq!(fold("a?b"), "a?b");
    }

    #[test]
    fn the_nearest_answer_wins_and_others_do_not_reach() {
        let (_dir, answers) = store();
        let project = Scope::Project {
            machine: "hp".into(),
            path: "/r/web".into(),
        };
        answers
            .remember(sample("docker stack", Scope::Everywhere, "E"))
            .unwrap();
        answers
            .remember(sample(
                "docker stack",
                Scope::Machine {
                    machine: "hp".into(),
                },
                "M",
            ))
            .unwrap();
        answers
            .remember(sample("Docker Stack", project, "P"))
            .unwrap();
        let found = |w: Option<&Where>| answers.find("docker stack?", w).map(|r| r.answer);
        assert_eq!(found(Some(&at("hp", "/r/web/src"))).as_deref(), Some("P"));
        assert_eq!(found(Some(&at("hp", "/r/api"))).as_deref(), Some("M"));
        assert_eq!(found(Some(&at("mini", "/r/web"))).as_deref(), Some("E"));
        assert_eq!(found(None).as_deref(), Some("E"));
        assert_eq!(answers.find("migrations", None), None);
    }

    #[test]
    fn a_folder_no_project_holds_is_remembered_for_its_machine() {
        let mut cfg = two_machines();
        with_project(&mut cfg, "hp", "/r/web", None);
        let loose = at("hp", "/r/loose");
        assert_eq!(
            scope_for(&cfg, Level::Project, Some(&loose)),
            Some(Scope::Machine {
                machine: "hp".into()
            })
        );
        let web = Scope::Project {
            machine: "hp".into(),
            path: "/r/web".into(),
        };
        assert_eq!(
            scope_for(&cfg, Level::Project, Some(&at("hp", "/r/web/x"))),
            Some(web.clone())
        );
        assert_eq!(scope_for(&cfg, Level::Project, None), None);
        assert_eq!(
            scope_for(&cfg, Level::Everywhere, None),
            Some(Scope::Everywhere)
        );
        assert_eq!(web.words(&cfg), "web on hp");
        cfg.projects.added[0].name = "Web app".into();
        assert_eq!(web.words(&cfg), "Web app on hp");
    }

    #[test]
    fn the_same_subject_and_place_replaces_and_undo_puts_it_back() {
        let (_dir, answers) = store();
        let first = answers
            .remember(sample("docker stack", Scope::Everywhere, "Slot 2 stack"))
            .unwrap();
        let second = answers
            .remember(sample("Docker stack", Scope::Everywhere, "Its own stack"))
            .unwrap();
        assert_eq!(answers.list().len(), 1);
        assert_eq!(second.replaced.as_ref().unwrap().answer, "Slot 2 stack");
        assert_eq!(answers.undo(&second.id).unwrap().unwrap().id, first.id);
        assert_eq!(
            answers
                .list()
                .iter()
                .map(|r| r.answer.as_str())
                .collect::<Vec<_>>(),
            ["Slot 2 stack"]
        );
    }

    #[test]
    fn an_unreadable_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ai_answers.json");
        std::fs::write(&file, "{not json").unwrap();
        let answers = Answers::load(file.clone());
        assert!(answers.list().is_empty());
        assert!(answers.problem().unwrap().contains("ai_answers.json"));
        assert!(matches!(
            answers.remember(sample("docker stack", Scope::Everywhere, "x")),
            Err(Refused::Bad(_))
        ));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{not json");
    }

    #[test]
    fn where_of_finds_a_session_and_a_run() {
        assert_eq!(
            where_of(
                "session:hp:hp-eng-1301",
                &[session("hp-eng-1301", "/r/web/x")],
                &[]
            ),
            Some(at("hp", "/r/web/x"))
        );
        let runs = [run("r1", RunState::Running, "s", "/r/api")];
        assert_eq!(where_of("run:r1", &[], &runs), Some(at("hp", "/r/api")));
        assert_eq!(where_of("run:r9", &[], &runs), None);
        assert_eq!(
            where_of(
                "session:mini:hp-eng-1301",
                &[session("hp-eng-1301", "/r/web/x")],
                &[]
            ),
            None
        );
    }

    #[test]
    fn the_store_keeps_at_most_200() {
        let (_dir, answers) = store();
        for n in 0..KEPT {
            answers
                .remember(sample(&format!("s{n}"), Scope::Everywhere, "x"))
                .unwrap();
        }
        let Err(Refused::Bad(why)) = answers.remember(sample("one more", Scope::Everywhere, "x"))
        else {
            panic!("the 201st answer was kept");
        };
        assert!(why.starts_with("200 answers"), "{why}");
        assert!(answers
            .remember(sample("s7", Scope::Everywhere, "y"))
            .is_ok());
        assert_eq!(answers.list().len(), KEPT);
    }

    #[test]
    fn answers_survive_a_reload() {
        let (dir, answers) = store();
        let kept = answers
            .remember(sample("docker stack", Scope::Everywhere, "Slot 2 stack"))
            .unwrap();
        let again = Answers::load(dir.path().join("ai_answers.json"));
        assert_eq!(again.list()[0].answer, "Slot 2 stack");
        assert_eq!(again.list()[0].id, kept.id);
        assert_eq!(again.problem(), None);
        let next = again
            .remember(sample("migrations", Scope::Everywhere, "No"))
            .unwrap();
        assert_ne!(next.id, kept.id);
    }

    #[test]
    fn an_id_is_not_given_again_after_the_file_is_removed() {
        let (dir, answers) = store();
        let file = dir.path().join("ai_answers.json");
        let old = answers
            .remember(sample("docker stack", Scope::Everywhere, "Slot 2 stack"))
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        let fresh = Answers::load(file);
        let new = fresh
            .remember(sample("migrations", Scope::Everywhere, "No"))
            .unwrap();
        assert_ne!(new.id, old.id);
    }

    #[test]
    fn a_dismissed_answer_can_get_words() {
        let (_dir, answers) = store();
        let now = Local::now();
        let mut stopped = sample("docker stack", Scope::Everywhere, "");
        stopped.dismissed = true;
        let stopped = answers.remember(stopped).unwrap();
        assert!(answers
            .edit(&stopped.id, "", Scope::Everywhere, "everywhere", now)
            .is_ok());
        let worded = answers
            .edit(&stopped.id, "Slot 2", Scope::Everywhere, "everywhere", now)
            .unwrap();
        assert!(!worded.dismissed);
        assert!(worded.edited.is_some());
        let plain = answers
            .remember(sample("migrations", Scope::Everywhere, "No"))
            .unwrap();
        assert!(matches!(
            answers.edit(&plain.id, "", Scope::Everywhere, "everywhere", now),
            Err(Refused::Bad(_))
        ));
    }

    #[test]
    fn an_edit_onto_an_answered_place_and_an_undo_after_an_edit_are_refused() {
        let (_dir, answers) = store();
        let now = Local::now();
        let machine = Scope::Machine {
            machine: "hp".into(),
        };
        answers
            .remember(sample("docker stack", Scope::Everywhere, "E"))
            .unwrap();
        let on_hp = answers
            .remember(sample("docker stack", machine, "M"))
            .unwrap();
        assert_eq!(
            answers.edit(&on_hp.id, "M2", Scope::Everywhere, "everywhere", now),
            Err(Refused::Taken(
                "You already have an answer on docker stack for everywhere".into()
            ))
        );
        assert_eq!(
            answers.edit("a99", "x", Scope::Everywhere, "everywhere", now),
            Err(Refused::Missing)
        );
        let edited = answers
            .edit(
                &on_hp.id,
                "M2",
                Scope::Machine {
                    machine: "hp".into(),
                },
                "hp",
                now,
            )
            .unwrap();
        assert_eq!(
            answers.undo(&edited.id),
            Err(Refused::Taken(
                "You edited it since. Delete it in Settings if you want it gone.".into()
            ))
        );
        assert_eq!(answers.delete(&edited.id).unwrap().answer, "M2");
        assert_eq!(answers.delete(&edited.id), Err(Refused::Missing));
        assert_eq!(Refused::Missing.message(), "no such answer");
    }

    #[test]
    fn covering_lists_the_answers_that_reach_a_place() {
        let (_dir, answers) = store();
        answers
            .remember(sample("docker stack", Scope::Everywhere, "E"))
            .unwrap();
        answers
            .remember(sample(
                "migrations",
                Scope::Project {
                    machine: "hp".into(),
                    path: "/r/web".into(),
                },
                "P",
            ))
            .unwrap();
        let abouts = |w: Option<&Where>| {
            answers
                .covering(w)
                .into_iter()
                .map(|r| r.about)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            abouts(Some(&at("hp", "/r/web-worktrees/x"))),
            ["migrations", "docker stack"]
        );
        assert_eq!(abouts(None), ["docker stack"]);
    }

    #[test]
    fn scopes_name_everywhere_each_machine_and_each_project() {
        let mut cfg = two_machines();
        with_project(&mut cfg, "hp", "/r/slots", None);
        let words: Vec<String> = scopes(&cfg).into_iter().map(|(_, w)| w).collect();
        assert_eq!(words, ["everywhere", "hp", "mini", "slots on hp"]);
    }

    #[test]
    fn day_reads_plainly() {
        assert_eq!(day("2026-12-22T10:00:00+03:00"), "22 Dec");
        assert_eq!(day("x"), "x");
    }
}
