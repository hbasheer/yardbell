use super::{Entry, Who};
use crate::agent_mode::Mode;
use crate::config::Config;

pub fn taken(machine: &str, session: &str, by_message: bool) -> Entry {
    let text = match by_message {
        true => format!("Took over {session} by sending it a message"),
        false => format!("Took over {session}"),
    };
    Entry::by(Who::You, "mode.taken", text).session(machine, session)
}

pub fn taken_work(title: &str) -> Entry {
    Entry::by(Who::You, "mode.taken", format!("Took over {title}"))
}

pub fn handed(machine: &str, session: &str, line: &str) -> Entry {
    let text = match line {
        "" => format!("Handed {session} to the AI"),
        line => format!("Handed {session} to the AI: {line}"),
    };
    Entry::by(Who::You, "mode.handed", text).session(machine, session)
}

pub fn paused() -> Entry {
    Entry::by(Who::You, "mode.paused", "Paused the AI")
}

pub fn resumed() -> Entry {
    Entry::by(Who::You, "mode.resumed", "Resumed the AI")
}

fn word(mode: Mode) -> &'static str {
    match mode {
        Mode::Human => "Human",
        Mode::Ai => "AI",
    }
}

fn set(text: String) -> Entry {
    Entry::by(Who::You, "mode.set", text)
}

pub(crate) fn project_name(cfg: &Config, id: &str) -> String {
    cfg.projects.get(id).map_or_else(
        || id.to_string(),
        |a| match a.name.as_str() {
            "" => a
                .path
                .rsplit('/')
                .find(|p| !p.is_empty())
                .unwrap_or(&a.path)
                .to_string(),
            name => name.to_string(),
        },
    )
}

pub fn levels_changed(old: &Config, new: &Config) -> Vec<Entry> {
    let (was, now) = (&old.agent_mode, &new.agent_mode);
    let mut lines = Vec::new();
    if was.everywhere != now.everywhere {
        lines.push(set(format!("Set everywhere to {}", word(now.everywhere))));
    }
    let machines: std::collections::BTreeSet<&String> =
        was.machines.keys().chain(now.machines.keys()).collect();
    for m in machines {
        match (was.machines.get(m), now.machines.get(m)) {
            (a, b) if a == b => {}
            (_, Some(mode)) => lines.push(set(format!("Set {m} to {}", word(*mode)))),
            (_, None) => lines.push(set(format!("Set {m} to as everywhere"))),
        }
    }
    for a in &new.projects.added {
        let id = crate::projects::id_of(&a.machine, &a.path);
        let before = old.projects.get(&id).and_then(|b| b.mode);
        if before == a.mode {
            continue;
        }
        let name = project_name(new, &id);
        lines.push(set(match a.mode {
            Some(mode) => format!("Set {name} to {}", word(mode)),
            None => format!("Set {name} to as its machine"),
        }));
    }
    if was.linear_to != now.linear_to {
        lines.push(set(match &now.linear_to {
            Some(id) => format!("Linear tickets go to {}", project_name(new, id)),
            None => "Linear tickets go to no project".to_string(),
        }));
    }
    if was.takes != now.takes {
        let filter = &now.takes.filter;
        let only: Vec<String> = [
            ("team", &filter.teams),
            ("project", &filter.projects),
            ("label", &filter.labels),
        ]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(word, names)| format!("the {word} {}", names.join(", ")))
        .collect();
        let only = match only.is_empty() {
            true => String::new(),
            false => format!(", only with {}", only.join(" and ")),
        };
        lines.push(set(format!(
            "The AI takes Linear tickets in {}{only}, {} at once",
            now.takes.states.join(", "),
            now.takes.at_once
        )));
    }
    lines
}
