# Spec: a managed program for vibe coding

Status: in progress. Step 1 (the Landed view) is being built; steps 2 to 12 are not started.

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
- While this work is on: no new runner features, no extensions to Toolchain, Flow or the organization map, no
  forecasting work.

## 3. What exists today

- `pull_view.rs` reads one pull request's checks and flags edits to check files and removed or skipped tests. In the app
  only the Live view uses it, for runner jobs; the runner's auto-merge check uses `file_flags`.
- `activity.rs` reads up to 30 recently updated pull requests with merge commit and agent attribution (`agents.rs`).
  It reads no review verdicts and no checks, and does not say which default-branch commits had no pull request.
- Home and the Org view leave Dependabot and Renovate pull requests out (`src/lib/needs.ts`, `src/lib/org.ts`).
- Approving a run writes a hand-off and a JSON run record into the app data folder. The other launch buttons record
  nothing. The record has no base commit, tool, session id or result.
- The runner has an append-only audit table and a branch protection check (`preflight.rs`), for runner jobs only, and no
  command starts its merge loop.
- A `decisions` tracker kind exists. There is no goals kind, risk log, milestone, date or owner field.

Each step below says what the owner sees, what is read and stored, what is reused, which rules and privacy limits it
touches, what it cannot promise, how to accept it, its size (S, M or L) and what it depends on.

## 4. Step 1: the Landed view (version 1 contract)

**Sees.** A new project tab, "Landed": what reached the default branch, newest first, one row per merged pull request or
per commit that came without one. It is loaded only when the tab is opened, so scans and Home cost nothing more.

A row shows:

- Title and when it landed.
- Author or agent sign, from `agents.rs`. Authors are not named beyond what the app already shows. No sign means unknown.
- How it landed: "Pull request #N" or "Straight to main" (with the real branch name).
- Only "merged by the same account" or "merged by another account", compared with who opened it.
- Checks at the merged head: passed, failed, still running, none ran, or unknown. They are what GitHub shows now.
- Reviews: approved by someone else, changes requested, commented, or none. Bot reviews are told apart from people's.
  An approval of an earlier commit says "approved before later changes". The author's own review does not approve.
- Linked work items: scanned items whose id the pull request title, body or commit subject cites (whole token, as
  `org.rs` matches ids), or whose text cites the pull request (`parse::pr_refs`).
- Risk flags from `pull_view::file_flags`.

**Attention flags**, each a glyph plus a word: straight to the default branch, checks failed, no checks ran, risky files
or weakened tests. "No review" and "No linked item" are plain facts, counted but not flagged, because a solo owner has no
second reviewer. Bot pull requests (Dependabot, Renovate) are listed and labelled "bot".

**Summary strip.** Changes, straight to main, failed or missing checks, no review, no linked item. Each counts the listed
rows only and filters the list when clicked. A count with unknown rows says how many, for example "2, and 3 unknown".

**Bound.** The view says "the last N changes, back to <date>". "Load more" reads the next page. Nothing older is implied.

**Unknown is never good or bad.** Unreadable, truncated, not signed in, GitHub lookups off and rate limited each show
"Not checked" with the reason. The view never says "all clear" about data it did not read.

Cases it must handle:

- Squash merge: one commit, one pull request row.
- Merge commit: the branch's commits fold into the pull request's row, also across pages.
- Rebase merge: several commits, one pull request row. They must not look like direct pushes.
- A pull request merged into another branch does not count as review of the default branch. If its commits arrive with
  no pull request into the default branch, the row is "Straight to main" and names that pull request.
- Empty repository, detached head, and default branches not called `main`.
- No GitHub remote: local first-parent commits of the default branch, marked "Not checked: no GitHub remote".

**Reads.** A new `crates/project-core/src/landed.rs`.

- One `gh api graphql` query per page: default branch name and history (50 commits), and for each commit its pull
  requests (base branch, merge commit, head, opener, merger, reviews, checks, title, body). Direct commits carry their
  own checks. The query is a constant; owner, name and cursor go as fields, never built into the query text. Owner and
  name pass `split_repo`, and only a github.com remote is asked.
- Changed files: `pulls/{n}/files` or `commits/{sha}` by GET, at most 4 at a time, for the newest 20 rows inside the
  time budget. Other rows are read when expanded and show "Files not checked" until then.
- Without GitHub: `git log --first-parent` on the local default branch. No fetch.
- Limits: 12 seconds per call, a total time budget, a size cap per answer, and capped checks, reviews and flags. Any cap
  that is hit is said on the row or the view.

**Stores.** Nothing. Pull request bodies are used for id matching and then dropped.

**Reuses.** `pull_view.rs` (`file_flags`, check states), `agents.rs` and the trailer reading in `activity.rs`,
`parse::pr_refs`, id matching in `org.rs`, `remote::split_repo`, `git.rs` (`run`, `run_capture`), `ProjectView.tsx`.

**Rules and privacy.** `project-core` stays read-only. With Hide private on, titles, branch names, item text and file
names are masked for private, internal and unknown repositories, as in the other tabs. The app window only: not in MCP,
the command line or exports in this version. Text from GitHub is stripped of control characters and length-capped.

**Also.** Plain words for readers who are not engineers, usable by keyboard and screen reader, and in light, dark and
narrow windows. Browser mode reads `/mock/landed.json`, made-up data in the git-ignored `public/mock` folder.

**Cannot promise.**

- "Straight to main" rests on GitHub's link between a commit and its pull request, which can lag just after a merge.
- Checks ran on the pull request head, which may not equal the merged result, and may have been re-run since.
- Flags are hints from file names and diff lines. No flag does not mean safe, and they do not cover every file that
  steers a build or an agent (for example lock files and instruction files).
- Rewritten history is not detected: the view reads what the branch holds now.

**Acceptance.**

- Tests with recorded answers cover squash, merge-commit, rebase, direct push, a merge into another branch, a bot pull
  request, a stale approval, no checks, a failed check, a truncated answer and a failing `gh`.
- No failing or partial read produces "passed", "approved" or a zero count without "unknown".
- Local tests cover no remote, a non-GitHub remote, an empty repository, a detached head and a `trunk` default branch.
- UI tests cover each filter, masking under Hide private, and the accessible name of each glyph.
- One manual check against a real repository that has all three merge styles.
- A project scan and Home make no new calls.

**Size** M. **Depends on** nothing.

## 5. Steps 2 to 6: record, check, guard

### 5.1 Step 2: permanent record and audit export

**Sees.** A history that does not slide away as new changes arrive, and "Export audit record" for a date range, in
Markdown and CSV. Gaps are written into the file: periods never read, and facts marked not checked.

**Data.** An append-only log (one JSON line per event) per project in the app data folder: landed changes as first seen,
later corrections as new lines, run approvals, and later the launch records and spot check verdicts. It holds titles,
numbers, commit ids, states and item ids; no bodies, diffs or money figures.

**Reuses.** `landed.rs`, the run records written in `src-tauri/src/lib.rs`, redaction and file writing in `export.rs`.

**Rules and privacy.** No repository writes. The log is local and may hold private titles; exports redact them unless the
project's share switch is on. A damaged line is reported, not skipped silently. Deleting cost records leaves it alone,
since it holds none. The app says how to delete it.

**Cannot promise.** It is not tamper-proof: anyone with this computer account can edit it. It knows only what was read
while the app was open, plus what GitHub still has when it next reads. It is one computer's copy.

**Acceptance.** Reading twice adds no duplicate; a change in checks or reviews adds a line and keeps the old one; no code
path rewrites the file; export of a range lists its gaps; private text is redacted in both formats.

**Size** M. **Depends on** step 1.

### 5.2 Step 3: spot checks

**Sees.** A list to check: every flagged change, plus a fixed share of the rest. Each has a short plain checklist (what
was asked, what changed, was it tried, is anything unexpected), then pass or fail and a note.

**Data.** The sample is chosen from the merge commit id (part of it modulo 100, below the rate), so re-reading cannot
change the pick. Stored in the record of step 2: verdict, date, commit id, rate then in force, and note. Only changes
after the date spot checks were switched on are queued.

**Reuses.** Steps 1 and 2, linked items for "what was asked".

**Rules and privacy.** App data only; nothing is posted to GitHub. Notes are private text for export purposes.

**Cannot promise.** A sample misses things. A pass records that the owner looked, not that the change is correct. Someone
who controls the commit could, with effort, steer its id out of the sample; flagged changes are checked regardless.

**Acceptance.** Every flagged change is queued; the same commit always gives the same pick; a verdict is never edited,
only superseded; changes with unknown facts are listed as "could not be checked", not passed.

**Size** M. **Depends on** steps 1 and 2.

### 5.3 Step 4: guardrails card

**Sees.** Per project, in plain words: is the default branch protected, is a pull request required, which checks are
required, who can bypass including the current login, are secret scanning, push protection and dependency alerts on.
Each is yes, no or unknown, with steps for the owner to apply.

**Data.** GitHub GETs for branch rules, classic protection, ruleset bypass lists and repository security settings, run
with the owner's `gh`. Nothing is stored beyond a line in the record when the answers change.

**Reuses.** The protection reading in `crates/project-runner/src/preflight.rs`, moved into `project-core`.

**Rules and privacy.** Read-only. The app changes no settings and writes no ruleset file into a repository.

**Cannot promise.** Several settings are visible only to administrators, so many answers may be unknown. An agent using
an administrator's `gh` login may be able to bypass or change the rules; the card says so when it sees that.

**Acceptance.** A refused or unreadable answer is never shown as on or off; a bypass for the current login is shown
first; runner behaviour and its tests are unchanged by the move.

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
"inferred". Codex and the Claude desktop app take no session id from the app. Sessions started elsewhere are not recorded.

**Acceptance.** Each launch button writes one line; a failed launch is recorded as failed; a pull request with the line
links to its run; one without it is never shown as linked with certainty.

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

## 6. Steps 7 to 11: the program layer

### 6.1 Step 7: goals

**Sees.** Goals with their success check, the items that cite each, progress per goal, and items with no goal.

**Data.** A new `goals` tracker kind (for example `GOALS.md`: id, outcome, success check), read like other trackers.
Items cite a goal id in their text. Nothing is stored by the app.

**Reuses.** `manifest.rs` (`TrackerKind`), `parse.rs`, id matching in `org.rs`, `handoff.rs` to include the cited goal.

**Rules and privacy.** Generic parsing with a test in `parse.rs`. Goal text is masked and withheld like item text.

**Cannot promise.** A cited goal does not show the work serves it. Progress counts rows, not outcomes.

**Acceptance.** A project without goals looks as before; an unknown goal id is reported.

**Size** M. **Depends on** step 1.

### 6.2 Step 8: dated decisions and risks log

**Sees.** Decisions and risks with date, question or risk, answer or mitigation, who decided, status and linked item.
Closed rows stay visible.

**Data.** The existing `decisions` kind, extended with optional date, decider and status columns, and risks in the same
shape (own file or same file, see open questions). Read from committed Markdown; nothing stored by the app.

**Reuses.** `parse.rs`, `manifest.rs`, `org.rs`, `src/lib/programme.ts` (today's undated log).

**Rules and privacy.** Generic parsing with tests. Masked like item text.

**Cannot promise.** It holds what was written down. A decision made in a chat and never recorded is not there.

**Acceptance.** Old decision files still read the same; closed rows show; a missing date shows as not recorded.

**Size** M. **Depends on** nothing.

### 6.3 Step 9: status report export

**Sees.** "Export status report" for a project or group: progress, what landed since a date, spot check results, work in
progress, stuck work, decisions, risks, and what was not read.

**Data.** Only what the app already read, plus the record of step 2. Writes a dated file in the exports folder.

**Reuses.** `export.rs`, `timeline.rs`, `landed.rs`, the group roll-up.

**Rules and privacy.** Private-text redaction and the cost switches apply. No repository writes.

**Cannot promise.** It reports records, not quality or delivery dates.

**Acceptance.** Every section states its period and gaps; private text and money are left out unless switched on.

**Size** S for one project, M with groups. **Depends on** steps 2 and 3; goals and risks appear once steps 7 and 8 exist.

### 6.4 Step 10: owners, dates and milestones

**Sees.** Optional owner, due date and milestone on items; overdue and at-risk rows in "Needs you"; a view per milestone.

**Data.** Optional table columns or inline tokens in trackers. Nothing stored by the app.

**Reuses.** `parse.rs`, `model.rs`, `src/lib/needs.ts`, the Timeline view.

**Rules and privacy.** Generic parsing with tests. An owner name in a tracker is private text for export and masking.

**Cannot promise.** No forecast: a date is what was typed, not what will happen.

**Acceptance.** Trackers without the fields are unchanged; an unreadable date is reported, never guessed.

**Size** M. **Depends on** step 7.

### 6.5 Step 11: add and edit items in the app

**Sees.** Add an item, set its state or priority, answer a decision; a preview of the file change before saving.

**Data.** Writes one tracker file in the project; each edit goes into the record of step 2.

**Reuses.** Item hashes, the guarded write pattern in `starter.rs` and `adopter.rs`, the switch pattern of cleanup.

**Rules and privacy.** This needs a new write exception in AGENTS.md, approved by the owner before any code: per-project
switch, outside `project-core`, hash check, diff preview, symlink refusal, tests. Nothing is committed or pushed.

**Cannot promise.** It cannot stop an agent editing the same file, only refuse when the file changed since it was read.

**Acceptance.** A stale file is refused; other bytes are unchanged; every write has a preview and a record line.

**Size** L. **Depends on** step 2 and the owner's decision.

## 7. Step 12: simpler navigation, and what pauses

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

- Landed view: what reached the default branch, with checks, reviews, linked items and attention flags.
- Permanent record: append-only log in the app data folder and an audit export by date range.
- Spot checks: every flagged change plus a fixed-rate sample, with a short checklist and a saved verdict.
- Guardrails card: branch protection, who can bypass, secret and dependency scanning, with steps for the owner.
- Launch record: every launch button logs tool, hashes, base commit, branch and session id, and asks for a run line.
- Session guard settings: optional Claude rules passed from the app data folder, stated as bypassable.
- Goals: a goals tracker kind with progress per goal and items with no goal.
- Dated decisions and risks log, extending the decisions tracker kind.
- Status report export for a project or group.
- Owners, dates and milestones on items.
- Add and edit items in the app, after the owner approves an AGENTS.md write exception.
- Simpler navigation: five default views, the rest under Advanced, Live only when the runner is on.

## 10. Decisions

- The unit of record is what landed, not what a tracker says.
- Only step 1 is being built now. The plan as a whole is written up with the owner's approval.
- "No review" and "No linked item" are facts, not attention flags.
- The record stays in the app data folder, not in repositories.
- Not building: prompt or transcript capture, a second review agent, hash-chain anchoring, SLSA L3 and above.

## 11. Open questions

- What share of unflagged changes should be sampled? Recommendation: 10%, adjustable per project.
- May an audit export include private text? Recommendation: redacted by default, included only with the share switch.
- Record landed changes whenever the Landed tab loads, without a separate switch? Recommendation: yes, and say so there.
- How far back should the first record reach? Recommendation: what the first load shows, more only by "Load more".
- Approve an AGENTS.md write exception for editing tracker items? Recommendation: decide only after steps 1 to 4.
- Pause runner work until steps 1 to 4 exist? Recommendation: yes, fixes only, and hide Live unless the runner is on.
- Risks in the decisions file or their own file? Recommendation: their own `RISKS.md`, read by the same rules.
