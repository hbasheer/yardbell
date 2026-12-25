use super::{Entry, Who};
use crate::ai::answers::{day, Remembered};

pub fn asked(conversation: &str, question: &str) -> Entry {
    Entry::by(Who::Ai, "ai.asked", "Asked you on Now")
        .outside(question)
        .conversation(conversation)
}

pub fn answered(conversation: &str, question: &str, answer: &str) -> Entry {
    Entry::by(Who::You, "ai.answered", "Answered the AI's question")
        .outside(format!("{question}\n{answer}"))
        .conversation(conversation)
}

pub fn handed_back(conversation: &str, title: &str) -> Entry {
    Entry::by(Who::Ai, "ai.handed_back", "Handed work back to you")
        .outside(title)
        .conversation(conversation)
}

pub fn sent_back(conversation: &str, line: &str) -> Entry {
    Entry::by(Who::You, "ai.sent_back", "Sent the AI's work back")
        .outside(line)
        .conversation(conversation)
}

pub fn took(conversation: &str, id: &str, title: &str, place: &str, source: &str) -> Entry {
    Entry::by(
        Who::Ai,
        "ai.took",
        format!("The AI took {id} from {source}, for {place}"),
    )
    .outside(title)
    .conversation(conversation)
}

pub fn stuck(conversation: &str, title: &str) -> Entry {
    Entry::by(
        Who::Ai,
        "ai.stuck",
        "The AI could not go on after 3 tries. It tries again later and keeps your answers; take it over to go on yourself",
    )
    .outside(title)
    .conversation(conversation)
}

pub fn left(id: &str, why: &str) -> Entry {
    Entry::by(Who::Ai, "ai.left", format!("The AI left {id}: {why}"))
}

pub fn next_started(ids: &[String]) -> Entry {
    Entry::by(
        Who::You,
        "ai.next_started",
        format!("You gave the AI {}", ids.join(", ")),
    )
}

pub fn next_skipped(id: &str) -> Entry {
    Entry::by(
        Who::You,
        "ai.next_skipped",
        format!("You told the AI not to take {id}"),
    )
}

pub fn used_answer(conversation: &str, r: &Remembered) -> Entry {
    Entry::by(
        Who::Ai,
        "ai.used_answer",
        format!(
            "The AI used your answer on {} from {} instead of asking",
            r.about,
            day(&r.at)
        ),
    )
    .outside(&r.answer)
    .conversation(conversation)
    .answer(&r.id)
}

pub fn not_asked(conversation: &str, r: &Remembered) -> Entry {
    Entry::by(
        Who::Ai,
        "ai.not_asked",
        format!(
            "The AI did not ask about {}: you asked it not to on {}",
            r.about,
            day(&r.at)
        ),
    )
    .conversation(conversation)
    .answer(&r.id)
}

pub fn joined(conversation: &str, about: &str, title: &str) -> Entry {
    Entry::by(
        Who::Ai,
        "ai.joined",
        format!("The AI waits for your answer on {about}, already asked for {title}"),
    )
    .conversation(conversation)
}

pub fn remembered(r: &Remembered, words: &str) -> Entry {
    let which = match r.replaced {
        Some(_) => "your new answer",
        None => "your answer",
    };
    Entry::by(
        Who::Ai,
        "ai.remembered",
        format!("The AI will remember {which} on {} for {words}", r.about),
    )
    .outside(&r.answer)
    .conversation(&r.conversation)
    .answer(&r.id)
}

pub fn dismissed(r: &Remembered, words: &str) -> Entry {
    Entry::by(
        Who::You,
        "ai.dismissed",
        format!("You asked the AI not to ask about {} for {words}", r.about),
    )
    .conversation(&r.conversation)
    .answer(&r.id)
}

pub fn not_remembered(conversation: &str, about: &str, why: &str, dismissed: bool) -> Entry {
    let text = match dismissed {
        true => format!("The AI may ask about {about} again, since it could not be kept: {why}"),
        false => format!("Your answer on {about} was used once and not remembered: {why}"),
    };
    Entry::by(Who::Ai, "ai.not_remembered", text).conversation(conversation)
}

pub fn answer_edited(r: &Remembered, words: &str) -> Entry {
    Entry::by(
        Who::You,
        "ai.answer_edited",
        format!(
            "You changed the remembered answer on {} for {words}",
            r.about
        ),
    )
    .outside(&r.answer)
    .answer(&r.id)
}

pub fn forgot(r: &Remembered, undone: bool, restored: Option<&Remembered>) -> Entry {
    let how = match undone {
        true => "undid",
        false => "deleted",
    };
    let back = match restored {
        Some(_) => ", and the earlier answer is back",
        None => "",
    };
    Entry::by(
        Who::You,
        "ai.forgot",
        format!("You {how} the remembered answer on {}{back}", r.about),
    )
    .answer(&r.id)
}
