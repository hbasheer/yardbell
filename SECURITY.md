# Security policy

Yardbell gives anyone who logs in a full shell on every machine it manages. Please treat it with the
same care as an ssh key.

## How Yardbell is meant to be deployed

- It listens only on `127.0.0.1` and the host's mesh VPN address, never on all interfaces.
- Every page, API call and websocket requires the passcode cookie. Five wrong passcodes in
  a minute lock that address out for five minutes.
- Requests that change anything must come from Yardbell's own origin.
- Secrets, such as the tokens of the MCP servers given to sessions, never go on a command line, where
  every account on a shared machine can read them with `ps`. They travel over ssh's standard input
  into files only your account can read. Text typed into a session, by Dispatch, a review or the
  MCP `send_to_session` tool, travels the same way. When Dispatch runs on Codex, it gets its token
  for Yardbell's MCP server from an environment variable and its message on standard input, never as
  arguments.
- Dispatch's steps in Yardbell go through Yardbell's MCP server, whose approval setting and rules
  decide each of them, on every agent. They cover Yardbell's tools, not what an agent does without
  them, and that differs by agent. [What the four agents keep of
  yours](docs/usage.md#what-the-four-agents-keep-of-yours) has the details:
  - **Claude Code** gets Yardbell's tools, and your own MCP servers are left out. Your Claude Code
    settings still apply, so your hooks and plugins run, and so can commands and tools you allowed
    there, and its own tools that ask for no permission, such as reading files, without a question
    from Yardbell. A message that starts with `/` can run one of your commands or skills.
  - **Codex** never reads your `~/.codex/config.toml`, so servers and approval settings there play
    no part. Its shell is switched off. What remains, such as its file edits and sub-agents, runs in
    a read-only sandbox, so it can still read files but not change them. Its hooks and plugins are
    off.
  - **Gemini CLI** and **opencode** are denied their own tools, and your own MCP servers and
    plugins, and Gemini CLI's hooks, extensions and skills, are left out.
  - Settings an administrator gives Codex or Gemini CLI, or an administrator or an organization
    gives opencode, still apply and can start hooks or servers of their own.
- These agents have limits that are **not confirmed and were never tested**: Amp, Antigravity,
  Auggie, Autohand Code, Cline, CodeBuddy, Command Code, Copilot CLI, Crush, Cursor Agent, DeepSeek
  Harness, Devin, Droid, Goose, Grok, Hermes, Jcode, Kilocode, Kimi, Kiro, MiMo Code, Mistral Vibe,
  Muse, OMP, Open Interpreter, OpenClaude, OpenCode 2, OpenHands, Pi, Qoder CLI, Qoder CLI China,
  Qwen Code and Trae. The same goes for an agent you added yourself. Each is off until you turn it
  on. It could run commands, change files or use the internet outside your approval rules, read your
  saved secrets and change Yardbell's settings, so turn on only one you would trust with that. [The
  table](docs/agents.md#dispatch-on-these-agents) says what is known of each.
- Dispatch reaches your integrations, the MCP servers set in Settings, through Yardbell too. Its
  agent never gets their sign-ins or secrets, and saved secrets are taken out of what they answer. A
  tool runs without a step only when its server marks it as read-only and its name agrees. That mark
  is the server's own claim, which Yardbell cannot check, so connect only servers you trust.
- Tokens live in `secrets.yml`, mode 600 in a mode 700 folder, and `yardbell.yml` (also mode 600)
  refers to them by name as `${secret:NAME}`, so the config can be read or shared without them.
  Yardbell fills a reference in only where the value is used and never writes it back to the
  config, the logs, the UI or an error message. Settings never shows a saved secret again.
- Do not expose Yardbell to the public internet, a shared LAN, or through a reverse proxy you do not
  control.

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting
(Security > Report a vulnerability) on this repository. Include the version, a description, and
steps to reproduce. You should hear back within a week.
