use crate::config::{expand_tilde, Config};
use crate::dispatch::Heard;
use crate::journal::Journal;
use crate::onboarding::ssh_config::SshConfig;
use crate::onboarding::Onboarding;
use crate::phone::{base_url, Phone};
use crate::poller::{AfterTick, Hook, Poller};
use crate::probe::{MachineStatus, Probe};
use crate::sessions::Sessions;
use crate::shell::{RealRunner, Runner};
use crate::ssh::Ssh;
use crate::state::State;
use crate::tunnels::Tunnels;
use crate::web::{router, AppState, Services};
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const USAGE_EVERY: Duration = Duration::from_secs(5 * 60);

#[derive(Parser)]
#[command(
    name = "yardbell",
    version,
    about = "One page for AI coding agent sessions across your machines"
)]
struct Cli {
    #[arg(
        long,
        global = true,
        env = "YARDBELL_CONFIG",
        help = "Config file [default: ~/.config/yardbell/yardbell.yml]"
    )]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(about = "Start the web UI (the default when no command is given)")]
    Serve {
        #[arg(long, help = "Do not open a browser window")]
        no_open: bool,
    },
    #[command(about = "Set or change the login passcode")]
    Passcode,
    #[command(about = "Start Yardbell at login (launchd on macOS, systemd user unit on Linux)")]
    InstallAgent,
    #[command(about = "Remove the login service installed by install-agent")]
    UninstallAgent,
    #[command(about = "Check config, passcode, mesh VPN, every machine, sleep and firewall")]
    Doctor,
}

fn config_path(cli: &Cli) -> PathBuf {
    cli.config.clone().unwrap_or_else(default_config_path)
}

pub fn state_dir() -> PathBuf {
    std::env::var("YARDBELL_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| expand_tilde("~/.local/state/yardbell"))
}

pub async fn run() -> Result<()> {
    let cli = Cli::parse();
    let path = config_path(&cli);
    match cli.cmd {
        None => serve(path, false, shutdown_signal()).await,
        Some(Cmd::Serve { no_open }) => serve(path, no_open, shutdown_signal()).await,
        Some(Cmd::Passcode) => passcode(path),
        Some(Cmd::InstallAgent) => crate::service::install(&path),
        Some(Cmd::UninstallAgent) => crate::service::uninstall(),
        Some(Cmd::Doctor) => crate::doctor::run(&path, state_dir()).await,
    }
}

fn passcode(path: PathBuf) -> Result<()> {
    let mut cfg = Config::load(&path)?;
    let first = rpassword::prompt_password("New passcode: ")?;
    if first.len() < 6 {
        bail!("use at least 6 characters");
    }
    let second = rpassword::prompt_password("Repeat it: ")?;
    if first != second {
        bail!("the two entries do not match");
    }
    cfg.passcode_hash = Some(crate::auth::hash(&first));
    crate::local_server::new_cookie_key(&mut cfg, &path).map_err(anyhow::Error::msg)?;
    cfg.save(&path)?;
    println!("Passcode saved to {}", path.display());
    Ok(())
}

pub fn default_config_path() -> PathBuf {
    expand_tilde("~/.config/yardbell/yardbell.yml")
}

pub async fn serve(
    path: PathBuf,
    no_open: bool,
    shutdown: impl std::future::Future<Output = ()>,
) -> Result<()> {
    serve_in(path, state_dir(), no_open, shutdown).await
}

pub async fn serve_in(
    path: PathBuf,
    state: PathBuf,
    no_open: bool,
    shutdown: impl std::future::Future<Output = ()>,
) -> Result<()> {
    let cfg = Config::load(&path)?;
    if cfg.passcode_hash.is_none() {
        bail!("no passcode set, run `yardbell passcode` first");
    }
    let secrets = crate::secrets::Secrets::for_config(&path)?;
    cfg.cookie_key(&secrets).map_err(anyhow::Error::msg)?;
    // A Yardbell that cannot have the port must not start a second writer or watcher on this
    // state folder.
    let listeners = listen(&cfg).await?;
    let dir = state;
    let journal = journal(&dir, &path);
    let runner: Arc<dyn Runner> = Arc::new(RealRunner::default());
    let ssh = Ssh::new(dir.clone());
    let state = State::default();
    let tunnels = Arc::new(Tunnels::new(
        runner.clone(),
        cfg.bind_addresses(),
        dir.join("logs"),
        Arc::new(Instant::now),
    ));

    let hook_state = state.clone();
    let hook_tunnels = tunnels.clone();
    let insights = Arc::new(crate::insights::Insights::load(dir.join("insights.json")));
    let hook_insights = insights.clone();
    let hook: Hook = Arc::new(move |cfg: &Config, st: &MachineStatus| {
        if let Some(snap) = &st.snapshot {
            hook_insights.observe(&st.name, snap, st.checked_at);
        }
        let names: Vec<String> = cfg.remote_machines().map(|m| m.name.clone()).collect();
        hook_tunnels.retain(&names);
        let Some(m) = cfg.machine(&st.name).filter(|m| !m.is_local()) else {
            return;
        };
        if st.up {
            hook_tunnels.sync(m, &hook_state.ports(&m.name));
        }
    });
    let phone = Arc::new(Phone::default());
    let stop = Arc::new(crate::stop::Stop::load(dir.join("stop.json")));
    let hands = Arc::new(crate::agent_mode::Hands::load(dir.join("agent_mode.json")));
    let automatic = Arc::new(crate::automatic::Automatic::load(
        dir.join("automatic.json"),
    ));
    let now = Arc::new(crate::now::kept::Kept::load(dir.join("now.json")));
    let deploy_steps = Arc::new(
        crate::deploy_steps::DeploySteps::load(dir.join("deploy-steps.json"))
            .with_journal(journal.clone()),
    );
    let dispatch = Arc::new(
        crate::dispatch::Dispatch::new(runner.clone(), dir.join("dispatch"))
            .with_journal(journal.clone()),
    );
    let usage = Arc::new(crate::usage::Usage::new(crate::usage::Config::system(&dir)));
    let usage_dispatch = dispatch.clone();
    let usage_check = usage.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(USAGE_EVERY);
        loop {
            every.tick().await;
            usage_check.refresh(&usage_dispatch).await;
        }
    });
    let reviews = Arc::new(crate::reviews::Reviews::load(dir.join("reviews.json")));
    let after_reviews = reviews.clone();
    let after_dispatch = dispatch.clone();
    let after_sessions = Arc::new(Sessions::new(runner.clone(), ssh.clone()));
    let after_folders = Arc::new(crate::folders::Folders::new(runner.clone(), ssh.clone()));
    let after_state = state.clone();
    let after_tunnels = tunnels.clone();
    let after_phone = phone.clone();
    let after_steps = deploy_steps.clone();
    let awake = Arc::new(crate::awake::Awake::system());
    awake.set_mode(cfg.keep_awake);
    let after_awake = awake.clone();
    let after_stop = stop.clone();
    let after_hands = hands.clone();
    let after_path = path.clone();
    // The pipelines are made after this check is, so it finds them here once they exist.
    let runs_later: Arc<std::sync::OnceLock<Arc<crate::pipeline::Pipelines>>> = Arc::default();
    let after_runs = runs_later.clone();
    let after_ends = crate::ended::Ends {
        state: state.clone(),
        dispatch: dispatch.clone(),
        sessions: after_sessions.clone(),
        phone: phone.clone(),
        stop: stop.clone(),
        journal: journal.clone(),
    };
    let after: AfterTick = Arc::new(move |cfg: &Config| {
        let base = base_url(cfg);
        let host = base
            .as_deref()
            .and_then(|text| reqwest::Url::parse(text).ok())
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_else(|| "localhost".into());
        let seen = after_state.seen(cfg);
        let view = after_state.view(cfg, after_tunnels.as_ref(), &host);
        let working = view.sessions.iter().any(|s| {
            s.activity == crate::snapshot::Activity::Active
                && cfg.machine(&s.machine).is_some_and(|m| m.is_local())
        });
        after_awake.observe(
            || Config::load(&after_path).ok().map(|c| c.keep_awake),
            working,
        );
        if let Some(pipelines) = after_runs.get() {
            let up: Vec<&str> = view
                .machines
                .iter()
                .filter(|m| m.up)
                .map(|m| m.name.as_str())
                .collect();
            let runs = pipelines.runs();
            if let Err(e) = after_hands.observe(&view.sessions, &up, &runs, chrono::Local::now()) {
                tracing::warn!(error = %e, "could not let go of ended sessions");
            }
            let fresh = || Config::load(&after_path).ok();
            match after_hands.keep_running_yours(
                fresh,
                &seen,
                &view.sessions,
                &runs,
                chrono::Local::now(),
            ) {
                Ok(0) => {}
                Ok(_) => after_state.touch(),
                Err(e) => tracing::warn!(error = %e, "could not keep running sessions yours"),
            }
        }
        let changes = after_dispatch.observe(&view);
        let now = chrono::Local::now();
        crate::phone::steps::from_view(&after_steps, &view, now);
        let due = match after_phone.inbox.listening(Instant::now()) {
            true => crate::phone::steps::to_tell(&after_steps, &view, now),
            false => Vec::new(),
        };
        let pushes = after_phone.observe(
            &cfg.phone_notifications,
            &view,
            base.as_deref(),
            Instant::now(),
            &crate::ended::followed(&changes),
            &due,
        );
        after_phone.inbox.add(&pushes);
        after_dispatch.place_follow_ups(&view);
        for change in changes {
            let Some(m) = cfg.machine(&change.machine).cloned() else {
                continue;
            };
            let (dispatch, sessions, folders, state) = (
                after_dispatch.clone(),
                after_sessions.clone(),
                after_folders.clone(),
                after_state.clone(),
            );
            // A reviewer's report can run long, and some agents only leave it on the screen.
            let lines = if change.review.is_some() { 400 } else { 60 };
            if change.state == "ended" {
                let (ends, cfg) = (after_ends.clone(), cfg.clone());
                tokio::spawn(async move {
                    ends.report(&cfg, &m, &change, lines).await;
                    state.touch();
                });
                continue;
            }
            let reviews = after_reviews.clone();
            tokio::spawn(async move {
                let heard = Heard::of(&sessions, &m, &change.name, lines).await;
                let report = heard.review();
                let idle = change.state == "idle" && change.review.is_none();
                if idle && reviews.told_by(&m.name, &change.name, report.as_ref()) {
                    return;
                }
                dispatch.report_from(&change, heard, &folders, &m).await;
                // The session card lands after the check that found the change, so open
                // Dispatch pages are told again.
                state.touch();
            });
        }
        // A group gathered while stopped stays due, so its follow-up comes after the resume.
        let due = match after_stop.is_on() {
            true => Vec::new(),
            false => after_dispatch.due(&view),
        };
        for due in due {
            let (dispatch, sessions, state) = (
                after_dispatch.clone(),
                after_sessions.clone(),
                after_state.clone(),
            );
            let cfg = cfg.clone();
            tokio::spawn(async move {
                let mut heard = Vec::new();
                for child in &due.children {
                    heard.push(match cfg.machine(&child.machine) {
                        Some(m) => Heard::of(&sessions, m, &child.name, 400).await,
                        None => Heard::default(),
                    });
                }
                let follow = dispatch.gathered(&due, &heard);
                state.touch();
                if !follow {
                    return;
                }
                let started = dispatch
                    .follow_up(
                        &due.conversation,
                        &due.group,
                        cfg.port,
                        &cfg.dispatch,
                        crate::mcp_integrations::names(&cfg).as_deref(),
                    )
                    .await;
                if let Err(e) = started {
                    tracing::warn!(error = %e, "Dispatch did not follow up on a gathered group");
                }
                state.touch();
            });
        }
    });
    let todos = Arc::new(crate::todos::Todos::load(dir.join("todos.json")));
    let pipelines = Arc::new(
        crate::pipeline::Pipelines::new(dir.clone())
            .with_stop(stop.clone())
            .with_journal(journal.clone())
            .with_follow_ups(dispatch.follow_ups().clone())
            .with_deploy_steps(deploy_steps.clone())
            .with_todos(todos.clone()),
    );
    let _ = runs_later.set(pipelines.clone());
    let (runs, asked, own) = (pipelines.clone(), dispatch.clone(), reviews.clone());
    insights.log_to(
        journal.clone(),
        Box::new(move |machine, name| {
            runs.has_session(machine, name)
                || asked.is_reviewer(machine, name)
                || own.is_reviewer(machine, name)
        }),
    );
    let owners = pipelines.clone();
    let pulls = Arc::new(
        crate::pulls::Pulls::new(
            Arc::new(crate::pulls::github_api::GitHubEither::new(
                Arc::new(crate::pulls::GitHub::new(runner.clone(), ssh.clone())),
                Arc::new(crate::pulls::github_api::GitHubApi::new(
                    crate::pulls::Remotes::new(runner.clone(), ssh.clone()),
                )),
            )),
            Arc::new(crate::pulls::GitLab::new().with_runner(runner.clone(), ssh.clone())),
            crate::pulls::Remotes::new(runner.clone(), ssh.clone()),
            dir.join("pulls.json"),
        )
        .with_insights(insights.clone())
        .with_journal(journal.clone())
        .with_deploy_steps(deploy_steps.clone())
        .with_owner(Box::new(move |n| {
            owners.owns_pull(&n.pull.url, &n.machine, &n.path)
        })),
    );
    pulls
        .clone()
        .start(path.clone(), state.clone(), dispatch.clone());
    let trigger_phone = phone.clone();
    let trigger_cfg = path.clone();
    let triggers = Arc::new(
        crate::triggers::Triggers::new(
            Arc::new(crate::triggers::Live::new(runner.clone())),
            dir.join("triggers.json"),
        )
        .with_notify(Box::new(move |text| {
            let Ok(cfg) = Config::load(&trigger_cfg) else {
                return;
            };
            if !cfg.phone_notifications.dispatch {
                return;
            }
            trigger_phone.inbox.add(&[crate::phone::Push {
                title: "Yardbell triggers".into(),
                message: text.to_string(),
                tags: vec![],
                priority: 3,
                click: base_url(&cfg).map(|base| format!("{base}/settings#triggers")),
            }]);
        }))
        .with_stop(stop.clone())
        .with_journal(journal.clone()),
    );
    triggers
        .clone()
        .start_loop(path.clone(), state.clone(), dispatch.clone());
    let poller = Arc::new(Poller::new(
        path.clone(),
        Arc::new(Probe::new(runner.clone(), ssh.clone())),
        state.clone(),
        hook,
        after,
    ));
    poller.clone().start(Duration::from_secs(cfg.poll_seconds));

    let onboarding = Arc::new(Onboarding::new(
        runner.clone(),
        ssh.clone(),
        path.clone(),
        SshConfig::new(expand_tilde("~/.ssh/config"), Arc::new(chrono::Local::now)),
        tunnels.clone(),
        state.clone(),
        expand_tilde("~/.ssh/id_ed25519"),
    ));
    let services = Services {
        state,
        ports: tunnels.clone(),
        sessions: Sessions::new(runner.clone(), ssh.clone()).with_journal(journal.clone()),
        onboarding,
        host_mesh: crate::mesh::HostMesh::new(runner.clone()),
        folders: crate::folders::Folders::new(runner.clone(), ssh.clone()),
        worktrees: crate::worktrees::Worktrees::new(runner.clone(), ssh.clone()),
        settings: Arc::new(
            crate::settings::Settings::new(
                path.clone(),
                expand_tilde("~/.ssh/config"),
                Arc::new(chrono::Local::now),
            )
            .with_journal(journal.clone()),
        ),
        phone,
        dispatch,
        usage,
        triggers,
        insights,
        proposals: Arc::new(crate::proposals::Proposals::load(
            dir.join("proposals.json"),
        )),
        pipelines: pipelines.clone(),
        pulls: pulls.clone(),
        awake: awake.clone(),
        stop: stop.clone(),
        hands: hands.clone(),
        ai_pause: Arc::new(crate::stop::Stop::load_as(
            dir.join("ai_pause.json"),
            "the AI pause",
        )),
        fenced: Arc::new(crate::ai::fenced::Fenced::load(dir.join("ai_fenced.json"))),
        wakes: Arc::new(crate::ai::wake::Wakes::load(dir.join("ai_wake.json"))),
        taken: Arc::new(crate::ai::takes::Taken::load(dir.join("ai_taken.json"))),
        answers: Arc::new(crate::ai::answers::Answers::load(
            dir.join("ai_answers.json"),
        )),
        journal: journal.clone(),
        automatic,
        now,
        reviews: reviews.clone(),
        deploy_steps,
        todos,
        releases: crate::about::github(),
        refresh: Arc::new(move |machine: Option<String>| {
            let poller = poller.clone();
            Box::pin(async move {
                match machine {
                    Some(name) => poller.check_machine(&name).await,
                    None => {
                        poller.tick().await;
                    }
                }
            })
        }),
    };
    let app = Arc::new(AppState::new(path, services, &cfg, Arc::new(Instant::now)));
    crate::health::Ledger::load(dir.join("health.json")).start_loop(app.clone());
    crate::web::review_pulls::start(app.clone(), pulls);
    crate::web::repairs::start(app.clone());
    crate::web::reviews_api::start(app.clone());
    crate::web::stuck::start(app.clone());
    crate::web::ai_api::start_loop(app.clone());
    crate::web::limits::start_loop(app.clone());
    crate::web::now_api::start_loop(app.clone());
    crate::web::activity_api::start_loop(app.clone());
    crate::shipped::Shipped::load(dir.join("shipped.json")).start_loop(app.clone());
    crate::deploy_steps::listen::Listen::default().start_loop(app.clone());
    crate::web::ticket_mover::start_loop(
        app.clone(),
        crate::pipeline::forge::Forge::new(runner.clone(), ssh.clone()),
    );
    pipelines.clone().start_loop(
        app.clone(),
        crate::pipeline::forge::Forge::new(runner.clone(), ssh.clone()),
        Arc::new(crate::triggers::Live::new(runner.clone())),
    );
    let mut servers = Vec::new();
    for (addr, listener) in listeners {
        tracing::info!("listening on http://{addr}");
        let svc = router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
        servers.push(tokio::spawn(
            async move { axum::serve(listener, svc).await },
        ));
    }
    if !no_open {
        open_browser(&format!("http://localhost:{}", cfg.port));
    }
    shutdown.await;
    tunnels.shutdown();
    awake.stop();
    app.dispatch.end_agents();
    for s in servers {
        s.abort();
    }
    tokio::task::spawn_blocking(move || journal.flush())
        .await
        .ok();
    Ok(())
}

async fn listen(cfg: &Config) -> Result<Vec<(SocketAddr, tokio::net::TcpListener)>> {
    let mut listeners = Vec::new();
    for ip in cfg.bind_addresses() {
        let addr: SocketAddr = format!("{ip}:{}", cfg.port)
            .parse()
            .with_context(|| format!("bad listen address {ip}"))?;
        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => listener,
            // The mesh address only exists while the VPN is on; localhost keeps working.
            Err(e)
                if e.kind() == std::io::ErrorKind::AddrNotAvailable && !addr.ip().is_loopback() =>
            {
                tracing::warn!(
                    "{addr} is not on this machine right now, is the mesh VPN off? Serving on localhost only until Yardbell restarts"
                );
                continue;
            }
            Err(e) => return Err(e).with_context(|| format!("cannot listen on {addr}")),
        };
        listeners.push((addr, listener));
    }
    Ok(listeners)
}

fn journal(dir: &std::path::Path, cfg_path: &std::path::Path) -> Journal {
    let cfg_path = cfg_path.to_path_buf();
    let saved = move || {
        crate::secrets::Secrets::for_config(&cfg_path)
            .map(|s| crate::mcp_read::values_in(&s))
            .unwrap_or_default()
    };
    Journal::start(dir.join("activity"), Box::new(saved))
}

fn open_browser(url: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(opener).arg(url).spawn() {
        tracing::warn!(error = %e, "could not open the browser, visit {url}");
    }
}

async fn shutdown_signal() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_second_yardbell_on_a_taken_port_leaves_the_state_folder_alone() {
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("yardbell.yml");
        let passcode = crate::auth::hash("secret-1");
        std::fs::write(
            &path,
            format!("port: {port}\npasscode_hash: {passcode}\nmachines: []\n"),
        )
        .unwrap();
        let state = dir.path().join("state");

        let err = serve_in(path, state.clone(), true, std::future::ready(()))
            .await
            .unwrap_err();

        assert!(
            format!("{err:#}").contains(&format!("cannot listen on 127.0.0.1:{port}")),
            "{err:#}"
        );
        assert!(
            !state.exists(),
            "a Yardbell that could not listen made {}",
            state.display()
        );
    }

    #[tokio::test]
    async fn a_mesh_address_that_is_not_on_this_machine_is_skipped() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let cfg: Config = serde_yaml::from_str(&format!(
            "port: {port}\nlisten_ip: 192.0.2.1\nmachines: []\n"
        ))
        .unwrap();

        let bound: Vec<SocketAddr> = listen(&cfg)
            .await
            .unwrap()
            .into_iter()
            .map(|(addr, _)| addr)
            .collect();

        assert_eq!(bound, [SocketAddr::from(([127, 0, 0, 1], port))]);
    }
}
