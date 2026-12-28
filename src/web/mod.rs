use crate::auth::{Auth, Clock, Verdict};
use crate::config::{Config, Machine};
use crate::dispatch::{Attachment, AttachmentKind, Dispatch, Message as DispatchMessage};
use crate::folders::Folders;
use crate::followups::Source;
use crate::journal::{self, Journal, Who};
use crate::mesh::HostMesh;
use crate::onboarding::Onboarding;
use crate::phone::Phone;
use crate::secrets::Secrets;
use crate::sessions::{Fence, Launch, Sessions, Start};
use crate::settings::Settings;
use crate::snapshot;
use crate::state::{PortStatus, State};
use crate::term;
use crate::viewers::{Plan, Viewers};
use axum::extract::ws::{close_code, CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path as UrlPath, Request, State as AxState};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Form, Json, Router};
use axum_extra::extract::cookie::{Cookie, Key, SameSite, SignedCookieJar};
use base64::Engine;
use futures::{SinkExt, StreamExt};
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const COOKIE: &str = "yardbell_session";
pub const COOKIE_TTL_SECS: u64 = 2_592_000;
const APP_POLL: Duration = Duration::from_secs(50);
const HANDOFF_TTL: Duration = Duration::from_secs(30);
const HANDOFF_MAX: usize = 16;
pub const PAIRING_TTL: Duration = Duration::from_secs(300);
const PAIRING_MAX: usize = 4;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets/"]
struct Assets;

const BUILD_HEADER: &str = "x-yardbell-build";

// Open pages compare this with the build they loaded from and reload when it changes, so a
// restarted server never leaves a tab running page code that no longer matches it.
fn page_build() -> &'static str {
    static BUILD: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    BUILD.get_or_init(|| {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut names: Vec<_> = Assets::iter().collect();
        names.sort();
        let mut hasher = DefaultHasher::new();
        for name in names {
            name.hash(&mut hasher);
            if let Some(file) = Assets::get(&name) {
                file.metadata.sha256_hash().hash(&mut hasher);
            }
        }
        format!("{:016x}", hasher.finish())
    })
}

pub struct AppState {
    pub cfg_path: PathBuf,
    pub state: State,
    pub ports: Arc<dyn PortStatus + Send + Sync>,
    pub sessions: Sessions,
    pub onboarding: Arc<Onboarding>,
    pub host_mesh: HostMesh,
    pub folders: Folders,
    pub settings: Arc<Settings>,
    pub phone: Arc<Phone>,
    pub devices: Arc<crate::phone::devices::Devices>,
    pub dispatch: Arc<Dispatch>,
    pub usage: Arc<crate::usage::Usage>,
    pub triggers: Arc<crate::triggers::Triggers>,
    pub insights: Arc<crate::insights::Insights>,
    pub pipelines: Arc<crate::pipeline::Pipelines>,
    pub proposals: Arc<crate::proposals::Proposals>,
    pub auth: Auth,
    pub key: std::sync::RwLock<Key>,
    pub handoff: std::sync::Mutex<Vec<(String, Instant)>>,
    pub pairing: std::sync::Mutex<Vec<(String, Instant)>>,
    pub viewers: Viewers,
    pub worktrees: crate::worktrees::Worktrees,
    pub pulls: Arc<crate::pulls::Pulls>,
    pub awake: Arc<crate::awake::Awake>,
    pub stop: Arc<crate::stop::Stop>,
    pub hands: Arc<crate::agent_mode::Hands>,
    pub ai_pause: Arc<crate::stop::Stop>,
    pub fenced: Arc<crate::ai::fenced::Fenced>,
    pub wakes: Arc<crate::ai::wake::Wakes>,
    pub taken: Arc<crate::ai::takes::Taken>,
    pub answers: Arc<crate::ai::answers::Answers>,
    pub journal: Journal,
    pub automatic: Arc<crate::automatic::Automatic>,
    pub now: Arc<crate::now::kept::Kept>,
    pub reviews: Arc<crate::reviews::Reviews>,
    pub deploy_steps: Arc<crate::deploy_steps::DeploySteps>,
    pub todos: Arc<crate::todos::Todos>,
    tasks: std::sync::Mutex<HashMap<(String, String), String>>,
    installed: std::sync::Mutex<HashMap<String, (Instant, Vec<String>)>>,
    models: std::sync::Mutex<HashMap<(String, String), ListedModels>>,
    servers: tokio::sync::Mutex<Option<(Instant, Vec<crate::discover::Found>)>>,
    refresh: Refresh,
    pub(crate) updates: crate::about::Updates,
    started: Instant,
    started_at: u64,
    clock: Clock,
}

// Checks one machine again, or every machine when given none.
pub type Refresh =
    Arc<dyn Fn(Option<String>) -> futures::future::BoxFuture<'static, ()> + Send + Sync>;

pub struct Services {
    pub state: State,
    pub ports: Arc<dyn PortStatus + Send + Sync>,
    pub sessions: Sessions,
    pub onboarding: Arc<Onboarding>,
    pub host_mesh: HostMesh,
    pub folders: Folders,
    pub settings: Arc<Settings>,
    pub phone: Arc<Phone>,
    pub dispatch: Arc<Dispatch>,
    pub usage: Arc<crate::usage::Usage>,
    pub triggers: Arc<crate::triggers::Triggers>,
    pub insights: Arc<crate::insights::Insights>,
    pub pipelines: Arc<crate::pipeline::Pipelines>,
    pub proposals: Arc<crate::proposals::Proposals>,
    pub worktrees: crate::worktrees::Worktrees,
    pub pulls: Arc<crate::pulls::Pulls>,
    pub awake: Arc<crate::awake::Awake>,
    pub stop: Arc<crate::stop::Stop>,
    pub hands: Arc<crate::agent_mode::Hands>,
    pub ai_pause: Arc<crate::stop::Stop>,
    pub fenced: Arc<crate::ai::fenced::Fenced>,
    pub wakes: Arc<crate::ai::wake::Wakes>,
    pub taken: Arc<crate::ai::takes::Taken>,
    pub answers: Arc<crate::ai::answers::Answers>,
    pub journal: Journal,
    pub automatic: Arc<crate::automatic::Automatic>,
    pub now: Arc<crate::now::kept::Kept>,
    pub reviews: Arc<crate::reviews::Reviews>,
    pub deploy_steps: Arc<crate::deploy_steps::DeploySteps>,
    pub todos: Arc<crate::todos::Todos>,
    pub refresh: Refresh,
    pub releases: crate::about::Fetch,
}

fn announce_waiting(
    cfg_path: &std::path::Path,
    state: &State,
    phone: &Arc<Phone>,
    dispatch: &Arc<Dispatch>,
) {
    let cfg_path = cfg_path.to_path_buf();
    let (state, phone, chats) = (state.clone(), phone.clone(), Arc::downgrade(dispatch));
    let changed = state.clone();
    dispatch.on_withdrawn(Arc::new(move || changed.touch()));
    dispatch.on_waiting(Arc::new(move |id, first| {
        state.touch();
        let (Some(chats), Ok(cfg)) = (chats.upgrade(), Config::load(&cfg_path)) else {
            return;
        };
        if !first || !cfg.phone_notifications.dispatch {
            return;
        }
        let Some((title, waiting)) = chats.waiting_in(id) else {
            return;
        };
        let message = match waiting {
            1 => format!("1 step waits for you in {title}"),
            n => format!("{n} steps wait for you in {title}"),
        };
        phone.inbox.add(&[crate::phone::Push {
            title: "Dispatch".into(),
            message,
            tags: vec![],
            priority: 3,
            click: crate::phone::base_url(&cfg).map(|base| format!("{base}/dispatch?c={id}")),
        }]);
    }));
}

impl AppState {
    pub fn new(cfg_path: PathBuf, services: Services, cfg: &Config, clock: Clock) -> AppState {
        let Services {
            state,
            ports,
            sessions,
            onboarding,
            host_mesh,
            folders,
            settings,
            phone,
            dispatch,
            usage,
            triggers,
            insights,
            pipelines,
            proposals,
            worktrees,
            pulls,
            awake,
            stop,
            hands,
            ai_pause,
            fenced,
            wakes,
            taken,
            answers,
            journal,
            automatic,
            now,
            reviews,
            deploy_steps,
            todos,
            refresh,
            releases,
        } = services;
        let key = match Secrets::for_config(&cfg_path) {
            Ok(secrets) => cookie_key(cfg, &secrets),
            Err(e) => {
                tracing::warn!(error = %e, "every login cookie is refused until the key can be read");
                Key::generate()
            }
        };
        let devices = Arc::new(crate::phone::devices::Devices::load(
            cfg_path.with_file_name("devices.json"),
        ));
        announce_waiting(&cfg_path, &state, &phone, &dispatch);
        AppState {
            cfg_path,
            devices,
            state,
            ports,
            sessions,
            onboarding,
            host_mesh,
            folders,
            settings,
            phone,
            dispatch,
            usage,
            triggers,
            insights,
            pipelines,
            proposals,
            auth: Auth::new(cfg.passcode_hash.clone().unwrap_or_default(), clock.clone()),
            key: std::sync::RwLock::new(key),
            handoff: std::sync::Mutex::new(Vec::new()),
            pairing: std::sync::Mutex::new(Vec::new()),
            viewers: Viewers::default(),
            worktrees,
            pulls,
            awake,
            stop,
            hands,
            ai_pause,
            fenced,
            wakes,
            taken,
            answers,
            journal,
            automatic,
            now,
            reviews,
            deploy_steps,
            todos,
            tasks: std::sync::Mutex::new(HashMap::new()),
            installed: std::sync::Mutex::new(HashMap::new()),
            models: std::sync::Mutex::new(HashMap::new()),
            servers: tokio::sync::Mutex::new(None),
            refresh,
            updates: crate::about::Updates::new(releases, clock.clone()),
            started: clock(),
            started_at: now_secs(),
            clock,
        }
    }

    // Judged on the same plain path as the AI's step, so `//` or `/./` cannot miss the project.
    pub(crate) fn fence_for(&self, cfg: &Config, machine: &str, path: &str) -> Option<Fence> {
        let place = crate::ai::place::plain(path).unwrap_or_else(|| path.to_string());
        let ai =
            crate::agent_mode::mode_at(cfg, machine, Some(&place)) == crate::agent_mode::Mode::Ai;
        Fence::for_folder(&cfg.pull_requests, &label_of(path), path, ai)
    }

    // A mark that cannot be saved keeps the session out of the AI's hands while agents may merge,
    // which is the safe side, so the launch still counts. A fence that leaves main open is no mark:
    // the AI could push its work there without a pull request.
    pub(crate) fn mark_fenced(&self, machine: &str, name: &str, fence: Option<Fence>) {
        if !fence.is_some_and(|f| f.protect_main) {
            return;
        }
        if let Err(e) = self.fenced.mark(machine, name, chrono::Local::now()) {
            tracing::warn!(error = %e, session = %name, "could not mark the session as started behind the merge fence");
        }
    }

    // The task a session was started with, kept while Yardbell runs, so a move can start the same
    // task elsewhere.
    pub fn task_of(&self, machine: &str, name: &str) -> Option<String> {
        self.tasks
            .lock()
            .expect("tasks lock")
            .get(&(machine.to_string(), name.to_string()))
            .cloned()
    }

    pub fn remember_task(&self, machine: &str, name: &str, task: &str) {
        if task.trim().is_empty() {
            return;
        }
        self.tasks
            .lock()
            .expect("tasks lock")
            .insert((machine.to_string(), name.to_string()), task.to_string());
    }

    pub fn forget_installed(&self) {
        self.installed.lock().expect("installed lock").clear();
    }

    pub async fn installed_agents(
        &self,
        m: &Machine,
        agents: &[crate::agents::Agent],
    ) -> Result<Vec<String>, String> {
        let cached = self
            .installed
            .lock()
            .expect("installed lock")
            .get(&m.name)
            .filter(|(at, _)| at.elapsed() < INSTALLED_FOR)
            .map(|(_, names)| names.clone());
        if let Some(names) = cached {
            return Ok(names);
        }
        let names = self.sessions.installed_agents(m, agents).await?;
        self.installed
            .lock()
            .expect("installed lock")
            .insert(m.name.clone(), (Instant::now(), names.clone()));
        Ok(names)
    }

    pub fn config(&self) -> Result<Config, ApiError> {
        Config::load(&self.cfg_path)
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
    }

    pub fn secrets(&self) -> Result<Secrets, ApiError> {
        Secrets::for_config(&self.cfg_path)
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
    }

    pub async fn refresh(&self) {
        settle((self.refresh)(None)).await;
    }

    pub async fn check(&self, machine: &str) {
        settle((self.refresh)(Some(machine.to_string()))).await;
    }

    // An action changes one machine, and every open page shows it once that machine is checked
    // again, without waiting for the next poll or holding up the answer to the action.
    pub fn recheck(&self, machine: &str) {
        tokio::spawn((self.refresh)(Some(machine.to_string())));
    }

    pub fn jar(&self, headers: &HeaderMap) -> SignedCookieJar {
        SignedCookieJar::from_headers(headers, self.key.read().expect("key lock").clone())
    }
}

async fn settle(check: futures::future::BoxFuture<'static, ()>) {
    if tokio::time::timeout(Duration::from_secs(20), check)
        .await
        .is_err()
    {
        tracing::warn!("refresh did not finish within 20 seconds");
    }
}

pub fn cookie_key(cfg: &Config, secrets: &Secrets) -> Key {
    cfg.cookie_key(secrets)
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "every login cookie is refused until the key can be read");
            None
        })
        .and_then(|k| base64::engine::general_purpose::STANDARD.decode(k).ok())
        .filter(|bytes| bytes.len() >= 64)
        .map(|bytes| Key::from(&bytes))
        .unwrap_or_else(Key::generate)
}

#[derive(Clone, Copy)]
pub struct ClientIp(pub IpAddr);

pub fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn gateway(msg: String) -> ApiError {
        ApiError(StatusCode::BAD_GATEWAY, msg)
    }

    pub fn internal(msg: String) -> ApiError {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, msg)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        error(self.0, &self.1)
    }
}

pub fn page_host(headers: &HeaderMap) -> String {
    let raw = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let host = raw.rsplit_once(':').map(|(host, _)| host).unwrap_or(raw);
    if host.is_empty() {
        return "localhost".into();
    }
    host.to_string()
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn logged_in(jar: &SignedCookieJar) -> bool {
    jar.get(COOKIE)
        .and_then(|c| {
            c.value()
                .strip_prefix("v1:")
                .and_then(|t| t.parse::<u64>().ok())
        })
        .is_some_and(|issued| now_secs().saturating_sub(issued) < COOKIE_TTL_SECS)
}

fn wants_json(req: &Request) -> bool {
    let accept = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    req.method() != Method::GET || accept.contains("json") || req.uri().path() == "/state"
}

#[derive(Clone)]
pub struct DeviceAuth(pub String);

const SIGNED_OUT: &str = "this phone was signed out, pair it again";

type SignedOut = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

// The token is only checked when a socket opens, so an open socket of a revoked phone has to be
// closed when the revocation happens.
fn until_signed_out(app: &AppState, device: Option<Extension<DeviceAuth>>) -> SignedOut {
    match device {
        Some(Extension(DeviceAuth(id))) => Box::pin(app.devices.until_revoked(id)),
        None => Box::pin(std::future::pending()),
    }
}

fn signed_out_frame() -> Message {
    Message::Close(Some(CloseFrame {
        code: close_code::POLICY,
        reason: SIGNED_OUT.into(),
    }))
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

async fn guard(AxState(app): AxState<Arc<AppState>>, mut req: Request, next: Next) -> Response {
    let ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::from([127, 0, 0, 1]));
    req.extensions_mut().insert(ClientIp(ip));
    // Agents call /mcp without a browser cookie or Origin; the handler checks a bearer token.
    // A browser always sends Origin, so a page on another site is still turned away here.
    if req.uri().path() == "/mcp" {
        if req.headers().contains_key(header::ORIGIN) && !term::origin_ok(req.headers()) {
            return error(StatusCode::FORBIDDEN, "request came from another site");
        }
        return next.run(req).await;
    }
    // A webhook comes from another system with its own token, checked by its handler.
    if req.uri().path().starts_with("/hooks/pipeline/") {
        return next.run(req).await;
    }
    // A sign-in comes back here from another site; the handler checks its state.
    if req.method() == Method::GET && req.uri().path() == "/oauth/mcp/callback" {
        return next.run(req).await;
    }
    if let Some(token) = bearer(req.headers()) {
        match app.devices.check(token, now_secs()) {
            Some(id) => {
                req.extensions_mut().insert(DeviceAuth(id));
                return next.run(req).await;
            }
            None if !logged_in(&app.jar(req.headers())) => {
                return error(StatusCode::UNAUTHORIZED, SIGNED_OUT);
            }
            None => {}
        }
    }
    let native_entry = req.method() == Method::POST
        && (req.uri().path().starts_with("/app/pair/") || req.uri().path() == "/app/sign-in");
    if native_entry {
        if req.headers().contains_key(header::ORIGIN) && !term::origin_ok(req.headers()) {
            return error(StatusCode::FORBIDDEN, "request came from another site");
        }
    } else if req.method() != Method::GET && !term::origin_ok(req.headers()) {
        return error(
            StatusCode::FORBIDDEN,
            "request did not come from the Yardbell page",
        );
    }
    let path = req.uri().path();
    let public_handoff = (req.method() == Method::GET
        && (path.starts_with("/app/handoff/") || path == "/app/hello" || path == "/app/servers"))
        || (req.method() == Method::POST
            && (path.starts_with("/app/pair/") || path == "/app/sign-in"));
    if path == "/login"
        || path == "/style.css"
        || path == "/favicon.svg"
        || path == "/theme.js"
        || public_handoff
        || logged_in(&app.jar(req.headers()))
    {
        return next.run(req).await;
    }
    if wants_json(&req) {
        return error(StatusCode::UNAUTHORIZED, "log in first");
    }
    (StatusCode::FOUND, [(header::LOCATION, "/login")]).into_response()
}

async fn for_the_person(req: Request, next: Next) -> Response {
    let who = match req.uri().path().starts_with("/hooks/pipeline/") {
        true => Who::OutsideTool,
        false => Who::You,
    };
    journal::acting(who, next.run(req)).await
}

pub fn asset(name: &str) -> Response {
    let Some(file) = Assets::get(name) else {
        return error(StatusCode::NOT_FOUND, "not found");
    };
    let mime = match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        file.data.into_owned(),
    )
        .into_response()
}

pub const MONACO: &str = "vendor/monaco-0.55.1";

const APP_API: u32 = 1;

const APP_INDEX: &str = "app/index.html";

fn app_built() -> bool {
    Assets::get(APP_INDEX).is_some()
}

// The React app, built by `npm run build` in web/ into assets/app. Its own routes all load the one
// page; the files Vite names by their hash under assets/ never change, so they can be kept.
fn app_page(path: &str) -> Response {
    let unsafe_path = path.starts_with('/')
        || path.contains(['\\', '\0'])
        || path.split('/').any(|p| p == ".." || p == ".");
    if !unsafe_path && !path.is_empty() {
        let name = format!("app/{path}");
        if Assets::get(&name).is_some() {
            let mut res = asset(&name);
            if path.starts_with("assets/") {
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("private, max-age=31536000, immutable"),
                );
            }
            return res;
        }
        if path.starts_with("assets/") {
            return error(StatusCode::NOT_FOUND, "not found");
        }
    }
    if !app_built() {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "this build of Yardbell has no web app: run npm run build in web/ and build again",
        );
    }
    asset(APP_INDEX)
}

// The folder carries Monaco's version, so its files never change under a URL and can be kept.
fn monaco(path: &str) -> Response {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains(['\\', '\0'])
        || path.split('/').any(|p| p == ".." || p == ".")
    {
        return error(StatusCode::NOT_FOUND, "not found");
    }
    let mut res = asset(&format!("{MONACO}/{path}"));
    if res.status() == StatusCode::OK {
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, max-age=31536000, immutable"),
        );
    }
    res
}

pub fn router(app: Arc<AppState>) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async {
                if app_built() {
                    Redirect::to("/ui/").into_response()
                } else {
                    asset("dashboard.html")
                }
            }),
        )
        .route("/classic", get(|| async { asset("dashboard.html") }))
        .route("/ui", get(|| async { Redirect::permanent("/ui/") }))
        .route("/ui/", get(|| async { app_page("") }))
        .route(
            "/ui/{*path}",
            get(|path: UrlPath<String>| async move { app_page(&path.0) }),
        )
        .route("/login", get(|| async { asset("login.html") }).post(login))
        .route("/logout", post(logout))
        .route("/app/handoff", post(handoff_new))
        .route("/app/handoff/{code}", get(handoff_redeem))
        .route("/app/pair/{code}", post(pair_redeem))
        .route("/app/sign-in", post(app_sign_in))
        .route("/app/notifications", get(app_notifications))
        .route("/app/hello", get(app_hello))
        .route("/app/servers", get(app_servers))
        .route("/app/about", get(app_about))
        .route("/app/about/updates", get(app_updates))
        .route("/style.css", get(|| async { asset("style.css") }))
        .route("/favicon.svg", get(|| async { asset("favicon.svg") }))
        .route("/theme.js", get(|| async { asset("theme.js") }))
        .route("/side.js", get(|| async { asset("side.js") }))
        .route("/dashboard.js", get(|| async { asset("dashboard.js") }))
        .route("/board.js", get(|| async { asset("board.js") }))
        .route(
            "/vendor/lit-html/lit-html.js",
            get(|| async { asset("vendor/lit-html/lit-html.js") }),
        )
        .route(
            "/vendor/lit-html/directive.js",
            get(|| async { asset("vendor/lit-html/directive.js") }),
        )
        .route(
            "/vendor/lit-html/directive-helpers.js",
            get(|| async { asset("vendor/lit-html/directive-helpers.js") }),
        )
        .route(
            "/vendor/lit-html/directives/repeat.js",
            get(|| async { asset("vendor/lit-html/directives/repeat.js") }),
        )
        .route(
            "/vendor/monaco-0.55.1/{*path}",
            get(|UrlPath(path): UrlPath<String>| async move { monaco(&path) }),
        )
        .route("/editor.js", get(|| async { asset("editor.js") }))
        .route("/nav.js", get(|| async { asset("nav.js") }))
        .route("/machines.js", get(|| async { asset("machines.js") }))
        .route("/shell.js", get(|| async { asset("shell.js") }))
        .route("/strip.js", get(|| async { asset("strip.js") }))
        .route("/stats.js", get(|| async { asset("stats.js") }))
        .route("/usage.js", get(|| async { asset("usage.js") }))
        .route("/palette.js", get(|| async { asset("palette.js") }))
        .route("/tree.js", get(|| async { asset("tree.js") }))
        .route("/live.js", get(|| async { asset("live.js") }))
        .route("/newsession.js", get(|| async { asset("newsession.js") }))
        .route("/state", get(state_json))
        .route("/state/live", get(state_live))
        .route("/workspace", get(|| async { asset("workspace.html") }))
        .route("/workspace.js", get(|| async { asset("workspace.js") }))
        .route(
            "/workspace-side.js",
            get(|| async { asset("workspace-side.js") }),
        )
        .route(
            "/workspace-changes.js",
            get(|| async { asset("workspace-changes.js") }),
        )
        .route("/highlight.js", get(|| async { asset("highlight.js") }))
        .route("/voice-keys.js", get(|| async { asset("voice-keys.js") }))
        .route("/dispatch", get(|| async { asset("dispatch.html") }))
        .route("/pipeline", get(|| async { asset("pipeline.html") }))
        .route("/dispatch.js", get(|| async { asset("dispatch.js") }))
        .route("/pipeline.js", get(|| async { asset("pipeline.js") }))
        .route("/proposals", get(|| async { asset("proposals.html") }))
        .route("/proposals.js", get(|| async { asset("proposals.js") }))
        .route(
            "/pipeline-canvas.js",
            get(|| async { asset("pipeline-canvas.js") }),
        )
        .route("/composer.js", get(|| async { asset("composer.js") }))
        .route("/voice.js", get(|| async { asset("voice.js") }))
        .route("/attachments.js", get(|| async { asset("attachments.js") }))
        .route("/markdown.js", get(|| async { asset("markdown.js") }))
        .route("/dispatch/conversations", get(dispatch_list))
        .route("/dispatch/conversations/{id}", get(dispatch_get))
        .route(
            "/dispatch/conversations/{id}/attachments/{file}",
            get(dispatch_attachment),
        )
        .route("/dispatch/conversations/{id}/stop", post(dispatch_stop))
        .route("/dispatch/conversations/{id}/delete", post(dispatch_delete))
        .route("/dispatch/clear", post(dispatch_clear))
        .route(
            "/dispatch/tasks",
            get(dispatch_tasks).post(dispatch_save_task),
        )
        .route("/dispatch/tasks/delete", post(dispatch_delete_task))
        .route("/dispatch/tasks/restore", post(dispatch_restore_tasks))
        .route(
            "/dispatch/memory",
            get(dispatch_memory).post(dispatch_change_memory),
        )
        .route(
            "/dispatch-tasks.js",
            get(|| async { asset("dispatch-tasks.js") }),
        )
        .route("/dispatch/tasks/history", get(dispatch_task_history))
        .route("/dispatch/tasks/diff", get(dispatch_task_diff))
        .route(
            "/dispatch/tasks/versions/restore",
            post(dispatch_restore_task_version),
        )
        .route("/dispatch/usage", get(dispatch_usage))
        .route("/dispatch/runs-on", get(dispatch_runs_on))
        .route("/dispatch/agents", get(dispatch_agents))
        .route("/dispatch/usage/refresh", post(dispatch_usage_refresh))
        .route("/api/usage/stats", get(usage_stats))
        .route(
            "/dispatch/conversations/{id}/actions",
            post(dispatch_decide_all),
        )
        .route(
            "/dispatch/conversations/{id}/actions/{action}",
            post(dispatch_decide),
        )
        .route(
            "/dispatch/conversations/{id}/groups/{group}",
            post(dispatch_decide_group),
        )
        .route("/dispatch/reviews", post(dispatch_review_session))
        .route(
            "/dispatch/conversations/{id}/reviews",
            post(dispatch_request_review),
        )
        .route(
            "/dispatch/conversations/{id}/reviews/{card}",
            post(dispatch_review_outcome),
        )
        .route(
            "/dispatch/conversations/{id}/answers",
            post(dispatch_answer),
        )
        .route(
            "/dispatch-review.js",
            get(|| async { asset("dispatch-review.js") }),
        )
        .route(
            "/dispatch-group.js",
            get(|| async { asset("dispatch-group.js") }),
        )
        .route(
            "/dispatch-progress.js",
            get(|| async { asset("dispatch-progress.js") }),
        )
        .route("/sessions/{machine}/{name}/keys", post(session_keys))
        .route(
            "/sessions/{machine}/{name}/text",
            post(session_text).layer(DefaultBodyLimit::max(TEXT_LIMIT)),
        )
        .route(
            "/dispatch/ask",
            post(dispatch_ask).layer(DefaultBodyLimit::max(ASK_LIMIT)),
        )
        .route(
            "/dispatch/transcribe",
            post(dispatch_transcribe).layer(DefaultBodyLimit::max(crate::voice::AUDIO_MAX)),
        )
        .route(
            "/mcp",
            post(crate::mcp::handle).get(|| async { StatusCode::METHOD_NOT_ALLOWED }),
        )
        .route("/sessions", post(new_session))
        .route("/sessions/{machine}/{name}/stop", post(stop_session))
        .route("/refresh", post(refresh_now))
        .route("/machines/{machine}/shell", post(open_shell))
        .route("/sessions/{machine}/{pid}/move-to-tmux", post(move_to_tmux))
        .route("/sessions/{machine}/{pid}/stop-process", post(stop_process))
        .route(
            "/sessions/{machine}/{name}/host-terminal",
            post(host_terminal),
        )
        .route("/ended/{id}/forget", post(forget))
        .route("/mesh/on", post(mesh_on))
        .route("/machines/{machine}/browse", get(browse))
        .route("/machines/{machine}/agents", get(installed_agents))
        .route("/api/agents/catalog", get(agent_catalog))
        .route("/api/agents/{name}/install", post(install_agent))
        .route("/machines/{machine}/models", get(agent_models))
        .route("/machines/{machine}/recent/forget", post(forget_recent))
        .route("/machines/{machine}/branches", get(branches))
        .route("/term.js", get(|| async { asset("term.js") }))
        .route("/term-agent.js", get(|| async { asset("term-agent.js") }))
        .route("/term-themes.js", get(|| async { asset("term-themes.js") }))
        .route(
            "/term-compose.js",
            get(|| async { asset("term-compose.js") }),
        )
        .route("/add", get(|| async { asset("add.html") }))
        .route("/add.js", get(|| async { asset("add.js") }))
        .route("/onboarding/peers", get(onboarding_peers))
        .route("/onboarding/aliases", get(onboarding_aliases))
        .route("/onboarding/browse", get(onboarding_browse))
        .route("/onboarding/{step}", post(onboarding_step))
        .route("/machines/{name}/remove", post(remove_machine))
        .route(
            "/term/{machine}/{name}",
            get(|| async { asset("term.html") }),
        )
        .route("/term/{machine}/{name}/ws", get(term_ws))
        .route("/settings", get(|| async { asset("settings.html") }))
        .route("/settings.js", get(|| async { asset("settings.js") }))
        .merge(settings_api::routes())
        .merge(voice_api::routes())
        .merge(review_api::routes())
        .merge(changes_api::routes())
        .merge(scan_api::routes())
        .merge(pulls_api::routes())
        .merge(triggers_api::routes())
        .merge(stop_api::routes())
        .merge(worktrees_api::routes())
        .merge(insights_api::routes())
        .merge(diagrams_api::routes())
        .merge(pipeline_api::routes())
        .merge(connectors_api::routes())
        .merge(mcp_auth_api::routes())
        .merge(proposals_api::routes())
        .merge(followups_api::routes())
        .merge(now_api::routes())
        .merge(reviews_api::routes())
        .merge(projects_api::routes())
        .merge(todos_api::routes())
        .merge(agent_mode_api::routes())
        .merge(ai_pause_api::routes())
        .merge(ai_api::routes())
        .merge(ai_takes::routes())
        .merge(files_api::routes())
        .merge(activity_api::routes())
        .merge(deploy_steps_api::routes())
        .merge(term_api::routes())
        .layer(middleware::from_fn(for_the_person))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

#[derive(Deserialize)]
struct LoginForm {
    passcode: String,
}

async fn login(
    AxState(app): AxState<Arc<AppState>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Response {
    match app.auth.verify(&form.passcode, ip) {
        Verdict::Locked => error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many attempts, try again in 5 minutes",
        ),
        Verdict::Wrong => error(StatusCode::UNAUTHORIZED, "wrong passcode"),
        Verdict::Ok => (
            app.jar(&headers).add(login_cookie()),
            Json(json!({ "ok": true })),
        )
            .into_response(),
    }
}

fn session_cookie() -> Cookie<'static> {
    Cookie::build((COOKIE, format!("v1:{}", now_secs())))
        .http_only(true)
        .same_site(SameSite::Strict)
        .path("/")
        .build()
}

fn login_cookie() -> Cookie<'static> {
    let mut cookie = session_cookie();
    cookie.set_max_age(time::Duration::seconds(COOKIE_TTL_SECS as i64));
    cookie
}

fn random_code(len: usize) -> String {
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(len)
        .map(char::from)
        .collect()
}

pub fn new_pairing(app: &AppState) -> String {
    let code = random_code(32);
    let mut codes = app.pairing.lock().expect("pairing lock");
    codes.push((code.clone(), (app.clock)()));
    if codes.len() > PAIRING_MAX {
        codes.remove(0);
    }
    code
}

// A paired phone gets the same login a passcode gives. The code works once, for five minutes.
async fn pair_redeem(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(code): UrlPath<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Ok(device) = device_name(&body) else {
        return error(
            StatusCode::BAD_REQUEST,
            "send a JSON body like {\"device\": \"name\"}",
        );
    };
    let now = (app.clock)();
    let issued = {
        let mut codes = app.pairing.lock().expect("pairing lock");
        codes
            .iter()
            .position(|(c, _)| *c == code)
            .map(|i| codes.remove(i).1)
    };
    if !issued.is_some_and(|at| now.saturating_duration_since(at) <= PAIRING_TTL) {
        return error(
            StatusCode::UNAUTHORIZED,
            "this pairing code is used or expired, show a new one in Settings",
        );
    }
    let Some(name) = device else {
        return (
            app.jar(&headers).add(login_cookie()),
            Json(json!({ "ok": true })),
        )
            .into_response();
    };
    match app.devices.issue(&name, now_secs()) {
        Ok((view, token)) => {
            app.settings
                .log("devices", &format!("Paired the phone {}", view.name));
            Json(json!({ "ok": true, "token": token, "device": view })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

fn device_name(body: &[u8]) -> Result<Option<String>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Body {
        device: Option<String>,
    }
    if body.is_empty() {
        return Ok(None);
    }
    serde_json::from_slice::<Body>(body).map(|b| b.device)
}

#[derive(Deserialize)]
struct AppSignIn {
    passcode: String,
    device: String,
}

async fn app_sign_in(
    AxState(app): AxState<Arc<AppState>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(form): Json<AppSignIn>,
) -> Response {
    match app.auth.verify(&form.passcode, ip) {
        Verdict::Locked => error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many attempts, try again in 5 minutes",
        ),
        Verdict::Wrong => error(StatusCode::UNAUTHORIZED, "wrong passcode"),
        Verdict::Ok => match app.devices.issue(&form.device, now_secs()) {
            Ok((view, token)) => {
                app.settings
                    .log("devices", &format!("Paired the phone {}", view.name));
                Json(json!({ "ok": true, "token": token, "device": view })).into_response()
            }
            Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        },
    }
}

async fn handoff_new(AxState(app): AxState<Arc<AppState>>) -> Response {
    let code = random_code(32);
    let mut codes = app.handoff.lock().expect("handoff lock");
    codes.push((code.clone(), (app.clock)()));
    if codes.len() > HANDOFF_MAX {
        codes.remove(0);
    }
    Json(json!({ "code": code })).into_response()
}

async fn handoff_redeem(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(code): UrlPath<String>,
    headers: HeaderMap,
) -> Response {
    let now = (app.clock)();
    let issued = {
        let mut codes = app.handoff.lock().expect("handoff lock");
        codes
            .iter()
            .position(|(c, _)| *c == code)
            .map(|i| codes.remove(i).1)
    };
    if !issued.is_some_and(|at| now.saturating_duration_since(at) <= HANDOFF_TTL) {
        return (StatusCode::FOUND, [(header::LOCATION, "/login")]).into_response();
    }
    (
        // The app's webview writes a cookie that has an expiry to disk in plain
        // text, and it signs in again with a fresh handoff on every launch.
        app.jar(&headers).add(session_cookie()),
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        r#"<!doctype html><meta charset="utf-8"><meta name="color-scheme" content="light dark"><meta http-equiv="refresh" content="0;url=/"><style>html{background:#ffffff}@media (prefers-color-scheme: dark){html{background:#0a0a0b}}</style><script>location.replace("/")</script>"#,
    )
        .into_response()
}

async fn logout(AxState(app): AxState<Arc<AppState>>, headers: HeaderMap) -> Response {
    let jar = app.jar(&headers).remove(Cookie::build(COOKIE).path("/"));
    (jar, Json(json!({ "ok": true }))).into_response()
}

#[derive(serde::Serialize)]
struct StateReply {
    #[serde(flatten)]
    view: crate::state::StateView,
    problems: Vec<crate::health::Problem>,
    keep_awake: crate::awake::Status,
    projects: Vec<crate::projects::Project>,
    stop: Option<crate::stop::Stopped>,
    ai: agent_mode_api::AiView,
    // Follow-ups in the list of the Proposals page; only urgent ones count on its badge.
    follow_ups: usize,
    now: usize,
    #[serde(skip_serializing_if = "is_zero")]
    now_ended: usize,
    todos: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

async fn state_json(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Query(knows): axum::extract::Query<now_api::Knows>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let mut view = app
        .state
        .view(&cfg, app.ports.as_ref(), &page_host(&headers));
    deploy_steps_api::with_steps(&app, &mut view);
    view.mesh = Some(app.host_mesh.check(&cfg).await);
    view.server = Some(server_view(&cfg));
    let noticed = followups_api::counts(&app, &view);
    view.proposals = app.proposals.waiting() + noticed.urgent;
    view.waiting = app.dispatch.waiting();
    view.runs_waiting = app.pipelines.waiting_for_person();
    view.reviews_waiting = reviews_api::waiting_for_person(&app);
    with_reviews(&app, &mut view);
    let lines = agent_mode_api::with_drivers(&app, &cfg, &mut view);
    let (now, now_ended) = now_api::count(&app, &cfg, &view, &knows);
    let projects = projects_api::group(&cfg, &view);
    let deploy_steps = deploy_steps_api::of_sessions(&app, &view);
    let reply = StateReply {
        view,
        problems: app.state.problems(),
        keep_awake: app.awake.status(),
        projects,
        stop: app.stop.now(),
        ai: agent_mode_api::ai_view(&cfg, app.ai_pause.now()),
        follow_ups: noticed.listed,
        now,
        now_ended,
        todos: app.todos.list().iter().filter(|t| t.open()).count(),
    };
    let mut reply = serde_json::to_value(reply)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    name_finished(&app, &mut reply);
    deploy_steps_api::on_sessions(&mut reply, &deploy_steps);
    agent_mode_api::with_lines(&mut reply, &lines);
    Ok(([(BUILD_HEADER, page_build())], Json(reply)).into_response())
}

// A session without a pull request only looks idle, so one that did its task is marked.
fn name_finished(app: &AppState, reply: &mut Value) {
    let finished = app.dispatch.finished();
    for s in reply["sessions"].as_array_mut().into_iter().flatten() {
        let quiet = s["activity"] == "idle" && s["stopped"].is_null() && s["pull"].is_null();
        if quiet && s["id"].as_str().is_some_and(|id| finished.contains(id)) {
            s["finished"] = json!(true);
        }
    }
}

fn with_reviews(app: &AppState, view: &mut crate::state::StateView) {
    let running: std::collections::HashSet<(String, String)> = view
        .sessions
        .iter()
        .filter_map(|s| Some((s.machine.clone(), s.tmux.clone()?)))
        .collect();
    let alive =
        |machine: &str, name: &str| running.contains(&(machine.to_string(), name.to_string()));
    let mut marks = app.dispatch.review_marks(&alive);
    marks.extend(app.reviews.marks());
    for s in &mut view.sessions {
        s.review = crate::dispatch::review_mark_for(&marks, &s.machine, &s.path, &s.branch)
            .and_then(|m| serde_json::to_value(m).ok());
    }
}

const LIVE_SETTLE: Duration = Duration::from_millis(100);

async fn state_live(
    AxState(app): AxState<Arc<AppState>>,
    device: Option<Extension<DeviceAuth>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if device.is_none() && !term::origin_ok(&headers) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "origin does not match host".into(),
        ));
    }
    let changes = app.state.changes();
    let signed_out = until_signed_out(&app, device);
    Ok(ws.on_upgrade(move |socket| live(socket, changes, signed_out)))
}

// Tells an open page that the state changed, and the page fetches /state as it always did. The
// machines of one poll finish close together, so a short pause lets one message cover them.
async fn live(
    mut socket: WebSocket,
    mut changes: tokio::sync::watch::Receiver<u64>,
    mut signed_out: SignedOut,
) {
    loop {
        tokio::select! {
            _ = &mut signed_out => {
                let _ = socket.send(signed_out_frame()).await;
                return;
            }
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
                tokio::time::sleep(LIVE_SETTLE).await;
                let version = *changes.borrow_and_update();
                if socket.send(Message::Text(version.to_string().into())).await.is_err() {
                    return;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

async fn app_hello(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let server = server_view(&app.config()?);
    Ok(
        Json(json!({ "app": "yardbell", "machine": server.machine, "address": server.address }))
            .into_response(),
    )
}

async fn app_about(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let server = server_view(&app.config()?);
    let version = crate::about::VERSION;
    Ok(Json(json!({
        "api": APP_API,
        "version": version,
        "build": page_build(),
        "machine": server.machine,
        "address": server.address,
        "os": crate::about::os_name(),
        "arch": std::env::consts::ARCH,
        "container": crate::about::in_container(),
        "started_at": app.started_at,
        "uptime_secs": (app.clock)().saturating_duration_since(app.started).as_secs(),
        "config": app.cfg_path,
        "state": crate::cli::state_dir(),
        "links": {
            "release": crate::about::release_notes(version),
            "changelog": crate::about::changelog(),
            "docs": crate::about::docs(version),
        },
    }))
    .into_response())
}

async fn app_updates(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(app.updates.check(crate::about::VERSION).await).into_response()
}

const SERVERS_FOR: Duration = Duration::from_secs(60);

// Lets the apps offer the servers on the mesh, so signing in takes only the passcode. Each
// probe is a request to a mesh peer, so the list is kept a minute and built by one caller at a
// time.
async fn app_servers(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let mut cache = app.servers.lock().await;
    if let Some((_, list)) = cache.as_ref().filter(|(at, _)| at.elapsed() < SERVERS_FOR) {
        return Ok(Json(list.clone()).into_response());
    }
    let mut ips: Vec<String> = cfg
        .machines
        .iter()
        .filter_map(|m| m.mesh_ip.clone())
        .collect();
    if let Ok(peers) = app
        .onboarding
        .list_peers(crate::mesh::host_provider(&cfg))
        .await
    {
        ips.extend(peers.into_iter().filter(|p| p.online).map(|p| p.ip));
    }
    let own = server_view(&cfg);
    let mut found = crate::discover::probe_all(crate::discover::addresses(ips, cfg.port)).await;
    found.push(crate::discover::Found {
        machine: own.machine,
        address: own.address,
    });
    let list = crate::discover::dedupe(found);
    *cache = Some((Instant::now(), list.clone()));
    Ok(Json(list).into_response())
}

// The address other machines and phones use, which is not always the one this page was opened at.
fn server_view(cfg: &Config) -> crate::state::ServerView {
    let address = crate::phone::base_url(cfg)
        .and_then(|url| url.strip_prefix("http://").map(str::to_string))
        .unwrap_or_else(|| format!("localhost:{}", cfg.port));
    let machine = cfg.host().map(|m| m.name.clone()).unwrap_or_else(hostname);
    crate::state::ServerView {
        machine,
        address,
        version: crate::about::VERSION.into(),
    }
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "this machine".into())
}

fn runs_on(app: &AppState) -> crate::config::RunsOn {
    app.config()
        .map(|cfg| cfg.dispatch.runs_on)
        .unwrap_or_default()
}

// The agent new conversations start on, and the model each agent runs with. A conversation keeps
// the agent it started on and takes that agent's model at every turn.
async fn dispatch_runs_on(AxState(app): AxState<Arc<AppState>>) -> Response {
    let cfg = app.config().ok();
    let settings = cfg.as_ref().map(|c| c.dispatch.clone()).unwrap_or_default();
    let label = |runs_on: crate::config::RunsOn| {
        cfg.as_ref()
            .and_then(|c| c.agent(runs_on.name()))
            .map(|a| a.display())
            .unwrap_or_else(|| runs_on.label().to_string())
    };
    let others = cfg.iter().flat_map(|c| c.agents());
    let others = others.filter(|a| crate::dispatch::start_command(a).is_some());
    let agents: serde_json::Map<String, Value> = crate::config::RunsOn::CONFIRMED
        .into_iter()
        .chain(others.filter_map(|a| crate::config::RunsOn::named(&a.name)))
        .map(|r| {
            let agent = json!({ "label": label(r), "model": settings.model_for(r) });
            (r.name().to_string(), agent)
        })
        .collect();
    let runs_on = settings.runs_on;
    let voice_input = cfg
        .as_ref()
        .is_some_and(|c| c.voice.input != crate::config::VoiceInput::Off);
    let voice_mode = cfg.as_ref().map(|c| c.voice.mode).unwrap_or_default();
    Json(json!({
        "runs_on": runs_on,
        "label": label(runs_on),
        "model": settings.model_for(runs_on),
        "agents": agents,
        "voice_input": voice_input,
        "voice_mode": voice_mode,
    }))
    .into_response()
}

// The agents Dispatch can run on where Yardbell runs, asked of the machine each time so that one
// installed or removed a moment ago is right.
async fn dispatch_agents(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let found = app.dispatch.agents(&cfg.agents(), &cfg.dispatch).await;
    let found = found.map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(found).into_response())
}

async fn dispatch_transcribe(
    AxState(app): AxState<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/webm")
        .to_string();
    let runner = app.dispatch.runner();
    let text = crate::voice::transcribe(
        runner.as_ref(),
        &cfg.voice,
        &crate::voice::ModelStore::default(),
        &app.secrets()?,
        &body,
        &mime,
    )
    .await
    .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({ "text": text })).into_response())
}

// The Claude figures and Dispatch's Codex figures as before, with every agent on this machine in
// `providers`, each saying why it has no figures when it has none.
fn usage_card(app: &AppState) -> Value {
    let mut card = app.dispatch.usage_card(runs_on(app));
    card["providers"] = json!(app.usage.providers(&app.dispatch));
    card
}

async fn dispatch_usage(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(usage_card(&app)).into_response()
}

async fn dispatch_usage_refresh(AxState(app): AxState<Arc<AppState>>) -> Response {
    app.usage.refresh_now(&app.dispatch).await;
    Json(usage_card(&app)).into_response()
}

#[derive(Deserialize)]
struct UsageStatsQuery {
    #[serde(default)]
    provider: String,
    days: Option<u32>,
}

async fn usage_stats(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<UsageStatsQuery>,
) -> Response {
    let Some(only) = crate::usage::stats::Provider::parse(&q.provider) else {
        return error(StatusCode::BAD_REQUEST, "provider is all, claude or codex");
    };
    let days = q.days.unwrap_or(30).clamp(1, 365);
    let stats = app.usage.stats();
    match tokio::task::spawn_blocking(move || stats.report(only, days, chrono::Local::now())).await
    {
        Ok(report) => Json(report).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn dispatch_memory(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(app.dispatch.memory().view()).into_response()
}

async fn dispatch_change_memory(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<crate::dispatch::MemoryChange>,
) -> Result<Response, ApiError> {
    app.dispatch
        .memory()
        .apply(&req, crate::dispatch::By::You)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    app.settings
        .log("memory", "Changed what Dispatch remembers about you");
    Ok(Json(app.dispatch.memory().view()).into_response())
}

async fn dispatch_tasks(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(app.dispatch.tasks()).into_response()
}

#[derive(Deserialize)]
struct TaskInput {
    name: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    replacing: Option<String>,
}

async fn dispatch_save_task(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<TaskInput>,
) -> Result<Response, ApiError> {
    let tasks = app
        .dispatch
        .save_task(&req.name, &req.text, req.replacing.as_deref())
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let name = req.name.trim();
    app.settings.log("tasks", &format!("Saved the task {name}"));
    Ok(Json(tasks).into_response())
}

async fn dispatch_restore_tasks(
    AxState(app): AxState<Arc<AppState>>,
) -> Result<Response, ApiError> {
    let tasks = app
        .dispatch
        .restore_default_tasks()
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    app.settings.log("tasks", "Brought back the built-in tasks");
    Ok(Json(tasks).into_response())
}

async fn dispatch_delete_task(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<TaskInput>,
) -> Result<Response, ApiError> {
    let tasks = app
        .dispatch
        .delete_task(&req.name)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    app.settings
        .log("tasks", &format!("Deleted the task {}", req.name));
    Ok(Json(tasks).into_response())
}

#[derive(Deserialize)]
struct TaskQuery {
    name: String,
    #[serde(default)]
    from: u32,
    #[serde(default)]
    to: u32,
}

async fn dispatch_task_history(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<TaskQuery>,
) -> Result<Response, ApiError> {
    let history = app
        .dispatch
        .task_history(&q.name)
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e))?;
    Ok(Json(history).into_response())
}

async fn dispatch_task_diff(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<TaskQuery>,
) -> Result<Response, ApiError> {
    let parts = app
        .dispatch
        .task_diff(&q.name, q.from, q.to)
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e))?;
    Ok(Json(json!({ "name": q.name, "from": q.from, "to": q.to, "parts": parts })).into_response())
}

#[derive(Deserialize)]
struct RestoreVersion {
    name: String,
    version: u32,
}

async fn dispatch_restore_task_version(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<RestoreVersion>,
) -> Result<Response, ApiError> {
    let tasks = app
        .dispatch
        .restore_task_version(&req.name, req.version)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let text = format!(
        "Went back to version {} of the task {}",
        req.version, req.name
    );
    app.settings.log("tasks", &text);
    let history = app
        .dispatch
        .task_history(&req.name)
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "tasks": tasks, "history": history })).into_response())
}

#[derive(Deserialize)]
struct KeysInput {
    keys: String,
}

fn plain_keys(keys: &str) -> Result<(), ApiError> {
    if keys.is_empty() || keys.chars().count() > 8 || keys.chars().any(char::is_control) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "keys must be up to 8 plain characters".into(),
        ));
    }
    Ok(())
}

async fn session_keys(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((machine, name)): UrlPath<(String, String)>,
    Json(req): Json<KeysInput>,
) -> Result<Response, ApiError> {
    plain_keys(&req.keys)?;
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    app.state.hand_on(&m.name, &name);
    app.answered(&m.name, &name, &req.keys);
    app.sessions
        .send_keys(&m, &name, &req.keys)
        .await
        .map_err(ApiError::gateway)?;
    app.recheck(&m.name);
    Ok(Json(json!({ "ok": true })).into_response())
}

const TEXT_LIMIT: usize = 256 * 1024;

#[derive(Deserialize)]
struct TextInput {
    text: String,
    #[serde(default)]
    enter: bool,
}

async fn session_text(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((machine, name)): UrlPath<(String, String)>,
    Json(req): Json<TextInput>,
) -> Result<Response, ApiError> {
    if req.text.trim().is_empty() || req.text.contains('\0') {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "there is no text to send".into(),
        ));
    }
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let known = app
        .state
        .snapshot(&m.name)
        .unwrap_or_default()
        .sessions
        .iter()
        .any(|s| s.tmux.as_deref() == Some(name.as_str()));
    if !known {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!(
                "{name} is not a session Yardbell can type into on {}",
                m.name
            ),
        ));
    }
    app.state.hand_on(&m.name, &name);
    app.sent_text(&m.name, &name, &req.text, req.enter);
    app.sessions
        .paste(&m, &name, &req.text, req.enter)
        .await
        .map_err(|e| ApiError::gateway(format!("could not send to {name}: {e}")))?;
    app.recheck(&m.name);
    Ok(Json(json!({ "ok": true, "entered": req.enter })).into_response())
}

async fn dispatch_list(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(app.dispatch.list()).into_response()
}

fn conversation_id(id: &str) -> Result<&str, ApiError> {
    if crate::dispatch::valid_id(id) {
        return Ok(id);
    }
    Err(ApiError(
        StatusCode::NOT_FOUND,
        "no such conversation".into(),
    ))
}

#[derive(Deserialize)]
struct DispatchGetQuery {
    #[serde(default)]
    opened: Option<String>,
}

// Only an explicit open re-arms the phone push; the pages' own polls must not, or a chat on screen
// would undo the once-until-opened limit.
async fn dispatch_get(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    axum::extract::Query(q): axum::extract::Query<DispatchGetQuery>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    if q.opened.is_some() {
        app.dispatch.opened(id);
    }
    let mut found = app
        .dispatch
        .get(id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such conversation".into()))?;
    let view = app
        .state
        .view(&app.config()?, app.ports.as_ref(), "localhost");
    found["progress"] = json!(app.dispatch.progress(id, &app.pipelines.runs(), &view));
    found["followups"] = json!(followups_api::on_cards(&app, &view, |from| {
        matches!(from, Source::Session { conversation, .. } if conversation == id)
    }));
    found["deploy_steps"] = json!(deploy_steps_api::of_conversation(
        &app,
        &view,
        &found["sessions"]
    ));
    Ok(Json(found).into_response())
}

#[derive(Deserialize)]
struct DispatchAsk {
    #[serde(default)]
    conversation: Option<String>,
    text: String,
    #[serde(default)]
    task: Option<TaskMark>,
    #[serde(default)]
    improve: Option<ImproveMark>,
    #[serde(default)]
    attachments: Vec<Upload>,
}

// 40 MB of files, after base64.
const ASK_LIMIT: usize = 56 * 1024 * 1024;

#[derive(Deserialize)]
struct Upload {
    name: String,
    data: String,
}

impl Upload {
    fn decode(self) -> Result<Attachment, ApiError> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&self.data)
            .map_err(|_| {
                ApiError(
                    StatusCode::BAD_REQUEST,
                    format!("{} did not arrive whole, try attaching it again", self.name),
                )
            })?;
        Ok(Attachment {
            name: self.name,
            bytes,
        })
    }
}

// The saved task, and the version of it, that a message ran.
#[derive(Deserialize, serde::Serialize)]
struct TaskMark {
    name: String,
    version: u32,
}

// The session a message asks Dispatch to suggest a better prompt for, and the task it came from.
#[derive(Deserialize, serde::Serialize)]
struct ImproveMark {
    machine: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<TaskMark>,
}

async fn dispatch_ask(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<DispatchAsk>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let conversation = req
        .conversation
        .as_deref()
        .map(conversation_id)
        .transpose()?;
    let mut marks = json!({});
    if let Some(task) = &req.task {
        marks["task"] = json!(task);
    }
    if let Some(improve) = &req.improve {
        marks["improve"] = json!(improve);
    }
    let files = req
        .attachments
        .into_iter()
        .map(Upload::decode)
        .collect::<Result<Vec<_>, _>>()?;
    app.dispatch
        .check_attachments(conversation, &files, &cfg.dispatch)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    let (id, rx) = app
        .dispatch
        .ask_marked(
            conversation,
            DispatchMessage {
                text: &req.text,
                files,
            },
            &marks,
            cfg.port,
            &cfg.dispatch,
            crate::mcp_integrations::names(&cfg).as_deref(),
        )
        .await
        .map_err(|e| ApiError(StatusCode::CONFLICT, e))?;
    let first = json!({ "role": "conversation", "id": id });
    let lines = futures::stream::once(async move { first })
        .chain(futures::stream::unfold(rx, |mut rx| async move {
            let event = rx.recv().await?;
            Some((event, rx))
        }))
        .map(|event| Ok::<_, std::convert::Infallible>(format!("{event}\n")));
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-ndjson"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        axum::body::Body::from_stream(lines),
    )
        .into_response())
}

async fn dispatch_attachment(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((id, file)): UrlPath<(String, String)>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    let (kind, bytes) = app
        .dispatch
        .attachment(id, &file)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such attachment".into()))?;
    let mut response = (
        [
            (header::CONTENT_TYPE, kind.mime().to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("inline; filename=\"{file}\""),
            ),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable".into(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        bytes,
    )
        .into_response();
    // A browser's PDF viewer does not open under this policy.
    if kind != AttachmentKind::Pdf {
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            header::HeaderValue::from_static("default-src 'none'"),
        );
    }
    Ok(response)
}

async fn dispatch_stop(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, ApiError> {
    app.dispatch.stop(conversation_id(&id)?);
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn dispatch_delete(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, ApiError> {
    app.dispatch
        .delete(conversation_id(&id)?)
        .map_err(|e| ApiError(StatusCode::CONFLICT, e))?;
    app.state.touch();
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn dispatch_clear(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let kept = app
        .dispatch
        .clear()
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    app.state.touch();
    Ok(Json(json!({ "kept": kept })).into_response())
}

pub(super) fn refused(r: crate::dispatch::Refusal) -> ApiError {
    match r {
        crate::dispatch::Refusal::Missing(m) => ApiError(StatusCode::NOT_FOUND, m),
        crate::dispatch::Refusal::Taken(m) => ApiError(StatusCode::CONFLICT, m),
    }
}

fn step_id(id: &str) -> Result<&str, ApiError> {
    if crate::dispatch::valid_action_id(id) {
        return Ok(id);
    }
    Err(ApiError(StatusCode::NOT_FOUND, "no such step".into()))
}

#[derive(Deserialize)]
pub(super) struct Decision {
    pub(super) decision: String,
    #[serde(default)]
    pub(super) input: Option<Value>,
    // Review again on a review of code that has one already.
    #[serde(default)]
    pub(super) again: bool,
}

// Work that must finish and be recorded even when the page that asked for it goes away, like a
// phone losing its connection while a session starts.
pub(super) async fn detached<T: Send + 'static>(
    work: impl std::future::Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::spawn(journal::inherited(work))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
}

// The AI stops at a card and waits for the person, so their decision is what wakes it. A project
// the person declines for an item with none frees the AI to propose one for the next item.
fn tell_the_ai(app: &AppState, id: &str, step: &Value, decision: &str) {
    let Some(work) = app.dispatch.ai_work(id) else {
        return;
    };
    if decision == "rejected"
        && step["tool"] == "update_todo"
        && work.key.starts_with("ticket:todo:")
    {
        app.taken.declined(&work.key, chrono::Local::now());
    }
    let event = crate::ai::wake::Event::Decided {
        step: crate::dispatch::step_subject(step),
        decision: decision.into(),
    };
    ai_api::wake_if_the_ais(app, &work, event);
}

async fn decide(
    app: &Arc<AppState>,
    id: &str,
    action: &str,
    req: &Decision,
) -> Result<Value, ApiError> {
    let decided = decide_step(app, id, action, req).await?;
    let decision = match decided["status"].as_str() {
        Some("rejected") => "rejected",
        Some("approved" | "edited") if !decided["result"].is_null() => "approved",
        _ => return Ok(decided),
    };
    tell_the_ai(app, id, &decided, decision);
    Ok(decided)
}

async fn decide_step(
    app: &Arc<AppState>,
    id: &str,
    action: &str,
    req: &Decision,
) -> Result<Value, ApiError> {
    match req.decision.as_str() {
        "reject" => app.dispatch.reject(id, action).map_err(refused),
        "approve" => {
            if let Some(input) = &req.input {
                let step = app
                    .dispatch
                    .step(id, action)
                    .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such step".into()))?;
                let tool = step["tool"].as_str().unwrap_or_default();
                crate::mcp::check(app, &app.config()?, tool, input)?;
                if let Some(mut inputs) = app.dispatch.siblings(id, action) {
                    inputs.insert(0, input.clone());
                    let places = crate::mcp::group_places(app, &inputs);
                    if places[1..].contains(&places[0]) {
                        let p = &places[0];
                        let on = match p.branch.as_str() {
                            "" => "on its current branch".to_string(),
                            branch => format!("on branch {branch}"),
                        };
                        return Err(ApiError(
                            StatusCode::BAD_REQUEST,
                            format!(
                                "another child of this group already works in {} on {} {on}, give this one its own branch",
                                p.repo, p.machine
                            ),
                        ));
                    }
                }
            }
            let review = app
                .dispatch
                .step(id, action)
                .filter(|s| s["review"].is_object() && !s["review"]["scan"].is_string());
            let (tool, mut input) = match review {
                Some(step) => {
                    let of = &step["review"];
                    let text = |k: &str| of[k].as_str().unwrap_or_default();
                    let m = find_machine(&app.config()?, text("machine"))?;
                    let pin = crate::dispatch::read_pin(&app.folders, &m, text("path")).await;
                    let outside = app.reviews.earlier(&m.name, &pin);
                    let outside = outside.as_ref();
                    match app
                        .dispatch
                        .approve_review(id, action, req.input.clone(), &pin, outside, req.again)
                        .map_err(refused)?
                    {
                        Ok(claimed) => claimed,
                        Err(waiting) => return Ok(waiting),
                    }
                }
                None => app
                    .dispatch
                    .approve(id, action, req.input.clone())
                    .map_err(refused)?,
            };
            // A reviewer or scanner stays read-only even when its step was edited.
            if app
                .dispatch
                .step(id, action)
                .is_some_and(|s| s["review"].is_object())
            {
                input["read_only"] = json!(true);
            }
            let asks = app.config()?.deploy_steps.ask_agents;
            let input = app.dispatch.run_input(id, action, input, asks);
            let input = crate::mcp::for_conversation(&tool, input, id);
            let (app, id, action) = (app.clone(), id.to_string(), action.to_string());
            detached(async move {
                let outcome = crate::mcp::perform(&app, &tool, input)
                    .await
                    .map_err(|ApiError(_, message)| message);
                app.dispatch.ran(&id, &action, &outcome).map_err(refused)
            })
            .await
        }
        _ => Err(ApiError(
            StatusCode::BAD_REQUEST,
            "decision must be approve or reject".into(),
        )),
    }
}

async fn dispatch_decide(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((id, action)): UrlPath<(String, String)>,
    Json(req): Json<Decision>,
) -> Result<Response, ApiError> {
    let event = decide(&app, conversation_id(&id)?, step_id(&action)?, &req).await?;
    app.state.touch();
    Ok(Json(event).into_response())
}

// One at a time, in the order they were proposed: two sessions in the same repository must not
// set up their worktrees at once.
async fn dispatch_decide_all(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(req): Json<Decision>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    if req.input.is_some() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "edit steps one at a time".into(),
        ));
    }
    let mut decided = Vec::new();
    for action in app.dispatch.pending(id) {
        match decide(&app, id, &action, &req).await {
            Ok(event) => decided.push(event),
            Err(ApiError(StatusCode::CONFLICT, _)) => {}
            Err(e) => return Err(e),
        }
    }
    app.state.touch();
    Ok(Json(decided).into_response())
}

// Approve all or Reject all on a group's card: its children that still wait, in their order.
async fn dispatch_decide_group(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((id, group)): UrlPath<(String, String)>,
    Json(req): Json<Decision>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    let group = step_id(&group)?;
    if req.input.is_some() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "edit children one at a time".into(),
        ));
    }
    let mut decided = Vec::new();
    for action in app.dispatch.group_pending(id, group).map_err(refused)? {
        match decide(&app, id, &action, &req).await {
            Ok(event) => decided.push(event),
            Err(ApiError(StatusCode::CONFLICT, _)) => {}
            Err(e) => return Err(e),
        }
    }
    app.state.touch();
    Ok(Json(decided).into_response())
}

#[derive(Deserialize)]
struct CardInput {
    card: usize,
    #[serde(default)]
    key: String,
    // A child of a Results card.
    #[serde(default)]
    child: Option<usize>,
}

fn card_of(app: &AppState, id: &str, index: usize, role: &str) -> Result<Value, ApiError> {
    app.dispatch
        .event(id, index)
        .filter(|e| e["role"] == role)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("no such {role} card")))
}

// Review branch on a session card: the reviewer waits for the person to start it, so they can
// pick its agent or change its instructions first.
async fn dispatch_request_review(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(req): Json<CardInput>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    let card = match req.child {
        None => card_of(&app, id, req.card, "session")?,
        Some(child) => card_of(&app, id, req.card, "results")?["children"]
            .get(child)
            .filter(|c| c["started"] == true)
            .cloned()
            .ok_or_else(|| {
                ApiError(
                    StatusCode::NOT_FOUND,
                    "no such session in the results".into(),
                )
            })?,
    };
    let text = |k: &str| card[k].as_str().unwrap_or_default().to_string();
    let event = propose_review(&app, id, &text("machine"), &text("name"), &text("path")).await?;
    Ok(Json(event).into_response())
}

async fn propose_review(
    app: &AppState,
    id: &str,
    machine: &str,
    name: &str,
    path: &str,
) -> Result<Value, ApiError> {
    let cfg = app.config()?;
    let asked = crate::mcp::ReviewArgs {
        machine: machine.to_string(),
        name: name.to_string(),
        path: path.to_string(),
        ..Default::default()
    };
    let (input, of) = crate::mcp::review_step(app, &cfg, asked)?;
    let m = find_machine(&cfg, &of.machine)?;
    let pin = crate::dispatch::read_pin(&app.folders, &m, &of.path).await;
    let event = app
        .dispatch
        .propose(
            id,
            "review_session",
            input,
            crate::dispatch::By::You,
            Some(of),
            None,
        )
        .map_err(refused)?;
    match crate::mcp::earlier_review(app, &m.name, &pin) {
        Some(earlier) => app
            .dispatch
            .note_already(id, event["id"].as_str().unwrap_or_default(), earlier)
            .map_err(refused),
        None => Ok(event),
    }
}

#[derive(Deserialize)]
struct SessionInput {
    machine: String,
    name: String,
}

// Review pull request on a session, from the dashboard or the Workspace. The person asked for it
// there, so it starts at once in the conversation that follows the session, unless the same code
// already has a review: then it waits there and says so.
async fn dispatch_review_session(
    AxState(app): AxState<Arc<AppState>>,
    Json(req): Json<SessionInput>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &req.machine)?;
    let snap = app.state.snapshot(&m.name).unwrap_or_default();
    let session = snap
        .sessions
        .iter()
        .find(|s| s.tmux.as_deref() == Some(req.name.as_str()))
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                format!("no session named {} on {}", req.name, m.name),
            )
        })?;
    let path = snap
        .folder_paths
        .get(&session.folder)
        .cloned()
        .unwrap_or_else(|| session.cwd.clone());
    let pull = app.state.pull_of(&m.name, &session.folder, &session.branch);
    let title = match &pull {
        Some(p) => format!("Review of {}", crate::pulls::noun_of(&p.forge, p.number)),
        None => format!("Review of {}", session.branch),
    };
    let id = app.dispatch.conversation_for(&crate::dispatch::PullPlace {
        machine: &m.name,
        session: &req.name,
        path: &path,
        title: &title,
        url: pull.as_ref().map_or("", |p| p.url.as_str()),
    });
    let step = propose_review(&app, &id, &m.name, &req.name, &path).await?;
    let step = if step["already"].is_object() {
        step
    } else {
        let approve = Decision {
            decision: "approve".into(),
            input: None,
            again: false,
        };
        decide(&app, &id, step["id"].as_str().unwrap_or_default(), &approve).await?
    };
    app.state.touch();
    Ok(Json(json!({ "conversation": id, "step": step })).into_response())
}

#[derive(Deserialize)]
struct ReviewDecision {
    decision: String,
    #[serde(default)]
    findings: Vec<usize>,
    #[serde(default)]
    to: Option<String>,
}

async fn dispatch_review_outcome(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((id, card)): UrlPath<(String, usize)>,
    Json(req): Json<ReviewDecision>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    let review = card_of(&app, id, card, "review")?;
    if review["outcome"].is_object() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "this review was already handled".into(),
        ));
    }
    let scan = review["of"]["scan"].is_string();
    // The Reviews page keeps it too, so a decision here is one there.
    let kept = review["review"].as_str();
    let kept = kept.filter(|kept| app.reviews.get(kept).is_some());
    let outcome = match req.decision.as_str() {
        "dismiss" => json!({ "decision": "dismissed" }),
        "send" | "start" if scan || req.decision == "send" => {
            let all = review["findings"].as_array().cloned().unwrap_or_default();
            let mut picked = req.findings.clone();
            picked.sort_unstable();
            picked.dedup();
            if picked.is_empty() || picked.iter().any(|i| *i >= all.len()) {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "pick the findings to send".into(),
                ));
            }
            if scan {
                let settled =
                    scan_api::settle(&app, id, card, &review, &req.decision, picked, req.to)
                        .await?;
                return Ok(Json(settled).into_response());
            }
            if let Some(kept) = kept {
                reviews_api::send_findings(&app, kept, picked).await?;
                return Ok(Json(card_of(&app, id, card, "review")?).into_response());
            }
            let chosen = crate::dispatch::review_picked(&review, &picked);
            let of = &review["of"];
            let (machine, name) = (
                of["machine"].as_str().unwrap_or_default(),
                of["name"].as_str().unwrap_or_default(),
            );
            let cfg = app.config()?;
            let m = find_machine(&cfg, machine)?;
            let (app, id, name) = (app.clone(), id.to_string(), name.to_string());
            let event = detached(async move {
                let request = crate::dispatch::fix_request("A review of this branch", &chosen);
                app.sessions
                    .send(&m, &name, &request)
                    .await
                    .map_err(|e| ApiError::gateway(format!("could not send to {name}: {e}")))?;
                let outcome = json!({ "decision": "sent", "findings": picked, "to": name });
                app.dispatch
                    .review_outcome(&id, card, outcome)
                    .map_err(refused)
            })
            .await?;
            return Ok(Json(event).into_response());
        }
        _ => {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                if scan {
                    "decision must be send, start or dismiss"
                } else {
                    "decision must be send or dismiss"
                }
                .into(),
            ))
        }
    };
    if let Some(kept) = kept {
        reviews_api::dismiss(&app, kept)?;
        let card = card_of(&app, id, card, "review")?;
        if card["outcome"].is_object() {
            return Ok(Json(card).into_response());
        }
    }
    let event = app
        .dispatch
        .review_outcome(id, card, outcome)
        .map_err(refused)?;
    Ok(Json(event).into_response())
}

// Picking a choice on a session card answers the session and keeps the answer in the
// conversation, so the card still shows it after a reload or on another device.
async fn dispatch_answer(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(req): Json<CardInput>,
) -> Result<Response, ApiError> {
    let id = conversation_id(&id)?;
    plain_keys(&req.key)?;
    let card = card_of(&app, id, req.card, "session")?;
    if let Some(earlier) = card["answer"]["label"].as_str() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("it was already answered with {earlier}"),
        ));
    }
    let label = card["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["key"] == req.key.as_str())
        .and_then(|o| o["label"].as_str())
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "not one of its choices".into()))?
        .to_string();
    let (machine, name) = (
        card["machine"].as_str().unwrap_or_default(),
        card["name"].as_str().unwrap_or_default(),
    );
    let cfg = app.config()?;
    let m = find_machine(&cfg, machine)?;
    let (name, id, card) = (name.to_string(), id.to_string(), req.card);
    let event = detached(async move {
        app.sessions
            .send_keys(&m, &name, &req.key)
            .await
            .map_err(ApiError::gateway)?;
        app.dispatch
            .answered(&id, card, &req.key, &label)
            .map_err(refused)
    })
    .await?;
    Ok(Json(event).into_response())
}

pub fn find_machine(cfg: &Config, name: &str) -> Result<Machine, ApiError> {
    cfg.machine(name)
        .cloned()
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("no machine named {name}")))
}

#[derive(Deserialize)]
pub struct NewSession {
    pub machine: String,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    new_branch: bool,
    #[serde(default)]
    base: String,
    #[serde(default)]
    resume: bool,
    // A Claude Code session to pick up by its id, from the Workspace's session history.
    #[serde(default)]
    resume_id: String,
    #[serde(default)]
    agent: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    effort: String,
    #[serde(default)]
    prompt: String,
    // A reviewer or scanner: the agent starts unable to edit files where it has a way to.
    #[serde(default)]
    read_only: bool,
    // Answer only once the machine was checked again, so /state already lists the session.
    #[serde(default)]
    wait: bool,
    #[serde(default)]
    name_tag: String,
    #[serde(skip)]
    asks_deploy_steps: bool,
    #[serde(default)]
    todo: Option<u64>,
}

impl NewSession {
    // The mistakes worth catching before a person is asked to approve the step.
    pub fn check(&self, app: &AppState, cfg: &Config) -> Result<(), ApiError> {
        let m = find_machine(cfg, &self.machine)?;
        let bad = |m: String| ApiError(StatusCode::BAD_REQUEST, m);
        if !self.agent.is_empty() && cfg.agent(&self.agent).is_none() {
            return Err(bad(format!("no agent named {}", self.agent)));
        }
        if self.new_branch && self.branch.trim().is_empty() {
            return Err(bad("a new branch needs a name".into()));
        }
        if !self.path.trim().is_empty() {
            return Ok(());
        }
        if self.folder.is_empty() {
            return Err(bad("give a folder from list_folders, or a path".into()));
        }
        let snap = app.state.snapshot(&m.name).unwrap_or_default();
        if !snap.folder_paths.contains_key(&self.folder) {
            return Err(bad(format!("{} has no folder {}", m.name, self.folder)));
        }
        Ok(())
    }
}

pub(crate) fn label_of(path: &str) -> String {
    let parts: Vec<&str> = path.trim_end_matches('/').rsplit('/').take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

async fn new_session(
    AxState(app): AxState<Arc<AppState>>,
    Json(mut req): Json<NewSession>,
) -> Result<Response, ApiError> {
    req.asks_deploy_steps = !req.read_only && app.config()?.deploy_steps.ask_agents;
    let (machine, wait, todo) = (req.machine.clone(), req.wait, req.todo);
    let _starting = todo
        .map(|id| app.todos.hold(id))
        .transpose()
        .map_err(todos_api::refused)?;
    let ended = todo.map(|id| todos_api::may_start(&app, id)).transpose()?;
    let started = start_session(&app, req).await?;
    if let (Some(id), Some(ended)) = (todo, ended) {
        let name = started["name"].as_str().unwrap_or_default();
        todos_api::session_started(&app, id, ended, &machine, name)?;
    }
    if wait {
        app.check(&machine).await;
    } else {
        app.recheck(&machine);
    }
    Ok(Json(started).into_response())
}

pub async fn start_session(app: &AppState, req: NewSession) -> Result<Value, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &req.machine)?;
    let agent_name = if req.agent.is_empty() {
        cfg.default_agent()
    } else {
        &req.agent
    };
    let agent = cfg.agent(agent_name).ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            format!("no agent named {agent_name}"),
        )
    })?;
    let agent = agent
        .with_choice(&req.model, &req.effort)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    if !req.resume_id.is_empty() {
        if !crate::history::valid_id(&req.resume_id) {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "that is not a session id".into(),
            ));
        }
        if agent.process_name() != "claude" {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                format!(
                    "only Claude Code sessions can be resumed by id, not {}",
                    agent.display()
                ),
            ));
        }
    }
    let mcp_config = mcp_config(&cfg, &m, &agent, &app.secrets()?)?;
    let snap = app.state.snapshot(&m.name).unwrap_or_default();
    let repo = if req.path.trim().is_empty() {
        snap.folder_paths.get(&req.folder).cloned().ok_or_else(|| {
            ApiError(
                StatusCode::BAD_REQUEST,
                format!("{} has no folder {}", m.name, req.folder),
            )
        })?
    } else {
        req.path.trim().to_string()
    };
    let (path, branch, created, made) = if req.branch.is_empty() {
        let known = snap
            .folder_paths
            .iter()
            .find(|(_, p)| **p == repo)
            .and_then(|(label, _)| snap.folders.get(label).cloned())
            .unwrap_or_default();
        (repo.clone(), known, false, None)
    } else {
        let current = app
            .folders
            .branches(&m, &repo)
            .await
            .map_err(ApiError::gateway)?
            .current;
        let pick = crate::folders::Pick {
            branch: req.branch.clone(),
            new_branch: req.new_branch,
            base: req.base.clone(),
        };
        let prepared = app
            .folders
            .prepare(&m, &repo, &pick, &current)
            .await
            .map_err(ApiError::gateway)?;
        (
            prepared.path,
            req.branch.clone(),
            prepared.created,
            prepared.made,
        )
    };
    // A failed setup still starts the agent: the person sees the warning on the session and
    // the agent is told, which beats a session that never starts over a missing .env.
    let setup = if created {
        worktrees_api::run_setup(app, &cfg, &m, &repo, &path).await
    } else {
        None
    };
    let ticket = snapshot::ticket(&branch, cfg.ticket_regex().as_ref());
    let ticket = crate::sessions::tagged(&ticket, &label_of(&path), &req.name_tag);
    let prompt = match (
        req.prompt.trim(),
        setup.as_ref().and_then(|s| s.note_for_agent()),
    ) {
        ("", _) => String::new(),
        (task, Some(note)) => format!("{task}\n\n{note}"),
        (task, None) => task.to_string(),
    };
    let prompt = crate::deploy_steps::parse::asked(&prompt, req.asks_deploy_steps);
    let resuming = req.resume || !req.resume_id.is_empty();
    let start = match (req.resume_id.as_str(), req.resume, prompt.as_str()) {
        ("", true, _) => Start::Resume,
        ("", false, "") => Start::New,
        ("", false, prompt) => Start::Task(prompt),
        (id, _, _) => Start::ResumeId(id),
    };
    let read_only =
        req.read_only || resuming && app.dispatch.last_was_read_only(&m.name, &path, &agent.name);
    let fence = app.fence_for(&cfg, &m.name, &path);
    let name = app
        .sessions
        .create(
            &m,
            Launch {
                folder_path: &path,
                ticket: &ticket,
                folder_label: &label_of(&path),
                agent: &agent,
                start,
                mcp_config: mcp_config.as_deref(),
                read_only,
                fence,
            },
        )
        .await
        .map_err(ApiError::gateway)?;
    app.mark_fenced(&m.name, &name, fence);
    let known = snap.folder_paths.iter().find(|(_, p)| **p == path);
    let folder = known.map_or_else(|| label_of(&path), |(label, _)| label.clone());
    let logged = journal::sessions::Started {
        machine: &m.name,
        name: &name,
        agent: &agent.display(),
        folder: &folder,
        branch: &branch,
        ticket: &snapshot::ticket(&branch, cfg.ticket_regex().as_ref()),
        task: req.prompt.trim(),
        resumed: resuming,
    };
    app.journal.record(journal::sessions::started(&logged));
    if !resuming {
        app.dispatch
            .started_in(&m.name, &path, &agent.name, read_only);
        app.remember_task(&m.name, &name, req.prompt.trim());
    }
    remember(app, &m.name, &repo);
    let mut started = json!({ "machine": m.name, "name": name, "path": path, "created": created, "made": made, "repo": repo });
    if let Some(setup) = setup {
        started["setup"] = json!(setup);
    }
    Ok(started)
}

pub(crate) fn mcp_config(
    cfg: &Config,
    m: &Machine,
    agent: &crate::agents::Agent,
    secrets: &Secrets,
) -> Result<Option<String>, ApiError> {
    if agent.process_name() != "claude" {
        return Ok(None);
    }
    cfg.mcp_config_for(&m.name, secrets)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))
}

fn remember(app: &AppState, machine: &str, path: &str) {
    let Ok(mut cfg) = Config::load(&app.cfg_path) else {
        return;
    };
    let Some(m) = cfg.machines.iter_mut().find(|m| m.name == machine) else {
        return;
    };
    m.recent.retain(|p| p != path);
    m.recent.insert(0, path.to_string());
    m.recent.truncate(8);
    if let Err(e) = cfg.save(&app.cfg_path) {
        tracing::warn!(error = %e, "could not remember folder");
    }
}

#[derive(Deserialize)]
struct PathQuery {
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct ForgetRecent {
    path: String,
}

async fn forget_recent(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(machine): UrlPath<String>,
    Json(req): Json<ForgetRecent>,
) -> Result<Response, ApiError> {
    let mut cfg = app.config()?;
    let m = cfg
        .machines
        .iter_mut()
        .find(|m| m.name == machine)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("no machine named {machine}")))?;
    m.recent.retain(|p| *p != req.path);
    let recent = m.recent.clone();
    cfg.save(&app.cfg_path).map_err(|e| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not save the config: {e}"),
        )
    })?;
    Ok(Json(json!({ "recent": recent })).into_response())
}

#[derive(serde::Serialize)]
struct BrowseResponse {
    #[serde(flatten)]
    listing: crate::folders::Listing,
    recent: Vec<String>,
}

type ListedModels = (Instant, Vec<crate::models::Model>);

const INSTALLED_FOR: Duration = Duration::from_secs(5 * 60);

// Checking a machine for agents takes a login shell over ssh, and the New session dialog asks
// every time it opens, so the answer is kept a few minutes.
#[derive(Deserialize)]
struct ModelsQuery {
    agent: String,
}

// The models an agent offers on a machine, read from the agent itself. Only Claude Code can be
// asked, so any other agent answers null and the picker keeps its own list.
async fn agent_models(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(machine): UrlPath<String>,
    axum::extract::Query(q): axum::extract::Query<ModelsQuery>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let agent = cfg.agent(&q.agent).ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            format!("no agent named {}", q.agent),
        )
    })?;
    if agent.process_name() != "claude" {
        return Ok(Json(json!({ "models": null })).into_response());
    }
    let key = (m.name.clone(), agent.name.clone());
    let cached = app
        .models
        .lock()
        .expect("models lock")
        .get(&key)
        .filter(|(at, _)| at.elapsed() < INSTALLED_FOR)
        .map(|(_, models)| models.clone());
    let models = match cached {
        Some(models) => models,
        None => {
            let program = agent.command.split_whitespace().next().unwrap_or("claude");
            let models = app
                .sessions
                .claude_models(&m, program)
                .await
                .map_err(ApiError::gateway)?;
            if !models.is_empty() {
                app.models
                    .lock()
                    .expect("models lock")
                    .insert(key, (Instant::now(), models.clone()));
            }
            models
        }
    };
    Ok(Json(json!({ "models": models })).into_response())
}

#[derive(Deserialize, Default)]
struct FreshQuery {
    #[serde(default)]
    fresh: bool,
}

async fn installed_agents(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(machine): UrlPath<String>,
    axum::extract::Query(q): axum::extract::Query<FreshQuery>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    if q.fresh {
        app.installed
            .lock()
            .expect("installed lock")
            .remove(&m.name);
    }
    let names = app
        .installed_agents(&m, &cfg.agents())
        .await
        .map_err(ApiError::gateway)?;
    Ok(Json(json!({ "installed": names })).into_response())
}

async fn browse(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(machine): UrlPath<String>,
    axum::extract::Query(q): axum::extract::Query<PathQuery>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let path = if q.path.is_empty() {
        m.root.clone()
    } else {
        q.path
    };
    let listing = app
        .folders
        .browse(&m, &path)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(BrowseResponse {
        listing,
        recent: m.recent,
    })
    .into_response())
}

async fn branches(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(machine): UrlPath<String>,
    axum::extract::Query(q): axum::extract::Query<PathQuery>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let b = app
        .folders
        .branches(&m, &q.path)
        .await
        .map_err(ApiError::gateway)?;
    Ok(Json(b).into_response())
}

async fn stop_session(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((machine, name)): UrlPath<(String, String)>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    app.state.hand_on(&m.name, &name);
    app.sessions
        .stop(&m, &name)
        .await
        .map_err(ApiError::gateway)?;
    app.recheck(&m.name);
    Ok(Json(json!({ "ok": true })).into_response())
}

// Only a process the last machine check listed as an agent outside tmux can be stopped by pid.
fn loose_session(
    app: &AppState,
    cfg: &Config,
    machine: &str,
    pid: u32,
) -> Result<(Machine, crate::snapshot::Session), ApiError> {
    let m = find_machine(cfg, machine)?;
    let s = app
        .state
        .snapshot(&m.name)
        .unwrap_or_default()
        .sessions
        .into_iter()
        .find(|s| s.pid == pid)
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                format!("no agent with pid {pid} on {}", m.name),
            )
        })?;
    if s.attachable() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "that session already runs in tmux".into(),
        ));
    }
    Ok((m, s))
}

async fn stop_process(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((machine, pid)): UrlPath<(String, u32)>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let (m, s) = loose_session(&app, &cfg, &machine, pid)?;
    app.sessions
        .stop_pid(&m, pid)
        .await
        .map_err(ApiError::gateway)?;
    let agent = cfg.agent(&s.agent).map_or(s.agent, |a| a.display());
    let stopped = journal::sessions::stopped(&m.name, &format!("{agent} in {}", s.folder));
    app.journal
        .record(stopped.session(&m.name, "").folder(&s.folder));
    app.recheck(&m.name);
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn move_to_tmux(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath((machine, pid)): UrlPath<(String, u32)>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let (m, s) = loose_session(&app, &cfg, &machine, pid)?;
    let agent = cfg.agent(&s.agent).ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            format!("no agent named {}", s.agent),
        )
    })?;
    let mcp_config = mcp_config(&cfg, &m, &agent, &app.secrets()?)?;
    app.sessions
        .stop_pid(&m, pid)
        .await
        .map_err(ApiError::gateway)?;
    let fence = app.fence_for(&cfg, &m.name, &s.cwd);
    let created = app
        .sessions
        .create(
            &m,
            Launch {
                folder_path: &s.cwd,
                ticket: &s.ticket,
                folder_label: &label_of(&s.cwd),
                agent: &agent,
                start: Start::Resume,
                mcp_config: mcp_config.as_deref(),
                read_only: false,
                fence,
            },
        )
        .await;
    app.recheck(&m.name);
    let name = created.map_err(|e| {
        ApiError::gateway(format!(
            "{e}. {} was stopped; start it again from its folder.",
            agent.display()
        ))
    })?;
    app.mark_fenced(&m.name, &name, fence);
    let text = format!("Moved {} in {} into tmux", agent.display(), s.folder);
    app.journal.record(
        journal::Entry::acted("session.moved", text)
            .session(&m.name, &name)
            .folder(&s.folder)
            .branch(&s.branch),
    );
    Ok(Json(json!({ "name": name, "path": s.cwd })).into_response())
}

async fn refresh_now(AxState(app): AxState<Arc<AppState>>) -> Response {
    app.refresh().await;
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct InboxQuery {
    boot: Option<String>,
    #[serde(default)]
    after: u64,
}

async fn app_notifications(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<InboxQuery>,
) -> Response {
    let page = app
        .phone
        .inbox
        .wait(q.boot.as_deref(), q.after, APP_POLL)
        .await;
    Json(page).into_response()
}

async fn agent_catalog(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let list: Vec<_> = cfg
        .agents()
        .iter()
        .map(|a| {
            let g = crate::agents::guide(&a.name);
            json!({
                "name": a.name,
                "label": a.display(),
                "command": a.command,
                "install": g.as_ref().and_then(|g| g.install),
                "homepage": g.as_ref().map(|g| g.homepage),
                "open_source": g.as_ref().is_some_and(|g| g.open_source),
                "custom": g.is_none(),
                "acp": a.acp,
            })
        })
        .collect();
    Ok(Json(json!({ "agents": list })).into_response())
}

#[derive(Deserialize)]
struct InstallReq {
    machine: String,
}

async fn install_agent(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(name): UrlPath<String>,
    Json(req): Json<InstallReq>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &req.machine)?;
    let command = crate::agents::guide(&name)
        .and_then(|g| g.install)
        .ok_or_else(|| {
            ApiError(
                StatusCode::BAD_REQUEST,
                format!("Yardbell has no install command for {name}; follow its install guide"),
            )
        })?;
    let session = app
        .sessions
        .run_install(&m, &name, command)
        .await
        .map_err(ApiError::gateway)?;
    app.installed
        .lock()
        .expect("installed lock")
        .remove(&m.name);
    Ok(Json(json!({ "name": session, "command": command })).into_response())
}

async fn open_shell(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(machine): UrlPath<String>,
) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let name = app
        .sessions
        .open_shell(&m)
        .await
        .map_err(ApiError::gateway)?;
    Ok(Json(json!({ "name": name })).into_response())
}

async fn host_terminal(
    AxState(app): AxState<Arc<AppState>>,
    headers: HeaderMap,
    UrlPath((machine, name)): UrlPath<(String, String)>,
) -> Result<Response, ApiError> {
    let host = page_host(&headers);
    if host != "localhost" && host != "127.0.0.1" {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "only available on the host machine".into(),
        ));
    }
    let cfg = app.config()?;
    let m = find_machine(&cfg, &machine)?;
    let argv = app.sessions.attach_argv(&m, &name);
    app.sessions
        .open_on_host(cfg.host_terminal, &argv)
        .await
        .map_err(ApiError::gateway)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn mesh_on(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let cfg = app.config()?;
    let message = app
        .host_mesh
        .turn_on(&cfg)
        .await
        .map_err(ApiError::gateway)?;
    Ok(Json(json!({ "ok": true, "message": message })).into_response())
}

async fn forget(AxState(app): AxState<Arc<AppState>>, UrlPath(id): UrlPath<String>) -> Response {
    app.state.forget(&id);
    Json(json!({ "ok": true })).into_response()
}

async fn term_ws(
    AxState(app): AxState<Arc<AppState>>,
    device: Option<Extension<DeviceAuth>>,
    headers: HeaderMap,
    UrlPath((machine, name)): UrlPath<(String, String)>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if device.is_none() && !term::origin_ok(&headers) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "origin does not match host".into(),
        ));
    }
    let (argv, control) = if machine == "_onboarding" {
        let argv = app.onboarding.take_terminal(&name).ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "this setup terminal has expired, retry the step".into(),
            )
        })?;
        (argv, None)
    } else {
        let cfg = app.config()?;
        let m = find_machine(&cfg, &machine)?;
        let viewer = format!("{:016x}", rand::random::<u64>());
        let argv = app.sessions.viewer_argv(&m, &name, &viewer);
        (argv, Some(control(app.clone(), m, name, viewer)))
    };
    let exit_message = if machine == "_onboarding" {
        "done, go back to the Add machine tab and press Check again"
    } else {
        term::EXIT_MESSAGE
    };
    let signed_out = until_signed_out(&app, device);
    Ok(ws.on_upgrade(move |socket| run_terminal(socket, argv, exit_message, control, signed_out)))
}

// A swipe arrives as many small scroll frames, and each one is an ssh round trip, so whatever
// piles up while one runs is sent as a single scroll. The same task tells tmux which viewer of the
// session owns its size, and only when that changes.
fn control(app: Arc<AppState>, m: Machine, name: String, viewer: String) -> term::Control {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<term::Job>();
    tokio::spawn(async move {
        let mut applied: Option<Plan> = None;
        let mut reader = crate::takeover::Reader::default();
        while let Some(first) = rx.recv().await {
            let mut lines = 0;
            let mut bottom = Vec::new();
            let mut plan = None;
            let mut ended = false;
            for job in std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())) {
                match job {
                    term::Job::Lines(n) => lines += n,
                    term::Job::Bottom(done) => bottom.push(done),
                    term::Job::View(on) => {
                        plan = Some(app.viewers.set(&m.name, &name, &viewer, on))
                    }
                    term::Job::Typed => {
                        app.state.hand_on(&m.name, &name);
                        plan = Some(app.viewers.claim(&m.name, &name, &viewer))
                    }
                    term::Job::Input(bytes) => app.typed(&m.name, &name, reader.keys(&bytes)),
                    term::Job::Ended => ended = true,
                }
            }
            // A detach or a dropped ssh link ends a terminal while its session goes on.
            if ended && app.sessions.is_gone(&m, &name).await {
                app.sessions.drafts.forget(&m.name, &name);
            }
            if let Some(plan) = plan.filter(|plan| applied.as_ref() != Some(plan)) {
                if let Err(e) = app.sessions.size_viewers(&m, &name, &plan).await {
                    tracing::debug!(error = %e, session = %name, "sizing viewers failed");
                }
                applied = Some(plan);
            }
            let result = if !bottom.is_empty() {
                app.sessions.leave_copy_mode(&m, &name).await
            } else if lines != 0 {
                app.sessions.scroll(&m, &name, lines).await
            } else {
                Ok(())
            };
            if let Err(e) = result {
                tracing::debug!(error = %e, session = %name, "scroll failed");
            }
            for done in bottom {
                let _ = done.send(());
            }
        }
        let plan = app.viewers.leave(&m.name, &name, &viewer);
        if plan.owner.is_some() {
            let _ = app.sessions.size_viewers(&m, &name, &plan).await;
        }
        let _ = app.sessions.forget_viewer(&m, &name, &viewer).await;
    });
    tx
}

pub async fn run_terminal(
    socket: WebSocket,
    argv: Vec<String>,
    exit_message: &'static str,
    control: Option<term::Control>,
    signed_out: SignedOut,
) {
    let (mut tx, rx) = socket.split();
    let mut rx = rx
        .filter_map(|msg| std::future::ready(msg.ok()))
        .take_until(signed_out);
    match term::spawn(&argv, 24, 80) {
        Ok(pty) => term::bridge(&mut tx, &mut rx, pty, exit_message, control).await,
        Err(e) => tracing::error!(error = %e, "terminal spawn failed"),
    }
    if rx.is_stopped() {
        let _ = tx.send(signed_out_frame()).await;
    }
}

#[derive(Deserialize, Default)]
struct StepInput {
    #[serde(default)]
    name: String,
    #[serde(default)]
    alias: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    ip: String,
    #[serde(default)]
    root: String,
}

async fn onboarding_peers(AxState(app): AxState<Arc<AppState>>) -> Response {
    Json(app.onboarding.peers().await).into_response()
}

async fn onboarding_step(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(step): UrlPath<String>,
    Json(input): Json<StepInput>,
) -> Result<Response, ApiError> {
    let ob = &app.onboarding;
    let StepInput {
        name,
        alias,
        user,
        ip,
        root,
    } = input;
    let result = match step.as_str() {
        "reachable" => ob.reachable(&ip).await,
        "key_auth" => ob.key_auth(&user, &ip).await,
        "ssh_config_preview" => ob.ssh_config_preview(&name, &user, &ip).await,
        "write_ssh_config" => ob.write_ssh_config(&name, &user, &ip).await,
        "alias_check" => ob.alias_check(&alias).await,
        "detect" => ob.detect(&name, &alias).await,
        "save" => {
            let saved = ob.save(&name, &ip, &root, &alias).await;
            if saved.ok {
                app.settings
                    .log("machines", &format!("Added the machine {name}"));
            }
            saved
        }
        _ => {
            return Err(ApiError(
                StatusCode::NOT_FOUND,
                format!("unknown step {step}"),
            ))
        }
    };
    Ok(Json(result).into_response())
}

#[derive(Deserialize)]
struct CandidateQuery {
    name: String,
    #[serde(default)]
    alias: String,
    #[serde(default)]
    path: String,
}

async fn onboarding_aliases(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let aliases = app
        .onboarding
        .aliases()
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({ "aliases": aliases })).into_response())
}

async fn onboarding_browse(
    AxState(app): AxState<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<CandidateQuery>,
) -> Result<Response, ApiError> {
    let listing = app
        .onboarding
        .browse(&app.folders, &q.name, &q.alias, &q.path)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(listing).into_response())
}

async fn remove_machine(
    AxState(app): AxState<Arc<AppState>>,
    UrlPath(name): UrlPath<String>,
) -> Response {
    let step = app.onboarding.remove(&name).await;
    if step.ok {
        app.settings
            .log("machines", &format!("Removed the machine {name}"));
    }
    Json(step).into_response()
}

pub(crate) mod activity_api;
mod agent_mode_api;
pub(crate) mod ai_api;
pub(crate) mod ai_cleanup;
mod ai_pause_api;
pub(crate) mod ai_takes;
pub mod auto_merge;
mod changes_api;
mod connectors_api;
pub(crate) mod deploy_steps_api;
pub(crate) mod diagrams_api;
mod files_api;
mod followups_api;
pub(crate) mod insights_api;
pub mod limits;
mod mcp_auth_api;
pub mod now_api;
mod open_api;
pub(crate) mod pipeline_api;
mod projects_api;
mod proposals_api;
mod pulls_api;
pub mod repairs;
mod review_api;
pub mod review_pulls;
pub(crate) mod reviews_api;
mod scan_api;
mod settings_api;
mod stop_api;
pub mod stuck;
mod term_api;
pub mod ticket_mover;
pub(crate) mod todos_api;
mod transcript_api;
mod triggers_api;
mod voice_api;
pub mod worktrees_api;

#[cfg(test)]
mod tests;
