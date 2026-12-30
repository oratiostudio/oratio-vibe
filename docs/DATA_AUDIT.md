# Data audit

What Oratio Vibe (app, `project-cli`, MCP server, watcher, `project-runner`) stores, what leaves the computer, and where the
documents differ from the code. Read from the code at commit `99f1868`. A report only: nothing was changed or run.

## Summary

- No HTTP client, updater plugin, account or telemetry code was found in the workspace's own manifests and source. The network is
  reached by starting `git`, `gh`, an AI tool or a browser.
- "GitHub PRs" is **on** at first start, and `~/GitHub` is read at once (`src/lib/watch.ts:104-107`, `src/lib/useProjects.ts:65-72`).
- Nothing the app stores is encrypted by the app. The runner's GitHub token is in the OS keychain.
- Much of what is stored can only be deleted by hand, and there is no "delete all app data".
- Most important gaps: G1 (cost figures survive "Delete every cost record") and G2 (a local build can bundle your project scan).

## 1. Stores

`D` is the app data folder: macOS `~/Library/Application Support/dev.project-explorer.app`, Linux
`$XDG_DATA_HOME/dev.project-explorer.app` (default `~/.local/share/...`), Windows `%APPDATA%\dev.project-explorer.app`
(`crates/project-core/src/exposure.rs:14-40`).

**Mode:** `0600` = the code sets owner-only on Unix. `default` = the code sets no mode, so the user's umask decides (often
readable by others, if the folders above allow it). On Windows no code here sets an access list on data files. `D` itself gets
`0700` only when the code that creates it asks for it (`record.rs:376-386`); other writers use plain `create_dir_all`.
All files are plain text unless said.

Short paths below: `core` = `crates/project-core/src`, `runner` = `crates/project-runner/src`, `app` = `src-tauri/src`.

### 1.1 App data folder, written by the app, command line or MCP server

| Store (under `D`) | What is in it, and why | Written by | Cap / kept | Mode | Delete |
|---|---|---|---|---|---|
| `settings.json` | Scanned folder, "GitHub PRs" switch | `core/settings.rs:64` | one record | 0600 | By hand |
| `staying.json` | Keep running, paused | `core/staying.rs:56` | one record | 0600 | By hand |
| `record/<project>-<hash>.jsonl` + `.lock` | Permanent record: landed changes with titles, commit ids, checks, reviews, agent signs, model names; approvals; session starts (tool, branch, commit, item ids, prompt hashes, session id); survey answers, spot-check notes, goal values, Operate notes, lessons, Try it marks, screen approvals, edit notices, guardrail changes | `core/record.rs:389,542` (via `keep_up.rs`, `launches.rs`, feature modules) | append only; stops at 64 MiB | 0600, folder 0700 | By hand only |
| `runs/<name>-<secs>.md` and `.json` | Hand-off and run record: project path, item texts, checks, project brief, guidance notes, limits incl. dollar limits, planned and actual cost, price table | `app/lib.rs:1067-1100`, `core/runcost.rs:20` | no cap, never removed | default | By hand. The cost button removes the money fields only |
| `github-answers/*.json` | Data derived from pull request commits and file flags (commit ids, agent signs, flagged paths); file name carries the repository name | `core/saved.rs:157` | 2 MB, 500 entries, 100 files | 0600 | Button: "Delete saved GitHub answers" (Landed) |
| `github-watch/*.json` | Per repository: name, PR numbers, commit ids, times, checks, ETags | `core/github_watch.rs:224` | 2 MiB, 200 files | 0600 | By hand |
| `exports/*-cost-*` | Cost or usage report (CSV, Markdown) | `core/export.rs:274` | until deleted | default | Button: "Delete every cost record" (`export.rs:294` removes every file in the folder) |
| `exports/*-status-*` | Status report: project names, progress, landed work, decisions, risks, optionally spend | `core/status_report.rs:556` | until deleted | 0600 | Same button, or by hand |
| `audit-exports/*` | Audit export of the record | `core/audit.rs:925` | until deleted | 0600 | By hand |
| `guidance.json` | Your notes to agents, with project path | `core/guidance.rs:279` | 20 open, 50 done per project | 0600 | Button per note (old hand-offs keep copies) |
| `feedback.json` | Pasted user messages and call notes (may hold other people's data) | `core/feedback.rs:136` | 50 per project, 500 in all, 2000 chars | 0600 | Button "Remove"; notes of a moved folder cannot be reached from the app |
| `project-drafts.json`, `project-drafts-allowed.json` | AI tools' drafts of new projects; the switch | `core/ai_drafts.rs:118,144`; MCP `crates/project-cli/src/mcp.rs:590` | 20 drafts, 200 items | 0600 | Button per draft |
| `proposals.json`, `proposals-allowed.json` | AI tools' proposed decisions and risks; the switch | `core/proposals.rs:80`; MCP `mcp.rs:599` | 20 per project, 200 in all | 0600 | Button "Discard" |
| `program-lead.json` | On/off, model, chosen project paths | `core/program_lead.rs:198-227` | 50 projects | 0600 | Switch off, or by hand |
| `program-lead-runs.json`, `program-lead/` | Times of the last runs; an empty working folder per run (removed if still empty) | `core/program_lead.rs:640,681-697` | 24 hours of times | 0600 | By hand. The note and the sent text are kept in memory only |
| `cost-exposure.json`, `share-private-items.json`, `worktree-cleanup.json`, `edit-items.json`, `session-guard.json` | Lists of project paths with that switch on | `core/exposure.rs:98` | removed when empty | default | Switch off (cost button also removes `cost-exposure.json`) |
| `session-guards/<hash>.json` | Claude Code rules passed to a started session; hold branch names | `app/guard.rs:141-155` | one per folder, stays after switch off | default | By hand |
| `prices.json` | Price table history | `core/prices.rs:86` | grows | default | Cost button |
| `programmes.json` | Project groups: names, project paths, budgets | `core/programme.rs:86` | 50 groups, 200 projects | default | Edit groups; cost button removes budgets only |
| `remote_orgs.json` | GitHub orgs with remote reads on | `core/remote.rs:155` | none | default | Switch off leaves `[]`; by hand |
| `cleanup-undo.log` | Time, repository path, label, undo command for each cleanup | `app/cleanup.rs:145-160` | grows, no cap | default | By hand |
| `fetching/` | Temporary git folder during a fetch | `app/fetch.rs:361` | removed after; a crash leftover goes at the next fetch | default | Automatic |

### 1.2 Lead runner (only when `runner.json` turns it on)

| Store | What is in it | Written by | Cap / kept | Mode | Delete |
|---|---|---|---|---|---|
| `D/runner.json` | Switch, repository list, limits, commit name and email | You; limits by `app/runner_limits.rs:111` | 64 KiB | yours (kept) | By hand |
| `D/runner.db` (SQLite, not text) | Jobs, repositories, item ids, hashes, events, PR numbers, session ids, token counts, **dollar estimates**, model names, audit log | `runner/store.rs:560,816` | grows; audit, events and approvals refuse deletion | 0600 | By hand only |
| `D/control/live/<job>.json` | Last 20 agent steps (tool, path), tokens, **dollar estimate**, session id | `runner/feed.rs:115` | one per job, never removed | 0600 | By hand |
| `D/control/` socket, secret, `lock` | Local link to the app | `crates/runner-link/src/lib.rs:194`, `auth.rs:90` | secret removed at exit | 0600, folder 0700 | Automatic |
| `D/runner-ledgers/` | Jobs, states, PRs, tokens, minutes (no dollars) | `runner/ledger_export.rs:72` | rewritten | 0600 | By hand |
| `D/runner-clones/`, `D/runner-worktrees/` | **Full clones and job checkouts of your repositories** | `runner/worktree.rs:528,639` | finished worktrees and branches removed; clones stay | default | By hand (clones) |
| `D/runner-scratch/j<id>/` | Git config with commit name and email, empty `gh` and hooks folders | `runner/merge_loop.rs:1834`, `adapter/common.rs:479` | no removal found | default | By hand |
| `D/runner-turns/*.lock`, `D/stop`, `D/paused/*.pause` | Locks and stop flags; names carry the repository | `runner/merge_loop.rs:1611`, `stop.rs:24,64` | until lifted (locks stay) | default | `resume`, or by hand |
| OS keychain, service `project-explorer-runner` | The GitHub token (protected by the OS) | `runner/credentials.rs:10,119` | until deleted | keychain | `project-runner token delete` |

### 1.3 Outside the data folder

| Store | What is in it | Written by | Delete |
|---|---|---|---|
| Webview `localStorage` | `pe.root` (folder), `pe.gh`, `pe.handed`, `pe.theme`, `pe.briefing.days`, `pe.ui.*` (hide switches, tool per project path), `pe.run.on` and `pe.run.ledger.<path>` (project paths), `pe.cost.*` (consent, projects, budgets, usage-log permission, alert level) | `src/lib/useProjects.ts:47-48`, `tool.ts:24`, `cost.ts:41-157`, `components/RunView.tsx:43`, others | Cost button removes `pe.cost.*`; the rest only by clearing webview data. No `sessionStorage` use |
| Temp folder `oratio-start-<uuid>.sh` (macOS, long commands) | The start command including the prompt | `app/launch.rs:419-450` (0600) | Deletes itself when run; unrun ones removed after an hour at a later long start |
| Login entry (only if "Open at login") | Starts this app | autostart plugin, `app/stay.rs:308` | Menu switch |
| Single-instance channel | Second start's folder and arguments | `app/lib.rs:2523` | Plugin's own |
| Clipboard | Prompts, commands | `src/components/ui.tsx:115-119`, `lib/tool.ts:85` | OS |
| Your projects: new files | Design, goals, risks, decisions, `AGENTS.md`, lead prompt, `.gitignore`, manifest, roadmap; item and goal edits | `app/project_files.rs:88` and save path, `core/starter.rs:30`, `core/adopter.rs:30` (append) | By hand or git |
| Your repositories: git data | Remote refs and objects (Fetch), fast-forward (Pull), removed worktrees and branches (cleanup) | `app/fetch.rs`, `app/update.rs:315`, `app/cleanup.rs` through `worktree-core` | git; cleanup logs an undo command |
| `public/mock/*.json` in this repository (developers) | A full scan of your projects | `package.json:15`, `scripts/mock-landed.mjs` | By hand. Git ignores it; see G2 |

No log files are written by the app; `println!` and `eprintln!` output goes to the terminal that started the command. The app
reads, and does not write, AI usage logs under `~/.claude/projects` after an opt-in (`core/usage.rs:104-160`).

## 2. What leaves the computer

`gh` uses your own sign-in unless the row says otherwise. Requests name the repository; GitHub also sees the account.

| Connection | Code | When | What is sent |
|---|---|---|---|
| `gh pr list`, `gh issue list` | `core/scan.rs:828,871` | scans and the watcher while "GitHub PRs" is on; CLI and MCP without `--no-gh` | repository (from the folder's remote) |
| `gh api` conditional GETs (PRs, branch, checks) | `core/events.rs:420-440`, `github_watch.rs` | watcher, every 1 to 30 minutes, also with the window closed | repository, ETags |
| `gh repo view` | `core/visibility.rs:99` | to decide if text is private | repository |
| `gh api graphql` query and `gh api` GETs | `core/landed.rs:390,1007,1130`, `activity.rs:624`, `pull_view.rs:319,340` | Landed, Timeline, Agents, Toolchain; Landed also by itself when the default branch moves (`keep_up.rs:51`) | repository, commit ids, PR numbers |
| `gh api` GETs, branch rules and settings | `core/guardrails.rs:95` | Guardrails and Readiness views | repository |
| `gh issue list` (titles and text) | `core/feedback.rs:250` | Feedback page | repository |
| `gh pr view` | `core/ledger.rs:301` | reading a run ledger | repository, PR numbers |
| `gh pr list --state merged` | `core/cleanup.rs:415`, `worktree-core` `prmerge.rs:58` | cleanup plan and delete, when PR state reads "ok"; MCP `get_cleanup_candidates` | repository, branch name |
| `gh api` GETs, repository not checked out | `core/remote.rs:216` | only for orgs you switched on | owner, name, path |
| `git fetch` over https | `app/fetch.rs:70,149`, `update.rs` | your click (Fetch, Pull) | repository; `gh auth git-credential` for sign-in |
| Lazy fetch by a query `git` | `core/git.rs:63-73` sets `GIT_NO_LAZY_FETCH`, which needs git 2.45 | partial clones with older git | object ids, to the promisor remote |
| `claude -p` (program lead) | `core/program_lead.rs:52-75,662-697` | off by default; your click, 5 a day | to Anthropic: project names, titles, counts, checks of ticked projects; Claude Code adds date, system, folder path, account email (README) |
| `claude agents --json` | `core/sessions.rs:11,122` | about every 15 s while running | nothing given by the app; what that program sends was not checked |
| Start an AI tool (Claude Code, desktop, Codex, Copilot, Grok, Antigravity) | `app/launch.rs:500-600`, `start.rs` | your click | prompt: item text, check, brief and notes (withheld for unshared private repositories, except the item's own task), then whatever that session reads. Goes to the tool's provider. On macOS the command is typed into Terminal, so shell history may keep it (depends on your shell) |
| MCP server and CLI output | `crates/project-cli/src/mcp.rs` | when a client asks | to the calling program and its model provider; private text and cost figures withheld unless switched on. Counts, ids, hashes, `file:line`, project names and paths still go |
| Runner: `gh api` GETs with the stored token | `runner/github.rs:107`, `preflight.rs`, `approve.rs`, `check_log.rs` | `check`, `approve`, `run`, `serve` | repository |
| Runner: `git clone`, `fetch`, `ls-remote`, `push` | `runner/worktree.rs:528,563,571,881,708` | `run` | token; job branch with commits, incl. your commit name and email |
| Runner: `POST pulls`, auto-merge GraphQL | `runner/publish.rs:31-163` | `run` (auto-merge only where named) | PR text, ids |
| Runner: Claude Code agent | `runner/adapter/claude.rs:292-360` | `run` | to Anthropic: item, lead prompt, failed-check log or review text, the job's code. No `--no-session-persistence`, so Claude Code may keep a session file |
| Runner: event polling | `runner/merge_loop.rs:210-220` | `run` | uses `gh`'s own sign-in |
| Open a link | `app/lib.rs:2491` | your click | only `https://github.com/` addresses, to the browser |
| Open in VS Code | `app/lib.rs:88` | your click | local paths |
| Webview | `src-tauri/tauri.conf.json:273-276` | always | CSP allows only the app itself and IPC (`connect-src 'self' ipc: http://ipc.localhost`). Capabilities: `core:default`, `dialog:allow-open`. `fetch` is used only for `/mock/*` outside the desktop app (`src/lib/api.ts:42`). Mermaid runs with `securityLevel: "strict"` |

## 3. Gaps between the documents and the code

| # | Document says | Code does |
|---|---|---|
| G1 | "Delete every cost record" removes run costs and all of them: `README.md:1077-1079`; `SECURITY.md:165-166` | It clears run records, prices, budgets, permissions and exports (`app/lib.rs:1670-1682`). The runner's dollar estimates stay in `runner.db` (`runner/store.rs:85`) and `control/live/*.json` (`runner/feed.rs:115`, `crates/runner-link/src/protocol.rs:266`), and dollar limits stay in `runner.json` |
| G2 | The mock dump is for the browser-only UI: `README.md:1163` | `pnpm run mock` writes a scan of your projects to `public/mock/` (`package.json:15`). `vite.config.ts` does not exclude it, so by Vite's default it is copied into `dist/`, which the installer bundles (`src-tauri/tauri.conf.json:259`). A local `tauri:build` after a mock run would ship it (not tried). A clean checkout has no `public/mock/` |
| G3 | The only other outbound actions are opening a link, Fetch, `gh` and the program lead: `README.md:1069-1071` | Pull from GitHub also fetches (`app/update.rs`), and starting an AI tool hands it the prompt (`app/start.rs`). README 1071-1076 also omits the Feedback issue read and remote repository reads (documented elsewhere) |
| G4 | The scanner runs `git` queries and `gh pr list`: `README.md:1029`. `gh` is asked for open pull requests: `SECURITY.md:11-12` | Also `gh issue list`, `gh repo view` and many `gh api` reads (section 2) |
| G5 | Approving writes two files: `README.md:1032`; `SECURITY.md:94` | It also adds lines to the permanent record (`app/lib.rs:1228-1315`, `app/start.rs:154`; `README.md:395-397` says so), which the app never deletes |
| G6 | The folder is kept in `settings.json`: `README.md:226` | It is also kept in webview `localStorage` (`src/lib/useProjects.ts:47`), with other project paths (section 1.3). No document lists the webview storage beyond "the app's own storage" (`README.md:1077`) |
| G7 | "If you leave GitHub PRs on": `README.md:1070-1071` | No document found saying it is on at first start and that `~/GitHub` is read and GitHub asked before you choose (`src/lib/watch.ts:104-107`) |
| G8 | No section covers deleting app data or what stays after uninstall (`README.md:1117-1134`) | These stay and have no delete button: `record/`, `runs/`, `audit-exports/`, `cleanup-undo.log`, `session-guards/`, `github-watch/`, settings, all runner stores, the keychain token |
| G9 | `runs/` is mentioned as where approvals are copied from: `README.md:402` | No document gives its retention: it keeps item texts, brief and notes without limit (`app/lib.rs:1067-1100`) |
| G10 | Runner writes are listed: `README.md:828-831` | Not said: live feed files are never removed, `runner.db` keeps its history without limit, and full clones stay under `D` (section 1.2) |
| G11 | Cost data is protected by your operating system: `README.md:1100-1101` | True as far as it goes, but `runs/`, cost reports, `prices.json` and `programmes.json` get no owner-only mode (`app/lib.rs:1097-1100`, `core/export.rs:284`), unlike the record and notes (`core/record.rs:346-373`) |

Checked and found to hold: no network client of the app's own (`README.md:1069`); the CSP; the `github-answers` caps and mode
(`README.md:249-252`, `core/saved.rs:28-30`); `github-watch` holds no titles or branch names (`README.md:229-231`,
`core/events.rs:206-233`); guidance caps and mode (`README.md:678-682`).

## 4. Not checked

- Nothing was run: no network capture, no look at a real data folder, keychain or file modes.
- What the started programs (`git`, `gh`, `claude`, other AI tools, VS Code, the browser) send or store themselves, including
  telemetry, update checks, their logs and shell history.
- Dependency code: Tauri and its plugins, the webview's own caches and where it keeps `localStorage`, the autostart and
  single-instance file locations, Mermaid and other frontend packages. `worktree-core` was only searched, not read in full.
- Hooks, filters or `fsmonitor` set in a scanned repository's git configuration, which query commands may run.
- Each field of `github-answers` and `runner.db` value by value; README claims about what "Pause" stops.
- The Codex and ACP runner adapters (`run` uses Claude Code only, `runner/main.rs:230-237`) and the GitHub Actions mode.
- Windows and Linux access rights and keychain behaviour.
