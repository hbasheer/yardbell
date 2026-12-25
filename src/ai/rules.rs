use crate::config::Approval;
use crate::dispatch::rules::ANY;
use crate::dispatch::{Rule, Step};
use serde::{Deserialize, Serialize};

pub const STOP: &str = "stop_session";
pub const AREA: &str = "ai_rules";
// remove_worktree's own limits, for every tool and not only the AI.
pub const ANY_TOOL: &str = "Whatever these say, remove_worktree never removes a worktree while a session runs in it or while it has unsaved work, for any tool. Only you can, in Yardbell.";

pub const ONLY_THE_PERSON: &str =
    "only the person changes the AI's rules, in Yardbell's Settings, Agent mode";
pub const REMOVE: &str = "remove_worktree";
pub const CHANGED_SINCE: &str = "The AI rules changed since this page showed them, in another tab or by Undo. The list now shows them as they are: make your change again if you still want it.";

pub struct BuiltIn {
    pub key: &'static str,
    pub text: &'static str,
    pub warning: &'static str,
}

pub const BUILT_IN: [BuiltIn; 7] = [
    BuiltIn {
        key: "stop_sessions",
        text: "The AI may stop sessions",
        warning: "",
    },
    BuiltIn {
        key: "remove_worktrees",
        text: "The AI may remove worktrees",
        warning: "",
    },
    BuiltIn {
        key: "after_typing",
        text: "Also when you typed in the session or took it over",
        warning: "",
    },
    BuiltIn {
        key: "own_only",
        text: "Only the session it started for the same work, and only the worktree Yardbell made for that session",
        warning: "Off, the AI may stop sessions it did not start, yours too unless the rule above is off, and remove worktrees Yardbell did not make for it.",
    },
    BuiltIn {
        key: "finished",
        text: "Only when the work is finished: a To do item marked done, a Linear ticket in a done state",
        warning: "",
    },
    BuiltIn {
        key: "idle",
        text: "Only when the session is idle",
        warning: "",
    },
    BuiltIn {
        key: "nothing_unsaved",
        text: "Only when nothing is unsaved: no uncommitted or untracked changes and no commit that exists nowhere else",
        warning: "Off, the AI may stop a session while its folder has changes that are not committed, or commits that exist nowhere else.",
    },
];

fn on() -> bool {
    true
}

fn is_on(b: &bool) -> bool {
    *b
}

fn any() -> String {
    ANY.into()
}

// Only the person changes these, in Settings, Agent mode: a save from anywhere else that would
// change them is refused (Settings::save).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiRules {
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub stop_sessions: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub remove_worktrees: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub after_typing: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub own_only: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub finished: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub idle: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub nothing_unsaved: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<Added>,
}

impl Default for AiRules {
    fn default() -> Self {
        AiRules {
            stop_sessions: true,
            remove_worktrees: true,
            after_typing: true,
            own_only: true,
            finished: true,
            idle: true,
            nothing_unsaved: true,
            added: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Added {
    #[serde(default = "on")]
    pub on: bool,
    #[serde(default = "any")]
    pub action: String,
    #[serde(default = "any")]
    pub machine: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    pub approval: Approval,
}

// What an added rule says about a step.
#[derive(Debug, PartialEq)]
pub enum Says<'a> {
    Nothing,
    Ask(&'a Added),
    Refuse(&'a Added),
}

pub fn text_of(key: &str) -> &'static str {
    BUILT_IN
        .iter()
        .find(|b| b.key == key)
        .map_or("", |b| b.text)
}

impl AiRules {
    pub fn is_default(&self) -> bool {
        *self == AiRules::default()
    }

    // As Settings and read_settings show them: each rule in plain words with its switch.
    pub fn view(&self) -> serde_json::Value {
        let built_in: Vec<_> = BUILT_IN
            .iter()
            .map(|b| {
                serde_json::json!({
                    "key": b.key,
                    "text": b.text,
                    "warning": b.warning,
                    "on": self.is_on(b.key),
                })
            })
            .collect();
        let added: Vec<_> = self
            .added
            .iter()
            .map(|a| {
                let mut shown = serde_json::to_value(a).unwrap_or_default();
                shown["text"] = a.describe().into();
                shown
            })
            .collect();
        serde_json::json!({ "built_in": built_in, "added": added, "any_tool": ANY_TOOL, "seen": self.seen() })
    }

    // Settings saves with the stamp of the rules it showed, so a page that missed a change made
    // in another tab or by Undo cannot put the older rules back.
    pub fn seen(&self) -> String {
        use sha2::{Digest, Sha256};
        let text = serde_json::to_string(self).unwrap_or_default();
        Sha256::digest(text.as_bytes())
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    pub fn trimmed(mut self) -> AiRules {
        for a in &mut self.added {
            a.machine = a.machine.trim().to_string();
            a.folder = a.folder.trim().to_string();
        }
        self
    }

    pub fn is_on(&self, key: &str) -> bool {
        match key {
            "stop_sessions" => self.stop_sessions,
            "remove_worktrees" => self.remove_worktrees,
            "after_typing" => self.after_typing,
            "own_only" => self.own_only,
            "finished" => self.finished,
            "idle" => self.idle,
            "nothing_unsaved" => self.nothing_unsaved,
            _ => false,
        }
    }

    // The rule that names the most of step, machine and folder decides, and a refusal wins, as
    // Dispatch's rules do. A rule that names a folder Yardbell cannot see refuses, since it cannot
    // tell that the rule does not apply.
    pub fn says(&self, step: &Step) -> Says<'_> {
        let on: Vec<&Added> = self.added.iter().filter(|a| a.on).collect();
        let rules: Vec<Rule> = on
            .iter()
            .map(|a| Rule {
                action: a.action.clone(),
                machine: a.machine.clone(),
                folder: a.folder.clone(),
                approval: match step.folders.is_none() && !a.folder.is_empty() {
                    true => Approval::Deny,
                    false => a.approval,
                },
            })
            .collect();
        let verdict = crate::dispatch::decide_step(Approval::Allow, &rules, step);
        let Some(rule) = verdict.rule else {
            return Says::Nothing;
        };
        let at = rules
            .iter()
            .position(|r| std::ptr::eq(r, rule))
            .expect("the rule decided is one of them");
        match verdict.approval {
            Approval::Deny => Says::Refuse(on[at]),
            Approval::Prompt => Says::Ask(on[at]),
            Approval::Allow => Says::Nothing,
        }
    }

    pub fn validate(&self, known_machine: impl Fn(&str) -> bool) -> Result<(), String> {
        for (i, a) in self.added.iter().enumerate() {
            let n = i + 1;
            if ![STOP, REMOVE, ANY].contains(&a.action.as_str()) {
                return Err(format!(
                    "AI rule {n}: the step must be {STOP}, {REMOVE} or any"
                ));
            }
            if a.approval == Approval::Allow {
                return Err(format!(
                    "AI rule {n}: an added rule asks you first or refuses; what the AI may do at once is set by the rules above it"
                ));
            }
            if a.machine != ANY && !known_machine(&a.machine) {
                return Err(format!("AI rule {n}: there is no machine {}", a.machine));
            }
            if !a.folder.is_empty() {
                crate::dispatch::valid_folder_pattern(&a.folder)
                    .map_err(|e| format!("AI rule {n}: folder {:?}: {e}", a.folder))?;
            }
        }
        Ok(())
    }

    // One line for each rule that changed, for the Activity log.
    pub fn changes(&self, next: &AiRules) -> Vec<String> {
        let mut lines: Vec<String> = BUILT_IN
            .iter()
            .filter(|b| self.is_on(b.key) != next.is_on(b.key))
            .map(|b| switched(next.is_on(b.key), b.text))
            .collect();
        let gone: Vec<&Added> = self
            .added
            .iter()
            .filter(|a| !next.added.iter().any(|b| b.same(a)))
            .collect();
        let new: Vec<&Added> = next
            .added
            .iter()
            .filter(|b| !self.added.iter().any(|a| a.same(b)))
            .collect();
        for a in &self.added {
            if let Some(b) = next.added.iter().find(|b| b.same(a) && b.on != a.on) {
                lines.push(switched(b.on, &b.describe()));
            }
        }
        let paired = gone.len().min(new.len());
        for (a, b) in gone.iter().zip(&new) {
            lines.push(format!(
                "Changed the AI rule \"{}\" to \"{}\"",
                a.describe(),
                b.describe()
            ));
        }
        for a in &gone[paired..] {
            lines.push(format!("Deleted the AI rule \"{}\"", a.describe()));
        }
        for b in &new[paired..] {
            let off = if b.on { "" } else { ", switched off" };
            lines.push(format!("Added the AI rule \"{}\"{off}", b.describe()));
        }
        lines
    }
}

// The same line for a change that Undo made.
pub fn undone(line: &str) -> String {
    let mut chars = line.chars();
    let first = chars.next().map(|c| c.to_lowercase().to_string());
    format!("Undo {}{}", first.unwrap_or_default(), chars.as_str())
}

fn switched(on: bool, text: &str) -> String {
    let word = if on { "on" } else { "off" };
    format!("Turned {word} the AI rule \"{text}\"")
}

impl Added {
    fn same(&self, other: &Added) -> bool {
        self.action == other.action
            && self.machine == other.machine
            && self.folder.trim_end_matches('/') == other.folder.trim_end_matches('/')
            && self.approval == other.approval
    }

    pub fn describe(&self) -> String {
        let step = match self.action.as_str() {
            STOP => "stops a session",
            REMOVE => "removes a worktree",
            _ => "stops a session or removes a worktree",
        };
        let machine = match self.machine.as_str() {
            ANY => String::new(),
            m => format!(" on {m}"),
        };
        let folder = match self.folder.as_str() {
            "" => String::new(),
            f => format!(" in {f}"),
        };
        match self.approval {
            Approval::Deny => format!("The AI never {step}{machine}{folder}"),
            Approval::Prompt | Approval::Allow => {
                let step = step
                    .replacen("stops", "stop", 1)
                    .replacen("removes", "remove", 1);
                format!("The AI asks you before it may {step}{machine}{folder}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn added(value: serde_json::Value) -> Added {
        serde_json::from_value(value).unwrap()
    }

    fn step(action: &str, machine: &str, folders: Option<&[&str]>) -> Step {
        Step {
            action: action.into(),
            machine: machine.into(),
            folders: folders.map(|f| f.iter().map(|s| s.to_string()).collect()),
        }
    }

    #[test]
    fn every_rule_starts_on_and_an_empty_section_is_the_default() {
        let rules: AiRules = serde_json::from_value(json!({})).unwrap();
        assert!(rules.is_default());
        for b in BUILT_IN {
            assert!(rules.is_on(b.key), "{}", b.key);
        }
        assert_eq!(serde_json::to_value(&rules).unwrap(), json!({}));
    }

    #[test]
    fn a_rule_switched_off_is_kept_and_the_rest_stay_on() {
        let rules: AiRules = serde_json::from_value(json!({ "nothing_unsaved": false })).unwrap();
        assert!(!rules.is_on("nothing_unsaved"));
        assert!(rules.is_on("own_only"));
        assert_eq!(
            serde_json::to_value(&rules).unwrap(),
            json!({ "nothing_unsaved": false })
        );
    }

    #[test]
    fn an_unknown_rule_is_refused_rather_than_ignored() {
        assert!(serde_json::from_value::<AiRules>(json!({ "own": false })).is_err());
    }

    #[test]
    fn the_two_rules_that_can_lose_work_carry_a_warning() {
        let warned: Vec<&str> = BUILT_IN
            .iter()
            .filter(|b| !b.warning.is_empty())
            .map(|b| b.key)
            .collect();
        assert_eq!(warned, ["own_only", "nothing_unsaved"]);
    }

    #[test]
    fn an_added_rule_asks_or_refuses_where_it_matches() {
        let rules = AiRules {
            added: vec![
                added(json!({ "action": "stop_session", "machine": "hp", "approval": "ask" })),
                added(json!({ "action": "any", "folder": "acme/*", "approval": "deny" })),
            ],
            ..AiRules::default()
        };
        let hp = step(STOP, "hp", Some(&["slot2"]));
        assert!(matches!(rules.says(&hp), Says::Ask(a) if a.machine == "hp"));
        assert_eq!(
            rules.says(&step(STOP, "mini", Some(&["slot2"]))),
            Says::Nothing
        );
        let acme = step(REMOVE, "hp", Some(&["acme/web"]));
        assert!(matches!(rules.says(&acme), Says::Refuse(a) if a.folder == "acme/*"));
    }

    #[test]
    fn an_added_rule_switched_off_says_nothing() {
        let rules = AiRules {
            added: vec![added(
                json!({ "on": false, "action": "stop_session", "approval": "deny" }),
            )],
            ..AiRules::default()
        };
        assert_eq!(rules.says(&step(STOP, "hp", Some(&[]))), Says::Nothing);
    }

    #[test]
    fn a_folder_rule_refuses_where_the_folder_is_unknown() {
        let rules = AiRules {
            added: vec![added(json!({ "folder": "acme", "approval": "ask" }))],
            ..AiRules::default()
        };
        assert!(matches!(
            rules.says(&step(STOP, "hp", None)),
            Says::Refuse(_)
        ));
        assert!(matches!(
            rules.says(&step(STOP, "hp", Some(&["acme"]))),
            Says::Ask(_)
        ));
    }

    #[test]
    fn added_rules_only_ask_or_refuse_the_clean_up_steps() {
        let known = |m: &str| m == "hp";
        let with = |a: serde_json::Value| AiRules {
            added: vec![added(a)],
            ..AiRules::default()
        };
        assert!(
            with(json!({ "action": "stop_session", "approval": "deny" }))
                .validate(known)
                .is_ok()
        );
        for bad in [
            json!({ "action": "stop_session", "approval": "allow" }),
            json!({ "action": "merge_pull", "approval": "deny" }),
            json!({ "machine": "nowhere", "approval": "deny" }),
        ] {
            assert!(with(bad.clone()).validate(known).is_err(), "{bad}");
        }
    }

    #[test]
    fn each_change_is_one_line_naming_the_rule() {
        let before = AiRules {
            added: vec![
                added(json!({ "action": "stop_session", "approval": "deny" })),
                added(json!({ "action": "remove_worktree", "approval": "ask" })),
            ],
            ..AiRules::default()
        };
        let after = AiRules {
            own_only: false,
            added: vec![
                added(json!({ "on": false, "action": "stop_session", "approval": "deny" })),
                added(json!({ "action": "remove_worktree", "machine": "hp", "approval": "ask" })),
                added(json!({ "approval": "deny" })),
            ],
            ..AiRules::default()
        };
        assert_eq!(
            before.changes(&after),
            [
                format!("Turned off the AI rule \"{}\"", text_of("own_only")),
                "Turned off the AI rule \"The AI never stops a session\"".to_string(),
                "Changed the AI rule \"The AI asks you before it may remove a worktree\" to \"The AI asks you before it may remove a worktree on hp\"".to_string(),
                "Added the AI rule \"The AI never stops a session or removes a worktree\"".to_string(),
            ]
        );
        assert_eq!(
            after.changes(&AiRules::default())[0],
            format!("Turned on the AI rule \"{}\"", text_of("own_only"))
        );
        assert!(before.changes(&before).is_empty());
    }
}
