use chrono::{DateTime, Duration, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

const TITLE_MAX: usize = 200;
const NOTES_MAX: usize = 8000;
const MOST_OPEN: usize = 200;
const KEEP_DONE_DAYS: i64 = 30;

pub const SOURCE: &str = "todo";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    #[default]
    You,
    Dispatch,
    Ai,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Open,
    Started,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Started {
    #[serde(default)]
    pub by: By,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default)]
    pub by: By,
    pub at: String,
    #[serde(default)]
    pub order: u64,
    #[serde(default)]
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<Started>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_by: Option<By>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<String>,
}

impl Todo {
    pub fn open(&self) -> bool {
        self.state != State::Done
    }
}

pub fn label(id: u64) -> String {
    format!("TODO-{id}")
}

pub fn id_of(label: &str) -> Option<u64> {
    let (prefix, id) = label.split_once('-')?;
    let digits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    (prefix.eq_ignore_ascii_case("todo") && digits).then(|| id.parse().ok())?
}

pub fn is_label(id: &str) -> bool {
    id_of(id).is_some()
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunEnd {
    Well,
    FailedAt(String),
    Dropped,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Update {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
}

impl Update {
    pub fn is_empty(&self) -> bool {
        *self == Update::default()
    }
}

#[derive(Debug, PartialEq)]
pub enum Refusal {
    Missing(String),
    Taken(String),
    Bad(String),
    Unsaved(String),
}

impl Refusal {
    pub fn message(&self) -> &str {
        match self {
            Refusal::Missing(m) | Refusal::Taken(m) | Refusal::Bad(m) | Refusal::Unsaved(m) => m,
        }
    }
}

// The next id is kept apart from the items so a deleted item's number is never given again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    next: u64,
    items: Vec<Todo>,
}

pub struct Todos {
    file: PathBuf,
    all: Mutex<Stored>,
    starting: Mutex<HashSet<u64>>,
}

// A session start waits on tmux, possibly over ssh, before the item is marked Started, so a
// second start in that gap would pass every check.
pub struct Hold<'a> {
    todos: &'a Todos,
    id: u64,
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.todos
            .starting
            .lock()
            .expect("todos starting lock")
            .remove(&self.id);
    }
}

fn when(stamp: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|at| at.with_timezone(&Local))
}

fn missing(id: u64) -> Refusal {
    Refusal::Missing(format!("{} is not there any more", label(id)))
}

fn bad(message: impl Into<String>) -> Refusal {
    Refusal::Bad(message.into())
}

fn words(title: &str, notes: &str) -> Result<(String, String), Refusal> {
    let title = title.trim();
    if title.is_empty() {
        return Err(bad("A to do needs a title."));
    }
    if title.contains(['\n', '\r']) {
        return Err(bad("A title is one line."));
    }
    if title.chars().count() > TITLE_MAX {
        return Err(bad(format!("A title is at most {TITLE_MAX} characters.")));
    }
    let notes = notes.trim();
    if notes.chars().count() > NOTES_MAX {
        return Err(bad(format!("Notes are at most {NOTES_MAX} characters.")));
    }
    Ok((title.to_string(), notes.to_string()))
}

fn project_of(project: Option<&str>) -> Option<String> {
    project
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

fn room(items: &[Todo]) -> Result<(), Refusal> {
    if items.iter().filter(|t| t.open()).count() >= MOST_OPEN {
        return Err(bad(format!(
            "There are {MOST_OPEN} open items already. Finish or delete one first."
        )));
    }
    Ok(())
}

fn find(items: &mut [Todo], id: u64) -> Result<&mut Todo, Refusal> {
    items.iter_mut().find(|t| t.id == id).ok_or(missing(id))
}

fn place(items: &mut [Todo], id: u64, index: usize) {
    let Some(project) = items.iter().find(|t| t.id == id).map(|t| t.project.clone()) else {
        return;
    };
    let mut line: Vec<(u64, u64)> = items
        .iter()
        .filter(|t| t.id != id && t.open() && t.project == project)
        .map(|t| (t.order, t.id))
        .collect();
    line.sort();
    let mut ids: Vec<u64> = line.into_iter().map(|(_, id)| id).collect();
    ids.insert(index.min(ids.len()), id);
    for t in items.iter_mut() {
        if let Some(at) = ids.iter().position(|i| *i == t.id) {
            t.order = at as u64;
        }
    }
}

fn kept(todo: &Todo, now: DateTime<Local>) -> bool {
    let cutoff = now - Duration::days(KEEP_DONE_DAYS);
    todo.state != State::Done
        || todo
            .done_at
            .as_deref()
            .and_then(when)
            .is_none_or(|done| done >= cutoff)
}

// Dispatch reads `order` as the place counted from the top, so a finish, delete or move must not
// leave a gap behind it.
fn tidy(items: &mut Vec<Todo>, now: DateTime<Local>) {
    items.retain(|t| kept(t, now));
    let mut line: Vec<(Option<String>, u64, u64)> = items
        .iter()
        .filter(|t| t.open())
        .map(|t| (t.project.clone(), t.order, t.id))
        .collect();
    line.sort();
    let mut at = 0;
    for (i, (project, _, id)) in line.iter().enumerate() {
        if i > 0 && line[i - 1].0 != *project {
            at = 0;
        }
        if let Some(t) = items.iter_mut().find(|t| t.id == *id) {
            t.order = at;
        }
        at += 1;
    }
}

// Items saved before last_by was kept have only started or note_run, and back then only the
// person could start a To do item.
fn starter_of_old_items(items: &mut [Todo]) {
    for todo in items.iter_mut().filter(|t| t.last_by.is_none()) {
        todo.last_by = match (&todo.started, &todo.note_run) {
            (Some(started), _) => Some(started.by),
            (None, Some(_)) => Some(By::You),
            (None, None) => None,
        };
    }
}

fn reword(items: &mut [Todo], id: u64, title: &str, notes: &str) -> Result<(), Refusal> {
    let (title, notes) = words(title, notes)?;
    let todo = find(items, id)?;
    todo.title = title;
    todo.notes = notes;
    Ok(())
}

fn rehome(items: &mut [Todo], id: u64, project: Option<String>) -> Result<(), Refusal> {
    let todo = find(items, id)?;
    if todo.project != project {
        todo.project = project;
        place(items, id, usize::MAX);
    }
    Ok(())
}

fn reorder(items: &mut [Todo], id: u64, index: usize) -> Result<(), Refusal> {
    if !find(items, id)?.open() {
        return Err(bad(format!(
            "{} is done, so it has no place in the order.",
            label(id)
        )));
    }
    place(items, id, index);
    Ok(())
}

fn finish(items: &mut [Todo], id: u64, at: DateTime<Local>) -> Result<(), Refusal> {
    let todo = find(items, id)?;
    if todo.state != State::Done {
        todo.state = State::Done;
        todo.done_at = Some(at.to_rfc3339());
        todo.note.clear();
        todo.note_run = None;
    }
    Ok(())
}

fn put_back(items: &mut [Todo], id: u64) -> Result<(), Refusal> {
    match find(items, id)?.state {
        State::Open => return Ok(()),
        State::Done => room(items)?,
        State::Started => {}
    }
    let todo = find(items, id)?;
    todo.state = State::Open;
    todo.started = None;
    todo.done_at = None;
    todo.note.clear();
    todo.note_run = None;
    place(items, id, 0);
    Ok(())
}

fn apply(
    items: &mut [Todo],
    id: u64,
    change: &Update,
    by: By,
    at: DateTime<Local>,
) -> Result<(), Refusal> {
    let todo = find(items, id)?;
    let title = change.title.clone().unwrap_or_else(|| todo.title.clone());
    let notes = change.notes.clone().unwrap_or_else(|| todo.notes.clone());
    reword(items, id, &title, &notes)?;
    if let Some(project) = &change.project {
        rehome(items, id, project_of(Some(project)))?;
    }
    if change.done == Some(false) {
        put_back(items, id)?;
    }
    if let Some(index) = change.order {
        reorder(items, id, index)?;
    }
    if change.done == Some(true) {
        finish(items, id, at)?;
    }
    find(items, id)?.by = by;
    Ok(())
}

fn startable(todo: &Todo, ended: bool) -> Result<(), Refusal> {
    let session_ended = ended && todo.started.as_ref().is_some_and(|s| s.session.is_some());
    match todo.state {
        State::Open => Ok(()),
        State::Started if session_ended => Ok(()),
        State::Started => Err(Refusal::Taken(format!(
            "{} is started already",
            label(todo.id)
        ))),
        State::Done => Err(Refusal::Taken(format!("{} is done", label(todo.id)))),
    }
}

impl Todos {
    pub fn load(file: PathBuf) -> Todos {
        let read = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
            Err(e) => Err(e.to_string()),
        };
        let mut stored = read.unwrap_or_else(|e| {
            // Starting empty would overwrite every item at the next save.
            let aside = file.with_extension("json.bad");
            tracing::warn!(error = %e, "{} cannot be read; moved to {}", file.display(), aside.display());
            if let Err(e) = std::fs::rename(&file, &aside) {
                tracing::error!(error = %e, "{} could not be moved to {}", file.display(), aside.display());
            }
            Stored::default()
        });
        tidy(&mut stored.items, Local::now());
        starter_of_old_items(&mut stored.items);
        let past = stored.items.iter().map(|t| t.id).max().unwrap_or(0);
        stored.next = stored.next.max(past + 1);
        Todos {
            file,
            all: Mutex::new(stored),
            starting: Mutex::default(),
        }
    }

    // Nothing changes when it cannot be written down.
    fn change<T>(
        &self,
        now: DateTime<Local>,
        edit: impl FnOnce(&mut Stored) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let mut all = self.all.lock().expect("todos lock");
        let mut next = all.clone();
        let out = edit(&mut next)?;
        tidy(&mut next.items, now);
        if next != *all {
            let bytes =
                serde_json::to_vec_pretty(&next).map_err(|e| Refusal::Unsaved(e.to_string()))?;
            crate::dispatch::write_private(&self.file, &bytes).map_err(|e| {
                Refusal::Unsaved(format!("could not save {}: {e}", self.file.display()))
            })?;
            *all = next;
        }
        Ok(out)
    }

    fn changed(
        &self,
        id: u64,
        now: DateTime<Local>,
        edit: impl FnOnce(&mut Vec<Todo>) -> Result<(), Refusal>,
    ) -> Result<Todo, Refusal> {
        self.change(now, |s| {
            edit(&mut s.items)?;
            Ok(find(&mut s.items, id)?.clone())
        })
    }

    pub fn list(&self) -> Vec<Todo> {
        let now = Local::now();
        let all = self.all.lock().expect("todos lock");
        all.items.iter().filter(|t| kept(t, now)).cloned().collect()
    }

    pub fn get(&self, id: u64) -> Option<Todo> {
        self.list().into_iter().find(|t| t.id == id)
    }

    pub fn for_ai(&self) -> Vec<Todo> {
        let mut open: Vec<Todo> = self
            .list()
            .into_iter()
            .filter(|t| t.state == State::Open && matches!(t.last_by, None | Some(By::Ai)))
            .collect();
        open.sort_by(|a, b| (&a.project, a.order).cmp(&(&b.project, b.order)));
        open
    }

    pub fn add(
        &self,
        project: Option<&str>,
        title: &str,
        notes: &str,
        by: By,
        at: DateTime<Local>,
    ) -> Result<Todo, Refusal> {
        let (title, notes) = words(title, notes)?;
        self.change(at, |s| {
            room(&s.items)?;
            let id = s.next;
            s.next += 1;
            s.items.push(Todo {
                id,
                project: project_of(project),
                title,
                notes,
                by,
                at: at.to_rfc3339(),
                order: 0,
                state: State::Open,
                started: None,
                last_by: None,
                note: String::new(),
                note_run: None,
                done_at: None,
            });
            place(&mut s.items, id, usize::MAX);
            Ok(find(&mut s.items, id)?.clone())
        })
    }

    pub fn edit(
        &self,
        id: u64,
        title: &str,
        notes: &str,
        project: Option<&str>,
    ) -> Result<Todo, Refusal> {
        let project = project_of(project);
        self.changed(id, Local::now(), |items| {
            reword(items, id, title, notes)?;
            rehome(items, id, project)
        })
    }

    pub fn move_to(&self, id: u64, index: usize) -> Result<Todo, Refusal> {
        self.changed(id, Local::now(), |items| reorder(items, id, index))
    }

    pub fn done(&self, id: u64, at: DateTime<Local>) -> Result<Todo, Refusal> {
        self.changed(id, at, |items| finish(items, id, at))
    }

    pub fn reopen(&self, id: u64) -> Result<Todo, Refusal> {
        self.changed(id, Local::now(), |items| put_back(items, id))
    }

    pub fn update(
        &self,
        id: u64,
        change: &Update,
        by: By,
        at: DateTime<Local>,
    ) -> Result<Todo, Refusal> {
        self.changed(id, at, |items| apply(items, id, change, by, at))
    }

    pub fn updated(
        &self,
        id: u64,
        change: &Update,
        by: By,
        at: DateTime<Local>,
    ) -> Result<Todo, Refusal> {
        let mut items = self.list();
        apply(&mut items, id, change, by, at)?;
        tidy(&mut items, at);
        Ok(find(&mut items, id)?.clone())
    }

    pub fn may_add(&self, title: &str, notes: &str) -> Result<(), Refusal> {
        words(title, notes)?;
        room(&self.list())
    }

    pub fn delete(&self, id: u64) -> Result<Todo, Refusal> {
        self.change(Local::now(), |s| {
            let at = s.items.iter().position(|t| t.id == id).ok_or(missing(id))?;
            Ok(s.items.remove(at))
        })
    }

    pub fn hold(&self, id: u64) -> Result<Hold<'_>, Refusal> {
        let mut starting = self.starting.lock().expect("todos starting lock");
        if !starting.insert(id) {
            return Err(Refusal::Taken(format!("{} is starting already", label(id))));
        }
        Ok(Hold { todos: self, id })
    }

    pub fn may_start(&self, id: u64, ended: bool) -> Result<(), Refusal> {
        startable(&self.get(id).ok_or(missing(id))?, ended)
    }

    pub fn start_session(
        &self,
        id: u64,
        by: By,
        machine: &str,
        session: &str,
        ended: bool,
        at: DateTime<Local>,
    ) -> Result<Todo, Refusal> {
        self.start(
            id,
            at,
            ended,
            Started {
                by,
                session: Some(session.to_string()),
                machine: Some(machine.to_string()),
                run: None,
                at: at.to_rfc3339(),
            },
        )
    }

    pub fn start_run(
        &self,
        id: u64,
        by: By,
        run: &str,
        ended: bool,
        at: DateTime<Local>,
    ) -> Result<Todo, Refusal> {
        self.start(
            id,
            at,
            ended,
            Started {
                by,
                session: None,
                machine: None,
                run: Some(run.to_string()),
                at: at.to_rfc3339(),
            },
        )
    }

    fn start(
        &self,
        id: u64,
        at: DateTime<Local>,
        ended: bool,
        started: Started,
    ) -> Result<Todo, Refusal> {
        self.changed(id, at, |items| {
            let todo = find(items, id)?;
            startable(todo, ended)?;
            todo.state = State::Started;
            todo.last_by = Some(started.by);
            todo.started = Some(started);
            todo.note.clear();
            todo.note_run = None;
            Ok(())
        })
    }

    pub fn run_ended(
        &self,
        run: &str,
        end: RunEnd,
        at: DateTime<Local>,
    ) -> Result<Option<Todo>, Refusal> {
        self.change(at, |s| {
            let Some(todo) = s.items.iter_mut().find(|t| {
                t.state == State::Started
                    && t.started.as_ref().and_then(|s| s.run.as_deref()) == Some(run)
            }) else {
                return Ok(None);
            };
            let id = todo.id;
            let note = match end {
                RunEnd::Well => {
                    todo.state = State::Done;
                    todo.done_at = Some(at.to_rfc3339());
                    return Ok(Some(todo.clone()));
                }
                RunEnd::FailedAt(step) => format!("The run failed at {step}"),
                RunEnd::Dropped => "The run was dropped".to_string(),
            };
            todo.state = State::Open;
            todo.started = None;
            todo.note = note;
            todo.note_run = Some(run.to_string());
            place(&mut s.items, id, 0);
            Ok(Some(find(&mut s.items, id)?.clone()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const P: &str = "hp:/r/app";
    const Q: &str = "mini:/Users/h/feedgest";

    // Loading, listing and most changes prune against the wall clock, so test times stay near it.
    fn at(minute: i64) -> DateTime<Local> {
        static START: std::sync::LazyLock<DateTime<Local>> = std::sync::LazyLock::new(Local::now);
        *START + Duration::minutes(minute)
    }

    fn store(dir: &tempfile::TempDir) -> Todos {
        Todos::load(dir.path().join("todos.json"))
    }

    fn add(todos: &Todos, project: Option<&str>, title: &str) -> u64 {
        todos.add(project, title, "", By::You, at(0)).unwrap().id
    }

    fn titles(todos: &Todos, project: Option<&str>) -> Vec<String> {
        let mut open: Vec<Todo> = todos
            .list()
            .into_iter()
            .filter(|t| t.open() && t.project.as_deref() == project)
            .collect();
        open.sort_by_key(|t| t.order);
        open.into_iter().map(|t| t.title).collect()
    }

    fn bad(r: Result<Todo, Refusal>) -> String {
        match r {
            Err(Refusal::Bad(m)) => m,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn ids_are_never_given_again_after_a_delete_and_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        assert_eq!(add(&todos, Some(P), "One"), 1);
        assert_eq!(add(&todos, Some(P), "Two"), 2);
        todos.delete(2).unwrap();
        let todos = store(&dir);
        assert_eq!(titles(&todos, Some(P)), ["One"]);
        assert_eq!(add(&todos, Some(P), "Three"), 3);
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("todos.json")).unwrap()).unwrap();
        assert_eq!(saved["next"], 4);
        assert_eq!(saved["items"].as_array().unwrap().len(), 2);
        assert_eq!(
            todos.delete(2),
            Err(Refusal::Missing("TODO-2 is not there any more".into()))
        );
    }

    #[test]
    fn items_go_in_at_the_bottom_of_their_project_and_move_within_it() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        add(&todos, Some(Q), "X");
        let b = add(&todos, Some(P), "B");
        let c = add(&todos, Some(P), "C");
        add(&todos, None, "Loose");
        assert_eq!(titles(&todos, Some(P)), ["A", "B", "C"]);
        todos.move_to(c, 0).unwrap();
        assert_eq!(titles(&todos, Some(P)), ["C", "A", "B"]);
        todos.move_to(c, 99).unwrap();
        assert_eq!(titles(&todos, Some(P)), ["A", "B", "C"]);
        todos.move_to(a, 1).unwrap();
        assert_eq!(titles(&todos, Some(P)), ["B", "A", "C"]);
        assert_eq!(titles(&todos, Some(Q)), ["X"]);
        assert_eq!(titles(&todos, None), ["Loose"]);
        todos.done(b, at(1)).unwrap();
        assert!(todos.move_to(b, 0).is_err());
        assert_eq!(titles(&store(&dir), Some(P)), ["A", "C"]);
    }

    #[test]
    fn an_edit_changes_the_words_and_a_new_project_puts_it_at_the_bottom_there() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        add(&todos, Some(Q), "X");
        let edited = todos.edit(a, "  A again ", " why\n", Some(Q)).unwrap();
        assert_eq!(edited.title, "A again");
        assert_eq!(edited.notes, "why");
        assert_eq!(titles(&todos, Some(Q)), ["X", "A again"]);
        assert!(titles(&todos, Some(P)).is_empty());
        todos.edit(a, "A again", "", Some("  ")).unwrap();
        assert_eq!(titles(&todos, None), ["A again"]);
        assert!(matches!(
            todos.edit(9, "Nope", "", None),
            Err(Refusal::Missing(_))
        ));
    }

    #[test]
    fn titles_notes_and_the_number_open_have_limits() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let blank = |t: &str| bad(todos.add(Some(P), t, "", By::You, at(0)));
        assert_eq!(blank("   "), "A to do needs a title.");
        assert_eq!(blank("One\nTwo"), "A title is one line.");
        assert_eq!(
            blank(&"é".repeat(201)),
            "A title is at most 200 characters."
        );
        let notes = "n".repeat(8001);
        assert_eq!(
            bad(todos.add(Some(P), "Fine", &notes, By::You, at(0))),
            "Notes are at most 8000 characters."
        );
        let kept = todos
            .add(
                Some(P),
                &format!(" {} ", "é".repeat(200)),
                &format!("\n{}\n", "n".repeat(8000)),
                By::Dispatch,
                at(0),
            )
            .unwrap();
        assert_eq!(kept.title.chars().count(), 200);
        assert_eq!(kept.notes.len(), 8000);
        assert_eq!(kept.by, By::Dispatch);
        assert_eq!(
            bad(todos.edit(kept.id, "", "", Some(P))),
            "A to do needs a title."
        );
        for n in 1..200 {
            add(&todos, None, &format!("Item {n}"));
        }
        assert_eq!(
            bad(todos.add(None, "One too many", "", By::You, at(0))),
            "There are 200 open items already. Finish or delete one first."
        );
        todos.done(kept.id, at(1)).unwrap();
        let last = add(&todos, None, "Fits again");
        assert_eq!(
            bad(todos.reopen(kept.id)),
            "There are 200 open items already. Finish or delete one first."
        );
        todos.delete(last).unwrap();
        todos.reopen(kept.id).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("todos.json"), "{ not json").unwrap();
        assert!(store(&dir).list().is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("todos.json.bad")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn the_file_is_private_and_a_failed_write_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        add(&todos, Some(P), "One");
        let mode = std::fs::metadata(dir.path().join("todos.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);

        std::fs::write(dir.path().join("not-a-folder"), "").unwrap();
        let lost = Todos::load(dir.path().join("not-a-folder").join("todos.json"));
        assert!(matches!(
            lost.add(Some(P), "One", "", By::You, at(0)),
            Err(Refusal::Unsaved(_))
        ));
        assert!(lost.list().is_empty());
    }

    #[test]
    fn done_items_are_kept_thirty_days() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let old = add(&todos, Some(P), "Old");
        let recent = add(&todos, Some(P), "Recent");
        todos.done(old, at(0)).unwrap();
        todos.done(recent, at(0) + Duration::days(2)).unwrap();
        todos
            .add(Some(Q), "Later", "", By::You, at(0) + Duration::days(31))
            .unwrap();
        let ids: Vec<u64> = store(&dir).list().iter().map(|t| t.id).collect();
        assert_eq!(ids, [recent, 3]);
        let kept = todos.get(recent).unwrap();
        assert_eq!(kept.state, State::Done);
        assert_eq!(
            kept.done_at.as_deref(),
            Some((at(0) + Duration::days(2)).to_rfc3339().as_str())
        );
    }

    #[test]
    fn reopening_puts_it_back_at_the_top() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        add(&todos, Some(P), "A");
        let b = add(&todos, Some(P), "B");
        todos.done(b, at(1)).unwrap();
        assert_eq!(titles(&todos, Some(P)), ["A"]);
        let back = todos.reopen(b).unwrap();
        assert_eq!(back.state, State::Open);
        assert_eq!(back.done_at, None);
        assert_eq!(titles(&todos, Some(P)), ["B", "A"]);

        let c = add(&todos, Some(P), "C");
        todos
            .start_session(c, By::You, "hp", "hp-app", false, at(2))
            .unwrap();
        let back = todos.reopen(c).unwrap();
        assert_eq!(back.state, State::Open);
        assert_eq!(back.started, None);
        assert_eq!(titles(&store(&dir), Some(P)), ["C", "B", "A"]);
    }

    #[test]
    fn a_start_is_refused_for_an_item_already_started_or_done() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        let started = todos
            .start_session(a, By::You, "hp", "hp-app", false, at(5))
            .unwrap();
        assert_eq!(started.state, State::Started);
        assert_eq!(
            started.started,
            Some(Started {
                by: By::You,
                session: Some("hp-app".into()),
                machine: Some("hp".into()),
                run: None,
                at: at(5).to_rfc3339(),
            })
        );
        assert_eq!(
            todos.start_run(a, By::You, "r1", false, at(6)),
            Err(Refusal::Taken("TODO-1 is started already".into()))
        );
        assert!(matches!(
            todos.start_session(a, By::You, "hp", "hp-app-2", false, at(6)),
            Err(Refusal::Taken(_))
        ));
        let b = add(&todos, Some(P), "B");
        todos.start_run(b, By::You, "r2", false, at(7)).unwrap();
        assert!(matches!(
            todos.start_run(b, By::You, "r3", false, at(8)),
            Err(Refusal::Taken(_))
        ));
        assert_eq!(
            store(&dir).get(b).unwrap().started.unwrap().run.as_deref(),
            Some("r2")
        );
        todos.done(b, at(9)).unwrap();
        assert_eq!(
            todos.start_session(b, By::You, "hp", "hp-app", false, at(10)),
            Err(Refusal::Taken("TODO-2 is done".into()))
        );
        assert!(matches!(
            todos.start_run(7, By::You, "r4", false, at(10)),
            Err(Refusal::Missing(_))
        ));
    }

    #[test]
    fn an_item_being_started_cannot_be_started_again_until_that_start_is_over() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        let b = add(&todos, Some(P), "B");
        let first = todos.hold(a).unwrap();
        assert_eq!(
            todos.hold(a).err(),
            Some(Refusal::Taken("TODO-1 is starting already".into()))
        );
        let other = todos.hold(b).unwrap();
        drop(first);
        drop(other);
        assert!(todos.hold(a).is_ok());
    }

    #[test]
    fn an_item_whose_session_ended_can_start_again() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        todos
            .start_session(a, By::You, "hp", "hp-app", false, at(1))
            .unwrap();
        assert!(matches!(todos.may_start(a, false), Err(Refusal::Taken(_))));
        assert_eq!(todos.may_start(a, true), Ok(()));
        let again = todos
            .start_session(a, By::You, "hp", "hp-app-2", true, at(2))
            .unwrap();
        let started = again.started.unwrap();
        assert_eq!(started.session.as_deref(), Some("hp-app-2"));
        assert_eq!(started.at, at(2).to_rfc3339());

        let b = add(&todos, Some(P), "B");
        todos.start_run(b, By::You, "r1", false, at(3)).unwrap();
        assert!(
            matches!(todos.may_start(b, true), Err(Refusal::Taken(_))),
            "a run is not a session that ended"
        );
        todos.done(a, at(4)).unwrap();
        assert_eq!(
            todos.may_start(a, true),
            Err(Refusal::Taken("TODO-1 is done".into()))
        );
        assert!(matches!(
            todos.may_start(9, false),
            Err(Refusal::Missing(_))
        ));
    }

    #[test]
    fn a_run_that_ends_well_finishes_the_item() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        todos.start_run(a, By::You, "r1", false, at(1)).unwrap();
        let done = todos.run_ended("r1", RunEnd::Well, at(9)).unwrap().unwrap();
        assert_eq!(done.state, State::Done);
        assert_eq!(done.done_at, Some(at(9).to_rfc3339()));
        assert_eq!(todos.run_ended("r1", RunEnd::Well, at(10)), Ok(None));
        assert_eq!(todos.run_ended("other", RunEnd::Dropped, at(10)), Ok(None));
    }

    #[test]
    fn a_run_that_fails_or_is_dropped_puts_the_item_back_first_with_a_note() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        add(&todos, Some(P), "A");
        let b = add(&todos, Some(P), "B");
        let c = add(&todos, Some(P), "C");
        todos.start_run(b, By::You, "r1", false, at(1)).unwrap();
        todos.start_run(c, By::You, "r2", false, at(1)).unwrap();

        let failed = todos
            .run_ended("r1", RunEnd::FailedAt("Review".into()), at(9))
            .unwrap()
            .unwrap();
        assert_eq!(failed.state, State::Open);
        assert_eq!(failed.started, None);
        assert_eq!(failed.note, "The run failed at Review");
        assert_eq!(failed.note_run.as_deref(), Some("r1"));
        assert_eq!(titles(&todos, Some(P)), ["B", "A", "C"]);

        let dropped = todos
            .run_ended("r2", RunEnd::Dropped, at(9))
            .unwrap()
            .unwrap();
        assert_eq!(dropped.note, "The run was dropped");
        assert_eq!(dropped.note_run.as_deref(), Some("r2"));
        assert_eq!(titles(&store(&dir), Some(P)), ["C", "B", "A"]);

        let again = todos.start_run(b, By::You, "r3", false, at(10)).unwrap();
        assert_eq!(again.note, "");
        assert_eq!(again.note_run, None);

        let finished = todos.done(c, at(11)).unwrap();
        assert_eq!(finished.state, State::Done);
        assert_eq!(finished.note, "");
        assert_eq!(finished.note_run, None);
    }

    fn orders(todos: &Todos, project: Option<&str>) -> Vec<(String, u64)> {
        let mut open: Vec<Todo> = todos
            .list()
            .into_iter()
            .filter(|t| t.open() && t.project.as_deref() == project)
            .collect();
        open.sort_by_key(|t| t.order);
        open.into_iter().map(|t| (t.title, t.order)).collect()
    }

    fn pairs(titles: &[&str]) -> Vec<(String, u64)> {
        titles
            .iter()
            .enumerate()
            .map(|(at, t)| (t.to_string(), at as u64))
            .collect()
    }

    #[test]
    fn open_items_are_numbered_from_the_top_after_a_finish_a_delete_a_move_and_a_run() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let x = add(&todos, Some(Q), "X");
        let ids: Vec<u64> = ["A", "B", "C", "D", "E", "F", "G"]
            .iter()
            .map(|t| add(&todos, Some(P), t))
            .collect();
        let [a, _, c, d, e, _, _] = ids[..] else {
            unreachable!()
        };
        todos.done(a, at(1)).unwrap();
        assert_eq!(
            orders(&todos, Some(P)),
            pairs(&["B", "C", "D", "E", "F", "G"])
        );
        todos.delete(c).unwrap();
        assert_eq!(orders(&todos, Some(P)), pairs(&["B", "D", "E", "F", "G"]));
        todos.edit(d, "D", "", Some(Q)).unwrap();
        assert_eq!(orders(&todos, Some(P)), pairs(&["B", "E", "F", "G"]));
        todos.delete(x).unwrap();
        assert_eq!(orders(&todos, Some(Q)), pairs(&["D"]));
        todos.start_run(e, By::You, "r1", false, at(2)).unwrap();
        todos.run_ended("r1", RunEnd::Well, at(3)).unwrap();
        assert_eq!(orders(&store(&dir), Some(P)), pairs(&["B", "F", "G"]));

        let to = |order: usize| Update {
            order: Some(order),
            ..Update::default()
        };
        let g = ids[6];
        todos.update(g, &to(1), By::Dispatch, at(4)).unwrap();
        assert_eq!(orders(&todos, Some(P)), pairs(&["B", "G", "F"]));
        let f = ids[5];
        todos.update(f, &to(0), By::Dispatch, at(5)).unwrap();
        assert_eq!(orders(&todos, Some(P)), pairs(&["F", "B", "G"]));
    }

    #[test]
    fn done_items_older_than_thirty_days_are_not_listed_or_kept_after_a_load() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let old = add(&todos, Some(P), "Old");
        let recent = add(&todos, Some(P), "Recent");
        todos.done(old, Local::now() - Duration::days(31)).unwrap();
        todos
            .done(recent, Local::now() - Duration::days(29))
            .unwrap();
        let listed: Vec<u64> = todos.list().iter().map(|t| t.id).collect();
        assert_eq!(listed, [recent]);
        assert_eq!(todos.get(old), None);

        let loaded = store(&dir);
        let kept: Vec<u64> = loaded
            .all
            .lock()
            .unwrap()
            .items
            .iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(kept, [recent]);
    }

    #[test]
    fn a_file_that_cannot_be_read_for_another_reason_is_set_aside_and_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("todos.json");
        std::fs::create_dir(&file).unwrap();
        std::fs::write(file.join("keep"), "mine").unwrap();
        let todos = store(&dir);
        assert!(todos.list().is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("todos.json.bad").join("keep")).unwrap(),
            "mine"
        );
        add(&todos, Some(P), "New");
        assert_eq!(titles(&store(&dir), Some(P)), ["New"]);

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("todos.json");
        add(&store(&dir), Some(P), "Earlier");
        let saved = std::fs::read(&file).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&file).is_ok() {
            return;
        }
        let todos = store(&dir);
        assert!(todos.list().is_empty());
        add(&todos, Some(P), "New");
        let aside = dir.path().join("todos.json.bad");
        std::fs::set_permissions(&aside, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read(&aside).unwrap(), saved);
    }

    #[test]
    fn an_update_changes_only_what_it_names_and_says_who_made_it() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = todos.add(Some(P), "A", "Notes", By::You, at(0)).unwrap().id;
        add(&todos, Some(P), "B");
        let c = add(&todos, Some(P), "C");
        let change = |json: serde_json::Value| -> Update { serde_json::from_value(json).unwrap() };

        let renamed = todos
            .update(
                a,
                &change(serde_json::json!({ "title": "A again" })),
                By::Dispatch,
                at(1),
            )
            .unwrap();
        assert_eq!(
            (renamed.title.as_str(), renamed.notes.as_str(), renamed.by),
            ("A again", "Notes", By::Dispatch)
        );
        todos
            .update(
                c,
                &change(serde_json::json!({ "order": 0 })),
                By::Dispatch,
                at(1),
            )
            .unwrap();
        assert_eq!(titles(&todos, Some(P)), ["C", "A again", "B"]);

        let loose = todos
            .update(
                a,
                &change(serde_json::json!({ "project": "", "done": true })),
                By::Dispatch,
                at(2),
            )
            .unwrap();
        assert_eq!((loose.project, loose.state), (None, State::Done));
        assert!(matches!(
            todos.update(
                a,
                &change(serde_json::json!({ "order": 0 })),
                By::Dispatch,
                at(3)
            ),
            Err(Refusal::Bad(_))
        ));
        todos
            .update(
                a,
                &change(serde_json::json!({ "project": P, "done": false, "order": 1 })),
                By::Dispatch,
                at(3),
            )
            .unwrap();
        assert_eq!(titles(&store(&dir), Some(P)), ["C", "A again", "B"]);

        let before = todos.list();
        let seen = todos
            .updated(
                a,
                &change(serde_json::json!({ "title": "Not yet" })),
                By::Dispatch,
                at(4),
            )
            .unwrap();
        assert_eq!(seen.title, "Not yet");
        assert_eq!(todos.list(), before, "a look ahead saves nothing");
        assert!(change(serde_json::json!({})).is_empty());
    }

    #[test]
    fn a_failed_run_keeps_who_started_it() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(P), "A");
        let b = add(&todos, Some(P), "B");
        let c = add(&todos, Some(P), "C");
        let d = add(&todos, Some(P), "D");
        todos.start_run(b, By::You, "r1", false, at(1)).unwrap();
        todos.start_run(c, By::Ai, "r2", false, at(1)).unwrap();
        todos.start_run(d, By::Ai, "r3", false, at(1)).unwrap();
        todos
            .run_ended("r1", RunEnd::FailedAt("Review".into()), at(2))
            .unwrap();
        todos.run_ended("r2", RunEnd::Dropped, at(3)).unwrap();
        assert_eq!(todos.get(b).unwrap().last_by, Some(By::You));
        assert_eq!(
            store(&dir).get(c).unwrap().last_by,
            Some(By::Ai),
            "it is saved"
        );
        let ids: Vec<u64> = todos.for_ai().iter().map(|t| t.id).collect();
        assert_eq!(ids, [c, a], "never the person's B, never D while it runs");
        assert_eq!(serde_json::to_value(By::Ai).unwrap(), "ai");
    }

    #[test]
    fn an_item_saved_before_who_started_it_was_kept_stays_the_persons() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let running = add(&todos, Some(P), "Running");
        let failed = add(&todos, Some(P), "Failed");
        let session = add(&todos, Some(P), "Session");
        let fresh = add(&todos, Some(P), "Fresh");
        todos
            .start_run(running, By::You, "r1", false, at(1))
            .unwrap();
        todos
            .start_run(failed, By::You, "r0", false, at(1))
            .unwrap();
        todos.run_ended("r0", RunEnd::Dropped, at(2)).unwrap();
        todos
            .start_session(session, By::You, "hp", "hp-app", false, at(2))
            .unwrap();
        let file = dir.path().join("todos.json");
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for item in saved["items"].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("last_by");
        }
        std::fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();

        let todos = store(&dir);
        todos.run_ended("r1", RunEnd::Dropped, at(3)).unwrap();
        todos.reopen(session).unwrap();
        let ids: Vec<u64> = todos.for_ai().iter().map(|t| t.id).collect();
        assert_eq!(ids, [fresh], "only the item nobody started");
        assert_eq!(todos.get(failed).unwrap().last_by, Some(By::You));
    }

    #[test]
    fn who_last_started_it_outlasts_edits_moves_and_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let todos = store(&dir);
        let a = add(&todos, Some(Q), "A");
        let b = add(&todos, Some(P), "B");
        let c = add(&todos, Some(P), "C");
        let loose = add(&todos, None, "Loose");
        assert_eq!(todos.get(a).unwrap().last_by, None);
        todos
            .start_session(b, By::Dispatch, "hp", "app-2", false, at(1))
            .unwrap();
        todos.edit(b, "B again", "", Some(P)).unwrap();
        todos.move_to(b, 1).unwrap();
        todos.done(b, at(2)).unwrap();
        todos.reopen(b).unwrap();
        let back = todos.get(b).unwrap();
        assert_eq!(
            (back.state, back.last_by),
            (State::Open, Some(By::Dispatch))
        );
        let saved = serde_json::to_value(todos.get(a).unwrap()).unwrap();
        assert!(saved.get("last_by").is_none(), "{saved}");
        let ids: Vec<u64> = todos.for_ai().iter().map(|t| t.id).collect();
        assert_eq!(
            ids,
            [loose, c, a],
            "by project, then place, Dispatch's B left out"
        );
    }
}
