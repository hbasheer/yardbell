use crate::dispatch::{bare, bullet, clip, is_marker, unframed, value_of, Refusal};
use crate::pipeline::prompts::says_nothing;
use chrono::{DateTime, Duration, Local};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const ID_LEN: usize = 8;
const KEEP_DAYS: i64 = 90;
const UNDO_SECONDS: i64 = 30;
const MAX_LISTED: usize = 20;
const TITLE_MAX: usize = 100;
const TODO_NOTES_MAX: usize = 8000;
// What formats a text in Linear, and what ends a link in one.
const MARKS: [char; 11] = ['\\', '`', '*', '_', '[', ']', '<', '>', '#', '|', '~'];
const LINK_ENDS: [char; 12] = ['\\', '`', '*', '[', ']', '<', '>', '(', ')', '|', '"', '\''];
pub const LINE: &str = "work you noticed but did not do, one line for each, with urgent at its \
start when it cannot wait";
pub(crate) const HEADS: [&str; 4] = ["follow-up", "follow-ups", "follow up", "follow ups"];
const ASK: &str = "Work that you notice but do not do: list it at the end of your last message \
under \"Follow-ups:\", only when there is any, with \"Urgent:\" before one that cannot wait.";
const CUT_SHORT: &str = "Yardbell stopped before it was done with this one. Look whether it \
arrived before you choose again.";
const LISTED_AGAIN: &str = "You sent it back, and the agent lists it again.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Now,
    Ticket,
    Later,
    Drop,
    Todo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Run {
        run: String,
        pipeline: String,
        name: String,
    },
    // A name can be used again, so the time it started is part of which session it is.
    Session {
        conversation: String,
        machine: String,
        name: String,
        since: String,
    },
}

// What the agent worked on when it found it, kept for when the run or session is gone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ticket: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ticket_url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub branch: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pull: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub machine: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Made {
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowUp {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub urgent: bool,
    pub from: Source,
    #[serde(default)]
    pub work: Work,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<Choice>,
    // What it was before the choice, for when that is undone or fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<Choice>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decided: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub busy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Made>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    // Kept after a delete so the agent's same line is never asked again, and shown nowhere.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub deleted: String,
}

impl FollowUp {
    pub fn open(&self) -> bool {
        matches!(self.choice, None | Some(Choice::Later))
    }

    pub fn presses(&self) -> bool {
        self.urgent && self.choice.is_none()
    }

    // A dropped one stays on its card for a moment, so a slip can be undone there.
    pub fn on_card(&self, now: DateTime<Local>) -> bool {
        self.choice != Some(Choice::Drop)
            || when(&self.decided).is_some_and(|d| now - d < Duration::seconds(UNDO_SECONDS))
    }

    fn go_back(&mut self, note: &str) {
        self.choice = self.was.take();
        self.decided.clear();
        self.busy = false;
        self.note = note.into();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub text: String,
    pub at: String,
}

fn when(stamp: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|at| at.with_timezone(&Local))
}

fn key(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").trim_end_matches(['.', '!']).to_lowercase()
}

fn marked(text: &str) -> (bool, String) {
    let text = text.trim();
    let start = text.find(char::is_alphanumeric).unwrap_or(0);
    let (word, rest) = match text[start..].split_at_checked("urgent".len()) {
        Some(split) => split,
        None => return (false, text.to_string()),
    };
    let goes_on = rest.chars().next().is_some_and(char::is_alphanumeric);
    if goes_on || !word.eq_ignore_ascii_case("urgent") {
        return (false, text.to_string());
    }
    let left = rest.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, ':' | '*' | '_' | ')' | ']' | '-' | ',' | '.' | '!')
    });
    match left.is_empty() {
        true => (false, text.to_string()),
        false => (true, left.to_string()),
    }
}

pub fn worded(text: &str) -> String {
    match marked(text) {
        (true, text) => format!("Urgent: {text}"),
        (false, text) => text,
    }
}

fn heading<'a>(line: &'a str, heads: &[&'static str]) -> Option<(&'static str, &'a str)> {
    let line = bare(bullet(line).unwrap_or(line));
    let (name, rest) = line.split_once(':').unwrap_or((line, ""));
    let name = match name.split_once('(') {
        Some((name, remark)) if remark.trim_end().ends_with(')') => name,
        _ => name,
    };
    let head = heads
        .iter()
        .copied()
        .find(|h| bare(name).eq_ignore_ascii_case(h))?;
    Some((head, bare(rest)))
}

struct List {
    bullets: bool,
    indent: Option<usize>,
    any: bool,
    gap: bool,
}

// None without such a list, which says nothing about what the agent listed before.
pub fn taken(text: &str) -> Option<(Vec<String>, String)> {
    listed(text, &HEADS, &crate::deploy_steps::parse::HEADS)
}

// A message can end with more than one list, so each list ends at another list's heading.
pub fn listed(
    text: &str,
    heads: &[&'static str],
    ends_at: &[&'static str],
) -> Option<(Vec<String>, String)> {
    let mut items: Vec<String> = Vec::new();
    let mut kept: Vec<&str> = Vec::new();
    let mut list: Option<List> = None;
    let mut found = false;
    for raw in text.lines() {
        let line = unframed(raw);
        if heading(line, ends_at).is_some() {
            list = None;
            kept.push(raw);
            continue;
        }
        if let Some((head, rest)) = heading(line, heads) {
            found = true;
            let intro = rest.is_empty() || rest.ends_with(':');
            if !intro {
                items.push(rest.to_string());
            }
            list = Some(List {
                bullets: intro || head.ends_with('s'),
                indent: None,
                any: !intro,
                gap: false,
            });
            continue;
        }
        let Some(open) = list.as_mut() else {
            kept.push(raw);
            continue;
        };
        let ends = is_marker(line, "END RESULT")
            || ["status", "summary", "branch"]
                .iter()
                .any(|key| value_of(line, key).is_some());
        let indent = raw.len() - raw.trim_start().len();
        match bullet(line).filter(|_| open.bullets) {
            _ if line.is_empty() => open.gap = true,
            Some(item) if !ends => {
                let nested = open.indent.is_some_and(|first| indent > first + 1);
                match items.last_mut().filter(|_| nested) {
                    Some(last) => *last = format!("{last} {item}"),
                    None => {
                        items.push(item.to_string());
                        open.indent.get_or_insert(indent);
                    }
                }
                (open.any, open.gap) = (true, false);
            }
            None if !ends && !open.any => {
                if !line.ends_with(':') {
                    items.push(line.to_string());
                    (open.any, open.gap) = (true, false);
                }
            }
            None if !ends && !open.gap && bullet(line).is_none() => {
                if let Some(last) = items.last_mut() {
                    *last = format!("{last} {line}");
                }
            }
            _ => {
                list = None;
                kept.push(raw);
            }
        }
    }
    let items = items
        .iter()
        .map(|i| {
            i.trim_start_matches("[ ] ")
                .trim_start_matches("[x] ")
                .trim()
        })
        .filter(|i| !says_nothing(i))
        .map(clip)
        .collect();
    found.then(|| (items, kept.join("\n").trim().to_string()))
}

pub fn without(text: &str) -> String {
    taken(text).map_or_else(|| text.to_string(), |(_, rest)| rest)
}

// A reviewer changes nothing, so it has no work to leave.
pub fn task(tool: &str, reviews: bool, mut input: Value, deploy_steps: bool) -> Value {
    let prompt = input["prompt"].as_str().unwrap_or_default();
    if tool == "start_session" && !reviews && !prompt.trim().is_empty() {
        let asked = format!("{prompt}\n\n{ASK}");
        input["prompt"] = json!(crate::deploy_steps::parse::asked(&asked, deploy_steps));
    }
    input
}

fn bullets(texts: &[String]) -> String {
    let lines: Vec<String> = texts.iter().map(|t| format!("- {t}")).collect();
    lines.join("\n")
}

pub fn do_now(texts: &[String]) -> String {
    format!(
        "Do these follow-ups in this change too. Test them like the rest, then commit and push as \
before. End your last message with what is still left under \"Follow-ups:\", or with \"Follow-ups: \
none\".\n\n{}",
        bullets(texts)
    )
}

pub fn again(texts: &[String]) -> String {
    format!(
        "You did this step before. The person read the result and wants these follow-ups in this \
change too. Test them like the rest, and list only what is still left as a follow-up in your new \
result.\n\n{}",
        bullets(texts)
    )
}

pub fn title_of(text: &str) -> String {
    match text.split_once(": ") {
        Some((head, _)) if head.chars().count() <= TITLE_MAX => head.trim().to_string(),
        _ => text
            .chars()
            .take(TITLE_MAX)
            .collect::<String>()
            .trim_end()
            .to_string(),
    }
}

// Linear makes a mention from a name with an @ before it, and from a link to a person's profile.
fn unmentioned(words: &str) -> String {
    let mut out = String::new();
    for c in words.chars() {
        let starts = out.chars().last().is_none_or(|b| !b.is_alphanumeric());
        if c != '@' || !starts {
            out.push(c);
        }
    }
    out
}

fn plain_link(link: &str) -> String {
    match link.split_once("/profiles/") {
        Some((site, person)) if site.contains("linear.app/") => person.to_string(),
        _ => link.replace('@', "%40"),
    }
}

// A backslash inside a link would break it, so only the words around it are escaped.
fn plain(text: &str, escape: &[char]) -> String {
    let words = |part: &str| {
        let mut out = String::new();
        for c in unmentioned(part).chars() {
            if escape.contains(&c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let one = |word: &str| {
        let (mut out, mut rest) = (String::new(), word);
        while let Some(at) = rest.find("://") {
            let start = rest[..at]
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .len();
            let end = rest[at + 3..]
                .find(LINK_ENDS)
                .map_or(rest.len(), |end| at + 3 + end);
            out += &words(&rest[..start]);
            out += &plain_link(&rest[start..end]);
            rest = &rest[end..];
        }
        out + &words(rest)
    };
    let parts = text.split(|c: char| c.is_whitespace() || c.is_control());
    let parts: Vec<String> = parts.filter(|w| !w.is_empty()).map(one).collect();
    parts.join(" ")
}

// The text is an agent's, so the caller takes secrets out of it first.
pub fn ticket_text(f: &FollowUp, text: &str) -> (String, String) {
    let work = &f.work;
    let on = match plain(&clip(&work.label), &MARKS) {
        label if label.is_empty() => "something else".to_string(),
        label => label,
    };
    let link = match work.ticket_url.as_str() {
        "" => ".".to_string(),
        url => format!(": {url}"),
    };
    let mut parts = vec![
        plain(&clip(text), &MARKS),
        format!("Found by an agent while it worked on {on}{link}"),
    ];
    if f.urgent {
        parts.push("The agent marked it as urgent.".into());
    }
    if !work.pull.is_empty() {
        parts.push(format!("Pull request: {}", work.pull));
    }
    (title_of(&plain(text, &[])), parts.join("\n\n"))
}

// The text is an agent's, so the caller takes secrets out of it first.
pub fn todo_text(f: &FollowUp, text: &str) -> (String, String) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let title = title_of(&words.join(" "));
    let mut parts = Vec::new();
    if text.trim() != title {
        parts.push(text.trim().to_string());
    }
    if !f.work.label.is_empty() {
        parts.push(format!(
            "Found by an agent while it worked on {}.",
            f.work.label
        ));
    }
    if f.urgent {
        parts.push("The agent marked it as urgent.".into());
    }
    if !f.work.pull.is_empty() {
        parts.push(format!("Pull request: {}", f.work.pull));
    }
    let notes: String = parts.join("\n\n").chars().take(TODO_NOTES_MAX).collect();
    (title, notes.trim_end().to_string())
}

// Kept in a file of their own, so they outlive the run or the conversation they came from.
pub struct FollowUps {
    file: PathBuf,
    all: Mutex<Vec<FollowUp>>,
}

fn new_id() -> String {
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(ID_LEN)
        .map(|b| char::from(b).to_ascii_lowercase())
        .collect()
}

impl FollowUps {
    pub fn load(file: PathBuf) -> FollowUps {
        let mut all: Vec<FollowUp> = match std::fs::read(&file)
            .map(|bytes| serde_json::from_slice(&bytes))
        {
            Ok(Ok(all)) => all,
            Ok(Err(e)) => {
                // Starting empty would overwrite every undecided one at the next save.
                let aside = file.with_extension("json.bad");
                tracing::warn!(error = %e, "{} cannot be read; moved to {}", file.display(), aside.display());
                let _ = std::fs::rename(&file, &aside);
                Vec::new()
            }
            Err(_) => Vec::new(),
        };
        for f in all.iter_mut().filter(|f| f.busy) {
            f.go_back(CUT_SHORT);
        }
        FollowUps {
            file,
            all: Mutex::new(all),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<FollowUp>> {
        self.all.lock().expect("follow-ups lock")
    }

    // The lock is held until the file is written, so a later save can never land first.
    fn edit<T>(&self, f: impl FnOnce(&mut Vec<FollowUp>) -> T) -> T {
        let mut all = self.lock();
        let before = all.clone();
        let out = f(&mut all);
        if *all == before {
            return out;
        }
        let saved = serde_json::to_vec_pretty(&*all)
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::dispatch::write_private(&self.file, &bytes));
        if let Err(e) = saved {
            tracing::warn!(error = %e, "could not save {}", self.file.display());
        }
        out
    }

    pub fn all(&self) -> Vec<FollowUp> {
        let all = self.lock();
        all.iter()
            .filter(|f| f.deleted.is_empty())
            .cloned()
            .collect()
    }

    // Takes over what an agent lists now. One that it no longer lists and that nobody decided
    // goes, and one that is decided stays decided, unless it was sent back to be done and the
    // agent lists it again after that.
    pub fn note(
        &self,
        from: &Source,
        work: Option<&Work>,
        listed: &[Listed],
        now: DateTime<Local>,
    ) {
        let listed: Vec<(bool, String, &str)> = listed
            .iter()
            .take(MAX_LISTED)
            .map(|l| (marked(&l.text), l.at.as_str()))
            .map(|((urgent, text), at)| (urgent, text, at))
            .collect();
        let cutoff = now - Duration::days(KEEP_DAYS);
        self.edit(|all| {
            all.retain(|f| match f.deleted.as_str() {
                "" => f.open() || when(&f.decided).is_none_or(|d| d >= cutoff),
                deleted => when(deleted).is_none_or(|d| d >= cutoff),
            });
            all.retain(|f| {
                let still = || listed.iter().any(|(_, t, _)| key(t) == key(&f.text));
                f.from != *from || f.choice.is_some() || !f.deleted.is_empty() || still()
            });
            for (urgent, text, at) in &listed {
                let known = all
                    .iter_mut()
                    .find(|f| f.from == *from && key(&f.text) == key(text));
                let Some(f) = known else {
                    all.push(FollowUp {
                        id: new_id(),
                        text: text.clone(),
                        urgent: *urgent,
                        from: from.clone(),
                        work: work.cloned().unwrap_or_default(),
                        at: now.to_rfc3339(),
                        choice: None,
                        was: None,
                        decided: String::new(),
                        busy: false,
                        made: None,
                        note: String::new(),
                        deleted: String::new(),
                    });
                    continue;
                };
                if !f.deleted.is_empty() {
                    continue;
                }
                f.urgent = *urgent;
                if f.choice == Some(Choice::Now) && when(at) > when(&f.decided) {
                    f.go_back(LISTED_AGAIN);
                }
            }
            for f in all.iter_mut().filter(|f| f.from == *from) {
                if let Some(work) = work {
                    f.work = work.clone();
                }
            }
        });
    }

    pub fn place(&self, works: &[(Source, Work)]) {
        self.edit(|all| {
            for (from, work) in works {
                for f in all.iter_mut().filter(|f| f.from == *from) {
                    f.work = work.clone();
                }
            }
        });
    }

    // Marks them as chosen before anything is sent, so a second tap or a second device cannot
    // send them again. All of them or none.
    pub fn claim(
        &self,
        ids: &[String],
        choice: Choice,
        now: DateTime<Local>,
    ) -> Result<Vec<FollowUp>, Refusal> {
        self.edit(|all| {
            let chosen = |f: &FollowUp| f.deleted.is_empty() && ids.contains(&f.id);
            let known = all.iter().filter(|f| chosen(f)).count();
            if known == 0 || known < ids.len() {
                return Err(Refusal::Missing(
                    "this follow-up is not there any more".into(),
                ));
            }
            if let Some(f) = all.iter().find(|f| chosen(f) && !f.open()) {
                return Err(Refusal::Taken(format!(
                    "\"{}\" was already decided",
                    title_of(&f.text)
                )));
            }
            let mut claimed = Vec::new();
            for f in all.iter_mut().filter(|f| chosen(f)) {
                f.was = f.choice.replace(choice);
                f.decided = now.to_rfc3339();
                f.busy = matches!(choice, Choice::Now | Choice::Ticket | Choice::Todo);
                f.note.clear();
                claimed.push(f.clone());
            }
            Ok(claimed)
        })
    }

    pub fn release(&self, ids: &[String]) {
        self.edit(|all| {
            for f in all.iter_mut().filter(|f| f.busy && ids.contains(&f.id)) {
                f.go_back("");
            }
        });
    }

    pub fn settle(&self, ids: &[String], made: Option<Made>) {
        self.edit(|all| {
            for f in all.iter_mut().filter(|f| ids.contains(&f.id)) {
                f.busy = false;
                f.made.clone_from(&made);
            }
        });
    }

    pub fn undo(&self, ids: &[String]) -> Result<Vec<FollowUp>, Refusal> {
        self.edit(|all| {
            let mut back = Vec::new();
            let dropped = |f: &&mut FollowUp| {
                f.choice == Some(Choice::Drop) && f.deleted.is_empty() && ids.contains(&f.id)
            };
            for f in all.iter_mut().filter(dropped) {
                f.go_back("");
                back.push(f.clone());
            }
            match back.is_empty() {
                true => Err(Refusal::Missing("there is nothing to undo".into())),
                false => Ok(back),
            }
        })
    }

    // All of them or none, and never one that is on its way: that one is sent or made anyway.
    pub fn delete(&self, ids: &[String], now: DateTime<Local>) -> Result<Vec<FollowUp>, Refusal> {
        self.edit(|all| {
            let chosen = |f: &FollowUp| f.deleted.is_empty() && ids.contains(&f.id);
            let known = all.iter().filter(|f| chosen(f)).count();
            if known == 0 || known < ids.len() {
                return Err(Refusal::Missing(
                    "this follow-up is not there any more".into(),
                ));
            }
            if let Some(f) = all.iter().find(|f| chosen(f) && f.busy) {
                return Err(Refusal::Taken(format!(
                    "\"{}\" is being sent or made into a ticket. Delete it when that is done.",
                    title_of(&f.text)
                )));
            }
            let mut deleted = Vec::new();
            for f in all.iter_mut().filter(|f| chosen(f)) {
                f.deleted = now.to_rfc3339();
                deleted.push(f.clone());
            }
            Ok(deleted)
        })
    }

    // A drop keeps its Undo for a moment, so one dropped just now stays.
    pub fn clear(&self, ids: &[String], now: DateTime<Local>) -> Vec<FollowUp> {
        self.edit(|all| {
            let settled = |f: &FollowUp| {
                let undoing = f.choice == Some(Choice::Drop) && f.on_card(now);
                f.deleted.is_empty() && !f.open() && !f.busy && !undoing
            };
            let mut cleared = Vec::new();
            for f in all.iter_mut().filter(|f| ids.contains(&f.id) && settled(f)) {
                f.deleted = now.to_rfc3339();
                cleared.push(f.clone());
            }
            cleared
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn at(minute: i64) -> DateTime<Local> {
        use chrono::TimeZone;
        Local.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap() + Duration::minutes(minute)
    }

    fn session(name: &str) -> Source {
        Source::Session {
            conversation: "c1".into(),
            machine: "hp".into(),
            name: name.into(),
            since: "2026-12-19T09:00:00+01:00".into(),
        }
    }

    fn said(texts: &[&str], minute: i64) -> Vec<Listed> {
        texts
            .iter()
            .map(|t| Listed {
                text: t.to_string(),
                at: at(minute).to_rfc3339(),
            })
            .collect()
    }

    fn store(dir: &tempfile::TempDir) -> FollowUps {
        FollowUps::load(dir.path().join("followups.json"))
    }

    fn texts(all: &[FollowUp]) -> Vec<&str> {
        all.iter().map(|f| f.text.as_str()).collect()
    }

    fn id_of(store: &FollowUps, text: &str) -> Vec<String> {
        let found = store.all().into_iter().find(|f| f.text == text);
        vec![found.unwrap_or_else(|| panic!("no {text}")).id]
    }

    const A: &str = "The login page has no rate limit";
    const B: &str = "The README names the old port";

    #[test]
    fn a_list_at_the_end_of_a_message_is_taken_out() {
        let (items, rest) = taken(&format!(
            "Fixed the redirect and pushed.\n\n**Follow-ups:**\n\n- {A}\n- [ ] {B}\n"
        ))
        .unwrap();
        assert_eq!(items, vec![A, B]);
        assert_eq!(rest, "Fixed the redirect and pushed.");
    }

    #[test]
    fn every_way_to_write_the_list_is_read() {
        for text in [
            format!("Done.\nFollow-ups: {A}"),
            format!("Done.\n## Follow-ups\n{A}"),
            format!("Done.\nFollow-ups (not in this change):\n1. {A}"),
            format!("Done.\nfollow ups: things I saw:\n* {A}"),
            format!("Done.\n## Follow-ups\n\nNone of these block the merge:\n* {A}"),
            format!("Done.\n- Follow-up: {A}"),
            "Done.\n\nFollow-ups:\n- The login page\n  has no rate limit".to_string(),
            "Done.\n\nFollow-ups:\n- The login page\n  - has no rate limit".to_string(),
            format!("YARDBELL RESULT\nstatus: done\nfollow-up: {A}\nEND RESULT"),
            format!("YARDBELL RESULT\nfollow-up: {A}\nstatus: done\nEND RESULT"),
        ] {
            let (items, rest) = taken(&text).unwrap_or_else(|| panic!("nothing in {text}"));
            assert_eq!(items, vec![A], "{text}");
            assert!(!rest.contains("rate limit"), "{rest}");
        }
    }

    #[test]
    fn what_comes_after_the_list_is_not_in_it() {
        let (items, rest) = taken(&format!("Follow-ups:\n- {A}\n\nI pushed the branch.")).unwrap();
        assert_eq!(items, vec![A]);
        assert_eq!(rest, "I pushed the branch.");
        let block = format!(
            "YARDBELL RESULT\nstatus: done\nfollow-up: {A}\n- rspec: 48 passed\nEND RESULT\nBye."
        );
        let (items, rest) = taken(&block).unwrap();
        assert_eq!(items, vec![A], "a detail is no follow-up");
        assert_eq!(
            rest,
            "YARDBELL RESULT\nstatus: done\n- rspec: 48 passed\nEND RESULT\nBye."
        );
    }

    #[test]
    fn none_is_an_empty_list_and_silence_is_no_list() {
        for text in ["Follow-ups: none", "Follow-ups:\n- Nothing.", "Follow-ups:"] {
            assert_eq!(taken(text).unwrap().0, Vec::<String>::new(), "{text}");
        }
        for text in [
            "Pushed.",
            "Follow-ups are in the ticket.",
            "I did the follow-up",
        ] {
            assert_eq!(taken(text), None, "{text}");
        }
    }

    #[test]
    fn urgent_at_the_start_is_a_mark_and_not_part_of_the_text() {
        for text in [
            "Urgent: the key is in the log",
            "**URGENT** the key is in the log",
            "(urgent) the key is in the log",
            "urgent, the key is in the log",
        ] {
            assert_eq!(
                marked(text),
                (true, "the key is in the log".into()),
                "{text}"
            );
        }
        for text in [
            "Urgently needed: a test",
            "The label says urgent",
            "Not urgent: a test",
            "Urgent",
            "é",
        ] {
            assert_eq!(marked(text), (false, text.into()), "{text}");
        }
    }

    #[test]
    fn the_same_one_said_twice_is_one_entry() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A], 0), at(0));
        let again = format!("Urgent: {}.", A.to_lowercase());
        store.note(&session("a"), None, &said(&[&again], 5), at(5));
        let all = store.all();
        assert_eq!(texts(&all), vec![A]);
        assert!(all[0].urgent, "the newest list says how urgent it is");
        store.note(&session("b"), None, &said(&[A], 6), at(6));
        assert_eq!(store.all().len(), 2, "another session's is its own");
    }

    #[test]
    fn a_new_list_replaces_only_what_nobody_decided() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let from = session("a");
        store.note(&from, None, &said(&[A, B, "C", "D"], 0), at(0));
        store
            .claim(&id_of(&store, B), Choice::Later, at(1))
            .unwrap();
        store
            .claim(&id_of(&store, "C"), Choice::Drop, at(1))
            .unwrap();
        store.note(&from, None, &said(&["C", "E"], 2), at(2));
        let all = store.all();
        assert_eq!(texts(&all), vec![B, "C", "E"]);
        assert_eq!(all[0].choice, Some(Choice::Later), "it waits for you");
        assert_eq!(all[1].choice, Some(Choice::Drop), "it is not asked again");
        store.note(&from, None, &[], at(3));
        assert_eq!(texts(&store.all()), vec![B, "C"]);
    }

    #[test]
    fn one_sent_back_that_the_agent_lists_again_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let from = session("a");
        store.note(&from, None, &said(&[A, B], 0), at(0));
        let ids: Vec<String> = store.all().into_iter().map(|f| f.id).collect();
        store.claim(&ids, Choice::Now, at(5)).unwrap();
        store.settle(&ids, None);
        store.note(&from, None, &said(&[A, B], 4), at(6));
        assert!(
            store.all().iter().all(|f| f.choice == Some(Choice::Now)),
            "said before it was sent back"
        );
        store.note(&from, None, &said(&[A], 9), at(9));
        let all = store.all();
        assert_eq!(all[0].choice, None);
        assert_eq!(all[0].note, LISTED_AGAIN);
        assert_eq!(all[1].choice, Some(Choice::Now), "the agent did this one");
    }

    #[test]
    fn a_list_is_at_most_twenty_long() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let many: Vec<String> = (0..30).map(|i| format!("thing {i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        store.note(&session("a"), None, &said(&many, 0), at(0));
        assert_eq!(store.all().len(), MAX_LISTED);
    }

    #[test]
    fn a_choice_is_made_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A, B], 0), at(0));
        let both: Vec<String> = store.all().into_iter().map(|f| f.id).collect();
        store.claim(&both[..1], Choice::Ticket, at(1)).unwrap();
        match store.claim(&both, Choice::Ticket, at(1)) {
            Err(Refusal::Taken(m)) => assert_eq!(m, format!("\"{A}\" was already decided")),
            other => panic!("{other:?}"),
        }
        assert_eq!(store.all()[1].choice, None, "all of them or none");
        store.release(&both);
        assert_eq!(store.all()[0].choice, None);
        match store.claim(&["zzz".into()], Choice::Drop, at(2)) {
            Err(Refusal::Missing(_)) => {}
            other => panic!("{other:?}"),
        }
        match store.claim(&[], Choice::Drop, at(2)) {
            Err(Refusal::Missing(_)) => {}
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn one_kept_for_later_can_still_be_decided_and_undo_puts_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A], 0), at(0));
        let id = id_of(&store, A);
        store.claim(&id, Choice::Later, at(1)).unwrap();
        store.claim(&id, Choice::Drop, at(2)).unwrap();
        let dropped = store.all().remove(0);
        assert!(dropped.on_card(at(2)));
        assert!(!dropped.on_card(at(3)), "gone after a moment");
        store.undo(&id).unwrap();
        assert_eq!(store.all()[0].choice, Some(Choice::Later));
        assert!(store.undo(&id).is_err(), "only a dropped one");
    }

    #[test]
    fn one_moved_to_to_do_is_decided_and_no_longer_open() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A], 0), at(0));
        let id = id_of(&store, A);
        store.claim(&id, Choice::Later, at(1)).unwrap();
        let moved = store.claim(&id, Choice::Todo, at(2)).unwrap().remove(0);
        assert_eq!(
            (moved.choice, moved.was),
            (Some(Choice::Todo), Some(Choice::Later))
        );
        assert!(!moved.open(), "it is not listed in two places");
        store.release(&id);
        assert_eq!(
            store.all()[0].choice,
            Some(Choice::Later),
            "a failed move keeps it for later"
        );
        store.claim(&id, Choice::Todo, at(3)).unwrap();
        store.settle(&id, None);
        assert!(store.claim(&id, Choice::Later, at(4)).is_err());
        let again = FollowUps::load(dir.path().join("followups.json")).all();
        assert_eq!(
            (again[0].choice, again[0].busy),
            (Some(Choice::Todo), false)
        );
    }

    #[test]
    fn the_folder_of_the_work_is_kept_and_older_ones_read_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let work = Work {
            machine: "hp".into(),
            path: "/r/app".into(),
            ..Work::default()
        };
        store.note(&session("a"), Some(&work), &said(&[A], 0), at(0));
        let file = dir.path().join("followups.json");
        let again = FollowUps::load(file.clone()).all();
        assert_eq!(
            (again[0].work.machine.as_str(), again[0].work.path.as_str()),
            ("hp", "/r/app")
        );
        let mut older: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        older[0]["work"] = json!({ "branch": "main" });
        std::fs::write(&file, older.to_string()).unwrap();
        let older = FollowUps::load(file).all();
        let work = &older[0].work;
        assert_eq!((work.path.as_str(), work.branch.as_str()), ("", "main"));
    }

    #[test]
    fn a_to_do_item_takes_the_title_and_says_where_it_was_found() {
        let text = "Rate limit: the login page has none";
        let mut f = found(
            text,
            Work {
                label: "COM-12 Fix the *login*".into(),
                pull: "https://github.com/acme/app/pull/7".into(),
                ..Work::default()
            },
        );
        f.urgent = true;
        let (title, notes) = todo_text(&f, text);
        assert_eq!(title, "Rate limit");
        assert_eq!(
            notes,
            "Rate limit: the login page has none\n\nFound by an agent while it worked on COM-12 \
Fix the *login*.\n\nThe agent marked it as urgent.\n\nPull request: \
https://github.com/acme/app/pull/7"
        );
        let (title, notes) = todo_text(&found(A, Work::default()), A);
        assert_eq!(
            (title.as_str(), notes.as_str()),
            (A, ""),
            "nothing said twice"
        );
        let long = format!("{}\n{}", "a".repeat(150), "b ".repeat(5000));
        let (title, notes) = todo_text(&found(&long, Work::default()), &long);
        assert!(!title.contains('\n') && title.chars().count() <= 100);
        assert!(notes.chars().count() <= 8000);
    }

    #[test]
    fn a_made_ticket_is_kept_with_its_link_for_ninety_days() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let from = session("a");
        store.note(&from, None, &said(&[A, B], 0), at(0));
        let id = id_of(&store, A);
        store.claim(&id, Choice::Ticket, at(1)).unwrap();
        let made = Made {
            id: "COM-41".into(),
            url: "https://linear.app/c/issue/COM-41".into(),
        };
        store.settle(&id, Some(made.clone()));
        let path = dir.path().join("followups.json");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let again = FollowUps::load(path);
        assert_eq!(again.all()[0].made, Some(made));
        again.note(&session("b"), None, &[], at(60 * 24 * 89));
        assert_eq!(again.all().len(), 2);
        again.note(&session("b"), None, &[], at(60 * 24 * 91));
        assert_eq!(texts(&again.all()), vec![B], "an undecided one stays");
    }

    #[test]
    fn one_that_a_restart_cut_short_is_undecided_again_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A], 0), at(0));
        store
            .claim(&id_of(&store, A), Choice::Ticket, at(1))
            .unwrap();
        let again = FollowUps::load(dir.path().join("followups.json")).all();
        assert_eq!((again[0].choice, again[0].busy), (None, false));
        assert_eq!(again[0].note, CUT_SHORT);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("followups.json"), "{ not json").unwrap();
        assert!(store(&dir).all().is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("followups.json.bad")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn a_title_is_the_part_before_the_colon_or_the_start() {
        assert_eq!(
            title_of("Rate limit: the login page has none"),
            "Rate limit"
        );
        assert_eq!(title_of(A), A);
        let long = format!("{}: short", "é".repeat(120));
        assert_eq!(title_of(&long), "é".repeat(100));
    }

    fn found(text: &str, work: Work) -> FollowUp {
        FollowUp {
            id: "a".into(),
            text: text.into(),
            urgent: false,
            from: session("a"),
            work,
            at: String::new(),
            choice: None,
            was: None,
            decided: String::new(),
            busy: false,
            made: None,
            note: String::new(),
            deleted: String::new(),
        }
    }

    #[test]
    fn a_ticket_says_where_it_comes_from_with_links() {
        let mut f = found(
            A,
            Work {
                label: "COM-12 Fix the *login*".into(),
                ticket: "COM-12".into(),
                ticket_url: "https://linear.app/c/issue/COM-12/fix_the_login".into(),
                branch: "com-12-login".into(),
                pull: "https://github.com/acme/app/pull/7".into(),
                ..Work::default()
            },
        );
        f.urgent = true;
        let (title, body) = ticket_text(&f, A);
        assert_eq!(title, A);
        assert_eq!(
            body,
            format!(
                "{A}\n\nFound by an agent while it worked on COM-12 Fix the \\*login\\*: \
https://linear.app/c/issue/COM-12/fix_the_login\n\nThe agent marked it as urgent.\n\n\
Pull request: https://github.com/acme/app/pull/7"
            )
        );
        let (_, body) = ticket_text(&found(A, Work::default()), A);
        assert_eq!(
            body,
            format!("{A}\n\nFound by an agent while it worked on something else.")
        );
    }

    #[test]
    fn an_agents_words_mention_nobody_and_format_nothing() {
        let said = |text: &str| ticket_text(&found(text, Work::default()), text);
        for (text, title, plain) in [
            (
                "ask @carol, (@bob) and\t@@eve",
                "ask carol, (bob) and eve",
                "",
            ),
            ("a@b.com is in the log", "a@b.com is in the log", ""),
            (
                "ask https://linear.app/acme/profiles/carol\u{7} now",
                "ask carol now",
                "",
            ),
            (
                "see https://npm.im/@types/node_x.",
                "see https://npm.im/%40types/node_x.",
                "",
            ),
            (
                "# `a_b` <b>*now*</b>",
                "# `a_b` <b>*now*</b>",
                "\\# \\`a\\_b\\` \\<b\\>\\*now\\*\\</b\\>",
            ),
            (
                "[Fix](https://a.com/x_y)@carol",
                "[Fix](https://a.com/x_y)carol",
                "\\[Fix\\](https://a.com/x_y)carol",
            ),
        ] {
            let (got, body) = said(text);
            assert_eq!(got, title, "{text}");
            let want = if plain.is_empty() { title } else { plain };
            assert!(body.starts_with(&format!("{want}\n\n")), "{body}");
        }
    }

    #[test]
    fn a_ticket_of_a_long_text_has_a_limit() {
        let long = "é ".repeat(5000);
        let (title, body) = ticket_text(&found("", Work::default()), &long);
        assert!(title.chars().count() <= TITLE_MAX);
        assert!(body.chars().count() < 1000, "{}", body.chars().count());
    }

    #[test]
    fn only_a_working_session_with_a_task_is_asked() {
        let input = json!({ "machine": "hp", "prompt": "Fix the login." });
        let asked = task("start_session", false, input.clone(), false);
        let text = asked["prompt"].as_str().unwrap();
        assert!(text.starts_with("Fix the login.\n\n"), "{text}");
        assert!(text.contains("\"Follow-ups:\""), "{text}");
        assert_eq!(taken(text), None, "the sentence itself is no list");
        assert_eq!(task("start_session", true, input.clone(), false), input);
        assert_eq!(task("save_task", false, input.clone(), false), input);
        for empty in [json!({ "machine": "hp", "prompt": " " }), json!({})] {
            assert_eq!(task("start_session", false, empty.clone(), false), empty);
            assert_eq!(task("start_session", false, empty.clone(), true), empty);
        }
    }

    #[test]
    fn deploy_steps_are_asked_after_follow_ups_only_when_on() {
        use crate::deploy_steps::parse;
        let input = json!({ "machine": "hp", "prompt": "Fix the login." });
        let off = task("start_session", false, input.clone(), false);
        let off = off["prompt"].as_str().unwrap();
        assert!(!off.contains("Deploy steps"), "{off}");
        let on = task("start_session", false, input.clone(), true);
        let on = on["prompt"].as_str().unwrap();
        assert_eq!(on, format!("{off}\n\n{}", parse::ASK));
        assert_eq!(parse::taken(on), None, "the sentence itself is no list");
        assert_eq!(task("start_session", true, input.clone(), true), input);
        assert_eq!(task("save_task", false, input.clone(), true), input);
    }

    #[test]
    fn a_deleted_one_never_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let from = session("a");
        store.note(&from, None, &said(&[A, B], 0), at(0));
        assert_eq!(store.delete(&id_of(&store, A), at(1)).unwrap().len(), 1);
        assert_eq!(texts(&store.all()), vec![B]);
        store.note(&from, None, &said(&[A, B], 2), at(2));
        store.note(&from, None, &said(&[B], 3), at(3));
        store.note(&from, None, &said(&[A, B], 4), at(4));
        assert_eq!(
            texts(&store.all()),
            vec![B],
            "not listed, then listed again"
        );

        let b = id_of(&store, B);
        store.claim(&b, Choice::Now, at(5)).unwrap();
        store.settle(&b, None);
        store.delete(&b, at(6)).unwrap();
        store.note(&from, None, &said(&[B], 9), at(9));
        assert!(store.all().is_empty(), "sent back and listed again");
        assert_eq!(store.lock().len(), 2, "both markers are kept");
    }

    #[test]
    fn a_delete_is_all_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A, B], 0), at(0));
        let (a, b) = (id_of(&store, A), id_of(&store, B));
        store.claim(&a, Choice::Ticket, at(1)).unwrap();
        let both = [a.clone(), b.clone()].concat();
        match store.delete(&both, at(2)) {
            Err(Refusal::Taken(m)) => assert_eq!(
                m,
                format!(
                    "\"{}\" is being sent or made into a ticket. Delete it when that is done.",
                    title_of(A)
                )
            ),
            other => panic!("{other:?}"),
        }
        let gone = [b.clone(), vec!["nothere1".to_string()]].concat();
        assert!(matches!(
            store.delete(&gone, at(2)),
            Err(Refusal::Missing(m)) if m == "this follow-up is not there any more"
        ));
        assert_eq!(store.all().len(), 2, "nothing was deleted");
        assert!(store.all()[0].busy, "the ticket is still on its way");
        store.delete(&b, at(3)).unwrap();
        assert!(
            matches!(store.delete(&b, at(4)), Err(Refusal::Missing(_))),
            "already deleted"
        );
    }

    #[test]
    fn a_deleted_one_cannot_be_decided_or_undone() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A], 0), at(0));
        let a = id_of(&store, A);
        store.claim(&a, Choice::Drop, at(1)).unwrap();
        store.delete(&a, at(2)).unwrap();
        assert!(matches!(store.undo(&a), Err(Refusal::Missing(_))));
        assert!(matches!(
            store.claim(&a, Choice::Later, at(3)),
            Err(Refusal::Missing(_))
        ));
    }

    #[test]
    fn a_deleted_one_goes_ninety_days_after_its_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store.note(&session("a"), None, &said(&[A], 0), at(0));
        store.delete(&id_of(&store, A), at(60 * 24 * 10)).unwrap();
        let again = FollowUps::load(dir.path().join("followups.json"));
        assert!(again.all().is_empty(), "still deleted after a restart");
        again.note(&session("b"), None, &[], at(60 * 24 * 99));
        assert_eq!(again.lock().len(), 1);
        again.note(&session("b"), None, &[], at(60 * 24 * 101));
        assert!(again.lock().is_empty());
    }

    #[test]
    fn clear_takes_only_what_is_settled() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let words = [
            "Waits",
            "Later",
            "Old drop",
            "Young drop",
            "On its way",
            "Done now",
        ];
        store.note(&session("a"), None, &said(&words, 0), at(0));
        let id = |t: &str| id_of(&store, t);
        store.claim(&id("Later"), Choice::Later, at(1)).unwrap();
        store.claim(&id("Old drop"), Choice::Drop, at(1)).unwrap();
        let young = at(10) - Duration::seconds(10);
        store.claim(&id("Young drop"), Choice::Drop, young).unwrap();
        store
            .claim(&id("On its way"), Choice::Ticket, at(1))
            .unwrap();
        store.claim(&id("Done now"), Choice::Now, at(1)).unwrap();
        store.settle(&id("Done now"), None);
        let every: Vec<String> = store.all().into_iter().map(|f| f.id).collect();
        let cleared = store.clear(&every, at(10));
        assert_eq!(texts(&cleared), vec!["Old drop", "Done now"]);
        assert_eq!(
            texts(&store.all()),
            vec!["Waits", "Later", "Young drop", "On its way"]
        );
    }
}
