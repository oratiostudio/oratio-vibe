# Spec: worktree insight and guarded cleanup from worktree-core

Status: shipped in phases 1 to 5 (section 9). It changed two promises made elsewhere, the README line that Oratio Vibe never
changes a repository and the "No cleanup" non-goal in `docs/RUNNER_DESIGN.md` section 2; both were updated with phase 4.

## 1. Goal

worktree-explorer stays a separate app. Oratio Vibe uses its library, `worktree-core`, to do two things it cannot do today:

1. **See every worktree** of a project with its health (SAFE, NEEDS COMMIT, NEEDS PUSH, NEEDS MERGE, ABANDONED, CONFLICTED),
   the reason, who owns it (agent, assisted, human) and whether a program is running in it right now, and link each one to
   the roadmap item, pull request and run ledger row it belongs to.
2. **Offer cleanup driven by intent.** worktree-explorer knows whether removing something is *safe*. Oratio Vibe knows
   *why the work existed* and whether it is finished (item done, ledger row merged, pull request merged). Together they give
   cleanup candidates that neither app can find alone, most of all squash-merged branches, which worktree-explorer cannot
   prove from git history.

Every safety check stays in `worktree-core`. Oratio Vibe decides only which candidates to *show*. Whether a removal is
allowed is decided by `worktree-core` at the moment it runs.

## 2. Non-goals

- **No second copy of git safety logic.** Oratio Vibe never runs `git worktree remove`, `git branch -d/-D` or
  `git worktree prune` itself. Every write is a call into `worktree_core::actions`.
- **No writes from `project-core`, the CLI or the MCP server.** They stay read-only. An agent connected over MCP can see
  cleanup candidates but cannot act on them. Cleanup exists only in the desktop app, behind a person's confirmation.
  (Since GS6 the MCP server can save drafts of new projects in the app's data folder, once the owner allows it, and still writes to no repository: [guided-start](guided-start.md) section 7.)
- **No way around a refusal.** Oratio Vibe adds no force flag or "trust me" parameter, and does not pass its own
  evidence into a write call (section 6 explains how squash-merge proof works instead).
- **No remote changes.** No remote branch deletion, no `git fetch` started by Oratio Vibe for cleanup, no closing of
  pull requests or issues.
- **No VS Code extension or Claude pane for Oratio Vibe** in this spec. worktree-explorer already has both
  (`integrations/vscode`, `integrations/claude-mod`), and they get the squash-merge improvement through `worktree-core`
  (phase 5). The existing *Open in VS Code* and *Open in Claude* buttons gain worktree targets (section 5.3) and nothing else.
- Not a replacement for worktree-explorer. Its Topology and History diagrams, remote-only branches, stashes and repo list
  stay there. Oratio Vibe links to it for those.

## 3. What exists today

| Needed | Oratio Vibe today | worktree-core today |
|---|---|---|
| Worktree list | `git worktree list --porcelain` → a count (`Project.worktrees: u32`) and `Branch.worktree` path | `Snapshot.worktrees: Vec<Worktree>` with status, reasons, dirty, ahead/behind, ignored files, owner |
| Branch state | own classification: default, merged, active ≤14 d, idle ≤60 d, stale | merged, ahead, diverged, gone, abandoned, with action, rationale, proof and `deletable` |
| Live processes | none | `proc::active(paths)` via `lsof`/`ps` (macOS, Linux; not Windows) |
| Pull requests | `gh` open PRs (`Project.prs`), ledger PR states via `gh pr view` | none (no network beyond a requested `fetch`) |
| Intent | items, PR references, claims (`queue::claim`), run ledger | none |
| Guarded writes | none, by design | `remove_worktree`, `delete_branch`, `delete_gone_branch`, `prune_worktrees`, each re-verified at run time with an undo command |

`worktree-core` depends only on `serde` and `serde_json`, so adding it costs Oratio Vibe no new third-party crates.
It is pinned at tag `v0.3.1` in `oratiostudio/worktree-explorer`.

## 4. Dependency

`crates/project-core/Cargo.toml`:

```toml
worktree-core = { git = "https://github.com/oratiostudio/worktree-explorer", tag = "v0.3.1", features = ["pr-merge-check"] }
```

- Pinned to a tag, never a branch. `v0.2.0` adds a `compare` module (cross-worktree file compare) that this spec does not use: it
  only adds to the public API, leaves `git`, `proc` and `actions` unchanged, and adds no dependencies, so the pin is safe but the
  module stays unused unless a later spec needs it. `v0.3.0` adds the PR-merge check and `delete_branch_merged_by_pr` behind
  the `pr-merge-check` feature, which is off by default and has been enabled here since phase 5.
  Moving to a newer tag is a reviewed pull request, as with any dependency.
- `Cargo.lock` records the exact commit. Dependency review and `cargo audit` cover it like any other crate.
- From then on, `worktree-core`'s public API (`git::snapshot`, `git::discover`, `proc::*`, `actions::*` and their types) is
  a contract between two repos. worktree-explorer documents that in its README and bumps the tag's minor version for
  breaking changes.
- **Separate model types.** Oratio Vibe maps `worktree_core::git::Worktree` into its own `WorktreeInfo` in `model.rs`
  and does not send core types to the frontend. A change to the core then breaks one mapping function in Rust, not the
  TypeScript types.

## 5. Reading: worktree insight (read-only)

### 5.1 Model

New in `model.rs`, filled by a new `project-core::worktrees` module:

```rust
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    pub is_main: bool,
    /// SAFE | NEEDS COMMIT | NEEDS PUSH | NEEDS MERGE | ABANDONED | CONFLICTED, from worktree-core
    pub status: String,
    pub reasons: Vec<String>,
    pub owner: String,            // agent | assisted | human | unknown
    pub dirty: u32,               // staged + modified + untracked + conflicted
    pub ahead: u32,
    pub behind: u32,
    pub last_commit_ts: i64,
    pub ignored_files: Vec<String>,
    /// Programs with this worktree as their working directory, when process checks ran.
    pub live: Option<Vec<String>>,
    /// Links back to intent, filled from the scan (5.2).
    pub pr: Option<u32>,
    pub pr_state: Option<String>, // open | draft | merged | closed
    pub items: Vec<String>,       // item ids
    pub ledger_row: Option<String>,
}
```

`Project` gains `worktree_detail: Vec<WorktreeInfo>` (`#[serde(default)]`). The existing `worktrees: u32` count stays, so
older exports and the MCP output do not change shape.

### 5.2 Linking to intent

For each non-main worktree, in this order:

1. **Branch → pull request**: `Pr.branch == worktree.branch` (open PRs from the scan). For a branch with no open PR, the PR
   it was merged through, if `gh` lookups are on (section 6.1).
2. **Pull request → items**: items whose PR references include that number (already parsed).
3. **Pull request → ledger row**: `LedgerRow.pr` in the newest run ledger.
4. **Branch name → items**: only for agent-named branches (`claude/…`, `codex/…`), the same rule `queue::claim` uses today.

A worktree that links to nothing is shown as **unlinked**, not guessed at.

### 5.3 Cost of a scan

`worktree_core::git::snapshot` runs more git commands than Oratio Vibe's own scan, and `proc::active` calls `lsof`.

- **Home scan:** unchanged. No `worktree-core` calls.
- **Opening a project:** one `snapshot` for that project, in the background, cached until the next refresh.
- **Live processes:** only on the Worktrees view and right before a cleanup confirmation. Off on Windows, where the core has
  no detector. The view then says "live check unavailable" instead of showing nobody.
- Home's "Loose ends" card filter (first named "Needs a look") gains "has worktrees to clean up" once a project has been opened in this session;
  it never starts a snapshot by itself.

### 5.4 UI

- **Worktrees view** (a new tab beside Branches & PRs): one row per worktree with status glyph and word, owner, live
  programs, dirty/ahead counts, linked item and PR, and age. Clicking a row opens Detail with the reasons and
  *Open in VS Code* / *Open in Claude* pointed at **that worktree's folder**, not the main checkout.
- **Board and Detail:** a Now item that links to a worktree shows "in worktree `<name>`, agent live" or "in worktree
  `<name>`, idle 9 days, 3 uncommitted".
- **Run queue:** a claim from an agent-named branch whose worktree is ABANDONED, or whose branch has had no commit for 14 days
  and no live program, is shown as **stale claim** with the reason, and the item can be ticked into the queue again. It is
  still never ticked by default.

### 5.5 MCP and CLI

`project-cli scan --json` and the MCP snapshot include `worktreeDetail` and the cleanup *candidates* (section 6.2), marked
read-only. There is no MCP or CLI tool for it.

## 6. Cleanup candidates

### 6.1 The squash-merge gap

worktree-explorer cannot prove a squash-merged branch is merged: the default branch holds one new commit, not the branch's
commits. Today such a branch is *Review*, or *Clean up locally…* behind a warning when its remote branch is gone.

Oratio Vibe can see the evidence that settles it: a pull request whose head branch is this branch, whose state is
MERGED, and whose `headRefOid` equals the local branch tip. If the tip moved after the merge, the extra commits are not in
the default branch and the branch is not a candidate.

That evidence must not be passed *into* a write call, because then a caller could fake it. Section 7 (phase 5) adds the
check to `worktree-core` itself. Until that ships, Oratio Vibe shows squash-merged branches as **Merged by PR #n
(verify)** and offers worktree-explorer's existing *Clean up locally…* path with the PR as the evidence on screen.

### 6.2 Rules

A candidate is shown only when `worktree-core` already calls it removable **and** Oratio Vibe has a reason from
intent. It is never shown because of intent alone.

| Candidate | worktree-core must say | Oratio Vibe adds |
|---|---|---|
| Remove worktree | status SAFE, no live program, no ignored files that removal would delete | its PR is merged, or its ledger row is merged, or its items are all done |
| Delete branch | `deletable` (merged or patch-equivalent) and not checked out | same as above, shown as the reason |
| Delete squash-merged branch | (phase 5) the new PR-merge check passes | the PR and the items it closed |
| Prune | entries missing or prunable | nothing; listed as housekeeping |

Shown but never offered: NEEDS COMMIT, NEEDS PUSH, NEEDS MERGE and CONFLICTED worktrees, worktrees with a live program, and
anything linked to an open or draft PR. Each is listed with the reason, so the owner knows what to finish first.

## 7. Writing: guarded cleanup (desktop app only)

- **Off by default, on per project**, stored in the same per-project settings file as Run and cost exposure. A missing or
  unreadable setting means off.
- **Tauri commands only.** New commands in `src-tauri/src/lib.rs` call `worktree_core::actions::{remove_worktree,
  delete_branch, delete_gone_branch, prune_worktrees}` and return the `ActionResult` unchanged. `project-core` gets no
  write function.
- **Allow-list.** A command refuses a `repo` that is not a project from the current scan, and a `path` or branch that is
  not in that project's latest snapshot.
- **Confirmation.** One dialog per batch lists each action, the exact git command, and the undo command
  `worktree-core` will return. Nothing runs until the owner confirms. Results, including refusals word for word, and the
  undo commands are shown afterwards and copied into the run ledger view when the item has a row.
- **Process check.** `remove_worktree` is called with `ack_no_process_check: false`. Where live checks are unavailable
  (Windows), the dialog has a separate tick box with the same wording as worktree-explorer. That is the only place the
  acknowledgement can come from.
- **`delete_gone_branch`** is offered only with its tick box and warning, as in worktree-explorer, until phase 5 makes most
  of those cases provable.
- `capabilities/default.json` gains nothing: these are app commands, not plugin permissions.

## 8. Threat model additions

Branch names, PR titles, item text and ledger notes are attacker-controlled text.

| Threat | Mitigation |
|---|---|
| Item or PR text persuades an agent (over MCP) to delete work | MCP and CLI have no tool that writes to a repository |
| A crafted ledger row or item marks unfinished work as done, so a branch looks like a candidate | intent only *adds* a reason; `worktree-core` still has to call it removable, and re-checks at run time |
| A forged "merged" PR on a remote the repo's config points at | the PR-merge check (phase 5) requires the PR's head commit to equal the local tip, so it can only vouch for commits that GitHub reports merged on that same remote, the one the owner pushes to |
| Hostile repo config runs code during a snapshot | handled by `worktree-core`'s hardened git environment, which Oratio Vibe now inherits |
| Two apps act on the same repo at once | every write re-reads and re-proves in `worktree-core`; the second caller gets "moved since it was checked" |

## 9. Phasing

- [x] Phase 1, dependency and model: add `worktree-core` at `v0.2.0`, add `WorktreeInfo` and the mapping, with tests on a
  throwaway repo (SAFE, dirty, unpushed, abandoned, missing folder). No UI. (PR #26)
- [x] Phase 2, Worktrees view and Detail: the tab, the per-worktree VS Code and Claude targets, and the Board line for linked
  Now items. Live checks on view only. (PR #27)
- [x] Phase 3, stale claims: queue rule change in `project-core::queue` with tests; Run tab shows stale claims and lets them be
  ticked. (PR #28)
- [x] Phase 4, candidates and guarded cleanup: candidate rules (section 6.2) in `project-core`, read-only, with tests; Tauri
  commands, per-project switch and confirmation dialog; README, RUNNER_DESIGN and SECURITY updated for the new promise
  ("read-only by default; cleanup is opt-in, desktop-only, and goes through worktree-core's checks"). (PR #29)
- [x] Phase 5, squash-merge proof upstream: a worktree-explorer pull request adding a PR-merge check to `worktree-core` and a
  `delete_branch_merged_by_pr` action that runs it again at execution time; then a tag bump here. worktree-explorer's GUI, VS
  Code extension and Claude pane get it too. (PR #34)

Phases 1 to 3 change nothing on disk and can ship without the promise change. Phase 4 is the decision point.

## 10. Status

- Phases 1 to 5 are built. Phase 4 writes only through `src-tauri/src/cleanup.rs`. Differences from section 7 as built: cleanup results are shown in the app and not
  copied into the run ledger view (decision below); undo commands are appended to `cleanup-undo.log` in the app's data folder.
- Phase 5 as built: `worktree-core` v0.3.0 was pinned (now v0.3.1) with its `pr-merge-check` feature on in `project-core` (which asks GitHub, read-only, to
  decide what to show) and `src-tauri` (which calls `delete_branch_merged_by_pr`). The "Merged by PR #n (verify)" line was never needed:
  a proved branch becomes a normal candidate (`deleteMergedByPr`) with no warning tick box, and an unproved one is simply not offered.
  The pull request is itself the reason to show it, so an item or ledger row is not required for this kind. It replaces the "remote branch
  is gone" warning candidate for the same branch. At most 15 branches are checked per refresh; the rest are listed as not checked.

## 11. Decisions

Answered by the owner on 2026-12-15.

- **PR-merge check (phase 5):** an opt-in feature of `worktree-core`, off by default, enabled by an explicit per-call flag, so the crate makes no network call unless asked.
- **Cleanup results:** shown in the app only, never written to the run ledger.
- **Undo commands:** kept in the app's data folder after a removal, outside the project, so a removal can still be undone after the app closes.
- **Stale claim threshold:** 14 days, fixed.
- **Write allow-list:** Oratio Vibe's own scan. A repo it did not find is never written to, whatever worktree-explorer's list says.
