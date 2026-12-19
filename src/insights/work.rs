use super::{parse, Kind, Mark, Period};
use chrono::{DateTime, Duration, FixedOffset, Local};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::LazyLock;

const TEXT_MAX: usize = 20_000;
const ACTION_MAX: usize = 160;
const STEPS_KEPT: usize = 100;
// Yardbell notices a change of state at its next check, so what the transcript times just before
// or after a change can belong to the other side of it.
pub const LAG_SECS: i64 = 60;

pub fn has_transcript(agent: &str) -> bool {
    agent.contains("claude")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Action {
    pub tool: String,
    pub what: String,
}

#[derive(Debug, Clone, PartialEq)]
enum Said {
    Person(String),
    Command(String),
    Agent(String),
    Question(String),
    Did(Action),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    at: DateTime<FixedOffset>,
    said: Said,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Work {
    pub title: String,
    pub first_prompt: String,
    #[serde(skip)]
    pub moments: Vec<Moment>,
    pub partial: bool,
    // Found by the session's own process, so it cannot be another session's.
    #[serde(skip)]
    pub own: bool,
    pub shared: bool,
    pub screen: String,
}

impl Work {
    // A transcript goes on when its session is resumed, and until something is typed in a new
    // session the newest transcript in its folder is an older one's.
    pub fn keep_one_session(
        &mut self,
        since: Option<DateTime<FixedOffset>>,
        until: Option<DateTime<FixedOffset>>,
    ) {
        self.moments
            .retain(|m| until.is_none_or(|until| m.at <= until));
        let older = since.is_some_and(|since| self.moments.iter().all(|m| m.at < since));
        if older && !self.own {
            self.moments.clear();
        }
    }

    pub fn steps(&self) -> Vec<Mark> {
        let did = self.moments.iter().filter_map(|m| match &m.said {
            Said::Did(action) => Some((m.at, action)),
            _ => None,
        });
        did.map(|(at, action)| Mark {
            at: at.with_timezone(&Local).to_rfc3339(),
            kind: Kind::Tool,
            text: action.what.clone(),
            ok: None,
            url: String::new(),
        })
        .collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Request {
    pub at: String,
    pub asked: Vec<String>,
    pub answer: String,
    // What the agent asked and has had no reply to.
    pub question: String,
    pub summary: String,
    pub did: Vec<Action>,
    // Older steps left out of `did`, still counted in `summary`.
    pub more: usize,
    pub files: Vec<String>,
    pub seconds: i64,
    pub news: Vec<Mark>,
    pub open: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Part {
    pub asked: Vec<String>,
    pub question: String,
    pub stopped_at: String,
    pub summary: String,
    pub did: Vec<Action>,
    // Older steps left out of `did`, still counted in `summary`.
    pub more: usize,
    pub files: Vec<String>,
    pub said: String,
}

impl Part {
    pub fn is_empty(&self) -> bool {
        *self == Part::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Parts {
    pub before: Part,
    pub periods: Vec<Part>,
}

fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    // Secrets are hidden after this, whole ones only, so a word is never cut in two.
    let kept: String = text.chars().take(max).collect();
    let whole = kept
        .rfind(char::is_whitespace)
        .map_or(kept.as_str(), |end| &kept[..end]);
    format!("{}...", whole.trim_end())
}

static PASTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<pasted_content[^>]*>(.*?)(?:</pasted_content[^>]*>|\z)")
        .expect("static regex")
});

fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{name}>"))?;
    Some(rest.split_once(&format!("</{name}>"))?.0.trim())
}

// What the person typed, or None for a line the program wrote in their place.
fn person_text(raw: &str) -> Option<String> {
    let mut typed = PASTE
        .split(raw)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(command) = tag(&typed, "command-name").filter(|_| typed.starts_with("<command-")) {
        let args = tag(&typed, "command-args").unwrap_or_default();
        typed = format!("{command} {args}").trim().to_string();
    }
    let program = ["<", "Caveat:", "[Request interrupted"];
    if program.iter().any(|start| typed.starts_with(start)) {
        return None;
    }
    let Some(paste) = PASTE.captures(raw) else {
        return (!typed.is_empty()).then_some(typed);
    };
    if !typed.is_empty() {
        return Some(format!("{typed} (with pasted text)"));
    }
    let first = paste[1].lines().find(|line| !line.trim().is_empty())?;
    Some(format!("{} (pasted text)", cut(first, ACTION_MAX)))
}

fn queued_text(attachment: &Value) -> Option<String> {
    let typed = attachment["type"] == "queued_command"
        && attachment["commandMode"] == "prompt"
        && attachment["isMeta"] != true
        && attachment["origin"]["kind"]
            .as_str()
            .is_none_or(|kind| kind == "human");
    person_text(&text_of(&attachment["prompt"])).filter(|_| typed)
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn relative(path: &str, cwd: &str) -> String {
    if let Some(inside) = path
        .strip_prefix(cwd)
        .map(|p| p.trim_start_matches('/'))
        .filter(|p| !p.is_empty())
    {
        return inside.to_string();
    }
    ["/Users/", "/home/"]
        .iter()
        .find_map(|home| path.strip_prefix(home)?.split_once('/'))
        .map_or_else(|| path.to_string(), |(_, rest)| format!("~/{rest}"))
}

pub(crate) fn edits_file(tool: &str) -> bool {
    matches!(tool, "Edit" | "MultiEdit" | "Write" | "NotebookEdit")
}

fn action_of(tool: &str, input: &Value, cwd: &str) -> Option<Action> {
    let field = |key: &str| input[key].as_str().unwrap_or_default();
    let path = || {
        let at = [field("file_path"), field("notebook_path"), field("path")]
            .into_iter()
            .find(|p| !p.is_empty())
            .unwrap_or_default();
        relative(at, cwd)
    };
    let what = match tool {
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "TaskStop"
        | "ToolSearch" | "Monitor" | "ScheduleWakeup" | "EnterPlanMode" | "ExitPlanMode" => {
            return None
        }
        t if edits_file(t) => format!("Edited {}", path()),
        "Read" => format!("Read {}", path()),
        "Bash" => {
            let said = field("description");
            let command = field("command").lines().next().unwrap_or_default();
            if said.is_empty() {
                format!("Ran {command}")
            } else {
                said.to_string()
            }
        }
        "Grep" | "Glob" => format!("Searched for {}", field("pattern")),
        "Task" | "Agent" => format!("Started an agent: {}", field("description")),
        "WebFetch" => format!("Read {}", field("url")),
        "WebSearch" => format!("Searched the web for {}", field("query")),
        "Skill" => format!("Used the {} skill", field("skill")),
        other => match other.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
            Some((server, name)) => format!("Used {name} in {server}"),
            None => format!("Used {other}"),
        },
    };
    Some(Action {
        tool: tool.to_string(),
        what: cut(&what, ACTION_MAX),
    })
}

fn question_of(input: &Value) -> String {
    let asked: Vec<&str> = input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| q["question"].as_str())
        .collect();
    cut(&asked.join(" "), TEXT_MAX)
}

// The size of the transcript's lines, with "own" when they are certainly this session's, then the
// lines. Agents started by the session itself write their own lines, marked as a sidechain, and are
// not this session.
pub fn of_transcript(text: &str, cwd: &str) -> Option<Work> {
    let mut lines = text.lines();
    let mut head = lines.next()?.split_whitespace();
    let size: u64 = head.next()?.parse().ok()?;
    let mut work = Work {
        partial: size > READ_WHOLE,
        own: head.next() == Some("own"),
        ..Work::default()
    };
    let mut read = BTreeSet::new();
    let mut queued: Vec<(DateTime<FixedOffset>, String)> = Vec::new();
    for line in lines {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry["type"] == "ai-title" {
            if let Some(title) = entry["aiTitle"].as_str() {
                work.title = cut(title, ACTION_MAX);
            }
            continue;
        }
        if entry["isSidechain"] == true
            || entry["isMeta"] == true
            || entry["isCompactSummary"] == true
            || entry["isVisibleInTranscriptOnly"] == true
        {
            continue;
        }
        if let Some(id) = entry["uuid"].as_str() {
            if !read.insert(id.to_string()) {
                continue;
            }
        }
        let at = entry["timestamp"]
            .as_str()
            .and_then(|at| DateTime::parse_from_rfc3339(at).ok());
        let mut note = |said: Said| {
            if let Some(at) = at {
                work.moments.push(Moment { at, said });
            }
        };
        let message = &entry["message"];
        let content = &message["content"];
        match entry["type"].as_str() {
            Some("user") => {
                let raw = text_of(content);
                let command = raw.trim_start().starts_with("<command-");
                if raw.trim_start().starts_with("<local-command-") {
                    let last = work.moments.last().map(|m| &m.said);
                    if matches!(last, Some(Said::Command(_))) {
                        work.moments.pop();
                    }
                    continue;
                }
                let Some(said) = person_text(&raw) else {
                    continue;
                };
                let sent = queued.iter().position(|(typed, text)| {
                    *text == said && at.is_some_and(|at| (at - *typed).num_seconds() <= LAG_SECS)
                });
                if let Some(sent) = sent {
                    queued.remove(sent);
                    continue;
                }
                let said = cut(&said, TEXT_MAX);
                if command {
                    note(Said::Command(said));
                    continue;
                }
                note(Said::Person(said.clone()));
                if work.first_prompt.is_empty() {
                    work.first_prompt = said;
                }
            }
            Some("attachment") => {
                let Some(said) = queued_text(&entry["attachment"]) else {
                    continue;
                };
                note(Said::Person(cut(&said, TEXT_MAX)));
                queued.extend(at.map(|at| (at, said)));
            }
            Some("assistant") => {
                if message["model"] == "<synthetic>" && entry["isApiErrorMessage"] != true {
                    continue;
                }
                let said = text_of(content);
                if !said.trim().is_empty() {
                    note(Said::Agent(cut(&said, TEXT_MAX)));
                }
                for block in content.as_array().into_iter().flatten() {
                    if block["type"] != "tool_use" {
                        continue;
                    }
                    let tool = block["name"].as_str().unwrap_or_default();
                    if tool == "AskUserQuestion" {
                        note(Said::Question(question_of(&block["input"])));
                    } else if let Some(action) = action_of(tool, &block["input"], cwd) {
                        note(Said::Did(action));
                    }
                }
            }
            _ => {}
        }
    }
    Some(work)
}

pub const READ_WHOLE: u64 = 4 * 1024 * 1024;

fn start_of(period: &Period) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(&period.from).ok()
}

fn period_of(periods: &[Period], moment: &Moment) -> Option<usize> {
    let at = moment.at;
    let inside = periods
        .iter()
        .rposition(|p| start_of(p).is_some_and(|from| from <= at));
    let after = inside.map_or(0, |i| i + 1);
    let next_starts_soon = |state: &str| {
        periods.get(after).is_some_and(|next| {
            next.state == state
                && start_of(next).is_some_and(|from| (from - at).num_seconds() <= LAG_SECS)
        })
    };
    let not_working = inside.is_none_or(|i| periods[i].state != "working");
    match &moment.said {
        Said::Person(_) if not_working && next_starts_soon("working") => Some(after),
        Said::Question(_) if next_starts_soon("waiting") => Some(after),
        Said::Agent(_) | Said::Did(_) if not_working => {
            let i = inside?;
            let just_began =
                start_of(&periods[i]).is_some_and(|from| (at - from).num_seconds() <= LAG_SECS);
            if i > 0 && just_began && periods[i - 1].state == "working" {
                Some(i - 1)
            } else {
                Some(i)
            }
        }
        _ => inside,
    }
}

fn counted(n: usize, one: &str, many: &str) -> Option<String> {
    (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
}

pub(crate) fn summary_of(steps: &[Action], files: &[String]) -> String {
    let count = |tools: &[&str]| {
        steps
            .iter()
            .filter(|a| tools.contains(&a.tool.as_str()))
            .map(|a| a.what.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    };
    let known = ["Bash", "Read", "Grep", "Glob", "Task", "Agent"];
    let other = steps
        .iter()
        .filter(|a| !edits_file(&a.tool) && !known.contains(&a.tool.as_str()))
        .count();
    let commands = steps.iter().filter(|a| a.tool == "Bash").count();
    let searches = steps
        .iter()
        .filter(|a| matches!(a.tool.as_str(), "Grep" | "Glob"))
        .count();
    let phrases = [
        counted(files.len(), "file", "files").map(|n| format!("edited {n}")),
        counted(commands, "command", "commands").map(|n| format!("ran {n}")),
        counted(count(&["Read"]), "file", "files").map(|n| format!("read {n}")),
        counted(searches, "time", "times").map(|n| format!("searched {n}")),
        counted(count(&["Task", "Agent"]), "agent", "agents").map(|n| format!("started {n}")),
        counted(other, "other step", "other steps").map(|n| format!("used {n}")),
    ];
    let joined = phrases.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let mut letters = joined.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn end_of(period: &Period) -> Option<DateTime<FixedOffset>> {
    match &period.to {
        Some(to) => parse(to),
        None => Some(parse(&period.from)? + Duration::seconds(period.seconds)),
    }
}

// The time between two moments in which the session was not waiting or idle.
fn worked(from: DateTime<FixedOffset>, to: DateTime<FixedOffset>, periods: &[Period]) -> i64 {
    let away: i64 = periods
        .iter()
        .filter(|p| p.state != "working")
        .filter_map(|p| {
            let shared = end_of(p)?.min(to) - parse(&p.from)?.max(from);
            Some(shared.num_seconds().max(0))
        })
        .sum();
    ((to - from).num_seconds() - away).max(0)
}

fn counts_of(steps: &[Action], files: &[String]) -> String {
    let commands = steps.iter().filter(|a| a.tool == "Bash").count();
    [
        counted(commands, "command", "commands"),
        counted(files.len(), "file", "files"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

struct Asked<'a> {
    asked: Vec<&'a Moment>,
    work: Vec<&'a Moment>,
}

impl Asked<'_> {
    // `now` is the last period while it goes on, for the newest request only.
    fn request(&self, periods: &[Period], now: Option<&Period>) -> Option<Request> {
        let last = self.asked.last()?;
        let busy = now.is_some_and(|p| p.state != "idle");
        let started = busy || !self.work.is_empty();
        let asked: Vec<&Moment> = self
            .asked
            .iter()
            .filter(|m| match m.said {
                Said::Command(_) => started && m.at == last.at,
                _ => true,
            })
            .copied()
            .collect();
        let from = asked.first()?.at;
        let now_at = now.and_then(end_of);
        let just_typed =
            !started && now_at.is_some_and(|now| (now - last.at).num_seconds() <= LAG_SECS);
        let mut out = Request {
            at: from.to_rfc3339(),
            open: busy || just_typed,
            ..Request::default()
        };
        for m in asked.iter().chain(&self.work) {
            match &m.said {
                Said::Person(text) | Said::Command(text) => {
                    out.asked.push(text.clone());
                    continue;
                }
                Said::Agent(text) => out.answer = text.clone(),
                Said::Did(action) => {
                    let file = action.what.trim_start_matches("Edited ");
                    if edits_file(&action.tool) && !out.files.iter().any(|f| f == file) {
                        out.files.push(file.to_string());
                    }
                    out.did.push(action.clone());
                }
                Said::Question(_) => {}
            }
            out.question = match &m.said {
                Said::Question(text) => text.clone(),
                _ => String::new(),
            };
        }
        if now.is_some_and(|p| p.state == "working") {
            out.question.clear();
        }
        out.summary = counts_of(&out.did, &out.files);
        out.more = out.did.len().saturating_sub(STEPS_KEPT);
        out.did.drain(..out.more);
        let to = now_at
            .filter(|_| out.open)
            .or(self.work.last().map(|m| m.at));
        out.seconds = to.map_or(0, |to| worked(from, to, periods));
        Some(out)
    }
}

// What the person typed before any work and what came of it, up to their next message. A slash
// command that started no work is left out.
pub fn requests(moments: &[Moment], periods: &[Period], runs: &[Mark]) -> Vec<Request> {
    let mut groups: Vec<Asked> = Vec::new();
    for moment in moments {
        let typed = matches!(moment.said, Said::Person(_) | Said::Command(_));
        match groups.last_mut() {
            Some(group) if !typed => group.work.push(moment),
            Some(group) if group.work.is_empty() => group.asked.push(moment),
            None if !typed => {}
            _ => groups.push(Asked {
                asked: vec![moment],
                work: Vec::new(),
            }),
        }
    }
    let newest = groups.len().saturating_sub(1);
    let mut out: Vec<Request> = groups
        .iter()
        .enumerate()
        .filter_map(|(i, group)| {
            let now = periods.last().filter(|p| i == newest && p.to.is_none());
            group.request(periods, now)
        })
        .collect();
    let news = runs
        .iter()
        .filter(|m| matches!(m.kind, Kind::Test | Kind::Pull));
    for mark in news {
        let at = parse(&mark.at);
        if let Some(request) = out.iter_mut().rev().find(|r| parse(&r.at) <= at) {
            request.news.push(mark.clone());
        }
    }
    out
}

pub fn parts(periods: &[Period], moments: &[Moment]) -> Parts {
    let mut before = Part::default();
    let mut out = vec![Part::default(); periods.len()];
    let mut steps: Vec<Vec<Action>> = vec![Vec::new(); periods.len() + 1];
    for moment in moments {
        let index = period_of(periods, moment);
        let part = index.map_or(&mut before, |i| &mut out[i]);
        match &moment.said {
            Said::Person(text) | Said::Command(text) => part.asked.push(text.clone()),
            Said::Agent(text) => part.said = text.clone(),
            Said::Question(text) => part.question = text.clone(),
            Said::Did(action) => {
                if edits_file(&action.tool) {
                    let file = action.what.trim_start_matches("Edited ").to_string();
                    if !part.files.contains(&file) {
                        part.files.push(file);
                    }
                }
                steps[index.unwrap_or(periods.len())].push(action.clone());
            }
        }
    }
    let mut stopped = String::new();
    for (i, part) in out.iter_mut().enumerate() {
        if periods[i].state == "waiting" && part.question.is_empty() {
            part.stopped_at = std::mem::take(&mut stopped);
        }
        stopped = steps[i].last().map(|a| a.what.clone()).unwrap_or_default();
        finish(part, std::mem::take(&mut steps[i]));
    }
    finish(&mut before, std::mem::take(&mut steps[periods.len()]));
    Parts {
        before,
        periods: out,
    }
}

fn finish(part: &mut Part, mut steps: Vec<Action>) {
    part.summary = summary_of(&steps, &part.files);
    part.more = steps.len().saturating_sub(STEPS_KEPT);
    steps.drain(..part.more);
    part.did = steps;
}

pub fn scrub(work: &mut Work, saved: &[String]) {
    let clean = |text: &mut String| *text = crate::mcp_read::scrubbed(text, saved);
    clean(&mut work.title);
    clean(&mut work.first_prompt);
    clean(&mut work.screen);
    for moment in &mut work.moments {
        match &mut moment.said {
            Said::Person(text) | Said::Command(text) | Said::Agent(text) | Said::Question(text) => {
                clean(text)
            }
            Said::Did(action) => clean(&mut action.what),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(role: &str, content: Value) -> String {
        json!({ "type": role, "message": { "content": content } }).to_string()
    }

    fn said_at(role: &str, at: &str, content: Value) -> String {
        json!({ "type": role, "timestamp": at, "message": { "content": content } }).to_string()
    }

    fn tool_at(at: &str, name: &str, input: Value) -> String {
        said_at(
            "assistant",
            at,
            json!([{ "type": "tool_use", "name": name, "input": input }]),
        )
    }

    fn transcript(lines: &[String]) -> String {
        format!("1000\n{}\n", lines.join("\n"))
    }

    fn queued(at: &str, attachment: Value) -> String {
        json!({ "type": "attachment", "timestamp": at, "attachment": attachment }).to_string()
    }

    fn typed_meanwhile(at: &str, prompt: Value) -> String {
        queued(
            at,
            json!({ "type": "queued_command", "commandMode": "prompt", "prompt": prompt }),
        )
    }

    fn asked(lines: &[String]) -> Vec<String> {
        of_transcript(&transcript(lines), "/r")
            .unwrap()
            .moments
            .into_iter()
            .filter_map(|m| match m.said {
                Said::Person(text) | Said::Command(text) => Some(text),
                _ => None,
            })
            .collect()
    }

    fn period(state: &'static str, from: &str, to: Option<&str>) -> Period {
        Period {
            state,
            from: from.to_string(),
            to: to.map(str::to_string),
            seconds: 0,
        }
    }

    const T: &str = "2026-11-01T10:";

    fn at(clock: &str) -> String {
        format!("{T}{clock}.000Z")
    }

    fn three_periods() -> Vec<Period> {
        vec![
            period("working", &at("00:00"), Some(&at("10:00"))),
            period("waiting", &at("10:00"), Some(&at("20:00"))),
            period("working", &at("20:00"), None),
        ]
    }

    fn parts_of(lines: &[String], periods: &[Period]) -> Parts {
        let work = of_transcript(&transcript(lines), "/r").unwrap();
        parts(periods, &work.moments)
    }

    #[test]
    fn each_part_says_what_happened_in_it() {
        let parts = parts_of(
            &[
                said_at("user", &at("00:10"), json!("Fix the login bug")),
                tool_at(
                    &at("01:00"),
                    "Read",
                    json!({ "file_path": "/r/src/login.rs" }),
                ),
                tool_at(
                    &at("02:00"),
                    "Edit",
                    json!({ "file_path": "/r/src/login.rs" }),
                ),
                tool_at(
                    &at("03:00"),
                    "Bash",
                    json!({ "command": "cargo test", "description": "Run the tests" }),
                ),
                said_at(
                    "assistant",
                    &at("04:00"),
                    json!([{ "type": "text", "text": "## Done\nThe **tests** pass with `cargo test`." }]),
                ),
                said_at("user", &at("21:00"), json!("Now add a test")),
                tool_at(
                    &at("22:00"),
                    "Edit",
                    json!({ "file_path": "/r/src/lock.rs" }),
                ),
            ],
            &three_periods(),
        );
        let first = &parts.periods[0];
        assert_eq!(first.asked, ["Fix the login bug"]);
        assert_eq!(first.summary, "Edited 1 file, ran 1 command, read 1 file");
        assert_eq!(first.files, ["src/login.rs"]);
        assert_eq!(first.said, "## Done\nThe **tests** pass with `cargo test`.");
        let steps: Vec<&str> = first.did.iter().map(|a| a.what.as_str()).collect();
        assert_eq!(
            steps,
            ["Read src/login.rs", "Edited src/login.rs", "Run the tests"]
        );
        assert_eq!(parts.periods[2].asked, ["Now add a test"]);
        assert_eq!(parts.periods[2].files, ["src/lock.rs"]);
        assert!(parts.before.is_empty());
    }

    #[test]
    fn a_prompt_typed_just_before_the_agent_starts_belongs_to_that_work() {
        let parts = parts_of(
            &[said_at("user", &at("19:30"), json!("Carry on"))],
            &three_periods(),
        );
        assert!(parts.periods[1].asked.is_empty());
        assert_eq!(parts.periods[2].asked, ["Carry on"]);
    }

    #[test]
    fn a_prompt_long_before_the_next_work_stays_where_it_was_typed() {
        let parts = parts_of(
            &[said_at("user", &at("15:00"), json!("Are you there?"))],
            &three_periods(),
        );
        assert_eq!(parts.periods[1].asked, ["Are you there?"]);
    }

    #[test]
    fn a_wait_says_what_the_agent_asked() {
        let parts = parts_of(
            &[tool_at(
                &at("09:30"),
                "AskUserQuestion",
                json!({ "questions": [{ "question": "Which **database**?", "options": [] }] }),
            )],
            &three_periods(),
        );
        assert_eq!(parts.periods[1].question, "Which **database**?");
        assert!(parts.periods[0].did.is_empty(), "a question is not a step");
    }

    #[test]
    fn a_wait_with_no_question_says_what_it_stopped_at() {
        let parts = parts_of(
            &[tool_at(
                &at("09:30"),
                "Bash",
                json!({ "command": "rm -rf build", "description": "Clear the build" }),
            )],
            &three_periods(),
        );
        assert_eq!(parts.periods[1].stopped_at, "Clear the build");
    }

    #[test]
    fn work_noticed_late_stays_with_the_work_before_it() {
        let parts = parts_of(
            &[said_at(
                "assistant",
                &at("10:20"),
                json!([{ "type": "text", "text": "All done." }]),
            )],
            &three_periods(),
        );
        assert_eq!(parts.periods[0].said, "All done.");
        assert!(parts.periods[1].is_empty());
    }

    #[test]
    fn work_from_before_yardbell_watched_is_kept_apart() {
        let parts = parts_of(
            &[said_at("user", "2026-11-01T08:00:00.000Z", json!("Start"))],
            &three_periods(),
        );
        assert_eq!(parts.before.asked, ["Start"]);
        assert!(parts.periods[0].is_empty());
    }

    #[test]
    fn a_part_keeps_its_newest_steps_and_counts_them_all() {
        let lines: Vec<String> = (0..STEPS_KEPT + 5)
            .map(|n| {
                tool_at(
                    &at("01:00"),
                    "Read",
                    json!({ "file_path": format!("/r/{n}.rs") }),
                )
            })
            .collect();
        let parts = parts_of(&lines, &three_periods());
        let first = &parts.periods[0];
        assert_eq!(first.did.len(), STEPS_KEPT);
        assert_eq!(first.more, 5);
        assert_eq!(first.summary, format!("Read {} files", STEPS_KEPT + 5));
    }

    #[test]
    fn a_line_read_twice_counts_once() {
        let line = json!({ "type": "user", "uuid": "a1", "timestamp": at("00:10"), "message": { "content": "Once" } }).to_string();
        let parts = parts_of(&[line.clone(), line], &three_periods());
        assert_eq!(parts.periods[0].asked, ["Once"]);
    }

    #[test]
    fn steps_read_the_way_a_person_would_say_them() {
        let what = |name: &str, input: Value| action_of(name, &input, "/r").map(|a| a.what);
        assert_eq!(
            what("Skill", json!({ "skill": "superpowers:brainstorming" })).unwrap(),
            "Used the superpowers:brainstorming skill"
        );
        assert_eq!(
            what("mcp__linear__get_issue", json!({})).unwrap(),
            "Used get_issue in linear"
        );
        assert_eq!(
            what("Edit", json!({ "file_path": "/Users/me/.claude/notes.md" })).unwrap(),
            "Edited ~/.claude/notes.md"
        );
        assert_eq!(
            what("Read", json!({ "file_path": "/home/me/other/a.rs" })).unwrap(),
            "Read ~/other/a.rs"
        );
        for quiet in [
            "TodoWrite",
            "TaskCreate",
            "TaskUpdate",
            "ToolSearch",
            "Monitor",
        ] {
            assert_eq!(what(quiet, json!({})), None, "{quiet}");
        }
    }

    #[test]
    fn it_finds_the_title_and_first_prompt() {
        let text = transcript(&[
            json!({ "type": "ai-title", "aiTitle": "Fix the login" }).to_string(),
            said("user", json!("Fix the login bug")),
            said(
                "user",
                json!([{ "type": "tool_result", "content": "secret file body" }]),
            ),
        ]);
        let work = of_transcript(&text, "/r").unwrap();
        assert_eq!(work.title, "Fix the login");
        assert_eq!(work.first_prompt, "Fix the login bug");
        let parts = parts(&three_periods(), &work.moments);
        assert!(!format!("{parts:?}").contains("secret file body"));
    }

    #[test]
    fn only_what_a_person_typed_counts_as_a_prompt() {
        let text = transcript(&[
            said("user", json!("<system-reminder>not a person</system-reminder>")),
            json!({ "type": "user", "isMeta": true, "message": { "content": "meta" } }).to_string(),
            json!({ "type": "user", "isCompactSummary": true, "message": { "content": "summary" } }).to_string(),
            said("user", json!("[Request interrupted by user]")),
            said("user", json!("The real one")),
        ]);
        let work = of_transcript(&text, "/r").unwrap();
        assert_eq!(work.first_prompt, "The real one");
    }

    #[test]
    fn a_message_typed_while_the_agent_works_is_a_message() {
        let picture = json!([
            { "type": "text", "text": "[Image #1] and this" },
            { "type": "image", "source": { "type": "base64", "data": "" } },
        ]);
        assert_eq!(
            asked(&[
                typed_meanwhile(&at("00:10"), json!("also fix the logout")),
                typed_meanwhile(&at("00:20"), picture),
            ]),
            ["also fix the logout", "[Image #1] and this"]
        );
    }

    #[test]
    fn a_note_from_the_program_is_not_a_message() {
        let note = |mut fields: Value| {
            fields["type"] = json!("queued_command");
            fields["prompt"] = json!("a helper finished");
            queued(&at("00:10"), fields)
        };
        assert_eq!(
            asked(&[
                said_at("user", &at("00:05"), json!("The real one")),
                note(json!({ "commandMode": "task-notification" })),
                note(json!({ "commandMode": "prompt", "isMeta": true })),
                note(json!({ "commandMode": "prompt", "origin": { "kind": "peer" } })),
            ]),
            ["The real one"]
        );
    }

    #[test]
    fn a_queued_message_sent_again_is_one_message() {
        let again = |clock: &str| said_at("user", &at(clock), json!("carry on"));
        assert_eq!(
            asked(&[
                typed_meanwhile(&at("00:10"), json!("carry on")),
                again("00:15"),
                again("09:00"),
            ]),
            ["carry on", "carry on"],
            "the same words much later are a new message"
        );
    }

    #[test]
    fn a_message_that_starts_with_a_paste_counts() {
        let paste = "<pasted_content id=\"a\">\nlog\n</pasted_content id=\"a\">";
        for (raw, reads) in [
            (
                format!("{paste}\nwhy does this fail?"),
                "why does this fail? (with pasted text)",
            ),
            (
                format!("look at this\n{paste}\nand say why"),
                "look at this\nand say why (with pasted text)",
            ),
            (paste.to_string(), "log (pasted text)"),
            (
                "<pasted_content id=\"a\">\n\nno end to it".to_string(),
                "no end to it (pasted text)",
            ),
        ] {
            assert_eq!(asked(&[said_at("user", &at("00:10"), json!(raw))]), [reads]);
        }
    }

    #[test]
    fn a_slash_command_reads_as_it_was_typed() {
        let command = |raw: &str| asked(&[said_at("user", &at("00:10"), json!(raw))]);
        assert_eq!(
            command("<command-name>/code-review</command-name><command-args>high</command-args>"),
            ["/code-review high"]
        );
        assert_eq!(
            command("<command-message>fix</command-message>\n<command-name>/fix</command-name>\n<command-args></command-args>"),
            ["/fix"]
        );
    }

    #[test]
    fn what_the_program_says_for_the_agent_is_not_an_answer() {
        let program = |text: &str, error: bool| {
            json!({ "type": "assistant", "timestamp": at("01:00"), "isApiErrorMessage": error,
                "message": { "model": "<synthetic>", "content": [{ "type": "text", "text": text }] } })
            .to_string()
        };
        let moments = |line: String| {
            let lines = [said_at("user", &at("00:10"), json!("Go")), line];
            of_transcript(&transcript(&lines), "/r").unwrap().moments
        };
        assert_eq!(moments(program("No response requested.", false)).len(), 1);
        assert_eq!(
            moments(program("API Error: overloaded", true)).len(),
            2,
            "an error is how it ended"
        );
    }

    #[test]
    fn a_session_nobody_typed_in_yet_is_readable() {
        let work = of_transcript("0 own\n", "/r").unwrap();
        assert!(work.own && work.moments.is_empty() && !work.partial);
        assert!(!of_transcript("0\n", "/r").unwrap().own);
    }

    #[test]
    fn a_cut_never_leaves_part_of_a_secret() {
        let secret = "shh-secret-value-1";
        let command = format!("curl {} {secret} x", "a".repeat(ACTION_MAX - 15));
        let text = transcript(&[
            said_at("user", &at("00:10"), json!("Go")),
            tool_at(&at("01:00"), "Bash", json!({ "command": command })),
        ]);
        let mut work = of_transcript(&text, "/r").unwrap();
        scrub(&mut work, &[secret.to_string()]);
        let steps = format!("{:?}", work.moments);
        assert!(!steps.contains("shh"), "{steps}");
    }

    fn requests_of(lines: &[String], periods: &[Period], runs: &[Mark]) -> Vec<Request> {
        let work = of_transcript(&transcript(lines), "/r").unwrap();
        requests(&work.moments, periods, runs)
    }

    fn answer_at(at: &str, text: &str) -> String {
        said_at("assistant", at, json!([{ "type": "text", "text": text }]))
    }

    fn typed_at(at: &str, text: &str) -> String {
        said_at("user", at, json!(text))
    }

    fn ran_at(at: &str, what: &str) -> String {
        tool_at(at, "Bash", json!({ "command": what }))
    }

    fn lasting(state: &'static str, from: &str, to: Option<&str>, seconds: i64) -> Period {
        Period {
            seconds,
            ..period(state, from, to)
        }
    }

    fn mark(kind: Kind, at: &str, text: &str) -> Mark {
        Mark {
            at: at.to_string(),
            kind,
            text: text.to_string(),
            ok: None,
            url: String::new(),
        }
    }

    #[test]
    fn each_request_has_what_was_asked_and_how_it_ended() {
        let edit = |clock: &str, file: &str| {
            tool_at(
                &at(clock),
                "Edit",
                json!({ "file_path": format!("/r/{file}") }),
            )
        };
        let found = requests_of(
            &[
                typed_at(&at("00:10"), "Fix the login bug"),
                tool_at(
                    &at("01:00"),
                    "Read",
                    json!({ "file_path": "/r/src/login.rs" }),
                ),
                answer_at(&at("01:30"), "I see the cause."),
                edit("02:00", "src/login.rs"),
                edit("02:30", "src/login.rs"),
                ran_at(&at("03:00"), "cargo test"),
                answer_at(&at("04:10"), "## Done\nThe **tests** pass."),
                typed_at(&at("21:00"), "Now add a test"),
                edit("22:00", "src/lock.rs"),
                answer_at(&at("23:00"), "Added one."),
            ],
            &[],
            &[],
        );
        assert_eq!(found.len(), 2, "oldest first: {found:?}");
        let first = &found[0];
        assert_eq!(first.at, "2026-11-01T10:00:10+00:00");
        assert_eq!(first.asked, ["Fix the login bug"]);
        assert_eq!(first.answer, "## Done\nThe **tests** pass.");
        assert_eq!(first.summary, "1 command, 1 file");
        assert_eq!(first.files, ["src/login.rs"]);
        let steps: Vec<&str> = first.did.iter().map(|a| a.what.as_str()).collect();
        assert_eq!(
            steps,
            [
                "Read src/login.rs",
                "Edited src/login.rs",
                "Edited src/login.rs",
                "Ran cargo test"
            ]
        );
        assert_eq!((first.more, first.seconds, first.open), (0, 240, false));
        assert_eq!(found[1].asked, ["Now add a test"]);
        assert_eq!(found[1].answer, "Added one.");
        assert_eq!(found[1].summary, "1 file");
    }

    #[test]
    fn messages_before_any_work_are_one_request() {
        let found = requests_of(
            &[
                typed_at(&at("00:10"), "Fix the login"),
                said_at("user", &at("00:15"), json!("[Request interrupted by user]")),
                typed_at(&at("00:20"), "Only on the phone"),
                ran_at(&at("01:00"), "ls"),
            ],
            &[],
            &[],
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].asked, ["Fix the login", "Only on the phone"]);
        assert_eq!(found[0].at, "2026-11-01T10:00:10+00:00");
    }

    #[test]
    fn a_message_sent_during_the_work_starts_its_own_request() {
        let found = requests_of(
            &[
                typed_at(&at("00:00"), "Fix the login"),
                ran_at(&at("01:00"), "ls"),
                typed_meanwhile(&at("02:00"), json!("Also fix the logout")),
                ran_at(&at("03:00"), "cargo test"),
                answer_at(&at("04:00"), "Both work."),
            ],
            &[],
            &[],
        );
        let asked: Vec<&str> = found.iter().map(|r| r.asked[0].as_str()).collect();
        assert_eq!(asked, ["Fix the login", "Also fix the logout"]);
        assert_eq!(found[0].answer, "");
        assert_eq!(found[0].did.len(), 1);
        assert_eq!(found[1].answer, "Both work.");
    }

    #[test]
    fn time_waiting_for_the_person_is_not_counted() {
        let lines = [
            typed_at(&at("00:00"), "Fix the login"),
            ran_at(&at("01:00"), "ls"),
            answer_at(&at("10:00"), "Done."),
        ];
        let seconds = |periods: &[Period]| requests_of(&lines, periods, &[])[0].seconds;
        assert_eq!(seconds(&[]), 600, "Yardbell was not watching");
        let waited = [
            lasting("working", &at("00:00"), Some(&at("02:00")), 120),
            lasting("waiting", &at("02:00"), Some(&at("08:00")), 360),
            lasting("working", &at("08:00"), Some(&at("10:00")), 120),
            lasting("idle", &at("10:00"), None, 900),
        ];
        assert_eq!(seconds(&waited), 240);
        let idle = [
            lasting("idle", &at("04:00"), Some(&at("05:00")), 60),
            lasting("working", &at("05:00"), Some(&at("09:00")), 240),
            lasting("idle", &at("09:00"), None, 900),
        ];
        assert_eq!(seconds(&idle), 480, "nor is the time it did nothing");
    }

    #[test]
    fn test_runs_and_pull_request_news_go_to_the_request_they_fell_in() {
        let runs = [
            mark(Kind::Test, "2026-11-01T09:00:00+00:00", "before it all"),
            mark(Kind::Test, "2026-11-01T12:03:00+02:00", "1 failed"),
            mark(Kind::Tool, "2026-11-01T12:04:00+02:00", "Bash: ls"),
            mark(
                Kind::Pull,
                "2026-11-01T12:20:00+02:00",
                "Pull request opened",
            ),
            mark(Kind::Test, "2026-11-01T12:22:00+02:00", "2 passed"),
        ];
        let found = requests_of(
            &[
                typed_at(&at("00:00"), "Fix the login"),
                ran_at(&at("01:00"), "cargo test"),
                typed_at(&at("21:00"), "Again"),
                ran_at(&at("21:30"), "cargo test"),
            ],
            &[],
            &runs,
        );
        let news =
            |n: usize| -> Vec<&str> { found[n].news.iter().map(|m| m.text.as_str()).collect() };
        assert_eq!(news(0), ["1 failed", "Pull request opened"]);
        assert_eq!(news(1), ["2 passed"]);
    }

    #[test]
    fn a_command_that_did_nothing_is_left_out() {
        let command = |clock: &str, name: &str| {
            typed_at(
                &at(clock),
                &format!("<command-name>{name}</command-name><command-args></command-args>"),
            )
        };
        let printed = |clock: &str| {
            typed_at(
                &at(clock),
                "<local-command-stdout>Set</local-command-stdout>",
            )
        };
        let lines = [
            command("00:00", "/clear"),
            typed_at(&at("00:10"), "Fix the login"),
            command("00:20", "/effort"),
            printed("00:21"),
            ran_at(&at("01:00"), "ls"),
            command("05:00", "/code-review"),
            answer_at(&at("06:00"), "Two findings."),
            command("09:00", "/clear"),
        ];
        let idle = [lasting("idle", &at("06:30"), None, 600)];
        let found = requests_of(&lines, &idle, &[]);
        let asked: Vec<_> = found.iter().map(|r| r.asked.join(" | ")).collect();
        assert_eq!(asked, ["Fix the login", "/code-review"]);

        let working = [lasting("working", &at("09:01"), None, 30)];
        let found = requests_of(&lines, &working, &[]);
        assert_eq!(found.last().unwrap().asked, ["/clear"]);
        assert!(found.last().unwrap().open, "it may still do something");
    }

    #[test]
    fn the_request_being_worked_on_is_open() {
        let lines = [
            typed_at(&at("00:00"), "Fix the login"),
            answer_at(&at("01:00"), "Done."),
            typed_at(&at("05:00"), "Now the logout"),
            ran_at(&at("06:00"), "ls"),
        ];
        let open = |periods: &[Period]| -> Vec<bool> {
            let found = requests_of(&lines, periods, &[]);
            found.iter().map(|r| r.open).collect()
        };
        let working = [lasting("working", &at("05:00"), None, 180)];
        assert_eq!(open(&working), [false, true]);
        assert_eq!(requests_of(&lines, &working, &[])[1].seconds, 180, "to now");
        assert_eq!(
            open(&[lasting("waiting", &at("06:10"), None, 60)]),
            [false, true]
        );
        assert_eq!(
            open(&[lasting("idle", &at("06:10"), None, 60)]),
            [false, false]
        );
        let ended = [lasting("working", &at("05:00"), Some(&at("07:00")), 120)];
        assert_eq!(open(&ended), [false, false]);
        assert_eq!(open(&[]), [false, false]);

        let just_typed = [typed_at(&at("05:00"), "Now the logout")];
        let idle = |seconds: i64| [lasting("idle", &at("01:00"), None, seconds)];
        let now = |seconds: i64| requests_of(&just_typed, &idle(seconds), &[])[0].open;
        assert!(now(245), "Yardbell has not noticed yet that it works");
        assert!(!now(600), "nothing came of it");
    }

    #[test]
    fn a_question_stays_until_it_has_an_answer() {
        let ask = |text: &str| json!({ "questions": [{ "question": text, "options": [] }] });
        let mut lines = vec![
            typed_at(&at("00:00"), "Fix the login"),
            answer_at(&at("01:00"), "One thing first."),
            tool_at(&at("01:01"), "AskUserQuestion", ask("Which **database**?")),
        ];
        let found = requests_of(&lines, &[], &[]);
        assert_eq!(found[0].question, "Which **database**?");
        assert!(found[0].did.is_empty(), "a question is not a step");
        let asks = |state: &'static str| {
            let now = [lasting(state, &at("01:05"), None, 60)];
            requests_of(&lines, &now, &[])[0].question.clone()
        };
        assert_eq!(asks("waiting"), "Which **database**?");
        assert_eq!(asks("working"), "", "it works again, so it was answered");
        lines.push(ran_at(&at("03:00"), "ls"));
        assert_eq!(requests_of(&lines, &[], &[])[0].question, "");
    }

    #[test]
    fn a_long_request_keeps_its_newest_steps_and_counts_them_all() {
        let mut lines = vec![typed_at(&at("00:00"), "Go")];
        lines.extend((0..STEPS_KEPT + 5).map(|n| ran_at(&at("01:00"), &format!("step {n}"))));
        let found = requests_of(&lines, &[], &[]);
        assert_eq!((found[0].did.len(), found[0].more), (STEPS_KEPT, 5));
        assert_eq!(found[0].did[0].what, "Ran step 5");
        assert_eq!(found[0].summary, format!("{} commands", STEPS_KEPT + 5));
    }

    #[test]
    fn work_before_the_first_message_is_nobodys_request() {
        let found = requests_of(
            &[ran_at(&at("00:00"), "ls"), typed_at(&at("05:00"), "Go on")],
            &[],
            &[],
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].did.is_empty());
        assert!(requests_of(&[ran_at(&at("00:00"), "ls")], &[], &[]).is_empty());
    }

    #[test]
    fn a_sidechain_is_not_this_session() {
        let text = transcript(&[
            said("user", json!("Mine")),
            json!({ "type": "assistant", "isSidechain": true, "timestamp": at("01:00"), "message": { "content": [
                { "type": "tool_use", "name": "Edit", "input": { "file_path": "/r/other.rs" } },
                { "type": "text", "text": "from a helper" },
            ] } })
            .to_string(),
        ]);
        let work = of_transcript(&text, "/r").unwrap();
        assert!(parts(&three_periods(), &work.moments).periods[0].is_empty());
    }

    #[test]
    fn long_and_broken_text_is_handled() {
        let long = "x".repeat(TEXT_MAX + 5);
        let text = transcript(&[
            "{ cut off by the read".to_string(),
            "not json".to_string(),
            said("user", json!(long)),
            tool_at(&at("01:00"), "Bash", json!({ "command": "y".repeat(500) })),
            tool_at("not a time", "Bash", json!({ "command": "lost" })),
        ]);
        let work = of_transcript(&text, "/r").unwrap();
        assert_eq!(work.first_prompt.chars().count(), TEXT_MAX + 3);
        let parts = parts(&three_periods(), &work.moments);
        assert!(parts.periods[0].did[0].what.chars().count() <= ACTION_MAX + 3);
        assert_eq!(parts.periods[0].did.len(), 1);
    }

    #[test]
    fn a_long_transcript_says_it_is_partial() {
        let text = format!("{}\n{}\n", READ_WHOLE + 1, said("user", json!("Go")));
        assert!(of_transcript(&text, "/r").unwrap().partial);
        assert!(
            !of_transcript(&transcript(&[said("user", json!("Go"))]), "/r")
                .unwrap()
                .partial
        );
    }

    #[test]
    fn nothing_readable_is_none() {
        assert_eq!(of_transcript("", "/r"), None);
        assert_eq!(of_transcript("no size\n", "/r"), None);
    }

    #[test]
    fn saved_secrets_are_removed() {
        let text = transcript(&[
            said_at("user", &at("00:10"), json!("Use shh-secret-1 please")),
            tool_at(
                &at("01:00"),
                "Bash",
                json!({ "command": "curl -H shh-secret-1 x" }),
            ),
            said_at(
                "assistant",
                &at("02:00"),
                json!([{ "type": "text", "text": "Sent shh-secret-1." }]),
            ),
        ]);
        let mut work = of_transcript(&text, "/r").unwrap();
        scrub(&mut work, &["shh-secret-1".to_string()]);
        assert!(!serde_json::to_string(&work)
            .unwrap()
            .contains("shh-secret-1"));
        let parts = parts(&three_periods(), &work.moments);
        assert!(!format!("{parts:?}").contains("shh-secret-1"));
    }
}
