use crate::agent_mode::{run_key, session_key};
use crate::dispatch::Dispatch;
use crate::now::{Card, Kind};
use crate::pipeline::record::Run;
use serde_json::Value;
use std::collections::HashMap;

pub fn keys_of(card: &Card, runs: &[Run]) -> Vec<String> {
    match card.kind {
        Kind::Ready | Kind::Merge if !card.name.is_empty() => {
            let mut of: Vec<&Run> = runs
                .iter()
                .filter(|r| {
                    let mut steps = r.steps.values();
                    steps.any(|st| st.machine == card.machine && st.session == card.name)
                })
                .collect();
            of.sort_by(|a, b| b.started.cmp(&a.started));
            let runs = of.into_iter().map(|r| run_key(&r.id));
            std::iter::once(session_key(&card.machine, &card.name))
                .chain(runs)
                .collect()
        }
        Kind::Ended => card
            .id
            .strip_prefix("ended:")
            .map(run_key)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

pub fn summaries(dispatch: &Dispatch, cards: &[Card], runs: &[Run]) -> HashMap<String, Value> {
    let summary_of = |key: &str| {
        let conversation = dispatch.ai_conversation_of(key)?;
        let mut ready = dispatch.latest_ready(&conversation)?;
        ready["conversation"] = conversation.into();
        Some(ready)
    };
    cards
        .iter()
        .filter_map(|card| {
            let keys = keys_of(card, runs);
            let summary = keys.iter().find_map(|key| summary_of(key))?;
            Some((card.id.clone(), summary))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_mode::tests::run;
    use crate::ai::AiWork;
    use crate::dispatch::tests::fake_claude;
    use crate::pipeline::record::RunState;
    use serde_json::json;

    fn card(kind: Kind, id: &str) -> Card {
        Card {
            id: id.into(),
            kind,
            state: String::new(),
            title: String::new(),
            text: String::new(),
            machine: "hp".into(),
            name: "hp-eng-1301".into(),
            since: String::new(),
            can_hide: true,
            choices: Vec::new(),
            pull: None,
            conversation: String::new(),
            event: None,
            about: String::new(),
            ended: None,
            waits_first: false,
        }
    }

    fn summary(risk: &str) -> Value {
        json!({ "changes": "The inbox view", "tested": "cargo test", "check": "The inbox",
                "risk": risk, "decided": "Kept the old route" })
    }

    #[test]
    fn keys_of_finds_the_work_of_a_card() {
        let mut older = run("r0", RunState::Done, "hp-eng-1301", "/r/slots/slot2");
        older.started = "2026-12-22T09:00:00+03:00".into();
        let mut r1 = run("r1", RunState::Done, "hp-eng-1301", "/r/slots/slot2");
        r1.started = "2026-12-23T09:00:00+03:00".into();
        let elsewhere = run("r2", RunState::Done, "hp-other", "/r/slots/slot3");
        let runs = [older, r1, elsewhere];
        assert_eq!(
            keys_of(&card(Kind::Ready, "ready:u1"), &runs),
            ["session:hp:hp-eng-1301", "run:r1", "run:r0"]
        );
        assert_eq!(
            keys_of(&card(Kind::Merge, "merge:u1"), &runs[1..2]),
            ["session:hp:hp-eng-1301", "run:r1"]
        );
        assert_eq!(keys_of(&card(Kind::Ended, "ended:r1"), &runs), ["run:r1"]);
        assert!(keys_of(&card(Kind::Pull, "pull:u1"), &runs).is_empty());
        let nameless = Card {
            name: String::new(),
            ..card(Kind::Merge, "merge:u2")
        };
        assert!(keys_of(&nameless, &runs).is_empty());
    }

    #[tokio::test]
    async fn a_card_carries_the_summary_of_the_work_it_shows() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let runs = [run("r1", RunState::Done, "hp-eng-1301", "/r/slots/slot2")];
        let work = AiWork {
            key: "run:r1".into(),
            title: "COM-1".into(),
        };
        let id = dispatch.ai_conversation(&work);
        let cards = [card(Kind::Ready, "ready:u1"), card(Kind::Ended, "ended:r1")];
        assert!(summaries(&dispatch, &cards, &runs).is_empty());
        dispatch.hand_back(&id, &summary("Medium")).unwrap();
        dispatch.hand_back(&id, &summary("Low")).unwrap();
        let found = summaries(&dispatch, &cards, &runs);
        assert_eq!(found.len(), 2);
        assert_eq!(found["ready:u1"]["risk"], "Low");
        assert_eq!(found["ended:r1"]["conversation"], id.as_str());
        let plain = dispatch.open_conversation("plain");
        dispatch.hand_back(&plain, &summary("High")).unwrap_err();
    }

    #[tokio::test]
    async fn work_sent_back_shows_no_summary_until_it_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let work = AiWork {
            key: "session:hp:hp-eng-1301".into(),
            title: "hp-eng-1301 on hp".into(),
        };
        let id = dispatch.ai_conversation(&work);
        let cards = [card(Kind::Ready, "ready:u1")];
        dispatch.hand_back(&id, &summary("Low")).unwrap();
        let sent = dispatch.send_back(&id, "Add a test").unwrap();
        assert_eq!(sent.unwrap()["sent_back"]["line"], "Add a test");
        assert!(summaries(&dispatch, &cards, &[]).is_empty());
        assert_eq!(dispatch.send_back(&id, "Again").unwrap(), None);
        dispatch.hand_back(&id, &summary("Medium")).unwrap();
        assert_eq!(
            summaries(&dispatch, &cards, &[])["ready:u1"]["risk"],
            "Medium"
        );
    }
}
