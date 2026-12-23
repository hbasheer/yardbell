use super::{pull_url, rules, DeploySteps, Error, Key, Origin, Said, Stated, Step, When, Work};
use crate::pipeline::record::{PrRef, Run};
use crate::state::SessionView;
use chrono::{DateTime, Local};
use regex::Regex;

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub key: Key,
    pub was: Option<Key>,
    pub work: Work,
    // A list named by its id takes the step even when its session ended, so the card it was
    // added from shows it.
    pub list: Option<String>,
}

fn ticket_of(ticket: &str) -> String {
    match ticket {
        "-" => String::new(),
        ticket => ticket.to_string(),
    }
}

pub fn session_key(s: &SessionView) -> Key {
    let path = match s.path.is_empty() {
        true => &s.cwd,
        false => &s.path,
    };
    Key::Session {
        machine: s.machine.clone(),
        path: path.clone(),
        branch: s.branch.clone(),
    }
}

pub fn pull_work(url: &str, title: &str, branch: &str, tickets: Option<&Regex>) -> Work {
    Work {
        ticket: ticket_of(&crate::snapshot::ticket(branch, tickets)),
        title: title.to_string(),
        repo: PrRef::parse(url).map(|pr| pr.project).unwrap_or_default(),
        branch: branch.to_string(),
        on_default: false,
    }
}

impl Place {
    // A merged pull request takes no more of the session's list: what is stated after the merge
    // is placed by the caller, which knows whether the branch moved on.
    pub fn of_session(s: &SessionView) -> Place {
        let Some(pull) = &s.pull else {
            return Place::own(s);
        };
        Place {
            key: pull_url(&pull.url),
            was: (pull.state != "merged").then(|| session_key(s)),
            work: Work {
                ticket: ticket_of(&s.ticket),
                ..pull_work(&pull.url, &pull.title, &s.branch, None)
            },
            list: None,
        }
    }

    pub(super) fn own(s: &SessionView) -> Place {
        let default_branch = matches!(s.branch.as_str(), "main" | "master");
        Place {
            key: session_key(s),
            was: None,
            work: Work {
                ticket: ticket_of(&s.ticket),
                title: String::new(),
                repo: s.folder.clone(),
                branch: s.branch.clone(),
                on_default: default_branch && s.pull.is_none(),
            },
            list: None,
        }
    }

    pub fn of_run(run: &Run) -> Place {
        let ticket = run.subject.ticket.clone().unwrap_or_default();
        let own = Key::Run { id: run.id.clone() };
        let pull = run.pull_url();
        let repo = pull
            .and_then(|url| PrRef::parse(url))
            .map_or_else(|| run.place.folder.clone(), |pr| pr.project);
        let work = Work {
            ticket: ticket.id,
            title: ticket.title,
            repo,
            branch: run.place.branch.clone(),
            on_default: false,
        };
        match pull {
            Some(url) => Place {
                key: pull_url(url),
                was: Some(own),
                work,
                list: None,
            },
            None => Place {
                key: own,
                was: None,
                work,
                list: None,
            },
        }
    }

    pub fn join(&self, store: &DeploySteps, now: DateTime<Local>) -> Result<(), Error> {
        if let Some(was) = &self.was {
            store.joined(was, &self.key, &self.work, now)?;
        }
        if matches!(self.key, Key::Pull { .. }) && !self.work.ticket.is_empty() {
            let ticket = Key::Ticket {
                id: self.work.ticket.clone(),
            };
            store.joined(&ticket, &self.key, &self.work, now)?;
        }
        Ok(())
    }

    pub fn add<'a>(
        &self,
        store: &DeploySteps,
        text: impl Into<Said<'a>>,
        when: Option<When>,
        from: &Origin,
        now: DateTime<Local>,
    ) -> Result<Step, Error> {
        match &self.list {
            Some(id) => store.add_to(id, text, when, from, now),
            None => store.add(&self.key, &self.work, text, when, from, now),
        }
    }
}

pub fn record(
    store: &DeploySteps,
    place: &Place,
    items: &[String],
    from: &Origin,
    now: DateTime<Local>,
) -> Result<Vec<Step>, Error> {
    let stated: Vec<Stated> = items.iter().map(|item| rules::stated_of(item)).collect();
    store.stated(&place.key, &place.work, &stated, from, now)
}

pub fn run_lists(run: &Run) -> Vec<(Origin, Vec<String>)> {
    let steps = run.definition.iter().flat_map(|d| &d.steps);
    steps
        .filter_map(|s| {
            let items = run.steps.get(&s.id)?.sections.deploy_steps.clone()?;
            let from = Origin::Run {
                id: run.id.clone(),
                step: s.id.clone(),
            };
            Some((from, items))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deploy_steps::Status;
    use crate::pipeline::engine::tests::run_of;
    use crate::pipeline::record::PullRef;
    use serde_json::json;

    const URL: &str = "https://github.com/acme/app/pull/7";

    fn view(branch: &str, ticket: &str, pull: Option<&str>) -> SessionView {
        let pull = pull.map(|state| {
            json!({
                "forge": "github", "number": 7, "url": URL, "title": "Take payments",
                "state": state, "draft": false, "review": "none", "ci": "passing",
            })
        });
        serde_json::from_value(json!({
            "id": "m1:9", "machine": "m1", "agent": "claude", "pid": 9, "folder": "app",
            "ticket": ticket, "branch": branch, "activity": "idle", "attachable": true,
            "tmux": "m1-app", "stale": false, "ports": [], "path": "/r/app", "pull": pull,
        }))
        .unwrap()
    }

    fn own(branch: &str) -> Key {
        Key::Session {
            machine: "m1".into(),
            path: "/r/app".into(),
            branch: branch.into(),
        }
    }

    fn pull_key() -> Key {
        Key::Pull { url: URL.into() }
    }

    #[test]
    fn a_session_or_run_is_its_own_key_until_its_pull_request_is_known() {
        let working = Place::of_session(&view("eng-12-payments", "ENG-12", None));
        assert_eq!(
            working,
            Place {
                key: own("eng-12-payments"),
                was: None,
                work: Work {
                    ticket: "ENG-12".into(),
                    title: String::new(),
                    repo: "app".into(),
                    branch: "eng-12-payments".into(),
                    on_default: false,
                },
                list: None,
            }
        );
        let on_main = Place::of_session(&view("main", "-", None));
        assert!(on_main.work.on_default && on_main.work.ticket.is_empty());

        let open = Place::of_session(&view("eng-12-payments", "ENG-12", Some("open")));
        assert_eq!(open.key, pull_key());
        assert_eq!(open.was, Some(own("eng-12-payments")));
        assert_eq!(
            (open.work.title.as_str(), open.work.repo.as_str()),
            ("Take payments", "acme/app")
        );
        assert!(!open.work.on_default);
        let merged = Place::of_session(&view("eng-12-payments", "ENG-12", Some("merged")));
        assert_eq!((merged.key, merged.was), (pull_key(), None));

        let mut run = run_of("Implement my tickets");
        run.place.branch = "com-1-fix-the-login".into();
        let alone = Place::of_run(&run);
        let run_key = Key::Run { id: "r1".into() };
        assert_eq!((&alone.key, &alone.was), (&run_key, &None));
        assert_eq!(
            (alone.work.ticket.as_str(), alone.work.title.as_str()),
            ("COM-1", "Fix the login")
        );
        assert_eq!(alone.work.branch, "com-1-fix-the-login");
        run.pull = Some(PullRef {
            url: URL.into(),
            number: 7,
        });
        let opened = Place::of_run(&run);
        assert_eq!((opened.key, opened.was), (pull_key(), Some(run_key)));
    }

    #[test]
    fn a_place_takes_the_steps_it_was_and_those_of_its_ticket() {
        let dir = tempfile::tempdir().unwrap();
        let store = DeploySteps::load(dir.path().join("deploy-steps.json"));
        let now = Local::now();
        let working = Place::of_session(&view("eng-12-payments", "ENG-12", None));
        let secret = "before: add PAYMENTS_WEBHOOK_SECRET to production".to_string();
        let said = Origin::Session {
            machine: "m1".into(),
            name: "m1-app".into(),
        };
        record(&store, &working, &[secret], &said, now).unwrap();
        let ticket = Key::Ticket {
            id: "ENG-12".into(),
        };
        store
            .add(
                &ticket,
                &Work::default(),
                "turn on new_checkout",
                None,
                &Origin::You,
                now,
            )
            .unwrap();
        let open = Place::of_session(&view("eng-12-payments", "ENG-12", Some("open")));
        open.join(&store, now).unwrap();
        let lists = store.lists();
        assert_eq!(lists.len(), 1, "{lists:?}");
        assert_eq!(lists[0].key, pull_key());
        let texts: Vec<&str> = lists[0].steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "add PAYMENTS_WEBHOOK_SECRET to production",
                "turn on new_checkout"
            ]
        );
        assert!(lists[0].steps.iter().all(|s| s.status == Status::Open));
        assert_eq!(lists[0].work.title, "Take payments");
    }
}
