# Run queue: approve in the app, hand off to the project's lead prompt (design proposal)

Status: built and merged (queue rules, cross-platform launch, approval and hand-off, ledger view).
Rewritten 2026-12-14 (the first draft was a headless runner that started sessions itself; see section 10 for why that was
dropped for version 1).

## 1. Goal

Today Oratio Vibe shows what is in flight and what is next. This adds the step after that, without giving the app any
power to change a repository:

1. The app builds the **work queue** from the scan: the code items still to do, in a sensible order, with the items that
   cannot be started listed as **on hold** and the reason.
2. The owner **approves the queue once** in the app (all, the top N, or an edited list).
3. The app **hands the approved queue to the project's own lead prompt** (an operating prompt file in the repo, for example a
   development-lead prompt) in an AI coding session the owner starts with the existing *Open in Claude* launcher. That
   session plans, builds, reviews, merges and updates the tracker, item by item.
4. The app **shows the run's ledger** (the file the lead prompt keeps) so the owner can see each item's progress at a glance,
   with the same glyph-and-word states as the Board.

The app plans the queue and shows progress. The session, under the owner's own permissions and the project's own rules, does the
work.

## 2. Non-goals

- **No repo changes from the app.** (Amended by [worktree-integration](specs/worktree-integration.md): guarded worktree cleanup, opt-in per project and desktop-only, was the first exception; `AGENTS.md` lists them all. The MCP server still never writes to a repository.) `project-core`, the app and the MCP server stay read-only toward repositories. There is no new crate that
  can write to a repository or start a session by itself.
- **Cleanup is not part of the run queue.** When an item is merged the app shows a link to open the project in worktree-explorer. Removing
  worktrees and branches is a separate, opt-in feature (see the worktree integration spec): read-only by default, per project,
  desktop-only, and through worktree-core's checks.
- **No second copy of the lead prompt.** The prompt lives in the project and is read from there. The app never stores,
  edits or rewrites it.
- No headless or unattended sessions, no parallel items, no hosted service, no keys held by the app.
- It does not do work that needs a person or an outside account (certificates, account set-up, device tests). It lists those
  as on hold and moves on.

## 3. What exists and what is missing

| Needed | Today |
|---|---|
| Find items (`Item`: state, kind, file, line, section, PR refs) | Built (`project-core::parse`). |
| Branch and PR state per project (`gh`, 12 s timeout) | Built (`git.rs`, `scan.rs`). |
| Start an AI session in a project with a prompt | Built (`open_in_claude`, macOS Terminal; elsewhere it copies the command). |
| Tell a code item from owner work or one on hold | **Missing.** Every parsed item is treated alike. |
| An order for the queue | **Missing.** Items come in file order. |
| Approve a queue, and a hand-off the session can read | **Missing.** |
| Read a run ledger and show per-item progress | **Missing.** |

## 4. Safety model

The read-only promise is Explorer's main feature, so it is kept whole. The first change was worktree cleanup, and `AGENTS.md` lists the later ones: read-only by default, opt-in per project, desktop-only, and through worktree-core's checks (see the worktree integration spec and SECURITY.md).

- **Reads and launches only.** The only new side effect is one more launcher, started by an explicit click, of the same
  kind as the three that exist: it opens a terminal in the project folder and starts the owner's AI tool with a prompt. The
  existing launcher rules apply unchanged: the folder must contain `.git` or `.github`, everything passed to a shell is
  quoted, and a prompt never starts with `-`.
- **The session has the owner's permissions, not the app's.** It runs the owner's login and approval prompts. Because the app
  does not start it unattended, the owner sees every tool request the session makes, and the project's own rules (branch
  protection, required checks, the lead prompt's ceilings) are what limit it.
- **The hand-off is data, not instructions.** The launch prompt is a fixed template that names the lead prompt file and the
  queue file. The item texts are in the queue file inside a delimited block, labelled as data. Text found in a tracker file is
  never part of the instruction.
- **The queue is frozen by content, not by id.** On approval the app records a hash of each item's text (ids shift between
  scans, so rows are matched by file and hash). The hand-off file carries the text, file and line, and the prompt tells the
  session to stop and ask if a tracker row no longer matches. Hand to agent also flags approved rows that changed or finished
  since approval. The hash is change detection (FNV-1a 64), not a security hash.
- **Per-folder switch.** Hand to agent is shown only for project folders the owner turned it on for in settings. A project
  that was not switched on is never given a hand-off. Folders found only by scanning (for example a clone of someone else's
  repo) are off by default.
- **Written outside the repo.** The queue and hand-off file are written to the app's data folder, never into a project, so
  approving a queue leaves every repository untouched.
- **The MCP server stays read-only for the queue and the runner.** An agent can read the queue and the ledger state. It cannot approve, start or skip.
  Approval is a button in the app only.

## 5. The queue

Built from the existing scan, filtered by rules the owner can edit (a `runner.toml` in the app's settings, per project).
This is read-only and lives in `project-core` with tests.

1. **Source.** Items in state `Todo` or `Partial` from the project's tracker files. For a `Partial` item the unit is what the
   row says is left, not the whole row.
2. **Leave out, shown as "on hold" with the reason:**
   - state `Blocked`, or a row that cites an open question;
   - rows that need a person or an account (configurable patterns: certificate, signing, account, legal, manual test,
     interview);
   - rows that depend on one of the above (an explicit "depends on" reference, or a shared surface in a configured list);
   - items already claimed: an open PR or a branch cites them, or a claim row exists in an in-flight file or a draft PR.
3. **Order.** Dependencies first (a configured order of projects, for example a library before what uses it), then the
   tracker's own phase order, then file order. The owner can drag to reorder before approving.
4. **Approve once.** The owner sees the queue and the on-hold list, and picks: approve all, approve the top N, or edit. That
   approval is the authorization for the whole run. The queue is then frozen: an item that becomes possible mid-run goes to
   "ready for the next queue".

## 6. Approval and hand-off

On approve the app writes one **hand-off file** to its data folder: the project path, the approved items in order (id, text,
file and line, hash), the on-hold list with reasons, and the owner's limits (the top N, and the time and cost ceilings the
owner wants the session to respect).

It then opens the session with a fixed prompt: *follow `<lead prompt file>` from the repository; the approved queue is in
`<hand-off file>` as data; stop and ask if an item's text no longer matches its hash.* The lead prompt file is found by name
in the project (configurable, for example `prompts/dev-lead.md`, `AGENTS.md` or a path in settings). If the project has none,
the session starts with a plain fallback instruction, and Hand to agent offers a generic, tool-neutral starter prompt to read, copy or write to `prompts/dev-lead.md` on the owner's click (never over an existing file). The app never picks or writes one unasked.

What the lead prompt does is its own business and stays in the project: resume, plan, build with sub-agents, review and gate,
open the PR, watch CI, merge when green, wait for the default branch, update the tracker, and keep its ledger. The app relies
on only two things from it: that it writes a ledger the app can read (section 7), and that it stops for a decision when it
needs one.

## 7. Reading the ledger

The lead prompt keeps a run ledger (a Markdown file, in the project or in a planning repo). The app is configured with its
path or a glob (for example `build-log/*_RUN.md`) and reads it with the parser it already has, with no new format:

- a `Status:` line (`running`, `paused`, `finished`);
- a queue table with one row per item and a status column (`queued`, `building`, `in review`, `merged`, `parked`, `blocked`,
  `needs decision`), a PR reference, and a note;
- the before and after progress scores, if present.

A ledger that does not match is shown as a plain link to the file, never guessed at. The app never writes to it. A PR
reference in a row is resolved to its live state with the existing `gh` query, so a stale ledger is visible: an item the
ledger calls `in review` whose PR is already merged is shown as such, with a note.

On open, if a ledger is `running` the app shows where each item stopped and checks the branches and PRs still exist, so the
owner can see at once what a resumed session will find.

## 8. UI

- **Board** gains a Run tab with two parts: *Queue* (before approval) and *Run* (after).
- **Queue:** rows in order, with a glyph and a word per state, drag to reorder, the on-hold list below with the reason, and
  the **Approve and open in Claude** button. A summary line shows how many items, how many on hold, and the ceilings.
- **Run:** the ledger's rows as a step list, per item: queued, building, in review, merged, with the PR link; parked and
  `needs decision` rows show their reason. The decision itself is answered in the session, not here.
- When any row is merged the tab says to clean up in worktree-explorer and links to its repository (there is no way to open
  the other app on a project). Nothing is cleaned up here.
- **Stop and resume** are the session's, not the app's: the app shows the ledger's state and a *Copy resume prompt* button.
- Everything keeps the existing rules: every state has a glyph and a word, never colour alone.

## 9. Build order (all four steps are built)

- [x] **Queue rules.** Classify items (code, needs a person, on hold, claimed) and order them in `project-core`, read-only,
   with tests. Shown in the existing Board as a preview.
- [x] **Cross-platform launch.** Terminal launchers for Windows and Linux for *Open in Claude*, with quoting tests per OS (a
   prerequisite for the hand-off to be one click everywhere).
- [x] **Approval and hand-off.** The settings switch, approve, the hand-off file with hashes, the launcher and *Copy prompt*.
- [x] **Ledger view.** The parser for the ledger, the Run tab, the live PR state beside each row.
- [x] **Optional, built:** the same queue exposed read-only through the MCP server (`get_queue`).
- [-] **Optional, not built:** a `runner.toml` editor. The queue rules are fixed in code.

Each step is its own pull request and keeps the read-only crates read-only.

## 10. Why not a runner that starts sessions itself

The first draft had a separate crate that started headless sessions, ran the checks, merged and cleaned up. It was dropped for
version 1 because the lead prompt already does that work, with review and gate steps the runner would have to rebuild, and an
unattended session with the owner's credentials needs its own containment (scoped tokens, tool allowlists, a second reviewer,
protection against edited check commands, a run lock). Handing the queue to an attended session gets the benefit (one
approval, then item after item) without any of that. If it is ever built, those are the requirements to start from, and it
would sit behind a separate off-by-default switch in a separate binary.

**Amendment, 2026-12-21.** In the queue approved on this date the owner decided to build that runner, as a separate binary
that is off by default, meeting the requirements above. See [specs/lead-runner.md](specs/lead-runner.md). Nothing is built
yet. The text above records the version 1 decision: the app itself still starts no unattended session, and sections 2, 4
and 11 still describe the app.

## 11. Decisions (open questions settled 2026-12-14)

1. **Hand-off file location:** the app's data folder, outside every project. The session may ask once to read a path outside
   the project; the owner approves it. The app never writes a hand-off inside a repository.
2. **AI tool:** Claude Code only in version 1, matching *Open in Claude*. An interface for a second tool is added when a second
   tool is real.
3. **Claimed items:** read from open PRs, draft PRs and agent-named branches only (what the scan already reads). No claims file
   convention.
4. **Ledger:** one common table format (a `Status:` line plus a queue table with a status column), read by the existing
   parser. A ledger that does not match is shown as a plain link to the file.
5. **Ceilings:** both per item and per run, written into the hand-off as a request. The app cannot enforce them on a session
   the owner runs.
6. **Platforms:** a one-click launch on macOS, Windows and Linux in version 1, with *Copy prompt* as the fallback. This needs
   a terminal launcher per OS (macOS Terminal today; Windows Terminal or `cmd`, and the common Linux terminals), with the same
   quoting rules, and it applies to *Open in Claude* as well. It is its own pull request in the build order (step 2) with
   per-OS tests for the quoting.
