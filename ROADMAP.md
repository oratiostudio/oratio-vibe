# Roadmap

The plan and the work around it for Project Explorer. Project Explorer reads this file, so keep every item of related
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

## Related work and follow-ups

- [x] Check the Run tab's starter prompt panel in the running desktop app and add Run screenshots to docs/screenshots (taken from the 0.1.2 build on main with a demo project, toolbar cropped out)
- [x] Verify the build-provenance attestations on the 0.1.2 release files (checked the macOS arm64 CLI archive, the universal .dmg and the Windows setup .exe on 2026-12-15; the other 12 files were not checked) (PR #19)
- [ ] Re-verify that the app makes no network requests of its own before each release that touches cost data (design 3)
- [x] Add a release checklist (version bump files, tag, review the draft, publish) to CONTRIBUTING.md (PR #18)
- [x] Add this file's own format notes to the README so other projects can adopt the same pattern (PR #18)

## On hold: decisions needed

- [x] Decide repository visibility and where the cost code lives: public, a private extension, or a private repository (design 9.1), decided by the owner on 2026-12-15: everything stays public, since the figures live only on each computer
- [x] Decide the audience: solo owner or programme lead, which sets whether a shared store is needed (design 9.2), decided by the owner on 2026-12-15: solo owner, with no shared store; figures are shared by the owner making an export
- [x] Decide dollars or tokens first in reports (design 9.3), decided by the owner on 2026-12-15: tokens and minutes first, dollars beside them as approximate
- [x] Decide whether any hard spending cap is in scope, which needs a supervised-session design (design 9.4), decided by the owner on 2026-12-15: out of scope; limits stay a request and soft alerts stay
- [x] Decide encryption at rest for cost data and who holds the key (design 9.5), decided by the owner on 2026-12-15: the app does not encrypt; it only reports token and cost figures and never writes them into a repository, and protecting the files it produces is up to the user
- [x] Push to third-party tools such as Jira, Linear or a finance system, only if wanted, as a separate consented feature (design 5.6), decided by the owner on 2026-12-15: not building it; the CSV and Markdown exports are the integration
