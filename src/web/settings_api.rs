use super::activity_api::{deleting, reading};
use super::{error, find_machine, now_secs, ApiError, AppState, COOKIE, COOKIE_TTL_SECS};
use crate::config::MeshProvider;
use crate::journal::{actor, Cut, Delete, Entry};
use crate::mcp_client::oauth::Auth;
use crate::mcp_client::{holds_own_token, is_own_server};
use crate::secrets::Secrets;
use crate::settings::{propose, AgentEdit, MachineEdit, PhoneEdit};
use axum::extract::{Path as UrlPath, State as AxState};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::cookie::{Cookie, Key, SameSite};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/settings", get(show))
        .route("/api/settings/mesh/preview", post(mesh_preview))
        .route("/api/settings/mesh/apply", post(mesh_apply))
        .route("/api/settings/machines/{name}", post(machine))
        .route("/api/settings/phone", post(phone_save))
        .route("/api/settings/health", post(health_save))
        .route("/api/settings/activity-log", post(activity_log_save))
        .route(
            "/api/settings/activity-log/keep",
            get(activity_log_held).post(activity_log_keep),
        )
        .route("/api/settings/pull-requests", post(pull_requests_save))
        .route("/api/settings/pull-requests/folders", get(pull_folders))
        .route("/api/settings/linear", post(linear_save))
        .route("/api/settings/deploy-steps", post(deploy_steps_save))
        .route("/api/settings/agents", post(add_agent))
        .route("/api/settings/agents/{name}/acp", post(agent_acp))
        .route("/api/settings/devices", get(devices))
        .route("/api/settings/devices/{id}/revoke", post(device_revoke))
        .route("/api/settings/mcp/on", post(mcp_on))
        .route("/api/settings/mcp/off", post(mcp_off))
        .route("/api/settings/mcp/servers", post(mcp_servers))
        .route("/api/settings/secrets", post(secret_set))
        .route("/api/settings/secrets/delete", post(secret_delete))
        .route("/api/settings/linear/check", post(linear_check))
        .route("/api/settings/secrets/move", post(secrets_move))
        .route("/api/settings/dispatch", post(dispatch))
        .route("/api/settings/dispatch/agent", post(dispatch_agent))
        .route("/api/settings/voice", post(voice))
        .route("/api/settings/voice/check", post(voice_check))
        .route("/api/settings/keep-awake", post(keep_awake))
        .route("/api/settings/pair", post(pair))
        .route("/api/settings/passcode", post(passcode))
        .route("/api/settings/logout-all", post(logout_all))
        .route("/api/settings/undo", post(undo))
        .route("/api/settings/restart", post(restart))
}

fn bad(msg: String) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}

async fn show(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let machines: Vec<_> = cfg
        .machines
        .iter()
        .map(|m| {
            json!({
                "name": m.name,
                "local": m.local,
                "ssh": m.ssh,
                "mesh_ip": m.mesh_ip,
                "port_prefix": m.port_prefix,
                "root": m.root,
                "mesh": m.mesh,
            })
        })
        .collect();
    let phone = &cfg.phone_notifications;
    let mcp_auth: BTreeMap<&str, &str> = app.secrets().map_or_else(
        |_| BTreeMap::new(),
        |store| {
            cfg.mcp_servers
                .iter()
                .map(|s| (s.name.as_str(), Auth::status(s, &store)))
                .collect()
        },
    );
    let (secrets, token) = match app.secrets() {
        Ok(store) => {
            let token = cfg.mcp_token(&store).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "the MCP token cannot be read");
                None
            });
            (secrets_view(&cfg, &store), token)
        }
        Err(e) => (
            json!({ "list": [], "missing": [], "inline": [], "error": e.1 }),
            None,
        ),
    };
    Ok(Json(json!({
        "mesh": cfg.mesh,
        "port": cfg.port,
        "machines": machines,
        "phone": {
            "app_connected": app.phone.inbox.listening(std::time::Instant::now()),
            "wait_minutes": phone.wait_minutes,
            "agent_waiting": phone.agent_waiting,
            "session_ended": phone.session_ended,
            "session_stuck": phone.session_stuck,
            "machines": phone.machines,
            "memory": phone.memory,
            "pipeline_waiting": phone.pipeline_waiting,
            "pipeline_finished": phone.pipeline_finished,
            "proposals": phone.proposals,
            "dispatch": phone.dispatch,
            "pull_ci_failed": phone.pull_ci_failed,
            "pull_conflicts": phone.pull_conflicts,
            "pull_ready": phone.pull_ready,
            "pull_merged": phone.pull_merged,
            "deploy_steps": phone.deploy_steps,
            "pull_closed": phone.pull_closed,
            "limit_reset": phone.limit_reset,
            "ai_asks": phone.ai_asks,
        },
        "health_checks": cfg.health_checks,
        "activity_log": cfg.activity_log,
        "mcp_servers": cfg.mcp_servers,
        "mcp_auth": mcp_auth,
        "secrets": secrets,
        "dispatch": cfg.dispatch,
        "voice": cfg.voice,
        "keep_awake": app.awake.status(),
        "codex_models": app.dispatch.codex_models(),
        "dispatch_runs_on": crate::dispatch::offered(&cfg.dispatch),
        "agents": cfg
            .agents()
            .iter()
            .map(|a| json!({ "name": a.name, "label": a.display() }))
            .collect::<Vec<_>>(),
        "default_agent": cfg.default_agent(),
        "mcp": {
            "token": token,
            "urls": cfg
                .bind_addresses()
                .iter()
                .map(|ip| format!("http://{ip}:{}/mcp", cfg.port))
                .collect::<Vec<_>>(),
        },
                        "pull_requests": {
            "value": crate::mcp_read::shown_area(&app, &cfg, "pull_requests"),
            "status": app.state.pull_health(),
            "risk_defaults": crate::pulls::risk::RiskRules::default(),
        },
        "linear": linear_view(&app, &cfg.linear),
        "deploy_steps": {
            "ask_agents": cfg.deploy_steps.ask_agents,
            "suggest": cfg.deploy_steps.suggest,
            "migrations": cfg.deploy_steps.migrations,
        },
        "can_undo": app.settings.can_undo(),
        "undo_note": app.settings.undo_note(),
        "service_installed": crate::service::installed(),
    }))
    .into_response())
}

// Names and dates only: a secret's value never leaves the server once it is set.
fn secrets_view(cfg: &crate::config::Config, store: &Secrets) -> serde_json::Value {
    let used_by = |name: &str| -> Vec<&str> {
        let mut users: Vec<&str> = cfg
            .mcp_servers
            .iter()
            .filter(|s| s.secret_names().iter().any(|n| n == name))
            .map(|s| s.name.as_str())
            .collect();
        if name == crate::triggers::LINEAR_SECRET && cfg.triggers.iter().any(|t| t.linear.is_some())
        {
            users.push("Linear triggers");
        }
        let holds = |text: &str| crate::secrets::references(text).is_ok_and(|r| r.contains(&name));
        users.extend(
            cfg.connectors
                .iter()
                .filter(|c| c.headers.values().any(|v| holds(v)))
                .map(|c| c.name.as_str()),
        );
        if holds(&cfg.pull_requests.github_token) {
            users.push("GitHub");
        }
        if cfg.pull_requests.gitlab.iter().any(|g| holds(&g.token)) {
            users.push("GitLab");
        }
        users
    };
    let list: Vec<_> = store
        .list()
        .into_iter()
        .filter(|i| !crate::secrets::is_own(&i.name) && !crate::secrets::is_reserved(&i.name))
        .map(|i| json!({ "name": i.name, "updated": i.updated, "used_by": used_by(&i.name) }))
        .collect();
    let missing: Vec<_> = cfg
        .mcp_servers
        .iter()
        .flat_map(|s| {
            s.secret_names()
                .into_iter()
                .filter(|n| !store.contains(n))
                .map(|n| json!({ "server": s.name, "name": n }))
        })
        .collect();
    let inline: Vec<_> = cfg
        .inline_values()
        .into_iter()
        .map(|i| {
            json!({
                "kind": i.kind,
                "server": i.server,
                "key": i.key,
                "label": i.label(),
                "secret": i.looks_secret(),
            })
        })
        .collect();
    json!({
        "file": store.path().display().to_string(),
        "list": list,
        "missing": missing,
        "inline": inline,
    })
}

#[derive(Deserialize)]
struct SecretReq {
    name: String,
    #[serde(default)]
    value: String,
}

async fn secret_set(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<SecretReq>,
) -> Result<Response, ApiError> {
    app.settings
        .set_secret(req.name.trim(), &req.value)
        .map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn secret_delete(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<SecretReq>,
) -> Result<Response, ApiError> {
    app.settings.delete_secret(&req.name).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

#[derive(Deserialize)]
struct MoveReq {
    items: Vec<crate::config::Inline>,
}

async fn secrets_move(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<MoveReq>,
) -> Result<Response, ApiError> {
    let moved = app.settings.move_to_secrets(&req.items).map_err(bad)?;
    Ok(Json(json!({ "moved": moved })).into_response())
}

#[derive(Deserialize)]
struct ProviderReq {
    provider: MeshProvider,
}

async fn mesh_preview(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<ProviderReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let (all, message) = match app.onboarding.list_peers(req.provider).await {
        Ok(peers) => (peers, None),
        Err(msg) => (Vec::new(), Some(msg)),
    };
    Ok(Json(json!({
        "proposals": propose(&cfg, &all),
        "peers": all,
        "message": message,
        "label": crate::mesh::label(req.provider),
    }))
    .into_response())
}

#[derive(Deserialize)]
struct ApplyReq {
    provider: MeshProvider,
    #[serde(default)]
    addresses: BTreeMap<String, String>,
}

async fn mesh_apply(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<ApplyReq>,
) -> Result<Response, ApiError> {
    let addresses: BTreeMap<String, String> = req
        .addresses
        .into_iter()
        .map(|(k, v)| (k, v.trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let out = app
        .settings
        .apply_mesh(req.provider, &addresses)
        .map_err(bad)?;
    Ok(Json(out).into_response())
}

async fn machine(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(name): UrlPath<String>,
    Json(edit): Json<MachineEdit>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    find_machine(&cfg, &name)?;
    app.settings.update_machine(&name, &edit).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

// Saved as tools save it, so a token shown as (hidden) stays what it was, and Undo reverses it.
async fn pull_requests_save(
    AxState(app): AxState<Arc<AppState>>,
    Json(value): Json<serde_json::Value>,
) -> Result<Response, ApiError> {
    let saved = crate::mcp_read::saved_values(&app);
    crate::mcp_change::apply(&app.settings, "pull_requests", value, &saved).map_err(bad)?;
    app.state.touch();
    Ok(Json(json!({ "saved": true })).into_response())
}

fn linear_view(app: &AppState, linear: &crate::config::LinearTickets) -> serde_json::Value {
    let (missing, problem) = app.pipelines.linear_states().trouble(linear);
    json!({
        "team": linear.team,
        "move_tickets": linear.move_tickets,
        "names": { "started": linear.started, "review": linear.review, "merged": linear.merged },
        "missing": missing,
        "problem": problem,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinearEdit {
    #[serde(default)]
    forget_team: bool,
    move_tickets: Option<bool>,
    started: Option<String>,
    review: Option<String>,
    merged: Option<String>,
}

async fn linear_save(
    AxState(app): AxState<Arc<AppState>>,
    Json(edit): Json<LinearEdit>,
) -> Result<Response, ApiError> {
    let save = |cfg: &mut crate::config::Config| {
        let linear = &mut cfg.linear;
        if edit.forget_team {
            linear.team = None;
        }
        linear.move_tickets = edit.move_tickets.unwrap_or(linear.move_tickets);
        for (name, new) in [
            (&mut linear.started, edit.started),
            (&mut linear.review, edit.review),
            (&mut linear.merged, edit.merged),
        ] {
            if let Some(new) = new {
                *name = new.trim().to_string();
            }
        }
        Ok(())
    };
    app.settings.change(save).map_err(bad)?;
    app.state.touch();
    Ok(Json(json!({ "saved": true })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeployStepsEdit {
    ask_agents: Option<bool>,
    suggest: Option<bool>,
    migrations: Option<bool>,
}

async fn deploy_steps_save(
    AxState(app): AxState<Arc<AppState>>,
    Json(edit): Json<DeployStepsEdit>,
) -> Result<Response, ApiError> {
    let save = |cfg: &mut crate::config::Config| {
        let steps = &mut cfg.deploy_steps;
        steps.ask_agents = edit.ask_agents.unwrap_or(steps.ask_agents);
        steps.suggest = edit.suggest.unwrap_or(steps.suggest);
        steps.migrations = edit.migrations.unwrap_or(steps.migrations);
        Ok(())
    };
    app.settings.change(save).map_err(bad)?;
    Ok(Json(json!({ "saved": true })).into_response())
}

const FOLDER_REMOTES_TIMEOUT: crate::shell::Duration = crate::shell::Duration::from_secs(20);

// Which service each folder's origin is on. Asked when the section opens, not on a timer.
async fn pull_folders(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let listed: Vec<String> = cfg
        .pull_requests
        .gitlab
        .iter()
        .map(|g| g.host.trim().to_ascii_lowercase())
        .collect();
    let app = &app;
    let answers = futures::future::join_all(cfg.machines.iter().map(|m| async move {
        let up = app.state.status(&m.name).is_some_and(|s| s.up);
        let paths = app.state.snapshot(&m.name).unwrap_or_default().folder_paths;
        if !up || paths.is_empty() {
            return (
                m,
                paths,
                up.then(String::new).ok_or("not connected".to_string()),
            );
        }
        let list: Vec<&str> = paths.values().map(String::as_str).collect();
        let asked = app
            .folders
            .exec(
                m,
                &crate::pulls::folder_remotes_command(&list),
                FOLDER_REMOTES_TIMEOUT,
            )
            .await;
        (m, paths, asked)
    }))
    .await;
    let mut folders = Vec::new();
    let mut unreachable = Vec::new();
    for (m, paths, asked) in answers {
        let out = match asked {
            Ok(out) => out,
            Err(e) => {
                unreachable.push(json!({ "machine": m.name, "why": e }));
                continue;
            }
        };
        let remotes: std::collections::HashMap<_, _> = crate::pulls::parse_folder_remotes(&out)
            .into_iter()
            .collect();
        for (label, path) in &paths {
            let repo = remotes.get(path).cloned().flatten();
            folders.push(json!({
                "machine": m.name,
                "folder": label,
                "host": repo.as_ref().map(|r| r.host.as_str()),
                "project": repo.as_ref().map(|r| r.project.as_str()),
                "service": repo.as_ref().map_or("none", |r| crate::pulls::service_of(&r.host, &listed)),
            }));
        }
    }
    Ok(Json(json!({ "folders": folders, "unreachable": unreachable })).into_response())
}

async fn phone_save(
    AxState(app): AxState<Arc<AppState>>,
    Json(edit): Json<PhoneEdit>,
) -> Result<Response, ApiError> {
    app.settings.update_phone(&edit).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn health_save(
    AxState(app): AxState<Arc<AppState>>,
    Json(edit): Json<crate::config::HealthChecks>,
) -> Result<Response, ApiError> {
    app.settings.update_health(&edit).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn activity_log_save(
    AxState(app): AxState<Arc<AppState>>,
    Json(edit): Json<crate::config::ActivityLog>,
) -> Result<Response, ApiError> {
    app.settings.set_activity_log(&edit).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn activity_log_held(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let keep_months = app.config()?.activity_log.keep_months;
    let journal = app.journal.clone();
    let months = reading(move || {
        journal.flush();
        journal.months()
    })
    .await?;
    let bytes: u64 = months.iter().map(|m| m.bytes).sum();
    Ok(Json(json!({
        "keep_months": keep_months,
        "months": months.len(),
        "first": months.first().map(|m| &m.month),
        "bytes": bytes,
    }))
    .into_response())
}

#[derive(Deserialize)]
struct KeepFor {
    keep_months: Option<u32>,
    keep: Option<String>,
}

async fn activity_log_keep(
    AxState(app): AxState<Arc<AppState>>,
    Json(asked): Json<KeepFor>,
) -> Result<Response, ApiError> {
    let wanted = crate::config::ActivityLog {
        keep_months: asked.keep_months,
        ..Default::default()
    };
    wanted.validate().map_err(bad)?;
    let Some(months) = asked.keep_months else {
        app.settings.set_keep_months(None).map_err(bad)?;
        return Ok(Json(json!({ "saved": true, "deleted": 0 })).into_response());
    };
    let delete = Delete::kept_for(months, chrono::Local::now(), actor());
    let Cut::Before(first_kept) = delete.cut.clone() else {
        unreachable!("a log kept for some months is cut before a month");
    };
    if asked.keep.as_deref() != Some(first_kept.as_str()) {
        if let Some(entries) = taken_before(&app, first_kept.clone()).await? {
            let ask = json!({ "saved": false, "keep": first_kept, "entries": entries });
            return Ok(Json(ask).into_response());
        }
    }
    app.settings.set_keep_months(Some(months)).map_err(bad)?;
    let deleted = deleting(&app, delete).await?;
    Ok(Json(json!({ "saved": true, "deleted": deleted.entries })).into_response())
}

async fn taken_before(app: &AppState, first_kept: String) -> Result<Option<usize>, ApiError> {
    let journal = app.journal.clone();
    reading(move || {
        journal.flush();
        if !journal.months().iter().any(|m| m.month < first_kept) {
            return None;
        }
        // A stamp begins with its month, which names its file, so the count ends where the first
        // month kept begins.
        let older = |e: &Entry| {
            e.at.get(..7)
                .is_some_and(|month| month < first_kept.as_str())
        };
        Some(journal.forward(None, None).take_while(older).count())
    })
    .await
}

async fn mcp_on(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let token = crate::mcp::new_token();
    app.settings
        .set_mcp_token(Some(token.clone()))
        .map_err(bad)?;
    Ok(Json(json!({ "token": token })).into_response())
}

async fn add_agent(
    AxState(app): AxState<Arc<AppState>>,
    Json(edit): Json<AgentEdit>,
) -> Result<Response, ApiError> {
    let agent = app.settings.add_agent(&edit).map_err(bad)?;
    app.forget_installed();
    Ok(Json(json!({ "name": agent.name, "label": agent.display() })).into_response())
}

#[derive(Deserialize)]
struct AcpEdit {
    acp: String,
}

async fn agent_acp(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Path(name): axum::extract::Path<String>,
    Json(edit): Json<AcpEdit>,
) -> Result<Response, ApiError> {
    app.settings.set_acp(&name, &edit.acp).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

// The command is the one the person was shown with the warning, so they never agree to another.
#[derive(Deserialize)]
struct TurnOn {
    name: String,
    on: bool,
    #[serde(default)]
    command: String,
}

async fn dispatch_agent(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<TurnOn>,
) -> Result<Response, ApiError> {
    app.settings
        .turn_on_agent(&req.name, req.on.then_some(req.command.as_str()))
        .map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn dispatch(
    AxState(app): AxState<Arc<AppState>>,
    Json(mut sent): Json<serde_json::Value>,
) -> Result<Response, ApiError> {
    app.config()?.dispatch.keep_unsent(&mut sent);
    let req: crate::config::DispatchSettings =
        serde_json::from_value(sent).map_err(|e| bad(e.to_string()))?;
    let rules = req
        .rules
        .into_iter()
        .map(|rule| crate::dispatch::Rule {
            folder: rule.folder.trim().to_string(),
            ..rule
        })
        .collect();
    let settings = crate::config::DispatchSettings {
        instructions: req.instructions.trim().to_string(),
        rules,
        ..req
    };
    app.settings.set_dispatch(settings).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

fn trimmed_voice(req: crate::config::VoiceSettings) -> crate::config::VoiceSettings {
    crate::config::VoiceSettings {
        input: req.input,
        whisper_command: req.whisper_command.trim().to_string(),
        whisper_model: req.whisper_model.trim().to_string(),
        api_url: req.api_url.trim().to_string(),
        api_model: req.api_model.trim().to_string(),
        api_key: req.api_key.trim().to_string(),
        language: req.language.trim().to_string(),
        vocabulary: req.vocabulary.trim().to_string(),
        remove_fillers: req.remove_fillers,
        mode: req.mode,
    }
}

async fn voice(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<crate::config::VoiceSettings>,
) -> Result<Response, ApiError> {
    let req = trimmed_voice(req);
    if req.vocabulary.chars().count() > crate::voice::VOCABULARY_MAX {
        return Err(bad(format!(
            "The vocabulary is longer than {} characters. Whisper reads only so much, so keep it to the words it gets wrong.",
            crate::voice::VOCABULARY_MAX
        )));
    }
    app.settings.set_voice(req).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

#[derive(Deserialize)]
struct KeepAwakeReq {
    mode: crate::awake::Mode,
}

async fn keep_awake(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<KeepAwakeReq>,
) -> Result<Response, ApiError> {
    let status = app
        .awake
        .save_mode(req.mode, || app.settings.set_keep_awake(req.mode))
        .map_err(bad)?;
    app.state.touch();
    Ok(Json(status).into_response())
}

// The settings as typed are checked, saved or not, so Test works before Save.
async fn voice_check(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<crate::config::VoiceSettings>,
) -> Result<Response, ApiError> {
    let runner = app.dispatch.runner();
    let (ok, message) = crate::voice::check(
        runner.as_ref(),
        &trimmed_voice(req),
        &crate::voice::ModelStore::default(),
        &app.secrets()?,
    )
    .await;
    Ok(Json(json!({ "ok": ok, "message": message })).into_response())
}

#[derive(Deserialize)]
struct McpServersReq {
    servers: Vec<crate::config::McpServer>,
}

async fn mcp_servers(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<McpServersReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let secrets = app.secrets()?;
    if let Some(own) = req.servers.iter().find(|s| {
        !s.url.is_empty() && (is_own_server(&s.url, &cfg) || holds_own_token(s, &cfg, &secrets))
    }) {
        return Err(bad(super::mcp_auth_api::own_server_error(&own.name)));
    }
    let gone: Vec<&str> = cfg
        .connectors
        .iter()
        .filter(|c| !c.server.is_empty() && !req.servers.iter().any(|s| s.name == c.server))
        .map(|c| c.id.as_str())
        .collect();
    if let Some(used) = super::connectors_api::pipeline_using(&app, &gone) {
        return Err(bad(format!(
            "{used} uses this connection, so it cannot be removed"
        )));
    }
    app.settings
        .set_mcp_servers(req.servers.clone())
        .map_err(bad)?;
    if !gone.is_empty() {
        let kept = cfg
            .connectors
            .iter()
            .filter(|c| !gone.contains(&c.id.as_str()));
        app.settings
            .set_connectors(kept.cloned().collect())
            .map_err(bad)?;
    }
    for old in cfg.mcp_servers.iter().filter(|old| !old.url.is_empty()) {
        if req
            .servers
            .iter()
            .any(|s| s.name == old.name && s.url == old.url)
        {
            continue;
        }
        let forgot = app.pipelines.mcp_auth().sign_out(old, &app.settings).await;
        if let Err(e) = forgot {
            tracing::warn!(error = %e, server = %old.name, "could not forget a sign-in");
        }
    }
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn devices(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(json!({ "devices": app.devices.list() })).into_response()
}

async fn device_revoke(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, ApiError> {
    let name = app.devices.list().into_iter().find(|d| d.id == id);
    if app.devices.revoke(&id).map_err(bad)? {
        let name = name.map(|d| d.name).unwrap_or_default();
        let text = format!("Removed the phone {name}");
        app.settings.log("devices", &text);
        return Ok(Json(json!({ "ok": true })).into_response());
    }
    Err(ApiError(
        StatusCode::NOT_FOUND,
        "no paired phone with that id".into(),
    ))
}

async fn mcp_off(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    app.settings.set_mcp_token(None).map_err(bad)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

pub fn pairing_link(server: &str, code: &str) -> String {
    let enc: String = server
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("yardbell://pair?server={enc}&code={code}")
}

async fn pair(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let Some(ip) = cfg
        .bind_addresses()
        .into_iter()
        .find(|ip| ip != "127.0.0.1")
    else {
        return Err(bad(
            "this server has no mesh address yet, so a phone cannot reach it. Set this machine's mesh address under Machines first".into(),
        ));
    };
    let server = format!("http://{ip}:{}", cfg.port);
    let link = pairing_link(&server, &super::new_pairing(&app));
    let qr = qrcode::QrCode::new(link.as_bytes())
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .dark_color(qrcode::render::svg::Color("#000000"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build();
    Ok(Json(json!({
        "server": server,
        "link": link,
        "qr_svg": qr,
        "expires_in": super::PAIRING_TTL.as_secs(),
    }))
    .into_response())
}

#[derive(Deserialize)]
struct PasscodeReq {
    current: String,
    new: String,
}

async fn passcode(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<PasscodeReq>,
) -> Result<Response, ApiError> {
    let hash = app
        .settings
        .change_passcode(&req.current, &req.new)
        .map_err(bad)?;
    app.auth.set_hash(hash);
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn logout_all(
    AxState(app): AxState<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let encoded = app.settings.rotate_cookie_key().map_err(bad)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| bad(e.to_string()))?;
    *app.key.write().expect("key lock") = Key::from(&bytes);
    let cookie = Cookie::build((COOKIE, format!("v1:{}", now_secs())))
        .http_only(true)
        .same_site(SameSite::Strict)
        .path("/")
        .max_age(time::Duration::seconds(COOKIE_TTL_SECS as i64));
    Ok((app.jar(&headers).add(cookie), Json(json!({ "ok": true }))).into_response())
}

async fn undo(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    app.settings.undo().map_err(bad)?;
    super::ai_takes::forget_what_left(&app);
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn restart(AxState(_app): AxState<Arc<AppState>>) -> Response {
    if !crate::service::installed() {
        return error(
            StatusCode::BAD_REQUEST,
            "Yardbell is not running as a service. Stop it and run yardbell serve again.",
        );
    }
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let argv = crate::service::restart_argv();
        if let Err(e) = std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .spawn()
        {
            tracing::error!(error = %e, "restart failed");
        }
    });
    Json(json!({ "ok": true, "message": "Restarting, the page reconnects in a few seconds" }))
        .into_response()
}

#[derive(Deserialize, Default)]
struct LinearCheckReq {
    #[serde(default)]
    key: String,
}

// Asks Linear whose key it is, so Settings can name the workspace and account. A key sent with the
// request is checked before it is saved; otherwise the saved secret is.
async fn linear_check(
    AxState(app): AxState<Arc<AppState>>,
    body: Option<Json<LinearCheckReq>>,
) -> Result<Response, ApiError> {
    let sent = body
        .map(|Json(b)| b.key.trim().to_string())
        .unwrap_or_default();
    let key = if sent.is_empty() {
        match app.secrets()?.get(crate::triggers::LINEAR_SECRET) {
            Some(k) => k.to_string(),
            None => return Ok(Json(json!({ "ok": false, "connected": false })).into_response()),
        }
    } else {
        sent
    };
    let res = reqwest::Client::new()
        .post(crate::pipeline::linear::address())
        .header("Authorization", &key)
        .timeout(std::time::Duration::from_secs(15))
        .json(&json!({ "query": "{ viewer { name email organization { name urlKey } } }" }))
        .send()
        .await;
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            return Ok(Json(json!({ "ok": false, "connected": true, "error": format!("Linear could not be reached: {e}") })).into_response())
        }
    };
    if res.status() == reqwest::StatusCode::UNAUTHORIZED
        || res.status() == reqwest::StatusCode::BAD_REQUEST
    {
        return Ok(Json(
            json!({ "ok": false, "connected": true, "error": "Linear refused this API key" }),
        )
        .into_response());
    }
    let body: serde_json::Value = res.json().await.unwrap_or_default();
    let viewer = &body["data"]["viewer"];
    if viewer.is_null() {
        let why = body["errors"][0]["message"]
            .as_str()
            .unwrap_or("Linear did not say who this key belongs to");
        return Ok(Json(json!({ "ok": false, "connected": true, "error": why })).into_response());
    }
    Ok(Json(json!({
        "ok": true,
        "connected": true,
        "name": viewer["name"],
        "email": viewer["email"],
        "organization": viewer["organization"]["name"],
        "url_key": viewer["organization"]["urlKey"],
    }))
    .into_response())
}
