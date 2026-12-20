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
- Dispatch can only act through Yardbell's MCP server, whose approval setting and rules decide
  every step. On Claude Code it is allowed only Yardbell's tools. On Codex the same holds: Codex's
  own shell, browser and other tools that act outside its sandbox are turned off, it runs in a
  read-only sandbox, so its file edits and sub-agents cannot write anything, and it never reads your
  `~/.codex/config.toml`, so servers and approval settings there play no part.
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
