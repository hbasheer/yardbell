use super::{took, Entry, Who};
use crate::insights::Record;
use chrono::{DateTime, Local};

pub struct Started<'a> {
    pub machine: &'a str,
    pub name: &'a str,
    pub agent: &'a str,
    pub folder: &'a str,
    pub branch: &'a str,
    pub ticket: &'a str,
    pub task: &'a str,
    pub resumed: bool,
}

pub fn started(s: &Started<'_>) -> Entry {
    let word = match s.resumed {
        true => "Resumed",
        false => "Started",
    };
    let ticket = match s.ticket {
        "-" => "",
        ticket => ticket,
    };
    let task = s.task.lines().find(|l| !l.trim().is_empty());
    let text = format!("{word} {} in {} on {}", s.agent, s.folder, s.machine);
    Entry::acted("session.started", text)
        .outside(task.unwrap_or_default())
        .session(s.machine, s.name)
        .folder(s.folder)
        .branch(s.branch)
        .ticket(ticket)
}

pub fn stopped(machine: &str, name: &str) -> Entry {
    Entry::acted("session.stopped", format!("Stopped {name} on {machine}")).session(machine, name)
}

fn seen(what: &str, rec: &Record, text: String, now: DateTime<Local>) -> Entry {
    Entry::by(Who::Yardbell, what, text)
        .at(now)
        .session(&rec.machine, &rec.name)
        .folder(&rec.folder)
        .branch(&rec.branch)
}

pub fn idle(rec: &Record, now: DateTime<Local>) -> Entry {
    let text = format!("{} went idle on {}", rec.name, rec.machine);
    seen("session.idle", rec, text, now)
}

pub fn finished(rec: &Record, now: DateTime<Local>) -> Entry {
    let since = rec.marks.first().map_or("", |m| m.at.as_str());
    let took = took(since, now);
    let text = format!("{} ended on {}{took}", rec.name, rec.machine);
    seen("session.finished", rec, text, now)
}
