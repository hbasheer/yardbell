use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

pub const REFUSED: &str = "The emergency stop is on. Resume it first.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stopped {
    pub since: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

pub struct Stop {
    path: PathBuf,
    noun: &'static str,
    on: Mutex<Option<Stopped>>,
}

impl Stop {
    pub fn load(path: PathBuf) -> Stop {
        Stop::load_as(path, "the emergency stop")
    }

    pub fn load_as(path: PathBuf, noun: &'static str) -> Stop {
        let on = match std::fs::read(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // A stop nobody can read stays on: resuming is one click, an agent left running is not.
            read => Some(
                read.map_err(|e| e.to_string())
                    .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
                    .unwrap_or_else(|e| Stopped {
                        since: String::new(),
                        why: format!(
                            "The file of {noun}, {}, could not be read: {e}",
                            path.display()
                        ),
                    }),
            ),
        };
        Stop {
            path,
            noun,
            on: Mutex::new(on),
        }
    }

    pub fn now(&self) -> Option<Stopped> {
        self.on.lock().expect("stop lock").clone()
    }

    pub fn is_on(&self) -> bool {
        self.now().is_some()
    }

    pub fn set(&self, why: &str, at: DateTime<Local>) -> Result<Stopped, String> {
        let mut on = self.on.lock().expect("stop lock");
        let stopped = on.clone().unwrap_or_else(|| Stopped {
            since: at.to_rfc3339(),
            why: why.trim().to_string(),
        });
        let bytes = serde_json::to_vec_pretty(&stopped).map_err(|e| e.to_string())?;
        crate::dispatch::write_private(&self.path, &bytes)
            .map_err(|e| format!("cannot save {}: {e}", self.noun))?;
        *on = Some(stopped.clone());
        Ok(stopped)
    }

    pub fn clear(&self) -> Result<(), String> {
        let mut on = self.on.lock().expect("stop lock");
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("cannot resume: {e}"));
            }
            _ => {}
        }
        *on = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: u32) -> DateTime<Local> {
        use chrono::TimeZone;
        Local.with_ymd_and_hms(2026, 12, 19, 10, minute, 0).unwrap()
    }

    #[test]
    fn off_without_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::load(dir.path().join("stop.json"));
        assert!(!stop.is_on());
        assert_eq!(stop.now(), None);
    }

    #[test]
    fn set_survives_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop.json");
        let set = Stop::load(path.clone())
            .set("tests went wild", at(5))
            .unwrap();
        assert_eq!(set.why, "tests went wild");
        assert_eq!(set.since, at(5).to_rfc3339());
        assert_eq!(Stop::load(path).now(), Some(set));
    }

    #[test]
    fn setting_again_keeps_the_first_time() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::load(dir.path().join("stop.json"));
        stop.set("", at(5)).unwrap();
        let again = stop.set("", at(9)).unwrap();
        assert_eq!(again.since, at(5).to_rfc3339());
    }

    #[test]
    fn clear_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop.json");
        let stop = Stop::load(path.clone());
        stop.set("", at(5)).unwrap();
        stop.clear().unwrap();
        assert!(!stop.is_on());
        assert!(!path.exists());
        assert!(!Stop::load(path).is_on());
        stop.clear().unwrap();
    }

    #[test]
    fn the_pause_file_names_itself() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ai_pause.json");
        std::fs::write(&path, "{ not json").unwrap();
        let on = Stop::load_as(path, "the AI pause").now().unwrap();
        assert!(on.why.contains("the AI pause"), "{}", on.why);
        std::fs::write(dir.path().join("a-file"), "").unwrap();
        let stop = Stop::load_as(dir.path().join("a-file/ai_pause.json"), "the AI pause");
        let err = stop.set("", at(5)).unwrap_err();
        assert!(err.starts_with("cannot save the AI pause"), "{err}");
    }

    #[test]
    fn an_unreadable_file_counts_as_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stop.json");
        std::fs::write(&path, "{ not json").unwrap();
        let stop = Stop::load(path);
        let on = stop.now().expect("a broken stop file keeps the stop on");
        assert!(on.why.contains("could not be read"), "{}", on.why);
    }
}
