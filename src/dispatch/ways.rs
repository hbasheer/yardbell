use super::backend::{self, lines, Backend};
use crate::agents::Agent;
use crate::config::{DispatchSettings, RunsOn};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

// How Dispatch runs on an agent, or why it cannot. Apart from the confirmed ones, each entry was
// written from the agent's own documentation or source at the version named, and never run.
pub(super) struct Way {
    pub(super) name: &'static str,
    pub(super) program: &'static str,
    pub(super) read: &'static str,
    // Set only where the documentation says since when the arguments work.
    pub(super) oldest: Option<[u64; 3]>,
    pub(super) limits: &'static str,
    pub(super) how: How,
}

pub(super) enum How {
    Confirmed,
    Acp(Acp),
    Lines(&'static dyn Backend, &'static str),
    No(&'static str),
}

#[derive(Clone, Copy)]
pub(super) struct Acp {
    pub(super) args: &'static [&'static str],
    pub(super) env: &'static [(&'static str, &'static str)],
    // Files its own folder gets before it starts, by path in that folder.
    pub(super) files: &'static [(&'static str, &'static str)],
    // Sign-in methods that need nobody at a screen.
    pub(super) auth: &'static [&'static str],
}

const PLAIN: Acp = Acp {
    args: &[],
    env: &[],
    files: &[],
    auth: &[],
};

const NO_SWITCH: &str = "Its documentation names no switch for its own tools, so Yardbell only refuses what it asks permission for.";

const CRUSH: &str = r#"{"options":{"disabled_tools":["agent","agent_dispatch","agent_send","agent_status","agent_stop","bash","crush_info","job_output","job_kill","terminal","edit","lsp_diagnostics","lsp_references","lsp_restart","lsp_symbols","lsp_definition","lsp_call_hierarchy","lsp_rename","lsp_replace_symbol","fetch","agentic_fetch","glob","grep","ls","question","sourcegraph","todos","view","write","list_mcp_resources","read_mcp_resource"]}}"#;

const fn acp(
    name: &'static str,
    program: &'static str,
    read: &'static str,
    limits: &'static str,
    acp: Acp,
) -> Way {
    Way {
        name,
        program,
        read,
        oldest: None,
        limits,
        how: How::Acp(acp),
    }
}

const fn with(args: &'static [&'static str]) -> Acp {
    Acp { args, ..PLAIN }
}

const fn confirmed(name: &'static str, read: &'static str) -> Way {
    Way {
        name,
        program: name,
        read,
        oldest: None,
        limits: "Checked: it reaches only Yardbell's tools.",
        how: How::Confirmed,
    }
}

const fn lines(
    name: &'static str,
    program: &'static str,
    read: &'static str,
    limits: &'static str,
    backend: &'static dyn Backend,
    command: &'static str,
) -> Way {
    Way {
        name,
        program,
        read,
        oldest: None,
        limits,
        how: How::Lines(backend, command),
    }
}

const fn no(name: &'static str, read: &'static str, why: &'static str) -> Way {
    Way {
        name,
        program: "",
        read,
        oldest: None,
        limits: "",
        how: How::No(why),
    }
}

pub(super) static WAYS: [Way; 47] = [
    confirmed("claude", "2.1.358"),
    confirmed("codex", "0.165.0"),
    confirmed("gemini", "0.61.0"),
    confirmed("opencode", "1.14.41"),
    acp(
        "qwen",
        "qwen",
        "0.33.1",
        "Its own tools and extensions are switched off when it starts.",
        with(&[
            "--approval-mode",
            "default",
            "--extensions",
            "none",
            "--core-tools",
            "none",
            "--allowed-mcp-server-names",
            "yardbell",
            "--acp",
        ]),
    ),
    acp(
        "copilot",
        "copilot",
        "1.0.129",
        "Its shell, file, web, skill and helper tools are switched off when it starts.",
        with(&[
            "--acp",
            "--no-auto-update",
            "--no-custom-instructions",
            "--no-ask-user",
            "--disable-builtin-mcps",
            "--excluded-tools=bash,powershell,list_bash,list_powershell,read_bash,read_powershell,stop_bash,stop_powershell,write_bash,write_powershell,apply_patch,create,edit,view,list_agents,read_agent,task,write_agent,ask_user,glob,grep,rg,run_program,skill,web_fetch",
            "--deny-tool=shell,write,read,url,memory",
        ]),
    ),
    acp(
        "cursor",
        "cursor-agent",
        "2026.12.23",
        NO_SWITCH,
        with(&["acp"]),
    ),
    acp(
        "crush",
        "crush",
        "main on 2026-12-28",
        "Its own tools are switched off in a settings file in the folder it runs in.",
        Acp {
            args: &["acp", "--normal"],
            files: &[("crush.json", CRUSH)],
            ..PLAIN
        },
    ),
    acp(
        "goose",
        "goose",
        "1.64.0",
        "Its developer tools are left out when it starts. Extensions set up in its own settings may still load.",
        Acp {
            args: &["acp", "--with-builtin", "tutorial"],
            env: &[("GOOSE_MODE", "approve")],
            ..PLAIN
        },
    ),
    acp(
        "codebuddy",
        "codebuddy",
        "2.192.0",
        "Its own tools are switched off when it starts. Tool servers set up in its own settings may still load.",
        with(&["--acp", "--permission-mode", "default", "--tools", ""]),
    ),
    acp(
        "devin",
        "devin",
        "3000.18.13",
        NO_SWITCH,
        with(&["--permission-mode", "normal", "acp"]),
    ),
    acp(
        "droid",
        "droid",
        "1.42.0",
        "It is started with Yardbell's tools as the only ones.",
        with(&[
            "exec",
            "--output-format",
            "acp",
            "--only-tools",
            "MCP:yardbell",
        ]),
    ),
    acp(
        "grok",
        "grok",
        "1.0.122",
        "Its shell, file and web tools are denied when it starts.",
        Acp {
            args: &[
                "--no-auto-update",
                "--deny",
                "Bash",
                "--deny",
                "Edit",
                "--deny",
                "Read",
                "--deny",
                "Grep",
                "--deny",
                "WebFetch",
                "--deny",
                "WebSearch",
                "agent",
                "stdio",
            ],
            auth: &["cached_token", "xai.api_key"],
            ..PLAIN
        },
    ),
    acp(
        "antigravity",
        "agy",
        "documentation of 2026-12-28",
        NO_SWITCH,
        with(&["acp"]),
    ),
    acp(
        "qoder",
        "qodercli",
        "1.2.6",
        NO_SWITCH,
        with(&["--acp"]),
    ),
    acp(
        "qoder-cn",
        "qoderclicn",
        "documentation of 2026-12-28",
        NO_SWITCH,
        with(&["--acp"]),
    ),
    acp(
        "opencode2",
        "opencode2",
        "documentation of 2026-12-28",
        NO_SWITCH,
        with(&["acp"]),
    ),
    acp(
        "mimo-code",
        "mimo",
        "main on 2026-12-28",
        "Everything but Yardbell's tools is denied in the settings it starts with.",
        Acp {
            args: &["acp"],
            env: &[
                ("MIMOCODE_PERMISSION", r#"{"*":"deny","yardbell_*":"allow"}"#),
                ("MIMOCODE_DISABLE_PROJECT_CONFIG", "1"),
            ],
            ..PLAIN
        },
    ),
    acp(
        "kilo",
        "kilo",
        "7.8.32",
        "Everything but Yardbell's tools is denied in the settings it starts with.",
        Acp {
            args: &["acp"],
            env: &[
                ("KILO_PERMISSION", r#"{"*":"deny","yardbell_*":"allow"}"#),
                ("KILO_DISABLE_PROJECT_CONFIG", "1"),
            ],
            ..PLAIN
        },
    ),
    acp(
        "omp",
        "omp",
        "main on 2026-12-28",
        "Its extensions, skills and rules are switched off. Its shell and file tools cannot be, since that switch hides Yardbell's tools as well.",
        with(&["acp", "--no-extensions", "--no-skills", "--no-rules", "--no-lsp"]),
    ),
    acp(
        "trae",
        "traecli",
        "documentation of 2026-12-28",
        NO_SWITCH,
        with(&["acp", "serve"]),
    ),
    acp(
        "command-code",
        "command-code",
        "documentation of 2026-12-28",
        "Its skills and plugins are switched off. It names no switch for its shell and file tools, so Yardbell only refuses what it asks permission for.",
        with(&[
            "acp",
            "--permission-mode",
            "default",
            "--no-skills",
            "--no-plugins",
            "--no-auto-update",
        ]),
    ),
    Way {
        name: "kiro",
        program: "kiro-cli",
        read: "3.14.0",
        oldest: Some([3, 9, 0]),
        limits: "It is told not to trust the folder it runs in. It names no switch for its shell and file tools, so Yardbell only refuses what it asks permission for.",
        how: How::Acp(with(&[
            "acp",
            "--agent-engine=v3",
            "--workspace-trust=untrusted",
        ])),
    },
    acp(
        "aug",
        "auggie",
        "1.3.1",
        "Its own tools, extensions, skills and rules are switched off when it starts.",
        with(&[
            "--acp",
            "--no-tools",
            "--no-extensions",
            "--no-skills",
            "--no-rules",
            "--no-cloud",
        ]),
    ),
    acp(
        "cline",
        "cline",
        "3.0.77",
        "It is told to ask before each of its own tools, and Yardbell refuses.",
        with(&["--acp", "--auto-approve", "false"]),
    ),
    acp(
        "kimi",
        "kimi",
        "2.11.1",
        NO_SWITCH,
        with(&["acp"]),
    ),
    acp(
        "mistral-vibe",
        "vibe-acp",
        "3.2.8",
        "Only tools whose name starts with yardbell_ are switched on.",
        Acp {
            env: &[("VIBE_ENABLED_TOOLS", r#"["yardbell_*"]"#)],
            ..PLAIN
        },
    ),
    acp(
        "hermes",
        "hermes",
        "1.0.6",
        NO_SWITCH,
        with(&["acp"]),
    ),
    acp(
        "autohand",
        "autohand",
        "0.9.16",
        "Its shell and file tools are switched off by name when it starts. Others it has may stay on.",
        with(&[
            "--acp",
            "--disallowed-tools",
            "run_command,write_file,read_file,apply_patch,find",
        ]),
    ),
    acp(
        "muse",
        "muse",
        "1.5.5",
        "It is told to ask before its own tools, and Yardbell refuses.",
        with(&["acp", "--approval-mode", "untrusted"]),
    ),
    acp(
        "openhands",
        "openhands",
        "main on 2026-12-28",
        "It asks before each of its own tools, and Yardbell refuses.",
        with(&["acp"]),
    ),
    acp(
        "interpreter",
        "interpreter",
        "main on 2026-12-28",
        "Its shell runs in its read-only sandbox, and Yardbell refuses what it asks permission for.",
        with(&[
            "-c",
            "sandbox_mode=read-only",
            "-c",
            "approval_policy=on-request",
            "acp",
        ]),
    ),
    lines(
        "openclaude",
        "openclaude",
        "0.40.0",
        "Its own tools are switched off and only Yardbell's tool server is loaded.",
        &lines::OpenClaude,
        "openclaude -p --output-format stream-json --tools \"\" --strict-mcp-config",
    ),
    lines(
        "amp",
        "amp",
        "documentation of 2026-12-28",
        "Its own tools are switched off in a settings file it starts with. Its conversations are kept on Amp's servers.",
        &lines::Amp,
        "amp --execute --stream-json --settings-file --mcp-config",
    ),
    lines(
        "pi",
        "pi",
        "1.12.0",
        "Its own tools, extensions and skills are switched off when it starts.",
        &lines::Pi,
        "pi --mode json --no-builtin-tools --no-extensions --no-skills --no-context-files --approve",
    ),
    lines(
        "jcode",
        "jcode",
        "1.12.0",
        "Its own tools are switched off when it starts. Tool servers set up in its own settings may still load.",
        &lines::Jcode,
        "jcode run --ndjson",
    ),
    lines(
        "dsh",
        "dst",
        "0.21.4",
        "Its own tools stay on, in its read-only mode.",
        &lines::Dsh,
        "dst run --output-format stream-json --permission-mode read-only --patch",
    ),
    no(
        "aider",
        "documentation of 2026-12-28",
        "it cannot use tools from outside, so Yardbell's tools cannot reach it",
    ),
    no(
        "plandex",
        "main on 2026-12-28",
        "it cannot use tools from outside, so Yardbell's tools cannot reach it",
    ),
    no(
        "codebuff",
        "documentation of 2026-12-28",
        "it was shut down and replaced by Freebuff",
    ),
    no(
        "freebuff",
        "0.2.38",
        "it takes messages only on its own screen",
    ),
    no(
        "openclaw",
        "main on 2026-12-28",
        "it refuses tools given to it for one conversation",
    ),
    no(
        "ante",
        "main on 2026-12-28",
        "it ignores tools given to it for one conversation",
    ),
    no(
        "continue",
        "main on 2026-12-28",
        "it takes tools only from its hub or from one settings file that also holds its models",
    ),
    no(
        "zcode",
        "documentation of 2026-12-28",
        "its documentation describes no way to send it a message without its own screen",
    ),
    no(
        "prime-agent",
        "main on 2026-12-28",
        "it hands the work to a background service, which Stop would not end",
    ),
    no(
        "rovo",
        "documentation of 2026-12-28",
        "its documentation describes no answer another program can read, nor a way to give it tools for one conversation",
    ),
];

pub(super) fn way(name: &str) -> Option<&'static Way> {
    WAYS.iter().find(|w| w.name == name)
}

impl Way {
    pub(super) fn command(&self) -> Option<String> {
        match &self.how {
            How::Acp(acp) => Some(
                std::iter::once(self.program)
                    .chain(
                        acp.args
                            .iter()
                            .map(|a| if a.is_empty() { "\"\"" } else { a }),
                    )
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            How::Lines(_, command) => Some(command.to_string()),
            How::Confirmed | How::No(_) => None,
        }
    }
}

// What Dispatch would start for an agent whose limits are not confirmed, which is what the person
// agrees to. None for the confirmed ones and for those it cannot run on.
pub fn start_command(agent: &Agent) -> Option<String> {
    let known = way(&agent.name);
    if known.is_some_and(|w| matches!(w.how, How::Confirmed)) {
        return None;
    }
    match &agent.acp {
        Some(own) => Some(own.split_whitespace().collect::<Vec<_>>().join(" ")),
        None => known.and_then(Way::command),
    }
}

// A folder for one conversation, which the agent runs in: some find a session again only in the
// folder it began in. It holds nothing but what Yardbell put there.
pub(super) fn folder(dir: &Path, conversation: &str) -> Result<PathBuf, String> {
    let own = dir.join("agents").join(conversation);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&own)
        .map_err(|e| format!("cannot make {}: {e}", own.display()))?;
    Ok(own.canonicalize().unwrap_or(own))
}

pub(super) fn with_instructions(instructions: &str, message: &str) -> String {
    format!("<dispatch_instructions>\n{instructions}\n</dispatch_instructions>\n\n{message}")
}

// How the page names a step the agent took with a tool that is not Yardbell's.
pub(super) fn own_tool(name: &str) -> String {
    let name: String = name.chars().take(120).collect();
    format!("Its own tool: {name}")
}

pub(super) enum Plan {
    Lines(&'static dyn Backend),
    Acp {
        program: String,
        args: Vec<String>,
        acp: Acp,
        oldest: Option<[u64; 3]>,
    },
}

pub(super) fn not_turned_on(label: &str) -> String {
    format!("{label} is not turned on for Dispatch. Yardbell has not confirmed that it keeps to Yardbell's tools, so you have to turn it on in Settings, Dispatch")
}

// The person's own command wins over the table, since that is the one they turned on.
pub(super) fn plan(runs_on: RunsOn, settings: &DispatchSettings) -> Result<Plan, String> {
    if runs_on.confirmed() {
        return Ok(Plan::Lines(backend::of(runs_on)));
    }
    let label = runs_on.label();
    let known = way(runs_on.name());
    let Some(agreed) = settings.turned_on.get(runs_on.name()) else {
        return Err(match known.map(|w| &w.how) {
            Some(How::No(why)) => format!("Dispatch cannot run on {label}: {why}"),
            Some(_) => not_turned_on(label),
            None => format!(
                "{label} is not turned on for Dispatch, or is no longer one of your agents. Turn it on or pick another in Settings, Dispatch"
            ),
        });
    };
    match known {
        Some(w) if w.command().as_ref() == Some(agreed) => Ok(match &w.how {
            How::Lines(backend, _) => Plan::Lines(*backend),
            How::Acp(acp) => Plan::Acp {
                program: w.program.into(),
                args: acp.args.iter().map(|a| a.to_string()).collect(),
                acp: *acp,
                oldest: w.oldest,
            },
            How::Confirmed | How::No(_) => unreachable!("they have no command"),
        }),
        _ => {
            let mut words = agreed.split_whitespace().map(String::from);
            let program = words.next().ok_or("the agent has no start command")?;
            Ok(Plan::Acp {
                program,
                args: words.collect(),
                acp: PLAIN,
                oldest: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_agent_in_the_settings_has_one_way_or_a_reason() {
        let listed: BTreeSet<String> = crate::agents::builtin()
            .into_iter()
            .map(|a| a.name)
            .collect();
        let known: BTreeSet<String> = WAYS.iter().map(|w| w.name.to_string()).collect();
        assert_eq!(listed, known);
        for w in &WAYS {
            let confirmed = matches!(w.how, How::Confirmed);
            assert_eq!(RunsOn::named(w.name).unwrap().confirmed(), confirmed);
            assert!(!w.read.is_empty(), "{}", w.name);
            match &w.how {
                How::No(why) => assert!(!why.is_empty() && !why.ends_with('.')),
                _ => assert!(!w.limits.is_empty() && !w.program.is_empty(), "{}", w.name),
            }
        }
    }

    #[test]
    fn an_unconfirmed_agent_runs_only_the_command_the_person_turned_on() {
        let qwen = RunsOn::named("qwen").unwrap();
        let mut settings = DispatchSettings::default();
        let refused = |s: &DispatchSettings, r| plan(r, s).err().unwrap();
        assert!(refused(&settings, qwen).contains("you have to turn it on in Settings"));
        let aider = RunsOn::named("aider").unwrap();
        assert!(refused(&settings, aider).contains("cannot use tools from outside"));
        let gone = RunsOn::named("mine").unwrap();
        assert!(refused(&settings, gone).contains("no longer one of your agents"));
        settings
            .turned_on
            .insert("qwen".into(), way("qwen").unwrap().command().unwrap());
        settings
            .turned_on
            .insert("mine".into(), "my-agent serve --acp".into());
        assert!(
            matches!(plan(qwen, &settings), Ok(Plan::Acp { program, .. }) if program == "qwen")
        );
        match plan(gone, &settings) {
            Ok(Plan::Acp { program, args, .. }) => {
                assert_eq!(
                    (program.as_str(), args),
                    ("my-agent", vec!["serve".to_string(), "--acp".into()])
                );
            }
            _ => panic!("the person's own command"),
        }
    }
}
