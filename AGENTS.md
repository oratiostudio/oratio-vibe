# Agent instructions

Project rules for any coding agent working in this repository. This file is the single home of the rules; `CLAUDE.md` points here.

## Where things live

- `ROADMAP.md`: the item list.
- `docs/specs/`: specs, for example `docs/specs/org-view.md` and `docs/specs/worktree-integration.md`.
- `prompts/dev-lead.md`: the dev-lead prompt that drives roadmap work.
- `CONTRIBUTING.md`: setup, release and review notes.

## Build and test

Run these before you finish a change:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings` (read the whole output)
- `cargo test --workspace --locked`
- `pnpm install --frozen-lockfile` (when `node_modules` is missing), then `pnpm run build` (tsc and vite) and `pnpm run test:ui`

Add or update tests for every behaviour you change.

## Rules

- Mark roadmap items `- [ ]` not started, `- [~]` in progress, or `- [x]` done.
- Keep `crates/project-core` read-only: run only `git` and `gh` query commands and read files, never write to a repository. Cleanup writes live only in `src-tauri/src/cleanup.rs`, go through `worktree_core::actions`, and need the per-project switch, the scan allow-list and a test. Documented exceptions: the lead runner, only when `runner.json` turns it on for a listed repository: in `crates/project-runner/src/worktree.rs` it may clone, fetch and list the remote (signed in with the runner's stored token), add job worktrees with their `queue/` branches, change their HEAD and put back a job branch it needs again, inside its own clones and worktrees under the app's data folder, never a checkout the owner works in; it removes worktrees and branches only through `worktree_core::actions` (and, by hand, only the temporary folder of a clone that failed in the same call); there it may also commit what an agent left uncommitted in a job worktree and push that job's `queue/` branch to that repository on GitHub, never another branch and never one that changes `.github/workflows/` or `.github/actions/`; from `crates/project-runner/src/merge_loop.rs` it may run an agent through `crates/project-runner/src/adapter` in that job's worktree, which may edit files there, run `git status`, `diff`, `log`, `add` and `commit` and the commands the owner allowed, and is given no token of the runner's and is not allowed to push; in `crates/project-runner/src/publish.rs` it may open a pull request for that branch against the default branch with the runner's stored token (`POST repos/{repo}/pulls`); and, only for a repository `runner.json` names under `auto_merge`, it may turn on GitHub's own auto-merge for that pull request (the GraphQL mutation `enablePullRequestAutoMerge`, tied to the head commit the runner pushed) after `crates/project-runner/src/auto_merge.rs` confirms the branch protection, code-owner review, an independent review check and the changed files; for a listed repository it may turn off auto-merge (`disablePullRequestAutoMerge`) on a pull request it has itself asked auto-merge for; it never merges, comments or labels; it never forces, and every such path has a test; `claude agents --json` in `crates/project-core/src/sessions.rs`, with fixed arguments, a time limit and no output copied beyond session state; the program lead, only when the owner has turned it on and only on the owner's click: `crates/project-core/src/program_lead.rs` may run `claude -p` once per click, with fixed arguments, no tools, no MCP servers, no saved session, one of three listed models, a time limit and a limit of $0.25, in an empty folder in the app's data folder. It is given only the facts of Home's briefing, on standard input, for projects the owner turned on one by one, and never code, file contents, costs or prompts. At most 5 runs a day, failed ones included. Its answer is shown as plain text and never starts, approves, changes or decides anything; and the click-gated, guarded, tested file writes in `starter.rs` (`prompts/dev-lead.md`) and `adopter.rs` (append to `AGENTS.md`), which refuse symlinks and never rewrite existing bytes; and on the owner's click, `src-tauri/src/project_files.rs` may (a) create the project files listed in `docs/specs/guided-start.md` section 5 in a folder the owner chose, never over an existing file, and (b) only for a project whose "Edit items" switch is on, change one row, its text and its "Done when" check included, or add rows in one tracker file, change the text or the success check of one goal in one goals file, or change the section of one design document that says what the product will not do; each write shows a preview first, refuses symlinks and paths outside the project, refuses a file that changed since it was read, leaves every other byte as it was, is noted in the permanent record and has a test; it never commits or pushes. The MCP server may write project drafts and, for a listed project, proposed decisions and risks and suggested survey answers, and nothing else, to the app's data folder, each only while the owner's switch for it is on. A proposal or suggestion counts as nothing until the owner confirms it in the app. On the owner's click only, `src-tauri/src/fetch.rs` may fetch the branches of a scanned project's `origin` on github.com into that repository, writing only objects and `refs/remotes/origin/` with their reflog, never a local branch, tag, working file, index or configuration. On the owner's click only, and after showing the incoming commits, `src-tauri/src/update.rs` may fast-forward the branch checked out in a scanned project's folder to its `origin` branch as last fetched, which writes that branch, its reflog, the index and the working files: never a merge commit, rebase, stash, reset or force, never another branch; it refuses uncommitted changes, a branch with its own commits, a detached HEAD, a running coding agent it can find, git hooks or filters that the configuration or the incoming files name, and overwriting a file git does not track; each refusal has a test.
- Any new launcher must validate its input, quote everything passed to a shell, and include a test.
- Pin new or changed GitHub Actions to a full commit SHA, with the version in a trailing comment.
- Keep tracker parsing generic, and add a test in `crates/project-core/src/parse.rs` for parsing changes.

## Working rules

- Never push to `main`, never force-push, and never skip hooks or checks.
- Keep secrets out of files. Credentials, signing keys, releases and payments belong to the owner.
- Stay inside the scope of the item you are working on.
