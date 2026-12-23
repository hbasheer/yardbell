use crate::state::SessionView;
use chrono::{DateTime, Local};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

const NEW_MARK_GRACE: chrono::Duration = chrono::Duration::minutes(2);

pub struct Fenced {
    file: PathBuf,
    all: Mutex<BTreeMap<String, String>>,
}

fn key(machine: &str, name: &str) -> String {
    format!("{machine}:{name}")
}

impl Fenced {
    pub fn load(file: PathBuf) -> Fenced {
        let all = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Fenced {
            file,
            all: Mutex::new(all),
        }
    }

    pub fn has(&self, machine: &str, name: &str) -> bool {
        self.all
            .lock()
            .expect("fenced lock")
            .contains_key(&key(machine, name))
    }

    pub fn mark(&self, machine: &str, name: &str, at: DateTime<Local>) -> Result<(), String> {
        self.change(|all| {
            all.insert(key(machine, name), at.to_rfc3339());
            true
        })
    }

    // A mark goes with its session once a machine that answers no longer lists it. A mark made
    // in the last two minutes stays: the look may have read tmux before the session was made.
    pub fn observe(
        &self,
        sessions: &[SessionView],
        up: &[&str],
        at: DateTime<Local>,
    ) -> Result<(), String> {
        let fresh = |since: &str| {
            DateTime::parse_from_rfc3339(since)
                .is_ok_and(|since| at.signed_duration_since(since) < NEW_MARK_GRACE)
        };
        let listed = |machine: &str, name: &str| {
            sessions
                .iter()
                .any(|s| s.machine == machine && s.tmux.as_deref() == Some(name))
        };
        self.change(|all| {
            let before = all.len();
            all.retain(|key, since| {
                let Some((machine, name)) = key.split_once(':') else {
                    return false;
                };
                !up.contains(&machine) || listed(machine, name) || fresh(since)
            });
            all.len() != before
        })
    }

    fn change(
        &self,
        edit: impl FnOnce(&mut BTreeMap<String, String>) -> bool,
    ) -> Result<(), String> {
        let mut all = self.all.lock().expect("fenced lock");
        let mut next = all.clone();
        if !edit(&mut next) {
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        crate::dispatch::write_private(&self.file, &bytes).map_err(|e| {
            format!("cannot save which sessions started behind the merge fence: {e}")
        })?;
        *all = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_mode::tests::session;
    use chrono::TimeZone;

    fn at(minute: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 23, 10, minute, 0).unwrap()
    }

    #[test]
    fn a_mark_survives_a_reload_and_goes_with_its_session() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ai_fenced.json");
        let fenced = Fenced::load(file.clone());
        assert!(!fenced.has("hp", "hp-eng-1301"));
        fenced.mark("hp", "hp-eng-1301", at(0)).unwrap();
        assert!(fenced.has("hp", "hp-eng-1301"));
        assert!(!fenced.has("mini", "hp-eng-1301"));
        let fenced = Fenced::load(file.clone());
        assert!(fenced.has("hp", "hp-eng-1301"), "the mark is saved");
        fenced.observe(&[], &["hp"], at(1)).unwrap();
        assert!(
            fenced.has("hp", "hp-eng-1301"),
            "a new mark outlasts a look from before the launch"
        );
        let listed = [session("hp-eng-1301", "/r/slots/slot2")];
        fenced.observe(&listed, &["hp"], at(9)).unwrap();
        assert!(fenced.has("hp", "hp-eng-1301"));
        fenced.observe(&[], &[], at(9)).unwrap();
        assert!(
            fenced.has("hp", "hp-eng-1301"),
            "a machine away keeps its marks"
        );
        fenced.observe(&[], &["hp"], at(9)).unwrap();
        assert!(!fenced.has("hp", "hp-eng-1301"));
        assert!(!Fenced::load(file).has("hp", "hp-eng-1301"));
    }

    #[test]
    fn an_unreadable_file_has_no_marks() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ai_fenced.json");
        std::fs::write(&file, "not json").unwrap();
        assert!(!Fenced::load(file).has("hp", "hp-eng-1301"));
    }
}
