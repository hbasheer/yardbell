use super::definition::{MachineChoice, StepKind};
use super::record::Run;
use crate::config::Config;
use chrono::{DateTime, Duration, Local, TimeZone};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

const OLD_AFTER_MINUTES: i64 = 30;
// The limits of a whole plan. A limit on one model says nothing about the others.
const COUNTED: [&str; 4] = ["five_hour", "seven_day", "session", "weekly"];
const GEMINI: &str = "gemini";

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub limit: String,
    pub used: u32,
    pub resets: Option<DateTime<Local>>,
}

// Without windows, nothing is known about the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentPlan {
    pub agent: String,
    pub label: String,
    pub plan: String,
    pub windows: Vec<Window>,
    pub tells_tokens: bool,
    pub can_be_read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plans {
    pub default_agent: String,
    pub agents: Vec<AgentPlan>,
    // Only for the machines in `to_ask`.
    pub installed: HashMap<String, Vec<String>>,
}

fn windows(provider: &Value, now: &DateTime<Local>) -> Vec<Window> {
    let seen = provider["seen"].as_str().unwrap_or_default();
    let fresh = DateTime::parse_from_rfc3339(seen)
        .is_ok_and(|at| *now - at.with_timezone(&Local) <= Duration::minutes(OLD_AFTER_MINUTES));
    if !fresh {
        return Vec::new();
    }
    let by_model = provider["id"] == GEMINI;
    let all = provider["windows"].as_array().into_iter().flatten();
    let found = all.filter_map(|w| {
        if !by_model && !COUNTED.contains(&w["name"].as_str()?) {
            return None;
        }
        let used = match w["status"] == "rejected" {
            true => 1.0,
            false => w["used"].as_f64()?,
        };
        let label = w["label"].as_str()?;
        Some(Window {
            limit: match label.ends_with("limit") {
                true => lower_first(label),
                false => format!("{label} limit"),
            },
            used: (used * 100.0).round() as u32,
            resets: w["resets_at"]
                .as_i64()
                .and_then(|at| Local.timestamp_opt(at, 0).single()),
        })
    });
    let found = found.filter(|w| w.resets.is_none_or(|at| at > *now));
    // Gemini limits each model and not the plan, which has room while one of them has.
    match by_model {
        true => found.min_by_key(|w| w.used).into_iter().collect(),
        false => found.collect(),
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_lowercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

impl Plans {
    pub fn read(cfg: &Config, providers: &[Value], now: &DateTime<Local>) -> Plans {
        let takes_a_task = cfg.agents().into_iter().filter(|a| a.prompt_arg.is_some());
        let agents = takes_a_task.filter_map(|a| {
            let process = a.process_name();
            let provider = providers.iter().find(|p| p["id"] == process.as_str())?;
            Some(AgentPlan {
                label: a.display(),
                plan: provider["name"].as_str().unwrap_or_default().to_string(),
                windows: windows(provider, now),
                tells_tokens: cfg.agent_reports_tokens(&a.name),
                can_be_read_only: a.read_only_flags().is_some(),
                agent: a.name,
            })
        });
        Plans {
            default_agent: cfg.default_agent().to_string(),
            agents: agents.collect(),
            installed: HashMap::new(),
        }
    }

    pub fn holding(&self, run: &Run, limit: u32) -> Option<(&AgentPlan, &Window)> {
        if limit == 0 || run.anyway || run.under_way() {
            return None;
        }
        let named = named_agent(run);
        let agent = match named.is_empty() {
            true => self.default_agent.as_str(),
            false => named,
        };
        let plan = self.agents.iter().find(|a| a.agent == agent)?;
        let over = plan.windows.iter().filter(|w| w.used >= limit);
        let last = over.max_by_key(|w| (w.resets.is_none(), w.resets))?;
        Some((plan, last))
    }

    pub fn instead(&self, run: &Run, limit: u32) -> Option<&AgentPlan> {
        if !named_agent(run).is_empty() {
            return None;
        }
        let machines = machines(run);
        let has = |m: &String, agent: &AgentPlan| {
            let there = self.installed.get(m);
            there.is_some_and(|names| names.contains(&agent.agent))
        };
        self.agents
            .iter()
            .filter(|a| !a.windows.is_empty() && a.windows.iter().all(|w| w.used < limit))
            .filter(|a| a.tells_tokens || run.tokens.limit.is_none())
            .filter(|a| a.can_be_read_only || !reads_only(run))
            .filter(|a| machines.iter().all(|m| has(m, a)))
            .min_by_key(|a| a.windows.iter().map(|w| w.used).max())
    }

    pub fn to_ask(&self, queued: &[&Run], limit: u32) -> BTreeSet<String> {
        let held = queued.iter().filter(|r| named_agent(r).is_empty());
        held.filter(|r| self.holding(r, limit).is_some())
            .flat_map(|r| machines(r))
            .collect()
    }
}

// Empty when the step leaves it to the default agent.
fn named_agent(run: &Run) -> &str {
    let step = run.definition.as_ref().and_then(|d| d.step(&run.step));
    match step.map(|s| &s.kind) {
        Some(StepKind::Agent { agent, .. }) => agent,
        _ => "",
    }
}

fn unnamed(run: &Run) -> impl Iterator<Item = (&MachineChoice, bool)> {
    let steps = run.definition.iter().flat_map(|d| &d.steps);
    steps.filter_map(|s| match &s.kind {
        StepKind::Agent {
            agent,
            machine,
            read_only,
            ..
        } if agent.is_empty() => Some((machine, *read_only)),
        _ => None,
    })
}

fn reads_only(run: &Run) -> bool {
    unnamed(run).any(|(_, read_only)| read_only)
}

fn machines(run: &Run) -> BTreeSet<String> {
    let mut all: BTreeSet<String> = unnamed(run)
        .map(|(choice, _)| machine_of(run, choice))
        .chain(run.slot.clone())
        .collect();
    all.remove("");
    all
}

fn machine_of(run: &Run, choice: &MachineChoice) -> String {
    let mut choice = choice;
    for _ in &run.def().steps {
        let MachineChoice::SameAs(other) = choice else {
            break;
        };
        match run.def().step(other).map(|s| &s.kind) {
            Some(StepKind::Agent { machine, .. }) => choice = machine,
            _ => return String::new(),
        }
    }
    match choice {
        MachineChoice::Name(m) => m.clone(),
        MachineChoice::Pick(_) => run.place.machine.clone(),
        MachineChoice::SameAs(_) => String::new(),
    }
}

impl Window {
    pub fn waits(&self, plan: &str, now: &DateTime<Local>) -> String {
        let used = format!("{}% of the {} is used", self.used, self.limit);
        let resets = self.resets.map_or_else(String::new, |at| {
            let days = (at.date_naive() - now.date_naive()).num_days();
            let shape = match days {
                0 => "at %H:%M",
                1..=6 => "%a %H:%M",
                _ => "%a %-d %b, %H:%M",
            };
            format!(". Resets {}", at.format(shape))
        });
        format!("Waits for the {plan} plan: {used}{resets}")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pipeline::engine::tests::{at, run_of};
    use crate::pipeline::record::RunState;
    use serde_json::json;

    fn cfg(yaml: &str) -> Config {
        let base = "machines:\n  - {name: hp, local: true, root: /r}\n";
        serde_yaml::from_str(&format!("{base}{yaml}")).unwrap()
    }

    fn provider(id: &str, name: &str, seen: DateTime<Local>, windows: Value) -> Value {
        json!({ "id": id, "name": name, "seen": seen.to_rfc3339(), "windows": windows })
    }

    fn window(name: &str, label: &str, used: f64, resets: DateTime<Local>) -> Value {
        json!({ "name": name, "label": label, "used": used, "resets_at": resets.timestamp(), "status": "allowed" })
    }

    fn november(day: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 11, day, 9, 0, 0).unwrap()
    }

    fn claude(used: f64) -> Value {
        let windows = json!([
            window("five_hour", "5-hour limit", 0.2, at(50)),
            window("seven_day", "Weekly limit", used, november(2)),
        ]);
        provider("claude", "Claude", at(0), windows)
    }

    fn queued(template: &str) -> Run {
        let mut run = run_of(template);
        run.step = "implement".into();
        run.state = RunState::Queued;
        run.slot = Some("hp".into());
        run.place.machine = "hp".into();
        run
    }

    fn reason(plans: &Plans, run: &Run, limit: u32) -> Option<String> {
        let (plan, window) = plans.holding(run, limit)?;
        Some(window.waits(&plan.plan, &at(0)))
    }

    #[test]
    fn a_nearly_full_plan_holds_a_run_and_says_when_it_resets() {
        let run = queued("Implement my tickets");
        let says = |used, limit| {
            let plans = Plans::read(&cfg(""), &[claude(used)], &at(0));
            reason(&plans, &run, limit)
        };
        assert_eq!(
            says(0.94, 90).as_deref(),
            Some("Waits for the Claude plan: 94% of the weekly limit is used. Resets Mon 09:00")
        );
        assert!(says(0.9, 90).is_some(), "from the limit on");
        assert_eq!(says(0.89, 90), None);
        assert_eq!(says(0.99, 0), None, "0 turns it off");
        assert!(says(0.6, 50).is_some());
    }

    #[test]
    fn what_is_unknown_old_or_reset_holds_nothing() {
        let run = queued("Implement my tickets");
        let says = |provider: Value, now: DateTime<Local>| {
            Plans::read(&cfg(""), &[provider], &now)
                .holding(&run, 90)
                .is_some()
        };
        assert!(says(claude(0.95), at(30)));
        assert!(!says(claude(0.95), at(31)), "read too long ago");
        assert!(!says(json!({ "id": "claude", "windows": [] }), at(0)));
        let short = |resets| window("five_hour", "5-hour limit", 0.97, resets);
        let one = |w: Value| provider("claude", "Claude", at(0), json!([w]));
        assert!(says(one(short(at(20))), at(19)));
        assert!(!says(one(short(at(20))), at(20)), "it was reset since");
        let model = window("seven_day_fable", "Weekly Fable", 0.97, november(2));
        assert!(!says(one(model), at(0)), "other models have room");
        assert!(Plans::read(&cfg(""), &[], &at(0))
            .holding(&run, 90)
            .is_none());
    }

    #[test]
    fn the_limit_that_resets_last_is_the_one_named() {
        let run = queued("Implement my tickets");
        let windows = json!([
            window("five_hour", "5-hour limit", 0.96, at(50)),
            window("seven_day", "Weekly limit", 0.91, november(2)),
        ]);
        let both = provider("claude", "Claude", at(0), windows);
        let plans = Plans::read(&cfg(""), &[both], &at(0));
        assert!(reason(&plans, &run, 90)
            .unwrap()
            .contains("91% of the weekly limit"));
        let mut locked = window("five_hour", "5-hour limit", 0.4, at(50));
        locked["status"] = json!("rejected");
        let locked = provider("claude", "Claude", at(0), json!([locked]));
        let plans = Plans::read(&cfg(""), &[locked], &at(0));
        assert_eq!(
            reason(&plans, &run, 90).as_deref(),
            Some("Waits for the Claude plan: 100% of the 5-hour limit is used. Resets at 09:50")
        );
    }

    #[test]
    fn every_agent_is_matched_to_its_plan() {
        let settings = "default_agent: quick\nagents:\n  - {name: quick, command: codex -m mini, resume: codex resume, prompt_arg: ''}\n";
        let codex = json!([
            window("session", "5-hour limit", 0.3, at(50)),
            window("weekly", "Weekly limit", 0.93, november(18)),
            window("weekly_astra", "Astra weekly limit", 1.0, november(2)),
        ]);
        let codex = provider("codex", "Codex", at(0), codex);
        let gemini = |pro: f64, flash: f64| {
            let windows = json!([
                window("gemini-3-pro", "Gemini 3 Pro", pro, november(2)),
                window("gemini-3-flash", "Gemini 3 Flash", flash, at(45)),
            ]);
            provider("gemini", "Gemini", at(0), windows)
        };
        let mut run = queued("Implement my tickets");
        let plans = Plans::read(&cfg(settings), &[codex.clone(), gemini(0.99, 0.2)], &at(0));
        assert_eq!(
            reason(&plans, &run, 90).as_deref(),
            Some("Waits for the Codex plan: 93% of the weekly limit is used. Resets Wed 18 Nov, 09:00")
        );
        name(&mut run, "gemini");
        assert_eq!(reason(&plans, &run, 90), None, "one of its models has room");
        let plans = Plans::read(&cfg(settings), &[codex, gemini(0.99, 0.95)], &at(0));
        assert_eq!(
            reason(&plans, &run, 90).as_deref(),
            Some("Waits for the Gemini plan: 95% of the Gemini 3 Flash limit is used. Resets at 09:45")
        );
        name(&mut run, "aider");
        assert_eq!(reason(&plans, &run, 90), None);
    }

    fn name(run: &mut Run, agent: &str) {
        let def = run.definition.as_mut().unwrap();
        for step in &mut def.steps {
            if let StepKind::Agent { agent: own, .. } = &mut step.kind {
                *own = agent.into();
            }
        }
    }

    #[test]
    fn a_run_under_way_or_started_anyway_is_not_held() {
        let plans = Plans::read(&cfg(""), &[claude(0.95)], &at(0));
        let run = queued("Implement my tickets");
        assert!(plans.holding(&run, 90).is_some());
        let mut later = run.clone();
        later.state_of("implement").session = "hp-1".into();
        assert!(plans.holding(&later, 90).is_none());
        let mut anyway = run;
        anyway.anyway = true;
        assert!(plans.holding(&anyway, 90).is_none());
    }

    pub(crate) fn plan(agent: &str, label: &str, used: u32) -> AgentPlan {
        AgentPlan {
            agent: agent.into(),
            label: label.into(),
            plan: label.into(),
            windows: vec![Window {
                limit: "weekly limit".into(),
                used,
                resets: Some(november(2)),
            }],
            tells_tokens: agent == "claude",
            can_be_read_only: agent != "gemini",
        }
    }

    // The template's steps run on hp, and its QA on devbox.
    pub(crate) fn plans(agents: &[(&str, &str, u32)], installed: &[&str]) -> Plans {
        let names: Vec<String> = installed.iter().map(|a| a.to_string()).collect();
        Plans {
            default_agent: "claude".into(),
            agents: agents.iter().map(|(a, l, u)| plan(a, l, *u)).collect(),
            installed: ["hp", "devbox"]
                .map(|m| (m.to_string(), names.clone()))
                .into(),
        }
    }

    #[test]
    fn the_agent_with_the_most_room_takes_over() {
        let mut run = queued("Implement my tickets");
        let full = ("claude", "Claude", 93);
        let instead = |run: &Run, agents: &[(&str, &str, u32)], installed: &[&str]| {
            let plans = plans(agents, installed);
            plans.instead(run, 90).map(|a| a.agent.clone())
        };
        let (codex, gemini) = (("codex", "Codex", 60), ("gemini", "Gemini", 20));
        let both = ["claude", "codex", "gemini"];
        let reviews = [full, codex, gemini];
        assert_eq!(
            instead(&run, &reviews, &both).as_deref(),
            Some("codex"),
            "Gemini cannot be kept from editing in the review"
        );
        for step in &mut run.definition.as_mut().unwrap().steps {
            if let StepKind::Agent { read_only, .. } = &mut step.kind {
                *read_only = false;
            }
        }
        assert_eq!(instead(&run, &reviews, &both).as_deref(), Some("gemini"));
        assert_eq!(
            instead(&run, &reviews, &["claude", "codex"]).as_deref(),
            Some("codex"),
            "Gemini is not installed"
        );
        assert_eq!(instead(&run, &reviews, &["claude"]), None);
        assert_eq!(instead(&run, &[full, ("codex", "Codex", 90)], &both), None);
        let mut unknown = plans(&[full, codex], &both);
        unknown.agents[1].windows.clear();
        assert_eq!(unknown.instead(&run, 90), None, "nothing is known about it");
        let mut limited = run.clone();
        limited.tokens.limit = Some(5000);
        assert_eq!(
            instead(&limited, &reviews, &both),
            None,
            "neither says what it used"
        );
        name(&mut run, "claude");
        assert_eq!(
            instead(&run, &reviews, &both),
            None,
            "the step names its agent"
        );
    }

    #[test]
    fn another_agent_has_to_be_on_every_machine_of_the_run() {
        let mut run = queued("Implement my tickets");
        let plans = plans(
            &[("claude", "Claude", 93), ("codex", "Codex", 10)],
            &["codex"],
        );
        let both = ["hp".to_string(), "devbox".to_string()];
        assert_eq!(plans.to_ask(&[&run], 90), BTreeSet::from(both));
        assert!(plans.instead(&run, 90).is_some());
        for step in &mut run.definition.as_mut().unwrap().steps {
            if let (true, StepKind::Agent { machine, .. }) = (step.id == "qa", &mut step.kind) {
                *machine = MachineChoice::Name("mini".into());
            }
        }
        let asked = ["hp".to_string(), "mini".to_string()];
        assert_eq!(plans.to_ask(&[&run], 90), BTreeSet::from(asked));
        assert!(plans.instead(&run, 90).is_none());
        assert!(plans.to_ask(&[&run], 95).is_empty(), "no plan holds it");
        name(&mut run, "claude");
        assert!(plans.to_ask(&[&run], 90).is_empty());
    }
}
