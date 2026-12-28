# Configuring Yardbell

Yardbell reads one YAML file: `~/.config/yardbell/yardbell.yml`. You can point it elsewhere with
`--config <path>` or the `YARDBELL_CONFIG` environment variable.

Most settings can also be changed on the **Settings** page and machines can be added with
**Add machine**, so you rarely need to edit the file by hand after the first setup. This guide
explains every setting so you know what the UI is doing.

## 1. First setup in five steps

1. **Copy the example.**

   ```sh
   mkdir -p ~/.config/yardbell
   cp yardbell.example.yml ~/.config/yardbell/yardbell.yml
   ```

2. **Describe the machine Yardbell runs on** (the host). Keep exactly one machine with `local: true`
   and set its `mesh_ip` to the host's address on your mesh VPN (how to find it is below). Your
   phone will reach Yardbell at `http://<that address>:<port>`.

3. **Pick your mesh VPN** with `mesh:` (`tailscale`, `nordvpn`, `headscale`, `netbird`, `zerotier`
   or `none`).

4. **Set the passcode.** This also writes the cookie signing key into the file.

   ```sh
   yardbell passcode
   ```

5. **Start and check.**

   ```sh
   yardbell          # opens http://localhost:4000
   yardbell doctor   # checks config, VPN, and every machine
   ```

Add the other machines from **Add machine** in the UI. It finds them on your mesh, sets up ssh, and
writes them into this file for you.

## 2. A complete example

```yaml
port: 4000
poll_seconds: 5
host_terminal: iterm2
mesh: tailscale

ticket_pattern: '^[a-z]+-\d+'
forward_services: [web, api, mailpit]
workspaces: ['*', '*/*']

machines:
  - name: studio            # the Mac you sit at; Yardbell runs here
    local: true
    mesh_ip: 100.101.7.20
    root: ~/code

  - name: devbox            # a Linux box with lots of RAM
    ssh: devbox
    mesh_ip: 100.101.7.31
    port_prefix: 1
    root: ~/code

  - name: laptop
    mesh_ip: 100.101.7.44
    port_prefix: 2
    root: ~/Projects
    workspaces: ['*']       # this machine keeps repos one level deep only
```

## 3. Top-level settings

### `port` (default `4000`)

The port of the web UI on the host. Change it if 4000 is taken. Needs a restart.

### `poll_seconds` (default `5`)

How often Yardbell checks every machine. Open pages show each check as soon as it finishes, and a
machine is checked again right after you start, stop or answer a session there, so this sets how
soon a change made elsewhere shows. Lower is snappier, higher is quieter. Applies on the next
check, no restart needed.

### `host_terminal` (default `none`)

What the **Terminal app** button does when you open Yardbell on the host itself:

| Value | Effect |
|---|---|
| `iterm2` | opens a new iTerm2 window attached to the session (macOS) |
| `terminal` | opens Terminal.app (macOS) |
| `none` | hides the button; use **Open** (the browser terminal) instead |

### `mesh` (default `none`)

The mesh VPN your machines share. Yardbell uses it to show VPN status, explain why a machine is
unreachable, list peers in Add machine, and offer **Turn on**. See
[Mesh VPN support](running.md#mesh-vpn-support) for what each provider can do. Change it on
the Settings page, which also updates every machine's address for you.

### `ticket_pattern` (default empty)

A regular expression matched against branch names to show a ticket id. The match is uppercased.
Matching is case-insensitive. Leave it empty to hide tickets.

| Tracker | Branch example | Pattern |
|---|---|---|
| Linear or Jira, any team key | `eng-142-fix-login` | `'^[a-z]+-\d+'` |
| Only specific keys | `ops-31-rotate-certs` | `'^(eng\|ops)-\d+'` |
| GitHub issue number in front | `142-fix-login` | `'^\d+'` |
| Prefix style | `feature/ENG-142-login` | `'[a-z]+-\d+'` (no `^`) |

Always single-quote the pattern in YAML.

### `forward_services` (default empty)

Docker Compose service names whose published ports are tunnelled to the host. Only services listed
here are forwarded. To see your service names, run this in a project folder on that machine:

```sh
docker compose ps --format '{{.Service}}  {{.Ports}}'
```

Pick the ones you open in a browser (web apps, APIs, Mailpit, Storybook). Databases usually do not
need to be forwarded.

### `workspaces` (default empty)

Folder patterns, relative to each machine's `root`, where Yardbell looks for git checkouts. They feed
the folder list, branches, tickets and port detection. A folder only counts if it contains `.git`.

| Your layout | `workspaces` |
|---|---|
| `~/code/api`, `~/code/web` | `['*']` |
| `~/code/acme/api`, `~/code/acme/web` | `['*/*']` |
| both of the above | `['*', '*/*']` |
| one repo plus numbered copies `~/code/app`, `~/code/slots/slot1` | `['app', 'slots/slot*']` |

Sessions running in any other git folder (for example a worktree Yardbell created) are detected
anyway; `workspaces` only decides which folders are listed up front.

### `default_agent` (default `claude`)

The agent preselected in New session until you pick another one; after that, the browser
remembers your last pick. Must be a built-in agent or one listed under `agents`.

### `agents` (optional)

Yardbell knows Claude Code, Codex, Gemini CLI, Qwen Code, opencode, Copilot CLI, Cursor Agent,
Crush, Goose and Aider without any config (see
[AI agents](agents.md#ai-agents) for their commands). List agents here to add another
one or to change how a built-in one starts:

```yaml
agents:
  - name: amp                     # lowercase letters, digits and -
    label: Amp                    # optional, shown in the UI
    command: amp                  # run in a new tmux session, through your login shell
    resume: amp threads continue  # used by "Continue the last conversation" and Resume
  - name: codex                   # a built-in name replaces that agent's commands
    command: codex --full-auto
    resume: codex resume --last --full-auto
  - name: my-agent
    command: npx my-agent
    resume: npx my-agent --continue
    process: my-agent             # optional: the process name to look for
    prompt_arg: --task            # optional: how it takes a starting task, "" for an argument
```

`prompt_arg` lets Dispatch and the MCP `start_session` tool start the agent with a task. Empty
(`""`) passes the task as the last argument (`claude 'fix the login bug'`); a flag passes it after
that flag (`gemini -i 'fix the login bug'`). Built-in agents already have it, except Crush, Goose
and Aider, whose interactive modes take no starting task. Without it, starting that agent with a
task fails with a message saying so.

Yardbell finds running sessions by process name: the `process` value, or else the program in
`command` (`goose session` looks for `goose`). Check the name with `pgrep -fl <name>` on that
machine while the agent runs. The agent must be installed on each machine where you use it; Add
machine lists which ones it finds.

### `phone_notifications` (optional)

Which notifications the Yardbell app for Android shows: an agent waiting for you, a session ended or
stuck, a machine down or back, a machine's memory at 95%, pipelines, proposals, a question from the AI,
and what happens to your sessions' pull and merge requests. The app gets them over its own connection
to the server, so there is nothing to set up. The **Phone notifications** section of the Settings
page edits these switches.

```yaml
phone_notifications:
  wait_minutes: 2           # agent waiting; 0 = right away
  agent_waiting: true
  session_ended: true
  session_stuck: true
  machines: true            # down and back
  memory: true
  pipeline_waiting: true
  pipeline_finished: true
  proposals: true
  ai_asks: true
  pull_ci_failed: true
  pull_conflicts: true
  pull_ready: true
  pull_merged: true
  deploy_steps: true
  pull_closed: true
  limit_reset: true
```

Every key is optional. The values above are the defaults. Older configs may still have `server`,
`topic` and `token` from when notifications went through ntfy; they are ignored.

| Key | Default | Meaning |
|---|---|---|
| `wait_minutes` | `2` | How long an agent must stay waiting before the phone is told. If you answer it sooner, nothing is sent. `0` sends right away. From 0 to 60. |
| `agent_waiting` | `true` | Notify when an agent is waiting for you. |
| `session_ended` | `true` | Notify when a session ends. |
| `session_stuck` | `true` | Notify when a session that Dispatch started is [stuck](usage.md#sessions-that-get-stuck), or ended without a result. |
| `machines` | `true` | Notify when a machine has been down for a minute and when it comes back. |
| `memory` | `true` | Notify when a machine's memory reaches 95%. |
| `pipeline_waiting` | `true` | Notify when a pipeline run waits for you. |
| `pipeline_finished` | `true` | Notify with the first line of a pipeline run's report. |
| `proposals` | `true` | Notify when a proposal waits in the Proposals inbox. |
| `ai_asks` | `true` | Notify when Yardbell's AI asks you something with a card on Now, see [What the AI does](usage.md#what-the-ai-does). **The AI asks** in Settings. A phone app from before this switch leaves it as it is when it saves. |
| `pull_ci_failed` | `true` | Notify when CI fails on a session's pull or merge request, once per commit. |
| `pull_conflicts` | `true` | Notify when a session's pull or merge request gets merge conflicts with its base branch. |
| `pull_ready` | `true` | Notify when it is approved or within the risk `tap_merges_up_to` allows, green and free of conflicts. |
| `pull_merged` | `true` | Notify when it is merged. |
| `deploy_steps` | `true` | Notify when a merged pull or merge request has deploy steps to do. |
| `pull_closed` | `true` | Notify when it is closed without merging. |
| `limit_reset` | `true` | Notify when an agent that stopped at its usage limit can go on, because the reset time it printed has passed. |

### `activity_log` (optional)

Which entries the log in **Activity** shows before you pick a kind, and how long the
[Activity log](usage.md#activity) is kept. Kinds left out are still written down. The **Activity
log** section of the Settings page edits these, and Dispatch cannot change them.

```yaml
activity_log:
  pulls: true
  runs: true
  sessions: true
  decisions: true
  settings: true
  small: false    # also what says little, such as a session that went idle
  keep_months: 6   # 3, 6 or 12; without it the log is kept forever
```

A month goes once its last day is more than that many months ago, so at least that much is kept:
with 3 months on 21 December 2026, August 2026 and earlier go. Yardbell checks when it starts and
every hour, and each delete leaves a Settings line in the Activity log. Saving a shorter time in
Settings asks first when months would go.

### `deploy_steps` (optional)

What Yardbell does for [deploy steps](usage.md#deploy-steps), the steps production needs before or
after a change is deployed. The **Deploy steps** section of the Settings page edits these.

```yaml
deploy_steps:
  ask_agents: true
  suggest: true
  migrations: true
```

All keys are optional, and the values above are the defaults, which are not written to the file.

| Key | Default | Meaning |
|---|---|---|
| `ask_agents` | `true` | Ask the sessions Yardbell starts, and pipeline steps that write code, to end with their deploy steps, naming an ENV key but never its value. Off, nothing is added to prompts, and a list an agent writes anyway is still read. Sessions started by hand outside Yardbell are never read. |
| `suggest` | `true` | Suggest steps from each pull or merge request's commit messages and change: a sentence that names the deploy, a new rake task that backfills or fixes data, a new ENV key, a flag added or removed. You keep or drop each one. Off, Yardbell reads neither. |
| `migrations` | `true` | Suggest a step before the deploy for a pull or merge request that adds a migration file: "Run the new migrations with `bin/rails db:migrate`" for a Rails `db/migrate` folder (or `db/<name>_migrate`), and "Run the new database migrations" for `db/clickhouse` and other `migrations` folders. An edited old migration does not count. Only read while `suggest` is on. Turn it off where the deploy runs migrations by itself. |

### `health_checks` (optional)

Plain checks that tell you when automation is quietly stuck, explained in
[Health checks](automation.md#health-checks). The **Health checks** section of the Settings page edits
these.

```yaml
health_checks:
  nudge: true          # type a short message into a session that stopped moving
  nudge_minutes: 20    # after this long, from 5 to 240
  run_queued: true
  run_queued_minutes: 120
  run_waiting: true
  run_waiting_minutes: 240
  step_quiet: true
  step_quiet_minutes: 30
  ci_pending: true
  ci_pending_minutes: 120
  trigger_failing: true
  trigger_failing_minutes: 60
  memory_short: true
  memory_short_minutes: 60
```

Every key is optional. The values above are the defaults. Each time can be from 5 to 10080 minutes,
and `nudge_minutes` up to 240. The nudge is for sessions that Dispatch started, see
[Sessions that get stuck](usage.md#sessions-that-get-stuck). With `nudge: false` such a session gets
its card after that time and nothing is typed. Who was nudged is kept in `automatic.json` in the
state folder.

### `connectors` (optional)

Outside tools pipelines can take work from and call. **Settings, Connections** edits them, and
[Connectors](automation.md#connectors) explains each key with examples.

```yaml
connectors:
  - id: tracker                       # used in pipelines
    name: Tracker
    enabled: true                     # default true
    base_url: https://api.example.com/1  # https, or http with allow_private
    allow_private: false              # may reach private and mesh addresses
    headers:
      Authorization: 'Bearer ${secret:tracker}'  # a login header must use a secret
    params:
      - { name: board, label: Board, options: boards }  # a choice in the builder
      - { name: label, label: Label, filter: true }     # optional, narrows what starts a run
    calls:
      list:
        request: { method: GET, path: /items, query: { open: 'true', label: '{{label}}' } }
        map: { item_id: id, title: name, state: status }
        page: { style: number, param: page, size: 50, max_pages: 20 }
```

Plain header values are allowed only for `accept`, `content-type`, `user-agent` and names ending
`-version`. Paths must start with `/`. A call may have at most 3 `before` requests, and `max_pages` runs
from 1 to 100.

A connector may go through a server under `mcp_servers` instead of an address. It then has `server`
in place of `base_url` and no `headers`, and each call has `tool` and `arguments` in place of
`request`. Mark a call that only reads with `kind: lookup`. A call with no `kind` counts as a change.
`items: lists[].cards` reads rows grouped under a parent, and `_parent.id` in a `map` reads from that
parent.

```yaml
connectors:
  - id: cards
    server: tracker
    calls:
      list:
        tool: readCards
        kind: lookup
        arguments: { board: '{{board}}' }
        items: lists[].cards
        map: { item_id: id, title: name, state: _parent.id }
```

### `mcp_servers` (optional)

Other MCP servers for [Dispatch](usage.md#integrations), pipelines and the Claude Code sessions
Yardbell starts. Yardbell calls them itself for Dispatch and pipelines, and sessions get them through
`--mcp-config`. The **Connections** section of the Settings page edits this list.

```yaml
mcp_servers:
  - name: github                                       # letters, digits, - and _
    # allow_private: true    only for your own server: lets sign-in and calls reach a private address
    command: npx -y @modelcontextprotocol/server-github  # runs on the machine; split on spaces
    env: {GITHUB_PERSONAL_ACCESS_TOKEN: '${secret:github}'}
  - name: linear
    url: https://mcp.linear.app/mcp                    # or an HTTP server
    headers: {Authorization: 'Bearer ${secret:linear}'}
    machines: [mini]                                   # optional; empty means every machine
```

`machines` limits the sessions that get a server. Dispatch uses one only when Yardbell's own machine
is among them, or when the list is empty.

Each server needs either `command` or `url`. Keep tokens out of `yardbell.yml`: store them as
[secrets](#secrets) and write `${secret:NAME}` where they go, in a header, an `env` value or the
URL. Quote such a value in YAML, since it contains `{` and `}`. Plain values still work.

The values often hold tokens, so they never go on a
command line, where every account on the machine could read them with `ps`. When a Claude Code
session starts, Yardbell sends the machine's servers over ssh's standard input into
`~/.cache/yardbell/mcp/mcp-<hash>.json` on that machine (`$XDG_CACHE_HOME` if it is set), a file
only your account can read in a folder only your account can open, and passes Claude Code that
file's path. Every start and resume writes it again, sessions with the same servers share one file,
and files left by an older list are removed after 30 days.

### Secrets

Named secrets live in `secrets.yml`, in the same folder as `yardbell.yml`
(`~/.config/yardbell/secrets.yml` by default). Yardbell saves it readable only by your account
(mode 600) and makes that folder private (mode 700). The **Secrets** list under **Connections** in
Settings adds, replaces and deletes them. A value is write-only there: once saved it is never
shown again, only its name, the date it was set and the servers that use it.

```yaml
# secrets.yml, written by Yardbell
linear:
  value: lin_api_...
  updated: 2026-10-28T09:30:00Z
github: ghp_...          # a value written by hand needs no date
```

`yardbell.yml` refers to a secret as `${secret:NAME}`, where `NAME` is letters, digits, `-` and
`_`, at most 64 of them. Anything around the reference stays as written, so
`Bearer ${secret:linear}` becomes `Bearer lin_api_...`. References work in the `url`, `headers`
and `env` of an MCP server, and Yardbell uses them for its own `mcp_token` and `cookie_key`. There
is no escape: `${secret:` always starts a reference, and one that is not closed with `}` or has a
bad name stops `yardbell.yml` from loading, with a message that says where.

A reference is filled in only when the value is used: while Yardbell writes a session's MCP config
on its machine, when it calls a server for Dispatch or a pipeline, and when it checks the MCP token
or the login cookie.
The filled-in value never goes back into `yardbell.yml`, the logs, `/state`, the Settings page or
an error message. A session whose servers need a secret that is not set does not start, and the
message names the server and the secret.

**Moving values out of `yardbell.yml`.** When `yardbell.yml` still holds header or `env` values,
the MCP token or the cookie key itself, the Secrets list shows them and offers **Move to
secrets**. Values whose names look secret (`Authorization`, `GITHUB_TOKEN`, `API_KEY` and the like)
start ticked. Nothing moves until you press the button, so a value such as `GITHUB_HOST` is never
moved unless you tick it. Each value goes to a secret named after its server (or the server and
the variable, when one server has several) and an `Authorization` header keeps its scheme, so
`Bearer lin_api_...` becomes `Bearer ${secret:linear}`. Yardbell writes `secrets.yml` first,
reads every moved value back, and only then rewrites `yardbell.yml`, so if any step fails, each
value is still in one file or the other. The move cannot be undone with **Undo**, which would put
the values back, and older `yardbell.yml.bak-` copies still hold them, so delete those once the
move is done.

### `dispatch` (optional)

How the Dispatch page works. The **Dispatch** section of the Settings page edits it. For when to
use instructions, memory or rules, and example rule sets, see
[Dispatch rules, instructions and memory](automation.md#dispatch-rules-instructions-and-memory).

```yaml
dispatch:
  instructions: |                 # added to Dispatch's prompt, followed before its defaults
    acme/web work goes to devbox unless it is down.
    Branch names look like eng-1234-short-name.
  agent: codex                    # agent it starts in new sessions; empty uses default_agent
  runs_on: codex                  # what Dispatch itself runs on: claude (the default), codex, gemini, opencode or another agent
  model: haiku                    # sonnet, opus or haiku; empty uses Claude Code's default
  codex_model: gpt-6.1-sol        # the Codex model when runs_on is codex; empty uses Codex's default
  gemini_model: gemini-2.5-pro    # the same for gemini
  opencode_model: anthropic/claude-sonnet-5-6  # the same for opencode, as provider/model
  approval: prompt                # prompt (the default), allow or deny
  rules:                          # optional, see below
    - action: stop_session
      approval: deny
    - action: start_session
      machine: devbox
      folder: acme/*
      approval: allow
    - action: remember            # changes to Dispatch's memory
      approval: allow
```

`instructions` is at most 4000 characters. `runs_on` chooses the agent Dispatch itself runs on the
host: `claude`, `codex`, `gemini`, `opencode`, or the name of another agent you turned on in Settings
(see [Agents Dispatch can run on](usage.md#agents-dispatch-can-run-on)); `agent` only chooses what it
starts on the machines. `model` stays the
Claude Code model whichever `runs_on` says, so switching never leaves an invalid model behind.
`codex_model` is any Codex model name, up to 64 letters, digits, dots, dashes and underscores, and
Settings suggests the ones in Codex's own list and says when the name is not in it. `gemini_model`
follows the same rule, and `opencode_model` is a provider and a model, up to 128 characters. A change to
`runs_on` only applies to new conversations, since a conversation stays on the agent it started on.
A change to a model applies from the next message, in open conversations too. With
`runs_on` and these models at their defaults none is written to `yardbell.yml`, so an older version
still reads it. A version from before `gemini` and `opencode` refuses the file while `runs_on` names
any agent but `claude` and `codex`, so switch back to one of those before you go back to it.

`turned_on` holds the agents without confirmed limits that you turned on, each with the command you
agreed to. Settings writes it. An entry whose command is not what Yardbell would start now is dropped.

`approval` decides what happens when Dispatch starts, stops, types into or reviews a session:
`prompt` makes it a step that waits for you to approve, edit or reject it, `allow` runs it at once
(it still shows up as a card), and `deny` refuses it. `prompt` and `allow` are the names to use.
`ask` and `auto`, the names earlier versions used, mean the same, and Yardbell writes `approval`
with them when it saves, so a config stays readable by Yardbell 0.7.0. Rules use `allow`, `prompt`
and `deny`.

`rules` decide some steps differently from `approval`. Each rule has:

| Key | Required | Meaning |
|---|---|---|
| `action` | no | `start_session`, `stop_session`, `send_to_session`, `review_session`, `scan_folder`, `remove_worktree`, `integrate_branches`, `push_branch`, `merge_pull`, `move_session`, `remember`, `run_command` (a pipeline's [Run a command](automation.md#run-a-command) step, which only a `deny` stops), or `any` (the default). |
| `machine` | no | A machine name, or `any` (the default). |
| `folder` | no | A folder pattern. Empty matches every folder. |
| `approval` | yes | `allow`, `prompt` or `deny`. |

A folder pattern is a folder's name as the folder list shows it, relative to the machine's `root`
(like `acme/web`), or an absolute path (like `/srv/apps/**`), and it covers the folders inside it.
`*` matches any part of one folder name, `**` matches across folders and `?` matches one character.
For a new session the folder is the one it starts in, for a review the folder of the session it
reviews, for stopping, typing into or moving a session that session's folder, and for removing a
worktree, integrating or pushing the folder or path the step names.

Which rule decides:

1. A matching rule with `deny` always wins.
2. Otherwise the matching rule that names the most of `action`, `machine` and `folder` wins. Between
   two that name as many, the one with the longer folder pattern wins, and if they still tie,
   `prompt` beats `allow`. The order of the list never matters.
3. When no rule matches, `approval` decides.

`remember` steps, Dispatch's changes to its memory, are decided apart from the others. Only a rule
with `action: remember` decides them, so an `any` rule never does, and a `remember` rule leaves
`machine` and `folder` out, since the memory is on no machine or folder. Without such a rule a
change always waits for you, even with `approval: allow`, and `approval: deny` refuses it. The
memory itself is not in `yardbell.yml`: it is `dispatch/memory.md` in the state folder, with its
history next to it in `dispatch/memory-history.json`, both readable only by your account, see
[Memory](usage.md#memory).

When Yardbell cannot tell which folder a session is in, for example a session it does not see, a
rule with a `folder` only matches it if that rule denies. A refused step never becomes a card:
Dispatch gets an error that names the rule and tells you about it. A step that a rule made wait or
run says which rule on its card. Yardbell refuses to load rules with an unknown action or machine,
a folder starting with `~`, a rule that names nothing (set `approval` instead) or two rules for the
same steps, and says which rule is wrong.

### `voice` (optional)

Voice input for Dispatch: a microphone button in its message box records what you say and types it
out. The **Voice** section of the Settings page edits it, and its **Test** button checks the pieces
without saving.

```yaml
voice:
  input: local                    # off (the default), local or api
  whisper_command: whisper-cli    # the whisper.cpp binary; empty means whisper-cli on PATH
  whisper_model: small            # a model name, or a path to a ggml file; empty means small
  api_url: https://api.openai.com/v1/audio/transcriptions  # with input: api; empty means OpenAI
  api_model: whisper-1            # empty means whisper-1
  api_key: ${secret:openai}       # with input: api; must be a ${secret:name} reference
  language: auto                  # auto, or a code such as en or ar; empty means whisper.cpp's English
  vocabulary: Yardbell, Dispatch  # words the model should spell your way, given to it as a prompt
  remove_fillers: true            # drop um, uh and a pause-filling "like" from the text
  mode: auto                      # auto (tap or hold), hold or toggle, for the button and the shortcut
```

`local` transcribes on the machine Yardbell runs on, with
[whisper.cpp](https://github.com/ggml-org/whisper.cpp) and `ffmpeg`, so the recording never leaves
it. **Set up** in Settings, Voice fills in `whisper_command` and `whisper_model` for you: it looks
for `whisper-cli` on the PATH, then in `~/.local/share/yardbell/whisper-cpp/bin`,
`/opt/homebrew/bin` and `/usr/local/bin`. Settings offers `tiny.en`, `base.en`, `small.en`,
`medium.en`, `small` and `large-v3-turbo`, and checks each download against the file's known size.
The microphone to record with is picked per device in Settings and kept in the browser. `whisper_model` is a Whisper model name such as `tiny`, `base.en`, `small` or `large-v3-turbo`:
the server downloads it once into `~/.local/share/yardbell/models` on the first dictation and keeps
it there, across upgrades. A path to a `ggml-*.bin` file you manage yourself also works, and such a
file is never downloaded. Empty means `small`, which hears most languages well. `api` sends the recording to an OpenAI-compatible transcription endpoint; `api_key` must be a
`${secret:name}` reference into [secrets](#secrets), never the key itself, and `api_url` must use
https, or http only to `127.0.0.1` for a server such as speaches or LocalAI on the same machine.
Browsers only open the microphone on a secure page, so in a browser dictation works on `https://`
or on the machine the browser calls `localhost`. The desktop and Android apps take care of this
themselves: they load a remote server's pages through a local relay, so the microphone works there
wherever the server is.

Speaking is separate: the speaker toggle on the Dispatch page (also under Settings, Voice) reads
replies and session changes aloud with the device's own voices, is off by default, and is saved
per device in the browser, so nothing about it is in `yardbell.yml`.

### `worktree_setup` (optional)

Commands that run in a new worktree right after Yardbell creates it, before the agent starts. The
**Worktree setup** section of the Settings page edits it. For when it runs and more examples, see
[Worktree setup](automation.md#worktree-setup).

```yaml
worktree_setup:
  - folder: acme/web               # the repository's main checkout: a label or a path, * allowed
    command: npm ci && cp "$YARDBELL_MAIN_CHECKOUT/.env" .
  - folder: acme/api
    machine: devbox                # optional, default any
    command: bin/setup
    timeout_seconds: 900           # optional, default 300, at most 3600
  - folder: acme/shop
    command: docker compose up -d
    teardown: docker compose down  # optional: when a pipeline run that made the worktree ends
```

An entry needs a `command`, a `teardown` or both. See [Teardown](automation.md#teardown) for where it
runs and where it is skipped.

`folder` is matched like a Dispatch rule's folder, against the main checkout the worktree was made
from. When several entries match, the one that names the machine wins, then the one with the
longer folder pattern. The command runs in the new worktree through your login shell on that
machine, with `$YARDBELL_WORKTREE` and `$YARDBELL_MAIN_CHECKOUT` set. Its output goes to
`yardbell-setup.log` in the worktree's git folder. A command that fails or passes its timeout is
stopped with every process it started, and the agent starts anyway with a note about it; the
session shows the output. Yardbell refuses to load an entry without a folder or command, with a
folder starting with `~`, an unknown machine, a timeout outside 1 to 3600 seconds, or two entries
for the same folder and machine.

Only commands written here run. Yardbell does not look for a setup script in the repository on its
own, because such a script comes from whatever branch the worktree is on, which can be a branch
someone else pushed or an agent wrote, and it would run before anyone looked at it. To use a script
the repository keeps, name it here, like `command: .yardbell/setup`, which says you trust that
repository's branches.

### `pull_requests` (optional)

For each branch a session works on, Yardbell shows its pull request or merge request and its CI on
the dashboard and in the Workspace sidebar, and posts a card in Dispatch when CI starts failing or
a reviewer comments. GitHub is read through `gh`, GitLab through its API.

For GitHub, Yardbell asks the GitHub CLI `gh` on the machine where the session runs, over the same
ssh connection, from that session's folder. Nothing is installed: a machine without `gh`, or with
`gh` not logged in, shows no badge and is asked again after 10 minutes. A branch with no pull
request shows none.

For GitLab, list each GitLab host under `gitlab`, with a personal access token saved as a
[secret](#secrets). Yardbell reads the remote each branch pushes to (its upstream remote, or
`origin`) once every 10 minutes, and asks the API of a listed host from the machine Yardbell runs
on, so only that machine needs to reach GitLab. Any other host goes to `gh` as above, so GitHub
Enterprise keeps working, and a GitLab host that is not listed shows no badge.

```yaml
# github_via: gh or token. token needs github_token, naming a saved secret.
# gitlab_via: token or glab. glab needs no token on its hosts.
pull_requests:
  enabled: true        # false: no badges, no cards; only a pipeline's Push and Wait for CI steps ask gh and GitLab
  poll_seconds: 120    # how often each branch is asked, at least 30
  cards: true          # false: badges only, no cards in Dispatch
  auto_repair: true    # false: a failed check or a conflict only gets a card, nothing is sent by itself
  use_github: true     # false: gh is never asked for badges and cards
  use_gitlab: true     # false: GitLab hosts are kept but never asked for badges and cards
  review_sessions: off # ask or auto: review a session's pull request when it opens or gets new commits
  merge_method: merge  # how Merge merges: merge, squash or rebase
  auto_merge_low: false  # true: merge a low-risk, green pull request whose review found nothing
  tap_merges_up_to: low  # medium or high: Merge works without an approval up to that risk
  agents_merge: false  # true: sessions start without the merge fence, and Dispatch may merge by its rules
  protect_main: []     # folder patterns where an agent cannot push to main, master or the default branch
  risk:                # optional; leave it out for the built-in list, shown in Settings
    big_lines: 600     # more changed lines of code than this is medium risk
    high:
      - reason: migration
        patterns: ["db/migrate/*", "*/migrations/*", "db/schema.rb"]
      - reason: auth and secrets
        patterns: ["*auth*", "*token*", "*secret*"]
        except: ["*author*"]
  gitlab:              # optional
    - host: git.example.com               # the host as the remote URL names it
      token: '${secret:gitlab}'           # a personal access token with read_api
    - host: gitlab.example.org
      url: https://gitlab.example.org:8443  # optional; default https://<host>
      token: '${secret:gitlab-example}'
```

Every key is optional. The values above, without `gitlab` and `risk`, are the defaults. A branch is asked at
most once every `poll_seconds`, separately from the machine check every `poll_seconds` at the top
level, and the branches of one machine are asked one after another. What has already been posted
is kept in `pulls.json` in the state folder, so a restart never posts a card twice.

`auto_repair` sends the instruction of a failed check or a conflict to a session that Dispatch
started, once it is idle and at most twice in a row. It needs `cards`. What was sent is kept in
`automatic.json` in the state folder, so a restart never sends it twice. See
[Automatic repairs](usage.md#automatic-repairs).

`review_sessions` reviews a session's pull or merge request when it opens or gets a new head commit,
once the session's agents are idle and its folder has that commit checked out: `ask` offers it on the
**Reviews** page, `auto` asks the session itself. With `auto_merge_low`, a request that could merge by
itself is read by a separate read-only session. Each head is reviewed once,
remembered in `pulls.json`. Requests already open when it is turned on wait for their next push.
Dispatch rules for `review_session` still apply. See
[Reviewing your sessions' pull requests](usage.md#reviewing-your-sessions-pull-requests).

`risk` decides each open pull request's level from the files it changes: a file matching a `high`
rule's `patterns`, and none of its `except`, makes it high risk, with the rule's `reason` as why.
Patterns match the whole path, `*` crosses folders, and case does not matter. More than `big_lines`
changed lines of code, or diffs the forge will not show, make it medium. Leave `risk` out to use the
built-in list; set it and only your rules count. A pull request up to the risk in
`tap_merges_up_to` (`low` unless you change it, `high` for any risk, also one nobody could read)
counts as ready to merge and merges with one tap without an approval. `auto_merge_low` merges a
low-risk one without the tap once CI passed and Yardbell's review of that commit found nothing, and
it stays low risk only whatever `tap_merges_up_to` says. Dispatch never changes any of these alone. See [Risk levels](usage.md#risk-levels).

`agents_merge` is **Let agents merge** in Settings. Off, the default, a session Yardbell starts has
a small check in front of `gh`, `glab` and `git` that refuses a merge and tells Yardbell, which shows
it on Now for you to merge, and Dispatch's `merge_pull` always waits for you. `protect_main` takes
folder patterns as in Dispatch's rules, such as `commslayer/*` or `/srv/shop`; it does nothing while
`agents_merge` is on. Sessions in AI places keep the check, and refuse a push to main, whatever
these say. Both hold for sessions started after the change. The check is a fence, not a
wall: see [Agents ask, you merge](usage.md#agents-ask-you-merge) for what it does not cover, and for
a login that cannot merge. Dispatch cannot change either.

A GitLab token needs only the `read_api` scope to show badges and cards. Merging from Yardbell
(**Merge** on a ready session, or Dispatch's `merge_pull`) needs the `api` scope, and so does a
pipeline that opens merge requests. GitLab merges as each project is set up, with a merge commit or a
fast-forward, so `merge_method` only tells it whether to squash. Make one in GitLab
from your avatar, **Edit profile**, **Access tokens**, and save it under **Secrets** in Settings.
`url` is for an instance whose web address differs from the host in your remote, such as another
port. The token is sent only to that address, in a header, and never goes over ssh, into
`pulls.json` or a log. When GitLab refuses the token, or its secret is missing, that host is asked
again after 10 minutes and Yardbell's log says why; a project the token may not read leaves only
that branch without a badge. `yardbell doctor` signs in to each host and names the account or the
problem. When a pipeline fails without a failed job of its own, for example through a downstream
pipeline, the card names the failed bridge job or the pipeline. A merge request shows as `!12`, its pipeline as CI, and a
reviewer asking for changes or approving as on GitHub. A request for changes without a comment
changes the badge but posts no card, and only the newest 500 comments of
one merge request are watched.

### `pipelines` (optional)

Settings for [pipelines](automation.md#pipelines). The pipelines themselves are made and changed
on the Pipelines page and kept in the state folder, not here. The page's **Settings** button writes
this section.

```yaml
pipelines:
  per_machine: 2      # agent steps at once on each machine, 1 to 6
  usage_limit: 90     # percent of an agent's plan in use from which new runs wait for the reset, 10 to 100, or 0 for off
  overflow: false     # true: a new run uses another installed agent whose plan has room, instead of waiting
  minutes: 120        # an agent step running longer waits for you, 10 to 1440; a step can set its own
  memory_limit: 0     # off; or the percent of memory in use that holds new agent steps and limits starts to one a minute, 50 to 99
  token_limit: 500000 # optional: tokens one run may use, 0 for no limit, or from 1000; a pipeline can set its own
  ended_on_now: report # which ended runs get a card on Now: report (runs of pipelines with Report to me), every or none; a pipeline can set its own
  qa_notes:           # optional: added to every agent step working in that folder
    acme/web: |
      Run specs with: docker compose exec web bin/rspec <files>
```

### `triggers` (optional)

Start a saved Dispatch task on a schedule, or when a Linear or GitHub ticket comes your way. The
**Triggers** section of the Settings page edits the list. See [Triggers](usage.md#triggers), and
[Triggers](automation.md#triggers) for examples.

```yaml
triggers:
  - name: Morning summary         # shown in Settings and on the conversation, unique
    task: What's going on?        # the name of a task in Dispatch
    schedule: weekdays 08:30
  - name: Every few hours
    task: Who needs me?
    schedule: every 4h
    enabled: false                # off; on is the default
  - name: Linear tickets
    task: Start a ticket
    linear:
      assigned: true              # a ticket is assigned to you
      states: [In Progress]       # or one of your tickets moves into one of these states
  - name: Reviews
    task: Review a pull request
    github:
      assigned: true              # an issue is assigned to you
      review_requested: true      # a pull request asks for your review
```

Each trigger has a `name`, a `task` and exactly one of `schedule`, `linear` or `github`.

A pipeline has a trigger of its own, set on the Pipelines page; see
[Pipelines](automation.md#pipelines).

`schedule` is one of:

| Form | Runs |
|---|---|
| `daily 09:00` | every day at 09:00 |
| `weekdays 08:30` | Monday to Friday at 08:30 |
| `every 4h` | every 4 hours from midnight: 00:00, 04:00, 08:00 and so on (1 to 23) |
| `cron 30 9 * * 1-5` | a five-field cron expression: minute, hour, day of the month, month, day of the week |

Cron fields take numbers, `*`, ranges (`1-5`), lists (`1,15`) and steps (`*/15`, `10-50/20`). Day
of the week runs from 0 to 7, where 0 and 7 are Sunday. Names like `MON` are not read. When both
the day of the month and the day of the week name days, either one is enough, as in cron. A
schedule that can never run, like `cron 0 0 31 2 *`, is refused.

Times are in the local time zone of the machine Yardbell runs on. A time that the clocks skip
(spring forward) runs when they jump, and a time they repeat (fall back) runs the first time only.

**Catch-up:** when Yardbell was not running at one or more scheduled times, the trigger runs once
as soon as it is back, however many times it missed. A new trigger, a changed schedule, or a
trigger turned back on counts from that moment and does not catch up.

**No stacking:** while a trigger's last conversation is still working, its scheduled time is
skipped (and not run later), and new tickets wait for the next check.

`linear` reads the open tickets assigned to you through Linear's GraphQL API, every 3 minutes, with
the API key in the secret named `linear` (see [Secrets](#secrets); make a personal API key under
Linear's Settings, Security & access). It needs `assigned: true`, a list of `states`, or both.
State names are matched without regard to case.

`github` runs `gh search issues --assignee=@me` and `gh search prs --review-requested=@me` with the
GitHub CLI on the machine Yardbell runs on, every 3 minutes, as the account `gh` is logged in with.
It needs `assigned`, `review_requested`, or both.

A ticket trigger starts one conversation per ticket and event: a ticket assigned to you once, and
again only when it moves into a state you named. The tickets that already match when a trigger
starts watching are left alone. What each trigger has seen and done is kept in `triggers.json` in
the state folder, so a restart never starts the same ticket twice. When a check fails, it is tried
again after 10 minutes, and the trigger's row in Settings says why.

### `listen_ip` (optional)

The address Yardbell listens on besides `127.0.0.1`. By default it uses the `mesh_ip` of the
`local: true` machine. Set it in Docker mode, where there is no local machine. Needs a restart.

## 4. Machine settings

| Key | Required | Meaning |
|---|---|---|
| `name` | yes | Short name shown everywhere. Lowercase letters, digits and `-`. Used in tmux session names. |
| `local` | host only | `true` for the machine Yardbell runs on. At most one. Not used in Docker mode. |
| `ssh` | no | The ssh host to connect to, usually a `Host` alias from `~/.ssh/config`. Defaults to `name`. |
| `mesh_ip` | recommended | The machine's address on the mesh VPN. Used for the reachability check and, for the host, for listening. |
| `port_prefix` | remote machines | A digit from 1 to 6, unique per machine. Port `3000` on that machine opens on the host as `prefix * 10000 + 3000`, so prefix 1 gives `13000`. |
| `root` | yes | The project folder on that machine. `~` is allowed. |
| `workspaces` | no | Overrides the top-level `workspaces` for this machine. |
| `mesh` | no | Overrides the top-level `mesh` for this machine. |
| `recent` | written by Yardbell | Folders you recently started sessions in. |

### Finding a machine's mesh address

| VPN | Command on that machine | Or |
|---|---|---|
| Tailscale, Headscale | `tailscale ip -4` | the Tailscale admin console |
| NordVPN Meshnet (Linux) | `nordvpn meshnet peer list` (look under "This device") | the Meshnet tab in the app |
| NordVPN Meshnet (macOS, Windows) | none, the app has no CLI | the Meshnet tab in the app |
| NetBird | `netbird status` (NetBird IP) | the NetBird dashboard |
| ZeroTier | `zerotier-cli listnetworks` | ZeroTier Central |
| none | `ip -4 addr` (Linux) or `ipconfig getifaddr en0` (macOS) | your router |

### How ssh is used

Yardbell runs the system `ssh`, so everything in your `~/.ssh/config` applies: users, keys, ports,
jump hosts. Each machine needs key-based login from the host without a password prompt. Add machine
sets this up and appends an entry like this (after backing up the file):

```
Host devbox
  HostName 100.101.7.31
  User alex
  ServerAliveInterval 30
  ServerAliveCountMax 3
```

If you write entries yourself, test them from the host with `ssh -o BatchMode=yes devbox true`.

## 5. Values Yardbell writes itself

| Key | Written by | Notes |
|---|---|---|
| `passcode_hash` | `yardbell passcode`, Settings | argon2id hash, never the passcode itself |
| `cookie_key` | `yardbell passcode`, Settings, "Log out everywhere" | signs login cookies; changing it signs everyone out. Written as `${secret:yardbell-cookie-key}`, with the key in `secrets.yml` |
| `machines[].recent` | New session | the last 8 folders per machine |
| `phone_notifications.topic` | Settings, "Set up" | a generated name, `yardbell-` and 24 random letters and digits |
| `projects.added` | the sidebar, Add project | each project's `machine` and `path`, its `name` when you rename it, and its `mode` when Settings, Agent mode sets it. `mode` takes `human` or `ai` and nothing else; a project without `mode` follows its machine |
| `agent_mode` | Settings, Agent mode | `everywhere: human` or `ai` (left out when Human), `machines:` with a `human` or `ai` for each machine that chooses (left out when it follows everywhere), and `linear_to:`, the id (`machine:path`) of the one project that gets Linear tickets. A machine or project named here must exist; removing a machine or project drops it from here |
| `mcp_token` | Settings, "Agent tools (MCP)" | `yb_` and 40 random letters and digits; absent means the MCP server is off. Written as `${secret:yardbell-mcp-token}`, with the token in `secrets.yml` |

The secrets themselves go in `secrets.yml`, see [Secrets](#secrets). Keep both files private: the
cookie key can forge a login, the MCP token can start sessions, and an older `yardbell.yml` may
still hold the notification topic and token or MCP server tokens. Yardbell saves `yardbell.yml`,
its `.bak-` copies and `secrets.yml` readable only by your account (mode 600). A file you wrote
yourself keeps its mode until Yardbell first saves it, so run `chmod 600` on it.

## 6. What applies when

| Change | Takes effect |
|---|---|
| machines, `mesh`, `agents`, `default_agent`, `ticket_pattern`, `forward_services`, `workspaces`, `poll_seconds`, `phone_notifications`, `health_checks`, `pull_requests`, `triggers`, `projects` | on the next check, a few seconds |
| `worktree_setup` | for the next worktree Yardbell creates |
| passcode, "Log out everywhere" (from Settings) | immediately |
| `port`, `listen_ip`, the host machine's `mesh_ip` | after restarting Yardbell |
| `activity_log.keep_months` | within the hour, and at once when saved in Settings after asking |

Settings that need a restart are flagged on the Settings page, which also offers a **Restart Yardbell**
button when Yardbell runs as a service (`yardbell install-agent`).

## 7. Validation errors

Yardbell refuses to start or save an invalid file and says why:

| Message | Fix |
|---|---|
| `machine name "Hp!" must match [a-z0-9-]+` | use lowercase letters, digits and `-` |
| `machine name "hp" is used twice` | names must be unique |
| `machine "hp" needs a port_prefix from 1 to 6` | add `port_prefix` to every remote machine |
| `port_prefix 2 is used twice` | give each remote machine its own prefix |
| `only one machine can be local: true` | keep `local: true` on the host only |
| `ticket_pattern does not compile` | check the regex and the YAML quoting |
| `agent "x" needs a command and a resume` | give every entry under `agents` both commands |
| `agent "x" process "a b" must be a plain program name` | set `process` to the program name only |
| `default_agent "x" is not a known agent` | use a built-in name or add the agent under `agents` |
| `phone_notifications.topic may only use letters, digits, - and _ (at most 64)` | rename the topic, or leave it empty to turn notifications off |
| `phone_notifications.wait_minutes must be from 0 to 60` | use a whole number of minutes from 0 to 60 |
| `health_checks.run_queued_minutes must be from 5 to 10080` | use a whole number of minutes in that range; the other `_minutes` keys say the same |
| `pull_requests.poll_seconds must be at least 30` | ask GitHub less often, 120 is the default |
| `pull_requests.gitlab entry 1 needs a host` | add `host:` |
| `pull_requests.gitlab host "https://x/y" must be a host name only, like git.example.com` | drop the scheme and the path |
| `pull_requests.gitlab lists git.example.com twice` | keep one entry per host |
| `pull_requests.github_token is needed to read GitHub with a token` | add one, or set `github_via: gh` |
| `pull_requests.github_token must name a saved secret` | save the token as a secret and write `${secret:NAME}` |
| `pull_requests.gitlab git.example.com needs a token` | add `token: '${secret:NAME}'` |
| `pull_requests.gitlab git.example.com: url must start with https:// or http:// and have no path` | write `url` as `https://host` or `https://host:port` |
| `trigger "x" needs exactly one of schedule, linear or github` | give each trigger one source |
| `trigger "x": schedule "daily 9am" has a time that is not HH:MM...` | write the schedule as `daily 09:00`, `weekdays 09:00`, `every 4h` or `cron 30 9 * * 1-5` |
| `trigger "x" is listed twice` | trigger names must be unique |
| `phone_notifications.token must be at most 200 characters without spaces` | paste the token again, with no spaces or line breaks |
| `activity_log.keep_months must be 3, 6 or 12, or left out to keep the log forever` | use 3, 6 or 12, or remove the key |
| `cannot read ...yardbell.yml` | the file is missing; Yardbell prints an example to start from |

## 8. Common setups

**One Mac running Yardbell, one Linux box, Tailscale.** Use the example in section 2 without the
laptop. Install Yardbell on the Mac with `yardbell install-agent` so it starts at login, and keep the Mac
awake (`sudo pmset -a sleep 0`); `yardbell doctor` checks both.

**Linux host in Docker.** Remove `local: true`, add the host as a normal machine (with sshd running
and its own `port_prefix`), set `listen_ip` to its mesh address, and use
`docker-compose.example.yml`.

**No mesh VPN, all machines on one LAN.** Set `mesh: none` and use LAN addresses as `mesh_ip`. Do
not expose Yardbell beyond a network you trust.

**Several repos per machine with different layouts.** Keep a broad top-level `workspaces` and override
it per machine where the layout differs.
