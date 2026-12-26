# Yardbell

**One page for every AI coding agent session across all your machines.**

Yardbell runs on one machine and watches the others over ssh. It shows which machines are up and how
much memory and disk they have left, which agent session (Claude Code, Codex, Gemini CLI, opencode,
Aider and more) runs where and for which ticket, and which local port opens the app each session is
working on. It opens a full terminal into any session from your desktop or your phone, and puts
several side by side in a Workspace, next to their files and changes. It can also do the work for
you: Dispatch starts agents from a sentence, and pipelines carry a ticket or a merge request through
steps you define and stop only when they need you. What waits for you, from any machine, is on one
page called Now. Nothing is installed on the machines it manages:
it is one Rust binary with a web UI built in, plus apps for macOS, Linux and Android.

![The dashboard: three machines with their memory and disk, six agent sessions with their pull requests, risk and states, the shared sidebar, and the bar along the bottom with plan usage](docs/screenshots/dashboard.png)

## Features

- **Now.** Every card that waits for you, on one page: an agent's question, a run that stands still, a
  pull request to merge, a deploy step to do. You answer on the card itself, on the web or the phone.
- **Machine health first.** Connection state with the reason when something fails, memory drawn to
  scale with the agents' share, CPU load, disk use and mesh VPN status.
- **Every agent session.** 47 agents known out of the box and any CLI agent you add. Folder, ticket,
  branch, and whether the agent is working, idle or waiting for you, read from its own screen. A
  **Board** puts every machine's sessions in lanes: needs you, working, in review, ready to merge.
  An agent stopped at a usage limit shows when the limit resets, and Dispatch offers to type
  `continue` once it has.
- **One sidebar on every page.** Search, the pages, your sessions by machine and project, and a footer
  with Settings, the theme, a stop button and a dot for the connection. Drag its edge to make it
  wider, or fold it away.
- **Usage at a glance.** A bar along the bottom shows how much of each plan limit is used, for Claude,
  Codex and Gemini CLI. Click it for every limit and when it resets. The same bar has each machine's
  memory, the live ports and keep awake. **Stats & Usage** in Settings charts tokens, sessions and
  models from the Claude Code and Codex transcripts on the machine, for 7, 30 or 90 days.
- **A terminal anywhere.** Any tmux session in the browser, the desktop app or the phone, with
  scrollback, a key row on phones, and the screen you use setting the session's size.
- **Workspace.** Terminals, files, diffs, browser tabs and Dispatch chats in tabs and split panes. Drag
  a tab onto the edge of a pane to split it, or onto its middle to move it there, and drag a session
  in from the sidebar. A panel on the right has the folder's files, past Claude Code sessions to
  resume, its changes, the pull request's checks and its ports. A changed file opens as a diff, where
  you leave notes on lines for the agent, then commit and push.
- **New sessions where you want them.** Pick the project and the machine, then stay on the current
  branch, pick another or name a new one, which gets its own git worktree. Choose one of the
  machine's agents, and **Ctrl+Enter** (**⌘↵** on a Mac) starts it.
- **Ports, already tunnelled.** Docker Compose ports from each session's folder, forwarded to the
  host, with the live ones a click away in the bottom bar.
- **Keep the computer awake.** Hold the computer Yardbell runs on awake, always or only while an
  agent works, from the bottom bar or Settings.
- **Pipelines.** Steps you draw on a canvas, from a trigger (by hand, a schedule, a Linear ticket, a
  connected tool like Trello, a webhook, or a review request on GitHub or GitLab) to a report. A run uses one agent session, plus a read-only
  one for reviews, shows its live terminal, and waits for you only when it must. Click any step of
  any run for its result, every round it ran and the agent's saved transcript. Every save keeps a
  version: restore an older one, delete one, or clear the history.
- **Dispatch.** Describe a task and Yardbell picks the machine with the repository and the most room,
  then starts an agent there. It can also read and change Yardbell itself, and build and run
  pipelines, with your rules deciding what waits for you. Name machines, sessions and folders with
  **@**, pick the model from the message box, and drop in screenshots, logs and PDFs. Dictation
  uses a Whisper model on your own machine or a cloud API, and the words appear while you talk.
  The Android app can read replies aloud.
- **To do.** One list of work, grouped by project, that the web page, the phone and Dispatch share.
- **Agent mode.** Set everything, a machine or a project to **Human** or **AI**. Where the AI works, it
  takes Linear tickets and To do items, follows the sessions, and asks you on **Now** when it needs an
  answer. You can take work over, hand it back, or pause the AI. It never merges.
- **Connections.** Sign in to Trello, Jira and other tools from your browser, with no token to paste, or
  connect any MCP server by its address. Trello can start pipeline runs, and a **Use a connected tool** step
  does one action in any connected tool with no agent. Dispatch can read from them and, with your rules deciding,
  make changes there. A tool with no MCP server connects with a token, and a token you paste is saved as a secret
  by itself.
- **Proposals.** Changes asked for by other MCP clients, such as Claude Code with Yardbell added, wait
  in one inbox until you approve, edit or reject them.
- **GitHub and GitLab.** Each session shows its branch's pull or merge request with its state, CI, merge
  conflicts and a risk level read from the files it changes, through local `gh` or `glab`, or a token.
  A ready one has a **Merge** button. Agents ask and you merge: a session Yardbell starts is refused
  when it tries to, unless you allow it. Failed checks and conflicts go back to a session Dispatch
  started, at most twice in a row.
- **Reviews.** Ask for a review of a branch, or have one offered or started for each push. The session
  that works on the branch does it, or a read-only one when there is none, and you pick which
  findings it fixes.
- **Activity and deploy steps.** A record of what Yardbell did and what you decided, with the open and
  the shipped pull requests. Steps production needs, such as a task to run once, are kept with their
  pull request until you tick them.
- **Emergency stop.** One button ends every agent working in a Yardbell session, on every machine, and
  holds pipelines and triggers until you resume.
- **Phone notifications.** The Android app says when an agent or the AI waits for you, a session ends
  or gets stuck, a machine goes down, memory runs low, a pipeline needs you or finishes, a proposal
  waits, a deploy step is due, or a session's pull request fails CI, gets conflicts, is ready to merge
  or is merged, with no other app to install.
- **Diagrams.** Interactive architecture maps of your repositories, drawn by an agent with
  [Archify](https://github.com/tt-a1i/archify) on the machine you pick.
- **Add machines from the UI.** Mesh peers, ssh key setup, `~/.ssh/config`, tool checks and a folder
  picker, without editing a file.
- **Mesh VPN aware.** NordVPN Meshnet, Tailscale, Headscale, NetBird and ZeroTier, and the apps
  find the servers on it so signing in takes only the passcode.
- **An MCP server for agents.** Agents can list machines and sessions, start, read and answer them,
  and read every part of Yardbell. Secrets are never shown.
- **Light or dark, and small to run.** A theme button in the sidebar's footer; about 100 MB of
  memory with three machines and six sessions, a service in one command and a `doctor` that checks
  everything.

![Now with a question from the AI and its suggested answers, a pipeline run that waits for an answer, and an agent's question under them](docs/screenshots/now.png)

![The Workspace with two terminals side by side, a diff of stripe.js docked under them, and Source Control on the right with staged, changed and untracked files and a commit message](docs/screenshots/workspace.png)

![Dispatch with a conversation that started an agent, its session card, and a message being written with a session picked by @](docs/screenshots/dispatch.png)

## How a pipeline works

![A finished run of Implement my tickets with its Implement step open: the step's result on the right, the agent's transcript under the canvas, and the pipeline's runs on the left](docs/screenshots/pipeline.png)

1. **Something starts a run:** **Run now**, a schedule, a Linear ticket assigned to you, an item in a
   connected tool, a webhook, or a review request. **Plan** can pick the machine, folder and branch for it.
2. **The steps share one session.** An agent works in one worktree, and each step's task is typed into
   the same session when the agent is idle, so a run holds far less memory than one session per step.
3. **A review gets its own session.** A step marked as a review starts a read-only agent that cannot
   edit files and did not write the code. A step on another machine or with another agent gets its
   own session too.
4. **Each step ends with a result:** pass, fail or needs you. You draw where each one goes, so a failed
   review can loop back to a fix.
5. **The run waits only when it must,** such as when an agent asks something, a rule refuses a step or
   a step hits its limit. Your phone says so and the run page shows what to do.
6. **When the run ends,** every session stops and the worktree and branch stay. A teardown command,
   such as `docker compose down`, can clear what the worktree started. Each step keeps its result,
   and its saved transcript opens from the run, so you can see what it did long after.

Three templates are ready to copy: **Implement my tickets**, **Review my merge requests** and
**Implement from a diagram**. Each save of a pipeline is kept under **History**, so you can go back
to an older version.
[Pipelines](docs/automation.md#pipelines) explains every step and setting.

## Download

Get the file for your system from the
[latest release](https://github.com/hbasheer/yardbell/releases/latest):

| System | File |
|---|---|
| macOS, Apple silicon and Intel | `Yardbell_<version>_universal.dmg` |
| Linux | `Yardbell_<version>_amd64.AppImage` |
| Debian and Ubuntu | `Yardbell_<version>_amd64.deb` |
| Fedora and openSUSE | `Yardbell-<version>-1.x86_64.rpm` |
| Android 8 and later | `Yardbell_<version>_android.apk` |

The desktop app can run the Yardbell server itself (**Run one on this machine**) or connect to one
that is already running. The Android app pairs by scanning a code from **Settings → Connect a
phone**, and needs your mesh VPN on to reach your server. The web page is made
for wider screens, so on an iPhone open the older dashboard at `/classic`, which fits a phone.
Install steps for each system are in [the apps](docs/apps.md).

## Quick start

```sh
git clone https://github.com/hbasheer/yardbell && cd yardbell
cargo build --release
install -m 755 target/release/yardbell ~/.local/bin/yardbell

mkdir -p ~/.config/yardbell
cp yardbell.example.yml ~/.config/yardbell/yardbell.yml
$EDITOR ~/.config/yardbell/yardbell.yml     # describe the host as the `local: true` machine

yardbell passcode                        # set the login passcode
yardbell                                 # start, then open http://localhost:4000
yardbell doctor                          # check config, VPN, every machine
yardbell install-agent                   # optional: start at login
```

Then add the other machines from **Add machine** in the UI, or list them in `yardbell.yml`. The
[configuration guide](docs/configuration.md) explains every setting.

## Documentation

- [The apps](docs/apps.md): the desktop app, the Android app and phone notifications.
- [Using Yardbell](docs/usage.md): Now, To do, the dashboard, new sessions, Workspace, the terminal,
  adding machines, Settings, Pipelines, Dispatch, Agent mode, Reviews, Activity and deploy steps.
- [AI agents and MCP](docs/agents.md): the agents Yardbell knows, adding your own, and its MCP
  server.
- [Running Yardbell](docs/running.md): how it works, requirements, mesh VPNs, ports, commands,
  Docker and security.
- [Triggers, worktree setup, rules, pipelines and connectors](docs/automation.md): start Dispatch
  tasks on a schedule or for new tickets, prepare and clear each worktree, decide what Dispatch may
  do, build pipelines, and connect outside tools, with examples.
- [Configuration](docs/configuration.md): every setting in `yardbell.yml`.
- [Troubleshooting](docs/troubleshooting.md) and [Development](docs/development.md).

## Credits

Yardbell's interface owes a lot to [Orca](https://github.com/stablyai/orca) by Lovecast Inc. The
web UI's layout, theme and components, and the design of the phone app, are adapted from Orca's
code under its MIT License. Thank you to the Orca team for building it in the open. Their copyright
notice, and those of the other projects Yardbell includes, are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE)
