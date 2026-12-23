use super::{rules, Found, Origin, When};
use crate::pulls::risk::matches;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[cfg(test)]
mod tests;

const SHORT_SHA: usize = 7;
const TEST_FOLDERS: [&str; 6] = [
    "spec/*",
    "*/spec/*",
    "test/*",
    "tests/*",
    "*/test/*",
    "*/tests/*",
];
const SKIPPED: [&str; 10] = [
    "*_test.*",
    "*.test.*",
    "*_spec.rb",
    "*.lock",
    "*-lock.json",
    "*-lock.yaml",
    "*.snap",
    "*.svg",
    "CHANGELOG*",
    "*/CHANGELOG*",
];
const PROSE: [&str; 5] = [".md", ".markdown", ".txt", ".rst", ".adoc"];
// Longest first, so `<!--` is not taken for a `--` comment.
const COMMENTS: [&str; 7] = ["<!--", "<%#", "//", "/*", "--", "#", "*"];
const COMMENT_ENDS: [&str; 3] = ["*/", "-->", "%>"];
const COMMON_ENV: [&str; 22] = [
    "RAILS_ENV",
    "RACK_ENV",
    "NODE_ENV",
    "CI",
    "HOME",
    "PATH",
    "PWD",
    "USER",
    "SHELL",
    "TMPDIR",
    "TERM",
    "LANG",
    "TZ",
    "PORT",
    "DRY_RUN",
    "APPLY",
    "CONFIRM",
    "MODE",
    "DEV",
    "PROD",
    "SSR",
    "BASE_URL",
];
const DEFAULTS: [&str; 8] = [
    "{",
    "do",
    "||",
    "??",
    ".unwrap_or",
    ".ok()",
    ".is_ok()",
    ".presence",
];
const TOOLING: [&str; 6] = ["dev", "lint", "test", "spec", "ci", "assets"];
const RAILS_MIGRATIONS: &str = "Run the new migrations with `bin/rails db:migrate`";
const MIGRATIONS: &str = "Run the new database migrations";
const ONE_OFF: [&str; 3] = ["backfill", "repair", "migrat"];
const FIX: [&str; 4] = ["fix", "fixes", "fixed", "fixing"];

static HUNK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@").expect("static regex"));
static ENV_READ: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"ENV\.fetch\(\s*["']([A-Z][A-Z0-9_]*)["']"#,
        r#"|ENV\[\s*["']([A-Z][A-Z0-9_]*)["']\s*\]"#,
        r#"|process\.env\.([A-Z][A-Z0-9_]*)\b"#,
        r#"|process\.env\[\s*["']([A-Z][A-Z0-9_]*)["']\s*\]"#,
        r#"|import\.meta\.env\.([A-Z][A-Z0-9_]*)\b"#,
        r#"|env::var(?:_os)?\(\s*"([A-Z][A-Z0-9_]*)"\s*\)"#,
    ))
    .expect("static regex")
});
static FLAG_CHECK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"Flipper\.enabled\?\(\s*(?::([A-Za-z0-9_]+)|["']([A-Za-z0-9_]+)["'])|Flipper\[\s*:([A-Za-z0-9_]+)\s*\]"#,
    )
    .expect("static regex")
});
static NAMESPACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(\s*)namespace\s*\(?\s*(?::(\w+)|["'](\w+)["'])"#).expect("static regex")
});
static TASK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(\s*)task\s*\(?\s*(?::(\w+)|["']([\w:]+)["']|(\w+):)"#).expect("static regex")
});
static DESC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*desc\s*\(?\s*(?:"([^"]*)"|'([^']*)')"#).expect("static regex")
});
static ASKS_FIRST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:DRY_RUN|APPLY|CONFIRM)\b").expect("static regex"));
static NUMBERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+[.)]\s+").expect("static regex"));

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub sha: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum What {
    Said(String),
    Env(String),
    Flag(String),
    Task { name: String, one_off: bool },
    Migration { rails: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub file: String,
    pub line: u32,
    pub added: bool,
    pub what: What,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Added,
    Removed,
    Kept,
}

struct Line<'a> {
    kind: Kind,
    text: &'a str,
    at: u32,
}

fn lines(diff: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut at: Option<(u32, u32)> = None;
    for raw in diff.lines() {
        if let Some(hunk) = HUNK.captures(raw) {
            let number = |i: usize| hunk[i].parse().unwrap_or(0);
            at = Some((number(1), number(2)));
            continue;
        }
        let Some((old, new)) = at.as_mut() else {
            continue;
        };
        let (kind, text) = match raw.chars().next() {
            Some('+') => (Kind::Added, &raw[1..]),
            Some('-') => (Kind::Removed, &raw[1..]),
            Some(' ') => (Kind::Kept, &raw[1..]),
            None => (Kind::Kept, raw),
            Some(_) => continue,
        };
        let line = match kind {
            Kind::Removed => *old,
            Kind::Added | Kind::Kept => *new,
        };
        out.push(Line {
            kind,
            text,
            at: line,
        });
        if kind != Kind::Added {
            *old += 1;
        }
        if kind != Kind::Removed {
            *new += 1;
        }
    }
    out
}

fn is_prose(file: &str) -> bool {
    let lower = file.to_lowercase();
    PROSE.iter().any(|end| lower.ends_with(end))
}

// GitHub and GitLab start a new file's diff at old line 0.
fn migration(file: &str, diff: &str) -> Option<bool> {
    let new = diff.lines().next()?.starts_with("@@ -0,0 ");
    let lower = file.to_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    let name = folders.pop()?;
    if !new || name == "__init__.py" || is_prose(file) {
        return None;
    }
    let in_migrate = |folder: &str| folder == "migrate" || folder.ends_with("_migrate");
    let rails = name.ends_with(".rb")
        && matches!(folders.as_slice(), [.., "db", parent] if in_migrate(parent));
    let elsewhere = folders.contains(&"migrations")
        || folders.windows(2).any(|pair| pair == ["db", "clickhouse"]);
    (rails || elsewhere).then_some(rails)
}

fn is_rake(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    name == "Rakefile" || name.ends_with(".rake")
}

fn comment(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.starts_with("#[") {
        return None;
    }
    let rest = COMMENTS.iter().find_map(|mark| text.strip_prefix(mark))?;
    let rest = rest.trim_start_matches(['/', '!', '*', '#']);
    let rest = COMMENT_ENDS.iter().fold(rest.trim_end(), |rest, end| {
        rest.strip_suffix(end).unwrap_or(rest)
    });
    Some(rest.trim())
}

fn prose(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.starts_with('#') || text.starts_with('=') {
        return None;
    }
    let text = text.strip_prefix("<!--").unwrap_or(text);
    Some(text.strip_suffix("-->").unwrap_or(text).trim())
}

// Never inside backticks, so `rails runner 'Inbox.sync! all'` does not end a sentence.
fn sentences(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut said = String::new();
    let mut from = 0;
    let mut quoted = false;
    let mut flush = |said: &mut String, from: usize, quoted: &mut bool| {
        let sentence = said.trim();
        if !sentence.is_empty() {
            out.push((from, sentence.to_string()));
        }
        said.clear();
        *quoted = false;
    };
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            flush(&mut said, from, &mut quoted);
            continue;
        }
        let line = match bulleted(line) {
            Some(rest) => {
                flush(&mut said, from, &mut quoted);
                rest
            }
            None => line,
        };
        if !said.is_empty() {
            said.push(' ');
        }
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if said.trim().is_empty() {
                if c.is_whitespace() {
                    continue;
                }
                said.clear();
                from = i;
            }
            said.push(c);
            if c == '`' {
                quoted = !quoted;
            }
            let ends = chars.peek().is_none_or(|next| next.is_whitespace());
            if !quoted && matches!(c, '.' | '!' | '?') && ends {
                flush(&mut said, from, &mut quoted);
            }
        }
    }
    flush(&mut said, from, &mut quoted);
    out
}

fn bulleted(line: &str) -> Option<&str> {
    let bullet = ["- ", "* ", "+ ", "\u{2022} "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark));
    bullet.or_else(|| NUMBERED.find(line).map(|m| &line[m.end()..]))
}

fn said(file: &str, lines: &[Line]) -> Vec<Fact> {
    let mut out = Vec::new();
    let mut block: Vec<(u32, &str)> = Vec::new();
    let mut close = |block: &mut Vec<(u32, &str)>| {
        let text: Vec<&str> = block.iter().map(|(_, text)| *text).collect();
        for (i, sentence) in sentences(&text.join("\n")) {
            if rules::when_in(&sentence).is_some() {
                out.push(Fact {
                    file: file.to_string(),
                    line: block[i].0,
                    added: true,
                    what: What::Said(sentence),
                });
            }
        }
        block.clear();
    };
    let prose_file = is_prose(file);
    for line in lines {
        let words = match (line.kind, prose_file) {
            (Kind::Added, true) => prose(line.text),
            (Kind::Added, false) => comment(line.text),
            _ => None,
        };
        match words {
            Some(words) => block.push((line.at, words)),
            None => close(&mut block),
        }
    }
    close(&mut block);
    out
}

// Each pattern has a group per way of writing the name, and only one of them matched.
fn first_of(found: &Captures, from: usize) -> String {
    let group = found.iter().skip(from).flatten().next();
    group.map_or_else(String::new, |m| m.as_str().to_string())
}

fn defaulted(rest: &str) -> bool {
    let rest = rest.trim_start();
    if rest.starts_with(',') {
        return true;
    }
    let rest = rest.strip_prefix(')').unwrap_or(rest).trim_start();
    DEFAULTS.iter().any(|d| rest.starts_with(d))
}

fn reads(file: &str, lines: &[Line]) -> Vec<Fact> {
    let mut out = Vec::new();
    for line in lines.iter().filter(|l| l.kind != Kind::Kept) {
        if comment(line.text).is_some() {
            continue;
        }
        let fact = |what| Fact {
            file: file.to_string(),
            line: line.at,
            added: line.kind == Kind::Added,
            what,
        };
        for read in ENV_READ.captures_iter(line.text) {
            let key = first_of(&read, 1);
            let end = read.get(0).map_or(0, |m| m.end());
            if !COMMON_ENV.contains(&key.as_str()) && !defaulted(&line.text[end..]) {
                out.push(fact(What::Env(key)));
            }
        }
        for check in FLAG_CHECK.captures_iter(line.text) {
            out.push(fact(What::Flag(first_of(&check, 1))));
        }
    }
    out
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

fn one_off(text: &str) -> bool {
    words(text)
        .any(|w| ONE_OFF.iter().any(|start| w.starts_with(start)) || FIX.contains(&w.as_str()))
}

// Namespaces nest by indentation, so a task is under every namespace opened left of it.
fn tasks(file: &str, lines: &[Line]) -> Vec<Fact> {
    let mut out: Vec<Fact> = Vec::new();
    let mut spaces: Vec<(usize, String)> = Vec::new();
    let mut desc = String::new();
    let mut body: Option<usize> = None;
    for line in lines.iter().filter(|l| l.kind != Kind::Removed) {
        if let Some(found) = NAMESPACE.captures(line.text) {
            let indent = found[1].len();
            spaces.retain(|(i, _)| *i < indent);
            spaces.push((indent, first_of(&found, 2)));
            body = None;
            continue;
        }
        if let Some(found) = DESC.captures(line.text) {
            desc = first_of(&found, 1);
            body = None;
            continue;
        }
        if let Some(found) = TASK.captures(line.text) {
            let indent = found[1].len();
            let under: Vec<&str> = spaces
                .iter()
                .filter(|(i, _)| *i < indent)
                .map(|(_, name)| name.as_str())
                .collect();
            let described = std::mem::take(&mut desc);
            body = None;
            if line.kind != Kind::Added || under.iter().any(|n| TOOLING.contains(n)) {
                continue;
            }
            let mut name: Vec<&str> = under;
            let task = first_of(&found, 2);
            name.push(&task);
            let name = name.join(":");
            let one_off = one_off(&name) || one_off(&described);
            out.push(Fact {
                file: file.to_string(),
                line: line.at,
                added: true,
                what: What::Task { name, one_off },
            });
            body = Some(out.len() - 1);
            continue;
        }
        let asks = line.kind == Kind::Added && ASKS_FIRST.is_match(line.text);
        if let (Some(i), true) = (body, asks) {
            if let What::Task { one_off, .. } = &mut out[i].what {
                *one_off = true;
            }
        }
    }
    out
}

pub fn facts(file: &str, diff: &str) -> Vec<Fact> {
    if TEST_FOLDERS.iter().any(|p| matches(p, file)) {
        return Vec::new();
    }
    // A migration's own name can end in _test or _spec, so it is found before those are skipped.
    let migration = migration(file, diff).map(|rails| Fact {
        file: file.to_string(),
        line: 1,
        added: true,
        what: What::Migration { rails },
    });
    let mut out: Vec<Fact> = migration.into_iter().collect();
    if SKIPPED.iter().any(|p| matches(p, file)) {
        return out;
    }
    let lines = lines(diff);
    out.extend(said(file, &lines));
    if !is_prose(file) {
        out.extend(reads(file, &lines));
    }
    if is_rake(file) {
        out.extend(tasks(file, &lines));
    }
    out
}

fn both_ways(facts: &[Fact], what: &What, added: bool) -> bool {
    facts.iter().any(|f| f.added != added && f.what == *what)
}

fn suggestion(fact: &Fact, all: &[Fact]) -> Option<(String, When)> {
    match &fact.what {
        What::Said(text) => Some((text.clone(), rules::when_in(text)?)),
        What::Migration { rails: true } => Some((RAILS_MIGRATIONS.to_string(), When::Before)),
        What::Migration { rails: false } => Some((MIGRATIONS.to_string(), When::Before)),
        _ if both_ways(all, &fact.what, fact.added) => None,
        What::Env(key) if fact.added => Some((format!("Set {key} in production"), When::Before)),
        What::Flag(flag) if fact.added => Some((format!("Turn on {flag}"), When::After)),
        What::Flag(flag) => Some((
            format!("Remove the flag {flag} with `Flipper.remove(:{flag})`"),
            When::After,
        )),
        What::Task {
            name,
            one_off: true,
        } => Some((format!("Run `rake {name}`"), When::After)),
        _ => None,
    }
}

pub fn found(facts: &[Fact], commits: &[Commit], migrations: bool) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut add = |text: String, when: When, from: Origin| {
        if !out.iter().any(|f| f.text == text) {
            out.push(Found { text, when, from });
        }
    };
    for commit in commits {
        let sha: String = commit.sha.chars().take(SHORT_SHA).collect();
        for (_, sentence) in sentences(&commit.message) {
            if let Some(when) = rules::when_in(&sentence) {
                let from = Origin::Commit { sha: sha.clone() };
                add(sentence, when, from);
            }
        }
    }
    let wanted = |fact: &&Fact| migrations || !matches!(fact.what, What::Migration { .. });
    for fact in facts.iter().filter(wanted) {
        if let Some((text, when)) = suggestion(fact, facts) {
            let from = Origin::Change {
                file: fact.file.clone(),
                line: fact.line,
            };
            add(text, when, from);
        }
    }
    out
}
