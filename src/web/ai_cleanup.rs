use super::ai_takes::{item_of, linear_key, work_id, work_of};
use super::worktrees_api::RemoveWorktree;
use super::AppState;
use crate::agent_mode::{mode_at, Mode};
use crate::ai::takes::{Mark, Source, Work};
use crate::config::Config;
use crate::snapshot::Activity;
use crate::state::SessionView;
use crate::todos::By;
use crate::worktrees::cleanup::Inspection;
use serde_json::Value;

pub(crate) const TOOLS: [&str; 2] = ["stop_session", "remove_worktree"];

const ASK: &str = "ask the person with ask_person";
const LINEAR_DONE: &str = "completed";

// The session the AI started for the work its conversation follows. Who typed in it last does not
// matter here: typing hands a session over for everything but its clean-up.
struct Own {
    work: Work,
    machine: String,
    name: String,
    path: String,
    made: Option<String>,
}

fn own(app: &AppState, conversation: &str) -> Result<Own, String> {
    let ai = work_of(app, conversation)
        .ok_or("this conversation follows no work, so it started no session to clean up")?;
    let id = work_id(&ai.key);
    let none = || format!("{id} has no session the AI started for it in this conversation");
    let Some(Mark::Took {
        conversation: of,
        work,
        session: Some(session),
        path,
        worktree_mark: made,
        ..
    }) = app.taken.marks().remove(&ai.key)
    else {
        return Err(none());
    };
    let Some((machine, name)) = session.split_once(':').filter(|_| of == conversation) else {
        return Err(none());
    };
    // Before Yardbell kept the folder with the session, it also did not tag the AI's session
    // names, so such a name may now be a session the person started.
    let path = path.ok_or_else(|| {
        format!("Yardbell did not keep where {name} works, so it cannot tell that it is still the AI's; {ASK}")
    })?;
    let own = Own {
        work: *work,
        machine: machine.into(),
        name: name.into(),
        path,
        made,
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
                "{id} was started again since, not by the AI's session"
            ));
        }
    }
    Ok(own)
}

async fn finished(app: &AppState, own: &Own) -> Result<(), String> {
    let id = &own.work.id;
    match own.work.source {
        Source::Todo => match item_of(app, &own.work)?.open() {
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
                .standing(&key, &own.work.item)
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

// Read again at the moment of the step, so a session that went back to work since the last look
// is seen.
async fn session(app: &AppState, cfg: &Config, own: &Own) -> Result<Option<SessionView>, String> {
    app.check(&own.machine).await;
    let view = app.state.view(cfg, app.ports.as_ref(), "");
    let up = view.machines.iter().any(|m| m.name == own.machine && m.up);
    if !up {
        return Err(format!(
            "{} is not reached now, so Yardbell cannot tell how {} stands",
            own.machine, own.name
        ));
    }
    Ok(view
        .sessions
        .into_iter()
        .find(|s| s.machine == own.machine && s.tmux.as_deref() == Some(own.name.as_str())))
}

fn ai_place(cfg: &Config, own: &Own, path: &str) -> Result<(), String> {
    match mode_at(cfg, &own.machine, Some(path)) {
        Mode::Ai => Ok(()),
        Mode::Human => Err("this is in a Human place".into()),
    }
}

async fn nothing_unsaved(
    app: &AppState,
    cfg: &Config,
    own: &Own,
    path: &str,
) -> Result<Inspection, String> {
    let m = cfg
        .machine(&own.machine)
        .ok_or_else(|| format!("{} is no longer a machine", own.machine))?;
    let ins = app.worktrees.inspect(m, path).await.map_err(|e| {
        format!("Yardbell cannot tell whether {path} has unsaved work ({e}); {ASK}")
    })?;
    if ins.at_risk() {
        return Err(format!(
            "{} has {}, so only the person decides what to keep; {ASK}",
            ins.path,
            ins.loss()
        ));
    }
    Ok(ins)
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

async fn may_stop(app: &AppState, cfg: &Config, own: Own, input: &Value) -> Result<(), String> {
    let named = (input["machine"].as_str(), input["name"].as_str());
    if named != (Some(own.machine.as_str()), Some(own.name.as_str())) {
        return Err(format!(
            "{} is not the session the AI started for {}",
            input["name"].as_str().unwrap_or_default(),
            own.work.id
        ));
    }
    finished(app, &own).await?;
    ai_place(cfg, &own, &own.path)?;
    nothing_unsaved(app, cfg, &own, &own.path).await?;
    // Read last: the git check takes a while over ssh, and the person may type in the meantime.
    let s = session(app, cfg, &own)
        .await?
        .ok_or_else(|| format!("{} is not running on {}", own.name, own.machine))?;
    if s.stale || s.activity != Activity::Idle {
        return Err(format!(
            "{} is not idle, so only the person may stop it; {ASK}",
            own.name
        ));
    }
    Ok(())
}

async fn may_remove(app: &AppState, cfg: &Config, own: Own, input: &Value) -> Result<(), String> {
    let asked: RemoveWorktree = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let not_its = |path: &str| {
        format!(
            "{path} is not the worktree of {}, the session the AI started for {}",
            own.name, own.work.id
        )
    };
    if input["machine"].as_str() != Some(own.machine.as_str()) {
        return Err(not_its(input["path"].as_str().unwrap_or_default()));
    }
    let m = cfg
        .machine(&own.machine)
        .ok_or_else(|| format!("{} is no longer a machine", own.machine))?;
    let path = asked.at.resolve(app, m).map_err(|e| e.1)?;
    let worked = &own.path;
    if !same(&path, worked) {
        return Err(not_its(&path));
    }
    let Some(made) = own.made.as_deref() else {
        return Err(format!(
            "{name} started in {worked}, which was there before, so it is not the AI's to remove; {ASK}",
            name = own.name
        ));
    };
    finished(app, &own).await?;
    if session(app, cfg, &own).await?.is_some() {
        return Err(format!(
            "{} still runs in {worked}; stop it first",
            own.name
        ));
    }
    ai_place(cfg, &own, worked)?;
    let ins = nothing_unsaved(app, cfg, &own, worked).await?;
    if !same(&ins.path, worked) {
        return Err(not_its(&ins.path));
    }
    if ins.made.as_deref() != Some(made) {
        return Err(format!(
            "{worked} is not the worktree Yardbell made for {name}: it was removed and made again since; {ASK}",
            name = own.name
        ));
    }
    Ok(())
}

// The AI stops and cleans up only after its own work: the session it started for the work this
// conversation follows, once that work is done, the session is idle and nothing in it is unsaved.
pub(crate) async fn check(
    app: &AppState,
    cfg: &Config,
    conversation: &str,
    tool: &str,
    input: &Value,
) -> Result<(), String> {
    let own = own(app, conversation)?;
    match tool {
        "stop_session" => may_stop(app, cfg, own, input).await,
        "remove_worktree" => may_remove(app, cfg, own, input).await,
        other => Err(format!("{other} is not a clean-up step")),
    }
}
