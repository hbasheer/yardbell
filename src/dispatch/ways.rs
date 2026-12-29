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

const STAY_ON: &str = "Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too.";

// Stands for the names of Yardbell's tools, for an agent that takes no pattern for them.
const EACH_TOOL: &str = "mcp__yardbell__*";

// Stands for a name no settings of the person can hold. Theirs are merged into an agent of the same
// name, where a rule of their own could come last and decide, and `disable` would remove it. The
// name stays the same for a conversation, since a session remembers the agent it ran on.
const AGENT_NAME: &str = "<agent>";
const OWN_AGENT: &str = r#"{"default_agent":"<agent>","agent":{"<agent>":{"mode":"primary","permission":{"*":"deny","yardbell_*":"allow"}}}}"#;
// For any other agent it might start.
const ANY_AGENT: &str = r#"{"*":"deny","yardbell_*":"allow"}"#;
const EACH_ALLOWED: &str = r#""yardbell_*":"allow""#;
const EACH_ENABLED: &str = r#"["yardbell_*"]"#;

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

const fn confirmed(name: &'static str, read: &'static str, limits: &'static str) -> Way {
    Way {
        name,
        program: name,
        read,
        oldest: None,
        limits,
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
    confirmed(
        "claude",
        "2.1.358",
        "Checked: it gets Yardbell's tools, and your own tool servers are left out. Your Claude Code settings still apply, so your hooks and plugins run, and so can the commands and tools you allowed there. Its own tools that ask for no permission, such as reading files, stay on.",
    ),
    confirmed(
        "codex",
        "0.165.0",
        "Checked: its shell is switched off. What remains, such as its file edits and sub-agents, runs in a read-only sandbox, so it can still read files but not change them. Your own tool servers, hooks and plugins are left out. Settings an administrator gives Codex still apply.",
    ),
    confirmed(
        "gemini",
        "0.61.0",
        "Checked: its own tools are denied, and your own tool servers, hooks and extensions are left out. Settings an administrator gives Gemini CLI still apply.",
    ),
    confirmed(
        "opencode",
        "1.14.41",
        "Checked: its own tools are denied, and your own tool servers and plugins are left out. Settings an administrator or an organization gives opencode still apply.",
    ),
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
        "It is told to leave out its shell, file, web, skill and helper tools. Your own tool servers may load too.",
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
        STAY_ON,
        with(&["acp"]),
    ),
    acp(
        "crush",
        "crush",
        "main on 2026-12-28",
        "Its built-in tools are switched off in a settings file in the folder it runs in. Your own tool servers and custom tools may load too.",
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
        "Yardbell does not ask for its shell and file tools, but they stay on when your own Goose settings have them on, as is normal, and so do your other extensions. Yardbell refuses what it asks permission for.",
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
        "Its own tools are switched off when it starts. Your own tool servers may load too.",
        with(&["--acp", "--permission-mode", "default", "--tools", ""]),
    ),
    acp(
        "devin",
        "devin",
        "3000.18.13",
        STAY_ON,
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
        "It is told to refuse its shell, file and web tools. Others it has may stay on. Your own tool servers may load too.",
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
        STAY_ON,
        with(&["acp"]),
    ),
    acp(
        "qoder",
        "qodercli",
        "1.2.6",
        STAY_ON,
        with(&["--acp"]),
    ),
    acp(
        "qoder-cn",
        "qoderclicn",
        "documentation of 2026-12-28",
        STAY_ON,
        with(&["--acp"]),
    ),
    acp(
        "opencode2",
        "opencode2",
        "documentation of 2026-12-28",
        STAY_ON,
        with(&["acp"]),
    ),
    acp(
        "mimo-code",
        "mimo",
        "main on 2026-12-28",
        "Its own tools are denied by an agent definition Yardbell starts it with, under a name made up for the conversation, so a definition of your own cannot change it. Your plugins are left out. Your own tool servers may start too, but it is denied their tools. Hook files in your MiMo Code settings folder still run. With some models it keeps a script tool that can read files in the folder it runs in and read and write the system's temporary folder.",
        Acp {
            args: &["acp"],
            env: &[
                ("MIMOCODE_CONFIG_CONTENT", OWN_AGENT),
                ("MIMOCODE_PERMISSION", ANY_AGENT),
                ("MIMOCODE_DISABLE_PROJECT_CONFIG", "1"),
                ("MIMOCODE_PURE", "1"),
            ],
            ..PLAIN
        },
    ),
    acp(
        "kilo",
        "kilo",
        "7.8.32",
        "Its own tools are denied by an agent definition Yardbell starts it with, under a name made up for the conversation, so a definition of your own cannot change it. Your plugins are left out. Your own tool servers may start too, but it is denied their tools.",
        Acp {
            args: &["acp"],
            env: &[
                ("KILO_CONFIG_CONTENT", OWN_AGENT),
                ("KILO_PERMISSION", ANY_AGENT),
                ("KILO_DISABLE_PROJECT_CONFIG", "1"),
                ("KILO_PURE", "1"),
            ],
            ..PLAIN
        },
    ),
    acp(
        "omp",
        "omp",
        "main on 2026-12-28",
        "Its shell and file tools stay on, since the switch for them hides Yardbell's tools as well. Yardbell refuses the commands and edits it asks about, but it does not ask before every tool. Its extensions, skills and rules are switched off. Your own tool servers may load too.",
        with(&["acp", "--no-extensions", "--no-skills", "--no-rules", "--no-lsp"]),
    ),
    acp(
        "trae",
        "traecli",
        "documentation of 2026-12-28",
        STAY_ON,
        with(&["acp", "serve"]),
    ),
    acp(
        "command-code",
        "command-code",
        "documentation of 2026-12-28",
        "Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Its skills and plugins are switched off. Your own tool servers may load too.",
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
        limits: "Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. It is told not to trust the folder it runs in, which from version 3.12.0 also leaves out your own tool servers.",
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
        "Its own tools, extensions, skills and rules are switched off when it starts. Your own tool servers stay on.",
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
        "Its shell and file tools stay on. It asks before each edit and command, and Yardbell refuses, but it may read files without asking. Your own tool servers may load too.",
        with(&["--acp", "--auto-approve", "false"]),
    ),
    acp(
        "kimi",
        "kimi",
        "2.11.1",
        STAY_ON,
        with(&["acp"]),
    ),
    acp(
        "mistral-vibe",
        "vibe-acp",
        "3.2.8",
        "Only Yardbell's tools are switched on, by name, and it starts with its default agent profile. A profile or approval policy file of your own that replaces a built-in one, such as default.toml or ask.toml, could switch others on.",
        Acp {
            env: &[
                ("VIBE_ENABLED_TOOLS", EACH_ENABLED),
                ("VIBE_DEFAULT_AGENT", "default"),
            ],
            ..PLAIN
        },
    ),
    acp(
        "hermes",
        "hermes",
        "1.0.6",
        STAY_ON,
        with(&["acp"]),
    ),
    acp(
        "autohand",
        "autohand",
        "0.9.16",
        "Yardbell's tools are named one by one as the only ones it may use, which leaves out its shell and file tools.",
        with(&[
            "--acp",
            "--allowed-tools",
            EACH_TOOL,
        ]),
    ),
    acp(
        "muse",
        "muse",
        "1.5.5",
        "Its shell and file tools stay on. It is told to ask before it uses them, and Yardbell refuses, but it may not ask every time. Your own tool servers may load too.",
        with(&["acp", "--approval-mode", "untrusted"]),
    ),
    acp(
        "openhands",
        "openhands",
        "main on 2026-12-28",
        "Its shell and file tools stay on. It asks before each step, and Yardbell refuses. Your own tool servers may load too.",
        with(&["acp"]),
    ),
    acp(
        "interpreter",
        "interpreter",
        "main on 2026-12-28",
        "Its shell stays on, in its read-only sandbox, so it can still read your files. Yardbell refuses what it asks permission for. Your own tool servers may load too.",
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
        "Its own tools are switched off and only Yardbell's tool server is loaded. Your own OpenClaude hooks and plugins still run.",
        &lines::OpenClaude,
        "openclaude -p --output-format stream-json --tools \"\" --strict-mcp-config",
    ),
    lines(
        "amp",
        "amp",
        "documentation of 2026-12-28",
        "It is told to switch off its own tools in a settings file it starts with. Your own tool servers may load too. Its conversations are kept on Amp's servers.",
        &lines::Amp,
        "amp --execute --stream-json --settings-file --mcp-config",
    ),
    lines(
        "pi",
        "pi",
        "1.12.0",
        "Its own tools, extensions and skills are switched off when it starts, apart from its support for tool servers. Your own Pi tool servers load too.",
        &lines::Pi,
        "pi --mode json --no-builtin-tools --no-extensions -e builtin:mcp --no-skills --no-context-files --approve",
    ),
    lines(
        "jcode",
        "jcode",
        "1.12.0",
        "Its own tools are switched off when it starts. Your own tool servers may load too.",
        &lines::Jcode,
        "jcode run --ndjson",
    ),
    lines(
        "dsh",
        "dst",
        "0.21.4",
        "Its own tools stay on, in its read-only mode, so it can still read your files. Your own tool servers may load too.",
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

// An agent reads a message that starts like a flag, a file or a command as that, and may run it
// outside every limit. JavaScript also trims a byte order mark.
pub(super) fn as_message(mut text: String) -> String {
    let start = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if start.starts_with(['-', '@', '/', '!']) {
        text.insert_str(0, "My message: ");
    }
    text
}

impl Acp {
    // The agent Yardbell defines for a conversation, for those that take a definition.
    pub(super) fn own_agent(&self, conversation: &str) -> Option<String> {
        let defines = self.env.iter().any(|(_, text)| text.contains(AGENT_NAME));
        defines.then(|| format!("yardbell-{conversation}"))
    }

    pub(super) fn env_for(&self, conversation: &str) -> Vec<(&'static str, String)> {
        let list = |each: &dyn Fn(&str) -> String| backend::TOOLS.map(each).join(",");
        let allowed = list(&|tool| format!(r#""yardbell_{tool}":"allow""#));
        let enabled = list(&|tool| format!(r#""yardbell_{tool}""#));
        let agent = self.own_agent(conversation).unwrap_or_default();
        let spelled = |text: &str| {
            text.replace(AGENT_NAME, &agent)
                .replace(EACH_ALLOWED, &allowed)
                .replace(EACH_ENABLED, &format!("[{enabled}]"))
        };
        self.env
            .iter()
            .map(|(n, text)| (*n, spelled(text)))
            .collect()
    }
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

fn spelled_out(arg: &str) -> String {
    if arg != EACH_TOOL {
        return arg.into();
    }
    let names = backend::TOOLS.map(|tool| format!("mcp__yardbell__{tool}"));
    names.join(",")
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
                args: acp.args.iter().map(|a| spelled_out(a)).collect(),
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
    use serde_json::{json, Value};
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

    // Autohand checks a tool's name word for word, so one left out here could not be used.
    #[test]
    fn autohand_is_given_the_name_of_every_tool_and_no_other() {
        let autohand = RunsOn::named("autohand").unwrap();
        let command = way("autohand").unwrap().command().unwrap();
        assert_eq!(command, "autohand --acp --allowed-tools mcp__yardbell__*");
        let mut settings = DispatchSettings::default();
        settings.turned_on.insert("autohand".into(), command);
        let Ok(Plan::Acp { args, .. }) = plan(autohand, &settings) else {
            panic!("an ACP agent")
        };
        let named: Vec<&str> = args[2].split(',').collect();
        assert_eq!(named.len(), backend::TOOLS.len());
        assert!(backend::TOOLS
            .iter()
            .all(|tool| named.contains(&format!("mcp__yardbell__{tool}").as_str())));
    }

    #[test]
    fn a_warning_says_what_stays_on() {
        const CODEX: &str = "shell is switched off. What remains, such as its file edits and sub-agents, runs in a read-only sandbox, so it can still read files but not change them";
        let limits = |name: &str| way(name).unwrap().limits;
        for name in [
            "cursor",
            "goose",
            "omp",
            "kiro",
            "cline",
            "muse",
            "openhands",
            "interpreter",
            "dsh",
        ] {
            assert!(limits(name).contains("stay"), "{name}: {}", limits(name));
        }
        for name in [
            "aug",
            "pi",
            "crush",
            "goose",
            "codebuddy",
            "jcode",
            "copilot",
        ] {
            assert!(limits(name).contains("our own"), "{name}: {}", limits(name));
        }
        // Claude Code is started without a limit on these, so nothing may promise one.
        assert!(limits("claude").contains("your hooks and plugins run"));
        assert!(limits("claude").contains("commands and tools you allowed there"));
        assert!(limits("openclaude").contains("hooks and plugins still run"));
        assert!(limits("codex").contains(CODEX));
        for name in ["codex", "gemini", "opencode"] {
            assert!(limits(name).contains("administrator"), "{name}");
        }
        let docs = include_str!("../../docs/agents.md");
        for w in WAYS.iter().filter(|w| !w.limits.is_empty()) {
            assert!(
                matches!(w.how, How::Confirmed) || docs.contains(w.limits),
                "{}: the docs say something else",
                w.name
            );
        }
        for (place, text) in [
            ("usage.md", include_str!("../../docs/usage.md")),
            ("SECURITY.md", include_str!("../../SECURITY.md")),
        ] {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(text.contains(CODEX), "{place}");
        }
        let security = include_str!("../../SECURITY.md");
        let rows = docs.lines().skip_while(|l| !l.starts_with("| Agent | How"));
        let unconfirmed: Vec<&str> = rows
            .skip(2)
            .map_while(|l| l.strip_prefix("| ")?.split(" |").next())
            .collect();
        assert_eq!(unconfirmed.len(), 33);
        let listed = security.split_whitespace().collect::<Vec<_>>().join(" ");
        let (last, others) = unconfirmed.split_last().unwrap();
        let all = format!("{} and {last}", others.join(", "));
        assert!(listed.contains(&all), "SECURITY.md does not name {all}");
    }

    // As both merge settings: a key that is there keeps its place, a new one goes to the end.
    fn merged(under: Vec<(String, Value)>, over: &Value) -> Vec<(String, Value)> {
        let mut all = under;
        for (key, value) in over.as_object().unwrap() {
            match all.iter_mut().find(|(k, _)| k == key) {
                Some(place) => place.1 = value.clone(),
                None => all.push((key.clone(), value.clone())),
            }
        }
        all
    }

    // Kilocode and MiMo Code merge the environment into the person's settings, put the general
    // rules under those of an agent, and let the last rule that matches decide.
    #[test]
    fn no_settings_of_the_person_change_yardbells_agent() {
        for (name, prefix) in [("kilo", "KILO"), ("mimo-code", "MIMOCODE")] {
            let How::Acp(acp) = &way(name).unwrap().how else {
                panic!("an ACP agent")
            };
            let env = acp.env_for("k3v9");
            let of = |what: &str| {
                let name = format!("{prefix}_{what}");
                env.iter().find(|(n, _)| *n == name).unwrap().1.clone()
            };
            let config: Value = serde_json::from_str(&of("CONFIG_CONTENT")).unwrap();
            let own = config["default_agent"].as_str().unwrap();
            assert_eq!(Some(own), acp.own_agent("k3v9").as_deref());

            // What the person could have found out: a name from an earlier version or conversation.
            let held = ["yardbell-dispatch".into(), acp.own_agent("k3va").unwrap()];
            let same_name = held.iter().any(|name| name == own);
            assert!(!same_name, "{name}: `disable` there would remove it");
            let agent = &config["agent"][own];
            assert_eq!(agent["mode"], "primary");
            let theirs = || {
                vec![
                    ("*".to_string(), json!("ask")),
                    ("bash".into(), json!("allow")),
                ]
            };
            let of_agent = if same_name { theirs() } else { Vec::new() };
            let mut rules = theirs();
            rules.extend(merged(of_agent, &agent["permission"]));
            let decides = |tool: &str| {
                let fits = |rule: &str| match rule.strip_suffix('*') {
                    Some(start) => tool.starts_with(start),
                    None => tool == rule,
                };
                let last = rules.iter().rfind(|(rule, _)| fits(rule)).unwrap();
                last.1.as_str().unwrap().to_string()
            };
            assert_eq!(decides("bash"), "deny", "{name}");
            assert_eq!(decides("yardbell_extra_run"), "deny", "{name}");
            for tool in backend::TOOLS {
                assert_eq!(decides(&format!("yardbell_{tool}")), "allow", "{name}");
            }
            let general: Value = serde_json::from_str(&of("PERMISSION")).unwrap();
            assert_eq!(general, agent["permission"]);
            assert_eq!(of("PURE"), "1");
        }
        let How::Acp(vibe) = &way("mistral-vibe").unwrap().how else {
            panic!("an ACP agent")
        };
        let enabled: Vec<String> = serde_json::from_str(&vibe.env_for("k3v9")[0].1).unwrap();
        assert_eq!(enabled, backend::TOOLS.map(|t| format!("yardbell_{t}")));
        assert!(vibe.own_agent("k3v9").is_none());
    }

    #[test]
    fn every_warning_says_what_an_agent_with_a_shell_could_reach() {
        const RISK: &str = "An agent whose shell or file tools may stay on runs as you. It could read your saved secrets and change Yardbell's settings, including turning agents on and switching approval off.";
        for (place, text) in [
            (
                "the web page",
                include_str!("../../web/src/lib/dispatch-agents.ts"),
            ),
            (
                "the older settings page",
                include_str!("../../assets/settings.js"),
            ),
            (
                "the phone",
                include_str!("../../mobile/src/settings/server/dispatchModel.ts"),
            ),
            ("the docs", include_str!("../../docs/usage.md")),
        ] {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(text.contains(RISK), "{place}");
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
