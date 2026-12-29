# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com)
and the project uses [Semantic Versioning](https://semver.org).

## [Unreleased]

## [0.11.129] - 2026-12-29

- **Dispatch can run on Gemini CLI and opencode too** (TODO-11). Settings, **Dispatch** offers the
  agents installed on the machine Yardbell runs on, says why one cannot be picked (missing, too old,
  or set up so that Yardbell's limits would not hold), and names the other installed agents Dispatch
  cannot run on. Each agent keeps a model of its own (`gemini_model`, `opencode_model`). Your own
  settings give them no other tools, and approvals and rules work as before. Claude Code and Codex
  settings and conversations are unchanged. [The docs](docs/usage.md#what-the-four-agents-keep-of-yours)
  and Settings now say what each agent still keeps of your own setup: Claude Code follows your Claude
  Code settings, so your hooks, plugins and allowed commands can still run, as before, and Codex can
  still read files, in a read-only sandbox, as before. An agent that
  was moved or removed since the last message is looked for again, and the message says so when it is
  gone. Before going back to an older version, set **Dispatch runs on** to Claude Code or Codex, since
  an older version cannot read the new names. It also leaves out conversations on Gemini CLI or
  opencode, whose files stay until you update again.
- **Dispatch can run on 33 more agents, and on your own** (TODO-11). **Dispatch runs on** is now a menu
  of the agents installed on the machine Yardbell runs on, on the web page, the older page and the
  phone. Besides the four confirmed ones, it offers agents such as Qwen Code, Copilot CLI and Cursor
  Agent, which Yardbell's authors only read about and never tested. Each is off until you turn it on,
  after a warning that it could act outside your approval rules, read your saved secrets and change
  Yardbell's settings. Only you can turn one on, and it answers only messages you send, never
  triggers, pipelines or AI mode. An agent you added yourself
  works once you give it an ACP start command in Settings, **Agents**. Installed agents Dispatch cannot
  run on are listed with the reason. An older version cannot read a config that names one of them.
- **An unexplained opencode error is shown as it is** (TODO-11), with a missing sign-in named only as a
  possible cause.
- **Stop ends all of Dispatch's agent.** An agent installed with npm runs behind a launcher, and Stop,
  the time limit and closing Yardbell ended only the launcher, so the agent could work on and act in
  Yardbell. Now every end of an answer also ends what the agent started, on every agent, commands in
  the background too. Work handed to a service that was already running, a program running as another
  user, and one that hides itself within half a second can still go on. An agent that uses
  tmux gets one of its own, so your sessions stay open when it ends. See
  [Agents Dispatch can run on](docs/usage.md#agents-dispatch-can-run-on).
- **Each Dispatch message has a token of its own** (TODO-11). One token used to serve every
  conversation until Yardbell restarted. Now it works for one conversation, from the machine Yardbell
  runs on, and only until the answer ends. Other MCP clients are not affected.
- **An agent that floods Dispatch is stopped** (TODO-11). A line of more than 64 MB ends the answer with
  a message, and a line that is not valid text is left out instead of ending the answer.

## [0.11.128] - 2026-12-26

- **Take over on a hand-back summary takes the work it came from.** On a **Ready to merge** card
  whose summary came from a pipeline run that already finished, **Take over** left that work with the
  AI, so the summary, its questions and **Send back** stayed. Now it takes the work the summary came
  from, and **Runs that ended** cards with a summary offer **Take over** too, on the web and the phone.
- **A deleted deploy step stays deleted when an outside tool adds it again.** An outside tool adding
  the same words through Yardbell's MCP server brought a deleted step back as a suggestion. Now it is
  refused and told you deleted it, as an agent listing it again is ignored. A step you add yourself
  still comes back.
- **Switching a place to AI asks only about what waits there.** The offer to start items already
  waiting listed every AI place, so items you kept waiting elsewhere were asked about again at each
  switch. Now it lists only the items in the place you switched: all of them for **Everywhere**, the
  machine's projects for a machine, and the project and the projects inside it for a project.

## [0.11.127] - 2026-12-25

- **AI rules in Settings** (TODO-7). Settings, **Agent mode** lists the rules for when the AI may
  stop sessions and remove worktrees, each with a checkbox: whether it may do either, also after you
  typed in the session, only its own session and the worktree Yardbell made for it, only when the
  work is finished, only when the session is idle, and only when nothing is unsaved. They all start
  on, as the AI worked until now, and an older settings file keeps them on. The two that can cost
  you work when off carry a warning. **Add rule** adds your own **Ask me first** or **Never** rule,
  for a step, a machine and a folder, with a checkbox, a pencil and a trash can. Yardbell reads the
  rules at the moment of each step and names the rule in a refusal. Only you change them: the AI,
  Dispatch and outside tools may read them, and every change from them is refused. Each change you
  make is in the Activity log, and so is each rule Undo puts back. A refusal by a rule names it in
  the Activity log too, and a card made by an **Ask me first** rule names the rule that asked. A
  rule for a repository's folder also covers its worktrees. A removal is checked against the
  worktree git finds, however the path is written, and a stop against where the session really
  works. Two open Settings tabs no longer undo each other's changes: the list follows changes made
  elsewhere, and a save from a page that missed one is refused. A program running as you on the
  server's own machine can still change the rules by editing `yardbell.yml`, as the usage guide
  says.

## [0.11.126] - 2026-12-25

- **Only a message you send takes a session from the AI.** Opening a session's terminal took it over
  at once, because the terminal answers the program's questions by itself, and a click or focus did
  too. Now a session of the AI becomes yours only when you send it text with Enter, from its terminal
  or a message box. Ctrl+C, Esc, the arrows, Enter on its own and a prompt answered with one key
  leave it with the AI, and still reach the session as before. Text left unsent in a session that
  ended does not count in a new one of the same name. Where a message and a prompt's answer look
  the same, as with text typed at a prompt, a lone digit or y, or text cut with Ctrl+W or cleared
  with Ctrl+L, the session stays with the AI; [Using Yardbell](docs/usage.md) lists these. Notes
  sent from a message box take it over, also at a prompt. The Activity line now reads "Took over …
  by sending it a message"; lines already in the log keep their words.
- **Change or delete a deploy step.** Each step has a pencil to change its words and when, and a
  trash can to delete it, with **Undo** right after. An edited suggestion stays a suggestion, and the
  log says what changed. The phone app has both too.
- **Filters on Shipped.** Search by words, a repository or a number such as `#12`, pick a
  repository, and keep only pull requests **With deploy steps** or **Not live yet**. **Show older**
  and **Copy** follow the filters, on the web and in the phone app.
- **Dispatch's memory holds 32 KB.** Its cap goes from 8 KB to 32 KB, four times as many entries,
  and **Memory** under Dispatch in Settings measures against the new cap. Every entry is still part
  of each Dispatch turn, so a fuller memory makes each turn read more.
- **The AI cleans up after its own work** (TODO-7). Once the work it follows is done, a To do item
  marked done or a Linear ticket in a done state, it may stop the session it started for that work
  and remove the session's worktree, even if you typed in the session. Yardbell checks at that
  moment that the session is idle and that nothing in it is uncommitted, untracked or only on that
  branch, and refuses otherwise, so the AI asks you with a card. It no longer stops any other
  session, also not your own, another conversation's or a working one of its own, and it removes no
  other worktree, also not one that was there before its session started. The AI's sessions carry a
  short tag in their names, such as `hp-todo-5-k3x9qa`, so a session you start later on the same
  branch is never taken for one of the AI's. Both steps are in the Activity log.
- **A worktree whose git cannot list its changes is not removed as clean.** When `git status` or
  `git log` fails in a worktree, Remove worktree says so instead of finding nothing to lose.
- **Smaller fixes.** A deleted deploy step stays deleted when an agent or a commit lists it again,
  and **Deleted in the last day** on the **Deploy steps** tab, on the web and the phone, has
  **Restore** after its **Undo** is gone. A commit suggestion you edited keeps your words at the next
  push. The AI's answer to a step that gave no result goes on a card after three tries, **Does at
  once** lists every step the AI takes by itself, and news about work that is yours or in a Human
  place no longer wakes it. A session started by hand in an AI place merges by itself again when it
  is low risk. **Next for the AI** keeps its Linear tickets while Linear cannot be read, and **Not
  this one** lasts while an item's project is Human. **Stop asking about this** says on the Activity
  page when it cannot be kept, a **Send back** that fails keeps your line, and a run the AI started
  says **by the AI** and has **Open the AI's conversation** on the phone too.

## [0.11.125] - 2026-12-24

- **New migrations are a deploy step.** A pull or merge request that adds a migration file gets a
  suggestion before the deploy: "Run the new migrations with `bin/rails db:migrate`" for Rails, or
  "Run the new database migrations" for `db/clickhouse` and other `migrations` folders. An edited old
  migration does not count. Like other steps before the deploy, merging by itself waits while it is
  suggested, or kept and not ticked. **Settings, Deploy steps** has **Suggest running new
  migrations**, on by default; turn it off for a project whose deploy runs migrations by itself. In
  `yardbell.yml` it is `deploy_steps.migrations`.
- **The AI keeps your answers when its turns fail.** After three failed turns in a row, for example at
  a usage limit, it keeps everything it was told and tries again after 5 minutes, then twice as long
  each time up to an hour, and the Activity page says it could not go on.
- **The AI follows work in AI places.** Each session or pipeline run where the AI works gets a Dispatch
  conversation of its own, marked **The AI's** on the web and the phone, and **Open the AI's
  conversation** in a session's or a run's menu goes there. Yardbell wakes the AI when the work
  waits, asks, stops, finishes or ends, when you answer it, approve or reject its card, hand it work
  or send work back. What happens while it is busy goes in its next turn, wakes are kept over a
  restart, a turn cut short is told again, and nothing wakes it while **Pause the AI** or the
  emergency stop is on. A run the emergency stop ended waits for you after **Resume**.
- **The AI takes new work in AI places.** Every 3 minutes it looks for new Linear tickets for the
  project **Linear tickets go to**, when that project is an AI place, and new To do items of the
  projects where it works, top first, never one you or Dispatch started. Linear tickets go first, by
  priority and then the oldest. For each it picks a pipeline or one session in that work's project
  and says why, or asks you. It starts only that work, only there, and never a pipeline with a step
  that merges. The run says the AI started it, its Plan step keeps to its project, and the To do item
  says **Started by the AI**. A ticket that moved out of its status or went to someone else before
  the start is left, with a line on the Activity page. Work whose turn ends without a start goes back
  under **Next for the AI**, and an item the AI started is not taken again after you put it back.
- **Tickets from Linear in Settings.** Settings, **Agent mode** has **Tickets from Linear** under
  **Linear tickets go to**: **Statuses** (**Todo** at first), **Team**, **Project** and **Label**,
  and **Tickets at once**, 1 to 6 pieces of work at a time, Linear tickets and To do items together,
  2 at first. **When the AI acts** lists taking new work under **Does at once**.
- **Switching on starts nothing that waited.** What already waits when a place turns AI, or when the
  statuses or filters change, is listed under **Next for the AI** on **Now**, on the web and the
  phone, with **Start now** and **Not this one**, and on the web ticks and **Start with these**. Right
  after you switch a place to AI on the Agent mode page, it asks whether to start what waits too.
  Work over **Tickets at once** waits there for room, and a Linear read error shows above the rows.
- **A place for To do items with no project yet.** When the AI works anywhere, on any machine or
  project, it proposes a project for one such item at a time with a card on **Now**. **Approve**
  moves it there and the AI takes it. **Reject** lets the AI ask about the next one, and so does a
  turn that proposes no project.
- **One ticket, one run.** A pipeline's trigger no longer starts a ticket that a run of another
  pipeline already has, and a trigger's list of waiting tickets leaves such tickets out.
- **The AI remembers your answers.** An answer on **The AI asks** is remembered at once for its
  subject and its place, a project or a machine, and the card says where before you tap. The next
  time, the AI uses it instead of asking and the Activity log names the answer it used. It asks
  again only when acting on the earlier answer would change what is built, and the card shows that
  answer and why. Two tickets that ask the same subject in one place share one card.
- **Stop asking about this.** The button on the AI's question card, on the web and the phone, tells
  the AI you will not answer that subject there. It goes on without it or hands the work back, and
  does not ask it again.
- **Answers the AI remembers in Settings.** Change an answer's words or where it applies, or delete
  it with the trash icon so the AI asks you again. On the Activity page, a remembered answer and a
  Stop asking about this have **Undo**, which puts back what was there before unless you edited it
  since, and **Edit**.
- **An older phone app says Started by you for an item the AI started.** It draws the item, and the
  words are right once the phone app updates.
- **The AI acts within a fixed line.** Some steps it never takes, some wait for your tap on **Now**
  on a step card marked **Proposed by the AI**, and the rest it takes at once. Settings, **Agent
  mode** lists all three under **When the AI acts**, and no setting or rule changes them. What your
  Dispatch rules deny, the AI may not do either. Work in a Human place, and work you took over or
  typed into, is out of its reach, also a session that outlives a run you took over. Taking work
  over closes the AI's open questions about it.
- **The AI never merges.** Not with the **Merge** button, `merge_pull`, a merge command, a merge tool
  or a push to main, and not with **Let agents merge** on: sessions Yardbell starts in AI places keep
  the merge fence, which refuses a push to main there too, and a session that started without it,
  or with a fence that let pushes to main through, stays yours whatever **Let agents merge** says. A
  Dispatch conversation that asks to merge a session the AI drives waits for your tap. The AI
  cannot start a pipeline that has a step that merges, by a tool or call named for a merge or a
  command such as `gh pr merge` or a push to main, a run it drives cannot merge from its own Dispatch
  turns, and **Merge low-risk pull requests by themselves** leaves its work for your tap.
- **The AI asks you on Now.** **The AI asks** is the first group on **Now** on the web and the phone,
  with what the AI found, its **Advice** and **Why**, its choices as buttons and a box for your own
  words. Writing in its conversation answers too, and the AI goes on with your answer. The phone
  rings for each question, with its own **The AI asks** switch under **Phone notifications**
  (`phone_notifications.ai_asks`). While the AI asks about a session or a run, that session's
  question, stop or stuck card and that run's card stay off **Now** and out of its count, so Now asks
  you once, and the pull request of such a session shows no card beside the question either. They
  come back when you answer, take the work over or switch its place to Human. A session with nothing
  of its own waiting keeps its pull request cards. A phone app from before these questions still
  shows the session's and the run's own cards.
- **Finished work comes back as Ready for you.** The AI's Ready card on **Now** says what changed,
  what was tested, what to check, the risk and what it decided on the way, with **Send back**, which
  wakes the AI with your line, and **Take over**. Work with no Ready card yet comes as a question
  instead. **Merge** stays your tap.
- **The Activity log names the AI.** What the AI did, what it was refused, its questions, your answers
  and what it handed back each have a line, and **Who** has **The AI**.
- **A busy machine no longer shows as offline with "ssh timeout".** The machine check looked for each
  known agent with its own `pgrep`, and for each agent's parent and terminal with its own `ps`, and
  each one reads every process on the machine. On a shared server with 1,500 processes that added up
  to about 9 seconds, near the check's 10 second limit. The check now lists the processes once, and
  takes under half a second there. When ssh connects but the check still runs out of time, the machine says
  "connected, but the check took too long".
- **Quick changes in Settings stay saved.** Two pull request changes made one right after the other
  both stay, even while the page is slow to read them back, and so does a change made just before
  saving the **GitHub** or **GitLab** dialog. Voice settings changed one after another are saved in
  the order you made them. Switching **Keep computer awake** from **While agents work** to **On**
  quickly no longer lets the next machine check release it, and the pipeline **Settings** opened
  right after a save show what was saved.
- **A click or tap during a refresh still lands.** The live ports and **Keep computer awake** buttons
  in the sidebar's foot, their popovers, and the session picker on the phone are no longer rebuilt
  on every refresh. A click pressed while one lands still works, and keyboard focus stays where it
  was, also after closing a popover with Escape.

## [0.11.124] - 2026-12-23

- **Edit a To do item on the phone.** Tap the title of an open or started item to change its words
  and its project, then **Save**. An item under **No longer a project** has **Move to…**, and
  **Put back** in the **Done** fold opens a done item again.
- **A queued review can be deleted.** The trash icon of a branch on the Reviews page, on the computer
  and the phone, now shows while its review only waits for the session to be idle. Deleting cancels
  that review, so it is never typed later, and the confirm says so. While a review is being read, the
  trash stays hidden.
- **The AI mark on a To do project says what the AI does.** Its tooltip says the AI takes new items
  from the top, never one you started.
- **The Now page stops showing the same card again and again.** A review card keeps one name for its
  branch, so **Not now** still holds when a merge request read fails or a machine reconnects. A
  merge request stays known through a failed read for up to 30 minutes, and while a machine is down.
  Sessions on one branch share one review card, the reader a review starts from the Reviews page gets
  no cards of its own, and **Open the review** puts the card away until a new review finishes. Review
  cards hidden before this update show once more.
- **Deploy steps.** Each pull or merge request keeps the steps production needs before or after its
  deploy, such as a task to run once or an ENV key to add, and Yardbell asks about them from the
  merge until each one is ticked or dropped. Agents that Yardbell starts end with their steps,
  Yardbell suggests more from the commits and the change, and you or Dispatch add your own. A merged
  pull request with steps to do gets a card on **Now** and a phone notification, the merge question
  names the steps before the deploy, and merging by itself waits for them. The **Deploy steps** tab
  on the Activity page shows every list by ticket. Values are taken out of a step before it is
  saved. Sessions started by hand outside Yardbell are not read. **Settings, Deploy steps** has
  **Ask agents for deploy steps** and **Suggest steps from commits and changes**, and **Settings,
  Notifications** has **Deploy steps to do**, all on; in `yardbell.yml` they are `deploy_steps` and
  `phone_notifications.deploy_steps`.

## [0.11.123] - 2026-12-23

- **A To do list for work you have not started yet.** **To do**, under **Now** in the sidebar and in
  each project's menu, groups items by project with an **AI** or **Human** mark, to add, edit, move,
  finish and delete. **Start** opens **New session** in its project with the item as its **Task**, or
  runs a pipeline on it on a `todo-` branch, and nothing about that run reaches Linear. Either way the
  work is yours even where the AI works. Dispatch can keep the list, waiting for your tap where the AI
  works. A follow-up kept for later can move into it, and the phone has a **To do** screen.

## [0.11.122] - 2026-12-23

- **Export the Activity log.** **Export** on the Activity page downloads the **Last 7 days**, the
  **Last 30 days**, **This year** or **Everything** as `yardbell-activity-YYYY-MM-DD.jsonl`, one
  entry per line, oldest first. It uses the Log's filters, always holds the quiet entries and the
  kinds Settings hides, and hides the value of any secret. Months that cannot be read are left out,
  and the menu names them.
- **Delete old months or the whole log.** **More** on the Activity page, on the web, in the desktop
  app and in the phone app, deletes every month before one you pick, or the whole log, after asking.
  Shipped and Numbers lose what goes, one line stays saying who deleted what, and pages that are open
  start again from the top. Only you or a paired phone can delete the log; Dispatch cannot.
- **Keep the log for a set time.** **Keep the log for**, a new row of **Settings, Activity log**,
  deletes months older than 12, 6 or 3 months by themselves, a whole month at a time, and says what
  the log holds. **Forever** is the default. Saving a shorter time asks first when months would go,
  and in `yardbell.yml` it is `activity_log.keep_months`.
- **Dispatch reads the whole log and counts it.** `read_activity` takes a `cursor` to read on over any
  range, names months that cannot be read, and stops at about 30 000 characters a call. Dispatch alone
  counts the log over any range with `count_activity` and reads the Numbers tab with `read_numbers`.
  It cannot delete or export the log, and sends you to the Activity page for that.
- **The desktop app saves the Activity log export.** The file goes to your Downloads folder, and the
  app says where it went, or that it failed.
- **A second Yardbell on a taken port leaves the state folder alone.** `yardbell serve` on a port that
  another Yardbell holds now stops before it touches the state folder, so it no longer writes the
  Activity log or runs its checks beside the Yardbell that serves it.

- **Switching on a ticket pipeline offers the tickets already waiting.** A pipeline starts only new
  tickets by itself, so one already in **Todo** when you switched it on was never fetched. Switching
  it on now lists them, with **Start them** and **Only new ones**, on the web, the classic page and the
  phone.
- **A machine Yardbell could not reach when it started keeps its running work yours.** If the AI is
  switched on for it before Yardbell reaches it, the sessions already running there stay yours once
  they show, as on a machine Yardbell was watching the whole time.

## [0.11.121] - 2026-12-22

- **Exporting a diagram works in the Linux desktop app.** **Export** on a diagram did nothing there,
  because the app blocked the link a diagram saves its file through. The file now goes to your
  Downloads folder, as it already did on the Mac.

## [0.11.120] - 2026-12-22

- **The AI can work everywhere, on a machine or in a project.** Settings, **Agent mode** says
  plainly what **Human** and **AI** do today, and that the AI does not act yet. **Everywhere**, each
  machine and each project choose **Human** or **AI**, and the nearest choice wins, so a whole machine
  can be the AI's with one project left to you. A line at the top says where the AI works. **Add
  project** is on the page now, and **Linear tickets go to** picks the one project that gets Linear
  tickets. Sessions already running stay yours however a change reaches them, Settings' **Undo**
  included, and each change has a line on the Activity page.
- **Delete a branch's reviews.** On the **Reviews** page and in the phone's **Reviews**, a trash icon at
  the end of each branch deletes all its reviews after you confirm, for a branch that is gone or a
  history you no longer need. The branch and its code stay. It is hidden while a review is queued or
  being read, and the Activity page keeps a line for it.

## [0.11.119] - 2026-12-22

- **Delete is an icon on the card.** On the **Proposals** page and in the phone's **Inbox**, Delete is the
  trash icon in the top corner of each proposal and follow-up card, in place of a separate **Delete** button.
- **Now tells you how a run ended.** A pipeline run that ended is a card at the end of **Now**, as
  **COM-12 Fix the login: done**, **...: failed at Review** or **...: dropped**, with the first lines
  of its report, its pull request and the tokens it used. It never counts as waiting, and it goes
  after 7 days, once its pull request is merged or closed, or with **Got it**, on the web and the
  phone alike. **Ended runs on Now** in the Pipelines page's **Settings** chooses runs with **Report
  to me** (the default), every run or none, and a pipeline can choose its own in its builder. Only
  you change it: Dispatch can read it but not change it. Runs that ended before this version get no
  card.

- **Now shows reviews from the Reviews page too.** A review with something to fix is a card on **Now**
  until you send its findings or dismiss them, and **Open the review** opens the **Reviews** page.
- **Reviews that Dispatch asks for run in the working session too.** Dispatch and **Review branch** on a
  session's card ask the session that works on the branch, once it is idle, and no longer open a
  second session beside it. You can still ask for a separate read-only session, or name its agent. The
  result comes back to the conversation and is on the **Reviews** page, and what you send or dismiss
  in one place counts in the other.
- **Reviews in the phone app.** **Review branch** asks the session that works on the branch, as on the
  computer, and no longer opens a Dispatch chat. A new **Reviews** screen lists each branch with its
  newest review, shows the report, and sends the findings you choose back to the session. The Feed says
  how many branches need you, and a notification about a review opens it.
- **Automatic reviews run in the working session too.** **Review my sessions' pull requests** asks the
  session that works on the branch, or offers the review on the **Reviews** page when it is set to ask
  you first. They no longer open a Dispatch conversation. A request that could merge by itself is still
  read by a separate read-only session.
- **Open pull requests in Activity.** **Activity** opens with the open pull and merge requests of your
  sessions, what is ready to merge first. It also shows requests whose session ended, and branches
  that have no request yet. **Shipped** is the tab beside it.
- **The log is grouped by ticket.** **Activity, Log** has one row for each ticket with where it stands
  and the last thing that happened, and opens to its steps in order. **By day** is the list as it was.
  **Settings, Activity log** chooses which kinds of entries show.
- **Reviews run in the session that works on the ticket, and have a page of their own.** **Reviews** in
  the sidebar lists each branch with its ticket, its pull or merge request and where its newest review
  stands. **Review** asks the branch's own session once it is idle, and starts a read-only session only
  when there is none. **Fix** sends the findings you choose back to it, and earlier reviews stay with
  the branch. **Review #12** on the dashboard and in the Workspace opens this page now, and not a
  Dispatch conversation.
- **Agents ask, you merge.** An agent in a session Yardbell starts is refused when it tries to merge. `gh pr merge`,
  `glab mr merge`, the API calls that merge and the merge tools of GitHub and GitLab MCP servers are
  refused in it, and the agent is told that you were asked. Now shows a card such as **hp-app asks to
  merge #12: Fix the redirect**, with the risk, the checks and the review, and **Merge** merges it with
  your tap. An idle session then hears that it was merged. Dispatch always asks before it merges.
  **Let agents merge** in Settings turns it off. It is a fence, not a wall: sessions already running,
  Codex on a Mac and a command written to get around it can pass, so the docs say how to give agents a
  login that cannot merge.
- **No pushes to main where you say so.** Under **No pushes to main in**, list the folders where an
  agent must push a branch and open a pull request. Other folders push as they always did.
- **A second tap merges what nobody approved.** **Merge** on a pull request that nobody approved, and
  whose risk is above what **Merge with one tap** allows, asks once more, such as **This is high risk: payments. Merge it anyway?**, on Now,
  the Dashboard, the classic pages and the phone. It never passes over failing checks, a conflict, a
  draft, changes requested or new commits.
- **Agent mode: Human or AI, for each project.** Settings, **Agent mode** sets each project to
  **Human**, as Yardbell always worked, or **AI**. In an AI project each session and pipeline run
  carries an **AI** or **You** mark. **Take over** makes one yours, typing into it in Yardbell does
  too, and **Hand to the AI…** gives it back with a line for the AI if you want. Sessions already
  running when a project turns AI stay yours. **Pause the AI** holds the AI until you resume, and the
  sessions go on. The AI does not decide anything yet: this sets who each session belongs to, on the
  web, the desktop tray and the phone.

## [0.11.118] - 2026-12-22

- **Follow-ups can be deleted.** **Delete** under a follow-up's card on the Proposals page and in the
  phone's Inbox deletes the ones you ticked, or every one on the card, and they do not come back, even
  when the agent lists them again. **Clear decided** clears decided follow-ups too, except those of
  work that is still going. The Activity log has each delete, and Numbers counts one that nobody had
  decided, or that was kept for later, as dropped.
- **A step with a long task starts.** A step's task quotes its ticket with its comments. Once that
  made the command that starts its session longer than tmux takes, about 16 KB, the step failed with
  "command too long". The task now reaches the machine in a file of its own, and the agent reads it
  from there as it starts. Every session started with a task gets the same fix.
- **A step that cannot start says so.** It used to wait as if its agent had gone quiet, and asked you
  to look at a terminal that never opened. Now the run says the step **could not start** and shows
  why.

## [0.11.117] - 2026-12-21

- **Merge with one tap goes as far as you say.** A new setting in Settings, GitHub and GitLab, **Merge
  with one tap, without an approval**, picks **Low risk** (as before), **Low and medium** or **Any
  risk**. Up to that risk, a pull or merge request with green checks, no conflict and nobody asking
  for changes is ready to merge: it shows on Now and the Dashboard, says so on the phone, and
  **Merge** works without an approval on GitHub or GitLab. When nobody approved it and it is not
  low risk, the question before merging names the risk and why. **Merge low-risk pull requests by
  themselves** still merges only low-risk ones, and an agent cannot change the new setting without
  you.

## [0.11.116] - 2026-12-21

- **One page shows everything that waits for you.** **Now** is the first page in the sidebar and the
  first row of the phone's Feed. A question from an agent, a step or a run to approve, a session that
  stopped or is stuck, a pull request that failed or is ready to merge, a proposal and an urgent
  follow-up are each a card on it, the most urgent first, and you answer on the card. **Not now** hides
  a card until something about it changes, in the browser and on the phone alike. The number beside
  **Now** is the only count in the sidebar, and the phone's Feed has no Pipelines row any more.
- **An answer that a pipeline run refused stays in its box.** The text was cleared even when Yardbell
  said no. Now it goes only once the run took it, and the same holds for a new token limit.
- **The review card says what matters first.** It opens with the change in plain words (the problem,
  what people see now, and how it was done), then a red, amber or green box with what the review comes
  to, such as **3 to fix: 2 high, 1 medium**. Each finding has a title, what goes wrong and the fix,
  in the browser and in the phone app. Scan cards show their findings the same way.
- **High, medium and low have a fixed meaning.** The reviewer is told what each one is, findings come
  worst first on the card and in the request to the session that fixes them, and a review with a high
  or a medium finding always says **Changes needed**. The mark beside a pull request, the progress bar,
  the **Ready to merge** notice and the Activity log name the priorities too, as in **review: 1 high,
  2 medium**. Reviews saved before this look as they did, with the new box on top.
- **The Dispatch page no longer goes blank when the connection breaks while it loads.** Half an answer
  passed for an empty one, and the page crashed on it. The web app now says that the connection broke
  and keeps what it had.
- **The Pipelines settings on the classic page show what you saved right away.** Opened again within a
  moment of saving, they showed the old values, and saving those undid the change.

## [0.11.115] - 2026-12-20

- **Claude's limits on a Mac come from the right account when `CLAUDE_CONFIG_DIR` is set.** Yardbell
  always read the Keychain entry of the default folder, so the usage card could show another account's
  limits. It now reads the entry that Claude Code keeps for that folder.

## [0.11.114] - 2026-12-20

- **Agents list work that they noticed but did not do, and you decide about it.** Pipeline steps and
  the sessions that Dispatch starts now end with their **Follow-ups**, on the run's card and on the
  session's card. Choose one or several: **Do it now** gives them to the same agent as part of this
  change, **Linear ticket** makes a ticket in the team of the work's own ticket, **Later** keeps them,
  and **Drop** takes them away, with **Undo**. What you did not decide when the work is over waits in
  a list on the **Proposals** page and in the phone's **Inbox**, and only urgent ones count on the
  badge. Only your click makes a ticket.
- **Linear tickets can move by themselves.** With **Move Linear tickets by itself** on, under
  Settings, Integrations, a ticket goes to In Progress when work on it starts, to Ready for Review
  when its pull request is ready, and to Ready for deploy when it is merged, for pipeline runs and
  for sessions. You can change each state or leave it empty. Tickets only move forward, never when
  they are done, and never after someone else moved them. It is off until you turn it on, because your
  team sees it.
- **Pipeline runs wait for something else and go on by themselves.** An agent that cannot go on can
  name tickets, pull requests or a date, and the run shows **Waits for COM-123** or **Goes on Thu 24
  Dec, 09:00**. Yardbell looks every five minutes, and the same step goes on in its session once the
  ticket is completed, the pull request is merged or the time has come. Such a wait sends no
  notification and uses none of the step's tries. When the agent needs you to do something outside of
  Yardbell, the run lists it with **I did it** and a note. **Go on now** ends any of these waits.
- **A ticket that is blocked in Linear waits in the queue** with **Blocked by COM-12 in Linear**, and
  its run starts once the blocker is completed or canceled. **Start it anyway** starts it now.
- **Queued runs have an order and say what they wait for.** Runs that have started go first, then new
  ones by their priority in Linear, then the oldest, and **Start next** moves one to the front. Each
  says in one sentence why it does not start, such as **3rd in line on hp: 2 of 2 places are in use**.
- **New runs wait while your plan is nearly full.** From 90% of the 5-hour or weekly limit of the plan
  its first agent uses, a new run waits for the reset, and runs that have started go on. The percent is
  in the Pipelines settings, and 0 turns it off. **Use another agent with room**, off by default, starts
  the run on another installed agent instead and says so on the run's page.
- **Failed checks and conflicts go to the session by themselves.** When a check fails or a conflict
  appears on the pull or merge request of a session that Dispatch started, Yardbell types the card's
  instruction into it, with the end of the failed log, at most twice in a row and only when the
  session is idle and nobody is typing there. The card says what was sent, and after two tries it
  says **It needs you** and your phone rings. When the same check fails on main too, nothing is sent
  until main passes, and then the session is told to take it in. A Dispatch rule about typing into
  the session still wins. **Send failed checks and conflicts to the session** under Pull and merge
  requests turns it off.
- **Yardbell notices a session that got stuck.** When nothing moves on the screen of a session that
  Dispatch started for 20 minutes while it works, it gets one short message to go on. If that does
  not help, you get a **Stuck** card with its last lines, **Send a message**, **Open** and **Stop**,
  and one notification. A session whose agent is gone before it answered says **It ended without a
  result**. The minutes, the message and the notification are in Settings, under Health checks and
  Phone notifications.
- **"Ready to merge" waits for the review.** When Yardbell reviews your sessions' pull requests by
  itself, the notification comes after the review of that commit and says what it found.
- **A session that did its task says Finished** instead of Idle when it has no pull request.
- **Smaller fixes around sessions:** text that Yardbell types into a session no longer holds control
  characters that a terminal would take as keys, the log of a failed GitLab job is read through
  `glab` too, a session started again under an old name is followed again, and the health check for a
  step with an unchanged screen is no longer fooled by a running timer.
- **An Activity page that keeps what happened, for good.** A permanent log of what Yardbell did and
  what you decided, by day, with filters and a search: merges, approvals, sessions, runs, repairs,
  reviews, follow-ups, triggers, changed settings and the emergency stop, each with who did it. An
  approval says which commit it was for, its risk and how it was given: with one tap, after the card
  and how long that was read, on GitHub or GitLab, or automatically. The files are in the state
  folder, one for each month, and nothing in Yardbell deletes them. The phone has it too, and you can
  ask Dispatch "what happened while I was away?".
- **What shipped, by day and repository.** The first tab of Activity lists the pull and merge
  requests that were merged, also the ones merged on GitHub or GitLab, with one sentence on what
  each changes and **Live in v2.7.3** once a release contains the merge commit. **Copy** gives a day
  or the last 7 days as plain text for a standup.
- **Numbers, with suggestions.** How many pull requests were merged, how long they waited for your
  approval, how often work was sent back, how you approved, and more, for the last 7 or 30 days. A
  suggestion appears only with enough cases, says which, and opens the setting it is about.
- **Yardbell hears it from the agent when its turn is over.** Claude Code and Codex now report their
  whole last answer themselves, in every session Yardbell starts, and Claude Code says which commands
  it left running. A pipeline step ends when its result is there, so an agent that waits for its own
  tests is no longer taken for finished, and one that stops without a result is asked only for the
  result instead of getting its task again. In a group, a child that waits for its tests keeps the
  group waiting, and a newer result replaces the older one on the **Results** card. Nothing is
  installed on your machines, and other agents are read from their screen as before.
- **A session that has only just started is not taken for a closed one.** Dispatch could look before
  the session showed up, call it ended, and never report it again, or close its group too early. It
  now gets two minutes to show up.
- **One card for your decision on a pipeline run.** A run that waits for your approval shows what you
  should check first, then what changes, what was tested, what is not done, and the pull request with
  its CI and risk, with **Approve**, **Reject** and **Drop** under it. Agents are asked for these
  points with every result. The card is on the web, the classic pages and the phone, and a finished
  run keeps it.
- **Run pages and logs say less, and the right part.** A step that passed is one line, and its log
  stays closed with a line like "Edited 3 files, ran 14 commands". A step that failed opens its log at
  the end, with the failed command open. Commands that worked, Yardbell's own prompts, the history and
  where a step ran are folded. The final report is at the top, and folded when the card already says it.
- **A run's page keeps its panel in a small window.** Below about 1,000 pixels the web app hid it, and
  with it the buttons for your answer.
- **A run held for a ticket from outside your team can be started from the phone.** It offered
  **Retry step** there, which could not work.
- **Addresses in reports and Dispatch answers are links** on the web and classic pages too.
- **Dispatch shows how far everything is.** Each session and pipeline run in progress has a line above
  the message box, with a bar of its steps and what it does now, such as **It asks you something** or
  **CI failed: lint**. Click a line to open the session or the run. It shows only what Yardbell
  knows, so there is no percentage. The web app, the classic page and the phone show the same.
- **One card for each session in Dispatch.** The newest update is the card, with the agent's own last
  words, and the earlier ones are folded inside it. A question that waits for you shows whole, with
  every choice, however long it is.
- **Groups show their progress.** A group's card has a bar with one part for each session, and a
  session that gave its result says **Done**, **Partly done** or **Failed**. The card says **Running**
  instead of Gathering.
- **Insights say what you asked and how it ended.** For a Claude Code session, **Insights** now lists
  your requests, newest first, ten at a time: the time, what you asked, the first line of the answer,
  and how long it took with the commands it ran and the files it changed. Click one for the whole
  answer, the files, the test runs and every step. The rows that only said Working, Idle or Waiting
  are gone, one line gives the totals, and everything else is folded under **Details**. The phone
  shows the same.
- **Insights look much further back.** They used to read only the end of a long session. Now they read
  up to 4 MB of your messages, the answers and the steps alone, with the messages you typed while the
  agent was working and those that start with pasted text. A very long session opens as fast as a
  short one, and Insights says so when its oldest requests are left out.
- **Dispatch's own runs no longer fill Insights.** They are not your sessions, so they no longer push
  yours out of the 100 that are kept.
- **Risk levels on pull requests.** An open pull or merge request shows low, medium or high risk
  from the files it changes, with the reason on hover. A low-risk one merges with one tap, without
  an approval on GitHub or GitLab. **Merge low-risk pull requests by themselves**, off by default,
  merges one when CI passed and Yardbell's review of that commit found nothing, and says so in
  Dispatch. The risky files are a list you edit in Settings, GitHub and GitLab, and Dispatch never
  changes it, or auto-merge, without your approval.
- **An emergency stop.** The stop button in the sidebar ends every agent working in a Yardbell
  session on every machine, stops Dispatch's reply, holds the pipeline runs it interrupted, and
  pauses triggers, pipelines, pull request reviews and Dispatch's steps until you press
  **Resume**. A banner on every page says it is on, and it survives a restart. On the phone, the stop
  button is at the top of the home screen and in the menu of a machine or a chat. It asks first, then
  says what it ended and what it could not reach.
- **Tickets from outside your team wait before an agent reads them.** A Linear ticket made by a
  bot, an integration, a guest or someone outside your team, or whose text one of them changed,
  holds its pipeline run with the reason, and **Start it anyway** or **Drop** decides. Comments
  from outside your team are left out of what agents read. A legacy Linear trigger skips such a
  ticket and says so. **Ticket safety** under Pipelines, Settings turns the hold off and limits
  your team to its email domains.
- **The desktop app no longer grows in memory with every tab you open.** The Workspace keeps
  only the terminal, Dispatch and browser tabs on screen and the 4 you used last loaded, in every
  layout. Any other tab loads again when you show it, and its terminal comes back with the
  session's screen. A Dispatch tab remembers its conversation, so it reopens the same one.
  When you leave the Workspace or a classic page for 5 minutes, its tabs are let go too.
- **Dispatch can use your integrations.** Ask about a ticket, an error or a page in any tool you
  connected, or have it post a comment there. It uses the sign-ins and secrets saved under Settings,
  Integrations, on Claude Code and Codex alike. Before, it only got each tool's address, so one that
  needs a browser sign-in never worked in Dispatch.
- **Changes in an integration follow your Dispatch rules.** Reading runs at once. Any other call is
  a **Call an MCP tool** card that shows what it sends, and your approval setting and the rule of
  that name decide it. A tool connected with a key used to skip both.
- **Dispatch's agent no longer gets integration secrets.** Yardbell makes the calls and takes saved
  secrets out of the answers. When it starts, it deletes the files that held them for Dispatch.
- **Dispatch names an integration that needs you to sign in**, lacks a secret or does not answer,
  and says where to fix it. A missing secret no longer stops every Dispatch message and trigger.
- **Pipeline conversations show what a connected tool was sent and what it answered.** The card
  used to show neither.
- **Dispatch on Claude Code waits up to five minutes for a step.** Claude Code gives up after one by
  default, so a slow **Start a session** could be reported as failed while the session started.
- **A sign-in renewed during a pipeline step stays out of the step's answer and errors.** Saved
  secrets already did, but a token that new was missed.
- **An expired sign-in that cannot renew itself says Sign in again** in Settings, not Signed in.
- **The usage bar and its panel keep the keyboard focus on the classic pages** when new figures
  arrive. It was lost every few seconds.
- **`read_settings` reads `connectors`**, an area it listed but refused.
- **The phone needs a new build for these cards.** An older one shows only `call_tool`, not what it
  would send, so update the app before you approve one there.

## [0.11.113] - 2026-12-19

- **The Mac app sees the sessions on its own machine again.** Opened from the Dock, Finder or at
  login, macOS gave it a search path without Homebrew, so it never found tmux there. New sessions
  started but could not be opened, Move to tmux seemed to do nothing, and running agents were
  listed as outside tmux. Docker's ports, `glab`, ffmpeg for dictation and MCP servers started
  with `npx` are found again too.
- **A security fix in the library Yardbell reads JSON with.** A specially made message could crash
  a program that reads it with the older version (RUSTSEC-2026-0650).

## [0.11.112] - 2026-11-28

- **A pipeline run on the phone loads only that run**, through a new `GET /api/runs/{id}`, instead
  of its pipeline's whole run list every few seconds.
- **Leaving Dispatch settings with unsaved instructions asks first** whether to discard them.
- **Files on the phone:** the hidden files setting no longer flickers on open, Refresh keeps
  closed folders up to date, and name search leaves hidden files out when they are hidden.
- **Long step transcripts scroll smoothly** in a pipeline run.
- **Smaller fixes on the phone:** a review card starts fresh when you move to another chat,
  Insights is off in the session menu when there is no session, a quick second tap on Show more
  no longer loads the same lines twice, rule edits say Rule saved, added or deleted, and server
  settings refresh when you come back to the screen.
- **The runs list refuses an unknown `state`** and names the valid ones.
- **The phone needs a 0.11.112 server.** Update Yardbell on your server before you update the
  phone.

## [0.11.111] - 2026-11-28

- **Changes and commit on the phone.** Open Changes from a session, a machine or a folder to see
  each changed file and its diff. Swipe to stage, unstage or discard, write or draft a commit
  message, and Commit, Commit and Push, Push, Pull or Fetch. When nothing is staged, the phone
  asks first and says every change will be committed. Git's own message shows in full when a
  push is refused.
- **Files on the phone.** Browse a folder, search file names or contents, and read a file with
  line numbers, or markdown as formatted text. The phone only reads files.
- **Reviews show their changes.** A Dispatch review card opens the branch's diff page by page,
  each finding opens its file at the line, scans list the files they read, and evidence images
  open full screen with zoom.
- **Pipelines on the phone.** See your pipelines with an On/Off switch, the runs waiting for you,
  and each run: answer a step, retry it, continue, raise the token limit, stop a session, drop or
  delete the run, read a step's transcript, and Run now. Home shows how many runs wait for you,
  and Dispatch chats started by a pipeline are marked. Building and editing pipelines stays on
  the computer.
- **Saved prompt history and Insights on the phone.** Compare a prompt's versions, restore one or
  reset a built-in prompt, open a session's Insights and ask for a better prompt, and start a
  review of a session's branch from its menu.
- **Server settings on the phone.** Under each paired server: Dispatch's agent, model, approval,
  rules, instructions and memory, the server's phone notification switches, and triggers with
  Run now. The phone reads the latest settings before each save, so a change made on the computer
  at the same time is kept.
- **Dictate into a terminal.** A mic next to Attach types your words into the session without
  pressing Enter.
- **Smaller fixes on the phone.** A long session name no longer pushes the pull request badge and
  ticket off the row, New session no longer flashes every agent before showing the installed
  ones, and the live input text lines up under its label.
- **The web Pipelines badge counts runs waiting for you.**
- **The phone needs a 0.11.111 server.** Update Yardbell on your server before you update the
  phone.

## [0.11.110] - 2026-11-27

- **Dispatch comes to the phone.** A new Dispatch tab lists your chats, with search and swipe to
  delete, and Home's Feed shows the chats that wait for you or are working.
  - Replies appear as Dispatch writes them, with formatting, code blocks and links. If you leave
    the app mid-reply, the chat catches up when you come back.
  - A step that waits for you rises over the message box, with Approve, Edit and Reject, and
    **Approve all** when there are several.
  - Session cards show the end of a session's screen and its numbered choices as buttons.
  - Attach photos and files, type **@** to name a machine, session or folder, and **/** to insert
    a saved prompt. The model and approval mode can be changed from the message box; they apply
    from the next message.
  - Dictate with the mic, and turn on **Speak replies** in the phone's Settings to hear new
    replies, errors and blocked sessions read aloud.
- **The Inbox is on the phone.** Proposals from your MCP clients wait there with Approve, Edit and
  Reject, and Home shows how many are waiting.
- **Saved prompts are on the phone.** Run, create, edit and delete them. Tapping one starts a new
  chat; on the web a saved prompt still runs in the chat you have open.
- **A phone notification when Dispatch needs you.** It comes once per chat until you open it, and
  a new switch under **Settings, Phone notifications** turns it off.
- **Home counts follow the server live.** Sessions, Dispatch steps and Inbox proposals update as
  they change.
- **The Proposals badge on the web is fixed.** It always showed 0.
- **The phone needs a 0.11.110 server.** Update Yardbell on your server before you update the
  phone.

## [0.11.109] - 2026-11-27

- **A new phone app.** The Android app is rebuilt as a native app with its own screens:
  - Home with Feed, Sessions and Usage tabs, your machines with their memory, CPU and disk, and a
    new session button.
  - A screen per machine with its sessions by project, search, and actions to open a pull request,
    copy a branch or stop a session.
  - A session screen with tabs for the machine's other sessions, a key row with Ctrl, Alt, arrows,
    paste and your own keys, quick replies, a live input field and photo or file attach.
  - Start a session from the phone: pick the machine, folder, branch and agent.
  - Sessions running outside tmux can be moved into tmux or stopped. Light and dark themes,
    background notifications, and a terminal that reconnects on its own.

  Install it over the old app as an update, then pair once more under **Settings, Connect a
  phone**. The phone needs Meshnet on to reach your server. The apk is for 64-bit phones, Android 8
  and later.
- **Paired phones are listed in Settings** with a Remove button. A removed phone is signed out and
  says so.
- Dispatch and the Inbox come to the phone in a later update.

## [0.11.108] - 2026-11-27

- **A terminal comes back on its own.** When the connection to a session dropped, the terminal said
  "session ended or machine unreachable" and stayed dead until the app was reloaded, even with the
  session still running. It now reconnects by itself while the session is listed, and shows a
  Reconnect button when the session has really ended.

## [0.11.107] - 2026-11-27

- **The Workspace's Files tree stays as you left it.** It reloaded every few seconds and folded every
  open folder. The commit message you were typing in Changes was wiped on the same beat, and a file
  search started again.

## [0.11.106] - 2026-11-25

- **The apps fit the window at any interface size.** At 125% the page ran past the bottom and right
  of the window and cut off the terminal. The apps now zoom the way a browser's own zoom does, and
  in a browser a terminal draws its text larger instead of being scaled, so it fills its pane and
  takes your typing.
- **Add a machine by its SSH alias.** Add machine can connect through a Host you already have in
  `~/.ssh/config`, such as a cloud dev box, using its user, key and port as they are. It lists your
  Hosts to pick from. A machine that ignores ping but answers on port 22 is accepted.
- **Test notifications work in the apps**, and the page's notifications are posted by the app.
- **New session shows that it is starting** and closes as soon as the session exists, instead of
  freezing until the machine was checked again.
- **A picked terminal theme reaches the edges**, with no white strip around the terminal.
- **The menu bar panel is tidier:** sessions grouped by machine, long names on one line. The
  apps' tab strip matches the Workspace tabs.
- **A new icon**, a yard of machines with one lit.
- The Dispatch menu fits on one line, and Connect a phone says what came back when no code arrives.

## [0.11.105] - 2026-11-25

- **A new interface for every page.** The Dashboard, Workspace, Pipelines, Diagrams, Dispatch and
  all of Settings are redrawn, and opening Yardbell now lands on the new app at `/ui/`. The old
  dashboard is still at `/classic` for now.
- **Settings, Agents lists every coding agent Yardbell can start**, 47 of them, with the open-source
  ones marked. Pick a machine to see which are installed there. **Install** runs the agent's own
  install command on that machine in a new terminal, so you can watch it and answer what it asks;
  agents with no single command link to their install guide.
- **Connect a tool is one catalog.** Search, browse by category or see what you already added, and
  each tool shows whether it needs adding, signing in or nothing. **Add by URL** takes any MCP
  server by its address or the command that starts it. GitLab asks for your host, so a self-hosted
  GitLab works, and Datadog asks for your site.
- **Connections with a token have a new editor**, with actions, login headers and choices, and
  **Test**, **Share** and **Paste a shared connection**. A token typed into a header still moves
  into secrets when you save.
- **Terminal themes**, copy on select and right-click paste, in Settings, Terminal.

## [0.11.104] - 2026-11-13

- **The sidebar is grouped by machine again, with your projects inside.** Each machine is a quiet
  header with its memory in use (amber when it runs short, **offline** when it is down) that folds
  open to the projects you added on it. A project lists only the branches and worktrees that have
  sessions, with their pull request, and the sessions under them; one with no sessions offers **No
  sessions, start one**. Every other session on the machine is under **Other** at the end, one line
  each with its folder, so a session started in `~/Desktop` no longer turns Desktop into a project.
  Folds are remembered per machine and per project.
- **Projects are only the ones you add.** The **+** at the top of the sidebar adds a project: pick
  the machine and browse to its folder, and it shows on every device. A project is one folder on one
  machine; sessions in it, below it or in its worktrees belong to it. Its **⋯** has **New session**,
  **Rename** and **Delete**, which takes it off the sidebar and leaves the folder alone. Projects
  are no longer found by the workspace scan or grouped across machines, and the hidden list is gone;
  projects you added before stay, with the names you gave them.
- **On the Dashboard, a machine header filters the page** to that machine, and **All machines** is
  back at the top of the sidebar. The machine chips and the project filter are gone.

## [0.11.103] - 2026-11-13

- **The Workspace's keyboard shortcuts open again.** Since 0.11.102 the shortcuts button opened an
  invisible dialog that left the page frozen until Esc, because the phone key bar's styles matched it.
- **A new sidebar: machines on top, projects below.** The Workspace and Dashboard sidebars start
  with a one-line strip of machine chips, each with a state dot and its memory in use, hollow while
  the machine is down. Tap a chip to show only that machine, tap it again for all of them; each page
  remembers its choice, and on the Dashboard the chips replace the All machines row. Right-click or
  press and hold a chip for **New session on this machine** and **Open on the Dashboard**.
- **Projects instead of machine folders.** Under **Projects**, the same repository on several
  machines (the same `origin`, or the same folder name without one) is one row with its session
  count and a dot for the session that most needs you. Open, it lists each branch or worktree with
  its machine and pull request, and the sessions under each with the agent, its state and an icon.
  A project's **⋯** has **New session**, **Rename**, **Remove** and **Show on Dashboard**, and a
  project with no sessions offers to start one. Folds are remembered per project.
- **Projects live on the server.** **Add a project** (the **+** beside Projects) saves to
  Yardbell's config, so every device shows the same list, and **Remove** finally works: it deletes
  a project you added and hides one the workspace scan finds, with **N hidden** at the end of the
  list to show it again. Names you give projects are kept there too. Projects a browser kept for
  itself move to the server the first time it opens Yardbell.

## [0.11.102] - 2026-11-12

- **A phone terminal that feels native.** The key bar under the terminal now has Esc, Tab, Shift-Tab,
  Ctrl, Alt, Shift, the arrows, `/`, `|`, `~`, `-`, Enter, Ctrl-C, Ctrl-D and Paste. Ctrl, Alt and
  Shift are sticky: one tap arms them for the next key, including keys typed on the phone's keyboard,
  and a double tap locks them until tapped again. Holding an arrow, Tab or Backspace repeats it, and
  the keys never close the keyboard. **⋯** opens More keys (Home, End, PgUp, PgDn, F1 to F12, Ctrl-Z,
  Ctrl-L, Ctrl-R and more), the text size, Select text and Copy text, and **Edit bar** shows, hides
  and reorders the bar's keys for that device. Pinch the terminal to change the text size; it settles
  on the nearest size when you let go and the device remembers it. Long-press to select a word, drag
  the handles, then Copy, Select all or Paste. Tap a web address to open it. While the keyboard is up
  the key bar and the prompt line stay just above it, and the session keeps its size instead of
  shrinking every time the keyboard opens.
- **Drive an agent from a phone.** The phone terminal has a row of agent keys above its key row
  that follows what the session's screen shows: Stop and Send now while Claude Code works; Yes,
  Always and No on a permission prompt; one button per choice on a numbered question; Mode, History
  and Clear line while it waits. Codex gets Stop, History and its own letters for Yes, Always and
  No. When the screen says nothing clear, or right after an answer, only Stop shows. Each button
  shows the keys it sends.
- **Message box on the phone terminal.** **Type** opens a box for a message of several lines, sent
  into the session with Enter. It has the dictation microphone, with Dispatch's voice settings, and
  attaches images, PDFs and text files: each is copied to the session's machine under
  `/tmp/yardbell-uploads/<session>/` and its path goes into the message, with the upload's progress
  shown on the file.
- **Session switcher on the phone Workspace.** A full-screen session's name at the top shows its
  state and opens a list of the running sessions; swipe it sideways for the next or previous one.

## [0.11.101] - 2026-11-12

- **No setup script card.** The Workspace sidebar no longer shows an "Add a setup script" card. Worktree
  setup is one setting for every workspace, and it stays in Settings, **Worktree setup**.
- **One page highlighted at a time.** With Dispatch open as a pane in the Workspace, its sidebar link shows
  a small dot (and says a click closes it) instead of the current page's highlight. Machine rows in the
  sidebar are plain until hovered or picked, so they no longer all look selected.
- **Pipeline history: restore without a new version, and delete old ones.** **Restore** now makes
  the version you pick the current one instead of saving a copy of it, so the list stays the same
  and a newer version can be restored again. Each version but the current one has a delete button,
  and **Clear history** keeps only the current version.
- **Dock tabs, panes and sessions by dragging.** In the Workspace, drag a tab along the tab row to
  reorder it, or onto an edge of a pane to move all its panes beside that pane; a tinted box shows
  where they will go. The middle of a pane swaps a one-pane tab into its place, or merges a tab of
  several. Hold a dragged tab over another tab to switch to it first. A pane dragged by its title
  bar docks the same way or becomes a tab of its own on the tab row, and a session dragged from the
  sidebar opens beside a pane, in its place or in a new tab, moving rather than opening twice when
  it is already in the tab. Esc cancels. Desktop only.
- **Add machine checks the short name again.** Its pattern was invalid in current browsers, which skipped
  the check and logged an error.

## [0.11.100] - 2026-11-12

- **The Files tree shows what changed.** In the Workspace's right panel, a changed file's name takes the colour
  of its change with **M**, **A**, **R** or **U** beside it, a folder holding changes gets a dot, and new files
  appear without a refresh. Untracked files are green, here and in the Changes tab.
- **Dictate from the keyboard on a Mac.** The shortcut is **⌘E** on a Mac, since macOS takes Control+Space
  for switching keyboard input sources, and stays **Ctrl+Shift+Space** elsewhere. **Shortcut** in Settings,
  Voice now sets your own for each device: click **Change** and press the keys. The microphone's hint and
  the Voice page name the shortcut in use.
- **Dictation modes work as named.** Hold now records for as long as the button or shortcut is held, and Toggle
  until it is pressed again; only Auto stops by itself after a few seconds of quiet. Dictation mode, language,
  vocabulary and Remove filler words save the moment they change, like the speech model buttons, instead of
  waiting for **Save** at the foot of the card.

## [0.11.0] - 2026-11-12

- **Review and commit changes from the Workspace.** The right panel has a third tab, **Changes**, with the
  folder's changed files under Staged, Changes and Untracked and a count on its icon. A file opens as a diff
  tab, unified or split, with colours, both line numbers and unchanged runs folded. Hover a line and click
  **+** to leave a note; **Send notes to agent** pastes the notes, each with its file, line and the quoted
  code, into the prompt of the session in that folder. The commit box at the foot drafts a message from the
  file names and commits with **Ctrl+Enter**. Nothing is pushed. Desktop only.
- **Dispatch has the same sidebar as every page.** Its conversations and tasks now sit in the sidebar under
  the pages, instead of in a panel of their own beside a folded rail. Folding the sidebar puts them back beside
  the chat. The sidebar's right edge drags it wider or narrower on every page, and the width carries across pages.
- **Usage for every agent on the machine.** Codex's plan limits now come from the machine running
  Yardbell, not only after a Dispatch reply on Codex, and Gemini CLI's quota shows when it is signed
  in, next to Claude's, each with its plan name. Every limit an agent reports is shown: weekly limits
  for one model, Claude's extra usage, Codex's credits, and the weekly limit alone when the 5-hour one
  is missing. An agent that is not set up is left out, and one that cannot be checked says why.
- **A Usage card in the sidebar.** Usage moved out of the status bar into a small card at the foot of
  the sidebar: one line per agent with its tightest limit (such as **wk 16%** or **Fable wk 30%**), a
  segmented meter and its reset. Clicking it opens a sheet beside the sidebar with every limit, credits
  and errors, and a **Machines** part with each machine's memory. A folded sidebar shows a ring in the
  rail, and a phone has **Usage** under **More**.
- **No more bottom bar.** Keep computer awake, live ports and the connection moved to the right of the
  sidebar's foot (to the bottom of the rail when it is folded, and to **More** on a phone), with a
  green or amber dot for the connection and a **Reconnecting to Yardbell…** banner after 3 seconds
  without one. Machine memory stays in the sidebar's machine list, and the usage card warns when a
  machine is down or short of memory.
- **Stats & Usage in Settings.** Tokens, sessions, active days, a daily chart, the share of each model
  and the recent sessions from the Claude Code and Codex transcripts on the machine, for 7, 30 or 90
  days, per agent or together. The usage sheet links to it. Transcripts are read in place and only
  changed ones are read again.

- **Set up dictation in one click.** Settings, Voice now opens with a **Set up dictation** card that recommends a
  Whisper model, downloads it from the official whisper.cpp repository with its progress shown, finds the installed
  whisper.cpp and turns voice input on. It says at once if whisper.cpp or ffmpeg is missing and how to get it. A
  **Speech model** list shows each model with its quality, size and **Download**, **Use** or **Delete**, and a broken
  download carries on where it stopped. The cloud API stays one row away.
- **Words appear while you talk.** Dictation sends each phrase to be transcribed as soon as you pause, so the text
  lands in the message box while you are still speaking. **✓** sends the last phrase, and **Esc** drops what has not
  landed yet and keeps what has.
- **More voice settings.** **Dictation language** (or Auto-detect), a **Vocabulary** of names the model should spell
  your way, **Remove filler words** for "um" and "uh", **Dictation mode** (Auto, Hold or Toggle) and a
  **Microphone** picker saved on each device.
- **Files and history beside the terminals.** A panel on the right of the Workspace, shown or hidden from the end
  of the tab row, browses the focused session's folder over ssh. Find files by name or by what they contain, and
  open one read-only in a tab with line numbers and colours. Its **History** tab lists past Claude Code sessions
  for the folder, or every folder on the machine, with their title, last reply and size, and **Resume** picks one
  up in a new session.
- **New session reads top to bottom.** **Project** and **Run on** sit side by side, the folder browser opens under
  Project, and a git folder offers **Create from** as tabs: **Current**, **Branch** or **Name** for a new branch. The
  agent comes next, **Continue the last conversation** moves under **Advanced**, and **Ctrl+Enter** (**⌘↵** on a Mac)
  starts the session.
- **Add a project from the sidebar.** The folder button beside **+** over the machines opens **Add a project**: pick
  the machine, browse to a folder, and it stays in the Workspace sidebar in this browser, selected, even with no
  session in it yet.
- **Keep the computer awake.** A cup in the status bar, and Settings, **Power**, hold the computer Yardbell runs on
  awake: **On**, **While agents work** (only while an agent on that computer is working) or **Off**. Yardbell uses
  `systemd-inhibit` on Linux and `caffeinate` on a Mac, lets go when it is turned off or Yardbell stops, and says so
  when neither is there.
- **Live ports in the status bar.** The plug and count open the ports Yardbell forwards, grouped by machine, each
  with its service and a link that opens it on this computer.
- **A reminder to add a setup script.** While no worktree setup command is configured, a small card at the foot of
  the Workspace sidebar links to Settings, **Worktree setup**. **×** hides it in this browser.
- **Pipeline settings look like Settings.** The Pipelines Settings view, the builder's side panel and Run now show
  headed cards of rows, with the label and its note on the left and the control on the right. Yes or no choices
  are switches, the pipeline's summary opens its trigger or first step in one click, and Delete step stays at the
  foot of the panel.
- **A richer message box in Dispatch.** Machines, sessions and folders picked with **@** show as pills that
  **Backspace** removes whole, a long paste folds into a **Pasted text** pill you can open again, and text in
  backticks shows as code as you type. Attached images show as thumbnails. **+** holds Attach files, Save as task
  and the send key, and the chip beside the microphone says what Dispatch runs on. Messages are sent as before.
- **Dictation shows what it hears.** A pill over the message box has a level meter, the time, **×** to discard and
  **✓** to finish. **Ctrl+Shift+Space** starts and stops dictation, or records while held, and a few seconds of quiet
  finish it. A failed transcription keeps the recording for **Retry**, and the words go in where the cursor was.

## [0.10.414] - 2026-11-10

- **See what each step did.** Click a step of any run, finished or not, for its outcome, times, rounds, machine,
  folder, session, report, details and your answer. A step whose session has gone shows the agent's saved Claude Code
  transcript as a read-only conversation, with tool calls and their results. A run lists its whole history, so a
  review sent back to its fix shows each round. Runs that finished earlier show this too.
- **Delete finished runs.** **Delete finished runs** clears a pipeline's done and dropped runs at once. A run still
  queued, running or waiting has to be dropped before it can be deleted, and a pipeline with such runs cannot be
  deleted. Deleting removes only the record, and the question names any worktree or open session that stays.
- Fixed: on a phone, a session with a pull request lost **Insights**, **Move** and **Stop** off the
  edge of its row. The buttons now wrap onto a second line.
- Fixed: a **Limit until** badge no longer runs under the buttons beside it on the dashboard, or
  squeezes the machine name on a Board card.

## [0.10.413] - 2026-11-09

- **Reviews know the pull request.** A review of a session with an open pull or merge request compares against that
  request's base branch, not "usually main", records which request and commit it covered, and its card links the
  request and says when the folder held a different commit than the one pushed.
- **Review pull request from the session.** **Review #12** on a dashboard row, and **Review pull request** in a
  Workspace pane's menu, start the reviewer in the Dispatch conversation that follows the session.
- **Reviews show on the session.** Beside the pull request badge on the dashboard, the Board and the Workspace, the
  newest review shows as waiting, reviewing, ready, a count of findings, or reviewed an older commit.
- **Review every push.** **Review my sessions' pull requests** under Settings, GitHub and GitLab (`review_sessions:
  ask` or `auto`) reviews a session's pull request when it opens or gets new commits, once per head commit, after the
  session is idle with that commit checked out. Dispatch rules for reviews still apply. Off by default.

## [0.10.412] - 2026-11-09

- **Merge from Yardbell.** A session whose pull or merge request is ready (approved, CI green, no conflicts) has a
  **Merge** button on its row and its Board card. It asks first, reads the pull request again, and merges only if it is
  still ready and nothing was pushed since the page showed it. **Merge with** in Settings, GitHub and GitLab picks a
  merge commit, squash or rebase. Dispatch can merge too, with a `merge_pull` step that asks unless a rule allows it.
- **Resume after a usage limit.** A Claude Code or Codex session stopped at a usage limit that names its reset time
  shows **Limit until** that time, in the machine's own time zone. When it passes, Dispatch posts a **Limit reset**
  card whose **Send to session** types `continue`, sent on its own where a rule allows typing into the session, and the
  phone notifies (**Usage limit reset** under Phone notifications).

## [0.10.411] - 2026-11-08

- **Merge conflicts.** A pull or merge request that can no longer merge into its base branch shows **conflicts** on its
  badge, gets a Dispatch card whose **Send to session** asks the agent to rebase, appears in Insights, and makes **Wait
  for CI and reviews** follow fail, once per commit.
- **Pull request notifications.** The phone and the desktop app say when a session's pull request fails CI, gets
  conflicts, is ready to merge, is merged or is closed without merging. Each has a switch under Phone notifications;
  the desktop tray has one **Pull requests** switch.
- **Board.** **Board**, beside **Machines** on the dashboard, puts every machine's sessions in lanes: Needs you,
  Working, In review, Ready to merge and Idle.
- **Stopped on an error.** An idle Claude Code or Codex session whose last turn ended on an API error, a usage limit or
  a dropped stream shows a red **Error** with the line, sits under Needs you, and is notified at once.

## [0.10.410] - 2026-11-05

- **The dictation model installs itself.** `voice.whisper_model` now takes a Whisper model name such as `small` (the
  default when empty) or `base.en`: the server downloads it once into `~/.local/share/yardbell/models` and keeps it
  there, across upgrades and worktree cleanups. A path to a ggml file of your own still works and is never downloaded.

## [0.10.409] - 2026-11-05

- **Dictation records on every engine.** The desktop app's web engine on Linux accepts a recording format and then
  refuses to record (clicking the microphone silently did nothing). Dictation now notices and records through Web
  Audio instead, sending plain WAV, so the microphone works in the Linux desktop app too.
- **The macOS app can actually use the microphone.** The app is signed with the hardened runtime, which refuses audio
  capture unless the signature carries the `audio-input` entitlement. The bundle now signs with it, so the system's
  one-time microphone prompt appears and dictation works.

## [0.10.408] - 2026-11-05

- **Dictation works in the apps.** The desktop and Android apps now open the microphone for Dispatch: they answer the
  page's permission request and load a remote server's pages through a local relay, which the engine treats as a
  secure page. Before, dictation in an app only worked against a server on the same machine; in a browser the
  `https://` or localhost rule still applies.

## [0.10.407] - 2026-11-05

- **Talk to Dispatch.** A microphone button in Dispatch's message box turns speech into text: tap to record, tap again
  or hold and release to stop, and what you said is typed into the box. Transcription runs on your machine with
  whisper.cpp, or through an OpenAI-compatible API whose key stays a `${secret:name}`. Set up under **Settings, Voice**,
  with a **Test** button that checks ffmpeg, the Whisper command and the model.
- **Dispatch can talk back.** A speaker toggle on the Dispatch page reads replies, errors and session changes aloud
  with the device's own voice, one thing at a time. Off by default, saved per device, and pressing it again mutes it
  at once.

## [0.10.406] - 2026-11-03

- **Workspace panes balance into a grid.** A tab lays its panes out evenly: four make two by two, not a stack of
  full-width rows, and the grid is rebuilt whenever a pane is added or removed. Drag a pane by its title bar onto
  another to swap their places, or pick **Swap with** from the pane's **⋯** menu. A tab's right-click menu now says
  **Move into** instead of two Split into entries. Hand-made splits keep their shape until the pane count changes.

## [0.10.405] - 2026-11-03

- **Opening a file in Dispatch no longer takes over the desktop app.** A sent image, PDF or text file now opens in a
  viewer over the conversation, which Close, Escape or a click outside it closes.

## [0.10.404] - 2026-11-02

- **Attach files to Dispatch.** Drop, paste or pick screenshots, PDFs and text files into a Dispatch message, and
  Dispatch reads them with the text. A message can be only files. Codex conversations take images and text files.

## [0.10.403] - 2026-11-01

- **Draw from a description.** **Draw architecture** can draw something not built yet, from what you type, saved in a
  folder you have or a new one. **Build from this** then works from it as with any diagram. Dispatch can propose this too.
- **Proposals** only shows in the menu while something waits there, which also makes room on a phone. The page stays
  linked from **Settings, Let agents use Yardbell**.

## [0.10.402] - 2026-11-01

- **Build from a diagram.** **Build from this** on a diagram, or **Run now** on a by-hand pipeline, starts a run that
  works from it, with its own copy of the diagram's source. The new template **Implement from a diagram** writes a task
  list and waits for your approval before changing any code. Steps can quote the diagram with `{diagram}`.
- **Dispatch and diagrams.** Dispatch can read diagrams, start a run on one, and propose drawing one, which your rules
  decide as the new action `draw_diagram`.

## [0.10.401] - 2026-11-01

- **Diagrams.** A new page draws an interactive map of a repository with
  [Archify](https://github.com/tt-a1i/archify). Install it per machine from the page or **Settings, Diagrams**, which
  downloads a fixed, checked version to Yardbell's own folder and needs Node 18 or later. **Draw architecture** starts a
  normal session, using that agent's tokens, and saves to `.archify` in the folder, kept out of git. A diagram opens inside
  Yardbell, locked down so it cannot reach your login, Yardbell's API or the network.

## [0.10.4] - 2026-11-01

- **Linear is one row.** An MCP server at `mcp.linear.app` now shares the **Linear** row under
  **Settings, Connections**, and **Edit** has a section for pipelines and one for agent sessions. Nothing
  saved changes.
- Fixed: a long Dispatch conversation with a change on a card could push the whole page up, leaving empty
  space under it and cutting off the sidebar.

## [0.10.3] - 2026-11-01

- Fixed: **New connection** collapsed to a thin strip in the desktop app, hiding the tools.

## [0.10.2] - 2026-11-01

- Insights: each stretch of the timeline now says what happened in it: what you said, what the agent
  did, what it said or asked you, with every step one click away. This replaces the **What it's working
  on** section.

## [0.10.1] - 2026-11-01

- **Results in a file.** A pipeline step's task now also asks the agent to save its result block to a
  file in the worktree's git folder, so a long result no longer has to fit on the screen. The screen
  and the transcript still work for an agent that does not write it. Claude Code is only asked when its
  command turns permissions off, and Codex when it has full access and is not read only, so neither
  stops at a new prompt. See `docs/automation.md`.
- **Health checks.** Plain checks now tell you when automation is quietly stuck: a run queued or waiting
  too long, a step near its limit whose screen has stopped changing, CI pending too long on a pull or merge
  request, a trigger that keeps failing or whose last start or scheduled read failed in the past day, and a
  machine that stays short of memory. They use no tokens, start nothing and change nothing. Current problems
  show on the dashboard, and each one notifies your phone once, and again only after it clears and comes back,
  also across a restart. **Settings, Health checks** has an on or off and a time for each.
- **Pipeline steps can wait while a machine is short of memory.** This is off unless you turn it on in the
  Pipelines settings and enter a limit. From that percent of memory in use, new agent steps on that machine
  are held until it has stayed under for two minutes, and at most one starts a minute on each machine.
  Running steps are never stopped. The run's page says it is held and why, and a run held for 30 minutes
  shows under **Waiting for me** with one phone notification while it stays queued.
- **Filter which tickets start a run.** A **New ticket** trigger can filter by label, team or project.
  Linear does the filtering itself, as do GitHub and GitLab for a label; for Trello, Jira and Asana,
  Yardbell filters what it reads, and the builder says which. **See what matches now** shows what a
  filter finds. The first check after a change only notes what matches, so old tickets never flood in.
  Saved pipelines and connections are unchanged, and a connection can add its own filters under **Choices**.
- **Reviews are tied to the code they read.** A review notes the branch's commit and a hash of its
  uncommitted changes when it starts. Its card shows the commit and says plainly when the branch has
  moved on or the uncommitted changes differ. Code that already has a finished review, or one still
  running, is not reviewed again unless you press **Review again** or ask Dispatch to. In a pipeline, a
  read-only step reached again on the code its last result was about no longer starts: the run waits and
  says the fix changed nothing, and **Run it again** or **Continue** decides.
- **Token limits for pipeline runs.** A run's page shows the tokens it has used, read from Claude Code's
  transcripts and Dispatch's own turns. With a limit, set per pipeline in the builder or as a default in
  Pipelines **Settings**, a run that passes it starts no new step that uses tokens and waits for you,
  showing what it used and the limit, with a phone notification. Pushes, ticket updates and connected tools
  still go through. Agents that cannot report tokens are named in the builder, in `yardbell doctor` and on
  the run, and a limited run asks before starting one. A session that runs `/clear` makes the figure "at
  least" and the run asks the same way. No limit means no change.
- **Run a command.** This pipeline step runs a saved shell command in the run's worktree, with no agent
  and no tokens. Exit 0 follows the pass line and anything else follows the fail line, so code rather
  than an agent's word decides. The end of its output is the step's report, so a Fix step can read it
  with `{report}`. A command an agent proposed runs only after you accept its exact text, and the
  Dispatch rule action `run_command` can refuse it by machine or folder. The step can never pass unless its
  command ran in that attempt. After a real failure only a person on the run's page can continue on pass,
  and the run records the override.
- **Wait for CI and reviews.** This new pipeline step goes after **Push and draft PR** and waits for the
  run's pull or merge request on GitHub or GitLab. It follows pass when CI is green, optionally with an
  approval, and fail when a check fails or a reviewer asks for changes. Its report holds the failed logs
  and open comments for a Fix step's `{report}`. The wait keeps no agent session or slot, has a time limit
  and survives a restart. It sends a failure only once, and stops for you when a check fails the same way
  on two commits or checks fail on four commits in a row. A check that was cancelled, went stale or waits for
  someone to act is not green and sends no Fix: the run waits for you, says what happened to it, and carries
  on by itself once it is run again or dealt with. While a run has this step, its pull or merge request posts no Dispatch cards.

## [0.10.0] - 2026-11-01

- **Sign in to tools.** **Settings, Connections** now connects a tool through its MCP server by signing
  in with your browser, with no token to create. **New connection** has **Sign in**, **MCP server** and
  **Token** tabs, and lists 23 common tools. Signing in to Trello, Jira and Sentry has been tried with real
  accounts; the list says the rest have not. Signing in from a phone works through a box to paste the
  address into.
- **Tickets from any connection.** **New ticket** starts a run from Linear or any connection, **Update the
  ticket** moves or comments wherever the ticket came from, and the template is now **Implement my
  tickets**. Linear is a row under **Connections**. Saved pipelines keep working.
- **Use a connected tool.** This pipeline step does one action in any connection with no agent. A step
  that changes something can be refused by a Dispatch rule, and a run waits if the server changed the
  tool.
- **One Connections page.** MCP servers, connectors, GitHub, GitLab and secrets are all on it, and the
  fields in its forms replace YAML. A token you paste is saved as a secret by itself. Removing a
  signed-in tool also removes its connection.
- **GitHub and GitLab connect your way.** GitHub through local `gh` or a token, GitLab through a token or
  local `glab`.
- **Connectors.** Any tool with a web API and a token can be set up with no new release, starting blank
  or from an example: Trello, GitHub Issues, GitLab Issues, Jira or Asana. A connector holds the tool's
  address, the secrets that log in, and its calls, with paging and field mapping. **Test** shows what it
  reads, **Share** and **Import** pass one on without its tokens, and `yardbell doctor` checks each one a
  pipeline uses. A schedule can read a connected tool too, and **Run now** takes item ids or links.
- **Webhook trigger.** Another system can start a run by calling an address with its own token. Yardbell
  listens on this machine and your mesh, so an outside service needs a tunnel you set up.
- **Dispatch can propose a connection** with `save_connector`. It always waits for you, arrives switched
  off, and cannot carry a token or turn on private addresses.
- **What it's working on.** Insights now opens with what a Claude Code session was asked, its latest
  instruction and message, its last few actions and the files it touched, read from its transcript with
  saved secrets removed. Other agents show the end of their terminal.

## [0.9.2] - 2026-10-30

- Fixed: a Claude Code step could finish with a good result and the run still said it ended without
  one, because only what fit on the terminal's screen was read. Results are now read from the
  transcript too, and a reviewer that goes quiet is asked to print its result rather than stopped and
  started again.
- Fixed: a long summary was cut at its first line, which could lose an agent's question.
- A run with no result no longer says it needs your answer, and says what you can do. A pipeline
  notification now carries a link to its run, though the Android app does not follow it yet: tapping
  a notification opens the app.

## [0.9.1] - 2026-10-30

- **Settings, GitHub and GitLab** replaces Pull requests. GitHub and GitLab each have their own
  switch and say what they need, each GitLab host shows whether its token works, and **Your folders**
  says which service each folder's `origin` uses, with a button to add a GitLab host it is missing.
- **Delete this run** now works on a run in any state: it stops the run, stops its sessions, and then
  removes its record. The worktree, branch and any pull request stay.
- The terminal on the run page is closed until you choose **Show terminal**, so the canvas has room.

## [0.9.0] - 2026-10-30

- **A pipeline run uses one agent session.** Its steps take turns in one session and one worktree,
  so a run holds far less memory. A review step gets its own read-only session, and a step on
  another machine or with another agent gets its own; each stops as soon as nothing needs it. When a
  run ends or is dropped, every session stops and the worktree stays.
- **Teardown command.** Worktree setup can now run a command when a run ends, such as
  `docker compose down`, so containers go too. It only runs in a worktree that run made, and is
  skipped while another session or run uses the folder. Whatever goes wrong, the run still ends and
  the run page says so.
- Pipeline sessions now have the run's id at the end of their names. A step saved as continuing a
  session on another machine now gets its own session there.
- **Stop session** on the run page makes the step wait for you instead of starting the agent again.
- Agents now copy a `step:` line into their result block, so a result is matched to the exact run
  of the step it answers.
- **Terminal on the run page.** The run's live terminal sits under its steps and follows the run you
  pick, with **Stop session**. A finished run can be deleted with **Delete this run**.
- **Pipeline notifications in Settings.** Phone notifications has switches for **Pipeline needs
  you**, **Pipeline finished** and **Proposals**.
- **Pull requests in Settings.** A new section switches badges and Dispatch cards on or off, sets how
  often they are checked, adds GitLab hosts with a token from your saved secrets, and shows whether
  `gh` and each token work. A session with no badge because of a problem now says **No PR info**, with
  the reason.
- **Tab bar on a phone.** The pages sit in a bar along the bottom of the screen, as in a phone's own
  apps, so the header no longer collides with the menu. It hides while the keyboard is open.
- Fixed: the run page could not scroll on a phone or tablet.
- Fixed: Delete on a pipeline did nothing in the desktop app, because the page used a dialog the
  app's webview does not have.

## [0.8.0] - 2026-10-30

- **Pipelines** carry tickets and merge requests through steps you define, and stop only when they
  need you. A pipeline has a trigger (by hand, a schedule, a Linear ticket, a GitHub review request,
  or a GitLab merge request that adds you as reviewer) and steps: agents with your instructions,
  Plan (Dispatch picks the machine, folder and branch), push and draft pull or merge request, move
  or comment in Linear, a report to you, and wait for me. Each step's pass, fail and needs-you lines
  go to another step, so a review can loop back to a fix. Two templates ship: **Implement my Linear
  tickets** and **Review my merge requests**. The new **Pipelines** page lists them with what waits
  for you and opens each one full screen on a canvas: build it from nothing or a template by
  dragging steps from a library and drawing lines between their pass, fail and needs-you dots,
  edit each step beside the canvas, follow every run on the same canvas with its reports, and look
  back through every saved version. Its settings write the new `pipelines` section of
  `yardbell.yml`. `yardbell doctor` checks what each pipeline
  that is on needs.
- **Dispatch can read all of Yardbell.** New read tools on Yardbell's MCP server, for Dispatch and
  any connected client, return each area of Settings (with what it may be set to), Dispatch
  conversations, saved tasks, pipelines and their runs, Insights, pull and merge requests with
  their CI, and usage. They change nothing, and no secret is ever shown: a setting that uses one
  shows its `${secret:NAME}` reference, any other credential shows `(hidden)`.
- **Dispatch can change Yardbell's settings, tasks and triggers.** Ask in plain words and Dispatch
  proposes a card: the settings area before and after as a word diff, a task's new text, or a
  trigger to run now. Settings' own checks run first, so a mistake goes back to Dispatch rather
  than to you. **Edit** changes the value on the card, **Open in Settings** goes to the section,
  and Settings' **Undo** reverses a saved change. Saved credentials stay saved: a `(hidden)` value
  sent back as it is keeps them, and none ever reaches a card or a conversation. Changes to
  Dispatch's own settings always wait for you; a rule can refuse them but never let them run
  alone. Dispatch rules can name the new steps `change_settings`, `save_task` and `run_trigger`.
- **Dispatch builds and runs pipelines.** Ask for a pipeline in plain words and Dispatch proposes it
  drawn small on a card, with the steps, lines and wording that changed. It always waits for you,
  and **Edit in the builder** opens it in the builder, where saving approves it. Dispatch can also
  switch a pipeline on or off, start runs on tickets or pull requests, and answer, retry, continue
  or drop a waiting run, each as a card your rules decide. The builder's **Ask Dispatch to change
  it** starts that conversation for you. A run's own Dispatch turn can never change settings,
  pipelines or runs, so a ticket's text cannot approve its own run.
- **Proposals inbox.** MCP clients other than Dispatch, such as Claude Code with Yardbell added,
  can now ask for the same changes. Each one is checked, then waits on the new **Proposals** page
  (in the sidebar, with a count) until you approve, edit or reject it; your phone says one waits.
  Your rules can refuse them, but never let them run alone. Delete a proposal, or clear the decided
  ones; they are kept in `proposals.json` in the state folder for 30 days after a decision.
- On a phone, Settings and Log out in the header show as their icons, to make room for Pipelines.

## [0.7.10] - 2026-10-29

- Dispatch's cards are shorter and easier to read. A review or scan groups its findings under
  **High**, **Medium** and **Low**, each leading with what is wrong and its `file:line` underneath;
  low findings start folded and unticked, and the button says **Send 4 findings** instead of the
  session's name. A session card shows the last four lines of its screen until you open the rest. A
  CI card folds each failed check to its name and the line that says what broke, with the log one
  click away, and the instruction **Send to session** types sits under **What it sends**. Cards name
  the folder instead of its whole path, which shows on hover.

## [0.7.9] - 2026-10-29

- **Insights** shows a session's pull request or merge request under its facts: the number and
  title as a link, the state the badge shows, and where CI and the review stand. Its timeline says
  what happened to it while the session ran: opened (or already open), marked ready for review,
  approved and by whom, changes asked for, comments (with file and line for a comment on the code),
  merged or closed, each linking to the pull request or the comment.
- GitLab merge requests get what GitHub pull requests get: a badge next to the branch on the
  dashboard and in the Workspace, such as `!12` with its pipeline and review state, and a card in
  Dispatch when the pipeline starts failing (with the failed jobs and the end of their logs) or a
  reviewer comments (with file and line for a comment on the code), with **Send to session**. List
  each GitLab host under `pull_requests.gitlab` with a `read_api` token saved as a secret; Yardbell
  tells GitHub from GitLab by the remote each branch pushes to, and asks GitLab's API from its own
  machine. `yardbell doctor` signs in to each GitLab host and names the account or the problem.

## [0.7.8] - 2026-10-29

- The Dispatch page is laid out like an app on a wide screen: a column beside the chat with
  **Chats** and **Tasks** tabs and **+** for a new conversation, and a header with the open
  conversation's title, the agent and model it runs on, and **Settings**. Only the conversation and
  the list scroll, each on its own, so the header and the message box stay in view. The eight
  default tasks no longer push the conversations aside, and the page no longer repeats the
  Dashboard link the sidebar has.
- The README and the guide show the new Dispatch page and the Workspace with its Dispatch tabs.

## [0.7.7] - 2026-10-29

- The Workspace sidebar matches the other pages: the same header with the collapse button beside
  the name, the theme button and the VPN line in its menu, and no second Dashboard button.
  Collapsed, it shows only icons, where its menu used to show cut-off words.
- Dispatch in the Workspace panel, and on a phone, shows **Chat**, **Chats** and **Tasks** as tabs
  instead of boxed lists stacked above the chat. The tabs stay at the top while a conversation
  scrolls, and say how many conversations and tasks there are.
- **Insights** opens in a larger dialog, up to 880px wide and 920px tall, that scrolls inside and
  fits small windows. Its facts (status, machine, folder, branch, agent) are labelled, **Time
  spent** shows Working, Waiting for you, Idle and Test results as tiles with units, each one's
  share of the time and a line on what it means, and the bar has its start and end times. The
  timeline is grouped under the day, so a session from an earlier day no longer crowds its times
  into the text. A session Yardbell has not recorded yet says so and when its timeline starts.
- Dispatch shows the agent and model it runs on, such as `Codex · gpt-6.1-sol`, beside its heading,
  for the open conversation or for new ones, and its intro and the note on a conversation that
  stays on its agent name the model too. The label leads to the setting.
- **Dispatch runs on** in Settings lists the agents with the names sessions show for them, marked
  when one is not found on the machine Yardbell runs on, with **Model** beside it for that agent.
  A Codex model that Codex does not list for your account gets a note. A new model applies from
  the next message, in open conversations too.
- A new guide, [Triggers, worktree setup and rules](docs/automation.md), explains when to use each,
  how they work together, and gives examples to copy: a trigger for Linear tickets, review requests
  and schedules, setup commands for Rails and Node apps, and Dispatch rule sets from careful to
  hands off.

## [0.7.6] - 2026-10-29

- Dispatch can run on Codex as well as Claude Code. **Dispatch runs on** in Settings, under
  Dispatch, picks one, with a **Codex model** field beside it that suggests the models Codex lists
  for your account. Your approval setting, rules and memory work the same on both, and the agent
  for new sessions is still its own setting. On Codex, Dispatch acts only through Yardbell's tools
  and your MCP servers from Settings, such as Linear: Codex's shell, browser and other tools are
  off, it runs read-only, so its file edits and sub-agents cannot write, and your
  `~/.codex/config.toml` is never read. It needs Codex 0.165.0 or newer and says so when it finds
  an older one, and a message fails with a clear error when Codex cannot reach Yardbell's tools,
  since Codex itself carries on without them.
- A conversation stays on the agent it started on, and says so when **Dispatch runs on** has
  changed since. Start a new conversation to switch. Conversations from before run on Claude Code.
- The usage card in the sidebar adds Codex's 5-hour and weekly limits, as Codex recorded them after
  Dispatch's last reply on it, or says they are not available.

## [0.7.5] - 2026-10-28

- Dispatch has a memory: short entries such as where your repositories live, how you name
  branches, your conventions and your corrections ("always use the shared docker stack on hp").
  It reads them at the start of every turn, in a section of its prompt apart from your own
  instructions, which still win. Dispatch proposes a change with its new `remember` tool, to add,
  replace or forget an entry with the reason, after you correct it or tell it something that
  lasts. Each change is a card with the change as a diff, which you approve, edit or reject, and
  nothing is saved before you decide, even when Dispatch goes ahead without asking. A rule for
  **Change Dispatch's memory** can allow or deny them.
- **Memory**, under Dispatch in Settings, lists the entries to add, edit or delete, shows how much
  of its 8 KB cap is used and keeps the history of changes with dates. A change that would go
  over the cap is refused with a note to forget or shorten an entry. The memory is
  `dispatch/memory.md` in the state folder, readable only by your account.
- Dispatch tasks keep their versions. Every save keeps the text before it with its date, and
  **History** in a task's editor lists the versions, compares any two word by word and restores
  one as a new version, so nothing is lost. A default task is version 1 until you change it and has
  **Reset to the default**. Each task keeps its last 30 versions, and a tasks file from an older
  Yardbell becomes one version per task. Triggers still name the task, so they run its current
  version, and a triggered conversation, like a message sent from the Tasks list, says which
  version ran.
- **Insights** on a session row, an ended session, a Workspace pane's new **⋯** menu and a Dispatch
  session card shows the session's timeline: when it started, how long it worked, waited for you
  and sat idle, and the tool calls and test runs its screen showed, with whether each test run
  passed. Yardbell records the changes from its usual checks, keeps them across restarts and
  needs no AI for it.
- **Suggest a better prompt** asks Dispatch, as a message you send, to read a session's task and
  scrollback and propose a clearer prompt for next time. Save the proposal as a new task, or as the
  next version of the task the session came from.
- **Scan** in the Dispatch message box picks a project and then the branch to scan, from its own
  checkout or one of its worktrees, instead of listing every folder.
- Quitting the desktop app stops the SSH tunnels its server opened. They used to keep running
  after the app quit and held their ports, so the next start could not forward that machine
  (the tunnel log showed "Address already in use"). Signing out no longer lets the next machine
  check start a tunnel again either.

## [0.7.4] - 2026-10-28

- A Mac with a container port bound to a loopback address it does not have, such as `127.0.1.3`,
  no longer stalls each check for 75 seconds per port and shows as down. Each port check now
  gives up after a second.
- Dispatch can start several sessions as one group, for example three approaches to the same bug
  or the same task in two repositories, with its new `start_group` tool. The group is one card with
  a row per child (its label, machine, folder, branch, agent and task) and **Approve all**, and
  each child can be rejected, edited or approved on its own. Your rules decide every child on its
  own: a refused child stays in the card with the rule that refused it while the others go on, and
  two children in the same checkout need their own branches.
- When every child is done, or after the group's time limit (60 minutes unless Dispatch sets
  another), Yardbell reads each child's result and posts one **Results** card with each child's
  status, summary, branch, **Open** and **Review branch**. A child's task asks it to end with a
  `YARDBELL RESULT` block; a child that wrote none shows the end of its screen, and one waiting for
  an answer shows as **Needs you** without holding up the results. Dispatch hears the results with
  your next message, or, when it said what it would do with them, in one turn Yardbell starts for
  it once they are in. Groups carry on after a restart.
- A repository can have a setup command, like `bin/setup`, `npm ci` or copying `.env` from the
  main checkout, that runs in each new worktree Yardbell creates before the agent starts. Set it
  per folder under **Worktree setup** in Settings, or `worktree_setup:` in `yardbell.yml`. Its
  output is saved in the worktree's git folder and shown from the session row, which says **Setup
  ran**, **Setup failed** or **Setup timed out**. A failed or timed-out setup is stopped with
  everything it started, and the agent starts anyway and is told. Only commands saved in Yardbell
  run, never a script found in the branch.
- **Remove worktree** on a session that ended in a worktree, and in the New session dialog's
  folders and branches, runs `git worktree remove` and prunes, and can delete the branch once it
  is merged. It shows the uncommitted changes and the commits no remote has before removing them,
  and asks you to confirm that loss. It never removes a main checkout.
- **Move** on a session moves its branch, uncommitted changes and task to another machine, the one
  with the most free memory by default, as a git bundle and a patch over ssh: nothing is committed
  or pushed. The same agent starts there with a note that it continued from the first machine, and
  Yardbell offers to stop the original.
- Dispatch has four new steps under your approval setting and rules: **Integrate branches** merges
  or rebases several branches onto a new branch one at a time and stops at the first conflict with
  its files, **Push a branch** scans what it would push for keys, tokens and your saved secrets
  first and never forces, **Remove a worktree** and **Move a session**. MCP clients get them as
  `integrate_branches`, `push_branch`, `remove_worktree` and `move_session`.

## [0.7.3] - 2026-10-28

- Triggers start a saved Dispatch task without you typing it: on a schedule (daily or on weekdays
  at a time, every few hours, or a cron expression, in the server's time zone), when a Linear
  ticket is assigned to you or moves into a state you pick, or when a GitHub issue is assigned to
  you or a pull request asks for your review. Linear is read with an API key saved as the secret
  `linear`, GitHub with `gh` on the server's machine, every 3 minutes. A ticket trigger fills the
  ticket into the task with `{ticket}`, `{title}`, `{url}`, `{state}` and `{repo}`, and starts once
  per ticket and event, also after a restart. Tickets that already match when a trigger starts
  watching are left alone.
- A triggered conversation follows your Dispatch rules like any other, and opens with **Started by
  the trigger** and its name, what set it off and when, with **Turn off**. A trigger never runs
  twice at once: a scheduled time is skipped while its last run still works. After Yardbell was
  not running, a missed schedule runs once, not once per missed time.
- Settings has a **Triggers** section to add, edit, turn off and delete triggers, with **Run now**
  or **Check now**, the next run, the last run and what went wrong. Triggers live under
  `triggers:` in `yardbell.yml` and are checked when it loads.
- Dispatch can scan a whole folder, or a folder inside one, for dead code, test gaps or security
  problems. **Scan** on a session card and **Scan** in the message box prepare a scanner, a new
  session in that folder told to change no files, and Dispatch can propose one with its new
  `scan_folder` tool, which your rules decide as **Start a scan**. The findings come back as a scan
  card with the number of issues found, and **Files** shows the files they point at, read-only and
  only those. **Send** types the picked findings into a session in that folder, or prepares a new
  session to fix them. Three new default tasks, **Security scan**, **Dead code scan** and **Test gap
  scan**, scan each repository once.
- Reviewers and scanners start unable to edit files: Claude Code without its file editing tools
  (`--disallowed-tools 'Edit,Write,NotebookEdit'`) and Codex in its read-only sandbox
  (`--sandbox read-only`), also when such a session is resumed. Other agents are read-only by
  instruction, and their card says so.

## [0.7.2] - 2026-10-28

- Dispatch review cards have **Changes**: the reviewed branch's diff against the base the reviewer
  used, with changes not yet committed. It lists each changed file with its added and removed
  lines, loads a file's diff when you open it, shows long diffs 400 lines at a time, and names
  binary files and renames. A finding's `file:line` opens the diff at that line. The diff is read
  with `git` on the session's machine and changes nothing there. The reviewer now also names its
  base in the report.
- A reviewer can attach screenshots to its findings when the reviewed app is running on one of its
  ports. It saves PNG files in a folder inside `.git` and names them in its report; Yardbell copies
  them into the conversation (up to 6 per review, 2 MB each, 24 MB per conversation), shows them
  as thumbnails that open full size, and passes their paths on when you send the findings back.
- Pull requests and CI: a session whose branch has a pull request on GitHub shows it on the
  dashboard and in the Workspace sidebar, with its number and the most urgent of CI failing,
  changes requested, CI running, approved, CI passing, merged or closed. Yardbell asks the GitHub
  CLI `gh` on the session's machine, at most every two minutes per branch and apart from the
  machine check. A machine without `gh`, or with `gh` logged out, and a branch without a pull
  request show nothing.
- Dispatch posts a card when a session's CI starts failing, with the failed checks and the last
  lines of the failed log, or when a reviewer comments or asks for changes, with each comment and
  its file and line. It goes to the conversation that follows the session, or to a new one named
  after the pull request. **Send to session** types a short instruction such as "CI failed on test:
  ... Fix it and push." and follows your Dispatch rules for typing into sessions. Each failure and
  each comment gets one card, also after a restart. Turn it off, or keep only the badges, with
  `pull_requests` in `yardbell.yml`.

## [0.7.1] - 2026-10-28

- Dispatch has rules for what it may do. Each rule matches a step (starting, stopping or typing
  into a session, or starting a review, or any of them), a machine or any, and optionally a folder
  pattern like `acme/*`, and then allows the step, asks you first, or denies it. A deny always
  wins; otherwise the rule that names the most wins, so the order of the list does not matter, and
  steps no rule matches follow the setting you already had. A denied step never becomes a card:
  Dispatch gets an error naming the rule and tells you. A card that a rule decided names the rule.
  Edit them in Settings, under Dispatch, or as `dispatch.rules` in `yardbell.yml`.
- The Dispatch setting can now also refuse every step unless a rule allows it. In `yardbell.yml`
  its values are `prompt`, `allow` and `deny`. `ask` and `auto` still work, and Yardbell keeps
  writing them, so a config saved without rules or a deny is the same as 0.7.0 writes and 0.7.0
  can still read it.
- Security: tokens can live in a secrets file instead of `yardbell.yml`. MCP servers in Settings has
  a **Secrets** list where you add, replace and delete a secret by name; once saved, a value is
  never shown again, only when it was set and which servers use it. Write `${secret:linear}` where
  the token goes, such as `Authorization=Bearer ${secret:linear}`. The values are kept in
  `secrets.yml` next to `yardbell.yml`, readable only by your account, and are filled in only when
  a session's MCP config is written. When `yardbell.yml` still holds tokens, **Move to secrets**
  moves the ones you tick, and Yardbell's own MCP token and login cookie key go there too. A new MCP
  token or cookie key is always saved there.
- Security: text sent to a session, such as Dispatch's replies, review findings and the MCP
  `send_to_session` tool, no longer appears on a command line, where anyone on a shared machine
  could read it with `ps`. It goes over standard input into a tmux buffer that is pasted and
  deleted. A session scrolled back in its history is brought to the bottom first, so the text
  reaches the agent, and several lines arrive as one paste.
- Security: the command Settings shows for adding Yardbell to Claude Code no longer holds the MCP
  token. It asks for the token without showing it, so it stays out of your shell history, and
  **Copy token** copies it.

## [0.7.0] - 2026-10-28

- Security: the tokens of the MCP servers for sessions, such as a Linear API key, no longer appear
  on the agent's command line. On a machine shared with other people, anyone could read them with
  `ps` while a Claude Code session ran. Yardbell now sends the list over ssh's standard input into a
  file only your account can read, `~/.cache/yardbell/mcp/` on that machine, and gives Claude Code
  its path. Sessions that are already running keep the old command line until they are restarted,
  so restart them and replace any token that was exposed.
- Security: `yardbell.yml` and its backups are saved readable only by your account. They were
  readable by every account on the host, and they hold the login cookie key, the MCP token and the
  MCP servers' tokens.
- Desktop app: it takes tokio 1.54.1, which fixes a timer race that could crash it, and
  rustls-webpki 0.103.16, which stops trusting a CA that browsers distrust.
- Settings has an About section: the server's version and build, the machine and system it runs
  on, how long it has been up and where its config and state are, with links to the release notes,
  the changelog and the docs. It checks GitHub for a newer release, at most once an hour, and says
  "Up to date" or "0.7.1 is available" with a link; it never installs anything. In the desktop app
  it also shows the app's version and warns when it differs from the server's. The sidebar's
  "Running on" line now ends with the version, which opens About, and the desktop app's tray menu
  has **About Yardbell**.

## [0.6.9] - 2026-10-28

- The memory bar always shows the whole machine. On a server where your account has its own memory
  limit it showed only that limit (48 GB on a 125 GB machine), all of it as yours. Now a line under
  the bar lists the accounts using the most memory, such as `risal 24.9 GB · hasan (you) 7.3 GB`,
  with rootless containers counted toward the person who runs them instead of an unnamed uid, and
  another shows your account's use of its limit. The memory warning still goes by whichever is
  fuller, and Dispatch still counts only the room your limit leaves when it picks a machine.
- The Claude usage card is live: every 5 minutes Yardbell reads the same figures as Claude Code's
  `/usage` from the Claude account signed in on its machine, so all your sessions count, not only
  Dispatch's. The card says how old its figures are, and a limit past its reset time shows as reset
  instead of the old percentage. The circular arrow on the card checks right away, and when it
  cannot, the card's tooltip says why, such as an expired Claude Code sign-in.

## [0.6.8] - 2026-10-28

- The memory bar splits what is used into your agents, your other processes and other accounts, so
  on a server shared without per-account memory limits you can see that the memory is someone
  else's. The percentage and the memory alert still cover the whole machine.
- Under an account memory limit, file cache and reclaimable kernel memory no longer count as used.
  The kernel drops them when the limit is reached, so a shared dev server showed 40% when your
  processes used 12%.
- Fixed: copying from the terminal could leave it ignoring the keyboard until the session was
  opened again. **Copy all** now copies and goes back to the live terminal, Esc closes the screen
  text, and keys typed while it shows no longer reach the terminal hidden underneath. When the
  browser's own copy has to step in (over plain `http`, in the desktop app's Workspace panes, or for
  a selection tmux copies), the keyboard goes back to the terminal, and a tab or pane you are not
  using no longer takes it. When copying fails, a message says how to copy instead.
- Fixed: closing, reloading or reconnecting a terminal could type a newline and Ctrl-D into its
  session, which ended a plain shell and sent stray keys to an agent.
- Workspace: tabs that do not fit in the row are no longer out of reach. The row scrolls sideways
  with the mouse wheel, a trackpad or a swipe, fades at an edge that has more tabs behind it, and
  gets a button at its end that lists every open tab with its state, so you can jump to any of
  them. The tab you switch to always scrolls into view, whether you click it, pick it from the
  sidebar or the list, start a new session, press Alt+[ or Alt+], or reload the page.
- Workspace: tabs are 140 to 220px wide, and a long name ends in an ellipsis with the full name in
  its tooltip. Enter or Space opens the tab that has keyboard focus.
- Dispatch: the dot and label in the small chips under a message, such as **Checked machines**,
  sit in the middle of the chip again in the desktop app, which drew them 3px too high.
- Dispatch on a phone: the last lines of a conversation are no longer hidden behind the message
  box, which used to sit above its place with an empty strip under it that never scrolled away. The
  box now sits at the bottom of the screen, above the home indicator, and stays above the on-screen
  keyboard while the conversation keeps its newest message in view. It also uses larger text there,
  so an iPhone no longer zooms in when you tap it.
- Dispatch's message box works more like Commslayer's. Type `/` to pick one of your tasks, or `@` to
  name a machine, session or folder; the Tasks and @ buttons in the box open the same lists. A
  picked task's text goes into the box, so you can change it before sending. What you type is kept
  for each conversation until you send it, also after a reload, and Arrow Up in an empty box brings
  back earlier messages.
- Dispatch: Enter still sends and Shift+Enter starts a new line, and Ctrl+Enter (⌘+Enter on a Mac)
  now sends too. In a wide window, click the hint beside the Send button to send with Ctrl+Enter
  instead, so Enter starts a new line. On a phone, Enter starts a new line and the Send button
  sends. While Dispatch is working, Stop takes the place of Send.
- Dispatch asks before it acts. Starting, stopping or typing into a session is now a step in the
  conversation that waits for you: approve it, edit it first (machine, folder, branch, agent, task
  or text), or reject it, and nothing runs until you approve. Several waiting steps can be
  approved or rejected at once. Sending a new message withdraws the steps you have not decided
  on, and Dispatch hears what happened to each step with your next message. To have Dispatch go
  ahead on its own as before, change **Before Dispatch starts, stops or types into a session** in
  Settings, Dispatch.
- Dispatch: **Review branch** prepares a reviewer for the same folder, which you can start as it
  is or with another agent or instructions. When it finishes, its findings come back as a review
  with a verdict, a summary and each problem with its file and severity. Pick the ones that matter
  and send them to the session that did the work, or dismiss the review. Ask Dispatch to review a
  session and it proposes the same reviewer.
- Dispatch keeps a record of every decision in the conversation: which steps you approved, edited
  or rejected and when, what each one did, the answers you picked for a waiting session, and what
  you did with a review. The cards show it after a reload and on another device, and a conversation
  in the sidebar says how many steps wait for you.
- Conversations from earlier versions open as before, with the sessions they started shown as
  steps that ran without asking.
- Open pages update as soon as Yardbell has checked a machine. The server tells each page over a
  websocket when something changed, so a session that starts, ends or waits for you shows within
  a moment of the check, instead of on the page's own 3 to 10 second timer on top of it. A page
  that cannot open the websocket polls as before.
- After you start, stop, answer or move a session, Yardbell checks that machine again right away
  and every open page and device shows the result. A stopped session leaves the dashboard as soon
  as the stop succeeds. Before, each page asked for a check of every machine and waited for the
  slowest one.
- Each machine is shown as soon as its own check finishes, so a slow or unreachable machine no
  longer holds up the others.
- A page in a hidden browser tab, or behind another tab in the desktop app, stops fetching and
  catches up the moment it is shown again.
- The sidebar's machine list, and the Workspace sidebar, are only redrawn when they change, so a
  click or hover there is no longer lost to a refresh every few seconds.

## [0.6.7] - 2026-10-27

- On a machine shared with other people, only your own agent sessions are listed. Other accounts'
  agents showed up as yours, with an error message for a folder, and counted toward agent memory.
- A machine that limits your account's memory (a cgroup limit, as on a shared dev server) shows
  that limit and your account's use of it, instead of the whole machine's RAM, so the memory bar
  and the 95% alert match what you can actually use.
- A session whose Docker Compose file lives outside its checkout, such as one shared
  `session.yaml` started with `docker compose -f` from every worktree, shows its ports under its
  own folder. Give its containers the label `dev.yardbell.workdir` set to the checkout; without
  the label, the compose file's folder is used as before.
- On a machine whose Docker publishes ports on one address (an `"ip"` in `daemon.json`, as on a
  shared server), those ports show as running, and Yardbell's tunnel forwards to that address
  instead of `localhost`, where nothing was listening.

## [0.6.6] - 2026-10-27

- The dashboard updates only what changed on each check instead of redrawing every machine, so
  selected text, keyboard focus and the Working pulse stay put while it refreshes. It is drawn
  with lit-html 3.3.3, which ships inside Yardbell, so the page still loads without a build step.
- Dispatch: a conversation no longer runs off the right side of the window. One session screen
  with a long unbroken line, such as a rule drawn across the terminal, used to widen every message
  in the conversation past the page.
- Dispatch: when an agent asks a question with a preview box beside the choices, the answer
  buttons show only the choice, not the preview text that sat on the same line.
- Dispatch: session cards are easier to read. The session name, its machine and folder, and a
  status badge sit at the top; the screen below wraps long lines, drops the lines drawn only to
  frame the terminal, and is set in larger type on the page's own colours instead of a black box.
- Dispatch is drawn with lit-html too, so a new session card or reply is added without redrawing
  the conversation, and an open step or an answered question stays as it is.

## [0.6.5] - 2026-10-26

- The sidebar has one width on every page, 256px to start. Drag its right edge on any page to make
  it wider or narrower, from 220 to 480px, and every page follows; double-click the edge to reset.
- Workspace: each machine in the sidebar folds with a click on its name, shown by a chevron, and
  stays folded. Long folder names end in an ellipsis instead of scrolling the sidebar sideways.
- Workspace: the Dispatch panel resizes from its right edge too, from 300 to 640px, and its message
  box stays at the bottom of the panel however short or long the conversation is.
- Workspace: Dispatch in the sidebar menu opens the full Dispatch page, and is marked as the
  current page only there; the speech bubble and the panel's own button show and hide the panel.
- On a phone, the header no longer covers the Yardbell name: the Dashboard link added to the menu
  in 0.6.4 stays out of it there, since the name and the back links already lead home.
- The README and the guide show the 0.6.4 look, with Dispatch in the Workspace.

## [0.6.4] - 2026-10-26

- Dispatch is in the Workspace: a panel between the sidebar and the terminals, open until you hide
  it. Sessions it starts or links to open in a Workspace pane. Hide it with Dispatch in the sidebar
  menu, the speech bubble before the tabs, or the button at the top of the panel; the Workspace
  remembers the choice.
- The Workspace sidebar has the same menu as every other page: Dashboard, Workspace, Dispatch,
  Settings and Log out.
- Dashboard, with a home icon, is the first link in the sidebar menu on every page, and the back
  links and the terminal's Dashboard button carry the same icon.
- A quieter look shared with Commslayer: the sidebar sits on a light gray rail, the page is one
  white card, machines are cards, primary buttons are near-black, and controls are 28px with a
  slight bevel. Dark mode follows.
- Fixed: in the desktop app, a terminal opened from the dashboard could lose keyboard focus a few
  seconds later, when the hidden dashboard refreshed.

## [0.6.3] - 2026-10-25

- Workspace keeps one row of tabs for every session on every machine. Clicking a session in the
  sidebar focuses its tab instead of swapping to a separate set of tabs for its folder, and
  clicking a folder jumps to its first tab. Tabs with the same name are numbered. The session
  menu in the sidebar is gone; tabs are split from their right-click menu.
- Claude usage moved from Dispatch to the main sidebar, so it shows on every page.
- Dispatch: Conversations and Tasks fold with a click on their heading, shown by a chevron, and
  stay folded. New conversation is a normal sized button however wide the list is.

## [0.6.2] - 2026-10-25

- Terminals can be light. Settings, Appearance has a Terminal choice: same as the theme, light or
  dark. A light terminal darkens pale text from agents that assume a dark background.
- The sidebar collapses to a rail of icons on every page, with the button next to the wordmark.
  Machines and workspaces show their first letters and state. It is remembered on the device.
- Dispatch: drag the edge of the conversations list to make it wider.
- Workspace opens every running session of a folder in its own tab. Right-click a tab to split it
  into another tab, to the right or below, and use the pane's arrow button to move it back to its
  own tab. A tab or pane closed with its session kept running stays closed until you open the
  session again from the sidebar.
- The desktop app's session tab follows the terminal theme.

## [0.6.1] - 2026-10-25

- Dispatch follows the sessions it starts: a card in the conversation when one finishes, waits for
  an answer or ends, with the agent's choices as buttons and **Review branch** to start a reviewer.
  The conversation lists its sessions and their state.
- Dispatch splits work with independent parts into several sessions, proposes a plan and waits
  for your go-ahead before working through tickets, and can use the MCP servers from Settings,
  such as Linear.
- Dispatch has a second sidebar with conversations and tasks. Tasks of your own are added,
  edited, renamed and deleted there, next to five defaults: **What's going on?**, **Who needs
  me?**, **Plan my Linear tickets**, **Review finished branches** and **Tidy up sessions**.
- A refreshed look across the web pages and the desktop and Android apps: IBM Plex Sans and Plex
  Mono, sentence-case section titles, and one colour per agent state everywhere:
  green while working, amber when it needs you, grey when idle. Red now only means an error or a
  machine that is down.
- Every task can be edited and deleted, the defaults included. An edited default keeps its place,
  and **Restore default tasks** brings the originals back.
- Dispatch shows your Claude plan usage in its sidebar: the 5-hour and weekly limits as progress
  bars with the time each one resets. Claude Code reports them each time Dispatch replies.
- Dispatch shows animated dots under your message until the reply arrives, and the message box
  is redesigned: it grows as you type and keeps Save as task, Stop and Send inside it.
- Workspace: a **⋯** menu on each terminal opens it to the right, below or in a new tab, and tabs
  are renamed in place by double-clicking or from their right-click menu.

## [0.6.0] - 2026-10-25

- The Android app shows Yardbell's phone notifications itself, with no ntfy app or setup: an agent
  waiting, a session ended, a machine down or back, memory running out. It keeps a connection to
  the server over the mesh VPN in the background, also after the phone restarts, and asks once to
  be left out of battery optimization so the connection survives while the phone sleeps.
- ntfy is gone. Its `server`, `topic` and `token` settings are ignored, and the Settings page only
  keeps the switches for which notifications the app shows, and whether the app is connected.
- Servers on the mesh are found for you. The phone app lists them under **On your mesh** and the
  desktop app on its Connect screen, so signing in takes only the passcode. The phone remembers
  every server it has seen, also after you remove one. Servers answer `/app/hello` and list the
  others at `/app/servers`.
- Every page says where the server runs, for example "Running on devbox 100.64.0.10:4000".
- Light and dark theme: a button in every sidebar, and Settings → Appearance, saved per device.
  The desktop app's window and tab bar and the Android app's status bar follow it.
- Workspace: a new tab opens the same New session dialog as the dashboard, closing a tab with
  running sessions asks whether to stop them, and the sidebar is one tree of machine, workspace and
  terminals, with buttons to open any terminal to the right of or below the focused pane. A
  workspace is now a folder on one machine, so the same folder name on two machines no longer
  shares one. On a phone, New session and a new tab are available too.
- Only the terminal in use sets a session's size. A hidden tab, a background pane or a phone in a
  pocket no longer squeezes the agent's screen, which left Claude Code's input box with empty
  lines and the cursor in the wrong place.
- Swiping or scrolling scrolls Claude Code's full-screen mode, which keeps no tmux history, by
  sending it the mouse wheel.
- New session lists only the agents installed on the chosen machine, with the rest under
  **Other agent…** and **Add an agent…** to save a new one. Settings → Dispatch lists the agents
  installed anywhere, with where. Branch choices are clearer option rows.
- Adding a machine lets you pick its project folder from that machine's folders after the check,
  instead of typing it before.
- Settings has its own section list, one section at a time, and explains the port prefix with real
  numbers. Settings, Dispatch and Add machine have a link back to the dashboard.
- Each machine shows its disk use next to memory and CPU: on the dashboard, in the desktop tray
  panel and in the MCP machine list. It is the disk that holds the machine's project folder.
- An empty Workspace pane offers to start your agents in the workspace's folder or to open one of
  its running agents.
- Starting an agent in a folder that already has a session starts a second one (`hp-app-2`) instead
  of failing with "duplicate session".
- Workspace panes load their terminals in the desktop app. Before, the app opened each pane's
  terminal as a tab of its own and left the pane empty.
- The Android app keeps pages clear of the status bar, navigation bar and keyboard, scanning a
  pairing code no longer crashes it, and the APK is smaller (18 MB, was 51 MB).
- On a phone, a dashboard card opens only through its **Open** button, so taps on Stop and the
  other buttons are not taken as opening the session.

## [0.5.0] - 2026-10-24

- **Workspace**, modelled on herdr: a workspace per project with the state of its agents rolled
  up, tabs inside each workspace, and panes you split right or down and resize by dragging the
  border. Agents show as blocked (waiting for your answer or approval), working, done (finished
  while you were looking elsewhere) or idle. Keyboard: Alt+1 to Alt+9 to go to a pane, Alt+\ and
  Alt+- to split, Alt+X to close, Alt+T for a new tab, Alt+[ and Alt+] between tabs, Alt+↑ and
  Alt+↓ between workspaces, also from inside a terminal. On a phone it shows the list, then one
  terminal at a time.
- Agent state comes from what the agent shows on screen, using herdr's detection rules, instead of
  being guessed from CPU use. A permission prompt or question shows as **Needs you** on the
  dashboard and sends the waiting notification at once, without the 20 second wait. Claude Code,
  Codex, Gemini CLI, Qwen Code, opencode, Copilot CLI, Cursor Agent and the other agents herdr
  knows are covered; for the rest, CPU use is still the estimate.
- On a phone, only the page content scrolls and the header stays put.
- The desktop app comes as an `.rpm` for Fedora and openSUSE too, next to the `.AppImage` and the
  `.deb`.
- Swiping a terminal on a phone scrolls back through its history. It did nothing before, because
  agents draw on tmux's alternate screen where the browser terminal keeps no scrollback. The mouse
  wheel does the same on the desktop instead of sending arrow keys to the agent. Typing anything
  returns to the live screen first.
- The Android app reports its real version (0.4.2 showed as 1.0 in Android's app settings). Its
  version now comes from `android/Cargo.toml`, with version code major × 1,000,000 + minor × 1,000
  + patch.

## [0.4.2] - 2026-10-24

- **Android app**: pair a phone by scanning a QR code from **Settings → Connect a phone**, with no
  passcode to type. Each code works once, for five minutes, and the phone keeps a normal login.
  The app lists your servers and shows their dashboard, terminals and Dispatch, opening terminals
  in the same view. Download `Yardbell_<version>_android.apk` from the release.
- Sessions outside tmux have **Stop** next to **Move to tmux**. It ends the agent, also one
  suspended with Ctrl+Z, and gives its terminal the prompt back; the session then shows under
  ended, where **Resume** continues its conversation.
- Move to tmux works on an agent that was suspended with Ctrl+Z in its terminal. It used to fail
  with "the agent is still running after 8 seconds", because a suspended process only acts on the
  stop signal once it is continued.

## [0.4.1] - 2026-10-23

- **Dispatch settings**: your own instructions for Dispatch, the agent it starts in new sessions,
  and the Claude model that runs it (Sonnet, Opus or Haiku), in a new Dispatch section of Settings.
  The Dispatch page links to it.
- README screenshots show the current pages, including Dispatch, and example text uses made-up
  project names.

## [0.4.0] - 2026-10-23

- A Docker that stopped answering no longer marks its machine down. Its port list waits at most
  3 seconds, and the machine stays up without ports until Docker answers again.
- A local machine whose check takes too long is "machine check timed out", not "ssh timeout",
  since no ssh is involved.
- **Dispatch**: a chat page that takes a task, picks the machine that has the repository and the
  most room, and starts an agent there with the task. It runs Claude Code on the host with only
  Yardbell's tools. Conversations are kept in a list beside the chat, and can be reopened, deleted
  or cleared.
- **Agent tools (MCP)**: Yardbell serves MCP at `/mcp`, so Claude Code and other clients can list
  machines, sessions and folders, and start, read, answer and stop sessions. It is off until turned
  on in Settings, which shows the `claude mcp add` command.
- **MCP servers for sessions**: list other MCP servers in Settings and Claude Code sessions get them
  when they start, without writing anything on the machines.
- Agents take a starting task through the new `prompt_arg` setting, set for every built-in agent
  that supports one.
- The desktop app can set up and run a Yardbell server on its own machine from the connect screen.
  It finds the mesh VPN (NordVPN, Tailscale, NetBird or ZeroTier) and this machine's mesh address
  by itself, so phones and other machines can reach the new server.
- The desktop app's tab bar has **Sign out**, and **Disconnect** in the tray and panel is now **Sign
  out**. Signing out also stops a server the app runs itself and stops starting it with the app,
  so the connect screen can switch to another server or set up this machine again.
- When the mesh address is missing at startup, for example because the VPN is off, Yardbell serves
  on localhost and logs a warning instead of refusing to start.
- Add machine reuses an existing `~/.ssh/config` entry with the same name when it points at the same
  address and user, instead of refusing the name.

## [0.3.4] - 2026-10-21

- Move to tmux, New session, Resume, Stop and Forget show their result in the session list right
  away. The list was redrawn from the last machine check, which can be up to `poll_seconds` old,
  so a moved session stayed under "outside tmux" until the next check or a manual refresh.

## [0.3.3] - 2026-10-21

- Starting a session checks that its agent is installed on that machine, and that it is still
  running a second later. If not, New session, Resume and Move to tmux say so ("Codex is not
  installed on studio") instead of opening a tab for a session that already ended.
- Recent folders in New session can be removed with the cross on each one, and show the last two
  parts of the path. "Continue the last conversation" is a switch with a short explanation.
- Open dashboard and settings pages reload themselves when the server restarts with different page
  files, so a browser tab or the desktop app never keeps running outdated page code. A page with a
  dialog open waits until it closes.
- The desktop app's connecting screen has **Use another server**, and after 20 seconds without an
  answer it shows the error with **Retry** and **Change server** instead of waiting forever.

## [0.3.2] - 2026-10-20

- New session and Move to tmux work on the machine running the server when the server was started
  from a terminal. The login shell that starts the session was stopped by that terminal, and the
  request failed with "did not answer in time".

## [0.3.1] - 2026-10-20

- The macOS app shows its tab bar. It sat behind the window's title bar, so new sessions opened in
  tabs you could not see.
- On macOS a left click on the menu bar icon opens a panel: each machine with its memory and CPU,
  the sessions you can open (click one to go to its tab), New session, Open Yardbell, and a gear
  for the notification switches, Start at login, Disconnect and Quit. A right click opens the menu.
- The menu bar menu lists every session you can open under **Sessions**, with "working" after the
  busy ones. Clicking one brings the app forward on that session's tab.
- The menu's machine lines sit under **Machines** with a state dot, a memory bar, and memory and
  CPU percentages, and are readable in a dark menu bar. Clicking one opens the dashboard on that
  machine.
- On Linux the tray icon is the Yardbell mark in the state color instead of a plain dot.

## [0.3.0] - 2026-10-20

- On macOS the desktop app shows the Yardbell mark in the menu bar instead of a colored dot. It
  gets a dot when a machine is down or memory is high, and fades when the server can't be
  reached. A left click on it opens the menu like other menu bar items.
- The desktop app keeps the dashboard and every terminal in one window with a tab bar, instead
  of a window per terminal. Switch with `Ctrl+1` to `Ctrl+9` (`⌘1` to `⌘9` on macOS) or
  `Ctrl+Tab`, and close a terminal tab with `⌘W` on macOS and `Ctrl+Shift+W` inside a Linux
  terminal (plain `Ctrl+W` goes to the shell there).
- A machine is reported down only after it has been unreachable for a minute, in the desktop app
  and in phone notifications. A brief mesh or ssh hiccup no longer sends "down" and "back".
- Phone notifications through ntfy: the server tells your phone when an agent is waiting for you
  (after `wait_minutes`, 2 by default, and only if you have not answered it by then), a session
  ends, a machine goes down or comes back, or memory reaches 95%, with no browser tab or desktop
  app open. Set them up, send a test and choose what to hear about in the new
  **Phone notifications** section of Settings, or under `phone_notifications` in the config.
  Self-hosted ntfy servers work too.
- Terminals on other machines show symbols and other non-ASCII characters. tmux drew `_` for
  them when the ssh session had no locale, which is usual on a Mac.

## [0.2.1] - 2026-10-20

- The macOS app opens the dashboard. macOS blocked plain http:// pages in the app's window, so
  it stayed on Connecting.

## [0.2.0] - 2026-10-20

- Support for AI coding agents besides Claude Code: Codex, Gemini CLI, Qwen Code, opencode, Copilot
  CLI, Cursor Agent, Crush, Goose and Aider are built in, and any other CLI agent can be added with
  `agents` in the config. New session has an agent picker, every session shows its agent, and
  Resume uses that agent's own resume command.
- Add machine reports which agents are installed.
- Sessions started outside tmux are folded under their machine, and **Move to tmux** restarts one
  inside tmux with its agent's resume command so it can be opened.
- The dashboard is grouped by machine: each section shows the machine's health with its sessions.
  The sidebar is slim navigation shared by every page (Settings and Add machine use it too), and on
  a phone machines become a scrolling strip so sessions come first.
- Header actions: search (`/`), All / Working / Idle filter, Refresh now, and per machine a fold
  toggle, New session here, Open a shell, and a menu with Machine settings, Copy ssh command and
  Remove machine.
- `default_agent` config setting.
- Copying from the browser terminal: tmux selections reach the system clipboard (OSC 52), browser
  selections copy on release, and **Copy text** shows the screen as selectable text for phones.
- Desktop app for macOS and Linux: the dashboard in a window of its own, terminals in separate
  windows with a real clipboard and shortcuts, a tray icon with the state of every machine, and
  system notifications when an agent is waiting, a session ends, a machine goes down or comes back,
  or memory passes 95%. When the server can't be reached at launch, the app says so, offers Retry
  and Change server, and tries again every 5 seconds. Releases carry an unsigned `.dmg`, an AppImage
  and a `.deb`. The server gained one-time login codes (`/app/handoff`) so the app can sign its
  window in, with a login that lasts only while the app runs.
- Confirmations (Stop, Move to tmux, Remove machine, Log out everywhere and changing the mesh
  provider) use an in-page dialog instead of the browser's confirm box.
- The terminal page pins every script and stylesheet it loads from the CDN with Subresource
  Integrity, so a changed file is refused.

## [0.1.0] - 2026-10-19

First public release.

- Dashboard of every machine with connection state, memory (with Claude's share), CPU load and mesh VPN status.
- Claude Code sessions per machine with folder, branch, ticket, activity and app ports.
- Automatic ssh tunnels for Docker Compose service ports.
- Browser terminal into any tmux session, from desktop or phone.
- New session flow with a folder browser and per-branch git worktrees.
- Add machine flow: mesh peer discovery, ssh key setup, `~/.ssh/config` entry with backup.
- Mesh VPN support for NordVPN Meshnet, Tailscale, Headscale, NetBird and ZeroTier.
- Settings page: switch VPN with address mapping, edit machines, change passcode, log out everywhere, undo.
- `yardbell doctor`, launchd and systemd service install, Docker image for Linux hosts.
