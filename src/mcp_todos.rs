use crate::agent_mode::Mode;
use crate::config::Config;
use crate::journal::Entry;
use crate::mcp::tool;
use crate::todos::{label, By, State, Todo, Update};
use crate::web::todos_api::{entry, item, name_of, refused};
use crate::web::{ApiError, AppState};
use axum::http::StatusCode;
use chrono::Local;
use serde::Deserialize;
use serde_json::{json, Value};

pub const TOOLS: [&str; 3] = ["add_todo", "update_todo", "delete_todo"];

pub fn owns(tool: &str) -> bool {
    TOOLS.contains(&tool)
}

pub fn tools() -> Vec<Value> {
    let id = json!({ "type": ["integer", "string"], "description": "The item's id from list_todos, as 14 or TODO-14" });
    let project = json!({ "type": "string", "description": "A project id from list_todos (machine:path); empty for No project yet" });
    vec![
        tool(
            "add_todo",
            "Propose adding an item to the user's To do list, at the bottom of its project. title is one line; notes say more. Adding to a project where the AI works always waits for the user; elsewhere it follows the user's approval setting and rules. From a client other than Dispatch it waits in the user's Proposals inbox.",
            json!({
                "title": { "type": "string", "description": "One line, up to 200 characters" },
                "notes": { "type": "string" },
                "project": project,
            }),
            &["title"],
        ),
        tool(
            "update_todo",
            "Propose changing an item of the To do list: its title, notes or project, its place in its project (order, 0 for the top, as list_todos shows it), or done true to finish it and done false to put it back. Leave out what stays. A change to an item of a project where the AI works, or a move into one, always waits for the user; elsewhere it follows the user's approval setting and rules. From a client other than Dispatch it waits in the user's Proposals inbox.",
            json!({
                "id": id,
                "title": { "type": "string" },
                "notes": { "type": "string" },
                "project": project,
                "order": { "type": "integer", "minimum": 0 },
                "done": { "type": "boolean" },
            }),
            &["id"],
        ),
        tool(
            "delete_todo",
            "Propose deleting an item from the To do list. An item of a project where the AI works always waits for the user; elsewhere it follows the user's approval setting and rules. From a client other than Dispatch it waits in the user's Proposals inbox.",
            json!({ "id": id }),
            &["id"],
        ),
    ]
}

fn bad(message: String) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message)
}

#[derive(Deserialize)]
struct Add {
    title: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    project: Option<String>,
}

#[derive(Deserialize)]
struct Change {
    id: Value,
    #[serde(flatten)]
    update: Update,
}

#[derive(Deserialize)]
struct Delete {
    id: Value,
}

fn arg<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, ApiError> {
    serde_json::from_value(args).map_err(|e| bad(e.to_string()))
}

fn id_of(id: &Value) -> Result<u64, ApiError> {
    id.as_u64()
        .or_else(|| id.as_str().and_then(crate::todos::id_of))
        .or_else(|| id.as_str().and_then(|s| s.trim().parse().ok()))
        .ok_or_else(|| {
            bad(format!(
                "{id} is not an item id; list_todos shows them, like 14 or TODO-14"
            ))
        })
}

fn found(app: &AppState, id: &Value) -> Result<Todo, ApiError> {
    let id = id_of(id)?;
    app.todos.get(id).ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            format!(
                "{} is not there any more; list_todos shows the list",
                label(id)
            ),
        )
    })
}

fn project_of(project: Option<&str>) -> Option<&str> {
    project.map(str::trim).filter(|p| !p.is_empty())
}

// A project that was removed keeps its items, so only a move into one needs a real project.
fn known(cfg: &Config, project: Option<&str>, kept: Option<&str>) -> Result<(), ApiError> {
    match project_of(project) {
        Some(id) if cfg.projects.get(id).is_none() && Some(id) != kept => Err(bad(format!(
            "there is no project {id}; list_todos lists the projects there are"
        ))),
        _ => Ok(()),
    }
}

pub(crate) fn ai_at(cfg: &Config, project: Option<&str>) -> bool {
    let Some(id) = project_of(project) else {
        return false;
    };
    let (machine, path) = match cfg.projects.get(id) {
        Some(added) => (added.machine.as_str(), added.path.as_str()),
        None => match id.split_once(':') {
            Some(place) => place,
            None => return false,
        },
    };
    crate::agent_mode::mode_at(cfg, machine, Some(path)) == Mode::Ai
}

// Work put where the AI works is work the AI could hand itself, so the person always decides.
pub fn always_waits(app: &AppState, cfg: &Config, tool: &str, input: &Value) -> bool {
    let target = ai_at(cfg, input["project"].as_str());
    let current = || {
        id_of(&input["id"])
            .ok()
            .and_then(|id| app.todos.get(id))
            .is_some_and(|todo| ai_at(cfg, todo.project.as_deref()))
    };
    match tool {
        "add_todo" => target,
        "update_todo" => target || current(),
        _ => current(),
    }
}

fn stopped(app: &AppState) -> Result<(), ApiError> {
    // The stop keeps Dispatch from lining up work for after the resume, as well as from starting it.
    if app.stop.is_on() {
        return Err(ApiError(StatusCode::CONFLICT, crate::stop::REFUSED.into()));
    }
    Ok(())
}

fn same_but_by(before: &Todo, after: &Todo) -> bool {
    *before
        == Todo {
            by: before.by,
            ..after.clone()
        }
}

pub fn plan(app: &AppState, cfg: &Config, tool: &str, args: Value) -> Result<Value, ApiError> {
    stopped(app)?;
    match tool {
        "add_todo" => {
            let a: Add = arg(args)?;
            let project = project_of(a.project.as_deref());
            known(cfg, project, None)?;
            app.todos.may_add(&a.title, &a.notes).map_err(refused)?;
            Ok(json!({
                "title": a.title.trim(),
                "notes": a.notes.trim(),
                "project": project,
                "place": name_of(cfg, project),
                "ai": ai_at(cfg, project),
            }))
        }
        "update_todo" => {
            let c: Change = arg(args)?;
            let before = found(app, &c.id)?;
            let id = label(before.id);
            if c.update.is_empty() {
                return Err(bad(format!(
                    "say what to change in {id}: title, notes, project, order or done; there is nothing to change"
                )));
            }
            known(cfg, c.update.project.as_deref(), before.project.as_deref())?;
            let after = app
                .todos
                .updated(before.id, &c.update, By::Dispatch, Local::now())
                .map_err(refused)?;
            if same_but_by(&before, &after) {
                return Err(bad(format!(
                    "{id} already reads that way, so there is nothing to change"
                )));
            }
            let mut input = json!(c.update);
            input["id"] = json!(before.id);
            input["label"] = json!(id);
            input["item"] = json!(before.title);
            input["place"] = json!(name_of(cfg, before.project.as_deref()));
            if let Some(to) = &c.update.project {
                input["to"] = json!(name_of(cfg, project_of(Some(to))));
            }
            input["before"] = json!({
                "title": before.title,
                "notes": before.notes,
                "project": before.project,
                "state": before.state,
            });
            input["ai"] = json!(always_waits(app, cfg, tool, &input));
            Ok(input)
        }
        "delete_todo" => {
            let d: Delete = arg(args)?;
            let todo = found(app, &d.id)?;
            Ok(json!({
                "id": todo.id,
                "label": label(todo.id),
                "title": todo.title,
                "project": todo.project,
                "place": name_of(cfg, todo.project.as_deref()),
                "ai": ai_at(cfg, todo.project.as_deref()),
            }))
        }
        other => Err(bad(format!("{other} is not a To do tool"))),
    }
}

pub fn check(app: &AppState, cfg: &Config, tool: &str, input: &Value) -> Result<(), ApiError> {
    plan(app, cfg, tool, input.clone()).map(|_| ())
}

fn updated_line(app: &AppState, cfg: &Config, before: &Todo, after: &Todo) -> Entry {
    let finished = after.state == State::Done && before.state != State::Done;
    let reopened = before.state != State::Open && after.state == State::Open;
    let moved = before.project != after.project;
    let reworded = (&before.title, &before.notes) != (&after.title, &after.notes);
    let what = match () {
        _ if finished => "todo.done",
        _ if reopened => "todo.reopened",
        _ if moved || reworded => "todo.edited",
        _ => "todo.moved",
    };
    entry(app, cfg, after, what, |id, place| match () {
        _ if finished => format!("Finished {id} in {place}"),
        _ if reopened => format!("Put {id} back in {place}"),
        _ if moved => format!("Moved {id} to {place}"),
        _ if reworded => format!("Changed {id} in {place}"),
        _ => format!("Moved {id} to place {} in {place}", after.order + 1),
    })
}

pub async fn perform(app: &AppState, tool: &str, input: Value) -> Result<Value, ApiError> {
    let cfg = app.config()?;
    let now = Local::now();
    let out = match tool {
        "add_todo" => {
            let a: Add = arg(input)?;
            let project = project_of(a.project.as_deref());
            known(&cfg, project, None)?;
            let todo = app
                .todos
                .add(project, &a.title, &a.notes, By::Dispatch, now)
                .map_err(refused)?;
            let line = entry(app, &cfg, &todo, "todo.added", |id, place| {
                match &todo.project {
                    Some(_) => format!("Added {id} to {place}"),
                    None => format!("Added {id} with no project yet"),
                }
            });
            app.journal.record(line);
            json!({ "item": item(app, &cfg, todo) })
        }
        "update_todo" => {
            let c: Change = arg(input)?;
            let before = found(app, &c.id)?;
            known(&cfg, c.update.project.as_deref(), before.project.as_deref())?;
            let todo = app
                .todos
                .update(before.id, &c.update, By::Dispatch, now)
                .map_err(refused)?;
            app.journal.record(updated_line(app, &cfg, &before, &todo));
            json!({ "item": item(app, &cfg, todo) })
        }
        "delete_todo" => {
            let d: Delete = arg(input)?;
            let todo = app.todos.delete(id_of(&d.id)?).map_err(refused)?;
            let line = entry(app, &cfg, &todo, "todo.deleted", |id, place| {
                format!("Deleted {id} from {place}")
            });
            app.journal.record(line);
            json!({ "deleted": todo.id, "label": label(todo.id) })
        }
        other => return Err(bad(format!("{other} is not a To do tool"))),
    };
    app.state.touch();
    Ok(out)
}
