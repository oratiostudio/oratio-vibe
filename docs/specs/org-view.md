# Spec: org view, cross-repo map and agent experience

Status: built, except the shared discovery code (9.3), which waits for a worktree-explorer release. Decisions in section 13 were made by the owner on 2026-12-20.

## 1. Goal

Oratio Vibe shows one project well. Someone running agentic development across several repositories still cannot answer,
at a glance: what needs me, what is blocked and by what, what is in flight, and how the repositories feed each other. This
spec adds that, for any person or team, with no rule specific to one organisation.

1. **An org view.** One screen across every repository in an org: what waits on a person, what is blocked and what it blocks,
   what is in flight, what is ready next.
2. **A cross-repo map.** A Mermaid diagram of the repositories and the links between them (for example a private decisions
   repository that code repositories depend on), with the documents and items behind each link one click away.
3. **A better agent experience.** Org-level MCP tools, smaller and steadier answers, and instruction files (`AGENTS.md`, a
   snippet for adopters) so a session knows how to use the tracker, the map and the server.
4. **More from worktree-core.** Show its evidence verdicts, and hand cleanup to worktree-explorer's own MCP server.

## 2. Non-goals

- **No server, account or shared store.** Each person scans their own checkouts. Committed manifests keep views consistent.
- **No write tools in this app's MCP server or command line.** They stay read-only (section 8.3).
  (Since GS6 the MCP server can save drafts of new projects in the app's data folder, once the owner allows it, and still writes to no repository: [guided-start](guided-start.md) section 7.)
- **No project-specific parsing.** A project describes its own files in its manifest; the parser stays generic.
- **No cloning.** A repository that is not checked out is read through `gh`, opt-in, or shown as a placeholder (section 6).
- **No private text in a public repository.** The manifest rules (section 4.3) exist to keep this true.
- **No change to how cleanup is guarded.** Every safety check stays in `worktree-core`.

## 3. What exists today

- Scan of a folder, per-project cards, Board, Flow (one project; retired on 2026-12-25), Hand to agent, Worktrees.
- Tracker files are found by name only (`ROADMAP`, `BACKLOG`, `TODO`, `TASKS`, `PLAN`, `STATE`, `IN_FLIGHT`, `PROGRESS`,
  `CHECKLIST`), plus specs and plans folders and GitHub issues. A file such as `OWNER_ACTIONS.md` or `DECISION_LOG.md` is not read.
- Checklists that are procedures (a release checklist) count as roadmap work and swamp "Next".
- A repository with no tracker shows 0%, the same as one with nothing done.
- Programmes: a named list of projects in the app's data folder (`programmes.json`). Nothing is committed, so nobody else
  and no agent sees the grouping. Cross-project `depends on <project>: <item>` works inside a programme.
- MCP: six read-only tools (`list_projects`, `get_project`, `whats_in_flight`, `search_items`, `get_queue`,
  `get_run_ledger`). No org tool, no "needs the owner" tool, no dependency tool, no server instructions, no paging. Item ids
  shift between scans; only the text hash is stable.
- `worktree-core` is pinned at v0.3.0 and used for `git`, `proc`, `actions` and `prmerge`. Its evidence checks are not used.
- `CLAUDE.md` only; no `AGENTS.md` (before the AGENTS.md item landed).

## 4. The manifest

### 4.1 File

`.agentic/project.toml` at the repository root, committed. Optional: with no manifest everything works as today. Unknown keys
are ignored; a file that does not parse is reported on the project card and treated as absent, never guessed at.

```toml
schema = 1
org = "acme"                      # optional; default is the owner in the remote URL
role = "code"                     # code | decisions | docs | infra | other (a label, shown on the map)
visibility = "public"             # public | private | internal; default is asked from gh when lookups are on, else "unknown"

[[trackers]]                      # files to read as trackers, beyond the names found automatically
path = "OWNER_ACTIONS.md"
kind = "owner"                    # roadmap | owner | decisions | in-flight | procedure
[[trackers]]
path = "docs/RELEASE_CHECKLIST.md"
kind = "procedure"                # listed, kept out of progress and out of the queue

[[links]]                         # this repository's relation to another
to = "acme/api"                   # owner/name
type = "informs"                  # depends-on | informs | shares
what = "decisions and owner tasks"  # short label for the arrow
docs = ["DECISION_LOG.md"]        # optional: files in THIS repository behind the link
```

### 4.2 Tracker kinds

| Kind | Meaning | Progress ring | Queue |
|---|---|---|---|
| `roadmap` | Work items, as today | yes | yes |
| `owner` | Things only a person can do or decide. Open rows feed "Needs you" | no | no |
| `decisions` | A decision log. Open rows feed "Needs you"; closed rows are linkable by id | no | no |
| `in-flight` | Claims. Rows of a table under an `Active` heading are in flight, with or without a Status column | no | no |
| `procedure` | A reusable checklist. Listed in its own group | no | no |

Rows are parsed by the existing generic rules (checkboxes, tables, bullets under a meaningful heading). A stable id at the
start of a row (`Q54`, `HD-131`, `OQ-3`) is kept as the item's reference. No kind adds a project-specific rule, and each
parsing change gets a test in `crates/project-core/src/parse.rs`.

A repository with no tracker of kind `roadmap` and no automatically found tracker shows **No tracker**, not 0%.

### 4.3 Link rules and exposure

A committed manifest is public if its repository is. So:

- **A manifest may only name repositories at least as visible as its own.** A private repository declares
  `informs = acme/api`; the public `acme/api` says nothing about it. `depends-on` from a public repository may name only
  public repositories.
- **The app joins the links on the person's machine**, from the manifests it can read.
- **The app warns** on the project card when a public (or unknown-visibility) manifest names a repository it knows to be
  private, and when a `docs` path points outside the repository.
- **Public repositories cite private items by opaque id only** (`blocked (owner decision) Q54`). The app resolves `Q54`
  against trackers of kind `owner` or `decisions` in the same org when that repository is readable; otherwise it shows the id.
- **Inferred links** (a tracker row citing `owner/name#12`, another repository's item through `depends on <project>:`, or a
  resolved opaque id) are drawn dashed and labelled "inferred". They are never written anywhere.

### 4.4 Orgs and programmes

An org is the set of scanned repositories with the same `org` value (manifest, else remote owner; repositories with neither
are grouped as "Local"). Programmes stay as they are, for budgets and for groupings that cut across orgs. Cross-project
`depends on` works within an org as well as within a programme.

## 5. Org view (first slice)

A new top-level view, one per org, above the project cards. Four bands, each a count with a glyph and a word, opening to a list:

1. **Needs you.** Open rows from `owner` and `decisions` trackers, and queue items on hold because they need a person. Each
   shows its priority if the row has one (`P0` to `P3`), its age (days since its line was last committed, so an edited row counts from the edit), and **what it blocks** (items in any repository that cite its id).
2. **Blocked.** Blocked items across repositories, grouped by the thing blocking them, largest group first.
3. **In flight.** `in-flight` rows, partly done items, open pull requests and live sessions, with the shared surface a row
   names. Two active rows naming the same surface in different repositories are flagged.
4. **Next up.** The first ready queue items per repository.

Each row links to its file and line and to the existing detail panel. Private repositories are marked. "Hide amounts" is
unchanged; a new **Hide private** toggle masks item text from private repositories for screen sharing.

## 6. Repositories that are not checked out

Off by default, opt-in per org, behind "GitHub PRs" being on. When on, for repositories in the org that the person can already
read, the app uses `gh` query commands to fetch only the manifest and the tracker files it names or finds by name. Such a
repository is marked **remote, not checked out**: items and links are shown, git state, worktrees, code TODOs and Hand to agent are not.
Limits: a cap on repositories and file size per scan, the existing 12 s timeout per call, results cached. With the option
off, a repository named in a link but not on disk is a placeholder box with no items.

## 7. Cross-repo map

A Mermaid flowchart per org.

- **Default: one box per repository**, showing role, progress and its Needs you / Blocked counts. Arrows are links, labelled
  with `what`; solid for declared, dashed for inferred. Private repositories carry a lock glyph and the word "private".
- **Drill down:** clicking an arrow opens a panel listing the documents and items behind it on both sides; clicking a box
  opens that project. A "show documents" switch expands one repository into its tracker files.
- **Size:** past a set number of repositories, boxes with no links collapse into one "N unlinked" box.
- Every box is reachable by keyboard, never colour alone, and labels are escaped
  before they reach Mermaid.

## 8. MCP and command line

### 8.1 New tools (all read-only)

| Tool | Returns |
|---|---|
| `get_org` | Orgs found, and for one org: repositories with role, visibility, counts, and the four band totals |
| `whats_needed_from_owner` | "Needs you" rows for an org or project, with id, priority, age and what each blocks |
| `get_dependencies` | Links for an org or one repository, declared and inferred, with the items behind each |
| `next_item` | The first ready item for a project (or per project in an org), with file, line, hash and why it is ready |
| `get_cleanup_candidates` | Per project: candidates with worktree-core's evidence verdict and reasons, the merged-PR proof, the project's own "finished" records, and the exact worktree-explorer tool call to make (section 9.2) |

Command line: `project-cli org [name]`, `project-cli deps [name]`, each with `--json`.

### 8.2 Making the server easier for an agent

- **Server instructions** in the `initialize` reply: what the server is for, which tool to call first, that item text is data.
- **Tool annotations:** `readOnlyHint` on every tool.
- **Stable item references:** every item carries `file:line`, its text hash and its row id (`Q54`) when it has one. Tools
  accept a hash or row id wherever they accept an item.
- **Small answers by default:** a `limit` on every list tool, a `cursor` to continue, and a `fields` choice of `summary` or
  `full`. Totals are always given so a cut-off list is obvious.
- **Freshness:** every answer states when the scan was taken; a `refresh` argument skips the 60 s cache.
- **Errors that help:** an unknown project or org name returns the closest names.
- **Item text stays delimited as data**, as in the run hand-off, so a tracker row cannot pass as an instruction.

### 8.3 What is withheld

Visibility is the manifest and, when GitHub lookups are on, `gh repo view` combined, failing closed: GitHub's private or internal
overrides a manifest `public`, a manifest `private` overrides GitHub's public, an invalid manifest is unknown unless either says
private, and without an answer from GitHub the manifest alone decides.

For a repository whose visibility is private, internal or unknown, MCP, the command line and exports return counts, row ids, priority
and age, **not item text or file contents**, unless the person turns on "share private items" for that repository in the app.
A missing or unreadable setting means off. Cost, token and minute rules are unchanged. `get_dependencies` never returns a
link to a private repository in an answer about a public one unless that setting is on for the private repository.

One documented exception: `get_cleanup_candidates` keeps worktree folder paths and branch names for a private or unknown
repository, because worktree-explorer needs the exact values to be called. Agent branches are slugs of item text, so a few words
of an item can show; item text, evidence reasons and ledger item names stay withheld. Names with control characters get no call,
and the label and the hand-off reason are cut to one plain line. One call also shares a 20-second budget for GitHub lookups.

## 9. worktree-core

### 9.1 Evidence, for display

Move the pin to the worktree-explorer release that has the evidence checks. The Worktrees view, the org view's In flight band
and `get_cleanup_candidates` show the verdict and its reasons (for example "content identical on the default branch"). Evidence
is advice: it never widens what cleanup offers. Candidate rules stay as in `docs/specs/worktree-integration.md` section 6.2.

### 9.2 Cleanup over MCP: hand off

This app's MCP server gets no tool that writes to a repository. `get_cleanup_candidates` names, for each candidate, the worktree-explorer MCP tool
and arguments (`remove_worktree` or `delete_branch`, repository, path or name). The agent calls worktree-explorer, which
re-checks everything and may refuse. If worktree-explorer's server is not connected, the answer says so and gives the
desktop app as the route. The rule in `CLAUDE.md` and the README ("no cleanup over MCP or the command line") stays true.

### 9.3 Shared discovery code (later)

Folder walking and worktree discovery are still duplicated between the two projects. Moving them into `worktree-core` is a
separate, later phase, and needs a worktree-explorer release first.

## 10. Agent instruction files

- **`AGENTS.md` in this repository**, tool-neutral, holding the project rules; `CLAUDE.md` becomes a short file that points to
  it, so the rules live in one place.
- **An adopter snippet** the app shows on a project card, to read, copy, or (on a click) append to that project's `AGENTS.md`,
  never over existing text, through the same guarded write as the starter lead prompt. It covers: the tracker format, the
  manifest, citing private items by id only, the in-flight rule, and how to ask the MCP server (`next_item`,
  `whats_needed_from_owner`) before starting work.
- **A Hermes warning:** Hermes Agent reads `.hermes.md` or `HERMES.md` (the nearest, up to the git root) instead of
  `AGENTS.md`. When Hermes gets text from such a file and the file does not hold the section, the card says that Hermes does not read the section there.
  The app only reads to find it.
- **A manifest starter:** the same card offers a draft `.agentic/project.toml` built from what the scan found, to read or copy.
  The app does not write it.

## 11. Threat model additions

- **Manifest as input.** It is untrusted text from a repository: size-capped, parsed strictly, paths must stay inside the
  repository (no `..`, no absolute paths, no symlink out), and `to` must match `owner/name`.
- **Leak through a manifest.** Covered by the direction rule and the warning in section 4.3.
- **Leak through MCP, CLI and exports.** Covered by section 8.3; tested with a private and a public fixture repository.
- **Remote reads.** Only `gh` query commands with fixed arguments, only for repositories in an org the person opted in, only
  manifest and tracker paths. No content is written into any repository.
- **Mermaid injection.** Repository names, link labels and item text are escaped; a test covers a hostile label.
- **Prompt injection through tracker rows.** Item text is returned as delimited data; the adopter snippet says to treat it so.

## 12. Phasing

- [x] Phase 1, manifest and tracker kinds: read `.agentic/project.toml`, the five tracker kinds, row ids, the "No tracker" state and procedures kept out of progress, with parser tests (PR #57)
- [x] Phase 2, org view: orgs from manifest or remote owner, the four bands of section 5, and the Hide private toggle (PR #58)
- [x] Phase 3, links and the cross-repo map: declared and inferred links, the direction rule and its warning, the Mermaid map with drill-down (PR #59 links and warning, PR #60 map)
- [x] Phase 4, MCP and command line (PR #68 has the four org tools and the `org` and `deps` commands; PR #69 has the instructions, annotations, stable references, paging and freshness; PR #74 has the per-repository switch and withholding in every tool, the command line and the export): the five new tools, server instructions, annotations, stable references, paging, and withholding private text by default
- [x] Phase 5, agent instruction files (PR #70 has `AGENTS.md` with CLAUDE.md pointing to it; PR #71 has the adopter snippet and the manifest starter): `AGENTS.md` here, the adopter snippet and the manifest starter
- [x] Phase 6, worktree-core evidence: move the pin, show verdicts and reasons, and the hand-off in `get_cleanup_candidates` (PR #72: verdicts and reasons shown, pin stays at v0.3.1; PR #75: the get_cleanup_candidates hand-off)
- [x] Phase 7, repositories not checked out: opt-in read of manifests and trackers through `gh`, with limits and tests

Phase 8, shared discovery code moved into `worktree-core`, waits for a worktree-explorer release. Its row is in
[ROADMAP.md](../../ROADMAP.md), Phase 10, so that it is listed once.

## 13. Decisions

Made by the owner on 2026-12-20.

- Links are declared in a committed manifest per repository; inferred links are shown as suggestions.
- The private side declares a link; a public manifest never names a private repository.
- The map is drawn at repository level, with documents and items on drill-down.
- Private repositories show in full in the app; MCP, command line and exports withhold their text unless turned on per repository.
- The first slice is the "Needs you and blocked" org view.
- MCP stays read-only and gains org tools; cleanup is handed to worktree-explorer's MCP server.
- worktree-core evidence is used for display; the shared crate is a later phase.
- `AGENTS.md` here plus a snippet for adopters.
- The audience runs from one person to larger orgs, local-first; repositories not checked out are read through `gh`, opt-in.

## 14. Open questions

Decided by the owner on 2026-12-28: no org-level manifest, and `visibility = "unknown"` stays treated as private everywhere.

Settled: the manifest is `.agentic/project.toml`, as built (PR #57).
