# Spec: lead runner and agent tracking

Status: built (rows A1 to E2 in [ROADMAP.md](../../ROADMAP.md)); the C5, C8 and C9 follow-ups and the first real run (AR4) are rows there. The decisions in section 8 come from the queue the owner approved on 2026-12-21. Code claims
were checked against commit `e15beb3`.

This spec reverses, for a separate binary only, the version 1 choice in [RUNNER_DESIGN.md](../RUNNER_DESIGN.md) section 10
(no unattended runner) and, for jobs that binary runs, decision 4 in
[PROGRAMME_COST_DESIGN.md](../PROGRAMME_COST_DESIGN.md) section 9 (no hard enforcement).

## 1. Goal

Oratio Vibe shows what is done, in flight, blocked and next, and can hand an approved queue to a session the owner
watches. Nothing acts on its own and nothing shows work as it happens: a person has to notice a merge and start the next
item. This spec adds:

1. **A runner.** A management layer that starts the next approved item when the previous pull request has merged and the
   default branch is green, within limits it enforces.
2. **Live job telemetry.** State, time, tokens, estimated cost and a step feed per job.
3. **Agent tracking.** Which agent (started by the runner or not) worked on which pull request, commit and branch, with a
   confidence level.
4. **A product view.** Progress over time, lead time per item and the agent behind each item.

The work ships in two layers. The observe layer (phases A and B) stays read-only and is useful on its own. The act layer
(phase C onward) is the runner.

The control layer is a thin, deterministic state machine in Rust in this workspace. Starting the next item on a merge is a
reaction to GitHub events, not a conversation between models, so CrewAI, LangChain, AutoGen and OpenBot are not adopted.
Coding agents are driven through their own headless modes.

## 2. Non-goals

- **The app and the MCP server do not start acting.** `crates/project-core` stays read-only, the MCP server gets no write
  tool, and the runner is a separate binary that does nothing until the owner turns it on.
  (Since GS6 the MCP server can save drafts of new projects in the app's data folder, once the owner allows it, and still writes to no repository: [guided-start](guided-start.md) section 7.)
- **The runner never merges.** It has no merge call. At most it turns on GitHub's own auto-merge (section 4.3).
- **No hosted service, inbound port, webhook server or tunnel.**
- **No LLM in the control loop.** Planning and review happen inside a job, in the coding agent.
- **No control of agents the runner did not start.** They are observed only.
- **No reading of vendor admin consoles** for other agents' spend. That would be a later, separate opt-in if their APIs
  allow it.
- **No attribution from writing style.**
- **No automatic repository cloning across an org.** Which repositories are enabled is the owner's explicit list.

## 3. What exists today

Paths are in `crates/project-core/src` unless they say otherwise.

| Part | What it does | Where |
|---|---|---|
| Scanner | Finds projects, reads trackers generically, git state, open pull requests through `gh pr list`, code TODOs | `scan.rs`, `parse.rs`, `git.rs` |
| Agent detection | Marks a project agentic from instruction files, `Co-Authored-By` trailers in the last 100 commits, and `claude/`, `codex/`, `copilot/`, `cursor/`, `agent/` branches. No per-commit or per-pull-request attribution | `scan.rs` |
| Run queue | Orders unfinished items, holds blocked or claimed ones with a reason, hashes item text | `queue.rs` |
| Hand-off and run record | Delimited item data, per-item and per-run limits as a request, planned and actual figures | `handoff.rs`, `runcost.rs` |
| Launch | Opens Claude Code or Codex in a terminal the owner watches | `src-tauri/src/launch.rs`, `src-tauri/src/lib.rs` |
| Ledger | Reads `*_RUN.md`, resolves each row's pull request state | `ledger.rs` |
| Live sessions | `claude agents --json`, about every 15 s while the app is running and not paused (busy, idle, waiting) | `sessions.rs` |
| Usage and cost | Token usage from Claude Code's local logs, price table, budgets, forecasts, exports | `usage.rs`, `prices.rs` |
| Remote reads | `gh api --method GET` for repositories that are not checked out, opt-in | `remote.rs` |
| Cross-repo | Manifest, orgs, programmes, links | `manifest.rs`, `org.rs`, `programme.rs`, `links.rs` |
| Privacy | Private repositories' item text withheld from MCP, CLI and exports | `share.rs`, `visibility.rs` |
| Worktrees and cleanup | State and evidence; guarded removal through `worktree-core` | `worktrees.rs`, `cleanup.rs`, `src-tauri/src/cleanup.rs` |

The gaps: no event source, job state or runner; no headless launch, so no event stream or session id tied to a job; usage
is linked to a run after the fact; no timeline of which agent touched what; limits cannot be enforced.

## 4. Architecture

Three layers: the Tauri app is the interface, the runner daemon manages jobs, and the agents sit below it, either launched
by the runner or only observed on GitHub.

### 4.1 Event source

Watches each enabled repository for: pull request merged or closed, check runs finished, default branch green or red, new
commits and new pull requests.

- **Default:** the local daemon polls GitHub through `gh api` with conditional requests (ETag) every 60 s. The read half
  lives in `project-core` (queries only). Any `git fetch` belongs to the runner crate, because it writes to the repository.
- `git::run_timeout` returns only the first line of stderr when a command fails, and `gh` is expected to report "304 Not
  Modified" as a failure. Phase B3 must check this and treat 304 as "unchanged", not as an error.
- **Back-off:** respect rate-limit and `Retry-After` answers, cap requests per cycle, and treat an unreadable repository as
  unknown. Unknown never counts as merged or green.
- **What counts:** a job's pull request is the one whose number the runner recorded, whose head branch is in the same
  repository (never a fork) and whose base is the default branch.
- **Green** means every required check concluded successfully on the current head of the default branch. No result, a
  pending check and a cancelled check all mean "not yet". **Red** means a required check failed there.
- **An empty or unreadable required list is never green.** The runner does not launch in such a repository.
- **A required check that runs only on pull requests** never appears on the default branch. The owner lists such checks
  when enabling the repository, and they are judged on the merged pull request's last head instead. At least one required
  check must run on the default branch, or the runner does not launch.

**GitHub Actions mode (documented alternative, private repositories only).** A workflow on `pull_request` closed and merged
runs the next item in CI with the Claude Code GitHub Action. It needs an API key as a repository secret and keeps queue
state in the repository. Phase E1 documents it with an example. It is not for public repositories.

### 4.2 Queue and state store

SQLite in the app's data folder: `jobs`, `job_events`, `runs`, `turns`, `usage` and `audit`. A run is one attempt at a job. Each agent
turn of a run has its own line in `turns`: when it started, its step (`build`, `fix checks` or `fix review`) and the names of its tool
and model. A job is one approved queue item. The
existing queue rules and hand-off remain the source of approved items; the ledger file becomes an export of this state.

| State | Meaning | Next | Ledger word |
|---|---|---|---|
| `queued` | Approved, waiting | `launching`, `blocked`, `parked` | `queued` |
| `launching` | Worktree, branch and agent process being set up | `building`, `failed` | `building` |
| `building` | The agent is working | `PR open`, `needs decision`, `failed` | `building` |
| `PR open` | Pull request created | `checks running`, `in review`, `merged`, `needs decision` (closed unmerged) | `in review` |
| `checks running` | Required checks not finished | `in review`, `building` (fix), `failed`, `merged`, `needs decision` (closed unmerged) | `in review` |
| `in review` | Waiting for a merge (the owner, or GitHub auto-merge) | `merged`, `building` (review comments), `needs decision` (closed unmerged) | `in review` |
| `merged` | Merged into the default branch | `done`, `needs decision` (default branch red) | `merged` |
| `done` | Default branch green, totals recorded | final | `merged` |
| `parked` | Set aside by the owner, or stopped | `queued` | `parked` |
| `blocked` | A dependency is not done | `queued` | `blocked` |
| `needs decision` | Only the owner can continue (the reason is recorded) | `queued`, `parked`, `done` (already merged and the default branch is green again) | `needs decision` |
| `failed` | An attempt ended without a usable result | `queued` (second attempt), `needs decision` | `blocked` |

Any state before `merged` can also go to `parked` (the owner stops the job) or `needs decision` (a limit is hit).

A job with a recorded pull request follows that pull request in every state except `done`, including a fix turn in
`building`, `parked`, `failed` and `needs decision`: an observed merge moves it to `merged`, and closing it unmerged
moves it to `needs decision`. A running agent turn is stopped first.

Transitions are a pure function of state and event, tested without processes or a network. The intent is written before the
side effect it causes, so a restart can tell what may have happened and check it instead of repeating it.
A restarted runner that finds on GitHub a pull request it never recorded records it: a job that was building moves to
`PR open`, and any other launched, unmerged job keeps its state and follows it. A further agent turn needs the same
approval check as a launch. A runner that another has replaced (it started a turn for the job itself, or started before the
runner that now holds it) cannot fail that job, ask for a decision on it or start a fix turn; a queued job can be launched by
any runner.

### 4.3 Runner

A new crate and binary, `project-runner`, off by default and enabled per repository.

- **Scheduling.** It takes the next queued job when its dependencies are merged and `done` and the default branch is green.
  One job per repository at a time (a run lock), at most three across repositories.
- **Set-up.** A clean-start check, then a fresh worktree and a `queue/<item>` branch. The slug is generated from a limited
  character set with a length cap, never copied raw from item text.
- **Claims.** `queue.rs` treats only agent-prefixed branches as claims and `queue/` is not one of them, so phase C3 must add
  it, or an attended session could pick up an item a job is building.
- **Launch.** The agent starts headless with the dev-lead prompt and one item as delimited data, with arguments passed
  directly, not through a shell. The launcher rules in [AGENTS.md](../../AGENTS.md) apply: validate, quote and test.
- **Publishing.** The agent commits in its worktree. The runner pushes the branch and opens the pull request with its own
  credential, so the agent needs no GitHub credential and every outward action is in the audit log. (This is a choice made
  by this spec; see section 11.)
- **Watching.** It follows the pull request until merge. A failing check or a review comment from the owner starts a further
  agent turn inside the same job and its limits.
- **Auto-merge (phase C7).** Off by default per repository. The runner may turn on GitHub's native auto-merge only after it
  reads from GitHub that protection with required checks is active on the default branch and that those checks include an
  independent code and security review (section 7.1). If any of that cannot be read, or the required list is empty, it does
  not. Nor does it for a pull request that edits build or check scripts or removes or skips a test.
- **Cleanup.** After a merge, worktrees and branches go through `worktree_core::actions`, never a raw delete. AGENTS.md
  today allows cleanup writes only in `src-tauri/src/cleanup.rs`; phase C3 must change that rule in the same pull request
  that adds runner cleanup, keeping the switch, the allow-list and a test.
- **Pause.** The runner stops launching when the default branch is red, a job needs a decision in that repository, two
  attempts at a job have failed, or the owner presses stop. The reason is stored and shown.

**As built (C5, limits and global stop).** `runner.json` takes `limits` (`tokens`, `usd`, `turns`, `minutes`; defaults
2000000, 10, 100 and 60), which cover a whole job over every attempt and fix turn. A value out of range turns the runner
off; no limit can be switched off. Every agent turn goes through `supervise::run_turn`: it refuses a job that has used up
a limit, lowers the turn's time and dollar ceilings to what is left, checks tokens, turns and estimated dollars as usage
arrives (about one message of overshoot), writes the counters during the turn, and moves a job over a limit to `needs
decision`. Turns are the model messages the runner counts. Each turn is charged the higher of the agent's own estimate
and the owner's price table, on top of the turns before it; a turn that ended without the agent's estimate blocks further
turns until there is a price table. The global stop is
`project-runner stop` (a `stop` file in the data folder, lifted by `resume`): no launch or fix turn starts, a running turn
is ended and its job `parked`. Turning the runner off does the same to a running turn. The app's Settings page shows the limits and changes
them in a `runner.json` that the runner accepts; it never creates the file and changes no other setting. A change holds from the
next agent turn.

### 4.4 Agent adapters

One trait: start a job, stream events, stop, report usage and session id.

| Adapter | How | Phase |
|---|---|---|
| Fake | Scripted events, for tests | C2 |
| Claude Code | `claude -p` with streamed JSON. The Claude Agent SDK is the alternative, but it has no Rust library, so it would add a helper process | C2 |
| Codex | Its non-interactive `exec` mode | C8 |
| Generic | Agent Client Protocol, for other CLIs | C9 |

Each adapter declares what it can report and restrict (usage, turns, tool allowlist, sandbox). The runner refuses a job
whose limits or restrictions the adapter cannot honour; it never records them as enforced when they are not. Flags and
event formats are confirmed against the installed tool's version when the adapter is built, not assumed from this spec.

**As built (C8, Codex).** `adapter::codex` runs `codex exec --json` with the workspace-write sandbox, the network, MCP
servers, web search and approval prompts turned off, the owner's Codex settings and command rules ignored, and the same
prompt, environment and isolated `gh` and git settings as Claude Code. The agent is told not to commit. **It has only
been run against a fake program.** No Codex was installed where it was built, so its flags, configuration keys, event
shapes and token fields are unconfirmed, and it checks no minimum version. It refuses a job on Windows, a job that names
folders to hide (its sandbox is expected to limit writes, not reads) and a repository with a `.codex` folder. It has no
tool allowlist. It takes no dollar limit, so it needs a price table. Tokens are expected only when a turn ends, so during
a turn only the time limit, the stop and a turn count (messages, commands and file changes) act; a turn that reported
no usage sends the job to `needs decision`, unless it was stopped or was an agent error with nothing counted.
The merge loop (C4) refuses it: Codex has no tool allowlist and cannot be run without a shell, so it could run any
command. It also could not hide the `control/` folder from it.

**As built (C9, generic ACP).** `adapter::acp` starts a given program with given arguments and speaks the Agent Client
Protocol (version 1) over its standard input and output: `initialize`, `session/new`, `session/prompt`, with the same
prompt, environment and isolated `gh` and git settings as the other adapters. It offers no file or terminal methods and
no MCP servers, allows one call at a time of a file tool whose paths are all in the worktree and outside `.git` (and,
for a change, are not the worktree itself), rejects every other permission request, and ends a turn whose agent reports
running another kind of tool or a rejected call, or changing a file elsewhere. A call reported failed without having been
rejected counts as run, and only the paths in a call's locations and diffs are seen. **It has only been run against a fake program**, so method names, fields, tool kinds, stop reasons and token
fields are unconfirmed against any real agent. **The protocol cannot enforce any of this inside the agent**: an agent
runs its own tools, asks permission only when it chooses to and names their kind itself, so the checks on what it reports
act after the fact. The adapter therefore declares no tool allowlist, no sandbox, no dollar or turn limit and no live
usage, and **the merge loop refuses it**. It refuses a job with a shell, allowed commands, denied folders, a model or a
dollar limit. Usage is read from the answer to the prompt when both main counts are there; a turn without it sends the
job to `needs decision`, unless it was stopped.

### 4.5 Telemetry

Per job: wall time per state from job events; tokens in the four classes (input, output, cache creation, cache read) and
estimated dollars from the agent's result messages; tool calls as a step feed of tool names and file paths, **never file
contents, command output or message text**. The token figure that budgets and limits read is the existing one
(`CostFigure.tokens`: input plus output plus cache creation). Tokens come first; dollars are marked as estimates and
computed with the versioned price table. The existing usage-log reader stays as the measured cross-check, and a large
difference is shown.

Cost figures keep every gate in the cost design: off until turned on per project, stripped from MCP and CLI by default,
kept out of public ledgers and pull request text. Token and minute figures follow the same paths.

### 4.6 Agent activity detector

`project-core::agents`, read-only: classifies pull requests, commits and branches by agent from a fixed signal table
(section 6), tested on anonymised fixtures.

### 4.7 Interface

In the Tauri app:

- **Live tab:** one lane per job with state, elapsed time, token meter, pull request and check badges, step feed, and stop
  and pause buttons.
- **Agents view:** which agent works where, per repository and org, with pull requests opened, merged and abandoned,
  commits, files touched, lead time from first commit to merge, CI minutes and roadmap items delivered. Token and dollar
  figures appear only for jobs the runner launched or logs the usage reader reads.
- **Product timeline:** roadmap progress over time from the tracker's git history, with the agent and lead time per item.

The existing rules hold: every state has a glyph and a word, never colour alone; "Hide amounts" and "Hide private" apply.

### 4.8 Interfaces

- **App to runner:** a local socket (a named pipe on Windows) owned by the user, not a network port. Status reads and a
  fixed set of control messages: approve, start, pause, stop. Messages are size-capped and parsed strictly.
- **MCP and CLI:** stay read-only and gain job and agent read tools, including `get_agents`. They follow the same
  private-text and cost withholding as today's tools. Starting, stopping and approving stay in the app. (Amended: the `project-runner` binary also takes an approval typed at a terminal; see "As built (approval)" below.)
- **Ledger export:** the runner writes the state out in the existing ledger format, so `ledger.rs` reads it unchanged.

**As built (D2).** The app asks the socket for `status` about every 15 s while it is running and not paused, for Home and the project cards. The Live tab asks it for `live` every 5 s while it is open, and a panel on the graph that shows a job asks once, and again when the job changes state: the 20 jobs that matter most,
each with what its agent reported (tokens, estimate, containment warning, latest 20 steps), its tool and model, and what it used of its limits. `project-runner` keeps that
report in `control/live/`, written by `feed::run_recorded` around an adapter turn. The merge loop (C4) calls it,
so while only `serve` has run the lanes show state, time and pull request only. Checks and the flags for build or check files and
removed or skipped tests are read by the app through `gh` queries (`project-core::pull_view`), only with "GitHub PRs" on.
The flags are hints from file names and diff lines.

**As built (D1).** `crates/runner-link` holds the protocol, the client the app uses and the transport; `project-runner
serve` listens, only while the settings file turns the runner on, and reads the settings again for every request. The
socket, the per-start secret and a single-instance lock are in `control/` under the app's data folder. Both ends prove
they hold the secret before a request or an answer is used. A killed runner leaves the secret and the socket behind until
the next start replaces them. D1 answered only `status`; D3 (below) answers the controls but `approve`. C4 denies
agents the `control/` folder (not the whole data folder, which also holds the job clones) and, before a turn, makes it
closed to other users, as `serve` does.

**As built (D3, controls and audit log).** (`approve` was answered later, see below.) The Live tab sends one message per click. `stop` parks one job, which ends a
running turn at its next heartbeat (about a second). `start` queues a parked, blocked, failed or needs-decision job
again, only for a listed repository. `pause` and `resume` hold one repository (a file under `paused/` in the data
folder): no launch or fix turn starts there, and a running turn finishes. `stopAll` and `resumeAll` set and lift the
global stop of C5; `stopAll` also works with the runner turned off. **None of them launches an agent**: nothing does
until the merge loop (C4). `approve` is still refused, because approving needs the tracker row and the dev-lead prompt
read from the default branch. The controls work only while `serve` or `run` runs; `project-runner stop` works without it. The
audit log gains `stop all`, `resume all`, `pause` and `resume` lines, which have no job; a line that lets more happen is
written before the change (and the change is refused if it cannot be), one that stops something after it. `project-runner
stop` and `resume` write the same lines when they can, and never fail for want of one. The tab shows the newest 100 lines.

**As built (approval).** `approve`, left open by D3, is answered by `project-runner::approve`, in the app over the socket and on
the command line as `project-runner approve`; `project-cli` and the MCP server stay read-only, as above. A second read,
`candidates`, lists a tracker file's unfinished rows. Both read the default branch with the runner's stored token, only with
the runner on and for a listed repository. The owner is shown a row and confirms; the message carries a digest of the
repository, file, row and prompt, and the runner reads again and refuses if it differs. The record is the one of C1: a SHA-256
of the file with the row and its check, and of `prompts/dev-lead.md`. The command line also asks for a typed
confirmation at a terminal. Neither can approve an existing job again after its row changed (`Store::reapprove`); the changed
row can be approved as a new job. Approving starts nothing.

**As built (C10, the whole row).** What the owner is shown, what the approval is a hash of and what the job's prompt holds are
one text (`approve::approved_text`), as the file has it, with formatting and link targets; only white space is collapsed:

- the whole row on one line: every cell of a table row, the Status cell too, however many there are; or a list row with the
  lines its text goes on in. The mark of a checkbox is not part of it;
- its acceptance check, on a second line that starts with "Done when:", wherever the parser finds it: a column, the row, or a
  line below the row with the lines its text goes on in and what is nested in it, also where the "Done when:" line itself is
  empty. One that stands in the row is so shown twice.

A row longer than 240 characters, a check longer than 300, either with hidden or invisible characters, or an empty "Done when:"
line with nothing that could be read below it cannot be approved. Nor can an item whose check, as far as it was
read, ends in ":", since it only says that more follows.
Other lines under the row, the headings and the names of a table's columns are not shown and not covered. A change to any of the
text makes approving refuse, and stops an approved job for the owner at its launch or next further turn. A changed Status cell
does so too; a checkbox that changes from `[ ]` to `[~]` does not. In the prompt the text stands between the data marks, cleaned
line by line. The stored hash has a scheme of its own, so an approval from before this change matches nothing: its job
waits for the owner. An item is approved again once its job is not under way: stop the job, or let it ask for a decision, and
stop it there, since a job that needs a decision holds its repository. The record also keeps a hash of the item's
short text without its check. While a job is under way, or failed and about to be tried again, no other job is queued for an item
of that text, unless the row that the job was approved for still stands beside it. A branch that an earlier job left is no claim
against an item, unless its pull request is still open. The branch of a table row
whose first cells hold fewer than two plain words is named after all its cells, or else after a hash. Where a
table row's first two cells do not name its task (an id and a priority, say), what holds it before a launch (what it waits for,
"blocked by", an open pull request or question, a branch) is read from all its cells. For any other row it is still read from
those two, so a task in a third column after two cells of words does not hold it. The item hashes of trackers (`queue::item_hash`) are unchanged.

**As built (D4).** The usage figures are the counters `supervise::run_turn` writes (C5). The merge loop calls it. After each change the runner writes one ledger per repository to `runner-ledgers/` in the app's data folder, never
into a repository: state, pull request, tokens (input, output and cache creation) and agent minutes (time launching or
building, from job events; a recovered turn counts only to its last heartbeat). `project-runner export` rewrites them. The files carry no dollar figure: the
dollar counter the runner's database keeps to enforce limits (C5) is not exported, and "delete every cost record" does
not clear it. The app prices the tokens at the newest price table's blended price, only with cost tracking on. Hand to agent, Cost and the programme roll-up add these figures to
budgets, token budgets and forecasts; a pull request the session ledger already lists is not counted again. The CSV and
Markdown exports still cover the session ledger only. `get_jobs` and `project-cli jobs` read the same files, under the
run ledger's two switches. The app reads the files, not the socket, so figures show while `serve` is not running.

## 5. How a merge starts the next job

1. The event source sees pull request 12 merged into the default branch and matches it to job 12.
2. The job becomes `merged`. The runner waits for the required checks on the default branch.
3. When green, the job becomes `done` and its totals are recorded.
4. The runner picks the next approved job whose dependencies are `done`, re-reads the tracker row from the updated default
   branch, and checks that it matches the approved hash and is not already finished or claimed.
5. It checks the repository is still enabled, protection is still in place and no limit or pause applies, then launches.
6. If the default branch is red, the row changed, or a job needs a decision, it does not launch, and the app shows why.

A missed event costs only time: every poll compares current GitHub state with stored job state, so a restart or a sleeping
laptop catches up.

### 5.1 As built (phase C4)

`project-runner::merge_loop` is this flow as a library. `project-runner run` runs it ([agent-roles.md](agent-roles.md), AR2): a pass about every 30
seconds between jobs, the app's socket answered from the same program, and Ctrl-C handled as a stop of the caller's, which parks a running job.
Its own calls to `gh` and `git` are in process groups of their own, so that Ctrl-C does not cut off a write. The cleanup of a merged job
through `worktree-core` is not: Ctrl-C during it can leave a finished worktree behind.

- Every agent turn goes through `supervise::run_turn` (C5), which alone records usage and sends heartbeats, and is
  recorded in the live feed (D2). The loop adds no usage of its own.
- **The agent gets no shell**, on any platform: it reads and edits files, and the runner commits what it leaves.
  Claude Code runs some read-only commands, such as `ls` and `cat`, with no allow rule (per its documentation; not
  tried with a session), so a shell cannot be held to the commands `AGENTS.md` names. The agent therefore runs no
  build or test itself, and the loop takes no allowed commands: CI runs them, and a failing required check gets the
  further turn. Giving the shell back needs a way to deny every other command, tried with a real session, or wider
  wording in `AGENTS.md`.
- Settings are read again before each repository, so one turned off during a long turn elsewhere is left alone.
- The global stop, the settings and the job's ownership are looked at again before the commit, the push and the
  pull request. A stop there parks the job; a parked job with an open pull request is the owner's to finish, and nothing further is
  launched in that repository until it is merged or closed.

- When a merge is first seen, the default branch is read again, so its colour is never the one from before the
  merge.
- The event feed (B3) only says when to look. Every decision reads GitHub again with the runner's token. With
  nothing in the feed, a repository is still read every five minutes.
- One pass is sequential and blocks while an agent works, so jobs in different repositories do not yet run side by side.
- The tracker file comes from the job's approval; the dev-lead prompt is read from `prompts/dev-lead.md` on the
  default branch. A repository that keeps it elsewhere cannot be launched.
- Each version the runner pushed whose required check fails gets one further turn. A turn that pushes nothing new needs a decision. The turn is given the names of the
  failed checks and, for jobs on GitHub Actions, the end of the job's log up to its last error, read with the runner's token: cleaned of terminal codes and
  hidden characters, at most 6000 bytes for all of them, as data between marks, and not stored. A log that cannot be read is said to be, and the turn starts all the
  same ([agent-roles.md](agent-roles.md), AR3). Review comments start a turn
  only for the account named in `reviewers` in `runner.json` (off by default: a personal token could post as that
  account), and a job gets at most four further turns in all.
- A further turn is started only while the pull request's head is the runner's latest push, and nothing is pushed
  if the pull request changed during the turn.
- The runner does not push a branch that changes `.github/workflows/` or `.github/actions/`, or that puts a file or
  link where those folders or `.github` are. It never reads the
  clone's commit-graph, and runs `git fsck` over the clone before that comparison, because the agent can write
  there. A repository whose history `git fsck` reports errors in cannot be pushed. An agent that is not contained
  is still not held by this: GitHub refusing workflow changes to a token without that permission is.
- A pull request that was opened and never recorded is adopted only on a branch this database saw pushed for the
  job (stored as a hash), in the same repository, on the default base and not older than the job. A runner that
  stopped is noticed only where its process can be checked, not on Windows.
- A merged job holds its repository until the default branch and its pull-request-only checks are green; the pause
  reason says so, and a failed pull-request-only check needs a decision. At least one required check must be left
  out of `pull_request_checks`, or nothing is launched.
- Clone, fetch, `ls-remote` and push use the stored token, so a private repository works. Cleanup after a squash
  or rebase merge asks `gh` with its own sign-in, and without access to the repository it keeps the branch.
- Network errors are not retried within a turn. A failed fetch, push or pull request call fails the attempt: a
  first attempt runs the agent again (and may leave its earlier `queue/` branch on the remote), a further turn
  needs a decision.
- Review text is cut to a fixed size; what does not fit is read for a later turn. Anyone with write access to the
  repository can edit a reviewer's comments, and so change what the agent reads.
- The agent is denied the database, the settings, the local socket's `control/` folder (phase D1) and what the
  runner keeps for other jobs (their clones, worktrees, scratch folders and the exported ledgers), named one by one as they are when the turn starts. The list grows with the jobs a repository has had, and is passed to the agent as
  a command line argument, which the system limits.
- Review comments under "Changes requested" or "Comment" and line comments are read; plain conversation comments are not.
- The stored token is in the OS keychain and may be within reach of an agent that is not contained. Required
  review on the default branch is the barrier against such an agent, not the runner.
- Only an agent with a tool allowlist is run, so Codex is refused before a launch and before a further turn, and the
  reason is stored.
- Parking a job frees its run lock up to about a second before the turn notices (D3). The loop therefore holds a lock
  of its own for the repository (a file under `runner-turns/`) from before a turn starts until its push and pull
  request are done, and starts nothing while another process holds it.

### 5.2 As built (phase C7, auto-merge)

Off unless `runner.json` names the repository:
`"auto_merge": { "owner/name": { "review_check": "security review", "review_app": 123 } }` (`method` is `squash`, the
default, `merge` or `rebase`). The runner never merges; it asks GitHub to (`enablePullRequestAutoMerge`, tied to the
pushed head) and withdraws that request (`disablePullRequestAutoMerge`). Both are audited first.

- **Asked only while all of this holds:** the job waits for its merge; the head is the runner's latest push; the
  repository is not paused or stopped and its default branch is green; the repository check of C6 passes with no review
  gap (code owner review for the paths in 7.1, no bypass, a non-admin identity, every required check bound to an app);
  a ruleset dismisses approvals on a new push; `review_check` is required, bound to `review_app`, which is not GitHub
  Actions and reports no other required check; no ruleset merges through a queue (asking would queue a ready pull
  request, which turning auto-merge off does not undo); every changed file's diff was read and passes the check below; and,
  where `reviewers` names an account, all its reviews and line comments were read and none is waiting for a turn (a
  request for changes with no text is waiting too, so the owner merges that one).
- **The change check** refuses edits to build, check, lint, format, dependency-lock and instruction files (a list of
  known names, so not every tool's), removing or renaming a
  test file, any removed line in a test file, removed lines that look like tests or assertions elsewhere, added skip
  markers and most added `cfg` conditions. It reads file names and diff lines, so a test weakened by added lines alone
  passes it; the independent review is the barrier for that.
- **Withdrawn** when any of these stops holding, on the next pass that reads the repository (at most five minutes
  later while the loop runs; a stop or a pause every pass, also while GitHub asks the runner to wait), before a
  further agent turn on the job, and always before the runner pushes to the pull request again. No further turn starts
  while the runner's request may still be on. Once the runner has asked on a pull request, it cannot tell its request
  from one the owner made later on the same one, so it turns off either when a condition stops holding. A job's next
  pull request starts clean. If auto-merge is on at push time and the runner cannot or may not turn it off (the owner
  turned it on), nothing is pushed and the job needs a decision. The same holds for an open pull request on the
  job's branch that the runner never recorded. Where the runner never asked, what the owner turned on
  is left alone.
- A request turned off by the owner or GitHub is not repeated for the same head. There are at most three requests for
  one head, counting both those GitHub refused and those the runner withdrew itself (a stop, a pause, something
  unreadable, a comment); after that it is the owner's. A pull request that could be merged already is refused by
  GitHub and left to the owner.
- **Limits.** A reviewer's comment made after the request is seen on a later pass, and GitHub may merge before that;
  the required review check is the barrier. Withdrawal happens only while the loop runs, and nothing is sent once the
  runner is turned off or the repository is removed from `repositories`, also when that happens during a turn
  (removing it from `auto_merge` alone does withdraw). Nor is anything withdrawn when the process is not running (`project-runner stop` alone withdraws nothing) or a long agent
  turn blocks the pass. Turn auto-merge off on GitHub in those cases. GitHub itself counts a `neutral` or `skipped`
  required check as passed, so the reviewer must report `failure` when it does not approve. The runner cannot tell
  that the reviewer is independent: naming it is the owner's statement. None of this has been run against real GitHub.

## 6. Agent tracking signals and confidence

| Signal | Example | Confidence |
|---|---|---|
| Pull request or commit made by a GitHub App or bot account | The account type is `Bot`, or it was performed through an app | High |
| Agent session link | Coding-agent commits that trace to session logs; a session id recorded by our own runner | High |
| Local session | `claude agents --json` today; Codex session files and processes later | High, for local work |
| Commit trailer | `Co-Authored-By:` naming an agent | High when present |
| Head branch prefix | `copilot/`, `cursor/`, `codex/`, `claude/`, `devin/` | Medium: people can name branches this way |
| Checks and reviews by an agent app | An agent's review or workflow run on the pull request | Medium: involvement, not authorship |

- No signal means "unknown", never "a person".
- Several agents on one item are all shown, with their signals.
- **The table is a hypothesis until phase A2 proves it** on real metadata, because vendors change how they sign work. For
  example, the pull request author alone may not identify a coding agent that opens work on a user's behalf.
- Fixtures are anonymised: no repository, person or organisation names, titles, bodies or addresses.
- Trailers and branch names can be typed by anyone. Attribution is reporting only and **never grants trust**: no security or
  scheduling decision reads it.

## 7. Threat model additions

An unattended agent running with the owner's access is the main new risk. Every control here belongs to the first runner
release, not a later hardening pass. These meet the list in RUNNER_DESIGN.md section 10. **No real job may be launched
before phases C5 (limits) and C6 (credentials and protection check) and the containment controls of 7.2 (C2 and C3) are
in**, whatever the dependency table allows.

### 7.1 Risks from the approved design

| Risk | Control |
|---|---|
| Runner or agent uses a broad token | A fine-grained token or GitHub App limited to the enabled repositories: contents and pull requests write, checks and Actions read, no admin, no workflow permission. The agent's own CLI login is separate. Tokens in the OS keychain, never in data files or a repository |
| Agent weakens the checks that gate it | No workflow permission; CODEOWNERS and a ruleset require the owner's review for `.github/`, `AGENTS.md`, `CLAUDE.md` and `prompts/`; required checks are set in branch protection, not in files the agent edits |
| Bad code merges on its own | No merge call. Native auto-merge only after protection with required checks is confirmed; off by default per repository |
| No second reviewer: the agent that wrote a change is the only one to judge it | By default the owner reviews and merges. Auto-merge also needs a required code and security review check from a reviewer other than the authoring session, bound to its own app and set up by the owner. The runner cannot write that check, and no item in section 9 builds the reviewer, so auto-merge stays unavailable on a repository until one exists |
| Prompt injection from tracker rows, issues, comments or web pages | Item text goes in as delimited data; comment commands accepted only from the owner's account; the tracker row hash re-checked before launch |
| Agent reaches secrets or the network | Own worktree per job, tool allowlist, no secrets in its environment, the CLI's sandbox or a dev container where available, no `.env` copied into worktrees |
| Runaway spend or a stuck job | Enforced limits per job (tokens, estimated dollars, turns, wall time), a run lock per repository, a global stop, automatic pause when the default branch is red or two attempts fail |
| Cost data leaks through public repositories | No cost columns in public ledgers, MCP and CLI strip figures by default, run records stay in the app's data folder |
| Nobody can say what happened | An append-only audit log of every launch, push, pull request, label and auto-merge request, shown in the app |

### 7.2 Found by reading the code and repository

| Risk | Control |
|---|---|
| **The review control above is not in place by default.** This repository's committed ruleset (`.github/rulesets/protect-main.json`) requires no approving review and no code-owner review, and lets an admin bypass it through a pull request. CODEOWNERS alone blocks nothing | Before auto-merge, and before calling a path protected, the runner reads the live rules and checks that code-owner review is required for the paths in 7.1. Otherwise auto-merge stays off and the app says why. The runner's identity is in no bypass list. C6 must confirm what a non-admin identity can read: GitHub may hide classic protection settings and ruleset bypass lists from it. Anything unreadable, the bypass list included, keeps auto-merge off unless checking it becomes an owner step |
| **CI runs the agent's code before any review.** The runner pushes to a same-repository branch, so `push` and `pull_request` workflows run agent-edited build scripts and tests with whatever secrets and token permissions those jobs have, with no edit to `.github/` | When a repository is enabled, and again before each launch, read the workflows that the push or pull request would trigger. A secret, a write permission, a self-hosted runner, or anything that cannot be read (including an unstated default token permission) means refuse, unless the owner acknowledges the named jobs or puts them behind a protected environment or a required approval. This repository's `ci.yml` and `codeql.yml` have jobs with write permissions, so they would be listed |
| **Contents and pull request write is enough to merge** through the API, and an agent running as the owner may reach the owner's `gh` and git logins even with a clean environment | The agent gets no GitHub credential and an isolated `gh` and git configuration with no credential helper; the sandbox denies the keychain and config folders. Where that cannot be enforced, the app says the job is **not contained**, and protection with required review is the only barrier |
| **A token tied to an admin inherits that person's bypass** | Prefer a GitHub App identity. It also tells the runner's comments apart from the owner's; with a personal token, comment commands stay off |
| **A worktree shares `.git` with the owner's checkout.** An agent that writes hooks or config (`core.hooksPath`, `core.fsmonitor`, aliases) gets code run later by the owner's or the app's own git commands | Job worktrees hang off a clone the runner owns, not the owner's checkout. The runner records that clone's config and hooks, and fails the job without running further git commands there if they changed |
| **Repository files configure the agent itself** (`.claude/`, `.mcp.json`, `.codex/`, `.cursor/`, instruction imports, the dev-lead prompt): a merged change can add hooks or servers to the next job | Include them in the owner-review paths. Run jobs with project hooks and MCP servers off unless the owner allows them. Record the dev-lead prompt's hash at approval and stop if it changed |
| **Building and testing run the repository's code** (`build.rs`, `package.json` scripts, test files) on the owner's machine. A worktree is not a sandbox | Sandbox or container for unattended jobs; otherwise the "not contained" warning and an explicit per-repository acknowledgement |
| **Required checks run files the agent can edit** (tests, `package.json` scripts, build scripts), so green does not prove the change is good | Owner review stays the default. The pull request view flags edits to check scripts and removed or skipped tests |
| **A check can be satisfied by another source.** The committed ruleset names checks without an integration id | The protection check asks for required checks bound to the app that runs them; the runner's token has no checks or statuses write |
| **The agent can drive the runner.** It runs as the same user, so it could write to the control socket, the SQLite store, the limits or the audit log | The sandbox denies the runner's data folder and socket; the socket needs a per-start secret held outside job processes. On a machine where the agent is not contained, the audit log is evidence, not tamper-proof |
| **The queue hash is not a security hash.** `queue::item_hash` is FNV-1a over the item text only | The runner stores a SHA-256 of the text, file and dev-lead prompt at approval and checks that |
| **A look-alike pull request** from a fork or with a matching branch name advances the queue on a public repository | Match on recorded number, same-repository head and default base (section 4.1) |
| **A project's lead prompt may tell the session to merge** | A prompt is not a control. The missing credential and branch protection are |
| **Limits overshoot.** Usage arrives per turn, child processes outlive their parent, and a restart can lose counters | Kill the whole process group; persist counters after each turn; cap turns and wall time as backstops; on restart, stop orphans before launching; show the overshoot |
| **Text from agents and GitHub reaches the interface and logs** (step feed, titles, paths, errors) | Strip control characters, cap sizes, render as text, keep credentials and contents out of logs and the audit table |
| **The Actions mode puts an API key where repository code runs** | Private repositories only, refused otherwise; run only after a merge to the default branch, never on unmerged pull request code; a protected environment for the secret |

## 8. Decisions

Taken from the queue the owner approved on 2026-12-21.

- **The runner is built**, as a separate binary, off by default.
- **It runs as a local daemon polling GitHub.** A GitHub Actions mode for private repositories is documented as the
  alternative.
- **The runner never merges.** It may turn on GitHub auto-merge only behind confirmed branch protection.
- **Per-job limits are enforced** for jobs the runner launches. Sessions the owner starts themselves keep limits as a
  request.
- The build order is the 21 items in section 9.

## 9. Phasing

One branch and one pull request per item. At most three build at once, and only items with no dependency between them.
Phases A and B are read-only. Suggested first batch: A1, A2 and B3.

| # | Item | Depends on |
|---|---|---|
| A1 | This spec, with dated amendments to RUNNER_DESIGN.md section 10 and cost design section 9 (decision 4) | none |
| A2 | Agent fingerprint survey: anonymised fixtures of each agent's pull request, commit and branch signals, read through `gh` | none |
| B1 | `project-core::agents`: classify by agent with confidence, tested on the A2 fixtures | A2 |
| B2 | Agents view in the app and the `get_agents` MCP tool | B1 |
| B3 | Read-only GitHub event feed in core, with ETag polling and limits | none |
| B4 | Product timeline: progress over time, lead time and agent per item | B1 |
| C1 | `project-runner` crate and binary, off by default: SQLite store, job state machine, approval record (SHA-256), run lock, audit log, no launching | A1 |
| C2 | Adapter trait, fake adapter and Claude Code headless adapter: events, session id, usage, estimated cost, duration; agent containment (no GitHub credential, isolated `gh` and git configuration, sandbox, project hooks and MCP off, "not contained" warning) | C1 |
| C3 | Runner-owned clone with its hooks and config check, job worktree and branch, `queue/` claims in `queue.rs`, clean-start checks, cleanup through `worktree-core` after merge (with the AGENTS.md rule change) | C1 |
| C4 | Merge loop: push the branch and open the pull request, further agent turns on failing checks and owner review comments, start the next job on merge and green; pause on red, needs decision or two failures | B3, C2, C3 |
| C5 | Enforced limits per job, global stop, settings screen | C2 |
| C6 | Credentials in the keychain, repository allow-list and its acknowledgements, branch protection, review path and CI exposure checks before any job | C1 |
| C7 | Optional GitHub auto-merge, off per repository by default; requires the independent review check | C4, C6 |
| C8 | Codex adapter | C2 |
| C9 | Generic ACP adapter | C2 |
| D1 | App to runner link over a local socket | C1 |
| D2 | Live tab, including flags for edited check scripts and removed or skipped tests | D1, C2 |
| D3 | Start, pause, stop and approve-queue controls, with the audit log on screen | D1, C5 |
| D4 | Runner usage in the cost, forecast and programme views; ledger written as an export; job read tools in MCP and CLI | C2 |
| E1 | Docs and an example workflow for the GitHub Actions mode on private repositories | C4 |
| E2 | README, SECURITY.md and CONTRIBUTING.md for the runner and agent tracking | C7, D3 |

SECURITY.md says today that the app starts no unattended session. That stays true of the app. E2 adds the runner, and no
release ships a launching runner without that text.

## 10. Work only the owner can do

- Create the GitHub App or fine-grained token and store it in the keychain (needed by C6).
- Change branch protection or rulesets: require code-owner review for the paths in 7.1, extend CODEOWNERS if needed, bind
  required checks to their app, and check who can bypass (needed for the 7.1 review control and by C7).
- Set up an independent code and security review check and make it required (needed by C7).
- For each enabled repository, remove secrets and write permissions from pull request jobs, protect them, or acknowledge
  them (needed by C6).
- Add the API key secret and protected environment for the Actions mode (needed by E1).
- Releases and signing of the new binary.

## 11. Open questions

- The dev-lead prompt keeps one ledger and ticks the tracker for a whole queue. In runner mode, does it need a one-item
  variant?

Decided by the owner on 2026-12-28: a job stopped by a limit keeps its branch and draft pull request for a second attempt.

Settled since by what was built: the runner pushes and opens the pull request, not the agent; job worktrees come from a clone the
runner owns; `project-runner run` asks the owner to accept that jobs are not contained; without a keychain no job starts; and the
A2 survey (PR #79) settled which signals of section 6 are kept.
