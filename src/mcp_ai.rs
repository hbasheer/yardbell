use crate::ai::Ask;
use crate::journal;
use crate::mcp::tool;
use crate::web::{ApiError, AppState};
use axum::http::StatusCode;
use serde_json::{json, Value};

pub const TOOLS: [&str; 1] = ["ask_person"];

const ASKED: &str = "Asked. Stop here: the person's answer comes as the next message.";
const NOT_THE_AI: &str = "Only the AI asks with a card";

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
    let ask: Ask =
        serde_json::from_value(args.clone()).map_err(|e| bad(format!("Not asked: {e}")))?;
    ask.check().map_err(bad)?;
    let cfg = app.config()?;
    let asked = app
        .dispatch
        .ask_person(id, &ask)
        .map_err(|r| ApiError(StatusCode::NOT_FOUND, r.message().to_string()))?;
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
