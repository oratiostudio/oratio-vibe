# Contributing

Thanks for helping! A few ground rules keep the project safe: this app reads your repositories and can start other programs.

## Setup

See the README for prerequisites. The repository uses [pnpm](https://pnpm.io/installation); `package.json` pins the version. Then:

```bash
pnpm install
pnpm run tauri dev         # run the desktop app
```

Before you finish a change, run the checks [AGENTS.md](AGENTS.md) lists (CI runs them too):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings   # read the whole output
cargo test --workspace --locked
pnpm install --frozen-lockfile   # only when node_modules is missing
pnpm run build                   # tsc + vite
pnpm run test:ui
```

Add or update a test for every behaviour you change.

## Pull requests

- Keep changes focused and describe the behaviour change, not just the diff.
- **The scanner is read-only.** `crates/project-core` may only run `git` and `gh` query commands and read files. Nothing in it
  writes to a repository. The documented exceptions are the click-gated writes in `starter.rs` and `adopter.rs` (see `AGENTS.md`) and `claude agents --json` in `crates/project-core/src/sessions.rs` (fixed arguments, a time limit,
  each session's folder, name, id, start time, state, what it waits for and process id, no transcript or output), which feeds the sessions on Home, project cards and Hand to agent;
  and `claude -p` in `crates/project-core/src/program_lead.rs`, once per click, only when the owner has turned the program lead on (see `AGENTS.md`).
  The files of a new project and changes to items, goals and what the product will not do are planned in `project-core` and written only by `src-tauri/src/project_files.rs`, on the owner's click (see `AGENTS.md`).
- **In the app, the only programs opened for you are the launchers** in `src-tauri/src/lib.rs` and `launch.rs` (open VS Code, start
  the chosen coding tool from a fixed list in a terminal, open the Claude Code desktop app, open a `https://github.com/` link). A launcher must validate its input, quote everything it passes to a shell, and have a test.
- The CLI and the MCP server are thin front ends over `crates/project-core`. MCP tools stay read-only, but for the four that save project drafts and proposed decisions and risks.
- **The lead runner** (`crates/project-runner`) is the one part that may write for an unattended agent, only in the files and
  ways [AGENTS.md](AGENTS.md) lists. A new kind of write needs the owner's approval of new wording there first, and a test.
  Keep it off by default, keep the merge call out, and keep the token away from agents. Tests use fake agents and a fake or
  local GitHub; say in the pull request what was not run against the real tool, and keep the README's "What works today"
  list and SECURITY.md true in the same pull request.
- Tracker parsing is generic: no rules for one particular project's files. Add a test in `crates/project-core/src/parse.rs`.
- **The rules live in [AGENTS.md](AGENTS.md)** (`CLAUDE.md` only points to it). Read it before a change: it holds the read-only rule, the
  launcher rule, action pinning and the tracker rule in one place. Specs are in `docs/specs/`; the org view, the manifest and the MCP
  conventions are in [docs/specs/org-view.md](docs/specs/org-view.md).
- **Shared agents and skills.** Git takes `.claude/agents/` and `.claude/skills/` and nothing else under `.claude/`. A file there is an
  instruction to every Claude Code session in this repository, so review it like code, and keep personal paths and secrets out of it.
  There are two agents: `rust-reviewer` reads a Rust change you give it, and `test-runner` runs the checks and reports failures.
  There is one skill: `/vibe-next` shows the next ready roadmap item and waits for your go-ahead.
- **Working from a Claude project.** [The setup guide](docs/claude-project-guide.md) has the cloud environment, the instructions to paste and
  how to send the first item.
- **Changing how trackers are parsed.** Keep the rule generic: a project describes its own files in its manifest (`.agentic/project.toml`),
  not in a rule that names one project's file. Put the change in `crates/project-core/src/parse.rs` and add a test there, in the style of
  the existing ones: the markdown that triggers it, and the items you expect (and, for a row that must stay out, that it does). If the
  change needs a new tracker kind or manifest key, it is a spec change first.
- **Anything that returns item text is covered by a private-vs-public test.** The MCP server, the command line and exports must withhold
  item text, headings, pull request titles and ledger item names for a repository that is private, internal or of unknown visibility, unless its
  per-repository share switch is on. A new tool, command or export field needs a test with one public and one private fixture repository
  (see `crates/project-cli/src/mcp.rs` and `crates/project-core/src/share.rs` for how the existing ones do it) that shows the private text is absent from
  the output and the public text is present. Counts, row ids, hashes, priority and `file:line` may go out.
- **MCP tools stay read-only.** The one exception, in `AGENTS.md`, is the four tools that save project drafts, or proposed decisions and risks, to the app's data folder. A new tool needs `readOnlyHint`, a `limit` if it lists, a `scannedAt` in its answer, and a line in the README's tool table. Cleanup writes are only in `src-tauri/src/cleanup.rs`.
- **Diagrams.** Anything that reaches Mermaid (repository names, link labels, item text) is escaped, with a test for a hostile value.
- Don't commit real repository paths, dumps from `public/mock/`, tokens, or personal data.
- CI (build, tests, Clippy, CodeQL, audits) must pass. New or changed GitHub Actions must be pinned to a full
  commit SHA with the version in a trailing comment.
- At least one review is required before merging to `main`.

## Release checklist

A release is a tag. The `Release` workflow builds the installers and the CLI archives, attests them, and attaches everything to a
**draft** release. Nothing is published until you publish it.

1. **Start from a clean, merged `main`.** `git checkout main && git pull`, and confirm CI is green on the latest commit.
2. **Re-verify that the app makes no network requests of its own** before any release that touches cost data (see
   [SECURITY.md](SECURITY.md)). Run the app with a network monitor or a firewall that logs outbound connections, use Hand to
   agent and Cost with cost tracking on, an export and a hand-off preview, and confirm the app's own process opens no connection: the
   only traffic should come from the `gh` command (with "GitHub PRs" on, also by itself every 1 to 30 minutes per project; with it off, never) and `claude agents --json`, which runs about every 15 seconds while the app is running. Include an idle hour with the window closed and the app kept running, and a few minutes paused, in which neither runs. A note of the program lead runs `claude -p` once, and only on a click: look at it apart. Note the result in
   the release notes.
3. **Bump the version in every place it is written**, in one commit named `Release vX.Y.Z`:
   - `package.json` and `package-lock.json` (both version fields at the top)
   - `src-tauri/tauri.conf.json`
   - `src-tauri/Cargo.toml`, `crates/project-core/Cargo.toml`, `crates/project-cli/Cargo.toml`, `crates/project-runner/Cargo.toml`, `crates/project-watch/Cargo.toml`, `crates/runner-link/Cargo.toml`
   - `Cargo.lock` (run `cargo check --workspace` so it follows)
   - the version mentioned in `docs/PROGRAMME_COST_DESIGN.md` and the README, if either names one

   Check with `grep -rn "0.1.2" --include=*.json --include=*.toml .` (using the old number) that nothing was missed.
4. **Run the full local gate:** `pnpm run build`, `pnpm test`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`.
5. **Merge that commit through a pull request**, then tag the merge commit: `git tag vX.Y.Z && git push origin vX.Y.Z`.
6. **Wait for the `Release` workflow** (desktop builds for macOS, Linux and Windows, then the four CLI archives) and open the
   draft release. Confirm every platform's installer and every CLI archive and its `.sha256` file are attached.
   The workflow does not build or attach `project-runner`; shipping it is an owner decision.
7. **Verify the attestations** on what was built, from a separate download folder:
   `gh attestation verify <file> --repo oratiostudio/oratio-vibe`, for at least one installer and one CLI archive.
8. **Review the draft.** Replace the generic body with what changed (written beforehand in `docs/releases/vX.Y.Z.md`), and call out anything that changes what leaves the machine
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
