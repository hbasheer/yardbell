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
    // With the worktree a removal was checked on, which the removal must still find there.
    Now(Option<String>),
    // The rule that asks, in its own words.
    Ask(String),
}

pub(crate) struct Refusal {
    // The rule that refused, in its own words, when one did.
    pub rule: Option<String>,
    pub why: String,
}

impl From<String> for Refusal {
    fn from(why: String) -> Refusal {
        Refusal { rule: None, why }
    }
}

fn by(rule: &str, why: impl Display) -> Refusal {
    let text = text_of(rule);
    Refusal {
        rule: Some(text.into()),
        why: format!("the AI rule \"{text}\" refuses it: {why}"),
    }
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
) -> Result<(), Refusal> {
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

fn nothing_unsaved(ins: &Inspection) -> Result<(), Refusal> {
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

async fn may_stop(
    app: &AppState,
    cfg: &Config,
    rules: &AiRules,
    conversation: &str,
    input: &Value,
) -> Result<Vec<String>, Refusal> {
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
    // The kept path is as the session was started, which may be written another way or through
    // a link; where the system says the session works is the real folder.
    let seen = app.state.snapshot(machine).unwrap_or_default().sessions;
    let cwd = match seen.into_iter().find(|s| s.tmux.as_deref() == Some(name)) {
        Some(s) if !s.cwd.is_empty() => s.cwd,
        None if rules.idle => {
            return Err(by("idle", format!("{name} is not running on {machine}")))
        }
        _ => {
            return Err(format!(
                "Yardbell cannot tell where {name} works, so not whether it is in a Human place or under one of your AI rules"
            )
            .into())
        }
    };
    let path = own.as_ref().map_or(cwd.clone(), |own| own.path.clone());
    ai_place(cfg, machine, &path)?;
    ai_place(cfg, machine, &cwd)?;
    if rules.nothing_unsaved {
        let ins = inspect(app, cfg, machine, &path)
            .await
            .map_err(|e| by("nothing_unsaved", e))?;
        nothing_unsaved(&ins)?;
    }
    let folders = vec![path, cwd];
    if !rules.idle {
        return Ok(folders);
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
    Ok(folders)
}

async fn may_remove(
    app: &AppState,
    cfg: &Config,
    rules: &AiRules,
    conversation: &str,
    input: &Value,
) -> Result<Vec<String>, Refusal> {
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
    // git removes the worktree it finds there, which a path with . or .., or one through a link,
    // does not name as written.
    let ins = app.worktrees.inspect(m, &path).await.map_err(|e| {
        let why = format!("Yardbell cannot tell which worktree {path} is ({e}), so not whether your AI rules or a Human place cover it; {ASK}");
        match (rules.nothing_unsaved, rules.own_only) {
            (true, _) => by("nothing_unsaved", why),
            (_, true) => by("own_only", why),
            _ => Refusal::from(why),
        }
    })?;
    ai_place(cfg, machine, &ins.path)?;
    if rules.nothing_unsaved {
        nothing_unsaved(&ins)?;
    }
    let folders = vec![path.clone(), ins.path.clone()];
    let (Some(own), Some(made)) = (&own, made) else {
        return Ok(folders);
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
    Ok(folders)
}

// A worktree Yardbell makes sits beside its repository, in acme/web-worktrees, so a rule for
// acme/web covers it too, as a Human place for acme/web does.
fn with_repositories(app: &AppState, machine: &str, folders: &[String]) -> Vec<String> {
    let labels = app.state.snapshot(machine).unwrap_or_default().folder_paths;
    let mut all: Vec<String> = Vec::new();
    for folder in folders {
        all.push(folder.clone());
        let repository = folder
            .split_once("-worktrees/")
            .map(|(repo, _)| repo.to_string());
        all.extend(repository.clone());
        for path in [Some(folder.clone()), repository].into_iter().flatten() {
            let label = labels
                .iter()
                .filter(|(_, p)| crate::projects::holds(p, &path))
                .max_by_key(|(_, p)| p.len())
                .map(|(label, _)| label.clone());
            all.extend(label);
        }
    }
    all.sort();
    all.dedup();
    all
}

fn added(rules: &AiRules, step: &Step) -> Result<Option<String>, Refusal> {
    match rules.says(step) {
        Says::Refuse(rule) => {
            let text = rule.describe();
            Err(Refusal {
                why: format!("the AI rule \"{text}\" refuses it"),
                rule: Some(text),
            })
        }
        Says::Ask(rule) => Ok(Some(rule.describe())),
        Says::Nothing => Ok(None),
    }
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
) -> Result<Cleared, Refusal> {
    let rules = &cfg.ai_rules;
    let ask = added(rules, step)?;
    let folders = match tool {
        STOP => may_stop(app, cfg, rules, conversation, input).await?,
        REMOVE => may_remove(app, cfg, rules, conversation, input).await?,
        other => return Err(format!("{other} is not a clean-up step").into()),
    };
    let known = step.folders.iter().flatten().cloned();
    let found = Step {
        action: step.action.clone(),
        machine: step.machine.clone(),
        folders: Some(with_repositories(
            app,
            &step.machine,
            &known.chain(folders.iter().cloned()).collect::<Vec<_>>(),
        )),
    };
    let ask = match added(rules, &found)? {
        Some(rule) if ask.is_none() => Some(rule),
        _ => ask,
    };
    let worktree = match tool {
        REMOVE => folders.last().cloned(),
        _ => None,
    };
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
        return Err("the person changed the AI's rules while Yardbell checked this step, so it did not run; try it once more".to_string().into());
    }
    Ok(match ask {
        Some(rule) => Cleared::Ask(rule),
        None => Cleared::Now(worktree),
    })
}
