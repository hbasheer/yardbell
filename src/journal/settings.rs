use super::Entry;
use crate::config::Config;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

// Yardbell's own credentials, each with a line of its own where it changes.
const OWN: [&str; 3] = ["passcode_hash", "cookie_key", "mcp_token"];

const AREAS: [(&str, &str); 16] = [
    ("dispatch", "Dispatch"),
    ("triggers", "triggers"),
    ("worktree_setup", "worktree setup"),
    ("agents", "agents"),
    ("session_mcp_servers", "MCP servers"),
    ("phone", "notifications"),
    ("health_checks", "health checks"),
    ("activity_log", "activity log"),
    ("machines", "machines"),
    ("pipelines", "pipelines"),
    ("pull_requests", "pull requests"),
    ("linear", "Linear tickets"),
    ("connectors", "connectors"),
    ("voice", "voice"),
    ("projects", "projects"),
    ("mesh", "mesh VPN"),
];

fn area_of(key: &str) -> &str {
    match key {
        "default_agent" => "agents",
        "mcp_servers" => "session_mcp_servers",
        "phone_notifications" => "phone",
        "listen_ip" => "mesh",
        key => key,
    }
}

fn section(cfg: &Config, key: &str) -> Value {
    let whole = || serde_json::to_value(cfg).unwrap_or_default()[key].clone();
    let value = match key {
        "dispatch" => serde_json::to_value(&cfg.dispatch),
        "phone_notifications" => serde_json::to_value(&cfg.phone_notifications),
        "health_checks" => serde_json::to_value(&cfg.health_checks),
        "activity_log" => serde_json::to_value(&cfg.activity_log),
        "voice" => serde_json::to_value(&cfg.voice),
        "pull_requests" => serde_json::to_value(&cfg.pull_requests),
        "pipelines" => serde_json::to_value(&cfg.pipelines),
        "linear" => serde_json::to_value(&cfg.linear),
        "deploy_steps" => serde_json::to_value(&cfg.deploy_steps),
        _ => return whole(),
    };
    value.unwrap_or_default()
}

// One entry for each area that changed, with the names of what changed in it and never a value:
// a header, a token or a command can be in any of them.
pub fn changed(old: &Config, new: &Config) -> Vec<Entry> {
    let keys = |cfg: &Config| -> BTreeSet<String> {
        let all = serde_json::to_value(cfg).unwrap_or_default();
        let all = all.as_object().cloned().unwrap_or_default();
        all.into_iter().map(|(key, _)| key).collect()
    };
    let mut areas: Vec<(String, Vec<String>)> = Vec::new();
    for key in keys(old).union(&keys(new)) {
        // Each has lines of its own: journal::mode::levels_changed and Settings::set_ai_rules.
        if key == "agent_mode" || key == crate::ai::rules::AREA {
            continue;
        }
        let (a, b) = (section(old, key), section(new, key));
        if OWN.contains(&key.as_str())
            || a == b
            || (key == "projects" && unmoded(&a) == unmoded(&b))
        {
            continue;
        }
        let area = area_of(key).to_string();
        let names = names(key, &a, &b);
        match areas.iter_mut().find(|(known, _)| *known == area) {
            Some((_, all)) => all.extend(names),
            None => areas.push((area, names)),
        }
    }
    areas
        .into_iter()
        .map(|(area, names)| {
            let word = AREAS
                .iter()
                .find(|(key, _)| *key == area)
                .map_or_else(|| area.replace('_', " "), |(_, word)| word.to_string());
            let names = match names.is_empty() {
                true => String::new(),
                false => format!(": {}", names.join(", ")),
            };
            note(&area, &format!("Changed the settings of {word}{names}"))
        })
        .collect()
}

// A change of mode has a line of its own (journal::mode::levels_changed).
fn unmoded(projects: &Value) -> Value {
    let mut projects = projects.clone();
    for a in projects["added"].as_array_mut().into_iter().flatten() {
        if let Some(a) = a.as_object_mut() {
            a.remove("mode");
        }
    }
    projects
}

pub fn note(area: &str, text: &str) -> Entry {
    Entry::acted("settings.changed", text).area(area)
}

fn names(key: &str, old: &Value, new: &Value) -> Vec<String> {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            keys.into_iter()
                .filter(|k| a.get(*k) != b.get(*k))
                .map(|k| k.replace('_', " "))
                .collect()
        }
        (Value::Array(_), _) | (_, Value::Array(_)) => items(old, new),
        _ if key == "default_agent" => vec!["default agent".into()],
        _ => Vec::new(),
    }
}

fn items(old: &Value, new: &Value) -> Vec<String> {
    let by_name = |list: &Value| -> Map<String, Value> {
        let items = list.as_array().into_iter().flatten();
        items
            .filter_map(|item| {
                let name = ["name", "id", "folder", "host"]
                    .iter()
                    .find_map(|k| item[*k].as_str())?;
                Some((name.to_string(), item.clone()))
            })
            .collect()
    };
    let (a, b) = (by_name(old), by_name(new));
    let all: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    all.into_iter()
        .filter_map(|name| match (a.get(name), b.get(name)) {
            (None, _) => Some(format!("{name} (new)")),
            (_, None) => Some(format!("{name} (removed)")),
            (a, b) if a != b => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg() -> Config {
        serde_json::from_value(json!({
            "machines": [{ "name": "hp", "local": true, "root": "/r" }],
            "passcode_hash": "old",
        }))
        .unwrap()
    }

    fn texts(old: &Config, new: &Config) -> Vec<(String, String)> {
        let entries = changed(old, new);
        assert!(entries.iter().all(|e| e.what == "settings.changed"));
        entries.into_iter().map(|e| (e.area, e.text)).collect()
    }

    #[test]
    fn a_change_names_its_area_and_its_fields() {
        let old = cfg();
        let mut new = cfg();
        new.pull_requests.auto_merge_low = true;
        new.poll_seconds = old.poll_seconds + 1;
        assert_eq!(
            texts(&old, &new),
            [
                (
                    "poll_seconds".to_string(),
                    "Changed the settings of poll seconds".to_string()
                ),
                (
                    "pull_requests".to_string(),
                    "Changed the settings of pull requests: auto merge low".to_string()
                ),
            ]
        );
        assert!(texts(&old, &cfg()).is_empty());
    }

    #[test]
    fn the_first_change_of_linear_tickets_names_its_field_too() {
        let mut new = cfg();
        new.linear.move_tickets = true;
        let text = "Changed the settings of Linear tickets: move tickets";
        assert_eq!(
            texts(&cfg(), &new),
            [("linear".to_string(), text.to_string())]
        );
    }

    #[test]
    fn a_deploy_steps_settings_change_names_its_switch() {
        let mut new = cfg();
        new.deploy_steps.suggest = false;
        let text = "Changed the settings of deploy steps: suggest";
        assert_eq!(
            texts(&cfg(), &new),
            [("deploy_steps".to_string(), text.to_string())]
        );

        let mut new = cfg();
        new.phone_notifications.deploy_steps = false;
        let text = "Changed the settings of notifications: deploy steps";
        assert_eq!(
            texts(&cfg(), &new),
            [("phone".to_string(), text.to_string())]
        );
    }

    #[test]
    fn how_long_the_log_is_kept_is_a_setting_of_the_activity_log() {
        let mut new = cfg();
        new.activity_log.keep_months = Some(6);
        let text = "Changed the settings of activity log: keep months";
        assert_eq!(
            texts(&cfg(), &new),
            [("activity_log".to_string(), text.to_string())]
        );
    }

    #[test]
    fn a_list_names_what_is_new_gone_and_changed() {
        let server = |name: &str, url: &str| json!({ "name": name, "url": url });
        let with = |servers: Vec<Value>| -> Config {
            let mut cfg = cfg();
            cfg.mcp_servers = serde_json::from_value(json!(servers)).unwrap();
            cfg
        };
        let old = with(vec![server("a", "https://a"), server("b", "https://b")]);
        let new = with(vec![
            server("a", "https://a?key=hunter2"),
            server("c", "https://c"),
        ]);
        let told = texts(&old, &new);
        assert_eq!(
            told,
            [(
                "session_mcp_servers".to_string(),
                "Changed the settings of MCP servers: a, b (removed), c (new)".to_string()
            )]
        );
    }

    #[test]
    fn yardbells_own_credentials_are_left_to_their_own_lines() {
        let mut new = cfg();
        new.passcode_hash = Some("new".into());
        new.cookie_key = Some("key".into());
        new.mcp_token = Some("token".into());
        assert!(texts(&cfg(), &new).is_empty());
    }
}
