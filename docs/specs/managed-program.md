# Spec: a managed program for vibe coding

Status: in progress. Steps 1 to 5, 7 to 9 and 11 are built, and step 12 in part; steps 6 and 10 are not started.

## 1. Goal

Today the app mostly shows what someone wrote down: a tracker row or a run log line. This spec makes it also show what
actually reached the default branch, keep a record of it, let the owner check a share of it, and say what protects the
project. Goals, decisions, dates and reporting come on top of that record.

In order of the steps: see what landed, keep it, check it, guard it, tie it to the launch, then plan the program.

The app cannot promise that every change has a guardrail. Only rules on GitHub that the coding agent cannot bypass do
that, and only the owner can set them.

## 2. Non-goals

- No capture of prompts, transcripts or tool calls.
- No second review agent. A spot check is a person's verdict.
- No hash-chain anchoring, signed attestations of other projects, or SLSA Source L3 and above.
- No change to GitHub settings, and no comments or labels on GitHub.
- This spec adds no runner features, no extensions to Toolchain, Flow or the organization map, and no forecasting.
  Whether other runner work should pause meanwhile is an open question (section 11).

## 3. What exists today

This is how it was before step 1. The "As built" notes further down say what exists now.

- `pull_view.rs` reads one pull request's checks and flags edits to check files and removed or skipped tests. In the app
  only the Live view uses it, for runner jobs; the runner's auto-merge check uses `file_flags`.
- `activity.rs` reads up to 30 recently updated pull requests with merge commit and agent attribution (`agents.rs`).
  It reads no review verdicts and no checks, and does not say which default-branch commits had no pull request.
- Home and the Org view leave Dependabot and Renovate pull requests out (`src/lib/needs.ts`, `src/lib/org.ts`).
- Approving a run writes a hand-off and a JSON run record into the app data folder. The other launch buttons record
  nothing. The record has no base commit, tool, session id or result.
- The runner has an append-only audit table and a branch protection check (`preflight.rs`), for runner jobs only. `project-runner run`
  starts its merge loop ([agent-roles.md](agent-roles.md), AR2).
- A `decisions` tracker kind exists. There is no goals kind, risk log, milestone, date or owner field.

Each step below says what the owner sees, what is read and stored, what is reused, which rules and privacy limits it
touches, what it cannot promise, how to accept it, its size (S, M or L) and what it depends on.

## 4. Step 1: the Landed view (version 1 contract)

**Sees.** A new project tab, "Landed": what reached the default branch, newest first, one row per merged pull request or
per commit that came without one. It is read only when the tab is opened, and again on "Read again", so scans and Home
cost nothing more. (Since AO3 of [always-on.md](always-on.md) the app also reads pull requests, their checks and the default
branch by itself while "GitHub PRs" is on. Since AO9 it also saves what landed by itself, without this list being open.)

A row shows:

- Title and when it landed.
- Signs of a coding agent, from `agents.rs`. No account is named. No sign means unknown.
- How it landed: "Pull request #N", "Straight to main" (with the real branch name), or "not checked".
- Checks at the pull request's last commit, or at the commit itself without a pull request: passed, failed, cancelled,
  not finished, no checks ran, or not checked. A passed pull request says "before merge", and a check that failed on the
  merged commit is said beside it. They are what GitHub shows now.
- GitHub reports a cancelled run as a failure. When a commit's combined result is a failure, the check conclusions are
  read, and only when every one that did not succeed was cancelled or stale does it say "Checks were cancelled". That is
  never shown as passed. If the conclusions cannot be read in full, it stays "failed".
- Reviews: approved by someone else, changes requested, commented on and not approved, no review, or not checked. Bot
  and agent reviews are kept apart from people's. The opener's own review and reviews given after the merge do not
  count.
- Linked work items: scanned items whose id the pull request title, body or a commit message cites (whole token), or
  whose text cites the pull request. For Dependabot and Renovate only titles and commit subjects are matched, and a
  citation of another repository (`owner/name#12`) does not count. When it was not read how the row landed, or it came
  through another branch, and no item matches, the row says "Linked items not checked".
- "Opened by Dependabot", "Renovate" or "a bot" on bot pull requests.

Opening a row adds: the number of commits and the commit id; whether the account that merged it is the one that opened
it (same, another, or not checked); bot reviews; the linked items; the risk flags of the changed files from
`pull_view::file_flags`; and a link to GitHub.

**Attention flags**, shown as "Needs a look" with words: no pull request into the default branch, checks failed, checks
were cancelled, a check failed on the merged commit, no checks ran, risky files or weakened tests. "No review" and "No
linked item" are plain facts, counted but not flagged, because a solo owner has no second reviewer. Checks cancelled on
the merged commit of a pull request are also a plain fact, not a flag.

**Summary.** A headline says how many of the listed changes need a look and how many are not fully checked. The counts
below it are changes, straight to main, failed or missing checks (cancelled ones count here), no review, and no linked
item (left out when the project has no work items). Each counts the listed rows only and filters the list when clicked. A count with unknown
rows says how many are not checked, and shows "?" instead of zero.

**Bound.** The view says "the last N changes, back to <date>", or "all N changes" only when nothing older is left and
nothing was noted as missing. "Load older changes" reads the next page.

**Unknown is never good or bad.** Unreadable, cut short, not signed in, `gh` missing, GitHub lookups off and rate
limited each show "Not checked" with the reason. The view never says "all clear" about data it did not read.

Cases it must handle:

- Squash merge: one commit, one pull request row.
- Merge commit: only the default branch's first-parent line is walked, so the merge is the pull request's row.
- Rebase merge: several commits, one pull request row, also across pages. A commit that GitHub did not link, with the
  same commit time as the rebased commit above it, joins that row so it does not read as a direct push.
- A pull request merged into another branch does not count as review of the default branch. If its commits arrive with
  no pull request into the default branch, the row says "Pull request #N into <branch>, then on to main without one",
  and is flagged and counted with the straight-to-main rows.
- A renamed or transferred repository is followed to its new name. A partial answer that does not name a pull request
  is "not checked", never a direct push.
- Empty repository, detached head, and default branches not called `main`.
- GitHub not asked or not readable (no github.com remote, lookups off, `gh` missing, not signed in, rate limited): the
  local first-parent commits of the default branch, marked "Not checked" with the reason. A repository that is not
  checked out has no local commits to list.

**Reads.** A new `crates/project-core/src/landed.rs`.

- One `gh api graphql` query per page: current name, visibility, default branch name and history (60 commits), and for
  each commit up to 3 of its pull requests (base branch, merge commit, head, opener, merger, last 30 reviews, last 10
  commits, checks, title, body). The query is a constant; owner, name and the starting commit go as fields, never built
  into the query text. Owner and name pass `split_repo`, and only a github.com remote is asked.
- Changed files: `pulls/{n}/files` or `commits/{sha}` by GET, one page of 100 files, at most 4 at a time, for the newest
  12 rows. Other rows are read when opened and show "Not checked" until then, so they cannot be flagged for risky files.
- Without GitHub: `git log --first-parent` on the local default branch, with a 20-second and 8 MiB limit. No fetch.
- Limits: 25 seconds for the query and 12 for each file call, no file read started 45 seconds after the page was asked
  for, 8 MiB for the query answer and 4 MiB for a file answer, 20 flags and 8 linked items a row.

**Stores.** What a read shows is saved to the permanent record of step 2 (5.1). Pull request bodies and commit messages
are used for matching and agent signs, then dropped.

**Reuses.** `pull_view.rs` (`file_flags`, text cleaning), `agents.rs` and the trailer reading in `activity.rs`, the
pull request references of scanned items (`parse::pr_refs`), `remote::split_repo`, `visibility.rs`, `git.rs`,
`ProjectView.tsx`.

**Rules and privacy.** `project-core` stays read-only. With Hide private on, titles, branch names, item text and file
names are masked and the GitHub link is withheld for private, internal and unknown repositories; item ids and pull
request numbers stay. The app window only: not in MCP or the command line. The only export is the audit record (5.1). Titles, branch
names and file paths from GitHub are stripped of control characters and length-capped.

**Also.** Plain words for readers who are not engineers, usable by keyboard and screen reader, and in light, dark and
narrow windows. Browser mode reads `/mock/landed.json`, made-up data that `pnpm run mock` writes to the git-ignored
`public/mock` folder.

**Cannot promise.**

- "Straight to main" rests on GitHub's link between a commit and its pull request, which can lag just after a merge.
- When every approval that stands was given to a commit before the one merged, the row says "at an earlier commit".
  When a commit is not known, it says only "approved". The saved record and audit export
  do not keep this.
- Checks ran on the pull request head, which may not equal the merged result, and may have been re-run since.
- Flags are hints from file names and diff lines. No flag does not mean safe, and they do not cover every file that
  steers a build or an agent (for example lock files and instruction files).
- Rewritten history is not detected: the view reads what the branch holds now.

**Acceptance.**

- Tests with made-up answers cover squash, merge-commit, rebase, direct push, a merge into another branch, a bot pull
  request, a renamed repository, a partial answer, checks passed, failed, missing and unknown, a failure after the
  merge, reviews by people and bots and after the merge, and a failing `gh`.
- No failing or partial read produces "passed", "approved" or a zero count without saying what was not checked.
- Local tests cover no remote, lookups off, an empty repository, a detached head and a `trunk` default branch.
- UI tests cover the counts and their filters, masking under Hide private, and a word beside every glyph.
- One manual check against a real repository that has all three merge styles. Done for merge and squash on
  2026-12-27: every listed change on this repository and on `worktree-explorer` named the pull request GitHub gives for
  it. Done for a rebase merge of several commits the same day on `neovim/neovim`, which allows all three styles: the two
  commits of its pull request 43416 showed as one row, and the pull request of every listed row matched GitHub.
- A project scan and Home make no new calls.

**Size** M. **Depends on** nothing.

## 5. Steps 2 to 6: record, check, guard

### 5.1 Step 2: permanent record and audit export

**Sees.** In the Landed view: a line saying changes are saved on this computer, how many and since when, with where the
file is, that it is not tamper-proof, how to delete it by hand, and any damaged lines. "Saved record" lists everything
saved, newest first and a page at a time, including changes GitHub's list has moved past, with their corrections and the
run approvals. It works offline. "Export audit record" takes a first and last day (presets: last 30 days, this quarter,
everything) and writes Markdown or CSV.

**Data.** One JSON Lines file per project in `<app data>/record/`, named from the folder name and a short SHA-256 of the
main repository root, so linked worktrees share it. Each line holds a schema version, a sequence number, the time it was
written, a kind and its data. The kinds:

- `landed`: a change as first seen.
- `changed`: a later correction, with only the changed facts, old and new. A fact that was unknown and becomes known is a
  correction. A fact that was known and cannot be read now (offline, rate limited, lookups off) is not.
- `approved`: a run approval: run id, time, item ids and hashes, how many were held back, and limits other than money.
  Earlier run records are copied in once and marked imported.
- `read`: how far a read reached, written only when it adds coverage, with the repository's `owner/name` when it has one.
  A commit's own date can be older than the day it landed, so a page counts back only to the merge time of a pull request
  in its lower half, or else to its middle date. A read stamped later than a line after it, or than now, reaches only its
  newest commit. A read never reaches past the time GitHub's rate limit window ends (`rateLimit.resetAt`, at most an hour
  after it answered), so a clock that was ahead cannot stretch it even when nothing is written later.

- `spotChecks`: spot checks switched on or off, and the rate, from then on.
- `verdict`: a spot check (5.2).

Launch records can be added as a new kind. A kind this version does not know is kept and reported.

It is recorded when the default branch moves while "GitHub PRs" is on (AO9 of [always-on.md](always-on.md)), and every time
the Landed view loads, including "Load older changes" and files read when a row is opened.
Nothing is recorded when the default branch cannot be told, since the commits listed may never have landed. A failed or
cancelled check is not corrected by checks that are running or gone. A folder within a larger repository has its own
record.

Changes are matched by commit id. It holds titles, numbers, commit ids, states, item ids and agent names: no bodies,
diffs, file names or contents, money or account names. Flags are stored as kinds and counts.

**Writing.** Append mode, one complete line at a time, owner-only permissions on Unix, links refused, one writer at a time
across windows through a lock file. No code path rewrites, truncates or deletes the file. A torn or damaged line is left
where it is, counted and reported, and the next line starts on its own. Reading stops at 64 MiB; beyond that nothing is
added and the app says so. A failure to record shows a warning and never stops the Landed view or an approval.

**Export.** From the record alone. It says what it is and is not, the project, the range and time zone, when it was made
and by which app version; then the gaps (history older than the record, periods never read), landed changes (how,
checks, reviews, linked items, agent signs, flags), corrections, approvals, damaged or unread lines, and facts not
checked. A change is in the range by when it landed, and its corrections come with it whenever they were made. Files go
to `<app data>/audit-exports/`, which "Delete every cost record" leaves alone.

**Reuses.** `landed.rs`, the run records written in `src-tauri/src/lib.rs`, redaction and file writing in `export.rs`.
The code is `record.rs` and `audit.rs` in `project-core`.

**Rules and privacy.** No repository writes. App window only: no MCP or command line. The record is local and may hold
private titles. Exports leave titles out for private, internal and unknown repositories unless the project's share switch
is on, judged when exporting (a repository read by address is asked about then). They are also left out, whatever its
visibility, when the record holds reads of another repository address than the folder has now, and, without the switch,
for a folder within a larger repository. Commits grouped into one change are not counted as changes of their own. Export
files are owner-only on Unix and links are refused. Branch names and item ids stay, as in other shared output. With Hide private on, the saved
list masks titles and branch names, and the paths and failure reasons of this computer are hidden. Not detected: another
repository without a GitHub address put at the same folder. Deleting a record file does not delete the run records that
approvals are copied from.

**Cannot promise.** It is not tamper-proof: anyone with this computer account can edit it. It knows only what was read
while the app was open, plus what GitHub still has when it next reads. It is one computer's copy. Rewritten history is
not detected, so no entry is marked as gone from the branch. Moving or renaming the repository folder starts a new file.
An export often ends with a short gap, because a second read on the same day that finds nothing new is not recorded.

**Acceptance.** Reading twice adds no duplicate; a change in checks or reviews adds a line and keeps the old one; no code
path rewrites the file; export of a range lists its gaps; private text is redacted in both formats.

**Size** M. **Depends on** step 1.

### 5.2 Step 3: spot checks

**Sees.** Under Safety on the project page, off until switched on per project: a list to check, with every flagged change,
plus a fixed share of the rest. Each has a short plain checklist (what
was asked, what changed, was it tried, is anything unexpected), then pass or fail and a note.

**Data.** The sample is chosen from the merge commit id (part of it modulo 100, below the rate), so re-reading cannot
change the pick. Stored in the record of step 2: verdict, date, commit id, rate then in force, note, why it was picked, its
flags and what was not known. Only changes after the date spot checks were switched on are queued, at the rate in force when
they landed. The owner can also include the last 30 days, when switching on or later: a setting line then holds how far back
it reaches, and its rate applies only where nothing was in force. An empty list says why it is empty when everything was
read. The rate is 10% unless changed (0 to 100). A change that was not fully read, in a way that could hide a flag
(how it landed, checks before or after the merge, files), is queued as "could not be checked in full" until it is read or decided. A flag that appears
after a verdict brings the change back, and so does a commit with a verdict that turns out to be part of a larger change, with
that verdict shown; a verdict is refused when the change has a flag the window did not show. Periods
no read covered while spot checks were on are named. The list comes from the record; opening it reads Landed when due, and
only while spot checks are on. The code is `spot.rs` in `project-core`. The audit export lists settings, verdicts and what
still waits.

**Reuses.** Steps 1 and 2, linked items for "what was asked".

**Rules and privacy.** App data only; nothing is posted to GitHub. Notes are private text: masked under Hide private, and left
out of exports wherever titles are. App window only: no MCP or command line.

**Cannot promise.** A sample misses things. A pass records that the owner looked, not that the change is correct. Someone
who controls the commit could, with effort, steer its id out of the sample; flagged changes are checked regardless. A commit
without a pull request is dated by the commit itself, so one dated before the switch-on but pushed after it is not queued. A
change that was flagged and is no longer, for example after a re-run, is not queued for that flag.

**Acceptance.** Every flagged change is queued; the same commit always gives the same pick; a verdict is never edited,
only superseded; changes with unknown facts are listed as "could not be checked", not passed.

**Size** M. **Depends on** steps 1 and 2.

### 5.3 Step 4: guardrails card

**Sees.** Per project, in plain words: is the default branch protected, is a pull request required, which checks are
required, who can bypass including the current login, are secret scanning, push protection and dependency alerts on.
Each is yes, no or unknown, with steps for the owner to apply.

**Data.** GitHub GETs for branch rules, classic protection, ruleset bypass lists and repository security settings, run
with the owner's `gh`. Nothing is stored beyond a line in the record when the answers change.

**Reuses.** The rules in `crates/project-runner/src/preflight.rs` for what counts as protected, moved into
`project-core`. The runner asks GitHub with its own stored token; the card asks with `gh`.

**Rules and privacy.** Read-only. The app changes no settings and writes no ruleset file into a repository.

**Cannot promise.** Several settings are visible only to administrators, so many answers may be unknown. An agent using
an administrator's `gh` login may be able to bypass or change the rules; the card says so when it sees that.

**Acceptance.** A refused or unreadable answer is never shown as on or off; a bypass for the current login is shown
first; runner behaviour and its tests are unchanged by the move.

**As built.** Under Safety, beside Spot checks; `guardrails.rs` and `branch_rules.rs` in `project-core`, `src/lib/guardrails.ts`. The
questions are asked so that "yes" is the safe answer. It asks when the view is opened, at most once in 10 minutes unless refreshed:
the repository, the branch rules, the branch, classic protection when that is on, each ruleset (20 at most) and the dependency
alerts. Rules that protect nothing, such as an automatic review, do not count as protection, and a branch
that can still be pushed to and rewritten is not called protected. People, teams and apps in a bypass list
are named by kind only. The record keeps only yes and no: an answer that becomes unknown adds no line, and
a line names the repository, so that another remote starts over.

**Size** M. **Depends on** nothing to read and show; recording changes needs step 2.

### 5.4 Step 5: launch record

**Sees.** A list of every session started from the app, with the changes that came out of it where they can be tied.

**Data.** For every launch button, not only run approval: time, tool, SHA-256 of the prompt and of the hand-off, base
commit, branch, and for Claude a session id the app assigns with `--session-id`. The hand-off, and the prompt when there
is no hand-off, asks for a branch and `Oratio-Run: <id>` in the pull request body. The id is opaque: no folder name.

**Reuses.** `src-tauri/src/launch.rs`, the launch commands in `lib.rs`, `handoff.rs`, the matching in `landed.rs`.

**Rules and privacy.** A new launcher argument must be validated, quoted and tested. Reading usage logs stays opt-in.
Prompt text is not stored, only its hash.

**Cannot promise.** The agent may leave the line out, and anyone can type it. A link made without it is marked
"inferred". Only Claude Code in a terminal takes a session id from the app. Sessions started elsewhere are not
recorded.

**Acceptance.** Each launch button writes one line; a failed launch is recorded as failed; a pull request with the line
links to its run; one without it is never shown as linked with certainty.

**As built.**

- `launches.rs` keeps a `launched` line in the permanent record. `src-tauri/src/start.rs` is the one path every launch button takes. If the
  line cannot be saved, the session still starts and the message says so.
- The id is 16 random hexadecimal digits, made per launch. In a pull request it counts only on a line of its own.
- The request is added after a long prompt is cut, so it is never lost. The hand-off has a "Pull requests" section instead.
- The list is **Sessions** in Landed. It shows a named change and an inferred one differently. A change that names a session this
  computer does not know is counted, and not guessed at. Changes by Dependabot and Renovate are never inferred.
- Inferred means: the change names an item of the session, and that session is the last one with the item before the change landed. One
  that the app opened goes before one whose prompt was only handed over.
- The helper that opens the window is waited for, so a refusal by macOS is a failed start. One still busy after 15 seconds counts as opened.
- The audit export has a section with the sessions of the range, without titles.
- Copy prompt is not a launch: nothing is recorded, and the copied text asks for no line. Approving a run without starting it is recorded as copied.

**Size** M. **Depends on** steps 1 and 2.

### 5.5 Step 6: session guard settings (optional)

**Sees.** An opt-in per project, with a preview of the rules: deny push to the default branch and deny merge; ask before
CI, dependency or test changes.

**Data.** A settings file in the app data folder, passed to Claude with `claude --settings`. Nothing in the project.

**Reuses.** The launchers in `launch.rs`.

**Rules and privacy.** Launcher rules and tests. No AGENTS.md write exception. The app does not edit the owner's own
Claude settings.

**Cannot promise.** The screen must state it: these rules can be bypassed, and they cover only Claude sessions started by
this app. They are not protection on GitHub. How rules passed this way combine with the owner's settings is untested.

**Acceptance.** Preview equals the file passed; off means no extra argument; a real trial shows each deny rule refusing
before the option ships.

**Size** S. **Depends on** step 5.

**As built.** `src-tauri/src/guard.rs`, shown under Safety, Guardrails. The rules name `main`, `master` and origin's default branch. A push that names
no branch (plain, `HEAD`, forced, `--all` or `--mirror`) is asked about, not denied; `git push -u origin` with nothing after it is not matched.
The same rules are given for PowerShell, which has not been tried on Windows. The guard of a project also covers its worktrees. A trial with Claude Code 2.1.352 refused the push forms the rules name, `gh pr merge` and writes to
listed files, and let other branches through. A command written another way (for example with `git -c`, an alias, a script or the GitHub API) is
not matched. The Claude desktop app and the other coding tools are not covered. If the guard is on and its file cannot be written, nothing is started.

## 6. Steps 7 to 11: the program layer

### 6.1 Step 7: goals

**Sees.** Goals with their success check, the items that cite each, progress per goal, and items with no goal.

**Data.** A new `goals` tracker kind (for example `GOALS.md`: id, outcome, success check), read like other trackers.
Items cite a goal id in their text. Nothing is stored by the app.

**Reuses.** `manifest.rs` (`TrackerKind`), `parse.rs`, id matching in `org.rs`, `handoff.rs` to include the cited goal.

**Rules and privacy.** Generic parsing with a test in `parse.rs`. Goal text is masked and withheld like item text.

**Cannot promise.** A cited goal does not show the work serves it. Progress counts rows, not outcomes.

**Acceptance.** A project without goals looks as before; an unknown goal id is reported.

**As built.** `goals.rs` reads a `goals` file, or `GOALS.md` by name, into a list beside the tracker rows. An unknown id is reported when the row says
"goal" before it, or when it is numbered like the goals and no row of the project is. The hand-off lists the goals of the approved items inside a data block.

**Size** M. **Depends on** step 1.

### 6.2 Step 8: dated decisions and risks log

**Sees.** Decisions and risks with date, question or risk, answer or mitigation, who decided, status and linked item.
Closed rows stay visible.

**Data.** The existing `decisions` kind, extended with optional date, decider and status columns, and risks in the same
shape in their own `RISKS.md`. Read from committed Markdown; nothing stored by the app.

**Reuses.** `parse.rs`, `manifest.rs`, `org.rs`, `src/lib/programme.ts` (today's undated log).

**Rules and privacy.** Generic parsing with tests. Masked like item text.

**Cannot promise.** It holds what was written down. A decision made in a chat and never recorded is not there.

**Acceptance.** Old decision files still read the same; closed rows show; a missing date shows as not recorded.

**As built.** `decisions.rs` reads the log beside the tracker rows, so what counts as work or needs the owner is unchanged. The manifest has a new kind,
`risks`; `DECISIONS.md` and `RISKS.md` are also read by name, for the log alone. The list is under Plan in a project and in each group on Program.
A repository read through GitHub gives only the files its manifest lists, so no request is added.

**Size** M. **Depends on** nothing.

### 6.3 Step 9: status report export

**Sees.** "Export status report" for a project or group: progress, what landed since a date, spot check results, work in
progress, stuck work, decisions, risks, and what was not read.

**Data.** Only what the app already read, plus the record of step 2. Writes a dated file in the exports folder.

**Reuses.** `export.rs`, `timeline.rs`, `landed.rs`, the group roll-up.

**Rules and privacy.** Private-text redaction and the cost switches apply. No repository writes.

**Cannot promise.** It reports records, not quality or delivery dates.

**Acceptance.** Every section states its period and gaps; private text and money are left out unless switched on.

**As built.** `status_report.rs` writes Markdown from what the window last read and the saved record. Progress, stuck work and open rows are as last
read, not as they were in the period, and the report says so. Spend and budget are offered for a group only, off at first. Run logs are not read.

**Size** S for one project, M with groups. **Depends on** steps 2 and 3; goals and risks appear once steps 7 and 8 exist.

### 6.4 Step 10: owners, dates and milestones

**Sees.** Optional owner, due date and milestone on items; overdue and at-risk rows in "Needs you"; a view per milestone.

**Data.** Optional table columns or inline tokens in trackers. Nothing stored by the app.

**Reuses.** `parse.rs`, `model.rs`, `src/lib/needs.ts`, the Timeline view.

**Rules and privacy.** Generic parsing with tests. An owner name in a tracker is private text for export and masking.

**Cannot promise.** No forecast: a date is what was typed, not what will happen.

**Acceptance.** Trackers without the fields are unchanged; an unreadable date is reported, never guessed.

**Size** M. **Depends on** step 7.

**As built.** `planning.rs` reads "Owner", "Due" (or "Due date") and "Milestone" columns, and `(owner: …)`, `(due: YYYY-MM-DD)` and
`(milestone: …)` in a row, beside the tracker rows. Unfinished items that are overdue or due within 7 days are listed in the app's "Needs you";
the MCP server's `whats_needed_from_owner` does not list them, and "Start with" does not suggest them. Issues, owner and decision
rows and repositories that are not checked out are not read for these fields. Plan has a "Milestones" view where a project has any of the fields. The
fields are left out of output for a project whose text is withheld.

An item's acceptance check is read the same way, and is shown on the item, not in the Milestones view:
[companion.md, section 5](companion.md#5-ca2-done-when).

### 6.5 Step 11: add and edit items in the app

**Sees.** Add an item, set its state or priority, answer a decision; a preview of the file change before saving.

**Data.** Writes one tracker file in the project; each edit goes into the record of step 2.

**Reuses.** Item hashes, the guarded write pattern in `starter.rs` and `adopter.rs`, the switch pattern of cleanup.

**Rules and privacy.** This needs a new write exception in AGENTS.md, approved by the owner before any code: per-project
switch, outside `project-core`, hash check, diff preview, symlink refusal, tests. Nothing is committed or pushed.

**Cannot promise.** It cannot stop an agent editing the same file, only refuse when the file changed since it was read.

**Acceptance.** A stale file is refused; other bytes are unchanged; every write has a preview and a record line.

**Size** L. **Depends on** step 2 and the owner's decision.

**As built.** `edit_items.rs` in `project-core` plans one change and writes nothing; `project_files.rs` in the app writes it. The switch "Edit items" is per project, on the
board. A change is: a state, a priority, an answer to an open decision, or up to 50 new items in one place. After planning, the file is read again as the scan reads it, and the change
is refused when any row but the chosen one would read differently. So "Blocked" cannot be picked, as it comes from an item's words, and a row whose heading decides
its state is left to the owner. Table rows get the words their table uses. A priority goes into a Priority column, else takes the place of the one in the text, else goes to the
end of the text as "(P1)"; where the text goes on in the next line or is long, after the id or to the start. A P1 in the middle of a sentence is left alone. Saving needs
the digest of the previewed change; a file that changed is refused. Each save is one `itemEdit` line of the record and shows in the audit export. New items
wait for what the project requires ([guided start](guided-start.md), section 6). New items can be given others to wait for (2026-12-25): the app
adds "depends on …" to each line, with a name that was tried and means that item alone. Item text and goals can be changed since CA6
([companion.md, section 9](companion.md#9-ca6-edit-direction)). Risks cannot be changed from the app yet.

## 7. Step 12: simpler navigation

**Brought forward in part by the owner on 2026-12-23.** The project page now has four of these as tabs: Plan (Board, and Run
renamed "Hand to agent"), Activity (Landed, Timeline), Cost, and Advanced (Flow, Toolchain, Branches & PRs, Worktrees, Code
TODOs). Safety holds Spot checks and Guardrails. In the sidebar, Agents and Timeline are under Advanced, and Live is
shown only while `runner.json` turns the runner on (MP12). Flow was retired on 2026-12-25: it repeated the Board, and Graph and
Branches & PRs already show its links.

**Sees.** By default: Home, Activity, Plan, Safety, Cost. Everything else sits under Advanced. Live is hidden unless the
runner is on. Proposed grouping: Activity is Landed and Timeline; Plan is Board and Run; Safety is spot checks and
guardrails; Cost is the cost panel.

**Data.** A local display setting. **Reuses** `Sidebar.tsx`, `ProjectView.tsx`, `src/lib/live.ts`.

**Rules and privacy.** No new project reads. Finding out whether the runner is on must fail quietly, with a test. Cost
stays behind its own switches.

**Cannot promise.** Simpler is a judgement; no user has tested it.

**Acceptance.** Every screen stays reachable; the runner's controls stay reachable when it is on.

**Size** S for hiding Live, M for the whole change. **Depends on** steps 1, 3 and 4 for Activity and Safety.

## 8. Threat model additions

- Pull request titles, bodies, commit messages and check names are written by others, including agents. They are data:
  cleaned, length-capped, never run and never turned into instructions or query text.
- Agent signs and `Oratio-Run` lines can be typed by anyone. They report and never grant trust.
- A clean-looking page is the main risk. Unknown must stay visible wherever a fact is missing.
- The record in the app data folder gathers titles of private repositories in one place.

## 9. Phasing

The order of work and the state of each step are the rows MP1 to MP12 in `ROADMAP.md`, under "Managed program". They
are not listed again here, so that the app counts each step once. MP1 is step 1, MP2 to MP6 are steps 2 to 6, MP7 to
MP11 are steps 7 to 11, and MP12 is step 12.

## 10. Choices made in this spec

- The unit of record is what landed, not what a tracker says.
- Steps 1 to 12 are built. 
- The record is written whenever the Landed view loads, and since AO9 of [always-on.md](always-on.md) by itself when the default
  branch moves, with no separate switch, and the view says so.
- The first record holds the newest page; what is older is added only by "Load older changes". What landed after a longer absence is
  read back to the record, ten pages at most, and what is then still missing is named as a gap.
- An audit export leaves private text out unless the project's share switch is on (decided by the owner on 2026-12-22).
- Spot checks sample 10% of unflagged changes, adjustable per project (decided by the owner on 2026-12-23).
- "No review" and "No linked item" are facts, not attention flags.
- Risks have their own `RISKS.md`, read by the same rules as decisions (decided by the owner on 2026-12-23).
- The record stays in the app data folder, not in repositories.
- Not building: prompt or transcript capture, a second review agent, hash-chain anchoring, SLSA L3 and above.

## 11. Open questions

- Hide Live unless the runner is on? Recommendation: yes.

Closed by the owner on 2026-12-28: pausing runner work until steps 1 to 4 exist is moot, since they are built.

Settled: the AGENTS.md write exception for editing tracker items was approved on 2026-12-24; the wording is in
[guided-start.md](guided-start.md), section 9.
