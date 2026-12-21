use super::{read, Entry, How, PullNote, Who};
use crate::pulls::{both, noun_of, PullView};
use chrono::{DateTime, Local};

pub fn named(pull: &PullNote) -> String {
    let noun = noun_of(&pull.forge, pull.number);
    match pull.repo.as_str() {
        "" => noun,
        repo => format!("{noun} in {repo}"),
    }
}

// A merge has its line even when a step asked for it: this one says which commit and how.
pub fn merged(pull: &PullView, how: How) -> Entry {
    let what = match how {
        How::Automatic => "pull.auto_merged",
        _ => "pull.merged",
    };
    Entry::acted(what, format!("Merged {}", named(&pull.into())))
        .pull(pull)
        .how(how)
        .quiet(false)
}

pub fn merge_asked(machine: &str, session: &str, pull: &PullView) -> Entry {
    let text = format!(
        "{session} asked to merge {}",
        noun_of(&pull.forge, pull.number)
    );
    Entry::by(Who::Yardbell, "pull.merge_asked", text)
        .session(machine, session)
        .pull(pull)
}

pub fn not_merged(pull: &PullView, why: &str) -> Entry {
    let text = format!("Could not merge {}", named(&pull.into()));
    Entry::acted("pull.merge_failed", text)
        .pull(pull)
        .outside(why)
}

pub fn forge_name(forge: &str) -> &'static str {
    match forge {
        "gitlab" => "GitLab",
        _ => "GitHub",
    }
}

fn titled(pull: &PullNote) -> String {
    let named = named(pull);
    format!("{}{}", named[..1].to_uppercase(), &named[1..])
}

// What happened to a pull request at its forge and was only seen from here.
fn at_forge(what: &str, text: String, pull: &PullNote) -> Entry {
    Entry {
        pull: Some(pull.clone()),
        ..Entry::by(Who::OutsideTool, what, text).from(forge_name(&pull.forge))
    }
}

pub fn opened(pull: &PullNote) -> Entry {
    at_forge("pull.opened", format!("{} was opened", titled(pull)), pull)
}

pub fn checked(pull: &PullNote, passed: bool) -> Entry {
    let (how, why) = match passed {
        true => ("passed", "pass"),
        false => ("failed", "fail"),
    };
    let text = format!("The checks of {} {how}", named(pull));
    at_forge("pull.checks", text, pull).why(why)
}

pub fn ready(pull: &PullNote) -> Entry {
    let text = format!("{} is ready for your approval", titled(pull));
    at_forge("pull.ready", text, pull)
}

pub fn approved(pull: &PullNote, by: &[String]) -> Entry {
    let forge = forge_name(&pull.forge);
    let text = format!("{} was approved on {forge}", titled(pull));
    let by = match by {
        [] => String::new(),
        names => format!("Approved by {}", both(names)),
    };
    at_forge("pull.approved", text, pull)
        .outside(by)
        .how(How::Forge)
}

pub fn sent_back(pull: &PullNote) -> Entry {
    let text = format!("A reviewer asked for changes on {}", named(pull));
    at_forge("pull.sent_back", text, pull)
}

pub fn closed(pull: &PullNote) -> Entry {
    let text = format!("{} was closed without a merge", titled(pull));
    at_forge("pull.closed", text, pull)
}

// A merge that was not made here. `merged` is when it happened, as the forge tells it.
pub fn merged_outside(
    pull: &PullNote,
    approved: bool,
    merged: &str,
    now: DateTime<Local>,
) -> Entry {
    let forge = forge_name(&pull.forge);
    let ago = read::time(merged).map_or(0, |at| (now.fixed_offset() - at).num_hours());
    let ago = match ago {
        ..=0 => String::new(),
        1..48 => format!(" {ago} h ago"),
        _ => format!(" {} days ago", ago / 24),
    };
    let text = format!("{} was merged on {forge}{ago}", titled(pull));
    Entry {
        how: approved.then_some(How::Forge),
        merged: merged.to_string(),
        ..at_forge("pull.merged", text, pull)
    }
}

// What the forge knows about a merge: when it was and which commit it made.
pub fn landed(pull: &PullNote, merged: &str, commit: &str) -> Entry {
    let text = format!(
        "{} went into its base branch as {}",
        titled(pull),
        commit.get(..8).unwrap_or(commit)
    );
    Entry {
        merged: merged.to_string(),
        ..at_forge("pull.shipped", text, pull).commit(commit)
    }
}

pub fn live(pull: &PullNote, merged: &str, release: &str) -> Entry {
    let text = format!("{} is live in {release}", titled(pull));
    Entry {
        merged: merged.to_string(),
        release: release.to_string(),
        ..at_forge("pull.live", text, pull)
    }
}
