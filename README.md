# Oratio Vibe

Oratio Vibe is a product and program management tool for people who build with AI ("vibe coders"), to track their work, code and costs.

*Oratio Vibe was formerly Project Explorer.* The command-line tool (`project-cli`), the MCP server name (`project-explorer`), the app identifier and data folder, and the download names of the command-line archives keep the old name.

A read-only-by-default desktop app (Tauri 2 · Rust · React · Mermaid) that gives one visual snapshot of the work
across all your projects: roadmap, what is in flight, what is blocked, the backlog, and the branches and
pull requests behind it. Built to be digested at a glance: no walls of text, every number has a glyph and a
word (never colour alone), and detail only opens when you click.

It is a sibling of worktree-explorer, which prunes and cleans up. This one is read-only by default; its only writes to a repository are the starter prompt, the adopter snippet and the files that New project and Fill the gaps create, each on your click, and two things that are off until you turn them on for a project: [changes to its items](#change-and-add-items) and guarded worktree cleanup.

The repository also holds a separate program, the [lead runner](#lead-runner-project-runner), meant to work through approved items
unattended. It is off by default, the app does not install or start it, and it works only while you run `project-runner run`.

## Screenshots

Taken with made-up projects and made-up pull requests, in a browser. Session lists show only in the desktop app.

**Home**: what needs you across all projects, and what moved in the last 7 days (or 24 hours, or 30 days).

![Home, light](docs/screenshots/overview.png)
![Home, dark](docs/screenshots/overview-dark.png)

**Projects**: one card per project with its progress ring and Now / Next / Blocked / Done counts.

![Projects](docs/screenshots/projects.png)

**Board** (under Work): one project as four lanes of compact cards, with a search box that filters them by id, title and section. An item that was handed to an agent on its own from the app in the last 14 days, or that an open pull request or agent branch claims, stands under Now; one listed in an approved run waits under Next and says so. A fifth lane, ◆ Needs your check, appears for rows that say “Built … Left: …”, and each card there shows what is left.
Clicking a card opens its details in a large dialog: the whole text of the row, its section, file and line, and the ids it
mentions, with the Open in VS Code, Open in Claude and Copy prompt buttons, and Previous and Next (or the arrow keys) within
the column. With **Hide private** on, every view of a private, internal or unknown-visibility repository's page is masked, as are its cards
and details; cleanup can be reviewed and run only with it off, and Copy prompt and the launch buttons still send the real text.

![Board](docs/screenshots/board.png)

**Graph** (under Work): where each piece of work stands, from approval to merge, with its branch, session, checks and pull request.

![Graph, dark](docs/screenshots/graph-dark.png)

**Hand to agent** (under Work): turn it on per project, approve a queue, and read the starter lead prompt before anything starts. Nothing is
written to the project until you click the button.

**Brief** (under Define): what the project is for, who uses it, what it will not do, its goals, and the open decisions and risks, read from
the project's own files. Every session started from the app gets it, and any agent can ask for it over MCP. See [Project brief](#project-brief).
The same view, and each item's page, take your [guidance notes](#guidance-notes): a correction or a change of priority for the agent.

![Hand to agent, light](docs/screenshots/run.png)
![Hand to agent, dark](docs/screenshots/run-dark.png)

**Landed** (under Activity): what reached the default branch and how, and what needs a look.

![Landed](docs/screenshots/landed.png)

## Features

- **Scans a folder** (depth 3) for every directory with `.git` or `.github`. A linked worktree resolves to its
  main repository.
- **Keeps itself up to date** while it is open. A commit, a new branch or worktree, or an edited task file shows by itself; see
  [What is kept, and for how long](#what-is-kept-and-for-how-long).
- **Detects agentic projects** from `CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, `.claude/`, `.cursor/`,
  `.cursorrules`, Copilot instructions, `.mcp.json`, agent `Co-Authored-By` trailers in the last 100 commits,
  and agent-named branches (`claude/…`, `codex/…`). The badge's tooltip lists exactly why.
- **Reads trackers generically** (no project-specific rules). In files named like `ROADMAP`, `BACKLOG`, `TODO`,
  `TASKS`, `PLAN`, `STATE`, `IN_FLIGHT`, `PROGRESS`, `CHECKLIST` it extracts:
  - checkboxes: `[x]` done, `[~]` partly, `[ ]` not started, `[-]` withdrawn (skipped);
  - table rows that have a `Status` column (blank status means not started). A `Done when` column is not a status, and a table
    that gives the meaning of each status is not a task list;
  - bare bullets, only where the file or a short heading gives them a meaning (`Backlog`, `In progress`,
    `Blocked`, `Done`); long prose bullets and prose headings are ignored. Under these, a bare
    bullet or numbered line that starts with a done mark ("Done (#26): the parser", "✅ Login") is done, and partly done when it
    adds that something is left ("not yet wired", "untested");
  - Anything it cannot place is skipped, never guessed. `archive/`, `node_modules/`, `target/` etc. are skipped.
- **Specs and plans folders.** Any `.md` file under a folder named `specs`, `spec`, `plans` or `plan` (for example
  `docs/specs/`) is read whatever it is called. Its `Status:` line becomes one summary item, bullets and numbered lines under
  a `Phasing`/`Phases`/`Rollout` heading are work to do (done if the spec says it is shipped), and bullets under
  `Open questions` are on hold. A spec's phases are shown as not started unless the spec ticks them off itself, so read the
  Status line beside them.
- **GitHub issues**, when GitHub lookups are on: up to 100 issues from `gh issue list`. Open is to do, a `blocked`/`on hold`
  label is blocked, an `in progress`/`wip` label or an open pull request citing it is in flight, closed as completed is done,
  closed as not planned is skipped. Issues are shown, searched and counted, but are read-only: they never go into a run queue.
- **Code TODOs**: `TODO` / `FIXME` / `HACK` comments from `git grep`. Listed apart, not in the progress ring.
- **Git**: current branch, uncommitted files, worktrees, and every branch's state against the default branch
  (merged, active ≤14 days, idle ≤60, stale), plus open pull requests through `gh` (read-only, 12 s timeout,
  can be switched off under Settings, the gear at the top right).
- **A folder that is not up to date**: items are read from the folder as it is, on the branch that is checked out. The app never
  pulls by itself, and fetches only on your [click](#cloud-agents-and-fetching), including **Refresh** on a project's page. A project page says how many commits the folder is behind the default branch, and warns when a file with
  items is newer there (finished work can still show as to do) or was changed on this branch and is not merged yet. Hand to
  agent repeats the warning beside the approve buttons. It compares with what was last fetched, so newer merges are not seen until you fetch.
- A roadmap item that cites an open PR ("PR 265", "#12") is promoted from Next to Now.
- **A committed manifest**, `.agentic/project.toml`, lets a repository name extra tracker files (such as `OWNER_ACTIONS.md`), say what kind each is,
  and declare its links to other repositories. Optional; with none, everything works as above. See [The manifest](#the-manifest).
- **An org view and a cross-repository map**: the all-up numbers of an org and of each of its repositories,
  with a Mermaid map of how the repositories link. See [Organization view and map](#organization-view-and-map).
- **worktree-core evidence**: the Worktrees view shows worktree-core's verdict for a worktree and the reasons behind it. It is advice only and never widens what cleanup offers.

## The views

| View | Shows |
|---|---|
| Home | How many things need you, the [program lead](#the-program-lead) with what to start with, and four charts. A click on a bar opens the list behind it. **Needs you, by project**: Claude Code sessions that wait for you, runner jobs that need a decision, open decisions, approvals and owner actions (amber), open pull requests to review, without drafts and dependency bumps (blue), and blocked work (red). **What moved** and **What is stuck** are the briefing (below). **Running now**: sessions at work, sessions still open that finished or are idle, runner jobs under way, items marked in progress and draft pull requests. The **Show** menu narrows all of it to one project group or one project. Totals for each organization are under Organization. |
| Settings | The gear at the top right. **GitHub PRs**, **Hide amounts** and **Hide private**, with a line on what each does. |
| Program | Program in the sidebar. Your project groups only: projects found, stuck work, open decisions, spend against a shared budget when cost tracking is on, and the decisions and blockers log. Each group has one line per project: how many pieces of work stand on each step of its [graph](#graph-where-the-work-stands), how many stand on no step, and which projects of the group it depends on, declared or worked out from its task list. A count that a source could not feed reads "not known". Create and edit groups here. Click a group to see its projects. |
| Projects | Projects in the sidebar. One card per project: progress ring, Now / Next / Blocked / Done, branch, last commit, and status pills (not buttons) where they apply: Uses AI, Has a roadmap, and Loose ends with the reason (uncommitted changes, or an active branch with no pull request). Blocked items are in the counts, and the **Loose ends** choice below keeps them too. Sessions that work, wait for you, or finished and are still open have a pill too, and so do runner jobs. A **Show** menu beside **Sort** narrows the cards: All projects / Uses AI / Loose ends / Has a roadmap. Click a card to open its project page. |
| Project page | One project, under seven tabs, each with its views on a second row. A tab opens on the view it showed last while the page is open. See [The project page](#the-project-page). |
| Live | Live in the sidebar, shown while `runner.json` turns the runner on. The [lead runner](#lead-runner-project-runner)'s jobs, controls and audit log, while `project-runner run` or `serve` runs. |
| Organization | Organization in the sidebar. The highest level: one org, its all-up numbers, and its repositories, then a map of how they link. See [Organization view and map](#organization-view-and-map). |
| Timeline | Advanced, then Timeline, in the sidebar, then pick a project: summary figures and charts (percent done, items by status, items finished and pull requests merged per week, time to merge, finished items by agent) and a table of progress by day, from the git history of its tracker files on the checked-out branch, and each finished item with its agent (and confidence), lead time (first commit to merge of the pull requests it cites) and time on the list. Without pull request data the agent comes from the commit that ticked the row, and says so. Read-only and for reporting only; the newest 300 tracker changes are read, renamed or deleted tracker files are not followed, and git 2.31 or later is needed (2.45 or later for a partial clone, where nothing is downloaded and older versions that are not there are skipped). |
| Agents | Advanced, then Agents, in the sidebar. Which coding agent works where, per repository and org, read from pull request, commit and branch metadata, with a confidence in words. No signal means unknown, never a person. Grok Build and Antigravity are told only by a co-author line of exactly that name, with low confidence. **Compare the tools** at the top counts, from the [saved record](#the-saved-record-and-the-audit-export), what became of the changes made with each tool: whether they came through a pull request, passed their checks, broke a check after landing, were reviewed and passed your spot checks. It names what it leaves out and does not rank. **By: Model** counts the same for the models that the commits name, beside the tokens each used according to the usage logs you allowed. Reporting only. |

Progress = (done + ½ × partly) ÷ all tracked items.

## The project page

| Tab | View | Shows |
|---|---|---|
| Work (opens first) | Board | Lanes: ▶ Now (also what was handed to an agent or claimed), ◆ Needs your check (only when a row says “Built … Left: …”), ○ Next, ■ Blocked, ✓ Done (collapsed), with search. Click a card for its details. **Graph** is a switch on this page. |
| Work | Board, Graph | Five steps in a row (Approve, Build, Checks, Review, Merge) with the work in motion on them. See [Graph](#graph-where-the-work-stands). |
| Work | Hand to agent | The work queue: unfinished items that are ready to start, in order, with the ones that cannot be started listed as on hold and why. Approve it once, then hand it to a coding session; afterwards it shows the session's run ledger. See [Hand to agent](#hand-to-agent-give-a-queue-to-a-coding-session). |
| Work | Priorities | Each open item with its goal, rough value and effort, what is missing, and what is in the first release. See [Priorities and first version](#priorities-and-first-version). **Milestones** is a switch on this page where the files name any. |
| Define | Readiness | What the project should have before new work starts, and what is missing. See [Readiness](#readiness). |
| Define | Brief | What a coding agent is told about the project, where each part was read, what is not written down, and whether agents get it. See [Project brief](#project-brief). |
| Define | Goals | Each goal with its success check; says so while none is written down. See [Goals](#goals). |
| Define | Discovery | The target user, problem, evidence, riskiest assumption and cheapest way to try it, from the project's `DISCOVERY.md`. See [Discovery page](#discovery-page). |
| Define | Quality bar | Security, privacy, accessibility and speed checks for the kind of app, and which the project says are done. See [Quality bar](#quality-bar). |
| Define | Decisions and risks | What the project wrote down. See [Decisions and risks](#decisions-and-risks). |
| Define | Design review | The key user flows, the screens of each change and your approval of them. See [Design review](#design-review). |
| Check | Try it | What to try for each goal and item, and your pass or fail. See [Try it](#try-it). |
| Check | Feedback | Open GitHub issues and notes you paste, to be turned into items tied to a goal. See [Feedback](#feedback). |
| Check | Release | What a version holds, the checks before release, a draft of the release notes and how to roll back. See [Release page](#release-page). |
| Check | Operate | Monitoring, backup and incident lines for an app that runs a service, done when you mark them. See [Operate checklist](#operate-checklist). |
| Check | Look back | Lessons you write for a finished milestone, each as a rule to copy into `AGENTS.md`. See [Look back](#look-back). |
| Activity | Landed | What reached the default branch, newest first, and how. See [Landed](#landed-what-reached-the-default-branch). |
| Activity | Timeline | The sidebar's Timeline (under Advanced), for this project. |
| Safety | Spot checks | The landed changes you should look at yourself, and what you said about them. See [Spot checks](#spot-checks). |
| Safety | Guardrails | How the default branch is protected on GitHub, and which scans are on. See [Guardrails](#guardrails). |
| Cost | | Tokens and minutes, the token budget and report exports; with cost tracking on, also dollar amounts, the money budget, spend, a forecast and the latest run's planned and actual cost. It has the cost switches and works whether or not Hand to agent is on. |
| Advanced | Toolchain | Who worked, the tools, what they make and where it lands. See [Toolchain](#toolchain). |
| Advanced | Branches & PRs, Code TODOs | Plain lists. |
| Advanced | Worktrees | Each worktree's state, and guarded cleanup. See [Worktrees and guarded cleanup](#worktrees-and-guarded-cleanup). |

Define and Check mark each page **Required**, **Recommended** or **Optional**, as [docs/specs/project-setup.md](docs/specs/project-setup.md) says.

A view is read when it is shown, not before (see [What is kept, and for how long](#what-is-kept-and-for-how-long)); Hand to agent and Cost read again each time you return to them. What you were composing under Hand to agent, typed under Cost or in a spot check note, or loaded under Landed
stays while the project page is open; opening Settings closes the page. The board's search text stays too. The
Worktrees cleanup ticks, the Toolchain selection and what was opened in Timeline are started afresh on return. Above the tabs, a **Next step** line names the first step still open (answer the questions, close the gaps, add items, hand to agent) with a button for it. What is ready to
hand over stays in that line, and the header links to any worktree with conflicts the app has read.

## What is kept, and for how long

While the app is running and not paused, it looks at every project in the folder by itself, and scans one only when something in it changed:

| Project | Task files and uncommitted changes | GitHub, when "GitHub PRs" is on |
|---|---|---|
| Its page is open, it has an open pull request, a Claude Code session or a runner job under way, or it changed in the last 10 minutes | every 5 seconds | every minute |
| Any other | every 30 seconds | every 5 minutes |
| No commit for 14 days, and no change seen since the app started | every 5 minutes | every 30 minutes |

Commits, branches and worktrees are noticed within about 5 seconds in every project, from the times of git's own files. New
and removed projects are looked for every minute. Your repositories are only read: nothing is fetched by itself. A scan started by a
change on your computer asks GitHub nothing and keeps the last pull requests and issues; when a look at GitHub fails, those
stay too, and the project's page says how old they are. After failures GitHub is asked less often. A project that cannot be
read keeps what was known and says so on its card and its page.

A look at GitHub reads each project's open pull requests with their checks, its issues, who can see it, and its default branch
with its checks. A project page shows whether the default branch is green, and which pull requests were merged and still wait for
that; its card says when checks failed. The checks are those of the 20 most recently updated pull requests. A result that could not be
read says "checks not known", even where it had passed before. When GitHub asks to slow down, or less than a fifth of
one of the account's hourly limits is left, the app stops asking by itself, for all projects, and says until when. **Refresh** on a
project, and pages that read GitHub while you have them open, such as Landed and Live, still ask.

An update leaves the item you have open, and the order and ticks
of a queue you are putting together, as they were: a row that is new is added without a tick.

### The briefing on Home

Two panels say what happened while you were away. They are put together from facts, without AI, and ask GitHub nothing.

- **What moved** has a column for each day (each hour for 24 hours) with the changes that landed in the last 24 hours, 7 days or 30
  days, and lists them per project under *See changes*, from the saved record (see
  [Landed](#landed-what-reached-the-default-branch)). It says which projects were not read, or not read to the end.
- **What is stuck** counts, and lists on a click, failed checks on a default branch or an open pull request, pull requests nobody touched for 7 days, work
  marked in progress in a project where no work was seen for 14 days, and runner jobs that stopped. Blocked items and jobs that wait for
  a decision are under **Needs you**, and are not repeated.

### Ask about a project

A chat panel is on the right of every screen. On a project's page you ask Claude Code about that project; the conversation stays as you move between tabs and projects, until the app closes. It is off until you turn it on for the project. The
panel on every other screen asks about all the projects you turned on, at once, and lets you choose them there. Each message
runs Claude Code once on your account, without tools or a spending limit, with the project's item titles, what is on hold, your survey answers,
what is missing and how to fix it, what GitHub last said about protection, and, in a project's own chat where GitHub lookups are on, its last 30 merged pull requests (number, day and title), so that you can ask it to check the roadmap against them: no code, file contents or costs. A proposed item or answer is saved only when you confirm it. See [docs/specs/chat.md](docs/specs/chat.md).

### The program lead

At the top of Home is the **Program lead**. It always shows two short lists, made by fixed rules and without AI:

- **Start with**: up to three things, in this order: agents and runner jobs that wait for you, failed checks on a default branch, decisions and
  approvals that are P0, P1 or hold up other work, pull requests to review, then the rest. Blocked work is not in it.
- **Worth knowing**: how much of the listed work is done, the project with more than half of what landed, landed changes that need a look, and the project that was quiet the longest.

It can also have an AI write a short note from the two panels of the briefing, only when you ask. That part is off until you turn
it on under *Set up*, where you also tick the projects it may use, one by one, and pick a model (Haiku, Sonnet or Opus). It needs Claude
Code, signed in.

- *Write note…* first shows the exact text the app will send, for the ticked projects Home shows. Nothing is sent until you click *Send and
  write note* under it. The text has project names, titles of changes and pull requests, counts, checks and what is stuck, also of a private project you
  ticked, and no code, files, costs or prompts. A project you did not tick is never in it.
- The text goes to Anthropic through your own Claude Code sign-in and **uses some of your Claude usage**. Claude Code adds details of its own: the date,
  your system, the path of the empty folder it runs in and your account's email address.
- At most 5 notes in 24 hours, failed ones included, each stopped at about $0.25 by Claude Code's own estimate, or after 3 minutes. It never runs by itself.
- The note is plain text, and nothing in the app acts on it. An AI can be wrong, and a title in a repository can mislead it. It is kept in memory only, so
  it is gone when the app quits.
- While "Hide private" is on, a text or note about a private project is not shown, and such a text cannot be sent.

### With the window closed

An icon in the menu bar (the tray on Windows and Linux) shows how many things need you: the number on Home for all
projects. A plus after it, or the words "so far" in its menu, mean that not everything was read. Windows has no room beside the icon, so the number is in the
menu and in the icon's tooltip there.

- The first time you close the window, the app asks whether to keep running. If you close the question, or choose Quit, it
  quits, and asks again the next time. "Keep running when the window is closed" in the icon's menu changes it later.
- **Pause reading by itself** stops the watcher, the list of sessions and the timers of the Live view, until you resume, also after a restart. A
  read under way ends early. What you open or click still reads: Scan, Refresh, Read again, or opening a view.
- **Open at login** is off until you switch it on, and opens the app without its window.
- **Quit** in the menu always quits. Starting the app a second time shows the window that is already there.
- Where the system has no place for the icon, closing the window quits the app. Some Linux desktops take the icon and do not show
  it, so on Linux the question comes at every close until you tick "Keep running when the window is closed" in the menu.
- The Live view asks nothing while the window is hidden.

The pause and the answer about closing are kept in `staying.json` in the app's data folder. If that file is damaged, reading
is paused until you resume.

The folder and the "GitHub PRs" switch are kept in `settings.json` in the app's data folder. If that file is damaged or gone,
GitHub PRs is off until you turn it on again.

What was seen of each repository's pull requests and default branch is kept in the `github-watch` folder beside it, one JSON
file per repository and at most 200, so that an unchanged answer is not sent again and a merge made while the app was closed is noticed. A
file holds the repository's name, pull request numbers, times, commit ids and GitHub's answer tags: no titles, branch names or
people. You can delete the folder after you quit the app.

Timeline, Toolchain, Agents, Landed and Worktrees show what they last read at once, say how old it is, and read again in
the background only when it is due: a scan shows that commits, branches, open pull requests, task items, run logs or uncommitted
files changed, or the answer is older than its lifetime when you return to the view or the window. An uncommitted file
does not make Landed read again, because it cannot change what landed.

| Kept | For how long |
|---|---|
| A view's last answer, in memory | 10 minutes; 2 minutes while the project has an open pull request (Landed also while a listed check is still running) or after a failed read; 30 seconds for Worktrees, which reads only local git |
| GitHub's pull request list and commits, shared by Timeline, Toolchain and Agents, in memory | The same, so the three ask once between them |
| What was derived from a pull request's commits at one head and base commit, and the flags of a merged change's files | On disk until you delete it or newer entries push it out, because neither can change |

**Refresh** and **Read again** always read fresh, and so does switching "GitHub PRs" or scanning another folder. A failed
or partial refresh keeps the older answer on screen and says so; when a scan has seen the repository change since that
answer (commits, branches, task items or uncommitted files), what could be read is shown instead, marked as not complete. Everything in memory is lost when you quit.

The saved answers are one JSON file per repository in the `github-answers` folder of the app's data folder, readable by
your account only, at most 2 MB and 500 entries each and 100 repositories. A file holds commit ids and times, a digest
that recognises a rebased copy of a commit, agent signs and the paths of flagged files: no messages, titles, names,
e-mail addresses or tokens. A damaged file is ignored and written again. **Delete saved GitHub answers**, under "About
the saved record" in Landed, removes them; the record is not touched.

Approving a run, the hand-off, cleanup, exports, the command line and MCP never use any of this: they read at the moment
you ask. Approving reads the task files again, and refuses if a row you approve was edited, finished, put on hold, moved to another section or removed since it was shown. With "GitHub PRs" on, you can approve only once the pull requests have been read. Older Landed changes you loaded stay when the newest page is refreshed in the background, unless more landed
than one page holds. While Landed is read the first time, the saved record is shown, labelled as saved earlier.

## Landed: what reached the default branch

**Landed**, under Activity on a project page, is a record of what actually got in. There is one row per merged pull request, or per commit
that went in without one, newest first. It is read when you open it, again when it is due (see above), and when you press **Read again**.

While "GitHub PRs" is on, the app also saves by itself what landed in the projects checked out here: when the default branch has a new commit, and once more when
that commit's checks have ended. So the saved record and Spot checks know what landed while this page was closed. If the app itself
was closed for long, it reads back up to ten pages; older gaps are named in the export. "Pause reading by itself" stops this too.

Each row says when it landed, how (a pull request number, or straight to the default branch), the checks, the review, signs of a
coding agent, and the work items it cites. Open a row for the rest: whether the account that merged it is the one that opened it
(no account is named), bot reviews, the linked items, risky files or weakened tests, and a link to GitHub.

The counts at the top filter the list: changes, straight to the default branch, failed or missing checks, no review, and no linked item.

### Spot checks

**Safety** on a project page is where you check changes yourself. It is off until you switch it on, per project, and
**Include the last 30 days** adds what landed before that. From then on it
lists every flagged change that lands ("Needs a look", below) and a fixed share of the rest, 10% unless you choose another.

- The share is picked from the commit id, so reading again never changes the pick. A new share counts from when you save it.
- A change with something unread that could have been a flag is listed as "Could not be checked in full", never as fine.
  That includes checks on the merged commit that have not finished. It is listed whatever the share is.
- Open a change for four short questions (what was asked, what changed, was it tried, is anything unexpected), then press
  **Pass** or **Fail**, with a note if you like. If a new flag appears later, or the commit turns out to be part of a larger change,
  it comes back with what you said before.
- Verdicts go into the saved record and its audit export. They are never edited: a new verdict is added and the earlier one
  stays. Nothing is posted to GitHub. Notes are left out of an export wherever titles are.
- **A pass says that you looked, not that the change is correct**, and a sample misses things. The list knows only what the app
  has read; it says so when a period was not read. A commit pushed straight to the default branch is dated by the commit, so one
  made before you switched spot checks on is not listed.

### New project

**Projects, New project** takes you from an empty folder to the files a project should start with.

1. Choose a folder that is a Git repository. For one without Git the app shows the command to run.
2. Answer the questions of [Readiness](#readiness).
3. Say what it is for, who uses it, what it will not do, and at least one goal with how you will know that it works.
4. Read each file exactly as it will be written, then press **Create**: `docs/DESIGN.md`, `GOALS.md`, `RISKS.md`, `DECISIONS.md` with your answers, `AGENTS.md`,
   `prompts/dev-lead.md`, `.gitignore`, `.agentic/project.toml` and an empty `ROADMAP.md`.

- **A file that is there is never changed.** One that does the same under another name, such as `PRD.md`, is kept and used instead. If anything changed since the
  preview, nothing is written.
- If your secrets go into `.env` and Git does not ignore that file, the agent rules and the last page say so.
- Nothing is committed or sent to GitHub. The last page lists what is left for you, such as protecting the default branch.
- What you write goes into the project's files, so in a public repository everyone can read it. The saved record notes which files were created.

### Readiness

**Define, Readiness** answers "Is this project ready?" with one list. Nine things are required: a design document, a success check for every goal, the
kind of app, the tools it depends on, the data it keeps, where secrets are kept, rules for coding agents, tests on every pull request, and a protected
default branch when it is on GitHub. Risks, decisions, reviewers, GitHub's scans, a licence and a lead prompt are recommended.

- Each one is **Met**, **Missing** or **Not checked**, with what to do. "Not checked" never counts as met.
- **Answer the questions** asks what the files cannot say: the kind of app and where it runs, whether it needs other programs, what data it keeps and
  where secrets are kept. With personal data or payments it also asks how that is protected and who may see it. You pick an answer or write your
  own, one question at a time, and can skip, stop and change answers. **Next** saves a changed answer; going back or closing asks first. Before the first question a notice says that projects built this way
  generally use more tokens.
- **Programs it needs.** Name a command (`gh`), an app (Blender) or a server from `.mcp.json`; some usual names, such as "GitHub CLI", are known too. The
  app looks whether each is on this computer and runs none of them. One it cannot find is "not checked", since it may go by another name. Apps are looked for on
  macOS only; on Windows and Linux only programs on the search path can be found. Those listed under `[[tools]]` in `.agentic/project.toml` count as well. Named
  programs show here, not under Toolchain.
- **Optional programs.** Write "optional" after a name ("OBS Studio optional"): it is looked for as well, but never holds the project back.
- **Documents.** For a project of notes, plans or decisions, choose "Documents or decisions, no app". It is not asked where it runs, and tests on pull
  requests are set aside. Everything else still applies. Choose another kind to have them back.
- **Fill the gaps**, for a project under way, sorts what is missing by who can put it right. **Could not be checked:** required needs the app could not tell, with a button that opens the question behind each. **Files the app can draft:** pick from the design document,
  goals, risks, decisions, `AGENTS.md`, the lead prompt, `.gitignore` and, where no work items were found, a roadmap; answer only what those files need, read each one, then press **Write** and say yes: the app first says that it does not commit or push, and that a pull request is usually needed. The rules are
  those of [New project](#new-project): a file that is there is never changed, and nothing is committed or sent to GitHub. **Only you can do:** the settings on GitHub, with their steps,
  programs to install and a licence. **Work for an agent:** items such as a workflow that runs the tests, to copy into your roadmap or to [add from here](#change-and-add-items). What is "not checked" is not
  offered.
- A recommended thing can be **set aside** with a reason, and taken back. A required one cannot.
- Answers and reasons go into the [saved record](#the-saved-record-and-the-audit-export): a later one is added and the earlier one stays. Answering
  writes nothing into the project; [New project](#new-project) and Fill the gaps put your answers into the files they create, which you see first. **An answer says what you decided, not that the code does it.** Under Hide private they are hidden. They
  belong to the repository they were given for: a renamed one, or another one in the same folder, is asked again.
- **The app looks whether a thing is there, not whether it is any good.** It reads files and asks Git; with "GitHub PRs" on it also asks GitHub
  what Guardrails asks. It changes nothing in the project.
- A project's card says how many required things its files show to be missing. Branch protection is not in that count: GitHub is asked only when
  you open the view.

### Change and add items

**Edit items**, on a project's board, is off until you turn it on for that project. With it on, in the desktop app:

- **Change an item.** Open its card and pick another state or priority, or press **Change the text** or **Change the check** (its "Done when"). **Answer a decision** under Define, Decisions and risks. **Add items** on the
  board, from Fill the gaps, or from what an AI tool suggested: one on each line, in the file and section you pick.
- **Change the direction.** Under Plan: a goal or its success check in **Goals**, and what the project will not do in **Brief**. Adding or taking out a goal, and what it is for
  and who uses it, are changed in the file.
- **New items can wait for others.** Under **Wait for**, pick unfinished items that have to be done first. `depends on …` is then written at the
  end of each new line. An item is left out of that list when no short name would mean it alone.
- **You see the change first**: the lines that go and the lines that come, in their file. Nothing is written until you press **Save the change**.
- **One change at a time, and only that.** The rest of the file stays as it was. If the file changed since the preview, or another item would read
  differently afterwards, nothing is written and the app says why. An answer in a list gets the date and "the owner"; in a table they go into its date and by columns, where it has them.
- The state of checkboxes and of rows in a table with a Status column can be changed, the priority of rows in other tables too. What the app cannot write so that it reads it back the same, it leaves to you: for example a text that goes on over more than one line.
  New words cannot change an item's id, state or priority, or what other items of the project wait for. A row in another project that names the item by its text (`depends on Shop: Sell bread`) is not checked: change it too, or it no longer waits. An approval of a run goes by an item's words: approve again after you change them. "Blocked" comes
  from an item's words, so it is changed in the file. Issues, specs and code TODOs are not changed here.
- **Nothing is committed or sent to GitHub.** You commit the change yourself. Each save is noted in the
  [saved record](#the-saved-record-and-the-audit-export).
- **New items wait** while something [required](#readiness) is missing or not checked. The default branch counts only once GitHub said that it is not protected. Work that is there can go on. In a project that has items, you can set the wait
  aside with a reason, and take that back. The app cannot stop anyone from writing a row into the file themselves: an item in progress in a project where something
  required is missing says that it was started before the project was ready.

### Guardrails

**Safety, Guardrails** asks GitHub seven questions about a project: is the default branch protected, is a pull request required, are
checks required (and which), is nobody allowed around the rules, does GitHub look for secrets, are pushes with a secret stopped, and
are there alerts for unsafe dependencies. "Yes" is always the safe answer.

- If the `gh` login on this computer can get around the rules, or is an administrator who can change them, that is said first: an
  agent that uses the login can do the same.
- For each "no" there are the steps to fix it and a button that opens the settings page. **The app only reads**: you change settings
  on GitHub.
- What GitHub refuses, or shows only to administrators, is "Unknown", never yes or no.
- It is read when you open the view, with "GitHub PRs" on. When a known answer changes, one line is added to the saved record, and
  the view and the audit export list it. A change made and undone between two reads is not seen.
- A "yes" says that the setting is on, not that the checks are good ones.

### Status report

**Export status report** in **Landed** (one project) and on each group of the Program page writes Markdown into the `exports` folder: progress and goals,
what landed, spot checks, work in progress, stuck or held work, decisions and risks.

- You choose the days. They apply to what landed, spot checks and closed decisions and risks. Everything else is as the app last read it.
- Each section says its period and its gaps, for example a time when GitHub was not read.
- It has the projects' names. Other texts of a repository that is not confirmed public are left out unless you share its item text.
- Spend and budget are left out unless you tick **Include spend and budget**, which is offered for a group with cost tracking on.
- It lists records. It does not judge the work or predict a date. The file is not encrypted, and deleting the cost records deletes it too.

### The saved record and the audit export

Each time the list is read, by you or by the app itself, what it shows is saved on this computer, so it stays after GitHub's list has moved on. A line in the
view says how many changes are saved and since when. **Saved record** lists all of them with later corrections, your spot checks and
your run approvals, and works offline. **Sessions** lists the coding sessions you started from the app (see
[Sessions started from the app](#sessions-started-from-the-app)).

- One file per project, in the `record` folder of the app's data folder. Lines are only ever added. It holds titles, numbers,
  commit ids, checks, reviews, linked item ids, agent signs, the models that commits name, approvals, sessions started from the app, changes to the guardrails, your answers about the project, the values you record for goals, the Operate checklist you switched on with your marks and their notes, the lessons of finished milestones, your spot checks with their notes, which checks you marked as passed or failed (id and a digest of the check, not its text), and which items, goals and sections you
  changed or added from the app (file, line, id and what was set, not the text):
  no prompts, descriptions or file contents. The app adds no money or account names; your notes, answers, goal values, Operate notes and lessons are kept as you typed them.
- **It is not tamper-proof**: anyone who can use your computer account can edit it. It is one computer's copy and knows only what
  was read while the app was running.
- The app never deletes it. To delete it, quit the app and delete the file (and the `.lock` file beside it) by hand; the view
  shows where it is. Run approvals are copied into a new record from the `runs` folder of the data folder, so delete those run
  records too if they should not come back.
- **Export audit record** writes Markdown or CSV for a range of days into the `audit-exports` folder, not encrypted. The file
  lists its gaps: history older than the record, periods never read, damaged lines and facts not checked. Titles, and your answers in words, of private,
  internal and unknown-visibility repositories are left out unless item sharing is on for the project; branch names and item ids
  stay. Titles are also left out when the record holds reads of a different repository address than the folder has now.

### Sessions started from the app

Every button that starts a coding session (Open in, Plan next, a worktree's button and Hand to agent) adds one line to the saved
record: when, which tool, the commit and branch it started from, the item, and a SHA-256 of the prompt and of the hand-off. The
prompt itself is not kept. A start that failed is recorded as failed, also when macOS
does not let the app open Terminal; on Windows and Linux the app sees only whether the terminal program itself started. **Sessions** in Landed lists them, with the changes that came out of them.

- The prompt or hand-off asks the session to put a line such as `Oratio-Run: 0123456789abcdef` in its pull request. A landed change
  with that line is tied to the session. The id is random and says nothing about the project.
- Without the line, a change that names an item of the session and landed after it is shown as **inferred**, never as certain.
- The line proves nothing: a session can leave it out, and anyone can type it.
- The app sees that a window opened, not what happened in it. Claude Code also gets a session id from the app; the other
  tools get none. Copy prompt, sessions started elsewhere and the lead runner's jobs are not recorded.

### What Landed checks

- **Needs a look**: reached the default branch without a pull request into it, checks failed, a check failed on the merged commit,
  checks were cancelled, no checks ran, or a changed file that edits a build or check
  file, removes tests or skips them.
- **Stated, not flagged**: no review and no linked item. Someone working alone has no second reviewer. Reviews by people and by
  bots are kept apart, and a bot's approval is not a person's. Pull requests from Dependabot and Renovate are listed and labelled.
- **Checks** are those of the pull request's last commit, so they ran before the merge; a failure on the commit that reached the
  default branch is reported beside them. Without a pull request they are the commit's own.
- **Cancelled** runs are said as cancelled, never as passed. If the app cannot read every conclusion, it says failed.
- **Reviews** given after the merge do not count.
- **Work items** are matched by an item's id in the title, description or commit messages, or by an item that cites the pull request.
  Descriptions are read for that and for agent signs, then dropped. For Dependabot and Renovate only titles are matched, because
  their descriptions repeat other projects' release notes.

**What "Not checked" means**: the app could not read it, so it says neither good nor bad. GitHub lookups are off, there is no
github.com remote, `gh` is missing or not signed in, GitHub's rate limit was reached, an answer was cut short, or the files of that
row have not been read yet. A count shows `?` when nothing was found but some rows could not be checked. Without GitHub, the list is
the first-parent commits of the default branch as your clone last fetched them.

**Limits**

- It lists the most recent changes and says how many and how far back; **Load older changes** reads further. It is not an audit of
  the whole history, and the saved record holds only what was read.
- Checks are as GitHub reports them now, not as they were at merge time.
- File checks are read for the newest 12 rows, and for others when you open them, so risky files are flagged only on rows checked.
  Only the first 100 files of a change are read. The file rules are broad and can flag a harmless edit.
- "Straight to the default branch" relies on GitHub linking commits to pull requests; a late link reads the same way.
- A bare citation such as "#12" in an item can match the wrong thing if it meant another repository; "owner/name#12" does not.

**Privacy**: with **Hide private** on, titles, branch names, item text and file names are masked for private, internal and
unknown-visibility repositories, and the GitHub link is withheld. Item ids and pull request numbers stay. The view is in the app
window only: it is not part of MCP or the command line, and its only export is the audit record. It reads with `git`, one `gh api graphql` query per page and a
bounded number of `gh api --method GET` calls; it fetches and writes nothing.

## Graph: where the work stands

**Graph**, under Work, shows five steps that stay where they are, and the project's work on them. It changes by itself when a
branch, a pull request, its checks, a Claude Code session or a runner job does.

| Step | What stands on it |
|---|---|
| Approve | An item that is ready to start or waits for another item, and a queued runner job |
| Build | A branch, a session or a draft pull request, and a runner job that is launching or building |
| Checks | An open pull request with checks running or failed |
| Review | An open pull request whose checks passed, were all skipped, or do not exist. The app does not read whether someone approved it. |
| Merge | Merged, and the default branch is not known to be green with it yet |

- Click a step's name for what repeats there, what stops it, which tool does the work and with which model, for the lead
  runner and for a session you started. Click a card for the same about that work, where the app has it from, and a button to
  its item, pull request or branch. A runner job's panel also says what it used of its attempts, turns, tokens and minutes. A session's model
  comes from its usage log, once you allow that for the project under Cost. What the app does not have reads "not known".
- A card says what its item waits for and what finishing it unblocks, where a row [names it](#roadmapmd-format). The same two lists are in the
  card's panel and in the item's own window, each a link to the other item.
- The app works a place out; nothing reports it. Each card lists what it was worked out from. When two sources disagree, the
  one further along wins and the card names both.
- Work is tied to an item by a pull request number in the item, by the item's id (such as `Q54`) as a whole word in a pull
  request's title or a branch's name, or by an agent's or the runner's branch (`claude/…`, `queue/…`) named with the item's words. A session is tied through its worktree's
  branch. A merged pull request is tied by its number alone. Everything else is under **Not linked**.
- A pull request whose checks were not read stands between Build and Checks. A runner job that stopped stands at the step where it
  stopped, and its line says so. With a runner from an older version it is under **Step not known**. A runner job without a pull request is never tied to an item.
- Lines above the graph say what is off, was not read or could not be read, and how much was left out: items on hold for
  another reason than waiting for an item, and branches tied to no item without a commit in two weeks.

## Hand to agent: give a queue to a coding session

**Hand to agent**, under Work, turns "what is left" into one decision. It is off for every project until you turn it on.

1. **Queue.** Unfinished roadmap and backlog items, in file order with dependencies first (`depends on …`). Left out, and
   listed as **on hold** with the reason: blocked rows, rows that cite an open question, work that needs a person or an
   account (certificates, legal, manual device tests, interviews), items that wait on one of those, and items already
   claimed by an open or draft pull request or an agent-named branch. Reorder with the arrows, tick what to include, or
   select the top N.
   Across projects: when both are in the same programme, `depends on <project>: <item text>` holds an item until that
   item in the other project is done.
2. **Approve.** One click writes the approved queue to this app's data folder (never into the project) and opens your AI
   tool in a terminal in the project, with a fixed prompt that names the project's own lead prompt file (for example
   `prompts/dev-lead.md`, never a run log such as `DEVLEAD_RUN.md`) and the queue file. The file gives the
   [project brief](#project-brief) before the queue. The text of each item is inside delimited data blocks in the file, not in the
   prompt, and the session is told to treat it as data and to stop if a tracker row no longer matches. Optional time and
   dollar limits are written into the file as a request: the app cannot enforce them. With no lead prompt in the project the session gets a plain
   fallback instruction, and the view offers a generic, tool-neutral **starter lead prompt** to read, copy, or (on your click) write
   to `prompts/dev-lead.md`, never over an existing file.
3. **Progress.** The view reads the run ledger the session keeps (a Markdown file with a `Status:` line and a table with a
   status column; found by file name such as `*_RUN.md`, or set by path), shows each item's state and pull request with
   its live state from `gh`, and flags a ledger that is behind (its pull request already merged) and approved rows that
   changed since approval. A ledger it cannot read is shown as a link, never guessed at.

The app starts nothing unattended and changes a project only on your click: the writes listed under
[Safety model](#safety-model). The session runs under your own login and approval prompts. Cleanup goes through
[worktree-core](https://github.com/oratiostudio/worktree-explorer)'s checks (see below); broader pruning is still
[worktree-explorer](https://github.com/oratiostudio/worktree-explorer)'s job. Design notes: [docs/RUNNER_DESIGN.md](docs/RUNNER_DESIGN.md).

## Done when

An item can say how you will know that it is done. The app reads it from the tracker, and the first of these that says something stands:

- a table column "Done when" (also "Acceptance", "Acceptance check" or "Acceptance criteria"). In a row with more cells than its
  table, nothing says which one is the check, so none is read. Where the check stands in the first two columns, the row is named by its
  id and a later column whose name says so: Task, Item, Feature, Story, User story, Ticket, Requirement, Deliverable, Work, Action,
  Title, Name, Description, Summary or What, also together, as in "Task description". Other columns, such as Notes or Sprint, do not
  name it;
- `(done when: …)` in the row, as `(due: …)` is written. Brackets inside are counted, but not those between backticks, so
  `(done when: the export (CSV) opens)` is whole. One that is never closed goes to the end of its line or cell and ends in "…". One that
  starts between backticks is only quoted;
- a line that starts with `Done when:`, with or without a bullet, indented below a list row. Only that line is read. It belongs to the
  row it is nested in and is no item of its own; a checkbox that is nested in no item is an item like any other.

A check is at most 300 characters. The app shows it beside the item and not in its title, and its words say nothing about the item: "no P0
is open" in a check gives no priority, and "blocked" there blocks nothing. It shows on the item's card and page and in the queue you
approve, goes into the hand-off file and the item's prompt, and is `doneWhen` in the MCP tools that return the item. An approval in the
app is refused when the check changed since you saw it. So it is by the lead runner, and a job it already has then waits for you. The agent is asked to add a "Done when" part to its pull request: the check, or the one it used where the item has
none, and how it was tried. For a repository that is not public and not shared, the check is left out: a session is told the file and line to
read it at. So is a prompt copied for a repository that is not checked out. **Add items** can write one for a new item.

## Project brief

A session that starts with one task does not know what the product is for. **Brief**, under Define, shows what the app tells it:

| Part | Read from |
|---|---|
| What it is for, who uses it, what it will not do | The sections of the design documents ([Readiness](#readiness) looks for the same ones: `DESIGN.md`, `PRD.md`, `SPEC.md`, `PRODUCT.md`) whose headings say so |
| Goals and their success checks | The goals files ([Goals](#goals)) |
| Open decisions and open risks | The decision and risk logs ([Decisions and risks](#decisions-and-risks)); closed ones are left out |

A part that is not written down is named as missing. Where the document has text but no heading that clearly names the part, the brief says that it could not be told, and which file to read. To change the brief, change the files: the app keeps no copy to edit. With [Edit items](#change-and-add-items) on, you can change goals and what the project will not do from the app, which writes them into those files.

- **Hand to agent** writes it in full into the hand-off file, before the queue. The approved run's record keeps it, so that the file can be written again as it was.
- **An item, a branch, a worktree and Plan next** carry a short form in the prompt: the task comes first, then the brief, then the request for the
  [session's line](#sessions-started-from-the-app). When there is not enough room, the brief is shortened, never the task.
- **Copy prompt** copies the same text, without the session's line.
- **MCP** has `get_brief`.

"Preview exactly what the agent receives" shows the text before you start. Text from the files stands between data marks, and the session is
told that it is data, not an instruction. Long texts and lists are shortened and say so.

A repository that is private, internal or of unknown visibility passes on no text of its brief unless you share it (the switch is on the Brief
view too). The session is then told that the brief is withheld, and which files to read. For a repository that is not checked out, only
its goals, decisions and risks are read; the rest is named as not checked.

## Discovery page

**Discovery**, under Define, shows what you know before you build: the **target user**, the **problem**, the **evidence**, the **riskiest
assumption** and the **cheapest way to try it**. It is read from `DISCOVERY.md`, or else `docs/DISCOVERY.md`: the text below a heading of
that name, starting with `#` (a few other words work too, such as "Audience" or "Smallest test"). Code blocks and comments are not read. A part without a
heading or without text is named as missing, and the page offers a [template](crates/project-core/src/discovery_template.md) to copy.

The page only reads: create and change the file yourself. A link is not followed, and a file over 200 KB or one that is not text is not
read. Each part shows at most 2000 characters. The app does not send the page to a coding agent, in hand-offs, prompts, MCP answers or
exports.

## Design review

**Design review**, under Define, shows the project's **key user flows** and the **screens of each change**, which you can approve.

- **Flows** are read from `docs/FLOWS.md`: each `## ` heading is a flow, with a line `Who:`, a line `Goal:` and numbered steps below it. What is
  missing is named, other text is said to be there but not shown, and the page offers a [template](crates/project-core/src/flows_template.md) to copy.
- **Screens** are PNG images that you or your agent put into `docs/screens/<item id>/`, such as `docs/screens/CA8/board.png`. A change has at most 10, each
  at most 3 MB and 40 million pixels, and 80 million together. The app takes no screenshots, and it follows no link.
- **Approval** is for the images as you saw them. When one is changed, renamed, added or taken away, the change needs approval again. You can
  withdraw it. While a file in the folder cannot be shown, the change cannot be approved. Approvals are lines in the project's saved record in the
  app's data folder; nothing is written into the project. The audit export does not list them yet.

An approval starts, blocks and merges nothing. The page is not sent to a coding agent, and under Hide private no text and no image is shown.

## Quality bar

**Quality bar**, under Define, shows a short list of **security**, **privacy**, **accessibility** and **speed** checks for the kind of app you
picked in Readiness (website, phone app, desktop app or game, service or library, or documents only). **The app runs none of them.** A tick
is what your `QUALITY.md`, or else `docs/QUALITY.md`, says, in this form:

```
- [x] WEB-SEC1: tried with curl
- [ ] WEB-SEC2
```

The page offers a template to copy, names a missing file and every check that is not ticked, and only reads. It is not sent to a coding
agent, and under Hide private the notes are hidden.

## Try it

**Try it**, under Check, lists what to try for each goal and item: the goal's success check and the item's "Done when", as the project's files say
them. Where none is written down, the page says so. Try it yourself, then press **Passed** or **Failed**; press it again to take it back.

- **A mark is for the words of the check.** When the check changes, the page asks you to try it again. A check that the app shows cut off cannot be marked.
- **A fail can become a new item.** With "Edit items" on, **Add an item to fix this** opens Add items with the text filled in, and you see
  the change before it is saved. With it off, the page gives you the text to copy.
- **Marks are kept in the app**, as lines in the project's saved record. Nothing is written into the project for a mark, and a mark
  finishes, starts and blocks nothing. The audit export does not list marks.

The marks are not sent to a coding agent, and under Hide private the texts are hidden and nothing can be marked.

## Feedback

**Feedback**, under Check, shows the project's open GitHub issues and what you paste: a message from a user, a note from a call. Choose a goal and
press **Make an item**.

- **The item goes through Add items.** With "Edit items" on, you see the change before it is saved. With it off, the page gives you the text to copy.
- **Issues are read with `gh`** when you open the page or press **Read the issues again**, only while "GitHub PRs" is on: the 50 newest open ones.
  Nothing is written to GitHub.
- **Pasted notes are kept in the app**, in `feedback.json` in its data folder, until you press **Remove**: at most 50 in a project, 2000 characters each.
  They go by the project's folder, so after you move or rename it they are no longer shown, but stay in that file.
- **Anyone can write an issue.** Its words are shown as plain text. In the item, brackets, links and other signs are taken out, so that a title cannot add
  a goal, a check or something to wait for. A title that would still mean more, such as one with "blocked", is left out and the item only names the issue.

The page is not sent to a coding agent; an item you add is read by agents like any other. Under Hide private the texts are hidden.

## Release page

**Release**, under Check, shows one version at a time: the **first release** (the rows above the cut line) or a **milestone**, as your files say it.

- **What it holds and the checks before release:** the open and done items, your Try it marks on them, and the Quality bar ticks of the project.
  **The app runs none of the checks** and does not say whether to release.
- **Release notes** are a draft from the titles of the done items, to copy and rewrite.
- **How to roll back** is read from `ROLLBACK.md`, or else `docs/ROLLBACK.md`. Without one the page offers a
  [template](crates/project-core/src/rollback_template.md).

The page only reads: the app releases, tags, publishes and rolls back nothing. It is not sent to a coding agent, and under Hide private
the project's text is hidden.

## Operate checklist

**Operate**, under Check, is for a project whose app runs a service. Tick **Runs a service** to see nine lines on monitoring, backup and incidents;
it is off until you do. A line says **Not done** until you mark it, with a short note if you like, and you can take the mark back.
**The app checks none of them** and asks no service. **Make an item** turns a missing line into a work item through Add items, or shows the text
to copy while “Edit items” is off.

Marks are kept in the app's data folder, not in the project, and are not sent to a coding agent. Under Hide private your notes are hidden.

## Look back

**Look back**, under Check, lists the milestones your files name and which are finished: every item done. For a finished one you write lessons,
one line of at most 200 characters each, up to 20 per milestone, and you can take one back.

**You copy a rule by hand.** Each lesson is shown as a Markdown list line, to copy into the project's `AGENTS.md`. The app does not add it, and
writes nothing into the project. The page says whether that exact line is in the root `AGENTS.md` of the folder, which it only reads.

Lessons are kept in the app's data folder and are not sent to a coding agent; a rule you copy into `AGENTS.md` is read by agents like the rest
of that file. Under Hide private the milestones and lessons are hidden.

## Guidance notes

A note tells a coding agent how to work while it works: a **correction**, **do this next** or **stop this**. Write one under Define, Brief
(for the project) or on an item's page (for that item). A note has at most 1000 characters. It steers the work within what you approved: it
approves no item, lifts no rule of the project and gives no permission, and the agent is told so.

- **Where an agent gets it.** A session you start from the app is given the open notes: in the hand-off file in the section "Notes from the
  owner", or in the prompt after the task. Where the prompt has too little room, the brief is shortened first; then whole notes are left out
  and counted. A running agent reads them over MCP with `get_guidance`, and the tools it works from say how many are open. The app cannot
  tell whether an agent has read a note.
- **Private repositories.** For a repository that is private, internal or of unknown visibility and not shared, an agent gets only the number
  and kinds of the open notes, never their text or item. A worktree gets the text only where the
  main checkout's project file or GitHub says that the repository is public, or the main checkout is shared: a branch cannot open the notes
  by itself. Where the repository is bare or its git folder stands elsewhere (a submodule, for example), the app cannot be sure
  to find the main checkout, so only sharing the worktree opens them.
- **Where they are kept.** In `guidance.json` in the app's data folder, readable by you alone on Unix. Nothing is written into a project.
  Every worktree of a repository has the same notes, except where its git folder stands elsewhere (`git init --separate-git-dir`): there the checkout and its worktrees have their own. A
  repository that is not checked out has none.
- **How long.** An open note stays until you mark it done or delete it; a project has at most 20. Of the finished ones the newest 50 per
  project are kept and older ones are dropped. **Delete** removes a note at once; to delete all of them, quit the app and delete the file.
  A hand-off file and run record already written keep what the session was given then.

Only the desktop app writes notes. No MCP tool can write, change or finish one.

## Cloud agents and fetching

Under **Advanced, Branches & PRs**:

- **Under way in draft pull requests** lists open drafts with the items they are for. A cloud agent does not work on this computer, so this is
  how its work shows before it is done. "Not here" means that the folder has no branch of that name. The hand-off tells an agent that it may
  open a draft early; the app opens none.
- **Fetch from GitHub** downloads what is new, so that "behind the default branch" is up to date. It runs only when you click it, or **Refresh** on the project's page while GitHub lookups are on. It changes none
  of your branches, tags or files, only git's record of the branches on GitHub (`refs/remotes/origin/`). It then reads the project again.
- It works for an `origin` on github.com, over https, with the sign-in of the `gh` command where one is needed. Branches that were deleted on
  GitHub stay, and one of the lead runner keeps its item on hold until you run `git fetch --prune`. Full rules and limits: [docs/specs/companion.md](docs/specs/companion.md), section 17.
- **Pull from GitHub** (also in the warning on a project page whose default branch is behind) fetches, lists the incoming commits, and on a
  second click fast-forwards the branch checked out there. It changes your files. It refuses, and says why, when you have uncommitted changes,
  your branch has its own commits, a coding agent is working in the folder, or the project uses git filters such as Git LFS. It never merges,
  rebases, stashes or forces. Git hooks do not run. Agents are not found on every computer (on Windows, only Claude Code is): the preview
  then says so, and you close them first.

## Lead runner (`project-runner`)

A separate binary that is meant to take an approved item to a pull request, follow it, and start the next one after you merge
and the default branch is green. Design: [docs/specs/lead-runner.md](docs/specs/lead-runner.md). It never merges.

**What works today, and what does not.**

- **`project-runner run` works through the items you approved** ([below](#start-it)), one agent at a time, until you stop it. No other command
  starts an agent or writes to a repository.
- **It has only been tested with stand-ins** for the agent and GitHub. Try it on a repository you can afford to lose first.
- **The agent adapters have not been run against real tools.** Claude Code's flags were checked against its help and
  documentation but no session was run; the Codex and ACP adapters have only met fake programs.
- **The GitHub calls have not been run against real GitHub.**

It is not in the release downloads. Build it with `cargo build --release -p project-runner`. It uses `git` and the `gh` command.

| Command | What it does |
|---|---|
| `project-runner status`, `jobs` | Whether it is on, with which repositories and pauses; its jobs |
| `project-runner approve owner/name` | Lists the unfinished items on the default branch; with an item id, shows it and queues it once you confirm ([below](#approve-an-item)) |
| `project-runner token set`, `status`, `delete` | Stores the GitHub token (read from standard input), says whether one is stored, deletes it |
| `project-runner check owner/name` | Reads from GitHub whether a job could start there, and which gaps it finds in the review path would keep auto-merge off (not every auto-merge condition) |
| `project-runner run` | Works through the approved items and answers the app, until Ctrl-C ([below](#start-it)) |
| `project-runner serve` | Only answers the app, over a local socket (a named pipe on Windows), until you stop it. It starts no agent |
| `project-runner stop`, `resume` | Sets and lifts the global stop; works with the runner on or off |
| `project-runner export` | Rewrites the runner's ledger files in the app's data folder |

### Turn it on

It is off unless you write `runner.json` in the app's data folder yourself; nothing creates that file. The app's Settings page
changes only its `limits`, when you click Save, and rewrites the file's layout. The folder is
`~/Library/Application Support/dev.project-explorer.app` on macOS, `$XDG_DATA_HOME/dev.project-explorer.app` (by default
`~/.local/share/...`) on Linux and `%APPDATA%\dev.project-explorer.app` on Windows. The smallest file that turns it on for a repository:

```json
{ "enabled": true, "repositories": ["owner/name"] }
```

| Key | Meaning |
|---|---|
| `enabled`, `repositories` | The switch and the allow-list (at most 100) |
| `limits` | Per job, over every attempt and further turn: `tokens` (default 2000000), `usd` (10, an estimate), `turns` (100), `minutes` (60). None can be switched off |
| `acknowledged` | Workflow jobs whose exposure you accept, per repository: `{"owner/name": ["ci.yml:audit"]}` |
| `pull_request_checks` | Required checks that only run on pull requests: `{"owner/name": ["e2e"]}` |
| `reviewers` | The account whose review comments start a further turn: `{"owner/name": "login"}`. Do not name the token's own account. Anyone with write access to the repository can edit those comments |
| `auto_merge` | Lets the runner ask GitHub to auto-merge, per repository (below) |
| `run` | What `project-runner run` needs from you ([below](#start-it)) |

Every repository named in another key must be in `repositories`. An unknown key, a bad value or a file over 64 KiB means off.
The last six keys are optional.

### Token and protections you set up

You create the token; the runner never does. Pipe it into `project-runner token set` from a password manager's command line
tool. It is kept in the OS keychain (service `project-explorer-runner`; without a keychain service nothing can start). The
design asks for a token limited to the listed repositories, with write access to contents and pull requests, read access to
checks, and no administration or workflow permission. GitHub offers no permission for checks on fine-grained tokens, so expect one to work on public repositories only. The runner does not check the token's scopes, and the exact set it needs
is unconfirmed until it is run against real GitHub. It also reads commit statuses, workflow files, rulesets and environments, and,
for the log of a failed check, needs read access to Actions.

`project-runner check` refuses a repository when something it needs cannot be read, and unless:

- it is listed and a token is stored;
- its default branch requires at least one check (ruleset or branch protection), and one of them has run on the latest commit;
- every job of a workflow that a push or pull request could start (any trigger but a schedule, a dispatch, a release or a
  workflow call counts), and that has a secret, a write permission, unstated
  permissions, a non-standard runner, a reusable workflow or something unreadable, is either listed in `acknowledged` or waits
  in an environment with required reviewers.

Before you let it run anything, require a review on the default branch and code-owner review for `.github/`, `AGENTS.md`,
`CLAUDE.md`, `prompts/`, `.claude/`, `.mcp.json`, `.codex/` and `.cursor/`. The runner's check does not require either for a
job to start; they are your barrier against an agent that is not contained.

### Start it

`project-runner run` starts nothing until `runner.json` also has a `run` part:

```json
"run": { "commit_name": "Runner", "commit_email": "you@example.com", "not_contained": true, "model": "sonnet", "turn_minutes": 30 }
```

| Key | Meaning |
|---|---|
| `commit_name`, `commit_email` | Written into every commit of the runner, so anyone who can see the repository can read them |
| `not_contained` | Must be `true`. You accept that no operating system sandbox holds the agent, only Claude Code's own permissions ([SECURITY.md](SECURITY.md#the-lead-runner-project-runner)) |
| `model` | Optional. Without it Claude Code uses its own default |
| `turn_minutes` | Optional, 60 by default: the longest one agent turn may take. The limits of the job hold as well |

It also needs a stored token, `gh` signed in, and Claude Code signed in; the agent's work counts toward your Claude usage. Between two
jobs it asks GitHub for news of each repository about once a minute, and picks up what you approve within a minute or two. While an agent works it does nothing else, except that it
answers the app like `serve`. It prints each step of a job. Only one of `run` and `serve` can run at a time. The computer has to stay awake.

**Ctrl-C** ends a running agent, parks its job and then ends the command. A clone or push that is under way is finished first, which can take
minutes. Turning the runner off in `runner.json` does the same. A parked job without a pull request can be started again with **Retry** in the app, while `run` or `serve` runs. One that already has an open pull request is not started again: finish, merge or close that pull request yourself.

**If the command is killed or crashes** on macOS or Linux, the agent may go on by itself, without the runner's limits and out of reach of the global stop, until it ends or you end it. The
next `run` notices the lost job about five minutes after the last sign of it, once nothing runs in its worktree any more. On Windows the agent ends with the command, but the lost job is not noticed.

**When a required check fails** on a version the runner pushed, the agent gets one further turn for it, with the end of the job's log if the check is a GitHub Actions job. A
job gets at most four further turns in all, review comments included. After that, or after a turn that changed nothing, it needs your decision. The log is cleaned, cut to a few
thousand characters and not kept by the runner, but Claude Code may keep it in its own session files.

### Approve an item

Approval needs the runner on, the repository in `repositories` and a stored token. The item and the dev-lead prompt
(`prompts/dev-lead.md`) are read from the default branch on GitHub, not from your checkout.

- **In the app:** on the **Live** tab, open **Approve an item**, choose the repository and task list file (`ROADMAP.md` by
  default), **Read items**, **Approve…**, then **Approve and queue**. `project-runner run` or `serve` must be running.
- **On the command line:** `project-runner approve owner/name` lists the items; `project-runner approve owner/name i3` shows
  one and asks you to type `approve`. It refuses without a terminal. Add `--file path.md` for another tracker.

The approval records a SHA-256 of the item with its file, and of the prompt. If the item or the prompt changed since you
read it, approving is refused; if it changes later, the job waits for your decision. What you are shown is what is
bound and what the agent is given: the whole row as the file has it (every cell of a table row, its status too, or a list row with the
lines its text goes on in) and its ["Done when"](#done-when) check. Other lines under the row are neither. A row longer than 240
characters, a check longer than 300, or hidden or invisible characters in either cannot be approved. An approval made by a version that
showed only part of a row no longer counts: its job waits, and you stop that job and approve the item again. Only the first 100 unfinished items
of a file are listed. An item with a job that is not done cannot be approved twice. Each approval is in the audit log.

### What it may write

The limit is set in [AGENTS.md](AGENTS.md). Only `project-runner run` reaches the repository and GitHub parts.

- **In the app's data folder:** its database (`runner.db`), its own clones and job worktrees, scratch and lock files, ledger
  files, the socket's `control/` folder, `stop` and `paused/` files. Never a checkout you work in.
- **In those clones:** clone and fetch, add job worktrees on `queue/` branches, commit what the agent left, and remove finished
  worktrees and branches through `worktree-core`.
- **The agent** edits files in its job's worktree. It is given no token of the runner's and may not push. `AGENTS.md` allows it
  some git and owner-allowed commands; the merge loop gives it no shell at all.
- **On GitHub:** push the job's `queue/` branch (never another, never forced, never one that changes `.github/workflows/` or
  `.github/actions/`), open its pull request against the default branch, and, only where you turned it on, turn auto-merge on
  and off. It never merges, comments or labels.
- **In the OS keychain:** the token you store.

### Controls and audit log

The app's **Live** tab works while `project-runner run` or `serve` runs. **Stop all** sets the global stop and **Undo Stop all**
lifts it: while it is set, no agent turn starts and a running one is ended and its job parked. **Pause** holds one repository
(a running turn finishes) and **Resume** releases it. **Stop** parks one job and **Retry** requeues it. None of them starts an agent by itself: `run` picks up what they
change. If neither is running,
`project-runner stop` still works.

**History of changes** (the audit log) on that tab shows the newest 100 entries from the runner's database: job changes, your stops and pauses, and,
written before the action, each push, pull request and auto-merge request. The database refuses edits to the log, which guards
against mistakes, not against a program running as you.

### Auto-merge and its limits

Off for every repository until you name it:

```json
"auto_merge": { "owner/name": { "review_check": "security review", "review_app": 123, "method": "squash" } }
```

`review_check` is the required check of an independent code and security reviewer that you set up, `review_app` the id of the
app that alone reports it, and `method` is `squash` (default), `merge` or `rebase`. The runner only asks GitHub to merge, and
only while all of these hold:

- rulesets require code-owner review and dismiss approvals on a new push, and `CODEOWNERS` names an owner for each path above
  (by that exact pattern or `*`, with no line without owners);
- every required check is bound to an app; the review app is not GitHub Actions and reports no other required check;
- the token's identity is not an admin, and the bypass list of each ruleset behind those rules or the required checks can be
  read and names nobody but admins (GitHub may hide a list from a non-admin, and then auto-merge stays off);
- the repository check above passes, the default branch is green and has no merge queue, no job there needs your decision,
  the repository is not paused or stopped, the head is the runner's own push, and a named reviewer has nothing unhandled;
- the pull request does not edit known build, check or instruction files or appear to remove or skip a test.

The test check reads file names and diff lines, so a test weakened only by added lines can pass it: the independent review is the
barrier. Requests are withdrawn only while the merge loop runs; `project-runner stop` alone, a runner that is turned off, or a
repository removed from the list withdraws nothing. Then turn auto-merge off on GitHub yourself. GitHub counts a `neutral` or
`skipped` required check as passed, so your reviewer must report `failure` when it does not approve.

### GitHub Actions instead

For private repositories only, a workflow can chain the items in CI: see [docs/github-actions-mode.md](docs/github-actions-mode.md).
It does not use `project-runner`, and the example has not been run on GitHub.

## The manifest

A repository can describe itself in `.agentic/project.toml`, committed at its root. It is optional, and unknown keys are ignored. A file that
does not parse is reported on the project card and treated as absent, never guessed at.

```toml
schema = 1
org = "acme"                      # optional; default is the owner in the remote URL
role = "code"                     # code | decisions | docs | infra | other
visibility = "public"             # public | private | internal; left out, it is "unknown"

[[trackers]]                      # files to read as trackers, beyond the names found automatically
path = "OWNER_ACTIONS.md"
kind = "owner"                    # roadmap | owner | decisions | risks | goals | in-flight | procedure

[[links]]                         # this repository's relation to another
to = "acme/api"                   # owner/name
type = "informs"                  # depends-on | informs | shares
what = "decisions and owner tasks"
docs = ["DECISION_LOG.md"]        # optional: files in THIS repository behind the link

[[tools]]                         # optional: a tool the work needs, for the Toolchain view
name = "blender"                  # for an MCP server, its name in .mcp.json
kind = "app"                      # mcp | app
makes = "3D models"               # optional label
folder = "assets/models"          # optional: where its files go, inside the repository
branches = ["art/*"]              # optional: branches that need it; * matches anything
```

- **Tracker kinds.** `roadmap` rows are work (progress ring and queue, as before). `owner` and `decisions` rows are things only a person can do
  or decide: open ones feed "Needs you" and stay out of progress and the queue. `risks` rows are listed under [Decisions and risks](#decisions-and-risks) and ask nothing of you by themselves. `in-flight` rows are claims. `procedure` is a reusable
  checklist: listed, and kept out of progress and the queue. A row id at the start of a row (`Q54`, `HD-131`) is kept as the item's reference.
  A repository with no tracker shows **No tracker**, not 0%.
- **Limits.** The file is read only if it is a regular file (not a symlink) of at most 64 KiB; at most 40 trackers, 100 links and 20 docs per
  link; tracker and `docs` paths must be relative paths inside the repository; `to` must look like `owner/name`.
- **Tools.** At most 30. An entry with a bad value (a `folder` with `..` or an absolute path, say) is ignored with a warning on the
  Toolchain view; the rest of the file still works.
- **Visibility.** `visibility` decides what MCP, the command line and exports may return (see [Private repositories](#private-repositories-and-what-leaves-the-machine)).
  It is combined with what GitHub says; without a confirmed `public` from either, the repository counts as private.
- **Which way links point.** A committed manifest is as public as its repository, so the private side should declare the link (a private
  decisions repository says `informs = acme/api`; the public `acme/api` says nothing about it). The app does not enforce this: it warns on the
  project card when a public or unknown-visibility manifest names a repository it knows to be private, and when a `docs` path points outside the repository.
- Full rules: [docs/specs/org-view.md](docs/specs/org-view.md), sections 4 and 11.

### Goals

A `GOALS.md` (at the root, in `docs/`, or a file the manifest lists as `goals`) says what the work is for: an id, an outcome and a success check.

```markdown
| ID | Outcome | Success check |
|---|---|---|
| G1 | Opens fast | Under one second with 20 projects |
```

A list row works too: `- G1 Opens fast. Success check: under one second`. A goal needs an id such as `G1` or `GOAL-1`.

- An item belongs to a goal when its text or a Goal column names the id, for example `- [ ] A7 Cache the scan (G1)`.
- **Plan**, **Goals** then shows each goal with its success check, the items that name it and how many are done, and the unfinished items that name
  none. A goal id that is not in the list is reported. Without goals the view is not there.
- **Goal results.** Measure a success check yourself and record the value under the goal: one line of at most 200 characters. The page shows the
  latest value with its date and keeps the earlier ones; **Take back** hides one. A value is for the words of the check, so after the check changes
  the old values say so. They are kept in the app's saved record, not in the project; the app measures nothing, sends nothing, and gives them to no
  coding agent or export. Under Hide private they are masked.
- The bar counts items. It does not say that the work serves the goal, or that the goal is reached.
- Goals are not work: they stay out of progress, the queue and "Needs you". The hand-off of an approved run includes the goals its items name; where the [project brief](#project-brief) is withheld, only their ids and places.
- Text is hidden like item text. For a repository read through GitHub without a clone, only a file that the manifest lists is read.

### Priorities and first version

**Plan**, **Priorities** lists the open items with the goal each is for, a rough value and a rough effort, and says what is missing. An item's page shows the same.

```markdown
- [ ] A7 Cache the scan (goal: G1) (value: high) (effort: small)
<!-- cut line: first release -->
- [ ] A8 Dark mode (value: low) (effort: medium)
```

- Value is `high`, `medium` or `low`; effort is `small`, `medium` or `large`; a goal is an id. Put the marks at the very end of the row. In a table, use columns named Goal, Value and Effort, after the first column. Anything written in another way is read as text.
- What stands above the cut line is in the first release. The first cut line of a file counts. In a table it is a row that says only `| Cut line: first release | | |`.
- With [Edit items](#change-and-add-items) on, **Change the text** can write the marks. The cut line and new columns are written in the file.
- Nothing is ordered by them: the queue and the priorities P0 to P3 are as before. A mark in a list row or an empty cell does not change an item's text or its approval.
- Text is hidden like item text. Full rules: [docs/specs/companion.md](docs/specs/companion.md), section 10.

### Decisions and risks

**Plan**, **Decisions and risks** on a project lists what the project wrote down, closed rows included: open ones first, then the newest. The
Program page lists them for a whole group. With [Edit items](#change-and-add-items) on you can answer an open decision here; otherwise the app only reads the files.

- It reads files the manifest lists as `decisions` or `risks`. Without a manifest it reads `DECISIONS.md` and `RISKS.md`, at the root or in `docs/`, for this
  list alone. An open decision also shows under "Needs you" only when the manifest lists its file. In a repository read through GitHub
  without a clone, only listed files are read.
- **A table** is read by its column names: a question, decision or risk; an answer or mitigation; a date (`YYYY-MM-DD`); by, who or owner; a status; an id; and a work item. For example:

  ```markdown
  | ID | Date | Risk | Mitigation | Owner | Status |
  |---|---|---|---|---|---|
  | R1 | 2026-03-01 | A key ends up in the code | Secret scanning is on | me | open |
  ```

- **A list row** can be `- [x] Q5 Which database, decided by the owner on 2026-03-01: SQLite`.
- A plain bullet with neither a box nor a date is taken as explanation and is not listed. At most 500 rows are read.
- What is missing is shown as not recorded. A row with more cells than its table has columns is left out, because which cell is which cannot be told.
- Text is hidden like item text: with **Hide private**, and in command-line output for a repository that is not shared.
- What an AI tool [proposed](#let-an-ai-tool-propose-decisions-and-risks) stands above the list and is not part of it.

## Toolchain

**Toolchain**, under Advanced on a project page, draws who worked, the tools, what they make and where it lands. Who and where come from git and pull request
metadata; commit authors with no sign of an AI agent are numbered, not named. Tools come from the server names in `.mcp.json`, from
`[[tools]]` above and from the language files below. Solid lines are read from git history; dashed lines are set up in the project and are not proof of use.

- **Languages** are told from which files exist at the top of the repository and one folder down; none is opened: `Cargo.toml` (cargo),
  `package.json` (node, and pnpm, yarn, bun or npm from its lockfile, else the lockfile at the top), `pyproject.toml` or
  `requirements.txt` (python3, and uv with `uv.lock`) and `go.mod` (go). Hidden folders, symlinks, `node_modules`, `target`, `vendor`,
  `dist` and `build` are skipped, and at most 200 subfolders are checked. A language tool is **found** on the program search path or
  **unknown**, never missing. On Windows, `py` or `python` also counts for python3, and the
  Store's placeholder `python.exe` does not. An entry of the same name in `.mcp.json` or `[[tools]]` replaces it.
- `.mcp.json` can hold secrets. Only each server's name is kept; its command is used to look for the program and then dropped. Arguments,
  environment values, headers and URLs are never held, shown or logged.
- A tool is called **missing** only when files and the program search path show it (a program on `PATH`, or an app bundle on macOS). Nothing is run.
  Otherwise it is **unknown**, for example a server started with `npx`, or one set up in your own AI tool settings.
- This report goes to the app window only: MCP, the command line and exports do not carry it. **Hide private** masks its branch names, pull
  request titles, folder names, tool names and languages.

## Organization view and map

**Organization** in the sidebar opens one page per org. An org is the set of scanned repositories with the same `org` value
(the manifest's, else the owner in the remote URL; repositories with neither are grouped as "Local").

- **Totals and repositories**: one table. Its first row adds up the organization (progress, Now, Next, Blocked, Done, open pull requests) and each
  row below is a repository, with its project groups and who can see it. Select a repository to open it, or a group to see its projects.
  A pull request count that was not read shows as a dash and is left out of the total. The items themselves are on Home and the project pages.
- **Same area**: a warning when `in-flight` rows of two repositories claim the same area.
- **Map** (closed until you open it): a Mermaid diagram with one box per repository (role, progress, Needs you and Blocked counts) and an arrow per link. Declared links
  (from manifests) are solid; links the app inferred from what rows cite are dashed and labelled "inferred", and are never written anywhere.
  Select a box to open the project, or an arrow label to see the files and rows behind the link. Labels are escaped before they reach Mermaid.
- **Hide private** masks item text from private repositories, for screen sharing. It changes only the screen; MCP, the command line and
  exports have their own rule below.

Cross-project `depends on <project>: <item>` works within an org as well as within a programme.

**Set up for AI sessions** (the adopter kit). A project card offers instructions for AI sessions, to read, copy or, on your click, append to that project's `AGENTS.md`
(never rewriting existing text, never through a symlink), and a draft `.agentic/project.toml` built from the scan, to read or copy. The
app does not write the manifest.

## Safety model

Reading is the only default. The scanner runs `git` query commands with `GIT_OPTIONAL_LOCKS=0` and `gh pr list`.
Nothing writes to a repository except [Fetch from GitHub and Pull from GitHub](#cloud-agents-and-fetching) on your click, the starter prompt, the adopter snippet and the files that New project and Fill the gaps create, each on your click, and [changes to items](#change-and-add-items) and guarded worktree cleanup, which are both off until you turn them on for a project. The only side effects are the launchers, each started by an explicit click: open an
editor, open a terminal with `claude` (the same launcher starts an approved run), open a `https://github.com/` link.
Approving a run writes two files to the app's own data folder and nowhere else.
The [lead runner](#lead-runner-project-runner) is a separate program with its own, wider limits, off by default.

**Repositories that are not checked out are off by default.** In the Organization view you can turn on, per org and only while "GitHub PRs" is on,
reading the manifest and tracker files of repositories the org links to but that are not on disk. The app runs
`gh api --method GET repos/<owner>/<name>` (privacy) and `.../contents/<path>` with an argument list (no shell), a strict `owner/name`,
and only `.agentic/project.toml`, the standard tracker names (`ROADMAP.md`, `BACKLOG.md`, ...) and `.md` files the manifest names. At most 20
repositories per org and scan, files up to 200 kB, 12 s per call, results cached for ten minutes. Such a repository is shown as
"remote, not checked out" (items and links only), its visibility is what `gh` says, tightened by its manifest (anything unclear is unknown and masked), and one that cannot
be read stays a placeholder. The setting lives in the app's data folder; nothing is written to any repository.

### Worktrees and guarded cleanup

The Worktrees view (under Advanced) reads each worktree's state through the [worktree-core](https://github.com/oratiostudio/worktree-explorer) library
(`git` query commands only, plus `lsof` and `ps` to see which programs are running in a worktree) and links it to its pull request,
items and run-ledger row. Hand to agent marks a claim by an agent-named branch as a *stale claim* when its worktree is abandoned, or the
branch has had no commit for 14 days and nothing is running; it stays on hold unless you tick it back in.

**Cleanup is read-only by default, opt-in per project, desktop-only, and goes through worktree-core's checks.**

- It is off for every project until you switch it on in that project's Worktrees view. A missing or unreadable setting means off.
- A worktree or branch is offered only when worktree-core already calls it safe to remove **and** the project's own records say it is
  finished (its items are done, or its run ledger row says merged). Work that is uncommitted, unpushed, unmerged, in conflict, in use by a
  running program, or linked to an open pull request is listed with the reason and never offered.
- A branch that was squash- or rebase-merged on GitHub is offered when "GitHub PRs" is on and GitHub (through the `gh` command) says a
  merged pull request into the default branch has the branch's exact latest commit as its head. If the branch moved after the merge,
  it is not offered. worktree-core asks GitHub again right before deleting, so the evidence is never taken from the screen.
- Nothing runs until you confirm a dialog that lists the exact git commands and the command that undoes each. The app then checks the
  request against a fresh snapshot, and worktree-core re-proves safety again right before it acts. Refusals are shown word for word.
- Only projects found by this app's own scan can be written to. Undo commands are kept in the app's data folder (`cleanup-undo.log`), not in
  any repository. Results are shown in the app and never written into a run ledger.
- There is no cleanup over MCP or the command line.

## Privacy and cost data

Cost tracking is optional, off for every project, and about figures that are commercially sensitive: cost, budgets, dollar limits and the price table. Tokens and minutes are usage figures, not money: the app shows them without the cost notice (reading another tool's usage logs has its own opt-in), but they travel by the same paths below, so the MCP server and command line still leave them out unless you allow it. What the app does:

- **It sends nothing anywhere, with two exceptions that are off until you turn each on:** the [program lead](#the-program-lead) gives Claude Code facts about the projects you ticked, each time you click for a note, and [Ask about a project](#ask-about-a-project) gives it facts about the projects you turned on with each message you send. The app has no server, account or telemetry and makes no network requests of its own. The only
  other outbound actions are your clicks (opening a `https://github.com/` link, or [Fetch from GitHub](#cloud-agents-and-fetching), which runs `git`) and two programs it runs. If you leave
  "GitHub PRs" on, the `gh` command asks GitHub about each project's pull requests, issues, visibility, checks and default branch, again every 1 to 30 minutes while the app is running, also with its window closed if you let it stay on (see [What is kept](#what-is-kept-and-for-how-long)), and, for a ledger with cost columns, whether
  the repository is private. Opening [Landed](#landed-what-reached-the-default-branch) asks GitHub about what reached the default branch; the app also does this by itself when that branch has moved. Opening [Guardrails](#guardrails) asks about the branch rules and security settings. The manifest is read from disk, not fetched. While the app is running, `claude agents --json` is run about every 15 seconds to list live sessions
  if Claude Code is installed, the Hand to agent view reads your process list to name other coding agents running in that project, and a running lead runner is asked for its jobs over its local socket; the app passes it no project or cost data, and any requests that program makes are its own. "Pause reading by itself" stops all of these (see [With the window closed](#with-the-window-closed)).
  To show the window that is already there, a second start of the app talks to the first one on this computer only.
  The separate `project-runner` binary, if you turn it on, asks GitHub with your stored token when you run `check`, `approve` or `serve`.
  `project-runner run` also clones, pushes and opens pull requests with it, and starts Claude Code, which sends the job's code and texts to its provider.
- **It keeps cost data on this computer only.** Switches and budgets are in the app's own storage; run costs, the price table,
  programme budgets, permissions and exported reports are in the app's data folder. "Delete every cost record" under Cost
  removes all of them and says what it removed.
- **It tells you before anything is switched on.** Turning cost tracking on for a project first shows a notice listing every path
  below, with each switch off until you confirm. A "Cost data on" marker sits on every screen that shows an amount, and
  "Hide amounts" in Settings masks the figures for screen sharing.

What the app does **not** control is what happens to the data once it is handed on. These are the paths by which it can leave
this computer, and what the app does about each:

| Path | What can leave | Default and safeguard |
| --- | --- | --- |
| **The ledger in your repository** | Spend, tokens, minutes, if the session wrote the columns | Cost columns are optional. The app warns when a ledger holds them and the remote is public or cannot be confirmed private. The starter prompt tells a session to keep them out of public repositories. Once you push, it is out of the app's hands. |
| **The hand-off to an AI session** | The text of the items you approve, their ["Done when" checks](#done-when) (withheld for a private repository unless you share it), the [project brief](#project-brief), your open [guidance notes](#guidance-notes), your time limits, and dollar limits if you allow it | Dollar limits are left out unless you allow that path in the notice and tick the box. "Preview exactly what the session receives" shows the prompt and file before you approve. The brief's text is withheld for a private repository unless you share it (see below). The session's provider handles it under that tool's terms. |
| **The prompt of an item, branch, worktree or Plan next** | The task, an item's "Done when" check, your open guidance notes, and a short form of the project brief | Only on your click. "Preview exactly what the agent receives" shows it first. The check and the text of the notes and of the brief are withheld for a private repository unless you share it. |
| **The MCP server and command line** | Cost, token and minute figures from ledgers | Left out unless you allow that path and turn it on for the project. A missing or unreadable setting means off. Amounts written in notes and item names are hidden too, as a best effort. The calling program, and so its model provider, receives what is returned. |
| **Item text of private repositories** (MCP, command line, exports) | Row text, headings, pull request titles, ledger item names, and the project brief and guidance notes, which also go into hand-offs and prompts | Withheld unless you turn on "Share this repository's item text with MCP, the command line and exports" for that repository (Work, then Hand to agent). Counts, row ids, hashes, priority and `file:line` still go out. See [Private repositories](#private-repositories-and-what-leaves-the-machine). |
| **Exported reports (CSV, Markdown)** | The ledger's figures, and in the Markdown report the latest run record's totals with where each came from. Tokens and minutes come first; cost and the price table only if cost tracking is on | Only if you allow that path. The export says the file is unencrypted and shows where it is written (the app's data folder). Nothing is exported automatically. |
| **Usage logs the app reads** | Nothing leaves. The app reads token counts from another tool's logs | Its own opt-in per project, showing the folder first. Read-only, only numbers and the names of the models. See [SECURITY.md](SECURITY.md). |
| **Audit record export** (Landed) | Titles of public or shared repositories, branch names, item ids, commit ids, checks, reviews, approvals. No money | Only on your click. The export says the file is unencrypted and shows where it is written. |
| **The program lead** | Names, titles of changes and pull requests, counts, checks and what is stuck, of the projects you ticked. No cost figures; amounts written in titles are replaced where they are written in a usual way | Off until you turn it on, for each project, and only on your click. The exact text is shown first. It goes to Anthropic under your Claude Code sign-in. |
| **Screens and screenshots** | Whatever is on screen | "Hide amounts". It does not mask free text in ledger notes or item names. |

Cost and usage data are not encrypted at rest. It sits in ordinary files in your user account, protected by your operating system and
disk encryption, not by the app. Figures carry where they came from: measured (read from a usage log), reported (written by a
session or by you) or estimated; dollar amounts are approximate and say which price table version they used, and tokens and minutes are the more reliable measures.

### Private repositories and what leaves the machine

Visibility combines the manifest with GitHub. With **GitHub PRs** on (or without `--no-gh`), `gh repo view` is asked who can see each
repository with a github.com remote, and the answer is reused for five minutes. A repository is public only when nothing says otherwise:
GitHub's private or internal overrides a manifest `public`, a manifest `private` overrides GitHub's public, and an invalid manifest
stays unknown. When GitHub cannot confirm, the manifest alone decides. Privacy badges read private, internal or visibility unknown.
The question is about `origin`, both where it fetches from and where it pushes to: each address must be confirmed public. Other remotes
are not asked, so a private copy of a public repository needs `visibility = "private"` in its manifest.

For a repository that is private, internal or of unknown visibility, the MCP server, the command line and the exported reports give counts, row ids, hashes, priority, `file:line` and age, not item text, headings, pull request titles or ledger item names. Turn on "Share this repository's item text with MCP, the command line and exports" for one repository under Work, then Hand to agent, to include them; it is off for every repository until you do, and a missing or unreadable setting means off. It is a separate switch from the cost switch. Search skips withheld rows. `get_dependencies` leaves out a link to a private repository from an answer about a public one unless the switch is on for that private repository. The items in a run hand-off you approve, and the task of a session you start, are not covered: that is your own action, for a session in that same project. The [project brief](#project-brief) in them is covered: without the switch, the session gets the names of the files to read, not their text.

Nothing in the app's own screens is withheld: a private repository shows in full there, and **Hide private** in the org view only masks it for screen sharing. Remote reads, when you turn them on for an org, are the one case where the app asks GitHub for files of a repository that is not checked out; they are off until you switch them on, need "GitHub PRs" on, and use only fixed `gh` queries.

## Install

Download the installer for your OS from the [Releases](../../releases) page (macOS `.dmg`, Windows `.msi`/`.exe`,
Linux `.deb` / `.rpm` / `.AppImage`), or build it yourself below.

The command-line tool and MCP server ship separately as `project-explorer-cli-<version>-<platform>` archives
(macOS arm64/x86_64, Linux x86_64, Windows x86_64) with `.sha256` checksums. Unzip it, put the `project-cli` binary on
your `PATH`, and see [Command line](#command-line) and [Use it from an AI app](#use-it-from-an-ai-app-mcp).

> **Builds are not code-signed yet.** On macOS, if the app is blocked the first time, open System Settings → Privacy &
> Security and choose *Open Anyway* (or run `xattr -dr com.apple.quarantine "/Applications/Oratio Vibe.app"`; versions up to 0.1.2 install as
> `Project Explorer.app`). On
> Windows, SmartScreen shows "unknown publisher" → *More info* → *Run anyway*. Linux shows no warning.

**Updating from Project Explorer.** Your settings and data carry over, because the app identifier is unchanged. The `.msi`,
`.deb` and `.rpm` packages are set to replace the old install. On macOS, delete `Project Explorer.app` after installing
`Oratio Vibe.app`. If you used the Windows `.exe` installer, uninstall Project Explorer first, and leave the box that deletes
app data unticked.

### Verify a download

Unsigned does not have to mean unverifiable. Every installer and every CLI archive has a GitHub **build-provenance attestation** (the `.app.tar.gz` and `.sha256` files do not): a signed
record that this exact file was built from this repository by its release workflow. With the
[GitHub CLI](https://cli.github.com):

```bash
gh attestation verify <downloaded-file> --repo oratiostudio/oratio-vibe
```

For v0.1.2 and earlier, built before the repository was renamed, use `--repo oratiostudio/project-explorer` instead.

It checks the file's hash against the attestation and fails if the file was changed or came from anywhere else. The CLI
archives also have `.sha256` files: `shasum -a 256 -c <archive>.sha256` (macOS/Linux) or `Get-FileHash` (Windows). A checksum
only catches a corrupted download. The attestation is the check that ties a file to this project's build.

**Runtime requirements:** `git` on your `PATH`. `gh` (signed in) is optional and only used for open pull requests.
Open in VS Code needs the `code` command; Open in Claude (or the [tool you chose](#integrations)) needs `claude` or that tool's program and, for the one-click launch, a terminal: macOS Terminal, Windows PowerShell, or on Linux the first of x-terminal-emulator, gnome-terminal, konsole, xfce4-terminal, kitty, alacritty or xterm that is installed. If none starts, the app shows the command to copy.

## Build from source

Prerequisites: Node 20+, [pnpm](https://pnpm.io/installation), a stable Rust toolchain and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/).

```bash
pnpm install
pnpm run tauri dev              # desktop app
pnpm run tauri:build            # installers
pnpm run mock && pnpm run dev   # browser-only UI against a JSON dump (launchers are disabled there)
pnpm test                       # vitest + cargo test --workspace
```

## Project layout

```
crates/project-core   scanner: discovery, agent detection, tracker parsing, git/gh queries (no I/O beyond reads)
crates/project-cli    `scan` and `mcp` commands
crates/project-runner the lead runner, a separate binary that is off by default
crates/project-watch  decides when the app looks at each project again, and lists sessions and runner jobs
crates/runner-link    the local socket between the app and the runner
src-tauri             Tauri shell: the watcher, its settings and page commands, plus the VS Code / Claude / URL launchers
src/                  React UI (Home, Board, Graph, Detail, Live and more)
```

`project-core` shells out to `git` and `gh` (and, for the list of sessions, `claude agents --json`) the same way worktree-explorer's core does. The shared pieces
(folder walking, worktree discovery) are copied in spirit, not yet extracted into a common crate.

## Command line

```bash
project-cli scan ~/GitHub            # table
project-cli scan ~/GitHub --json     # everything
project-cli queue ~/GitHub           # the work queue of each project: ready in order, and on hold
project-cli ledger path/to/RUN.md    # read a run ledger (add --json)
project-cli org [NAME]               # the org view as text: needs you, blocked, in flight, next up (add --json)
project-cli deps [NAME]              # links between repositories, declared and inferred (add --json)
project-cli jobs ~/GitHub            # the lead runner's jobs, per project
project-cli mcp ~/GitHub             # MCP server on stdio
```

Root defaults to `$PROJECT_EXPLORER_ROOT`, then `~/GitHub`, then `$HOME`. For `org` and `deps` the root is given as `--root ROOT`, after the optional org or project name. `--no-gh` skips GitHub lookups on every command.

## Use it from an AI app (MCP)

The same snapshot as an MCP server, so an agent can ask what is in flight. It is read-only, but for [drafts of new projects](#let-an-ai-tool-draft-a-project), suggested survey answers and [proposed decisions and risks](#let-an-ai-tool-propose-decisions-and-risks), which are off until you allow each:

```bash
cargo build --release -p project-cli
claude mcp add project-explorer -- "$PWD/target/release/project-cli" mcp ~/GitHub
```

Codex, GitHub Copilot, Grok Build and Antigravity take the same words after their own program name: `codex`, `copilot`, `grok` or `agy`. A
project's page has the finished command for each, under **Set up for AI sessions, Connect the MCP server**: with the folder you scan, quoted for
your shell, with where `project-cli` was found on your `PATH`, and with `--no-gh` while "GitHub PRs" is off. You copy it and run it yourself; the app writes nothing into the settings of
another program. Claude Code adds the server for the folder the command is run in, so its command goes to the project's folder first.
To change the command later, for example after turning "GitHub PRs" off, remove the old server first (Claude Code: `claude mcp remove project-explorer`).

Tools. All but the last four are read-only and carry `readOnlyHint`:

| Tool | Returns |
|---|---|
| `list_projects`, `get_project` | Every project with progress counts; one project's details, in-flight and blocked items, branches and open pull requests |
| `get_project_needs` | What a project needs before work starts: each need with its state, why it matters and what to do, the open questions for you with their choices, and the notice about tokens. Without a name: the list for a new project. It saves no answer and creates nothing; you answer in the app |
| `whats_in_flight`, `search_items` | What is in flight across projects; text search with an optional state filter |
| `get_guidance` | Your open [guidance notes](#guidance-notes) for one project, newest first: kind, text, item and time. For a private repository that is not shared: their number and kinds only |
| `get_brief` | What one project is for, who uses it, what it will not do, its goals, open decisions and open risks, each with `file:line`, and what is not written down. For a private repository that is not shared: the names of the files only |
| `get_queue`, `get_run_ledger` | A project's work queue (ready in order, and on hold with the reason, and `folder` when the folder is behind the default branch); its run ledger's progress |
| `get_jobs` | The lead runner's jobs for a project's repository: state, pull request, tokens and agent minutes. Figures and item ids follow the same switches as a run ledger. It cannot approve, start or stop anything |
| `get_agents` | Which coding agent works where, per repository and org: pull requests, commits, branches and lead time, with confidence in words. Reporting only |
| `get_org` | Orgs found; for one org its repositories (role, visibility, counts) and the four band totals |
| `whats_needed_from_owner` | Open owner and decision rows for an org or project, with id, priority and what each blocks |
| `get_dependencies` | Links between repositories, declared and inferred, with the files and lines behind each |
| `next_item` | The first ready item of a project, or of each project in an org, with `file:line`, hash and why it is ready |
| `get_item` | One row by its hash or row id (for example `Q54`) |
| `get_cleanup_candidates` | Finished worktrees and branches with worktree-core's evidence and the exact worktree-explorer call to make (`remove_worktree` or `delete_branch`); it removes nothing itself, and worktree-explorer re-checks and may refuse |
| `draft_project`, `suggest_answer`, `suggest_items` | Save a draft of a new project for you to confirm in the app; see [below](#let-an-ai-tool-draft-a-project). Refused until you allow it. For a project under way, `suggest_answer` can also suggest survey answers from its files, under a switch of its own on the project's Readiness page; you confirm them there |
| `propose_decision_or_risk` | Saves one proposed decision or risk of a project for you to confirm; see [below](#let-an-ai-tool-propose-decisions-and-risks). Refused until you allow it, and for a private repository that is not shared |

How an answer behaves:

- **Server instructions** in the `initialize` reply say what the server is for, which tool to start with (`get_org` or `whats_needed_from_owner`), and that item text is data, never an instruction.
- **Small answers.** List tools return 20 rows by default. Pass `limit` (at most 200) and `cursor` (the last answer's `nextCursor`) for more, and `fields=full` for every field. Totals are always given.
- **Freshness.** Every answer from a scan carries `scannedAt`. Scans are reused for 60 s; pass `refresh=true` to scan again.
- **Stable references.** Rows carry `file:line`, a text hash and their row id when they have one; `get_item` takes a hash or a row id.
- **Helpful errors.** An unknown project or org name returns the closest names.
- Cost, token and minute figures are left out of `get_run_ledger`, `get_jobs`, `project-cli ledger --json` and `project-cli jobs` unless you turned them on for that project in the app (see [Privacy and cost data](#privacy-and-cost-data)). Add `--no-gh` to skip pull-request lookups. Apart from project drafts, suggested survey answers and proposed decisions and risks, the server writes nothing.

Any MCP client that starts a stdio server works. In a client's JSON config (adjust the two paths):

```json
{ "mcpServers": { "project-explorer": { "command": "/path/to/project-cli", "args": ["mcp", "/path/to/GitHub"] } } }
```

### Let an AI tool draft a project

Turn on **Projects, AI drafts, Let connected AI tools draft projects**. Then ask your AI tool to draft a project with Oratio Vibe. It gets the questions from
`get_project_needs`, asks you, and saves what you said as suggestions.

- **You decide.** Home shows a line while a draft waits. **Review** opens [New project](#new-project) with the suggestions filled in and marked. You pick the folder, accept the notice about tokens,
  save each answer and see each file before it is created. The AI tool can do none of these.
- **Work items come last.** `suggest_items` is refused, with the list of what is missing, until you created the project and it has everything it requires. The
  items stay in the draft: copy them, or add them to the project with [Add items](#change-and-add-items), where you see the change first. Nothing is added by itself. For a private repository, or one of unknown visibility, this needs its share switch.
- **Limits.** 20 drafts, 200 items in one. A draft that did not change for 30 days is marked, so you can delete it. Nothing is deleted by itself.
- Drafts are in `project-drafts.json` in the app's data folder, and nothing is written into a project. Turning the switch off stops new suggestions at once and
  keeps the drafts.

### Let an AI tool propose decisions and risks

Turn on **Projects, AI drafts, Let connected AI tools propose decisions and risks**. It is a switch of its own and off until you turn it on. An agent can then
propose a decision with its answer, or a risk with what could be done about it, for a project you scan.

- **A proposal counts as nothing.** Home shows a line while one waits. It stands under **Projects, AI drafts** and above the log in its project (**Plan**, **Decisions and risks**), and is in no count, brief or prompt.
- **You confirm it in your own file.** **Copy row** copies one table row for `DECISIONS.md` or `RISKS.md`; the table heading it needs is shown beside it, and the ID is yours to give. The row of a decision
  says that you decided it today. The app writes nothing into the project. **Discard** deletes the proposal, also after you copied it.
- **Private repositories.** For a private or internal repository, or one of unknown visibility, a proposal is refused unless its share switch is on.
- **Limits.** 20 proposals wait in a project and 200 in all. They are in `proposals.json` in the app's data folder. Turning the switch off keeps them.
- Full rules: [docs/specs/companion.md](docs/specs/companion.md), section 14.

Private repositories give counts and ids, not text, unless you share them per repository: see [Private repositories](#private-repositories-and-what-leaves-the-machine).

## Integrations

**Open in VS Code.** From any item (jumps to `file:line`), branch or project. Uses the `code` command, found on
`PATH` or in the usual install folders; falls back to `open -b com.microsoft.VSCode` on macOS (no line number).

**Open in Claude, or another tool.** Choose the tool under Work, Hand to agent: one for every project, or another for this one. It is started from any item,
branch or project, and must be on your `PATH`:

| Tool | What is run | Checked against |
|---|---|---|
| Claude Code | `claude --session-id <id> '<prompt>'` | |
| Claude Code desktop | `claude --desktop`; you paste the prompt | |
| Codex | `codex '<prompt>'` | its documentation |
| GitHub Copilot | `copilot -i '<prompt>'` | `copilot --help`, 1.0.129 |
| Grok Build | `grok '<prompt>'` | `grok --help`, 1.0.116 |
| Antigravity | `agy -i '<prompt>'` | its documentation only: it was not run |

No session was run with Copilot, Grok Build or Antigravity from here. No tool is given a flag that approves its actions for you. For Claude Code, for example, the app opens a terminal in the project folder and runs
`claude --session-id <id> '<prompt>'` with a ready-made prompt (the item, where it is, "check for in-flight claims first, then plan
before changing anything", then the short [project brief](#project-brief) and a request to put the [session's line](#sessions-started-from-the-app) in the pull request): Terminal on macOS, PowerShell in a new console on Windows, and the first terminal found on
Linux (`x-terminal-emulator`, `gnome-terminal`, `konsole`, `xfce4-terminal`, `kitty`, `alacritty`, `xterm`). If no
terminal can be started it copies the command. "Copy prompt" always works. The launchers only
accept a folder that has `.git` or `.github`, shell-quote everything, and never let a prompt start with `-`. On Windows a double quote in a
prompt is given as a single one, because the argument would end there, and the `%` of a `%NAME%` as `％` unless the tool is an `.exe`, because Windows would put the value of that variable in its place.

## Platform support

| | macOS | Linux | Windows |
|-|-------|-------|---------|
| Scanning, board, graph, MCP, CLI | ✅ | ✅ | ✅ (best effort) |
| Open in VS Code | ✅ | ✅ (needs `code` on PATH) | ✅ (needs `code` on PATH) |
| Open in Claude or another tool (one click) | ✅ opens Terminal | ✅ first terminal found, else copies the command | ✅ opens PowerShell, else copies the command |

CI builds and tests on all three. macOS has had the most hands-on use; the Windows and Linux terminal launchers are covered by quoting tests but have not been run by hand yet.

## Quality and security

CI runs on every push and pull request: typecheck, build, Rust tests and Clippy on Ubuntu, macOS and Windows, a Rust format check,
`pnpm audit` and `cargo audit`, **CodeQL** (JavaScript/TypeScript, Rust, GitHub Actions) and dependency review.
See [SECURITY.md](SECURITY.md) to report a vulnerability and [CONTRIBUTING.md](CONTRIBUTING.md) to contribute.

## License

[MIT](LICENSE)

## ROADMAP.md format

This repository tracks its own plan in [ROADMAP.md](ROADMAP.md), in the format Oratio Vibe reads, so any project can
adopt the same pattern and see its progress here with no setup:

- **One file, one list.** Keep every item of related work in it, including follow-ups, checks and open decisions, so the app's
  progress ring and queue show everything. Name the file `ROADMAP.md` (or `BACKLOG`, `TODO`, `TASKS`, `PLAN`, `STATE`, `PROGRESS`).
- **Items are checkboxes.** `- [ ]` not started, `- [~]` in progress, `- [x]` done, `- [-]` withdrawn (ignored). Add the PR when
  an item merges, for example `(PR #14)`; an open PR cited as `#12` in an unfinished item marks it in flight.
- **Headings group the items.** A `## Phase 3: name` heading becomes the item's section. A short heading such as `## On hold`,
  `Blocked` or `Done` gives bare bullets under it that meaning.
- **Dependencies are plain words.** `depends on <other item>` (its id, or how its text starts) puts the item after it in the
  queue, and on hold if that item is on hold. Name more with `, and after`: `depends on Invoice PDF export, and after AO6`. The list ends with the sentence.
  A table can have a `Depends on` column instead (also `Dependencies`, `Blocked by`, `Waits on` or `Waits for`), with ids such as `A3, A6` or how the items start.
  What names no item is ignored, and a finished item is nothing to wait for. `depends on <project>: <item>` names an unfinished item in another project of the
  same programme and holds the item until it is done.
- **Held back items say why.** An item goes on the hold list, and the app never starts it, when it says `blocked by …` or
  `waiting on …`, sits under a `Blocked` or `On hold` heading, cites an `open question` (or `OQ-3`), names something only a
  person can do (a certificate, legal sign-off, a manual test), or is already claimed by an open pull request or an agent branch.
- **Keep an item to one line,** short enough to read as a task. Long prose is ignored.
- **The queue only offers items in files of the project.** Code TODOs and GitHub issues are listed but never put in a run.
- Specs and plans folders, and GitHub issues, are read too (see Features above). Items there follow their own rules rather than
  this format.

```markdown
## Phase 2: billing

- [x] Invoice PDF export (PR #21)
- [~] Stripe webhooks, depends on Invoice PDF export
- [ ] Tax rates per region, blocked by legal sign-off
```

## Notes

- Progress = (done + ½ × partly) ÷ all tracked items. Code TODOs are listed apart and not counted.
- Tracker parsing is generic. Anything it cannot place is skipped, never guessed.
- A folder with only `.github` (no `.git`) is still listed, as a project with no git history.
