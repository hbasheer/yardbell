use crate::ai::answers::{day, fold, nearer, scope_for, where_of, Remembered, Where};
use crate::ai::takes::Mark;
use crate::ai::Ask;
use crate::config::Config;
use crate::dispatch::Asked;
use crate::journal;
use crate::mcp::tool;
use crate::web::{ApiError, AppState};
use axum::http::StatusCode;
use serde_json::{json, Value};

pub const TOOLS: [&str; 3] = ["ask_person", "hand_back", "read_answers"];
// The tools whose call the MCP server records as a conversation event of its own, so the turn
// leaves their tool events out.
pub const RECORDS: [&str; 2] = ["ask_person", "hand_back"];

const ASKED: &str = "Asked. Stop here: the person's answer comes as the next message.";
const NOT_THE_AI: &str = "Only the AI asks with a card";
const NOT_DISPATCH: &str = "Only Dispatch reads remembered answers";
const NONE_REMEMBERED: &str = "No answers are remembered for this work yet.";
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
        "Only in a conversation where you are Yardbell's AI following a piece of work. Asks the person with a card on Yardbell's Now page, for a decision you may not take alone or are unsure about. about names the subject in a few words, such as \"docker stack\"; question is what you ask; found is what you found, advice what you advise and why the reason. Give 1 to 4 choices and put the one you advise first. The person answers with a choice or in words, and Yardbell remembers the answer for the subject and scope. If they answered this subject before, you get that answer instead of a card. After asking, stop: the answer comes as the next message.",
        json!({
            "about": { "type": "string", "description": "The subject in a few words, at most 80 characters. Use the same words each time for the same subject; read_answers lists them" },
            "scope": {
                "type": "string",
                "enum": ["everywhere", "machine", "project"],
                "description": "Where the answer holds: everywhere for where work goes, project for how this project works (the default), machine for one machine",
            },
            "again": { "type": "string", "description": "Only when the person answered this subject before and acting on that answer would change what is built: why you ask again, at most 300 characters" },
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
    ),
    tool(
        "read_answers",
        "Lists the answers the person gave Yardbell's AI before, one per subject and scope, with where each holds and when it was given. In a conversation where you are Yardbell's AI it lists those that hold for your work, else all of them. about keeps one subject. Ask with the same subject words to get the answer instead of a card.",
        json!({
            "about": { "type": "string", "description": "Only this subject" },
        }),
        &[],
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
    dispatch: bool,
    name: &str,
    args: &Value,
) -> Result<String, ApiError> {
    match name {
        "ask_person" => ask_person(app, conversation, args),
        "hand_back" => hand_back(app, conversation, args),
        "read_answers" if dispatch => read_answers(app, conversation, args),
        "read_answers" => Err(ApiError(StatusCode::FORBIDDEN, NOT_DISPATCH.into())),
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
    let at = place_of(app, &cfg, id);
    let scope = scope_for(&cfg, ask.scope, at.as_ref());
    let found = app.answers.find(&ask.about, at.as_ref());
    match &found {
        Some(r) if r.dismissed => {
            app.journal.record(journal::ai::not_asked(id, r));
            return Ok(format!(
                "Not asked: the person asked not to be asked about {} on {} [{}]. Do not ask about it again. Go on within your line without it, or call hand_back.",
                r.about,
                day(&r.at),
                r.id
            ));
        }
        Some(r) if ask.again.trim().is_empty() => {
            app.journal.record(journal::ai::used_answer(id, r));
            return Ok(format!(
                "Not asked: the person answered this on {} [{}]: {}. Act on it now and name [{}] when you say what you did. If acting on it would change what is built, call ask_person again with again set to why.",
                day(&r.at),
                r.id,
                r.answer,
                r.id
            ));
        }
        _ => {}
    }
    let scope = nearer(scope, found.as_ref());
    let asked = match app
        .dispatch
        .ask_person(id, &ask, scope.as_ref(), found.as_ref())
    {
        Ok(Asked::Open(asked)) => asked,
        Ok(Asked::Joined { conversation, .. }) => {
            let title = app
                .dispatch
                .ai_work(&conversation)
                .map(|w| w.title)
                .unwrap_or_default();
            app.journal
                .record(journal::ai::joined(id, &ask.about, &title));
            app.state.touch();
            return Ok(format!(
                "Not asked again: the person is already asked about {} for {title}. Stop here: their answer comes as the next message.",
                ask.about
            ));
        }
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

// A ticket the AI took is where its run or session is, else in the project it was taken for, so
// a later change to where Linear tickets go does not move it.
fn place_of(app: &AppState, cfg: &Config, conversation: &str) -> Option<Where> {
    let work = app.dispatch.ai_work(conversation)?;
    let (started, project) = match app.taken.marks().remove(&work.key) {
        Some(Mark::Took {
            run, session, work, ..
        }) => {
            let runs = run.map(|id| format!("run:{id}"));
            let sessions = session.map(|s| format!("session:{s}"));
            (
                runs.into_iter().chain(sessions).collect(),
                Some(work.project),
            )
        }
        _ => (Vec::new(), None),
    };
    let keys: Vec<String> = std::iter::once(work.key.clone()).chain(started).collect();
    let home = |project: String| {
        cfg.projects.get(&project).map(|home| Where {
            machine: home.machine.clone(),
            path: home.path.clone(),
        })
    };
    crate::mcp::with_seen(app, cfg, |seen| {
        keys.iter()
            .find_map(|key| where_of(key, seen.sessions, seen.runs))
    })
    .or_else(|| project.filter(|p| !p.is_empty()).and_then(home))
    .or_else(|| {
        crate::web::ai_takes::home_of(cfg, &app.todos, &work.key)
            .ok()
            .map(|home| Where {
                machine: home.machine,
                path: home.path,
            })
    })
}

fn read_answers(
    app: &AppState,
    conversation: Option<&str>,
    args: &Value,
) -> Result<String, ApiError> {
    let cfg = app.config()?;
    let mut listed = match conversation.filter(|id| app.dispatch.is_ai(id)) {
        Some(id) => app.answers.covering(place_of(app, &cfg, id).as_ref()),
        None => app.answers.list(),
    };
    if let Some(about) = args["about"].as_str().filter(|a| !a.trim().is_empty()) {
        let key = fold(about);
        listed.retain(|r| r.key == key);
    }
    if listed.is_empty() {
        return Ok(NONE_REMEMBERED.into());
    }
    Ok(listed
        .iter()
        .map(|r| line_of(r, &cfg))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn line_of(r: &Remembered, cfg: &Config) -> String {
    let answer = match r.dismissed {
        true => "do not ask about this",
        false => r.answer.as_str(),
    };
    format!(
        "[{}] {} ({}, {}): {answer}",
        r.id,
        r.about,
        r.scope.words(cfg),
        day(&r.at)
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_answers_shows_in_the_conversation() {
        assert!(owns("read_answers"));
        assert!(!RECORDS.contains(&"read_answers"));
        assert!(RECORDS.iter().all(|n| owns(n)));
    }
}
