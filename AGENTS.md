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
- `npm ci` (when `node_modules` is missing), then `npm run build` (tsc and vite) and `npm run test:ui`

Add or update tests for every behaviour you change.

## Rules

- Mark roadmap items `- [ ]` not started, `- [~]` in progress, or `- [x]` done.
- Keep `crates/project-core` read-only: run only `git` and `gh` query commands and read files, never write to a repository. Cleanup writes live only in `src-tauri/src/cleanup.rs`, go through `worktree_core::actions`, and need the per-project switch, the scan allow-list and a test. Documented exceptions: the lead runner, only in `crates/project-runner/src/worktree.rs` and only when `runner.json` turns it on for a listed repository, may clone, fetch, add job worktrees, change their HEAD and put back a job branch it needs again, inside its own clones and worktrees under the app's data folder, never a checkout the owner works in; it removes worktrees and branches only through `worktree_core::actions` (and, by hand, only the temporary folder of a clone that failed in the same call), never forces, and every such path has a test; `claude agents --json` in `crates/project-core/src/sessions.rs`, with fixed arguments, a time limit and no output copied beyond session state; and the click-gated, guarded, tested file writes in `starter.rs` (`prompts/dev-lead.md`) and `adopter.rs` (append to `AGENTS.md`), which refuse symlinks and never rewrite existing bytes.
- Any new launcher must validate its input, quote everything passed to a shell, and include a test.
- Pin new or changed GitHub Actions to a full commit SHA, with the version in a trailing comment.
- Keep tracker parsing generic, and add a test in `crates/project-core/src/parse.rs` for parsing changes.

## Working rules

- Never push to `main`, never force-push, and never skip hooks or checks.
- Keep secrets out of files. Credentials, signing keys, releases and payments belong to the owner.
- Stay inside the scope of the item you are working on.
