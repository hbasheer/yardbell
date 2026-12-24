use super::pulls::named;
use super::{Entry, PullNote, Who};
use crate::deploy_steps::{Key, List, Origin, Status, Step};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Kept,
    Dropped,
    Undone,
    Ticked,
    Unticked,
    Edited,
    Deleted,
    Restored,
}

fn pull_of(list: &List) -> Option<&str> {
    match &list.key {
        Key::Pull { url } => Some(url),
        _ => None,
    }
}

fn ticket_of(list: &List) -> &str {
    match (&list.key, list.work.ticket.as_str()) {
        (Key::Ticket { id }, "") => id,
        (_, ticket) => ticket,
    }
}

fn branch_of(list: &List) -> &str {
    match (&list.key, list.work.branch.as_str()) {
        (Key::Session { branch, .. }, "") => branch,
        (_, branch) => branch,
    }
}

fn place(list: &List) -> String {
    let pull = pull_of(list).and_then(PullNote::at).map(|p| named(&p));
    let words = [ticket_of(list), branch_of(list)];
    let word = words
        .into_iter()
        .find(|w| !w.is_empty())
        .map(str::to_string);
    pull.or(word).unwrap_or_else(|| "this change".into())
}

fn of_list(entry: Entry, list: &List) -> Entry {
    let entry = entry.ticket(ticket_of(list)).branch(branch_of(list));
    match pull_of(list) {
        Some(url) => entry.pull_at(url),
        None => entry,
    }
}

// The step's words are an agent's or the person's, so they go outside Yardbell's own sentence.
pub fn step(change: Change, list: &List, step: &Step) -> Entry {
    let (what, text) = match change {
        Change::Added if step.status == Status::Suggested => {
            ("deploy_step.added", "Suggested a deploy step")
        }
        Change::Added => ("deploy_step.added", "Added a deploy step"),
        Change::Kept => ("deploy_step.kept", "Kept a suggested deploy step"),
        Change::Dropped => ("deploy_step.dropped", "Dropped a deploy step"),
        Change::Undone => ("deploy_step.undone", "Brought back a dropped deploy step"),
        Change::Ticked => ("deploy_step.ticked", "Ticked a deploy step as done"),
        Change::Unticked => ("deploy_step.unticked", "Unticked a deploy step"),
        Change::Edited => ("deploy_step.edited", "Changed a deploy step"),
        Change::Deleted => ("deploy_step.deleted", "Deleted a deploy step"),
        Change::Restored => ("deploy_step.restored", "Brought back a deleted deploy step"),
    };
    let entry = of_list(Entry::acted(what, text).outside(step.text.clone()), list);
    match &step.from {
        Origin::Session { machine, name } => entry.session(machine, name),
        _ => entry,
    }
}

pub fn edited(list: &List, was: &str, now: &Step) -> Entry {
    let entry = step(Change::Edited, list, now);
    match was == now.text {
        true => entry,
        false => entry.outside(format!("{} (was: {was})", now.text)),
    }
}

pub fn due(list: &List) -> Entry {
    let text = format!("Deploy steps are due for {}", place(list));
    of_list(Entry::by(Who::Yardbell, "deploy_steps.due", text), list)
}

pub fn restored(list: &List) -> Entry {
    let text = format!("Deploy steps are back for {}", place(list));
    of_list(
        Entry::by(Who::Yardbell, "deploy_steps.restored", text),
        list,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deploy_steps::{When, Work};
    use crate::journal::read::Kind;

    fn list(key: Key) -> List {
        List {
            id: "l1".into(),
            key,
            work: Work {
                ticket: "ENG-12".into(),
                title: "Take payments".into(),
                repo: "acme/app".into(),
                branch: "eng-12-payments".into(),
                on_default: false,
            },
            session_ended: String::new(),
            merged: String::new(),
            closed: String::new(),
            alerted: String::new(),
            live_alerted: String::new(),
            changed: String::new(),
            steps: Vec::new(),
            deleted: Vec::new(),
        }
    }

    fn pull() -> Key {
        Key::Pull {
            url: "https://github.com/acme/app/pull/1".into(),
        }
    }

    fn step(status: Status, from: Origin) -> Step {
        Step {
            id: "s1".into(),
            text: "add PAYMENTS_WEBHOOK_SECRET to production".into(),
            command: String::new(),
            when: When::Before,
            acts_on: "env:PAYMENTS_WEBHOOK_SECRET".into(),
            from,
            status,
            was: None,
            kept: false,
            unlisted: false,
            masked: false,
            head: String::new(),
            added: String::new(),
            changed: String::new(),
            ticked: String::new(),
            said_as: Vec::new(),
            edited: false,
        }
    }

    #[test]
    fn each_change_of_a_step_has_its_line() {
        let agent = Origin::Session {
            machine: "m1".into(),
            name: "a".into(),
        };
        let open = step(Status::Open, agent.clone());
        let cases = [
            (Change::Added, "deploy_step.added", "Added a deploy step"),
            (
                Change::Kept,
                "deploy_step.kept",
                "Kept a suggested deploy step",
            ),
            (
                Change::Dropped,
                "deploy_step.dropped",
                "Dropped a deploy step",
            ),
            (
                Change::Undone,
                "deploy_step.undone",
                "Brought back a dropped deploy step",
            ),
            (
                Change::Ticked,
                "deploy_step.ticked",
                "Ticked a deploy step as done",
            ),
            (
                Change::Unticked,
                "deploy_step.unticked",
                "Unticked a deploy step",
            ),
            (
                Change::Edited,
                "deploy_step.edited",
                "Changed a deploy step",
            ),
            (
                Change::Deleted,
                "deploy_step.deleted",
                "Deleted a deploy step",
            ),
            (
                Change::Restored,
                "deploy_step.restored",
                "Brought back a deleted deploy step",
            ),
        ];
        for (change, what, text) in cases {
            let e = super::step(change, &list(pull()), &open);
            assert_eq!((e.what.as_str(), e.text.as_str()), (what, text));
            assert_eq!(e.outside, "add PAYMENTS_WEBHOOK_SECRET to production");
            assert_eq!(e.ticket, "ENG-12");
            assert_eq!(e.branch, "eng-12-payments");
            assert_eq!((e.machine.as_str(), e.session.as_str()), ("m1", "a"));
            let pull = e.pull.as_ref().expect("the pull request");
            assert_eq!((pull.number, pull.repo.as_str()), (1, "acme/app"));
            assert!(Kind::Decisions.holds(&e), "{what}");
        }
        let suggested = step(
            Status::Suggested,
            Origin::Commit {
                sha: "4f1c2d9".into(),
            },
        );
        let session = Key::Session {
            machine: "m1".into(),
            path: "/r/app".into(),
            branch: "eng-12-payments".into(),
        };
        let e = super::step(Change::Added, &list(session), &suggested);
        assert_eq!(e.text, "Suggested a deploy step");
        assert_eq!((e.session.as_str(), e.pull), ("", None));
    }

    #[test]
    fn an_edit_says_what_the_step_was() {
        let open = step(Status::Open, Origin::You);
        let e = edited(&list(pull()), "add the webhook secret", &open);
        assert_eq!(
            (e.what.as_str(), e.text.as_str()),
            ("deploy_step.edited", "Changed a deploy step")
        );
        assert_eq!(
            e.outside,
            "add PAYMENTS_WEBHOOK_SECRET to production (was: add the webhook secret)"
        );
        let e = edited(&list(pull()), &open.text, &open);
        assert_eq!(e.outside, "add PAYMENTS_WEBHOOK_SECRET to production");
    }

    #[test]
    fn deploy_steps_say_when_they_come_due_and_come_back() {
        let merge_request = Key::Pull {
            url: "https://git.example.com/team/app/-/merge_requests/7".into(),
        };
        let e = due(&list(merge_request.clone()));
        assert_eq!(e.what, "deploy_steps.due");
        assert_eq!(
            e.text,
            "Deploy steps are due for merge request !7 in team/app"
        );
        assert_eq!(e.who, Who::Yardbell);
        assert_eq!(e.pull.as_ref().map(|p| p.number), Some(7));
        assert!(Kind::Decisions.holds(&e));
        let e = restored(&list(merge_request));
        assert_eq!(e.what, "deploy_steps.restored");
        assert_eq!(
            e.text,
            "Deploy steps are back for merge request !7 in team/app"
        );
        assert_eq!(e.who, Who::Yardbell);

        let ticket = list(Key::Ticket {
            id: "ENG-12".into(),
        });
        assert_eq!(due(&ticket).text, "Deploy steps are due for ENG-12");
        let mut branch = list(Key::Session {
            machine: "m1".into(),
            path: "/r/app".into(),
            branch: "main".into(),
        });
        branch.work = Work::default();
        assert_eq!(due(&branch).text, "Deploy steps are due for main");
        assert_eq!(due(&branch).branch, "main");
    }
}
