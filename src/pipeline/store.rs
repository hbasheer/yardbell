use super::definition::Definition;
use super::record::{Entry, Run, RunState, Subject};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct Store {
    file: PathBuf,
    runs: Mutex<BTreeMap<String, Run>>,
}

impl Store {
    pub fn load(file: PathBuf) -> Store {
        let runs = match std::fs::read(&file).map(|b| serde_json::from_slice(&b)) {
            Ok(Ok(runs)) => runs,
            Ok(Err(e)) => {
                // The next save would write over it, and with it every run's history.
                let kept = file.with_extension(format!(
                    "json.unreadable-{}",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                ));
                tracing::error!(error = %e, kept = %kept.display(), "the pipeline runs file could not be read; it was kept and Yardbell starts with no runs");
                if let Err(e) = std::fs::rename(&file, &kept) {
                    tracing::error!(error = %e, "could not keep the unreadable runs file");
                }
                BTreeMap::new()
            }
            Err(_) => BTreeMap::new(),
        };
        Store {
            file,
            runs: Mutex::new(runs),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Run>> {
        self.runs.lock().expect("runs lock")
    }

    pub fn all(&self) -> Vec<Run> {
        self.lock().values().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<Run> {
        self.lock().get(id).cloned()
    }

    pub fn put(&self, run: Run) {
        let changed = self.lock().insert(run.id.clone(), run.clone()).as_ref() != Some(&run);
        if changed {
            self.save();
        }
    }

    // Reads, changes and writes one run under the lock, so two changes never overwrite each other.
    pub fn update<T>(&self, id: &str, change: impl FnOnce(&mut Run) -> T) -> Option<T> {
        let (out, changed) = {
            let mut runs = self.lock();
            let run = runs.get_mut(id)?;
            let before = run.clone();
            let out = change(run);
            (out, *run != before)
        };
        if changed {
            self.save();
        }
        Some(out)
    }

    // Keeps the newest finished runs of each pipeline; active runs always stay.
    pub fn prune(&self, keep: usize) {
        let removed = {
            let mut runs = self.lock();
            let mut finished: Vec<(String, String, String)> = runs
                .values()
                .filter(|r| !r.state.active())
                .map(|r| (r.pipeline.clone(), r.started.clone(), r.id.clone()))
                .collect();
            finished.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            let mut count: std::collections::HashMap<String, usize> = Default::default();
            let mut gone = 0;
            for (pipeline, _, id) in finished {
                let n = count.entry(pipeline).or_default();
                *n += 1;
                if *n > keep {
                    runs.remove(&id);
                    gone += 1;
                }
            }
            gone
        };
        if removed > 0 {
            self.save();
        }
    }

    pub fn remove(&self, id: &str) -> bool {
        let removed = self.lock().remove(id).is_some();
        if removed {
            self.save();
        }
        removed
    }

    pub fn remove_pipeline(&self, pipeline: &str) {
        self.lock().retain(|_, r| r.pipeline != pipeline);
        self.save();
    }

    pub fn running(&self, key: &str) -> Option<Run> {
        if key == "none" {
            return None;
        }
        self.lock()
            .values()
            .filter(|r| r.key == key && r.state.active())
            .min_by(|a, b| a.started.cmp(&b.started))
            .cloned()
    }

    pub fn add(
        &self,
        def: &Definition,
        subject: Subject,
        started_by: &str,
        now: &str,
    ) -> Result<Run, String> {
        self.insert(def, subject, started_by, now, false)
    }

    // Checked under the same lock as the insert, so a trigger and the AI that see one ticket at
    // the same moment start one run between them.
    pub fn add_alone(
        &self,
        def: &Definition,
        subject: Subject,
        started_by: &str,
        now: &str,
    ) -> Result<Run, String> {
        self.insert(def, subject, started_by, now, true)
    }

    fn insert(
        &self,
        def: &Definition,
        subject: Subject,
        started_by: &str,
        now: &str,
        alone: bool,
    ) -> Result<Run, String> {
        let key = subject.key();
        // Only a ticket is one run across pipelines; each review pipeline on a merge request runs.
        let anywhere = alone && key.starts_with("ticket:");
        let mut runs = self.lock();
        let busy = runs
            .values()
            .filter(|r| r.key == key && r.state.active() && key != "none")
            .filter(|r| anywhere || r.pipeline == def.id)
            .min_by(|a, b| a.started.cmp(&b.started));
        if let Some(other) = busy {
            let name = if other.pipeline == def.id {
                &def.name
            } else {
                &other.pipeline_name
            };
            return Err(format!("{} is already in a run of {name}", subject.label()));
        }
        let run = Run {
            id: crate::dispatch::new_conversation_id(),
            pipeline: def.id.clone(),
            pipeline_name: def.name.clone(),
            version: def.version,
            definition: Some(def.clone()),
            subject,
            key,
            started_by: started_by.to_string(),
            started: now.to_string(),
            state: RunState::Queued,
            step_since: now.to_string(),
            history: vec![Entry {
                step: String::new(),
                outcome: None,
                at: now.to_string(),
                note: format!("started by {started_by}"),
                ..Default::default()
            }],
            ..Run::default()
        };
        runs.insert(run.id.clone(), run.clone());
        drop(runs);
        self.save();
        Ok(run)
    }

    fn save(&self) {
        let runs = self.lock();
        let bytes = serde_json::to_vec_pretty(&*runs).unwrap_or_default();
        let tmp = self.file.with_extension("tmp");
        let written = self
            .file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&tmp, bytes))
            .and_then(|_| std::fs::rename(&tmp, &self.file));
        drop(runs);
        if let Err(e) = written {
            tracing::warn!(error = %e, "could not save {}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::definition::tests::cfg;
    use crate::pipeline::library::Library;
    use crate::pipeline::record::{PrRef, RunState, Subject, TicketRef};

    fn ticket(id: &str) -> Subject {
        Subject {
            ticket: Some(TicketRef {
                source: String::new(),
                item_id: format!("u-{id}"),
                id: id.into(),
                title: "Fix the webhook dedup".into(),
                url: format!("https://linear.app/acme/issue/{id}"),
                ..Default::default()
            }),
            pr: None,
        }
    }

    fn mr() -> Subject {
        Subject {
            pr: Some(PrRef {
                url: "https://git.commslayer.com/commslayer/app/-/merge_requests/87".into(),
                number: 87,
                branch: "com-1234-webhook-dedup".into(),
                host: "git.commslayer.com".into(),
                project: "commslayer/app".into(),
                forge: "gitlab".into(),
            }),
            ..ticket("COM-1234")
        }
    }

    const NOW: &str = "2026-10-29T09:40:00+03:00";

    fn setup() -> (Store, Library, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::load(dir.path().join("pipelines"));
        lib.copy_template("Implement my tickets", &cfg()).unwrap();
        lib.copy_template("Review my merge requests", &cfg())
            .unwrap();
        (Store::load(dir.path().join("runs.json")), lib, dir)
    }

    #[test]
    fn subject_keys_and_labels() {
        assert_eq!(ticket("COM-1").key(), "ticket:COM-1");
        assert_eq!(ticket("COM-1").label(), "COM-1 Fix the webhook dedup");
        assert_eq!(
            mr().key(),
            "pr:https://git.commslayer.com/commslayer/app/-/merge_requests/87"
        );
        assert_eq!(mr().label(), "!87 COM-1234 Fix the webhook dedup");
        assert_eq!(Subject::default().key(), "none");
    }

    #[test]
    fn runs_survive_a_reload() {
        let (store, lib, dir) = setup();
        let def = lib.get("implement-my-tickets").unwrap();
        let run = store.add(&def, ticket("COM-1"), "you", NOW).unwrap();
        assert_eq!(run.state, RunState::Queued);
        assert_eq!(run.pipeline, "implement-my-tickets");
        assert_eq!(run.pipeline_name, "Implement my tickets");
        let mut changed = store.get(&run.id).unwrap();
        changed.step = "implement".into();
        store.put(changed);
        let again = Store::load(dir.path().join("runs.json"));
        assert_eq!(again.get(&run.id).unwrap().step, "implement");
    }

    #[test]
    fn an_item_in_a_run_of_this_pipeline_is_refused() {
        let (store, lib, _dir) = setup();
        let review = lib.get("review-my-merge-requests").unwrap();
        let implement = lib.get("implement-my-tickets").unwrap();
        let first = store.add(&review, mr(), "trigger", NOW).unwrap();
        let err = store.add(&review, mr(), "trigger", NOW).unwrap_err();
        assert_eq!(
            err,
            "!87 COM-1234 Fix the webhook dedup is already in a run of Review my merge requests"
        );
        store.add(&implement, mr(), "you", NOW).unwrap();
        let mut done = store.get(&first.id).unwrap();
        done.state = RunState::Done;
        store.put(done);
        store.add(&review, mr(), "trigger", NOW).unwrap();
    }

    #[test]
    fn a_ticket_in_a_run_runs_nowhere_else_when_started_alone() {
        let (store, lib, _dir) = setup();
        let implement = lib.get("implement-my-tickets").unwrap();
        let review = lib.get("review-my-merge-requests").unwrap();
        store.add(&implement, ticket("COM-1"), "you", NOW).unwrap();
        assert_eq!(
            store.running("ticket:COM-1").unwrap().pipeline,
            "implement-my-tickets"
        );
        assert!(store.running("ticket:COM-2").is_none());
        assert_eq!(
            store
                .add_alone(&review, ticket("COM-1"), "a trigger", NOW)
                .unwrap_err(),
            "COM-1 Fix the webhook dedup is already in a run of Implement my tickets"
        );
        assert!(store
            .add_alone(&review, ticket("COM-2"), "a trigger", NOW)
            .is_ok());
        assert!(
            store.add(&review, ticket("COM-1"), "you", NOW).is_ok(),
            "the person may still start it twice"
        );
    }

    #[test]
    fn a_merge_request_may_run_in_two_pipelines_when_started_alone() {
        let (store, lib, _dir) = setup();
        let implement = lib.get("implement-my-tickets").unwrap();
        let review = lib.get("review-my-merge-requests").unwrap();
        store.add_alone(&review, mr(), "a trigger", NOW).unwrap();
        assert!(
            store.add_alone(&implement, mr(), "a trigger", NOW).is_ok(),
            "one ticket, one run is about tickets; each review pipeline reviews the merge request"
        );
        assert!(store.add_alone(&review, mr(), "a trigger", NOW).is_err());
    }

    #[test]
    fn a_run_keeps_its_version() {
        let (store, lib, _dir) = setup();
        let def = lib.get("implement-my-tickets").unwrap();
        let run = store.add(&def, ticket("COM-1"), "you", NOW).unwrap();
        let mut changed = def.clone();
        changed.steps.retain(|s| s.id != "fix-after-qa");
        if let Some(qa) = changed.steps.iter_mut().find(|s| s.id == "qa") {
            qa.next.fail = "fix".into();
        }
        let saved = lib.save(changed, &cfg()).unwrap();
        assert_eq!(saved.version, 2);
        let kept = store.get(&run.id).unwrap();
        assert_eq!(kept.version, 1);
        assert!(kept.def().step("fix-after-qa").is_some());
    }
}
