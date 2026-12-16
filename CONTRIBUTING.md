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
  writes to a repository. The one exception is `claude agents --json` in `crates/project-core/src/sessions.rs` (fixed arguments, a time limit,
  session state and process ids only, no transcript or output), which feeds the Sessions list on the Run tab.
- **The only side effects are the launchers** in `src-tauri/src/lib.rs` (open VS Code, open Terminal with `claude`, open a
  `https://github.com/` link). A launcher must validate its input, quote everything it passes to a shell, and have a test.
- The CLI and the MCP server are thin front ends over `crates/project-core`. MCP tools stay read-only.
- Tracker parsing is generic: no rules for one particular project's files. Add a test in `crates/project-core/src/parse.rs`.
- Don't commit real repository paths, dumps from `public/mock/`, tokens, or personal data.
- CI (build, tests, Clippy, CodeQL, audits) must pass. New or changed GitHub Actions must be pinned to a full
  commit SHA with the version in a trailing comment.
- At least one review is required before merging to `main`.

## Release checklist

A release is a tag. The `Release` workflow builds the installers and the CLI archives, attests them, and attaches everything to a
**draft** release. Nothing is published until you publish it.

1. **Start from a clean, merged `main`.** `git checkout main && git pull`, and confirm CI is green on the latest commit.
2. **Re-verify that the app makes no network requests of its own** before any release that touches cost data (see
   [SECURITY.md](SECURITY.md)). Run the app with a network monitor or a firewall that logs outbound connections, use the Run
   tab with cost tracking on, an export and a hand-off preview, and confirm the app's own process opens no connection: the
   only traffic should come from the `gh` command and, while the Run tab is open, `claude agents --json`. Note the result in
   the release notes.
3. **Bump the version in every place it is written**, in one commit named `Release vX.Y.Z`:
   - `package.json` and `package-lock.json` (both version fields at the top)
   - `src-tauri/tauri.conf.json`
   - `src-tauri/Cargo.toml`, `crates/project-core/Cargo.toml`, `crates/project-cli/Cargo.toml`
   - `Cargo.lock` (run `cargo check --workspace` so it follows)
   - the version mentioned in `docs/PROGRAMME_COST_DESIGN.md` and the README, if either names one

   Check with `grep -rn "0.1.2" --include=*.json --include=*.toml .` (using the old number) that nothing was missed.
4. **Run the full local gate:** `npm run build`, `npm test`, `cargo clippy --workspace --all-targets -- -D warnings`.
5. **Merge that commit through a pull request**, then tag the merge commit: `git tag vX.Y.Z && git push origin vX.Y.Z`.
6. **Wait for the `Release` workflow** (desktop builds for macOS, Linux and Windows, then the four CLI archives) and open the
   draft release. Confirm every platform's installer and every CLI archive and its `.sha256` file are attached.
7. **Verify the attestations** on what was built, from a separate download folder:
   `gh attestation verify <file> --repo oratiostudio/project-explorer`, for at least one installer and one CLI archive.
8. **Review the draft.** Replace the generic body with what changed, and call out anything that changes what leaves the machine
   (new exposure paths, changed defaults). Check the unsigned-build note is still there.
9. **Publish the release**, then tick the matching rows in `ROADMAP.md`.

## Reporting security issues

Don't use public issues: see [SECURITY.md](SECURITY.md).

## Repository settings

`.github/rulesets/protect-main.json` is the branch ruleset for `main`: no deletion or force pushes, changes go
through a pull request with resolved review threads, and the CI checks must pass. GitHub applies rulesets to
private repositories only on a paid plan, so import it (Settings, Rules, Rulesets, New ruleset, Import a
ruleset) once the repository is public or on a plan that supports it. Repository admins can still merge through a
pull request. CodeQL and dependency review also start running once the repository is public.
