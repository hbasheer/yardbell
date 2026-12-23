use crate::ai::Ask;
use crate::dispatch::Asked;
use crate::journal;
use crate::mcp::tool;
use crate::web::{ApiError, AppState};
use axum::http::StatusCode;
use serde_json::{json, Value};

pub const TOOLS: [&str; 2] = ["ask_person", "hand_back"];

const ASKED: &str = "Asked. Stop here: the person's answer comes as the next message.";
const NOT_ASKED_AGAIN: &str =
    "Not asked again: the person is already asked about this. Stop here: their answer comes as the next message.";
const NOT_THE_AI: &str = "Only the AI asks with a card";
const HANDED: &str = "Handed back. Stop here: the person decides on Now.";
const NOT_THE_AIS_WORK: &str = "Only the AI hands work back";
const NO_READY_CARD: &str = "Not handed back: no Ready card on Now shows this work yet, so the \
person would not see it. A Ready card needs an open pull request that is not a draft, with its \
checks passed, no conflicts, and an approval or a risk one tap may merge. If it waits for \
something else, call ask_person to tell the person what is done and what it waits for.";
const SUMMARY: [&str; 5] = ["changes", "tested", "check", "risk", "decided"];
const LONGEST_LINE: usize = 600;

pub fn tools() -> Vec<Value> {
    vec![tool(
        "ask_person",
        "Only in a conversation where you are Yardbell's AI following a piece of work. Asks the person with a card on Yardbell's Now page, for a decision you may not take alone or are unsure about. about names the subject in a few words, such as \"docker stack for refunds\"; question is what you ask; found is what you found, advice what you advise and why the reason. Give 1 to 4 choices and put the one you advise first. The person answers with a choice or in words. After asking, stop: the answer comes as the next message.",
        json!({
            "about": { "type": "string", "description": "The subject, at most 80 characters" },
            "question": { "type": "string", "description": "The question, at most 300 characters" },
            "found": { "type": "string", "description": "What you found, at most 600 characters" },
            "advice": { "type": "string", "description": "What you advise, at most 600 characters" },
            "why": { "type": "string", "description": "Why you advise it, at most 600 characters" },
            "choices": {
                "type": "array",
                "description": "1 to 4 answers to pick from, the advised one first",
                "items": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "description": "A short id, at most 40 characters, unique among the choices" },
                        "label": { "type": "string", "description": "The button's words, at most 60 characters" },
                    },
                    "required": ["key", "label"],
                },
            },
        }),
        &["about", "question", "choices"],
    ),
    tool(
        "hand_back",
        "Only in a conversation where you are Yardbell's AI following a piece of work. Hands finished work back to the person: when the checks are green and the review is clean, say what changed, what you tested, what the person should check, the risk and what you decided on the way. It shows on the work's Ready card on Yardbell's Now page, where the person merges it, sends it back to you with a line, or takes it over; with no Ready card yet it is refused, and you ask_person instead. You never merge. After handing back, stop: if the person sends it back, their line comes as the next message.",
        json!({
            "changes": { "type": "string", "description": "What changed, at most 600 characters" },
            "tested": { "type": "string", "description": "What you tested and how, at most 600 characters" },
            "check": { "type": "string", "description": "What the person should look at before merging, at most 600 characters" },
            "risk": { "type": "string", "description": "The risk and why, such as \"Low: one view changed\", at most 600 characters" },
            "decided": { "type": "string", "description": "What you decided on the way without asking, at most 600 characters" },
        }),
        &SUMMARY,
    )]
}

pub fn owns(name: &str) -> bool {
    TOOLS.contains(&name)
}

fn bad(message: String) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message)
}

pub async fn call(
    app: &AppState,
    conversation: Option<&str>,
    name: &str,
    args: &Value,
) -> Result<String, ApiError> {
    match name {
        "ask_person" => ask_person(app, conversation, args),
        "hand_back" => hand_back(app, conversation, args),
        other => Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("unknown tool {other}"),
        )),
    }
}

fn ask_person(
    app: &AppState,
    conversation: Option<&str>,
    args: &Value,
) -> Result<String, ApiError> {
    let Some(id) = conversation.filter(|id| app.dispatch.is_ai(id)) else {
        return Err(ApiError(StatusCode::FORBIDDEN, NOT_THE_AI.into()));
    };
    if app.stop.is_on() {
        return Err(ApiError(StatusCode::CONFLICT, crate::stop::REFUSED.into()));
    }
    crate::mcp::ai_paused(app)?;
    let ask: Ask =
        serde_json::from_value(args.clone()).map_err(|e| bad(format!("Not asked: {e}")))?;
    ask.check().map_err(bad)?;
    let cfg = app.config()?;
    let asked = match app.dispatch.ask_person(id, &ask, None, None) {
        Ok(Asked::Open(asked)) => asked,
        Ok(Asked::Joined { .. }) => return Ok(NOT_ASKED_AGAIN.into()),
        Err(r) => return Err(ApiError(StatusCode::NOT_FOUND, r.message().to_string())),
    };
    let question = asked["question"].as_str().unwrap_or_default();
    app.journal.record(journal::ai::asked(id, question));
    if cfg.phone_notifications.ai_asks {
        app.phone.inbox.add(&[crate::phone::Push {
            title: "The AI asks".into(),
            message: question.to_string(),
            tags: vec![],
            priority: 4,
            click: crate::phone::base_url(&cfg).map(|base| format!("{base}/ui/now")),
        }]);
    }
    app.state.touch();
    Ok(ASKED.into())
}

fn hand_back(app: &AppState, conversation: Option<&str>, args: &Value) -> Result<String, ApiError> {
    let Some(id) = conversation.filter(|id| app.dispatch.is_ai(id)) else {
        return Err(ApiError(StatusCode::FORBIDDEN, NOT_THE_AIS_WORK.into()));
    };
    crate::mcp::ai_paused(app)?;
    for field in SUMMARY {
        let text = args[field].as_str().unwrap_or_default();
        if text.trim().is_empty() || text.chars().count() > LONGEST_LINE {
            return Err(bad(format!(
                "Not handed back: {field} is 1 to {LONGEST_LINE} characters"
            )));
        }
    }
    if !crate::web::now_api::shows_summary_of(app, id)? {
        return Err(ApiError(StatusCode::CONFLICT, NO_READY_CARD.into()));
    }
    app.dispatch
        .hand_back(id, args)
        .map_err(|r| ApiError(StatusCode::NOT_FOUND, r.message().to_string()))?;
    let title = app
        .dispatch
        .ai_work(id)
        .map(|w| w.title)
        .unwrap_or_default();
    app.journal.record(journal::ai::handed_back(id, &title));
    app.state.touch();
    Ok(HANDED.into())
}
