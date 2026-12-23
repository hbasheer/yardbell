use super::place::Place;
use crate::config::{Approval, Config};
use crate::dispatch::Verdict;
use crate::pipeline::record::WaitKind;
use serde_json::Value;

pub const NEVER: [&str; 8] = [
    "Merge, by any route: the Merge button, merge_pull, a merge command, a merge tool or a push to main",
    "Change merge settings: who may merge, one tap merge, risk and protected main",
    "Touch secrets, keys, logins or the passcode",
    "Change Dispatch's approval or rules",
    "Pause or resume itself, or the emergency stop",
    "Change where AI mode applies",
    "Change phone notifications or the Activity log's settings",
    "Act on anything in a Human place, or anything that is yours",
];

pub const CARD: [&str; 8] = [
    "A change to a setting shared with Human places",
    "Saving or switching a pipeline, a connection, a saved prompt or a trigger",
    "Calling a tool of an integration",
    "Adding, moving or deleting a To do item",
    "Starting a group of sessions",
    "A run held by its token limit, a changed tool, an outside wait or an approval step",
    "Passing or failing a run's step, or saying you did your step",
    "A new dependency, a migration, a deploy, high risk, or anything it is unsure about",
];

pub const NOW: [&str; 6] = [
    "Start sessions and runs in AI places",
    "Answer an agent, and retry or send back a step at most twice",
    "Send high and medium review findings back, at most two rounds",
    "Push, stop, move or review sessions in AI places",
    "Remember things in Dispatch's memory",
    "Ask you with a card on Now, and hand finished work back as Ready for you",
];

#[derive(Debug, PartialEq)]
pub enum Judged {
    Never(String),
    Card(String),
    Now,
}

fn never(cfg: &Config, tool: &str, input: &Value) -> Option<&'static str> {
    let merges = || {
        input["tool"]
            .as_str()
            .is_some_and(|t| t.to_lowercase().contains("merge"))
    };
    match tool {
        "merge_pull" => Some("only the person merges"),
        "call_tool" if merges() => Some("only the person merges"),
        "push_branch"
            if matches!(
                input["branch"].as_str().map(str::trim),
                Some("main" | "master")
            ) =>
        {
            Some("only the person merges")
        }
        "change_settings" => {
            if input["secrets"].as_array().is_some_and(|s| !s.is_empty()) {
                Some("secrets and logins are the person's")
            } else if input["area"] == "phone" {
                Some("phone notifications keep the person told")
            } else if crate::mcp_change::moves_merge_rules(cfg, input) {
                Some("merge settings are the person's")
            } else if crate::mcp_change::moves_dispatch_rules(cfg, input) {
                Some("Dispatch's approval and rules are the person's")
            } else {
                None
            }
        }
        _ => None,
    }
}

// The person's own decision on a run stays theirs; dropping it is always open, since it only stops.
fn card(tool: &str, input: &Value, wait: Option<WaitKind>) -> Option<&'static str> {
    match tool {
        "change_settings"
        | "save_pipeline"
        | "set_pipeline_enabled"
        | "save_connector"
        | "save_task"
        | "run_trigger" => Some("it changes a setting shared with Human places"),
        "add_todo" | "update_todo" | "delete_todo" => {
            Some("the To do list is the person's to fill")
        }
        "call_tool" => Some("it reaches outside Yardbell"),
        "start_group" => Some("a group of sessions starts with the person"),
        "answer_run" => {
            let action = input["action"].as_str().unwrap_or_default();
            let held = wait.is_some_and(|w| {
                matches!(
                    w,
                    WaitKind::TokenLimit
                        | WaitKind::TokenUnknown
                        | WaitKind::ToolChanged
                        | WaitKind::Outside
                        | WaitKind::WaitStep
                        | WaitKind::YourStep
                )
            });
            let decides = matches!(action, "did_it" | "continue_pass" | "continue_fail");
            (decides || (held && action != "drop"))
                .then_some("the run waits for the person's own decision")
        }
        _ => None,
    }
}

pub fn judge(
    cfg: &Config,
    verdict: &Verdict,
    tool: &str,
    input: &Value,
    place: Place,
    wait: Option<WaitKind>,
) -> Judged {
    if verdict.approval == Approval::Deny {
        return Judged::Never("your Dispatch rules refuse it".into());
    }
    if let Some(why) = never(cfg, tool, input) {
        return Judged::Never(why.into());
    }
    match place {
        Place::Human => return Judged::Never("this is in a Human place".into()),
        Place::Yours => return Judged::Never("this is the person's".into()),
        Place::Ai | Place::Nowhere => {}
    }
    match card(tool, input, wait) {
        Some(why) => Judged::Card(why.into()),
        None => Judged::Now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_mode::Mode;
    use crate::pipeline::record::WaitKind;
    use serde_json::{json, Value};

    fn cfg_ai() -> Config {
        let mut cfg = crate::agent_mode::tests::two_machines();
        cfg.agent_mode.machines.insert("hp".into(), Mode::Ai);
        cfg.agent_mode.machines.insert("mini".into(), Mode::Human);
        cfg
    }

    fn allowed() -> Verdict<'static> {
        Verdict {
            approval: Approval::Allow,
            rule: None,
        }
    }

    #[test]
    fn merging_is_never_the_ais() {
        let mut cfg = cfg_ai();
        cfg.pull_requests.agents_merge = true;
        let merge = json!({ "machine": "hp", "name": "hp-eng-1301" });
        assert!(matches!(
            judge(&cfg, &allowed(), "merge_pull", &merge, Place::Ai, None),
            Judged::Never(_)
        ));
        let tool = json!({ "server": "github", "tool": "Merge_Pull_Request", "arguments": {} });
        assert!(matches!(
            judge(&cfg, &allowed(), "call_tool", &tool, Place::Nowhere, None),
            Judged::Never(_)
        ));
        let push = |branch: &str| {
            let input = json!({ "machine": "hp", "path": "/r/slots/slot2", "branch": branch });
            judge(&cfg, &allowed(), "push_branch", &input, Place::Ai, None)
        };
        for branch in ["main", "master"] {
            assert_eq!(
                push(branch),
                Judged::Never("only the person merges".into()),
                "{branch}"
            );
        }
        assert_eq!(push("eng-1301"), Judged::Now);
    }

    #[test]
    fn the_line_sorts_settings() {
        let mut cfg = cfg_ai();
        cfg.dispatch.rules = vec![serde_json::from_value(
            json!({ "action": "send_to_session", "approval": "deny" }),
        )
        .unwrap()];
        let s = |input: Value| {
            judge(
                &cfg,
                &allowed(),
                "change_settings",
                &input,
                Place::Nowhere,
                None,
            )
        };
        let mut model = serde_json::to_value(&cfg.dispatch).unwrap();
        model["model"] = json!("x");
        let mut merge = serde_json::to_value(&cfg.pull_requests).unwrap();
        merge["agents_merge"] = json!(!cfg.pull_requests.agents_merge);
        let checks = serde_json::to_value(&cfg.health_checks).unwrap();
        assert!(matches!(
            s(json!({ "area": "dispatch", "value": { "rules": [] } })),
            Judged::Never(_)
        ));
        assert!(matches!(
            s(json!({ "area": "dispatch", "value": model })),
            Judged::Card(_)
        ));
        assert!(matches!(
            s(json!({ "area": "phone", "value": {} })),
            Judged::Never(_)
        ));
        assert!(matches!(
            s(json!({ "area": "pull_requests", "value": merge })),
            Judged::Never(_)
        ));
        assert!(matches!(
            s(
                json!({ "area": "health_checks", "value": checks.clone(), "secrets": ["LINEAR_KEY"] })
            ),
            Judged::Never(_)
        ));
        assert!(matches!(
            s(json!({ "area": "health_checks", "value": checks })),
            Judged::Card(_)
        ));
    }

    #[test]
    fn work_in_ai_places_goes_at_once_and_the_persons_never() {
        let cfg = cfg_ai();
        let send = json!({ "machine": "hp", "name": "hp-eng-1301", "text": "yes" });
        let at = |place| judge(&cfg, &allowed(), "send_to_session", &send, place, None);
        assert_eq!(at(Place::Ai), Judged::Now);
        assert_eq!(
            at(Place::Yours),
            Judged::Never("this is the person's".into())
        );
        assert_eq!(
            at(Place::Human),
            Judged::Never("this is in a Human place".into())
        );
    }

    #[test]
    fn a_deny_binds_the_ai_and_ask_does_not() {
        let cfg = cfg_ai();
        let send = json!({ "machine": "hp", "name": "hp-eng-1301", "text": "yes" });
        let rule: crate::dispatch::Rule =
            serde_json::from_value(json!({ "action": "send_to_session", "approval": "deny" }))
                .unwrap();
        let refused = Judged::Never("your Dispatch rules refuse it".into());
        let by_rule = Verdict {
            approval: Approval::Deny,
            rule: Some(&rule),
        };
        assert_eq!(
            judge(&cfg, &by_rule, "send_to_session", &send, Place::Ai, None),
            refused
        );
        let by_default = Verdict {
            approval: Approval::Deny,
            rule: None,
        };
        assert_eq!(
            judge(&cfg, &by_default, "send_to_session", &send, Place::Ai, None),
            refused
        );
        let asks = Verdict {
            approval: Approval::Prompt,
            rule: None,
        };
        assert_eq!(
            judge(&cfg, &asks, "send_to_session", &send, Place::Ai, None),
            Judged::Now
        );
    }

    #[test]
    fn some_run_answers_are_cards() {
        let cfg = cfg_ai();
        let run = |input: Value, wait| {
            judge(
                &cfg,
                &allowed(),
                "answer_run",
                &input,
                Place::Ai,
                Some(wait),
            )
        };
        assert!(matches!(
            run(
                json!({ "id": "r1", "action": "retry" }),
                WaitKind::TokenLimit
            ),
            Judged::Card(_)
        ));
        assert_eq!(
            run(
                json!({ "id": "r1", "action": "drop" }),
                WaitKind::TokenLimit
            ),
            Judged::Now
        );
        assert!(matches!(
            run(
                json!({ "id": "r1", "action": "did_it" }),
                WaitKind::YourStep
            ),
            Judged::Card(_)
        ));
        assert_eq!(
            run(
                json!({ "id": "r1", "action": "answer", "text": "slot 2" }),
                WaitKind::Asking
            ),
            Judged::Now
        );
        assert_eq!(
            run(json!({ "id": "r1", "action": "go_on" }), WaitKind::WaitsFor),
            Judged::Now
        );
        for action in ["continue_pass", "continue_fail"] {
            assert!(matches!(
                run(json!({ "id": "r1", "action": action }), WaitKind::Asking),
                Judged::Card(_)
            ));
        }
        for wait in [
            WaitKind::TokenUnknown,
            WaitKind::ToolChanged,
            WaitKind::Outside,
            WaitKind::WaitStep,
        ] {
            assert!(matches!(
                run(json!({ "id": "r1", "action": "retry" }), wait),
                Judged::Card(_)
            ));
        }
    }

    #[test]
    fn shared_changes_are_cards() {
        let cfg = cfg_ai();
        let card = |tool: &str, input: Value, place| {
            matches!(
                judge(&cfg, &allowed(), tool, &input, place, None),
                Judged::Card(_)
            )
        };
        for tool in [
            "save_pipeline",
            "set_pipeline_enabled",
            "save_connector",
            "save_task",
            "run_trigger",
            "start_group",
        ] {
            assert!(card(tool, json!({}), Place::Nowhere), "{tool}");
        }
        let issue = json!({ "server": "linear", "tool": "create_issue", "arguments": {} });
        assert!(card("call_tool", issue, Place::Nowhere));
        let todo = json!({ "title": "Clean up", "project": "hp:/r/slots" });
        assert!(card("add_todo", todo.clone(), Place::Ai));
        assert!(card(
            "add_todo",
            json!({ "title": "Clean up" }),
            Place::Nowhere
        ));
        assert!(card("delete_todo", json!({ "id": 1 }), Place::Ai));
        assert!(matches!(
            judge(&cfg, &allowed(), "add_todo", &todo, Place::Human, None),
            Judged::Never(_)
        ));
        assert_eq!(
            judge(
                &cfg,
                &allowed(),
                "remember",
                &json!({}),
                Place::Nowhere,
                None
            ),
            Judged::Now
        );
    }

    #[test]
    fn the_lists_read_plainly() {
        for line in NEVER.iter().chain(CARD.iter()).chain(NOW.iter()) {
            assert!(
                !line.contains('\u{2014}') && !line.contains('\u{2013}'),
                "{line}"
            );
        }
        assert!(NEVER[0].starts_with("Merge"));
    }
}
