# AI agents and MCP

The agents Yardbell knows, how to add your own, its MCP server for agents, and how to make every session openable.

## AI agents

Yardbell finds sessions by process name and starts them with the agent's own command. These work
without any config:

| Agent | Starts with | Resumes with | Free option |
|---|---|---|---|
| Claude Code | `claude` | `claude --continue` | |
| Codex | `codex` | `codex resume --last` | |
| Gemini CLI | `gemini` | `gemini --resume` | free tier with a Google account |
| Qwen Code | `qwen` | `qwen --continue` | free tier with a Qwen account |
| opencode | `opencode` | `opencode --continue` | free models, or your own key |
| Copilot CLI | `copilot` | `copilot --continue` | free GitHub Copilot plan |
| Cursor Agent | `cursor-agent` | `cursor-agent resume` | |
| Crush | `crush` | `crush --continue` | your own key or a local model |
| Goose | `goose session` | `goose session --resume` | your own key or a local model |
| Aider | `aider` | `aider --restore-chat-history` | your own key or a local model |

Free tiers and plans change, so check each agent's site. Agents that take your own key also work
with local models through Ollama or LM Studio at no cost.

Add any other CLI agent, or change the commands of a built-in one, under `agents:` in the config:

```yaml
default_agent: codex              # preselected in New session the first time
agents:
  - name: amp                     # [a-z0-9-]+
    label: Amp                    # shown in the UI (optional)
    command: amp
    resume: amp threads continue
  - name: codex                   # same name as a built-in: replaces its commands
    command: codex --full-auto
    resume: codex resume --last --full-auto
  - name: my-agent
    command: npx my-agent
    resume: npx my-agent --continue
    process: my-agent             # process name to look for, when it differs from the command
    acp: npx my-agent --acp       # lets Dispatch run on it, see below; no quotes or shell signs
```

Whether an agent is working, idle or waiting for you is read from its screen. For Claude Code and
Codex, Yardbell also reads whether an idle agent's last turn ended on an error, using the wording
those two print (checked against Claude Code 2.1.319 and Codex 0.165.0); other agents show Idle
after an error.

In a session Yardbell starts, Claude Code and Codex also report their last answer themselves when a
turn ends, and Claude Code says which commands it left running. Dispatch and pipelines use that to tell
an agent that is done from one that waits for its tests. How it works, and when Yardbell leaves it out,
is under **What the agent itself reports** in [automation.md](automation.md#how-a-run-works).

When the agent of a session Yardbell starts tries to merge a pull request, it is refused, unless
**Let agents merge** is on: `gh`, `glab` and `git` in it go through a small check that refuses a
merge and a push to a protected main, and Claude Code also has the merge tools of GitHub and GitLab MCP servers refused. You merge
from the card on Now. Claude Code keeps the check in front of its own shell; Codex on a Mac is only
partly covered, and Codex's MCP merge tools are not refused. It is a fence, not a wall: see
[Agents ask, you merge](usage.md#agents-ask-you-merge).

Ended sessions resume with the agent they ran. Memory used by every agent process counts toward the
blue share of the memory bar.

### Dispatch on these agents

Dispatch can run on Claude Code, Codex, Gemini CLI and opencode, whose limits were checked, and on
the agents below once you turn each one on.
[Agents Dispatch can run on](usage.md#agents-dispatch-can-run-on) says how far the limits of the four go. **The agents below were never
tested.** Yardbell's authors read about each one in its documentation or source, in the version or on
the date named here, and tested Yardbell's side only against a small stand-in. An agent may refuse to
start, or keep tools of its own that this table does not know of. The oldest version that works is
not known, except for Kiro. Where the table says that your own tool servers may load,
those are the ones set up in that agent's own settings. Their tools run outside Yardbell's approval
and rules.

ACP is the [Agent Client Protocol](https://agentclientprotocol.com), which Yardbell speaks to the
agent on its standard input and output. Over it, Yardbell refuses every permission the agent asks for
except its own tools, and gives it no files and no terminal.

| Agent | How | Read about | Its limits |
|---|---|---|---|
| Amp | own message mode | documentation of 2026-12-28 | It is told to switch off its own tools in a settings file it starts with. Your own tool servers may load too. Its conversations are kept on Amp's servers. |
| Antigravity | ACP | documentation of 2026-12-28 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| Auggie | ACP | 1.3.1 | Its own tools, extensions, skills and rules are switched off when it starts. Your own tool servers stay on. |
| Autohand Code | ACP | 0.9.16 | Yardbell's tools are named one by one as the only ones it may use, which leaves out its shell and file tools. |
| Cline | ACP | 3.0.77 | Its shell and file tools stay on. It asks before each edit and command, and Yardbell refuses, but it may read files without asking. Your own tool servers may load too. |
| CodeBuddy | ACP | 2.192.0 | Its own tools are switched off when it starts. Your own tool servers may load too. |
| Command Code | ACP | documentation of 2026-12-28 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Its skills and plugins are switched off. Your own tool servers may load too. |
| Copilot CLI | ACP | 1.0.129 | It is told to leave out its shell, file, web, skill and helper tools. Your own tool servers may load too. |
| Crush | ACP | main on 2026-12-28 | Its built-in tools are switched off in a settings file in the folder it runs in. Your own tool servers and custom tools may load too. |
| Cursor Agent | ACP | 2026.12.23 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| DeepSeek Harness | own message mode | 0.21.4 | Its own tools stay on, in its read-only mode, so it can still read your files. Your own tool servers may load too. |
| Devin | ACP | 3000.18.13 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| Droid | ACP | 1.42.0 | It is started with Yardbell's tools as the only ones. |
| Goose | ACP | 1.64.0 | Yardbell does not ask for its shell and file tools, but they stay on when your own Goose settings have them on, as is normal, and so do your other extensions. Yardbell refuses what it asks permission for. |
| Grok | ACP | 1.0.122 | It is told to refuse its shell, file and web tools. Others it has may stay on. Your own tool servers may load too. |
| Hermes | ACP | 1.0.6 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| Jcode | own message mode | 1.12.0 | Its own tools are switched off when it starts. Your own tool servers may load too. |
| Kilocode | ACP | 7.8.32 | Its own tools are denied by an agent definition Yardbell starts it with, under a name made up for the conversation, so a definition of your own cannot change it. Your plugins are left out. Your own tool servers may start too, but it is denied their tools. |
| Kimi | ACP | 2.11.1 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| Kiro | ACP | 3.14.0, needs 3.9.0 or newer | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. It is told not to trust the folder it runs in, which from version 3.12.0 also leaves out your own tool servers. |
| MiMo Code | ACP | main on 2026-12-28 | Its own tools are denied by an agent definition Yardbell starts it with, under a name made up for the conversation, so a definition of your own cannot change it. Your plugins are left out. Your own tool servers may start too, but it is denied their tools. Hook files in your MiMo Code settings folder still run. With some models it keeps a script tool that can read files in the folder it runs in and read and write the system's temporary folder. |
| Mistral Vibe | ACP | 3.2.8 | Only Yardbell's tools are switched on, by name, and it starts with its default agent profile. A profile or approval policy file of your own that replaces a built-in one, such as default.toml or ask.toml, could switch others on. |
| Muse | ACP | 1.5.5 | Its shell and file tools stay on. It is told to ask before it uses them, and Yardbell refuses, but it may not ask every time. Your own tool servers may load too. |
| OMP | ACP | main on 2026-12-28 | Its shell and file tools stay on, since the switch for them hides Yardbell's tools as well. Yardbell refuses the commands and edits it asks about, but it does not ask before every tool. Its extensions, skills and rules are switched off. Your own tool servers may load too. |
| Open Interpreter | ACP | main on 2026-12-28 | Its shell stays on, in its read-only sandbox, so it can still read your files. Yardbell refuses what it asks permission for. Your own tool servers may load too. |
| OpenClaude | own message mode | 0.40.0 | Its own tools are switched off and only Yardbell's tool server is loaded. Your own OpenClaude hooks and plugins still run. |
| OpenCode 2 | ACP | documentation of 2026-12-28 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| OpenHands | ACP | main on 2026-12-28 | Its shell and file tools stay on. It asks before each step, and Yardbell refuses. Your own tool servers may load too. |
| Pi | own message mode | 1.12.0 | Its own tools, extensions and skills are switched off when it starts, apart from its support for tool servers. Your own Pi tool servers load too. |
| Qoder CLI | ACP | 1.2.6 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| Qoder CLI China | ACP | documentation of 2026-12-28 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |
| Qwen Code | ACP | 0.33.1 | Its own tools and extensions are switched off when it starts. |
| Trae | ACP | documentation of 2026-12-28 | Its shell and file tools stay on. Yardbell refuses what it asks permission for, but it may not ask every time. Your own tool servers may load too. |

An agent of your own can run Dispatch when it speaks ACP. Give it the command that starts it that way
with **Set up for Dispatch** in Settings, **Agents**, in **Add an agent** of the older pages, or as
`acp` in the config. An `acp` command on a built-in agent replaces the one in Yardbell's table, but
not for the four confirmed ones.

Dispatch cannot run on these. Sessions can still use them:

| Agent | Read about | Why not |
|---|---|---|
| Aider | documentation of 2026-12-28 | It cannot use tools from outside, so Yardbell's tools cannot reach it |
| Ante | main on 2026-12-28 | It ignores tools given to it for one conversation |
| Codebuff | documentation of 2026-12-28 | It was shut down and replaced by Freebuff |
| Continue | main on 2026-12-28 | It takes tools only from its hub or from one settings file that also holds its models |
| Freebuff | 0.2.38 | It takes messages only on its own screen |
| OpenClaw | main on 2026-12-28 | It refuses tools given to it for one conversation |
| Plandex | main on 2026-12-28 | It cannot use tools from outside, so Yardbell's tools cannot reach it |
| Prime Agent | main on 2026-12-28 | It hands the work to a background service, which Stop would not end |
| Rovo Dev | documentation of 2026-12-28 | Its documentation describes no answer another program can read, nor a way to give it tools for one conversation |
| ZCode | documentation of 2026-12-28 | Its documentation describes no way to send it a message without its own screen |

## Agent tools (MCP)

Turn on **Agent tools (MCP)** in Settings to let any MCP client use Yardbell. Settings shows the
command for Claude Code, for example:

```sh
printf 'Yardbell token: ' && read -rs YB_TOKEN && echo && claude mcp add --transport http \
  --scope user yardbell http://100.64.0.10:4000/mcp --header "Authorization: Bearer $YB_TOKEN"; unset YB_TOKEN
```

Run it, then paste the token (**Copy token** in Settings) when it asks. `read -s` takes the token
without showing it, so it never appears in the line you type or in your shell history, and
`unset` drops it afterwards. Claude Code stores it in its own config, `~/.claude.json`. The command
works in bash and zsh. The token is still an argument of `claude mcp add` for the second it runs;
on a machine shared with people you do not trust, run it where you are the only user, or add the
server to `~/.claude.json` by hand.

| Tool | What it does |
|---|---|
| `list_machines` | up or down and why, memory total and free, agents' share, load, CPUs, session count |
| `list_sessions` | agent, folder, ticket, branch, working or idle, tmux name |
| `list_folders` | git checkouts per machine with their branch, and recent folders |
| `start_session` | start an agent in a folder, on a branch (new ones get a worktree), with a task |
| `read_session` | what the session's terminal shows, with scrollback |
| `send_to_session` | type a reply and press Enter; the text goes over standard input, never on a command line |
| `stop_session` | end the session |
| `review_session` | have a session's branch reviewed, by the session that works on it or by a new read-only one |
| `scan_folder` | start a read-only scan of a folder for dead code, test gaps or security problems |
| `remove_worktree` | remove a worktree that would lose nothing; never a main checkout, never forced |
| `integrate_branches` | merge or rebase several branches, in order, onto a new branch in its own worktree; stops at the first conflict |
| `push_branch` | push a branch, never forced, after a scan for keys, tokens and saved secret values |
| `merge_pull` | merge a session's pull or merge request, only when it is open, approved, green and free of conflicts, and only at the commit that was checked |
| `move_session` | move a session's branch, uncommitted changes and task to another machine, without committing or pushing |

These read Yardbell's own settings and data, change nothing, and never show a secret: a setting
that uses one shows its `${secret:NAME}` reference, and any other credential shows `(hidden)`.

| Tool | What it does |
|---|---|
| `read_settings` | one area of Settings with what it may be set to: `connectors`, `dispatch`, `triggers`, `worktree_setup`, `agents`, `session_mcp_servers`, `phone`, `machines`, `pipelines`, `pull_requests`, `security` or `about` |
| `list_conversations`, `read_conversation` | Dispatch conversations and who started each; one conversation's newest 20 events, long text clipped, under about 30 000 characters |
| `list_tasks`, `read_task` | saved Dispatch tasks and their versions |
| `list_pipelines`, `read_pipeline` | pipelines with their run counts; one definition and its versions |
| `list_runs`, `read_run` | pipeline runs as summaries, newest first; one run in full |
| `read_insights` | a session's working, waiting and idle time, its steps and its test runs, or every session seen on a machine |
| `read_activity` | the [action log](usage.md#activity): what happened in a time range, newest first, at most 200 entries and about 30 000 characters a call, filtered by who, kind, place, text and all as on the Activity page, but not by the kinds or small steps Settings, Activity log hides; `cursor` reads on where a call stopped, with its time and filters, and one made before a delete is refused; it names months that cannot be read and says when the log cannot be written; words that came from outside are under `quoted` |
| `list_pulls` | pull and merge requests for watched branches, with review state, CI and failing jobs |
| `read_usage` | Claude and Codex usage as the sidebar shows it |
| `list_todos` | the [To do](usage.md#to-do) list grouped by project, with each project's mode and who added or started each item |

Dispatch also has tools that change things, each a step its approval setting and rules decide, except
in a conversation of Yardbell's AI, see below:

| Tool | What it does |
|---|---|
| `remember` | proposes a change to its own [memory](usage.md#memory) |
| `change_settings` | replaces one changeable area (every `read_settings` area except `security` and `about`) with an edited copy, checked as Settings checks it and saved so Settings' Undo reverses it; a `(hidden)` left as it is keeps the saved value; machines are never added or removed; text around a `(hidden)` cannot be edited, and an entry whose url, host or command changes loses its kept credentials; the `dispatch` area, the pull request [risk rules and auto-merge](usage.md#risk-levels), and any change that adds a `${secret:NAME}` reference, always wait for you |
| `save_task` | saves a new task, or a new version of one |
| `run_trigger` | runs a trigger now, as Settings' Run now does |
| `save_connector` | saves a connection to an outside tool, checked as Settings checks it; it always waits for you, a new one arrives switched off, tokens can only be named as secrets, and `allow_private` can only be set in Settings |
| `save_pipeline` | saves a new pipeline (switched off) or a new version of one, checked as the builder checks it; it always waits for you, and its card opens in the builder |
| `set_pipeline_enabled` | switches a pipeline on or off, after checking that its trigger can run |
| `run_pipeline` | starts runs of a pipeline on Linear tickets or pull and merge request links |
| `answer_run` | answers a waiting run, retries its step, continues it as passed or failed, goes on before what it waits for has come, says that a step of yours is done, moves a queued run to the front of its line, or drops it |
| `add_todo`, `update_todo`, `delete_todo` | add an item to the [To do](usage.md#to-do) list, change its words, project or place, finish it or put it back, or delete it; one in a project where the AI works, or moved into one, always waits for you |

Other clients, such as Claude Code with Yardbell added, can call every one of these except
`remember`. Each call is checked as it is for Dispatch, and a problem goes back to the client; a
change that passes waits in the **Proposals** inbox, and nothing changes until you approve it
there, whatever your approval setting or allow rules say (a rule that refuses the action still
refuses it). The client's answer names the proposal. A pipeline run's own Dispatch turn cannot call
any of them, whatever the rules say, so text in a ticket cannot answer the run it belongs to.

In a conversation where Dispatch works as Yardbell's AI, see
[What the AI does](usage.md#what-the-ai-does), the AI's fixed line decides each step it takes with
these tools and the session tools above: it takes some at once, puts some on a card for you and
refuses the rest. Your rules and approval setting bind it only where they deny. The AI has three
tools of its own there:

| Tool | What it does |
|---|---|
| `ask_person` | asks you with a card under **The AI asks** on Now, with what it found, its advice and why, and 1 to 4 choices; when you answered the same subject for that place before, it gets your answer instead of a card |
| `hand_back` | hands finished work back with what changed, what was tested, what to check, the risk and what it decided on the way; it shows on the work's Ready card, and with no Ready card yet it is refused |
| `read_answers` | lists the answers you gave the AI before, with where each holds and when it was given |

Other clients cannot use them: `ask_person` and `hand_back` work only in a conversation of the AI,
and `read_answers` only for Dispatch.

Dispatch alone has four more, for your [integrations](usage.md#integrations), the MCP servers under
**Connections** in Settings. Connect an outside tool to any other client directly.

| Tool | What it does |
|---|---|
| `list_integrations` | the integrations, and whether each is ready, needs you to sign in, lacks a secret or is limited to other machines |
| `list_integration_tools` | what one integration offers: each tool, what it takes and whether it only reads; `search` narrows a long list and `tool` shows one in full |
| `read_integration` | runs a tool that only reads, at once; one that may change something is refused |
| `call_tool` | runs any other tool, as a step the approval setting and rules decide |

Dispatch alone also counts the [action log](usage.md#activity); other clients read it with `read_activity`.

| Tool | What it does |
|---|---|
| `count_activity` | counts the log over any time range in one call, by kind, who, machine, repository and day, narrowed by the read_activity filters, with the Numbers figures, merges by who, approvals, rejections and failed runs, merges and checks, which count quiet entries and take only the range and the place; it returns no text from outside |
| `read_numbers` | the Activity page's Numbers for 7 or 30 days, with its Suggestions and when the log begins |

**Connections** in Settings lists other MCP servers (a command such as
`npx -y @modelcontextprotocol/server-github`, or a URL) and the machines they are for. Claude Code
sessions that Yardbell starts get them through `--mcp-config`, without touching the agent's own
settings. Keep their tokens in the **Secrets** list below them and write `${secret:NAME}` in the
header or variable, for example `Authorization=Bearer ${secret:linear}`, see
[Secrets](configuration.md#secrets). Their tokens never appear on a command line: Yardbell writes the
list to a file only your account can read on that machine and gives Claude Code its path, see
[`mcp_servers`](configuration.md#mcp_servers-optional). Other agents configure MCP their own way
and do not get them.

Signing in to a server under **Connections** is for Yardbell itself, so its pipeline steps and
Dispatch can use it. An agent session does not get that sign-in, and signs in to the server by
itself on its own machine.

## Making every session openable

Yardbell can only open sessions that run inside tmux. Sessions you start from Yardbell always do, and
**Move to tmux** brings one that doesn't over. To make
sessions you start in a terminal openable too, add this to your shell config on each machine. List
the agents you use:

```sh
for agent in claude codex gemini opencode aider; do
  eval "$agent() {
    if [ -n \"\$TMUX\" ]; then command $agent \"\$@\"; return; fi
    tmux new -A -s \"\$(basename \"\$PWD\" | tr . -)\" \"command $agent \$*\"
  }"
done
```
