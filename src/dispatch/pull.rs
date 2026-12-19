use super::follow::Tracked;
use super::store::{new_id, now, title_of, Conversation, Stored};
use super::{missing, Dispatch, Refusal};
use serde_json::{json, Value};
use std::collections::HashMap;

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn is_pull(e: &Value) -> bool {
    e["role"] == "pull"
}

pub struct Place<'a> {
    pub machine: &'a str,
    pub session: &'a str,
    pub path: &'a str,
    pub title: &'a str,
    pub url: &'a str,
}

fn conversation_in(chats: &mut HashMap<String, Conversation>, at: &Place) -> String {
    let newest = |found: Vec<&Conversation>| {
        found
            .into_iter()
            .max_by(|a, b| a.stored.updated.cmp(&b.stored.updated))
            .map(|c| c.stored.id.clone())
    };
    let follows = newest(
        chats
            .values()
            .filter(|c| {
                c.stored
                    .sessions
                    .iter()
                    .any(|t| t.machine == at.machine && t.name == at.session)
            })
            .collect(),
    );
    let same_pull = || {
        newest(
            chats
                .values()
                .filter(|c| {
                    !at.url.is_empty()
                        && c.stored
                            .events
                            .iter()
                            .any(|e| is_pull(e) && e["pull"]["url"] == at.url)
                })
                .collect(),
        )
    };
    if let Some(id) = follows.or_else(same_pull) {
        return id;
    }
    let id = new_id();
    let stamp = now();
    chats.insert(
        id.clone(),
        Conversation::new(Stored {
            id: id.clone(),
            title: title_of(at.title),
            created: stamp.clone(),
            updated: stamp,
            sessions: vec![Tracked {
                machine: at.machine.to_string(),
                name: at.session.to_string(),
                path: at.path.to_string(),
                last: String::new(),
                review: None,
                paused: None,
                since: String::new(),
            }],
            ..Stored::default()
        }),
    );
    id
}

impl Dispatch {
    // A pull request card goes to the conversation that follows the session, or else the one that
    // already has cards for the same pull request, or else a new conversation that follows it.
    // A card already posted anywhere is not posted again.
    pub fn post_pull(
        &self,
        machine: &str,
        session: &str,
        path: &str,
        title: &str,
        card: Value,
    ) -> Option<(String, usize)> {
        let (id, index) = {
            let mut chats = self.shared.lock();
            let posted = chats
                .values()
                .flat_map(|c| &c.stored.events)
                .any(|e| is_pull(e) && e["key"] == card["key"]);
            if posted {
                return None;
            }
            let at = Place {
                machine,
                session,
                path,
                title,
                url: text(&card["pull"], "url"),
            };
            let id = conversation_in(&mut chats, &at);
            let c = chats.get_mut(&id).expect("conversation exists");
            c.stored.events.push(card.clone());
            c.stored.updated = now();
            (id, c.stored.events.len() - 1)
        };
        self.shared.save(&id);
        self.shared.send_live(&id, &card);
        Some((id, index))
    }

    // A usage limit card nobody has sent yet stands for the stop, so the same stop is not posted
    // again when the reset time it names rolls over to the next day.
    pub fn limit_waiting(&self, machine: &str, session: &str) -> bool {
        self.shared
            .lock()
            .values()
            .flat_map(|c| &c.stored.events)
            .any(|e| {
                is_pull(e)
                    && e["kind"] == "limit"
                    && e["machine"] == machine
                    && e["name"] == session
                    && !e["sent"].is_object()
            })
    }

    // Where something about a session's pull request goes: the conversation that follows the
    // session, or else the one with cards for the same pull request, or else a new one.
    pub fn conversation_for(&self, at: &Place) -> String {
        let id = conversation_in(&mut self.shared.lock(), at);
        self.shared.save(&id);
        id
    }

    // Claims the card for one send, so a second click or a second device cannot type it twice. A
    // send whose step was rejected or withdrawn can be tried again, and so can one that Yardbell
    // made by itself when that did not help.
    pub fn pull_claim(&self, id: &str, index: usize) -> Result<Value, Refusal> {
        let at = now();
        self.shared.edit(id, |s| {
            let step = s
                .events
                .get(index)
                .and_then(|card| card["sent"]["step"].as_str())
                .map(str::to_string);
            let undone = step.is_some_and(|step| {
                s.events.iter().any(|e| {
                    e["role"] == "action"
                        && e["id"] == step.as_str()
                        && (e["status"] == "rejected" || e["status"] == "withdrawn")
                })
            });
            let card = s
                .events
                .get_mut(index)
                .filter(|e| is_pull(e))
                .ok_or_else(|| missing("pull request card"))?;
            let in_vain = card["repair"]["state"] == "needs_you";
            if card["sent"].is_object() && !undone && !in_vain {
                return Err(Refusal::Taken(
                    "this was already sent to the session".into(),
                ));
            }
            if let Some(card) = card.as_object_mut() {
                card.remove("repair");
            }
            card["sent"] = json!({ "at": at });
            Ok(card.clone())
        })
    }

    pub fn pull_sent(&self, id: &str, index: usize, step: Option<&str>) -> Result<Value, Refusal> {
        self.shared.edit(id, |s| {
            let card = s
                .events
                .get_mut(index)
                .filter(|e| is_pull(e))
                .ok_or_else(|| missing("pull request card"))?;
            match step {
                Some(step) => card["sent"]["step"] = json!(step),
                None => {
                    if let Some(card) = card.as_object_mut() {
                        card.remove("sent");
                    }
                }
            }
            Ok(card.clone())
        })
    }
}

// What Yardbell does with the card's instruction, as the end of what Dispatch hears about it. The
// instruction's first line says what it asks; a log can follow it.
fn offered(card: &Value) -> String {
    let asks = text(card, "instruction").lines().next().unwrap_or_default();
    let said = text(&card["repair"], "text");
    match text(&card["repair"], "state") {
        "sent" => format!("{said}: {asks}"),
        "waits" | "resumed" | "over" => format!("{said}."),
        "needs_you" => "Yardbell's repairs did not fix it, so it waits for me.".into(),
        _ => format!("Yardbell offers to send: {asks}"),
    }
}

fn stuck(card: &Value) -> String {
    let nudged = match card["nudged"] == true {
        true => ", also after Yardbell asked it to go on",
        false => "",
    };
    let since = match text(&card["repair"], "state") {
        "over" => format!(" {} now.", text(&card["repair"], "text")),
        _ => String::new(),
    };
    format!(
        "{} on {} was stuck: nothing moved on its screen for {} minutes{nudged}.{since}",
        text(card, "name"),
        text(card, "machine"),
        card["minutes"],
    )
}

// Dispatch hears about a card once, in the next message, so it can talk about the failure.
pub fn untold(card: &mut Value) -> Option<String> {
    if card["told"] == true {
        return None;
    }
    card["told"] = json!(true);
    if text(card, "kind") == "stuck" {
        return Some(stuck(card));
    }
    if text(card, "kind") == "limit" {
        return Some(format!(
            "{} on {} stopped at its usage limit ({}), and the limit has reset. Yardbell offers to send: {}",
            text(card, "name"),
            text(card, "machine"),
            text(card, "error"),
            text(card, "instruction")
        ));
    }
    let pull = &card["pull"];
    let (kind, mark) = if text(pull, "forge") == "gitlab" {
        ("Merge request", '!')
    } else {
        ("Pull request", '#')
    };
    let subject = format!(
        "{kind} {mark}{} ({}) of {} on {}",
        pull["number"],
        text(pull, "title"),
        text(card, "name"),
        text(card, "machine")
    );
    let names = |key: &str, field: &str| -> Vec<String> {
        let mut found: Vec<String> = card[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| text(v, field).to_string())
            .filter(|v| !v.is_empty())
            .collect();
        found.dedup();
        found
    };
    let base = match text(pull, "base") {
        "" => "its base branch",
        base => base,
    };
    Some(match text(card, "kind") {
        "merged" if card["merged"] == true => format!(
            "{subject} merged into {base} by itself, because it is low risk, CI passed and Yardbell's review found nothing."
        ),
        "merged" => format!(
            "{subject} was ready to merge by itself but did not: {}",
            text(card, "error")
        ),
        "ci" => {
            let line = names("checks", "log")
                .first()
                .map(|log| format!(" (the log says \"{}\")", crate::pulls::telling_line(log)))
                .unwrap_or_default();
            format!(
                "{subject} failed CI on {}{line}. {}",
                names("checks", "name").join(", "),
                offered(card)
            )
        }
        "conflict" => format!(
            "{subject} has merge conflicts with {base}. {}",
            offered(card)
        ),
        _ => format!(
            "{subject} has new review comments from {}. Yardbell offers to send: {}",
            names("notes", "author").join(", "),
            text(card, "instruction")
        ),
    })
}

#[cfg(test)]
mod tests {
    use crate::dispatch::tests::{conversation, fake_claude};
    use crate::dispatch::By;
    use serde_json::json;

    fn card(key: &str) -> serde_json::Value {
        json!({
            "role": "pull", "kind": "ci", "key": key,
            "machine": "hp", "name": "hp-app", "path": "/r/app", "branch": "eng-1",
            "pull": { "number": 7, "url": "https://github.com/o/r/pull/7", "title": "Fix login" },
            "checks": [{ "name": "test", "url": "u" }],
            "notes": [],
            "instruction": "CI failed on test for pull request #7. Fix it and push.",
        })
    }

    #[tokio::test]
    async fn a_card_goes_once_to_the_conversation_that_follows_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let other = conversation(&dispatch, "something else").await;
        let id = conversation(&dispatch, "fix it").await;
        dispatch.record(
            &id,
            "start_session",
            json!({ "machine": "hp", "folder": "app" }),
            None,
            None,
            &Ok(json!({ "machine": "hp", "name": "hp-app", "path": "/r/app" })),
        );
        assert_eq!(
            dispatch
                .post_pull("hp", "hp-app", "/r/app", "t", card("ci:1"))
                .map(|(id, _)| id),
            Some(id.clone())
        );
        assert_eq!(
            dispatch.post_pull("hp", "hp-app", "/r/app", "t", card("ci:1")),
            None
        );
        let events = dispatch.get(&id).unwrap()["events"].clone();
        assert_eq!(events.as_array().unwrap().last().unwrap()["key"], "ci:1");
        assert!(dispatch.get(&other).unwrap()["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["role"] != "pull"));
    }

    #[tokio::test]
    async fn a_session_no_conversation_follows_gets_one_that_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch
            .post_pull(
                "hp",
                "hp-app",
                "/r/app",
                "Pull request #7: Fix login",
                card("ci:1"),
            )
            .unwrap()
            .0;
        let convo = dispatch.get(&id).unwrap();
        assert_eq!(convo["title"], "Pull request #7: Fix login");
        assert_eq!(convo["sessions"][0]["name"], "hp-app");

        let reopened = fake_claude(dir.path(), "true");
        assert_eq!(
            reopened.post_pull("hp", "hp-app", "/r/app", "t", card("ci:1")),
            None,
            "the same card after a restart"
        );
        assert_eq!(
            reopened
                .post_pull("hp", "hp-other", "/r/app", "t", card("ci:2"))
                .map(|(id, _)| id),
            Some(id),
            "a card for the same pull request joins its conversation"
        );
    }

    #[tokio::test]
    async fn a_card_is_sent_once_unless_its_step_was_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch
            .post_pull("hp", "hp-app", "/r/app", "t", card("ci:1"))
            .unwrap()
            .0;
        dispatch.pull_claim(&id, 0).unwrap();
        assert!(dispatch.pull_claim(&id, 0).is_err());
        let step = dispatch
            .propose(
                &id,
                "send_to_session",
                json!({ "machine": "hp", "name": "hp-app", "text": "fix" }),
                By::You,
                None,
                None,
            )
            .unwrap();
        let step = step["id"].as_str().unwrap();
        let sent = dispatch.pull_sent(&id, 0, Some(step)).unwrap();
        assert_eq!(sent["sent"]["step"], step);
        assert!(dispatch.pull_claim(&id, 0).is_err());
        dispatch.reject(&id, step).unwrap();
        assert!(
            dispatch.pull_claim(&id, 0).is_ok(),
            "rejected, so it can be sent again"
        );
        assert!(
            dispatch.pull_claim(&id, 1).is_err(),
            "not a pull request card"
        );
    }

    #[tokio::test]
    async fn a_card_yardbell_sent_in_vain_can_be_sent_by_the_person() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = dispatch
            .post_pull("hp", "hp-app", "/r/app", "t", card("ci:1"))
            .unwrap()
            .0;
        dispatch.pull_claim(&id, 0).unwrap();
        dispatch.pull_sent(&id, 0, Some("own1")).unwrap();
        for (state, offered) in [("sent", false), ("over", false), ("needs_you", true)] {
            dispatch.note_repair(&id, 0, json!({ "state": state, "text": "t" }));
            assert_eq!(dispatch.pull_claim(&id, 0).is_ok(), offered, "{state}");
        }
        let card = &dispatch.get(&id).unwrap()["events"][0];
        assert_eq!(
            card["repair"],
            json!(null),
            "its words were about before that"
        );
    }

    #[test]
    fn dispatch_hears_what_yardbell_does_with_a_card_by_itself() {
        let told = |state: &str, text: &str| {
            let mut c = card("ci:1");
            c["instruction"] = json!("CI failed on test. Fix it and push.\n\nThe end of its log");
            c["repair"] = json!({ "state": state, "text": text });
            let told = super::untold(&mut c).unwrap();
            let (_, ends) = told.split_once("failed CI on test. ").unwrap();
            ends.to_string()
        };
        let offers = "Yardbell offers to send: CI failed on test. Fix it and push.";
        for (state, text, ends) in [
            ("", "", offers),
            (
                "held",
                "Yardbell has not sent this yet: the session asks you something",
                offers,
            ),
            (
                "sent",
                "Yardbell sent this to the session (1 of 2)",
                "Yardbell sent this to the session (1 of 2): CI failed on test. Fix it and push.",
            ),
            (
                "waits",
                "test fails on main too. Yardbell goes on when main passes",
                "test fails on main too. Yardbell goes on when main passes.",
            ),
            ("over", "This is fixed now", "This is fixed now."),
            (
                "needs_you",
                "Two repairs did not fix it. It needs you",
                "Yardbell's repairs did not fix it, so it waits for me.",
            ),
        ] {
            assert_eq!(told(state, text), ends, "{state}");
        }
    }

    #[test]
    fn dispatch_hears_about_a_card_once() {
        let mut c = card("ci:1");
        let told = super::untold(&mut c).unwrap();
        assert!(
            told.starts_with("Pull request #7 (Fix login) of hp-app on hp failed CI on test."),
            "{told}"
        );
        assert_eq!(super::untold(&mut c), None);
    }

    #[test]
    fn dispatch_hears_what_became_of_one_that_merges_by_itself() {
        let merged = |fields: serde_json::Value| {
            let mut c = card("merged:u:abc");
            c["kind"] = json!("merged");
            c["instruction"] = json!("");
            c["pull"]["base"] = json!("main");
            for (k, v) in fields.as_object().unwrap() {
                c[k] = v.clone();
            }
            super::untold(&mut c).unwrap()
        };
        assert_eq!(
            merged(json!({ "merged": true })),
            "Pull request #7 (Fix login) of hp-app on hp merged into main by itself, because it is low risk, CI passed and Yardbell's review found nothing."
        );
        assert_eq!(
            merged(json!({ "merged": false, "error": "gh could not merge it: not allowed" })),
            "Pull request #7 (Fix login) of hp-app on hp was ready to merge by itself but did not: gh could not merge it: not allowed"
        );
    }

    #[test]
    fn dispatch_hears_a_merge_request_called_one() {
        let mut c = card("ci:2");
        c["pull"]["forge"] = json!("gitlab");
        let told = super::untold(&mut c).unwrap();
        assert!(
            told.starts_with("Merge request !7 (Fix login) of hp-app on hp failed CI on test."),
            "{told}"
        );
    }

    #[test]
    fn dispatch_hears_about_a_conflict_as_one() {
        let mut c = card("conflict:1:a");
        c["kind"] = json!("conflict");
        c["instruction"] = json!("Pull request #7 has merge conflicts with main. Rebase it onto main, resolve the conflicts and push.");
        let told = super::untold(&mut c).unwrap();
        assert!(
            told.starts_with("Pull request #7 (Fix login) of hp-app on hp has merge conflicts with its base branch. Yardbell offers to send: Pull request #7 has merge"),
            "{told}"
        );
    }
}
