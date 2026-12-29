# Using Yardbell

A tour of the pages: Now, To do, dashboard, new sessions, Workspace, the terminal, adding machines, Settings and Dispatch.

## Using Yardbell

### Now

**Now** is the first page in the sidebar. It holds every card that waits for you, and the number
beside its name counts them. You answer on the card itself. With nothing to show, it says
**Nothing waits for you**. In the phone app, **Now** is the first row of the Feed, one row for each
server, with the same number.

The cards come in this order, and inside a group the one that has waited longest comes first:

1. **The AI asks.** A question from Yardbell's AI about work it follows in a place set to AI, see
   [What the AI does](#what-the-ai-does). Its subject is above the question, then what it found, its
   **Advice** and **Why**. Its choices are buttons, the one it advises first, and the box under them
   takes an answer in your own words with **Send**. **Open the conversation** opens its Dispatch
   conversation. These cards have no **Not now**. An answer that cannot be sent, such as when the server
   cannot be reached, shows why and keeps the card. A question already answered elsewhere, such as on
   the phone, says it was already answered and leaves Now. While the AI asks about a session or a
   run, that session's question, stop or stuck card and that run's card stay off Now and out of the
   count, so Now asks you once, and that session's pull request shows no card beside the question.
   They come back when you answer the AI, take the work over or switch its place to Human. A session
   with nothing of its own waiting keeps its pull request cards. A phone app from before the AI's
   questions still shows the session's and the run's own cards.

   Your answer on the card is remembered at once for its subject and its place, and the card says
   where before you tap, as **Your answer is remembered for slots on hp.**, or **Your answer is used
   once.** when the work's place is not known. The next time the AI would ask the same subject there,
   it uses your answer instead and the Activity log says so, as **The AI used your answer on docker
   stack from 22 Dec instead of asking**. It asks again only when acting on the earlier answer would
   change what is built, and then the card shows **You answered this on 22 Dec: ...** and why it asks
   again. When it asks about the same place as before, or a wider one, your new answer replaces the
   earlier one where that one was kept. When it asks about a smaller place, such as one project on a
   machine you answered for, your new answer is kept for that project only, and the earlier one still
   holds for the rest of the machine. When two tickets ask the same subject in the same
   place, they share one card and one answer settles both. **Stop asking about this** under the
   choices tells the AI you will not answer: it goes on without it or hands the work back, and it
   does not ask that subject there again until you delete it under [Answers the AI
   remembers](#answers-the-ai-remembers). On a card that says **Your answer is used once.**, or one
   asked before Yardbell remembered answers, that cannot be kept: the AI goes on without it this
   time, and the Activity log says **The AI may ask about docker stack again, since it could not be
   kept**. An answer you write in the AI's Dispatch conversation
   answers that work only and is not remembered. On the phone the card says the same and has **Stop
   asking about this** too.
2. **An agent stands still.** A session asks a question: its choices are buttons, next to **Open
   session** and **Not now**. A pipeline run that asks something, or a step that needs you, has the
   same box as on the Pipelines page.
3. **To approve.** A Dispatch step that waits, with **Approve**, **Edit** and **Reject** as in
   Dispatch, and a pipeline run that waits for your approval, with its report. A step the AI
   proposes looks like any other step card, and the line under it says **Proposed by the AI**.
4. **Deploy steps to do.** A merged pull request, or ended work on the default branch, whose
   [deploy steps](#deploy-steps) are not all ticked or dropped: its ticket and title, the steps
   before the deploy first, then the rest, and suggestions with **Keep** and **Drop**. Tick a step
   when you did it, or add one with **Add a step**. It stays until every step is ticked or dropped.
   **Not now** hides it until the next morning.
5. **Something went wrong.** A session that stopped on an error or is stuck. A pull request with
   failed checks, a conflict or changes requested, with **Send to the agent** when Dispatch has a card
   for it. A review by Yardbell that found something to fix in the current commit, with **Open the
   review**.
6. **Ready to merge.** Approved, or within the risk that **Merge with one tap** allows, with checks
   green and no conflict. **Merge** asks first, as on the Dashboard. A pull request that an agent asked
   to merge comes first, as **hp-app asks to merge #12: Fix the redirect**, with its risk and why, its
   checks and its review, and **Merge**, **Not now** and **Open session**. See [Agents ask, you
   merge](#agents-ask-you-merge). When the AI handed the work back, the card says **What changed**,
   **Tested**, **What to check**, **Risk** and **Decided on the way**, with **Open the conversation**,
   and adds **Send back**, which asks for a line for the AI and wakes it with it, and **Take over**,
   which makes the work behind the summary yours, also when that is a run that already finished.
   **Merge** is still yours to press.
7. **Proposals** from other MCP clients: **Approve**, **Edit** and **Reject**.
8. **Urgent follow-ups:** **Do it now**, **Linear ticket**, **Later** and **Drop**, with **Undo** for a
   few seconds after a drop. Follow-ups that are not urgent stay on the Proposals page.
9. **Runs that ended.** A pipeline run that ended says how, as **COM-12 Fix the login: done**,
   **...: failed at Review** or **...: dropped**, with the first lines of its report, its pull
   request and the tokens it used, and **Got it**, **Open pull request** and **Open run**. These cards
   wait for nobody, so the number beside **Now** leaves them out. One goes after 7 days, once its pull
   request is merged or closed, or when you press **Got it**, which clears it on the phone too. Which
   runs get one is set under **Ended runs on Now** in the Pipelines page's **Settings**: **Runs with
   Report to me** (the default), **Every run** or **None**. A pipeline can choose its own in its
   builder. A run that is done with nothing to say and no pull request gets no card. A run of the AI
   that it handed back carries the same summary and **Send back**.

**Next for the AI** comes under the cards, on the web and the phone, and lists the work the AI has
not taken yet, see [What the AI takes](#what-the-ai-takes). Each row has its number and title, then
where it comes from, its project or **No project yet**, and why it waits: **Waiting from before AI
mode** for work that was there when you switched AI mode on, **Waits for room** for new work over
**Tickets at once**. **Start now** gives it to the AI at once, also past **Tickets at once**, because
you asked. For an item under **No project yet**, the AI first proposes a project, and the message
says so. **Not this one** keeps the AI away from it until it leaves its list, such as a ticket
moved out of **Todo** or an item marked done, even when its project was Human in between. On the
web, tick the waiting rows you want and press **Start with these**. When Linear cannot be read, a
line above the rows says why, and the Linear tickets already listed stay, with **Start now** and
**Not this one**. The number beside
**Now** leaves these rows out.

One thing is one card. A session that belongs to a running pipeline has no card of its own, because
the run speaks for it, and a session has at most one card: a question before an error, an error
before stuck, stuck before its pull request. A pull request is not on the page while its agent works
on it, while a pipeline run looks after it, or while Yardbell is about to fix it by itself. With
**Merge low-risk pull requests by themselves** on, a ready one that Yardbell may merge shows after 5
minutes, in case it was not merged. One that waits for a step before the deploy shows at once, and
says **Waits for you: a step before the deploy**.

**Not now** hides a card until something about it changes: a new question, error, commit, check
result or review. It is kept on the server, so the browser and the phone agree. The end of the page
says how many are hidden, and **Show** lists them with **Show again**. Steps, runs, proposals and
follow-ups have their own way to say no, so they have no **Not now**. A run that ended has **Got it**
instead, and it does not come back under **Show**.

An answer goes only to the question you saw. Before it types, Yardbell reads the session again, and
if it asks something else or nothing, it types nothing and says so. A card you are typing in keeps
its place and its text when the page updates. A machine that is away takes its cards with it; when
it is back within a day, a card keeps its age and stays hidden if it was. The **Pipelines** and
**Proposals** entries in the menu have no number of their own. `/ui/` still opens the Dashboard.

### To do

**To do** sits under **Now** in the sidebar, with the number of items not done yet beside it. It is
one list, kept on the server, so the web page, the phone and Dispatch all see the same items. **To
do** in a project's menu in the sidebar opens the page at that project.

Items are grouped by project. Each heading names the project and its machine, with an **AI** or
**Human** mark for who works there (see [Agent mode](#agent-mode)). Items with no project come first,
under **No project yet**. Each open item shows its place in its project, and 1 is the project's next
item. Each item also has a number such as **TODO-14**, which Dispatch, the Activity page and a run's
branch use, and which the phone shows beside the title.

- **Add a to do…** at the top of the page takes a new item. The first line is the title, up to 200
  characters, and the lines after it are notes, up to 8000. **Enter** adds it at the bottom of the
  project picked beside the box, which can be **No project yet**, and **Shift+Enter** starts a new
  line. The list holds at most 200 items that are not done.
- Click an item's title to change its words or its project. **Enter** saves and **Escape** cancels.
- Drag an item, or use **Move up** and **Move down** in its menu, to change its place in its project.
- **Done** in its menu finishes it. Finished items fold under **Done (4)** at the end of their
  project, with **Put back**, and go after 30 days.
- The trash icon deletes an item after you confirm. There is no Undo. Deleting a started item leaves
  its session or run going.

When a project is removed, its items stay, last on the page under **No longer a project**, and each
says **Was in** and the project it was in. Their menu has **Move to…**, which picks a project for
them, and **Done**. They cannot be started until you move them to a project.

Each change has a line on the Activity page, under **Decisions**, such as **Added TODO-14 to app**.
While the [emergency stop](#emergency-stop) is on, a line at the top says that nothing starts until
you resume.

**Start ▾** on an open item has two choices:

- **Start a session** opens [New session](#new-session) in the item's project, with its title and
  notes in the **Task** box, so the agent starts on them. You can change anything before you press
  **Start session**. When the item's machine is not reached, the dialog says so and picks no other
  machine. Pick one yourself to start there anyway.
- **Run a pipeline…** picks a pipeline and runs it with the item as its ticket. **Start the run**
  starts it.

An item with **No project yet** asks for its project first, and moves there.

Starting an item yourself makes the session or the run yours, with a **You** mark, even in a project
where the AI works. The AI never takes over work you started, and never takes an item that you or
Dispatch started last, also after its run failed or was dropped. The item then says **Started by
you**, with its session or its run, which opens it, and how long ago. A session's item stays started
until you press **Done**. Once the session has ended, the item says **The session ended**, with
**Done** and **Start again**, which opens New session for it again in its project, on that project's
machine. An item under **No longer a project** has only **Done** there.

A run started from an item:

- works in the item's project, on a new branch named after the item, such as
  `todo-14-fix-the-login`. Its Plan step is told to work there. A plan that picks another machine or
  folder makes the run wait with a card that says so, with **Retry step**, **Drop**, **Continue on
  fail** and **Continue on pass**.
- is refused when the item's machine is not reached or Yardbell does not list its folder there. A
  started item cannot start a second run.
- has nothing to do in Linear. Steps that move a Linear ticket or comment on it pass and say "TODO-14
  is a To do item; there is nothing in Linear to update." A `TODO-` number is never taken for a Linear
  ticket, so with **Move Linear tickets by itself** on, nothing about the run reaches Linear.
- finishes the item when it ends well, also with a pull request that is not merged yet. When it fails
  at a step or is dropped, the item goes back to the top of its project with a line such as **The run
  failed at Review** or **The run was dropped**, and **Open the run**. While the run waits for you,
  the item stays started.

Dispatch can keep the list too, see [Dispatch](#dispatch), and a follow-up kept for later can move
into it, see [Proposals](#proposals). The list is yours to fill: when the AI wants to add, change,
move or delete an item, it is a card on **Now** that waits for your **Approve**, and an item in a
Human project is out of its reach.

In a project where the AI works, the AI takes new items by itself, from the top, within **Tickets
at once**, and never one you started. It picks a pipeline or one session for each, in the item's own
project, and the item says **Started by the AI**. Items that were already in the list when you
switched the project to AI wait under **Next for the AI** on **Now** until you start them there.
An item the AI ran that failed or was dropped goes back to the top and stays there for you, so the
AI does not run it again. When the AI works anywhere, on any machine or project, it also looks at
**No project yet**: for one item at a time it proposes the project where it belongs, as a card on
**Now**. **Approve** moves the item there, and the AI takes it as new work in that project.
**Reject** leaves it, and the AI asks about the next one, as it does when it proposes no project
for the item. Once you change the item's title or
notes, the AI asks about it again. See [What the AI takes](#what-the-ai-takes).

In the phone app, **To do** is a row of the Feed with the number of open items, there even when the
list is empty so you can add the first one. Its screen groups the items as the page does. The box at
the top adds an item, first line the title, with its send button, in the project you pick under it or
in none. **Start a session** opens the phone's New session with the item's task, after asking for a
project when it has none, and **Start again** does the same once its session ended. **Done** finishes
an item into the **Done** fold, and the trash icon deletes it after you confirm. A started item has
**Session**, which opens its session. Tapping the title of an item that is not done opens it for
editing, first line the title and the rest notes, with its project to pick under it, then **Save** or
**Cancel**. An item under **No longer a project** has **Move to…**, which opens the same editor, and
**Put back** in the **Done** fold opens a done item again. Pipelines are started from the computer.

### Dashboard

The page is grouped by machine. Each machine gets a section: its health on top (connection, load,
memory drawn to scale, amber from 85% and red from 95%), its sessions below. The memory bar covers
the whole machine, split into your agents (blue), your other processes (light blue), other accounts
and free. On a machine shared with other people, a line under it lists the accounts using the most
memory, yours included, and when your account has its own memory limit another line shows how much
of it you use. The memory warning goes by whichever is fuller, the machine or your limit, and
Dispatch counts only the room your limit leaves when it picks a machine.
The sidebar is the same as the Workspace's: each machine with your projects on it and the other
sessions (see [Workspace](#workspace)). Click a machine's name to show only that machine, here and
in the list of sessions, and click it again or **All machines** at the top to show every machine;
the Dashboard remembers the choice. Every page updates by itself as soon as Yardbell has checked a machine,
and a session you stop leaves the list at once.

- **Top bar:** search sessions by folder, branch, ticket or agent (press `/`), show All, Working or
  Idle sessions (an agent waiting for you shows **Needs you** and counts as idle), **Refresh** to check every machine right away, Add machine and New session.
- **Error:** an idle Claude Code or Codex session whose last turn ended on an error rather than an
  answer, such as `API Error: 529`, a usage limit (`You've hit your limit · resets 3pm`) or Codex's
  `■ stream disconnected`, shows a red **Error** instead of Idle. Hover it for the line. It counts
  as idle and lasts until the agent writes something after it. Pressing Esc in Codex is not an
  error. A usage limit that names its reset time shows **Limit until 15:00** instead, read in the
  machine's own time zone. Once that time passes, Dispatch posts a **Limit reset** card whose **Send
  to session** types `continue`, and the phone says so (**Usage limit reset** under Phone
  notifications). A Dispatch rule that allows typing into that session sends it on its own; any
  other rule leaves the card for you. A reset more than six hours old gets no card.
- **Finished:** an idle session that Dispatch started shows this instead of Idle when its agent ended
  its turn without a question and there is no pull request. Your own sessions stay **Idle**.
- **Machine header:** fold the section away, **+** starts a new session on that machine, the terminal
  button opens a plain shell there (no agent, in its own tmux session), and the **⋯** menu has
  Machine settings, Copy ssh command and Remove machine.
- **Sessions** show folder, ticket, branch, agent, status and ports. Click a row (or press `Enter`) to
  open its terminal, use `j` and `k` to move, and `n` to start a new session. On a phone, a card
  opens only with its **Open** button, so Stop and the other buttons are easy to hit.
- **Pull requests:** a session whose branch has a pull request on GitHub, or a merge request on a
  GitLab host you listed, shows its number (`#12` or `!12`) and state next to the branch: CI
  failing, conflicts, changes requested, CI running, approved, CI passing, merged or closed.
  **Conflicts** means it can no longer merge into its base branch without a rebase. Hover it for the
  title and the checks that failed, click it to open it. Yardbell asks `gh` on the session's
  machine, or GitLab's API, every two minutes or so. A branch with no pull request has no badge. When
  something stops Yardbell from asking, such as `gh` not being signed in or a GitLab host that is not
  listed, the session shows **No PR info**: hover it for the reason, click it for **Settings, GitHub
  and GitLab**, where you switch each one on or off, add GitLab hosts and see which service each of
  your folders uses. See
  [`pull_requests`](configuration.md#pull_requests-optional).
- **Reviews:** a session with an open pull or merge request has **Review #12** (or **Review !12**)
  among its buttons. It asks that same session for a review and opens the
  [Reviews](#reviews) page. Beside the badge, the newest review of the branch shows as **review
  queued**, **reviewing**, **review: ready**, **review: 1 high, 2 medium** (red when one is high, amber
  when the worst is medium), or **reviewed an older commit** once the pull request has moved past what
  was reviewed. A review that Dispatch prepared shows as **review waiting** until you approve it. Click
  it to open the review.
- **Risk:** beside an open pull request's badge, **low risk**, **medium risk** (amber) or **high
  risk** (red), from the files it changes. Hover it for why. See [Risk levels](#risk-levels).

**Board** (beside **Machines** in the top bar) lays the sessions of every machine side by side in
five lanes, by what each needs next:

| Lane | Holds |
|---|---|
| **Needs you** | An agent waiting for your answer or stopped on an error, or an idle one whose pull request failed CI, has merge conflicts or has changes requested. |
| **Working** | The agent is working, whatever its pull request says. |
| **In review** | An idle agent with an open pull request that is a draft, has CI running or waits for a review. |
| **Ready to merge** | Approved, or within the risk that **Merge with one tap** allows with nobody asking for changes, CI green (or no CI) and no known merge conflict. |
| **Idle** | An idle agent with no open pull request, including one whose pull request was merged or closed. |

![The Board, with six sessions in lanes: Needs you, Working, In review, Ready to merge and Idle](screenshots/board.png)

Each card shows the folder, ticket, branch, the pull request badge, the machine and the agent. A card
in **Ready to merge** has a **Merge** button, as does the session's row on **Machines**: it asks
first, then merges on GitHub or GitLab the way **Merge with** in Settings, GitHub and GitLab says (a
merge commit unless you pick squash or rebase). It reads the pull request again and merges only if it
is still open, approved, green and free of conflicts, at the commit the page showed, so a push since
is never merged unseen. A pull request nobody approved merges too when its risk is within what
**Merge with one tap** allows: your tap is the approval, and the question says so and names the
risk. The branch is kept. Dispatch can merge too, with its
`merge_pull` step, which asks unless a rule allows it, and always needs an approval on GitHub or
GitLab. Click a card (or tap it on a phone) to open its terminal; `j`, `k` and `Enter` work as on the list. Search, the
All, Working and Idle switch and a machine picked in the sidebar filter the board too. The choice
is kept in the address (`?view=board`) and in this browser, so the dashboard opens the way you left
it. Sessions outside tmux and ended ones stay on **Machines**.

Sessions started outside tmux, and sessions that ended, fold into the footer of their machine's
section, since Yardbell can see them but cannot attach to them. Open the list and press **Move to
tmux** on one: Yardbell stops that agent (it asks first) and starts it again in tmux with its resume
command, so the conversation continues, then opens its terminal. The terminal it ran in before gets
its prompt back.

A session that ended in a worktree has **Remove worktree** beside Resume and Forget. Yardbell first
checks the worktree and shows what would be lost: uncommitted changes, including new files, and
commits on its branch that no remote branch and no other local branch has. With nothing to lose,
**Remove worktree** runs `git worktree remove` and `git worktree prune` from the main checkout,
and can also delete the branch when it is merged into the default branch. With something to lose
the button becomes **Remove and lose these**, and the server refuses the removal without that
confirmation too. Yardbell never removes a repository's main checkout, and refuses while a session
still runs in the worktree.

**Move** on a session moves its work to another machine, for example the one with the most free
memory, which is preselected and listed first. The branch's commits go as a git bundle and its
uncommitted changes, new files included, as a patch, over the two machines' ssh connections and
through Yardbell, so nothing is committed or pushed to a remote. On the other machine they land in
a worktree of their own at `<repo>-worktrees/<branch>`, the folder's setup command runs there, and
the same agent starts with the task, prefilled when Yardbell started the session since its last
restart, and a note that it continued from the first machine. Both clones must have the same
`origin`, and a branch that already exists there with other commits is never overwritten. The
original keeps running unless you tick **Stop the original**, and the dialog offers to stop it once
the new session runs.

**Insights** on a session, also on one that ended, shows what you asked it for and how each request
ended, newest first, ten at a time. Each request has its time, what you asked, the first line of the
answer, and how long it took with the commands it ran and the files it changed, such as "12 min,
6 commands, 2 files". Click one for the whole answer, the files, the test runs and every step. A
request still being worked on says **Working now**, and one that waits for you shows the question.
**Show earlier** at the end of the list opens the older ones.

Above the list are the machine, folder, branch and agent, when the session started (or when
Yardbell started watching it), its pull request, and one line of totals, such as "Worked 1 h 40 min,
waited for you 20 min. 2 test runs, 1 failed." Everything else is folded under **Details**: the exact
times, the task it was started with, and the end of its terminal.

The requests come from the transcript that Claude Code keeps on the session's machine, with saved
secrets removed. A very long session is read from its end, so it opens as fast as a short one, and
Insights says so when older requests are left out. When two sessions run in one folder and Yardbell
cannot tell their transcripts apart, Insights says that the requests may be from the other one.
Other agents, such as Codex, show the totals, the test runs and the end of their terminal instead.

When the session's branch has a pull request or a GitLab merge request, Insights shows its number
and title as a link, the same state as the badge, and where CI and the review stand. What happened
to it while a request was worked on is in that request: when it was opened (or that it was already
open), marked ready for review, approved and by whom, when someone asked for changes or commented
(with the file and line of a comment on the code, and several comments at once as one entry), and
when it was merged or closed. Each entry links to the pull request or the comment. Yardbell takes
these from the checks it already makes for the badge, so they come within a couple of minutes.

Yardbell records when a session works, waits and sits idle, and its test runs, from the checks it
already makes. It keeps up to 300 changes for each of the last 100 sessions, across restarts, in
`insights.json` in its state folder. Dispatch's own runs are not sessions and are not kept there.
None of this asks an AI. The same **Insights** is in a Workspace pane's **⋯** menu and on a Dispatch
session card.

**Suggest a better prompt**, in Insights and in the pane's menu, asks Dispatch, as a message you
send, to read the session's task and scrollback and propose a clearer, more complete prompt for the
next time. The reply ends with the proposed prompt, and **Save as a new task** puts it in the task
form, or, when the session came from one of your tasks, **Save as version 4 of** that task saves it
as the task's next version.

### New session

![The New session dialog with acme/web picked on devbox, the folder browser under it, and Name chosen under Create from for a new branch](screenshots/new-session.png)

1. Pick the folder under **Project**, from **Recent** or by browsing the machine, and the machine
   under **Run on**. Git repositories show their branch. **Project** folds the browser away and
   opens it again.
2. Pick an agent. The list holds the agents installed on that machine, and the one you used last is
   preselected. **Other agent…** shows the rest, marked as not found there, and **Add an agent…**
   saves a new one by its name and command.
3. For a git repository, **Create from** stays on the current branch (**Current**), picks another
   branch (**Branch**), or creates a new one from a base (**Name**). Any branch other than the current one opens in its own worktree at
   `<repo>-worktrees/<branch>`; an existing worktree for that branch is reused. A branch with a
   worktree has **Remove** in the list, and a folder that is a worktree says so above its
   subfolders with **Remove worktree**, both with the same checks as on the dashboard.
4. **Task**, under the agent, is what the agent is told first. Leave it empty to start the agent
   without one. [To do](#to-do) fills it with an item's title and notes. A task starts a new
   conversation, so **Continue the last conversation** is off while it has words, and **Blank
   Terminal** cannot be picked, since a blank terminal cannot take a task. The phone's New session
   has a **Task** box too.

When Yardbell creates a worktree for a repository that has a setup command (Settings, **Worktree
setup**), the command runs in the new worktree before the agent starts, through your login shell,
with the main checkout's path in `$YARDBELL_MAIN_CHECKOUT`, for example `bin/setup`, `npm ci` or
`cp "$YARDBELL_MAIN_CHECKOUT/.env" .`. Its output is saved in the worktree's git folder as
`yardbell-setup.log`, and the session row shows **Setup ran** or, in amber, **Setup failed** or
**Setup timed out**; click it for the output. A command that fails or runs past its timeout (5
minutes unless you set another) is stopped with everything it started, and the agent starts anyway:
its task gets a note that the setup did not finish and where the log is. The row's mark lasts until
Yardbell restarts; the log stays until the worktree is removed. A reused worktree does not run the
setup again. [Worktree setup](automation.md#worktree-setup) has examples, such as a Rails app that
needs `.env` and `bundle install`.

**Start session**, or **Ctrl+Enter** (**⌘↵** on a Mac), starts it. The footer always says where the session will start. Yardbell starts the agent inside a new tmux
session through your login shell, so your PATH and environment apply, then opens its terminal.
**Continue the last conversation** and **Resume** on an ended session use the agent's own resume
command, listed below. Starting an agent in a folder that already has a session starts a second
one, named like the first with `-2` after it.

### Workspace

![The Workspace with two terminals side by side, a diff of stripe.js docked under them, and Source Control on the right](screenshots/workspace.png)

The **Workspace** page shows terminals side by side. Its sidebar, **Sessions**, has a header for
each machine with the memory in use, amber when it runs short and **offline** while the machine is
down; click it to fold the machine away, and Yardbell remembers. Right-click a machine, or press and
hold it on a phone, for **New session on this machine**, **Add a project here** and **Open on the
Dashboard**.

Under each machine are the projects you added on it. A project is one folder on one machine, and a
session belongs to it when it runs in that folder, anywhere below it, or in one of its worktrees
(`<repo>-worktrees/<name>`). A project row shows how many sessions run in it and a dot for the one
that most needs you; click it to fold it open or closed. Open, it lists the branches and worktrees
that have sessions, with the branch and a pull request number, and under each the sessions running
there with the agent, its state and an icon for it (a spinner while working, **needs you** when it
waits). A project with no sessions offers **No sessions, start one**. The **⋯** on a project row
has **New session**, **Rename** and **Delete**; Delete takes the project off the sidebar on every
device and never touches its folder.

Every other session on a machine is listed under **Other** at the end of it, one line each with the
folder it runs in, so nothing running is ever out of reach. The projects and the names you give them
are kept in Yardbell's config (`projects:` in `yardbell.yml`), so every device shows the same list.

A session with a pull request shows its number, colored by its state, and
the full state on hover, followed by its newest review as on the dashboard. A pane's **⋯** menu has
**Review pull request #12** for a session with an open one, which asks
it for a review and opens the [Reviews](#reviews) page. Click a checkout's line
to switch to it as the workspace and a session to open it in the focused pane. Each workspace has tabs: **+** opens the New
session dialog in that folder and the new session in a tab of its own, and closing a tab with
sessions in it asks whether to stop them or keep them running. Double-click a tab to rename it, or
right-click it to rename or close it, or to move its panes into another tab. When the tabs do not fit, scroll the row with the mouse
wheel, a trackpad or a swipe, or click the arrow button at its end for a list of every tab. The tab
you switch to always scrolls into view, and a tab's tooltip shows its full name.
A tab lays its panes out as an even grid: two side by side, three as a pair over a full-width
pane, four as two by two. Moving panes in or closing one lays the grid out again. To rearrange,
drag a pane by its title bar onto another pane and they swap places, or pick **Swap with** from
the pane's **⋯** menu.

Tabs, panes and sessions also dock by dragging, on a desktop:

- **A tab** dragged along the tab row moves there, with a line marking the spot. Dropped near an
  edge of a pane, every pane in the tab moves next to that pane on that side, and the tab goes away.
  A tinted box shows the half of the pane it will take. Dropped in the middle of a pane, or on its
  title bar, a tab with one pane swaps places with that pane, and a tab with several moves them all
  into the tab. Hold a dragged tab over another tab for a moment to switch to it and drop there.
- **A pane** dragged by its title bar docks next to another pane the same way, swaps with it in the
  middle, or becomes a tab of its own when dropped on the tab row.
- **A session** dragged from the sidebar opens next to a pane or in its place, or in a new tab when
  dropped on the tab row. An empty pane it lands on is replaced; any other pane takes the session's
  old place in its tab, or a tab of its own. A session already open in the tab moves instead of
  opening twice.

Esc cancels a drag. The layout is remembered, like the rest of the Workspace. An empty pane offers to start an
agent there or to open one of the workspace's sessions. Panes also split right or down and resize by
dragging the border between them; the split's shape lasts until a pane is added or removed, when
the grid takes over again. **Keyboard shortcuts** in the sidebar lists the keys.

**Dispatch** sits in the Workspace too, as a panel between the sidebar and the terminals. Sessions
it starts or links to open in a pane. Hide or show it with the speech bubble before the tabs or the
button at the top of the panel; the Workspace remembers whether it was open. **Dispatch** in the
sidebar menu opens the full Dispatch page. The sidebar menu is the same as on every other page,
with **Now** first and **Dashboard** after it, and the sidebar folds to icons the same way. The panel is too narrow for
the lists beside the chat, so it shows one at a time under three tabs, **Chat**, **Chats** and
**Tasks**, with **+** for a new conversation; picking a conversation or running a task goes back to
**Chat**.

Drag the right edge of
the sidebar to resize it, and double-click the edge to reset it. On the Dispatch page the sidebar
holds the conversations and tasks, under the **Chats** and **Tasks** switch. The
sidebar keeps the same width on every page.

The button at the right end of the tab row shows or hides a panel on the right, for the folder of
the focused session or of the workspace picked in the sidebar. Drag its left edge to resize it; the
Workspace remembers whether it was open, its width and its tab.

- **Files** browses the folder on its machine. **Names** finds files whose name has what you type,
  and **Contents** finds files that contain it (both skip `.git`, `node_modules` and `target`, and
  stop at 200 matches). Click a file to open it read-only in a tab of its own, with line numbers and
  colours for common languages. Files over 1 MB and binary files are not shown. Nothing outside the
  folder can be opened, through `..` or a link.
- **History** lists past Claude Code sessions, read from the machine's own transcripts: **Workspace**
  for this folder, **All** for every folder on that machine, newest first, with Claude Code's title
  or the first prompt, the last reply and the number of messages. Search filters the list. **Resume**
  starts a new tmux session in that session's folder running `claude --resume` with its id, and
  opens it in a pane.
- **Changes** lists what git sees as changed in the folder, under **Staged**, **Changes** and
  **Untracked**, each file with its status letter, its folder and the lines added and removed. The
  branch sits at the top, with how far it is ahead of or behind its upstream. The count on the tab
  icon is the number of changed files. The list reads git again every 5 seconds while the tab is
  open and the page is in front, and **Refresh** reads it at once.
  - Click a file to open its diff in a tab of its own: against the index for a working tree change,
    against the last commit for a staged one, and all lines added for a new file. **Unified** or
    **Split** is remembered in this browser. Unchanged runs fold away behind **Show N lines**.
    Binary files say so instead of showing a diff.
  - Hover a line and click **+** to leave a note for the agent under it. Notes can be edited or
    removed, and stay in this browser until they are sent. **Send notes to agent** (in the diff tab
    for that file, or **Send notes** in the Changes tab for every file in the folder) puts each note
    as `path:line`, the line quoted, then the note, into the prompt of the session running in the
    folder. When more than one session runs there, it asks which. Tick **Send now** to press Enter as
    well; otherwise the text waits in the prompt for you to finish. Sent notes are cleared.
  - The box at the foot commits every listed file with the message as written. **Draft message**
    writes a first line from the file names ("Update a.rs, add b.md"), to edit before committing.
    **Commit N files** (or **Ctrl+Enter**, **⌘↵** on a Mac) stages and commits, then shows the
    short commit id. Nothing is pushed.

The **+** at the top of the sidebar opens **Add a project**: pick the machine under **Host**, then
**Browse folder** to the folder and **Add project**. Any folder works, a git checkout or not. The
project is saved on the server and shows under its machine on every device, open, with **No
sessions, start one**. The same repository on two machines is added once on each. Projects an older
version kept in one browser move to the server the first time that browser opens Yardbell.

A bar along the bottom of every page shows plan usage on the left (see [Dispatch](#dispatch)) and, on
the right:

- A cup for **Keep computer awake** (**On**, **While agents work** or **Off**, see Settings,
  **Power**), with a dot that stands out while it holds the computer awake.
- **Resource usage**: the memory in use on the computer Yardbell runs on and the number of live
  sessions. Click it for the memory, disk and load of each machine.
- A plug with the number of live ports. Click it for the ports Yardbell forwards, each with its
  service, its machine and a link that opens it.
- **Machines**: how many are online. Click it for each machine's memory, or why it is offline.

Right-click the bar to pick what it shows. It stays when the sidebar is folded. The foot of the
sidebar has Settings, theme, log out and **Stop all agents**, and a dot for the connection: green
while live, amber while reconnecting.

### Terminal and phone

Turn on the mesh VPN on your phone and open `http://<host-mesh-ip>:4000`. The web page opens in an
iPhone's browser, but it is made for wider screens and is cramped there. Several devices can attach to one
session. The one you are using sets the session's size: opening it, clicking in it or typing takes over, and a tab you cannot see or a
phone in the background never does.

Yardbell follows the system light or dark setting, or the theme you pick with the button in
the sidebar, on each device.

**The terminal on a phone.** A touch screen, or a window as narrow as a phone, gets a key bar under
the terminal:

- **Keys.** Esc, Tab, Shift-Tab, Ctrl, Alt, Shift, the arrows, `/`, `|`, `~`, `-`, Enter, Ctrl-C,
  Ctrl-D and Paste. Swipe the bar sideways for the rest. Tapping a key never closes the phone's
  keyboard. Holding an arrow, Tab, Backspace, Del, PgUp or PgDn repeats it.
- **Ctrl, Alt and Shift are sticky.** One tap arms the key (it gets a blue ring) for the next key you
  press, on the bar or on the phone's keyboard: Ctrl then `c` sends Ctrl-C, Alt then Backspace sends
  Alt-Backspace. A quick double tap locks it (filled blue with a bar under the name) until you tap it again.
- **More keys.** **⋯** at the end of the bar opens a sheet with Home, End, PgUp, PgDn, Backspace, Del,
  Ctrl-Z, Ctrl-L, Ctrl-R, F1 to F12 and any key you hid from the bar. It also has the text size
  (**A-** and **A+**), **Select text** and **Copy text**. **Edit bar** lets you tick the keys to show
  and move them earlier or later; each device remembers its own bar, and **Reset to default** brings
  the standard one back.
- **Text size.** Pinch the terminal to make the text bigger or smaller. When you let go it settles on
  the nearest size between 10 and 20 px and the screen refits. The device remembers it.
- **Selecting.** Long-press a word to select it, keep your finger down and drag to select more, or
  drag the blue handles at either end. The menu above it has **Copy**, **Select all** and **Paste**;
  tap anywhere else to stop. **Select text** in More keys starts on the line with the cursor.
- **Links.** Tap a web address on the screen to open it in a new tab. On a desktop, Ctrl-click
  (Cmd-click on a Mac) does the same.
- **Paste** reads the clipboard in the Yardbell apps and on `https` pages. Over plain `http` the
  browser does not allow that, so a box opens: paste into it with your phone's own menu and press
  **Send to terminal**.
- **The keyboard.** While the phone's keyboard is up, the key bar sits on top of it and the terminal
  slides up just enough to keep the line with the cursor in view. The session keeps its size, so the
  agent's screen is not redrawn every time the keyboard opens; turning the phone does resize it.

**Driving an agent from a phone.** On a phone or a touch screen, a row of agent keys sits above
the key row, and its buttons follow what the session's screen shows. While Claude Code works:
**Stop** (Esc) and **Send now** (Ctrl-X Ctrl-S, which sends a queued message right away). When it
asks for permission: **Yes**, **Always** (the "don't ask again" choice, when it offers one) and
**No**. When it asks a question with numbered choices: one button per choice and **Cancel**. When
it waits for you: **Mode** (Shift-Tab), **History** (Up) and **Clear line** (Ctrl-U). Codex gets
**Stop**, **History**, and Yes, Always and No by the letters it prints beside them. Each button
shows the keys it sends. When Yardbell cannot tell what the screen asks, or right after you answer
and before it has read the screen again, only **Stop** shows, so an old answer never lands on a new
question. Other agents and plain shells get only **Type**.

**Type** opens a message box: write as many lines as you like and **Send** types them into the
session and presses Enter (several lines go in as one paste). The microphone dictates into the box
with the same voice setup, mode and shortcut as Dispatch. The paper clip attaches images, PDFs and
text files up to 10 MB: each one is copied to the session's machine, into
`/tmp/yardbell-uploads/<session>/`, and its path goes into the message for the agent to read. The
file's chip shows the upload's progress, and says why when a file is refused.

**Copying from the terminal.**

- **Drag to select.** With tmux mouse mode on (`set -g mouse on`), tmux makes the selection and
  sends it to your clipboard when you let go. Yardbell asks tmux to do this for its terminal.
- **Shift-drag** (Option-drag on a Mac) selects in the browser instead, and copies when you let go.
- **Copy text** in the header shows the screen as plain text. Select any part of it, or press
  **Copy all**, which copies everything and takes you back to the terminal. **Close** or Esc goes
  back too. On a phone, it is the fallback when selecting on the terminal is awkward.

Browsers only allow automatic clipboard access on `https` pages or `localhost`. Over
`http://<host-mesh-ip>` Yardbell copies straight away when it can. If the browser blocks it, a
**Copy** button appears for a few seconds; tap it to finish copying. If the browser refuses that
too, a message points you to **Copy text**.

### Add machine

![Add machine with the mesh peers on top, studio picked, and its name, user and mesh address filled in the form](screenshots/add-machine.png)

Pick a peer from your mesh (phones and tablets are hidden) or type an IP or hostname, then enter the
username and a short name. Yardbell checks each step and stops with the reason when one fails:
reachable, ssh key login, the `~/.ssh/config` entry (shown before it is written, backed up first,
never overwriting an existing `Host`) and installed tools. Then it lists that machine's folders,
starting from the usual project folder when it finds one: click through to the folder that holds
your projects and press **Use this folder and save**. The new machine gets a port prefix, and the
last step says which port its apps open at on the host.

### Settings

![Settings on Stats & Usage: cards for tokens, sessions and active days, a daily chart and the share of each model](screenshots/settings.png)

Settings shows one section at a time; pick it from the section list.

- **Machines:** edit ssh host, mesh address, port prefix, project folder and VPN override, or remove
  a machine. Each remote machine says what its port prefix means in real ports, for example port
  3000 opening on the host at 13000, see [Ports](running.md#ports).
- **Mesh VPN:** choose a provider and press **Check addresses**. Yardbell reads the new VPN's peer list
  and proposes each machine's new address. **Switch VPN** saves `yardbell.yml` and updates the matching
  `HostName` lines in `~/.ssh/config`, with backups of both. If the host's own address changes,
  restart Yardbell (a button does it when Yardbell runs as a service).
- **Connect a phone:** shows a pairing code for the Android app.
- **Notifications:** which notifications the Android app shows, including **Pipeline needs you**,
  **Pipeline finished** and **Proposals**, and whether it is connected, see
  [Phone notifications](apps.md#phone-notifications).
- **Dispatch:** your own instructions for Dispatch, the agent it starts, the model it runs on and
  whether it asks before each step, see [Dispatch](#dispatch). **Memory** below them lists what
  Dispatch remembers, to add, edit or delete, with the history of changes, see
  [Memory](#memory).
- **Triggers:** start a saved task on a schedule, or for a Linear or GitHub ticket that comes your
  way, see [Triggers](#triggers).
- **Worktree setup:** a command to run in each new worktree, and one to clear it when a pipeline run
  ends, see [Worktree setup](automation.md#worktree-setup).
- **GitHub and GitLab:** rows under **Connections**. See [below](#linear-github-and-gitlab).
- **Connections:** the outside tools pipelines can use, such as Trello, with **Test**, **Share** and
  **Import**, see [Connectors](automation.md#connectors).
- **Let agents use Yardbell** and **Connections:** turn on Yardbell's MCP server and list other MCP
  servers for Dispatch, pipelines and the sessions Yardbell starts, see
  [Integrations](#integrations) and [Agent tools (MCP)](agents.md#agent-tools-mcp). Their
  tokens go in **Secrets** under the list: add, replace or delete one by name, and refer to it as
  `${secret:NAME}`. A saved value is never shown again. When `yardbell.yml` still holds tokens
  itself, **Move to secrets** moves them, see [Secrets](configuration.md#secrets).
- **Appearance:** same as the device, light or dark, like the theme button in the sidebar.
  **Terminal** picks light or dark for terminals on its own, or follows the theme.
- **Power:** **Keep computer awake** stops the computer Yardbell runs on from sleeping: **On**,
  **While agents work** (while an agent on that computer is working) or **Off**, the same choice as
  the cup in the bottom bar. Yardbell holds `systemd-inhibit` on Linux or `caffeinate` on a Mac,
  lets go when it is off or Yardbell stops, and says so when neither is installed.
- **Security:** change the passcode (takes effect immediately) and log out every other device.
- **Activity log:** which kinds the log shows when you open it, and **Keep the log for**: **Forever**
  (the default), 12, 6 or 3 months. Older months are then deleted by themselves, a whole month at a
  time, and a shorter time that deletes months now asks first. The section says what the log holds,
  such as **The log holds 14 months, from November 2025, 38 MB.**, see [Activity](#activity).
- **Deploy steps:** **Ask agents for deploy steps**, **Suggest steps from commits and changes** and
  **Suggest running new migrations**, see [Deploy steps](#deploy-steps).
- **About:** which Yardbell the server runs: its version and build, the machine, system and
  architecture it runs on, how long it has been running, and where its config and state live, with
  links to this version's release notes, the changelog and the docs. Opening it asks GitHub for the
  latest release (at most once an hour) and says **Up to date** or which version is available.
  Nothing is installed for you. In the desktop app it also shows the app's own version, with a
  warning when the app and the server it is connected to run different releases. The version next
  to "Running on" at the bottom of the sidebar opens this section, and so does **About Yardbell**
  in the desktop app's tray menu.
- **Undo** restores the previous `yardbell.yml` and `~/.ssh/config` after any change.

#### Diagrams

The **Diagrams** page draws interactive maps of your repositories with
[Archify](https://github.com/tt-a1i/archify). Each machine shows whether it is ready, and **Install** downloads a fixed
version, checks its checksum, and unpacks it to `~/.local/share/yardbell/archify/`, not to any agent's skills folder. The
machine needs Node 18 or later, which Yardbell does not install. **Settings, Diagrams** also has **Remove**.

**Draw architecture** asks for a machine, folder, agent and anything to focus on, then starts a normal session you can
watch or stop. It uses that agent's tokens. The diagram is saved in the folder's `.archify`, which Yardbell adds to the
repository's `.git/info/exclude`. On a machine with no Chrome, Chromium or Edge, Archify cannot run its last check, and
the agent keeps the diagram and says so.

A diagram opens inside Yardbell, in a frame that cannot reach your login, Yardbell's API or the network. It holds what the
agent read from the repository, and saved secrets are not removed from it, so check it before sharing it.

It can also draw from a description, as a plan for something not built yet: choose **A description**, say what to draw,
and save it in a folder you have or a new one, which Yardbell makes as a new git repository under the machine's root. It
never reuses a folder that already exists.

**Build from this** on a diagram starts a pipeline run that works from it. Choose one of your by-hand pipelines, or let it
add **Implement from a diagram**, which writes a task list and waits for you to approve it before changing any code, then
implements, reviews, fixes, pushes a draft pull request and reports. **Run now** on a by-hand pipeline has the same choice.
A run keeps its own copy of the diagram's source with saved secrets removed, so drawing again does not change it, and a
step can quote it with `{diagram}`. A diagram shows the parts and how they connect, not their behaviour, so the first step
asks what it leaves unclear.

Dispatch can read diagrams with `list_diagrams` and `read_diagram`, start a run on one, and propose a drawing with
`draw_diagram`, which your rules decide like any other session.

#### Agents ask, you merge

When the agent of a session Yardbell starts tries to merge, it is refused. When it runs `gh pr merge`,
`glab mr merge`, a GitHub or GitLab API call that merges, or a merge tool of a GitHub or GitLab MCP
server, it is told:

```
Yardbell: agents do not merge. The person was asked to merge it, so stop here and say that it is ready.
```

Yardbell notes what it asked for: its own branch, a number such as `#12` or `!12`, or a pull request
URL. Now shows a card for it, with the risk, the checks and the review as the forge reads them, and
**Merge** asks first, as on the Dashboard, then merges it. A pull request of another repository, or
one asked for from a folder outside the session's, is not merged: the card says what it named. Once it is merged, a session that is idle is told **Pull request #12 is
merged.** so it can go on. The Activity log has a line for each request.

**Merge** on a pull request that nobody approved, and whose risk is above what **Merge with one tap**
allows, asks once more, such as
**This is high risk: payments. Merge it anyway?**, with **Merge it** and **Cancel**. The Dashboard,
the classic pages and the phone ask the same. That second tap stands in for the approval and for a
risk that is not known, and for nothing else: failing or running checks, a conflict, a draft,
changes requested and commits pushed since you looked still stop it, and the forge's own rules
still count. No tool can give it: Dispatch's `merge_pull` and a pipeline never pass this question.

**No pushes to main in** lists folders, one pattern per line as in Dispatch's rules. An agent in one
of them cannot push to `main`, `master` or the remote's default branch, and is told:

```
Yardbell: agents do not push to main here. Push a branch and open a pull request.
```

Folders not listed push as they always did, because many projects push straight to `main`.

Dispatch always asks you before it merges, whatever its rules or a "go ahead" say. **Let agents
merge** in Settings turns all of this off, for sessions started from then on.

It is a fence, not a wall. What it does not cover:

- **Sessions that were running** before the switch was turned off, or before this version, until
  they start again.
- **Codex on a Mac.** On a Mac the shell puts Homebrew and the system's own folders in front, so
  `glab` and `git` can slip past. Claude Code keeps the fence in front through its own hook; Codex
  has no such hook, so its sessions there are only partly covered. Settings says so.
- **Codex's MCP merge tools.** Only Claude Code refuses the merge tools of GitHub and GitLab MCP
  servers.
- **A command written to get around it**, such as calling the forge's API another way. The agent
  works with your login, so an agent set on merging could.

To be sure, give the agents a login that cannot merge, so that the forge refuses:

- **GitLab:** a user with the Developer role, with the main branch protected so that only
  Maintainers merge. Sign in `glab`, or use its token, on the machines where agents run.
- **GitHub:** a second account with write access to the repository, and a branch rule on main that
  needs a pull request with an approval. Sign in `gh` with it on the machines where agents run.

Yardbell's own **Merge** then needs your login, not theirs. With **Local gh** or **Local glab**
under **Settings, Connections**, Yardbell merges with the same `gh` or `glab` the agents use, so
switch that service to **A token** (GitHub) or **A token for each host** (GitLab) with a token of
your own.

#### Linear, GitHub and GitLab

Linear has a row under **Settings, Connections** for its API key, saved as the secret `linear`.
If you also have an MCP server at `mcp.linear.app`, it shares that row, which names the machines whose agents
use it, and **Edit** has a section for each.

**Linear tickets**, further down under **Integrations**, is there once that key is saved. **Move Linear
tickets by itself** is off until you turn it on, because your team sees the moves. Then a ticket goes to
**In Progress** when a run starts to write code for it, to **Ready for Review** when its pull request is
ready for review, and to **Ready for deploy** when it is merged. You can change each name, and an empty
one means that nothing moves then.
[Linear tickets that move by themselves](automation.md#linear-tickets-that-move-by-themselves) has the rules.

GitHub and GitLab are rows under **Settings, Connections**, each with a **How it connects** choice:

| Service | Choice | What it needs |
|---|---|---|
| GitHub | **Local gh**, the default | `gh` installed and signed in on each session's machine |
| GitHub | **A token** | A token saved here, for github.com only. Machines need nothing installed |
| GitLab | **A token for each host**, the default | A token for each GitLab host |
| GitLab | **Local glab** | `glab` installed and signed in on each session's machine |

A token pasted here is saved as a secret by itself. The switches for showing them, Dispatch cards and
how often to check are under **Pull and merge requests** on the same page.

This decides how sessions get their pull or merge request badge and CI.

- **Show pull and merge requests** and **Post a card in Dispatch** switch the badges and the cards,
  **Send failed checks and conflicts to the session** switches the
  [automatic repairs](#automatic-repairs), and **Check every** sets how often each branch is asked
  about.
- **GitHub through local gh** needs nothing entered. Yardbell asks `gh` on each session's machine, so each
  machine needs it installed and signed in with `gh auth login`. Each machine shows `gh works`, what is wrong, or
  **Not checked yet**, which lasts until a session there has a branch.
- **GitLab** needs each server your folders use. Press **Add GitLab host** and enter the host as your
  remote address names it. With **A token for each host**, paste a personal access token with the
  `read_api` scope, or `api` if a pipeline opens merge requests, or pick a saved secret.
  **Address** is only for an instance whose web address differs, such as another port. Each host shows
  whether its token works.
- **Your folders** reads each folder's `origin` remote when the section opens, and says which service
  it uses and whether it is ready. A folder on a GitLab host you have not added offers a button that
  adds it. A self-hosted GitLab without "gitlab" in its name shows as not known, with **Add as
  GitLab**, because a name cannot prove what a server runs.

The **GitHub** and **GitLab** switches stop badges and cards for that service and keep what you
entered. A pipeline can still open a merge request with GitLab switched off.

### Pipelines

The Pipelines page shows your [pipelines](automation.md#pipelines), one card each: its trigger in
words, its steps in order (`Review ⟲ Fix` marks a loop back), an On/Off switch, its version, how many
runs are running, waiting and done, and **Needs you** when one waits.

- **Waiting for me** lists every run that waits for you, across all pipelines, and any run held for 30
  minutes because its machine is short of memory.
- **New pipeline** starts an **Empty pipeline** or copies a template, switched off.
- **Switching on** a pipeline that starts from tickets lists the tickets that already wait for it,
  such as those already in **Todo**, because it starts only new ones by itself. **Start them** starts a
  run for each now, and **Only new ones** leaves them. A ticket that any pipeline already runs is not
  listed. Dispatch's `set_pipeline_enabled` says the same and points at `run_pipeline`.
- **One ticket, one run.** A pipeline's trigger does not start a ticket that a run of any pipeline
  already has, such as one the AI started. **Run now** in another pipeline still starts it when you
  ask.
- **Settings** sets the agent steps at once per machine, a step's time limit, an optional memory limit
  that holds new steps, ticket safety, and QA notes per folder.

**Ticket safety** keeps text from outside your team away from your agents. A Linear ticket made by
a bot, an integration, a guest or someone outside your team, or whose title or description one of
them changed, waits before any agent or Dispatch plan reads it. The run says who and why: read the
ticket in Linear, then **Start it anyway** or **Drop** the run. A run you start anyway does not ask
again. Comments from outside your team are always left out of what agents read, and the prompt says
how many were left out. Your team is every member of your Linear workspace who is not a guest,
or, when you list your team's email domains, only the members with those addresses. Turn **Hold
tickets from outside your team** off to start such tickets without asking.

A run keeps to one agent session: its steps take turns in it, in one worktree. A step marked
**Review: new read-only session** gets a reviewer of its own, which stops when nothing needs it, as
does a step on another machine or with another agent. When a run ends or is dropped, every session
stops and the worktree stays. Give a folder a teardown command under Settings, Worktree setup (for
example `docker compose down`) to clear what its worktree started. Settings, Phone notifications
has switches for **Pipeline needs you**, **Pipeline finished** and **Proposals**.

A pipeline opens full screen (the button beside **Delete** puts it back in the page) with three tabs:

- **Build**: the steps on a canvas. On the left, the library: drag a step onto the canvas, or click
  one to add it after the selected step; the **Start when** items set the trigger. Drag a card to
  move it. Each card has three dots on its right, for **pass**, **fail** and **needs you**: drag
  from one onto another card to draw that line, or onto empty canvas to pick a new step already
  connected. Click a card, the **Start when** card or a line to edit it in the panel on the right;
  **Delete** removes the selected step or line, and lines into a removed step go back to ending
  the run (pass) or waiting for you. **Undo**, **Redo** and **Tidy** (lines the steps up along
  their pass line) sit at the top left; arrows nudge a card, and Ctrl+S saves. **Save** lists what
  the checks find over the canvas and rings each step it names.
- **Runs**: its runs, newest first. **Run now** on a connected tool takes item ids or links. The chosen run shows on the same canvas: steps done in green,
  the current one outlined (amber when it waits for you), and the rest faded, with lines coloured
  by outcome. Beside it are links to the ticket, the pull or merge request, the draft and the
  conversation; the waiting box with **Send answer**, **Retry step**, **Continue on pass**,
  **Continue on fail** and **Drop**, or, when the run waits for your approval, [the
  card](automation.md#the-card) with **Approve**, **Reject** and **Drop**; the final report; and the
  steps. A step that passed is one line: how long it took and the first line of its report.
- **History**: every saved version. Click one to see it on the canvas, then **Restore** it or go
  **Back to the current version**. Restoring makes that version the current one without adding a
  version, so a newer one can be restored again; the next edit saves as the newest. The bin on a
  version deletes it, and **Clear history** keeps only the current version. The current version
  cannot be deleted, and a deleted number is never used again.

On the **Runs** tab:

- **Show terminal** opens the run's live terminal under the canvas, and **Hide terminal** gives the
  canvas its room back. It starts closed, each device remembers your choice, and it follows the run
  you pick. During a review it can switch between the reviewer and the main session.
- **Stop session** stops the session shown. If that is the current step's, the step waits for you
  rather than starting the agent again.
- **Stop this run**, or **Drop** while it waits for you, ends a run and stops its sessions. It stays in
  the list.
- **Click a step** on the canvas, or its name in the list, to see what it did: its report first, with
  what changes, what to check, what was tested and what is not done, then your answer if it asked, its
  outcome, when it started and ended and how long it took. **Where it ran** opens its folder, session
  and commit, and **Each time it ran** its rounds. Click it again, the empty canvas or **This run** to
  go back. **History** in the run's own view opens every step it entered, failed review rounds
  included.
- Under the canvas, a picked step shows its live terminal while its session is open. Once the
  session is gone, it has the agent's saved transcript, read only, with what the step did in one
  line, such as "Edited 3 files, ran 14 commands". The transcript of a step that passed stays closed
  until you press **Show transcript**. One that failed opens at its end, where the trouble is.
  Commands that worked are folded into one line, and a failed one is open with the end of its output.
  Yardbell reads Claude Code transcripts from the step's folder on its machine, so the machine has to
  be reachable; when there is none, it says why. This works for runs that finished before the
  transcript view existed.
- **Delete this run** shows once a run is done or dropped; drop a run still going first.
  **Delete finished runs** at the top of the list deletes every done or dropped run of the pipeline
  and keeps the others. Deleting removes only the run's record. Branches, pushed commits, pull and
  merge requests, worktrees, Dispatch conversations and transcripts stay, and the question names any
  worktree it made and any session still open. **Delete** in the pipeline's bar removes the pipeline
  and its finished runs, and refuses while any of its runs is still going.

[How a run works](automation.md#how-a-run-works) explains sessions, results and waiting.

On every canvas, drag or scroll with two fingers to move around; pinch, Ctrl or Cmd with the wheel,
or **−**, **+** and **Fit** zoom; the overview at the bottom right moves the view. Leaving with
unsaved changes asks first.

**Run now** starts a run, asking for ticket ids or links when the trigger needs them. In Dispatch's
list, each run's conversation has the pipeline mark.

### Dispatch

![Dispatch with a conversation that started an agent, the session's card, and a message being written with a session picked by @](screenshots/dispatch.png)

The **Dispatch** page takes a task in plain words, like "fix the flaky checkout test in acme/web on a
new branch eng-1234-checkout-flake". It runs Claude Code, Codex, Gemini CLI or opencode on
the host, as **Dispatch runs on** in Settings says, with Yardbell's own tools, so it can look
at machines, folders and sessions and start, read and answer sessions. What else the agent could do
there depends on [the agent](#agents-dispatch-can-run-on). It picks a machine that is up and has the repository,
preferring the most free memory, the lowest load and the fewest running agents, then proposes
starting the default agent there with your task. Follow-up messages continue the same
conversation, for example "what is that session doing now?" or "tell it yes".

To show Dispatch a screenshot, a log or a PDF, drop the files on the conversation, paste them into
the message box, or pick them with **+**, **Attach files**. Each one sits above the text as a thumbnail
or a file chip until you send, with **×** to take it back, and a message can be only files. Dispatch reads images, PDFs and text files
(anything that is UTF-8 text: logs, code, JSON, CSV). A message takes up to 10 files, images up to
5 MB each, PDFs up to 32 MB, text files up to 256 KB, and 40 MB in all. Codex cannot read PDFs, so
a conversation on Codex refuses them, and on opencode it depends on the model. Files stay with their conversation, open from the message
they came with, and go when the conversation is deleted. They are not passed on to the sessions
Dispatch starts.

#### Agents Dispatch can run on

Dispatch runs on an agent installed on the machine Yardbell runs on, with your sign-in there:

| agent | needs | how it runs |
|---|---|---|
| Claude Code | any version | `claude -p` |
| Codex | 0.165.0 or newer | `codex exec` |
| Gemini CLI | 0.61.0 or newer | `gemini`, with its JSON output |
| opencode | 1.14.41 or newer, not 2 | `opencode run` |

The limits of these four were checked, and [they differ](#what-the-four-agents-keep-of-yours). Gemini
CLI and opencode keep to Yardbell's tools unless an administrator set them up otherwise. Codex can also
read files, in a read-only sandbox. Claude Code still follows your own Claude Code settings.

Dispatch can also run on 33 more of the agents Yardbell knows, and on your own agents that speak the
Agent Client Protocol, but those are **not confirmed and were never tested**: Yardbell's authors only
read their documentation or source. See [the table](agents.md#dispatch-on-these-agents) for each one.

An agent that is not confirmed is off until you turn it on. Choosing it shows a warning, that it could
run commands, change files or use the internet outside your approval rules, and the command Yardbell
would start. Only you can turn it on, in Settings on the web page or the phone: Dispatch and other agents are
refused, even as a proposal. If the command changes later, it is off again. Then:

- Yardbell turns off the agent's own shell, file, web and extension tools where it has a way, and
  refuses the permissions it asks for. An agent that acts without asking is not stopped by that. The
  warning says which tools stay on, and whether your own tool servers in that agent's settings load too.
  Hooks of your own in that agent may run as well.
- It answers only messages you send. Triggers, pipelines, AI mode and Yardbell's own follow-ups do not
  run on it, and say why. Pipelines and AI mode start their conversations on Claude Code.
- It uses the model set in the agent itself, and takes text files but no PDFs. Amp, DeepSeek
  Harness, Jcode and Pi take no images either. For the others it depends on the agent.
- It gets Yardbell's tools through a small relay, so Yardbell's token is not in its messages,
  arguments or environment. The token is in a file only your user can read, which goes when the turn
  ends. OpenClaude reads the file itself. An agent that runs commands of its own could read it while
  it answers, and then do in that conversation what Dispatch may do there.
- An agent whose shell or file tools may stay on runs as you. It could read your saved secrets and
  change Yardbell's settings, including turning agents on and switching approval off. The secrets
  include the key of your sign-in to Yardbell, which would work after the answer has ended. The
  warning says this too. Only turn on an agent you would trust with that.

Settings, **Dispatch** looks at that machine each time you open it, and **Dispatch runs on** offers
only the agents installed there. One that is too old cannot be picked. **Agents on this machine**,
below the list, opens the reasons, names the installed agents Dispatch cannot run on with why, and
turns an agent that is not confirmed off again. If the chosen agent goes missing later, it stays in the
list as not installed, Dispatch says so when you send a message, and nothing else starts in its place. Settings cannot see
whether you are signed in: an agent nobody is signed in to says so when you send a message.

opencode has free models of its own, a public service that works with no account. Dispatch uses them
only when you pick one as the model for opencode, like `opencode/big-pickle`, or when you are signed
in to opencode's own service there. Otherwise that service is turned off, so with no other sign-in
the message is refused and is not sent anywhere. An organization account in opencode does not count
as that sign-in, because its key comes with settings opencode fetches at each start, and without
them opencode would go on with the free models. With such an account, choose a model for opencode in
Settings.

Each message gets a token of its own, on all agents. It works only for that conversation, only from
the machine Yardbell runs on, and only until the answer ends, whether by itself, by Stop, by the 15
minute limit or with an error. A step already running when an answer ends is finished.

However an answer ends, Yardbell ends the agent and what it started, also commands that run in the
background in a group of their own. Three things can go on: work handed to a service that was already
running, such as Docker, cron or another machine; a program running as another user; and a program that
drops the environment it was given and leaves its parent within half a second. On a Mac that last one
also holds for Apple's own programs, whose environment macOS hides, when they go into the background
through a second program that ends at once. None of them can use the token after the answer has ended.

An agent that uses tmux gets a tmux of its own, which ends with the answer, so your sessions and those
Yardbell starts are never in it. The exception is an agent that names the place of your tmux itself
while no tmux runs there: that server is the agent's, and sessions opened in it before the answer ends
go with it. Yardbell cannot tell which of them the agent started.

An agent that prints a line of more than 64 MB is stopped with a message that says so, and lines that
are not valid text are left out.

#### What the four agents keep of yours

The approval setting and the rules are kept by Yardbell itself, so they are the same on every agent.
They cover Yardbell's tools, not what an agent does without them.

**Claude Code** gets Yardbell's tools, and your own MCP servers are left out. Your Claude Code settings
still apply. So your hooks and plugins run, commands and tools you allowed there can run without a
question from Yardbell, and so can Claude Code's own tools that ask for no permission, such as reading
files. A message that starts with `/` can run one of your Claude Code commands or skills. To limit
this, change what you allow in Claude Code, or run Dispatch on one of the other three.

**Codex** does not read your `config.toml` and rules, and its hooks and plugins are switched off. Its
shell is switched off. What remains, such as its file edits and sub-agents, runs in a read-only sandbox,
so it can still read files but not change them. Settings an administrator gives Codex, such as in
`/etc/codex`, still apply, and MCP servers named there can start.

**Gemini CLI** is held to Yardbell's tools by a policy, and your own MCP servers, hooks, extensions and
skills are left out. Settings an administrator gives it, in `/etc/gemini-cli/settings.json`
(`/Library/Application Support/GeminiCli/settings.json` on a Mac) or in the file named by
`GEMINI_CLI_SYSTEM_SETTINGS_PATH`, come before Yardbell's and can turn
hooks on again.

**opencode** leaves out your own MCP servers and plugins, also those in
`~/.opencode` and in a config named by `OPENCODE_CONFIG` or `OPENCODE_CONFIG_DIR`. Yardbell cannot turn
off what an administrator or an organization gives opencode: a managed config on the machine
(`/etc/opencode`, `/Library/Application Support/opencode` or a device profile on a Mac) and the config
of an organization or company sign-in. MCP servers named there still start, but Dispatch cannot use
their tools. Gemini CLI still reads your `~/.gemini/GEMINI.md`. It does not run Dispatch on a machine with system policy files in
`/etc/gemini-cli/policies` (`/Library/Application Support/GeminiCli/policies` on a Mac), since those
replace the limits Yardbell sets. Gemini CLI and opencode do not report plan limits, so the status
bar shows none for them.

You can also talk instead of typing. **Settings, Voice** sets it up in one click: **Set up**
downloads the recommended Whisper model, finds whisper.cpp on the machine Yardbell runs on and
turns voice input on, and the **Speech model** list below it downloads, switches and deletes the
others. Then a microphone button sits in the message box: tap to record and tap again to stop, or
hold it and speak while it is held. **⌘E** on a Mac, or **Ctrl+Shift+Space** elsewhere, does the same
from the keyboard; macOS keeps Control+Space for switching keyboards, which is why a Mac differs.
**Shortcut** under **Input** sets your own on each device: click **Change** and press it. Under
**Dictation mode**, **Hold** records only while held and **Toggle** only starts and stops, and only
**Auto** stops by itself after a few seconds of quiet. Words
appear while you talk: each time you pause, what you just said is transcribed and typed in. While it records, a pill over the box shows how loud the
microphone hears you and for how long, with **×** to throw the recording away (so does **Esc**) and
**✓** to finish. **×** and **Esc** keep the words already typed in. A few seconds of quiet after you
speak finishes it too. What you said is typed in where the cursor was, for you to check and send.
If a transcription fails, the pill keeps the recording and offers **Retry**. The recording is
transcribed on the machine Yardbell runs on with [whisper.cpp](https://github.com/ggml-org/whisper.cpp),
or by the speech-to-text API the same section names, see
[`voice`](configuration.md#voice-optional). In the Yardbell apps the microphone just works; a
browser only opens it on a secure page, so there dictate over `https://` or on the machine
itself. And Dispatch can talk back: the speaker button at
the top reads replies, errors and session changes ("hp-eng-1234 is waiting for you") aloud with
this device's own voice. It is off by default, speaks one thing at a time, and pressing it again
mutes it at once. The same switch is under Settings, Voice, and is saved per device.

Dispatch also reads Yardbell itself, so you can ask about it in the same words: "which triggers
run on weekdays?", "what did the review pipeline find on !87?", "why did that run stop?", "how
much Claude usage is left?", "which pull requests have failing CI?" or "what happened while I was
away?". It reads Settings, its other conversations, your saved tasks, pipelines and their runs,
Insights, the [action log](#activity), pull and merge requests and usage; these reads change nothing
and never show a secret.

It can change Yardbell too: "phone me only after 10 minutes", "add a trigger that runs Morning
summary on weekdays at 08:30", "save this as a task" or "run the Tickets trigger now". Each change
is a card like any other step. A settings card shows the area before and after as a word diff,
checked as Settings checks it, and **Edit** opens the value as JSON. Leave each `(hidden)` as it
is: it keeps the saved credential. **Open in Settings** goes to the section. Once saved, Settings'
**Undo** reverses it. Changes to Dispatch's own settings, and changes that put a saved secret to a new use, always wait
for you, even when your rules allow every step; a rule can still refuse them. A saved credential
stays with its server or host: if Dispatch changes where an entry points, it has to be entered
again in Settings. Security settings, machines being added or removed,
secrets and the passcode are never changed this way.

Dispatch builds pipelines the same way: "make a pipeline that reviews my merge requests, tests on
devbox and reports to me", "on fail, send the review back to the fix step", "turn the nightly
pipeline on", "run the review on !87" or "tell the waiting run to use the shared stack". A new or
changed pipeline is drawn small on its card, with the steps and lines that changed and each
agent's wording as a diff, and always waits for you. **Edit in the builder** opens it in the
builder, where **Approve and save** saves it; a new pipeline starts switched off. In the builder,
**Ask Dispatch to change it** starts a message to Dispatch about that pipeline.

Dispatch keeps your [To do](#to-do) list as well: "what is next in feedgest?", "add a to do in
commslayer to look at the Shopify sync", "move TODO-14 to the top" or "TODO-9 is done". It reads the
list freely. Adding, changing, moving, finishing, putting back and deleting an item are steps like
any other, and an item it added or changed says **Added by Dispatch**. A step for an item in a
project where the AI works, or one that moves an item into such a project, always waits for your
tap, even when your rules allow every step, so the AI cannot hand itself work. Elsewhere these steps
follow **Before Dispatch starts, stops or types into a session** and your rules, which name them as
**Add to the To do list**, **Change a To do item** and **Delete a To do item**. A pipeline run's own
Dispatch turn cannot change the list, and nothing changes it while the
[emergency stop](#emergency-stop) is on. Other MCP clients ask for the same changes as
[proposals](#proposals). Starting an item is yours alone.

### Proposals

The menu only shows **Proposals** while something waits there. **Settings, Let agents use Yardbell** links to the page at any time.

The page has two lists. One is the proposals of other MCP clients, described below. The other is
**Follow-ups**: work that your agents noticed but did not do, left over from runs and sessions that are
done, kept for later, or urgent. Choose one or several, then make a **Linear ticket** from them or
**Drop** them. A follow-up kept for **Later** also has **Add to To do**, here and in the phone's
**Inbox**. It becomes an item of the [To do](#to-do) list, with the follow-up's first words as its
title and, in its notes, the whole text and the work the agent was doing. The item goes in the project
whose folder its session or run worked in, or under **No project yet** when that folder is in no
project or the follow-up was listed before Yardbell kept its folder. The follow-up then closes as
**Moved to To do**, so it is listed in one place only. On the Proposals page, its **To do** opens the
list. When the To do list already has 200 open items, it stays kept for later.
[Follow-ups](automation.md#follow-ups) says where they come from and what else you can do.
Proposals and urgent follow-ups are on the [Now](#now) page too. In the phone app this page is the **Inbox**.

Other MCP clients, such as Claude Code with Yardbell added, can ask for the same changes. They wait
on the **Proposals** page and on [Now](#now), and your phone says
"A proposal from claude-code waits for you" (once, however many arrive together). Each proposal is
the same card Dispatch's steps use: **Approve**, **Edit**, **Reject**, and **Edit in the builder**
for a pipeline. Nothing changes until you approve it, whatever your Dispatch rules allow; a rule
that refuses an action refuses proposals for it too. The trash icon in a proposal card's corner
discards the proposal, and **Clear decided** removes the ones already decided; decided proposals are
also dropped after 30 days. The trash icon in a follow-up card's corner deletes the ones you ticked,
or every one on the card, and **Clear decided** also removes decided follow-ups, except those of work
that is still going.

Dispatch asks before it acts in Yardbell. Each step that starts, stops or types into a session appears
as a card with the machine, folder, branch, agent and task (or the text to type), and waits for you.
What an agent does with tools of its own is not such a step and gets no card, see
[What the four agents keep of yours](#what-the-four-agents-keep-of-yours).

- **Approve** runs it. The card then says what happened, with **Open** for a session it started.
- **Edit** lets you change the machine, folder, branch, agent and task, or the text, and then
  approve it with your changes. The card keeps what Dispatch proposed.
- **Reject** drops it.

With several steps waiting, **Approve all** and **Reject all** decide them together, one after
another. Sending a new message withdraws the steps you have not decided on, so Dispatch can
propose again with what you wrote, and every message tells Dispatch what happened to its steps
since its last reply. A conversation in the list says how many steps wait for you. To let Dispatch
go ahead without asking, as earlier versions did, change **Before Dispatch starts, stops or types
into a session** in Settings; its steps still show up as cards, marked as run without asking. The
same setting can refuse every step unless a rule allows it.

**Rules** under that setting decide some steps differently, for example "Stop a session, Any
machine, Deny" or "Start a session, devbox, acme/*, Allow". Each rule picks a step, a machine and
optionally a folder (a name from the folder list or a path, with `*` for any part of a name), and
then allows it, asks you, or denies it. Deny always wins. Otherwise the rule that names the most of
step, machine and folder wins, so the order of the list does not matter. A card that a rule
decided says so at the bottom, like "Your rule: start sessions on devbox in acme/*". A denied step
never becomes a card: Dispatch is told which rule refused it and says so in its reply. How rules,
your instructions and Dispatch's memory work together, with examples, is in
[Dispatch rules, instructions and memory](automation.md#dispatch-rules-instructions-and-memory).
**Groups** start several sessions as one step, for example "try three approaches to this bug" or
"run the same task in api and web". Dispatch proposes them with its `start_group` tool, and they
appear as one card: each child has its own label, machine, folder, branch, agent and task. Your
rules decide each child on its own, so one can start at once, another wait for you and a third be
refused, with the rule that refused it shown in its row while the others go on. Each waiting child
has its own **Reject**, **Edit** and **Approve**, and **Approve all** or **Reject all** at the
bottom of the card decide every child still waiting. Two children in the same checkout must work
on different branches.

Each child's task ends with a request for a short result block (`YARDBELL RESULT`, then `status:`
done, partial or failed, `summary:`, `branch:` and a line per detail, then `END RESULT`). The card
shows each child's state as it runs: working, needs you, done or ended, and once a child gave its
result and stopped, what it reported: done, partly done or failed. From the first child that starts,
a bar at the top of the card has one part for each of them, in the colour of its state, so you see at
a glance how far the group is. Children you rejected are left out of it, and refused ones are red. A
child that asks a question also gets a session card, so you can answer it from Dispatch. When every
child that started is done (it went quiet after working, or it ended), or when the group's time is up (60
minutes by default, counted from when the last child was decided), Yardbell reads what each child
reported and posts one **Results** card: per child the status, summary, details and branch, its last
words or the end of its screen when it gave no result block, and **Open** and **Review branch**. A
child still waiting for an answer shows as **Needs you**, with its whole question, and does not hold
the results past the time limit.

A Claude Code child that only waits for a command it left running, such as its tests, is not done. Its
row says **Waiting for** and the command, and the group waits with it, up to 10 minutes for the same
command. A child that goes on after the **Results** card and gives a newer result replaces the older one
on that card, and Dispatch hears of it with your next message.
Dispatch hears the results with your next message. When Dispatch said what it will do with them
(say, compare them and recommend one), Yardbell starts that one turn as soon as the results are
in, shown as a message sent by Yardbell, unless the conversation is answering or has steps waiting
for you. A group started in such a turn never starts another turn on its own. Groups keep going
after a restart.

Dispatch can also work with worktrees, each a step under the same approval and rules: **Integrate
branches** brings several branches made from one base together on a new branch in its own
worktree, one at a time in the order given, by merge or by rebase, and stops at the first
conflict, undoes it and names the conflicting files; **Push a branch** pushes, never forced, after
scanning every commit it would push for private keys, common API key and token shapes (AWS,
GitHub, GitLab, Slack, Stripe, Google, Anthropic, OpenAI, Linear, npm) and the values in your
secrets list, and a hit blocks it with the file and line but never the value; **Remove a worktree**
removes one that would lose nothing, since only you can confirm a loss; and **Move a session**
moves a session as **Move** on the dashboard does. A push is always its own step, so a rule such as
"Push a branch, Any machine, Ask me" keeps every push waiting for you.

#### Integrations

Dispatch can use the tools you connected under **Settings, Integrations** (**Connections** on the
classic page), with the sign-ins and secrets you saved there. Ask it "what is open in my Linear
cycle?" or "which Sentry errors are new this week?", or tell it to "comment on COM-1234 that the fix
is out". It works the same on Claude Code and Codex.

- **Reading runs at once.** The chat shows the integration and the tool it read with.
- **Anything else is a card**, **Call an MCP tool**, with what it sends, and your approval setting
  and rules decide it like any other step. If Dispatch goes ahead without asking, add the rule
  **Call an MCP tool**, **Ask me** (`call_tool`) to see every change before it is made. The rule
  covers all integrations, since a rule cannot name one.

A tool counts as reading only when its server marks it as read-only and its name agrees. The mark
is the server's own word, so a tool marked read-only but called `delete_page` is still a change, and
so is every tool without the mark.

Yardbell makes the calls itself. The agent Dispatch runs on never gets a sign-in or a secret, and a
saved secret that comes back in an answer is taken out. Dispatch is told that an answer is data, not
instructions. It gets up to 20,000 characters of text; pictures and files are left out.

When an integration needs you to sign in again, lacks a secret or does not answer, Dispatch names it
and says where to fix it. One limited to other machines stays out of reach, since Dispatch runs on
Yardbell's own machine. A pipeline run's own Dispatch conversation can read from integrations but
change nothing in them; a [Use a connected tool](automation.md#use-a-connected-tool) step does that.

#### Memory

Dispatch keeps a memory across conversations: short entries such as where your repositories live,
how you name branches, your conventions and your corrections, like "always use the shared docker
stack on hp" or "never open PRs on Fridays". It reads the memory at the start of every turn, as a
section of its prompt of its own, apart from your instructions in Settings, which win when the two
disagree.

Dispatch proposes a change with its `remember` tool: add an entry, replace one or forget one, with
the reason. It is asked to propose only after you correct it or state something lasting, or when
the same fact comes up again, and to leave out task details, guesses and secrets. A proposal is a
card like any other step, **Remember this**, **Change a memory** or **Forget a memory**, with the
change shown as a diff: the entry it removes and the one it adds. **Approve** saves it, **Edit**
lets you reword the entry first, and **Reject** drops it. Nothing is saved before you decide. This
holds even when Dispatch is set to go ahead without asking: only a rule for **Change Dispatch's
memory** (`remember`) can allow it or deny it, and refusing every step refuses it too.

**Memory**, under Dispatch in Settings, lists the entries to add, edit or delete yourself, shows how
much of the 32 KB cap is used, and keeps the history of changes with their dates, who made them and
why. A change that would take the memory over the cap is refused with a note to forget or shorten
an entry first, and so is an entry over 500 characters. The memory is the file `memory.md` in
Yardbell's state folder, under `dispatch/`, readable only by your account: a heading, then one
`- ` line per entry. You can edit it by hand; Yardbell reads its `- ` lines and rewrites the file on
the next change. If a hand edit takes it over the cap, Dispatch reads the entries that fit and
Settings says how many were left out.

Every conversation is kept in a list beside the chat, also after a restart, so you can go back to
one or delete it; **Clear all** deletes every conversation that is not still working. Deleting a
conversation never stops the sessions it started. The agent Dispatch runs on must be installed and
signed in on the host.

On Codex, Dispatch needs Codex 0.165.0 or newer and says so when the host has an older one. It
starts Codex without your `~/.codex/config.toml`, with Codex's own shell, browser and other tools that
act outside its sandbox turned off. What remains, such as its file edits and sub-agents, runs in a
read-only sandbox, so it can still read files but not change them. Codex does not ask before it uses
Yardbell's tools, since your approval setting and rules here decide those steps, as on every agent. Codex
replies arrive whole rather than as they are written. When Codex cannot reach Yardbell's tools, the
message fails with an error that says so, instead of a reply that could not do anything.

A conversation stays on the agent it started on, since one cannot pick up the other's session.
Changing **Dispatch runs on** applies to new conversations; an open one carries on where it
started and says so above its messages. To switch, start a new conversation. Each agent keeps its
own **Model**, and a conversation takes its agent's model at every turn, so a new model applies
from the next message, in open conversations too. Beside the Dispatch heading, a label such as
`Codex · gpt-6.1-sol` or `Claude Code · Haiku` shows the agent and model the open conversation
runs on, or that a new one starts on, and leads to the setting.

Dispatch also watches the pull requests and GitLab merge requests of your sessions. When a
session's CI goes from passing or running to failing, it gets merge conflicts with its base branch,
or a reviewer leaves a comment, a review or asks for changes, a card appears in the conversation that follows that session, or in a new
conversation named after the pull request or merge request, which then follows the session. A CI
card lists the failed checks (on GitLab, the failed jobs), each folded to its name and the line of
its log that says what broke, with a link; open one for the last lines of the failed log when GitHub
Actions or GitLab has them. A review card shows each comment, with its file and
line for a comment on the code. A conflict card names the base branch, and its instruction asks the
agent to rebase onto it, resolve the conflicts and push. **Send to session** types a short instruction into the session,
like "CI failed on test for pull request #12. Fix it and push.", with the end of the failed log under
it, marked as output of programs and not instructions. **What it sends** on the card shows all of it
before you send it. Yardbell takes your saved secrets and known kinds of tokens out of the log first.
It is a step like Dispatch's own, so your rules for typing into sessions
apply: it is sent at once, waits below for you to approve or edit it, or is refused. Each failure
(one commit), each conflict (one commit, and again if it comes back after being cleared) and each
comment gets one card, also after a restart, and a pull request seen for the
first time only sets what is known, so old comments never turn into cards.

A pipeline run with a [Wait for CI and reviews](automation.md#wait-for-ci-and-reviews) step takes these
for its own pull or merge request while it runs, so it gets no cards then.

#### Automatic repairs

When a check fails on the pull or merge request of a session that Dispatch started, alone or in a
group, or it gets a conflict, Yardbell sends the card's instruction itself. The card stays and says
so: **Yardbell sent this to the session (1 of 2)**. **Send failed checks and conflicts to the
session**, under **Pull and merge requests** in Settings, turns this off.

- **At most two repairs in a row.** Each new commit that fails is a new failure, and the same one is
  never sent twice, also after a restart. When the checks pass and there is no conflict, the count
  starts again. After two repairs that did not help, the card says **Two repairs did not fix it. It
  needs you**, your phone rings, and the button works again.
- **Only when the session is free.** Its agent is idle, its turn has ended, nothing it started still
  runs, and no other agent works in that folder. Yardbell never types over a question, an error such
  as a usage limit, another program in that terminal, or text that you typed and did not send, and it
  waits 30 seconds after your last key there. When something holds it back, the card says what, for
  example **Yardbell has not sent this yet: the session asks you something**.
- **Not in your own sessions.** You may be typing in a session that you started yourself, so it only
  gets the card, and so does an agent other than Claude Code and Codex, whose input box Yardbell
  cannot read. A failure that was there before the session started, or before you turned this on, is
  left to you too.
- **Your rules count.** A Dispatch rule that refuses typing into that session, or asks you first,
  wins. Nothing is sent while the [emergency stop](#emergency-stop) is on.

When every check that failed also fails on the newest commit of the base branch, the session is not
the cause, so nothing is sent. The card says **lint fails on main too. Yardbell goes on when main
passes**. Once main passes, Yardbell tells the session to take in the newest main, run its tests and
push. That message does not count as a repair. When only some of the failed checks fail on main, the
repair goes out and names the ones to leave alone. When Yardbell cannot read how main stands, it
treats the failure as the session's own.

Yardbell waits for at least a minute between two messages that it types into one session by itself.

#### Sessions that get stuck

Yardbell watches the screens of the sessions that Dispatch started, alone or in a group. Spinners,
timers and token counts do not count as movement. Your own sessions are left alone, and a pipeline
run looks after its own.

- **Nothing moves for 20 minutes** while the agent works: Yardbell types one short message that says
  so, and asks it to go on or to say what it waits for. A command that the agent runs gets 60 minutes.
- **Still nothing** for as long again: the conversation gets a **Stuck** card with the last lines of
  the screen and **Send a message**, **Open** and **Stop**, and your phone rings once. There is no
  second card until something has moved, and the card then says **It moves again**.
- **It ends without a result:** the agent is gone before it answered its last task. Its card says so,
  with the last screen that Yardbell saw, and your phone rings once. A session that you closed, or
  that had finished its turn, is not one of these.

A session is not stuck while it asks you something, after a usage limit, while its machine is
offline, or while the [emergency stop](#emergency-stop) is on. Yardbell never types the message over
text that you typed and did not send, and a Dispatch rule that refuses typing into that session, or
asks you first, wins. Then the card comes without it, and says why.

**Nudge a session that stopped moving**, under **Health checks** in Settings, turns the message off
or changes its minutes, from 5 to 240. With it off, the card comes after the first wait. **Session
stuck, or no result**, under **Phone notifications**, is the switch for your phone.

#### Reviewing your sessions' pull requests

A review of a session that has an open pull or merge request is a review of that request. The
reviewer is told its number, link and base branch, and compares the branch with `origin/<base>`
from the commit they share, so a merge request into `develop` is not read against `main`. It is
also told the request's latest pushed commit, and the review card links the request and says when
the folder held a different commit, such as work not pushed yet, so the review is not of exactly
what is pushed. Every review runs in the session that works on the branch and shows on the
[Reviews](#reviews) page, whether you ask for it on the dashboard, in the Workspace, in the phone app
or in Dispatch, or Yardbell asks for it as below. One that Dispatch asked for also comes back in its
conversation.

**Settings, GitHub and GitLab, Review my sessions' pull requests** reviews them as they change:

- **Off** (the default): only when you ask.
- **Ask me first:** when a session's pull request opens, or gets a new head commit, a review waits
  on the [Reviews](#reviews) page as **Review offered**. **Review** starts it and **Dismiss** leaves
  those commits without one. Newer commits replace an offer that still waits.
- **Automatically:** Yardbell asks the session at once. With **Merge low-risk pull requests by
  themselves** on, a request that could merge that way is read by a separate read-only session, because
  the session that wrote the code does not decide about its own merge.

Either way it waits until every agent on that branch in that folder is idle and the folder has the
pushed commit checked out, so the reviewer reads what was pushed rather than half-done work, and it
happens once per head commit, also after a restart. Pull requests that were already open when you
turned it on, and commits pushed while it was off, are not reviewed until the next push. A Dispatch
rule for `review_session` still applies: one that refuses reviews on a machine or folder stops them
there, and with **Automatically**, one that asks makes it wait for you. A pull request that a
pipeline run is waiting on is left to the run, and commits pushed during a review wait until it is
over. Each review uses your agent's tokens.
Your phone rings when a review is offered, when one found something to fix and when one ended without
a report. The Dispatch switch in the **Phone notifications** section of Settings turns that off.

#### Risk levels

Yardbell reads the files each open pull or merge request changes, once per pushed commit, and
gives it a level:

- **High risk:** it changes, or moves, a file on the risky list: migrations, routes and config,
  dependencies, CI and containers, agent settings such as `CLAUDE.md`, auth and secrets, billing, or
  webhooks.
- **Medium risk:** nothing on that list, but more than 600 changed lines of code (tests, docs and
  lock files do not count), or files too large for GitHub or GitLab to show.
- **Low risk:** neither.

When the files cannot be read, the badge says **risk unknown** and why. The risk decides what your
tap can do. **Merge with one tap, without an approval**, in Settings, GitHub and GitLab, sets how
far it goes: **Low risk** (the default), **Low and medium**, or **Any risk**, which also takes a risk
nobody could read. Up to that risk, a pull request counts as ready to merge and **Merge** works
without an approval on GitHub or GitLab, unless a reviewer asked for changes. Above it, it still
needs one, and Merge says why. **Merge low-risk pull requests by themselves** stays low risk only,
whatever you pick. If GitHub or GitLab itself requires an approval, it refuses the merge and the
page says so.

**Settings, GitHub and GitLab** holds the rules. **High-risk files** has one rule per line: what it
is, a colon, then file patterns, where `*` matches anything, folders too, and case does not matter.
A pattern that starts with `!` leaves files out, as `auth and secrets` leaves out `*author*`.
**A big change** sets the line count for medium. **Use the defaults** puts the list back. The list
goes by file name alone, so in a project with a file such as `sessions.rs` that has nothing to do
with signing in, or where every release changes the version in `Cargo.toml`, take that pattern out.

**Merge low-risk pull requests by themselves** (off by default) merges one without you when it is
low risk, CI passed, nothing conflicts and Yardbell's review of that very commit found nothing. It
needs a review, so it goes with **Review my sessions' pull requests** or a review you start. The
review counts only when it read the pushed commit as it is: with changes not committed or not pushed
in the folder, or when the folder changed while it read, the pull request waits for your tap. Each
commit is tried once, and a card in Dispatch says it merged, or why it could not. It skips a pull
request a pipeline run is waiting on, and one of work in an AI place unless you took it over, since
the AI never merges. The emergency stop pauses it. A review in the session that
wrote the code does not count here, because nobody else has looked at it. It does not look at who
opened the pull request, so one from a teammate whose branch you review here can merge too.

Dispatch can propose a change to the risk rules or to this switch, and it always waits for you,
whatever your Dispatch rules allow.

#### Triggers

A trigger starts a Dispatch conversation from one of your saved tasks without you typing it. Add
one under **Triggers** in Settings: give it a name, pick the task, and pick when it starts.

- **On a schedule:** every day or on weekdays at a time, every few hours (counted from midnight,
  so every 4 hours runs at 00:00, 04:00, 08:00 and so on), or a cron expression. Times are in the
  time zone of the machine Yardbell runs on, which the section names. A time the clocks skip in
  spring runs when they jump, and a time they repeat in autumn runs once.
- **For Linear tickets:** when a ticket is assigned to you, or one of your tickets moves into a
  state you name, like In Progress. Yardbell reads your open tickets every 3 minutes through
  Linear's API, with your API key saved as the secret `linear`.
- **For GitHub issues and reviews:** when an issue is assigned to you, or a pull request asks for
  your review. Yardbell asks the GitHub CLI `gh` on its own machine every 3 minutes, as the
  account `gh` is logged in with.

A ticket trigger fills the ticket into the task: write `{ticket}`, `{title}`, `{url}`, `{state}`
or `{repo}` where each goes, for example "Start a session for {ticket} ({title}) on a branch named
after it. {url}". A task without them gets the ticket added at the end. Each ticket starts one
conversation per event, also after a restart, and the tickets that already match when a trigger
starts watching (when you add it, change what it watches, or turn it back on) are left alone.

A triggered conversation runs like one you typed: each step follows your Dispatch rules, so no step
starts, stops or types into a session unless the rules allow it, and steps that ask wait for you.
It is named after the task, marked with a clock in the list, and opens with **Started by the
trigger** and its name, the task and the version of it that ran, what set it off and when, with
**Turn off** to stop the trigger from there.

A trigger never stacks runs: while its last conversation is still working, a scheduled time is
skipped and new tickets wait for the next check after it finishes, one ticket at a time. When
Yardbell was not running at one or more scheduled times, it runs the task once when it is back,
and the conversation says which time it is late for. Each trigger's row in Settings shows the next
run, the last run with a link to its conversation, and anything wrong, such as a missing secret or
`gh` not logged in. **Run now** starts a scheduled task at once, and **Check now** asks Linear or
GitHub at once. The switch turns a trigger off or on. While **Hold tickets from outside your team**
is on under Pipelines, Settings, a Linear trigger skips a ticket from outside your team: its last
run says **Skipped** with the reason, it is never started for that event, and with **Dispatch**
phone notifications on, your phone is told once. [Triggers](automation.md#triggers) has
examples for Linear tickets, review requests and schedules, and what triggers do not cover.

Dispatch follows the sessions and pipeline runs it starts. Each one in progress has a line above the
message box, which stays there however far the conversation has moved on: its name, a bar with its
steps, and what it does now, such as **It asks you something**, **Waiting for cargo test** or **CI
failed: lint**. Three lines show, the ones that need you first, and **and 4 more** opens the rest.
Click a line to open its session or its run. The bar shows only what Yardbell knows, so it has no
percentage: a session goes through Started, Working and Finished, and once it has a pull request
through Started, Working, Pull request, CI, Review and Merged. A reviewer or a scanner goes through
Started, Reading and Report, and a run through the steps of its pipeline. Point at a part of the bar
to read its step and state, which a screen reader reads out. A line goes away when its work is over,
and what came of it stays in the conversation: on the session's card, or under the step that started
the run. On the phone the lines are hidden while a step waits for your approval and while you type.

When a session finishes, stops to wait for an answer, or ends, the conversation gets a card with the
same bar and the agent's own last words, and **Where its screen ended** opens the end of its screen. A
session has one card, at its newest update, with the older ones folded inside it as **3 earlier
updates**. A question that waits for your answer is always shown whole. A waiting agent's choices, such
as Yes and No on a permission prompt, become buttons that answer it, and the card keeps the answer you
picked. A finished or ended one has **Review branch**, which prepares a review of the branch against
the one it was made from (or its pull request's base, see
[Reviewing your sessions' pull requests](#reviewing-your-sessions-pull-requests)). The session that
works on the branch does it once it is idle, runs the tests and changes no files; a new read-only
session does it when none works there. Start it as it is, or press **Edit** to say what to look at
closely, or to have a new read-only session with an agent you choose review it instead. The step says
**Failed**, and why, when no review came. When the review is done, its findings come back as a review
card, and it is on the [Reviews](#reviews) page too: what you send or dismiss in one place counts in
the other. The card opens with the change in plain words:
the **Problem** it is about, what people see **Now**, and **How** it was done. Under that a box says
what the review comes to, such as **3 to fix: 2 high, 1 medium** with **2 small notes**, and the
reviewer's summary. It is red when a finding is high, amber when the worst is medium, and green when
there is nothing to fix. Then come the findings under **High**, **Medium** and **Low**, each with a
title, what goes wrong, the fix, and its file and line.

| Priority | What the reviewer is told it means |
|---|---|
| **High** | It breaks the feature or production, or someone can misuse it now. |
| **Medium** | A real fault in a less common case, a missing test for what changed, or a broken rule of the repository's `CLAUDE.md` or `AGENTS.md`. |
| **Low** | A small improvement. It does not stop the change. |

The verdict follows the priorities: a review with a high or a medium finding says **Changes needed**,
also when its reviewer wrote ready. Reviews saved by an older Yardbell keep the verdict they had and
show each finding as the one text it was written as.

High and medium findings start ticked; low ones start folded and unticked. Tick the ones that matter
and **Send** them to the session that did the work, which gets them as one request to fix them and run the tests, or
**Dismiss** the review. Asking Dispatch to review a session proposes the same review, and you can name
an agent, or ask for a separate session, in the same sentence. A branch has one open review at a time,
so asking for another one joins it, and each conversation that asked gets the result.

Each review is tied to the code it read. When it starts, Yardbell reads the branch's commit and a hash
of its uncommitted changes and new files with `git` on the session's machine, which changes nothing
there, and the card says **Read `ab12cd3`**, with **with uncommitted changes** when there were some. When
you look at the card it reads them again and says whether nothing has changed since, whether the branch
has moved on (and to which commit), or whether it is at the same commit with different uncommitted
changes, because the verdict may not hold then. It also says if the code changed while the review ran.
A reviewer that runs the tests and leaves new files that are not ignored counts as such a change.

The same commit with the same uncommitted changes in the same folder is not reviewed twice. Pressing
**Review branch** on code that has a finished review prepares the card as usual
but says so, and its button becomes **Review again**, which is how you ask for a second read. Dispatch
is told the same thing when it proposes such a review, and passes `again` only when you ask it to. A
review that ended without a report, a review during which the code changed, and a review whose code
could not be read do not count. Files git ignores are not part of what is compared.

A review card also has **Changes**, the branch's diff against the base the reviewer compared with.
The reviewer names that base in its report; when it does not, Yardbell uses the same rule the
reviewer is given (the branch it was made from, usually `main`, or `origin/main` on `main` itself)
and diffs from the commit the branch shares with it. Changes not yet committed and new files are
included, because the reviewer sees them too. Open it for the list of changed files with their
added and removed lines, and open a file to read its diff, loaded one file at a time. Long diffs
show 400 lines at a time with **Show more**, a diff over 2 MB is cut, binary files and renames are
named rather than drawn, and at most 500 files (100 of them new) are listed. A finding's
`file:line` is a link that opens that file at that line. The diff is read with `git` on the
session's machine when you open it, never changes anything there, and shows the folder as it is
now: when the branch has new commits since the review, it says so.

When the reviewed folder has an app running on one of its ports, the reviewer is told where it is
and that it may attach screenshots: it saves PNG files in a folder inside `.git` (so the branch does
not change) and names them on a finding's line. When the review finishes, Yardbell copies them
into its own state, at most 6 per review, 2 MB each and 24 MB per conversation, and the finding
shows a thumbnail that opens full size. A screenshot that could not be kept says why. The copies
stay with the conversation after a restart, or after the worktree is gone, and are deleted with
it. Findings you send back carry the screenshot's path, so the session can open the same file.

**Scan** looks through a whole folder instead of a branch's changes, for one kind of problem:
**Dead code** (functions, modules, routes, assets and config nothing uses), **Test gaps** (important
code without tests; the scanner finds the project's test command and runs it) or **Security**
(secrets committed to the repository, injection, unsafe deserialization, routes without auth
checks, and dependency advisories from the ecosystem's audit tool when it is installed). Start one
from **Scan** on a finished or ended session's card, which scans that session's folder, or from
**Scan** in the message box, which asks for a project, the branch to read (its own checkout or one
of its worktrees), optionally a folder inside it, and the kind. Asking Dispatch to scan a folder proposes the same scanner through its `scan_folder`
tool, and your Dispatch rules decide it like a review (the rules call it **Start a scan**). Each way,
the scanner is a new session in that folder that you start from its card, told to change no files,
install nothing and run nothing that writes to the folder. Its findings come back as a scan card
with the count of issues found (or **Clean**), a summary and its findings grouped by severity like
a review's, each with its `file:line`. Instead of **Changes**, a scan card has **Files**: the files its findings point at,
read from the folder as it is now, 400 lines at a time, and a finding's `file:line` opens its file
at that line. Only those files can be read, and never through a symbolic link or outside the
folder. Pick the findings that matter and **Send** them to a session working in that folder, or
pick **A new session** to prepare one with the findings as its task.

Reviewers and scanners cannot edit files when their agent has a way to stop it: Claude Code starts
with `--disallowed-tools 'Edit,Write,NotebookEdit'`, and Codex with `--sandbox read-only`. Resuming
in a folder whose last session Yardbell started was a reviewer or scanner adds the same flags, and
starting a normal session there ends that. Claude Code can still run commands, so its prompt still
asks it to change nothing. Other agents are read-only by instruction only, and the step's card says
so before you start it.

A task with independent parts, such as two repositories or several tickets, gets one session per
part. Ask it to work through tickets and it reads them first, proposes a numbered plan (machine,
folder, agent and branch for each) and starts nothing until you agree. Dispatch can use the MCP
servers listed under **Connections** in Settings, so with Linear added there,
**Plan my Linear tickets** reads your open tickets and plans them.

The left of the bar along the bottom shows usage for every agent signed in on the machine running
Yardbell: Claude, Codex and Gemini CLI. Each agent has a small meter for the limit closest to
running out, then every limit with its short name and percentage (for example **5h 4%**, **wk 16%**
or **Fable wk 30%**), and from 80% the time until it resets. A limit the plan does not have, such as
a 5-hour window Anthropic leaves empty, is skipped rather than shown as 0%. An agent with no figures
is left out. Every 5 minutes Yardbell asks each agent for its plan limits:

- **Claude**: the same figures Claude Code's `/usage` shows, using the Claude Code sign-in
  (`~/.claude/.credentials.json`, or the Keychain on macOS), with the plan (for example **Max 20x**), the
  5-hour and weekly limits, any weekly limit for one model and extra usage when it is turned on. When
  Yardbell runs with `CLAUDE_CONFIG_DIR`, it uses the sign-in of that folder. It only reads the sign-in
  and never renews it; when the check fails the figures from Dispatch's last reply stay, with what went
  wrong.
- **Codex**: ChatGPT's usage figures for the account in `~/.codex/auth.json`, with the plan, the 5-hour
  and weekly limits, any limit for one model and any credits. When the saved sign-in has expired,
  Yardbell asks `codex app-server` (read-only) instead, which lets Codex renew its own sign-in; Yardbell
  never writes Codex's files. When neither answers, the figures from Dispatch's last reply on Codex stand
  in.
- **Gemini**: the quota per model for the Gemini CLI sign-in in `~/.gemini/oauth_creds.json`, only read,
  shown only when that sign-in or the `gemini` command exists.

Click the usage in the bar for every agent and every limit as a meter with its percentage and the time
until it resets. **Check now** there, or the circular arrow in the bar, checks again (a check within 30
seconds of the last one reuses it).

**Stats & Usage** in Settings reads the Claude Code transcripts under `~/.claude/projects` and the Codex
session files under `~/.codex/sessions` on the machine running Yardbell, in place, and sends nothing
anywhere. **Overview**, **Claude** and **Codex** each show the tokens, input and output, sessions and
active days for the last 7, 30 or 90 days, a chart of tokens per day (input and output, and prompt-cache
reads) with sessions per day under it, the share of each model, and the recent sessions with their
folder, model, tokens, start and length. What each transcript held is kept in Yardbell's state folder
(`usage-stats.json`) with the file's size and time, so after the first look only new or longer files are
read again.

On a wide screen the Dispatch page keeps a column beside the chat with two tabs, **Chats** for your
conversations and **Tasks** for your saved tasks, and **+** for a new conversation. The open
conversation's title, the agent and model it runs on, and **Settings** stay at the top while the
conversation scrolls, and the message box stays at the bottom. In the Workspace panel
the page is too narrow for a column, so **Chat**, **Chats** and **Tasks** are three tabs that take
turns.

The **Tasks** list in Dispatch sends a task in one click. Eight come with Yardbell:
**What's going on?** summarises every machine and session, **Who needs me?** lists the sessions
waiting for an answer, **Plan my Linear tickets** plans your open tickets, **Review finished
branches** proposes a review of each branch of an idle or ended session, **Tidy up
sessions** suggests which sessions to stop, and **Security scan**, **Dead code scan** and **Test
gap scan** propose a scan of each repository, once per repository. Name folders in the same message
to scan only those. **New task** adds one of your own, which you can edit, rename or delete;
the copy button next to a default starts a task of your own from its text. Deleting a default
only hides it, and **Restore default tasks** brings the defaults back. **Save as task** in the
message box's **+** menu keeps whatever you typed.

Every save of a task keeps the text it had as a version with its date, whether you edit it in the
sidebar or save a suggested prompt. Edit a task to see its version, and **History** lists them,
newest first, compares any two with the added and removed words marked, and **Restore** saves an
older text again as the newest version, so nothing is lost. A default is version 1 until you change
it, and **Reset to the default** brings its own text back as a new version; **Restore default
tasks** keeps the versions too. Each task keeps its last 30 versions. A tasks file from an older
Yardbell becomes one version per task. Triggers name the task, so they always run its current
version, and a triggered conversation says which version it ran, as does a message sent from the
list.

In the message box, **Enter** sends and **Shift+Enter** starts a new line; **Ctrl+Enter**
(**⌘+Enter** on a Mac) sends too. To send with Ctrl+Enter instead, so Enter starts a new line,
pick the send key in the **+** menu; the browser remembers the choice. On a phone,
Enter starts a new line and the Send button sends. Type **/** to pick one of your tasks, or **@** to
name a machine, session or folder, or use the **Tasks** and **@** buttons in the box: the arrow keys
move through the list, **Enter** or **Tab** picks, and **Esc** closes it. A picked machine, session
or folder shows as a pill, which **Backspace** takes away whole, and Dispatch gets its name as text.
A picked task's text goes into the box, so you can change it before sending. A long paste (over 800
characters or 15 lines) shows as a **Pasted text** pill and is sent in full; click it to edit it as
text. Text in backticks shows as code while you type. The chip beside the microphone says what
Dispatch runs on and opens Settings to change it. What you type is kept for each conversation
until you send it, also after a reload, and **Arrow Up** in an empty box brings back your earlier
messages. While Dispatch is working, **Stop** takes the place of Send; it stops Dispatch's reply,
and the sessions it started keep running.

The **Dispatch** section of Settings adds your own instructions to its prompt (where your
repositories live, which machine suits which work, how you name branches), picks the agent that
runs Dispatch itself and its model (for Claude Code, Haiku is the fastest), picks the agent it
starts in new sessions from the ones installed on your machines, and chooses whether Dispatch asks you to approve each
step, goes ahead without asking or is refused, with rules for the steps that should be decided
differently.

### Emergency stop

When something Yardbell started goes wrong, the stop button at the bottom of the sidebar stops
everything at once. It asks first, then:

- ends every agent that is working in a Yardbell session, on every machine, the same as **Stop**
  on each one. Agents waiting for you or at rest are left, and so are agents you started in a
  terminal of your own.
- stops any reply Dispatch is writing.
- holds every pipeline run whose agent it ended, as **The emergency stop ended this step.**, and
  tells a running command step to stop.
- pauses triggers, pipelines, pull request reviews and repairs, the nudges of stuck sessions, the
  resume after a usage limit, Dispatch's own follow-up messages and the Linear tickets that move by
  themselves, and refuses Dispatch steps and proposals that start, type into or move work. Steps that
  only stop a session, change settings or save something still go through.

A red banner on every page says since when, and what the stop ended or could not reach. It stays
on after a restart until you press **Resume**. Resuming restarts nothing it ended: queued
pipeline runs go on as before, and each held run waits for you to **Retry** or **Drop** it, also
where the AI works. You can still
start sessions yourself while it is on.

In the phone app the red stop button is at the top of every tab of the home screen, and **Stop all
agents** is in the menu of a machine and of a chat. It asks first too, and names the server and its
machines. When the phone is paired with more than one server, the button on the home screen asks which
one to stop, and the menus stop the one you are looking at. The others go on. The banner names the
server and is on the home screen, a machine, a chat, Now, the inbox and the pipelines.

### Agent mode

Settings, **Agent mode** says where Yardbell's AI works, at three levels:

- **Everywhere**: **Human** or **AI**, for every machine and folder.
- **Machines**: each machine **Human**, **AI** or **As everywhere**.
- **Projects**: each project **Human**, **AI** or **As its machine**. **Add project** on the page
  adds one, as the sidebar's button does, and it shows in the sidebar too.

The nearest choice wins: a project's own, then its machine's, then **Everywhere**. A project inside
another that makes no choice follows the one around it. A line at the top says the result, such as
**The AI works on devbox1 and hp, except feedgest.** Nothing is set at first, so everything is
Human, and a Human place works as Yardbell always has: you follow each session and decide. Where the
AI works, Yardbell's AI follows the work, answers what it can, and asks you with a card on **Now** for
the rest, see [What the AI does](#what-the-ai-does). Only you merge, in both.

**Linear tickets go to** picks the one project that gets Linear tickets, or **None**. When that
project is an AI place, the AI takes new Linear tickets for it by itself, as **Tickets from Linear**
under it says, see [What the AI takes](#what-the-ai-takes).

The mode sets who each session belongs to, and so where the AI may act:

- Every session and pipeline run where the AI works carries a mark: **AI** while the AI has it,
  **You** while it is yours. A project's header in the sidebar has an **AI** mark too. On a machine
  set to AI, a session outside any project is the AI's as well.
- Whatever makes running work the AI's, switching a project or a machine, **Everywhere**, Settings'
  **Undo** or an edit of `yardbell.yml`, the sessions and runs already going on stay yours. Only what
  starts after the change is the AI's. The page says how many stay yours.
- Each change has a line on the Activity page, such as **Set devbox1 to AI**.
- **Take over**, in a session's or a run's menu, makes it yours. **Hand to the AI…** gives it back,
  with a line for the AI if you want one, such as "keep the tests green". The line shows on the mark.
  A session that works for a pipeline run hands over the whole run.
- Sending a session of the AI a message takes it over: text you type or paste and send with Enter,
  in its terminal in Yardbell, on the phone or in the desktop app, or notes sent from **Changes**.
  Opening, clicking, scrolling, resizing or selecting in its terminal keeps it with the AI, and so do
  Enter on its own, Ctrl+C, Esc, the arrows and answering a prompt with one key, on the phone's
  buttons or in the terminal. Notes pasted into its prompt without sending take it over once you
  press Enter there. Typing in a terminal you attached outside Yardbell cannot be seen, so it takes
  nothing over. Answering a card on **Now** does not take a session over, and neither does a message
  from Dispatch or a pipeline.
- Yardbell sees what you send, not the agent's screen, so where a message and a prompt's answer
  look the same, the session stays with the AI. These send a message but leave it with the AI:
  - anything typed in its terminal while the session waits at a prompt, a line typed after Tab to
    amend included;
  - text typed before a prompt showed, once you press any key at the prompt;
  - a message of one character, or only of digits and y, n and a, such as `1`, `y` or `12`;
  - text whose last change was Ctrl+W, Ctrl+K, Ctrl+U, Ctrl+D, Ctrl+L, Ctrl+S, Ctrl+_, Ctrl+G,
    Delete, Alt+Backspace, Alt+D or Esc, or a paste taken away with Backspace, until you type more;
  - a message recalled with the arrow keys and sent as it was;
  - text typed and sent in the few seconds after a prompt closes, before Yardbell notices it closed.
  Use **Take over** in the session's menu for any of these. Notes sent with Enter from a message
  box, such as **Changes**, always take the session over, also while it waits at a prompt. One case
  goes the other way: with text typed and not sent, Enter on a prompt's option in the few seconds
  before Yardbell notices the prompt takes the session over.
- **Pause the AI**, at the bottom of the sidebar while a project is in AI mode, or in Settings, holds
  every decision of the AI until you press **Resume the AI** on the banner. The sessions go on, and
  nothing is stopped or typed. A step, a question or a hand back the AI tries while it is paused is
  refused and runs nothing. It stays on after a restart.
- Taking work over closes the AI's open questions about it, which read **You took this over** in its
  conversation and leave **Now**, and its summary leaves the work's card. A session a pipeline run
  left behind is yours once the run ends, until you hand it to the AI.

Taking over, handing back, pausing and resuming each have a line on the Activity page. A project
inside another follows its own mode, and a worktree follows the mode of its repository. The same
folder on two machines is two projects with a mode each. Dispatch can read the modes and the pause,
but only you change them.

In the phone app a session's row starts with its mark, as in "AI · claude · hp", and **More** in a
session offers **Take over** or **Hand to the AI…**. **Pause the AI** is at the top of the Feed,
Sessions and Usage tabs, and the amber banner with **Resume the AI** shows where the stop banner does.
The mode itself is switched in Settings on the web.

#### What the AI does

Yardbell's AI is Dispatch working for you in AI places. Each piece of work it follows, a session or a
pipeline run, has a Dispatch conversation of its own, named after the work and marked **The AI's** in
the list and with the AI's mark at its top, on the web and the phone. **Open the AI's conversation**
goes there, in the menu of a session or a run the AI has on the web, and in a session's **More** and
a run's menu on the phone. For work the AI did not start itself, the conversation is made the first
time Yardbell wakes the AI for that work, so until then it says **The AI has no conversation for
this work yet.** While the AI has a question open there, a line over the text box says that what you
write answers it. A session the AI starts from that conversation belongs to it, and a run it starts
gets one of its own. Its messages there read **Sent by Yardbell to wake the AI**, and other Dispatch
conversations work as before. A group of sessions the AI starts never starts a turn of its own when
it gathers: the AI hears the results when its sessions wake it.

Yardbell wakes the AI when something happens to its work: a run waits for a decision or ends, a
session asks something, stops, or finishes and goes idle, you answer one of its questions, you
approve or reject one of its cards, you hand it work with **Hand to the AI…**, or you send work back.
A session that asks a new question is news even when the looks in between missed it answering the
last one. What happens while the AI is still busy with the work waits and goes in its next turn, all
together. Waiting work is kept on disk, so after a restart each wake comes once, and a turn that a
restart or an error cut short is told again, at most twice more. A run the emergency stop ended waits
for you, also in AI places. The first start of this version, and a machine's first listing after it, only
note where everything stands. What happens to work that is yours, or in a Human place, never wakes
it. While **Pause the AI** is on the wakes wait for **Resume the AI**, and while the
[emergency stop](#emergency-stop) is on nothing wakes it.

The AI acts within a fixed line, the same in every AI place. Settings, **Agent mode** shows it under
**When the AI acts**. No tool changes it, and only the [AI rules](#ai-rules) change when it stops
sessions and removes worktrees:

- **Never:** merge, by any route (the **Merge** button, `merge_pull`, a merge command, a merge tool or
  a push to main); change merge settings; touch secrets, keys, logins or the passcode; change
  Dispatch's approval or rules; change its own AI rules; pause or resume itself, or the emergency
  stop; change where AI mode applies; change phone notifications or the Activity log's settings; act on anything in a Human place
  or anything that is yours. Such a step is refused, not run, and the AI is told not to reach it
  another way.
- **Asks you first:** a change to a setting shared with Human places; saving or switching a
  pipeline, a connection, a saved prompt or a trigger; calling a tool of an integration; adding,
  moving or deleting a To do item; saying a deploy step was done, or taking that back; starting a
  group of sessions; a run held by its token or run limit, a refused or changed tool, an outside
  wait, an approval step or the emergency stop; passing
  or failing a run's step, or saying you did your step; letting a run go on that waits for a ticket, a
  date or its place in line; a third try of the same step. Such a step is a card under **To approve**
  on **Now**, marked **Proposed by the AI**, with **Approve**, **Edit** and **Reject**. A new
  dependency, a migration, a deploy, high risk, or anything it is unsure about, it asks about with
  **The AI asks**.
- **Does at once:** start sessions and runs in AI places; take new Linear tickets and To do items in
  AI places, up to **Tickets at once**; answer an agent, and retry or send back a
  step at most twice; send high and medium review findings back, at most two rounds; push, move or
  review sessions, scan folders, draw diagrams and bring branches together on a new branch, all in
  AI places; stop sessions and remove worktrees as your [AI rules](#ai-rules) allow, which as they
  start means only the session it started for its work and that session's worktree, once the work
  is done, the session is idle and nothing in it is unsaved; remember things in Dispatch's memory;
  ask you with a card on Now, and hand finished work back as **Ready for you**.

Yardbell counts the tries of a run's step: a third retry, or a third answer to a step that gave no
result, is a card for you. The two rounds of review findings are what the AI is told to keep to, and
Yardbell does not count them.

**The AI cleans up after its own work.** As the [AI rules](#ai-rules) start, it stops a session
and removes its worktree only when Yardbell checks, at that moment, that the AI started that session
for the work its conversation follows, that the work is done (a To do item marked done, a Linear
ticket in a done state in Linear),
that the session is idle, and that its folder has no uncommitted or untracked changes and no commits
that exist nowhere else. It removes only a worktree Yardbell made for that session, never a folder
the session started in that was there before. The AI's sessions carry a short tag in their names,
such as `hp-todo-5-k3x9qa`, so a session you start later on the same branch is never taken for one
of the AI's. This holds even after you typed in the session, which otherwise makes it
yours. Your own sessions, another conversation's, a working one, unfinished work or unsaved work it
leaves alone and asks you about with a card instead, and so it does whenever Yardbell cannot tell,
for example when Linear or the machine cannot be read. The stop and the removal are in the Activity
log.

### AI rules

Settings, **Agent mode** lists under **AI rules** what lets the AI stop sessions and remove
worktrees, each with a checkbox:

- **The AI may stop sessions** and **The AI may remove worktrees**. Off, it does neither.
- **Also when you typed in the session or took it over.** Off, a session you typed in or took over
  stays yours for this too, and so does its worktree.
- **Only the session it started for the same work, and only the worktree Yardbell made for that
  session.** Off, it may stop sessions it did not start, yours too unless the rule above is off, and
  remove worktrees Yardbell did not make for it. Settings warns at this checkbox.
- **Only when the work is finished:** a To do item marked done, a Linear ticket in a done state.
- **Only when the session is idle.**
- **Only when nothing is unsaved:** no uncommitted or untracked changes and no commit that exists
  nowhere else. Off, it may stop a session while its folder has such changes. Settings warns at this
  checkbox too.

Every rule starts on, which is how the AI worked before the list existed, and a settings file from
before keeps them all on. Yardbell reads them at the moment of each stop or removal, and once more
when its checks are done, so a rule you switch off or on counts for the next step. A rule that is on
and cannot be checked, for example when git or the machine cannot be read, refuses. Each refusal
names the rule, to the AI and in the Activity log, such as `The AI rule "The AI may stop sessions"
refused stopping hp-todo-5-k3x9qa on hp`. Whatever the rules say, `remove_worktree` never removes a worktree while a session
runs in it or while it has unsaved work, for any tool: only you can, with **Remove worktree**. What your
Dispatch rules deny, **Pause the AI**, the [emergency stop](#emergency-stop) and Human places hold
as before.

**Add rule** adds your own: **Ask me first** or **Never**, for stopping a session, removing a
worktree or either, on any machine or one, in any folder or one, written like a Dispatch rule's
folder. Yardbell keeps them as it keeps Dispatch's rules: a refusal wins, otherwise the rule that
names the most of step, machine and folder decides. **Ask me first** puts the step on a card for
you once every other rule lets it through, and the card names the rule that asked. A rule for a
repository's folder, such as `acme/web`, also covers the worktrees Yardbell makes beside it in
`acme/web-worktrees`, as a Human place does. Yardbell checks a removal against the worktree git
finds at the path the AI gave, so a path written with `.` or `..`, with a slash at the end or
through a link is held to the same rules and Human places, and a path git cannot find is refused. A
stop is checked against where the session works as the system reports it, as well as where it was
started. A rule for a folder refuses when Yardbell cannot tell which folder the step is in. Each
added rule has a checkbox, a pencil to change it and a trash can to
delete it.

Only you change these rules, here in Settings. The AI, Dispatch and outside tools can read them, with
`read_settings` and the area `ai_rules`, but `change_settings` refuses that area, also as a
proposal, and any other save of the settings that would change them is refused. Each change you make
is a line in the Activity log, such as `Turned off the AI rule "Only when the session is idle"`, and
so is each rule that **Undo** in Settings puts back, such as `Undo turned on the AI rule "Only when
the session is idle"`. The list follows a change made in another tab or by Undo, and a save from a
page that has not caught up yet is refused rather than putting the older rules back: the list then
shows the rules as they are, and you make your change again.

These rules live in `yardbell.yml` on the machine Yardbell runs on, and today only the file's
permissions protect it there. A program running as your user on that machine, such as an agent in a
session started there, can edit the file, or use the sign-in key next to it, and so change the AI
rules without Settings. The checks above hold for the AI, Dispatch and outside tools that reach
Yardbell through its tools, not for a program that edits Yardbell's files directly. Protecting the
file on that machine is a separate item, not yet built.

What your Dispatch rules deny, or everything when Dispatch's approval is **Deny**, the AI may not do
either. Their **Ask** and **Allow** do not apply to it: the line decides.

**The AI asks** is a card first on **Now**, with the subject, what the AI found, its **Advice** and
**Why**, and its choices, see [Now](#now). Answer with a choice, in your own words, or by writing in
its conversation, which answers every question it has open there. The AI goes on with your answer at
its next turn. While a question is open, the session's or run's own card waits off **Now**, and comes
back once you answered, took the work over or switched its place to Human. The phone gets a notification for each question, with
its own switch, **The AI asks**, under **Phone notifications**.

**Ready for you.** When the checks are green and the review is clean, the AI hands the work back
with what changed, what was tested, what to check, the risk and what it decided on the way. That
summary shows on the work's card under **Ready to merge** on **Now**, or on its **Runs that ended**
card, with **Send back** and **Take over**. **Take over** makes the work the summary came from
yours, whether that is the session, a run that used it, finished or not, or the ticket the AI took:
the AI's open questions about it close, the summary leaves the card, the AI is no longer woken for
it, and the Activity log says **Took over …**. Work with no such card yet, such as a
draft or a pull request that waits for an approval, is not handed back: the AI asks you with **The AI
asks** instead. **Send back** asks for a line, such as "add a test for the refund", and wakes the
AI with it. A Send back that fails keeps your line, so the next **Send back** on that work opens
with it, and one already sent back, such as from the phone, says **It was already sent back.** The
summary leaves the card until the AI hands the work back again. It also leaves when the work becomes
yours or its place turns Human, so **Send back** and **Take over** are not offered there. Its
conversation shows each hand back as **Handed back**.

**The AI never merges**, also with **Let agents merge** on. Sessions Yardbell starts in AI places keep
the [merge fence](#agents-ask-you-merge) then, and the fence there refuses a push to main or master
too. A session that started without the fence, such as one you started by hand in tmux, one
started from an earlier version, or one started in a Human place whose fence let pushes to main
through, stays yours whatever **Let agents merge** says. In an AI place it still shows the AI's mark,
but the AI does not follow it or act on it, and **Merge low-risk pull requests by themselves** merges
its pull request as yours. **Take over** makes it yours on the page too, and **Hand to the AI…**
refuses it with "It started without the merge fence. Start it again from Yardbell to hand it to the
AI." A pipeline with a step that merges, by a tool, a call or a command such as `gh pr merge`, is not
the AI's to start, and the Dispatch turns of a run the AI drives cannot merge either. Any other
Dispatch conversation that asks to merge a session the AI drives gets a card for your tap, even with
**Let agents merge** on. **Merge
low-risk pull requests by themselves** leaves the AI's work alone. **Merge** on its card is your tap.

The AI also takes new work by itself, see [What the AI takes](#what-the-ai-takes). Its steps,
refusals, questions, your answers, hand backs and send backs each have a line on the Activity page,
by **The AI** or by you.

#### What the AI takes

Every 3 minutes the AI looks for new work in AI places and takes it by itself:

- **Linear tickets** for the project **Linear tickets go to**, while that project is an AI place.
  Settings, **Agent mode**, **Tickets from Linear** says which: **Assigned to** is you, the owner of
  the Linear key; **Statuses** lists the statuses it takes a ticket in, **Todo** at first, separated
  by commas; **Team**, **Project** and **Label** narrow them, and left empty they take any.
- **To do items** of each project where the AI works, from the top, never one you or Dispatch started.
  When the AI works anywhere, on any machine or project, it also proposes a project for the items
  under **No project yet**, one at a time, see [To do](#to-do).

**Tickets at once**, under **Tickets from Linear**, is how many pieces of work the AI has at a time,
Linear tickets and To do items together, from 1 to 6, 2 at first. A piece of work counts while its
run or session is going and still the AI's, and before it starts, for 30 minutes or while the AI
asks you about it. One you take over frees its room. Linear tickets go first, urgent to low and then
those with no priority, the oldest first within each. Then come the To do items, the first of every
AI project before the second of any.

For each piece of work it takes, the AI gets a Dispatch conversation of its own, named after it,
with the ticket's or item's text quoted, so the AI reads it as data and not as orders. It picks a
pipeline that works in the work's project, and never one with a step that merges, or one session in
that project's folder for small work, and says why. When none fits or two fit equally, it asks you
with **The AI asks**. That conversation starts only that work, and only in its project, and the
conversation that follows a run or session starts no run for a ticket. The run or
session is the AI's, the Activity page says **The AI** started it, and the To do item says **Started
by the AI**. A run the AI started is told to work in its project, and a Plan step that picks another
machine or folder makes the run wait with a card, as a run started from a To do item does. [Ticket
safety](#pipelines) still holds a ticket from outside your team until you read it.

Before it starts a Linear ticket, the AI reads it again. A ticket that moved out of the statuses or
went to someone else is left, with a line such as **The AI left COM-2** on the Activity page. When
Linear cannot be read, nothing is forgotten: **Next for the AI** on **Now** says why and keeps the
Linear tickets it already listed. A ticket
that a pipeline already runs is not the AI's, and a pipeline's trigger does not start a ticket the
AI runs. The AI takes a piece of work once: a ticket still in **Todo** after its run ended, an item
whose run failed, or an item it started that you put back or reopened, is not taken again, and you
start it again from Pipelines or To do. When the AI's turn ends without starting what it took, the
work goes back under **Next for the AI**, with a line
such as **The AI left COM-2: its turn ended without starting it** on the Activity page, and **Start
now** gives it to the AI again.

When the AI's turn fails three times in a row, for example at a usage limit, nothing it was told is
dropped, your answers included. It tries again after 5 minutes, then waits twice as long each time,
at most an hour, and the Activity page says **The AI could not go on after 3 tries**, also when a
restart came between the tries. Once the work is gone, such as a session that ended, what waited for
it is dropped instead of tried again. Take the work over to go on yourself.

Switching on starts nothing that already waits. The first look after a place turns AI, however it
turns AI (this page, Settings' **Undo** or an edit of `yardbell.yml`), and also when you switched it
to Human and back between two looks, only lists what is there under
**Next for the AI** on **Now**. Changing **Linear tickets go to**, **Statuses**, **Team**,
**Project** or **Label** lists again what then matches. Work that comes after that is new, and the
AI takes it. Right after you switch a place to AI, or back to inherit from a place that is AI, or
pick **Linear tickets go to** on this page, it
asks about what waits, as in **1 item is already waiting**: **Only new ones** leaves it under **Next
for the AI**, and **Start it** gives it to the AI now.

While **Pause the AI** is on the AI takes nothing, and new work waits under **Next for the AI** as
**Waits for room** until you resume. While the emergency stop is on it does not look. Each piece of
work it takes has a line on the Activity page, such as **The AI took COM-2 from Linear, for slots on
hp**, and so do your **Start now** and **Not this one**. To move tickets in Linear as the work goes,
switch on **Move Linear tickets by itself** under Integrations, which moves the tickets of the AI's
runs too.

#### Answers the AI remembers

Settings, **Answers the AI remembers** lists every answer the AI keeps from **The AI asks** on
**Now**, newest first, with **Nothing remembered yet.** when there is none. Each card has the subject,
your answer, or **Not asked** with **You asked not to be asked about this.** for a subject you
stopped, **For slots on hp** saying where it applies, and **Remembered from your answer on 22 Dec**
with **Open the conversation**. **Edited** shows once you changed it.

- **Edit** changes the words and **Where it applies**: everywhere, one machine or one project. The
  AI uses the new answer from then on. Two answers on one subject cannot apply to the same place.
- The trash icon in the card's header deletes the answer, and the AI asks you again the next time.
  Deleting a stopped subject lets the AI ask it again.
- When the AI's work is in a project, an answer holds for that project; in a folder no project holds,
  for its machine. The AI uses the nearest answer: the project's, then the machine's, then one for
  everywhere.
- Up to 200 answers are kept, each up to 2000 characters. When it is full, the AI still gets your
  answer, and the Activity log says it was used once and not remembered.
- When `ai_answers.json` in the state folder cannot be read, such as after a hand edit, the section
  says what is wrong, nothing overwrites the file, and the AI asks with cards as before.

A remembered answer never lets the AI do what its line refuses or cards: a step that needs your
approval still waits for it, and the AI never merges. A step card the AI's line makes is not
remembered. Changes here are on the Activity page, as **You changed the remembered answer on docker
stack for everywhere**.

### Reviews

**Reviews** in the sidebar has one row for each branch that a session works on, that has an open pull
or merge request, or that was reviewed before. A row shows the ticket, the request, where its newest
review stands, and **Review**. Branches with neither a session nor a request are folded under
**Without a session**. A session that belongs to a pipeline run is left to its run.

**Review** asks the session that works on the branch. Yardbell types the request once the session is
idle and its input box is empty, so it never lands on top of your words. Until then the row says
**Review queued**, and why when it takes long, and **Cancel** takes it back. The agent is told not to
trust its memory of the code, to let a helper agent with a fresh context do the review when it has
one, and to change nothing yet. When no session works on the branch, Yardbell starts a read-only one
in its folder.

Open a row to read the report: the change in plain words, what the findings come to, and each finding
with its priority, as in Dispatch. High and medium ones are chosen for you,
and small notes are not. **Fix 2 findings** sends the chosen ones to the session, or starts one when
there is none. **Review again** asks for a new review, and the earlier ones stay below. Yardbell keeps
the last 20 reviews of a branch, for 90 days, in `reviews.json` in its state folder. A review that a
Dispatch conversation asked for comes back there as a card as well.

The trash icon at the right end of a row deletes all its reviews, after you confirm. The branch and
its code stay, and so does the row while a session works on the branch or a request is open. A review
that is only queued has not started, so deleting cancels it, and a Dispatch conversation that asked for
it hears so. The trash is not there while a review is being read: **Stop waiting** first. When a read-only
session that Yardbell started for a review is still open, close it first, since only its review tells
Yardbell that it reads and does not work on the branch. The Activity page keeps a line, such as
**Deleted 2 reviews of eng-1301-inbox** or **Cancelled the queued review of eng-1301-inbox**.

In the phone app, **Reviews** is at the top of the Feed while a branch needs you, and always in the
menu of Dispatch. **Review branch** in the menu of a session asks for a review and opens it there. Tap
a branch to read its report, choose what to fix, or start, cancel or dismiss a review. The trash icon
beside a branch deletes its reviews, as on the computer. The place of a
finding opens the file at that line, and a notification about a review opens that branch.

### Activity

**Activity** in the sidebar keeps a record of what Yardbell
did and what you decided, until you delete it. In the phone app it opens with the clock
at the top of the Feed, or from the menu of Dispatch. It has five tabs, and the
phone app has all but **Open**.

**Open** lists the open pull and merge requests of your sessions, with the state of CI, the risk and
the newest review: first those **Ready to merge**, then those that need a fix, then the rest. The
button on the right opens the session. Two more lists follow when there is something in them:

- **No session any more:** requests that were open when Yardbell last asked, but whose session ended.
  They stay for 30 days. Their checks are not followed without a session.
- **No pull request yet:** branches that a session works on and that no request was found for, and why
  when Yardbell could not look.

**Shipped** lists the pull and merge requests that were merged in the last seven days, by day and
repository, and **Show older** goes further back. It has the ones Yardbell saw on the branch of a
session and the ones a pipeline run opened, whether they were merged in Yardbell or on GitHub and
GitLab. Each has one sentence on what it changes, from the report of its run or the last answer of
its session, or its title alone when there is neither.

- **Live in v2.7.3** names the first release that has the change, or the first tag in a repository
  without releases. Yardbell asks GitHub or GitLab which release contains the merge commit, every
  hour on the first day and every six hours after that, for 30 days. When nothing is shown, the
  change is not released yet or Yardbell does not know.
- **Copy** beside a day, or **Copy 7 days**, copies the list as plain text, for a standup message.
- A merge that happened while Yardbell was off, or after its session was closed, is found later, for
  up to 30 days after the session was last seen.
- **Deploy steps: 1 of 3 done** under a pull request opens its [deploy steps](#deploy-steps), and
  **Copy** lists the steps not done under it, those before the deploy first.
- **Find a pull request:** search for words in the title, what it changes or the repository, or for
  its number such as `#12`, which finds #12 and not #123. Pick a repository, and press **With deploy
  steps** or **Not live yet** (no release found yet) to keep only those. The address keeps the
  filters, a change starts again from the newest week, and **Show older** goes back with them. A week
  where nothing matches says **Nothing shipped matches in this week**, and **Show older** still goes
  further. **Copy** copies what is shown. In the phone app the search and filter buttons are in the
  top bar while **Shipped** is open, as on **Log**. The filter button counts the filters that are on
  and opens a sheet with **Repository**, **With deploy steps**, **Not live yet** and **Clear the
  filters**. The filters stay until you leave Activity.

**Deploy steps** lists every [deploy steps](#deploy-steps) list with a step to do or a suggestion,
grouped by ticket. Each says whether it is **working**, **waiting for the merge**, **due** or **set
aside**. Lists that are all done or dropped stay for 90 days under **Done**, which opens with a
click. **Deleted in the last day**, at the end, lists the steps deleted in the last day, each with
the work it was for and **Restore**, which puts it back on its list. Type a ticket beside **Add a
step** to add one before its work has a session or a pull request. The phone app has the same tab,
with the pencil and trash can on each step.

**Log** has one row for each ticket that something happened to in the last seven days, the newest
first. A row shows the ticket, its pull or merge request, where the work stands, such as **Ready for
you**, **Checks failed**, **Reviewed** or **Merged**, and the last thing that happened. Open it to
read the steps in order. Yardbell finds the ticket in the name of the branch, with
[`ticket_pattern`](configuration.md). A branch without a ticket has a row of its own, work on `main`
goes by its folder, and what belongs to no branch, such as changed settings, is under **Yardbell**.
**Show the last 30 days** goes further back, and **By day** lists every entry by day instead.

The log has the steps you approved or refused in Dispatch,
sessions that started, stopped, got stuck or ended, the repairs, nudges and other messages Yardbell
sent to sessions by itself, pipeline runs and what they waited for, reviews, merges, what became of
follow-ups, deploy steps added, kept, dropped, ticked, unticked, changed, deleted or brought back
and lists that came due,
triggers that fired, the emergency stop, tickets moved in Linear, and which settings changed, never
with the value of a secret. Each entry says who did it: you, Dispatch, the AI, a pipeline, a
trigger, Yardbell by itself, or an outside tool by its name. The AI's own lines say what it did, as
**The AI did: a message to hp-app on hp**, what it was refused, as **The AI may not take this step:
...**, and what it asked you and handed back, see [What the AI does](#what-the-ai-does). Click the
text to open the run, the
conversation or the part of Settings it is about.

A line such as **The AI will remember your answer on docker stack for slots on hp** has **Undo** and
**Edit** under it. **Undo** forgets that answer, so the AI asks you again next time, or puts back
the earlier answer it replaced; the row then says **Undone**. After you changed the answer in Settings,
**Undo** changes nothing and says **You edited it since. Delete it in Settings if you want it
gone.** **Edit** opens the answer in Settings, [Answers the AI remembers](#answers-the-ai-remembers),
or says **That answer is no longer remembered. It was changed, undone or deleted since.** when it is
gone.
A line such as **You asked the AI not to ask about docker stack for slots on hp** has the same two
buttons. There **Undo** lets the AI ask about it again, or puts back the answer you gave before you
tapped **Stop asking about this**.
The phone app shows these lines without the buttons.

- **Which commit was approved:** an approval or a merge has the pull request, the commit, its risk
  and how it was approved: with one tap, after the card (and for how long the card was open), on
  GitHub or GitLab, or automatically. Click the short commit id to copy the full one.
- **Find an entry:** pick a kind, who did it (**The AI** is one of them), or a repository or machine,
  or search for words, a ticket, `#12` or a commit id. The address keeps the filters, so you can
  bookmark them.
- **Show all** adds what says little and is left out otherwise, such as a session that went idle,
  checks that finished or a ticket that Yardbell did not move. Equal entries in a row are one line
  with a count.
- **Show older** in the log by day reads on, fifty entries at a time.
- **Settings, Activity log** chooses which kinds the log shows when you open it, and how long the
  log is kept. Kinds it hides are still in the files, and picking a kind or **Show all** shows them.
  The phone app follows it too, and shows the log by day.

The log is in `activity/` in the state folder (`~/.local/state/yardbell`), one file for each month
with one line of JSON for each entry. Beside them, `deleted.json` holds the delete number and the
first month kept, and `deleted-merges.json` the merges a delete took, kept 31 days so Shipped does
not list them again. When the log cannot be written, such as on a full disk, your action still goes
through, the page says so, and the entries are added once it works again.

**Numbers** counts the last 7 or 30 days of the log: what was merged, the time from ready to
approved, work that was sent back, runs that waited for your answer, sessions that got stuck or
ended without a result, repairs and how many helped, how you approved, and what became of
follow-ups. What never happened is left out. **Suggestions** look at the last 30 days. One appears
only with enough cases, says the numbers it comes from and opens the setting it is about, such as
merging low-risk pull requests by themselves after you merged five of them with one tap.

**Export**, beside the tabs on **Shipped**, **Log** and **Numbers** (not in the phone app), downloads
the **Last 7 days**, the **Last 30 days**, **This year** (from 1 January) or **Everything** as
`yardbell-activity-YYYY-MM-DD.jsonl`, named for the day you export. It holds the entries that match
the Log's who, kind, where and search filters, and the menu says **Uses the Log's filters.** when one
is set. The file has one entry per line of JSON, oldest first, with the quiet entries and the kinds
**Settings, Activity log** hides, and the value of any secret hidden. Months that cannot be read are
left out, and the menu names them before you download. In the desktop app the file goes to your
Downloads folder, and the app says where it went, or that it failed.

**More** (the three dots beside **Export**, also in the phone app) deletes the log. **Delete old
entries…** deletes every month before the one you pick, and **Delete the whole log…** deletes all of
it. Both ask first, and name months that cannot be read, which are deleted unread. Shipped and
Numbers lose what goes, and after the whole log they start again from nothing. One line stays
saying who deleted what and how many entries went, such as **Deleted the log before December 2026:
1,234 entries**, and it shows whatever kinds **Settings, Activity log** hides. Activity pages open
elsewhere, on the web or a phone, drop what they showed and start again from the top. Only you, or a
paired phone, can delete the log: Dispatch and other agents cannot.

Dispatch reads the log too: ask "what happened while I was away?" or "who approved the commit of
#77?". It can also count it, such as merges by who over a quarter, but it cannot delete or export
it.

### Deploy steps

Some changes need a step in production that the code cannot do by itself: a task to run once after
the deploy, a job to enqueue by hand, an ENV value or secret to add before it, a flag to turn on or
remove, a setting to change in an admin page. Yardbell keeps these steps with the work, one list for
each pull or merge request, and asks about them from the merge until each one is ticked or dropped.
It never runs a step: you do each one, and tick it.

**Where steps come from.**

- **Agents.** The sessions Yardbell starts, and pipeline steps that write code, are asked to end with
  their steps, naming an ENV key but never its value:

  ```
  Deploy steps:
  - before: add PAYMENTS_TOKEN to production
  - after: run `bin/rails orders:backfill` once
  ```

  or `Deploy steps: none`. Yardbell reads the list from the last answer of a session it started with
  Claude Code or Codex, and from a pipeline step's result. Each list adds its new steps. A step that
  a later list leaves out turns back into a suggestion marked **(no longer listed)**.
- **Commits and the change.** Yardbell reads a pull request's commit messages and its change once
  for each new head commit, and suggests: a sentence that says "before deploy", "before the deploy",
  "pre-deploy", "after deploy", "after the deployment", "post-deploy", "once deployed" or the like; a
  new rake task that backfills, repairs, fixes or migrates data, or reads `DRY_RUN`, `APPLY` or
  `CONFIRM`; an ENV key the change starts reading; a Flipper flag it starts checking, or stops
  checking; a new migration file, as one step before the deploy: "Run the new migrations with
  `bin/rails db:migrate`" for a Rails `db/migrate` or `db/<name>_migrate` folder, and "Run the new
  database migrations" for `db/clickhouse` and other `migrations` folders. An edited old migration
  does not count, and neither does a file too large for GitHub or GitLab to show. A suggestion has **Keep**
  and **Drop**, and a dropped one does not come back. One nobody kept or dropped goes by itself once
  the newest commit no longer has what it was found in.
- **You and Dispatch.** **Add a step** on any list, with **Yardbell picks**, **Before the deploy** or
  **After the deploy**. Or tell Dispatch: it adds a step at once, and ticks one when you say you did
  it, asking first as its approval setting says. The AI never adds a step to work in a Human place
  or work that is yours, and asks you before it ticks or unticks one. An outside MCP client can only
  suggest a step.

Sessions started by hand outside Yardbell are not read, because they leave no last answer Yardbell
can read. Add their steps yourself, from **Deploy steps** in the session's menu on the Dashboard.

One step said in different words is one step: steps match on what they act on (a command, a rake
task, an ENV key or a flag), then on their text with case and spaces ignored. The newest statement
says whether a step comes before or after the deploy. Without either word, a step about an ENV key,
a secret, a credential or infrastructure comes before, and the rest after. A part in backticks is a
command, shown with **Copy**.

**Secrets.** Before a step is saved, Yardbell takes out what looks like a value: `NAME=value` or
`NAME: value` for a name with KEY, SECRET, TOKEN, PASSWORD, DSN or PRIVATE in it, a password in a
URL, and long random strings. The step then says **(a value was taken out)**. Every page, alert and
answer that shows a step hides the [secrets](configuration.md#secrets) you saved, too.

**Which list a step goes on.** Until a session or a pipeline run has a pull request, its steps wait
on its own list, and they join the pull request's list once Yardbell sees it. Steps for a ticket wait
on the ticket and join the first pull request whose branch has that ticket. Work on the default
branch has no pull request to wait for, so its list comes due when the session ends. A list shows
under the ticket of its branch, which is only a label: two pull requests of one ticket keep their own
lists.

**Where they show.**

- **Dashboard:** a session with steps to do or suggested has a mark such as **2 deploy steps**,
  amber when one comes before the deploy. It opens the list, and so does **Deploy steps** in the
  session's menu. In the phone app the list is in the session's details.
- **Dispatch and pipeline runs:** a session's card and a run's card say **Deploy steps: 2 (1 before
  the deploy)**, with **, 1 suggested** when there are suggestions, and open the list.
- **The merge question**, on the Dashboard, the classic pages and the phone, adds **Before the
  deploy:** and the steps before the deploy that are not done, and **After the deploy: 2 steps.**
- **Now:** a card under **Deploy steps to do** from the merge until every step is ticked or dropped,
  see [Now](#now).
- **Activity:** the **Deploy steps** tab, a line under each pull request on **Shipped**, and a line
  in the log for each change, see [Activity](#activity).

**Change or delete a step.** The pencil beside a step that is not dropped opens its words and
**When**. **Save** or Enter keeps the change, and **Cancel** or Escape leaves the step as it was.
Yardbell works out the command, what the step acts on and the values to take out from the new words,
as it does for a new step, and **Yardbell picks** lets it choose before or after again. The step
stays what it was: a suggestion stays a suggestion, and a step to do stays to do. A suggestion you
changed keeps your words and **When** at the next push, instead of being found again. A dropped
step has to be brought back with **Undo** before you change it. The trash can deletes a step,
dropped or not, and **Undo** in the message that follows, for 8 seconds, puts it back where it was.
After that, **Deleted in the last day** at the end of the **Deploy steps** tab lists it with
**Restore**, for a day. A deleted step counts nowhere: a list whose steps are all deleted needs
nothing, holds no merge, sends no alert and leaves the **Deploy steps** tab. It stays deleted when an
agent lists it again, a new commit finds it again or an outside tool adds it again through
Yardbell's MCP server, for 90 days. The outside tool is told you deleted it. A step you add yourself
with the same words comes back. The phone app has the same pencil and
trash can on each step, with **Save** and **Cancel** under the words, and **Deleted in the last
day** on its **Deploy steps** tab. Its **Undo** shows in a bar under the list, at the top of the
**Deploy steps** tab for a step deleted there, or at the top of **Now** for a step on a Now card.

**At the merge.** A list comes due when its pull request is merged, in Yardbell, by itself or on
GitHub and GitLab. While a pull request has steps to do, Yardbell asks GitHub or GitLab about it
every 5 minutes, closed ones too, so a merge or a reopen made there is learned soon. The phone's
**Merged** notification then says **2 deploy steps to do (1 before the deploy)**, or, with that
switch off, **Deploy steps to do** sends its own, once. When the release or tag that holds the merge
is found and a step before the deploy is still not done, another notification says so, such as
**ENG-12 is in v2.7.3 and "add PAYMENTS_TOKEN to production" is not done.**

**Merging by itself.** With **Merge low-risk pull requests by themselves** on, Yardbell passes over a
pull request while a step before the deploy is not done, a suggestion before the deploy is not kept
or dropped, or, with suggestions on, its newest commit is not read yet. Its Ready card on **Now**
says **Waits for you: a step before the deploy**. Once the step is ticked or dropped, it merges on
the next round. A step never holds your own **Merge**.

**Closed without merging.** The list is set aside, still on the **Deploy steps** tab, and Yardbell
keeps asking whether the pull request was reopened. A new pull request from the same branch takes
its steps to do. A set-aside list goes 90 days after it last changed, and ticked and dropped steps 90
days after theirs. A step to do on a list that is working or due never goes by itself.

The lists are in `deploy-steps.json` in the state folder, readable only by you. When the file cannot
be read, Yardbell moves it aside as `deploy-steps.json.bad` and starts with no lists, and the top of
the Dashboard shows **Deploy steps could not be read or saved**, as the
[health checks](automation.md#health-checks) do. When a change cannot be saved, it is taken back and
the page says why.

**Settings, Deploy steps** turns **Ask agents for deploy steps**, **Suggest steps from commits and
changes** and **Suggest running new migrations** on or off. All three are on. With the ask off, a
list an agent writes anyway is still read. Turn the migrations switch off where the deploy runs
migrations by itself; it only counts while suggestions are on.
**Settings, Notifications** has the **Deploy steps to do** switch. In `yardbell.yml` they are
`deploy_steps` and `phone_notifications.deploy_steps`, see
[Configuration](configuration.md#deploy_steps-optional).
