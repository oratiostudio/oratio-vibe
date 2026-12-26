# Project and programme management: budget, cost and reporting (design proposal)

Status: sections 4 to 5.6 are built across Phases 1 to 6 of [ROADMAP.md](../ROADMAP.md) and the open decisions in section 9 were answered by the owner on 2026-12-15 (recorded there; Phase 9 of the roadmap, which follows decision 6, is shipped). Written 2026-12-15 against version 0.1.2.

## 1. Goal

Oratio Vibe shows the status of agentic and other planned dev work: what is done, in flight, blocked and next. This
proposal adds the management layer on top: **what the work costs, against what budget, and how a set of projects (a
programme) is tracking**.

Today the app has no cost data. The dollar and minute limits under Hand to agent are a request written into the hand-off file;
the app cannot enforce them and records no spend. Reporting must therefore start with measured cost, not estimates.

## 2. Principles

1. **Local and standalone.** The app runs on the owner's machine. Budget and cost data are read from and kept in files on that
   machine. The app has no server, no account, no telemetry, and sends no cost data anywhere. The one
   thing it sends is the text of the program lead, off until the owner turns it on (section 3).
2. **Sensitive by default.** Budget and cost figures are commercially sensitive. Every feature that touches them is off until
   the owner turns it on, says plainly what it exposes, and can be switched off again (section 4).
3. **Measured beats estimated.** Every figure carries its provenance: `measured`, `reported` or `estimated`. A forecast is a
   range, never a single number.
4. **Read-only toward projects.** Consistent with the rest of the app: cost features read project files and write only to the
   app's own data folder. The one existing exception is the starter prompt, on an explicit click.
5. **Tool-neutral.** Nothing depends on one AI vendor. Vendor-specific readers are optional adapters.

## 3. What the app can truthfully claim about privacy

As of 0.1.2 the app makes no network requests of its own. The window's content security policy restricts connections to the
app itself, and the only outbound actions are explicit clicks (opening a `https://github.com/` link in the browser) and two
other programs the app runs: the `gh` command (which talks to GitHub about pull requests, issues and whether the repository
is private) when the owner has turned that on, and, since the Sessions list was added after 0.1.2, `claude agents --json`
about every 15 seconds while the app is running and not paused, if Claude Code is installed. The app passes that command no project or cost data;
any requests it makes are that program's own. Since the program lead was added, it also runs `claude -p` once for each click on "Send and write note", which
sends names, titles and counts of the projects the owner ticked to Anthropic, and no cost figures. Re-verify this statement before each release that touches cost data.

"The data does not go anywhere" is true for the app. It is **not automatically true for the things the app hands data to**.
These are the real exposure paths, and the user must be told about each:

| Path | What can leave the machine | Where it goes | Mitigation |
| --- | --- | --- | --- |
| **Ledger in the project repository.** A session keeps its ledger in the repo; with cost columns it holds spend. | Cost and budget figures | Anywhere the repo is pushed: a **public** repository exposes them to everyone | Default the cost columns off; warn when a project has a remote that is public or unknown; offer to keep the cost ledger in the app's data folder instead of the repo |
| **Hand-off file given to an AI session.** It carries the owner's limits (and, in future, the budget). | Budget and limits | The AI tool and its provider, under that tool's terms | Budget figures are optional in the hand-off and off by default; show exactly what the hand-off contains before the session starts |
| **MCP server and CLI.** They return project data, including cost data once added, to the calling program. | Everything the query returns | The calling AI client, and so its model provider | Cost fields are excluded from MCP and CLI output unless explicitly enabled; the setting is per project and shown in the UI |
| **Exports** (CSV, Markdown). | The report contents | Wherever the owner puts the file | The export dialog states it is unencrypted and names the file path; no automatic export |
| **Usage logs the app reads** (section 5.2). | Nothing leaves, but the app reads files outside the project | Stays local | Explicit opt-in naming the folders read; read-only; never copied or displayed beyond the aggregate and the names of the models |
| **The program lead.** | No cost figures; an amount written in a title in an unusual way | Anthropic, under the owner's Claude Code sign-in | Off until turned on, per project, and only on a click with the text shown first |
| **Screens and screenshots.** | What is on screen | Wherever it is shared | A "hide amounts" toggle for presenting or screen sharing |

## 4. Telling the user (required, not optional)

Cost features must not appear silently. The following are part of the feature, not polish:

1. **First-use notice**, shown before cost tracking can be enabled, in plain language: *"Cost tracking records and displays
   cost, budget and dollar-limit figures. These are sensitive. Token and minute counts are usage figures: they are shown without
   this notice, but they travel by the same paths below. This app keeps all of them on this computer only and sends them nowhere. They can
   still leave your computer if you commit them to a repository, give them to an AI session, return them through the MCP
   server, export a file, or let the program lead read a title that has an amount in it. Choose below what is allowed."* It lists the paths in section 3 as switches, all off, and
   requires an explicit confirm.
2. **Per-project opt-in.** Cost tracking is enabled per project, never globally.
3. **Persistent indicator.** A visible "Cost data on" marker on every screen that shows an amount, with a one-click way to
   see what leaves the machine and to turn it off.
4. **Warnings at the point of exposure.** Before a hand-off that includes a budget, before an export, and when the app
   detects a public remote for a project whose ledger holds cost columns.
5. **Documentation.** README and SECURITY.md state the same facts, including what the app does not control once data is handed
   on.
6. **Forget.** One action deletes every cost record the app holds for a project (and all projects), and says what it
   deleted.

## 5. Capabilities

### 5.1 Capture actual cost (foundation)

- **Ledger convention.** Optional `Cost`, `Tokens` and `Minutes` columns, written by the session, alongside the existing
  status and PR columns. The starter lead prompt gains a short, tool-neutral section on recording them and on keeping them out
  of any public repository.
- **Run record.** The record the app writes on approval gains planned cost and, at the end of a run, actual cost, each with a
  provenance label.
- **Price table.** A versioned, editable table of unit prices (per million tokens, per hour) so costs can be recomputed when
  prices change. Dollar figures are approximate; tokens and minutes are the more reliable measures, and are shown first.

### 5.2 Optional usage-log reader

Some AI tools keep per-session token usage on disk. An opt-in adapter per tool can total it by run and link it to the run
record by project and time window. It is the only source that is not self-reported, which is why it is worth building, and it
is the riskiest to ship, because it reads outside the project. It follows section 4 in full, reads only usage fields (never
conversation content), and shows the owner the exact paths it reads.

### 5.3 Project reporting

Per project: budget, spend, remaining and burn-down against the queue; cost per merged item; items that cost far more than
the median; rework cost (items that failed review or were retried); a forecast of the remaining queue as a range.

### 5.4 Programme level

- A **programme** is a named set of projects, kept in a local config file, with an optional shared budget.
- Roll-up on the home view: total spend and remaining, blocked items and decisions waiting (with their age), and which
  projects are ahead of or behind plan.
- **Cross-project dependencies** extend the existing "depends on" rule across repositories, giving a programme critical path.
- A **decision and risk log** built from the existing `needs decision` and `blocked` states.

### 5.5 Controls

- **Soft first:** warn at a configurable share of budget and when a run's projected cost exceeds its cap.
- **Hard caps only where the app owns the session.** It cannot stop a session the owner runs themselves, and the UI keeps
  saying so. Real enforcement would need the AI tool's own limits, or the app launching and supervising sessions, which is a
  separate design.

### 5.6 Export and integration

Read-only exports (CSV, Markdown) first, then CLI and MCP endpoints (subject to section 3), and only later push to tools such
as Jira, Linear or a finance system. Any push to a third party sends sensitive data off the machine by definition, so it is a
separate, explicitly consented feature and not part of the standalone promise. Decided 2026-12-15: push is not built. The CSV
and Markdown exports are the integration, made by the owner on request. Both reports put tokens and minutes before cost. The
Markdown report adds a "Run totals" section from the latest run record, each figure labelled measured, reported or estimated
(`~` marks an estimate); the usage-only report never carries a cost or price, and the full one names the price-table version
only beside an amount. The CSV stays one table of ledger rows.

## 6. Data and storage

- **Where:** the app's own data folder, alongside the existing `runs/` records. Nothing is written into a project except the
  ledger a session keeps and the starter prompt on click.
- **Format:** plain JSON and Markdown, readable without the app, so the owner can inspect, back up and delete them.
- **At rest:** stored unencrypted in the owner's user profile, protected by the operating system's file permissions. Say so in
  the notice. Encrypting at rest is not done by the app, by decision (section 9, 5).
- **History:** append-only records per run so reports are reproducible; price-table version stored with each.

## 7. Security considerations

- Ledger and usage-log content is untrusted text: parse defensively, cap sizes, never execute or interpolate it, and keep the
  existing rule that tracker text is data, never instructions.
- New file reads outside the project (5.2) are the main new attack surface: fixed adapter-specific paths, no user-supplied
  globs, read-only, size-limited, unit-tested.
- A public-remote check must fail safe: unknown means warn.
- Add the new paths to SECURITY.md's "how the project defends itself" and extend CodeQL and the existing tests.

## 8. Phases

- [x] Phase 1: Ledger cost columns, starter-prompt update, first-use notice and per-project opt-in (section 4).
- [x] Phase 2: Planned versus actual cost on the Run tab; price table; provenance labels.
- [x] Phase 3: Optional usage-log adapter for one tool, behind its own opt-in.
- [x] Phase 4: Programme grouping and roll-up; cross-project dependencies.
- [x] Phase 5: Forecasts, soft alerts, "hide amounts".
- [x] Phase 6: Exports, then CLI and MCP exposure with the section 3 controls.
- [-] Phase 7: Third-party push: decided 2026-12-15 not to build it (section 5.6).

## 9. Decisions

Answered by the owner on 2026-12-15. They were open questions in the first version of this document.

1. **Repository visibility and where the cost code lives: everything stays public.** The repository is public under the MIT
   licence. Code visibility is independent of data privacy: public code does not expose anyone's budget, the data paths in
   section 3 do. Public downloads and the build-provenance attestations stay as they are.
2. **Audience: a solo owner.** No shared store, so the standalone promise stands. A programme lead gets figures when the owner
   makes a CSV or Markdown export and chooses to send it. A shared store would be a different product (section 10).
3. **Tokens and minutes first.** They are what can be measured honestly. Dollars are shown beside them, labelled approximate and
   with the price-table version they were computed under. The run view, token budgets and limits, and exports now work this way (Phase 9 of the roadmap).
4. **No hard enforcement.** The app cannot stop a session it does not run, and a supervised-session design is out of scope. Limits
   stay a request in the hand-off file and the app gives soft alerts; the interface says nothing is enforced.

   *Amendment, 2026-12-21:* the owner's approved queue of this date adds a separate runner that owns the process of the jobs
   it launches, and decides that per-job limits are enforced there. See [specs/lead-runner.md](specs/lead-runner.md). That is built
   since C5 (PR #93), for the jobs of the runner only. For sessions the owner starts, the decision above and section 5.5 stand unchanged.
5. **No encryption at rest by the app.** The app records how many tokens were spent and what that cost; it never writes those
   figures into a repository, and the files it produces (run records, the price table, exports) are the user's to protect. It
   holds no key. The cost notice and SECURITY.md say the files are not encrypted.

6. **Usage figures are not money (tokens and minutes), decided after an independent review.** A token or minute count is not
   personal data and is not a secret, so on the owner's own machine it needs no notice or opt-in to show, and the usage-log
   reader needs only its own opt-in. Cost, budgets, dollar limits and the price table stay sensitive and keep every gate in
   section 3, because they state what the owner pays or is willing to pay. Two limits on the claim: tokens are a rough proxy for
   money (anyone who knows the model can estimate dollars), and tokens per item with times and pull request numbers show pace and
   effort. So MCP and CLI output keeps stripping tokens and minutes unless the project is allowed, "Hide amounts" keeps masking
   them, and a tokens-only ledger in a public repository is still noted, in softer words. A token budget and limit, and the split
   of tokens into their classes, are follow-up work. The work is Phase 9 in [ROADMAP.md](../ROADMAP.md).

## 10. Why not a hosted service

A hosted dashboard would make roll-ups and sharing easy and would end the standalone, nothing-leaves-the-machine property that
the notice in section 4 relies on. It is not proposed here. If it is wanted later it is a different product with its own
consent, retention and access-control design.
