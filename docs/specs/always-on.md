# Spec: pages that update themselves, and a live graph of the work

Status: built, AO1 to AO16. The owner approved AO1 to AO8, the second package of AO5, and AO9 to AO14 on 2026-12-23. AO1 is this spec.
AO15 and AO16 were approved on 2026-12-24, and confirmed the same day.

## 1. Goal

Today a page shows what was true when it was last read. A project is scanned again when the window gets the focus, at most
every 30 seconds, and every project is scanned whether or not it changed. No project is scanned
while the window is hidden, though the Live view goes on reading.

This spec makes the pages follow the work by themselves, and adds one view that shows where each piece of work is: waiting
for approval, being built, in checks, in review, or merged and not yet green. No AI runs in AO1 to AO8.

## 2. Non-goals

- No write to a repository, and nothing posted to GitHub.
- No new way to approve, launch, push or merge.
- No separate background program. When the app quits, watching stops.
- No runner features. Runner jobs are shown as the runner reports them today.
- No notifications, and no live sessions of tools other than Claude Code, which the app has no way to list.
- Flow, Toolchain and the organization map stay as they are. (Flow was retired later, on 2026-12-25.)

## 3. What exists today

Checked against main at commit 0ae5c88.

- The window drives the scan (`src/lib/useProjects.ts`). The folder to scan and the "GitHub PRs" switch are in the window's
  own storage, which the Rust side cannot read. Nothing in the app sends events to the window.
- One scan runs the git queries and, with "GitHub PRs" on, asks for pull requests, issues and visibility, each with a 12
  second limit. The git queries have no time limit.
- `events.rs` polls one repository with saved answer tags. Only the runner uses it, and its state is not kept between runs.
  It works out each open pull request's checks but has no function that returns them.
- `sessions.rs` lists Claude Code sessions with their folder, state and what they wait for. Only Hand to agent asks, every
  10 seconds while it is shown. A session in a worktree outside the project folder is not matched to the project.
- The runner answers on a local socket. Its jobs stay queued until the owner starts `project-runner run` ([agent-roles.md](agent-roles.md), AR2).
- "Needs you" on Home is worked out in the window from the scan (`src/lib/needs.ts`).
- Cleanup scans again before it lists and before it removes. Approving a run does not: it saves the rows the window sends.
- An item is tied to work when its row cites an open pull request, or when a branch name matches its words (`queue.rs`,
  `worktrees.rs`). Item numbers such as `i12` are given anew by every scan.

## 4. Rules for every step

- **Read-only.** The watcher reads repositories through the same `git` and `gh` queries as a scan. It writes only its own
  settings and state, in the app's data folder. It never fetches, and never refreshes a repository's index.
- **The switch counts.** With "GitHub PRs" off, nothing is asked of GitHub. Until the app knows how the switch is set, it
  counts as off. A settings file that is missing or damaged never turns it on.
- **Unknown stays unknown.** A failed, skipped or partial read never becomes "passed", "none" or an empty list. What was
  known stays on screen with its age and a word that it could not be read again.
- **Actions read fresh.** Nothing the watcher holds is used to approve, launch or remove. Cleanup keeps its own scan. AO2 adds
  a check to approving: a row that changed in its file since it was shown is refused, with a request to look again.
- **The owner's work is not disturbed.** An update does not move the keyboard, close what is open, or change the order and
  ticks of a run being put together.
- **Hide private** covers every new text, label and tooltip: item text, branch and worktree names, pull request titles,
  session names, what a session waits for, and error texts. Unknown visibility counts as private.
- **Documents change with the code.** A step that makes a sentence in the README, SECURITY.md, CONTRIBUTING.md or another
  spec untrue corrects it in the same pull request. Section 8 lists the ones known now.

## 5. The watcher

### AO2: local changes show by themselves

**Sees.** A commit, a new branch, a new worktree or an edited task file shows without a click while the app is open. Each
project says when it could not be read.

**How.** A new crate, `crates/project-watch`, holds the rules for when to look and when to scan, with no window code in it.
The app runs it on its own thread.

- The scan folder and the "GitHub PRs" switch move to a settings file in the app's data folder. The window hands over the
  old values once, and the watcher waits for that. Worktree cleanup, which reads the folder from the window's storage, uses
  the same setting.
- The cheap check compares, per project: HEAD, branches, worktrees, the address of `origin`, the uncommitted state of tracked files, and the size
  and time of the task, ledger, manifest and prompt files. Only a difference starts a scan.
- A scan started by a local change asks GitHub nothing. The last pull requests, issues and visibility are kept beside the
  new local facts. If the address of `origin` changed they are dropped, and the visibility is unknown until it is read again.
  GitHub is read at its own pace: AO2 keeps today's questions about pull requests, issues and visibility and asks them on the
  GitHub interval below, and AO3 adds checks and the default branch.
- Updates are sent in order, and a project goes with one only when something in it differs. Each carries a number that rises when the folder or the switch
  changes, so an answer about the old ones is dropped.
- Every 5 seconds the times of git's own files (HEAD, branches, worktrees) are looked at in every project. That starts no
  program. A difference starts the cheap check at once, so a commit in a quiet project does not wait for its interval.
- The folder is searched for new and removed projects less often than projects are checked.
- The rescan of everything on focus goes away. Scan and Refresh stay.

**Done when.** A commit made in a terminal shows within 10 seconds with no click. An idle app starts no scans; it still
makes the cheap check. A git command that hangs does not stop the other projects from being checked.

### AO3: GitHub changes show by themselves

**Sees.** New, merged and closed pull requests, their checks, and whether the default branch is green.

**How.** The app uses `events::poll`, the function the runner uses, with its own saved state. That state holds numbers,
commit ids and answer tags, no titles.

- A new function returns each open pull request with its commit id and check result. It returns "not known" for a pull
  request that this look did not read, that is beyond the 20 most recently updated, or whose list could not be read.
- When GitHub asks the watcher to slow down, it waits for all repositories, not only the one that was refused. A page the
  owner opens still asks, as today, and the runner keeps its own wait.
- `events::poll` reports a merge once. The saved state keeps each pull request merged into the default branch, with its
  number and merge commit, until the branch is green with it, or has no checks or only skipped ones, so that the graph can
  show it. It is also let go when the 30 newest commits of the branch do not have it twice in a row.
- The watcher also waits when less than a fifth of either hourly limit is left (GitHub counts `gh api` and `gh pr list` apart),
  so that the owner's own clicks still work. In a wait the watcher asks only for a Refresh on a project; pages the owner opens ask as today.
- The checks go to the window beside the scan, not in it, so a new result starts no scan.
- Each look also reads the visibility again (an answer is reused for five minutes). A "public" that could not be confirmed counts as unknown, so Hide private masks
  the project.
- Turning "GitHub PRs" off stops a look that is under way before its next question.

**Cost.** One look at a repository is at least 5 `gh api` requests, plus 2 for each open pull request it checks, and more when a list
runs over a page. Beside those it runs `gh pr list`, `gh issue list` and, every five minutes, `gh repo view`, which count against the other
hourly limit every time, and reads what is left of that limit, which is free. GitHub's documentation says an unchanged answer does not count against the hourly limit when it is asked
with its tag. The checks of a commit that run over a page are asked without a tag, so they count every time.

**Done when.** A merge shows within 90 seconds for a project in motion, unless GitHub has asked for a wait. With the switch
off, no `gh` command runs. A failure after a "passed" shows "not known".

### AO4: sessions and runner jobs

**Sees.** On Home and on project cards: sessions working now, and sessions waiting for you.

**How.** The watcher runs `claude agents --json`, the one fixed command the app already runs, once for all projects, and
asks the runner's socket for its status when the runner is on, both every 15 seconds. Hand to agent shows the same list
instead of asking again.

- A session belongs to the project and branch of the innermost worktree folder that contains it, including worktrees
  outside the project folder. A session in no known project is counted without its name or folder.
- Home already has a "Running now" panel for draft pull requests and part-done items. Sessions get their own words, and a
  session waiting for the owner counts in "Needs you".
- A state the app does not know is shown as "state unknown", not as working or waiting.
- A runner job that needs a decision is a job, not a session, and says so. A job belongs to the project whose `origin` is
  its repository; of several clones, the one with the newest commit. One in no project here is shown with its repository.
- Which worktrees there are is read from git's own files, so listing sessions starts one program and not one per project.
- A failed read keeps the last list and says how old it is. "Nothing needs you" is not claimed then, nor while a session is
  in a state the app does not know.

**Done when.** A session that starts waiting shows on Home within 30 seconds. Without Claude Code or a runner there is no
warning, only a quiet line where the sessions would be.

### AO5: stays on after the window closes

**Sees.** An icon in the menu bar (the tray on Windows and Linux) with the number of things that need you, a pause switch,
and a switch to open at login.

**How.** Closing the window hides it. The first time, the app asks whether to keep running; without an answer, it quits.
Quit always quits.

- Pause is kept when the app is closed and opened again.
- Pause stops the watcher and every timer that reads by itself, the Live view's included. Something the owner clicks still reads.
- Opening at login is off until switched on, and opens the app hidden.
- The number is the one on Home for all projects, and says so when not everything was read. Windows has no room for a number
  beside the icon, so it is in the icon's menu there. On Linux the menu holds everything, because some desktops do not pass
  on clicks.
- A second start shows the window that is already there. Without that, opening at login and then by hand would run two
  watchers. This needs a second new package beside the one for opening at login (agreed by the owner on 2026-12-23).
- Without an icon there would be no way back to a hidden window, so closing quits there. Some Linux desktops take the icon and
  never show it, and the app is not told. So on Linux "Keep running" holds for that time only, until it is ticked in the menu.
- A pause also holds back what was found and not read yet. A Scan in a pause is read to its end, after a wait of GitHub too.
- The Live view asks nothing while the window is hidden.
- After a start in a pause nothing is read, and the window says so. A read that a pause breaks off changes nothing. A file that
  cannot be read may have said "paused", so it is taken to.

**Done when.** The number matches Home. Pausing stops every read the app makes by itself. Checked by hand on a Mac after
sleep and with the window hidden for an hour. Windows and Linux are built and tested in CI, and the pull request says that
nobody has looked at them there.

### How often it looks

First settings, to be tuned in use.

| Project | This computer | GitHub |
|---|---|---|
| In motion: an open pull request, a session, a runner job, its page on screen, or a change in the last 10 minutes | 5 seconds | 60 seconds |
| Quiet | 30 seconds | 5 minutes |
| No commit for 14 days, and no change seen since the app started | 5 minutes | 30 minutes |

The times are for the cheap check and for GitHub. A runner job counts while it is under way, not while it is queued or
stopped. A project that changes moves up at once. If one round takes longer than its interval, the next waits for it to end, and
the projects that were not reached go first.

## 6. The graph

### AO6: the graph for a project

**Sees.** A "Graph" view beside Board in the Plan tab: five steps in a row, with the work in motion on them. The steps stay
where they are and the work moves. It is drawn with ordinary page elements, so an update does not redraw it.

**How.** One function in `project-core` that reads nothing itself. It is given the scan, the pull request results, the
sessions and the runner's jobs, and says where each piece of work is and how that is known.

| Step | From the project, sessions and GitHub | From runner jobs |
|---|---|---|
| Approve | An unfinished item that is ready or waits for another | queued |
| Build | A branch, worktree or session tied to the item, or a draft pull request | launching, building |
| Checks | An open pull request with checks still running or failed | PR open, checks running |
| Review | An open pull request whose checks all passed | in review |
| Merge | Merged, and the default branch is not green yet | merged |

- An open pull request whose checks were not read is shown as "Pull request open, checks not known", between Build and
  Checks, not on a step. One with no checks, or whose checks were all skipped, says so and stands on Review.
- A draft pull request stays on Build whatever its checks say, and shows their result.
- "Review" means that the checks passed and it is still open. The app does not read whether someone approved it.
- Work leaves Merge when the default branch is green after it. A default branch with no checks, or only skipped ones, has
  nothing to wait for, so the work leaves then too. If the branch's result is not known, the work stays and says so.
- A job that is blocked, parked, failed or needs a decision is marked with that word at the step where it stopped (since
  AO12). When an older runner does not say which, it is "step not known". A finished job is not shown.
- Two sources can disagree. The one further along wins, and the piece names both.
- Work that cannot be tied to an item goes in a "Not linked" row with its pull request number or branch. A merged pull
  request is tied by its number alone, since the app keeps no titles or branch names of merges.
- Items on hold for another reason than waiting for an item, and branches tied to no item without a recent commit, a pull
  request or a session, are counted above the graph and not drawn. An idle session on the default branch,
  on no branch or on a branch with nothing of its own is left out.
- A source that is off, missing or failed is named above the graph, so that an empty step is not read as "nothing there".
- Pieces are followed by row id, or by file and text when a row has none, never by the scan's item number.
- Runner jobs are tied to items by pull request number only. The runner numbers items in its own way, and joining on that
  number would put a job on the wrong item. A job with no pull request yet stands on its own step, marked
  "Runner job, item not known". It is counted as a job and not as an item, since its item may also stand on Approve.

**More links, with tests.** Today's rules tie little work to its item until the pull request is merged. AO6 adds two: a
branch name (in any case) or pull request title that holds the row's id as a whole word, and a session through its
worktree's branch.

**Done when.** Tests cover every runner state, every pull request state, two sources that disagree, and nothing known. The
graph works by keyboard and has a word beside every color.

### AO7: the step panel

**Sees.** A panel for the chosen step or piece of work: what repeats there and what stops it, which tool does the work, and
with which model.

| Part | A runner job | A session you started |
|---|---|---|
| Loop | The runner's fixed rules, and what the job used of its attempts, turns, tokens and minutes (AO12) | "Set by the dev-lead prompt", with a link to it |
| Tool | The one the runner kept for the job's last turn (AO12) | Claude Code |
| Model | The name that turn's agent reported | From its usage log, once the owner allows it for the project (AO13) |

The tool chosen for launching is a preference, not a record of what ran, so it is not shown as a fact. Tokens
follow Hide amounts, and dollars stay behind the cost switches.

**Done when.** Every step opens a panel, and a fact the app does not have reads "not known".

### AO8: the graph on Program

**Sees.** On each project group, one line per project with the number of pieces on each step, and which projects wait for
another project in the group.

**How.** The counts come from the function of AO6. A group has no links of its own, so the waits are the "depends on" links
between its repositories, and each says whether it was declared or worked out from citations. Pieces that stand on no step
are counted as "not known". When a source is off or failed, the line says so and the counts it feeds read "not known",
not 0.

A piece stands on the furthest step that a source gives it, so a source that is off or failed also makes the steps before it
not known. The links do not say whether what a project depends
on is done, so the column reads "Depends on". A citation alone is not a dependency, and a declared link of another kind
between the same two projects hides one that was worked out.

**Done when.** The counts match each project's graph, and Hide private masks the names.

## 7. AO9 to AO16

### AO9: landed changes saved while you are away

**Sees.** Nothing new to open. "Saved record" and Spot checks hold what landed while nobody looked, and Landed says that the app
saves by itself. A project whose record could not be written says so on its card and page.

**How.** After a whole look at GitHub (AO3) the watcher knows the newest commit of the default branch and how its checks stand.
If the record lacks either, it reads what the Landed view reads and saves it with the same code (`keep_up.rs`,
`landed.rs`, `record.rs`).

- It is owed by the record, not by memory: a restart reads nothing again for a commit that is saved.
- A new record begins with the newest page. After an absence it reads back to what is saved, ten pages at most; what is then
  still missing stays a gap that the export names.
- A read back that was broken off is finished the next time: the record shows where it stopped.
- One project at a time. Not in a pause, not while GitHub asks to wait, not with "GitHub PRs" off. A pause or a wait also stops
  one that is under way before its next question. A failure is tried again less and less often.
- Without GitHub's answer nothing is saved: git alone cannot tell how a change landed.
- It covers the checkouts that the scan lists, not repositories without one, and it writes only to the app's data folder.

**Done when.** A pull request merged with the page closed is in the saved record and, if flagged, in Spot checks. A commit that is
saved with its checks ended is not asked about again.

### AO10: the briefing

**Sees.** On Home, beside "Needs you": "What moved" (24 hours, 7 or 30 days; a column for each hour or day) and "What is stuck" (a bar
for each reason), each with its list on a click. With "Needs you" (a bar for each project) they answer what moved, what is stuck and what needs the owner. The filter of Home applies to all three.

**How.** No AI and no new question to GitHub. What moved comes from the permanent record (`briefing.rs`), which AO9 keeps up to
date; what is stuck comes from the scan, the last look at GitHub and the runner's jobs (`src/lib/briefing.ts`).

- Stuck means: failed checks on the default branch or an open pull request; a pull request not touched for 7 days; items in
  progress in a project where no work was seen for 14 days (on a local branch, landed on GitHub or in an open pull request); a
  runner job that is parked, failed or blocked. Blocked items and jobs that wait for a decision stay under "Needs you" only. A pull
  request can be in both: "Needs you" says that it is open, "What is stuck" that its checks failed or how long nobody touched it.
- "Nothing landed" and "Nothing is stuck" are said only when everything was read. Otherwise the panel names what is missing:
  a failed or old look at GitHub, jobs not read, projects still being read, and repositories that are not checked out.
- A change with a flag that a person passed in Spot checks no longer counts as one that needs a look.
- It reads the records when Home opens, when the period changes and once an hour, and one project's record when something was saved
  for it or its newest commit on GitHub changed.

**Done when.** The numbers match "Saved record" for the period, and Hide private hides every title.

### AO11: comparing the tools

**Sees.** On the Agents page, above the tables: one row per coding tool with what became of the changes made with it in the last 30
or 90 days or the last year, and a list of what the app can do with each tool.

**How.** Counted from the permanent record (`compare.rs`), for the projects of the organization chosen; nothing is asked of GitHub.

- A tool is told by its signs as the author. Work without a sign has its own row and is never called a person's.
- Of each question only what is known is counted: "18 of 20" leaves out the changes where it is not known. A share in percent is
  given from 10 changes on.
- It names what it leaves out: periods not read, bots without a sign of a tool, weak signs, and changes signed by two tools, which
  count for each.
- The checks of a direct push ran after it landed, so they count as that. A change in two clones counts once, from the
  clone that knows more of it.
- There is no order of merit and no score. The projects and the tasks differ, and anyone can type a sign.

**Done when.** The counts match "Saved record" for the period, and an unknown fact is in neither number.

### AO12: what the runner keeps

**Sees.** The panel of a runner job names its tool and model and says what it used of its limits, such as "Attempt 1 of 2". A job
that stopped stands on the graph at the step where it stopped.

**How.** The runner's database keeps the adapter's name, the model and the step of each agent turn, one line per turn (at first only the last
turn's tool and model, on `runs`). The answers give the last turn's. The step where a
job stopped, its further turns and what it used were in the database already and are now in the runner's answers.

- A model is kept only when it looks like a model's name: letters, digits and `-_.:/@[]`, at most 100. Any other text is dropped.
- Jobs from before have no tool. Their panel says so. A turn has no model until its agent names one.
- The limit on cost is not in the answer, because dollars stay behind the cost switches. The panel's token counts follow Hide amounts.
- `project-runner serve` brings an older database up to date when it starts. Until then the app's reads of it are refused.
- Nothing here starts a job, and no rule in AGENTS.md changes.

**Done when.** A job of the runner shows tool, model and use after a turn, and a stopped job shows its step.

### AO13: the names of the models

**Sees.** Under Cost, the tokens read from Claude Code's usage logs are also split by model. The panel of a session names its model.

**How.** The reader in `usage.rs` takes one more field from each line, the model's name, and nothing else. For a session's panel
the app lists the sessions once more, finds the session by its process id, and reads the end of its own log.

- The opt-in per project stays, and its text now names the models. A permission given before does not cover them, so the app
  asks once again.
- Only something that looks like a model's name is kept, as in AO12. Lines the tool writes itself without any usage are left out.
- A log is read only in the folders the opt-in shows. A session started in another folder, such as a subfolder, has no model here.
- The app keeps no model name in this step: it shows what it read.

**Done when.** The split adds up to the total, and a session's panel names its model or says why not.

### AO14: tokens and results by model

**Sees.** The comparison on the Agents page can also be shown by model: what became of the changes, as in AO11, and beside it the
tokens each model used in the period.

**How.** The model of a landed change comes from its commits: tools write it in the `Co-Authored-By` line, such as "Claude Opus
5.6". The permanent record keeps that name with the other facts of a change. Tokens come from the usage logs (AO13), only for
projects where the owner allowed reading them.

- Kept are the family and the version of a Claude model, and the id of a model that Aider puts in brackets, without the
  provider's path, when it is of a known family and made only of words such ids use. The rest of the line is dropped.
- A change that names two models counts for each. One with a sign of a tool but no model has its own row. Work without a sign of
  a tool is not in this table.
- A change saved before this step has no name until Landed reads it again; the name is then added as a correction.
- The tokens of a model are what it used in the period in the project's folder and the worktrees it has now, also for work that
  never landed. Worktrees that are gone and the lead runner's jobs are not in it. So they are not the cost of the changes in the
  same row, and the table says so. Two checkouts of one repository are read once.
- Tokens follow Hide amounts. There are no dollars here: the price table has one price for all models, so a cost by model would be
  wrong.

**Done when.** The changes match "Saved record" for the period, and the tokens match the split under Cost for the same time.

### AO15: the program lead, switch and preview

**Sees.** At the top of Home: "Program lead". What to start with and what is worth knowing are there always, made by fixed rules without
AI (`src/lib/homeLead.ts`). The AI's note is off. "Set up" has the switch, the model and a tick box for each
project, with a word for those that are private or not known to be public. The exact text the AI gets, for the ticked projects that Home
shows, can be read before anything is sent. In AO15 nothing was sent; AO16 adds that.

**How.** The settings are one small file in the app's data folder, `program-lead.json`; a missing or damaged one means off. The text is made
in `crates/project-core/src/program_lead.rs`, not in the window: it reads the saved record itself, takes the stuck rows from the window,
and leaves out every project that is not ticked, whatever the window asks for.

- What a project says is data between two marks, one row for each fact. Line breaks, characters that cannot be seen, and the marks
  themselves are taken out. Amounts of money, tokens and minutes are replaced where they are written in a usual way; an unusual one can stay.
- At most 50 projects, 20 changes and 20 stuck rows for each, and 40,000 characters of facts. What is left out is counted in the text.
- What was not read is said in the text, so that a gap does not look like a quiet project, and so is the number of ticked projects that are not in it.
- With Hide private on, a text that has facts of a private project is not shown.

**Done when.** A project that is not ticked is never in the text, and the preview is the whole text.

### AO16: the program lead's note

**Sees.** "Write note…" shows the text of AO15, with "Send and write note" under it. The note then stands in the panel as plain text, with its
model, age and the period and number of projects it is about. A run takes from seconds to a few minutes; Home can be left meanwhile.

**How.** `program_lead.rs` runs `claude -p` once for each click: fixed arguments, no tools, no MCP servers, no settings, skills or CLAUDE.md files, no
saved session, the chosen model, 3 minutes and $0.25 at most, in a new empty folder in the app's data folder that is removed afterwards. The text goes to
standard input. Only a short list of variables is passed on, without keys or tokens (the address of a proxy, which can hold its password, is), so it uses the
sign-in of Claude Code.

- The app keeps the last text that was shown, and only that text can be sent, by its number. The window cannot send a text of its own.
- Before a run, the settings are read again: a project that was turned off since the text was made stops it.
- One run at a time, and 5 in any 24 hours. A run is counted before it begins, in `program-lead-runs.json`, so that one that fails or is cut off counts. A
  count that is damaged or more than 7 days ahead of the clock counts as used now, and one that cannot be read as used until it can.
- A run that failed is said on Home until the next text is shown, also when Home was left meanwhile.
- On Windows, when Claude Code was installed with npm, a run that is stopped after 3 minutes may go on by itself until it ends or reaches $0.25.
- The answer must be the JSON of a run that succeeded. Characters that cannot be seen are taken out, and 4,000 characters are kept, in memory only.
- Claude Code adds details of its own to what it sends: the date, the system, the path of the folder and the account's email address (seen with version
  2.1.345). The window says so.
- With Hide private on, a text or note about a private project is not shown, and that text cannot be sent.

**Done when.** The text that was shown is what the program gets, a sixth run is refused, and nothing in the app acts on the answer.

### What was approved

The owner approved AO9 to AO14 on 2026-12-23, with MP4 (the guardrails card) before AO11 and AO12, and with it: the app may save
landed changes while the page is closed (AO9), and may read model names from the usage logs (AO13). Each gets its own
section here in its pull request. A rule change that this does not name is asked for first.

The owner approved AO15 and AO16 on 2026-12-24, with these choices and the wording of the rule for AGENTS.md and SECURITY.md. The
rule went into those files in AO16, with the code that it allows.

| Question | Decided |
|---|---|
| When it may run | Only on the owner's click, never by itself |
| What it may read | Only the facts of the briefing on Home, for projects turned on one by one; private ones are off until turned on |
| Its model | Picked in the app: Haiku, Sonnet or Opus, with Sonnet at first |
| Its limits | 5 runs a day, failed ones included, and $0.25 for each run by Claude Code's own estimate |

## 8. Sentences that become untrue

| Where | What it says today | Step |
|---|---|---|
| README, "Privacy and cost data" and "Project layout"; SECURITY.md; CONTRIBUTING.md; `docs/PROGRAMME_COST_DESIGN.md`; `lead-runner.md` section 3 | Sessions are listed only for, or only while showing, Hand to agent | AO4 |
| README, "Privacy and cost data"; CONTRIBUTING.md, release check | When GitHub is asked | AO2, and AO3 for what is asked |
| README, the Home row | "Needs you" comes from what the scan already read | AO4 |
| README, on what is kept and when it is read again | A return to the window reads again | AO2 |
| README, "Landed" and "What is kept"; `managed-program.md`, 5.1 and 10 | The record is written only when the Landed view loads | AO9 |
| `managed-program.md`, section 4 | Scans and Home cost nothing more | AO3 |
| `lead-runner.md`, "As built (D2)" | The runner is asked only while Live is open | AO4 |
| README, on starting and closing the app | Nothing about running with the window closed | AO5 |
| README, "Privacy and cost data" | The app sends nothing anywhere | AO16 |

The app itself still opens no connection: GitHub is asked through `gh`. The release check has to include an idle hour with
the window hidden once AO5 is built.

## 9. Privacy and risks

- `claude agents --json` runs all the time instead of only while one view is shown. The app gives it no project or cost data.
  Any request that program makes is its own. Pause (AO5) stops it.
- GitHub's hourly limit is shared by the watcher, the pages, the runner and everything else that uses the same sign-in.
  Many projects in motion can use a large part of it, so the watcher keeps a share free for the owner's own clicks.
- The settings and state files hold a folder path, a switch, repository names, numbers and commit ids. No titles.
- The program lead's settings hold the folders of the ticked projects and the name of a model; its count holds times. Its text and note are not
  saved. The text goes to Anthropic.
- A quiet watcher can look like a quiet project. That is why each project shows its age and its failures.
- A placement on the graph is worked out, not reported. Each piece says how it is known.

## 10. Phasing

The order of work and the state of each step are the rows AO1 to AO16 in `ROADMAP.md`, under "Always-on graph". They are not
listed again here, so that the app counts each step once. Each step is one pull request. The app reads one
dependency per row, so AO3, AO4 and AO6 are in one chain. AO7 and AO8 can be built side by side.

## 11. Choices made in this spec

- AO1 to AO14 are built, and then the work stops (decided by the owner on 2026-12-23). AO15 and AO16 follow (decided on 2026-12-24).
- The graph sits in each project's Plan tab and as a strip on Program, with no new entry in the sidebar (decided by the owner
  on 2026-12-23).
- The watcher runs inside the app (decided by the owner on 2026-12-23).
- This work goes ahead of the guardrails card, MP4 (decided by the owner on 2026-12-23).
- GitHub's event stream (`gh event listen`) is not used: it covers pull requests only and does not repeat what was missed.
