use super::{card, text, Card, Choice, Kind};
use crate::ai::answers::Scope;
use crate::config::Config;
use crate::dispatch;
use serde_json::{json, Value};

pub fn of_ask(conversation: &str, ask: &Value) -> Card {
    let id = text(ask, "id");
    let choices = ask["choices"].as_array().into_iter().flatten();
    let choices = choices.map(|c| Choice {
        key: text(c, "key").into(),
        label: text(c, "label").into(),
    });
    let about = format!("{conversation}:{id}");
    let (question, advice) = (text(ask, "question"), text(ask, "advice"));
    Card {
        since: text(ask, "at").into(),
        conversation: conversation.into(),
        about: id.into(),
        choices: choices.collect(),
        ..card(Kind::Ask, &about, id.into(), question.into(), advice.into())
    }
}

pub fn detail(ask: &Value, cfg: &Config) -> Value {
    let scope = serde_json::from_value::<Scope>(ask["scope"].clone()).ok();
    let mut detail = json!({
        "about": text(ask, "about"),
        "found": text(ask, "found"),
        "advice": text(ask, "advice"),
        "why": text(ask, "why"),
        "remember_for": scope.map(|s| s.words(cfg)).unwrap_or_default(),
    });
    if let Some(earlier) = ask.get("earlier").filter(|e| e.is_object()) {
        detail["earlier"] = json!({
            "answer": text(earlier, "answer"),
            "dismissed": earlier["dismissed"].as_bool().unwrap_or_default(),
            "day": text(earlier, "day"),
        });
    }
    if let Some(again) = ask["again"].as_str().filter(|a| !a.is_empty()) {
        detail["again"] = json!(again);
    }
    detail
}

pub fn by_the_ai(card: &mut Card, step: &Value) {
    if card.kind == Kind::Step && step["by"] == "ai" {
        card.title = format!("The AI proposes {}", dispatch::step_subject(step));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Value {
        json!({ "role": "ask", "id": "a1", "about": "docker stack", "question": "Add a migration?",
                "found": "The ticket asks.", "advice": "Yes", "why": "It is additive.",
                "choices": [{ "key": "yes", "label": "Yes" }, { "key": "no", "label": "No" }],
                "status": "open", "at": "2026-12-23T09:00:00+00:00" })
    }

    #[test]
    fn an_ask_is_a_card_that_cannot_be_hidden() {
        let card = of_ask("c1", &ask());
        assert_eq!(card.id, "ask:c1:a1");
        assert_eq!((card.kind, card.kind.group()), (Kind::Ask, 1));
        assert!(!card.can_hide);
        assert_eq!(
            (
                card.state.as_str(),
                card.about.as_str(),
                card.conversation.as_str()
            ),
            ("a1", "a1", "c1")
        );
        assert_eq!(
            (card.title.as_str(), card.text.as_str()),
            ("Add a migration?", "Yes")
        );
        assert_eq!(card.since, "2026-12-23T09:00:00+00:00");
        assert_eq!(
            card.choices[1],
            Choice {
                key: "no".into(),
                label: "No".into()
            }
        );
        assert_eq!(
            detail(&ask(), &crate::agent_mode::tests::two_machines()),
            json!({ "about": "docker stack", "found": "The ticket asks.", "advice": "Yes", "why": "It is additive.",
                    "remember_for": "" })
        );
    }

    #[test]
    fn the_card_names_where_the_answer_holds() {
        let mut ask = ask();
        ask["scope"] = json!(Scope::Machine {
            machine: "hp".into()
        });
        assert_eq!(
            detail(&ask, &crate::agent_mode::tests::two_machines())["remember_for"],
            "hp"
        );
    }
}
