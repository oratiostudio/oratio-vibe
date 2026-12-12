# Contributing

Thanks for helping! A few ground rules keep the project safe: this app reads your repositories and can start other programs.

## Setup

See the README for prerequisites. Then:

```bash
npm install
npm run tauri dev          # run the desktop app
npm run build              # typecheck + production frontend build
npm test                   # UI tests + cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Pull requests

- Keep changes focused and describe the behaviour change, not just the diff.
- **The scanner is read-only.** `crates/project-core` may only run `git` and `gh` query commands and read files. Nothing in it
  writes to a repository.
- **The only side effects are the launchers** in `src-tauri/src/lib.rs` (open VS Code, open Terminal with `claude`, open a
  `https://github.com/` link). A launcher must validate its input, quote everything it passes to a shell, and have a test.
- The CLI and the MCP server are thin front ends over `crates/project-core`. MCP tools stay read-only.
- Tracker parsing is generic: no rules for one particular project's files. Add a test in `crates/project-core/src/parse.rs`.
- Don't commit real repository paths, dumps from `public/mock/`, tokens, or personal data.
- CI (build, tests, Clippy, CodeQL, audits) must pass. New or changed GitHub Actions must be pinned to a full
  commit SHA with the version in a trailing comment.
- At least one review is required before merging to `main`.

## Reporting security issues

Don't use public issues: see [SECURITY.md](SECURITY.md).

## Repository settings

`.github/rulesets/protect-main.json` is the branch ruleset for `main`: no deletion or force pushes, changes go
through a pull request with resolved review threads, and the CI checks must pass. GitHub applies rulesets to
private repositories only on a paid plan, so import it (Settings, Rules, Rulesets, New ruleset, Import a
ruleset) once the repository is public or on a plan that supports it. Repository admins can still merge through a
pull request. CodeQL and dependency review also start running once the repository is public.
