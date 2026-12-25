use super::{actor, Entry, Who};
use crate::dispatch::{review_told, step_subject, ReviewOf};
use serde_json::{json, Value};

fn text<'a>(from: &'a Value, key: &str) -> &'a str {
    from[key].as_str().unwrap_or_default()
}

fn was_edited(step: &Value) -> bool {
    step["original"].is_object()
}

// The step as it ran, in words that fit after "Approved", and apart from them the words somebody
// wrote for an agent or for the memory: an instruction can quote anything, such as a failing test.
fn described(step: &Value) -> (String, String) {
    let input = &step["input"];
    match text(step, "tool") {
        "send_to_session" => (
            format!(
                "a message to {} on {}",
                text(input, "name"),
                text(input, "machine")
            ),
            text(input, "text").to_string(),
        ),
        "remember" => {
            let entry = [text(input, "entry"), text(input, "old")];
            let entry = entry.into_iter().find(|t| !t.is_empty());
            (
                "a change of your memory".to_string(),
                entry.unwrap_or_default().to_string(),
            )
        }
        "add_deploy_step" => (
            format!("adding a deploy step to {}", text(input, "on")),
            text(input, "text").to_string(),
        ),
        "tick_deploy_step" => (
            format!(
                "{} a deploy step of {}",
                if input["done"] == false {
                    "unticking"
                } else {
                    "ticking"
                },
                text(input, "on")
            ),
            text(input, "text").to_string(),
        ),
        _ => {
            let task = text(input, "prompt").lines().find(|l| !l.trim().is_empty());
            let mut ran = step.clone();
            ran["original"] = Value::Null;
            (step_subject(&ran), task.unwrap_or_default().to_string())
        }
    }
}

// What has a better line of its own: a merge says which commit, and a run tells what happened
// to it.
const TOLD_ELSEWHERE: [&str; 3] = ["merge_pull", "answer_run", "run_pipeline"];

fn says_little(who: Who, tool: &str) -> bool {
    who == Who::Pipeline || TOLD_ELSEWHERE.contains(&tool)
}

fn line(who: Who, what: &str, words: &str, conversation: &str, step: &Value) -> Entry {
    let (about, said) = described(step);
    let tool = text(step, "tool");
    let (input, of) = (&step["input"], &step["review"]);
    let first = |key: &str| {
        let found = [text(of, key), text(input, key)];
        found
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default()
            .to_string()
    };
    Entry::by(who, what, format!("{words} {about}"))
        .outside(said)
        .tool(tool)
        .conversation(conversation)
        .session(&first("machine"), &first("name"))
        .folder(&first("folder"))
        .branch(&first("branch"))
        .quiet(says_little(who, tool))
}

// Nobody asks about these: Yardbell sends and starts them by itself.
fn by_yardbell(step: &Value) -> Option<(&'static str, &'static str)> {
    match text(step, "tool") {
        "send_to_session" => Some(("message.sent", "Sent")),
        "start_session" if step["review"].is_object() => Some(("review.started", "Asked for")),
        _ => None,
    }
}

pub fn approved(conversation: &str, step: &Value) -> Entry {
    let who = actor();
    let itself = by_yardbell(step).filter(|_| who == Who::Yardbell);
    let words = match was_edited(step) {
        true => "Edited and approved",
        false => "Approved",
    };
    let (what, words) = itself.unwrap_or(("step.approved", words));
    line(who, what, words, conversation, step)
}

// A run's own turn in Dispatch turns down by itself whatever a run may not do.
pub fn refused(conversation: &str, step: &Value) -> Entry {
    let who = actor();
    let entry = line(who, "step.rejected", "Refused", conversation, step);
    let quiet = entry.quiet || who == Who::Yardbell;
    entry.quiet(quiet)
}

// A step that ran without asking, with how it went.
pub fn ran(who: Who, conversation: &str, step: &Value, outcome: &Result<Value, String>) -> Entry {
    let itself = by_yardbell(step).filter(|_| who == Who::Yardbell);
    let (what, words) = match who {
        Who::Pipeline => ("step.approved", "Step of a run:"),
        Who::Ai => ("ai.acted", "The AI did:"),
        _ => itself.unwrap_or(("step.approved", "Allowed by your rules:")),
    };
    let entry = line(who, what, words, conversation, step);
    match outcome {
        Ok(_) => entry,
        Err(e) => {
            let text = format!("{}, but it failed", entry.text);
            Entry { text, ..entry }
                .outside(e.as_str())
                .why("failed")
                .quiet(false)
        }
    }
}

pub fn failed(conversation: &str, step: &Value, error: &str) -> Entry {
    line(actor(), "step.failed", "It failed:", conversation, step)
        .outside(error)
        .quiet(false)
}

pub fn barred(conversation: &str, tool: &str, input: &Value, review: Option<&ReviewOf>) -> Entry {
    let step = json!({ "tool": tool, "input": input, "review": review });
    line(
        Who::Yardbell,
        "step.rejected",
        "Your rules refused",
        conversation,
        &step,
    )
    .why("rule")
}

pub fn refused_by_line(
    conversation: &str,
    tool: &str,
    input: &Value,
    review: Option<&ReviewOf>,
) -> Entry {
    let step = json!({ "tool": tool, "input": input, "review": review });
    line(
        Who::Ai,
        "step.rejected",
        "The AI may not take this step:",
        conversation,
        &step,
    )
    .why("line")
    .quiet(false)
}

pub fn refused_by_rule(
    conversation: &str,
    tool: &str,
    input: &Value,
    review: Option<&ReviewOf>,
    rule: &str,
) -> Entry {
    let step = json!({ "tool": tool, "input": input, "review": review });
    line(
        Who::Ai,
        "step.rejected",
        &format!("The AI rule \"{rule}\" refused"),
        conversation,
        &step,
    )
    .why("ai_rule")
    .quiet(false)
}

pub fn reviewed(conversation: &str, review: &Value) -> Entry {
    let of = &review["of"];
    let entry = Entry::by(Who::Dispatch, "review.finished", review_told(review))
        .outside(text(review, "summary"))
        .conversation(conversation)
        .session(text(review, "machine"), text(review, "name"))
        .branch(text(of, "branch"));
    let entry = match of["pull"]["url"].as_str() {
        Some(url) => entry.pull_at(url),
        None => entry,
    };
    entry.commit(text(&of["pin"], "head"))
}

// What the person did with a review's findings.
pub fn settled(conversation: &str, review: &Value) -> Entry {
    let (of, outcome) = (&review["of"], &review["outcome"]);
    let count = outcome["findings"].as_array().map_or(0, Vec::len);
    let findings = match count {
        1 => "1 finding".to_string(),
        n => format!("{n} findings"),
    };
    let (what, words) = match outcome["decision"].as_str() {
        Some("sent") => (
            "message.sent",
            format!("Sent {findings} of a review to {}", text(outcome, "to")),
        ),
        Some("started") => (
            "review.settled",
            format!("Started a session on {findings} of a review"),
        ),
        _ => (
            "review.settled",
            format!("Dismissed a review. {}", review_told(review)),
        ),
    };
    Entry::acted(what, words)
        .conversation(conversation)
        .session(text(of, "machine"), text(of, "name"))
        .branch(text(of, "branch"))
}
