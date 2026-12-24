use super::ai_takes::{item_of, linear_key, work_id, work_of};
use super::worktrees_api::RemoveWorktree;
use super::AppState;
use crate::agent_mode::{mode_at, Driver, Mode};
use crate::ai::rules::{text_of, AiRules, Says, REMOVE, STOP};
use crate::ai::takes::{Mark, Source, Work};
use crate::config::Config;
use crate::dispatch::Step;
use crate::snapshot::Activity;
use crate::state::SessionView;
use crate::todos::By;
use crate::worktrees::cleanup::Inspection;
use serde_json::Value;
use std::fmt::Display;

pub(crate) const TOOLS: [&str; 2] = [STOP, REMOVE];

const ASK: &str = "ask the person with ask_person";
const LINEAR_DONE: &str = "completed";

pub(crate) enum Cleared {
    Now,
    Ask(String),
}

fn by(rule: &str, why: impl Display) -> String {
    format!("the AI rule \"{}\" refuses it: {why}", text_of(rule))
}

// The work this conversation follows, as the AI took it.
struct Took {
    work: Work,
    session: Option<String>,
    path: Option<String>,
    made: Option<String>,
    taken_over: bool,
}

fn took(app: &AppState, conversation: &str) -> Result<Took, String> {
    let ai = work_of(app, conversation)
        .ok_or("this conversation follows no work, so it started no session to clean up")?;
    match app.taken.marks().remove(&ai.key) {
        Some(Mark::Took {
            conversation: of,
            work,
            session,
            path,
            worktree_mark,
            taken_over,
            ..
        }) if of == conversation => Ok(Took {
            work: *work,
            session,
            path,
            made: worktree_mark,
            taken_over,
        }),
        _ => Err(format!(
            "{} has no session the AI started for it in this conversation",
            work_id(&ai.key)
        )),
    }
}

// The session the AI started for the work its conversation follows. Who typed in it last does not
// matter here unless the person said so: typing hands a session over for everything but its
// clean-up.
struct Own {
    work: Work,
    machine: String,
    name: String,
    path: String,
    made: Option<String>,
    taken_over: bool,
}

fn own(app: &AppState, conversation: &str) -> Result<Own, String> {
    let took = took(app, conversation)?;
    let Some((machine, name)) = took.session.as_deref().and_then(|s| s.split_once(':')) else {
        return Err(format!(
            "{} has no session the AI started for it in this conversation",
            took.work.id
        ));
    };
    // Before Yardbell kept the folder with the session, it also did not tag the AI's session
    // names, so such a name may now be a session the person started.
    let path = took.path.clone().ok_or_else(|| {
        format!("Yardbell did not keep where {name} works, so it cannot tell that it is still the AI's; {ASK}")
    })?;
    let own = Own {
        machine: machine.into(),
        name: name.into(),
        path,
        made: took.made,
        taken_over: took.taken_over,
        work: took.work,
    };
    if own.work.source == Source::Todo {
        let item = item_of(app, &own.work)?;
        let started = item.started.as_ref();
        let by_the_ai = started.is_some_and(|s| {
            s.by == By::Ai
                && s.machine.as_deref() == Some(own.machine.as_str())
                && s.session.as_deref() == Some(own.name.as_str())
        });
        if !by_the_ai {
            return Err(format!(
                "{} was started again since, not by the AI's session",
                own.work.id
            ));
        }
    }
    Ok(own)
}

async fn finished(app: &AppState, work: &Work) -> Result<(), String> {
    let id = &work.id;
    match work.source {
        Source::Todo => match item_of(app, work)?.open() {
            true => Err(format!(
                "{id} is not marked done yet; {ASK} if it is finished"
            )),
            false => Ok(()),
        },
        Source::Linear => {
            let cannot = |e: String| {
                format!("Linear could not be read ({e}), so Yardbell cannot tell that {id} is done")
            };
            let key = linear_key(app).map_err(cannot)?;
            let standing = app
                .pipelines
                .linear()
                .standing(&key, &work.item)
                .await
                .map_err(cannot)?
                .ok_or_else(|| cannot(format!("it does not show {id}")))?;
            match standing.state.kind == LINEAR_DONE {
                true => Ok(()),
                false => Err(format!(
                    "{id} is {} and not done in Linear; {ASK} if it is finished",
                    standing.state.name
                )),
            }
        }
    }
}

async fn work_finished(
    app: &AppState,
    conversation: &str,
    own: Option<&Own>,
) -> Result<(), String> {
    let work = match own {
        Some(own) => own.work.clone(),
        None => {
            took(app, conversation)
                .map_err(|e| {
                    by(
                        "finished",
                        format!("Yardbell cannot tell which work to look at: {e}"),
                    )
                })?
                .work
        }
    };
    finished(app, &work).await.map_err(|e| by("finished", e))
}

// Read again at the moment of the step, so a session that went back to work since the last look
// is seen.
async fn session(
    app: &AppState,
    cfg: &Config,
    machine: &str,
    name: &str,
) -> Result<Option<SessionView>, String> {
    app.check(machine).await;
    let view = app.state.view(cfg, app.ports.as_ref(), "");
    let up = view.machines.iter().any(|m| m.name == machine && m.up);
    if !up {
        return Err(format!(
            "{machine} is not reached now, so Yardbell cannot tell how {name} stands"
        ));
    }
    Ok(view
        .sessions
        .into_iter()
        .find(|s| s.machine == machine && s.tmux.as_deref() == Some(name)))
}

fn ai_place(cfg: &Config, machine: &str, path: &str) -> Result<(), String> {
    match mode_at(cfg, machine, Some(path)) {
        Mode::Ai => Ok(()),
        Mode::Human => Err("this is in a Human place".into()),
    }
}

fn yours(app: &AppState, machine: &str, name: &str, own: Option<&Own>) -> bool {
    let key = crate::agent_mode::key_for(machine, name, &app.pipelines.runs());
    own.is_some_and(|o| o.taken_over)
        || app.hands.get(&key).is_some_and(|h| h.driver == Driver::You)
}

async fn inspect(
    app: &AppState,
    cfg: &Config,
    machine: &str,
    path: &str,
) -> Result<Inspection, String> {
    let m = cfg
        .machine(machine)
        .ok_or_else(|| format!("{machine} is no longer a machine"))?;
    app.worktrees
        .inspect(m, path)
        .await
        .map_err(|e| format!("Yardbell cannot tell whether {path} has unsaved work ({e}); {ASK}"))
}

fn nothing_unsaved(ins: &Inspection) -> Result<(), String> {
    match ins.at_risk() {
        true => Err(by(
            "nothing_unsaved",
            format!(
                "{} has {}, so only the person decides what to keep; {ASK}",
                ins.path,
                ins.loss()
            ),
        )),
        false => Ok(()),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

fn cwd_of(app: &AppState, machine: &str, name: &str) -> Result<String, String> {
    app.state
        .snapshot(machine)
        .unwrap_or_default()
        .sessions
        .into_iter()
        .find(|s| s.tmux.as_deref() == Some(name) && !s.cwd.is_empty())
        .map(|s| s.cwd)
        .ok_or_else(|| {
            format!(
                "Yardbell cannot tell where {name} works, so not whether it is in a Human place"
            )
        })
}

async fn may_stop(
    app: &AppState,
    cfg: &Config,
    rules: &AiRules,
    conversation: &str,
    input: &Value,
) -> Result<(), String> {
    if !rules.stop_sessions {
        return Err(by("stop_sessions", "it is off"));
    }
    let machine = input["machine"].as_str().unwrap_or_default();
    let name = input["name"].as_str().unwrap_or_default();
    let own = match own(app, conversation) {
        Ok(own) if own.machine == machine && own.name == name => Some(own),
        Ok(own) if rules.own_only => {
            return Err(by(
                "own_only",
                format!(
                    "{name} is not the session the AI started for {}",
                    own.work.id
                ),
            ))
        }
        Err(e) if rules.own_only => return Err(by("own_only", e)),
        _ => None,
    };
    if rules.finished {
        work_finished(app, conversation, own.as_ref()).await?;
    }
    if !rules.after_typing && yours(app, machine, name, own.as_ref()) {
        return Err(by(
            "after_typing",
            format!("the person typed in {name} or took it over; {ASK}"),
        ));
    }
    let path = match &own {
        Some(own) => own.path.clone(),
        None => cwd_of(app, machine, name)?,
    };
    ai_place(cfg, machine, &path)?;
    if rules.nothing_unsaved {
        let ins = inspect(app, cfg, machine, &path)
            .await
            .map_err(|e| by("nothing_unsaved", e))?;
        nothing_unsaved(&ins)?;
    }
    if !rules.idle {
        return Ok(());
    }
    // Read last: the git check takes a while over ssh, and the person may type in the meantime.
    let s = session(app, cfg, machine, name)
        .await
        .map_err(|e| by("idle", e))?
        .ok_or_else(|| by("idle", format!("{name} is not running on {machine}")))?;
    if s.stale || s.activity != Activity::Idle {
        return Err(by(
            "idle",
            format!("{name} is not idle, so only the person may stop it; {ASK}"),
        ));
    }
    Ok(())
}

async fn may_remove(
    app: &AppState,
    cfg: &Config,
    rules: &AiRules,
    conversation: &str,
    input: &Value,
) -> Result<(), String> {
    if !rules.remove_worktrees {
        return Err(by("remove_worktrees", "it is off"));
    }
    let asked: RemoveWorktree = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let machine = input["machine"].as_str().unwrap_or_default();
    let m = cfg
        .machine(machine)
        .ok_or_else(|| format!("{machine} is no longer a machine"))?;
    let path = asked.at.resolve(app, m).map_err(|e| e.1)?;
    let not_its = |path: &str, own: &Own| {
        format!(
            "{path} is not the worktree of {}, the session the AI started for {}",
            own.name, own.work.id
        )
    };
    let own = match own(app, conversation) {
        Ok(own) if own.machine == machine && same(&path, &own.path) => Some(own),
        Ok(own) if rules.own_only => return Err(by("own_only", not_its(&path, &own))),
        Err(e) if rules.own_only => return Err(by("own_only", e)),
        _ => None,
    };
    let made = match (&own, rules.own_only) {
        (Some(own), true) => Some(own.made.as_deref().ok_or_else(|| {
            by(
                "own_only",
                format!(
                    "{} started in {path}, which was there before, so it is not the AI's to remove; {ASK}",
                    own.name
                ),
            )
        })?),
        _ => None,
    };
    if rules.finished {
        work_finished(app, conversation, own.as_ref()).await?;
    }
    if let Some(own) = own.as_ref().filter(|_| rules.idle) {
        let runs = session(app, cfg, machine, &own.name)
            .await
            .map_err(|e| by("idle", e))?;
        if runs.is_some() {
            return Err(by(
                "idle",
                format!("{} still runs in {path}; stop it first", own.name),
            ));
        }
    }
    if !rules.after_typing {
        match &own {
            Some(own) if yours(app, machine, &own.name, Some(own)) => {
                return Err(by(
                    "after_typing",
                    format!("the person typed in {} or took it over; {ASK}", own.name),
                ))
            }
            Some(_) => {}
            None => {
                return Err(by(
                    "after_typing",
                    format!("Yardbell cannot tell whether the person typed in a session that worked in {path}; {ASK}"),
                ))
            }
        }
    }
    ai_place(cfg, machine, &path)?;
    if !rules.nothing_unsaved && !rules.own_only {
        return Ok(());
    }
    let ins = inspect(app, cfg, machine, &path).await.map_err(|e| {
        let rule = match rules.nothing_unsaved {
            true => "nothing_unsaved",
            false => "own_only",
        };
        by(rule, e)
    })?;
    if rules.nothing_unsaved {
        nothing_unsaved(&ins)?;
    }
    let (Some(own), Some(made)) = (&own, made) else {
        return Ok(());
    };
    if !same(&ins.path, &path) {
        return Err(by("own_only", not_its(&ins.path, own)));
    }
    if ins.made.as_deref() != Some(made) {
        return Err(by(
            "own_only",
            format!(
                "{path} is not the worktree Yardbell made for {}: it was removed and made again since; {ASK}",
                own.name
            ),
        ));
    }
    Ok(())
}

// The AI stops and cleans up within the person's AI rules, read at the moment of the step and
// again once the slow checks are done, and within the rules the person added for these steps.
pub(crate) async fn check(
    app: &AppState,
    cfg: &Config,
    conversation: &str,
    tool: &str,
    input: &Value,
    step: &Step,
) -> Result<Cleared, String> {
    let rules = &cfg.ai_rules;
    let ask = match rules.says(step) {
        Says::Refuse(rule) => {
            return Err(format!("the AI rule \"{}\" refuses it", rule.describe()))
        }
        Says::Ask(rule) => Some(rule.describe()),
        Says::Nothing => None,
    };
    match tool {
        STOP => may_stop(app, cfg, rules, conversation, input).await?,
        REMOVE => may_remove(app, cfg, rules, conversation, input).await?,
        other => return Err(format!("{other} is not a clean-up step")),
    }
    let now = app
        .config()
        .map_err(|e| format!("Yardbell cannot read the AI's rules again: {}", e.1))?
        .ai_rules;
    if now != *rules {
        let switch = match tool {
            STOP => "stop_sessions",
            _ => "remove_worktrees",
        };
        if !now.is_on(switch) {
            return Err(by(switch, "it is off"));
        }
        return Err("the person changed the AI's rules while Yardbell checked this step, so it did not run; try it once more".into());
    }
    Ok(match ask {
        Some(rule) => Cleared::Ask(format!("the AI rule \"{rule}\" asks the person first")),
        None => Cleared::Now,
    })
}
