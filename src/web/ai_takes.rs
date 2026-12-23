use super::AppState;
use crate::agent_mode::{mode_at, run_key, works_anywhere, Mode};
use crate::ai::line::pipeline_merges;
use crate::ai::place::{of_work, pipeline_at, Place, Seen};
use crate::ai::takes::{Mark, Read, Source, Work, UNSTARTED_COUNTS_MINUTES};
use crate::ai::wake::Event;
use crate::ai::AiWork;
use crate::config::Config;
use crate::journal;
use crate::pipeline::prompts::{quoted, TicketText};
use crate::projects::{id_of, Added};
use crate::todos::Todo;
use crate::triggers::LINEAR_SECRET;
use chrono::{DateTime, Local};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

const NO_LONGER: &str = "it is no longer yours in a status the AI takes";
const NO_PROJECT: &str = "todo:none";

fn works_at(cfg: &Config, home: &Added) -> bool {
    cfg.machine(&home.machine).is_some()
        && mode_at(cfg, &home.machine, Some(&home.path)) == Mode::Ai
}

fn ai_projects(cfg: &Config) -> impl Iterator<Item = &Added> {
    cfg.projects.added.iter().filter(|a| works_at(cfg, a))
}

fn ai_project<'a>(cfg: &'a Config, id: &str) -> Option<&'a Added> {
    cfg.projects.get(id).filter(|a| works_at(cfg, a))
}

fn place_of(cfg: &Config, home: &Added) -> String {
    let name = journal::mode::project_name(cfg, &id_of(&home.machine, &home.path));
    format!("{name} on {}", home.machine)
}

fn linear_key(app: &AppState) -> Result<String, String> {
    let secrets = app.secrets().map_err(|e| e.1)?;
    secrets.get(LINEAR_SECRET).map(str::to_string).ok_or_else(|| {
        format!(
            "the secret {LINEAR_SECRET} is not set. Add your Linear API key under Settings, Connections"
        )
    })
}

async fn linear_works(
    app: &AppState,
    cfg: &Config,
    project: &str,
    home: &Added,
) -> Result<(String, Vec<Work>), String> {
    let takes = &cfg.agent_mode.takes;
    let key = linear_key(app)?;
    let tickets = app
        .pipelines
        .linear()
        .open_where(&key, &takes.filter)
        .await?;
    let filter = serde_json::to_string(&takes.filter).unwrap_or_default();
    let fingerprint = format!("{project}|{}|{filter}", takes.states.join(", "));
    let place = place_of(cfg, home);
    let works = tickets
        .into_iter()
        .filter(|t| takes.in_state(&t.state))
        .map(|t| Work {
            key: format!("ticket:{}", t.id),
            source: Source::Linear,
            id: t.id,
            item: t.linear_id,
            title: t.title,
            url: t.url,
            project: project.to_string(),
            place: place.clone(),
            priority: t.priority,
            created: t.created,
            order: 0,
            seen: String::new(),
        })
        .collect();
    Ok((fingerprint, works))
}

// Only a change the person makes to the item lets the AI propose a project for it again.
fn seen_of(t: &Todo) -> String {
    let said = format!(
        "{}\n{}\n{}",
        t.project.as_deref().unwrap_or_default(),
        t.title,
        t.notes
    );
    let hash = Sha256::digest(said.as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn todo_work(cfg: &Config, t: &Todo) -> Work {
    let place = t
        .project
        .as_deref()
        .and_then(|p| cfg.projects.get(p))
        .map(|home| place_of(cfg, home))
        .unwrap_or_default();
    Work {
        key: format!("ticket:todo:{}", t.id),
        source: Source::Todo,
        id: crate::todos::label(t.id),
        item: t.id.to_string(),
        title: t.title.clone(),
        url: String::new(),
        project: t.project.clone().unwrap_or_default(),
        place,
        priority: 0,
        created: t.at.clone(),
        order: t.order,
        seen: seen_of(t),
    }
}

async fn read(app: &AppState, cfg: &Config) -> Read {
    let linear_to = cfg.agent_mode.linear_to.as_deref();
    let linear = match linear_to.and_then(|id| Some((id, ai_project(cfg, id)?))) {
        Some((id, home)) => Some(linear_works(app, cfg, id, home).await),
        None => None,
    };
    let items = app.todos.for_ai();
    let mut todos: Vec<(String, Vec<Work>)> = ai_projects(cfg)
        .map(|home| {
            let id = id_of(&home.machine, &home.path);
            let works = items
                .iter()
                .filter(|t| t.project.as_deref() == Some(id.as_str()))
                .map(|t| todo_work(cfg, t))
                .collect();
            (format!("todo:{id}"), works)
        })
        .collect();
    if works_anywhere(cfg) {
        let works = items
            .iter()
            .filter(|t| t.project.is_none())
            .map(|t| todo_work(cfg, t))
            .collect();
        todos.push((NO_PROJECT.to_string(), works));
    }
    Read { linear, todos }
}

struct Holding<'a> {
    app: &'a AppState,
    seen: &'a Seen<'a>,
    up: &'a [&'a str],
    now: DateTime<Local>,
}

impl Holding<'_> {
    // Taken work keeps its room while its run or session goes on, or, before it has either, for a
    // while and while the AI asks the person about it. With `theirs`, only while it is still the
    // AI's: work the person took over frees the room.
    fn holds(&self, mark: &Mark, theirs: bool) -> bool {
        let Mark::Took {
            at,
            conversation,
            run,
            session,
            ..
        } = mark
        else {
            return false;
        };
        let the_ais = |key: &str| !theirs || of_work(self.seen, key) == Place::Ai;
        if let Some(id) = run {
            let going = self
                .seen
                .runs
                .iter()
                .any(|r| r.id == *id && r.state.active());
            return going && the_ais(&run_key(id));
        }
        if let Some(session) = session {
            let key = format!("session:{session}");
            let (machine, name) = session.split_once(':').unwrap_or_default();
            let listed = self
                .seen
                .sessions
                .iter()
                .any(|s| s.machine == machine && s.tmux.as_deref() == Some(name));
            if !listed {
                return !self.up.contains(&machine);
            }
            return the_ais(&key);
        }
        let young = DateTime::parse_from_rfc3339(at).is_ok_and(|at| {
            self.now.signed_duration_since(at) < chrono::Duration::minutes(UNSTARTED_COUNTS_MINUTES)
        });
        young || self.app.dispatch.open_asks_in(conversation) > 0
    }
}

fn followed(marks: &BTreeMap<String, Mark>) -> HashSet<String> {
    marks
        .iter()
        .filter(|(_, m)| matches!(m, Mark::Took { .. } | Mark::Asked { .. }))
        .map(|(k, _)| k.clone())
        .collect()
}

pub(crate) async fn look(app: &AppState, now: DateTime<Local>, force: bool) -> Vec<String> {
    if app.stop.is_on() || (!force && !app.taken.due(now)) {
        return Vec::new();
    }
    let Ok(cfg) = app.config() else {
        return Vec::new();
    };
    let read = read(app, &cfg).await;
    if app.stop.is_on() {
        return Vec::new();
    }
    let paused = app.ai_pause.is_on();
    let before = app.taken.marks();
    let shown = (app.taken.next(), app.taken.problem());
    let view = app.state.view(&cfg, app.ports.as_ref(), "");
    let runs = app.pipelines.runs();
    let up: Vec<&str> = view
        .machines
        .iter()
        .filter(|m| m.up)
        .map(|m| m.name.as_str())
        .collect();
    let seen = Seen {
        cfg: &cfg,
        hands: &app.hands,
        fenced: &app.fenced,
        sessions: &view.sessions,
        runs: &runs,
    };
    let holding = Holding {
        app,
        seen: &seen,
        up: &up,
        now,
    };
    let busy: HashSet<String> = runs
        .iter()
        .filter(|r| r.state.active())
        .map(|r| r.key.clone())
        .collect();
    let room = match paused {
        true => 0,
        false => usize::from(cfg.agent_mode.takes.at_once)
            .saturating_sub(app.taken.active(|m| holding.holds(m, true))),
    };
    let picked = app
        .taken
        .settle(&read, &busy, |m| holding.holds(m, false), room, now);
    let after = app.taken.marks();
    let still = followed(&after);
    for key in followed(&before).difference(&still) {
        app.wakes.unfollow(key);
        if !after.contains_key(key) {
            app.wakes.let_go(key);
        }
    }
    let mut took = Vec::new();
    for work in &picked.start {
        match take(app, &cfg, work, now).await {
            Ok(_) => took.push(work.key.clone()),
            Err(e) => tracing::info!(work = %work.key, "the AI did not take it: {e}"),
        }
    }
    if let Some(work) = picked.place.as_ref().filter(|_| !paused) {
        if let Err(e) = take(app, &cfg, work, now).await {
            tracing::info!(work = %work.key, "the AI did not ask where it belongs: {e}");
        }
    }
    let changed = app.taken.marks() != before || (app.taken.next(), app.taken.problem()) != shown;
    if changed {
        app.state.touch();
    }
    took
}

fn source_word(source: Source) -> &'static str {
    match source {
        Source::Linear => "Linear",
        Source::Todo => "To do",
    }
}

fn item_of(app: &AppState, work: &Work) -> Result<Todo, String> {
    work.item
        .parse()
        .ok()
        .and_then(|n| app.todos.get(n))
        .ok_or_else(|| format!("{} is no longer on the To do list", work.id))
}

async fn text_of(app: &AppState, cfg: &Config, work: &Work) -> Result<TicketText, String> {
    if work.source == Source::Todo {
        return Ok(TicketText {
            description: item_of(app, work)?.notes,
            ..TicketText::default()
        });
    }
    let key = linear_key(app)?;
    let linear = app.pipelines.linear();
    let standing = linear.standing(&key, &work.item).await?;
    let takes = &cfg.agent_mode.takes;
    if !standing.is_some_and(|s| s.mine && takes.in_state(&s.state.name)) {
        app.journal.record(journal::ai::left(&work.id, NO_LONGER));
        app.taken.forget(&work.key);
        return Err(format!("{} {NO_LONGER}", work.id));
    }
    let (text, _) = linear
        .ticket(&key, &work.item, &cfg.pipelines.team_domains)
        .await?;
    Ok(text)
}

fn pipelines_at(app: &AppState, cfg: &Config, home: &Added) -> Vec<String> {
    app.pipelines
        .library()
        .list()
        .into_iter()
        .filter(|d| !d.steps.is_empty() && !pipeline_merges(d))
        .filter(|d| pipeline_at(cfg, d, home) == Place::Ai)
        .map(|d| format!("{} ({})", d.name, d.id))
        .collect()
}

fn projects_named(cfg: &Config) -> Vec<String> {
    ai_projects(cfg)
        .map(|a| {
            let id = id_of(&a.machine, &a.path);
            format!("{} ({id})", journal::mode::project_name(cfg, &id))
        })
        .collect()
}

pub(crate) async fn take(
    app: &AppState,
    cfg: &Config,
    work: &Work,
    now: DateTime<Local>,
) -> Result<String, String> {
    let text = text_of(app, cfg, work).await?;
    let ai = AiWork {
        key: work.key.clone(),
        title: format!("{}: {}", work.id, work.title),
    };
    if work.project.is_empty() {
        let conversation = app.dispatch.ai_conversation(&ai);
        app.taken.asked(work, now);
        app.wakes.follow(&work.key);
        let event = Event::Unplaced {
            id: work.id.clone(),
            title: work.title.clone(),
            text: quoted(&text),
            projects: projects_named(cfg),
        };
        app.wakes.push(&ai, event);
        return Ok(conversation);
    }
    let home = ai_project(cfg, &work.project)
        .ok_or_else(|| format!("{} is not an AI place now", work.place))?;
    let source = source_word(work.source);
    let conversation = app.dispatch.ai_conversation(&ai);
    app.taken.took(work, &conversation, now);
    app.wakes.follow(&work.key);
    let event = Event::Picked {
        source: source.into(),
        id: work.id.clone(),
        title: work.title.clone(),
        place: format!("{}, {}", work.place, home.path),
        text: quoted(&text),
        pipelines: pipelines_at(app, cfg, home),
    };
    app.wakes.push(&ai, event);
    app.journal.record(journal::ai::took(
        &conversation,
        &work.id,
        &work.title,
        &work.place,
        source,
    ));
    Ok(conversation)
}
