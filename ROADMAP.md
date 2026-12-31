# Roadmap

The plan and the work around it for Oratio Vibe (formerly Project Explorer). Oratio Vibe reads this file, so keep every item of related
work here, including follow-ups, checks and open decisions, and tick items off as they merge. Use `- [ ]` not started,
`- [~]` in progress, `- [x]` done. An item that needs another one first says `depends on …` and names it. The design for the
programme and cost work is in [docs/PROGRAMME_COST_DESIGN.md](docs/PROGRAMME_COST_DESIGN.md); section numbers below refer to it.

## Done

- [x] Run tab: work queue, cross-platform launch, hand-off file and ledger view (PR #3)
- [x] Release workflow with unsigned installers and build-provenance attestations (PR #1)
- [x] Read a multi-word ledger status and treat "not started" as queued (PR #4)
- [x] Open in Claude works without a lead prompt, with a tool-neutral starter lead prompt to view, copy or create (PR #6)
- [x] Release 0.1.2 published (PR #7)
- [x] Design proposal for programme and cost management (PR #8)

## Phase 1: cost foundation

- [x] Add optional Cost, Tokens and Minutes columns to the ledger parser and the Run tab's progress view (design 5.1) (PR #10)
- [x] Update the starter lead prompt to record cost, tokens and minutes in the ledger, and to keep them out of public repositories (design 5.1) (PR #10)
- [x] First-use notice for cost tracking listing every path cost data can leave the machine, all switches off until confirmed (design 4) (PR #10)
- [x] Per-project opt-in for cost tracking, off by default, with a persistent "cost data on" marker on every screen that shows an amount (design 4) (PR #10)
- [x] Warn when a project's ledger holds cost columns and its remote is public or unknown (design 3) (PR #10)
- [x] Action to delete every cost record the app holds, and report what was deleted (design 4) (PR #10)

## Phase 2: planned against actual

- [x] Extend the run record with planned cost and actual cost, each labelled measured, reported or estimated (design 5.1), depends on Per-project opt-in for cost tracking (PR #11)
- [x] Versioned, editable price table for tokens and hours, stored with each record (design 5.1), depends on Extend the run record with planned cost (PR #11)
- [x] Budget, spend and remaining per project, with cost per merged item, on the Run tab (design 5.3), depends on Extend the run record with planned cost (PR #11)

## Phase 3: usage-log reader

- [x] Optional adapter that totals per-session token usage for one AI tool and links it to a run, behind its own opt-in that names the folders it reads (design 5.2), depends on Extend the run record with planned cost (PR #12)
- [x] Tests and a threat-model entry in SECURITY.md for reading files outside the project (design 7), depends on Optional adapter that totals per-session token usage (PR #12)

## Phase 4: programme level

- [x] Programme grouping: a named set of projects in a local config file with an optional shared budget (design 5.4) (PR #13)
- [x] Programme roll-up on the home view: spend, remaining, stuck items, open decisions and their age (design 5.4), depends on Programme grouping (PR #13)
- [x] Cross-project "depends on" in the queue (design 5.4), depends on Programme grouping (PR #13)
- [x] Decision and risk log built from the needs-decision and stuck rows in ledgers (design 5.4), depends on Programme grouping (PR #13)

## Phase 5: forecasts and alerts

- [x] Forecast for the remaining queue as a range, from historical cost per item (design 5.3), depends on Budget, spend and remaining per project (PR #14)
- [x] Items that cost far more than the median, and rework cost (design 5.3), depends on Budget, spend and remaining per project (PR #14)
- [x] Soft alerts at a configurable share of budget and when a run's projected cost exceeds its cap (design 5.5), depends on Budget, spend and remaining per project (PR #14)
- [x] Hide-amounts toggle for presenting or screen sharing (design 3) (PR #14)

## Phase 6: export and exposure

- [x] CSV and Markdown export that states the file is unencrypted and names its path (design 5.6), depends on Budget, spend and remaining per project (PR #15)
- [x] Keep cost fields out of MCP and CLI output unless enabled per project (design 3), depends on Per-project opt-in for cost tracking (PR #15)
- [x] Show exactly what the hand-off contains before a session starts, with budget figures off by default (design 3) (PR #15)
- [x] Document the privacy model and the exposure paths in README and SECURITY.md (design 4) (PR #15)

## Tracker sources beyond ROADMAP files

- [x] Read items from specs and plans folders (Status line, phasing, open questions) and from GitHub issues, shown read-only and kept out of run queues (PR #16)

## Phase 7: choice of AI tool for Run

- [x] Choose the AI tool for Run launches per project or globally, with Claude Code CLI as the default: a fixed list (Claude Code, Codex) the launcher looks up by name, never a program or flags typed into a setting; Copilot CLI and Grok Build are added once their prompt argument is checked
- [x] Make the hand-off prompt and the starter lead prompt tool-neutral, with wording per tool where a tool needs it (they already named no tool; tests now keep it that way, and `CLAUDE.md` stays as one named instruction file)
- [x] Sessions list on the Run tab from `claude agents --json`, matched to projects by folder: working, idle or waiting for you and why, with no output copied (documented exception to the git and gh only rule for core, in CLAUDE.md, CONTRIBUTING.md and SECURITY.md). Left for later: matching sessions to run records, a process-alive fallback for other tools, and checking that desktop sessions appear in the list
- [x] Offer Claude Code desktop as a launch option: runs `claude --desktop` in the project folder and copies the short prompt to paste, since a desktop session cannot be started with a prompt from outside

## Phase 8: worktree integration

- [x] Phase 1, dependency and model: add worktree-core at v0.2.0, add WorktreeInfo and the mapping, with tests on a throwaway repo (docs/specs/worktree-integration.md section 9) (PR #26)
- [x] Phase 2, Worktrees view and Detail: the tab, the per-worktree VS Code and Claude targets, and the Board line for linked Now items (PR #27)
- [x] Phase 3, stale claims: queue rule change in project-core::queue with tests; the Run tab shows stale claims and lets them be ticked (PR #28)
- [x] Phase 4, candidates and guarded cleanup: candidate rules in project-core, read-only; opt-in per-project cleanup through worktree-core's checks (PR #29)
- [x] Phase 5, squash-merge proof upstream: worktree-explorer v0.3.0 adds the opt-in pr-merge-check (oratiostudio/worktree-explorer#34); pinned here with the feature on, and branches merged by a pull request are offered for cleanup once GitHub confirms their exact tip (docs/specs/worktree-integration.md section 9) (PR #34)

## Phase 9: usage figures apart from money

Decided 2026-12-15 after an independent review (design 9.6): tokens and minutes are usage figures, shown on the owner's own machine
without the cost notice. Cost, budgets, dollar limits and the price table keep every gate. MCP and CLI output keeps stripping tokens
and minutes by default. "Hide amounts" keeps masking all of them.

- [x] Split usage from money in the interface: show a ledger's tokens and minutes, and the run-record usage, without cost tracking being on; keep dollars, budgets and the price table behind the notice and the per-project opt-in (design 3, 9.6) (PR #36)
- [x] Let the usage-log reader be switched on with its own opt-in only, without cost tracking, keeping the screen that names the folders it reads (design 5.2, 9.6), depends on Split usage from money in the interface (PR #37)
- [x] Let an export carry usage figures without the cost notice's exports switch, keeping the "not encrypted" note and the hidden-amounts rule (design 5.6, 9.6), depends on Split usage from money in the interface (PR #38)
- [x] Trigger the public-repository warning on a Cost column only, and soften it for a ledger that holds tokens or minutes alone (design 3, 9.6) (PR #41)
- [x] Reword the cost notice, README, SECURITY.md, the starter lead prompt and the design document to say cost and budget figures are sensitive and tokens and minutes are usage figures; keep the MCP and CLI default stated as it is (design 3, 9.6) (PR #52)
- [x] Stop free-text redaction from mangling words such as "design tokens", and have it cover minutes if it stays (design 3) (PR #41)
- [x] Make exports match "tokens first": carry measured run-record figures as well as the ledger, show tokens before cost, label provenance (keep the `~` estimate mark) and show the price-table version (design 5.6, 9.3) (PR #51)
- [x] Show the price table a run record was saved under, or compute with it, so "uses price table v1" is true (design 5.1) (PR #50)
- [x] Bound the usage-log reader with an end time and read sessions run in sibling worktrees, so measured tokens neither over- nor under-count (design 5.2) (PR #43)
- [x] Make "Hide amounts" cover the usage-read message and the price line (design 3) (PR #42)
- [x] Do not let a typed figure be labelled measured (design 5.1) (PR #42)
- [x] Add a token budget and a token limit in the hand-off, as a request with soft alerts and no enforcement (design 9.3, 9.4), depends on Split usage from money in the interface (PR #39)
- [x] Keep the four token classes (input, output, cache creation, cache reads) in records, the price table and exports, so dollar conversion is honest (design 5.1, 9.3), depends on Split usage from money in the interface (PR #45)

## Phase 10: org view, cross-repo map and agent experience

Spec: [docs/specs/org-view.md](docs/specs/org-view.md); section numbers below refer to it.

- [x] Read a committed project manifest with tracker kinds (roadmap, owner, decisions, in-flight, procedure), row ids, a "No tracker" state and procedures kept out of progress, with parser tests (spec 4) (PR #57)
- [x] Org view across repositories: what needs a person, what is held up and by what, in flight and next up, with a Hide private toggle (spec 5), depends on Read a committed project manifest (PR #58)
- [x] Cross-repo links, declared and inferred, with the rule that a public manifest never names a private repository and a warning when one does (spec 4.3), depends on Read a committed project manifest (PR #59)
- [x] Cross-repo Mermaid map at repository level with drill-down to documents and items (spec 7), depends on Cross-repo links (PR #60)
- [x] Org-level MCP tools and command-line commands: get_org, whats_needed_from_owner, get_dependencies, next_item (spec 8.1) (PR #68), depends on Org view across repositories
- [x] MCP server instructions, read-only annotations, stable item references, paging and freshness (spec 8.2) (PR #69)
- [x] Withhold private repositories' item text from MCP, command line and exports unless turned on per repository, with tests (spec 8.3), depends on Read a committed project manifest (PR #74)
- [x] Add a tool-neutral AGENTS.md, with CLAUDE.md pointing to it (spec 10) (PR #70)
- [x] Adopter snippet and manifest starter offered on the project card (spec 10) (PR #71), depends on Read a committed project manifest
- [x] Move the worktree-core pin and show evidence verdicts and reasons in the Worktrees tab and org view (spec 9.1) (PR #72), pin already at v0.3.1 which has the evidence API
- [x] get_cleanup_candidates MCP tool that hands cleanup to worktree-explorer's MCP server, with no write tool here (spec 9.2), depends on Move the worktree-core pin (PR #75)
- [x] Opt-in read of manifests and trackers through gh for repositories that are not checked out (spec 6) (PR #73), depends on Cross-repo links
- [ ] Move the shared folder-walking and worktree discovery code into worktree-core, depends on worktree-explorer: a release that exports it (spec 9.3); blocked, waiting on that release
- [x] Update README, SECURITY.md and CONTRIBUTING.md for the manifest, private-repository handling and remote reads (spec 11), depends on Withhold private repositories' item text (PR #76)

## Project runner (docs/specs/lead-runner.md)

- [x] A1 Spec docs/specs/lead-runner.md (PR #77)
- [x] A2 Agent fingerprint survey with anonymised fixtures (PR #79)
- [x] B1 project-core::agents: classify PRs, commits and branches by agent with confidence (PR #81)
- [x] B2 Agents view in the app and get_agents MCP tool (PR #85)
- [x] B3 Read-only GitHub event feed with ETag polling (PR #78)
- [x] B4 Product timeline: progress over time, lead time and agent per item (PR #88)
- [x] C1 project-runner crate: SQLite store, job state machine, run lock, audit log (PR #80)
- [x] C1 follow-up: fence stale runners, record late pull requests, re-check approval on fix (PR #84)
- [x] C2 Agent adapter trait, fake adapter and Claude Code headless adapter (PR #82)
- [x] C3 Job worktree and branch creation, clean-start checks, cleanup via worktree-core (PR #83)
- [x] C4 Merge loop: push and open the pull request, further turns, next job on merge and green, pause on red or two failures (PR #90)
- [x] C5 Enforced limits per job and global stop (PR #93)
- [x] C5 follow-up: settings screen for the job limits (the global stop is on the Live view since D3) (PR #172)
- [x] C7 Optional GitHub auto-merge, off per repository by default, behind branch protection and an independent review check (PR #98)
- [x] C6 keychain credentials, repo allow-list, branch protection check (PR #86)
- [x] D1 App to runner link over a local socket (PR #89)
- [x] D2 Live tab: runner jobs, agent telemetry, checks and test flags (PR #91)
- [x] C8 Codex adapter, tested against a fake codex only, depends on C2 (PR #94)
- [ ] C8 follow-up: confirm the Codex adapter's flags, sandbox settings, events and token fields against an installed Codex; blocked, waiting on Codex being installed
- [x] C9 Generic ACP adapter, tested against a fake agent only and refused by the merge loop, depends on C2 (PR #97)
- [ ] C9 follow-up: confirm the ACP adapter's messages and token fields against an installed agent; blocked, waiting on an ACP agent being installed
- [x] D3 Start, pause and stop controls for the runner in the app, with the audit log on screen (PR #95)
- [x] D3 follow-up: approve-queue control in the app, depends on C4 (PR #103)
- [x] D4 Runner usage in the cost, forecast and programme views, ledger export and job read tools, depends on C2 (PR #92)
- [x] E1 Docs and an example workflow for the GitHub Actions mode on private repositories (docs/github-actions-mode.md; not run on GitHub) (PR #96)
- [x] E2 README, SECURITY.md and CONTRIBUTING.md for the project runner (PR #99)
- [x] C10 Show, approve and pass on the whole row and its "Done when" check: in some table layouts the runner approves a task that was never shown (asked for by the owner on 2026-12-27, before the first real run) (PR #203)

## Managed program (docs/specs/managed-program.md)

- [x] MP1 Landed view: what reached the default branch, with checks, reviews, linked items and attention flags (spec 4) (PR #106)
- [x] MP1 follow-up: say on the Landed view when an approval was of an earlier commit (spec 4), depends on MP1 Landed view (PR #173)
- [x] MP2 Permanent record: append-only log in the app data folder and audit export by date range (spec 5.1), depends on MP1 Landed view (PR #108)
- [x] Keep what the pages read (Timeline, Toolchain, Agents, Landed, Worktrees), show its age, refresh in the background, and save the GitHub answers that cannot change (asked for by the owner) (PR #110)
- [x] MP3 Spot checks: every flagged change plus a fixed-rate sample, checklist and saved verdict (spec 5.2), after MP2, depends on Decide the spot check sampling rate (PR #111)
- [x] MP4 Guardrails card: branch protection, who can bypass, secret and dependency scanning, read-only (spec 5.3) (PR #122)
- [x] MP5 Launch record for every launch button, with a run line asked for in the pull request (spec 5.4), depends on MP2 Permanent record (PR #128)
- [x] MP6 Optional session guard settings for app-launched Claude sessions (spec 5.5), depends on MP5 Launch record (PR #174)
- [x] MP7 Goals tracker kind with progress per goal (spec 6.1), depends on MP1 Landed view (PR #130)
- [x] MP8 Dated decisions and risks log extending the decisions tracker kind (spec 6.2) (PR #129)
- [x] MP9 Status report export for a project or group (spec 6.3), depends on MP3 Spot checks (PR #131)
- [x] MP10 Owners, dates and milestones on items (spec 6.4), depends on MP7 Goals (PR #175)
- [x] MP11 Add and edit items in the app (spec 6.5), after MP2, depends on Decide the AGENTS.md write exception (PR #153)
- [x] MP12 Simpler navigation: five default views, the rest under Advanced, Live only when the runner is on (spec 7). Done: the project page tabs (Plan, Activity, Cost, Advanced; brought forward by the owner on 2026-12-23), and Program (project groups) and Projects (every project) in the sidebar, which leaves Home with what needs you; and Organization as the top level, with totals and repositories only. The Safety tab came with MP3. Agents and Timeline then moved under Advanced in the sidebar, and Live shows only while the runner is on (PR #176), depends on MP3 Spot checks

## Always-on graph (docs/specs/always-on.md)

- [x] AO1 Always-on spec and roadmap rows (PR #112)
- [x] AO2 Local changes show by themselves: a watcher in the app, a settings file, and approving refuses a row that changed (spec 5), depends on AO1 Always-on spec (PR #113)
- [x] AO3 GitHub changes show by themselves: pull requests, their checks and the default branch (spec 5), depends on AO2 Local changes (PR #114)
- [x] AO4 Sessions and runner jobs on Home and project cards (spec 5), depends on AO3 GitHub changes (PR #115)
- [x] AO5 The app stays on after the window closes: menu bar icon, pause, open at login (spec 5), depends on Decide whether AO5 may add a second package, and after AO3 (PR #119)
- [x] AO6 Live graph for a project, five steps with the work on them (spec 6), depends on AO4 Sessions and runner jobs (PR #116)
- [x] AO7 Step panel with loop, tool and model (spec 6), depends on AO6 Live graph (PR #117)
- [x] AO8 Graph strip on Program (spec 6), depends on AO6 Live graph (PR #118)
- [x] AO9 Landed changes saved while the page is closed (spec 7), depends on AO5 The app stays on (PR #120)
- [x] AO10 Briefing without AI: what moved, what is stuck, what needs you (spec 7), depends on AO4 Sessions and runner jobs (PR #121)
- [x] AO11 Harness view comparing the tools (spec 7), depends on MP4 Guardrails card (PR #123)
- [x] AO12 Runner keeps harness, model and step (spec 7), depends on MP4 Guardrails card, and after AO6 (PR #124)
- [x] Runner keeps tool, model and step for each agent turn, not only the last (spec 7), depends on AO12 Runner keeps harness (PR #134)
- [x] AO13 Model names from usage logs (spec 7) (PR #125)
- [x] AO14 Model view with tokens and results by model (spec 7), depends on AO13 Model names (PR #126)
- [x] AO15 Program lead switch and preview (spec 7), depends on Decide whether to build AO15 and AO16, and after AO10 (PR #133)
- [x] AO16 Program lead note (spec 7), depends on Decide whether to build AO15 and AO16, and after AO15 (PR #138)

## Guided start and onboarding (docs/specs/guided-start.md)

Asked for by the owner on 2026-12-23. All approved on 2026-12-24.

- [x] GS1 "Is this project ready?": one list of needs and its checks, read-only, for every project (spec 3 and 6), depends on Decide whether to build the guided start, and after MP7 and MP8 (PR #142)
- [x] GS2 Survey with multiple-choice answers kept in the record, and the token disclaimer (spec 4), depends on GS1 (PR #143)
- [x] GS3 The list of needs over MCP, read-only (spec 7), depends on GS2 Survey (PR #144)
- [x] GS4 New project: preview and create the design document, goals, risks, agent rules and tracker (spec 5), depends on Decide the AGENTS.md write exception, and after GS2 (PR #149)
- [x] GS5 Onboarding a project under way: draft the missing files, list the GitHub steps, offer the rest as rows (spec 6), depends on GS4 New project (PR #150)
- [x] GS6 An AI drafts a project over MCP and the owner confirms it in the app (spec 7), depends on GS4 New project (PR #152)

Asked for by the owner on 2026-12-29: one place to capture the data the Plan tabs show, so that missing files get filled in. Added to the roadmap that day. A row here is not approval to build it.

- [x] GS13 Write the spec for which pages are required, recommended or optional, where they are shown and how they are asked once (docs/specs/project-setup.md), approved by the owner on 2026-12-30. A spec only (#238)
- [ ] GS7 Extend the survey to cover discovery, key user flows, the quality bar and known risks, with a preview before any file is written and no existing file overwritten. Discovery answers go to no coding agent, also not over MCP, depends on Decide on GS7
- [ ] GS8 "Fill this in" on each tab whose file or part is missing, opening the matching questions, depends on GS7 Extend the survey
- [ ] GS9 "Draft with agent": the owner starts a coding agent that reads the code and suggests answers, and the owner confirms each before anything is written. Discovery evidence and the riskiest assumption stay the owner's to write, and the agent is not given the discovery page, depends on GS7 Extend the survey
- [ ] GS10 Review the Plan tab names, Discovery and Brief first, and rename and clarify them, after GS8 and GS9
- [x] GS11 Flag an unfinished survey: say on the project's card, its page and Home that questions are unanswered and how many, with a button that opens the next one. It counts the questions GS7 adds once they exist (PR #223)
- [x] GS12 Make the readiness survey agent-led for a project under way: an agent reads the project and fills in what it can find, such as the kind of app, and the owner is asked only for decisions, blockers, and what the agent cannot detect or does not know and needs to. Each filled answer says it is an AI's suggestion and why. Asked for by the owner on 2026-12-30; overlaps GS9, which drafts the parts GS7 adds. The owner decided on 2026-12-30 that they confirm the filled answers together in one click, so an AI alone still confirms nothing (#232)
  - Done when: on a project under way, the survey shows the detected answers filled in with their source, lists separately what only the owner can answer, and nothing an AI filled in counts as answered until the owner confirms them in one click

## Agent roles and review loops (docs/specs/agent-roles.md)

AR1 to AR4 approved by the owner on 2026-12-24. The rest waits for the owner.

- [x] AR1 Agent roles spec and roadmap rows (PR #135)
- [x] AR2 A command that starts the runner, `project-runner run` (spec 6), depends on AR1 Agent roles spec, and after AO12 (PR #136)
- [x] AR3 The builder gets the error text of a failed check (spec 6), depends on AR1 Agent roles spec (PR #137)
- [ ] AR4 First real run on a test repository (spec 6), depends on AR2 A command that starts the runner, after AR3, and after C10, and after owner work: the test repository, its rule and the token
- [ ] AR5 Private repositories: the runner signs in as a GitHub App (spec 6), depends on Decide on AR5, and after AR4
- [ ] AR6 Runner settings and a Start button in the app (spec 6), depends on Decide on AR6, and after AR4
- [ ] AR7 Flows as saved files (spec 5), depends on Decide on AR7, and after AR4
- [ ] AR8 Read-only reviewer (spec 4), depends on Decide on AR8, and after AR7
- [ ] AR9 The review loop (spec 4), depends on AR8 Read-only reviewer
- [ ] AR10 Roles on the graph (spec 5), depends on AR9 The review loop
- [ ] AR11 Template picker and node settings (spec 5), depends on AR9 The review loop
- [ ] AR12 Screenshots of every change (spec 6), depends on Decide on AR12, and after AR1
- [ ] AR13 UX reviewer (spec 4), depends on AR11 Template picker, and after AR12

## Claude projects (docs/specs/claude-projects.md)

Asked for by the owner on 2026-12-26. CP1 to CP6 approved. CP7 to CP9 wait for the owner.

- [x] CP1 Claude projects spec and roadmap rows (PR #163)
- [x] CP2 Share Claude Code agents and skills in the repository: stop ignoring `.claude/agents/` and `.claude/skills/`, keep the rest of `.claude/` ignored (spec 4), depends on CP1 Claude projects spec (PR #165)
- [x] CP3 Rust reviewer and test runner agents (spec 4), depends on CP2 Share Claude Code agents (PR #166)
- [x] CP4 Setup guide for running this repository from a Claude project, with the instructions to paste (spec 3); written (PR #168). Done: the owner counts the project set up with instructions adapted from it, where a cloud thread took PR #182 to merge (CI work the owner asked for, not a roadmap item), depends on CP1 Claude projects spec
- [x] CP5 `/vibe-next` skill: show the next ready item, check for clashes, and wait for the owner's go-ahead (spec 5), depends on CP2 Share Claude Code agents (PR #167)
- [x] CP6 Hosted MCP server spec, design only (spec 6; docs/specs/hosted-mcp.md), depends on CP1 Claude projects spec (PR #169)
- [ ] CP7 Hosted MCP server: read-only tools for public repositories (spec 6), depends on Decide on CP7, and after CP6
- [ ] CP8 Hosted MCP server: sign-in and private repositories (spec 6), depends on Decide on CP8, and after CP7
- [ ] CP9 Connect the hosted MCP server to Claude projects and update the setup guide (spec 6), depends on CP7 Hosted MCP server, and after CP4

## Companion app, stage 1: the agent works from the owner's product intent

Asked for by the owner on 2026-12-27: the app as a visual companion to any coding agent (Claude Code, Codex, GitHub Copilot, Cursor and Grok, Google Gemini), from idea to learning from use, with product management principles covered. All 17 rows approved for the roadmap on 2026-12-27. A row here is not approval to build it.

- [x] CA1 Project brief: purpose, users, non-goals, goals, open decisions and risks in every hand-off and prompt and over MCP, previewed first, under the private share switch (PR #194). Not tried yet in the desktop app on a Mac or on Windows
- [x] CA2 Done when: an acceptance check per item, shown on its card, given to the agent and asked for in the pull request (PR #197). Changing the check of an existing row came with CA6. The lead runner does not pass on a check that stands on another line or in a later column
- [x] CA3 Every agent connected: MCP and AGENTS.md setup per tool, start Copilot, Grok Build and Antigravity, and detect and attribute Grok Build and Antigravity (PR #195). The commands of the tools are tested, but Copilot, Grok Build and Antigravity were not started for real yet
- [x] CA4 Guidance notes: a correction or priority change written in the app, which the agent reads over MCP at its next step (PR #196). The app cannot tell whether an agent has read a note

## Companion app, stage 2: shape, check and ship

- [x] CA5 Discovery page: target user, problem, evidence, riskiest assumption and the cheapest way to try it (PR #204)
- [x] CA6 Edit direction: change goals, non-goals and item text in the app with a preview, depends on Decide on CA6. Not tried yet in the desktop app. Adding or taking out a goal, and what the product is for and who uses it, are still changed in the file (PR #205)
- [x] CA7 Priorities and first version: tie each item to a goal, rough value and effort, and a cut line for the first release. Not tried yet in the desktop app. Nothing is ordered by value or effort, and the cut line and new table columns are written in the file (PR #207)
- [x] CA8 Design review: key user flows, screens of each change and the owner's approval, beside AR12 and AR13. Not tried yet in the desktop app. The project keeps the images itself: taking screenshots (AR12) and the UX reviewer (AR13) are not built. The audit export does not list approvals (PR #208)
- [x] CA9 Agent-proposed decisions and risks over MCP, which the owner confirms, depends on Decide on CA9. Not tried yet in the desktop app or with a real agent. The owner copies the row into the file and discards the proposal by hand; the row has fixed columns, and the audit export does not list proposals (PR #211)
- [x] CA10 Quality bar: security, privacy, accessibility and speed checks for each kind of app. Not tried yet in the desktop app. The app runs none of the checks, a project cannot change the lists, and they are not reviewed by a security or accessibility specialist (PR #209)
- [x] CA11 Try it: a walkthrough per item and goal, where a fail becomes a new item, depends on CA2 Done when. Not tried yet in the desktop app. What to try is the one check that is written down, not steps; the new item is not linked to the mark, and the audit export does not list marks (PR #210)
- [x] CA12 Release page: what a version holds, checks before release, release notes and how to roll back. Not tried yet in the desktop app. A version is a milestone or the first release above the cut line, and has no date, tag or released state; goals are not in the checks, and nothing is released, run or written (PR #212)
- [x] CA13 Cloud agents and fresh view: show cloud work through early draft pull requests, and fetch on a click, depends on Decide on CA13. Not tried yet in the desktop app, with a private repository or on Windows. A cloud agent shows only once it opens a draft pull request; only an `origin` on github.com is fetched, with the sign-in of `gh`, and branches deleted there stay (PR #213)

## Companion app, stage 3: learn from use

- [x] CA14 Feedback inbox: issues and pasted notes turned into items tied to goals. Not tried yet in the desktop app or with real issues of others. The app does not remember which feedback became an item, and closes or answers no issue (PR #214)
- [x] CA15 Goal results: the owner records the measured value against each success check, with no telemetry. Not tried yet in the desktop app or on Windows. The owner measures; there is no field for the day of measuring, a taken back value stays in the record file, and the values of a removed goal are not shown (PR #215)
- [x] CA16 Operate checklist: monitoring, backup and incident items for apps that run a service. Not tried yet in the desktop app or on Windows. Nine fixed lines that a project cannot change, not reviewed by an operations specialist; the app checks no service, a mark does not age, and it does not remember which lines became items (PR #216)
- [x] CA17 Look back: after a milestone, turn lessons into new agent rules. Not tried yet in the desktop app or on Windows. A rule is copied into `AGENTS.md` by hand: the app writes nothing into the project. Lessons go by the milestone's text, so a renamed milestone shows none, and the check is for one exact line in the root `AGENTS.md` (PR #217)

## Related work and follow-ups

- [x] Add a project lead prompt (`prompts/dev-lead.md`) so every run is told to tick its tracker row in the same pull request (PR #47)
- [x] Rescan the tracker when the window regains focus and from the Run tab's Refresh, so the queue and the changed-rows warning do not go stale (PR #48)
- [x] Check the Run tab's starter prompt panel in the running desktop app and add Run screenshots to docs/screenshots (taken from the 0.1.2 build on main with a demo project, toolbar cropped out) (PR #23)
- [x] Verify the build-provenance attestations on the 0.1.2 release files (checked the macOS arm64 CLI archive, the universal .dmg and the Windows setup .exe on 2026-12-15; the other 12 files were not checked) (PR #19)
- [x] Re-verify that the app makes no network requests of its own before each release that touches cost data (design 3). Checked 2026-12-15 on a 0.1.2 build with phases 1 to 8: no code that opens a connection, and no internet sockets while the Run tab, a run approval and a hand-off were used. Export step re-checked 2026-12-15 on the code only (live export check still outstanding): `export.rs` and `export_report_cmd` have no network or process calls, `reqwest` is built only for Android and non-macOS Apple targets, the front end only fetches same-origin mock files, and the release CSP limits `connect-src` to the app. Repeat before any release that changes what exports or adds a dependency (PR #53)
- [x] Add a release checklist (version bump files, tag, review the draft, publish) to CONTRIBUTING.md (PR #18)
- [x] Add this file's own format notes to the README so other projects can adopt the same pattern (PR #18)
- [x] Format the Rust code with cargo fmt and check the formatting in CI (PR #87)
- [x] Release 0.2.0: published on 2026-12-26 from commit 8f380de, after a live check of connections and with every attestation verified (notes in `docs/releases/v0.2.0.md`) (PR #164)
- [x] Retire the Flow view: it repeated the Board, and Graph and Branches & PRs already show its links (PR #156)
- [x] Make item dependencies useful: read every item a row says it depends on, also from a table's "Depends on" column, show what an item waits for and what finishing it unblocks, and let the owner pick them when adding an item (PR #157)
- [x] Home leads with what needs you across all projects (PR #101)
- [x] Plain words in the interface text (PR #102)
- [x] Rename to Oratio Vibe, with the sidebar layout (PR #104)
- [x] Home as a dashboard, with the program lead panel near the top (PRs #139, #141)
- [x] Survey: name the programs a project needs, documents as a kind of project, optional programs, and a changed answer is not lost (PRs #145, #147, #148)
- [x] New app icons (PR #151)
- [x] Design pass of every page, with a Settings page and clickable project cards (PR #155)
- [x] README screenshots taken again, and every roadmap row, spec status and to-do list checked against the code (PR #158)
- [x] A spec's "Done when" tables and tables that explain statuses no longer count as items (PR #159)
- [x] A warning when a project's folder is behind its default branch or has items that are not merged, on its page, in Hand to agent and over MCP (PR #160)
- [x] A plan's list line that starts with "Done (#26):" counts as done, and a session that finished stays on Home and its project's card while it is open (PR #161)
- [x] Hand to agent no longer takes a run log such as `build-log/DEVLEAD_RUN.md` for the lead prompt (PR #162)
- [x] Org view follow-up: the age of "Needs you" rows in the app and in `whats_needed_from_owner` (org view spec 5 and 8.1), taken from `git blame` of the row's line (PR #177)
- [x] Sessions follow-ups: match sessions to run records, tell whether another tool's process is alive, and check that desktop app sessions appear in the list. Done: running sessions say which approved run or button started them, and desktop app sessions do appear (macOS, Claude Code 2.1.352) (PR #178), and the view says which other coding agents are running in the project, read from the process list, which the owner approved on 2026-12-27 (PR #180)
- [x] MP1 check: Landed against a real repository that has all three merge styles (managed program spec 4). Merge and squash matched GitHub on this repository and worktree-explorer (PR #179). A rebase merge of two commits matched on neovim/neovim (PR #190)
- [x] Move from npm to pnpm before the next release, decided by the owner on 2026-12-29: the lockfile, the CI and release workflows (any new action pinned), the Tauri config, the dependency audit step, Dependabot and the docs that name npm commands (PR #224)
- [x] Pull from GitHub: fast-forward the checked-out branch from GitHub on a click, after showing the incoming commits, asked for and approved by the owner on 2026-12-29. Not tried yet in the desktop app
- [ ] HA1 Use Hermes Agent as the installed ACP agent for the C9 follow-up (`hermes acp`), decided by the owner on 2026-12-30, after owner work: installing Hermes Agent and giving it a model key
- [x] HA2 Detect Hermes projects (`.hermes.md`, `HERMES.md`) and warn that Hermes reads such a file instead of `AGENTS.md`, so the app's section there is not read, decided by the owner on 2026-12-30 (PR #227)
- [ ] HA3 Check that Hermes Agent can read the brief, checks and notes from the app's MCP server, and record what works, decided by the owner on 2026-12-30, after owner work: installing Hermes Agent and giving it a model key
- [ ] Guided start check: someone who has not coded before tries it (guided start spec 8), after owner work: finding that person
- [x] UX1 Review the flow of a project's page from setup to hand-off, and propose which Plan views to keep, group, merge or drop, asked for by the owner on 2026-12-30. A review and a proposal only: no change to the app (#233)
  - Done when: a written proposal covers every view and the path from the survey to Hand to agent, and the owner has decided on it
- [x] UX2 Regroup the project page as docs/specs/project-page-flow.md section 3 says: Work, Define and Check in place of Plan, Graph inside Board, Milestones with Priorities, Readiness under Define, each page under Define and Check marked required, recommended or optional as docs/specs/project-setup.md section 3 says, decided by the owner on 2026-12-30 (#239)
  - Done when: every view of today is reachable in the new groups, and the tab tests cover them
- [~] UX3 A "Next step" line on the project page: answer the questions, close the gaps, add items, hand to agent, each a button that goes there, decided by the owner on 2026-12-30 (#240)
  - Done when: the line names the first step that is still open and its button opens that view
- [ ] UX4 Hand to agent holds approval while a required need is missing, which the owner can set aside per project, decided by the owner on 2026-12-30
  - Done when: a queue cannot be approved with a required need missing unless the owner set the hold aside, with a test
- [x] DA1 Audit the data the app collects: what is stored, where, how it is collected, why, what leaves the computer and how it is deleted, checked against the code, asked for by the owner on 2026-12-30. A report only: no change to the app (#234)
  - Done when: a written report covers every store and outgoing connection with the code that makes it, and lists the gaps against what the README says
- [~] CH1 A chat window in the app where the owner asks about the project and gets proposals, such as items or survey answers, each previewed and applied only on a click. It works with the owner's AI tool (Claude Code by default, also Codex, Gemini, Copilot, Grok and others), sends project facts and no code or file contents, and has no spending limit, depends on Decide on CH1 (#235)
- [x] CH2 Put the chat where it is seen: a box at the top of each project page and at the top of Home, where one message covers every project the chat is turned on for, asked for by the owner on 2026-12-30 (#235)
  - Done when: the box is at the top of both pages, and a message from Home sends no project that is not turned on, with a test
- [x] CH3 Write the spec for a chat beside every tab that proposes changes and hand-offs (docs/specs/chat-panel.md), asked for by the owner on 2026-12-30. A spec only: no change to the app (#236)
  - Done when: the spec says what the chat is told, what it can propose, which rules change and the steps, and lists what the owner decides
- [x] CH4 The chat in a panel docked beside the project page and Home, with one conversation for each project, step 1 of docs/specs/chat-panel.md, approved by the owner on 2026-12-30 (#237)
  - Done when: a conversation is still there after changing tab and project, with a test
- [ ] GP1 Plan reading GitHub Projects for work shared by several people: each matching item shows its status and assignee from the repository's project, and where the two disagree. Read only; the roadmap stays the source and nothing is written to GitHub. A plan only, to settle how a card matches a row, the read permission needed and whether a board can stand in for a missing roadmap; building waits until a second person works on a project. Asked for by the owner on 2026-12-31
  - Done when: a written plan answers those three questions and the owner has decided on it

## On hold: decisions needed

- [x] Decide on GS7: whether the app may also create `DISCOVERY.md`, `docs/FLOWS.md` and `QUALITY.md`, decided by the owner on 2026-12-30: yes, after a preview. Changing an existing `DISCOVERY.md` is not part of it
- [x] Decide on CH1: decided by the owner on 2026-12-30: the chat answers and proposes and starts no agents; any of the owner's AI tools, Claude Code by default; project facts only; no spending limit. The rule change in `AGENTS.md` for this model call is not written or approved yet
- [x] Decide repository visibility and where the cost code lives: public, a private extension, or a private repository (design 9.1), decided by the owner on 2026-12-15: everything stays public; the app keeps its own records only on each computer, though figures a session writes into a ledger sit in that project's repository
- [x] Decide the audience: solo owner or programme lead, which sets whether a shared store is needed (design 9.2), decided by the owner on 2026-12-15: solo owner, with no shared store; figures are shared by the owner making an export
- [x] Decide dollars or tokens first in reports (design 9.3), decided by the owner on 2026-12-15: tokens and minutes first, dollars beside them as approximate
- [x] Decide whether any hard spending cap is in scope, which needs a supervised-session design (design 9.4), decided by the owner on 2026-12-15: out of scope; limits stay a request and soft alerts stay
- [x] Decide encryption at rest for cost data and who holds the key (design 9.5), decided by the owner on 2026-12-15: the app does not encrypt; it only reports token and cost figures and never writes them into a repository, and protecting the files it produces is up to the user
- [x] Push to third-party tools such as Jira, Linear or a finance system, only if wanted, as a separate consented feature (design 5.6), decided by the owner on 2026-12-15: not building it; the CSV and Markdown exports are the integration
- [x] Decide the spot check sampling rate (managed program spec 11), decided by the owner on 2026-12-23: 10%, adjustable per project
- [x] Decide whether an audit export may include private text (managed program spec 10), decided by the owner on 2026-12-22: only with the project's share switch
- [x] Decide the AGENTS.md write exception for editing tracker items and creating project files (managed program spec 11); approved by the owner on 2026-12-24, the wording is in guided start spec 9
- [x] Decide whether runner work pauses until MP1 to MP4 exist (managed program spec 11), closed by the owner on 2026-12-28: moot, MP1 to MP4 are built
- [x] Decide whether AO5 may add a second package, which keeps two copies of the app from running at once (always-on spec 5), decided by the owner on 2026-12-23: yes
- [x] Decide whether to build AO9 to AO14 (always-on spec 7), decided by the owner on 2026-12-23: yes, with MP4 before AO11 and AO12, then stop
- [x] Decide whether to build AO15 and AO16, the program lead (always-on spec 7). Decided by the owner on 2026-12-24: build both; a note only on the owner's click
- [x] Decide where risks are kept (managed program spec 11), decided by the owner on 2026-12-23: their own `RISKS.md`
- [x] Decide whether to build the guided start and onboarding, and which needs are required (guided start spec 9), decided by the owner on 2026-12-24: GS1 to GS3 first; all nine are required; missing needs hold back new items, and the owner can set that aside per project
- [x] Decide the first stage of the agent roles (agent roles spec 9), decided by the owner on 2026-12-24: AR1 to AR4, GitHub runs the builder's tests, no container and no command line for it
- [ ] Decide on AR5: whether to build it, once the first real run has been seen (agent roles spec 9)
- [ ] Decide on AR6: whether to build it, and whether the runner is switched on from the app or by hand (agent roles spec 9)
- [ ] Decide on AR7: whether to build it, and whether flows are saved in the app's data folder or in each repository (agent roles spec 9)
- [ ] Decide on AR8: whether to build it and the review loop, and whether findings go only to the app or also to the pull request (agent roles spec 9)
- [ ] Decide on AR12: whether to build it and the UX reviewer, and how that sees the app (agent roles spec 9)
- [ ] Decide on CP7: whether to build the hosted MCP server, and whether it lives in oratio-cloud or here (docs/specs/hosted-mcp.md section 12); recommendation: not yet, and in oratio-cloud when threads need an order across several repositories. Asked on 2026-12-28: not yet
- [ ] Decide on CP8: whether private repositories may be served at all, and how an owner signs in (docs/specs/hosted-mcp.md section 12); recommendation: only after CP7 has been used and a security review, with GitHub sign-in. Asked on 2026-12-28: not yet
- [x] Decide on CA6: whether the app may change goals, non-goals and item text, which widens the write exception in AGENTS.md, decided by the owner on 2026-12-27: yes, one change at a time with a preview; the wider write exception goes into AGENTS.md with the work
- [x] Decide on CA9: whether the MCP server may also save proposed decisions and risks, which widens its write exception in AGENTS.md, decided by the owner on 2026-12-28: yes, for a listed project, in the app's data folder, under a switch of its own that is off by default; the owner confirms each by copying its row into their own file, nothing new is written into a project, and a repository that is not public needs "share private items"
- [x] Decide on CA13: whether the app may fetch on a click, which it never does today, decided by the owner on 2026-12-27: yes, only on a click, changing no branch or file
