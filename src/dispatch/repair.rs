use super::follow::Tracked;
use super::pull::is_sent;
use super::store::{now, Conversation};
use super::{actions, missing, By, Dispatch, Refusal};
use crate::now::PullCard;
use chrono::{DateTime, Duration, Local};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::HashMap;

// A live session that Dispatch started, as its conversation knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    pub conversation: String,
    // It reads other work and reports on it, so nothing of that work is its to repair.
    pub reads: bool,
    // Its conversation is answering, and may be about to write to the session itself.
    pub busy: bool,
    // It waits for something its agent left running.
    pub waits: bool,
    // When it was started, so a later session of the same name is another one.
    pub since: String,
}

// Long enough for the next round of repairs to find the failure and say something about it.
const FIRST_LOOK: Duration = Duration::minutes(2);

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

// A pipeline run asks its sessions again and repairs their work by itself.
pub(super) fn of_a_run(events: &[Value], t: &Tracked) -> bool {
    let start = events.iter().rev().find(|e| {
        let session = &e["result"]["session"];
        e["tool"] == "start_session" && t.is(text(session, "machine"), text(session, "name"))
    });
    start.is_some_and(|e| e["by"] == "pipeline")
}

fn own(chats: &HashMap<String, Conversation>, machine: &str, name: &str) -> Option<Own> {
    chats
        .values()
        .flat_map(|c| c.stored.sessions.iter().map(move |t| (c, t)))
        .filter(|(_, t)| t.is(machine, name) && !t.since.is_empty() && t.last != "ended")
        .max_by(|(_, a), (_, b)| a.since.cmp(&b.since))
        .filter(|(c, t)| !of_a_run(&c.stored.events, t))
        .map(|(c, t)| Own {
            conversation: c.stored.id.clone(),
            reads: t.review.is_some(),
            busy: c.busy,
            waits: t.paused.as_ref().is_some_and(|p| !p.told),
            since: t.since.clone(),
        })
}

impl Dispatch {
    pub fn own(&self, machine: &str, name: &str) -> Option<Own> {
        own(&self.shared.lock(), machine, name)
    }

    // Of several sessions on one branch, what concerns the branch goes to the one that Dispatch
    // started last to work on it, and to a reviewer only when there is no other.
    pub fn own_first(&self, machine: &str, names: &mut [String]) {
        let chats = self.shared.lock();
        names.sort_by_cached_key(|name| match own(&chats, machine, name) {
            Some(own) if !own.reads => (0, Reverse(own.since)),
            Some(_) => (2, Reverse(String::new())),
            None => (1, Reverse(String::new())),
        });
    }

    pub fn pull_card(&self, key: &str) -> Option<(String, usize, Value)> {
        self.shared.lock().values().find_map(|c| {
            let events = &c.stored.events;
            let index = events
                .iter()
                .position(|e| e["role"] == "pull" && e["key"] == key)?;
            Some((c.stored.id.clone(), index, events[index].clone()))
        })
    }

    // The cards about pull requests. `repairs` names the sessions into which Yardbell types a
    // repair by itself.
    pub fn pull_cards(&self, repairs: &dyn Fn(&str, &str) -> bool) -> Vec<PullCard> {
        let chats = self.shared.lock();
        let now = Local::now();
        let is_new = |card: &Value| {
            let at = DateTime::parse_from_rfc3339(text(card, "at"));
            at.is_ok_and(|at| now.signed_duration_since(at) < FIRST_LOOK)
        };
        let mut all = Vec::new();
        for c in chats.values() {
            let events = &c.stored.events;
            for (index, card) in events.iter().enumerate() {
                if card["role"] != "pull" || !card["pull"].is_object() {
                    continue;
                }
                let (machine, name) = (text(card, "machine"), text(card, "name"));
                let is_next = || {
                    matches!(text(card, "kind"), "ci" | "conflict")
                        && !card["sent"].is_object()
                        && is_new(card)
                        && own(&chats, machine, name).is_some_and(|own| !own.reads)
                };
                let at_it = match text(&card["repair"], "state") {
                    "sent" | "waits" | "resumed" => true,
                    "" => is_next(),
                    _ => false,
                };
                all.push(PullCard {
                    machine: machine.into(),
                    name: name.into(),
                    conversation: c.stored.id.clone(),
                    index,
                    url: text(&card["pull"], "url").into(),
                    head: text(&card["pull"], "head").into(),
                    repairing: at_it && repairs(machine, name),
                    asks: events.iter().any(|e| {
                        e["role"] == "action"
                            && e["id"] == card["sent"]["step"]
                            && e["status"] == "pending"
                    }),
                    sent: is_sent(events, card),
                });
            }
        }
        all
    }

    // What Yardbell does about a card by itself. Every page shows the words as they are, and
    // Dispatch hears of them in its next message.
    pub fn note_repair(&self, id: &str, index: usize, mut note: Value) -> bool {
        let same = |card: &Value| {
            let keys = ["state", "text", "tries"];
            keys.iter().all(|k| card["repair"][k] == note[k])
        };
        if self.event(id, index).is_none_or(|card| same(&card)) {
            return false;
        }
        note["at"] = json!(now());
        self.edit_pull(id, index, |card| {
            if note["state"] != "held" {
                card["told"] = json!(false);
            }
            card["repair"] = note;
        })
        .is_ok()
    }

    pub fn clear_repair(&self, id: &str, index: usize) -> bool {
        let there = self
            .event(id, index)
            .is_some_and(|card| card["repair"].is_object());
        there
            && self
                .edit_pull(id, index, |card| {
                    if let Some(card) = card.as_object_mut() {
                        card.remove("repair");
                    }
                })
                .is_ok()
    }

    // A card that was made before its log could be read takes over what a newer one found.
    pub fn renew_pull(&self, id: &str, index: usize, newer: &Value) -> Result<Value, Refusal> {
        self.edit_pull(id, index, |card| {
            for key in ["checks", "instruction"] {
                card[key] = newer[key].clone();
            }
        })
    }

    fn edit_pull(
        &self,
        id: &str,
        index: usize,
        change: impl FnOnce(&mut Value),
    ) -> Result<Value, Refusal> {
        self.shared.edit(id, |s| {
            let card = s
                .events
                .get_mut(index)
                .filter(|e| e["role"] == "pull")
                .ok_or_else(|| missing("pull request card"))?;
            change(card);
            Ok(card.clone())
        })
    }

    // A message Yardbell sent by itself, kept as a step so the conversation shows what was typed
    // and why. Returns the step's id.
    pub fn record_sent(
        &self,
        id: &str,
        input: Value,
        why: &str,
        outcome: &Result<Value, String>,
    ) -> Option<String> {
        self.record_own(id, sent_step(input, why, outcome))
    }

    pub fn record_nudge(&self, id: &str, input: Value, why: &str, outcome: &Result<Value, String>) {
        let mut step = sent_step(input, why, outcome);
        step["nudge"] = json!(true);
        self.record_own(id, step);
    }

    fn record_own(&self, id: &str, step: Value) -> Option<String> {
        let pushed = self.shared.edit(id, |s| {
            s.events.push(step.clone());
            Ok(())
        });
        pushed.ok()?;
        self.shared.send_live(id, &step);
        step["id"].as_str().map(str::to_string)
    }
}

fn sent_step(input: Value, why: &str, outcome: &Result<Value, String>) -> Value {
    let at = now();
    let mut step = actions::event("send_to_session", input, By::Yardbell, None, "auto", &at);
    step["why"] = json!(why);
    step["result"] = actions::result(outcome, &at);
    step["told"] = json!(true);
    step
}

#[cfg(test)]
mod tests {
    use crate::dispatch::tests::{conversation, fake_claude};
    use crate::dispatch::{By, Dispatch};
    use serde_json::json;

    fn starts(dispatch: &Dispatch, id: &str, name: &str, reads: bool, by: By) {
        let of = json!({ "machine": "hp", "name": "hp-app", "path": "/r/app", "branch": "eng-1" });
        dispatch.record_as(
            id,
            "start_session",
            json!({ "machine": "hp", "folder": "app" }),
            reads.then(|| serde_json::from_value(of).unwrap()),
            None,
            &Ok(json!({ "machine": "hp", "name": name, "path": "/r/app" })),
            by,
            None,
        );
    }

    #[tokio::test]
    async fn a_session_is_dispatchs_own_when_it_started_it() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        starts(&dispatch, &id, "hp-app", false, By::Dispatch);
        starts(&dispatch, &id, "hp-app-2", true, By::Dispatch);
        starts(&dispatch, &id, "hp-run", false, By::Pipeline);
        dispatch
            .post_pull(
                "hp",
                "hp-mine",
                "/r/app",
                "t",
                json!({ "role": "pull", "key": "k" }),
            )
            .unwrap();
        let own = dispatch.own("hp", "hp-app").unwrap();
        assert_eq!(
            (own.conversation, own.reads, own.busy, own.waits),
            (id, false, false, false)
        );
        assert!(dispatch.own("hp", "hp-app-2").unwrap().reads);
        assert_eq!(dispatch.own("mini", "hp-app"), None);
        assert_eq!(dispatch.own("hp", "hp-mine"), None, "started by hand");
        assert_eq!(dispatch.own("hp", "hp-run"), None, "the run takes care");
    }

    #[tokio::test]
    async fn what_concerns_a_branch_goes_to_dispatchs_newest_worker_there() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        starts(&dispatch, &id, "hp-d", false, By::Dispatch);
        std::thread::sleep(std::time::Duration::from_millis(5));
        starts(&dispatch, &id, "hp-e", false, By::Dispatch);
        starts(&dispatch, &id, "hp-a", true, By::Dispatch);
        let mut names: Vec<String> = ["hp-a", "hp-b", "hp-c", "hp-d", "hp-e"]
            .map(String::from)
            .into();
        dispatch.own_first("hp", &mut names);
        assert_eq!(names, ["hp-e", "hp-d", "hp-b", "hp-c", "hp-a"]);
    }

    #[tokio::test]
    async fn a_session_started_again_under_its_name_is_followed_again() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        starts(&dispatch, &id, "hp-app", true, By::Dispatch);
        let ended = |s: &mut super::super::store::Stored| {
            s.sessions[0].last = "ended".into();
            Ok(())
        };
        dispatch.shared.edit(&id, ended).unwrap();
        assert_eq!(dispatch.own("hp", "hp-app"), None);
        starts(&dispatch, &id, "hp-app", false, By::Dispatch);
        assert!(!dispatch.own("hp", "hp-app").unwrap().reads);
        let sessions = |s: &mut super::super::store::Stored| Ok(s.sessions.len());
        assert_eq!(dispatch.shared.edit(&id, sessions).unwrap(), 1);
    }

    #[tokio::test]
    async fn dispatch_hears_again_when_yardbell_did_something_about_a_card() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let card = json!({ "role": "pull", "kind": "ci", "key": "k", "told": true });
        let (id, at) = dispatch
            .post_pull("hp", "hp-app", "/r/app", "t", card)
            .unwrap();
        let held = json!({ "state": "held", "text": "Not yet" });
        assert!(dispatch.note_repair(&id, at, held.clone()));
        assert!(!dispatch.note_repair(&id, at, held), "nothing new");
        assert_eq!(dispatch.event(&id, at).unwrap()["told"], true);
        let sent = json!({ "state": "sent", "text": "Sent", "tries": 1 });
        assert!(dispatch.note_repair(&id, at, sent));
        let (_, _, card) = dispatch.pull_card("k").unwrap();
        assert_eq!(card["repair"]["text"], "Sent");
        assert_eq!(card["told"], false);
        assert!(dispatch.clear_repair(&id, at));
        assert!(!dispatch.clear_repair(&id, at));
        assert_eq!(dispatch.pull_card("other"), None);
    }

    #[tokio::test]
    async fn a_message_yardbell_sent_is_a_step_that_waits_for_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let dispatch = fake_claude(dir.path(), "true");
        let id = conversation(&dispatch, "fix it").await;
        let input = json!({ "machine": "hp", "name": "hp-app", "text": "Fix it" });
        let why = "Sent by Yardbell because CI failed on pull request #12";
        let step = dispatch
            .record_sent(&id, input, why, &Ok(json!({ "sent": true })))
            .unwrap();
        let events = dispatch.get(&id).unwrap()["events"].clone();
        let event = events.as_array().unwrap().last().unwrap();
        assert_eq!(event["id"], step.as_str());
        assert_eq!(
            (&event["by"], &event["status"], &event["why"]),
            (&json!("yardbell"), &json!("auto"), &json!(why))
        );
        assert_eq!(dispatch.waiting_in(&id).map(|(_, n)| n), Some(0));
        assert!(dispatch.pending(&id).is_empty());
    }
}
