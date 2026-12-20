use super::definition::StepKind;
use super::prompts;
use super::record::{Run, RunState, Seen};
use crate::snapshot::Activity;
use crate::state::StateView;
use crate::turns::Turn;
use chrono::{DateTime, Local};

// A session may take this long to show up after it was started, or to print its result after it
// goes quiet.
const GRACE_MINUTES: i64 = 2;
// An agent can end its turn to wait for a command it left running. A command that never ends,
// such as a development server, must not hold the step for longer than this.
const PAUSE_MINUTES: i64 = 20;

// What a quiet session gave, what its agent itself reported, and since when it is quiet.
#[derive(Debug, Clone, Default)]
pub struct Heard {
    pub text: Option<String>,
    pub turn: Option<Turn>,
    pub quiet: Option<DateTime<Local>>,
}

fn began(run: &Run) -> Option<DateTime<Local>> {
    let since = DateTime::parse_from_rfc3339(&run.step_since).ok()?;
    Some(since.with_timezone(&Local))
}

// What the poll shows about a run's current step, if anything new.
pub fn seen(run: &Run, view: &StateView, heard: &Heard, now: DateTime<Local>) -> Option<Seen> {
    if run.state == RunState::Queued {
        let machine = run.slot.as_deref()?;
        return view
            .machines
            .iter()
            .any(|m| m.name == machine && !m.up && !m.is_unread())
            .then_some(Seen::Offline);
    }
    if run.state != RunState::Running {
        return None;
    }
    if !matches!(run.def().step(&run.step)?.kind, StepKind::Agent { .. }) {
        return None;
    }
    let st = run.steps.get(&run.step).filter(|s| !s.session.is_empty())?;
    let screen = heard.text.clone().unwrap_or_default();
    let step = run.step.clone();
    let activity = view
        .sessions
        .iter()
        .find(|s| s.tmux.as_deref() == Some(st.session.as_str()))
        .map(|s| s.activity);
    match activity {
        Some(Activity::Active) => return None,
        Some(Activity::Blocked) => return Some(Seen::Waiting { step, screen }),
        Some(Activity::Idle) | None => {}
    }
    if let Some(result) = prompts::outcome(&screen, &prompts::marker(run, &step)) {
        return Some(Seen::Ended { step, result });
    }
    let passed = |minutes: i64, since: Option<DateTime<Local>>| {
        since.is_some_and(|s| (now - s).num_minutes() >= minutes)
    };
    let quiet = began(run).max(heard.quiet);
    let gave_up = match &heard.turn {
        _ if activity.is_none() => passed(GRACE_MINUTES, quiet),
        _ if !st.typed => true,
        Some(turn) if turn.paused() => passed(PAUSE_MINUTES, quiet),
        // It said itself that its turn ended. Only a turn from before the task is ruled out.
        Some(_) => passed(GRACE_MINUTES, began(run)),
        None => passed(GRACE_MINUTES, quiet),
    };
    gave_up.then_some(Seen::NoResult { step, screen })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::definition::Outcome;
    use crate::pipeline::engine::tests::{at, run_of};
    use crate::pipeline::record::RunState;
    use crate::snapshot::Activity;
    use crate::state::{MachineView, SessionView};

    fn view(sessions: &[(&str, Activity)], up: bool) -> StateView {
        StateView {
            agents: vec![],
            default_agent: "claude".into(),
            machines: vec![MachineView {
                name: "hp".into(),
                up,
                reason: (!up).then(|| "ssh timeout".to_string()),
                last_seen: None,
                local: false,
                health: None,
                accounts: Vec::new(),
                mesh_on: None,
            }],
            folders: vec![],
            sessions: sessions
                .iter()
                .map(|(name, activity)| SessionView {
                    merge_asked: None,
                    driver: None,
                    cwd: String::new(),
                    pull_why: None,
                    id: name.to_string(),
                    machine: "hp".into(),
                    agent: "claude".into(),
                    pid: 1,
                    folder: "app".into(),
                    ticket: "-".into(),
                    branch: "com-1".into(),
                    activity: *activity,
                    attachable: true,
                    tmux: Some(name.to_string()),
                    stale: false,
                    ports: vec![],
                    pull: None,
                    path: "/r/app".into(),
                    worktree: true,
                    setup: None,
                    stopped: None,
                    review: None,
                    resets: None,
                })
                .collect(),
            ended: vec![],
            host_terminal: crate::config::HostTerminal::None,
            mesh: None,
            server: None,
            proposals: 0,
            waiting: 0,
            runs_waiting: 0,
            reviews_waiting: 0,
        }
    }

    const RESULT: &str =
        "YARDBELL RESULT\nstep: implement-1-r1\nstatus: pass\nsummary: Fixed the redirect.\n- 12 passed\nEND RESULT\n";

    fn seen(run: &Run, view: &StateView, text: Option<&str>, now: DateTime<Local>) -> Option<Seen> {
        let heard = Heard {
            text: text.map(String::from),
            ..Heard::default()
        };
        super::seen(run, view, &heard, now)
    }

    fn said(text: &str, running: &[&str]) -> Heard {
        Heard {
            text: Some(text.into()),
            turn: Some(Turn {
                text: text.into(),
                running: running.iter().map(|r| r.to_string()).collect(),
                resumes: false,
            }),
            quiet: None,
        }
    }

    fn idle() -> StateView {
        view(&[("hp-app-com-1", Activity::Idle)], true)
    }

    #[test]
    fn a_pause_is_not_the_end_until_it_lasts_too_long() {
        let run = running("implement");
        let asked = Some(Seen::NoResult {
            step: "implement".into(),
            screen: "Waiting for the tests.".into(),
        });
        let paused = Heard {
            quiet: Some(at(10)),
            ..said("Waiting for the tests.", &["cargo test"])
        };
        assert_eq!(super::seen(&run, &idle(), &paused, at(29)), None);
        assert_eq!(super::seen(&run, &idle(), &paused, at(30)), asked);
        let mut wakes = said("Back at nine.", &[]);
        wakes.turn.as_mut().unwrap().resumes = true;
        assert_eq!(super::seen(&run, &idle(), &wakes, at(19)), None);
    }

    #[test]
    fn a_turn_that_ended_without_a_result_is_not_waited_for() {
        let ended = Heard {
            quiet: Some(at(45)),
            ..said("All done.", &[])
        };
        assert_eq!(
            super::seen(&running("implement"), &idle(), &ended, at(45)),
            Some(Seen::NoResult {
                step: "implement".into(),
                screen: "All done.".into(),
            })
        );
    }

    #[test]
    fn a_turn_from_before_the_task_was_typed_does_not_end_the_step() {
        let before = said("The step before this one.", &[]);
        assert_eq!(
            super::seen(&running("implement"), &idle(), &before, at(1)),
            None
        );
    }

    #[test]
    fn without_a_signal_two_minutes_count_from_when_it_went_quiet() {
        let run = running("implement");
        let quiet = Heard {
            quiet: Some(at(40)),
            ..Heard::default()
        };
        for view in [idle(), view(&[], true)] {
            assert_eq!(super::seen(&run, &view, &quiet, at(41)), None);
            assert!(matches!(
                super::seen(&run, &view, &quiet, at(42)),
                Some(Seen::NoResult { .. })
            ));
        }
    }

    #[test]
    fn a_result_counts_after_its_session_is_gone() {
        assert!(matches!(
            seen(&running("implement"), &view(&[], true), Some(RESULT), at(1)),
            Some(Seen::Ended { .. })
        ));
    }

    #[test]
    fn a_task_that_was_never_typed_is_due_as_soon_as_the_session_is_idle() {
        let mut run = running("fix");
        run.state_of("fix").typed = false;
        let busy = view(&[("hp-app-com-1", Activity::Active)], true);
        assert_eq!(seen(&run, &busy, None, at(0)), None);
        assert!(matches!(
            super::seen(&run, &idle(), &said("Tests run.", &["npm run dev"]), at(0)),
            Some(Seen::NoResult { .. })
        ));
    }

    fn running(step: &str) -> Run {
        let mut run = run_of("Implement my tickets");
        run.step = step.into();
        run.state = RunState::Running;
        run.step_since = at(0).to_rfc3339();
        run.state_of("implement").session = "hp-app-com-1".into();
        run.state_of(step).session = "hp-app-com-1".into();
        run.state_of(step).runs = 1;
        run.state_of(step).typed = true;
        run
    }

    #[test]
    fn an_idle_agent_with_a_result() {
        let run = running("implement");
        let v = view(&[("hp-app-com-1", Activity::Idle)], true);
        match seen(&run, &v, Some(RESULT), at(1)) {
            Some(Seen::Ended { step, result }) => {
                assert_eq!(
                    (step.as_str(), result.outcome, result.report.as_str()),
                    ("implement", Outcome::Pass, "Fixed the redirect.")
                );
                assert_eq!(result.details, vec!["12 passed"]);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            seen(
                &run,
                &view(&[("hp-app-com-1", Activity::Active)], true),
                Some(RESULT),
                at(1)
            ),
            None
        );
    }

    #[test]
    fn a_screen_showing_the_task_gives_nothing() {
        let run = running("implement");
        let v = view(&[("hp-app-com-1", Activity::Idle)], true);
        let task = "Implement it.\n\nYARDBELL RESULT\nstatus: pass, fail, or needs you\nEND RESULT";
        assert_eq!(seen(&run, &v, Some(task), at(1)), None);
        assert!(matches!(
            seen(&run, &v, Some(task), at(3)),
            Some(Seen::NoResult { .. })
        ));
    }

    #[test]
    fn a_shared_sessions_earlier_result_is_not_this_steps() {
        let run = running("fix");
        let v = view(&[("hp-app-com-1", Activity::Idle)], true);
        assert_eq!(seen(&run, &v, Some(RESULT), at(1)), None);
        let fixed = RESULT.replace("implement-1-r1", "fix-1-r1");
        assert!(matches!(
            seen(&run, &v, Some(&fixed), at(1)),
            Some(Seen::Ended { .. })
        ));
    }

    #[test]
    fn a_step_run_again_needs_its_new_result() {
        let mut run = running("fix");
        run.state_of("fix").runs = 2;
        let v = view(&[("hp-app-com-1", Activity::Idle)], true);
        let first = RESULT.replace("implement-1-r1", "fix-1-r1");
        assert_eq!(seen(&run, &v, Some(&first), at(1)), None);
        let second = RESULT.replace("implement-1-r1", "fix-2-r1");
        assert!(matches!(
            seen(&run, &v, Some(&second), at(1)),
            Some(Seen::Ended { .. })
        ));
    }

    #[test]
    fn the_same_words_twice_still_end_the_step() {
        let mut run = running("fix");
        run.state_of("implement").report = "Fixed the redirect.".into();
        let v = view(&[("hp-app-com-1", Activity::Idle)], true);
        let same = RESULT.replace("implement-1-r1", "fix-1-r1");
        assert!(matches!(
            seen(&run, &v, Some(&same), at(1)),
            Some(Seen::Ended { .. })
        ));
    }

    #[test]
    fn a_blocked_session_is_waiting() {
        let run = running("implement");
        let v = view(&[("hp-app-com-1", Activity::Blocked)], true);
        assert_eq!(
            seen(&run, &v, Some("Allow?"), at(1)),
            Some(Seen::Waiting {
                step: "implement".into(),
                screen: "Allow?".into()
            })
        );
    }

    #[test]
    fn a_missing_session_waits_two_minutes() {
        let run = running("implement");
        assert_eq!(seen(&run, &view(&[], true), None, at(1)), None);
        assert!(matches!(
            seen(&run, &view(&[], true), None, at(3)),
            Some(Seen::NoResult { .. })
        ));
    }

    #[test]
    fn an_offline_machine() {
        let mut run = run_of("Implement my tickets");
        run.state = RunState::Queued;
        run.slot = Some("hp".into());
        assert_eq!(
            seen(&run, &view(&[], false), None, at(1)),
            Some(Seen::Offline)
        );
        assert_eq!(seen(&run, &view(&[], true), None, at(1)), None);
        let mut after_a_restart = view(&[], false);
        after_a_restart.machines[0].reason = None;
        assert_eq!(seen(&run, &after_a_restart, None, at(1)), None);
    }
}
