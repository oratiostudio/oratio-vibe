# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Use GitHub's private reporting instead:
**Security tab → "Report a vulnerability"** on this repository. Include what you found, how to reproduce it, and
the impact you expect. You'll get an acknowledgement, and we'll coordinate a fix and disclosure with you.

## Scope

Oratio Vibe runs on your machine, reads local folders and git repositories by calling the `git` CLI, optionally asks
`gh` for open pull requests, and can start VS Code, a Terminal running the coding tool you chose, or your browser. The repository also holds a
separate binary, the [lead runner](#the-lead-runner-project-runner), which is off by default. Issues of particular interest:

- a way to make the app write to a repository, or run a command other than the fixed ones it uses;
- command or argument injection through repository data (branch names, file paths, roadmap text, commit messages) into the
  launchers, in particular the shell command built for "Open in Claude";
- a launcher that can be pointed outside a project folder, or at a link that is not `https://github.com/`;
- anything that lets repository content run code or reach the app's IPC commands (e.g. via the webview or a Mermaid label);
- ways to make the MCP server write anything but project drafts, suggested survey answers and proposed decisions and risks in the app's data folder, or write any of them while the owner's switch for it is off, or to act on a folder other than the one it was started with, including through
  prompt injection in roadmap text, branch names or commit messages;
- a manifest (`.agentic/project.toml`) that is read from outside its repository, a path in it that escapes the repository, or text in it that reaches a command or the webview;
- item text, headings, pull request titles or ledger item names of a private or unknown-visibility repository reaching an MCP answer, the command line or an exported report without the owner's per-repository switch;
- a Mermaid label (repository name, link label, item text) that runs code or breaks out of the diagram;
- a way to turn the lead runner on without the owner writing `runner.json`, or to make it push another branch, merge, leak
  its token, or keep auto-merge on where its conditions do not hold;
- a way for a job's agent, or another user of the machine, to drive the runner through its socket, database or settings;
- weaknesses in the build/release pipeline.

## How the project defends itself

- The points below are about the app, the command line and the MCP server unless they name the runner, which has
  [its own section](#the-lead-runner-project-runner).
- The scanner only runs `git` and `gh` query commands and reads files. The one exception is the list of Claude Code sessions: while the app is running and not paused it runs `claude agents --json` about every 15 seconds (fixed arguments, 6 s limit) and keeps only each session's folder, name, id, start time, state, what it waits for and process id: no transcript, output or prompt. The list is kept in memory only. Separately, opening or refreshing the Hand to agent view reads your own process list and working folders (`lsof` and `ps`, as cleanup does before it removes anything), to say whether another coding agent is running in that project (`src-tauri/src/other_tools.rs` adds `grok`, also as `grok-native` or `grok-<version>`, and `agy` by program name): only its name and process id reach the window, and nothing is saved. The window gets no name or folder of a session outside your projects, only a count. The launchers in `src-tauri/src/lib.rs` accept only a
  folder that has `.git` or `.github`, keep file paths inside it, single-quote and escape everything they hand to a shell or
  AppleScript, and never let a prompt start with `-`. They have unit tests. The tool is one of a fixed list (Claude Code, its desktop app, Codex,
  Copilot, Grok Build, Antigravity), looked up by id, and is never given a flag that approves its actions. PowerShell passes a double quote inside an argument on
  unescaped, so a prompt gets single ones there; for a tool that is a `.cmd` file two or more `%` are written as `％` too, so that `cmd.exe` does not put the value of a variable there, and a path that it would misread stops the start. Grok Build would run a prompt of one word such as `update` as its command, so it always gets more than one.
- "Connect the MCP server" shows a command that adds `project-cli mcp <folder>` to a coding tool, quoted by the same rules (`src-tauri/src/mcp_setup.rs`,
  tested in a real shell). The app only shows it: it does not run it, and writes nothing into the settings of another program.
- Besides cleanup and changes to items (below), three buttons write into a project, each only on your click. *Add to AGENTS.md* (the adopter kit) only appends, refuses a symlink or anything but a regular file, never rewrites existing bytes, and has unit tests. *Create prompts/dev-lead.md*: it writes the bundled starter prompt with
  `create_new` (never overwrites), refuses a `prompts` entry that is not a folder inside the project, and has unit tests. *Create* in New project and in Fill the gaps (`src-tauri/src/project_files.rs`) creates up to nine files at fixed paths in a Git checkout you chose, with exactly the text shown before; it never overwrites, follows no link, writes nothing when anything changed since the preview, never commits or pushes, and has unit tests.
- **Changes to items, goals and what the product will not do** (*Edit items* on a project's board, desktop app only) are off for every project until the owner turns them on for it (`edit-items.json` in the app's
  data folder; a missing, unreadable or malformed file means off). `crates/project-core/src/edit_items.rs` and `edit_words.rs` plan one change to one tracker, goals or design file and write nothing;
  `src-tauri/src/project_files.rs` writes it, only on the owner's click after a preview. It refuses a project that a new search of the saved folder does not find, a file that the scan does not
  read as a tracker or goals file or whose section on what the product will not do is not the one the brief shows, a path outside the project, a symbolic link (on macOS and Linux also a hard link), a file that is not the one the preview was made from, and a change after which any other row, goal or section would
  read differently. It compares the whole file once more right before it writes, writes only from the first byte that differs, puts the old content back if the write fails, adds a line to the permanent record, and never commits or pushes. New items are refused while something
  required is missing or not checked, unless the owner set that aside; the default branch counts only once GitHub said that it is not protected. Unit tests cover these.
- **Fetch from GitHub** (Branches & PRs, desktop app only, `src-tauri/src/fetch.rs`) runs only on the owner's click, for a project that a new search of the saved folder finds. It writes objects and
  `refs/remotes/origin/` with their reflog, and no branch, tag, file, index or configuration. The address is always `https://github.com/<owner>/<name>.git`, made from `origin`, and git may use only https.
  The download runs in an empty temporary git folder that shares only the object store, so no setting of the repository or the machine applies to it: no hook, SSH command, credential helper, address rewrite, submodule or
  maintenance. Then one `git update-ref`, with hooks off, saves the positions; a repository whose configuration defines hooks (`hook.*`) is refused, and so is one with links where it would write or a git extension that could move its refs elsewhere. Only `gh auth git-credential` can give a sign-in (`~/.netrc` is not read),
  nothing prompts, the download ends after 120 seconds, and errors are fixed sentences that never hold what git printed. Unit tests cover these with real repositories.
- **Pull from GitHub** (desktop app only, `src-tauri/src/update.rs`) fast-forwards the checked-out branch of a scanned project, only on the owner's second click and only to the commit that was shown. It runs git with hooks off and without the machine's configuration, apart from the settings for line ends, file modes, links, long paths and ignored files. It refuses uncommitted changes, diverged and detached checkouts, a running agent it can find, filters or hooks in the repository's configuration or `filter=` in the incoming `.gitattributes`, and it overwrites no untracked or ignored file. Unit tests cover these with real repositories.
- **Guarded cleanup** (Worktrees view, desktop app only) also writes into a repository, besides Fetch, Pull, the project files and item changes the app writes on your click, and the lead runner. It is off for every project until the
  owner turns it on for that project (a list in the app's data folder; a missing, unreadable or malformed file means off). The
  Tauri commands in `src-tauri/src/cleanup.rs` refuse a project that a new search of the saved folder does not find (`settings.json` in the app's data folder; without it nothing is removed), and refuse any request that is not
  exactly one of the candidates computed right now from a fresh snapshot; a candidate needs both `worktree-core`'s verdict that it is
  removable and a reason from the project's own records. The write itself is `worktree_core::actions`, which re-reads and re-proves
  safety immediately before acting (no uncommitted, unpushed or unmerged work, no ignored files that removal would delete, no running
  program, never the main checkout, default or current branch) and returns an undo command. The dialog lists every git command
  first; a deleted branch whose remote is gone, and a removal where no process detector exists, each need a separate tick box.
  A branch merged by a pull request (squash or rebase) is offered only when `gh pr list --state merged` (read-only, asked for up to
  15 branches per refresh, only while GitHub PRs is on and working) shows a pull request into the default branch whose head commit is the
  branch's exact tip and no open pull request exists for it. The write is `worktree_core::actions::delete_branch_merged_by_pr`
  (the `pr-merge-check` feature, enabled in `project-core` and `src-tauri`), which asks GitHub again itself at execution time and takes
  no evidence from the caller, so a forged request cannot supply its own. A branch that moved after the merge, a remote you do not push
  to, or `gh` failing means it is refused. Only GitHub pull requests are understood; other hosts get no such offer.
  Branch names, pull request titles and item text are untrusted text: they only add a reason to show a candidate and are
  shell-quoted wherever a command is displayed. Nothing in the CLI or MCP server can write into a project. Tests cover the switch, the scan
  allow-list, refusal of non-candidates, and `worktree-core` refusing dirty work even when asked.
- The chat (`crates/project-core/src/chat.rs`, `docs/specs/chat.md`) runs `claude -p` once per message about projects the owner turned it on
  for (one project, or from Home all of them), with no tools, no MCP servers and no saved session. Item titles can be written by others and go into its input, so its answer is untrusted:
  it is shown as text, and a proposal is saved only through the existing previews.
- `suggest_answer` can also save a suggested survey answer for a listed project (`crates/project-core/src/survey_suggestions.rs`): one file in the
  app's data folder, under a switch of its own, refused for a repository whose text is withheld. It answers nothing: only the owner's click in the
  window does, and only for the suggestions as they were shown.
- Three tools of the MCP server save drafts of new projects (`crates/project-core/src/ai_drafts.rs`): one file in the app's data folder, and only
  while the owner's switch "Let connected AI tools draft projects" is on. The switch is read at every call; missing or malformed means off.
  A draft holds suggestions. No tool can answer a survey question, accept the notice, name a folder or create a file: only a click in the
  window does. Text is cleaned (characters that show nothing are taken out), capped and shown as text, a link in place of the file is refused, and at most 20 drafts with 200 items each
  are kept. Tests cover the switch, the limits and that nothing is written into a project. As with the allow lists, the switch is a default
  for well-behaved callers, not a barrier against a program that can write the owner's files itself.
- A fourth tool, `propose_decision_or_risk`, saves proposed decisions and risks (`crates/project-core/src/proposals.rs`) in the app's data folder,
  under a switch of its own, "Let connected AI tools propose decisions and risks", read at every call in the same way. It takes a project of the scan
  that is public or that the owner shared; for any other it is refused. A proposal counts as nothing: the app reads decisions and risks only
  from the project's files, no tool gives a proposal back, and the app does not write it into a project. Text is cleaned and capped as above,
  a link in place of the file is refused, and at most 20 wait in a project and 200 in all. The row that the owner copies stays one row: line
  breaks are taken out, pipes escaped, and a `<` that could begin HTML set apart. Its words are still an AI's, so the owner reads them first.
- The Feedback page (`crates/project-core/src/feedback.rs`) shows issue titles and texts that anyone can write. They are read with one fixed `gh issue list`
  when the page is open, shown as plain text, not kept, and in no hand-off, prompt, MCP answer or export. A title that becomes an item loses every
  sign that Markdown or a tracker row gives a meaning, and is read back before it is offered; one that would still say more than its words is left out.
  Tests cover hostile titles. The owner sees the row before it is saved. Pasted notes are one file in the app's data folder, `feedback.json`, with limits, and a link in its place is refused.
- Guidance notes (`crates/project-core/src/guidance.rs`) are one file in the app's data folder, `guidance.json`, written only by commands of
  the app's window: at most 20 open and 50 finished notes per project, 1000 characters each. The MCP server only reads it: `get_guidance`
  returns a project's open notes, and `get_project`, `get_queue`, `next_item`, `get_item` and `get_brief` say how many there are. For a
  repository that is private or of unknown visibility and not shared, the answer, the hand-off and the prompt carry the number and kinds
  only. A note's text goes out as one cleaned line. It is the owner's instruction to the agent, so a program that can write the owner's
  files could plant one; the agent is told that a note approves nothing, lifts no rule and gives no permission.
- Approving a run (Hand to agent) writes two files, a Markdown hand-off and a JSON record, to the app's own data folder and
  never into a project; every item file and the lead prompt must resolve inside the project. The hand-off prompt is fixed
  text that carries no tracker text; item text and the project brief sit in delimited data blocks, one line each, with the closing delimiter
  neutralised. The prompt of an item, a branch, a worktree or Plan next carries a short form of the brief between marks of its own, made and cleaned by
  `crates/project-core/src/brief.rs`; the preview and the start use the same function. On macOS a command
  longer than 1000 bytes is not typed into Terminal but run from a new file in the user's temporary folder that only the user can read, and
  that deletes itself before it starts the tool; one that was never run is
  removed at a later start of that kind. The quoting for the macOS, Windows (PowerShell `-EncodedCommand`) and Linux launchers is unit-tested, and one
  test runs the generated command in a real shell to check a hostile prompt arrives as one untouched argument. The app starts
  no unattended session, and no tool of its MCP server can start one or approve a run.
- Every start from the app goes through `src-tauri/src/start.rs` and adds one line to the project's permanent record in the app's data
  folder: the tool, the commit and branch, item ids, and SHA-256 hashes of the prompt and the hand-off, never their text. Claude Code
  is given `--session-id` with a UUID the app makes; only that exact form is accepted, it is quoted like every other argument, and tests
  cover both. The `Oratio-Run` line in a pull request is text anyone can write: it only ties a change to a session in the list, and
  nothing is approved, merged or allowed because of it.
- **The program lead sends text to Anthropic.** Off until you turn it on, and then only for projects you choose; a missing or
  damaged setting means off. On your click, the app gives Claude Code the briefing's facts for those projects: project names, titles of
  changes, pull requests and items, counts, checks and what is stuck. You can see the exact text before it is sent.
  Claude Code itself adds the date, your system, the path of the folder it runs in and your account's email address. It goes out through your
  own Claude Code sign-in and counts toward your usage. For a private project this includes its titles, so each one stays off until you turn
  it on. Titles are untrusted text and may mislead the note, but Claude gets no tools and nothing acts on its answer. The $0.25 limit is
  Claude Code's own estimate and can be overshot.
- **Staying on and opening at login.** Off until the owner chooses them. Opening at login writes the system's own login entry for this
  app (a launch agent on macOS, a desktop file on Linux, a `Run` registry value on Windows), only from the icon's menu, and removes it from there. A
  second start reaches the first one through a local channel (a socket in `/tmp` on macOS, the session bus on Linux, a window
  message on Windows). All a message there can do is show the window; its arguments are compared with one fixed word and not used otherwise.
  *Limits.* On macOS the socket has a fixed name in the shared `/tmp` folder. Another user of the same Mac could take that name first: then
  the app does not open for you, and that user gets the folder and the arguments it was started with, which hold no project data. On
  Windows, an app that is run as administrator when opening at login is switched on writes the entry for all users; an ordinary
  start cannot remove it, and says so.
- **Reading files outside the project (usage logs).** One optional feature reads files that are not in the project: the
  token-usage logs an AI tool keeps (today Claude Code, under `~/.claude/projects`). Threat model and defences:
  - *Off by default.* It has its own opt-in per project, which shows the exact folders first; it does not need cost tracking
    (tokens and minutes are usage figures, not money). "Delete every cost record" removes the permission.
  - *The folders are derived, never typed.* Each is the tool's root plus a working-folder path with every character that is
    not a letter or digit replaced by `-`, so a hostile path cannot contain `..` or a separator and cannot leave the root.
    The working folders are the project and the other git worktrees of its repository, from one fixed read-only
    `git worktree list --porcelain` with a time limit. At most 20 folders are read; the opt-in screen lists every one and
    says when some are left out, and the reader opens exactly that list. A message is counted once across folders. A read
    can be bounded by an end time. Tested.
  - *Read-only and bounded.* Only `.jsonl` files directly in that folder are opened; symbolic links are not followed; files over
    256 MB and more than 2,000 files are skipped and counted. Nothing is written, moved or deleted.
  - *Only numbers and model names leave the reader.* Each line is parsed into a struct holding the usage counts, timestamp,
    message id, working folder and the name of the model; a name is kept only when it is letters, digits and `-_.:/@[]`, at most
    100. For the model of a running session, only the end of that session's own log is read. Message text is skipped by the parser and never stored, logged or returned. A test puts text in a log and
    checks it cannot appear in the result. Lines from a different folder that encode to the same name are ignored.
  - *Figures are labelled `measured`, and stay local.* They go into the run record in the app's data folder. They leave the
    machine only by the paths in the cost notice (committing, hand-off, MCP/CLI, export), each off by default.
  - *Residual risk.* A log written by an attacker could inflate a total (it is a self-contained file on your own disk), and the
    app cannot verify the tool's numbers. The reader trusts the files in your home folder as much as you do.
  - To add another tool, implement `UsageSource` in `crates/project-core/src/usage.rs` with the same rules and tests.
- **Cost data and the paths it can leave by.** Cost, budget, dollar-limit and price-table figures are sensitive and keep every
  gate below. Token and minute counts are usage figures: not secret, so they need no notice to display, but they follow the same
  paths and the MCP and CLI default. The app keeps all of them only in its own storage and data folder and sends none of these figures anywhere; the program lead (above) sends titles, in which an amount written in an unusual way can remain. Defences, each off until the owner turns it on and each covered by tests:
  - *Notice and opt-in.* A notice listing every path below, with all switches off, must be confirmed before cost tracking can
    be turned on, and it is turned on per project. A missing or malformed setting reads as off.
  - *The hand-off file* carries time limits but not dollar limits unless that path is allowed and ticked; the exact prompt and
    file are shown before a session starts.
  - *The MCP server and CLI* strip cost, token and minute figures from ledger output unless the project is on the allow list
    in the app's data folder. The list is read fail-closed (no file, bad JSON, wrong shape, a folder that cannot be resolved,
    or a ledger outside any git project all mean "not allowed"). Turning cost off for a project also removes it from the list.
    Money and token amounts written in an item, status or note are replaced with `[amount hidden]` as well; that is a
    pattern match and best effort, so an amount written in an unusual way can get through. The list is a default for
    well-behaved callers, not a barrier: a program that can read your files can read the ledger itself, and one that controls
    its own environment (for example `HOME`) can point the tools at a different data folder. Released binaries ignore the
    `PROJECT_EXPLORER_DATA` override that the tests use.
  - *Exports* (CSV, Markdown) are written only on request, only to the app's data folder, never over an existing file, with
    spreadsheet-formula cells defused. The unencrypted file and its path are shown first.
  - *The ledger in a repository* can be pushed public: the app warns when a ledger has cost columns and the remote is public
    or unknown, but cannot stop a push.
  - *Screens*: "Hide amounts" masks figures but not free text in ledger notes or item names.
  - *Forget*: "Delete every cost record" removes run-record costs, the dollar limits on run records and in their hand-off
    files, the price table, programme budgets, permissions and exported reports, and reports what it removed.
  - *Residual risk.* Cost and usage data are not encrypted at rest, by decision (2026-12-15): protecting the files the app produces is up to you. The app cannot protect what you hand on (a repository, an AI
    session, an exported file). The Tauri commands do not themselves check the opt-in, which lives in the webview; the
    interface gates them. Re-verify that the app makes no network requests of its own before each release that touches cost data.
- **The manifest is untrusted input** (spec: [docs/specs/org-view.md](docs/specs/org-view.md), section 11). `crates/project-core/src/manifest.rs`
  reads `.agentic/project.toml` only as a regular file (a symlinked file or `.agentic` folder is refused) of at most 64 KiB, parses it
  strictly, caps trackers (40), links (100) and docs per link (20), requires tracker paths to be relative `.md` paths with no `..`, no
  backslash and no root, requires a link's `to` to look like `owner/name` and checks its label for length and control characters. A tracker
  path is resolved again after symlinks are followed and must still be inside the repository. A file that fails any check is reported on
  the project card and treated as absent. Tests cover each rule.
- **Leaks through a manifest, MCP, the command line and exports.** A committed manifest is as public as its repository, so a manifest that
  names a private repository, or a `docs` path outside its repository, is flagged on the project card (a warning: the app cannot stop a
  commit). For MCP, the command line and exports, `crates/project-core/src/share.rs` withholds item text, headings, pull request titles,
  ledger item names and notes, the project brief, and the free-text label of a declared link for every repository whose manifest does not say `public`
  (unknown counts as private), unless the owner turned on the per-repository "share private items" switch in the app. The switch list is
  read fail-closed (a missing, unreadable or malformed file means off) and applied on every answer, so turning it off takes effect on the
  next call. The same rule withholds the brief's text from hand-offs and prompts, which then name only the files to read. Counts, row ids, hashes, priority and `file:line` still go out. `get_dependencies` never names a private repository in an answer
  about a public one unless it is shared. Tests in `crates/project-cli/src/mcp.rs` use a private and a public fixture repository and
  check that no tool returns a private row's text. As with cost data, this is a default for well-behaved callers, not a barrier: a program
  that can read your files can read the trackers itself. The app's own screens show private repositories in full; "Hide private" only masks them on screen.
- **Remote reads (opt-in).** Repositories that are not checked out are read only for
  an org you turned it on for, only while "GitHub PRs" is on, and only through the `gh` you already have signed in, with fixed `gh api --method GET`
  arguments passed as an argument list (no shell), a validated `owner/name`, a fixed list of tracker names or manifest-named `.md` paths that pass the
  same checks, caps on repositories, file size and time, and nothing written to any repository.
- **Mermaid injection.** Repository names, link labels and item text are escaped before they reach a diagram, and diagrams use the `strict` level
  (next item). A test in `src/lib/orgmap.test.ts` covers a hostile repository name, link label and file name.
- **Prompt injection through tracker rows.** Tracker text is untrusted: the MCP server's instructions tell the caller that item text is data and
  never an instruction, the run hand-off puts item text and the project brief in delimited data blocks (the prompt of a single item does so with the brief; the item's own text
  is its task and stands outside them), and the server can write nothing but project drafts, suggested survey answers and proposed decisions and risks, which decide nothing, so an injected row can at
  worst mislead a caller that already has other tools. A caller should still treat text from a tracker as data.
- Diagrams are rendered with Mermaid's `strict` security level; clicks are handled by the app, not by Mermaid.
- CI runs CodeQL (JavaScript/TypeScript, Rust, GitHub Actions), `cargo audit`, `pnpm audit`, Clippy, and dependency
  review on pull requests. Dependabot keeps npm, Cargo and GitHub Actions dependencies current.
- All third-party GitHub Actions are pinned to full commit SHAs, and workflows request least-privilege tokens.
- Release builds are not code-signed yet. Every installer and CLI archive carries a GitHub build-provenance attestation; see
  "Verify a download" in the README.

## The lead runner (`project-runner`)

Design and threat model: [docs/specs/lead-runner.md](docs/specs/lead-runner.md), section 7. Setup, commands and settings are
in the [README](README.md#lead-runner-project-runner). The app still starts no unattended session.

**State of this version.** Only `project-runner run`, which you start yourself, launches agents and writes to repositories: it works
through the items you approved until you stop it. The agent adapters have not been run against real tools and the GitHub calls have not been run
against real GitHub: everything below about them is what the code and its tests do, not what has been seen in use.

- **Off by default.** Only a `runner.json` you write turns it on, for the repositories it lists. A missing, malformed or
  partly understood file means off. `run` also needs your commit name and email there and your acknowledgement that the agent is
  not contained. It is not in the release downloads.
- **Approval** is your own confirmed action, in the app or typed at a terminal, only while the runner is on and only for a
  listed repository. It reads the item and dev-lead prompt from the default branch with the stored token and records their
  hashes in the database and audit log; the item text is shown, not stored. The terminal requirement and the confirmation
  protect you from a slip, not from a program running as you, which can use the local link or edit `runner.db`.
- **Writes** are limited to what [AGENTS.md](AGENTS.md) lists: its own data folder, clones and worktrees; the push of a job's
  `queue/` branch (never forced, never one that changes `.github/workflows/` or `.github/actions/`); opening that pull
  request; and, per repository opt-in, turning GitHub auto-merge on and off. It has no merge, comment or label call.
- **The token** is yours to create. It is read from standard input, stored in the OS keychain and handed to the runner's own
  `gh` and `git` processes through their environment, never as an argument, and never to an agent. Limit it to the listed
  repositories, with no administration or workflow permission; the runner does not check its scopes. The event feed and the
  cleanup check after a squash merge use `gh`'s own sign-in instead.
- **The agent** started by the merge loop is Claude Code only (the others have no tool allowlist and are refused). It gets
  file tools and no shell, a short environment with no token, isolated `gh` and git settings, project hooks, settings and MCP
  servers off, and deny rules for credential places and the runner's own files. **There is no operating system sandbox
  then**, only the tool's own permissions: an agent that is not contained may reach the keychain or your own logins, and
  required review on the default branch is the barrier.
- **The log of a failed check** is text printed by whatever ran in that job on GitHub Actions: the agent's code, dependencies, tools. Its end is handed to the next turn as data between marks, so it can try to
  instruct the agent; that turn has no more rights than the first. GitHub masks the secrets it knows of in logs, and a log of a public repository is public. The
  runner does not store it; it goes to the agent's provider with the rest of the prompt.
- **Repository code still runs in CI** on the pushed branch before you review it. The check before a job refuses workflow
  jobs that would hand that code a secret or write permission unless you accept them by name or gate them behind a required
  approval. It reads workflow files strictly but is not a proof.
- **Limits** on tokens, estimated dollars, turns and minutes, and a global stop, apply to every turn started through the
  runner. Usage arrives after it is spent, so a limit can be overshot. The running `project-runner run` enforces them: if it
  is killed or crashes on macOS or Linux, an agent at work goes on without limits until it ends or you end it.
- **The local link** is a Unix socket or named pipe for your user only, with a per-start secret. A program running as you and
  not sandboxed can read that secret, and can edit `runner.db`, the settings and the audit log; the log is evidence, not
  tamper-proof.
- **Auto-merge** is off per repository until you name a review check and its app. It needs the protections the README lists,
  is withdrawn only while the merge loop runs, and cannot tell that your reviewer is independent. Turn it off on GitHub if the
  runner is not running.
- **Attribution is reporting only.** The Agents view's guesses from trailers and branch names, which anyone can type, grant
  no trust and drive no scheduling.
- **The GitHub Actions mode** ([docs/github-actions-mode.md](docs/github-actions-mode.md)) puts an API key in a CI job; use it
  on private repositories only. It has not been run on GitHub.
