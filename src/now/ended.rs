use super::{card, Card, Kind};
use crate::config::EndedOnNow;
use crate::pipeline::definition::{Definition, Outcome, StepKind};
use crate::pipeline::record::{Run, RunState};
use crate::pulls::PullView;
use chrono::{DateTime, Duration, Local};
use serde::Serialize;
use std::collections::HashMap;

const KEEP_DAYS: i64 = 7;
const LINES: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EndedRun {
    pub pipeline: String,
    pub run: String,
    pub outcome: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub step: String,
    pub tokens: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pull_url: String,
}

pub struct Ended {
    pub now: DateTime<Local>,
    pub default: EndedOnNow,
    // What each pipeline chose for itself as it is saved now, which may differ from its run's copy.
    pub chosen: HashMap<String, EndedOnNow>,
    pub pulls: HashMap<String, PullView>,
    // What the forge said last of pull requests no session is on: open, merged or closed.
    pub fates: HashMap<String, String>,
}

impl Default for Ended {
    fn default() -> Self {
        Ended {
            now: Local::now(),
            default: EndedOnNow::Report,
            chosen: HashMap::new(),
            pulls: HashMap::new(),
            fates: HashMap::new(),
        }
    }
}

fn wanted(run: &Run, def: Option<&Definition>, e: &Ended) -> bool {
    let mode = e.chosen.get(&run.pipeline).copied();
    let mode = mode.or(def.and_then(|d| d.ended_on_now));
    match mode.unwrap_or(e.default) {
        EndedOnNow::Every => true,
        EndedOnNow::None => false,
        EndedOnNow::Report => {
            def.is_some_and(|d| d.steps.iter().any(|s| matches!(s.kind, StepKind::Report)))
        }
    }
}

fn first_lines(report: &str) -> String {
    let lines = report.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.take(LINES).collect::<Vec<_>>().join("\n")
}

// A run that ended before Yardbell kept the time has no card, so an update does not bring back a
// week of old runs at once.
pub fn of_ended(run: &Run, e: &Ended) -> Option<Card> {
    let done = run.state == RunState::Done;
    if !done && run.state != RunState::Dropped {
        return None;
    }
    let ended = DateTime::parse_from_rfc3339(&run.ended).ok()?;
    if e.now.fixed_offset() - ended > Duration::days(KEEP_DAYS) {
        return None;
    }
    let def = run.definition.as_ref();
    if !wanted(run, def, e) {
        return None;
    }
    let url = run.pull_url().cloned().unwrap_or_default();
    let view = e.pulls.get(&url);
    let fate = view.map(|p| &p.state).or(e.fates.get(&url));
    if fate.is_some_and(|f| f == "merged" || f == "closed") {
        return None;
    }
    let last = run.history.last();
    let failed = done && last.is_some_and(|h| h.outcome == Some(Outcome::Fail));
    let (outcome, step) = match (done, failed) {
        (false, _) => ("dropped", String::new()),
        (true, true) => {
            let id = last.map(|h| h.step.as_str()).unwrap_or_default();
            let name = def.and_then(|d| d.step(id)).map(|s| s.name.clone());
            ("failed", name.unwrap_or_else(|| id.to_string()))
        }
        (true, false) => ("done", String::new()),
    };
    let said = first_lines(&run.report);
    if outcome == "done" && said.is_empty() && url.is_empty() {
        return None;
    }
    let label = match run.subject.label() {
        label if label.is_empty() => run.pipeline_name.clone(),
        label => label,
    };
    let title = match outcome {
        "failed" => format!("{label}: failed at {step}"),
        word => format!("{label}: {word}"),
    };
    Some(Card {
        since: run.ended.clone(),
        machine: run.place.machine.clone(),
        conversation: run.conversation.clone(),
        about: run.id.clone(),
        pull: view.cloned(),
        ended: Some(EndedRun {
            pipeline: run.pipeline.clone(),
            run: run.id.clone(),
            outcome,
            step,
            tokens: run.tokens.used(),
            pull_url: url,
        }),
        ..card(
            Kind::Ended,
            &run.id,
            format!("{outcome}:{}", run.ended),
            title,
            said,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::engine::tests::run_of;
    use crate::pipeline::record::{Entry, PullRef};

    const ENDED: &str = "2026-12-20T10:00:00+03:00";

    fn at(days: i64) -> DateTime<Local> {
        let ended = DateTime::parse_from_rfc3339(ENDED).unwrap();
        (ended + Duration::days(days)).with_timezone(&Local)
    }

    fn facts() -> Ended {
        Ended {
            now: at(1),
            ..Ended::default()
        }
    }

    fn ended(state: RunState) -> Run {
        let mut run = run_of("Implement my tickets");
        run.state = state;
        run.ended = ENDED.into();
        run.report = "Fixed the redirect.\n\nThe login page now keeps the next link.\nTests added.\nOne more line.".into();
        run
    }

    fn failed_at(step: &str) -> Run {
        let mut run = ended(RunState::Done);
        run.history.push(Entry {
            step: step.into(),
            outcome: Some(Outcome::Fail),
            at: ENDED.into(),
            note: String::new(),
            paused: false,
        });
        run
    }

    fn pulled(mut run: Run) -> Run {
        run.pull = Some(PullRef {
            url: "https://github.com/acme/app/pull/7".into(),
            number: 7,
        });
        run
    }

    #[test]
    fn a_run_that_ended_says_how_and_shows_its_report() {
        let card = of_ended(&ended(RunState::Done), &facts()).unwrap();
        assert_eq!(card.kind, Kind::Ended);
        assert_eq!(card.id, "ended:r1");
        assert!(card.can_hide);
        assert!(card.title.ends_with(": done"), "{}", card.title);
        assert_eq!(
            card.text,
            "Fixed the redirect.\nThe login page now keeps the next link.\nTests added."
        );
        assert_eq!(card.state, format!("done:{ENDED}"));
        assert_eq!(card.since, ENDED);
        let about = card.ended.unwrap();
        assert_eq!((about.run.as_str(), about.outcome), ("r1", "done"));

        let dropped = of_ended(&ended(RunState::Dropped), &facts()).unwrap();
        assert!(dropped.title.ends_with(": dropped"), "{}", dropped.title);
        let step = run_of("Implement my tickets").def().steps[0].clone();
        let failed = of_ended(&failed_at(&step.id), &facts()).unwrap();
        assert!(
            failed
                .title
                .ends_with(&format!(": failed at {}", step.name)),
            "{}",
            failed.title
        );
        assert_eq!(failed.ended.unwrap().outcome, "failed");
    }

    #[test]
    fn a_run_still_going_or_ended_long_ago_has_none() {
        for state in [RunState::Queued, RunState::Running, RunState::Waiting] {
            assert_eq!(of_ended(&ended(state), &facts()), None, "{state:?}");
        }
        let week = Ended {
            now: at(8),
            ..Ended::default()
        };
        assert_eq!(of_ended(&ended(RunState::Done), &week), None);
        let mut before = ended(RunState::Done);
        before.ended = String::new();
        assert_eq!(
            of_ended(&before, &facts()),
            None,
            "ended before the time was kept"
        );
    }

    #[test]
    fn the_setting_and_a_pipelines_own_choice_decide() {
        let mut quiet = ended(RunState::Done);
        let def = quiet.definition.as_mut().unwrap();
        def.steps.retain(|s| !matches!(s.kind, StepKind::Report));
        assert_eq!(of_ended(&quiet, &facts()), None, "no Report to me step");
        let every = Ended {
            default: EndedOnNow::Every,
            ..facts()
        };
        assert!(of_ended(&quiet, &every).is_some());
        let none = Ended {
            default: EndedOnNow::None,
            ..facts()
        };
        assert_eq!(of_ended(&ended(RunState::Done), &none), None);

        let mut own = quiet.clone();
        own.definition.as_mut().unwrap().ended_on_now = Some(EndedOnNow::Every);
        assert!(
            of_ended(&own, &facts()).is_some(),
            "the run's copy chose every"
        );
        let chosen = Ended {
            chosen: HashMap::from([(own.pipeline.clone(), EndedOnNow::None)]),
            ..facts()
        };
        assert_eq!(of_ended(&own, &chosen), None, "the saved pipeline wins");
    }

    #[test]
    fn a_settled_pull_request_takes_the_card_away() {
        let run = pulled(ended(RunState::Done));
        let url = run.pull_url().unwrap().clone();
        let card = of_ended(&run, &facts()).unwrap();
        assert_eq!(card.ended.unwrap().pull_url, url);
        for fate in ["merged", "closed"] {
            let settled = Ended {
                fates: HashMap::from([(url.clone(), fate.to_string())]),
                ..facts()
            };
            assert_eq!(of_ended(&run, &settled), None, "{fate}");
        }
        let open = Ended {
            fates: HashMap::from([(url.clone(), "open".to_string())]),
            ..facts()
        };
        assert!(of_ended(&run, &open).is_some());
    }

    #[test]
    fn a_done_run_with_nothing_to_say_and_no_pull_request_has_none() {
        let every = Ended {
            default: EndedOnNow::Every,
            ..facts()
        };
        let mut silent = ended(RunState::Done);
        silent.report = String::new();
        assert_eq!(of_ended(&silent, &every), None);
        assert!(of_ended(&pulled(silent.clone()), &every).is_some());
        let mut dropped = silent;
        dropped.state = RunState::Dropped;
        assert!(of_ended(&dropped, &every).is_some(), "how it ended is news");
    }
}
