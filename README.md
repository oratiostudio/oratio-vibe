# Project Explorer

A read-only desktop app (Tauri 2 · Rust · React · Mermaid) that gives one visual snapshot of the work
across all your projects: roadmap, what is in flight, what is blocked, the backlog, and the branches and
pull requests behind it. Built to be digested at a glance: no walls of text, every number has a glyph and a
word (never colour alone), and detail only opens when you click.

It is a sibling of worktree-explorer, which prunes and cleans up. This one never changes a repository.

## Screenshots

Taken against a small throwaway demo set (five made-up projects: an agentic API with open pull requests, a mobile app,
a docs repo with only a `TODO.md`, a CLI with a status-table plan, and a plain repo with no roadmap), so every state is on
screen at once. Light and dark both come from GitHub's Primer tokens.

**Overview**: one card per project with its progress ring and Now / Next / Blocked / Done counts, and everything in flight
across projects at the top.

![Overview, light](docs/screenshots/overview.png)
![Overview, dark](docs/screenshots/overview-dark.png)

**Board**: the same project as four lanes. Clicking a card opens its details, with the file and line it came from and the
Open in VS Code and Open in Claude buttons.

![Board](docs/screenshots/board.png)

**Flow**: the project as a Mermaid diagram (lanes, items, the pull requests they cite). Every box is clickable and opens the
same details panel.

![Flow, dark](docs/screenshots/flow-dark.png)

## Features

- **Scans a folder** (depth 3) for every directory with `.git` or `.github`. A linked worktree resolves to its
  main repository.
- **Detects agentic projects** from `CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, `.claude/`, `.cursor/`,
  `.cursorrules`, Copilot instructions, `.mcp.json`, agent `Co-Authored-By` trailers in the last 100 commits,
  and agent-named branches (`claude/…`, `codex/…`). The badge's tooltip lists exactly why.
- **Reads trackers generically** (no project-specific rules). In files named like `ROADMAP`, `BACKLOG`, `TODO`,
  `TASKS`, `PLAN`, `STATE`, `IN_FLIGHT`, `PROGRESS`, `CHECKLIST` it extracts:
  - checkboxes: `[x]` done, `[~]` partly, `[ ]` not started, `[-]` withdrawn (skipped);
  - table rows that have a `Status` column (blank status means not started);
  - bare bullets, only where the file or a short heading gives them a meaning (`Backlog`, `In progress`,
    `Blocked`, `Done`); long prose bullets and prose headings are ignored.
  - Anything it cannot place is skipped, never guessed. `archive/`, `node_modules/`, `target/` etc. are skipped.
- **Code TODOs**: `TODO` / `FIXME` / `HACK` comments from `git grep`. Listed apart, not in the progress ring.
- **Git**: current branch, uncommitted files, worktrees, and every branch's state against the default branch
  (merged, active ≤14 days, idle ≤60, stale), plus open pull requests through `gh` (read-only, 12 s timeout,
  can be switched off in the header).
- A roadmap item that cites an open PR ("PR 265", "#12") is promoted from Next to Now.

## The views

| View | Shows |
|---|---|
| Home | Snapshot numbers, "In flight right now", then one card per project: progress ring, Now / Next / Blocked / Done, branch, uncommitted files, last commit. Filter: All / Agentic / Needs a look / Has a roadmap. |
| Board | Four lanes: ▶ Now, ○ Next, ■ Blocked, ✓ Done (collapsed). Click a card for its details. |
| Flow | A Mermaid diagram: project → lanes → items, items → the PRs they cite, project → branches → PRs. **Every box is clickable** (or Tab + Enter) and opens its details in the side panel. |
| Branches & PRs, Code TODOs | Plain lists. |

Progress = (done + ½ × partly) ÷ all tracked items.

## Safety model

Reading is the only default. The scanner runs `git` query commands with `GIT_OPTIONAL_LOCKS=0` and `gh pr list`.
Nothing writes to a repository. The only side effects are the three launchers, each started by an explicit click:
open an editor, open a terminal with `claude`, open a `https://github.com/` link.

## Install

Download the installer for your OS from the [Releases](../../releases) page (macOS `.dmg`, Windows `.msi`/`.exe`,
Linux `.deb` / `.rpm` / `.AppImage`), or build it yourself below.

The command-line tool and MCP server ship separately as `project-explorer-cli-<version>-<platform>` archives
(macOS arm64/x86_64, Linux x86_64, Windows x86_64) with `.sha256` checksums. Unzip it, put the `project-cli` binary on
your `PATH`, and see [Command line](#command-line) and [Use it from an AI app](#use-it-from-an-ai-app-mcp).

> **Builds are not code-signed yet.** On macOS, if the app is blocked the first time, open System Settings → Privacy &
> Security and choose *Open Anyway* (or run `xattr -dr com.apple.quarantine "/Applications/Project Explorer.app"`). On
> Windows, SmartScreen shows "unknown publisher" → *More info* → *Run anyway*. Linux shows no warning.

### Verify a download

Unsigned does not have to mean unverifiable. Every release file has a GitHub **build-provenance attestation**: a signed
record that this exact file was built from this repository by its release workflow. With the
[GitHub CLI](https://cli.github.com):

```bash
gh attestation verify <downloaded-file> --repo oratiostudio/project-explorer
```

It checks the file's hash against the attestation and fails if the file was changed or came from anywhere else. The CLI
archives also have `.sha256` files: `shasum -a 256 -c <archive>.sha256` (macOS/Linux) or `Get-FileHash` (Windows). A checksum
only catches a corrupted download. The attestation is the check that ties a file to this project's build.

**Runtime requirements:** `git` on your `PATH`. `gh` (signed in) is optional and only used for open pull requests.
Open in VS Code needs the `code` command; Open in Claude needs `claude` and, for the one-click launch, macOS Terminal.

## Build from source

Prerequisites: Node 20+, a stable Rust toolchain and the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev             # desktop app
npm run tauri:build           # installers
npm run mock && npm run dev   # browser-only UI against a JSON dump (launchers are disabled there)
npm test                      # vitest + cargo test --workspace
```

## Project layout

```
crates/project-core   scanner: discovery, agent detection, tracker parsing, git/gh queries (no I/O beyond reads)
crates/project-cli    `scan` and `mcp` commands
src-tauri             Tauri shell: scan commands plus the VS Code / Claude / URL launchers
src/                  React UI (Home, Board, Flow, Detail)
```

`project-core` shells out to `git` and `gh` the same way worktree-explorer's core does. The shared pieces
(folder walking, worktree discovery) are copied in spirit, not yet extracted into a common crate.

## Command line

```bash
project-cli scan ~/GitHub            # table
project-cli scan ~/GitHub --json     # everything
project-cli mcp ~/GitHub             # MCP server on stdio
```

Root defaults to `$PROJECT_EXPLORER_ROOT`, then `~/GitHub`, then `$HOME`.

## Use it from an AI app (MCP)

The same snapshot as a read-only MCP server, so an agent can ask what is in flight:

```bash
cargo build --release -p project-cli
claude mcp add project-explorer -- "$PWD/target/release/project-cli" mcp ~/GitHub
```

Tools: `list_projects`, `get_project`, `whats_in_flight`, `search_items`. Results are cached for 60 s.

Tools: `list_projects`, `get_project`, `whats_in_flight`, `search_items`. Results are cached for 60 s. Add `--no-gh` to skip pull-request lookups. The server is read-only and has no write tools.

## Integrations

**Open in VS Code.** From any item (jumps to `file:line`), branch or project. Uses the `code` command, found on
`PATH` or in the usual install folders; falls back to `open -b com.microsoft.VSCode` on macOS (no line number).

**Open in Claude.** From any item, branch or project. On macOS it opens Terminal in the project folder and runs
`claude '<prompt>'` with a ready-made prompt (the item, where it is, "check for in-flight claims first, then plan
before changing anything"). Elsewhere it copies the command. "Copy prompt" always works. The launchers only
accept a folder that has `.git` or `.github`, shell-quote everything, and never let a prompt start with `-`.

## Platform support

| | macOS | Linux | Windows |
|-|-------|-------|---------|
| Scanning, board, flow, MCP, CLI | ✅ | ✅ | ✅ (best effort) |
| Open in VS Code | ✅ | ✅ (needs `code` on PATH) | ✅ (needs `code` on PATH) |
| Open in Claude (one click) | ✅ opens Terminal | copies the command | copies the command |

CI builds and tests on all three; macOS has had the most hands-on use.

## Quality and security

CI runs on every push and pull request: typecheck, build, Rust tests and Clippy on Ubuntu, macOS and Windows,
`npm audit` and `cargo audit`, **CodeQL** (JavaScript/TypeScript, Rust, GitHub Actions) and dependency review.
See [SECURITY.md](SECURITY.md) to report a vulnerability and [CONTRIBUTING.md](CONTRIBUTING.md) to contribute.

## License

[MIT](LICENSE)

## Notes

- Progress = (done + ½ × partly) ÷ all tracked items. Code TODOs are listed apart and not counted.
- Tracker parsing is generic. Anything it cannot place is skipped, never guessed.
- A folder with only `.github` (no `.git`) is still listed, as a project with no git history.
