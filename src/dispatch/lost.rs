use super::follow::{self, Change, Heard, SAID_CHARS};
use super::repair::of_a_run;
use super::{group, Dispatch};
use crate::snapshot::Activity;
use crate::state::Left;
use crate::turns::Turn;
use serde_json::{json, Value};

pub(super) const NO_RESULT: &str = "It ended without a result";

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

impl Dispatch {
    // Whether a session that Dispatch started is gone before it answered its last task. Claude
    // Code's report of a turn goes away when the next one begins. Codex leaves it there, so only
    // a report that the conversation does not know yet is an answer. Without reports, all that
    // tells of an open task is that the session was at work when it was last seen.
    pub fn is_unanswered(
        &self,
        change: &Change,
        left: &Left,
        reports: bool,
        turn: Option<&Turn>,
    ) -> bool {
        let Some(known) = self.last_words(change) else {
            return false;
        };
        let codex = left.agent == "codex";
        let old = |t: &Turn| {
            let said = crate::pulls::clip(t.text.trim(), SAID_CHARS);
            codex && !said.is_empty() && said == known
        };
        if turn.is_some_and(|t| !old(t)) {
            return false;
        }
        (reports && !codex) || left.activity == Activity::Active
    }

    // What the conversation last heard of a session that Dispatch started. None for any other.
    fn last_words(&self, change: &Change) -> Option<String> {
        let chats = self.shared.lock();
        let c = chats.get(&change.conversation)?;
        let events = &c.stored.events;
        let of = |t: &&follow::Tracked| t.is(&change.machine, &change.name);
        let t = c.stored.sessions.iter().find(of)?;
        if t.since.is_empty() || of_a_run(events, t) {
            return None;
        }
        let cards = events.iter().rev().filter(|e| e["role"] == "session");
        let said = cards
            .filter(|e| t.is(text(e, "machine"), text(e, "name")))
            .find_map(|e| e["said"].as_str());
        Some(said.unwrap_or_default().to_string())
    }

    // A group that still waits for the session hears it as the session's result. Else it is a
    // card of its own.
    pub fn report_lost(&self, change: &Change, screen: &str) {
        let waited_for = {
            let chats = self.shared.lock();
            let events = chats.get(&change.conversation).map(|c| &c.stored.events);
            let child = events.and_then(|e| group::told_of(e, &change.machine, &change.name));
            child.is_some_and(|c| !c.finished)
        };
        let result = format!("YARDBELL RESULT\nstatus: failed\nsummary: {NO_RESULT}\nEND RESULT");
        let heard = Heard {
            turn: Some(Turn {
                text: result,
                ..Turn::default()
            }),
            screen: screen.into(),
        };
        if waited_for && self.group_report(change, &heard) {
            return;
        }
        let mut card = follow::event(change, &screen.into());
        card["lost"] = json!(true);
        self.shared.push(&change.conversation, card);
        self.shared.save(&change.conversation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::tests::{conversation, fake_claude};
    use crate::dispatch::By;
    use crate::snapshot::Seen;

    fn left(agent: &str, activity: Activity) -> Left {
        Left {
            agent: agent.into(),
            folder: "app".into(),
            activity,
            seen: Seen::default(),
            at: chrono::Local::now(),
        }
    }

    fn turn(text: &str) -> Turn {
        Turn {
            text: text.into(),
            ..Turn::default()
        }
    }

    async fn ended(dir: &std::path::Path, by: By) -> (Dispatch, Change) {
        let dispatch = fake_claude(dir, "true");
        let id = conversation(&dispatch, "fix it").await;
        dispatch.record_as(
            &id,
            "start_session",
            json!({ "machine": "hp", "folder": "app" }),
            None,
            None,
            &Ok(json!({ "machine": "hp", "name": "hp-app", "path": "/r/app" })),
            by,
            None,
        );
        let change = Change {
            conversation: id,
            machine: "hp".into(),
            name: "hp-app".into(),
            path: "/r/app".into(),
            state: "ended",
            review: None,
            look: false,
        };
        (dispatch, change)
    }

    #[tokio::test]
    async fn claude_code_without_a_report_of_its_turn_gave_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, change) = ended(dir.path(), By::Dispatch).await;
        let is = |activity, reports, turn: Option<&Turn>| {
            dispatch.is_unanswered(&change, &left("claude", activity), reports, turn)
        };
        assert!(is(Activity::Active, true, None));
        assert!(is(Activity::Idle, true, None), "its turn was cut");
        assert!(!is(Activity::Active, true, Some(&turn("Done."))));
        assert!(is(Activity::Active, false, None));
        assert!(
            !is(Activity::Idle, false, None),
            "its own settings hide its turns, so nobody knows"
        );
    }

    #[tokio::test]
    async fn codex_gave_no_answer_when_its_report_is_the_one_already_told() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, change) = ended(dir.path(), By::Dispatch).await;
        let is = |activity, turn: Option<&Turn>| {
            dispatch.is_unanswered(&change, &left("codex", activity), true, turn)
        };
        assert!(is(Activity::Active, None), "cut in its first turn");
        assert!(!is(Activity::Idle, None), "it may have no report at all");
        assert!(
            !is(Activity::Active, Some(&turn("Done."))),
            "nobody heard it"
        );
        let idle = Change {
            state: "idle",
            ..change.clone()
        };
        let heard = Heard {
            turn: Some(turn("Done.\n")),
            screen: String::new(),
        };
        dispatch.report(&idle, heard);
        assert!(is(Activity::Active, Some(&turn("Done.\n"))));
        assert!(!is(Activity::Idle, Some(&turn("Done.\n"))));
        assert!(!is(Activity::Active, Some(&turn("And the tests pass."))));
    }

    #[tokio::test]
    async fn only_sessions_that_dispatch_started_itself_count() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, change) = ended(dir.path(), By::Pipeline).await;
        let gone = left("claude", Activity::Active);
        assert!(!dispatch.is_unanswered(&change, &gone, true, None));
        let other = Change {
            name: "hp-mine".into(),
            ..change
        };
        assert!(!dispatch.is_unanswered(&other, &gone, true, None));
    }

    #[tokio::test]
    async fn its_card_says_so_and_has_the_last_screen() {
        let dir = tempfile::tempdir().unwrap();
        let (dispatch, change) = ended(dir.path(), By::Dispatch).await;
        dispatch.report_lost(&change, "● Let me run the tests.\nKilled\n");
        let events = dispatch.get(&change.conversation).unwrap()["events"].clone();
        let card = events.as_array().unwrap().last().unwrap().clone();
        assert_eq!(card["role"], "session");
        assert_eq!(card["state"], "ended");
        assert_eq!(card["lost"], true);
        assert_eq!(card["screen"], "● Let me run the tests.\nKilled");
        assert!(card["said"].is_null(), "the agent said nothing");
    }
}
