use super::record::{Run, RunState, Sections, StepState, WaitKind};
use crate::pulls::PullView;
use chrono::DateTime;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub step: String,
    pub text: String,
}

// What a person reads to decide on a run: what its steps said for them, and its pull request.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Card {
    // The decision is still theirs: a step waits for it, or the pull request is not settled.
    pub open: bool,
    // Some step said what to check, which can also be that there is nothing.
    pub says_check: bool,
    pub check: Vec<Item>,
    pub changes: Vec<Item>,
    pub tested: Vec<Item>,
    pub left: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullView>,
}

// A step that started again has not said anything yet, whatever its last try said.
fn over(st: &StepState) -> bool {
    let at = |stamp: &str| DateTime::parse_from_rfc3339(stamp).ok();
    at(&st.ended).is_some_and(|ended| at(&st.started).is_none_or(|started| ended >= started))
}

fn gather(said: &[(&str, &Sections)], of: fn(&Sections) -> Vec<&String>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for (step, sections) in said {
        for text in of(sections) {
            if !text.is_empty() && out.iter().all(|i| i.text != *text) {
                out.push(Item {
                    step: step.to_string(),
                    text: text.clone(),
                });
            }
        }
    }
    out
}

pub fn card(run: &Run, pull: Option<&PullView>) -> Option<Card> {
    let waiting = run.waiting.as_ref().map(|w| &w.kind);
    let asks = run.state == RunState::Waiting && waiting == Some(&WaitKind::WaitStep);
    if !asks && run.state != RunState::Done {
        return None;
    }
    let steps = run.def().steps.iter();
    let said: Vec<(&str, &Sections)> = steps
        .filter_map(|s| Some((s.name.as_str(), run.steps.get(&s.id)?)))
        .filter(|(_, st)| over(st))
        .map(|(name, st)| (name, &st.sections))
        .collect();
    let settled = !asks && pull.is_some_and(|p| p.state != "open");
    let card = Card {
        open: asks || pull.is_some_and(|p| p.state == "open"),
        says_check: said.iter().any(|(_, s)| s.check.is_some()),
        check: match settled {
            true => Vec::new(),
            false => gather(&said, |s| s.check.iter().flatten().collect()),
        },
        changes: gather(&said, |s| vec![&s.changes]),
        tested: gather(&said, |s| vec![&s.tested]),
        left: gather(&said, |s| s.left.iter().collect()),
        pull: pull.cloned(),
    };
    let lists = [&card.check, &card.changes, &card.tested, &card.left];
    let says = lists.iter().any(|l| !l.is_empty());
    (card.open || says).then_some(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::engine::tests::run_of;
    use crate::pipeline::record::{PullRef, Waiting};
    use serde_json::json;

    fn says(run: &mut Run, step: &str, sections: Sections) {
        let st = run.state_of(step);
        st.runs = 1;
        st.started = "2026-12-19T10:00:00+01:00".into();
        st.ended = "2026-12-19T10:20:00+01:00".into();
        st.sections = sections;
    }

    fn check(items: &[&str]) -> Sections {
        Sections {
            check: Some(items.iter().map(|i| i.to_string()).collect()),
            ..Sections::default()
        }
    }

    fn waits(kind: WaitKind) -> Run {
        let mut run = run_of("Implement my tickets");
        run.state = RunState::Waiting;
        run.waiting = Some(Waiting {
            kind,
            step: "look".into(),
            reason: "Look waits for you to continue".into(),
            screen: String::new(),
            tool_hash: String::new(),
        });
        run
    }

    fn done() -> Run {
        let mut run = run_of("Implement my tickets");
        run.state = RunState::Done;
        run.pull = Some(PullRef {
            url: "https://github.com/acme/app/pull/7".into(),
            number: 7,
        });
        run
    }

    fn pull(state: &str) -> PullView {
        serde_json::from_value(json!({
            "forge": "github", "number": 7, "url": "https://github.com/acme/app/pull/7",
            "title": "Fix the login", "state": state, "draft": false, "review": "none", "ci": "failing",
        }))
        .unwrap()
    }

    fn told(items: &[Item]) -> Vec<(&str, &str)> {
        items
            .iter()
            .map(|i| (i.step.as_str(), i.text.as_str()))
            .collect()
    }

    #[test]
    fn the_card_gathers_what_every_step_says_under_its_steps_name() {
        let mut run = waits(WaitKind::WaitStep);
        says(&mut run, "qa", check(&["Open the orders page"]));
        says(
            &mut run,
            "implement",
            Sections {
                changes: "People land on the page they came from.".into(),
                check: Some(vec!["The redirect list".into()]),
                tested: "48 specs passed".into(),
                left: vec!["The phone app".into()],
                followups: vec![],
                ..Sections::default()
            },
        );
        let card = card(&run, None).unwrap();
        assert!(card.open && card.says_check);
        assert_eq!(
            told(&card.check),
            [
                ("Implement", "The redirect list"),
                ("QA", "Open the orders page")
            ],
            "in the order of the pipeline"
        );
        assert_eq!(
            told(&card.changes),
            [("Implement", "People land on the page they came from.")]
        );
        assert_eq!(told(&card.tested), [("Implement", "48 specs passed")]);
        assert_eq!(told(&card.left), [("Implement", "The phone app")]);
    }

    #[test]
    fn nothing_to_check_is_not_the_same_as_not_saying_it() {
        let mut run = waits(WaitKind::WaitStep);
        let silent = card(&run, None).expect("an approval always has its card");
        assert!(!silent.says_check && silent.check.is_empty());
        says(&mut run, "implement", check(&[]));
        let nothing = card(&run, None).unwrap();
        assert!(nothing.says_check && nothing.check.is_empty());
    }

    #[test]
    fn what_a_step_said_before_it_started_again_does_not_count() {
        let mut run = waits(WaitKind::WaitStep);
        says(&mut run, "implement", check(&["The redirect list"]));
        run.state_of("implement").started = "2026-12-19T11:00:00+01:00".into();
        let card = card(&run, None).unwrap();
        assert!(!card.says_check && card.check.is_empty());
    }

    #[test]
    fn the_same_thing_to_check_shows_once() {
        let mut run = waits(WaitKind::WaitStep);
        says(&mut run, "implement", check(&["The redirect list"]));
        says(&mut run, "qa", check(&["The redirect list"]));
        assert_eq!(
            told(&card(&run, None).unwrap().check),
            [("Implement", "The redirect list")]
        );
    }

    #[test]
    fn the_card_carries_the_runs_pull_request() {
        let mut run = done();
        run.state = RunState::Waiting;
        run.waiting = waits(WaitKind::WaitStep).waiting;
        let shown = card(&run, Some(&pull("open"))).unwrap().pull.unwrap();
        assert_eq!(
            (shown.number, shown.ci),
            (7, crate::pulls::Ci::Failing),
            "with its CI"
        );
    }

    #[test]
    fn a_run_that_waits_for_something_else_or_still_runs_has_no_card() {
        for kind in [WaitKind::Push, WaitKind::NeedsYou, WaitKind::Stopped] {
            let mut run = waits(kind);
            says(&mut run, "implement", check(&["The redirect list"]));
            assert_eq!(card(&run, Some(&pull("open"))), None, "{kind:?}");
        }
        for state in [RunState::Running, RunState::Queued, RunState::Dropped] {
            let mut run = done();
            run.state = state;
            says(&mut run, "implement", check(&["The redirect list"]));
            assert_eq!(card(&run, Some(&pull("open"))), None, "{state:?}");
        }
    }

    #[test]
    fn a_finished_run_asks_for_a_look_until_its_pull_request_is_settled() {
        let mut run = done();
        assert_eq!(card(&run, None), None, "nothing to show");
        assert!(card(&run, Some(&pull("open"))).unwrap().open);
        let mut said = check(&["The redirect list"]);
        said.changes = "People land on the page they came from.".into();
        says(&mut run, "implement", said);

        let unknown = card(&run, None).unwrap();
        assert!(!unknown.open);
        assert_eq!(unknown.check.len(), 1, "it may still be open");
        let merged = card(&run, Some(&pull("merged"))).unwrap();
        assert!(!merged.open && merged.check.is_empty());
        assert_eq!(merged.changes.len(), 1);
    }
}
